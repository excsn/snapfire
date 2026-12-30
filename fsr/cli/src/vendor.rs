//! `fsr add`: vendors a package's runtime modules from esm.sh into `vendor/`,
//! self-contained except for the externals named and points the import map at
//! them. No npm and no conversion of our own: esm.sh rewrites the package to
//! ES modules and bundles its dependencies; what comes back is committed.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::layout::Layout;
use crate::BuildError;

pub const ESM_HOST: &str = "https://esm.sh";
pub const VENDOR_MANIFEST: &str = ".fsr-vendor.json";

/// `react@18.3.1`, `react-dom@18.3.1/client`, `@scope/name@1.0.0/sub`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Spec {
  pub package: String,
  pub version: String,
  pub subpath: Option<String>,
}

impl Spec {
  pub fn parse(raw: &str) -> Result<Self, BuildError> {
    let (head, rest) = match raw.strip_prefix('@') {
      Some(scoped) => {
        let slash = scoped.find('/').ok_or_else(|| BuildError::Spec(raw.to_owned()))?;
        (format!("@{}", &scoped[..slash]), &scoped[slash + 1..])
      }
      None => (String::new(), raw),
    };
    let at = rest.find('@').ok_or_else(|| BuildError::Spec(raw.to_owned()))?;
    let name = &rest[..at];
    let tail = &rest[at + 1..];
    let (version, subpath) = match tail.find('/') {
      Some(slash) => (&tail[..slash], Some(tail[slash + 1..].to_owned())),
      None => (tail, None),
    };
    if name.is_empty() || version.is_empty() || subpath.as_deref() == Some("") {
      return Err(BuildError::Spec(raw.to_owned()));
    }
    let package = if head.is_empty() { name.to_owned() } else { format!("{head}/{name}") };
    Ok(Self { package, version: version.to_owned(), subpath })
  }

  /// The bare specifier the import map answers.
  pub fn specifier(&self) -> String {
    match &self.subpath {
      Some(sub) => format!("{}/{sub}", self.package),
      None => self.package.clone(),
    }
  }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[non_exhaustive]
pub struct VendoredPackage {
  pub version: String,
  #[serde(default)]
  pub externals: Vec<String>,
  /// Specifier to the file under `vendor/`, for example `react/jsx-runtime` to `react/jsx-runtime.bundle.mjs`.
  #[serde(default)]
  pub entries: BTreeMap<String, String>,
  /// Vendored as published, its module tree kept, so `fsr add` takes a new version the same way.
  #[serde(default, skip_serializing_if = "std::ops::Not::not")]
  pub published: bool,
  /// The packages this one was vendored for because they import it. Empty when the application asked for it,
  /// and in a manifest written before the field existed.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub dependency_of: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[non_exhaustive]
pub struct VendorManifest {
  #[serde(default)]
  pub packages: BTreeMap<String, VendoredPackage>,
}

impl VendorManifest {
  pub fn read(app: &Path, layout: &Layout) -> Result<Self, BuildError> {
    let path = app.join(&layout.vendor).join(VENDOR_MANIFEST);
    if !path.is_file() {
      return Ok(Self::default());
    }
    let text = std::fs::read_to_string(&path).map_err(|e| BuildError::Io(path.clone(), e))?;
    serde_json::from_str(&text).map_err(|e| BuildError::Manifest(path, e.to_string()))
  }

