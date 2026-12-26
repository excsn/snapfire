use crate::assets::Emitted;
use crate::compiler::{Compiler, Dialect, MapRequest, Markup, Minify, Output};
use crate::config::{Jsx, MapMode, MapOptions, TsConfig};
use crate::graph::Graph;
use crate::importmap::ImportMap;
use crate::sources;
use crate::transforms::{AssetUrls, Import};
use anyhow::{Context, Result};
use base64::Engine;
use browserslist::{Opts, execute};
use lightningcss::targets::Browsers;
use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Emitted for a packager to consume: what this build produced, in the output directory's own
/// terms. Every field is something already resolved during the build, so a tool reading it never
/// has to reparse the output to rediscover it.
const BUILD_FACTS: &str = ".snapfire-build.json";

/// The suffix a minified twin carries, which `with_min` inserts before the extension.
const MIN_SUFFIX: &str = ".min";

#[non_exhaustive]
pub struct Options {
  pub root: PathBuf,
  pub config_path: PathBuf,
  pub out_dir_flag: Option<PathBuf>,
  pub strip_log: bool,
  pub strip_debug: bool,
  pub copy_assets: bool,
  pub source_map: bool,
  pub inline_source_map: bool,
  pub minify: Option<Minify>,
  pub declaration: bool,
  /// Prefix for the URLs the preload manifest names. Absent keeps the manifest in the output
  /// directory's own terms, which is what keeps a build usable at any mount point.
  pub public_path: Option<String>,
  /// What the names of CSS module classes are worked out under, besides each module's path: a name for this build among those that share a document.
  pub css_module_scope: Option<String>,
  /// The module whose `localeTag()` a formatter written without a locale takes.
  pub locale_from: Option<String>,
  /// The module every `Intl` call and every `toLocaleString`, `toLocaleDateString`, `toLocaleTimeString` and `localeCompare` call goes through.
  pub intl_replay: Option<String>,
  pub import_map: Option<PathBuf>,
  /// A directory whose files are read in place of the root's at the same relative path. A file
  /// the config's `files` names may exist in the overlay alone; every other file is the root's.
  pub overlay: Option<PathBuf>,
  /// The driver's asset map, relative to the root. With one, every image and
  /// font a module or a stylesheet names is rewritten from its row and none is
  /// emitted here; a reference the map does not name fails the source and is
  /// reported, under `--driven`, for the driver to define.
  pub asset_map: Option<PathBuf>,
  /// The driver owns the framework plugins and the build asks it for each, under `--driven`.
  pub driven: bool,
  /// The classes file a stylesheet using Tailwind reads, relative to the root.
  pub tailwind_classes: Option<PathBuf>,
  /// Classes stylesheets outside this build define, one per line, relative to the root: a site's
  /// shell's. A class it lists is not reported as unknown.
  pub defined_classes: Option<PathBuf>,
  /// The vendor tree a stylesheet using Tailwind reads classes from, relative to the root, with
  /// the URL prefix the import map names it under.
  pub tailwind_vendor: Option<(PathBuf, String)>,
  /// Per extension, the compiler file the plugin boots in place of the one it carries.
  pub plugin_compilers: BTreeMap<String, PathBuf>,
  /// Writes the classes the sources name to `tailwind.classes` in the output directory, so a
  /// package carries its class list to the applications that vendor it.
  pub emit_tailwind_classes: bool,
}

/// Everything a rebuild needs to reuse without re-reading the config.
#[non_exhaustive]
pub struct Build {
  pub out_dir: PathBuf,
  pub root_dir: PathBuf,
  pub files: Vec<PathBuf>,
  pub search_bases: Vec<PathBuf>,
  pub include_patterns: Vec<String>,
  pub map_options: MapOptions,
  /// Whether a `.d.ts` is emitted beside each TypeScript output, from the flag or from `tsconfig`.
  pub declaration: bool,
  pub compiler: Compiler,
  pub claimed: HashMap<PathBuf, PathBuf>,
  /// Bare specifiers the emitted modules carry. A browser cannot resolve these on its own, so the
  /// page has to supply an import map covering every one of them.
  pub externals: Vec<String>,
  /// The sources that carry each external, so a map that cannot resolve one names who asked for it.
  pub importers: BTreeMap<String, BTreeSet<String>>,
  pub graph: Graph,
  /// Every relative specifier the output carries, by the module that names it.
  /// Checked once every job and every asset of a pass has landed, since only
  /// then is it known which targets exist and what each one exports. A module
  /// compiled again replaces its own entry; the rest stay, so a module that
  /// stops exporting a name is checked against importers that did not change.
  pub references: BTreeMap<PathBuf, Vec<Import>>,
  /// Every image and font the output names, by where it was emitted.
  pub assets: BTreeMap<PathBuf, Emitted>,
  /// The sources that named an asset the map does not define, with the assets.
  /// Such a source is not written until the driver defines them.
  pub misses: BTreeMap<PathBuf, Vec<PathBuf>>,
  /// The modules and stylesheets that named each asset, so a changed image
  /// recompiles what points at it.
  asset_importers: HashMap<PathBuf, BTreeSet<PathBuf>>,
  /// The stylesheets that read each file while Tailwind expanded them: the classes file and
  /// every stylesheet they import.
  style_readers: HashMap<PathBuf, BTreeSet<PathBuf>>,
  /// For each stylesheet that uses Tailwind, the listed classes that are neither utilities nor
  /// defined in it, with the modules using each.
  tailwind_unknown: BTreeMap<PathBuf, Vec<(String, String)>>,
  /// For each stylesheet that does not, the classes its selectors name.
  plain_classes: BTreeMap<PathBuf, BTreeSet<String>>,
  /// `Options::defined_classes` under the root, read each time the unknown classes are reported.
  defined_elsewhere: Option<PathBuf>,
  /// The classes each script and each plugin source names where a class goes, read when a
  /// stylesheet uses Tailwind, so islands the driver never listed get their utilities.
  source_classes: BTreeMap<PathBuf, Vec<String>>,
  /// The specifiers each script imports, read beside its classes, for the vendored modules they
  /// reach.
  source_imports: BTreeMap<PathBuf, Vec<String>>,
  /// The classes the vendored modules the sources import name, each package's list in place of its modules.
  vendor_classes: Vec<(String, String)>,
  /// The paths a `refresh` is working on, outermost first.
  refreshing: HashSet<PathBuf>,
  surfaces: HashMap<PathBuf, Surface>,
  pub emitted: usize,
  pub has_error: bool,
  /// The framework compilers this build spawned, kept alive for its whole
  /// length and, under `--watch`, across every rebuild.
  pub(crate) plugins: crate::plugin::Plugins,
  /// What a plugin answered for each of its sources, by path.
  compiled: HashMap<PathBuf, snapfire_compiler_wire::Compiled>,
  /// What each plugin source compiled to last time, keyed by what went into
  /// it, so a rebuild sends the worker only what changed. Read from and
  /// written to `.snapfire-plugin-cache.json` in the output directory, so a
  /// cold build has it too.
  pub(crate) plugin_cache: HashMap<PathBuf, PluginCached>,
  /// Files a plugin read beside a source, a `<style src>` among them, and the
  /// sources that read each, so a change to one recompiles the other.
  plugin_deps: HashMap<PathBuf, Vec<PathBuf>>,
  /// How many plugin sources this build answered from the cache, of how many it had.
  plugin_hits: (usize, usize),
}

/// One cache entry: the key everything that went into the compile hashes to,
/// the sibling files it read (by the specifier the source wrote and where it
/// resolved) and what came out.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct PluginCached {
  key: u64,
  #[serde(default)]
  deps: Vec<(String, PathBuf)>,
  compiled: snapfire_compiler_wire::Compiled,
}

const PLUGIN_CACHE: &str = ".snapfire-plugin-cache.json";

#[derive(Clone, Copy)]
enum Asset {
  Script {
    dialect: Dialect,
    markup: Markup,
    out_ext: &'static str,
  },
  Style,
  /// A source no front end here reads: a framework compiler answers it and the
  /// module it hands back goes through the script path like any other.
  Plugin {
    ext: &'static str,
  },
}

/// Where a job's text comes from. A plugin's answer never reaches disk, so the
/// module it produced travels with the job rather than being read back.
#[derive(Clone)]
enum Supplied {
  /// Read by the compiler from the path the job names.
  File,
  /// A module a plugin handed back, in the dialect it says it wrote.
  Module { source: String, dialect: Dialect },
  /// A plugin's stylesheet, already scoped by whoever produced it.
  Style { source: String },
}

/// MDX and markdown: compiled from the TSX module `fsr build` writes for each
/// into the overlay, never from the file itself.
pub const WRITTEN_BY_FSR: [&str; 2] = ["mdx", "md"];

pub fn classify(path: &Path) -> bool {
  asset(path).is_some() && !written_by_fsr(path)
}

/// Whether `path` is MDX or markdown, an input only when the overlay holds the module fsr wrote for it.
pub fn written_by_fsr(path: &Path) -> bool {
  path.extension().and_then(|e| e.to_str()).is_some_and(|ext| WRITTEN_BY_FSR.contains(&ext.to_ascii_lowercase().as_str()))
}

