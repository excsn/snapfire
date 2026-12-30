# 100. Routes, loaders and pages

The question this chapter answers: how does a directory become a route, where does its data come from, what does its page receive and what happens when the user clicks a link?

**For:** app developers.

## Directories and routes

Everything under `app/routes/` is a route when it holds a `page.tsx`. The page and the files beside it may be written in Svelte or Vue instead, which [104](104-islands-in-another-framework.md#route-files-in-svelte-and-vue) covers. The directory's path is the pattern, with no name treated specially: `routes/` itself is `/`, `routes/cart/` is `/cart`, `routes/index/` is `/index`, `routes/product/[id]/` is `/product/{id}` with `id` a parameter; `[...rest]` at the end catches the remainder. A directory without a page is not a route, so a shared folder can live in the tree without becoming a URL. A directory named in parentheses, `routes/(marketing)/`, is a group: it adds nothing to the URL, so `routes/(marketing)/about/` is `/about`. Its `layout.tsx` wraps only the routes beneath it. Two groups give one URL space two layouts with no prefix to tell them apart. Two routes in different groups that answer the same URL are refused, naming both directories. Names derive from paths and nothing is named twice: the loader in `routes/cart/` is the source `cart` and the one in `routes/` is `$root`, a name no directory can produce; an action exported from `routes/cart/actions.ts` as `addToCart` is `cart.addToCart`.

Beside the page a route may have a `page.loader.ts`, an `actions.ts`, an `error.tsx` (plus an `error.<kind>.tsx` per failure kind) and a `loading.tsx`. The build discovers them all, so adding the file registers it. A `layout.tsx` in any directory on the way wraps the pages beneath it, with its own `layout.loader.ts`. At the top of `routes/`, beside the shared `error.tsx`, a `not-found.tsx` is the page for a path nothing matches. `fsr build --verbose` lists the pattern beside the directory:

```
routes    /                      routes
          /cart                  routes/cart
          /product/{id}          routes/product/[id]
```

A page does not have to be TSX. A directory may hold `page.tera` in place of `page.tsx` and a layout directory `layout.tera` in place of `layout.tsx`; one of each, since a directory holding both is refused naming the two files. A template is not lowered and not bundled. The stock host reads it from the file and renders it itself, with the loader's return as its context, so `page.loader.ts` and `actions.ts` sit beside it exactly as they sit beside a `page.tsx` and are lowered the same way. `fsr build --verbose` lists such a module as `template` where a TSX page is `lowered`. It needs an `fsr` built with the `tera` feature, which the published binary is; without it a `page.tera` is refused naming the feature rather than ignored. Chapter 105 has a complete application written that way.

## What a route is called

Every route has a **source id** and it is the name you see in the boot report, in a trace, in the plan and in the generated types. It is the directory's segments joined with `.`, with two markers.

`$root` is the route at `routes/` itself, since it has no segments to join. A parameter contributes `$<name>` rather than the bracketed directory: `routes/product/[id]/` is `product.$id` and `routes/docs/[...rest]/` is `docs.$rest`.

| Directory | Pattern | Source id | Props type |
| --- | --- | --- | --- |
| `routes/` | `/` | `$root` | `RootProps` |
| `routes/cart/` | `/cart` | `cart` | `CartProps` |
| `routes/product/[id]/` | `/product/{id}` | `product.$id` | `ProductIdProps` |
| `routes/admin/users/` | `/admin/users` | `admin.users` | `AdminUsersProps` |
| `routes/(shop)/cart/` | `/cart` | `(shop).cart` | `ShopCartProps` |
| `routes/030-intro/` | `/030-intro` | `030-intro` | `Route030IntroProps` |

The `$` keeps ids unique. A directory name may hold alphanumerics, `_`, `-` and `.` and nothing else, so no static segment can ever produce a `$` part, which is why `routes/a/x/` and `routes/a/[x]/` cannot collide on a name. A `.` is `~` in the id, so `routes/robots.txt/route.ts` answers `/robots.txt` and stays apart from `routes/robots/txt/`. The marker is dropped when the props type is derived, so `product.$id` is `ProductIdProps` and the `$` never reaches your TypeScript. A group keeps its parentheses in the id, which is how `(shop)/layout.tsx` and `(account)/layout.tsx` stay two layouts. The type name drops them.

Actions and slots extend the same id. An `addToCart` exported from `routes/cart/actions.ts` is `cart.addToCart` and a parallel slot beside a layout is `layout.<name>`. Under a site prefix the full id carries the prefix, so the billing site's root is `billing:$root`.

## Loaders

A loader exports `load` and receives the context: `params` from the pattern, `query` from the query string, `session`, `identity` and `services`. What it returns is the page's full set of props and data has no other way to reach a page. A page is a function of what its loader returned, which lets the server render it, cache it and reason about it.

```ts
export async function load({ params, session, services }: Ctx<"/product/{id}">) {
  const id = BigInt(params.id);
  const product = await services.shopping.getProduct({ id });
  const stock = await services.inventory.getStock({ product_id: id });
  return { product, stock, inCart: session.cart[params.id] ?? 0n, cartCount: ... };
}
```

The two awaits do not depend on each other, so the interpreter runs them together: the loader is written in sequence but runs in parallel, because the plan can see that the calls are independent. `params.id` is a string, since every parameter is, so the body converts it before the contract sees it; a wrong conversion is a build-time type error rather than a runtime surprise. `params`, `query`, `session` and `config` are read by key, so `const { id, tab = "info" } = params` reads `params.id` and `params.tab` the same way; a rest pattern over one of them is refused, since it would read the value as a whole.

A loader may move calls into a helper of its own, module-level or imported, by handing it `services` or `ctx.services`. The helper's parameter is typed `Ctx["services"]`. Inside the helper it is `services` again, so each call it makes is named in the plan like a call the loader makes itself. `services` is never a value a body keeps, so a parameter typed any other way can't call through it.

The generated `Ctx<"/product/{id}">` knows the route's parameters, so a loader cannot read a parameter its pattern does not have. `query` is a plain record of strings, one value per key; it is how the catalog's search and category filter reach the loader: `query.q` and `query.category` are read like any other field and the recogniser treats them as request reads.

## Metadata

Metadata comes from the route's data. There is no head component and nothing is rendered to find the title. A loader module may export `meta`, a function of the data `load` returned and the document's `<title>` and description meta come from it, over the title in `fsr.common.toml`.

```ts
export const meta = ({ data }: MetaCtx<DataOf<typeof load>>) => ({
  title: `${data.product.name} · Shopping`,
  description: `${data.product.name} for $${(Number(data.product.price_cents) / 100).toFixed(2)}`,
});
```

`[document] title_template` in `fsr.common.toml` writes a route's title around the application's, `"{page} · {title}"`, so the `meta` above returns `data.product.name` alone and every route stops repeating the suffix. A route whose title should stand alone, a sign-in page, returns `absolute: true` beside it. Both the title and the template take a message key with a literal fallback, `title = { key = "document.title", default = "Shopping" }`, read from the catalog of the request's locale, so a route with no `meta` is titled in the reader's language.

The innermost route with a `meta` wins, so a layout's loader can set a default a page's overrides. JSON-LD adds up instead: `jsonLd(JSON.stringify({ "@type": "TechArticle", headline: data.title }))` in a page stays beside the blocks its layouts write. A block they both write is written once. A client-side navigation retitles the document from the payload and replaces its `head` rows, so a page's Open Graph tags and JSON-LD follow it and leave with it. A page behind `loading.tsx` does both the moment its data arrives, since the meta rides with the streamed segment. Reading `params`, `query`, `session` or `now` inside `meta` is allowed and marks the route dynamic the way it would in `load`.

## Seeding the store

Every island on a page is its own React root, so islands share no context and no lifted state. They do share a store, one keyed map for the document. A loader fills it the same way it titles the document. Export `store` beside `load`, a function of the data the loader returned:

```ts
export const store = ({ data }: { data: { cartCount: bigint } }) => ({ "cart/count": Number(data.cartCount) });
```

Every segment on the route may export one. The store is the merge of what each segment seeded, by position: a page wins a key its layout also sets and two parallel slots at one level settle a shared key by slot name, the later name winning, so the result is the same on every load whichever slot's loader finished first. `[store] slot_order` in `config/fsr.common.toml` overrides that tie: a list of slot names, `content` for the page, the later winning, with any slot it leaves out losing to the ones it names. A shell's list governs every site it mounts, since the browser has one store. A segment's seed leaves with the segment: a page that seeds nothing inherits nothing from the page before it and an intercept's seed goes when the intercept closes. The seed reaches the browser in the document, so a component reading a key is rendered from the same value on the server; a navigation carries it in the payload and a streamed segment carries its own ahead of its markup when it resolves. A `store` export names its keys as literal strings, since it runs before any component and has no imports to follow.

A `store` seed is authoritative: an action's answer revalidates the route, every seeded key is seeded again and a value an island wrote in the browser is replaced. A key the visitor owns, a quantity they stepped or a size they picked, goes under `defaults` instead. It has the same shape as `store` and the server renders the first paint from it the same way, but in the browser it sits under an island's write, so the visitor's choice survives the route seeding again and the server's value takes the key only while nothing in the browser holds it:

```ts
export const store = ({ data }: { data: Order }) => ({ "order/name": data.name });
export const defaults = ({ data }: { data: Order }) => ({ "order/qty": data.qty, "order/size": data.sizes[0].label });
```

A `store` value wins a key a `defaults` of any segment also names.

A streamed page behind `loading.tsx` is rendered after its layout, so a key the page also seeds is not known when the layout paints. The first wave says which keys each deferred segment will seed, which the build infers from the type its `store` export returns. A key is pending while such a promise outranks the value the store holds. An island in the layout that reads a pending key is held: the server writes none of its markup, only its children. The browser mounts it once the page's seed lands, so the first paint never shows the layout's value about to be replaced. An island whose module the server cannot render waits the same way, by the `useStore` keys the build read from its source; where the build cannot read a key, a React root suspends on it while a Vue one mounts showing what the store holds. An island already mounted when a client navigation streams a new page in keeps showing what the page before it seeded until the new seed lands. A `store` export whose return the build cannot type as an object, keys computed at runtime for one, promises nothing. An island reading its keys shows the layout's value first and moves when the page lands, which is a change of value and never a hydration error. The same holds for a key another island writes before a `when="visible"` island scrolls into view.

The storefront's root layout seeds the cart's total and the header shows it. No prop passes it down: the header is a component inside the layout's island, the buy button is in the page's and both read the same key. [Chapter 102](102-components-the-server-renders.md) is how a component reads and writes it.

## Prerender paths

A route with a parameter renders per request, since nothing says which values the parameter takes. When the set is known at build, the page loader says so with a `paths` export, a function returning one object per path:

```ts
export async function load({ params }: Ctx<"/blog/{slug}">) {
  return { post: POSTS.find((p) => p.slug === params.slug) };
}

export const paths = () => POSTS.map((p) => ({ slug: p.slug }));
```

`fsr prerender` runs it once per locale and writes the route at each path, so every post is a file and a slug outside the set still renders live. The body may read the locale and call a service, since a set can come from a backend as well as a constant; reading the request is refused at build. A `paths` belongs to a page loader on a route with a parameter and nowhere else. [Chapter 300](300-the-build-and-the-dev-loop.md) has what prerendering covers.

## Locale

With a `[locales]` section in the configuration, every request has a locale before anything runs: the path prefix, `/fr-FR/about`, then the cookie, then `Accept-Language`, then the default, which serves unprefixed. The prefix is stripped before the route matches, so no route carries a locale segment and the loader reads `locale` beside `params`. A component reads `useLocale()` for the request's locale and `useLocales()` for every locale the application supports. The build lowers both, so the server renders what the browser hydrates against. A link is served as written: `/fr-FR/help` is French, `/help` is whatever the request resolves to. A page whose locale was read from `Accept-Language` is answered with `Vary: Cookie, Accept-Language`, so a shared cache keeps one copy for each language.

```ts
export async function load({ locale, services }: Ctx) {
  return { copy: await services.content.page({ slug: "help", locale }) };
}
```

A tag is written the way BCP 47 writes it, `fr-FR`. The host reads `fr_FR` as the same locale wherever a tag is written: in `[locales]`, in a catalog's file name, in a path's prefix and in the cookie. What a body reads as `locale` and what a path is prefixed with is the spelling `[locales]` uses.

`ctx.locales` is every tag `[locales]` declares, in its order, the same on every request, so a loader reading it still prerenders. A language switcher lists them rather than repeating the configuration in code:

```ts
export async function load({ locale, locales }: Ctx) {
  return { current: locale, others: locales.filter((tag) => tag !== locale) };
}
```

The ops console picks its language from the settings drawer, whose loader hands `locales` to the picker: a document load with a prefix for each and the host remembers the choice in a cookie.

### The locales a formatter writes in

The server formats numbers, dates, lists and names in the locales `[locales] supported` lists and in no other. `fsr build` cuts the locale data down to those locales and the host reads nothing else, so a server for one locale carries about 0.9 MB of locale data where every locale takes about 19 MB. Without a `[locales]` section the one locale is `en`.

A formatter given a tag takes the longest listed tag that the tag is or shortens to. With `en` and `fr-FR` listed, `en-AU` formats as `en`. To format as Australian English, list `en-AU`.

```ts
new Intl.NumberFormat("en-AU").resolvedOptions().locale  // "en" on the server
```

A tag no listed locale covers formats in the default locale, as a browser formats in its own default when it has no data for a tag. The browser has every locale, so it writes that value differently from the server. The build names each such tag it finds written in the code:

```
warning   `de` is named in the code and is not in [locales] (en, fr-FR); the server formats it as en and a browser as de
```

`formats` lists locales the application formats in and serves no pages in, such as the locale of an invoice. `unlisted = "error"` makes a tag outside both lists a refusal. The build stops at one written in the code and one computed at run time throws a `RangeError`:

```toml
[locales]
supported = ["en", "fr-FR"]
formats = ["de"]          # formatted in, never a path prefix
unlisted = "error"        # "fallback" when absent
```

`fsr test` formats from every locale's data, since a spec stands in for a browser, which has them all.

`Intl.Segmenter` splits words by dictionaries, which the build adds to the locale data when a body splits words. `dictionaries = true` adds them for a host whose mounted sites split words and whose own pages do not.

## Host and origin

`ctx.host` is the host the request named, for a deployment that answers on more than one and has to tell them apart: an absolute URL in a `rel=canonical`, a tenant read off the domain. It is `string | null`. It is null until `[server] hosts` lists the hosts, which chapter 200 covers along with what the server in front has to do for the value to mean anything.

`ctx.origin` is `document.origin` as the host checked it at boot, `string | null`. It is one value for the whole deployment rather than one per request, so a body reading it still prerenders where a body reading `ctx.host` does not. It is what an absolute href is built from when the application writes the href itself:

```ts
export const meta = ({ data }: MetaCtx<Data>) => ({
  head: [canonical(`${data.origin ?? ""}${data.path}`)],
});
```

A `canonical()` returning a path needs none of this, since the host makes it absolute against the same value. Reach for `ctx.origin` when the URL goes somewhere the host does not rewrite: a JSON-LD block, a feed, an absolute link in a body.

```ts
export const meta = ({ data }: MetaCtx<Data>) => ({
  title: data.title,
  head: [canonical(`https://${data.host}/docs/${data.slug}`)],
});
```

A source reading `ctx.host` is never prerendered, since its value depends on which configured host the request named.

## Headers and cookies

`headers` holds every header the request came with. `headers.get(name)` answers the value or null and `headers.has(name)` says whether it was sent. The name matches whatever its case and a header sent more than once is its values joined by `, `. A loader, an action, a route handler and a middleware all read it:

```ts
export async function POST({ headers, input }: HandlerCtx) {
  if (headers.get("x-hub-signature-256") !== signed(input)) fail("unauthorized", "the signature does not match");
  return { received: true };
}
```

`cookies` reads a cookie by name, in the shape of the web's Cookie Store. `cookies.get(name)` answers `{ name, value }` or null and `cookies.getAll()` answers every cookie:

```ts
export async function load({ cookies }: Ctx<"/">) {
  return { theme: cookies.get("theme")?.value ?? "light" };
}
```

Any of them writes one. `cookies.set(name, value)` sets it for the whole site until the browser closes. The object form takes the rest:

```ts
export const choose = action(async ({ input, cookies }: ActionCtx<{ theme: string }>) => {
  cookies.set({ name: "theme", value: input.theme, maxAge: 60 * 60 * 24 * 365, httpOnly: false });
});
```

| Option | When it is left out |
| --- | --- |
| `path` | `/` |
| `domain` | the host that answered and none of its subdomains |
| `maxAge` in seconds or `expires` as a date or milliseconds | the cookie ends when the browser closes |
| `sameSite` | `"lax"` |
| `httpOnly` | `true`, so a script in the page cannot read it |
| `secure` | what `[session] secure` says, as the session's own cookie has it |
| `partitioned` | `false` |

`cookies.delete(name)` removes one. A cookie set with a `path` or a `domain` is deleted with the same ones, `cookies.delete({ name, path })`. A read later in the request sees what was set or deleted, in the same body and in the ones that run after it, so a loader reads the cookie a middleware just set.

A value is sent as it is written. A name or a value holding a `;` or a control character is refused, so pass free text through `encodeURIComponent` and read it back with `decodeURIComponent`.

A loader sets a cookie too, as it writes the session. A loader also runs when the pointer rests on a link and the browser fetches the page ahead of the click, so a cookie it sets is set for a page the visitor may never open. Set one there when that does no harm, a visitor's id for one, and leave a write that means the page was opened to an action.

The session stays the place for what the application keeps about a visitor: it is one cookie, it is typed and the visitor cannot change it. A named cookie is for a value something else reads by that name, such as a script in the page or another service on the domain.

`response.headers` adds a header to the response the request is answered with:

```ts
export async function load({ response, services }: Ctx<"/prices">) {
  response.headers.set("cache-control", "private, max-age=60");
  return { prices: await services.shop.prices() };
}
```

`set` replaces the header, `append` adds another value and `delete` removes one. A route handler that returns a `Response` and a middleware holding the route's response write their headers there. `response` on the context is for a body that returns a plain value, so a middleware has none. A header or a cookie a body wrote is sent only when the body succeeds.

A source that reads `headers` or `cookies` or writes a header is never prerendered and its render is not kept for another request. A part of the page that arrives late runs after the response's headers have gone, so a write there fails.

## Deployment values

`ctx.config` is `[public]` from the configuration: the values a deployment sets and a body needs, an analytics id, a feature switch, a support address. `fsr.common.toml` declares each key with the value development runs under and an overlay sets the deployment's own. The declaration types the read: a string is `string`, an integer `bigint`, a float `number`, a boolean `boolean`. A key the section does not declare is not a field of `ctx.config`, so a misspelling is a type error at build rather than a null at runtime. `fsr doctor` reports a plan reading a key the deployment's configuration lacks.

```toml
[public]
analytics_id = ""
```

```ts
export async function load({ config }: Ctx) {
  return { analyticsId: config.analytics_id };
}

