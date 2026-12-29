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
pub const BRIDGE_SCRIPT: &str = r#"(()=>{if(window.__sfDesktop)return;let next=0;const waiting=new Map();const listeners=new Set();const clicks=new Set();const waits=new Set();let notice=null;const shown=event=>{if(notice){notice.remove();notice=null;}if(!event.waiting||waits.size||!document.body)return;const made=document.createElement("div");made.setAttribute("role","status");made.textContent="Waiting for access to \""+event.folders[0]+"\""+(event.folders.length>1?" and "+(event.folders.length-1)+" more":"");const s=made.style;s.position="fixed";s.left="50%";s.bottom="24px";s.transform="translateX(-50%)";s.zIndex="2147483647";s.maxWidth="80vw";s.padding="8px 14px";s.borderRadius="8px";s.background="rgba(28,28,30,0.92)";s.color="white";s.font="13px/1.4 system-ui,-apple-system,sans-serif";s.boxShadow="0 4px 16px rgba(0,0,0,0.3)";s.overflowWrap="anywhere";s.pointerEvents="none";document.body.appendChild(made);notice=made;};const call=(method,args)=>{const id=++next;return new Promise((resolve,reject)=>{waiting.set(id,{resolve,reject});window.ipc.postMessage(JSON.stringify({id,method,args:args??{}}));});};const take=()=>call("takeOpenedFiles").then(paths=>{if(paths&&paths.length)for(const listener of listeners)listener(paths);});window.__sfDesktop={call,settle(id,ok,value){const held=waiting.get(id);if(!held)return;waiting.delete(id);ok?held.resolve(value):held.reject(new Error(value));},onOpenFiles(listener){listeners.add(listener);take();return()=>{listeners.delete(listener);};},opened(){if(listeners.size)take();},onMenu(listener){clicks.add(listener);return()=>{clicks.delete(listener);};},menu(id){for(const listener of clicks)listener(id);},onAccessWait(listener){waits.add(listener);return()=>{waits.delete(listener);};},access(wait,token){for(const listener of waits){try{listener(wait);}catch(e){(globalThis.reportError||console.error)(e);}}shown(wait);if(!wait.waiting)return;let told=false;const tell=()=>{if(told)return;told=true;call("accessNoticed",{token}).catch(()=>{});};const frame=globalThis.requestAnimationFrame;if(frame)frame(()=>frame(tell));setTimeout(tell,150);}};})();"#;

/// The script that hands a click on the page's menu item `id` to its listeners.
pub fn menu_script(id: &str) -> String {
  let id = serde_json::to_string(id).unwrap_or_else(|_| "\"\"".to_owned()).replace('<', "\\u003c");
  format!("window.__sfDesktop&&window.__sfDesktop.menu({id})")
}

/// One menu of the bar, in the bar's order. `role` tells macOS which menu is
/// Help and which is Window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppMenu {
  pub title: String,
  pub role: Option<crate::MenuRole>,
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
  /// A standard item, such as About, Quit, Copy or Minimize, which the window answers itself.
  Standard(crate::Standard),
}

