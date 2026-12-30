# 112. Moving an application from Next.js

The question this chapter answers: you have a Next.js application, App Router or Pages Router. What does `fsr migrate` rewrite, what does it leave for you and what do you run next?

**For:** app developers moving a Next.js application.

## The command

```sh
fsr migrate ./my-next-app ./my-fsr-app
```

The first directory is the one holding the Next application's `package.json`; it is read and never written. The second is a new project, scaffolded the way `fsr new --with react` scaffolds one, with the migrated application written over its `app/`. `node_modules`, `.next` and version control are not read. `--no-fetch` skips vendoring React and fetching declarations, as it does for `fsr new`. `--map <file>` names a migration map, below.

The command prints what it wrote, a note for each line it could not rewrite and the commands to run next:

```
from      Next.js App Router
wrote     14 files under ./my-fsr-app
note      app/routes/layout.tsx: the root layout's `<head>` was taken out; a route's head comes from its loader's `meta`
next      fsr add ./my-fsr-app/app clsx date-fns
next      fsr check ./my-fsr-app/app
results   ./my-fsr-app/migration_results.md
```

`fsr add` vendors the packages the application imports. `fsr check` builds and typechecks it, which is where the build names any component it leaves to the browser and why.

`migration_results.md` holds the same notes by file and line, the files left out of the project with why and the commands to run next. It is what to work from when a migration needs more done by hand.

```md
## Left for a person

### `app/routes/layout.tsx`

- the root layout's `<head>` was taken out; a route's head comes from its loader's `meta`

## Removed

| File | Why |
| --- | --- |
| `app/tests/cart.test.ts` | a vitest test that uses `vi.mock` (line 4), which FSR's testing API does not have |
| `app/src/cart-fixtures.ts` | only what was left out imported it |
```

A file is left out only when the migrated project could not use it. It is still in the application the project was migrated from.

- A vitest test becomes a spec. `cart.test.ts` is renamed `cart.spec.ts` and imports `describe`, `it`, `test`, `expect`, `vi` and the four hooks from `@snapfire/fsr/client/testing`. It moves when every name, every `vi` member and every matcher it uses is one a spec has. A test that uses anything else is left out. So is a test that imports `@snapfire/fsr/host` or `@snapfire/fsr/terminal`, directly or through a script it imports, because a spec cannot load either.
- A script that imports a package the map marks `absent` could never load. Neither could a script that imports one of those. Both are left out.
- A script whose every importer was left out goes with them. A script nothing imported in the application as it came stays.

`fsr migrate` reads ES modules only. When a page, a layout, a route handler or a file they import is CommonJS, `require` or `module.exports`, nothing is written: the command names each such file and the line that shows it, to be rewritten as `import` and `export` first. `next.config.js` and a server entry beside the application are not migrated, so CommonJS there is not refused.

## Where the files go

| Next.js | FSR |
| --- | --- |
| `app/` or `src/app/` | `app/routes/`, every directory and route file kept |
| `app/@modal/` | `app/routes/slots/modal/` |
| `pages/about.tsx`, `pages/blog/[slug].tsx` | `app/routes/about/page.tsx`, `app/routes/blog/[slug]/page.tsx` |
| `pages/api/hello.ts` | `app/routes/api/hello/route.ts` |
| `pages/_app.tsx` | `app/routes/layout.tsx` |
| `pages/404.tsx` | `app/routes/not-found.tsx` |
| `public/` | `app/public/` |
| `middleware.ts` | `app/middleware.ts` |
| `components/`, `lib/` and every other source directory | `app/src/` |
| `*.test.tsx` beside a route, `__tests__/`, `e2e/` | `app/tests/` |
| `next.config.js`, `tsconfig.json`, lockfiles, `.env` | not carried over |

Every import follows the file it names. A relative specifier is rewritten for both files' new directories. A `tsconfig.json` alias such as `@/components/Nav` becomes `@src/components/Nav`. A page written as `page.jsx` or `page.js` stays as it is, since FSR reads route files in JavaScript too.

## What is rewritten

