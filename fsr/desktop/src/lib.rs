//! A SnapFire FSR application in a native window over the system webview
//! (WebKit on macOS and Linux, WebView2 on Windows). `Desktop` opens a host
//! an application built itself, from its own `main`. `run` is the window
//! `fsr dev --desktop` and `fsr serve --desktop` open around theirs.

use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::run_return::EventLoopExtRunReturn;
use tao::window::WindowBuilder;
use wry::WebViewBuilder;

mod access;
mod agents;
mod app;
mod ask;
mod bridge;
pub mod diag;
mod folders;
mod look;
mod menus;
mod opened;
mod panel;
mod port;
mod scheme;
#[cfg(target_os = "macos")]
mod scripting;
mod share;
mod window;

pub use agents::{AgentSetup, Client, Places, agent_setup, connect};
pub use port::{AgentPort, PORT_FILE, PortState};
pub use panel::{CommandsPanel, Copyable, copy_text, sandboxed, shell_word, show_commands};
pub use share::shareable;
pub use app::{Desktop, MachineSession, loader, machine_session, packaged_name};
pub use bridge::{AppItem, AppMenu, BRIDGE_SCRIPT, Call, Method, bridge_call, check_menus, external_allowed, folder_to_show, menu_script, menus_json, settle_script};
pub use access::{Access, PathAccess, folders_to_ask, path_access, path_in, path_with_access, reached, sort_paths};
pub use ask::{Answer, FolderRequest, REQUESTS_DIR, Watching, answered_script, askable, choose_folders, chooser_message, request_of_window, request_opening, waiting_script, watch_requests};
pub use folders::{FOLDERS_FILE, Folders};
pub use menus::{Command, Effect, MenuRole, Platform, Standard, bar, effect, menus, shortcut};
pub use opened::{OPENED_SCRIPT, Opened, launch_files};
pub use snapfire_fsr_host::window::{PUSH_SCRIPT, PushLimits, Pushes};
pub use window::{Length, Screen, WINDOW_FILE, WindowSize, WindowState};
pub use scheme::{ATTENDED, Attended, CookieJar, Handler, Relay, SCHEME_URL, cookie_file, data_dir, data_dir_here, followable, scheme, streams, to_host};

/// This crate's version, which `fsr package` installs `fsr-desktop` at.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What the window could not do, with the reason.
#[derive(Debug, Clone, thiserror::Error)]
#[error("{0}")]
pub struct Error(pub String);

/// The longest a webview hidden behind the window's background color waits for its first page to load.
const REVEAL_BY: Duration = Duration::from_secs(3);

/// The longest a folder chooser waits for the page to say it has drawn the wait.
const ASK_BY: Duration = Duration::from_millis(400);
const WAITING: &str = "<!doctype html><meta charset=utf-8><body style=\"font:13px ui-monospace,monospace;padding:16px;color:#888\">waiting for the server</body>";

const PROBE: Duration = Duration::from_millis(100);

/// The window's title over a page titled `page`: the name alone when the
/// page has no title of its own.
pub fn window_title(name: &str, page: &str) -> String {
  let page = page.trim();
  match page.is_empty() || page == name {
    true => name.to_owned(),
    false => format!("{name} - {page}"),
  }
}

/// Shows a webview that was kept hidden behind the window's background color and gives it the keys.
fn reveal(webview: &wry::WebView, hidden: &mut bool) {
  if std::mem::take(hidden) {
    let _ = webview.set_visible(true);
    let _ = webview.focus();
  }
}

enum Shown {
  Open(String),
  Title(String),
  Menu(muda::MenuId),
  Bridge(String),
  Script(String),
  Order(diag::Order),
  Loaded(&'static str, String),
  Reveal,
  Look(Option<String>, snapfire_fsr_host::window::Reply),
  Ask(ask::FolderRequest, ask::Answer),
  Choose(u64),
  Done,
}

type Stop = Box<dyn FnOnce() + Send>;

/// The window as the work beside it sees it.
pub struct Window {
  proxy: EventLoopProxy<Shown>,
  closing: Arc<Mutex<Option<Stop>>>,
}

impl Window {
  /// Loads `url` once its address accepts a connection.
  pub fn open(&self, url: String) {
    let proxy = self.proxy.clone();
    let authority = url.split_once("://").map_or(url.as_str(), |(_, rest)| rest).split('/').next().unwrap_or_default().to_owned();
    std::thread::spawn(move || {
      while TcpStream::connect(&authority).is_err() {
        std::thread::sleep(PROBE);
      }
      let _ = proxy.send_event(Shown::Open(url));
    });
  }

