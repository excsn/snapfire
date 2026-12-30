# 207. AI clients, scripts and the command line

The question this chapter answers: how does an AI agent, a script or a person at a terminal call what an application does, without a second implementation of it?

**For:** everyone. App developers mark the methods. Platform developers run the transports.

## One mark, three ways in

A native method (chapter [201](201-graduating-to-rust.md)) is already typed from its Rust signature for the page. Mark it `#[tool]` and it is also offered outside the page:

- **MCP over stdio**: an AI client such as Claude Code or Claude Desktop starts the application's binary and calls its tools over standard input and output.
- **MCP over HTTP**: a client reaches a running application at `/__fsr/mcp` with a bearer token.
- **The command line**: `<binary> tools` lists the tools and `<binary> call <tool> key=value...` calls one.
- **AppleScript**, in a packaged desktop app: each tool is a command in the app's scripting dictionary.
- **Shortcuts**, in a packaged desktop app with `[desktop] shortcuts`: each tool is an action.

MCP is the Model Context Protocol, the way AI clients find and call tools. All of them run the same method the page calls through `ctx.native`. Nothing is written twice and nothing can drift, because the build reads the tool's description and schemas from the same source as the page's TypeScript declarations.

## Marking a method

```rust
use snapfire_fsr_macros::{Record, native, tool};

#[derive(Record)]
pub struct Measured {
  pub size: f64,
  pub score: f64,
  pub error: String,
}

#[derive(Clone, Default)]
pub struct Tools;

#[native]
impl Tools {
  /// Encodes the image at `path` and scores it, writing nothing.
  ///
  /// `target` is the lowest score to accept, -1 for none.
  #[tool(read_only)]
  pub async fn measure(&self, path: String, target: f64) -> Measured {
    todo!()
  }

  /// Writes the encode beside the source.
  #[tool(destructive)]
  pub async fn compress(&self, path: String) -> Measured {
    todo!()
  }
}
```

`fsr build` writes `generated/tools.json` from the marks:

| From | Becomes |
| --- | --- |
| the module and the method, `tools` and `measure` | the tool's name, `tools_measure` |
| the doc comment | the tool's description, which the AI reads to decide when to call it |
| the arguments | the input schema, each by its camelCase name; an `Option` is optional |
| a `PathBuf` argument or field | a string in the `path` format, checked before the call |
| a record answer | the output schema, field docs included |
| `read_only`, `destructive`, `idempotent` | the hints a client uses to ask before a call that changes something |

Write the doc comment for a reader who has never seen the app. It is the only thing the AI knows about the tool besides the schemas. Say what the arguments mean, what a value like -1 stands for and what the tool changes.

A record with a non-empty `error` field is reported as a failed call, the same convention the page reads. So is a call with an argument of the wrong type.

Register the module as usual. A method without the mark stays the page's own.

```rust
Host::from(...).native("tools", Arc::new(Tools))
```

## Serving over stdio

An application with a crate answers MCP when its binary is started with `--mcp`. Nothing else may write to standard output meanwhile, so check for it before printing anything:

```rust
fn main() -> Result<(), Box<dyn std::error::Error>> {
  let builder = Host::from(snapfire_fsr_desktop::loader(env!("CARGO_MANIFEST_DIR"))?)?;
  let host = Arc::new(builder.native("tools", Arc::new(Tools)).build()?);
  let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;

  let args: Vec<String> = std::env::args().skip(1).collect();
  match args.first().map(String::as_str) {
    Some("--mcp") => return Ok(runtime.block_on(host.serve_mcp_stdio())?),
    Some("tools" | "call") => {
      match runtime.block_on(snapfire_fsr_host::tools::command(&host.tools(), &args)) {
        Ok(text) => println!("{text}"),
        Err(why) => {
          eprintln!("{why}");
          std::process::exit(1);
        }
      }
      return Ok(());
    }
    _ => {}
  }
  // the window or the server, as chapter 500 shows
  Ok(())
}
```

