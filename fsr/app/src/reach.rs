//! What a lowered body reads: the request parts by name, the identity and the
//! session, the clock and randomness, store keys, service calls and the calls
//! it cannot see into. Module constants and the helpers they hold are
//! followed. A loader's memo key and a function memo's are read from it.

use std::collections::{BTreeSet, HashSet};

use snapfire_fsr_core::context::{ContextField, Ties};
use snapfire_fsr_ir::ast::{writes_session, Consts};
use snapfire_fsr_ir::{body_visit, Body, Expr, Extensions, Reach, Stmt};
use snapfire_fsr_runtime::{RequestCtx, Static};
use snapfire_fsr_service::Contract;

/// What a walk looks a body's names up in. Each part left out reads as empty.
#[derive(Clone, Copy, Default)]
pub struct Within<'a> {
  consts: Option<&'a Consts>,
  contract: Option<&'a Contract>,
  extensions: Option<&'a Extensions>,
  bearer: &'a [String],
}

impl<'a> Within<'a> {
  pub fn new() -> Self {
    Self::default()
  }

  /// The module constants a `const` read is followed into.
  pub fn consts(mut self, consts: &'a Consts) -> Self {
    self.consts = Some(consts);
    self
  }

  /// The contract that says which methods write tags.
  pub fn contract(mut self, contract: &'a Contract) -> Self {
    self.contract = Some(contract);
    self
  }

  /// The extensions an `ext` call is answered by, the standard library included.
  pub fn extensions(mut self, extensions: &'a Extensions) -> Self {
    self.extensions = Some(extensions);
    self
  }

  /// The services whose calls carry the session's token.
  pub fn bearer(mut self, services: &'a [String]) -> Self {
    self.bearer = services;
    self
  }
}

/// One thing a body reads.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Read {
  Query(String),
  QueryAll,
  Param(String),
  ParamsAll,
  Path,
  /// The path of the page the document shows, the path matched outside an intercept.
  Document,
  Host,
  /// An intercepted navigation's own request.
  Address,
  /// The request's headers.
  Headers,
  /// The request's cookies.
  Cookies,
  /// A header or a cookie the body writes for the response.
  Reply,
  /// `identity` and the path read under it: `subject`, `claims` and what is below.
  Identity(Vec<String>),
  Session(String),
  SessionWrite,
  /// `now`, `Date.now()`, `performance.now()` and `Temporal.Now`.
  Clock,
  /// `crypto.random`, `crypto.randomUUID()` and `id.new`.
  Random,
  Store(String),
  Call(Call),
  Native { module: String, method: String },
  /// A standard member that reads the machine it runs on, such as `file.read` or `system.env`.
  Machine { module: String, name: String },
  /// An application extension, `module.name`, registered past render reach or not registered.
  Extension(String),
  /// A loader's input. A `meta` body's input is its loader's data, which is not a read.
  Input,
  /// A `cached` function the body calls, by its id. What the function reads is read too.
  Cached(String),
}

impl Read {
  /// The context field this is a read of, whole or by key.
  pub fn field(&self) -> Option<ContextField> {
    Some(match self {
      Read::Query(_) | Read::QueryAll => ContextField::Query,
      Read::Param(_) | Read::ParamsAll => ContextField::Params,
      Read::Path => ContextField::Path,
      Read::Host => ContextField::Host,
      Read::Address => ContextField::Address,
      Read::Headers => ContextField::Headers,
      Read::Cookies => ContextField::Cookies,
      Read::Reply => ContextField::Response,
      Read::Identity(_) => ContextField::Identity,
      Read::Session(_) => ContextField::Session,
      _ => return None,
    })
  }

  /// How much of the request this read alone ties a body to.
  pub fn class(&self) -> Static {
    if let Some(field) = self.field() {
      return match field.ties() {
        Ties::Nothing | Ties::Route => Static::Fixed,
        Ties::Visitor => Static::Anonymous,
        Ties::Request | Ties::Call => Static::Dynamic,
      };
    }
    match self {
      Read::Document | Read::Native { .. } | Read::Extension(_) | Read::Cached(_) => Static::Fixed,
      Read::Call(call) => if call.bearer { Static::Anonymous } else { Static::Fixed },
      _ => Static::Dynamic,
    }
  }
}

