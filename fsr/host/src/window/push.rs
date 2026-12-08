//! Sockets and event streams in a scheme window. A scheme response cannot stream and a custom scheme has no WebSocket upgrade, so both are carried over the window's bridge: frames go into the page as scripts and the page answers over IPC.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use bytes::Bytes;
use fibre::mpsc;
use http_body_util::BodyExt;
use parking_lot::Mutex;

use super::relay::Carried;
use super::{Emit, Served, streams};

/// Run after `BRIDGE_SCRIPT` in a scheme window. It adds `socket(url)`, `events(url)` and `stream(url, headers)` to `window.__sfDesktop`: the first answers an object with a WebSocket's `onopen`, `onmessage`, `onerror`, `onclose`, `readyState`, `send` and `close`, the second one with an EventSource's `onopen`, `onmessage`, `onerror`, `addEventListener`, `removeEventListener`, `readyState` and `close`. The third makes a GET and answers a promise of its `status`, `ok`, `headers.get(name)`, `chunks` and `cancel()`, where `chunks` is the body's text as it is written. All take a path of the application. `dropped(reason)` closes everything the page has open or is opening with code 1012, which a window calls when the host it is served by went away. A document numbers what it asks for from a number of its own, so a script answering another document names nothing in this one. A new document tells the window first, which lets go of whatever the last one opened. It then asks for what its own response goes on to write and adds each piece to its body once the document has been read.
pub const PUSH_SCRIPT: &str = r#"(()=>{
const d=window.__sfDesktop;
if(!d||d.socket||window.top!==window)return;
const post=m=>window.ipc.postMessage(JSON.stringify(m));
post({push:"reset"});
let asked=Math.floor(Math.random()*2147483648)*1048576;
const opening=new Map(),open=new Map();
const safely=(f,e)=>{if(typeof f!=="function")return;try{f(e)}catch(x){window.reportError?window.reportError(x):console.error(x)}};
const later=f=>Promise.resolve().then(f);
const whole=s=>s.replace(/[\ud800-\udbff][\udc00-\udfff]|[\ud800-\udfff]/g,m=>m.length===2?m:"\ufffd");
const begin=(kind,url,chan,last,headers)=>{const ask=++asked;opening.set(ask,chan);post({push:"open",ask,kind,url:String(url),last,headers});};
const leave=chan=>{chan.gone=true;if(chan.id!==undefined){open.delete(chan.id);post({push:"close",id:chan.id});}};
d.opened=(ask,id,head)=>{const chan=opening.get(ask);opening.delete(ask);if(!chan||chan.gone){post({push:"close",id});return;}chan.id=id;open.set(id,chan);chan.opened(head===undefined?undefined:JSON.parse(head));};
d.refused=(ask,status,text)=>{const chan=opening.get(ask);opening.delete(ask);if(chan&&!chan.gone)chan.shut(status,text,true);};
d.push=(id,frames)=>{const chan=open.get(id);if(!chan)return;for(const frame of frames){if(chan.gone)break;chan.frame(frame);}post({push:"ack",id,count:frames.length});};
d.shut=(id,code,reason)=>{const chan=open.get(id);if(!chan)return;open.delete(id);chan.gone=true;chan.shut(code,reason,false);};
d.dropped=reason=>{const all=[...opening.values(),...open.values()];opening.clear();open.clear();for(const chan of all){if(chan.gone)continue;chan.gone=true;chan.shut(1012,reason,false);}};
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
d.stream=(url,headers)=>new Promise((answer,refuse)=>{
const got=[];
let wake=null,done=false,failed=null,answered=false;
const stir=()=>{const w=wake;wake=null;if(w)w();};
const chan={
opened(head){
answered=true;
const held=new Map();
for(const [name,value] of head.headers){const key=name.toLowerCase();held.set(key,held.has(key)?held.get(key)+", "+value:value);}
const next=async()=>{for(;;){if(got.length)return{done:false,value:got.shift()};if(failed)throw failed;if(done)return{done:true,value:undefined};await new Promise(r=>{wake=r;});}};
const cancel=()=>{if(done)return;done=true;leave(chan);stir();};
answer({status:head.status,ok:head.status>=200&&head.status<300,headers:{get:name=>{const value=held.get(String(name).toLowerCase());return value===undefined?null:value;}},cancel,
chunks:{[Symbol.asyncIterator]:()=>({next,return:()=>{cancel();return Promise.resolve({done:true,value:undefined});}})}});},
frame(text){got.push(text);stir();},
shut(code,reason,refused){if(refused||!answered){refuse(new Error(reason));return;}if(code!==1000)failed=new Error(reason);done=true;stir();}};
begin("body",url,chan,undefined,headers||{});});
const fills=[];
let parsed=document.readyState!=="loading";
const fill=markup=>{try{document.body.appendChild(document.createRange().createContextualFragment(markup));}catch(x){window.reportError?window.reportError(x):console.error(x);}};
begin("rest",location.pathname+location.search,{opened(){},frame(markup){if(parsed)fill(markup);else fills.push(markup);},shut(){}});
if(!parsed)document.addEventListener("DOMContentLoaded",()=>{parsed=true;for(const markup of fills.splice(0))fill(markup);});
})();"#;