| Next.js | FSR |
| --- | --- |
| `export const metadata = { title, description }` | `meta` in the route's loader. `alternates`, `openGraph`, `twitter`, `robots`, `authors`, `facebook` and `other` written out whole go through `fromNextMetadata(...)`; one that reads a value from the module is a note |
| `generateMetadata` awaiting what `load` already returns, `params` or `searchParams` | `meta` in the route's loader, reading those values from `data`, `params` and `query` and returning `fromNextMetadata(...)` of the same object |
| `<Head><title>…</title></Head>` in a page | `meta` in the route's loader, reading the page's props from `data` |
| an `async` page or layout | its awaits in `load` in the route's loader, the page receiving what its markup reads as props |
| `await params`, `searchParams` | `params`, `query` |
| `notFound()` in what moves to the loader | `fail("not_found", …)` |
| `getStaticProps`, `getServerSideProps` | `load`, returning the props themselves |
| `getStaticPaths` | `paths`, one params object per path; a path written as a string is a note |
| `GET(request, { params })` and the other exports of a `route.ts` | the same export taking the context: `request.json()` is `input`, `searchParams.get("q")` is `query.q` and `params` is read without `await`. `NextResponse.json` and `NextResponse.redirect` are `Response`'s own |
| `cookies()` and `headers()` from `next/headers` in a loader, a route handler or an action | the `cookies` and `headers` of its context. `cookies.set(name, value, options)` is `cookies.set({ name, value, ...options })` |
| `<form action={save}>` with an action imported from a `"use server"` module | `<form method="post" action="/_sf/action/<id>.save">` |
| `[[...slug]]` | `[...slug]`, with a note: it needs at least one segment. `params.slug` of either catch-all is one string, `a/b`, where Next gives an array |
| a Jest, Vitest or Testing Library test | a spec, `*.spec.tsx`, that imports from `@snapfire/fsr/client/testing` and awaits each `render` and event (chapter 107). A test that uses what a spec lacks is left out, as is one of Playwright, Cypress or Storybook. `migration_results.md` says why for each |
| `JSX.Element`, `useRef<T>()`, `import "server-only"` | `React.JSX.Element`, `useRef<T \| undefined>(undefined)` as React 19 types them. The import is taken out |
| `<style jsx>` | `<style>`, with a note when it was not `global`, since its rules now reach the whole page |
| `pages/_app`'s `<Component {...pageProps} />` | the layout's `children` |
| `next/link` | `Link` from `@snapfire/fsr/components`, its `href` the address `as` named when it had one; `useLinkStatus` from `@snapfire/fsr/client/react` |
| `.eslintrc.json`, `package.json`'s `eslintConfig` or `eslint.config.js` | `fsr.lint.toml` at the project root (chapter 307); a rule, preset or key with no counterpart is a note |
| `catchError` or `unstable_catchError` from `next/error` | `catchError` from `app/src/catch-error.tsx`, which `fsr migrate` writes: a React error boundary whose fallback gets the wrapper's props and `{ error, retry, reset }`, `retry` refreshing the page first. It catches what throws inside its own React tree, a React island placed in its children included |
| `unstable_rethrow` from `next/navigation` | dropped with a note: `redirect` returns a `Response` and nothing FSR does is thrown for a `catch` to swallow |
| `after` from `next/server` | `after` from `@snapfire/fsr`, written by hand: `fsr migrate` does not rewrite the import yet |
| a `"use cache"` function, its `cacheLife` and its `cacheTag` | `cached(fn, { ttl, tags, scope: "shared" })` from `@snapfire/fsr/host`, with the function written as a module-level `const`. `ttl` is the profile's `revalidate`: `default` 15m, `seconds` 1s, `minutes` 1m, `hours` 1h, `days` 1d, `weeks` 7d, `max` 30d; an object's `revalidate` in seconds, its `expire` when it names none. A `"use cache"` module makes each function it declares one. A page's or a layout's component marked `"use cache"` becomes `export default cached(function Page() { ... }, policy)`, whose render the render memo keeps. Any other component marked so is left as written. Each rewrite is a note. A profile `next.config` defines, a tag that is not a literal, `"use cache: private"` and `"use cache: remote"` leave the function as written, with a note |
| `experimental_taintUniqueValue` and `experimental_taintObjectReference` from `react` | `taint(value, why)` from `@snapfire/fsr/host`, written by hand. It marks strings of 8 or more characters, an object's included. The host refuses any response that carries one |
| `next/image` | `Picture` from `@snapfire/fsr/components` |
| `next/font/google` | a `[fonts.<key>]` table in `config/fsr.common.toml` and a `font-<key>` class over `--font-<key>` |
| `<html>` and `<body>` in a route layout or in the layout component it re-exports (`export default BaseLayout`) | a fragment and a `<div>`, since the host writes the document |
| a stylesheet imported for its effect, `import "./globals.css"`, in the app or a workspace package | kept beside the module that imports it, which FSR links on the documents whose route reaches that module, as Next loads it with the route; a package sheet's relative `url()`s bring the files they name. One that uses Tailwind moves under `app/styles/`, which every document links, with each `url()` rewritten to reach its files from there |
| a CSS module, `import styles from "./card.module.css"` | kept as written: FSR scopes the classes and links the module on the documents whose route reaches the component |
| `next/script`'s `<Script src>` in a page or layout | a `scriptTag` row in the route's `meta` head, `lazyOnload` loading on `idle` |
| `GoogleMapsEmbed`, `YouTubeEmbed` from `@next/third-parties/google` | the `<iframe>` each renders |

A loader that only titles its route exports `meta` and no `load`:

```ts
export const meta = () => ({ title: "About", description: "Who we are" });
```

An async server component moves the same way whether it is the page or a component the page places. The page's own awaits become its loader:

```tsx
// app/page.tsx, before
import { db } from "../lib/db";

export default async function Home() {
  const products = await db.products();
  return <ProductGrid products={products} />;
}
```

```ts
// app/routes/page.loader.ts, after
import { db } from "../src/lib/db";

export async function load() {
  const products = await db.products();
  return { products };
}
```

```tsx
// app/routes/page.tsx, after
export default function Home({ products }) {
  return <ProductGrid products={products} />;
}
```

A component further down that awaits a read known before it renders, one whose arguments come from no prop or state, has the read moved to the loader of each page that places it. The loader seeds the result in the store and the component reads it with `useStore`, from a key the migration declares in `app/src/store.ts`. A read only a later render makes, a component placed under `tab === "posts" &&`, moves the same way and is noted, since its data now loads with the page.

A component the page places under `<Suspense>` keeps the page from waiting, as it did in Next. The loader starts the read and does not wait for it, the page hands the field to the component and the component reads it with `use`:

```tsx
// before, components/Reviews.tsx
export default async function Reviews() {
  const reviews = await getReviews();
  return <ul>{reviews.map((r) => <li key={r.id}>{r.text}</li>)}</ul>;
}
```

```ts
// after, app/routes/page.loader.ts
export async function load() {
  const reviewsReviews = getReviews();
  return { reviewsReviews };
}
```

```tsx
// after, app/src/components/Reviews.tsx
import { use } from "react";

export default function Reviews({ reviewsReviews }: { reviewsReviews: Promise<any> }) {
  const reviews = use(reviewsReviews);
  return <ul>{reviews.map((r) => <li key={r.id}>{r.text}</li>)}</ul>;
}
```

```tsx
// after, app/routes/page.tsx
<Suspense fallback={<p>Loading reviews</p>}>
  <Reviews reviewsReviews={reviewsReviews} />
</Suspense>
```

The server sends the page with the fallback and streams the reviews in when they arrive, which chapter 100 covers. The read moves this way when every page that reaches the component places it itself, each time under a `<Suspense>`, the component is a `.tsx` file and it takes no props. Any other component has its read awaited in the loader and seeded in the store.

