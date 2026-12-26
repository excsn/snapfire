# 303. The deploy tree

The question this chapter answers: what do you copy to a server and how does what it serves there stay the same as what it served under `fsr dev`?

**For:** everyone.

## The servable directory

An application's directory is mostly things a server must never hand out. `routes/` and `src/` are the TypeScript the application is written in. `types/` is declarations for the editor. `tsconfig.json` and `tsconfig.build.json` are compiler input. `.fsr/bundle/` is the overlay chapter 300 describes. None of it is reachable in development either, because the host serves the static roots and nothing else, but a deployment that copies the app directory wholesale puts every one of those files under a web server's root and relies on the routing to hide them.

So a deploy tree has one directory a web server is pointed at (`serve/`) and everything else sits outside it:

```
dist/
  snapfire_www             the binary
  fibre_logging.yaml
  config/
    fsr.common.toml               and the environment files beside it
    fsr.bundle.toml            written by the bundle, the paths that moved
  app/
    generated/             plan.sexp, locale.data, messages.json and contracts/, read at boot
    clients/               the service documents, imported at boot
    routes/, templates/    each .tera template, at its path under the app
    importmap.json
  serve/
    static/js/app/         the bundle
    static/js/vendor/      the vendored packages
    static/icons/
    static/css/
```

The process reads `config/` and `app/` from its working directory. The web server reads `serve/` and can reach nothing above it. No `.tsx` file is copied into the tree, so none can be served by accident. A `.tera` template is, under `app/`, which the web server cannot reach.

## Where files land

A tree is the same shape whatever shape the project had. Configuration goes under `config/`, everything the host reads at boot goes under `app/` and a static root goes under `serve/` at the route it answers. None of those destinations is the path the file had in the project.

That matters because a project can put files anywhere, but a tree's paths are fixed by what each file is. Nine of the examples in this repository point a static root at one shared client build, `dir = "../../../client/dist"`, which is the sensible thing to do in a directory of examples and a path that means nothing once the files are copied to a server. Under the tree's rule that root is `serve/static/js/fsr`, because that is the route it answers and the original checkout path is not recorded. An application that configures no such root gets the same directory anyway, written from the copy the host carries, so a web server pointed at `serve/` answers the prefix without reaching the host at all.

The same rule is what keeps a bundle inside its own output directory. A destination is built from a route or a fixed name, never joined together out of a configured path, so no setting can place a file above `--out`.

## `config/fsr.bundle.toml` names what moved

Once a file moves, the configuration does not describe where it is, so the bundle writes the difference into `config/fsr.bundle.toml` and the host loads it last, after `fsr.common.toml` and after every environment overlay. Chapter 200 lists that order.

```toml
[app]
dir = "app"

[server]
contracts = "generated/contracts"
plan = "generated/plan.sexp"

[document]
entry = "/static/js/app/src/main.js"
import_map = "importmap.json"
styles = ["/static/css/handbook.css"]

[[static]]
dir = "../serve/static/js/app"
route = "/static/js/app"
```

It carries more than paths. Chapter 200 describes what the host infers from an application directory: `dist/` becomes a static root at the public path its build facts name, `icons/` adds the favicon links, `styles/` adds the stylesheets. A tree has no `icons/` or `styles/` of its own, because those are static roots and they live under `serve/` in the tree, so inference would find nothing and the head would come out empty. The bundle writes down what inference concluded rather than leaving the tree to conclude it again from a directory layout that inference was not written for.

A tree therefore serves what the build saw, not what a second reading of a different directory produces. It also means laying a tree out again yields the same tree, byte for byte, which is what lets a site artifact be verified against the hash of the bundle that produced it.

## `fsr bundle` writes it

`fsr bundle <app> [--out <dir>] [--verbose]` produces that tree. It defaults to `dist/` beside the project.

