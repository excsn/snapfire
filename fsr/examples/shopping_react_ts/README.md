# shopping_react_ts

A storefront built the way SnapFire FSR expects an application to be built: the loaders and actions are TypeScript, lowered at build time and run by the Rust host; the pages are React islands hydrated in the browser; the services it calls are described only by the documents they publish, one OpenAPI and one `.proto`.

`fsr/examples/` is its own cargo workspace, separate from the one that builds the framework, so both examples resolve the way a crate outside this repository would.

## Run it

Four commands, from a fresh checkout. Only the last one is needed again afterwards.

```sh
# 1. the two tools
cargo install snapfire_compiler snapfire_fsr_cli

# 2. the browser build of the fsr client library
cd fsr/client
snapfirec --source-map --public-path /static/js/fsr --import-map importmap.json

# 3. type declarations for the editor, into a gitignored types/
cd ../examples/shopping_react_ts
fsr types app

# 4. generate, bundle, build and run, then keep doing so as files change
fsr dev app
```

Then open <http://127.0.0.1:32080>. Boot prints the routes, the sources, the actions, the modules rendered on the server, the services and what the host inferred.

Step 2 is the browser build of the client library, which git does not carry. Step 3 is best effort: skip it and the app still runs, the editor just types every import as `any`. There is no `npm install`, because `app/vendor/` holds the runtime modules and is committed.

Step 4 is what the loop redoes as files change. By hand it is:

```sh
fsr build app                   # the plan, the contracts, the generated TypeScript and the browser bundle
cargo run                       # the server
```

`fsr build` generates and then bundles, in that order because the bundle compiles the island registry the generation writes. It finds the compiler at `$SNAPFIREC`, else beside `fsr`, else on `PATH`, so step 1 has to have happened.

## Three servers, one binary

| Port | What |
| --- | --- |
| 32080 | the FSR host, the only one the browser talks to |
| 32081 | the shopping service over HTTP, described by `app/clients/shopping.openapi.json` |
| 32082 | the inventory service over gRPC, described by `app/clients/inventory.proto` |

The shopping document says how long its answers hold: `listProducts` and `getProduct` carry `x-sf-cache`, shared for thirty seconds under the `catalog` tag, the list with a two-minute stale window and `placeOrder` carries `x-sf-writes: ["catalog"]`, so an order drops both. `[cache.data]` in `config/fsr.common.toml` turns that on and the report lists it under `cached`. The inventory over gRPC says the same in its `.proto`: `getStock` carries `option (snapfire.fsr.cache)`, shared for thirty seconds under the `catalog` tag, so an order drops it with the rest.

The two backends stand in for services this application does not own. It reaches both through one typed registry; neither the loaders nor the pages can tell which transport a call uses.

## Photos and type

Every product has a photo under `app/src/img/products/`, which `app/src/ui/photos.ts` maps by the file the catalog names, so a card or the detail hero lowers to one `<picture>` branch per photo and the browser writes the same one. The build derives six variants per photo, two formats at three widths. The catalog page fetches the 640 AVIF set, 31 KB for fourteen cards against 200 KB for the originals; the catalog loader's `meta` preloads the first card's photo and the detail hero loads eagerly at high priority. Inter sits under `app/fonts/` with `[fonts.sans]` in the configuration, so the body face is `var(--font-sans)` and a line of its Arial fallback takes the room Inter will. `app/routes/opengraph-image.png`, its `.alt.txt` and `twitter-image.png` are the card every page shows when its link is shared. The root layout's `meta` adds `appleAppBanner("375380948")`, a Smart App Banner for Apple's Apple Store app, which Safari on iOS shows above every page. Guide chapter 108 walks through it.

## What is where

```
app/                    the TypeScript application
  routes/               a directory per route: page.tsx, page.loader.ts, actions.ts, loading.tsx; index, product, cart, order and dispatch
  tests/                body tests, page specs and the client library's specs, run by fsr test
  schemas/              the session shape and each action's input
  clients/              the service documents, imported into the contract
  src/ui/               components the pages share
  styles/               plain CSS, linked into the head by convention
  vendor/               React and SweetAlert2, committed, no npm
  demo/                 a stand-in analytics tag the root layout's meta loads once the page is idle, served at /static/demo
  importmap.json        the bare specifiers the browser resolves
  tsconfig.json         generated: the @app, @routes, @src, @schemas and @generated aliases
config/fsr.common.toml         listen address, session key, each service's base URL
src/backend/            the two services this example pretends not to own
src/routes.rs           the one route added in Rust
build.rs                compiles inventory.proto for the gRPC backend
```

