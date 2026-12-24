//! `fsr test`, the DOM half: every `*.spec.tsx` under the app, compiled by
//! snapfirec beside the app's own modules into `.fsr/test/dist` and run in
//! QuickJS over linkedom with React's development build, so a hydration
//! mismatch says what mismatched. A page the build lowered is hydrated over
//! the server's own markup. An action the page calls is answered by the
//! interpreter under the mock ctx the spec built, its service methods being
//! the spec's own functions behind the contract.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use futures_util::future::{BoxFuture, LocalBoxFuture};
use futures_util::StreamExt;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use snapfire_fsr_core::{Params, Value, ValueMap};
use snapfire_fsr_engine::{Engine, FetchResponse, Hooks, JsCalls, Resolution};
use snapfire_fsr_host::config::Config;
use snapfire_fsr_host::{Host, HostError, RenderMode};
use snapfire_fsr_ir::render::Components;
use snapfire_fsr_ir::{Body, Interpreter};
use snapfire_fsr_payload::{json_to_value, value_to_json};
use snapfire_fsr_plan::Manifest;
use snapfire_fsr_runtime::{parse_query, HandlerMatcher, Identity, RequestCtx, ServiceError, SessionCell};
use snapfire_fsr_service::Type;
use snapfire_fsr_service::{Call, Contract, Services, Transport};

use crate::test::{Outcome, Summary};
use crate::vendor::{self, ESM_HOST, VendorManifest};
use crate::layout::Layout;
use crate::{BuildError, Built, dev, serve};

/// What fsr writes under an application for its own use: the test build, the overlay and the compilers. Gitignored whole.
pub const FSR_DIR: &str = crate::FSR_DIR;
pub const TEST_DIR: &str = ".fsr/test";
const LINKEDOM: &str = "0.18.12";
/// The framework modules a spec loads as development builds when the
/// application vendors them, so each framework's own messages arrive in words,
/// one group per framework.
const DEV_BUILDS: &[&[&str]] = &[&["react", "react/jsx-runtime", "react-dom/client"], &["vue"]];
const TESTING_SPECIFIER: &str = "@snapfire/fsr/client/testing";
const TESTING_URL: &str = "/static/js/fsr/testing.js";
/// What a spec's JSX compiles against in an application without React.
const JSX_SPECIFIER: &str = "@snapfire/fsr/client/jsx-runtime";
const JSX_URL: &str = "/static/js/fsr/jsx-runtime.js";

/// The app compiled for the engine: where the modules landed, how a specifier reaches a file and the DOM bundle.
#[non_exhaustive]
pub struct Prepared {
  pub app: PathBuf,
  pub test_dir: PathBuf,
  pub dist: PathBuf,
  pub resolution: Resolution,
  pub dom: PathBuf,
  pub boot: PathBuf,
}

/// Vendors the test-only builds, writes the test config and compiles the app's modules and spec files into `.fsr/test/dist`.
pub fn prepare(app: &Path, browser_files: &[String], compositions: &[String], lowered: &[String], composition_files: &[(String, Vec<String>)], generated: &[String], plugins: &mut crate::plugins::Plugins) -> Result<Prepared, BuildError> {
  let app = app.canonicalize().map_err(|e| BuildError::Io(app.to_path_buf(), e))?;
  let layout = Layout::of(&app)?;
  let site = crate::site_beside(&app);
  let bundle = crate::bundle_base(site.as_ref());
  let shell = match site.as_ref().and_then(|site| site.shell.as_ref()) {
    Some(path) => Some(crate::ShellContract::read(path)?),
    None => None,
  };
  let test_dir = app.join(TEST_DIR);
  std::fs::create_dir_all(&test_dir).map_err(|e| BuildError::Io(test_dir.clone(), e))?;
  let overrides = test_vendor(&app, &layout, &test_dir, shell.as_ref())?;
  let dom = overrides.get("linkedom").cloned().expect("linkedom is vendored");
  let mut roots: Vec<String> = browser_files.to_vec();
  for file in compositions.iter().filter_map(|module| module.split_once('#').map(|(file, _)| file)) {
    let imported = composition_files.iter().find(|(f, _)| f == file).map(|(_, imported)| imported.as_slice()).unwrap_or_default();
    for file in std::iter::once(file).chain(imported.iter().map(String::as_str)) {
      if !roots.iter().any(|root| root == file) {
        roots.push(file.to_owned());
      }
    }
  }
  let mut specs = Vec::new();
  if app.join("tests").is_dir() {
    discover(&app, &app.join("tests"), &mut specs)?;
  }
  for spec in &specs {
    let Ok(rel) = spec.strip_prefix(&app) else { continue };
    for file in local_closure(&app, &rel.to_string_lossy().replace('\\', "/")) {
      if !roots.contains(&file) {
        roots.push(file);
      }
    }
  }
  write_config(&app, &layout, &test_dir, &roots, generated)?;
  compile(&app, &test_dir, &bundle, plugins)?;

  let mut import_map: HashMap<String, String> = imports_of(&vendor::read_import_map(&app, &layout)?).into_iter().filter_map(|(k, v)| v.as_str().map(|s| (k, s.to_owned()))).collect();
  import_map.insert(TESTING_SPECIFIER.to_owned(), TESTING_URL.to_owned());
  import_map.entry(JSX_SPECIFIER.to_owned()).or_insert_with(|| JSX_URL.to_owned());
  for (specifier, url) in snapfire_fsr_host::client::import_entries() {
    import_map.entry(specifier).or_insert(url);
  }
  let dist = test_dir.join("dist");
  let mut roots = vec![(layout.base.clone(), app.join(&layout.vendor)), (bundle.clone(), dist.clone())];
  roots.extend(static_roots(&app)?);
  // The host answers this prefix out of the binary rather than off disk, so
  // nothing in the application's configuration points at the client and the
  // spec has to be given the same modules the host would have served. Last,
  // so an application serving its own client still wins the prefix.
  let client_dir = test_dir.join("client");
  snapfire_fsr_host::client::write_to(&client_dir, false).map_err(|e| BuildError::Io(client_dir.clone(), e))?;
  let desktop = client_dir.join(snapfire_fsr_host::client::DESKTOP_FILE);
  std::fs::write(&desktop, snapfire_fsr_host::client::desktop(snapfire_fsr_host::client::DESKTOP_FILE, false).unwrap_or_default()).map_err(|e| BuildError::Io(desktop.clone(), e))?;
  roots.push((snapfire_fsr_host::client::ROUTE.to_owned(), client_dir));
  let resolution = Resolution::new(import_map, roots, overrides.into_iter().filter(|(k, _)| k != "linkedom").collect());

  let boot = test_dir.join("boot.js");
  let mut boot_source = String::new();
  // Vue's development build reads the flags a bundler would define, so they
  // are set in a module of their own that evaluates before anything imports Vue.
  if resolution.overrides.contains_key("vue") {
    let flags = test_dir.join("vue-flags.js");
    std::fs::write(&flags, "globalThis.__VUE_OPTIONS_API__ = true;\nglobalThis.__VUE_PROD_DEVTOOLS__ = false;\nglobalThis.__VUE_PROD_HYDRATION_MISMATCH_DETAILS__ = true;\n").map_err(|e| BuildError::Io(flags.clone(), e))?;
    boot_source.push_str("import \"./vue-flags.js\";\n");
  }
  for file in crate::sorted_files(&app.join(snapfire_fsr_lower::EXT_DIR), ".ts")? {
    let name = file.file_name().unwrap_or_default().to_string_lossy().trim_end_matches(".ts").to_owned();
    boot_source.push_str(&format!("import \"./dist/{}/{name}.js\";\n", snapfire_fsr_lower::EXT_DIR));
  }
  boot_source.push_str("import { discard } from \"@snapfire/fsr/client\";\nglobalThis.__sf.discard = discard;\nimport { registerIslands } from \"./dist/generated/islands.js\";\nregisterIslands();\nglobalThis.__sf.islands = (load) => import(`./dist/generated/islands.js?load=${load}`).then((m) => m.registerIslands());\n");
  for (register, modules) in [("registerComposition", compositions), ("registerLowered", lowered)] {
    if modules.is_empty() {
      continue;
    }
    boot_source.push_str(&format!("import {{ {register} }} from \"{TESTING_SPECIFIER}\";\n"));
    for module in modules {
      let Some((file, export)) = module.split_once('#') else { continue };
      let js = file.rsplit_once('.').map(|(stem, _)| format!("{stem}.js")).unwrap_or_else(|| format!("{file}.js"));
      boot_source.push_str(&format!("{register}(\"{module}\", () => import(\"./dist/{js}\").then((m) => m.{export}));\n"));
    }
  }
  if let Some(entry) = entry_module(&app) {
    boot_source.push_str(&format!("import \"./dist/src/{entry}.js\";\nglobalThis.__sf.entry = (load) => import(`./dist/src/{entry}.js?load=${{load}}`);\n"));
  }
  std::fs::write(&boot, boot_source).map_err(|e| BuildError::Io(boot.clone(), e))?;
  Ok(Prepared { app, test_dir, dist, resolution, dom, boot })
}

/// The application's entry module, `src/main.ts` or `src/main.tsx`, which a
/// spec's document imports so whatever it wires, a `derive`, a global or a
/// listener, is in place the way it is in a browser. Absent, only the island
/// registry runs.
fn entry_module(app: &Path) -> Option<String> {
  ["main.ts", "main.tsx"].iter().find(|name| app.join("src").join(name).is_file()).map(|name| name.trim_end_matches(".tsx").trim_end_matches(".ts").to_owned())
}

