//! The contract an extension is written against: where it may run, what a
//! call runs under, how it fails and the helpers that read its arguments.
//! The registry and the standard library live in `snapfire_fsr_ir`.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::message::Message;
use crate::Value;

/// Defines `FailureKind` from one list, every lookup a `match` the compiler
/// turns into a jump table or a short run of comparisons.
macro_rules! failure_kinds {
  ($($kind:ident = $name:literal, $status:literal;)*) => {
    /// The failure shapes a UI has to render, so no application re-invents the
    /// mapping: one kind per HTTP error status, 4xx for the request's own fault and
    /// 5xx for the server's. `Invalid` is 400, `Unavailable` 503 and `Timeout` 504.
    /// The statuses are the 4xx and 5xx ones the IANA HTTP status code registry
    /// assigns; 418 is reserved there and has no kind.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    #[non_exhaustive]
    pub enum FailureKind {
      $(#[doc = concat!(stringify!($status), ", `", $name, "`.")] $kind,)*
    }

    impl FailureKind {
      /// Every kind, in status order.
      pub const ALL: &'static [FailureKind] = &[$(FailureKind::$kind),*];

      /// The name a body, a payload and `fail(kind, message)` spell it with.
      pub fn as_str(&self) -> &'static str {
        match self { $(FailureKind::$kind => $name,)* }
      }

      pub fn http_status(&self) -> u16 {
        match self { $(FailureKind::$kind => $status,)* }
      }

      /// The kind `name` spells, `None` for a name that is not one.
      pub fn from_name(name: &str) -> Option<FailureKind> {
        match name {
          $($name => Some(FailureKind::$kind),)*
          _ => None,
        }
      }

      /// The kind for an HTTP status: its own, else `Invalid` for a 4xx no kind
      /// names and `Internal` for anything else.
      pub fn from_status(status: u16) -> FailureKind {
        match status {
          $($status => FailureKind::$kind,)*
          400..=499 => FailureKind::Invalid,
          _ => FailureKind::Internal,
        }
      }
    }
  };
}

failure_kinds! {
  Invalid = "invalid", 400;
  Unauthorized = "unauthorized", 401;
  PaymentRequired = "payment_required", 402;
  Forbidden = "forbidden", 403;
  NotFound = "not_found", 404;
  MethodNotAllowed = "method_not_allowed", 405;
  NotAcceptable = "not_acceptable", 406;
  ProxyAuthenticationRequired = "proxy_authentication_required", 407;
  RequestTimeout = "request_timeout", 408;
  Conflict = "conflict", 409;
  Gone = "gone", 410;
  LengthRequired = "length_required", 411;
  PreconditionFailed = "precondition_failed", 412;
  ContentTooLarge = "content_too_large", 413;
  UriTooLong = "uri_too_long", 414;
  UnsupportedMediaType = "unsupported_media_type", 415;
  RangeNotSatisfiable = "range_not_satisfiable", 416;
  ExpectationFailed = "expectation_failed", 417;
  MisdirectedRequest = "misdirected_request", 421;
  UnprocessableContent = "unprocessable_content", 422;
  Locked = "locked", 423;
  FailedDependency = "failed_dependency", 424;
  TooEarly = "too_early", 425;
  UpgradeRequired = "upgrade_required", 426;
  PreconditionRequired = "precondition_required", 428;
  TooManyRequests = "too_many_requests", 429;
  RequestHeaderFieldsTooLarge = "request_header_fields_too_large", 431;
  UnavailableForLegalReasons = "unavailable_for_legal_reasons", 451;
  Internal = "internal", 500;
  NotImplemented = "not_implemented", 501;
  BadGateway = "bad_gateway", 502;
  Unavailable = "unavailable", 503;
  Timeout = "timeout", 504;
  HttpVersionNotSupported = "http_version_not_supported", 505;
  VariantAlsoNegotiates = "variant_also_negotiates", 506;
  InsufficientStorage = "insufficient_storage", 507;
  LoopDetected = "loop_detected", 508;
  NotExtended = "not_extended", 510;
  NetworkAuthenticationRequired = "network_authentication_required", 511;
}

impl FailureKind {
  /// A 4xx: the request's own fault.
  pub fn is_client_error(&self) -> bool {
    (400..500).contains(&self.http_status())
  }

