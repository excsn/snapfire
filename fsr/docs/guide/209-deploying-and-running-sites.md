# 209. Deploying and running sites

The question this chapter answers: how does a team ship a new version of its site on its own schedule and have the shell or the site's own process take it in without a restart?

**For:** platform developers and whoever runs the deployment. [Sites](205-sites.md) covers building a site and the shell that mounts it.

## What a version is

An artifact is a deploy tree: the files the host reads and nothing more, laid out the way chapter 303 describes. The configuration goes under `config/`. The plan, the contracts, the service documents, the message catalogs and every `.tera` template go under `app/`. Every static root goes under `serve/` at the route it answers. The TypeScript in routes and sources, types and a site's own markdown are build inputs and stay out.

The destinations are derived from the configuration rather than copied from the project. So a site whose static root points at a shared build outside its own directory still packs, because the artifact does not record where that directory sat. A hash taken in a working tree is the hash of what a release copied out of it, because laying a tree out again yields the same tree, so a pin made in development holds against the deployed directory.

`fsr sites hash <site>` prints that hash with the parts it covers; `--files` adds every file and digest. A part is a path in the artifact rather than in the project. `fsr sites pin <shell> [<name>]` writes it into the shell's table instead of leaving it to be copied between two files, replacing whatever the mount pinned before and reporting the move. `--layer <name>` writes it into `config/fsr.<name>.toml` instead, created when absent, for a table that is committed unpinned and pinned by the deployment that installs its artifacts; the ladder reads the pin from there. Only a `name@version` artifact is pinned: a mount naming a path is a linked working tree that changes on every build, so a pin there would be stale by the next one. `fsr sites pack <site> --version 1.4.2` writes the artifact as a gzipped tar carrying a manifest of every file with its size and sha256. Packing the same tree twice writes the same bytes, so two builders can be compared. The hash is over that listing rather than over the bytes, so a manifest alone yields it and a pin is checked before anything is downloaded.

## How a site reaches the shell

A `[sites.<name>]` row names its artifact one of two ways and a version gets into the cache one of two ways, which gives three shapes. The portal example mounts a site of each.

| Row | Where the artifact comes from | For |
| --- | --- | --- |
| `artifact = "sites/billing"` | The site's working tree, read in place. Reported as version `path` and never pinned, since it changes on every build. | Developing the shell and its sites together in one repository. |
| `artifact = "billing@1.4.2"`, installed | `<root>/billing/1.4.2`, placed by `fsr sites install` from an archive before the row moves. | An operator who ships each release by hand or from a job. |
| `artifact = "billing@1.4.2"`, fetched | The same directory, filled by the shell from `[sites] store` when the cache lacks the version. | A release pipeline that publishes archives to a registry: moving the row is the deploy. |
| `artifact = "billing"` with `[sites] table` | The version the deploy table names, installed or fetched as above. The table is a file or a URL apart from the shell's configuration. | A deployment where moving a version in the table is the deploy and must not reload the shell's own files. |