fn asset(path: &Path) -> Option<Asset> {
  let name = path.file_name()?.to_str()?;

  if name.ends_with(".d.ts") || name.ends_with(".d.tsx") {
    return None;
  }

  if let Some(ext) = crate::plugin::plugin_ext(path) {
    return Some(Asset::Plugin { ext });
  }

  let ext = path.extension()?.to_str()?.to_ascii_lowercase();

  match ext.as_str() {
    "ts" => Some(Asset::Script {
      dialect: Dialect::TypeScript,
      markup: Markup::Denied,
      out_ext: "js",
    }),
    "tsx" => Some(Asset::Script {
      dialect: Dialect::TypeScript,
      markup: Markup::Allowed,
      out_ext: "js",
    }),
    "js" | "jsx" => Some(Asset::Script {
      dialect: Dialect::JavaScript,
      markup: Markup::Allowed,
      out_ext: "js",
    }),
    "mjs" => Some(Asset::Script {
      dialect: Dialect::JavaScript,
      markup: Markup::Allowed,
      out_ext: "mjs",
    }),
    "css" => Some(Asset::Style),
    ext if WRITTEN_BY_FSR.contains(&ext) => Some(Asset::Script {
      dialect: Dialect::TypeScript,
      markup: Markup::Allowed,
      out_ext: "js",
    }),
    _ => None,
  }
}

pub fn full(opts: &Options, banner: bool) -> Result<Build> {
  let tsconfig = TsConfig::load(&opts.config_path)?;
  let compiler_options = tsconfig.compiler_options.unwrap_or_default();

  crate::config::check_target(compiler_options.target.as_deref())?;

  let map_options = MapOptions::resolve(&compiler_options, opts.source_map, opts.inline_source_map)?;
  let jsx = Jsx::resolve(&compiler_options)?;
  let declaration = opts.declaration || compiler_options.declaration.unwrap_or(false);

  let config_dir = opts
    .config_path
    .parent()
    .filter(|p| !p.as_os_str().is_empty())
    .unwrap_or(Path::new("."))
    .canonicalize()
    .with_context(|| format!("Failed to resolve the directory holding {:?}", opts.config_path))?;

  let aliases = crate::config::Aliases::resolve(&config_dir, &compiler_options)?;

  let out_dir = match (&opts.out_dir_flag, compiler_options.out_dir) {
    (Some(flag), _) => opts.root.join(flag),
    (None, Some(configured)) => config_dir.join(configured),
    (None, None) => opts.root.join("dist"),
  };

  // Resolving the output directory must not create it, so a run with nothing to
  // compile leaves the tree as it found it. A directory that is not there yet
  // excludes nothing from the source walk, which is all `select` wants it for.
  let out_dir = match out_dir.canonicalize() {
    Ok(resolved) => resolved,
    Err(_) => std::path::absolute(&out_dir)
      .with_context(|| format!("Failed to resolve absolute path of {:?}", out_dir))?,
  };

  let overlay_dir = opts.overlay.as_ref().map(|o| opts.root.join(o));
  let mirrored = opts.root.canonicalize().unwrap_or_else(|_| opts.root.clone());
  let selection = sources::select(sources::Request {
    config_dir: &config_dir,
    out_dir: &out_dir,
    files: tsconfig.files,
    include: tsconfig.include,
    exclude: tsconfig.exclude,
    root_dir: compiler_options.root_dir,
    is_input: &|path| classify(path) || (written_by_fsr(path) && overlay_dir.as_deref().is_some_and(|dir| path.strip_prefix(&mirrored).is_ok_and(|rel| dir.join(rel).is_file()))),
    overlay: overlay_dir.as_deref().map(|dir| (mirrored.as_path(), dir)),
  })?;

  let targets = Browsers::load_browserslist().context("Failed to resolve browser targets")?;

  if banner {
    let distribs = execute(&Opts::default()).context("Failed to execute browserslist")?;
    let query = distribs
      .iter()
      .map(|d| format!("{} {}", d.name(), d.version()))
      .collect::<Vec<_>>()
      .join(", ");

    println!("🔥 snapfirec started");
    println!("   Root:     {:?}", opts.root);
    println!("   Config:   {:?}", opts.config_path);
    println!("   Root Dir: {}", display(&selection.root_dir, &opts.root));
    println!("   Output:   {}", display(&out_dir, &opts.root));
    println!("   Sources:  {:?}", selection.include_patterns);
    println!("   Browser Targets: '{}'", query);

    if selection.include_defaulted {
      eprintln!(
        "⚠️  No 'include' or 'files' in {:?}: compiling every file under {:?}. Set 'include' to narrow it.",
        opts.config_path, opts.root
      );
    }

    for pattern in &selection.unmatched_patterns {
      eprintln!("⚠️  'include' pattern {:?} matched no files", pattern);
    }

    if targets.is_none() {
      eprintln!("⚠️  No browser targets resolved: CSS will be compiled without downlevelling or prefixing");
    }
  }

  let overlay = overlay_dir.clone().map(|dir| (mirrored.clone(), dir));
  let urls = AssetUrls { root_dir: selection.root_dir.clone(), out_dir: out_dir.clone(), public_path: opts.public_path.clone(), map: None, module_scope: opts.css_module_scope.clone() };
  let mut build = Build {
    out_dir,
    root_dir: selection.root_dir,
    files: selection.files,
    search_bases: selection.search_bases,
    include_patterns: selection.include_patterns,
    map_options,
    declaration,
    compiler: Compiler::new(targets, jsx, aliases, urls).with_overlay(overlay).with_asset_map(load_asset_map(opts)?).with_locale_from(opts.locale_from.clone()).with_intl_replay(opts.intl_replay.clone()),
    claimed: HashMap::new(),
    externals: Vec::new(),
    importers: BTreeMap::new(),
    graph: Graph::default(),
    references: BTreeMap::new(),
    assets: BTreeMap::new(),
    misses: BTreeMap::new(),
    asset_importers: HashMap::new(),
    style_readers: HashMap::new(),
    tailwind_unknown: BTreeMap::new(),
    plain_classes: BTreeMap::new(),
    defined_elsewhere: opts.defined_classes.as_ref().map(|file| opts.root.join(file)),
    source_classes: BTreeMap::new(),
    source_imports: BTreeMap::new(),
    vendor_classes: Vec::new(),
    refreshing: HashSet::new(),
    surfaces: HashMap::new(),
    emitted: 0,
    has_error: false,
    plugins: if opts.driven { crate::plugin::Plugins::driven() } else { crate::plugin::Plugins::new() },
    compiled: HashMap::new(),
    plugin_cache: HashMap::new(),
    plugin_deps: HashMap::new(),
    plugin_hits: (0, 0),
  };

  // `select` matches every file, compilable or not, so an output directory is
  // earned by what this build would actually write: something to compile, or
  // something to copy when `--copy-assets` asks for it. A referenced asset
  // cannot arrive on its own, since only a compiled module can name one.
  let produces = if opts.copy_assets {
    !build.files.is_empty()
  } else {
    build.files.iter().any(|path| classify(path))
  };

  // Nothing to write and no previous output: nothing to create, clean or
  // record. The caller reports it, and `--watch` still starts, since waiting
  // for files that are not there yet is the whole point of watching.
  if !produces && !build.out_dir.exists() {
    return Ok(build);
  }

  fs::create_dir_all(&build.out_dir).with_context(|| format!("Failed to create {:?}", build.out_dir))?;

  run_plugins(opts, &mut build);
  if banner {
    if build.plugin_hits.1 > 0 {
      println!("   Plugin cache: {} of {} answered", build.plugin_hits.0, build.plugin_hits.1);
    }
    for line in build.plugins.report() {
      println!("   Plugin:   {line}");
    }
  }

  read_source_classes(opts, &mut build);
  let extra = build.extra_classes(opts);
  let jobs = plan(opts, &mut build);

  // Compiling is the expensive part and each job owns a distinct output path, so it fans out. The
  // planning pass above and the reporting pass below stay serial, which keeps collision detection,
  // progress order and error order identical to a single-threaded build.
  let results: Vec<JobResult> = jobs
    .par_iter()
    .map(|job| run(&build.compiler, opts, build.map_options, job, &extra, &build.vendor_classes))
    .collect();

  let mut referenced: Vec<PathBuf> = Vec::new();

  for (job, mut result) in jobs.iter().zip(results) {
    if result.plain.is_some() {
      result.warnings.extend(stray_imports(opts, &build, job));
    }
    report(&mut build, result, &mut referenced);
  }

  copy_assets(opts, &mut build, referenced);
  check_graph(opts, &mut build);

  build.externals.sort();
  build.externals.dedup();

  if !build.externals.is_empty() {
    let listed: Vec<String> = build.externals.iter().map(|e| format!("'{e}'")).collect();
    println!("   Externals: {}", listed.join(", "));

    match &opts.import_map {
      Some(path) => check_externals(opts, &mut build, path)?,
      None => println!("   These need an import map in the page; nothing in the output resolves them."),
    }
  }

  // Read before the new facts overwrite them, and claim the file before pruning so this build
  // does not delete what it is about to write.
  let previous = previous_outputs(&build.out_dir);
  let facts = build.out_dir.join(BUILD_FACTS);
  build.claimed.insert(facts.clone(), facts);
  write_package_classes(opts, &mut build);

  if !build.failed() {
    prune_stale(opts, &build, &previous)?;
  }

  write_build_facts(opts, &mut build);

  Ok(build)
}