  /// A 5xx: the server's fault.
  pub fn is_server_error(&self) -> bool {
    self.http_status() >= 500
  }
}

/// A failed call. Displays as `kind: message`.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Fail {
  pub kind: FailureKind,
  pub message: String,
  /// What a `throw` threw, which a `catch` binds; `None` for a failure the interpreter or a call raised.
  pub thrown: Option<Box<Value>>,
  /// The service call that failed, `service.method`, when a call raised it.
  pub call: Option<String>,
}

impl Fail {
  pub fn new(kind: FailureKind, message: impl Into<String>) -> Self {
    Self { kind, message: message.into(), thrown: None, call: None }
  }

  /// This failure as the one `call`, `service.method`, answered with.
  pub fn with_call(mut self, call: impl Into<String>) -> Self {
    self.call = Some(call.into());
    self
  }

  /// This failure as the throw of `value`.
  pub fn with_thrown(mut self, value: Value) -> Self {
    self.thrown = Some(Box::new(value));
    self
  }

  /// A failure of kind [`FailureKind::Internal`].
  pub fn internal(message: impl Into<String>) -> Self {
    Self::new(FailureKind::Internal, message)
  }
}

impl std::fmt::Display for Fail {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    write!(f, "{}: {}", self.kind.as_str(), self.message)
  }
}

impl std::error::Error for Fail {}

/// What a service call fails with: the kind, the service and method that
/// were called and the reason.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ServiceError {
  pub kind: FailureKind,
  pub service: String,
  pub method: String,
  pub message: String,
}

impl ServiceError {
  pub fn new(
    kind: FailureKind,
    service: impl Into<String>,
    method: impl Into<String>,
    message: impl Into<String>,
  ) -> Self {
    Self {
      kind,
      service: service.into(),
      method: method.into(),
      message: message.into(),
    }
  }
}

impl std::fmt::Display for ServiceError {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    write!(f, "{}.{} failed ({}): {}", self.service, self.method, self.kind.as_str(), self.message)
  }
}

impl std::error::Error for ServiceError {}

/// Where a call may run. `Render`: on the server and in the browser, so it
/// must give the same answer in both. `Body`: on the server only, in a
/// loader, an action, a handler or middleware; refused on a component's
/// render path. `Terminal`: in a program that draws where it is viewed, with
/// no browser half, so a render may read the clock. `Later`: in a program
/// that keeps running after a handler returns, so a timer, an `await` or a
/// listener can run the rest of the handler later. `Process`: in a program
/// that starts processes, reads its environment and owns the screen. A
/// terminal page may use all five. A web page may use `Render` and `Body`
/// only; the build refuses the other three.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
  Render,
  Body,
  Terminal,
  Later,
  Process,
}

impl Reach {
  pub fn as_str(&self) -> &'static str {
    match self {
      Reach::Render => "render",
      Reach::Body => "body",
      Reach::Terminal => "terminal",
      Reach::Later => "later",
      Reach::Process => "process",
    }
  }

  /// Why a web page cannot use this reach, finishing "`x`, which ...". `None` for `Render` and `Body`.
  pub fn needs(&self) -> Option<&'static str> {
    match self {
      Reach::Render | Reach::Body => None,
      Reach::Terminal => Some("runs in a terminal page only"),
      Reach::Later => Some("needs a host that resumes a handler after its step"),
      Reach::Process => Some("needs a host with processes of its own"),
    }
  }
}

