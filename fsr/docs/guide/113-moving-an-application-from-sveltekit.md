# 113. Moving an application from SvelteKit

The question this chapter answers: you have a SvelteKit application. What does `fsr migrate` rewrite, what does it leave for you and what do you run next?

**For:** app developers moving a SvelteKit application.

## The command

```sh
fsr migrate ./my-kit-app ./my-fsr-app
```

The first directory holds the SvelteKit application's `package.json`. It is read and never written. The second is a new project, scaffolded the way `fsr new --with svelte` scaffolds one, with the migrated application written over its `app/`. The command prints what it wrote, a note for each thing it left for you and the commands to run next. `migration_results.md` in the new project holds the same notes by file and line.

## Where the files go

A route file keeps its language and takes the name FSR reads:

| SvelteKit | FSR |
| --- | --- |
| `src/routes/blog/+page.svelte` | `app/routes/blog/page.svelte` |
| `src/routes/+layout.svelte` | `app/routes/layout.svelte` |
| `src/routes/+error.svelte` | `app/routes/error.svelte` |
| `src/routes/blog/+page.server.js`, `+page.js` | `app/routes/blog/page.loader.ts` |
| `src/routes/+layout.server.js`, `+layout.js` | `app/routes/layout.loader.ts` |
| `src/routes/api/+server.js` | `app/routes/api/route.ts` |
| any other file under `src/routes/` | the same place under `app/routes/` |
| `src/lib/` and any other directory or file under `src/` | the same place under `app/src/` |
| `static/` | `app/public/` |

`[slug]`, `[...rest]` and `(group)` directories are the same in both. An import follows its file: `$lib/Card.svelte` becomes `@src/lib/Card.svelte` and a relative import is written again for the new place, inside a component's `<script>` as well as in a module.

An alias under `kit.alias` in `svelte.config.js` or `resolve.alias` in `vite.config.js` is followed too: `$components/Card.svelte` for `src/components/` becomes `@src/components/Card.svelte`.

A stylesheet a layout imports, such as `src/app.css`, moves with the import that names it and is linked on every page under that layout. One that uses Tailwind moves to `app/styles/`, where FSR compiles Tailwind. Its import goes.

`vite.config.js`, `svelte.config.js`, `package.json` and the rest of the tooling are left out. So are `src/app.d.ts` and a test outside `src/lib/`.

A page that breaks out of the layouts above it moves, with its loader, into the route group `(reset)` beside the directories whose layouts it left. A group adds nothing to the address, so the page answers where it did:

| SvelteKit | FSR |
| --- | --- |
| `src/routes/item/embed/+page@.svelte` | `app/routes/(reset)/item/embed/page.svelte` |
| `src/routes/(app)/item/[id]/embed/+page@(app).svelte` | `app/routes/(app)/(reset)/item/[id]/embed/page.svelte` |

## A `load` becomes a loader

```js
// before, src/routes/blog/[slug]/+page.server.js
import { error } from '@sveltejs/kit';
import { posts } from '../data.js';

export function load({ params, fetch, url }) {
	const post = posts.find((post) => post.slug === params.slug);
	const page = url.searchParams.get('page');

	if (!post) error(404);

	return { post, page };
}
```

```ts
// after, app/routes/blog/[slug]/page.loader.ts
import type { Ctx } from "@snapfire/fsr/host";
import { fail } from "@snapfire/fsr/host";
import { posts } from '../data.js';

export async function load({ params, query }: Ctx<"/blog/{slug}">) {
	const post = posts.find((post) => post.slug === params.slug);
	const page = (query.page ?? null);

	if (!post) fail("not_found", "not found");

	return { data: { post, page } };
}
```

