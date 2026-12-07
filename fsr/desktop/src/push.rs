//! Sockets and event streams in a scheme window. A scheme response cannot stream and a custom scheme has no WebSocket upgrade, so both are carried over the window's bridge: frames go into the page as scripts and the page answers over IPC.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use bytes::Bytes;
use fibre::mpsc;
use http_body_util::BodyExt;
use parking_lot::Mutex;

use crate::scheme::{Served, streams};

/// Run after `BRIDGE_SCRIPT` in a scheme window. It adds `socket(url)` and `events(url)` to `window.__sfDesktop`: the first answers an object with a WebSocket's `onopen`, `onmessage`, `onerror`, `onclose`, `readyState`, `send` and `close`, the second one with an EventSource's `onopen`, `onmessage`, `onerror`, `addEventListener`, `removeEventListener`, `readyState` and `close`. Both take a path of the application. A new document tells the window first, which lets go of whatever the last one opened.
pub const PUSH_SCRIPT: &str = r#"(()=>{
const d=window.__sfDesktop;
if(!d||d.socket||window.top!==window)return;
const post=m=>window.ipc.postMessage(JSON.stringify(m));
post({push:"reset"});
let asked=0;
const opening=new Map(),open=new Map();
const safely=(f,e)=>{if(typeof f!=="function")return;try{f(e)}catch(x){window.reportError?window.reportError(x):console.error(x)}};
const later=f=>Promise.resolve().then(f);
const whole=s=>s.replace(/[\ud800-\udbff][\udc00-\udfff]|[\ud800-\udfff]/g,m=>m.length===2?m:"\ufffd");
const begin=(kind,url,chan,last)=>{const ask=++asked;opening.set(ask,chan);post({push:"open",ask,kind,url:String(url),last});};
const leave=chan=>{chan.gone=true;if(chan.id!==undefined){open.delete(chan.id);post({push:"close",id:chan.id});}};
d.opened=(ask,id)=>{const chan=opening.get(ask);opening.delete(ask);if(!chan||chan.gone){post({push:"close",id});return;}chan.id=id;open.set(id,chan);chan.opened();};
d.refused=(ask,status,text)=>{const chan=opening.get(ask);opening.delete(ask);if(chan&&!chan.gone)chan.shut(status,text,true);};
d.push=(id,frames)=>{const chan=open.get(id);if(!chan)return;for(const frame of frames){if(chan.gone)break;chan.frame(frame);}post({push:"ack",id,count:frames.length});};
d.shut=(id,code,reason)=>{const chan=open.get(id);if(!chan)return;open.delete(id);chan.gone=true;chan.shut(code,reason,false);};
d.socket=url=>{
const s={readyState:0,onopen:null,onmessage:null,onerror:null,onclose:null,
send(data){if(s.readyState!==1)throw new Error("the socket is not open");post({push:"send",id:chan.id,data:whole(String(data))});},
close(){if(s.readyState>1)return;s.readyState=3;leave(chan);later(()=>safely(s.onclose,{code:1000,reason:"",wasClean:true}));}};
const chan={opened(){s.readyState=1;safely(s.onopen,{});},frame(text){safely(s.onmessage,{data:text});},
shut(code,reason,refused){s.readyState=3;if(refused)safely(s.onerror,{});safely(s.onclose,refused?{code:1006,reason,wasClean:false,status:code}:{code,reason,wasClean:false});}};
begin("socket",url,chan);
return s;};
d.events=url=>{
const heard=new Map();
let last,timer=null,chan=null;
const e={readyState:0,url:String(url),onopen:null,onmessage:null,onerror:null,
addEventListener(type,f){if(!heard.has(type))heard.set(type,new Set());heard.get(type).add(f);},
removeEventListener(type,f){const set=heard.get(type);if(set)set.delete(f);},
close(){e.readyState=2;if(timer!==null)clearTimeout(timer);timer=null;if(chan)leave(chan);chan=null;}};
const fire=(type,event)=>{if(type==="message")safely(e.onmessage,event);else if(type==="open")safely(e.onopen,event);else if(type==="error")safely(e.onerror,event);const set=heard.get(type);if(set)for(const f of [...set])safely(f,event);};
const start=()=>{timer=null;
const mine={opened(){e.readyState=1;fire("open",{type:"open"});},
frame(text){const m=JSON.parse(text);if(m.id!==undefined)last=m.id;const type=m.event||"message";fire(type,{type,data:m.data,lastEventId:last||""});},
shut(code,reason,refused){if(chan===mine)chan=null;if(e.readyState===2)return;if(refused){e.readyState=2;fire("error",{type:"error",status:code,reason});return;}e.readyState=0;fire("error",{type:"error",reason});timer=setTimeout(start,1000);}};
chan=mine;begin("events",url,mine,last);};
start();
return e;};
})();"#;