Then point the AI client at the binary. For Claude Code:

```sh
claude mcp add --scope user pymizer -- /Applications/Pymizer.app/Contents/MacOS/pymizer --mcp
```

During development point it at `target/debug/<name>` after `fsr build`, which writes the tools file the binary reads.

A packaged app shows its users the same setup. On macOS, an app with tools has **Use with AI Agents…** under About in its application menu. It opens a panel with the Claude Code command in a monospaced box and buttons that copy it and the `mcpServers` entry for other clients. Both name the binary the app runs from.

Outside the App Sandbox the panel also has **Connect Claude Code**, **Connect Claude Desktop** and **Connect Codex**. Each writes the server into that client's own settings and says what to do next, such as restarting Claude Desktop. An entry that already starts the same binary is pointed at this copy of the app rather than added twice. From Rust the same is `connect(Client::ClaudeDesktop, name, &exe, &Places::here())`.

A sandboxed app's panel has only the copy buttons, since the sandbox keeps it from writing another app's settings. It adds what the tools reach: the folders `[desktop] folders` gave the app and the files and folders opened in its window.

The panel is built from parts an app can use for its own setup instructions, such as installing a command line tool. From the page, `showCommands` shows a panel of commands to copy and `isSandboxed` says whether to add the sandbox note. `copyText` copies one text without a panel. From Rust, `snapfire_fsr_desktop` has the same as `show_commands`, `sandboxed` and `copy_text`, with `shell_word` to quote a path for a shell:

```tsx
await showCommands({
  title: "Install the Command Line Tool",
  text: "Run this in Terminal to put the tool on your PATH.",
  commands: [{ label: "Copy Command", text: installCommand }],
});
```

`[tools]` in `fsr.common.toml` names the server, tells the client what the tools are for and can hand it the app's usage guide. All three are optional:

```toml
[tools]
name = "Pymizer"              # default: [desktop] name, else "fsr"
instructions = "Compresses images on this machine. Scores are SSIMULACRA2: 90 and up looks identical."
guide = "README.USAGE.md"     # relative to the project directory
```

The version a client sees is `[desktop] version`, the same one `fsr package` writes into the app.

`guide` names a Markdown file. `fsr build` splits it at its `##` and `###` headings and writes the chapters into `generated/tools.json`, so the packaged app carries them without the file. The server then offers a read-only `guide` tool beside the app's own and adds a line about it to the instructions. With no argument it answers the chapter titles. With `chapter`, a title in any case, it answers that chapter's text:

```sh
pymizer call guide
pymizer call guide "chapter=Choosing a Codec"
```

A file that is missing or has no `##` or `###` heading stops the build.

The guide's last chapter is `Tools`, every tool with the first sentence of its description and its arguments, made from the tools the app offers when it runs. It cannot fall behind them. A guide with its own `Tools` chapter keeps that one.

## Serving over HTTP

A running application can serve the tools at `/__fsr/mcp`. It is off unless the configuration turns it on. It needs a token:

```toml
[tools]
http = true
token = "..."                 # required with http; keep it out of committed files
```

Without a token the server refuses to start and names `tools.token`. Stdio and the command line do not serve HTTP, so `--mcp`, `tools` and `call` still work.

A client sends the token as `Authorization: Bearer <token>` and POSTs one JSON-RPC message at a time. The answer is JSON. There is no event stream, so a GET is refused. A request carrying an `Origin` other than `localhost`, `127.0.0.1` or `[::1]` is refused, so a web page open in the user's browser cannot reach the tools.

A packaged desktop app serves its pages through `app://` with no port. With `http = true` it opens `server.listen` for `/__fsr/mcp` alone and every other path there answers 404. Its token is made on first launch and kept in `~/Library/Application Support/<name>/session.toml` beside the session key, readable by its owner alone. The configuration reads that file over anything the app shipped. The page reads the port with `agentPort` and closes or opens it with `setAgentPort`, as chapter [500](500-desktop-apps.md) shows.

