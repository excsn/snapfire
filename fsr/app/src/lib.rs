//! Binds a plan file to the implementations that answer it. An application
//! supplies as much or as little as it wants: nothing and the file decides
//! everything; or a registration per name it wants to own in Rust.

pub mod plan;
pub mod reach;
pub mod routes;

use std::future::Future;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use snapfire_fsr_core::{Data, ModuleId, Params, PlanNode};
use snapfire_fsr_ir::{body_visit, Component, Expr, Extensions, Interpreter, IrAction, IrEvaluator, IrMeta, IrPaths, IrSource, IrStore, Tmpl};
use snapfire_fsr_runtime::store::Derived;
use snapfire_fsr_runtime::{
  ActionError, ActionHandler, ActionRegistry, DataSource, DataSources, Evaluator, Evaluators,
  HandlerMatch, HandlerMatcher, HostProp, LoadCache, LoadError, Matcher, Metadata, NodeCache, PathMatcher, Paths, Reads, RequestCtx, Runtime, Seeds, Static, SubtreeReads, TableResolver, subtree_shape,
};
use snapfire_fsr_service::{Contract, Services, Type};

pub use plan::{IntoPlan, Plan};
pub use routes::Routes;
pub use snapfire_fsr_core::ext::{self, Ambient, Catalogs, Fail, FailureKind, Reach};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum BindError {
  #[error(transparent)]
  Plan(#[from] snapfire_fsr_plan::PlanError),
  #[error("`{function}` is `cached` and reads {reads}, which no memo key can carry; take the read out of the function or drop `cached`")]
  Uncacheable { function: String, reads: String },
  #[error("`{module}` is `cached` with `scope: \"shared\"` and its render reads {reads}, so one render cannot serve everyone; take the read out or drop the scope")]
  UnsharedComponent { module: String, reads: String },
  #[error("the generated image at `{0}` cannot be routed: {1}")]
  Image(String, String),
  #[error("`{0}` is claimed by the plan file and by Rust; mark the Rust one as an override")]
  Claimed(String),
  #[error("action `{0}` is lowered by the plan file and bound in Rust; mark the Rust one as an override")]
  ActionClaimed(String),
  #[error("action `{id}` is marked an override but the plan lowers no such action")]
  ActionOverridesNothing { id: String },
  #[error("`{pattern}` is not a route pattern: {message}")]
  Pattern { pattern: String, message: String },
  #[error("the plan names data source `{name}`, which nothing answers")]
  Unbound { name: String },
  #[error("`{name}` is marked an override but the plan names no such data source")]
  OverridesNothing { name: String },
  #[error("`{module}` is not a module id, which is `path#export`")]
  Module { module: String },
  #[error("the plan declares action `{id}`, which nothing answers")]
  UnboundAction { id: String },
  #[error("action `{id}` names input type `{input}` but the host holds no contract; pass one with `contract`")]
  NoContract { id: String, input: String },
  #[error("action `{id}` names input type `{input}`, which the contract does not define")]
  UnknownInput { id: String, input: String },
  #[error("`{owner}` calls extension `{name}`, which nothing registers; the standard library has no such member and no `extension(\"{name}\", ..)` was bound")]
  UnknownExtension { owner: String, name: String },
  #[error("native module `{declared}` is registered as `{registered}`, a name the build does not declare for it; register it with `native_module` or as `{declared}`")]
  NativeName { registered: String, declared: String },
  #[error("a module passed to `native_module` declares no name; `#[native]` gives one, or register it with `native(name, module)`")]
  NativeUnnamed,
  #[error("`{owner}` calls native module `{module}`, which nothing registers; register it with `native_module` (a test host registers a stand-in)")]
  UnknownNative { owner: String, module: String },
  #[error("`{owner}` calls `{method}` on native module `{module}`, which declares no such method")]
  UnknownNativeMethod { owner: String, module: String, method: String },
  #[error("`{owner}` calls `{module}.{method}` in a way the linked method no longer takes: {reason}; rebuild against the crate the binary links")]
  NativeCallMismatch { owner: String, module: String, method: String, reason: String },
  #[error("handler `{0}` is lowered by the plan file and bound in Rust; mark the Rust one as an override")]
  HandlerClaimed(String),
  #[error("handler `{0}` is marked an override but the plan lowers no such handler")]
  HandlerOverridesNothing(String),
  #[error("the plan declares handler `{0}`, which nothing answers")]
  UnboundHandler(String),
  #[error("the middleware is lowered by the plan file and bound in Rust; mark the Rust one as an override")]
  MiddlewareClaimed,
  #[error("the middleware is marked an override but the plan lowers none")]
  MiddlewareOverridesNothing,
  #[error("the plan names react@{version}, a React whose markup this fsr does not write")]
  React { version: String },
  #[error("the plan names vue@{version}, a Vue whose markup this fsr does not write")]
  Vue { version: String },
  #[error("the plan names svelte@{version}, a Svelte whose markup this fsr does not write")]
  Svelte { version: String },
  #[error("`{loader}` exports `paths`, which reads the request; a parameter set is decided with nothing of a request behind it")]
  PathsReadRequest { loader: String },
  #[error("`{loader}` exports `paths` but its route `{pattern}` has no parameter to enumerate")]
  PathsWithoutParameter { loader: String, pattern: String },
  #[error("`{loader}` exports `paths` but sits on no route")]
  PathsOffRoute { loader: String },
}

/// Who answers a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
  PlanFile,
  Lowered,
  Rust,
  RustOverride,
}

impl Owner {
  pub fn as_str(&self) -> &'static str {
    match self {
      Self::PlanFile => "plan file",
      Self::Lowered => "lowered",
      Self::Rust => "rust",
      Self::RustOverride => "rust override",
    }
  }
}

/// What the host bound, in the order a reader wants it. Printed at boot so a
/// binding system does not become a guessing game.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Report {
  pub routes: Vec<(String, Owner)>,
  pub sources: Vec<(String, Owner)>,
  pub actions: Vec<(String, Owner)>,
  /// `METHOD pattern` per handler.
  pub handlers: Vec<(String, Owner)>,
  pub middleware: Option<Owner>,
  /// The lowered sources, actions, handlers (as `METHOD pattern`) and `middleware` that run a compiled body. `None` when the host was handed no compiled bodies.
  pub compiled: Option<Vec<String>>,
  /// Patterns one render serves for every request; the host prerenders these.
  pub prerenderable: Vec<String>,
  /// Patterns one render serves for every anonymous request: their only
  /// request reads are the identity and calls that carry its token, so the
  /// host prerenders them and serves the file to visitors with no identity.
  pub prerenderable_anonymous: Vec<String>,
  /// Patterns with a parameter whose page loader's `paths` names the sets
  /// the host prerenders them for; each is also in one of the two lists above.
  pub paths: Vec<String>,
  /// Sources whose load a build can run once and a request can then skip.
  pub warmable: Vec<String>,
  /// Subtrees a build can render once and a request can then splice in, as
  /// the route's pattern and the subtree's root module.
  pub renderable: Vec<(String, String)>,
  /// Modules rendered on the server, by the lowered tree or by Rust.
  pub components: Vec<(String, Owner)>,
  /// Modules the build could not lower, so the browser renders them, each
  /// with the residue that decided it.
  pub clients: Vec<snapfire_fsr_plan::ClientEntry>,
  /// Islands a template renders, with the handlers each answers: `<module> <name>`.
  pub islands: Vec<String>,
  /// The scripts each lowered `meta` declares in its head, as the meta's
  /// name and the `src` when the build can read it as a string; `None` is a
  /// `src` computed at request time, whose origin the policy must name itself.
  pub scripts: Vec<(String, Option<String>)>,
  /// The literal `src` of every `video`, `audio`, `source` and `track` a
  /// lowered component writes, by module.
  pub media: Vec<(String, String)>,
  /// The player URL of every embed placeholder a lowered component writes, by module.
  pub embeds: Vec<(String, String)>,
  /// The literal `src` of every `img` a lowered component writes, by module.
  pub images: Vec<(String, String)>,
  /// The content of every `<style>` a lowered component writes, by module, as the server writes it; `None` for one whose content the render computes.
  pub styles: Vec<(String, Option<String>)>,

}

impl Report {
  /// Who answers `row` and, for a lowered row in a host handed compiled bodies, whether its body runs compiled or interpreted.
  fn runs(&self, row: &str, owner: Owner) -> String {
    match (&self.compiled, owner) {
      (Some(compiled), Owner::Lowered) if compiled.iter().any(|c| c == row) => format!("{}, compiled", owner.as_str()),
      (Some(_), Owner::Lowered) => format!("{}, interpreted", owner.as_str()),
      _ => owner.as_str().to_owned(),
    }
  }
}

impl std::fmt::Display for Report {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    for (i, (pattern, owner)) in self.routes.iter().enumerate() {
      let label = if i == 0 { "routes" } else { "" };
      writeln!(f, "{label:<9} {pattern:<22} {}", owner.as_str())?;
    }
    for (i, (source, owner)) in self.sources.iter().enumerate() {
      let label = if i == 0 { "sources" } else { "" };
      writeln!(f, "{label:<9} {source:<22} {}", self.runs(source, *owner))?;
    }
    for (i, (action, owner)) in self.actions.iter().enumerate() {
      let label = if i == 0 { "actions" } else { "" };
      writeln!(f, "{label:<9} {action:<22} {}", self.runs(action, *owner))?;
    }
    for (i, (handler, owner)) in self.handlers.iter().enumerate() {
      let label = if i == 0 { "handlers" } else { "" };
      writeln!(f, "{label:<9} {handler:<22} {}", self.runs(handler, *owner))?;
    }
    if let Some(owner) = &self.middleware {
      writeln!(f, "{:<9} {:<22} {}", "middleware", "middleware", self.runs("middleware", *owner))?;
    }
    for (i, (module, owner)) in self.components.iter().enumerate() {
      let label = if i == 0 { "rendered" } else { "" };
      writeln!(f, "{label:<9} {module:<22} {}", owner.as_str())?;
    }
    for (i, client) in self.clients.iter().enumerate() {
      let label = if i == 0 && self.components.is_empty() { "rendered" } else { "" };
      writeln!(f, "{label:<9} {:<22} {:<11} {}", client.module, "client", client.at)?;
    }
    let mut stated: Vec<(&str, &str)> = Vec::new();
    for client in &self.clients {
      if stated.contains(&(client.at.as_str(), client.message.as_str())) {
        continue;
      }
      let label = if stated.is_empty() { "client" } else { "" };
      stated.push((&client.at, &client.message));
      writeln!(f, "{label:<9} {:<22} {}", client.at, client.message)?;
      if let Some(hint) = &client.hint {
        writeln!(f, "{:<9} {hint}", "")?;
      }
    }
    for (i, island) in self.islands.iter().enumerate() {
      let label = if i == 0 { "islands" } else { "" };
      writeln!(f, "{label:<9} {island:<22} {}", Owner::Rust.as_str())?;
    }
    for (i, (meta, src)) in self.scripts.iter().enumerate() {
      let label = if i == 0 { "scripts" } else { "" };
      writeln!(f, "{label:<9} {meta:<22} {}", src.as_deref().unwrap_or("computed at request time; name its origin in [document.csp] script-src"))?;
    }
    Ok(())
  }
}

