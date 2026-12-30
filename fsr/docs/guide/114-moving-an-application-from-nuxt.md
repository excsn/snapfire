# 114. Moving an application from Nuxt

The question this chapter answers: you have a Nuxt application. What does `fsr migrate` rewrite, what does it leave for you and what do you run next?

**For:** app developers moving a Nuxt application.

## The command

```sh
fsr migrate ./my-nuxt-app ./my-fsr-app
```

The first directory holds the Nuxt application's `package.json`. It is read and never written. The second is a new project, scaffolded the way `fsr new --with vue` scaffolds one, with the migrated application written over its `app/`. The command prints what it wrote, a note for each thing it left for you and the commands to run next. `migration_results.md` in the new project holds the same notes by file and line.

## Where the files go

A page keeps its language and becomes a route file. The files may sit at the project's root or under `app/`, as Nuxt 4 lays them out.

| Nuxt | FSR |
| --- | --- |
| `pages/index.vue` | `app/routes/page.vue` |
| `pages/about.vue` | `app/routes/about/page.vue` |
| `pages/users/[id].vue` | `app/routes/users/[id]/page.vue` |
| `pages/parent.vue` beside `pages/parent/` | `app/routes/parent/layout.vue` |
| `app.vue` with a `<NuxtPage>` | `app/routes/layout.vue` |
| `app.vue` with none | `app/routes/page.vue` |
| `error.vue` | `app/routes/error.vue` |
| `components/`, `composables/`, `utils/`, `assets/`, `stores/` | the same name under `app/src/` |
| `public/` | `app/public/` |
| `server/api/hello.ts` | `app/routes/api/hello/route.ts` |

An import through `~/` or `@/` is written again for the new place.

## Layouts

A Nuxt layout is chosen by name. An FSR layout is the `layout.vue` of a directory, so a named layout becomes a route group and the pages that name it move into the group:

| Nuxt | FSR |
| --- | --- |
| `layouts/default.vue` | `app/routes/(default)/layout.vue` |
| a page naming no layout | under `app/routes/(default)/` |
| `layouts/custom.vue` | `app/routes/(custom)/layout.vue` |
| a page with `definePageMeta({ layout: 'custom' })` | under `app/routes/(custom)/` |
| a page with `definePageMeta({ layout: false })` | under `app/routes/` with no group |

A group adds nothing to the address. The `definePageMeta` call goes once the page has moved. A layout no page names is left out with a note.

A page nested under another keeps that page's markup whatever layout it names. So when `pages/parent/special.vue` names `wide` and `pages/parent.vue` does not, `parent.vue` is written in both groups, as `app/routes/(default)/parent/layout.vue` and `app/routes/(wide)/parent/layout.vue`, with a note. Move what the two share into a component under `app/src/` to keep one copy.

## Templates

* `<NuxtPage />` is the layout's `<slot />`.
* `<NuxtLayout>` goes, since a route's directory names its layout.
* `<NuxtLink to="/about">` is `<Link href="/about">` from `@snapfire/fsr/client/vue`. A bound `:to` is `:href`.
* `<NuxtLoadingIndicator />` and `<NuxtRouteAnnouncer />` go.

## Imports Nuxt writes for you

Nuxt lets a component use Vue's functions, the components under `components/` and what `composables/`, `utils/` and `stores/` export without importing them. FSR resolves a name through an import, so the pass writes each one:

```vue
<!-- before -->
<script setup lang="ts">
const count = ref(0)
const label = useLabel()
</script>

<template>
  <TheQuote :id="1" />
</template>
```

```vue
<!-- after -->
<script setup lang="ts">
import { ref } from "vue";
import { useLabel } from "@src/composables/useLabel";
import TheQuote from "@src/components/TheQuote.vue";
const count = ref(0)
const label = useLabel()
</script>

<template>
  <TheQuote :id="1" />
</template>
```

A component is named as Nuxt names it: `components/base/Button.vue` is `BaseButton` and `<base-button>`.

## A fetch moves into the loader

Only a loader fetches in FSR. A page's `useFetch` of a fixed address moves into the route's loader and the page takes the answer as a prop under the name it read it by:

```vue
<!-- before, pages/quote.vue -->
<script setup>
const { data: quote } = await useFetch('https://quotes.example.com/1')
</script>

<template>
  <pre>{{ quote }}</pre>
</template>
```

```ts
// after, app/routes/quote/page.loader.ts
export async function load() {
  const response0 = await fetch("https://quotes.example.com/1");
  const quote = await response0.json();
  return { quote };
}
```

```vue
<!-- after, app/routes/quote/page.vue -->
<script setup>
defineProps(["quote"]);
</script>

<template>
  <pre>{{ quote }}</pre>
</template>
```

A loader fetches only from the origins `[fetch] origins` lists, so the migration adds the address's origin to `config/fsr.common.toml`:

```toml
[fetch]
origins = ["https://quotes.example.com"]
```

The page takes what the fetch answered as a prop. A script with `lang="ts"` declares it with its type, `defineProps<{ quote: any }>()`. Any other script declares it by name.

A page may read `pending`, `status` and `error` beside `data`. The fetch has answered by the time the page renders, so the script declares what an answered fetch holds: `const pending = false;`, `const status = "success";` and `const error = null;`.

`useLazyFetch` does not hold the page back in Nuxt and does not here. When the template shows one element while the fetch is pending and the next once it has answered, the loader does not wait for the fetch and the two elements go under Vue's own `<Suspense>`:

```vue
<!-- before -->
<script setup>
const { data: posts, pending } = useLazyFetch('https://api.example.com/posts')
</script>

<template>
  <p v-if="pending">Loading</p>
  <ul v-else>
    <li v-for="post in posts" :key="post.id">{{ post.title }}</li>
  </ul>
</template>
```

```ts
// after, app/routes/posts/page.loader.ts
async function read(address: string) {
  const response = await fetch(address);
  return await response.json();
}

export async function load() {
  const posts = read("https://api.example.com/posts");
  return { posts };
}
```

```vue
<!-- after, app/routes/posts/page.vue -->
<script setup>
defineProps(["posts"]);
</script>

<template>
  <Suspense>
    <ul>
      <li v-for="post in posts" :key="post.id">{{ post.title }}</li>
    </ul>
    <template #fallback>
      <p>Loading</p>
    </template>
  </Suspense>
</template>
```

The page ships with "Loading" and the list arrives when the fetch answers. A lazy fetch whose template has no such pair is moved as any other fetch and waited for.

The fetch stays where it is, with a note, when its address is worked out as the page runs, when the page reads `refresh` or `execute` beside `data`, when the script reads one of the names again, when the page declares props of its own and when the fetch is in a component that is no page.

A cookie a page only shows moves the same way. `const theme = useCookie('theme')` read by the template alone becomes a line of the loader and a prop of the page:

```ts
// after, app/routes/page.loader.ts
import type { Ctx } from "@snapfire/fsr/host";

export async function load({ cookies }: Ctx<"/">) {
  const theme = cookies.get("theme")?.value ?? null;
  return { theme };
}
```

The loader hands over the cookie's text. Nuxt read a value that was JSON as what it held, so the note on the page says to parse it in the loader when the page needs more. A cookie the page's script reads or writes stays with a note: in FSR an action writes it with `cookies.set(name, value)`.

## Translations from vue-i18n

An application that calls `$t` or `useI18n()`, on its own or through Nuxt's i18n module, has its locale files and its uses of them moved onto FSR's catalogs and `t`.

Each `<tag>.json` under `i18n/locales/`, `locales/`, `lang/`, `translations/` or `messages/` becomes `app/locales/<tag>.yaml`. The messages are written as ICU MessageFormat:

```json
{ "shelf": { "books": "no books | one book | {count} books", "pair": "{0} and {1}" } }
```

```yaml
shelf:
  books: "{count, plural, =0 {no books} one {one book} other {# books}}"
  pair: "{arg0} and {arg1}"
```

A message with two forms is `one` and `other`. One with three is `=0`, `one` and `other`. A literal, `{'@'}`, is its text.

| vue-i18n | FSR |
| --- | --- |
| `{{ $t('shelf.title') }}` | `{{ t('shelf.title') }}` |
| `$t('shelf.owner', { name })` | `t('shelf.owner', { name })` |
| `$t('shelf.books', count)` and `$tc('shelf.books', count)` | `t('shelf.books', { count: count })` |
| `$t('shelf.title', 'A default')` | `t('shelf.title')` |
| `const { t } = useI18n()` | `import { t } from "@snapfire/fsr/client";` |

The locales the files were written for become `[locales]` in the configuration, with `defaultLocale` of `nuxt.config` as the default. The default locale is served without a prefix and every other under its own, `/fr`.

These are left with a note:

- A message that links to another with `@:key` or has more than three plural forms.
- A call that hands its message a list, `$t('shelf.pair', ['a', 'b'])`.
- `$n`, `$d`, `$te`, `$rt` and `$tm`. A number or a date is formatted with `Intl` and `localeTag()` from `@snapfire/fsr/client`.
- `locale`, `setLocale` and whatever else `useI18n()` hands over besides `t`.
- `useLocalePath`, `useSwitchLocalePath` and `<NuxtLinkLocale>`. A link is the path it names, so the locale's prefix is written into it.
- `<i18n-t>` and a component's own `<i18n>` block.

## A route directory named for the locale

Pages kept under `pages/[lang]/` move up one directory once the migration has declared `[locales]`, since FSR takes a supported locale off the front of the path before it routes. The addresses stay what they were. A read of the parameter is left with a note at its line:

```vue
<template>
  <p>{{ route.params.lang }}</p>
</template>
```

Read the locale there with `useLocale()` from `@snapfire/fsr/client/vue`. A loader reads it as `ctx.locale`.

## What is left for you

Each of these is a note naming the file and, where there is one, the line:

* `useFetch`, `useAsyncData` and `$fetch` the pass did not move.
* `useState`, which is a store key in FSR.
* A Pinia store. It needs the plugin of one Vue application and each island of FSR's is one, so state several components share is a store key, `useStore(key, initial)` from `@snapfire/fsr/client/vue`.
* `<ClientOnly>`. Put what it holds in a component that shows it once `onMounted` has run.
* A `useCookie` the page's script reads or writes. `useRequestHeaders`, whose header the loader reads with `headers.get(name)`.
* `useRuntimeConfig` and `useAppConfig`.
* `useRoute`, `useRouter` and `navigateTo`.
* `useHead` and `useSeoMeta`, which are the `meta` a loader module exports.
* `setPageLayout`. A route's layout is fixed by its directory.
* `useNuxtApp`, a plugin under `plugins/` and a module under `modules/`.
* A middleware under `middleware/`, which is a branch of `app/middleware.ts`.
* A server route, which is moved and still written with `defineEventHandler`.
* A `definePageMeta` key other than `layout`.
* A page whose file name mixes text with a parameter, `static-[id].vue`.
