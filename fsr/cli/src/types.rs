//! `fsr types`: the declarations for every package the import map names, into
//! `types/` and the `tsconfig.json` that points at them. Declarations are read
//! by an editor and `tsc --noEmit`, never shipped, so what fsr writes under
//! `types/` is gitignored and a fetch that fails is a warning rather than a
//! build error. A declaration written there by hand is committed.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::sources::{Registry, Source, Sources};
use crate::vendor::{self, import_map_packages};
use crate::layout::Layout;
use crate::BuildError;

pub const NPM_REGISTRY: &str = "https://registry.npmjs.org";
pub const TYPES_MANIFEST: &str = ".fsr-types.json";

/// The ignore file under `<types>/` naming what fsr wrote there, so a declaration written by hand is committed.
pub const TYPES_IGNORE: &str = ".gitignore";

/// The declaration file under `<types>/` that names what an import of a
/// foreign component is, `declare module "*.vue"`, for the typechecker.
pub const FOREIGN_SHIM: &str = "foreign.d.ts";

/// The extensions of components a snapfirec plugin compiles, found by
/// scanning the sources; a template's placements add whatever else they name.
const FOREIGN_COMPONENTS: &[&str] = &["vue", "svelte"];

/// Where an application keeps its tests, which the typechecker reads beside the directories a build reads.
const TESTS_DIR: &str = "tests";

/// The packages generated code imports, so their declarations are written whether or not the import map names them.
/// The declarations of FSR's client, which an application's `@snapfire/fsr/client`, `@snapfire/fsr/host` and `@snapfire/fsr` resolve into.
pub const CLIENT_PACKAGE: &str = snapfire_fsr_lower::meaning::CLIENT_ROOT;
/// The declarations behind the generated modules and the template dialect, which no application imports by this name.
pub const AUTHORING_PACKAGE: &str = "@snapfire/fsr/authoring";
/// The declarations of `@snapfire/fsr/desktop`, which a page in an `fsr --desktop` window imports.
pub const DESKTOP_PACKAGE: &str = snapfire_fsr_host::client::DESKTOP_SPECIFIER;
const ALWAYS: &[&str] = &[AUTHORING_PACKAGE, CLIENT_PACKAGE, DESKTOP_PACKAGE];

/// The declarations the fsr packages carry, written by `fsr types` without a
/// registry since the binary is the same version as the runtime they describe.
/// The client's are the host's, which is what serves the modules they declare.
const FSR_CLIENT: &[(&str, &str)] = snapfire_fsr_host::client::TYPES;
const FSR_DESKTOP: &[(&str, &str)] = &[("index.d.ts", snapfire_fsr_host::client::DESKTOP_TYPES)];
/// The authoring module's own declarations, `index.d.ts`.
pub(crate) fn authoring_index() -> &'static str {
  FSR_AUTHORING.iter().find(|(file, _)| *file == "index.d.ts").map(|(_, text)| *text).expect("the authoring declarations have an index")
}

const FSR_AUTHORING: &[(&str, &str)] = &[
  ("index.d.ts", include_str!("../embedded/authoring/index.d.ts")),
  ("template.d.ts", include_str!("../embedded/authoring/template.d.ts")),
  ("template.react.d.ts", include_str!("../embedded/authoring/template.react.d.ts")),
  ("jsx-runtime.d.ts", include_str!("../embedded/authoring/jsx-runtime.d.ts")),
];

/// Where a terminal application's declarations of FSR's terminal modules go under `types/`, which `@snapfire/fsr/terminal` and its subpaths map to.
pub const TERMINAL_TYPES: &str = snapfire_fsr_lower::meaning::TERMINAL_ROOT;

/// The declarations of what FSR's terminal implements natively, which have no TypeScript source: `index.d.ts` from the terminal members' signatures, `core.d.ts` from the Box and Text props, `Key` and the primitives' signatures, `ink.d.ts` naming Ink's hooks and the primitives.
#[cfg(feature = "terminal")]
fn native_terminal() -> Vec<(String, String)> {
  let mut core = format!("import type {{ ReactElement, ReactNode }} from \"react\";\n\n{}\n{}\n", snapfire_fsr_terminal::prop_declarations(), crate::terminal::key_declaration());
  let mut names = Vec::new();
  for (name, signatures) in snapfire_fsr_lower::meaning::terminal_primitives() {
    for signature in signatures {
      core.push_str(&signature.declare(name));
    }
    names.push(name);
  }
  let ink = format!("export * from \"./hooks\";\nexport {{ {} }} from \"./core\";\nexport type {{ BoxProps, Extent, Key, TextProps }} from \"./core\";\n", names.join(", "));
  let index = format!("export * from \"{CLIENT_PACKAGE}/terminal/index.js\";\n{}", declared_members("terminal"));
  vec![("index.d.ts".to_owned(), index), ("core.d.ts".to_owned(), core), ("ink.d.ts".to_owned(), ink)]
}

/// The declarations of the standard members of `module`, from the signatures their rows carry.
#[cfg(feature = "terminal")]
fn declared_members(module: &str) -> String {
  let mut out = String::new();
  for member in snapfire_fsr_ir::STANDARD.iter().filter(|member| member.module == module) {
    for signature in member.signatures {
      out.push_str(&signature.declare(member.name));
    }
  }
  out
}

/// The file under [`TERMINAL_TYPES`] holding a hash of what its declarations were written from.
#[cfg(feature = "terminal")]
const TERMINAL_STAMP: &str = ".written-from";

/// The TypeScript FSR provides a terminal page, each under the name its declaration takes: Ink's hooks as `hooks`, each companion under its file's name.
#[cfg(feature = "terminal")]
fn terminal_sources() -> Vec<(String, &'static str)> {
  let mut sources = vec![("hooks.tsx".to_owned(), snapfire_fsr_lower::terminal::INK_SOURCE)];
  for (_, file, source) in snapfire_fsr_lower::terminal::COMPANIONS {
    sources.push((file.rsplit('/').next().unwrap_or(file).to_owned(), source));
  }
  sources
}

/// `.d.ts` files for `sources`, each `(name, text)` of a TypeScript file, as `snapfirec --declaration` emits them, by name.
pub fn declarations_of(sources: &[(String, &str)]) -> Result<Vec<(String, String)>, BuildError> {
  static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let root = std::env::temp_dir().join(format!("fsr-declarations-{}-{n}", std::process::id()));
  let src = root.join("src");
  std::fs::create_dir_all(&src).map_err(|e| BuildError::Io(src.clone(), e))?;
  for (name, text) in sources {
    std::fs::write(src.join(name), text).map_err(|e| BuildError::Io(src.join(name), e))?;
  }
  let config = "{\n  \"compilerOptions\": { \"target\": \"es2022\", \"outDir\": \"dist\", \"rootDir\": \"src\", \"jsx\": \"react-jsx\", \"declaration\": true },\n  \"include\": [\"src/**/*\"]\n}\n";
  std::fs::write(root.join("tsconfig.json"), config).map_err(|e| BuildError::Io(root.join("tsconfig.json"), e))?;
  let snapfirec = crate::dev::find_snapfirec(None);
  let ran = crate::owned::output(std::process::Command::new(&snapfirec).arg("--root").arg(&root).arg("--declaration"));
  let declared = match ran {
    Ok(out) if out.status.success() => sources
      .iter()
      .map(|(name, _)| {
        let stem = name.rsplit_once('.').map_or(name.as_str(), |(stem, _)| stem);
        let file = root.join("dist").join(format!("{stem}.d.ts"));
        std::fs::read_to_string(&file).map(|text| (format!("{stem}.d.ts"), text)).map_err(|e| BuildError::Io(file, e))
      })
      .collect(),
    Ok(out) => Err(BuildError::Types(format!("{} --declaration failed: {}", snapfirec.display(), String::from_utf8_lossy(&out.stderr).trim()))),
    Err(e) => Err(BuildError::Types(format!("{} could not run to declare FSR's terminal modules: {e}", snapfirec.display()))),
  };
  let _ = std::fs::remove_dir_all(&root);
  declared
}

/// Without the `terminal` feature this fsr cannot run a terminal page and does not declare its modules.
#[cfg(not(feature = "terminal"))]
fn write_terminal(app: &Path, _: &Layout, _: bool) -> Result<bool, BuildError> {
  Err(BuildError::TerminalFeature(app.to_path_buf()))
}

