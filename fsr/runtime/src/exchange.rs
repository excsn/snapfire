//! What a request came with and what its bodies add to the response: the request's headers and cookies with the headers and cookies the response gains.

use std::sync::Arc;

use parking_lot::Mutex;
use snapfire_fsr_core::ext::kind_name;
use snapfire_fsr_core::{Value, ValueMap};

use crate::{ActionError, FailureKind};

/// How a body changes one header of the response.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderOp {
  Set,
  Append,
  Delete,
}

impl HeaderOp {
  pub const ALL: [HeaderOp; 3] = [HeaderOp::Set, HeaderOp::Append, HeaderOp::Delete];

  /// The method of a `Headers` that does this.
  pub fn name(self) -> &'static str {
    match self {
      HeaderOp::Set => "set",
      HeaderOp::Append => "append",
      HeaderOp::Delete => "delete",
    }
  }

  pub fn from_name(name: &str) -> Option<HeaderOp> {
    HeaderOp::ALL.into_iter().find(|op| op.name() == name)
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SameSite {
  Strict,
  #[default]
  Lax,
  None,
}

impl SameSite {
  const ALL: [SameSite; 3] = [SameSite::Strict, SameSite::Lax, SameSite::None];

  /// The value as a body writes it.
  pub fn name(self) -> &'static str {
    match self {
      SameSite::Strict => "strict",
      SameSite::Lax => "lax",
      SameSite::None => "none",
    }
  }

  fn attribute(self) -> &'static str {
    match self {
      SameSite::Strict => "Strict",
      SameSite::Lax => "Lax",
      SameSite::None => "None",
    }
  }
}

/// A cookie a body set. One it deleted has no `value`.
#[derive(Debug, Clone, PartialEq)]
pub struct SetCookie {
  pub name: String,
  pub value: Option<String>,
  pub path: String,
  pub domain: Option<String>,
  /// Seconds the cookie lasts. `None` ends it with the browser's session.
  pub max_age: Option<i64>,
  pub same_site: SameSite,
  pub http_only: bool,
  /// `None` follows the deployment, as the session's cookie does.
  pub secure: Option<bool>,
  pub partitioned: bool,
}

pub use snapfire_fsr_core::context::COOKIE_OPTIONS;

/// The response headers a body cannot write: the host frames the body it sends.
pub const FRAMING_HEADERS: [&str; 3] = ["content-length", "transfer-encoding", "connection"];

fn invalid(message: String) -> ActionError {
  ActionError::new(FailureKind::Invalid, message)
}

/// A finite number or a date's milliseconds.
fn number(value: &Value) -> Option<f64> {
  if let Some(ms) = snapfire_fsr_core::value::typed::date_ms(value) {
    return Some(ms);
  }
  let number = match value {
    Value::Int(n) => *n as f64,
    Value::UInt(n) => *n as f64,
    Value::F32(n) => *n as f64,
    Value::F64(n) => *n,
    _ => return None,
  };
  number.is_finite().then_some(number)
}

/// Whether `text` can stand in a cookie's name, value, path or domain: no control character and no `;`, which ends it.
fn cookie_text(text: &str) -> bool {
  !text.chars().any(|c| c.is_control() || c == ';')
}

impl SetCookie {
  /// The cookie `name` with every option as a body that names none leaves it.
  pub fn named(name: impl Into<String>, value: Option<String>) -> Self {
    Self { name: name.into(), value, path: "/".to_owned(), domain: None, max_age: None, same_site: SameSite::Lax, http_only: true, secure: None, partitioned: false }
  }

