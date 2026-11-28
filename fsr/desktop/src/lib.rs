//! A SnapFire FSR application in a native window over the system webview
//! (WebKit on macOS and Linux, WebView2 on Windows). `Desktop` opens a host
//! an application built itself, from its own `main`. `run` is the window
//! `fsr dev --desktop` and `fsr serve --desktop` open around theirs.

use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::run_return::EventLoopExtRunReturn;
use tao::window::WindowBuilder;
use wry::WebViewBuilder;

mod app;
mod bridge;
mod folders;
mod menus;
mod opened;
mod scheme;
#[cfg(target_os = "macos")]
mod scripting;

pub use app::{Desktop, MachineSession, loader, machine_session, packaged_name};
pub use bridge::{BRIDGE_SCRIPT, Call, Method, bridge_call, external_allowed, folder_to_show, settle_script};
pub use folders::{FOLDERS_FILE, Folders};
pub use menus::{Command, Effect, Entry, MenuSpec, Platform, effect, menus, shortcut};
pub use opened::{OPENED_SCRIPT, Opened, launch_files};
pub use scheme::{CookieJar, Handler, SCHEME_URL, cookie_file, data_dir, data_dir_here, followable, scheme, streams, to_host};

/// This crate's version, which `fsr package` installs `fsr-desktop` at.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What the window could not do, with the reason.
#[derive(Debug, Clone, thiserror::Error)]
#[error("{0}")]
pub struct Error(pub String);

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

enum Shown {
  Open(String),
  Title(String),
  Menu(muda::MenuId),
  Bridge(String),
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

  let shown = WindowBuilder::new().with_title(name).with_inner_size(LogicalSize::new(1280.0, 800.0)).build(&event_loop).map_err(|e| failed("window", &e))?;
  let titles = event_loop.create_proxy();
  let bridged = event_loop.create_proxy();
  let builder = WebViewBuilder::new()
    .with_back_forward_navigation_gestures(true)
    .with_document_title_changed_handler(move |page| {
      let _ = titles.send_event(Shown::Title(page));
    })
    .with_initialization_script(BRIDGE_SCRIPT)
    .with_ipc_handler(move |message| {
      let _ = bridged.send_event(Shown::Bridge(message.into_body()));
    });
  let builder = match scheme {
    Some(handler) => builder
      .with_asynchronous_custom_protocol("app".to_owned(), move |_, request, responder| {
        handler(request, Box::new(move |response| responder.respond(response)));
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
  let menus = menus::Menus::install(name, event_loop.create_proxy(), &shown).map_err(E::from)?;
  let mut opened = Opened::default();
  let folders = Folders::here(name);
  opened.push(files);

  let mut closed = false;
  event_loop.run_return(|event, _, flow| {
    *flow = ControlFlow::Wait;
    match event {
      Event::Opened { urls } => {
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
      Event::UserEvent(Shown::Menu(id)) => match menus.command(&id).map(effect) {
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
        None => {}
      },
      Event::UserEvent(Shown::Bridge(body)) => {
        let (id, result) = match bridge_call(&body) {
          Ok(call) => (Some(call.id), bridge::answer(call.method, &mut opened, folders.as_ref())),
          Err((id, why)) => (id, Err(why)),
        };
        if let Some(id) = id {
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