/// Everything a request needs, plus what the host bound to produce it.
#[non_exhaustive]
pub struct App {
  pub matcher: PathMatcher,
  pub resolver: TableResolver,
  /// Route handlers: a method and a pattern answered with a value.
  pub handlers: Handlers,
  /// The generated card images, each answered at its own URL.
  pub images: Images,
  /// Runs before every request that is not a static file, with the request
  /// line as its input.
  pub middleware: Option<Arc<dyn ActionHandler>>,
  /// Rendered with status 404 for a path the matcher does not match.
  pub not_found: Option<PlanNode>,
  /// The trees a soft navigation renders into a live layout's slot, by the
  /// pattern of the route they belong to.
  pub intercepts: Intercepts,
  /// The lowered components and their interpreter, for an island in server
  /// mode to step and render again; `None` when nothing was lowered.
  pub lowered: Option<Arc<IrEvaluator>>,
  /// Patterns whose every source is lowered and reads nothing of the request,
  /// so one render serves every request. A pattern with a parameter is here
  /// only when `paths` names its parameter sets.
  pub prerenderable: Vec<String>,
  /// Patterns whose only request reads are the identity, a page or layout's
  /// `identity` prop or a call through a client that carries the session's
  /// token: one anonymous render serves every anonymous request and a
  /// signed-in visitor is rendered live.
  pub prerenderable_anonymous: Vec<String>,
  /// By pattern: the parameter sets a route with a parameter is prerendered
  /// for, from its page loader's `paths`.
  pub paths: HashMap<String, Arc<dyn Paths>>,
  /// Every route's pattern, indexed by the entry the matcher answers with.
  pub patterns: Vec<String>,
  /// The subtrees a build can render ahead of any request, by the pattern of
  /// the route each sits on: the outermost fixed subtrees of every route that
  /// is not itself written as a document, each with a memo key and reading no
  /// store key a source outside it seeds.
  pub renderable: Vec<(String, PlanNode)>,
  /// Lowered sources reading nothing of the request beyond the identity, so
  /// one load answers every request (or every anonymous one). A build runs
  /// each once per locale and the memo answers from then on; which of the two
  /// a source is stays with the keyer, since only it composes the key.
  pub warmable: Vec<String>,
  pub runtime: Arc<Runtime>,
  pub services: Arc<Services>,
  /// The application's own Rust, by the name a body reaches it under as
  /// `ctx.native.<name>`.
  pub natives: Arc<snapfire_fsr_runtime::Natives>,
  /// What every request's `cached` functions read their answers from; unbound when the builder was given no store.
  pub memo: snapfire_fsr_runtime::FunctionMemo,
  pub actions: ActionRegistry,
  /// The handlers of every island a template renders, by module and name.
  pub islands: snapfire_fsr_runtime::IslandRegistry,
  /// The contract the plan's type names resolve through.
  pub contract: Option<Arc<Contract>>,
  /// Each lowered action's or handler's declared input type, by its id.
  pub declared_inputs: HashMap<String, String>,
  pub report: Report,
  /// What a lowered body runs on: the plan's constants, extensions and
  /// catalogs, every mounted site's included.
  interpreter: Interpreter,
  /// The compiled bodies the builder was handed, for a body bound after the build.
  bodies: Vec<&'static snapfire_fsr_ir::native::Native>,
}

impl std::fmt::Debug for App {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("App")
      .field("routes", &self.report.routes.len())
      .field("sources", &self.report.sources.len())
      .field("actions", &self.report.actions.len())
      .finish()
  }
}

/// The intercept plans from the plan file: one per `page.<slot>.tsx`, matched
/// on the route's pattern, in file order under it.
#[derive(Default)]
pub struct Intercepts {
  matcher: PathMatcher,
  plans: HashMap<snapfire_fsr_runtime::EntryId, Vec<PlanNode>>,
}

impl Intercepts {
  /// Every intercept plan, in no particular order.
  pub fn all(&self) -> impl Iterator<Item = &PlanNode> {
    self.plans.values().flatten()
  }

  /// Every intercept of the route `path` matches, with the matched params.
  pub fn plans_for(&self, path: &str) -> Option<(Vec<PlanNode>, Params)> {
    let matched = self.matcher.match_path(path)?;
    let plans = self.plans.get(&matched.entry)?.clone();
    Some((plans, matched.params))
  }
}

/// The handlers a host dispatches: one router per method resolving to an id,
/// and the handler behind each id.
#[derive(Default)]
pub struct Handlers {
  matcher: HandlerMatcher,
  registry: ActionRegistry,
}

impl Handlers {
  pub fn match_request(&self, method: &str, path: &str) -> Option<HandlerMatch> {
    self.matcher.match_request(method, path)
  }

  pub fn allowed(&self, path: &str) -> Vec<String> {
    self.matcher.allowed(path)
  }

  pub fn dispatch(&self, id: &str, ctx: RequestCtx, input: snapfire_fsr_core::Value) -> futures_util::future::BoxFuture<'static, Result<snapfire_fsr_core::Value, ActionError>> {
    self.registry.dispatch(id, ctx, input)
  }

  pub fn ids(&self) -> Vec<String> {
    self.registry.ids()
  }

  pub fn is_empty(&self) -> bool {
    self.matcher.is_empty()
  }
}

/// The generated card images a host answers, matched by URL.
#[derive(Default)]
pub struct Images {
  matcher: PathMatcher,
  under_catch_all: Vec<CatchAllImage>,
  entries: Vec<snapfire_fsr_plan::ImageEntry>,
  /// Each entry's lowered `images` body, by the entry's index.
  listings: Vec<Option<snapfire_fsr_ir::PreparedBody>>,
}

/// An image under a catch-all page. matchit allows nothing after `{*name}`,
/// so the page's own pattern is matched once the image's tail is off the path.
struct CatchAllImage {
  page: PathMatcher,
  /// `/opengraph-image.png`, or `/opengraph-image` when the module lists its images.
  tail: String,
  listed: bool,
  entry: snapfire_fsr_runtime::EntryId,
}

impl CatchAllImage {
  fn match_path(&self, path: &str) -> Option<Params> {
    let (head, id) = match self.listed {
      false => (path, None),
      true => path.rsplit_once('/').filter(|(_, id)| !id.is_empty()).map(|(head, id)| (head, Some(id)))?,
    };
    let mut found = self.page.match_path(head.strip_suffix(self.tail.as_str())?)?;
    if let Some(id) = id {
      found.params.insert(snapfire_fsr_plan::IMAGE_PARAM.to_owned(), id.to_owned());
    }
    Some(found.params)
  }
}

impl Images {
  fn new(rows: Vec<(snapfire_fsr_plan::ImageEntry, Option<snapfire_fsr_ir::PreparedBody>)>) -> Result<Self, BindError> {
    let (entries, listings): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
    let mut matcher = PathMatcher::new();
    let mut under_catch_all = Vec::new();
    let listed_tail = format!("/{{{}}}", snapfire_fsr_plan::IMAGE_PARAM);
    for (i, entry) in entries.iter().enumerate() {
      let id = snapfire_fsr_runtime::EntryId(i as u32);
      let Some((page, tail)) = snapfire_fsr_core::pattern::after_rest(&entry.pattern) else {
        matcher.insert(&entry.pattern, id).map_err(|e| BindError::Image(entry.pattern.clone(), e.to_string()))?;
        continue;
      };
      let (tail, listed) = match tail.strip_suffix(listed_tail.as_str()) {
        Some(tail) => (tail, true),
        None => (tail, false),
      };
      if snapfire_fsr_core::pattern::has_params(tail) {
        return Err(BindError::Image(entry.pattern.clone(), "a parameter after a catch-all is not routed".to_owned()));
      }
      let mut page_matcher = PathMatcher::new();
      page_matcher.insert(page, id).map_err(|e| BindError::Image(entry.pattern.clone(), e.to_string()))?;
      under_catch_all.push(CatchAllImage { page: page_matcher, tail: tail.to_owned(), listed, entry: id });
    }
    Ok(Self { matcher, under_catch_all, entries, listings })
  }

  /// The image `path` names, with the page's params.
  pub fn match_path(&self, path: &str) -> Option<(&snapfire_fsr_plan::ImageEntry, Params)> {
    if let Some(found) = self.matcher.match_path(path) {
      return Some((self.entries.get(found.entry.0 as usize)?, found.params));
    }
    self.under_catch_all.iter().find_map(|image| Some((self.entries.get(image.entry.0 as usize)?, image.match_path(path)?)))
  }

  pub fn entries(&self) -> &[snapfire_fsr_plan::ImageEntry] {
    &self.entries
  }

  /// The lowered `images` body of the entry answering `pattern`, when its module lists its images.
  pub fn listing(&self, pattern: &str) -> Option<&snapfire_fsr_ir::PreparedBody> {
    let at = self.entries.iter().position(|entry| entry.pattern == pattern)?;
    self.listings.get(at)?.as_ref()
  }

  pub fn is_empty(&self) -> bool {
    self.entries.is_empty()
  }
}

/// One image a card module's `images` lists.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct ListedImage {
  pub id: String,
  pub alt: Option<String>,
  pub width: u32,
  pub height: u32,
  pub content_type: String,
}

/// The images `listing`, `entry`'s `images` body, returns for `ctx`, each with the
/// entry's size, type and alt where it names none of its own.
pub async fn listed_images(interpreter: &Interpreter, entry: &snapfire_fsr_plan::ImageEntry, listing: Option<&snapfire_fsr_ir::PreparedBody>, ctx: &RequestCtx) -> Result<Vec<ListedImage>, String> {
  let Some(body) = listing else { return Ok(Vec::new()) };
  let outcome = body.run(interpreter, ctx, None).await.map_err(|fail| fail.message)?;
  let snapfire_fsr_core::Value::Seq(items) = &outcome.value else {
    return Err("`images` must return a list".to_owned());
  };
  let text = |v: Option<&snapfire_fsr_core::Value>| match v {
    Some(snapfire_fsr_core::Value::Str(s)) => Some(s.to_string()),
    Some(snapfire_fsr_core::Value::Int(n)) => Some(n.to_string()),
    Some(snapfire_fsr_core::Value::F64(f)) if f.fract() == 0.0 => Some(format!("{f}")),
    _ => None,
  };
  let side = |v: Option<&snapfire_fsr_core::Value>| match v {
    Some(snapfire_fsr_core::Value::Int(n)) => u32::try_from(*n).ok(),
    Some(snapfire_fsr_core::Value::F64(f)) if *f >= 1.0 && f.fract() == 0.0 => Some(*f as u32),
    _ => None,
  };
  let mut out = Vec::with_capacity(items.len());
  for item in items.iter() {
    let snapfire_fsr_core::Value::Map(fields) = item else {
      return Err("each entry of `images` is an object with an `id`".to_owned());
    };
    let id = text(fields.get("id")).filter(|id| !id.is_empty() && !id.contains('/')).ok_or("each entry of `images` has an `id`, a string or a number with no `/`")?;
    let (width, height) = match fields.get("size") {
      Some(snapfire_fsr_core::Value::Map(size)) => (side(size.get("width")).ok_or("`size.width` is a whole number")?, side(size.get("height")).ok_or("`size.height` is a whole number")?),
      _ => (entry.width, entry.height),
    };
    let content_type = match text(fields.get("contentType")) {
      Some(t) if t == "image/png" || t == "image/jpeg" => t,
      Some(t) => return Err(format!("`contentType` is `{t}`; a generated image is `image/png` or `image/jpeg`")),
      None => entry.content_type.clone(),
    };
    out.push(ListedImage { id, alt: text(fields.get("alt")).or_else(|| entry.alt.clone()), width, height, content_type });
  }
  Ok(out)
}

/// The head rows of a card module's listed images, one group per image.
struct ListedImages {
  entry: snapfire_fsr_plan::ImageEntry,
  listing: snapfire_fsr_ir::PreparedBody,
  interpreter: Interpreter,
}

impl snapfire_fsr_runtime::HeadRows for ListedImages {
  fn rows(&self, ctx: &RequestCtx) -> futures_util::future::BoxFuture<'static, Result<(String, Vec<snapfire_fsr_runtime::HeadEl>), LoadError>> {
    let entry = self.entry.clone();
    let listing = self.listing.clone();
    let interpreter = self.interpreter.clone();
    let ctx = ctx.clone();
    Box::pin(async move {
      let listed = listed_images(&interpreter, &entry, Some(&listing), &ctx).await.map_err(|message| LoadError::new(entry.module.clone(), message))?;
      let (key, field, stem) = if entry.card == "twitter" { ("name", "twitter:image", "twitter-image") } else { ("property", "og:image", "opengraph-image") };
      let path = ctx.path.trim_end_matches('/');
      let row = |name: String, content: String| snapfire_fsr_runtime::HeadEl::new("meta".to_owned(), vec![(key.to_owned(), name), ("content".to_owned(), content)], None);
      let mut rows = Vec::new();
      for image in listed {
        rows.push(row(field.to_owned(), format!("{path}/{stem}/{}?v={}", image.id, entry.hash)));
        rows.push(row(format!("{field}:width"), image.width.to_string()));
        rows.push(row(format!("{field}:height"), image.height.to_string()));
        rows.push(row(format!("{field}:type"), image.content_type));
        if let Some(alt) = image.alt {
          rows.push(row(format!("{field}:alt"), alt));
        }
      }
      Ok((field.to_owned(), rows))
    })
  }
}

struct FnHandler<F>(F);

impl<F, Fut> ActionHandler for FnHandler<F>
where
  F: Fn(RequestCtx, snapfire_fsr_core::Value) -> Fut + Send + Sync,
  Fut: std::future::Future<Output = Result<snapfire_fsr_core::Value, ActionError>> + Send + 'static,
{
  fn call(&self, ctx: RequestCtx, input: snapfire_fsr_core::Value) -> futures_util::future::BoxFuture<'static, Result<snapfire_fsr_core::Value, ActionError>> {
    Box::pin((self.0)(ctx, input))
  }
}

