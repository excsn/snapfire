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
| `src/lib/` | `app/src/lib/` |
| `static/` | `app/public/` |

`[slug]`, `[...rest]` and `(group)` directories are the same in both. An import follows its file: `$lib/Card.svelte` becomes `@src/lib/Card.svelte` and a relative import is written again for the new place, inside a component's `<script>` as well as in a module.

`vite.config.js`, `svelte.config.js`, `package.json` and the rest of the tooling are left out.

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
import { fail } from "@snapfire/fsr/host";
import { posts } from '../data.js';

export async function load({ params, query }) {
	const post = posts.find((post) => post.slug === params.slug);
	const page = (query.page ?? null);

	if (!post) fail("not_found", "not found");

	return { data: { post, page } };
}
```

* The loader answers `{ data }`, so a page keeps reading `data` as it did: `let { data } = $props()` and `data.post.title` stand.
* `load` is made `async`.
* `fetch` is the global one and leaves the parameter.
* `url.searchParams.get("key")` is `query.key`.
* `error(status, message)` is `fail(kind, message)` with the kind FSR answers that status with.

A route with both a server `load` and a universal one keeps the server's. The other file is left out with a note.

A `+page.server.js` that exports no `load` is no loader. One holding only page options is left out. Any other, a file of form actions for one, is kept beside the page as `page.server.ts`, which the build does not read.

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

## What is left for you

Each of these is a note naming the file and, where there is one, the line:

* `cookies`, `locals`, `parent`, `depends`, `setHeaders` and `request` in a `load`. A cookie the application sets is a field of `session`. A page does not read its layout's data.
* A `redirect()` in a `load`, which belongs in `app/middleware.ts`.
* Form actions. Each becomes an export of `actions.ts` beside the page, taking the form's fields as its input.
* The `form` prop of a page, which is `action_failure` and `action_notice` in FSR.
* The page options `ssr`, `csr`, `prerender` and `trailingSlash`.
* An import of `$app/state` beyond the address, `$app/navigation`, `$app/forms`, `$app/environment`, `$app/paths` and `$env/`.
* `src/hooks.server.js` and the other hooks files, whose work belongs in `app/middleware.ts`.
* A parameter matcher: `[page=integer]` becomes `[page]` and the check belongs in the loader.
* An optional parameter, `[[lang]]`, which is two routes in FSR.
* `+page@.svelte` and `+layout@.svelte`, which break out of the layouts above them. In FSR the page moves into a route group outside those layouts.
* `src/app.html`. FSR writes the document from `[document]` in the configuration and the root layout.
