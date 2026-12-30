//! Next.js App Router: the file layout, then the root layout's document.

use std::collections::BTreeMap;

use oxc_allocator::{Allocator, CloneIn};
use oxc_ast::ast::{self as js, ArrayExpressionElement, BindingPattern, Declaration, ExportDefaultDeclarationKind, Expression, ImportDeclarationSpecifier, JSXAttributeItem, JSXAttributeName, JSXAttributeValue, ObjectPropertyKind, PropertyKey, Statement, UnaryOperator};
use oxc_ast_visit::{walk, Visit};
use oxc_span::GetSpan;

use snapfire_fsr_core::context::route_files;
use crate::edit::Edits;
use crate::items::{drop_named_import, line_range};
use crate::relocate::{dirname, find, normalize, relocate, Aliases};
use crate::syntax::{decode_entities, export_ident, import_specifiers, jsx_ident, key_value, lossy, parse};
use crate::{Pass, Report, Tree};

pub(crate) fn app_passes() -> Vec<Box<dyn Pass>> {
  vec![Box::new(Layout), Box::new(Document), Box::new(Metadata)]
}

/// Files that configure Next or the tooling around it and have no place in an
/// FSR application.
const TOOLING: &[&str] = &[
  "package.json",
  "package-lock.json",
  "yarn.lock",
  "pnpm-lock.yaml",
  "pnpm-workspace.yaml",
  "bun.lockb",
  "bun.lock",
  "tsconfig.json",
  "jsconfig.json",
  "next-env.d.ts",
  "vercel.json",
  "netlify.toml",
  "Dockerfile",
  "README.md",
  "LICENSE",
  "LICENSE.md",
];

const TOOLING_STEMS: &[&str] = &["next.config", "postcss.config", "tailwind.config", "eslint.config", "prettier.config", "jest.config", "jest.setup", "vitest.setup", "setupTests", "vitest.config", "playwright.config", "cypress.config", "babel.config", "docker-compose", "instrumentation", "sentry.client.config", "sentry.server.config", "sentry.edge.config"];

/// A file at the source's root is carried over only when it is code or a
/// stylesheet; the rest there configures something other than the application.
const STYLESHEETS: &[&str] = &[".css", ".scss", ".sass"];

const TEST_DIRS: &[&str] = &["__tests__", "tests", "test", "e2e", "cypress", "playwright"];

/// Moves the App Router tree to `app/routes/`, `public/` to `app/public/`,
/// tests to `app/tests/` and every other source to `app/src/`, rewriting
/// imports to follow.
struct Layout;

impl Pass for Layout {
  fn name(&self) -> &'static str {
    "next-layout"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let root = if tree.paths().any(|p| p.starts_with("src/app/")) { "src/" } else { "" };
    let app = format!("{root}app/");
    read_packages(tree, report);
    let mut moves = BTreeMap::new();
    for path in tree.paths() {
      if let Some(rest) = path.strip_prefix(&app) {
        if let Some(to) = route_path(path, rest, report) {
          moves.insert(path.to_owned(), to);
        }
      } else if let Some(rest) = path.strip_prefix("public/") {
        moves.insert(path.to_owned(), format!("app/public/{rest}"));
      } else if let Some(to) = source_path(path, root, report) {
        if to.strip_prefix("app/src/pages/").is_some_and(|rest| !rest.starts_with("_") && crate::syntax::is_script(rest)) {
          report.note(path, 0, "a Pages Router page beside the App Router: `fsr migrate` carries the App Router's routes, so this one serves nothing until it is moved under `app/routes/`");
        }
        moves.insert(path.to_owned(), to);
      }
    }
    *tree = relocate(tree, &moves, &Aliases::read(tree), report);
  }
}

pub(crate) fn read_packages(tree: &Tree, report: &mut Report) {
  read_packages_but(tree, report, &["next", "react", "react-dom"]);
}