## Inside the App Sandbox

A sandboxed desktop app can read only what the user chose. The binary an AI client starts is sandboxed too, so it reads a path the client passes only when it is inside a folder or a file the user kept in the window. Chapter [500](500-desktop-apps.md) covers keeping them.

An AI client does not have to guess where it may work. A sandboxed app built with `loader` offers one more tool, `folders`, and tells the client on connecting to work in what it lists:

```json
{"name": "folders", "arguments": {}}
```

```json
{
  "folders": ["/Users/ada/Pictures", "/Users/ada/Art"],
  "files": [],
  "note": "Work in these. To use another folder, call `folders_request` with the paths you need."
}
```

The list holds the folders `[desktop] folders` gave the app and what the user kept in the window, read again on every call.

The client asks for anything else with `folders_request`. It takes the files and folders it needs and a few words for the user. A path may be one that is not written yet:

```json
{"name": "folders_request", "arguments": {"paths": ["/Users/ada/Games/hero/walk.png", "/Users/ada/Games/hero/out"], "reason": "To export the hero's sheets"}}
```

The open window shows its folder chooser at `/Users/ada/Games/hero` with the reason in its title, keeps what the user chooses and the tool answers which paths the app can use now:

```json
{
  "granted": ["/Users/ada/Games/hero/walk.png", "/Users/ada/Games/hero/out"],
  "missing": [],
  "note": "Pymizer can use every one of these now."
}
```

With no `reason` the chooser says which application cannot use which path. While it is open the window's page shows `Waiting for access to "/Users/ada/Games/hero"`. A page can draw its own line instead with `onAccessWait` (chapter 500).

The user is asked once for each folder, never for a folder inside another one asked for and never for a whole home folder, a volume or the disk. A path the app already reaches asks nothing. The call waits up to two minutes for the user. A tool refused a path names `folders_request` in its refusal, so a client can ask and call the tool again.

With the app closed, `folders_request` opens it and the chooser shows in its window. The two minutes start once the window is there. When the app does not open within 30 seconds the call answers that the app is not open and has to be opened by hand. Only `folders_request` opens the app: a tool refused a path answers its refusal and no window comes up.

Type a path argument as `PathBuf`. A record field that holds a path takes the same type:

```rust
#[tool(read_only)]
pub async fn measure(&self, path: PathBuf, target: f64) -> Measured {
  todo!()
}
```

The host checks every such path before the method runs. A path not written yet is checked through the folder it goes in. When one is refused, a binary built with `loader` restores the kept folders and files again, which picks up one the user opened in the window after the client started it. A path still refused fails the call without running the method. The AI reads which folder to open:

```text
`/Users/ada/Art/hero.png` is outside the folders Pymizer can reach. Open `/Users/ada/Art` in Pymizer's window, then call the tool again.
```

When the app already reaches a folder, the refusal names it first so the client can carry on there:

```text
`/Users/ada/Art/hero.png` is outside the folders Pymizer can reach. It can reach `/Users/ada/Pictures`. Work there. To use `/Users/ada/Art` as well, ask the user to open it in Pymizer's window, then call the tool again.
```

## The command line

The same tools answer a terminal, with no AI client and no JSON-RPC:

```sh
$ pymizer tools
tools_measure  Encodes the image at `path` and scores it, writing nothing.
  path=<string>
  target=<number>
tools_compress  Writes the encode beside the source.
  path=<string>

$ pymizer call tools_measure path=photo.png target=85
{
  "size": 7704,
  "score": 85.6,
  "error": ""
}
```

Each value is read as the input schema types it: a number, `true` or `false`, the text itself for a string and JSON for an array or an object. A missing argument, an unknown one or a value of the wrong type is refused before the call. A failed call prints its error to standard error and exits 1.

## AppleScript

