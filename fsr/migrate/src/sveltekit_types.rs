//! The types SvelteKit generates, `./$types`, and those of `@sveltejs/kit` that name the same things. The type of a `load`, of `actions` and of a handler goes, whether it was an annotation or a `satisfies`, so the passes after this one read a plain function or object. A component's `PageProps` and `PageData` are the props FSR generates for the route. A type with no counterpart keeps its import with a note.

use std::collections::{BTreeMap, BTreeSet};

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, BindingPattern, Declaration, Expression, ImportDeclarationSpecifier, Statement, TSType, TSTypeName};
use oxc_ast_visit::{walk, Visit};
use oxc_span::{GetSpan, Span};

use snapfire_fsr_core::context::{route_files, HANDLER_METHODS};

use crate::edit::Edits;
use crate::items::{import_text, line_range, local};
use crate::lift::{props_name, route_id};
use crate::relocate::{dirname, normalize, script_blocks};
use crate::syntax::{export_ident, import_specifiers, is_script, lossy, parse, Parsed};
use crate::{Pass, Report, Tree};

const KIT: &str = "@sveltejs/kit";

/// The types of an exported `load`, `actions` or handler.
const DECLARED: &[&str] = &["PageServerLoad", "PageLoad", "LayoutServerLoad", "LayoutLoad", "ServerLoad", "Load", "Actions", "Action", "RequestHandler"];

/// The types of what a `load`, an action or a handler takes.
const EVENTS: &[&str] = &["PageServerLoadEvent", "PageLoadEvent", "LayoutServerLoadEvent", "LayoutLoadEvent", "ServerLoadEvent", "LoadEvent", "RequestEvent"];

/// What stands in FSR for a type this pass has no rewrite for.
fn instead(name: &str) -> &'static str {
  match name {
    "ActionData" => "; the page reads what its action answered as `action_failure` and `action_notice` among its props",
    "EntryGenerator" => "; a loader names the pages to prerender with `export const paths`",
    "Snapshot" => "; a page kept across navigation keeps its state",
    name if DECLARED.contains(&name) || EVENTS.contains(&name) => "; a loader takes `Ctx`, an action `ActionCtx` and a route handler `HandlerCtx`, each from `@snapfire/fsr/host`",
    _ => "",
  }
}

/// `init` with `satisfies`, `as` and parentheses taken off around it.
fn bare<'b, 'a>(init: &'b Expression<'a>) -> &'b Expression<'a> {
  match init {
    Expression::ParenthesizedExpression(inner) => bare(&inner.expression),
    Expression::TSSatisfiesExpression(inner) => bare(&inner.expression),
    Expression::TSAsExpression(inner) => bare(&inner.expression),
    other => other,
  }
}

fn named<'b>(ty: &'b TSType<'_>) -> Option<&'b str> {
  match ty {
    TSType::TSTypeReference(reference) => match &reference.type_name {
      TSTypeName::IdentifierReference(id) => Some(id.name.as_str()),
      _ => None,
    },
    _ => None,
  }
}

/// Every name a script reads and which of them are the whole of a type annotation.
#[derive(Default)]
struct Reads {
  names: Vec<(Span, String)>,
  whole: Vec<Span>,
}

impl<'a> Visit<'a> for Reads {
  fn visit_identifier_reference(&mut self, id: &js::IdentifierReference<'a>) {
    self.names.push((id.span, id.name.to_string()));
  }

  fn visit_ts_type_annotation(&mut self, annotation: &js::TSTypeAnnotation<'a>) {
    if named(&annotation.type_annotation).is_some() {
      self.whole.push(annotation.type_annotation.span());
    }
    walk::walk_ts_type_annotation(self, annotation);
  }
}

/// A name imported from `./$types` or `@sveltejs/kit`: what it is there and the directory its `$types` belongs to.
struct Known {
  name: String,
  dir: Option<String>,
}

