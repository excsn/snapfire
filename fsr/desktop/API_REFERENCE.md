# API Reference: snapfire_fsr_desktop

A SnapFire FSR host in a native window over the system webview, with menus, file dialogs and the files the system opens with the app.

## Contents

* [1. Opening a Host](#1-opening-a-host)
  * [Desktop](#desktop)
  * [loader](#loader)
  * [MachineSession](#machinesession)
  * [AgentPort](#agentport)
  * [Folders](#folders)
  * [Access](#access)
* [2. The Window](#2-the-window)
  * [run](#run)
  * [Window](#window)
  * [WindowState](#windowstate)
  * [Menus](#menus)
  * [AppMenu](#appmenu)
  * [CommandsPanel](#commandspanel)
* [3. The Bridge](#3-the-bridge)
  * [BRIDGE_SCRIPT](#bridge_script)
  * [Method](#method)
  * [Opened](#opened)
* [4. The Scheme](#4-the-scheme)
  * [scheme](#scheme)
  * [Handler](#handler)
  * [Pushes](#pushes)
  * [Attended and Relay](#attended-and-relay)
  * [CookieJar](#cookiejar)
  * [Data directory](#data-directory)
* [5. Diagnostics](#5-diagnostics)
  * [run_diagnosed](#run_diagnosed)
  * [Log](#log)
  * [PAGE_SCRIPT](#page_script)
  * [Control channel](#control-channel)
* [6. fsr-desktop](#6-fsr-desktop)
* [7. Errors](#7-errors)
  * [Error](#error)

## 1. Opening a Host

### Desktop

A host in a window of its own, answering `app://localhost` in process with no port, whatever `[desktop] serve` says.

* `pub struct Desktop`, `Debug`, `Clone`.
* `Desktop::from_config(config: &Config) -> Desktop`: the name is `[desktop] name`, else `packaged_name()`, else the project directory's name. Cookies last the run. Under `[desktop] cookies = "disk"` they sit in `cookie_file(name)`. The files are `launch_files` of the process's arguments.
* `Desktop::name(self, name: impl Into<String>) -> Desktop`.
* `Desktop::files(self, files: Vec<PathBuf>) -> Desktop`: the files `onOpenFiles` receives first, in place of the arguments'.
* `Desktop::log(self, log: bool) -> Desktop`: a line per request on standard error.
* `Desktop::app_name(&self) -> &str`.
* On macOS `run_on` registers the Objective-C class `FSRToolCommand`, a subclass of `NSScriptCommand`, over `host.tools()` when the host has tools. A command from the app's `Tools.sdef` runs `tools::script::script_call` on the window's thread and answers its text. A failure sets script error -10000 with its text.
* `unsafe extern "C" fn fsr_intent_call(tool: *const c_char, arguments: *const c_char) -> *mut c_char`, macOS: what the App Intents `fsr package` compiles call. Answers `{"ok": bool, "text": string}` as JSON over the server `run_on` registered. `fsr_intent_free` releases the answer.
* `Desktop::mcp_listen(&self) -> Option<&str>`: `server.listen` when `[tools] http` is on, else `None`. `run_on` then binds it before the window opens, with `Host::serve_mcp_listener` answering `/__fsr/mcp` alone. A failed bind is the `Error` `run_on` returns.
* `Desktop::run(self, host: Arc<Host>) -> Result<(), Error>`: opens the window on the calling thread and returns when it closes. The host's requests run on a multi-threaded runtime `run` builds.
* `Desktop::run_on(self, host: Arc<Host>, runtime: tokio::runtime::Handle) -> Result<(), Error>`: the same, with the host's requests on `runtime`.
* On macOS the calling thread must be the main thread.

### loader

* `loader(dev: impl AsRef<Path>) -> Result<Loader, Error>`: `Loader::packaged_or(dev)`. Inside a macOS app it adds `machine_session(data_dir_here(packaged_name()))`'s file as an extra configuration file, so `session.key` and `tools.token` are the machine's own. It also restores the kept `Folders`.
* `packaged_name() -> Option<String>`: the stem of the `.app` this process runs from, when `packaged_tree` finds its tree.

### MachineSession

* `pub struct MachineSession { pub file: PathBuf, pub key: String, pub mcp_token: String }`, `#[non_exhaustive]`.
* `machine_session(dir: &Path) -> Result<MachineSession, Error>`: the session key and the MCP token in `dir/session.toml`, as `[session] key` and `[tools] token`. When either is missing the file is written again, mode `0600` on Unix, with a fresh value of 32 random bytes in hex for each one it lacked and the one it held kept.

### AgentPort

* `pub struct AgentPort`: where `[tools] http` answers `/__fsr/mcp` while the window is open. `Desktop::run_on` starts one for an app that sets it.
* `AgentPort::new(listen: impl Into<String>, token: impl Into<String>, kept: Option<PathBuf>) -> Self`: the port at `listen` taking `token`. `kept` is the file that remembers a closed port.
* `PORT_FILE`: `agent-port.toml`, the file `Desktop` keeps in the app's data directory. It holds `on = false` for a closed port.
* `wanted(&self) -> bool`: `true` until the person closes the port.
* `start(&self, host: Arc<Host>, runtime: tokio::runtime::Handle) -> Result<(), Error>`: serves the host's tools when the port is wanted and keeps both for `set`.
* `set(&self, on: bool) -> Result<PortState, Error>`: opens or closes the port and writes the choice. Closing returns once nothing listens. It blocks on the runtime, so call it from a thread outside it.
* `state(&self) -> PortState`.
* `pub struct PortState { pub url: String, pub token: String, pub on: bool }`: `url` names the bound address while the port is open and `listen` while it is closed. `json(&self)` is the form the page's `agentPort` answers.

### Folders

The folders and files the user chose to keep. On macOS each is a security-scoped bookmark, so an app in the App Sandbox reads it again on a later launch and so does its binary when an AI client starts it. Elsewhere the path itself is kept.

* `pub struct Folders`, `Debug`, `Clone`.
* `FOLDERS_FILE: &str = "folders.json"`: the file under the data directory, mode `0600` on Unix.
* `Folders::at(dir: &Path) -> Folders`. `Folders::here(name: &str) -> Option<Folders>`: under `data_dir_here(name)`.
* `Folders::remember(&self, folder: &Path) -> Result<(), Error>`: keeps `folder`, replacing its bookmark when it was kept. Not a folder is `Error`.
* `Folders::remember_file(&self, file: &Path) -> Result<(), Error>`: keeps one file the same way. A folder or a missing path is `Error`.
* `Folders::forget(&self, path: &Path) -> Result<bool, Error>`: stops keeping a folder or a file; `false` when it was not kept.
* `Folders::paths(&self) -> Vec<PathBuf>`: the kept folders, in the order they were chosen.
* `Folders::files(&self) -> Vec<PathBuf>`: the kept files, in the order they were chosen.
* `Folders::restore(&self) -> Vec<PathBuf>`: resolves each bookmark, folders and files in the order kept. Access to each starts for the life of the process. One that no longer resolves is dropped from the file. A stale bookmark is made again under the new path.
* `loader` calls `restore` inside a macOS app before anything reads the configuration. It also registers `restore` with `snapfire_fsr_host::tools::on_denied`, so a tool refused a path restores again before the refusal. In the App Sandbox it registers `reached` with `snapfire_fsr_host::tools::reaches`, which offers an AI client the `folders` tool. It registers how the user is asked with `snapfire_fsr_host::tools::asks`, which offers `folders_request`.

### Access

Which of a list of paths this process can read. The folders to ask the user for so it reads the rest.

* `pub struct Access { pub granted: Vec<PathBuf>, pub missing: Vec<PathBuf>, pub absent: Vec<PathBuf> }`, `#[non_exhaustive]`: each list in the order the paths were given. `missing` is refused to the process; `absent` has nothing at the path.
* `sort_paths(paths: &[PathBuf]) -> Access`: by `snapfire_fsr_host::tools::reach` of each path.
* `folders_to_ask(paths: &[PathBuf], home: Option<&Path>) -> Vec<PathBuf>`: one folder for the paths under each folder of `home`, of a volume or of the root, in the order the paths first name them. Each is the deepest folder holding all of its paths. Home, a volume and the root are never answered, so a path directly in one of them is left out.
* `pub struct PathAccess { pub usable: bool, pub folder: Option<PathBuf> }`. `path_access(path: &Path, home: Option<&Path>) -> PathAccess`: whether the process can use `path` and the folder the user would be asked for, from `snapfire_fsr_host::tools::folder_needed`. `folder` is `None` for a usable path and for a folder that is a whole home, a volume or the root. Nothing is asked.
* `path_in(path: &Path, chosen: &Path) -> PathBuf`: the path to use once the user chose the folder `chosen` for `path`. The path itself when the folder holds it. The same file name inside the folder when it does not.
* `path_with_access(app: &str, path: &Path, reason: Option<&str>, home: Option<&Path>, kept: &Folders, pick: impl Fn(&str, &Path) -> Option<PathBuf>) -> Result<Option<PathBuf>, String>`: the path to use for `path`. A path the process can use is answered as it is and `pick` is not called. For any other, `pick` is handed `chooser_message` and the folder to open at. The folder it answers is kept with `Folders::remember` and the answer is `path_in`. `None` when `pick` answers none. `Err` when the folder is one the user is never asked for.
* `reached(home: Option<&Path>, kept: &Folders) -> Reaches`: what a sandboxed app reaches beyond its container. First come the standard folders under `home` the process can read, of Downloads, Pictures, Music and Movies, which are the ones `[desktop] folders` opened. Then come the folders and the files `kept` still reaches.

### Asking for Folders

The user asked to open folders for the app's tools. The window shows its chooser. A tools process with no window hands its request to the open one through the data directory and opens the application when it is closed.

* `askable(folders: &[PathBuf], home: Option<&Path>) -> Vec<PathBuf>`: the folders the user is asked for, in their order. A whole home, a volume and the root are left out. So is a folder inside another of them.
* `pub struct FolderRequest { pub folders: Vec<PathBuf>, pub paths: Vec<PathBuf>, pub reason: Option<String> }`: what the user is asked for. `paths` are the paths that need the folders.
* `chooser_message(app: &str, folder: &Path, paths: &[PathBuf], reason: Option<&str>) -> String`: the chooser's message at `folder`. A reason is shown as given: `<reason>. Choose <folder> to give access to it.` With none it names the application and the first path under the folder: `Sprix FSR cannot use /Users/ada/sprix/dist/hero.png until you allow its folder. Choose dist to give access to it.` More paths under the folder read `and 2 more until you allow their folder`. With no path it is `Choose <folder> to give access to it.`
* `choose_folders(app: &str, request: &FolderRequest, kept: &Folders, pick: impl Fn(&str, &Path) -> Option<PathBuf>) -> Result<Vec<PathBuf>, Error>`: hands `pick` that message and the folder to open at for each folder, keeps what it answers with `Folders::remember` and answers the folders kept. `None` from `pick` keeps nothing.
* `waiting_script(request: &FolderRequest, token: u64) -> String` and `answered_script(request: &FolderRequest, chosen: &[PathBuf]) -> String`: the scripts the window runs in the page before the chooser shows and after it closes. Each hands the page's `onAccessWait` listeners `{ waiting, folders, paths, reason, chosen }`. The page answers the first with the bridge call `accessNoticed` and the token once it has had a frame to draw in. The window shows the chooser when that call arrives or 400 ms have passed.
* `REQUESTS_DIR: &str = "folder-requests"`: the folder in the data directory that holds requests on their way to the window.
* `watch_requests(dir: &Path, show: impl Fn(FolderRequest, Answer) + Send + Sync + 'static) -> Result<Watching, Error>`: answers the requests left under `dir` for as long as the `Watching` lives and holds the lock that says a window is open. `show` runs on a thread of its own. `pub type Answer = Box<dyn FnOnce(Result<(), String>) + Send>`.
* `request_of_window(dir: &Path, app: &str, request: &FolderRequest) -> Result<(), String>`: leaves a request for the open window and waits up to 120 seconds. `Err` says the application is not open, what the window could not do or that the user has not answered. It never opens the application.
* `request_opening(dir: &Path, app: &str, request: &FolderRequest, within: Duration, open: impl FnOnce() -> bool) -> Result<(), String>`: `request_of_window` for an application that may be closed. With no window open it calls `open` and waits up to `within` for the window. `open` answers whether the application was launched. The 120 seconds start once the window is there. `Err` says the application is not open when `open` answers `false` or no window comes in time.
* A packaged macOS application's `folders_request` tool opens the application it runs from by its path. It gives the window 30 seconds. macOS answers several processes asking at once with one window.
* The window registers itself when it opens. A tool called in the window's own process, over `[tools] http`, is answered by its chooser directly.

## 2. The Window

### run

* `run<W, E>(name: &str, scheme: Option<Handler>, work: W) -> Result<(), E>` where `W: FnOnce(Window) -> Result<(), E> + Send + 'static` and `E: From<Error> + Send + 'static`: `run_opening` with no files.
* `run_opening<W, E>(name: &str, scheme: Option<Handler>, files: Vec<PathBuf>, work: W) -> Result<(), E>`: `run_sized` with `WindowSize::default()` and a grant list of its own.
* `run_sized<W, E>(name: &str, scheme: Option<Handler>, files: Vec<PathBuf>, size: WindowSize, grants: FileGrants, work: W) -> Result<(), E>`: runs `work` on its own thread and the window on the calling thread. `Desktop::run` and `fsr serve --desktop` call it with `[desktop]`'s size. `fsr dev --desktop` calls `run_diagnosed`.
  * Each path the bridge hands the page is granted in `grants`: what `openFile`, `openFolder`, `saveFile`, `takeOpenedFiles`, `allowedFolders` and `rememberedFiles` answer, the paths `remember` takes and what `requestAccess` answers as readable. `forgetFolder` revokes its folder. The remembered folders and files are granted as the window opens.
  * `Desktop::run` passes its host's `Host::file_grants`. A window made before its host passes a list it then gives to `HostBuilder::file_grants`.
* With `scheme` the window opens `SCHEME_URL` answered by it. Without, it shows a waiting page until `Window::open`.
* `files` and every file macOS opens with the app wait in an `Opened` for the page to take.
* Returns the work's result when the work ends. It also returns when the window closes and the stop the work registered has run. With no stop registered, a closed window returns `Ok(())` at once.
* The window opens at `WindowSize::opening` of the state kept in `WINDOW_FILE` on the system's primary monitor, titled `name`. It cannot be made smaller than the size's minimum. It takes `window_title` of each document title the webview reports. Back and forward swipe gestures are on.
* While open, the window answers `snapfire_fsr_host::window::look` with a picture taken on its own thread.
* `window_title(name: &str, page: &str) -> String`: `<name> - <page>`, else `name` when `page` is blank or equal to it.

### Window

* `pub struct Window`.
* `Window::open(&self, url: String)`: loads `url` once its address accepts a TCP connection.
* `Window::on_close(&self, stop: impl FnOnce() + Send + 'static)`: what closing the window runs before `run` waits for the work.

### WindowState

* `pub struct WindowState { pub x: f64, pub y: f64, pub width: f64, pub height: f64 }`: the window's outer top-left corner and inner size in logical pixels.
* `WINDOW_FILE: &str`: `window.json`, under `data_dir_here` of the window's name. `run` reads it before opening the window and writes it when the window closes, unless the window is minimised.
* `WindowState::load(dir: &Path) -> Option<WindowState>`: `None` when the file is missing, cannot be read or holds a value that is not finite.
* `WindowState::save(&self, dir: &Path) -> Result<(), Error>`: creates `dir` when needed.
* `WindowState::placed(&self, screens: &[Screen]) -> (Option<(f64, f64)>, (f64, f64))`: the corner when a screen still holds the title bar, else `None`. The size is kept between `MIN_WIDTH` × `MIN_HEIGHT` (480 × 320) and the largest screen.
* `pub struct Screen { pub x: f64, pub y: f64, pub width: f64, pub height: f64 }`: a screen's area in logical pixels.
* `pub struct WindowSize { pub width: Length, pub height: Length, pub min_width: Option<f64>, pub min_height: Option<f64>, pub center: bool, pub remember: bool, pub background: Option<WindowColor> }`: how the window opens the first time, its minimum and the color it shows until its page has painted. `Default` is 1280 by 800 with no minimum, not centered, remembering, with no color. With a color, a macOS window answered in process keeps its webview hidden until the first page has loaded or 3 seconds have passed.
* `pub enum Length { Pixels(f64), Percent(f64) }`: a width or height in logical pixels or as a percent of the main screen. `From<WindowLength>`.
* `WindowSize::from_section(section: &DesktopSection) -> WindowSize`: `[desktop] width`, `height`, `min_width`, `min_height`, `center`, `remember` and `background`, each absent one at its default.
* `WindowSize::opening(&self, kept: Option<WindowState>, screens: &[Screen], main: Option<Screen>) -> (Option<(f64, f64)>, (f64, f64))`: `kept` placed on `screens` when the size remembers. Otherwise this size on `main`, a percent taken of `main` and the default size when no screen is known. The corner is the middle of `main` when centered, else none. Neither side goes below the minimum.
* `Desktop::window_size(&self) -> WindowSize`: the size `Desktop::from_config` read.

### Menus

* `menus(platform: Platform, name: &str, tools: bool) -> Vec<AppMenu>`: the default bar. On macOS the application's menu comes first with About, then Use with AI Agents… when `tools`, then Quit. Elsewhere File comes first with Quit. Edit and History follow.
* `bar(platform: Platform, name: &str, tools: bool, page: &[AppMenu]) -> Vec<AppMenu>`: the bar the window shows: `page` in its order. `menus` when `page` is empty. `Standard::Agents` is dropped without `tools`, in submenus too.
* `pub enum Standard { About, Agents, Quit, Undo, Redo, Cut, Copy, Paste, SelectAll, Back, Forward, Reload, Minimize, Zoom, Fullscreen, Hide, HideOthers, ShowAll, BringAllToFront, CloseWindow, Services, Help }`, `#[non_exhaustive]`: an item the window answers itself. `Standard::ALL: &[Standard]` lists every one.
* `Standard::name(self) -> &'static str`: the `role` a page names it by: `about`, `agents`, `quit`, `undo`, `redo`, `cut`, `copy`, `paste`, `selectAll`, `back`, `forward`, `reload`, `minimize`, `zoom`, `fullscreen`, `hide`, `hideOthers`, `showAll`, `bringAllToFront`, `closeWindow`, `services` or `help`.
* `Standard::named(name: &str) -> Option<Standard>`.
* `Standard::command(self) -> Option<Command>`: the window's own command behind `Agents`, `Quit`, `Back`, `Forward`, `Reload` and `Help`. `None` for the system items.
* `About` opens the system's About panel with the name and version from `Info.plist` and the `Credits.html` or `Credits.rtf` in `Contents/Resources`.
* `pub enum MenuRole { Help, Window }`, `#[non_exhaustive]`, with `name(self) -> &'static str` (`help`, `window`) and `named(name: &str) -> Option<MenuRole>`. macOS gives the `Help` menu its search field and lists the open windows in the `Window` menu.
* `pub enum Command { Back, Forward, Reload, Quit, Agents, Help }`, `#[non_exhaustive]`. `Command::ALL: &[Command]` lists every one.
* `shortcut(command: Command, platform: Platform) -> Option<&'static str>`, in muda's accelerator syntax. Windows' Quit and every platform's Agents have none. Help is `Cmd+Shift+Slash` on macOS and `F1` elsewhere.
* Labels: Quit is `Quit <name>` on macOS, `Exit` on Windows and `Quit` on Linux. Agents is `Use with AI Agents…`. Help is `<name> Help`.
* `effect(command: Command) -> Effect`.
* `pub enum Effect { Script(&'static str), Reload, Close, Agents, Help }`, `#[non_exhaustive]`. `Close` is handled as a close request. `Agents` shows the AI client setup panel on macOS. `Help` opens the system's help viewer on the book `CFBundleHelpBookName` names, on macOS only.
* `pub struct AgentSetup { pub claude_code: String, pub json: String, pub text: String, pub connects: Vec<Client> }`.
* `agent_setup(name: &str, exe: &Path, sandbox: Option<&[DesktopFolder]>) -> AgentSetup`: the `claude mcp add --scope user` command for `exe`, quoted when the path needs it. With it come the `mcpServers` entry other clients take, the panel's text and the clients the panel connects. The text shows neither the command nor the entry. `sandbox` is `None` outside the App Sandbox. Inside it, it lists the folders `[desktop] folders` gave the app. The text then says the tools reach those folders and what the person opened in the window. The setup connects none, since a sandboxed app cannot write another app's settings. The server is named after `name` in lowercase with dashes. The command is quoted with `shell_word`.
* `AgentSetup::panel(&self, name: &str) -> CommandsPanel`: the commands to copy. The Claude Code command is copied by the first, the server entry by the second.
* `AgentSetup::buttons(&self) -> Vec<String>`: the labels `Effect::Agents` shows above Done: Connect Claude Code, Connect Claude Desktop and Connect Codex when `connects` holds them, then Copy Claude Code Command and Copy Server JSON.
* `pub enum Client { ClaudeCode, ClaudeDesktop, Codex }`, with `Client::ALL` and `name(self) -> &'static str`.
* `pub struct Places { pub home: PathBuf, pub path: Option<OsString> }`: the home folder and the `PATH` to find `claude` on. `Places::here()` is this user's.
* `connect(client: Client, name: &str, exe: &Path, places: &Places) -> Result<String, String>`: sets `client` up to start `exe --mcp` and answers what to do next. Claude Code is set up with `claude mcp add --scope user`, found on `PATH`, in `~/.local/bin`, `~/.claude/local`, `/opt/homebrew/bin` or `/usr/local/bin`. Claude Desktop's `claude_desktop_config.json` and Codex's `~/.codex/config.toml` are written in place, keeping every other setting and Codex's comments. An entry that already starts a binary of the same file name is pointed at `exe` under its own name. A client never opened on this Mac, a missing `claude` and settings that cannot be read are refused, with nothing written.
* `pub enum Platform { MacOs, Windows, Linux }`, `#[non_exhaustive]`. `Platform::CURRENT` is the platform built for.

### CommandsPanel

The parts the AI agents panel is built from, for an app's own panels and setup instructions.

* `pub struct CommandsPanel { pub title: String, pub text: String, pub commands: Vec<Copyable> }`. `pub struct Copyable { pub label: String, pub text: String }`.
* `show_commands(panel: &CommandsPanel) -> Option<usize>`: an alert with the title, the text and the first command in a monospaced box, a button per command and Done. The pressed button's command is copied to the clipboard and its index answered. `None` for Done, off the main thread and off macOS.
* `copy_text(text: &str) -> Result<(), Error>`: puts `text` on the system clipboard. `Error` off macOS.
* `shell_word(word: &str) -> String`: `word` as one word for a POSIX shell. A word of letters, digits and `/._-+` is kept as written; anything else, the empty word included, goes in single quotes.
* `sandboxed() -> bool`: whether `APP_SANDBOX_CONTAINER_ID` is set, which macOS does for a process in the App Sandbox.

### AppMenu

* `pub struct AppMenu { pub title: String, pub role: Option<MenuRole>, pub items: Vec<AppItem> }`: one menu of the bar.
* `pub enum AppItem { Action { id: String, label: String, shortcut: Option<String>, enabled: bool }, Separator, Submenu { label: String, items: Vec<AppItem> }, Standard(Standard) }`. `shortcut` is in muda's accelerator syntax.
* `check_menus(menus: &[AppMenu]) -> Result<(), String>`: refuses a shortcut muda cannot parse and an id used by two items, naming both.
* `menus_json(menus: &[AppMenu]) -> serde_json::Value`: `menus` in the form `setMenus` takes: `{ title, role?, items }`, each item `{ id, label, shortcut?, enabled }`, `{ separator: true }`, `{ label, items }` or `{ role }`.
* `menu_script(id: &str) -> String`: `window.__sfDesktop&&window.__sfDesktop.menu(id)`, with `<` written `\u003c`, run in the page when one of its items is chosen.

## 3. The Bridge

### BRIDGE_SCRIPT

* `BRIDGE_SCRIPT: &str`: installed before the page's scripts as `window.__sfDesktop`.
* `call(method, args)` posts `{ id, method, args }` through `window.ipc.postMessage` and answers a promise `settle(id, ok, value)` settles.
* `onOpenFiles(listener)` adds a listener, calls `takeOpenedFiles` at once and returns the function that removes it. `opened()` calls `takeOpenedFiles` when a listener is held. A non-empty answer goes to every listener.
* `onMenu(listener)` adds a listener and returns the function that removes it. `menu(id)` hands `id` to every listener.
* `OPENED_SCRIPT: &str`: `window.__sfDesktop&&window.__sfDesktop.opened()`, run in the page when files arrive.
* `settle_script(id: u64, result: &Result<serde_json::Value, String>) -> String`: `window.__sfDesktop.settle(id,ok,value)`, with `<` written `\u003c`.

### Method

* `bridge_call(body: &str) -> Result<Call, (Option<u64>, String)>`: reads one posted message. A refusal carries the id when there was one.
* `pub struct Call { pub id: u64, pub method: Method }`.
* `#[non_exhaustive] pub enum Method { OpenFile { multiple: bool, filters: Vec<(String, Vec<String>)> }, OpenExternal { url: String }, OpenFolder { title: Option<String>, directory: Option<String>, remember: bool }, AllowedFolders, ForgetFolder { path: String }, SaveFile { name: Option<String>, directory: Option<String>, filters: Vec<(String, Vec<String>)> }, ShowInFolder { path: String }, TakeOpenedFiles, SetMenus { menus: Vec<AppMenu> }, DefaultMenus, Remember { paths: Vec<String>, create: bool }, RememberedFiles, RequestAccess { paths: Vec<String>, reason: Option<String> }, IsSandboxed, CopyText { text: String }, ShowCommands(CommandsPanel), Share { paths: Vec<String> }, AgentPort, SetAgentPort { on: bool }, AccessNoticed { token: u64 }, PathAccess { path: String }, PathWithAccess { path: String, reason: Option<String> } }`.
* `OpenFolder` with `remember` keeps the chosen folder with `Folders::remember` before it answers. `AllowedFolders` answers `Folders::paths` and `ForgetFolder` answers `Folders::forget`, both over `Folders::here` of the window's name. `ForgetFolder` without a path is refused.
* `Remember` keeps each path, a folder with `Folders::remember` and anything else with `Folders::remember_file`. With `create` an empty file is written first where nothing is. `RememberedFiles` answers `Folders::files`. Either without `paths`, a list of strings, is refused.
* `AgentPort` answers the running port's `PortState::json`, `null` without `[tools] http`. `SetAgentPort { on }` answers `AgentPort::set` and is refused without a boolean `on`.
* `IsSandboxed` answers `sandboxed()`. `CopyText` answers `copy_text` and is refused without a text. `ShowCommands` answers `show_commands` with the index or `null`. It is refused without a title or without a command that has both a label and a text.
* `RequestAccess` sorts the paths with `sort_paths`. For each of `folders_to_ask(missing, home)` it opens the folder dialog in that folder, with `reason` and the folder to choose as its message. It keeps the folder chosen with `Folders::remember`. It answers `{ granted, missing, absent }` sorted again. `home` is the user's home folder, the part of `HOME` before `/Library/Containers/` inside the sandbox.
* `OpenFile`, `OpenFolder` and `SaveFile` are answered through `rfd::FileDialog` on the window's thread. `OpenExternal` is answered through `open::that_detached` when `external_allowed` holds. `ShowInFolder` opens `folder_to_show(path)` and is refused when that is `None`. `TakeOpenedFiles` answers `Opened::take` as an array of strings. `SetMenus` runs `check_menus`, sets the whole bar to `bar` of the menus given and answers `null`. A menu without a title, an item without a label, an action without an id, an unknown `role` and an unknown menu `role` are refused. `DefaultMenus` answers `menus_json` of `menus`.
* `PathAccess` answers `{ usable, folder }` from `path_access`. `PathWithAccess` answers `path_with_access` through the folder dialog: the path to use as a string, `null` when the dialog was closed. The path answered is granted to the host's bodies.
* `AccessNoticed` answers `null`. The window then shows the chooser it was holding for that token.
* `Share` is refused without `paths`, a list of at least one string. The window shows an `NSSharingServicePicker` for the file URLs of `shareable(paths)` over its page, at the pointer when it is over the page. It settles the call when the picker's delegate hears the choice: `true` for a service, `false` when the picker was closed or another `Share` replaced it. Off macOS it is refused.
* `shareable(paths: &[String]) -> Result<Vec<PathBuf>, String>`: the paths as given. An empty list and a path that does not exist are refused.
* `external_allowed(url: &str) -> bool`: `http`, `https` or `mailto` with something after the scheme.
* `folder_to_show(path: &Path) -> Option<PathBuf>`: `path` when it is a folder, its parent when it is a file, `None` when it does not exist.

### Opened

* `pub struct Opened`, `Default`: the files no page has taken, in arrival order.
* `Opened::push(&mut self, paths: impl IntoIterator<Item = PathBuf>) -> bool`: whether any arrived. A file opened twice is held twice.
* `Opened::take(&mut self) -> Vec<String>`: every held path, once.
* `launch_files(args: impl IntoIterator<Item = OsString>) -> Vec<PathBuf>`: each argument that does not start with `-` and names an existing path, canonicalized.

## 4. The Scheme

### scheme

* `scheme(host: Arc<Host>, runtime: tokio::runtime::Handle, cookies: Option<PathBuf>, log: bool) -> Handler`: answers each `app://` request with `Host::handle` on `runtime`, the body collected whole. Once the handler's `pushes` are taken, a request carrying `x-sf-carry` whose response is still being written is answered with `x-sf-carried` and the response is kept for the page to ask for. The window's own navigation to a document the host marks `snapfire_fsr_host::Fills` is answered with the document's first frame. What follows is kept for that document to ask for. With `log` it prints a line per request and per socket or stream opened, refused and closed.
* `SCHEME_URL`: `"app://localhost/"`. Windows serves it as `http://app.localhost/`.
* `to_host(request: http::Request<Vec<u8>>, cookie: Option<String>) -> http::Request<Bytes>`: the path and query alone, with `Host: localhost` and the jar's `Cookie`.
* `followable(response: http::Response<Vec<u8>>, navigation: bool) -> http::Response<Vec<u8>>`: a redirect answering a navigation becomes a `200` page that replaces itself with the location.
* `streams(headers: &http::HeaderMap) -> bool`: `text/event-stream`, which a request is answered `204` for. The page reaches such a stream through `Pushes`.

`scheme`, `Handler`, `Pushes`, `CookieJar`, `Attended` and `Relay` are the host's, from `snapfire_fsr_host::window`, re-exported here.

### Handler

What serves a scheme window: it answers each request and, over a host, carries that host's sockets, event streams and streamed bodies to the page.

* `pub struct Handler`, `Clone`.
* `Handler::new(answer: impl Fn(http::Request<Vec<u8>>, Box<dyn FnOnce(http::Response<Vec<u8>>) + Send>) + Send + Sync + 'static) -> Handler`: answers requests alone, with no sockets or streams.
* `Handler::answer(&self, request: http::Request<Vec<u8>>, respond: Box<dyn FnOnce(http::Response<Vec<u8>>) + Send>)`.
* `Handler::pushes(&self, emit: impl Fn(String) + Send + Sync + 'static) -> Option<Pushes>`: the sockets and streams of the host behind the handler, which reach the page as the scripts handed to `emit`. `None` for a handler from `Handler::new`.

### Pushes

The sockets, event streams and streamed bodies one window's page has open. `app://` has no WebSocket upgrade and its responses cannot stream, so the window carries them: a frame goes into the page as a script and the page answers over IPC. `run_sized` makes one for a handler over a host, runs `PUSH_SCRIPT` in each document and lets go of everything when the window closes.

* `PUSH_SCRIPT`: run after `BRIDGE_SCRIPT`. It adds `socket(url)` and `events(url)` to `window.__sfDesktop`, each taking a path of the application. It also puts itself in front of `window.fetch`.
  * `socket(url)` answers an object with a WebSocket's `onopen`, `onmessage`, `onerror`, `onclose`, `readyState`, `send` and `close`.
  * `events(url)` answers one with an EventSource's `onopen`, `onmessage`, `onerror`, `addEventListener`, `removeEventListener`, `readyState` and `close`. It opens again a second after its stream ends.
  * `fetch` to the application sends `x-sf-carry: 1`. A response that is still being written is answered with `x-sf-carried` naming it and an empty body. The page's `fetch` then resolves with a `Response` holding the status and headers the host answered and a body the window carries, a `Uint8Array` per frame. The window sends no more than the reader takes. Cancelling the reader or aborting the request lets go of the body. A request to anywhere else and a response that is already whole are left to the webview.
  * A new document tells the window first, which lets go of whatever the last one opened. It then asks for what its own response went on to write and adds each piece to `document.body` once the document has been read, running the scripts in it.
* `pub struct Pushes`.
* `Pushes::limits(self, limits: PushLimits) -> Pushes`.
* `Pushes::take(&self, body: &str) -> bool`: one message the page posted. `false` for a bridge call, which is not the pushes' to take. A message naming a socket this window did not open is taken and dropped.
* `Pushes::open(&self) -> usize`: how many sockets, streams and bodies the page has open.
* `Pushes::reset(&self)`: lets go of everything the page opened. Each socket leaves its topic and each stream ends.
* `pub struct PushLimits { pub flying: usize, pub queued: usize, pub queued_bytes: usize }`, `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`, `Default`: 256 frames handed to the page that it has not said it read, then 4096 frames or 8 MiB kept for it.

How a socket or a stream behaves:

* A socket opens through `Host::pipe` with the cookies the window holds, so the topic rule sees the session a request does. It is in the host's `Sockets` with every other socket on its topic.
* A stream is a `GET` the host answers with `text/event-stream`. Its `data`, `event` and `id` fields reach the page. `retry` is not read. Bytes that are not UTF-8 read as U+FFFD.
* A refused open fails in the page with the status and the text a request would get: a socket closes with code 1006 and a stream stays closed.
* Each frame is written into its script as a string literal that holds it exactly. `<`, `>`, U+2028 and U+2029 are escaped.
* The page says how many frames it read. With `flying` unread, later frames wait. Past `queued` frames or `queued_bytes` waiting, the window closes the socket or stream with code 1013 and the reason `the page fell behind what was pushed to it`.
* A socket the host's registry let go for falling behind closes in the page with the same code and reason.
* A body is asked for by the name `x-sf-carried` gave, once. Its frames are base64 of its bytes. With `queued` frames or `queued_bytes` waiting the window stops reading the body until the page has read on, where a socket or an event stream is closed. A response nobody asks for is let go after 30 seconds.
* A body that breaks before its end closes in the page with code 1011 and the error, which the reader gets as a rejection.
* Without the `ws` feature a socket is refused as a request for it is. Where the host would have gone on to the handshake it is refused with status 501, naming the feature.

### Attended and Relay

A window in one process over a host in another, which is how `fsr dev --desktop` serves a scheme window: the dev loop holds the window and starts the server.

* `pub struct Attended { pub token: String, pub cookies: Option<PathBuf>, pub log: bool }`: what the host is told. `Attended::new(cookies, log)`, `environment(&self) -> String` and `relay(&self, listen) -> Relay`.
* `ATTENDED`: `"FSR_HOST_WINDOW"`, the environment variable the host reads it from.
* `pub struct Relay { pub listen: String, pub token: String, pub reach: Duration }`: the window's half. `handler(self) -> Handler` gives the handler to open the window with. `looks(self) -> Looks` answers only the host's looks, for a window that loads its page from the host over HTTP.
* The host's reference has the paths the two halves speak over.

### CookieJar

* `pub struct CookieJar`, `Default`, `Serialize`, `Deserialize`.
* `CookieJar::store(&mut self, set_cookie: &str, now: u64) -> bool`: reads the name, the value and `Max-Age`. A `Max-Age` of `0` or less removes the cookie.
* `CookieJar::header(&self, now: u64) -> Option<String>`.
* `CookieJar::load(file: &Path, now: u64) -> CookieJar`: keeps what has not expired.
* `CookieJar::save(&self, file: &Path) -> io::Result<()>`: writes every cookie with an end, mode `0600` on Unix.

### Data directory

* `data_dir(platform: Platform, name: &str, home: &Path, appdata: Option<&Path>, xdg_data: Option<&Path>) -> PathBuf`: `~/Library/Application Support/<name>` on macOS, `<appdata>/<name>` on Windows, `<xdg_data>/<name>` or `~/.local/share/<name>` on Linux.
* `data_dir_here(name: &str) -> Option<PathBuf>`: `data_dir` on this machine, `None` without `HOME` or `USERPROFILE`.
* `cookie_file(name: &str) -> Option<PathBuf>`: `cookies.json` under `data_dir_here(name)`.

## 5. Diagnostics

The `diag` module. A window opened with `run_diagnosed` uses all of it. `run_sized` and every packaged application use none of it.

### run_diagnosed

* `run_diagnosed<W, E>(name: &str, scheme: Option<Handler>, files: Vec<PathBuf>, size: WindowSize, grants: FileGrants, diagnostics: Diagnostics, work: W) -> Result<(), E>`: `run_sized` with diagnostics. `fsr dev --desktop` calls it with the application's `.fsr/dev`.
* `pub struct Diagnostics`. `Diagnostics::new(dir: impl Into<PathBuf>) -> Self`. `Diagnostics::dir(&self) -> &Path`.
* The window writes a `Log` in `dir` and starts the control channel there. It installs `PAGE_SCRIPT` before the page's scripts. It prints each page error on standard error as `page_error` words it. On macOS 13.3 and later it sets WebKit's public `inspectable` property so Safari's Web Inspector can attach. wry's `devtools` feature is not used, since it also sets a private preference.
* The window records `file-drag` (`step`, `x`, `y`, `paths`), `bridge` (`method`, `id`, `ok`, `error`, `took_ms`), `menu` (`id`), `opened` (`urls`), `focus` (`focused`), `resize` (`width`, `height`), `load` (`step`: `started` or `finished`, `url`), `look` (`script`) and `watch` (`events`), each with `source` `window`. A page line is recorded with `source` `page`.
* The events last named by `watch` are named to the page again after each page load.

### Log

* `pub struct Log`. `Log::create(dir: &Path, limit: u64) -> io::Result<Self>`: an empty `dir`/`LOG_FILE`.
* `Log::write(&self, source: &str, kind: &str, fields: serde_json::Value)`: one line of JSON holding `ms` since the log was created, `source`, `kind` and each field of `fields` but `null` ones. Fields named `ms`, `source` and `kind` are dropped. A line that would take the file past `limit` moves it to `OLD_LOG_FILE` first and starts a new one.
* `Log::clear(&self)`: empties the log and removes `OLD_LOG_FILE`.
* `Log::path(&self) -> &Path`.
* `LOG_FILE: &str` is `window.jsonl`. `OLD_LOG_FILE: &str` is `window.1.jsonl`. `LOG_LIMIT: u64` is 10 MiB.

### PAGE_SCRIPT

* `PAGE_SCRIPT: &str`: installed as `window.__sfTrace`. It posts `TRACE_PREFIX` followed by JSON through `window.ipc.postMessage`.
* It wraps `console.error` and `console.warn`, which still print. Each posts `kind` `console` with `level` and `text`. An `Error` is written as its name and message, then its stack when the stack leaves the message out, as WebKit's does.
* An uncaught error posts `kind` `error` with `text`, `at` and `stack`. A rejected promise posts `kind` `error` with `text` `unhandled rejection: ...`.
* `watch(names)` replaces the listeners it added before with one capturing listener per name. Each event posts `kind` `event` with `type`, `target` (`tag#id.class`), `x`, `y`, `key` and `files` (the `dataTransfer` types).
* `watch_script(events: &[String]) -> String`: `window.__sfTrace&&window.__sfTrace.watch([...])`, with `<` written `\u003c`.
* `TRACE_PREFIX: &str`: `\u{1}trace `. `page_line(body: &str) -> Option<(String, serde_json::Value)>`: the kind and the other fields of a posted line, in the order the page sent them. `page_error(kind: &str, fields: &serde_json::Value) -> Option<String>`: `window: page error: <text>`, with ` at <at>` when known, for an `error` line and a `console` line at `error` level.

### Control channel

* `start(diagnostics: &Diagnostics, order: impl Fn(Order) + Send + Sync + 'static) -> io::Result<Running>`: creates the log, listens on a loopback port and writes `Control` to `dir`/`CONTROL_FILE`. Each connection asks one `Ask`. `order` is called on the connection's thread.
* `pub struct Running { pub log: Arc<Log>, pub watched: Vec<String>, .. }`. Dropping it removes `CONTROL_FILE`.
* `pub struct Control { pub port: u16, pub token: String, pub pid: u32 }`. `CONTROL_FILE: &str` is `window.json`.
* `#[non_exhaustive] pub enum Ask { Look { token: String, script: Option<String> }, Watch { token: String, events: Vec<String> }, Clear { token: String } }`: one line of JSON tagged `op` (`look`, `watch` or `clear`).
* `pub enum Order { Look(Option<String>, Reply), Watch(Vec<String>) }`: what the window is handed. `Clear` is answered by the channel itself.
* `pub struct Told { pub ok: bool, pub error: Option<String>, pub width: f64, pub height: f64, pub page: String, pub bytes: usize }`: the answer's head, one line of JSON. A look follows it with `bytes` bytes of PNG. A request whose token is not the window's is refused.
* `ask(dir: &Path, build: impl FnOnce(String) -> Ask) -> Result<Looked, String>`: reads `CONTROL_FILE`, hands its token to `build` and sends the request. `Looked` is `(Told, Vec<u8>)`. Refuses with how to open the window when `CONTROL_FILE` is missing. Refuses when the window does not answer in 10 seconds.

## 6. fsr-desktop

* `fsr-desktop [--app <dir>] [--verbose] [<file>...]`, with the `stock` feature.
* The app directory defaults to `app` under `packaged_tree` of the binary, else `app` beside the binary.
* `RELEASE_ENV` defaults to `production`. Inside a macOS app `C5_SESSION__KEY` defaults to `machine_session`'s key.
* `server.dev` on is refused with exit code 2, as is a configuration that does not load.
* The files reach `onOpenFiles`. `--verbose` logs a line per request.
* `VERSION: &str`: this crate's version.

## 7. Errors

### Error

* `pub struct Error(pub String)`, `Debug`, `Clone`, `std::error::Error`. Its message starts with `desktop:`.