/// The input's `dependencies` into the report, leaving out `provided`, what FSR supplies itself, and tooling.
pub(crate) fn read_packages_but(tree: &Tree, report: &mut Report, provided: &[&str]) {
  let Some(package) = tree.text("package.json").and_then(|t| serde_json::from_str::<serde_json::Value>(t).ok()) else { return };
  let Some(deps) = package.get("dependencies").and_then(|d| d.as_object()) else { return };
  for (name, range) in deps {
    if provided.contains(&name.as_str()) || is_tooling(name) {
      continue;
    }
    report.packages.insert(name.clone(), range.as_str().unwrap_or_default().to_owned());
  }
}

/// A package a build uses and a page never imports, which some applications
/// list under `dependencies` all the same.
fn is_tooling(name: &str) -> bool {
  const TOOLS: &[&str] = &["typescript", "tailwindcss", "postcss", "autoprefixer", "eslint", "prettier", "sass", "prisma", "dotenv", "ts-node", "tsx"];
  const PREFIXES: &[&str] = &["@types/", "@tailwindcss/", "eslint-", "@eslint/", "prettier-", "postcss-", "@next/eslint", "@next/bundle-analyzer"];
  TOOLS.contains(&name) || PREFIXES.iter().any(|p| name.starts_with(p))
}

/// Where `path`, at `rest` under the App Router directory, goes.
fn route_path(path: &str, rest: &str, report: &mut Report) -> Option<String> {
  let (dirs, file) = rest.rsplit_once('/').map(|(d, f)| (d, f)).unwrap_or(("", rest));
  let stem = file.split('.').next().unwrap_or(file);
  if file.contains(".test.") || file.contains(".spec.") {
    return Some(format!("app/tests/{rest}"));
  }
  if dirs.is_empty() && file == "favicon.ico" {
    return Some("app/icons/favicon.ico".to_owned());
  }
  match stem {
    "opengraph-image" | "twitter-image" if crate::syntax::is_script(file) => {}
    "icon" | "apple-icon" | "opengraph-image" | "twitter-image" | "sitemap" | "robots" | "manifest" => {
      report.note(path, 0, format!("Next's `{stem}` metadata file has no FSR counterpart yet; kept beside the route"));
    }
    "template" => report.note(path, 0, "Next's `template` has no FSR counterpart: a layout already keeps its DOM across navigations"),
    "global-error" => report.note(path, 0, "Next's `global-error` has no FSR counterpart: `routes/error.tsx` answers every route"),
    "default" if dirs.split('/').any(|d| d.starts_with('@')) => {
      report.note(path, 0, "a slot's `default` is the children of `<Slot name>` in FSR, the region's fallback");
    }
    _ => {}
  }
  let mut mapped = Vec::new();
  for dir in dirs.split('/').filter(|d| !d.is_empty()) {
    if let Some(slot) = dir.strip_prefix('@') {
      mapped.push("slots".to_owned());
      mapped.push(slot.to_owned());
    } else {
      if dir.starts_with("(.)") || dir.starts_with("(..)") || dir.starts_with("(...)") {
        report.note(path, 0, format!("`{dir}` intercepts a route; FSR intercepts with `page.<slot>.tsx` beside the target's page"));
      }
      mapped.push(segment(path, dir, report));
    }
  }
  mapped.push(file.to_owned());
  Some(format!("app/routes/{}", mapped.join("/")))
}

/// The directory `dir` of a Next route as FSR's, with a note on what a catch-all means there.
pub(crate) fn segment(path: &str, dir: &str, report: &mut Report) -> String {
  if let Some(name) = dir.strip_prefix("[[...").and_then(|rest| rest.strip_suffix("]]")) {
    report.note(path, 0, format!("`{dir}` is an optional catch-all; it is `[...{name}]` now, which needs at least one segment, so write a second page for the path without one. `params.{name}` is one string, `a/b`, where Next gives an array"));
    return format!("[...{name}]");
  }
  if let Some(name) = dir.strip_prefix("[...").and_then(|rest| rest.strip_suffix(']')) {
    report.note(path, 0, format!("`{dir}` matches as it did; `params.{name}` is one string, `a/b`, where Next gives an array"));
  }
  dir.to_owned()
}

