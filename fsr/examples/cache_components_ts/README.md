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

Open `http://127.0.0.1:8260/`. In production set `RELEASE_ENV=production` and a `C5_SESSION__KEY`, then run `cargo run --release -p cache_components_ts`.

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

The counters live in `src/backend.rs`, an in-process `catalog` service. A method's count only moves when a call reaches it, so a cache hit never changes it. The quote takes 800 ms on purpose, which is how a stale answer can be told apart from a fresh one by its time alone.

## How it is put together

| Piece | What it is |
| --- | --- |
| `app/src/catalog.ts` | the two `cached` functions, each declared as a module-level `const` with its policy as a literal |
| `app/routes/page.tsx` | the shelf, its run and stamp and a native form per product that posts to `$root.restock` |
| `app/routes/search/` | a loader that reads `q` and calls `catalog.search` |
| `app/routes/stale/` | the quote with its stale window |
| `app/routes/layout.loader.ts` | the clock, read on every load |
| `app/clients/catalog.openapi.json` | the contract: `search` is cached for a minute under `catalog` and `restock` writes `catalog` |
| `config/fsr.common.toml` | `[cache]` turns on the function memo and the load memo. `[cache.data]` answers `search` from memory |
| `src/backend.rs` | the catalog, counting each method's runs |

## Tests

`cargo test -p cache_components_ts` renders the pages against the real backend: the shelf runs once until a restock writes its tag, it runs again past its ttl and the search page runs once per value of `q`.