/// Writes the declarations of FSR's terminal modules under [`TERMINAL_TYPES`] when `always` holds or what they are written from changed since they were last written; true when it wrote them.
#[cfg(feature = "terminal")]
fn write_terminal(app: &Path, layout: &Layout, always: bool) -> Result<bool, BuildError> {
  use std::hash::{Hash, Hasher};
  let dir = app.join(&layout.types).join(TERMINAL_TYPES);
  let sources = terminal_sources();
  let natives = native_terminal();
  let mut hasher = std::collections::hash_map::DefaultHasher::new();
  (&sources, &natives).hash(&mut hasher);
  let stamp = format!("{:016x}\n", hasher.finish());
  if !always && std::fs::read_to_string(dir.join(TERMINAL_STAMP)).is_ok_and(|held| held == stamp) {
    return Ok(false);
  }
  let declared = declarations_of(&sources)?;
  std::fs::create_dir_all(&dir).map_err(|e| BuildError::Io(dir.clone(), e))?;
  for (name, text) in natives.into_iter().chain(declared) {
    std::fs::write(dir.join(&name), text).map_err(|e| BuildError::Io(dir.join(&name), e))?;
  }
  std::fs::write(dir.join(TERMINAL_STAMP), stamp).map_err(|e| BuildError::Io(dir.join(TERMINAL_STAMP), e))?;
  Ok(true)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[non_exhaustive]
pub struct TypedPackage {
  pub version: String,
  /// The package the declarations came from: the package itself, `@types/<name>`, `fsr` or `vendor` for those a vendored package carries.
  pub from: String,
  /// The declaration entry relative to `types/<name>/`.
  pub entry: String,
  /// True when the entry is a script of `declare module` blocks rather than a module, so it is included instead of path-mapped.
  #[serde(default)]
  pub ambient: bool,
}

impl TypedPackage {
  pub fn new(version: String, from: String, entry: String, ambient: bool) -> Self {
    Self { version, from, entry, ambient }
  }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[non_exhaustive]
pub struct TypesManifest {
  #[serde(default)]
  pub packages: BTreeMap<String, TypedPackage>,
}

impl TypesManifest {
  pub fn read(app: &Path, layout: &Layout) -> Result<Self, BuildError> {
    let path = app.join(&layout.types).join(TYPES_MANIFEST);
    if !path.is_file() {
      return Ok(Self::default());
    }
    let text = std::fs::read_to_string(&path).map_err(|e| BuildError::Io(path.clone(), e))?;
    serde_json::from_str(&text).map_err(|e| BuildError::Manifest(path, e.to_string()))
  }

  pub fn write(&self, app: &Path, layout: &Layout) -> Result<(), BuildError> {
    let path = app.join(&layout.types).join(TYPES_MANIFEST);
    if let Some(parent) = path.parent() {
      std::fs::create_dir_all(parent).map_err(|e| BuildError::Io(parent.to_path_buf(), e))?;
    }
    let text = serde_json::to_string_pretty(self).map_err(|e| BuildError::Manifest(path.clone(), e.to_string()))?;
    std::fs::write(&path, text + "\n").map_err(|e| BuildError::Io(path, e))?;
    self.write_ignore(app, layout)
  }

  /// `<types>/.gitignore`: the packages this manifest records, the ones fsr carries, the manifest and the shim. Left alone when it already says that.
  pub fn write_ignore(&self, app: &Path, layout: &Layout) -> Result<(), BuildError> {
    let root = app.join(&layout.types);
    let mut packages: Vec<&str> = ALWAYS.iter().copied().chain([TERMINAL_TYPES]).chain(self.packages.keys().map(String::as_str)).collect();
    packages.sort_unstable();
    packages.dedup();
    let mut text = String::from("# Written by fsr: the declarations it fetched or carries. A declaration written here by hand is committed.\n");
    for file in [TYPES_IGNORE, TYPES_MANIFEST, FOREIGN_SHIM] {
      text.push_str(&format!("/{file}\n"));
    }
    for package in packages {
      text.push_str(&format!("/{package}/\n"));
    }
    let path = root.join(TYPES_IGNORE);
    if std::fs::read_to_string(&path).is_ok_and(|held| held == text) {
      return Ok(());
    }
    std::fs::create_dir_all(&root).map_err(|e| BuildError::Io(root.clone(), e))?;
    std::fs::write(&path, text).map_err(|e| BuildError::Io(path, e))
  }
}

#[derive(Debug, Default)]
#[non_exhaustive]
pub struct TypesReport {
  /// Package, version, source.
  pub fetched: Vec<(String, String, String)>,
  pub kept: Vec<String>,
  /// Package and why.
  pub missing: Vec<(String, String)>,
  /// Package, the version it holds and the range asked of it that refuses that version.
  pub unmet: Vec<(String, String, Asked)>,
  /// The files written beside the declarations: the foreign shim and the tsconfig.
  pub written: Vec<String>,
  /// The configuration file and the TypeScript version recorded in its `[typecheck]`, when it named none.
  pub pinned: Option<(PathBuf, String)>,
}

impl TypesReport {
  /// One row per package: what it ended on when [`fill`] takes it again.
  fn record_fetched(&mut self, package: String, version: String, from: String) {
    self.fetched.retain(|(p, _, _)| *p != package);
    self.kept.retain(|p| *p != package);
    self.fetched.push((package, version, from));
  }

  fn record_kept(&mut self, package: String) {
    if !self.fetched.iter().any(|(p, _, _)| *p == package) && !self.kept.contains(&package) {
      self.kept.push(package);
    }
  }
}

/// `@scope/name` is published to DefinitelyTyped as `@types/scope__name`.
pub fn definitely_typed(package: &str) -> String {
  match package.strip_prefix('@') {
    Some(scoped) => format!("@types/{}", scoped.replacen('/', "__", 1)),
    None => format!("@types/{package}"),
  }
}

fn from_definitely_typed(package: &str) -> String {
  match package.strip_prefix("@types/") {
    Some(rest) if rest.contains("__") => format!("@{}", rest.replacen("__", "/", 1)),
    Some(rest) => rest.to_owned(),
    None => package.to_owned(),
  }
}

pub fn is_ambient(entry: &str) -> bool {
  // A file with a top-level import or export is a module, and a `declare
  // module` in it augments another package, as Vue's runtime packages do.
  if entry.lines().any(|line| line.starts_with("import ") || line.starts_with("export ")) {
    return false;
  }
  // At the start of a line: React's own declarations mention `declare module
  // "react"` inside a doc comment and a path-mapped package must stay mapped.
  entry.lines().map(str::trim_start).any(|line| line.starts_with("declare module \"") || line.starts_with("declare module '"))
}

/// The major to take declarations at: the vendored version's, else the one a
/// site's shell contract names for the framework.
fn wanted_major(vendored: Option<&str>, shell: Option<&str>) -> Option<u64> {
  vendored.or(shell).and_then(range::Version::parse).filter(|v| v.pre.is_empty()).map(|v| v.major)
}

#[derive(Deserialize)]
struct Abbreviated {
  #[serde(default, rename = "dist-tags")]
  dist_tags: BTreeMap<String, String>,
  #[serde(default)]
  versions: BTreeMap<String, serde_json::Value>,
}

#[derive(Deserialize)]
struct VersionDoc {
  version: String,
  #[serde(default)]
  types: Option<String>,
  #[serde(default)]
  typings: Option<String>,
  #[serde(default)]
  exports: Option<serde_json::Value>,
  #[serde(default)]
  main: Option<String>,
  dist: Dist,
}

#[derive(Deserialize)]
struct Dist {
  tarball: String,
}

pub(crate) fn encode(name: &str) -> String {
  name.replace('/', "%2f")
}

/// The version of `name` to take: the highest release every range accepts,
/// else the highest the first accepts, else `latest`.
pub(crate) fn choose_version(client: &fibre_http::SyncClient, registry: &Registry, name: &str, ranges: &[range::Range]) -> Result<Option<String>, BuildError> {
  let url = format!("{}/{}", registry.url(), encode(name));
  let Some(bytes) = registry.get_with(client, &url, &[("accept", "application/vnd.npm.install-v1+json")]).map_err(|e| BuildError::Http(url.clone(), e.to_string()))? else {
    return Ok(None);
  };
  let doc: Abbreviated = serde_json::from_slice(&bytes).map_err(|e| BuildError::Http(url.clone(), e.to_string()))?;
  let published: Vec<(range::Version, &String)> = doc.versions.keys().filter_map(|key| range::Version::parse(key).map(|v| (v, key))).collect();
  let best = |accepts: &dyn Fn(&range::Version) -> bool| published.iter().filter(|(v, _)| accepts(v)).max_by(|a, b| a.0.cmp(&b.0)).map(|(_, key)| (*key).clone());
  if let Some(first) = ranges.first() {
    if let Some(version) = best(&|v| ranges.iter().all(|r| r.satisfies(v))).or_else(|| best(&|v| first.satisfies(v))) {
      return Ok(Some(version));
    }
  }
  Ok(doc.dist_tags.get("latest").cloned())
}

fn version_doc(client: &fibre_http::SyncClient, registry: &Registry, name: &str, version: &str) -> Result<VersionDoc, BuildError> {
  let url = format!("{}/{}/{version}", registry.url(), encode(name));
  let bytes = registry_get(client, registry, &url)?.ok_or_else(|| BuildError::Http(url.clone(), "HTTP 404".to_owned()))?;
  serde_json::from_slice(&bytes).map_err(|e| BuildError::Http(url, e.to_string()))
}

/// One GET of `url` through `registry`, which sends its token only to its own origin. `None` for a 404.
pub(crate) fn registry_get(client: &fibre_http::SyncClient, registry: &Registry, url: &str) -> Result<Option<Vec<u8>>, BuildError> {
  registry.get(client, url).map_err(|e| BuildError::Http(url.to_owned(), e.to_string()))
}

/// Unpacks every declaration file of a tarball under `dir`, paths relative to the package root.
fn unpack_declarations(bytes: &[u8], dir: &Path) -> Result<usize, BuildError> {
  let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
  let mut count = 0;
  let entries = archive.entries().map_err(|e| BuildError::Io(dir.to_path_buf(), e))?;
  for entry in entries {
    let mut entry = entry.map_err(|e| BuildError::Io(dir.to_path_buf(), e))?;
    let path = entry.path().map_err(|e| BuildError::Io(dir.to_path_buf(), e))?.into_owned();
    let name = path.to_string_lossy();
    let keep = name.ends_with(".d.ts") || name.ends_with(".d.mts") || name.ends_with(".d.cts") || name.ends_with("/package.json");
    if !keep {
      continue;
    }
    let rel: PathBuf = path.components().skip(1).collect();
    if rel.as_os_str().is_empty() || rel.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
      continue;
    }
    let target = dir.join(&rel);
    if let Some(parent) = target.parent() {
      std::fs::create_dir_all(parent).map_err(|e| BuildError::Io(parent.to_path_buf(), e))?;
    }
    let mut content = Vec::new();
    entry.read_to_end(&mut content).map_err(|e| BuildError::Io(target.clone(), e))?;
    std::fs::write(&target, content).map_err(|e| BuildError::Io(target, e))?;
    count += 1;
  }
  Ok(count)
}

/// Writes the declarations `fsr` carries for its own packages when the app's
/// copies are absent or differ from them, so an application cannot typecheck
/// against a client older than the binary that built it. Reads no network.
pub fn refresh_embedded(app: &Path) -> Result<Vec<PathBuf>, BuildError> {
  let layout = Layout::of(app)?;
  let root = app.join(&layout.types);
  let mut refreshed = Vec::new();
  let mut manifest = TypesManifest::read(app, &layout)?;
  let mut recorded = false;
  for (package, files) in [(CLIENT_PACKAGE, FSR_CLIENT), (AUTHORING_PACKAGE, FSR_AUTHORING), (DESKTOP_PACKAGE, FSR_DESKTOP)] {
    let dir = root.join(package);
    let stale = files.iter().any(|(name, content)| std::fs::read_to_string(dir.join(name)).map(|held| held != *content).unwrap_or(true));
    if stale {
      write_embedded(app, &layout, package, files)?;
      refreshed.push(dir);
    }
    if manifest.packages.get(package) != Some(&embedded_record()) {
      manifest.packages.insert(package.to_owned(), embedded_record());
      recorded = true;
    }
  }
  if recorded && root.join(TYPES_MANIFEST).is_file() {
    manifest.write(app, &layout)?;
  }
  if crate::is_terminal_app(app) && write_terminal(app, &layout, false)? {
    refreshed.push(root.join(TERMINAL_TYPES));
  }
  manifest.write_ignore(app, &layout)?;
  Ok(refreshed)
}

/// The record of a package whose declarations this binary carries.
fn embedded_record() -> TypedPackage {
  TypedPackage { version: env!("CARGO_PKG_VERSION").to_owned(), from: "fsr".to_owned(), entry: "index.d.ts".to_owned(), ambient: false }
}

fn write_embedded(app: &Path, layout: &Layout, package: &str, files: &[(&str, &str)]) -> Result<(), BuildError> {
  let dir = app.join(&layout.types).join(package);
  std::fs::create_dir_all(&dir).map_err(|e| BuildError::Io(dir.clone(), e))?;
  for (name, content) in files {
    let path = dir.join(name);
    if let Some(parent) = path.parent() {
      std::fs::create_dir_all(parent).map_err(|e| BuildError::Io(parent.to_path_buf(), e))?;
    }
    std::fs::write(&path, content).map_err(|e| BuildError::Io(path, e))?;
  }
  Ok(())
}

struct Fetched {
  from: String,
  version: String,
  entry: String,
  ambient: bool,
}

/// Declarations for `package` into `<types>/<package>/`: from the package
/// itself when it declares them, else from DefinitelyTyped, each at the
/// version [`choose_version`] picks for the ranges `asked` holds of it. The
/// candidate the first range names is tried first.
fn fetch_npm(client: &fibre_http::SyncClient, registry: &Registry, app: &Path, layout: &Layout, package: &str, asked: &[Asked]) -> Result<Option<Fetched>, BuildError> {
  let dir = app.join(&layout.types).join(package);
  let mut candidates: Vec<String> = vec![package.to_owned()];
  if !package.starts_with("@types/") {
    candidates.push(definitely_typed(package));
  }
  if asked.iter().find_map(|a| a.of.as_deref()) == Some(definitely_typed(package).as_str()) {
    candidates.reverse();
  }
  for name in candidates {
    let ranges: Vec<range::Range> = asked.iter().filter(|a| a.applies_to(&name)).filter_map(|a| range::Range::parse(&a.range)).collect();
    let Some(version) = choose_version(client, registry, &name, &ranges)? else { continue };
    let doc = version_doc(client, registry, &name, &version)?;
    let bytes = registry_get(client, registry, &doc.dist.tarball)?.ok_or_else(|| BuildError::Http(doc.dist.tarball.clone(), "HTTP 404".to_owned()))?;
    if dir.exists() {
      std::fs::remove_dir_all(&dir).map_err(|e| BuildError::Io(dir.clone(), e))?;
    }
    let count = unpack_declarations(&bytes, &dir)?;
    let entry = declaration_entries(&doc).into_iter().find(|entry| dir.join(entry).is_file());
    let Some(entry) = entry.filter(|_| count > 0) else {
      let _ = std::fs::remove_dir_all(&dir);
      continue;
    };
    let entry_path = dir.join(&entry);
    let ambient = is_ambient(&std::fs::read_to_string(&entry_path).map_err(|e| BuildError::Io(entry_path.clone(), e))?);
    return Ok(Some(Fetched { from: name, version: doc.version, entry, ambient }));
  }
  Ok(None)
}

/// Where a package's declarations may start, in the order TypeScript would
/// look: `types`, `typings`, the `types` condition of `exports["."]`, a
/// `.d.ts` beside `main`, and `index.d.ts`.
fn declaration_entries(doc: &VersionDoc) -> Vec<String> {
  let mut out: Vec<String> = Vec::new();
  out.extend(doc.types.clone());
  out.extend(doc.typings.clone());
  out.extend(doc.exports.as_ref().and_then(exported_types));
  out.extend(doc.main.as_deref().and_then(|main| {
    [(".js", ".d.ts"), (".cjs", ".d.cts"), (".mjs", ".d.mts")].iter().find_map(|(js, dts)| main.strip_suffix(js).map(|stem| format!("{stem}{dts}")))
  }));
  out.push("index.d.ts".to_owned());
  out.into_iter().map(|entry| entry.trim_start_matches("./").to_owned()).collect()
}

/// The `types` an `exports` map gives the package root: the `"."` entry when
/// the map has subpaths, conditions read in order, the first array item that has one.
fn exported_types(exports: &serde_json::Value) -> Option<String> {
  fn conditions(value: &serde_json::Value) -> Option<String> {
    match value {
      serde_json::Value::String(path) => [".d.ts", ".d.mts", ".d.cts"].iter().any(|ext| path.ends_with(ext)).then(|| path.clone()),
      serde_json::Value::Array(items) => items.iter().find_map(conditions),
      serde_json::Value::Object(map) => map.iter().find_map(|(condition, value)| match (condition.starts_with("types"), value) {
        (true, serde_json::Value::String(path)) => Some(path.clone()),
        _ => conditions(value),
      }),
      _ => None,
    }
  }
  match exports {
    serde_json::Value::Object(map) if map.keys().any(|k| k.starts_with('.')) => map.get(".").and_then(conditions),
    other => conditions(other),
  }
}

/// Fills the types directory for the fsr packages and every package the import
/// map names: the fsr packages from the binary, the rest from the npm registry
/// at the vendored major when `fsr add` recorded one, else for a site at the
/// major its shell's contract names for the framework. A package already present
/// is kept unless `refresh`.
pub fn fetch(app: &Path, refresh: bool) -> Result<TypesReport, BuildError> {
  let layout = Layout::of(app)?;
  let mut report = TypesReport::default();
  let mut manifest = TypesManifest::read(app, &layout)?;

  fill(app, &layout, &mut manifest, wanted(app, &layout)?, refresh, &Sources::of(app, NPM_REGISTRY)?, &mut report)?;
  manifest.write(app, &layout)?;
  let vendor = layout.vendor.trim_end_matches('/');
  for (module, declaration) in disk_declarations(app, &layout)? {
    match declaration {
      Some(_) => report.record_kept(module.specifier),
      None => report.missing.push((module.specifier, format!("a module in the vendor tree with no declaration beside `{vendor}/{}`", module.file))),
    }
  }
  let shim = write_foreign_shim(app, &layout, &[])?;
  if let Some(path) = &shim {
    report.written.push(path.clone());
  }
  let generated = app.join("generated").is_dir();
  let path = app.join("tsconfig.json");
  let declared = app.join(snapfire_fsr_lower::vue::PROPS_DECLARATION_DIR).is_dir();
  let shadowed: Vec<(String, String)> = shadowed_components(app)
    .into_iter()
    .filter_map(|(file, _)| [snapfire_fsr_lower::vue::props_declaration_path(&file), shadowed_declaration_path(&file)].into_iter().find(|path| app.join(path).is_file()).map(|path| (file, path)))
    .collect();
  std::fs::write(&path, tsconfig(app, generated, shim.is_some(), declared, &shadowed)?).map_err(|e| BuildError::Io(path, e))?;
  report.written.push("tsconfig.json".to_owned());
  report.pinned = crate::typecheck::pin(app, None)?;
  Ok(report)
}

/// What a build fetches before it checks, from the npm registry: see [`fetch_missing_from`].
pub fn fetch_missing(app: &Path) -> Result<TypesReport, BuildError> {
  fetch_missing_from(app, NPM_REGISTRY)
}

/// What `fsr build` fetches before it checks: when [`missing`] or [`unmet`]
/// names anything, what `fsr types` would fetch from `registry`, recorded in
/// the manifest, `registry` standing for the registry when the configuration
/// names none. The build writes the tsconfig and the shim itself.
pub(crate) fn fetch_missing_from(app: &Path, registry: &str) -> Result<TypesReport, BuildError> {
  let layout = Layout::of(app)?;
  let mut report = TypesReport::default();
  let declarations = Declarations::read(app)?;
  if declarations.missing_packages().is_empty() && declarations.unmet().is_empty() {
    return Ok(report);
  }
  let mut manifest = TypesManifest::read(app, &layout)?;
  fill(app, &layout, &mut manifest, wanted(app, &layout)?, false, &Sources::of(app, registry)?, &mut report)?;
  manifest.write(app, &layout)?;
  Ok(report)
}

/// How many times [`fill`] takes one package, so ranges that keep moving each
/// other's versions settle.
const TAKES: usize = 3;

/// Fills the types directory for `roots` and each package their declarations
/// import: the fsr packages from the binary, the rest from `registry` at the
/// version every range asked of it accepts, the first of them the vendored or
/// a site's shell's major for a root. A package whose entry is on disk is kept
/// unless `refresh` or a range asked of it refuses the version it holds, and
/// one fetched again for a later range has its dependencies walked again.
fn fill(app: &Path, layout: &Layout, manifest: &mut TypesManifest, roots: Vec<String>, refresh: bool, sources: &Sources, report: &mut TypesReport) -> Result<(), BuildError> {
  let client = vendor::client()?;
  let mut asked = pins(app, layout)?;
  let mut queue: std::collections::VecDeque<String> = roots.into_iter().collect();
  let mut taken: BTreeMap<String, usize> = BTreeMap::new();
  while let Some(package) = queue.pop_front() {
    let times = taken.entry(package.clone()).or_insert(0);
    if *times >= TAKES {
      continue;
    }
    *times += 1;
    let asks = asked.get(&package).cloned().unwrap_or_default();
    let dir = app.join(&layout.types).join(&package);
    let embedded = match package.as_str() {
      CLIENT_PACKAGE => Some(FSR_CLIENT),
      AUTHORING_PACKAGE => Some(FSR_AUTHORING),
      DESKTOP_PACKAGE => Some(FSR_DESKTOP),
      _ => None,
    };
    if let Some(files) = embedded {
      write_embedded(app, layout, &package, files)?;
      if package == CLIENT_PACKAGE && crate::is_terminal_app(app) {
        write_terminal(app, layout, refresh)?;
      }
      manifest.packages.insert(package.clone(), embedded_record());
      report.record_fetched(package, env!("CARGO_PKG_VERSION").to_owned(), "fsr".to_owned());
      continue;
    }
    let entry = manifest.packages.get(&package).map(|typed| typed.entry.clone()).unwrap_or_else(|| "index.d.ts".to_owned());
    if dir.join(&entry).is_file() && !refresh && accepted(&asks, held(app, layout, &package, manifest).as_ref()) {
      report.record_kept(package.clone());
      if let Some(typed) = manifest.packages.get_mut(&package) {
        if let Ok(text) = std::fs::read_to_string(dir.join(&typed.entry)) {
          typed.ambient = is_ambient(&text);
        }
      }
    } else if let Some(vendored) = vendored_declarations(app, layout, &package)? {
      report.record_fetched(package.clone(), vendored.version.clone(), vendored.from.clone());
      manifest.packages.insert(package.clone(), vendored);
    } else if package.starts_with("@snapfire/") {
      report.missing.push((package, "not a package fsr knows".to_owned()));
      continue;
    } else {
      let registry = match sources.source(&package)? {
        Source::Registry(registry) => registry,
        Source::Disk => {
          report.missing.push((package, "[vendor.sources] reads it from disk and the vendor tree carries no declaration for it".to_owned()));
          continue;
        }
      };
      match fetch_npm(&client, &registry, app, layout, &package, &asks)? {
        Some(fetched) => {
          manifest.packages.insert(package.clone(), TypedPackage { version: fetched.version.clone(), from: fetched.from.clone(), entry: fetched.entry, ambient: fetched.ambient });
          report.record_fetched(package.clone(), fetched.version, fetched.from);
        }
        None => {
          report.missing.push((package, "no `types` in the package and nothing on DefinitelyTyped".to_owned()));
          continue;
        }
      }
    }
    for asks in asked.values_mut() {
      asks.retain(|a| a.by != package);
    }
    for (dependency, ask) in requirements_of(app, layout, &package) {
      asked.entry(dependency.clone()).or_default().push(ask);
      let refused = taken.contains_key(&dependency) && !accepted(&asked[&dependency], held(app, layout, &dependency, manifest).as_ref());
      if (!taken.contains_key(&dependency) || refused) && !queue.contains(&dependency) {
        queue.push_back(dependency);
      }
    }
  }
  for (package, asks) in &asked {
    if let Some(holding) = held(app, layout, package, manifest) {
      report.unmet.extend(refusing(asks, &holding).map(|ask| (package.clone(), holding.1.to_string(), ask.clone())));
    }
  }
  Ok(())
}

/// Declarations a vendored package carries beside its entry, `index.d.ts` for
/// `index.min.js` or `index.bundle.mjs`, copied into `<types>/<package>/` with
/// every other `.d.ts` in that directory. The entry is the vendor manifest's,
/// else the import map's for a package fsr did not vendor.
/// `None` when the package is not vendored or ships none, so the registry is
/// asked instead.
fn vendored_declarations(app: &Path, layout: &Layout, package: &str) -> Result<Option<TypedPackage>, BuildError> {
  let manifest = vendor::VendorManifest::read(app, layout)?;
  let (version, entry) = match manifest.packages.get(package) {
    Some(vendored) => {
      let Some(entry) = vendored.entries.get(package).or_else(|| vendored.entries.values().next()) else { return Ok(None) };
      (vendored.version.clone(), entry.clone())
    }
    None => {
      let map = vendor::read_import_map(app, layout)?;
      let base = format!("{}/", layout.base.trim_end_matches('/'));
      let Some(entry) = vendor::imports_of(&map).and_then(|imports| imports.get(package)).and_then(|url| url.as_str()).and_then(|url| url.strip_prefix(&base)) else { return Ok(None) };
      (String::new(), entry.to_owned())
    }
  };
  let entry = app.join(&layout.vendor).join(entry);
  let (Some(dir), Some(name)) = (entry.parent(), entry.file_name().and_then(|n| n.to_str())) else { return Ok(None) };
  let declaration = declaration_beside(name);
  if !dir.join(&declaration).is_file() {
    return Ok(None);
  }
  let into = app.join(&layout.types).join(package);
  std::fs::create_dir_all(&into).map_err(|e| BuildError::Io(into.clone(), e))?;
  for file in std::fs::read_dir(dir).map_err(|e| BuildError::Io(dir.to_path_buf(), e))?.flatten() {
    let path = file.path();
    if path.to_string_lossy().ends_with(".d.ts") {
      let to = into.join(file.file_name());
      std::fs::copy(&path, &to).map_err(|e| BuildError::Io(to, e))?;
    }
  }
  let text = std::fs::read_to_string(into.join(&declaration)).unwrap_or_default();
  Ok(Some(TypedPackage { version, from: "vendor".to_owned(), entry: declaration, ambient: is_ambient(&text) }))
}

/// The declaration file a script's own declarations are in: `alert.d.ts` for `alert.min.js` or `alert.js`.
fn declaration_beside(file: &str) -> String {
  format!("{}.d.ts", file.split('.').next().unwrap_or(file))
}

/// Each [`vendor::DiskModule`] with the `.d.ts` beside its file, relative to the application, `None` when there is none.
fn disk_declarations(app: &Path, layout: &Layout) -> Result<Vec<(vendor::DiskModule, Option<String>)>, BuildError> {
  let vendor = layout.vendor.trim_end_matches('/');
  Ok(
    vendor::disk_modules(app, layout)?
      .into_iter()
      .map(|module| {
        let (dir, name) = module.file.rsplit_once('/').map_or(("", module.file.as_str()), |(dir, name)| (dir, name));
        let declaration = match dir {
          "" => format!("{vendor}/{}", declaration_beside(name)),
          dir => format!("{vendor}/{dir}/{}", declaration_beside(name)),
        };
        let found = app.join(&declaration).is_file().then_some(declaration);
        (module, found)
      })
      .collect(),
  )
}

pub fn source_dirs(app: &Path) -> Vec<&'static str> {
  snapfire_fsr_lower::CODE_DIRS.into_iter().chain([TESTS_DIR]).filter(|dir| app.join(dir).is_dir()).collect()
}

