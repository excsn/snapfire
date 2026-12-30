# 500. Desktop apps

The question this chapter answers: how does an fsr application run in a window of its own, reach the files and dialogs a browser does not give it and ship as a macOS app someone double-clicks?

**For:** everyone. App developers need the bridge and the configuration. Platform developers need the part on a crate's own `main`.

Desktop mode is experimental and tried on macOS only. The Windows and Linux code has not been built or run.

Three shipped macOS apps are built this way: [Pymizer](https://www.excsn.com/apps/pymizer) compresses images and shows the original and the result side by side, [Texture Packer FSR](https://www.excsn.com/apps/texture_packer) packs sprites into sheets with the data file a game engine reads and [fsrfxr](https://www.excsn.com/apps/fsrfxr) makes sound effects for games.

## The same application in a window

A desktop app in fsr is not a second kind of application. The routes, loaders, actions, components and host are the ones a browser gets. What changes is who shows the page: a native window over the system webview (WebKit on macOS) in place of a browser tab.

There are three ways to open that window:

| How | What runs | Use it for |
| --- | --- | --- |
| `fsr dev app --desktop` | the dev loop, with a window that loads the host over loopback | development: rebuilds, restarts and refresh as in a browser |
| `fsr serve app --desktop` | the stock host and a window | trying a built application in a window |
| `fsr package app` | a signed `<Name>.app` that opens its own window | shipping |

All three need an `fsr` built with the `desktop` feature:

```sh
cargo install snapfire_fsr_cli --features desktop
```

The window is in the crate `snapfire_fsr_desktop`. The CLI uses it for `--desktop` and a packaged app uses it from its own binary, so there is one window, one menu bar and one bridge whichever way it was opened.

## Asking the system for what a browser does not give

The window installs a bridge before the page's scripts run. A page reaches it through `@snapfire/fsr/desktop`:

| Call | What it does | Answers |
| --- | --- | --- |
| `isDesktop()` | whether the page is in a desktop window | `boolean` |
| `openFile({ multiple, filters, remember })` | the system's open dialog; `remember` keeps each file readable on later launches | the chosen paths or `null` |
| `openFolder({ title, directory, remember })` | the system's folder dialog; `remember` keeps the folder readable on later launches | the chosen path or `null` |
| `allowedFolders()` | the folders kept with `remember` | their paths |
| `forgetFolder(path)` | stops keeping a folder or a file | whether it was kept |
| `remember(paths)` | keeps files or folders the app can read now, such as those `onOpenFiles` hands over | nothing |
| `rememberedFiles()` | the files kept with `remember` | their paths |
| `requestAccess(paths, { reason })` | the folder dialog for the folders holding the paths the app cannot read | `{ granted, missing, absent }` |
| `pathWithAccess(path, { reason })` | the folder dialog for one path the app cannot use, such as one the person typed | the path to use or `null` |
| `pathAccess(path)` | whether the app can use a path, with nothing asked | `{ usable, folder }` |
| `onAccessWait(listener)` | the folder dialogs the window opens without the page asking, as each opens and closes | a function that stops listening |
| `saveFile({ name, directory, filters, remember })` | the system's save dialog, which asks before replacing a file; `remember` writes an empty file where none was and keeps it | the chosen path or `null` |
| `showInFolder(path)` | Finder opened on the file's folder | nothing |
| `share(paths)` | the system's share sheet for those files, where AirDrop, Messages and Mail are | whether a service was chosen |
| `isSandboxed()` | whether the app runs in the App Sandbox | `boolean` |
| `agentPort()` | the port `[tools] http` opens for AI clients | `{ url, token, on }` or `null` |
| `setAgentPort(on)` | the port opened or closed, kept for later launches | `{ url, token, on }` |
| `copyText(text)` | the text put on the system clipboard | nothing |
| `showCommands({ title, text, commands })` | a panel showing the first command, with a button that copies each | the index copied or `null` |
| `openExternal(url)` | an `http`, `https` or `mailto` link handed to the system | nothing |
| `onOpenFiles(listener)` | the files macOS opens with a packaged app | a function that stops listening |
| `defaultMenus()` | the default bar, to build on | its menus |
| `setMenus(menus)` | the whole menu bar, in the order given; `[]` puts back the default | nothing |
| `onMenu(listener)` | the id of each of the page's menu items chosen | a function that stops listening |

The bridge answers with paths, not file contents. The page passes a path to an action and the host reads the file, because the host is the part with access to the disk:

```tsx
import { isDesktop, openFile, saveFile, showInFolder } from "@snapfire/fsr/desktop";

const IMAGES = [{ name: "Images", extensions: ["png", "jpg", "webp"] }];

async function open() {
  if (!isDesktop()) return picker.current?.click();
  const paths = await openFile({ multiple: true, filters: IMAGES });
  if (paths) await actions.openPaths({ paths });
}

async function save(name: string, folder: string) {
  const path = await saveFile({ name, directory: folder, filters: [{ name: "WebP image", extensions: ["webp"] }] });
  if (!path) return;
  const saved = await actions.saveTo({ path });
  if (!saved.error) await showInFolder(saved.path);
}
```

Every path the window hands the page is granted to the host's `file`, even outside `[files] roots`: the paths `openFile`, `openFolder` and `saveFile` answer, the files `onOpenFiles` delivers and what `remember` kept, which is granted again each time the window opens. A granted file is reached on its own and a granted folder with everything under it. `forgetFolder` takes its folder back. A path the page makes up itself, outside the roots and every grant, is still refused. Under `fsr dev --desktop` the server runs as its own process. The window tells it each grant on the pipe that keeps it alive, so a grant survives the server restarting after an edit.

The same page runs in a browser, where every call that asks the window rejects with `<name> runs only in an fsr --desktop window`. `isDesktop`, `onOpenFiles`, `onMenu`, `onAccessWait` and the Help menu's parts work there too: `installHelpMenu` does nothing and `openLink` opens a new tab. Check `isDesktop()` and fall back, as `open` does above with a hidden `<input type="file">`. The calls run in the browser, so a component that makes them is an island. `isDesktop()` is false during a server render, so read it in an event handler or an effect rather than while rendering. The client's usage guide and reference have every option.

## Files opened from Finder

A packaged app can declare the files it opens. Each `[[desktop.documents]]` entry becomes a document type in the app's `Info.plist`:

```toml
[[desktop.documents]]
name = "Image"
extensions = ["png", "jpg", "jpeg", "webp"]

[[desktop.documents]]
name = "Photoshop document"
extensions = ["psd", "psb"]
role = "viewer"                # the default; "editor" for an app that saves them back
```

macOS then lists the app under Open With for those files and accepts them dropped on its Dock icon. The page receives the paths through `onOpenFiles`. It subscribes once. Files that arrived before it subscribed are handed over at once, the ones named at launch among them. Each file reaches the page once:

```tsx
import { useEffect, useRef } from "react";
import { onOpenFiles } from "@snapfire/fsr/desktop";

const opening = useRef(openPaths);
opening.current = openPaths;
useEffect(() => onOpenFiles((paths) => void opening.current(paths)), []);
```

The ref keeps the listener calling the current `openPaths`, so it sees the component's latest state rather than the state of its first render. Outside a packaged app `onOpenFiles` never calls its listener and returns a function that does nothing.

Inside the App Sandbox a file opened from Finder is readable until the app quits. An app that lists recent files keeps each one with `remember(paths)`, which the next section covers.

## Files dragged onto the window

A file dragged from Finder onto the window goes through the page's own drag and drop, the same as in a browser. The drop's `dataTransfer.files` holds each file's name and contents. `upload` hands one to an action the way chapter [101](101-actions-and-the-session.md) shows.

A drop zone lights while a drag is over it. `dragleave` fires each time the drag moves from the zone onto one of its children. WebKit gives it no `relatedTarget` to tell the two apart. The zone keeps the elements the drag has entered and stays lit until every one of them has had its `dragleave`:

```tsx
import { useRef, useState } from "react";
import { upload } from "@snapfire/fsr/client";

export function DropZone() {
  const entered = useRef(new Set<EventTarget>());
  const [over, setOver] = useState(false);
  const count = () => {
    for (const node of entered.current) if (node instanceof Node && !node.isConnected) entered.current.delete(node);
    setOver(entered.current.size > 0);
  };
  return (
    <section
      className={over ? "zone over" : "zone"}
      onDragEnter={(e) => {
        entered.current.add(e.target);
        count();
      }}
      onDragLeave={(e) => {
        entered.current.delete(e.target);
        count();
      }}
      onDragOver={(e) => e.preventDefault()}
      onDrop={(e) => {
        e.preventDefault();
        entered.current.clear();
        setOver(false);
        for (const file of e.dataTransfer.files) {
          const form = new FormData();
          form.append("file", file);
          void upload("media.addFile", form);
        }
      }}
    >
      Drop files here
    </section>
  );
}
```

`dragover` has to call `preventDefault` or the drop is refused. A child removed while the drag is over it never gets its `dragleave`, so `count` drops elements that left the page. A drag from Finder fires no `dragend`. The zone goes dark on `drop` or on its last `dragleave`, which Escape and leaving the window both fire.

## The menu bar

The window starts with the default bar: the application's menu with About and Quit, then Edit and History. The page sets the whole bar with `setMenus`, in the order it gives. It builds it from three kinds of item:

- **An action** `{ id, label, shortcut?, enabled? }`, whose `id` reaches the page's `onMenu` listeners.
- **A standard item** `{ role }`, which the window answers itself: `about`, `quit`, `undo`, `redo`, `cut`, `copy`, `paste`, `selectAll`, `back`, `forward`, `reload`, `minimize`, `zoom`, `fullscreen`, `hide`, `hideOthers`, `showAll`, `bringAllToFront`, `closeWindow`, `services`, `agents` or `help`.
- **A separator** `{ separator: true }` or a submenu `{ label, items }`.

`defaultMenus()` answers the default bar in the same form, so a page keeps the application's menu and Edit and puts its own menus between them:

```tsx
import { useEffect } from "react";
import { defaultMenus, helpMenu, onHelpLinks, onMenu, replaceRole, setMenus } from "@snapfire/fsr/desktop";

const HELP = { app: "Sprite Sheets", support: "https://example.com/support", email: "help@example.com", privacy: "https://example.com/privacy" };

useEffect(() => {
  void defaultMenus().then((defaults) => {
    const [app, edit, ...rest] = replaceRole(defaults, "about", { id: "about", label: "About Sprite Sheets" });
    setMenus([
      app,
      {
        title: t("ui.MENU_FILE"),
        items: [
          { id: "new", label: t("ui.NEW"), shortcut: "CmdOrCtrl+N" },
          { label: t("ui.OPEN_RECENT"), items: recent.map((path, i) => ({ id: `recent:${i}`, label: path })) },
          { separator: true },
          { id: "save", label: t("ui.SAVE"), shortcut: "CmdOrCtrl+S" },
        ],
      },
      edit,
      ...rest,
      helpMenu(HELP, { book: true }),
    ]);
  });
}, [locale, recent.join("\n")]);

useEffect(() => onMenu((id) => run(id)), []);
useEffect(() => onHelpLinks(HELP), []);
```

The page writes the labels, so they follow its language. Each call replaces the whole bar, so a recent-files list or an enabled state is kept current by calling it again. `setMenus([])` puts the default bar back. The window refuses a shortcut it cannot read, an id used by two items and a role it does not know. A shortcut the menu bar holds reaches the page as a menu choice, not as a key event. Leave shortcuts without Cmd or Ctrl, such as Shift+A, to the page's own key listener: in the menu bar they would also catch that key typed into a field.

`replaceRole(menus, role, item)` swaps a standard item for one of the page's own. An app with an About dialog of its own puts it in the application's menu this way, so the bar holds one About. `agents` is left out of an app with no `#[tool]` tools.

### The Help menu

A menu with `role: "help"` is the Help menu, the last in the bar. macOS gives it the search field that finds menu items and help pages. `helpMenu(links, { book, items })` builds one:

- `{ role: "help" }` first when `book` is set: `<Name> Help` (⌘?), which opens the help book `[desktop] help` packages.
- The page's own `items` next.
- The support links last: `<app> Support`, `Email Support…` and `Privacy Policy`. `labels` in `links` replaces those labels and the menu's title, for a translated menu.

`onHelpLinks(links)` opens each support link when it is chosen, through `openLink`, which hands it to the system's browser or mail app in a window and opens a new tab in a browser.

A page that keeps the default bar adds Help in one call:

```tsx
import { installHelpMenu } from "@snapfire/fsr/desktop";

useEffect(() => installHelpMenu(HELP, { book: true, about: { id: "about", label: "About Sprite Sheets" } }), []);
```

It sets the default bar with Help last and listens for the support links. `about` takes the place of the system's About.

## The window's size and place

The window opens at the size and place it closed at. It keeps them in `window.json` in the app's data directory. The first time it opens at `[desktop] width` by `height`, 1280 by 800 unless set. Each is logical pixels or a share of the main screen, such as `"90%"`. `center = true` opens that first window in the middle of the main screen. `min_width` and `min_height` stop it being made smaller than a layout needs:

```toml
[desktop]
width = 1300
height = 700
min_width = 1300
min_height = 700
```
 A size larger than every screen is shrunk to the largest one. A place whose screen is gone is left to the system.

A window that should open the same way every launch sets `remember = false`. It then opens at `width` by `height`, centered when `center` is set, wherever it was closed:

```toml
[desktop]
width = "90%"
height = "90%"
center = true
remember = false
```

## The window's color before the page

A webview is white from the moment its first page starts to arrive until that page paints. An app with a dark page shows that as a white flash at launch. `[desktop] background` gives the window a color to show in that time, written `#rrggbb`. Set it to the page's own background:

```toml
[desktop]
background = "#16131c"
```

On macOS a window that answers `app://localhost` in process, which every packaged app does, keeps its webview hidden until the first page has loaded, so the window shows the color alone. The webview is shown after 3 seconds when the page has still not loaded.

## Loopback or the scheme

A window loads its page in one of two ways. `[desktop] serve` picks between them for `fsr serve --desktop` and `fsr dev --desktop`:

- **`loopback`**, the default: the host listens on `127.0.0.1` and the window loads it like a browser would.
- **`scheme`**: the window asks the host in process through `app://localhost`. No port is open for another program or a web page to reach and the origin is the same on every launch, so the page's storage survives a restart.

A packaged app always uses the scheme.

Under `fsr dev --desktop` with `serve = "scheme"` the page runs as it does in a packaged app: on `app://localhost`, with its cookies kept by fsr and its sockets and streams carried by the window. The dev loop keeps the window open while it replaces the server, so the window is in one process and the host in another. The dev loop passes the window's requests and its page's messages to the server it started, over the address that server listens on. The server answers them only for the dev loop that started it. An application with a crate needs nothing in its `main` for this, as long as it depends on `snapfire_fsr_desktop`.

While the server is being replaced the window shows a page that waits for it. Whatever the page had open is closed with code 1012 and opens again on the new server. The window's cookies outlive each server. They are kept in `app/.fsr/window-cookies.json` and with `cookies = "disk"` in the application's data directory. A session kept in the server's memory, which is the default `session.store`, still ends when the server is replaced, as it does in a browser.

A route behind `loading.tsx` streams in a scheme window as it does in a browser. The webview takes each scheme response whole, so the window answers the document with its fallbacks in place and adds each part when its loader finishes. A navigation reads its rows the same way, as they are written. A body the page reads with `fetch` streams too: when the response is still being written the window carries its body, so `res.body` yields each piece as it arrives and the reader's pace holds the rest back. One thing differs from a browser. The document's `DOMContentLoaded` fires once the fallbacks are in place, before the parts arrive.

Live topics, sockets and development refresh work in a scheme window as they do in a browser. A scheme has no WebSocket upgrade and its responses cannot stream, so the window carries them itself: `socket()` and `live()` from `@snapfire/fsr/client` use the window in place of a `WebSocket` and an `EventSource`. The topic rule sees the session the window's requests hold. The window does not keep frames without limit for a page that stops reading: past 4096 frames or 8 MiB waiting on one socket it closes the socket and `socket()` opens it again. The host does the same for a WebSocket in a browser, past 4096 frames waiting on one. An application with a crate turns on the `ws` feature of `snapfire_fsr_desktop` for sockets. Cookies are kept by fsr for the window. They last the run. With `[desktop] cookies = "disk"` they are kept in the app's data directory.

## An application with a crate opens its own window

An application with no Rust of its own is packaged with `fsr-desktop`, the stock host in a window. Nothing more is needed.

An application with a crate (chapter 201) ships its own binary, so that binary opens the window. Under `fsr dev` the same binary must keep serving over loopback, because the dev loop runs it as a server and opens the window itself. `snapfire_fsr_desktop::packaged_name()` tells the two apart: it is `Some` only when the executable runs from inside a `.app`.

```rust
use std::sync::Arc;

use snapfire_fsr_desktop::Desktop;
use snapfire_fsr_host::Host;

fn main() -> Result<(), Box<dyn std::error::Error>> {
  let builder = Host::from(snapfire_fsr_desktop::loader(env!("CARGO_MANIFEST_DIR"))?)?;
  let desktop = Desktop::from_config(builder.config());
  let host = Arc::new(builder.native("studio", Arc::new(Studio::default())).build()?);

  if snapfire_fsr_desktop::packaged_name().is_some() {
    desktop.run(host)?;
    return Ok(());
  }

  let listen = host.listen().to_owned();
  tokio::runtime::Builder::new_multi_thread().enable_all().build()?.block_on(host.serve(&listen))?;
  Ok(())
}
```

`main` is not `#[tokio::main]`. On macOS a window runs on the main thread, so `Desktop::run` takes that thread and runs the host's requests on a runtime of its own. `run_on` takes a runtime the application made.

`loader` is where a packaged binary finds its files. During development it reads the project at `CARGO_MANIFEST_DIR`. Inside `<Name>.app/Contents/MacOS` it reads the deploy tree under `Contents/Resources/fsr` instead. The rule is a constructor the application calls, not something the host guesses: a packaged app on the machine it was built on would otherwise find its source project still on disk and read that.

## What changes inside the app

A packaged app is a deployment, so it behaves like one:

- **It runs in production.** `RELEASE_ENV` is `production` unless the environment names another, as it is for `fsr-server`. `config/fsr.production.toml` applies.
- **Its session key is the machine's own.** The scaffold's `fsr.production.toml` holds a placeholder key the host refuses. A packaged app makes a key on first launch and keeps it in `~/Library/Application Support/<name>/session.toml`, readable by its owner alone, so no key ships inside the app.
- **Its tree is read-only and carries what `fsr bundle` carries** (chapter 303). A `[files]` root is not in it. Anything the app writes belongs outside the app: the user's own folders, a dialog's answer or the app's data directory.

## The App Sandbox, remembered folders and files

The Mac App Store takes only sandboxed apps. `[desktop] sandbox = true` signs the app with entitlements for the App Sandbox:

| Entitlement | Why |
| --- | --- |
| `app-sandbox` | the sandbox itself |
| `files.user-selected.read-write` | reading and writing what the user chooses in a dialog or drops on the app |
| `files.bookmarks.app-scope` | keeping a chosen folder or file readable across launches |
| `network.client` | WebKit's networking process, which the window's own pages go through |
| `network.server` | only with `[tools] http`, which listens |
| `files.downloads.read-write` | only with `folders = ["downloads"]` |
| `assets.pictures.read-write` | only with `folders = ["pictures"]`; `music` and `movies` work the same way |

`[desktop] folders` lists the standard folders the app reads and writes without a dialog, for an app that saves to Downloads or opens the Pictures folder itself. Each one is an entitlement App Review asks about, so list only what the app needs. `folders` without `sandbox = true` is refused.

`Entitlements.plist` is written beside the app as well. Inside the sandbox the app reads and writes only its own container and what the user chose. A file chosen in a dialog stays readable until the app quits unless it is kept. A folder the page opens with `remember: true` stays readable on every later launch:

```tsx
const folder = await openFolder({ title: "Open a folder of images", remember: true });
```

The folder is kept as a security-scoped bookmark in the app's data directory, which in the sandbox is inside its container. `loader` restores the bookmarks each time the binary starts, before the host reads anything. That includes the binary an AI client starts with `--mcp`, so a tool can read a folder the user opened in the window once. A folder that was moved is found under its new path. One that was deleted is dropped. `allowedFolders` and `forgetFolder` let the page show the list and remove from it.

A single file is kept the same way. A list of recent projects stays openable when every project is kept as it is opened or saved:

```tsx
const chosen = await openFile({ filters: [{ name: "Project", extensions: ["ftpp"] }], remember: true });
const saved = await saveFile({ name: "hero.ftpp", remember: true });
onOpenFiles((paths) => remember(paths));
const recent = await rememberedFiles();
```

A project that names other files, such as the sprites it packs, asks for the ones the app cannot read after it is opened:

```tsx
const access = await requestAccess(project.sprites, { reason: "This project's sprites are outside the folders Texture Packer can read" });
```

`requestAccess` opens the folder dialog once for each group of unreadable paths, in the deepest folder that holds the group. It keeps the folder the user chooses. A group is the paths under one folder of the home folder, of a volume or of the root. The answer lists the paths the app can read now, those still refused and those with nothing there. A path directly in the home folder, a volume or the root is never asked for.

### A path the person types

Type a native method's path arguments as `PathBuf` and the window asks for a folder the app cannot reach by itself:

```rust
#[native]
impl Sheets {
  pub async fn export(&self, file: PathBuf, to: PathBuf) -> Exported {
    // writes `to`
  }
}
```

```ts
export const exportSheet = action(async ({ input, native }: ActionCtx<ExportInput>) => {
  return await native.sheets.export({ file: input.file, to: input.to });
});
```

When the person types `/Users/ada/Games/hero/out.png` and presses Export in a sandboxed app that cannot reach that folder, the folder dialog opens at `/Users/ada/Games/hero` before `export` runs. The folder they choose is kept and the method then writes the file. If they close the dialog the method runs anyway and answers its own error. An argument typed `PathBuf`, `Option<PathBuf>` or `Vec<PathBuf>` is read this way. A path inside a record is not read this way. Neither are the arguments of a method written as `fn` without `async`.

The dialog's message names the application and the path: `Sprix FSR cannot use /Users/ada/Games/hero/out.png until you allow its folder. Choose hero to give access to it.`

That dialog cannot change the path the action was sent. A person who chooses another folder gives access to it and the method still writes to the path they typed, which is refused. A page with a path field calls `pathWithAccess` before its action and uses what it answers:

```tsx
async function onExport() {
  const to = await pathWithAccess(typed, { reason: "To write the export" });
  if (!to) return;
  setTyped(to);
  await actions.exportSheet({ file, to });
}
```

| The person | `pathWithAccess` answers |
| --- | --- |
| is not asked, since the app can use the path | the path |
| chooses the path's folder or one above it | the path |
| chooses another folder | the same file name in that folder |
| closes the dialog | `null` |

It rejects for a path directly in the home folder, a volume or the root. `pathAccess` answers whether the dialog would open and at which folder, for a line under the field while the person types.

### While the window waits for the person

The window opens the folder dialog without the page asking in two cases: a native method is called with a path the app cannot reach and an AI client calls `folders_request` (chapter 207). Until the person answers, the window shows a notice at the foot of the page, `Waiting for access to "/Users/ada/Games/hero"`.

A page that listens with `onAccessWait` shows the wait itself and the window leaves its notice out:

```tsx
useEffect(() => onAccessWait((wait) => setWaiting(wait.waiting ? wait.folders[0] : null)), []);
```

The listener is called once before the dialog opens and once after it closes, when `wait.chosen` lists the folders the person chose. The dialogs the page opens with `requestAccess` and `pathWithAccess` do not call it.

The `ticker_desktop_ts` example uses all three calls on one path field.

Signing for the store, with an Apple Distribution identity, a provisioning profile and an installer package, is not part of `fsr package` yet.

## Looking inside the dev window

`fsr dev --desktop` keeps a log of what the window and its page do in the application's `.fsr/dev/window.jsonl`. It holds each file drag step, each bridge call with its time, menu items, focus, resizes, page loads and the page's errors. The page's errors are also printed on the dev terminal. `fsr window` reaches the window from another terminal:

```sh
fsr window log app --clear                  # start clean
fsr window watch app dragover drop          # also log these page events
# drag a file onto the window
fsr window log app
fsr window look app --eval 'document.querySelectorAll(".hot").length'
```

```text
   37.402s window file-drag  step=enter x=457 y=289 paths=["/Users/me/Downloads/boom.wav"]
   37.727s window file-drag  step=drop x=485 y=175 paths=["/Users/me/Downloads/boom.wav"]
```

`look` writes a PNG of the page as the window shows it and prints what the script answered. Safari's Web Inspector can also attach to the dev window. None of this is in a packaged app. The CLI guide's "Looking inside the dev window" has every kind the log records.

## AI clients and scripts

A packaged app can be used by an AI agent or a script as well as by a person. Mark native methods `#[tool]` (chapter [207](207-ai-clients-and-the-command-line.md)) and have `main` check for `--mcp`, `tools` and `call` before it opens the window. Then the binary inside the app is the server and the command:

```sh
claude mcp add --scope user pymizer -- /Applications/Pymizer.app/Contents/MacOS/pymizer --mcp
/Applications/Pymizer.app/Contents/MacOS/pymizer call tools_measure path=photo.png target=85
```

The tools file is part of the tree `fsr package` copies in, so the packaged binary offers the same tools as the development one. The app is also scriptable: each tool is an AppleScript command and, with `[desktop] shortcuts`, a Shortcuts action, as chapter 207 shows. Started that way the binary opens no window. It runs in production and reads the machine's own `session.toml` like the window does.

With `[tools] http = true` the window also answers `/__fsr/mcp` on `server.listen` while the pages stay on `app://`. Nothing else answers on that port. The token is in the same `session.toml` under `[tools]`, made on first launch.

A sandboxed app that listens carries the `network.server` entitlement, so give the person somewhere in the window to see the port and close it. `agentPort` answers its address, its token and whether it is listening. `setAgentPort` opens or closes it and the app starts the same way next time:

```tsx
import { agentPort, setAgentPort } from "@snapfire/fsr/desktop";

const port = await agentPort();
const next = port && (await setAgentPort(!port.on));
```

Build the binary's host with `loader`, as the main above does. In the sandbox it restores the folders and files the user kept before the host reads anything. It restores them again before a tool's path argument is refused, so a folder opened in the window while the client runs is reached. A refused path fails the call with the folder to open, as chapter 207 shows.

**Use with AI Agents…** in the application menu is built from parts the page and the app's own Rust can use too. `showCommands` shows a panel of commands with a copy button each, `isSandboxed` says whether to add a note about the sandbox and `copyText` copies without a panel. An app's own setup instructions, such as installing a command line tool, are one `showCommands` call:

```tsx
import { isSandboxed, showCommands } from "@snapfire/fsr/desktop";

const note = (await isSandboxed()) ? " The tool can read only the folders you open in this window." : "";
await showCommands({
  title: "Install the Command Line Tool",
  text: `Run this in Terminal to put the tool on your PATH.${note}`,
  commands: [{ label: "Copy Command", text: installCommand }],
});
```

From Rust the same parts are `snapfire_fsr_desktop::show_commands`, `sandboxed` and `copy_text`. `shell_word` quotes a path such as `/Applications/Texture Packer FSR.app/...` for the command.

## `fsr package`

`fsr package` builds the application and assembles a signed `.app`. The `[desktop]` section names it. `identifier` is required and the rest have defaults:

```toml
[desktop]
name = "Pymizer"                     # the .app, the menu and the window title
identifier = "com.excsn.pymizer"     # CFBundleIdentifier
icon = "icon.png"                    # relative to the project root; .png or .icns
version = "1.2.0"                    # default: the crate's version, else 0.1.0
minimum_macos = "13.0"               # default: 12.0
credits = "credits.html"             # .html or .rtf, shown in the About panel; none by default
help = "help"                        # a folder of HTML pages for the help book; none by default
sandbox = true                       # sign for the App Sandbox; default false
folders = ["downloads"]              # standard folders the sandbox opens: downloads, pictures, music, movies
category = "graphics-design"         # LSApplicationCategoryType, which the Mac App Store requires
shortcuts = true                     # the #[tool] tools as Shortcuts actions; needs minimum_macos 13.0 and Xcode
```

```sh
fsr package app                                    # dist/macos/<Name>.app, signed ad hoc
fsr package app --out build/mac
fsr package app --sign "Developer ID Application: Example (TEAMID)"
```

It runs `fsr build`, builds the binary (the crate in release or `fsr-desktop`) and writes the parts before it assembles them:

```
dist/macos/
  Info.plist        the template, @VERSION@ in both version keys
  AppIcon.icns      made from the icon with sips and iconutil
  Credits.html      the credits file; Credits.rtf for an .rtf
  fsr/              the deploy tree fsr bundle writes
  Pymizer.app/
    Contents/MacOS/<binary>
    Contents/Info.plist
    Contents/Resources/AppIcon.icns
    Contents/Resources/Credits.html
    Contents/Resources/fsr/
```

The application menu on macOS holds About above Quit. About opens the system's own About panel, which shows the icon, the name and the version from `Info.plist` and the credits file below them. Links in the credits open in the browser. Keep the file short: a line or two that names the app's makers and what it is built with.

`help` names a folder of HTML pages. `fsr package` builds them into `<Name>.help` in `Contents/Resources`, indexes them with `hiutil` for the Help menu's search and names the book in `Info.plist`. The folder holds `index.html` for the book to open on, beside the pages it links to. A folder of `*.lproj` folders gives one book per language, each with its own `index.html`. Each page names itself for the search with `<meta name="AppleTitle" content="Export sounds">`.

Help Viewer keeps a copy of each book under its id and the app's version. It opens that copy from then on. A book changed while the version stays the same shows the old pages on a machine that opened it before.

An ad hoc signature runs on the machine that made it. `--sign` with a Developer ID signs under the hardened runtime with a secure timestamp, which notarization needs. A signature that fails leaves no app in `dist/macos`. It runs the checks of chapter 304 first. `--no-doctor` skips them.

## Releasing

`release_app` releases the app `fsr package` built. It signs it again with your Developer ID for a notarized dmg and a Homebrew cask. For the Mac App Store it signs it with your App Store identities instead. It keeps the entitlements the app was signed with, so the sandbox, the scripting dictionary and the Shortcuts actions all survive the release. Its config is `.release_app/config.toml` in the app's repository:

```toml
name = "notes"
version_package = "notes"

[bundle]
name = "Notes.app"
identifier = "com.example.notes"
app = "dist/macos/Notes.app"

[store]                              # the Mac App Store
profile = ".release_app/notes.provisionprofile"

[homebrew]                           # the dmg on GitHub and its cask; leave out for a store-only app
repo = "example/notes"
tap = "example/homebrew-tap"
cask = "packaging/notes.rb"
```

```sh
fsr package app
release_app build                  # the notarized dmg and the cask
release_app store build            # the App Store package; needs [desktop] sandbox = true
release_app store upload
```

`release_app check` fails when the app was built at another version than the crate's, so run `fsr package app` after a version bump.

## A worked example: Pymizer

[Pymizer](https://www.excsn.com/apps/pymizer) is an image compressor built this way. It shows an image and its compressed version side by side under a divider. It encodes with ten codecs, MozJPEG, WebP, AVIF, JPEG XL and WebP 2 among them. It works through a folder of images in one go. The interface is TypeScript and React. The codecs are Rust and C/C++ libraries running in the host's process. Its source is not public, so this section shows the parts that matter here.

Its `[desktop]` section names the app and the files Finder opens with it:

```toml
[desktop]
name = "Pymizer"
identifier = "com.excsn.pymizer"
icon = "icon.png"
credits = "credits.html"

[[desktop.documents]]
name = "Image"
extensions = ["png", "jpg", "jpeg", "webp", "avif", "gif", "bmp", "tif", "tiff", "qoi", "jxl", "wp2"]

[[desktop.documents]]
name = "Photoshop document"
extensions = ["psd", "psb"]
```

Its `main` is the one under "An application with a crate opens its own window". It registers a native, `studio`, that holds the open files and runs the encoders. It also registers plain handlers that answer image bytes, because the page shows the original and the result through `<img>` tags:

```rust
let host = builder
  .native("studio", studio.clone())
  .handler("GET", "/files/side/{side}", move |ctx, _| files::shown(shown.clone(), ctx))
  .handler("GET", "/files/thumb/{id}", move |ctx, _| files::thumb(thumb.clone(), ctx))
  .handler("POST", "/files/upload", move |_, input| files::upload(upload.clone(), input))
  .build()?;
```

The page uses the bridge for every file it touches. Each call has a browser fallback, so `fsr dev app` in a browser runs the same page:

| What the user does | In the app | In a browser |
| --- | --- | --- |
| Open files | `openFile({ multiple: true, filters })`, then the paths go to the studio | a hidden `<input type="file">` and an upload |
| Open a folder | `openFolder(...)`; the host lists the images in it | a folder `<input>` |
| Open with Pymizer in Finder | `onOpenFiles` | not offered |
| Save a result | `saveFile({ name, directory, filters })`, then `showInFolder` | the host writes it beside the original |
| Export every file | `openFolder(...)` for the destination | a new folder in Downloads |

The host reads and writes the files itself. The page only passes paths, so even a folder of large Photoshop files never crosses the bridge as bytes.

The signed app is 45 MB with all ten codecs in it. With 252 images open it used about 177 MB, because the studio keeps at most four decoded images and decodes its neighbours ahead of time.

## Lab

Package the notes example and open a note with it from the command line:

```sh
cd fsr/examples/notes_desktop_ts
fsr package app
codesign --verify --strict --verbose=1 dist/macos/Notes.app
open dist/macos/Notes.app --stderr /tmp/notes.log --args --verbose
open -a "$PWD/dist/macos/Notes.app" app/notes/welcome.md
grep 'path=' /tmp/notes.log
```

The last line shows the request the page's `onOpenFiles` handler made with the note's path. Then watch the read-only tree fail: the note list answers with an error, because `app/notes/` is a `[files]` root and the app's tree does not carry it. The example's README says where to place the notes inside the app to make it read them.