impl Build {
  /// Whether anything stopped this build being whole: a job that failed, or
  /// a source waiting on an asset the map does not define.
  pub fn failed(&self) -> bool {
    self.has_error || !self.misses.is_empty()
  }

  /// Prints every source still waiting on an asset the map does not define,
  /// once a build has settled and nothing is going to define it.
  /// The listed classes no stylesheet knows: not a utility in any stylesheet that uses
  /// Tailwind and not named by a selector in any stylesheet.
  pub fn report_unknown_classes(&self) {
    let mut sheets = self.tailwind_unknown.values();
    let Some(first) = sheets.next() else { return };
    let elsewhere: BTreeSet<String> = self.defined_elsewhere.as_ref().and_then(|file| std::fs::read_to_string(file).ok()).map(|text| text.lines().map(str::trim).filter(|line| !line.is_empty()).map(str::to_owned).collect()).unwrap_or_default();
    let rest: Vec<BTreeSet<&str>> = sheets.map(|u| u.iter().map(|(c, _)| c.as_str()).collect()).collect();
    for (class, modules) in first {
      if rest.iter().all(|other| other.contains(class.as_str())) && !self.plain_classes.values().any(|defined| defined.contains(class)) && !elsewhere.contains(class) {
        match modules.is_empty() {
          true => eprintln!("⚠️  `{class}` is not a Tailwind utility and no stylesheet defines it"),
          false => eprintln!("⚠️  `{class}` in {modules} is not a Tailwind utility and no stylesheet defines it"),
        }
      }
    }
  }

  pub fn report_misses(&self, opts: &Options) {
    for (source, assets) in &self.misses {
      let listed: Vec<String> = assets.iter().map(|a| display(a, &opts.root)).collect();
      eprintln!("❌ {} names an asset the map does not define: {}", display(source, &opts.root), listed.join(", "));
    }
  }

  /// Every asset a source is waiting on, relative to the root, each once.
  pub fn missing_assets(&self) -> Vec<String> {
    let mut paths: Vec<String> = self
      .misses
      .values()
      .flatten()
      .filter_map(|asset| asset.strip_prefix(&self.root_dir).ok())
      .map(crate::graph::slashed)
      .collect();
    paths.sort();
    paths.dedup();
    paths
  }

  /// Reads the map again and compiles every source that was waiting on it.
  pub fn remap(&mut self, opts: &Options) -> Result<()> {
    self.compiler.set_asset_map(load_asset_map(opts)?);
    let waiting: Vec<PathBuf> = self.misses.keys().cloned().collect();
    refresh_all(opts, self, &waiting);
    Ok(())
  }
}

/// The driver's map, when `--asset-map` names one. A version this build does
/// not read is refused rather than taken for an empty map.
fn load_asset_map(opts: &Options) -> Result<Option<std::sync::Arc<snapfire_compiler_wire::driven::AssetMap>>> {
  use snapfire_compiler_wire::driven::{AssetMap, MAP_VERSION};
  let Some(relative) = &opts.asset_map else { return Ok(None) };
  let path = opts.root.join(relative);
  let text = fs::read_to_string(&path).with_context(|| format!("Failed to read the asset map {:?}", path))?;
  let map: AssetMap = serde_json::from_str(&text).with_context(|| format!("Failed to parse the asset map {:?}", path))?;
  if map.version != MAP_VERSION {
    anyhow::bail!("the asset map {:?} is version {}, which this snapfirec does not read (it reads {MAP_VERSION})", path, map.version);
  }
  Ok(Some(std::sync::Arc::new(map)))
}

/// Recompiles one already-selected file in place. Nothing structural is re-checked, so this never
/// prunes and never re-runs collision detection against entries the file already owns.
/// Compiles `path` again with everything that depends on it. A path already being refreshed
/// further up is skipped, so stylesheets that read each other end.
pub fn refresh(opts: &Options, build: &mut Build, path: &Path) {
  if !build.refreshing.insert(path.to_path_buf()) {
    return;
  }
  refresh_one(opts, build, path);
  build.refreshing.remove(path);
}

/// Compiles every path of one batch, then checks the imports of the whole output once, so a
/// module is never checked against a target the same batch has yet to compile.
pub fn refresh_all(opts: &Options, build: &mut Build, paths: &[PathBuf]) {
  for path in paths {
    refresh(opts, build, path);
  }
  check_graph(opts, build);
}

fn refresh_one(opts: &Options, build: &mut Build, path: &Path) {
  build.misses.remove(path);
  // A plugin source is compiled again before its jobs are planned, and a file
  // a plugin read beside a source refreshes every source that read it.
  let mut sources: Vec<PathBuf> = build.plugin_deps.get(path).cloned().unwrap_or_default();
  if crate::plugin::plugin_ext(path).is_some() && !sources.iter().any(|s| s == path) {
    sources.push(path.to_path_buf());
  }
  if !sources.is_empty() {
    run_plugins_for(opts, build, &sources);
    save_plugin_cache(opts, build);
    for source in &sources {
      if source != path {
        refresh(opts, build, source);
      }
    }
  }
  let readers: Vec<PathBuf> = build.style_readers.get(path).into_iter().flatten().filter(|r| *r != path).cloned().collect();
  for reader in readers {
    refresh(opts, build, &reader);
  }
  let Some(jobs) = jobs_for(opts, build, path, false) else {
    let importers: Vec<PathBuf> = build.asset_importers.get(path).into_iter().flatten().cloned().collect();
    for importer in importers {
      refresh(opts, build, &importer);
    }
    return;
  };

  let mut referenced = Vec::new();
  let extra = build.extra_classes(opts);

  for job in &jobs {
    let mut result = run(&build.compiler, opts, build.map_options, job, &extra, &build.vendor_classes);
    if result.plain.is_some() {
      result.warnings.extend(stray_imports(opts, build, job));
    }
    report(build, result, &mut referenced);
  }

  if !build.source_classes.is_empty() && build.reread_source_classes(path) {
    build.read_vendor_classes(opts);
    write_package_classes(opts, build);
    let sheets: Vec<PathBuf> = build.tailwind_unknown.keys().cloned().collect();
    for sheet in sheets {
      refresh(opts, build, &sheet);
    }
  }
}

/// A plain stylesheet keeps its `@import`s as written, so the browser resolves each
/// against where the output is served. A relative one naming no file this build
/// compiles points at nothing the build writes.
fn stray_imports(opts: &Options, build: &Build, job: &Job) -> Vec<String> {
  let Ok(content) = build.compiler.read_source(&job.source) else { return Vec::new() };
  let from = job.source.parent().unwrap_or(Path::new(""));
  let served = job.dest.parent().unwrap_or(Path::new(""));
  crate::compiler::style_imports(&content)
    .into_iter()
    .filter(|url| (url.starts_with("./") || url.starts_with("../")) && !build.files.contains(&crate::graph::normalise(&from.join(url))))
    .map(|url| {
      let asked = crate::graph::normalise(&served.join(&url));
      let asked = match (&opts.public_path, asked.strip_prefix(&build.out_dir)) {
        (Some(public), Ok(under)) => format!("{}/{}", public.trim_end_matches('/'), under.to_string_lossy()),
        _ => display(&asked, &opts.root),
      };
      format!("{}: `@import \"{url}\"` names a file this build does not compile, so the browser asks for {asked} and the build writes nothing there", display(&job.source, &opts.root))
    })
    .collect()
}

/// Reads the classes every script and plugin source names, when a stylesheet in the build
/// uses Tailwind or the build writes its class list, then the vendored modules they import.
fn read_source_classes(opts: &Options, build: &mut Build) {
  let tailwind = build.files.iter().any(|f| matches!(asset(f), Some(Asset::Style)) && fs::read_to_string(f).is_ok_and(|css| crate::tailwind::uses_tailwind(&css)));
  if !tailwind && !opts.emit_tailwind_classes {
    return;
  }
  let files: Vec<PathBuf> = build.files.clone();
  for file in files {
    build.reread_source_classes(&file);
  }
  if tailwind {
    build.read_vendor_classes(opts);
  }
}

/// `tailwind.classes` in the output directory: every class the sources name with the source
/// naming it first, one per line, the format `--tailwind-classes` reads.
fn write_package_classes(opts: &Options, build: &mut Build) {
  if !opts.emit_tailwind_classes {
    return;
  }
  let path = build.out_dir.join(crate::tailwind::PACKAGE_CLASSES);
  let text: String = build.extra_classes(opts).into_iter().map(|(class, file)| format!("{class}\t{}\n", file.trim_matches('"'))).collect();
  match fs::write(&path, text) {
    Ok(()) => {
      build.claimed.insert(path.clone(), path);
    }
    Err(e) => {
      eprintln!("❌ Could not write {:?}: {e}", path);
      build.has_error = true;
    }
  }
}

impl Build {
  /// Reads `path` again if it is a script or a plugin source; true when its classes changed.
  fn reread_source_classes(&mut self, path: &Path) -> bool {
    let text = match asset(path) {
      Some(Asset::Script { .. }) => self.compiler.read_source(path).ok(),
      Some(Asset::Plugin { .. }) => self.compiled.get(path).map(|c| c.js.clone()),
      _ => None,
    };
    let Some(text) = text else { return false };
    let classes = crate::tailwind::source_classes(path, &text);
    let imports: Vec<String> = crate::tailwind::module_imports(path, &text).into_iter().filter(|s| !s.starts_with('.') && !s.starts_with('/')).collect();
    let changed = self.source_classes.get(path) != Some(&classes) || self.source_imports.get(path) != Some(&imports);
    self.source_classes.insert(path.to_path_buf(), classes);
    self.source_imports.insert(path.to_path_buf(), imports);
    changed
  }

