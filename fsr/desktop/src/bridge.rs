//! `window.__sfDesktop`: what the page asks the process for and how the
//! answer reaches it.

use std::path::{Path, PathBuf};

use crate::Opened;

/// `window.__sfDesktop` in a desktop window, installed before the page's own
/// scripts: `call` posts `{ id, method, args }` over wry's IPC channel and
/// answers with a promise that `settle` resolves when the process replies.
/// `onOpenFiles` takes the files the system opened with the application, at
/// once and again whenever `opened` says more arrived. `onMenu` hears the id
/// of each of the page's own menu items clicked, which `menu` delivers.
pub const BRIDGE_SCRIPT: &str = r#"(()=>{if(window.__sfDesktop)return;let next=0;const waiting=new Map();const listeners=new Set();const clicks=new Set();const call=(method,args)=>{const id=++next;return new Promise((resolve,reject)=>{waiting.set(id,{resolve,reject});window.ipc.postMessage(JSON.stringify({id,method,args:args??{}}));});};const take=()=>call("takeOpenedFiles").then(paths=>{if(paths&&paths.length)for(const listener of listeners)listener(paths);});window.__sfDesktop={call,settle(id,ok,value){const held=waiting.get(id);if(!held)return;waiting.delete(id);ok?held.resolve(value):held.reject(new Error(value));},onOpenFiles(listener){listeners.add(listener);take();return()=>{listeners.delete(listener);};},opened(){if(listeners.size)take();},onMenu(listener){clicks.add(listener);return()=>{clicks.delete(listener);};},menu(id){for(const listener of clicks)listener(id);}};})();"#;

/// The script that hands a click on the page's menu item `id` to its listeners.
pub fn menu_script(id: &str) -> String {
  let id = serde_json::to_string(id).unwrap_or_else(|_| "\"\"".to_owned()).replace('<', "\\u003c");
  format!("window.__sfDesktop&&window.__sfDesktop.menu({id})")
}

/// A menu the page adds to the menu bar, between the application's menu and
/// Edit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppMenu {
  pub title: String,
  pub items: Vec<AppItem>,
}

/// One entry of a page's menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppItem {
  /// An item whose click reaches the page's `onMenu` listeners as `id`.
  /// `shortcut` is in the menu bar's syntax, such as `CmdOrCtrl+S` or `F1`.
  Action { id: String, label: String, shortcut: Option<String>, enabled: bool },
  Separator,
  Submenu { label: String, items: Vec<AppItem> },
}

fn item_of(value: &serde_json::Value) -> Result<AppItem, String> {
  if value.get("separator").and_then(serde_json::Value::as_bool) == Some(true) {
    return Ok(AppItem::Separator);
  }
  let label = text_of(value, "label").ok_or("desktop.setMenus: an item needs a label")?;
  if let Some(items) = value.get("items").and_then(serde_json::Value::as_array) {
    return Ok(AppItem::Submenu { label, items: items.iter().map(item_of).collect::<Result<_, _>>()? });
  }
  let id = text_of(value, "id").ok_or_else(|| format!("desktop.setMenus: the item {label:?} needs an id"))?;
  let enabled = value.get("enabled").and_then(serde_json::Value::as_bool).unwrap_or(true);
  Ok(AppItem::Action { id, label, shortcut: text_of(value, "shortcut"), enabled })
}

fn menus_of(args: &serde_json::Value) -> Result<Vec<AppMenu>, String> {
  let Some(menus) = args.get("menus").and_then(serde_json::Value::as_array) else { return Err("desktop.setMenus needs a list of menus".to_owned()) };
  menus
    .iter()
    .map(|menu| {
      let title = text_of(menu, "title").ok_or("desktop.setMenus: a menu needs a title")?;
      let items = menu.get("items").and_then(serde_json::Value::as_array).map_or(Ok(Vec::new()), |items| items.iter().map(item_of).collect())?;
      Ok(AppMenu { title, items })
    })
    .collect()
}

/// Refuses a shortcut the menu bar cannot read and an id used by two items,
/// since a click could not then say which one it was.
pub fn check_menus(menus: &[AppMenu]) -> Result<(), String> {
  fn walk<'a>(items: &'a [AppItem], ids: &mut Vec<&'a str>) -> Result<(), String> {
    for item in items {
      match item {
        AppItem::Action { id, shortcut, .. } => {
          if ids.contains(&id.as_str()) {
            return Err(format!("desktop.setMenus: the id {id:?} is used twice"));
          }
          ids.push(id);
          if let Some(keys) = shortcut
            && let Err(e) = keys.parse::<muda::accelerator::Accelerator>()
          {
            return Err(format!("desktop.setMenus: the shortcut {keys:?} of {id:?} cannot be read: {e}"));
          }
        }
        AppItem::Separator => {}
        AppItem::Submenu { items, .. } => walk(items, ids)?,
      }
    }
    Ok(())
  }
  let mut ids = Vec::new();
  for menu in menus {
    walk(&menu.items, &mut ids)?;
  }
  Ok(())
}