/// `METHOD pattern`, the name a handler is reported and overridden by.
fn handler_key(method: &str, pattern: &str) -> String {
  format!("{} {pattern}", method.to_ascii_uppercase())
}

pub struct AppBuilder {
  /// Registers no evaluator for the lowered components, so every one of them
  /// falls to `NullEvaluator` and the browser owns the whole render. Loaders,
  /// actions, metadata and the store still run in Rust.
  /// The application's own Rust, registered by name.
  natives: snapfire_fsr_runtime::Natives,
  unnamed_native: bool,
  islands: snapfire_fsr_runtime::IslandRegistry,
  routes: Routes,
  lowered_middleware: Option<snapfire_fsr_ir::PreparedBody>,
  rust_middleware: Option<(Arc<dyn ActionHandler>, Owner)>,
  declared_handlers: Vec<(String, String, String)>,
  lowered_handlers: Vec<(String, String, String, Option<String>, snapfire_fsr_ir::PreparedBody)>,
  rust_handlers: Vec<(String, String, Arc<dyn ActionHandler>, Owner)>,
  declared_actions: Vec<String>,
  lowered_sources: Vec<(String, snapfire_fsr_ir::PreparedBody)>,
  /// By source id: the loader module's `meta` body.
  lowered_metas: Vec<(String, snapfire_fsr_ir::PreparedBody)>,
  /// By source id: metadata a Rust host describes a segment with.
  rust_metas: Vec<(String, Arc<dyn Metadata>)>,
  lowered_stores: Vec<(String, Option<snapfire_fsr_ir::PreparedBody>, Option<snapfire_fsr_ir::PreparedBody>, Option<Vec<String>>)>,
  /// The plan's `reads`: the store keys each island the server does not render reads.
  island_reads: std::collections::BTreeMap<String, Vec<String>>,
  /// By source id: the page loader module's `paths` body.
  lowered_paths: Vec<(String, snapfire_fsr_ir::PreparedBody)>,
  lowered_actions: Vec<(String, Option<String>, snapfire_fsr_ir::PreparedBody)>,
  lowered_components: Vec<(String, Component)>,
  /// The head rows each lowered module asks for, by module id.
  lowered_heads: Vec<(String, Vec<snapfire_fsr_plan::HeadRow>)>,
  /// Each card image with its lowered `images` body, when the module lists its images.
  images: Vec<(snapfire_fsr_plan::ImageEntry, Option<snapfire_fsr_ir::PreparedBody>)>,
  clients: Vec<snapfire_fsr_plan::ClientEntry>,
  contract: Option<Arc<Contract>>,
  sources: DataSources,
  claimed: Vec<(String, Owner)>,
  overrides: Vec<String>,
  evaluators: Evaluators,
  actions: ActionRegistry,
  action_claims: Vec<(String, Owner)>,
  action_overrides: Vec<String>,
  services: Option<Arc<Services>>,
  cache: Option<Arc<dyn NodeCache>>,
  loads: Option<Arc<dyn LoadCache>>,
  /// Where a `cached` function's answers are kept; none keeps nothing.
  calls: Option<Arc<dyn snapfire_fsr_runtime::CallMemo>>,
  /// Where a stale memo entry's refresh runs; unbound runs none.
  refresher: snapfire_fsr_runtime::Refresher,
  /// The plan's `cached` functions with their policies.
  cached: Vec<snapfire_fsr_plan::CachedFunction>,
  /// The plan's pages and layouts marked `cached`, with their policies.
  cached_components: Vec<snapfire_fsr_plan::CachedComponent>,
  slot_order: Vec<String>,
  derives: Vec<snapfire_fsr_plan::DeriveEntry>,
  extensions: Extensions,
  catalogs: Option<Arc<Catalogs>>,
  files: Option<Arc<snapfire_fsr_core::ext::FileRoots>>,
  config: Arc<snapfire_fsr_core::ValueMap>,
  locales: Vec<String>,
  /// The plan's named constants, which `Expr::Const` reads.
  consts: Option<Arc<snapfire_fsr_ir::ast::Consts>>,
  bearer_services: Vec<String>,
  /// The frameworks the application vendors, whose markup the lowered components match.
  frameworks: snapfire_fsr_ir::Frameworks,
  /// Lowered bodies compiled into the application, `generated/bodies.rs`.
  bodies: Vec<&'static snapfire_fsr_ir::native::Native>,
}

impl App {
  /// `body` as a handler that runs with this app's constants, extensions and
  /// catalogs, for a lowered body bound outside the plan's own tables: a
  /// mounted site's middleware or a theme. It runs compiled when one of the
  /// builder's compiled bodies was written from its plan.
  pub fn lowered_handler(&self, body: impl Into<snapfire_fsr_ir::PreparedBody>) -> Arc<dyn ActionHandler> {
    Arc::new(IrAction::new(body.into().compiled_from(&self.bodies)).with_interpreter(self.interpreter.clone()))
  }

  /// The input of the action or handler `id` read against its declared type,
  /// for an edge whose encoding carries strings only: a form body. A value
  /// that arrived typed must not be passed through here, since a string where
  /// a number is declared is a mismatch rather than a spelling.
  pub fn conform_text_input(&self, id: &str, input: &mut snapfire_fsr_core::Value) {
    let (Some(name), Some(contract)) = (self.declared_inputs.get(id), self.contract.as_ref()) else {
      snapfire_fsr_service::last_of_each_repeated(input);
      return;
    };
    contract.conform_text(&Type::Named(name.clone()), input);
  }

  /// Drops every cached subtree under the plan `cache_key` and says how many went.
  pub async fn invalidate(&self, plan_key: &str) -> usize {
    self.runtime.cache.invalidate(plan_key).await
  }

  pub fn builder(routes: Routes) -> AppBuilder {
    AppBuilder {
      natives: snapfire_fsr_runtime::Natives::new(),
      unnamed_native: false,
      islands: snapfire_fsr_runtime::IslandRegistry::new(),
      routes,
      lowered_middleware: None,
      rust_middleware: None,
      declared_handlers: Vec::new(),
      lowered_handlers: Vec::new(),
      rust_handlers: Vec::new(),
      declared_actions: Vec::new(),
      lowered_sources: Vec::new(),
      lowered_metas: Vec::new(),
      rust_metas: Vec::new(),
      lowered_stores: Vec::new(),
      island_reads: Default::default(),
      lowered_paths: Vec::new(),
      lowered_actions: Vec::new(),
      lowered_components: Vec::new(),
      lowered_heads: Vec::new(),
      images: Vec::new(),
      clients: Vec::new(),
      contract: None,
      sources: DataSources::new(),
      claimed: Vec::new(),
      overrides: Vec::new(),
      evaluators: Evaluators::new(),
      actions: ActionRegistry::new(),
      action_claims: Vec::new(),
      extensions: Extensions::standard(),
      catalogs: None,
      files: None,
      config: Arc::default(),
      locales: Vec::new(),
      consts: None,
      bearer_services: Vec::new(),
      action_overrides: Vec::new(),
      services: None,
      cache: None,
      loads: None,
      calls: None,
      refresher: snapfire_fsr_runtime::Refresher::default(),
      cached: Vec::new(),
      cached_components: Vec::new(),
      slot_order: Vec::new(),
      derives: Vec::new(),
      frameworks: snapfire_fsr_ir::Frameworks::default(),
      bodies: Vec::new(),
    }
  }

  /// The stock entry point: a plan file and nothing else. Every lowered row
  /// in the file is bound here as a default; Rust takes a name back with
  /// `source_override` or `action_override`.
  pub fn from_manifest(manifest: &str) -> Result<AppBuilder, BindError> {
    Self::from_plan(snapfire_fsr_plan::Manifest::from_text(manifest)?)
  }

  /// [`App::from_manifest`] for a plan already parsed. The rows move into the
  /// builder, so the plan is held once.
  pub fn from_plan(mut parsed: snapfire_fsr_plan::Manifest) -> Result<AppBuilder, BindError> {
    let mut builder = Self::builder(Routes::from_plan(&parsed)?);
    let consts = (!parsed.consts.is_empty()).then_some(&parsed.consts);
    builder.lowered_middleware = parsed.middleware.take().map(|body| snapfire_fsr_ir::PreparedBody::new(body, consts));
    if let Some(version) = parsed.frameworks.get("react") {
      builder.frameworks.react = Some(snapfire_fsr_ir::ReactMajor::of(version).ok_or_else(|| BindError::React { version: version.clone() })?);
    }
    if let Some(version) = parsed.frameworks.get("vue") {
      builder.frameworks.vue = Some(snapfire_fsr_ir::VueMajor::of(version).ok_or_else(|| BindError::Vue { version: version.clone() })?);
    }
    if let Some(version) = parsed.frameworks.get("svelte") {
      builder.frameworks.svelte = Some(snapfire_fsr_ir::SvelteMajor::of(version).ok_or_else(|| BindError::Svelte { version: version.clone() })?);
    }
    builder.add_rows(parsed);
    Ok(builder)
  }
}

impl AppBuilder {
  /// Adds every lowered row of another plan file beside this builder's: a
  /// mounted site's routes, sources, actions, components and handlers, its
  /// ids already prefixed so nothing collides. Its middleware and not-found
  /// tree are the caller's to place.
  pub fn mount_manifest(&mut self, manifest: &str) -> Result<(), BindError> {
    self.mount_plan(snapfire_fsr_plan::Manifest::from_text(manifest)?)
  }

  /// [`AppBuilder::mount_manifest`] for a plan already parsed. The rows move
  /// into the builder, so the plan is held once.
  pub fn mount_plan(&mut self, manifest: snapfire_fsr_plan::Manifest) -> Result<(), BindError> {
    self.routes.extend_plan(&manifest)?;
    self.add_rows(manifest);
    Ok(())
  }

  /// Every lowered row of `parsed` beside the ones this builder holds.
  fn add_rows(&mut self, mut parsed: snapfire_fsr_plan::Manifest) {
    use snapfire_fsr_plan::RowOwner;
    let consts = (!parsed.consts.is_empty()).then_some(&parsed.consts);
    let table = consts.map(snapfire_fsr_ir::native::ConstHashes::new);
    let prepared = |body: Option<snapfire_fsr_ir::Body>| body.map(|body| snapfire_fsr_ir::PreparedBody::with_consts(body, table.as_ref()));
    self.declared_actions.extend(parsed.actions.iter().map(|row| row.id.clone()));
    for row in parsed.sources.iter_mut().filter(|row| row.owner == RowOwner::Lowered) {
      if let Some(body) = prepared(row.body.take()) {
        self.lowered_sources.push((row.id.clone(), body));
      }
      if let Some(meta) = prepared(row.meta.take()) {
        self.lowered_metas.push((row.id.clone(), meta));
      }
      if row.store.is_some() || row.defaults.is_some() {
        self.lowered_stores.push((row.id.clone(), prepared(row.store.take()), prepared(row.defaults.take()), row.store_keys.take()));
      }
      if let Some(paths) = prepared(row.paths.take()) {
        self.lowered_paths.push((row.id.clone(), paths));
      }
    }
    self.island_reads.extend(std::mem::take(&mut parsed.reads));
    self.cached.append(&mut parsed.cached);
    self.cached_components.append(&mut parsed.cached_components);
    self.derives.append(&mut parsed.derives);
    for row in parsed.actions.iter_mut().filter(|row| row.owner == RowOwner::Lowered) {
      if let Some(body) = prepared(row.body.take()) {
        self.lowered_actions.push((row.id.clone(), row.input.clone(), body));
      }
    }
    let components = std::mem::take(&mut parsed.components);
    let component_heads: Vec<_> = components.iter().filter(|row| !row.head.is_empty()).map(|row| (row.module.clone(), row.head.clone())).collect();
    self.lowered_components.extend(components.into_iter().map(|row| (row.module, row.body)));
    self.lowered_heads.extend(component_heads);
    self.lowered_heads.extend(parsed.heads.drain(..).map(|row| (row.module, row.head)));
    self.images.extend(parsed.images.iter().map(|entry| (entry.clone(), prepared(entry.images.clone()))));
    self.clients.append(&mut parsed.clients);
    for row in parsed.handlers.drain(..) {
      match row.body {
        Some(body) => self.lowered_handlers.push((row.id, row.method, row.pattern, row.input, snapfire_fsr_ir::PreparedBody::with_consts(body, table.as_ref()))),
        None => self.declared_handlers.push((row.id, row.method, row.pattern)),
      }
    }
    drop(table);
    if !parsed.consts.is_empty() {
      let consts = std::mem::take(&mut parsed.consts);
      self.consts = Some(match self.consts.take() {
        None => Arc::new(consts),
        Some(mut merged) => {
          Arc::make_mut(&mut merged).extend(consts);
          merged
        }
      });
    }
  }