/// Fetches one more esm.sh build into `.fsr/test/vendor`, for a bench or a tool that needs a module the specs do not; cached by specifier and version.
pub fn test_bundle(app: &Path, specifier: &str, version: &str, url: &str) -> Result<PathBuf, BuildError> {
  let dir = app.join(TEST_DIR).join("vendor");
  let manifest_path = dir.join("manifest.json");
  let mut manifest: TestVendor = std::fs::read_to_string(&manifest_path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
  if let Some((have, file)) = manifest.entries.get(specifier) {
    let path = dir.join(file);
    if have == version && path.is_file() {
      return Ok(path);
    }
  }
  let client = vendor::client()?;
  let file = fetch_bundle(&client, url, &dir, specifier)?;
  manifest.entries.insert(specifier.to_owned(), (version.to_owned(), file.clone()));
  let text = serde_json::to_string_pretty(&manifest).expect("serialisable");
  std::fs::write(&manifest_path, text).map_err(|e| BuildError::Io(manifest_path.clone(), e))?;
  Ok(dir.join(file))
}

/// Runs every spec file under `app` whose name matches `filter`, adding to `summary`. Call it on a thread of [`snapfire_fsr_engine::NATIVE_STACK`].
pub fn run(app: &Path, built: &Built, contract: &Arc<Contract>, filter: Option<&str>, runtime: &tokio::runtime::Runtime, summary: &mut Summary, plugins: &mut crate::plugins::Plugins) -> Result<(), BuildError> {
  let app = app.canonicalize().map_err(|e| BuildError::Io(app.to_path_buf(), e))?;
  let mut files = Vec::new();
  discover(&app, &app, &mut files)?;
  if files.is_empty() {
    return Ok(());
  }
  crate::write_overlay(&app, built)?;
  crate::write_generated(&app, built)?;
  // A spec names a page or layout by importing it, so only those it imports
  // are compiled: composition is otherwise no module the browser loads.
  let specs: Vec<String> = files.iter().filter_map(|file| std::fs::read_to_string(file).ok()).collect();
  let imported = |module: &str| {
    let stem = module.split_once('#').map(|(file, _)| file).unwrap_or(module).trim_start_matches("routes/").rsplit_once('.').map(|(stem, _)| stem.to_owned()).unwrap_or_default();
    let specifier = format!("\"@routes/{stem}\"");
    specs.iter().any(|source| source.contains(&specifier))
  };
  let compositions: Vec<String> = built.manifest.components.iter().filter(|c| c.body.owner == snapfire_fsr_ir::Owner::Fsr && c.module.starts_with("routes/") && imported(&c.module)).map(|c| c.module.clone()).collect();
  // Every other lowered component the bundle holds renders through the server
  // in a spec, so the subtrees it reads from the server are there.
  let lowered: Vec<String> = built
    .manifest
    .components
    .iter()
    .filter(|c| c.body.owner == snapfire_fsr_ir::Owner::Fsr && !compositions.contains(&c.module))
    .filter(|c| c.module.split_once('#').is_some_and(|(file, _)| built.browser_files.contains(&file.to_owned())) || (c.module.starts_with("routes/") && imported(&c.module)))
    .map(|c| c.module.clone())
    .collect();
  let Prepared { test_dir, resolution, dom, boot, .. } = prepare(&app, &built.browser_files, &compositions, &lowered, &built.composition_files, &built.added, plugins)?;

  let frameworks = snapfire_fsr_ir::Frameworks::default().react(built.manifest.frameworks.get("react").and_then(|version| snapfire_fsr_ir::ReactMajor::of(version))).vue(built.manifest.frameworks.get("vue").and_then(|version| snapfire_fsr_ir::VueMajor::of(version))).svelte(built.manifest.frameworks.get("svelte").and_then(|version| snapfire_fsr_ir::SvelteMajor::of(version)));
  let components: Arc<Components> = Arc::new(built.manifest.components.iter().map(|c| (c.module.clone(), Arc::new(snapfire_fsr_ir::render::prepare(&c.body)))).collect());
  let natives = native_names(&built.manifest);
  let consts = Arc::new(built.manifest.consts.clone());
  let actions: Actions = built.manifest.actions.iter().filter_map(|a| a.body.clone().map(|b| (a.id.clone(), (a.input.clone(), Arc::new(b))))).collect();
  let mut handlers: HashMap<String, (Option<String>, Arc<Body>)> = HashMap::new();
  let mut handler_matcher = HandlerMatcher::new();
  for row in built.manifest.lowered_handlers() {
    if let Some(body) = &row.body {
      handlers.insert(row.id.clone(), (row.input.clone(), Arc::new(body.clone())));
      handler_matcher.insert(&row.method, &row.pattern, row.id.clone()).map_err(|e| BuildError::Dev(format!("{}: {e}", row.pattern)))?;
    }
  }
  let handlers = Arc::new((handlers, handler_matcher, built.manifest.middleware.clone().map(Arc::new)));
  let calls = JsCalls::new();
  let current = Arc::new(AtomicU32::new(0));
  let records = Records::default();
  let transport = Arc::new(JsTransport { ctx: None, current: current.clone(), calls: calls.clone(), records: records.clone() });
  let native_modules = native_modules(&built.manifest);
  let host = page_host(&app, built, contract, transport, &natives, &native_modules, calls.clone(), current.clone())?;

  for path in files {
    let rel = path.strip_prefix(&app).unwrap_or(&path).to_string_lossy().replace('\\', "/");
    let compiled = test_dir.join("dist").join(format!("{}.js", rel.trim_end_matches(".tsx").trim_end_matches(".ts")));
    if !compiled.is_file() {
      return Err(BuildError::Dev(format!("{rel}: snapfirec wrote no {}", compiled.display())));
    }
    let hooks = Rc::new(SpecHooks::new(contract.clone(), actions.clone(), handlers.clone(), components.clone(), calls.clone(), current.clone(), records.clone(), host.clone(), &natives, frameworks, &app, consts.clone()));
    let local = tokio::task::LocalSet::new();
    let outcome: Result<Vec<(String, Outcome)>, BuildError> = runtime.block_on(local.run_until(async {
      let engine = Engine::new(resolution.clone(), &dom, hooks.clone(), calls.clone()).map_err(|e| BuildError::Dev(format!("{rel}: {e}")))?;
      engine.import(&boot).await.map_err(|e| BuildError::Dev(format!("{rel}: registering islands: {e}")))?;
      engine.import(&compiled).await.map_err(|e| BuildError::Dev(format!("{rel}: {e}")))?;
      let names = engine.test_names().map_err(|e| BuildError::Dev(format!("{rel}: {e}")))?;
      let modes = engine.test_modes().map_err(|e| BuildError::Dev(format!("{rel}: {e}")))?;
      let mut results = Vec::new();
      let mut ran = false;
      for (i, name) in names.iter().enumerate() {
        if filter.is_some_and(|f| !name.contains(f) && !rel.contains(f)) {
          continue;
        }
        match modes.get(i).map(String::as_str) {
          Some("skip") => {
            results.push((name.clone(), Outcome::Skipped));
            continue;
          }
          Some("todo") => {
            results.push((name.clone(), Outcome::Todo));
            continue;
          }
          _ => ran = true,
        }
        engine.take_console();
        hooks.reset();
        engine.eval_string("__sf_begin_test(); \"\"").map_err(|e| BuildError::Dev(format!("{rel}: {e}")))?;
        let result = match engine.run_test(i).await {
          Ok(result) => result,
          Err(e) => Err(e.to_string()),
        };
        let console = engine.take_console();
        let errored = console.iter().any(|(level, _)| level == "error");
        let log = console.iter().map(|(level, text)| format!("console.{level}: {text}")).collect::<Vec<_>>().join("\n");
        let result = match (result, errored) {
          (Ok(()), false) => Outcome::Passed,
          (Ok(()), true) => Outcome::Failed(format!("console.error during the test:\n{}", indent(&log))),
          (Err(failure), _) if log.is_empty() => Outcome::Failed(indent(&failure)),
          (Err(failure), _) => Outcome::Failed(format!("{}\nconsole during the test:\n{}", indent(&failure), indent(&log))),
        };
        let cleaned = engine.eval_string("try { if (globalThis.__sf_cleanup) __sf_cleanup(); else __sf.discard(document.body); } finally { document.body.innerHTML = \"\"; __sf_end_test(); } \"\"");
        let result = match (result, cleaned) {
          (result, Ok(_)) => result,
          (Outcome::Failed(failure), Err(e)) => Outcome::Failed(format!("{failure}\ncleaning up after the test:\n{}", indent(&e.to_string()))),
          (_, Err(e)) => Outcome::Failed(format!("cleaning up after the test:\n{}", indent(&e.to_string()))),
        };
        results.push((name.clone(), result));
      }
      if ran {
        engine.take_console();
        let finished = match engine.finish().await {
          Ok(result) => result,
          Err(e) => Err(e.to_string()),
        };
        if let Err(failure) = finished {
          results.push(("afterAll".to_owned(), Outcome::Failed(indent(&failure))));
        }
      }
      Ok(results)
    }));
    match outcome {
      Ok(results) => {
        for (name, result) in results {
          summary.record(&rel, &name, result);
        }
      }
      Err(e) => {
        let failure = e.to_string();
        let failure = failure.strip_prefix(&format!("{rel}: ")).unwrap_or(&failure);
        summary.record(&rel, "loading the file", Outcome::Failed(indent(failure)));
      }
    }
  }
  Ok(())
}

/// The stock host over the app, for the routes a spec loads, when the configuration the host reads is beside the app; the services are the spec's mocks.
fn page_host(
  app: &Path,
  built: &Built,
  contract: &Arc<Contract>,
  transport: Arc<JsTransport>,
  natives: &[String],
  native_modules: &[String],
  calls: JsCalls,
  current: Arc<AtomicU32>,
) -> Result<Option<Arc<Host>>, BuildError> {
  let root = serve::project_root(app);
  let config = match Config::read(&root) {
    Ok(config) => config,
    Err(HostError::NoConfig(_)) => return Ok(None),
    Err(e) => return Err(BuildError::Dev(format!("{}: {e}", root.display()))),
  };
  if config.app.canonicalize().ok().as_deref() != Some(app) {
    return Ok(None);
  }
  let mut config = config;
  config.session.store = "memory".to_owned();
  config.session.client = None;
  if let Some(cache) = config.cache.as_mut() {
    cache.data = None;
  }
  let artifact = snapfire_fsr_host::Artifact::new(config, built.manifest.to_sexpr(), Some((**contract).clone()));
  let host = Host::from_artifact(artifact)
    .and_then(|builder| {
      let mut builder = builder.services_over(transport).every_locale().extension("content.collection", snapfire_fsr_ir::Reach::Body, crate::collections_beside(app));
      for name in natives {
        builder = builder.extension(name.clone(), snapfire_fsr_ir::Reach::Render, browser_half(name.clone()));
      }
      // A `ctx.native` module is Rust this runner cannot link, so the spec's
      // own function answers it, under whichever context is current.
      for module in native_modules {
        builder = builder.native(
          module.clone(),
          Arc::new(JsNative { ctx: None, current: current.clone(), module: module.clone(), calls: calls.clone() }),
        );
      }
      builder.build()
    })
    .map_err(|e| BuildError::Dev(format!("the host that renders a loaded route: {e}")))?;
  Ok(Some(Arc::new(host)))
}

/// Every native pair the plan calls: an extension call whose name is not the
/// standard library's.
fn native_names(manifest: &Manifest) -> Vec<String> {
  let mut names: Vec<String> = Vec::new();
  let mut note = |e: &snapfire_fsr_ir::Expr| {
    if let snapfire_fsr_ir::Expr::Ext { module, name, .. } = e {
      if snapfire_fsr_ir::standard_reach(module, name).is_none() {
        let key = format!("{module}.{name}");
        if !names.contains(&key) {
          names.push(key);
        }
      }
    }
  };
  let bodies = manifest
    .sources
    .iter()
    .flat_map(|s| [s.body.as_ref(), s.meta.as_ref(), s.store.as_ref()])
    .chain(manifest.actions.iter().map(|a| a.body.as_ref()))
    .chain(manifest.handlers.iter().map(|h| h.body.as_ref()))
    .chain([manifest.middleware.as_ref()])
    .flatten();
  for body in bodies {
    snapfire_fsr_ir::body_visit(body, &mut note);
  }
  for component in &manifest.components {
    component.body.visit(&mut note);
    for handler in &component.body.handlers {
      snapfire_fsr_ir::body_visit(&handler.body, &mut note);
    }
  }
  names
}

/// Every `ctx.native` module the plan calls, so the runner can answer each
/// with the spec's own function.
fn native_modules(manifest: &Manifest) -> Vec<String> {
  let mut names: Vec<String> = Vec::new();
  let mut note = |e: &snapfire_fsr_ir::Expr| {
    if let snapfire_fsr_ir::Expr::NativeCall { module, .. } = e {
      if !names.contains(module) {
        names.push(module.clone());
      }
    }
  };
  let bodies = manifest
    .sources
    .iter()
    .flat_map(|s| [s.body.as_ref(), s.meta.as_ref(), s.store.as_ref()])
    .chain(manifest.actions.iter().map(|a| a.body.as_ref()))
    .chain(manifest.handlers.iter().map(|h| h.body.as_ref()))
    .chain([manifest.middleware.as_ref()])
    .flatten();
  for body in bodies {
    snapfire_fsr_ir::body_visit(body, &mut note);
  }
  names
}

/// The Rust half `fsr test` gives a native pair: its browser half, reached
/// through the engine, since the application's Rust does not run here.
fn browser_half(name: String) -> impl Fn(&snapfire_fsr_ir::Ambient, &[Value]) -> Result<Value, snapfire_fsr_ir::Fail> + Send + Sync + 'static {
  move |_, args| {
    let json = value_to_json(&Value::seq(args.to_vec())).to_string();
    let answer = snapfire_fsr_engine::native(&name, &json).map_err(|m| snapfire_fsr_ir::Fail::new(snapfire_fsr_runtime::FailureKind::Internal, m))?;
    let json: serde_json::Value = serde_json::from_str(&answer).map_err(|e| snapfire_fsr_ir::Fail::new(snapfire_fsr_runtime::FailureKind::Internal, format!("{name}: {e}")))?;
    json_to_value(&json).map_err(|e| snapfire_fsr_ir::Fail::new(snapfire_fsr_runtime::FailureKind::Internal, format!("{name}: {e}")))
  }
}

