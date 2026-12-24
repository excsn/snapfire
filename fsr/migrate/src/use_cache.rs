//! Next's `"use cache"` functions as FSR's `cached(fn, policy)`: the
//! `cacheLife` profile read as the `ttl` Next revalidates at and every
//! `cacheTag` as the policy's tags. A function whose lifetime or tags are not
//! literals is left as written, with a note. A page's or a layout's component
//! marked `"use cache"` becomes `export default cached(function Page() { ... }, policy)`,
//! whose render the render memo keeps; any other component is left as written.

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, Declaration, Expression, Statement};
use oxc_span::{GetSpan, Span};

use crate::edit::Edits;
use crate::items::{drop_named_import, line_range};
use crate::syntax::{argument, is_script, key_value, lossy, parse, Parsed};
use crate::{Pass, Report, Tree};

pub(crate) struct UseCache;

const DIRECTIVE: &str = "use cache";
const HOST: &str = "@snapfire/fsr/host";

/// Each `cacheLife` profile Next ships, with the `revalidate` it names: how long an answer is served before Next refreshes it.
const PROFILES: [(&str, &str); 7] = [("default", "15m"), ("seconds", "1s"), ("minutes", "1m"), ("hours", "1h"), ("days", "1d"), ("weeks", "7d"), ("max", "30d")];

impl Pass for UseCache {
  fn name(&self) -> &'static str {
    "next-use-cache"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let modules: Vec<String> = tree.paths().filter(|p| p.starts_with("app/") && is_script(p)).map(str::to_owned).collect();
    for path in modules {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      if !text.contains(DIRECTIVE) {
        continue;
      }
      if let Some(rewritten) = rewrite(&path, &text, report) {
        tree.insert(path, rewritten);
      }
    }
  }
}

/// Each function declared at module level, `export`ed or not.
fn declared<'p, 'a>(parsed: &'p Parsed<'a>) -> Vec<&'p js::Function<'a>> {
  let mut out = Vec::new();
  for item in parsed.body() {
    let function = match item {
      Statement::FunctionDeclaration(f) => f,
      Statement::ExportDeclaration(export) => match &export.declaration {
        Declaration::FunctionDeclaration(f) => f,
        _ => continue,
      },
      _ => continue,
    };
    out.push(&**function);
  }
  out
}

fn marked(function: &js::Function) -> Option<String> {
  function.body.as_ref()?.directives.iter().map(|d| lossy(d.expression.value)).find(|d| d.starts_with(DIRECTIVE))
}

fn rewrite(path: &str, text: &str, report: &mut Report) -> Option<String> {
  let allocator = Allocator::default();
  let Ok(parsed) = parse(&allocator, path, text) else { return None };
  let whole_file = parsed.program.directives.iter().find(|d| d.expression.value.starts_with(DIRECTIVE));
  if let Some(directive) = whole_file.filter(|d| d.expression.value != DIRECTIVE) {
    report.note(path, parsed.line(directive.span), format!("`\"{}\"` has no FSR counterpart: FSR has no per-visitor cache and keeps no answer remotely; the module is left as written", lossy(directive.expression.value)));
    return None;
  }
  let mut edits = Edits::default();
  let mut rewritten = 0;
  let component_file = path.ends_with(".tsx") || path.ends_with(".jsx");
  let route = crate::lift::route_kind(path).is_some();
  if let Some(function) = default_export(&parsed) {
    let name = function.id.as_ref().map(|id| id.name.to_string()).unwrap_or_else(|| "the default export".to_owned());
    match marked(function).as_deref() {
      None if whole_file.is_none() => {}
      Some(other) if other != DIRECTIVE => report.note(path, parsed.line(function.span), format!("`{name}` is `\"{other}\"`, which has no FSR counterpart: FSR has no per-visitor cache and keeps no render remotely; it is left as written")),
      _ if !route => {
        if component_file {
          report.note(path, parsed.line(function.span), format!("`{name}` is a component marked `\"use cache\"`. FSR keeps the render of a page or a layout only, so it is left as written: mark the page or the layout that renders it"));
        }
      }
      _ => match convert_component(text, &parsed, function, &mut edits) {
        Ok(policy) => {
          rewritten += 1;
          report.note(path, parsed.line(function.span), format!("`{name}` was `\"use cache\"`; it is `cached` with {policy}, so the render memo keeps its render. The host refuses it if what it renders reads the visitor"));
        }
        Err(why) => report.note(path, parsed.line(function.span), format!("`{name}` is `\"use cache\"` and is left as written: {why}")),
      },
    }
  }
  for function in declared(&parsed) {
    let Some(name) = function.id.as_ref().map(|id| id.name.to_string()) else { continue };
    let directive = marked(function);
    match directive.as_deref() {
      None if whole_file.is_none() => continue,
      Some(other) if other != DIRECTIVE => {
        report.note(path, parsed.line(function.span), format!("`{name}` is `\"{other}\"`, which has no FSR counterpart: FSR has no per-visitor cache and keeps no answer remotely; it is left as written"));
        continue;
      }
      _ if component_file && name.starts_with(|c: char| c.is_ascii_uppercase()) => {
        report.note(path, parsed.line(function.span), format!("`{name}` is a component marked `\"use cache\"`. FSR keeps the render of a page or a layout only, so it is left as written: mark the page or the layout that renders it"));
        continue;
      }
      _ => {}
    }
    match convert(text, &parsed, function, &name, &mut edits) {
      Ok(policy) => {
        rewritten += 1;
        report.note(path, parsed.line(function.span), format!("`{name}` was `\"use cache\"`; it is `cached` with {policy}. The build refuses it if it reads the clock, randomness, the session or a method that writes"));
      }
      Err(why) => report.note(path, parsed.line(function.span), format!("`{name}` is `\"use cache\"` and is left as written: {why}")),
    }
  }
  if let Some(directive) = whole_file.filter(|_| rewritten > 0) {
    edits.replace(line_range(text, parsed.range(directive.span)), String::new());
  }
  if rewritten == 0 {
    return None;
  }
  let mut out = edits.apply(text);
  for name in ["cacheLife", "cacheTag", "unstable_cacheLife", "unstable_cacheTag"] {
    if let Some(dropped) = drop_named_import(&out, "next/cache", name) {
      out = dropped;
    }
  }
  let rest = out.trim_start_matches('\n');
  let gap = if rest.starts_with("import ") { "" } else { "\n" };
  Some(format!("import {{ cached }} from \"{HOST}\";\n{gap}{rest}"))
}

