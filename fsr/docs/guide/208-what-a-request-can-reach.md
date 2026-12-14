# 208. What a request can reach

The question this chapter answers: what does an FSR server run when a request arrives, which parts of it read bytes a client sent and what is left for the application to get right?

**For:** everyone. Security reviewers can start here.

## What runs on the server

The build turns loaders, actions, server islands, middleware and route handlers into a plan file. The plan is written in a fixed set of operations, chosen at build time. The Rust host reads the plan at boot and evaluates it for each request.

The host has no JavaScript engine. `fsr test` runs tests in QuickJS through `snapfire_fsr_engine`. The host does not depend on that crate. The host's dependency graph shows this:

```sh
cargo tree -p snapfire_fsr_host -e normal -i snapfire_fsr_engine
```

Cargo answers that `snapfire_fsr_engine` did not match any packages, because nothing in the host's graph is that crate.

No npm package runs in the host. A library added with `fsr add` (chapter [301](301-dependencies-without-npm.md)) is vendored for the browser and served as a file. The exception is `svelte/easing`. Its functions are plain math with one file for the server and the browser, so the build reads the vendored file as it reads the application's own code and a render can call them.

A Rust override (chapter [201](201-graduating-to-rust.md)) runs in the same process as the host. `source_override` and `action_override` replace one loader source or one action with Rust, which suits a path you want written by hand. An override does not isolate anything.

## The readers that take a client's bytes

| Reader | Takes | Written in |
| --- | --- | --- |
| HTTP parsing | the request line, headers and framing | hyper, with actix-http when the host is mounted in actix |
| Action input | a JSON or form body | FSR's payload decoder, checked against the action's contract |
| Session | the session cookie | FSR's session codec |
| Sign-in | the auth callback's form, JSON or query | `snapfire_fsr_auth` and its providers |
| Plan | the plan file, at boot | the plan reader in `snapfire_fsr_ir` |

The host does not decompress a request body. Under hyper nothing decodes `Content-Encoding`. Mounted in actix, the host reads the body as sent and takes actix-web without its compression features, so the host's graph has no zstd or Brotli crate:

```sh
cargo tree -p snapfire_fsr_host --features actix,ws -e normal | grep -E 'zstd|brotli'
```

This prints nothing. An application that declares `actix-web = "4"` in its own `Cargo.toml` turns actix's default features back on, compression included, for its whole build. Declare it with `default-features = false` to keep them off.

The session cookie is read only after it checks out. A signed cookie is `{id}.{hmac}` and its id is used only when the HMAC-SHA256 signature matches a key in the ring. A sealed cookie is AES-256-GCM and its record is decoded only after it decrypts and authenticates. Chapter [203](203-sessions-and-identity.md) covers both.

## Bugs with nothing to reach

These follow from what runs on the server:

- **Deserialization into a JavaScript runtime.** A body decodes against a typed contract into Rust values. There is no JavaScript heap for a payload to build objects in.
- **Bugs in a JavaScript runtime or the native libraries it bundles.** The host has no V8, llhttp or undici. It also has none of the Brotli, zlib, OpenSSL or c-ares builds that Node and Bun bundle.
- **Prototype pollution on the server.** The plan's operations have no prototypes.
- **npm code at request time.** Nothing from `node_modules` or `vendor/` runs in the host.
- **Code injection through eval.** A request cannot add an operation to the plan.

## What stays with the deployment and the application

- **The HTTP layer.** hyper, actix and any proxy in front publish their own advisories.
- **FSR's own readers** in the table above. They are Rust. A logic bug in one is still a bug.
- **Authorization.** Nothing catches a loader or an action that skips a check.
- **The browser.** Islands are JavaScript. A vendored library's advisory still applies there. The content security policy is built in. An application `fsr new` makes starts on a report-only policy. Chapter [305](305-third-party-scripts.md) covers the policy.
- **TLS.** The host's `tls` feature and FSR's outbound clients use rustls through `fibre_tls`: ring's provider with ML-KEM-768 from libcrux beside X25519, so a peer that offers the hybrid X25519MLKEM768 agrees it. The OIDC client, the sites store and the service crate's HTTP and GraphQL transports go through `fibre_http`. The gRPC transport opens its own TLS connection through `fibre_tls`. ring includes C and assembly for its cryptography.
- **Outbound calls.** TLS and decompression on a backend response belong to the client that made the call.