/// The types `parsed` imports that this pass knows, by the name the script gives each.
fn known(parsed: &Parsed, path: &str) -> BTreeMap<String, Known> {
  let mut out = BTreeMap::new();
  for item in parsed.body() {
    let Statement::ImportDeclaration(import) = item else { continue };
    let source = lossy(import.source.value);
    let dir = source.strip_suffix("/$types").map(|dir| normalize(dirname(path), dir).unwrap_or_default());
    if dir.is_none() && source != KIT {
      continue;
    }
    for specifier in import_specifiers(import) {
      let ImportDeclarationSpecifier::ImportSpecifier(imported) = specifier else { continue };
      let Some(name) = export_ident(&imported.imported) else { continue };
      if dir.is_some() || DECLARED.contains(&name) || EVENTS.contains(&name) {
        out.insert(local(specifier), Known { name: name.to_owned(), dir: dir.clone() });
      }
    }
  }
  out
}

/// Takes the type off the event of `params`' one parameter.
fn event(params: &js::FormalParameters, known: &BTreeMap<String, Known>, parsed: &Parsed, edits: &mut Edits, gone: &mut Vec<Span>) {
  let [param] = params.items.as_slice() else { return };
  let Some(annotation) = &param.type_annotation else { return };
  if named(&annotation.type_annotation).and_then(|name| known.get(name)).is_some_and(|known| EVENTS.contains(&known.name.as_str())) {
    edits.replace(parsed.range(annotation.span), "");
    gone.push(annotation.span);
  }
}

/// Takes the type off a function's event and off each function an object holds.
fn events(value: &Expression, known: &BTreeMap<String, Known>, parsed: &Parsed, edits: &mut Edits, gone: &mut Vec<Span>) {
  match value {
    Expression::ArrowFunctionExpression(arrow) => event(&arrow.params, known, parsed, edits, gone),
    Expression::FunctionExpression(function) => event(&function.params, known, parsed, edits, gone),
    Expression::ObjectExpression(object) => {
      for property in &object.properties {
        if let js::ObjectPropertyKind::ObjectProperty(property) = property {
          unwrap(&property.value, known, parsed, edits, gone);
        }
      }
    }
    _ => {}
  }
}

/// Writes `value` without what `bare` takes off it.
fn unwrap(value: &Expression, known: &BTreeMap<String, Known>, parsed: &Parsed, edits: &mut Edits, gone: &mut Vec<Span>) {
  let inner = bare(value);
  let (outer, kept) = (value.span(), inner.span());
  if outer != kept && matches!(inner, Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_) | Expression::ObjectExpression(_)) {
    for part in [Span::new(outer.start, kept.start), Span::new(kept.end, outer.end)] {
      edits.replace(parsed.range(part), "");
      gone.push(part);
    }
  }
  events(inner, known, parsed, edits, gone);
}

/// The type of what a route file exports, taken off.
fn declared(parsed: &Parsed, known: &BTreeMap<String, Known>, edits: &mut Edits, gone: &mut Vec<Span>) {
  for item in parsed.body() {
    let Statement::ExportDeclaration(export) = item else { continue };
    match &export.declaration {
      Declaration::FunctionDeclaration(function) => event(&function.params, known, parsed, edits, gone),
      Declaration::VariableDeclaration(var) => {
        for declarator in &var.declarations {
          let BindingPattern::BindingIdentifier(id) = &declarator.id else { continue };
          if !matches!(id.name.as_str(), "load" | "actions") && !HANDLER_METHODS.contains(&id.name.as_str()) {
            continue;
          }
          if let Some(annotation) = &declarator.type_annotation {
            if named(&annotation.type_annotation).and_then(|name| known.get(name)).is_some_and(|known| DECLARED.contains(&known.name.as_str())) {
              edits.replace(parsed.range(annotation.span), "");
              gone.push(annotation.span);
            }
          }
          if let Some(init) = &declarator.init {
            unwrap(init, known, parsed, edits, gone);
          }
        }
      }
      _ => {}
    }
  }
}

/// Whether the loader at `path` exports a `load`.
fn loads(tree: &Tree, path: &str) -> bool {
  tree.text(path).is_some_and(|text| crate::zod::mentions(text, "load"))
}

