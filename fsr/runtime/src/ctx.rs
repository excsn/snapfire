use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use snapfire_fsr_core::{Params, Value, ValueMap};

use crate::services::ServiceHandle;

/// Who the request is, resolved by the session layer before anything loads.
/// Application code reads it; it never sees a token.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Identity {
  pub subject: String,
  pub claims: ValueMap,
}

impl Identity {
  /// The field of the identity's value that holds its subject.
  pub const SUBJECT: &'static str = "subject";
  /// The field of the identity's value that holds its claims.
  pub const CLAIMS: &'static str = "claims";

  pub fn new(subject: String, claims: ValueMap) -> Self {
    Self { subject, claims }
  }

  /// The identity as the fields a body reads and a session record keeps: `subject` and `claims`.
  pub fn fields(&self) -> ValueMap {
    let mut map = ValueMap::default();
    map.insert(Self::SUBJECT.to_owned(), Value::str(self.subject.as_str()));
    map.insert(Self::CLAIMS.to_owned(), Value::Map(self.claims.clone()));
    map
  }

  /// [`Identity::fields`] as a value.
  pub fn value(&self) -> Value {
    Value::Map(self.fields())
  }

  /// The identity `fields` holds: its text `subject` with its `claims`, which are empty when it has none. `None` when `subject` is not text.
  pub fn from_fields(fields: &ValueMap) -> Option<Self> {
    let subject = match fields.get(Self::SUBJECT) {
      Some(Value::Str(subject)) => subject.to_string(),
      _ => return None,
    };
    let claims = match fields.get(Self::CLAIMS) {
      Some(Value::Map(claims)) => claims.clone(),
      _ => ValueMap::default(),
    };
    Some(Self::new(subject, claims))
  }
}

#[derive(Debug, Default)]
struct SessionState {
  data: ValueMap,
  identity: Option<Identity>,
  dirty: bool,
  expires: u64,
  extended: bool,
}

/// The request's session, shared across loaders and actions. Mutation marks it
/// dirty; the session layer persists a dirty cell when the response starts.
/// `expires` is the one end the record, the cookie and the store follow, in
/// seconds since the Unix epoch; it moves only through `extend`.
/// Where a form post's failure waits for the render it redirected to. The name
/// is not one a schema can declare, so it never collides with an application's
/// own key.
pub const FAILURE_KEY: &str = "$failure";

/// What waits under [`FAILURE_KEY`] and a page receives as `action_failure`: the failure's kind, its message and the fields that were posted.
pub fn action_failure(kind: &str, message: &str, fields: ValueMap) -> Value {
  let mut failure = ValueMap::default();
  failure.insert("kind".to_owned(), Value::str(kind));
  failure.insert("message".to_owned(), Value::str(message));
  failure.insert("fields".to_owned(), Value::Map(fields));
  Value::Map(failure)
}
/// Where the notice an action left with `notice` waits for the next render, under the same rule as [`FAILURE_KEY`].
pub const NOTICE_KEY: &str = "$notice";

#[derive(Clone, Default)]
pub struct SessionCell(Arc<Mutex<SessionState>>);

impl SessionCell {
  pub fn new(data: ValueMap, identity: Option<Identity>) -> Self {
    Self(Arc::new(Mutex::new(SessionState {
      data,
      identity,
      dirty: false,
      expires: 0,
      extended: false,
    })))
  }

  /// The same cell with its end set, for the session layer at open; not an
  /// extension.
  pub fn expiring(self, at: u64) -> Self {
    self.0.lock().expires = at;
    self
  }

  /// Seconds since the Unix epoch after which the session is gone.
  pub fn expires(&self) -> u64 {
    self.0.lock().expires
  }

  /// Moves the end to `by` from now. The session layer then saves the record
  /// and sets the cookie again with the new `Max-Age`, whether or not anything
  /// else changed, so an application extends as seldom as it likes and a
  /// request that only reads writes nothing.
  pub fn extend(&self, by: Duration) {
    let mut state = self.0.lock();
    state.expires = unix_now() + by.as_secs();
    state.extended = true;
  }

  pub fn is_extended(&self) -> bool {
    self.0.lock().extended
  }

  pub fn get(&self, key: &str) -> Option<Value> {
    self.0.lock().data.get(key).cloned()
  }

  pub fn insert(&self, key: impl Into<String>, value: Value) {
    let mut state = self.0.lock();
    state.data.insert(key.into(), value);
    state.dirty = true;
  }

  pub fn remove(&self, key: &str) -> Option<Value> {
    let mut state = self.0.lock();
    let removed = state.data.shift_remove(key);
    if removed.is_some() {
      state.dirty = true;
    }
    removed
  }