/// The spec patterns that match a file under `tests/`, so the compiler is not handed one that matches nothing.
fn spec_patterns(app: &Path) -> Result<Vec<&'static str>, BuildError> {
  let tests = app.join("tests");
  let mut files = Vec::new();
  if tests.is_dir() {
    discover(app, &tests, &mut files)?;
  }
  let holds = |suffix: &str| files.iter().any(|file| file.to_string_lossy().ends_with(suffix));
  Ok([(".spec.tsx", "tests/**/*.spec.tsx"), (".spec.ts", "tests/**/*.spec.ts")].into_iter().filter(|(suffix, _)| holds(suffix)).map(|(_, pattern)| pattern).collect())
}

/// The application's own modules `file` imports, followed through what each of them imports, relative to the app: an alias such as `@src/` or a relative path that names a file under it. `file` itself, a spec and anything under `generated/` are left out, since the spec compile includes them already.
fn local_closure(app: &Path, file: &str) -> Vec<String> {
  const EXTENSIONS: &[&str] = &["ts", "tsx", "js", "jsx", "mts", "mjs"];
  let resolve = |from: &str, specifier: &str| -> Option<String> {
    let joined = match snapfire_fsr_lower::ALIASES.iter().find(|(alias, _)| specifier.starts_with(alias)) {
      Some((alias, dir)) => format!("{dir}{}", &specifier[alias.len()..]),
      None if specifier.starts_with("./") || specifier.starts_with("../") => {
        let dir = from.rsplit_once('/').map_or("", |(dir, _)| dir);
        if dir.is_empty() { specifier.to_owned() } else { format!("{dir}/{specifier}") }
      }
      None => return None,
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in joined.split('/') {
      match part {
        "" | "." => {}
        ".." => {
          parts.pop()?;
        }
        part => parts.push(part),
      }
    }
    let base = parts.join("/");
    let stem = [".js", ".jsx", ".mjs"].iter().find_map(|ext| base.strip_suffix(ext)).unwrap_or(&base).to_owned();
    let mut candidates = vec![base.clone()];
    candidates.extend(EXTENSIONS.iter().map(|ext| format!("{stem}.{ext}")));
    candidates.extend(EXTENSIONS.iter().map(|ext| format!("{base}/index.{ext}")));
    candidates.into_iter().find(|candidate| app.join(candidate).is_file() && EXTENSIONS.iter().any(|ext| candidate.ends_with(&format!(".{ext}"))))
  };
  let mut out: Vec<String> = Vec::new();
  let mut queue = vec![file.to_owned()];
  while let Some(next) = queue.pop() {
    let Ok(text) = std::fs::read_to_string(app.join(&next)) else { continue };
    for specifier in quoted_imports(&text) {
      let Some(found) = resolve(&next, &specifier) else { continue };
      if found == file || found.starts_with("generated/") || found.ends_with(".spec.ts") || found.ends_with(".spec.tsx") || out.contains(&found) {
        continue;
      }
      out.push(found.clone());
      queue.push(found);
    }
  }
  out.sort();
  out
}

/// Each quoted specifier that follows `from`, `import` or `import(`.
fn quoted_imports(text: &str) -> Vec<String> {
  let mut out = Vec::new();
  let mut rest = text;
  while let Some(at) = rest.find(['"', '\'']) {
    let quote = rest.as_bytes()[at] as char;
    let before = rest[..at].trim_end();
    let Some(end) = rest[at + 1..].find(quote) else { break };
    if before.ends_with("from") || before.ends_with("import") || before.ends_with("import(") {
      out.push(rest[at + 1..at + 1 + end].to_owned());
    }
    rest = &rest[at + end + 2..];
  }
  out
}

fn indent(text: &str) -> String {
  text.lines().map(|l| format!("  {l}")).collect::<Vec<_>>().join("\n")
}

fn discover(app: &Path, dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), BuildError> {
  let mut entries: Vec<PathBuf> = std::fs::read_dir(dir).map_err(|e| BuildError::Io(dir.to_path_buf(), e))?.flatten().map(|e| e.path()).collect();
  entries.sort();
  for path in entries {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if path.is_dir() {
      if path.parent() == Some(app) && (["generated", "dist", "types", "vendor", "node_modules"].contains(&name.as_str()) || name == FSR_DIR || name.starts_with(".fsr-")) {
        continue;
      }
      discover(app, &path, out)?;
    } else if name.ends_with(".spec.tsx") || name.ends_with(".spec.ts") {
      out.push(path);
    }
  }
  Ok(())
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct TestVendor {
  #[serde(default)]
  format: u32,
  /// Specifier to `(the URL it was fetched from, file under the test vendor dir)`, so a changed URL fetches again.
  #[serde(default)]
  entries: BTreeMap<String, (String, String)>,
}

/// The test vendor manifest's format. A manifest of an older format can record a changed URL beside the file an earlier version left, so it is not trusted.
const TEST_VENDOR_FORMAT: u32 = 2;

impl TestVendor {
  /// The manifest at `path`, empty when there is none, it does not read or it is of an older format.
  fn read(path: &Path) -> TestVendor {
    let read: TestVendor = std::fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
    match read.format == TEST_VENDOR_FORMAT {
      true => read,
      false => TestVendor { format: TEST_VENDOR_FORMAT, entries: BTreeMap::new() },
    }
  }
}

/// The development build a spec loads for each framework module the
/// application vendors or its shell serves, as specifier and URL.
fn dev_builds(vendored: &VendorManifest, served: &serde_json::Map<String, serde_json::Value>, shell: Option<&crate::ShellContract>) -> Vec<(String, String)> {
  let mut out = Vec::new();
  for group in DEV_BUILDS {
    for specifier in group.iter() {
      let package = vendor::package_of(specifier);
      let from_vendor = vendored
        .packages
        .get(&package)
        .filter(|entry| entry.entries.contains_key(*specifier))
        .map(|entry| (entry.version.clone(), entry.externals.clone()));
      // A package of the same framework the map serves at its own root is
      // external here, so React's three development builds share one React.
      let from_shell = match shell {
        Some(contract) if from_vendor.is_none() && served.contains_key(*specifier) => contract.frameworks.get(&package).map(|version| {
          let mut externals: Vec<String> = group
            .iter()
            .map(|dev| vendor::package_of(dev))
            .filter(|shared| served.contains_key(shared.as_str()) && !(shared == &package && *specifier == package))
            .collect();
          externals.sort();
          externals.dedup();
          (version.clone(), externals)
        }),
        _ => None,
      };
      let Some((version, externals)) = from_vendor.or(from_shell) else { continue };
      let mut url = format!("{ESM_HOST}/{package}@{version}");
      if let Some(sub) = specifier.strip_prefix(&format!("{package}/")) {
        url.push('/');
        url.push_str(sub);
      }
      url.push_str("?target=es2022&bundle&dev");
      if !externals.is_empty() {
        url.push_str("&external=");
        url.push_str(&externals.join(","));
      }
      out.push((specifier.to_string(), url));
    }
  }
  out
}

/// The development builds of linkedom and of the React modules the app vendors, fetched once from esm.sh into `.fsr/test/vendor`; by specifier.
fn test_vendor(app: &Path, layout: &Layout, test_dir: &Path, shell: Option<&crate::ShellContract>) -> Result<HashMap<String, PathBuf>, BuildError> {
  let dir = test_dir.join("vendor");
  let manifest_path = dir.join("manifest.json");
  let mut manifest = TestVendor::read(&manifest_path);
  let mut vendored = VendorManifest::read(app, layout)?;
  if let Some(contract) = shell {
    vendored.packages.retain(|package, _| !contract.frameworks.contains_key(package));
  }
  let served = imports_of(&vendor::read_import_map(app, layout)?);
  let mut wanted: Vec<(String, String)> = vec![("linkedom".to_owned(), format!("{ESM_HOST}/linkedom@{LINKEDOM}/worker?target=es2022&bundle&dev"))];
  wanted.extend(dev_builds(&vendored, &served, shell));
  let mut out = HashMap::new();
  let mut client = None;
  for (specifier, url) in wanted {
    if let Some((have, file)) = manifest.entries.get(&specifier) {
      let path = dir.join(file);
      if *have == url && path.is_file() {
        out.insert(specifier, path);
        continue;
      }
    }
    let client = match &client {
      Some(c) => c,
      None => client.insert(vendor::client()?),
    };
    let file = fetch_bundle(client, &url, &dir, &specifier)?;
    manifest.entries.insert(specifier.clone(), (url, file.clone()));
    out.insert(specifier, dir.join(file));
  }
  std::fs::create_dir_all(&dir).map_err(|e| BuildError::Io(dir.clone(), e))?;
  let text = serde_json::to_string_pretty(&manifest).expect("serialisable");
  std::fs::write(&manifest_path, text).map_err(|e| BuildError::Io(manifest_path.clone(), e))?;
  Ok(out)
}

/// Follows an esm.sh stub to its bundle, writes it under `dir/<specifier>/` with same-package imports rewritten to siblings and returns the file relative to `dir`.
fn fetch_bundle(client: &fibre_http::SyncClient, url: &str, dir: &Path, specifier: &str) -> Result<String, BuildError> {
  fetch_bundle_from(client, ESM_HOST, url, dir, specifier)
}

/// `fetch_bundle` against `host`. Every file the stub reaches is written again: the names carry no version, so a file left by an earlier version of the package would otherwise stand in for the new one.
fn fetch_bundle_from(client: &fibre_http::SyncClient, host: &str, url: &str, dir: &Path, specifier: &str) -> Result<String, BuildError> {
  let stub = vendor::get(client, url)?.ok_or_else(|| BuildError::Http(url.to_owned(), "HTTP 404".to_owned()))?;
  let stub = String::from_utf8(stub).map_err(|e| BuildError::Http(url.to_owned(), e.to_string()))?;
  let path = vendor::stub_entry(&stub).ok_or_else(|| BuildError::Http(url.to_owned(), format!("esm.sh answered with no module path:\n{stub}")))?;
  let folder = dir.join(specifier.replace('/', "__"));
  std::fs::create_dir_all(&folder).map_err(|e| BuildError::Io(folder.clone(), e))?;
  let mut queue = vec![path];
  let mut first = None;
  let mut written = std::collections::HashSet::new();
  while let Some(path) = queue.pop() {
    let name = vendor::file_name(&path);
    let file = folder.join(&name);
    if first.is_none() {
      first = Some(format!("{}/{name}", specifier.replace('/', "__")));
    }
    if !written.insert(file.clone()) {
      continue;
    }
    let module_url = format!("{host}{path}");
    let bytes = vendor::get(client, &module_url)?.ok_or_else(|| BuildError::Http(module_url.clone(), "HTTP 404".to_owned()))?;
    let mut text = String::from_utf8(bytes).map_err(|e| BuildError::Http(module_url.clone(), e.to_string()))?;
    for import in vendor::absolute_imports(&text) {
      let sibling = vendor::file_name(&import);
      text = text.replace(&format!("\"{import}\""), &format!("\"./{sibling}\"")).replace(&format!("'{import}'"), &format!("'./{sibling}'"));
      queue.push(import);
    }
    std::fs::write(&file, text).map_err(|e| BuildError::Io(file.clone(), e))?;
  }
  Ok(first.expect("one path"))
}

/// `.fsr/test/tsconfig.json` and `.fsr/test/importmap.json`: the browser build's roots plus the spec files and the testing module, each compiled with what it imports.
fn write_config(app: &Path, layout: &Layout, test_dir: &Path, roots: &[String], generated: &[String]) -> Result<(), BuildError> {
  let jsx = crate::types::jsx_source(app, layout)?;
  let compile = crate::types::CompileOptions::of(app).lines();
  // From the test directory back to the application, one `..` per level of `TEST_DIR`.
  let up = TEST_DIR.split('/').map(|_| "..").collect::<Vec<_>>().join("/");
  let mut tsconfig = format!("{{\n  \"compilerOptions\": {{\n{compile}    \"outDir\": \"dist\",\n    \"rootDir\": \"{up}\",\n    \"sourceMap\": true,\n    \"jsx\": \"react-jsx\",\n    \"jsxImportSource\": \"{jsx}\",\n    \"paths\": {{\n");
  let aliases: Vec<(String, String)> = snapfire_fsr_lower::ALIASES.iter().map(|(alias, dir)| (format!("{alias}*"), format!("{up}/{dir}*"))).collect();
  for (i, (from, to)) in aliases.iter().enumerate() {
    tsconfig.push_str(&format!("      \"{from}\": [\"{to}\"]{}\n", if i + 1 == aliases.len() { "" } else { "," }));
  }
  let mut include: Vec<String> = roots.iter().filter(|root| !generated.contains(root)).map(|file| format!("{up}/{file}")).collect();
  include.extend(["generated/islands.ts", "generated/client.ts"].into_iter().chain(spec_patterns(app)?).map(|file| format!("{up}/{file}")));
  let include: Vec<String> = include.into_iter().map(|i| format!("\"{i}\"")).collect();
  tsconfig.push_str(&format!("    }}\n  }},\n  \"include\": [{}]", include.join(", ")));
  if !generated.is_empty() {
    let files: Vec<String> = generated.iter().map(|file| format!("\"{up}/{file}\"")).collect();
    tsconfig.push_str(&format!(",\n  \"files\": [{}]", files.join(", ")));
  }
  tsconfig.push_str("\n}\n");
  let path = test_dir.join("tsconfig.json");
  std::fs::write(&path, tsconfig).map_err(|e| BuildError::Io(path, e))?;
  let mut map = vendor::read_import_map(app, layout)?;
  let mut imports = imports_of(&map);
  imports.insert(TESTING_SPECIFIER.to_owned(), serde_json::Value::String(TESTING_URL.to_owned()));
  for (specifier, url) in snapfire_fsr_host::client::import_entries() {
    imports.entry(specifier).or_insert_with(|| serde_json::Value::String(url));
  }
  imports.entry(JSX_SPECIFIER.to_owned()).or_insert_with(|| serde_json::Value::String(JSX_URL.to_owned()));
  map.insert("imports".to_owned(), serde_json::Value::Object(imports));
  let text = serde_json::to_string_pretty(&serde_json::Value::Object(map)).expect("serialisable");
  let path = test_dir.join("importmap.json");
  std::fs::write(&path, text).map_err(|e| BuildError::Io(path, e))?;
  Ok(())
}

fn imports_of(map: &serde_json::Map<String, serde_json::Value>) -> serde_json::Map<String, serde_json::Value> {
  map.get("imports").and_then(|v| v.as_object()).cloned().unwrap_or_default()
}

/// One driven build of the spec configuration, its plugin requests answered from the command's pool.
fn compile(app: &Path, test_dir: &Path, bundle: &str, plugins: &mut crate::plugins::Plugins) -> Result<(), BuildError> {
  let snapfirec = dev::find_snapfirec(None);
  let config = format!("{TEST_DIR}/tsconfig.json");
  let import_map = format!("{TEST_DIR}/importmap.json");
  let mut command = Command::new(&snapfirec);
  command.current_dir(app).args(["--config", &config, "--source-map", "--public-path", bundle, "--import-map", &import_map, "--locale-from", snapfire_fsr_lower::meaning::PAGE_LOCALE_MODULE, "--intl-replay", snapfire_fsr_lower::meaning::INTL_REPLAY_MODULE]);
  if app.join(dev::BUNDLE_OVERLAY).is_dir() {
    command.args(["--overlay", dev::BUNDLE_OVERLAY]);
  }
  let layout = crate::layout::Layout::of(app)?;
  for (ext, path) in crate::plugin_compilers(app, &layout)? {
    command.arg("--plugin-compiler").arg(format!("{ext}={}", path.display()));
  }
  dev::Driven::spawn(command, &snapfirec, &mut |_: &[String]| Ok(()), plugins, true)
    .map(drop)
    .map_err(|e| BuildError::Dev(format!("compiling the spec files into {}: {e}", test_dir.display())))
}

#[derive(Deserialize)]
struct AppToml {
  #[serde(default, rename = "static")]
  statics: Vec<StaticEntry>,
}

#[derive(Deserialize)]
struct StaticEntry {
  route: String,
  dir: String,
}

/// The `[[static]]` routes of `config/fsr.common.toml` beside the app, so the client library resolves the way the host serves it.
fn static_roots(app: &Path) -> Result<Vec<(String, PathBuf)>, BuildError> {
  let Some(config_dir) = app.parent().map(|p| p.join("config")) else { return Ok(Vec::new()) };
  let path = config_dir.join("fsr.common.toml");
  let Ok(text) = std::fs::read_to_string(&path) else { return Ok(Vec::new()) };
  let parsed: AppToml = toml::from_str(&text).map_err(|e| BuildError::Dev(format!("{}: {e}", path.display())))?;
  Ok(parsed.statics.into_iter().map(|s| (s.route, config_dir.join(s.dir))).collect())
}

/// Every ctx's service calls in order, by ctx id.
type Records = Arc<Mutex<HashMap<u32, Vec<Value>>>>;

/// A mocked service layer whose methods are the spec's own functions, reached through the engine between jobs. One is bound per ctx; the host's is bound to whichever ctx is current.
struct JsTransport {
  ctx: Option<u32>,
  current: Arc<AtomicU32>,
  calls: JsCalls,
  records: Records,
}

/// A native module the spec answers, reached through the engine the same way
/// a mocked service method is. The key is marked `native:` so a module and a
/// service of the same name never collide.
struct JsNative {
  /// The ctx whose mocks answer or the current one when the host holds this
  /// rather than a single spec context.
  ctx: Option<u32>,
  current: Arc<AtomicU32>,
  module: String,
  calls: JsCalls,
}

impl snapfire_fsr_runtime::Native for JsNative {
  fn call(&self, method: &str, args: ValueMap) -> BoxFuture<'static, Result<Value, ServiceError>> {
    let id = self.ctx.unwrap_or_else(|| self.current.load(Ordering::Relaxed));
    let key = format!("{id}:native:{}.{}", self.module, method);
    let args = value_to_json(&Value::Map(args)).to_string();
    let calls = self.calls.clone();
    let (module, method) = (self.module.clone(), method.to_owned());
    Box::pin(async move {
      let answer = calls.call(key, args).await.map_err(|m| ServiceError::new(snapfire_fsr_runtime::FailureKind::Unavailable, &module, &method, m))?;
      let json: serde_json::Value = serde_json::from_str(&answer)
        .map_err(|e| ServiceError::new(snapfire_fsr_runtime::FailureKind::Internal, &module, &method, format!("the mock's answer is not JSON: {e}")))?;
      json_to_value(&json).map_err(|e| ServiceError::new(snapfire_fsr_runtime::FailureKind::Internal, &module, &method, format!("the mock's answer does not decode: {e}")))
    })
  }
}

impl Transport for JsTransport {
  fn call(&self, call: Call) -> BoxFuture<'static, Result<Value, ServiceError>> {
    let id = self.ctx.unwrap_or_else(|| self.current.load(Ordering::Relaxed));
    let mut call = call;
    call.service = crate::unprefixed(&call.service).to_owned();
    let mut record = ValueMap::default();
    record.insert("service".to_owned(), Value::str(call.service.clone()));
    record.insert("method".to_owned(), Value::str(call.method.clone()));
    record.insert("args".to_owned(), Value::Map(call.args.clone()));
    self.records.lock().entry(id).or_default().push(Value::Map(record));
    let key = format!("{id}:{}.{}", call.service, call.method);
    let args = value_to_json(&Value::Map(call.args)).to_string();
    let calls = self.calls.clone();
    let (service, method) = (call.service, call.method);
    Box::pin(async move {
      let answer = calls.call(key, args).await.map_err(|m| ServiceError::new(snapfire_fsr_runtime::FailureKind::Unavailable, &service, &method, m))?;
      let json: serde_json::Value = serde_json::from_str(&answer).map_err(|e| ServiceError::new(snapfire_fsr_runtime::FailureKind::Internal, &service, &method, format!("the mock's answer is not JSON: {e}")))?;
      json_to_value(&json).map_err(|e| ServiceError::new(snapfire_fsr_runtime::FailureKind::Internal, &service, &method, format!("the mock's answer does not decode: {e}")))
    })
  }
}

