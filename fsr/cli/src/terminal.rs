//! `fsr dev --terminal`: the application's root page in the terminal, drawn
//! with Ink's elements and stepped by its `useInput` handler. The page renders
//! `ink-*` markup through the interpreter, which the terminal crate reads back
//! and draws; a key runs the handler over the held state and only the cells
//! that changed are written. A change under the app lowers the page again and
//! keeps the state.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use notify::{RecursiveMode, Watcher};
use snapfire_fsr_core::{Params, Value, ValueMap};
use snapfire_fsr_ir::ast::Body;
use snapfire_fsr_ir::render::{prepare, Components, HandlerRef};
use snapfire_fsr_runtime::RequestCtx;
use snapfire_fsr_service::registry::Services;
use snapfire_fsr_ir::Interpreter;
use snapfire_fsr_lower::component::ComponentSet;
use snapfire_fsr_ir::host::{Act, Event as HandlerEvent};
pub use snapfire_fsr_ir::host::Report;
use snapfire_fsr_terminal::{from_markup, render, render_measured, Boxed, Color, Frame, Node, Text};

use crate::BuildError;

/// The page a terminal application draws.
pub const MODULE: &str = "routes/page.tsx#default";

/// How many lines the page wrote with `useStdout` or `useStderr` stay above it.
const WRITTEN: usize = 200;

/// How many times a step runs the mount handlers of components a mount handler rendered.
const MOUNT_PASSES: usize = 8;

/// How many rounds of continuations a step runs for promises that settled while it ran. A loop that awaits runs its head once per item through `$run`, so a pass over a hundred files is a few hundred rounds.
const CONTINUATION_PASSES: usize = 1024;

/// How many times a step runs the effects whose dependencies the render before changed.
const EFFECT_PASSES: usize = 8;

/// How many times a step renders again for a focus that moved while it rendered.
const FOCUS_PASSES: usize = 3;

/// How many times a step renders again for boxes whose measured layout changed, so `useBoxMetrics` reads where they landed.
const METRIC_PASSES: usize = 3;

/// How long the loop waits for a key when no timer is due sooner.
const IDLE: Duration = Duration::from_millis(100);

/// How long the loop waits for a key while a process it started may still write.
const RUNNING: Duration = Duration::from_millis(16);

/// What a process the terminal started reports: the spawn, the kind [`Session::deliver`] takes and its event.
type Reported = (Spawn, Report, Value);

/// The flags Ink's `useInput` hands a handler beside the input text.
pub const KEYS: [&str; 14] = ["upArrow", "downArrow", "leftArrow", "rightArrow", "pageUp", "pageDown", "return", "escape", "ctrl", "shift", "tab", "backspace", "delete", "meta"];

/// The TypeScript of `Key`, the flags of [`KEYS`].
pub fn key_declaration() -> String {
  let mut out = String::from("/** The key a press names, beside the text it typed. */\nexport interface Key {\n");
  for field in KEYS {
    out.push_str(&format!("  {field}: boolean;\n"));
  }
  out.push_str("}\n");
  out
}

/// What a keypress asks for.
pub enum Press {
  /// Ink's `(input, key)` as one value, `{ input, key }`.
  Input(Value),
  Exit,
}

/// A key as Ink's `useInput` reads it. `None` is a key it does not report.
/// Ctrl-C exits, as Ink's `exitOnCtrlC` does by default.
pub fn key_event(event: KeyEvent) -> Option<Press> {
  let ctrl = event.modifiers.contains(KeyModifiers::CONTROL);
  let mut on: Vec<&str> = Vec::new();
  if ctrl {
    on.push("ctrl");
  }
  if event.modifiers.contains(KeyModifiers::SHIFT) {
    on.push("shift");
  }
  if event.modifiers.contains(KeyModifiers::ALT) {
    on.push("meta");
  }
  if event.code == KeyCode::BackTab && !on.contains(&"shift") {
    on.push("shift");
  }
  let input = match event.code {
    KeyCode::Char('c') if ctrl => return Some(Press::Exit),
    KeyCode::Char(ch) => ch.to_string(),
    other => {
      on.push(match other {
        KeyCode::Up => "upArrow",
        KeyCode::Down => "downArrow",
        KeyCode::Left => "leftArrow",
        KeyCode::Right => "rightArrow",
        KeyCode::PageUp => "pageUp",
        KeyCode::PageDown => "pageDown",
        KeyCode::Enter => "return",
        KeyCode::Esc => "escape",
        KeyCode::Tab | KeyCode::BackTab => "tab",
        KeyCode::Backspace => "backspace",
        KeyCode::Delete => "delete",
        _ => return None,
      });
      String::new()
    }
  };
  let key: ValueMap = KEYS.iter().map(|name| ((*name).to_owned(), Value::Bool(on.contains(name)))).collect();
  let mut press = ValueMap::default();
  press.insert("input".to_owned(), Value::Str(input.into()));
  press.insert("key".to_owned(), Value::Map(key));
  Some(Press::Input(Value::Map(press)))
}

/// A timer a component's mount effects start: the component, by its path
/// in the page, the handler it steps, how often and whether it fires again
/// after the first time. One that `settles` a promise, its deferred and
/// whether it resolves, runs no handler. One a callback started carries
/// the names the callback reads, which its handler is run with, and the
/// id `clearInterval` stops it by.
#[derive(Debug, Clone, PartialEq)]
pub struct Timer {
  pub id: Option<String>,
  pub path: String,
  pub handler: usize,
  pub every: Duration,
  pub repeats: bool,
  pub settles: Option<(String, bool)>,
  pub carry: Value,
  /// The functions of the step that set it, which a function value in `carry` names.
  pub closures: snapfire_fsr_ir::Closures,
  /// Which of the session's pages set it, counted from the first: a timer of a page the session left no longer fires.
  pub page: u64,
}

/// A promise the page made: what it settled to, whether it resolved, and
/// the continuations waiting on it until then.
#[derive(Default)]
struct Deferred {
  settled: Option<(bool, Value)>,
  waiting: Vec<Waiting>,
}

/// A continuation: the handler `event` names on the component at `path`,
/// run with `{ value, ok, carry }` once its promise settles.
struct Waiting {
  path: String,
  event: String,
  carry: Value,
  /// The functions of the step that left it, which a function value in `carry` names.
  closures: snapfire_fsr_ir::Closures,
}

/// A process a mount effect spawned with `node:child_process`, which the
/// terminal starts and whose output and exit it hands back through
/// [`Session::deliver`]: the component that spawned it, the id its handlers
/// are named by, the command, its arguments and the options as written.
#[derive(Debug, Clone, PartialEq)]
pub struct Spawn {
  pub path: String,
  pub id: String,
  pub command: String,
  pub args: Vec<String>,
  pub options: Value,
  /// Whether the page writes its standard input, which is then a pipe; otherwise it reads nothing.
  pub stdin: bool,
}

/// What the page writes to the standard input of the process `id` names in the component at `path`: `Some(text)` to write, `None` to close it.
#[derive(Debug, Clone, PartialEq)]
pub struct StdinWrite {
  pub path: String,
  pub id: String,
  pub text: Option<String>,
}

/// A service call a handler made, which the terminal performs off the step and answers through [`Session::answer`]. A `fetch` is one, to the built-in fetch service.
#[derive(Debug, Clone, PartialEq)]
pub struct ServiceCall {
  pub service: String,
  pub method: String,
  pub args: ValueMap,
  /// The deferred the answer settles.
  settles: String,
}

impl ServiceCall {
  /// The answer `services` give, waited on here, so it runs off the thread that steps the page.
  pub fn perform(&self, services: &Arc<Services>) -> Result<Value, snapfire_fsr_runtime::ServiceError> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| snapfire_fsr_runtime::ServiceError::new(snapfire_fsr_runtime::FailureKind::Unavailable, &self.service, &self.method, e.to_string()))?;
    runtime.block_on(services.bind_anonymous().call(&self.service, &self.method, self.args.clone()))
  }
}

/// The service layer a terminal program calls through: the built-in fetch service, reaching any origin as the person running the program can.
fn terminal_services() -> Arc<Services> {
  use snapfire_fsr_service::fetch::{fetch_contract, FetchOrigins, FetchTransport, FETCH_SERVICE};
  Services::builder().contract(fetch_contract()).transport(FETCH_SERVICE, Arc::new(FetchTransport::new(FetchOrigins::Any))).build()
}

/// The root page of a terminal application: lowered, with the state its
/// handler has stepped it to.
pub struct Session {
  /// The functions of the step whose acts are being taken, which each continuation and timer those acts leave keeps.
  issuing: snapfire_fsr_ir::Closures,
  /// The functions the next step starts with, those of the step that left the continuation or timer it runs.
  seed: snapfire_fsr_ir::Closures,
  app: PathBuf,
  module: String,
  library: Components,
  consts: Arc<snapfire_fsr_ir::ast::Consts>,
  extensions: Arc<snapfire_fsr_ir::Extensions>,
  argv: Vec<String>,
  state: ValueMap,
  size: (u16, u16),
  written: Vec<String>,
  components: Vec<(String, String)>,
  focus: Focus,
  focusables_seen: Vec<Value>,
  focus_acts: Vec<(Act, Value)>,
  mounted: std::collections::HashSet<String>,
  started: Vec<Timer>,
  metrics: ValueMap,
  /// The lines each `Transform` on the page drew last, by its id, which the page reads from the store.
  transforms: ValueMap,
  cursor: Option<(u16, u16)>,
  spawns: Vec<Spawn>,
  services: Arc<Services>,
  /// The service calls handlers made since [`Session::take_calls`] last took them.
  calls: Vec<ServiceCall>,
  /// What the page wrote to its processes' standard input since [`Session::take_stdin`] last took it.
  stdin: Vec<StdinWrite>,
  effects_seen: Vec<(String, String, Value)>,
  effects_ran: HashMap<(String, String), Value>,
  cells: ValueMap,
  deferreds: HashMap<String, Deferred>,
  ready: Vec<(Waiting, bool, Value)>,
  suspensions: Vec<(String, String)>,
  listeners: Vec<(String, Report, Listener)>,
  /// The store keys the page wrote, handed back with the terminal's own on every step.
  store: ValueMap,
  /// The promises resolved with another that is still pending: the pending one and the one that settles as it does.
  adopted: Vec<(String, String)>,
  /// The timers `clearInterval` or `clearTimeout` stopped, by id.
  cleared: std::collections::HashSet<String>,
  /// The cleanup each effect returned the last time it ran, by the component's path and the effect's event, run before it runs again.
  cleanups: HashMap<(String, String), Waiting>,
  exiting: bool,
  /// How many pages the session has left.
  page: u64,
  /// The path a handler asked to move to, taken once its step is done.
  navigating: Option<String>,
  /// The code `process.exit(code)` gave; `None` for Ink's `exit()` or no exit yet.
  exit_code: Option<i32>,
  /// What `routes/page.loader.ts` returned when the session opened, the root page's props; empty without a loader.
  props: ValueMap,
}