  pub fn identity(&self) -> Option<Identity> {
    self.0.lock().identity.clone()
  }

  pub fn set_identity(&self, identity: Option<Identity>) {
    let mut state = self.0.lock();
    state.identity = identity;
    state.dirty = true;
  }

  /// Logout: drops data and identity in one dirty write.
  pub fn clear(&self) {
    let mut state = self.0.lock();
    state.data.clear();
    state.identity = None;
    state.dirty = true;
  }

  pub fn is_dirty(&self) -> bool {
    self.0.lock().dirty
  }

  /// The store holds what the cell holds, so only a later write is dirty.
  pub fn mark_saved(&self) {
    self.0.lock().dirty = false;
  }

  pub fn snapshot(&self) -> (ValueMap, Option<Identity>) {
    let state = self.0.lock();
    (state.data.clone(), state.identity.clone())
  }
}

/// Seconds since the Unix epoch, the clock every session end is read against.
pub fn unix_now() -> u64 {
  std::time::SystemTime::now()
    .duration_since(std::time::UNIX_EPOCH)
    .map(|d| d.as_secs())
    .unwrap_or(0)
}

/// The request's locale as the application spells it, `fr_FR` or `fr`,
/// resolved by the host before anything loads. The default locale leaves
/// segment keys and prerender paths unmarked, the way an unprefixed URL is.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Locale {
  pub tag: String,
  pub is_default: bool,
}

impl Locale {
  pub fn new(tag: impl Into<String>, is_default: bool) -> Self {
    Self {
      tag: tag.into(),
      is_default,
    }
  }

  /// The BCP 47 spelling, `fr-FR` for `fr_FR`: what `<html lang>` carries.
  pub fn hyphenated(&self) -> String {
    self.tag.replace('_', "-")
  }

  /// What a segment key carries for this locale: nothing for the default one.
  pub fn key_suffix(&self) -> String {
    if self.is_default || self.tag.is_empty() {
      String::new()
    } else {
      format!("@{}", self.tag)
    }
  }
}

impl Default for Locale {
  fn default() -> Self {
    Self {
      tag: String::new(),
      is_default: true,
    }
  }
}

/// The request the browser navigated to, on a render that is an intercept:
/// its path, locale prefix included, its params and its query. A layout the
/// document keeps loads under the document's request, so `RequestCtx::path`,
/// `params` and `query` are the document's there and this is the navigation's;
/// on the variant filling the slot the two are the same request.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Address {
  pub path: String,
  pub params: Params,
  pub query: Params,
}

impl Address {
  pub fn path(mut self, path: String) -> Self {
    self.path = path;
    self
  }

  pub fn params(mut self, params: Params) -> Self {
    self.params = params;
    self
  }

  pub fn query(mut self, query: Params) -> Self {
    self.query = query;
    self
  }
}

impl Address {
  pub fn value(&self) -> Value {
    let pairs = |params: &Params| Value::Map(params.iter().map(|(k, v)| (k.clone(), Value::str(v.clone()))).collect());
    let mut map = ValueMap::default();
    map.insert("path".to_owned(), Value::str(self.path.clone()));
    map.insert("params".to_owned(), pairs(&self.params));
    map.insert("query".to_owned(), pairs(&self.query));
    Value::Map(map)
  }
}