struct MockCtx {
  ctx: RequestCtx,
  input: Option<Value>,
  /// What a browser's cookie would carry across the calls of one identity journey.
  flow: snapfire_fsr_host::AuthFlow,
}

#[derive(Deserialize)]
struct CtxSpec {
  #[serde(default)]
  session: serde_json::Value,
  #[serde(default)]
  params: BTreeMap<String, String>,
  #[serde(default)]
  query: BTreeMap<String, String>,
  #[serde(default)]
  input: serde_json::Value,
  #[serde(default)]
  identity: Option<IdentitySpec>,
  #[serde(default)]
  locale: Option<String>,
  #[serde(default)]
  path: Option<String>,
  #[serde(default)]
  host: Option<String>,
  /// `<module>.<method>` for every native the spec answers, since a spec
  /// cannot link the crate the real ones live in.
  #[serde(default)]
  natives: Vec<String>,
  /// `<service>.<method>` for every service method the spec stubs.
  #[serde(default)]
  methods: Vec<String>,
}

#[derive(Deserialize)]
struct IdentitySpec {
  subject: String,
  #[serde(default)]
  claims: serde_json::Value,
}

/// Each lowered action by id, with the input type it declares.
type Actions = HashMap<String, (Option<String>, Arc<Body>)>;

type Handlers = Arc<(HashMap<String, (Option<String>, Arc<Body>)>, HandlerMatcher, Option<Arc<Body>>)>;

