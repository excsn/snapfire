//! The menu bar and the commands the window answers itself.

use parking_lot::Mutex;
use tao::event_loop::EventLoopProxy;

use crate::{Error, Shown};

/// A menu item the window answers itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
  Back,
  Forward,
  Reload,
  Quit,
}

impl Command {
  pub const ALL: [Command; 4] = [Command::Back, Command::Forward, Command::Reload, Command::Quit];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
  MacOs,
  Windows,
  Linux,
}

impl Platform {
  pub const CURRENT: Platform = if cfg!(target_os = "macos") {
    Platform::MacOs
  } else if cfg!(target_os = "windows") {
    Platform::Windows
  } else {
    Platform::Linux
  };
}

/// What answering a command does to the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
  Script(&'static str),
  Reload,
  Close,
}

/// Quit closes the window as its close button does, so the work's stop runs.
pub fn effect(command: Command) -> Effect {
  match command {
    Command::Back => Effect::Script("history.back()"),
    Command::Forward => Effect::Script("history.forward()"),
    Command::Reload => Effect::Reload,
    Command::Quit => Effect::Close,
  }
}

/// The shortcut `command` carries on `platform`, in muda's accelerator
/// syntax. Windows' Quit has none, since Alt+F4 is the window manager's.
pub fn shortcut(command: Command, platform: Platform) -> Option<&'static str> {
  match (platform, command) {
    (Platform::MacOs, Command::Back) => Some("Cmd+["),
    (Platform::MacOs, Command::Forward) => Some("Cmd+]"),
    (Platform::MacOs, Command::Reload) => Some("Cmd+R"),
    (Platform::MacOs, Command::Quit) => Some("Cmd+Q"),
    (_, Command::Back) => Some("Alt+ArrowLeft"),
    (_, Command::Forward) => Some("Alt+ArrowRight"),
    (_, Command::Reload) => Some("Ctrl+R"),
    (Platform::Windows, Command::Quit) => None,
    (Platform::Linux, Command::Quit) => Some("Ctrl+Q"),
  }
}

fn label(command: Command, platform: Platform, name: &str) -> String {
  match (command, platform) {
    (Command::Back, _) => "Back".to_owned(),
    (Command::Forward, _) => "Forward".to_owned(),
    (Command::Reload, _) => "Reload".to_owned(),
    (Command::Quit, Platform::MacOs) => format!("Quit {name}"),
    (Command::Quit, Platform::Windows) => "Exit".to_owned(),
    (Command::Quit, Platform::Linux) => "Quit".to_owned(),
  }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuSpec {
  pub title: String,
  pub entries: Vec<Entry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
  Command(Command),
  /// The system's About panel, which shows the app's name, version and the
  /// `Credits.html` or `Credits.rtf` in its `Contents/Resources`.
  About,
  Undo,
  Redo,
  Cut,
  Copy,
  Paste,
  SelectAll,
  Separator,
}

/// The menu bar on `platform`: the application's own menu first on macOS,
/// with About above Quit, File first elsewhere, then Edit and History.
pub fn menus(platform: Platform, name: &str) -> Vec<MenuSpec> {
  let first = match platform {
    Platform::MacOs => MenuSpec { title: name.to_owned(), entries: vec![Entry::About, Entry::Separator, Entry::Command(Command::Quit)] },
    Platform::Windows | Platform::Linux => MenuSpec { title: "File".to_owned(), entries: vec![Entry::Command(Command::Quit)] },
  };
  vec![
    first,
    MenuSpec { title: "Edit".to_owned(), entries: vec![Entry::Undo, Entry::Redo, Entry::Separator, Entry::Cut, Entry::Copy, Entry::Paste, Entry::SelectAll] },
    MenuSpec { title: "History".to_owned(), entries: vec![Entry::Command(Command::Back), Entry::Command(Command::Forward), Entry::Separator, Entry::Command(Command::Reload)] },
  ]
}

pub(crate) struct Menus {
  _bar: muda::Menu,
  commands: Vec<(muda::MenuId, Command)>,
}

impl Menus {
  pub(crate) fn install(name: &str, proxy: EventLoopProxy<Shown>, window: &tao::window::Window) -> Result<Self, Error> {
    use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
    let failed = |e: muda::Error| Error(format!("desktop: menu: {e}"));
    let platform = Platform::CURRENT;
    let bar = Menu::new();
    let mut commands = Vec::new();
    for spec in menus(platform, name) {
      let submenu = Submenu::new(&spec.title, true);
      for entry in spec.entries {
        let added = match entry {
          Entry::Command(command) => {
            let item = MenuItem::new(label(command, platform, name), true, shortcut(command, platform).and_then(|keys| keys.parse().ok()));
            commands.push((item.id().clone(), command));
            submenu.append(&item)
          }
          Entry::About => submenu.append(&PredefinedMenuItem::about(Some(&format!("About {name}")), None)),
          Entry::Undo => submenu.append(&PredefinedMenuItem::undo(None)),
          Entry::Redo => submenu.append(&PredefinedMenuItem::redo(None)),
          Entry::Cut => submenu.append(&PredefinedMenuItem::cut(None)),
          Entry::Copy => submenu.append(&PredefinedMenuItem::copy(None)),
          Entry::Paste => submenu.append(&PredefinedMenuItem::paste(None)),
          Entry::SelectAll => submenu.append(&PredefinedMenuItem::select_all(None)),
          Entry::Separator => submenu.append(&PredefinedMenuItem::separator()),
        };
        added.map_err(failed)?;
      }
      bar.append(&submenu).map_err(failed)?;
    }
    attach(&bar, window)?;
    let proxy = Mutex::new(proxy);
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
      let _ = proxy.lock().send_event(Shown::Menu(event.id));
    }));
    Ok(Self { _bar: bar, commands })
  }

  pub(crate) fn command(&self, id: &muda::MenuId) -> Option<Command> {
    self.commands.iter().find(|(held, _)| held == id).map(|(_, command)| *command)
  }
}

#[cfg(target_os = "macos")]
fn attach(bar: &muda::Menu, _window: &tao::window::Window) -> Result<(), Error> {
  bar.init_for_nsapp();
  Ok(())
}

/// Not compiled on this project's machines yet.
#[cfg(target_os = "windows")]
fn attach(bar: &muda::Menu, window: &tao::window::Window) -> Result<(), Error> {
  use tao::platform::windows::WindowExtWindows;
  unsafe { bar.init_for_hwnd(window.hwnd() as _) }.map_err(|e| Error(format!("desktop: menu: {e}")))
}

/// Not compiled on this project's machines yet.
#[cfg(target_os = "linux")]
fn attach(bar: &muda::Menu, window: &tao::window::Window) -> Result<(), Error> {
  use tao::platform::unix::WindowExtUnix;
  bar.init_for_gtk_window(window.gtk_window(), window.default_vbox()).map_err(|e| Error(format!("desktop: menu: {e}")))
}