  /// The classes of the vendored modules the sources import, when the build names a vendor
  /// tree and an import map.
  fn read_vendor_classes(&mut self, opts: &Options) {
    let (Some((dir, base)), Some(map_path)) = (&opts.tailwind_vendor, &opts.import_map) else { return };
    let Ok(map) = crate::importmap::ImportMap::load(map_path) else { return };
    let dir = opts.root.join(dir);
    let specifiers: BTreeSet<String> = self.source_imports.values().flatten().cloned().collect();
    let vendor = crate::tailwind::Vendor { dir: &dir, base, map: &map };
    self.vendor_classes = vendor.classes(&specifiers.into_iter().collect::<Vec<_>>());
  }

  /// Every class the sources name, once each, with the first file naming it.
  fn extra_classes(&self, opts: &Options) -> Vec<(String, String)> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for (file, classes) in &self.source_classes {
      for class in classes {
        if seen.insert(class.clone()) {
          out.push((class.clone(), display(file, &opts.root)));
        }
      }
    }
    out
  }
}

/// What one job emits from its source. The minified graph and the declarations are both further
/// outputs of a single input, so each is a variant of a job rather than a pass of its own.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Emit {
  Code(Option<Minify>),
  Declaration,
}

impl Emit {
  fn minify(self) -> Option<Minify> {
    match self {
      Self::Code(level) => level,
      Self::Declaration => None,
    }
  }
}

struct Job {
  source: PathBuf,
  relative: PathBuf,
  dest: PathBuf,
  asset: Asset,
  emit: Emit,
  source_name: String,
  supplied: Supplied,
}

struct JobResult {
  source: String,
  source_path: PathBuf,
  emit: Emit,
  log: String,
  failure: Option<String>,
  referenced: Vec<PathBuf>,
  /// Each asset the source named, with where it was written.
  assets: Vec<(PathBuf, Emitted)>,
  /// Each asset the source named that the map does not define.
  misses: Vec<PathBuf>,
  externals: Vec<String>,
  imports: Vec<Import>,
  surface: Surface,
  dest: PathBuf,
  written: bool,
  /// The files Tailwind read while expanding a stylesheet, besides the stylesheet.
  reads: Vec<PathBuf>,
  warnings: Vec<String>,
  unknown: Option<Vec<(String, String)>>,
  plain: Option<BTreeSet<String>>,
}

/// What one emitted module offers importers, with `export *` left as edges to
/// follow rather than names, since the target may not have been compiled yet.
#[derive(Default, Clone)]
struct Surface {
  names: BTreeSet<String>,
  stars: Vec<PathBuf>,
  open: bool,
}

/// Resolves every output path, registers it and creates its directory. Serial on purpose: this is
/// where collisions are detected, and the answer must not depend on which thread got there first.
fn plan(opts: &Options, build: &mut Build) -> Vec<Job> {
  let mut jobs = Vec::new();

  for path in build.files.clone() {
    if let Some(mut planned) = jobs_for(opts, build, &path, true) {
      jobs.append(&mut planned);
    }
  }

  jobs
}

/// Hands every plugin source to its compiler, one batch per extension, before
/// anything is planned. Batching is the point: a worker's startup is paid once
/// and a pipe round trip is paid per batch rather than per file.
fn run_plugins(opts: &Options, build: &mut Build) {
  let paths: Vec<PathBuf> = build.files.iter().filter(|p| crate::plugin::plugin_ext(p).is_some()).cloned().collect();
  build.plugin_hits = (0, 0);
  if build.plugin_cache.is_empty() {
    load_plugin_cache(build);
  }
  run_plugins_for(opts, build, &paths);
  save_plugin_cache(opts, build);
}

/// One unit on its way to the plugin: what was hashed to look it up and what
/// it read beside itself, so the answer can be cached under the same key.
struct Pending {
  path: PathBuf,
  unit: snapfire_compiler_wire::Unit,
  key: u64,
  deps: Vec<(String, PathBuf)>,
}

/// Compiles `paths` through their plugins, answering from the cache whatever
/// hashes to what it did last time: the worker's own version, the source, the
/// options and every sibling file the source read. A unit that names files
/// it needs is sent again with them; one that asks twice has failed.
fn run_plugins_for(opts: &Options, build: &mut Build, paths: &[PathBuf]) {
  let mut by_ext: BTreeMap<&'static str, Vec<PathBuf>> = BTreeMap::new();
  for path in paths {
    if let Some(ext) = crate::plugin::plugin_ext(path) {
      by_ext.entry(ext).or_default().push(path.clone());
    }
  }

  for (ext, paths) in by_ext {
    let stamp = match build.plugins.hello(ext) {
      Ok(hello) => format!("{} {} {}", hello.name, hello.version, hello.compiler),
      Err(e) => {
        // One message for the extension rather than one per file: a plugin that
        // will not start fails every one of them for the same reason.
        eprintln!("❌ {:#}", e);
        for path in &paths {
          eprintln!("   needed by {}", display(path, &opts.root));
        }
        build.has_error = true;
        continue;
      }
    };
    let compiler = opts.plugin_compilers.get(ext).map(|path| path.to_string_lossy().into_owned());
    let options = snapfire_compiler_wire::Options {
      production: opts.minify.is_some(),
      source_map: build.map_options.mode != MapMode::Off,
      minify: opts.minify.is_some(),
      compiler: compiler.clone(),
    };
    // The compiler's content keys the cache as well as its path, so a new
    // version vendored under the same path compiles everything again.
    let compiler_text = compiler.as_deref().and_then(|path| std::fs::read_to_string(path).ok()).unwrap_or_default();
    let options_json = format!("{}{compiler_text}", serde_json::to_string(&options).unwrap_or_default());

    let mut pending: Vec<Pending> = Vec::new();
    for path in &paths {
      build.plugin_hits.1 += 1;
      let read = build.compiler.read_source(path).and_then(|source| {
        let stripped = path.file_name().and_then(|n| n.to_str()).is_some_and(snapfire_compiler_wire::stripped_first);
        match stripped {
          true => build.compiler.strip_types(path, source),
          false => Ok(source),
        }
      });
      let source = match read {
        Ok(source) => source,
        Err(e) => {
          eprintln!("❌ {}: {e}", display(path, &opts.root));
          build.has_error = true;
          continue;
        }
      };
      let (deps, files) = match build.plugin_cache.get(path) {
        Some(cached) => sibling_files(&cached.deps),
        None => (Vec::new(), BTreeMap::new()),
      };
      let key = plugin_key(&stamp, &source, &options_json, &files);
      if let Some(cached) = build.plugin_cache.get(path).filter(|cached| cached.key == key).cloned() {
        build.plugin_hits.0 += 1;
        build.compiled.insert(path.clone(), cached.compiled);
        record_deps(build, path, &cached.deps);
        continue;
      }
      pending.push(Pending {
        path: path.clone(),
        unit: snapfire_compiler_wire::Unit { filename: relative_from(&opts.root, path), path: path.to_string_lossy().into_owned(), source, options: options.clone(), files },
        key,
        deps,
      });
    }

    // Two rounds at most: the first learns which siblings a unit reads, the
    // second sends them. A unit still asking after that is refused.
    for round in 0..2 {
      if pending.is_empty() {
        break;
      }
      let units: Vec<snapfire_compiler_wire::Unit> = pending.iter().map(|p| p.unit.clone()).collect();
      let results = match build.plugins.compile(ext, units) {
        Ok(results) => results,
        Err(e) => {
          eprintln!("❌ {:#}", e);
          for p in &pending {
            eprintln!("   needed by {}", display(&p.path, &opts.root));
          }
          build.has_error = true;
          break;
        }
      };
      let mut again = Vec::new();
      for (mut p, outcome) in pending.into_iter().zip(results) {
        match outcome {
          snapfire_compiler_wire::Outcome::Ok(compiled) => {
            for diagnostic in &compiled.diagnostics {
              eprintln!("{}", render(diagnostic, &opts.root));
            }
            record_deps(build, &p.path, &p.deps);
            build.plugin_cache.insert(p.path.clone(), PluginCached { key: p.key, deps: p.deps, compiled: compiled.clone() });
            build.compiled.insert(p.path, compiled);
          }
          snapfire_compiler_wire::Outcome::Failed { diagnostics } => {
            for diagnostic in &diagnostics {
              eprintln!("{}", render(diagnostic, &opts.root));
            }
            build.plugin_cache.remove(&p.path);
            build.has_error = true;
          }
          snapfire_compiler_wire::Outcome::Described(_) | snapfire_compiler_wire::Outcome::Typed(_) => {
            eprintln!("❌ {}: the plugin answered something other than a compile where it was asked to compile the component", display(&p.path, &opts.root));
            build.has_error = true;
          }
          snapfire_compiler_wire::Outcome::Needs { files } => {
            if round == 1 {
              eprintln!("❌ {}: the plugin asked for {} again after being given it", display(&p.path, &opts.root), files.join(", "));
              build.has_error = true;
              continue;
            }
            let base = p.path.parent().unwrap_or(Path::new("."));
            let mut failed = false;
            for specifier in files {
              let target = base.join(&specifier);
              match fs::read_to_string(&target) {
                Ok(content) => {
                  p.unit.files.insert(specifier.clone(), content);
                  p.deps.push((specifier, target));
                }
                Err(e) => {
                  eprintln!("❌ {}: `{specifier}` names {}, which could not be read: {e}", display(&p.path, &opts.root), display(&target, &opts.root));
                  failed = true;
                }
              }
            }
            if failed {
              build.has_error = true;
              continue;
            }
            p.key = plugin_key(&stamp, &p.unit.source, &options_json, &p.unit.files);
            again.push(p);
          }
        }
      }
      pending = again;
    }
  }
}