struct SpecHooks {
  contract: Arc<Contract>,
  actions: Actions,
  handlers: Handlers,
  components: Arc<Components>,
  calls: JsCalls,
  interpreter: Interpreter,
  ctxs: RefCell<Vec<Rc<MockCtx>>>,
  current: Arc<AtomicU32>,
  records: Records,
  host: Option<Arc<Host>>,
}

impl SpecHooks {
  fn new(contract: Arc<Contract>, actions: Actions, handlers: Handlers, components: Arc<Components>, calls: JsCalls, current: Arc<AtomicU32>, records: Records, host: Option<Arc<Host>>, natives: &[String], frameworks: snapfire_fsr_ir::Frameworks, app: &Path, consts: Arc<snapfire_fsr_ir::ast::Consts>) -> Self {
    let files = crate::file_roots(app);
    let mut extensions = snapfire_fsr_ir::Extensions::standard();
    extensions.register("content.collection", snapfire_fsr_ir::Reach::Body, crate::collections_beside(app));
    for name in natives {
      extensions.register(name.clone(), snapfire_fsr_ir::Reach::Render, browser_half(name.clone()));
    }
    let interpreter = Interpreter::default().with_consts(Some(consts)).with_extensions(Arc::new(extensions)).with_catalogs(host.as_ref().and_then(|h| h.catalogs())).with_files(files).with_frameworks(frameworks);
    let hooks = Self { contract, actions, handlers, components, calls, interpreter, ctxs: RefCell::new(Vec::new()), current, records, host };
    hooks.reset();
    hooks
  }

  /// Forgets every ctx and its calls and installs the empty one as id 0.
  fn reset(&self) {
    self.ctxs.borrow_mut().clear();
    self.records.lock().clear();
    self.current.store(0, Ordering::Relaxed);
    let empty = self.build(CtxSpec { session: serde_json::Value::Null, params: BTreeMap::new(), query: BTreeMap::new(), input: serde_json::Value::Null, identity: None, locale: None, path: None, host: None, natives: Vec::new(), methods: Vec::new() }).expect("the empty ctx builds");
    self.ctxs.borrow_mut().push(Rc::new(empty));
  }

