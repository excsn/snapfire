# Usage Guide: snapfire_compiler_wire

How a framework compiler plugin speaks to `snapfirec` and what `snapfirec` promises it.

## Table of Contents

* [Core Concepts](#core-concepts)
* [Quick Start](#quick-start)
* [Announcing the Plugin](#announcing-the-plugin)
* [Answering a Batch](#answering-a-batch)
* [Reporting a Diagnostic](#reporting-a-diagnostic)
* [Asking for a Sibling File](#asking-for-a-sibling-file)
* [Describing a Component](#describing-a-component)
* [Hosting a Plugin](#hosting-a-plugin)
* [Being Found and Kept](#being-found-and-kept)
* [Driving the Compiler](#driving-the-compiler)
* [Naming a CSS Module's Classes](#naming-a-css-modules-classes)
* [Error Handling](#error-handling)

## Core Concepts

* **Plugin**: a separate executable, `snapfirec-<ext>`, that turns one source extension into a JavaScript or TypeScript module and, when the source has them, styles.
* **Worker**: the plugin process, spawned once per build and kept across rebuilds; every unit reaches it over a pipe.
* **Protocol**: the version number both sides carry as `PROTOCOL`. A `Hello` naming another is refused.
* **Hello**: the first line the plugin writes, saying what it is and what it compiles, after it has booted whatever it needs.
* **Request**: one batch of units, one line, with an id the response repeats.
* **Unit**: one source: where it is, what to call it in a diagnostic, its text, the build's options and any sibling files the plugin asked for.
* **Outcome**: what one unit became: compiled, failed with diagnostics or in need of files.
* **Compiled**: the module, its dialect, its styles, the specifiers it found that the source did not contain and any warnings.
* **Diagnostic**: structured, with a severity, a message and a place, so every plugin's errors print alike.
* **Options**: production, source maps and minification as the build asked for them.

## Quick Start

A worker in full: boot, announce, then answer until stdin closes.

```rust
use std::io::{BufRead, Write};
use snapfire_compiler_wire::{Compiled, Diagnostic, Hello, Kind, Lang, Outcome, Request, Response, PROTOCOL};

fn main() {
  let stdout = std::io::stdout();
  let mut out = stdout.lock();
  let hello = Hello {
    protocol: PROTOCOL,
    name: "vue".to_owned(),
    version: env!("CARGO_PKG_VERSION").to_owned(),
    compiler: "@vue/compiler-sfc 3.5.44".to_owned(),
    extensions: vec![".vue".to_owned()],
  };
  writeln!(out, "{}", serde_json::to_string(&hello).unwrap()).unwrap();
  out.flush().unwrap();

  for line in std::io::stdin().lock().lines() {
    let request: Request = serde_json::from_str(&line.unwrap()).unwrap();
    let results = request.units.iter().map(|unit| match request.kind {
      Kind::Compile => compile(unit),
      Kind::Describe => Outcome::Failed { diagnostics: vec![Diagnostic::error("this plugin only compiles").at(unit.filename.clone(), None, None)] },
    }).collect();
    writeln!(out, "{}", serde_json::to_string(&Response { id: request.id, results }).unwrap()).unwrap();
    out.flush().unwrap();
  }
}

fn compile(unit: &snapfire_compiler_wire::Unit) -> Outcome {
  Outcome::Ok(Compiled { js: format!("export default {:?};", unit.source), lang: Lang::Js, ..Compiled::default() })
}
```

## Announcing the Plugin

`Hello` is written once, before anything is read and after the plugin has booted its compiler, so a host that has read the greeting knows the worker is ready rather than merely running.

```rust
let hello = Hello { protocol: PROTOCOL, name: "vue".to_owned(), version: "0.1.0".to_owned(), compiler: "@vue/compiler-sfc 3.5.44".to_owned(), extensions: vec![".vue".to_owned()] };
```

`name` is the extension without its dot, since the binary is found as `snapfirec-<name>`. `version` and `compiler` are half of the host's cache key, so a plugin that upgrades its compiler changes `compiler` and every cached compile misses once.

## Answering a Batch

A request carries units of one extension and an id. The response repeats the id and carries one outcome per unit, in order; a response with another id or another count is refused by the host.

```rust
let results: Vec<Outcome> = request.units.iter().map(|unit| match compile_one(unit) {
  Ok(compiled) => Outcome::Ok(compiled),
  Err(diagnostics) => Outcome::Failed { diagnostics },
}).collect();
let response = Response { id: request.id, results };
```

A unit that fails does not fail the batch. The host prints its diagnostics, marks the build failed and still writes what the other units became.

`Compiled::lang` says what dialect `js` is in. A plugin whose framework allows typed script blocks hands the types straight through as `Lang::Ts` and lets the build strip them, since the build already has a TypeScript front end.

## Reporting a Diagnostic

A diagnostic is structured. The host prints it with the build's own prefix, so three plugins' errors read as one tool's.

```rust
use snapfire_compiler_wire::Diagnostic;

let refused = Diagnostic::error("Element is missing end tag.").at("src/Card.vue", Some(3), Some(5));
let tip = Diagnostic::warning("v-for on a component without a key").at("src/Card.vue", Some(7), None);
```

An `Outcome::Failed` carries at least one diagnostic; an `Outcome::Ok` may carry warnings in `Compiled::diagnostics`, which the host prints without stopping.

A framework that names its warnings puts the name in `code`. `fsr lint` reports a Svelte warning with `code` set to `a11y_missing_attribute` as `svelte/a11y-missing-attribute`.

```rust
let mut warning = Diagnostic::warning("`<img>` element should have an alt attribute").at("src/Card.svelte", Some(4), Some(3));
warning.code = Some("a11y_missing_attribute".to_owned());
```

## Asking for a Sibling File

A plugin never opens a file. When a block names one, `<style src="./card.css">`, the plugin answers with what it needs, by the specifier as written:

```rust
if unit.files.get("./card.css").is_none() {
  return Outcome::Needs { files: vec!["./card.css".to_owned()] };
}
let css = &unit.files["./card.css"];
```

The host reads each file relative to the unit's `path`, sends the unit again with `files` filled and records the file as a dependency of the source, so a change to it recompiles the component. A unit that asks twice has failed. Name the specifier in `Compiled::deps` too, so the build knows what the source reached for.

## Describing a Component

A request whose `kind` is `Describe` asks for the component as the framework's parser reads it, before anything is compiled, for a host that lowers the component to markup of its own rather than shipping it. The answer is `Outcome::Described`: the template as a tree in the plugin's own shape, the script block with where it starts, how the template reads each name the script binds and the scope attribute of a scoped style. The refusals are the compile's, `Failed` and `Needs`. A plugin that can read a component's script but not its template answers `Described` with the script, no template and an `Error` diagnostic saying why: the host follows what the script imports and keeps the component foreign with that reason.

```rust
use snapfire_compiler_wire::{Described, Lang, Outcome, Script};

fn describe(unit: &snapfire_compiler_wire::Unit) -> Outcome {
  Outcome::Described(Described {
    template: Some(serde_json::json!({ "children": [] })),
    script: Some(Script { content: "const n = 1;".to_owned(), lang: Lang::Js, line: 2, column: 1, setup: true, plain: false }),
    bindings: [("n".to_owned(), "setup-const".to_owned())].into_iter().collect(),
    scope: None,
    slotted: false,
    deps: Vec::new(),
    diagnostics: Vec::new(),
  })
}
```

The wire carries the template as JSON and does not read it: the plugin's documentation says what its nodes are and the host's front end for that framework reads them. Positions are the file's, so a host names the right line.

## Hosting a Plugin

`host::Worker` is the plugin as a host sees it: spawned once, greeted, then asked batch after batch until it is dropped, which closes the pipe.

```rust
use snapfire_compiler_wire::host::Worker;
use snapfire_compiler_wire::{Options, Unit};

let mut worker = Worker::start("vue")?;
let unit = Unit { filename: "src/Card.vue".to_owned(), path: "/app/src/Card.vue".to_owned(), source, options: Options::default(), files: Default::default() };
let described = worker.describe(vec![unit.clone()])?;
let compiled = worker.compile(vec![unit])?;
```

A binary not on PATH is `HostError::NotFound` with the install hint; a plugin on another protocol is `HostError::Protocol`; a plugin that dies mid-answer carries what it wrote to stderr.

## Being Found and Kept

The host looks for `snapfirec-<ext>` on `PATH`, once per extension per build. A missing binary is reported to the user with `cargo install snapfire_<ext>`, so a plugin crate is named after its extension. The extensions that reach a plugin at all are `EXTENSIONS`: `snapfirec` hands a file over only when the list holds its extension or its name ends in one of `SUFFIXES`, a Svelte runes module such as `cart.svelte.ts`; `claimed_name` answers both. A suffix ending in `.ts` reaches the plugin as JavaScript, since the host strips its types first. `fsr` reads the same list to tell a framework it cannot mount yet from an extension nothing claims. The worker is kept for the build's length and across every rebuild under `--watch` or `--driven`; stdin closing is how it learns the build is over; a worker that does not exit on that is killed.

```rust
use snapfire_compiler_wire::{binary_for, claimed_name, install_hint};

assert_eq!(claimed_name("Card.vue"), Some("vue"));
assert_eq!(claimed_name("cart.svelte.ts"), Some("svelte"));
assert_eq!(claimed_name("main.ts"), None);
assert_eq!(binary_for("vue"), "snapfirec-vue");
assert_eq!(install_hint("vue"), "cargo install snapfire_vue");
```

## Driving the Compiler

The other direction, for a tool that holds `snapfirec --driven` open and owns the assets it serves. The lines are constants and the map is a type, so a driver never spells either by hand:

```rust
use snapfire_compiler_wire::driven::{self, AssetMap, MappedAsset};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

let mut child = Command::new("snapfirec")
  .args(["--driven", "--asset-map", "generated/assets.map.json"])
  .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
let mut stdin = child.stdin.take().unwrap();
let mut stdout = BufReader::new(child.stdout.take().unwrap());

let mut line = String::new();
stdout.read_line(&mut line)?;
match driven::parse_hello(&line) {
  Some(version) if version == driven::PROTOCOL => {}
  other => panic!("snapfirec speaks {other:?}, this driver {}", driven::PROTOCOL),
}

loop {
  line.clear();
  stdout.read_line(&mut line)?;
  match line.trim_end() {
    driven::REBUILT => break,
    driven::FAILED => panic!("the batch failed"),
    driven::PLUGIN => {
      line.clear();
      stdout.read_line(&mut line)?;
      let request: driven::PluginRequest = serde_json::from_str(&line)?;
      let answer = plugins.answer(request);
      writeln!(stdin, "{}", serde_json::to_string(&answer)?)?;
    }
    driven::REFERENCES => {
      let mut paths = Vec::new();
      loop {
        line.clear();
        stdout.read_line(&mut line)?;
        if line.trim_end().is_empty() { break }
        paths.push(line.trim_end().to_owned());
      }
      let mut map = AssetMap::new();
      for path in paths {
        map.assets.insert(path.clone(), MappedAsset { url: format!("/static/{path}"), width: None, height: None });
      }
      std::fs::write("generated/assets.map.json", serde_json::to_string(&map)?)?;
      writeln!(stdin, "{}", driven::MAPPED)?;
    }
    _ => {}
  }
}
```

`plugins` stands for whatever the driver keeps its workers in: under `--driven` the compiler asks the driver for every framework plugin rather than starting one, so a driver that also reads components runs one worker per extension. The map is keyed by each file's path under the compiler's root directory. A row for an image carries the width and height the driver read; a font's carries the URL alone. `MAP_VERSION` is written into the file and a compiler reading another version refuses it.

## Naming a CSS Module's Classes

snapfirec scopes the classes of a `<name>.module.css` file and binds an import of it to the names. A host that renders a component on the server has to write the same names without waiting for the compiler, so the rule is here for both:

```rust
use snapfire_compiler_wire::css_modules::{is_module, pattern, scoped};

assert!(is_module("src/ui/card.module.css"));
// The module's path under the root the build compiles, with forward slashes.
assert_eq!(scoped("ui/card.module.css", "title"), "card_title_htyun2");
// What a CSS compiler is given to rename with.
assert_eq!(pattern("ui/card.module.css"), "card_[local]_htyun2");
```

A class that composes others answers more than one name. `classes` works that out from the exports a CSS compiler reports, following `composes ... from` into other modules through a function that reads them:

```rust
use std::collections::BTreeMap;
use snapfire_compiler_wire::css_modules::{classes, scoped, Export, Reference};

let file = "ui/card.module.css";
let exports = BTreeMap::from([
  ("title".to_owned(), Export { name: scoped(file, "title"), composes: Vec::new() }),
  ("badge".to_owned(), Export { name: scoped(file, "badge"), composes: vec![Reference::Local(scoped(file, "title"))] }),
]);
let answered = classes(file, &exports, &|_other| None);
assert_eq!(answered["badge"], "card_badge_htyun2 card_title_htyun2");
```

## Error Handling

The crate has no error type of its own: the protocol's failures are values. A plugin reports a unit's failure as `Outcome::Failed`, prints anything about its own state to stderr and exits non-zero only when it cannot go on, since the host attaches that stderr to the error it raises.

```rust
match outcome {
  Outcome::Ok(compiled) => emit(compiled),
  Outcome::Failed { diagnostics } => diagnostics.iter().for_each(|d| eprintln!("{d:?}")),
  Outcome::Needs { files } => resend_with(files),
}
```

A `Hello` whose `protocol` is not `PROTOCOL` is refused by the host with both numbers and which side to update.