* The loader answers `{ data }`, so a page keeps reading `data` as it did: `let { data } = $props()` and `data.post.title` stand.
* `load` is made `async`.
* The file is TypeScript now, so the context `load` reads is typed `Ctx` with the route's path, which types `params`.
* `fetch` is the global one and leaves the parameter. A body fetches only from the origins `[fetch] origins` lists, so the migration lists the origin of each address written out, `fetch('https://api.example.com/posts')`, in `config/fsr.common.toml`. A fetch of an address worked out as the program runs gets a note to list its origin.
* `url.searchParams.get("key")` is `query.key`, with `?? null` after it when no default follows.
* `error(status, message)` is `fail(kind, message)` with the kind FSR answers that status with. `throw error(...)` loses the `throw`, since `fail` is a statement.

A route with both a server `load` and a universal one keeps the server's. The other file is left out with a note.

A `+page.server.js` that exports no `load` is no loader. One holding only page options is left out. Any other is kept beside the page as `sveltekit.page.ts`, which the build does not read.

### SvelteKit's types

SvelteKit writes the types `./$types` exports and FSR writes its own. The ones that name the same thing are swapped:

| SvelteKit | FSR |
| --- | --- |
| `PageServerLoad`, `PageLoad`, `LayoutServerLoad`, `LayoutLoad` | none on `load`, whose parameter is typed `Ctx` |
| `Actions` | none on `actions`, which becomes the exports of `actions.ts` |
| `RequestHandler` | none on the handler, whose parameter is typed `HandlerCtx` |
| `PageProps` | the route's props from `@generated/client`, `BlogSlugProps` for `blog/[slug]` |
| `PageData` | `BlogSlugProps["data"]` |
| `LayoutProps` | the layout's props with `{ children: Snippet }` |

A type written with `satisfies` goes the same way as one written as an annotation:

```ts
// before, src/routes/blog/[slug]/+page.server.ts
import type { PageServerLoad } from './$types';

export const load = (({ params }) => {
	return { slug: params.slug };
}) satisfies PageServerLoad;
```

```ts
// after, app/routes/blog/[slug]/page.loader.ts
import type { Ctx } from "@snapfire/fsr/host";

export const load = async ({ params }: Ctx<"/blog/{slug}">) => {
	return { data: { slug: params.slug } };
};
```

```svelte
<!-- before, src/routes/blog/[slug]/+page.svelte -->
<script lang="ts">
	import type { PageProps } from './$types';
	let { data }: PageProps = $props();
</script>
```

```svelte
<!-- after, app/routes/blog/[slug]/page.svelte -->
<script lang="ts">
	import type { BlogSlugProps } from "@generated/client";
	let { data }: BlogSlugProps = $props();
</script>
```

A type FSR has no counterpart for keeps its import with a note, `ActionData` and `EntryGenerator` among them. So does `PageData` in a route with no `load` of its own, since a page does not read its layout's data.

### A promise the load does not wait for

SvelteKit streams a promise a `load` returns without `await`. The page shows it with `{#await data.comments}`. Both keep their code. The loader answers `{ data: { post: await getPost(), comments: getComments() } }`, the page ships with the block's pending branch and the `{:then}` branch arrives when `getComments` answers.

## Form actions

The `actions` a page's server file exports become the exports of `actions.ts` beside the page and each form posts to its action by name:

```js
// before, src/routes/todos/+page.server.js
import { fail } from '@sveltejs/kit';
import * as db from '$lib/server/database.js';

export const actions = {
	create: async ({ request }) => {
		const data = await request.formData();
		if (!data.get('description')) return fail(422, 'Write something');
		db.createTodo(data.get('description'));
	}
};
```

```ts
// after, app/routes/todos/actions.ts
import { action, fail } from "@snapfire/fsr/host";
import type { ActionCtx } from "@snapfire/fsr/host";
import type { CreateInput } from "@schemas/createinput";
import * as db from '@src/lib/server/database.js';

export const create = action(async ({ input }: ActionCtx<CreateInput>) => {
		if (!input.description) fail("unprocessable_content", 'Write something');
		db.createTodo(input.description);
	});
```

```ts
// after, app/schemas/createinput.ts
export interface CreateInput {
  description?: string;
}
```

