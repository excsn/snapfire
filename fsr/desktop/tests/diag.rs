//! A window under `fsr dev --desktop` logs what it and its page do and answers `fsr window` on its control channel.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use parking_lot::Mutex;
use snapfire_fsr_desktop::diag::{self, Ask, CONTROL_FILE, Diagnostics, LOG_FILE, Log, OLD_LOG_FILE, Order, PAGE_SCRIPT, TRACE_PREFIX};
use snapfire_fsr_host::window::Look;

fn scratch(name: &str) -> PathBuf {
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-diag-{name}-{}-{nanos}", std::process::id()));
  std::fs::create_dir_all(&dir).unwrap();
  dir
}

fn lines(path: &std::path::Path) -> Vec<serde_json::Value> {
  std::fs::read_to_string(path).unwrap_or_default().lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

#[test]
fn the_log_holds_a_line_per_record_with_its_time_source_and_kind_and_no_empty_fields() {
  let dir = scratch("lines");
  std::fs::write(dir.join(LOG_FILE), "left from the last run\n").unwrap();
  let log = Log::create(&dir, 1 << 20).unwrap();
  log.write("window", "file-drag", serde_json::json!({ "step": "enter", "x": 3, "paths": ["/a.wav"], "gone": null, "kind": "forged" }));
  log.write("page", "event", serde_json::json!({ "type": "drop" }));
  let written = lines(log.path());
  assert_eq!(written.len(), 2, "a new log starts empty");
  assert_eq!(written[0]["source"], "window");
  assert_eq!(written[0]["kind"], "file-drag");
  assert_eq!(written[0]["paths"], serde_json::json!(["/a.wav"]));
  assert!(written[0].get("gone").is_none());
  assert!(written[0]["ms"].is_u64());
  assert_eq!(written[1]["kind"], "event");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_full_log_moves_aside_and_starts_again_and_clearing_empties_both() {
  let dir = scratch("limit");
  let log = Log::create(&dir, 300).unwrap();
  for step in 0..20 {
    log.write("window", "resize", serde_json::json!({ "width": step, "height": 600 }));
  }
  let size = std::fs::metadata(dir.join(LOG_FILE)).unwrap().len();
  assert!(size <= 300, "the log grew to {size} bytes");
  assert!(dir.join(OLD_LOG_FILE).is_file());
  let last = lines(&dir.join(LOG_FILE)).pop().unwrap();
  assert_eq!(last["width"], 19, "the newest line is in the current log");
  log.clear();
  assert_eq!(std::fs::metadata(dir.join(LOG_FILE)).unwrap().len(), 0);
  assert!(!dir.join(OLD_LOG_FILE).exists());
  log.write("window", "focus", serde_json::json!({ "focused": true }));
  assert_eq!(lines(&dir.join(LOG_FILE)).len(), 1, "the log goes on after it is cleared");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_page_line_carries_its_kind_and_only_errors_reach_the_terminal() {
  let (kind, fields) = diag::page_line(&format!("{TRACE_PREFIX}{}", r#"{"kind":"console","level":"error","text":"boom"}"#)).unwrap();
  assert_eq!(kind, "console");
  assert_eq!(fields, serde_json::json!({ "level": "error", "text": "boom" }));
  assert_eq!(diag::page_error(&kind, &fields).unwrap(), "window: page error: boom");
  assert!(diag::page_error("console", &serde_json::json!({ "level": "warn", "text": "careful" })).is_none());
  assert!(diag::page_error("event", &serde_json::json!({ "type": "drop" })).is_none());
  assert_eq!(diag::page_error("error", &serde_json::json!({ "text": "x is undefined", "at": "app.js:3" })).unwrap(), "window: page error at app.js:3: x is undefined");
  assert!(diag::page_line(r#"{"id":1,"method":"openFile"}"#).is_none(), "a bridge call is not a log line");
}

#[test]
fn the_control_channel_looks_watches_and_clears_for_the_token_it_wrote_and_goes_with_the_window() {
  let dir = scratch("control");
  let watched: Arc<Mutex<Vec<Vec<String>>>> = Arc::default();
  let heard = watched.clone();
  let running = diag::start(&Diagnostics::new(&dir), move |order| match order {
    Order::Look(script, reply) => reply(Ok(Look { picture: vec![137, 80, 78, 71], width: 800.0, height: 600.0, page: format!("answered {}", script.unwrap_or_default()) })),
    Order::Watch(events) => heard.lock().push(events),
  })
  .unwrap();
  assert!(dir.join(CONTROL_FILE).is_file());

  let (told, picture) = diag::ask(&dir, |token| Ask::Look { token, script: Some("document.title".into()) }).unwrap();
  assert_eq!((told.width, told.height, told.page.as_str()), (800.0, 600.0, "answered document.title"));
  assert_eq!(picture, [137, 80, 78, 71]);

  diag::ask(&dir, |token| Ask::Watch { token, events: vec!["dragover".into(), "drop".into()] }).unwrap();
  assert_eq!(*watched.lock(), [vec!["dragover".to_owned(), "drop".to_owned()]]);

  running.log.write("window", "focus", serde_json::json!({ "focused": true }));
  diag::ask(&dir, |token| Ask::Clear { token }).unwrap();
  assert_eq!(std::fs::metadata(dir.join(LOG_FILE)).unwrap().len(), 0);

  let refused = diag::ask(&dir, |_| Ask::Clear { token: "guessed".into() }).unwrap_err();
  assert!(refused.contains("token"), "{refused}");

  drop(running);
  assert!(!dir.join(CONTROL_FILE).exists());
  let closed = diag::ask(&dir, |token| Ask::Clear { token }).unwrap_err();
  assert!(closed.contains("fsr dev --desktop"), "{closed}");
  std::fs::remove_dir_all(&dir).unwrap();
}

/// The page script in a page of its own: what it posts and the listeners it adds.
struct Page {
  _runtime: rquickjs::Runtime,
  context: rquickjs::Context,
  posted: Rc<RefCell<Vec<String>>>,
}

impl Page {
  fn new() -> Self {
    let runtime = rquickjs::Runtime::new().unwrap();
    let context = rquickjs::Context::full(&runtime).unwrap();
    let posted: Rc<RefCell<Vec<String>>> = Rc::default();
    let heard = posted.clone();
    context.with(|ctx| {
      let post = rquickjs::Function::new(ctx.clone(), move |message: String| heard.borrow_mut().push(message)).unwrap();
      ctx.globals().set("__post", post).unwrap();
    });
    let page = Self { _runtime: runtime, context, posted };
    page.run(
      r#"var window = globalThis; window.ipc = { postMessage: __post }; var document = {};
      var listeners = {}; var printed = [];
      var console = { error: (...a) => printed.push(a.join(" ")), warn: (...a) => printed.push(a.join(" ")), log: () => {} };
      function addEventListener(name, f) { (listeners[name] = listeners[name] || []).push(f); }
      function removeEventListener(name, f) { listeners[name] = (listeners[name] || []).filter((g) => g !== f); }
      function fire(name, e) { for (const f of listeners[name] || []) f(Object.assign({ type: name }, e)); }"#,
    );
    page.run(PAGE_SCRIPT);
    page
  }

  fn run(&self, script: &str) {
    use rquickjs::CatchResultExt;
    self.context.with(|ctx| {
      if let Err(e) = ctx.eval::<(), _>(script).catch(&ctx) {
        panic!("the page threw {e}");
      }
    });
  }

  fn lines(&self) -> Vec<(String, serde_json::Value)> {
    self.posted.borrow_mut().drain(..).map(|message| diag::page_line(&message).expect(&message)).collect()
  }
}

#[test]
fn the_page_script_posts_console_errors_and_uncaught_errors_and_still_prints_them() {
  let page = Page::new();
  page.run(r#"console.error("boom", { at: 1 }); console.warn("careful"); fire("error", { message: "x is undefined", filename: "app.js", lineno: 3 }); fire("unhandledrejection", { reason: "nope" });"#);
  let lines = page.lines();
  assert_eq!(lines[0], ("console".to_owned(), serde_json::json!({ "level": "error", "text": "boom {\"at\":1}" })));
  assert_eq!(lines[1], ("console".to_owned(), serde_json::json!({ "level": "warn", "text": "careful" })));
  assert_eq!(lines[2], ("error".to_owned(), serde_json::json!({ "text": "x is undefined", "at": "app.js:3" })));
  page.run(r#"const e = new Error("thrown later"); e.stack = "@app.js:1:68"; fire("error", { message: "Error: thrown later", error: e, filename: "app.js", lineno: 1 }); console.error(e);"#);
  let thrown = page.lines();
  assert_eq!(thrown[0].1["text"], "Error: thrown later", "WebKit's stack leaves the message out");
  assert_eq!(thrown[0].1["stack"], "@app.js:1:68");
  assert_eq!(thrown[1].1["text"], "Error: thrown later\n@app.js:1:68");
  page.run(r#"if (printed.length !== 3) throw new Error("console printed " + printed.length);"#);
  assert_eq!(lines[3], ("error".to_owned(), serde_json::json!({ "text": "unhandled rejection: nope" })));
}

#[test]
fn watching_records_the_named_events_in_place_of_the_ones_before() {
  let page = Page::new();
  page.run(&diag::watch_script(&["dragover".into(), "drop".into()]));
  page.run(r#"fire("dragover", { clientX: 5, clientY: 6, target: { tagName: "SECTION", id: "", className: "panel cv-in hot" }, dataTransfer: { types: ["Files"] } }); fire("click", {});"#);
  let lines = page.lines();
  assert_eq!(lines.len(), 1, "an event nobody watches is not posted");
  assert_eq!(lines[0], ("event".to_owned(), serde_json::json!({ "type": "dragover", "target": "section.panel.cv-in.hot", "x": 5, "y": 6, "files": ["Files"] })));
  page.run(&diag::watch_script(&["click".into()]));
  page.run(r#"fire("dragover", { clientX: 1, clientY: 1 }); fire("click", { clientX: 2, clientY: 3, target: window });"#);
  let lines = page.lines();
  assert_eq!(lines.len(), 1);
  assert_eq!(lines[0].1["type"], "click");
  assert_eq!(lines[0].1["target"], "window");
  assert_eq!(diag::watch_script(&["</script>".into()]), r#"window.__sfTrace&&window.__sfTrace.watch(["\u003c/script>"])"#);
}