The pages are rendered on the server without a JavaScript engine: the build lowers each `page.tsx` and the components under `src/ui/` to a render tree in the plan file, the host renders it in Rust and React hydrates the islands inside the markup in the browser. The `rendered` rows at boot say which modules that covers; a module the build cannot lower is listed as `client` with the line that decided it and mounts in the browser only.

`routes/dispatch/[id]` is the page with a part that arrives late. Its loader waits for the product and returns the warehouse's answer without waiting for it, so the page ships with "Asking the warehouse…" where the line goes and the line streams in when the gRPC service answers.

Generated output is not committed. `fsr build` writes `app/generated/`: the plan file, one contract per document, the TypeScript a body is written against and both tsconfigs.

## Changing it

While `fsr dev app` runs:

| You changed | It does |
| --- | --- |
| a page, a component or the CSS | rebundles; reload the page |
| a loader, an action, a schema or a service document | regenerates, rebundles and restarts the server |
| Rust under `src/`, `build.rs`, `Cargo.toml` or `config/` | rebuilds and restarts the server |
| the fsr client library under `fsr/client/src` | nothing; step 2 again, then save any page |
| a dependency the browser loads | nothing; `fsr add app <name>@<version>`, then `fsr types app` |

A step that fails leaves the running server up and waits for the next change. A restart drops the in-memory sessions, so a page edit never causes one: the server is restarted only when the generated files differ.

## Styles

Most of the storefront's styles are in `app/styles/app.css`. Two components keep theirs beside them as CSS modules, whose class names are scoped to the file:

```tsx
// app/src/ui/Thumb.tsx
import styles from "./thumb.module.css";

<Picture src={PHOTOS[image.file]} alt="" className={styles.card} />
```

`thumb.module.css` styles a product photo on a card, on a cart line and on the product's page, each class composing the one they share. A card is an island the browser mounts and the product's page is rendered on the server. Both write the same names. `help.module.css` styles the order help island, which steps on the server.

## Tests

```sh
cargo test                       # the Rust suite
fsr test app   # the body tests, page specs and client specs under app/, no Node
```

Imports across folders use the aliases the build writes into `tsconfig.json`, `@src/ui/Header` or `@generated/client` and snapfirec turns them into relative paths in the bundle. The body tests are `app/tests/cart/loader.test.ts` and `app/tests/cart/actions.test.ts`: each builds a context with `ctx({ session, services, input })`, mocking a service method as a plain function, runs the loader or action and asserts on what came back, on `c.session` and on `c.trace.calls`. They are TypeScript the build lowers and the host's interpreter replays, so the body under test runs where it runs in production. A mock that answers something the contract rejects fails with the method's name. The page specs, `tests/cart/page.spec.tsx`, `tests/index/page.spec.tsx`, `tests/product/page.spec.tsx` and `tests/ui/Header.spec.tsx`, render a page into a DOM inside the same `fsr test` run: QuickJS in process, linkedom for the document, React's development build so a hydration mismatch is reported in words. A page the build lowered is hydrated over the server's own markup; a click that calls an action runs the lowered action through the interpreter under the spec's `ctx`, with the mocked services behind the contract. `tests/product/loading.spec.tsx` hydrates the loading module the product route streams behind and `tests/order/page.spec.tsx` the order page a checkout lands on, after the toast has run its course. `tests/navigation.spec.tsx` loads the catalog through the stock host, built inside the runner over `config/fsr.common.toml` with the spec's mocks as its transport, clicks through to the cart and asserts the document survived while the page swapped. `tests/activity.spec.tsx` turns navigation activity on for one spec and steps back from the cart to an order: the order page's markup comes back as it was left and its `OrderHelp` island mounts afresh, since React 18 has no `<Activity>` to pause it under. `tests/client/` holds the client library's own specs, values, payload, boot and actions, run here because this app vendors React and serves the library. The compiled specs and the test-only builds land in `app/.fsr/test/`, which is ignored.

27 tests covering the catalogue, its ordering rules and reading an order back, the storefront over a mock transport with no backend running, plus the gRPC transport against a real tonic server on a port it picks.
