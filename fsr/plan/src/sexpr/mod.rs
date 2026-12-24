//! The manifest as `plan.sexp`: one form per row, in the order a reader wants
//! them, so opening the file shows the routes before the bodies that fill them.

mod node;
mod rows;
mod shape;

use snapfire_fsr_ir::ast::Consts;
use snapfire_fsr_ir::sexpr::{expr_from_sx, expr_to_sx, forms, print, read_all, stmt_to_sx, Sx};
use snapfire_fsr_ir::sexpr::component_from_sections;
use snapfire_fsr_ir::sexpr::component_sections;

use node::{node_from_sx, node_to_sx};
use rows::{action_from_sx, action_to_sx, handler_from_sx, handler_to_sx, source_from_sx, source_to_sx};
use shape::*;

use crate::HeadRow;
use crate::{
  ClientEntry, ComponentEntry, DeriveEntry, Manifest, RouteEntry, RowOwner, FORMAT_VERSION, OLDEST_READABLE,
};

/// The manifest as forms: the version, then routes, then the rows that fill
/// them, then the components, in the order a reader wants to meet them.
pub fn manifest_to_sx(manifest: &Manifest) -> Vec<Sx> {
  let mut out = vec![form("plan", vec![sym(manifest.version.to_string())])];
  for (package, version) in &manifest.frameworks {
    out.push(form("framework", vec![sym(package.clone()), sym(version.clone())]));
  }
  for (module, keys) in &manifest.reads {
    let mut terms = vec![sym(module.clone())];
    terms.extend(keys.iter().map(|key| Sx::Str(key.clone())));
    out.push(form("reads", terms));
  }
  for route in &manifest.routes {
    out.push(form("route", vec![sym(route.pattern.clone()), node_to_sx(&route.plan)]));
  }
  for route in &manifest.intercepts {
    out.push(form("intercept", vec![sym(route.pattern.clone()), node_to_sx(&route.plan)]));
  }
  if let Some(node) = &manifest.not_found {
    out.push(form("not-found", vec![node_to_sx(node)]));
  }
  if let Some(body) = &manifest.middleware {
    out.push(form("middleware", body.iter().map(stmt_to_sx).collect()));
  }
  if let Some(body) = &manifest.theme {
    out.push(form("theme", body.iter().map(stmt_to_sx).collect()));
  }
  for entry in &manifest.themes {
    let mut rest = vec![sym(entry.module.clone()), Sx::Str(entry.name.clone())];
    if entry.force {
      rest.push(sym("force".to_owned()));
    }
    out.push(form("theme-of", rest));
  }
  out.extend(manifest.sources.iter().map(source_to_sx));
  out.extend(manifest.actions.iter().map(action_to_sx));
  out.extend(manifest.handlers.iter().map(handler_to_sx));
  for (name, expr) in &manifest.consts {
    out.push(form("const", vec![sym(name.clone()), expr_to_sx(expr)]));
  }
  out.extend(manifest.components.iter().map(component_to_sx));
  out.extend(manifest.derives.iter().map(derive_to_sx));
  for entry in &manifest.heads {
    let mut rest = vec![sym(entry.module.clone())];
    rest.extend(entry.head.iter().map(head_row_to_sx));
    out.push(form("module-head", rest));
  }
  for entry in &manifest.sheets {
    let mut rest = vec![sym(entry.module.clone())];
    rest.extend(entry.sheets.iter().map(|sheet| Sx::Str(sheet.clone())));
    out.push(form("module-sheets", rest));
  }
  for entry in &manifest.images {
    let mut rest = vec![sym(entry.pattern.clone()), sym(entry.module.clone())];
    rest.extend(opt_form("source", &entry.source));
    rest.push(form("size", vec![sym(entry.width.to_string()), sym(entry.height.to_string())]));
    rest.push(form("type", vec![sym(entry.content_type.clone())]));
    rest.push(form("page", vec![sym(entry.page.clone()), sym(entry.card.clone()), sym(entry.hash.clone())]));
    if let Some(alt) = &entry.alt {
      rest.push(form("alt", vec![Sx::Str(alt.clone())]));
    }
    rest.extend(body_form("images", &entry.images));
    out.push(form("image", rest));
  }
  for entry in &manifest.clients {
    let mut rest = vec![sym(entry.module.clone()), Sx::Str(entry.at.clone()), Sx::Str(entry.message.clone())];
    if let Some(hint) = &entry.hint {
      rest.push(Sx::Str(hint.clone()));
    }
    out.push(form("client", rest));
  }
  for id in &manifest.functions {
    let mut rest = vec![sym(id.module.clone()), sym(id.path.clone()), sym(format!("{:016x}", id.fingerprint))];
    if let Some(entry) = manifest.cached.iter().find(|entry| entry.id == *id) {
      rest.push(cache_to_sx(&entry.policy));
    }
    out.push(form("function", rest));
  }
  for entry in &manifest.cached_components {
    out.push(form("cached-component", vec![sym(entry.module.clone()), cache_to_sx(&entry.policy)]));
  }
  out
}