fn item_of(value: &serde_json::Value) -> Result<AppItem, String> {
  if value.get("separator").and_then(serde_json::Value::as_bool) == Some(true) {
    return Ok(AppItem::Separator);
  }
  if let Some(role) = text_of(value, "role") {
    return crate::Standard::named(&role).map(AppItem::Standard).ok_or_else(|| format!("desktop.setMenus: no standard item is called {role:?}"));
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
      let role = match text_of(menu, "role") {
        Some(role) => Some(crate::MenuRole::named(&role).ok_or_else(|| format!("desktop.setMenus: no menu role is called {role:?}"))?),
        None => None,
      };
      let items = menu.get("items").and_then(serde_json::Value::as_array).map_or(Ok(Vec::new()), |items| items.iter().map(item_of).collect())?;
      Ok(AppMenu { title, role, items })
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
        AppItem::Separator | AppItem::Standard(_) => {}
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

/// `menus` in the form the page sends to `setMenus`.
pub fn menus_json(menus: &[AppMenu]) -> serde_json::Value {
  fn item_json(entry: &AppItem) -> serde_json::Value {
    match entry {
      AppItem::Action { id, label, shortcut, enabled } => {
        let mut value = serde_json::json!({ "id": id, "label": label, "enabled": enabled });
        if let Some(keys) = shortcut {
          value["shortcut"] = serde_json::Value::from(keys.as_str());
        }
        value
      }
      AppItem::Separator => serde_json::json!({ "separator": true }),
      AppItem::Submenu { label, items } => serde_json::json!({ "label": label, "items": items.iter().map(item_json).collect::<Vec<_>>() }),
      AppItem::Standard(standard) => serde_json::json!({ "role": standard.name() }),
    }
  }
  serde_json::Value::Array(
    menus
      .iter()
      .map(|menu| {
        let mut value = serde_json::json!({ "title": menu.title, "items": menu.items.iter().map(item_json).collect::<Vec<_>>() });
        if let Some(role) = menu.role {
          value["role"] = serde_json::Value::from(role.name());
        }
        value
      })
      .collect(),
  )
}

/// What the page asks the process for.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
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
  /// The whole menu bar, in the page's order. No menus puts back the default bar.
  SetMenus { menus: Vec<AppMenu> },
  /// The default bar, in the form `setMenus` takes, for the page to build on.
  DefaultMenus,
  /// Keeps each of `paths`, a file or a folder this process can read now, readable by later launches. `create` writes an
  /// empty file first where nothing is, for a path the save dialog just returned.
  Remember { paths: Vec<String>, create: bool },
  /// The files `remember` kept.
  RememberedFiles,
  /// Opens the folder dialog for the folders holding whichever of `paths` this process cannot read, with `reason` as its
  /// message, keeps each folder chosen and answers which paths it can read now.
  RequestAccess { paths: Vec<String>, reason: Option<String> },
  /// Whether the app runs in the App Sandbox.
  IsSandboxed,
  /// Puts `text` on the system clipboard.
  CopyText { text: String },
  /// Shows a panel of commands to copy and answers the index of the one copied, `null` when none was.
  ShowCommands(crate::CommandsPanel),
  /// The port an AI client reaches the window's tools on, `null` for an app that has none.
  AgentPort,
  /// Opens or closes that port and keeps the choice for later launches.
  SetAgentPort { on: bool },
  /// The system's share sheet for the files and folders at `paths`. The window answers it once the user has chosen a service or closed the sheet.
  Share { paths: Vec<String> },
  /// The page has had a frame to draw the wait the window told it of under `token`, so the chooser may show.
  AccessNoticed { token: u64 },
  /// Whether this process can use `path` and the folder it would ask for. Asks nothing.
  PathAccess { path: String },
  /// The path to use for `path`: itself when the process can use it, else what the folder the user chooses in the
  /// folder dialog makes of it, `null` when they close the dialog. `reason` is the dialog's message.
  PathWithAccess { path: String, reason: Option<String> },
}

fn panel_of(args: &serde_json::Value) -> Result<crate::CommandsPanel, String> {
  let title = text_of(args, "title").ok_or("desktop.showCommands needs a title")?;
  let commands: Vec<crate::Copyable> = args
    .get("commands")
    .and_then(serde_json::Value::as_array)
    .map(|commands| commands.iter().filter_map(|c| Some(crate::Copyable { label: text_of(c, "label")?, text: text_of(c, "text")? })).collect())
    .unwrap_or_default();
  if commands.is_empty() {
    return Err("desktop.showCommands needs commands, each with a label and a text".to_owned());
  }
  Ok(crate::CommandsPanel { title, text: text_of(args, "text").unwrap_or_default(), commands })
}

fn texts_of(args: &serde_json::Value, key: &str) -> Option<Vec<String>> {
  args.get(key)?.as_array()?.iter().map(|value| value.as_str().map(str::to_owned)).collect()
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
    Some("defaultMenus") => Method::DefaultMenus,
    Some("remember") => match texts_of(&args, "paths") {
      Some(paths) => Method::Remember { paths, create: args.get("create").and_then(serde_json::Value::as_bool).unwrap_or(false) },
      None => return Err((Some(id), "desktop.remember needs paths, a list of strings".to_owned())),
    },
    Some("rememberedFiles") => Method::RememberedFiles,
    Some("isSandboxed") => Method::IsSandboxed,
    Some("copyText") => match text_of(&args, "text") {
      Some(text) => Method::CopyText { text },
      None => return Err((Some(id), "desktop.copyText needs a text".to_owned())),
    },
    Some("showCommands") => Method::ShowCommands(panel_of(&args).map_err(|why| (Some(id), why))?),
    Some("share") => match texts_of(&args, "paths").filter(|paths| !paths.is_empty()) {
      Some(paths) => Method::Share { paths },
      None => return Err((Some(id), "desktop.share needs paths, a list of strings".to_owned())),
    },
    Some("accessNoticed") => match args.get("token").and_then(serde_json::Value::as_u64) {
      Some(token) => Method::AccessNoticed { token },
      None => return Err((Some(id), "desktop.accessNoticed needs the token it was told".to_owned())),
    },
    Some("pathAccess") => match text_of(&args, "path") {
      Some(path) => Method::PathAccess { path },
      None => return Err((Some(id), "desktop.pathAccess needs a path".to_owned())),
    },
    Some("pathWithAccess") => match text_of(&args, "path") {
      Some(path) => Method::PathWithAccess { path, reason: text_of(&args, "reason") },
      None => return Err((Some(id), "desktop.pathWithAccess needs a path".to_owned())),
    },
    Some("agentPort") => Method::AgentPort,
    Some("setAgentPort") => match args.get("on").and_then(serde_json::Value::as_bool) {
      Some(on) => Method::SetAgentPort { on },
      None => return Err((Some(id), "desktop.setAgentPort needs on, true or false".to_owned())),
    },
    Some("requestAccess") => match texts_of(&args, "paths") {
      Some(paths) => Method::RequestAccess { paths, reason: text_of(&args, "reason") },
      None => return Err((Some(id), "desktop.requestAccess needs paths, a list of strings".to_owned())),
    },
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
/// Answers `method` and grants the host's bodies what the answer hands the page: see [`grants_of`].
pub(crate) fn answer(app: &str, method: Method, opened: &mut Opened, folders: Option<&crate::Folders>, menus: &mut crate::menus::Menus, grants: &snapfire_fsr_host::ext::FileGrants) -> Result<serde_json::Value, String> {
  let asked = method.clone();
  let answer = answered(app, method, opened, folders, menus)?;
  let (granted, revoked) = grants_of(&asked, &answer);
  for path in &granted {
    grants.grant(path);
  }
  for path in &revoked {
    grants.revoke(path);
  }
  Ok(answer)
}

/// The paths an answer to `method` lets the host's bodies reach, then the ones it takes back. Every path the person chose in a dialog, the system opened the application with or a remembered list names is granted, and only what the process can read of a `requestAccess`. `forgetFolder` takes its folder back.
pub(crate) fn grants_of(method: &Method, answer: &serde_json::Value) -> (Vec<PathBuf>, Vec<PathBuf>) {
  let listed = |value: &serde_json::Value| -> Vec<PathBuf> {
    match value {
      serde_json::Value::String(path) => vec![PathBuf::from(path)],
      serde_json::Value::Array(items) => items.iter().filter_map(serde_json::Value::as_str).map(PathBuf::from).collect(),
      _ => Vec::new(),
    }
  };
  match method {
    Method::OpenFile { .. } | Method::OpenFolder { .. } | Method::SaveFile { .. } | Method::TakeOpenedFiles | Method::AllowedFolders | Method::RememberedFiles | Method::PathWithAccess { .. } => (listed(answer), Vec::new()),
    Method::Remember { paths, .. } => (paths.iter().map(PathBuf::from).collect(), Vec::new()),
    Method::RequestAccess { .. } => (listed(&answer["granted"]), Vec::new()),
    Method::ForgetFolder { path } => (Vec::new(), vec![PathBuf::from(path)]),
    _ => (Vec::new(), Vec::new()),
  }
}

fn answered(app: &str, method: Method, opened: &mut Opened, folders: Option<&crate::Folders>, menus: &mut crate::menus::Menus) -> Result<serde_json::Value, String> {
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
      menus.set_bar(&wanted).map_err(|e| e.0)?;
      Ok(serde_json::Value::Null)
    }
    Method::DefaultMenus => Ok(menus_json(&menus.default_bar())),
    Method::Remember { paths, create } => {
      let kept = kept()?;
      for path in paths.iter().map(Path::new) {
        if create && !path.exists() {
          std::fs::OpenOptions::new().write(true).create(true).truncate(false).open(path).map_err(|e| format!("desktop.remember: {}: {e}", path.display()))?;
        }
        match path.is_dir() {
          true => kept.remember(path),
          false => kept.remember_file(path),
        }
        .map_err(|e| e.0)?;
      }
      Ok(serde_json::Value::Null)
    }
    Method::IsSandboxed => Ok(serde_json::Value::Bool(crate::sandboxed())),
    Method::CopyText { text } => crate::copy_text(&text).map(|()| serde_json::Value::Null).map_err(|e| e.0),
    Method::ShowCommands(panel) => Ok(crate::show_commands(&panel).map_or(serde_json::Value::Null, serde_json::Value::from)),
    Method::Share { .. } => Err("desktop.share is answered by the window that shows the sheet".to_owned()),
    Method::AccessNoticed { .. } => Ok(serde_json::Value::Null),
    Method::PathAccess { path } => {
      let access = crate::path_access(Path::new(&path), user_home().as_deref());
      Ok(serde_json::json!({ "usable": access.usable, "folder": access.folder.map(|folder| folder.display().to_string()) }))
    }
    Method::PathWithAccess { path, reason } => {
      let pick = |message: &str, at: &Path| rfd::FileDialog::new().set_title(message).set_directory(at).pick_folder();
      let used = crate::path_with_access(app, Path::new(&path), reason.as_deref(), user_home().as_deref(), kept()?, pick)?;
      Ok(used.map_or(serde_json::Value::Null, |used| serde_json::Value::from(used.display().to_string())))
    }
    Method::AgentPort => Ok(crate::port::here().map_or(serde_json::Value::Null, |port| port.state().json())),
    Method::SetAgentPort { on } => match crate::port::here() {
      Some(port) => port.set(on).map(|state| state.json()).map_err(|e| e.0),
      None => Err("desktop.setAgentPort: this app has no AI client port, which `[tools] http` turns on".to_owned()),
    },
    Method::RememberedFiles => Ok(serde_json::Value::from(kept()?.files().iter().map(|p| p.display().to_string()).collect::<Vec<_>>())),
    Method::RequestAccess { paths, reason } => {
      let paths: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
      let missing = crate::sort_paths(&paths).missing;
      if !missing.is_empty() {
        let kept = kept()?;
        for folder in crate::folders_to_ask(&missing, user_home().as_deref()) {
          let title = crate::chooser_message(app, &folder, &missing, reason.as_deref());
          let Some(chosen) = rfd::FileDialog::new().set_title(title).set_directory(&folder).pick_folder() else { continue };
          kept.remember(&chosen).map_err(|e| e.0)?;
        }
      }
      let access = crate::sort_paths(&paths);
      let list = |paths: &[PathBuf]| serde_json::Value::from(paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>());
      Ok(serde_json::json!({ "granted": list(&access.granted), "missing": list(&access.missing), "absent": list(&access.absent) }))
    }
  }
}