/// The key a compile is cached under: the worker's identity, the source, the
/// options and every sibling file read, in specifier order.
fn plugin_key(stamp: &str, source: &str, options: &str, files: &BTreeMap<String, String>) -> u64 {
  use std::hash::{Hash, Hasher};
  let mut h = std::collections::hash_map::DefaultHasher::new();
  stamp.hash(&mut h);
  source.hash(&mut h);
  options.hash(&mut h);
  for (specifier, content) in files {
    specifier.hash(&mut h);
    content.hash(&mut h);
  }
  h.finish()
}

/// The sibling files a cached compile read, as they are now; a file gone
/// missing reads as empty, which misses the cache and lets the plugin say so.
fn sibling_files(deps: &[(String, PathBuf)]) -> (Vec<(String, PathBuf)>, BTreeMap<String, String>) {
  let mut files = BTreeMap::new();
  for (specifier, path) in deps {
    files.insert(specifier.clone(), fs::read_to_string(path).unwrap_or_default());
  }
  (deps.to_vec(), files)
}

fn record_deps(build: &mut Build, source: &Path, deps: &[(String, PathBuf)]) {
  for (_, dep) in deps {
    let sources = build.plugin_deps.entry(dep.clone()).or_default();
    if !sources.iter().any(|s| s == source) {
      sources.push(source.to_path_buf());
    }
  }
}

fn load_plugin_cache(build: &mut Build) {
  let path = build.out_dir.join(PLUGIN_CACHE);
  let Ok(text) = fs::read_to_string(&path) else { return };
  let Ok(entries) = serde_json::from_str::<BTreeMap<String, PluginCached>>(&text) else { return };
  for (relative, cached) in entries {
    build.plugin_cache.insert(build.root_dir.join(relative), cached);
  }
}

fn save_plugin_cache(opts: &Options, build: &mut Build) {
  if build.plugin_hits.1 == 0 {
    return;
  }
  let entries: BTreeMap<String, &PluginCached> = build
    .plugin_cache
    .iter()
    .filter_map(|(path, cached)| Some((path.strip_prefix(&build.root_dir).ok()?.to_string_lossy().replace('\\', "/"), cached)))
    .collect();
  let path = build.out_dir.join(PLUGIN_CACHE);
  if let Some(parent) = path.parent() {
    let _ = fs::create_dir_all(parent);
  }
  match serde_json::to_string(&entries).map_err(anyhow::Error::from).and_then(|text| fs::write(&path, text).map_err(anyhow::Error::from)) {
    Ok(()) => build.claimed.insert(path, PathBuf::from(PLUGIN_CACHE)),
    Err(e) => {
      eprintln!("❌ Error writing {}: {e}", display(&path, &opts.root));
      None
    }
  };
}

/// A plugin's diagnostic in the build's own voice, so output does not read like
/// two tools stapled together.
fn render(diagnostic: &snapfire_compiler_wire::Diagnostic, root: &Path) -> String {
  let _ = root;
  let mark = match diagnostic.severity {
    snapfire_compiler_wire::Severity::Error => "❌",
    snapfire_compiler_wire::Severity::Warning => "⚠️ ",
  };
  let mut at = diagnostic.file.clone().unwrap_or_default();
  if let Some(line) = diagnostic.line {
    at.push_str(&format!(":{line}"));
    if let Some(column) = diagnostic.column {
      at.push_str(&format!(":{column}"));
    }
  }
  match at.is_empty() {
    true => format!("{mark} {}", diagnostic.message),
    false => format!("{mark} {at}: {}", diagnostic.message),
  }
}

/// The outputs one plugin source earns: the module, its minified twin when one
/// is asked for and a stylesheet when the component had styles.
fn plugin_jobs(opts: &Options, build: &mut Build, path: &Path, check_collisions: bool) -> Option<Vec<Job>> {
  let compiled = build.compiled.get(path)?.clone();
  let relative = path.strip_prefix(&build.root_dir).unwrap_or(path).to_path_buf();

  let dialect = match compiled.lang {
    snapfire_compiler_wire::Lang::Ts => Dialect::TypeScript,
    snapfire_compiler_wire::Lang::Js => Dialect::JavaScript,
  };
  let module = Asset::Script { dialect, markup: Markup::Allowed, out_ext: "js" };

  let mut planned: Vec<(PathBuf, Emit, Asset, Supplied)> = Vec::new();
  let mut dest = build.out_dir.join(&relative);
  if dest.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("ts")) {
    dest.set_extension("js");
  }
  let supplied = Supplied::Module { source: compiled.js.clone(), dialect };
  planned.push((dest.clone(), Emit::Code(None), module, supplied.clone()));
  if let Some(level) = opts.minify {
    planned.push((with_min(&dest), Emit::Code(Some(level)), module, supplied));
  }

  // The stylesheet keeps the source's own extension before `.css`, so a
  // component beside a stylesheet of the same stem cannot collide with it.
  if let Some(css) = &compiled.css {
    let mut style = build.out_dir.join(&relative);
    let name = format!("{}.css", relative.file_name().unwrap_or_default().to_string_lossy());
    style.set_file_name(name);
    let supplied = Supplied::Style { source: css.clone() };
    planned.push((style.clone(), Emit::Code(None), Asset::Style, supplied.clone()));
    if let Some(level) = opts.minify {
      planned.push((with_min(&style), Emit::Code(Some(level)), Asset::Style, supplied));
    }
  }

  let mut jobs = Vec::new();
  for (dest, emit, asset, supplied) in planned {
    if check_collisions
      && let Some(previous) = build.claimed.insert(dest.clone(), path.to_path_buf())
      && previous != path
    {
      eprintln!(
        "❌ Output collision on {}: {:?} and {:?} compile to the same file",
        display(&dest, &opts.root),
        previous,
        path
      );
      build.has_error = true;
      continue;
    }
    if build.map_options.mode == MapMode::External {
      build.claimed.insert(with_suffix(&dest, ".map"), path.to_path_buf());
    }
    if let Some(parent) = dest.parent()
      && let Err(e) = fs::create_dir_all(parent)
    {
      eprintln!("❌ Error creating output directory {}: {}", display(parent, &opts.root), e);
      build.has_error = true;
      continue;
    }
    let source_name = map_source_name(opts, build, &dest, &relative, path);
    jobs.push(Job {
      source: path.to_path_buf(),
      relative: relative.clone(),
      dest,
      asset,
      emit,
      source_name,
      supplied,
    });
  }
  Some(jobs)
}

fn jobs_for(opts: &Options, build: &mut Build, path: &Path, check_collisions: bool) -> Option<Vec<Job>> {
  if written_by_fsr(path) && !build.compiler.overlay_holds(path) {
    return None;
  }
  let asset = asset(path)?;

  // A plugin source is two outputs at most and neither is read from disk, so it
  // plans on its own terms rather than through the variant table below.
  if let Asset::Plugin { .. } = asset {
    return plugin_jobs(opts, build, path, check_collisions);
  }

  let relative = path.strip_prefix(&build.root_dir).unwrap_or(path).to_path_buf();
  let mut dest = build.out_dir.join(&relative);

  if let Asset::Script { out_ext, .. } = &asset {
    dest.set_extension(out_ext);
  }

  let mut variants = vec![(dest.clone(), Emit::Code(None))];

  if let Some(level) = opts.minify {
    variants.push((with_min(&dest), Emit::Code(Some(level))));
  }

  // Declarations describe types, which the minified graph shares, so one file's worth is emitted
  // whatever else is asked for.
  if build.declaration
    && let Asset::Script {
      dialect: Dialect::TypeScript,
      ..
    } = asset
  {
    let mut declaration = dest.clone();
    declaration.set_extension("d.ts");
    variants.push((declaration, Emit::Declaration));
  }

  let mut jobs = Vec::new();

  for (dest, emit) in variants {
    if check_collisions
      && let Some(previous) = build.claimed.insert(dest.clone(), path.to_path_buf())
      && previous != path
    {
      eprintln!(
        "❌ Output collision on {}: {:?} and {:?} compile to the same file",
        display(&dest, &opts.root),
        previous,
        path
      );
      build.has_error = true;
      continue;
    }

    if build.map_options.mode == MapMode::External && emit != Emit::Declaration {
      build.claimed.insert(with_suffix(&dest, ".map"), path.to_path_buf());
    }

    if let Some(parent) = dest.parent()
      && let Err(e) = fs::create_dir_all(parent)
    {
      eprintln!(
        "❌ Error creating output directory {}: {}",
        display(parent, &opts.root),
        e
      );
      build.has_error = true;
      continue;
    }

    let source_name = map_source_name(opts, build, &dest, &relative, path);

    jobs.push(Job {
      source: path.to_path_buf(),
      relative: relative.clone(),
      dest,
      asset,
      emit,
      source_name,
      supplied: Supplied::File,
    });
  }

  Some(jobs)
}