A packaged desktop app with tools is scriptable. `fsr package` writes `Tools.sdef` from the tools file and sets `NSAppleScriptEnabled` and `OSAScriptingDefinition` in its `Info.plist`. Each tool is a command named by its method in words, with a labelled parameter per argument:

```applescript
tell application "Pymizer"
  measure path "/Users/me/photo.png" settings "{\"codec\":{\"kind\":\"avif\"}}" target 85
end tell
```

| In the tool | In the script |
| --- | --- |
| `tools_replace_all` | the command `replace all`; `tools replace all` when two modules share the method name |
| `decodingSpeed: f64` | the parameter `decoding speed`, a real |
| a string, a bool | text, a boolean |
| an array or an object | text holding JSON |

The command answers the tool's result as JSON text. A failed call raises error -10000 with the result as its message, so `try` catches it. Script Editor's Open Dictionary shows the commands with their descriptions.

The app is launched first when it is not open. The command arrives on the window's thread and waits there suspended while its tool runs off that thread, so the window keeps drawing and a tool that needs the window can use it. macOS asks the user once before another app may script it.

## Shortcuts

`[desktop] shortcuts = true` makes each tool an action in the Shortcuts app. App Intents arrived in macOS 13, so the app needs `minimum_macos = "13.0"` or later. `fsr package` needs Xcode for this:

```toml
[desktop]
minimum_macos = "13.0"
shortcuts = true
```

`fsr package` then does three things:

1. It writes one Swift App Intent per tool into `dist/macos/Intents/` and compiles it. Each is named and described like the AppleScript command.
2. It builds the binary with `cargo rustc` so the compiled intents are linked into it. Only the binary relinks.
3. It runs Xcode's App Intents metadata processor into `Metadata.appintents`, which the app carries in `Contents/Resources`.

| In the tool | In the action |
| --- | --- |
| a string, a number, a bool | Text, Number, Boolean parameters |
| an argument that is an `Option` | an optional parameter |
| an array or an object | Text holding JSON |
| the result | Text holding the result's JSON, which the next action can read with Get Dictionary from Input |
| a failed call | an error that stops the shortcut, with the failure's text |

The action runs in the app, which Shortcuts opens when it is not running. Inside the App Sandbox a path passed as text is readable only inside a remembered folder.

## Looking at the window

A tool can answer with a picture of the window, so an AI client sees what the person sees. `snapfire_fsr_host::window::look` takes the page as the window shows it, with what a script answers in the page:

```rust
#[tool(read_only)]
pub async fn look(&self) -> Looked {
  match snapfire_fsr_host::window::look(Some("document.title")).await {
    Ok(look) => written(look.picture, look.width, look.height, look.page),
    Err(why) => failed(why),
  }
}
```

`look.picture` is a PNG at the window's size. In a packaged app the window in the same process takes it. Under `fsr dev --desktop` the window is in the dev loop's process and the server asks it across, in either `[desktop] serve` mode. With no window, such as over `--mcp` or for a browser, it fails with a reason that starts `no window`. `examples/ticker_desktop_ts` has a `look` tool and a script that calls it every way.

## What a client is told

| Request | Answer |
| --- | --- |
| `initialize` | the protocol version the client asked for when the server speaks it (2025-11-25, 2025-06-18, 2025-03-26 or 2024-11-05), else the newest; `serverInfo` and `instructions` |
| `tools/list` | every marked method with its schemas and hints |
| `tools/call` | the answer as `structuredContent` and as JSON text, `isError` set as above |
| `ping` | an empty result |
| anything else | method not found |

The tools do not change while the application runs, so the server does not announce changes.

## Lab

Mark a method in an application with a crate, build and ask for the tools by hand:

```sh
fsr build app
cargo build
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' | target/debug/<name> --mcp
target/debug/<name> tools
```

Then remove the doc comment from the method and build again. The tool is still listed, with no description. Ask an AI client to use it and see how much worse it guesses.