/// A TypeScript type, as a declaration of what FSR provides writes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ty {
  String,
  Number,
  Boolean,
  Unknown,
  Void,
  Undefined,
  /// A type the declaring file names or imports: `BoxProps`, `ReactElement`, a generic `T`.
  Named(&'static str),
  /// `{ a: T; b?: U }`.
  Object(&'static [Field]),
  Union(&'static [Ty]),
  /// `(a: T) => R`.
  Function(&'static [Field], &'static Ty),
  Promise(&'static Ty),
  Null,
  BigInt,
  /// `T[]`.
  Array(&'static Ty),
  /// `Record<string, T>`.
  Record(&'static Ty),
}

/// A field of an object type or a parameter of a function, `optional` when it may be left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field {
  pub name: &'static str,
  pub ty: Ty,
  pub optional: bool,
}

impl Field {
  pub const fn required(name: &'static str, ty: Ty) -> Self {
    Self { name, ty, optional: false }
  }

  pub const fn optional(name: &'static str, ty: Ty) -> Self {
    Self { name, ty, optional: true }
  }
}

/// One signature of a function FSR provides with no TypeScript of its own: what it is for, its type parameters, its parameters and what it returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Signature {
  pub doc: &'static str,
  pub generics: &'static [&'static str],
  pub params: &'static [Field],
  pub returns: Ty,
}

impl Ty {
  /// The type as TypeScript writes it.
  pub fn typescript(&self) -> String {
    match self {
      Ty::String => "string".to_owned(),
      Ty::Number => "number".to_owned(),
      Ty::Boolean => "boolean".to_owned(),
      Ty::Unknown => "unknown".to_owned(),
      Ty::Void => "void".to_owned(),
      Ty::Undefined => "undefined".to_owned(),
      Ty::Named(name) => (*name).to_owned(),
      Ty::Object(fields) => format!("{{ {} }}", fields.iter().map(|f| format!("{};", f.typescript())).collect::<Vec<_>>().join(" ")),
      Ty::Union(members) => members.iter().map(Ty::typescript).collect::<Vec<_>>().join(" | "),
      Ty::Function(params, returns) => format!("({}) => {}", params.iter().map(Field::typescript).collect::<Vec<_>>().join(", "), returns.typescript()),
      Ty::Promise(inner) => format!("Promise<{}>", inner.typescript()),
      Ty::Null => "null".to_owned(),
      Ty::BigInt => "bigint".to_owned(),
      Ty::Array(inner) => format!("{}[]", inner.typescript()),
      Ty::Record(inner) => format!("Record<string, {}>", inner.typescript()),
    }
  }
}

impl Field {
  /// `name: T` or `name?: T`.
  pub fn typescript(&self) -> String {
    format!("{}{}: {}", self.name, if self.optional { "?" } else { "" }, self.ty.typescript())
  }
}

impl Signature {
  /// `export declare function name<T>(a: T): R;` under its doc comment.
  pub fn declare(&self, name: &str) -> String {
    let generics = match self.generics {
      [] => String::new(),
      names => format!("<{}>", names.join(", ")),
    };
    let params = self.params.iter().map(Field::typescript).collect::<Vec<_>>().join(", ");
    format!("/** {} */\nexport declare function {name}{generics}({params}): {};\n", self.doc, self.returns.typescript())
  }
}

/// What a call runs under: the request's locale in the application's
/// spelling, empty when nothing set one and the clock.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct Ambient {
  pub locale: String,
  pub now: i128,
  /// The message catalogs the host loaded, which `i18n.t` reads; `None`
  /// when the application has none.
  pub catalogs: Option<Arc<Catalogs>>,
  /// Where `file` resolves and what it may reach in a web host. `None` in a terminal program, where a path is the working directory's.
  pub files: Option<Arc<FileRoots>>,
  /// The values this request marked as server only, which no response to the browser may carry.
  pub taints: Taints,
  /// What holds a value against a contract type, from the host that has the contract. `None` where there is none, which leaves an answer unchecked.
  pub types: Option<TypeChecks>,
}

/// Holds a value against a contract type by its name: the value conformed to the type or why it is not one. `Item[]` names a list of `Item`.
#[derive(Clone)]
pub struct TypeChecks(Arc<dyn Fn(&str, Value) -> Result<Value, String> + Send + Sync>);

impl TypeChecks {
  pub fn new(check: impl Fn(&str, Value) -> Result<Value, String> + Send + Sync + 'static) -> Self {
    Self(Arc::new(check))
  }

  pub fn check(&self, name: &str, value: Value) -> Result<Value, String> {
    (self.0)(name, value)
  }
}

impl std::fmt::Debug for TypeChecks {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.write_str("TypeChecks")
  }
}

impl PartialEq for TypeChecks {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

impl Eq for TypeChecks {}

/// The values one request marked as server only, each with the reason given. A clone shares the list.
#[derive(Debug, Clone, Default)]
pub struct Taints(Arc<parking_lot::Mutex<Vec<(String, String)>>>);

impl Taints {
  /// The fewest characters a marked string holds. A shorter one could stand in ordinary text, where finding it would refuse a response that carries no secret.
  pub const SHORTEST: usize = 8;