/// `(cache (ttl 5m) (stale 1m) (scope shared) (tags "a" "b"))`, `stale` and `tags` only when the policy has them.
fn cache_to_sx(policy: &snapfire_fsr_runtime::CachePolicy) -> Sx {
  let mut rest = vec![form("ttl", vec![sym(duration_text(policy.ttl()))])];
  if let Some(stale) = policy.stale() {
    rest.push(form("stale", vec![sym(duration_text(stale))]));
  }
  rest.push(form("scope", vec![sym(policy.scope().as_str())]));
  if !policy.tags().is_empty() {
    rest.push(form("tags", policy.tags().iter().map(|tag| Sx::Str(tag.clone())).collect()));
  }
  form("cache", rest)
}

/// The spelling `parse_duration` reads back: the largest unit that divides it.
fn duration_text(duration: std::time::Duration) -> String {
  if duration.subsec_nanos() != 0 || duration.as_secs() == 0 {
    return format!("{}ms", duration.as_millis());
  }
  let seconds = duration.as_secs();
  match seconds {
    s if s % 86_400 == 0 => format!("{}d", s / 86_400),
    s if s % 3600 == 0 => format!("{}h", s / 3600),
    s if s % 60 == 0 => format!("{}m", s / 60),
    s => format!("{s}s"),
  }
}

fn cache_from_sx(items: &[Sx]) -> Res<snapfire_fsr_runtime::CachePolicy> {
  let shape = || err("a cache is `(cache (ttl <duration>) (stale <duration>)? (scope private|shared|subject) (tags \"tag\" ...)?)`");
  let mut ttl = None;
  let mut stale = None;
  let mut scope = None;
  let mut tags = Vec::new();
  for (head, values) in sections(items, 1)? {
    match (head.as_str(), values.as_slice()) {
      ("ttl", [value]) => ttl = Some(as_sym(value)?),
      ("stale", [value]) => stale = Some(as_sym(value)?),
      ("scope", [value]) => {
        scope = Some(match as_sym(value)?.as_str() {
          "private" => snapfire_fsr_runtime::CacheScope::Private,
          "shared" => snapfire_fsr_runtime::CacheScope::Shared,
          "subject" => snapfire_fsr_runtime::CacheScope::Subject,
          _ => return Err(shape()),
        })
      }
      ("tags", values) => tags = values.iter().map(as_sym).collect::<Res<Vec<String>>>()?,
      _ => return Err(shape()),
    }
  }
  let (Some(ttl), Some(scope)) = (ttl, scope) else { return Err(shape()) };
  snapfire_fsr_runtime::CachePolicy::parse(&ttl, stale.as_deref(), tags, scope).map_err(|e| err(format!("a cache: {e}")))
}

fn component_to_sx(entry: &ComponentEntry) -> Sx {
  let mut rest = vec![sym(entry.module.clone())];
  rest.extend(component_sections(&entry.body));
  rest.extend(entry.head.iter().map(head_row_to_sx));
  form("component", rest)
}

