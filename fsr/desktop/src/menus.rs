//! The menu bar and the commands the window answers itself.

use parking_lot::Mutex;
use tao::event_loop::EventLoopProxy;

use crate::{AppItem, AppMenu, Error, Shown};

/// A menu item the window answers itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Command {
  Back,
  Forward,
  Reload,
  Quit,
  /// Shows how an AI client starts the app's `#[tool]` tools.
  Agents,
  /// Opens the app's help book, which `[desktop] help` packages.
  Help,
}

impl Command {
  pub const ALL: &[Command] = &[Command::Back, Command::Forward, Command::Reload, Command::Quit, Command::Agents, Command::Help];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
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
#[non_exhaustive]
pub enum Effect {
  Script(&'static str),
  Reload,
  Close,
  /// The panel with the AI client setup.
  Agents,
  /// The system's help viewer on the app's help book.
  Help,
}

/// Quit closes the window as its close button does, so the work's stop runs.
pub fn effect(command: Command) -> Effect {
  match command {
    Command::Back => Effect::Script("history.back()"),
    Command::Forward => Effect::Script("history.forward()"),
    Command::Reload => Effect::Reload,
    Command::Quit => Effect::Close,
    Command::Agents => Effect::Agents,
    Command::Help => Effect::Help,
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
    (_, Command::Agents) => None,
    (Platform::MacOs, Command::Help) => Some("Cmd+Shift+Slash"),
    (_, Command::Help) => Some("F1"),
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
    (Command::Agents, _) => "Use with AI Agents…".to_owned(),
    (Command::Help, _) => format!("{name} Help"),
  }
}

/// A standard menu item, placed by the page wherever it wants it. The window
/// answers each one itself as a system item or one of the window's commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Standard {
  About,
  /// The AI client setup panel. It is left out of an app with no tools.
  Agents,
  Quit,
  Undo,
  Redo,
  Cut,
  Copy,
  Paste,
  SelectAll,
  Back,
  Forward,
  Reload,
  Minimize,
  Zoom,
  Fullscreen,
  Hide,
  HideOthers,
  ShowAll,
  BringAllToFront,
  CloseWindow,
  Services,
  /// The app's help book.
  Help,
}

impl Standard {
  pub const ALL: &[Standard] = &[
    Standard::About,
    Standard::Agents,
    Standard::Quit,
    Standard::Undo,
    Standard::Redo,
    Standard::Cut,
    Standard::Copy,
    Standard::Paste,
    Standard::SelectAll,
    Standard::Back,
    Standard::Forward,
    Standard::Reload,
    Standard::Minimize,
    Standard::Zoom,
    Standard::Fullscreen,
    Standard::Hide,
    Standard::HideOthers,
    Standard::ShowAll,
    Standard::BringAllToFront,
    Standard::CloseWindow,
    Standard::Services,
    Standard::Help,
  ];

  /// The `role` the page names it by.
  pub fn name(self) -> &'static str {
    match self {
      Standard::About => "about",
      Standard::Agents => "agents",
      Standard::Quit => "quit",
      Standard::Undo => "undo",
      Standard::Redo => "redo",
      Standard::Cut => "cut",
      Standard::Copy => "copy",
      Standard::Paste => "paste",
      Standard::SelectAll => "selectAll",
      Standard::Back => "back",
      Standard::Forward => "forward",
      Standard::Reload => "reload",
      Standard::Minimize => "minimize",
      Standard::Zoom => "zoom",
      Standard::Fullscreen => "fullscreen",
      Standard::Hide => "hide",
      Standard::HideOthers => "hideOthers",
      Standard::ShowAll => "showAll",
      Standard::BringAllToFront => "bringAllToFront",
      Standard::CloseWindow => "closeWindow",
      Standard::Services => "services",
      Standard::Help => "help",
    }
  }

  pub fn named(name: &str) -> Option<Standard> {
    Standard::ALL.iter().copied().find(|standard| standard.name() == name)
  }