/// The reason a page is given when the window closes a socket or stream it fell behind.
const BEHIND: &str = "the page fell behind what was pushed to it";

/// The reason a page is given when a stream ended on its own.
const ENDED: &str = "the stream ended";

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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
  Socket,
  Events,
  Body,
  Rest,
}

struct Open {
  generation: u64,
  channels: HashMap<u64, mpsc::UnboundedSyncSender<Told>>,
}

struct Inner {
  served: Arc<Served>,
  emit: Emit,
  limits: Mutex<PushLimits>,
  open: Mutex<Open>,
  next: AtomicU64,
}

/// The sockets and event streams one window's page has open. The window hands it each message the page posts and evaluates each script it emits. Over a host in another process it passes the messages on and the host in that process holds what is open.
pub struct Pushes {
  held: Held,
}

enum Held {
  Here(Arc<Inner>),
  There(Carried),
}

/// The message a page posted, when it is one of the pushes' own.
pub(crate) fn pushed(body: &str) -> Option<serde_json::Value> {
  serde_json::from_str::<serde_json::Value>(body).ok().filter(|message| message.get("push").is_some_and(serde_json::Value::is_string))
}

impl Pushes {
  /// Pushes over a host in this process, numbering what the page opens from `first`.
  pub(crate) fn new(served: Arc<Served>, emit: Emit, first: u64) -> Self {
    Self { held: Held::Here(Arc::new(Inner { served, emit, limits: Mutex::new(PushLimits::default()), open: Mutex::new(Open { generation: 0, channels: HashMap::new() }), next: AtomicU64::new(first) })) }
  }

  pub(crate) fn there(carried: Carried) -> Self {
    Self { held: Held::There(carried) }
  }

  /// Sets how far a page may fall behind. A window over a host in another process is held to that host's limits.
  pub fn limits(self, limits: PushLimits) -> Self {
    if let Held::Here(inner) = &self.held {
      *inner.limits.lock() = limits;
    }
    self
  }

  /// Takes one message the page posted. Answers whether it was one of the pushes' own, which a bridge call is not. A message naming a socket this window did not open is taken and dropped.
  pub fn take(&self, body: &str) -> bool {
    match &self.held {
      Held::Here(inner) => inner.take(body),
      Held::There(carried) => pushed(body).is_some_and(|_| {
        carried.pass(body);
        true
      }),
    }
  }

  /// How many sockets and streams the page has open. Always 0 over a host in another process, which is where they are counted.
  pub fn open(&self) -> usize {
    match &self.held {
      Held::Here(inner) => inner.open.lock().channels.len(),
      Held::There(_) => 0,
    }
  }

  /// Lets go of everything the page opened: each socket leaves its topic and each stream ends. What the page was still opening is let go as it opens.
  pub fn reset(&self) {
    match &self.held {
      Held::Here(inner) => inner.reset(),
      Held::There(carried) => carried.pass(r#"{"push":"reset"}"#),
    }
  }
}

impl Inner {
  fn take(self: &Arc<Self>, body: &str) -> bool {
    let Some(message) = pushed(body) else { return false };
    let kind = message.get("push").and_then(serde_json::Value::as_str).unwrap_or_default();
    let id = message.get("id").and_then(serde_json::Value::as_u64);
    let tell = |told: Told| {
      if let Some(channel) = id.and_then(|id| self.open.lock().channels.get_mut(&id).map(|channel| channel.send(told))) {
        let _ = channel;
      }
    };
    match kind {
      "reset" => self.reset(),
      "open" => {
        let ask = message.get("ask").and_then(serde_json::Value::as_u64).unwrap_or_default();
        let url = message.get("url").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned();
        let last = message.get("last").and_then(serde_json::Value::as_str).map(str::to_owned);
        let kind = match message.get("kind").and_then(serde_json::Value::as_str) {
          Some("socket") => Kind::Socket,
          Some("events") => Kind::Events,
          Some("body") => Kind::Body,
          Some("rest") => Kind::Rest,
          _ => return true,
        };
        let headers: Vec<(String, String)> = message.get("headers").and_then(serde_json::Value::as_object).map(|headers| headers.iter().filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_owned()))).collect()).unwrap_or_default();
        let inner = self.clone();
        let generation = inner.open.lock().generation;
        self.served.runtime.spawn(async move { inner.serve(generation, ask, kind, url, last, headers).await });
      }
      "send" => {
        if let Some(data) = message.get("data").and_then(serde_json::Value::as_str) {
          tell(Told::Said(data.to_owned()));
        }
      }
      "ack" => tell(Told::Read(message.get("count").and_then(serde_json::Value::as_u64).unwrap_or_default() as usize)),
      "close" => {
        if let Some(id) = id {
          self.open.lock().channels.remove(&id);
        }
      }
      _ => {}
    }
    true
  }

  fn reset(&self) {
    let mut open = self.open.lock();
    open.generation += 1;
    open.channels.clear();
  }
}