  /// Refuses what `build` refuses of the plan's pages and layouts marked `cached`: one with `scope: "shared"` whose render reads anything per visitor, as [`BindError::UnsharedComponent`] naming each read. `fsr build` runs it over the plan it writes. A call to an extension this builder was not given counts as reading nothing of the visitor. So does a call through a client the builder was not told carries the session's token.
  pub fn check_cached_components(&self, contract: &Contract) -> Result<(), BindError> {
    if self.cached_components.is_empty() {
      return Ok(());
    }
    let mut within = reach::Within::new().contract(contract).extensions(&self.extensions).bearer(&self.bearer_services);
    if let Some(consts) = self.consts.as_deref() {
      within = within.consts(consts);
    }
    let reaches: HashMap<String, reach::BodyReach> = self
      .lowered_sources
      .iter()
      .map(|(name, body)| {
        let meta = self.lowered_metas.iter().find(|(m, _)| m == name).map(|(_, meta)| meta.body());
        (name.clone(), reach::BodyReach::of(body, meta, &within))
      })
      .collect();
    let lowered = |name: &String| reaches.contains_key(name) && !self.claimed.iter().any(|(claimed, _)| claimed == name);
    let source_class = |name: &String| if lowered(name) { reaches[name].class() } else { Static::Dynamic };
    let mut reads = Reads::new();
    for plan in self.routes.plans() {
      subtree_reads(plan, &source_class, &self.lowered_components, &self.island_reads, &mut reads);
    }
    let by_module: HashMap<&str, &snapfire_fsr_runtime::CachePolicy> = self.cached_components.iter().map(|entry| (entry.module.as_str(), &entry.policy)).collect();
    policies_by_key(self.routes.plans(), &by_module, &reads, &reaches, &lowered, &self.lowered_components).map(|_| ())
  }

  /// Each `cached` function the plan names that a lowered body calls, by id, keyed by what its body reads. Refused when one reads what no key can carry.
  fn cached_functions(&self, services: &Services) -> Result<HashMap<String, FunctionEntry>, BindError> {
    let mut functions = HashMap::new();
    if self.cached.is_empty() {
      return Ok(functions);
    }
    let mut bodies: HashMap<String, Expr> = HashMap::new();
    let mut see = |e: &Expr| {
      if let Expr::Memo { id, f, .. } = e {
        bodies.entry(id.clone()).or_insert_with(|| (**f).clone());
      }
    };
    for (_, body) in self.lowered_sources.iter().chain(self.lowered_metas.iter()) {
      body_visit(body, &mut see);
    }
    for (_, _, body) in &self.lowered_actions {
      body_visit(body, &mut see);
    }
    for (_, _, _, _, body) in &self.lowered_handlers {
      body_visit(body, &mut see);
    }
    if let Some(body) = &self.lowered_middleware {
      body_visit(body, &mut see);
    }
    for (_, component) in &self.lowered_components {
      component.visit(&mut see);
    }
    for expr in self.consts.iter().flat_map(|consts| consts.values()) {
      expr.visit(&mut see);
    }
    let mut within = reach::Within::new().contract(services.contract()).extensions(&self.extensions).bearer(&self.bearer_services);
    if let Some(consts) = self.consts.as_deref() {
      within = within.consts(consts);
    }
    for entry in &self.cached {
      let id = entry.id.to_string();
      let Some(function) = bodies.get(&id) else { continue };
      let reach = reach::BodyReach::of_function(function, &within);
      let key = match reach.memo() {
        reach::Memo::Keyed(key) => key,
        reach::Memo::Refused(reads) => return Err(BindError::Uncacheable { function: id, reads: reach::named(&reads) }),
      };
      functions.insert(id, FunctionEntry::of(key, entry.policy.clone(), &reach, services));
    }
    Ok(functions)
  }

  pub fn source<F, Fut>(mut self, name: impl Into<String>, f: F) -> Self
  where
    F: Fn(RequestCtx) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<Data, LoadError>> + Send + 'static,
  {
    let name = name.into();
    self.claimed.push((name.clone(), Owner::Rust));
    self.sources.insert_fn(name, f);
    self
  }

  /// Takes a name the plan file already declares. Overriding a name the plan
  /// does not declare is an error, since it means a rename left it dangling.
  pub fn source_override<F, Fut>(mut self, name: impl Into<String>, f: F) -> Self
  where
    F: Fn(RequestCtx) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<Data, LoadError>> + Send + 'static,
  {
    let name = name.into();
    self.overrides.push(name.clone());
    self.claimed.push((name.clone(), Owner::RustOverride));
    self.sources.insert_fn(name, f);
    self
  }

  pub fn source_impl(mut self, name: impl Into<String>, source: Arc<dyn DataSource>) -> Self {
    let name = name.into();
    self.claimed.push((name.clone(), Owner::Rust));
    self.sources.insert(name, source);
    self
  }

  /// Registers a module of the application's own Rust under the name a body
  /// reaches it with, `ctx.native.<name>.<method>()`. Nothing crosses a wire,
  /// so it takes no contract and passes through no interceptor.
  pub fn native(mut self, name: impl Into<String>, module: Arc<dyn snapfire_fsr_runtime::Native>) -> Self {
    self.natives.register(name, module);
    self
  }

  /// Registers a `#[native]` module under the name the build declares for it.
  pub fn native_module(mut self, module: Arc<dyn snapfire_fsr_runtime::Native>) -> Self {
    match module.name() {
      Some(name) => self.natives.register(name, module),
      None => self.unnamed_native = true,
    }
    self
  }

  /// Lowered bodies compiled into the application, the `BODIES` of a `generated/bodies.rs`. Each runs in place of every lowered body whose plan it was written from; any other body runs interpreted.
  pub fn bodies(mut self, bodies: &'static [snapfire_fsr_ir::native::Native]) -> Self {
    self.bodies.extend(bodies);
    self
  }

  pub fn evaluator<P>(mut self, predicate: P, evaluator: Arc<dyn Evaluator>) -> Self
  where
    P: Fn(&ModuleId) -> bool + Send + Sync + 'static,
  {
    self.evaluators.register(predicate, evaluator);
    self
  }

  /// Whether an evaluator registered so far answers `module`.
  pub fn covers(&self, module: &ModuleId) -> bool {
    self.evaluators.covers(module)
  }

  /// One handler of an island a template renders, answering with the state to
  /// render it from next. `module` is the template the placement names and
  /// `name` is what its markup binds, `data-sf-on="click:<name>"`.
  pub fn island_handler<F, Fut>(mut self, module: impl Into<String>, name: impl Into<String>, f: F) -> Self
  where
    F: Fn(RequestCtx, snapfire_fsr_runtime::IslandEvent) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<snapfire_fsr_core::Value, ActionError>> + Send + 'static,
  {
    self.islands.insert_fn(module, name, f);
    self
  }

  pub fn action<F, Fut>(mut self, id: impl Into<String>, f: F) -> Self
  where
    F: Fn(RequestCtx, snapfire_fsr_core::Value) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<snapfire_fsr_core::Value, ActionError>> + Send + 'static,
  {
    let id = id.into();
    self.action_claims.push((id.clone(), Owner::Rust));
    self.actions.insert_fn(id, f);
    self
  }

  /// Takes an action the plan file lowered. Overriding one it did not lower
  /// is an error, since it means a rename left it dangling.
  pub fn action_override<F, Fut>(mut self, id: impl Into<String>, f: F) -> Self
  where
    F: Fn(RequestCtx, snapfire_fsr_core::Value) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<snapfire_fsr_core::Value, ActionError>> + Send + 'static,
  {
    let id = id.into();
    self.action_overrides.push(id.clone());
    self.action_claims.push((id.clone(), Owner::RustOverride));
    self.actions.insert_fn(id, f);
    self
  }

  pub fn action_impl(mut self, id: impl Into<String>, handler: Arc<dyn ActionHandler>) -> Self {
    let id = id.into();
    self.action_claims.push((id.clone(), Owner::Rust));
    self.actions.insert(id, handler);
    self
  }

  pub fn services(mut self, services: Arc<Services>) -> Self {
    self.services = Some(services);
    self
  }

  /// The contract a lowered action's input is checked against before its
  /// body runs. Required when any lowered action names an input type.
  pub fn contract(mut self, contract: Contract) -> Self {
    self.contract = Some(Arc::new(contract));
    self
  }

  /// Registers the Rust half of a native pair under `name`, `module.member`,
  /// the name its `native(..)` declaration under `ext/` gives; `reach` is
  /// what that declaration says, `render` with a browser half and `body`
  /// without. Replaces a standard member of the same name.
  pub fn extension<F>(mut self, name: impl Into<String>, reach: Reach, f: F) -> Self
  where
    F: Fn(&Ambient, &[snapfire_fsr_core::Value]) -> Result<snapfire_fsr_core::Value, Fail> + Send + Sync + 'static,
  {
    self.extensions.register(name, reach, f);
    self
  }

  /// The extensions bound so far: the standard library and every `extension`.
  pub fn extensions(&self) -> &Extensions {
    &self.extensions
  }

  /// `[public]` from the deployment's configuration, which a component reads through `@snapfire/fsr/config`.
  pub fn config(mut self, config: snapfire_fsr_core::ValueMap) -> Self {
    self.config = Arc::new(config);
    self
  }

  /// The locales the application serves, in the order `[locales] supported` lists them, which a component reads through `useLocales()`.
  pub fn locales(mut self, locales: Vec<String>) -> Self {
    self.locales = locales;
    self
  }

  /// The message catalogs `t` reads, by locale; none by default.
  /// The directories a body's `file` calls reach, resolved against the application; a web host always gives some, empty when the configuration names none.
  pub fn files(mut self, files: Arc<snapfire_fsr_core::ext::FileRoots>) -> Self {
    self.files = Some(files);
    self
  }

  pub fn catalogs(mut self, catalogs: Arc<Catalogs>) -> Self {
    self.catalogs = Some(catalogs);
    self
  }

  /// The services whose calls carry the session's token, so a body calling
  /// one depends on the identity the way a body reading `identity` does.
  pub fn bearer_services(mut self, services: impl IntoIterator<Item = String>) -> Self {
    self.bearer_services = services.into_iter().collect();
    self
  }

  pub fn cache(mut self, cache: Arc<dyn NodeCache>) -> Self {
    self.cache = Some(cache);
    self
  }

  /// Where a load answered once is kept, for the sources `warmable` names.
  /// Nothing is memoized without one.
  /// The frameworks the application vendors, for a host that builds its
  /// routes by hand; a plan file names its own. None unless set, where every
  /// lowered component is written as plain markup.
  pub fn frameworks(mut self, frameworks: snapfire_fsr_ir::Frameworks) -> Self {
    self.frameworks = frameworks;
    self
  }

  pub fn loads(mut self, loads: Arc<dyn LoadCache>) -> Self {
    self.loads = Some(loads);
    self
  }

  /// Where a `cached` function's answers are kept, keyed by its id, its arguments, the request parts it reads and the generations of its tags. Without one every call runs.
  pub fn function_memo(mut self, store: Arc<dyn snapfire_fsr_runtime::CallMemo>) -> Self {
    self.calls = Some(store);
    self
  }

  /// Where a memo entry past its `ttl` and inside its policy's `stale` window is refreshed while the stale one is served. Without one a stale entry is a miss.
  pub fn refresher(mut self, refresher: snapfire_fsr_runtime::Refresher) -> Self {
    self.refresher = refresher;
    self
  }

  /// The slot names that settle a store key two parallel slots both seed, the later winning; `[store] slot_order`.
  pub fn slot_order(mut self, slot_order: Vec<String>) -> Self {
    self.slot_order = slot_order;
    self
  }

  pub fn route(mut self, pattern: impl Into<String>, plan: impl IntoPlan) -> Self {
    self.routes = self.routes.add(pattern, plan);
    self
  }

  /// The tree rendered, with status 404, for a path no route matches,
  /// replacing the plan file's when it has one.
  pub fn not_found(mut self, plan: impl IntoPlan) -> Self {
    self.routes = std::mem::take(&mut self.routes).not_found(plan);
    self
  }

  /// A handler written in Rust: `method` and `pattern` are what the host
  /// matches. Refused at `build` when the plan lowers the same pair.
  pub fn handler<F, Fut>(self, method: impl Into<String>, pattern: impl Into<String>, f: F) -> Self
  where
    F: Fn(RequestCtx, snapfire_fsr_core::Value) -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = Result<snapfire_fsr_core::Value, ActionError>> + Send + 'static,
  {
    self.handler_impl(method, pattern, Arc::new(FnHandler(f)))
  }

