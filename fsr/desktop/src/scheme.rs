//! `[desktop] serve = "scheme"`: the window's `app://` requests answered by a
//! host in process, with no port.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use bytes::Bytes;
use fibre::mpsc;
use http::HeaderValue;
use http::header::{COOKIE, HOST, SET_COOKIE};
use http_body_util::BodyExt;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use snapfire_fsr_host::Host;

use crate::Platform;

/// The page a scheme window opens. Windows serves it as `http://app.localhost/`.
pub const SCHEME_URL: &str = "app://localhost/";

type Answer = Arc<dyn Fn(http::Request<Vec<u8>>, Box<dyn FnOnce(http::Response<Vec<u8>>) + Send>) + Send + Sync>;

/// What a scheme window is served by: it answers each request to `app://` and, over a host, carries that host's sockets and event streams to the page.
#[derive(Clone)]
pub struct Handler {
  answer: Answer,
  served: Option<Arc<Served>>,
}

impl Handler {
  /// A handler that answers requests alone, with no sockets or event streams.
  pub fn new(answer: impl Fn(http::Request<Vec<u8>>, Box<dyn FnOnce(http::Response<Vec<u8>>) + Send>) + Send + Sync + 'static) -> Self {
    Self { answer: Arc::new(answer), served: None }
  }

  /// Answers one request to `app://`, handing the response to the callback.
  pub fn answer(&self, request: http::Request<Vec<u8>>, respond: Box<dyn FnOnce(http::Response<Vec<u8>>) + Send>) {
    (self.answer)(request, respond);
  }

  /// The sockets, event streams and streamed bodies of the host behind this handler, which reach the page as the scripts handed to `emit`. Once taken, the window's navigation to a document behind a loading boundary is answered with its first frame and the rest is kept for the page to ask for. `None` for a handler over no host.
  pub fn pushes(&self, emit: impl Fn(String) + Send + Sync + 'static) -> Option<crate::Pushes> {
    self.served.clone().map(|served| {
      served.carrying.store(true, Ordering::Release);
      crate::Pushes::new(served, Arc::new(emit))
    })
  }
}

/// A host answering a scheme window, with the cookies the window holds for it.
pub(crate) struct Served {
  pub(crate) host: Arc<Host>,
  pub(crate) runtime: tokio::runtime::Handle,
  jar: Mutex<CookieJar>,
  file: Option<PathBuf>,
  pub(crate) log: bool,
  /// Whether something carries what this handler keeps to the page.
  carrying: AtomicBool,
  /// What each document answered in part goes on to write, by its path and query.
  rest: Mutex<HashMap<String, mpsc::UnboundedAsyncReceiver<String>>>,
}

