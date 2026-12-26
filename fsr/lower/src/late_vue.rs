//! A Vue page's `<Await :resolve>` over a loader field the loader does not wait for. Its `#fallback` slot becomes the fallback and its default slot a part that arrives late, the way `late_svelte.rs` moves a Svelte page's `{#await}`. The loader is split by the same code.

use std::collections::BTreeSet;
use std::ops::Range;

use oxc_allocator::Allocator;
use oxc_ast::ast as js;
use oxc_ast_visit::{walk, Visit};

use crate::component::find_function;
use crate::extract::{bound, names_of};
use crate::late::{loader_of, loader_slice, loader_without, LateRegion, LateSplit, SLOT};
use crate::Parsed;

/// One `<Await>` of the page's template, by where each of its parts stands in the source.
struct Placed {
  whole: Range<usize>,
  /// What `:resolve` is bound to, as written.
  awaited: String,
  /// What the default slot binds its props to, `{ value }`, and the slot's content.
  then: Option<(String, Range<usize>)>,
  fallback: Option<Range<usize>>,
}

/// The end of the tag that opens at `open`, a `<` in `text`: the index after its `>`.
fn tag_end(text: &str, open: usize) -> Option<usize> {
  let mut quote: Option<char> = None;
  for (at, c) in text[open..].char_indices() {
    match quote {
      Some(q) => {
        if c == q {
          quote = None;
        }
      }
      None => match c {
        '"' | '\'' => quote = Some(c),
        '>' => return Some(open + at + 1),
        _ => {}
      },
    }
  }
  None
}

/// The value of the attribute `name` in the opening tag `tag`, for any of the ways `names` writes it.
fn attribute<'t>(tag: &'t str, names: &[&str]) -> Option<&'t str> {
  names.iter().find_map(|name| {
    let at = tag.match_indices(name).find(|(at, _)| tag[..*at].ends_with(char::is_whitespace) && tag[at + name.len()..].starts_with('='))?.0;
    let after = &tag[at + name.len() + 1..];
    let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    after[1..].split_once(quote).map(|(value, _)| value)
  })
}

/// Where the element that opens at `open` with the name `name` closes: the start and the end of its closing tag. Elements of the same name inside it are passed over.
fn closing(text: &str, open: usize, name: &str) -> Option<(usize, usize)> {
  let (opening, closing) = (format!("<{name}"), format!("</{name}>"));
  let mut depth = 0usize;
  let mut at = open;
  loop {
    let next_open = text[at..].find(&opening).map(|found| at + found).filter(|found| !text[found + opening.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '-'));
    let next_close = text[at..].find(&closing).map(|found| at + found)?;
    match next_open {
      Some(found) if found < next_close => {
        let end = tag_end(text, found)?;
        if !text[found..end].ends_with("/>") {
          depth += 1;
        }
        at = end;
      }
      _ => {
        depth -= 1;
        if depth == 0 {
          return Some((next_close, next_close + closing.len()));
        }
        at = next_close + closing.len();
      }
    }
  }
}

/// The `<Await>` that opens at `open` in `text`.
fn placed(text: &str, open: usize) -> Option<Placed> {
  let head_end = tag_end(text, open)?;
  let head = &text[open..head_end];
  let awaited = attribute(head, &[":resolve", "v-bind:resolve"])?.trim().to_owned();
  let (inner_end, end) = closing(text, open, "Await")?;
  let own = attribute(head, &["v-slot", "#default", "v-slot:default"]).map(str::to_owned);
  let mut then = own.map(|params| (params, head_end..inner_end));
  let mut fallback = None;
  let mut at = head_end;
  while let Some(found) = text[at..inner_end].find("<template").map(|found| at + found) {
    let tag_close = tag_end(text, found)?;
    let (content_end, element_end) = closing(text, found, "template")?;
    let tag = &text[found..tag_close];
    if tag.contains("#fallback") || tag.contains("v-slot:fallback") {
      fallback = Some(tag_close..content_end);
    } else if let Some(params) = attribute(tag, &["#default", "v-slot:default", "v-slot"]) {
      then = Some((params.to_owned(), tag_close..content_end));
    } else if tag.contains("#default") || tag.contains("v-slot:default") {
      then = Some((String::new(), tag_close..content_end));
    }
    at = element_end;
  }
  Some(Placed { whole: open..end, awaited, then, fallback })
}