  /// A Rust handler replacing a lowered one for the same method and pattern.
  pub fn handler_override<F, Fut>(mut self, method: impl Into<String>, pattern: impl Into<String>, f: F) -> Self
  where
    F: Fn(RequestCtx, snapfire_fsr_core::Value) -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = Result<snapfire_fsr_core::Value, ActionError>> + Send + 'static,
  {
    self.rust_handlers.push((method.into().to_ascii_uppercase(), pattern.into(), Arc::new(FnHandler(f)), Owner::RustOverride));
    self
  }

  /// Middleware written in Rust, called with the request line as its input.
  /// Refused at `build` when the plan lowers one.
  pub fn middleware<F, Fut>(mut self, f: F) -> Self
  where
    F: Fn(RequestCtx, snapfire_fsr_core::Value) -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = Result<snapfire_fsr_core::Value, ActionError>> + Send + 'static,
  {
    self.rust_middleware = Some((Arc::new(FnHandler(f)), Owner::Rust));
    self
  }

  pub fn middleware_override<F, Fut>(mut self, f: F) -> Self
  where
    F: Fn(RequestCtx, snapfire_fsr_core::Value) -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = Result<snapfire_fsr_core::Value, ActionError>> + Send + 'static,
  {
    self.rust_middleware = Some((Arc::new(FnHandler(f)), Owner::RustOverride));
    self
  }

  pub fn handler_impl(mut self, method: impl Into<String>, pattern: impl Into<String>, handler: Arc<dyn ActionHandler>) -> Self {
    self.rust_handlers.push((method.into().to_ascii_uppercase(), pattern.into(), handler, Owner::Rust));
    self
  }

  pub fn route_override(mut self, pattern: impl Into<String>, plan: impl IntoPlan) -> Self {
    self.routes = self.routes.replace(pattern, plan);
    self
  }

  /// Describes the segment whose data source is `name` once its data has
  /// loaded: the title and description the document takes. The innermost
  /// described segment on a plan wins; a lowered `meta` under the same name
  /// is replaced.
  pub fn meta(mut self, name: impl Into<String>, meta: Arc<dyn Metadata>) -> Self {
    self.rust_metas.push((name.into(), meta));
    self
  }

