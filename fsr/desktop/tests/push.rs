//! Sockets and event streams in a scheme window: the page's half runs in QuickJS against the window's half and a host in process.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use snapfire_fsr_core::Value;
use snapfire_fsr_desktop::{BRIDGE_SCRIPT, Handler, PUSH_SCRIPT, PushLimits, Pushes, scheme};
use snapfire_fsr_host::socket::{On, Reply, Row};
use snapfire_fsr_host::{Host, HostBuilder};

const PLAN: &str = r#"(plan 2)
(route /
  (node 0 shell#document (slot content (node 1 routes/index/page.tsx#default))))
(action room.enter
  lowered
  (module routes/index/actions.ts)
  (body (session-set room () (. (input) room)) (ret (session room))))
"#;

static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn app() -> PathBuf {
  let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-desktop-push-{}-{next}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  std::fs::create_dir_all(dir.join("generated")).unwrap();
  std::fs::write(dir.join("generated/plan.sexp"), PLAN).unwrap();
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{}}"#).unwrap();
  std::fs::write(dir.join("app.toml"), "[app]\ndir = \".\"\n\n[server]\nlisten = \"127.0.0.1:0\"\n\n[session]\nkey = \"test-key\"\nttl = \"10m\"\n").unwrap();
  dir
}

/// A scheme window without the window: the handler its requests go to, the bridge half and the scripts it would evaluate in the page.
struct Window {
  runtime: tokio::runtime::Runtime,
  host: Arc<Host>,
  handler: Handler,
  pushes: Pushes,
  scripts: std::sync::mpsc::Receiver<String>,
}

fn window(build: impl FnOnce(HostBuilder) -> HostBuilder, limits: PushLimits) -> Window {
  let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
  let host = Arc::new(build(Host::from(app().join("app.toml")).unwrap()).build().unwrap());
  let handler = scheme(host.clone(), runtime.handle().clone(), None, false);
  let (emit, scripts) = std::sync::mpsc::channel::<String>();
  let pushes = handler.pushes(move |script| drop(emit.send(script))).expect("a handler over a host carries its pushes").limits(limits);
  Window { runtime, host, handler, pushes, scripts }
}

const PATIENCE: Duration = Duration::from_secs(10);

impl Window {
  /// Hands the page's messages to the window and the window's scripts to the page until `done`.
  fn pump(&self, page: &Page, what: &str, done: impl Fn() -> bool) {
    let end = Instant::now() + PATIENCE;
    loop {
      self.hear(page);
      while let Ok(script) = self.scripts.try_recv() {
        page.run(&script);
      }
      self.hear(page);
      if done() {
        return;
      }
      assert!(Instant::now() < end, "{what}: {}", page.read("t"));
      if let Ok(script) = self.scripts.recv_timeout(Duration::from_millis(5)) {
        page.run(&script);
      }
    }
  }

  fn hear(&self, page: &Page) {
    let posted: Vec<String> = page.posted.borrow_mut().drain(..).collect();
    for message in posted {
      assert!(self.pushes.take(&message), "the window takes {message}");
    }
  }

  /// Waits for something true of the host alone, with no page reading.
  fn until(&self, what: &str, done: impl Fn() -> bool) {
    let end = Instant::now() + PATIENCE;
    while !done() {
      assert!(Instant::now() < end, "{what}");
      std::thread::sleep(Duration::from_millis(2));
    }
  }

  /// The status and text a request through the scheme handler answers with.
  fn over_http(&self, method: &str, path: &str, body: &str) -> (u16, String) {
    let (answered, answer) = std::sync::mpsc::channel();
    let request = http::Request::builder().method(method).uri(format!("app://localhost{path}")).header("content-type", "application/json").body(body.as_bytes().to_vec()).unwrap();
    self.handler.answer(request, Box::new(move |response| drop(answered.send(response))));
    let response = answer.recv_timeout(PATIENCE).expect("the handler answers");
    (response.status().as_u16(), String::from_utf8_lossy(response.body()).into_owned())
  }
}

const DOCUMENT: &str = r#"
globalThis.window = globalThis;
window.top = window;
window.ipc = { postMessage: (message) => __post(message) };
let __timer = 0;
const __timers = new Map();
globalThis.setTimeout = (run) => { __timers.set(++__timer, run); return __timer; };
globalThis.clearTimeout = (id) => { __timers.delete(id); };
globalThis.__elapse = () => { const due = [...__timers.values()]; __timers.clear(); for (const run of due) run(); return due.length; };
globalThis.t = { opened: 0, got: [], closed: [], errors: [], thrown: [] };
globalThis.reportError = (e) => { t.thrown.push(String(e)); };
globalThis.watch = (url) => {
  const s = window.__sfDesktop.socket(url);
  s.onopen = () => { t.opened++; };
  s.onmessage = (e) => { t.got.push(e.data); };
  s.onerror = () => { t.errors.push("error"); };
  s.onclose = (e) => { t.closed.push({ code: e.code, reason: e.reason, status: e.status }); };
  return s;
};
globalThis.follow = (url) => {
  const s = window.__sfDesktop.events(url);
  s.onopen = () => { t.opened++; };
  s.onmessage = (e) => { t.got.push(e.data); };
  s.onerror = (e) => { t.errors.push({ status: e.status, reason: e.reason, state: s.readyState }); };
  return s;
};
"#;

/// The client's modules as the host embeds them, which sit in one directory and import each other by `./name.js`.
struct Client;

impl rquickjs::loader::Resolver for Client {
  fn resolve<'js>(&mut self, _ctx: &rquickjs::Ctx<'js>, _base: &str, name: &str, _attributes: Option<rquickjs::loader::ImportAttributes<'js>>) -> rquickjs::Result<String> {
    Ok(name.trim_start_matches("./").to_owned())
  }
}

