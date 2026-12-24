//! `fsr new`: writes the smallest application the stock host can serve, in the
//! shape [DX.md] section 1 describes. No Cargo project and no `package.json`;
//! `fsr dev` on the app directory is what runs it.

use std::path::{Path, PathBuf};

use crate::direction::{self, UseOptions};
use crate::{types, BuildError};

const TEMPLATE: &[(&str, &str)] = &[
  (".gitignore", include_str!("../templates/new/gitignore")),
  ("config/fsr.common.toml", include_str!("../templates/new/config/fsr.common.toml")),
  ("config/fsr.development.toml", include_str!("../templates/new/config/fsr.development.toml")),
  ("config/fsr.production.toml", include_str!("../templates/new/config/fsr.production.toml")),
  ("app/importmap.json", include_str!("../templates/new/app/importmap.json")),
  ("app/src/main.ts", include_str!("../templates/new/app/src/main.ts")),
  ("app/routes/layout.tsx", include_str!("../templates/new/app/routes/layout.tsx")),
  ("app/routes/page.loader.ts", include_str!("../templates/new/app/routes/page.loader.ts")),
  ("app/routes/page.tsx", include_str!("../templates/new/app/routes/page.tsx")),
  ("app/routes/not-found.tsx", include_str!("../templates/new/app/routes/not-found.tsx")),
  ("app/routes/error.tsx", include_str!("../templates/new/app/routes/error.tsx")),
  ("app/styles/app.css", include_str!("../templates/new/app/styles/app.css")),
];

/// `fsr new --terminal`: a terminal program, its root page drawn with FSR's Ink, and nothing a browser loads.
const TERMINAL_TEMPLATE: &[(&str, &str)] = &[
  (".gitignore", include_str!("../templates/new/gitignore")),
  ("config/fsr.common.toml", include_str!("../templates/new_terminal/config/fsr.common.toml")),
  ("app/routes/page.tsx", include_str!("../templates/new_terminal/app/routes/page.tsx")),
];

/// A site's stylesheet, scoped under the site's own class, since a mounted
/// site's sheets load on top of the shell's and must not restyle its page.
const SITE_STYLES: &str = include_str!("../templates/new/app/styles/site.css");

const CACHE: &str = "\n[cache]\ncapacity = 1000\nttl = \"1m\"\n";

/// A strict policy the browser reports against and never enforces. A site's
/// document is its shell's, so a site scaffold writes none.
const CSP_REPORT_ONLY: &str = "\n# Reported, not enforced. Rename the table to [document.csp] to enforce it.\n[document.csp_report_only]\ndefault-src = [\"'self'\"]\nscript-src = [\"'self'\"]\nbase-uri = [\"'none'\"]\nobject-src = [\"'none'\"]\nframe-ancestors = [\"'self'\"]\n";

#[non_exhaustive]
pub struct NewOptions {
  /// Vendors what the directions pin and fetches editor types, both of which reach the network.
  pub fetch: bool,
  /// Directions adopted after the template is written, in order, by name.
  pub with: Vec<String>,
  /// Scaffolds a shell: the configuration gains the `[sites]` table sites mount into.
  pub shell: bool,
  /// Scaffolds a site, mounted at a path and optionally linked into a shell.
  pub site: Option<SiteScaffold>,
  /// Scaffolds a terminal program: `[app] runs = "terminal"` and an Ink root page.
  pub terminal: bool,
}

impl NewOptions {
  pub fn fetch(mut self, fetch: bool) -> Self {
    self.fetch = fetch;
    self
  }

  pub fn with(mut self, with: Vec<String>) -> Self {
    self.with = with;
    self
  }

  pub fn shell(mut self, shell: bool) -> Self {
    self.shell = shell;
    self
  }

  pub fn site(mut self, site: Option<SiteScaffold>) -> Self {
    self.site = site;
    self
  }

  pub fn terminal(mut self, terminal: bool) -> Self {
    self.terminal = terminal;
    self
  }
}

/// What `fsr new --site` writes beside the app and the shell it links into.
#[non_exhaustive]
pub struct SiteScaffold {
  /// The prefix the shell mounts the site under.
  pub at: String,
  /// The site's name; the project directory's own name when absent.
  pub name: Option<String>,
  /// A shell to link into once the project is written, which writes both
  /// halves rather than the `[site]` section alone.
  pub into: Option<PathBuf>,
}

impl SiteScaffold {
  /// `SiteScaffold` with `at` and every other field at its default.
  pub fn new(at: String) -> Self {
    Self { at, name: Default::default(), into: Default::default() }
  }