fn head_row_to_sx(row: &HeadRow) -> Sx {
  let mut terms = vec![sym(row.tag.clone())];
  for (name, value) in &row.attrs {
    terms.push(Sx::Str(name.clone()));
    terms.push(Sx::Str(value.clone()));
  }
  form("head", terms)
}

fn head_row_from_sx(row: &Sx) -> Res<HeadRow> {
  let terms = as_list(row)?;
  if head_of(row)? != "head" || terms.len() < 2 || terms.len() % 2 != 0 {
    return Err(err("a head row is `(head tag \"name\" \"value\" ...)`"));
  }
  let tag = as_sym(&terms[1])?;
  let attrs = terms[2..].chunks(2).map(|pair| Ok((as_sym(&pair[0])?, as_sym(&pair[1])?))).collect::<Result<Vec<_>, _>>()?;
  Ok(HeadRow { tag, attrs })
}

fn derive_to_sx(entry: &DeriveEntry) -> Sx {
  let mut sources = vec![sym("sources".to_owned())];
  sources.extend(entry.sources.iter().map(|key| Sx::Str(key.clone())));
  let mut rest = vec![Sx::Str(entry.key.clone()), Sx::List(sources)];
  match &entry.body {
    Some(body) => rest.push(expr_to_sx(body)),
    None => rest.push(form("browser", vec![Sx::Str(entry.at.clone().unwrap_or_default()), Sx::Str(entry.why.clone().unwrap_or_default())])),
  }
  form("derive", rest)
}

/// The sections a source row can carry, each one export of its loader module.
pub const SOURCE_SECTIONS: [&str; 5] = ["body", "meta", "store", "defaults", "paths"];

/// Why a row or one section of a source row cannot be printed alone.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ViewError {
  #[error("no row is named `{id}`")]
  Unknown { id: String },
  #[error("`{id}` has one body and no sections")]
  OneBody { id: String },
  #[error("a source's sections are body, meta, store, defaults and paths, not `{section}`")]
  NoSuchSection { section: String },
  #[error("`{id}` has no `{section}` section; it carries {present}")]
  Absent { id: String, section: String, present: String },
}

/// A `(component module section ...)` form's items, the leading symbol
/// included. `version` is the plan's, which decides the owner of a component
/// that names none.
fn component_from_items(items: Vec<Sx>, version: u32) -> Res<ComponentEntry> {
  if items.len() < 2 {
    return Err(err("a component needs a module id"));
  }
  let mut items = items.into_iter().skip(1);
  let module = items.next().expect("checked above");
  let (heads, mut sections): (Vec<Sx>, Vec<Sx>) = items.partition(|s| head_of(s).ok().as_deref() == Some("head"));
  let named = sections.iter().any(|s| matches!(head_of(s).ok().as_deref(), Some("owner" | "static" | "tree" | "vue")));
  if !named && version < crate::OWNERS_NAMED {
    sections.push(form("owner", vec![sym("react".to_owned())]));
  }
  let head = read_all(&heads, head_row_from_sx)?;
  Ok(ComponentEntry { module: as_sym(&module)?, body: component_from_sections(sections)?, head })
}

pub fn manifest_from_sx(forms: &[Sx]) -> Res<Manifest> {
  manifest_from_forms(forms.iter().cloned().map(Ok))
}