/// Where `path`, outside the App Router directory and `public/`, goes:
/// `None` for Next's own configuration and tooling.
pub(crate) fn source_path(path: &str, root: &str, report: &mut Report) -> Option<String> {
  let file = path.rsplit('/').next().unwrap_or(path);
  let top_level = !path.contains('/');
  if top_level && (TOOLING.contains(&file) || TOOLING_STEMS.iter().any(|s| file.starts_with(&format!("{s}.")))) {
    if file.starts_with("tailwind.config.") {
      report.note(path, 0, "Tailwind's configuration is not carried over; FSR compiles Tailwind from the CSS it finds");
    }
    return None;
  }
  if path.split('/').any(|p| p.starts_with('.') || p == "node_modules") {
    if file.starts_with(".env") {
      report.note(".env*", 0, "environment files are not carried over; a value a page reads goes under `[public]` in `config/fsr.common.toml`");
    }
    return None;
  }
  let inner = path.strip_prefix(root).unwrap_or(path);
  // `i18n.json` is next-translate's settings, which the pass that moves its messages reads and then leaves out.
  if !inner.contains('/') && !crate::syntax::is_script(inner) && !inner.ends_with(".d.ts") && !STYLESHEETS.iter().any(|e| inner.ends_with(e)) && inner != "i18n.json" {
    return None;
  }
  if inner.split('/').next().is_some_and(|d| TEST_DIRS.contains(&d)) && inner.contains('/') {
    return Some(format!("app/tests/{}", inner.split_once('/').map(|(_, r)| r).unwrap_or(inner)));
  }
  // Next 16 names it `proxy.ts`.
  if inner == route_files::MIDDLEWARE || matches!(inner, "middleware.js" | "proxy.ts" | "proxy.js") {
    report.note(path, 0, "Next's middleware takes a `NextRequest`; FSR's `middleware.ts` takes the request context with `next` and answers a `Response`, its own or the route's");
    return Some(format!("app/{}", inner.replace("proxy", "middleware")));
  }
  Some(format!("app/src/{inner}"))
}

/// The root layout's `<html>` and `<body>`, which FSR's host writes itself:
/// `<html>` becomes a fragment and `<body>` a `<div>` keeping its attributes.
/// `<head>` is taken out with a note, since a route's head comes from its
/// loader's `meta`.
pub(crate) struct Document;

impl Pass for Document {
  fn name(&self) -> &'static str {
    "next-document"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let layouts: Vec<String> = tree.paths().filter(|p| p.starts_with("app/routes/") && ["tsx", "jsx", "js", "ts"].iter().any(|e| p.ends_with(&format!("/layout.{e}")))).map(str::to_owned).collect();
    let mut targets: Vec<String> = Vec::new();
    for layout in layouts {
      let exported = tree.text(&layout).and_then(|text| default_import(tree, &layout, text));
      for path in std::iter::once(layout).chain(exported) {
        if !targets.contains(&path) {
          targets.push(path);
        }
      }
    }
    for path in targets {
      unwrap_document(tree, path, report);
    }
  }
}

/// The module whose default export `path` re-exports as its own: `export { default } from "x"` or `import L from "x"; export default L`.
fn default_import(tree: &Tree, path: &str, text: &str) -> Option<String> {
  let allocator = Allocator::default();
  let parsed = parse(&allocator, path, text).ok()?;
  let source = |name: &str| {
    parsed.body().iter().find_map(|item| match item {
      Statement::ImportDeclaration(import) if import_specifiers(import).iter().any(|s| matches!(s, ImportDeclarationSpecifier::ImportDefaultSpecifier(d) if d.local.name == name)) => Some(lossy(import.source.value)),
      _ => None,
    })
  };
  let named = |specifiers: &[js::ExportSpecifier], src: Option<&js::StringLiteral>| {
    specifiers.iter().find_map(|n| {
      let is_default = export_ident(&n.exported) == Some("default");
      let orig = export_ident(&n.local)?.to_owned();
      match (src, is_default) {
        (Some(src), true) if orig == "default" => Some(lossy(src.value)),
        (None, true) => source(&orig),
        _ => None,
      }
    })
  };
  let spec = parsed.body().iter().find_map(|item| match item {
    Statement::ExportNamedDeclaration(export) => named(&export.specifiers, None),
    Statement::ExportFromDeclaration(export) => named(&export.specifiers, Some(&export.source)),
    Statement::ExportDefaultDeclaration(e) => match &e.declaration {
      ExportDefaultDeclarationKind::Identifier(id) => source(&id.name),
      _ => None,
    },
    _ => None,
  })?;
  let base = match spec.strip_prefix("@src/") {
    Some(rest) => format!("app/src/{rest}"),
    None if spec.starts_with('.') => normalize(dirname(path), &spec)?,
    None => return None,
  };
  find(tree, &base).map(|(found, _)| found)
}