/// What one `cacheLife` or `cacheTag` statement in a body says.
enum Said {
  Life(String),
  Tags(Vec<String>),
}

/// `export default function`, named or not.
fn default_export<'p, 'a>(parsed: &'p Parsed<'a>) -> Option<&'p js::Function<'a>> {
  parsed.body().iter().find_map(|item| match item {
    Statement::ExportDefaultDeclaration(export) => match &export.declaration {
      js::ExportDefaultDeclarationKind::FunctionDeclaration(f) => Some(&**f),
      _ => None,
    },
    _ => None,
  })
}

/// The edits that wrap the component `function` in `cached(...)` with its policy. Answers the policy written, for the note.
fn convert_component(text: &str, parsed: &Parsed, function: &js::Function, edits: &mut Edits) -> Result<String, String> {
  let body = function.body.as_ref().ok_or("it has no body")?;
  let (policy, dropped) = policy_of(body)?;
  let span = parsed.range(function.span);
  edits.replace(span.start..span.start, "cached(");
  for span in dropped {
    edits.replace(line_range(text, parsed.range(span)), String::new());
  }
  edits.replace(span.end..span.end, format!(", {policy});"));
  Ok(policy)
}

/// The policy a body's `cacheLife` and `cacheTag` calls say, with the directive and each of those statements to drop.
fn policy_of(body: &js::FunctionBody) -> Result<(String, Vec<Span>), String> {
  let mut ttl = None;
  let mut tags: Vec<String> = Vec::new();
  let mut dropped: Vec<Span> = body.directives.iter().filter(|d| d.expression.value.starts_with(DIRECTIVE)).map(|d| d.span).collect();
  for statement in &body.statements {
    let Some(said) = cache_call(statement)? else { continue };
    match said {
      Said::Life(life) => ttl = Some(life),
      Said::Tags(more) => tags.extend(more),
    }
    dropped.push(statement.span());
  }
  let ttl = ttl.unwrap_or_else(|| profile("default").expect("default is a profile").to_owned());
  let mut policy = format!("{{ ttl: \"{ttl}\"");
  if !tags.is_empty() {
    policy.push_str(&format!(", tags: [{}]", tags.iter().map(|t| format!("{t:?}")).collect::<Vec<_>>().join(", ")));
  }
  policy.push_str(", scope: \"shared\" }");
  Ok((policy, dropped))
}

