# snapfire_fsr_migrate

[![Crates.io](https://img.shields.io/crates/v/snapfire_fsr_migrate.svg)](https://crates.io/crates/snapfire_fsr_migrate)
[![Docs.rs](https://docs.rs/snapfire_fsr_migrate/badge.svg)](https://docs.rs/snapfire_fsr_migrate)
[![License: MPL-2.0](https://img.shields.io/badge/License-MPL%202.0-brightgreen.svg)](https://opensource.org/licenses/MPL-2.0)

Rewrites an application written for Next.js, SvelteKit, Nuxt or Ink into a SnapFire FSR application, and names each line it left for a person.

It moves routes, layouts and API handlers into FSR's `app/routes/` layout. It turns data fetching into route loaders and head tags into a loader's `meta`. It writes a promise chain in an async function, `await p.then(f).catch(g)`, with `await` and `try`. It carries public environment variables, scripts and ESLint settings across. Whatever it cannot rewrite stays as it was, with a note giving the file and line and saying why.

Most applications never depend on this crate. `fsr migrate` is built on it:

```sh
fsr migrate ./my-next-app ./my-fsr-app
```

Use the crate directly when you build your own tooling around migration.

## What it reads

| Framework | Detected by | Components rendered with |
| --- | --- | --- |
| Next.js App Router | `next` in `package.json` and an `app/` or `src/app/` directory | React |
| Next.js Pages Router | `next` in `package.json` and only a `pages/` or `src/pages/` directory | React |
| SvelteKit | `@sveltejs/kit` in `package.json` | Svelte |
| Nuxt | `nuxt` in `package.json` | Vue |
| Ink | `ink` in `package.json` | React, as a terminal app |

## Using the crate

Nothing here touches the disk. The input and the output are `Tree`s of files by path, so a caller reads a directory into one and writes the result back out.

```rust
use snapfire_fsr_migrate::{migrate, Tree};

let mut input = Tree::new();
input.insert("package.json", r#"{ "dependencies": { "next": "latest" } }"#);
input.insert("app/page.tsx", "export default function Page() {\n  return <main>Hello</main>;\n}\n");

let (output, report) = migrate(&input);
for path in output.paths() {
  println!("wrote {path}");
}
for note in &report.notes {
  println!("note {}:{}: {}", note.file, note.line, note.message);
}
for command in &report.commands {
  println!("next {command}");
}
```

The `Report` says which framework it detected and which passes ran. It lists the notes, the packages the output still imports with the version ranges `package.json` asked for, the commands to run in the migrated project and the tables to add to `config/fsr.common.toml`.

`Report::results(app)` is the text of `migration_results.md` (`RESULTS_FILE`): the notes by file and line, each file in `Report::removed` with why it was left out and the commands to run next. `fsr migrate` writes it at the root of the new project.

The last pass leaves out what the migrated project could not use. A script that imports a package the map marks `absent` goes, with each script that imports one of those. A vitest test becomes a spec: `x.test.ts` is renamed `x.spec.ts` and imports from `@snapfire/fsr/client/testing`. It moves when every name, every `vi` member and every matcher it uses is one a spec has (`TESTING_NAMES`, `VI_MEMBERS` and `MATCHERS`). One that uses anything else goes. So does one that imports a module only a host or a terminal program has, directly or through a script it imports, since a spec cannot load it. A script whose every importer went goes with them.

`lift` runs the passes that apply to any FSR application on their own, such as moving what a component awaits while it renders into the route's loader. `relayout` moves an FSR project from the old client imports onto `@snapfire/fsr/client` and `@snapfire/fsr/host`. It reads which members the browser has, which module exports a type and which files hold a body from the tables the build reads. Its report has a note for each thing the old standard module had that no module has now. One is a member an application writes in the platform's own spelling, such as `intl.number` for `new Intl.NumberFormat(locale, options).format(n)`. The other is a type no module exports, whose import it leaves as it was.

## Limits

It reads ES modules only. When a page, a layout, a route handler or a file they import is CommonJS, nothing is migrated: `report.refusals` names each such file and the line that shows it. `next.config.js` and a server entry beside the application are not migrated, so CommonJS there is not refused.

A migrated application still has to build. `fsr check` builds and typechecks it, and that is where the build names any component it leaves to the browser.

## More information

* [Moving an application from Next.js](https://github.com/excsn/snapfire/blob/main/fsr/docs/guide/112-moving-an-application-from-nextjs.md) walks through the command, where each file goes and what to run next.
* [Moving an application from SvelteKit](https://github.com/excsn/snapfire/blob/main/fsr/docs/guide/113-moving-an-application-from-sveltekit.md) and [from Nuxt](https://github.com/excsn/snapfire/blob/main/fsr/docs/guide/114-moving-an-application-from-nuxt.md) do the same for those two.
* [`fsr migrate` in the CLI](https://github.com/excsn/snapfire/blob/main/fsr/cli/README.md) lists the command beside the rest of `fsr`.

## License

MPL-2.0.
