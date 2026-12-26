//! A Svelte page's `{#await}` over a loader field the loader does not wait for. The block's pending branch becomes the fallback and its then branch a part that arrives late, the way `late.rs` moves what is under a React page's `<Suspense>`. The loader is split by the same code.

use std::collections::BTreeMap;
use std::ops::Range;

use oxc_allocator::Allocator;
use oxc_ast::ast as js;
use oxc_span::GetSpan;

use crate::component::find_function;
use crate::extract::{bound, names_of};
use crate::late::{loader_of, loader_of_in, loader_slice, loader_without, LateRegion, LateSplit, Loader, SLOT};
use crate::Parsed;

/// The field a loader moved from SvelteKit returns everything under, which its page reads as `data.name`.
const WRAP: &str = "data";

/// One `{#await}` block of the page's markup, by where each of its parts stands in the source.
struct Block {
  whole: Range<usize>,
  /// What is awaited, as written.
  awaited: String,
  /// The pending branch, absent in the short form `{#await x then value}`.
  pending: Option<Range<usize>>,
  /// The name or the pattern the then branch binds the value to and the branch itself.
  then: Option<(String, Range<usize>)>,
}

/// The end of the tag that opens at `open`, a `{` in `text`: the index after its `}`.
fn tag_end(text: &str, open: usize) -> Option<usize> {
  let mut depth = 0usize;
  let mut quote: Option<char> = None;
  for (at, c) in text[open..].char_indices() {
    match quote {
      Some(q) => {
        if c == q {
          quote = None;
        }
      }
      None => match c {
        '"' | '\'' | '`' => quote = Some(c),
        '{' => depth += 1,
        '}' => {
          depth -= 1;
          if depth == 0 {
            return Some(open + at + 1);
          }
        }
        _ => {}
      },
    }
  }
  None
}

/// The `{#await}` block that opens at `open` in `text`.
fn block(text: &str, open: usize) -> Option<Block> {
  let head_end = tag_end(text, open)?;
  let head = text[open + "{#await".len()..head_end - 1].trim();
  let (awaited, inline) = match head.split_once(" then ") {
    Some((awaited, value)) => (awaited.trim(), Some(value.trim().to_owned())),
    None => (head.strip_suffix(" then").unwrap_or(head).trim(), head.ends_with(" then").then(String::new)),
  };
  if awaited.contains(" catch ") || awaited.ends_with(" catch") {
    return None;
  }
  let mut depth = 1usize;
  let mut at = head_end;
  // The tags at this block's own depth after its head: where each starts and ends and what it is.
  let mut marks: Vec<(usize, usize, &str)> = Vec::new();
  let close = loop {
    let found = text[at..].find('{').map(|found| at + found)?;
    let rest = &text[found..];
    if rest.starts_with("{#await") {
      depth += 1;
    } else if rest.starts_with("{/await}") {
      depth -= 1;
      if depth == 0 {
        break found;
      }
    } else if depth == 1 && rest.starts_with("{:then") {
      marks.push((found, tag_end(text, found)?, "then"));
    } else if depth == 1 && rest.starts_with("{:catch") {
      marks.push((found, tag_end(text, found)?, "catch"));
    }
    at = found + 1;
  };
  let whole = open..close + "{/await}".len();
  let branch_end = |from: usize| marks.iter().map(|(start, _, _)| *start).find(|start| *start >= from).unwrap_or(close);
  let then_mark = marks.iter().find(|(_, _, kind)| *kind == "then");
  let (pending, then) = match (inline, then_mark) {
    (Some(value), _) => (None, Some((value, head_end..branch_end(head_end)))),
    (None, Some((start, end, _))) => {
      let value = text[start + "{:then".len()..end - 1].trim().to_owned();
      (Some(head_end..*start), Some((value, *end..branch_end(*end))))
    }
    (None, None) => (Some(head_end..branch_end(head_end)), None),
  };
  Some(Block { whole, awaited: awaited.to_owned(), pending, then })
}

