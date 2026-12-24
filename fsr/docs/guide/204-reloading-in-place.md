# 204. Reloading in place

The question this chapter answers: what changes when the application changes under a running host and what does not?

**For:** platform developers.

## The request tables

The host keeps the plan, the contracts, the clients, the document head, the static roots, the locales and the identity flow in one structure a request takes once at the edge and keeps for its lifetime. Nothing a request reads can change halfway through it. The sessions are the exception: the store that holds every signed-in user lives beside the tables, not in them.

That split is what makes a reload cheap. `Host::reload` reads the artifact again through the loader the host was built from, runs every check a boot runs, then swaps the pointer. A request in flight finishes on the tables it started with; the next one sees the new ones; a rebuild that fails leaves the old ones serving. Sessions are unaffected.

```rust
let host = Host::from(".")?.build()?;
let report = host.reload()?;
```

A Rust binary that added services, natives, a store or an evaluator reloads the same way. The host keeps everything the builder was given beyond the configuration and installs the same objects again on the rebuilt tables, in the order they were given. A binary that mounted a site by hand gives the builder a reloader, a builder for the application as it now stands. `reload_with` takes such a builder made on the spot.

## What is refused

A reload whose `[session]` differs from the one the running store was built from is refused and leaves the tables alone. The store outlives the reload, so a changed store would strand the records and a changed ttl would disagree with it: those want a restart and the error says so. The keys are the exception: a changed `key` or `previous_keys` is a rotation and a reload applies it to the running ring, so an old key kept in `previous_keys` still verifies until it is removed.

Everything else a boot refuses, a reload refuses the same way: a name nothing binds, a contract two files define, a bundle carrying a loader, a site that does not fit.

A boot check cannot see a loader that fails on every request, so the reloads a deploy drives, `SIGHUP`, the sites poll and `POST /__fsr/sites/reload`, render the candidate before the swap: every warmable source is loaded, every route that reads nothing of the request is rendered and each mounted site's `[site] probe` list is rendered as the visitor it names, then the checks a Rust host registered with `reload_check` run. A backend that is down, a timeout or a crash refuses the candidate with the source or the path named and the running tables keep serving; a page's own `not_found` or `unauthorized` passes unless a named probe asked for that page. Chapter 205 has the site's side. The dev loop's reload stays unchecked, since a developer wants the broken page on screen with its error.

## The dev loop

When the generated files change, `fsr dev` posts `POST /__fsr/reload` to the running server and, under `--verbose`, prints the report that comes back; the process restarts only when the reload is refused or when the Rust project itself changed. A page edit keeps every session and every open document, which then hears on `/__fsr/events` that something moved and refreshes its route in place.

| What changed | What happens |
| --- | --- |
| a page, a stylesheet | rebundle, open documents refresh |
| a loader, an action, a client document, the middleware | regenerate, rebundle, reload in place |
| `[session]` apart from the keys, Rust under `src/` | rebuild, restart |
| `session.key`, `session.previous_keys` | reload, which rotates the ring |

## The lab

Run the portal with `fsr dev --verbose app` from `examples/portal_react_ts`, sign in, then change a line of `routes/page.tsx` and save. Watch the loop print a fresh boot report without a `dev: server started` line, reload the page and see the new text with your sign-in intact: the portal's binary adds nothing to its configuration, so the loop had the host reread it in place. Then set `session.key` in `config/fsr.development.toml` without keeping the generated one in `previous_keys`: the loop reloads in place and the next request is anonymous, since the old cookie fails to verify. Change `session.ttl` instead and the loop prints `reload refused` and restarts. The ops console restarts on every generated change instead, because its binary registers extensions and sets no reloader; add one and it reloads in place.