/// What a page asked to happen when a process it spawned reports: a continuation to run or a promise to settle.
enum Listener {
  Run(Waiting),
  Settle(String, bool),
}

/// Ink's focus: the focusables the page rendered last, in order, the one
/// focused and whether Tab moves it.
#[derive(Default)]
struct Focus {
  focusables: Vec<Focusable>,
  focused: Option<String>,
  disabled: bool,
}

struct Focusable {
  id: String,
  auto: bool,
  active: bool,
}

impl Focus {
  /// The active focusable after the focused one, or the first, as Ink's `focusNext` takes it; `back` goes the other way.
  fn step(&mut self, back: bool) {
    let active: Vec<&str> = self.focusables.iter().filter(|f| f.active).map(|f| f.id.as_str()).collect();
    let at = self.focused.as_deref().and_then(|id| active.iter().position(|a| *a == id));
    let next = match (at, back) {
      (None, false) => active.first(),
      (None, true) => active.last(),
      (Some(at), false) => active.get(at + 1).or(active.first()),
      (Some(at), true) => at.checked_sub(1).and_then(|before| active.get(before)).or(active.last()),
    };
    self.focused = next.map(|id| (*id).to_owned());
  }

  /// Takes the focusables a render bound: an autofocused one the last render did not have takes the focus when none holds it, as Ink's does on mount, and a focus whose focusable left or went inactive is dropped.
  fn rendered(&mut self, found: &[Value]) {
    let before: std::collections::HashSet<String> = self.focusables.drain(..).map(|f| f.id).collect();
    self.focusables = found
      .iter()
      .filter_map(|value| {
        let Value::Map(map) = value else { return None };
        let id = match map.get("id")? {
          Value::Str(id) => id.to_string(),
          _ => return None,
        };
        Some(Focusable { id, auto: map.get("autoFocus") == Some(&Value::Bool(true)), active: map.get("isActive") != Some(&Value::Bool(false)) })
      })
      .collect();
    if self.focused.as_ref().is_some_and(|id| !self.focusables.iter().any(|f| f.active && f.id == *id)) {
      self.focused = None;
    }
    if self.focused.is_none() {
      self.focused = self.focusables.iter().find(|f| f.active && f.auto && !before.contains(&f.id)).map(|f| f.id.clone());
    }
  }

  /// Runs one of the acts `useFocus` and `useFocusManager` lower their functions to; false for any other act.
  fn act(&mut self, act: Act, input: &Value) -> bool {
    match act {
      Act::Focus => {
        if let Value::Str(id) = input {
          if self.focusables.iter().any(|f| f.id == **id) {
            self.focused = Some(id.to_string());
          }
        }
      }
      Act::FocusNext => self.step(false),
      Act::FocusPrevious => self.step(true),
      Act::FocusEnable => self.disabled = false,
      Act::FocusDisable => self.disabled = true,
      Act::Stdout | Act::Stderr | Act::Timer | Act::ClearTimer | Act::Cleanup | Act::Spawn | Act::Stdin | Act::Settle | Act::Then | Act::Suspend | Act::Call | Act::Listen | Act::Unlisten | Act::Run | Act::Exit | Act::Navigate => return false,
    }
    true
  }

  fn value(&self) -> Value {
    self.focused.as_ref().map_or(Value::Null, |id| Value::Str(id.as_str().into()))
  }
}

impl Session {
  /// The page under `app` lowered; it fails to draw rather than to open when it is not Ink's.
  pub fn open(app: &Path) -> Result<Session, String> {
    Session::open_with(app, Params::new())
  }

  /// The page at `path` under `app`, run with `args`. Its loader's `params` are [`params`] of `args` with the route's own over them and its `query` is the path's. A loader that returns `Response.redirect(to)` moves the session to the page at `to`, which starts from the module state that loader left.
  pub fn open_at(app: &Path, path: &str, args: &[String]) -> Result<Session, String> {
    Session::open_route(app, path, params(args), args, ValueMap::default())
  }

  fn open_route(app: &Path, path: &str, given: Params, args: &[String], mut cells: ValueMap) -> Result<Session, String> {
    let mut at = path.to_owned();
    for _ in 0..=REDIRECTS {
      let placed = placed(app, &at)?;
      let mut params = given.clone();
      params.extend(placed.params);
      match Session::open_module_with(app, &placed.module, placed.loader.as_deref(), params, placed.query, args, cells)? {
        Opened::Page(session) => return Ok(*session),
        Opened::Redirected(to, left) => {
          at = to;
          cells = left;
        }
      }
    }
    Err(format!("`{path}` redirected more than {REDIRECTS} times, the last to `{at}`"))
  }

  /// The session with `extensions` answering its handlers' calls in place of the standard library.
  pub fn with_extensions(mut self, extensions: Arc<snapfire_fsr_ir::Extensions>) -> Session {
    self.extensions = extensions;
    self
  }

  /// The page under `app` with `params` for its loader: the command line as `fsr dev --terminal -- …` reads it.
  pub fn open_with(app: &Path, params: Params) -> Result<Session, String> {
    Session::open_route(app, "/", params, &[], ValueMap::default())
  }

  /// The page under `app` run with `args`: its loader's `params` are [`params`] of them and `system.argv()` ends with them.
  pub fn open_args(app: &Path, args: &[String]) -> Result<Session, String> {
    Session::open_at(app, "/", args)
  }

  /// The component `module` names under `app`, `src/app.tsx#default` for one, as the root. It has no loader.
  pub fn open_module(app: &Path, module: &str) -> Result<Session, String> {
    match Session::open_module_with(app, module, None, Params::new(), Params::new(), &[], ValueMap::default())? {
      Opened::Page(session) => Ok(*session),
      Opened::Redirected(to, _) => Err(format!("`{module}` has no loader to redirect to `{to}`")),
    }
  }

  /// What `system.argv()` answers: the executable, the application's directory and `args`.
  pub fn argv(&self) -> &[String] {
    &self.argv
  }

  fn open_module_with(app: &Path, module: &str, loader: Option<&str>, params: Params, query: Params, args: &[String], seed: ValueMap) -> Result<Opened, String> {
    let (library, consts, loader_body) = lower(app, module, loader)?;
    let services = terminal_services();
    let executable = std::env::current_exe().map_err(|e| e.to_string())?;
    let program = std::fs::canonicalize(app).unwrap_or_else(|_| app.to_path_buf());
    let argv: Vec<String> = [executable, program].iter().map(|path| path.to_string_lossy().into_owned()).chain(args.iter().cloned()).collect();
    let extensions = Arc::new(terminal_extensions(&argv));
    let (props, cells) = match (&loader_body, loader) {
      (Some(body), Some(file)) => match load(file, body, consts.clone(), params, query, &services, extensions.clone(), seed)? {
        Loaded::Props(props, cells) => (props, cells),
        Loaded::Redirected(to, cells) => return Ok(Opened::Redirected(to, cells)),
      },
      _ => (ValueMap::default(), seed),
    };
    Ok(Opened::Page(Box::new(Session { issuing: Default::default(), seed: Default::default(), app: app.to_path_buf(), module: module.to_owned(), library, consts, extensions, argv, state: ValueMap::default(), size: (80, 24), written: Vec::new(), components: vec![(String::new(), module.to_owned())], focus: Focus::default(), focusables_seen: Vec::new(), focus_acts: Vec::new(), mounted: Default::default(), started: Vec::new(), metrics: ValueMap::default(), transforms: ValueMap::default(), cursor: None, spawns: Vec::new(), services, calls: Vec::new(), stdin: Vec::new(), effects_seen: Vec::new(), effects_ran: HashMap::new(), cells, deferreds: HashMap::new(), ready: Vec::new(), suspensions: Vec::new(), listeners: Vec::new(), store: ValueMap::default(), adopted: Vec::new(), cleared: Default::default(), cleanups: HashMap::new(), exiting: false, page: 0, navigating: None, exit_code: None, props })))
  }

  /// The page as it stands.
  pub fn view(&mut self) -> Result<Node, String> {
    self.run(None, &Value::Null)
  }