fn unwrap_document(tree: &mut Tree, path: String, report: &mut Report) {
  let Some(text) = tree.text(&path).map(str::to_owned) else { return };
  let allocator = Allocator::default();
  let Ok(parsed) = parse(&allocator, &path, &text) else { return };
  let mut find = Elements { allocator: &allocator, found: Vec::new() };
  find.visit_program(&parsed.program);
  let mut edits = Edits::default();
  for element in &find.found {
    let Some((name, _)) = jsx_ident(&element.opening_element.name) else { continue };
    let open = parsed.range(element.opening_element.span);
    let close = element.closing_element.as_ref().map(|c| parsed.range(c.span));
    match name {
      "html" => {
        if let Some(lang) = attribute(&element.opening_element, "lang").filter(|l| l != "en") {
          report.note(&path, parsed.line(element.span), format!("`<html lang=\"{lang}\">`: FSR writes `lang` from the request's locale, `[locales]` in `config/fsr.common.toml`"));
        }
        edits.replace(open, "<>");
        if let Some(close) = close {
          edits.replace(close, "</>");
        }
      }
      "body" => {
        let tag = &text[parsed.range(element.opening_element.span)];
        edits.replace(open.start..open.start + "<body".len(), "<div");
        if tag.ends_with("/>") {
          continue;
        }
        if let Some(close) = close {
          edits.replace(close, "</div>");
        }
      }
      "head" => {
        report.note(&path, parsed.line(element.span), "the root layout's `<head>` was taken out; a route's head comes from its loader's `meta`");
        edits.replace(parsed.range(element.span), "");
      }
      _ => {}
    }
  }
  if !edits.is_empty() {
    tree.insert(path, edits.apply(&text));
  }
}

/// A page's or a layout's literal `metadata` export, moved to the loader
/// beside it as `meta`: `title` and `description` carried over, a title's
/// `default` taken as the title. Every other field is a note.
struct Metadata;