impl std::fmt::Display for Read {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match self {
      Read::Query(name) => write!(f, "the query key `{name}`"),
      Read::QueryAll => f.write_str("the whole query"),
      Read::Param(name) => write!(f, "the route parameter `{name}`"),
      Read::ParamsAll => f.write_str("every route parameter"),
      Read::Path => f.write_str("the path"),
      Read::Document => f.write_str("the document's path"),
      Read::Host => f.write_str("the host"),
      Read::Address => f.write_str("the intercepted navigation's address"),
      Read::Headers => f.write_str("the request's headers"),
      Read::Cookies => f.write_str("the request's cookies"),
      Read::Reply => f.write_str("a header or a cookie written for the response"),
      Read::Identity(path) if path.is_empty() => f.write_str("the identity"),
      Read::Identity(path) => write!(f, "`identity.{}`", path.join(".")),
      Read::Session(key) => write!(f, "the session key `{key}`"),
      Read::SessionWrite => f.write_str("a write to the session"),
      Read::Clock => f.write_str("the clock"),
      Read::Random => f.write_str("randomness"),
      Read::Store(key) => write!(f, "the store key `{key}`"),
      Read::Call(call) if call.writes => write!(f, "`{}.{}`, which writes tags", call.service, call.method),
      Read::Call(call) => write!(f, "`{}.{}`", call.service, call.method),
      Read::Native { module, method } => write!(f, "the native call `{module}.{method}`"),
      Read::Machine { module, name } => write!(f, "`{module}.{name}`, which reads the machine it runs on"),
      Read::Extension(name) => write!(f, "the extension `{name}`"),
      Read::Input => f.write_str("the input"),
      Read::Cached(id) => write!(f, "the cached function `{id}`"),
    }
  }
}

/// A `service.method` a body calls.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub struct Call {
  pub service: String,
  pub method: String,
  /// The contract names tags the method drops.
  pub writes: bool,
  /// The service carries the session's token.
  pub bearer: bool,
}

impl Call {
  pub fn new(service: impl Into<String>, method: impl Into<String>) -> Self {
    Self { service: service.into(), method: method.into(), writes: false, bearer: false }
  }

  pub fn writes(mut self, writes: bool) -> Self {
    self.writes = writes;
    self
  }

  pub fn bearer(mut self, bearer: bool) -> Self {
    self.bearer = bearer;
    self
  }
}

/// A request part a memo key carries the value of.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Part {
  Query(String),
  QueryAll,
  Param(String),
  ParamsAll,
  Path,
  Document,
  Host,
  Address,
}

/// Whether a body can be memoized.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Memo {
  Keyed(MemoKey),
  /// The reads no key can carry, in `Read` order.
  Refused(Vec<Read>),
}

/// The request parts a memoized body's key carries.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MemoKey {
  parts: Vec<Part>,
  anonymous: bool,
}

impl MemoKey {
  pub fn parts(&self) -> &[Part] {
    &self.parts
  }

  /// The key carries a value of the request, so a load for nobody in particular does not answer it.
  pub fn reads_request(&self) -> bool {
    !self.parts.is_empty()
  }

  /// The body reads the identity, so only a request with none is keyed.
  pub fn anonymous(&self) -> bool {
    self.anonymous
  }

  /// The same key, for an anonymous request only.
  pub fn for_anonymous(mut self) -> Self {
    self.anonymous = true;
    self
  }

  /// The same key for every request, identified or not: for a memo whose key carries the subject itself.
  pub fn for_any_identity(mut self) -> Self {
    self.anonymous = false;
    self
  }

  /// The parts' values in `ctx`, each length-prefixed, `|anon` first for an anonymous-only key. `None` for an anonymous-only key and a request with an identity.
  pub fn of(&self, ctx: &RequestCtx) -> Option<String> {
    if self.anonymous && ctx.session.identity().is_some() {
      return None;
    }
    let mut key = String::new();
    if self.anonymous {
      key.push_str("|anon");
    }
    for part in &self.parts {
      match part {
        Part::Query(name) => {
          key.push_str("|q.");
          key.push_str(name);
          value(&mut key, ctx.query.get(name).map(String::as_str));
        }
        Part::QueryAll => {
          key.push_str("|q*");
          pairs(&mut key, &ctx.query);
        }
        Part::Param(name) => {
          key.push_str("|p.");
          key.push_str(name);
          value(&mut key, ctx.params.get(name).map(String::as_str));
        }
        Part::ParamsAll => {
          key.push_str("|p*");
          pairs(&mut key, &ctx.params);
        }
        Part::Path => {
          key.push_str("|path");
          value(&mut key, Some(&ctx.path));
        }
        Part::Document => {
          key.push_str("|doc");
          value(&mut key, Some(ctx.document.as_deref().unwrap_or(&ctx.path)));
        }
        Part::Host => {
          key.push_str("|host");
          value(&mut key, ctx.host.as_deref());
        }
        Part::Address => {
          key.push_str("|addr");
          match &ctx.address {
            None => value(&mut key, None),
            Some(address) => {
              value(&mut key, Some(&address.path));
              pairs(&mut key, &address.params);
              pairs(&mut key, &address.query);
            }
          }
        }
      }
    }
    Some(key)
  }
}