`fromNextMetadata`, from `@snapfire/fsr/head`, writes a Next `Metadata` object as the head: the title (`{ absolute }` as an absolute title), the description, `alternates` as the canonical and one alternate per language, `openGraph` and `twitter` as their properties and images, `robots`, `authors`, `facebook` as `fb:app_id` and `fb:admins` and `other` as one `<meta name>` per value. Fields with no head element, `icons` and the title template among them, are left out. A `generateMetadata` that awaits something `load` does not return stays in the page with a note. So does one that awaits inside the object it returns.

## Workspace packages

An application in a pnpm, npm or yarn workspace often imports packages of the same workspace by a `workspace:` range: a shell that wraps Next, a component library, utilities. Those are source, so `fsr migrate` brings them in rather than leaving bare imports the build cannot follow. It finds the workspace root above the application (`pnpm-workspace.yaml` or the `workspaces` field of a `package.json`), follows the application's `workspace:` dependencies and theirs, then follows the application's imports through each package's `exports`: exact subpaths, `*` patterns and condition objects, where the `import`, `default` or `browser` entry is taken, with a note when `node` names another file. Only the files the application reaches are copied, under `app/src/packages/<name>/`. Every import of them is rewritten to follow, so the rest of the migration rewrites them too. An alias in the application's own `tsconfig.json` that points into a package, a shim standing in for one of its modules, wins over that package's `exports` as it does for TypeScript. The packages' own npm dependencies join the `fsr add` line.

## The migration map

A codebase that wraps Next in its own shell calls the wrapper everywhere, `getLocale()` from the shell instead of reading the locale off the route, the shell's `Link` and `notFound`. The rules above match Next's modules, so they would miss every one of those calls. A migration map says what the wrapper stands for. `fsr migrate` then rewrites each call as it rewrites the framework's own. It is a handwritten file, `migrate.toml`, read by `fsr migrate` alone: nothing at build or run time reads it. It can be deleted once the migration is done.

```toml
#:schema ./migrate.schema.json

# The shell's notFound is Next's: the rewrite to `fail` applies.
[map."@shell/navigation/server#notFound"]
to = "next/navigation#notFound"

# A module stands for a module: every export of it is imported from there.
[map."@shell/navigation/client"]
to = "next/navigation"

# Its Link is FSR's.
[map."@shell/navigation#Link"]
to = "@snapfire/fsr/components#Link"

# A deployment value the shell reads from the environment, a `[public]` key wherever it is read.
[map."@shell/env#environment"]
to = "@snapfire/fsr/config#environment"

# A locale read off the URL, in the route's loader.
[map."@shell/i18n/server#getLocale"]
call = "params.locale"

# A call with arguments: $0, $1 and onward are what the call passed.
[map."@shell/flags#flag"]
call = "(config[$0] ?? $1)"

# Setup FSR does itself.
[map."@shell/telemetry#initTelemetry"]
drop = true

# Something a person rewrites, named wherever it is imported.
[map."@shell/i18n/server#getTranslations"]
note = "translations move to the locale catalogs"
```

Each key under `map` is a module or one export of it after `#`, with `#default` for a default export; an export's entry wins over its module's. An entry gives exactly one of these. `note` may go with any of them or stand alone:

| Field | What it does |
| --- | --- |
| `to` | the import is rewritten to the module or export named, so whatever applies to that export applies here: a Next export is then rewritten by the rules above, an FSR export is used as it is. A module's entry takes a module |
| `call` | a call to the export or an `await` of it becomes the expression in a route module, where the route's loader runs it with the request in reach. A call anywhere else is left with a note |
| `drop` | each statement that only calls the export is removed with its import. A call inside an expression is left with a note |
| `absent` | the package is not there when the application runs, as an optional dependency is on a machine that could not build it. Each `import()` of it is written as a rejected promise, so the application's own handling of the failure runs. A module of the application that imports it could not load either: it is left out of the project, each `import()` of it is the same rejection and each type read from it is `any`. The package is left out of the `fsr add` line. Goes on a module's key |
| `note` | the text is noted at each import of the module or export |

`fsr migrate` reads `migrate.toml` from the application's root and from the root of each workspace package it brings in, so a shell can ship the map for itself and every application using it migrates the same way; the application's entries win over a package's. `--map <file>` reads that file in place of the application's own. `fsr migrate --schema` prints the file's JSON Schema; save it beside the map and name it on the first line, as above, for completion and checking in an editor. An entry that gives more than one of `to`, `call` and `drop` is noted and not applied. So is a module that stands for an export.

## Server actions

Each async function a `"use server"` module exports becomes an action in the `actions.ts` of the route it belongs to, the nearest directory at or above the module holding a page. Its one typed parameter becomes its input and the type moves under `app/schemas/`:

```ts
// app/actions.ts, before
"use server";
import { Feature } from "./types";

export async function upvote(feature: Feature) {
  await kv.hset(`item:${feature.id}`, feature);
  revalidatePath("/");
}
```

```ts
// app/routes/actions.ts, after
import { action } from "@snapfire/fsr/host";
import type { ActionCtx } from "@snapfire/fsr/host";
import type { Feature } from "@schemas/feature";

export const upvote = action(async ({ input }: ActionCtx<Feature>) => {
  const feature = input;
  await kv.hset(`item:${feature.id}`, feature);
});
```

`revalidatePath` and `revalidateTag` are dropped, since an action revalidates its route. A caller imports `actions` from `@generated/client` and calls `actions.$root.upvote(feature)`.

An action taking a `FormData` it reads only as `formData.get("key")` takes those keys as its input. The pass writes the input type, every field a `string`, since that is what a form posts; the host coerces each field against the type, so changing one to `number` is all a numeric field needs:

```ts
// app/schemas/createuserinput.ts
export interface CreateUserInput {
  name: string;
  email: string;
}
```