It runs the checks chapter 304 describes before it writes anything, so a finding stops it. A bundle is a thing about to be shipped, so the moment to notice that the canonical link is relative or that a mounted site pins nothing is before the tree exists rather than after a server is serving it. `--no-doctor` bundles anyway, for the case where the finding is understood and the tree is wanted regardless.

Without `--verbose` it prints the last two lines below; `--verbose` lists the tree first:

```
$ fsr bundle app --out dist --verbose
serve/static/js/fsr              serves /static/js/fsr
serve/static/js/app              serves /static/js/app
serve/static/js/vendor           serves /static/js/vendor
serve/static/icons               serves /static/icons
serve/static/css                 serves /static/css
app/generated/contracts          read by the host
app/generated/plan.sexp          read by the host
app/generated/locale.data        read by the host
app/importmap.json               read by the host
config                           read by the host
config/fsr.bundle.toml               read by the host

110 files, 639502 bytes under dist
place beside it: the binary, the logging configuration
```

The routes on the left are not a list the command carries. They are the host's own static roots, read from the configuration the same way the host reads them at boot: the `[[static]]` entries the file declares, plus the four the host infers, which chapter 200 covers, `dist/` at the public path from `dist/.snapfire-build.json`, `vendor/`, `icons/` and `styles/`. So the URLs a server answers from disk are the URLs the host answered in development and adding a `[[static]]` entry changes the deploy without anyone editing a build script. A hand-written copy list would duplicate the configuration and fall out of date.

The list on the right is derived the same way, from what the host reads at boot rather than from a directory the bundle sweeps. `app/clients/` is there when the application declares a service, because the host imports each client's document at boot and refuses to start without it. `app/generated/messages.json` is there when the application has message catalogs, because the host reads the compiled catalogs by that name and an application whose catalogs did not ship serves message keys instead of messages. The YAML files under `app/locales/` stay behind, since only the build reads them. Each `.tera` template the application holds is there at its path under the app, because the host loads every one at boot and refuses a plan naming one the tree does not hold; the walk that finds them is the host's own, `template_files`, so a partial an include names ships with the page that includes it. None of these is named in any configuration setting, which is why the list has to come from the host's own reads.

`server.prerender`, when configured, is copied beside the plan: those documents are read by the host and answered from the file, not served off disk. The directory carries `prerender.build`, so a host whose build differs from the one that prerendered renders those routes live and says so on its boot report. Run `fsr prerender` before `fsr bundle` when a page changed.

`serve/static/js/fsr` holds both spellings of every client module, `store.js` and `store.min.js`, whichever build the deployment serves. A tree is bundled on a machine whose `RELEASE_ENV` says nothing about the one it is deployed under. The two spellings are two module records to a browser, each with its own state, so a tree carrying only one of them serves a 404 to any document whose import map names the other.

A static root is copied whole, so whatever the directory holds is served. A vendored package that ships its `.d.ts` beside its `.js` puts those declarations under the route too. The browser never asks for them and the host would have served them in development just the same, but everything in a static root's directory is public.

## The binary

Every deployment runs a binary. Which one depends on whether the project has a crate.

An application with no crate, TypeScript only, gets `fsr-server` in the tree. It is the stock host and nothing else: no build tools, no dev loop, no test engine, no debug information. `fsr bundle` builds it once per FSR version into `~/.cache/snapfire/server/` and copies it into every tree after that. The first bundle needs a Rust toolchain; the rest copy from the cache.

```sh
fsr build app
fsr prerender app
fsr bundle app --out dist
```

```text
dist/fsr-server runs it
place beside it: the logging configuration
```

Copy `dist/` to the server and run the binary. It serves the `app/` directory beside it and reads `RELEASE_ENV` as `production` when nothing sets it. It refuses a configuration with `server.dev` on.

```sh
C5_SESSION__KEY=... ./fsr-server
./fsr-server --listen 0.0.0.0:8080
```

`FSR_SERVER` names a binary to use instead of the cached one.

An application with its own crate ships its own binary, built with `fsr build app` and then `cargo build --release`. The tree holds no `fsr-server` and the deploy script places the binary:

```sh
fsr build app
cargo build --release
fsr bundle app --out dist

cp target/release/snapfire_www dist/
```

A macOS app carries the same tree. `fsr package` writes it under `Contents/Resources/fsr` with the binary beside it in `Contents/MacOS`. An application with a crate ships its own binary there. One with no crate ships `fsr-desktop`, the stock host in a window. [Chapter 500](500-desktop-apps.md) covers it.

## What the tree leaves out

The tree does not hold the logging configuration, which differs per deployment. The deploy script places it:

```sh
cp fibre_logging.production.yaml dist/fibre_logging.yaml
```

`config/` does ship, whole. A tree is deployed under a `RELEASE_ENV` the bundle did not necessarily run under, so it carries every environment file in the directory rather than the ones this run happened to load. It is laid out for each of them: a file that only an overlay names, a mock client's responses or a static root a `fsr.staging.toml` adds, ships as well. An overlay that does not load stops the bundle and is named. Two overlays sending different files to one tree path are refused the same way.

## Pointing a web server at it

> [!WARNING]
> **Whatever answers `serve/` must send `.svelte` and `.vue` files as JavaScript.** A compiled component keeps its source extension in the tree, hashed or not. It holds JavaScript. The host answers these files with `text/javascript`. A web server types a file by its extension and knows neither, so nginx answers `application/octet-stream` and the browser refuses the module. `generated/islands.js` imports every component, so one refused module stops every island on the page, React ones included. Development never shows it, since the host answers there. Map both extensions to `text/javascript` in the server in front: the nested `location` in each nginx block below does it. Apache takes `AddType text/javascript .svelte .vue`. A CDN or bucket needs the content type set when the files are uploaded.

nginx serves `serve/` off disk and proxies everything else to the process:

```nginx
location ~ ^/static {
  root /excsn/apps/snapfire/www/current/serve/;
  try_files $uri $uri/ =404;

  location ~ \.(svelte|vue)$ {
    default_type text/javascript;
  }
}

location / {
  proxy_pass http://127.0.0.1:11110;
  proxy_set_header Host $host;
}
```

An application with an `app/public/` directory has its files at the top of `serve/`, `serve/robots.txt` for `/robots.txt`, so the root location tries the disk first and hands a miss to the process:

```nginx
location / {
  root /excsn/apps/snapfire/www/current/serve/;
  try_files $uri @fsr;

  location ~ \.(svelte|vue)$ {
    default_type text/javascript;
    try_files $uri @fsr;
  }
}

location @fsr {
  proxy_pass http://127.0.0.1:11110;
  proxy_set_header Host $host;
}
```

`try_files $uri` without `$uri/` matters: a directory is not a file, so `/` and `/docs/` reach the process and its pages rather than an index nginx would look for. `fsr build` refuses a file in `public/` whose path a route, a card image, `robots.txt` or the sitemap from `[crawl]` or the root icon also answers, since nginx would answer the file and development the other one.

The process still knows those routes, so it answers them when nothing is in front of it, as in a container without a web server. The two agree because both read the same configuration.

## The lab

Run `fsr bundle app --out /tmp/dist` in the storefront and look at what landed: `find /tmp/dist -name '*.tsx'` finds nothing and `find /tmp/dist/serve -type d` is the static roots the boot report listed.

Read `/tmp/dist/config/fsr.bundle.toml` and compare its `[[static]]` entries against the ones in `config/fsr.common.toml`: the routes are the same and the directories are not, because the tree's are where the files landed. Then bundle `/tmp/dist` itself into `/tmp/dist2`; `diff -r /tmp/dist /tmp/dist2` comes back empty.

Now add a route to `config/fsr.common.toml`:

```toml
[[static]]
route = "/static/downloads"
dir = "downloads"
```

Make `app/downloads/` with a file in it, bundle again and watch `serve/static/downloads` appear with no other change. Then delete `app/icons/` and bundle again: `/static/icons` is gone from the output, because the host would not infer it either.
