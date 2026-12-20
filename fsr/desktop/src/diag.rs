//! Diagnostics for a window under `fsr dev --desktop`: a log of what the window and its page did, the page's errors on
//! the terminal, Safari's Web Inspector and a control channel `fsr window` uses to look at the page and choose which page
//! events the log records. A packaged application never turns them on.

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

/// The log of the window open now, one JSON object per line.
pub const LOG_FILE: &str = "window.jsonl";
/// The log the current one replaced when it reached its limit.
pub const OLD_LOG_FILE: &str = "window.1.jsonl";
/// Where the window's control channel listens and the token it takes.
pub const CONTROL_FILE: &str = "window.json";
/// How large the log grows before it starts over beside the one it replaced.
pub const LOG_LIMIT: u64 = 10 * 1024 * 1024;

/// What a page posts to put a line in the log.
pub const TRACE_PREFIX: &str = "\u{1}trace ";

/// Records the events `watch` names, the page's console errors and warnings, its uncaught errors and its rejected promises.
pub const PAGE_SCRIPT: &str = r##"(()=>{if(window.__sfTrace)return;const post=(kind,detail)=>{try{window.ipc.postMessage("\u0001trace "+JSON.stringify(Object.assign({kind},detail)))}catch(_){}};const text=(values)=>values.map((v)=>{if(v instanceof Error)return v.stack&&v.stack.indexOf(String(v))<0?String(v)+"\n"+v.stack:(v.stack||String(v));if(typeof v==="string")return v;try{return JSON.stringify(v)}catch(_){return String(v)}}).join(" ");for(const level of ["error","warn"]){const original=console[level];console[level]=(...values)=>{post("console",{level,text:text(values)});return original.apply(console,values)}}addEventListener("error",(e)=>post("error",{text:e.message||String(e.error),at:e.filename?e.filename+":"+e.lineno:undefined,stack:e.error&&e.error.stack||undefined}));addEventListener("unhandledrejection",(e)=>post("error",{text:"unhandled rejection: "+text([e.reason])}));const describe=(el)=>{if(!el||!el.tagName)return el===window?"window":el===document?"document":undefined;let s=el.tagName.toLowerCase();if(el.id)s+="#"+el.id;if(typeof el.className==="string"&&el.className.trim())s+="."+el.className.trim().split(/\s+/).join(".");return s};const watched=new Map();window.__sfTrace={watch(names){for(const [name,listener] of watched)removeEventListener(name,listener,true);watched.clear();for(const name of names){const listener=(e)=>post("event",{type:e.type,target:describe(e.target),x:e.clientX,y:e.clientY,key:e.key,files:e.dataTransfer?Array.from(e.dataTransfer.types):undefined});addEventListener(name,listener,true);watched.set(name,listener)}}}})();"##;

/// The script that makes the page record `events` in the log in place of the ones it recorded before.
pub fn watch_script(events: &[String]) -> String {
  let names = serde_json::to_string(events).unwrap_or_else(|_| "[]".to_owned()).replace('<', "\\u003c");
  format!("window.__sfTrace&&window.__sfTrace.watch({names})")
}

/// The log: each line holds `ms` since the window opened, `source` (`window` or `page`), `kind` and the fields of that
/// kind. It starts empty. At `limit` bytes it moves to [`OLD_LOG_FILE`] and starts again.
pub struct Log {
  path: PathBuf,
  old: PathBuf,
  limit: u64,
  started: Instant,
  file: Mutex<(File, u64)>,
}

impl Log {
  /// An empty log at `dir`/[`LOG_FILE`], moved aside past `limit` bytes.
  pub fn create(dir: &Path, limit: u64) -> std::io::Result<Self> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(LOG_FILE);
    let file = File::create(&path)?;
    Ok(Self { old: dir.join(OLD_LOG_FILE), path, limit, started: Instant::now(), file: Mutex::new((file, 0)) })
  }

  /// Where the log is.
  pub fn path(&self) -> &Path {
    &self.path
  }

  /// Adds a line. A field named `ms`, `source` or `kind` in `fields` is dropped.
  pub fn write(&self, source: &str, kind: &str, fields: serde_json::Value) {
    let mut line = serde_json::Map::new();
    line.insert("ms".into(), serde_json::Value::from(self.started.elapsed().as_millis() as u64));
    line.insert("source".into(), serde_json::Value::from(source));
    line.insert("kind".into(), serde_json::Value::from(kind));
    if let serde_json::Value::Object(fields) = fields {
      for (key, value) in fields {
        if !matches!(key.as_str(), "ms" | "source" | "kind") && !value.is_null() {
          line.insert(key, value);
        }
      }
    }
    let mut text = serde_json::Value::Object(line).to_string();
    text.push('\n');
    let mut held = self.file.lock();
    if held.1 + text.len() as u64 > self.limit && held.1 > 0 {
      let _ = std::fs::rename(&self.path, &self.old);
      match File::create(&self.path) {
        Ok(file) => *held = (file, 0),
        Err(_) => return,
      }
    }
    if held.0.write_all(text.as_bytes()).is_ok() {
      held.1 += text.len() as u64;
    }
  }

  /// Empties the log and removes the one it replaced.
  pub fn clear(&self) {
    let mut held = self.file.lock();
    let _ = std::fs::remove_file(&self.old);
    if let Ok(file) = OpenOptions::new().write(true).truncate(true).open(&self.path) {
      *held = (file, 0);
    }
  }
}