fn value(key: &mut String, value: Option<&str>) {
  match value {
    None => key.push_str("=-"),
    Some(value) => {
      key.push_str(&format!("={}:", value.len()));
      key.push_str(value);
    }
  }
}

fn pairs(key: &mut String, params: &snapfire_fsr_core::Params) {
  let mut sorted: Vec<(&String, &String)> = params.iter().collect();
  sorted.sort();
  key.push_str(&format!("={}", sorted.len()));
  for (name, v) in sorted {
    key.push_str(&format!(":{}:", name.len()));
    key.push_str(name);
    value(key, Some(v));
  }
}

const CLOCK: [(&str, &str); 3] = [("time", "now"), ("time", "monotonic"), ("temporal", "now")];
const RANDOM: [(&str, &str); 3] = [("crypto", "random"), ("crypto", "uuid"), ("id", "new")];

/// Everything a body reads, its `meta` and the module constants either reaches included.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BodyReach {
  reads: BTreeSet<Read>,
}

impl BodyReach {
  pub fn of(body: &Body, meta: Option<&Body>, within: &Within<'_>) -> Self {
    let mut walk = Walk { within, reads: BTreeSet::new(), reached: Vec::new(), seen: HashSet::new() };
    walk.body(body, true);
    if let Some(meta) = meta {
      walk.body(meta, false);
    }
    Self { reads: walk.reads }
  }

  /// What a lowered function reads, a `cached` one's among them.
  pub fn of_function(function: &Expr, within: &Within<'_>) -> Self {
    Self::of(&vec![Stmt::Expr(function.clone())], None, within)
  }

  /// Every read, in `Read` order.
  pub fn reads(&self) -> impl Iterator<Item = &Read> {
    self.reads.iter()
  }

  /// Every `cached` function the body calls, by id.
  pub fn cached(&self) -> impl Iterator<Item = &str> {
    self.reads.iter().filter_map(|read| match read {
      Read::Cached(id) => Some(id.as_str()),
      _ => None,
    })
  }

  /// Every service call, by service and method.
  pub fn calls(&self) -> impl Iterator<Item = &Call> {
    self.reads.iter().filter_map(|read| match read {
      Read::Call(call) => Some(call),
      _ => None,
    })
  }

  /// `Fixed` when a prerender can answer the body: a route parameter, the path
  /// and the calls it cannot see into count as nothing. `Anonymous` when the
  /// identity and calls through a bearer service are its only other reads.
  /// `Dynamic` otherwise.
  pub fn class(&self) -> Static {
    self.reads.iter().fold(Static::Fixed, |class, read| class.max(read.class()))
  }

  /// Every read that makes the body more than `Fixed`, in `Read` order.
  pub fn unfixed(&self) -> impl Iterator<Item = &Read> {
    self.reads.iter().filter(|read| read.class() != Static::Fixed)
  }

  /// `Refused` naming the session, a store key, the clock, randomness, the
  /// input, a call to a method that writes and every call it cannot see into.
  /// `Keyed` otherwise, by every request part it reads and for an anonymous
  /// request alone when it reads the identity or calls a bearer service.
  pub fn memo(&self) -> Memo {
    let refused: Vec<Read> = self
      .reads
      .iter()
      .filter(|read| match read {
        Read::Session(_) | Read::SessionWrite | Read::Headers | Read::Cookies | Read::Reply | Read::Clock | Read::Random | Read::Store(_) | Read::Native { .. } | Read::Machine { .. } | Read::Extension(_) | Read::Input => true,
        Read::Call(call) => call.writes,
        _ => false,
      })
      .cloned()
      .collect();
    if !refused.is_empty() {
      return Memo::Refused(refused);
    }
    let parts = self
      .reads
      .iter()
      .filter_map(|read| match read {
        Read::Query(name) => Some(Part::Query(name.clone())),
        Read::QueryAll => Some(Part::QueryAll),
        Read::Param(name) => Some(Part::Param(name.clone())),
        Read::ParamsAll => Some(Part::ParamsAll),
        Read::Path => Some(Part::Path),
        Read::Document => Some(Part::Document),
        Read::Host => Some(Part::Host),
        Read::Address => Some(Part::Address),
        _ => None,
      })
      .collect();
    let anonymous = self.reads.iter().any(|read| matches!(read, Read::Identity(_)) || matches!(read, Read::Call(call) if call.bearer));
    Memo::Keyed(MemoKey { parts, anonymous })
  }
}