/// The edits that make `function` a `cached` const. Answers the policy written, for the note.
fn convert(text: &str, parsed: &Parsed, function: &js::Function, name: &str, edits: &mut Edits) -> Result<String, String> {
  let body = function.body.as_ref().ok_or("it has no body")?;
  let (policy, dropped) = policy_of(body)?;
  let head = parsed.range(function.span).start..parsed.range(body.span).start;
  let params = &text[parsed.range(function.params.span)];
  let type_params = function.type_parameters.as_ref().map(|t| &text[parsed.range(t.span)]).unwrap_or("");
  let returns = function.return_type.as_ref().map(|t| &text[parsed.range(t.span)]).unwrap_or("");
  let asynchronous = if function.r#async { "async " } else { "" };
  edits.replace(head, format!("const {name} = cached({asynchronous}{type_params}{params}{returns} => "));
  for span in dropped {
    edits.replace(line_range(text, parsed.range(span)), String::new());
  }
  let end = parsed.range(body.span).end;
  edits.replace(end..end, format!(", {policy});"));
  Ok(policy)
}

fn profile(name: &str) -> Option<&'static str> {
  PROFILES.iter().find(|(profile, _)| *profile == name).map(|(_, ttl)| *ttl)
}

/// What a `cacheLife(...)` or `cacheTag(...)` statement says. `None` for any other statement. The error says why one cannot be read.
fn cache_call(statement: &Statement) -> Result<Option<Said>, String> {
  let Statement::ExpressionStatement(expression) = statement else { return Ok(None) };
  let Expression::CallExpression(call) = &expression.expression else { return Ok(None) };
  let Expression::Identifier(callee) = &call.callee else { return Ok(None) };
  match callee.name.as_str() {
    "cacheLife" | "unstable_cacheLife" => {
      let [life] = call.arguments.as_slice() else { return Err("its `cacheLife` takes one profile".to_owned()) };
      Ok(Some(Said::Life(life_of(argument(life))?)))
    }
    "cacheTag" | "unstable_cacheTag" => {
      let mut tags = Vec::new();
      for tag in &call.arguments {
        match argument(tag) {
          Expression::StringLiteral(s) => tags.push(lossy(s.value)),
          _ => return Err("a `cacheTag` names a tag the build cannot read; FSR's tags are string literals".to_owned()),
        }
      }
      Ok(Some(Said::Tags(tags)))
    }
    _ => Ok(None),
  }
}

/// The `ttl` a `cacheLife` argument names: a profile Next ships by its `revalidate`; an object by its `revalidate` in seconds, else its `expire`.
fn life_of(life: &Expression) -> Result<String, String> {
  match life {
    Expression::StringLiteral(s) => {
      let name = lossy(s.value);
      profile(&name).map(str::to_owned).ok_or_else(|| format!("its `cacheLife` names the profile `{name}`, which `next.config` defines and the migration does not read; write its lifetime into `cached` by hand"))
    }
    Expression::ObjectExpression(object) => {
      let mut revalidate = None;
      let mut expire = None;
      for property in &object.properties {
        let Some((key, value)) = key_value(property) else { return Err("its `cacheLife` object holds a field the migration cannot read".to_owned()) };
        let seconds = match value {
          Expression::NumericLiteral(n) if n.value >= 1.0 && n.value.fract() == 0.0 => Some(n.value as u64),
          _ => None,
        };
        match key {
          "revalidate" => revalidate = Some(seconds.ok_or("its `cacheLife` `revalidate` is not a whole number of seconds")?),
          "expire" => expire = Some(seconds.ok_or("its `cacheLife` `expire` is not a whole number of seconds")?),
          "stale" => {}
          other => return Err(format!("its `cacheLife` names `{other}`, which Next does not read")),
        }
      }
      revalidate.or(expire).map(|seconds| format!("{seconds}s")).ok_or_else(|| "its `cacheLife` object names neither `revalidate` nor `expire`".to_owned())
    }
    _ => Err("its `cacheLife` profile is not a literal".to_owned()),
  }
}

#[cfg(test)]
mod tests {
  use crate::{migrate, Tree};

  fn tree(files: &[(&str, &str)]) -> Tree {
    let mut t = Tree::new();
    for (p, s) in files {
      t.insert(*p, *s);
    }
    t
  }

  const PAGE: &str = "export default function Page() {\n  return <main />;\n}\n";
  const PACKAGE: &str = r#"{ "dependencies": { "next": "latest" } }"#;

