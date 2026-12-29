//! What the page is told while the window asks the person for folders: before the chooser shows and after it closes.
//! A page that listens shows the wait itself. A page that listens to nothing is shown the window's own notice.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;

use snapfire_fsr_desktop::{BRIDGE_SCRIPT, FolderRequest, Method, answered_script, bridge_call, waiting_script};

const DOCUMENT: &str = r#"
globalThis.window = globalThis;
window.ipc = { postMessage: (message) => __post(message) };
globalThis.t = { heard: [], shown: [], thrown: [] };
globalThis.reportError = (e) => { t.thrown.push(String(e)); };
globalThis.document = {
  createElement: () => {
    const made = { style: {}, attributes: {}, textContent: "", setAttribute(name, value) { made.attributes[name] = value; }, remove() { t.shown.splice(t.shown.indexOf(made), 1); } };
    return made;
  },
  body: { appendChild: (made) => { t.shown.push(made); } },
};
const __frames = [];
globalThis.requestAnimationFrame = (run) => { __frames.push(run); };
globalThis.__frame = () => { const due = __frames.splice(0); for (const run of due) run(); return due.length; };
const __timers = [];
globalThis.setTimeout = (run) => { __timers.push(run); return __timers.length; };
globalThis.__elapse = () => { const due = __timers.splice(0); for (const run of due) run(); return due.length; };
"#;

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

/// One document with the window's bridge run in it.
struct Page {
  runtime: rquickjs::Runtime,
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
    let page = Self { runtime, context, posted };
    page.run(DOCUMENT);
    page.run(BRIDGE_SCRIPT);
    page
  }

  fn run(&self, script: &str) {
    use rquickjs::CatchResultExt;
    self.context.with(|ctx| {
      if let Err(e) = ctx.eval::<rquickjs::Value, _>(script).catch(&ctx) {
        panic!("the page threw {e} running {script}");
      }
      assert!(ctx.drain_jobs().is_ok(), "a job the page queued threw");
    });
  }

  /// Runs `source` as a module that may import the client's own modules, as the host serves them.
  fn module(&self, source: &str) {
    use rquickjs::CatchResultExt;
    self.runtime.set_loader(Client, Client);
    self.context.with(|ctx| {
      let evaluated = rquickjs::Module::declare(ctx.clone(), "page", source).and_then(|module| module.eval()).and_then(|(_, promise)| promise.finish::<rquickjs::Value>()).catch(&ctx);
      if let Err(e) = evaluated {
        panic!("the page's module threw {e}");
      }
    });
  }

  fn json(&self, expression: &str) -> serde_json::Value {
    use rquickjs::CatchResultExt;
    let text = self.context.with(|ctx| ctx.eval::<String, _>(format!("JSON.stringify({expression})")).catch(&ctx).unwrap_or_else(|e| panic!("{expression}: {e}")));
    serde_json::from_str(&text).unwrap()
  }

  /// The tokens the page told the window it has drawn the wait for.
  fn noticed(&self) -> Vec<u64> {
    let mut tokens = Vec::new();
    for message in self.posted.borrow_mut().drain(..) {
      match bridge_call(&message).map(|call| call.method) {
        Ok(Method::AccessNoticed { token }) => tokens.push(token),
        other => panic!("the page called {other:?}"),
      }
    }
    tokens
  }
}

fn request() -> FolderRequest {
  FolderRequest { folders: vec![PathBuf::from("/Users/ada/sprix/dist"), PathBuf::from("/Users/ada/Art")], paths: vec![PathBuf::from("/Users/ada/sprix/dist/Untitled 1.png")], reason: None }
}