/// The user's own home folder. Inside the App Sandbox `HOME` names the app's container under it.
pub(crate) fn user_home() -> Option<PathBuf> {
  let home = std::env::var_os("HOME").map(PathBuf::from)?;
  let text = home.display().to_string();
  Some(match text.find("/Library/Containers/") {
    Some(at) => PathBuf::from(&text[..at]),
    None => home,
  })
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

#[cfg(test)]
mod grant_tests {
  use super::*;

  fn paths(list: &[&str]) -> Vec<PathBuf> {
    list.iter().map(PathBuf::from).collect()
  }

  #[test]
  fn every_path_a_dialog_or_the_system_hands_the_page_is_granted_and_a_forgotten_folder_is_taken_back() {
    let picked = serde_json::json!(["/Users/ada/a.md", "/Users/ada/b.md"]);
    assert_eq!(grants_of(&Method::OpenFile { multiple: true, filters: Vec::new() }, &picked), (paths(&["/Users/ada/a.md", "/Users/ada/b.md"]), Vec::new()));
    assert_eq!(grants_of(&Method::OpenFolder { title: None, directory: None, remember: false }, &serde_json::json!("/Users/ada/Art")), (paths(&["/Users/ada/Art"]), Vec::new()));
    assert_eq!(grants_of(&Method::SaveFile { name: None, directory: None, filters: Vec::new() }, &serde_json::json!("/Users/ada/out.webp")), (paths(&["/Users/ada/out.webp"]), Vec::new()));
    assert_eq!(grants_of(&Method::TakeOpenedFiles, &serde_json::json!(["/Users/ada/opened.md"])), (paths(&["/Users/ada/opened.md"]), Vec::new()));
    assert_eq!(grants_of(&Method::AllowedFolders, &serde_json::json!(["/Users/ada/Kept"])), (paths(&["/Users/ada/Kept"]), Vec::new()));
    assert_eq!(grants_of(&Method::RememberedFiles, &serde_json::json!(["/Users/ada/kept.ftpp"])), (paths(&["/Users/ada/kept.ftpp"]), Vec::new()));
    assert_eq!(grants_of(&Method::Remember { paths: vec!["/Users/ada/r.md".to_owned()], create: false }, &serde_json::Value::Null), (paths(&["/Users/ada/r.md"]), Vec::new()));
    let access = serde_json::json!({ "granted": ["/Users/ada/Art/hero.png"], "missing": ["/Users/ada/Music/x.ogg"], "absent": [] });
    assert_eq!(grants_of(&Method::RequestAccess { paths: Vec::new(), reason: None }, &access), (paths(&["/Users/ada/Art/hero.png"]), Vec::new()), "only what the process can read");
    assert_eq!(grants_of(&Method::ForgetFolder { path: "/Users/ada/Kept".to_owned() }, &serde_json::Value::Bool(true)), (Vec::new(), paths(&["/Users/ada/Kept"])));
  }

  #[test]
  fn a_cancelled_dialog_and_a_call_that_names_no_path_grant_nothing() {
    assert_eq!(grants_of(&Method::OpenFile { multiple: false, filters: Vec::new() }, &serde_json::Value::Null), (Vec::new(), Vec::new()));
    assert_eq!(grants_of(&Method::OpenExternal { url: "https://example.com".to_owned() }, &serde_json::Value::Null), (Vec::new(), Vec::new()));
    assert_eq!(grants_of(&Method::ShowInFolder { path: "/Users/ada/a.md".to_owned() }, &serde_json::Value::Null), (Vec::new(), Vec::new()), "showing a file in Finder is no choice to open it");
  }
}