/// [`manifest_from_sx`] over forms as a reader yields them. Each form is
/// turned into its row and dropped before the next is read.
pub fn manifest_from_forms(forms: impl IntoIterator<Item = Res<Sx>>) -> Res<Manifest> {
  let mut manifest = Manifest {
    version: 0,
    routes: Vec::new(),
    sources: Vec::new(),
    actions: Vec::new(),
    components: Vec::new(),
    clients: Vec::new(),
    consts: Consts::new(),
    not_found: None,
    handlers: Vec::new(),
    middleware: None,
    intercepts: Vec::new(),
    frameworks: Default::default(),
    reads: Default::default(),
    derives: Vec::new(),
    heads: Vec::new(),
    sheets: Vec::new(),
    images: Vec::new(),
    theme: None,
    themes: Vec::new(),
    functions: Vec::new(),
    cached: Vec::new(),
    cached_components: Vec::new(),
  };
  let mut versioned = false;
  for sx in forms {
    let sx = sx?;
    if head_of(&sx)? == "component" {
      let Sx::List(items) = sx else { unreachable!("head_of accepts only a list") };
      manifest.components.push(component_from_items(items, manifest.version)?);
      continue;
    }
    let sx = &sx;
    let items = as_list(sx)?;
    match head_of(sx)?.as_str() {
      "plan" => {
        manifest.version = one_of(&items[1..], "plan")?
          .parse()
          .map_err(|_| err("a plan version is a number"))?;
        versioned = true;
      }
      "framework" => {
        if items.len() != 3 {
          return Err(err("a framework is `(framework package version)`"));
        }
        manifest.frameworks.insert(as_sym(&items[1])?, as_sym(&items[2])?);
      }
      "reads" => {
        if items.len() < 2 {
          return Err(err("reads are `(reads module key ...)`"));
        }
        manifest.reads.insert(as_sym(&items[1])?, read_all(&items[2..], as_sym)?);
      }
      "route" | "intercept" => {
        if items.len() != 3 {
          return Err(err("a route is `(route pattern node)`"));
        }
        let entry = RouteEntry { pattern: as_sym(&items[1])?, plan: node_from_sx(&items[2])? };
        if head_of(sx)? == "route" {
          manifest.routes.push(entry);
        } else {
          manifest.intercepts.push(entry);
        }
      }
      "not-found" => {
        if items.len() != 2 {
          return Err(err("`not-found` takes one node"));
        }
        manifest.not_found = Some(node_from_sx(&items[1])?);
      }
      "middleware" => manifest.middleware = Some(body_of(&items[1..])?),
      "theme" => manifest.theme = Some(body_of(&items[1..])?),
      "theme-of" => {
        let force = match items.get(3) {
          None => false,
          Some(Sx::Sym(term)) if term == "force" && items.len() == 4 => true,
          _ => return Err(err("a theme row is `(theme-of module \"name\")` or ends in `force`")),
        };
        if items.len() < 3 {
          return Err(err("a theme row is `(theme-of module \"name\")` or ends in `force`"));
        }
        manifest.themes.push(crate::ThemeEntry { module: as_sym(&items[1])?, name: as_sym(&items[2])?, force });
      }
      "source" => manifest.sources.push(source_from_sx(items)?),
      "action" => manifest.actions.push(action_from_sx(items)?),
      "handler" => manifest.handlers.push(handler_from_sx(items)?),
      "const" => {
        if items.len() != 3 {
          return Err(err("a const is `(const name expr)`"));
        }
        manifest.consts.insert(as_sym(&items[1])?, expr_from_sx(&items[2])?);
      }
      "derive" => {
        if items.len() != 4 {
          return Err(err("a derive is `(derive \"key\" (sources \"key\" ...) expr)` or ends in `(browser \"at\" \"why\")`"));
        }
        let sources = as_list(&items[2])?;
        if head_of(&items[2])? != "sources" {
          return Err(err("a derive's second term is `(sources \"key\" ...)`"));
        }
        let sources = read_all(&sources[1..], as_sym)?;
        let (body, at, why) = match head_of(&items[3]).ok().as_deref() {
          Some("browser") => {
            let terms = as_list(&items[3])?;
            if terms.len() != 3 {
              return Err(err("a derive the build did not lower ends in `(browser \"at\" \"why\")`"));
            }
            (None, Some(as_sym(&terms[1])?), Some(as_sym(&terms[2])?))
          }
          _ => (Some(expr_from_sx(&items[3])?), None, None),
        };
        manifest.derives.push(crate::DeriveEntry { key: as_sym(&items[1])?, sources, body, at, why });
      }
      "module-head" => {
        if items.len() < 3 {
          return Err(err("a module head is `(module-head module (head ...) ...)`"));
        }
        manifest.heads.push(crate::ModuleHead { module: as_sym(&items[1])?, head: read_all(&items[2..], head_row_from_sx)? });
      }
      "module-sheets" => {
        if items.len() < 3 {
          return Err(err("a module's sheets are `(module-sheets module \"path\" ...)`"));
        }
        manifest.sheets.push(crate::ModuleSheets { module: as_sym(&items[1])?, sheets: read_all(&items[2..], as_sym)? });
      }
      "image" => {
        if items.len() < 3 {
          return Err(err("an image is `(image pattern module (source id) (size w h) (type mime))`"));
        }
        let mut entry = crate::ImageEntry { pattern: as_sym(&items[1])?, module: as_sym(&items[2])?, source: None, width: 0, height: 0, content_type: String::new(), page: String::new(), card: String::new(), hash: String::new(), alt: None, images: None };
        for (name, values) in sections(items, 3)? {
          match (name.as_str(), values.as_slice()) {
            ("source", [id]) => entry.source = Some(as_sym(id)?),
            ("size", [w, h]) => {
              let side = |sx: &Sx| as_sym(sx).and_then(|v| v.parse::<u32>().map_err(|_| err(format!("`{v}` is not an image side"))));
              entry.width = side(w)?;
              entry.height = side(h)?;
            }
            ("type", [mime]) => entry.content_type = as_sym(mime)?,
            ("page", [module, card, hash]) => {
              entry.page = as_sym(module)?;
              entry.card = as_sym(card)?;
              entry.hash = as_sym(hash)?;
            }
            ("alt", [alt]) => entry.alt = Some(as_sym(alt)?),
            ("images", body) => entry.images = Some(read_all(body, snapfire_fsr_ir::sexpr::stmt_from_sx)?),
            (other, _) => return Err(err(format!("`{other}` is not a section of an image"))),
          }
        }
        if entry.width == 0 || entry.height == 0 || entry.content_type.is_empty() {
          return Err(err("an image needs its size and its type"));
        }
        manifest.images.push(entry);
      }
      "client" => {
        if !(4..=5).contains(&items.len()) {
          return Err(err("a client is `(client module \"at\" \"message\")` with an optional hint"));
        }
        manifest.clients.push(ClientEntry {
          module: as_sym(&items[1])?,
          at: as_sym(&items[2])?,
          message: as_sym(&items[3])?,
          hint: items.get(4).map(as_sym).transpose()?,
        });
      }
      "function" => {
        let shape = || err("a function is `(function module path fingerprint)`, the fingerprint sixteen hex digits, with a `(cache ...)` section after it for a cached one");
        let (module, path, fingerprint, cache) = match items {
          [_, module, path, fingerprint] => (module, path, fingerprint, None),
          [_, module, path, fingerprint, cache] if head_of(cache).is_ok_and(|head| head == "cache") => (module, path, fingerprint, Some(cache)),
          _ => return Err(shape()),
        };
        let fingerprint = as_sym(fingerprint)?;
        if fingerprint.len() != 16 || !fingerprint.bytes().all(|b| b.is_ascii_hexdigit()) {
          return Err(shape());
        }
        let fingerprint = u64::from_str_radix(&fingerprint, 16).map_err(|_| shape())?;
        let id = snapfire_fsr_core::FunctionId::new(as_sym(module)?, as_sym(path)?, fingerprint);
        if let Some(cache) = cache {
          manifest.cached.push(crate::CachedFunction::new(id.clone(), cache_from_sx(as_list(cache)?)?));
        }
        manifest.functions.push(id);
      }
      "cached-component" => {
        let [_, module, cache] = items else { return Err(err("a cached component is `(cached-component module (cache ...))`")) };
        if head_of(cache)? != "cache" {
          return Err(err("a cached component is `(cached-component module (cache ...))`"));
        }
        manifest.cached_components.push(crate::CachedComponent::new(as_sym(module)?, cache_from_sx(as_list(cache)?)?));
      }
      other => return Err(err(format!("`{other}` is not a plan form"))),
    }
  }
  if !versioned {
    return Err(err("the plan file has no `(plan <version>)` line"));
  }
  Ok(manifest)
}

