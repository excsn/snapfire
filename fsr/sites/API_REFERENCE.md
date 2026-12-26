# API Reference: snapfire_fsr_sites

Resolves, hashes, installs, mounts and watches the `[sites]` table of a shell's configuration on `snapfire_fsr_host`.

## Contents

* [1. Resolving](#1-resolving)
  * [`Resolved`](#resolved)
  * [`resolve`](#resolve)
  * [`hash_dir`](#hash_dir)
  * [`published`](#published)
* [2. The Deploy Tree](#2-the-deploy-tree)
  * [`Layout`](#layout)
  * [`Placement`](#placement)
  * [`Source`](#source)
  * [`Row`](#row)
* [3. Artifacts](#3-artifacts)
  * [`Listing`](#listing)
  * [`Entry`](#entry)
  * [`ArtifactKind`](#artifactkind)
  * [`Manifest`](#manifest)
  * [`identity`](#identity)
  * [`pack`](#pack)
  * [`unpack`](#unpack)
* [4. Signing](#4-signing)
  * [`Signer`](#signer)
  * [`Signature`](#signature)
  * [`check`](#check)
* [5. Installing](#5-installing)
  * [`Store`](#store)
  * [`TarStore`](#tarstore)
  * [`ArchiveStore`](#archivestore)
  * [`HttpStore`](#httpstore)
  * [`Cache`](#cache)
  * [`Installed`](#installed)
  * [`store_of`](#store_of)
  * [`fetch_missing`](#fetch_missing)
* [6. Mounting](#6-mounting)
  * [`mount_all`](#mount_all)
  * [`mount_all_with`](#mount_all_with)
  * [`mountable`](#mountable)
  * [`mountable_with`](#mountable_with)
* [7. Watching](#7-watching)
  * [`watch`](#watch)
  * [`reload`](#reload)
  * [`table_of`](#table_of)
  * [`poll_of`](#poll_of)
* [8. A Site's Own Process](#8-a-sites-own-process)
  * [`under_shell`](#under_shell)
  * [`shell_place`](#shell_place)
  * [`shell_dir`](#shell_dir)
  * [`reload_shell`](#reload_shell)
  * [`watch_shell`](#watch_shell)
  * [`shell_table_of`](#shell_table_of)
  * [`shell_poll_of`](#shell_poll_of)
  * [`shell_store_of`](#shell_store_of)
* [9. Serving](#9-serving)
  * [`serve::project_root`](#serveproject_root)
  * [`serve::host_of`](#servehost_of)
  * [`serve::builder_with_mounts`](#servebuilder_with_mounts)
  * [`serve::listen`](#servelisten)
  * [`serve::own_listen`](#serveown_listen)
  * [`fsr-server`](#fsr-server)
* [10. Error Handling](#10-error-handling)
  * [`SitesError`](#siteserror)
  * [`InstallError`](#installerror)
  * [`LayoutError`](#layouterror)
  * [`ArtifactError`](#artifacterror)
  * [`ServeError`](#serveerror)

## 1. Resolving

### Resolved

One row of the `[sites]` table, resolved.

* `pub struct Resolved { pub name: String, pub artifact: PathBuf, pub version: String, pub hash: String, pub allow_engine: bool }`. `Debug`, `Clone`, `PartialEq`, `Eq`, `#[non_exhaustive]`.

### resolve

* `resolve(config: &Config) -> Result<Vec<Resolved>, SitesError>`: every `[sites.<name>]` row that names an `artifact`, in name order. Empty when there is no `[sites]` section.
* An `artifact` holding `@` and no `/` is `name@version` and resolves to `<sites.root>/<name>/<version>`. Any other is a path against `config.root`, with version `path`.
* `Artifact` when a row is not a directory, cannot be hashed or hashes differently from a pinned `hash`.

### hash_dir

* `hash_dir(dir: &Path) -> Result<String, ArtifactError>`: `Listing::of(dir)?.hash()`. Sixteen hex digits.

### published

* `published(config: &Config) -> Result<BTreeMap<String, Value>, SitesError>`: the collections the sites `config` mounts published, keyed `<site>:<collection>` as `content.collection` reads them. Each comes from the site's `config::COLLECTIONS_FILE`, as its last build wrote it. A site with no such file publishes none. Nothing is fetched.
* `resolve`'s errors, `Host` when a site's configuration does not load and `Artifact` when its collections file does not read or parse.

## 2. The Deploy Tree

Constants in `layout`: `CONFIG = "config"`, `APP = "app"`, `SERVE = "serve"`, `GENERATED = "generated"`, `LAYER = "fsr.bundle.toml"`.

### Layout

Where a deploy tree puts each file it ships.

* `pub struct Layout { pub places: Vec<Placement> }`. `Debug`, `Clone`, `PartialEq`, `Eq`, `#[non_exhaustive]`.
* `layout(root: &Path, config: &Config) -> Result<Layout, LayoutError>`: the placements `config` implies, in destination order. `NoConfig` when `config.sources` is empty.
* `parts(root: &Path, config: &Config) -> Result<Vec<String>, ArtifactError>`: `layout(root, config)?.parts()`.
* `rows(&self) -> Result<Vec<Row>, LayoutError>`: every file the tree holds, in path order. A placement whose source is absent contributes nothing.
* `parts(&self) -> Vec<String>`: the destinations, as paths in the tree.

Destinations:

* `config/`: the whole configuration directory when the project has one apart from `root`, else each of `config.sources` by file name.
* Overlays: with the whole directory, every other `fsr.<stem>.toml` or `fsr.<stem>.yaml` in it except `fsr.common` and `fsr.bundle` is read as an overlay and the files it names are placed too. `Overlay` when one does not load.
* `config/fsr.bundle.toml`: generated, unless the configuration directory already holds one. It sets `[app] dir = "app"`, `[server] plan`, `contracts`, `prerender` and `dev = false`, `[document] import_map`, `entry` and `styles`, each `[clients.<name>] document` and `responses` and every `[[static]]` route against `../serve/<route>`.
* `app/generated/<file name>`: the plan, `plan.sexp` when `server.plan` has no file name.
* `app/generated/contracts`: the contracts.
* `app/generated/prerender`: `server.prerender`.
* `app/<file name>`: the import map.
* `app/generated/assets.json`, `app/generated/tailwind.cards.json`, `app/generated/messages.json` and `app/dist/.snapfire-build.json`: when present.
* `app/<path>`: every `.tera` template under the application directory.
* `app/clients/<name>.openapi.json` or `app/clients/<name>.proto`: each `[clients.<name>]` document. `<name>.mock.json` beside it for a mock's recorded responses.
* `serve/<route>`: each `[[static]]` root, slashes trimmed.
* `serve/<bundle route>/<hashed name>`: each `[bundle]` output under its content-hashed name.
* `serve/static/js/fsr/<file>`: the FSR client modules, when `config` has no `[site]` and no `[[static]]` root on `/static/js/fsr`. Minified files are included when `document.client` asks for them.

### Placement

One file or directory of a layout.

* `pub struct Placement { pub to: String, pub from: Source, pub required: bool }`. `Debug`, `Clone`, `PartialEq`, `Eq`, `#[non_exhaustive]`.
* `required` is true for the configuration, the plan, the import map, each template and each client's document and responses. The host refuses to start without them.
* `path(&self) -> Option<&Path>`: the source, when it comes from the project.
* `exists(&self) -> bool`: whether the source is there. Always true for `Source::Text`.

### Source

* `pub enum Source { Path(PathBuf), Text(String) }`: a file in the project or text the layout generates. `Debug`, `Clone`, `PartialEq`, `Eq`.

### Row

One file of a tree.

* `pub struct Row { pub path: String, pub from: Source }`. `Debug`, `Clone`, `PartialEq`, `Eq`, `#[non_exhaustive]`.
* `bytes(&self) -> Result<Vec<u8>, LayoutError>`: the file's content.

## 3. Artifacts

### Listing

Every file an artifact ships, in path order.

* `pub struct Listing { pub entries: Vec<Entry> }`. `Debug`, `Clone`, `Default`, `PartialEq`, `Eq`, `#[non_exhaustive]`.
* `Listing::of(dir: &Path) -> Result<Listing, ArtifactError>`
* `Listing::of_config(root: &Path, config: &Config) -> Result<Listing, ArtifactError>`
* `Listing::of_rows(rows: &[Row]) -> Result<Listing, ArtifactError>`
* `hash(&self) -> String`: xxh3 over each entry's path, size and digest, in path order. Sixteen hex digits. It covers the listing, not the bytes.
* `bytes(&self) -> u64`: the total size.

### Entry

* `pub struct Entry { pub path: String, pub size: u64, pub sha256: String }`. `Debug`, `Clone`, `PartialEq`, `Eq`, `Serialize`, `Deserialize`, `#[non_exhaustive]`.

### ArtifactKind

* `pub enum ArtifactKind { Site, Shell }`, in `artifact`. `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`, `Default` (`Site`), `Serialize`, `Deserialize` as `"site"` and `"shell"`.
* A manifest written without a `kind` is a `Site`.

### Manifest

The `.snapfire-site.json` at an artifact's root. Constants in `artifact`, the two formats also at the crate root: `MANIFEST = ".snapfire-site.json"`, `FORMAT = 2` (the format written) and `OLDEST_READABLE = 2` (the oldest read). A manifest is read when its `format` is from `OLDEST_READABLE` to `FORMAT`, at install, when unpacking and when the cache already holds the version. A raise of `FORMAT` keeps `OLDEST_READABLE` where it was, so a host upgraded past it still installs every site an older fsr published.

* `pub struct Manifest { pub format: u32, pub kind: ArtifactKind, pub name: String, pub version: String, pub at: String, pub hash: String, pub files: Vec<Entry> }`. `Debug`, `Clone`, `PartialEq`, `Eq`, `Serialize`, `Deserialize`, `#[non_exhaustive]`.
* A site's `name` is its `[site] name` and `at` its `[site] at`. A shell's `name` is its `[app] name` and `at` is `/`.
* `Manifest::of(dir: &Path, version: &str) -> Result<Manifest, ArtifactError>`
* `Manifest::of_rows(dir: &Path, version: &str, config: &Config, rows: &[Row]) -> Result<Manifest, ArtifactError>`: `NotASite` when `config` has neither `[site]` nor `[app] name`.
* `Manifest::path(dir: &Path) -> PathBuf`
* `Manifest::read(dir: &Path) -> Result<Option<Manifest>, ArtifactError>`: `None` when `dir` has no manifest.
* `Manifest::read_archive(archive: &Path) -> Result<Manifest, ArtifactError>`: reads the manifest from a gzipped tar without unpacking it.
* `write(&self, dir: &Path) -> Result<(), ArtifactError>`
* `verify(&self, dir: &Path) -> Result<(), ArtifactError>`: every listed file is present with its listed digest, no unlisted file is present and the listing hashes to `hash`.

### identity

* `identity(dir: &Path, config: &Config) -> Result<(ArtifactKind, String, String), ArtifactError>`, in `artifact`: the kind, name and prefix the application at `dir` publishes as. `NotASite` when it has neither `[site]` nor `[app] name`.

### pack

* `pack(dir: &Path, version: &str, out: &Path) -> Result<Manifest, ArtifactError>`: writes the artifact at `dir` to `out` as a gzipped tar laid out as a deploy tree, with its manifest at the archive root. Entries carry no timestamp and no owner. Packing the same tree twice gives the same bytes.
* A site carries `app/generated/shell.built.json` and a shell `app/generated/shell.json` when its build wrote one, so the shell contract is checked wherever the two meet.
* Refuses with `PlainSecrets`, before writing anything, when a configuration file it ships holds a secret in plain text (`config::plain_secrets_in`). `config/fsr.development.toml` is not checked.
* Refuses with `AbsentStatics`, before writing anything, when a `[[static]]` row names a directory that does not exist (`Config::absent_statics`). An empty directory packs.

### unpack

* `unpack(archive: &Path, into: &Path) -> Result<Manifest, ArtifactError>`: `into` must not exist. The manifest is returned unverified.
* Refuses an absolute entry, an entry containing `..` and an entry that is not a regular file, before writing anything.

## 4. Signing

In module `sign`, on fibre_crypt's hybrid signature: Ed25519 beside ML-DSA-65, accepted only when both verify. A public key's text form is `ed25519-mldsa65:<base64>` (`PUBLIC_PREFIX`), its fingerprint `sha256:<hex>` (`FINGERPRINT_PREFIX`) and a private key's `ed25519-mldsa65-secret:<base64>` (`SECRET_PREFIX`). `trust` lists fingerprints and every signature carries its full public key. Signatures are made under the context `snapfire-artifact`.

### Signer

* `pub struct Signer`: a publisher's private key.
* `Signer::generate() -> Result<(String, Signer), String>`: a new key with its private text form.
* `Signer::from_text(text: &str) -> Result<Signer, String>` and `Signer::from_file(path: &Path) -> Result<Signer, String>`.
* `public_key(&self) -> &str`: the public key's text form, which every signature carries.
* `fingerprint(&self) -> &str`: what a receiving side lists in `trust`.
* `fingerprint_of(key: &str) -> Option<String>`: the fingerprint of a public key's text form.
* `sign(&self, manifest: &Manifest) -> Result<Signature, String>`: over the manifest's kind, name, version and hash. Deterministic.

### Signature

* `pub struct Signature { pub key: String, pub signature: String }`, `#[non_exhaustive]`, `Serialize`, `Deserialize`. `Manifest::signatures` holds them. An unsigned manifest writes no `signatures` field.
* `pack_signed(dir: &Path, version: &str, out: &Path, signer: Option<&Signer>) -> Result<Manifest, ArtifactError>`, at the crate root: `pack` with the manifest signed.

### check

* `check(dir: &Path, hash: &str, trust: &[String], required: bool) -> Result<Option<String>, String>`: the artifact at `dir`, whose content hashes to `hash`. Answers the fingerprint of the key that vouched for it. Answers `None` for an unsigned artifact allowed through. Messages name keys by fingerprint.
* `check_manifest(manifest: &Manifest, hash: &str, trust: &[String], required: bool) -> Result<Option<String>, String>`: the same over a manifest already read.
* Every signature has to match the content whatever the policy. With `trust` set, one has to be by a listed key. With `required`, an unsigned artifact is refused and so is a signed one when `trust` is empty.
* `resolve` runs it for every mount with the row's `trust` and `[sites] require_signed`. `under_shell` runs it with `[shell] trust` and `require_signed`.

## 5. Installing

Feature `http` adds `HttpStore`. Constants in `install`: `STAGING = ".staging"` is the staging directory under a cache root. `LOCK = ".lock"` is the cache's lock file. At the crate root: `STORE_HEADER_ENV = "FSR_SITES_STORE_HEADER"`.

### Store

Where a version's bytes come from.

* `pub trait Store: Send + Sync`
* `fn describe(&self) -> String`: the store's name in reports and errors.
* `fn fetch(&self, package: &str, version: &str, into: &Path) -> Result<Manifest, InstallError>`: writes the artifact into `into`, an empty directory, with its manifest at the root. The cache verifies the result.

### TarStore

A directory of `<package>-<version>.tar.gz` files.

* `pub struct TarStore { pub dir: PathBuf }`. `Debug`, `Clone`, `#[non_exhaustive]`.
* `TarStore::new(dir: impl Into<PathBuf>) -> TarStore`
* `archive(&self, package: &str, version: &str) -> PathBuf`
* `archive` is `<dir>/<package>-<version>.tar.gz`.
* `fetch` returns `Absent` when the file is not there.

### ArchiveStore

One archive, answered for whatever version is asked.

* `pub struct ArchiveStore { pub archive: PathBuf }`. `Debug`, `Clone`, `#[non_exhaustive]`.
* `ArchiveStore::new(archive: PathBuf) -> ArchiveStore`

### HttpStore

`GET <base>/<package>-<version>.tar.gz` with every header. Feature `http`.

* `pub struct HttpStore { pub base: String, pub headers: Vec<(String, String)> }`. `Debug`, `Clone`, `#[non_exhaustive]`.
* `HttpStore::new(base: impl Into<String>) -> HttpStore`: trims a trailing slash.
* `header(self, name: impl Into<String>, value: impl Into<String>) -> HttpStore`
* `url(&self, package: &str, version: &str) -> String`
* `fetch` returns `Absent` on a 404 and `Fetch` on any other failure.
* Fetched with `fibre_http::SyncClient`, over TLS through `fibre_tls` for an `https` base. A gzip-encoded response is decoded.

### Cache

Installed versions at `<root>/<name>/<version>`.

* `pub struct Cache { pub root: PathBuf }`. `Debug`, `Clone`, `#[non_exhaustive]`.
* `Cache::new(root: impl Into<PathBuf>) -> Cache`
* `path(&self, name: &str, version: &str) -> PathBuf`
* `holds(&self, name: &str, version: &str) -> bool`
* `versions(&self, name: &str) -> Vec<String>`: oldest install first.
* `install(&self, store: &dyn Store, name: &str, package: &str, version: &str, keep: Option<usize>) -> Result<Installed, InstallError>`: installs `package` at `version` from `store` as `name`. A held version returns with `held: true` and is not fetched. Otherwise the store fills a staging directory, the manifest is verified, the directory is renamed into place and `keep` sweeps. `Mismatch` when the manifest names another version.
* `sweep(&self, name: &str, keep: usize, hold: &[String]) -> Result<Vec<String>, InstallError>`: removes versions past the `keep` most recent, never one in `hold`. Returns what it removed.
* `sweep_staging(&self) -> Result<usize, InstallError>`: removes every staging directory. Only safe when nothing else is installing.
* `install`, `sweep` and `sweep_staging` each hold an exclusive lock on `<root>/.lock`.

### Installed

* `pub struct Installed { pub name: String, pub version: String, pub hash: String, pub path: PathBuf, pub held: bool, pub swept: Vec<String> }`. `Debug`, `Clone`, `#[non_exhaustive]`.
* `name` is the name the cache holds it under. `held` is true when nothing was fetched. `swept` lists the versions the sweep removed.

### store_of

* `store_of(config: &Config) -> Result<Option<Box<dyn Store>>, SitesError>`: `sites.store` as a store. `None` without a `sites.store`.
* An `http://` or `https://` URL is an `HttpStore`. It carries the `Name: Value` header in `FSR_SITES_STORE_HEADER` when that is set. A URL without the `http` feature is `Artifact` naming `store`. A header that is not `Name: Value` is also `Artifact` naming `store`.
* Anything else is a `TarStore` against `config.root`.

### fetch_missing

* `fetch_missing(config: &Config, store: &dyn Store) -> Result<Vec<Installed>, SitesError>`: installs every `name@version` row the cache under `sites.root` lacks, with no sweep. Skips path rows and held versions. Empty without a `sites.root`. Does not check a pinned hash. A failure is `Artifact` naming the row.

## 6. Mounting

A mounted site is a Unified Site: it runs inside the shell's process.

### mount_all

* `mount_all(builder: HostBuilder) -> Result<HostBuilder, SitesError>`: runs `fetch_missing` against `store_of` when the configuration names a store, then `resolve`. Mounts each site with `Loader::mount` on the builder's loader (`Loader::at` when it has none), `load` and `HostBuilder::mount`.

### mount_all_with

* `mount_all_with(builder: HostBuilder, store: &dyn Store) -> Result<HostBuilder, SitesError>`: `mount_all`, fetching from `store`.

### mountable

* `mountable(builder: HostBuilder) -> HostBuilder`: installs `mount_all` as the builder's sites mounter. `Host::reload`, `Host::reload_sites` and `POST /__fsr/sites/reload` then mount again.
* `POST /__fsr/sites/reload` needs feature `reload_route`.

### mountable_with

* `mountable_with(builder: HostBuilder, store: Arc<dyn Store>) -> HostBuilder`: `mountable` over `mount_all_with(store)`.

## 7. Watching

### watch

* `watch(host: Arc<Host>, root: PathBuf, poll: Option<Duration>)`: spawns onto the current tokio runtime. Loads the configuration at `root` once, as the host booted with it. Calls `reload` on every `SIGHUP` (unix).
* With `poll`, also rereads the table every `poll` and calls `reload` when it moved: the `[sites] table` document when there is one, else the configuration at `root`, compared by each row's name, path, version and hash. The table as the call found it is the starting point.

### reload

* `async fn reload(host: &Host, config: &Config) -> Result<Arc<HostReport>, HostError>`: with `[sites] table`, `Host::reload_sites_checked`, which reads the table and the artifacts and rebuilds the shell from what it booted with. Without one the configuration is the table, so `Host::reload_checked`, which reads the shell again too.

### table_of

* `table_of(config: &Config) -> Result<Option<BTreeMap<String, TableRow>>, SitesError>`: the deploy table `[sites] table` names, read from its path or fetched from its URL with the `http` feature and the header `STORE_HEADER_ENV` holds. A URL answering 4xx or 5xx is `Artifact` naming `table`. `None` without one.
* `pub struct TableRow { pub version: String, pub hash: Option<String> }`, `#[non_exhaustive]`: one site. The document is TOML, `[<name>]` with `version` and optionally `hash`.
* `resolve` and `fetch_missing` give a bare `artifact` the row's version and pin it to the row's hash unless the mount sets its own. A bare `artifact` the table names no version for is `SitesError::Artifact`.
* Logs under `fsr::sites`. A refused reload leaves the host unchanged.

### poll_of

* `poll_of(config: &Config) -> Option<Duration>`: `sites.poll`, parsed.

## 8. A Site's Own Process

A site with a `[shell]` row is an Isolated Site: it runs in a process of its own under a shell published as an artifact. `[shell]` takes `artifact`, `hash` as the pin, `root`, `table`, `poll`, `store`, `trust` and `require_signed`. `artifact` is `name@version` under `root`, a path against the project root or a bare name whose version `table` names. `table` is a path or a URL, read like `[sites] table`.

### under_shell

* `under_shell(site_root: &Path) -> Result<HostBuilder, SitesError>`: the shell the site's `[shell]` names with the site mounted under it. A `name@version` the cache under `shell.root` lacks is fetched from `shell.store` first, verified as `Cache::install` verifies. Refuses a directory that is missing, a manifest whose format this build does not read, an artifact of kind `Site` and content that does not match the pin. Building it checks the site against the shell's contract. The shell's sealed values open with the keys in the site's own `config/private_keys` when that directory exists, else with the shell's, and with `C5_SECRETKEY_<NAME>` either way.
* The caller adds the site's natives and services to the builder.

### shell_place

* `shell_place(config: &Config) -> Result<(PathBuf, Option<String>), SitesError>`: where the shell `[shell]` names is, with the hash a table row pins. A `name@version` the cache lacks is fetched from `shell.store` first. Nothing is checked. A site's build reads its shell contract from here when `[site] shell` is absent.

### shell_dir

* `shell_dir(config: &Config) -> Result<PathBuf, SitesError>`: `shell_place`, checked as `under_shell` checks it: a manifest of kind `Shell` in a format this build reads, content matching the pin and signatures that `[shell] trust` and `require_signed` accept.

### reload_shell

* `async fn reload_shell(host: &Host, site_root: &Path) -> Result<Arc<HostReport>, SitesError>`: builds `under_shell` again and swaps it in through `Host::reload_carrying`, so everything the host's builder was given beyond its artifact is installed again and the probes run first. A refused shell leaves the running one serving.

### watch_shell

* `watch_shell(host: Arc<Host>, site_root: PathBuf, poll: Option<Duration>)`: calls `reload_shell` on every `SIGHUP` (unix). With `poll`, rereads the `[shell]` row and its table every `poll` and calls `reload_shell` when either moved. The row and table as the call found them are the starting point.
* Logs under `fsr::sites`.

### shell_table_of

* `shell_table_of(config: &Config) -> Result<Option<BTreeMap<String, TableRow>>, SitesError>`: the table `[shell] table` names. `None` without one.

### shell_poll_of

* `shell_poll_of(config: &Config) -> Option<Duration>`: `shell.poll`, parsed.

### shell_store_of

* `shell_store_of(config: &Config) -> Result<Option<Box<dyn Store>>, SitesError>`: the store `shell.store` names, built like `store_of` builds `[sites] store`, the `STORE_HEADER_ENV` header included.

## 9. Serving

The stock host over an application with no crate of its own, in module `serve`. The crate root's `VERSION` is this crate's version.

### serve::project_root

* `project_root(app: &Path) -> PathBuf`: the directory beside `app` when it holds `config/`, `fsr.common.toml` or `fsr.common.yaml`, else `app`.

### serve::host_of

* `host_of(app: &Path, serve: bool, mounts: &[(String, PathBuf)]) -> Result<(Host, Option<Traces>, Option<LoggingGuard>), ServeError>`: the host over `app` with its `[sites]` table mounted. An application with a `[shell]` row is the host `under_shell` builds.
* `host_granting(app: &Path, serve: bool, mounts: &[(String, PathBuf)], grants: FileGrants) -> Result<(Host, Option<Traces>, Option<LoggingGuard>), ServeError>`: `host_of` with `file` reaching what `grants` holds, the list a desktop window made before the host grants into.
* Refuses a configuration whose `[app] dir` names another directory.
* With `serve`, sets the process's logging from the project's `fibre_logging.yaml`, else warnings and errors to stderr.
* With `serve`, collects traces under `server.dev` or when the configuration exposes or inlines them. Without it, both `Option`s are `None`.

### serve::builder_with_mounts

* `builder_with_mounts(root: &Path, mounts: &[(String, PathBuf)]) -> Result<HostBuilder, ServeError>`: the builder, with `mounts` replacing or adding `[sites]` rows on every reload.

### serve::listen

* `async listen(host: Arc<Host>, root: PathBuf, listen: &str, bound: impl FnOnce(&str) -> io::Result<()>) -> io::Result<()>`: binds `listen`, passes the bound address to `bound`, watches the `[sites]` table under `root` and serves until the process ends. A site with a `[shell]` watches its shell with `watch_shell` and `shell.poll` instead.

### serve::own_listen

* `own_listen(root: &Path) -> Option<String>`: a site with a `[shell]` row listens on its own `server.listen`, not its shell's. `None` for any other application.

### fsr-server

* `fsr-server [<app dir>] [--listen <addr>]`. Feature `server`, which also enables `http` and the host's `auth`, `oidc`, `passkey`, `tera`, `tls`, `grpc`, `graphql`, `http` and `share_cards`.
* `<app dir>` defaults to `app` beside the binary. `--listen` defaults to the configured listen address. `RELEASE_ENV` defaults to `production`.
* `--help` or `-h` prints the usage line.
* Exits with code 2 when `server.dev` is on, on an unknown flag or a second app directory and when the host fails to build or serve.

## 10. Error Handling

### SitesError

`#[non_exhaustive]`.

* `Host(HostError)`: transparent.
* `Artifact { name: String, message: String }`: displays as `sites.<name>: <message>`.
* `Content(ArtifactError)`: transparent.

### InstallError

`#[non_exhaustive]`.

* `Artifact(ArtifactError)`: transparent.
* `Io(PathBuf, std::io::Error)`
* `Held { name: String, version: String, path: PathBuf }`: `<name>@<version> is already installed at <path>`.
* `Absent { store: String, package: String, version: String }`: `<store> holds no <package> at <version>`.
* `Fetch(String, String)`: the URL and the failure.
* `Mismatch { name: String, version: String, package: String, wanted: String }`: the artifact is `name@version` and `package@wanted` was asked for.

### LayoutError

`#[non_exhaustive]`.

* `Escapes(String)`: a destination that is not a plain relative path.
* `Collides(String)`: a destination one configuration file places from two sources.
* `NoConfig`: the configuration was read from no file.
* `Io(PathBuf, std::io::Error)`
* `Layer(String)`: the generated `fsr.bundle.toml` failed to serialize.
* `Disagree(String, String, String)`: a destination two configuration files place from different sources, with both file names.
* `Overlay(String, String)`: an overlay under `config/` that does not load, with the reason.

### ArtifactError

`#[non_exhaustive]`.

* `Io(PathBuf, std::io::Error)`
* `Config(HostError)`: transparent.
* `NotASite(PathBuf)`: the configuration has neither `[site]` nor `[app] name`.
* `PlainSecrets(String)`: `pack` found a secret in plain text. The message names each file and key, never a value.
* `AbsentStatics(String)`: `pack` found a `[[static]]` row whose directory does not exist. The message names each route and path.
* `Signing(String)`: `pack_signed` could not sign.
* `Manifest { path: PathBuf, message: String }`
* `Format(PathBuf, u32)`: a manifest format outside `OLDEST_READABLE` to `FORMAT`. The message names the range.
* `Archive(PathBuf, String)`
* `Layout(LayoutError)`: transparent.
* From `verify`: `Hash { found: String, declared: String }`, `Digest { path: String, found: String, declared: String }`, `Missing { path: String }`, `Extra { path: String }`.

### ServeError

* `pub struct ServeError(pub String)`: why `serve::host_of` or `serve::builder_with_mounts` could not build the host. `Debug`. Displays as the string.