  /// The window's own command behind it, for the items that are not system items.
  pub fn command(self) -> Option<Command> {
    match self {
      Standard::Agents => Some(Command::Agents),
      Standard::Quit => Some(Command::Quit),
      Standard::Back => Some(Command::Back),
      Standard::Forward => Some(Command::Forward),
      Standard::Reload => Some(Command::Reload),
      Standard::Help => Some(Command::Help),
      _ => None,
    }
  }
}

/// What macOS treats a menu as: Help gets the system's search field and
/// Window lists the open windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum MenuRole {
  Help,
  Window,
}

impl MenuRole {
  pub fn name(self) -> &'static str {
    match self {
      MenuRole::Help => "help",
      MenuRole::Window => "window",
    }
  }

  pub fn named(name: &str) -> Option<MenuRole> {
    [MenuRole::Help, MenuRole::Window].into_iter().find(|role| role.name() == name)
  }
}

/// The bar the window shows until the page sets its own: the application's
/// own menu first on macOS, with About above Quit, File first elsewhere, then
/// Edit and History. An app with `tools` offers their AI client setup under
/// About on macOS. A page reads it with `defaultMenus` to build on it.
pub fn menus(platform: Platform, name: &str, tools: bool) -> Vec<AppMenu> {
  use AppItem::{Separator, Standard as S};
  let first = match platform {
    Platform::MacOs => {
      let mut items = vec![S(Standard::About)];
      if tools {
        items.push(S(Standard::Agents));
      }
      items.extend([Separator, S(Standard::Quit)]);
      AppMenu { title: name.to_owned(), role: None, items }
    }
    Platform::Windows | Platform::Linux => AppMenu { title: "File".to_owned(), role: None, items: vec![S(Standard::Quit)] },
  };
  vec![
    first,
    AppMenu {
      title: "Edit".to_owned(),
      role: None,
      items: vec![S(Standard::Undo), S(Standard::Redo), Separator, S(Standard::Cut), S(Standard::Copy), S(Standard::Paste), S(Standard::SelectAll)],
    },
    AppMenu { title: "History".to_owned(), role: None, items: vec![S(Standard::Back), S(Standard::Forward), Separator, S(Standard::Reload)] },
  ]
}

/// The bar the window shows for the page's `page` menus: exactly those in
/// their order. A page that set none gets the default. The AI client setup
/// is left out of an app without `tools`.
pub fn bar(platform: Platform, name: &str, tools: bool, page: &[AppMenu]) -> Vec<AppMenu> {
  if page.is_empty() {
    return menus(platform, name, tools);
  }
  fn keep(items: &[AppItem], tools: bool) -> Vec<AppItem> {
    items
      .iter()
      .filter(|item| tools || **item != AppItem::Standard(Standard::Agents))
      .map(|item| match item {
        AppItem::Submenu { label, items } => AppItem::Submenu { label: label.clone(), items: keep(items, tools) },
        other => other.clone(),
      })
      .collect()
  }
  page.iter().map(|menu| AppMenu { title: menu.title.clone(), role: menu.role, items: keep(&menu.items, tools) }).collect()
}

pub(crate) struct Menus {
  bar: muda::Menu,
  name: String,
  tools: bool,
  shown: Vec<muda::Submenu>,
  commands: Vec<(muda::MenuId, Command)>,
  /// The page's id for each of its own items.
  app_items: Vec<(muda::MenuId, String)>,
}

