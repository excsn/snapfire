# cache_components_ts

A corner shop's catalog where every cache shows on the page. Each panel prints the run number its backend answered with and the time that run happened. A load answered from a cache shows the same run and stamp as the last one. A load that missed shows a new run and a later stamp. Short ttls of a few seconds let you watch entries expire while you reload.

Under the panels sits an ordinary loader that reads the clock, so the header's "Page served at" changes on every load while the cached answers below it stay put.

## Running it

```sh
fsr dev cache_components_ts/app
```

Or by hand, which is what the production check runs:

```sh
fsr build cache_components_ts/app
cargo run -p cache_components_ts
```

Open `http://127.0.0.1:32260/`. In production set `RELEASE_ENV=production` and a `C5_SESSION__KEY`, then run `cargo run --release -p cache_components_ts`.

| Variable | Default | What it does |
| --- | --- | --- |
| `CACHE_QUOTE_MS` | `800` | how long the quote backend takes to answer |

## What each page shows

| Behaviour | What to do | What the page shows | Where |
| --- | --- | --- | --- |
| A `cached` function answers a repeat call | Reload `/` | The same run and stamp, while "Page served at" moves | `src/catalog.ts` `shelfReport`, `routes/page.loader.ts` |
| Its answer expires after its `ttl` | Wait 5 seconds and reload `/` | A new run and a later stamp | `shelfReport`'s `{ ttl: "5s" }` |
| A write to its tag drops it | Press Restock on `/` | A new run at once, with the new stock and a notice | `routes/actions.ts`, `restock`'s `x-sf-writes` in `clients/catalog.openapi.json` |
| A loader is memoized per value of the query key it reads | Visit `/search?q=tea`, then `?q=jam`, then `?q=tea` again | Tea and jam each run once and each shows its own stamp again | `routes/search/page.loader.ts`, `search`'s `x-sf-cache` |
| `stale` serves the last answer while it refreshes | Wait 3 seconds on `/stale` and reload, then reload again | The first reload answers in a few ms with the old stamp. The next shows a new run | `src/catalog.ts` `teaQuote`, `{ ttl: "3s", stale: "1m" }` |
| A `cached` page keeps its render | Reload `/featured` | `cache hit`, with the same run | `routes/featured/page.tsx`, `{ ttl: "4s", tags: ["catalog"], scope: "shared" }` |
| Its render expires after its own `ttl` | Wait 4 seconds and reload `/featured` | `cache miss` and the same run, since the data is kept for a minute | the same policy, `featuredPick`'s `{ ttl: "1m" }` in `src/catalog.ts` |
| A write to its tag renders it again | Press Restock on `/`, then open `/featured` | `cache miss` and the same run | the page's `tags: ["catalog"]` |
| A `stale` page serves its last render while it renders again | Wait 3 seconds on `/featured-stale` and reload, then reload again | `cache stale`, then `cache hit` on the new render | `routes/featured-stale/page.tsx`, `{ ttl: "3s", stale: "1m" }` |
| A `shared` page with a `stale` window is prerendered | Start the production build and open `/warm-start` first, then reload | `cache stale` from the build's render, then `cache hit` on the render made behind it. Under `fsr dev` the first load is `cache miss` | `routes/warm-start/page.tsx`, `{ ttl: "3s", stale: "1m", scope: "shared" }`, `[server] prerender` in `config/fsr.production.toml` |

A server render cannot read the clock, so two renders of the same data are the same markup and a page cannot stamp its own render. The cached pages show what the render memo did instead. `[trace] inline` in `config/fsr.common.toml` has the host write each request's trace at the end of those pages. `src/ui/RenderTrace.tsx` reads the page's `render` span and prints its `cache` field.

The layout's data is the second the page was served. Two loads inside one second are a layout hit, which answers the page with it, so the trace then shows no render of the page at all.

The counters live in `src/backend.rs`, an in-process `catalog` service. A method's count only moves when a call reaches it, so a cache hit never changes it. The quote takes 800 ms on purpose, which is how a stale answer can be told apart from a fresh one by its time alone.

## How it is put together

| Piece | What it is |
| --- | --- |
| `app/src/catalog.ts` | the three `cached` functions, each declared as a module-level `const` with its policy as a literal |
| `app/routes/page.tsx` | the shelf, its run and stamp and a native form per product that posts to `$root.restock` |
| `app/routes/search/` | a loader that reads `q` and calls `catalog.search` |
| `app/routes/stale/` | the quote with its stale window |
| `app/routes/featured/page.tsx` | a page wrapped in `cached` with its own ttl and tag |
| `app/routes/featured-stale/page.tsx` | a page wrapped in `cached` with a stale window |
| `app/routes/warm-start/page.tsx` | a `shared` page with a stale window, which the production build renders ahead of any request |
| `src/main.rs` | the host, which runs `Host::prerender` into `[server] prerender` before it serves when the configuration names one, as production's does |
| `app/src/ui/RenderTrace.tsx` | the island that prints the render span's `cache` field from the inline trace |
| `app/routes/layout.loader.ts` | the clock, read on every load |
| `app/clients/catalog.openapi.json` | the contract: `search` is cached for a minute under `catalog` and `restock` writes `catalog` |
| `config/fsr.common.toml` | `[cache]` turns on the function memo and the load memo. `[cache.data]` answers `search` from memory |
| `src/backend.rs` | the catalog, counting each method's runs |

## Tests

`cargo test -p cache_components_ts` renders the pages against the real backend: the shelf runs once until a restock writes its tag, it runs again past its ttl, the search page runs once per value of `q` and a restock leaves `featuredPick`'s answer in place, since it names no tag.