/// What a page posted to the log, from the body of its message.
pub fn page_line(body: &str) -> Option<(String, serde_json::Value)> {
  let json = body.strip_prefix(TRACE_PREFIX)?;
  let serde_json::Value::Object(sent) = serde_json::from_str(json).ok()? else { return None };
  let kind = sent.get("kind")?.as_str()?.to_owned();
  let fields = sent.into_iter().filter(|(key, _)| key != "kind").collect();
  Some((kind, serde_json::Value::Object(fields)))
}

/// The line a page error prints on the terminal, for a `console` line at `error` level and every `error` line.
pub fn page_error(kind: &str, fields: &serde_json::Value) -> Option<String> {
  let level = fields.get("level").and_then(serde_json::Value::as_str);
  let shown = match (kind, level) {
    ("error", _) | ("console", Some("error")) => true,
    _ => false,
  };
  let text = fields.get("text").and_then(serde_json::Value::as_str).unwrap_or_default();
  shown.then(|| match fields.get("at").and_then(serde_json::Value::as_str) {
    Some(at) => format!("window: page error at {at}: {text}"),
    None => format!("window: page error: {text}"),
  })
}

/// Where the control channel listens, as [`CONTROL_FILE`] holds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Control {
  pub port: u16,
  pub token: String,
  pub pid: u32,
}

/// What `fsr window` asks the window for: one line of JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
#[non_exhaustive]
pub enum Ask {
  /// A picture of the page and what `script` answers in it.
  Look { token: String, script: Option<String> },
  /// The page events the log records from now on, in place of the ones it recorded. None stops recording them.
  Watch { token: String, events: Vec<String> },
  /// Empties the log.
  Clear { token: String },
}

impl Ask {
  fn token(&self) -> &str {
    match self {
      Ask::Look { token, .. } | Ask::Watch { token, .. } | Ask::Clear { token } => token,
    }
  }
}

/// The head of every answer: one line of JSON. A look follows it with `bytes` bytes of PNG.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Told {
  pub ok: bool,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub error: Option<String>,
  #[serde(default)]
  pub width: f64,
  #[serde(default)]
  pub height: f64,
  #[serde(default)]
  pub page: String,
  #[serde(default)]
  pub bytes: usize,
}

/// A look the window answered: the head and the PNG.
pub type Looked = (Told, Vec<u8>);

/// Asks the window whose control channel is described in `dir`/[`CONTROL_FILE`].
pub fn ask(dir: &Path, build: impl FnOnce(String) -> Ask) -> Result<Looked, String> {
  let path = dir.join(CONTROL_FILE);
  let text = std::fs::read_to_string(&path).map_err(|_| format!("no window is open for this application: {} is missing; start it with `fsr dev --desktop`", path.display()))?;
  let control: Control = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
  let mut stream = TcpStream::connect(("127.0.0.1", control.port)).map_err(|_| "the window this application's dev run opened is closed".to_owned())?;
  stream.set_read_timeout(Some(Duration::from_secs(15))).ok();
  let mut line = serde_json::to_string(&build(control.token)).map_err(|e| e.to_string())?;
  line.push('\n');
  stream.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
  let mut reader = BufReader::new(stream);
  let mut head = String::new();
  reader.read_line(&mut head).map_err(|e| format!("the window did not answer: {e}"))?;
  let told: Told = serde_json::from_str(head.trim_end()).map_err(|e| format!("the window answered something unreadable: {e}"))?;
  if !told.ok {
    return Err(told.error.unwrap_or_else(|| "the window refused".to_owned()));
  }
  let mut picture = vec![0; told.bytes];
  reader.read_exact(&mut picture).map_err(|e| format!("the picture was cut short: {e}"))?;
  Ok((told, picture))
}

/// What the control channel hands the window to do, with where its answer goes.
pub enum Order {
  Look(Option<String>, snapfire_fsr_host::window::Reply),
  Watch(Vec<String>),
}

/// Diagnostics for one window: the log and the control channel, both in `dir`.
pub struct Diagnostics {
  dir: PathBuf,
}

impl Diagnostics {
  /// Diagnostics kept in `dir`, the application's `.fsr/dev` under `fsr dev`.
  pub fn new(dir: impl Into<PathBuf>) -> Self {
    Self { dir: dir.into() }
  }

  pub fn dir(&self) -> &Path {
    &self.dir
  }
}