fn now() -> u64 {
  std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Served {
  /// What the document at `path` goes on to write, once. What other documents left unread is let go.
  pub(crate) fn rest(&self, path: &str) -> Option<mpsc::UnboundedAsyncReceiver<String>> {
    let mut kept = self.rest.lock();
    let mine = kept.remove(path);
    kept.clear();
    mine
  }

  /// `request` as the host reads it, with the cookies held now.
  pub(crate) fn outgoing(&self, request: http::Request<Vec<u8>>) -> http::Request<Bytes> {
    let cookie = self.jar.lock().header(now());
    to_host(request, cookie)
  }

  /// Keeps the cookies a response set.
  pub(crate) fn incoming(&self, headers: &http::HeaderMap) {
    let mut changed = false;
    let mut held = self.jar.lock();
    for value in headers.get_all(SET_COOKIE).iter().filter_map(|value| value.to_str().ok()) {
      changed |= held.store(value, now());
    }
    if let (true, Some(file)) = (changed, self.file.as_deref())
      && let Err(e) = held.save(file)
    {
      eprintln!("desktop: cookies: {}: {e}", file.display());
    }
  }

  /// What the host answers `request` with, logged when the window logs.
  pub(crate) async fn ask(&self, request: http::Request<Vec<u8>>) -> http::Response<snapfire_fsr_host::Body> {
    let request = self.outgoing(request);
    let line = self.log.then(|| {
      let cookie = request.headers().get(COOKIE).and_then(|value| value.to_str().ok()).unwrap_or("-");
      format!("app: {} {} cookie={cookie}", request.method(), request.uri().path_and_query().map_or("/", |p| p.as_str()))
    });
    let response = self.host.handle(request).await;
    if let Some(line) = line {
      let headers = response.headers();
      let set: Vec<&str> = headers.get_all(SET_COOKIE).iter().filter_map(|value| value.to_str().ok()).map(|value| value.split(';').next().unwrap_or(value)).collect();
      let location = headers.get(http::header::LOCATION).and_then(|value| value.to_str().ok()).map(|value| format!(" location={value}")).unwrap_or_default();
      eprintln!("{line} -> {}{location} set={}", response.status().as_u16(), if set.is_empty() { "-".to_owned() } else { set.join(",") });
    }
    self.incoming(response.headers());
    response
  }
}

/// The cookies a scheme window holds for the host, since the webview keeps
/// none set by a custom scheme's responses. Reads `Max-Age` alone, which is
/// what the host writes; a cookie without one lasts the run.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CookieJar {
  cookies: Vec<Held>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Held {
  name: String,
  value: String,
  expires: Option<u64>,
}

impl CookieJar {
  /// Takes one `Set-Cookie` value at `now`, seconds since the epoch.
  /// Returns whether the jar changed.
  pub fn store(&mut self, set_cookie: &str, now: u64) -> bool {
    let mut parts = set_cookie.split(';');
    let Some((name, value)) = parts.next().and_then(|pair| pair.split_once('=')) else { return false };
    let (name, value) = (name.trim(), value.trim());
    if name.is_empty() {
      return false;
    }
    let max_age = parts.filter_map(|attribute| attribute.split_once('=')).find(|(key, _)| key.trim().eq_ignore_ascii_case("max-age")).and_then(|(_, age)| age.trim().parse::<i64>().ok());
    let held = self.cookies.iter().position(|cookie| cookie.name == name);
    if max_age.is_some_and(|age| age <= 0) {
      return held.map(|at| self.cookies.remove(at)).is_some();
    }
    let cookie = Held { name: name.to_owned(), value: value.to_owned(), expires: max_age.map(|age| now + age as u64) };
    match held {
      Some(at) => self.cookies[at] = cookie,
      None => self.cookies.push(cookie),
    }
    true
  }

  /// The `Cookie` header for a request at `now`, absent when nothing is held.
  pub fn header(&self, now: u64) -> Option<String> {
    let live: Vec<String> = self.cookies.iter().filter(|cookie| cookie.expires.is_none_or(|end| end > now)).map(|cookie| format!("{}={}", cookie.name, cookie.value)).collect();
    (!live.is_empty()).then(|| live.join("; "))
  }

  /// The jar `file` holds at `now`, empty when there is no readable file.
  pub fn load(file: &Path, now: u64) -> Self {
    let mut jar: CookieJar = std::fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    jar.cookies.retain(|cookie| cookie.expires.is_some_and(|end| end > now));
    jar
  }

  /// Writes every cookie with an end to `file`, readable by its owner alone.
  pub fn save(&self, file: &Path) -> std::io::Result<()> {
    let kept = CookieJar { cookies: self.cookies.iter().filter(|cookie| cookie.expires.is_some()).cloned().collect() };
    if let Some(dir) = file.parent() {
      std::fs::create_dir_all(dir)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    std::io::Write::write_all(&mut options.open(file)?, &serde_json::to_vec(&kept).map_err(std::io::Error::other)?)
  }
}

/// A webview's request to `app://` as the host reads one off a socket: the
/// path and query alone, `Host: localhost`, and the jar's cookies.
pub fn to_host(request: http::Request<Vec<u8>>, cookie: Option<String>) -> http::Request<Bytes> {
  let (mut parts, body) = request.into_parts();
  let path = parts.uri.path_and_query().map_or("/", |path| path.as_str()).to_owned();
  parts.uri = path.parse().unwrap_or_else(|_| http::Uri::from_static("/"));
  parts.headers.insert(HOST, HeaderValue::from_static("localhost"));
  if let Some(value) = cookie.and_then(|cookie| HeaderValue::from_str(&cookie).ok()) {
    parts.headers.insert(COOKIE, value);
  }
  http::Request::from_parts(parts, Bytes::from(body))
}

/// A response as a scheme window can take it. WebKit does not follow a
/// redirect from a custom scheme: it sends the request again, which repeats
/// an action. A redirect answering a navigation becomes a page that replaces
/// itself with the location, so the history keeps no entry to resubmit.
pub fn followable(response: http::Response<Vec<u8>>, navigation: bool) -> http::Response<Vec<u8>> {
  let location = response.headers().get(http::header::LOCATION).and_then(|value| value.to_str().ok()).map(str::to_owned);
  let (Some(location), true, true) = (location, navigation, response.status().is_redirection()) else { return response };
  let (mut parts, _) = response.into_parts();
  let attribute = location.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;");
  let script = serde_json::to_string(&location).unwrap_or_else(|_| "\"/\"".to_owned()).replace('<', "\\u003c");
  let page = format!("<!doctype html><meta charset=utf-8><meta http-equiv=\"refresh\" content=\"0;url={attribute}\"><script>location.replace({script})</script>");
  parts.status = http::StatusCode::OK;
  parts.headers.remove(http::header::LOCATION);
  parts.headers.remove(http::header::CONTENT_LENGTH);
  parts.headers.insert(http::header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
  http::Response::from_parts(parts, page.into_bytes())
}

/// Whether a response streams, which a scheme window cannot take: its body
/// never ends, so collecting it would hold the request for good.
pub fn streams(headers: &http::HeaderMap) -> bool {
  headers.get(http::header::CONTENT_TYPE).and_then(|value| value.to_str().ok()).is_some_and(|kind| kind.starts_with("text/event-stream"))
}

/// The directory an application named `name` keeps its own files in.
pub fn data_dir(platform: Platform, name: &str, home: &Path, appdata: Option<&Path>, xdg_data: Option<&Path>) -> PathBuf {
  match platform {
    Platform::MacOs => home.join("Library/Application Support").join(name),
    Platform::Windows => appdata.map_or_else(|| home.join("AppData/Roaming"), Path::to_path_buf).join(name),
    Platform::Linux => xdg_data.map_or_else(|| home.join(".local/share"), Path::to_path_buf).join(name),
  }
}

/// The directory the application named `name` keeps its own files in on this machine.
pub fn data_dir_here(name: &str) -> Option<PathBuf> {
  let home = PathBuf::from(std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?);
  let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
  let xdg = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
  Some(data_dir(Platform::CURRENT, name, &home, appdata.as_deref(), xdg.as_deref()))
}

/// Where `[desktop] cookies = "disk"` keeps the jar on this machine.
pub fn cookie_file(name: &str) -> Option<PathBuf> {
  data_dir_here(name).map(|dir| dir.join("cookies.json"))
}

/// The handler a scheme window serves `host` through, run on `runtime`, with
/// the jar held in memory or in `cookies`. `log` prints a line per request.
pub fn scheme(host: Arc<Host>, runtime: tokio::runtime::Handle, cookies: Option<PathBuf>, log: bool) -> Handler {
  let jar = Mutex::new(cookies.as_deref().map(|file| CookieJar::load(file, now())).unwrap_or_default());
  let served = Arc::new(Served { host, runtime, jar, file: cookies, log, carrying: AtomicBool::new(false), rest: Mutex::default() });
  let answering = served.clone();
  let answer: Answer = Arc::new(move |request, respond| {
    let served = answering.clone();
    answering.runtime.spawn(async move {
      let navigation = request.headers().get(http::header::ACCEPT).and_then(|value| value.to_str().ok()).is_some_and(|accept| accept.starts_with("text/html"));
      let path = request.uri().path_and_query().map_or("/", |path| path.as_str()).to_owned();
      let (parts, mut body) = served.ask(request).await.into_parts();
      if streams(&parts.headers) {
        respond(http::Response::builder().status(http::StatusCode::NO_CONTENT).body(Vec::new()).unwrap_or_default());
        return;
      }
      if navigation && parts.extensions.get::<snapfire_fsr_host::Fills>().is_some() && served.carrying.load(Ordering::Acquire) {
        let mut document = Vec::new();
        while let Some(Ok(frame)) = body.frame().await {
          if let Ok(data) = frame.into_data() {
            document = data.to_vec();
            break;
          }
        }
        let (mut fills, rest) = mpsc::unbounded();
        served.rest.lock().insert(path, rest.to_async());
        served.runtime.spawn(async move {
          while let Some(Ok(frame)) = body.frame().await {
            if let Ok(data) = frame.into_data()
              && fills.send(String::from_utf8_lossy(&data).into_owned()).is_err()
            {
              break;
            }
          }
        });
        respond(followable(http::Response::from_parts(parts, document), navigation));
        return;
      }
      let body = match body.collect().await {
        Ok(collected) => collected.to_bytes().to_vec(),
        Err(e) => {
          eprintln!("desktop: {e}");
          Vec::new()
        }
      };
      respond(followable(http::Response::from_parts(parts, body), navigation));
    });
  });
  Handler { answer, served: Some(served) }
}