  fn build(&self, spec: CtxSpec) -> Result<MockCtx, String> {
    for stubbed in &spec.methods {
      let (service, method) = stubbed.split_once('.').unwrap_or((stubbed.as_str(), ""));
      crate::test::undeclared(&self.contract, service, method)?;
    }
    let session = match &spec.session {
      serde_json::Value::Null => ValueMap::default(),
      json => match json_to_value(json).map_err(|e| format!("session: {e}"))? {
        Value::Map(map) => map,
        _ => return Err("session must be an object".to_owned()),
      },
    };
    let identity = match spec.identity {
      Some(id) => {
        let claims = match &id.claims {
          serde_json::Value::Null => ValueMap::default(),
          json => match json_to_value(json).map_err(|e| format!("identity.claims: {e}"))? {
            Value::Map(map) => map,
            _ => return Err("identity.claims must be an object".to_owned()),
          },
        };
        Some(Identity::new(id.subject, claims))
      }
      None => None,
    };
    let input = match &spec.input {
      serde_json::Value::Null => None,
      json => Some(json_to_value(json).map_err(|e| format!("input: {e}"))?),
    };
    let id = self.ctxs.borrow().len() as u32;
    let transport = Arc::new(JsTransport { ctx: Some(id), current: self.current.clone(), calls: self.calls.clone(), records: self.records.clone() });
    let services = Services::builder().contract((*self.contract).clone()).default_transport(transport).build();
    let handle = services.bind(identity.clone(), Arc::new(snapfire_fsr_service::NoCredentials));
    let params: Params = spec.params.into_iter().collect();
    let query: Params = spec.query.into_iter().collect();
    let locale = self.locale_of(spec.locale.as_deref());
    let mut natives = snapfire_fsr_runtime::Natives::new();
    for named in &spec.natives {
      let module = named.split('.').next().unwrap_or_default().to_owned();
      if !module.is_empty() {
        natives.register(module.clone(), Arc::new(JsNative { ctx: Some(id), current: self.current.clone(), module, calls: self.calls.clone() }));
      }
    }
    let natives = snapfire_fsr_runtime::NativeHandle::new(Arc::new(natives));
    let config = self.host.as_ref().map(|h| h.public()).unwrap_or_default();
    let mut ctx = RequestCtx::anonymous(params);
    ctx.query = query;
    ctx.path = spec.path.unwrap_or_default();
    ctx.session = SessionCell::new(session, identity);
    ctx.locale = locale;
    ctx.locales = self.host.as_ref().map(|h| h.locales().supported).unwrap_or_else(|| vec!["en".to_owned()]);
    ctx.host = spec.host;
    ctx.config = config;
    ctx.services = handle;
    ctx.natives = natives;
    Ok(MockCtx { ctx, input, flow: snapfire_fsr_host::AuthFlow::new() })
  }

  /// The locale a ctx runs under: the one it names, else the host's default,
  /// else `en`, which is what a document without a `[locales]` section says.
  fn locale_of(&self, named: Option<&str>) -> snapfire_fsr_runtime::Locale {
    let default = self.host.as_ref().map(|h| h.locales().default.clone()).unwrap_or_else(|| "en".to_owned());
    match named {
      Some(tag) => snapfire_fsr_runtime::Locale::new(tag, tag == default),
      None => snapfire_fsr_runtime::Locale::new(default, true),
    }
  }

  fn get(&self, id: u32) -> Result<Rc<MockCtx>, String> {
    self.ctxs.borrow().get(id as usize).cloned().ok_or_else(|| format!("no ctx {id}"))
  }
}

fn json_response(status: u16, json: serde_json::Value) -> FetchResponse {
  FetchResponse::new(status, json.to_string())
}

/// The `303` a form post is answered with, as the host answers it.
fn see_other(location: &str) -> FetchResponse {
  FetchResponse::new(303, String::new()).header("location", location)
}

fn header_of<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
  headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
}

/// Why a lowered action did not answer a value: the status, the failure kind and its message.
struct ActionFailed {
  status: u16,
  kind: String,
  message: String,
}

impl ActionFailed {
  fn new(status: u16, kind: &str, message: String) -> Self {
    Self { status, kind: kind.to_owned(), message }
  }

  /// The JSON failure a caller that is not a browser's form is answered.
  fn response(&self) -> FetchResponse {
    json_response(self.status, serde_json::json!({ "kind": self.kind, "message": self.message }))
  }
}

/// `headers` as the host reads them. A pair that is not a valid header is left out.
fn header_map(headers: &[(String, String)]) -> http::HeaderMap {
  let mut map = http::HeaderMap::new();
  for (name, value) in headers {
    if let (Ok(name), Ok(value)) = (http::HeaderName::from_bytes(name.as_bytes()), http::HeaderValue::from_str(value)) {
      map.append(name, value);
    }
  }
  map
}

fn is_form(headers: &[(String, String)]) -> bool {
  header_of(headers, "content-type").is_some_and(|value| value.starts_with("application/x-www-form-urlencoded"))
}

/// Where a form post lands again: the `Referer`'s path on this origin, else
/// `/`, carrying the fragment the action's own query asked for.
fn back_to(headers: &[(String, String)], query: &str) -> String {
  let back = header_of(headers, "referer").and_then(snapfire_fsr_host::referer_path).unwrap_or_else(|| "/".to_owned());
  match snapfire_fsr_host::fragment_of(query) {
    Some(slot) => snapfire_fsr_host::with_fragment(&back, slot.as_deref()),
    None => back,
  }
}

impl Hooks for SpecHooks {
  fn ctx(&self, spec: &str) -> Result<u32, String> {
    let spec: CtxSpec = serde_json::from_str(spec).map_err(|e| format!("ctx: {e}"))?;
    let built = self.build(spec)?;
    let mut ctxs = self.ctxs.borrow_mut();
    ctxs.push(Rc::new(built));
    Ok(ctxs.len() as u32 - 1)
  }

  fn use_ctx(&self, id: u32) -> Result<(), String> {
    self.get(id)?;
    self.current.store(id, Ordering::Relaxed);
    Ok(())
  }

  fn session(&self, id: u32) -> Result<String, String> {
    let (session, _) = self.get(id)?.ctx.session.snapshot();
    Ok(value_to_json(&Value::Map(session)).to_string())
  }

  fn locale(&self, id: u32) -> Result<String, String> {
    Ok(self.get(id)?.ctx.locale.tag.clone())
  }

  fn calls(&self, id: u32) -> Result<String, String> {
    self.get(id)?;
    let calls = self.records.lock().get(&id).cloned().unwrap_or_default();
    Ok(value_to_json(&Value::seq(calls)).to_string())
  }

  fn ext(&self, name: &str, args: &str, locale: &str) -> Result<String, String> {
    let json: serde_json::Value = serde_json::from_str(args).map_err(|e| format!("{name}: {e}"))?;
    let args = match json_to_value(&json).map_err(|e| format!("{name}: {e}"))? {
      Value::Seq(items) => items,
      _ => return Err(format!("{name}: arguments must be an array")),
    };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i128);
    let ambient = snapfire_fsr_ir::Ambient::default().locale(locale.to_owned()).now(now).catalogs(self.interpreter.catalogs().cloned());
    let value = self.interpreter.extensions().call(name, &ambient, &args).map_err(|f| f.message)?;
    // `Intl` reads the answer with `JSON.parse`, so it gets JavaScript's JSON, which carries no tag for a whole-number float. `Temporal` decodes the wire form, which keeps a Temporal value's type.
    if name.starts_with("temporal.") {
      return Ok(value_to_json(&value).to_string());
    }
    snapfire_fsr_core::json::stringify(&value, "", snapfire_fsr_core::json::Integers::Digits).map_err(|e| format!("{name}: {}", e.0))
  }

  fn render(&self, module: &str, props: &str) -> Result<Option<String>, String> {
    let Some(component) = self.components.get(module).cloned() else { return Ok(None) };
    let json: serde_json::Value = serde_json::from_str(props).map_err(|e| format!("props: {e}"))?;
    let mut props = match json_to_value(&json).map_err(|e| format!("props: {e}"))? {
      Value::Map(map) => map,
      Value::Null => ValueMap::default(),
      _ => return Err("props must be an object".to_owned()),
    };
    if let Ok(current) = self.get(self.current.load(Ordering::Relaxed)) {
      props.entry("locale".to_owned()).or_insert_with(|| Value::str(current.ctx.locale.tag.clone()));
    }
    let rendered = match component.owner.hydrates() {
      true => self.interpreter.render_island(module, &component, &props, &self.components),
      false => self.interpreter.render_module(module, &component, &props, &self.components),
    }
    .map_err(|f| format!("rendering {module}: {}", f.message))?;
    let hoisted = value_to_json(&Value::Map(rendered.hoisted.clone()));
    let html = if rendered.islands.is_empty() && rendered.places.is_empty() { rendered.html } else { snapfire_fsr_payload::html_serialize(&snapfire_fsr_core::Node::Seq(snapfire_fsr_ir::rendered_nodes(&rendered))) };
    Ok(Some(serde_json::json!({ "html": html, "hoisted": hoisted }).to_string()))
  }

  fn fetch(&self, method: String, url: String, body: Option<String>, headers: Vec<(String, String)>) -> LocalBoxFuture<'static, FetchResponse> {
    let target = url.strip_prefix("http://localhost").unwrap_or(&url).to_owned();
    let (path, query) = target.split_once('?').map(|(p, q)| (p.to_owned(), q.to_owned())).unwrap_or((target.clone(), String::new()));
    let mock = match self.get(self.current.load(Ordering::Relaxed)) {
      Ok(mock) => mock,
      Err(m) => return Box::pin(async move { json_response(500, serde_json::json!({ "kind": "internal", "message": m })) }),
    };
    let middleware = self.handlers.2.clone();
    let interpreter = self.interpreter.clone();
    let hooks = self.clone_for_fetch();
    Box::pin(async move {
      let Some(body_ir) = middleware else {
        let target = if query.is_empty() { path.clone() } else { format!("{path}?{query}") };
        return hooks.dispatch(method, path, query, target, body, headers).await;
      };
      let mut ctx = mock.ctx.clone();
      ctx.params = Params::new();
      ctx.query = parse_query(&query);
      ctx.path = path.clone();
      let input = snapfire_fsr_host::middleware_request(&method, &path, &query, None, Default::default());
      let run = move |ctx: snapfire_fsr_runtime::RequestCtx| -> futures_util::future::BoxFuture<'static, Result<Value, snapfire_fsr_runtime::ActionError>> {
        Box::pin(async move { interpreter.run(&body_ir, &ctx, Some(input)).await.map(|outcome| outcome.value).map_err(|fail| snapfire_fsr_runtime::ActionError::new(fail.kind, fail.message)) })
      };
      let serve = |target: snapfire_fsr_runtime::Target| {
        let (method, body, headers) = (method.clone(), body.clone(), headers.clone());
        let hooks = &hooks;
        async move {
          let asked = if target.query.is_empty() { target.path.clone() } else { format!("{}?{}", target.path, target.query) };
          let answered = hooks.dispatch(method, target.path, target.query, asked, body, headers).await;
          let mut head = snapfire_fsr_runtime::HttpResponse::new(answered.status);
          head.headers = answered.headers;
          Ok((head, answered.body))
        }
      };
      let after = ctx.after.clone();
      let passed = snapfire_fsr_runtime::drive_middleware(ctx, &query, run, serve).await;
      for work in after.take() {
        work.await;
      }
      match passed {
        Ok(snapfire_fsr_runtime::Passed::Continue) => {
          let target = if query.is_empty() { path.clone() } else { format!("{path}?{query}") };
          hooks.dispatch(method, path, query, target, body, headers).await
        }
        Ok(snapfire_fsr_runtime::Passed::Route(head, body)) => {
          let mut response = FetchResponse::new(head.status, body);
          response.headers = head.headers;
          response
        }
        Ok(snapfire_fsr_runtime::Passed::Answer(answered)) => {
          let mut response = FetchResponse::new(answered.status, String::from_utf8_lossy(&answered.body).into_owned());
          response.headers = answered.headers;
          response
        }
        Err(e) => json_response(e.kind.http_status(), serde_json::json!({ "kind": e.kind.as_str(), "message": e.message })),
      }
    })
  }
}