/// `<types>/foreign.d.ts`: what an import of a component the build does not
/// read is, for the typechecker. Every `FOREIGN_COMPONENTS` file under the
/// source directories counts, plus the modules `placed` names, which is what
/// a build's templates import. `None` when there is nothing foreign.
pub fn foreign_shim(app: &Path, placed: &[String]) -> Option<String> {
  let mut extensions: Vec<String> = placed
    .iter()
    .filter_map(|m| Path::new(m.split_once('#').map(|(f, _)| f).unwrap_or(m)).extension().and_then(|e| e.to_str()).map(str::to_owned))
    .collect();
  for dir in source_dirs(app) {
    collect_foreign(&app.join(dir), &mut extensions);
  }
  extensions.sort();
  extensions.dedup();
  if extensions.is_empty() {
    return None;
  }
  let mut out = String::from("// Generated by fsr. Do not edit.\n");
  for ext in extensions {
    match ext.as_str() {
      // Loose on purpose: a template places the component with the props the
      // build reads; the browser types the component's own script itself.
      framework @ ("vue" | "svelte") => out.push_str(&format!("\ndeclare module \"*.{framework}\" {{\n  const component: (props: {{ [prop: string]: unknown }}) => any;\n  export default component;\n}}\n")),
      other => out.push_str(&format!("\ndeclare module \"*.{other}\" {{\n  const component: unknown;\n  export default component;\n}}\n")),
    }
  }
  Some(out)
}

/// Where the build declares a shadowed component for the typechecker.
pub const SHADOWED_DIR: &str = "generated/shadowed";

/// The extensions TypeScript adds to a specifier it does not recognise, in the order it tries them.
const ADDED_EXTENSIONS: &[&str] = &[".ts", ".tsx", ".d.ts", ".js", ".jsx"];

/// Each `FOREIGN_COMPONENTS` file under the source directories with a module
/// beside it named for the component plus a script extension, compared
/// without case as macOS and Windows compare names, paired with that module.
/// TypeScript resolves an import of such a component to the module, so the
/// typechecker reaches it through an exact `paths` entry instead.
pub fn shadowed_components(app: &Path) -> Vec<(String, String)> {
  let mut out = Vec::new();
  for dir in source_dirs(app) {
    collect_shadowed(app, &app.join(dir), &mut out);
  }
  out.sort();
  out
}

fn collect_shadowed(app: &Path, dir: &Path, into: &mut Vec<(String, String)>) {
  let Ok(entries) = std::fs::read_dir(dir) else { return };
  let mut names: Vec<(PathBuf, String)> = entries.flatten().map(|entry| (entry.path(), entry.file_name().to_string_lossy().into_owned())).collect();
  names.sort();
  for (path, name) in &names {
    if path.is_dir() {
      collect_shadowed(app, path, into);
      continue;
    }
    let foreign = Path::new(name).extension().and_then(|e| e.to_str()).is_some_and(|ext| FOREIGN_COMPONENTS.contains(&ext));
    if !foreign {
      continue;
    }
    let wanted: Vec<String> = ADDED_EXTENSIONS.iter().map(|ext| format!("{name}{ext}").to_lowercase()).collect();
    let module = wanted.iter().find_map(|want| names.iter().find(|(_, other)| other.to_lowercase() == *want));
    if let Some((module, _)) = module {
      let rel = |p: &Path| p.strip_prefix(app).unwrap_or(p).to_string_lossy().replace('\\', "/");
      into.push((rel(path), rel(module)));
    }
  }
}

/// The declaration [`shadowed_components`] has the typechecker read for `file`.
pub fn shadowed_declaration_path(file: &str) -> String {
  format!("{SHADOWED_DIR}/{file}.d.ts")
}

/// The loose declaration of a shadowed component, the one the shim gives every other.
pub fn shadowed_declaration(file: &str) -> String {
  let component = match Path::new(file).extension().and_then(|e| e.to_str()) {
    Some("vue" | "svelte") => "(props: { [prop: string]: unknown }) => any",
    _ => "unknown",
  };
  format!("// Generated by fsr. Do not edit.\n\ndeclare const component: {component};\nexport default component;\n")
}

fn collect_foreign(dir: &Path, into: &mut Vec<String>) {
  let Ok(entries) = std::fs::read_dir(dir) else { return };
  for entry in entries.flatten() {
    let path = entry.path();
    if path.is_dir() {
      collect_foreign(&path, into);
    } else if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
      if FOREIGN_COMPONENTS.contains(&ext) && !into.iter().any(|held| held == ext) {
        into.push(ext.to_owned());
      }
    }
  }
}

/// Writes the shim under `<types>/` or removes a stale one when there is
/// nothing foreign any more. The path written, relative to the app.
pub fn write_foreign_shim(app: &Path, layout: &Layout, placed: &[String]) -> Result<Option<String>, BuildError> {
  let rel = format!("{}/{FOREIGN_SHIM}", layout.types.trim_end_matches('/'));
  let path = app.join(&rel);
  match foreign_shim(app, placed) {
    Some(shim) => {
      if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| BuildError::Io(parent.to_path_buf(), e))?;
      }
      std::fs::write(&path, shim).map_err(|e| BuildError::Io(path, e))?;
      Ok(Some(rel))
    }
    None => {
      if path.is_file() {
        std::fs::remove_file(&path).map_err(|e| BuildError::Io(path, e))?;
      }
      Ok(None)
    }
  }
}

/// A range asked of a package's declarations: by a package whose own
/// declarations import it, or by the vendored version or a site's shell for a
/// package the import map names.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Asked {
  pub by: String,
  /// The npm package the range is a range of, the dependency or its
  /// `@types/` package; `None` for whichever supplies the declarations.
  pub of: Option<String>,
  pub range: String,
}

impl Asked {
  fn applies_to(&self, npm: &str) -> bool {
    self.of.as_deref().is_none_or(|of| of == npm)
  }
}

/// What the packages the import map names are held to before any package asks:
/// the vendored version's major, else the one a site's shell names, with the
/// vendored version itself for declarations the package carries.
fn pins(app: &Path, layout: &Layout) -> Result<BTreeMap<String, Vec<Asked>>, BuildError> {
  let vendored = crate::vendor::running(app, layout)?;
  let shell = crate::vendor::shell_beside(app)?.map(|contract| contract.frameworks).unwrap_or_default();
  let mut out = BTreeMap::new();
  for package in wanted(app, layout)? {
    let vendored_version = vendored.packages.get(&package).map(|p| p.version.as_str());
    // A range `fsr add` recorded before it recorded what it was served.
    if let Some(range) = vendored_version.filter(|version| range::Version::parse(version).is_none() && range::Range::parse(version).is_some()) {
      out.insert(package, vec![Asked { by: format!("the vendored {range}"), of: None, range: range.to_owned() }]);
      continue;
    }
    let shell = shell.get(&package).map(String::as_str);
    let Some(version) = vendored_version.or(shell).filter(|version| range::Version::parse(version).is_some()) else { continue };
    let by = match vendored_version {
      Some(version) => format!("the vendored {version}"),
      None => "the shell".to_owned(),
    };
    // Declarations the package carries itself describe the version they came with; a
    // DefinitelyTyped package is versioned apart and only keeps the major. The version is
    // first, since its major does not accept a prerelease such as `1.0.0-beta.9`.
    let mut asks = vec![Asked { by: by.clone(), of: Some(package.clone()), range: format!("={version}") }];
    if let Some(major) = wanted_major(vendored_version, shell) {
      asks.push(Asked { by, of: None, range: format!("^{major}") });
    }
    out.insert(package, asks);
  }
  Ok(out)
}

/// What the declarations under `<types>/<package>/` need beside them, read
/// from the `package.json` they came with, each with the range asked of it:
/// every dependency of a DefinitelyTyped package, and of a package carrying
/// its own declarations only those they import, `vue` re-exporting
/// `@vue/runtime-dom`.
fn requirements_of(app: &Path, layout: &Layout, package: &str) -> Vec<(String, Asked)> {
  let dir = app.join(&layout.types).join(package);
  let Ok(text) = std::fs::read_to_string(dir.join("package.json")) else { return Vec::new() };
  let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else { return Vec::new() };
  let Some(dependencies) = value.get("dependencies").and_then(|d| d.as_object()) else { return Vec::new() };
  let range = |name: &str| dependencies.get(name).and_then(|r| r.as_str()).unwrap_or("*").to_owned();
  let ask = |name: &str| Asked { by: package.to_owned(), of: Some(name.to_owned()), range: range(name) };
  match value.get("name").and_then(|n| n.as_str()).is_some_and(|n| n.starts_with("@types/")) {
    true => dependencies.keys().map(|k| (from_definitely_typed(k), ask(k))).collect(),
    false => imported_dependencies(&dir, dependencies.keys()).into_iter().map(|name| (name.clone(), ask(&name))).collect(),
  }
}

/// The npm package the declarations under `<types>/<package>/` came from and
/// its version: the manifest's record, else their own `package.json`.
fn held(app: &Path, layout: &Layout, package: &str, manifest: &TypesManifest) -> Option<(String, range::Version)> {
  if let Some(typed) = manifest.packages.get(package).filter(|t| !t.from.is_empty() && t.from != "fsr") {
    return Some((typed.from.clone(), range::Version::parse(&typed.version)?));
  }
  let text = std::fs::read_to_string(app.join(&layout.types).join(package).join("package.json")).ok()?;
  let value: serde_json::Value = serde_json::from_str(&text).ok()?;
  Some((value.get("name")?.as_str()?.to_owned(), range::Version::parse(value.get("version")?.as_str()?)?))
}