fn run(compiler: &Compiler, opts: &Options, map_options: MapOptions, job: &Job, extra: &[(String, String)], quiet: &[(String, String)]) -> JobResult {
  let mut expanded = None;
  let mut plain = None;
  if matches!(job.asset, Asset::Style)
    && matches!(job.supplied, Supplied::File)
    && let Ok(content) = compiler.read_source(&job.source)
  {
    if crate::tailwind::uses_tailwind(&content) {
      let classes = opts.tailwind_classes.as_ref().map(|c| opts.root.join(c));
      expanded = Some(crate::tailwind::expand(&job.source, &content, classes.as_deref(), extra, quiet, &display(&job.source, &opts.root)));
    } else if job.emit.minify().is_none() {
      plain = Some(crate::tailwind::defined_classes(&content).into_iter().map(str::to_owned).collect());
    }
  }
  let primary = job.emit.minify().is_none();
  let (style, reads, warnings, unknown) = match expanded {
    Some(e) if primary => (Some(e.css), e.reads, e.warnings, Some(e.unknown)),
    Some(e) => (Some(e.css), e.reads, Vec::new(), None),
    None => (None, Vec::new(), Vec::new(), None),
  };
  let mut result = run_job(compiler, opts, map_options, job, style);
  result.reads = reads;
  result.warnings = warnings;
  result.unknown = unknown;
  result.plain = plain;
  result
}

/// `run` with a stylesheet's text already expanded by Tailwind, when it uses Tailwind.
fn run_job(compiler: &Compiler, opts: &Options, map_options: MapOptions, job: &Job, style: Option<Result<String, String>>) -> JobResult {
  let map = MapRequest {
    options: map_options,
    source_name: &job.source_name,
  };

  let suffix = match job.emit {
    Emit::Code(Some(_)) => " (min)",
    Emit::Code(None) => "",
    Emit::Declaration => " (dts)",
  };

  let plugin_label = job.source.extension().map(|ext| ext.to_string_lossy().to_uppercase()).unwrap_or_default();
  let (label, compiled) = match (job.emit, job.asset) {
    (Emit::Declaration, _) => ("TS", crate::declarations::declare(&job.source, compiler.aliases(), &compiler.read_source(&job.source)).map(Output::text)),
    // A plugin's answer is compiled from memory. The path still names the
    // original, so its imports resolve where the author wrote them.
    (emit, _) if !matches!(job.supplied, Supplied::File) => match &job.supplied {
      Supplied::Module { source, dialect } => (
        plugin_label.as_str(),
        compiler.compile_source(
          &job.source,
          source.clone(),
          *dialect,
          Markup::Allowed,
          opts.strip_log,
          opts.strip_debug,
          emit.minify(),
          map,
        ),
      ),
      Supplied::Style { source } => ("CSS", compiler.compile_style(&job.source, source.clone(), emit.minify().is_some(), map)),
      Supplied::File => unreachable!("guarded above"),
    },
    (emit, Asset::Script { dialect, markup, .. }) => {
      let label = match dialect {
        Dialect::TypeScript => "TS",
        Dialect::JavaScript => "JS",
      };
      (
        label,
        compiler.compile_script(
          &job.source,
          dialect,
          markup,
          opts.strip_log,
          opts.strip_debug,
          emit.minify(),
          map,
        ),
      )
    }
    (emit, Asset::Style) => match style {
      Some(expanded) => ("CSS", expanded.map_err(|e| anyhow::anyhow!(e)).and_then(|css| compiler.compile_style(&job.source, css, emit.minify().is_some(), map))),
      None => ("CSS", compiler.compile_css(&job.source, emit.minify().is_some(), map)),
    },
    // `plugin_jobs` rewrites a plugin source into the script and style jobs
    // above, so the kind itself never reaches here.
    (_, Asset::Plugin { ext }) => unreachable!("a .{ext} job kept its plugin asset kind"),
  };

  let log = format!("   Compiling {}{}: {:?}", label, suffix, job.relative);

  let mut output = match compiled {
    Ok(output) => output,
    Err(e) => {
      return JobResult {
        source: display(&job.source, &opts.root),
        source_path: job.source.clone(),
        emit: job.emit,
        log,
        failure: Some(format!("❌ Error compiling {:?}: {:?}", job.source, e)),
        referenced: Vec::new(),
        assets: Vec::new(),
        misses: Vec::new(),
        externals: Vec::new(),
        imports: Vec::new(),
        surface: Surface::default(),
        dest: job.dest.clone(),
        written: false,
        reads: Vec::new(),
        warnings: Vec::new(),
        unknown: None,
        plain: None,
      };
    }
  };

  if !output.misses.is_empty() {
    let listed: Vec<String> = output.misses.iter().map(|m| display(m, &opts.root)).collect();
    return JobResult {
      source: display(&job.source, &opts.root),
      source_path: job.source.clone(),
      emit: job.emit,
      log,
      failure: Some(format!("❌ {} names an asset the map does not define: {}", display(&job.source, &opts.root), listed.join(", "))),
      referenced: output.referenced,
      assets: Vec::new(),
      misses: output.misses,
      externals: output.externals,
      imports: output.imports,
      surface: Surface::default(),
      dest: job.dest.clone(),
      written: false,
      reads: Vec::new(),
      warnings: Vec::new(),
      unknown: None,
      plain: None,
    };
  }

  let referenced = output.referenced.clone();
  let externals = output.externals.clone();
  let imports = std::mem::take(&mut output.imports);
  let (assets, asset_failure) = place_assets(compiler, opts, std::mem::take(&mut output.assets));

  let directory = job.dest.parent().unwrap_or(&job.dest).to_path_buf();
  let surface = Surface {
    names: std::mem::take(&mut output.exports).into_iter().collect(),
    stars: std::mem::take(&mut output.star_sources)
      .iter()
      .map(|specifier| crate::graph::normalise(&directory.join(specifier)))
      .collect(),
    open: output.open_exports,
  };

  match write_variant(map_options, &job.dest, &job.asset, output) {
    Ok(()) => JobResult {
      source: display(&job.source, &opts.root),
      source_path: job.source.clone(),
      emit: job.emit,
      log,
      failure: asset_failure,
      referenced,
      assets,
      misses: Vec::new(),
      externals,
      imports,
      surface: surface.clone(),
      dest: job.dest.clone(),
      written: true,
      reads: Vec::new(),
      warnings: Vec::new(),
      unknown: None,
      plain: None,
    },
    Err(e) => JobResult {
      source: display(&job.source, &opts.root),
      source_path: job.source.clone(),
      emit: job.emit,
      log,
      failure: Some(format!("❌ Error writing {}: {}", display(&job.dest, &opts.root), e)),
      referenced,
      assets: Vec::new(),
      misses: Vec::new(),
      externals,
      imports,
      surface: surface.clone(),
      dest: job.dest.clone(),
      written: false,
      reads: Vec::new(),
      warnings: Vec::new(),
      unknown: None,
      plain: None,
    },
  }
}

/// Copies each asset a job named to its hashed place under the output
/// directory. The name is the content's, so a file already there is the
/// same bytes and is left alone.
fn place_assets(compiler: &Compiler, opts: &Options, emitted: Vec<Emitted>) -> (Vec<(PathBuf, Emitted)>, Option<String>) {
  let root_dir = &compiler.urls().root_dir;
  let mut placed = Vec::new();
  for asset in emitted {
    let Some(dest) = asset.dest(root_dir, &compiler.urls().out_dir) else {
      continue;
    };
    if !dest.is_file() {
      if let Some(parent) = dest.parent()
        && let Err(e) = fs::create_dir_all(parent)
      {
        return (placed, Some(format!("❌ Error creating {}: {}", display(parent, &opts.root), e)));
      }
      if let Err(e) = fs::copy(&asset.source, &dest) {
        return (placed, Some(format!("❌ Error writing {}: {}", display(&dest, &opts.root), e)));
      }
    }
    placed.push((dest, asset));
  }
  (placed, None)
}

fn report(build: &mut Build, result: JobResult, referenced: &mut Vec<PathBuf>) {
  println!("{}", result.log);
  referenced.extend(result.referenced);
  for read in &result.reads {
    build.style_readers.entry(read.clone()).or_default().insert(result.source_path.clone());
  }
  for warning in &result.warnings {
    eprintln!("⚠️  {warning}");
  }
  if let Some(unknown) = result.unknown {
    build.tailwind_unknown.insert(result.source_path.clone(), unknown);
  }
  if let Some(plain) = result.plain {
    build.plain_classes.insert(result.source_path.clone(), plain);
  }
  // A source held back for the map was not written and offers nothing yet:
  // it is neither a node in the graph nor a surface to check an importer
  // against until the driver defines what it named and it is compiled again.
  // The plain files it referenced are still copied, since the second pass
  // copies nothing.
  if !result.misses.is_empty() {
    build.misses.insert(result.source_path.clone(), result.misses);
    return;
  }
  for (dest, asset) in result.assets {
    build.claimed.insert(dest.clone(), asset.source.clone());
    build.asset_importers.entry(asset.source.clone()).or_default().insert(result.source_path.clone());
    build.assets.insert(dest, asset);
  }
  for external in &result.externals {
    build.importers.entry(external.clone()).or_default().insert(result.source.clone());
  }
  build.externals.extend(result.externals);
  // A declaration is never fetched by a browser, so it is not a node in the graph a page preloads.
  if result.emit != Emit::Declaration {
    build.references.insert(result.dest.clone(), result.imports.clone());

  build.surfaces.insert(result.dest.clone(), result.surface);

  build.graph.add(&result.dest, &result.imports);
  }

  // A source waiting on the map is not an error yet: under `--driven` the
  // driver defines what it named and the source is compiled again. What is
  // still missing when a build settles is printed by `report_misses`.
  if let Some(failure) = result.failure {
    eprintln!("{}", failure);
    build.has_error = true;
  }

  if result.written {
    build.emitted += 1;
  }
}