impl Manifest {
  /// One row as `plan.sexp` writes it: a source, action or handler by its id,
  /// a component by its module id or a derive by its key. `section` names one
  /// export of a source row and prints that section alone.
  pub fn view(&self, id: &str, section: Option<&str>) -> Result<String, ViewError> {
    let unknown = || ViewError::Unknown { id: id.to_owned() };
    if let Some(row) = self.sources.iter().find(|row| row.id == id) {
      let Some(section) = section else { return Ok(print(&[source_to_sx(row)])) };
      if !SOURCE_SECTIONS.contains(&section) {
        return Err(ViewError::NoSuchSection { section: section.to_owned() });
      }
      let body = match section {
        "body" => &row.body,
        "meta" => &row.meta,
        "store" => &row.store,
        "defaults" => &row.defaults,
        _ => &row.paths,
      };
      return match body_form(section, body) {
        Some(sx) => Ok(print(&[sx])),
        None => {
          let present: Vec<&str> = SOURCE_SECTIONS
            .iter()
            .zip([&row.body, &row.meta, &row.store, &row.defaults, &row.paths])
            .filter(|(_, body)| body.is_some())
            .map(|(name, _)| *name)
            .collect();
          let present = if present.is_empty() { "no sections".to_owned() } else { present.join(", ") };
          Err(ViewError::Absent { id: id.to_owned(), section: section.to_owned(), present })
        }
      };
    }
    let sx = if let Some(row) = self.actions.iter().find(|row| row.id == id) {
      action_to_sx(row)
    } else if let Some(row) = self.handlers.iter().find(|row| row.id == id) {
      handler_to_sx(row)
    } else if let Some(row) = self.components.iter().find(|row| row.module == id) {
      component_to_sx(row)
    } else if let Some(row) = self.derives.iter().find(|row| row.key == id) {
      derive_to_sx(row)
    } else {
      return Err(unknown());
    };
    if section.is_some() {
      return Err(ViewError::OneBody { id: id.to_owned() });
    }
    Ok(print(&[sx]))
  }