  /// The page after every `useInput` handler it renders runs on `press`, as Ink gives a key to each; as it stands when it has none. A handler whose component an earlier handler removed does not run.
  pub fn press(&mut self, press: &Value) -> Result<Node, String> {
    let key = |name: &str| matches!(press, Value::Map(press) if matches!(press.get("key"), Some(Value::Map(key)) if key.get(name) == Some(&Value::Bool(true))));
    if !self.focus.disabled {
      match (key("tab"), key("shift"), key("escape")) {
        (true, shift, _) => self.focus.step(shift),
        (false, _, true) => self.focus.focused = None,
        _ => {}
      }
    }
    let heard: Vec<HandlerRef> = self.handlers().filter(|(_, _, event)| HandlerEvent::parse(event) == Some(HandlerEvent::Input)).map(|(path, index, _)| HandlerRef::at(path, index)).collect();
    if heard.is_empty() {
      return self.run(None, &Value::Null);
    }
    let rendered = self.components.clone();
    let mut drawn = Err(String::new());
    for handler in heard {
      if !rendered.iter().filter(|(path, _)| *path == handler.path).all(|component| self.components.contains(component)) {
        continue;
      }
      drawn = self.run(Some(handler), press);
      drawn.as_ref().map_err(Clone::clone)?;
    }
    drawn
  }