  /// What `cookies.set(...)` was called with, `(name, value)` or one object. With `delete` it is what `cookies.delete(...)` named. `now_ms` is the clock an `expires` is counted from.
  pub fn of(args: &[Value], delete: bool, now_ms: i64) -> Result<SetCookie, ActionError> {
    let what = if delete { "cookies.delete" } else { "cookies.set" };
    let text = |value: &Value, part: &str| match value {
      Value::Str(text) => Ok(text.to_string()),
      other => Err(invalid(format!("`{what}` takes {part} as a string, not {}", kind_name(other)))),
    };
    let mut cookie = match args {
      [Value::Map(given)] => {
        let name = given.get("name").ok_or_else(|| invalid(format!("`{what}` takes a `name`")))?;
        let mut cookie = SetCookie::named(text(name, "the name")?, None);
        for (key, value) in given.iter() {
          let key = key.as_str();
          match key {
            "name" => {}
            "value" if !delete => cookie.value = Some(text(value, "the value")?),
            "path" => cookie.path = text(value, "`path`")?,
            "domain" => cookie.domain = Some(text(value, "`domain`")?),
            _ if delete => return Err(invalid(format!("`cookies.delete` reads `name`, `path` and `domain`, not `{key}`"))),
            "expires" => match (value, number(value)) {
              (Value::Null | Value::Undefined, _) => {}
              (_, Some(at)) => cookie.max_age = Some(((at - now_ms as f64) / 1000.0).ceil().max(0.0) as i64),
              (other, None) => return Err(invalid(format!("`expires` is a date or milliseconds since the Unix epoch, not {}", kind_name(other)))),
            },
            "maxAge" => match number(value) {
              Some(seconds) => cookie.max_age = Some(seconds.trunc() as i64),
              None => return Err(invalid(format!("`maxAge` is a number of seconds, not {}", kind_name(value)))),
            },
            "sameSite" => match value {
              Value::Str(name) => cookie.same_site = SameSite::ALL.into_iter().find(|same| same.name() == name.as_ref()).ok_or_else(|| invalid(format!("`sameSite` is `strict`, `lax` or `none`, not `{name}`")))?,
              other => return Err(invalid(format!("`sameSite` is `strict`, `lax` or `none`, not {}", kind_name(other)))),
            },
            "httpOnly" | "secure" | "partitioned" => {
              let Value::Bool(on) = value else { return Err(invalid(format!("`{key}` is true or false, not {}", kind_name(value)))) };
              match key {
                "httpOnly" => cookie.http_only = *on,
                "secure" => cookie.secure = Some(*on),
                _ => cookie.partitioned = *on,
              }
            }
            other => return Err(invalid(format!("`cookies.set` reads `name`, `value`, `{}`, not `{other}`", COOKIE_OPTIONS.join("`, `")))),
          }
        }
        if !delete && cookie.value.is_none() {
          return Err(invalid("`cookies.set` takes a `value`".to_owned()));
        }
        cookie
      }
      [name] if delete => SetCookie::named(text(name, "the name")?, None),
      [name, value] if !delete => SetCookie::named(text(name, "the name")?, Some(text(value, "the value")?)),
      _ if delete => return Err(invalid("`cookies.delete` takes a name or an object with one".to_owned())),
      _ => return Err(invalid("`cookies.set` takes a name and a value or one object with both".to_owned())),
    };
    if delete {
      cookie.max_age = Some(0);
    }
    if cookie.name.is_empty() || cookie.name.contains('=') || !cookie_text(&cookie.name) {
      return Err(invalid(format!("`{}` cannot name a cookie: a name is not empty and holds no `=`, `;` or control character", cookie.name)));
    }
    let parts = [cookie.value.as_deref(), Some(cookie.path.as_str()), cookie.domain.as_deref()];
    if parts.into_iter().flatten().any(|part| !cookie_text(part)) {
      return Err(invalid(format!("the cookie `{}` holds a `;` or a control character in its value, path or domain; pass a value through `encodeURIComponent` first", cookie.name)));
    }
    Ok(cookie)
  }