fn write_variant(map_options: MapOptions, dest: &Path, asset: &Asset, output: Output) -> Result<()> {
  let comment = match asset {
    Asset::Style => ("/*# sourceMappingURL=", " */\n"),
    _ => ("//# sourceMappingURL=", "\n"),
  };

  let mut code = output.code;

  match (map_options.mode, output.map) {
    (MapMode::External, Some(json)) => {
      let map_path = with_suffix(dest, ".map");
      let name = map_path.file_name().unwrap_or_default().to_string_lossy();
      code.push_str(&format!("{}{}{}", comment.0, name, comment.1));
      replace(&map_path, json.as_bytes()).with_context(|| format!("Failed to write {:?}", map_path))?;
    }
    (MapMode::Inline, Some(json)) => {
      let encoded = base64::engine::general_purpose::STANDARD.encode(json);
      code.push_str(&format!(
        "{}data:application/json;base64,{}{}",
        comment.0, encoded, comment.1
      ));
    }
    _ => {}
  }

  replace(dest, code.as_bytes()).with_context(|| format!("Failed to write {:?}", dest))
}

/// Writes `bytes` to `dest` through a file beside it renamed over `dest`, so a reader that already opened `dest`, such as a dev server streaming it, reads one build's output whole.
fn replace(dest: &Path, bytes: &[u8]) -> std::io::Result<()> {
  let name = dest.file_name().unwrap_or_default().to_string_lossy();
  let staged = dest.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
  fs::write(&staged, bytes).and_then(|()| fs::rename(&staged, dest)).inspect_err(|_| {
    let _ = fs::remove_file(&staged);
  })
}

/// Two failures the emitted graph cannot report for itself, over one pass of
/// every specifier the output carries.
///
/// A specifier naming something the build did not produce is a 404. A name the
/// target does not export is a `SyntaxError` raised before either module runs,
/// and it survives a rename that the exporting module compiled cleanly through.
///
/// `export *` defers to another module, so the names a module offers are the
/// fixed point of following those edges. A star from a bare specifier leaves the
/// set open, since only the page supplying that module knows what it carries.
fn check_graph(opts: &Options, build: &mut Build) {
  let offered = resolve_surfaces(&build.surfaces);

  for (module, import) in build.references.iter().flat_map(|(module, imports)| imports.iter().map(move |import| (module, import))) {
    let dir = module.parent().unwrap_or(&build.out_dir).to_path_buf();
    let target = crate::graph::normalise(&dir.join(&import.specifier));

    if !build.claimed.contains_key(&target) && !target.is_file() {
      eprintln!(
        "❌ {} imports '{}', which resolves to nothing",
        display(&module, &opts.root),
        import.specifier
      );
      build.has_error = true;
      continue;
    }

    let Some((names, open)) = offered.get(&target) else {
      continue;
    };

    if *open {
      continue;
    }

    for name in &import.names {
      if names.contains(name) {
        continue;
      }

      eprintln!(
        "❌ {} imports '{}' from '{}', which does not export it",
        display(&module, &opts.root),
        name,
        import.specifier
      );
      build.has_error = true;
    }
  }
}

/// Follows every `export *` to a fixed point. Modules may import each other in a
/// cycle, so this repeats until nothing new arrives rather than recursing.
fn resolve_surfaces(surfaces: &HashMap<PathBuf, Surface>) -> HashMap<PathBuf, (BTreeSet<String>, bool)> {
  let mut offered: HashMap<PathBuf, (BTreeSet<String>, bool)> = surfaces
    .iter()
    .map(|(path, surface)| (path.clone(), (surface.names.clone(), surface.open)))
    .collect();

  loop {
    let mut changed = false;

    for (path, surface) in surfaces {
      for star in &surface.stars {
        // A star at something this build did not compile is another module's
        // business, and its names cannot be enumerated from here.
        let Some((names, open)) = offered.get(star).cloned() else {
          let entry = offered.get_mut(path).expect("every surface is seeded");
          changed |= !entry.1;
          entry.1 = true;
          continue;
        };

        let entry = offered.get_mut(path).expect("every surface is seeded");

        for name in names {
          changed |= entry.0.insert(name);
        }

        if open && !entry.1 {
          entry.1 = true;
          changed = true;
        }
      }
    }

    if !changed {
      return offered;
    }
  }
}

fn copy_assets(opts: &Options, build: &mut Build, referenced: Vec<PathBuf>) {
  let mut to_copy: Vec<PathBuf> = Vec::new();

  // An emitted module naming a file the compiler does not produce would resolve to nothing in the
  // browser, so those files ship whether or not `--copy-assets` was passed.
  for path in referenced {
    let Ok(path) = path.canonicalize() else {
      continue;
    };

    if path.is_file() && !classify(&path) && !(written_by_fsr(&path) && build.compiler.overlay_holds(&path)) {
      to_copy.push(path);
    }
  }

  if opts.copy_assets {
    to_copy.extend(build.files.iter().filter(|p| !classify(p)).cloned());
  }

  to_copy.sort();
  to_copy.dedup();

  for path in to_copy {
    let Ok(relative_path) = path.strip_prefix(&build.root_dir) else {
      eprintln!(
        "⚠️  {:?} is referenced but sits outside the root directory, so it has no place in the output",
        path
      );
      continue;
    };

    let dest_path = build.out_dir.join(relative_path);

    if let Some(previous) = build.claimed.insert(dest_path.clone(), path.clone())
      && previous != path
    {
      eprintln!(
        "❌ Output collision on {}: {:?} and {:?} both claim it",
        display(&dest_path, &opts.root),
        previous,
        path
      );
      build.has_error = true;
      continue;
    }

    if let Some(parent) = dest_path.parent()
      && let Err(e) = fs::create_dir_all(parent)
    {
      eprintln!(
        "❌ Error creating output directory {}: {}",
        display(parent, &opts.root),
        e
      );
      build.has_error = true;
      continue;
    }

    println!("   Copying: {:?}", relative_path);

    match fs::read(&path).and_then(|bytes| replace(&dest_path, &bytes)) {
      Ok(_) => build.emitted += 1,
      Err(e) => {
        eprintln!("❌ Error copying {:?}: {}", path, e);
        build.has_error = true;
      }
    }
  }
}

/// Turns a bare specifier the page cannot resolve into a build failure rather than a runtime one.
fn check_externals(opts: &Options, build: &mut Build, path: &Path) -> Result<()> {
  let map = ImportMap::load(path)?;

  if map.uses_scopes() && opts.public_path.is_none() {
    eprintln!(
      "⚠️  {:?} defines scopes, which are keyed by the importing module's URL. Without --public-path only 'imports' can be checked.",
      path
    );
  }

  // A scope is selected by the importing module's URL, so every module has to satisfy the map, not
  // just one of them.
  let importers: Vec<Option<String>> = match &opts.public_path {
    Some(base) => build
      .graph
      .entry_points()
      .iter()
      .filter_map(|m| m.strip_prefix(&build.out_dir).ok())
      .filter_map(|m| m.to_str())
      .map(|m| Some(format!("{}{}", base, m.replace('\\', "/"))))
      .collect(),
    None => vec![None],
  };

  for external in &build.externals {
    let unresolved = importers
      .iter()
      .any(|importer| !map.resolves(external, importer.as_deref()));

    if unresolved {
      eprintln!("❌ '{}' is not resolved by {:?}", external, path);
      if let Some(sources) = build.importers.get(external) {
        eprintln!("   imported by {}", importers_list(sources));
      }
      build.has_error = true;
    }
  }

  if !build.has_error {
    println!("   All externals resolve through {:?}", path);
  }

  Ok(())
}

fn importers_list(sources: &BTreeSet<String>) -> String {
  let named: Vec<String> = sources.iter().take(3).cloned().collect();
  match sources.len().saturating_sub(named.len()) {
    0 => named.join(", "),
    more => format!("{} and {more} more", named.join(", ")),
  }
}