```svelte
<!-- before -->
<form method="POST" action="?/create">

<!-- after -->
<form method="POST" action="/_sf/action/todos.create">
```

* The form's fields are `input`: `data.get('description')` is `input.description` and the `request.formData()` line goes.
* The fields are declared under `app/schemas/`. Each is optional, so an action still checks a field that was not sent and answers with its own message. A field the form writes as `<input type="file">` is an `Upload`.
* `fail(status, message)` is `fail(kind, message)` and `redirect(status, to)` is `redirect(to)`. Each is a statement in FSR, so `return fail(...)` and `throw redirect(...)` lose the `return` or the `throw`.
* The `default` action is exported as `submit` and a form with `method="POST"` and no `action` posts to it. Another name JavaScript keeps for itself takes `Action` after it: `delete` is `deleteAction`.
* When the session checks a token, each form carries it as a hidden `_csrf` field. The note on the page says so.

The actions stay where they were, with a note saying why, when one reads its request any other way than `formData()`, `get("key")` and its headers, when one takes its event whole and when the route has no page of its own.

## Cookies and headers

A `load` and an action keep `cookies` and read the request's headers as `headers`:

```js
// src/routes/+page.server.js
export function load({ cookies, request, setHeaders }) {
	const theme = cookies.get('theme');
	setHeaders({ 'cache-control': 'private, max-age=60' });
	return { theme, agent: request.headers.get('user-agent') };
}

export const actions = {
	choose: async ({ cookies, request }) => {
		const data = await request.formData();
		cookies.set('theme', data.get('theme'), { path: '/', maxAge: 31536000 });
	}
};
```

```ts
// app/routes/page.loader.ts
import type { Ctx } from "@snapfire/fsr/host";

export async function load({ cookies, headers, response }: Ctx<"/">) {
	const theme = cookies.get('theme')?.value;
	response.headers.set("cache-control", 'private, max-age=60');
	return { data: { theme, agent: headers.get('user-agent') } };
}
```

```ts
// app/routes/actions.ts
export const choose = action(async ({ input, cookies }: ActionCtx<ChooseInput>) => {
	cookies.set({ name: 'theme', value: input.theme ?? "", path: '/', maxAge: 31536000 });
});
```

* `cookies.get(name)` reads `?.value`, since FSR's answers `{ name, value }`.
* `cookies.set(name, value, options)` and `cookies.delete(name, options)` take one object. An option FSR does not read, `encode` or `priority`, gets a note.
* `request.headers` is `headers`.
* `setHeaders({ ... })` is one `response.headers.set(name, value)` for each header.
* SvelteKit passed a cookie's value through `encodeURIComponent` and FSR sends it as written. Each file that reads or writes a cookie gets one note saying so.

A `load` that sets a cookie keeps the write, since an FSR loader sets one too. It also runs when the browser fetches a page ahead of a click, as SvelteKit's does for a link with `data-sveltekit-preload-data`.

## Handlers

A `+server.js` becomes `route.ts` and each handler reads what FSR hands it:

```js
// before, src/routes/todo/+server.js
import { json, error } from '@sveltejs/kit';
import * as database from '$lib/server/database.js';

export async function POST({ request, cookies, url }) {
	const { description } = await request.json();
	if (!request.headers.get('x-token')) error(401, 'no token');
	const { id } = await database.createTodo({ userid: cookies.get('userid'), description, list: url.searchParams.get('list') });
	return json({ id }, { status: 201 });
}
```

```ts
// after, app/routes/todo/route.ts
import type { HandlerCtx } from "@snapfire/fsr/host";
import { fail } from "@snapfire/fsr/host";
import * as database from '@src/lib/server/database.js';

export async function POST({ input, headers, cookies, query }: HandlerCtx<any>) {
	const { description } = input;
	if (!headers.get('x-token')) fail("unauthorized", 'no token');
	const { id } = await database.createTodo({ userid: cookies.get('userid')?.value, description, list: (query.list ?? null) });
	return Response.json({ id }, { status: 201 });
}
```