  pub fn name(mut self, name: Option<String>) -> Self {
    self.name = name;
    self
  }

  pub fn into(mut self, into: Option<PathBuf>) -> Self {
    self.into = into;
    self
  }
}

impl Default for NewOptions {
  fn default() -> Self {
    Self { fetch: true, with: Vec::new(), shell: false, site: None, terminal: false }
  }
}

#[derive(Debug, Default)]
#[non_exhaustive]
pub struct Created {
  pub written: Vec<PathBuf>,
  pub vendored: Vec<(String, String, usize)>,
  pub typed: Vec<(String, String, String)>,
  /// The configuration file and the TypeScript version pinned in it.
  pub pinned: Option<(PathBuf, String)>,
  /// What the scaffold could not settle, each a line the caller prints.
  pub notes: Vec<String>,
  /// What to type next, in order.
  pub next: Vec<String>,
  /// The shell this project was linked into, when `--into` named one.
  pub linked: Option<crate::sites::Linked>,
}

/// [`create`] for `--terminal`: [`TERMINAL_TEMPLATE`], then the declarations a terminal page reads.
fn create_terminal(root: &Path, fetch: bool) -> Result<Created, BuildError> {
  let name = root.file_name().and_then(|n| n.to_str()).unwrap_or("app").to_owned();
  let app = root.join("app");
  let mut created = Created::default();
  for (path, contents) in TERMINAL_TEMPLATE {
    let path = root.join(path);
    if let Some(parent) = path.parent() {
      std::fs::create_dir_all(parent).map_err(|e| BuildError::Io(parent.to_path_buf(), e))?;
    }
    std::fs::write(&path, contents.replace("{{name}}", &name)).map_err(|e| BuildError::Io(path.clone(), e))?;
    created.written.push(path);
  }
  if fetch {
    match types::fetch(&app, false) {
      Ok(report) => {
        created.typed = report.fetched;
        created.pinned = report.pinned;
      }
      Err(e) => created.notes.push(format!("fetching types failed ({e}); run `fsr types {}`", app.display())),
    }
  } else {
    created.next.push(format!("fsr types {}", app.display()));
  }
  created.next.push(format!("fsr dev {}", app.display()));
  Ok(created)
}