impl rquickjs::loader::Loader for Client {
  fn load<'js>(&mut self, ctx: &rquickjs::Ctx<'js>, name: &str, _attributes: Option<rquickjs::loader::ImportAttributes<'js>>) -> rquickjs::Result<rquickjs::Module<'js>> {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../host/embedded/client").join(name);
    let source = std::fs::read_to_string(&file).map_err(|_| rquickjs::Error::new_loading(name))?;
    rquickjs::Module::declare(ctx.clone(), name, source)
  }
}

/// One document: a fresh JavaScript context with the window's two scripts run in it, as the webview runs them before the page's own.
struct Page {
  _runtime: rquickjs::Runtime,
  context: rquickjs::Context,
  posted: Rc<RefCell<VecDeque<String>>>,
}

impl Page {
  fn load() -> Self {
    let runtime = rquickjs::Runtime::new().unwrap();
    let context = rquickjs::Context::full(&runtime).unwrap();
    let posted: Rc<RefCell<VecDeque<String>>> = Rc::default();
    let heard = posted.clone();
    context.with(|ctx| {
      let post = rquickjs::Function::new(ctx.clone(), move |message: String| heard.borrow_mut().push_back(message)).unwrap();
      ctx.globals().set("__post", post).unwrap();
    });
    let page = Self { _runtime: runtime, context, posted };
    page.run(DOCUMENT);
    page.run(BRIDGE_SCRIPT);
    page.run(PUSH_SCRIPT);
    page
  }

  /// Runs `source` as a module that may import the client's own modules, as the host serves them.
  fn module(&self, source: &str) {
    use rquickjs::CatchResultExt;
    self._runtime.set_loader(Client, Client);
    self.context.with(|ctx| {
      let evaluated = rquickjs::Module::declare(ctx.clone(), "page", source).and_then(|module| module.eval()).and_then(|(_, promise)| promise.finish::<rquickjs::Value>()).catch(&ctx);
      if let Err(e) = evaluated {
        panic!("the page's module threw {e}");
      }
      assert!(ctx.drain_jobs().is_ok(), "a job the module queued threw");
    });
    assert_eq!(self.json("t.thrown"), serde_json::json!([]));
  }