/// The reason a page is given when the window closes a socket or stream it fell behind.
const BEHIND: &str = "the page fell behind what was pushed to it";

/// How far a page may fall behind one socket or stream before the window closes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PushLimits {
  /// The frames handed to the page that it has not said it read.
  pub flying: usize,
  /// The frames kept for the page beyond those.
  pub queued: usize,
  /// The bytes those kept frames may hold.
  pub queued_bytes: usize,
}

impl Default for PushLimits {
  fn default() -> Self {
    Self { flying: 256, queued: 4096, queued_bytes: 8 << 20 }
  }
}

/// `text` as a JavaScript string literal that holds it exactly, safe wherever a script is read.
pub(crate) fn literal(text: &str) -> String {
  let quoted = serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_owned());
  let mut out = String::with_capacity(quoted.len());
  for c in quoted.chars() {
    match c {
      '<' => out.push_str("\\u003c"),
      '>' => out.push_str("\\u003e"),
      '\u{2028}' => out.push_str("\\u2028"),
      '\u{2029}' => out.push_str("\\u2029"),
      c => out.push(c),
    }
  }
  out
}

fn script(member: &str, args: &str) -> String {
  format!("window.__sfDesktop&&window.__sfDesktop.{member}&&window.__sfDesktop.{member}({args})")
}

enum Told {
  Read(usize),
  Said(String),
}

struct Open {
  generation: u64,
  channels: HashMap<u64, mpsc::UnboundedSyncSender<Told>>,
}

struct Inner {
  served: Arc<Served>,
  emit: Arc<dyn Fn(String) + Send + Sync>,
  limits: Mutex<PushLimits>,
  open: Mutex<Open>,
  next: AtomicU64,
}

/// The sockets and event streams one window's page has open. The window hands it each message the page posts and evaluates each script it emits.
pub struct Pushes {
  inner: Arc<Inner>,
}

impl Pushes {
  pub(crate) fn new(served: Arc<Served>, emit: Arc<dyn Fn(String) + Send + Sync>) -> Self {
    Self { inner: Arc::new(Inner { served, emit, limits: Mutex::new(PushLimits::default()), open: Mutex::new(Open { generation: 0, channels: HashMap::new() }), next: AtomicU64::new(1) }) }
  }

  pub fn limits(self, limits: PushLimits) -> Self {
    *self.inner.limits.lock() = limits;
    self
  }

  /// Takes one message the page posted. Answers whether it was one of the pushes' own, which a bridge call is not. A message naming a socket this window did not open is taken and dropped.
  pub fn take(&self, body: &str) -> bool {
    let Ok(message) = serde_json::from_str::<serde_json::Value>(body) else { return false };
    let Some(kind) = message.get("push").and_then(serde_json::Value::as_str) else { return false };
    let id = message.get("id").and_then(serde_json::Value::as_u64);
    let tell = |told: Told| {
      if let Some(channel) = id.and_then(|id| self.inner.open.lock().channels.get_mut(&id).map(|channel| channel.send(told))) {
        let _ = channel;
      }
    };
    match kind {
      "reset" => self.reset(),
      "open" => {
        let ask = message.get("ask").and_then(serde_json::Value::as_u64).unwrap_or_default();
        let url = message.get("url").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned();
        let last = message.get("last").and_then(serde_json::Value::as_str).map(str::to_owned);
        let socket = message.get("kind").and_then(serde_json::Value::as_str) == Some("socket");
        let inner = self.inner.clone();
        let generation = inner.open.lock().generation;
        self.inner.served.runtime.spawn(async move { inner.serve(generation, ask, socket, url, last).await });
      }
      "send" => {
        if let Some(data) = message.get("data").and_then(serde_json::Value::as_str) {
          tell(Told::Said(data.to_owned()));
        }
      }
      "ack" => tell(Told::Read(message.get("count").and_then(serde_json::Value::as_u64).unwrap_or_default() as usize)),
      "close" => {
        if let Some(id) = id {
          self.inner.open.lock().channels.remove(&id);
        }
      }
      _ => {}
    }
    true
  }