Each read becomes `input.name`. An action that reads its `FormData` any other way, takes no type or takes more than one argument is left where it was with a note. When that module was `actions.ts`, the actions left behind move to `server-actions.ts`, since FSR reads every export of `actions.ts` as an action.

An action a component declares in its own body moves to the route's `actions.ts` the same way. What it reads of the component joins its input. Each `<form action={deletePost}>` posts those values as hidden fields beside the CSRF token; `next/form`'s `<Form>` becomes a `<form>` that does the same:

```tsx
// app/posts/[id]/page.tsx, before
export default async function Post({ params }) {
  const { id } = await params;
  const postId = parseInt(id);
  async function deletePost() {
    "use server";
    await db.remove(postId);
  }
  return <form action={deletePost}><button>Delete</button></form>;
}
```

```tsx
// app/routes/posts/[id]/page.tsx, after
export default function Post({ postId, csrf_token }: PostsIdProps) {
  return <form method="post" action="/_sf/action/posts.$id.deletePost">
    <input type="hidden" name="_csrf" value={csrf_token ?? ""} />
    <input type="hidden" name="postId" value={postId} />
    <button>Delete</button></form>;
}
```

A captured value is typed `number` when `parseInt`, `parseFloat`, `Number` or a numeric literal made it and `string` when a string, a template or the route's `params` did. An action that reads anything else of the component is left where it was with a note. So is one used other than as a form's `action`. A `redirect()` or `permanentRedirect()` the action makes as a statement becomes `redirect` from `@snapfire/fsr`, which sends the form post to that path; one inside an expression leaves the action where it was with a note.

## Prisma

An application with a `schema.prisma` gets a Rust service in place of the Prisma client. Each model becomes a record in `src/db.rs` and each distinct call a loader makes becomes a method on `Db`, holding the call in its doc comment and a `todo!()` for its query:

```rust
/// `model Product` from `schema.prisma`.
#[derive(Record, Clone)]
pub struct Product {
  pub id: i32,
  pub name: String,
  /// A `Decimal`: the value model has no decimal, so it travels as its text.
  pub price: String,
  pub category: Option<Category>,
  pub category_id: i32,
}

#[service]
impl Db {
  /// `prisma.product.findMany({ include: { category: true } })`
  pub fn product_find_many_with_category(&self) -> Result<Vec<Product>, ServiceError> {
    todo!("the query the doc comment names")
  }
}
```

A relation is an `Option` or a `Vec`, empty unless the call includes it. A value the call reads at request time, directly under `where` or `data` and keyed by one of the model's fields, becomes a parameter typed from that field: `prisma.post.findUnique({ where: { id: postId } })` is `services.db.postFindUniqueById({ id: postId })` answered by `post_find_unique_by_id(&self, id: i32)`. Any other request-time value, such as `{ title: { contains: q } }`, is a note and the call is left for you, with the client module and `schema.prisma` kept until every call is a method. A call in an action becomes a method the same way, the action taking `services` from its context. The loader calls the method through `services`:

```ts
import type { Ctx } from "@snapfire/fsr/host";

export async function load({ services }: Ctx<"/">) {
  const products = await services.db.productFindManyWithCategory();
  return { products };
}
```

A type imported from `@prisma/client` is imported from `@generated/client`, which `fsr build` writes from the records. The schema, the client module and `prisma.config.ts` are removed. `src/main.rs` and `Cargo.toml` start the host with the service; write each query with sqlx or the database crate of your choice, then run `fsr build app` and `cargo run`.

## Public environment variables

A `process.env.NEXT_PUBLIC_*` read becomes a `[public]` key in `config/fsr.common.toml`, the prefix dropped and the name lowercased, declared empty for each deployment to set. A page, a layout or any module below one imports the value from the config module, where the variable was read:

```tsx
// app/layout.tsx, before
export default function RootLayout({ children }: { children: React.ReactNode }) {
  return <html><GoogleAnalytics gaId={process.env.NEXT_PUBLIC_GA_ID as string} /><body>{children}</body></html>;
}
```

```tsx
// app/routes/layout.tsx, after
import { ga_id } from "@snapfire/fsr/config";

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return <html><GoogleAnalytics gaId={ga_id as string} /><body>{children}</body></html>;
}
```

A module constant that held the variable, `const API_KEY = process.env.NEXT_PUBLIC_GOOGLE_API_KEY`, keeps its name and reads `google_api_key`. A file that already uses the key's name imports it under another, `import { key as keyValue }`. A loader reads the value from its context instead, as `config.ga_id`. It takes `config` beside what it destructures. A read in `actions.ts`, `route.ts`, `middleware.ts` or `theme.ts` is a note, since those bodies read `config` from their context too.

`process.env.NODE_ENV` becomes `releaseEnv`, the release environment the host was started under (chapter 200), imported the same way or read as `config.releaseEnv` in a loader. No `[public]` key is declared for it, since the host fills it.

## Server-only environment variables

A `process.env` read of any other variable becomes `env("NAME")` from `@snapfire/fsr/host`, in a loader, an action, a route handler, middleware and any module that holds no JSX. The value is marked server only, so a response that would carry it to the browser is refused (chapter 100). A variable a page is meant to show is read as `env("NAME", { plain: true })`, which is a change you make by hand where the refusal names the variable. The host refuses to start while a variable a body reads is not set.

## Navigation hooks

The hooks of `next/navigation` that read the address are imported from the React adapter under FSR's names: `usePathname` is `usePath`, `useSearchParams` is `useQuery` and `useParams` keeps its name. `useQuery()` answers a plain object, so `searchParams.get("tag")` becomes `(searchParams.tag ?? null)` and `searchParams.has("tag")` becomes `("tag" in searchParams)`.

`useRouter` has no counterpart. What its answer was called for becomes a function of the client:

| Next | FSR |
| --- | --- |
| `router.push(to)` | `navigate(to)` |
| `router.replace(to)` | `navigate(to, false)` |
| `router.push(to, options)` | `navigate(to, true, options)` |
| `router.refresh()` | `refresh()` |
| `router.prefetch(to)` | `prefetch(to)` |
| `router.back()`, `router.forward()` | `history.back()`, `history.forward()` |

The `const router = useRouter()` line goes and `router` leaves any dependency list that held it.

## The Pages Router's `useRouter`

The Pages Router's router, `useRouter` from `next/router`, holds the address as well as the functions that change it. What a component read from it reads a hook of the React adapter. What it called becomes a function of the client:

```tsx
import { useRouter } from "next/router";

export default function Languages() {
  const router = useRouter();
  const { locales, locale: active } = router;
  return (
    <nav>
      {locales.map((tag) => (
        <button key={tag} disabled={tag === active} onClick={() => router.push(`/${tag}${router.pathname}`)}>
          {tag}
        </button>
      ))}
    </nav>
  );
}
```

```tsx
import { useLocale, useLocales, usePath } from "@snapfire/fsr/client/react";
import { navigate } from "@snapfire/fsr/client";

export default function Languages() {
  const locales = useLocales();
  const active = useLocale();
  const path = usePath();
  return (
    <nav>
      {locales.map((tag) => (
        <button key={tag} disabled={tag === active} onClick={() => navigate(`/${tag}${path}`)}>
          {tag}
        </button>
      ))}
    </nav>
  );
}
```

| Next | FSR |
| --- | --- |
| `locale` | `useLocale()` |
| `locales` | `useLocales()` |
| `defaultLocale` | the default `[locales]` declares, written out |
| `pathname`, `route`, `asPath` | `usePath()` |
| `query.id` in a page or a layout | `useParams().id` when the route has an `[id]`, else `useQuery().id`, each hook bound to a name first |
| `query` anywhere else | `{ ...useQuery(), ...useParams() }`, each hook bound to a name of its own first |
| `isFallback`, `isPreview` | `false` |
| `isReady` | `true` |
| `router.push(to)`, `router.push(route, as)` | `navigate(to)`, `navigate(as)` |
| `router.replace(to)`, `router.replace(route, as)` | `navigate(to, false)`, `navigate(as, false)` |
| `router.prefetch(to)` | `prefetch(to)` |
| `router.back()` | `history.back()` |
| `router.reload()` | `location.reload()` |

Next's `query` holds the route's parameters and the query string together. A page or a layout knows its route, so each key it reads comes from the one that has it. A shared component does not, so it reads an object of both, as it does wherever `query` is read whole.

The hooks are called where `useRouter()` was, so a field read inside a callback still reads a name bound at the top of the component. A field takes the name the component gave it when nothing else in the component has that name. The default import, `Router.push(to)`, is rewritten the same way.

Two of these differ from Next and each gets a note:

- `pathname` and `route` named the route's pattern, `/post/[id]`. `usePath()` answers the path asked for, `/post/7`. In a page of a route with no parameter the two are the same and there is no note.
- `asPath` held the query string. `usePath()` answers the path alone.

The router stays, with a note, where the pass has nothing to write: `router.events`, `beforePopState`, `withRouter`, a `push` or `replace` given an object or a third argument and a router handed on as a value. What the pass could write in that file is still written.

## Locales from `next.config`

The Pages Router routes locales from `i18n` in `next.config`. FSR routes them the same way: a locale is the path's first segment and the default locale has none. So the block becomes `[locales]` in the configuration:

```js
module.exports = {
  i18n: { locales: ["en", "fr", "de"], defaultLocale: "fr", localeDetection: false },
};
```

```toml
[locales]
supported = ["en", "fr", "de"]
default = "fr"
order = ["prefix"]
```

`localeDetection: false` is `order = ["prefix"]`: the locale comes from the path and never from the cookie or `Accept-Language`. `domains` has no counterpart and gets a note. The `i18n` block of `next-i18next.config` is read the same way.

`defaultLocale` in a data function's context is that default written out, `const defaultLocale = "fr";`. `locale` and `locales` are fields of FSR's loader context already.

A translation pass declares no locales of its own once this block has.

## Translations from next-intl

An application that imports next-intl has its messages and its translator calls moved onto FSR's catalogs and `t`.

Each JSON message file named for a locale, `en.json` or `pt-BR.json`, under a directory called `messages`, `locales`, `translations`, `lang` or `i18n` is merged into `app/locales/<tag>.yaml`. The nesting stays, so a namespace is still a mapping. The messages are ICU MessageFormat already and are written as they stood. One FSR's reader refuses, such as a date written with a skeleton, gets a note with its key and stops `fsr build` until it is rewritten.

A translator is a function next-intl hands back for a namespace. FSR has one `t` that takes the whole key, so the translator's line goes and each call names its namespace:

| next-intl | FSR |
| --- | --- |
| `const t = useTranslations("Cart")` | the line goes |
| `const t = await getTranslations({ locale, namespace: "Cart" })` | the line goes |
| `t("title")` | `t("Cart.title")` |
| `t("count", { count })` | `t("Cart.count", { count })` |
| `t.rich("terms", { name, b: (chunks) => <b>{chunks}</b> })` | `rich("Cart.terms", { name }, { b: (chunks) => <b>{chunks}</b> })` |
| `useLocale()` | `useLocale()` from the React adapter |
| `<NextIntlClientProvider messages={messages}>` | a fragment, since a page reads its messages from the document |

Each translator keeps its own namespace, so two components of one file may each call theirs `t`.

A `messages` property that loads the message files, as a loader returned it for the provider, goes from the object that held it.

A file is left as it was, with a note on the line, when a translator in it cannot be followed: a key that is not a string written out, a translator handed on as a value, `t.raw`, `t.markup` or `t.has`. The provider's `timeZone`, `now` and `formats` go with it and get a note. `useFormatter`, `getMessages` and the other exports stay imported and are noted.

