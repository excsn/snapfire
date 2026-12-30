//! `<svelte:head>` as the `meta` of the loader beside the page or the layout. Its title, its description and each other `<meta>` and `<link>` move, one that reads the page's `data` reading it from the loader's. FSR writes a document's head from `meta` alone, so an element that cannot move is taken out with a note.

use std::collections::BTreeSet;
use std::ops::Range;

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, Statement};
use oxc_ast_visit::Visit;

use snapfire_fsr_core::context::route_files;

use crate::edit::Edits;
use crate::items::{line_range, tidy};
use crate::syntax::{decode_entities, parse};
use crate::{Pass, Report, Tree};

const HOST: &str = "@snapfire/fsr/host";
const OPEN: &str = "<svelte:head>";
const CLOSE: &str = "</svelte:head>";

/// The names an expression reads.
#[derive(Default)]
struct Names(Vec<(Range<usize>, String)>);

impl<'a> Visit<'a> for Names {
  fn visit_identifier_reference(&mut self, id: &js::IdentifierReference<'a>) {
    self.0.push((id.span.start as usize..id.span.end as usize, id.name.to_string()));
  }
}

/// `expression`, which a page reads its `data` in, as a `meta` reads it from what the loader answers. `None` when it reads anything else.
fn from_loader(expression: &str) -> Option<String> {
  let module = format!("({expression})");
  let allocator = Allocator::default();
  let parsed = parse(&allocator, "head.ts", &module).ok()?;
  let [Statement::ExpressionStatement(statement)] = parsed.body().as_slice() else { return None };
  let mut names = Names::default();
  names.visit_expression(&statement.expression);
  if names.0.is_empty() || names.0.iter().any(|(_, name)| name != "data") {
    return None;
  }
  let mut edits = Edits::default();
  for (range, _) in names.0 {
    edits.replace(range, "data.data");
  }
  let written = edits.apply(&module);
  Some(written[1..written.len() - 1].trim().to_owned())
}

/// Text with `{expression}`s in it as a JavaScript value: a string, one expression or a template. `None` when an expression reads what the loader does not answer.
fn value(text: &str) -> Option<String> {
  let mut parts: Vec<Result<String, String>> = Vec::new();
  let mut rest = text;
  while let Some(at) = rest.find('{') {
    let mut depth = 0usize;
    let end = rest[at..].char_indices().find_map(|(i, c)| {
      match c {
        '{' => depth += 1,
        '}' => depth -= 1,
        _ => {}
      }
      (depth == 0).then_some(at + i)
    })?;
    if at > 0 {
      parts.push(Ok(decode_entities(&rest[..at])));
    }
    parts.push(Err(from_loader(&rest[at + 1..end])?));
    rest = &rest[end + 1..];
  }
  if !rest.is_empty() || parts.is_empty() {
    parts.push(Ok(decode_entities(rest)));
  }
  Some(match parts.as_slice() {
    [Ok(text)] => format!("{text:?}"),
    [Err(expression)] => expression.clone(),
    _ => {
      let within: String = parts.iter().map(|part| match part {
        Ok(text) => text.replace('\\', "\\\\").replace('`', "\\`").replace("${", "\\${"),
        Err(expression) => format!("${{{expression}}}"),
      }).collect();
      format!("`{within}`")
    }
  })
}

/// One element of the head: its tag, its attributes as written and what is between its tags.
struct Element<'t> {
  at: usize,
  tag: &'t str,
  attributes: Vec<(&'t str, &'t str)>,
  inner: &'t str,
}

/// The attributes in `text`, each value without its quotes. `{name}` alone is `name={name}`. `None` when `text` holds anything else.
fn attributes(text: &str) -> Option<Vec<(&str, &str)>> {
  let mut out = Vec::new();
  let mut rest = text.trim_start();
  while !rest.is_empty() {
    if let Some(short) = rest.strip_prefix('{') {
      let (name, after) = short.split_once('}')?;
      let range = &rest[..name.len() + 2];
      out.push((name.trim(), range));
      rest = after.trim_start();
      continue;
    }
    let end = rest.find(|c: char| c.is_whitespace() || c == '=').unwrap_or(rest.len());
    let (name, after) = rest.split_at(end);
    let Some(after) = after.strip_prefix('=') else {
      out.push((name, ""));
      rest = after.trim_start();
      continue;
    };
    let (value, after) = match after.chars().next()? {
      quote @ ('"' | '\'') => after[1..].split_once(quote)?,
      '{' => {
        let mut depth = 0usize;
        let end = after.char_indices().find_map(|(i, c)| {
          match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
          }
          (depth == 0).then_some(i + 1)
        })?;
        after.split_at(end)
      }
      _ => after.split_at(after.find(char::is_whitespace).unwrap_or(after.len())),
    };
    out.push((name, value));
    rest = after.trim_start();
  }
  Some(out)
}