  /// Marks `text` as server only for `why`. Refused when it is shorter than [`Self::SHORTEST`] characters.
  pub fn mark(&self, text: &str, why: &str) -> Result<(), Fail> {
    if text.chars().count() < Self::SHORTEST {
      return Err(Fail::new(FailureKind::Internal, format!("taint marks a string of at least {} characters; a shorter one could appear in ordinary text", Self::SHORTEST)));
    }
    let mut held = self.0.lock();
    if !held.iter().any(|(marked, _)| marked == text) {
      held.push((text.to_owned(), why.to_owned()));
    }
    Ok(())
  }

  /// Marks each of `marks`, strings another list already took, keeping the first reason a string was marked for.
  pub fn extend(&self, marks: impl IntoIterator<Item = (String, String)>) {
    let mut held = self.0.lock();
    for (text, why) in marks {
      if !held.iter().any(|(marked, _)| *marked == text) {
        held.push((text, why));
      }
    }
  }

  /// Each marked string with its reason, in the order they were marked.
  pub fn marked(&self) -> Vec<(String, String)> {
    self.0.lock().clone()
  }

  /// The marks whose string `data` holds, whole or inside a longer string, in a value or a key at any depth.
  pub fn held_in(&self, data: &crate::ValueMap) -> Vec<(String, String)> {
    let marked = self.marked();
    if marked.is_empty() {
      return Vec::new();
    }
    let mut texts: Vec<&str> = Vec::new();
    let mut waiting: Vec<&Value> = Vec::new();
    for (key, value) in data.iter() {
      texts.push(key.as_str());
      waiting.push(value);
    }
    while let Some(held) = waiting.pop() {
      match held {
        Value::Str(text) => texts.push(text.as_str()),
        Value::Map(map) => {
          for (key, value) in map.iter() {
            texts.push(key.as_str());
            waiting.push(value);
          }
        }
        Value::Seq(items) => waiting.extend(items.iter()),
        Value::Variant { payload: Some(payload), .. } => waiting.push(payload),
        _ => {}
      }
    }
    marked.into_iter().filter(|(text, _)| texts.iter().any(|held| held.contains(text.as_str()))).collect()
  }

  pub fn len(&self) -> usize {
    self.0.lock().len()
  }

  pub fn is_empty(&self) -> bool {
    self.0.lock().is_empty()
  }
}

impl PartialEq for Taints {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

impl Eq for Taints {}

/// The service a body's `fetch(url, init)` calls through the service layer. Its one method takes `url` and `init`.
pub const FETCH_SERVICE: &str = "fetch";
pub const FETCH_METHOD: &str = "request";

/// The directories a web host's bodies read and write. A relative path is resolved against `base`, the application's directory. A path outside every root and every grant is refused once links are followed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRoots {
  base: std::path::PathBuf,
  roots: Vec<std::path::PathBuf>,
  grants: FileGrants,
}

impl FileRoots {
  /// `roots` relative to `base` or absolute, with no grants.
  pub fn new(base: impl Into<std::path::PathBuf>, roots: Vec<std::path::PathBuf>) -> Self {
    let base = base.into();
    let roots = roots.into_iter().map(|root| lexical(&base.join(root))).collect();
    Self { base, roots, grants: FileGrants::default() }
  }

  /// These roots reaching what `grants` holds too, a list shared with whoever grants.
  pub fn with_grants(mut self, grants: FileGrants) -> Self {
    self.grants = grants;
    self
  }

  pub fn roots(&self) -> &[std::path::PathBuf] {
    &self.roots
  }

  pub fn grants(&self) -> &FileGrants {
    &self.grants
  }

