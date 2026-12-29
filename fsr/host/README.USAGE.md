# Usage Guide: snapfire_fsr_host

How to write `config/fsr.common.toml`, what the host infers so the file stays short, how to override a setting per deployment, start the host, serve it with hyper, axum or actix, take a name back in Rust and test an application without its backend.

## Table of Contents

* [Core Concepts](#core-concepts)
* [Quick Start](#quick-start)
* [Laying Out the Project](#laying-out-the-project)
* [Writing config/fsr.common.toml](#writing-configapptoml)
* [What the Host Infers](#what-the-host-infers)
* [Overriding per Deployment](#overriding-per-deployment)
* [Serving with hyper](#serving-with-hyper)
* [Mounting in axum](#mounting-in-axum)
* [Pushing to an Open Page](#pushing-to-an-open-page)
* [Taking What a Page Sends](#taking-what-a-page-sends)
* [Serving with actix](#serving-with-actix)
* [Terminating TLS](#terminating-tls)
* [Adding a Route in Rust](#adding-a-route-in-rust)
* [Adding a Handler in Rust](#adding-a-handler-in-rust)
* [Posting a Form to an Action](#posting-a-form-to-an-action)
* [Answering a Fragment](#answering-a-fragment)
* [Middleware in Rust](#middleware-in-rust)
* [Prerendering the Routes That Never Change](#prerendering-the-routes-that-never-change)
* [Warming the Loads a Route Cannot Prerender](#warming-the-loads-a-route-cannot-prerender)
* [Compiling Loaders into the Binary](#compiling-loaders-into-the-binary)
* [Rendering a Template Route](#rendering-a-template-route)
* [Serving Files Under Their Own Names](#serving-files-under-their-own-names)
* [Serving robots.txt and a Sitemap](#serving-robotstxt-and-a-sitemap)
* [Installing the Application and Reading It Offline](#installing-the-application-and-reading-it-offline)
* [Serving Images and Fonts](#serving-images-and-fonts)
* [Drawing Card Images](#drawing-card-images)
* [Serving Locales](#serving-locales)
* [Signing In on the Host](#signing-in-on-the-host)
* [Keeping Sessions in a Service](#keeping-sessions-in-a-service)
* [Extending a Session](#extending-a-session)
* [Rotating the Session Key](#rotating-the-session-key)
* [Caching Rendered Segments](#caching-rendered-segments)
* [Caching Service Answers](#caching-service-answers)
* [Reloading the Application in Place](#reloading-the-application-in-place)
* [Serving a Site](#serving-a-site)
* [Mounting Sites](#mounting-sites)
* [Refreshing the Browser in Development](#refreshing-the-browser-in-development)
* [Registering a Native Pair](#registering-a-native-pair)
* [Offering Native Methods to AI Clients](#offering-native-methods-to-ai-clients)
* [Serving a Service from Rust](#serving-a-service-from-rust)
* [Taking a Name Back](#taking-a-name-back)
* [Replacing the Shell](#replacing-the-shell)
* [Testing Over a Mock Transport](#testing-over-a-mock-transport)
* [Running Without a Backend](#running-without-a-backend)
* [Watching What a Request Did](#watching-what-a-request-did)
* [Showing a Page Its Own Trace](#showing-a-page-its-own-trace)
* [Reading the Report](#reading-the-report)
* [Error Handling](#error-handling)

## Core Concepts

* **Project root** is the directory holding `config/`; `Host::from` takes it, a `config/` directory or one file.
* **App directory** is `[app] dir` under the project root, `app` by default; every path in the configuration and everything inferred resolves against it.
* **Config directory** is `config/`. The host loads a fixed ladder out of it through c5store, `fsr.common.toml` first and the deployment overlays after it, later files overriding earlier ones, then `C5_` environment variables over all of them. A file the ladder does not name is not read.
* **Deployment** is three environment variables: `RELEASE_ENV` (default `development`), `APP_ENV` (default `local`) and `APP_REGION` (unset by default). Each names an overlay file.
* **Loader** is how an artifact is read: the path, the deployment, extra files and how a `.c5encval` secret decrypts. `Host::from` takes one in place of a path and keeps it, so `reload` reads the same way.
* **Artifact** is what was read: the configuration, the plan and the contracts. A `Mount` carries one and `Host::from_artifact` builds over one made in memory.
* **Plan file** is `generated/plan.sexp`, written by `fsr build`, with routes and lowered bodies.
* **Contracts** are `generated/contracts/*.json`, the same build's output, one file per client document plus `schemas.json`; the host merges them at boot, refusing a type or service two files define, then checks a lowered action's input against the result.
* **Client** is a `[clients.<name>]` entry: a document and a base URL, imported into one service registry with a transport per client, HTTP for an OpenAPI document, gRPC for a `.proto` and a GraphQL post to `base_url` for a `.graphql`.
* **Shell** is the evaluator for the document module every route's root node names, `shell#document` by default; the stock one emits the doctype, the head and the mount point.
* **Head** is what the stock shell puts in `<head>`: the title, a `<link>` per stylesheet, the inlined import map and the entry module from `[document]`.
* **Static root** is a `[[static]]` entry, a route prefix served from a directory by `tower-http`'s `ServeDir`, checked before any route. A root at `/` answers only a path that names a file in it and lets every other path through to the routes.
* **Route declaration** is a `[[route]]` entry, a pattern the application registers with `.route`, written down so the configuration says the deployment answers it; the report names one nothing registered.
* **Session** is opened from the cookie on every request and persisted into the response when it changed, through `snapfire_fsr_session`. A response that saved a written session also sets `sf_state`, a cookie the page reads, with a fresh generation, as does signing out; the client's router cache holds a payload only under the generation it was fetched in, so a form another library posted or a write from another tab invalidates it the same as the client's own `action` does.
* **Edge** is `Host::handle`: one `http::Request<Bytes>` in, one streaming `http::Response` out, covering static roots, `/_sf/action/<id>` and pages in either mode.
* **Service** is `Host::service`, the same edge as a `tower::Service`, so any tower stack drives it.

## Quick Start

```rust
use std::sync::Arc;
use snapfire_fsr_host::Host;

#[tokio::main]
async fn main() -> std::io::Result<()> {
  let host = Host::from_cwd().and_then(|b| b.build()).map_err(std::io::Error::other)?;
  print!("{}", host.report());
  let listen = host.listen().to_owned();
  Arc::new(host).serve(&listen).await
}
```

## Laying Out the Project

```
shopping/
  config/
    fsr.common.toml        # deployment facts
    fsr.local.toml         # the APP_ENV overlay, loaded after fsr.common.toml
  app/                     # routes, schemas, clients, generated/, dist/, vendor/
  src/main.rs              # optional: the backend, a Rust route, an override
```

## Writing config/fsr.common.toml

Only what cannot be inferred: where to listen, how to sign sessions, where each service lives.

```toml
[server]
listen = "127.0.0.1:8080"
prerender = "dist/prerender"      # optional: where rendered-once routes live
dev = false                       # optional: live refresh; absent, on unless RELEASE_ENV is set to something else than development
max_body = 1048576                # optional: bytes a request body may carry; a larger one is 413
max_upload = 0                    # optional: bytes one uploaded part may carry, 0 for no cap beyond max_body
http2 = false                     # optional: negotiate h2c beside http/1.1; without tls a browser needs a proxy in front
shutdown_grace = 20               # optional: seconds to finish in-flight requests after SIGTERM or SIGINT
trusted_origins = []              # optional: other origins a write may come from, a payment provider posting back
health = "/health"                # optional: liveness probe path, "" for none; /healthz for a Kubernetes convention
ready = "/ready"                  # optional: readiness probe path, 503 once a shutdown begins, "" for none

[server.tls]                      # optional, and needs the host's `tls` feature; absent, the listener is plain TCP
dir = "/etc/ssl/app"              # optional: cert and key are read under it
cert = "cert.pem"                 # the chain, leaf first
key = "key.pem"                   # PKCS#8, PKCS#1 or SEC1
alpn = ["h2", "http/1.1"]         # optional: defaults to this when http2 is on, ["http/1.1"] when it is not
reload = "hup"                    # optional: hup, usr1, usr2 or none

[document]
title = "Shopping"
empty_icon = true                 # default: an app with no icons/ links an empty icon, false turns it off

[dirs]                            # optional: where each kind of asset lives under the app directory
styles = "styles"
fonts = "fonts"
images = "images"
icons = "icons"
public = "public"                 # served at / under the names the files have

[images]                          # optional: the variants every imported image is built with
widths = [640, 960, 1280, 1920, 2560]
formats = ["avif", "webp"]
quality = { avif = 60, webp = 80 }
rewrite = true                    # an <img> of an imported asset is lowered as a Picture
strip = true                      # the served original loses its metadata but its orientation, profile and credit
# base = "https://cdn.example.com"            # prefixed onto every image URL at build time
# origins = ["https://img.example.com"]       # other origins a page shows images from: img-src and card images
# [images.sources.cms]                        # a string src goes through a template
# template = "https://img.example.com/{src}?w={width}&auto=format"

[assets]                          # optional: where the app's own art is served from when the build does not place it
# origin = "https://cdn.example.com"         # ctx.config.assetOrigin, img-src and card images

[fonts.sans]                      # optional: a family under the fonts directory, served with a sized fallback
family = "Inter"
fallback = "Arial"
# scripts = ["Han", "Hiragana"]   # the scripts a generated card image draws with these faces first

[session]
key = "a signing key"             # absent, a development host makes one at boot and any other refuses to start
previous_keys = []                # keys that still verify a cookie signed before `key` replaced them
ttl = "8h"                        # 30s, 15m, 8h, 2d or seconds
csrf = "origin"                   # origin: every write checked by where it came from; identified or always add a token
csrf_scheme = "single_use"        # or "session" (one token per session) or "derived" (an hmac of the id)
csrf_outstanding = 8              # single_use: how many minted tokens stay valid at once, one per open form
store = "memory"                  # or "cookie" (sealed into the cookie) or "service", with client naming the [clients] entry that holds sessions

[cache]                           # optional: the render memo, nothing is cached without it
capacity = 1000                   # entries, the default
ttl = "1m"                        # the default

[store]                           # optional: which parallel slot wins a store key two of them seed
slot_order = ["modal", "content"] # later wins; `content` is the page; unlisted slots lose to listed ones and stand in name order

[cache.data]                      # optional: answer cached methods from memory
enabled = true                    # turns it on; an empty [cache.data] is refused
capacity = 500                    # entries per policy; cache.capacity when absent

[locales]                         # optional: without it every request is `en`
supported = ["en-US", "fr-FR"]
default = "en-US"                 # served unprefixed; the first supported one when absent
remember = true                   # write the cookie when a prefix chose the locale
unlisted = "fallback"             # the default: a locale outside `supported` formats in the default; "error" refuses it
dictionaries = false              # the default; true keeps the word dictionaries of Intl.Segmenter in the locale data
formats = ["de"]                  # optional: locales formatted in beside `supported`, which serve no pages

[auth]                            # optional: without it there is no login and no /auth/ route
provider = "file"                 # the accounts in config/auth.toml; "service" asks a client; "oidc" an issuer; "passkey" passkeys; or several as [[auth.methods]]
login = "/login"                  # the application's login page, the default

[typecheck]                       # optional: read by fsr, not by the host
version = "7.0.2"                 # the TypeScript a build checks with; fsr records the one it resolved
enabled = true                    # the default; false builds without checking types

[vendor]                          # optional: read by fsr, not by the host
hosts = ["https://esm.sh"]        # the default; hosts answering the esm.sh API that fsr add fetches from, in order
registry = "https://npm.acme.internal"  # optional: the npm registry declarations, published packages and compilers come from
token_env = "ACME_NPM_TOKEN"      # optional: the variable holding its token; else ~/.config/snapfire/credentials.toml

[build]                           # optional: read by fsr, not by the host
strict = false                    # the default; true refuses a component that renders in the browser alone
target = "es2022"                 # the default; the target every generated tsconfig carries, es2017 or later or esnext
lib = ["es2023", "dom"]           # optional: the tsconfig lib; left to the target when absent
before = ["contents"]             # optional: Cargo projects fsr build and fsr dev run in order ahead of the app build
after = ["generate"]              # optional: Cargo projects fsr build and fsr dev run in order once the app is built

[time]                            # optional
zones = "compiled"                # the default; "system" reads the host's zoneinfo, which takes the tz_system feature

[regex]                           # optional: the budget of one search by the regex_hybrid backtracker, which runs patterns with backreferences
step_factor = 64                  # the default; steps per instruction of the pattern per unit of the subject
step_ceiling = 100000000          # the default; the most steps one search takes whatever the subject's length
stack_bytes = 67108864            # the default, 64 MiB; the most bytes of backtracking frames one search holds

[trace]                           # optional: without it no client reads a trace outside dev
expose = ["/", "/{*rest}"]        # route patterns whose requests a page may read its own trace of; these two cover every path
report = ["/{*rest}"]             # route patterns whose pages name their trace id in <meta name="sf-trace">, for a client report; it reads nothing back
inline = ["/"]                    # route patterns whose pages end with their own trace in <script id="sf-trace">, answered private

[media]                           # optional
embed_stills = "provider"         # the default: an <Embed>'s still loads from the provider; "local" fetches it at build

[crawl]                           # optional: needs document.origin, see Serving robots.txt and a Sitemap
robots = "/robots.txt"            # served here; no key, no robots.txt
sitemap = "/sitemap.xml"          # served here; no key, no sitemap
disallow = ["/drafts/"]           # beside /__fsr/, /_sf/ and /auth/ when [auth] is set

[desktop]                         # optional: read by an fsr built with its desktop feature, none of it by the host
name = "Storefront"               # leads the window's title, before the page's; the project directory's name without it
serve = "loopback"                # the default; "scheme" answers app://localhost in process, where nothing streams
cookies = "memory"                # the default; "disk" keeps a scheme window's cookies in the application's data directory
identifier = "com.example.shop"   # fsr package: the bundle identifier, required to package
icon = "icon.png"                 # fsr package: .png or .icns, relative to the project root
version = "1.2.0"                 # fsr package: the app's version; the crate's without it
minimum_macos = "13.0"            # fsr package: the oldest macOS it runs on; 12.0 without it
credits = "credits.html"          # fsr package: .html or .rtf the About panel shows, relative to the project root
sandbox = false                   # fsr package: true signs the app for the App Sandbox, which the Mac App Store requires
shortcuts = false                 # fsr package: true makes the #[tool] tools Shortcuts actions; needs minimum_macos 13.0

[[desktop.documents]]             # fsr package: a kind of file Finder opens with the app
name = "Receipt"
extensions = ["pdf"]
role = "viewer"                   # the default; or "editor"

[tools]                           # optional: the #[tool] native methods over HTTP and what an MCP client is told
http = false                      # the default; true answers MCP at /__fsr/mcp
token = "..."                     # the bearer token /__fsr/mcp requires; required with http
name = "Storefront"               # serverInfo.name; [desktop] name without it
instructions = "Looks up orders." # what a client is told the tools are for
guide = "README.USAGE.md"         # the usage guide the guide tool answers by chapter, relative to the project directory

[mdx]                             # optional: read by an fsr built with its mdx features, none of it by the host
frontmatter = false               # the default; true takes YAML or TOML frontmatter as export const meta

[public]                          # optional: the deployment's own values, read by a body as ctx.config.<key>
analytics_id = ""                 # a scalar under an identifier; an overlay sets the deployment's own

[clients.shopping]
base_url = "http://127.0.0.1:8081"
bearer = true                     # send custody's access_token as a bearer; a string names another key
user_agent = "shop-web"           # optional: snapfire_fsr_service/<version> when absent
timeout = "5s"                    # optional: 30s when absent

[clients.inventory]
transport = "mock"                # answer from clients/inventory.mock.json and reach nothing
responses = "clients/inventory.mock.json"   # the default; relative to the app directory

[site]                            # optional: this application is a site, see Serving a Site
name = "billing"                  # prefixes every id the build emits, billing:
at = "/billing"                   # every route and link sits under it

[sites]                           # optional: this application mounts sites, see Mounting Sites
root = "/srv/sites"               # where name@version artifacts resolve
poll = "30s"                      # reread the table this often; absent, only on SIGHUP
store = "https://artifacts.example.com/sites"  # optional: a URL or a directory of archives a missing version is fetched from

[sites.billing]
artifact = "billing@1.4.2"        # <root>/billing/1.4.2, or a path against the project root
hash = "3a098783bbb3ebc5"         # optional: refuse an artifact whose content hash differs
allow_engine = false              # refuse an artifact with engine-owned rows, the default
```

A key the host does not know inside a section it owns is an error naming the key. A section it does not own is left where it is and listed on the report's `ignored` row: an application that shares `config/` between its own store and the host's puts its keys on the same rungs. The host reads only the sections it names.

## What the Host Infers

From the app directory, each reported at boot under `inferred`:

| Setting | Inferred from |
| --- | --- |
| the bundle's static route | `dist/.snapfire-build.json`'s `publicPath`, serving `dist` there |
| `document.entry` | the same file's `src/main.js` entry under that path |
| `document.import_map` | `importmap.json` in the app directory |
| a `/static/js/vendor` root | `vendor/` in the app directory, under the site's prefix when `[site]` is set |
| `<link rel="icon" href="data:,">` in the head | no icon under `icons/`, unless `document.empty_icon = false`; dropped when a route's `meta` names an icon |
| `/favicon.ico` | `favicon.ico` under `icons/`, answered as `/static/icons/favicon.ico` with the same cache header, so an answer with no head, a plain 404 or a payload opened in a tab, does not log a second 404; with no such file, `204 No Content` under the static cache header, which a browser takes as no icon and does not log |
| a `/static/js/vendor` root for a site running alone | the shell's `app/vendor/`, beside the `generated/shell.json` that `[site] shell` names |
| a `/static/css` root and `document.styles` | the `styles` directory `[dirs]` names, `styles/` by default, every `.css` in it linked from the head in name order: the copy the bundle compiled when the build facts list one, so it is minified outside development and its `url()`s are the asset map's, else the file in the directory |
| the image policy, the font CSS and the preloads in the head | `generated/assets.json`, which `fsr build` writes from the images the components import and the fonts directory |
| the component stylesheets in `document.styles` | the build facts' `styles`, the sheets a compiler plugin wrote beside its components, linked after the document's own; a sheet the plan names under a route's layout or page is linked on that route's documents instead |
| the named theme sheets in `document.styles` | every `.css` the build facts list under the styles directory's `themes/`, which `fsr build` writes for the named themes, linked after the directory's own sheets in name order |
| `clients.<name>.document` | `clients/<name>.openapi.json`; `clients/<name>.proto` or `clients/<name>.graphql` when only that exists |

The build facts are read from `dist/` or, failing that, from whichever directory a `[[static]]` root already points at, since an application that writes its own root for the browser tree keeps the bundle elsewhere: a project rendering through Tera has `js/dist`, whose component stylesheets would otherwise never reach the head. The report names the directory it read.

Anything written in the file wins over the inference. `[[static]]` entries add roots the conventions do not cover, with `dir` relative to the app directory.

A `styles` list written in `[document]` is linked as written, with the component stylesheets of the build facts added after it. `fsr build` compiles a stylesheet the list links under the bundle's route and fails when the application has no such file:

```toml
[document]
styles = ["/static/css/site.css", "/static/js/app/src/ui/wall.css"]   # the build compiles app/src/ui/wall.css
```

With no build facts in either place the host still boots and serves no bundle. The report is where to see it. A host that found the facts has these rows and one that did not has none of them:

```
static    /static/js/app         /srv/shop/app/dist
inferred  static /static/js/app from dist/.snapfire-build.json
          document.entry from dist/.snapfire-build.json
```

Without them no entry script is linked and every URL under `/static/js/app` is a 404. A link the configuration writes itself still goes out and fails: a stylesheet in `[document] styles` or a font under `[fonts] base`. The browser console reports the font as a CORS error, since the 404 carries no `Access-Control-Allow-Origin`. `fsr build` and `fsr dev` both write the file.

A root that holds a single-page application names the file that answers the paths it routes itself:

```toml
[[static]]
route = "/play"
dir = "play"
fallback = "index.html"
```

A GET or HEAD for `/play/map` or `/play/quests/3` names no file under `play/`, so the host answers `play/index.html` with a 200. A path whose last segment has an extension, such as `/play/main.dart.js`, still answers 404 when the file is missing. So does `/playground`, which is not under the route. Any other method or status is answered as before. A root at `/` takes no `fallback` and boot refuses one. `fsr bundle` carries the key into the deploy tree.

`/static/js/fsr` is not inferred from anything and needs no entry. The host carries `@snapfire/fsr/client` in its own binary and answers the prefix from there, so the client a page loads is the version of the host serving it and an application vendors no copy. The boot report names it on a `client` row rather than a `static` one. The import map the document carries gains an entry for each client module the application's bundle imports and its map does not name, `@snapfire/fsr/client`, `@snapfire/fsr/client/<module>`, `@snapfire/fsr` and `@snapfire/fsr/desktop`, so an application's map lists only its own packages. The bundle's imports are the `externals` of its `.snapfire-build.json`, a mounted site's included; a host with no such file adds every entry. `fsr bundle` writes the same modules under `serve/static/js/fsr`, for a deployment whose web server answers `serve/` before a request reaches the host. A `[[static]]` root on that route takes the prefix back and the host serves nothing there, which is how an application ships a client of its own.

The binary holds two builds of those modules and `document.client` says which one the prefix answers with: `auto`, the default, is the minified build unless `server.dev` is on and `readable` or `minified` say so outright. The minified modules are about a third smaller and import their siblings as `./boot.min.js`, so those names are answered too and the graph a page loads follows its entry point. The `client` row names the build. Building `snapfire_fsr_host` with `default-features = false` drops the readable set, about 215 KiB, so every name answers minified.

The application's own bundle follows the same rule when `fsr build` minified it, which it does unless the configuration writes `server.dev = true`. A host outside development then names each module and component stylesheet of the bundle by its twin: the entry script, the preloads, an import map entry pointing into the bundle and a mounted site's entry and stylesheets become `main.min.js`, `islands.min.js` and `Card.vue.min.css`. A development host keeps the plain names, as does a bundle built without minifying.

`[document.csp]` is the `Content-Security-Policy` every document carries, written as directives and their sources:

```toml
[document.csp]
default-src = ["'self'"]
script-src = ["'self'", "https://www.googletagmanager.com"]
object-src = ["'none'"]
```

The host merges in what only it knows. The inline import map's hash goes into `script-src`, because an import map has to be inline and the merged one matches no file on disk. Each live HTML response under a policy that restricts scripts gets a fresh nonce in `script-src`, which the development refresh script carries, since that script holds the bundle id it was rendered against and has no stable hash. The capture script every document carries goes into `script-src` by hash. So do the scripts that fill streamed segments: each resolution's data rides in an inert JSON block, so the executable text is the fill script and `__sfFill(n)` for each slot a route can stream. The hash of each `<style>` a lowered component writes with literal content goes into `style-src`, a web component's shadow template among them. A browser ignores `'unsafe-inline'` beside a hash or a nonce, so none of these goes into a directive that already allows `'unsafe-inline'`. Nothing in the policy has to name any of these. A development host enforces the same policy a production one does.

A policy that restricts styles, through `style-src` or `default-src`, gets `style-src-attr 'unsafe-inline'` unless it declares `style-src-attr` itself. A lowered component's `style={{ width }}` is printed as a `style` attribute, which has no hash a policy written at boot can name, and a fragment client navigation swaps in is checked against the first document's policy. The directive admits attributes only: `<style>` elements and every script stay as the policy wrote them. A policy that wants attributes blocked declares `style-src-attr = ["'none'"]` and gives up server-rendered inline styles.

`[document.csp_report_only]` is the same shape sent as `Content-Security-Policy-Report-Only`, which a browser reports against and never enforces. Both may be set at once. On a page carrying third-party scripts, put the policy there first and enforce it once you know what it would have blocked: an ad tag injects scripts from origins no allowlist can name ahead of time.

One trap that `fsr doctor` reports and `fsr build` and `fsr dev` print on a `csp` row of their report. `'strict-dynamic'` makes the browser ignore `'self'` and every host in that directive, which leaves the entry module, a `<script src>` in the markup carrying no hash or nonce, with nothing to allow it.

Absent, the host sends no policy and whatever sits in front of it owns the header. `fsr new` writes a starting policy into `[document.csp_report_only]`: `default-src`, `script-src` and `frame-ancestors` at `'self'`, `base-uri` and `object-src` at `'none'`. A new application is reported against from its first `fsr dev` and nothing is blocked. Renaming the table to `[document.csp]` enforces it.

Under `dev` the refresh script also lists every violation the page meets in a panel at its top right: whether it was blocked or only reported, what was refused under which directive, where it came from and the change that would admit it, named as a key under `[document.csp]` or `[document.csp_report_only]`. For a directive the policy does not declare, the suggestion carries over `default-src`'s sources, since declaring a directive replaces `default-src` for it. A violation from a browser extension is counted rather than listed. Clicking the panel hides it until the next violation. A payload and a fragment carry none, the first being data for a page that already has one and the second being written into one.

`document.module_preload` puts a `<link rel="modulepreload">` in the head for every module the page fetches before the first island can mount: the entry's own static imports, whatever the import map resolves for each bare specifier the bundle declares and whatever the client reaches from those. It is off by default. A module an island pulls in with `import()` is left out, since which islands a document holds is not known until it renders. A mounted site adds links for its own bundle beside its entry script, minus whatever the shell already covers.

Outside `dev` the host names every module and stylesheet of the bundle by its content: the first eight hex digits of its SHA-256 go before the extension. The entry tag, the stylesheet links, the preload links and the import map all carry those names. The import map also gains a row from each module's own URL to its hashed one, so a relative import between modules resolves to the hashed name too. A hashed name is served `immutable`; the plain name answers `no-cache` whatever `static_max_age` says. A browser that kept a module from the last deploy never runs it under the new HTML. The embedded client under `/static/js/fsr` is named the same way, by the build the page loads (`index.min.d5e87cbc.js` for `index.min.js`), so a new binary changes every client URL; a hash this binary does not have is a 404.

```html
<script type="importmap">{"imports":{"react":"/static/js/vendor/react/react.bundle.mjs","/static/js/app/src/ui/Name.js":"/static/js/app/src/ui/Name.5320858a.js"}}</script>
<script type="module" src="/static/js/app/src/main.423a06ab.js"></script>
```

## Overriding per Deployment

The files in `config/` load in this order, each `.toml` then `.yaml`, skipping the ones that do not exist:

| File | Named by |
| --- | --- |
| `fsr.common` | always |
| `fsr.<RELEASE_ENV>` | `RELEASE_ENV`, default `development` |
| `fsr.<APP_ENV>` | `APP_ENV`, default `local` |
| `fsr.<APP_REGION>` | `APP_REGION`, no default |
| `fsr.<APP_ENV>-<APP_REGION>` | both |

So `config/fsr.production.toml` is read when `APP_ENV=production` and ignored otherwise; `config/fsr.local.toml` is a developer's machine by default. A file with any other name is never read. Every key is also reachable from the environment with the `C5_` prefix and `__` between levels, each level spelled as the key is in upper case, so `C5_SERVER__STATIC_MAX_AGE` sets `server.static_max_age` and a container sets the listen address without a file:

```sh
APP_ENV=production C5_SERVER__LISTEN=0.0.0.0:80 C5_SESSION__KEY=... ./shop
```

`Host::from` takes a path or a `Loader`, which is the path plus how to read it: the deployment whose ladder applies, extra files and how secrets decrypt. A file the ladder does not name, a path from a flag or a secrets file mounted elsewhere, goes on the end with `extra`; a relative path resolves against the config directory.

```rust
use snapfire_fsr_host::{Host, Loader};

let loader = Loader::at(".").extra("/run/secrets/shop.toml");
let host = Host::from(loader)?.build()?;
```

The report prints which files were read in order and what was inferred. The host keeps the loader, so `reload` reads the same files the same way.

A binary that runs from a macOS app reads the tree `fsr package` placed under `Contents/Resources/fsr`. Inside an app `Loader::packaged_or` reads that tree, in production unless `RELEASE_ENV` says otherwise. Anywhere else it reads the given path:

```rust
let host = Host::from(Loader::packaged_or(env!("CARGO_MANIFEST_DIR")))?.build()?;
```

### A secret in the file

A value that must not sit in the clear is written as a c5store `.c5encval`, a three-element array naming the decryptor, the key and the base64 ciphertext, in any file on the ladder. `c5cli` writes one into a TOML, YAML or JSON file. The host decrypts it while loading, so `session.key` below is the plain string by the time the configuration is read:

```toml
[session]
key = { ".c5encval" = ["ecies_x25519", "app", "iQv4jONnOQvzIXqk...=="] }
```

The key named `app` is `config/private_keys/app.pem`, the file's name less its last extension. A container that mounts no directory sets `C5_SECRETKEY_APP` to the key base64 encoded instead. `ecies_x25519` and `base64` are the decryptors registered. A value that names a key or a decryptor the host does not have decrypts to nothing and the load fails on the section that held it.

A Rust host that wants a different key directory, another decryptor or no environment keys adjusts the options after those defaults are set:

```rust
let loader = Loader::at(".").secrets(|s| {
  s.secret_keys_path = Some("/run/keys".into());
  s.load_secret_keys_from_env = false;
});
```

`fsr serve` reads with the defaults and has no hook, so a project served by it keeps its keys in `config/private_keys` or the environment.

## Serving with hyper

`serve` binds the address and runs HTTP/1 connections on it; `serve_listener` takes a listener you bound, which is how a test picks port zero.

```rust
let host = Arc::new(host);
host.clone().serve("127.0.0.1:8080").await?;

let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
host.serve_listener(listener).await?;
```

## Mounting in axum

The host is a `tower::Service`, so an existing router nests it under a prefix and keeps its own middleware.

```rust
use axum::Router;

let app = Router::new().nest_service("/shop", host.service());
```

The router's server owns the listener, so the host cannot see the shutdown coming. Call `begin_drain` when it does, so `server.ready` answers 503 while the open requests finish:

```rust
let draining = host.clone();
axum::serve(listener, app)
  .with_graceful_shutdown(async move {
    snapfire_fsr_host::shutdown_signal().await;
    draining.begin_drain();
  })
  .await?;
```

## Terminating TLS

Most deployments put a proxy in front and the host never sees a certificate. For the one that has no proxy, the `tls` feature makes the hyper listener terminate: build with it, name the files in `[server.tls]` and ALPN chooses HTTP/2 or HTTP/1.1 for each connection.

```toml
[server]
http2 = true

[server.tls]
dir = "/etc/ssl/app"
cert = "fullchain.pem"
key = "privkey.pem"
reload = "hup"
```

`cert` and `key` default to `cert.pem` and `key.pem`, so a directory laid out that way needs only `dir`. Both are read under `dir` when it is set and against the project root when it is not and an absolute path is taken as written. `alpn` defaults to `["h2", "http/1.1"]` when `server.http2` is on and `["http/1.1"]` when it is not.

A renewal is a signal, not a restart. Whatever writes the files, certbot or anything else, runs `kill -HUP <pid>` afterwards:

```sh
certbot renew --deploy-hook 'kill -HUP $(cat /run/app.pid)'
```

The host re-reads both files and swaps what the next handshake presents. Connections already up keep the certificate they started on and a file that will not read leaves the running certificate in place with the reason logged, so a bad renewal never takes the listener down. `reload = "usr1"`, `"usr2"` or `"none"` when SIGHUP is spoken for; `none` means a new certificate needs a restart, which is also the case on Windows, where there are no signals. `Host::reload_tls` is the same swap for a caller that has its own trigger.

The handshake goes through `fibre_tls`, which agrees the hybrid post-quantum key exchange X25519MLKEM768 with a client that offers it. An older client gets a classical group.

Without the `tls` feature a configured `[server.tls]` is a startup error rather than a plaintext listener. Certificates themselves stay outside: there is no ACME client here and issuing and renewing are the deployment's, the way nginx has always had it.

## Pushing to an Open Page

A page follows the server without polling it. `Host::publish` names a topic, every open stream watching that topic hears it and the browser decides what to do about it.

```rust
let host = Arc::new(host);
let ticking = host.clone();
tokio::spawn(async move {
  let mut ticker = tokio::time::interval(Duration::from_secs(3));
  loop {
    ticker.tick().await;
    ticking.publish("board");
  }
});
```

The endpoint is `GET /_sf/live?topics=a,b`, framework-owned like the action path and on whether or not `dev` is set. It answers with a `text/event-stream`: a comment frame at once so the browser knows the connection stands, then one `data: {"topic":"a"}` per publish of a topic that stream asked for. A topic nobody asked for is skipped and a publish nobody is listening to costs a send into an empty channel.

The browser half is `live(topics)` from `@snapfire/fsr/client`, which by default calls `refresh()`: the route's loaders run again and the page is patched in place. So the server says only that something changed and what changed is answered the ordinary way, by a loader. A page that wants something else passes `onTopic`.

A topic is a string anyone can ask for, so anything private needs a rule:

```rust
builder.topics(|topic, session, identity| match topic.strip_prefix("room/") {
  Some(room) => matches!(session.get("rooms"), Some(Value::Map(open)) if open.contains_key(room)),
  None => identity.is_some(),
})
```

It is asked once per topic as the stream opens, against the session the request's cookie names and one refusal refuses the stream with 403 naming the topic rather than opening it half. Without a rule any topic may be followed by anyone. How a session comes to hold what the rule reads is the application's: `chat_react_ts` records the room in the session from the room's own loader, so opening a room is joining it.

Publishing reaches the streams this process is holding. Behind several replicas each instance reaches its own and the host carries nothing between them. For a topic that must reach every reader, send the topic's name over the messaging the application already runs and have each instance call `publish` when it hears it. `publish` can be called from any task.

## Taking What a Page Sends

`publish` is the server telling a page. The `ws` feature is the other direction: `GET /_sf/socket?topic=a` upgrades, the same topic rule decides who may open it and `HostBuilder::socket` decides what anything sent over it means.

```rust
builder.socket(move |who, on| match on {
  On::Joined | On::Left => Reply::everyone([field.here(&who.topic)]),
  On::Said(row) if row.key == "typing" => Reply::others([field.draft(who, row)]),
  On::Said(_) => Reply::default(),
})
```

The handler is called once when a connection joins, once per row it sends and once when it leaves and what it answers goes out to that topic as store rows: `everyone` includes the sender, `others` is what a typing indicator wants and `Reply::default()` drops it, which is what an unrecognised key deserves. `who.connection` is unique per socket, so two windows of one session are two presences.

A row is `{"key": ..., "value": ...}` going in and `{"rows": [...]}` coming back and the browser half writes each row into the store, so an island reading that key follows without being told. `Host::sockets()` gives the registry: `on(topic)` counts what is open and `push(topic, rows)` sends from outside any connection.

The registry keeps up to 4096 frames for a socket that is not reading them. The next send to a socket holding that many drops it from its topic and closes it with code 1013 and the reason `the page fell behind what was pushed to it`. The handler hears `On::Left` and the browser half opens the topic again. A registry made with another number takes its place:

```rust
builder.sockets(Arc::new(Sockets::holding(64 * 1024)))
```

Nothing durable belongs on this seam. A message worth keeping is an action and the page learns about it through `publish` and a loader; the socket is for what is not worth keeping, which is why `wave_react_ts` uses both at once.

## Serving with actix

With the `actix` feature, `actix::serve` runs the host on its own. `actix::handle` is a handler for an existing `App`'s default service.

```rust
snapfire_fsr_host::actix::serve(host, ("127.0.0.1", 8080)).await?;
```

```rust
App::new().app_data(Data::new(host.clone())).default_service(web::to(snapfire_fsr_host::actix::handle))
```

`actix::serve` turns `server.ready` to 503 on SIGTERM or SIGINT and gives open requests `server.shutdown_grace`. An `HttpServer` of your own handles its own signals, so call `host.begin_drain()` from whatever stops it, before `ServerHandle::stop`.

## Adding a Route in Rust

A route the file system convention does not describe, beside the ones the plan file carries. A pattern the plan already claims is refused unless `route_override` says so. The pattern is declared in `fsr.common.toml`, so a reader of the configuration such as `fsr doctor` knows the deployment answers it before the binary runs; the boot report names a declaration nothing registered, which on the stock host is every one.

```toml
[[route]]
pattern = "/about"
```

```rust
use snapfire_fsr::Plan;

let host = Host::from(".")?
  .route("/about", Plan::of("shell#document").slot("content", Plan::of("src/About.tsx#default")))
  .build()?;
```

A Rust route titles its document the way a loader's `meta` does: `meta` describes the segment whose data source it names once that data has loaded, with the request context in hand, so a title can ask a service. The innermost described segment on the plan wins.

```rust
struct SectionTitle;

impl Metadata for SectionTitle {
  fn describe(&self, ctx: &RequestCtx, data: &Data) -> BoxFuture<'static, Result<Meta, LoadError>> {
    let section = ctx.params.get("section").cloned();
    Box::pin(async move { Ok(Meta::default().title(section.map(|s| format!("{s} - Fleet")))) })
  }
}

let host = Host::from(".")?.meta("layout_loader", Arc::new(SectionTitle)).build()?;
```

`not_found` sets the tree the host renders, with status 404, for a path no route matches; it replaces the one `routes/not-found.tsx` put in the plan file. The page receives the path it is answering as `params.path`.

```rust
let host = Host::from(".")?
  .not_found(Plan::of("shell#document").slot("content", Plan::of("src/Missing.tsx#default")))
  .build()?;
```

## Adding a Handler in Rust

A handler answers a method and a pattern with a value rather than a document, before any page is matched. The plan file carries the ones `route.ts` exports; `handler` adds one in Rust and `handler_override` replaces a lowered one.

```rust
use snapfire_fsr_core::Value;

let host = Host::from(".")?
  .handler("GET", "/api/health", |_ctx, _input| async { Ok(Value::str("ok")) })
  .build()?;

let answer = host.call_handler("GET", "/api/health", session, Value::Null).await?;
```

A handler that answers a file, such as a video for a `<video>` element, returns `HttpResponse::file`. The host reads the file as it sends it and answers a `Range` request with only the bytes asked for, which Safari needs before it plays a video.

```rust
use snapfire_fsr_runtime::HttpResponse;

let host = Host::from(".")?
  .handler("GET", "/media/clip", |_ctx, _input| async { Ok(HttpResponse::file("/footage/clip.mp4", "video/mp4").to_value()) })
  .build()?;
```

## Posting a Form to an Action

The action route takes a form as well as a fetch. A `POST` with a form-encoded body passes the origin check every write passes and, when `session.csrf` asks for a token, carries `_csrf`, which the host verifies against the session before the action runs; the other fields are read against the action's declared input type, since a urlencoded body carries text and nothing else, so a field declared `number` reaches the body as one and a field that will not parse is the same `invalid` failure a JSON body of the wrong shape would be; a success answers 303 to the path the action named with `redirect` or else back to the page that posted, by its `Referer`, with `__fragment` carried over when the action's URL had it; a failure answers the same 303 rather than a JSON body a visitor cannot read: the failure waits on the session and reaches that render as its `action_failure` prop, a map of `kind` and `message`, taken rather than read so a reload does not show it again. A caller naming `application/json` in `Accept`, which the client's `upload` does, is answered the value or the JSON error instead of either redirect, with an action's `redirect` target in `x-sf-redirect`. The token is the `csrf_token` prop a page renders into a hidden input, minted once the session is identified or for every session with `csrf = "always"`, which a form anonymous visitors post needs; that setting establishes the session on the first response that renders the token, so the token verifies on the next. A page that renders none sets no cookie and stays cacheable.

```html
<form method="post" action="/_sf/action/add_server">
  <input name="name">
  <input name="port" type="number">
  <input type="hidden" name="_csrf" value="{{ csrf_token }}">
  <button>add</button>
</form>
```

A field of a type the encoding cannot spell is the one thing to know: `port` above arrives as the number the action declares, an unchecked checkbox posts nothing at all rather than `false`, so declare such a field optional; an empty text input against an optional field is absent rather than an empty string.

A name posted more than once, such as a group of checkboxes that share one, reaches a field the input type declares as a list as every value in order. A single checked box is a list of one. A field declared as text keeps the last value. So does every field of an action that declares no input type.

A failure sent back carries the text fields as they were posted, under `action_failure.fields`, so the page can draw the form again as it was typed. `_csrf` and files are left out. The fields wait on the session with the failure for that one render, which holds a password typed into a failed form there too until the page renders.

An action that succeeds can leave a line for the page the visitor lands on with `notice(message)` from `@snapfire/fsr/host`. It reaches the next render as the `action_notice` prop and is taken the same way, so a reload does not show it again.

The prop is on the one render that follows the action. When that render arrives by client navigation, the navigator also dispatches `sf:notice` on `document` with `detail` `{ message }`, each time. Two identical notices in a row are both heard, though the markup does not change between them.

A route handler takes a form on the same terms: a urlencoded body has its `_csrf` verified the same way and its fields read against the handler's declared input type, since the encoding carries text and nothing else. What comes back is the handler's value as JSON rather than a redirect, because that is what a handler answers.

A payload request may name the encoding it wants with `enc`; `json` is the one that exists and anything else is 406.

## Answering a Fragment

A `GET` of a route with `__fragment` in the query answers one segment of it as markup with nothing around it: the page when the key is bare, the parallel slot it names with `__fragment=loans`, wherever that slot sits on the route. The host renders the whole route, layouts and slots included, waits for every deferred segment rather than streaming a fallback, picks the segment out and writes it with no shell, no segment delimiters and no sidecar. The route's store seed follows the markup as the same inert script a document carries, so whatever swaps the fragment in can hand it to the client's `adopt`. A slot the route does not have is 404 with one line naming it.

```sh
curl 'http://127.0.0.1:8170/?category=Garden&__fragment'
curl 'http://127.0.0.1:8170/tool/3?__fragment=loans'
```

This is what an htmx region asks for: `hx-get="/?category=Garden&__fragment"` swaps the page, `hx-get="?__fragment=loans"` on a timer polls a slot. A form posted with `hx-post="/_sf/action/tool.$id.reserve?__fragment"` is answered with a redirect that carries the same query, so what comes back is the page rendered from the session the action just wrote. `parse_query` drops every `__` key, so no loader and no segment key sees the request as anything but a request for the route. Loaders run as for a document, the render memo answers what it holds and a fragment of a prerendered route is rendered live, since only documents and payloads are written to disk.

## Middleware in Rust

The plan's `middleware.ts` runs before every request; `middleware_override` replaces it with a Rust function of the request context and the request line. It answers an `HttpResponse` value or `Value::Null`, as a lowered one does: `ctx.next` runs the route and answers the route's response, which the function may change and return.

```rust
use snapfire_fsr_runtime::HttpResponse;

let host = Host::from(".")?
  .middleware_override(|ctx, request| async move {
    if let Value::Map(line) = &request {
      if line.get("path") == Some(&Value::str("/old")) {
        let mut moved = HttpResponse::new(307);
        moved.headers.push(("location".into(), "/new".into()));
        return Ok(moved.to_value());
      }
    }
    let next = ctx.next.clone().expect("a middleware's context holds next");
    let mut response = HttpResponse::from_value(&next.call(Value::Null).await?).unwrap().unwrap();
    response.headers.push(("x-frame-options".into(), "DENY".into()));
    Ok(response.to_value())
  })
  .build()?;
```

## Prerendering the Routes That Never Change

A route with no parameter whose every source is lowered and reads nothing of the request renders the same for everyone. The boot report lists it under `prerender`. `prerender` renders each once per locale, anonymously, into the configured directory: the default locale at the top, every other under its tag, `fr-FR/about/index.html`, plus the client modules the documents load under `static/js/fsr/`, minified ones under both their plain and their `.min.js` names, so the directory is a site anything can serve. From then on a host with `server.dev` off answers a `GET` for it from the file with `x-sf-prerendered: 1`, session cookie and middleware still applied, the file chosen by the locale the request resolved to. Under `dev` the host renders live and never reads the directory. A query carrying `__prerendered` answers with the page as `prerender` would write it now, marked `x-sf-prerendered: preview`. A route with no prerendered page answers `404` saying why. A Rust source keeps its route dynamic, since the host cannot read what a Rust function reads and so does a page or layout reading its `identity` or `csrf_token` prop, since a render for nobody cannot supply them. A route that reads only the locale still qualifies: that is what the render per locale is for.

```rust
let written = host.prerender(&host.report().prerender.clone().unwrap()).await?;
for (pattern, file) in written {
  println!("{pattern} -> {}", file.display());
}
assert!(host.prerendered("/about", RenderMode::Html).is_some());
```

A route whose only request reads are the identity, a loader reading `identity.subject`, a page reading its `identity` prop or a loader calling a client whose `bearer` is set, is prerendered too, for the anonymous public: the report lists it as `prerender  /posts  … for anonymous visitors`, the file serves a visitor with no identity and anyone signed in is rendered live, keyed apart in the memo by their subject. That is also how a CMS preview works: there is no draft flag and no secret, the editor signs in and the loader's call carries their token, so the CMS answers with what that editor may see while the public keeps the file.

```rust
assert_eq!(host.prerenderable_anonymous(), vec!["/posts".to_owned()]);
```

A route with a parameter is prerendered when its page loader exports `paths`: the report says `per paths`, `prerender` runs the body once per locale and renders the route at every path the sets fill the pattern to, `/blog/hello` and `/blog/world` for `/blog/{slug}`. A path outside the set has no file and renders live. `App::paths` holds the body under the pattern and a set missing a parameter of the pattern fails the run with `HostError::Paths`.

```rust
assert!(host.prerenderable().contains(&"/blog/{slug}".to_owned()));
host.prerender(&out).await?;
assert!(host.prerendered("/blog/hello", RenderMode::Html).is_some());
assert_eq!(host.prerendered("/blog/gone", RenderMode::Html), None);
```

`prerender` lists every file it wrote in `prerendered.json` at the top of the directory and writes `prerender.build`, the hash of the build it rendered from. A host booting a different build reads nothing from the directory and its report's `prerender` rows say it was written by another build. The next run from this build puts it back in use. The host reads the documents and images the list names into memory at boot and again when its own `prerender` finishes, so a request reads no file. A directory rewritten by another process, `fsr prerender` among them, is served once the host restarts.

`prerender` is safe to call while the host serves, for an application that refreshes its pages from its own job; the host never calls it on its own. Each file is written aside and renamed into place. A page whose loader fails keeps the file the last run wrote. Once every page is written, the files of a set dropped from `paths` and the directories they emptied are removed, so no stale page is left behind. A file nothing recorded is left alone.

```rust
let refreshing = host.clone();
tokio::spawn(async move {
  let mut every = tokio::time::interval(Duration::from_secs(600));
  loop {
    every.tick().await;
    if let Err(e) = refreshing.prerender(&out).await {
      log::warn!("prerender: {e}");
    }
  }
});
```

`fsr prerender <app>` does the same for the stock host. Delete the directory to go back to rendering per request.

## Warming the Loads a Route Cannot Prerender

A whole route prerenders only when everything on it reads nothing of the request and one layout is enough to lose that: a console whose header shows what you are watching makes every page under it dynamic, however fixed the page itself is. The verdict is correct per route and too coarse to be useful, since the cost on such a route is the loader, not the render.

`prerender` therefore does a second thing before it writes any document. It runs every source the report lists under `warm`, once per locale with nothing of a request behind it and writes them to `loads.json` beside the documents. The classification is the same one, applied per source rather than per route, so a fixed page under a dynamic layout is warmed and so is a fixed layout over dynamic pages.

```
warm      layout.promo           2 loads memoized
          widths
```

At boot the host reads that file and from then on a request that reaches one of those sources takes the loaded data instead of running the loader: no service call, no interpreter. Everything else on the route runs live, so the console's header is still per session while the page beneath it costs nothing.

A source reading a parameter, the query, the session or the clock is never warmed and neither is one reading `path`, since a route that prerenders has one path but a layout source answers every route beneath it. A source reading the identity is warmed for the anonymous case alone, under `<source>|anon` and a signed-in request loads for itself. Values are written in the payload crate's JSON encoding, so a wide integer survives the round trip the way it does on the wire.

The memo is only ever filled by a build. A request never writes to it, so a source the build did not reach costs a load every time and nothing grows without bound; a rebuild is what refreshes it, the same contract the documents keep. Rerunning `prerender` takes fresh loads before it renders anything, so a second pass never writes a document from the first pass's data. Without `server.prerender` configured or with the file deleted, every load runs per request.

The render is treated the same way. Under the console's layout the help page reads nothing, so the render memo keys it for everyone and the boot report lists it under `render`:

```
render    /help                  routes/help/page.tsx#default not rendered
```

`prerender` renders each such subtree once per locale after it has written the documents and writes the entries to `renders.json` beside `loads.json`. At boot the host reads the file into the render memo, in front of the `[cache]` section's cache when there is one and alone when there is not, so a request for `/help` evaluates the shell and the layout and splices the page in from the build. The subtrees listed are the outermost ones on each route that is not itself a document: they carry a memo key, read nothing of the visitor and read no store key a source outside them seeds. A request never writes to that part of the memo and an invalidation never touches it; the next `prerender` is what refreshes it. Until then a component changed under a listed subtree is served as the build rendered it.

```rust
assert_eq!(host.report().app.warmable, vec!["layout.promo".to_owned(), "widths".to_owned()]);
assert_eq!(host.report().warmed, 2);
```

## Compiling Loaders into the Binary

A production `fsr build` writes `app/generated/bodies.rs`: every lowered body of the plan the generator can write, as a Rust function over the same values and rules the interpreter uses, plus a `BODIES` list naming each one's row and the plan it was written from. That covers each loader with its `meta`, `store`, `defaults` and `paths`, each action and route handler, the middleware, the theme and each card image's `images`. Two rows with the same plan share one function. `fsr build` names on stderr each body it could not write, with the reason. A development build writes the list empty. Include the file and hand the list to the builder, once for the shell and once for each mounted site:

```rust
// src/bodies.rs
pub mod shell {
  include!(concat!(env!("CARGO_MANIFEST_DIR"), "/app/generated/bodies.rs"));
}

pub mod site {
  include!(concat!(env!("CARGO_MANIFEST_DIR"), "/sites/docs/app/generated/bodies.rs"));
}
```

```rust
let host = Host::from_cwd()?
  .bodies(crate::bodies::shell::BODIES)
  .bodies(crate::bodies::site::BODIES)
  .build()?;
```

A body runs its function only while the plan the host loaded holds the body and module constants the function was written from. One whose plan changed since, as a reloaded plan under `fsr dev` does, runs interpreted, so stale code never answers a request. A body that calls a service, calls an `async` native method or writes the session gets no function and runs interpreted as before. When the host was handed compiled bodies, its boot report says `lowered, compiled` or `lowered, interpreted` for each lowered source, action, handler and the middleware.

## Rendering a Template Route

A plan may name `routes/board/page.tera#default` where it would name a `page.tsx`, which is what `fsr build` writes for a `page.tera` under `routes/`. With the `tera` feature the host reads every `.tera` under the app at boot, outside `vendor/`, `dist/`, `generated/`, `node_modules/`, `tests/` and `types/`, into one `Tera` with the island, slot and head markers registered, each template named by its path under the app. It renders such a module from it with the loader's returned object as the context. A partial is any template under the app, included by that same name.

```toml
[dependencies]
snapfire_fsr_host = { version = "0", features = ["tera"] }
```

The feature is off in this crate and on in the CLI, so `fsr serve` answers a template route with nothing to configure and a library embedding the host takes the feature when it wants it. A plan naming a template module the host cannot render is a boot error rather than a 404: `Uncovered` without the feature and with no evaluator registered for it, `TemplateMissing` when the tree under the app has no template of that name. An application that builds its own `Tera`, with its own filters or templates named its own way, registers it through `evaluator` and the stock one steps aside:

```rust
let host = Host::from("config")?
  .evaluator(|m: &ModuleId| m.path.ends_with(".tera"), Arc::new(TeraEvaluator::new(templates())))
  .build()?;
```

## Serving Files Under Their Own Names

A file under `app/public/` is answered at its path from the site root, with no hash in the name:

```
app/public/robots.txt                  /robots.txt
app/public/.well-known/security.txt    /.well-known/security.txt
app/public/guide.pdf                   /guide.pdf
```

The host infers a static root at `/` from the directory when it exists and the boot report says `static / from public/`. `[dirs] public` moves it. A path that names no file falls through to the routes, so the root takes nothing from them. It is tried after every prefix root, so a file under `public/static/` cannot stand in for the bundle. A site gets no root of its own; the shell's `public/` answers for the whole origin. A `public/` that a written `[[static]]` entry already serves under a prefix is left there.

`fsr bundle` copies the directory to the top of `serve/`, where a web server in front answers it from disk. `fsr build` refuses a file whose URL something else answers: a route without parameters, a generated card image, `[crawl]`'s `robots.txt` or sitemap or an `icons/favicon.ico`. The web server would answer the file and the host the other one, so the deployment would not answer what development did. A file under a route with a parameter, `public/notes/plan.pdf` beside `routes/notes/[slug]/`, is not refused; the file answers its path in every mode.

## Serving robots.txt and a Sitemap

Name a path for each file under `[crawl]` and set the origin the URLs are absolute against:

```toml
[document]
origin = "https://example.com"

[crawl]
robots = "/robots.txt"
sitemap = "/sitemap.xml"
```

`/robots.txt` then answers:

```text
User-agent: *
Allow: /
Disallow: /__fsr/
Disallow: /_sf/
Sitemap: https://example.com/sitemap.xml
```

The first `GET /sitemap.xml` asks the host for every fixed route and every path a `paths` export lists, as an anonymous visitor through `Host::handle`. It keeps the pages that answer 200 with HTML that says no `noindex`. The answer is held until a reload builds new tables or the application calls `Host::refresh_sitemap()`, which nothing in the host does on its own:

```rust
host.refresh_sitemap().await?;
```

Run it from the application's own job on whatever schedule suits its content. Requests keep the sitemap held until the new one is built. A failed build keeps it. A page's `article:modified_time` meta, which `modified(date)` from `@snapfire/fsr/head` writes, becomes its `lastmod`. Without one the `Last-Modified` header does. A Rust host gets the same files with no code of its own, since the edge answers them before the middleware.

The boot report shows where they are and what cannot be listed:

```text
crawl     /robots.txt            robots
          /sitemap.xml           sitemap of every page an anonymous visitor is served
          /item/{id}             not in the sitemap: no `paths` export lists its values
```

## Installing the Application and Reading It Offline

`[pwa]` makes the application installable and keeps what a visitor opened for when the network fails.

```toml
[pwa]
name = "Trails"
short_name = "Trails"
theme_color = "#2f5d3a"
background_color = "#f4f1ea"
offline = "/offline"
```

The manifest's `id` is the app's identity to the browser. Left out, it is `start_url`, the id a browser computes for a manifest that names none. The host and `fsr build` then print a line saying so with the `[pwa] id = "/"` that pins it. Pin it before the first release: a `start_url` changed later would otherwise make every installed copy a different app.

A browser installs only from a manifest with an `id`, a `name` or `short_name` and an icon of at least 144x144. An SVG of any size counts. `fsr dev`, `fsr check` and the boot report say which of these is missing. `fsr bundle` refuses to build the release until it is fixed, so an app is never shipped with a button that installs nothing.

The host answers `/manifest.webmanifest` from those fields, with `start_url` defaulting to `/`, `display` to `standalone` and each PNG, WebP or SVG in the icons directory whose name carries its size (`android-chrome-192x192.png`) as an icon. Every page links it and carries the theme colour; a `site.webmanifest` the icons directory would otherwise link is left out. Outside development the head also names the worker, which the client registers:

```html
<link rel="manifest" href="/manifest.webmanifest">
<meta name="theme-color" content="#2f5d3a">
<meta name="sf:worker" content="/sw.js">
```

The worker at `/sw.js` is written at boot from what the host serves:

| Request | Answered |
| --- | --- |
| A module or stylesheet of the bundle | From the build's own cache, filled at install with every hashed name. A new build installs a new set and keeps the one before, so an open page still loads the modules it started with. |
| The client, the vendor modules, the document's other stylesheets, the manifest and `offline` | Fetched at install without cookies and kept. |
| Anything else that is a GET on this origin | From the network. A response that is not `private` or `no-store` is kept. A payload a client navigation kept also keeps its page's document. When the network fails the kept copy answers. A page never kept shows `offline`. |
| `/_sf/`, `/__fsr/`, a POST | Never touched. |

A visitor holding a session gets `private` documents, so nothing of theirs is kept. A new worker takes over every open page at once; the next full load is the new build. The client sets the `sf/update-ready` store key so a page can say so. Development links the manifest and registers no worker.

An application that writes its own manifest or worker names the file instead. `file` and the manifest's fields are never set together. One of `file` or `name` is required:

```toml
[pwa]
file = "pwa/app.webmanifest"
worker = "pwa/worker.js"
```

## Serving Images and Fonts

`fsr build` derives the variants of every image a component imports and the CSS for every face under the fonts directory, writing what it derived as `generated/assets.json`. The host reads that file at boot and the rest follows from it:

```toml
[images]
widths = [640, 960, 1280, 1920, 2560]
formats = ["avif", "webp"]

[fonts.sans]
family = "Inter"
fallback = "Arial"
```

Every document then carries the policy, the inline font CSS, the preloads and, for a page whose plan asks for one, the preload of its largest image:

```html
<meta name="sf:images" content="{&quot;widths&quot;:[640,960,1280,1920,2560],…}">
<link rel="preload" as="font" href="/static/js/app/fonts/Inter-Regular.a76fafda.woff2" crossorigin>
<style data-sf-fonts>@font-face{font-family:"Inter";…}@font-face{font-family:"Inter Fallback";src:local("Arial");size-adjust:108.20%;…}:root{--font-sans:"Inter","Inter Fallback",sans-serif;}</style>
<link rel="preload" as="image" type="image/avif" imagesrcset="/static/js/app/src/img/hero.0a1b2c3d.640.avif 640w, …" imagesizes="(max-width: 1600px) 100vw, 1600px" fetchpriority="high">
```

The inline style's hash is widened into `style-src`, so a `[document.csp]` keeps its `'self'` and nothing else inline. A file the build named with a content hash, the original, every variant and every font copy, answers `Cache-Control: public, max-age=31536000, immutable`; everything else revalidates on every request unless `static_max_age` sets a lifetime.

Every document and navigation payload carries `Vary: Cookie`. One whose locale was read from `Accept-Language` carries `Vary: Cookie, Accept-Language`: the header is a source in `[locales] order` and neither a path prefix nor the cookie answered first. One answered to a request that brought a session cookie or one that sets a session cookie also carries `Cache-Control: private, no-cache`, so a shared cache never hands one visitor's page to another.

A static tree a CDN serves sets the base at build time, since the URLs are written into the markup:

```toml
[images]
base = "https://cdn.example.com"

[fonts]
base = "https://cdn.example.com"
```

The host widens `img-src` and `font-src` with the origin. A font fetched across origins needs `Access-Control-Allow-Origin` from the CDN, since the browser requests fonts in CORS mode whatever the markup says; the preload carries `crossorigin` for the same reason.

A provider's own stylesheet is linked rather than served, with a preconnect to its origins:

```toml
[fonts.display]
family = "Fraunces"
remote = "https://fonts.googleapis.com/css2?family=Fraunces&display=swap"
```

That key gets no metrics and no preload, since there is no file to read, so its text reflows when the face arrives; the request also carries every visitor's IP to the provider.

A Tera template writes an image the way the `Picture` tag does, for any image under the `images` directory `[dirs]` names or one a component imported:

```html
{{ fsr_picture(src="images/board.png", alt="The board in the hall", sizes="100vw", priority=true, class="board-photo") }}
```

`fsr_fonts()` writes the inline style and the font links for a template that builds its own head. A template gets no preload row from `priority`, since a template has no `meta`; the image loads eagerly at high priority instead.

## Drawing Card Images

A plan with `image` rows, from an `opengraph-image.tsx` or `twitter-image.tsx` beside a page, has the host answer each row's URL with the picture. A GET or HEAD that matches runs the image's data source for the params, renders the component through the interpreter and draws the markup with `snapfire_fsr_ogimage`:

```text
GET /notice/roof/opengraph-image.png      the page's image, 1200 by 630 unless `size` says otherwise
GET /reports/1/twitter-image/total        one image of a module that lists them with `images`
```

The page's head names each image with its size, type and alt, against `document.origin`. Outside development an image is answered `Cache-Control: public, max-age=3600` with the `Vary` a document carries, since it is drawn in the request's locale. One drawn for a visitor holding a session is `private, max-age=3600`. A loader's not found answers 404, as does an id an `images` list does not name. A draw that fails answers 500 with the reason. Every warning the renderer gives is logged on target `fsr::card`. The faces under `[dirs] fonts` draw the text before the bundled Inter; a `[fonts.<key>]` entry with `scripts` draws text in those scripts first. An `<img>` in the card takes a `data:` URI or the URL of an image the build placed. It also takes the path of a file a `[[static]]` root serves, read as the root would answer it. An absolute URL on an origin `[images] origins` or `[assets] origin` names is fetched once with a 5 second timeout and kept by URL. No redirect is followed. An absolute URL on any other origin is not fetched. The draw then answers 500 naming both tables. The image is a PNG, a JPEG or a WebP, at most 16 MiB.

Outside development the drawn bytes are kept for the path and the props and drawn again when a static root's file the card shows has changed. `prerender` writes each prerendered page's images beside its document, which production then answers from while the directory is this build's.

## Serving Locales

A `[locales]` section makes the locale a request attribute the host resolves before anything else, the way it resolves the session. The sources are consulted in `order`, `prefix`, `cookie` and `header` by default and the first that answers wins. A path prefix is a supported tag in any case or separator, `/fr-FR/about`, `/fr-fr/about` or `/FR_FR/about`, stripped before the route matches, so no route carries a locale segment. The cookie is `sf_locale` unless `cookie` says otherwise. `Accept-Language` is matched by weight, exact tag first and then language alone, so `fr-CA` reaches `fr-FR`. Nothing answering, the default serves.

```toml
[locales]
supported = ["en-US", "fr-FR", "de"]
default = "en-US"
order = ["prefix", "cookie", "header"]
remember = true
cookie = "sf_locale"
```

The default locale is served unprefixed and may be prefixed too: `/en-US/about` renders the same page as `/about` with a canonical link pointing at the bare path. With `remember` on, a prefix that chose a locale the cookie does not hold writes the cookie, so an unprefixed link from a French page stays French. A link is served exactly as written; the host never adds a prefix to a URL the application did not write.

What the application sees: `ctx.locale` in every loader, action, handler and middleware, spelled as `supported` spells it; a `locale` prop on every node the assembler renders, which the shell writes as `<html lang="fr-FR" data-sf-locale="fr-FR">`; every segment key marked `@fr-FR` outside the default locale, so a switch misses the render memo and swaps every segment whose translated output moved; an `L` row in the payload. Middleware reads the stripped path. An action takes the locale of the document that called it, from the `x-sf-from` header the client sends, then the cookie and the header. Static roots, the action route and the live-refresh endpoints are never prefixed.

```rust
let host = Host::from(".")?.build()?;
assert_eq!(host.locales().default, "en-US");
let html = host.render_to_string("/fr-FR/about", RenderMode::Html, SessionCell::default()).await?;
assert!(html.contains("<html lang=\"fr-FR\" data-sf-locale=\"fr-FR\">"));
let value = host.call_action_in("cart.checkout", session, host.locales().locale("fr-FR"), input).await?;
```

Without the section there is one locale, `en`, no source is consulted and nothing is a prefix.

Messages live beside the app in `locales/<tag>.yaml`, one file per locale as the application spells it. A mapping nests a namespace, so the keys below are `help.title` and `agents.watching`. A message is ICU MessageFormat:

```yaml
# locales/fr-FR.yaml
help:
  title: Comment ça marche

agents:
  watching: "{count, plural, one {# agent suivi} other {# agents suivis}}"
```

`fsr build` reads the catalogs, stops on a message that does not parse and writes them compiled to `generated/messages.json`. The host reads that file at boot and on reload, so a catalog that changed takes a build before the host shows it. A host that finds catalogs under `locales/` and no compiled file refuses to start and says to build. It holds each locale's table merged over the default's and hands them to `t` in every body and component. The document embeds the request locale's table for the browser's `t`, cut to the messages the build found the browser's code to name. A payload carries it as a `D` row until the navigator says it holds it. With no such message neither carries a table. The report says what was read:

```
catalogs  en-US 5 keys, fr-FR 5 keys
```

## Signing In on the Host

An `[auth]` section, with the host built with its `auth` feature (and `oidc` or `passkey` for those methods; `fsr serve` and `fsr dev` carry all three), mounts the identity flow from `snapfire_fsr_auth` on four framework-owned routes, the way the action route is owned. A sign-in is a sequence of steps: the provider answers each one by sending the browser elsewhere, handing the page data to act on or completing. `GET /auth/login` begins one, with `return_to` from the query, else the `Referer`'s path, else `/` and only ever a path on this origin. `method` comes from the query for a provider that offers several. `/auth/callback` takes each answer, a form or JSON `POST` or a `GET` carrying an identity provider's query. `POST /auth/enrol` begins adding a method (a passkey or a linked account) to whoever is signed in. It carries the CSRF token as `_csrf` or `x-sf-csrf`. A browser following links is redirected: to the identity provider, to the application's login page for a step the page presents (the `file` provider's password form is one), to where the flow began on success and back to the login page with `error=denied` and the `return_to` it had on a refusal. A step answered with no flow in progress is a 400. A request whose `Accept` names `application/json` gets each step as JSON instead, `{ "next": "redirect", "to" }`, `{ "next": "present", "kind", "data" }` or `{ "next": "complete", "to" }`, which is how a page runs a passkey ceremony. The login page is the application's own route, since auth never renders; a `GET` of it seeds a sign-in when none is in progress, so a typed URL still posts somewhere. `POST /auth/logout` verifies `_csrf` from the form or `x-sf-csrf` from a fetch, against the session, clears identity and custody, deletes the record and answers 303 `/` with the cookie expiring. None of the four takes a locale prefix.

The `file` provider is `DevProvider::from_toml` over `config/auth.toml`, read beside `fsr.common.toml` and never through the ladder, so an overlay cannot merge two tables of accounts:

```toml
[[users]]
name = "alice"
password = "wonder"
claims = { role = "admin" }
```

The `service` provider keeps no accounts at all: the steps run in an auth service. `client` names a `[clients.<name>]` entry whose contract declares `beginSignIn` and `advanceSignIn`, which take what the host's `begin` and `advance` take and answer the step. A client may instead declare only `authenticate(user, password)` answering `subject`, `claims` and `access_token`, in which case the step is the password form. A refusal from the service, such as a `401`, is the denial and anything else it answers wrongly is a 400; a client declaring neither is refused at boot. The tokens the service issued go into custody, so the bearer rides the clients that ask for it the same as with `file`:

```toml
[auth]
provider = "service"
client = "identity"
login = "/login"

[clients.identity]
base_url = "http://127.0.0.1:8092"
```

`provider = "oidc"` signs in against an OpenID Connect issuer: a `preset` (`google`, `microsoft` or `apple`) or an `issuer`, a `client_id` and a `client_secret` naming a `[secrets]` entry. The redirect URI to register is `<document.origin>/auth/callback`. In development, until the secret has a value, the method stands in with a "sign in as" form over `config/auth.toml`, so sign-in works before the issuer is set up:

```toml
[auth]
provider = "oidc"
preset = "google"
client_id = "1234.apps.googleusercontent.com"
client_secret = "google"

[secrets.google]
description = "the Google OAuth client secret"
```

`provider = "passkey"` signs in with passkeys bound to `document.origin`'s host. `store` names the directory they are kept in, relative to the project and outside `config/`, since they are data the host writes and `fsr dev` restarts on every change under `config/`. A passkey is never the only method: the host refuses a configuration where every method is one, since an account needs a method that proves who a new visitor is. As a `second_factor` after a password it asks for the identity's own passkeys. It creates the first one for an identity that holds none:

```toml
[auth]
login = "/login"
second_factor = "passkey"

[[auth.methods]]
name = "password"
provider = "file"

[[auth.methods]]
name = "passkey"
provider = "passkey"
store = "data/passkeys"
```

Several methods on one login page are `[[auth.methods]]`, in the order the page lists them. A sign-in with `?method=<name>` runs that one; one with none presents a `choose` step naming them all. A plain HTML form answers that step and the method's own in one post by sending the method's name as `method` beside its fields, `<input type="hidden" name="method" value="password">` for the password form. `second_factor` names a method every sign-in through the others must also pass for the same subject:

```toml
[auth]
login = "/login"
second_factor = "code"

[[auth.methods]]
name = "password"
provider = "file"

[[auth.methods]]
name = "code"
provider = "service"
client = "codes"
```

A Rust host hands in any `IdentityProvider` instead and the login page is `auth.login` when the section is written, `/login` otherwise:

```rust
let host = Host::from(".")?.identity(Arc::new(my_provider)).build()?;
```

A method can stay in the configuration while its provider is the application's own. `provider = "rust"` is filled by `identity_method` under the method's name. A passkey method's `store = "rust"` takes the store `passkey_store` was given, such as one several host copies share. A `resolver` maps what each sign-in or enrol completes with onto the application's accounts before the session keeps it, so a Google `sub` can sign in as the account it was linked to:

```toml
[auth]
login = "/login"
second_factor = "passkey"

[[auth.methods]]
name = "password"
provider = "rust"

[[auth.methods]]
name = "google"
provider = "oidc"
preset = "google"
client_id = "..."

[[auth.methods]]
name = "passkey"
provider = "passkey"
store = "rust"
```

```rust
let host = Host::from(".")?
  .identity_method("password", Arc::new(password))
  .passkey_store(Arc::new(passkeys))
  .resolver(Arc::new(to_account))
  .build()?;
```

The resolver is told the method that completed, the intent, the identity the provider completed with, the tokens it completed with and the identity signed in. It answers the identity with the tokens custody should keep:

```rust
impl Resolver for ToAccount {
  fn resolve(&self, resolve: Resolve) -> BoxFuture<'_, Result<Resolved, AuthError>> {
    Box::pin(async move {
      let id_token = resolve.tokens.get("id_token").cloned().unwrap_or(Value::Null);
      let account = self.accounts.sign_in(resolve.method.as_deref(), id_token).await?;
      let mut tokens = resolve.tokens;
      tokens.insert("account_session".to_owned(), Value::str(account.session));
      Ok(Resolved::new(Identity::new(account.id, ValueMap::default()), tokens))
    })
  }
}
```

A token left out of the answer is not kept. On a sign-in the session keeps the identity it answers. An enrol is accepted when it answers the identity signed in, which is how a method whose subject is not the application's id is linked. Without a resolver the session keeps the provider's subject and an enrol must complete with the subject signed in.

Every write, an action, a route handler, an island step, a sign-in post or a form, is checked by where the browser says it came from. `Sec-Fetch-Site` of `same-origin` or `none` passes; `same-site` or `cross-site` is refused, so a sibling subdomain cannot post either. A browser that sends no `Sec-Fetch-Site` is judged by `Origin` against the request's host or `document.origin`. A request with neither header is not a browser carrying the visitor's cookie, so it passes. `server.trusted_origins` names the other origins a write may come from. An OIDC method whose issuer posts its callback back, Apple's, adds that issuer itself. A refused write is answered 403.

A CSRF token is the opt-in second defence. Under `session.csrf = "identified"` the host mints and verifies one once a session is identified; under `always` for any session whose page renders it. The token scheme is `single_use` by default, a fresh token per rendered form that verifies once, with the newest `csrf_outstanding` still valid so several forms may be open; `session` for one token per session; `derived` for the hmac of the session id. Signing in and signing out rotate whatever the scheme holds. Requests that overlap keep each other's tokens and session writes, since a save merges with what the store holds now. That holds within one process and has no effect on a sealed cookie. A scheme of the application's own goes on the builder, `.csrf(Arc::new(my_scheme))`, an implementation of `snapfire_fsr_session::CsrfScheme`. A token is minted when a render reads the `csrf_token` prop and not before, so a page without a form mints nothing. Every render, middleware, handler and action runs with the session's token custody bound to its services, so a loader's outbound call carries what the callback stored. Bodies see `identity` and the `csrf_token` prop and never the custody. Which client sends the token is written per client, `bearer = true` for `access_token` or a string naming another custody key; a client without it sends nothing, so a third-party API never sees a user's credential. When custody holds an `expires_at` that has passed, the provider's `refresh` renews the tokens before the call carries them. A call a client refuses as unauthorized is refreshed and run once more; a service provider refreshes through `refreshSignIn`. The boot report says which:

```
auth      file, login page /login, routes /auth/login, /auth/enrol, /auth/callback and /auth/logout
bearer    shopping               access_token
```

A guard is middleware, since the host does not know which routes are private:

```rust
let host = Host::from(".")?
  .middleware_override(|ctx, request| async move {
    let path = match &request {
      Value::Map(line) => line.get("path").cloned(),
      _ => None,
    };
    let mut out = ValueMap::default();
    if path == Some(Value::str("/account")) && ctx.session.identity().is_none() {
      out.insert("redirect".into(), Value::str("/auth/login?return_to=/account"));
    }
    Ok(Value::Map(out))
  })
  .build()?;
```

## Keeping Sessions in the Cookie

`[session] store = "cookie"` keeps no session on the server. Each session's id and record, the data, the identity, the custody tokens and the CSRF state, ride in the session cookie sealed with AES-256-GCM under a key derived from `session.key`, so any host holding the key opens any session and a load balancer needs no affinity. `previous_keys` still open a cookie sealed before a rotation, which is sealed again under the current key on that request.

```toml
[session]
key = "${C5_SESSION__KEY}"
store = "cookie"
```

A browser keeps at most 4096 bytes of one cookie, so a save that would seal past that is refused with an error naming the size; a session that holds more belongs in a store. Nothing on the server forgets a sealed session: signing out expires the cookie, but a copy taken before it opens until the record's end, so keep `ttl` short when that matters.

## Keeping Sessions in a Service

`[session] store = "service"` moves every session record out of the host's memory and behind a client, so a fleet of hosts shares one session and a restart forgets nothing. The client's contract declares three methods, `getSession(id)` answering `{ record }` or a `404`, `putSession(id, record)` and `deleteSession(id)`; the record travels as one string in the payload's JSON encoding, so the service stores an opaque blob and never learns the shape of a session. A client can hold both the sessions and the accounts, as the console's identity service does.

```toml
[session]
store = "service"
client = "identity"
```

```text
services  identity               http        http://127.0.0.1:8092
session   service via identity
auth      service via identity, login page /login, routes /auth/login, /auth/enrol, /auth/callback and /auth/logout
```

A `getSession` that fails for a reason other than `404` is logged and the request runs anonymous; a `putSession` that fails is logged and the response still goes out. `HostBuilder::session_store` still wins over the section for a Rust host. Under `fsr test` sessions stay in memory whatever the section says, since a spec's mocks cannot hold them.

The blob carries the session's end as `expires`, seconds since the Unix epoch, so a service that wants to sweep records knows when each one is gone without a lifetime of its own. A record stored before the field existed reads back with an end one `ttl` from the read.

## Extending a Session

A session ends one `ttl` after it opened, however often it is read; the cookie's `Max-Age` counts down to the same moment and the store drops the record there. Nothing moves the end on its own, so a request that only reads a session writes nothing. Extending is the application's call and it costs one store write and one `Set-Cookie` each time. An action, a route handler or middleware written in TypeScript calls it on the session:

```ts
export const touch = action(async ({ session }) => {
  session.extend(8 * 3600);
  return null;
});
```

A loader cannot; the build refuses it there, since a loader runs on every navigation. Rust code that has the request context does the same through the cell and can read the current end first:

```rust
HostBuilder::from(config)
  .action_override("account.touch", |ctx, _input| async move {
    if ctx.session.expires() < unix_now() + 2 * 3600 {
      ctx.session.extend(Duration::from_secs(8 * 3600));
    }
    Ok(Value::Null)
  })
```

Extend where it is cheap: on sign-in, on a write the application makes anyway or once the remaining time drops under a threshold as above. A busy session then costs one write a day rather than one a request. `unix_now` and `SessionCell` are `snapfire_fsr_runtime`'s.

## Rotating the Session Key

The cookie is the session id signed under `session.key`. A deployment sets it through `C5_SESSION__KEY` or a `.c5encval` secret rather than in the clear. A development host with no key signs with one it generates at boot, so a restart signs everyone out and a reload in place does not. Any other host refuses to start without a key and refuses `replace-this-with-a-generated-key`, the placeholder `fsr new` writes into `config/fsr.production.toml`. A `.c5encval` that does not decrypt is refused when the configuration loads, since c5store stores it as an empty value.

The host signs with `key` and verifies with `key` and every entry of `previous_keys`, so a rotation is two edits and a wait:

```toml
[session]
key = "the key from now on"
previous_keys = ["the key until now"]
```

A reload applies it; nothing else in `[session]` may change on a reload, since the store outlives it, but the keys are what a rotation is. A cookie signed under the old key still opens and the response sets it again under the new one, so every session seen during the grace period has moved. After one `ttl` every cookie still out under the old key has expired; remove it from `previous_keys` and reload again. Each key can be a `.c5encval`. A `derived` CSRF scheme signs with the same ring, so a token minted before the rotation verifies through the same period.

A Rust host that rotates on its own schedule, from a KMS or a file, hands the builder a ring it holds and rotates that:

```rust
use snapfire_fsr_session::Keyring;

let ring = Arc::new(Keyring::new(current_key()));
let host = Host::from(".")?.keyring(ring.clone()).build()?;
// later, from a task of your own
ring.rotate(next_key());
ring.retire(old_key());
```

The configuration's keys are then not read and a reload leaves the ring alone. A host that signs or encrypts the cookie its own way implements `snapfire_fsr_session::CookieCodec` and hands it to `HostBuilder::codec`; `key` and `previous_keys` then feed only a `derived` CSRF scheme.

## Caching Rendered Segments

Every page and layout the build lowers carries its module name as its plan `cache_key`. With a `[cache]` section the host installs a bounded `FibreCache` and the runtime memoizes each rendered subtree under that key, the matched params, the identity subject, the CSRF token when a host sets one and a fingerprint of the subtree's loaded data. Loaders still run on every request, since data resolves before render; what a hit skips is evaluation. A changed answer is a different fingerprint and so a miss, never a stale hit, which is why nothing in the application declares a lifetime: `ttl` only bounds how long an entry nobody asks for again is kept.

```rust
host.render_to_string("/product/1", RenderMode::Html, SessionCell::default()).await?;
host.render_to_string("/product/1", RenderMode::Html, SessionCell::default()).await?;
assert_eq!(host.invalidate("routes/product/[id]/page.tsx#default").await, 1);
```

`invalidate` takes a module name and drops every entry under it, across all params and identities and says how many went. A subtree with a streamed descendant, a failed source or the head slot is never written, so a page behind `loading.tsx` keeps its layout out of the cache too. Without a `[cache]` section nothing is cached and `invalidate` answers zero.

## Caching Service Answers

`[cache.data]` under the section installs the data cache from `snapfire_fsr_service` over every method whose contract declares `cache`, which an OpenAPI document spells as `x-sf-cache` on the operation and a Rust host as `Method::cached`. The report lists every cached method with its policy and every method that drops tags:

```text
cached    fleet.listAgents       ttl 15s shared [agents]
          fleet.listAlerts       ttl 15s shared [alerts]
writes    fleet.acknowledgeAlert [alerts]
```

A loader's call to a cached method is answered from memory for the policy's `ttl`, one entry per distinct arguments; a render that follows fingerprints the same data and so hits the render memo too. An identified call bypasses a `private` method's cache, shares a `shared` one and gets its own entry under `subject`, as the service guide says. An action that calls a method with `writes` drops the tags it names; `invalidate_tags` does the same from Rust.

```rust
host.invalidate_tags(["catalog"]);
```

No method is cached without `[cache.data]` or when it says `enabled = false`, whatever the contract says. The section needs at least one key, because a table with none is dropped before the host reads it. `enabled = true` is the shortest way to turn it on. An empty `[cache.data]` is refused at boot. `fsr test` renders with it off, since a spec's mocks are the calls it counts.

## Registering a Native Pair

A function the application declares under `ext/` with `native("module.member", f?)` has its Rust half on the builder, under the same name. The declaration's reach is the rule: `Render` when it gave a browser function, `Body` when it did not.

```rust
use snapfire_fsr_core::Value;
use snapfire_fsr_host::{ext, Ambient, Fail, Host, Reach};

fn queue_label(_: &Ambient, args: &[Value]) -> Result<Value, Fail> {
  let depth = ext::number("fleet.queueLabel", args, 0)?;
  Ok(Value::Str(if depth == 0.0 { "idle".to_owned() } else { format!("{depth} queued") }))
}

let host = Host::from(env!("CARGO_MANIFEST_DIR"))?
  .extension("fleet.queueLabel", Reach::Render, queue_label)
  .extension("fleet.token", Reach::Body, |ambient, _| Ok(Value::Str(format!("t-{}", ambient.now))))
  .build()?;
```

`Ambient` carries the request's locale in the application's spelling, `bcp47()` for ICU and the clock. A plan that calls a name nothing registers refuses to build, `BindError::UnknownExtension`, naming the body or component that calls it, so a forgotten half is a boot failure. The report lists the pairs:

```
natives   fleet.queueLabel       rust
```

The same pair has to be registered wherever the host is built, a test's `Host::from_config(..)` included; the console example keeps one `ext::register(builder)` for that.

## Offering Native Methods to AI Clients

A native method marked `#[tool]` is also a tool, which `fsr build` lists in `generated/tools.json`. The host serves the tools three ways: over MCP on stdio for a client that starts the binary, over MCP at `/__fsr/mcp` for one that reaches a running host and as a command line.

```rust
let host = Arc::new(Host::from("config")?.native("tools", Arc::new(Tools)).build()?);
let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
let args: Vec<String> = std::env::args().skip(1).collect();
match args.first().map(String::as_str) {
  Some("--mcp") => runtime.block_on(host.serve_mcp_stdio())?,
  Some("tools" | "call") => match runtime.block_on(snapfire_fsr_host::tools::command(&host.tools(), &args)) {
    Ok(text) => println!("{text}"),
    Err(why) => {
      eprintln!("{why}");
      std::process::exit(1);
    }
  },
  _ => runtime.block_on(host.serve(&host.listen().to_owned()))?,
}
```

Under `--mcp` nothing else may print to stdout. Over HTTP the route needs a token, and a host serving HTTP without one refuses to start:

```toml
[tools]
http = true
token = "..."
```

```sh
curl -s localhost:8080/__fsr/mcp -H 'Authorization: Bearer ...' -H 'Content-Type: application/json' \
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/list"}'
```

`Host::serve_mcp_listener` answers that route alone on a listener of its own, for a host whose pages are on no port. Chapter 207 of the guide covers the marks and the doc comments a tool needs.

## Serving a Service from Rust

A service the application implements itself is an `impl` block marked `#[service]` from `snapfire_fsr_macros`. The attribute writes the transport and the contract off the signatures, so a body calls it as `ctx.services.fleet.list({ section })` and nothing else names the methods.

```rust
use snapfire_fsr_macros::{service, Record};
use snapfire_fsr_runtime::{FailureKind, ServiceError};
use snapfire_fsr_service::DeclaredService;

#[derive(Record)]
pub struct Server {
  pub name: String,
  pub load: f64,
}

#[service]
impl Fleet {
  pub fn list(&self, section: String) -> Result<Vec<Server>, ServiceError> {
    if section == "down" {
      return Err(ServiceError::new(FailureKind::Unavailable, Fleet::NAME, "list", "the servers backend is unreachable"));
    }
    Ok(self.servers().into_iter().map(|(name, load)| Server { name, load }).collect())
  }

  pub fn count(&self) -> u32 {
    self.servers().len() as u32
  }
}

let host = Host::from(env!("CARGO_MANIFEST_DIR"))?.service(Arc::new(fleet)).build()?;
```

The service is bound under the type's name in snake case, `fleet`. Its calls go through the registry like a client's: the contract checks the arguments and the answer, the interceptors run and a method marked `#[cache(..)]` is answered from the data cache when `[cache.data]` is on. A method that takes a parameter typed `Caller` receives the request's identity and the call's metadata there, filled by the dispatcher rather than by the body; `caller.require()?` refuses an anonymous call as `unauthorized`. The report lists it with the Rust type:

```
services  fleet                  rust        advanced_tera_app::state::Fleet
```

`fsr build` reads the same block before the crate compiles and writes its contract to `generated/contracts/rust.json`, which is what types the TypeScript call. The host merges the block's own contract over that file and refuses to boot when the two disagree, `HostError::Service`, since a stale build would type a call the Rust no longer answers. An application with no build, the tera example, has no file and the block's contract stands alone. `services_over` replaces the clients' transports and leaves a Rust service in place; `services` replaces the whole registry, Rust services included.

## Taking a Name Back

The binding rule from `snapfire_fsr` applies unchanged. A lowered source or action is a default; Rust replaces it with an override. The report says `rust override`.

```rust
let host = Host::from(".")?
  .source_override("pricing", |ctx| async move { pricing::load(ctx).await })
  .action_override("cart.checkout", |ctx, input| async move { checkout::run(ctx, input).await })
  .build()?;
```

Binding a lowered name with plain `source` or `action` is refused, since the file already answers it.

## Replacing the Shell

The stock shell emits the doctype, the head slot and `<div id="app">` with the content slot. Give another evaluator for the document module to change the document.

```rust
let host = Host::from(".")?.shell(Arc::new(MyShell)).build()?;
```

## Testing Over a Mock Transport

`services_over` keeps the contract the configuration names and answers every call from the given transport, so a test needs no backend.

```rust
use snapfire_fsr_host::{Host, RenderMode};
use snapfire_fsr_runtime::SessionCell;
use snapfire_fsr_service::{MockTransport, Recording};

let transport = Arc::new(Recording::over(MockTransport::new().returns("shopping.listProducts", products)));
let host = Host::from(env!("CARGO_MANIFEST_DIR"))?.services_over(transport.clone()).build()?;

let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await?;
let session = SessionCell::default();
let out = host.call_action("cart.addToCart", session.clone(), input).await?;
assert_eq!(transport.calls().len(), 1);
```

`handle` drives the whole edge, cookies included, without a socket.

## Running Without a Backend

A client whose `transport` is `mock` answers every call from a file and opens no connection, so the whole application runs with nothing else started. The contract is still imported from the document, so a method the document does not declare is refused before the file is consulted. An overlay in the configuration ladder is the natural place for it, so `APP_ENV=mock` switches a deployment over and nothing else changes.

```toml
# config/fsr.mock.toml
[clients.fleet]
transport = "mock"
```

The file is an object of method name to response, written in the payload's JSON encoding, so a plain number is an integer or a double by its shape and the tagged forms carry `bigint`, typed arrays and the rest. A `$fail` entry answers with a failure of the named kind, which is how a degraded segment is rehearsed.

```json
{
  "listAgents": [{ "id": 1, "name": "builder-eu-1", "region": "eu", "status": "up", "queue_depth": 3, "cpu": 61.5 }],
  "acknowledgeAlert": { "$fail": { "kind": "unavailable", "message": "the mock records nothing" } }
}
```

The report names the file where a live client would show its base URL:

```text
services  fleet                  mock        clients/fleet.mock.json
```

`base_url` may be left out of a mock client; every other client needs one. A `transport` other than `mock` is a configuration error.

## Reloading the Application in Place

Everything a request reads, the plan, the contracts, the clients, the head, the static roots, the locales and the identity flow, is one set of tables the host swaps whole. `reload` rebuilds them, checks them the way a boot does and swaps them in; a request already running finishes on the tables it started with, the next one sees the new ones. The sessions are not part of the tables, so every signed-in user stays signed in across a reload and a reload whose `[session]` settings differ from the running ones is refused and leaves the tables alone. The keys are the exception: a changed `key` or `previous_keys` is a rotation, which a reload applies to the running ring.

A host built from a configuration alone reloads by reading its artifact again through the loader `Host::from` kept, sites mounter included:

```rust
let host = Host::from(".")?.build()?;
let report = host.reload()?;
print!("{report}");
```

`reload` swaps whatever assembles. `reload_checked`, which the sites watcher and `POST /__fsr/sites/reload` use, renders the candidate first: every warmable source is loaded, every route that reads nothing of the request is rendered, a pattern with a parameter once per set its `paths` export returns, then each mounted site's `[site] probe` list and the checks the builder registered. A backend that is down, a timeout or a crash refuses the candidate and the running tables keep serving; a `not_found` or an `unauthorized` is a page's own answer and passes, unless a probe someone named asked for that page. The error names the source, the path or the check. The dev loop's `POST /__fsr/reload` stays unchecked, so a broken page shows in the browser with its error rather than being refused.

```rust
use snapfire_fsr_host::{Candidate, ReloadCheck};

struct TeamsListed;

impl ReloadCheck for TeamsListed {
  fn check<'a>(&'a self, candidate: &'a Candidate<'a>) -> BoxFuture<'a, Result<(), String>> {
    Box::pin(async move {
      let (status, html) = candidate.render("/", SessionCell::default()).await.map_err(|e| e.to_string())?;
      (status == StatusCode::OK && html.contains("teams")).then_some(()).ok_or_else(|| format!("/ answered {status} with no teams"))
    })
  }
}

let host = Host::from(".")?.reload_check(Arc::new(TeamsListed)).build()?;
```

A check renders through the candidate, `render` anonymously or `render_as` signed in as a subject, reads its report and answers `Ok` or the reason. Middleware does not run under a candidate render, so a guarded page is probed as the page itself.

A reload rebuilds from the artifact and installs again everything the builder was given beyond it, the same objects in the same order: services, natives, sources, actions, a session store, a scheme, an evaluator and the rest. A host given a mount by hand names a reloader, a builder for the application as it now stands. So does one that wants to rebuild some other way:

```rust
let host = Host::from(".")?
  .source_override("catalog", catalog.clone())
  .reloader(move || Host::from(".").map(|b| b.source_override("catalog", catalog.clone())))
  .build()?;
```

`fsr serve` reloads through its loader and `fsr dev` asks for it after a change to the generated files instead of restarting the process. A host built from an `Artifact` in memory has no loader and reloads only through a reloader or with a builder the caller made, `reload_with`.

## Serving a Site

An application with a `[site]` section is a site: `fsr build` prefixes every id it emits with `<name>:` and puts every route under `at`, so two sites can carry the same files and the host serves it alone the same way it serves any application. A site's clients register under the prefix too, `billing:ledger`, since its bodies were lowered to call them by that name; the report's `site` row names the site and its prefix and every other row shows the prefixed ids. Its stylesheets are inferred under `<at>/static/css` and its bundle under the public path the build was given, so both keep working once the site is mounted.

A site's import map names its frameworks at the shell's URLs. Running alone, the host serves the shell's `app/vendor/` at `/static/js/vendor` so those URLs answer, when `[site] shell` names a `generated/shell.json` with a `vendor/` beside it. A shell mounting the site never reads that root and a deploy tree never carries it.

```toml
[site]
name = "billing"
at = "/billing"
shell = "../portal/app/generated/shell.json"   # what the site is built against, see the cli guide
```

```rust
let host = Host::from("../billing")?.build()?;
assert!(host.report().to_string().contains("site      billing                at /billing"));
let html = host.render_to_string("/billing/invoice/1", RenderMode::Html, SessionCell::default()).await?;
assert!(html.contains("data-sf-module=\"billing:routes/invoice/[id]/page.tsx#default\""));
```

Nothing in a site's own code knows it is one: routes are written as `routes/invoice/[id]/`, links as `/billing/invoice/1`, since a link is served exactly as written and a body calls `services.ledger` while the build spells it `billing:ledger` in the plan.

## Mounting Sites

The host mounts a site from its artifact, the project directory a site's build leaves behind with `config/` beside `app/` and serves it under the site's prefix with the shell's root layout wrapped around it. One document, one session, one navigation across the shell and every site.

```rust
use snapfire_fsr_host::{Host, Loader, Mount};

let shell = Loader::at(".");
let billing = Mount::new("billing", "1.4.2", "3a098783bbb3ebc5", false, shell.mount("/srv/sites/billing/1.4.2").load()?);
let host = Host::from(shell)?.mount(billing).build()?;
```

`Loader::mount` reads the site under the shell's deployment and with the shell's secrets options, so a site's own `config/private_keys` and the same decryptors apply to it. What a mount does, in order: it reads the artifact's configuration through the shell's ladder and refuses one whose `[site]` names another site; it refuses an artifact with engine-owned rows unless `allow_engine` is set and one whose bundle carries a server module; it takes the site's middleware aside; it nests every route and intercept of the site under the shell's `routes/layout.tsx#default` or under the document alone when the shell has no root layout; it adds the site's rows to the shell's tables under their prefixed ids and merges the site's contract; it registers the site's clients under `<name>:<client>` and their bearer keys; it serves the site's static roots that sit under its prefix and skips the rest, since the shell serves `/static/js/fsr` and the vendor tree itself; it adds the site's import map entries the shell lacks; and it ignores the site's `[session]`, `[auth]`, `[locales]` and `[cache]`, which are the shell's. The report prints one `sites` row per mount with its prefix, artifact, version and hash and one more naming what was ignored.

A request under a site's prefix runs the shell's middleware first, with `request.site` naming the site and then the site's, on the same path; the shell's `next` runs the site's middleware and the site's `next` runs the route. A site's middleware may answer, change the route's response or hand `next` another path within its own prefix and never sees the shell's. The document adds the site's stylesheets and entry module to the head on the site's routes and a payload for one carries an `E` row so the navigator loads the site's islands on first arrival. `GET /__fsr/sites` answers with every mounted site's name, prefix, version and hash, for a monitor to compare against the table. A site names the pages a shell renders before a candidate holding the site swaps in with `[site] probe = ["/billing", { path = "/billing/overdue", as = "probe" }]`, a path alone rendered anonymously and `{ path, as }` by a visitor signed in as that subject; any failure of a probed page refuses the reload and names the site and the path, so a release whose loader breaks never replaces the one serving. A site's cache tags take its prefix at mount, `billing:invoices`, so one site's drop never reaches another's answers; a tag written `@catalog` keeps that spelling in every site and the shell, so a write in one site drops what another cached under it. The boot report lists each such tag under `shared` with who caches and who drops.

`snapfire_fsr_sites` turns the `[sites]` table into mounts, fetches a version the cache lacks from `[sites] store`, hashes each artifact, refuses a pinned hash that differs and rereads the table on `SIGHUP` or a poll, so `fsr serve` and a Rust shell built with it need no code beyond `mount_all` and `watch`.

## Refreshing the Browser in Development

In development, which is what `RELEASE_ENV` unset means, every served document carries a small script and the host answers three more paths. The script opens `GET /__fsr/events`, a server-sent event stream. `POST /__fsr/changed` tells every open document that a build landed and `POST /__fsr/failed` tells them the last build was refused, its body the reason. `POST /__fsr/reload` calls `reload` and answers with the new report or the error. `fsr dev` posts `changed` after a rebundle, `reload` after a change to the generated files and `failed` when a build is refused; a restart drops the stream and the browser reconnects on its own. A Rust host announces the same things itself:

```rust
host.changed();
host.failed("routes/page.loader.ts:7:17: an optional call");
```

While a build is refused every document shows the reason in a panel over the page, a document opened in the meantime included. The next build that lands takes the panel away. Every event names the bundle the last build left, a hash over the modules `dist/.snapfire-build.json` lists, taken once per build rather than per request. A document rendered against a different bundle reloads, since the modules it hydrated with are stale. The same bundle means only the server side or a stylesheet moved: the script re-links every stylesheet with a fresh query string and asks the client library's `refresh` to fetch the route's payload and patch it in place, so layouts keep their DOM and state; a page without the client library reloads instead. Static files are served with `Cache-Control: no-cache` and no `Last-Modified` or `ETag` in development, so a reload fetches each one again. A date only resolves to the second, so a stylesheet rebuilt within the second it was last served would otherwise answer 304 and keep the old copy. Outside development a file with no hash in its name carries `no-cache` unless `server.static_max_age` sets a lifetime. A hashed one is `immutable`.

`dev = false` under `[server]` turns all of it off, `dev = true` turns it on whatever the environment and `prerender` never writes the script. `fsr build` reads the same key: a written `dev = true` bundles for development and anything else bundles for production. The boot report prints one `dev` row while it is on.

## Watching What a Request Did

Install the collector before the host is built and hand it over. One call composes `fibre_logging`, which takes the events out to its appenders, with the span collector, which keeps them:

```rust
let logging = Path::new(env!("CARGO_MANIFEST_DIR")).join("fibre_logging.yaml");
let (traces, _logging, why) = snapfire_fsr_host::trace::observe(&logging);
if let Some(why) = why {
  eprintln!("logging disabled: {why}");
}

let host = Host::from(env!("CARGO_MANIFEST_DIR"))
  .and_then(|builder| builder.traces(traces).build())?;
```

The `_logging` guard has to stay in scope: dropping it flushes the appenders. Without a log config, `trace::install()` installs the collector alone.

When your application framework sets the global subscriber itself and takes extra layers, take the collector as a layer, give the layer to the framework and the handle to the host:

```rust
let (layer, traces) = snapfire_fsr_host::trace::layer();
let subscriber = tracing_subscriber::registry().with(layer).with(my_logging);
tracing::subscriber::set_global_default(subscriber)?;

let host = Host::from_config(config)?.traces(Some(traces)).build()?;
```

Under `dev` the host then answers `GET /__fsr/traces` with the last fifty, newest last:

```
request 19.92ms ok GET /agents
  source layout 16.25ms ok
  source agents.layout 16.60ms ok
    call fleet.listAlerts 15.99ms ok
    call fleet.listAgents 15.54ms ok
  render shell#document 1.37ms
    render routes/layout.tsx#default 1.16ms
      render routes/agents/layout.tsx#default 0.82ms miss
        render routes/agents/page.tsx#default 0.10ms miss
```

Seven spans come from the framework: `request` at the root, `session` when the session is opened and again when it is saved, `middleware`, `match` for the route lookup, `source` per plan node as the loaders run in parallel, `call` per service method whatever its transport and `render` nested the way the plan nests, saying whether the memo hit. Add your own with `tracing` and they join the trace they are inside.

To read a trace from your own code, hold the handle:

```rust
traces.current();     // inside a request: what it has done so far
traces.recent(50);    // the last finished ones
```

Nothing leaves the process. To export, hand the trace to a collector as it finishes, which is also where you decide to keep only the slow or failed ones:

```rust
traces.on_finish(|trace| if trace.duration > Duration::from_millis(500) { export(trace) });
```

With no collector installed the spans cost a relaxed atomic load and a branch, so leaving them in production costs nothing.

## Showing a Page Its Own Trace

A page can read back the trace of the request that served it, in production, for the paths `[trace] expose` lists. The collector has to be installed as above. Entries are route patterns, the same syntax routes use: `/` is the home page alone and `/{*rest}` is every path under it.

```toml
[trace]
expose = ["/", "/{*rest}"]
```

A request to an exposed path carries a token in its `x-sf-request` header. A document carries the same token in its head:

```html
<meta name="sf-request" content="42.9f86d081884c7d65...">
```

The token is the trace id and an HMAC of it under the session key, so a client can only read the requests it was handed a token for. A script fetches the trace once the page has loaded, by which time the request has finished:

```ts
const token = document.querySelector<HTMLMetaElement>('meta[name="sf-request"]')?.content;
const trace = token ? await fetch(`/__fsr/trace/${token}`).then((r) => (r.ok ? r.json() : null)) : null;
```

The answer is one trace, `{ id, ms, spans }`, with `Cache-Control: no-store`. Each span has `name`, `depth`, `at`, `ms`, `outcome` when it has one and `fields`. A token that does not verify answers 404. So does one whose trace has left the collector's ring, which holds the last 256.

Without `[trace]` or with `expose` empty, no response carries a token and `/__fsr/trace/` is not a route. Under `dev` every path is exposed.

A trace read this way is gone once 256 more requests have finished. `inline` puts it in the page instead, so it is there however late the page reads it:

```toml
[trace]
inline = ["/"]
```

The page ends with the finished trace, written after the rest of the body, so it includes the session save:

```ts
const inline = document.getElementById("sf-trace")?.textContent;
const trace = inline ? JSON.parse(inline) : null;
```

A page on an `inline` path is answered `Cache-Control: private, no-cache`, since what it carries belongs to one request. A payload or fragment request gets no trace.

## Reading the Report

`Host::report` is the application's report as of the last reload, plus the `site` row when the application is a site, the `sites` rows when it mounts any and the services reached, the static roots served, the configuration read and what was inferred. Printed at boot it reads:

```
routes    /                      plan file
          /about                 rust
sources   index                  lowered
actions   cart.checkout          lowered
services  shopping               http        http://127.0.0.1:8081
static    /static/js/app         /srv/shop/app/dist
cache     1000 entries, ttl 1m
auth      file, login page /login, routes /auth/login, /auth/enrol, /auth/callback and /auth/logout
bearer    shopping               access_token
dev       live refresh on /__fsr/events, told by POST /__fsr/changed
config    /srv/shop/config
inferred  static /static/js/app from dist/.snapfire-build.json
          document.entry from dist/.snapfire-build.json
public    analytics_id           "G-1234"
ignored   http, not the host's; left to the application's own store
```

A page the build could not lower is still on the report at boot, since the plan file carries the build's finding: a `rendered` row marked `client` with the residue's `file:line:column` and a `client` line stating the cause once with its hint beneath, the way `fsr build` prints them without the chain of pages.

```
rendered  routes/page.tsx#default client      src/ui/Stars.tsx:2:17
client    src/ui/Stars.tsx:2:17  `.normalize()`, which is not a builtin
          the builtins are `map`, `filter`, ...; anything else goes in a module-level helper the build can read
```

## Error Handling

`HostError` is what `Host::from`, `build` and `render` return. `NoConfig` is a path with no `config/` or `fsr.common.toml`, `Config` carries the source and the loading or deserialising error, `Value` names a setting that did not parse, `Bind` is the binding rule from `snapfire_fsr`, `Import` a document that did not import, `NotFound` a path no route matches, `Leak` a bundle under `dist/` carrying a loader, an actions module, a handler or the middleware or importing one, each named with its reason, `Mount` a site that could not be mounted, naming the site and why.

```rust
use snapfire_fsr_host::HostError;

match Host::from(".").and_then(|b| b.build()) {
  Ok(host) => host,
  Err(HostError::Bind(e)) => return refuse(format!("the plan and the Rust disagree: {e}")),
  Err(e) => return refuse(e.to_string()),
}
```