* `await request.json()` is `input`, the body already read. It is `any`, as it is in SvelteKit. Give `HandlerCtx` a type from `app/schemas/` to have the body checked.
* `url.searchParams.get("key")` is `query.key` and `params` stays.
* `json(value, init)` is `Response.json(value, init)` and `text(body, init)` is `new Response(body, init)`.
* `error(status, message)` is `fail(kind, message)`. `redirect(303, to)` is `redirect(to)` and one with another status returns `Response.redirect(to, status)`.
* Cookies and headers are written as in a `load`.

A handler that reads its body with `text()` or `formData()`, one that takes its event whole and an `OPTIONS` or `fallback` handler get a note. A `GET` handler answers `HEAD` in FSR.

## The head

`<svelte:head>` in a page or a layout becomes the `meta` of the loader beside it, since FSR writes a document's head from loaders:

```svelte
<!-- before, src/routes/blog/[slug]/+page.svelte -->
<svelte:head>
	<title>{data.post.title} | Blog</title>
	<meta name="description" content={data.post.summary} />
</svelte:head>
```

```ts
// after, app/routes/blog/[slug]/page.loader.ts
export const meta = ({ data }: MetaCtx<DataOf<typeof load>>) => ({ title: `${data.data.post.title} | Blog`, description: data.data.post.summary });
```

An element that reads anything but the page's `data` is taken out with a note. So is a script, a style and a block such as `{#if}`. A `<svelte:head>` in a component stays where it is with a note, since only a route has a loader.

## The address

A component that reads the address through `page` from `$app/state` reads FSR's stores instead:

```svelte
<!-- before -->
<script>
	import { page } from '$app/state';
</script>

<a href="/about" aria-current={page.url.pathname === '/about'}>about</a>
<p>{page.params.slug}</p>
```

```svelte
<!-- after -->
<script>
	import { usePath, useParams } from "@snapfire/fsr/client/svelte";
	const path = usePath();
	const params = useParams();
</script>

<a href="/about" aria-current={$path === '/about'}>about</a>
<p>{$params.slug}</p>
```

A component that already has a `path` or a `params` of its own is left as it was.

## Translations from svelte-i18n

An application that imports svelte-i18n has its locale files and its uses of them moved onto FSR's catalogs and `t`.

Each `<tag>.json` under `locales/`, `lang/`, `langs/`, `i18n/`, `translations/` or `messages/` becomes `app/locales/<tag>.yaml`. svelte-i18n writes ICU MessageFormat, which is what FSR reads, so each message is kept as it is.

| svelte-i18n | FSR |
| --- | --- |
| `{$_('shelf.title')}` | `{t('shelf.title')}` |
| `{$_('shelf.books', { values: { n } })}` | `{t('shelf.books', { n })}` |
| `{$_({ id: 'shelf.owner', values: { name }, default: 'Kept' })}` | `{t('shelf.owner', { name })}` |
| `import { _ } from 'svelte-i18n'` | `import { t } from "@snapfire/fsr/client";` |
| `import { locale } from 'svelte-i18n'`, read as `$locale` | `const locale = useLocale();` from `@snapfire/fsr/client/svelte` |

`$t` and `$format` are rewritten as `$_` is. The locales the files were written for become `[locales]` in the configuration. The default is what `fallbackLocale` names, else `en`.

These are left with a note:

- A call that names a `locale` of its own or takes a `format`.
- `locale` where the file sets it, with `locale.set`, an assignment or `bind:value`. A change of language in FSR is a link to the page under the other locale.
- `$number`, `$date` and `$time`. A number or a date is formatted with `Intl` and `localeTag()` from `@snapfire/fsr/client`.
- `locales`, `isLoading`, `waitLocale` and `json`.
- The file that calls `init` and `register`. FSR reads its catalogs itself, so the file and each import of it can go.

## Translations from paraglide-js