export const store = ({ data }: { data: { analyticsId: string } }) => ({ "site/analytics": data.analyticsId });
```

The values are the same on every request, so a source reading only them still prerenders. They are public: a loader returns them, a page renders them and a store seeds the browser with them, so a secret does not belong there. `config.releaseEnv` is the one value the host fills: the release environment it was started under. Chapter 200 covers the section, its overlays and that value.

## Page props

`generated/client.ts` names each loader's return type under the route's name, so the page imports `RootProps` and receives exactly what `load` produced. The type is the loader's own as the checker reads it, so a `try` and its `catch`, a `fail` guard and a cast type in the page the way they do in the loader. A contract `integer` arrives as `bigint | number`, since one that fits a double reaches the browser as a number. An optional field is `| null`. There is no separate props declaration to keep in sync, because the props type is the loader's.

A page is an island: it is mounted in the browser and, when the build could lower it, rendered on the server first. [Chapter 102](102-components-the-server-renders.md) is what a page may say for that to work. Either way, the page's job is to render its props; anything that changes them goes through an action and comes back through the loader.

## Errors and loading

An `error.tsx` beside a route (or `routes/error.tsx` for all of them) receives `{ error: string, kind: string }` when the loader fails: a service that is down, a response the contract rejected, a `fail` the body raised. `kind` is the failure kind, one per HTTP error status: `not_found`, `unauthorized`, `forbidden`, `too_many_requests`, `unavailable` and the rest, so one boundary can say "no page here" for one and "something broke" for the rest. The document still renders around it, so an error page is a page with a message rather than a blank tab. The status follows the page: when the route's own page loader fails, the document answers with the kind's status, `404` for `fail("not_found", ...)`, `403` for `forbidden`, `503` for `unavailable`, since a crawler, a cache and a browser's history read the status and not the markup. A layout's loader or a slot's failing degrades that segment and leaves the status at `200`, because the page itself still rendered. A client navigation to such a route gets the same status with the payload, which the navigator applies as it would any other. `fsr prerender` writes no file for a path whose loader failed.

`error.<kind>.tsx` beside `error.tsx` is the boundary for one kind on its own: `error.not-found.tsx` renders when the loader failed `not_found` and `error.tsx` answers every other kind. Every kind may have one, spelled with hyphens rather than the underscore the kind itself uses: `error.forbidden.tsx` for a 403, `error.too-many-requests.tsx` for a 429. A route that declares any boundary owns every kind, so its own `error.tsx` answers a `not_found` rather than pairing with `routes/error.not-found.tsx` above it; a route that declares none takes the whole set from `routes/`.

This is not `not-found.tsx`, which answers a path no route matched. A loader failing `not_found` means the route matched and the record behind it does not exist. There the route's parameters are what the page has to work with.

A `loading.tsx` marks the route deferred: the document ships with the loading module in the page's slot and the real page streams in when the loader finishes, filling the slot in place. Streaming is declared in the plan by the file's presence and the page and the loader do nothing for it.

A `routes/not-found.tsx` answers a path no route matches. The host renders it like any page, inside the shell with its islands, with status 404 and `params.path` carrying the path asked for; without one the answer is a line of text. It is not a route, so it has no loader and no pattern and a link to it from a page is a full load rather than a client navigation.

## A part of the page that arrives late

A loader may return a field it does not wait for. The part of the page that reads the field sits under `<Suspense>` and the rest of the page is sent without it:

```ts
// routes/shop/[id]/page.loader.ts
export async function load({ services, params }) {
  const shop = await services.shops.get({ id: params.id });
  const policy = services.policy.get({ shop: params.id });
  return { shop, policy };
}
```

```tsx
// routes/shop/[id]/page.tsx
import { Suspense, use } from "react";
import type { Policy, Shop } from "@generated/client";