  /// `path` resolved against the application, when it falls under a root or a grant once links are followed; why not otherwise.
  pub fn place(&self, what: &str, path: &str) -> Result<std::path::PathBuf, Fail> {
    let placed = lexical(&self.base.join(path));
    let real = real_ancestor(&placed);
    if self.grants.reaches(&real) {
      return Ok(placed);
    }
    let named: Vec<String> = self.roots.iter().map(|root| root.strip_prefix(&self.base).unwrap_or(root).to_string_lossy().into_owned()).collect();
    if self.roots.is_empty() {
      return Err(Fail::new(FailureKind::Forbidden, format!("{what}({path:?}): no `[files] roots` in the configuration, so this host reads and writes no files; name the directories under `[files]`")));
    }
    let inside = self.roots.iter().any(|root| real.starts_with(real_ancestor(root)));
    if inside {
      Ok(placed)
    } else {
      Err(Fail::new(FailureKind::Forbidden, format!("{what}({path:?}) is outside the directories `[files] roots` names ({}); add its directory there", named.join(", "))))
    }
  }
}

/// The paths a person chose outside the roots, in a dialog or by opening them with the application: a file is reached alone, a folder with everything under it. A clone shares the list. Two are equal when they share it.
#[derive(Clone, Default)]
pub struct FileGrants(Arc<parking_lot::RwLock<Granted>>);

#[derive(Default)]
struct Granted {
  paths: Vec<std::path::PathBuf>,
  listeners: Vec<Arc<dyn Fn(&std::path::Path, bool) + Send + Sync>>,
}

impl FileGrants {
  /// Grants `path`, absolute, with links followed as far as it exists. Each listener hears it with `true` when it was not granted already.
  pub fn grant(&self, path: &std::path::Path) {
    let real = real_ancestor(&lexical(path));
    let listeners = {
      let mut held = self.0.write();
      if held.paths.contains(&real) {
        return;
      }
      held.paths.push(real.clone());
      held.listeners.clone()
    };
    listeners.iter().for_each(|listener| listener(&real, true));
  }

  /// Takes back the grant of `path`. A grant of something under it stays. Each listener hears it with `false` when it was granted.
  pub fn revoke(&self, path: &std::path::Path) {
    let real = real_ancestor(&lexical(path));
    let listeners = {
      let mut held = self.0.write();
      let before = held.paths.len();
      held.paths.retain(|granted| *granted != real);
      if held.paths.len() == before {
        return;
      }
      held.listeners.clone()
    };
    listeners.iter().for_each(|listener| listener(&real, false));
  }

  /// Each granted path, links followed, in the order granted.
  pub fn granted(&self) -> Vec<std::path::PathBuf> {
    self.0.read().paths.clone()
  }

  /// Calls `listener` with each path granted, `true`, or taken back, `false`, from now on: how a list made in one process reaches a host in another.
  pub fn on_change(&self, listener: impl Fn(&std::path::Path, bool) + Send + Sync + 'static) {
    self.0.write().listeners.push(Arc::new(listener));
  }

  fn reaches(&self, real: &std::path::Path) -> bool {
    self.0.read().paths.iter().any(|granted| real.starts_with(granted))
  }
}

impl std::fmt::Debug for FileGrants {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_tuple("FileGrants").field(&self.0.read().paths).finish()
  }
}

impl PartialEq for FileGrants {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

impl Eq for FileGrants {}

/// `path` with `.` dropped and `..` taken off what precedes it, without touching the disk.
fn lexical(path: &std::path::Path) -> std::path::PathBuf {
  let mut out = std::path::PathBuf::new();
  for part in path.components() {
    match part {
      std::path::Component::ParentDir => {
        out.pop();
      }
      std::path::Component::CurDir => {}
      other => out.push(other),
    }
  }
  out
}

/// `path` with links followed through its longest existing ancestor, the rest appended as written.
fn real_ancestor(path: &std::path::Path) -> std::path::PathBuf {
  let mut existing = path.to_path_buf();
  let mut rest = Vec::new();
  loop {
    if let Ok(real) = existing.canonicalize() {
      let mut out = real;
      for part in rest.iter().rev() {
        out.push(part);
      }
      return out;
    }
    match (existing.file_name().map(|n| n.to_os_string()), existing.parent().map(|p| p.to_path_buf())) {
      (Some(name), Some(parent)) => {
        rest.push(name);
        existing = parent;
      }
      _ => return path.to_path_buf(),
    }
  }
}

impl Ambient {
  pub fn locale(mut self, locale: String) -> Self {
    self.locale = locale;
    self
  }

  pub fn now(mut self, now: i128) -> Self {
    self.now = now;
    self
  }

  pub fn catalogs(mut self, catalogs: Option<Arc<Catalogs>>) -> Self {
    self.catalogs = catalogs;
    self
  }