/// The props type `fsr build` generates for the layout at `dir`: `LayoutProps` at the top, `ShopLayoutProps` under `shop`.
fn layout_props(dir: &str) -> String {
  match route_id(&format!("{dir}/{}.svelte", route_files::PAGE)).as_str() {
    "$root" => "LayoutProps".to_owned(),
    id => format!("{}LayoutProps", props_name(id).trim_end_matches("Props")),
  }
}

/// What a component writes in place of the generated type `name` of the route at `dir`, with what the text takes from `@generated/client` and whether it names `Snippet`. `Err` says why there is nothing to write.
fn component_type(tree: &Tree, name: &str, dir: &str) -> Option<Result<(String, Option<String>, bool), String>> {
  let page = props_name(&route_id(&format!("{dir}/{}.svelte", route_files::PAGE)));
  let layout = loads(tree, &format!("{dir}/{}", route_files::LAYOUT_LOADER)).then(|| layout_props(dir));
  let own = loads(tree, &format!("{dir}/{}", route_files::PAGE_LOADER));
  Some(match name {
    "PageProps" => Ok((page.clone(), Some(page), false)),
    "PageData" | "PageServerData" if own => Ok((format!("{page}[\"data\"]"), Some(page), false)),
    "PageData" | "PageServerData" => Err("the route has no `load` of its own, so this is its layout's data, which a page does not read in FSR; load what the page needs in a loader beside it".to_owned()),
    "LayoutProps" => Ok(match layout {
      Some(layout) => (format!("{layout} & {{ children: Snippet }}"), Some(layout), true),
      None => ("{ children: Snippet }".to_owned(), None, true),
    }),
    "LayoutData" | "LayoutServerData" => match layout {
      Some(layout) => Ok((format!("{layout}[\"data\"]"), Some(layout), false)),
      None => Err("the layout has no `load`, so it has no data".to_owned()),
    },
    _ => return None,
  })
}

pub(crate) struct Types;

impl Types {
  /// `text`, a script of the file at `path` whose first line follows `before` others, without SvelteKit's types. `None` when it names none.
  fn script(tree: &Tree, report: &mut Report, path: &str, text: &str, before: usize) -> Option<String> {
    let component = path.ends_with(".svelte");
    let route = path.starts_with("app/routes/") && [route_files::PAGE_LOADER, route_files::LAYOUT_LOADER, route_files::HANDLER].iter().any(|file| path.ends_with(&format!("/{file}")));
    if !route && !text.contains("$types") && !text.contains(KIT) {
      return None;
    }
    let allocator = Allocator::default();
    let parsed = parse(&allocator, if component { "component.ts" } else { path }, text).ok()?;
    let known = known(&parsed, path);
    let (mut edits, mut gone) = (Edits::default(), Vec::new());
    if route {
      declared(&parsed, &known, &mut edits, &mut gone);
    }
    let mut reads = Reads::default();
    reads.visit_program(&parsed.program);

    let (mut generated, mut snippet) = (BTreeSet::new(), false);
    let mut left: BTreeMap<&str, (Span, Option<String>)> = BTreeMap::new();
    for (span, name) in &reads.names {
      let Some((held, known)) = known.get_key_value(name) else { continue };
      if gone.iter().any(|part| part.start <= span.start && span.end <= part.end) {
        continue;
      }
      match known.dir.as_deref().filter(|_| component).and_then(|dir| component_type(tree, &known.name, dir)) {
        Some(Ok((written, props, children))) => {
          let whole = reads.whole.contains(span) || !written.contains(" & ");
          edits.replace(parsed.range(*span), if whole { written } else { format!("({written})") });
          generated.extend(props);
          snippet |= children;
        }
        Some(Err(why)) => {
          left.entry(held).or_insert((*span, Some(why)));
        }
        None => {
          left.entry(held).or_insert((*span, None));
        }
      }
    }
    for (held, (span, why)) in &left {
      let known = &known[*held];
      let from = if known.dir.is_some() { "./$types" } else { KIT };
      let why = why.as_ref().map_or_else(|| format!("which FSR does not generate{}", instead(&known.name)), Clone::clone);
      report.note(path, before + parsed.line(*span), format!("reads the type `{}` from `{from}`, {why}", known.name));
    }

    let mut added = String::new();
    if !generated.is_empty() {
      added.push_str(&format!("import type {{ {} }} from \"@generated/client\";\n", generated.into_iter().collect::<Vec<_>>().join(", ")));
    }
    if snippet && !parsed.body().iter().any(|item| matches!(item, Statement::ImportDeclaration(import) if import_specifiers(import).iter().any(|specifier| local(specifier) == "Snippet"))) {
      added.push_str("import type { Snippet } from \"svelte\";\n");
    }
    for item in parsed.body() {
      let Statement::ImportDeclaration(import) = item else { continue };
      let specifiers = import_specifiers(import);
      let kept: Vec<&ImportDeclarationSpecifier> = specifiers.iter().filter(|specifier| { let name = local(specifier); !known.contains_key(&name) || left.contains_key(name.as_str()) }).collect();
      if kept.len() == specifiers.len() {
        continue;
      }
      let range = parsed.range(import.span);
      let whole = line_range(text, range.clone());
      let indent: String = text[whole.start..range.start].to_owned();
      let mut lines = if kept.is_empty() { String::new() } else { format!("{indent}{}", import_text(text, &parsed, import, &kept)) };
      for line in std::mem::take(&mut added).lines() {
        lines.push_str(&format!("{indent}{line}\n"));
      }
      edits.replace(whole, lines);
    }
    (!edits.is_empty()).then(|| edits.apply(text))
  }
}