/// The running half: the log, the control channel's file, the events the page records.
pub struct Running {
  pub log: Arc<Log>,
  pub watched: Vec<String>,
  control: PathBuf,
}

impl Drop for Running {
  fn drop(&mut self) {
    let _ = std::fs::remove_file(&self.control);
  }
}

/// Starts the log and the control channel. `order` hands an order to the window's thread.
pub fn start(diagnostics: &Diagnostics, order: impl Fn(Order) + Send + Sync + 'static) -> std::io::Result<Running> {
  let log = Arc::new(Log::create(&diagnostics.dir, LOG_LIMIT)?);
  let listener = TcpListener::bind(("127.0.0.1", 0))?;
  let control = Control { port: listener.local_addr()?.port(), token: snapfire_fsr_session::random_token(), pid: std::process::id() };
  let file = diagnostics.dir.join(CONTROL_FILE);
  std::fs::write(&file, serde_json::to_string(&control).unwrap_or_default())?;
  let order = Arc::new(order);
  let served = log.clone();
  std::thread::spawn(move || {
    for stream in listener.incoming().flatten() {
      let (order, log, token) = (order.clone(), served.clone(), control.token.clone());
      std::thread::spawn(move || answer(stream, &token, &log, &*order));
    }
  });
  Ok(Running { log, watched: Vec::new(), control: file })
}

fn answer(stream: TcpStream, token: &str, log: &Log, order: &(dyn Fn(Order) + Send + Sync)) {
  stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
  let mut reader = BufReader::new(match stream.try_clone() {
    Ok(stream) => stream,
    Err(_) => return,
  });
  let mut line = String::new();
  if reader.read_line(&mut line).is_err() {
    return;
  }
  let mut out = stream;
  let refuse = |out: &mut TcpStream, why: String| {
    let _ = writeln!(out, "{}", serde_json::to_string(&Told { error: Some(why), ..Told::default() }).unwrap_or_default());
  };
  let asked: Ask = match serde_json::from_str(line.trim_end()) {
    Ok(asked) => asked,
    Err(e) => return refuse(&mut out, format!("not a request the window takes: {e}")),
  };
  if asked.token() != token {
    return refuse(&mut out, "the token does not match this window's".to_owned());
  }
  match asked {
    Ask::Look { script, .. } => {
      let (sent, got) = std::sync::mpsc::channel();
      order(Order::Look(script, Box::new(move |looked| drop(sent.send(looked)))));
      match got.recv_timeout(Duration::from_secs(10)) {
        Ok(Ok(look)) => {
          let told = Told { ok: true, error: None, width: look.width, height: look.height, page: look.page, bytes: look.picture.len() };
          let _ = writeln!(out, "{}", serde_json::to_string(&told).unwrap_or_default());
          let _ = out.write_all(&look.picture);
        }
        Ok(Err(why)) => refuse(&mut out, why),
        Err(_) => refuse(&mut out, "the window did not answer in 10 seconds".to_owned()),
      }
    }
    Ask::Watch { events, .. } => {
      order(Order::Watch(events));
      let _ = writeln!(out, "{}", serde_json::to_string(&Told { ok: true, ..Told::default() }).unwrap_or_default());
    }
    Ask::Clear { .. } => {
      log.clear();
      let _ = writeln!(out, "{}", serde_json::to_string(&Told { ok: true, ..Told::default() }).unwrap_or_default());
    }
  }
}

/// Lets Safari's Web Inspector attach to the window's page, through WebKit's public `inspectable` property (macOS 13.3
/// and later). wry's `devtools` feature is not used: it also sets a private preference, which the App Store refuses.
#[cfg(target_os = "macos")]
pub(crate) fn inspectable(webview: &wry::WebView) {
  use objc2::runtime::NSObjectProtocol;
  use wry::WebViewExtMacOS;
  let web = webview.webview();
  if web.respondsToSelector(objc2::sel!(setInspectable:)) {
    unsafe { web.setInspectable(true) };
  }
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn inspectable(_webview: &wry::WebView) {}

/// A file drag as the log records it: the step, where and the paths it carries.
pub(crate) fn drag_fields(event: &wry::DragDropEvent) -> serde_json::Value {
  let paths = |paths: &[PathBuf]| paths.iter().map(|path| path.display().to_string()).collect::<Vec<_>>();
  match event {
    wry::DragDropEvent::Enter { paths: dragged, position: (x, y) } => serde_json::json!({ "step": "enter", "x": x, "y": y, "paths": paths(dragged) }),
    wry::DragDropEvent::Over { position: (x, y) } => serde_json::json!({ "step": "over", "x": x, "y": y }),
    wry::DragDropEvent::Drop { paths: dropped, position: (x, y) } => serde_json::json!({ "step": "drop", "x": x, "y": y, "paths": paths(dropped) }),
    wry::DragDropEvent::Leave => serde_json::json!({ "step": "leave" }),
    _ => serde_json::json!({ "step": "other" }),
  }
}