/// What the page asks the process for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Method {
  /// The system's open dialog: one file or several, limited to the filters' extensions, by filter name.
  OpenFile { multiple: bool, filters: Vec<(String, Vec<String>)> },
  /// A link opened in the system's browser or mail app.
  OpenExternal { url: String },
  /// The system's folder dialog, titled and starting in `directory` when given. `remember` keeps the chosen folder
  /// readable by later launches; see `Folders`.
  OpenFolder { title: Option<String>, directory: Option<String>, remember: bool },
  /// The folders `openFolder` was asked to remember.
  AllowedFolders,
  /// Stops remembering a folder.
  ForgetFolder { path: String },
  /// The system's save dialog, offering `name` in `directory` when given.
  SaveFile { name: Option<String>, directory: Option<String>, filters: Vec<(String, Vec<String>)> },
  /// The system's file manager opened on the folder holding `path`, or on `path` itself when it is a folder.
  ShowInFolder { path: String },
  /// The files the system opened with the application that no page has taken yet.
  TakeOpenedFiles,
  /// The page's own menus, in place of those it set before.
  SetMenus { menus: Vec<AppMenu> },
}

fn filters_of(args: &serde_json::Value) -> Vec<(String, Vec<String>)> {
  args.get("filters").and_then(serde_json::Value::as_array).map_or_else(Vec::new, |filters| {
    filters
      .iter()
      .filter_map(|filter| {
        let name = filter.get("name")?.as_str()?.to_owned();
        let extensions = filter.get("extensions")?.as_array()?.iter().filter_map(|extension| extension.as_str().map(str::to_owned)).collect();
        Some((name, extensions))
      })
      .collect()
  })
}

fn text_of(args: &serde_json::Value, key: &str) -> Option<String> {
  args.get(key).and_then(serde_json::Value::as_str).map(str::to_owned)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
  pub id: u64,
  pub method: Method,
}

/// One message the page posted. A refusal carries the call's id when it had
/// one, so the caller's promise is still settled.
pub fn bridge_call(body: &str) -> Result<Call, (Option<u64>, String)> {
  let message: serde_json::Value = serde_json::from_str(body).map_err(|e| (None, format!("desktop: a bridge message that is not JSON: {e}")))?;
  let Some(id) = message.get("id").and_then(serde_json::Value::as_u64) else { return Err((None, "desktop: a bridge message with no id".to_owned())) };
  let args = message.get("args").cloned().unwrap_or(serde_json::Value::Null);
  let method = match message.get("method").and_then(serde_json::Value::as_str) {
    Some("openFile") => {
      let multiple = args.get("multiple").and_then(serde_json::Value::as_bool).unwrap_or(false);
      Method::OpenFile { multiple, filters: filters_of(&args) }
    }
    Some("openFolder") => Method::OpenFolder { title: text_of(&args, "title"), directory: text_of(&args, "directory"), remember: args.get("remember").and_then(serde_json::Value::as_bool).unwrap_or(false) },
    Some("allowedFolders") => Method::AllowedFolders,
    Some("forgetFolder") => match text_of(&args, "path") {
      Some(path) => Method::ForgetFolder { path },
      None => return Err((Some(id), "desktop.forgetFolder needs a path".to_owned())),
    },
    Some("saveFile") => Method::SaveFile { name: text_of(&args, "name"), directory: text_of(&args, "directory"), filters: filters_of(&args) },
    Some("showInFolder") => match text_of(&args, "path") {
      Some(path) => Method::ShowInFolder { path },
      None => return Err((Some(id), "desktop.showInFolder needs a path".to_owned())),
    },
    Some("openExternal") => match args.get("url").and_then(serde_json::Value::as_str) {
      Some(url) => Method::OpenExternal { url: url.to_owned() },
      None => return Err((Some(id), "desktop.openExternal needs a url".to_owned())),
    },
    Some("takeOpenedFiles") => Method::TakeOpenedFiles,
    Some("setMenus") => Method::SetMenus { menus: menus_of(&args).map_err(|why| (Some(id), why))? },
    other => return Err((Some(id), format!("desktop: `{}` is not a bridge method", other.unwrap_or_default()))),
  };
  Ok(Call { id, method })
}