#[test]
fn a_page_that_listens_hears_the_wait_start_and_end_and_draws_it_itself() {
  let page = Page::load();
  page.module("import { onAccessWait } from \"desktop.js\";\nglobalThis.stop = onAccessWait((wait) => { t.heard.push(wait); });\n");
  page.run(&waiting_script(&request(), 7));
  assert_eq!(
    page.json("t.heard"),
    serde_json::json!([{ "waiting": true, "folders": ["/Users/ada/sprix/dist", "/Users/ada/Art"], "paths": ["/Users/ada/sprix/dist/Untitled 1.png"], "reason": null, "chosen": [] }]),
  );
  assert_eq!(page.json("t.shown.length"), 0, "the window draws no notice over a page that shows the wait");
  assert!(page.noticed().is_empty(), "the window is told once the page has had a frame to draw in");
  page.run("__frame(); __frame();");
  assert_eq!(page.noticed(), [7]);
  page.run("__elapse();");
  assert!(page.noticed().is_empty(), "it is told once");

  page.run(&answered_script(&request(), &[PathBuf::from("/Users/ada/Exports")]));
  assert_eq!(page.json("t.heard.length"), 2);
  assert_eq!(
    page.json("t.heard[1]"),
    serde_json::json!({ "waiting": false, "folders": ["/Users/ada/sprix/dist", "/Users/ada/Art"], "paths": ["/Users/ada/sprix/dist/Untitled 1.png"], "reason": null, "chosen": ["/Users/ada/Exports"] }),
  );

  page.run("stop();");
  page.run(&waiting_script(&request(), 8));
  assert_eq!(page.json("t.heard.length"), 2, "a listener that stopped hears nothing");
  assert_eq!(page.json("t.thrown"), serde_json::json!([]));
}

#[test]
fn a_page_that_listens_to_nothing_is_shown_the_window_s_notice_until_the_person_answers() {
  let page = Page::load();
  page.run(&waiting_script(&request(), 3));
  assert_eq!(page.json("t.shown.map((made) => [made.textContent, made.attributes.role, made.style.position])"), serde_json::json!([["Waiting for access to \"/Users/ada/sprix/dist\" and 1 more", "status", "fixed"]]));
  page.run("__elapse();");
  assert_eq!(page.noticed(), [3], "a page whose frames never come still tells the window");
  page.run("__frame(); __frame();");
  assert!(page.noticed().is_empty());

  page.run(&answered_script(&request(), &[]));
  assert_eq!(page.json("t.shown.length"), 0, "the notice goes when the chooser closes, whatever was chosen");

  let one = FolderRequest { folders: vec![PathBuf::from("/Users/ada/Art")], reason: Some("To export <the> hero".to_owned()), ..FolderRequest::default() };
  let script = waiting_script(&one, 4);
  assert!(!script.contains('<'), "nothing in the script can close the page's script element: {script}");
  page.run(&script);
  assert_eq!(page.json("t.shown.map((made) => made.textContent)"), serde_json::json!(["Waiting for access to \"/Users/ada/Art\""]));
}

#[test]
fn a_listener_that_throws_does_not_stop_the_chooser() {
  let page = Page::load();
  page.run("window.__sfDesktop.onAccessWait(() => { throw new Error(\"no\"); });");
  page.run(&waiting_script(&request(), 5));
  page.run("__frame(); __frame();");
  assert_eq!(page.noticed(), [5]);
  assert_eq!(page.json("t.thrown"), serde_json::json!(["Error: no"]));
}

#[test]
fn the_client_asks_the_window_for_the_path_to_use_and_for_what_it_reaches() {
  let page = Page::load();
  page.module("import { pathAccess, pathWithAccess } from \"desktop.js\";\npathWithAccess(\"/Users/ada/sprix/dist/hero.png\", { reason: \"To export the hero\" }).then((path) => { t.heard.push(path); });\npathAccess(\"/Users/ada/Art/hero.png\").then((access) => { t.heard.push(access); });\n");
  let calls: Vec<serde_json::Value> = page.posted.borrow_mut().drain(..).map(|message| serde_json::from_str(&message).unwrap()).collect();
  assert_eq!(
    calls,
    [
      serde_json::json!({ "id": 1, "method": "pathWithAccess", "args": { "path": "/Users/ada/sprix/dist/hero.png", "reason": "To export the hero" } }),
      serde_json::json!({ "id": 2, "method": "pathAccess", "args": { "path": "/Users/ada/Art/hero.png" } }),
    ],
  );
  page.run("window.__sfDesktop.settle(1, true, \"/Users/ada/Exports/hero.png\"); window.__sfDesktop.settle(2, true, { usable: false, folder: \"/Users/ada/Art\" });");
  assert_eq!(page.json("t.heard"), serde_json::json!(["/Users/ada/Exports/hero.png", { "usable": false, "folder": "/Users/ada/Art" }]));
}