  pub fn files(mut self, files: Option<Arc<FileRoots>>) -> Self {
    self.files = files;
    self
  }

  pub fn taints(mut self, taints: Taints) -> Self {
    self.taints = taints;
    self
  }

  pub fn types(mut self, types: Option<TypeChecks>) -> Self {
    self.types = types;
    self
  }
}

impl Ambient {
  /// The locale as BCP 47, `fr-FR` for `fr_FR`; `en` when none is set. The
  /// browser half converts the same way.
  pub fn bcp47(&self) -> String {
    if self.locale.is_empty() { crate::context::DEFAULT_LOCALE.to_owned() } else { self.locale.replace('_', "-") }
  }
}

/// One locale's messages, by dotted key.
pub type Table = BTreeMap<String, Message>;

/// A locale tag as a table is keyed: lowercased with `-` as `_`, so `fr-FR`, `fr_FR` and `fr_fr` are one locale.
pub fn tag_key(tag: &str) -> String {
  tag.trim().to_ascii_lowercase().replace('-', "_")
}

/// Message catalogs: one table of dotted keys to messages per locale, which
/// `i18n.t` reads under the ambient locale. Every locale's table is held
/// merged over the default locale's, so a key the locale lacks reads as the
/// default's and the table the browser receives answers exactly as the
/// server does.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Catalogs {
  default: String,
  /// Per locale by its [`tag_key`], the default's table with the locale's own laid over it.
  merged: BTreeMap<String, Arc<Table>>,
  /// `merged` as JSON with each message in the form [`Message::to_wire`] writes, the text a document or a payload carries.
  json: BTreeMap<String, Arc<str>>,
  /// Per locale, how many keys its own file held.
  own: BTreeMap<String, usize>,
}

impl Catalogs {
  /// `tables` by locale tag as the application spells it; `default` is the
  /// locale whose table fills in for every other. A tag is found whatever its case or separator. Two tables whose tags are one locale are one too many: the later one in `tables` is kept.
  pub fn from_tables(default: impl Into<String>, tables: BTreeMap<String, Table>) -> Self {
    let default = default.into();
    let base = tables.iter().find(|(tag, _)| tag_key(tag) == tag_key(&default)).map(|(_, table)| table.clone()).unwrap_or_default();
    let mut merged = BTreeMap::new();
    let mut json = BTreeMap::new();
    let mut own = BTreeMap::new();
    for (tag, table) in tables {
      own.insert(tag.clone(), table.len());
      let mut whole = base.clone();
      whole.extend(table);
      let wire: serde_json::Map<String, serde_json::Value> = whole.iter().map(|(key, message)| (key.clone(), message.to_wire())).collect();
      json.insert(tag_key(&tag), Arc::from(serde_json::to_string(&wire).expect("a message table serialises").as_str()));
      merged.insert(tag_key(&tag), Arc::new(whole));
    }
    Self { default, merged, json, own }
  }

  /// These catalogs with what a document carries cut to `keys`, the messages the application's browser code names. The host's own `t` reads every message still. With no key a document carries no table.
  pub fn carrying(mut self, keys: &std::collections::BTreeSet<String>) -> Self {
    self.json = self
      .merged
      .iter()
      .filter_map(|(tag, table)| {
        let wire: serde_json::Map<String, serde_json::Value> = table.iter().filter(|(key, _)| keys.contains(*key)).map(|(key, message)| (key.clone(), message.to_wire())).collect();
        (!wire.is_empty()).then(|| (tag.clone(), Arc::from(serde_json::to_string(&wire).expect("a message table serialises").as_str())))
      })
      .collect();
    self
  }

  pub fn is_empty(&self) -> bool {
    self.merged.is_empty()
  }

  pub fn default_tag(&self) -> &str {
    &self.default
  }

  /// Every locale with a table and how many keys its own file held, by tag.
  pub fn rows(&self) -> Vec<(String, usize)> {
    self.own.iter().map(|(tag, n)| (tag.clone(), *n)).collect()
  }

  /// The merged table for `tag` or the default locale's when `tag` has none.
  pub fn table(&self, tag: &str) -> Option<&Arc<Table>> {
    self.merged.get(&tag_key(tag)).or_else(|| self.merged.get(&tag_key(&self.default)))
  }