/// Whether `openExternal` hands `url` to the system: an `http`, `https` or
/// `mailto` link with something after its scheme.
pub fn external_allowed(url: &str) -> bool {
  let Some((scheme, rest)) = url.split_once(':') else { return false };
  matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https" | "mailto") && !rest.trim_start_matches('/').is_empty()
}

/// The script that settles call `id` with `result` in the page.
pub fn settle_script(id: u64, result: &Result<serde_json::Value, String>) -> String {
  let (ok, value) = match result {
    Ok(value) => (true, value.clone()),
    Err(why) => (false, serde_json::Value::String(why.clone())),
  };
  let value = serde_json::to_string(&value).unwrap_or_else(|_| "null".to_owned()).replace('<', "\\u003c");
  format!("window.__sfDesktop.settle({id},{ok},{value})")
}

/// Answers a call on the main thread, which the open dialog needs on macOS.
pub(crate) fn answer(method: Method, opened: &mut Opened, folders: Option<&crate::Folders>, menus: &mut crate::menus::Menus) -> Result<serde_json::Value, String> {
  let kept = || folders.ok_or_else(|| "desktop: no data directory to keep folders in".to_owned());
  match method {
    Method::OpenFile { multiple, filters } => {
      let mut dialog = rfd::FileDialog::new();
      for (name, extensions) in &filters {
        dialog = dialog.add_filter(name, extensions);
      }
      let picked = if multiple { dialog.pick_files() } else { dialog.pick_file().map(|path| vec![path]) };
      Ok(picked.map_or(serde_json::Value::Null, |paths| serde_json::Value::from(paths.iter().map(|path| path.display().to_string()).collect::<Vec<_>>())))
    }
    Method::OpenExternal { url } => {
      if !external_allowed(&url) {
        return Err(format!("desktop.openExternal opens http, https and mailto links, not `{url}`"));
      }
      open::that_detached(&url).map_err(|e| format!("desktop.openExternal: {e}"))?;
      Ok(serde_json::Value::Null)
    }
    Method::OpenFolder { title, directory, remember } => {
      let mut dialog = rfd::FileDialog::new();
      if let Some(title) = title {
        dialog = dialog.set_title(title);
      }
      if let Some(directory) = directory {
        dialog = dialog.set_directory(directory);
      }
      let Some(path) = dialog.pick_folder() else { return Ok(serde_json::Value::Null) };
      if remember {
        kept()?.remember(&path).map_err(|e| e.0)?;
      }
      Ok(serde_json::Value::from(path.display().to_string()))
    }
    Method::AllowedFolders => Ok(serde_json::Value::from(kept()?.paths().iter().map(|p| p.display().to_string()).collect::<Vec<_>>())),
    Method::ForgetFolder { path } => kept()?.forget(Path::new(&path)).map(serde_json::Value::from).map_err(|e| e.0),
    Method::SaveFile { name, directory, filters } => {
      let mut dialog = rfd::FileDialog::new();
      for (label, extensions) in &filters {
        dialog = dialog.add_filter(label, extensions);
      }
      if let Some(name) = name {
        dialog = dialog.set_file_name(name);
      }
      if let Some(directory) = directory {
        dialog = dialog.set_directory(directory);
      }
      Ok(dialog.save_file().map_or(serde_json::Value::Null, |path| serde_json::Value::from(path.display().to_string())))
    }
    Method::ShowInFolder { path } => {
      let folder = folder_to_show(Path::new(&path)).ok_or_else(|| format!("desktop.showInFolder: `{path}` does not exist"))?;
      open::that_detached(&folder).map_err(|e| format!("desktop.showInFolder: {e}"))?;
      Ok(serde_json::Value::Null)
    }
    Method::TakeOpenedFiles => Ok(serde_json::Value::from(opened.take())),
    Method::SetMenus { menus: wanted } => {
      check_menus(&wanted)?;
      menus.set_app(&wanted).map_err(|e| e.0)?;
      Ok(serde_json::Value::Null)
    }
  }
}

/// The folder `showInFolder` opens for `path`: the path itself when it is a
/// folder, the folder holding it when it is a file, `None` when it does not
/// exist.
pub fn folder_to_show(path: &Path) -> Option<PathBuf> {
  if path.is_dir() {
    return Some(path.to_path_buf());
  }
  path.is_file().then(|| path.parent().map(Path::to_path_buf)).flatten()
}
