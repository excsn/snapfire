# 400. Terminal apps with Ink

**For app developers.** How an application written against Ink runs in the terminal with no Node, what the build does with each part of it, the hooks Ink's API is written in, effects and timers, processes it starts, promises with the terminal it hands to another program, then how much of Ink runs today. Terminal mode is experimental.

It builds on three earlier chapters. [002](002-a-body-is-data.md) says what lowering is and why a residue names where a body cannot run; [003](003-rendered-where-it-is-cheapest.md) says how a page renders with no JavaScript engine; [102](102-components-the-server-renders.md) says what a component may say. A terminal page is one of those components drawn by a terminal instead of a browser. [Running a Terminal App](../../cli/README.USAGE.md#running-a-terminal-app) in the CLI's usage guide lists every hook and option this chapter mentions.

## Terminal mode is a feature of the CLI

The `terminal` Cargo feature of the CLI lets `fsr dev` run a terminal app. It is off by default. An app is a terminal app when its configuration says so with `runs = "terminal"` under `[app]`: `fsr dev` draws it in the terminal and `fsr build` lowers it with no browser half. `fsr new --terminal` writes that line and an Ink page. `fsr migrate` writes it for an Ink application. A root page that draws with `@snapfire/fsr/terminal/ink` in an app without it is refused with the line named.

```toml
# config/fsr.common.toml
[app]
runs = "terminal"
```

```sh
cargo install --path fsr/cli --features terminal
cd fsr/examples/counter_terminal_ts
fsr dev app
```

The command lowers the app's root page `routes/page.tsx` and draws it in the terminal it was started from. Nothing is served and no JavaScript engine starts. Ctrl-C quits, as does a page that calls `exit()`. Each redraw writes only the cells that changed, wrapped in synchronized output (mode 2026), so a terminal that supports it shows each frame whole. `fsr dev` redraws the page on every edit; `fsr run app` runs it once with no watcher, the way someone using the tool runs it. What follows `--` reaches the loader as `params`.

## A page is an Ink component

The page imports Ink's names from `@snapfire/fsr/terminal/ink`, FSR's own Ink. Importing them from `ink` is refused, naming that module; `fsr migrate` writes it in place of `ink`:

```tsx
// app/routes/page.tsx
import { useState } from "react";
import { Box, Text, useInput } from "@snapfire/fsr/terminal/ink";

export default function Count() {
  const [n, setN] = useState(0);
  useInput((input) => {
    if (input === "+") setN(n + 1);
  });
  return (
    <Box borderStyle="round" paddingX={1}>
      <Text>{n}</Text>
    </Box>
  );
}
```

The build lowers this component as [chapter 102](102-components-the-server-renders.md) describes for a page the server renders: the body becomes IR and each `useInput` callback becomes a handler. The terminal holds the state. A key runs every `useInput` handler over that state, the page renders again and the terminal redraws only the cells that changed. Every component the page places runs in place with its own state, keys and timers.

A handler is written as it would be for Ink. It may declare locals, branch with `if` and `switch`, loop, catch with `try`, write to the fields and elements of its own locals and call setters anywhere in that, inside a loop included:

```tsx
useInput((input, key) => {
  if (key.tab) {
    for (let r = 0; r < ROWS.length; r++) {
      const c = ROWS[r].indexOf(input);
      if (c >= 0) {
        setRow(r);
        setCol(c);
        break;
      }
    }
    return;
  }
  const next = [...items];
  [next[at - 1], next[at]] = [next[at], next[at - 1]];
  setItems(next);
});
```

A `return` ends the handler from any depth. Inside a loop a setter takes a value, not a function.

A component the build cannot lower refuses the page. On the web such a component would become an island the browser renders; a terminal has no browser, so it is an error that names the component and what stopped it. `fsr dev --terminal` shows that reason in red in place of the page. Editing the file while it runs lowers it again and redraws with the state kept, the terminal's side of the dev loop in [chapter 300](300-the-build-and-the-dev-loop.md).

## Ink's hooks are TypeScript

Ink's hooks are not built into FSR. `useFocus`, `useFocusManager`, `useCursor`, `useBoxMetrics`, `useWindowSize`, `useStdout`, `useStderr`, `useApp`, `Static` and `Transform` are written in TypeScript over a few primitives from `@snapfire/fsr/terminal/core` and lowered like an application's own hooks. `useApp` is the whole pattern:

```tsx
import { action } from "@snapfire/fsr/client";
import { suspendTerminal } from "@snapfire/fsr/terminal/core";

export function useApp() {
  return { exit: action("$exit"), suspendTerminal };
}
```

`action("$exit")` is an act: something a handler asks the terminal to do. Writing a line above the page, starting a timer, spawning a process and moving the focus are acts too. A hook the module does not cover yet is a hook an application can write the same way.

## Effects and timers

An effect runs after the render whose dependencies it names changed, the first render included. Its body is lowered like a handler, so it may set state, dispatch, write to the terminal and start timers. A function the effect returns is its cleanup and runs before the effect runs again. [`examples/pomodoro_terminal_ts`](../../examples/pomodoro_terminal_ts/README.md) ticks only while it is running:

```tsx
useEffect(() => {
  if (!running) return;
  const tick = setInterval(() => {
    setLeft((left) => left - 1);
  }, 1000);
  return () => clearInterval(tick);
}, [running]);
```

The callback is a continuation: a handler of the component named for where it was written, carrying the names it reads. Pausing changes `running`, so the cleanup clears the interval before the effect runs again and starts nothing.

An effect only a browser could run, writing `document.title` for one, is left out.

## Files, paths and the machine

A terminal tool reads its own configuration before it draws, so a page may read the machine it runs on through `file` and `path` from `@snapfire/fsr/host` and `system` from `@snapfire/fsr/terminal`. `file` reads and writes files: `read`, `write`, `exists`, `list`, `makeDir`, `stat`, which answers `{ isFile, isDirectory, size, mtimeMs, mode }`, `readBytes` for a file's raw bytes, `remove`, which takes `{ recursive, force }`, `copy(from, to)`, `move(from, to)`, `realPath`, `makeTempDir(prefix)`, `chmod` and `digest(path, algorithm, encoding)`, which hashes a file in chunks. `path` joins and splits POSIX paths: `join`, `resolve`, `normalize`, `dirname`, `basename`, `extname`, `relative` and `isAbsolute`. `system` reads the machine: `env(name)`, `home()`, `platform()`, `tempDir()`, `lineEnd()`, `cwd()` and `memory()`, the resident set in bytes. `system.which(name)` answers where a program is on `PATH` and null when it is not there. Each answers at once, so an `await` of one continues with its value. Ink's `useStdout().stdout` is the terminal's size, its `on("resize", f)` running `f` when the size changes, with `off` in the effect's cleanup taking it off; `useApp().exit(code)` ends the page with that exit code.

```tsx
import { file, path } from "@snapfire/fsr/host";
import { system } from "@snapfire/fsr/terminal";

const configPath = path.join(system.home(), ".config", "cards", "config.json");
const config = file.exists(configPath) ? JSON.parse(file.read(configPath)) : { deck: "default" };
```

`clipboard` from `@snapfire/fsr/terminal` writes to the clipboard of the terminal the user sits at through OSC 52 when the terminal says it takes it, so a copy from a tool run over SSH lands on the user's own machine. Other terminals get the platform's copy command on the machine the tool runs on. `clipboard.read()` always reads that machine's clipboard.

`config` is evaluated once, when the session opens; it is not read again on each render. A missing file throws an error whose `code` is `ENOENT`, so a `try` around the read with a default in its `catch` works. A member that fails as it is awaited inside a `try` runs the `catch`, as a rejected promise does. The same members on a web page are refused, since a browser has no files: the build says which reach the page lacks. `fsr migrate` rewrites an Ink application's imports of Node's `fs`, `path` and `os` and its reads of `process` onto these members. A file that hashes another through `createHash` fed from `createReadStream` gets `file.digest`. `process.argv` becomes `system.argv()`. A promise chain that is a statement of its own, `load().then(show).catch(fail);`, becomes an async function called in place that awaits it inside a `try`, since a terminal page takes `await` and not `.then`. A `process.exit(code)` inside a component or a hook becomes `exit(code)` from `useApp()`, which the component takes at its top when it has not already; one outside every component is noted and left. A use with no member is noted and left with the import it reads while the rest of its file is rewritten, so the build names that use; a page that still imports one of Node's modules or reads `process` is refused.

`crypto.randomUUID()` gives a UUID. `crypto` from `@snapfire/fsr/host` gives `random(n, encoding?)` for `n` random bytes as `hex` or `base64` and `digest("sha256", encoding, ...parts)`. `performance.now()` counts milliseconds from the process start, so two reads give a duration. A `Scope` from `@snapfire/fsr/terminal` held in a module `const` scopes a value to a call: `scope.run(value, fn)` holds it while `fn` runs across its awaits; `scope.get()` reads it, `undefined` outside any `run`. Each crypto member is a member of the `crypto` extension, so an application's own Rust under `ext/` may register another implementation under the same name. `log.info(message, fields)` from `@snapfire/fsr/host`, with `trace`, `debug`, `warn`, `error` and `fatal` beside it, writes a structured line through the host's `tracing` output under the target `fsr::app`. `text.frontMatter(source, { delimiters })` from the same module reads a YAML block at the top of a text into `{ data, content }` and `text.withFrontMatter(content, data, { delimiters })` writes one.

A function that writes fields of an object it is passed changes the caller's object; a callback of an array method that changes its item is refused, as is an async function that writes a field of its parameter. `fsr migrate` rewrites a callback that only writes fields of its parameter to return the changed object, `c => ({ ...c, n: 1 })`; the function that calls it is rewritten to take what it returns.

## More than one page

The terminal opens `/`, the root page. Its loader moves the session to another page by returning a redirect, the way an entry that called `render` in two places chose between them:

```ts
export async function load({ params }: Ctx<"/">) {
  if (params.setup === "true") return Response.redirect("/setup?from=start");
  return { ready: true };
}
```

`routes/setup/page.tsx` answers `/setup` and `routes/items/[id]/page.tsx` answers `/items/7` with `params.id`, matched as a web request is. That page's loader runs with the command line as `params`, with the route's values over it. The redirect's query string is its `query`. Module state the first loader left is what the next one starts from. A chain of more than eight redirects is refused, as is a path no page answers.

A page moves the session as it runs with `navigate` from `@snapfire/fsr/terminal/ink`, from a handler or after an `await`:

```tsx
import { Text, navigate, useInput } from "@snapfire/fsr/terminal/ink";

export default function Pick({ candidates }: PickProps) {
  useInput((input) => {
    const chosen = candidates[Number(input) - 1];
    if (chosen) navigate(`/?installation=${encodeURIComponent(chosen)}`);
  });
  return <Text>Choose 1 to {candidates.length}</Text>;
}
```

The page at that path replaces this one once the handler's step is done and its loader runs first. Module state and the store carry over. This page's component state, its timers and its listeners do not.

## Processes

An effect or a handler may start a process with `system.spawn(command, args, options)`. Its output is piped to the terminal. Each listener is a continuation like a timer's callback, so it may call the component's setters. A local the listeners write keeps its value from one report to the next. Each run of the effect gets its own. [`examples/monitor_terminal_ts`](../../examples/monitor_terminal_ts/README.md) reads a command for whichever tab is chosen:

```tsx
useEffect(() => {
  let read = "";
  const child = system.spawn("sh", ["-c", TABS[chosen].command]);
  child.stdout.on("data", (chunk) => {
    read = read + chunk;
  });
  child.on("exit", (code) => {
    setRunning(false);
    if (code === 0) setOutput(stripAnsi(read));
    else setFailure(`exited with ${code}`);
  });
}, [chosen]);
```

`ms`, `stripAnsi`, `stringWidth`, `wrapAnsi`, `terminalLink`, `styleAnsi`, `ansiStyle`, `gradient` and `bigText` from `@snapfire/fsr/terminal` run natively, since a terminal tool reaches for them constantly. FSR's `Spinner` from `@snapfire/fsr/terminal/spinner` with the spinners it reads from `@snapfire/fsr/terminal/spinners` and its `TextInput` from `@snapfire/fsr/terminal/text-input` are TypeScript modules written as `ink-spinner`, `cli-spinners` and `ink-text-input` are, which `fsr migrate` writes in place of those packages, so `<Spinner />` runs on the same timers as any other component and `<TextInput />` reads keys with `useInput` as any other component does. `BigText` from `@snapfire/fsr/terminal/big-text` takes `ink-big-text`'s props, except that `font` is the JSON of a cfonts font file the application ships rather than a name, since cfonts' fonts are GPL-3.0-or-later and FSR ships none. `Link` from `@snapfire/fsr/terminal/link` is `ink-link`'s: `<Link url="https://x.dev">docs</Link>` draws its text with the address after it, or the text alone with `fallback={false}`. `SelectInput` from `@snapfire/fsr/terminal/select-input` is `ink-select-input`'s: a list of `{ label, value }` items moved through with the arrows or `j` and `k`, selected with return or the number of its line, with `limit`, `initialIndex`, `isFocused`, `onSelect`, `onHighlight` and its own indicator and item components. `@snapfire/fsr/terminal/symbols` holds the symbols a terminal draws: `figures`' as its default export with `mainSymbols`, `fallbackSymbols` and `replaceSymbols`, `log-symbols`' four marks as `logSymbols` and `isUnicodeSupported`, which answers true since FSR's terminal draws UTF-8. `Gradient` from `@snapfire/fsr/terminal/gradient` is `ink-gradient`'s: `<Gradient name="rainbow">` or `<Gradient colors={["#ff0000", "#0000ff"]}>` colours every line its children draw, each colour a `#rgb`, `#rrggbb` or `rgb(r, g, b)`. Other npm packages are not followed; [chapter 301](301-dependencies-without-npm.md) covers how an application gets its dependencies without npm.

`styleAnsi` colors a string outside a `Text`, for a line the program prints or a string it builds before drawing. Its style takes the keys `Text` takes. `ansiStyle` is the style a name stands for, for a name chosen as the program runs. A name is a color such as `red` or `redBright`, a background such as `bgRed` or a flag: `bold`, `dim`, `italic`, `underline`, `inverse` and `strikethrough`. It answers `undefined` for any other name.

```tsx
import { ansiStyle, styleAnsi } from "@snapfire/fsr/terminal";

const warning = styleAnsi("careful", { bold: true, color: "yellow" });
const label = (text: string, name: string) => styleAnsi(text, ansiStyle(name) ?? { dimColor: true });
```

`fsr migrate` writes `chalk` onto these two: `chalk.bold.yellow(text)` becomes the first line above, a chalk value kept in a variable becomes the style object and `chalk[name]` becomes `ansiStyle(name)`. A chalk member with no style here, such as `chalk.level`, is left as written with a note.

## Promises and handing over the terminal

`new Promise`, `Promise.resolve`, `Promise.reject`, `await`, `try`, `catch` and `finally` run as JavaScript runs them. An async function runs to its first `await`; the rest of it is a continuation the terminal runs when the promise settles. The `await` may sit anywhere in an expression that always runs, `return { file: await downloadStringsFile(version), dataVersion: version }` or `[first(), await second()]`. What is evaluated before it still runs first. A declaration may destructure what it awaits, `const { file, dataVersion } = await loadStringsFile(version)`. An `await` that may never run, on the right of `&&`, `||` or `??` or in a branch of `?:`, runs only when JavaScript would run it, so `const version = info.version ?? (await extractVersion(path))` awaits only when `info.version` is missing. One inside an optional chain, `o?.m(await x())`, is refused: await it in a statement of its own. A `for...of` over an array, a counted `for` or a `while` whose body awaits runs each pass in turn, `for (const file of files) { const text = await readFile(file, "utf8"); … }`; `continue` and `return` work at the top of the body, `if (skip) continue;` and `if (found) return name;` among them; `break` inside such a loop is refused. That holds for one an effect or a handler declares as a `const` and calls by name, `const run = async () => { … }; run();`, as for one called where it is written. A rejected promise inside a `try` runs the `catch`, then the `finally` when there is one, then what follows the `try`. One that resolves runs the rest of the `try`, then the `finally`. A throw at the end of an async function rejects its promise. In a `catch`, `error instanceof Error` is true for a thrown `Error` and for the error a native member throws, so `if (error instanceof Error && error.code === "ENOENT")` reads as in Node. A `catch` may destructure what was thrown, as in `catch ({ message })`. Its body may await. In a component's handler, a `return` inside a `try` or its `catch` runs the `finally` and ends the handler there. Two shapes are still refused in async code: a `try` that awaits inside another `try` and a `return` inside a `try` whose `finally` comes after an `await`, when the function is outside a component or the `finally` itself awaits. A component that throws a pending promise under `Suspense` shows the fallback until the promise settles.

`useApp().suspendTerminal(fn)` gives up the screen while the promise `fn` returns is pending. A process spawned inside it with `stdio: "inherit"` owns the terminal, which is how an Ink tool opens an editor. [`examples/launcher_terminal_ts`](../../examples/launcher_terminal_ts/README.md) runs `$EDITOR`, `less` and a shell this way. It pipes the commands that do not need the terminal into a panel.

## Bringing an Ink application in

`fsr migrate` reads an application whose `package.json` depends on `ink` and writes it as an FSR project:

```sh
fsr migrate ./my-ink-tool ./my-fsr-tool
```

The sources under `source/` or `src/` go to `app/src/` and a top-level `test.ts` or a `*.test.*` file to `app/tests/`. An import from `ink`, `ink-spinner`, `ink-text-input`, `cli-spinners`, `ink-big-text`, `ink-link`, `ink-select-input`, `ink-gradient` or `figures` is written as FSR's module of it. The default import of `log-symbols` or `is-unicode-supported` is written as `logSymbols` or `isUnicodeSupported` from the symbols module. A call of `terminal-size`'s function inside a component or a hook is written as `useWindowSize()`. One anywhere else leaves its file as it was, with a note, since FSR's terminal hands its size to a component. Each font an `ink-big-text` element names, `block` when it names none, is copied from the installed `node_modules/cfonts/fonts/` to `app/fonts/` and imported; a font chosen as the page runs reads from `app/fonts/cfonts.ts`, which maps every installed font's name to its file. An application written as CommonJS, `require` and `module.exports`, is not migrated: `fsr migrate` names each CommonJS file it would have migrated, followed from the entries `package.json` names and `source/` or `src/`, with the line that shows it, and writes nothing. The entry that calls Ink's `render` is left behind, since `app/routes/page.tsx` renders the same component instead.

When `render` passed the component props, `app/routes/page.loader.ts` is written as well: the statements before `render` in the function that rendered become the loader's body and each prop becomes a field of its return, which the page gives to the component from `RootProps`. A function, class or constant the entry declares at its top level comes along when those statements read it, with whatever it reads in turn. Each statement is written once. One before `render` at the entry's top level stays in the loader's body, unless a declaration that came along reads it, in which case it goes above `load` with that declaration. The loader runs once when the terminal opens, with the command line after `--` as `params`, so `fsr dev app -- --limit 3` reaches it as `params.limit`.

An entry that calls `render` in more than one place has more than one page. The last `render` on the entry's straight path is the root page. Each other one is written as a page of its own under the route its component names, `routes/install-picker/` for `<InstallPicker />`, with a loader from the statements before it. Where that `render` stood among the root loader's statements, the loader returns `Response.redirect("/install-picker")` in its place. A `render` inside another function is written as a page too and noted with its path, for a loader of yours to redirect to. When the statements that give that page its props render another page themselves, no page is written and the note says so.

```tsx
import Ui from "@src/ui";

export default function Page() {
  return <Ui />;
}
```

An import written through the application's own `tsconfig.json` `paths`, `~/core/init` or `@/ui/Board`, is rewritten to `@src/core/init`, FSR's alias for that directory. A file next door is reached by a relative path instead. The alias map itself is not carried over: the project's tsconfig is FSR's, which chapter [302](302-imports-and-aliases.md) describes. What the entry read from the command line and passed as props, `render(<Ui limit={cli.flags.limit} />)`, is a note naming the props; `page.tsx` renders the component without them. `ink`, `react` and the packages FSR provides are not listed in the report; the rest of `dependencies` that a kept file imports are, for `fsr add`. A package FSR has a standard member for is rewritten to the member: `matter(source, options)` from `gray-matter` becomes `text.frontMatter(source, options)` and `matter.stringify({ content }, data, options)` becomes `text.withFrontMatter(content, data, options)`, through `await import("gray-matter")` too. A file that uses `gray-matter` any other way, `matter.read(path)` for one, keeps its import and gets a note. A logger made with `pino(options)` or winston's `createLogger(options)` becomes `log`: `logger.info({ id }, "running")` is `log.info("running", { id })`, a `logger.child({ module })` merges its fields into each call, winston's `http` and `verbose` write at `debug` and `silly` at `trace`. The options are dropped with a note, since the host's `tracing` filter decides which lines are written. A logger that is exported, passed around or used for anything but a level call, `logger.flush()` for one, leaves its file as written with a note.

A terminal program has no module loader, so a package it loads with `import()` can never load. A tool that treats one as optional, a native addon inside a `try`, says so in `migrate.toml`:

```toml
[map."node-lief"]
absent = true
```

Each `import()` of the package is then written as a rejected promise, so the tool's own `catch` runs. A module that imports the package is left out of the project. Chapter [112](112-moving-an-application-from-nextjs.md) has the whole map.

The tool's vitest tests become specs on `@snapfire/fsr/client/testing`, each renamed from `.test.ts` to `.spec.ts`, where a spec has what the test uses. A test that reaches `@snapfire/fsr/terminal` through what it imports is left out, since a spec cannot load that module. `migration_results.md` in the new project lists each test and each file that was left out with why, beside every line left for a person. Chapter [112](112-moving-an-application-from-nextjs.md#the-command) describes it.

## How much of Ink runs

Ink's own 29 examples are the measure, each run through `fsr migrate` first as an application would be. 26 run in the terminal with no change by hand: they lower, draw their first frame and step on their timers and keys as they do under Ink. None is refused. Three are not run by design. `jest` is built on `p-queue` with `delay` and `table` on `@faker-js/faker`, npm packages the build does not follow. `router` is built on `react-router`, whose routes FSR's own routes stand in for ([chapter 100](100-routes-loaders-and-pages.md)). [The Ink corpus](../corpus/ink.md) lists every example and how it is run and says how to [run an Ink application of your own](../corpus/ink.md#running-an-ink-application-outside-the-corpus) to see its first frame or the first thing it needs. The [terminal examples](../../examples/README.md) are six applications written to exercise what the corpus does not: [counter](../../examples/counter_terminal_ts/README.md), [tasks](../../examples/tasks_terminal_ts/README.md), [log](../../examples/log_terminal_ts/README.md), [launcher](../../examples/launcher_terminal_ts/README.md), [monitor](../../examples/monitor_terminal_ts/README.md) and [pomodoro](../../examples/pomodoro_terminal_ts/README.md).

`measureElement` is not supported yet. `Transform` runs its function over the lines its children draw, each with its styles as escape codes; the lines are the text's own, before it wraps to the terminal's width.

## Lab

Run the pomodoro example:

```sh
cd fsr/examples/pomodoro_terminal_ts
fsr dev app --terminal
```

Press space to start it, then again to pause it. The clock stops. Now delete the `return () => clearInterval(tick);` line from `app/routes/page.tsx` and save. The page redraws with its state kept. Start and pause it again: the clock keeps counting while it says paused, because nothing stopped the interval the first run started. Start it once more and it counts two seconds for every one, since a second interval now runs beside the first. That is what Ink does with the same code; the cleanup is the only thing that stops a timer.

Put the line back, then add `measureElement` to the import from `@snapfire/fsr/terminal/ink` and call `measureElement(null)` inside the `Bar` component. The page is replaced by the reason it cannot run, naming `Bar` and `measureElement`.