  /// What a document in `tag` carries, as JSON: `table`, cut to the keys [`Catalogs::carrying`] was given. None when that is nothing.
  pub fn json(&self, tag: &str) -> Option<Arc<str>> {
    self.json.get(&tag_key(tag)).or_else(|| self.json.get(&tag_key(&self.default))).cloned()
  }

  /// The table of `tag` cut to `keys`, as JSON with each message in the form [`Message::to_wire`] writes. None when it holds none of them.
  pub fn cut(&self, tag: &str, keys: &std::collections::BTreeSet<String>) -> Option<String> {
    let wire: serde_json::Map<String, serde_json::Value> = self.table(tag)?.iter().filter(|(key, _)| keys.contains(*key)).map(|(key, message)| (key.clone(), message.to_wire())).collect();
    (!wire.is_empty()).then(|| serde_json::to_string(&wire).expect("a message table serialises"))
  }

  pub fn lookup(&self, tag: &str, key: &str) -> Option<&Message> {
    self.table(tag)?.get(key)
  }

  /// The message under `key` as text with each plain argument left as written, `{name}`: what a document's title and its template read. None for a message that formats a value, chooses a case or holds a tag.
  pub fn text(&self, tag: &str, key: &str) -> Option<String> {
    self.lookup(tag, key)?.plain()
  }
}

/// The name a failure gives a value's kind.
pub fn kind_name(value: &Value) -> &'static str {
  match value {
    Value::Null => "null",
    Value::Undefined => "undefined",
    Value::Bool(_) => "bool",
    Value::Int(_) => "int",
    Value::UInt(_) => "uint",
    Value::F32(_) | Value::F64(_) => "float",
    Value::Str(_) => "string",
    Value::Bytes(_) => "bytes",
    Value::TypedArray(_) => "typed array",
    Value::Seq(_) => "array",
    Value::Map(_) => "object",
    Value::Variant { .. } => "variant",
    Value::Ref { .. } => "ref",
  }
}

/// An internal failure: `what wants wanted, got kind`.
pub fn type_error(what: &str, wanted: &str, got: &Value) -> Fail {
  Fail::internal(format!("{what} wants {wanted}, got {}", kind_name(got)))
}

/// A number argument as `f64`; `Int` and `UInt` included, since a BigInt
/// reaches an extension the way it reaches a builtin.
pub fn number(what: &str, args: &[Value], i: usize) -> Result<f64, Fail> {
  if let Some(ms) = args.get(i).and_then(crate::value::typed::date_ms) {
    return Ok(ms);
  }
  match args.get(i) {
    Some(Value::Int(n)) => Ok(*n as f64),
    Some(Value::UInt(n)) => Ok(*n as f64),
    Some(Value::F32(f)) => Ok(*f as f64),
    Some(Value::F64(f)) => Ok(*f),
    Some(other) => Err(type_error(what, "a number", other)),
    None => Err(Fail::internal(format!("{what} takes a number as argument {}", i + 1))),
  }
}

/// A string argument.
pub fn text<'a>(what: &str, args: &'a [Value], i: usize) -> Result<&'a str, Fail> {
  match args.get(i) {
    Some(Value::Str(s)) => Ok(s),
    Some(other) => Err(type_error(what, "a string", other)),
    None => Err(Fail::internal(format!("{what} takes a string as argument {}", i + 1))),
  }
}

/// An optional string argument: absent or `null` is `None`.
pub fn text_opt<'a>(what: &str, args: &'a [Value], i: usize) -> Result<Option<&'a str>, Fail> {
  match args.get(i) {
    None | Some(Value::Null | Value::Undefined) => Ok(None),
    Some(Value::Str(s)) => Ok(Some(s)),
    Some(other) => Err(type_error(what, "a string", other)),
  }
}

/// A field of an optional options object: `None` when the object or the
/// field is absent.
pub fn option<'a>(what: &str, args: &'a [Value], i: usize, field: &str) -> Result<Option<&'a Value>, Fail> {
  match args.get(i) {
    None | Some(Value::Null | Value::Undefined) => Ok(None),
    Some(Value::Map(map)) => Ok(map.get(field).filter(|v| !matches!(v, Value::Null | Value::Undefined))),
    Some(other) => Err(type_error(what, "an options object", other)),
  }
}