/// The ranges in `asks` that apply to what `holding` came from and refuse its
/// version. A range that does not parse, a dist-tag or a URL, refuses nothing.
fn refusing<'a>(asks: &'a [Asked], holding: &'a (String, range::Version)) -> impl Iterator<Item = &'a Asked> {
  asks.iter().filter(|a| a.applies_to(&holding.0) && range::Range::parse(&a.range).is_some_and(|r| !r.satisfies(&holding.1)))
}

/// Whether what is held meets every range asked of it; a package with no version to judge does.
fn accepted(asks: &[Asked], holding: Option<&(String, range::Version)>) -> bool {
  holding.is_none_or(|holding| refusing(asks, holding).next().is_none())
}

/// The names among `dependencies` that a declaration file under `dir` imports,
/// re-exports or references by a bare specifier.
fn imported_dependencies<'a>(dir: &Path, dependencies: impl Iterator<Item = &'a String>) -> Vec<String> {
  let mut imported = std::collections::BTreeSet::new();
  let mut pending = vec![dir.to_path_buf()];
  while let Some(at) = pending.pop() {
    let Ok(entries) = std::fs::read_dir(&at) else { continue };
    for entry in entries.flatten() {
      let path = entry.path();
      if path.is_dir() {
        pending.push(path);
      } else if [".d.ts", ".d.mts", ".d.cts"].iter().any(|ext| path.to_string_lossy().ends_with(ext)) {
        if let Ok(text) = std::fs::read_to_string(&path) {
          imported.extend(bare_imports(&text));
        }
      }
    }
  }
  dependencies.filter(|name| imported.contains(name.as_str())).cloned().collect()
}