/// Whether an expression of the template `text` names `name` as a whole word: what stands in `{{ }}` and the value of a bound attribute, a directive or a slot.
fn reads(text: &str, name: &str) -> bool {
  let word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$');
  let named = |held: &str| held.match_indices(name).any(|(found, _)| !held[..found].chars().next_back().is_some_and(word) && !held[found + name.len()..].chars().next().is_some_and(word));
  let mut at = 0;
  while let Some(open) = text[at..].find("{{").map(|found| at + found) {
    let close = text[open..].find("}}").map_or(text.len(), |found| open + found);
    if named(&text[open..close]) {
      return true;
    }
    at = close;
  }
  text.match_indices("=\"").any(|(at, _)| {
    let attribute = text[..at].rsplit(|c: char| c.is_whitespace() || c == '<').next().unwrap_or_default();
    let value = text[at + 2..].split('"').next().unwrap_or_default();
    (attribute.starts_with([':', '@', '#']) || attribute.starts_with("v-")) && named(value)
  })
}

/// The names `defineProps` declares, from its type or from what it is handed.
#[derive(Default)]
struct Props(Vec<String>);

impl<'a> Visit<'a> for Props {
  fn visit_call_expression(&mut self, call: &js::CallExpression<'a>) {
    if matches!(&call.callee, js::Expression::Identifier(callee) if callee.name == "defineProps") {
      if let Some(js::TSType::TSTypeLiteral(literal)) = call.type_arguments.as_ref().and_then(|given| given.params.first()) {
        for member in &literal.members {
          if let js::TSSignature::TSPropertySignature(property) = member {
            if let js::PropertyKey::StaticIdentifier(key) = &property.key {
              self.0.push(key.name.to_string());
            }
          }
        }
      }
      match call.arguments.first() {
        Some(js::Argument::ArrayExpression(list)) => self.0.extend(list.elements.iter().filter_map(|item| match item.as_expression() {
          Some(js::Expression::StringLiteral(name)) => name.value.as_str().map(str::to_owned),
          _ => None,
        })),
        Some(js::Argument::ObjectExpression(object)) => self.0.extend(object.properties.iter().filter_map(|property| match property {
          js::ObjectPropertyKind::ObjectProperty(property) => match &property.key {
            js::PropertyKey::StaticIdentifier(key) => Some(key.name.to_string()),
            _ => None,
          },
          _ => None,
        })),
        _ => {}
      }
    }
    walk::walk_call_expression(self, call);
  }
}