enum Source {
  #[cfg(feature = "ws")]
  Socket(crate::socket::Pipe),
  Events(Box<Events>),
  Body(Box<Text>),
  Rest(mpsc::UnboundedAsyncReceiver<String>),
}

impl Source {
  async fn next(&mut self) -> Option<String> {
    match self {
      #[cfg(feature = "ws")]
      Source::Socket(pipe) => pipe.next().await,
      Source::Events(events) => events.next().await,
      Source::Body(text) => text.next().await,
      Source::Rest(rest) => rest.recv().await.ok(),
    }
  }

  fn ready(&mut self) -> Option<String> {
    match self {
      #[cfg(feature = "ws")]
      Source::Socket(pipe) => pipe.ready(),
      Source::Events(events) => events.ready.pop_front(),
      Source::Body(_) => None,
      Source::Rest(rest) => rest.try_recv().ok(),
    }
  }

  /// The close code and the reason the page is given once this has ended.
  fn end(&self) -> (u16, &str) {
    match self {
      #[cfg(feature = "ws")]
      Source::Socket(pipe) if pipe.behind() => (1013, BEHIND),
      Source::Body(text) => text.broke.as_deref().map_or((1000, ENDED), |broke| (1011, broke)),
      _ => (1000, ENDED),
    }
  }

  fn said(&self, _text: &str) {
    match self {
      #[cfg(feature = "ws")]
      Source::Socket(pipe) => pipe.said(_text),
      _ => {}
    }
  }
}

impl Inner {
  fn send(&self, member: &str, args: String) {
    (self.emit)(script(member, &args));
  }

  async fn serve(self: Arc<Self>, generation: u64, ask: u64, kind: Kind, url: String, last: Option<String>, headers: Vec<(String, String)>) {
    let (source, head) = match self.source(kind, &url, last, headers).await {
      Ok(opened) => opened,
      Err((status, text)) => {
        if self.served.log && kind != Kind::Rest {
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
    self.send("opened", head.map_or_else(|| format!("{ask},{id}"), |head| format!("{ask},{id},{}", literal(&head))));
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
        let (code, reason) = source.end();
        self.send("shut", format!("{id},{code},{}", literal(reason)));
        return Some(match code {
          1000 => "ended",
          1013 => "behind",
          _ => "broken",
        });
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
          None => {
            ended = true;
            if source.end().0 == 1013 {
              queued.clear();
              bytes = 0;
            }
          }
        },
      }
    }
  }

  /// What the page asked to open, with the head of the response a body answers.
  async fn source(&self, kind: Kind, url: &str, last: Option<String>, headers: Vec<(String, String)>) -> Result<(Source, Option<String>), (u16, String)> {
    if !local(url) {
      return Err((400, "a socket or a stream in this window opens a path of the application".to_owned()));
    }
    match kind {
      Kind::Socket => {
        let request = http::Request::get(url).body(Vec::new()).map_err(|e| (400, e.to_string()))?;
        Ok((self.socket(request).await?, None))
      }
      Kind::Events => {
        let mut request = http::Request::get(url).header(http::header::ACCEPT, "text/event-stream");
        if let Some(last) = last.filter(|last| !last.is_empty()) {
          request = request.header("last-event-id", last);
        }
        let response = self.served.ask(request.body(Vec::new()).map_err(|e| (400, e.to_string()))?).await;
        let status = response.status().as_u16();
        if status == 200 && streams(response.headers()) {
          return Ok((Source::Events(Box::new(Events::over(response.into_body()))), None));
        }
        let text = refusal(response).await;
        Err((status, if status == 200 { "not an event stream".to_owned() } else { text }))
      }
      Kind::Body => self.body(url, &headers).await,
      Kind::Rest => self.served.rest(url).map(|rest| (Source::Rest(rest), None)).ok_or_else(|| (404, "nothing more of this document is kept".to_owned())),
    }
  }