  /// Every id [`Manifest::view`] answers, in file order.
  pub fn row_ids(&self) -> Vec<String> {
    let mut ids: Vec<String> = self.sources.iter().map(|row| row.id.clone()).collect();
    ids.extend(self.actions.iter().map(|row| row.id.clone()));
    ids.extend(self.handlers.iter().map(|row| row.id.clone()));
    ids.extend(self.components.iter().map(|row| row.module.clone()));
    ids.extend(self.derives.iter().map(|row| row.key.clone()));
    ids
  }

  /// Reads a plan file.
  pub fn from_text(source: &str) -> Result<Self, crate::PlanError> {
    Self::from_sexpr(source)
  }

  /// The manifest as the text of a `plan.sexp`.
  pub fn to_sexpr(&self) -> String {
    print(&manifest_to_sx(self))
  }

  /// Reads a `plan.sexp`. A file outside the versions this build reads, a
  /// newer build's among them, is refused rather than half read.
  pub fn from_sexpr(source: &str) -> Result<Self, crate::PlanError> {
    let manifest = manifest_from_forms(forms(source)).map_err(|e| crate::PlanError::Malformed(e.to_string()))?;
    if !(OLDEST_READABLE..=FORMAT_VERSION).contains(&manifest.version) {
      return Err(crate::PlanError::Version { found: manifest.version });
    }
    for row in &manifest.sources {
      if row.owner == RowOwner::Lowered && row.body.is_none() {
        return Err(crate::PlanError::NoBody { id: row.id.clone() });
      }
    }
    for row in &manifest.actions {
      if row.owner == RowOwner::Lowered && row.body.is_none() {
        return Err(crate::PlanError::NoBody { id: row.id.clone() });
      }
    }
    Ok(manifest)
  }
}