impl Pass for Metadata {
  fn name(&self) -> &'static str {
    "next-metadata"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let modules: Vec<String> = tree
      .paths()
      .filter(|p| p.starts_with("app/routes/"))
      .filter(|p| {
        let file = p.rsplit('/').next().unwrap_or(p);
        ["page.", "layout."].iter().any(|s| file.starts_with(s)) && file.matches('.').count() == 1
      })
      .map(str::to_owned)
      .collect();
    for path in modules {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      let allocator = Allocator::default();
      let Ok(parsed) = parse(&allocator, &path, &text) else { continue };
      for item in parsed.body() {
        let Statement::ExportDeclaration(export) = item else { continue };
        let Declaration::VariableDeclaration(var) = &export.declaration else { continue };
        let Some(decl) = var.declarations.first() else { continue };
        let BindingPattern::BindingIdentifier(name) = &decl.id else { continue };
        if name.name != "metadata" {
          continue;
        }
        let line = parsed.line(item.span());
        let Some(Expression::ObjectExpression(object)) = decl.init.as_ref().map(strip) else {
          report.note(&path, line, "`metadata` is not an object literal, so it was left in place");
          continue;
        };
        let mut fields = Vec::new();
        let mut written = false;
        for prop in &object.properties {
          let kv = match prop {
            ObjectPropertyKind::ObjectProperty(kv) => kv,
            ObjectPropertyKind::MethodProperty(_) => continue,
            ObjectPropertyKind::SpreadProperty(_) => {
              report.note(&path, line, "a spread in `metadata` was not carried over");
              continue;
            }
          };
          if kv.shorthand || kv.key.is_computed() {
            continue;
          }
          let key = match &kv.key {
            PropertyKey::StaticIdentifier(i) => i.name.to_string(),
            PropertyKey::StaticStringLiteral(s) | PropertyKey::StringLiteral(s) => lossy(s.value),
            _ => continue,
          };
          match (key.as_str(), strip(&kv.value)) {
            ("title" | "description", value) if literal(value) => fields.push(format!("{key}: {}", &text[parsed.range(value.span())])),
            ("title", Expression::ObjectExpression(title)) => {
              for part in &title.properties {
                let Some((k, value)) = key_value(part) else { continue };
                match k {
                  "default" if literal(value) => fields.push(format!("title: {}", &text[parsed.range(value.span())])),
                  "template" => report.note(&path, line, format!("the title template {} goes in `config/fsr.common.toml` as `[document] title_template`, `%s` written `{{page}}`", &text[parsed.range(value.span())])),
                  "absolute" => report.note(&path, line, "an absolute title is `absolute: true` beside the title in `meta`"),
                  _ => {}
                }
              }
            }
            ("alternates" | "openGraph" | "twitter" | "robots" | "authors" | "facebook" | "other", value) if constant(value) => {
              written = true;
              fields.push(format!("{key}: {}", &text[parsed.range(value.span())]));
            }
            ("alternates" | "openGraph" | "twitter" | "robots" | "authors" | "facebook" | "other", _) => {
              report.note(&path, line, format!("`metadata.{key}` reads a value from the module, so it was not carried over; `meta` can write it through `fromNextMetadata` once the loader has the value"));
            }
            _ => report.note(&path, line, format!("`metadata.{key}` was not carried over; `meta` writes other head elements through `head` and the helpers in `@snapfire/fsr/head`")),
          }
        }
        let (dir, file) = path.rsplit_once('/').unwrap_or(("", &path));
        let kind = if file.starts_with("page.") { "page" } else { "layout" };
        let loader = format!("{dir}/{kind}{}", route_files::LOADER_ENDING);
        let meta = match written {
          true => format!("export const meta = () => fromNextMetadata({{ {} }});\n", fields.join(", ")),
          false => format!("export const meta = () => ({{ {} }});\n", fields.join(", ")),
        };
        let loader_text = match tree.text(&loader) {
          Some(existing) if existing.contains("export const meta") => {
            report.note(&path, line, "the loader already exports `meta`, so `metadata` was left in place");
            continue;
          }
          Some(existing) if written => crate::meta::with_head_import(&format!("{}\n{meta}", existing.trim_end_matches('\n').to_owned() + "\n")),
          Some(existing) => format!("{}\n{meta}", existing.trim_end_matches('\n').to_owned() + "\n"),
          None if written => format!("import {{ fromNextMetadata }} from \"@snapfire/fsr/head\";\n\n{meta}"),
          None => meta,
        };
        let mut edits = Edits::default();
        edits.replace(line_range(&text, parsed.range(item.span())), "");
        let mut page = edits.apply(&text);
        if let Some(stripped) = drop_named_import(&page, "next", "Metadata") {
          page = stripped;
        }
        tree.insert(loader, loader_text);
        tree.insert(path.clone(), crate::items::tidy(&page));
        break;
      }
    }
  }
}

fn strip<'e, 'a>(e: &'e Expression<'a>) -> &'e Expression<'a> {
  match e {
    Expression::ParenthesizedExpression(p) => strip(&p.expression),
    Expression::TSAsExpression(a) => strip(&a.expression),
    Expression::TSSatisfiesExpression(s) => strip(&s.expression),
    other => other,
  }
}