  /// The `Set-Cookie` value. `secure` is what the deployment sends its own cookies with.
  pub fn header(&self, secure: bool) -> String {
    let mut out = format!("{}={}; Path={}", self.name, self.value.as_deref().unwrap_or(""), self.path);
    if let Some(domain) = &self.domain {
      out.push_str(&format!("; Domain={domain}"));
    }
    if self.http_only {
      out.push_str("; HttpOnly");
    }
    out.push_str(&format!("; SameSite={}", self.same_site.attribute()));
    if let Some(seconds) = self.max_age {
      out.push_str(&format!("; Max-Age={seconds}"));
    }
    if self.secure.unwrap_or(secure) || self.same_site == SameSite::None {
      out.push_str("; Secure");
    }
    if self.partitioned {
      out.push_str("; Partitioned");
    }
    out
  }

  /// The cookie as a body wrote it: its name, its value, null for one deleted, with each option that is not left as it stands.
  pub fn value(&self) -> Value {
    let mut map = ValueMap::default();
    map.insert("name", Value::str(self.name.clone()));
    map.insert("value", self.value.clone().map(Value::str).unwrap_or(Value::Null));
    map.insert("path", Value::str(self.path.clone()));
    if let Some(domain) = &self.domain {
      map.insert("domain", Value::str(domain.clone()));
    }
    if let Some(seconds) = self.max_age {
      map.insert("maxAge", Value::int(seconds));
    }
    map.insert("sameSite", Value::str(self.same_site.name()));
    map.insert("httpOnly", Value::Bool(self.http_only));
    if let Some(secure) = self.secure {
      map.insert("secure", Value::Bool(secure));
    }
    if self.partitioned {
      map.insert("partitioned", Value::Bool(true));
    }
    Value::Map(map)
  }
}

/// One thing a body added to the response.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
  /// A header set, appended or deleted, its name in lowercase.
  Header { op: HeaderOp, name: String, value: String },
  Cookie(SetCookie),
}

impl Reply {
  /// `response.headers.<op>(name, value)` as a body wrote it.
  pub fn header(op: HeaderOp, name: &Value, value: Option<&Value>) -> Result<Reply, ActionError> {
    let Value::Str(name) = name else { return Err(invalid(format!("`response.headers.{}` takes the header's name as a string, not {}", op.name(), kind_name(name)))) };
    let name = name.to_ascii_lowercase();
    let token = !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b));
    if !token {
      return Err(invalid(format!("`{name}` cannot name a header")));
    }
    if FRAMING_HEADERS.contains(&name.as_str()) {
      return Err(invalid(format!("`{name}` is the host's to write: it frames the body it sends")));
    }
    let value = match (op, value) {
      (HeaderOp::Delete, _) => String::new(),
      (_, Some(Value::Str(value))) => value.to_string(),
      (_, Some(Value::Int(n))) => n.to_string(),
      (_, Some(Value::F64(n))) => n.to_string(),
      (_, other) => return Err(invalid(format!("`response.headers.{}` takes the header's value as a string, not {}", op.name(), other.map(kind_name).unwrap_or("nothing")))),
    };
    if value.chars().any(|c| matches!(c, '\r' | '\n' | '\0')) {
      return Err(invalid(format!("the value of `{name}` holds a line break")));
    }
    Ok(Reply::Header { op, name, value: value.trim().to_owned() })
  }

  /// The reply as a body test reads it back: a header as `[op, name, value]`, a cookie as [`SetCookie::value`].
  pub fn value(&self) -> Value {
    match self {
      Reply::Header { op, name, value } => {
        let mut parts = vec![Value::str(op.name()), Value::str(name.clone())];
        if *op != HeaderOp::Delete {
          parts.push(Value::str(value.clone()));
        }
        Value::seq(parts)
      }
      Reply::Cookie(cookie) => cookie.value(),
    }
  }
}

/// `cookies` with what `replies` set and deleted since.
pub fn with_replies(mut cookies: Vec<(String, String)>, replies: &[Reply]) -> Vec<(String, String)> {
  for reply in replies {
    let Reply::Cookie(cookie) = reply else { continue };
    cookies.retain(|(name, _)| *name != cookie.name);
    if let Some(value) = &cookie.value {
      cookies.push((cookie.name.clone(), value.clone()));
    }
  }
  cookies
}