function PolicyLine({ policy }: { policy: Promise<Policy> }) {
  return <p>Returns within {use(policy).days} days</p>;
}

export default function Page({ shop, policy }: { shop: Shop; policy: Promise<Policy> }) {
  return (
    <main>
      <h1>{shop.name}</h1>
      <Suspense fallback={<p>Reading the policy</p>}>
        <PolicyLine policy={policy} />
      </Suspense>
    </main>
  );
}
```

The document ships with the heading and the fallback. The policy line streams in when `policy.get` answers and takes the fallback's place, the way a page behind `loading.tsx` fills its slot.

A field is late when the loader returns a call it does not `await`: a service's method, `fetch`, an `async` function or a `then` on one of them. The build moves what is under the `<Suspense>` into a segment of its own, with the part of the loader the field needs. The page's own loader no longer makes the call. `fsr build --verbose` lists each such part under `late`.

`use(policy)` is the value. A body holds no promise, so by the time a component renders, a prop typed `Promise<T>` holds what it resolved to. The type is written in the parameter, `{ policy }: { policy: Promise<Policy> }`. It may also be an interface or a type alias of the same file.

`<Await>` from `@snapfire/fsr/client/react` reads the field in the markup, for a page that does not want a component of its own for it:

```tsx
import { Await } from "@snapfire/fsr/client/react";