/// Everything a loader or action may know about the request: matched params,
/// the query, the path, the session, the locale, the CSRF token the page
/// should embed and the bound service handle. Serializable values only, per the boundary rules, plus the handle,
/// which is callable but carries nothing readable.
#[derive(Clone, Default)]
#[non_exhaustive]
pub struct RequestCtx {
  pub params: Params,
  /// The query string, decoded, one value per key with the last repeat
  /// winning. Keys starting with `__` are the runtime's own and are dropped.
  pub query: Params,
  /// The path the request matched, locale prefix included and query excluded.
  /// Every source on a plan reads the same one, which is what lets a layout
  /// or a parallel segment build a link that keeps the page open beside it.
  pub path: String,
  /// The path of the page the document is showing when this render is an
  /// intercept: the origin the navigator sent as `x-sf-from`, locale prefix
  /// stripped. `None` on any other request, where it is `path`.
  pub document: Option<String>,
  /// The navigation's own request when this render is an intercept, `None`
  /// otherwise. `ctx.address` in a body.
  pub address: Option<Address>,
  pub session: SessionCell,
  pub locale: Locale,
  /// The locales the application serves, `ctx.locales`, in the order `[locales]` declares them.
  /// The same on every request.
  pub locales: Vec<String>,
  /// The host the request named, already matched against `[server] hosts`.
  /// `None` when that key is unset, so nothing a client sends reaches a body
  /// unless the deployment listed it.
  pub host: Option<String>,
  /// `document.origin` as the host validated it at boot, `ctx.origin`. One
  /// value for the whole deployment, so a body reading it still prerenders.
  pub origin: Option<String>,
  /// The failure of a form post that redirected back here, `{kind, message}`,
  /// which every page and layout reads as its `action_failure` prop. Taken off
  /// the session by the render that shows it, so a reload does not show it
  /// again.
  pub failure: Option<Value>,
  /// The notice an action that succeeded left with `notice`, taken out of the session by the render that shows it.
  pub notice: Option<Value>,
  /// The deployment's `[public]` values, `ctx.config`. The same on every
  /// request, so a body reading only these still prerenders.
  pub config: ValueMap,
  pub csrf: CsrfHandle,
  /// The nonce this live response's policy names, a page's or layout's `csp_nonce` prop for an inline script of its own; `None` for a render a file or the memo keeps.
  pub csp_nonce: Option<String>,
  pub services: ServiceHandle,
  /// The application's own Rust, `ctx.native`. No wire, so no contract and no
  /// interceptors; the build read its shape off the Rust signature.
  pub natives: crate::natives::NativeHandle,
  /// Where a successful action sends its caller, `redirect(to)`: a form post
  /// is answered with a 303 there instead of back to its page.
  pub redirect: RedirectHandle,
  /// Middleware's `next`, set while a middleware runs; `None` everywhere else.
  pub next: Option<crate::NextHandle>,
  /// Work to run once the response is written, `after(fn)`. A clone shares the queue.
  pub after: AfterHandle,
  /// The values marked as server only, `taint(value, why)`. A clone shares the list.
  pub taints: snapfire_fsr_core::ext::Taints,
  /// What a `cached` function answered before, which a call reads first. Unbound by default, where every call runs.
  pub memo: crate::memo::FunctionMemo,
  /// The headers the request came with and what its bodies add to the response, `ctx.headers`, `ctx.cookies` and `ctx.response`.
  pub exchange: crate::exchange::Exchange,
}

/// The work a request left to run once its response is written. The host takes it when the response body is finished or dropped and spawns each piece.
#[derive(Clone, Default)]
pub struct AfterHandle(Arc<Mutex<Vec<futures_util::future::BoxFuture<'static, ()>>>>);

impl AfterHandle {
  pub fn push(&self, work: impl std::future::Future<Output = ()> + Send + 'static) {
    self.0.lock().push(Box::pin(work));
  }

  /// Everything queued so far, leaving the queue empty.
  pub fn take(&self) -> Vec<futures_util::future::BoxFuture<'static, ()>> {
    std::mem::take(&mut *self.0.lock())
  }
}

/// The target an action body named with `redirect`. A clone shares the cell,
/// so the edge reads what the handler it passed a clone to set.
#[derive(Clone, Default)]
pub struct RedirectHandle(Arc<Mutex<Option<String>>>);

impl RedirectHandle {
  /// Refuses as `invalid` a target that is not a path on this origin: one
  /// leading `/`, not `//` or `/\`, which a browser reads as another host.
  pub fn set(&self, to: impl Into<String>) -> Result<(), crate::ActionError> {
    let to = to.into();
    Self::check(&to)?;
    *self.0.lock() = Some(to);
    Ok(())
  }

  /// What `set` refuses, without setting.
  pub fn check(to: &str) -> Result<(), crate::ActionError> {
    let local = to.starts_with('/') && !to.starts_with("//") && !to.contains('\\') && !to.chars().any(char::is_control);
    if local {
      Ok(())
    } else {
      Err(crate::ActionError::new(crate::FailureKind::Invalid, format!("a redirect goes to a path on this origin, not `{to}`")))
    }
  }

  pub fn get(&self) -> Option<String> {
    self.0.lock().clone()
  }
}

/// What a body reads of a request, every part named. A place that makes a context fills all of it, so a part added here is one each of them has to give.
#[derive(Clone)]
pub struct Request {
  pub params: Params,
  pub query: Params,
  pub path: String,
  pub session: SessionCell,
  pub locale: Locale,
  pub locales: Vec<String>,
  pub host: Option<String>,
  pub origin: Option<String>,
  pub config: ValueMap,
  pub services: ServiceHandle,
  pub natives: crate::natives::NativeHandle,
  pub exchange: crate::exchange::Exchange,
}