  /// Each handler of each component the page rendered last: its path, its index and its event.
  fn handlers(&self) -> impl Iterator<Item = (String, usize, String)> + '_ {
    self.components.iter().filter_map(|(path, module)| Some((path, self.library.get(module)?))).flat_map(|(path, component)| component.handlers.iter().enumerate().map(move |(index, h)| (path.clone(), index, h.event.clone())))
  }

  /// Lowers the page again from disk, keeping the state and what the loader returned when the session opened.
  pub fn reload(&mut self) -> Result<(), String> {
    (self.library, self.consts, _) = lower(&self.app, &self.module, None)?;
    self.mounted.clear();
    self.started.clear();
    Ok(())
  }

  /// The timers the mount effects of the components the page rendered last start, in the order they start them.
  pub fn timers(&self) -> Vec<Timer> {
    self
      .handlers()
      .filter_map(|(path, handler, event)| match HandlerEvent::parse(&event)? {
        HandlerEvent::Interval(ms) => Some(Timer { id: None, path, handler, every: Duration::from_millis(ms), repeats: true, settles: None, carry: Value::Null, closures: snapfire_fsr_ir::Closures::default(), page: self.page }),
        HandlerEvent::Timeout(ms) => Some(Timer { id: None, path, handler, every: Duration::from_millis(ms), repeats: false, settles: None, carry: Value::Null, closures: snapfire_fsr_ir::Closures::default(), page: self.page }),
        _ => None,
      })
      .collect()
  }

  /// The terminal's size, which the page reads through `useWindowSize` and `useStdout`. A change runs what `stdout.on("resize", f)` added on the next step.
  pub fn resize(&mut self, columns: u16, rows: u16) {
    if self.size == (columns, rows) {
      return;
    }
    self.size = (columns, rows);
    for (id, report, listener) in &self.listeners {
      if let (true, Report::Resize, Listener::Run(waiting)) = (id == snapfire_fsr_ir::host::TERMINAL_OUTPUT, report, listener) {
        self.ready.push((Waiting { path: waiting.path.clone(), event: waiting.event.clone(), carry: waiting.carry.clone(), closures: waiting.closures.clone() }, true, Value::Null));
      }
    }
  }

  /// The processes started since the last call, in the order the page spawned them.
  pub fn take_spawns(&mut self) -> Vec<Spawn> {
    std::mem::take(&mut self.spawns)
  }

  /// The service calls handlers made since the last call, in order.
  pub fn take_calls(&mut self) -> Vec<ServiceCall> {
    std::mem::take(&mut self.calls)
  }

  /// The service layer [`ServiceCall::perform`] calls through.
  pub fn services(&self) -> &Arc<Services> {
    &self.services
  }

  /// The page after `call` answers: its promise resolves with the answer. A failure rejects it with the error a `catch` binds for it.
  pub fn answer(&mut self, call: ServiceCall, answer: Result<Value, snapfire_fsr_runtime::ServiceError>) -> Result<Node, String> {
    match answer {
      Ok(value) => self.settle(&call.settles, true, value),
      Err(error) => {
        let fail = snapfire_fsr_ir::Fail::new(error.kind, error.message).with_call(format!("{}.{}", call.service, call.method));
        self.settle(&call.settles, false, snapfire_fsr_ir::caught(&fail).unwrap_or(Value::Null));
      }
    }
    self.run(None, &Value::Null)
  }

  /// What the page wrote to its processes' standard input since the last call, in order.
  pub fn take_stdin(&mut self) -> Vec<StdinWrite> {
    std::mem::take(&mut self.stdin)
  }

  /// The page after `spawn` reports `report` with `event`, as [`Report`] describes it. As it stands when the page does not listen for it or the component that spawned it is gone.
  pub fn deliver(&mut self, spawn: &Spawn, report: Report, event: &Value) -> Result<Node, String> {
    let heard: Vec<usize> = self.listeners.iter().enumerate().filter(|(_, (id, heard, _))| *id == spawn.id && *heard == report).map(|(at, _)| at).collect();
    for at in heard {
      match &self.listeners[at].2 {
        Listener::Run(waiting) => {
          let waiting = Waiting { path: waiting.path.clone(), event: waiting.event.clone(), carry: waiting.carry.clone(), closures: waiting.closures.clone() };
          self.ready.push((waiting, true, event.clone()));
        }
        Listener::Settle(deferred, ok) => {
          let (deferred, ok) = (deferred.clone(), *ok);
          self.settle(&deferred, ok, event.clone());
        }
      }
    }
    let event_name = HandlerEvent::Process { id: spawn.id.clone(), report }.name();
    let listener = self.handlers().find(|(path, _, event)| *path == spawn.path && *event == event_name).map(|(path, index, _)| HandlerRef::at(path, index));
    match listener {
      Some(handler) => self.run(Some(handler), event),
      None => self.run(None, &Value::Null),
    }
  }

  /// Where the page last put the cursor with Ink's `setCursorPosition`, in cells from the corner of what it draws: `None` keeps it hidden.
  pub fn cursor(&self) -> Option<(u16, u16)> {
    let (x, y) = self.cursor?;
    Some((x, y.saturating_add(self.written.len().min(usize::from(u16::MAX)) as u16)))
  }

  /// Whether the page has called Ink's `useApp().exit()` or `process.exit()`.
  pub fn exited(&self) -> bool {
    self.exiting
  }

  /// The code `process.exit(code)` gave; `None` for Ink's `exit()` or no exit yet.
  pub fn exit_code(&self) -> Option<i32> {
    self.exit_code
  }

  /// The page after `timer` fires; as it stands when the component that started it is gone.
  pub fn fire(&mut self, timer: &Timer) -> Result<Node, String> {
    if let Some((deferred, ok)) = &timer.settles {
      self.settle(deferred, *ok, Value::Null);
      return self.run(None, &Value::Null);
    }
    if !self.holds(timer) {
      return self.run(None, &Value::Null);
    }
    let event = match &timer.carry {
      Value::Null => Value::Null,
      carry => {
        let mut event = ValueMap::default();
        event.insert("value".to_owned(), Value::Null);
        event.insert("ok".to_owned(), Value::Bool(true));
        event.insert("carry".to_owned(), self.live(carry.clone()));
        Value::Map(event)
      }
    };
    self.seed = timer.closures.clone();
    self.run(Some(HandlerRef::at(timer.path.clone(), timer.handler)), &event)
  }

  /// Whether the component that started `timer` rendered last time and nothing cleared it, so the timer still runs.
  pub fn holds(&self, timer: &Timer) -> bool {
    timer.page == self.page && self.components.iter().any(|(path, _)| *path == timer.path) && timer.id.as_ref().is_none_or(|id| !self.cleared.contains(id))
  }

  /// The timers started since the last call: those of each component as it first renders, and those a handler started.
  pub fn take_started(&mut self) -> Vec<Timer> {
    std::mem::take(&mut self.started)
  }

  /// Steps `handler` on `event` and renders, then renders again while that moved the focus, so `isFocused` reads where it landed.
  fn run(&mut self, handler: Option<HandlerRef>, event: &Value) -> Result<Node, String> {
    let mut drawn = self.run_page(handler, event)?;
    for _ in 0..=REDIRECTS {
      let Some(to) = self.navigating.take() else { return Ok(drawn) };
      self.go(&to)?;
      drawn = self.run_page(None, &Value::Null)?;
    }
    Err(format!("the page navigated more than {REDIRECTS} times in one step"))
  }

  /// Leaves this page for the one at `to`. Its loader starts from the module state and the store this page left. The terminal's size, what the page wrote above itself and the command line stay.
  fn go(&mut self, to: &str) -> Result<(), String> {
    let args: Vec<String> = self.argv.iter().skip(2).cloned().collect();
    let mut next = Session::open_route(&self.app, to, params(&args), &args, std::mem::take(&mut self.cells))?;
    next.extensions = self.extensions.clone();
    next.size = self.size;
    next.written = std::mem::take(&mut self.written);
    next.store = std::mem::take(&mut self.store);
    next.page = self.page + 1;
    *self = next;
    Ok(())
  }

  /// [`Self::run`] on the page the session is at. It stops early once a handler has asked to navigate.
  fn run_page(&mut self, handler: Option<HandlerRef>, event: &Value) -> Result<Node, String> {
    let mut html = self.render(handler, event)?;
    for _ in 0..MOUNT_PASSES {
      let fresh: Vec<(String, String)> = self.components.iter().filter(|(path, _)| !self.mounted.contains(path)).cloned().collect();
      if fresh.is_empty() {
        break;
      }
      for (path, module) in fresh {
        self.mounted.insert(path.clone());
        let Some(component) = self.library.get(&module).cloned() else { continue };
        for (index, handler) in component.handlers.iter().enumerate() {
          match HandlerEvent::parse(&handler.event) {
            Some(HandlerEvent::Mount) => html = self.render(Some(HandlerRef::at(path.clone(), index)), &Value::Null)?,
            Some(HandlerEvent::Interval(ms)) => self.started.push(Timer { id: None, path: path.clone(), handler: index, every: Duration::from_millis(ms), repeats: true, settles: None, carry: Value::Null, closures: snapfire_fsr_ir::Closures::default(), page: self.page }),
            Some(HandlerEvent::Timeout(ms)) => self.started.push(Timer { id: None, path: path.clone(), handler: index, every: Duration::from_millis(ms), repeats: false, settles: None, carry: Value::Null, closures: snapfire_fsr_ir::Closures::default(), page: self.page }),
            Some(HandlerEvent::Input | HandlerEvent::Call(_) | HandlerEvent::Process { .. } | HandlerEvent::Effect(_) | HandlerEvent::Resume(_)) | None => {}
          }
        }
      }
    }
    for _ in 0..CONTINUATION_PASSES {
      let ready = std::mem::take(&mut self.ready);
      if ready.is_empty() || self.navigating.is_some() {
        break;
      }
      for (waiting, ok, value) in ready {
        if let Some(resumed) = self.resume_with(waiting, ok, value) {
          html = resumed?;
        }
      }
    }
    if self.navigating.is_some() {
      return from_markup(&html);
    }
    for _ in 0..EFFECT_PASSES {
      self.effects_ran.retain(|(path, _), _| self.components.iter().any(|(at, _)| at == path));
      self.cleanups.retain(|(path, _), _| self.components.iter().any(|(at, _)| at == path));
      let seen = std::mem::take(&mut self.effects_seen);
      let mut due = Vec::new();
      for (path, event, deps) in seen {
        if self.effects_ran.get(&(path.clone(), event.clone())) != Some(&deps) {
          let index = self.handlers().find(|(at, _, named)| *at == path && *named == event).map(|(_, index, _)| index);
          self.effects_ran.insert((path.clone(), event.clone()), deps);
          due.extend(index.map(|index| (path.clone(), event, HandlerRef::at(path, index))));
        }
      }
      if due.is_empty() {
        break;
      }
      for (path, effect, handler) in due {
        if let Some(cleanup) = self.cleanups.remove(&(path, effect)) {
          self.resume(cleanup)?;
        }
        html = self.render(Some(handler), &Value::Null)?;
      }
    }
    for _ in 0..FOCUS_PASSES {
      let before = self.focus.focused.clone();
      let found = std::mem::take(&mut self.focusables_seen);
      self.focus.rendered(&found);
      let acts = std::mem::take(&mut self.focus_acts);
      for (action, input) in &acts {
        self.focus.act(*action, input);
      }
      if self.focus.focused == before && acts.is_empty() {
        break;
      }
      html = self.render(None, &Value::Null)?;
    }
    let mut page = from_markup(&html)?;
    for _ in 0..METRIC_PASSES {
      if !html.contains("ink-ref=") && !html.contains("<ink-transform") {
        break;
      }
      let measured = measured(&page, self.size.0);
      let transforms: ValueMap = snapfire_fsr_terminal::transformed(&page).into_iter().map(|(id, lines)| (id, Value::Seq(lines.into_iter().map(Value::str).collect()))).collect();
      if measured == self.metrics && transforms == self.transforms {
        break;
      }
      self.metrics = measured;
      self.transforms = transforms;
      html = self.render(None, &Value::Null)?;
      page = from_markup(&html)?;
    }
    if self.written.is_empty() {
      return Ok(page);
    }
    Ok(Node::Box(Boxed::new().column().child(Text::plain(&self.written.join("\n"))).child(page)))
  }

  /// `waiting`'s continuation run with `{ value: null, ok: true, carry }`; the markup unchanged when its component no longer holds it.
  fn resume(&mut self, waiting: Waiting) -> Result<String, String> {
    match self.resume_with(waiting, true, Value::Null) {
      Some(resumed) => resumed,
      None => self.render(None, &Value::Null),
    }
  }

  /// `waiting`'s continuation run with `{ value, ok, carry }`, `None` when its component no longer holds it.
  fn resume_with(&mut self, waiting: Waiting, ok: bool, value: Value) -> Option<Result<String, String>> {
    let index = self.handlers().find(|(at, _, named)| *at == waiting.path && *named == waiting.event).map(|(_, index, _)| index)?;
    self.seed = waiting.closures.clone();
    let mut event = ValueMap::default();
    event.insert("value".to_owned(), value);
    event.insert("ok".to_owned(), Value::Bool(ok));
    event.insert("carry".to_owned(), self.live(waiting.carry));
    Some(self.render(Some(HandlerRef::at(waiting.path, index)), &Value::Map(event)))
  }

  /// `carry` with the terminal's output in it, `useStdout().stdout`, at the size the terminal has now, as Node's `process.stdout` reads it.
  fn live(&self, carry: Value) -> Value {
    let mut seen = Vec::new();
    self.resized(&carry, &mut seen).unwrap_or(carry)
  }

  /// `value` with the terminal's size in each terminal output it holds; `None` when it holds none. Only the objects on the way down to one are rebuilt, so every other object the carry holds is the one the function was holding, which a write after the `await` reaches. `seen` holds the objects already walked, since an object may hold itself.
  fn resized(&self, value: &Value, seen: &mut Vec<usize>) -> Option<Value> {
    let Value::Map(map) = value else { return None };
    if let Some(at) = value.address() {
      if seen.contains(&at) {
        return None;
      }
      seen.push(at);
    }
    if matches!(map.get(snapfire_fsr_ir::host::PROCESS), Some(Value::Str(id)) if &**id == snapfire_fsr_ir::host::TERMINAL_OUTPUT) {
      let mut output = map.clone();
      output.insert("columns".to_owned(), Value::Int(self.size.0.into()));
      output.insert("rows".to_owned(), Value::Int(self.size.1.into()));
      return Some(Value::Map(output));
    }
    let mut rebuilt: Option<snapfire_fsr_core::ValueMap> = None;
    for (key, held) in map.iter() {
      if let Some(resized) = self.resized(held, seen) {
        rebuilt.get_or_insert_with(|| map.clone()).insert(key.to_string(), resized);
      }
    }
    rebuilt.map(Value::Map)
  }

  /// An act a handler or a block of `path`'s component issued, `components` the step's.
  fn take_act(&mut self, path: &str, components: &[(String, String)], action: &str, value: Value) {
    match (Act::parse(action), &value) {
      (Some(Act::Stdout | Act::Stderr), Value::Str(text)) => self.written.extend(text.trim_end_matches('\n').split('\n').map(str::to_owned)),
      (Some(Act::Timer), Value::Map(timer)) if timer.contains_key("settle") => {
        let ms = match timer.get("ms") {
          Some(Value::F64(ms)) => *ms as u64,
          Some(Value::Int(ms)) => *ms as u64,
          _ => 0,
        };
        if let Some(settles) = timer.get("settle").and_then(settle_of) {
          self.started.push(Timer { id: None, path: path.to_owned(), handler: 0, every: Duration::from_millis(ms), repeats: false, settles: Some(settles), carry: Value::Null, closures: snapfire_fsr_ir::Closures::default(), page: self.page });
        }
      }
      (Some(Act::Settle), Value::Map(settle)) => {
        if let Some((deferred, ok)) = settle.get("settle").and_then(settle_of) {
          self.settle(&deferred, ok, settle.get("value").cloned().unwrap_or(Value::Null));
        }
      }
      (Some(Act::Navigate), Value::Str(to)) => self.navigating = Some(to.to_string()),
      (Some(Act::Exit), code) => {
        self.exiting = true;
        self.exit_code = match code {
          Value::Int(n) => i32::try_from(*n).ok(),
          Value::F64(n) if n.is_finite() => Some(*n as i32),
          _ => None,
        };
      }
      (Some(Act::ClearTimer), Value::Map(clear)) => {
        if let Some(Value::Map(timer)) = clear.get("timer") {
          if let Some(Value::Str(id)) = timer.get(snapfire_fsr_ir::host::TIMER) {
            self.cleared.insert(id.to_string());
          }
        }
      }
      (Some(Act::Cleanup), Value::Map(cleanup)) => {
        let (Some(Value::Str(effect)), Some(Value::Str(event))) = (cleanup.get("effect"), cleanup.get("event")) else { return };
        let waiting = Waiting { path: path.to_owned(), event: event.to_string(), carry: cleanup.get("carry").cloned().unwrap_or(Value::Null), closures: self.issuing.clone() };
        self.cleanups.insert((path.to_owned(), effect.to_string()), waiting);
      }
      (Some(Act::Run), Value::Map(run)) => {
        let Some(Value::Str(event)) = run.get("event") else { return };
        let waiting = Waiting { path: path.to_owned(), event: event.to_string(), carry: run.get("carry").cloned().unwrap_or(Value::Null), closures: self.issuing.clone() };
        self.ready.push((waiting, true, Value::Null));
      }
      (Some(Act::Listen), Value::Map(listen)) => {
        let process = match listen.get("process") {
          Some(Value::Map(process)) => match process.get(snapfire_fsr_ir::host::PROCESS) {
            Some(Value::Str(id)) => id.to_string(),
            _ => return,
          },
          _ => return,
        };
        let Some(report) = (match listen.get("report") {
          Some(Value::Str(report)) => Report::parse(report),
          _ => None,
        }) else { return };
        let listener = match (listen.get("settle").and_then(settle_of), listen.get("event")) {
          (Some((deferred, ok)), _) => Listener::Settle(deferred, ok),
          (None, Some(Value::Str(event))) => Listener::Run(Waiting { path: path.to_owned(), event: event.to_string(), carry: listen.get("carry").cloned().unwrap_or(Value::Null), closures: self.issuing.clone() }),
          _ => return,
        };
        self.listeners.push((process, report, listener));
      }
      (Some(Act::Unlisten), Value::Map(unlisten)) => {
        let (Some(Value::Map(process)), Some(Value::Str(report)), Some(Value::Str(event))) = (unlisten.get("process"), unlisten.get("report"), unlisten.get("event")) else { return };
        let (Some(Value::Str(process)), Some(report)) = (process.get(snapfire_fsr_ir::host::PROCESS), Report::parse(report)) else { return };
        self.listeners.retain(|(id, heard, listener)| !(id == &**process && *heard == report && matches!(listener, Listener::Run(waiting) if waiting.path == path && waiting.event == **event)));
      }
      (Some(Act::Suspend), Value::Map(suspend)) => {
        let (Some(until), Some(settles)) = (suspend.get("until").and_then(deferred_of), suspend.get("settles").and_then(deferred_of)) else { return };
        match self.deferreds.get(&until).and_then(|d| d.settled.clone()) {
          Some((ok, value)) => self.settle(&settles, ok, value),
          None => self.suspensions.push((until, settles)),
        }
      }
      (Some(Act::Then), Value::Map(then)) => {
        let Some(Value::Str(event)) = then.get("event") else { return };
        let waiting = Waiting { path: path.to_owned(), event: event.to_string(), carry: then.get("carry").cloned().unwrap_or(Value::Null), closures: self.issuing.clone() };
        if let Some(rejected) = then.get("rejected") {
          self.ready.push((waiting, false, rejected.clone()));
          return;
        }
        let awaited = then.get("deferred").cloned().unwrap_or(Value::Null);
        // `await` of a value that is not a promise continues with the value, as JavaScript does.
        let Some(deferred) = deferred_of(&awaited) else {
          self.ready.push((waiting, true, awaited));
          return;
        };
        match self.deferreds.entry(deferred).or_default() {
          Deferred { settled: Some((ok, value)), .. } => {
            let (ok, value) = (*ok, value.clone());
            self.ready.push((waiting, ok, value));
          }
          pending => pending.waiting.push(waiting),
        }
      }
      (Some(Act::Timer), Value::Map(timer)) => {
        let module = components.iter().find(|(at, _)| at == path).map(|(_, module)| module.clone());
        let component = module.and_then(|module| self.library.get(&module).cloned());
        let (Some(component), Some(Value::Str(event))) = (component, timer.get("event")) else { return };
        let Some(index) = component.handlers.iter().position(|h| h.event == **event) else { return };
        let ms = match timer.get("ms") {
          Some(Value::F64(ms)) => *ms as u64,
          Some(Value::Int(ms)) => *ms as u64,
          _ => 0,
        };
        self.started.push(Timer { id: match timer.get("id") {
          Some(Value::Str(id)) => Some(id.to_string()),
          _ => None,
        }, path: path.to_owned(), handler: index, every: Duration::from_millis(ms), repeats: timer.get("repeats") == Some(&Value::Bool(true)), settles: None, carry: timer.get("carry").cloned().unwrap_or(Value::Null), closures: self.issuing.clone(), page: self.page });
      }
      (Some(Act::Spawn), Value::Map(spawn)) => {
        let text = |v: Option<&Value>| match v {
          Some(Value::Str(s)) => Some(s.to_string()),
          Some(Value::Int(n)) => Some(n.to_string()),
          Some(Value::F64(n)) if n.fract() == 0.0 && n.abs() < 1e15 => Some((*n as i64).to_string()),
          Some(Value::F64(n)) => Some(n.to_string()),
          _ => None,
        };
        let (Some(id), Some(command)) = (text(spawn.get("id")), text(spawn.get("command"))) else { return };
        let args = match spawn.get("args") {
          Some(Value::Seq(args)) => args.iter().filter_map(|a| text(Some(a))).collect(),
          _ => Vec::new(),
        };
        self.spawns.push(Spawn { path: path.to_owned(), id, command, args, options: spawn.get("options").cloned().unwrap_or(Value::Null), stdin: spawn.get("stdin") == Some(&Value::Bool(true)) });
      }
      (Some(Act::Call), Value::Map(call)) => {
        let (Some(Value::Str(service)), Some(Value::Str(method)), Some(Value::Map(args)), Some(settles)) = (call.get("service"), call.get("method"), call.get("args"), call.get("settles").and_then(deferred_of)) else { return };
        self.calls.push(ServiceCall { service: service.to_string(), method: method.to_string(), args: args.clone(), settles });
      }
      (Some(Act::Stdin), Value::Map(write)) => {
        let Some(Value::Str(id)) = write.get("id") else { return };
        let text = match (write.get("text"), write.get("end")) {
          (_, Some(Value::Bool(true))) => None,
          (Some(Value::Str(text)), _) => Some(text.to_string()),
          _ => return,
        };
        self.stdin.push(StdinWrite { path: path.to_owned(), id: id.to_string(), text });
      }
      (Some(focus @ (Act::Focus | Act::FocusNext | Act::FocusPrevious | Act::FocusEnable | Act::FocusDisable)), _) => self.focus_acts.push((focus, value)),
      (Some(Act::Stdout | Act::Stderr | Act::Timer | Act::ClearTimer | Act::Cleanup | Act::Spawn | Act::Stdin | Act::Settle | Act::Then | Act::Suspend | Act::Call | Act::Listen | Act::Unlisten | Act::Run | Act::Navigate), _) | (None, _) => {}
    }
  }

  /// Settles `deferred` once, queueing every continuation waiting on it. Resolving it with another promise settles it as that one settles.
  fn settle(&mut self, deferred: &str, ok: bool, value: Value) {
    if let (true, Some(inner)) = (ok, deferred_of(&value)) {
      match self.deferreds.get(&inner).and_then(|d| d.settled.clone()) {
        Some((ok, value)) => self.settle(deferred, ok, value),
        None => self.adopted.push((inner, deferred.to_owned())),
      }
      return;
    }
    let entry = self.deferreds.entry(deferred.to_owned()).or_default();
    if entry.settled.is_some() {
      return;
    }
    entry.settled = Some((ok, value.clone()));
    for waiting in std::mem::take(&mut entry.waiting) {
      self.ready.push((waiting, ok, value.clone()));
    }
    let resumed: Vec<String> = self.suspensions.iter().filter(|(until, _)| until == deferred).map(|(_, settles)| settles.clone()).collect();
    self.suspensions.retain(|(until, _)| until != deferred);
    for settles in resumed {
      self.settle(&settles, ok, value.clone());
    }
    let adopting: Vec<String> = self.adopted.iter().filter(|(inner, _)| inner == deferred).map(|(_, outer)| outer.clone()).collect();
    self.adopted.retain(|(inner, _)| inner != deferred);
    for outer in adopting {
      self.settle(&outer, ok, value.clone());
    }
  }

  /// Whether the page wants the screen: false while a `suspendTerminal` it called has yet to settle, when a process it started may own the terminal.
  pub fn wants_screen(&self) -> bool {
    self.suspensions.is_empty()
  }

  /// One step of the page: its acts taken, its state held and its markup.
  fn render(&mut self, handler: Option<HandlerRef>, event: &Value) -> Result<String, String> {
    let component = self.library.get(&self.module).ok_or_else(|| format!("{} did not lower", self.module))?.clone();
    let mut store = self.store.clone();
    store.insert(snapfire_fsr_lower::TERMINAL_COLUMNS.to_owned(), Value::Int(self.size.0.into()));
    store.insert(snapfire_fsr_lower::TERMINAL_ROWS.to_owned(), Value::Int(self.size.1.into()));
    store.insert(snapfire_fsr_lower::TERMINAL_FOCUS.to_owned(), self.focus.value());
    store.insert(snapfire_fsr_lower::TERMINAL_METRICS.to_owned(), Value::Map(self.metrics.clone()));
    store.insert(snapfire_fsr_lower::TERMINAL_TRANSFORMS.to_owned(), Value::Map(self.transforms.clone()));
    let mut props = self.props.clone();
    props.insert("$store".to_owned(), Value::Map(store));
    let path = handler.as_ref().map(|handler| handler.path.clone()).unwrap_or_default();
    props.insert(snapfire_fsr_ir::render::CELLS_PROP.to_owned(), Value::Map(self.cells.clone()));
    let stepped = Interpreter::default().with_consts(Some(self.consts.clone())).with_extensions(self.extensions.clone()).with_closures(std::mem::take(&mut self.seed)).island_step(&self.module, &component, &props, &self.state, handler, event, &self.library).map_err(|fail| fail.message)?;
    self.cells.extend(stepped.cells.clone());
    self.store.extend(stepped.store.clone());
    let issued = stepped.emitted.iter().filter(|e| e.kind == snapfire_fsr_ir::render::ACT).filter_map(|e| match &e.value {
      Value::Map(act) => match (act.get("action"), act.get("input")) {
        (Some(Value::Str(action)), Some(input)) => Some((e.path.clone(), action.to_string(), input.clone())),
        _ => None,
      },
      _ => None,
    });
    self.issuing = stepped.closures.clone();
    let acts: Vec<(String, String, Value)> = stepped.acts.iter().map(|(action, value)| (path.clone(), action.clone(), value.clone())).chain(issued).collect();
    for (path, action, value) in acts {
      self.take_act(&path, &stepped.components, &action, value);
    }
    let excess = self.written.len().saturating_sub(WRITTEN);
    self.written.drain(..excess);
    self.state = stepped.state;
    self.components = stepped.components;
    use snapfire_fsr_lower::terminal::{CURSOR, EFFECT, FOCUSABLE};
    self.effects_seen = stepped
      .emitted
      .iter()
      .filter(|e| e.kind == EFFECT)
      .filter_map(|e| match &e.value {
        Value::Map(effect) => match (effect.get("event"), effect.get("deps")) {
          (Some(Value::Str(event)), Some(deps)) => Some((e.path.clone(), event.to_string(), deps.clone())),
          _ => None,
        },
        _ => None,
      })
      .collect();
    self.focusables_seen = stepped.emitted.iter().filter(|e| e.kind == FOCUSABLE).map(|e| e.value.clone()).collect();
    self.cursor = stepped.emitted.iter().rev().find(|e| e.kind == CURSOR).and_then(|e| cell_of(&e.value));
    Ok(stepped.rendered.html)
  }
}