In every shape the site is a Unified Site: it runs inside the shell's process. The shell reads the site's plan, runs its loaders and actions and renders its pages under its own root layout. That is how they share one document, session and navigation. A site that needs a backend of its own gets one through `[clients]`, as [Sites](205-sites.md#a-site-owns-its-own-backends) describes. Its pages still render in the shell.

## Deploying a site version

`[sites] root` is a cache: `<root>/<name>/<version>`, which is where `artifact = "billing@1.4.2"` already resolves. `fsr sites install <shell> billing-1.4.2.tar.gz --keep 3` unpacks into a dot-prefixed staging directory beside the destination, verifies every file against the manifest and the listing against the hash and only then renames it into place. A fetch that dies leaves nothing a mount can see; one that arrives wrong leaves the running version serving and names the file that disagreed. `--keep` sweeps older versions and never the one in use, so a rollback is offline. It then writes the hash of what it placed into the mount that names that version, because installing a version is when you mean to ship it; `--no-pin` leaves the table alone and `--layer <name>` writes it into `config/fsr.<name>.toml`. A mount still pointing at the previous version is left as it is, since moving the pointer is a separate decision.

The shell can also fetch a version itself. `[sites] store` names where a version the cache lacks comes from: a directory of `<name>-<version>.tar.gz` archives against the project root or an `http://` or `https://` URL answering `GET <url>/<name>-<version>.tar.gz`. On boot and on every reload the shell fetches each `name@version` row the cache does not hold, stages it, verifies it the way `install` does and renames it into place before mounting anything. A fetch that fails refuses the mount and names the row, so a reload leaves the running version serving.

```toml
[sites]
root = "/srv/sites"
store = "https://artifacts.example.com/sites"

[sites.billing]
artifact = "billing@1.4.2"
hash = "3a098783bbb3ebc5"
```

`FSR_SITES_STORE_HEADER="Authorization: Bearer <token>"` puts a header on every fetch, which keeps the token out of the table. Any server answering those names is a store: nginx over a directory, a bucket, an Artifactory generic repository. A store that needs more than a GET, a registry with its own protocol or a company artifact service, is a type implementing `snapfire_fsr_sites::Store`, one method, `fetch(package, version, into)`. A shell with Rust of its own hands it to `mount_all_with` and `mountable_with`. `fsr serve` has the directory and HTTP stores only.

Then move the row. The shell rereads the table on `SIGHUP` and on the poll, rebuilds all its tables and swaps them; a request in flight finishes on the old ones. A pinned hash refuses bytes the table did not mean. The pin lives in the shell rather than beside the artifact on purpose: a pin stored inside the artifact would be replaced along with the artifact, so only a pin the shell holds can catch a wrong one. `GET /__fsr/sites` lists every mounted site with its version and hash, so a monitor compares the fleet against the table and resends a signal when an instance lags.

`SIGHUP` reloads everything, the shell's own configuration and plan included, which is the wrong operation for a site deploy: one team's signal would ship whatever state the shell's files are in. A sites-only reload reads the artifacts again and rebuilds against the shell as the process booted it, its configuration, plan and contracts held rather than reread, so a half-written shell plan on disk cannot reach the tables. A shell change needs a restart. For an operator who cannot signal a process at all, `POST /__fsr/sites/reload` does the same and answers with the mounted rows or a `409` and the reason when the candidate is refused. A signal gives no such answer.

`fsr sites reload [<shell dir>] --host <url>` posts it, which is the same thing from a laptop on the VPN rather than a shell on the box. `--host` repeats for a fleet and the instances are asked one at a time, stopping at the first refusal: a `409` says what was published is bad, so carrying on would ship it to the rest. `--all` continues anyway, for the case where one instance is already known to be broken. With no `--host` it reads the shell's own `server.listen`, which is the same-machine case.

`fsr sites list <shell dir> --host <url>` compares the table against each instance: every row of the table beside what each instance is actually serving, marked `ok`, `lags` or `absent`, exiting non-zero when any of them disagrees. It does the monitor's job described above as a command. It exists only when the host carries the feature and the application installed a sites mounter.

## Running a site in its own process

A site can also run as an Isolated Site: in a process of its own, built and deployed by its own team, under the shell the shell's team publishes. The shell names its package in `[app] name` and packs like a site does:

```sh
fsr sites pack . --version 1.0.0 --out dist/
```

The archive holds the shell's plan, contracts, configuration and bundle, with its contract at `app/generated/shell.json`. Packing refuses a shell or a site whose configuration holds a secret in plain text and names the file and the key. `[session] key` and a `[secrets.<name>] value` are secrets. Such a value is set from its `C5_` variable where the artifact runs or written as a `.c5encval` value. Only `config/fsr.development.toml` may hold one plain.

The site's process names the shell in a `[shell]` row, kept in the configuration layer of the deployment that runs it this way, so `fsr dev` and the mounted site never read it:

```toml
# config/fsr.standalone.toml, read with APP_ENV=standalone
[shell]
artifact = "portal@1.0.0"
root = "deploy/shells"
```

```sh
APP_ENV=standalone fsr sites install . portal-1.0.0.tar.gz
APP_ENV=standalone C5_SESSION__KEY=... fsr serve app
```

`fsr sites install` puts a shell archive into `[shell] root` and refuses a site archive there, as a shell's cache refuses a shell archive. When the row names that version, install writes its `hash` into the file that holds the row. With `[shell] store` set, the process fetches a version its cache lacks itself, from a directory of archives or an HTTP URL, as `[sites] store` does for a shell. The process serves the shell's pages and the site's on the site's own `server.listen`. Before it serves, it checks the shell is a shell, matches its pin and still has every store key and framework the site was built against. The shell's secrets come from the site process's environment or are sealed into the shell's configuration for a group key every process of the deployment holds (see below).

A site team without the shell's checkout puts the `[shell]` row in `config/fsr.common.toml` and leaves `[site] shell` out. The site's build then compiles against the `app/generated/shell.json` inside the shell version the row names, fetching that version from `[shell] store` when the cache lacks it. The build refuses a shell that fails its pin or its signature. `fsr dev` serves the site under that same installed shell, so it works offline once the build has run. Moving to another shell version is a rebuild, since the site's types and bundle have to match the contract of the shell they run under.

Moving the shell is the same as moving a site. Install the new version, point the row at it and send `SIGHUP`. With `[shell] poll` set, the process notices the move without the signal. A bare `artifact = "portal"` with `[shell] table` takes its version from the table, a path or a URL, like `[sites] table`. The process builds the new shell with the site mounted, runs the site's probes and swaps the tables in place. A request in flight finishes on the old ones and the listener stays open. A shell that is refused leaves the running one serving and the log line names why.

A browser can hold a page the previous version rendered when the swap lands. Every module and stylesheet URL carries a hash of its content. The process keeps serving a hashed file from any version its cache still holds, so that page's modules still load. Its next navigation is a full page load, since the payload's `V` row names a version the open document was not served with. A shell serving sites does the same for each site's earlier versions in `[sites] root`.

## Sealing a shell's secrets

A shell's session key and its clients' credentials travel inside its artifact when they are sealed to a group. The shell's team makes the group's key once and seals each value into the configuration. Building and packing need no key:

```sh
fsr secrets keygen deploy/group.key
head -c 32 /dev/urandom | base64 | fsr secrets seal --to deploy/group.key.pub --key group session.key --into config/fsr.common.toml
fsr sites pack . --version 1.2.0 --out dist/
```

Every process that runs the shell, its own and each site's, holds the group's key and nothing else, in `C5_SECRETKEY_<NAME>` or as `config/private_keys/<name>.txt`. A site's process reads that file from the site's own `config/`:

```sh
C5_SECRETKEY_GROUP="$(base64 < deploy/group.key | tr -d '\n')" fsr serve app
```

A value is sealed with X25519 beside ML-KEM-768, so an archive copied today stays closed to someone who breaks X25519 later. A process without the key refuses to start and names the key it could not open. One group per environment keeps a leaked key to that environment. A site overrides any one value from its own environment, such as `C5_SESSION__KEY`.

## Signing an artifact

A publisher signs what it packs and the receiving side lists the keys it trusts. A shell trusts keys per site and a site's process trusts keys for its shell.

```sh
fsr sites keygen publisher.key
fsr sites pack . --version 2.0.0 --sign publisher.key
```

`keygen` writes the private key readable by its owner only. It prints the key's fingerprint, `sha256:<hex>`, which is what a receiving side trusts. Every signature carries its full public key, so the receiver needs only the fingerprint. A signature is an Ed25519 signature and an ML-DSA-65 signature (FIPS 204) together and is accepted only when both verify, so it stays sound if either algorithm is broken, by a quantum computer or otherwise. Keep the private key where the build signs, such as a CI secret. The signature covers the artifact's kind, name, version and content hash, so one signature covers every file and cannot vouch for another version.

```toml
[sites]
root = "deploy/sites"
require_signed = true

[sites.billing]
artifact = "billing@2.0.0"
trust = ["sha256:661f136f9cb2f653e2e6569a0e101e6d7fea098c115e18bc19ad8332331ab073"]
```

A site's process puts `trust` and `require_signed` on its `[shell]` row. `fsr sites install` checks the archive before it unpacks anything. The host checks again whenever it resolves the artifact, at boot and on every reload or swap. With `require_signed` an unsigned artifact or one signed by a key not in `trust` is refused, naming the package, the version and the key's fingerprint. Without it an unsigned artifact is allowed. A signature that does not match its content is always refused. A refused reload leaves the running version serving.

## Checking a site before it swaps in

Every boot check runs on a reload, but none of them runs a loader, so a release whose loader fails on every request passed the swap and failed per request. A reload a deploy drives now renders the candidate first. The shell does part of it unasked: every source it can warm is loaded and every route that reads nothing of the request is rendered, a pattern with a parameter once per set its `paths` export returns. A backend that is down, a timeout or a crash refuses the candidate; a page that answers `not_found` or `unauthorized` to an anonymous visitor is answering and passes.

A route that reads the request cannot be rendered without a request. So the site names the ones that matter in its own configuration, since the team that owns the routes knows which. The artifact carries the list to every shell that mounts it:

```toml
[site]
name = "billing"
at = "/billing"
probe = ["/billing/", "/billing/invoice/1", { path = "/billing/overdue", as = "probe" }]
```

A string is a path rendered anonymously. A table adds `as`, a subject the shell signs a throwaway session in as, with no claims and no password, so a guarded page is probed as a signed-in visitor. A probe someone named must answer the page it asked for: any failure refuses the reload and the refusal names the site and the path. Middleware does not run under a probe, so the guard that would redirect an anonymous visitor to the login page is not what is being tested; the page is.

A shell with Rust of its own adds checks of its own with `HostBuilder::reload_check`: a `ReloadCheck` gets the candidate, renders paths through it anonymously or as a subject, reads its report and answers `Ok` or the reason. The portal registers one that renders `/` and refuses a candidate whose directory lists no teams, which is the shell checking itself, since its own routes are probed the same way as a site's.

`POST /__fsr/sites/reload` answers a refused candidate with `409` and the probe's reason, so `fsr sites reload` prints which site's which route broke and stops at that instance while the version it was serving keeps serving. `SIGHUP` and the poll, which are what a moved row goes through, log the same reason and `fsr sites list --host` shows the instance lagging behind the table. The dev loop's reload is not probed: a developer wants the broken page on screen with its error, not a refusal.

## Protecting the administrative routes

`/__fsr/` is the host's administrative surface and the framework does not guard it. `fsr sites list --host` and `fsr sites reload` forward credentials with `--header "Name: Value"`, which repeats. `$FSR_SITES_HEADER` carries one that should stay out of shell history. They create no credentials of their own, because the host has nothing to authenticate against; the header is for whatever sits in front of the host. `GET /__fsr/sites` reports every mounted site with its version and hash and the reload route changes what the process serves. Neither authenticates, so restricting them is the deployment's job at whatever sits in front of the host and a host published straight to the internet with no proxy exposes both. Deny the prefix and allow it only from the network the operators are on; 404 is the better answer than 403, since it does not confirm the surface is there.

```nginx
location ^~ /__fsr/ {
  allow 10.0.0.0/8;
  deny all;
  proxy_pass http://127.0.0.1:8080;
}
```

`^~` matters in nginx: a plain `location /__fsr/` loses to any regex location and has to win against the catch-all that proxies everything else. Apache wants a `<LocationMatch "^/__fsr/">` with `Require ip`, placed before the `ProxyPass` for `/` since the first match wins. Caddy wants a `handle` on `path /__fsr/*` that responds 404 to anything outside the range. HAProxy wants `acl fsr_path path_beg /__fsr/` with an `http-request deny deny_status 404`. Envoy wants the prefix on its own route with a `direct_response` or an RBAC filter with a `url_path` permission. Traefik wants an `ipAllowList` middleware on a ``PathPrefix(`/__fsr/`)`` router declared before the catch-all. Kubernetes ingress-nginx takes the nginx block through a `server-snippet` annotation or a separate ingress for the prefix with `whitelist-source-range`.

A proxy rule does not cover a host reached around the proxy or a neighbour on the same network. A host bound to `0.0.0.0` is reachable around the proxy, so bind it to loopback or to the interface the proxy is on. A sidecar or another pod on the same network is neither the public internet nor an operator, so the allow list is what keeps it out, not the deny.

## The lab

Build and run `portal_react_ts` as its README says and sign in as `alice`. Pack status as `1.1.0` into the store and move `[sites.status] artifact` to `status@1.1.0`: within the poll the portal fetches it and `/__fsr/sites` reports the new version. Ship a broken billing: copy `sites/billing` aside, make its `ledger.mock.json` fail `listInvoices`, pack it as `1.1.0` into the store and move the row. The poll fetches it, the warm pass of billing's loader fails with the ledger's message, the log says so and `1.0.0` keeps serving; `fsr sites list --host` shows the instance lagging on purpose. Fix the mock, pack `1.1.1` and the next poll swaps it in. Then click Reports and open a report: its rows stream in under the portal's header, read from a metrics client the site declares and the portal does not.
