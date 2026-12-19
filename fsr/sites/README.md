# snapfire_fsr_sites

[![Crates.io](https://img.shields.io/crates/v/snapfire_fsr_sites.svg)](https://crates.io/crates/snapfire_fsr_sites)
[![Docs.rs](https://docs.rs/snapfire_fsr_sites/badge.svg)](https://docs.rs/snapfire_fsr_sites)
[![License: MPL-2.0](https://img.shields.io/badge/License-MPL%202.0-brightgreen.svg)](https://opensource.org/licenses/MPL-2.0)

Finds, checks and mounts the sites an FSR shell serves, then swaps in new versions without a restart.

A shell is an FSR application that mounts other FSR applications, called sites, under its own prefixes. The `[sites]` table in its configuration names each site's artifact by version or by path:

```toml
[sites]
root = "/srv/sites"
poll = "30s"

[sites.billing]
artifact = "billing@1.4.2"
```

This crate resolves each row to a directory and hashes it. A row that pins a `hash` is refused when the directory hashes differently. A version the cache lacks can be fetched from a store first. Then every site is mounted on the host and runs inside the shell's process as a Unified Site. To deploy a new version, change the row and send `SIGHUP`. With `poll` set, the host also notices on its own.

A site can also run as an Isolated Site, in a process of its own under a shell its team publishes as an artifact. The site's configuration names that shell in a `[shell]` row and the process serves the shell's pages and the site's on the site's own port. Moving the row swaps the shell in place, the same way.

What crosses between teams is checked before it serves:

* **Pinned content.** A row's `hash` covers every file, so the shell never mounts bytes the table did not mean.
* **Signed artifacts.** A publisher signs at pack with Ed25519 and ML-DSA-65 together. The receiving side trusts key fingerprints and can refuse anything unsigned.
* **No plain-text secrets.** Packing refuses a configuration holding a secret in plain text. A shell's secrets travel sealed to a group key every process of the deployment holds.
* **The shell contract.** A site built against a shell's store keys and framework versions is refused by a shell that changed them.
* **Probes.** A reload renders the candidate first and keeps the running version serving when a page fails.

Most applications never depend on this crate. `fsr serve` uses it in development and the `fsr-server` binary uses it in production. Use it directly when your application has its own host crate and mounts sites.

* The task guide is [README.USAGE.md](README.USAGE.md).
* The call surface is [API_REFERENCE.md](API_REFERENCE.md).

## Install

```toml
[dependencies]
snapfire_fsr_sites = "0"
```

Feature `http` adds a store and a deploy table fetched over HTTP, through `fibre_http` with TLS from `fibre_tls`. Feature `reload_route` adds `POST /__fsr/sites/reload` to the host. Feature `server` builds the `fsr-server` binary.

## Quick start

```rust
use std::sync::Arc;
use snapfire_fsr_host::{Config, Host};

let root = std::path::PathBuf::from(".");
let builder = snapfire_fsr_sites::mount_all(snapfire_fsr_sites::mountable(Host::from(&root)?))?;
let host = Arc::new(builder.build()?);
let poll = Config::load(&root).ok().and_then(|c| snapfire_fsr_sites::poll_of(&c));
snapfire_fsr_sites::watch(host.clone(), root, poll);
host.serve("127.0.0.1:8100").await?;
```

## What it covers

| Task | Call |
| --- | --- |
| Mount every site the configuration names as a Unified Site | `mount_all` over a `HostBuilder` |
| See where each row resolves and what it hashes to | `resolve` |
| Hash an artifact the way the table pins it | `hash_dir` |
| Lay a project out as a deploy tree | `layout`, `parts` |
| Pack an artifact, unpack it and check it against its manifest | `pack`, `unpack`, `Manifest::verify` |
| Fetch a missing version from a directory of archives or an HTTP server | `[sites] store`, `TarStore`, `HttpStore`, `fetch_missing` |
| Fetch from a registry of your own | a `Store` passed to `mount_all_with` or `mountable_with` |
| Keep the deploy pointer apart from the shell's configuration | `[sites] table`, `table_of` |
| Sign an artifact and check it against trusted keys | `sign::Signer`, `pack_signed`, `sign::check`, `trust` and `require_signed` on a row |
| Run an Isolated Site in its own process under a packed shell | `[shell]`, `under_shell`, `watch_shell`, `shell_store_of` |
| Reread the table on `SIGHUP` or a poll and reload the host | `watch`, `poll_of`; `watch_shell` and `shell_poll_of` for a site's process |
| Run the stock host the way `fsr serve` does | `serve::host_of`, `serve::listen` |
| Serve an application with no crate of its own in production | the `fsr-server` binary, which `fsr bundle` copies into the deploy tree |