/// The package each bare specifier in a declaration file names: `from`,
/// `import(...)` and `/// <reference types>`, a scoped name kept whole.
fn bare_imports(text: &str) -> Vec<String> {
  static SPECIFIER: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
  let specifier = SPECIFIER.get_or_init(|| regex::Regex::new(r#"(?:\bfrom\s*|\bimport\s*\(\s*|<reference\s+types\s*=\s*)["']([^"'./][^"']*)["']"#).expect("the pattern compiles"));
  specifier
    .captures_iter(text)
    .map(|c| {
      let spec = &c[1];
      let mut parts = spec.split('/');
      match (parts.next(), parts.next()) {
        (Some(scope), Some(name)) if scope.starts_with('@') => format!("{scope}/{name}"),
        (Some(name), _) => name.to_owned(),
        _ => spec.to_owned(),
      }
    })
    .collect()
}

/// Every package under the types directory whose declaration entry is on disk, with what the manifest knows about it: the entry it records, else `index.d.ts`.
pub fn present(app: &Path, layout: &Layout) -> Result<Vec<(String, TypedPackage)>, BuildError> {
  let manifest = TypesManifest::read(app, layout)?;
  let root = app.join(&layout.types);
  let mut out = Vec::new();
  if !root.is_dir() {
    return Ok(out);
  }
  let mut dirs: Vec<PathBuf> = Vec::new();
  for entry in std::fs::read_dir(&root).map_err(|e| BuildError::Io(root.clone(), e))?.flatten() {
    let path = entry.path();
    if !path.is_dir() {
      continue;
    }
    if path.file_name().is_some_and(|n| n.to_string_lossy().starts_with('@')) {
      for scoped in std::fs::read_dir(&path).map_err(|e| BuildError::Io(path.clone(), e))?.flatten() {
        if scoped.path().is_dir() {
          dirs.push(scoped.path());
        }
      }
    } else {
      dirs.push(path);
    }
  }
  for dir in dirs {
    let name = dir.strip_prefix(&root).unwrap_or(&dir).to_string_lossy().replace('\\', "/");
    let typed = manifest.packages.get(&name).cloned().unwrap_or_else(|| TypedPackage { entry: "index.d.ts".to_owned(), ..TypedPackage::default() });
    if dir.join(&typed.entry).is_file() {
      out.push((name, typed));
    }
  }
  out.sort_by(|a, b| a.0.cmp(&b.0));
  Ok(out)
}

/// Every package the application needs declarations for: the fsr packages and
/// whatever the import map names.
fn wanted(app: &Path, layout: &Layout) -> Result<Vec<String>, BuildError> {
  let mut packages: Vec<String> = ALWAYS.iter().map(|s| (*s).to_owned()).collect();
  // A terminal page is written against React's API, which FSR runs itself, so no import map names it.
  if crate::is_terminal_app(app) {
    packages.push("react".to_owned());
  }
  for package in import_map_packages(app, layout)? {
    if !packages.contains(&package) {
      packages.push(package);
    }
  }
  Ok(packages)
}

/// The packages the application needs declarations for, [`wanted`] and what
/// the declarations on disk import, walked as [`fill`] walks them, with every
/// range asked of each. A package's own needs are known only once it is
/// present, so one that is missing adds none until it is fetched.
struct Closure {
  order: Vec<String>,
  asked: BTreeMap<String, Vec<Asked>>,
}

fn closure(app: &Path, layout: &Layout, present: &[(String, TypedPackage)]) -> Result<Closure, BuildError> {
  let mut asked = pins(app, layout)?;
  let mut order: Vec<String> = Vec::new();
  let mut queue: std::collections::VecDeque<String> = wanted(app, layout)?.into_iter().collect();
  while let Some(package) = queue.pop_front() {
    if order.contains(&package) {
      continue;
    }
    if present.iter().any(|(name, _)| *name == package) {
      for (dependency, ask) in requirements_of(app, layout, &package) {
        asked.entry(dependency.clone()).or_default().push(ask);
        queue.push_back(dependency);
      }
    }
    order.push(package);
  }
  Ok(Closure { order, asked })
}

/// What [`present`] finds plus the packages this binary carries, which every
/// build writes after its tsconfig and report are computed.
pub fn declared_packages(app: &Path, layout: &Layout) -> Result<Vec<(String, TypedPackage)>, BuildError> {
  let mut out = present(app, layout)?;
  for package in ALWAYS {
    if !out.iter().any(|(name, _)| name == package) {
      out.push(((*package).to_owned(), embedded_record()));
    }
  }
  out.sort_by(|a, b| a.0.cmp(&b.0));
  Ok(out)
}

/// One reading of the types directory against what the application needs:
/// the closure walked once, which every check a build makes reads.
pub struct Declarations {
  app: PathBuf,
  layout: Layout,
  present: Vec<(String, TypedPackage)>,
  manifest: TypesManifest,
  closure: Closure,
  disk: Vec<(vendor::DiskModule, Option<String>)>,
}

impl Declarations {
  pub fn read(app: &Path) -> Result<Self, BuildError> {
    let layout = Layout::of(app)?;
    let present = declared_packages(app, &layout)?;
    let manifest = TypesManifest::read(app, &layout)?;
    let closure = closure(app, &layout, &present)?;
    let disk = disk_declarations(app, &layout)?;
    Ok(Self { app: app.to_path_buf(), layout, present, manifest, closure, disk })
  }

  /// The needed packages a registry can supply that have no declarations under `types/`.
  fn missing_packages(&self) -> Vec<String> {
    self.closure.order.iter().filter(|package| !self.present.iter().any(|(name, _)| name == *package)).cloned().collect()
  }

  /// The needed packages with no declarations under `types/`. tsc reports a
  /// wanted one as an unresolved module per import and then hundreds of
  /// untyped JSX elements; under `skipLibCheck` it reports nothing for a
  /// dependency, only the names it would have supplied once the application
  /// imports them.
  /// A module in the vendor tree with no declaration beside its file is
  /// missing too, by its specifier.
  pub fn missing(&self) -> Vec<String> {
    let mut out = self.missing_packages();
    out.extend(self.disk.iter().filter(|(_, declaration)| declaration.is_none()).map(|(module, _)| module.specifier.clone()));
    out
  }

  /// Each package on disk whose version a range asked of it refuses: the package, the version it holds and the range.
  pub fn unmet(&self) -> Vec<(String, String, Asked)> {
    let mut out = Vec::new();
    for package in &self.closure.order {
      let (Some(asks), Some(holding)) = (self.closure.asked.get(package), held(&self.app, &self.layout, package, &self.manifest)) else { continue };
      out.extend(refusing(asks, &holding).map(|ask| (package.clone(), holding.1.to_string(), ask.clone())));
    }
    out
  }

  /// The `types` rows of the build report: one per package the closure
  /// needs, each naming a range asked of it that the version it holds does not meet.
  pub fn status(&self) -> Vec<(String, String)> {
    let unmet = self.unmet();
    let mut rows = Vec::new();
    for package in &self.closure.order {
      let mut row = match self.present.iter().find(|(n, _)| n == package) {
        Some((_, typed)) if typed.from.is_empty() => format!("{}/{package}", self.layout.types),
        Some((_, typed)) => format!("{}/{package}  {} {}", self.layout.types, typed.from, typed.version),
        None => "missing; run `fsr types`".to_owned(),
      };
      for (_, _, ask) in unmet.iter().filter(|(p, _, _)| p == package) {
        row.push_str(&format!("; {} asks {}", ask.by, ask.range));
      }
      rows.push((package.clone(), row));
    }
    let vendor = self.layout.vendor.trim_end_matches('/');
    for (module, declaration) in &self.disk {
      let row = match declaration {
        Some(declaration) => format!("{declaration}  vendor"),
        None => format!("missing; no `{}` beside `{vendor}/{}`", declaration_beside(module.file.rsplit('/').next().unwrap_or(&module.file)), module.file),
      };
      rows.push((module.specifier.clone(), row));
    }
    rows
  }
}

/// [`Declarations::missing`] of one reading.
pub fn missing(app: &Path) -> Result<Vec<String>, BuildError> {
  Ok(Declarations::read(app)?.missing())
}

/// [`Declarations::unmet`] of one reading.
pub fn unmet(app: &Path) -> Result<Vec<(String, String, Asked)>, BuildError> {
  Ok(Declarations::read(app)?.unmet())
}

/// [`Declarations::status`] of one reading.
pub fn status(app: &Path) -> Result<Vec<(String, String)>, BuildError> {
  Ok(Declarations::read(app)?.status())
}

/// What `[build] target` and `[build] lib` in the configuration beside an application ask every generated tsconfig to carry.
pub(crate) struct CompileOptions {
  target: String,
  lib: Option<Vec<String>>,
}

impl CompileOptions {
  /// The configuration's keys, `es2022` and the target's own library where it sets none.
  pub(crate) fn of(app: &Path) -> Self {
    let build = crate::config_beside(app).and_then(|config| config.build);
    Self {
      target: build.as_ref().and_then(|build| build.target.clone()).unwrap_or_else(|| snapfire_fsr_host::config::DEFAULT_TARGET.to_owned()),
      lib: build.and_then(|build| build.lib),
    }
  }

  /// The `target` line and the `lib` line when there is one, each indented as a compiler option.
  pub(crate) fn lines(&self) -> String {
    let mut out = format!("    \"target\": {},\n", serde_json::to_string(&self.target).expect("a string serializes"));
    if let Some(lib) = &self.lib {
      out.push_str(&format!("    \"lib\": {},\n", serde_json::to_string(lib).expect("strings serialize")));
    }
    out
  }

  /// The `target` line and the `lib` the application's modules are checked against: the configuration's, else what FSR's server provides, which is every built-in of the newest ECMAScript with the browser's types.
  pub(crate) fn checked_lines(&self) -> String {
    let lib = self.lib.clone().unwrap_or_else(|| libraries("esnext"));
    format!("    \"target\": {},\n    \"lib\": {},\n", serde_json::to_string(&self.target).expect("a string serializes"), serde_json::to_string(&lib).expect("strings serialize"))
  }

  /// The `lib` the modules the browser loads are checked against: the configuration's, else the target's own library, which says what the application's browsers run.
  pub(crate) fn browser_lib(&self) -> Vec<String> {
    self.lib.clone().unwrap_or_else(|| libraries(&self.target.to_ascii_lowercase()))
  }
}

/// The libraries TypeScript loads for `target` when no `lib` is named: the ECMAScript of the target with the browser's types.
fn libraries(ecmascript: &str) -> Vec<String> {
  [ecmascript, "dom", "dom.iterable", "dom.asynciterable", "webworker.importscripts", "scripthost"].iter().map(|lib| (*lib).to_owned()).collect()
}

/// `tsconfig.json` for the editor and `tsc --noEmit`: every package under
/// `types/` path-mapped, ambient entries included, the generated context module
/// under its package name. `generated` says the build's directory is or is
/// about to be there, `shim` that `<types>/foreign.d.ts` is, `declared` that
/// the build writes a declaration of a `.vue` component's props under
/// `generated/vue/`, which an import of the component then resolves to ahead of
/// the shim, through `rootDirs` from a relative specifier and a second `paths`
/// target from an alias.
/// `shadowed` pairs each component [`shadowed_components`] finds with the
/// declaration an aliased import of it resolves to, by an exact `paths` entry
/// per alias that reaches it.
pub fn tsconfig(app: &Path, generated: bool, shim: bool, declared: bool, shadowed: &[(String, String)]) -> Result<String, BuildError> {
  let typed: &[&str] = if declared { &[snapfire_fsr_lower::vue::PROPS_DECLARATION_DIR] } else { &[] };
  tsconfig_with(app, generated, shim, typed, &[], shadowed)
}

/// [`tsconfig`] with `typed` naming each directory of generated files an import of a component resolves to ahead of the shim, such as `generated/vue` for the props declarations of `.vue` components. `excluded` names each directory under `generated/` the check leaves to a program of its own.
pub fn tsconfig_with(app: &Path, generated: bool, shim: bool, typed: &[&str], excluded: &[&str], shadowed: &[(String, String)]) -> Result<String, BuildError> {
  let layout = Layout::of(app)?;
  let types = layout.types.trim_end_matches('/');
  use snapfire_fsr_lower::meaning::{HOST_ROOT, NATIVE_ROOT};
  let mut paths: Vec<(String, String)> = vec![(NATIVE_ROOT.to_owned(), format!("./{types}/{CLIENT_PACKAGE}/native.d.ts")), (HOST_ROOT.to_owned(), "./generated/host".to_owned()), (format!("{HOST_ROOT}/*"), format!("./{types}/{CLIENT_PACKAGE}/host/*"))];
  paths.extend(snapfire_fsr_lower::GENERATED.iter().map(|(specifier, module)| ((*specifier).to_owned(), format!("./{module}"))));
  paths.extend([
    (CONFIG_MODULE.0.to_owned(), CONFIG_MODULE.1.to_owned()),
    (snapfire_fsr_core::testing::BODY_TEST_MODULE.to_owned(), "./generated/testing".to_owned()),
  ]);
  for (file, declaration) in shadowed {
    for (alias, dir) in snapfire_fsr_lower::ALIASES {
      if let Some(rest) = file.strip_prefix(dir) {
        paths.push((format!("{alias}{rest}"), format!("./{declaration}")));
      }
    }
  }
  match typed.is_empty() {
    false => paths.extend(snapfire_fsr_lower::ALIASES.iter().map(|(alias, dir)| (format!("{alias}*"), std::iter::once(format!("./{dir}*")).chain(typed.iter().map(|under| format!("./{under}/{dir}*"))).collect::<Vec<_>>().join("\", \"")))),
    true => paths.extend(alias_paths()),
  }
  let mut include: Vec<String> = source_dirs(app).iter().map(|dir| format!("{dir}/**/*")).collect();
  include.extend(snapfire_fsr_core::context::BodyKind::root_files().into_iter().filter(|file| app.join(file).is_file()));
  if app.join(crate::mdx::COMPONENTS).is_file() {
    include.push(crate::mdx::COMPONENTS.to_owned());
  }
  if generated {
    include.push("generated/**/*".to_owned());
  }
  include.extend(declaration_includes(app, &layout, shim)?);
  for (name, typed) in declared_packages(app, &layout)? {
    if !typed.ambient {
      paths.push((name.clone(), format!("./{types}/{name}/{}", typed.entry)));
    }
    paths.push((format!("{name}/*"), format!("./{types}/{name}/*")));
  }
  for (module, declaration) in disk_declarations(app, &layout)? {
    if let Some(declaration) = declaration {
      paths.push((module.specifier, format!("./{declaration}")));
    }
  }
  let terminal = crate::is_terminal_app(app);
  if terminal {
    paths.push((TERMINAL_TYPES.to_owned(), format!("./{types}/{TERMINAL_TYPES}/index.d.ts")));
    for module in snapfire_fsr_lower::meaning::TERMINAL_STD_MODULES {
      paths.push((format!("{TERMINAL_TYPES}/{module}"), format!("./{types}/{CLIENT_PACKAGE}/terminal/{module}.d.ts")));
    }
    paths.push((format!("{TERMINAL_TYPES}/*"), format!("./{types}/{TERMINAL_TYPES}/*")));
  }
  // Templates are JSX. An application with React reads them as React
  // components, since its browser mounts the ones with state that way; one
  // without React reads them through the dialect's own declarations.
  let react = has_react(app, &layout)?;
  let template = if react { "template.react" } else { "template" };
  paths.push((snapfire_fsr_lower::TEMPLATE_MODULE.to_owned(), format!("./{types}/{AUTHORING_PACKAGE}/{template}")));
  // FSR's components type as React's in an app with React and as the
  // dialect's otherwise; the bundle points each file at its own framework.
  let components = if react { format!("{CLIENT_PACKAGE}/react") } else { format!("{AUTHORING_PACKAGE}/template") };
  paths.push((snapfire_fsr_lower::COMPONENTS_MODULE.to_owned(), format!("./{types}/{components}")));
  let jsx_source = match react {
    true => String::new(),
    false => format!("    \"jsxImportSource\": \"{AUTHORING_PACKAGE}\",\n"),
  };
  let mut compile = CompileOptions::of(app).checked_lines();
  if !typed.is_empty() {
    if typed.contains(&snapfire_fsr_lower::vue::PROPS_DECLARATION_DIR) {
      compile.push_str("    \"allowArbitraryExtensions\": true,\n");
    }
    let roots: Vec<String> = std::iter::once("\".\"".to_owned()).chain(typed.iter().map(|dir| format!("\"./{dir}\""))).collect();
    compile.push_str(&format!("    \"rootDirs\": [{}],\n", roots.join(", ")));
  }
  let mut out = format!("{{\n  \"compilerOptions\": {{\n{compile}    \"module\": \"esnext\",\n    \"moduleResolution\": \"bundler\",\n    \"jsx\": \"react-jsx\",\n{jsx_source}    \"strict\": true,\n    \"allowJs\": true,\n    \"noEmit\": true,\n    \"skipLibCheck\": true,\n    \"paths\": {{\n");
  let last = paths.len() - 1;
  for (i, (from, to)) in paths.iter().enumerate() {
    out.push_str(&format!("      \"{from}\": [\"{to}\"]{}\n", if i == last { "" } else { "," }));
  }
  out.push_str("    }\n  },\n");
  // Svelte's own declarations type every `*.svelte` as well and the first one read wins.
  if shim {
    out.push_str(&format!("  \"files\": [\"{types}/{FOREIGN_SHIM}\"],\n"));
  }
  out.push_str("  \"include\": [");
  out.push_str(&include.iter().map(|i| format!("\"{i}\"")).collect::<Vec<_>>().join(", "));
  out.push(']');
  if !excluded.is_empty() {
    out.push_str(",\n  \"exclude\": [");
    out.push_str(&excluded.iter().map(|dir| format!("\"{dir}\"")).collect::<Vec<_>>().join(", "));
    out.push(']');
  }
  out.push_str("\n}\n");
  Ok(out)
}

/// `tsconfig.build.json` for snapfirec: the browser modules only, so the
/// server-side bodies and their `@snapfire/fsr` import stay out of the bundle.
/// `files` are the files the browser loads, by name or by import, so a
/// template nothing mounts is never compiled and never asks the import map for
/// a framework. `generated` are the ones the bundle overlay alone holds. `jsx` is the runtime the application's JSX compiles against.
pub fn tsconfig_build(app: &Path, files: &[String], generated: &[String], jsx: &str) -> String {
  let compile = CompileOptions::of(app).lines();
  let mut out = format!("{{\n  \"compilerOptions\": {{\n{compile}    \"outDir\": \"dist\",\n    \"rootDir\": \".\",\n    \"sourceMap\": true,\n    \"jsx\": \"react-jsx\",\n    \"jsxImportSource\": \"{jsx}\",\n    \"paths\": {{\n");
  let paths = browser_paths(".");
  let last = paths.len() - 1;
  for (i, (from, to)) in paths.iter().enumerate() {
    out.push_str(&format!("      \"{from}\": [\"{to}\"]{}\n", if i == last { "" } else { "," }));
  }
  let mut include = browser_modules(files, generated);
  // The stylesheets a page links compile beside the modules, so they are
  // minified with them and their `url()`s take the asset map's URLs.
  let styles = crate::assets::Sections::of(app).dirs.styles;
  if app.join(&styles).is_dir() {
    let at = include.len() - BROWSER_GENERATED.len();
    include.insert(at, format!("{styles}/**/*.css"));
  }
  let include: Vec<String> = include.into_iter().map(|i| format!("\"{i}\"")).collect();
  out.push_str(&format!("    }}\n  }},\n  \"include\": [{}]", include.join(", ")));
  // A module the build generated exists in the bundle overlay alone, which
  // only `files` can name.
  if !generated.is_empty() {
    let mut files: Vec<String> = generated.iter().map(|f| format!("\"{f}\"")).collect();
    files.sort();
    out.push_str(&format!(",\n  \"files\": [{}]", files.join(", ")));
  }
  out.push_str("\n}\n");
  out
}

/// The generated modules every browser bundle compiles.
pub(crate) const BROWSER_GENERATED: [&str; 3] = ["generated/islands.ts", "generated/client.ts", CONFIG_FILE];

/// The config module as the build writes it.
pub(crate) const CONFIG_FILE: &str = "generated/config.ts";

/// The modules the browser loads that are on disk, sorted so a build writes the same list whatever order its roots were reached in, then [`BROWSER_GENERATED`]. `generated` are the ones the bundle overlay alone holds.
fn browser_modules(files: &[String], generated: &[String]) -> Vec<String> {
  let mut modules: Vec<String> = files.iter().filter(|file| !generated.contains(file)).cloned().collect();
  modules.sort();
  modules.extend(BROWSER_GENERATED.iter().map(|file| (*file).to_owned()));
  modules
}

/// `tsconfig.browser.json`: `tsconfig.json` over the modules the browser loads alone, checked against [`CompileOptions::browser_lib`], so a built-in the server provides and the application's browsers lack is an error there and nowhere else.
pub fn tsconfig_browser(app: &Path, files: &[String], generated: &[String], shim: bool) -> Result<String, BuildError> {
  let lib = serde_json::to_string(&CompileOptions::of(app).browser_lib()).expect("strings serialize");
  let quoted = |list: Vec<String>| list.into_iter().map(|file| serde_json::to_string(&file).expect("a string serializes")).collect::<Vec<_>>().join(", ");
  // The application's own declarations: a module it declares or a theme it augments is one in the browser too.
  let mut declared: Vec<String> = source_dirs(app).into_iter().filter(|dir| *dir != TESTS_DIR).map(|dir| format!("{dir}/**/*.d.ts")).collect();
  declared.push("generated/**/*.d.ts".to_owned());
  let first = shim.then(|| format!("{}/{FOREIGN_SHIM}", Layout::of(app).map(|layout| layout.types.trim_end_matches('/').to_owned()).unwrap_or_default()));
  declared.extend(declaration_includes(app, &Layout::of(app)?, shim)?);
  Ok(format!("{{\n  \"extends\": \"./tsconfig.json\",\n  \"compilerOptions\": {{\n    \"lib\": {lib}\n  }},\n  \"include\": [{}],\n  \"files\": [{}]\n}}\n", quoted(declared), quoted(first.into_iter().chain(browser_modules(files, generated)).collect())))
}

/// The declaration files `tsconfig.json` includes beside the sources: `<types>/foreign.d.ts` when `shim` and the entry of each ambient package under `types/`.
fn declaration_includes(app: &Path, layout: &Layout, shim: bool) -> Result<Vec<String>, BuildError> {
  let types = layout.types.trim_end_matches('/');
  let mut include = Vec::new();
  if shim {
    include.push(format!("{types}/{FOREIGN_SHIM}"));
  }
  for (name, typed) in declared_packages(app, layout)? {
    if typed.ambient {
      include.push(format!("{types}/{name}/{}", typed.entry));
    }
  }
  Ok(include)
}

/// `@snapfire/fsr/config` and the generated module it names, in both tsconfigs.
const CONFIG_MODULE: (&str, &str) = (snapfire_fsr_lower::meaning::CONFIG_MODULE, "./generated/config");

/// The `paths` entries for `snapfire_fsr_lower::ALIASES`, the same in both tsconfigs.
fn alias_paths() -> Vec<(String, String)> {
  aliases_under(".")
}

fn aliases_under(base: &str) -> Vec<(String, String)> {
  snapfire_fsr_lower::ALIASES.iter().map(|(alias, dir)| (format!("{alias}*"), format!("{base}/{dir}*"))).collect()
}

/// The path mappings of a compile of the browser's modules, each under `base`, the way from the tsconfig to the application: the aliases, then the config module.
pub(crate) fn browser_paths(base: &str) -> Vec<(String, String)> {
  let mut paths = aliases_under(base);
  paths.push((CONFIG_MODULE.0.to_owned(), format!("{base}/{}", CONFIG_MODULE.1.trim_start_matches("./"))));
  paths
}

/// The `jsxImportSource` TSX compiles against in the browser bundle and in
/// specs: React's in an application that serves React, else FSR's element
/// builder, which a spec's JSX and a template the browser never loads need
/// and which mounts nothing.
pub(crate) fn jsx_source(app: &Path, layout: &Layout) -> Result<&'static str, BuildError> {
  Ok(if serves_react(app, layout)? { "react" } else { CLIENT_PACKAGE })
}

/// Whether the application is written with React, which its sources are then typed and linted as: it vendors `react`, its import map serves it or it is a terminal program, whose Ink FSR supplies.
pub(crate) fn has_react(app: &Path, layout: &Layout) -> Result<bool, BuildError> {
  let vendored = vendor::VendorManifest::read(app, layout).is_ok_and(|manifest| manifest.packages.contains_key("react"));
  Ok(vendored || crate::is_terminal_app(app) || serves_react(app, layout)?)
}

/// Whether the import map serves React, so the browser bundle may import it. [`has_react`] is whether the application is written with it.
pub(crate) fn serves_react(app: &Path, layout: &Layout) -> Result<bool, BuildError> {
  Ok(vendor::import_map_names(app, layout)?.iter().any(|p| p == "react"))
}

/// `generated/elements.d.ts`: each tag in `elements`, as `element_templates`
/// found them, typed with its template's props plus any attribute the template
/// does not take. With React it augments `React.JSX.IntrinsicElements`, which
/// then also takes any other hyphenated tag and the HTML `<install>` element
/// React's own types lack; without it, it fills the dialect's `ElementTemplates`.
pub fn element_declarations(app: &Path, layout: &Layout, elements: &[(String, String)]) -> Result<String, BuildError> {
  let react = serves_react(app, layout)?;
  let mut out = String::from("// Generated by fsr build from `elements/`. Do not edit.\n\n");
  if !react && elements.is_empty() {
    out.push_str("export {};\n");
    return Ok(out);
  }
  out.push_str(match react {
    true => "import type { DetailedHTMLProps, HTMLAttributes } from \"react\";\n",
    false => "import type { Attributes } from \"@snapfire/fsr/template\";\n",
  });
  for (i, (_, module)) in elements.iter().enumerate() {
    let file = module.split_once('#').map_or(module.as_str(), |(file, _)| file).trim_end_matches(".tsx");
    out.push_str(&format!("import type Template{i} from \"../{file}\";\n"));
  }
  let host = if react { "DetailedHTMLProps<HTMLAttributes<HTMLElement>, HTMLElement>" } else { "Attributes" };
  out.push_str(&format!("\ntype Host = {host};\n"));
  out.push_str("type Loose = { [attribute: string]: any };\n");
  out.push_str("type Props<F> = F extends (props: infer P) => any ? NonNullable<P> : {};\n");
  out.push_str("type Placed<F> = Omit<Host, keyof Props<F>> & Props<F> & Loose;\n");
  if react {
    let taken = (0..elements.len()).map(|i| format!("keyof Props<typeof Template{i}>")).collect::<Vec<_>>().join(" | ");
    out.push_str(&format!("type Taken = {};\n", if taken.is_empty() { "never" } else { &taken }));
  }
  out.push('\n');
  let entries = |indent: &str| elements.iter().enumerate().map(|(i, (tag, _))| format!("{indent}\"{tag}\": Placed<typeof Template{i}>;\n")).collect::<String>();
  match react {
    true => out.push_str(&format!("declare module \"react\" {{\n  namespace JSX {{\n    interface IntrinsicElements {{\n      [custom: `${{string}}-${{string}}`]: Omit<Host, Taken> & Loose;\n{}      install: Host & {{ manifest?: string }} & Loose;\n    }}\n  }}\n}}\n", entries("      "))),
    false => out.push_str(&format!("declare module \"@snapfire/fsr/template\" {{\n  interface ElementTemplates {{\n{}  }}\n}}\n", entries("    "))),
  }
  Ok(out)
}

/// npm's version ranges, read the way node-semver reads them with neither
/// `loose` nor `includePrerelease` (<https://github.com/npm/node-semver#ranges>).
pub mod range {
  use std::cmp::Ordering;
  use std::fmt;

  /// node-semver refuses a number above `Number.MAX_SAFE_INTEGER`.
  const MAX_SAFE: u64 = 9_007_199_254_740_991;

  #[derive(Debug, Clone, PartialEq, Eq, Hash)]
  pub enum Ident {
    Num(u64),
    Alpha(String),
  }

  impl Ord for Ident {
    fn cmp(&self, other: &Self) -> Ordering {
      match (self, other) {
        (Ident::Num(a), Ident::Num(b)) => a.cmp(b),
        (Ident::Num(_), Ident::Alpha(_)) => Ordering::Less,
        (Ident::Alpha(_), Ident::Num(_)) => Ordering::Greater,
        (Ident::Alpha(a), Ident::Alpha(b)) => a.cmp(b),
      }
    }
  }

  impl PartialOrd for Ident {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
      Some(self.cmp(other))
    }
  }

  /// A version without its build metadata, which takes no part in precedence.
  #[derive(Debug, Clone, PartialEq, Eq, Hash)]
  #[non_exhaustive]
  pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Vec<Ident>,
  }

  impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
      (self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch)).then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => self.pre.cmp(&other.pre),
      })
    }
  }

  impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
      Some(self.cmp(other))
    }
  }

  impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
      write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
      for (i, ident) in self.pre.iter().enumerate() {
        f.write_str(if i == 0 { "-" } else { "." })?;
        match ident {
          Ident::Num(n) => write!(f, "{n}")?,
          Ident::Alpha(s) => f.write_str(s)?,
        }
      }
      Ok(())
    }
  }

  impl Version {
    pub fn new(major: u64, minor: u64, patch: u64) -> Self {
      Self { major, minor, patch, pre: Vec::new() }
    }

    /// `major.minor.patch`, an optional `-prerelease` and `+build`, after an optional `v`.
    pub fn parse(text: &str) -> Option<Self> {
      let text = text.trim();
      let text = text.strip_prefix('v').unwrap_or(text);
      let (main, build) = match text.split_once('+') {
        Some((main, build)) => (main, Some(build)),
        None => (text, None),
      };
      if build.is_some_and(|build| !build_metadata(build)) {
        return None;
      }
      let (core, pre) = match main.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (main, None),
      };
      let mut parts = core.split('.');
      let (major, minor, patch) = (number(parts.next()?)?, number(parts.next()?)?, number(parts.next()?)?);
      if parts.next().is_some() {
        return None;
      }
      let pre = match pre {
        Some(pre) => prerelease(pre)?,
        None => Vec::new(),
      };
      Some(Self { major, minor, patch, pre })
    }

    fn lowest(major: u64, minor: u64, patch: u64) -> Self {
      Self { major, minor, patch, pre: vec![Ident::Num(0)] }
    }
  }

  /// A numeric identifier: `0` or digits with no leading zero, at most `MAX_SAFE`.
  fn number(text: &str) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) || (text.len() > 1 && text.starts_with('0')) {
      return None;
    }
    text.parse::<u64>().ok().filter(|n| *n <= MAX_SAFE)
  }

  fn build_metadata(text: &str) -> bool {
    text.split('.').all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
  }

  fn prerelease(text: &str) -> Option<Vec<Ident>> {
    text
      .split('.')
      .map(|part| {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
          return None;
        }
        match part.bytes().all(|b| b.is_ascii_digit()) {
          true => number(part).map(Ident::Num),
          false => Some(Ident::Alpha(part.to_owned())),
        }
      })
      .collect()
  }

  #[derive(Debug, Clone, Copy, PartialEq, Eq)]
  enum Op {
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
  }

  #[derive(Debug, Clone, PartialEq, Eq)]
  enum Comparator {
    Any,
    None,
    Cmp(Op, Version),
  }

  impl Comparator {
    fn test(&self, v: &Version) -> bool {
      match self {
        Comparator::Any => true,
        Comparator::None => false,
        Comparator::Cmp(op, c) => match op {
          Op::Lt => v < c,
          Op::Le => v <= c,
          Op::Gt => v > c,
          Op::Ge => v >= c,
          Op::Eq => v == c,
        },
      }
    }
  }

  /// A version with any of its three numbers written `x`, `X` or `*`, or left off.
  #[derive(Debug, Clone, PartialEq, Eq)]
  struct Partial {
    major: Option<u64>,
    minor: Option<u64>,
    patch: Option<u64>,
    pre: Vec<Ident>,
  }

  impl Partial {
    fn parse(text: &str) -> Option<Self> {
      let text = text.strip_prefix('v').unwrap_or(text);
      let text = text.strip_prefix('=').unwrap_or(text);
      let main = match text.split_once('+') {
        Some((main, build)) => build_metadata(build).then_some(main)?,
        None => text,
      };
      let (core, pre) = match main.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (main, None),
      };
      let xr = |part: &str| -> Option<Option<u64>> {
        match part {
          "x" | "X" | "*" => Some(None),
          _ => number(part).map(Some),
        }
      };
      let parts: Vec<&str> = core.split('.').collect();
      if parts.is_empty() || parts.len() > 3 {
        return None;
      }
      let major = xr(parts[0])?;
      let minor = match parts.get(1) {
        Some(p) => xr(p)?,
        None => None,
      };
      let patch = match parts.get(2) {
        Some(p) => xr(p)?,
        None => None,
      };
      let pre = match pre {
        Some(pre) if parts.len() == 3 => prerelease(pre)?,
        Some(_) => return None,
        None => Vec::new(),
      };
      let (minor, patch) = match (major, minor) {
        (None, _) => (None, None),
        (_, None) => (None, None),
        _ => (minor, patch),
      };
      Some(Self { major, minor, patch, pre })
    }

    fn full(&self) -> Option<Version> {
      Some(Version { major: self.major?, minor: self.minor?, patch: self.patch?, pre: self.pre.clone() })
    }
  }

  /// Any number of comparator sets, one of which a version must satisfy whole.
  #[derive(Debug, Clone, PartialEq, Eq)]
  #[non_exhaustive]
  pub struct Range {
    sets: Vec<Vec<Comparator>>,
  }

  impl Range {
    /// `None` for what is not a range: a dist-tag, a URL, a path, a git or
    /// `npm:` alias, `workspace:`, or a malformed comparator.
    pub fn parse(text: &str) -> Option<Self> {
      let sets = text.split("||").map(|part| set(part.trim())).collect::<Option<Vec<_>>>()?;
      Some(Self { sets })
    }

    /// Whether `v` satisfies one comparator set whole. A prerelease does only
    /// when a comparator in that set names the same `major.minor.patch` with a
    /// prerelease of its own.
    pub fn satisfies(&self, v: &Version) -> bool {
      self.sets.iter().any(|set| {
        set.iter().all(|c| c.test(v))
          && (v.pre.is_empty() || set.iter().any(|c| matches!(c, Comparator::Cmp(_, c) if !c.pre.is_empty() && (c.major, c.minor, c.patch) == (v.major, v.minor, v.patch))))
      })
    }
  }

  fn set(text: &str) -> Option<Vec<Comparator>> {
    let mut tokens: Vec<String> = Vec::new();
    let mut pending: Option<String> = None;
    for word in text.split_whitespace() {
      let joined = match pending.take() {
        Some(op) => format!("{op}{word}"),
        None => word.to_owned(),
      };
      if matches!(joined.as_str(), "<" | "<=" | ">" | ">=" | "=" | "^" | "~" | "~>") {
        pending = Some(joined);
      } else {
        tokens.push(joined);
      }
    }
    if pending.is_some() {
      return None;
    }
    if tokens.is_empty() {
      return Some(vec![Comparator::Any]);
    }
    if tokens.len() == 3 && tokens[1] == "-" {
      return hyphen(&Partial::parse(&tokens[0])?, &Partial::parse(&tokens[2])?);
    }
    let mut out = Vec::new();
    for token in &tokens {
      out.extend(comparator(token)?);
    }
    Some(out)
  }

  fn comparator(token: &str) -> Option<Vec<Comparator>> {
    if let Some(rest) = token.strip_prefix("~>").or_else(|| token.strip_prefix('~')) {
      return Some(tilde(&Partial::parse(rest)?));
    }
    if let Some(rest) = token.strip_prefix('^') {
      return Some(caret(&Partial::parse(rest)?));
    }
    let (op, rest) = [("<=", Some(Op::Le)), (">=", Some(Op::Ge)), ("<", Some(Op::Lt)), (">", Some(Op::Gt)), ("=", None)]
      .into_iter()
      .find_map(|(prefix, op)| token.strip_prefix(prefix).map(|rest| (op, rest)))
      .unwrap_or((None, token));
    Some(xrange(op, &Partial::parse(rest)?))
  }

  fn between(from: Version, to: Version) -> Vec<Comparator> {
    vec![Comparator::Cmp(Op::Ge, from), Comparator::Cmp(Op::Lt, to)]
  }

  fn tilde(p: &Partial) -> Vec<Comparator> {
    match (p.major, p.minor, p.patch) {
      (None, _, _) => vec![Comparator::Any],
      (Some(m), None, _) => between(Version::new(m, 0, 0), Version::lowest(m + 1, 0, 0)),
      (Some(m), Some(n), None) => between(Version::new(m, n, 0), Version::lowest(m, n + 1, 0)),
      (Some(m), Some(n), Some(_)) => between(p.full().expect("all three are numbers"), Version::lowest(m, n + 1, 0)),
    }
  }

  fn caret(p: &Partial) -> Vec<Comparator> {
    match (p.major, p.minor, p.patch) {
      (None, _, _) => vec![Comparator::Any],
      (Some(m), None, _) => between(Version::new(m, 0, 0), Version::lowest(m + 1, 0, 0)),
      (Some(0), Some(n), None) => between(Version::new(0, n, 0), Version::lowest(0, n + 1, 0)),
      (Some(m), Some(n), None) => between(Version::new(m, n, 0), Version::lowest(m + 1, 0, 0)),
      (Some(0), Some(0), Some(q)) => between(p.full().expect("all three are numbers"), Version::lowest(0, 0, q + 1)),
      (Some(0), Some(n), Some(_)) => between(p.full().expect("all three are numbers"), Version::lowest(0, n + 1, 0)),
      (Some(m), Some(_), Some(_)) => between(p.full().expect("all three are numbers"), Version::lowest(m + 1, 0, 0)),
    }
  }

  /// A bare partial, or one after `<`, `<=`, `>`, `>=` or `=` (`op` `None`).
  fn xrange(op: Option<Op>, p: &Partial) -> Vec<Comparator> {
    let Some(m) = p.major else {
      return vec![match op {
        Some(Op::Lt | Op::Gt) => Comparator::None,
        _ => Comparator::Any,
      }];
    };
    match (op, p.minor, p.patch) {
      (_, Some(_), Some(_)) => vec![Comparator::Cmp(op.unwrap_or(Op::Eq), p.full().expect("all three are numbers"))],
      (None, None, _) => between(Version::new(m, 0, 0), Version::lowest(m + 1, 0, 0)),
      (None, Some(n), None) => between(Version::new(m, n, 0), Version::lowest(m, n + 1, 0)),
      (Some(op), minor, _) => {
        let n = minor.unwrap_or(0);
        let next = || match minor {
          None => (m + 1, 0),
          Some(n) => (m, n + 1),
        };
        vec![match op {
          Op::Gt => {
            let (m, n) = next();
            Comparator::Cmp(Op::Ge, Version::new(m, n, 0))
          }
          Op::Ge => Comparator::Cmp(Op::Ge, Version::new(m, n, 0)),
          Op::Lt => Comparator::Cmp(Op::Lt, Version::lowest(m, n, 0)),
          Op::Le => {
            let (m, n) = next();
            Comparator::Cmp(Op::Lt, Version::lowest(m, n, 0))
          }
          Op::Eq => unreachable!("`=` reaches here as `None`"),
        }]
      }
    }
  }

  fn hyphen(from: &Partial, to: &Partial) -> Option<Vec<Comparator>> {
    let mut out = Vec::new();
    if let Some(m) = from.major {
      out.push(Comparator::Cmp(Op::Ge, from.full().unwrap_or(Version::new(m, from.minor.unwrap_or(0), 0))));
    }
    if let Some(m) = to.major {
      out.push(match (to.minor, to.patch) {
        (None, _) => Comparator::Cmp(Op::Lt, Version::lowest(m + 1, 0, 0)),
        (Some(n), None) => Comparator::Cmp(Op::Lt, Version::lowest(m, n + 1, 0)),
        _ => Comparator::Cmp(Op::Le, to.full().expect("all three are numbers")),
      });
    }
    if out.is_empty() {
      out.push(Comparator::Any);
    }
    Some(out)
  }
}

