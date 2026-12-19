# Usage Guide: snapfire_fsr_lower

How to lower a loader or an actions module, what the recogniser accepts, how it reads the context and how residue is reported.

## Table of Contents

* [Core Concepts](#core-concepts)
* [Quick Start](#quick-start)
* [Lowering a Loader](#lowering-a-loader)
* [Lowering Actions](#lowering-actions)
* [Reading the Context](#reading-the-context)
* [Calling Services](#calling-services)
* [Writing the Session](#writing-the-session)
* [Guarding](#guarding)
* [Using Lambdas](#using-lambdas)
* [Reading a Schema](#reading-a-schema)
* [Folding Session Defaults](#folding-session-defaults)
* [Reading Residue](#reading-residue)
* [Splitting a Route Module](#splitting-a-route-module)
* [Lowering a Vue Component](#lowering-a-vue-component)
* [Error Handling](#error-handling)

## Core Concepts

* **Loader module** exports `load`, an async function or arrow taking the context.
* **Actions module** exports constants built with `action(body)` or `action<Input>(body)`, each taking the context; the body is an arrow with a block or an expression body or a function expression and anything else is refused.
* **Context** is the body's first parameter, either `ctx` or a destructuring of `params`, `query`, `session`, `services`, `identity`, `input` and `now`.
* **Read** is a context field the IR knows: `params.x`, `query.x`, `session.x`, `identity.x`, `input`, `now`.
* **Call** is `await services.<service>.<method>({ ...args })`, the only call shape besides builtins.
* **Builtin** is one of a fixed set the lowerer knows by spelling: `String`, `Number`, `BigInt`, `Object.entries`, `Object.keys`, `Object.values` and `.length`; the array methods `map`, `filter`, `reduce`, `reduceRight`, `find`, `findIndex`, `findLast`, `findLastIndex`, `some`, `every`, `flatMap`, `toSorted`, `toReversed`, `toSpliced`, `with`, `slice`, `at`, `indexOf`, `concat`, `entries`, `keys` and `values`, plus `sort`, `reverse`, `fill` and `copyWithin` over an array the expression builds; the `Math` functions and the `Number` constants, `Array.from`, `Array.of`, `Object.assign` onto an object written in place, `Object.freeze`, `Object.hasOwn`, `Object.is`, `Object.groupBy`, `Map.groupBy`, the `Object` and `Reflect` reflection functions, `Symbol.for`, `JSON.rawJSON`, `BigInt.asIntN`, `BigInt.asUintN`, `String.raw`, `String.fromCharCode`, `String.fromCodePoint`, `Date.UTC`, `JSON.stringify`, `isFinite`, `parseFloat`, `encodeURI`, `decodeURI` and `encodeURIComponent`; the string methods `toFixed`, `toPrecision`, `toExponential`, `repeat`, `join`, `split`, `trim`, `toUpperCase`, `toLowerCase`, `includes`, `startsWith`, `endsWith`, `replace`, `slice`, `at`, `indexOf`, `padStart`, `padEnd`, `substring`, `substr`, `normalize`, `isWellFormed`, `toWellFormed` and `toLocaleString("en-US")`.
* **Lambda** is an arrow function passed to an array method: one expression or a block of `const`s, `if` branches and `return`s.
* **Number and bigint** lower differently: `1` is a float, `1n` is an integer, as in TypeScript.
* **Residue** is anything else, reported with its position and never guessed at.
* **Imports** are ignored; a name that resolves to one is residue at its use, not at the import.
* **Schema** is a module of exported interfaces and string-literal unions that `read_schema` turns into contract types.
* **Owner** is what renders a lowered component in the browser: `fsr` for composition, which nothing renders again, `react` or `vue` for a component a framework hydrates.

## Quick Start

```rust
use snapfire_fsr_lower::{lower_actions, lower_loader};

let body = lower_loader("routes/page.loader.ts", r#"
  export async function load({ params, services }) {
    return { products: await services.shopping.listProducts({ tag: params.tag }) };
  }
"#)?;

let actions = lower_actions("routes/cart/actions.ts", r#"
  export const checkout = action(async ({ session, services }) => {
    const order = await services.shopping.placeOrder({ lines: Object.entries(session.cart ?? {}) });
    session.cart = {};
    return order;
  });
"#)?;
assert_eq!(actions[0].export, "checkout");
```

## Lowering a Loader

`lower_loader` finds the exported `load` and lowers its body. The context parameter may be destructured or named.

```rust
let destructured = lower_loader("page.loader.ts", "export async function load({ params }) { return { id: params.id }; }")?;
let named = lower_loader("page.loader.ts", "export const load = async (ctx) => { return { id: ctx.params.id }; };")?;
assert_eq!(destructured, named);
```

A module with no `load` is `LowerError::MissingExport`.

## Lowering Actions

`lower_actions` lowers every exported `action(...)` in file order. The type argument, when present, is recorded as the input type name for the contract. An object type written inline is recorded as `input_type` instead, for the build to name in the contract. So is a type alias or an interface the module declares.

```rust
let actions = lower_actions("actions.ts", r#"
  export const addToCart = action<AddToCart>(async ({ input, session }) => {
    session.cart[String(input.product_id)] = input.quantity;
  });
"#)?;
assert_eq!(actions[0].input.as_deref(), Some("AddToCart"));
```

Exports that are not actions are skipped, so a module may also export types and helpers the body does not call.

## Reading the Context

Each context field lowers to a read. Reading a root as a whole is residue, since a body has no use for it.

```ts
params.id             // Expr::Param("id")
query.tag             // Expr::Query("tag")
session.cart          // Expr::Session("cart")
identity.subject      // Expr::Identity(["subject"])
identity.claims.role  // Expr::Identity(["claims", "role"])
input.quantity        // Expr::Field(Expr::Input, "quantity")
now                   // Expr::Now, also ctx.now
```

## Calling Services

A call names a service and a method under `services` and passes one object literal. Shorthand properties and `await` are understood; a spread or a second argument is residue.

```ts
await services.shopping.getProduct({ id: BigInt(params.id) })
await services.shopping.placeOrder({ lines })
```

`services` is not a value. A body may hand it to a helper whose parameter is typed `Ctx["services"]`. Inside that helper the parameter is `services` again, so its calls are named in the plan like the loader's own. A helper whose parameter has another type can't call through it.

```ts
export async function repoStars(services: Ctx["services"]): Promise<number | null> {
  try {
    const repo = await services.github.getRepo({ owner: "excsn", repo: "snapfire" });
    return Number(repo.stargazers_count);
  } catch {
    return null;
  }
}

export async function load({ services }: Ctx<"/">) {
  return { stars: await repoStars(services) };
}
```

## Writing the Session

Assignments and deletes under `session` lower to session statements. Anything under another root is residue.

```ts
session.cart = {};                       // Stmt::SessionSet { key: "cart", path: [] }
session.cart[key] = wanted;              // path: [Var("key")]
session.prefs.theme = "dark";            // path: [Lit("theme")]
delete session.cart[key];                // Stmt::SessionDelete
session.extend(7200);                    // Stmt::SessionExtend, not in a loader
```

`session.extend(seconds)` moves the session's end to that many seconds from now. An action, a route handler or middleware may call it; a loader runs on every navigation, so `lower_loader` refuses it as residue.

## Guarding

`if (cond) fail("kind", "message")`, bare or in a one-statement block, lowers to a guard. A bare `fail(...)` statement is a guard that always fires. The kind and the message must be string literals.

```ts
if (lines.length === 0) fail("invalid", "the cart is empty");
if (!identity?.subject) { fail("unauthorized", "sign in first"); }
```

## Using Lambdas

Array methods take an arrow function written in place. Its parameters may be names, an array pattern or an object pattern of plain names; the pattern reads as indexes or fields of a positional parameter named `$0`, `$1` and so on.

```ts
catalog.filter((p) => session.cart[String(p.id)])
Object.entries(session.cart).map(([id, quantity]) => ({ product_id: BigInt(id), quantity }))
lines.reduce((sum, l) => sum + l.price_cents * l.quantity, 0n)
```

A lambda body with statements other than one `return` is residue.

## Reading a Schema

`read_schema` reads every exported interface and string-literal union. Fields map onto the contract: `string`, `number`, `bigint`, `boolean`, `null`, `T[]`, `Array<T>`, `Record<string, T>`, typed arrays, named references, `?` and `| null` as optional.

```rust
use snapfire_fsr_lower::read_schema;

let types = read_schema("schemas/session.ts", r#"
  export interface Session { cart?: Record<string, bigint> }
  export type Theme = "dark" | "light";
"#)?;
assert_eq!(types[0].name, "Session");
```

An inline object type, a union of two real types or a generic reference is residue with its line, since the contract has no shape for it. `bigint` becomes `I64` and `number` becomes `F64`.

## Folding Session Defaults

`export const defaults` beside the `Session` interface names the value a body reads when a key is absent. `read_session_defaults` lowers the literals. `lower_loader_with` or `lower_actions_with` fold them into every read of that key as `session.key ?? default`.

```rust
use snapfire_fsr_lower::{lower_loader_with, read_session_defaults};

let defaults = read_session_defaults("schemas/session.ts", r#"
  export interface Session { cart: Record<string, bigint> }
  export const defaults: Session = { cart: {} };
"#)?;
let body = lower_loader_with("page.loader.ts", source, &defaults)?;
```

`lower_loader` and `lower_actions` are the same with no defaults. A key without a default reads plain.

## Reading Residue

A `Residue` names the file, the one-based line and column and the construct. Its `Display` is the diagnostic line a build prints.

```rust
use snapfire_fsr_lower::LowerError;

match lower_loader("routes/x/page.loader.ts", source) {
  Ok(body) => emit(body),
  Err(LowerError::Residue(r)) => eprintln!("{r}"),
  Err(other) => eprintln!("{other}"),
}
```

```
routes/x/page.loader.ts:5:18: `slugify` is not bound here; an import the build cannot follow or a name from outside the body
```

## Splitting a Route Module

A page or a layout is composition, so what only a framework can run moves out of it into an island beside it. `extract_route` does that before the module is lowered: the smallest JSX subtree using the page's state, handlers or effects becomes `page.island0.tsx` and the page places it with the values it reads as props.

```rust
use snapfire_fsr_lower::component::ComponentSet;

let mut set = ComponentSet::new(&app);
match set.extract_route("routes/talk/[id]/page.tsx#default") {
  Ok(Some(split)) => println!("{} took {}", split.island, split.holds.join(", ")),
  Ok(None) => {}
  Err(why) => println!("kept: {why}"),
}
set.lower("routes/talk/[id]/page.tsx#default")?;
```

```text
routes/talk/[id]/page.island0.tsx#default took clashes, setClashes
```

`split.page` and `split.source` are the two files as the build writes them into its bundle overlay; neither is written to the app. A layout whose state reaches one of its slot props cannot be split and `Err` says so. `lower_route` handles residue in the module's own body the same way after a failed `lower`: the statement or element the lowerer stopped in moves into an island and the page lowers again.

A component the page renders that does not lower does not fail the page either. The placement lands in `browser_only` and `jsx_pragma` names the JSX runtime its file asks for, if any; without one the island is the application's JSX framework's:

```rust
set.lower("routes/venue/page.tsx#default")?;
for (module, residue) in &set.browser_only {
  let runtime = set.jsx_pragma(module).unwrap_or_else(|| "the application's".to_owned());
  println!("{module} renders in the browser under {runtime} JSX runtime: {residue}");
}
```

```text
src/ui/LocalClock.tsx#default renders in the browser under the application's JSX runtime: src/ui/LocalClock.tsx:2:23: `Intl` is not bound here; an import the build cannot follow or a name from outside the body
```

## Lowering a Vue Component

A `.vue` file is lowered from what `snapfirec-vue` says it is rather than from its text: ask the plugin to describe it, hand the description to the set and lower the placement. The component comes out marked for the Vue adapter and renders under Vue's markup rules.

```rust
use snapfire_compiler_wire::{Options, Outcome};
use snapfire_fsr_lower::component::ComponentSet;
use snapfire_vue::Compiler;

let compiler = Compiler::new()?;
let source = std::fs::read_to_string(app.join("src/ui/Tonight.vue"))?;
let Outcome::Described(described) = compiler.describe("src/ui/Tonight.vue", &source, &Options::default(), &Default::default())? else { panic!("refused") };

let mut set = ComponentSet::new(&app);
set.describe("src/ui/Tonight.vue", described);
set.lower("routes/layout.tsx#default")?;
assert!(set.components.iter().any(|(m, _)| m == "src/ui/Tonight.vue#default"));
```

A described component that holds what the front end does not read does not take the page with it: the page lowers, the component stays in `foreign` and `foreign_residue` says why, with the `.vue` file's own line.

```rust
set.lower("routes/page.tsx#default")?;
for (module, residue) in &set.foreign_residue {
  println!("{module} mounts in the browser: {residue}");
}
```

```text
src/ui/Box.vue#default mounts in the browser: src/ui/Box.vue:5:16: `v-model` on `<div>`
```

`v-model` lowers on an input, a checkbox, a radio, a textarea, a select and a `.vue` child; on any other element it is residue, which is what holds `Box.vue` here.

The crate's `tests/vue.rs` renders each fixture in Rust and through Vue's own server renderer in the plugin's QuickJS and compares the bytes, which is where a new rule is checked.

## Error Handling

`LowerError` has six variants. `Parse` carries the parser's message with its position. `MissingExport` names the export a loader module lacks. `Residue` wraps a `Residue`, which is also its own error type with `file`, `line`, `column` and `message` fields. `Reach` and `Extension` carry the residue of an extension used where it cannot be. `Retired` is a spelling FSR does not take, such as `export default tree(Layout)`, with what to write instead.

```rust
use snapfire_fsr_lower::{LowerError, Residue};

let outcome = lower_loader(file, source);
let residue: Option<Residue> = match outcome {
  Err(LowerError::Residue(r)) => Some(r),
  _ => None,
};
```