  /// Refuses rather than serving a plan nothing can answer: every data source
  /// the plan names must be bound and every override must name something.
  pub fn build(mut self) -> Result<App, BindError> {
    if self.unnamed_native {
      return Err(BindError::NativeUnnamed);
    }
    if let Some((registered, declared)) = self.natives.iter().find_map(|(registered, module)| module.name().filter(|declared| *declared != registered).map(|declared| (registered.to_owned(), declared.to_owned()))) {
      return Err(BindError::NativeName { registered, declared });
    }
    let declared: Vec<String> = self.routes.plans().flat_map(declared_sources).collect();

    let check = |owner: &str, body: &snapfire_fsr_ir::Body| -> Result<(), BindError> {
      match unanswered(owner, body, &self.extensions, &self.natives) {
        Some(refused) => Err(refused),
        None => Ok(()),
      }
    };
    let stores = self.lowered_stores.iter().flat_map(|(name, store, defaults, _)| store.iter().chain(defaults).map(move |body| (name, body)));
    for (name, body) in self.lowered_sources.iter().chain(&self.lowered_metas).chain(&self.lowered_paths).map(|(name, body)| (name, body)).chain(stores) {
      check(name, body)?;
    }
    for (id, _, body) in &self.lowered_actions {
      check(id, body)?;
    }
    for (id, _, _, _, body) in &self.lowered_handlers {
      check(id, body)?;
    }
    if let Some(body) = &self.lowered_middleware {
      check("middleware", body)?;
    }
    for (module, component) in &self.lowered_components {
      let mut found = None;
      component.visit(&mut |e| {
        if found.is_none() {
          found = unanswered_call(module, e, &self.extensions, &self.natives);
        }
      });
      for handler in &component.handlers {
        if found.is_none() {
          found = unanswered(module, &handler.body, &self.extensions, &self.natives);
        }
      }
      if let Some(refused) = found {
        return Err(refused);
      }
    }
    let derives = derive_order(std::mem::take(&mut self.derives));
    let interpreter = Interpreter::default()
      .with_extensions(Arc::new(self.extensions.clone()))
      .with_catalogs(self.catalogs.clone())
      .with_files(self.files.clone())
      .with_types(self.contract.clone().map(snapfire_fsr_service::type_checks))
      .with_config(self.config.clone())
      .with_locales(self.locales.clone())
      .with_consts(self.consts.clone())
      .with_frameworks(self.frameworks)
      .with_island_reads(self.island_reads.clone())
      .with_derives(derives.iter().map(|row| snapfire_fsr_ir::Derive::new(row.key.clone(), row.sources.clone(), row.body.clone())).collect());

    for name in &self.overrides {
      if !declared.contains(name) {
        return Err(BindError::OverridesNothing { name: name.clone() });
      }
    }

    let services = self.services.take().unwrap_or_else(|| Services::builder().build());
    let reaches: HashMap<String, reach::BodyReach> = {
      let mut within = reach::Within::new().contract(services.contract()).extensions(&self.extensions).bearer(&self.bearer_services);
      if let Some(consts) = self.consts.as_deref() {
        within = within.consts(consts);
      }
      self
        .lowered_sources
        .iter()
        .map(|(name, body)| {
          let meta = self.lowered_metas.iter().find(|(m, _)| m == name).map(|(_, meta)| meta.body());
          (name.clone(), reach::BodyReach::of(body, meta, &within))
        })
        .collect()
    };
    let functions = Arc::new(self.cached_functions(&services)?);
    let statics: HashMap<String, Static> = reaches.iter().map(|(name, reach)| (name.clone(), reach.class())).collect();
    let fixed_sources: Vec<String> = statics.iter().filter(|(_, class)| **class == Static::Fixed).map(|(name, _)| name.clone()).collect();
    let anonymous_sources: Vec<String> = statics.iter().filter(|(_, class)| **class != Static::Dynamic).map(|(name, _)| name.clone()).collect();
    let params_read: HashMap<String, ParamsRead> = reaches.iter().map(|(name, reach)| (name.clone(), ParamsRead::of(reach))).collect();
    let mut load_keys: HashMap<String, LoadEntry> = reaches
      .iter()
      .filter_map(|(name, reach)| match reach.memo() {
        reach::Memo::Keyed(key) => Some((name.clone(), LoadEntry::of(key, reach, &services, &functions))),
        reach::Memo::Refused(_) => None,
      })
      .collect();
    let mut compiled: Vec<String> = Vec::new();
    for (name, body) in std::mem::take(&mut self.lowered_sources) {
      match self.claimed.iter().rev().find(|(claimed, _)| *claimed == name).map(|(_, o)| *o) {
        Some(Owner::RustOverride) => {}
        Some(_) => return Err(BindError::Claimed(name)),
        None => {
          self.claimed.push((name.clone(), Owner::Lowered));
          let body = body.compiled_from(&self.bodies);
          if body.is_compiled() {
            compiled.push(name.clone());
          }
          self.sources.insert(name.clone(), Arc::new(IrSource::new(name, body).with_interpreter(interpreter.clone())));
        }
      }
    }

    for id in &self.action_overrides {
      if !self.lowered_actions.iter().any(|(lowered, _, _)| lowered == id) {
        return Err(BindError::ActionOverridesNothing { id: id.clone() });
      }
    }
    let mut declared_inputs: HashMap<String, String> = HashMap::new();
    for (id, input, body) in std::mem::take(&mut self.lowered_actions) {
      match self.action_claims.iter().rev().find(|(claimed, _)| *claimed == id).map(|(_, o)| *o) {
        Some(Owner::RustOverride) => {}
        Some(_) => return Err(BindError::ActionClaimed(id)),
        None => {
          let body = body.compiled_from(&self.bodies);
          if body.is_compiled() {
            compiled.push(id.clone());
          }
          let lowered = IrAction::new(body).with_interpreter(interpreter.clone());
          let handler: Arc<dyn ActionHandler> = match input {
            None => Arc::new(lowered),
            Some(input) => {
              let contract = self.contract.clone().ok_or_else(|| BindError::NoContract { id: id.clone(), input: input.clone() })?;
              if !contract.types.contains_key(&input) {
                return Err(BindError::UnknownInput { id: id.clone(), input });
              }
              declared_inputs.insert(id.clone(), input.clone());
              Arc::new(CheckedInput { input, contract, inner: lowered })
            }
          };
          self.action_claims.push((id.clone(), Owner::Lowered));
          self.actions.insert(id, handler);
        }
      }
    }

    let mut sources = Vec::new();
    for name in &declared {
      if sources.iter().any(|(s, _): &(String, Owner)| s == name) {
        continue;
      }
      // The last claim wins, matching the registry it writes into.
      let owner = self
        .claimed
        .iter()
        .rev()
        .find(|(claimed, _)| claimed == name)
        .map(|(_, owner)| *owner);
      match owner {
        Some(owner) => sources.push((name.clone(), owner)),
        None => return Err(BindError::Unbound { name: name.clone() }),
      }
    }

    let bound_actions = self.actions.ids();
    for id in &self.declared_actions {
      if !bound_actions.contains(id) {
        return Err(BindError::UnboundAction { id: id.clone() });
      }
    }

    let (middleware, middleware_owner): (Option<Arc<dyn ActionHandler>>, Option<Owner>) = match (self.rust_middleware.take(), self.lowered_middleware.take()) {
      (Some((_, Owner::Rust)), Some(_)) => return Err(BindError::MiddlewareClaimed),
      (Some((_, Owner::RustOverride)), None) => return Err(BindError::MiddlewareOverridesNothing),
      (Some((handler, owner)), _) => (Some(handler), Some(owner)),
      (None, Some(body)) => {
        let body = body.compiled_from(&self.bodies);
        if body.is_compiled() {
          compiled.push("middleware".to_owned());
        }
        (Some(Arc::new(IrAction::new(body).with_interpreter(interpreter.clone()))), Some(Owner::Lowered))
      }
      (None, None) => (None, None),
    };

    let mut handlers = Handlers::default();
    let mut handler_rows: Vec<(String, Owner)> = Vec::new();
    let mut claimed_handlers: Vec<(String, Owner)> = Vec::new();
    for (method, pattern, handler, owner) in &self.rust_handlers {
      let key = handler_key(method, pattern);
      if *owner == Owner::RustOverride && !self.lowered_handlers.iter().any(|(_, m, p, _, _)| handler_key(m, p) == key) {
        return Err(BindError::HandlerOverridesNothing(key));
      }
      handlers.matcher.insert(method, pattern, key.clone()).map_err(|e| BindError::Pattern { pattern: pattern.clone(), message: e.to_string() })?;
      handlers.registry.insert(key.clone(), handler.clone());
      claimed_handlers.push((key.clone(), *owner));
      handler_rows.push((key, *owner));
    }
    for (id, method, pattern, input, body) in std::mem::take(&mut self.lowered_handlers) {
      let key = handler_key(&method, &pattern);
      match claimed_handlers.iter().find(|(k, _)| *k == key).map(|(_, o)| *o) {
        Some(Owner::RustOverride) => continue,
        Some(_) => return Err(BindError::HandlerClaimed(key)),
        None => {}
      }
      let body = body.compiled_from(&self.bodies);
      if body.is_compiled() {
        compiled.push(key.clone());
      }
      let lowered = IrAction::new(body).with_interpreter(interpreter.clone());
      let handler: Arc<dyn ActionHandler> = match input {
        None => Arc::new(lowered),
        Some(input) => {
          let contract = self.contract.clone().ok_or_else(|| BindError::NoContract { id: id.clone(), input: input.clone() })?;
          if !contract.types.contains_key(&input) {
            return Err(BindError::UnknownInput { id: id.clone(), input });
          }
          declared_inputs.insert(id.clone(), input.clone());
          Arc::new(CheckedInput { input, contract, inner: lowered })
        }
      };
      handlers.matcher.insert(&method, &pattern, id.clone()).map_err(|e| BindError::Pattern { pattern: pattern.clone(), message: e.to_string() })?;
      handlers.registry.insert(id, handler);
      handler_rows.push((key, Owner::Lowered));
    }
    for (_, method, pattern) in &self.declared_handlers {
      let key = handler_key(method, pattern);
      if !claimed_handlers.iter().any(|(k, _)| *k == key) {
        return Err(BindError::UnboundHandler(key));
      }
    }
    handler_rows.sort_by(|a, b| a.0.cmp(&b.0));

    let not_found = self.routes.take_not_found();
    let mut intercepts = Intercepts::default();
    let mut grouped: Vec<(String, Vec<PlanNode>)> = Vec::new();
    for (pattern, plan) in self.routes.take_intercepts() {
      match grouped.iter_mut().find(|(p, _)| *p == pattern) {
        Some((_, plans)) => plans.push(plan),
        None => grouped.push((pattern, vec![plan])),
      }
    }
    for (index, (pattern, plans)) in grouped.into_iter().enumerate() {
      let entry = snapfire_fsr_runtime::EntryId(index as u32);
      intercepts
        .matcher
        .insert(&pattern, entry)
        .map_err(|e| BindError::Pattern { pattern: pattern.clone(), message: e.to_string() })?;
      intercepts.plans.insert(entry, plans);
    }
    let resolved = self.routes.resolved()?;
    let lowered = |name: &String| matches!(self.claimed.iter().rev().find(|(claimed, _)| claimed == name).map(|(_, o)| *o), Some(Owner::Lowered));
    let mut paths: HashMap<String, Arc<dyn Paths>> = HashMap::new();
    for (name, body) in std::mem::take(&mut self.lowered_paths) {
      if !lowered(&name) {
        continue;
      }
      let mut within = reach::Within::new().contract(services.contract()).extensions(&self.extensions).bearer(&self.bearer_services);
      if let Some(consts) = self.consts.as_deref() {
        within = within.consts(consts);
      }
      if reach::BodyReach::of(&body, None, &within).class() != Static::Fixed {
        return Err(BindError::PathsReadRequest { loader: name });
      }
      let on: Vec<&String> = resolved.iter().filter(|(_, plan, _)| declared_sources(plan).contains(&name)).map(|(pattern, _, _)| pattern).collect();
      if on.is_empty() {
        return Err(BindError::PathsOffRoute { loader: name });
      }
      let enumerated: Arc<dyn Paths> = Arc::new(IrPaths::new(name.clone(), body.compiled_from(&self.bodies)).with_interpreter(interpreter.clone()));
      for pattern in on {
        if !snapfire_fsr_core::pattern::has_params(pattern) {
          return Err(BindError::PathsWithoutParameter { loader: name, pattern: pattern.clone() });
        }
        paths.insert(pattern.clone(), enumerated.clone());
      }
    }
    load_keys.retain(|name, _| lowered(name));
    // A warmed load is kept for the life of the process, so a load that reaches a cached answer is left to the live memo.
    let mut warmable: Vec<String> = load_keys.iter().filter(|(_, entry)| !entry.key.reads_request() && !entry.timed).map(|(name, _)| name.clone()).collect();
    warmable.sort();
    let component_policies: HashMap<&str, &snapfire_fsr_runtime::CachePolicy> = self.cached_components.iter().map(|entry| (entry.module.as_str(), &entry.policy)).collect();
    let keeps_own_policy = |plan: &PlanNode| plan_modules(plan).iter().any(|module| component_policies.contains_key(module.as_str()));
    let prerenderable: Vec<String> = resolved
      .iter()
      .filter(|(pattern, plan, _)| {
        !keeps_own_policy(plan)
          && (!snapfire_fsr_core::pattern::has_params(pattern) || paths.contains_key(pattern))
          && declared_sources(plan).iter().all(|name| fixed_sources.contains(name) && lowered(name))
          && plan_reads_request_props(plan, &self.lowered_components) == Static::Fixed
      })
      .map(|(pattern, _, _)| pattern.clone())
      .collect();
    let prerenderable_anonymous: Vec<String> = resolved
      .iter()
      .filter(|(pattern, plan, _)| {
        !keeps_own_policy(plan)
          && (!snapfire_fsr_core::pattern::has_params(pattern) || paths.contains_key(pattern))
          && !prerenderable.contains(pattern)
          && declared_sources(plan).iter().all(|name| anonymous_sources.contains(name) && lowered(name))
          && plan_reads_request_props(plan, &self.lowered_components) != Static::Dynamic
      })
      .map(|(pattern, _, _)| pattern.clone())
      .collect();
    let mut reads = Reads::new();
    {
      let source_class = |name: &String| if lowered(name) { statics.get(name).copied().unwrap_or(Static::Dynamic) } else { Static::Dynamic };
      let all = resolved.iter().map(|(_, plan, _)| plan).chain(intercepts.plans.values().flatten()).chain(not_found.iter());
      for plan in all {
        subtree_reads(plan, &source_class, &self.lowered_components, &self.island_reads, &mut reads);
      }
      for entry in reads.values_mut() {
        derived_sources(&mut entry.store_keys, &derives);
      }
    }
    let all = resolved.iter().map(|(_, plan, _)| plan).chain(intercepts.plans.values().flatten()).chain(not_found.iter());
    let render_policies = policies_by_key(all, &component_policies, &reads, &reaches, &lowered, &self.lowered_components)?;
    let seeders: HashMap<String, Option<Vec<String>>> = self
      .lowered_stores
      .iter()
      .map(|(name, store, defaults, keys)| (name.clone(), IrStore::new(name.clone()).with_store(store.clone()).with_defaults(defaults.clone()).with_keys(keys.clone()).keys()))
      .collect();
    let mut renderable: Vec<(String, PlanNode)> = Vec::new();
    for (pattern, plan, _) in &resolved {
      if prerenderable.contains(pattern) || (snapfire_fsr_core::pattern::has_params(pattern) && !paths.contains_key(pattern)) {
        continue;
      }
      let on_route = declared_sources(plan);
      renderable_subtrees(plan, pattern, &on_route, &seeders, &reads, &render_policies, &mut renderable);
    }
    let actions = self
      .actions
      .ids()
      .into_iter()
      .map(|id| {
        let owner = self
          .action_claims
          .iter()
          .rev()
          .find(|(claimed, _)| *claimed == id)
          .map(|(_, o)| *o)
          .unwrap_or(Owner::Rust);
        (id, owner)
      })
      .collect();
    let mut components = Vec::new();
    let mut lowered = None;
    let images: Vec<(String, String)> = self.lowered_components.iter().flat_map(|(module, component)| snapfire_fsr_ir::ast::image_sources(&component.render).into_iter().map(move |src| (module.clone(), src))).collect();
    let embeds: Vec<(String, String)> = self.lowered_components.iter().flat_map(|(module, component)| snapfire_fsr_ir::ast::embed_players(&component.render).into_iter().map(move |src| (module.clone(), src))).collect();
    let media: Vec<(String, String)> = self.lowered_components.iter().flat_map(|(module, component)| snapfire_fsr_ir::ast::media_sources(&component.render).into_iter().map(move |src| (module.clone(), src))).collect();
    let styles: Vec<(String, Option<String>)> = self.lowered_components.iter().flat_map(|(module, component)| snapfire_fsr_ir::render::inline_styles(component).into_iter().map(move |css| (module.clone(), css))).collect();
    if !self.lowered_components.is_empty() {
      let evaluator = IrEvaluator::new(std::mem::take(&mut self.lowered_components)).with_interpreter(interpreter.clone());
      components = evaluator.modules().into_iter().map(|m| (m, Owner::Lowered)).collect();
      let evaluator = Arc::new(evaluator);
      let covers = evaluator.clone();
      lowered = Some(evaluator.clone());
      self.evaluators.register(move |m: &ModuleId| covers.covers(m), evaluator);
    }

    let mut report = Report {
      routes: resolved.iter().map(|(p, _, owner)| (p.clone(), *owner)).collect(),
      sources,
      actions,
      handlers: handler_rows,
      middleware: middleware_owner,
      compiled: (!self.bodies.is_empty()).then_some(compiled),
      prerenderable: prerenderable.clone(),
      prerenderable_anonymous: prerenderable_anonymous.clone(),
      paths: resolved.iter().map(|(p, _, _)| p).filter(|p| paths.contains_key(*p)).cloned().collect(),
      warmable: warmable.clone(),
      renderable: renderable.iter().map(|(pattern, node)| (pattern.clone(), node.module.to_string())).collect(),
      components,
      clients: std::mem::take(&mut self.clients),
      islands: self
        .islands
        .modules()
        .into_iter()
        .flat_map(|module| self.islands.names(&module).into_iter().map(move |name| format!("{module} {name}")))
        .collect(),
      scripts: self.lowered_metas.iter().flat_map(|(name, body)| snapfire_fsr_ir::ast::head_scripts(body).into_iter().map(move |script| (name.clone(), script.src))).collect(),
      media,
      embeds,
      images,
      styles,
    };
    report.routes.sort_by(|a, b| a.0.cmp(&b.0));

    let mut matcher = PathMatcher::new();
    let mut resolver = TableResolver::new();
    let patterns: Vec<String> = resolved.iter().map(|(p, _, _)| p.clone()).collect();
    for (index, (pattern, plan, _)) in resolved.into_iter().enumerate() {
      let entry = snapfire_fsr_runtime::EntryId(index as u32);
      matcher
        .insert(&pattern, entry)
        .map_err(|e| BindError::Pattern { pattern: pattern.clone(), message: e.to_string() })?;
      resolver.insert(entry, plan);
    }

    let mut heads: std::collections::HashMap<String, Vec<snapfire_fsr_runtime::HeadEl>> = std::collections::HashMap::new();
    for (module, rows) in &self.lowered_heads {
      heads.entry(module.clone()).or_default().extend(rows.iter().map(|row| snapfire_fsr_runtime::HeadEl::new(row.tag.clone(), row.attrs.clone(), None)));
    }
    let mut listers: Vec<(String, Arc<dyn snapfire_fsr_runtime::HeadRows>)> = Vec::new();
    let images: Vec<(snapfire_fsr_plan::ImageEntry, Option<snapfire_fsr_ir::PreparedBody>)> = std::mem::take(&mut self.images).into_iter().map(|(entry, listing)| (entry, listing.map(|body| body.compiled_from(&self.bodies)))).collect();
    for (entry, listing) in &images {
      if let Some(listing) = listing {
        listers.push((entry.page.clone(), Arc::new(ListedImages { entry: entry.clone(), listing: listing.clone(), interpreter: interpreter.clone() })));
      }
    }
    let mut runtime = Runtime::builder()
      .sources(self.sources)
      .evaluators(self.evaluators)
      .policies(snapfire_fsr_runtime::RenderPolicies::new(render_policies, services.tags().clone()))
      .refresher(self.refresher.clone())
      .reads(reads)
      .heads(heads)
      .keyer(Arc::new(ReadsKeyer { reads: params_read }))
      .slot_order(self.slot_order.clone())
      .derives(
        derives
          .iter()
          .map(|row| Derived::new(row.key.clone(), row.sources.clone(), row.body.clone().map(|body| {
              let interpreter = interpreter.clone();
              Arc::new(move |ctx: &RequestCtx, store: &Data| interpreter.compute(ctx, &body, store)) as snapfire_fsr_runtime::store::Compute
            })))
          .collect(),
      )
      .load_keyer(Arc::new(ReachKeyer {
        sources: load_keys,
        tags: services.tags().clone(),
      }));
    if let Some(cache) = self.cache {
      runtime = runtime.cache(cache);
    }
    if let Some(loads) = self.loads {
      runtime = runtime.loads(loads);
    }
    for (module, lister) in listers {
      runtime = runtime.listed(module, lister);
    }
    for (name, meta) in std::mem::take(&mut self.lowered_metas) {
      if self.claimed.iter().any(|(claimed, owner)| *claimed == name && *owner == Owner::Lowered) {
        runtime = runtime.meta(name.clone(), Arc::new(IrMeta::new(name, meta.compiled_from(&self.bodies)).with_interpreter(interpreter.clone())));
      }
    }
    for (name, meta) in std::mem::take(&mut self.rust_metas) {
      runtime = runtime.meta(name, meta);
    }
    for (name, store, defaults, keys) in std::mem::take(&mut self.lowered_stores) {
      if self.claimed.iter().any(|(claimed, owner)| *claimed == name && *owner == Owner::Lowered) {
        let store = store.map(|body| body.compiled_from(&self.bodies));
        let defaults = defaults.map(|body| body.compiled_from(&self.bodies));
        runtime = runtime.store(name.clone(), Arc::new(IrStore::new(name).with_store(store).with_defaults(defaults).with_keys(keys).with_interpreter(interpreter.clone())));
      }
    }

    let images = Images::new(images)?;
    let memo = match self.calls {
      Some(store) if !functions.is_empty() => snapfire_fsr_runtime::FunctionMemo::new(Arc::new(ReachFunctions { functions, tags: services.tags().clone() }), store).refreshing(self.refresher.clone()),
      _ => snapfire_fsr_runtime::FunctionMemo::default(),
    };
    Ok(App {
      matcher,
      resolver,
      lowered,
      handlers,
      images,
      middleware,
      not_found,
      intercepts,
      prerenderable,
      prerenderable_anonymous,
      paths,
      patterns,
      renderable,
      warmable,
      runtime: runtime.build(),
      services,
      natives: Arc::new(self.natives),
      memo,
      actions: self.actions,
      islands: self.islands,
      contract: self.contract,
      declared_inputs,
      report,
      interpreter,
      bodies: self.bodies,
    })
  }
}