impl Pass for Types {
  fn name(&self) -> &'static str {
    "sveltekit-types"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let paths: Vec<String> = tree.paths().filter(|path| path.starts_with("app/") && (path.ends_with(".svelte") || is_script(path))).map(str::to_owned).collect();
    let mut written = Vec::new();
    for path in paths {
      let Some(text) = tree.text(&path) else { continue };
      let mut edits = Edits::default();
      let blocks = if path.ends_with(".svelte") { script_blocks(text) } else { vec![0..text.len()] };
      for block in blocks {
        let before = text[..block.start].matches('\n').count();
        if let Some(script) = Self::script(tree, report, &path, &text[block.clone()], before) {
          edits.replace(block, script);
        }
      }
      if !edits.is_empty() {
        let out = edits.apply(text);
        written.push((path, if text.starts_with("import") { out.trim_start_matches('\n').to_owned() } else { out }));
      }
    }
    for (path, text) in written {
      tree.insert(path, text);
    }
  }
}

#[cfg(test)]
mod tests {
  fn migrated(files: &[(&str, &str)]) -> (crate::Tree, Vec<String>) {
    let mut tree = crate::Tree::new();
    tree.insert("package.json", "{ \"devDependencies\": { \"@sveltejs/kit\": \"^2.0.0\", \"svelte\": \"^5.0.0\" } }");
    for (path, text) in files {
      tree.insert(*path, *text);
    }
    let (tree, report) = crate::migrate(&tree);
    (tree, report.notes.iter().map(ToString::to_string).collect())
  }

  #[test]
  fn a_load_is_typed_by_fsrs_context_however_sveltekits_type_was_written() {
    let body = "({ params }) => ({ id: params.id })";
    for (import, load) in [
      ("PageServerLoad", format!("load: PageServerLoad = {body}")),
      ("PageServerLoad", format!("load = ({body}) satisfies PageServerLoad")),
      ("PageServerLoad", format!("load = ({body}) as PageServerLoad")),
      ("PageServerLoadEvent", "load = ({ params }: PageServerLoadEvent) => ({ id: params.id })".to_owned()),
    ] {
      let (tree, notes) = migrated(&[("src/routes/[id]/+page.server.ts", &format!("import type {{ {import} }} from './$types';\n\nexport const {load};\n")), ("src/routes/[id]/+page.svelte", "<p>x</p>\n")]);
      assert_eq!(tree.text("app/routes/[id]/page.loader.ts").unwrap(), "import type { Ctx } from \"@snapfire/fsr/host\";\n\nexport const load = async ({ params }: Ctx<\"/{id}\">) => ({ data: { id: params.id } });\n", "{load}");
      assert!(notes.is_empty(), "{notes:?}");
    }
  }

