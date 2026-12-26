# Usage Guide: snapfirec

This guide covers running the `snapfirec` build tool: selecting source files the way `tsc` does, compiling TypeScript, JavaScript and CSS for the browser, resolving relative imports, emitting source maps and a minified graph, delivering assets, watching for changes and reading what it reports when a build fails.

## Table of Contents

* [Core Concepts](#core-concepts)
* [Quick Start](#quick-start)
* [Installing the Binary](#installing-the-binary)
* [Building a Project](#building-a-project)
  * [Choosing the Root](#choosing-the-root)
  * [Choosing the Output Directory](#choosing-the-output-directory)
  * [Selecting Source Files](#selecting-source-files)
  * [Pinning the Output Layout](#pinning-the-output-layout)
* [Compiling TypeScript](#compiling-typescript)
  * [Compiling TSX](#compiling-tsx)
  * [Compiling JavaScript](#compiling-javascript)
  * [Resolving Relative Imports](#resolving-relative-imports)
  * [Resolving Path Aliases](#resolving-path-aliases)
  * [Stripping Console Calls](#stripping-console-calls)
* [Compiling CSS](#compiling-css)
  * [Importing a Stylesheet From a Module](#importing-a-stylesheet-from-a-module)
  * [CSS Modules](#css-modules)
  * [Targeting Browsers](#targeting-browsers)
  * [Building Tailwind Stylesheets](#building-tailwind-stylesheets)
* [Compiling Framework Components](#compiling-framework-components)
  * [Installing a Plugin](#installing-a-plugin)
  * [What a Component Becomes](#what-a-component-becomes)
  * [Linking a Block to a Sibling File](#linking-a-block-to-a-sibling-file)
  * [Caching Plugin Output](#caching-plugin-output)
* [Emitting Source Maps](#emitting-source-maps)
* [Emitting a Minified Graph](#emitting-a-minified-graph)
* [Emitting Declarations](#emitting-declarations)
  * [Annotating Exports for It](#annotating-exports-for-it)
* [Delivering Assets](#delivering-assets)
* [Emitting Images and Fonts](#emitting-images-and-fonts)
* [Compiling by an Asset Map](#compiling-by-an-asset-map)
* [Resolving Externals](#resolving-externals)
  * [Checking Relative Specifiers](#checking-relative-specifiers)
  * [Checking Against an Import Map](#checking-against-an-import-map)
* [Preloading the Module Graph](#preloading-the-module-graph)
* [Keeping the Output Directory Clean](#keeping-the-output-directory-clean)
* [Watching for Changes](#watching-for-changes)
* [Being Driven by Another Process](#being-driven-by-another-process)
* [Loading the Output in a Browser](#loading-the-output-in-a-browser)
* [Wiring the Build into a SnapFire Site](#wiring-the-build-into-a-snapfire-site)
* [Checking Types](#checking-types)
* [Scope](#scope)
* [Error Handling](#error-handling)

## Core Concepts

* **`snapfirec`** - The binary produced by the `snapfire_compiler` crate. One process, one build, no subcommands.
* **Root** - The directory the compiler changes into before it does anything else. Every path on the command line resolves relative to it.
* **`tsconfig.json`** - The project file, read as JSONC and interpreted the way `tsc` interprets it, so the same file can drive `tsc --noEmit` and your editor without the three disagreeing. Keys `snapfirec` does not use are `tsc`'s business and are left alone.
* **Config directory** - The directory holding `tsconfig.json`. `include`, `exclude`, `files`, `outDir` and `rootDir` all resolve against it, not against the root.
* **`include`** - Glob patterns naming the project's files, with `*`, `?` and `**` as the only wildcards. An entry with no glob character names a directory and stands for everything under it. Defaults to `**/*`.
* **`exclude`** - Glob patterns removed from what `include` matched. Defaults to `node_modules`, `bower_components` and `jspm_packages`. An explicit `exclude` replaces that default rather than adding to it.
* **`files`** - An explicit list of inputs. `exclude` does not apply to it.
* **`rootDir`** - The directory output paths are mirrored against. Set it explicitly or let it be computed as the longest common prefix of the compilable inputs.
* **Compilable file** - `.ts`, `.tsx`, `.js`, `.jsx`, `.mjs` and `.css`. `.d.ts` files are skipped and anything else is an asset.
* **Type stripping** - SWC removes type annotations without checking them. `snapfirec` is not a type checker; it never reports a type error.
* **Import resolution** - Rewriting a relative specifier into one a browser can fetch: renaming a `.ts` extension to `.js`, appending `.js` or expanding a directory to its `index.js`.
* **Bare specifier** - An import a package resolver would have to satisfy, such as `import x from "lit"`. Left untouched and reported at the end of the build as an external, because the page has to resolve it.
* **External** - A bare specifier the finished output carries. A URL or a root-relative path is not one, since the browser resolves those unaided.
* **Entry point** - A module nothing else statically imports, worked out from the graph rather than declared. What a page loads directly.
* **Public path** - The URL prefix the output directory is served under. Optional and absent everywhere except the preload manifest and import map scopes, which are the only two things that cannot be expressed as paths.
* **Declaration** - The `.d.ts` describing one module's exported types. Emitted per file from that file alone, so an export whose type only inference across files could supply is an error rather than a guess.
* **Minified graph** - The parallel set of `.min` files `--minify` adds. Its specifiers point only at other `.min` files, so loading the minified entry never pulls an unminified dependency.
* **Tailwind stylesheet** - A `.css` file that imports `tailwindcss` or uses one of its at-rules or functions. It is built by `snapfire_tailwind` for the classes the sources name before it is compiled like any other stylesheet.
* **Asset map** - A file a driving process writes naming every image and font it defines, with the URL each is served at. Given one with `--asset-map`, the compiler rewrites every reference from it and emits none of them; a reference it does not name is reported for the driver to define.
* **Build facts** - `.snapfire-build.json` in the output directory, recording the entry points, the module graph, the bare specifiers the output carries, every image and font it emitted and every file it produced. A page preloads from it; a packager vendors from it; the next build prunes from it.
* **`.browserslistrc`** - Sets which browsers the CSS is compiled for, searched for from the root upward.

## Quick Start

```text
my-lib/
├── .browserslistrc
├── tsconfig.json
└── src/
    ├── index.ts
    ├── state.ts
    └── style.css
```

```json
// tsconfig.json
{
  "compilerOptions": {
    "outDir": "dist",
    "rootDir": "src",
  },
  "include": ["src/**/*"]
}
```

```text
# .browserslistrc
last 2 versions
not dead
```

```typescript
// src/state.ts
export const state: { count: number } = { count: 0 };
```

```typescript
// src/index.ts
import { state } from './state';

export const bump = (by: number): number => {
  console.log('bumping', by);
  state.count += by;
  return state.count;
};
```

```css
/* src/style.css */
body {
  font-family: sans-serif;

  .container {
    padding: 20px;
    margin: 0 auto;
  }
}
```

```bash
snapfirec --root ./my-lib --strip-log
```

```text
🔥 snapfirec started
   Root:     "/home/me/my-lib"
   Config:   "tsconfig.json"
   Root Dir: "src"
   Output:   "dist"
   Sources:  ["src/**/*"]
   Browser Targets: 'chrome 143, chrome 142, firefox 146, firefox 145, safari 26.2, safari 26.1'
   Compiling TS: "index.ts"
   Compiling TS: "state.ts"
   Compiling CSS: "style.css"
```

```javascript
// dist/index.js
import { state } from "./state.js";
export const bump = (by)=>{
    state.count += by;
    return state.count;
};
```

```css
/* dist/style.css */
body {
  font-family: sans-serif;
}

body .container {
  padding: 20px;
  margin: 0 auto;
}
```

## Installing the Binary

```bash
cargo install --path compiler
```

```bash
cargo install snapfire_compiler
```

Both install a binary called `snapfirec`, not `snapfire_compiler`. Add the full minifier if you want it:

```bash
cargo install snapfire_compiler --features minify
```

```bash
snapfirec --version
snapfirec --help
```

## Building a Project

One invocation with flags. There are no subcommands.

```bash
snapfirec
```

| Flag | Meaning | Default |
| :--- | :--- | :--- |
| `--root <PATH>` | Directory to build | `.` |
| `-c`, `--config <PATH>` | `tsconfig.json` path, relative to the root | `tsconfig.json` |
| `-d`, `--out-dir <PATH>` | Output directory, relative to the root | `outDir`, else `dist` |
| `--strip-log` | Delete `console.log` statements | off |
| `--strip-debug` | Delete `console.debug` statements | off |
| `--copy-assets` | Copy every selected file that is not compiled | off |
| `--asset-map <path>` | Rewrite every image and font reference from the driver's map and emit none | off |
| `--tailwind-classes <path>` | Classes a Tailwind stylesheet generates utilities for, one per line, beside those the sources name | off |
| `--tailwind-vendor <dir>` | The vendor tree a Tailwind stylesheet reads the imported packages' classes from; needs `--tailwind-vendor-base` and `--import-map` | off |
| `--tailwind-vendor-base <url>` | The URL prefix the import map names the vendor tree under | none |
| `--plugin-compiler <ext>=<path>` | A plugin's compiler: the application's own, booted in place of the one the plugin carries; its content is part of the plugin cache key, so a new version under the same path compiles everything again. Repeatable | the plugin's own |
| `--emit-tailwind-classes` | Write the classes the sources name to `tailwind.classes` in the output directory | off |
| `--source-map` | Emit a `.map` beside each output | `sourceMap` |
| `--inline-source-map` | Embed each map as a data URI | `inlineSourceMap` |
| `--minify[=compact\|full]` | Additionally emit a minified `.min` graph | off |
| `--public-path <PREFIX>` | URL prefix for the preload manifest | paths, not URLs |
| `--css-module-scope <NAME>` | A name the class names of CSS modules are worked out under | the module's path alone |
| `--locale-from <SPECIFIER>` | Give a formatter written without a locale `localeTag()` from this module: `new Intl.NumberFormat()` and the other `Intl` constructors, `toLocaleString`, `toLocaleDateString`, `toLocaleTimeString`, `toLocaleUpperCase`, `toLocaleLowerCase` and `localeCompare`, with the locale missing or `undefined`. A call that names a locale and a local named `Intl` are left alone. | off |
| `--intl-replay <SPECIFIER>` | Route every use of the global `Intl` and every `toLocaleString`, `toLocaleDateString`, `toLocaleTimeString` and `localeCompare` call through this module: `Intl` becomes its `Intl` export and `x.toLocaleString(a)` becomes `toLocaleString(x, a)`. A local named `Intl`, an optional call and a call on `super` are left alone. | off |
| `--import-map <PATH>` | Fail the build if an external is not in this map | off |
| `-w`, `--watch` | Rebuild whenever a source changes | off |
| `--driven` | Rebuild the paths named on stdin, answering on stdout | off |

These `tsconfig.json` keys are read; everything else in the file is ignored:

```json
{
  "compilerOptions": {
    "outDir": "dist",
    "rootDir": "src",
    "target": "es2022",
    "sourceMap": true,
    "inlineSourceMap": false,
    "inlineSources": false,
    "jsx": "react-jsx",
    "jsxImportSource": "react"
  },
  "files": [],
  "include": ["src/**/*"],
  "exclude": ["**/*.test.ts"]
}
```

The file is JSONC, so comments and trailing commas are fine:

```json
{
  // Everything the browser gets.
  "compilerOptions": {
    "outDir": "dist",
  },
  "include": ["src",],
}
```

`target` belongs to `tsc` and `tsc` acts on it, so set it as your project needs. `snapfirec` only checks that it is satisfiable, because nothing is downlevelled here: the emitted syntax is whatever the source used; browser support is governed by `.browserslistrc`.

Anything below `es2017` is refused, since no engine that old can load an ES module at all:

```text
Error: 'target': "es5" cannot be honoured. snapfirec emits ES modules, which no pre-ES2017 engine can load.
```

Anything at or above it passes without comment. A value that is not a real edition is reported, which catches a typo that would otherwise look like a target far in the future:

```text
⚠️  'target': "es2O22" is not recognised and has no effect.
```

### Choosing the Root

`--root` changes the working directory before anything else happens. These do the same work:

```bash
snapfirec --root ./my-lib
```

```bash
cd ./my-lib && snapfirec
```

`--out-dir` is relative to the root; a relative path beginning with `..` escapes it, which is how several libraries land in one place:

```bash
snapfirec --root ./packages/ui   --out-dir ../../public/assets/ui
snapfirec --root ./packages/data --out-dir ../../public/assets/data
```

Everything the config names, on the other hand, resolves against the config's own directory, so a config in a subdirectory can reach back out:

```json
// configs/tsconfig.build.json
{
  "compilerOptions": { "outDir": "../dist" },
  "include": ["../src/**/*.ts"]
}
```

```bash
snapfirec --config configs/tsconfig.build.json
```

### Choosing the Output Directory

First of these that is set wins:

```bash
snapfirec --out-dir build                     # 1. the flag, relative to the root
```

```json
{ "compilerOptions": { "outDir": "lib" } }    // 2. outDir, relative to the config
```

```text
dist                                          # 3. the fallback
```

It is excluded from the source walk, so building into a directory inside a source tree does not feed output back in as input. It is created when the build has something to write, so a run that matches no inputs fails without leaving a directory behind.

### Selecting Source Files

`include` takes glob patterns. `*` matches within one path segment, `**` matches any depth:

```json
{
  "include": ["src/**/*.ts", "vendor/*.ts"],
  "exclude": ["**/*.test.ts"]
}
```

```text
src/index.ts             matched
src/ui/button.ts         matched by src/**/*.ts
src/ui/button.test.ts    excluded
vendor/legacy.ts         matched by vendor/*.ts
vendor/deep/skipped.ts   not matched, * does not cross a /
```

An entry with no glob character names a directory and stands for everything under it, so the short form still means what it always did:

```json
{ "include": ["src"] }                        // same as ["src/**/*"]
```

The wildcards are `*`, `?` and `**`, as in tsc. Every other character matches itself, so brackets in a path are part of the name:

```json
{ "include": ["routes/product/[id]/page.tsx"] }   // that one file
```

`files` lists inputs explicitly and `exclude` does not apply to it, which is how you compile one entry point out of a directory you otherwise ignore:

```json
{
  "files": ["src/entry.ts"],
  "exclude": ["src"]
}
```

`--overlay <dir>` reads a file from that directory in place of the one at the same path under `--root`. It replaces files and adds none, with one exception: a file `files` names may exist in the overlay alone. The path is resolved by name, `..` included, before it is looked up, so a config in a subdirectory can name a file another step generated:

```json
{
  "include": ["src/**/*"],
  "files": ["../routes/venue/page.island0.tsx"]
}
```

```sh
snapfirec --root app --config build/tsconfig.json --overlay .fsr/bundle
```

`app/routes/venue/page.island0.tsx` does not exist and `app/.fsr/bundle/routes/venue/page.island0.tsx` does, so the build compiles the overlay's copy as that input.

An `.mdx` or `.md` input is compiled only from the overlay: `fsr build` writes the TSX module it made from the file there, the build compiles that as TSX and an import of the file names the `.js` beside it. Without an overlay copy the file is no input, so a `README.md` a glob matches is left as it is.

A pattern that matches nothing is reported and skipped, so a directory produced by an earlier step can be listed before that step has run:

```json
{ "include": ["src", "generated"] }
```

```text
⚠️  'include' pattern "generated" matched no files
```

The build only fails if that leaves nothing at all to compile, which is what catches a typo:

```text
⚠️  'include' pattern "srcc" matched no files
Error: No inputs were found in "tsconfig.json". Specified 'include' paths were ["srcc"].
```

With neither `include` nor `files`, every file under the config directory is taken and the build says so:

```text
   Sources:  ["**/*"]
⚠️  No 'include' or 'files' in "tsconfig.json": compiling every file under "/home/me/my-lib". Set 'include' to narrow it.
```

### Pinning the Output Layout

Output mirrors each file's path relative to `rootDir`. Left unset, `rootDir` is the longest common prefix of the compilable inputs, which means it moves when the set of inputs changes:

```text
src/ui/button.ts                     rootDir "src/ui"   ->  dist/button.js
src/ui/button.ts + src/main.ts       rootDir "src"      ->  dist/ui/button.js
                                                            dist/main.js
```

Adding `src/main.ts` moved `button.js` without anything else changing. Set `rootDir` to stop that:

```json
{
  "compilerOptions": { "outDir": "dist", "rootDir": "src" }
}
```

```text
src/ui/button.ts   ->  dist/ui/button.js       whatever else exists
```

The resolved value is printed on every run, so it is never a mystery:

```text
   Root Dir: "src"
```

A file outside an explicit `rootDir` is an error rather than an output written somewhere surprising:

```text
Error: File "/my-lib/vendor/legacy.ts" is not under 'rootDir' "/my-lib/src".
```

Two inputs that would produce one output fail rather than silently overwriting each other:

```text
❌ Output collision on "dist/index.js": "/my-lib/src/index.js" and "/my-lib/src/index.ts" compile to the same file
```

## Compiling TypeScript

Every `.ts` and `.tsx` file is parsed, stripped of types and written as `.js` at the mirrored path. Decorators parse without a flag; `.d.ts` files are skipped rather than emitted as empty modules.

```typescript
// src/greet.ts
export interface Person {
  name: string;
}

export const greet = (p: Person): string => `Hello, ${p.name}!`;
```

```javascript
// dist/greet.js
export const greet = (p)=>`Hello, ${p.name}!`;
```

Types are removed, not verified, so keep `tsc --noEmit` in the loop if you want them checked. Both tools read the same `tsconfig.json` and select the same files:

```bash
tsc --noEmit && snapfirec --root ./my-lib
```

Constructs carrying runtime behaviour are lowered rather than erased:

```typescript
// src/model.ts
export enum Color { Red = 'red' }

export namespace Shapes {
  export const square = 'square';
}

export class Point {
  constructor(private readonly x: number) {}
}
```

```javascript
// dist/model.js
export var Color = /*#__PURE__*/ function(Color) {
    Color["Red"] = "red";
    return Color;
}({});
(function(Shapes) {
    Shapes.square = 'square';
})(Shapes || (Shapes = {}));
export class Point {
    x;
    constructor(x){
        this.x = x;
    }
}
export var Shapes;
```

### Compiling TSX

What JSX becomes is `jsx` in `tsconfig.json`, the same key `tsc` reads. Set it to `"react-jsx"` and JSX is lowered through the automatic runtime:

```tsx
// src/component.tsx
export const Hello = (props: { name: string }) => <div>Hello, {props.name}</div>;
```

```javascript
// dist/component.js
import { jsx as _jsx } from "react/jsx-runtime";
export const Hello = (props)=>_jsx("div", {
        children: [
            "Hello, ",
            props.name
        ]
    });
```

The runtime import is injected, never written by hand. It is an ordinary bare import afterwards: `--import-map` fails the build when nothing resolves `react/jsx-runtime`, so a missing entry surfaces at build time instead of in the browser.

| `jsx` | Output |
| --- | --- |
| unset or `"preserve"` | JSX written through untouched. No browser runs that file as-is; it is input for another tool. |
| `"react-jsx"` | Automatic runtime, importing `jsx`, `jsxs` and `Fragment` from `<jsxImportSource>/jsx-runtime`. |
| `"react-jsxdev"` | Automatic runtime against `<jsxImportSource>/jsx-dev-runtime`. |
| `"react"`, `"react-native"` | Refused. The classic runtime needs a `React` binding snapfirec does not inject. |

`jsxImportSource` picks the package the runtime comes from, defaulting to `react`. It is what points the same lowering at another library:

```json
{ "compilerOptions": { "jsx": "react-jsx", "jsxImportSource": "preact" } }
```

A `@jsxImportSource` pragma in a comment picks the runtime for its own file, over the tsconfig's:

```tsx
/** @jsxImportSource @snapfire/fsr-client */
export default function Clock() {
  return <p>{Intl.DateTimeFormat().resolvedOptions().timeZone}</p>;
}
```

```javascript
import { jsx as _jsx } from "@snapfire/fsr-client/jsx-runtime";
```

An import referenced only by an element name (`import { Badge } from "./badge.js"` used as `<Badge/>`) is kept, so type stripping cannot leave a dangling reference.

### Compiling JavaScript

`.js`, `.jsx` and `.mjs` go through the same pipeline, so a mixed tree builds in one pass. `.js` and `.jsx` emit `.js`; `.mjs` stays `.mjs`:

```javascript
// src/legacy.js
import { helper } from './helper';
console.log('starting');
export const run = () => helper();
```

```bash
snapfirec --root ./my-lib --strip-log
```

```javascript
// dist/legacy.js
import { helper } from "./helper.js";
export const run = ()=>helper();
```

### Resolving Relative Imports

Browsers resolve specifiers literally, so an extensionless import 404s. Relative specifiers are rewritten to something fetchable:

```typescript
// src/index.ts
import { state } from './state';
import { widget } from './widgets';
import { typed } from './typed.ts';
import { already } from './already.js';
import { pkg } from 'some-package';
import './theme.css';
export * from './state';

export const lazy = () => import('./state');
```

```javascript
// dist/index.js
import { state } from "./state.js";
import { widget } from "./widgets/index.js";
import { typed } from "./typed.js";
import { already } from './already.js';
import { pkg } from 'some-package';
import './theme.css';
export * from "./state.js";
export const lazy = ()=>import("./state.js");
```

Four rules. A specifier not starting with `.` is never touched, so bare names must be resolved by the page, usually with an import map:

```typescript
import { html } from 'lit';                   // stays 'lit'
```

An extension the compiler emits `.js` for is renamed rather than suffixed, which makes writing the source extension safe:

```typescript
import { a } from './a.ts';                   // becomes './a.js'
import { b } from './b.tsx';                  // becomes './b.js'
```

Any other extension is left exactly as written, so a stylesheet or data file still points at the file it names:

```typescript
import './theme.css';                         // stays './theme.css'
import data from './data.json' with { type: 'json' };
```

No extension gains `.js`, unless it names a directory, in which case it expands to that directory's `index.js`:

```typescript
import { state } from './state';              // becomes './state.js'
import { widget } from './widgets';           // becomes './widgets/index.js'
```

Static `import`, `export * from`, `export { x } from` and dynamic `import()` with a literal are all covered. A computed dynamic import is left alone, because there is nothing to rewrite:

```typescript
const mod = await import(`./locale/${lang}.js`);   // write .js yourself
```

### Resolving Path Aliases

A deep tree makes `../../src/ui/Header` the price of every import. tsc lets a project name a prefix for it with `paths`; snapfirec honours the same entries, so an alias is written once in `tsconfig.json` and the browser never sees it:

```json
{
  "compilerOptions": {
    "paths": {
      "@src/*": ["./src/*"],
      "@lib": ["./src/lib/index"]
    }
  }
}
```

```typescript
// pages/home.ts
import { greet } from "@src/util/greet";
import { lib } from "@lib";
```

```javascript
// dist/pages/home.js
import { greet } from "../src/util/greet.js";
import { lib } from "../src/lib/index.js";
```

An aliased specifier becomes the relative path from the importing module's output to the target's and then follows the rules above: `.js` is appended, a directory resolves to its `index.js` and a target that resolves to nothing fails the build the way a dangling relative import does. Declarations name the same relative path. A bare specifier no entry matches is still an external for the import map to cover, so an alias never needs an import-map entry of its own.

The matching is tsc's: at most one `*` per pattern, the longest matching prefix wins and targets resolve against `baseUrl` when it is set, against the directory holding the tsconfig otherwise. Only the first target of an entry is used, since which files exist is the build's check rather than the resolver's.

### Stripping Console Calls

Independent flags, neither on by default:

```bash
snapfirec --strip-log                         # console.log only
snapfirec --strip-debug                       # console.debug only
snapfirec --strip-log --strip-debug           # both
```

```typescript
// src/main.ts
console.log('module loaded');

export const run = () => {
  console.log('starting');
  console.debug('details', 1);
  console.warn('kept');
  doWork();
};
```

```javascript
// dist/main.js  (built with --strip-log --strip-debug)
export const run = ()=>{
    console.warn('kept');
    doWork();
};
```

Two things bound what is removed. The call has to be on `console` itself, so a logger of your own exposing the same method names survives:

```typescript
logger.log('kept');                           // kept
this.logger.debug('kept');                    // kept
console.log('removed');                       // removed
```

And it has to be a whole statement, because deleting a call used as a value would change what the surrounding expression evaluates to:

```typescript
const x = console.log('kept');                // kept
foo(console.log('kept'));                     // kept
const f = () => console.log('kept');          // kept, it is the arrow body
```

`console.info`, `console.warn`, `console.error` and the rest have no flag and always survive.

## Compiling CSS

Every `.css` file is parsed with nesting enabled, compiled against the browser targets and written to the mirrored path. Output is readable; `--minify` adds a compressed `.min.css` beside it:

```css
/* src/style.css */
body {
  font-family: sans-serif;

  .container {
    padding: 20px;
    margin: 0 auto;
  }
}
```

```css
/* dist/style.css */
body {
  font-family: sans-serif;
}

body .container {
  padding: 20px;
  margin: 0 auto;
}
```

Nesting flattening and vendor prefixing are driven by the browser targets and happen either way. `@import` is not inlined and files are not concatenated, so each input `.css` stays a separate output `.css`. A Tailwind stylesheet is the exception: Tailwind inlines what it imports. The browser resolves a kept `@import` against where the output is served, so a relative `@import` of a file the build does not compile is a warning that names the stylesheet, the import and the URL the browser will ask for.

### Importing a Stylesheet From a Module

A module may import a stylesheet for its effect. A browser cannot load CSS as a module, so the import leaves the emitted JavaScript and the sheet is listed in the build facts under the module that imported it, for whatever renders the page to link:

```typescript
// src/ui/card.ts
import "./card.css";

export function card(): string {
  return "card";
}
```

```json
{
  "sheets": {
    "ui/card.js": ["ui/card.css"]
  }
}
```

The sheet compiles like any other `.css` file in the build. Only a relative specifier with nothing imported is taken this way. An import that binds a name from a `.module.css` file is a CSS module.

### CSS Modules

A stylesheet named `<name>.module.css` is a CSS module. Its class names are scoped to the file, so two modules may both write `.title`. A script imports the module to learn what each class was named:

```css
/* src/ui/card.module.css */
.title {
  color: red;
}

.badge {
  composes: title;
  font-weight: bold;
}
```

```tsx
// src/ui/card.tsx
import styles from "./card.module.css";

export function Card() {
  return <h2 className={styles.badge}>New</h2>;
}
```

The build writes the sheet with each class renamed and binds the import to an object of those names:

```css
.card_title_htyun2 {
  color: red;
}

.card_badge_htyun2 {
  font-weight: bold;
}
```

```javascript
const styles = {
  "badge": "card_badge_htyun2 card_title_htyun2",
  "title": "card_title_htyun2"
};
```

A class is named `<file>_<class>_<tag>`. The tag is six characters worked out from the module's path under the root directory, so the name is the same on every build and on every machine.

Two builds whose pages share a document may each hold a module at the same path. `--css-module-scope` gives a build a name the tag is worked out under as well:

```bash
snapfirec --root ./blog --css-module-scope blog
```

`composes` adds the names of other classes to what the import answers: one of the same module, one of another module with `composes: base from "../shared.module.css"` and one that is not scoped with `composes: pill from global`. `:global(.plain)` in a selector leaves that class as written.

`import * as styles` binds the same object. `import { title }` binds one name. The import leaves the emitted JavaScript and the module is listed under `sheets` in the build facts, as a stylesheet imported for its effect is. So is each module it composes from.

### Targeting Browsers

Targets come from a `.browserslistrc`, searched for from the root upward, so one file at the top of a monorepo covers every package under it:

```text
# .browserslistrc
last 2 versions
not dead
> 0.2%
```

The resolved list is printed on every run, which is the fastest way to confirm the file was found:

```text
   Browser Targets: 'chrome 143, chrome 142, firefox 146, firefox 145, safari 26.2, safari 26.1'
```

The usual browserslist environment variables apply, which is the quickest way to try a different set without editing the file:

```bash
BROWSERSLIST="last 4 versions" snapfirec --root ./my-lib
```

If nothing resolves, the build says so and continues with no downlevelling and no prefixing:

```text
⚠️  No browser targets resolved: CSS will be compiled without downlevelling or prefixing
```

### Building Tailwind Stylesheets

A stylesheet that imports `tailwindcss` is built for the classes the sources name, then compiled like any other:

```css
/* styles/app.css */
@import "tailwindcss";

@theme {
  --color-brand: #e11d48;
}
```

```tsx
// src/Badge.tsx
export function Badge({ on }: { on: boolean }) {
  return <span className={clsx("rounded-full px-2 text-sm", on && "bg-brand text-white")}>new</span>;
}
```

The compiler reads every script and every plugin's output for class names where a class goes: a `class` or `className` attribute or property and the arguments of `clsx`, `cn`, `cx`, `classnames`, `twMerge`, `twJoin` and Vue's `normalizeClass`, under whatever local name an import gives them: `e` in `import { cn as e } from "./cn.js"` or the default export of `clsx`, `classnames` or `tailwind-merge`. A Svelte component's compiled output is read the same way: the `class` attributes of the markup its runtime's `from_html` builds and the value and the `class:` directives `set_class` applies. A `const` named there is read for what it holds: a string, a template, an array, an object read as a lookup table for `tones[tone]` or one field for `tones.violet`. A token a template expression touches, the `bg-` of `` `bg-${tone}` ``, is left out; list such values in the stylesheet with `@source inline("bg-{red,amber}-500")`. A tool that knows more classes than the sources show passes them in a file, one per line, optionally followed by a tab and where they come from:

```bash
snapfirec --root ./app --tailwind-classes generated/tailwind.classes
```

A class that is neither a utility nor named by a selector in any stylesheet is a warning, with the files that use it:

```text
⚠️  `flx` in src/Badge.tsx is not a Tailwind utility and no stylesheet defines it
```

The compiler never scans files for classes, so a stylesheet that names some is refused rather than built without their utilities. That covers `@source "path"`, `@source not "path"` and `@import "tailwindcss" source("dir")`. `source(none)` and `@source inline(...)` build as usual:

```text
❌ Error compiling "styles/app.css": `@source "../node_modules/acme-ui"`: snapfirec reads classes from the sources it compiles and from --tailwind-classes, not from files a stylesheet names; list the classes with `@source inline("...")` instead
```

#### Classes from vendored packages

A package's components name classes the app's stylesheet has to build. A package built with `--emit-tailwind-classes` writes them to `tailwind.classes` in its output, the same format `--tailwind-classes` reads. The file is one of the build's outputs:

```bash
snapfirec --root packages/acme_ui --minify compact --declaration --emit-tailwind-classes
```

An app names its vendor tree and the URL prefix its import map uses for it:

```bash
snapfirec --root ./app --import-map importmap.json --tailwind-vendor vendor --tailwind-vendor-base /static/js/vendor
```

For every bare specifier the sources import, the import map gives the vendored file. A package directory holding `tailwind.classes` is read from that list and its modules are not parsed. Any other vendored module is read for classes like a source with its imports followed: relative ones, absolute ones under the prefix and bare ones through the map. A minifier keeps `className:"..."` and the names a module imports, so an imported helper is followed under its new local name. A helper the bundler inlined into the module and renamed is a function like any other, so a class composed through it in a package without a list is not seen; list it with `@source inline(...)`. A vendored class that is no utility is not reported, since it is not the app's typo.

`@import` of a relative file is resolved against the stylesheet and inlined. Under `--watch` or `--driven`, a change to a script whose classes changed, to the classes file or to an imported stylesheet rebuilds the Tailwind stylesheets that read it.

## Compiling Framework Components

A single-file component, a `.vue` or `.svelte` file today, is compiled by a plugin rather than by `snapfirec` itself: a separate executable found on `PATH` as `snapfirec-<ext>`, spawned once per build and kept for its length, spoken to over stdin and stdout with one JSON object per line. `snapfirec` gains no dependency and no engine for a framework it does not compile; a project that never writes such a file never learns the plugin exists.

```text
src/
  main.ts          import Card from "./Card.vue";
  Card.vue
```

```bash
snapfirec --root . --import-map importmap.json
```

```text
   Plugin:   snapfirec-vue 0.2.1 (@vue/compiler-sfc 3.5.44)
   Plugin cache: 0 of 1 answered
   Compiling VUE: "src/Card.vue"
   Compiling CSS: "src/Card.vue"
   Compiling TS: "src/main.ts"
   Externals: 'vue'
```

Every file of one extension goes to its plugin in a single batch before anything is planned, so a project of hundreds of components pays one process start and one round trip.

### Installing a Plugin

A plugin is a crate, installed the way this compiler is:

```bash
cargo install snapfire_vue
```

Without it the build stops and says what to type and which files wanted it:

```text
❌ `snapfirec-vue` is not on PATH; `cargo install snapfire_vue` puts it there
   needed by "src/Card.vue"
```

A plugin that speaks another protocol version is refused with both versions and which side to update.

### What a Component Becomes

One source, two outputs. The module keeps the source's name, `dist/src/Card.vue`, in the dialect the plugin says it wrote: a typed `<script setup lang="ts">` comes back as TypeScript and the build strips it here, so there is one TypeScript front end rather than two. Its imports are resolved like any other module's, `./util` to `./util.js`, `vue` left bare for the import map. The styles land beside it as `dist/src/Card.vue.css`, already scoped by the plugin when the source asked for it. The build facts list every such sheet under `styles` so a host can link them:

```json
"styles": ["src/Card.vue.css"]
```

An import of the component is left as written: `import Card from "./Card.vue"` names the compiled module. FSR's host serves it as JavaScript. A module beside it whose name differs only by case or by a further extension, `card.ts` or `Card.vue.ts`, keeps an output of its own.

A diagnostic comes back structured and is printed in the build's own voice, with the file and the line:

```text
❌ src/Card.vue:3:5: Element is missing end tag.
```

One component that does not compile fails alone; the rest of the batch compiles and the build exits `1` once.

### Linking a Block to a Sibling File

A block may name its content by file:

```vue
<style src="./card.css" scoped></style>
```

The plugin never opens a file. It answers that it needs `./card.css`, the build reads the file relative to the component, sends the unit again with the content and records the file as a dependency of the component, so under `--watch` or `--driven` a save to `card.css` recompiles `Card.vue`. A plugin that asks a second time for the same unit has failed; a file that cannot be read is reported with both paths.

### Caching Plugin Output

A compile is cached under everything that went into it: the plugin's name, version and compiler string, the source, the options and every sibling file the component read. The cache lives in memory for the build and across every rebuild under `--watch` or `--driven`. It also lives on disk as `.snapfire-plugin-cache.json` in the output directory, so a cold build skips what has not changed:

```bash
snapfirec --root .
snapfirec --root .
```

```text
   Plugin cache: 0 of 3 answered
   ...
   Plugin cache: 3 of 3 answered
```

A structural rebuild, a new file or an edited `tsconfig.json`, keeps the running workers and their cache rather than booting the compiler again. The cache file is not an output: it is left out of the build facts and of `outputs`.

## Emitting Source Maps

Off by default. The `tsconfig.json` keys are the ones `tsc` defines; the flags override them:

```bash
snapfirec --source-map                        # sourceMap
snapfirec --inline-source-map                 # inlineSourceMap
```

```json
{
  "compilerOptions": {
    "sourceMap": true,
    "inlineSources": true
  }
}
```

An external map lands beside its output, with a comment pointing at it. Both JavaScript and CSS get one:

```text
dist/
  index.js       //# sourceMappingURL=index.js.map
  index.js.map
  style.css      /*# sourceMappingURL=style.css.map */
  style.css.map
```

`sources` entries are written relative to the map, so they resolve from where the map sits rather than from wherever the build ran:

```json
{ "version": 3, "sources": ["../src/ui/button.ts"], "mappings": "…" }
```

`inlineSources` embeds the pre-compilation text in the map, which makes it self-contained and means the browser needs no access to your source tree:

```json
{ "version": 3, "sources": ["../src/ui/button.ts"], "sourcesContent": ["export const button: number = 1;\n"] }
```

Inline maps embed the whole map in the output instead, so nothing extra is written:

```javascript
// dist/index.js
export const bump = (by)=>state.count += by;
//# sourceMappingURL=data:application/json;base64,eyJ2ZXJzaW9uIjoz…
```

Setting both at once is an error, as it is under `tsc`:

```text
Error: 'sourceMap' and 'inlineSourceMap' cannot both be set.
```

## Emitting a Minified Graph

`--minify` adds files rather than replacing them. The readable output stays exactly where it was and a parallel `.min` graph appears beside it:

```bash
snapfirec --minify
```

```text
dist/
  index.js       index.min.js
  state.js       state.min.js
  widgets/
    index.js     index.min.js
  theme.css      theme.min.css
```

The point of the parallel graph is that it is self-contained. Every specifier inside a `.min` file points at another `.min` file, so loading the minified entry never drags an unminified dependency in behind it:

```javascript
// dist/index.js
import { state } from "./state.js";
import { widget } from "./widgets/index.js";
import { pkg } from 'some-package';
import './theme.css';
export const lazy = ()=>import("./state.js");
```

```javascript
// dist/index.min.js
import{state}from"./state.min.js";import{widget}from"./widgets/index.min.js";import{pkg}from"some-package";import"./theme.min.css";export const lazy=()=>import("./state.min.js");
```

Bare specifiers stay bare; assets with no minified counterpart stay shared between the two graphs:

```javascript
import data from './data.json' with { type: 'json' };   // same file in both graphs
```

Two levels are available. `--minify` on its own is codegen compaction, which strips whitespace and keeps every identifier, so stack traces stay readable without a map:

```javascript
export const compute=input=>{const aVeryLongLocalName=input*2;const anotherVeryLongLocalName=aVeryLongLocalName+1;return anotherVeryLongLocalName;};
```

`--minify=full` runs the real minifier, which mangles, inlines and folds:

```javascript
const n=n=>2*n+1;export{n as compute};
```

That one needs a binary built with the `minify` feature and says so rather than quietly giving you compaction:

```text
Error: '--minify=full' needs a binary built with the 'minify' feature: cargo install snapfire_compiler --features minify
```

Source maps apply to both graphs independently:

```bash
snapfirec --minify --source-map
```

```text
dist/
  index.js       index.js.map
  index.min.js   index.min.js.map
```

## Emitting Declarations

`--declaration` (or `declaration` in `tsconfig.json`) writes a `.d.ts` beside each compiled TypeScript file:

```bash
snapfirec --root ./my-lib --declaration
```

```text
   Compiling TS: "state.ts"
   Compiling TS (dts): "state.ts"
```

```text
dist/state.js
dist/state.d.ts
```

Declarations describe types, which the minified graph shares, so `--minify --declaration` still emits one set. There is no `index.min.d.ts` and no `.d.ts.map`.

Specifiers are resolved exactly as they are in the modules, so a declaration reaches its sibling declaration by the path the browser uses for the module:

```typescript
// src/index.ts
import { state } from './state';
export const current: number = state.count;
```

```typescript
// dist/index.d.ts
import { state } from "./state.js";
export declare const current: number;
```

`"./state.js"` resolves to `state.d.ts` because that substitution is TypeScript's own, which is what lets one set of specifiers serve both graphs. Bare specifiers are left alone, since a type-only import needs no import map entry.

### Annotating Exports for It

Emit is per file, with no dependency graph, for the same reason type stripping is. That is what keeps a build free of `node_modules` and it is the whole bargain: an export the compiler would have to look in another file to describe is an error rather than a guess.

```typescript
export const inferred = build();          // ❌ TS9010
export function double(x: number) {       // ❌ TS9007
  return x * 2;
}

export const annotated: Shape = build();  // ✅
export function halve(x: number): number { // ✅
  return x / 2;
}
```

```text
❌ Error compiling "/my-lib/src/bad.ts": /my-lib/src/bad.ts:3:14: TS9010: Variable must have an explicit type annotation with --isolatedDeclarations.
```

This is TypeScript's own `isolatedDeclarations` contract, so setting `"isolatedDeclarations": true` in `tsconfig.json` makes `tsc --noEmit` report the same thing in the same terms. `snapfirec` does not read that key, since emit here is always isolated, but a project that sets it gets the errors from its editor rather than from a build.

A class keeps its private members without describing them, so nothing internal has to be annotated for the sake of the declaration:

```typescript
export declare class Toaster extends HTMLElement {
	private list;
	connectedCallback(): void;
}
```

## Delivering Assets

A module that names a file the compiler does not produce would resolve to nothing in the browser, so those files are copied whether or not you ask:

```typescript
// src/index.ts
import config from './data/config.json' with { type: 'json' };
```

```text
dist/
  index.js
  data/config.json     copied, because the emitted module names it
```

Everything else stays where it is. `--copy-assets` sweeps the rest of the selected files, which is what you want when `dist` has to be a complete servable directory:

```bash
snapfirec --copy-assets
```

```text
dist/
  index.js
  data/config.json
  img/logo.png         only with --copy-assets
  README.md            only with --copy-assets
  types.d.ts           only with --copy-assets
```

Compiled files are never also copied, so `theme.css` in the output is the compiled stylesheet rather than a byte copy of the source.

## Emitting Images and Fonts

An image or a font a module or a stylesheet names is emitted under a name that carries a hash of its bytes, so the URL changes when the file does and a server can cache it for as long as it likes. The reference is rewritten to the emitted name.

In a module, a default import of one becomes a `const`. An image is an object carrying its URL and the width and height read from its header; a font is the URL alone:

```typescript
// src/ui/Card.ts
import hero from "../img/hero.png";
import inter from "../fonts/inter.woff2";

export const picture = hero;
```

```javascript
// dist/src/ui/Card.js, built with --public-path /static/js/app
const hero = { src: "/static/js/app/img/hero.3f2a9c1e.png", width: 1600, height: 900 };
const inter = "/static/js/app/fonts/inter.8b1d0e77.woff2";
export const picture = hero;
```

Without `--public-path` the URL is resolved against the module, `new URL("../img/hero.3f2a9c1e.png", import.meta.url).href`, so the build stays mountable anywhere. Only a default import of a relative specifier is rewritten. Any other shape is left as written, as is a file outside the root.

In a stylesheet every relative `url()` naming an image or a font is rewritten the same way, still relative to the stylesheet since that is what a stylesheet's URLs resolve against:

```css
@font-face { src: url("./fonts/inter.woff2?v=2#iefix") format("woff2"); }
.hero { background: url(img/hero.png); }
```

```css
@font-face { src: url("./fonts/inter.8b1d0e77.woff2#iefix") format("woff2"); }
.hero { background: url("./img/hero.3f2a9c1e.png"); }
```

A query is dropped, since the hash does its job. A fragment is kept. A `url()` with a scheme, a root-relative path, a `data:` URI or a file of another kind is left as written.

The extensions this covers are `png`, `jpg`, `jpeg`, `gif`, `webp`, `avif`, `svg`, `ico` and `bmp` for images and `woff2`, `woff`, `ttf` and `otf` for fonts. The emitted file sits where the source did, under the output directory. The previous name is pruned on the next build like any other stale output. The minified graph shares the one copy.

Each one is listed in the build facts under `assets`, with its header read, so a tool consuming the output never opens the files to learn their size:

```json
"assets": [
  {"source": "fonts/inter.woff2", "path": "fonts/inter.8b1d0e77.woff2", "url": "/static/js/app/fonts/inter.8b1d0e77.woff2", "hash": "8b1d0e77", "kind": "font"},
  {"source": "img/hero.png", "path": "img/hero.3f2a9c1e.png", "url": "/static/js/app/img/hero.3f2a9c1e.png", "hash": "3f2a9c1e", "kind": "image", "width": 1600, "height": 900}
]
```

`url` is present when `--public-path` was given. The compiler reads headers only; it resizes, converts and subsets nothing. The header read is the `snapfire_media` crate's, the one FSR's pipeline reads through. The width and height are the displayed size: a phone photo stored 4000x3000 with EXIF orientation 6 is listed as 3000 by 4000, which is how the browser shows it.

## Compiling by an Asset Map

A tool that owns the images and fonts it serves, `fsr build` for one, decides their URLs itself and hands the compiler a map. The compiler then rewrites every reference from the map and emits nothing:

```bash
snapfirec --asset-map generated/assets.map.json
```

```json
{
  "version": 1,
  "assets": {
    "img/hero.png": {"url": "https://cdn.example.com/a/hero.3f2a9c1e.png", "width": 1600, "height": 900},
    "fonts/inter.woff2": {"url": "https://cdn.example.com/a/inter.8b1d0e77.woff2"}
  }
}
```

A row is keyed by the file's path under the root directory, with forward slashes. An import of a mapped image binds to the row's URL, width and height; a font import binds to the URL; a stylesheet's `url()` takes the URL with its fragment kept. The map is believed over the disk: no header is read and nothing is hashed, copied or listed under `assets` in the build facts. The map's types are `snapfire_compiler_wire::driven::AssetMap`, so the driver and the compiler serialize the same shape. A map of another version is refused by name.

A reference to an image or a font under the root that the map does not name is a miss. The source is not written and the build fails naming each one:

```text
❌ "ui/card.ts" names an asset the map does not define: "img/photo.jpg"
```

Under `--driven` a miss is not the end: the compiler reports the paths and waits for the driver to define them, as the next chapter says. A reference outside the root or to a file of another kind is left as written whether or not there is a map.

## Resolving Externals

A specifier that names a package rather than a file passes through untouched, because `snapfirec` has no `node_modules` to resolve it against and does not bundle:

```typescript
import { html } from 'lit';
import { debounce } from 'lodash/debounce';
```

```javascript
import { html } from 'lit';
import { debounce } from 'lodash/debounce';
```

A browser cannot resolve those on its own, so the build lists them once it knows the full set:

```text
   Externals: '@scope/pkg', 'lit', 'lodash/debounce'
   These need an import map in the page; nothing in the output resolves them.
```

Read it as a checklist for the page. Every name on that line has to appear in an import map; a name that does not is a runtime failure rather than a build one:

```html
<script type="importmap">
{
  "imports": {
    "lit": "https://cdn.jsdelivr.net/gh/lit/dist@3/core/lit-core.min.js",
    "lodash/debounce": "https://cdn.jsdelivr.net/npm/lodash-es@4/debounce.js",
    "@scope/pkg": "/assets/vendor/pkg.js"
  }
}
</script>
<script type="module" src="/assets/index.js"></script>
```

Serving a Tera site, the natural home for that block is the base template, so one file carries the versions for every page.

Two kinds of specifier never appear on the line, because nothing has to resolve them:

```typescript
import { cdn } from 'https://cdn.example.com/mod.js';   // a URL
import { local } from '/assets/vendor.js';              // root-relative
```

The third option is to avoid externals altogether. Drop a package's ESM build into your source tree and import it relatively. It stops being external: `snapfirec` compiles it as an ordinary input, rewrites its imports, folds it into the `.min` graph and caches it with everything else.

```typescript
import { html } from './vendor/lit-core.js';
```

Nothing is reported when a build has no externals, so a quiet line means the output is self-contained.

### Checking Relative Specifiers

Every build resolves each relative specifier against what it produced; a target that was never emitted fails the build:

```text
❌ "dist/index.js" imports './nope.js', which resolves to nothing
```

Nothing enables this and nothing turns it off. It needs no type information, only the output paths the build already resolved, so it catches the case a rename leaves behind: the module compiles, the output looks right and the browser 404s on a specifier nobody re-read. A dynamic `import()` with a literal argument is checked the same way, since deferring the fetch only moves when the 404 happens.

Both graphs are checked against themselves, so a `.min.js` naming an unminified sibling is reported too. Copied assets count as produced, so a stylesheet or a font the build delivers resolves.

A named import is checked against what the target actually exports, which catches the other half of a rename:

```text
❌ "dist/index.js" imports 'notExported' from './real.js', which does not export it
```

`export *` is followed, so a name a barrel offers only by re-export resolves normally. A star at a bare specifier is the one case that cannot be settled here, since only the page supplying that module knows what it carries; the importing module's names go unchecked rather than reported wrongly.

### Checking Against an Import Map

Point the build at the map the page serves and a missing entry becomes a build failure rather than a console error in production:

```bash
snapfirec --import-map ./static/importmap.json
```

```text
   Externals: 'lit', 'lodash/debounce'
   All externals resolve through "./static/importmap.json"
```

```text
   Externals: 'lit', 'lodash/debounce'
❌ 'lodash/debounce' is not resolved by "./static/importmap.json"
   imported by "src/search.ts"
Error: Build failed. See the errors above.
```

The sources that import a missing specifier are named under it, the first three by path and the rest as a count.

Resolution follows the spec rather than matching keys, so a trailing-slash key covers everything beneath it and is not reported as missing:

```json
{ "imports": { "lodash/": "https://cdn.jsdelivr.net/npm/lodash-es@4/" } }
```

```text
   All externals resolve through "./static/importmap.json"
```

Scopes are the exception. A scope selects a mapping by the URL of the module doing the importing; a build with no public path has only paths. Say where the output will be served and they can be evaluated:

```bash
snapfirec --import-map ./static/importmap.json
```

```text
⚠️  "./static/importmap.json" defines scopes, which are keyed by the importing module's URL. Without --public-path only 'imports' can be checked.
```

```bash
snapfirec --import-map ./static/importmap.json --public-path /assets/
```

```text
   All externals resolve through "./static/importmap.json"
```

## Preloading the Module Graph

Unbundled modules are discovered one hop at a time: the browser cannot ask for `state.js` until it has fetched and parsed the module that imports it. Deep graphs turn into serialised round trips and that is what bundling is usually bought to avoid.

Every build writes `.snapfire-build.json`, whose `graph` names what each entry point needs, so the page can ask for all of it at once instead:

```json
{
  "version": 2,
  "entries": ["index.js", "deferred.js", "standalone.js"],
  "externals": ["markdown-it"],
  "outputs": [".snapfire-build.json", "index.js", "deep/a.js", "deep/b.js"],
  "styles": [],
  "assets": [],
  "minified": ".min",
  "graph": {
    "index.js": ["deep/a.js", "deep/b.js"],
    "deferred.js": [],
    "standalone.js": []
  }
}
```

One file, for a page and for a packager alike. `entries` and `graph` are what a page preloads from. `sheets`, written when a module imports a stylesheet, is described under [Importing a Stylesheet From a Module](#importing-a-stylesheet-from-a-module). `outputs`, `externals`, `assets` and `minified` are what a tool that vendors this output would otherwise recover by parsing the JavaScript; the compiler already resolved every one of them. `assets` is described under [Emitting Images and Fonts](#emitting-images-and-fonts).

Paths stay in the output directory's own terms. `--public-path` is recorded as `publicPath` rather than prefixed onto every path, so one build is mountable anywhere and a consumer joins the two.

An entry point is a module nothing else statically imports, which the build works out for itself. Dependencies are transitive, cycles are walked once and stylesheets are left out because `modulepreload` is the wrong `rel` for them.

Dynamic imports are edges but never preloads, since deferring them is the point of writing one:

```typescript
export const lazy = () => import('./deferred');   // an entry of its own, not a dependency of this file
```

Paths are relative to the output directory by default, which keeps the build usable at any mount point. Give it the URL prefix and it emits URLs instead:

```bash
snapfirec --public-path /assets/
```

```json
{
  "index.js": ["/assets/deep/a.js", "/assets/deep/b.js"]
}
```

Consuming it from a Tera template keeps the base path where it already lives, on the server:

```html
{% for dep in preload[entry] %}
<link rel="modulepreload" href="{{ asset_base }}{{ dep }}">
{% endfor %}
<script type="module" src="{{ asset_base }}{{ entry }}"></script>
```

With `--minify` the minified graph is walked separately, so `index.min.js` gets a `graph` record listing `.min` dependencies and never mixes the two. It is not listed in `entries`, because `minified` states the suffix that derives it and naming both would make a consumer pair them back up.

## Keeping the Output Directory Clean

`outputs` in `.snapfire-build.json` lists what the build produced. The next build removes anything in that list it no longer produces and touches nothing else:

```bash
snapfirec                                     # dist/{button.js, panel.js}
mv src/ui/panel.ts src/ui/board.ts
snapfirec
```

```text
   Compiling TS: "board.ts"
   Compiling TS: "button.ts"
   Removed: "dist/panel.js"
```

Only manifest entries are ever deleted, which is what makes it safe to build into a directory holding files you wrote by hand:

```bash
snapfirec --root ./assets --out-dir ../static
```

```text
static/
  index.js          managed by snapfirec
  favicon.ico       never touched
  hand-written.css  never touched
```

Dropping a flag cleans up after it, so the stale `.min` graph goes when you stop asking for one:

```bash
snapfirec --minify                            # dist/button.js, dist/button.min.js
snapfirec                                     # Removed: "dist/button.min.js"
```

A failed build prunes nothing, so a compile error never deletes the outputs it could not replace.

## Watching for Changes

```bash
snapfirec --watch
```

```text
👀 watching "src"; press Ctrl-C to stop
```

Editing a file already in the build recompiles that file alone. Adding or deleting one rebuilds everything, as does editing `tsconfig.json` or `.browserslistrc`, because any of those can change which files are selected and where they land:

```text
   Compiling TS: "button.ts"                  edit, one file
   Compiling TS: "button.ts"                  add, everything
   Compiling TS: "extra.ts"
   Compiling TS: "panel.ts"
   Removed: "dist/old.js"                     delete, pruned by the full rebuild
```

A compile error is reported and the watcher keeps running, so a mistyped line does not end the session:

```text
❌ Error compiling "/my-lib/src/ui/panel.ts": /my-lib/src/ui/panel.ts:1:16: Expression expected
   waiting for changes
```

Editors save in bursts, writing a file then renaming it then touching its mode. Events are batched until the filesystem has been quiet for 120ms, so one save is one rebuild.

## Being Driven by Another Process

A tool that already watches the filesystem, `fsr dev` for one, holds one compiler open and tells it what changed rather than watching the same tree twice or starting a process per change:

```bash
snapfirec --driven
```

The first line on stdout announces the protocol, `snapfirec: driven 3`, so a driver written against another version refuses the compiler by name rather than misreading its output. Then the first build runs at once. After it, every line on stdin is a path, relative to the root or absolute; an empty line ends a batch. A batch is compiled the way `--watch` compiles what its watcher reported: a path already in the selection recompiles that file alone, a new or deleted file, `tsconfig.json` or `.browserslistrc` rebuilds everything, as does an empty batch. When the batch has been compiled one line is printed on stdout and flushed:

```text
snapfirec: rebuilt
snapfirec: failed
```

Everything else the build prints stays on stdout ahead of it, so the driver forwards lines until it reads one of the two. A failed batch keeps the process running and the next batch is compiled in full, so a driver keeps naming what changed and reads `rebuilt` once it compiles. Closing stdin ends the process. The banner is not printed and `--driven` conflicts with `--watch`.

With `--asset-map` as well, a batch that referenced an image or a font the map does not name ends differently. Before the status line the compiler lists what it could not map, one path per line under the root directory and an empty line to end the list. Then it waits:

```text
snapfirec: references
img/photo.jpg
fonts/inter.woff2

```

The driver defines each path, rewrites the map and answers one line, `mapped`. The compiler reads the map again, compiles the sources that were waiting on it and then prints `rebuilt` or `failed`. A path the driver did not define is printed as a miss and the batch fails. The constants and the map types are in `snapfire_compiler_wire::driven`, so a driver and the compiler agree on every line.

Under `--driven` the driver owns the framework plugins. The compiler starts none of its own: whenever it needs one it prints `snapfirec: plugin` and a request on the next line as JSON, then reads the driver's answer from stdin as one JSON line.

```text
snapfirec: plugin
{"ask":"hello","ext":"vue"}
snapfirec: plugin
{"ask":"compile","ext":"vue","units":[{"filename":"src/Card.vue","path":"/app/src/Card.vue","source":"…","options":{}}]}
```

The driver answers `{"answer":"hello","hello":{…}}` to a hello and `{"answer":"compiled","outcomes":[…]}` to a compile, one outcome per unit. `{"answer":"refused","why":"…"}` answers either when the plugin cannot, which fails the files of that extension. A driver that reads components itself, as `fsr` does to lower them, then runs one worker per extension for both jobs. The plugin cache works as it does under `--watch`.

## Loading the Output in a Browser

The output is ES modules and plain CSS, served as static files. Nothing else is needed at runtime:

```html
<link rel="stylesheet" href="/assets/style.css">
<script type="module" src="/assets/index.js"></script>
```

Bare specifiers that survived the build have to be resolved by the page; the build's `Externals:` line tells you exactly which:

```html
<script type="importmap">
{
  "imports": {
    "lit": "https://cdn.jsdelivr.net/gh/lit/dist@3/core/lit-core.min.js"
  }
}
</script>
<script type="module" src="/assets/index.js"></script>
```

Point production at the minified graph and it stays minified all the way down:

```html
<link rel="stylesheet" href="/assets/style.min.css">
<script type="module" src="/assets/index.min.js"></script>
```

## Wiring the Build into a SnapFire Site

Compile into the directory the `snapfire` crate serves and watches; a rebuild becomes a live reload:

```rust
let app_state = TeraWeb::builder("templates/**/*.html")
  .watch_static("static")
  .build()
  .expect("Failed to build TeraWeb app");
```

```bash
snapfirec --root ./assets --out-dir ../static --watch
```

The two watchers compose through the filesystem with nothing shared between them. A `.css` change lands in a watched directory and `watch_static` swaps the stylesheet in place; a `.js` change triggers a full page reload. Manifest pruning is what makes pointing at a shared `static/` safe.

A production build strips the development logging out of the assets the same way the `devel` feature strips it out of the server:

```bash
snapfirec --root ./assets --out-dir ../static --strip-log --strip-debug --minify
cargo build --release
```

## Checking Types

`snapfirec` strips type annotations and never reads one for meaning. `--typecheck` runs a checker over the same `tsconfig.json` once the build has emitted, and a diagnostic fails the build:

```bash
snapfirec --root ./my-lib --typecheck
# src/a.ts(3,5): error TS2322: Type 'string' is not assignable to type 'number'.
# Typecheck failed. See the diagnostics above.
```

The checker is a separate executable, `snapfiretc` from the `snapfire_typecheck` crate, so nothing about it is in this binary and whoever never passes the flag never installs it. It is found at `$SNAPFIRETC`, else beside `snapfirec`, else on `PATH`, and `--snapfiretc <path>` names it outright. Unlike the flag being absent, a missing checker with the flag given is an error.

Which TypeScript it uses is pinned rather than found: `--tsc-version <version>` asks for one, which the checker takes from its cache, from a `tsc` on `PATH` reporting that version or from a verified download, and `--tsc <path>` hands it one whose `--version` must match.

```bash
snapfirec --root ./my-lib --typecheck --tsc-version 7.0.2
snapfirec --root ./my-lib --typecheck --tsc /opt/typescript/lib/tsc --tsc-version 7.0.2
```

Under `--watch` the check runs once, with the first build, rather than per rebuild.

## Scope

`snapfirec` compiles files. These jobs belong to something else, mostly on purpose:

| Not this tool's job | Why and what covers it |
| :--- | :--- |
| Type checking | Stripping types is per-file and needs no dependency graph, which is exactly what lets a build run with no `node_modules`. A checker does the checking, over the same `tsconfig.json` and therefore the same files, in its own executable: [Checking Types](#checking-types). Declaration *emit* is here, since isolated declarations is per-file too; so is the graph check below, since resolving a specifier needs no types. Checking those types is not |
| Bundling | Output is browser-native ES modules by design. An import map resolves the bare specifiers; the `Externals:` line names them |
| Downlevelling | Every engine that can load an ES module is already ES2017 or later, so there is no lower target worth emitting for. `target` is checked for satisfiability and otherwise left to `tsc` |
| `@import` inlining | Bundling again, for stylesheets. Each input `.css` stays a separate output the browser fetches; a Tailwind stylesheet inlines its imports because Tailwind does |
| Content hashing | Not a principled exclusion, just not built. Cache busting usually belongs to whatever serves the files |

Bundling is the one worth a second look, because the reason it is usually reached for is latency rather than bundling itself. [Preloading the Module Graph](#preloading-the-module-graph) addresses that directly. What stays out of reach without it is tree shaking and cross-module mangling, both of which need the whole program in one place.

A production pipeline therefore has more than one step in it; each step is a tool that does one thing:

```bash
snapfirec --root ./assets --out-dir ../static \           # compile, then check
  --strip-log --strip-debug --minify --source-map --typecheck
cargo build --release                                     # server
```

Two consequences are worth stating outright rather than leaving to be discovered.

Nothing stops you shipping code that does not type check, so `--typecheck`, or a checker run beside this one, is load-bearing rather than optional. It is only sound because the file selection matches: both tools read the same `include`, `exclude`, `files` and `rootDir`, so neither can be looking at a file the other ignores.

And without bundling there is no tree shaking and no cross-module mangling, so `--minify=full` can only rename within a single file. That costs little for code you wrote and imported deliberately. It costs a great deal if you ever start pulling in large third-party packages, which is the point at which this set of trade-offs stops being the right one.

## Error Handling

`snapfirec` exits `0` on success and `1` on failure, printing progress on stdout and everything else on stderr. Under `--watch` nothing exits: failures are reported and the watcher waits.

```bash
snapfirec --root ./my-lib
echo $?
```

| Prefix | Meaning | Fatal |
| :--- | :--- | :--- |
| `❌` | A file failed to compile, write or copy; two sources collide | Yes |
| `⚠️` | A pattern matched nothing, a path could not be read or no browser targets resolved | No |

A component a plugin could not compile is reported the same way, from the plugin's own diagnostic with the file and the line; a plugin that is not on `PATH` is reported once for its extension, naming the binary, the command that installs it and every file that needed it; a plugin that crashed is reported with whatever it printed to stderr.

A relative specifier naming something the build did not produce is reported with the same `❌` prefix, after every file has been compiled:

```text
❌ "dist/index.js" imports './nope.js', which resolves to nothing
```

A compile error names the file, the line and the column:

```text
❌ Error compiling "/my-lib/src/bad.ts": /my-lib/src/bad.ts:2:29: Expression expected
Error: Build failed due to compilation errors.
```

Errors the parser recovers from are reported too rather than compiled into subtly wrong output, so one file can produce several lines before the build gives up.

The build does not stop at the first bad file. Every input is attempted and every failure reported, then the process exits `1` once. That makes a fix-and-rerun loop cheap and it means the output directory holds a partial build after a failure, so treat a non-zero exit as "do not ship this directory".

Failures before compilation starts abort immediately with no prefix: a malformed `tsconfig.json`, a `--root` that does not exist, a `files` entry naming a missing file, an input outside an explicit `rootDir` or a `target` below `es2017`.

```text
Error: Failed to set working directory to "./nope"

Caused by:
    No such file or directory (os error 2)
```

An absent `tsconfig.json` is not an error at all: `include` defaults to `**/*` and `outDir` to `dist`. If a build compiles the wrong tree, check the banner before suspecting the file's contents, since it reports every resolved value the build actually used:

```text
   Config:   "tsconfig.json"
   Root Dir: "src"
   Output:   "dist"
   Sources:  ["src/**/*"]
```