impl Menus {
  pub(crate) fn install(name: &str, tools: bool, proxy: EventLoopProxy<Shown>, window: &tao::window::Window) -> Result<Self, Error> {
    use muda::{Menu, MenuEvent};
    let mut menus = Self { bar: Menu::new(), name: name.to_owned(), tools, shown: Vec::new(), commands: Vec::new(), app_items: Vec::new() };
    menus.set_bar(&[])?;
    attach(&menus.bar, window)?;
    let proxy = Mutex::new(proxy);
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
      let _ = proxy.lock().send_event(Shown::Menu(event.id));
    })));
    Ok(menus)
  }

  pub(crate) fn command(&self, id: &muda::MenuId) -> Option<Command> {
    self.commands.iter().find(|(held, _)| held == id).map(|(_, command)| *command)
  }

  /// The page's id for a click on one of its own items.
  pub(crate) fn app_item(&self, id: &muda::MenuId) -> Option<&str> {
    self.app_items.iter().find(|(held, _)| held == id).map(|(_, page)| page.as_str())
  }

  /// The bar this window shows when the page sets none.
  pub(crate) fn default_bar(&self) -> Vec<AppMenu> {
    menus(Platform::CURRENT, &self.name, self.tools)
  }

  /// Replaces the whole bar with `bar(page)`.
  pub(crate) fn set_bar(&mut self, page: &[AppMenu]) -> Result<(), Error> {
    use muda::Submenu;
    let failed = |e: muda::Error| Error(format!("desktop: menu: {e}"));
    let platform = Platform::CURRENT;
    for old in self.shown.drain(..) {
      self.bar.remove(&old).map_err(failed)?;
    }
    self.commands.clear();
    self.app_items.clear();
    for menu in bar(platform, &self.name, self.tools, page) {
      let submenu = Submenu::new(&menu.title, true);
      fill(&submenu, &menu.items, platform, &self.name, &mut self.commands, &mut self.app_items).map_err(failed)?;
      self.bar.append(&submenu).map_err(failed)?;
      #[cfg(target_os = "macos")]
      match menu.role {
        Some(MenuRole::Help) => submenu.set_as_help_menu_for_nsapp(),
        Some(MenuRole::Window) => submenu.set_as_windows_menu_for_nsapp(),
        None => {}
      }
      self.shown.push(submenu);
    }
    Ok(())
  }
}

fn fill(submenu: &muda::Submenu, items: &[AppItem], platform: Platform, name: &str, commands: &mut Vec<(muda::MenuId, Command)>, ids: &mut Vec<(muda::MenuId, String)>) -> Result<(), muda::Error> {
  use muda::{MenuItem, PredefinedMenuItem, Submenu};
  for item in items {
    match item {
      AppItem::Action { id, label, shortcut, enabled } => {
        let made = MenuItem::new(label, *enabled, shortcut.as_deref().and_then(|keys| keys.parse().ok()));
        ids.push((made.id().clone(), id.clone()));
        submenu.append(&made)?;
      }
      AppItem::Separator => submenu.append(&PredefinedMenuItem::separator())?,
      AppItem::Submenu { label, items } => {
        let nested = Submenu::new(label, true);
        fill(&nested, items, platform, name, commands, ids)?;
        submenu.append(&nested)?;
      }
      AppItem::Standard(standard) => {
        if let Some(command) = standard.command() {
          let made = MenuItem::new(label(command, platform, name), true, shortcut(command, platform).and_then(|keys| keys.parse().ok()));
          commands.push((made.id().clone(), command));
          submenu.append(&made)?;
        } else if let Some(made) = system_item(*standard, name) {
          submenu.append(&made)?;
        }
      }
    }
  }
  Ok(())
}

/// The system's own item for `standard`, none for the window's commands.
fn system_item(standard: Standard, name: &str) -> Option<muda::PredefinedMenuItem> {
  use muda::PredefinedMenuItem as P;
  Some(match standard {
    Standard::About => P::about(Some(&format!("About {name}")), None),
    Standard::Undo => P::undo(None),
    Standard::Redo => P::redo(None),
    Standard::Cut => P::cut(None),
    Standard::Copy => P::copy(None),
    Standard::Paste => P::paste(None),
    Standard::SelectAll => P::select_all(None),
    Standard::Minimize => P::minimize(None),
    Standard::Zoom => P::maximize(Some("Zoom")),
    Standard::Fullscreen => P::fullscreen(None),
    Standard::Hide => P::hide(Some(&format!("Hide {name}"))),
    Standard::HideOthers => P::hide_others(None),
    Standard::ShowAll => P::show_all(None),
    Standard::BringAllToFront => P::bring_all_to_front(None),
    Standard::CloseWindow => P::close_window(None),
    Standard::Services => P::services(None),
    Standard::Agents | Standard::Quit | Standard::Back | Standard::Forward | Standard::Reload | Standard::Help => return None,
  })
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