/// What this build produced, for a packager rather than for a page.
///
/// A tool that vendors this output would otherwise recover all of it by parsing the emitted
/// JavaScript: which files are entry points, which specifiers stayed bare, what imports what. The
/// compiler already resolved every one of those, so it writes them down instead.
///
/// Paths are relative to the output directory and never carry `--public-path`, because where the
/// files are served is the application's business and one build can be mounted anywhere.
fn write_build_facts(opts: &Options, build: &mut Build) {
  // The minified twins are entry points too, and `minified` already states the rule that derives
  // them. Listing both would make a consumer pair them back up by name.
  let entries: Vec<String> = relative_all(build.graph.entry_points(), &build.out_dir)
    .into_iter()
    .filter(|entry| !is_minified(entry))
    .collect();

  let path = build.out_dir.join(BUILD_FACTS);

  let mut body = String::from("{\n  \"version\": 2,\n");

  push_list(&mut body, "entries", &entries);
  push_list(&mut body, "externals", &build.externals);
  push_list(&mut body, "outputs", &outputs(build));
  push_list(&mut body, "styles", &plugin_styles(build));
  let sheets = build.graph.sheets(&build.out_dir);
  if !sheets.is_empty() {
    let rows: Vec<String> = sheets
      .iter()
      .map(|(module, sheets)| format!("    \"{}\": [{}]", escape(module), sheets.iter().map(|sheet| format!("\"{}\"", escape(sheet))).collect::<Vec<_>>().join(", ")))
      .collect();
    body.push_str(&format!("  \"sheets\": {{\n{}\n  }},\n", rows.join(",\n")));
  }
  push_assets(&mut body, build);

  if opts.minify.is_some() {
    body.push_str(&format!("  \"minified\": \"{MIN_SUFFIX}\",\n"));
  }

  if let Some(public_path) = &opts.public_path {
    body.push_str(&format!("  \"publicPath\": \"{}\",\n", escape(public_path)));
  }

  let graph = build.graph.manifest(&build.out_dir, None).unwrap_or_else(|| "{}".to_string());

  body.push_str("  \"graph\": ");
  body.push_str(&graph.trim_end().replace('\n', "\n  "));
  body.push_str("\n}\n");

  match fs::write(&path, body) {
    Ok(()) => println!("   Build facts: {}", display(&path, &opts.root)),
    Err(e) => {
      eprintln!("❌ Error writing {}: {}", display(&path, &opts.root), e);
      build.has_error = true;
    }
  }
}

/// Whether a path is the minified twin of another, by the suffix `with_min` inserts.
fn is_minified(path: &str) -> bool {
  Path::new(path)
    .file_stem()
    .and_then(|stem| stem.to_str())
    .is_some_and(|stem| stem.ends_with(MIN_SUFFIX))
}

fn relative_all(paths: Vec<&Path>, out_dir: &Path) -> Vec<String> {
  paths
    .into_iter()
    .filter_map(|path| path.strip_prefix(out_dir).ok())
    .filter_map(|path| path.to_str())
    .map(|path| path.replace('\\', "/"))
    .collect()
}

/// Every file this build claims, which is what `prune_stale` records and what a packager should
/// vendor. Sorted, so the file is stable between builds that produced the same thing.
/// The stylesheets plugins produced, one per component that had styles, as a
/// document serving this output would link them. Nothing in the emitted
/// modules imports them, so a host has to be told they exist.
fn plugin_styles(build: &Build) -> Vec<String> {
  let mut listed: Vec<String> = build
    .compiled
    .iter()
    .filter(|(_, compiled)| compiled.css.is_some())
    .filter_map(|(path, _)| {
      let relative = path.strip_prefix(&build.root_dir).unwrap_or(path);
      let mut style = relative.to_path_buf();
      style.set_file_name(format!("{}.css", relative.file_name()?.to_string_lossy()));
      Some(style.to_string_lossy().replace('\\', "/"))
    })
    .collect();
  listed.sort();
  listed
}

fn outputs(build: &Build) -> Vec<String> {
  let mut listed: Vec<String> = build
    .claimed
    .keys()
    .filter(|path| path.file_name().is_none_or(|n| n != PLUGIN_CACHE))
    .filter_map(|path| path.strip_prefix(&build.out_dir).ok())
    .map(|path| path.to_string_lossy().replace('\\', "/"))
    .collect();

  listed.sort();
  listed
}

/// One row per emitted image or font: where it came from under the root,
/// where it went under the output directory, its URL when the public path
/// makes one knowable, and what its header said.
fn push_assets(body: &mut String, build: &Build) {
  let mut rows: Vec<String> = Vec::new();
  for (dest, asset) in &build.assets {
    let Ok(source) = asset.source.strip_prefix(&build.root_dir) else {
      continue;
    };
    let Ok(path) = dest.strip_prefix(&build.out_dir) else {
      continue;
    };
    let mut row = format!(
      "{{\"source\": \"{}\", \"path\": \"{}\"",
      escape(&crate::graph::slashed(source)),
      escape(&crate::graph::slashed(path))
    );
    if let Some(url) = build.compiler.urls().public(asset) {
      row.push_str(&format!(", \"url\": \"{}\"", escape(&url)));
    }
    row.push_str(&format!(", \"hash\": \"{}\", \"kind\": \"{}\"", asset.hash, asset.kind.as_str()));
    if let (Some(width), Some(height)) = (asset.width, asset.height) {
      row.push_str(&format!(", \"width\": {width}, \"height\": {height}"));
    }
    row.push('}');
    rows.push(row);
  }
  if rows.is_empty() {
    body.push_str("  \"assets\": [],\n");
  } else {
    body.push_str(&format!("  \"assets\": [\n    {}\n  ],\n", rows.join(",\n    ")));
  }
}

fn push_list(body: &mut String, key: &str, values: &[String]) {
  let listed: Vec<String> = values.iter().map(|value| format!("\"{}\"", escape(value))).collect();

  body.push_str(&format!("  \"{key}\": [{}],\n", listed.join(", ")));
}

fn escape(value: &str) -> String {
  value.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Removes what the last build produced and this one did not. Only paths the previous facts
/// listed are ever deleted, so an output directory shared with hand-written files stays safe.
fn prune_stale(opts: &Options, build: &Build, previous: &[String]) -> Result<()> {
  for name in previous {
    let stale = build.out_dir.join(name);

    if build.claimed.contains_key(&stale) || !stale.is_file() {
      continue;
    }

    // On a filesystem that ignores case, a name differing from a claimed one only by case opens
    // the file this build wrote, which keeps the old spelling until it is renamed.
    if let Some(claimed) = build.claimed.keys().find(|claimed| same_file(claimed, &stale)) {
      if let Err(e) = fs::rename(&stale, claimed) {
        eprintln!("⚠️  Could not rename {} to {}: {}", display(&stale, &opts.root), display(claimed, &opts.root), e);
      }
      continue;
    }

    match fs::remove_file(&stale) {
      Ok(()) => println!("   Removed: {}", display(&stale, &opts.root)),
      Err(e) => eprintln!("⚠️  Could not remove {}: {}", display(&stale, &opts.root), e),
    }
  }

  Ok(())
}

fn same_file(a: &Path, b: &Path) -> bool {
  if !a.as_os_str().eq_ignore_ascii_case(b.as_os_str()) {
    return false;
  }
  #[cfg(unix)]
  {
    use std::os::unix::fs::MetadataExt;
    match (fs::metadata(a), fs::metadata(b)) {
      (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
      _ => false,
    }
  }
  #[cfg(not(unix))]
  {
    a.is_file()
  }
}

/// The `outputs` of the previous build, read back from the facts file this one is about to
/// replace. A missing or unreadable file prunes nothing, which is the safe direction.
fn previous_outputs(out_dir: &Path) -> Vec<String> {
  let Ok(text) = fs::read_to_string(out_dir.join(BUILD_FACTS)) else {
    return Vec::new();
  };

  let Some(rest) = text.split_once("\"outputs\": [") else {
    return Vec::new();
  };

  let Some((listed, _)) = rest.1.split_once(']') else {
    return Vec::new();
  };

  listed
    .split(',')
    .map(|value| value.trim().trim_matches('"'))
    .filter(|value| !value.is_empty())
    .map(str::to_string)
    .collect()
}

fn with_min(path: &Path) -> PathBuf {
  let Some(ext) = path.extension().map(|e| e.to_os_string()) else {
    return with_suffix(path, MIN_SUFFIX);
  };

  let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
  path.with_file_name(format!("{}{}.{}", stem, MIN_SUFFIX, ext.to_string_lossy()))
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
  let mut name = path.file_name().unwrap_or_default().to_os_string();
  name.push(suffix);
  path.with_file_name(name)
}

/// Path of `to` as seen from inside `from_dir`, so a map written next to the output can point back
/// at a source that lives outside the output tree.
/// The name a map gives its one source. Two apps mounted into one page have the same layout, so a
/// name relative to the output directory is byte-identical in both. A public path is unique per
/// mount.
fn map_source_name(opts: &Options, build: &Build, dest: &Path, relative: &Path, source: &Path) -> String {
  match &opts.public_path {
    Some(prefix) => format!("{}/{}", prefix.trim_end_matches('/'), crate::graph::slashed(relative)),
    None => relative_from(dest.parent().unwrap_or(&build.out_dir), source),
  }
}

fn relative_from(from_dir: &Path, to: &Path) -> String {
  let mut from = from_dir.components().peekable();
  let mut target = to.components().peekable();

  while from.peek().is_some() && from.peek() == target.peek() {
    from.next();
    target.next();
  }

  let mut parts: Vec<String> = from.map(|_| "..".to_string()).collect();
  parts.extend(target.map(|c| c.as_os_str().to_string_lossy().into_owned()));
  parts.join("/")
}

pub fn display(path: &Path, base: &Path) -> String {
  let relative = relative_from(base, path);

  if relative.is_empty() {
    return format!("{:?}", ".");
  }

  format!("{:?}", relative)
}