<Suspense fallback={<p>Reading the policy</p>}>
  <Await resolve={policy}>{(held) => <p>Returns within {held.days} days</p>}</Await>
</Suspense>
```

The function is given the value and returns its markup directly. `<Await>` takes `resolve` and nothing else: a field that fails shows the route's error boundary. `<Await>` works under React 18 too, which has no `use`. The storefront example's `/dispatch/[id]` reads its warehouse line this way.

A Svelte page reads a late field with its own `{#await}`:

```svelte
<script lang="ts">
  let { shop, policy } = $props();
</script>

<h1>{shop.name}</h1>
{#await policy}
  <p>Reading the policy</p>
{:then held}
  <p>Returns within {held.days} days</p>
{/await}
```

The pending branch is the fallback and the `{:then}` branch is the part that arrives. A `{:catch}` branch is not rendered: a field that fails shows the route's error boundary. The page waits for the field after all when the field is read outside the block, when the `{:then}` branch reads something the page's script works out for itself or when the pending branch reads a prop. `fsr build --verbose` says which under `waits`.

A Vue page reads one under Vue's own `<Suspense>`. What the element holds is the part that arrives and its `#fallback` slot is what the page ships with:

```vue
<script setup lang="ts">
defineProps<{ shop: Shop; policy: Policy }>();
</script>

<template>
  <h1>{{ shop.name }}</h1>
  <Suspense>
    <p>Returns within {{ policy.days }} days</p>
    <template #fallback><p>Reading the policy</p></template>
  </Suspense>
</template>
```

The prop is declared with the type of what it holds once it has arrived, since that is what the template reads. The same cases keep a Vue page waiting: the field read outside the `<Suspense>`, content that reads something the script works out for itself and a `#fallback` that reads a prop. A `<Suspense>` in a page that reads no late field writes its content, since the server has every value by then. In any other component `<Suspense>` is Vue's own and the browser renders it.

A component that reads the field and also holds state is an island, so its code runs in the browser too. There it is handed the value the server waited for and `use(policy)` reads it as it does on the server. `settled(value)` from `@snapfire/fsr/client/react` is the same read for code that is not a component's own `use`: it answers a value as it is and suspends on a promise still pending.

A part still waits with the rest of the page when the build cannot move it. The build names each one under `waits`:

* The field is read outside the `<Suspense>` as well.
* The part reads a value the component works out in its own body. Pass it what it needs from the loader.
* The fallback reads a prop or a value of the body. A fallback is shown before its segment has data.
* The field is worked out from a `let` or a `var`. Hold what it needs in a `const`.
* The page's parameter is not written as `{ a, b }`.

A part that also reads a field the page waited for loads that field again in its own half of the loader. Where the call behind that field is not cached, pass a late part only what arrives late.

A late field that fails shows the route's error boundary where the part would stand. The rest of the page has been sent by then and its status stays `200`.

A prerendered page holds every part. The file is written once, so nothing in it arrives later: the late part stands where its fallback would and a page behind `loading.tsx` is written with its content in place.

A body test reads a late field with the rest: `const data = await load(c)` holds `data.policy` as the value it resolved to.

## Layouts

`layout.tsx` in a routes directory renders around every page under it, the page appearing where the layout puts `children`. Its props come from `layout.loader.ts` beside it, independent of the page's loader: the storefront's header takes the cart count from the root layout's loader. Layouts nest by directory.

A layout is composition like a page: the server renders it and the browser never renders it again. A navigation between two pages swaps the page's region and leaves the layout's DOM alone, so the header, an island inside the layout, keeps its state: text typed in its search box survives the click. When an action revalidates, the header takes its new props in place, so the cart count follows the mutation without the box losing its text. A layout is keyed by its module and the route parameters its loader reads, which is why a layout that reads none stays put across every page.

The page cannot read the layout's data and the layout cannot read the page's. Only the session, the actions and the store pass between them, so the islands in a page and the islands in its layout need not share a framework.

A value the layout and the page both show goes in the store rather than in React context, since no framework root spans the two:

```tsx
// src/ui/ModeSwitch.tsx, placed in the layout
import { useStore } from "@snapfire/fsr/client/react";
import { mode } from "@src/store";

export function ModeSwitch() {
  const [current, setMode] = useStore(mode, "light");
  return <button onClick={() => setMode(current === "light" ? "dark" : "light")}>{current}</button>;
}
```

Any island in the page reads `useStore(mode, "light")` and follows every write. State a layout holds itself, a `useState` in its own body, moves into an island beside it at build time the way a page's does; a layout whose state reaches one of its slots cannot be split and stays a React root, which the report names under `kept`. `export default tree(Layout)` stops the build and says to export the layout itself. The conference example's two layouts are plain composition and a click from one talk to another keeps the masthead and the crumbs.

## Slots and intercepts

Three rules cover what Next calls parallel and intercepting routes: a directory maps to a URL, a layout declares its slots in code and a slot that is a route of its own lives under `slots/` beside the layout.

A **parallel slot** is a segment beside the page with its own loader, loading and error boundary, rendered into a region the layout places. It lives under `slots/<name>/` beside the `layout.tsx`, holding the ordinary route files: `page.tsx`, `page.loader.ts`, `loading.tsx`, `error.tsx`. The layout places it as a prop of that name or as `<Slot name>`; either way the region is `<sf-s data-sf-name>` in the markup, which the navigator fills and empties. Children of `<Slot>` are the fallback the region shows while nothing fills it and takes back when a navigation empties it. The prop form has no fallback to offer: the `slots/` directory that makes it a slot also puts a page on every plan under the layout, so the prop is always filled and a `{promo ?? …}` right-hand side never runs. Write `{promo}` for placement and use `<Slot name>` with children for a region that can genuinely be empty. Its props type is `Layout<Name>Props` and its source id is `layout.<name>`. It is keyed, cached and kept across navigation like any segment. The storefront's `routes/slots/promo/` shows snacks under the header on every page, loaded once per document by its own loader and stays put when the page under it changes.

The samples from here on are the storefront's, which is a React application: a project started with `fsr new <dir> --with react` or given React later with `fsr use app react`. A plain `fsr new` writes a bare application with no framework. There the same placements come from `@snapfire/fsr/template` with `Children` where a React layout writes `ReactNode`, as chapter 104 shows.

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

An **intercept** is a second rendering of a URL, used when it is reached by a click rather than a document load. It is `page.<slot>.tsx` beside the route's `page.tsx`, sharing its loader. It renders into the slot of that name on the nearest layout above it that declares one, the page under that layout staying exactly as the browser has it. The storefront's `routes/product/[id]/page.modal.tsx` is a quick look: a click on a product from the catalog opens it over the catalog, the URL becomes `/product/1`, back closes it and a document load of the same URL, a shared link or a reload, is the full product page. A `loading.<slot>.tsx` beside it streams the variant behind a fallback of its own; without one it waits for its data.

A variant renders bare in its slot. A `layout.tsx` between the layout that declares the slot and the page wraps the page and does not wrap the variant: with `routes/layout.tsx` declaring `modal` and a `routes/product/layout.tsx` drawing a breadcrumb bar, the full product page has the bar and the quick look does not. That layout's loader does not run for the variant either, so a store key it seeds is not seeded. A variant that wants a piece of the section's chrome places that component itself.

The server decides whether to intercept. The navigator sends the document's path with every soft request as `x-sf-from`; the host matches the target's intercept and applies it when the origin's route shares the layout declaring the slot. The payload then carries the layouts down to that one with the slot filled and the page marked kept and the browser writes the region without touching anything else. Those layouts belong to the page beneath, so their loaders run under the document's request and their segment keys match what the browser holds: `ctx.query` still holds the filter the list was loaded with while a peek is open over it. A loader that wants the overlay's own request reads `ctx.address`, its `path`, `params` and `query`, which is null outside an intercept. A link opts out with `full` and names a slot outright with `into`, through `Link` from the React adapter or the `data-sf-full` and `data-sf-into` attributes on any anchor:

```tsx
import { Link } from "@snapfire/fsr/components";

<Link href={`/product/${id}`} full>Full details</Link>
```

`fsr build --verbose` lists each slot under `slots` by its source id and each intercept under `intercepts` as the pattern and the slot it opens in. A route may carry a variant per slot, `page.modal.tsx` and `page.drawer.tsx` side by side and the one that opens is whichever comes first in file order with a slot the live layout declares, unless a link's `into` names one. A `slots/` directory anywhere but beside a `layout.tsx`, a slot without a `page.tsx` or with routes beneath it and a variant naming a slot no layout above declares each stop the build.

## The current page in a nav

A `<Link>` whose `href` is the path the request matched carries `aria-current="page"`, written by the server and so present before any script runs. A section link asks for `match="prefix"` and is marked `aria-current="true"` while a page under it is showing, which is a different value so that a screen reader hears one current page rather than two. `match="none"` opts out and an `aria-current` written by hand stands.

```tsx
<nav>
  <Link href="/billing/" match="prefix">Billing</Link>
  <Link href="/billing/overdue">Overdue</Link>
</nav>
```

```css
nav a[aria-current] { background: #eef3fc; }
nav a[aria-current="page"] { font-weight: 600; }
```

Nothing is passed down for this: a nav in a layout needs no prop and no state. A navigation re-renders the page segment and leaves the layout holding the nav exactly as it was, so the navigator re-reads the marked links itself once the page has changed. The portal marks `/billing` while a billing page is showing and the billing site, mounted under it from its own artifact, marks its own nav from the same request path.

An intercept opens a drawer or a modal over the page and puts the target's URL in the address bar. A link is judged by that address, so the modal's own link to its full page is marked while it is open and a nav item for a section the target falls outside loses its mark. A nav that describes the page beneath asks to be judged by the document instead:

```tsx
<Link href="/agents" match="prefix" current="document">Agents</Link>
```

The two differ only while an intercept is open. The console's header does this: the settings drawer puts `/settings` in the address bar and `Agents` keeps its mark, while the gear that opened it, judged by the address, takes one.

## A link that is opening

The link a click follows carries `data-sf-pending` until the page it names is shown, so `a[data-sf-pending] { opacity: 0.7; }` dims it while the payload is on its way. A component placed inside the link reads the same thing with `useLinkStatus` from its framework's adapter, as Next's hook does:

```tsx
import { useLinkStatus } from "@snapfire/fsr/client/react";

export default function Opening() {
  const { pending } = useLinkStatus();
  return <span className="opening">{pending ? "opening…" : ""}</span>;
}
```

```tsx
<Link href={`/talk/${talk.id}`}>
  {talk.title}
  <Opening />
</Link>
```

The server renders it as not pending and it hydrates, so it can change when the click comes. The conference schedule does this for each talk, in a page the server renders and in one that is an island. The Vue and Svelte adapters have the same hook. `fsr migrate` points an import of `useLinkStatus` from `next/link` at the React one.

## Route handlers

A directory may hold a `route.ts` instead of a page. Its exports named `GET`, `POST`, `PUT`, `PATCH` or `DELETE` are handlers: the host matches the method and the pattern before any page, runs the body with the same context a loader gets plus the request body as `input` and answers with the returned value as JSON. A `fail` sets the status by its kind. Written as an `action<T>`, a handler has its input checked against `T` before the body runs; written as a plain function, `input` is whatever the request carried.

```ts
export async function GET({ session }: Ctx<"/api/cart">) {
  return { lines: session.cart };
}

export const POST = action(async ({ input, session }: ActionCtx<AddToCart>) => { ... });
```

This is the API route: the same session, identity and services as a page, reached by anything that speaks HTTP. A body test imports a method from the route file the way it imports `load` from a loader. A page spec can `fetch` it. A directory holds a page or a handler but not both.

The JSON is plain, the JSON `JSON.stringify` writes: a whole number is `2`, a key named `$` is a key and a `bigint` is written as its digits rather than refused. A JSON request body reads the same way. A `GET` handler also answers `HEAD`. A method the route does not export is answered 405 with an `Allow` header naming the ones it does, so `PUT /api/cart` against a route exporting `GET` and `POST` says `Allow: GET, HEAD, POST`.

## Middleware

`middleware.ts` at the top of the app exports a function that runs before every request that is not a static file: the action route, the handlers and the pages alike. It reads `request.method`, `request.path` and `request.search`, the query as it arrived with its `?`, beside the session, the identity and the services. It answers with a `Response`. A `Response` of its own ends the request there. `await next()` runs the route and hands back its `Response`, which the middleware can change before returning it; `next(new Request("/"))` runs the route for another path under the same URL. Returning nothing lets the request continue.

```ts
export async function middleware({ request, identity, next }: MiddlewareCtx) {
  if (request.path.startsWith("/account") && !identity?.subject) return Response.redirect("/login", 307);
  const response = await next();
  response.headers.set("x-frame-options", "DENY");
  return response;
}
```

To send a signed-out visitor to sign-in and back to the same address, `return_to` carries the path and the query together. Without `request.search`, `/asset?ns=a&name=b` would come back as bare `/asset`:

```ts
if (!identity?.subject) return Response.redirect(`/auth/login?return_to=${encodeURIComponent(request.path + request.search)}`, 307);
```

A middleware reads the request's headers as `headers`, the way every other body does, which is how an API checks a token. `request.headers` holds the same headers as an object, each under its lowercase name:

```ts
export async function middleware({ request, headers, services, next }: MiddlewareCtx) {
  if (request.path.startsWith("/api/") && !(await services.tokens.valid({ header: headers.get("authorization") ?? "" }))) {
    return Response.json({ kind: "unauthorized" }, { status: 401 });
  }
  return next();
}
```

A session write before `await next()` is there when the route runs, and one after it is saved with the response.

The storefront's middleware sends the old `/basket` to `/cart`, serves `/shop` as the catalog and stamps every response. Under `fsr test`, a body test runs it with a `request` in its context, a spec's `fetch` goes through it and `load` follows the redirect and reports where it landed.

## Work after the response

`after(fn)` from `@snapfire/fsr` runs `fn` once the response is written: a count, a log line, a cache to warm, anything the caller should not wait on. A loader, an action, a route handler and middleware can each call it. The work runs whether the body went on to return or to fail.

```ts
export function GET({ params, services }: Ctx<"/go/{id}">) {
  after(async () => {
    await services.fleet.recordVisit({ id: BigInt(params.id) });
  });
  return Response.redirect(`/agents/${params.id}`, 308);
}
```

The function is written in place and takes nothing. It reads the names around it as they stood when `after` was called. It cannot write the session, a cookie or a header of the response, since those went out with the response. The build refuses one that tries. A failure inside it is logged under `fsr::after` and changes nothing the caller saw. The host starts the work when the response body has been sent or dropped. On shutdown it waits for running work inside `server.shutdown_grace`. Under `fsr test` the work runs as soon as the body returns, so a mock sees its calls. The operations console's short link counts each visit this way.

## Keeping a value on the server

`taint(value, why)` from `@snapfire/fsr/host` marks a value as server only for the rest of the request and returns it unchanged. A response to the browser that would carry it is refused with a 500 naming `why`:

```ts
import { taint } from "@snapfire/fsr/host";

export async function load({ services }: Ctx) {
  const account = taint(await services.billing.account(), "the billing account's keys");
  return { plan: account.plan };
}
```

A string needs at least 8 characters, since a shorter one could turn up in ordinary text. Given an object or an array, `taint` marks every string of 8 or more characters inside it and leaves the shorter ones, so `account.plan` above can still be shown. A loader, an action or a route handler can call it. A component cannot.

The host searches what it sends, so a marked string is found wherever the response writes it: whole or inside a longer string, in HTML text or an attribute, in the page's data, in a JSON answer or a header, percent-encoded in a URL. A request that marked something before its response started has its whole body read first, so the refusal replaces the page rather than following half of it. A value marked while a page is already streaming cuts the stream off at the chunk that carries it. The refusal is logged under `fsr::taint` and never carries the value.

`env(name)` from the same module reads a variable of the host's own environment and marks what it reads, so a token never needs a `taint` call of its own:

```ts
import { env } from "@snapfire/fsr/host";

export async function load() {
  const response = await fetch(`${env("API_URL", { plain: true })}/posts`, { headers: { authorization: `Bearer ${env("API_TOKEN")}` } });
  return { posts: await response.json() };
}
```

`{ plain: true }` leaves the value unmarked. It is for a value a page may show, such as a site's name or an address the page also links to. Without it a page that shows the value is refused, which is how a value that should have been plain is found. The name is written out, since the host reads every name a body asks for and refuses to start while one is not set. A marked value has to be at least 8 characters, as any marked string does.

A loader that calls `taint` can still be warmed and prerendered. A cached load keeps the marked values its data holds and marks them again for each request it answers. A load whose data holds a marked value is never written to disk, so the build's `loads.json` and rendered subtrees never carry one. A prerender of a page that shows a marked value fails and names the reason. So does one whose `paths` export answers a marked value, since each answer becomes a URL.

A field a service owns is marked on its contract instead, with `x-sf-server-only` in OpenAPI or `(snapfire.fsr.server_only)` in proto (chapter 202). Every value read from it is marked without a call in the body.

## Keeping a function's answer

`cached(fn, policy)` from `@snapfire/fsr/host` keeps what `fn` answers, so a second call with the same arguments is answered without running it. It is written where a module-level `const` declares the function:

```ts
import { cached } from "@snapfire/fsr/host";
import type { Ctx } from "@snapfire/fsr/host";

export const topSellers = cached(async (services: Ctx["services"], category: string) => {
  const orders = await services.shop.orders({ category });
  return orders.toSorted((a, b) => b.count - a.count).slice(0, 10);
}, { ttl: "5m", tags: ["orders"], scope: "shared" });
```

A loader, an action or a route handler calls it like any other function:

```ts
export async function load({ services, query }: Ctx) {
  return { sellers: await topSellers(services, query.category ?? "all") };
}
```

The policy is spelled the way a contract method's cache is (chapter 202). `ttl` is how long an answer is kept. A write to one of `tags`, by a method that `writes` it or by `invalidate_tags`, drops every answer kept under it. `scope: "shared"` keeps one answer that every caller reads. `scope: "subject"` keeps one per signed-in subject. With no scope, an anonymous call reads the one answer and a signed-in call runs the function. `stale`, which needs `scope: "shared"`, opens a window after `ttl` in which a call is answered with the last answer at once while the function runs again behind it with the same arguments. Its answer replaces the old one. A failed run keeps it. Past `ttl` and `stale` a call waits for the function. The build reads the policy as written, so it is an object literal of string literals. It refuses one the cache cannot read, naming the file and the line.

An answer is kept by the function's id, its arguments and the locale. The build refuses a function whose answer could not be keyed, naming the read: the clock, randomness, the session, a store key, the application's own Rust, a standard member that reads the machine or a method that writes. A function that calls a service through a client carrying the session's token keeps answers for anonymous calls only, unless its scope is `subject`.

The id is the function's file, its name and a hash of its lowered body. A change to the function or to a helper or constant it reads gives it a new id, so it never reads an answer its old body kept. A rebuild starts every function from nothing.

Answers are kept under `[cache]`, in a store bounded by `capacity` that keeps nothing past its `ttl` (chapter 200). Without `[cache]`, `cached` calls the function every time. So does `fsr test`, so a mock sees every call a spec makes.

## Keeping a page's render

The same `cached` wraps a page's or a layout's component, so the render memo keeps its render under a policy of its own:

```tsx
import { cached } from "@snapfire/fsr/host";

export default cached(function Catalog({ products }: { products: Product[] }) {
  return <ul>{products.map((p) => <li key={p.id}>{p.name}</li>)}</ul>;
}, { ttl: "10m", tags: ["catalog"], scope: "shared" });
```

Under `[cache]` the render memo already keeps a page's render, keyed by its data and what it reads of the request, for the one `[cache] ttl`. A policy says how the render of that page and of everything it renders inside it is kept. It is kept for the policy's `ttl`, at most `[cache] ttl`. A write to one of its `tags`, by a method that `writes` it or by `invalidate_tags`, makes the next request render it again. Its scope says who shares it: with no scope a signed-in visitor's request renders it every time, `"subject"` keeps one render per signed-in subject and `"shared"` keeps one for everyone. `stale` serves the last render past `ttl` while the page renders again behind it.

`fsr build` refuses a `shared` page whose render reads the visitor, naming the read: the `identity` or `csrf_token` prop, a loader reading the session or the query and a module it cannot see into. The host refuses the same page at boot. The build knows only the standard extensions, so it counts a call to the application's own extension as reading nothing of the visitor, as the host does. It cannot tell which clients carry the session's token, since the configuration says that, so the host alone refuses a `shared` page whose loader calls one. A page without `cached` is kept as before.

The loader still runs on every request the load memo does not answer, since a render is keyed by the data it rendered. Only a page's or a layout's default export can carry a policy. The build refuses `cached` around any other component, naming the file and the line. A route that renders a `cached` page or layout is never written as a prerendered document, since a document is served without reaching the render memo and its policy would never apply.

A page or a layout that is `shared` with a `stale` window is prerendered as a warm start instead. `fsr prerender` or `Host::prerender` renders it into the prerender directory's renders file. A production boot reads that render in as the page's first entry, already stale. The first request after the boot is answered with the build's render at once while the page renders again behind it. From then on the entry lives by its `ttl` and its tags as usual. A write to one of its tags before that first request means the first request renders the page fresh. Every other `cached` page is left out of prerendering. Development reads no prerender directory, so there the first request renders the page.

## Client navigation

Links are ordinary anchors. With navigation enabled, a same-origin click fetches the destination's payload rather than a new document. Every region of a page carries a segment key, the module plus the parameters and query that produced it and a digest of what it rendered; the client walks the old and new payloads together, keeping every region whose digest is unchanged and replacing the rest. A region that did not change keeps its DOM and its island state, whatever its key became, which is what lets a four-pane page change one pane on a click. The shell survives every click, since its module and inputs never change; a page's own region is replaced when its module or its parameters do, which is what a click from the catalog into a product asks for.

The key includes the query string, which is why `/` and `/?q=filament` are different segments: a search that changed the results must render the grid again. A navigation that changes only the query morphs the region instead of replacing it. The new markup is patched in: an element that stands where it stood keeps its DOM and every island it places again keeps its DOM and its state and takes its new props, so a page island keeps what its reader was doing while the results change around it. A change of path replaces the region. For one navigation, `navigate(href, true, { keep })` decides it either way, as does a `Link` with `keep` or an anchor with `data-sf-keep`. `replace: true` puts the target in place of the current history entry and `scroll: false` leaves the window where it is. Together they suit a control that navigates on every change.

The payload is usually already there when the click lands. Moving the pointer over a link, focusing it or touching it fetches its payload and holds it for thirty seconds, so the click applies what is held and the loader ran while the user was still deciding; a back or forward inside that window makes no request either. An action that revalidates drops everything held, so nothing from before the mutation is shown after it. A link whose loader should not run speculatively says `data-sf-prefetch="none"`.

A component reads the request the address bar names with three hooks, each the counterpart of a loader's field: `usePath()` is `path`, `useQuery()` is `query` and `useParams()` is `params`. Each adapter has them, as it has `useLocale`:

```tsx
import { useParams, useQuery } from "@snapfire/fsr/client/react";

export function Swatches() {
  const { id } = useParams();
  const { colour = "any" } = useQuery();
  return <p>{`product ${id} in ${colour}`}</p>;
}
```

The build lowers each call, so the server renders the value from the request and a navigation re-renders every island that reads one. A route holding a component that reads the query or the params is rendered for each request, as a loader that reads them is. While an intercept is open the hooks answer for the address bar, which names the target.

To animate a navigation, pass `transitions: true` to `enableNavigation` in `src/main.ts`. The swap then runs inside the browser's view transition, which crossfades the old page into the new one unless your CSS says otherwise; the conference app gives its header a `view-transition-name` so it holds still while the page changes. A link opts out with `data-sf-transition="none"`. The navigator skips the animation for a visitor whose system asks for reduced motion.

Pass `activity: true` as well and the page a visitor leaves is held out of the document. Going back to it, by the back button or a link, puts it back as it was left: what was typed in a field, a video's position, a custom element's state and, through history, the scroll. A React island on React 19.2 or later keeps its state too, paused under React's `<Activity>`. A Vue island and a React island on an earlier React would keep running while held, so they are unmounted and mount afresh when the page returns. A server island keeps its state and steps once it is back if a key it reads changed while it was away. The conference app turns both on; type a note on `/venue`, tick an item on its checklist, go to the schedule and press back.

## The lab

Add a route: `routes/deals/page.tsx` with a component that returns a paragraph. Run `fsr check --verbose app` and read the report: `/deals` is listed, with no source since there is no loader. Add a `page.loader.ts` that returns `{ when: ctx.now }`, check again and `deals` appears under sources as `lowered`. The page can now import `DealsProps` and it has a `when: bigint`.

Then add a `loading.tsx` beside it and start the server. Load `/deals` with the network tab open: the document arrives before the loader finishes and the page fills its slot when it does.