/// A value written out whole: literals, templates with no holes and arrays and objects of them.
fn constant(e: &Expression) -> bool {
  match strip(e) {
    Expression::StringLiteral(_) | Expression::NumericLiteral(_) | Expression::BooleanLiteral(_) | Expression::NullLiteral(_) => true,
    Expression::TemplateLiteral(t) => t.expressions.is_empty(),
    Expression::UnaryExpression(u) if u.operator == UnaryOperator::UnaryNegation => matches!(strip(&u.argument), Expression::NumericLiteral(_)),
    Expression::ArrayExpression(a) => a.elements.iter().all(|e| match e {
      ArrayExpressionElement::Elision(_) | ArrayExpressionElement::SpreadElement(_) => false,
      other => constant(other.to_expression()),
    }),
    Expression::ObjectExpression(o) => o.properties.iter().all(|p| match p {
      ObjectPropertyKind::ObjectProperty(p) => {
        !p.shorthand && !p.key.is_computed() && matches!(p.key, PropertyKey::StaticIdentifier(_) | PropertyKey::StaticStringLiteral(_) | PropertyKey::StringLiteral(_) | PropertyKey::StaticNumericLiteral(_) | PropertyKey::NumericLiteral(_)) && constant(&p.value)
      }
      ObjectPropertyKind::MethodProperty(_) | ObjectPropertyKind::SpreadProperty(_) => false,
    }),
    _ => false,
  }
}

/// A string written out: a literal or a template with no holes.
fn literal(e: &Expression) -> bool {
  match strip(e) {
    Expression::StringLiteral(_) => true,
    Expression::TemplateLiteral(t) => t.expressions.is_empty(),
    _ => false,
  }
}

fn attribute(opening: &js::JSXOpeningElement, name: &str) -> Option<String> {
  opening.attributes.iter().find_map(|a| match a {
    JSXAttributeItem::Attribute(attr) => match (&attr.name, &attr.value) {
      (JSXAttributeName::Identifier(n), Some(JSXAttributeValue::StringLiteral(s))) if n.name == name => Some(decode_entities(&lossy(s.value))),
      _ => None,
    },
    _ => None,
  })
}

struct Elements<'a> {
  allocator: &'a Allocator,
  found: Vec<js::JSXElement<'a>>,
}

impl<'a> Visit<'a> for Elements<'_> {
  fn visit_jsx_element(&mut self, n: &js::JSXElement<'a>) {
    if let Some((name, _)) = jsx_ident(&n.opening_element.name) {
      if ["html", "body", "head"].contains(&name) {
        self.found.push(n.clone_in(self.allocator));
      }
    }
    walk::walk_jsx_element(self, n);
  }
}

#[cfg(test)]
mod tests {
  use crate::{migrate, Source, Tree};

  fn tree(files: &[(&str, &str)]) -> Tree {
    let mut t = Tree::new();
    for (p, s) in files {
      t.insert(*p, *s);
    }
    t
  }

