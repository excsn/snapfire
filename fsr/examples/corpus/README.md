# corpus

The code examples of the React, Svelte and Vue documentation, built through FSR one at a time. Ink's examples run through its terminal mode as well. Each example under `react_dev/` becomes an application whose only page renders its `App`; each under `svelte_dev/` or `vuejs_org/` one whose only page places its `App.svelte` or `App.vue` as an island. `cargo test -p corpus` holds what the build made of it against `outcomes.txt`, one of three outcomes: `lowered`; `client:` with the causes that sent a component to the browser; `refused:` with the error that stopped the build. The Next.js and Nuxt examples and the SvelteKit tutorial are whole applications written for those frameworks. `cargo test -p corpus --test next_examples` migrates each Next.js one with `fsr migrate` and builds the result; the Nuxt and SvelteKit ones are not built yet.

The examples were written without FSR in mind. A cause that recurs is an idiom the lowerer may be missing; once read, each one either becomes a lowering with a test of its own or is kept as a refusal that is right.

```sh
cargo test -p corpus
CORPUS_BLESS=1 cargo test -p corpus   # takes this run's outcomes into the three outcome files
```

The Svelte corpus needs `snapfirec-svelte` on `PATH` and fetches Svelte's compiler once for the first example. The Vue corpus needs `snapfirec-vue` on `PATH`.

`cargo test -p corpus --test live` loads every React, Svelte and Vue example as a page through the stock host, one application per framework for Svelte and Vue and several for React. A page passes when it answers 200, its islands hydrate, it shows the text the server sent, its first 20 buttons take a click and nothing is logged as an error. The examples under `everyday/` are held the same way. They are patterns people write that the documentation has no example of. A page that cannot pass is named in `live_reasons.txt` with why. A named page that passes fails the test until its line is taken out. `LIVE_KEEP=<dir>` leaves the applications there.

`cargo test -p corpus --test ported` migrates each application under `ported/` and each exercise of SvelteKit's tutorial that builds, then runs `fsr check` on the result. An application under `ported/` is one pattern of Next.js or Nuxt, such as a cookie read in a page or a form posting to an action. A case passes when the check does or when every file the check stops on has a note from the migration that names it. `PORTED_KEEP=<dir>` leaves the projects there.

A change to the lowerer that moves an outcome fails the test, naming each example whose outcome changed; bless the run once the change is the one intended.

| Path | What it is |
| --- | --- |
| `react_dev/` | 641 examples from react.dev, see [NOTICE.md](NOTICE.md) |
| `template/` | the configuration, `fsr.common.toml`, and the import map every example is built with |
| `outcomes.txt` | one line per example, the outcome it is held to |
| `migrated_outcomes.txt` | one line per react.dev example not held as `lowered`: its outcome once `fsr migrate` has moved what its components await into the route's loader, `eager` when the read moved is one only a later render makes |
| `tests/react_dev_migrated.rs` | the migration and build of each of those examples and the comparison |
| `tests/corpus.rs` | the build of every example and the comparison |
| `tests/live.rs` | the pages of every React, Svelte and Vue example loaded, hydrated and clicked |
| `live.spec.tsx` | the test each of those pages runs under `fsr test` |
| `live_reasons.txt` | one line per page that cannot pass, with why; `left out:` for one that is not loaded |
| `everyday/` | everyday patterns the documentation has no example of, by framework |
| `svelte_dev/` | 167 examples and tutorial solutions from svelte.dev, see [NOTICE.md](NOTICE.md) |
| `template_svelte/` | the configuration and the import map every Svelte example is built with, Svelte 5.57.2 vendored |
| `svelte_outcomes.txt` | one line per Svelte example, the outcome it is held to |
| `tests/svelte_dev.rs` | the build of every Svelte example and the comparison |
| `vuejs_org/` | 70 examples and tutorial steps from vuejs.org, each in its Composition API and Options API form, see [NOTICE.md](NOTICE.md) |
| `template_vue/` | the configuration and the import map every Vue example is built with, Vue vendored |
| `vue_outcomes.txt` | one line per Vue example, the outcome it is held to |
| `tests/vuejs_org.rs` | the build of every Vue example and the comparison |
| `ink_examples/` | the 29 examples of Ink, run in the terminal, see [NOTICE.md](NOTICE.md) |
| `ink_outcomes.txt` | one line per Ink example: `rendered` or `refused:` with the reason |
| `tests/ink.rs` | the run of every Ink example and the comparison; `CORPUS_FRAMES=1` prints each first frame |
| `next_examples/` | the 231 examples of Next.js, see [NOTICE.md](NOTICE.md) |
| `next_outcomes.txt` | one line per Next.js application: what `fsr migrate` made of it and how its build went, with the pages routed and the notes left |
| `tests/next_examples.rs` | the migration and build of every Next.js application and the comparison; `CORPUS_NOTES=1` prints each note |
| `nuxt_examples/` | the 24 examples of Nuxt and the layer they extend, see [NOTICE.md](NOTICE.md) |
| `ported/` | 36 one-pattern applications of Next.js and 36 of Nuxt |
| `tests/ported.rs` | the migration and the check of each of those and of SvelteKit's exercises |
| `sveltekit_tutorial/` | the 46 exercises of the SvelteKit chapters of the svelte.dev tutorial, see [NOTICE.md](NOTICE.md) |