/// A deferred's id, `{ "$deferred": id }`.
fn deferred_of(value: &Value) -> Option<String> {
  match value {
    Value::Map(map) => match map.get(snapfire_fsr_ir::render::DEFERRED) {
      Some(Value::Str(id)) => Some(id.to_string()),
      _ => None,
    },
    _ => None,
  }
}

/// The deferred a `resolve` or `reject` settles and whether it resolves.
fn settle_of(value: &Value) -> Option<(String, bool)> {
  let Value::Map(map) = value else { return None };
  let deferred = deferred_of(map.get(snapfire_fsr_ir::host::SETTLES)?)?;
  Some((deferred, !matches!(map.get("ok"), Some(Value::Bool(false)))))
}

/// `{ x, y }` as the cell it names; anything else hides the cursor.
fn cell_of(at: &Value) -> Option<(u16, u16)> {
  let Value::Map(at) = at else { return None };
  let cell = |key: &str| match at.get(key) {
    Some(Value::Int(n)) => u16::try_from(*n).ok(),
    Some(Value::F64(n)) if n.is_finite() && *n >= 0.0 => Some(n.trunc().min(f64::from(u16::MAX)) as u16),
    _ => None,
  };
  Some((cell("x")?, cell("y")?))
}

/// Each box a ref is on, by the ref's id, as `useBoxMetrics` reads it once `page` is laid out across `columns`.
fn measured(page: &Node, columns: u16) -> ValueMap {
  let mut out = ValueMap::default();
  for (id, m) in render_measured(page, columns).1 {
    let mut fields = ValueMap::default();
    for (key, n) in [("width", i128::from(m.width)), ("height", i128::from(m.height)), ("left", i128::from(m.left)), ("top", i128::from(m.top)), ("clientWidth", i128::from(m.client_width)), ("clientHeight", i128::from(m.client_height))] {
      fields.insert(key.to_owned(), Value::Int(n));
    }
    out.insert(id, Value::Map(fields));
  }
  out
}

