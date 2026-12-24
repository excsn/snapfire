# ticker_desktop_ts

A backend that pushes to its page. It sends a word a second to a socket topic and publishes a live topic every fifth word. The page shows each word as it arrives and never asks for one. A panel under the ticker asks the backend a question that takes three seconds to answer. The page is shown at once with a placeholder in the panel and the answer fills in when it comes.

Sockets, live topics and the panel work the same in a browser and in the desktop window. In a browser the socket is a WebSocket, the live topic is an event stream and the panel arrives at the end of a response that streams. In the desktop window the page is served over `app://`, which has no WebSocket upgrade and cannot stream a response, so the window carries all three over its own bridge. The page's code is the same in both: `socket()` and `live()` from `@snapfire/fsr/client` and a `loading.tsx` beside the panel.

| It shows | Where |
| --- | --- |
| A backend pushing rows to a socket topic | `Ticker::run` in `src/lib.rs`, with `host.sockets().push` |
| What the application makes of what a page sends | `Ticker::on` in `src/lib.rs`, given to `.socket(...)` in `src/main.rs` |
| A page showing each row as it arrives and sending one back | `socket("ticker", ...)` in `app/src/main.ts` |
| A live topic published by the backend and followed by the page | `host.publish` in `src/lib.rs` and `live(["clock"], ...)` in `app/src/main.ts` |
| A panel that fills in after the page is shown | `app/routes/slots/tally`: `page.loader.ts` asks the backend, `loading.tsx` is shown meanwhile |
| The slow answer | `almanac` in `src/lib.rs`, given to `.services_over(...)` in `src/main.rs`, declared in `app/clients/almanac.openapi.json` |
| A second page reached without loading a new document | `app/routes/about/page.tsx` |
| One binary that serves a browser or opens its own window | `src/main.rs` |
| Sockets in the window | the `ws` feature of `snapfire_fsr_desktop` in `Cargo.toml` |
| Tools an AI client, a script, AppleScript and Shortcuts call | `Tools` in `src/lib.rs`, given to `.native(...)` in `src/main.rs` |
| A picture of the window for a tool | `Tools::look` in `src/lib.rs`, with `snapfire_fsr_host::window::look` |

## Run it in a browser

```sh
fsr build ticker_desktop_ts/app
cargo run -p ticker_desktop_ts
```

Open `http://127.0.0.1:32250`. The list grows by a word a second, the line above it counts them and the `clock` line changes every five seconds. Start over sends a row to the backend, which starts the count again for every open page. The panel at the bottom says the backend is counting, then says how many words it had pushed. About this page goes to a second page without loading a new document and the panel fills in again there.

## Run it in the desktop window

`fsr package`, from an `fsr` built with the `desktop` feature, builds the crate in release and writes the app:

```sh
cd ticker_desktop_ts
fsr package app
open dist/macos/Ticker.app
```

The window shows the same page doing the same thing. Nothing listens on a port.

To see what the window does, run the app's binary with `--verbose`:

```sh
dist/macos/Ticker.app/Contents/MacOS/ticker_desktop_ts --verbose
```

It prints a line for each request, for each socket, stream and body the page opens and for what the page says it showed:

```text
app: GET / cookie=- -> 200 set=-
app: push / -> open 1
app: push /_sf/socket?topic=ticker -> open 2
app: push /_sf/live?topics=clock -> open 3
app: push / -> closed 1 ended
ticker: connection 0 showed the tally 7 ms after the backend counted it
ticker: connection 0 showed word Int(3) 2 ms after it was pushed
```

`push / -> open 1` is the page asking for what its own document goes on to write, which is the panel. It closes when the panel has arrived. After the page and its scripts have loaded there are no more request lines until a link is followed: the words arrive without the page asking.

## Develop it in the window

`config/fsr.common.toml` says `serve = "scheme"`, so `fsr dev` opens the same window a packaged app has while it rebuilds on every change:

```sh
cd ticker_desktop_ts
fsr dev app --desktop
```

The page is on `app://localhost` and the window carries its socket, its live topic and its panel, as in the packaged app. Change `src/lib.rs` and the dev loop replaces the server while the window stays open. The page's socket closes and opens again on the new server.

## Call it from a script or an AI client

Three methods of `Tools` in `src/lib.rs` are marked `#[tool]`: `pushed` answers how many words were pushed, `start_over` starts the count again and `look` writes a PNG of the window. The page never calls them. They are for everything outside it:

```sh
cargo run -p ticker_desktop_ts -- tools
cargo run -p ticker_desktop_ts -- call ticker_pushed
```

`--mcp` serves them to an AI client over standard input and output. A packaged `Ticker.app` also has them as AppleScript commands and Shortcuts actions, since `config/fsr.common.toml` sets `[desktop] shortcuts`:

```applescript
tell application "Ticker" to look
```

`look` asks the window for its picture through `snapfire_fsr_host::window::look`. The window takes it on its own thread, so an AppleScript command calling `look` leaves that thread free while it waits. Under `fsr dev app --desktop` the window is in the dev loop's process and the server asks it across.

`exercise.sh` calls every tool every way against the packaged app: the command line, MCP over HTTP with a token it makes up and AppleScript. Package the app, then run it:

```sh
fsr package app
./exercise.sh
```

macOS asks once before Terminal may script Ticker. The Shortcuts actions are under Ticker in the Shortcuts app.

## The backend's side

The socket handler answers what a page says with rows and decides who gets them:

```rust
pub fn on(&self, who: &Who, on: On) -> Reply {
  match on {
    On::Joined => Reply::sender([Row::new("count", Value::Int(self.count().into()))]),
    On::Said(row) if row.key == "reset" => {
      self.count.store(0, Ordering::SeqCst);
      Reply::everyone([Row::new("count", Value::Int(0))])
    }
    _ => Reply::default(),
  }
}
```

Pushing needs no connection to answer to:

```rust
host.sockets().push(TOPIC, self.next());
host.publish(CLOCK);
```

## The page's side

```ts
const ticker = socket("ticker", {
  onOpen: () => show("link", "connected"),
  onClose: () => show("link", "reconnecting"),
  onRow: (key, value) => {
    if (key === "count") ticker.send("seen", Number(value));
  },
});

live(["clock"], { onTopic: () => show("clock", "published") });
```

`socket()` opens the topic again when the connection drops. In the desktop window that also happens when the page falls far behind what was pushed: the window closes the socket and the page joins again, which the backend hears as `On::Joined`.

## Test it

```sh
cargo test -p ticker_desktop_ts
```

The first test opens the topic with `Host::pipe`, as the desktop window does. It checks what a page is told when it joins, hears a word and starts the count over. The second reads the page's response a frame at a time and checks the page is written before the backend has counted.