### next-intl's navigation

A module that exports what `createNavigation(routing)` hands back is taken apart. Each file that imported from it gets FSR's own:

| From the navigation module | FSR |
| --- | --- |
| `Link` | `Link` from `@snapfire/fsr/components` |
| `usePathname` | `usePath` from the React adapter |
| `useRouter` | `navigate`, `refresh` and `prefetch`, as the navigation hooks above |
| `redirect`, `permanentRedirect` | FSR's `redirect` |
| `getPathname` | left imported, with a note |

next-intl's `Link` wrote the request's language into each address. FSR's `Link` writes an address as it stands, so the language is written into each `href` and the site's addresses stay what they were:

```tsx
// before
<Link href="/about">About</Link>
<Link href="/" locale="de">Deutsch</Link>

// after
const locale = useLocale();
<Link href={`/${locale}/about`}>About</Link>
<Link href="/de">Deutsch</Link>
```

`const locale = useLocale();` is added once to the function that holds the links, unless it has a `locale` already. A link whose `href` is an object and one outside a function with a body get a note.

`defineRouting({ locales, defaultLocale })` becomes `[locales]` in the configuration. Its `pathnames`, `localePrefix` and `domains` have no counterpart: a locale is a path prefix, the default locale is served without one and a path is the same in every language. The navigation module, the routing module and a `middleware.ts` that only exports `createMiddleware(routing)` are removed, each named with its reason.

## Translations from react-intl

An application that imports react-intl has its message files and its uses of them moved onto FSR's catalogs and `t`.

Each `<tag>.json` under `lang/`, `compiled-lang/`, `locales/`, `messages/`, `translations/`, `i18n/` or `intl/` becomes `app/locales/<tag>.yaml`. A file holds `id: "message"` or what the extractor writes, `id: { defaultMessage, description }`. A dotted id is a key under a namespace, as a catalog nests one.

| react-intl | FSR |
| --- | --- |
| `<FormattedMessage id="cart.count" values={{ count }} />` | `{t("cart.count", { count })}` |
| `intl.formatMessage({ id: "title" })` | `t("title")` |
| `<FormattedNumber value={total} />`, `intl.formatNumber(total, options)` | `new Intl.NumberFormat(localeTag(), options).format(total)` |
| `<FormattedDate value={day} />`, `intl.formatDate(day, options)` | `new Intl.DateTimeFormat(localeTag(), options).format(day)` |
| `intl.locale` | `localeTag()` |
| `<IntlProvider>` | a fragment, since a page reads its messages from the document |

A message written with no id, `<FormattedMessage defaultMessage="Hello" description="Greeting" />`, is found in the message files by its text and its description and read by the id it has there. `const intl = useIntl()` goes when nothing reads `intl` any more and the import of react-intl keeps only what is still used. What a hook handed the provider alone, `const { locale, defaultLocale } = useRouter()`, goes with the provider.

The locales the message files were written for become `[locales]` in the configuration.

A use is left as it was, with a note, when its message carries no id and no file holds it, when it hands the message a function for a tag, when it takes an option the pass has no place for and when it is `<FormattedRelativeTime>`, `<FormattedPlural>` or another export the pass does not write.

## Translations from i18next

An application that imports react-i18next or next-i18next has its resource files and its uses of them moved onto FSR's catalogs and `t`.

Each `<tag>/<namespace>.json` under `locales/`, `translations/`, `i18n/`, `lang/` or `messages/` goes into `app/locales/<tag>.yaml` under the namespace's name. A `<tag>.json` there is the locale's one namespace and its keys stand at the top. The messages are written as ICU MessageFormat:

```json
{ "title": "Your cart", "items_one": "{{count}} item", "items_other": "{{count}} items" }
```

```yaml
cart:
  title: "Your cart"
  items: "{count, plural, one {# item} other {# items}}"
```

* `{{name}}` is `{name}`. A brace or an apostrophe ICU would read as syntax is quoted.
* The keys of a plural fold into one message under the key they share. `_zero` is the case `=0`, since i18next reads it for a count of 0 in every language. `_ordinal_one` and the others fold into a `selectordinal`.
* A numbered tag, `<0>text</0>`, takes a name: `<t0>text</t0>`.
* `$t(key)` and an i18next format such as `{{when, datetime}}` have no ICU form and get a note with the key.

| i18next | FSR |
| --- | --- |
| `const { t } = useTranslation("cart")` | gone |
| `t("title")` | `t("cart.title")` |
| `t("items", { count })` | `t("cart.items", { count })` |
| `t("common:hello", { name, defaultValue: "Hello" })` | `t("common.hello", { name })` |
| `useTranslation("cart", { keyPrefix: "summary" })` then `t("total")` | `t("cart.summary.total")` |
| `<Trans i18nKey="note" count={n} components={{ bold: <strong /> }} />` | `{rich("common.note", { count: n }, { bold: (children) => <strong>{children}</strong> })}` |

A call that names no namespace reads the one `defaultNS` names in the application's own setup, `common` under next-i18next and `translation` otherwise.

A file's translations are left as they were, with a note for each reason, when a key is not a string written out, when a call takes `context` or another option `t` has no place for, when `t` or `i18n` is handed on as a value and when a `<Trans>` names its message by its children. The file that calls `i18next.init` gets a note saying it can go: FSR reads its catalogs itself and takes its locales from `[locales]` in the configuration.

The locales the resource files were written for become `[locales]` in the configuration. The default is what `fallbackLng` names, else `en`.

## Translations from next-translate

An application that imports `next-translate/useTranslation` or `next-translate/Trans` is moved the way an i18next application is. Its `locales/<tag>/<namespace>.json` files become `app/locales/<tag>.yaml`, `t("home:title")` becomes `t("home.title")` and `<Trans i18nKey components>` becomes `rich`.

next-translate differs from i18next in these ways:

- A count written after a key, `cart_0`, is the case for that count alone: `{count, plural, =0 {No items} one {# item} other {# items}}`.
- `lang` from `useTranslation()` becomes `const lang = useLocale();` from `@snapfire/fsr/client/react`.
- An element of `components` with children of its own keeps them where the message's tag wraps nothing. `<1></1>` beside `<a href="/docs">the docs</a>` shows "the docs".

`i18n.json` is read for `defaultLocale` and `defaultNS` and is not carried over. The locales become `[locales]` in the configuration.

## Translations from Lingui

An application that imports Lingui's macros has its PO files and its uses of them moved onto FSR's catalogs and `t`.

Lingui names a message by its text. FSR names one by a key, so the pass gives each message a key made of its first words and writes every `<tag>/<catalog>.po` into `app/locales/<tag>.yaml` under the catalog's name:

```po
msgid "Hello {name}, read <0>the terms</0>"
msgstr "Hej {name}, läs <0>villkoren</0>"
```

```yaml
messages:
  hello_read_the_terms: "Hej {name}, läs <t0>villkoren</t0>"
```

A numbered tag takes a name, `<t0>`. A numbered argument does too, `{arg0}`. A message whose PO entry carries an id of its own keeps that id as its key.

| Lingui | FSR |
| --- | --- |
| `<Trans>Hello World.</Trans>` | `{t("messages.hello_world")}` |
| `` t`Go to page 2` `` | `t("messages.go_to_page_2")` |
| `<Plural value={count} one="# book" other="# books" />` | `{t("messages.book_books", { count })}` |
| `<Trans>Hello {name}, read <Link href="/terms">the terms</Link></Trans>` | `{rich("messages.hello_read_the_terms", { name }, { t0: (children) => <Link href="/terms">{children}</Link> })}` |
| `<I18nProvider>` | a fragment |

A message the PO files do not hold is added to the catalog of the locale `lingui.config` names as `sourceLocale`, with a note. The other locales show that text until they have their own.

`i18n` from `@lingui/core`, `useLingui`, `msg` and `defineMessage` are left with a note. What loads and activates a catalog can go, since FSR reads its catalogs itself.

The locales the PO files were written for become `[locales]` in the configuration, with `sourceLocale` as the default.

## Translations from rosetta

rosetta is a table and a lookup with no bindings for React, so an application wraps an instance in a context of its own. The pass moves what it can see and notes the wrapper.

Each `<tag>.json` under `locales/`, `lang/`, `i18n/`, `translations/`, `messages/` or `dictionaries/` becomes `app/locales/<tag>.yaml`. `{{name}}` is written `{name}` and a place in a list, `{{0}}`, takes a name, `{arg0}`.

| rosetta | FSR |
| --- | --- |
| `i18n.t("intro.welcome", { username })` | `t("intro.welcome", { username })` |
| `i18n.locale()` | `localeTag()` |
| `const i18n = rosetta()` and its import | gone, when every use of `i18n` was rewritten |

These are left with a note:

- `i18n.locale("de")`, `i18n.set` and `i18n.table`. FSR reads the catalogs and the request's locale itself, so the call can go.
- A wrapper that hands `t` its arguments spread, `(...args) => i18n.t(...args)`. Call `t` from `@snapfire/fsr/client` where the wrapper's `t` is called and take the wrapper out.
- A call that names a language of its own in third place.

## An `import()` of a locale's messages

A react-intl, i18next or rosetta application often loads a locale's messages with an `import()` that names the file, `` import(`../lang/${locale}.json`) ``. FSR reads `app/locales/<tag>.yaml` itself. So each such import is rewritten to answer an empty table, with a note:

```ts
return Promise.resolve({ default: {} }).then((module) => module.default);
```

What hands the table on, a prop or a provider's `messages`, can go.

## A route directory named for the locale

An application that routes its locales itself keeps its pages under `app/[lang]/` or `pages/[lang]/`. Once the migration has declared `[locales]`, FSR takes a supported locale off the front of the path before it routes, so `/de/about` asks for the page at `/about` and nothing under `[lang]` would be reached. The migration moves those files up one directory. The addresses stay what they were.

The directory may be named `[lang]`, `[locale]`, `[lng]` or `[language]`. What read the parameter reads the request's locale:

```ts
// app/[lang]/blog/[slug]/page.tsx, as its loader stood before the move
export async function load({ params, services }: Ctx<"/{lang}/blog/{slug}">) {
  const { lang, slug } = params;
  return { post: await services.posts.read(lang, slug) };
}
```

```ts
// app/routes/blog/[slug]/page.loader.ts
export async function load({ params, services, locale }: Ctx<"/blog/{slug}">) {
  const { slug } = params;
  const lang = locale;
  return { post: await services.posts.read(lang, slug) };
}
```

| Before | After |
| --- | --- |
| `params.lang` in a loader | `locale` from the loader's context |
| `ctx.params.lang` | `ctx.locale` |
| `const params = useParams()` then `params.lang` | `const locale = useLocale()` then `locale` |
| `const { lang, slug } = useParams()` | `const { slug } = useParams()` and `const lang = useLocale()` |
| `generateStaticParams` or `paths` of a route with no other parameter | gone |

Imports follow the files. A `paths` that lists the locale beside another parameter is left with a note. So is a read of the parameter the migration did not rewrite.

Two cases keep the migration from moving the files straight up:

- The directory above has a layout or another file of the same name. The files move into a route group, `app/routes/(lang)/`, which adds nothing to the path and keeps their layout under the one above.
- The directory above has a page or a handler for the same address, such as an `app/page.tsx` beside `app/[lang]/page.tsx`. The directory is left as it is with a note naming both files, since one of the two has to go.

An application with no translation library has nothing that declares `[locales]`. The migration then reads the locales from the directory's own `generateStaticParams`, in its layout or its page, when they are written out or one import away:

```ts
// i18n-config.ts
export const i18n = { defaultLocale: "en", locales: ["en", "de", "cs"] } as const;

// app/[lang]/layout.tsx
export async function generateStaticParams() {
  return i18n.locales.map((locale) => ({ lang: locale }));
}
```

```toml
[locales]
supported = ["en", "de", "cs"]
default = "en"
```

The default is the `defaultLocale` named beside the list, else the first locale. A note says where the locales were read. FSR picks a request's locale itself, so a middleware that redirected to one can go.

When nothing declares `[locales]` and the directory lists no locales the migration can read, the directory is an ordinary parameter and stays.

## zod schemas

A zod schema that checks what a backend answered becomes a type under `schemas/`, which the host holds the answer against. A schema with no check beyond its shape becomes an interface. One with checks becomes a JSON Schema file, since an interface cannot say a string's length or a number's range.

```ts
// before, routes/page.loader.ts
import { z } from "zod";

const PolicySchema = z.object({
  title: z.string().min(1).max(80),
  contact: z.string().email(),
  days: z.number().int().positive(),
});

export async function load() {
  const response = await fetch("https://policy.example.com");
  return { policy: PolicySchema.parse(await response.json()) };
}
```

```ts
// after, routes/page.loader.ts
import type { Policy } from "@generated/schemas";

export async function load() {
  const response = await fetch("https://policy.example.com");
  return { policy: (await response.json()) as Policy };
}
```

```json
// after, schemas/policy.schema.json
{
  "title": "Policy",
  "type": "object",
  "required": ["title", "contact", "days"],
  "properties": {
    "title": { "type": "string", "minLength": 1, "maxLength": 80 },
    "contact": { "type": "string", "format": "email" },
    "days": { "type": "number", "multipleOf": 1, "exclusiveMinimum": 0 }
  }
}
```

| zod | Type |
| --- | --- |
| `z.string()`, `z.number()`, `z.boolean()`, `z.coerce` of each | `string`, `number`, `boolean` |
| `z.object({ ... })`, `z.array(T)` | an object, a list |
| `.optional()`, `.nullable()`, `.nullish()` | a field that may be left out, `null` or both |
| `.min(n)`, `.max(n)`, `.length(n)`, `.nonempty()` on a string | `minLength`, `maxLength` |
| `.email()`, `.url()`, `.uuid()`, `.datetime()`, `.date()` | `format` |
| `.regex(/re/)` | `pattern` |
| `z.enum(["a", "b"])` | a string with a `pattern` of its cases |
| `.int()` | `multipleOf: 1`, so the value stays a `number` |
| `.min(n)`, `.max(n)`, `.gt(n)`, `.lt(n)`, `.positive()`, `.nonnegative()`, `.negative()`, `.nonpositive()`, `.multipleOf(n)` on a number | `minimum`, `maximum`, `exclusiveMinimum`, `exclusiveMaximum`, `multipleOf` |
| `.min(n)`, `.max(n)`, `.length(n)`, `.nonempty()` on a list | `minItems`, `maxItems` |
| `.strict()` | `additionalProperties: false` |

The type takes its name from the schema: `PolicySchema` is `Policy`. `type Policy = z.infer<typeof PolicySchema>` gives its own name to the type and the line goes. A schema called `schema` takes the function it is declared in, so one inside `createTodo` is `CreateTodoInput`.

A schema is left as it was, with a note, when:

* it holds something no type says, such as `.transform()`, `.refine()`, `.default()`, `z.union` or another schema by name
* it is used any other way than `Schema.parse(await response.json())` and `z.infer`, such as `safeParse`, since FSR has no check a body branches on
* other modules import it

A message a check carried, `.min(1, "Required")`, is not kept and a note says so. A failed check names the field and the limit.

## What is left for you

Each of these is a note naming the line:

- a database client: FSR reaches a backend through a contract (chapter 001)
- a server-only `process.env` variable read in a file that holds a component: a component cannot read the environment, so the route's loader reads it with `env` and passes down what the page shows
- a `fetch` of an address worked out as the program runs, in a loader, an action, a handler or the middleware: the host reaches only the origins `[fetch] origins` names, so add each one it fetches (chapter 200). An address written out needs nothing: the migration lists its origin in `config/fsr.common.toml`
- an application that was JavaScript or not checked with `strict`: `fsr check` always is, so a parameter it names needs a type written
- a package that runs only inside Next.js, such as `@next/third-parties`: it is left out of the `fsr add` command
- an import of a Node module, such as `crypto`: FSR runs no Node, so what it does goes behind a service method
- `draftMode()`. `cookies()` and `headers()` outside a loader, a route handler and an action: they are fields of the context those take, so pass down what the function needs
- the middleware's body, which takes a `NextRequest` in Next and the request context with `next` in FSR
- `next/dynamic`: import the component and place it as `<Island when="visible">` to load its script late
- a page under `pages/` in an application that has `app/` too: it is kept under `app/src/pages/` and serves nothing until you move it under `app/routes/`
- `revalidate`: a contract method's `x-sf-cache` sets how long its answer is reused and `[cache.data]` with `enabled = true` turns the data cache on (chapter 202)
- a redirect from a data function: `middleware.ts` answers `Response.redirect(to, 307)`
- a `useRouter()` answer passed around as a value and a `useSearchParams()` answer used for more than `get` and `has`: FSR has no router object and `useQuery()` answers a plain object
- Next's API routes, which take `(req, res)`: a `route.ts` exports `GET`, `POST` and the rest, each taking the request context
- a title template: `[document] title_template` in `config/fsr.common.toml`
- a `<Script>` with inline code or an `onLoad`: a module `src/main.ts` imports, calling `loadScript` (chapter 305)
- `next/font/local`: `[fonts.<key>]` with `files`
- a slot's `default`, `template`, `global-error` and an intercepting `(.)` directory

A Google font is linked from Google after migration. `fsr fonts add app google:Inter@400,700` serves its faces from the application instead, with `remote` taken out of its table.