pub(crate) fn split(source: &str, page_file: &str, loader: &Parsed, loader_file: &str, imported_async: &dyn Fn(&str, &str) -> bool) -> Option<LateSplit> {
  let found_loader = find_function(loader, "load")?;
  let loaded = loader_of(loader, &found_loader, imported_async).filter(|loaded| !loaded.unawaited.is_empty())?;
  let template = source.find("<template")?..source.rfind("</template>")?;
  if !source[template.clone()].contains("<Await") {
    return None;
  }
  // The setup script: its opening tag and its content.
  let open = source.match_indices("<script").map(|(at, _)| at).find(|at| tag_end(source, *at).is_some_and(|end| source[*at..end].contains("setup")))?;
  let script_start = tag_end(source, open)?;
  let script = script_start..script_start + source[script_start..].find("</script>")?;
  let tag = &source[open..script_start];
  let arena = Allocator::default();
  let parsed = crate::parse::parse_with(&arena, "script.ts", &source[script.clone()], false).ok()?;
  let mut props = Props::default();
  props.visit_program(parsed.module());
  let props = props.0;
  let mut imports = String::new();
  let mut locals: Vec<String> = Vec::new();
  for item in &parsed.module().body {
    match item {
      js::Statement::ImportDeclaration(import) => {
        imports.push_str(&parsed.text()[parsed.range(import.span)]);
        imports.push('\n');
      }
      js::Statement::VariableDeclaration(var) => var.declarations.iter().for_each(|declarator| bound(&declarator.id, &mut locals)),
      js::Statement::FunctionDeclaration(function) => locals.extend(function.id.iter().map(|id| id.name.to_string())),
      _ => {}
    }
  }
  let script_reads: BTreeSet<String> = parsed.module().body.iter().flat_map(|item| names_of(item)).collect();

  let mut found: Vec<Placed> = Vec::new();
  let mut at = template.start;
  while let Some(open) = source[at..template.end].find("<Await").map(|found| at + found) {
    match placed(source, open).filter(|_| !source[open + "<Await".len()..].starts_with(|c: char| c.is_alphanumeric() || c == '-')) {
      Some(held) => {
        at = held.whole.end;
        found.push(held);
      }
      None => at = open + 1,
    }
  }

  let stem = page_file.rsplit_once('/').map(|(_, name)| name).unwrap_or(page_file);
  let stem = stem.rsplit_once('.').map(|(stem, _)| stem).unwrap_or(stem);
  let dir = page_file.rsplit_once('/').map(|(dir, _)| format!("{dir}/")).unwrap_or_default();
  let mut regions: Vec<LateRegion> = Vec::new();
  let mut waits = Vec::new();
  let mut edits: Vec<(Range<usize>, String)> = Vec::new();
  for held in &found {
    let field = &held.awaited;
    if !props.contains(field) || !loaded.unawaited.contains(field) {
      continue;
    }
    let (before, after) = (&source[template.start..held.whole.start], &source[held.whole.end..template.end]);
    if reads(before, field) || reads(after, field) || script_reads.contains(field) || source[script.clone()].contains(&format!(".{field}")) {
      waits.push(format!("{page_file}: `{field}` is read outside `<Await>` as well, so the page waits for it"));
      continue;
    }
    let then_text = held.then.as_ref().map(|(_, range)| &source[range.clone()]).unwrap_or_default();
    let fallback_text = held.fallback.as_ref().map(|range| &source[range.clone()]).unwrap_or_default();
    if let Some(name) = locals.iter().find(|name| reads(then_text, name)) {
      waits.push(format!("{page_file}: the default slot of the `<Await>` that reads `{field}` also reads `{name}`, which the page's script works out itself, so the page waits for `{field}`; pass it what it needs from the loader"));
      continue;
    }
    if let Some(name) = locals.iter().chain(props.iter()).find(|name| reads(fallback_text, name)) {
      waits.push(format!("{page_file}: the `#fallback` of the `<Await>` that reads `{field}` reads `{name}`, which a fallback shown before its segment has not got, so the page waits for `{field}`"));
      continue;
    }
    // What the default slot calls the value: `{ value }`, `{ value: held }` or the slot's props whole.
    let params = held.then.as_ref().map(|(params, _)| params.trim()).unwrap_or_default();
    let bind = match params.strip_prefix('{').and_then(|inner| inner.strip_suffix('}')).map(str::trim) {
      Some("value") => format!("const value = computed(() => props.{field});\n"),
      Some(renamed) if renamed.strip_prefix("value:").is_some_and(|name| name.trim().chars().all(|c| c.is_alphanumeric() || c == '_')) => format!("const {} = computed(() => props.{field});\n", renamed["value:".len()..].trim()),
      Some(_) => {
        waits.push(format!("{page_file}: the default slot of the `<Await>` that reads `{field}` takes its props in a pattern the build does not read, so the page waits for `{field}`; write `#default=\"{{ value }}\"`"));
        continue;
      }
      None if params.is_empty() => String::new(),
      None => format!("const {params} = computed(() => ({{ value: props.{field} }}));\n"),
    };
    let passed: Vec<&String> = props.iter().filter(|name| *name == field || reads(then_text, name)).collect();
    let fields: Vec<String> = passed.iter().map(|name| (*name).clone()).collect();
    let Some(late_loader) = loader_slice(loader, &loaded, &fields) else {
      waits.push(format!("{loader_file}: `{field}` is worked out from a `let` or a `var`, so the page waits for it; hold what it needs in a `const`"));
      continue;
    };
    let at = regions.len();
    let slot = format!("{SLOT}{at}");
    let computed = if bind.is_empty() || imports.contains("computed") { "" } else { "import { computed } from \"vue\";\n" };
    let declared: Vec<String> = fields.iter().map(|name| format!("\"{name}\"")).collect();
    let part = format!("{tag}\n{imports}{computed}const props = defineProps([{}]);\n{bind}</script>\n\n<template>\n{}\n</template>\n", declared.join(", "), then_text.trim());
    let fallback = format!("{tag}\n{imports}</script>\n\n<template>\n{}\n</template>\n", fallback_text.trim());
    edits.push((held.whole.clone(), format!("<slot name=\"{slot}\" />")));
    regions.push(LateRegion {
      slot,
      file: format!("{dir}{stem}.late{at}.vue"),
      source: part,
      fallback_file: format!("{dir}{stem}.late{at}.fallback.vue"),
      fallback,
      loader_file: format!("{dir}{stem}.late{at}.loader.ts"),
      loader: late_loader,
      fields: vec![field.clone()],
    });
  }
  if regions.is_empty() {
    return (!waits.is_empty()).then(|| LateSplit { page: source.to_owned(), loader: loader.text().to_owned(), regions, waits });
  }
  edits.sort_by_key(|(range, _)| range.start);
  let mut page = String::with_capacity(source.len());
  let mut from = 0;
  for (range, with) in &edits {
    page.push_str(&source[from..range.start]);
    page.push_str(with);
    from = range.end;
  }
  page.push_str(&source[from..]);
  let gone: Vec<String> = regions.iter().flat_map(|region| region.fields.iter().cloned()).collect();
  Some(LateSplit { page, loader: loader_without(loader, &loaded, &gone), regions, waits })
}