/// The cookies as `cookies.get` reads them: each under its name as `{ name, value }`.
pub fn cookie_values(cookies: Vec<(String, String)>) -> ValueMap {
  let mut map = ValueMap::default();
  for (name, value) in cookies {
    let mut cookie = ValueMap::default();
    cookie.insert("name", Value::str(name.clone()));
    cookie.insert("value", Value::str(value));
    map.insert(name, Value::Map(cookie));
  }
  map
}

#[derive(Default)]
struct Replies {
  added: Vec<Reply>,
  sent: bool,
}

/// The headers one request came with and what the bodies that ran for it add to its response. A clone shares both, so every context a host makes for the request reads the same headers and adds to the same response.
#[derive(Clone, Default)]
pub struct Exchange {
  request: Arc<Vec<(String, String)>>,
  replies: Arc<Mutex<Replies>>,
}

impl Exchange {
  /// The exchange of a request that came with `headers`, each a name and a value as sent.
  pub fn new(headers: impl IntoIterator<Item = (String, String)>) -> Self {
    Self { request: Arc::new(headers.into_iter().map(|(name, value)| (name.to_ascii_lowercase(), value)).collect()), replies: Arc::default() }
  }

  /// The request's headers by lowercase name. A header sent more than once is its values joined by `, `, a `cookie` by `; `.
  pub fn headers(&self) -> ValueMap {
    let mut joined: Vec<(&str, String)> = Vec::new();
    for (name, value) in self.request.iter() {
      match joined.iter_mut().find(|(known, _)| known == name) {
        Some((_, held)) => {
          held.push_str(if name == "cookie" { "; " } else { ", " });
          held.push_str(value);
        }
        None => joined.push((name, value.clone())),
      }
    }
    let mut map = ValueMap::default();
    for (name, value) in joined {
      map.insert(name, Value::str(value));
    }
    map
  }

  /// The cookies the request came with, the first of a name sent twice, then what the bodies that ran so far set and deleted.
  pub fn cookies(&self) -> Vec<(String, String)> {
    let mut cookies: Vec<(String, String)> = Vec::new();
    for (_, sent) in self.request.iter().filter(|(name, _)| name == "cookie") {
      for pair in sent.split(';') {
        let Some((name, value)) = pair.split_once('=') else { continue };
        let name = name.trim();
        if !name.is_empty() && !cookies.iter().any(|(known, _)| known == name) {
          cookies.push((name.to_owned(), value.trim().to_owned()));
        }
      }
    }
    with_replies(cookies, &self.replies.lock().added)
  }

  /// Adds what a body wrote. Refused once the response's head has been sent.
  pub fn add(&self, replies: Vec<Reply>) -> Result<(), ActionError> {
    if replies.is_empty() {
      return Ok(());
    }
    let mut held = self.replies.lock();
    if held.sent {
      return Err(ActionError::new(FailureKind::Internal, "a header or a cookie written after the response's headers were sent. A part of a page that arrives late cannot write one".to_owned()));
    }
    held.added.extend(replies);
    Ok(())
  }

  /// What the bodies that ran so far added, in the order they did.
  pub fn added(&self) -> Vec<Reply> {
    self.replies.lock().added.clone()
  }