/// The library `module` lowers to, with the module constants its bodies name. A component it places that does not lower
/// refuses it, since a terminal has no browser to render that one in.
/// The root page's loader module, read when the page is `routes/page.tsx`.
/// How many redirects a session follows from one loader to the next before it refuses the chain.
const REDIRECTS: usize = 8;

/// What opening a page came to: the session. For a loader that redirected it is the path and the module cells that loader left.
enum Opened {
  Page(Box<Session>),
  Redirected(String, ValueMap),
}

/// What a loader answered: the page's props. For a redirect it is the path. Both come with the module cells the loader left.
enum Loaded {
  Props(ValueMap, ValueMap),
  Redirected(String, ValueMap),
}

/// The page a path names: its module, the loader beside it and what the path gave its `params` and `query`.
struct Placed {
  module: String,
  loader: Option<String>,
  params: Params,
  query: Params,
}

/// The page of `app` at `path`, matched as the build matches a web request's: `routes/items/[id]/page.tsx` answers `/items/7` with `id` bound.
fn placed(app: &Path, path: &str) -> Result<Placed, String> {
  let routes = app.join("routes");
  let (mut pages, mut handlers) = (Vec::new(), Vec::new());
  crate::discover::discover(&routes, &routes, &mut pages, &mut handlers).map_err(|e| e.to_string())?;
  let mut matcher = snapfire_fsr_runtime::PathMatcher::new();
  for (at, page) in pages.iter().enumerate() {
    matcher.insert(&page.pattern, snapfire_fsr_runtime::EntryId(at as u32)).map_err(|e| format!("{}: {e}", page.dir.display()))?;
  }
  let (at, query) = path.split_once('?').unwrap_or((path, ""));
  let Some(found) = snapfire_fsr_runtime::Matcher::match_path(&matcher, at) else {
    let known: Vec<String> = pages.iter().map(|page| format!("`{}`", page.pattern)).collect();
    return Err(format!("no page answers `{at}`; this application's pages are {}", known.join(", ")));
  };
  let page = &pages[found.entry.0 as usize];
  let dir = page.dir.strip_prefix(app).unwrap_or(&page.dir).to_string_lossy().replace('\\', "/");
  let Some(file) = crate::discover::page_file(&page.dir).map_err(|e| e.to_string())? else { return Err(format!("`{dir}` holds no page")) };
  let loader = page.dir.join(LOADER_FILE).is_file().then(|| format!("{dir}/{LOADER_FILE}"));
  Ok(Placed { module: format!("{dir}/{file}#default"), loader, params: found.params, query: snapfire_fsr_runtime::parse_query(query) })
}

/// The loader beside a page.
const LOADER_FILE: &str = snapfire_fsr_core::context::route_files::PAGE_LOADER;

fn lower(app: &Path, module: &str, loader: Option<&str>) -> Result<(Components, Arc<snapfire_fsr_ir::ast::Consts>, Option<Body>), String> {
  let mut set = ComponentSet::new(app).for_terminal();
  set.lower(module).map_err(|e| e.to_string())?;
  if let Some((placed, why)) = set.browser_only.first() {
    return Err(format!("`{placed}` does not lower, so only a browser could render it: {why}"));
  }
  let loader = match loader {
    Some(loader) => Some(set.lower_loader(loader).map_err(|e| e.to_string())?),
    None => None,
  };
  let library = set.components.iter().map(|(module, component)| (module.clone(), Arc::new(prepare(component)))).collect();
  Ok((library, Arc::new(set.consts.clone()), loader))
}

/// What the loader `file` answers for `params` and `query`, its module cells starting from `seed`: the page's props, an object or nothing for a loader that returns none. A redirect answers its path.
#[allow(clippy::too_many_arguments)]
fn load(file: &str, body: &Body, consts: Arc<snapfire_fsr_ir::ast::Consts>, params: Params, query: Params, services: &Arc<Services>, extensions: Arc<snapfire_fsr_ir::Extensions>, seed: ValueMap) -> Result<Loaded, String> {
  let interpreter = Interpreter::default().with_consts(Some(consts)).with_extensions(extensions).with_module_cells(seed.clone());
  let ctx = RequestCtx::of(snapfire_fsr_runtime::Request {
    params,
    query,
    path: String::new(),
    session: Default::default(),
    locale: Default::default(),
    locales: Vec::new(),
    host: None,
    origin: None,
    config: Default::default(),
    services: services.bind_anonymous(),
    natives: Default::default(),
    exchange: Default::default(),
  });
  let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
  let outcome = runtime.block_on(interpreter.run(body, &ctx, None)).map_err(|fail| format!("{file}: {}", fail.message))?;
  let mut cells = seed;
  cells.extend(outcome.cells);
  if let Some(to) = outcome.redirected {
    return Ok(Loaded::Redirected(to, cells));
  }
  match outcome.value {
    Value::Map(props) => Ok(Loaded::Props(props, cells)),
    Value::Null => Ok(Loaded::Props(ValueMap::default(), cells)),
    other => Err(format!("{file}: `load` returned {other:?}, not an object")),
  }
}

/// The terminal held in raw mode on the alternate screen, put back on drop.
struct Screen {
  /// Whether the terminal's device attributes name OSC 52, asked as the screen is entered.
  clipboard: bool,
}

impl Screen {
  fn enter() -> std::io::Result<Screen> {
    crossterm::terminal::enable_raw_mode()?;
    let clipboard = asks_clipboard();
    let mut out = std::io::stdout();
    out.write_all(b"\x1b[?1049h\x1b[?25l\x1b[2J")?;
    out.flush()?;
    Ok(Screen { clipboard })
  }
}

/// How long the terminal has to answer [`snapfire_fsr_terminal::DEVICE_ATTRIBUTES`]; every VT100-compatible
/// terminal answers it, so the wait ends on the answer.
const ATTRIBUTES_WAIT: Duration = Duration::from_millis(300);

/// Whether the terminal on standard input names OSC 52 in its device attributes. Asked before crossterm reads
/// any input, so the answer is not taken for keys; what arrives with it is dropped.
#[cfg(unix)]
fn asks_clipboard() -> bool {
  if unsafe { libc::isatty(0) } != 1 {
    return false;
  }
  let mut out = std::io::stdout();
  if out.write_all(snapfire_fsr_terminal::DEVICE_ATTRIBUTES.as_bytes()).and_then(|()| out.flush()).is_err() {
    return false;
  }
  let deadline = Instant::now() + ATTRIBUTES_WAIT;
  let mut input = Vec::new();
  loop {
    let left = deadline.saturating_duration_since(Instant::now());
    let mut fds = [libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 }];
    if left.is_zero() || unsafe { libc::poll(fds.as_mut_ptr(), 1, left.as_millis() as i32) } <= 0 {
      return false;
    }
    let mut buf = [0u8; 256];
    let read = unsafe { libc::read(0, buf.as_mut_ptr().cast(), buf.len()) };
    if read <= 0 {
      return false;
    }
    input.extend_from_slice(&buf[..read as usize]);
    if let Some(named) = snapfire_fsr_terminal::clipboard_in_attributes(&input) {
      return named;
    }
  }
}

#[cfg(not(unix))]
fn asks_clipboard() -> bool {
  false
}