#[cfg(test)]
mod tests {
  use super::*;

  const PAGE: &str = "<script setup lang=\"ts\">\nimport { Await } from \"@snapfire/fsr/client/vue\";\nimport Badge from \"@src/Badge.vue\";\ndefineProps<{ name: string; policy: Promise<{ text: string }> }>();\n</script>\n\n<template>\n  <main>\n    <h1>{{ name }}</h1>\n    <Await :resolve=\"policy\">\n      <template #default=\"{ value: held }\"><p class=\"policy\"><Badge /> {{ name }} returns within {{ held.text }}</p></template>\n      <template #fallback><p class=\"waiting\">Reading the policy</p></template>\n    </Await>\n  </main>\n</template>\n";

  const LOADER: &str = "import { read } from \"@src/api\";\n\nexport async function load({ params }) {\n  const shop = await read(`/shops/${params.id}`);\n  const policy = read(`/policy/${params.id}`);\n  return { name: shop.name, policy };\n}\n";

  #[test]
  fn the_default_slot_of_an_await_over_an_unawaited_field_moves_out_with_its_half_of_the_loader() {
    let arena = Allocator::default();
    let loader = crate::parse_with(&arena, "routes/shop/page.loader.ts", LOADER, false).unwrap();
    let split = split(PAGE, "routes/shop/page.vue", &loader, "routes/shop/page.loader.ts", &|specifier, export| specifier == "@src/api" && export == "read").unwrap();
    assert!(split.waits.is_empty(), "{:?}", split.waits);
    let [region] = split.regions.as_slice() else { panic!("one part moves") };
    assert_eq!((region.slot.as_str(), region.file.as_str(), region.fallback_file.as_str()), ("late0", "routes/shop/page.late0.vue", "routes/shop/page.late0.fallback.vue"));
    assert_eq!(
      region.source,
      "<script setup lang=\"ts\">\nimport { Await } from \"@snapfire/fsr/client/vue\";\nimport Badge from \"@src/Badge.vue\";\nimport { computed } from \"vue\";\nconst props = defineProps([\"name\", \"policy\"]);\nconst held = computed(() => props.policy);\n</script>\n\n<template>\n<p class=\"policy\"><Badge /> {{ name }} returns within {{ held.text }}</p>\n</template>\n"
    );
    assert!(region.fallback.ends_with("<template>\n<p class=\"waiting\">Reading the policy</p>\n</template>\n"), "{}", region.fallback);
    assert!(split.page.contains("    <h1>{{ name }}</h1>\n    <slot name=\"late0\" />\n  </main>") && !split.page.contains("<Await :resolve"), "{}", split.page);
    assert!(!split.loader.contains("policy"), "{}", split.loader);
  }

  #[test]
  fn a_field_read_outside_its_await_keeps_the_page_waiting() {
    let arena = Allocator::default();
    let loader = crate::parse_with(&arena, "routes/shop/page.loader.ts", LOADER, false).unwrap();
    let page = PAGE.replace("<h1>{{ name }}</h1>", "<h1 :title=\"policy\">{{ name }}</h1>");
    let split = split(&page, "routes/shop/page.vue", &loader, "routes/shop/page.loader.ts", &|specifier, export| specifier == "@src/api" && export == "read").unwrap();
    assert!(split.regions.is_empty());
    assert!(split.waits[0].contains("`policy` is read outside `<Await>` as well"), "{:?}", split.waits);
  }
}