impl SpecHooks {
  /// The parts of the hooks a fetch needs once the middleware has run.
  fn clone_for_fetch(&self) -> FetchHooks {
    FetchHooks { actions: self.actions.clone(), handlers: self.handlers.clone(), contract: self.contract.clone(), interpreter: self.interpreter.clone(), current_ctx: self.get(self.current.load(Ordering::Relaxed)).ok(), host: self.host.clone() }
  }
}

struct FetchHooks {
  actions: Actions,
  handlers: Handlers,
  contract: Arc<Contract>,
  interpreter: Interpreter,
  current_ctx: Option<Rc<MockCtx>>,
  host: Option<Arc<Host>>,
}

impl FetchHooks {
  async fn dispatch(&self, method: String, path: String, query: String, target: String, body: Option<String>, headers: Vec<(String, String)>) -> FetchResponse {
    if method == "POST" {
      if let Some(module) = path.strip_prefix("/_sf/island/").map(snapfire_fsr_host::percent_decoded) {
        let Some(host) = &self.host else {
          return json_response(500, serde_json::json!({ "kind": "internal", "message": "an island step needs the configuration beside the app" }));
        };
        let locale = self.current_ctx.as_ref().map(|c| c.ctx.locale.tag.clone()).unwrap_or_default();
        let lowered = host.lowered();
        let step = match snapfire_fsr_host::island_step(lowered.as_deref(), &module, body.as_deref().unwrap_or("").as_bytes(), &locale) {
          Ok(step) => step,
          Err((status, json)) => return json_response(status.as_u16(), json),
        };
        for (id, input) in &step.acts {
          if let Err(failed) = self.run_action(id, input.clone(), false).await {
            return failed.response();
          }
        }
        return json_response(200, step.json());
      }
    }
    if path.starts_with("/auth/") {
      return self.auth(method, path, query, body, headers).await;
    }
    let action = path.strip_prefix("/_sf/action/").map(snapfire_fsr_host::percent_decoded);
    let Some(id) = action.filter(|_| method == "POST") else {
      if let Some(found) = self.handlers.1.match_request(&method, &path) {
        return self.handler(found.id, found.params, query, body, &headers).await;
      }
      let allowed = self.handlers.1.allowed(&path);
      if !allowed.is_empty() {
        return FetchResponse::new(405, format!("{method} {path} takes {}", allowed.join(", "))).header("allow", &allowed.join(", "));
      }
      return self.page(method, path, query, target, headers).await;
    };
    let Some(mock) = self.current_ctx.clone() else {
      return json_response(500, serde_json::json!({ "kind": "internal", "message": "no current ctx" }));
    };
    let header_map = header_map(&headers);
    let multipart = snapfire_fsr_host::multipart_boundary(&header_map);
    let form = multipart.is_some() || is_form(&headers);
    let answers_json = snapfire_fsr_host::wants_json(&header_map);
    let mut posted = ValueMap::default();
    let input = if form {
      match snapfire_fsr_host::form_input(body.as_deref().unwrap_or("").as_bytes(), multipart.as_deref(), 0).await {
        Ok((fields, _)) => {
          posted = snapfire_fsr_host::typed_back(&fields);
          Value::Map(fields)
        }
        Err((status, answer)) => return json_response(status.as_u16(), answer),
      }
    } else {
      match body.as_deref().map(serde_json::from_str::<serde_json::Value>) {
        Some(Ok(json)) => match json_to_value(&json) {
          Ok(value) => value,
          Err(e) => return json_response(400, serde_json::json!({ "kind": "invalid", "message": format!("invalid action input: {e}") })),
        },
        Some(Err(e)) => return json_response(400, serde_json::json!({ "kind": "invalid", "message": format!("invalid action input: {e}") })),
        None => mock.input.clone().unwrap_or(Value::Null),
      }
    };
    match self.run_action(&id, input, form).await {
      Ok((_, Some(to))) if form && !answers_json => match snapfire_fsr_host::fragment_of(&query) {
        Some(slot) => see_other(&snapfire_fsr_host::with_fragment(&to, slot.as_deref())),
        None => see_other(&to),
      },
      Ok(_) if form && !answers_json => see_other(&back_to(&headers, &query)),
      Ok((value, to)) => match to {
        Some(to) => json_response(200, value_to_json(&value)).header("x-sf-redirect", &to),
        None => json_response(200, value_to_json(&value)),
      },
      Err(failed) if form && !answers_json => {
        let mut failure = ValueMap::default();
        failure.insert("kind".to_owned(), Value::str(failed.kind));
        failure.insert("message".to_owned(), Value::str(failed.message));
        failure.insert("fields".to_owned(), Value::Map(posted));
        mock.ctx.session.insert(snapfire_fsr_runtime::FAILURE_KEY, Value::Map(failure));
        see_other(&back_to(&headers, &query))
      }
      Err(failed) => failed.response(),
    }
  }

  /// A lowered action run under the current ctx: the input read against the
  /// action's declared type, as text when `form`, then the body, answering
  /// its value and the path it redirected to.
  async fn run_action(&self, id: &str, mut input: Value, form: bool) -> Result<(Value, Option<String>), ActionFailed> {
    let Some((input_type, body_ir)) = self.actions.get(id).cloned() else {
      return Err(ActionFailed::new(501, "internal", format!("`{id}` is not a lowered action; a test can only call what the build lowered")));
    };
    let Some(mock) = self.current_ctx.clone() else {
      return Err(ActionFailed::new(500, "internal", "no current ctx".to_owned()));
    };
    match input_type {
      Some(name) => {
        let ty = Type::Named(name);
        match form {
          true => self.contract.conform_text(&ty, &mut input),
          false => self.contract.conform(&ty, &mut input),
        }
        if let Err(e) = self.contract.check_value(&ty, &input, "input") {
          return Err(ActionFailed::new(400, "invalid", e.to_string()));
        }
      }
      None if form => snapfire_fsr_service::last_of_each_repeated(&mut input),
      None => {}
    }
    let ran = self.interpreter.run(&body_ir, &mock.ctx, Some(input)).await;
    for work in mock.ctx.after.take() {
      work.await;
    }
    match ran {
      Ok(outcome) => Ok((outcome.value, outcome.redirected)),
      Err(fail) => Err(ActionFailed::new(fail.kind.http_status(), fail.kind.as_str(), fail.message)),
    }
  }

  /// The identity routes through the host, against the spec's own session, so
  /// a spec signs in the way a browser does and every later render sees the
  /// identity the flow settled. A redirect comes back as it does at the edge,
  /// which the spec follows itself.
  async fn auth(&self, method: String, path: String, query: String, body: Option<String>, headers: Vec<(String, String)>) -> FetchResponse {
    let Some(host) = self.host.clone() else {
      return json_response(500, serde_json::json!({ "kind": "internal", "message": "the identity routes need the configuration beside the app" }));
    };
    let Some(mock) = self.current_ctx.clone() else {
      return FetchResponse::new(500, "no current ctx");
    };
    let answered = host.auth_call(&mock.flow, &method, &path, &query, body.unwrap_or_default().as_bytes(), &headers, mock.ctx.session.clone()).await;
    let Some((status, headers, text)) = answered else {
      let message = format!("{method} {path}: this application mounts no identity provider or that is not one of its four routes");
      return json_response(404, serde_json::json!({ "kind": "not_found", "message": message }));
    };
    let mut response = FetchResponse::new(status, text);
    for (name, value) in headers {
      response = response.header(name, value);
    }
    response
  }