  /// A GET the page reads as it is written. A redirect to a path of the application is followed, as a fetch follows one.
  async fn body(&self, url: &str, headers: &[(String, String)]) -> Result<(Source, Option<String>), (u16, String)> {
    let mut url = url.to_owned();
    for _ in 0..REDIRECTS {
      let mut request = http::Request::get(&url);
      for (name, value) in headers.iter().filter(|(name, _)| !name.eq_ignore_ascii_case("cookie") && !name.eq_ignore_ascii_case("host")) {
        request = request.header(name, value);
      }
      let response = self.served.ask(request.body(Vec::new()).map_err(|e| (400, e.to_string()))?).await;
      let next = response.headers().get(http::header::LOCATION).and_then(|value| value.to_str().ok()).filter(|location| response.status().is_redirection() && local(location)).map(str::to_owned);
      if let Some(next) = next {
        url = next;
        continue;
      }
      let told: Vec<[&str; 2]> = response.headers().iter().filter(|(name, _)| *name != http::header::SET_COOKIE).filter_map(|(name, value)| Some([name.as_str(), value.to_str().ok()?])).collect();
      let head = serde_json::json!({ "status": response.status().as_u16(), "headers": told }).to_string();
      return Ok((Source::Body(Box::new(Text { body: Some(response.into_body()), pending: Vec::new(), broke: None })), Some(head)));
    }
    Err((508, "the request was redirected too many times".to_owned()))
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
      101 | 200 | 400 => Err((501, "this host was built without sockets: turn on the `ws` feature of snapfire_fsr_host".to_owned())),
      status => Err((status, refusal(response).await)),
    }
  }
}

/// How many redirects a streamed GET follows, the number a fetch follows.
const REDIRECTS: usize = 20;

/// Whether `url` is a path of the application.
fn local(url: &str) -> bool {
  url.starts_with('/') && !url.starts_with("//")
}

/// A response body read as text while it is written.
struct Text {
  body: Option<crate::Body>,
  pending: Vec<u8>,
  /// Why the body stopped before its end.
  broke: Option<String>,
}

impl Text {
  async fn next(&mut self) -> Option<String> {
    loop {
      match self.body.as_mut()?.frame().await {
        Some(Ok(frame)) => {
          if let Ok(data) = frame.into_data() {
            self.pending.extend_from_slice(&data);
            let text = decode(&mut self.pending, false);
            if !text.is_empty() {
              return Some(text);
            }
          }
        }
        ended => {
          self.broke = ended.and_then(Result::err).map(|e| e.to_string());
          self.body = None;
          let text = decode(&mut self.pending, true);
          return (!text.is_empty()).then_some(text);
        }
      }
    }
  }
}

/// Takes the text `pending` holds. A character cut off at its end stays for the bytes that follow, unless these are the `last`. Bytes that are not UTF-8 read as U+FFFD, as a browser reads them.
fn decode(pending: &mut Vec<u8>, last: bool) -> String {
  let mut out = String::new();
  let mut from = 0;
  while from < pending.len() {
    match std::str::from_utf8(&pending[from..]) {
      Ok(text) => {
        out.push_str(text);
        from = pending.len();
      }
      Err(e) => {
        let good = from + e.valid_up_to();
        out.push_str(&String::from_utf8_lossy(&pending[from..good]));
        match e.error_len() {
          Some(bad) => {
            out.push('\u{fffd}');
            from = good + bad;
          }
          None if last => {
            out.push('\u{fffd}');
            from = pending.len();
          }
          None => {
            from = good;
            break;
          }
        }
      }
    }
  }
  pending.drain(..from);
  out
}

async fn refusal(response: http::Response<crate::Body>) -> String {
  match response.into_body().collect().await {
    Ok(body) => String::from_utf8_lossy(&body.to_bytes()).into_owned(),
    Err(e) => e.to_string(),
  }
}

/// A `text/event-stream` body read as its events, each the JSON of its `data`, with its `event` and `id` when it has them. `retry` is not read. Bytes that are not UTF-8 read as U+FFFD, as a browser reads them.
struct Events {
  body: Option<crate::Body>,
  parser: EventParser,
  ready: VecDeque<String>,
}

impl Events {
  fn over(body: crate::Body) -> Self {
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
  fn a_body_cut_inside_a_character_reads_as_the_same_text_and_bytes_that_are_not_utf8_as_the_replacement_character() {
    let whole = "N ☃ 𝄞\nS é".as_bytes();
    for cut in 0..=whole.len() {
      let mut pending = whole[..cut].to_vec();
      let mut text = decode(&mut pending, false);
      pending.extend_from_slice(&whole[cut..]);
      text.push_str(&decode(&mut pending, true));
      assert_eq!(text, "N ☃ 𝄞\nS é", "cut at {cut}");
      assert!(pending.is_empty());
    }
    let mut pending = b"a\xffb\xe2\x98".to_vec();
    assert_eq!(decode(&mut pending, false), "a\u{fffd}b");
    assert_eq!(pending, b"\xe2\x98");
    assert_eq!(decode(&mut pending, true), "\u{fffd}");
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