/// Each read, named for a message.
pub fn named(reads: &[Read]) -> String {
  reads.iter().map(Read::to_string).collect::<Vec<_>>().join(", ")
}

struct Walk<'w, 'a> {
  within: &'w Within<'a>,
  reads: BTreeSet<Read>,
  reached: Vec<String>,
  seen: HashSet<String>,
}

impl Walk<'_, '_> {
  fn body(&mut self, body: &Body, input_is_request: bool) {
    let mut found = Vec::new();
    if writes_session(body) {
      found.push(Read::SessionWrite);
    }
    body_visit(body, &mut |e| see(e, self.within, input_is_request, &mut found, &mut self.reached));
    self.reads.extend(found);
    while let Some(name) = self.reached.pop() {
      if !self.seen.insert(name.clone()) {
        continue;
      }
      let Some(expr) = self.within.consts.and_then(|consts| consts.get(&name)) else { continue };
      let mut found = Vec::new();
      let mut reached = Vec::new();
      expr.visit(&mut |e| see(e, self.within, input_is_request, &mut found, &mut reached));
      self.reads.extend(found);
      self.reached.append(&mut reached);
    }
  }
}

fn see(e: &Expr, within: &Within<'_>, input_is_request: bool, found: &mut Vec<Read>, reached: &mut Vec<String>) {
  let read = match e {
    Expr::Query(name) => Read::Query(name.clone()),
    Expr::QueryAll => Read::QueryAll,
    Expr::Param(name) => Read::Param(name.clone()),
    Expr::ParamsAll => Read::ParamsAll,
    Expr::Path => Read::Path,
    Expr::Document => Read::Document,
    Expr::Host => Read::Host,
    Expr::Address => Read::Address,
    Expr::Headers => Read::Headers,
    Expr::Cookies => Read::Cookies,
    Expr::Builtin { name: snapfire_fsr_ir::ast::Builtin::Reply, .. } => Read::Reply,
    Expr::Identity(path) => Read::Identity(path.clone()),
    Expr::Session(key) => Read::Session(key.clone()),
    Expr::Store(key) => Read::Store(key.clone()),
    Expr::Now => Read::Clock,
    Expr::Input if input_is_request => Read::Input,
    Expr::Call { service, method, .. } => Read::Call(Call {
      service: service.clone(),
      method: method.clone(),
      writes: within.contract.and_then(|contract| contract.method(service, method)).is_some_and(|m| !m.writes.is_empty()),
      bearer: within.bearer.contains(service),
    }),
    Expr::NativeCall { module, method, .. } => Read::Native { module: module.clone(), method: method.clone() },
    Expr::Memo { id, .. } => Read::Cached(id.clone()),
    Expr::Ext { module, name, .. } => match ext_read(module, name, within) {
      Some(read) => read,
      None => return,
    },
    Expr::Const(name) => {
      reached.push(name.clone());
      return;
    }
    Expr::Block(body) if writes_session(body) => Read::SessionWrite,
    _ => return,
  };
  found.push(read);
}

/// An `ext` call's read: a standard member by its table, an application's by the reach it was registered with.
fn ext_read(module: &str, name: &str, within: &Within<'_>) -> Option<Read> {
  let full = format!("{module}.{name}");
  let standard = snapfire_fsr_ir::standard_reach(module, name);
  let reach = within.extensions.and_then(|extensions| extensions.get(&full)).map(|ext| ext.reach).or(standard);
  match reach {
    Some(Reach::Render) => None,
    Some(reach) if Some(reach) == standard => {
      if !snapfire_fsr_ir::reads_request(module, name) {
        None
      } else if CLOCK.contains(&(module, name)) {
        Some(Read::Clock)
      } else if RANDOM.contains(&(module, name)) {
        Some(Read::Random)
      } else {
        Some(Read::Machine { module: module.to_owned(), name: name.to_owned() })
      }
    }
    _ => Some(Read::Extension(full)),
  }
}