/// The standard library, with `clipboard.write` putting the text on the terminal's own clipboard through OSC 52 when
/// the terminal takes it. `clipboard.read` stays the machine's.
/// The standard library with `system.argv` answering `argv`, the command line the terminal ran the application with.
fn terminal_extensions(argv: &[String]) -> snapfire_fsr_ir::Extensions {
  let mut extensions = snapfire_fsr_ir::Extensions::standard();
  let argv = argv.to_vec();
  extensions.register("system.argv", snapfire_fsr_ir::ext::Reach::Process, move |_, _| Ok(Value::Seq(argv.iter().map(|part| Value::str(part.as_str())).collect())));
  extensions
}

fn extensions_for(screen: &Screen, argv: &[String]) -> Arc<snapfire_fsr_ir::Extensions> {
  let mut extensions = terminal_extensions(argv);
  if screen.clipboard {
    extensions.register("clipboard.write", snapfire_fsr_ir::ext::Reach::Process, |_, args| {
      let written = snapfire_fsr_ir::ext::text("clipboard.write", args, 0)?;
      let mut out = std::io::stdout();
      out.write_all(snapfire_fsr_terminal::clipboard_copy(written).as_bytes()).and_then(|()| out.flush()).map_err(|e| snapfire_fsr_ir::Fail::internal(format!("clipboard: {e}")))?;
      Ok(Value::Null)
    });
  }
  Arc::new(extensions)
}

impl Drop for Screen {
  fn drop(&mut self) {
    let mut out = std::io::stdout();
    let _ = out.write_all(format!("{}\x1b[0m\x1b[?25h\x1b[?1049l", snapfire_fsr_terminal::END_SYNCHRONIZED).as_bytes());
    let _ = out.flush();
    let _ = crossterm::terminal::disable_raw_mode();
  }
}

/// Runs the root page of `app` in this terminal until Ctrl-C or until it calls `exit`.
/// The command line after `--` as the loader's params: `--name value` and `--name=value` bind `name`, a bare `--flag` binds `"true"` and each positional argument binds its position, `"0"`, `"1"` and on.
pub fn params(args: &[String]) -> Params {
  let mut params = Params::new();
  let mut position = 0;
  let mut args = args.iter().peekable();
  while let Some(arg) = args.next() {
    if let Some(flag) = arg.strip_prefix("--") {
      if let Some((name, value)) = flag.split_once('=') {
        params.insert(name.to_owned(), value.to_owned());
      } else if let Some(value) = args.next_if(|next| !next.starts_with("--")) {
        params.insert(flag.to_owned(), value.clone());
      } else {
        params.insert(flag.to_owned(), "true".to_owned());
      }
    } else {
      params.insert(position.to_string(), arg.clone());
      position += 1;
    }
  }
  params
}

/// The page under `app` opened with `args` for its loader; while it is refused `refused` is handed the reason and answers whether to try again, `None` when it says no.
pub fn open_watching(app: &Path, args: &[String], mut refused: impl FnMut(&str) -> std::io::Result<bool>) -> std::io::Result<Option<Session>> {
  loop {
    match Session::open_args(app, args) {
      Ok(session) => return Ok(Some(session)),
      Err(why) => {
        if !refused(&why)? {
          return Ok(None);
        }
      }
    }
  }
}

/// Waits for an edit under the app, true, or Ctrl-C, false.
fn until_edited(edits: &std::sync::mpsc::Receiver<()>) -> std::io::Result<bool> {
  loop {
    if crossterm::event::poll(IDLE)? {
      if let Event::Key(key) = crossterm::event::read()? {
        if key.kind != KeyEventKind::Release && matches!(key_event(key), Some(Press::Exit)) {
          return Ok(false);
        }
      }
    }
    if edits.try_recv().is_ok() {
      while edits.try_recv().is_ok() {}
      return Ok(true);
    }
  }
}

/// `fsr dev` on a terminal program: the session redrawn with its state kept on every edit under `app`, a refused page shown until an edit fixes it.
pub fn run(app: &Path, args: &[String]) -> Result<(), BuildError> {
  run_session(app, args, true)
}

/// `fsr run`: the terminal program under `app` run once with no watcher; a refused page ends the run with the reason.
pub fn run_once(app: &Path, args: &[String]) -> Result<(), BuildError> {
  if !crate::is_terminal_app(app) {
    return Err(BuildError::Dev(format!("{}: `fsr run` runs a terminal program, and this application runs on the web; serve it with `fsr serve`, or say `runs = \"terminal\"` under `[app]` in config/fsr.common.toml", app.display())));
  }
  run_session(app, args, false)
}

fn run_session(app: &Path, args: &[String], watch: bool) -> Result<(), BuildError> {
  let fail = |e: std::io::Error| BuildError::Dev(format!("terminal: {e}"));
  let (tx, rx) = std::sync::mpsc::channel();
  let _watcher = match watch {
    true => {
      let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if let Ok(event) = event {
          let built = event.paths.iter().all(|path| path.components().any(|part| matches!(part.as_os_str().to_str(), Some("generated" | "dist" | ".fsr"))));
          if !built {
            let _ = tx.send(());
          }
        }
      })
      .map_err(|e| BuildError::Dev(format!("terminal: watching {}: {e}", app.display())))?;
      watcher.watch(app, RecursiveMode::Recursive).map_err(|e| BuildError::Dev(format!("terminal: watching {}: {e}", app.display())))?;
      Some(watcher)
    }
    false => None,
  };

  let mut shown = Frame::new(0, 0);
  let (mut screen, mut session) = match watch {
    true => {
      let screen = Some(Screen::enter().map_err(fail)?);
      let opened = open_watching(app, args, |why| {
        draw(&Err(why.to_owned()), &mut shown, true, None)?;
        until_edited(&rx)
      });
      let Some(session) = opened.map_err(fail)? else { return Ok(()) };
      (screen, session)
    }
    false => {
      let mut session = Session::open_args(app, args).map_err(BuildError::Dev)?;
      session.view().map_err(BuildError::Dev)?;
      (Some(Screen::enter().map_err(fail)?), session)
    }
  };
  if let Some(screen) = &screen {
    let argv = session.argv().to_vec();
    session = session.with_extensions(extensions_for(screen, &argv));
  }
  let (columns, rows) = terminal_size();
  session.resize(columns, rows);
  let mut drawn = session.view();
  draw(&drawn, &mut shown, true, session.cursor()).map_err(fail)?;
  let schedule = |session: &mut Session| -> Vec<(Timer, Instant)> { session.take_started().into_iter().map(|timer| (Instant::now() + timer.every, timer)).map(|(at, timer)| (timer, at)).collect() };
  let mut timers = schedule(&mut session);
  let (reports, reported) = std::sync::mpsc::channel::<Reported>();
  let (answers, answered) = std::sync::mpsc::channel::<(ServiceCall, Result<Value, snapfire_fsr_runtime::ServiceError>)>();
  let running = Arc::new(std::sync::atomic::AtomicUsize::new(0));
  let mut pipes: HashMap<(String, String), std::process::ChildStdin> = HashMap::new();
  let mut launch = |session: &mut Session| {
    use std::io::Write;
    for call in session.take_calls() {
      let (services, answers, running) = (session.services().clone(), answers.clone(), running.clone());
      running.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
      std::thread::spawn(move || {
        let answer = call.perform(&services);
        let _ = answers.send((call, answer));
        running.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
      });
    }
    for spawn in session.take_spawns() {
      let key = (spawn.path.clone(), spawn.id.clone());
      if let Some(stdin) = start(spawn, reports.clone(), running.clone()) {
        pipes.insert(key, stdin);
      }
    }
    for write in session.take_stdin() {
      let key = (write.path, write.id);
      match write.text {
        Some(text) => {
          if pipes.get_mut(&key).is_some_and(|pipe| pipe.write_all(text.as_bytes()).is_err()) {
            pipes.remove(&key);
          }
        }
        None => {
          pipes.remove(&key);
        }
      }
    }
  };
  launch(&mut session);
  loop {
    let busy = running.load(std::sync::atomic::Ordering::Relaxed) > 0;
    let wait = timers.iter().map(|(_, at)| at.saturating_duration_since(Instant::now())).min().unwrap_or(IDLE).min(if busy { RUNNING } else { IDLE });
    // While a child owns the terminal its input is the child's, so no key is read here.
    if screen.is_none() {
      std::thread::sleep(wait);
    } else if crossterm::event::poll(wait).map_err(fail)? {
      match crossterm::event::read().map_err(fail)? {
        Event::Key(key) if key.kind != KeyEventKind::Release => match key_event(key) {
          Some(Press::Exit) => break,
          Some(Press::Input(press)) => {
            drawn = session.press(&press);
            if session.exited() {
              break;
            }
            draw(&drawn, &mut shown, false, session.cursor()).map_err(fail)?;
          }
          None => {}
        },
        Event::Resize(..) => {
          let (columns, rows) = terminal_size();
          session.resize(columns, rows);
          drawn = session.view();
          draw(&drawn, &mut shown, true, session.cursor()).map_err(fail)?;
        }
        _ => {}
      }
    }
    let now = Instant::now();
    let mut fired = false;
    timers.retain_mut(|(timer, at)| {
      if *at > now {
        return true;
      }
      drawn = session.fire(timer);
      fired = true;
      *at = now + timer.every;
      timer.repeats && session.holds(timer)
    });
    while let Ok((spawn, kind, event)) = reported.try_recv() {
      drawn = session.deliver(&spawn, kind, &event);
      fired = true;
    }
    while let Ok((call, answer)) = answered.try_recv() {
      drawn = session.answer(call, answer);
      fired = true;
    }
    timers.extend(schedule(&mut session));
    if !session.wants_screen() {
      screen = None;
    }
    launch(&mut session);
    if session.exited() {
      break;
    }
    if session.wants_screen() && screen.is_none() {
      screen = Some(Screen::enter().map_err(fail)?);
      draw(&drawn, &mut shown, true, session.cursor()).map_err(fail)?;
      fired = false;
    }
    if fired && screen.is_some() {
      draw(&drawn, &mut shown, false, session.cursor()).map_err(fail)?;
    }
    if rx.try_recv().is_ok() {
      while rx.try_recv().is_ok() {}
      drawn = session.reload().and_then(|()| session.view());
      timers = schedule(&mut session);
      if screen.is_some() {
        draw(&drawn, &mut shown, false, session.cursor()).map_err(fail)?;
      }
    }
  }
  drop(screen);
  if let Some(code) = session.exit_code().filter(|code| *code != 0) {
    std::process::exit(code);
  }
  Ok(())
}