  #[test]
  fn a_use_cache_function_with_its_life_and_tag_is_a_cached_function_and_a_note() {
    let module = "import { cacheLife, cacheTag } from \"next/cache\";\n\nexport async function getProducts(category: string): Promise<string[]> {\n  \"use cache\";\n  cacheLife(\"minutes\");\n  cacheTag(\"x\");\n  return [category];\n}\n";
    let (out, report) = migrate(&tree(&[("package.json", PACKAGE), ("app/page.tsx", PAGE), ("app/data.ts", module)]));
    let data = out.text("app/routes/data.ts").or_else(|| out.text("app/data.ts")).unwrap_or_else(|| panic!("{:?}", out.paths().collect::<Vec<_>>()));
    assert_eq!(
      data,
      "import { cached } from \"@snapfire/fsr/host\";\n\nexport const getProducts = cached(async (category: string): Promise<string[]> => {\n  return [category];\n}, { ttl: \"1m\", tags: [\"x\"], scope: \"shared\" });\n"
    );
    let notes: Vec<&str> = report.notes.iter().map(|n| n.message.as_str()).collect();
    assert!(notes.iter().any(|n| n.starts_with("`getProducts` was `\"use cache\"`; it is `cached` with { ttl: \"1m\", tags: [\"x\"], scope: \"shared\" }")), "{notes:?}");
  }

  #[test]
  fn every_profile_next_ships_is_its_revalidate_and_an_object_is_its_seconds() {
    for (life, ttl) in [("\"default\"", "15m"), ("\"seconds\"", "1s"), ("\"hours\"", "1h"), ("\"days\"", "1d"), ("\"weeks\"", "7d"), ("\"max\"", "30d"), ("{ stale: 60, revalidate: 120, expire: 3600 }", "120s"), ("{ expire: 600 }", "600s")] {
      let module = format!("import {{ cacheLife }} from \"next/cache\";\n\nexport async function load() {{\n  \"use cache\";\n  cacheLife({life});\n  return 1;\n}}\n");
      let (out, _) = migrate(&tree(&[("package.json", PACKAGE), ("app/page.tsx", PAGE), ("app/data.ts", &module)]));
      let data = out.text("app/routes/data.ts").or_else(|| out.text("app/data.ts")).unwrap();
      assert!(data.contains(&format!("{{ ttl: \"{ttl}\", scope: \"shared\" }}")), "{life}: {data}");
    }
  }

  #[test]
  fn a_use_cache_function_naming_no_life_takes_the_default_profile() {
    let module = "export async function load() {\n  \"use cache\";\n  return 1;\n}\n";
    let (out, _) = migrate(&tree(&[("package.json", PACKAGE), ("app/page.tsx", PAGE), ("app/data.ts", module)]));
    let data = out.text("app/routes/data.ts").or_else(|| out.text("app/data.ts")).unwrap();
    assert!(data.contains("}, { ttl: \"15m\", scope: \"shared\" });"), "{data}");
  }

  #[test]
  fn a_module_marked_use_cache_makes_each_of_its_functions_cached() {
    let module = "\"use cache\";\n\nimport { cacheTag } from \"next/cache\";\n\nexport async function a() {\n  cacheTag(\"a\");\n  return 1;\n}\n\nexport async function b() {\n  return 2;\n}\n";
    let (out, _) = migrate(&tree(&[("package.json", PACKAGE), ("app/page.tsx", PAGE), ("app/data.ts", module)]));
    let data = out.text("app/routes/data.ts").or_else(|| out.text("app/data.ts")).unwrap();
    assert!(!data.contains("use cache") && !data.contains("next/cache"), "{data}");
    assert!(data.contains("export const a = cached(async () => {\n  return 1;\n}, { ttl: \"15m\", tags: [\"a\"], scope: \"shared\" });"), "{data}");
    assert!(data.contains("export const b = cached(async () => {\n  return 2;\n}, { ttl: \"15m\", scope: \"shared\" });"), "{data}");
  }

  #[test]
  fn a_life_or_tag_the_migration_cannot_read_leaves_the_function_as_written_with_a_note() {
    for (line, why) in [("cacheLife(\"biweekly\");", "the profile `biweekly`"), ("cacheTag(id);", "a `cacheTag` names a tag the build cannot read"), ("cacheLife(life);", "is not a literal")] {
      let module = format!("import {{ cacheLife, cacheTag }} from \"next/cache\";\n\nconst life = \"hours\";\n\nexport async function load(id: string) {{\n  \"use cache\";\n  {line}\n  return id;\n}}\n");
      let (out, report) = migrate(&tree(&[("package.json", PACKAGE), ("app/page.tsx", PAGE), ("app/data.ts", &module)]));
      let data = out.text("app/routes/data.ts").or_else(|| out.text("app/data.ts")).unwrap();
      assert!(data.contains("export async function load(id: string) {\n  \"use cache\";"), "{line}: {data}");
      assert!(!data.contains("cached("), "{line}: {data}");
      let notes: Vec<&str> = report.notes.iter().map(|n| n.message.as_str()).collect();
      assert!(notes.iter().any(|n| n.starts_with("`load` is `\"use cache\"` and is left as written") && n.contains(why)), "{line}: {notes:?}");
    }
  }