  /// How many sockets and streams the page has open.
  pub fn open(&self) -> usize {
    self.inner.open.lock().channels.len()
  }

  /// Lets go of everything the page opened: each socket leaves its topic and each stream ends. What the page was still opening is let go as it opens.
  pub fn reset(&self) {
    let mut open = self.inner.open.lock();
    open.generation += 1;
    open.channels.clear();
  }
}

enum Source {
  #[cfg(feature = "ws")]
  Socket(snapfire_fsr_host::socket::Pipe),
  Events(Box<Events>),
}

impl Source {
  async fn next(&mut self) -> Option<String> {
    match self {
      #[cfg(feature = "ws")]
      Source::Socket(pipe) => pipe.next().await,
      Source::Events(events) => events.next().await,
    }
  }

  fn ready(&mut self) -> Option<String> {
    match self {
      #[cfg(feature = "ws")]
      Source::Socket(pipe) => pipe.ready(),
      Source::Events(events) => events.ready.pop_front(),
    }
  }

  fn said(&self, _text: &str) {
    match self {
      #[cfg(feature = "ws")]
      Source::Socket(pipe) => pipe.said(_text),
      Source::Events(_) => {}
    }
  }
}

impl Inner {
  fn send(&self, member: &str, args: String) {
    (self.emit)(script(member, &args));
  }

  async fn serve(self: Arc<Self>, generation: u64, ask: u64, socket: bool, url: String, last: Option<String>) {
    let source = match self.source(socket, &url, last).await {
      Ok(source) => source,
      Err((status, text)) => {
        if self.served.log {
          eprintln!("app: push {url} -> refused {status}");
        }
        return self.send("refused", format!("{ask},{status},{}", literal(&text)));
      }
    };
    let id = self.next.fetch_add(1, Ordering::Relaxed);
    let (tx, rx) = mpsc::unbounded();
    {
      let mut open = self.open.lock();
      if open.generation != generation {
        return;
      }
      open.channels.insert(id, tx);
    }
    if self.served.log {
      eprintln!("app: push {url} -> open {id}");
    }
    self.send("opened", format!("{ask},{id}"));
    let limits = *self.limits.lock();
    let ended = self.carry(id, source, rx.to_async(), limits).await;
    self.open.lock().channels.remove(&id);
    if self.served.log {
      eprintln!("app: push {url} -> closed {id} {}", ended.unwrap_or("by the page"));
    }
  }