/// Whether a tag of the markup `text`, what stands between `{` and `}`, names `name` as a whole word. The text around the tags is what the page says and names nothing.
fn reads(text: &str, name: &str) -> bool {
  let word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$');
  let mut at = 0;
  while let Some(open) = text[at..].find('{').map(|found| at + found) {
    let end = tag_end(text, open).unwrap_or(text.len());
    let tag = &text[open..end];
    if tag.match_indices(name).any(|(found, _)| !tag[..found].chars().next_back().is_some_and(word) && !tag[found + name.len()..].chars().next().is_some_and(word)) {
      return true;
    }
    at = end.max(open + 1);
  }
  false
}

/// The page's instance script: its opening tag, the range of its content and the content parsed.
fn instance(source: &str) -> Option<(&str, Range<usize>)> {
  let mut at = 0;
  while let Some(open) = source[at..].find("<script").map(|found| at + found) {
    let tag_end = open + source[open..].find('>')? + 1;
    let tag = &source[open..tag_end];
    let end = tag_end + source[tag_end..].find("</script>")?;
    if !tag.contains("module") {
      return Some((tag, tag_end..end));
    }
    at = end;
  }
  None
}

pub(crate) fn split(source: &str, page_file: &str, loader: &Parsed, loader_file: &str, imported_async: &dyn Fn(&str, &str) -> bool) -> Option<LateSplit> {
  let found_loader = find_function(loader, "load")?;
  // The loader's fields as it returns them. Failing that, those of the one object it returns under `data`, which is how a loader moved from SvelteKit answers.
  let direct = loader_of(loader, &found_loader, imported_async).filter(|loaded| !loaded.unawaited.is_empty());
  let wrapped = loader_of_in(loader, &found_loader, imported_async, Some(WRAP)).filter(|loaded| !loaded.unawaited.is_empty());
  let (loaded, inside): (Loader, bool) = match (direct, wrapped) {
    (Some(loaded), _) => (loaded, false),
    (None, Some(loaded)) => (loaded, true),
    (None, None) => return None,
  };
  let (tag, script) = instance(source)?;
  let arena = Allocator::default();
  let parsed = crate::parse::parse_with(&arena, "script.ts", &source[script.clone()], false).ok()?;
  // The page's props by the name the component reads each under, with where the pattern that binds them closes.
  let mut props: BTreeMap<String, String> = BTreeMap::new();
  let mut pattern_close = None;
  let mut imports = String::new();
  let mut locals: Vec<String> = Vec::new();
  for item in &parsed.module().body {
    match item {
      js::Statement::ImportDeclaration(import) => {
        imports.push_str("  ");
        imports.push_str(&parsed.text()[parsed.range(import.span)]);
        imports.push('\n');
      }
      js::Statement::VariableDeclaration(var) => {
        for declarator in &var.declarations {
          let called = matches!(&declarator.init, Some(js::Expression::CallExpression(call)) if matches!(&call.callee, js::Expression::Identifier(callee) if callee.name == "$props"));
          match (&declarator.id, called) {
            (js::BindingPattern::ObjectPattern(pattern), true) => {
              if pattern.rest.is_some() {
                return None;
              }
              for property in &pattern.properties {
                let (js::PropertyKey::StaticIdentifier(key), js::BindingPattern::BindingIdentifier(local)) = (&property.key, &property.value) else { return None };
                props.insert(local.name.to_string(), key.name.to_string());
              }
              pattern_close = Some(script.start + parsed.range(pattern.span()).end - 1);
            }
            (id, _) => bound(id, &mut locals),
          }
        }
      }
      js::Statement::FunctionDeclaration(function) => locals.extend(function.id.iter().map(|id| id.name.to_string())),
      _ => {}
    }
  }
  let pattern_close = pattern_close?;

  // The markup is what stands outside the script and the style blocks.
  let mut outside: Vec<Range<usize>> = Vec::new();
  let mut at = 0;
  while at < source.len() {
    let next = ["<script", "<style"].iter().filter_map(|open| source[at..].find(open).map(|found| (at + found, *open))).min();
    match next {
      Some((start, open)) => {
        outside.push(at..start);
        let close = if open == "<script" { "</script>" } else { "</style>" };
        at = source[start..].find(close).map_or(source.len(), |found| start + found + close.len());
      }
      None => {
        outside.push(at..source.len());
        break;
      }
    }
  }
  let mut blocks: Vec<Block> = Vec::new();
  for range in &outside {
    let mut at = range.start;
    while let Some(open) = source[at..range.end].find("{#await").map(|found| at + found) {
      match block(source, open) {
        Some(found) => {
          at = found.whole.end;
          blocks.push(found);
        }
        None => at = open + 1,
      }
    }
  }

  let stem = page_file.rsplit_once('/').map(|(_, name)| name).unwrap_or(page_file);
  let stem = stem.rsplit_once('.').map(|(stem, _)| stem).unwrap_or(stem);
  let dir = page_file.rsplit_once('/').map(|(dir, _)| format!("{dir}/")).unwrap_or_default();
  let script_reads: std::collections::BTreeSet<String> = parsed.module().body.iter().flat_map(|item| names_of(item)).collect();
  let mut regions: Vec<LateRegion> = Vec::new();
  let mut waits = Vec::new();
  let mut edits: Vec<(Range<usize>, String)> = Vec::new();
  for held in &blocks {
    // What the block awaits is a prop that is the field. With a wrapped loader it is the field as a member of the one prop the loader hands over.
    let (local, field, read) = match (inside, held.awaited.split_once('.')) {
      (false, None) => match props.get(&held.awaited) {
        Some(field) => (held.awaited.clone(), field.clone(), held.awaited.clone()),
        None => continue,
      },
      (true, Some((object, member))) if props.get(object).is_some_and(|field| field == WRAP) => (object.to_owned(), member.trim().to_owned(), format!("{object}.{}", member.trim())),
      _ => continue,
    };
    if !loaded.unawaited.contains(&field) {
      continue;
    }
    let elsewhere = outside.iter().any(|range| {
      let before = range.start..held.whole.start.clamp(range.start, range.end);
      let after = held.whole.end.clamp(range.start, range.end)..range.end;
      reads(&source[before], &read) || reads(&source[after], &read)
    });
    let in_script = match inside {
      true => source[script.clone()].contains(&read),
      false => script_reads.contains(&local),
    };
    if elsewhere || in_script {
      waits.push(format!("{page_file}: `{field}` is read outside `{{#await}}` as well, so the page waits for it"));
      continue;
    }
    let then_text = held.then.as_ref().map(|(_, range)| &source[range.clone()]).unwrap_or_default();
    let pending_text = held.pending.as_ref().map(|range| &source[range.clone()]).unwrap_or_default();
    if let Some(name) = locals.iter().find(|name| reads(then_text, name)) {
      waits.push(format!("{page_file}: the `{{:then}}` branch that reads `{field}` also reads `{name}`, which the page's script works out itself, so the page waits for `{field}`; pass it what it needs from the loader"));
      continue;
    }
    if let Some(name) = locals.iter().chain(props.keys()).find(|name| reads(pending_text, name)) {
      waits.push(format!("{page_file}: the pending branch of the `{{#await}}` that reads `{field}` reads `{name}`, which a fallback shown before its segment has not got, so the page waits for `{field}`"));
      continue;
    }
    let value = held.then.as_ref().map(|(value, _)| value.as_str()).unwrap_or_default();
    let passed: Vec<(&String, &String)> = props.iter().filter(|(name, _)| **name == local || reads(then_text, name)).collect();
    // The fields the part's half of the loader answers: the late one with every other the then branch reads.
    let fields: Vec<String> = match inside {
      true => loaded.fields().filter(|name| *name == field || reads(then_text, &format!("{local}.{name}"))).map(str::to_owned).collect(),
      false => passed.iter().map(|(_, field)| (*field).clone()).collect(),
    };
    let Some(late_loader) = loader_slice(loader, &loaded, &fields) else {
      waits.push(format!("{loader_file}: `{field}` is worked out from a `let` or a `var`, so the page waits for it; hold what it needs in a `const`"));
      continue;
    };
    let at = regions.len();
    let slot = format!("{SLOT}{at}");
    let destructured: Vec<String> = passed.iter().map(|(name, field)| if name == field { (*name).clone() } else { format!("{field}: {name}") }).collect();
    let bind = match value {
      "" => String::new(),
      same if same == read => String::new(),
      other => format!("  const {other} = $derived({read});\n"),
    };
    let part = format!("{tag}\n{imports}  let {{ {} }} = $props();\n{bind}</script>\n\n{}\n", destructured.join(", "), then_text.trim());
    let fallback = match pending_text.trim() {
      "" => String::new(),
      shown => format!("{tag}\n{imports}</script>\n\n{shown}\n"),
    };
    edits.push((held.whole.clone(), format!("{{@render {slot}()}}")));
    regions.push(LateRegion {
      slot,
      file: format!("{dir}{stem}.late{at}.svelte"),
      source: part,
      fallback_file: format!("{dir}{stem}.late{at}.fallback.svelte"),
      fallback,
      loader_file: format!("{dir}{stem}.late{at}.loader.ts"),
      loader: late_loader,
      fields: vec![field.clone()],
    });
  }
  if regions.is_empty() {
    return (!waits.is_empty()).then(|| LateSplit { page: source.to_owned(), loader: loader.text().to_owned(), regions, waits });
  }
  let slots: Vec<&str> = regions.iter().map(|region| region.slot.as_str()).collect();
  let last = source[..pattern_close].trim_end().len();
  let separator = if source[..last].ends_with('{') { " " } else if source[..last].ends_with(',') { " " } else { ", " };
  edits.push((last..last, format!("{separator}{}", slots.join(", "))));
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

  #[test]
  fn an_await_block_is_read_with_each_branch_and_what_then_binds() {
    let text = "<p>a</p>{#await policy}<i>wait</i>{:then { text, days }}<b>{text} {#await other then x}{x}{/await}</b>{:catch error}<u>{error}</u>{/await}<p>z</p>";
    let found = block(text, text.find("{#await").unwrap()).unwrap();
    assert_eq!(found.awaited, "policy");
    assert_eq!(&text[found.pending.clone().unwrap()], "<i>wait</i>");
    let (value, then) = found.then.clone().unwrap();
    assert_eq!(value, "{ text, days }");
    assert_eq!(&text[then], "<b>{text} {#await other then x}{x}{/await}</b>");
    assert_eq!(&text[found.whole.clone()], &text["<p>a</p>".len()..text.len() - "<p>z</p>".len()]);
    let short = "{#await policy then held}<b>{held}</b>{/await}";
    let found = block(short, 0).unwrap();
    assert!(found.pending.is_none());
    assert_eq!(found.then.unwrap().0, "held");
  }
  const PAGE: &str = "<script lang=\"ts\">\n  import Badge from \"@src/Badge.svelte\";\n  let { name, policy }: { name: string; policy: Promise<{ text: string }> } = $props();\n</script>\n\n<main>\n  <h1>{name}</h1>\n  {#await policy}\n    <p class=\"waiting\">Reading the policy</p>\n  {:then held}\n    <p class=\"policy\"><Badge /> {name} returns within {held.text}</p>\n  {/await}\n</main>\n";

  const LOADER: &str = "import { read } from \"@src/api\";\n\nexport async function load({ params }) {\n  const shop = await read(`/shops/${params.id}`);\n  const policy = read(`/policy/${params.id}`);\n  return { name: shop.name, policy };\n}\n";

  #[test]
  fn the_then_branch_of_an_await_over_an_unawaited_field_moves_out_with_its_half_of_the_loader() {
    let arena = Allocator::default();
    let loader = crate::parse_with(&arena, "routes/shop/page.loader.ts", LOADER, false).unwrap();
    let split = split(PAGE, "routes/shop/page.svelte", &loader, "routes/shop/page.loader.ts", &|specifier, export| specifier == "@src/api" && export == "read").unwrap();
    assert!(split.waits.is_empty(), "{:?}", split.waits);
    let [region] = split.regions.as_slice() else { panic!("one part moves") };
    assert_eq!((region.slot.as_str(), region.file.as_str(), region.fallback_file.as_str(), region.loader_file.as_str()), ("late0", "routes/shop/page.late0.svelte", "routes/shop/page.late0.fallback.svelte", "routes/shop/page.late0.loader.ts"));
    assert_eq!(region.fields, ["policy"]);
    assert_eq!(region.source, "<script lang=\"ts\">\n  import Badge from \"@src/Badge.svelte\";\n  let { name, policy } = $props();\n  const held = $derived(policy);\n</script>\n\n<p class=\"policy\"><Badge /> {name} returns within {held.text}</p>\n");
    assert_eq!(region.fallback, "<script lang=\"ts\">\n  import Badge from \"@src/Badge.svelte\";\n</script>\n\n<p class=\"waiting\">Reading the policy</p>\n");
    assert_eq!(split.page, "<script lang=\"ts\">\n  import Badge from \"@src/Badge.svelte\";\n  let { name, policy, late0 }: { name: string; policy: Promise<{ text: string }> } = $props();\n</script>\n\n<main>\n  <h1>{name}</h1>\n  {@render late0()}\n</main>\n");
    assert!(region.loader.contains("const policy = read(`/policy/${params.id}`);") && region.loader.contains("const shop = await read("), "{}", region.loader);
    assert!(!split.loader.contains("policy"), "{}", split.loader);
  }

  #[test]
  fn a_field_read_outside_its_await_block_keeps_the_page_waiting() {
    let arena = Allocator::default();
    let loader = crate::parse_with(&arena, "routes/shop/page.loader.ts", LOADER, false).unwrap();
    let page = PAGE.replace("<h1>{name}</h1>", "<h1>{name} {policy}</h1>");
    let split = split(&page, "routes/shop/page.svelte", &loader, "routes/shop/page.loader.ts", &|specifier, export| specifier == "@src/api" && export == "read").unwrap();
    assert!(split.regions.is_empty());
    assert!(split.waits[0].contains("`policy` is read outside `{#await}` as well"), "{:?}", split.waits);
  }

  #[test]
  fn a_field_inside_the_data_a_loader_moved_from_sveltekit_returns_moves_out_the_same_way() {
    let page = "<script>\n  let { data } = $props();\n</script>\n\n<h1>{data.name}</h1>\n{#await data.policy}\n  <p>Reading</p>\n{:then held}\n  <p>{data.name} returns within {held.text}</p>\n{:catch error}\n  <p>{error.message}</p>\n{/await}\n";
    let loader = "import { read } from \"@src/api\";\n\nexport async function load({ params }) {\n  const shop = await read(`/shops/${params.id}`);\n  return { data: { name: shop.name, policy: read(`/policy/${params.id}`) } };\n}\n";
    let arena = Allocator::default();
    let parsed = crate::parse_with(&arena, "routes/shop/page.loader.ts", loader, false).unwrap();
    let split = split(page, "routes/shop/page.svelte", &parsed, "routes/shop/page.loader.ts", &|specifier, export| specifier == "@src/api" && export == "read").unwrap();
    assert!(split.waits.is_empty(), "{:?}", split.waits);
    let [region] = split.regions.as_slice() else { panic!("one part moves") };
    assert_eq!(region.fields, ["policy"]);
    assert_eq!(region.source, "<script>\n  let { data } = $props();\n  const held = $derived(data.policy);\n</script>\n\n<p>{data.name} returns within {held.text}</p>\n");
    assert_eq!(split.page, "<script>\n  let { data, late0 } = $props();\n</script>\n\n<h1>{data.name}</h1>\n{@render late0()}\n");
    assert!(region.loader.contains("return { data: { name: shop.name, policy: read(`/policy/${params.id}`) } };"), "{}", region.loader);
    assert!(split.loader.contains("return { data: { name: shop.name } };"), "{}", split.loader);
  }

}