/// Writes the project at `root`, whose app directory is `root/app`. Refuses a
/// `root` that already holds `app/` or `config/`, so a second run cannot
/// overwrite an application.
pub fn create(root: &Path, options: NewOptions) -> Result<Created, BuildError> {
  for occupied in ["app", "config"] {
    let path = root.join(occupied);
    if path.exists() {
      return Err(BuildError::Dev(format!("{} already exists; `fsr new` writes a fresh project", path.display())));
    }
  }
  if options.shell && options.site.is_some() {
    return Err(BuildError::Dev("a site cannot mount sites; pass --shell or --site, not both".to_owned()));
  }
  if options.terminal {
    if options.shell || options.site.is_some() || !options.with.is_empty() {
      return Err(BuildError::Dev("a terminal program serves no pages, so --terminal takes no --shell, --site or --with".to_owned()));
    }
    return create_terminal(root, options.fetch);
  }
  for direction in &options.with {
    direction::find(direction)?;
  }
  let name = root.file_name().and_then(|n| n.to_str()).unwrap_or("app").to_owned();
  let app = root.join("app");

  // Nothing is written until the section the flags ask for is known to be one
  // the host would accept, so a refused name leaves no half-made project.
  let mut site_scope: Option<(String, String)> = None;
  let site_section = match &options.site {
    Some(site) => {
      let site_name = match &site.name {
        Some(given) => given.clone(),
        None => crate::sites::name_from(&name)?,
      };
      crate::sites::check(&site_name, &site.at)?;
      site_scope = Some((site_name.clone(), site.at.clone()));
      // `--into` writes the whole `[site]`, shell path and all, once the
      // project exists; writing a partial one here would only be replaced.
      match site.into {
        Some(_) => String::new(),
        None => format!("\n[site]\nname = \"{site_name}\"\nat = \"{}\"\n", site.at),
      }
    }
    None if options.shell => "\n[sites]\npoll = \"5s\"\n".to_owned(),
    None => String::new(),
  };
  let app_section = match &site_scope {
    Some(_) => String::new(),
    None => crate::sites::name_from(&name).map(|package| format!("[app]\nname = \"{package}\"\n")).unwrap_or_default(),
  };

  let mut created = Created::default();

  let htmx = options.with.iter().any(|d| d == "htmx");
  let tailwind = options.with.iter().any(|d| d == "tailwind");
  // A site runs alone beside a shell during development, so it takes another
  // port. Its `[cache]` is the shell's once mounted.
  let (scope, home, port, cache) = match &site_scope {
    Some((site_name, at)) => (site_name.clone(), format!("{at}/"), "3001", ""),
    None => ("shell".to_owned(), "/".to_owned(), "3000", CACHE),
  };
  for (path, contents) in TEMPLATE {
    let (path, contents) = match (*path, &site_scope) {
      ("app/styles/app.css", Some((site_name, _))) => (format!("app/styles/{site_name}.css"), SITE_STYLES),
      _ => ((*path).to_owned(), *contents),
    };
    let contents = contents
      .replace("{{name}}", &name)
      .replace("{{scope}}", &scope)
      .replace("{{home}}", &home)
      .replace("{{port}}", port)
      .replace("{{cache}}", cache)
      .replace("{{site}}", &site_section)
      .replace("{{app}}", &app_section)
      .replace("{{csp}}", if site_scope.is_some() { "" } else { CSP_REPORT_ONLY })
      .replace("{{htmx_import}}", if htmx { "import htmx from \"htmx.org\";\n" } else { "" })
      .replace("{{htmx_bind_import}}", if htmx { "import { bindHtmx } from \"@snapfire/fsr/client/htmx\";\n" } else { "" })
      .replace("{{htmx_bind}}", if htmx { "bindHtmx(htmx);\n" } else { "" });
    let contents = match (tailwind && path.starts_with("app/styles/"), &site_scope) {
      (true, None) => format!("@import \"tailwindcss\";\n\n{contents}"),
      // A site's sheet joins the shell's document, whose preflight is already the base.
      (true, Some(_)) => format!("@import \"tailwindcss/theme\" layer(theme.root);\n@import \"tailwindcss/utilities\" layer(utilities);\n\n{contents}"),
      (false, _) => contents,
    };
    let path = root.join(path);
    if let Some(parent) = path.parent() {
      std::fs::create_dir_all(parent).map_err(|e| BuildError::Io(parent.to_path_buf(), e))?;
    }
    std::fs::write(&path, contents).map_err(|e| BuildError::Io(path.clone(), e))?;
    created.written.push(path);
  }

  // A direction under a site reads the shell contract for what the shell
  // already serves, so the mount is written before any direction runs.
  if let Some(site) = &options.site {
    if let Some(shell) = &site.into {
      created.linked = Some(crate::sites::link(shell, root, &site.at, site.name.as_deref())?);
    }
  }

  if !options.with.is_empty() {
    let adopted = direction::adopt(&app, &options.with, UseOptions { fetch: options.fetch, example: false })?;
    created.vendored = adopted.vendored;
    created.typed = adopted.typed;
    created.pinned = adopted.pinned;
    created.written.extend(adopted.written);
    created.notes.extend(adopted.notes);
    created.next.extend(adopted.next);
  } else if options.fetch {
    match types::fetch(&app, false) {
      Ok(report) => {
        created.typed = report.fetched;
        created.pinned = report.pinned;
        // The scaffold's own routes import `@snapfire/fsr` and `@generated/*`,
        // which are written by a build rather than by the template. The
        // `paths` that resolve every other import live in the `tsconfig.json`
        // a build writes. Without this an editor opened on a fresh project
        // reports four unresolved imports that are not wrong.
        match generate(&app) {
          Ok(written) => created.written.extend(written),
          Err(e) => created.notes.push(format!("writing the generated modules failed ({e}); run `fsr build {}`", app.display())),
        }
      }
      Err(e) => created.notes.push(format!("fetching types failed ({e}); run `fsr types {}`", app.display())),
    }
  } else {
    created.next.push(format!("fsr types {}", app.display()));
    created.next.push(format!("fsr build {}", app.display()));
  }
  if options.with.is_empty() {
    created.next.push(format!("fsr use {} react      # only if the application wants React; also vue, elements, htmx, tailwind, tera or mdx", app.display()));
  }
  created.next.push(format!("fsr dev {}", app.display()));

  Ok(created)
}

/// `generated/`, `tsconfig.json`, `tsconfig.build.json` and `tsconfig.browser.json`, which is what the
/// editor resolves imports through. The bundler is not run: `dist/` is what
/// serving needs and `fsr dev` writes it.
pub(crate) fn generate(app: &Path) -> Result<Vec<PathBuf>, BuildError> {
  let built = crate::build(app, &crate::Options::beside(app))?;
  crate::write(app, &built)
}