  /// Carries one socket or stream until the page lets go of it, it ends or the page falls behind. Answers why the window closed it, `None` when the page did.
  async fn carry(&self, id: u64, mut source: Source, mut told: mpsc::UnboundedAsyncReceiver<Told>, limits: PushLimits) -> Option<&'static str> {
    let mut queued: VecDeque<String> = VecDeque::new();
    let mut bytes = 0usize;
    let mut flying = 0usize;
    let mut ended = false;
    loop {
      if flying < limits.flying && !queued.is_empty() {
        let frames: Vec<String> = queued.drain(..queued.len().min(limits.flying - flying)).collect();
        flying += frames.len();
        bytes -= frames.iter().map(String::len).sum::<usize>();
        self.send("push", format!("{id},[{}]", frames.iter().map(|frame| literal(frame)).collect::<Vec<_>>().join(",")));
      }
      if queued.len() > limits.queued || bytes > limits.queued_bytes {
        self.send("shut", format!("{id},1013,{}", literal(BEHIND)));
        return Some("behind");
      }
      if ended && queued.is_empty() {
        self.send("shut", format!("{id},1000,{}", literal("the stream ended")));
        return Some("ended");
      }
      tokio::select! {
        biased;
        heard = told.recv() => match heard {
          Ok(Told::Read(count)) => flying = flying.saturating_sub(count),
          Ok(Told::Said(text)) => source.said(&text),
          Err(_) => return None,
        },
        frame = source.next(), if !ended => match frame {
          Some(frame) => {
            let mut next = Some(frame);
            while let Some(frame) = next {
              bytes += frame.len();
              queued.push_back(frame);
              next = (queued.len() <= limits.queued && bytes <= limits.queued_bytes).then(|| source.ready()).flatten();
            }
          }
          None => ended = true,
        },
      }
    }
  }

  async fn source(&self, socket: bool, url: &str, last: Option<String>) -> Result<Source, (u16, String)> {
    if !url.starts_with('/') || url.starts_with("//") {
      return Err((400, "a socket or a stream in this window opens a path of the application".to_owned()));
    }
    let mut request = http::Request::get(url);
    if !socket {
      request = request.header(http::header::ACCEPT, "text/event-stream");
      if let Some(last) = last.filter(|last| !last.is_empty()) {
        request = request.header("last-event-id", last);
      }
    }
    let request = request.body(Vec::new()).map_err(|e| (400, e.to_string()))?;
    if socket {
      return self.socket(request).await;
    }
    let response = self.served.ask(request).await;
    let status = response.status().as_u16();
    if status == 200 && streams(response.headers()) {
      return Ok(Source::Events(Box::new(Events::over(response.into_body()))));
    }
    let text = refusal(response).await;
    Err((status, if status == 200 { "not an event stream".to_owned() } else { text }))
  }

  #[cfg(feature = "ws")]
  async fn socket(&self, request: http::Request<Vec<u8>>) -> Result<Source, (u16, String)> {
    match self.served.host.pipe(self.served.outgoing(request)).await {
      Ok(pipe) => Ok(Source::Socket(pipe)),
      Err(response) => {
        self.served.incoming(response.headers());
        Err((response.status().as_u16(), refusal(response).await))
      }
    }
  }

  /// Without the `ws` feature a socket is refused as a request for it is. Where the host would have gone on to the handshake, the refusal names the feature.
  #[cfg(not(feature = "ws"))]
  async fn socket(&self, request: http::Request<Vec<u8>>) -> Result<Source, (u16, String)> {
    let response = self.served.ask(request).await;
    match response.status().as_u16() {
      101 | 200 | 400 => Err((501, "this window was built without sockets: turn on the `ws` feature of snapfire_fsr_desktop".to_owned())),
      status => Err((status, refusal(response).await)),
    }
  }
}

async fn refusal(response: http::Response<snapfire_fsr_host::Body>) -> String {
  match response.into_body().collect().await {
    Ok(body) => String::from_utf8_lossy(&body.to_bytes()).into_owned(),
    Err(e) => e.to_string(),
  }
}

/// A `text/event-stream` body read as its events, each the JSON of its `data`, with its `event` and `id` when it has them. `retry` is not read. Bytes that are not UTF-8 read as U+FFFD, as a browser reads them.
struct Events {
  body: Option<snapfire_fsr_host::Body>,
  parser: EventParser,
  ready: VecDeque<String>,
}

impl Events {
  fn over(body: snapfire_fsr_host::Body) -> Self {
    Self { body: Some(body), parser: EventParser::default(), ready: VecDeque::new() }
  }

  async fn next(&mut self) -> Option<String> {
    loop {
      if let Some(event) = self.ready.pop_front() {
        return Some(event);
      }
      let frame = self.body.as_mut()?.frame().await;
      match frame.and_then(Result::ok) {
        Some(frame) => {
          if let Ok(data) = frame.into_data() {
            self.parser.feed(&data, &mut self.ready);
          }
        }
        None => self.body = None,
      }
    }
  }
}

#[derive(Default)]
struct EventParser {
  pending: Vec<u8>,
  data: Option<String>,
  event: String,
  id: Option<String>,
}

impl EventParser {
  fn feed(&mut self, chunk: &Bytes, out: &mut VecDeque<String>) {
    self.pending.extend_from_slice(chunk);
    let mut from = 0;
    loop {
      let Some(end) = self.pending[from..].iter().position(|byte| matches!(byte, b'\n' | b'\r')).map(|at| from + at) else { break };
      if self.pending[end] == b'\r' && end + 1 == self.pending.len() {
        break;
      }
      let line = String::from_utf8_lossy(&self.pending[from..end]).into_owned();
      from = end + if self.pending[end] == b'\r' && self.pending[end + 1] == b'\n' { 2 } else { 1 };
      self.line(&line, out);
    }
    self.pending.drain(..from);
  }