  #[test]
  fn a_components_props_are_the_ones_fsr_generates_for_its_route() {
    let load = "export const load = () => ({ a: 1 });\n";
    let (tree, notes) = migrated(&[
      ("src/routes/shop/+layout.server.ts", load),
      ("src/routes/shop/+layout.svelte", "<script lang=\"ts\">\n\timport type { LayoutProps } from './$types';\n\tlet { data, children }: LayoutProps = $props();\n</script>\n\n{data.a}{@render children()}\n"),
      ("src/routes/shop/[id]/+page.server.ts", load),
      ("src/routes/shop/[id]/+page.svelte", "<script lang=\"ts\">\n\timport type { PageData, PageProps } from './$types';\n\tlet { data }: PageProps = $props();\n\tconst all: PageData[] = [data];\n</script>\n\n{all.length}\n"),
      ("src/routes/+layout.svelte", "<script lang=\"ts\">\n\timport type { LayoutProps } from './$types';\n\tlet { children }: LayoutProps = $props();\n</script>\n\n{@render children()}\n"),
    ]);
    assert_eq!(tree.text("app/routes/shop/layout.svelte").unwrap(), "<script lang=\"ts\">\n\timport type { ShopLayoutProps } from \"@generated/client\";\n\timport type { Snippet } from \"svelte\";\n\tlet { data, children }: ShopLayoutProps & { children: Snippet } = $props();\n</script>\n\n{data.a}{@render children()}\n");
    assert_eq!(tree.text("app/routes/shop/[id]/page.svelte").unwrap(), "<script lang=\"ts\">\n\timport type { ShopIdProps } from \"@generated/client\";\n\tlet { data }: ShopIdProps = $props();\n\tconst all: ShopIdProps[\"data\"][] = [data];\n</script>\n\n{all.length}\n");
    assert!(tree.text("app/routes/layout.svelte").unwrap().contains("\timport type { Snippet } from \"svelte\";\n\tlet { children }: { children: Snippet } = $props();"));
    assert!(notes.is_empty(), "{notes:?}");
  }

  #[test]
  fn a_type_with_no_counterpart_keeps_its_import_and_is_named() {
    let (tree, notes) = migrated(&[
      ("src/routes/+page.server.ts", "import type { EntryGenerator, PageServerLoad } from './$types';\n\nexport const entries: EntryGenerator = () => [];\n\nexport const load: PageServerLoad = () => ({});\n"),
      ("src/routes/+page.svelte", "<p>x</p>\n"),
      ("src/routes/about/+page.svelte", "<script lang=\"ts\">\n\timport type { PageData } from './$types';\n\tlet { data }: { data: PageData } = $props();\n</script>\n\n{data.a}\n"),
      ("src/lib/guard.ts", "import type { RequestEvent } from '@sveltejs/kit';\n\nexport const guard = (event: RequestEvent) => event;\n"),
    ]);
    assert!(tree.text("app/routes/page.loader.ts").unwrap().starts_with("import type { EntryGenerator } from './$types';\n"), "{}", tree.text("app/routes/page.loader.ts").unwrap());
    for expected in ["app/routes/page.loader.ts:3: reads the type `EntryGenerator`", "app/routes/about/page.svelte:3: reads the type `PageData` from `./$types`, the route has no `load` of its own", "app/src/lib/guard.ts:3: reads the type `RequestEvent` from `@sveltejs/kit`"] {
      assert!(notes.iter().any(|note| note.starts_with(expected)), "no note starting `{expected}` among {notes:#?}");
    }
  }
}