  #[test]
  fn an_app_router_tree_moves_under_routes_and_its_imports_follow() {
    let input = tree(&[
      ("package.json", r#"{ "dependencies": { "next": "latest", "react": "19", "clsx": "^2", "typescript": "5", "tailwindcss": "4", "@tailwindcss/postcss": "4", "autoprefixer": "10" } }"#),
      ("next.config.js", "module.exports = {};\n"),
      ("app/page.tsx", "import Nav from \"../components/nav\";\nexport default function Page() { return <Nav />; }\n"),
      ("app/@modal/page.tsx", "export default function M() { return null; }\n"),
      ("app/blog/[slug]/page.tsx", "export default function P() { return null; }\n"),
      ("components/nav.tsx", "import clsx from \"clsx\";\nexport default function Nav() { return <nav className={clsx(\"a\")} />; }\n"),
      ("public/logo.svg", "<svg/>"),
      ("app/blog/[slug]/page.test.tsx", "test(\"renders\", () => {});\n"),
    ]);
    let (out, report) = migrate(&input);
    assert_eq!(report.source, Some(Source::NextApp));
    let paths: Vec<&str> = out.paths().collect();
    assert_eq!(paths, ["app/public/logo.svg", "app/routes/blog/[slug]/page.tsx", "app/routes/page.tsx", "app/routes/slots/modal/page.tsx", "app/src/components/nav.tsx", "app/tests/blog/[slug]/page.spec.tsx"]);
    assert!(out.text("app/routes/page.tsx").unwrap().starts_with("import Nav from \"../src/components/nav\";"));
    assert_eq!(report.packages.keys().collect::<Vec<_>>(), ["clsx"]);
  }

  #[test]
  fn generate_metadata_moves_to_the_loader_however_it_is_declared() {
    for page in ["export async function generateMetadata() {\n  return { title: \"a\" };\n}\nexport default function Page() { return null; }\n", "export const generateMetadata = async () => ({ title: \"a\" });\nexport default function Page() { return null; }\n"] {
      let input = tree(&[("package.json", r#"{ "dependencies": { "next": "latest" } }"#), ("app/page.tsx", page)]);
      let (out, report) = migrate(&input);
      assert!(out.text("app/routes/page.loader.ts").is_some_and(|l| l.contains("return fromNextMetadata({ title: \"a\" });")), "{page}: {:?}", out.text("app/routes/page.loader.ts"));
      assert!(!out.text("app/routes/page.tsx").unwrap().contains("generateMetadata"), "{page}");
      assert!(report.notes.is_empty(), "{page}: {:?}", report.notes);
    }
  }

  #[test]
  fn a_pages_router_page_beside_the_app_router_is_noted() {
    let page = "export default function Page() { return <p>a</p>; }\n";
    let (_, report) = migrate(&tree(&[("package.json", r#"{ "dependencies": { "next": "latest" } }"#), ("app/page.tsx", page), ("pages/home/index.tsx", page), ("pages/_app.tsx", page)]));
    let noted: Vec<&str> = report.notes.iter().filter(|note| note.message.starts_with("a Pages Router page")).map(|note| note.file.as_str()).collect();
    assert_eq!(noted, ["pages/home/index.tsx"]);
  }

  #[test]
  fn metadata_without_a_loader_is_typed_by_its_route() {
    let page = "export async function generateMetadata({ params }: { params: Promise<{ slug: string }> }) {\n  const { slug } = await params;\n  return { title: slug };\n}\nexport default function Page() { return <p>a</p>; }\n";
    let (out, _) = migrate(&tree(&[("package.json", r#"{ "dependencies": { "next": "latest" } }"#), ("app/blog/[slug]/page.tsx", page)]));
    let loader = out.text("app/routes/blog/[slug]/page.loader.ts").unwrap();
    assert!(loader.contains("MetaCtx<{}, \"/blog/{slug}\">"), "{loader}");
  }

  #[test]
  fn environment_files_are_one_note() {
    let input = tree(&[
      ("package.json", r#"{ "dependencies": { "next": "latest" } }"#),
      ("app/page.tsx", "export default function Page() { return null; }\n"),
      (".env", "A=1\n"),
      (".env.production", "A=2\n"),
      (".env.development", "A=3\n"),
    ]);
    let (_, report) = migrate(&input);
    let env: Vec<_> = report.notes.iter().filter(|n| n.message.starts_with("environment files")).collect();
    assert_eq!(env.len(), 1, "{:?}", report.notes);
    assert_eq!(env[0].file, ".env*");
  }

  #[test]
  fn a_src_app_tree_moves_the_same_way() {
    let input = tree(&[
      ("package.json", r#"{ "dependencies": { "next": "latest" } }"#),
      ("src/app/page.tsx", "import { x } from \"@/lib/x\";\n"),
      ("src/lib/x.ts", "export const x = 1;\n"),
      ("tsconfig.json", "{ \"compilerOptions\": { \"paths\": { \"@/*\": [\"./src/*\"] } } }"),
    ]);
    let (out, _) = migrate(&input);
    assert_eq!(out.text("app/routes/page.tsx").unwrap(), "import { x } from \"@src/lib/x\";\n");
    assert!(out.contains("app/src/lib/x.ts"));
  }

  #[test]
  fn a_literal_metadata_export_becomes_the_loaders_meta() {
    let input = tree(&[
      ("package.json", r#"{ "dependencies": { "next": "latest" } }"#),
      (
        "app/about/page.tsx",
        "import type { Metadata } from \"next\";\n\nexport const metadata: Metadata = {\n  title: { default: \"About\", template: \"%s | Acme\" },\n  description: \"Who we are\",\n  openGraph: { title: \"About\" },\n};\n\nexport default function About() {\n  return <p>about</p>;\n}\n",
      ),
    ]);
    let (out, report) = migrate(&input);
    assert_eq!(out.text("app/routes/about/page.loader.ts").unwrap(), "import { fromNextMetadata } from \"@snapfire/fsr/head\";\n\nexport const meta = () => fromNextMetadata({ title: \"About\", description: \"Who we are\", openGraph: { title: \"About\" } });\n");
    assert_eq!(out.text("app/routes/about/page.tsx").unwrap(), "export default function About() {\n  return <p>about</p>;\n}\n");
    let notes: Vec<String> = report.notes.iter().map(|n| n.message.clone()).collect();
    assert_eq!(notes.len(), 1, "{notes:?}");
  }

  #[test]
  fn a_literal_metadata_s_head_fields_are_written_through_from_next_metadata_and_a_value_read_from_the_module_is_a_note() {
    let input = tree(&[
      ("package.json", r#"{ "dependencies": { "next": "latest" } }"#),
      (
        "app/page.tsx",
        "import cover from \"./cover.png\";\n\nexport const metadata = {\n  title: \"Home\",\n  robots: { index: false, follow: true },\n  facebook: { appId: \"12\" },\n  other: { rank: 3 },\n  twitter: { images: [cover.src] },\n  icons: { icon: \"/i.png\" },\n};\n\nexport default function Home() {\n  return <p>home</p>;\n}\n",
      ),
    ]);
    let (out, report) = migrate(&input);
    assert_eq!(out.text("app/routes/page.loader.ts").unwrap(), "import { fromNextMetadata } from \"@snapfire/fsr/head\";\n\nexport const meta = () => fromNextMetadata({ title: \"Home\", robots: { index: false, follow: true }, facebook: { appId: \"12\" }, other: { rank: 3 } });\n");
    let notes: Vec<String> = report.notes.iter().map(|n| n.message.clone()).collect();
    assert!(notes.iter().any(|n| n.contains("`metadata.twitter` reads a value from the module")), "{notes:?}");
    assert!(notes.iter().any(|n| n.contains("`metadata.icons` was not carried over")), "{notes:?}");
    assert!(!notes.iter().any(|n| n.contains("robots")), "{notes:?}");
  }

  #[test]
  fn a_layout_component_a_route_layout_exports_loses_html_and_its_body_becomes_a_div() {
    let base = "export default function BaseLayout({ children }) {\n  return (\n    <html lang=\"en\">\n      <body className=\"shell\">{children}</body>\n    </html>\n  );\n}\n";
    for layout in ["import BaseLayout from \"../../components/BaseLayout\";\n\nexport default BaseLayout;\n", "export { default } from \"../../components/BaseLayout\";\n"] {
      let input = tree(&[
        ("package.json", r#"{ "dependencies": { "next": "latest" } }"#),
        ("components/BaseLayout.tsx", base),
        ("app/[locale]/layout.tsx", layout),
        ("app/[locale]/page.tsx", "export default function Home() {\n  return <p>home</p>;\n}\n"),
      ]);
      let (out, _) = migrate(&input);
      assert_eq!(
        out.text("app/src/components/BaseLayout.tsx").unwrap(),
        "export default function BaseLayout({ children }) {\n  return (\n    <>\n      <div className=\"shell\">{children}</div>\n    </>\n  );\n}\n",
        "{layout}"
      );
    }
  }

  #[test]
  fn the_root_layout_loses_html_and_head_and_its_body_becomes_a_div() {
    let input = tree(&[
      ("package.json", r#"{ "dependencies": { "next": "latest" } }"#),
      (
        "app/layout.tsx",
        "export default function RootLayout({ children }) {\n  return (\n    <html lang=\"fr\">\n      <head><link rel=\"icon\" href=\"/x.png\" /></head>\n      <body className={inter.className}>{children}</body>\n    </html>\n  );\n}\n",
      ),
    ]);
    let (out, report) = migrate(&input);
    assert_eq!(
      out.text("app/routes/layout.tsx").unwrap(),
      "export default function RootLayout({ children }: { children: React.ReactNode }) {\n  return (\n    <>\n\n      <div className={inter.className}>{children}</div>\n    </>\n  );\n}\n"
    );
    let notes: Vec<String> = report.notes.iter().map(|n| n.to_string()).collect();
    assert_eq!(notes.len(), 2, "{notes:?}");
  }
}