  fn line(&mut self, line: &str, out: &mut VecDeque<String>) {
    if line.is_empty() {
      let event = std::mem::take(&mut self.event);
      let Some(data) = self.data.take() else { return };
      let mut json = serde_json::json!({ "data": data });
      if !event.is_empty() {
        json["event"] = serde_json::Value::String(event);
      }
      if let Some(id) = &self.id {
        json["id"] = serde_json::Value::String(id.clone());
      }
      out.push_back(json.to_string());
      return;
    }
    let (field, value) = line.split_once(':').unwrap_or((line, ""));
    let value = value.strip_prefix(' ').unwrap_or(value);
    match field {
      "data" => match &mut self.data {
        Some(data) => {
          data.push('\n');
          data.push_str(value);
        }
        None => self.data = Some(value.to_owned()),
      },
      "event" => self.event = value.to_owned(),
      "id" if !value.contains('\0') => self.id = Some(value.to_owned()),
      _ => {}
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn events(chunks: &[&[u8]]) -> Vec<serde_json::Value> {
    let mut parser = EventParser::default();
    let mut out = VecDeque::new();
    for chunk in chunks {
      parser.feed(&Bytes::copy_from_slice(chunk), &mut out);
    }
    out.iter().map(|event| serde_json::from_str(event).unwrap()).collect()
  }

  #[test]
  fn an_event_stream_reads_as_its_events_however_its_bytes_are_cut() {
    let whole: &[u8] = b": open\n\ndata: {\"topic\":\"a\"}\n\nevent: tick\nid: 7\ndata: one\ndata: two\n\ndata:tight\r\n\r\nretry: 10\nother\n\ndata: last\r\rdata: unfinished\n";
    let expected = vec![
      serde_json::json!({ "data": "{\"topic\":\"a\"}" }),
      serde_json::json!({ "data": "one\ntwo", "event": "tick", "id": "7" }),
      serde_json::json!({ "data": "tight", "id": "7" }),
      serde_json::json!({ "data": "last", "id": "7" }),
    ];
    assert_eq!(events(&[whole]), expected);
    for cut in 1..whole.len() {
      assert_eq!(events(&[&whole[..cut], &whole[cut..]]), expected, "cut at {cut}");
    }
    let bytes: Vec<&[u8]> = whole.chunks(1).collect();
    assert_eq!(events(&bytes), expected, "a byte at a time");
  }

  #[test]
  fn text_cut_inside_a_character_is_whole_again_and_bytes_that_are_not_utf8_read_as_the_replacement_character() {
    let snowman = "data: ☃ 𝄞\n\n".as_bytes();
    for cut in 1..snowman.len() {
      assert_eq!(events(&[&snowman[..cut], &snowman[cut..]]), [serde_json::json!({ "data": "☃ 𝄞" })], "cut at {cut}");
    }
    assert_eq!(events(&[b"data: a\xff\xfeb\xc3\n\n"]), [serde_json::json!({ "data": "a\u{fffd}\u{fffd}b\u{fffd}" })]);
  }

  #[test]
  fn a_literal_holds_its_text_exactly_and_nothing_in_it_ends_a_string_or_a_script() {
    for text in ["plain", "\"quoted\" and 'single'", "back\\slash\\", "</script><script>alert(1)</script>", "<!-- ]]>", "\u{2028}\u{2029}", "\0\u{1}\r\n\t\u{7f}", "𝄞 \u{fffd} \u{feff}", "${x}`"] {
      let written = literal(text);
      assert_eq!(serde_json::from_str::<String>(&written).unwrap(), text, "{written}");
      assert!(written.starts_with('"') && written.ends_with('"'));
      assert!(!written.contains(['<', '>', '\u{2028}', '\u{2029}', '\n', '\r']), "{written}");
      let inside = &written[1..written.len() - 1];
      let mut escaped = false;
      for c in inside.chars() {
        assert!(escaped || c != '"', "an unescaped quote in {written}");
        escaped = !escaped && c == '\\';
      }
      assert!(!escaped, "{written} ends inside an escape");
    }
  }
}