/// Why a call passing `args`, where nothing may suspend when `sync`, does not fit `signature`: an argument it does not take, one it requires left out, or an async method called synchronously.
fn mismatch(signature: snapfire_fsr_runtime::NativeSignature, args: &[(String, Expr)], sync: bool) -> Option<String> {
  if let Some((name, _)) = args.iter().find(|(name, _)| !signature.params.iter().any(|param| param.name == name.as_str())) {
    return Some(format!("it passes `{name}`, which the method does not take"));
  }
  if let Some(param) = signature.params.iter().find(|param| param.required && !args.iter().any(|(name, _)| name.as_str() == param.name)) {
    return Some(format!("it leaves out `{}`, which the method requires", param.name));
  }
  (sync && signature.is_async).then(|| "the method is async and the call is where nothing may wait".to_owned())
}

/// The first extension `body` calls that `extensions` does not hold.
/// The first call in `body` that nothing registered answers.
fn unanswered(owner: &str, body: &snapfire_fsr_ir::Body, extensions: &Extensions, natives: &snapfire_fsr_runtime::Natives) -> Option<BindError> {
  let mut found = None;
  body_visit(body, &mut |e| {
    if found.is_none() {
      found = unanswered_call(owner, e, extensions, natives);
    }
  });
  found
}

/// `e` when it calls an extension, a native module or a native method that nothing registered.
fn unanswered_call(owner: &str, e: &Expr, extensions: &Extensions, natives: &snapfire_fsr_runtime::Natives) -> Option<BindError> {
  match e {
    Expr::Ext { module, name, .. } => {
      let key = format!("{module}.{name}");
      (!extensions.contains(&key)).then(|| BindError::UnknownExtension { owner: owner.to_owned(), name: key })
    }
    Expr::NativeCall { module, method, args, sync } => match natives.get(module) {
      None => Some(BindError::UnknownNative { owner: owner.to_owned(), module: module.clone() }),
      Some(native) => {
        if native.methods().is_some_and(|declared| !declared.contains(&method.as_str())) {
          return Some(BindError::UnknownNativeMethod { owner: owner.to_owned(), module: module.clone(), method: method.clone() });
        }
        let signature = native.signature(method)?;
        mismatch(signature, args, *sync).map(|reason| BindError::NativeCallMismatch { owner: owner.to_owned(), module: module.clone(), method: method.clone(), reason })
      }
    },
    _ => None,
  }
}

/// A lowered middleware body as a handler on an interpreter with the standard
/// extensions alone: no constants, catalogs or application extensions. A body
/// that reads any of those runs through `App::lowered_handler` instead.
pub fn middleware_from(body: snapfire_fsr_ir::Body) -> Arc<dyn ActionHandler> {
  Arc::new(IrAction::new(body))
}

/// A lowered action whose input is checked against its declared type before
/// the body runs, so the body only ever sees a value of that shape.
struct CheckedInput {
  input: String,
  contract: Arc<Contract>,
  inner: IrAction,
}

impl ActionHandler for CheckedInput {
  fn call(&self, ctx: RequestCtx, mut input: snapfire_fsr_core::Value) -> futures_util::future::BoxFuture<'static, Result<snapfire_fsr_core::Value, ActionError>> {
    let ty = Type::Named(self.input.clone());
    self.contract.conform(&ty, &mut input);
    if let Err(e) = self.contract.check_value(&ty, &input, "input") {
      let error = ActionError::new(snapfire_fsr_runtime::FailureKind::Invalid, e.to_string());
      return Box::pin(async move { Err(error) });
    }
    self.inner.call(ctx, input)
  }
}

/// A memoizable source's key parts and what its cached calls tie its load to:
/// the tags of the cached methods and `cached` functions it calls, whether one
/// of them answers an identified call for itself and how long a request may
/// keep the load. A call to a method the data cache does not answer keeps
/// nothing; otherwise the shortest `ttl` of its cached calls and functions
/// bounds the entry.
struct LoadEntry {
  key: reach::MemoKey,
  tags: Vec<String>,
  keep: snapfire_fsr_runtime::Keep,
  /// Whether it reaches a cached function or a cached method, whose answer has a lifetime the load may not outlive.
  timed: bool,
}

impl LoadEntry {
  fn of(key: reach::MemoKey, reach: &reach::BodyReach, services: &Services, functions: &HashMap<String, FunctionEntry>) -> Self {
    use snapfire_fsr_runtime::Keep;
    let mut entry = Self { key, tags: Vec::new(), keep: Keep::Memo, timed: false };
    for function in reach.cached().filter_map(|id| functions.get(id)) {
      entry.timed = true;
      entry.tags.extend(function.tags.iter().cloned());
      entry.keep = match entry.keep {
        Keep::Memo => Keep::For(function.policy.ttl()),
        Keep::For(ttl) => Keep::For(ttl.min(function.policy.ttl())),
        other => other,
      };
    }
    let mut identified = false;
    for call in reach.calls() {
      let Some(policy) = services.cache_policy(&call.service, &call.method) else {
        entry.keep = Keep::Never;
        continue;
      };
      entry.timed = true;
      entry.tags.extend(policy.tags().iter().cloned());
      identified |= policy.scope() != snapfire_fsr_runtime::CacheScope::Shared;
      entry.keep = match entry.keep {
        Keep::Memo => Keep::For(policy.ttl()),
        Keep::For(ttl) => Keep::For(ttl.min(policy.ttl())),
        other => other,
      };
    }
    if identified {
      entry.key = entry.key.for_anonymous();
    }
    entry.tags.sort();
    entry.tags.dedup();
    entry
  }
}

/// Keys a load by its source, its locale and the value of every request part
/// its `BodyReach` reads, plus the generations of the tags its cached calls
/// read under, so a write to one of them is a miss. A source reading the
/// identity or calling a method that answers an identified call for itself
/// is keyed for an anonymous request alone.
struct ReachKeyer {
  sources: HashMap<String, LoadEntry>,
  tags: snapfire_fsr_runtime::Tags,
}

impl snapfire_fsr_runtime::LoadKeyer for ReachKeyer {
  fn key(&self, source: &snapfire_fsr_core::DataSourceId, ctx: &RequestCtx) -> Option<String> {
    let entry = self.sources.get(&source.0)?;
    let parts = entry.key.of(ctx)?;
    let mut key = format!("{}{}{parts}", source.0, ctx.locale.key_suffix());
    if !entry.tags.is_empty() {
      let mut generations = snapfire_fsr_core::CanonicalKey::new();
      self.tags.fold(&mut generations, &entry.tags);
      key.push_str(&format!("|tags={:016x}", generations.fingerprint()));
    }
    Some(key)
  }

  fn keep(&self, source: &snapfire_fsr_core::DataSourceId) -> snapfire_fsr_runtime::Keep {
    self.sources.get(&source.0).map_or(snapfire_fsr_runtime::Keep::Memo, |entry| entry.keep)
  }
}

/// A `cached` function's key parts, its policy and the tags it is kept under:
/// its policy's and those of the cached methods it calls.
struct FunctionEntry {
  key: reach::MemoKey,
  policy: snapfire_fsr_runtime::CachePolicy,
  tags: Vec<String>,
}

impl FunctionEntry {
  fn of(key: reach::MemoKey, policy: snapfire_fsr_runtime::CachePolicy, reach: &reach::BodyReach, services: &Services) -> Self {
    use snapfire_fsr_runtime::CacheScope;
    let mut tags = policy.tags().to_vec();
    let mut identified = false;
    for call in reach.calls() {
      if let Some(method) = services.cache_policy(&call.service, &call.method) {
        tags.extend(method.tags().iter().cloned());
        identified |= method.scope() != CacheScope::Shared;
      }
    }
    tags.sort();
    tags.dedup();
    let key = match policy.scope() {
      CacheScope::Subject => key.for_any_identity(),
      _ if identified => key.for_anonymous(),
      _ => key,
    };
    Self { key, policy, tags }
  }
}

/// Keys a call of a `cached` function by its id, the locale, the value of every
/// request part its body reads, the subject under `subject` scope, its
/// arguments and the generations of its tags. Under `private` scope an
/// identified call is not kept.
struct ReachFunctions {
  functions: Arc<HashMap<String, FunctionEntry>>,
  tags: snapfire_fsr_runtime::Tags,
}

impl snapfire_fsr_runtime::FunctionKeyer for ReachFunctions {
  fn key(&self, function: &str, args: &[snapfire_fsr_core::Value], ctx: &RequestCtx) -> Option<(String, std::time::Duration)> {
    use snapfire_fsr_runtime::CacheScope;
    let entry = self.functions.get(function)?;
    let identity = ctx.session.identity();
    let subject = match entry.policy.scope() {
      CacheScope::Shared => None,
      CacheScope::Subject => identity.map(|identity| identity.subject),
      _ if identity.is_some() => return None,
      _ => None,
    };
    let parts = entry.key.of(ctx)?;
    let mut key = snapfire_fsr_core::CanonicalKey::new();
    key.push_str(function).push_str(&ctx.locale.tag).push_str(&parts);
    match &subject {
      Some(subject) => key.push_u64(1).push_str(subject),
      None => key.push_u64(0),
    };
    key.push_u64(args.len() as u64);
    for arg in args {
      key.push_value(arg);
    }
    self.tags.fold(&mut key, &entry.tags);
    let hex: String = key.as_bytes().iter().map(|byte| format!("{byte:02x}")).collect();
    Some((hex, entry.policy.ttl()))
  }

  fn stale(&self, function: &str) -> Option<std::time::Duration> {
    self.functions.get(function)?.policy.stale()
  }
}

/// The route parameters a source reads: each by name or all of them.
enum ParamsRead {
  All,
  Named(Vec<String>),
}

impl ParamsRead {
  fn of(reach: &reach::BodyReach) -> Self {
    let mut named = Vec::new();
    for read in reach.reads() {
      match read {
        reach::Read::ParamsAll => return Self::All,
        reach::Read::Param(name) => named.push(name.clone()),
        _ => {}
      }
    }
    Self::Named(named)
  }

  fn contains(&self, name: &str) -> bool {
    match self {
      Self::All => true,
      Self::Named(names) => names.iter().any(|n| n == name),
    }
  }
}

/// Keys a node with children by its module and the route parameters its
/// source reads, so a layout survives a navigation that changes a parameter
/// it never looks at; a leaf keeps `DefaultKeyer`'s full key.
struct ReadsKeyer {
  reads: HashMap<String, ParamsRead>,
}

impl snapfire_fsr_runtime::SegmentKeyer for ReadsKeyer {
  fn key(&self, plan: &PlanNode, params: &snapfire_fsr_core::Params, query: &snapfire_fsr_core::Params) -> String {
    if plan.children.is_empty() {
      return snapfire_fsr_runtime::DefaultKeyer.key(plan, params, query);
    }
    let mut key = plan.module.to_string();
    let read = plan.data_source.as_ref().and_then(|s| self.reads.get(&s.0));
    let mut pairs: Vec<String> = params
      .iter()
      .filter(|(k, _)| read.is_some_and(|names| names.contains(k)))
      .map(|(k, v)| format!("{k}={v}"))
      .collect();
    pairs.sort_unstable();
    if !pairs.is_empty() {
      key.push('?');
      key.push_str(&pairs.join("&"));
    }
    key
  }
}

/// `Static::Dynamic` when a page or layout on the plan reads its
/// `csrf_token`, `csp_nonce`, `action_failure` or `action_notice` prop, `Anonymous` when one reads its `identity` prop and
/// none the token, `Fixed` when none reads either.
fn plan_reads_request_props(plan: &snapfire_fsr_core::PlanNode, components: &[(String, Component)]) -> Static {
  let module = plan.module.to_string();
  let mut class = Static::Fixed;
  for (_, component) in components.iter().filter(|(name, _)| *name == module) {
    for prop in HostProp::ALL.into_iter().filter(|prop| component.reads_prop(prop.name())) {
      class = class.max(prop.class());
    }
  }
  for (_, child) in &plan.children {
    class = class.max(plan_reads_request_props(child, components));
  }
  class
}