  /// What the bodies added, for the host to write on the response it is about to send. Anything added after this is refused.
  pub fn send(&self) -> Vec<Reply> {
    let mut held = self.replies.lock();
    held.sent = true;
    std::mem::take(&mut held.added)
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_header_is_read_by_lowercase_name_and_a_repeat_is_joined() {
    let exchange = Exchange::new([("Accept".to_owned(), "text/html".to_owned()), ("accept".to_owned(), "*/*".to_owned()), ("Cookie".to_owned(), "a=1".to_owned()), ("cookie".to_owned(), "b=2; a=3".to_owned())]);
    let headers = exchange.headers();
    assert_eq!(headers.get("accept"), Some(&Value::str("text/html, */*")));
    assert_eq!(headers.get("cookie"), Some(&Value::str("a=1; b=2; a=3")));
    assert_eq!(exchange.cookies(), [("a".to_owned(), "1".to_owned()), ("b".to_owned(), "2".to_owned())]);
  }

  #[test]
  fn a_cookie_set_or_deleted_is_what_a_later_read_sees_and_nothing_is_added_once_sent() {
    let exchange = Exchange::new([("cookie".to_owned(), "a=1; b=2".to_owned())]);
    let set = SetCookie::of(&[Value::str("c"), Value::str("3")], false, 0).unwrap();
    let gone = SetCookie::of(&[Value::str("a")], true, 0).unwrap();
    exchange.add(vec![Reply::Cookie(set), Reply::Cookie(gone)]).unwrap();
    assert_eq!(exchange.cookies(), [("b".to_owned(), "2".to_owned()), ("c".to_owned(), "3".to_owned())]);
    assert_eq!(exchange.send().len(), 2);
    let late = exchange.add(vec![Reply::header(HeaderOp::Set, &Value::str("x-late"), Some(&Value::str("1"))).unwrap()]);
    assert!(late.is_err_and(|e| e.message.contains("after the response's headers were sent")));
  }

  #[test]
  fn a_cookie_is_written_with_the_options_it_was_given_and_the_rest_as_the_sessions_cookie_has_them() {
    let plain = SetCookie::of(&[Value::str("seen"), Value::str("yes")], false, 0).unwrap();
    assert_eq!(plain.header(false), "seen=yes; Path=/; HttpOnly; SameSite=Lax");
    assert_eq!(plain.header(true), "seen=yes; Path=/; HttpOnly; SameSite=Lax; Secure");
    let mut given = ValueMap::default();
    for (key, value) in [("name", Value::str("pref")), ("value", Value::str("dark")), ("path", Value::str("/shop")), ("expires", Value::Int(61_500)), ("sameSite", Value::str("none")), ("httpOnly", Value::Bool(false)), ("domain", Value::str("shop.example")), ("partitioned", Value::Bool(true))] {
      given.insert(key, value);
    }
    let full = SetCookie::of(&[Value::Map(given)], false, 1_000).unwrap();
    assert_eq!(full.header(false), "pref=dark; Path=/shop; Domain=shop.example; SameSite=None; Max-Age=61; Secure; Partitioned");
    let gone = SetCookie::of(&[Value::str("old")], true, 0).unwrap();
    assert_eq!(gone.header(false), "old=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0");
  }

  #[test]
  fn a_cookie_or_a_header_that_would_break_the_response_is_refused() {
    for (args, wanted) in [
      (vec![Value::str("a=b"), Value::str("1")], "cannot name a cookie"),
      (vec![Value::str(""), Value::str("1")], "cannot name a cookie"),
      (vec![Value::str("a"), Value::str("1; Path=/admin")], "encodeURIComponent"),
      (vec![Value::str("a")], "a name and a value"),
    ] {
      let refused = SetCookie::of(&args, false, 0).unwrap_err();
      assert!(refused.message.contains(wanted), "{}", refused.message);
    }
    let mut unknown = ValueMap::default();
    for (key, value) in [("name", Value::str("a")), ("value", Value::str("1")), ("sameParty", Value::Bool(true))] {
      unknown.insert(key, value);
    }
    assert!(SetCookie::of(&[Value::Map(unknown)], false, 0).unwrap_err().message.contains("not `sameParty`"));
    for (name, value, wanted) in [("content-length", "3", "the host's to write"), ("x bad", "1", "cannot name a header"), ("x-ok", "a\r\nset-cookie: b=1", "line break")] {
      let refused = Reply::header(HeaderOp::Set, &Value::str(name), Some(&Value::str(value))).unwrap_err();
      assert!(refused.message.contains(wanted), "{}", refused.message);
    }
    assert_eq!(Reply::header(HeaderOp::Append, &Value::str("X-Loaded"), Some(&Value::str(" a "))).unwrap(), Reply::Header { op: HeaderOp::Append, name: "x-loaded".to_owned(), value: "a".to_owned() });
  }
}