An application with an inlang project, `project.inlang/settings.json`, has its message files and its message functions moved onto FSR's catalogs and `t`.

Each file the project's `pathPattern` names, `messages/<tag>.json` unless it says otherwise, becomes `app/locales/<tag>.yaml`. A message with variants becomes one ICU plural or select:

```json
{
  "greeting": "Hello {name}",
  "books": [{
    "declarations": ["input count", "local countPlural = count: plural"],
    "selectors": ["countPlural"],
    "match": { "countPlural=one": "{count} book", "countPlural=other": "{count} books" }
  }]
}
```

```yaml
greeting: "Hello {name}"
books: "{count, plural, one {{count} book} other {{count} books}}"
```

| paraglide-js | FSR |
| --- | --- |
| `m.greeting({ name })` | `t("greeting", { name })` |
| `m.title()` | `t("title")` |
| `m["nav.home"]()` | `t("nav.home")` |
| `getLocale()` | `localeTag()` |
| `import * as m from '$lib/paraglide/messages.js'` | `import { t } from "@snapfire/fsr/client";` |

The locales become `[locales]` in the configuration, with `baseLocale` as the default. The files the paraglide compiler wrote under `paraglide/` are left out once nothing imports them.

These are left with a note:

- A message that matches on more than one input or has no variant for every other value.
- A message function called with a `locale` of its own or handed on without being called.
- `setLocale`, `localizeHref` and the other names of `paraglide/runtime` that read or write a locale in a URL. A link in FSR is the path it names, so the locale's prefix is written into it.

## A route directory named for the locale

An application that routes its locales itself keeps its pages under `src/routes/[lang]/`. Once the migration has declared `[locales]`, FSR takes a supported locale off the front of the path before it routes, so `/sv/about` asks for the page at `/about` and nothing under `[lang]` would be reached. The migration moves those files up one directory, so the addresses stay what they were. The directory may be named `[lang]`, `[locale]`, `[lng]` or `[language]`.

What read the parameter reads the request's locale. `src/routes/[lang]/+page.server.ts` and its page:

```ts
export function load({ params }) {
  return { lang: params.lang };
}
```

```svelte
<script>
  import { page } from '$app/state';
</script>

<p>{page.params.lang}</p>
```

become `app/routes/page.loader.ts` and `app/routes/page.svelte`:

```ts
import type { Ctx } from "@snapfire/fsr/host";

export async function load({ locale }: Ctx<"/">) {
  return { lang: locale };
}
```

```svelte
<script>
  import { useLocale } from "@snapfire/fsr/client/svelte";
  const locale = useLocale();
</script>

<p>{$locale}</p>
```

Imports follow the files. A component that has a `locale` of its own keeps its read with a note.

When the directory above has a layout or another file of the same name, the files move into a route group, `app/routes/(lang)/`, which adds nothing to the path. When it has a page for the same address, the directory is left as it is with a note naming both files.

## What is left for you

Each of these is a note naming the file and, where there is one, the line:

* `locals`, `parent` and `depends` in a `load`. A page does not read its layout's data.
* A `request` a `load` reads for more than its headers.
* A `redirect()` in a `load`, which belongs in `app/middleware.ts`.
* Form actions the pass could not write again.
* The `form` prop of a page, which is `action_failure` and `action_notice` in FSR.
* The page options `ssr`, `csr`, `prerender` and `trailingSlash`.
* An import of `$app/state` beyond the address, `$app/navigation`, `$app/forms`, `$app/environment`, `$app/paths` and `$env/`.
* `src/hooks.server.js` and the other hooks files, whose work belongs in `app/middleware.ts`.
* A parameter matcher: `[page=integer]` becomes `[page]` and the check belongs in the loader.
* An optional parameter: `[[lang]]` becomes `[lang]` and needs a second route without the segment.
* `+layout@.svelte`, which breaks out of the layouts above it. In FSR the layout moves into a route group outside those layouts.
* `src/app.html`. FSR writes the document from `[document]` in the configuration and the root layout.