impl RequestCtx {
  /// The context of `request`, with nothing a host adds for one request alone: no intercept, no CSRF token, no nonce.
  pub fn of(request: Request) -> Self {
    let Request { params, query, path, session, locale, locales, host, origin, config, services, natives, exchange } = request;
    let mut ctx = Self::anonymous(params);
    ctx.query = query;
    ctx.path = path;
    ctx.session = session;
    ctx.locale = locale;
    ctx.locales = locales;
    ctx.host = host;
    ctx.origin = origin;
    ctx.config = config;
    ctx.services = services;
    ctx.natives = natives;
    ctx.exchange = exchange;
    ctx
  }

  pub fn anonymous(params: Params) -> Self {
    Self {
      params,
      query: Params::new(),
      path: String::new(),
      document: None,
      address: None,
      session: SessionCell::default(),
      locale: Locale::default(),
      locales: Vec::new(),
      host: None,
      origin: None,
      failure: None,
      notice: None,
      config: ValueMap::default(),
      csrf: CsrfHandle::default(),
      csp_nonce: None,
      services: ServiceHandle::default(),
      natives: crate::natives::NativeHandle::default(),
      redirect: RedirectHandle::default(),
      next: None,
      after: AfterHandle::default(),
      taints: snapfire_fsr_core::ext::Taints::default(),
      memo: crate::memo::FunctionMemo::default(),
      exchange: crate::exchange::Exchange::default(),
    }
  }

  pub fn identity_value(&self) -> Option<Value> {
    self.session.identity().map(|identity| identity.value())
  }
}

/// Decodes a query string into `Params`: `+` and `%XX` decoded, empty keys and
/// keys starting with `__` dropped, a repeated key keeping its last value.
pub fn parse_query(raw: &str) -> Params {
  let mut out = Params::new();
  for (key, value) in form_urlencoded::parse(raw.as_bytes()) {
    if key.is_empty() || key.starts_with("__") {
      continue;
    }
    out.insert(key.into_owned(), value.into_owned());
  }
  out
}

struct CsrfSource {
  mint: Box<dyn Fn() -> String + Send + Sync>,
  memo: Option<String>,
  token: std::sync::OnceLock<String>,
}

/// The request's CSRF token, minted on first read and held for the rest of
/// the request, so a render that places no form mints nothing. Unbound when
/// the edge minted no token for this request.
#[derive(Clone, Default)]
pub struct CsrfHandle(Option<Arc<CsrfSource>>);

impl CsrfHandle {
  /// `memo` is what the render memo keys a subtree rendering the token by:
  /// the token when a session's token is stable, `None` when every mint
  /// differs, which keeps such a subtree out of the memo.
  pub fn new(memo: Option<String>, mint: impl Fn() -> String + Send + Sync + 'static) -> Self {
    Self(Some(Arc::new(CsrfSource { mint: Box::new(mint), memo, token: std::sync::OnceLock::new() })))
  }

  /// A handle holding one token, for a test or a render outside the edge.
  pub fn fixed(token: impl Into<String>) -> Self {
    let token = token.into();
    let held = token.clone();
    Self::new(Some(token), move || held.clone())
  }

  pub fn is_bound(&self) -> bool {
    self.0.is_some()
  }

  pub fn get(&self) -> Option<String> {
    let source = self.0.as_ref()?;
    Some(source.token.get_or_init(|| (source.mint)()).clone())
  }

  /// `Some("-")` unbound, `Some(memo)` when the token is stable for the
  /// session, `None` when it is not.
  pub fn memo_key(&self) -> Option<String> {
    match &self.0 {
      None => Some("-".to_owned()),
      Some(source) => source.memo.clone(),
    }
  }
}

#[cfg(test)]
mod identity_value_tests {
  use super::*;

  /// DEFECTS 1.406.
  #[test]
  fn an_identity_reads_back_from_the_fields_it_writes() {
    let mut claims = ValueMap::default();
    claims.insert("role".to_owned(), Value::str("admin"));
    let identity = Identity::new("u1".to_owned(), claims);
    let fields = identity.fields();
    assert_eq!(fields.keys().map(|key| key.to_string()).collect::<Vec<_>>(), [Identity::SUBJECT, Identity::CLAIMS]);
    assert_eq!(Identity::from_fields(&fields), Some(identity.clone()));
    assert_eq!(identity.value(), Value::Map(fields));
    let mut bare = ValueMap::default();
    bare.insert(Identity::SUBJECT.to_owned(), Value::str("u2"));
    assert_eq!(Identity::from_fields(&bare), Some(Identity::new("u2".to_owned(), ValueMap::default())), "claims are empty when the fields have none");
    assert_eq!(Identity::from_fields(&ValueMap::default()), None);
  }
}