/// Starts `spawn`'s process as [`run`] does and hands back what it reports, each chunk it writes and then its exit and close, for [`Session::deliver`]; the receiver ends once it has closed.
pub fn spawned(spawn: Spawn, input: Vec<StdinWrite>) -> std::sync::mpsc::Receiver<(Spawn, Report, Value)> {
  let (reports, reported) = std::sync::mpsc::channel();
  let (path, id) = (spawn.path.clone(), spawn.id.clone());
  if let Some(mut stdin) = start(spawn, reports, Arc::new(std::sync::atomic::AtomicUsize::new(0))) {
    use std::io::Write;
    for write in input.into_iter().filter(|write| write.path == path && write.id == id) {
      match write.text {
        Some(text) if stdin.write_all(text.as_bytes()).is_ok() => {}
        _ => break,
      }
    }
  }
  reported
}

/// Starts `spawn`'s process with its output piped and reports each chunk it writes, then its exit and close, on `reports`; with `stdio: "inherit"` the process takes this terminal's input and output instead and only its exit and close are reported; one that cannot start reports an error as Node words it, `spawn <command> ENOENT` for a command not found. `running` counts it while it may still report. Answers its standard input when the page writes it, [`Spawn::stdin`], which closes when dropped.
fn start(spawn: Spawn, reports: std::sync::mpsc::Sender<Reported>, running: Arc<std::sync::atomic::AtomicUsize>) -> Option<std::process::ChildStdin> {
  use std::process::{Command, Stdio};
  let text = |key: &str| match &spawn.options {
    Value::Map(options) => match options.get(key) {
      Some(Value::Str(s)) => Some(s.to_string()),
      _ => None,
    },
    _ => None,
  };
  let shell = matches!(&spawn.options, Value::Map(options) if matches!(options.get("shell"), Some(Value::Bool(true))));
  let mut command = match shell {
    true => {
      let mut sh = Command::new("sh");
      sh.arg("-c").arg(std::iter::once(spawn.command.clone()).chain(spawn.args.iter().cloned()).collect::<Vec<_>>().join(" "));
      sh
    }
    false => {
      let mut direct = Command::new(&spawn.command);
      direct.args(&spawn.args);
      direct
    }
  };
  if let Some(cwd) = text("cwd") {
    command.current_dir(cwd);
  }
  if let Value::Map(options) = &spawn.options {
    if let Some(Value::Map(env)) = options.get("env") {
      command.env_clear();
      for (key, value) in env.iter() {
        if let Value::Str(value) = value {
          command.env(key, value.as_str());
        }
      }
    }
  }
  let inherit = text("stdio").as_deref() == Some("inherit");
  match inherit {
    true => command.stdin(Stdio::inherit()).stdout(Stdio::inherit()).stderr(Stdio::inherit()),
    false => command.stdin(if spawn.stdin { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped()),
  };
  let mut child = match command.spawn() {
    Ok(child) => child,
    Err(e) => {
      let code = match e.kind() {
        std::io::ErrorKind::NotFound => "ENOENT".to_owned(),
        std::io::ErrorKind::PermissionDenied => "EACCES".to_owned(),
        _ => e.to_string(),
      };
      let mut error = ValueMap::default();
      error.insert("message".to_owned(), Value::Str(format!("spawn {} {code}", spawn.command).into()));
      let _ = reports.send((spawn, Report::Error, Value::Map(error)));
      return None;
    }
  };
  running.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let stdin = child.stdin.take();
  let readers: Vec<std::thread::JoinHandle<()>> = [(child.stdout.take().map(|out| Box::new(out) as Box<dyn std::io::Read + Send>), Report::Stdout), (child.stderr.take().map(|err| Box::new(err) as Box<dyn std::io::Read + Send>), Report::Stderr)]
    .into_iter()
    .filter_map(|(pipe, kind)| pipe.map(|pipe| (pipe, kind)))
    .map(|(mut pipe, kind)| {
      let (reports, spawn) = (reports.clone(), spawn.clone());
      std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        let mut held = Vec::new();
        loop {
          match pipe.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
              held.extend_from_slice(&buf[..n]);
              let whole = match std::str::from_utf8(&held) {
                Ok(_) => held.len(),
                Err(e) if e.error_len().is_none() => e.valid_up_to(),
                Err(_) => held.len(),
              };
              let chunk: Vec<u8> = held.drain(..whole).collect();
              if !chunk.is_empty() && reports.send((spawn.clone(), kind, Value::Str(String::from_utf8_lossy(&chunk).into_owned().into()))).is_err() {
                break;
              }
            }
          }
        }
        if !held.is_empty() {
          let _ = reports.send((spawn, kind, Value::Str(String::from_utf8_lossy(&held).into_owned().into())));
        }
      })
    })
    .collect();
  std::thread::spawn(move || {
    for reader in readers {
      let _ = reader.join();
    }
    let status = child.wait();
    let mut exit = ValueMap::default();
    let (code, signal) = match status {
      Ok(status) => (status.code().map_or(Value::Null, |c| Value::Int(c.into())), signal_name(&status)),
      Err(_) => (Value::Null, Value::Null),
    };
    exit.insert("code".to_owned(), code);
    exit.insert("signal".to_owned(), signal);
    let _ = reports.send((spawn.clone(), Report::Exit, Value::Map(exit.clone())));
    let _ = reports.send((spawn, Report::Close, Value::Map(exit)));
    running.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
  });
  stdin
}

/// The signal that ended a process, named as Node names it, `SIGTERM`; null when it exited.
fn signal_name(status: &std::process::ExitStatus) -> Value {
  #[cfg(unix)]
  {
    use std::os::unix::process::ExitStatusExt;
    if let Some(signal) = status.signal() {
      let name = match signal {
        1 => "SIGHUP".to_owned(),
        2 => "SIGINT".to_owned(),
        3 => "SIGQUIT".to_owned(),
        6 => "SIGABRT".to_owned(),
        9 => "SIGKILL".to_owned(),
        13 => "SIGPIPE".to_owned(),
        15 => "SIGTERM".to_owned(),
        other => format!("SIG{other}"),
      };
      return Value::Str(name.into());
    }
  }
  let _ = status;
  Value::Null
}

/// The terminal's columns and rows: 80 by 24 when it reports none.
fn terminal_size() -> (u16, u16) {
  match crossterm::terminal::size() {
    Ok((columns, rows)) if columns > 0 && rows > 0 => (columns, rows),
    _ => (80, 24),
  }
}

/// Draws `node` or the error in its place as one synchronized update, writing what changed since
/// `shown`; `whole` clears the screen and writes every cell. The cursor shows at `cursor` and is hidden without one.
fn draw(node: &Result<Node, String>, shown: &mut Frame, whole: bool, cursor: Option<(u16, u16)>) -> std::io::Result<()> {
  let (columns, _) = terminal_size();
  let frame = match node {
    Ok(node) => render(node, columns),
    Err(why) => render(&Node::Text(Text::plain(&format!("fsr: {why}")).color(Color::Ansi(1))), columns),
  };
  let mut out = std::io::stdout();
  out.write_all(frame.update((!whole).then_some(&*shown), cursor).as_bytes())?;
  out.flush()?;
  *shown = frame;
  Ok(())
}

#[cfg(test)]
mod tests {
  use super::*;

  fn spawned(command: &str, args: &[&str]) -> Vec<(Report, Value)> {
    let spawn = Spawn { path: String::new(), id: "1".to_owned(), command: command.to_owned(), args: args.iter().map(|a| (*a).to_owned()).collect(), options: Value::Null, stdin: false };
    let (reports, reported) = std::sync::mpsc::channel();
    start(spawn, reports, Arc::new(std::sync::atomic::AtomicUsize::new(0)));
    reported.iter().map(|(_, kind, event)| (kind, event)).collect()
  }

  #[test]
  fn a_started_process_reports_its_output_then_its_exit_and_close() {
    let mut exit = ValueMap::default();
    exit.insert("code".to_owned(), Value::Int(0));
    exit.insert("signal".to_owned(), Value::Null);
    assert_eq!(spawned("echo", &["hi"]), [(Report::Stdout, Value::Str("hi\n".into())), (Report::Exit, Value::Map(exit.clone())), (Report::Close, Value::Map(exit))]);
  }

  #[test]
  fn a_process_that_inherits_the_terminal_reports_only_its_exit_and_close() {
    let mut options = ValueMap::default();
    options.insert("stdio".to_owned(), Value::Str("inherit".into()));
    let spawn = Spawn { path: String::new(), id: "1".to_owned(), command: "true".to_owned(), args: Vec::new(), options: Value::Map(options), stdin: false };
    let (reports, reported) = std::sync::mpsc::channel();
    start(spawn, reports, Arc::new(std::sync::atomic::AtomicUsize::new(0)));
    let kinds: Vec<Report> = reported.iter().map(|(_, report, _)| report).collect();
    assert_eq!(kinds, [Report::Exit, Report::Close]);
  }

  #[test]
  fn a_command_that_is_not_there_reports_the_error_node_words() {
    let mut error = ValueMap::default();
    error.insert("message".to_owned(), Value::Str("spawn fsr-no-such-command ENOENT".into()));
    assert_eq!(spawned("fsr-no-such-command", &[]), [(Report::Error, Value::Map(error))]);
  }
}