/// The end of the tag that opens at the start of `text`, past any `>` in a value.
fn tag_end(text: &str) -> Option<usize> {
  let (mut quote, mut depth) = (None, 0usize);
  text.char_indices().find_map(|(i, c)| {
    match (quote, c) {
      (Some(held), c) if held == c => quote = None,
      (Some(_), _) => {}
      (None, '"' | '\'') => quote = Some(c),
      (None, '{') => depth += 1,
      (None, '}') => depth = depth.saturating_sub(1),
      (None, '>') if depth == 0 => return Some(i),
      _ => {}
    }
    None
  })
}

/// The elements of a head. `Err` is where something that is no element starts.
fn elements(text: &str) -> Vec<Result<Element<'_>, usize>> {
  let mut out = Vec::new();
  let mut at = 0;
  loop {
    at += text[at..].len() - text[at..].trim_start().len();
    let rest = &text[at..];
    if rest.is_empty() {
      return out;
    }
    if rest.starts_with("<!--") {
      at += rest.find("-->").map_or(rest.len(), |end| end + 3);
      continue;
    }
    let name = rest.strip_prefix('<').map(|rest| &rest[..rest.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(rest.len())]).filter(|name| !name.is_empty());
    let (Some(tag), Some(end)) = (name, tag_end(rest)) else {
      out.push(Err(at));
      return out;
    };
    let written = rest[1 + tag.len()..end].trim_end().trim_end_matches('/');
    let void = matches!(tag, "meta" | "link" | "base");
    let close = format!("</{tag}>");
    let (inner, after) = match (void, rest[end + 1..].find(&close)) {
      (false, Some(closed)) => (&rest[end + 1..end + 1 + closed], end + 1 + closed + close.len()),
      _ => ("", end + 1),
    };
    out.push(attributes(written).map(|attributes| Element { at, tag, attributes, inner }).ok_or(at));
    at += after;
  }
}