/// Records what every subtree under `node` reads of the request, by shape,
/// and returns the root's. A node reads what its source reads and what its
/// component reads of the `identity` and `csrf_token` props; the store keys
/// its component, or a component it places, reads are listed rather than
/// classed, since the memo key carries their values whoever seeds them. A
/// module the app cannot see through reads everything.
fn subtree_reads(node: &snapfire_fsr_core::PlanNode, source_class: &dyn Fn(&String) -> Static, components: &[(String, Component)], island_reads: &BTreeMap<String, Vec<String>>, reads: &mut Reads) -> SubtreeReads {
  let mut class = match &node.data_source {
    None => Static::Fixed,
    Some(source) => source_class(&source.0),
  };
  let module = node.module.to_string();
  let mut keys = Vec::new();
  let mut path = false;
  let mut query = false;
  let mut csrf = false;
  let mut nonce;
  let mut failure;
  let mut notice;
  match components.iter().find(|(name, _)| *name == module) {
    None => {
      class = Static::Dynamic;
      csrf = true;
      nonce = true;
      failure = true;
      notice = true;
    }
    Some((_, component)) => {
      nonce = component.reads_prop(HostProp::CspNonce.name());
      failure = component.reads_prop(HostProp::ActionFailure.name());
      notice = component.reads_prop(HostProp::ActionNotice.name());
      if component.reads_prop(HostProp::CsrfToken.name()) {
        class = Static::Dynamic;
        csrf = true;
      } else if nonce || failure || notice {
        class = Static::Dynamic;
      } else if component.reads_prop(HostProp::Identity.name()) {
        class = class.max(Static::Anonymous);
      }
      let mut seen = HashSet::new();
      store_keys_read(&module, components, island_reads, &mut seen, &mut keys);
      let mut seen = HashSet::new();
      path = renders_path(&module, components, &mut seen);
      let mut seen = HashSet::new();
      query = renders_query(&module, components, &mut seen);
    }
  }
  for (_, child) in &node.children {
    let below = subtree_reads(child, source_class, components, island_reads, reads);
    class = class.max(below.class);
    keys.extend(below.store_keys);
    path = path || below.path;
    query = query || below.query;
    csrf = csrf || below.csrf;
    nonce = nonce || below.nonce;
    failure = failure || below.failure;
    notice = notice || below.notice;
  }
  keys.sort();
  keys.dedup();
  let out = SubtreeReads::default().class(class).store_keys(keys).path(path).query(query).csrf(csrf).nonce(nonce).failure(failure).notice(notice);
  reads.insert(subtree_shape(node), out.clone());
  out
}

/// Every module `node` and the nodes under it render.
fn plan_modules(node: &PlanNode) -> Vec<String> {
  let mut out = vec![node.module.to_string()];
  for (_, child) in &node.children {
    out.extend(plan_modules(child));
  }
  out
}

/// The policy of every node under `plans` whose page or layout is marked `cached`, by plan `cache_key`. Refuses a `shared` one whose subtree reads anything per visitor, naming each read.
fn policies_by_key<'p>(
  plans: impl Iterator<Item = &'p PlanNode>,
  by_module: &HashMap<&str, &snapfire_fsr_runtime::CachePolicy>,
  reads: &Reads,
  reaches: &HashMap<String, reach::BodyReach>,
  lowered: &dyn Fn(&String) -> bool,
  components: &[(String, Component)],
) -> Result<HashMap<String, snapfire_fsr_runtime::CachePolicy>, BindError> {
  let unfixed_source = |name: &String| -> Vec<String> {
    match reaches.get(name).filter(|_| lowered(name)) {
      Some(reach) => reach.unfixed().map(|read| format!("{read} in the loader `{name}`")).collect(),
      None => vec![format!("the loader `{name}`, which the host cannot see into")],
    }
  };
  let mut out = HashMap::new();
  for plan in plans {
    policy_nodes(plan, &mut |node| {
      let (Some(key), Some(policy)) = (&node.cache_key, by_module.get(node.module.to_string().as_str())) else { return Ok(()) };
      if policy.scope() == snapfire_fsr_runtime::CacheScope::Shared && reads.get(&subtree_shape(node)).is_none_or(|r| r.class != Static::Fixed) {
        let mut why = Vec::new();
        unshared_reads(node, &unfixed_source, components, &mut why);
        why.dedup();
        return Err(BindError::UnsharedComponent { module: node.module.to_string(), reads: why.join(", ") });
      }
      out.insert(key.0.clone(), (*policy).clone());
      Ok(())
    })?;
  }
  Ok(out)
}

/// Calls `f` with `node` and every node under it.
fn policy_nodes(node: &PlanNode, f: &mut dyn FnMut(&PlanNode) -> Result<(), BindError>) -> Result<(), BindError> {
  f(node)?;
  for (_, child) in &node.children {
    policy_nodes(child, f)?;
  }
  Ok(())
}

/// Each read under `node` that keeps its render from serving everyone: what its loaders read past the route and what its components read of the request.
fn unshared_reads(node: &PlanNode, unfixed_source: &dyn Fn(&String) -> Vec<String>, components: &[(String, Component)], out: &mut Vec<String>) {
  if let Some(source) = &node.data_source {
    out.extend(unfixed_source(&source.0));
  }
  let module = node.module.to_string();
  match components.iter().find(|(name, _)| *name == module) {
    None => out.push(format!("`{module}`, which the host cannot see into")),
    Some((_, component)) => {
      for prop in HostProp::ALL.into_iter().filter(|prop| prop.class() != Static::Fixed) {
        if component.reads_prop(prop.name()) {
          out.push(format!("the `{}` prop in `{module}`", prop.name()));
        }
      }
    }
  }
  for (_, child) in &node.children {
    unshared_reads(child, unfixed_source, components, out);
  }
}

/// The outermost subtrees under `node` a build can render ahead of a request:
/// one with a memo key, a `Fixed` class, no deferred descendant and no store
/// key read that a source outside it seeds, since the build renders it with
/// its own seeds alone and the key must match a request's. A subtree with a
/// render policy below its root is left out. So is one whose own policy is
/// not `shared` with a `stale` window, since only a stale entry ends.
fn renderable_subtrees(node: &PlanNode, pattern: &str, on_route: &[String], seeders: &HashMap<String, Option<Vec<String>>>, reads: &Reads, policies: &HashMap<String, snapfire_fsr_runtime::CachePolicy>, out: &mut Vec<(String, PlanNode)>) {
  fn has_deferred(node: &PlanNode) -> bool {
    node.children.iter().any(|(_, c)| c.deferred || has_deferred(c))
  }
  fn has_policy(node: &PlanNode, policies: &HashMap<String, snapfire_fsr_runtime::CachePolicy>) -> bool {
    node.cache_key.as_ref().is_some_and(|key| policies.contains_key(&key.0)) || node.children.iter().any(|(_, c)| has_policy(c, policies))
  }
  let own = node.cache_key.as_ref().and_then(|key| policies.get(&key.0));
  let kept_as_built = own.is_none_or(|policy| policy.scope() == snapfire_fsr_runtime::CacheScope::Shared && policy.stale().is_some()) && !node.children.iter().any(|(_, c)| has_policy(c, policies));
  let entry = reads.get(&subtree_shape(node));
  if node.cache_key.is_some() && entry.is_some_and(|r| r.class == Static::Fixed) && !has_deferred(node) && kept_as_built {
    let inside = declared_sources(node);
    let seeded_outside = entry.unwrap().store_keys.iter().any(|key| {
      on_route.iter().filter(|source| !inside.contains(source)).any(|source| match seeders.get(source) {
        None => false,
        Some(None) => true,
        Some(Some(keys)) => keys.contains(key),
      })
    });
    if !seeded_outside {
      out.push((pattern.to_owned(), node.clone()));
      return;
    }
  }
  for (_, child) in &node.children {
    renderable_subtrees(child, pattern, on_route, seeders, reads, policies, out);
  }
}

/// The plan's derive rows, each derived source before the key it feeds.
fn derive_order(rows: Vec<snapfire_fsr_plan::DeriveEntry>) -> Vec<snapfire_fsr_plan::DeriveEntry> {
  let order = snapfire_fsr_runtime::store::derive_order(rows.iter().map(|row| Derived::new(row.key.clone(), row.sources.clone(), None)).collect());
  let mut rows = rows;
  order.iter().filter_map(|derived| rows.iter().position(|row| row.key == derived.key).map(|at| rows.remove(at))).collect()
}

/// Adds to `keys` the sources of every derived key in it, transitively: a
/// derived value is computed from them, so a render reading it reads them.
fn derived_sources(keys: &mut Vec<String>, derives: &[snapfire_fsr_plan::DeriveEntry]) {
  let mut at = 0;
  while at < keys.len() {
    if let Some(row) = derives.iter().find(|row| row.key == keys[at]) {
      for source in &row.sources {
        if !keys.contains(source) {
          keys.push(source.clone());
        }
      }
    }
    at += 1;
  }
  keys.sort();
}

/// The store keys `module`'s component reads, and every component it places
/// reads, transitively.
fn store_keys_read(module: &str, components: &[(String, Component)], island_reads: &BTreeMap<String, Vec<String>>, seen: &mut HashSet<String>, out: &mut Vec<String>) {
  if !seen.insert(module.to_owned()) {
    return;
  }
  let Some((_, component)) = components.iter().find(|(name, _)| name == module) else {
    out.extend(island_reads.get(module).into_iter().flatten().cloned());
    return;
  };
  component.visit(&mut |e| {
    if let Expr::Store(key) = e {
      out.push(key.clone());
    }
  });
  let mut placed = Vec::new();
  placed_modules(&component.render, &mut placed);
  for module in placed {
    store_keys_read(&module, components, island_reads, seen, out);
  }
}

/// Whether `module`, or a component it places, renders the path the request
/// matched. A `<Link>` does, to mark itself the page being shown.
fn renders_path(module: &str, components: &[(String, Component)], seen: &mut HashSet<String>) -> bool {
  if !seen.insert(module.to_owned()) {
    return false;
  }
  let Some((_, component)) = components.iter().find(|(name, _)| name == module) else { return false };
  let mut found = false;
  component.visit(&mut |e| {
    if matches!(e, Expr::Path | Expr::Document) {
      found = true;
    }
  });
  if found {
    return true;
  }
  let mut placed = Vec::new();
  placed_modules(&component.render, &mut placed);
  placed.iter().any(|module| renders_path(module, components, seen))
}

/// Whether `module` or a component it places renders the request's query.
fn renders_query(module: &str, components: &[(String, Component)], seen: &mut HashSet<String>) -> bool {
  if !seen.insert(module.to_owned()) {
    return false;
  }
  let Some((_, component)) = components.iter().find(|(name, _)| name == module) else { return false };
  let mut found = false;
  component.visit(&mut |e| {
    if matches!(e, Expr::Query(_) | Expr::QueryAll) {
      found = true;
    }
  });
  if found {
    return true;
  }
  let mut placed = Vec::new();
  placed_modules(&component.render, &mut placed);
  placed.iter().any(|module| renders_query(module, components, seen))
}

fn placed_modules(tmpl: &Tmpl, out: &mut Vec<String>) {
  match tmpl {
    Tmpl::Text(_) | Tmpl::Marker(_) | Tmpl::Outlet { .. } | Tmpl::Html(_) | Tmpl::Expr(_) | Tmpl::Slot(_) => {}
    Tmpl::Element { children, .. } | Tmpl::Fragment(children) | Tmpl::Place { children, .. } | Tmpl::Baked { children, .. } => children.iter().for_each(|c| placed_modules(c, out)),
    Tmpl::If { then, r#else, .. } => {
      placed_modules(then, out);
      if let Some(e) = r#else {
        placed_modules(e, out);
      }
    }
    Tmpl::For { body, .. } => placed_modules(body, out),
    Tmpl::Let { then, .. } => placed_modules(then, out),
    Tmpl::Component { module, children, .. } | Tmpl::Island { module, children, .. } => {
      out.push(module.clone());
      children.iter().for_each(|c| placed_modules(c, out));
    }
  }
}

fn declared_sources(plan: &snapfire_fsr_core::PlanNode) -> Vec<String> {
  let mut out = Vec::new();
  fn walk(plan: &snapfire_fsr_core::PlanNode, out: &mut Vec<String>) {
    if let Some(source) = &plan.data_source {
      out.push(source.0.clone());
    }
    for (_, child) in &plan.children {
      walk(child, out);
    }
  }
  walk(plan, &mut out);
  out
}