  fn run(&self, script: &str) {
    use rquickjs::CatchResultExt;
    self.context.with(|ctx| {
      if let Err(e) = ctx.eval::<rquickjs::Value, _>(script).catch(&ctx) {
        panic!("the page threw {e} running {}", script.chars().take(400).collect::<String>());
      }
      assert!(ctx.drain_jobs().is_ok(), "a job the page queued threw");
    });
  }

  /// A page expression as JSON.
  fn read(&self, expression: &str) -> String {
    use rquickjs::CatchResultExt;
    self.context.with(|ctx| ctx.eval::<String, _>(format!("JSON.stringify({expression})")).catch(&ctx).unwrap_or_else(|e| panic!("{expression}: {e}")))
  }

  fn json(&self, expression: &str) -> serde_json::Value {
    serde_json::from_str(&self.read(expression)).unwrap()
  }

  fn count(&self, expression: &str) -> usize {
    self.json(expression).as_u64().expect("a count") as usize
  }
}

fn echoing(builder: HostBuilder) -> HostBuilder {
  builder.socket(|who, on| match on {
    On::Joined => Reply::sender([Row::new("joined", Value::str(who.topic.clone()))]),
    On::Said(row) => Reply::everyone([row]),
    On::Left => Reply::default(),
  })
}

fn rows(frame: &serde_json::Value) -> serde_json::Value {
  serde_json::from_str::<serde_json::Value>(frame.as_str().expect("a frame is text")).unwrap()["rows"].clone()
}

#[test]
fn a_thousand_rows_pushed_to_a_topic_reach_the_page_in_order_and_what_the_page_sends_reaches_the_application() {
  let window = window(echoing, PushLimits::default());
  let page = Page::load();
  page.run("globalThis.ticks = watch('/_sf/socket?topic=ticks')");
  assert_eq!(page.count("ticks.readyState"), 0, "connecting until the window answers");
  window.pump(&page, "the socket opens", || page.count("t.opened") == 1 && page.count("t.got.length") == 1);
  assert_eq!(page.count("ticks.readyState"), 1);
  assert_eq!(rows(&page.json("t.got[0]")), serde_json::json!([{ "key": "joined", "value": "ticks" }]));
  assert_eq!(window.host.sockets().on("ticks"), 1, "the page's socket is in the host's registry");

  for n in 0..1000 {
    window.host.sockets().push("ticks", [Row::new("tick", Value::Int(n))]);
  }
  window.pump(&page, "every row arrives", || page.count("t.got.length") == 1001);
  let got = page.json("t.got.slice(1).map((frame) => JSON.parse(frame).rows[0].value)");
  assert_eq!(got, serde_json::Value::from((0..1000).collect::<Vec<u64>>()), "in the order pushed, none lost and none twice");

  page.run("ticks.send(JSON.stringify({ key: 'said', value: 'hello' }))");
  window.pump(&page, "what the page said comes back", || page.count("t.got.length") == 1002);
  assert_eq!(rows(&page.json("t.got[1001]")), serde_json::json!([{ "key": "said", "value": "hello" }]));
  assert_eq!(page.json("t.thrown"), serde_json::json!([]));
}