/// What `element` is in a `meta`: a field and its value, or an entry of `head` with the helper it calls.
enum Written {
  Field(&'static str, String),
  Head(String, Option<&'static str>),
}

/// `Err` says why the element cannot move.
fn written(element: &Element) -> Result<Written, &'static str> {
  const READS: &str = "reads something other than the page's `data`, which is all a loader's `meta` has";
  let of = |wanted: &str| element.attributes.iter().find(|(name, _)| *name == wanted).map(|(_, value)| *value);
  let only = |names: &[&str]| element.attributes.len() == names.len() && names.iter().all(|name| of(name).is_some());
  match element.tag {
    "title" => Ok(Written::Field("title", value(element.inner.trim()).ok_or(READS)?)),
    "meta" if only(&["name", "content"]) && of("name") == Some("description") => Ok(Written::Field("description", value(of("content").unwrap_or_default()).ok_or(READS)?)),
    "meta" | "link" => {
      let values: Option<Vec<(&str, String)>> = element.attributes.iter().map(|(name, written)| Some((*name, value(written)?))).collect();
      let values = values.ok_or(READS)?;
      let get = |wanted: &str| values.iter().find(|(name, _)| *name == wanted).map(|(_, value)| value.clone()).unwrap_or_default();
      if element.tag == "meta" && only(&["name", "content"]) {
        return Ok(Written::Head(format!("metaTag({}, {})", get("name"), get("content")), Some("metaTag")));
      }
      if let Some(property) = of("property").and_then(|property| property.strip_prefix("og:")).filter(|_| only(&["property", "content"])) {
        return Ok(Written::Head(format!("og({property:?}, {})", get("content")), Some("og")));
      }
      if element.tag == "link" && only(&["rel", "href"]) {
        return Ok(Written::Head(format!("linkTag({}, {})", get("rel"), get("href")), Some("linkTag")));
      }
      let fields: Vec<String> = values.iter().map(|(name, value)| if name.chars().all(|c| c.is_ascii_alphanumeric()) { format!("{name}: {value}") } else { format!("{name:?}: {value}") }).collect();
      Ok(Written::Head(format!("{{ tag: {:?}, {} }}", element.tag, fields.join(", ")), None))
    }
    _ => Err("has no form in a loader's `meta` the pass writes"),
  }
}

pub(crate) struct Head;

impl Pass for Head {
  fn name(&self) -> &'static str {
    "sveltekit-head"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let paths: Vec<String> = tree.paths().filter(|path| path.starts_with("app/") && path.ends_with(".svelte")).map(str::to_owned).collect();
    for path in paths {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      let Some(open) = text.find(OPEN) else { continue };
      let Some(close) = text[open..].find(CLOSE).map(|at| open + at) else { continue };
      let kind = [route_files::PAGE, route_files::LAYOUT].into_iter().find(|kind| path.starts_with("app/routes/") && path.ends_with(&format!("/{kind}.svelte")));
      let Some(kind) = kind else {
        report.note(&path, line_at(&text, open), "`<svelte:head>` in a component; a document's head comes from the `meta` of a route's loader, so move what it holds there");
        continue;
      };
      let (dir, _) = path.rsplit_once('/').unwrap_or(("", &path));
      let loader = format!("{dir}/{kind}{}", route_files::LOADER_ENDING);
      let existing = tree.text(&loader).unwrap_or_default().to_owned();
      let loads = crate::zod::mentions(&existing, "load");

      let start = open + OPEN.len();
      let (mut fields, mut head, mut helpers) = (Vec::<(&str, String)>::new(), Vec::new(), BTreeSet::new());
      for element in elements(&text[start..close]) {
        let element = match element {
          Ok(element) => element,
          Err(at) => {
            report.note(&path, line_at(&text, start + at), "what `<svelte:head>` holds from here was taken out; it is no plain element, so write what it adds in the loader's `meta`");
            break;
          }
        };
        let line = line_at(&text, start + element.at);
        match written(&element) {
          Ok(Written::Field(_, value) | Written::Head(value, _)) if value.contains("data.data") && !loads => report.note(&path, line, format!("`<{}>` in `<svelte:head>` was taken out; it reads `data` and the route has no `load` of its own", element.tag)),
          Ok(Written::Field(name, value)) => {
            fields.retain(|(held, _)| *held != name);
            fields.push((name, value));
          }
          Ok(Written::Head(value, helper)) => {
            head.push(value);
            helpers.extend(helper);
          }
          Err(why) => report.note(&path, line, format!("`<{}>` in `<svelte:head>` was taken out; it {why}", element.tag)),
        }
      }
      let mut edits = Edits::default();
      edits.replace(line_range(&text, open..close + CLOSE.len()), "");
      tree.insert(path.clone(), blank_lines(&edits.apply(&text), open));

      if !head.is_empty() {
        fields.push(("head", format!("[{}]", head.join(", "))));
      }
      if fields.is_empty() {
        continue;
      }
      let object = fields.iter().map(|(name, value)| format!("{name}: {value}")).collect::<Vec<_>>().join(", ");
      let reads = object.contains("data.data");
      let mut prelude = String::new();
      if reads {
        prelude.push_str(&format!("import type {{ DataOf, MetaCtx }} from \"{HOST}\";\n"));
      }
      if !helpers.is_empty() {
        prelude.push_str(&format!("import {{ {} }} from \"@snapfire/fsr/head\";\n", helpers.into_iter().collect::<Vec<_>>().join(", ")));
      }
      let arg = if reads { "({ data }: MetaCtx<DataOf<typeof load>>)" } else { "()" };
      let gap = if existing.is_empty() || existing.starts_with("import") { "" } else { "\n" };
      tree.insert(loader, tidy(&format!("{prelude}{gap}{existing}\nexport const meta = {arg} => ({{ {object} }});\n")));
    }
  }
}

