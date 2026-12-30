# snapfire_fsr_desktop

A SnapFire FSR host in a native window over the system webview: WebKit on macOS and Linux, WebView2 on Windows. The window serves the host in process through `app://localhost`, with no port for another program to reach.

Desktop mode is experimental and tried on macOS only. The Windows and Linux code has not been built or run.

## What it gives an application

- **A window from the application's own `main`.** `Desktop::from_config(...).run(host)` opens an `Arc<Host>` the application built, with its `.native(...)` modules and `.handler(...)` routes.
- **A menu bar the page composes.** The default bar is the application's menu with About and Quit, then Edit and History. A page reads it with `defaultMenus` and sets the whole bar with `setMenus`, mixing its own items with standard ones such as About, Copy or Minimize. A menu marked as Help gets the system's search field. Its help item opens the help book `[desktop] help` packages.
- **A window sized for the screen it opens on.** `[desktop] width` and `height` take pixels or a share of the screen, such as `"90%"`. `center` opens it in the middle. With `remember`, the default, it opens where it closed, its size and place kept in the app's data directory.
- **The bridge `@snapfire/fsr/desktop` calls.** The system's open, folder and save dialogs, Show in Finder, links opened in the system's browser and the clipboard.
- **Folders and files kept across launches.** In the App Sandbox a folder or file the user chose is kept as a bookmark and restored at the next launch. `requestAccess` asks for the folders holding a list of paths the app cannot read, such as the sprites a project names. `pathWithAccess` asks for the folder of a path the person typed and answers the path to use. The window shows a notice while it waits for an answer nobody on the page asked for. A page draws its own with `onAccessWait`.
- **Parts for an app's own panels.** The AI agents panel is a `CommandsPanel` shown with `show_commands`. An app shows its own the same way, with `shell_word` to quote a command, `sandboxed` and `copy_text`. The page reaches them as `showCommands`, `isSandboxed` and `copyText`.
- **Live topics, sockets, loading boundaries and streamed responses in the window.** A page inside the window follows `/_sf/live` topics and opens `/_sf/socket` topics as it does in a browser. A route behind `loading.tsx` shows its fallbacks first and fills in. A `fetch` whose response is still being written reads it as it arrives. The window carries all four over its bridge, since `app://` cannot stream or upgrade. Sockets need the `ws` feature. `fsr dev --desktop` serves the window the same way when the application says `serve = "scheme"`, with the window kept open while the server is replaced.
- **Files opened from Finder.** Open With, a drop on the Dock icon, a double-click and the files named at launch reach the page's `onOpenFiles`.
- **A host that finds itself inside a `.app`.** `loader(env!("CARGO_MANIFEST_DIR"))` reads the project in development and the deploy tree under `Contents/Resources/fsr` once packaged, with a session key of the machine's own.
- **AI clients and scripts.** Native methods marked `#[tool]` are tools an AI client calls through the app's binary over stdio. Outside the App Sandbox the AI agents panel connects Claude Code, Claude Desktop and Codex with one click each. A tool can answer with a picture of the window through `snapfire_fsr_host::window::look`, so the client sees what the person sees. An AppleScript command waits for its tool off the window's thread, so the window stays responsive. A `PathBuf` argument the sandbox refuses fails the call and names `folders_request`, the tool that has the window ask the person for the folder. With `[tools] http` the window also answers `/__fsr/mcp` on loopback, with a token made per machine and kept beside the session key.
- **`fsr-desktop`**, with the `stock` feature: the stock host in a window, the binary `fsr package` puts in an app with no crate.

## Opening the host in a window

```rust
use std::sync::Arc;

use snapfire_fsr_desktop::Desktop;
use snapfire_fsr_host::Host;

fn main() -> Result<(), Box<dyn std::error::Error>> {
  let builder = Host::from(snapfire_fsr_desktop::loader(env!("CARGO_MANIFEST_DIR"))?)?;
  let desktop = Desktop::from_config(builder.config());
  let host = Arc::new(builder.build()?);

  if snapfire_fsr_desktop::packaged_name().is_some() {
    desktop.run(host)?;
    return Ok(());
  }

  let listen = host.listen().to_owned();
  tokio::runtime::Builder::new_multi_thread().enable_all().build()?.block_on(host.serve(&listen))?;
  Ok(())
}
```

`run` must be called on the main thread on macOS, so `main` is not `#[tokio::main]`. The host's requests run on a runtime the window makes; `run_on` takes one the application made itself. `fsr dev --desktop` runs the binary as a server and opens the window itself, so the binary opens its own window only from inside a `.app`.

## Packaging

`fsr package app`, from an `fsr` built with the `desktop` feature, builds the crate in release and writes `dist/macos/<Name>.app`, signed ad hoc. The `[desktop]` section names it:

```toml
[desktop]
name = "Notes"
identifier = "com.example.notes"
icon = "icon.png"

[[desktop.documents]]
name = "Note"
extensions = ["md", "txt"]
```

The page takes the files macOS opens with the app:

```ts
import { onOpenFiles } from "@snapfire/fsr/desktop";

onOpenFiles((paths) => console.log(paths));
```

The fsr guide's [chapter 500](../docs/guide/500-desktop-apps.md) walks through a desktop app end to end. The CLI's usage guide has the packaging chapter and `API_REFERENCE.md` has the surface.

## License

MPL-2.0.