  #[test]
  fn a_private_or_remote_cache_is_left_as_written_with_a_note() {
    let module = "export async function load() {\n  \"use cache: private\";\n  return 1;\n}\n";
    let (out, report) = migrate(&tree(&[("package.json", PACKAGE), ("app/page.tsx", PAGE), ("app/data.ts", module)]));
    let data = out.text("app/routes/data.ts").or_else(|| out.text("app/data.ts")).unwrap();
    assert!(data.contains("\"use cache: private\""), "{data}");
    assert!(report.notes.iter().any(|n| n.message.starts_with("`load` is `\"use cache: private\"`")), "{:?}", report.notes);
  }

  #[test]
  fn a_use_cache_page_is_a_cached_page_with_its_life_and_tags_and_a_note() {
    let page = "import { cacheLife, cacheTag } from \"next/cache\";\n\nexport default function Page() {\n  \"use cache\";\n  cacheLife(\"hours\");\n  cacheTag(\"catalog\");\n  return <main>hi</main>;\n}\n";
    let (out, report) = migrate(&tree(&[("package.json", PACKAGE), ("app/page.tsx", page)]));
    let page = out.text("app/routes/page.tsx").unwrap_or_else(|| panic!("{:?}", out.paths().collect::<Vec<_>>()));
    assert_eq!(page, "import { cached } from \"@snapfire/fsr/host\";\n\nexport default cached(function Page() {\n  return <main>hi</main>;\n}, { ttl: \"1h\", tags: [\"catalog\"], scope: \"shared\" });\n");
    let notes: Vec<&str> = report.notes.iter().map(|n| n.message.as_str()).collect();
    assert!(notes.iter().any(|n| n.starts_with("`Page` was `\"use cache\"`; it is `cached` with { ttl: \"1h\", tags: [\"catalog\"], scope: \"shared\" }, so the render memo keeps its render")), "{notes:?}");
  }

  #[test]
  fn a_use_cache_page_that_awaits_has_its_await_lifted_into_the_loader_and_stays_cached() {
    let data = "export async function getProducts(): Promise<string[]> {\n  return [\"hat\"];\n}\n";
    let page = "import { getProducts } from \"./data\";\n\nexport default async function Page() {\n  \"use cache\";\n  const products = await getProducts();\n  return <ul>{products.map((p) => <li key={p}>{p}</li>)}</ul>;\n}\n";
    let (out, report) = migrate(&tree(&[("package.json", PACKAGE), ("app/page.tsx", page), ("app/data.ts", data)]));
    let page = out.text("app/routes/page.tsx").unwrap_or_else(|| panic!("{:?}", out.paths().collect::<Vec<_>>()));
    assert!(page.contains("export default cached(function Page("), "{page}\n{:?}", report.notes);
    assert!(page.contains("}, { ttl: \"15m\", scope: \"shared\" });"), "{page}");
    assert!(!page.contains("await"), "the await moved to the loader: {page}");
    let loader = out.text("app/routes/page.loader.ts").unwrap_or_else(|| panic!("{:?}", out.paths().collect::<Vec<_>>()));
    assert!(loader.contains("getProducts()"), "{loader}");
  }

  #[test]
  fn a_use_cache_component_that_is_not_a_page_or_a_layout_is_left_as_written_with_a_note() {
    let card = "export function Card() {\n  \"use cache\";\n  return <b>card</b>;\n}\n";
    let (out, report) = migrate(&tree(&[("package.json", PACKAGE), ("app/page.tsx", PAGE), ("app/card.tsx", card)]));
    let card = out.text("app/routes/card.tsx").or_else(|| out.text("app/card.tsx")).unwrap_or_else(|| panic!("{:?}", out.paths().collect::<Vec<_>>()));
    assert!(card.contains("export function Card() {\n  \"use cache\";"), "{card}");
    assert!(!card.contains("cached("), "{card}");
    assert!(report.notes.iter().any(|n| n.message.starts_with("`Card` is a component marked `\"use cache\"`. FSR keeps the render of a page or a layout only")), "{:?}", report.notes);
  }
}