  /// A lowered handler run under the current ctx with the matched params, the
  /// URL's query and the request body as its input, a form body read as the
  /// host reads it.
  async fn handler(&self, id: String, params: Params, query: String, body: Option<String>, headers: &[(String, String)]) -> FetchResponse {
    let Some((input_type, body_ir)) = self.handlers.0.get(&id).cloned() else {
      return json_response(501, serde_json::json!({ "kind": "internal", "message": format!("`{id}` is not a lowered handler") }));
    };
    let Some(mock) = self.current_ctx.clone() else {
      return json_response(500, serde_json::json!({ "kind": "internal", "message": "no current ctx" }));
    };
    let multipart = snapfire_fsr_host::multipart_boundary(&header_map(headers));
    let form = multipart.is_some() || is_form(headers);
    let mut input = if form {
      match snapfire_fsr_host::form_input(body.as_deref().unwrap_or("").as_bytes(), multipart.as_deref(), 0).await {
        Ok((fields, _)) => Value::Map(fields),
        Err((status, answer)) => return json_response(status.as_u16(), answer),
      }
    } else {
      match body.as_deref().filter(|b| !b.is_empty()).map(serde_json::from_str::<serde_json::Value>) {
        Some(Ok(json)) => snapfire_fsr_core::json::to_value(&json),
        Some(Err(e)) => return json_response(400, serde_json::json!({ "kind": "invalid", "message": format!("invalid request body: {e}") })),
        None => Value::Null,
      }
    };
    match input_type {
      Some(name) => {
        let ty = Type::Named(name);
        match form {
          true => self.contract.conform_text(&ty, &mut input),
          false => self.contract.conform(&ty, &mut input),
        }
        if let Err(e) = self.contract.check_value(&ty, &input, "input") {
          return json_response(400, serde_json::json!({ "kind": "invalid", "message": e.to_string() }));
        }
      }
      None if form => snapfire_fsr_service::last_of_each_repeated(&mut input),
      None => {}
    }
    let mut ctx = mock.ctx.clone();
    ctx.params = params;
    ctx.query = parse_query(&query);
    let ran = self.interpreter.run(&body_ir, &ctx, Some(input)).await;
    for work in ctx.after.take() {
      work.await;
    }
    match ran {
      Ok(outcome) => match snapfire_fsr_core::json::stringify(&outcome.value, "", snapfire_fsr_core::json::Integers::Digits) {
        Ok(text) => FetchResponse::new(200, text),
        Err(e) => json_response(500, serde_json::json!({ "kind": "internal", "message": e.0 })),
      },
      Err(fail) => json_response(fail.kind.http_status(), serde_json::json!({ "kind": fail.kind.as_str(), "message": fail.message })),
    }
  }

  /// A route rendered by the host under the current ctx: the document; the wire payload when the query carries `__payload`; one segment as markup when it carries `__fragment`. A payload is intercepted the way the host would when the navigator says where it comes from.
  async fn page(&self, method: String, path: String, query: String, target: String, headers: Vec<(String, String)>) -> FetchResponse {
    let Some(host) = self.host.clone() else {
      let message = format!("fsr test answers POST /_sf/action/<id>, and GET of a route when config/fsr.common.toml is beside the app; not {method} {path}");
      return json_response(404, serde_json::json!({ "kind": "not_found", "message": message }));
    };
    if method != "GET" {
      return FetchResponse::new(405, format!("{method} {path}: a route is fetched with GET"));
    }
    let Some(mock) = self.current_ctx.clone() else {
      return FetchResponse::new(500, "no current ctx");
    };
    let session = mock.ctx.session.clone();
    let fragment = snapfire_fsr_host::fragment_of(&query);
    let mode = if snapfire_fsr_host::payload_of(&query) {
      RenderMode::Payload
    } else if let Some(slot) = fragment {
      RenderMode::Fragment(slot)
    } else {
      RenderMode::Html
    };
    let header = |name: &str| headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str());
    let (from, into) = (header("x-sf-from"), header("x-sf-into"));
    let rendered = if mode == RenderMode::Payload && (from.is_some() || into.is_some()) {
      host.render_navigation_with_status(&target, from, into, session.clone(), Some(&mock.ctx.locale.tag)).await
    } else {
      host.render_with_status(&target, mode.clone(), session.clone(), Some(&mock.ctx.locale.tag)).await
    };
    match rendered {
      Ok((status, body)) => FetchResponse::new(status.as_u16(), body),
      Err(HostError::NoSlot(name)) => FetchResponse::new(404, format!("no slot named `{name}` on this route")),
      Err(HostError::NotFound(path)) => match host.render_not_found(&target, mode, session).await {
        Ok(Some(chunks)) => FetchResponse::new(404, chunks.collect::<Vec<String>>().await.concat()),
        Ok(None) => FetchResponse::new(404, format!("no route: {path}")),
        Err(e) => FetchResponse::new(500, e.to_string()),
      },
      Err(e) => FetchResponse::new(500, e.to_string()),
    }
  }
}

#[cfg(test)]
mod dev_build_tests {
  use super::*;

  #[test]
  fn the_spec_config_names_only_the_spec_patterns_a_file_under_tests_matches() {
    let app = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-spec-patterns-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&app);
    std::fs::create_dir_all(app.join("tests/book")).unwrap();
    assert!(spec_patterns(&app).unwrap().is_empty());
    std::fs::write(app.join("tests/book/page.spec.tsx"), "").unwrap();
    assert_eq!(spec_patterns(&app).unwrap(), ["tests/**/*.spec.tsx"]);
    std::fs::write(app.join("tests/plain.spec.ts"), "").unwrap();
    assert_eq!(spec_patterns(&app).unwrap(), ["tests/**/*.spec.tsx", "tests/**/*.spec.ts"]);
    std::fs::remove_dir_all(&app).unwrap();
  }

  /// Answers `/pkg@<v>` with an esm.sh stub and the module it names with `export const version = "<v>";`, from a thread, at the address it returns.
  fn registry() -> String {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let host = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
      for stream in listener.incoming().flatten() {
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut first = String::new();
        reader.read_line(&mut first).unwrap();
        let path = first.split_whitespace().nth(1).unwrap_or("/").to_owned();
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap() > 0 && line != "\r\n" {
          line.clear();
        }
        let version = path.trim_start_matches("/pkg@").split(['/', '?']).next().unwrap_or("").to_owned();
        let body = match path.contains("/es2022/") {
          true => format!("export const version = \"{version}\";\n"),
          false => format!("export * from \"/pkg@{version}/X/es2022/pkg.development.bundle.mjs\";\n"),
        };
        let mut stream = stream;
        write!(stream, "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).unwrap();
      }
    });
    host
  }

  #[test]
  fn a_test_vendor_manifest_of_an_older_format_is_not_trusted() {
    let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-test-vendor-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("manifest.json");
    std::fs::write(&path, r#"{"entries":{"react":["https://esm.sh/react@19.3.1?dev","react/react.development.bundle.mjs"]}}"#).unwrap();
    assert!(TestVendor::read(&path).entries.is_empty());
    std::fs::write(&path, format!(r#"{{"format":{TEST_VENDOR_FORMAT},"entries":{{"react":["u","f"]}}}}"#)).unwrap();
    assert_eq!(TestVendor::read(&path).entries.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
  }

  #[test]
  fn a_new_version_of_a_package_replaces_the_bundle_an_earlier_one_left() {
    let host = registry();
    let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-dev-build-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let client = fibre_http::SyncClient::new();
    for version in ["18.3.1", "19.3.1"] {
      let file = fetch_bundle_from(&client, &host, &format!("{host}/pkg@{version}?target=es2022&bundle&dev"), &dir, "pkg").unwrap();
      assert_eq!(std::fs::read_to_string(dir.join(file)).unwrap(), format!("export const version = \"{version}\";\n"));
    }
    let _ = std::fs::remove_dir_all(&dir);
  }

  #[test]
  fn each_vendored_framework_gets_its_development_build() {
    let vendored: VendorManifest = serde_json::from_str(r#"{"packages":{"vue":{"version":"3.5.13","entries":{"vue":"vue/vue.bundle.mjs"}},"react":{"version":"19.1.0","entries":{"react":"react/react.bundle.mjs","react/jsx-runtime":"react/jsx-runtime.bundle.mjs"}}}}"#).unwrap();
    let builds = dev_builds(&vendored, &serde_json::Map::new(), None);
    assert_eq!(
      builds,
      [
        ("react".to_owned(), format!("{ESM_HOST}/react@19.1.0?target=es2022&bundle&dev")),
        ("react/jsx-runtime".to_owned(), format!("{ESM_HOST}/react@19.1.0/jsx-runtime?target=es2022&bundle&dev")),
        ("vue".to_owned(), format!("{ESM_HOST}/vue@3.5.13?target=es2022&bundle&dev")),
      ]
    );
  }

  #[test]
  fn a_shell_served_framework_shares_its_own_packages_and_no_other_frameworks() {
    let shell: crate::ShellContract = serde_json::from_str(r#"{"version":1,"frameworks":{"react":"19.1.0","react-dom":"19.1.0","vue":"3.5.13"}}"#).unwrap();
    let served: serde_json::Map<String, serde_json::Value> = serde_json::from_str(r#"{"react":"/r","react-dom/client":"/d","vue":"/v"}"#).unwrap();
    let builds = dev_builds(&VendorManifest::default(), &served, Some(&shell));
    assert_eq!(
      builds,
      [
        ("react".to_owned(), format!("{ESM_HOST}/react@19.1.0?target=es2022&bundle&dev")),
        ("react-dom/client".to_owned(), format!("{ESM_HOST}/react-dom@19.1.0/client?target=es2022&bundle&dev&external=react")),
        ("vue".to_owned(), format!("{ESM_HOST}/vue@3.5.13?target=es2022&bundle&dev")),
      ]
    );
  }
}
