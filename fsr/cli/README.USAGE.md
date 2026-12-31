# Usage Guide: snapfire_fsr_cli

How to lay out an application's routes, clients and schemas, run a build and read the report and the files it writes. What to do when a body is residue.

## Table of Contents

* [Core Concepts](#core-concepts)
* [Quick Start](#quick-start)
* [Laying Out Routes](#laying-out-routes)
* [Writing a Loader](#writing-a-loader)
  * [Titling the Document](#titling-the-document)
  * [Seeding the Store](#seeding-the-store)
  * [Naming the Paths](#naming-the-paths)
* [Writing a Layout](#writing-a-layout)
* [Filling a Layout's Slots](#filling-a-layouts-slots)
* [Writing Actions](#writing-actions)
* [Writing a Route Handler](#writing-a-route-handler)
* [Writing Middleware](#writing-middleware)
* [Reading Headers and Cookies](#reading-headers-and-cookies)
* [Styling with Tailwind](#styling-with-tailwind)
* [Choosing a Theme](#choosing-a-theme)
* [Signing In](#signing-in)
* [Importing a Service](#importing-a-service)
* [Declaring the Session and Action Inputs](#declaring-the-session-and-action-inputs)
* [Reading the Generated Types](#reading-the-generated-types)
* [Registering the Islands](#registering-the-islands)
* [Typing Pages and Calling Actions](#typing-pages-and-calling-actions)
* [Vendoring a Package](#vendoring-a-package)
* [Adopting a Direction](#adopting-a-direction)
* [Moving an App onto the Client and Host Imports](#moving-an-app-onto-the-client-and-host-imports)
* [Fetching Declarations](#fetching-declarations)
- [Checking a Deployment](#checking-a-deployment)
- [Writing the Deploy Tree](#writing-the-deploy-tree)
  - [Deploying an application with no crate](#deploying-an-application-with-no-crate)
* [Reading the Generated tsconfig](#reading-the-generated-tsconfig)
* [Building](#building)
* [Building Strictly](#building-strictly)
* [Typechecking](#typechecking)
* [Linting](#linting)
* [Running the Specs](#running-the-specs)
* [Serving Images and Fonts](#serving-images-and-fonts)
* [Building a Site](#building-a-site)
* [Building a Shell](#building-a-shell)
* [Serving Without a Rust Project](#serving-without-a-rust-project)
* [Opening the App in a Window](#opening-the-app-in-a-window)
  * [Looking inside the dev window](#looking-inside-the-dev-window)
* [Packaging a macOS App](#packaging-a-macos-app)
  * [Opening the window from a crate's main](#opening-the-window-from-a-crates-main)
  * [Receiving files from Finder](#receiving-files-from-finder)
  * [Releasing with release_app](#releasing-with-release_app)
* [Running a Terminal App](#running-a-terminal-app)
* [Rendering a Route with Tera](#rendering-a-route-with-tera)
* [Writing Pages in MDX](#writing-pages-in-mdx)
  * [Importing a file and picking one by its data](#importing-a-file-and-picking-one-by-its-data)
  * [Listing a collection](#listing-a-collection)
  * [Mapping markdown's elements](#mapping-markdowns-elements)
  * [Configuring MDX](#configuring-mdx)
* [Serving Locales](#serving-locales)
* [Prerendering](#prerendering)
* [Hoisting Render-Path Calls](#hoisting-render-path-calls)
* [Deferring an Element's Definition](#deferring-an-elements-definition)
* [Writing an Element's Shadow Template](#writing-an-elements-shadow-template)
* [Placing an Island in Server Mode](#placing-an-island-in-server-mode)
* [Calling the Standard Library](#calling-the-standard-library)
* [Writing an Extension](#writing-an-extension)
* [Reading the Report](#reading-the-report)
* [Reading the Plan File](#reading-the-plan-file)
* [Viewing One Body](#viewing-one-body)
* [Naming the Shell](#naming-the-shell)
* [Answering a Residue Diagnostic](#answering-a-residue-diagnostic)
* [Counting What Does Not Lower](#counting-what-does-not-lower)
* [Building an Application With a Crate](#building-an-application-with-a-crate)
  * [Running the build from a program](#running-the-build-from-a-program)
* [Running Programs Before and After the Build](#running-programs-before-and-after-the-build)
* [Error Handling](#error-handling)

## Core Concepts

* **App directory** is the directory that holds `routes/`; `fsr` writes `generated/` under it.
* **Route** is a directory under `routes/` that holds `page.tsx`.
* **Pattern** comes from the directory path: `index` is `/`, `[id]` is `{id}`, `[...rest]` is `{*rest}`.
* **Source id** is the route's segments joined with `.`, `index` for the root, a parameter contributing `$<name>`, so `routes/product/[id]` is `product.$id`; it names the loader. The marker is why a route and its parameterised child are two ids rather than one. Its props type drops it: `product.$id` is `ProductIdProps`.
* **Action id** is `<source id>.<export>`, so `routes/cart/actions.ts` exporting `checkout` is `cart.checkout`.
* **Middleware** is `middleware.ts` at the top of the app, run before every request that is not a static file with the request line as `request` and `next` to run the route; it answers with a `Response`, its own or the route's.
* **Locale** is a request attribute the host resolves from the path prefix, the cookie and `Accept-Language` under a `[locales]` section, read as `ctx.locale` in every body and as `useLocale()` in a component; the prefix is stripped before the route matches, so no route carries a locale segment.
* **Handler** is an export of a directory's `route.ts` named `GET`, `POST`, `PUT`, `PATCH` or `DELETE`, answered with JSON rather than a document; its id is `<route id>.<METHOD>`. A directory is a page or a handler, never both.
* **Layout** is `layout.tsx` in a routes directory: an island that wraps every page beneath it and renders the page where it puts `children`; its `layout.loader.ts` is its loader, named for the module it feeds the way `page.loader.ts` is.
* **Slot** is a named region a layout places beside its page, as a prop of that name or `<Slot name>`. A parallel slot is `slots/<name>/` beside the layout, holding the ordinary route files, with the source id `layout.<name>`.
* **Variant** is `page.<slot>.tsx` beside a route's `page.tsx`: the rendering a soft navigation opens in that slot of the nearest layout declaring it, sharing the page's loader. It streams behind `loading.<slot>.tsx` when there is one.
* **Module id** is the page's path with `#default`, `routes/cart/page.tsx#default`; the client registers islands under it.
* **Shell** is the module every route's root node renders through, `shell#document` unless told otherwise.
* **Error module** is a route's own `error.tsx`, falling back to `routes/error.tsx` for every page. `error.<kind>.tsx` beside it answers one failure kind on its own, `error.not-found.tsx` for `not_found`; a route that declares any boundary supplies every kind itself.
* **Route file** is a `page`, a `layout`, a `loading`, an `error` or a `not-found` under `routes/`, written as `.tsx`, `.ts`, `.jsx`, `.js`, `.svelte` or `.vue`. A Svelte or Vue route file with nothing for the browser is static.
* **Loading module** is a route's `loading.tsx`; its presence marks the node deferred with that fallback.
* **Late part** is what a page holds under `<Suspense>` around a field its loader returns without waiting for it. The build moves it into a deferred segment of its own with the boundary's `fallback`.
* **Not-found module** is `routes/not-found.tsx`, rendered with status 404 for a path no route matches; it receives `params.path`.
* **Lowered** is the owner of every source and action the build emits; the host may override any of them in Rust.
* **Client** is a document under `clients/`, `<name>.openapi.json`, `<name>.proto` or `<name>.graphql`, imported as the service `<name>`; the host reaches the first over HTTP, the second over gRPC and the third by posting each operation to the endpoint.
* **Schema** is a TypeScript module under `schemas/` whose exported interfaces become contract types; one named `Session` types `ctx.session`.
* **Generated** is `generated/`, rewritten on every build: `plan.sexp`, `locale.data`, `services.d.ts`, `host.ts`, `contracts/`, `islands.ts` and `client.ts`, plus `tsconfig.json`, `tsconfig.build.json` and `tsconfig.browser.json` beside it. All of it is build output, ignored by git and rebuilt by `fsr build` and `fsr dev`. The tsconfig maps `@snapfire/fsr` to `generated/fsr`, so a body imports `Ctx`, `action` and `fail` from that bare name and gets the app's own types.
* **Vendor** is `vendor/`, committed: the runtime modules the browser loads, one directory per package, written by `fsr add` from esm.sh and named in `importmap.json`.
* **Types** is `types/`, gitignored: the declarations of every package the import map names, one directory per package, written by `fsr types` and path-mapped by the generated tsconfig. Never served, never load-bearing.
* **Layout** is where those live: `vendor/`, `types/`, `importmap.json` and `/static/js/vendor` by default; a site serves its vendor tree under its own prefix.

## Quick Start

```
app/
  clients/   shopping.openapi.json
  schemas/   session.ts  cart.ts
  routes/
    error.tsx      error.not-found.tsx
    not-found.tsx
    layout.tsx     layout.loader.ts
    slots/promo/   page.tsx  page.loader.ts
    index/         page.tsx  page.loader.ts
    product/[id]/  page.tsx  page.modal.tsx  page.loader.ts
    cart/          page.tsx  page.loader.ts  actions.ts
```

```sh
fsr build app --verbose
```

```
routes    /                      routes
          /cart                  routes/cart
          /product/{id}          routes/product/[id]
sources   $root                  lowered     routes/page.loader.ts
          cart                   lowered     routes/cart/page.loader.ts
          product                lowered     routes/product/[id]/page.loader.ts
actions   cart.addToCart         lowered     routes/cart/actions.ts
          cart.checkout          lowered     routes/cart/actions.ts
services  shopping               http        clients/shopping.openapi.json
schemas   AddToCart              schemas/cart.ts
          Session                schemas/session.ts
wrote app/generated/plan.sexp
wrote app/generated/contracts/shopping.json
wrote app/generated/contracts/schemas.json
wrote app/generated/services.d.ts
wrote app/generated/host.ts
```

The build then checks the host features the application calls for against the binary that will serve it, as the host itself would at boot. An application with no crate is served by `fsr serve` and `fsr-server`, which both carry the host's `stock` features. One with its own crate is checked against the features cargo resolves for `snapfire_fsr_host` in it, so a missing feature stops the build and names where to turn it on:

```
this host is built without features the application calls for:
  needs the host's `tls` for [server.tls]
turn them on for snapfire_fsr_host in /path/to/project/Cargo.toml
```

A client's transport and a `.tera` template are printed as `features` rows rather than refused, since a crate can answer them in code: by handing the host its services or by registering its own evaluator.

## Laying Out Routes

A directory is a route when it holds `page.tsx`. Directories without one are only path segments.

```
routes/page.tsx                  /                source id $root
routes/index/page.tsx            /index
routes/product/[id]/page.tsx     /product/{id}
routes/docs/[...rest]/page.tsx   /docs/{*rest}
routes/admin/users/page.tsx      /admin/users     source id admin.users
routes/(shop)/cart/page.tsx      /cart            source id (shop).cart
```

A directory named in parentheses is a group: it adds nothing to the URL and its `layout.tsx` wraps only the routes beneath it, so `/about` and `/dashboard` can take different layouts with no prefix between them:

```
routes/(marketing)/layout.tsx
routes/(marketing)/about/page.tsx     /about
routes/(app)/layout.tsx
routes/(app)/dashboard/page.tsx       /dashboard
```

Two routes in different groups that match the same URL fail the build with `BuildError::ClaimedPattern`, naming both directories.

Routes are emitted sorted by pattern, so entry ids are stable across builds regardless of file system order. A directory holding `route.ts` instead of a page is a handler route with the same pattern rules; one holding both fails the build.

A `not-found.tsx` at the top of `routes/` is not a route. It is the page the host renders with status 404 when nothing matches. It receives the path it is answering as `params.path`:

```tsx
export default function NotFound({ params }: { params: { path: string } }) {
  return <h1>No page at {params.path}</h1>;
}
```

## Writing a Loader

`page.loader.ts` exports `load`. It is lowered, never run, so it may import types freely and values not at all.

```ts
import type { Ctx } from "@snapfire/fsr/host";

export async function load({ params, services }: Ctx<"/product/{id}">) {
  return { product: await services.shopping.getProduct({ id: BigInt(params.id) }) };
}
```

The route pattern as the type argument gives `params` its fields; without it `params` is the union of every route's.

### Titling the Document

A loader module may export `meta` beside `load`, a function of the data `load` returned, giving the document its title and description. The innermost route with one wins over its layouts and over the title in `fsr.common.toml`.

```ts
export const meta = ({ data }: MetaCtx<DataOf<typeof load>>) => ({ title: `${data.product.name} · Shopping` });
```

A body test imports it beside `load` and passes it the context it made and the data, usually the data the run above it returned: `const head = meta({ ...c, data })`. It replays through the interpreter like any other body, against the `ctx(...)` the call spreads, since a `meta` may read the locale or the identity. `store` is imported and run the same way.

### Seeding the Store

A loader module may also export `store`, the same shape, returning the store keys this route seeds. The build lowers it beside `load`, the host runs it after the data arrives and the keys reach the browser in the document, in a navigation's payload and with a streamed segment when it resolves. Components render on the server from the same values, so a seeded key hydrates without a flash.

```ts
export const store = ({ data }: { data: { cartCount: bigint } }) => ({ "cart/count": Number(data.cartCount) });
```

A body test runs it the way it runs `meta`: `const seeded = store({ ...c, data })`, then an assertion on the key.

Every segment on the route may export one, merged outermost first, so a page wins a key its layout also sets. The keys are literal strings here, since a `store` body runs before any component and follows no imports. `useStore` in a component is how the browser reads and writes them and the client package's guide has the rest.

### Naming the Paths

A route with a parameter renders per request, since nothing says which values the parameter takes. A page loader under such a route may export `paths`, a function of the context returning one object per path, each naming every parameter of the pattern:

```ts
import { POSTS } from "../../../src/content";

export async function load({ params }: Ctx<"/blog/{slug}">) {
  return { post: POSTS.find((p) => p.slug === params.slug) };
}

export const paths = () => POSTS.map((p) => ({ slug: p.slug }));
```

`fsr prerender` runs it once per locale and renders the route at each path it returns, so `/blog/hello` and `/blog/world` are files while `/blog/anything-else` still renders live. The body may read the locale and call a service; reading `params`, `query`, `session`, `identity` or `now` is refused at build, since the set is decided with nothing of a request behind it. A `paths` on a route with no parameter or in a layout or slot loader is refused as well. `load` reading `params` keeps the route prerenderable when `paths` is beside it, because every render has a concrete set; such a loader is never memoized by name, since one name answers many paths.

## Writing a Layout

`layout.tsx` wraps every page under its directory and renders the page where it puts `children`. Its props are what `layout.loader.ts` beside it returns, independent of the page's loader, so shared data such as a cart count lives in the layout's loader and no page carries it. A layout is composition: the server renders it, its islands hydrate and its DOM survives a navigation between the pages it wraps. State it holds moves into an island beside it at build time.

```tsx
import type { ReactNode } from "react";
import type { LayoutProps } from "@generated/client";

export default function Layout({ q, children }: LayoutProps & { children: ReactNode }) {
  return (
    <>
      <Header q={q} />
      {children}
    </>
  );
}
```

```ts
export async function load({ session }: Ctx) {
  return { cartCount: Object.values(session.cart).reduce((n, q) => n + q, 0n) };
}
```

Layouts nest: `routes/account/layout.tsx` sits inside `routes/layout.tsx` for every page under `account/`. A layout's loader takes the plain `Ctx`, since it serves many patterns. The page inside a layout cannot read the layout's data and the layout cannot read the page's; they share the session, the actions and the store the layout's `store` export seeds.

A layout serving many patterns has no parameters of its own, so what it knows about where the reader is, is `ctx.path`: the path the request matched, the query left off and the locale prefix left on. It is what a navigation pane builds its links from, since `${path}?view=active` is this page under another view and what a list marks its current row with:

```ts
export async function load({ query, path }: Ctx) {
  return { view: query.view ?? "inbox", path };
}
```

Reading it leaves a route prerenderable, the way reading the locale does, since a prerendered route has one path. An action reads the path of the page that called it, with its locale prefix and without its query. The client sends that path with every action call and island step and a plain form post carries it as its `Referer`. The browser says it and nothing checks it, so an action must not decide what a visitor may do by it. It is the empty string when no page called the action: a call from Rust, a client that names no page or a `Referer` from another origin.

## Filling a Layout's Slots

A layout places named regions beside its page. `slots/<name>/` beside the `layout.tsx` is a parallel segment with the ordinary route files, `page.tsx`, `page.loader.ts`, `loading.tsx` and `error.tsx`, that the layout receives as a prop of that name:

```tsx
import { Slot } from "@snapfire/fsr/client/react";

export default function Layout({ cartCount, children, promo }: LayoutProps & { children: ReactNode; promo: ReactNode }) {
  return (
    <>
      <Header cartCount={cartCount} />
      {promo}
      {children}
      <Slot name="modal" />
    </>
  );
}
```

```ts
export async function load({ services }: Ctx) {
  return { snacks: await services.shopping.listProducts({ tag: "snack" }) };
}
```

Its props type is `LayoutPromoProps` and its source id is `layout.promo`. It is keyed, cached and kept across navigation like any segment. `<Slot name="modal" />` declares a region nothing fills on a document load and children on it are the fallback the region shows until something does.

The two forms are not interchangeable. A prop is a slot only because `slots/<name>/` exists beside the layout and that directory puts a page on every plan under the layout, an intercept included, so the prop is always filled and `{promo ?? <p>…</p>}` never reaches its right-hand side. Write the prop form as placement (`{promo}`) and reach for `<Slot name>` with children when a region really can be empty, which is the intercept-only slot a `page.<slot>.tsx` fills on a navigation.

`page.modal.tsx` beside a route's `page.tsx` is the rendering a soft navigation opens in that slot of the nearest layout above it declaring one, the page under the layout staying as the browser has it. It shares the route's loader and props type, streams behind a `loading.modal.tsx` of its own when there is one and is never rendered for a document load: a reload or a shared link of the same URL is the full page. The server applies it when the navigation comes from a route under the same layout; a link forces the document's rendering with `full` or names a slot with `into`, through `Link` from `@snapfire/fsr/components` or the `data-sf-full` and `data-sf-into` attributes on any anchor. The layouts above the slot load under the document's request, so a layout reading `ctx.query` keeps the filter the page beneath was loaded with; `ctx.address` carries the navigation's own path, params and query for a layout that wants to reflect the overlay.

`fsr build --verbose` lists slots by source id and intercepts as `<pattern> into <slot>`. A route may carry one variant per slot. A `slots/` directory anywhere but beside a `layout.tsx`, a slot without a `page.tsx` or with routes beneath it and a variant naming a slot no layout above declares each stop the build.

## Writing Actions

`actions.ts` exports constants built with `action`. The input type is given by the type argument or by `ActionCtx<T>` on the body's parameter. The file sits beside a `page.tsx` or in a slot, since an action is named for its page's route id; one anywhere else under `routes/` stops the build.

```ts
import { action, fail } from "@snapfire/fsr/host";
import type { AddToCart } from "../../schemas/cart";

export const addToCart = action<AddToCart>(async ({ input, session }) => {
  const key = String(input.product_id);
  const held = session.cart ?? {};
  session.cart = { ...held, [key]: (held[key] ?? 0n) + input.quantity };
  return { lines: session.cart };
});
```

The input type is an interface under `schemas/` or a type written in `actions.ts` itself: inline as `action<{ id: string }>` or as a type alias or an interface declared in that file. The host checks a submitted value against it before the body runs. A type written in the file is named in the contract after the action, so `cart.addToCart` takes `CartAddToCartInput`. A type the file declares that a field names, such as `Line` in `lines: Line[]`, is named after the route as `CartLine`. An object type written inline in a field, such as `lines: { sku: string; qty: number }[]`, is named after the type holding it and the field, as `CartAddToCartInputLines`. One nested in it adds its own field to that name. A name declared nowhere in the file or under `schemas/` stops the build with `UnknownInput`.

A plain form can post an action too: `<form method="post" action="/_sf/action/cart.addToCart">` with a hidden `_csrf` input holding the `csrf_token` prop a page or layout receives. The host verifies the token, hands the fields to the action as strings and answers 303 back to the page that posted. The token exists once the session is signed in or for every session with `csrf = "always"` under `[session]`, which a form anonymous visitors post needs.

`redirect(to)` ends an action and sends its caller to another page of this origin. A form post is answered with a 303 there instead of back to the page that posted. A call through `actions` navigates there instead of refreshing:

```ts
import { action, redirect } from "@snapfire/fsr/host";
import type { NewPost } from "@schemas/newpost";

export const createPost = action<NewPost>(async ({ input, services }) => {
  const post = await services.blog.create({ title: input.title });
  redirect(`/posts/${post.id}`);
});
```

It ends the body where it stands, as a `return` would; `return redirect(to)` says the same. An action or a route handler holds one. A path that is not on this origin, `https://…` or `//host/…`, fails the body as `invalid`, so a target read from the request cannot send a visitor elsewhere. A Rust action sets the same with `ctx.redirect.set("/posts")?`.

## Writing a Route Handler

`route.ts` exports one function per HTTP method it answers. A plain function reads the request body as `input` unchecked; an `action<T>` has the body checked against `T` first, the way an action's input is. A value returned is the JSON response; `fail` sets the status by its kind.

```ts
import { action, fail } from "@snapfire/fsr/host";
import type { ActionCtx, Ctx } from "@snapfire/fsr/host";
import type { AddToCart } from "../../../schemas/cart";

export async function GET({ session }: Ctx<"/api/cart">) {
  return { lines: session.cart };
}

export const POST = action(async ({ input, session }: ActionCtx<AddToCart>) => {
  if (input.quantity <= 0n) fail("invalid", "quantity must be positive");
  session.cart = { ...session.cart, [String(input.product_id)]: input.quantity };
  return { lines: session.cart };
});
```

The handler runs before any page is matched, sees the same `session`, `identity` and `services` a loader sees and writes the session the same way. A method the file does not export answers 404.

A handler that answers with something other than JSON returns a `Response`. `new Response(body, { status, headers })` takes a string or a `Uint8Array`; a string with no `content-type` is sent as `text/plain;charset=UTF-8`. `Response.json(value, { status })` writes the value with `application/json`. `Response.redirect(url, status)` sends the caller to a path or to another site, 302 unless the status says otherwise, which is what a sign-in that starts at an identity provider needs; `redirect(to)` from `@snapfire/fsr` answers 303 to a path on this origin.

```ts
import type { Ctx } from "@snapfire/fsr/host";

export function GET({ origin }: Ctx<"/robots.txt">) {
  return new Response(`User-agent: *\nSitemap: ${origin}/sitemap.xml\n`, {
    headers: { "content-type": "text/plain", "cache-control": "max-age=3600" },
  });
}
```

```ts
import type { ActionCtx } from "@snapfire/fsr/host";
import type { NewNote } from "@schemas/notes";

export async function POST({ input, services }: ActionCtx<NewNote>) {
  const note = await services.notes.create({ text: input.text });
  return Response.json(note, { status: 201 });
}
```

The status must lie between 200 and 599 and a redirect's must be 301, 302, 303, 307 or 308, as the Fetch standard has them; anything else fails the handler. A header whose name or value is not valid HTTP is left out.

## Writing Middleware

`middleware.ts` exports `middleware`. It runs before the action route, the handlers and the pages, with a `request` that holds <!-- fsr:request-fields -->`method`, `path`, `search`, `payload`, `site` and `headers`<!-- /fsr:request-fields -->. `search` is the query as it arrived with its leading `?`, its encoding untouched. It is empty when there is none. `payload` is true for a navigation's payload and false for a document. `site` names the mounted site the path belongs to and is null on a route of the application's own. `headers` holds the headers the request came with, by lowercase name. The middleware also gets the same `query`, `session`, `identity`, `locale` and `services` a loader gets. `request.path` has no locale prefix: the host strips it before anything reads the path, so `/fr-FR/basket` reaches the middleware as `/basket` with `locale` set to `fr-FR`. It works with `Request` and `Response` only. A `Response` it returns is the answer, so `Response.redirect` or `new Response(body, { status })` ends the request there. `await next()` runs the route and answers its `Response`, whose headers the middleware may change before returning it; `next(new Request("/"))` runs the route for another path under the same URL. `next` also takes a path as a string and the `request` itself, changed or not: `next({ ...request, path: "/shop" })` runs `/shop` with the query the request came with. Returning nothing goes on to the route.

```ts
import type { MiddlewareCtx } from "@snapfire/fsr/host";

export async function middleware({ request, identity, next }: MiddlewareCtx) {
  if (request.path.startsWith("/account") && !identity?.subject) return Response.redirect("/login", 307);
  if (request.path === "/shop") return next(new Request("/"));
  const response = await next();
  response.headers.set("x-frame-options", "DENY");
  if (response.status === 404) response.headers.set("cache-control", "no-store");
  return response;
}
```

The route's response reads `status`, `ok` and `headers.get(name)`; `headers.set`, `append` and `delete` change it; its body streams to the visitor as the route writes it. A `Request` handed to `next` names a path on this origin, query and all. Under a site's prefix the shell's middleware runs first and its `next` runs the site's middleware, whose `next` runs the route.

`identity` is read by field, `identity?.subject` here, since a body holds no whole value for it. A body test imports `middleware` from the file and builds its context with `request`: `ctx({ request: { method: "GET", path: "/shop" } })`. A test writes <!-- fsr:mock-request-fields -->`method`, `path`, `search`, `site` and `headers`<!-- /fsr:mock-request-fields --> and the method and the path are the two it has to name. The middleware reads the whole line the host would give it, so a field the test leaves out is what a request with no query, no site and no header has: an empty `search`, a null `site` and no `headers`. There `next` answers a 200 with no body and `c.trace.next` lists the requests it was handed; `c.trace.redirect` is where a redirect pointed. Work a body queues with `after` runs as soon as the body returns, before the test reads the result, so a mock function sees its calls.

Middleware is also where a session is kept alive. A session ends one `session.ttl` after it opened however often it is read and nothing moves that end on its own; `session.extend(seconds)` moves it to that many seconds from now and the host sets the cookie again to match. Guard it with a key the session holds, so a busy session costs one store write every few hours rather than one a request. `now` is milliseconds since the Unix epoch and `extend` takes seconds:

```ts
export async function middleware({ session, now }: MiddlewareCtx) {
  if (session.touched == null || now - session.touched > 6n * 3600n * 1000n) {
    session.touched = now;
    session.extend(24 * 3600);
  }
}
```

An action may call `extend` too and so may a `route.ts` handler, typed `HandlerCtx<"/api/cart">` in place of `Ctx`. A loader may not, since a loader runs on every navigation; the build refuses it there by name.

## Reading Headers and Cookies

A loader, an action, a route handler and a middleware read the request's headers and cookies from the context. A name passed to `headers` matches whatever its case:

```ts
// app/routes/api/hooks/route.ts
import { fail } from "@snapfire/fsr/host";
import type { HandlerCtx } from "@snapfire/fsr/host";

export async function POST({ headers, cookies, input }: HandlerCtx) {
  if (!headers.has("x-hub-signature-256")) fail("unauthorized", "the request is not signed");
  return { agent: headers.get("user-agent"), visitor: cookies.get("visitor")?.value ?? null, received: input };
}
```

The same bodies set and delete a cookie. `cookies.set(name, value)` takes the defaults: the whole site, until the browser closes, `SameSite=Lax` and hidden from scripts. The object form names what differs:

```ts
// app/routes/actions.ts
import { action } from "@snapfire/fsr/host";
import type { ActionCtx } from "@snapfire/fsr/host";

export const choose = action(async ({ input, cookies }: ActionCtx<{ theme: string }>) => {
  cookies.set({ name: "theme", value: input.theme, maxAge: 60 * 60 * 24 * 365, httpOnly: false });
});

export const forget = action(async ({ cookies }: ActionCtx) => {
  cookies.delete("theme");
});
```

A middleware sets one before the route runs and the route reads it in the same request:

```ts
// app/middleware.ts
import type { MiddlewareCtx } from "@snapfire/fsr/host";

export async function middleware({ cookies, next }: MiddlewareCtx) {
  if (!cookies.get("visitor")) cookies.set("visitor", crypto.randomUUID());
  return next();
}
```

A loader, an action and a handler that returns a plain value set a header on the response through `response.headers`:

```ts
// app/routes/prices/page.loader.ts
import type { Ctx } from "@snapfire/fsr/host";

export async function load({ response, services }: Ctx<"/prices">) {
  response.headers.set("cache-control", "private, max-age=60");
  return { prices: await services.shop.prices() };
}
```

A loader sets a cookie the same way. The build refuses any of these writes inside `after`. Guide chapter 100 has each option of a cookie and what a write changes for caching.

## Styling with Tailwind

A stylesheet under `styles/` that imports Tailwind turns it on:

```css
/* app/styles/app.css */
@import "tailwindcss";

@theme {
  --color-accent: #1f6feb;
}
```

`fsr build` lists the classes the lowered plan renders in `generated/tailwind.classes` and hands the file to snapfirec, which builds the stylesheet for them and for the classes it reads in sources that render in the browser alone. `--verbose` prints the count:

```text
tailwind  51 classes in generated/tailwind.classes
```

A class value the build cannot list is a warning naming the module:

```text
warning   routes/page.tsx#default     tailwind/unlisted-class: a class value the build cannot list, (concat "badge bg-" (. row tone))
          list its values in the stylesheet with @source inline("...")
```

Write the values where the build reads them: a lookup object of literal classes, a `data-*` attribute with a `group-data-[...]:` variant or a `@source inline("bg-{red,amber}-500")` line in the stylesheet. A site imports `tailwindcss/theme` and `tailwindcss/utilities` rather than all of Tailwind, so the shell's preflight stays the document's base. It names the shell's tokens with `@theme reference`.

When the application has card images, the build also writes `generated/tailwind.cards.json`, each class as the plain declarations a card draws:

```tsx
export default function Image({ post }: PostSlugProps) {
  return <div className="flex h-full w-full flex-col bg-amber-50 p-[72px]">{post.title}</div>;
}
```

## Choosing a Theme

A theme is a file under `styles/themes/`, named by its stem, that overrides tokens the root theme defines. It holds `@theme` blocks, a `:root` rule or bare custom properties:

```css
/* app/styles/themes/ocean.css */
@theme {
  --color-accent: #0e7490;
}
```

The root theme goes in the `theme.root` sublayer, so the named themes the build writes in `theme.named` win over it. With Tailwind, import its theme there:

```css
/* app/styles/app.css */
@import "tailwindcss/theme" layer(theme.root);
@import "tailwindcss/utilities" layer(utilities);

@theme {
  --color-accent: #1f6feb;
}
```

Without Tailwind, declare the tokens in `:root` inside the layer:

```css
/* app/styles/app.css */
@layer theme.root {
  :root {
    --color-accent: #1f6feb;
  }
}

a {
  color: var(--color-accent);
}
```

The build writes each theme for the bundle as plain CSS, `[data-sf-theme="ocean"] { --color-accent: #0e7490; }` in `@layer theme.named`. It also writes the root's value of every token a theme sets under `[data-sf-theme="default"]`. The host links them after the other stylesheets. A token the root does not define is `BuildError::ThemeToken`. A root theme outside `theme.root` is `BuildError::ThemeLayer`.

A layout or a page sets one with a literal, forced or not; a name with no file is `BuildError::UnknownTheme`:

```tsx
export const theme = "editorial";
export const theme = { name: "ledger", force: true };
```

`app/theme.ts` decides per request with the route's theme as `ctx.theme`:

```ts
import type { Theme, ThemeChoice, ThemeCtx } from "@snapfire/fsr/host";

export function theme({ theme, session }: ThemeCtx): ThemeChoice {
  if (theme.forced) return { name: theme.name, scheme: session.scheme === "dark" ? "dark" : null };
  return { name: session.theme === "" ? theme.name : (session.theme as Theme), scheme: session.scheme === "dark" ? "dark" : null };
}
```

`fsr build --verbose` lists what the build found:

```text
themes    default, forest, ocean
theme     routes/layout.tsx#default          ledger forced
theme.ts  theme                  lowered     theme.ts
```

`default` is the root theme's name once there is a theme file, so `theme.ts` can return it to override a route's own and a `styles/themes/default.css` is `BuildError::ReservedTheme`.

The host writes the answer as `<html data-sf-theme="ocean" data-sf-scheme="dark">`. A `null` scheme leaves the attribute off, so the browser's preference can decide. A scheme other than `light`, `dark` or `null` fails the request with a 500 that names the value, so a scheme read from a session or a query is checked before it is answered, as the example does. Key a `dark` variant on the attribute and on the preference when it is absent:

```css
@custom-variant dark {
  &:where([data-sf-scheme="dark"], [data-sf-scheme="dark"] *) {
    @slot;
  }
  @media (prefers-color-scheme: dark) {
    &:where(:root:not([data-sf-scheme]), :root:not([data-sf-scheme]) *) {
      @slot;
    }
  }
}
```

## Signing In

The host owns the flow and the application owns the page. `[auth]` in `config/fsr.common.toml` names the provider and the login route; `config/auth.toml` holds the `file` provider's accounts and `bearer` on a client says its calls carry the token the callback stored.

```toml
[auth]
provider = "file"
login = "/login"

[clients.fleet]
base_url = "http://127.0.0.1:8091"
bearer = true
```

```toml
[[users]]
name = "alice"
password = "wonder"
claims = { role = "admin" }
```

`routes/login/page.tsx` is an ordinary route whose form posts to `/auth/callback`. The host sends the browser there from `/auth/login`, with `return_to` in the query, then back to it with `error=denied` when the provider refuses, which its loader reads from `query`:

```ts
export async function load({ query }: Ctx) {
  return { denied: query.error === "denied" };
}
```

```tsx
export default function LoginPage({ denied }: LoginProps) {
  return (
    <form method="post" action="/auth/callback">
      {denied ? <p>Unknown user or wrong password.</p> : null}
      <input name="user" />
      <input name="password" type="password" />
      <button>Sign in</button>
    </form>
  );
}
```

A signed-in session reaches every body as `identity`, read by field. It reaches a page or layout as two props the host injects, `identity` and `csrf_token`. A sign-out is a form posting the token to `/auth/logout` and the sign-in link is a plain anchor with `data-sf-native`, since `/auth/login` answers with a redirect rather than a payload:

```tsx
export default function Layout({ children, identity, csrf_token }: { children: ReactNode; identity?: Identity; csrf_token?: string }) {
  return (
    <>
      {identity ? (
        <form method="post" action="/auth/logout">
          {identity.subject}
          <input type="hidden" name="_csrf" value={csrf_token ?? ""} />
          <button>Sign out</button>
        </form>
      ) : (
        <a href="/auth/login" data-sf-native>
          Sign in
        </a>
      )}
      {children}
    </>
  );
}
```

A private route is a line of middleware. `return_to` takes the path and the query, so the visitor lands back on the address they asked for:

```ts
if (request.path.startsWith("/account") && !identity?.subject) return Response.redirect(`/auth/login?return_to=${encodeURIComponent(request.path + request.search)}`, 307);
```

`provider = "service"` with `client = "<name>"` asks that client's `authenticate` instead of a file and `[session] store = "service"` with a `client` keeps the sessions behind one too, so the host holds neither accounts nor sessions; the console's identity service is the example and `APP_ENV=mock` puts it behind a file like any other client. A page or layout that reads `identity` or `csrf_token` keeps its route out of the prerender list. Under `fsr test`, `ctx({ identity: { subject, claims } })` renders a page as that user and `load(path, { ctx })` runs the guard with it; the runner also serves the three `/auth/` routes against the spec's session, so the flow itself is a spec, see [Running the Specs](#running-the-specs).

## Importing a Service

Put the document under `clients/` named after the service. Every operation becomes a method on `services.<name>` with typed arguments and return. The names `schemas` and `rust` are taken by contract files the build writes for itself, so a document named either stops the build with `ReservedClient`.

```
app/clients/shopping.openapi.json      services.shopping.listProducts, getProduct, placeOrder
```

An operation may say how long its answer holds with `x-sf-cache` and a mutating one which tags it drops with `x-sf-writes`; with `[cache.data]` and `enabled = true` under it in `config/fsr.common.toml` the host answers the method from memory and the report lists it under `cached`. `scope` is `private` unless the operation says `shared` or `subject`, so a signed-in user's call is never served someone else's answer by default.

```json
"get": { "operationId": "listProducts", "x-sf-cache": { "ttl": "30s", "tags": ["catalog"], "scope": "shared", "stale": "2m" } }
"post": { "operationId": "placeOrder", "x-sf-writes": ["catalog"] }
```

A `.proto` says the same with method options from `snapfire/fsr.proto`, which the build resolves itself, so the file is imported and never placed:

```proto
import "snapfire/fsr.proto";

rpc GetStock (StockRequest) returns (StockLevel) {
  option (snapfire.fsr.cache) = { ttl: "30s", tags: ["catalog"], scope: SHARED };
}
```

## Declaring the Session and Action Inputs

Schemas are plain exported interfaces in the subset the contract holds: `string`, `number`, `bigint`, `boolean`, `null`, arrays, `Record<string, T>`, named references, `?` and `| null` for optional, plus `type X = "a" | "b"` for a union of tags.

```ts
// app/schemas/session.ts
export interface Session {
  cart: Record<string, bigint>;
}

export const defaults: Session = {
  cart: {},
};

// app/schemas/cart.ts
export interface AddToCart {
  product_id: bigint;
  quantity: bigint;
}
```

The interface named `Session` types `ctx.session`. A fresh session has none of its keys, so `defaults` says what a body reads until it writes one; the build folds each default into every read of that key. The type stays non-optional without a lie.

## Reading the Generated Types

```ts
// generated/services.d.ts
export interface Product { id: bigint; name: string; price_cents: bigint; stock: bigint; tags: string[] }
export interface Services {
  shopping: {
    listProducts(args?: { tag?: string | null; }): Promise<Product[]>;
    getProduct(args: { id: bigint; }): Promise<Product>;
    placeOrder(args: { lines: OrderLine[]; }): Promise<Order>;
  };
}

// generated/host.ts
export interface Routes { "/": {}; "/cart": {}; "/product/{id}": { id: string }; }
export interface Ctx<P extends keyof Routes = keyof Routes> { params: Routes[P]; query: Record<string, string>; path: string; session: Session; identity: Identity | null; services: Services; now: bigint }
export function action<Input = void, Out = unknown>(body: (ctx: ActionCtx<Input>) => Promise<Out>): ...
```

Every integer width is `bigint`, because a body runs over the value model where an integer is always an integer. A `number` is a float.

## Registering the Islands

`generated/islands.ts` registers every module the browser mounts, so the browser mounts exactly what the plan refers to: every component a template places as an island, every component with state or handlers that a page or layout renders inline, every island the build split out of a page and every component that did not lower. A page, a layout or a boundary is composition: the server renders it and nothing mounts it, so it is reported `static` and is neither registered nor compiled. `main.ts` calls the registration and registers only what the build cannot know, such as the component of a route added in Rust.

```ts
import { boot, enableNavigation } from "@snapfire/fsr/client";
import { registerIslands } from "../generated/islands.js";

registerIslands();
boot();
enableNavigation();
```

The file must be in the browser build, so `tsconfig.build.json` lists `generated/islands.ts`. A module's owner picks its adapter: a Vue component is registered with `@snapfire/fsr/client/vue` and a React component, a component that did not lower among them, with `@snapfire/fsr/client/react`. Each island is registered with `registerDeferredIsland` and a loader for its adapter, one per framework, which the browser imports when a scan first finds one of that framework's islands. FSR is no JSX framework: in an application without React a component that does not lower stops the build, with the ways out. A component placed in server mode is not registered, since no adapter mounts it; placing one module both in server mode and as a browser island stops the build. An adapter is imported only when the page holds one of its islands, so a page with no React island loads no React and a page with no island loads no framework.

```ts
import { registerDeferredIsland } from "@snapfire/fsr/client";

const vue = () => import("@snapfire/fsr/client/vue").then((m) => ({ mount: m.vueMounter, patch: m.vuePatcher, unmount: m.vueUnmounter }));

export function registerIslands(): void {
  registerDeferredIsland("src/ui/Tonight.vue#default", { loader: () => import("../src/ui/Tonight.vue").then((m) => m.default), adapter: vue });
}
```

The build refuses a registry the browser could not mount. A component whose extension no framework claims stops it. When the app has an import map, every adapter the registry imports has to resolve in it along with what that adapter imports; a site may lean on the shell's map instead. The adapters are client modules, which the host adds to the map it serves, so the app's map needs them only when a `[[static]]` root answers `/static/js/fsr`:

```text
`src/ui/Saved.tsx#default` mounts through `@snapfire/fsr/client/react`, but the import map does not name `react` or `react-dom/client`; `fsr use <app dir> react` writes it
```

A `.vue` file a template imports is placed as an island and refused anywhere but inside `<Island>`. With `snapfirec-vue` on `PATH`, from `cargo install snapfire_vue`, the build asks it to describe every `.vue` file under the source directories before any route is lowered and lowers each one through the Vue front end of `snapfire_fsr_lower`: the server then writes the component's markup the way Vue's server renderer would and the browser hydrates it. The report's `rendered` row says `lowered` with `vue` in the detail column. A component holding what that front end does not read stays foreign: `v-model` on an element other than a form control or a `.vue` child is one case and a component placed inside the template that is not a `.vue` file the script imports is another. The server writes a foreign component empty with its props, Vue mounts it fresh and the report says why under `foreign` with the line. Without the plugin every `.vue` component is foreign and the report says so under `plugins`; the bundle stops on the same binary. A component whose `<script setup lang="ts">` declares `defineProps<T>()` gets a declaration of its own, `generated/vue/<path>.d.vue.ts`, typing it as a function of `T` with each key `withDefaults` defaults made optional. The editor tsconfig finds it ahead of everything else for both a relative import and an alias, so a placement passing the wrong type, a `bigint` where the component expects a number for one, fails the check at the line of the placement. The script's interfaces, type aliases and type-only imports are copied beside `T`, so `T` may name them. Any other component falls back to `types/foreign.d.ts`, which declares `*.vue` with loose props and is written by the build and by `fsr types` alike.

A `.svelte` file is read the same way through `snapfirec-svelte`, from `cargo install snapfire_svelte`. The plugin hands over the template cleaned and flagged as Svelte's own server compiler sees it. The build lowers it through the Svelte front end: runes and Svelte 4's `export let` and `$:`, `useStore` and `useLocale` from the adapter, `{#if}`, `{#each}`, `{@const}`, snippets and `{@render}`, child components and their children, `class:` and `style:`, `{@html}` as an element's whole content and `<a {...link(...)}>`. The server writes the component's markup with the hydration markers Svelte's server renderer writes. The browser hydrates it. The report's `rendered` row says `lowered` with `svelte` in the detail column. A component holding what the front end does not read yet, `{#await}`, `{#key}`, `<slot>`, a `<select>` with a `value`, a snippet passed to a child or a spread onto an element among them, stays foreign with the line under `foreign` and Svelte mounts it fresh. A `.svelte.ts` module's `$state(value)` is `value` on the server.

## Typing Pages and Calling Actions

`generated/client.ts` is what a page imports. It holds the contract's types as the browser sees them (integers as `bigint | number`), one `<Route>Props` type per page and layout and `actions`, one typed callable per action nested by route id. A props type is the loader's own return type as the checker reads it, joined with `HostProps`, so a union a `try` and its `catch` return, a value a `fail` guard rules out and a cast all type the way they do in the loader. `Wire<T>` maps it to what the browser receives: a `bigint` arrives as `bigint | number`. A `Date`, a `URL`, a `RegExp`, an `ArrayBuffer`, a `DataView` and a typed array arrive as themselves. An action's result is typed the same way from its own module. `HostProps` is what the host gives every page and layout: `params`, `locale`, `identity`, `csrf_token`, `csp_nonce` and `action_failure`.

```tsx
import { actions, type CartProps } from "../../generated/client";

export default function Cart({ lines }: CartProps) {
  return <button onClick={() => actions.cart.addToCart({ product_id: lines[0].id, quantity: -1n })}>remove one</button>;
}
```

```ts
// generated/client.ts
export type CartProps = Wire<Awaited<ReturnType<typeof import("../routes/cart/page.loader")["load"]>>> & HostProps;
export const actions = {
  cart: {
    addToCart: call("cart.addToCart") as unknown as (input: AddToCart) => Promise<Wire<Awaited<ReturnType<typeof import("../routes/cart/actions")["addToCart"]>>>>,
  },
};
```

The file carries runtime code, so `tsconfig.build.json` lists it.

## Vendoring a Package

`fsr add` fetches a package from esm.sh as ES modules with its dependencies bundled in, writes each entry under `vendor/<package>/`, records the version it was served in `vendor/.fsr-vendor.json` and points the import map at the file. It then fetches the declarations of every package the import map names into `types/`, at that version, as `fsr types` does, so `fsr check` reads the package straight after. Name a version always; name a subpath for an entry other than the package's main. `--external` lists the packages a bundle must import bare rather than carry, which is how two entries share one React.

```sh
fsr add app react@19.3.1 sweetalert2@11.6.15
```

```
added     react                        react/react.bundle.mjs  8715 bytes
added     sweetalert2                  sweetalert2/sweetalert2.bundle.mjs  64908 bytes
added     react/jsx-runtime            react/jsx-runtime.bundle.mjs  2192 bytes
added     react-dom/client             react-dom/client.bundle.mjs  136190 bytes
```

A `types` row follows for each package whose declarations it fetched, naming where they came from: the package itself or `@types/<name>`.

A framework comes with every module its client adapter imports, at the version named: `react@19.3.1` vendors `react`, `react/jsx-runtime` and `react-dom/client`; `react-dom@19.3.1` vendors `react-dom` beside them, for `createPortal`, `flushSync` and `useFormStatus`; `svelte@5.60.0` vendors Svelte's subpaths as published, so the halves of a framework never disagree. A package of no framework is vendored as named.

esm.sh is one service. A copy of it run elsewhere answers the same API. `[vendor] hosts` in the configuration lists the hosts `fsr add` and `fsr use` fetch from, tried in order. `--host` names them for one command. A host that fails hands the package to the next one. A host that says the package or version does not exist ends the search:

```toml
[vendor]
hosts = ["https://esm.internal.example", "https://esm.sh"]
```

```sh
fsr add app htmx.org@4.0.0 --host https://esm.internal.example --host https://esm.sh
```

Declarations, packages taken as published, the Svelte and Vue compilers and TypeScript come from the npm registry. `[vendor] registry` points every name at another one. `token_env` names the environment variable holding its token:

```toml
[vendor]
registry = "https://npm.acme.internal"
token_env = "ACME_NPM_TOKEN"

[vendor.sources]
"@acme/" = { registry = "https://npm.acme.internal", token_env = "ACME_TOKEN" }
"excsn/" = "disk"
```

`[vendor.sources]` gives a name a source of its own. A key is a package name, a prefix ending in `/` or `*` for every name. The longest key that covers a name wins. `"npm"` is the registry above. `"disk"` fetches nothing: the vendor tree holds the module and the declaration beside it. A table names another registry and its token variable.

Without `token_env`, fsr sends the token kept for that registry in `~/.config/snapfire/credentials.toml` (under `$XDG_CONFIG_HOME` when that is set), if there is one. fsr refuses the file when anyone but its owner can read it, so `chmod 600` it:

```toml
[registries."https://npm.acme.internal"]
token = "..."
```

A token is sent only to its registry's own origin. A tarball the registry's document points elsewhere is fetched without it. `snapfiretc` reads the same file and fsr passes it the registry and the variable's name, never the token. An application that sets none of these keys fetches from the public registry with no login.

A package a bundle needs and does not carry is vendored beside it and shared: `fsr add app @radix-ui/react-dropdown-menu@2.1.16` brings `react-dom` too, at the version `react-dom/client` is at. When the application holds no copy of it, the version is the newest the bundle accepts. A package that imports `next` is refused, since it runs only inside Next.js. When a command fails, it leaves `vendor/` as it was. The host serves `vendor/` at `/static/js/vendor` by convention, which is the prefix the import map entries carry.

A site is the exception: its tree is served under its own prefix, `/billing/static/js/vendor`, since a mount drops a static root outside it. `fsr add` rewrites every entry the vendor manifest records to the current prefix and prints `remapped` for each one it moved, so an application that becomes a site is migrated by its next add. The build refuses a map entry for a vendored package that points anywhere else, naming the URL it expects. A package the site's shell already serves is not vendored at all: `fsr add` writes the shell's URL into the map and prints `shell` for it, since the shell's map overrides the site's at mount.

Svelte is vendored differently. Its subpaths, `svelte/store`, `svelte/internal/client` and the rest, share one runtime through relative imports, so a bundle per subpath would give each its own. `fsr use app svelte` vendors it as published on npm instead: the tarball checked against the registry's integrity, the module tree kept and every specifier mapped to its file. The build compiles every Svelte component with the compiler of the version the record names, fetched into `app/.fsr/compilers/` the first time and checked against the registry, so the output always calls the runtime the browser loads. The compiler is a build tool: it is never vendored, committed or shipped, since `app/.fsr/` is gitignored. A vendored Vue is compiled the same way, with `@vue/compiler-sfc` of the version `vendor/.fsr-vendor.json` records in place of the one `snapfirec-vue` carries. Updating is one command; the record says how the package was vendored, so every specifier moves with it:

```sh
fsr use app svelte@5.57.2
fsr add app svelte@5.60.0
```

The packages Svelte imports, `clsx` and `esm-env`, are vendored with it. The manifest records them with `"dependency_of": ["svelte"]`. `fsr lint` warns when the application imports one itself (`import/no-extraneous-dependencies`), since a later Svelte may drop it. `fsr add app clsx@2.1.1` declares it as the application's own.

A vendored Svelte whose major the client adapter does not mount stops the build, naming the majors it does.

A runes module may share its component's name, `recent.svelte.ts` beside `Recent.svelte`. TypeScript resolves an import of `Recent.svelte` by adding `.ts` before it reads any declaration. macOS and Windows match that name whatever its case, so the typechecker would read the module in place of the component. The build finds every component with a module of its name beside it, `.ts`, `.tsx`, `.d.ts`, `.js` or `.jsx` added and case ignored, the same for a `.vue` file. It declares the component in `generated/shadowed/<path>.d.ts` (a typed `.vue` component keeps its own declaration) and maps each alias of the component to that declaration, so `@src/ui/Recent.svelte` typechecks as the component. A relative import of such a component has no setting that steers it, so the build refuses one and names the alias:

```text
routes/page.tsx imports `../src/ui/Recent.svelte`, which TypeScript resolves to `src/ui/recent.svelte.ts` beside the component rather than to the component; import it as `@src/ui/Recent.svelte`
```

The build reads the React version back from `vendor/.fsr-vendor.json` and writes it into the plan as `(framework react 19.3.1)`. React hydrates the markup the server writes. React 18 and 19 print some props differently, so the renderer follows the one vendored. An import map that serves `react` with no version recorded stops the build with the `fsr add` command that records it. A major other than 18 or 19 stops it too. Within a major, the renderer was checked against the releases in the table below. An older release stops the build with the `fsr add` that moves it; a newer one builds with a `warning` row naming the release it was checked against.

| Package | Earliest checked | Latest checked |
| --- | --- | --- |
| `react` 18 | 18.3.1 | 18.3.1 |
| `react` 19 | 19.3.1 | 19.3.1 |
| `vue` 3 | 3.5.44 | 3.5.44 |
| `svelte` 5 | 5.57.2 | 5.57.2 |

## Adopting a Direction

`fsr new` writes a bare application: no framework is vendored, the import map is empty and the layout imports its placements from `@snapfire/fsr/template`. The host names each FSR module the bundle imports in the map it serves, so an application's map lists only the packages it vendors. Its `config/fsr.common.toml` starts with a strict policy in `[document.csp_report_only]`, which the browser reports against and never enforces. Renaming the table to `[document.csp]` enforces it. A site scaffold writes none, since a mounted site's document is its shell's. Beside it, `config/fsr.development.toml` sets `server.dev = true`; the host reads it while `RELEASE_ENV` is `development`, its default, so `fsr build` on a developer's machine is readable and the host signs sessions with a key it generates at boot. `config/fsr.production.toml` is read under `RELEASE_ENV=production`: `server.dev = false`, `session.secure = true` and `session.key = "replace-this-with-a-generated-key"`, which the host refuses until `C5_SESSION__KEY` or a secret replaces it. No key is written in the clear anywhere. A direction is added to that application when it is wanted, by `fsr use`. A second one is added the same way later. Each run vendors the framework the direction pins, fetches its declarations and regenerates, then prints what the application changes by hand.

```sh
fsr new shop
fsr use shop/app vue --example
```

```
mapped    @snapfire/fsr/client/vue     /static/js/fsr/vue.js
added     vue                          vue/vue.bundle.mjs  128682 bytes
types     vue                          vue 3.5.44
wrote     shop/app/src/ui/Counter.vue
edit      a page: import Counter from "@src/ui/Counter.vue";
edit      a page: import { Island } from "@snapfire/fsr/template";
edit      a page: <Island><Counter start={0} /></Island>
```

The directions are `react`, `vue`, `svelte`, `elements`, `htmx`, `tailwind`, `tera` and `mdx`, the last two in an fsr built with their features. `elements` maps the entry `shadowOf` comes from and vendors nothing, since the build discovers `elements/` on its own. `htmx` vendors `htmx.org` and prints the three lines `src/main.ts` needs, because that file is the application's and its structure is not the command's to guess. `tera` maps nothing and vendors nothing; its example is a `page.tera` beside a loader. Several directions in one run are fine, since the adapter is chosen per file.

Tailwind is a direction too. On an existing application `fsr use shop/app tailwind` writes `styles/tailwind.css` beside the stylesheets already there with Tailwind's theme and utilities and without its preflight reset, so nothing that already renders changes its look. The document links every `styles/*.css`, so nothing else is edited. Utilities sit in a layer, so an unlayered rule in the application's own sheet still wins where both set one property. `fsr new shop --with tailwind` puts `@import "tailwindcss";`, preflight included, at the top of the scaffold's own `styles/app.css`. `--example` adds a styled page and a theme.

Running `fsr use` again changes nothing: a map line already there is `present`, a package already recorded at the pinned version is `kept`, a stylesheet that already imports Tailwind is `present`. A map entry for the adapter at another URL is refused naming both. So is a framework recorded at another version, since moving a pinned framework is `fsr add`'s job.

`react` retypes what is already written and nothing has to change for it. With `react` in the map the templates are typed through React's JSX. A layout or page importing `Link`, `Island` or `Slot` from the template module keeps typechecking: the build points that specifier at a React-flavoured declaration, so `Children` reads as `ReactNode` and the placements as the React module's. The one thing that can surface is a real React error, a `bigint` child, which React cannot render. The direction also maps the specifier to the client's `template.js`, the runtime of those placements for an island that hydrates. The build refuses a hydrating island on the template module while that line is missing. `fsr new --with htmx` writes the entry module with htmx bound, so a scaffold with directions typechecks without an edit:

```sh
fsr new shop --with react --with htmx
```

`--no-fetch` on either command writes the map lines and the examples and names `fsr add`, `fsr types` and `fsr build` as the steps that reach the network.

## Moving an App onto the Client and Host Imports

An app written before the standard library was split by side names `@snapfire/fsr-client`, `@snapfire/fsr-authoring` or `Ctx` from `@snapfire/fsr`. `fsr migrate` with the project alone rewrites it in place; `--dry-run` prints what it would change and writes nothing:

```sh
fsr migrate examples/ops_console_react_ts --dry-run
```

```
would  app/routes/page.loader.ts
  - import type { Ctx } from "@snapfire/fsr";
  + import type { Ctx } from "@snapfire/fsr/host";
next      fsr check examples/ops_console_react_ts/app
```

A file the browser runs takes `@snapfire/fsr/client` and a loader, an action, a route handler or middleware takes `@snapfire/fsr/host`. A member the platform has a form for, `intl.number` or `time.now`, is not rewritten; the build refuses it with the platform code to write.

## Fetching Declarations

`fsr types` reads the import map and for every package it names fills `types/<package>/` from the npm registry: the package's own declarations when it publishes them, through `types`, `typings` or the `types` condition of `exports`, else `@types/<package>` from DefinitelyTyped. Then the packages those declarations import, `vue` re-exporting `@vue/runtime-dom` for one, each at the highest version every package asking for it accepts: `vue` 3.5.42 pins `@vue/runtime-dom` at 3.5.42, so that is the version taken even after 3.5.43 is out. A package `fsr add` vendored is fetched at the same major, with declarations the package publishes itself taken at the vendored version exactly, so moving a vendored Vue moves its declarations at the next build. A vendored package that carries its declarations beside its entry, `index.d.ts` next to `index.min.js`, takes them from the vendor tree instead and nothing is fetched; the manifest records it `from` `vendor`. A range no published version meets is reported as `unmet` with the package that asked. The build report's `types` row for it says the same. The fsr packages, `@snapfire/fsr/client` and `@snapfire/fsr/authoring`, come from the binary itself. What was taken is recorded in `types/.fsr-types.json`; a package already present is kept until `--refresh`. It then writes what the typechecker needs beside them: `types/foreign.d.ts` when a source under `src/` is a `.vue` file, a component in a language the build does not read, plus `tsconfig.json` with every package mapped to the entry it recorded, so an application hosted from Rust that never runs `fsr build` typechecks from this one command.

```sh
fsr types app
```

```
types     @snapfire/fsr/authoring      fsr 0.1.0
types     @snapfire/fsr/client         fsr 0.1.0
types     react                        @types/react 18.3.31
types     react-dom                    @types/react-dom 18.3.7
types     sweetalert2                  sweetalert2 11.26.25
types     prop-types                   @types/prop-types 15.7.15
types     csstype                      csstype 3.2.3
wrote     tsconfig.json
```

`fsr types` reports a package with nothing to fetch as `missing`. The build stops on it with `no declarations for <package>`, since the checker cannot resolve its imports. Put `types/` in `.gitignore`: declarations are read by an editor and `tsc --noEmit` and never shipped. A fresh checkout's first `fsr build` fetches what its import map needs before it typechecks. A package whose recorded entry is not on disk is fetched again by either command. So is one held at a version a range asked of it refuses, as in a `types/` written before the fetch followed dependencies.

Templates are JSX; what types their JSX follows the import map. With `react` in it the templates are React components, typed by `@types/react`. Without it, `tsconfig.json` gets `"jsxImportSource": "@snapfire/fsr/authoring"` and the templates are typed by the dialect's own declarations, `@snapfire/fsr/template`, which come from the binary with the rest of the authoring package; no React declarations are fetched. Those declarations type a hyphenated tag as a custom element whose attributes are its own, so `<shed-tally count={reserved}>` passes where `<divv>` does not. They also type `<template shadowrootmode="open">`, for a shadow root the server writes. Under either set of declarations an element template's tag is typed with its props by `generated/elements.d.ts`, as [Writing an Element's Shadow Template](#writing-an-elements-shadow-template) shows.

```tsx
import { Island, type Children } from "@snapfire/fsr/template";
import { Link } from "@snapfire/fsr/components";
```

## Checking a Deployment

`fsr doctor <app dir>` reads the configuration and the plan the way the host would, then reports what starts and serves without doing what it says. The host is already strict at boot: a declared action nothing answers, a bundle carrying a server module, a route claimed twice. Those stop the process. Doctor is the middle, the settings that load cleanly and still cannot do their job.

```sh
fsr build app && fsr doctor app
```

`fsr bundle` runs the same checks before it writes anything and refuses on a finding, so a deploy ending in a bundle needs no separate step; `--no-doctor` skips it.

Nothing found is exit 0, anything found is exit 1, so a deploy script stops on it. A finding is the fact and then the remedy:

```
canonical    `document.origin` is unset while `server.hosts` names 2 hosts, so every canonical and alternate link is relative
             set `[document] origin` to the address this deployment is reached at, `https://example.com`
doctor       1 of 16 checks found something
```

Sixteen checks, each answering from something the build already computed, so none of them needs a server or a network:

| Check | Fires when |
| --- | --- |
| `canonical` | `[document] origin` is unset while the deployment names hosts or has a route to prerender, which leaves every canonical link relative |
| `prerender` | `[server] prerender` names a directory and no route is prerenderable, since every route reads the session, the identity, the query, the params or the time |
| `ctx.host` | a body reads `ctx.host` while `[server] hosts` is empty, so the read answers null for ever |
| `ctx.config` | a body reads `ctx.config.<key>` while `[public]` does not declare it, so the read answers null for ever |
| `locales` | `[locales] supported` names a locale with no catalog under `locales/` and none in the compiled catalogs |
| `stale` | the plan is missing or older than `routes/`, `src/`, `clients/` or `schemas/` |
| `vendor` | the import map names a package with nothing under `vendor/` to answer it |
| `render` | `[server] render` is `islands` and the plan carries no island |
| `statics` | a `[[static]]` root whose directory is not there, so every path under its route answers 404 |
| `shadow` | a `[[static]]` route swallows an application route, which then never runs |
| `bearer` | a client carries a bearer token while `[auth]`, the only thing that writes one, is unset |
| `cache.tags` | a call drops a cache tag no cached method names, so it invalidates nothing |
| `links` | a literal internal link matches no route, declared Rust route, static root prefix, file under the root at `/` or mounted site |
| `tree` | a deploy tree would carry a file the project does not hold; a setting no tree can express |
| `sites` | a mounted `name@version` site that pins no hash, ships a part the artifact does not carry, has no plan or one older than its routes, plus artifacts under the root no mount names |
| `csp` | a policy names `'unsafe-inline'` in `script-src` beside the import map's hash, which makes the browser ignore it; or it names `'strict-dynamic'`, which makes it ignore `'self'` and so the entry module |
| `store` | a site sets `[store] slot_order`, which the browser takes from the shell's document and so ignores |
| `images` | an AVIF original carries EXIF or XMP metadata, which the build strips from a JPEG, PNG, WebP or GIF and leaves in an AVIF; quiet under `[images] strip = false` |
| `desktop` | `[desktop] serve = "scheme"` while a route streams behind a loading boundary, which a scheme window gets whole |

The `csp` check also runs on every `fsr build` and `fsr dev`, since either policy leaves the page with no working script: its findings print as `csp` rows of the build report.

It reports and never fixes, since every remedy here is a judgement: whether a locale gains a catalog or leaves the table, whether an island is missing or the render mode is wrong. Nothing the host refuses to start over is moved here. There is no file for turning checks off either, because every check is a fact the application stated and then contradicted rather than a matter of taste.

## Writing the Deploy Tree

`fsr bundle <app dir> [--out <dir>]` writes what a server needs and nothing else, defaulting to `dist/` beside the project. It runs the checks above first and refuses on a finding.

```
$ fsr bundle app --out dist
serve/static/js/app              serves /static/js/app
serve/static/js/vendor           serves /static/js/vendor
serve/static/css                 serves /static/css
serve/static/js/fsr              serves /static/js/fsr
app/clients                      read by the host
app/generated/contracts          read by the host
app/generated/plan.sexp          read by the host
app/importmap.json               read by the host
config                           read by the host
config/fsr.bundle.toml               read by the host

74 files, 402911 bytes under dist
place beside it: the binary, the logging configuration
```

The tree has one directory a web server is pointed at, `serve/`, with everything else outside it. Where a file lands is decided by what it is rather than by where it sat in the project: configuration under `config/`, everything the host reads at boot under `app/` and each static root under `serve/` at the route it answers. A `[[static]]` root pointing at a shared build outside the project, `dir = "../../client/dist"`, is a normal thing to write in a monorepo and a meaningless path on a server, so the tree keeps the route and drops the provenance.

> [!WARNING]
> **The web server in front must send `.svelte` and `.vue` files as `text/javascript`.** A compiled component keeps its source extension under `serve/` and holds JavaScript. The host types it itself, but nginx and most servers do not know either extension and answer `application/octet-stream`, which the browser refuses as a module. One refused component stops every island on the page. In nginx, inside the location that answers `serve/`:
>
> ```nginx
> location ~ \.(svelte|vue)$ {
>   default_type text/javascript;
> }
> ```

`serve/static/js/fsr` has no `[[static]]` behind it. The host carries `@snapfire/fsr/client` in its binary and answers that prefix from there, so the tree writes the modules only for a web server that answers `serve/` before a request reaches the host. An application that configures a root on the same route is serving a client of its own and the tree writes nothing there.

Both lists come from what the host itself reads, so neither is a copy list to keep in step. That covers files no setting names: `app/clients/` because each service document is imported at boot; `app/generated/messages.json` because the host reads the compiled catalogs by that name and an application whose catalogs did not ship serves message keys; each `.tera` template at its path under `app/` because the host loads every one at boot, partials included.

Moving a file means the configuration no longer describes where it is, so the bundle writes `config/fsr.bundle.toml` and the host loads it last, after every environment overlay. It names the moved paths, plus the settings the host would otherwise infer from directories the tree no longer has under its application directory: `document.entry` from the build facts, `styles` from `styles/`, the favicon links from `icons/`.

```toml
[app]
dir = "app"

[server]
contracts = "generated/contracts"
plan = "generated/plan.sexp"

[document]
entry = "/static/js/app/src/main.js"
import_map = "importmap.json"

[[static]]
dir = "../serve/static/js/app"
route = "/static/js/app"
```

Because destinations are derived, bundling a tree reproduces it byte for byte, which is what lets a site artifact be verified against the hash of the bundle that produced it. `config/` ships whole, since a tree is deployed under a `RELEASE_ENV` the bundle need not have run under. The tree is laid out for every file in it: a client document, a mock's responses, a prerender directory, an import map or a static root that only `fsr.mock.toml` or `fsr.staging.toml` names ships too. A layer that does not load stops the bundle and is named, as are two layers that send different files to one path. The binary and the logging file are what a deploy places beside it:

```sh
fsr bundle app --out dist
cp target/release/snapfire_www dist/
cp fibre_logging.production.yaml dist/fibre_logging.yaml
```

### Deploying an application with no crate

With no `Cargo.toml` beside the app, the bundle puts `fsr-server` in the tree: the stock host alone, built once per FSR version into `~/.cache/snapfire/server/` and copied from there. `FSR_SERVER` names a binary to use instead.

```
$ fsr build app
$ fsr prerender app
$ fsr bundle app --out dist
74 files, 402911 bytes under dist
dist/fsr-server runs it
place beside it: the logging configuration
```

On the server, run it from the tree. It serves `app/` beside it, reads `RELEASE_ENV` as `production` when nothing sets it and refuses `server.dev`:

```sh
C5_SESSION__KEY=... ./fsr-server
./fsr-server --listen 0.0.0.0:8080
```

## Reading the Generated tsconfig

`fsr build` writes `tsconfig.json` from the layout: `@snapfire/fsr/host` to the generated context module, `@snapfire/fsr` to the client's `native`, every package under `types/` to its declaration entry, `<package>/*` to its directory so a subpath such as `react/jsx-runtime` resolves; an entry that is a script of `declare module` blocks is included rather than mapped; `jsxImportSource` names `@snapfire/fsr/authoring` when the import map has no `react`. It is the whole editor configuration, so there is nothing to keep in step by hand.

```json
"paths": {
  "@snapfire/fsr/host": ["./generated/host"],
  "react": ["./types/react/index.d.ts"],
  "react/*": ["./types/react/*"],
  "sweetalert2/*": ["./types/sweetalert2/*"]
},
"include": ["src/**/*", "routes/**/*", "schemas/**/*", "generated/**/*", "types/sweetalert2/sweetalert2.d.ts"]
```

`tsconfig.build.json` is the browser half for snapfirec: the files the browser loads by name, listed one by one; snapfirec compiles what they import. Those are the islands the registry mounts, the modules an `<Island define>` names, the route modules the browser mounts, the document's entry (`src/main` unless `[document] entry` names another), the browser halves under `ext/`, the island registry and the client module. A template nothing mounts, a server island's component and the server-side bodies with their `@snapfire/fsr` import stay out of the bundle. An island the build split out of a page exists only in the bundle overlay, so `files` names it. Its `jsxImportSource` is React's in an application that uses React. Without React there is no JSX framework, so the build refuses a file the browser loads that writes JSX or imports the template dialect, naming the file and the root that reaches it: move what the root uses into a file of its own.

## Building

`build` writes `generated/` and the two tsconfigs; `check` prints the report and writes `generated/` alone, so the typecheck reads the types this build produced and the editor sees them too. Both exit non-zero on residue, a parse error, a missing `load`, a document that does not import, a duplicate type name or an action input no schema declares.

```sh
fsr build app
fsr check app
```

`build` compiles the stylesheets under `styles/` beside the modules, so a `url()` in one names an image or a font by the URL the build gives it and a syntax error in one fails the build with its line. A stylesheet a module imports for its effect, `import "./card.css"`, compiles the same way and is linked only on the documents whose layouts or page reach that module, as is the sheet of each Vue or Svelte component they reach. It bundles for production: a minified `.min.js` beside each module and a `.min.css` beside each stylesheet, with framework plugins compiling for production, so a Vue component's props lose their runtime type checks. A host outside development serves the `.min` files. `fsr dev` always bundles readable output with development plugins. `build` does the same when the configuration asks for it:

```toml
[server]
dev = true
```

A stylesheet named `<name>.module.css` is a CSS module: its class names are scoped to the file and a component imports it for the names. The markup the server writes and the sheet the bundle compiles carry the same ones:

```tsx
import styles from "./card.module.css";

export function Card({ title }: { title: string }) {
  return <h2 className={styles.title}>{title}</h2>;
}
```

A stylesheet outside `styles/` that no module imports is compiled when `[document] styles` links it under the bundle's route. The path after the route is the file under the app directory:

```toml
[document]
styles = ["/static/css/site.css", "/static/js/app/src/ui/wall.css"]
```

`build` compiles `src/ui/wall.css` to `dist/src/ui/wall.css`. `/static/css/site.css` is outside the bundle's route and a URL on another origin is too, so the build leaves both alone. A link under the route with no file behind it fails the build:

```
`[document] styles` links `/static/js/app/src/ui/wall.css` from the bundle, but the application has no `src/ui/wall.css`; add the stylesheet or drop the link
```

A link to a component's own sheet, `/static/js/app/src/ui/Card.vue.css`, needs only `src/ui/Card.vue`, since the plugin writes the sheet.

## Building Strictly

A component that does not lower still works: it renders in the browser alone, as a `client` row for TSX or a `foreign` row for a `.vue` or `.svelte` file. The page around it is still server-rendered. Its markup is missing from the document until the bundle runs, which costs the content in the HTML and a shift when it appears. Strict mode makes that a build error instead, naming each cause and the components it leaves in the browser:

```toml
[build]
strict = true
```

```sh
fsr build app --strict
fsr check app --strict
```

```text
strict: these components render in the browser alone, which `[build] strict` refuses; make each lower or drop `strict`
  client   src/ui/Clock.tsx:4:9: `useTransition`
             src/ui/Clock.tsx#Clock
```

The key covers `build`, `check`, `dev`, `test` and `bundle`; `--strict` turns it on for one run of `build`, `check` or `dev`. A framework plugin missing from PATH counts too, since it leaves its components foreign. A component the build keeps as a framework root and a call the browser still makes after hoisting are server-rendered and are not refused.

## Typechecking

`build`, `check` and `dev` run `snapfiretc` over the `tsconfig.json` the build writes, which is the one carrying `strict`, the aliases and the specs. It runs beside snapfirec rather than after it, since neither reads the other's output and it is the only thing in the toolchain that reads a type for meaning: snapfirec strips them.

```sh
fsr build app --verbose
# typecheck tsc 7.0.2 from cache, clean
```

An error fails `build` and `check`, printing the diagnostics with TypeScript's own codes and the `typecheck` row, which a clean check prints only under `--verbose`. `dev` prints them and leaves the server running, since the bundle carries no types either way.

```
routes/page.tsx(1,15): error TS2305: Module '"@generated/client"' has no exported member 'IndexProps'.
typecheck tsc 7.0.2 from cache, 1 error
```

A Svelte component whose script is `lang="ts"` is checked too: its script and every expression its template holds. The build asks `snapfirec-svelte` for each one as TypeScript through svelte2tsx. It writes each under `generated/svelte/` with a map. A third check runs over that directory alone, so a page still places the component through the loose `*.svelte` declaration. Each diagnostic is named where the component wrote it:

```
src/ui/Table.svelte(11,26): error TS2345: Argument of type 'string' is not assignable to parameter of type 'number'.
typecheck tsc 7.0.2 from cache, 1 error
```

A component in JavaScript is left unchecked, as a JavaScript module is. A `snapfirec-svelte` older than this answers no such request and the components go unchecked.

Which TypeScript runs is the application's to pin, in the configuration beside the app:

```toml
[typecheck]
version = "7.0.2"
enabled = true
```

`fsr new`, `fsr use`, `fsr add` and `fsr types` record the checker's default version when the file names none and print `recorded` for it, so every later build asks for the same compiler; a version already written by hand is never rewritten. `fsr check`, `fsr build`, `fsr dev` and `fsr test` never write the configuration. `fsr check` writes only what the checker reads: `generated/`, `tsconfig.json` and the type shims.

The language the check reads is the application's too. The check runs twice. `tsconfig.json` checks every module against what FSR's server provides, the newest ECMAScript's built-ins with the browser's types, so a loader or an action may use `Float16Array`, `DisposableStack` or `Temporal`. `tsconfig.browser.json` checks the modules the browser loads against the target's own library. Every tsconfig the build writes, the spec runner's included, carries `target = "es2022"` unless `[build]` says otherwise, so an ES2023 method such as `toSorted` or `findLast` in a module the browser loads fails the check until the target moves:

```toml
[build]
target = "es2023"
lib = ["es2023", "dom", "dom.iterable"]
```

`lib` is optional. When given it replaces both libraries, so one list checks the server's modules and the browser's. A list without `dom` loses the browser's types. snapfirec does not downlevel or polyfill: the target says what the application's browsers run. A target before `es2017` is refused since the modules the build emits need an ES2017 engine. The build rewrites both tsconfigs every time, so edit the configuration rather than the files.

The flags override the file for one run: `--tsc-version <version>`, `--tsc <path>` for a compiler already on the machine, `--snapfiretc <path>` for the checker itself and `--no-typecheck` to skip it.

```sh
fsr check app --tsc-version 7.0.2
fsr build app --no-typecheck
```

The checker is `$SNAPFIRETC`, else `snapfiretc` beside `fsr`, else one on `PATH`. When there is none, the build says so and carries on rather than failing, so an application that never asked for a typecheck still builds. It is `cargo install snapfire_typecheck` away and [its guide](../../typecheck/README.USAGE.md) covers the cache, the version ladder and what it does with the network.


## Linting

`fsr lint` runs `snapfire_lint` over the application with `snapfire_fsr_lint`'s rules added: ESLint's, eslint-plugin-react's, jsx-a11y's and typescript-eslint's recommended rules over the scripts (React's hooks rules only in an app with React), eslint-plugin-vue's `vue3-essential` over Vue components and every Svelte warning through `snapfirec-vue` and `snapfirec-svelte`, `@eslint/markdown`'s recommended rules over Markdown and MDX with the script rules over an MDX page's JavaScript, the Tera templates and FSR's own rules. unicorn's, promise's and jsdoc's rules are there to turn on in `fsr.lint.toml`. No build command runs it.

```sh
fsr lint app
# error    eslint/no-debugger                 app/routes/page.tsx:12:3  `debugger` statement is not allowed
#                                             Remove the debugger statement
# lint     1 error, 0 warnings in 14 files
```

An error is exit 1, a configuration it cannot read exit 2. `--deny-warnings` fails on a warning. `--fix` writes the safe fixes and then reports what is left. `--json` prints the report as JSON, `--sarif` as SARIF 2.1.0. `--rules` lists the rules, FSR's among them, instead of linting.

```sh
fsr lint app --fix
fsr lint app --sarif > lint.sarif
fsr lint app --json | jq '.findings[].rule'
fsr lint --rules app
```

Levels come from FSR's base, which teaches `react/no-unknown-property` htmx's attributes, then each `fsr.lint.toml` between the repository root and the project root, nearest last. The vendor tree and `types/` that `Layout::of` names are skipped, beside `.gitignore`. Globs in the file are relative to the application directory.

```toml
[rules]
"eslint/no-empty" = ["error", { allowEmptyCatch = true }]

[[overrides]]
files = ["routes/**/*.test.ts"]
rules = { "eslint/no-debugger" = "off" }
```

From Rust, `lint::run(app)` returns the `snapfire_lint::Report` and `lint::fix(app)` writes the fixes and returns the report of what is left with how many were applied:

```rust
let report = snapfire_fsr_cli::lint::run(Path::new("app"))?;
assert!(!report.failed(false), "{}", report.render());
let (left, applied) = snapfire_fsr_cli::lint::fix(Path::new("app"))?;
```

## Running the Specs

`fsr test <app>` compiles every `*.spec.ts` and `*.spec.tsx` under the app with snapfirec, wherever the file sits. A `page.spec.tsx` in a route's directory is that route's spec, never a variant of its page. Each file runs in its own QuickJS context over linkedom, with a filter as the second argument:

```sh
fsr test app
fsr test app cart
fsr test app --no-typecheck
fsr test app --specs-only
fsr test app --rust-only
```

When the directory above the app holds a `Cargo.toml`, the crate `fsr dev` builds the app's binary from, `fsr test` runs that crate's Rust tests after the specs: `cargo nextest run` when cargo-nextest is installed and `cargo test` otherwise, with the runner's own output and then a line saying how it ended. The filter goes to both halves. Under nextest a filter that matches no Rust test passes. The run fails when either half fails. `--specs-only` and `--rust-only` run one half; `--rust-only` with no crate beside the app is refused.

Before any spec runs, `fsr test` typechecks the application with its tests, the way `fsr build` does: it fetches the declarations the app lacks, writes this build's `generated/` types and stops on a type error with tsc's message. The runner lowers a spec rather than compiling it with types, so without this a stub with the wrong shape passes. `--no-typecheck` skips it and `--tsc`, `--tsc-version` and `--snapfiretc` choose the checker as they do for `fsr check`. On the storefront the typecheck adds about a quarter of a second to a run.

Each context boots the way a document does: the app's extensions, then its island registry, then the application's own entry module, `src/main.ts` or `src/main.tsx`, so a `derive`, a global or a listener it wires is in place for the spec exactly as it is in a browser. An application with no entry module gets the registry alone. `history` keeps the entries the navigator pushes from the document `load` opened: `history.back()`, `forward()` and `go(n)` move the address and dispatch `popstate` once the calling code has finished, so `await settle()` after a step sees the page it went back to. The runner writes the build's `generated/` files before compiling, so a spec runs against the registry of the build it was given rather than the last `fsr build`'s. It compiles the route modules the browser mounts the way the bundle does, every module of the app a spec imports, followed through what those import, so a helper only loaders and actions use can have a spec of its own, plus every composition route module a spec imports, which the boot names with `registerComposition` so that `render` writes the server's markup for it and mounts the islands inside. The DOM is linkedom with what an entry module reaches for filled in: `customElements` is the document's own registry, so an element module defines its class; `XPathEvaluator` compiles expressions that match nothing, so a library that builds one at import, htmx for one, loads and does no harm. A form reflects `action`, resolved against the document, `method` and `enctype`. A control has constraint validation: `required`, `pattern`, `min` and `max` and the type of an `email` or `url` input are checked, `setCustomValidity` makes it invalid with that message and `requestSubmit` or a click on a submit button fires `invalid` and posts nothing while a control is invalid, unless the form has `novalidate`. `getAnimations()` answers an empty list on an element and on the document, since nothing animates. `document.activeElement` follows `focus()` and `blur()`, which dispatch `focus`, `focusin`, `blur` and `focusout`. An input keeps what was typed apart from its `value` attribute, an input with no type or an unknown one reads as `text` and a text control's selection is its caret. `requestSubmit` fires a cancelable `submit`. A `<template shadowrootmode>` becomes its element's shadow root the way a browser's parser makes it, in a page `load()` parses and in markup written with `setHTMLUnsafe`, which is how `render()` writes the server's markup; a closed root is reachable through the element's `ElementInternals`. A spec's `fetch` of a route answers what the host would: the document, the payload with `__payload` in the query or one segment as markup with `__fragment`.

After each test the runner calls `cleanup`. It unmounts what `render` and `renderHook` placed, so their effects clean up before the next test, then ends the islands still on the page and empties the body. A cleanup that throws, an island's `unmount` among them, fails the test that left it with that error. The file's other tests still run and report.

A mock may write an integer field as a number. `minutes: 35` reaches the loader as the `i64` the contract names, since a JavaScript number is a double whatever it holds; `toEqual` reads `35` and `35n` as the same value where either side is whole; the generated mock types take `number` wherever a field is `bigint`.

```ts
import { get, set } from "@snapfire/fsr/client";
import { expect, test } from "@snapfire/fsr/client/testing";
import { headline, openAlerts } from "@src/store";

test("the entry module's derive is registered", () => {
  set(openAlerts, 2);
  expect(get(headline)).toEqual("2 to look at");
});
```

A file's tests may sit in `describe` blocks with hooks. `skip`, `only` and `todo` decide what runs and the last line counts skipped and todo tests beside passed and failed ones, `test result: ok. 12 passed; 0 failed; 1 skipped`. An `afterAll` that fails is reported as a test named `afterAll`.

A `fetch` inside a spec is answered by the runner: `/_sf/action/<id>` runs the lowered action under the spec's `ctx`, a path matching a lowered handler runs it with the matched params and the body checked against its input type and anything else renders the route through the stock host when a configuration is beside the app. `load(path, { ctx })` is that fetch plus the document it produces.

An action takes a form the way the host takes one. With `content-type: application/x-www-form-urlencoded` the body is fields rather than JSON, read against the action's declared input type since a form carries text and nothing else; a success is the `303` back to the `Referer`'s path carrying whatever `__fragment` the action's own query asked for:

```ts
const posted = await fetch("/_sf/action/tool.$id.reserve?__fragment", {
  method: "POST",
  headers: { "content-type": "application/x-www-form-urlencoded", referer: "/tool/1" },
  body: "_csrf=t&tool_id=1&days=2",
});
expect(posted.headers.get("location")).toEqual("/tool/1?__fragment");
```

One difference from the edge: a spec's context carries no CSRF token, so the runner takes `_csrf` out of the fields without verifying it. The verification itself is the host's, with the host's own tests.

The `/auth/` routes are answered too, against the spec's own session, so a spec signs in the way a browser does and every render after it is that user's. A journey starts at `/auth/login`, since that is what starts the flow; a callback with none in progress is a 400.

```ts
await load("/account", { ctx: c });                       // the guard sends an anonymous visitor to the login page
await fetch("/auth/login?return_to=/account");            // the flow begins
await fetch("/auth/callback", { method: "POST", headers: { "content-type": "application/x-www-form-urlencoded" }, body: "user=alice&password=wonder" });
await load("/account", { ctx: c });                       // and now the page is alice's
```

One thing the runner cannot answer, so a spec must not expect it: the Rust half of a native pair, which it answers from the browser half.

## Serving Images and Fonts

A video, an audio file or a `.vtt` caption track a module imports is served as it is under its hash, its import the URL, so a `<video>` takes `src={clip}`. A media element's `src` on another origin widens `media-src`.

A route directory's `opengraph-image.png`, with an optional `opengraph-image.alt.txt`, becomes the `og:image` rows of every page under it. A `twitter-image.png` becomes the `twitter:image` rows. A nearer image replaces either. The build serves each as its hashed original with no variant and the host writes the URL against `document.origin`. Guide chapter 108 has the rules.

An `opengraph-image.tsx` or `twitter-image.tsx` draws the card instead. The build lowers it to a component and writes an `image` row per page it covers: the URL it answers, its data source and its size. The source is its own `opengraph-image.loader.ts` when one sits beside it, else the page beside it or, with no page there, the layout. A page under it gets the same source, run for its params. Unless the module exports `images`, the build also writes the page's `og:image` rows, the URL `<path>/opengraph-image.png?v=<hash>`. `size`, `alt` and `contentType` are read as literals:

```tsx
export const size = { width: 1200, height: 630 };
export const alt = "The notice board";

export default function Image({ notice }: NoticeIdProps) {
  return <div style={{ display: "flex", fontSize: 72 }}>{notice.title}</div>;
}
```


An image a component imports is served under a content hash with a resized variant per width and format. A font under the fonts directory is served with a fallback face sized to match it. Import the image and place it with `Picture`:

```tsx
import { Picture } from "@snapfire/fsr/components";
import hero from "../img/hero.png";

export default function Page() {
  return <Picture src={hero} alt="The harbour at dusk" sizes="(min-width: 60em) 50vw, 100vw" priority />;
}
```

The build writes the `<picture>` with a `<source>` per format and the hashed original as its `<img>`, width and height from the file, lazy unless `priority`, plus for a priority image a preload row every page placing the component carries. A plain `<img src={hero.src}>` gets the same treatment; `data-sf-raw` on it keeps the hashed original alone. `[images] rewrite = false` keeps every plain `<img>` plain. A `src` that is a string is a URL as written or the value an `[images.sources.<name>]` template takes with `source="<name>"`:

```tsx
<Picture src={product.photo} source="cms" alt="" width={800} height={600} />
```

A record of imports indexed by a value lowers to one branch per entry, which is how a catalog rendered from data gets its photos:

```tsx
import one from "../img/1.png";
import two from "../img/2.png";
export const PHOTOS = { "1.png": one, "2.png": two };

<Picture src={PHOTOS[product.image.file]} alt="" sizes="300px" />
```

A keyed record asks for no preload, since the key is a value; a loader's `meta` names the one its page shows, with `preloadImage` from `@snapfire/fsr/head`, on a route that is not streamed:

```ts
import { preloadImage } from "@snapfire/fsr/head";
import { PHOTOS } from "@src/ui/photos";

export const meta = ({ data }: MetaCtx<DataOf<typeof load>>) => ({
  title: "Today's picks",
  head: data.products.length > 0 ? [preloadImage(PHOTOS[data.products[0].image.file], "(max-width: 640px) 100vw, 300px")] : [],
});
```

The policy is `[images]` in the configuration, with the defaults shown; `widths` and `quality` are overridable per image as props:

```toml
[images]
widths = [640, 960, 1280, 1920, 2560]
formats = ["avif", "webp"]
quality = { avif = 60, webp = 80 }
```

An image gets every policy width below its own, then its own, so nothing is upscaled; an SVG, a GIF or an APNG is served as it is with its width and height. `fsr build --verbose` lists each image with its size and variant count and each face the directory holds:

```text
image     src/img/hero.png                   1600x900, 8 variants
font      Inter 700 normal from fonts/Inter-Bold.woff2
          Inter 400 normal from fonts/Inter-Regular.woff2
derived   18 files under dist/, 0 already there
```

The variants and the font copies are written under `dist/` after the bundle, each named with its hash, so a rebuild with nothing changed writes nothing and a changed image gets a new name. `generated/assets.json` records all of it for the host.

Fonts are files under `fonts/` and a `[fonts.<key>]` per family:

```toml
[fonts.sans]
family = "Inter"
fallback = "Arial"
```

```css
body { font-family: var(--font-sans); }
```

The build reads each file's own tables, writes the `@font-face` rules, an `Inter Fallback` face drawn with Arial and scaled so the text takes the same room, plus `--font-sans` as `"Inter", "Inter Fallback", sans-serif`. The regular weight is preloaded; `preload = true` preloads every face of the key and `false` none. A family under the directory that no key names gets the key its family slugs to. To take a family from Google Fonts, fetch it once into the directory:

```sh
fsr fonts add app google:Inter@400,700
```

Each subset lands as its own file with a `.range` sidecar and with a `.family` sidecar when the file names its family differently from the provider; a variable family lands as one file per subset, declared at its whole weight axis. The build serves them as local files from then on. `[dirs]` moves any of the four directories:

```toml
[dirs]
styles = "assets/css"
fonts = "assets/fonts"
images = "assets/images"
icons = "assets/icons"
```

## Building a Site

A `[site]` section in the configuration beside the app makes the build a site's: every id the build emits carries `<name>:`, every route pattern sits under `at` and the islands registry, the generated call sites and the contract carry the same spelling, so two sites can hold the same files and be mounted by one shell. `fsr build`, `check`, `dev`, `test`, `serve` and `prerender` all read the section beside the app.

```toml
# config/fsr.common.toml beside the site's app
[site]
name = "billing"
at = "/billing"
shell = "../portal/app/generated/shell.json"
```

Nothing the site's TypeScript reads changes: `Ctx<"/invoice/{id}">` keys stay as written, `services.ledger` keeps its name, `actions.invoice.pay` keeps its nesting. What changes is the plan file and the browser bundle, where a module is `billing:routes/page.tsx#default` and an action `billing:invoice.pay`, together with the paths, which are literal: a site's links are written with the prefix (`/billing/invoice/1`) and its middleware compares against it. A body test mocks `ledger`, not `billing:ledger`; the runner strips the prefix.

`fsr dev` serves a site's bundle under `<at>/static/js/app` and `fsr test` compiles its specs at the same path, so bundle a site by hand with that public path:

```sh
snapfirec --root app --config tsconfig.build.json --source-map --public-path /billing/static/js/app --import-map importmap.json
```

With `shell` set, the build reads the shell contract and writes `generated/shell.d.ts`: `ShellStore`, the keys the shell's loaders seed with their types and `ShellImport`, the specifiers the shell's import map serves. The report's `shell` row names any import the site maps differently, since the shell's mapping serves at mount. Under `--verbose` it also counts both.

A mounted site vendors no framework of its own. The shell serves React at `/static/js/vendor` and its import map overrides the site's there, so the site's build reads the version it renders under out of the contract's `frameworks` rather than out of a `vendor/` directory it would have to keep in step. A site still names `react` in its own import map, which is what gives its `.tsx` files React's JSX and `fsr types` React's declarations; the URL it names is the shell's, since the shell's wins at mount. The build refuses a framework specifier the site maps anywhere else. `fsr add` on a package the shell serves writes the shell's URL rather than fetching a copy, so those entries cannot drift. A framework the shell pins is always the shell's: the build, the declarations, the compiler and `fsr test` ignore a site's own vendored copy. A copy at another version is a `warning` row. `fsr add` of that package in the site drops the copy from `vendor/`. Moving the shell's React is then one `fsr add` in the shell. Each site follows at its next build. A package only the site uses is vendored the usual way and served under the site's own prefix, which is where a mount keeps a static root. Its specs need no vendor tree either: `fsr test` fetches the development builds of React and Vue at the versions the contract records.

```ts
import { key } from "@snapfire/fsr/client/store";
import type { ShellStore } from "@generated/shell";

export const who = key<ShellStore["portal/who"]>("portal/who");
```

## Building a Shell

An application without `[site]` is a shell as far as the build is concerned: it writes `generated/shell.json`, the contract a site is built against, with every store key its loaders' `store` exports seed, typed as the browser reads them, the import map it serves, the exact version of each framework it vendors and the fsr version that wrote it. A shell that is not built by `fsr` or a team that wants a narrower promise than the build would state, writes the same document by hand.

```json
{
  "version": 1,
  "store": { "portal/teams": "number", "portal/who": "string" },
  "imports": { "react": "/static/js/vendor/react/react.bundle.mjs" },
  "frameworks": { "react": "18.3.1", "react-dom": "18.3.1" },
  "fsr": "0.1.0"
}
```

Mounting is the host's: a `[sites]` table in the shell's configuration names each site's artifact and `fsr serve` mounts them through `snapfire_fsr_sites`, rereading the table on `SIGHUP` or the configured poll. The host guide's "Mounting Sites" chapter says what a mount does.

A mount may pin the artifact's content hash, so a pinned mount refuses bytes the table did not mean.

Once a shell is running somewhere, `fsr sites list <shell> --host <url>` puts the table beside what each instance is actually serving, marked `ok`, `lags` or `absent`. `fsr sites reload --host <url>` tells it to read the table again. Both repeat `--host` for a fleet, ask one instance at a time and stop at the first refusal, since a refusal says what was published is bad. `--all` carries on. Credentials are forwarded with `--header "Name: Value"` or `$FSR_SITES_HEADER` and never invented, because `/__fsr/` is guarded by whatever sits in front of the host rather than by the framework. `fsr sites install` writes that pin for the version it just installed, since that is the one moment when computing the hash and meaning to ship it are the same act; `--no-pin` leaves the table alone. `fsr sites pin <shell> [<name>]` writes or replaces it later, which is what a deliberate upgrade needs. Both take `--layer <name>` to write the pin into `config/fsr.<name>.toml`, created when absent, instead of `fsr.common.toml`: the committed table stays unpinned and the pin lives in the layer of the deployment that installed the artifact, which the host and the doctor read through the configuration ladder like any other setting. Only a `name@version` artifact is pinned: a mount naming a path is a linked working tree that changes on every build, so a pin there would be stale by the next one.

## Serving Without a Rust Project

`serve` builds the stock host over the app and listens until stopped. It is for development. A deployment runs `fsr-server`, which `fsr bundle` puts in the tree; [Deploying an application with no crate](#deploying-an-application-with-no-crate) has the steps. The configuration is `config/fsr.common.toml` beside the app or an `fsr.common.toml` inside it with `[app] dir = "."`; `--listen` overrides `server.listen`. `dev` runs the same host when no `Cargo.toml` wraps the app, watching `config/` in place of `src/`. A change under the app regenerates and rebundles, then the running server reloads its tables in place, so open sessions survive a page edit; it restarts only when the reload is refused, as a changed `[session]` is.

The host's own events go to the project's `fibre_logging.yaml`, beside `config/`, when there is one, else warnings and errors to stderr: a card property the renderer leaves out, a card that did not draw. A file that does not load is named on stderr and the fallback takes over. `dev` runs `serve`, so it logs the same way.

`dev` builds every site the shell's `[sites]` table mounts from a path as well as the shell, each through its own compiler held open for the session, so a change under a site recompiles that file in that site and reloads the host. The compiler is handed `generated/assets.map.json`, every image and font the build defines with its URL, rewriting each reference from it; when a module names one the map does not have, a client-only module importing a photo for instance, the compiler says so, the build defines it, derives its variants and the compile goes on, so nothing under `dist/` is placed by anything but the build. A change elsewhere in the project, a build script's markdown for one, runs `cargo build` and restarts the binary it produced. An edit to the project that lands while cargo builds is built before the restart, so a burst of edits restarts the binary once. The port stays open across a restart: a request made meanwhile, the page's live-reload stream reconnecting for one, waits for the new server instead of failing. The old server finishes what it was answering before it stops. An application whose `main` binds the port itself rather than through `serve` restarts as before, with the port closed for a moment. Under `--verbose` every rebuild prints the paths that caused it as `dev: changed ...`; a file rewritten with the bytes it already held is not a change, whoever wrote it. When a `[build]` program, the project's crate or the server it restarts rewrites the path that started each of three builds in a row, the loop names the path and stops the writer from spinning: an application source is built once more without the `[build]` programs and any other path is set aside until a change none of them made. Your saves are always built, however often they land while a build runs.

```sh
fsr build app
snapfirec --root app --config tsconfig.build.json --source-map --public-path /static/js/app --import-map importmap.json
fsr serve app --listen 127.0.0.1:8080
```

```sh
fsr dev app
```

Whatever `fsr dev` starts stops with it: the server, the compiler and its plugins, the type checker, `cargo build` and each `[build]` program, with what they started in turn. None of them has to cooperate. Each is asked to stop with SIGTERM and killed when it has not within 6 seconds, 2 for one a stop interrupts. This holds when `fsr dev` is killed outright, since a second process, `fsr __owned-by-fsr-dev`, keeps the list and acts when `fsr dev` is gone. Killing that one outright as well leaves them running, as does Windows, where `fsr dev` starts no such process. A program that detaches something before it exits, such as a database, keeps it.

The server gets a pipe on stdin and `FSR_HOST_LIFELINE` set. A host, whichever program built it, shuts down when that pipe closes.

A second Ctrl-C ends `fsr dev` at once.

On a site, `fsr dev app` serves the site under its shell when `[site] shell` points into a shell tree with a configuration, which it does inside a repository that holds both. `--under <shell>` names one elsewhere: the shell's project directory or the deploy tree its `fsr bundle` wrote, handed over as a directory. The site is the one application built and watched and the shell is served as it stands with the site mounted from its working tree in place of the table's row, so the shell's files are never written to. `--alone` serves the site by itself, with its own layout as the page.

```sh
fsr dev app --under ../portal-tree
```

Both print a second banner line, `fsr traces on <addr>/__fsr/traces`, when the host is a development one. `GET` it for the last fifty requests, each as a flat list of spans carrying their own depth: the `source` span per loader with `memo` when it is memoizable, a `call` span per service method under the loader that made it and a `render` span per node with `cache` when the render cache was consulted. No second line means nothing is collecting, which is what `server.dev = false` or a `RELEASE_ENV` other than `development` gives you. Nothing reaches the endpoint in production and an application that wants its traces there registers a listener through `snapfire_fsr_host::trace`.

To serve with no backend at all, an overlay names a client's transport as `mock` and `clients/<name>.mock.json` holds the responses, an object of method name to value with `{"$fail": {"kind": "unavailable", "message": "..."}}` for a failure. `APP_ENV=mock fsr serve app` picks the overlay up through the configuration ladder and the report `--verbose` prints shows `mock` and the file beside the client. A bundle carries the responses file whether or not it was made under that overlay.

```toml
# config/fsr.mock.toml
[clients.fleet]
transport = "mock"
```

## Opening the App in a Window

Desktop mode is experimental and tried on macOS only. With the `desktop` feature, `--desktop` opens the application in a native window over the system webview: WebKit on macOS and Linux, WebView2 on Windows. The page and the host are the ones a browser gets; the window loads the host over loopback.

```sh
cargo install snapfire_fsr_cli --features desktop
```

`fsr serve --desktop` binds an ephemeral port on `127.0.0.1` unless `--listen` names one, opens the window once the port answers and exits when the window closes.

```sh
fsr serve app --desktop
fsr serve app --desktop --listen 127.0.0.1:8080
```

`fsr dev --desktop` keeps the window across rebuilds and server restarts, since the loop owns it and the server it starts does not. The window opens on the shell's `server.listen`, so that names a fixed port; development refresh reloads the page in the window as it does in a browser. Closing the window stops the loop as Ctrl-C does.

```sh
fsr dev app --desktop
```

The window's title is the application's name followed by the page's `<title>` as in `Storefront - Cart`. When the page's title is the same or empty it is the name alone. The name is `[desktop] name` from the configuration, else the project directory's name.

```toml
[desktop]
name = "Storefront"
```

On macOS the window starts with the default menu bar. The application's menu holds About and Quit (⌘Q). Edit holds undo, redo and the clipboard. History holds Back (⌘[), Forward (⌘]) and Reload (⌘R). A page replaces the whole bar with `setMenus` from `@snapfire/fsr/desktop`. A two-finger swipe goes back and forward. Quit stops `fsr dev` the way closing the window does. On Windows and Linux the bar sits in the window with File holding Quit, Back and Forward are Alt+← and Alt+→ and Reload is Ctrl+R; that code has not been built or run.

By default the window loads the host over loopback. `[desktop] serve = "scheme"` serves `app://localhost` through the host in process instead, with no port for another program or a web page to reach and the same origin on every launch, so the page's storage survives a restart. The webview takes each scheme response whole and keeps none of its cookies, so it costs what streams:

| Over the scheme | What happens |
| --- | --- |
| A route behind `loading.tsx` or a deferred slot | Arrives whole once its slowest loader finishes |
| Live topics and sockets | Do not connect: a stream is answered 204 No Content, so the page stops asking |
| Development refresh | `fsr dev --desktop` stays on loopback whatever `serve` says |
| Cookies | FSR keeps them for the window. By default they last the run; with `cookies = "disk"` they are kept in the application's data directory (`~/Library/Application Support/<name>/cookies.json` on macOS, `%APPDATA%\<name>` on Windows, `$XDG_DATA_HOME/<name>` or `~/.local/share/<name>` on Linux), readable by its owner alone |

```toml
[desktop]
name = "Storefront"
serve = "scheme"
cookies = "disk"
```

`fsr serve app --desktop` refuses `--listen` under the scheme. A route behind `loading.tsx` streams in a scheme window as it does in a browser.

`fsr dev app --desktop` follows the same setting. Under the scheme the window is on `app://localhost` and the server the dev loop starts answers it, so a page in development sees the origin, the cookies and the sockets it will see once packaged. The window stays open while the server is replaced.

The window installs a bridge before the page's scripts run, which `@snapfire/fsr/desktop` calls: `openFile`, `openFolder` and `saveFile` open the system's dialogs on the window's thread, `showInFolder(path)` opens Finder on a file's folder, `share(paths)` shows the system's share sheet for files on disk, `openExternal(url)` hands an `http`, `https` or `mailto` link to the system and `onOpenFiles` receives the files macOS opens with a packaged app. In the sandbox `remember` and `requestAccess` keep folders and files readable across launches. `pathWithAccess` asks for the folder of a path the person typed and answers the path to use, `pathAccess` checks one with nothing asked and `onAccessWait` hears the folder dialogs the window opens by itself. `showCommands`, `copyText` and `isSandboxed` build an app's own panels the way the AI agents panel is built. `agentPort` and `setAgentPort` show and close the port `[tools] http` opens. Every host serves that module and names it in the page's import map when the application's bundle imports it, so the same page also runs in a browser, where the calls that ask the window reject. The client's guide has the calls. The fsr guide's chapter 500 walks through a desktop app end to end.

### Looking inside the dev window

`fsr dev --desktop` keeps a log of what its window and the page in it do, in the application's `.fsr/dev/window.jsonl`. The log starts empty with each run. At 10 MB it moves to `window.1.jsonl` and starts again. The window records:

| Source | Kind | What it holds |
|---|---|---|
| `window` | `file-drag` | Each step of a file drag (`enter`, `over`, `drop`, `leave`), its position and its paths |
| `window` | `bridge` | Each call the page made through `@snapfire/fsr/desktop`, whether it succeeded and how long it took |
| `window` | `menu`, `opened`, `focus`, `resize`, `load` | Menu items chosen, files macOS opened, focus, size and each page load |
| `page` | `console`, `error` | The page's `console.error` and `console.warn`, uncaught errors and rejected promises |
| `page` | `event` | The DOM events `fsr window watch` named, with their target and position |

The page's errors are also printed on the dev terminal as `window: page error: ...`. Safari's Web Inspector can attach to the window: Develop, then the machine's name, then the page.

`fsr window` reaches the window from another terminal:

```sh
fsr window look app                              # a PNG of the page in .fsr/dev/look.png
fsr window look app --eval 'document.title'      # runs the script in the page and prints what it answers
fsr window watch app dragover drop pointerdown   # log these page events from now on
fsr window watch app                             # stop logging page events
fsr window log app                               # print the log
fsr window log app --clear                       # empty it before reproducing something
```

Each record prints on one line with the seconds since the window opened:

```text
   41.203s window file-drag  step=enter x=412 y=318 paths=["/Users/me/laser.wav"]
   41.215s page   event      type=dragover target=section.panel.cv-in x=412 y=318
```

The window answers `fsr window` on a loopback port written to `.fsr/dev/window.json` with a token of its own. It answers only while the window is open. A packaged app keeps no log, has no Web Inspector and answers no `fsr window`.

## Packaging a macOS App

`fsr package`, with the `desktop` feature, builds the application and writes a signed `.app`. A project with a `Cargo.toml` ships its own binary, built in release. A project without one ships `fsr-desktop`, the stock host in a window, built once into `~/.cache/snapfire/desktop/` as `fsr-server` is.

```sh
fsr package app                                   # dist/macos/<name>.app, signed ad hoc
fsr package app --out build/mac
fsr package app --sign "Developer ID Application: Example (TEAMID)"
```

The `[desktop]` section names the app. `identifier` is required. The rest have defaults:

```toml
[desktop]
name = "Notes"                       # the .app, the menu and the window title
identifier = "com.example.notes"     # CFBundleIdentifier
icon = "icon.png"                    # relative to the project root; .png or .icns
version = "1.2.0"                    # default: the crate's version, else 0.1.0
minimum_macos = "13.0"               # default: 12.0
credits = "credits.html"             # .html or .rtf, shown in the About panel; none by default
help = "help"                        # a folder of HTML pages, built into the help book; none by default
sandbox = true                       # sign for the App Sandbox, which the Mac App Store requires
folders = ["downloads"]              # standard folders the sandbox opens: downloads, pictures, music, movies
category = "graphics-design"         # LSApplicationCategoryType, which the Mac App Store requires

[[desktop.documents]]                # the files Finder offers to open with the app
name = "Note"
extensions = ["md", "txt"]
role = "viewer"                      # or "editor"
```

The output directory holds what the app is assembled from:

```
dist/macos/
  Info.plist        # the template, @VERSION@ in both version keys
  AppIcon.icns      # when [desktop] icon is set
  Credits.html      # when [desktop] credits is set; Credits.rtf for an .rtf
  Notes.help/       # when [desktop] help is set: the pages, indexed with hiutil
  fsr/              # the deploy tree fsr bundle writes
  Notes.app/
    Contents/MacOS/<binary>
    Contents/Info.plist
    Contents/Resources/AppIcon.icns
    Contents/Resources/Credits.html
    Contents/Resources/Notes.help/
    Contents/Resources/fsr/
```

The help folder holds `index.html`, the page the Help menu's `{ role: "help" }` item opens. A folder of `*.lproj` folders gives one book per language, each with its own `index.html`. `Info.plist` names the book in `CFBundleHelpBookFolder` and `CFBundleHelpBookName`.

The packaged app runs in production unless `RELEASE_ENV` says otherwise. `fsr package` reads the configuration the same way, so a setting in `fsr.production.toml`, such as `[tools] http`, decides what the app is described as and entitled to. It answers through `app://localhost` with no port, as `[desktop] serve = "scheme"` does. Its session key is one the machine makes on first launch and keeps in `~/Library/Application Support/<name>/session.toml`, so a `fsr.production.toml` that still holds the placeholder key does not stop it. The tree carries what `fsr bundle` carries: a `[files]` root is not in it.

Check a package with the system's own tools:

```sh
codesign --verify --strict --verbose=1 dist/macos/Notes.app
open dist/macos/Notes.app --stderr /tmp/notes.log --args --verbose   # fsr-desktop logs each request
```

### Opening the window from a crate's main

A crate builds its host from `snapfire_fsr_desktop::loader`, which reads the project in development and the tree under `Contents/Resources/fsr` once packaged, then opens it with `Desktop`. `fsr dev` runs the same binary as a server and opens the window itself, so the binary opens its own window only inside a `.app`, which `packaged_name()` reports. `main` stays on the main thread, so it is not `#[tokio::main]`:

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

`Loader::packaged_or(path)` from `snapfire_fsr_host` finds the tree the same way without the machine's session key. It applies when the executable sits in `<Name>.app/Contents/MacOS` and `Contents/Resources/fsr` exists. Anywhere else, `cargo run` included, it reads `path`.

### Receiving files from Finder

A declared document type makes the app an Open With choice for those files and lets them be dropped on its Dock icon. The page subscribes once. Files that arrived before it did, the ones named at launch among them, are handed over at once:

```ts
import { onOpenFiles } from "@snapfire/fsr/desktop";
import { navigate } from "@snapfire/fsr/client";

useEffect(() => onOpenFiles((paths) => navigate(`/?path=${encodeURIComponent(paths[0])}`)), []);
```

### Releasing with release_app

`release_app` signs the app `fsr package` built again: with your Developer ID for a notarized dmg or with your App Store identities for a Mac App Store package. It keeps the app's entitlements and everything in it. Its config is `.release_app/config.toml` in the app's repository:

```toml
[bundle]
name = "Notes.app"
identifier = "com.example.notes"
app = "dist/macos/Notes.app"

[store]
profile = ".release_app/notes.provisionprofile"
```

Run `fsr package app` before `release_app check`, which fails when the app was built at another version than the crate's.

## Running a Terminal App

Terminal mode is experimental. With the `terminal` feature, `fsr dev` runs an app whose `config/fsr.common.toml` has `runs = "terminal"` under `[app]` in this terminal instead of serving it; `--terminal` asks for the terminal on any app. `fsr new --terminal` writes that line and an Ink root page. `fsr migrate` writes it for an Ink application. A root page that imports from `@snapfire/fsr/terminal/ink` in an app without it is refused by the build, naming the line. `fsr run app` runs the program once with no watcher, its own arguments after `--`; a refused page ends the run with the reason instead of waiting for an edit. `fsr build` and `fsr check` lower such an app as the terminal does, with no browser half, so its generated types follow its loader. `fsr check` typechecks it against FSR's declarations of its terminal modules, which the binary writes under `types/@snapfire/fsr/terminal/`, and against React's own from `fsr types`; a Box or Text prop the terminal does not draw is a type error. The page is an Ink component: `Box`, `Text`, `Spacer`, `Newline` and `useInput` come from `@snapfire/fsr/terminal/ink`, FSR's own Ink; an import from `ink` is refused with that module named. `fsr migrate` writes it in place of `ink`. No Node runs and nothing is served.

```sh
cargo install snapfire_fsr_cli --features terminal
fsr dev app
```

```tsx
// app/routes/page.tsx
import { useState } from "react";
import { Box, Spacer, Text, useInput } from "@snapfire/fsr/terminal/ink";

export default function Status() {
  const [done, setDone] = useState(0);
  useInput((input, key) => {
    if (input === " " || key.return) setDone(done + 1);
    if (input === "u" && done > 0) setDone(done - 1);
  });
  return (
    <Box flexDirection="column" borderStyle="round" paddingX={1} width={30}>
      <Box>
        <Text bold>Tasks</Text>
        <Spacer />
        <Text color={done === 3 ? "green" : "yellow"}>{done}/3</Text>
      </Box>
      <Text dimColor>space marks one done, u undoes</Text>
    </Box>
  );
}
```

Each redraw writes only the cells that changed, as one synchronized update (mode 2026). Terminals that support it, among them Ghostty, Kitty, WezTerm, iTerm2, Alacritty, foot, Windows Terminal and Zellij, show the frame whole instead of half drawn, which is what keeps a resize or a large change from flickering. A terminal that does not know the mode ignores it.

Each key runs the `useInput` handler with Ink's `(input, key)`: `input` is the character typed, empty for a named key, and `key` carries `upArrow`, `downArrow`, `leftArrow`, `rightArrow`, `pageUp`, `pageDown`, `return`, `escape`, `tab`, `backspace`, `delete`, `ctrl`, `shift` and `meta`. The handler sets state or calls an action, as an `onClick` handler does; the page redraws and only the cells that changed are written. Ctrl-C quits, as Ink's does by default.

A mount effect's timers run too, the way Ink's spinners and clocks start theirs:

```tsx
useEffect(() => {
  const timer = setInterval(() => setSeconds((s) => s + 1), 1000);
  return () => clearInterval(timer);
}, []);
```

A mount effect may also branch before it sets state, `if (startup.wasUpdated) setNotification(...)`, which runs once when the page mounts as a handler does. Each `setInterval` or `setTimeout` in a mount effect steps the page when it is due, its callback lowered like a handler. A delay written as a number or a module constant names the timer at build time, which `fsr dev --terminal` lists from the start; a computed delay, `spinner.interval`, starts the timer when the effect runs. A mount effect has an empty dependency list or depends only on what never changes: setters, a `useReducer` dispatch, refs and `useCallback` functions whose own dependencies never change. An effect whose dependencies change runs again after each render that changed them, the first render included; its body is lowered like a handler. A `setInterval` or `setTimeout` it starts on an arrow runs that arrow when due and `clearInterval` or `clearTimeout` stops it. The function it returns is its cleanup, run before the effect runs again. One that only a browser could run, writing `document.title` for one, is left out.

Every component the page places runs in place with its own state, its own `useInput` and its own timers. A key reaches every `useInput` whose `isActive` option is not false, as in Ink: `useInput(handler, { isActive: focused })`. `useFocus` makes a component focusable; Tab and Shift+Tab move the focus through them in the order they render and Esc clears it:

```tsx
import { Box, Text, useFocus, useFocusManager, useInput } from "@snapfire/fsr/terminal/ink";

function Item({ label, id }: { label: string; id?: string }) {
  const { isFocused } = useFocus({ id });
  return <Text color={isFocused ? "green" : undefined}>{label}</Text>;
}

export default function Menu() {
  const { focus } = useFocusManager();
  useInput((input) => {
    if (input === "s") focus("save");
  });
  return (
    <Box flexDirection="column">
      <Item label="Open" />
      <Item label="Save" id="save" />
    </Box>
  );
}
```

`useFocusManager` gives `focus(id)`, `focusNext`, `focusPrevious`, `enableFocus`, `disableFocus` and `activeId`. `useReducer`'s `dispatch`, a write to a `useRef`'s `current` and `startTransition`, whose callback runs at once, work in a handler. A module-level `new Intl.Segmenter(undefined, { granularity: "grapheme" })` splits text into graphemes with `segment` and `containing`. `useApp().exit`, `useWindowSize`, `useStdout`, `useStderr` and `useAnimation` read as Ink's do. `ms`, `stripAnsi`, `stringWidth` and `wrapAnsi` from `@snapfire/fsr/terminal` run natively; `fsr migrate` rewrites the default imports of the `ms`, `strip-ansi`, `string-width` and `wrap-ansi` packages to them. `wrapAnsi` keeps escape codes where they stand rather than reopening a style on the next row. `Spinner` from `@snapfire/fsr/terminal/spinner` and the spinners of `@snapfire/fsr/terminal/spinners` are TypeScript modules written as `ink-spinner` and `cli-spinners` are, so `<Spinner type="line" />` steps through its frames at the interval the spinners give it. `TextInput` and `UncontrolledTextInput` from `@snapfire/fsr/terminal/text-input` are written as `ink-text-input`'s are, with the cursor drawn in Ink's `inverse` where the package writes chalk's escape codes. `BigText` from `@snapfire/fsr/terminal/big-text` takes `ink-big-text`'s props with `font` the JSON of a cfonts font file the application ships, since FSR ships no font: `import block from "../fonts/block.json"` and `<BigText text="hi" font={block} />`. `getHours()`, the other local getters, `getTimezoneOffset()`, `toLocaleTimeString()`, `toTimeString()` and a `Date` written as text read this machine's time zone, since the machine running the page is the viewer. Without a locale they take the system's from `LC_ALL`, `LC_MESSAGES` or `LANG`, as node does. A Box's `width` and `height` may be a percentage of its parent, `width="50%"`.

An effect or a handler may start a process with `system.spawn` from `@snapfire/fsr/terminal`. The terminal runs it with its output piped. Its listeners step the page as handlers do and may call the component's setters. A local the listeners write keeps its value from one report to the next; each run of the effect gets its own:

```tsx
useEffect(() => {
  let read = "";
  const sub = system.spawn("git", ["log", "--oneline", "-5", branch]);
  sub.stdout.on("data", (chunk: string) => {
    read = read + chunk;
  });
  sub.on("exit", (code) => {
    setOutput(read);
    setCode(code);
  });
  sub.on("error", (error) => setOutput(error.message));
}, [branch]);
```

`stdout` and `stderr` give `data`; the process gives `exit` and `close` with the code and signal. It gives `error` when it cannot start. `sub.stdin.write(text)` writes its standard input and `sub.stdin.end()` closes it. The options read are `cwd`, `env`, `shell` and `stdio: "inherit"`. `fsr migrate` rewrites Node's `spawn` to it.

A page may read the machine it runs on through `file` and `path` from `@snapfire/fsr/host` and `system` and `clipboard` from `@snapfire/fsr/terminal`. `file` has `read`, `write`, `exists`, `list`, `makeDir`, `stat`, which answers `{ isFile, isDirectory, size, mtimeMs, mode }`, `readBytes`, `remove`, `copy`, `move`, `realPath`, `makeTempDir`, `chmod` and `digest`; `path` has `join`, `resolve`, `normalize`, `dirname`, `basename`, `extname`, `relative` and `isAbsolute`; `system` has `env(name)`, `home()`, `platform()`, `tempDir()`, `lineEnd()`, `cwd()`, `which(name)` and `memory()`, the resident set in bytes; `clipboard` has `write(text)` and `read()`. When the terminal lists OSC 52 in its device attributes (Ghostty, Kitty, WezTerm, iTerm2, foot and Windows Terminal among those that take it), `write` puts the text on the clipboard of the terminal the user sits at, which works over SSH. Otherwise `write` and always `read` go through the platform's copy and paste commands. `fsr migrate` rewrites `clipboardy` calls to them. Each runs natively. Ink's `useApp().exit(code)` in a handler ends the session and `fsr dev --terminal` exits with the code. `useStdout().stdout.columns` and `rows` are the terminal's size. `stdout.on("resize", f)` runs `f` when the size changes, `f` a function the effect declares or a `const` arrow in it; `stdout.off("resize", f)` in the effect's cleanup takes it off. A page that imports one of Node's modules or reads `process` is refused; `fsr migrate` rewrites Node's `fs`, `path` and `os` and `process` onto these members. `console.log(message, ...rest)` writes each item of `rest`. `log.info(message, fields)` from `@snapfire/fsr/host`, with `trace`, `debug`, `warn`, `error` and `fatal` beside it, writes a structured `tracing` line under `fsr::app`. `text.frontMatter(source, { delimiters })` reads the YAML block at the top of a text into `{ data, content }` and `text.withFrontMatter(content, data, { delimiters })` writes one; `fsr migrate` rewrites `gray-matter` calls to them and a `pino` or `winston` logger to `log`, the message first and a `child`'s fields merged into each call. `crypto.randomUUID()` and, from `@snapfire/fsr/host`, `crypto.random(n, encoding?)` and `crypto.digest("sha256", encoding, ...parts)` run natively, as members of the `crypto` extension an application's own Rust may register over; `fsr migrate` rewrites Node's `randomUUID` to the platform's `crypto.randomUUID()` and its `randomBytes(n).toString(encoding)` and `createHash` chain to the members. `performance.now()` is the milliseconds since the process started. A `Scope` from `@snapfire/fsr/terminal` in a module `const` scopes a value to a call: `scope.run(value, fn)` holds it while `fn` runs across its awaits, `scope.get()` reads it and `scope.set(value)` holds it from then on; `fsr migrate` rewrites Node's `AsyncLocalStorage` to it. A module-level constant that reads the machine, `const config = JSON.parse(file.read(configPath))`, is evaluated once when the session opens. A file that is missing throws an error whose `code` is `ENOENT` for a `catch` to read, an awaited `file.read` or `file.stat` inside a `try` too; `error instanceof Error` is true for it, as for any thrown `Error`. A function that writes fields of an object it is passed changes the caller's object; a callback of an array method that changes its item is refused, as is an async function that writes a field of its parameter. `fsr migrate` rewrites a callback that only writes fields of its parameter to return the changed object and the function calling it to take what it returns.

A promise runs as JavaScript runs it. `new Promise((resolve, reject) => …)` makes one whose `resolve` and `reject` settle it, `setTimeout(resolve, ms)` among them. `Promise.resolve(value)` and `Promise.reject(error)` make one already settled. An `await`, in an async function called where it is written, runs the rest of the function once the promise settles. A loop whose body awaits, `for (const name of names) { const text = await file.read(name); … }`, runs its passes in turn, a `continue` at the top of the body skipping to the next and a `return` there answering the function; `break` inside it is refused. A module-level `let` keeps what a function writes from one step to the next, as does a module-level `Map` or `Set` a function changes in place. A callback handed to `setTimeout` runs when it is due with the values it read. A component that throws a pending promise under `Suspense` shows the fallback until it settles:

```tsx
let message: string | undefined;
let waiting: Promise<void> | undefined;

const read = () => {
  if (!waiting) {
    waiting = new Promise((resolve) => setTimeout(resolve, 500));
    (async () => {
      await waiting;
      message = "Hello World";
    })();
  }
  if (message === undefined) throw waiting;
  return message;
};

function Message() {
  return <Text>{read()}</Text>;
}

export default function Page() {
  return (
    <Suspense fallback={<Text>Loading...</Text>}>
      <Message />
    </Suspense>
  );
}
```

An async function, one a handler calls where it is written or an `async function` declared in the module, may `await` inside a `try`, whose `catch` runs when the promise rejects and whose `finally` runs once it settles either way; what follows the `try` runs after both. A throw at the end of an async function rejects its promise. An async function that returns a promise settles as that promise does. `useApp().suspendTerminal(fn)` gives up the screen while the promise `fn` returns is pending, so a process spawned with `stdio: "inherit"` can own the terminal. Once the promise settles it takes the screen back and redraws. `system.env(name)` reads the environment:

```tsx
const run = (command: string) =>
  new Promise<void>((resolve, reject) => {
    const child = system.spawn("sh", ["-c", command], { stdio: "inherit" });
    child.on("exit", (code) => (code === 0 ? resolve() : reject(new Error(`exited with ${code}`))));
    child.on("error", reject);
  });

const { suspendTerminal } = useApp();
useInput((input) => {
  if (input !== "e") return;
  void (async () => {
    try {
      await suspendTerminal(async () => {
        await run(system.env("EDITOR") ?? "vi");
      });
      setStatus("back");
    } catch (error) {
      setStatus((error as Error).message);
    }
  })();
});
```

`useCursor().setCursorPosition({ x, y })`, called while rendering, puts the terminal's cursor at that cell from the corner of the page; a render that sets none hides it.

`useBoxMetrics(ref)` reads the layout of the Box that `ref` is on: `width`, `height`, `left`, `top`, `clientWidth`, `clientHeight` and `hasMeasured`, zeros until the first layout. With `overflow="hidden"` a Box cuts its children at its border and `contentOffsetY` scrolls them:

```tsx
const ref = useRef(null);
const content = useRef(null);
const { clientHeight } = useBoxMetrics(ref);
const { height } = useBoxMetrics(content);
const [top, setTop] = useState(0);
useInput((_, key) => {
  if (key.downArrow) setTop((t) => Math.min(Math.max(0, height - clientHeight), t + 1));
});
return (
  <Box ref={ref} height={10} overflow="hidden" contentOffsetY={top} borderStyle="round">
    <Box ref={content} flexDirection="column" flexShrink={0}>{lines}</Box>
  </Box>
);
```

`Transform` runs `transform(line, index)` over each line its children draw and draws what it answers. A line carries its styles as escape codes and is the text's own line, before it wraps to the terminal's width.

`Static` draws its `items` in a column above the rest of the page, each through its function child. Its `style` takes Box props:

```tsx
<Static items={tests} style={{ paddingLeft: 1 }}>
  {(test) => <Text key={test.id} color="green">✔ {test.title}</Text>}
</Static>
```

A change under `app/` lowers the page again and redraws it with its state kept. A page that does not lower, or that renders something other than Ink's elements, shows why in red in place of the page until the next change fixes it.


A root page beside `routes/page.loader.ts` takes what `load` returns as its props, as a web page does. The loader runs once when the terminal opens, with the command line after `--` as `params`: `--name value` and `--name=value` bind `name`, a bare `--flag` binds `"true"` and each positional argument binds its position, `"0"`, `"1"` and on.

```ts
export async function load({ params }: Ctx<"/">) {
  return { name: params.name ?? "world", file: params["0"] };
}
```

A terminal application may hold more than one page. The terminal opens `/`, the root page. A loader moves it to another by returning a redirect:

```ts
export async function load({ params }: Ctx<"/">) {
  if (params.setup === "true") return Response.redirect("/setup?from=start");
  return { ready: true };
}
```

The path is matched as a web request's is, so `routes/setup/page.tsx` answers `/setup` and `routes/items/[id]/page.tsx` answers `/items/7` with `params.id`. The page's own loader runs with the command line as `params`, with the route's values over it. The redirect's query string is its `query`. Module state the first loader left is what the next one starts from. A chain of more than eight redirects is refused, as is a path no page answers. A page moves the session as it runs by calling `navigate(path)` from `@snapfire/fsr/terminal/ink` in a handler or after an `await`. Module state and the store carry over and the component state of the page it left does not.

```sh
fsr dev app --terminal -- --name norm cards.txt
```
`measureElement` is not supported yet. The [counter example](../examples/counter_terminal_ts/README.md) is a complete one.

## Rendering a Route with Tera

A route directory may hold `page.tera` instead of `page.tsx` and a layout directory `layout.tera` instead of `layout.tsx`. The walk finds either; a directory holding both is refused naming the two files. A template is rendered by the stock host from the file itself, so nothing is lowered, bundled or typechecked for it; the loader beside it is lowered exactly as beside a `page.tsx` and what it returns is the template's context.

```
routes/
  layout.tera          {{ slot(name="content") }} where the page goes
  layout.loader.ts     its data, reachable in the layout's context
  page.tera            /
  page.loader.ts
  notice/[id]/
    page.tera          /notice/{id}
    page.loader.ts     load({ params }), paths for the prerender
templates/
  nav.tera             a partial, included by its path under the app
```

```tera
{% include "templates/nav.tera" %}
<h1>{{ notice.title }}</h1>
{{ island(module="src/ui/Comments.tsx#default", props=dict(id=notice.id), when="visible") }}
```

`fsr serve` reads every `.tera` under the app at boot, outside `vendor/`, `dist/`, `generated/`, `node_modules/`, `tests/` and `types/`, names each by its path and refuses to start when a plan names a template the tree does not hold. `fsr bundle` places the same files in the deploy tree. An `island(` whose `module` is a string literal is bundled and registered from the literal, the way a `<Island>` in TSX is; a `module` the build cannot read is refused with the line. `actions.ts` beside a `page.tera` lowers unchanged and the template posts to the action's URL. `fsr test` tests such a route over HTTP, since there is no component to render; `fsr dev` rebuilds on a template edit like any other file under the app. A `page.<slot>.tsx` variant under a `layout.tera` is refused, since the build cannot read which slots a template places.

The feature is `tera`, on by default in the CLI and off in the host crate, so an application embedding the host as a library takes it when it wants it and a Rust project that registers its own `TeraEvaluator` through `HostBuilder::evaluator` keeps it: the stock evaluator steps aside when one already answers `.tera`. The `noticeboard_tera` example is this chapter as an application.

## Writing Pages in MDX

With the `mdx` feature, on by default, a route directory may hold `page.mdx` or `page.md` in place of `page.tsx`. The file is turned into TSX and lowered like any page; the loader beside it runs first and its data is `props`. `export const meta` in the file, a plain object, is the route's meta:

```mdx
import { Card } from "@src/ui/Card";

export const meta = { title: "Install · Handbook" };

# Install

<Card tone="ok">There are {props.steps.length} steps.</Card>
```

An fsr built without the feature refuses the page naming the feature, `BuildError::MdxFeature`. A loader and the page both exporting `meta` is `BuildError::MetaTwice`. `fsr use app mdx` writes a starter `mdx-components.tsx` and, with `mdx-highlight`, `styles/code.css`.

### Importing a file and picking one by its data

```tsx
import Post, { meta, toc } from "../content/first.mdx";

export default async function PostPage({ post }: PostSlugProps) {
  const { default: Body, meta } = await import(`../../../content/posts/${post.file}`);
  return <Body components={{ a: Link }} />;
}
```

A template `import()` with one substitution is expanded at build into the files under the directory it names, subdirectories included, each chosen by its path there. `<Body />` renders the one the key names. An `async` page is accepted when everything it awaits is such an import. `components` replaces markdown's elements for that placement; each value is a component the page declares or imports, a placement such as `Link` among them.

### Listing a collection

```toml
[mdx.collections]
posts = "content/posts"
```

```ts
import { posts } from "@generated/content";

export const paths = () => posts.map((post) => ({ slug: post.slug }));
```

`generated/content.ts` holds one `{ slug, file, meta, toc, excerpt }`, `excerpt` the first paragraph as plain text or `null`, per `.mdx` or `.md` file under the directory, subdirectories included, by path: `file` is the path there and `slug` that path without its extension. `generated/mdx.d.ts` declares `*.mdx` and `*.md` for the type checker.

### Mapping markdown's elements

```tsx
// app/mdx-components.tsx
export function useMDXComponents(components?: MDXComponents): MDXComponents {
  return { h2: Heading, wrapper: ({ children }) => <div className="prose">{children}</div>, ...components };
}
```

The build reads the returned object: each entry is a component's name or a component written in place. A file's own `export default` is its layout, in place of `wrapper`.

### Configuring MDX

```toml
[mdx]
gfm = true
heading_ids = true
frontmatter = false
highlight = true
```

`frontmatter = true` needs `mdx-frontmatter` and `highlight = true` needs `mdx-highlight`; either without its feature is `BuildError::MdxFeature`. Highlighted code is classed spans, kept out of `generated/tailwind.classes`. Each file's browser copy is written to `.fsr/bundle/`, which snapfirec compiles when an island imports the file. A raw HTML block in a `.md` file is a `warning` row in the report.

## Serving Locales

A `[locales]` section in `config/fsr.common.toml` names the locales, spelled as the application wants to read them and the default, which serves unprefixed. Every other locale serves under its tag: `/fr-FR/about` is `/about` in French, the prefix matched in any case or separator and stripped before the route matches. A request without a prefix follows the cookie, then `Accept-Language`, then the default; `remember = true` writes the cookie when a prefix chose the locale, so an unprefixed link from a French page stays French. The default may be prefixed too, `/en-US/about`, which renders `/about` with a canonical link pointing at it.

```toml
[locales]
supported = ["en-US", "fr-FR"]
default = "en-US"
remember = true
```

The same list is what the server formats in. `fsr build` cuts the locale data to it and writes `generated/locale.data`, about 0.9 MB for one locale, which the host reads at boot. A host refuses to start without the file or with one cut for another list, so build again after changing `[locales]`:

```toml
[locales]
supported = ["en-US", "fr-FR"]
formats = ["de"]              # formatted in, never a path prefix
unlisted = "error"            # "fallback" when absent
dictionaries = true           # keeps Intl.Segmenter's word dictionaries; the build adds them itself when a body splits words
```

A formatter given a tag takes the longest listed tag the tag is or shortens to: with `en` listed, `en-AU` formats as `en`. A tag no listed locale covers formats in the default locale under `unlisted = "fallback"`, where the browser, which has every locale, writes it in the tag's own. The build names each such tag it finds written in the code:

```
warning   `de` is named in the code and is not in [locales] (en-US, fr-FR); the server formats it as en-US and a browser as de
```

Under `unlisted = "error"` the build stops at one written in the code and one computed at run time throws a `RangeError`. `fsr test` formats from every locale's data, since a spec stands in for a browser.

A loader, an action, a handler and the middleware read `ctx.locale`. A component reads `useLocale()` from `@snapfire/fsr/client/react`, which the build lowers, so the server renders the same value the browser hydrates against. An action runs in the locale of the document that called it. A link is served exactly as written; nothing prefixes a URL the application did not write.

```ts
export async function load({ locale, services }: Ctx) {
  return { copy: await services.content.page({ slug: "about", locale }) };
}
```

```tsx
export default function Help() {
  const locale = useLocale();
  return locale === "fr-FR" ? <h1>Comment ça marche</h1> : <h1>How this works</h1>;
}
```

The shell writes `<html lang="fr-FR" data-sf-locale="fr-FR">`. Every segment key outside the default locale carries `@fr-FR`, so a switch re-renders every segment and swaps the ones whose output moved. A body test names the locale with `ctx({ locale: "fr-FR" })`; a page spec loads a prefixed path, `load("/fr-FR/help")`. Without the section every request is `en`.

## Prerendering

`fsr prerender app` warms every loader that reads nothing of the request and renders every route that does the same once per locale, into `--out`, else `server.prerender` from the configuration, else `dist/prerender` under the app. The default locale lands at the top and every other under its tag, `fr-FR/about/index.html`. It prints what it wrote, `prerender.build` among it, the hash of the build it rendered from. A production host serves those files from then on and a host of a different build ignores them; the boot report's `prerender` rows say which routes qualify and whether the directory is this build's. Under `fsr dev` and `fsr serve` in development every page renders live; add `?__prerendered` to a URL to see the page as a prerender would write it, with no run needed first.

```sh
fsr prerender app
fsr prerender app --out build/static
```

A route qualifies when every loader on its tree is lowered and reads no `query`, `session`, `input` or `now` and its pattern has no parameter or has one that the page loader's `paths` enumerates. Reading `locale` keeps it qualified, since the render per locale answers it. Reading `params` keeps it qualified too: a route with `paths` renders once per set and a route without one is out on its pattern alone. A Rust source disqualifies its route and so does a page or layout on it reading its `csrf_token` prop. Reading `identity` in a loader or as a page's prop keeps the route qualified for anonymous visitors. So does calling a client whose `bearer` is set. The report says `for anonymous visitors`, the file serves everyone with no identity and a signed-in visitor is rendered live. An editor previewing unpublished content is that: signed in, with the loader's call carrying their token.

A blog is the shape this is for. Its index and its tag list have no parameter and prerender as they are. Its post page under `routes/blog/[slug]/` exports `paths` beside `load`, so the command renders `/blog/{slug}` at each slug the export returns and the report says so:

```
prerender /blog                  dist/prerender
          /blog/tags             dist/prerender
          /blog/{slug}           dist/prerender per paths
```

Every file the command wrote is listed in `prerendered.json` beside the documents and the next run removes those before it writes, so a post dropped from `paths` is not served from its old file. A file the command did not write is left where it is.

The same pass also warms loads, which is what an application with no qualifying route gets out of it. One layout reading the session makes every route under it dynamic however fixed the pages are, so the command applies the test per loader as well: a loader reading nothing of the request is run once per locale and written to `loads.json` beside the documents, whatever its route does. The report lists those under `warm`, the host reads the file at boot and a request that reaches such a loader takes its data instead of calling the backend. Reading `path` disqualifies a loader here though not a route, since a layout's loader answers every route beneath it; reading `identity` warms the anonymous case alone. A request never adds to the file, so rerunning the command is what refreshes it.

The render gets the same treatment one level down. A page under that session-reading layout that itself reads nothing is listed under `render` in the report; the command renders it once per locale after the documents and writes `renders.json` beside `loads.json`. At boot the host reads it into the render memo, so a request for the page evaluates the layout and splices the page in from the build. Like the loads, the entries live until the next `prerender`: a component changed under a listed page is served as the build rendered it until the command runs again.

## Hoisting Render-Path Calls

A call in a component's render path runs twice: in Rust for the markup and in React at hydration, which must reproduce the markup byte for byte. When the call's inputs are props only, the build has the server do the work once. The plan marks the call, the renderer records its value, the island's props carry the table under `$h` and the bundle's copy of the module reads it:

```tsx
export function ProductCard({ product }: { product: Product }) { const __sfh = __sfUseHoisted("src/ui/ProductCard.tsx#ProductCard");
  const off = __sfh.r(0, () => (percentOff(product.price_cents, product.list_price_cents)));
  ...
  <span className="price">{__sfh.r(3, () => (money(product.price_cents)))}</span>
```

That copy lives in `.fsr/bundle/` and snapfirec reads it in place of the source at the same path; the source itself, the editor and `fsr check` never see it. A read that finds no value, because the server did not evaluate that branch or the value changed with browser state, calls the original. Inputs are props only when nothing in the call reaches one of three things: a `useState`, `useStore` or `useRef` binding; a value computed from one; a store key. a call inside a lambda or under another hoisted call stays as written.

A whole subtree goes the same way when everything in it is props only; no element in it carries a handler, a `ref` or a spread; it holds no island and no slot; and every component it renders is pure, with no state and nothing bound. The server records the element's inner markup and the browser hands it to React as the element's inner HTML, so React neither renders nor hydrates anything inside it:

```tsx
{__sfh.c(2, (__sfHtml) => <ul className="list" dangerouslySetInnerHTML={__sfHtml} />, () => (<ul className="list">
  {items.map((it) => <li key={it.id}><Price cents={it.price} /></li>)}
</ul>))}
```

Only the outermost static subtree is taken and only one that does something: a run of literal markup is left to React, which costs nothing for it. A miss renders the original JSX, which is also what a remount does when the table has no entry. `fsr build --verbose` says what was hoisted:

```
hoisted   src/ui/ProductCard.tsx#ProductCard 5 values, 5 subtrees
          src/ui/Stars.tsx#Stars             1 value, 1 subtree
          routes/page.tsx#default            1 subtree, 2 islands
```

A row also counts the islands the component places, its keyed placements, its `useId` calls and the values only the browser knows, each of which the bundle's copy reads or wraps.

## Deferring an Element's Definition

A custom element has no mount: the browser upgrades it wherever its markup is, the moment `customElements.define` runs. So an element's island timing is about its definition, which is what `<Island define>` schedules:

```tsx
<Island when="visible" define="@src/elements/time-ago.ts">
  <ul>
    {loans.map((loan) => (
      <li key={loan.tool}>
        <time-ago datetime={loan.back}>back {loan.back}</time-ago>
      </li>
    ))}
  </ul>
</Island>
```

The child is an element rather than a component and the server writes its markup inside the marker, so the page is whole before any script runs. The build registers the module `define` names with `defineMounter`, whose mount does nothing; the plan carries a `define-island` form:

```text
(define-island src/elements/time-ago.ts#default 5 "visible" ...)
```

Two rules: `mode` is refused, since nothing is mounted to round-trip; and the module must be a module, so give a definition file an `export` or the dynamic import has nothing to resolve. Without `define` an element's definition runs when the entry module does, which is what a masthead's wants.

## Writing an Element's Shadow Template

A custom element's shadow root can live beside its class instead of in every page that places it. `elements/<tag>.tsx` default-exports the template, whose props are the element's attributes:

```tsx
export default function LoanPlanner({ days, max, disabled }: { days: number; max: number; disabled?: boolean }) {
  return (
    <label>
      {disabled ? "Borrowed for" : "Borrow for"}
      <input type="range" name="days" min="1" max={`${max}`} value={`${days}`} disabled={disabled} />
    </label>
  );
}
```

A page places the tag and nothing else:

```tsx
<loan-planner days={days} max={tool.days} disabled={reserved} />
```

The server writes the template inside the element as a declarative shadow root, so the parser attaches it before any script runs:

```html
<loan-planner days="7" max="14"><template shadowrootmode="open"><label>Borrow for<input type="range" name="days" min="1" max="14" value="7"/></label></template></loan-planner>
```

The template is markup. State or a handler stops the build, since the element's class owns its behaviour. An array or an object the page passes reaches the template as a prop and is never written on the host. In the browser the class takes the root with `shadowOf(this)` from `@snapfire/fsr/client/elements`, which also attaches it from the `<template>` when the markup came through `innerHTML`, an htmx swap among it.

The root is open unless the template declares its own. A template does that by returning a `<template>` carrying the attributes the parser reads:

```tsx
export default function LoanPlanner({ days, max, disabled }: { days: number; max: number; disabled?: boolean }) {
  return (
    <template shadowrootmode="closed" shadowrootdelegatesfocus>
      <label>
        {disabled ? "Borrowed for" : "Borrow for"}
        <input type="range" name="days" min="1" max={`${max}`} value={`${days}`} disabled={disabled} />
      </label>
    </template>
  );
}
```

The build takes that `<template>` as the shadow root and the server writes it in place of the open one:

```html
<loan-planner days="7" max="14"><template shadowrootmode="closed" shadowrootdelegatesfocus><label>Borrow for<input type="range" name="days" min="1" max="14" value="7"/></label></template></loan-planner>
```

`shadowrootmode` is `open` or `closed` written out. `shadowrootdelegatesfocus`, `shadowrootclonable` and `shadowrootserializable` are the options. Any other attribute on the root template stops the build, since the parser drops the template element once it becomes the root. A mode from an expression stops it too, as does a root template beside other nodes or in a branch.

A closed root is not on `this.shadowRoot`. The class reaches it through its `ElementInternals`, so it calls `attachInternals()` and passes the result as `shadowOf(this, internals)`. Without them `shadowOf` cannot tell a closed root from none and returns `null`.

The build types each template's tag in `generated/elements.d.ts`, so a page that places it is checked against the template's props. A missing prop or one of the wrong type fails the typecheck. An attribute the template does not take passes, since the element's class may read it. For an application with React in its import map the file augments React's intrinsic elements:

```ts
declare module "react" {
  namespace JSX {
    interface IntrinsicElements {
      [custom: `${string}-${string}`]: Omit<Host, Taken> & Loose;
      "loan-planner": Placed<typeof Template0>;
    }
  }
}
```

`Placed` is the template's props over the attributes every HTML element takes. The pattern entry lets a hyphenated tag with no template through with those attributes and any others. `Taken` is every prop name some template declares, so a template may give `title` or `hidden` a type of its own. On a tag with no template an attribute named in `Taken` takes any value. Without React the file fills the dialect's `ElementTemplates` instead, where a template's tag takes the arrays and objects its props name. A tag with no template still refuses them.

## Placing an Island in Server Mode

An island can run with no JavaScript half at all: its events round-trip to the server, Rust runs the handler and renders the component again and the browser patches the markup in place. The component is written as React; the placement chooses the mode:

```tsx
<Island when="visible" mode="server">
  <OrderHelp orderId={order.id} />
</Island>
```

The build lowers the component's handlers into the plan beside its state. A handler is `const`s, calls to state setters, `setOpen(!open)`, `setN((prev) => prev - 1)` or `setQty(Number(e.target.value))`, calls to actions, a named handler by name or called and `if` with `else` around any of those, a bare `return` inside a branch included, with `e.preventDefault()` allowed and dropped. A key set inside a branch keeps its value where the branch did not run and an action called inside one is dispatched only when it did. Anything else in a handler, a loop, a call the build cannot follow, is refused with the line when the component is placed in server mode; in browser mode it is simply the browser's. A component inside the island may hold state and handlers of its own. Each instance is addressed by its place in the island's markup, `c1` for a placement or `0.c2` for one inside a `.map`, so its state rides in the island's state under `<address>/<name>` and its handlers bind as `<address>/<index>`; a click inside it round-trips through the island and patches the island's markup. An instance the render stops placing, one inside a branch that closed, starts afresh when it returns, as it would under React. The host answers `POST /_sf/island/<module>` with the state after the handler and the markup rendered from it; `fsr build --verbose` lists what runs this way:

```
islands   src/ui/OrderHelp.tsx#OrderHelp     server      1 handler
```

`fsr test` steps such an island through the same function the host uses, so a spec that loads the page and clicks sees the patched markup.

## Calling the Standard Library

Code formats, compares and counts with the platform's own globals `Intl`, `Date` and `crypto`. It imports nothing for them. The build reads each call it knows and answers it on the server with Rust that is checked against what Chrome writes for the same call, so the server's text and the browser's agree. A call the build cannot read leaves its component to render in the browser, where the platform runs it. A loader or an action has no browser to hand it to, so there the call is refused with the option named.

```tsx
export function Stars({ reviews }: { reviews: bigint | number }) {
  return <span className="stars-reviews">({new Intl.NumberFormat().format(Number(reviews))})</span>;
}
```

A formatter, `toLocaleString`, `toLocaleDateString`, `toLocaleTimeString` or `localeCompare` written without a locale formats under the page's locale on both sides. The server formats under the request's locale. In the browser, the compiler gives the call `localeTag()` from `@snapfire/fsr/client/intl`, the document's locale, in place of the browser's own language, which the path prefix, the locale cookie or the app's `[locales]` can make differ. A locale written in the code formats the same everywhere.

`Intl.NumberFormat` reads `style` (`decimal`, `percent` or `currency` with `currency` and `currencyDisplay`), the fraction digits, `minimumIntegerDigits`, `useGrouping` and `signDisplay`. `Intl.DateTimeFormat` reads `dateStyle`, `timeStyle`, the fields `weekday`, `era`, `year`, `month`, `day`, `hour`, `minute`, `second` and `fractionalSecondDigits`, `timeZoneName` (`short`, `long`, `shortOffset` or `longOffset`), `hour12`, `hourCycle` (`h11`, `h12` or `h23`) and `timeZone`. It formats in the pattern V8 resolves the options to. A time of day needs a `timeZone` written, `"UTC"` or an IANA zone, since without one the browser formats in the viewer's zone. `Intl.PluralRules` reads `type`, `Intl.Collator` reads `sensitivity` and `numeric`, `Intl.RelativeTimeFormat` reads `numeric` and `style` and `Intl.ListFormat` reads `type` and `style`. An option outside those names itself in the refusal:

```
routes/a/page.loader.ts:2:20: the `Intl.NumberFormat` option `notation`; `style`, `minimumFractionDigits`, `maximumFractionDigits`, `minimumIntegerDigits`, `useGrouping` and `signDisplay` are read
```

What the platform has no form for comes from one of two roots and the path says where the code runs. `@snapfire/fsr/client` has what a server render and the browser both run, so a page, a component or an island imports from it. `@snapfire/fsr/host` has those members and the ones a host alone runs, so a loader, an action, a route handler, middleware or a terminal page imports from it. Each module also has a path of its own, `@snapfire/fsr/client/text` or `@snapfire/fsr/host/file`:

```ts
import { crypto, id } from "@snapfire/fsr/host";

export async function load({ params, services }: Ctx<"/order/{id}">) {
  const order = await services.shopping.getOrder({ id: BigInt(params.id) });
  const placed = new Intl.DateTimeFormat("en-GB", { dateStyle: "long", timeZone: "UTC" }).format(new Date(order.placed_at));
  return { order, placed, receipt: crypto.hash(`${order.id}:${order.total_cents}`), token: id.new(), at: Date.now() };
}
```

The table is written from the build's own list, so it holds what the build reads:

<!-- fsr:reference -->
| Write | Import | Runs in |
| --- | --- | --- |
| `new Intl.NumberFormat(locale, options).format(n)` | none | a server render, the browser and every host body |
| `new Intl.NumberFormat(locale, { style: "currency", currency }).format(n)` | none | a server render, the browser and every host body |
| `new Intl.DateTimeFormat(locale, options).format(when)` | none | a server render, the browser and every host body |
| `new Intl.PluralRules(locale, options).select(n)` | none | a server render, the browser and every host body |
| `new Intl.ListFormat(locale, options).format(items)` | none | a server render, the browser and every host body |
| `new Intl.Collator(locale, options).compare(a, b)` | none | a server render, the browser and every host body |
| `new Intl.RelativeTimeFormat(locale, options).format(value, unit)` | none | a server render, the browser and every host body |
| `Date.now()` | none | every host body; in a component the browser fills it in |
| `performance.now()` | none | every host body; in a component the browser fills it in |
| `crypto.randomUUID()` | none | every host body; in a component the browser fills it in |
| `btoa(text)` | none | a server render, the browser and every host body |
| `atob(text)` | none | a server render, the browser and every host body |
| `new TextEncoder().encode(text)` | none | a server render, the browser and every host body |
| `new TextDecoder().decode(bytes)` | none | a server render, the browser and every host body |
| `new Date(ms).toLocaleTimeString(locale)` | none | every host body; in a component the browser fills it in |
| `new Date(ms).toLocaleDateString(locale) and toLocaleString(locale) with no options` | none | every host body; in a component the browser fills it in |
| `new Date(ms).toLocaleString(locale, { timeZone }) and its date and time forms` | none | a server render, the browser and every host body |
| `formatter.formatToParts(date) of an Intl.DateTimeFormat given only a timeZone` | none | a server render, the browser and every host body |
| `formatter.formatToParts(items) of an Intl.ListFormat` | none | a server render, the browser and every host body |
| `formatter.formatToParts(value, unit) of an Intl.RelativeTimeFormat` | none | a server render, the browser and every host body |
| `new Date(ms).toTimeString()` | none | every host body; in a component the browser fills it in |
| `new Date(ms).toString(), String(date) and a date in a template` | none | every host body; in a component the browser fills it in |
| `text.toLocaleUpperCase(locale), in a component the page's locale when none is given` | none | a server render, the browser and every host body |
| `text.toLocaleLowerCase(locale), in a component the page's locale when none is given` | none | a server render, the browser and every host body |
| `text.toLocaleUpperCase() and text.toLocaleLowerCase() with no locale in a body, under the system's` | none | every host body |
| `a `timeZone` named in `Intl.DateTimeFormat` options` | none | a server render, the browser and every host body |
| `Intl.DateTimeFormat().resolvedOptions().timeZone` | none | every host body; in a component the browser fills it in |
| `formatter.formatToParts(date) of an Intl.DateTimeFormat` | none | a server render, the browser and every host body |
| `formatter.formatToParts(n) of an Intl.NumberFormat` | none | a server render, the browser and every host body |
| `new Intl.Locale(tag), its maximize, minimize, getCalendars, getHourCycles, getNumberingSystems, getTextInfo, getTimeZones and getWeekInfo and Intl.getCanonicalLocales` | none | a server render, the browser and every host body |
| `Intl.supportedValuesOf(key)` | none | a server render, the browser and every host body |
| `new Intl.DurationFormat(locale, options).format(duration)` | none | a server render, the browser and every host body |
| `new Intl.DisplayNames(locale, options).of(code)` | none | a server render, the browser and every host body |
| `bytes.toBase64(options) of a Uint8Array` | none | a server render, the browser and every host body |
| `bytes.toHex() of a Uint8Array` | none | a server render, the browser and every host body |
| `Uint8Array.fromBase64(text, options)` | none | a server render, the browser and every host body |
| `Uint8Array.fromHex(text)` | none | a server render, the browser and every host body |
| `formatter.resolvedOptions() of each Intl formatter` | none | a server render, the browser and every host body |
| `Intl.<formatter>.supportedLocalesOf(locales)` | none | a server render, the browser and every host body |
| `new Temporal.<type>(...args)` | none | a server render, the browser and every host body |
| `Temporal.<type>.from(...) and Temporal.<type>.compare(a, b)` | none | a server render, the browser and every host body |
| `value.<field> of a Temporal value` | none | a server render, the browser and every host body |
| `value.<method>(...) of a Temporal value` | none | a server render, the browser and every host body |
| `Temporal.Now.<method>(...)` | none | every host body; in a component the browser fills it in |
| `taint(value, why)` | none | every host body |
| `env(name, options?)` | none | every host body |
| `(await response.json()) as T` | none | every host body; in a component the browser fills it in |
| `n.toLocaleString(locale, options)` | none | a server render, the browser and every host body |
| `when.toLocaleDateString(locale, options)` | none | a server render, the browser and every host body |
| `a.localeCompare(b, locale, options)` | none | a server render, the browser and every host body |
| `new Date()` | none | every host body; in a component the browser fills it in |
| `new URL(href, base)` | none | a server render, the browser and every host body |
| `new URLSearchParams(query)` | none | a server render, the browser and every host body |
| `structuredClone(value)` | none | a server render, the browser and every host body |
| `new Intl.Segmenter(locale, { granularity: "grapheme" }).segment(text)` | none | a terminal program |
| `intl.localeTag` | `@snapfire/fsr/client/intl`, `@snapfire/fsr/host/intl` | a server render, the browser and every host body |
| `text.slug` | `@snapfire/fsr/client/text`, `@snapfire/fsr/host/text` | a server render, the browser and every host body |
| `text.truncate` | `@snapfire/fsr/client/text`, `@snapfire/fsr/host/text` | a server render, the browser and every host body |
| `time.format` | `@snapfire/fsr/client/time`, `@snapfire/fsr/host/time` | a server render, the browser and every host body |
| `time.add` | `@snapfire/fsr/client/time`, `@snapfire/fsr/host/time` | a server render, the browser and every host body |
| `time.diff` | `@snapfire/fsr/client/time`, `@snapfire/fsr/host/time` | a server render, the browser and every host body |
| `time.parse` | `@snapfire/fsr/client/time`, `@snapfire/fsr/host/time` | a server render, the browser and every host body |
| `crypto.hash` | `@snapfire/fsr/client/crypto`, `@snapfire/fsr/host/crypto` | a server render, the browser and every host body |
| `crypto.verify` | `@snapfire/fsr/client/crypto`, `@snapfire/fsr/host/crypto` | a server render, the browser and every host body |
| `crypto.digest` | `@snapfire/fsr/client/crypto`, `@snapfire/fsr/host/crypto` | a server render, the browser and every host body |
| `i18n.t` | `@snapfire/fsr/client/i18n`, `@snapfire/fsr/host/i18n` | a server render, the browser and every host body |
| `i18n.rich` | `@snapfire/fsr/client/i18n`, `@snapfire/fsr/host/i18n` | a server render, the browser and every host body |
| `path.join` | `@snapfire/fsr/client/path`, `@snapfire/fsr/host/path` | a server render, the browser and every host body |
| `path.normalize` | `@snapfire/fsr/client/path`, `@snapfire/fsr/host/path` | a server render, the browser and every host body |
| `path.dirname` | `@snapfire/fsr/client/path`, `@snapfire/fsr/host/path` | a server render, the browser and every host body |
| `path.basename` | `@snapfire/fsr/client/path`, `@snapfire/fsr/host/path` | a server render, the browser and every host body |
| `path.extname` | `@snapfire/fsr/client/path`, `@snapfire/fsr/host/path` | a server render, the browser and every host body |
| `path.isAbsolute` | `@snapfire/fsr/client/path`, `@snapfire/fsr/host/path` | a server render, the browser and every host body |
| `deep.equal` | `@snapfire/fsr/client/deep`, `@snapfire/fsr/host/deep` | a server render, the browser and every host body |
| `log.trace` | `@snapfire/fsr/client/log`, `@snapfire/fsr/host/log` | a server render, the browser and every host body |
| `log.debug` | `@snapfire/fsr/client/log`, `@snapfire/fsr/host/log` | a server render, the browser and every host body |
| `log.info` | `@snapfire/fsr/client/log`, `@snapfire/fsr/host/log` | a server render, the browser and every host body |
| `log.warn` | `@snapfire/fsr/client/log`, `@snapfire/fsr/host/log` | a server render, the browser and every host body |
| `log.error` | `@snapfire/fsr/client/log`, `@snapfire/fsr/host/log` | a server render, the browser and every host body |
| `log.fatal` | `@snapfire/fsr/client/log`, `@snapfire/fsr/host/log` | a server render, the browser and every host body |
| `text.frontMatter` | `@snapfire/fsr/host/text` | every host body |
| `text.withFrontMatter` | `@snapfire/fsr/host/text` | every host body |
| `time.localOffset` | `@snapfire/fsr/host/time` | every host body |
| `crypto.random` | `@snapfire/fsr/host/crypto` | every host body |
| `id.new` | `@snapfire/fsr/host/id` | every host body |
| `path.resolve` | `@snapfire/fsr/host/path` | every host body |
| `path.relative` | `@snapfire/fsr/host/path` | every host body |
| `file.read` | `@snapfire/fsr/host/file` | every host body |
| `file.write` | `@snapfire/fsr/host/file` | every host body |
| `file.exists` | `@snapfire/fsr/host/file` | every host body |
| `file.list` | `@snapfire/fsr/host/file` | every host body |
| `file.makeDir` | `@snapfire/fsr/host/file` | every host body |
| `file.stat` | `@snapfire/fsr/host/file` | every host body |
| `file.readBytes` | `@snapfire/fsr/host/file` | every host body |
| `file.remove` | `@snapfire/fsr/host/file` | every host body |
| `file.chmod` | `@snapfire/fsr/host/file` | every host body |
| `file.digest` | `@snapfire/fsr/host/file` | every host body |
| `file.copy` | `@snapfire/fsr/host/file` | every host body |
| `file.move` | `@snapfire/fsr/host/file` | every host body |
| `file.realPath` | `@snapfire/fsr/host/file` | every host body |
| `file.makeTempDir` | `@snapfire/fsr/host/file` | every host body |
| `content.collection` | `@snapfire/fsr/host/content` | every host body |
| `content.installable` | `@snapfire/fsr/host/content` | every host body |
| `system.env` | `@snapfire/fsr/terminal/system` | a terminal program |
| `system.home` | `@snapfire/fsr/terminal/system` | a terminal program |
| `system.platform` | `@snapfire/fsr/terminal/system` | a terminal program |
| `system.tempDir` | `@snapfire/fsr/terminal/system` | a terminal program |
| `system.lineEnd` | `@snapfire/fsr/terminal/system` | a terminal program |
| `system.cwd` | `@snapfire/fsr/terminal/system` | a terminal program |
| `system.argv` | `@snapfire/fsr/terminal/system` | a terminal program |
| `system.memory` | `@snapfire/fsr/terminal/system` | a terminal program |
| `system.which` | `@snapfire/fsr/terminal/system` | a terminal program |
| `system.spawn` | `@snapfire/fsr/terminal/system` | a terminal program |
| `clipboard.write` | `@snapfire/fsr/terminal/clipboard` | a terminal program |
| `clipboard.read` | `@snapfire/fsr/terminal/clipboard` | a terminal program |
| `ms` | `@snapfire/fsr/terminal` | a terminal program |
| `stripAnsi` | `@snapfire/fsr/terminal` | a terminal program |
| `stringWidth` | `@snapfire/fsr/terminal` | a terminal program |
| `wrapAnsi` | `@snapfire/fsr/terminal` | a terminal program |
| `terminalLink` | `@snapfire/fsr/terminal` | a terminal program |
| `styleAnsi` | `@snapfire/fsr/terminal` | a terminal program |
| `ansiStyle` | `@snapfire/fsr/terminal` | a terminal program |
| `gradient` | `@snapfire/fsr/terminal` | a terminal program |
| `bigText` | `@snapfire/fsr/terminal` | a terminal program |
<!-- /fsr:reference -->

A component that asks `@snapfire/fsr/client` for a host member is refused with where it is. A component that imports `@snapfire/fsr/host` is refused too, since the browser would run it:

```
routes/page.tsx:3:14: `id.new` from `@snapfire/fsr/host` in code the browser also runs: it runs only in a host. Read it in the route's loader `page.loader.ts` and pass it to the page as a prop
```

A member the platform has a form for is not imported; asking for one names the form:

```
routes/a/page.loader.ts:3:19: `intl.number` is not imported: write `new Intl.NumberFormat(locale, options).format(n)`, which needs no import
```

`t(key, args?)` is the message under `key` for the document's locale, read from `locales/<tag>.yaml` beside the app. A message is ICU MessageFormat, so `{name}` is filled from `args` and a plural takes its case from the number it names:

```tsx
import { t } from "@snapfire/fsr/client";

export default function Help({ watching }: { watching: number }) {
  return <h1 title={t("agents.watching", { count: watching })}>{t("help.title")}</h1>;
}
```

The build lowers each call to the plan and Rust answers it from ICU4X or from the catalog for `t`; the bundle's copy calls `Intl` or reads the table the document carried. A call whose inputs are props only is hoisted like a helper call, so the browser reads the server's value and calls nothing. Under `fsr test` the engine's `Intl`, `toLocaleString`, `toLocaleDateString` and `localeCompare` answer through the same Rust, so a spec sees the server's text.

`file` resolves a relative path against the application and reaches only the directories `[files] roots` names in `config/fsr.common.toml`; a path outside them is refused with the key named. A terminal program has no roots and resolves against its working directory:

```toml
[files]
roots = ["content", "data"]
```

`fetch(url, init)` is a call to the host's built-in `fetch` service, which reaches only the origins `[fetch] origins` names; any other origin is refused before the request is sent. An answer's `json()` read as a type imported from `schemas/`, `(await response.json()) as Item` or `const item: Item = await response.json()`, is held against that type and an answer that is not one fails with `502`. A field the type does not name is dropped. A JSON Schema file `schemas/<name>.schema.json` declares types too, which the build writes to `generated/schemas.d.ts` for a body to import from `@generated/schemas`. An answer read as one is also held against the limits the schema writes, such as `minLength`, `pattern`, `format` and `minimum`. A terminal program may fetch any origin:

```toml
[fetch]
origins = ["https://api.example.com"]
```

## Writing an Extension

`ext/` beside `routes/` holds the application's own extensions, reached as `@ext/<name>` from anywhere under the app. A module there is written in the same subset as any helper and every export must lower: a helper the server cannot run is not an extension, so a `new Date()` in one stops the build naming the line instead of dropping a page to the browser.

```ts
// ext/labels.ts
export function count(n: number, noun: string): string {
  return `${new Intl.NumberFormat().format(n)} ${noun}${new Intl.PluralRules().select(n) === "one" ? "" : "s"}`;
}
```

A native pair is a function with a Rust half. Its browser half is declared in an `ext/` module with `native` and the host registers the Rust half under the same name:

```ts
// ext/fleet.ts
import { native } from "@snapfire/fsr";

export const queueLabel = native("fleet.queueLabel", (depth: number) => (depth === 0 ? "idle" : depth === 1 ? "1 queued" : `${depth} queued`));
export const token = native<() => string>("fleet.token");
```

```rust
let host = Host::from(env!("CARGO_MANIFEST_DIR"))?
  .extension("fleet.queueLabel", Reach::Render, |_, args| Ok(Value::Str(queue_label(number(args)?))))
  .extension("fleet.token", Reach::Body, |_, _| Ok(Value::Str(mint())))
  .build()?;
```

With a function the pair is `render` and that function is what the browser runs; without one it is `body`, callable from a body or a handler and refused on a render path. The name must be a string literal. A plan that calls a name nothing registers refuses to build, so a missing half is found at boot. `fsr build --verbose` lists every export:

```
extensions ext/labels.ts#count      lowered
          ext/fleet.ts#queueLabel  native render
          ext/fleet.ts#token       native body
```

`fsr test` cannot run the application's Rust, so it answers a pair from its browser half, which the declaration registered; a `body` pair needs a stand-in a spec installs with the same call, `native("fleet.token", () => "t")`, before loading the page. A spec therefore never checks that the two halves agree; that is the Rust suite's test.

## Reading the Report

Eleven sections, each row naming what was found and where it came from. Without `--verbose` the report prints only what renders or runs in the browser and what needs attention: the `rendered` rows that say `client` or `foreign` with their causes, `plugins`, `kept`, `browser`, `csp`, `embed` rows for placeholders with no local still, the warnings and a site's import map entries the shell maps differently. A clean build prints nothing else. `--verbose` adds the rest: routes, layouts, slots, intercepts, themes, the shell contract, sources, actions, handlers, every `rendered` row, images, fonts, `extracted`, `islands`, `hoisted`, `extensions`, services, schemas, types, the plan's size, the `typecheck` row, the `derived` line, a `wrote` line per file, the `before` and `after` rows, snapfirec's own progress lines and an `embed` row for each `<Embed>` whose id the page computes under `[media] embed_stills = "local"`, whose still the provider serves. The `extensions` rows list each export under `ext/` and whether it is `lowered`, `native render` or `native body`; the `browser` rows name, per lowered component, the render-path calls the browser still makes after hoisting, `file:line:column`, which is where the two halves of an extension must still agree. The `hoisted` rows count, per lowered component, the render-path calls and the static subtrees the server computes for the browser; the `islands` rows name the components placed in server mode and how many handlers each answers. A `csp` row is a Content-Security-Policy in the configuration that breaks the page outright, the fact and then the remedy, the same finding `fsr doctor` reports. Every source and action row says `lowered`, because that is the only owner the build produces; the host prints the same report at boot with `rust override` where Rust took a name back. Services name their document, labelled `http` for an OpenAPI document, `grpc` for a `.proto` and `rust` for a `#[service]` block under the crate's `src/`, whose contract the build asks the built binary for and writes to `generated/contracts/rust.json`; schemas name their file. The `types` rows list the fsr packages and every import map package with the directory and source of its declarations or `missing; run fsr types`.

A `rendered` row says `lowered`, `client`, `foreign` or `template`; a lowered row says `static` in its detail column when nothing mounts the component: it is composition, a page, a layout or a template with no state and no handlers of its own; it says `vue` or `svelte` for a component that framework's front end lowered. A `foreign` row is a `.vue` or `.svelte` component the build could not lower, with the line of the residue, stated once more under `foreign` with the reason and the components that mount in the browser for it; a `plugins` row says a framework plugin was not on PATH and what that left foreign. A `client` row is a component that did not lower, with the `file:line:column` of the residue that decided it. It is a React island; an application without React refuses it, since FSR is no JSX framework. The page placing it lowers around it. The client rows travel in the plan file, so the host's boot report, which `fsr serve` prints under `--verbose`, has the same `rendered` rows and the same `client` causes without the chain. The `client` section states each cause once, whatever the number of pages that reach it:

```
rendered  src/ui/Stars.tsx#Stars             client      src/ui/Stars.tsx:2:17
client    src/ui/Stars.tsx:2:17              `.normalize()`, which is not a builtin
          the builtins are `map`, `filter`, ...; anything else goes in a module-level helper the build can read
          1 module renders in the browser for it
            src/ui/Stars.tsx#Stars           <Stars> src/ui/Header.tsx:6:7
```

The second line is the rewrite that does the same thing in the IR. The indented rows are the modules that render in the browser for it, each with the tag that places it, so a leaf three files below a page names the path rather than leaving it to be found. A module is never an error for this: it renders in the browser instead, which is why the report is the only place that says so.

A page or a layout holding state, handlers or effects is split before it is lowered: the smallest part of its markup that uses them moves into `page.island0.tsx` beside it, which only the bundle overlay holds. The page places it with the values it reads as props. Residue in the page's own body moves the same way. The `extracted` rows, printed under `--verbose`, name each split with what the island took; a `kept` row names a module that could not be split, which stays a React root:

```
extracted routes/talk/[id]/page.tsx#default  routes/talk/[id]/page.island0.tsx#default (clashes, setClashes)
kept      routes/shop/layout.tsx#default     its state reaches the slot `modal`, which composition fills and an island cannot take
```

`export default tree(Layout)` stops the build. A layout is composition, so it is exported as itself and state it shares with the page goes through the store.

A part of a page under `<Suspense>` that reads a field the loader returns without waiting for it moves into a segment of its own, which the host streams in behind the boundary's `fallback`. The `late` rows, printed under `--verbose`, name each such part with the fields it waits for. A `waits` row names a part that could not move, which waits with its page:

```
late      routes/shop/[id]/page.late0.tsx#default policy
waits     routes/cart/page.tsx: `totals` is read outside `<Suspense>` as well, so the page waits for it
```

## Reading the Plan File

`plan.sexp` is format 2 of `snapfire_fsr_plan` in s-expressions: routes with their plan trees, a `sources` table and an `actions` table, each lowered row carrying its body as IR. `Manifest::from_text` reads it or the `plan.json` an older build wrote, told apart by the file's first term.

```json
{ "id": "cart.checkout", "owner": "lowered", "module": "routes/cart/actions.ts", "export": "checkout",
  "body": [ { "let": { "name": "lines", "expr": { "map": [ ... ] } } }, ... ] }
```

The host reads it with `snapfire_fsr::App::from_manifest`, which binds every lowered row unless Rust overrides the name. It takes the merged `generated/contracts/` through `contract()` so a lowered action's input is checked before its body runs.

## Viewing One Body

`fsr ir view <app dir> <id>` prints one row of the plan the last build wrote, as the file holds it, so a developer sees what the server runs for one piece of TypeScript without opening the whole file. It reads `generated/plan.sexp` and builds nothing; without a plan it says to build first. A source, action or handler goes by its id, a component by its module id and a derive by its key.

```sh
$ fsr ir view app product.$id
(source product.$id
  lowered
  (module routes/product/[id]/page.loader.ts)
  (body
    (let product (call shopping getProduct (id (bigint (param id)))))
    ...
  (meta
    ...))
$ fsr ir view app cart.addToCart
$ fsr ir view app routes/cart/page.tsx#default
```

A source row carries one section per export of its loader module: `body` for `load`, then `meta`, `store`, `defaults` and `paths`. A third argument prints one of them alone, which is the one to reach for when a loader's `meta` runs to hundreds of lines above a four-line `load`.

```sh
$ fsr ir view app product.$id body
(body
  (let product (call shopping getProduct (id (bigint (param id)))))
  (let stock (call inventory getStock (product_id (bigint (param id)))))
  (let inCart (?? (idx (?? (session cart) (obj)) (param id)) 0))
  (ret (obj (product product) (stock stock) (inCart inCart))))
```

A section the row does not carry is an error naming the ones it does. An action, handler, component or derive has one body and takes no section. An id the plan does not hold is an error listing every id it does, in file order.

## Naming the Shell

The root node of every route is the shell module with the page in one slot. Both are configurable.

```sh
fsr build app --shell shell#document --slot content
```

## Answering a Residue Diagnostic

A body outside the IR stops the build with its position and the construct.

```
routes/cart/page.loader.ts:2:18: `slugify` is not bound here; an import the build cannot follow or a name from outside the body
```

Two answers: rewrite the body inside the IR or keep the file and bind the name in Rust with `source_override` on the host builder, which makes the row a Rust override in the report. Removing the `page.loader.ts` and binding the id with `source` also works, since a route without a loader declares no source.

## Counting What Does Not Lower

`fsr build` stops at the first residue. `fsr census` builds each application past every one and counts them by cause, so the constructs a codebase reaches for most are at the top.

```
$ fsr census app ../other/app
census of 2 applications
refused      2  `…` is not bound here; an import the build cannot follow or a name from outside the body
                routes/cart/page.loader.ts:2:18  app
                routes/feed/page.loader.ts:5:9  ../other/app
client       1  the `…` operator
                src/ui/LocalClock.tsx:2:16  app
```

A name in backticks counts as `…`, so `slugify` and `titleCase` unbound in two loaders are one cause seen twice. `refused` is what a build stops on, `client` a component left to the browser and `foreign` one another framework renders. An application that lowers whole prints `every module lowered`.

A cause is followed by the first three places it was met. `--all` lists every place. A place whose message names something is followed by that message, since the cause writes each name as `…`:

```
$ fsr census --all app
census of 1 application
refused      2  a call to `…`, which the build cannot follow
                src/ui/App.tsx:137:15  app
                  a call to `restore`, which the build cannot follow
                src/ui/Misc.tsx:786:13  app
                  a call to `setWarning`, which the build cannot follow
```

A terminal application has no browser to leave a component to, so a component that does not lower is `refused`. The census names every such component. Inside a component it names every statement a handler refuses, each once: it passes over the statement and reads the rest of the handler. A component stopped by something outside its handlers is named for that one thing.

```rust
let census = snapfire_fsr_cli::census::run(&[app.to_path_buf()]);
for (cause, seen) in &census.refused {
    println!("{} {cause}", seen.len());
}
```

## Building an Application With a Crate

An application with its own Rust crate is built in two steps: `fsr build` writes `generated/` and the browser bundle, then cargo compiles the binary that serves them. The crate has no build script for this and no `snapfire_fsr_cli` build-dependency, so cargo never compiles the CLI.

```sh
fsr build app
cargo build --release
```

A shell with sites builds each site its `[sites]` table mounts with `version = "path"` after the shell, since each site reads the shell's `generated/shell.json`. One `fsr build app` does all of it and prints `site <name>: <dir>` before each site's report. A site mounted by version is already packed and is not built.

`fsr dev` does both on every change. Content an application compiles from, such as markdown turned into a module, is written by a `[build] before` program, which `fsr build` and `fsr dev` run ahead of the build.

Everything the build writes is ignored by git:

```
# .gitignore
app/generated/
app/tsconfig.json
app/tsconfig.build.json
app/types/
app/dist/
```

### Running the build from a program

The library half runs the same build in-process, for a tool or a test that generates an application.

```rust
use std::path::Path;
use snapfire_fsr_cli::{emit, DevOptions};

let emitted = emit(Path::new("app"), DevOptions::beside(Path::new("app")))?;
print!("{}", emitted.built.report);
for path in emitted.written {
  println!("wrote {}", path.display());
}
```

`emit` is what a build script calls. A crate with a `#[service]` cannot build its application that way, because the contract is asked of the crate's own binary, so `emit` refuses it and `assemble` is the call to make from a program that runs after the crate is built. `assemble` is `fsr build`: it builds the crate and asks the binary when the kept contract in `generated/contracts/rust.linked` is older than the Rust sources, then does what `emit` does.

`emit` is generation and then the bundle. `build` and `write` are the generation alone and a caller that runs only those leaves `dist/` at whatever the last bundle wrote, which the host cannot tell from a current one: it renders from the new plan while the browser hydrates the old module, so the page fails with a hydration mismatch and nothing says why. Reach for `build` and `write` when the bundle genuinely is not wanted, such as generating another application's shell contract and for `emit` otherwise.

`emit` finds the compiler at `$SNAPFIREC`, else beside the running binary, else on `PATH`; set `options.snapfirec` when it is somewhere else. A compiler older than the release this fsr builds with is refused before it runs, naming both releases and `cargo install snapfire_compiler`.

A program that is not beside either binary names the typechecker the same way; without one it finds none and emits without checking. `emit` returns what the checker said in `Emitted::checked` and fails with `BuildError::Typecheck` when a diagnostic is an error.

```rust
options.typecheck.checker = std::env::var_os("SNAPFIRETC").map(std::path::PathBuf::from);
options.typecheck.enabled = false; // or skip it outright
```

## Running Programs Before and After the Build

A Cargo project's `src/main.rs` is the app: `fsr dev` builds it and runs it as the server. A program that runs and exits is not an app. One that writes sources the app compiles, such as a module generated from other files, runs before the build. One that does something with the built app, such as writing a whole static site, runs after it. Each goes in its own Cargo project, named in `[build] before` or `after`:

```toml
[build]
before = ["contents"]   # Cargo projects, relative to the project root, run in order ahead of the app build
after = ["generate"]    # run in order once the app is built
```

`fsr build` runs each `before` project, builds the app, then runs each `after` project. Running one means building it and running its binary to completion from the project root, with `FSR_ROOT` set to the project root and `FSR_APP` to the app directory. The build runs with `FSR_DEV_OWNS_BUILD` set, so a build script in it that calls `emit` skips, as it does under `fsr dev`. A project that does not build, builds more than one binary or exits non-zero stops `fsr build` there, the report names it as `[build] before <dir>` or `[build] after <dir>` and nothing after it runs.

```rust
// generate/src/main.rs
fn main() {
  let root = std::path::PathBuf::from(std::env::var("FSR_ROOT").unwrap());
  let app = std::path::PathBuf::from(std::env::var("FSR_APP").unwrap());
  // read app/dist and app/generated, write under root
}
```

`fsr dev` runs the same lists on start and on every change: the `before` projects, the rebuild, then the `after` projects. It watches each project's `src/`, `build.rs` and `Cargo.toml` and keeps serving when one fails; a failed `before` holds the rebuild until the next change. A site served under its shell runs its own lists, from the site's project root.

A program says what else it reads by printing `fsr:watch=<path>` on stdout, relative to `FSR_ROOT` or absolute. `fsr dev` watches each declared path, and a change under one reruns the programs without rebuilding an application. A program's declarations are the ones its last successful run printed, so a path it stops printing stops being watched; one that does not exist yet is watched from the first run that declares it once it does. The lines are not printed, and `fsr build` ignores them.

```rust
// contents/src/main.rs
fn main() {
  let root = std::path::PathBuf::from(std::env::var("FSR_ROOT").unwrap());
  println!("fsr:watch=guide");
  for chapter in std::fs::read_dir(root.join("guide")).unwrap() {
    // read each chapter, write a module under FSR_APP
  }
}
```

A `before` program that writes a file the app compiles makes the next change the watcher sees, so an edit that changes its output rebuilds twice and then stops, as the second run writes the same bytes. Write the output only when it differs and an edit that leaves it alone rebuilds once.

A program that writes different bytes on every run, such as a timestamp, would rebuild for ever. `fsr dev` reads each path that started a build before and after every `[build]` program, the project's `cargo build` and the restarted server's boot. When one of them rewrote that path in each of three builds in a row, `fsr dev` names it. A source under an application is then built once more without the `[build]` programs, which ends the loop and still builds a save that landed while a program ran. Any other path is set aside until it changes in a way none of them caused. Your saves are always built, however fast they come.

An app under `fsr dev` that exits 0 stops `fsr dev` with an error saying so, since a server listens until it is stopped; one that fails is started again by the next change. The handbook example is a site with no server: it has no `src/main.rs` and `fsr dev app` serves it through the stock host. Its `before` is `contents/`, which writes `app/src/chapters.ts` from each doc page's title and order. Its `after` is `generate/`, which prerenders every route into `site/`.

## Error Handling

`BuildError` is what `build`, `write`, `vendor::add` and `types::fetch` return. `Lower` wraps the recogniser's error, which is the residue case; `Import` names a document that did not import; `DuplicateType` names a type declared twice; `Contract` is a contract that does not hold together; `UnknownInput` is an action naming a type no schema declares; `ReservedClient` is a client document named `schemas` or `rust`; `Segment` names a directory whose name is not a route segment; `Spec` is an `fsr add` argument without a version; `Http` names the URL and what went wrong; `Manifest` a vendor, types or import map file that did not parse; `Dependency` a bundle importing a package it does not carry; `NoRoutes` and `Io` are what they say.

```rust
use snapfire_fsr_cli::BuildError;
use snapfire_fsr_lower::LowerError;

match build(app, &options) {
  Ok(built) => built,
  Err(BuildError::Lower(LowerError::Residue(r))) => return report_residue(r),
  Err(e) => return fail(e),
}
```
