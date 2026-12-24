# snapfire_fsr_sites guide

## Table of Contents

* [Core Concepts](#core-concepts)
* [Quick Start](#quick-start)
* [Writing the Table](#writing-the-table)
* [Pinning an Artifact](#pinning-an-artifact)
* [Laying Out a Deploy Tree](#laying-out-a-deploy-tree)
* [Fetching from a Store](#fetching-from-a-store)
* [Deploying a Site](#deploying-a-site)
* [Error Handling](#error-handling)

## Core Concepts

* **Artifact.** A deploy tree: `config/` beside `app/` and `serve/`, the way `Host::from` reads a project. It is what the shell mounts.
* **Layout.** Where each file of a tree goes, derived from what the file is rather than from where it sat in the project. A configured path is never joined onto the tree root, so nothing a configuration says can place a file outside it.
* **Table.** The `[sites]` section of the shell's configuration: one `[sites.<name>]` per mounted site, a `root` versions resolve under and a `poll` interval.
* **Hash.** xxh3 over the artifact's listing, each file's path, size and sha256 in path order. Over the listing rather than the bytes, so a manifest alone yields it. The table may pin it; a directory whose hash differs is refused.
* **Reread.** The host rebuilds its tables through the loader it was built from, mounting the sites again on the way; this crate asks for it on `SIGHUP` and when a poll finds the table resolving differently from last time.

## Quick Start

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

`fsr serve` does exactly this over a shell with no Rust beside it.

## Writing the Table

```toml
[sites]
root = "/srv/sites"
poll = "30s"

[sites.billing]
artifact = "billing@1.4.2"

[sites.reports]
artifact = "../reports"
```

`billing@1.4.2` resolves to `<root>/billing/1.4.2` and reports version `1.4.2`; a path resolves against the project root and reports version `path`. A version without a `root` is refused when the configuration loads.

```rust
for site in snapfire_fsr_sites::resolve(&config)? {
  println!("{} at {} is {} ({})", site.name, site.artifact.display(), site.version, site.hash);
}
```

## Pinning an Artifact

```toml
[sites.billing]
artifact = "billing@1.4.2"
hash = "3a098783bbb3ebc5"
```

The hash is the one `hash_dir` computes and the report and `GET /__fsr/sites` print. A directory that hashes differently is refused before anything is mounted, so a table that names a version and its hash cannot mount bytes it did not mean.

```rust
let hash = snapfire_fsr_sites::hash_dir(std::path::Path::new("/srv/sites/billing/1.4.2"))?;
```

## Laying Out a Deploy Tree

`layout` answers what a tree holds and where, for a project about to be packed or for an artifact being verified.

```rust
let config = snapfire_fsr_host::config::Config::load("sites/billing")?;
let laid = snapfire_fsr_sites::layout(std::path::Path::new("sites/billing"), &config)?;
for row in laid.rows()? {
  println!("{}", row.path);
}
```

Configuration lands under `config/`, everything the host reads at boot under `app/` and each static root under `serve/` at the route it answers. None of those is the path the file had in the project, which is what lets a site point a static root at a build outside its own directory and still pack. A destination that is not a plain relative path is an error rather than a write, so a route that climbs is refused.

The paths that moved are named back in a generated `config/fsr.bundle.toml`, the last file the host's configuration ladder loads. That makes the layout idempotent: laying a tree out again yields the same tree, which is why `Listing::of` works on a working tree and on the artifact copied out of it and gets the same hash.

`Placement::required` marks what the host will not start without, which is what `fsr doctor` reports on before a bundle is written.

## Fetching from a Store

`[sites] store` names where a version the cache lacks comes from. `mount_all` fetches every `name@version` row the cache under `root` does not hold, verifies each against the manifest packed with it and renames it into place before mounting.

```toml
[sites]
root = "deploy/sites"
store = "http://127.0.0.1:8199"   # or a directory of archives, against the project root

[sites.status]
artifact = "status@1.0.0"
```

A directory is a `TarStore`; a URL is an `HttpStore`, which needs the `http` feature and reads one `Name: Value` header from `FSR_SITES_STORE_HEADER`. The files are `<name>-<version>.tar.gz`, what `fsr sites pack` writes.

```rust
let fetched = snapfire_fsr_sites::fetch_missing(&config, &snapfire_fsr_sites::TarStore::new("deploy/archives"))?;
for installed in fetched {
  println!("{}@{} into {}", installed.name, installed.version, installed.path.display());
}
```

A store of your own implements `Store` and goes to the mount directly, so every reload fetches through it too:

```rust
struct Registry { base: String }

impl snapfire_fsr_sites::Store for Registry {
  fn describe(&self) -> String {
    self.base.clone()
  }

  fn fetch(&self, package: &str, version: &str, into: &Path) -> Result<Manifest, InstallError> {
    let archive = download(&self.base, package, version)?;
    Ok(snapfire_fsr_sites::unpack(&archive, into)?)
  }
}

let store: Arc<dyn snapfire_fsr_sites::Store> = Arc::new(Registry { base: "https://registry.internal".into() });
let builder = snapfire_fsr_sites::mount_all_with(builder, store.as_ref())?;
let builder = snapfire_fsr_sites::mountable_with(builder, store);
```

`fetch` only has to put the artifact and its manifest in `into`. The cache checks every file before the rename, so a store cannot install bytes the manifest does not describe.

## Deploying a Site

A deploy is the artifact laid out under the root, the table's pointer moved and the host told. `watch` reloads on `SIGHUP` at once and, with `poll` set, rereads the table on that interval and reloads when a row's path, version or hash moved. Rereading an unchanged table does nothing, so a signal can be resent at any time and an instance that missed one converges on the next poll.

The pointer is best kept out of the shell's configuration. `[sites] table` names a document of its own, a file or a URL. A row then names its artifact bare:

```toml
[sites]
root = "sites"
table = "deploy/table.toml"

[sites.billing]
artifact = "billing"
```

```toml
[billing]
version = "1.4.3"
hash = "4c1d3e8a90f2b761"
```

Moving `version` in the table is the deploy. The reload then reads the table and the artifacts and rebuilds the shell from what it booted with. A site deploy never carries whatever state the shell's own files are in. Without a table the shell's configuration is the pointer. Moving a row there reloads the shell as well. `artifact = "billing@1.4.2"` in the row still pins the version and wins over the table, which is how an operator freezes one site during an incident.

```sh
kill -HUP $(pgrep portal_react_ts)
curl http://127.0.0.1:8100/__fsr/sites
```

A reload that is refused, a bad hash or a site that does not boot, leaves the running tables alone and logs why under the `fsr::sites` target.

## Error Handling

`SitesError::Host` is a `HostError` from loading or mounting; `SitesError::Artifact { name, message }` names the row whose artifact is missing, unreadable or hashes differently from its pin.

```rust
match snapfire_fsr_sites::mount_all(builder) {
  Ok(builder) => builder,
  Err(snapfire_fsr_sites::SitesError::Artifact { name, message }) => return refuse(format!("sites.{name}: {message}")),
  Err(e) => return refuse(e.to_string()),
}
```