fn line_at(text: &str, at: usize) -> usize {
  text[..at].matches('\n').count() + 1
}

/// `text` with no more than one blank line where something was taken out at `at`.
fn blank_lines(text: &str, at: usize) -> String {
  let at = at.min(text.len());
  let (before, after) = text.split_at(at);
  match before.ends_with("\n\n") || before.is_empty() {
    true => format!("{before}{}", after.trim_start_matches('\n')),
    false => text.to_owned(),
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
  fn a_head_becomes_the_loaders_meta() {
    let page = "<script>\n\tlet { data } = $props();\n</script>\n\n<svelte:head>\n\t<title>{data.post.title} | Blog &amp; more</title>\n\t<!-- for search -->\n\t<meta name=\"description\" content={data.post.summary} />\n\t<meta property=\"og:title\" content=\"{data.post.title}\" />\n\t<meta name=\"robots\" content=\"noindex\">\n\t<link rel=\"preload\" href=\"/a.woff2\" as=\"font\" />\n</svelte:head>\n\n<h1>{data.post.title}</h1>\n";
    let (tree, notes) = migrated(&[("src/routes/+page.svelte", page), ("src/routes/+page.server.js", "export function load() {\n\treturn { post: { title: 'a', summary: 'b' } };\n}\n"), ("src/routes/+layout.svelte", "<svelte:head><title>Blog</title></svelte:head>\n<slot />\n")]);
    assert_eq!(
      tree.text("app/routes/page.loader.ts").unwrap(),
      "import type { DataOf, MetaCtx } from \"@snapfire/fsr/host\";\nimport { metaTag, og } from \"@snapfire/fsr/head\";\n\nexport async function load() {\n\treturn { data: { post: { title: 'a', summary: 'b' } } };\n}\n\nexport const meta = ({ data }: MetaCtx<DataOf<typeof load>>) => ({ title: `${data.data.post.title} | Blog & more`, description: data.data.post.summary, head: [og(\"title\", data.data.post.title), metaTag(\"robots\", \"noindex\"), { tag: \"link\", rel: \"preload\", href: \"/a.woff2\", as: \"font\" }] });\n"
    );
    assert_eq!(tree.text("app/routes/page.svelte").unwrap(), "<script>\n\tlet { data } = $props();\n</script>\n\n<h1>{data.post.title}</h1>\n");
    assert_eq!(tree.text("app/routes/layout.loader.ts").unwrap(), "export const meta = () => ({ title: \"Blog\" });\n", "a layout with no loader gets one");
    assert_eq!(tree.text("app/routes/layout.svelte").unwrap(), "<slot />\n");
    assert!(notes.is_empty(), "{notes:?}");
  }

  #[test]
  fn what_a_meta_cannot_hold_is_taken_out_and_named() {
    let page = "<script>\n\tlet count = $state(0);\n</script>\n\n<svelte:head>\n\t<title>{count} clicks</title>\n\t<meta name=\"author\" content={data.name} />\n\t<script src=\"/a.js\"></script>\n\t{#if count}<link rel=\"x\" href=\"y\" />{/if}\n</svelte:head>\n<p>x</p>\n";
    let (tree, notes) = migrated(&[("src/routes/+page.svelte", page), ("src/lib/Seo.svelte", "<svelte:head><title>x</title></svelte:head>\n")]);
    assert!(!tree.contains("app/routes/page.loader.ts") && !tree.text("app/routes/page.svelte").unwrap().contains("svelte:head"));
    assert!(tree.text("app/src/lib/Seo.svelte").unwrap().contains("<svelte:head>"));
    for expected in ["app/routes/page.svelte:6: `<title>` in `<svelte:head>` was taken out", "app/routes/page.svelte:7: `<meta>` in `<svelte:head>` was taken out; it reads `data` and the route has no `load`", "app/routes/page.svelte:8: `<script>`", "app/routes/page.svelte:9: what `<svelte:head>` holds from here", "app/src/lib/Seo.svelte:1: `<svelte:head>` in a component"] {
      assert!(notes.iter().any(|note| note.starts_with(expected)), "no note starting `{expected}` among {notes:#?}");
    }
  }
}