  pub fn write(&self, app: &Path, layout: &Layout) -> Result<(), BuildError> {
    let path = app.join(&layout.vendor).join(VENDOR_MANIFEST);
    if let Some(parent) = path.parent() {
      std::fs::create_dir_all(parent).map_err(|e| BuildError::Io(parent.to_path_buf(), e))?;
    }
    let text = serde_json::to_string_pretty(self).map_err(|e| BuildError::Manifest(path.clone(), e.to_string()))?;
    std::fs::write(&path, text + "\n").map_err(|e| BuildError::Io(path, e))
  }
}

/// The contract of the shell the configuration beside `app` names, for a site.
pub(crate) fn shell_beside(app: &Path) -> Result<Option<crate::ShellContract>, BuildError> {
  match crate::site_beside(app).and_then(|site| site.shell) {
    Some(path) => crate::ShellContract::read(&path).map(Some),
    None => Ok(None),
  }
}

/// The vendor manifest less every package the site's shell pins in its contract's `frameworks`,
/// which the browser loads from the shell whatever the site vendors.
pub fn running(app: &Path, layout: &Layout) -> Result<VendorManifest, BuildError> {
  let mut manifest = VendorManifest::read(app, layout)?;
  if let Some(contract) = shell_beside(app)? {
    manifest.packages.retain(|package, _| !contract.frameworks.contains_key(package));
  }
  Ok(manifest)
}

#[derive(Default)]
#[non_exhaustive]
pub struct AddReport {
  /// Specifier, file written relative to the vendor directory, bytes.
  pub added: Vec<(String, String, usize)>,
  /// Specifier and the URL it now carries, for an entry the layout's base moved.
  pub remapped: Vec<(String, String)>,
  /// Specifier and the shell's URL, for a package the shell already serves.
  pub from_shell: Vec<(String, String)>,
  /// Each package the shell pins whose own copy the site vendored, now gone from the manifest and
  /// the vendor directory.
  pub dropped: Vec<String>,
  /// `<package>/<file>` for each vendored module that named a map the tree
  /// lacked, now beside it or, when esm.sh has none, no longer named.
  pub repaired: Vec<String>,
}

/// The import map's `imports` table, read and written whole; other keys survive.
pub fn read_import_map(app: &Path, layout: &Layout) -> Result<serde_json::Map<String, serde_json::Value>, BuildError> {
  let path = app.join(&layout.importmap);
  if !path.is_file() {
    return Ok(serde_json::Map::new());
  }
  let text = std::fs::read_to_string(&path).map_err(|e| BuildError::Io(path.clone(), e))?;
  let value: serde_json::Value = serde_json::from_str(&text).map_err(|e| BuildError::Manifest(path, e.to_string()))?;
  Ok(value.as_object().cloned().unwrap_or_default())
}

/// The `imports` table of an import map, which every specifier of a page is answered from. `None` when the map has none.
pub fn imports_of(map: &serde_json::Map<String, serde_json::Value>) -> Option<&serde_json::Map<String, serde_json::Value>> {
  map.get("imports").and_then(|imports| imports.as_object())
}

/// An import map's `scopes` as the engine's resolver takes them: each URL prefix with the specifiers it answers for the modules under it.
pub fn scopes_of(map: &serde_json::Map<String, serde_json::Value>) -> Vec<(String, std::collections::HashMap<String, String>)> {
  let scopes = map.get("scopes").and_then(|scopes| scopes.as_object());
  scopes.into_iter().flatten().filter_map(|(scope, table)| Some((scope.clone(), table.as_object()?.iter().filter_map(|(specifier, url)| Some((specifier.clone(), url.as_str()?.to_owned()))).collect()))).collect()
}

/// Each table under an import map's `scopes`, which answers the modules under one URL prefix alone.
pub fn scoped_of(map: &serde_json::Map<String, serde_json::Value>) -> impl Iterator<Item = &serde_json::Map<String, serde_json::Value>> {
  map.get("scopes").and_then(|scopes| scopes.as_object()).into_iter().flat_map(|scopes| scopes.values()).filter_map(|table| table.as_object())
}

pub fn write_import_map(app: &Path, layout: &Layout, map: &serde_json::Map<String, serde_json::Value>) -> Result<(), BuildError> {
  let path = app.join(&layout.importmap);
  let text = serde_json::to_string_pretty(&serde_json::Value::Object(map.clone())).map_err(|e| BuildError::Manifest(path.clone(), e.to_string()))?;
  std::fs::write(&path, text + "\n").map_err(|e| BuildError::Io(path, e))
}

/// Bare specifiers in the import map's `imports`, as package names: `react/jsx-runtime` counts as `react`. A [`DiskModule`] is not a package and is left out.
pub fn import_map_packages(app: &Path, layout: &Layout) -> Result<Vec<String>, BuildError> {
  let disk = disk_modules(app, layout)?;
  let mut names: Vec<String> = bare_keys(app, layout)?.into_iter().filter(|k| !disk.iter().any(|m| m.specifier == *k)).map(|k| package_of(&k)).collect();
  names.sort();
  names.dedup();
  Ok(names)
}

/// Every package the import map names, a [`DiskModule`]'s first segment included.
pub fn import_map_names(app: &Path, layout: &Layout) -> Result<Vec<String>, BuildError> {
  let mut names: Vec<String> = bare_keys(app, layout)?.iter().map(|k| package_of(k)).collect();
  names.sort();
  names.dedup();
  Ok(names)
}

fn bare_keys(app: &Path, layout: &Layout) -> Result<Vec<String>, BuildError> {
  let map = read_import_map(app, layout)?;
  Ok(imports_of(&map).map(|imports| imports.keys().filter(|key| snapfire_fsr_core::specifier::is_bare(key)).cloned().collect()).unwrap_or_default())
}

/// An import map key that names a file in the vendor tree for a module the vendor manifest does not record, where the package npm would cut the key to is not itself a key: `excsn/sun-ui` when no key is `excsn`. No registry is asked for it: its declaration is the `.d.ts` beside its file. A key that ends in `/` names a folder and is a package, typed from the types directory.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DiskModule {
  pub specifier: String,
  /// The file the key names, relative to the vendor directory.
  pub file: String,
}

/// Every [`DiskModule`] the import map names, in key order.
pub fn disk_modules(app: &Path, layout: &Layout) -> Result<Vec<DiskModule>, BuildError> {
  let map = read_import_map(app, layout)?;
  let Some(imports) = imports_of(&map) else { return Ok(Vec::new()) };
  let manifest = VendorManifest::read(app, layout)?;
  let base = format!("{}/", layout.base.trim_end_matches('/'));
  let mut out = Vec::new();
  for (specifier, url) in imports {
    if !snapfire_fsr_core::specifier::is_bare(specifier) || snapfire_fsr_core::specifier::is_prefix_key(specifier) || package_of(specifier).starts_with("@snapfire/") {
      continue;
    }
    let Some(file) = url.as_str().and_then(|url| url.strip_prefix(&base)) else { continue };
    let package = package_of(specifier);
    let recorded = manifest.packages.contains_key(&package) || manifest.packages.values().any(|vendored| vendored.entries.contains_key(specifier));
    if !recorded && !imports.contains_key(&package) {
      out.push(DiskModule { specifier: specifier.clone(), file: file.to_owned() });
    }
  }
  Ok(out)
}

/// The package part of a bare specifier.
pub fn package_of(specifier: &str) -> String {
  if snapfire_fsr_lower::names_module(specifier, "@snapfire/fsr") {
    return crate::types::CLIENT_PACKAGE.to_owned();
  }
  snapfire_fsr_lower::package_of(specifier).to_owned()
}

pub fn client() -> Result<fibre_http::SyncClient, BuildError> {
  // esm.sh answers a bundle it has not built in time with a 408 after 30 s.
  fibre_http::SyncClient::builder()
    .user_agent(concat!("fsr/", env!("CARGO_PKG_VERSION")))
    .and_then(|builder| builder.timeout(std::time::Duration::from_secs(120)).build_sync())
    .map_err(|e| BuildError::http(ESM_HOST.to_owned(), e))
}

pub fn get(client: &fibre_http::SyncClient, url: &str) -> Result<Option<Vec<u8>>, BuildError> {
  let response = client.get(url).send().map_err(|e| BuildError::http(url.to_owned(), e))?;
  if response.status() == http::StatusCode::NOT_FOUND {
    return Ok(None);
  }
  if !response.status().is_success() {
    return Err(BuildError::Http(url.to_owned(), format!("HTTP {}", response.status())));
  }
  response.bytes().map(|b| Some(b.to_vec())).map_err(|e| BuildError::http(url.to_owned(), e))
}

/// The absolute `/…` paths an esm.sh stub re-exports or imports, in order.
pub(crate) fn stub_paths(stub: &str) -> Vec<String> {
  let mut paths = Vec::new();
  for line in stub.lines() {
    let line = line.trim();
    let Some(start) = line.find("\"/") else { continue };
    let rest = &line[start + 1..];
    let Some(end) = rest.find('"') else { continue };
    let path = &rest[..end];
    if !paths.iter().any(|p| p == path) {
      paths.push(path.to_owned());
    }
  }
  paths
}

/// The module an esm.sh stub stands for: the path its `export * from` names, else its first script. A stub may import a dependency first.
#[cfg_attr(not(feature = "test"), allow(dead_code))]
pub(crate) fn stub_entry(stub: &str) -> Option<String> {
  let paths = stub_paths(stub);
  paths
    .iter()
    .find(|p| stub.lines().any(|l| l.contains("export * from") && l.contains(p.as_str())))
    .or_else(|| paths.iter().find(|p| p.ends_with(".mjs") || p.ends_with(".js")))
    .cloned()
}

/// Whether `module` imports the bare specifier `package` or one of its subpaths.
pub(crate) fn imports_bare(module: &str, package: &str) -> bool {
  ['"', '\''].iter().any(|q| module.contains(&format!("{q}{package}{q}")) || module.contains(&format!("{q}{package}/")))
}

/// Every absolute `/…` path a module imports or re-exports from. One it only holds as a string, a worker's address among them, is none.
pub(crate) fn absolute_imports(module: &str) -> Vec<String> {
  imported(module).into_iter().filter(|specifier| specifier.starts_with('/')).collect()
}

/// Where a module's trailing `//# sourceMappingURL=` comment starts and the
/// relative URL it names. A `data:` or absolute URL names nothing to vendor.
fn source_map(module: &str) -> Option<(usize, String)> {
  let trimmed = module.trim_end();
  let at = trimmed.rfind("//# sourceMappingURL=")?;
  let named = trimmed[at + "//# sourceMappingURL=".len()..].trim();
  if named.is_empty() || named.contains(':') || named.starts_with('/') || named.contains(char::is_whitespace) {
    return None;
  }
  Some((at, named.to_owned()))
}

pub(crate) fn file_name(path: &str) -> String {
  let name = path.split('?').next().and_then(|path| path.rsplit('/').next()).unwrap_or(path);
  match stands_for_node(path) {
    true => format!("node-{name}"),
    false => name.to_owned(),
  }
}

/// Fetches `specs` from esm.sh with `externals` left bare, writes each entry's
/// bundled module under `<vendor>/<package>/`, records it in the vendor
/// manifest and points the import map at it.
///
/// A package one of them imports and does not bundle is vendored too, at the version the application holds of it or else the one asked for. Whatever imports it shares it.
pub fn add(app: &Path, specs: &[Spec], externals: &[String], hosts: &[String]) -> Result<AddReport, BuildError> {
  let mut specs = specs.to_vec();
  let given = externals;
  let mut externals = given.to_vec();
  let seen = Seen::default();
  let mut report = AddReport::default();
  loop {
    let more = match add_from(app, &specs, &externals, given, hosts, &seen) {
      Ok(done) => {
        for (specifier, rel, size) in done.added {
          report.added.retain(|(held, _, _)| *held != specifier);
          report.added.push((specifier, rel, size));
        }
        report.remapped.extend(done.remapped);
        report.from_shell = done.from_shell;
        report.dropped.extend(done.dropped);
        report.repaired.extend(done.repaired);
        unmapped_imports(app)?
      }
      Err(BuildError::Dependency { package, wants }) => {
        let Some(mut spec) = dependency(&wants).filter(|spec| !specs.contains(spec)) else { return Err(BuildError::Dependency { package, wants }) };
        if spec.package == "next" {
          return Err(BuildError::NeedsNext { package });
        }
        let manifest = VendorManifest::read(app, &Layout::of(app)?)?;
        let held = manifest.packages.get(&spec.package);
        let react = manifest.packages.get("react").filter(|_| spec.package == "react-dom");
        if let Some(package) = held.or(react) {
          spec.version = package.version.clone();
        }
        // An entry vendored before without the root carries a copy of it, so it is vendored again to share this one.
        let beside: Vec<Spec> = held.filter(|_| spec.subpath.is_none()).map(|package| package.entries.keys().filter_map(|entry| entry.strip_prefix(&format!("{}/", spec.package))).map(|subpath| Spec { subpath: Some(subpath.to_owned()), ..spec.clone() }).collect()).unwrap_or_default();
        if specs.contains(&spec) {
          return Err(BuildError::Dependency { package, wants });
        }
        if !externals.contains(&spec.package) {
          externals.push(spec.package.clone());
        }
        std::iter::once(spec).chain(beside).collect()
      }
      Err(error) => return Err(error),
    };
    let before = specs.len();
    for spec in more {
      if !specs.contains(&spec) {
        specs.push(spec);
      }
    }
    if specs.len() == before {
      return Ok(report);
    }
  }
}

/// What this run fetched, by URL: vendoring again with one more package shared asks for most of the same modules.
type Seen = std::cell::RefCell<std::collections::HashMap<String, Option<Vec<u8>>>>;

fn fetched(client: &fibre_http::SyncClient, seen: &Seen, url: &str) -> Result<Option<Vec<u8>>, BuildError> {
  if let Some(held) = seen.borrow().get(url) {
    return Ok(held.clone());
  }
  let answer = get(client, url)?;
  seen.borrow_mut().insert(url.to_owned(), answer.clone());
  Ok(answer)
}

/// The package an absolute import of an esm.sh bundle names: `/react-dom@^18%20||%20^19/client?external=react` or a module it has built, `/@scope/name@4.2.12/X-ZXJ/es2022/name.mjs`.
fn dependency(import: &str) -> Option<Spec> {
  let path = import.trim_start_matches('/').split('?').next()?.replace("%20", " ").replace("%3E", ">").replace("%3C", "<").replace("%7C", "|");
  let mut spec = Spec::parse(&path).ok().or_else(|| unversioned(&path))?;
  if let Some((_, built)) = spec.subpath.as_ref().and_then(|subpath| subpath.split_once("es2022/")) {
    let module = built.trim_end_matches(".mjs").trim_end_matches(".js").trim_end_matches(".bundle");
    let root = spec.package.rsplit('/').next() == Some(module);
    spec.subpath = (!root).then(|| module.to_owned());
  }
  Some(spec)
}

/// `react-dom` or `@scope/name/sub` with no version, which is any.
fn unversioned(path: &str) -> Option<Spec> {
  let split = path.char_indices().filter(|(_, c)| *c == '/').map(|(at, _)| at).nth(usize::from(path.starts_with('@')));
  let (package, subpath) = split.map_or((path, None), |at| (&path[..at], Some(path[at + 1..].to_owned())));
  let named = !package.is_empty() && !package.contains('.') && package.split('/').all(|part| !part.is_empty());
  named.then(|| Spec { package: package.to_owned(), version: "latest".to_owned(), subpath })
}

/// Whether `import` is one of the modules esm.sh serves in place of Node's, which a bundle that uses `process` or `Buffer` imports.
fn stands_for_node(import: &str) -> bool {
  import.starts_with("/node/")
}

/// The bare specifiers `module` imports or re-exports from.
fn bare_imports(module: &str) -> Vec<String> {
  imported(module).into_iter().filter(|specifier| !specifier.starts_with(['.', '/'])).collect()
}

/// Every specifier `module` imports or re-exports from, as written.
fn imported(module: &str) -> Vec<String> {
  let mut found = Vec::new();
  for keyword in ["from", "import"] {
    for (at, _) in module.match_indices(keyword) {
      let rest = module[at + keyword.len()..].trim_start().trim_start_matches('(').trim_start();
      let Some(quote) = rest.chars().next().filter(|c| matches!(c, '"' | '\'')) else { continue };
      let Some(specifier) = rest[1..].split(quote).next() else { continue };
      if !found.iter().any(|held| held == specifier) {
        found.push(specifier.to_owned());
      }
    }
  }
  found
}

/// What the vendored bundles import of other packages vendored as bundles that the import map does not name: a subpath of one shared by its root.
fn unmapped_imports(app: &Path) -> Result<Vec<Spec>, BuildError> {
  let layout = Layout::of(app)?;
  let map = read_import_map(app, &layout)?;
  let mut found: Vec<Spec> = Vec::new();
  let manifest = VendorManifest::read(app, &layout)?;
  let bundled = |package: &str| manifest.packages.get(package).filter(|record| !record.published);
  for package in manifest.packages.keys().filter(|package| bundled(package).is_some()) {
    let Ok(entries) = std::fs::read_dir(app.join(&layout.vendor).join(package)) else { continue };
    for path in entries.flatten().map(|entry| entry.path()).filter(|path| path.extension().is_some_and(|ext| ext == "mjs" || ext == "js")) {
      let Ok(text) = std::fs::read_to_string(&path) else { continue };
      for specifier in bare_imports(&text) {
        let package = package_of(&specifier);
        let Some(version) = bundled(&package).map(|record| record.version.clone()).filter(|_| imports_of(&map).is_none_or(|imports| !imports.contains_key(&specifier))) else { continue };
        let spec = Spec { subpath: specifier.strip_prefix(&format!("{package}/")).map(str::to_owned), version, package };
        if !found.contains(&spec) {
          found.push(spec);
        }
      }
    }
  }
  Ok(found)
}

/// The hosts `fsr add` fetches from, in order: `given` when it names any, else the `[vendor] hosts` of the application's configuration, else esm.sh.
pub fn hosts(app: &Path, given: &[String]) -> Vec<String> {
  if !given.is_empty() {
    return given.iter().map(|host| host.trim_end_matches('/').to_owned()).collect();
  }
  let configured = crate::config_beside(app).and_then(|config| config.vendor).map(|vendor| vendor.hosts).unwrap_or_default();
  match configured.is_empty() {
    true => vec![ESM_HOST.to_owned()],
    false => configured.iter().map(|host| host.trim_end_matches('/').to_owned()).collect(),
  }
}

/// The stub esm.sh answers for `spec` bundled with `external` left bare and the host that answered it, asking each of `hosts` in order. A host that fails passes the package on; one that has no such package or version ends the search, since the next would say the same.
fn stub_from(client: &fibre_http::SyncClient, seen: &Seen, hosts: &[String], spec: &Spec, external: &[&str]) -> Result<(String, Option<Vec<u8>>), BuildError> {
  let mut failed = Vec::new();
  for host in hosts {
    match fetched(client, seen, &bundle_url(host, spec, external)) {
      Ok(stub) => return Ok((host.clone(), stub)),
      Err(error) => failed.push(error.to_string()),
    }
  }
  Err(BuildError::Http(spec.specifier(), format!("no host answered:\n  {}", failed.join("\n  "))))
}

/// [`add`] against `hosts`, tried in order.
fn add_from(app: &Path, specs: &[Spec], externals: &[String], given: &[String], hosts: &[String], seen: &Seen) -> Result<AddReport, BuildError> {
  let layout = Layout::of(app)?;
  let client = client()?;
  let mut manifest = VendorManifest::read(app, &layout)?;
  let mut map = read_import_map(app, &layout)?;
  let mut imports = imports_of(&map).cloned().unwrap_or_default();
  let mut added = Vec::new();

  // A specifier the map does not already carry is left out rather than added:
  // the manifest can name a package whose files this tree no longer holds.
  let mut remapped = Vec::new();
  for package in manifest.packages.values() {
    for (specifier, rel) in &package.entries {
      let want = format!("{}/{rel}", layout.base.trim_end_matches('/'));
      if imports.get(specifier).and_then(|url| url.as_str()).is_some_and(|found| found != want) {
        imports.insert(specifier.clone(), serde_json::Value::String(want.clone()));
        remapped.push((specifier.clone(), want));
      }
    }
  }

  let shell = match crate::site_beside(app).and_then(|site| site.shell) {
    Some(path) => Some((path.clone(), crate::ShellContract::read(&path)?)),
    None => None,
  };
  let mut from_shell = Vec::new();
  let mut dropped = Vec::new();
  let mut wanted: Vec<&Spec> = Vec::new();
  for spec in specs {
    let served = shell.as_ref().and_then(|(path, contract)| contract.imports.get(&spec.specifier()).map(|url| (path, contract, url)));
    let Some((path, contract, url)) = served else {
      wanted.push(spec);
      continue;
    };
    if contract.frameworks.get(&spec.package).is_some_and(|version| version != &spec.version) {
      let shell = contract.frameworks[&spec.package].clone();
      return Err(BuildError::ShellPinned { specifier: spec.specifier(), package: spec.package.clone(), wanted: spec.version.clone(), shell, contract: format!("`{}`", path.display()) });
    }
    imports.insert(spec.specifier(), serde_json::Value::String(url.clone()));
    from_shell.push((spec.specifier(), url.clone()));
    if contract.frameworks.contains_key(&spec.package) && manifest.packages.remove(&spec.package).is_some() {
      let own = app.join(&layout.vendor).join(&spec.package);
      if own.is_dir() {
        std::fs::remove_dir_all(&own).map_err(|e| BuildError::Io(own.clone(), e))?;
      }
      remapped.retain(|(specifier, _)| package_of(specifier) != spec.package);
      dropped.push(spec.package.clone());
    }
  }

  // A package whose own root the import map answers, already or by the end of
  // this call, is shared rather than copied into every bundle that imports it.
  // A subpath alone does not share: `react-dom/client` without `react-dom` has
  // no module to point an import at.
  let mut shared: Vec<String> = manifest.packages.iter().filter(|(name, p)| p.entries.contains_key(*name)).map(|(name, _)| name.clone()).collect();
  shared.extend(wanted.iter().filter(|s| s.subpath.is_none()).map(|s| s.package.clone()));

  // Written once every package is fetched, so one that fails leaves the tree as it was.
  let mut files: Vec<(PathBuf, Vec<u8>)> = Vec::new();
  for spec in &wanted {
    let mut external: Vec<&str> = externals.iter().filter(|package| **package != spec.package).map(String::as_str).collect();
    for package in &shared {
      let itself = package == &spec.package && spec.subpath.is_none();
      if !itself && !external.contains(&package.as_str()) {
        external.push(package);
      }
    }
    let (host, stub) = stub_from(&client, seen, hosts, spec, &external)?;
    let url = bundle_url(&host, spec, &external);
    let stub = stub.ok_or_else(|| BuildError::Http(url.clone(), "HTTP 404: no such package or version".to_owned()))?;
    let stub = String::from_utf8_lossy(&stub).into_owned();
    let paths = stub_paths(&stub);
    let entry_path = paths
      .iter()
      .find(|p| stub.lines().any(|l| l.contains("export * from") && l.contains(p.as_str())))
      .or_else(|| paths.first())
      .ok_or_else(|| BuildError::Http(url.clone(), format!("esm.sh answered with no module path:\n{stub}")))?
      .clone();

    let dir = app.join(&layout.vendor).join(&spec.package);
    let mut queue: Vec<String> = paths.clone();
    let mut written: Vec<String> = Vec::new();
    let mut imported: Vec<String> = given.to_vec();
    while let Some(path) = queue.pop() {
      let name = file_name(&path);
      if written.contains(&name) {
        continue;
      }
      let module_url = format!("{host}{path}");
      let bytes = fetched(&client, seen, &module_url)?.ok_or_else(|| BuildError::Http(module_url.clone(), "HTTP 404".to_owned()))?;
      let mut text = String::from_utf8(bytes).map_err(|e| BuildError::Http(module_url.clone(), e.to_string()))?;
      for bare in &external {
        if !imported.iter().any(|i| i == bare) && imports_bare(&text, bare) {
          imported.push((*bare).to_owned());
        }
      }
      for import in absolute_imports(&text) {
        let same_package = import.starts_with(&format!("/{}@", spec.package));
        if !same_package && !stands_for_node(&import) {
          return Err(BuildError::Dependency { package: spec.specifier(), wants: import });
        }
        let sibling = file_name(&import);
        text = text.replace(&format!("\"{import}\""), &format!("\"./{sibling}\"")).replace(&format!("'{import}'"), &format!("'./{sibling}'"));
        queue.push(import);
      }
      if let Some((at, named)) = source_map(&text) {
        let map_path = format!("{}/{named}", path.rsplit_once('/').map_or("", |(parent, _)| parent));
        let map_name = file_name(&map_path);
        let map_url = format!("{host}{map_path}");
        let comment = match fetched(&client, seen, &map_url)? {
          Some(map) => {
            let file = dir.join(&map_name);
            files.push((file, map));
            format!("//# sourceMappingURL={map_name}")
          }
          None => String::new(),
        };
        text.replace_range(at.., &comment);
      }
      let file = dir.join(&name);
      let size = text.len();
      files.push((file, text.into_bytes()));
      written.push(name.clone());
      if path == entry_path {
        let rel = format!("{}/{name}", spec.package);
        imports.insert(spec.specifier(), serde_json::Value::String(format!("{}/{rel}", layout.base.trim_end_matches('/'))));
        let entry = manifest.packages.entry(spec.package.clone()).or_default();
        entry.version = dependency(&entry_path).filter(|served| served.package == spec.package).map_or_else(|| spec.version.clone(), |served| served.version);
        entry.entries.insert(spec.specifier(), rel.clone());
        added.push((spec.specifier(), rel, size));
      }
    }
    if let Some(entry) = manifest.packages.get_mut(&spec.package) {
      for bare in imported {
        if !entry.externals.contains(&bare) {
          entry.externals.push(bare);
        }
      }
    }
  }

  for (file, bytes) in files {
    let dir = file.parent().expect("a module is written under its package's directory");
    std::fs::create_dir_all(dir).map_err(|e| BuildError::Io(dir.to_path_buf(), e))?;
    std::fs::write(&file, bytes).map_err(|e| BuildError::Io(file.clone(), e))?;
  }

  let fresh: Vec<&str> = wanted.iter().map(|spec| spec.package.as_str()).collect();
  let repaired = repair_maps(app, &layout, &manifest, &client, hosts, &shared, &fresh)?;
  if specs.is_empty() && remapped.is_empty() {
    return Ok(AddReport { added, remapped, from_shell, dropped, repaired });
  }
  map.insert("imports".to_owned(), serde_json::Value::Object(imports));
  write_import_map(app, &layout, &map)?;
  if !manifest.packages.is_empty() || app.join(&layout.vendor).join(VENDOR_MANIFEST).is_file() {
    manifest.write(app, &layout)?;
  }
  Ok(AddReport { added, remapped, from_shell, dropped, repaired })
}

/// The esm.sh URL of `spec` bundled with `external` left bare.
fn bundle_url(host: &str, spec: &Spec, external: &[&str]) -> String {
  let version = spec.version.replace(' ', "%20").replace('>', "%3E").replace('<', "%3C");
  let mut url = format!("{host}/{}@{version}", spec.package);
  if let Some(sub) = &spec.subpath {
    url.push('/');
    url.push_str(sub);
  }
  url.push_str("?target=es2022&bundle");
  if !external.is_empty() {
    url.push_str("&external=");
    url.push_str(&external.join(","));
  }
  url
}

/// Each module vendored from esm.sh that names a map its directory lacks,
/// by package, with the name it gives the map: what vendoring left behind
/// before it carried maps.
fn unmapped_modules(app: &Path, layout: &Layout, manifest: &VendorManifest) -> BTreeMap<String, Vec<(String, String)>> {
  let mut found: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
  for package in manifest.packages.iter().filter(|(_, record)| !record.published).map(|(package, _)| package) {
    let dir = app.join(&layout.vendor).join(package);
    let Ok(entries) = std::fs::read_dir(&dir) else { continue };
    for entry in entries.flatten() {
      let name = entry.file_name().to_string_lossy().into_owned();
      if name.ends_with(".map") {
        continue;
      }
      let Ok(text) = std::fs::read_to_string(entry.path()) else { continue };
      if let Some((_, named)) = source_map(&text).filter(|(_, named)| !dir.join(named).is_file()) {
        found.entry(package.clone()).or_default().push((name, named));
      }
    }
  }
  found
}

/// Drops the trailing `sourceMappingURL` comment of the module at `file`.
fn unname_map(file: &Path) -> Result<(), BuildError> {
  let text = std::fs::read_to_string(file).map_err(|e| BuildError::Io(file.to_path_buf(), e))?;
  if let Some((at, _)) = source_map(&text) {
    std::fs::write(file, format!("{}\n", text[..at].trim_end())).map_err(|e| BuildError::Io(file.to_path_buf(), e))?;
  }
  Ok(())
}

/// Fetches the map each module [`unmapped_modules`] finds names, walking the
/// package's bundle on esm.sh as `add` did to learn each module's path, and
/// leaves the module's bytes alone. A module whose map esm.sh lacks, or that
/// esm.sh no longer serves, loses the comment. `fresh` packages were just
/// vendored whole.
fn repair_maps(app: &Path, layout: &Layout, manifest: &VendorManifest, client: &fibre_http::SyncClient, hosts: &[String], shared: &[String], fresh: &[&str]) -> Result<Vec<String>, BuildError> {
  let mut repaired = Vec::new();
  for (package, mut broken) in unmapped_modules(app, layout, manifest) {
    if fresh.contains(&package.as_str()) {
      continue;
    }
    let Some(record) = manifest.packages.get(&package) else { continue };
    let dir = app.join(&layout.vendor).join(&package);
    for specifier in record.entries.keys() {
      let subpath = specifier.strip_prefix(&format!("{package}/")).map(str::to_owned);
      let spec = Spec { package: package.clone(), version: record.version.clone(), subpath };
      let root = spec.subpath.is_none();
      let mut external: Vec<&str> = record.externals.iter().map(String::as_str).filter(|bare| !(root && *bare == package)).collect();
      for other in shared {
        let itself = other == &package && spec.subpath.is_none();
        if !itself && !external.contains(&other.as_str()) {
          external.push(other);
        }
      }
      let (host, Some(stub)) = stub_from(client, &Seen::default(), hosts, &spec, &external)? else { continue };
      let mut queue = stub_paths(&String::from_utf8_lossy(&stub));
      let mut seen: Vec<String> = Vec::new();
      while let Some(path) = queue.pop() {
        let name = file_name(&path);
        if seen.contains(&name) {
          continue;
        }
        seen.push(name.clone());
        let Some(bytes) = get(client, &format!("{host}{path}"))? else { continue };
        queue.extend(absolute_imports(&String::from_utf8_lossy(&bytes)).into_iter().filter(|import| import.starts_with(&format!("/{package}@"))));
        let Some(at) = broken.iter().position(|(file, _)| *file == name) else { continue };
        let (file, named) = broken.remove(at);
        let map_path = format!("{}/{named}", path.rsplit_once('/').map_or("", |(parent, _)| parent));
        match get(client, &format!("{host}{map_path}"))?.filter(|_| !named.contains('/')) {
          Some(map) => {
            let target = dir.join(&named);
            std::fs::write(&target, map).map_err(|e| BuildError::Io(target, e))?;
          }
          None => unname_map(&dir.join(&file))?,
        }
        repaired.push(format!("{package}/{file}"));
      }
    }
    for (file, _) in broken {
      unname_map(&dir.join(&file))?;
      repaired.push(format!("{package}/{file}"));
    }
  }
  Ok(repaired)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_stub_that_imports_a_dependency_first_stands_for_the_module_it_re_exports() {
    let stub = "/* esm.sh - react-dom@19.3.1/client */\nimport \"/react@19.3.1/es2022/react.development.mjs\";\nexport * from \"/react-dom@19.3.1/es2022/client.development.bundle.mjs\";\nexport { default } from \"/react-dom@19.3.1/es2022/client.development.bundle.mjs\";\n";
    assert_eq!(stub_entry(stub).as_deref(), Some("/react-dom@19.3.1/es2022/client.development.bundle.mjs"));
    assert_eq!(stub_entry("import \"/x@1/es2022/x.mjs\";\n").as_deref(), Some("/x@1/es2022/x.mjs"), "a stub with no re-export stands for its first script");
  }

  #[test]
  fn a_bundle_imports_a_bare_package_by_its_root_or_a_subpath() {
    let module = "import*as e from\"react\";import{jsx as t}from'react/jsx-runtime';";
    assert!(imports_bare(module, "react"));
    assert!(!imports_bare(module, "react-dom"), "a longer name sharing the prefix is another package");
    assert!(!imports_bare(module, "clsx"));
  }

  #[test]
  fn specs_parse_scoped_names_versions_and_subpaths() {
    assert_eq!(Spec::parse("react@18.3.1").unwrap(), Spec { package: "react".into(), version: "18.3.1".into(), subpath: None });
    assert_eq!(Spec::parse("react-dom@18.3.1/client").unwrap().specifier(), "react-dom/client");
    let scoped = Spec::parse("@scope/name@1.0.0/deep/sub").unwrap();
    assert_eq!(scoped.package, "@scope/name");
    assert_eq!(scoped.subpath.as_deref(), Some("deep/sub"));
    assert!(Spec::parse("react").is_err(), "a version is required");
    assert!(Spec::parse("@scope@1").is_err());
  }

  #[test]
  fn stubs_and_modules_are_read_for_their_paths() {
    let stub = "/* esm.sh - react@18.3.1/jsx-runtime */\nimport \"/react@18.3.1/es2022/react.mjs\";\nexport * from \"/react@18.3.1/es2022/jsx-runtime.mjs\";\nexport { default } from \"/react@18.3.1/es2022/jsx-runtime.mjs\";\n";
    assert_eq!(stub_paths(stub), ["/react@18.3.1/es2022/react.mjs", "/react@18.3.1/es2022/jsx-runtime.mjs"]);
    let module = "import*as a from\"./react-dom.mjs\";import b from\"react\";import\"/scheduler@^0.23.2?target=es2022\";";
    assert_eq!(absolute_imports(module), ["/scheduler@^0.23.2?target=es2022"]);
    assert_eq!(dependency("/react-dom?external=react&target=es2022"), Some(Spec { package: "react-dom".to_owned(), version: "latest".to_owned(), subpath: None }));
    assert_eq!(dependency("/@scope/name/sub?target=es2022"), Some(Spec { package: "@scope/name".to_owned(), version: "latest".to_owned(), subpath: Some("sub".to_owned()) }));
    assert_eq!(dependency("/mockServiceWorker.js"), None);
    assert!(absolute_imports("navigator.serviceWorker.register(\"/mockServiceWorker.js\")").is_empty(), "an address is no import");
    assert_eq!(package_of("@snapfire/fsr/client/react"), "@snapfire/fsr/client");
    assert_eq!(package_of("react/jsx-runtime"), "react");
  }

  /// A host that answers every request with `response`, or holds the connection open with no answer when it is `None`.
  fn answering(response: Option<&'static str>) -> String {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let host = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
      let mut held = Vec::new();
      for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        let mut line = String::new();
        let _ = BufReader::new(&stream).read_line(&mut line);
        match response {
          Some(response) => {
            let _ = stream.write_all(response.as_bytes());
          }
          None => held.push(stream),
        }
      }
    });
    host
  }

  #[test]
  fn a_request_that_times_out_says_it_timed_out() {
    let host = answering(None);
    let client = fibre_http::SyncClient::builder().timeout(std::time::Duration::from_millis(200)).build_sync().unwrap();
    let message = get(&client, &format!("{host}/vue@3.5.44")).unwrap_err().to_string();
    assert!(message.contains("timed out"), "{message}");
  }

  #[test]
  fn a_status_other_than_404_is_named_with_its_code() {
    let host = answering(Some("HTTP/1.1 408 Request Timeout\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"));
    let message = get(&client().unwrap(), &format!("{host}/vue@3.5.44")).unwrap_err().to_string();
    assert!(message.ends_with(": HTTP 408 Request Timeout"), "{message}");
  }

  /// esm.sh as `fsr add` reads it: the stub, a bundle that imports two siblings and a map beside every module but `unmapped.mjs`.
  fn esm_stub() -> String {
    serving(|path| match path {
      "/vue@3.5.13?target=es2022&bundle" => Some("/* esm.sh - vue@3.5.13 */\nexport * from \"/vue@3.5.13/es2022/vue.bundle.mjs\";\n"),
      "/vue@3.5.13/es2022/vue.bundle.mjs" => Some("import \"/vue@3.5.13/es2022/shared.mjs\";\nimport \"/vue@3.5.13/es2022/unmapped.mjs\";\nexport const v = 1;\n//# sourceMappingURL=vue.bundle.mjs.map"),
      "/vue@3.5.13/es2022/shared.mjs" => Some("export const s = 1;\n//# sourceMappingURL=shared.mjs.map"),
      "/vue@3.5.13/es2022/unmapped.mjs" => Some("export const u = 1;\n//# sourceMappingURL=unmapped.mjs.map\n"),
      "/vue@3.5.13/es2022/vue.bundle.mjs.map" | "/vue@3.5.13/es2022/shared.mjs.map" => Some(r#"{"version":3,"sources":["a.js"],"sourcesContent":["x"],"mappings":"AAAA"}"#),
      _ => None,
    })
  }

  /// A host that answers each path with what `answer` gives it and 404 for the rest.
  fn serving(answer: fn(&str) -> Option<&'static str>) -> String {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let host = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
      for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        let mut line = String::new();
        if BufReader::new(&stream).read_line(&mut line).is_err() {
          continue;
        }
        let path = line.split(' ').nth(1).unwrap_or("").to_owned();
        let body = answer(&path);
        let response = match body {
          Some(body) => format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()),
          None => "HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".to_owned(),
        };
        let _ = stream.write_all(response.as_bytes());
      }
    });
    host
  }

  #[test]
  fn every_source_map_a_vendored_module_names_is_vendored_beside_it() {
    let app = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-vendor-maps-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&app);
    std::fs::create_dir_all(&app).unwrap();
    add(&app, &[Spec::parse("vue@3.5.13").unwrap()], &[], &[esm_stub()]).unwrap();
    let dir = app.join(Layout::of(&app).unwrap().vendor).join("vue");
    let mut named = Vec::new();
    for entry in std::fs::read_dir(&dir).unwrap().flatten() {
      let text = std::fs::read_to_string(entry.path()).unwrap();
      for line in text.lines().filter_map(|line| line.trim().strip_prefix("//# sourceMappingURL=")) {
        named.push(line.to_owned());
        assert!(dir.join(line).is_file(), "{} names {line}, which is not vendored", entry.path().display());
      }
    }
    named.sort();
    assert_eq!(named, ["shared.mjs.map", "vue.bundle.mjs.map"], "a module whose map esm.sh lacks loses the comment");
    std::fs::remove_dir_all(&app).unwrap();
  }

  /// A menu that needs `react-dom` and two helpers of a package with no module of its own.
  fn esm_with_peers() -> String {
    serving(|path| {
      let (path, query) = path.split_once('?').unwrap_or((path, ""));
      let left_bare = |package: &str| query.split('&').filter_map(|part| part.strip_prefix("external=")).any(|list| list.split(',').any(|name| name == package));
      match path {
        "/menu@1.0.0" if !left_bare("react-dom") => Some("export * from \"/menu@1.0.0/es2022/dom.mjs\";\n"),
        "/menu@1.0.0" if !left_bare("@babel/runtime") => Some("export * from \"/menu@1.0.0/es2022/helper.mjs\";\n"),
        "/menu@1.0.0" => Some("export * from \"/menu@1.0.0/es2022/menu.mjs\";\n"),
        "/menu@1.0.0/es2022/dom.mjs" => Some("import{createPortal as p}from\"/react-dom@^18.0%20||%20^19.0?external=react&target=es2022\";export const m=p;"),
        "/menu@1.0.0/es2022/helper.mjs" => Some("import{createPortal as p}from\"react-dom\";import e from\"/@babel/runtime@^7.2.0/helpers/esm/extends?target=es2022\";export const m=[p,e];"),
        "/menu@1.0.0/es2022/menu.mjs" => Some("import{createPortal as p}from\"react-dom\";import e from\"@babel/runtime/helpers/esm/extends\";export const m=[p,e];"),
        "/@babel/runtime@^7.2.0/helpers/esm/extends" => Some("export * from \"/@babel/runtime@7.2.5/es2022/helpers/esm/extends.mjs\";\n"),
        "/@babel/runtime@7.2.5/es2022/helpers/esm/extends.mjs" => Some("import p from\"/node/process.mjs\";export default p;"),
        "/node/process.mjs" => Some("export default 1;"),
        "/react-dom@19.1.0" => Some("export * from \"/react-dom@19.1.0/es2022/react-dom.mjs\";\n"),
        "/react-dom@19.1.0/es2022/react-dom.mjs" => Some("import r from\"react\";export const createPortal=r;"),
        "/react-dom@19.1.0/client" if left_bare("react-dom") => Some("export * from \"/react-dom@19.1.0/es2022/client.shared.mjs\";\n"),
        "/react-dom@19.1.0/client" => Some("export * from \"/react-dom@19.1.0/es2022/client.mjs\";\n"),
        "/react-dom@19.1.0/es2022/client.shared.mjs" => Some("import r from\"react-dom\";export const createRoot=r;"),
        "/react-dom@19.1.0/es2022/client.mjs" => Some("export const createRoot=1;"),
        "/react@19.1.0" => Some("export * from \"/react@19.1.0/es2022/react.mjs\";\n"),
        "/react@19.1.0/es2022/react.mjs" => Some("export default 1;"),
        "/link@1.0.0" => Some("export * from \"/link@1.0.0/es2022/link.mjs\";\n"),
        "/link@1.0.0/es2022/link.mjs" => Some("import s from\"/next@^14.0.0/script?target=es2022\";export default s;"),
        _ => None,
      }
    })
  }

  #[test]
  fn a_package_that_needs_another_brings_it_at_the_version_the_application_holds() {
    let app = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-vendor-peers-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&app);
    std::fs::create_dir_all(&app).unwrap();
    let host = [esm_with_peers()];
    let specs = |raw: &[&str]| raw.iter().map(|raw| Spec::parse(raw).unwrap()).collect::<Vec<_>>();
    add(&app, &specs(&["react@19.1.0", "react-dom@19.1.0/client"]), &[], &host).unwrap();
    add(&app, &specs(&["menu@1.0.0"]), &[], &host).unwrap();
    let layout = Layout::of(&app).unwrap();
    let map = read_import_map(&app, &layout).unwrap();
    let mut names: Vec<&str> = imports_of(&map).unwrap().keys().map(String::as_str).collect();
    names.sort();
    assert_eq!(names, ["@babel/runtime/helpers/esm/extends", "menu", "react", "react-dom", "react-dom/client"]);
    let runtime = app.join(&layout.vendor).join("@babel/runtime");
    assert!(std::fs::read_to_string(runtime.join("extends.mjs")).unwrap().contains("\"./node-process.mjs\"") && runtime.join("node-process.mjs").is_file(), "what esm.sh serves for Node's modules comes with the package");
    let manifest = VendorManifest::read(&app, &layout).unwrap();
    assert_eq!(manifest.packages["@babel/runtime"].version, "7.2.5", "what was served, not the range asked for");
    assert_eq!(manifest.packages["react-dom"].version, "19.1.0", "the version its client is at, not the range the menu asks for");
    assert!(manifest.packages["react-dom"].entries["react-dom/client"].ends_with("client.shared.mjs"), "the client shares the root: {:?}", manifest.packages["react-dom"].entries);
    assert!(manifest.packages["menu"].entries["menu"].ends_with("menu.mjs"), "{:?}", manifest.packages["menu"].entries);
    std::fs::remove_dir_all(&app).unwrap();
  }

  #[test]
  fn a_package_that_needs_next_is_refused_and_leaves_the_application_as_it_was() {
    let app = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-vendor-next-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&app);
    std::fs::create_dir_all(&app).unwrap();
    let Err(error) = add(&app, &[Spec::parse("link@1.0.0").unwrap()], &[], &[esm_with_peers()]) else { panic!("vendored a package that needs Next.js") };
    assert!(error.to_string().contains("runs inside Next.js"), "{error}");
    assert!(!app.join(Layout::of(&app).unwrap().vendor).join("link").exists());
    std::fs::remove_dir_all(&app).unwrap();
  }

  #[test]
  fn a_version_range_is_written_as_a_url_takes_it() {
    let spec = |version: &str| Spec { package: "x".to_owned(), version: version.to_owned(), subpath: None };
    assert_eq!(bundle_url("h", &spec(">=1.21.0"), &[]), "h/x@%3E=1.21.0?target=es2022&bundle");
    assert_eq!(bundle_url("h", &spec("^1 || ^2"), &[]), "h/x@^1%20||%20^2?target=es2022&bundle");
  }

  #[test]
  fn a_host_that_fails_hands_the_package_to_the_next() {
    let app = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-vendor-fallback-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&app);
    std::fs::create_dir_all(&app).unwrap();
    let down = answering(Some("HTTP/1.1 500 Internal Server Error\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"));
    let report = add(&app, &[Spec::parse("vue@3.5.13").unwrap()], &[], &[down, esm_stub()]).unwrap();
    assert_eq!(report.added.len(), 1, "{:?}", report.added);
    let dir = app.join(Layout::of(&app).unwrap().vendor).join("vue");
    assert!(dir.join("vue.bundle.mjs").is_file() && dir.join("shared.mjs").is_file(), "the bundle and its siblings came from the host that answered");
    std::fs::remove_dir_all(&app).unwrap();
  }

  #[test]
  fn a_version_the_first_host_says_does_not_exist_is_not_asked_of_the_next() {
    let app = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-vendor-missing-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&app);
    std::fs::create_dir_all(&app).unwrap();
    let first = esm_stub();
    let down = answering(Some("HTTP/1.1 500 Internal Server Error\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"));
    let Err(error) = add(&app, &[Spec::parse("vue@9.9.9").unwrap()], &[], &[first.clone(), down]) else { panic!("vendored a version that does not exist") };
    let message = error.to_string();
    assert!(message.contains(&format!("{first}/vue@9.9.9")) && message.contains("404"), "{message}");
    std::fs::remove_dir_all(&app).unwrap();
  }

  #[test]
  fn a_run_with_nothing_to_add_or_repair_writes_nothing() {
    let app = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-vendor-nothing-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&app);
    std::fs::create_dir_all(&app).unwrap();
    let report = add(&app, &[], &[], &[esm_stub()]).unwrap();
    assert!(report.added.is_empty() && report.repaired.is_empty());
    let left: Vec<_> = std::fs::read_dir(&app).unwrap().flatten().map(|entry| entry.file_name()).collect();
    assert!(left.is_empty(), "{left:?}");
    std::fs::remove_dir_all(&app).unwrap();
  }

  #[test]
  fn a_vendored_module_naming_a_map_the_tree_lacks_gets_the_map_or_loses_the_comment() {
    let app = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-vendor-repair-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&app);
    std::fs::create_dir_all(&app).unwrap();
    let host = esm_stub();
    add(&app, &[Spec::parse("vue@3.5.13").unwrap()], &[], std::slice::from_ref(&host)).unwrap();
    let dir = app.join(Layout::of(&app).unwrap().vendor).join("vue");
    std::fs::remove_file(dir.join("vue.bundle.mjs.map")).unwrap();
    std::fs::remove_file(dir.join("shared.mjs.map")).unwrap();
    std::fs::write(dir.join("unmapped.mjs"), "export const u = 1;\n//# sourceMappingURL=unmapped.mjs.map\n").unwrap();
    let bundle = std::fs::read_to_string(dir.join("vue.bundle.mjs")).unwrap();
    let layout = Layout::of(&app).unwrap();
    let mut manifest = VendorManifest::read(&app, &layout).unwrap();
    manifest.packages.get_mut("vue").unwrap().externals.push("vue".to_owned());
    manifest.write(&app, &layout).unwrap();

    let report = add(&app, &[], &[], std::slice::from_ref(&host)).unwrap();
    assert!(dir.join("vue.bundle.mjs.map").is_file() && dir.join("shared.mjs.map").is_file(), "the maps esm.sh has are vendored");
    assert_eq!(std::fs::read_to_string(dir.join("vue.bundle.mjs")).unwrap(), bundle, "a repaired module keeps its bytes");
    assert_eq!(std::fs::read_to_string(dir.join("unmapped.mjs")).unwrap().trim_end(), "export const u = 1;", "a map esm.sh lacks takes the comment with it");
    let mut repaired = report.repaired.clone();
    repaired.sort();
    assert_eq!(repaired, ["vue/shared.mjs", "vue/unmapped.mjs", "vue/vue.bundle.mjs"]);
    assert!(add(&app, &[], &[], std::slice::from_ref(&host)).unwrap().repaired.is_empty(), "a repaired tree has nothing left to repair");
    std::fs::remove_dir_all(&app).unwrap();
  }
}