#[test]
fn the_topic_rule_refuses_a_socket_and_a_stream_in_the_window_as_it_does_a_request_with_the_session_a_request_has() {
  let window = window(|builder| echoing(builder).topics(|topic, session, _| session.get("room") == Some(Value::str(topic))), PushLimits::default());
  let page = Page::load();

  let (status, text) = window.over_http("GET", "/_sf/socket?topic=den", "");
  assert_eq!((status, text.as_str()), (403, "not yours to open: den"));
  page.run("globalThis.den = watch('/_sf/socket?topic=den')");
  window.pump(&page, "the socket is refused", || page.count("t.closed.length") == 1);
  assert_eq!(page.json("t.closed[0]"), serde_json::json!({ "code": 1006, "reason": text, "status": status }), "the open fails with what a request answers");
  assert_eq!(page.json("[t.opened, t.errors, den.readyState]"), serde_json::json!([0, ["error"], 3]));
  assert_eq!(window.host.sockets().on("den"), 0);

  let (status, text) = window.over_http("GET", "/_sf/live?topics=den", "");
  assert_eq!((status, text.as_str()), (403, "not yours to follow: den"));
  page.run("globalThis.board = follow('/_sf/live?topics=den')");
  window.pump(&page, "the stream is refused", || page.count("t.errors.length") == 2);
  assert_eq!(page.json("t.errors[1]"), serde_json::json!({ "status": status, "reason": text, "state": 2 }), "a refused stream is closed for good");
  assert_eq!(page.count("__elapse()"), 0, "and does not try again");

  assert_eq!(window.over_http("POST", "/_sf/action/room.enter", r#"{"room":"den"}"#), (200, "\"den\"".to_owned()));
  page.run("t.closed = []; globalThis.den = watch('/_sf/socket?topic=den')");
  window.pump(&page, "the session the window's requests hold opens the topic", || page.count("t.opened") == 1);
  assert_eq!(window.host.sockets().on("den"), 1);
  page.run("globalThis.other = watch('/_sf/socket?topic=attic')");
  window.pump(&page, "another topic is still refused", || page.count("t.closed.length") == 1);
  assert_eq!(page.json("t.closed[0].reason"), serde_json::json!("not yours to open: attic"));
}

const HOSTILE: [&str; 9] = [
  "</script><script>globalThis.pwned = 1</script>",
  "\");globalThis.pwned = 1;//",
  "']);globalThis.pwned = 1;//",
  "\u{2028}globalThis.pwned = 1\u{2029}globalThis.pwned = 1",
  "`${globalThis.pwned = 1}`",
  "a backslash at the end \\",
  "\\\");globalThis.pwned = 1;//",
  "\u{0}\u{1}\r\n\t\u{7f}\u{85}\u{feff}",
  "𝄞 and \u{fffd} and <!-- --> ]]>",
];

#[test]
fn content_reaches_the_page_as_a_websocket_carries_it_and_none_of_it_runs_as_script() {
  let window = window(echoing, PushLimits::default());
  let page = Page::load();
  let mut witness = window.runtime.block_on(window.host.pipe(http::Request::get("/_sf/socket?topic=wild").body(bytes::Bytes::new()).unwrap())).ok().expect("a witness on the topic");
  assert!(witness.ready().is_some(), "the witness is told it joined");
  page.run("globalThis.wild = watch('/_sf/socket?topic=wild')");
  window.pump(&page, "the socket opens", || page.count("t.got.length") == 1);

  let mut pushed = Vec::new();
  for (at, text) in HOSTILE.iter().enumerate() {
    window.host.sockets().push("wild", [Row::new(format!("{text}/{at}"), Value::str(*text))]);
    pushed.push(text.to_string());
  }
  window.host.sockets().push("wild", [Row::new("bytes", Value::Bytes(vec![0xff, 0xfe, 0x00, 0x80, 0xc3, 0x28]))]);
  window.pump(&page, "the hostile rows arrive", || page.count("t.got.length") == 2 + HOSTILE.len());

  let carried: Vec<String> = (0..=HOSTILE.len()).map(|_| witness.ready().expect("the witness holds the same frames")).collect();
  assert_eq!(page.json("t.got.slice(1)"), serde_json::Value::from(carried), "each frame is the text a WebSocket would carry, unchanged");
  assert_eq!(page.json("t.got.slice(1, -1).map((frame) => JSON.parse(frame).rows[0].value)"), serde_json::Value::from(pushed));
  assert_eq!(page.read("typeof globalThis.pwned"), "\"undefined\"", "nothing a row held ran");

  page.run(r#"wild.send('{"key":"said","value":"lone \ud800 surrogate </script>\u2028"}')"#);
  window.pump(&page, "what the page said comes back", || page.count("t.got.length") == 3 + HOSTILE.len());
  assert_eq!(rows(&page.json("t.got[t.got.length - 1]")), serde_json::json!([{ "key": "said", "value": "lone \u{fffd} surrogate </script>\u{2028}" }]), "a lone surrogate is replaced, as a WebSocket replaces it");

  let topic = "\");globalThis.pwned = 1;//</script>\u{2028}";
  let window = window_refusing(topic);
  let page = Page::load();
  page.run(&format!("globalThis.shut = watch('/_sf/socket?topic=' + encodeURIComponent({}))", serde_json::to_string(topic).unwrap()));
  window.pump(&page, "the socket is refused", || page.count("t.closed.length") == 1);
  assert_eq!(page.json("t.closed[0].reason"), serde_json::json!(format!("not yours to open: {topic}")));
  page.run(&format!("globalThis.board = follow('/_sf/live?topics=' + encodeURIComponent({}))", serde_json::to_string("a\u{2028}\"</script>").unwrap()));
  window.pump(&page, "the stream opens", || page.count("t.opened") == 1);
  window.host.publish("a\u{2028}\"</script>");
  window.pump(&page, "the topic arrives", || page.count("t.got.length") == 1);
  assert_eq!(page.json("JSON.parse(t.got[0])"), serde_json::json!({ "topic": "a\u{2028}\"</script>" }));
  assert_eq!(page.read("typeof globalThis.pwned"), "\"undefined\"", "nothing a refusal or a topic held ran");
  assert_eq!(page.json("t.thrown"), serde_json::json!([]));
}

fn window_refusing(refused: &'static str) -> Window {
  window(move |builder| echoing(builder).topics(move |topic, _, _| topic != refused), PushLimits::default())
}

#[test]
fn closing_a_socket_loading_another_page_or_closing_the_window_leaves_the_topic_and_a_later_push_goes_nowhere() {
  let window = window(echoing, PushLimits::default());
  let page = Page::load();
  page.run("globalThis.one = watch('/_sf/socket?topic=room'); globalThis.two = watch('/_sf/socket?topic=room'); globalThis.board = follow('/_sf/live?topics=board')");
  window.pump(&page, "both sockets and the stream open", || page.count("t.opened") == 3 && page.count("t.got.length") == 2);
  assert_eq!((window.host.sockets().on("room"), window.pushes.open()), (2, 3));

  page.run("one.close()");
  window.pump(&page, "the closed socket leaves", || window.host.sockets().on("room") == 1 && window.pushes.open() == 2);
  assert_eq!(page.json("[one.readyState, t.closed]"), serde_json::json!([3, [{ "code": 1000, "reason": "" }]]));
  window.host.sockets().push("room", [Row::new("tick", Value::Int(1))]);
  window.pump(&page, "the open socket still hears the topic", || page.count("t.got.length") == 3);

  page.run("globalThis.late = watch('/_sf/socket?topic=room')");
  let reloaded = Page::load();
  window.hear(&page);
  window.pump(&reloaded, "a new document lets go of everything the last one opened", || window.host.sockets().on("room") == 0 && window.pushes.open() == 0);
  window.host.sockets().push("room", [Row::new("tick", Value::Int(2))]);
  window.host.publish("board");
  reloaded.run("globalThis.mine = watch('/_sf/socket?topic=room')");
  window.pump(&reloaded, "the new document opens its own", || reloaded.count("t.opened") == 1 && reloaded.count("t.got.length") == 1);
  assert_eq!(rows(&reloaded.json("t.got[0]")), serde_json::json!([{ "key": "joined", "value": "room" }]), "it hears nothing meant for the document before it");
  assert_eq!(reloaded.json("t.thrown"), serde_json::json!([]));
  reloaded.run("window.__sfDesktop.push(1, ['stale']); window.__sfDesktop.shut(1, 1000, 'stale'); window.__sfDesktop.opened(99, 99); window.__sfDesktop.refused(98, 403, 'stale')");
  assert_eq!(reloaded.count("t.got.length"), 1, "a script for a socket the document never opened does nothing");

  window.pushes.reset();
  window.until("the window closing lets go of the rest", || window.host.sockets().on("room") == 0 && window.pushes.open() == 0);
  window.host.sockets().push("room", [Row::new("tick", Value::Int(3))]);
  assert!(window.scripts.recv_timeout(Duration::from_millis(50)).is_err(), "nothing is sent for a socket that is gone");
  assert!(window.pushes.take(r#"{"push":"send","id":1,"data":"{}"}"#), "a message for a socket that is gone is taken and dropped");
  assert!(!window.pushes.take(r#"{"id":1,"method":"openFile","args":{}}"#), "a bridge call is not the pushes' to take");
}

#[test]
fn a_live_topic_published_reaches_the_page_that_follows_it() {
  let window = window(|builder| builder, PushLimits::default());
  let page = Page::load();
  page.run("globalThis.board = follow('/_sf/live?topics=board,clock')");
  window.pump(&page, "the stream opens", || page.count("t.opened") == 1);
  assert_eq!(page.count("board.readyState"), 1);
  window.host.publish("elsewhere");
  window.host.publish("board");
  window.host.publish("clock");
  window.host.publish("board");
  window.pump(&page, "each publish of a followed topic arrives", || page.count("t.got.length") == 3);
  assert_eq!(page.json("t.got.map((data) => JSON.parse(data).topic)"), serde_json::json!(["board", "clock", "board"]));

  page.run("board.close()");
  window.pump(&page, "the closed stream is let go", || window.pushes.open() == 0);
  window.host.publish("board");
  assert!(window.scripts.recv_timeout(Duration::from_millis(50)).is_err(), "a closed stream hears nothing");
  assert_eq!(page.json("[board.readyState, t.got.length, t.thrown]"), serde_json::json!([2, 3, []]));
}

#[test]
fn a_page_that_stops_reading_is_closed_at_the_bound_and_nothing_more_is_kept_for_it() {
  let limits = PushLimits { flying: 4, queued: 16, queued_bytes: 1 << 20 };
  let window = window(echoing, limits);
  let page = Page::load();
  page.run("globalThis.ticks = watch('/_sf/socket?topic=ticks')");
  window.pump(&page, "the socket opens", || page.count("t.got.length") == 1);

  for n in 0..10_000 {
    window.host.sockets().push("ticks", [Row::new("tick", Value::Int(n))]);
  }
  window.until("the window closes the socket of a page that reads nothing", || window.host.sockets().on("ticks") == 0 && window.pushes.open() == 0);
  for n in 0..10_000 {
    window.host.sockets().push("ticks", [Row::new("late", Value::Int(n))]);
  }
  let mut held = Vec::new();
  while let Ok(script) = window.scripts.recv_timeout(Duration::from_millis(50)) {
    held.push(script);
  }
  let bytes: usize = held.iter().map(String::len).sum();
  assert!(held.len() <= limits.flying + 1 && bytes < 2048, "the window sent the page no more than it may have in flight, then the close: {} scripts, {bytes} bytes", held.len());

  for script in &held {
    page.run(script);
  }
  assert_eq!(page.json("t.got.slice(1).map((frame) => JSON.parse(frame).rows[0].value)"), serde_json::json!([0, 1, 2, 3]), "what was in flight still arrives in order");
  assert_eq!(page.json("[t.closed, ticks.readyState]"), serde_json::json!([[{ "code": 1013, "reason": "the page fell behind what was pushed to it" }], 3]), "the page is told why, so it can open again");

  page.run("t.got = []; globalThis.again = watch('/_sf/socket?topic=ticks')");
  window.pump(&page, "the page opens again and the application sees it join", || page.count("t.got.length") == 1);
  assert_eq!(rows(&page.json("t.got[0]")), serde_json::json!([{ "key": "joined", "value": "ticks" }]));

  let slow = PushLimits { flying: 4, queued: 1 << 20, queued_bytes: 4096 };
  let window = self::window(echoing, slow);
  let page = Page::load();
  page.run("globalThis.ticks = watch('/_sf/socket?topic=ticks')");
  window.pump(&page, "the socket opens", || page.count("t.got.length") == 1);
  for _ in 0..64 {
    window.host.sockets().push("ticks", [Row::new("blob", Value::str("x".repeat(1024)))]);
  }
  window.until("the bytes kept for a page are bounded too", || window.host.sockets().on("ticks") == 0);
}

#[test]
fn the_clients_socket_and_live_go_over_the_window_where_it_carries_them() {
  let window = window(echoing, PushLimits::default());
  let page = Page::load();
  page.run(
    r#"
    globalThis.WebSocket = function () { throw new Error("the page opened a WebSocket, which a scheme window cannot carry"); };
    globalThis.EventSource = function () { throw new Error("the page opened an EventSource, which a scheme window cannot carry"); };
    globalThis.addEventListener = () => {};
    globalThis.removeEventListener = () => {};
    globalThis.addEventListener("unhandledrejection", () => {});
    "#,
  );
  page.module(
    r#"
    import { socket } from "socket.js";
    import { live } from "live.js";
    globalThis.ticks = socket("ticks", { onOpen: () => { t.opened++; }, onRow: (key, value) => { t.got.push([key, value]); }, onClose: () => { t.closed.push("dropped"); } });
    globalThis.unfollow = live(["board"], { onTopic: (topic) => { t.got.push(["topic", topic]); } });
    "#,
  );
  window.pump(&page, "the client's socket opens over the window", || page.count("t.opened") == 1 && page.count("t.got.length") == 1 && window.pushes.open() == 2);
  assert_eq!(page.json("[t.got, ticks.open()]"), serde_json::json!([[["joined", "ticks"]], true]));

  window.host.sockets().push("ticks", [Row::new("tick", Value::Int(1)), Row::new("tock", Value::str("two"))]);
  window.host.publish("board");
  window.pump(&page, "rows and a topic arrive", || page.count("t.got.length") == 4);
  let mut got: Vec<String> = page.json("t.got.slice(1)").as_array().unwrap().iter().map(|entry| entry.to_string()).collect();
  got.sort();
  assert_eq!(got, [r#"["tick",1]"#, r#"["tock","two"]"#, r#"["topic","board"]"#]);

  page.run("ticks.send('draft', 'hello')");
  window.pump(&page, "what the client sends comes back as a row", || page.count("t.got.length") == 5);
  assert_eq!(page.json("t.got[4]"), serde_json::json!(["draft", "hello"]));

  page.run("ticks.close(); unfollow()");
  window.pump(&page, "closing both lets go of them", || window.pushes.open() == 0 && window.host.sockets().on("ticks") == 0);
  assert_eq!(page.json("[ticks.open(), t.closed, t.thrown]"), serde_json::json!([false, [], []]), "a socket the page closed does not report a drop");
}

#[test]
fn the_development_refresh_script_hears_the_host_over_the_window() {
  let window = window(|builder| builder, PushLimits::default());
  let page = Page::load();
  page.run(
    r#"
    globalThis.EventSource = function () { throw new Error("the page opened an EventSource, which a scheme window cannot carry"); };
    globalThis.addEventListener = () => {};
    globalThis.document = { addEventListener() {}, querySelectorAll: () => [], getElementById: () => null };
    globalThis.location = { href: "app://localhost/", reload() { t.got.push("reload"); } };
    window.__sf = { refresh() { t.got.push("refresh"); } };
    "#,
  );
  let script = snapfire_fsr_host::shell::dev_script("-", &[], None);
  page.run(script.strip_prefix("<script>").and_then(|script| script.strip_suffix("</script>")).expect("one script element"));
  window.pump(&page, "the refresh stream opens", || window.pushes.open() == 1);
  window.host.changed();
  window.pump(&page, "a change the host announces refreshes the page", || page.count("t.got.length") == 1);
  assert_eq!(page.json("[t.got, t.thrown]"), serde_json::json!([["refresh"], []]));
}