#[cfg(test)]
mod tests {
  /// REQUESTS 11.135.
  #[test]
  fn the_config_module_is_one_file_to_the_build_the_typecheck_and_the_host() {
    let stem = snapfire_fsr_host::config::CONFIG_MODULE_FILE;
    assert_eq!(super::CONFIG_FILE, format!("{stem}.ts"));
    assert_eq!(super::CONFIG_MODULE.1, format!("./{stem}"));
  }

  #[test]
  fn a_package_with_its_own_declarations_brings_the_dependencies_they_import() {
    let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-types-imports-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("dist")).unwrap();
    std::fs::write(dir.join("dist/vue.d.ts"), "import { CompilerOptions } from '@vue/compiler-dom';\nexport * from '@vue/runtime-dom';\nexport type X = import(\"@vue/shared/dist\").Y;\nimport './local';\n").unwrap();
    let dependencies = ["@vue/compiler-dom", "@vue/runtime-dom", "@vue/shared", "@vue/compiler-sfc", "@vue/server-renderer"].map(String::from);
    assert_eq!(super::imported_dependencies(&dir, dependencies.iter()), ["@vue/compiler-dom", "@vue/runtime-dom", "@vue/shared"]);
    std::fs::remove_dir_all(&dir).unwrap();
  }

  use super::*;

  #[test]
  fn a_component_is_shadowed_by_a_module_of_its_name_with_a_script_extension_whatever_its_case() {
    let app = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-types-shadowed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&app);
    std::fs::create_dir_all(app.join("src/ui")).unwrap();
    for file in ["src/ui/Recent.svelte", "src/ui/recent.svelte.ts", "src/ui/Card.vue", "src/ui/Card.vue.js", "src/ui/Tally.svelte", "src/ui/tally.ts", "src/ui/Plain.svelte"] {
      std::fs::write(app.join(file), "").unwrap();
    }
    assert_eq!(
      shadowed_components(&app),
      vec![("src/ui/Card.vue".to_owned(), "src/ui/Card.vue.js".to_owned()), ("src/ui/Recent.svelte".to_owned(), "src/ui/recent.svelte.ts".to_owned())]
    );
    std::fs::remove_dir_all(&app).unwrap();
  }

  #[test]
  fn the_build_tsconfig_is_the_same_whatever_order_its_files_arrive_in() {
    let app = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-types-build-order-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&app);
    std::fs::create_dir_all(app.join("styles")).unwrap();
    let files = ["src/ui/money.ts", "src/ui/Header.tsx", "routes/b.island0.tsx", "routes/a.island0.tsx", "src/store.ts"].map(String::from);
    let generated = ["routes/b.island0.tsx", "routes/a.island0.tsx"].map(String::from);
    let mut reversed = files.clone();
    reversed.reverse();
    let mut generated_reversed = generated.clone();
    generated_reversed.reverse();
    let one = tsconfig_build(&app, &files, &generated, "react");
    assert_eq!(one, tsconfig_build(&app, &reversed, &generated_reversed, "react"));
    assert!(one.contains("\"include\": [\"src/store.ts\", \"src/ui/Header.tsx\", \"src/ui/money.ts\", \"styles/**/*.css\", \"generated/islands.ts\", \"generated/client.ts\", \"generated/config.ts\"]"), "{one}");
    assert!(one.contains("\"files\": [\"routes/a.island0.tsx\", \"routes/b.island0.tsx\"]"), "{one}");
    std::fs::remove_dir_all(&app).unwrap();
  }

  #[test]
  fn a_vendored_package_that_carries_declarations_is_declared_from_the_vendor_tree_offline() {
    let app = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-types-vendored-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&app);
    std::fs::create_dir_all(app.join("vendor/@acme/ui")).unwrap();
    std::fs::write(app.join("vendor/@acme/ui/index.min.js"), "export function Badge(){}\n").unwrap();
    std::fs::write(app.join("vendor/@acme/ui/index.d.ts"), "import type { Tone } from \"./tone\";\nexport declare function Badge(props: { tone?: Tone }): unknown;\n").unwrap();
    std::fs::write(app.join("vendor/@acme/ui/tone.d.ts"), "export type Tone = \"violet\";\n").unwrap();
    std::fs::write(app.join("vendor/.fsr-vendor.json"), r#"{"packages":{"@acme/ui":{"version":"0.1.0","externals":[],"entries":{"@acme/ui":"@acme/ui/index.min.js"}}}}"#).unwrap();
    std::fs::write(app.join("importmap.json"), r#"{"imports":{"@acme/ui":"/static/js/vendor/@acme/ui/index.min.js"}}"#).unwrap();
    let layout = Layout::default();
    let mut manifest = TypesManifest::default();
    let mut report = TypesReport::default();
    fill(&app, &layout, &mut manifest, vec!["@acme/ui".to_owned()], false, &Sources::at("http://127.0.0.1:1"), &mut report).unwrap();
    assert_eq!(manifest.packages["@acme/ui"], TypedPackage { version: "0.1.0".to_owned(), from: "vendor".to_owned(), entry: "index.d.ts".to_owned(), ambient: false });
    assert!(app.join("types/@acme/ui/index.d.ts").is_file() && app.join("types/@acme/ui/tone.d.ts").is_file(), "every declaration beside the entry");
    assert!(report.missing.is_empty(), "{:?}", report.missing);
    std::fs::remove_dir_all(&app).unwrap();
  }

  /// Cases from node-semver's README and its range tests, `loose` ones left out.
  #[test]
  fn a_range_is_satisfied_as_node_semver_satisfies_it() {
    use range::{Range, Version};
    let yes = [
      ("1.0.0 - 2.0.0", "1.2.3"), ("^1.2.3+build", "1.2.3"), ("^1.2.3+build", "1.3.0"), ("1.2.3-pre+asdf - 2.4.3-pre+asdf", "1.2.3"), ("*", "1.2.3"), ("", "1.0.0"),
      (">=1.0.0", "1.0.0"), (">1.0.0", "1.0.1"), ("<=2.0.0", "2.0.0"), ("<2.0.0", "1.9999.9999"), (">= 1.0.0", "1.0.0"), ("<    2.0.0", "1.9999.9999"),
      ("0.1.20 || 1.2.4", "1.2.4"), (">=0.2.3 || <0.0.1", "0.2.4"), ("||", "1.3.4"), ("2.x.x", "2.1.3"), ("1.2.x", "1.2.3"), ("1.2.x || 2.x", "2.1.3"), ("x", "1.2.3"),
      ("2.*.*", "2.1.3"), ("2", "2.1.2"), ("2.3", "2.3.1"), ("~0.0.1", "0.0.2"), ("~x", "0.0.9"), ("~2", "2.0.9"), ("~2.4", "2.4.5"), ("~>3.2.1", "3.2.2"),
      ("~> 1", "1.2.3"), ("~1.0", "1.0.2"), ("~ 1.0.3", "1.0.12"), (">=1", "1.0.0"), ("< 1.2", "1.1.1"), ("~v0.5.4-pre", "0.5.5"), ("~v0.5.4-pre", "0.5.4"),
      ("=0.7.x", "0.7.2"), ("<=0.7.x", "0.7.2"), (">=0.7.x", "0.7.2"), ("<=0.7.x", "0.6.2"), ("~1.2.1 >=1.2.3", "1.2.3"), ("~1.2.1 =1.2.3", "1.2.3"),
      ("~1.2.1 1.2.3", "1.2.3"), (">=1.2.1 1.2.3", "1.2.3"), (">=1.2", "1.2.8"), ("^1.2.3", "1.8.1"), ("^0.1.2", "0.1.2"), ("^0.1", "0.1.2"), ("^0.0.1", "0.0.1"),
      ("^1.2", "1.4.2"), ("^1.2 ^1", "1.4.2"), ("^1.2.3-alpha", "1.2.3-pre"), ("^0.0.1-alpha", "0.0.1-beta"), ("^0.0.1-alpha", "0.0.1"), ("^x", "1.2.3"),
      ("x - 1.0.0", "0.9.7"), ("x - 1.x", "0.9.7"), ("1.0.0 - x", "1.9.7"), ("1.x - x", "1.9.7"), ("<=7.x", "7.9.9"), ("3.5.42", "3.5.42"), ("^7.29.8", "7.29.9"),
    ];
    let no = [
      ("1.0.0 - 2.0.0", "2.2.3"), ("1.2.3+asdf - 2.4.3+asdf", "1.2.3-pre.2"), ("^1.2.3+build", "2.0.0"), ("^1.2.3+build", "1.2.0"), ("^1.2.3", "1.2.3-pre"),
      ("^1.2", "1.2.0-pre"), (">1.2", "1.3.0-beta"), ("<=1.2.3", "1.2.3-beta"), ("=0.7.x", "0.7.0-asdf"), (">=0.7.x", "0.7.0-asdf"), ("1.0.0", "1.0.1"),
      (">=1.0.0", "0.1.0"), (">1.0.0", "0.0.1"), ("<=2.0.0", "2.2.9"), ("<2.0.0", "2.9999.9999"), (">=0.1.97", "0.1.93"), ("0.1.20 || 1.2.4", "1.2.3"),
      (">=0.2.3 || <0.0.1", "0.0.3"), ("2.x.x", "3.1.3"), ("1.2.x || 2.x", "1.1.3"), ("2.*.*", "1.1.3"), ("2", "1.1.2"), ("2.3", "2.4.1"), ("~0.0.1", "0.1.0-alpha"),
      ("~0.0.1", "0.1.0"), ("~2.4", "2.5.0"), ("~2.4", "2.3.9"), ("~>3.2.1", "3.3.2"), ("~>3.2.1", "3.2.0"), ("~1", "0.2.3"), ("~>1", "2.2.3"), ("~1.0", "1.1.0"),
      ("<1", "1.0.0"), (">=1.2", "1.1.1"), ("=0.7.x", "0.8.2"), ("<0.7.x", "0.7.2"), ("<1.2.3", "1.2.3-beta"), ("=1.2.3", "1.2.3-beta"), (">1.2", "1.2.8"),
      ("^0.0.1", "0.0.2"), ("^1.2.3", "2.0.0-alpha"), ("^1.2.3", "1.2.2"), ("^1.2", "1.1.9"), ("*", "1.2.3-foo"), ("^1.0.0", "2.0.0-rc1"), ("^1.2.3-rc2", "2.0.0"),
      ("1 - 2", "3.0.0-pre"), ("1 - 2", "2.0.0-pre"), ("1 - 2", "1.0.0-pre"), ("1.1.x", "1.1.0-a"), ("1.x", "1.2.0-a"), (">=1.0.0 <1.1.0", "1.1.0"),
      (">=1.0.0 <1.1.0-pre", "1.1.0-pre"), ("< 1", "1.0.0-beta"), ("<=0.7.x", "0.8.0"), (">7.x", "7.9.9"), ("3.5.42", "3.5.43"), ("^7.29.8", "8.0.7"),
    ];
    for (range, version) in yes {
      assert!(Range::parse(range).unwrap().satisfies(&Version::parse(version).unwrap()), "{version} satisfies {range:?}");
    }
    for (range, version) in no {
      assert!(!Range::parse(range).unwrap().satisfies(&Version::parse(version).unwrap()), "{version} does not satisfy {range:?}");
    }
  }

  #[test]
  fn what_is_not_a_range_parses_to_none() {
    for text in ["latest", "next", "workspace:*", "npm:foo@^1", "file:../x", "git+https://x.org/a.git", "github:a/b", "https://x.org/a.tgz", ">=", "1.2.3.4", "01.2.3", "^", "~>", "1.2.3 -", "blerg", "1.2.3-", "1.2-pre"] {
      assert_eq!(range::Range::parse(text), None, "{text:?}");
    }
  }

  /// The order semver 2.0.0 section 11 lists.
  #[test]
  fn versions_order_by_semver_precedence() {
    let order = ["1.0.0-alpha", "1.0.0-alpha.1", "1.0.0-alpha.beta", "1.0.0-beta", "1.0.0-beta.2", "1.0.0-beta.11", "1.0.0-rc.1", "1.0.0", "1.0.1", "1.1.0", "2.0.0"];
    let parsed: Vec<range::Version> = order.iter().map(|v| range::Version::parse(v).unwrap()).collect();
    for pair in parsed.windows(2) {
      assert!(pair[0] < pair[1], "{} < {}", pair[0], pair[1]);
    }
    assert_eq!(range::Version::parse("1.0.0+build.7"), range::Version::parse("1.0.0"), "build metadata takes no part");
  }

  #[test]
  fn declarations_a_package_carries_itself_follow_its_vendored_version_exactly() {
    let app = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-types-pinned-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&app);
    std::fs::create_dir_all(app.join("vendor")).unwrap();
    std::fs::write(app.join("vendor/.fsr-vendor.json"), r#"{"packages":{"vue":{"version":"3.5.44","externals":[],"entries":{"vue":"vue/vue.min.js"}}}}"#).unwrap();
    std::fs::write(app.join("importmap.json"), r#"{"imports":{"vue":"/static/js/vendor/vue/vue.min.js"}}"#).unwrap();
    let pins = pins(&app, &Layout::default()).unwrap();
    let held = |from: &str, version: &str| (from.to_owned(), range::Version::parse(version).unwrap());
    assert!(!accepted(&pins["vue"], Some(&held("vue", "3.5.42"))), "an earlier patch's own declarations are fetched again");
    assert!(accepted(&pins["vue"], Some(&held("vue", "3.5.44"))));
    assert!(accepted(&pins["vue"], Some(&held("@types/vue", "3.0.1"))), "a DefinitelyTyped package versions apart from what it types");
    assert!(!accepted(&pins["vue"], Some(&held("@types/vue", "2.0.0"))), "but keeps the major");
    std::fs::remove_dir_all(&app).unwrap();
  }

  #[test]
  fn a_site_with_nothing_vendored_takes_declarations_at_its_shells_major() {
    assert_eq!(wanted_major(None, Some("18.3.1")), Some(18));
    assert_eq!(wanted_major(Some("19.0.0"), Some("18.3.1")), Some(19));
    assert_eq!(wanted_major(None, None), None);
  }

  #[test]
  fn definitely_typed_names_mangle_scopes() {
    assert_eq!(definitely_typed("react"), "@types/react");
    assert_eq!(definitely_typed("@scope/name"), "@types/scope__name");
    assert_eq!(from_definitely_typed("@types/scope__name"), "@scope/name");
    assert_eq!(from_definitely_typed("@types/prop-types"), "prop-types");
    assert_eq!(from_definitely_typed("csstype"), "csstype");
  }

  #[test]
  fn ambient_entries_are_told_from_modules() {
    assert!(is_ambient("declare module 'sweetalert2' { const Swal: any; export default Swal }"));
    assert!(!is_ambient("export = React;\nexport as namespace React;"));
    assert!(!is_ambient("import { App } from '@vue/runtime-core';\nexport * from '@vue/runtime-core';\ndeclare module '@vue/runtime-core' {\n  interface GlobalComponents {}\n}\n"), "an augmentation in a module leaves the package path-mapped");
    assert_eq!(wanted_major(Some("19.0.0-rc.1"), None), None, "a prerelease holds no major");
  }

  /// A package tarball holding `package.json` and `index.d.ts`.
  fn tarball(name: &str, version: &str, dependencies: &str, declaration: &str) -> Vec<u8> {
    let mut builder = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
    for (path, text) in [("package/package.json", format!("{{\"name\":\"{name}\",\"version\":\"{version}\",\"types\":\"index.d.ts\",\"dependencies\":{dependencies}}}")), ("package/index.d.ts", declaration.to_owned())] {
      let mut header = tar::Header::new_gnu();
      header.set_size(text.len() as u64);
      header.set_mode(0o644);
      header.set_cksum();
      builder.append_data(&mut header, path, text.as_bytes()).unwrap();
    }
    builder.into_inner().unwrap().finish().unwrap()
  }

  /// A registry on loopback answering from `routes`, one request per connection.
  fn registry(routes: impl Fn(&str, &str) -> Option<Vec<u8>> + Send + 'static) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let at = base.clone();
    std::thread::spawn(move || {
      for stream in listener.incoming().flatten() {
        let mut stream = stream;
        let mut request = Vec::new();
        let mut buf = [0u8; 4096];
        while !request.windows(4).any(|w| w == b"\r\n\r\n") {
          match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => request.extend_from_slice(&buf[..n]),
          }
        }
        let text = String::from_utf8_lossy(&request);
        let path = text.split_whitespace().nth(1).unwrap_or("/").to_owned();
        let (status, body) = match routes(&at, &path) {
          Some(body) => ("200 OK", body),
          None => ("404 Not Found", Vec::new()),
        };
        let _ = write!(stream, "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
        let _ = stream.write_all(&body);
      }
    });
    base
  }

  /// DEFECTS 1.148, the case `wanted` does not cover: a package fetched again for a later range.
  #[test]
  fn a_package_fetched_again_for_a_later_range_is_reported_once_at_the_version_it_ended_on() {
    let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-types-refetch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    crate::new::create(&root, crate::new::NewOptions::default().fetch(false)).unwrap();
    let app = root.join("app");
    let registry = registry(|base, path| {
      let packument = |latest: &str, versions: &[&str]| format!("{{\"dist-tags\":{{\"latest\":\"{latest}\"}},\"versions\":{{{}}}}}", versions.iter().map(|v| format!("\"{v}\":{{}}")).collect::<Vec<_>>().join(",")).into_bytes();
      let doc = |name: &str, version: &str| format!("{{\"version\":\"{version}\",\"types\":\"index.d.ts\",\"dist\":{{\"tarball\":\"{base}/tarballs/{name}-{version}.tgz\"}}}}").into_bytes();
      match path {
        "/beta" => Some(packument("2.0.0", &["1.0.0", "2.0.0"])),
        "/gamma" => Some(packument("1.0.0", &["1.0.0"])),
        "/beta/1.0.0" => Some(doc("beta", "1.0.0")),
        "/beta/2.0.0" => Some(doc("beta", "2.0.0")),
        "/gamma/1.0.0" => Some(doc("gamma", "1.0.0")),
        "/tarballs/beta-1.0.0.tgz" => Some(tarball("beta", "1.0.0", "{}", "export type B = 1;\n")),
        "/tarballs/beta-2.0.0.tgz" => Some(tarball("beta", "2.0.0", "{}", "export type B = 2;\n")),
        "/tarballs/gamma-1.0.0.tgz" => Some(tarball("gamma", "1.0.0", "{\"beta\":\"^1\"}", "import type { B } from \"beta\";\nexport type G = B;\n")),
        _ => None,
      }
    });
    let layout = Layout::of(&app).unwrap();
    let mut manifest = TypesManifest::read(&app, &layout).unwrap();
    let mut report = TypesReport::default();
    fill(&app, &layout, &mut manifest, vec!["beta".to_owned(), "gamma".to_owned()], false, &Sources::at(&registry), &mut report).unwrap();
    let beta: Vec<&(String, String, String)> = report.fetched.iter().filter(|(package, _, _)| package == "beta").collect();
    assert_eq!(beta, [&("beta".to_owned(), "1.0.0".to_owned(), "beta".to_owned())], "{:?}", report.fetched);
    assert_eq!(manifest.packages["beta"].version, "1.0.0", "gamma's ^1 moved beta off 2.0.0");
    std::fs::remove_dir_all(&root).unwrap();
  }

  #[test]
  fn the_browser_check_reads_the_applications_own_declarations() {
    let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-types-browser-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    crate::new::create(&root, crate::new::NewOptions::default().fetch(false)).unwrap();
    let app = root.join("app");
    std::fs::create_dir_all(app.join("src")).unwrap();
    let config = tsconfig_browser(&app, &[], &[], false).unwrap();
    assert!(config.contains("\"src/**/*.d.ts\"") && config.contains("\"routes/**/*.d.ts\""), "{config}");
    std::fs::remove_dir_all(&root).unwrap();
  }

  #[test]
  fn declarations_are_of_the_version_that_is_vendored() {
    let registry = registry(|base, path| {
      let doc = |version: &str| format!("{{\"version\":\"{version}\",\"types\":\"index.d.ts\",\"dist\":{{\"tarball\":\"{base}/tarballs/beta-{version}.tgz\"}}}}").into_bytes();
      match path {
        "/beta" => Some(b"{\"dist-tags\":{\"latest\":\"4.0.0\"},\"versions\":{\"1.0.0-beta.9\":{},\"3.1.0\":{},\"3.2.0\":{},\"4.0.0\":{}}}".to_vec()),
        "/beta/1.0.0-beta.9" => Some(doc("1.0.0-beta.9")),
        "/beta/3.1.0" => Some(doc("3.1.0")),
        "/beta/3.2.0" => Some(doc("3.2.0")),
        "/beta/4.0.0" => Some(doc("4.0.0")),
        path if path.starts_with("/tarballs/") => Some(tarball("beta", "1.0.0", "{}", "export type B = 1;\n")),
        _ => None,
      }
    });
    for (vendored, typed) in [("1.0.0-beta.9", "1.0.0-beta.9"), ("3.1.0", "3.1.0"), ("^3.1.0", "3.2.0")] {
      let app = beta_app(&format!("vendored-{}", typed.replace('.', "-")), "");
      let layout = Layout::of(&app).unwrap();
      let mut manifest = vendor::VendorManifest::read(&app, &layout).unwrap();
      let mut package = vendor::VendoredPackage::default();
      package.version = vendored.to_owned();
      package.entries.insert("beta".to_owned(), "beta/beta.mjs".to_owned());
      manifest.packages.insert("beta".to_owned(), package);
      manifest.write(&app, &layout).unwrap();
      fetch_missing_from(&app, &registry).unwrap();
      assert_eq!(TypesManifest::read(&app, &layout).unwrap().packages["beta"].version, typed, "vendored {vendored}");
      std::fs::remove_dir_all(app.parent().unwrap()).unwrap();
    }
  }

  /// An app whose import map names `excsn/sun-ui` and two of its modules in the vendor tree, with the vendor manifest recording none of them. `alert` has a declaration beside its file when `declared`.
  fn disk_module_app(tag: &str, declared: bool) -> PathBuf {
    let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-types-disk-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    crate::new::create(&root, crate::new::NewOptions::default().fetch(false)).unwrap();
    let app = root.join("app");
    let layout = Layout::of(&app).unwrap();
    let base = layout.base.trim_end_matches('/');
    let map = format!("{{ \"imports\": {{ \"excsn/sun-ui\": \"{base}/excsn/sun-ui/index.min.js\", \"excsn/sun-ui/alert\": \"{base}/excsn/sun-ui/core/alert.min.js\" }} }}");
    std::fs::write(app.join(&layout.importmap), map).unwrap();
    let vendor = app.join(&layout.vendor).join("excsn/sun-ui");
    std::fs::create_dir_all(vendor.join("core")).unwrap();
    std::fs::write(vendor.join("index.min.js"), "export * as alert from \"./core/alert.js\";\n").unwrap();
    std::fs::write(vendor.join("index.d.ts"), "export * as alert from \"./core/alert.js\";\n").unwrap();
    std::fs::write(vendor.join("core/alert.min.js"), "export function show() {}\n").unwrap();
    if declared {
      std::fs::write(vendor.join("core/alert.d.ts"), "export declare function show(): void;\n").unwrap();
    }
    app
  }

  /// A registry that answers nothing and records every path it was asked.
  fn recording_registry() -> (String, std::sync::Arc<parking_lot::Mutex<Vec<String>>>) {
    let asked = std::sync::Arc::new(parking_lot::Mutex::new(Vec::new()));
    let into = asked.clone();
    let base = registry(move |_, path| {
      into.lock().push(path.to_owned());
      None
    });
    (base, asked)
  }

  /// DEFECTS 1.319.
  #[test]
  fn a_module_the_import_map_names_by_a_path_is_typed_from_the_declaration_beside_its_file_and_asks_no_registry() {
    let app = disk_module_app("typed", true);
    let layout = Layout::of(&app).unwrap();
    let (registry, asked) = recording_registry();
    fetch_missing_from(&app, &registry).unwrap();
    assert_eq!(*asked.lock(), Vec::<String>::new(), "a registry was asked for a module in the vendor tree");
    let missing = Declarations::read(&app).unwrap().missing();
    assert_eq!(missing, Vec::<String>::new());
    let tsconfig = tsconfig(&app, false, false, false, &[]).unwrap();
    let vendor = layout.vendor.trim_end_matches('/');
    for (specifier, declaration) in [("excsn/sun-ui", "excsn/sun-ui/index.d.ts"), ("excsn/sun-ui/alert", "excsn/sun-ui/core/alert.d.ts")] {
      assert!(tsconfig.contains(&format!("\"{specifier}\": [\"./{vendor}/{declaration}\"]")), "{specifier} is not mapped to its declaration:\n{tsconfig}");
    }
    assert!(!app.join(&layout.types).join("excsn").exists(), "declarations were copied into the types directory");
    std::fs::remove_dir_all(app.parent().unwrap()).unwrap();
  }

  /// DEFECTS 1.319.
  #[test]
  fn a_module_in_the_vendor_tree_with_no_declaration_beside_its_file_is_missing_and_asks_no_registry() {
    let app = disk_module_app("undeclared", false);
    let (registry, asked) = recording_registry();
    fetch_missing_from(&app, &registry).unwrap();
    assert_eq!(*asked.lock(), Vec::<String>::new(), "a registry was asked for a module in the vendor tree");
    let missing = Declarations::read(&app).unwrap().missing();
    assert_eq!(missing, vec!["excsn/sun-ui/alert".to_owned()]);
    std::fs::remove_dir_all(app.parent().unwrap()).unwrap();
  }

  /// DEFECTS 1.330.
  #[test]
  fn a_key_that_ends_in_a_slash_names_a_folder_and_is_typed_as_its_package() {
    let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-types-prefix-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    crate::new::create(&root, crate::new::NewOptions::default().fetch(false)).unwrap();
    let app = root.join("app");
    let layout = Layout::of(&app).unwrap();
    let base = layout.base.trim_end_matches('/');
    let map = format!("{{ \"imports\": {{ \"acme_ui/\": \"{base}/acme_ui/\", \"excsn/sun-ui/alert\": \"{base}/excsn/sun-ui/core/alert.min.js\" }} }}");
    std::fs::write(app.join(&layout.importmap), map).unwrap();
    let vendor = app.join(&layout.vendor);
    std::fs::create_dir_all(vendor.join("acme_ui")).unwrap();
    std::fs::write(vendor.join("acme_ui/gauge.js"), "export function gauge() {}\n").unwrap();
    std::fs::write(vendor.join("acme_ui/gauge.d.ts"), "export declare function gauge(): void;\n").unwrap();
    std::fs::create_dir_all(vendor.join("excsn/sun-ui/core")).unwrap();
    std::fs::write(vendor.join("excsn/sun-ui/core/alert.min.js"), "export function show() {}\n").unwrap();
    std::fs::write(vendor.join("excsn/sun-ui/core/alert.d.ts"), "export declare function show(): void;\n").unwrap();
    let types = app.join(&layout.types).join("acme_ui");
    std::fs::create_dir_all(&types).unwrap();
    std::fs::write(types.join("index.d.ts"), "export {};\n").unwrap();
    std::fs::write(types.join("gauge.d.ts"), "export declare function gauge(): void;\n").unwrap();

    let disk: Vec<String> = vendor::disk_modules(&app, &layout).unwrap().into_iter().map(|m| m.specifier).collect();
    assert_eq!(disk, vec!["excsn/sun-ui/alert".to_owned()], "a folder was read as a file");
    let (registry, asked) = recording_registry();
    fetch_missing_from(&app, &registry).unwrap();
    assert_eq!(*asked.lock(), Vec::<String>::new(), "a registry was asked for a package with declarations under types");
    assert_eq!(Declarations::read(&app).unwrap().missing(), Vec::<String>::new());
    let tsconfig = tsconfig(&app, false, false, false, &[]).unwrap();
    let types = layout.types.trim_end_matches('/');
    assert!(tsconfig.contains(&format!("\"acme_ui/*\": [\"./{types}/acme_ui/*\"]")), "acme_ui/* is not mapped to its declarations:\n{tsconfig}");
    std::fs::remove_dir_all(&root).unwrap();
  }

  /// A registry on loopback answering `beta` 1.0.0 with its declarations, recording the path and `authorization` header of every request.
  fn beta_registry() -> (String, std::sync::Arc<parking_lot::Mutex<Vec<(String, Option<String>)>>>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let seen = std::sync::Arc::new(parking_lot::Mutex::new(Vec::new()));
    let (into, at) = (seen.clone(), base.clone());
    std::thread::spawn(move || {
      for stream in listener.incoming().flatten() {
        let mut stream = stream;
        let mut request = Vec::new();
        let mut buf = [0u8; 4096];
        while !request.windows(4).any(|w| w == b"\r\n\r\n") {
          match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => request.extend_from_slice(&buf[..n]),
          }
        }
        let text = String::from_utf8_lossy(&request).into_owned();
        let path = text.split_whitespace().nth(1).unwrap_or("/").to_owned();
        let auth = text.lines().find_map(|line| line.split_once(':').filter(|(name, _)| name.eq_ignore_ascii_case("authorization")).map(|(_, value)| value.trim().to_owned()));
        into.lock().push((path.clone(), auth));
        let body = match path.as_str() {
          "/beta" => Some(b"{\"dist-tags\":{\"latest\":\"1.0.0\"},\"versions\":{\"1.0.0\":{}}}".to_vec()),
          "/beta/1.0.0" => Some(format!("{{\"version\":\"1.0.0\",\"types\":\"index.d.ts\",\"dist\":{{\"tarball\":\"{at}/tarballs/beta-1.0.0.tgz\"}}}}").into_bytes()),
          "/tarballs/beta-1.0.0.tgz" => Some(tarball("beta", "1.0.0", "{}", "export type B = 1;\n")),
          _ => None,
        };
        let head = match &body {
          Some(body) => format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len()),
          None => "HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".to_owned(),
        };
        let _ = stream.write_all(head.as_bytes());
        if let Some(body) = body {
          let _ = stream.write_all(&body);
        }
      }
    });
    (base, seen)
  }

  /// A new project whose import map names `beta` at a URL off the vendor tree, with `vendor` appended to its configuration.
  fn beta_app(tag: &str, vendor: &str) -> PathBuf {
    let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-types-sources-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    crate::new::create(&root, crate::new::NewOptions::default().fetch(false)).unwrap();
    let app = root.join("app");
    let layout = Layout::of(&app).unwrap();
    std::fs::write(app.join(&layout.importmap), r#"{ "imports": { "beta": "https://cdn.test/beta.js" } }"#).unwrap();
    let config = root.join("config/fsr.common.toml");
    let text = std::fs::read_to_string(&config).unwrap();
    std::fs::write(&config, format!("{text}\n{vendor}")).unwrap();
    snapfire_fsr_host::config::Config::load(&root).unwrap_or_else(|e| panic!("the configuration takes {vendor:?}: {e}"));
    app
  }

  /// REQUESTS 11.130.
  #[test]
  fn declarations_are_asked_of_the_registry_the_configuration_names_with_its_token() {
    let (registry, seen) = beta_registry();
    unsafe { std::env::set_var("FSR_TYPES_TEST_REGISTRY_TOKEN", "acme-token") };
    let app = beta_app("registry", &format!("[vendor]\nregistry = \"{registry}\"\ntoken_env = \"FSR_TYPES_TEST_REGISTRY_TOKEN\"\n"));
    fetch_missing_from(&app, "http://127.0.0.1:1").unwrap();
    assert!(app.join("types/beta/index.d.ts").is_file(), "beta's declarations came from the configured registry");
    let asked = seen.lock().clone();
    assert!(!asked.is_empty() && asked.iter().all(|(_, auth)| auth.as_deref() == Some("Bearer acme-token")), "every request carried the token: {asked:?}");
    std::fs::remove_dir_all(app.parent().unwrap()).unwrap();
  }

  /// REQUESTS 11.130.
  #[test]
  fn a_name_a_source_reads_from_disk_is_asked_of_no_registry_and_another_prefix_takes_its_own() {
    let (registry, seen) = beta_registry();
    let (scoped, seen_scoped) = beta_registry();
    let app = beta_app("disk", &format!("[vendor]\nregistry = \"{registry}\"\n\n[vendor.sources]\n\"beta\" = \"disk\"\n\"@acme/\" = {{ registry = \"{scoped}\" }}\n"));
    fetch_missing_from(&app, "http://127.0.0.1:1").unwrap();
    assert_eq!(*seen.lock(), Vec::<(String, Option<String>)>::new(), "a disk name is asked of no registry");
    assert!(Declarations::read(&app).unwrap().missing().contains(&"beta".to_owned()));
    let sources = crate::sources::Sources::of(&app, NPM_REGISTRY).unwrap();
    assert!(matches!(sources.source("beta").unwrap(), crate::sources::Source::Disk));
    match sources.source("@acme/ui").unwrap() {
      crate::sources::Source::Registry(found) => assert_eq!(found.url(), scoped),
      other => panic!("{other:?}"),
    }
    match sources.source("gamma").unwrap() {
      crate::sources::Source::Registry(found) => assert_eq!(found.url(), registry),
      other => panic!("{other:?}"),
    }
    assert!(seen_scoped.lock().is_empty());
    assert_eq!(crate::typecheck::registry_args(&app).unwrap(), vec!["--registry".to_owned(), registry.clone()], "the checker fetches TypeScript from the configured registry");
    std::fs::remove_dir_all(app.parent().unwrap()).unwrap();
  }
}