  /// What closing the window runs before `run` waits for the work to end.
  /// Without one, closing the window returns at once and the work ends with
  /// the process.
  pub fn on_close(&self, stop: impl FnOnce() + Send + 'static) {
    *self.closing.lock() = Some(Box::new(stop));
  }
}

/// `run_opening` with no files opened at launch.
pub fn run<W, E>(name: &str, scheme: Option<Handler>, work: W) -> Result<(), E>
where
  W: FnOnce(Window) -> Result<(), E> + Send + 'static,
  E: From<Error> + Send + 'static,
{
  run_opening(name, scheme, Vec::new(), work)
}

/// Runs `work` on a thread of its own and a window on this one, which must
/// be the main thread on macOS. With `scheme` the window opens `SCHEME_URL`
/// answered by it; without, it waits for `Window::open`. `files` and every
/// file the system opens with the application wait for the page's
/// `onOpenFiles`. Returns when the window is closed or when the work ends,
/// with the work's result.
pub fn run_opening<W, E>(name: &str, scheme: Option<Handler>, files: Vec<PathBuf>, work: W) -> Result<(), E>
where
  W: FnOnce(Window) -> Result<(), E> + Send + 'static,
  E: From<Error> + Send + 'static,
{
  run_sized(name, scheme, files, WindowSize::default(), snapfire_fsr_host::ext::FileGrants::default(), work)
}

/// `run_opening` with the window opened at `size` the first time and kept
/// to its minimum. Later launches open it where and as large as it closed.
/// Each path the page is handed, by a dialog, by the system or from what the
/// application remembered, is granted in `grants`, the list the host's `file`
/// reaches outside its roots; the remembered ones are granted as the window opens.
pub fn run_sized<W, E>(name: &str, scheme: Option<Handler>, files: Vec<PathBuf>, size: WindowSize, grants: snapfire_fsr_host::ext::FileGrants, work: W) -> Result<(), E>
where
  W: FnOnce(Window) -> Result<(), E> + Send + 'static,
  E: From<Error> + Send + 'static,
{
  run_window(name, scheme, files, size, grants, None, work)
}

/// `run_sized` with `diagnostics`: the window keeps a log of what it and its page do, prints the page's errors, lets
/// Safari's Web Inspector attach and answers `fsr window`. For `fsr dev --desktop`, never a packaged application.
pub fn run_diagnosed<W, E>(name: &str, scheme: Option<Handler>, files: Vec<PathBuf>, size: WindowSize, grants: snapfire_fsr_host::ext::FileGrants, diagnostics: diag::Diagnostics, work: W) -> Result<(), E>
where
  W: FnOnce(Window) -> Result<(), E> + Send + 'static,
  E: From<Error> + Send + 'static,
{
  run_window(name, scheme, files, size, grants, Some(diagnostics), work)
}

fn run_window<W, E>(name: &str, scheme: Option<Handler>, files: Vec<PathBuf>, size: WindowSize, grants: snapfire_fsr_host::ext::FileGrants, diagnostics: Option<diag::Diagnostics>, work: W) -> Result<(), E>
where
  W: FnOnce(Window) -> Result<(), E> + Send + 'static,
  E: From<Error> + Send + 'static,
{
  let mut event_loop = EventLoopBuilder::<Shown>::with_user_event().build();
  let proxy = event_loop.create_proxy();
  let closing: Arc<Mutex<Option<Stop>>> = Arc::new(Mutex::new(None));
  let window = Window { proxy: proxy.clone(), closing: closing.clone() };
  let worker = std::thread::spawn(move || {
    let result = work(window);
    let _ = proxy.send_event(Shown::Done);
    result
  });
  let failed = |what: &str, e: &dyn std::fmt::Display| E::from(Error(format!("desktop: {what}: {e}")));

  let kept_in = data_dir_here(name);
  let screens: Vec<Screen> = event_loop.available_monitors().map(|monitor| screen_of(&monitor)).collect();
  let main = event_loop.primary_monitor().map(|monitor| screen_of(&monitor));
  let (at, (width, height)) = size.opening(kept_in.as_deref().and_then(WindowState::load), &screens, main);
  let mut window = WindowBuilder::new().with_title(name).with_inner_size(LogicalSize::new(width, height)).with_visible(false);
  if size.min_width.is_some() || size.min_height.is_some() {
    window = window.with_min_inner_size(LogicalSize::new(size.min_width.unwrap_or(0.0), size.min_height.unwrap_or(0.0)));
  }
  if let Some(color) = size.background {
    window = window.with_background_color((color.red, color.green, color.blue, 255));
  }
  let mut hidden = cfg!(target_os = "macos") && size.background.is_some() && scheme.is_some();
  let shown = window.build(&event_loop).map_err(|e| failed("window", &e))?;
  // On macOS `WindowBuilder::with_position` places the content's corner, below the title bar. The place is kept as
  // the outer corner, so it is set as one.
  if let Some((x, y)) = at {
    shown.set_outer_position(LogicalPosition::new(x, y));
  }
  shown.set_visible(true);
  let mut running = match &diagnostics {
    Some(diagnostics) => {
      let orders = Mutex::new(event_loop.create_proxy());
      match diag::start(diagnostics, move |order| drop(orders.lock().send_event(Shown::Order(order)))) {
        Ok(running) => {
          println!("window: logging to {}; `fsr window look`, `watch` and `log` reach it", running.log.path().display());
          Some(running)
        }
        Err(e) => {
          eprintln!("window: diagnostics in {} could not start: {e}", diagnostics.dir().display());
          None
        }
      }
    }
    None => None,
  };
  let log = running.as_ref().map(|running| running.log.clone());
  let titles = event_loop.create_proxy();
  let bridged = event_loop.create_proxy();
  let dragged = log.clone();
  let builder = WebViewBuilder::new()
    .with_drag_drop_handler(move |event| {
      if let Some(log) = &dragged {
        log.write("window", "file-drag", diag::drag_fields(&event));
      }
      false
    })
    .with_back_forward_navigation_gestures(true)
    .with_document_title_changed_handler(move |page| {
      let _ = titles.send_event(Shown::Title(page));
    })
    .with_initialization_script(BRIDGE_SCRIPT)
    .with_ipc_handler(move |message| {
      let _ = bridged.send_event(Shown::Bridge(message.into_body()));
    });
  let scripts = event_loop.create_proxy();
  let pushes = scheme.as_ref().and_then(|handler| {
    handler.pushes(move |script| {
      let _ = scripts.send_event(Shown::Script(script));
    })
  });
  let loads = event_loop.create_proxy();
  let builder = builder.with_visible(!hidden).with_on_page_load_handler(move |event, url| {
    let step = match event {
      wry::PageLoadEvent::Started => "started",
      wry::PageLoadEvent::Finished => "finished",
    };
    let _ = loads.send_event(Shown::Loaded(step, url));
  });
  // wry's own background color is not used on macOS: it sets a private key, which the App Store refuses.
  #[cfg(not(target_os = "macos"))]
  let builder = match size.background {
    Some(color) => builder.with_background_color((color.red, color.green, color.blue, 255)),
    None => builder,
  };
  let builder = match &log {
    Some(_) => builder.with_initialization_script(diag::PAGE_SCRIPT),
    None => builder,
  };
  let builder = match pushes {
    Some(_) => builder.with_initialization_script(PUSH_SCRIPT),
    None => builder,
  };
  let builder = match scheme {
    Some(handler) => builder
      .with_asynchronous_custom_protocol("app".to_owned(), move |_, request, responder| {
        handler.answer(request, Box::new(move |response| responder.respond(response)));
      })
      .with_url(SCHEME_URL),
    None => builder.with_html(WAITING),
  };
  #[cfg(not(target_os = "linux"))]
  let webview = builder.build(&shown);
  #[cfg(target_os = "linux")]
  let webview = {
    use tao::platform::unix::WindowExtUnix;
    use wry::WebViewBuilderExtUnix;
    let vbox = shown.default_vbox().ok_or_else(|| E::from(Error("desktop: the window has no box to hold the webview".to_owned())))?;
    builder.build_gtk(vbox)
  };
  let webview = webview.map_err(|e| failed("webview", &e))?;
  if hidden {
    let late = event_loop.create_proxy();
    std::thread::spawn(move || {
      std::thread::sleep(REVEAL_BY);
      let _ = late.send_event(Shown::Reveal);
    });
  }
  if log.is_some() {
    diag::inspectable(&webview);
  }
  #[cfg(target_os = "macos")]
  let tools = scripting::has_tools();
  #[cfg(not(target_os = "macos"))]
  let tools = false;
  let mut menus = menus::Menus::install(name, tools, event_loop.create_proxy(), &shown).map_err(E::from)?;
  let mut opened = Opened::default();
  let folders = Folders::here(name);
  if let Some(kept) = &folders {
    for path in kept.paths().into_iter().chain(kept.files()) {
      grants.grant(&path);
    }
  }
  opened.push(files);

  let shared = event_loop.create_proxy();
  let looks = Mutex::new(event_loop.create_proxy());
  let _captured = snapfire_fsr_host::window::capture_here(move |script, reply| {
    let _ = looks.lock().send_event(Shown::Look(script, reply));
  });

  let asks = Mutex::new(event_loop.create_proxy());
  let _asking = ask::here(kept_in.as_deref(), move |request, answer| {
    let _ = asks.lock().send_event(Shown::Ask(request, answer));
  });

  let mut waiting = ask::Waiting::default();
  let choosing = event_loop.create_proxy();

  let mut closed = false;
  let mut kept: Option<WindowState> = None;
  let mut keep_place = |shown: &tao::window::Window| {
    let Some(dir) = &kept_in else { return };
    let Some(now) = place_of(shown) else { return };
    if kept != Some(now) {
      if let Err(e) = now.save(dir) {
        eprintln!("{}", e.0);
      }
      kept = Some(now);
    }
  };
  event_loop.run_return(|event, _, flow| {
    *flow = ControlFlow::Wait;
    match event {
      Event::WindowEvent { event: WindowEvent::Moved(_), .. } => keep_place(&shown),
      Event::WindowEvent { event: WindowEvent::Resized(size), .. } => {
        if let Some(log) = &log {
          let size = size.to_logical::<f64>(shown.scale_factor());
          log.write("window", "resize", serde_json::json!({ "width": size.width, "height": size.height }));
        }
        keep_place(&shown);
      }
      Event::WindowEvent { event: WindowEvent::Focused(focused), .. } => {
        if let Some(log) = &log {
          log.write("window", "focus", serde_json::json!({ "focused": focused }));
        }
      }
      Event::Opened { urls } => {
        if let Some(log) = &log {
          log.write("window", "opened", serde_json::json!({ "urls": urls.iter().map(|url| url.to_string()).collect::<Vec<_>>() }));
        }
        if opened.push(urls.iter().filter_map(|url| url.to_file_path().ok())) {
          let _ = webview.evaluate_script(OPENED_SCRIPT);
        }
        shown.set_focus();
      }
      Event::UserEvent(Shown::Open(url)) => {
        if let Err(e) = webview.load_url(&url) {
          eprintln!("desktop: loading {url}: {e}");
        }
      }
      Event::UserEvent(Shown::Title(page)) => shown.set_title(&window_title(name, &page)),
      Event::UserEvent(Shown::Menu(id)) => match {
        if let Some(log) = &log {
          log.write("window", "menu", serde_json::json!({ "id": id.as_ref() }));
        }
        menus.command(&id).map(effect)
      } {
        Some(Effect::Script(script)) => {
          let _ = webview.evaluate_script(script);
        }
        Some(Effect::Reload) => {
          let _ = webview.reload();
        }
        Some(Effect::Close) => {
          closed = true;
          *flow = ControlFlow::Exit;
        }
        Some(Effect::Agents) => agents::show(name),
        Some(Effect::Help) => panel::show_help(),
        None => {
          if let Some(page) = menus.app_item(&id) {
            let _ = webview.evaluate_script(&menu_script(page));
          }
        }
      },
      Event::UserEvent(Shown::Script(script)) => {
        let _ = webview.evaluate_script(&script);
      }
      Event::UserEvent(Shown::Look(script, reply)) => look::take(&webview, &shown, script, reply),
      // The chooser blocks this thread, so the page is told first and the chooser waits for it to draw.
      Event::UserEvent(Shown::Ask(request, answer)) => {
        let token = waiting.hold(request.clone(), answer);
        let _ = webview.evaluate_script(&ask::waiting_script(&request, token));
        let late = choosing.clone();
        std::thread::spawn(move || {
          std::thread::sleep(ASK_BY);
          let _ = late.send_event(Shown::Choose(token));
        });
      }
      Event::UserEvent(Shown::Choose(token)) => {
        if let Some((request, answer)) = waiting.take(token) {
          let chosen = match &folders {
            Some(kept) => ask::choose_folders(name, &request, kept, |title, at| rfd::FileDialog::new().set_title(title).set_directory(at).pick_folder()).map_err(|e| e.0),
            None => Err("this application has no data directory to keep a folder in".to_owned()),
          };
          let _ = webview.evaluate_script(&ask::answered_script(&request, chosen.as_deref().unwrap_or_default()));
          answer(chosen.map(drop));
        }
      }
      Event::UserEvent(Shown::Order(diag::Order::Look(script, reply))) => {
        if let Some(log) = &log {
          log.write("window", "look", serde_json::json!({ "script": script }));
        }
        look::take(&webview, &shown, script, reply);
      }
      Event::UserEvent(Shown::Order(diag::Order::Watch(events))) => {
        if let Some(running) = running.as_mut() {
          running.log.write("window", "watch", serde_json::json!({ "events": events }));
          let _ = webview.evaluate_script(&diag::watch_script(&events));
          running.watched = events;
        }
      }
      Event::UserEvent(Shown::Reveal) => reveal(&webview, &mut hidden),
      Event::UserEvent(Shown::Loaded(step, url)) => {
        if step == "finished" {
          reveal(&webview, &mut hidden);
        }
        if let Some(running) = &running {
          running.log.write("window", "load", serde_json::json!({ "step": step, "url": url }));
          if step == "finished" && !running.watched.is_empty() {
            let _ = webview.evaluate_script(&diag::watch_script(&running.watched));
          }
        }
      }
      Event::UserEvent(Shown::Bridge(body)) if body.starts_with(diag::TRACE_PREFIX) => {
        if let (Some(log), Some((kind, fields))) = (&log, diag::page_line(&body)) {
          if let Some(line) = diag::page_error(&kind, &fields) {
            eprintln!("{line}");
          }
          log.write("page", &kind, fields);
        }
      }
      Event::UserEvent(Shown::Bridge(body)) if pushes.as_ref().is_some_and(|pushes| pushes.take(&body)) => {}
      Event::UserEvent(Shown::Bridge(body)) => {
        let asked = std::time::Instant::now();
        let (id, result) = match bridge_call(&body) {
          Ok(Call { id, method: Method::Share { paths } }) => {
            let chosen = shared.clone();
            let shown = share::show(&webview, &paths, move |chose| drop(chosen.send_event(Shown::Script(settle_script(id, &Ok(serde_json::Value::Bool(chose)))))));
            (Some(id), shown.map(|()| None))
          }
          Ok(Call { id, method: Method::AccessNoticed { token } }) => {
            let _ = choosing.send_event(Shown::Choose(token));
            (Some(id), Ok(Some(serde_json::Value::Null)))
          }
          Ok(call) => (Some(call.id), bridge::answer(name, call.method, &mut opened, folders.as_ref(), &mut menus, &grants).map(Some)),
          Err((id, why)) => (id, Err(why)),
        };
        if let Some(log) = &log {
          let method = serde_json::from_str::<serde_json::Value>(&body).ok().and_then(|call| call.get("method").cloned());
          let error = result.as_ref().err();
          log.write("window", "bridge", serde_json::json!({ "method": method, "id": id, "ok": error.is_none(), "error": error, "took_ms": asked.elapsed().as_millis() as u64 }));
        }
        // A share sheet that opened answers `None` here: its call is settled once the user has chosen or closed it.
        if let (Some(id), Some(result)) = (id, result.transpose()) {
          let _ = webview.evaluate_script(&settle_script(id, &result));
        }
      }
      Event::UserEvent(Shown::Done) => *flow = ControlFlow::Exit,
      Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
        closed = true;
        *flow = ControlFlow::Exit;
      }
      _ => {}
    }
  });
  keep_place(&shown);
  if let Some(pushes) = &pushes {
    pushes.reset();
  }
  drop(webview);
  drop(shown);

  if closed {
    match closing.lock().take() {
      Some(stop) => stop(),
      None => return Ok(()),
    }
  }
  worker.join().unwrap_or_else(|_| Err(E::from(Error("desktop: the server beside the window panicked".to_owned()))))
}

/// A monitor's area in logical pixels.
fn screen_of(monitor: &tao::monitor::MonitorHandle) -> Screen {
  let scale = monitor.scale_factor();
  let at = monitor.position().to_logical::<f64>(scale);
  let size = monitor.size().to_logical::<f64>(scale);
  Screen { x: at.x, y: at.y, width: size.width, height: size.height }
}

/// Where the window is and how large, as `WindowState` keeps it. None while it is minimized or full screen, so
/// those never become the place it opens at.
fn place_of(shown: &tao::window::Window) -> Option<WindowState> {
  if shown.is_minimized() || shown.fullscreen().is_some() {
    return None;
  }
  let scale = shown.scale_factor();
  let at = shown.outer_position().ok()?.to_logical::<f64>(scale);
  let size = shown.inner_size().to_logical::<f64>(scale);
  Some(WindowState { x: at.x, y: at.y, width: size.width, height: size.height })
}
