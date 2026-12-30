//! Next's navigation hooks, rewritten onto FSR's: `usePathname`, `useSearchParams` and `useParams` become `usePath`, `useQuery` and `useParams` from the React adapter. What a `useRouter()` answer is called for becomes `navigate`, `refresh`, `prefetch` or the browser's own history.

use std::collections::BTreeSet;
use std::ops::Range;

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, ArrayExpressionElement, BindingPattern, Expression, ImportDeclarationSpecifier, ModuleExportName, Statement};
use oxc_ast_visit::{walk, Visit};
use oxc_span::{GetSpan, Span};

use crate::edit::Edits;
use crate::items::line_range;
use crate::syntax::{import_specifiers, is_script, lossy, parse, Parsed};
use crate::{Pass, Report, Tree};

const NEXT_NAVIGATION: &str = "next/navigation";
const REACT_ADAPTER: &str = "@snapfire/fsr/client/react";
const CLIENT: &str = "@snapfire/fsr/client";

/// Each hook of `next/navigation` this pass moves, with the hook of the React adapter that answers the same thing. The router has none: its calls become functions of the client.
const HOOKS: [(&str, Option<&str>); 4] = [("usePathname", Some("usePath")), ("useSearchParams", Some("useQuery")), ("useParams", Some("useParams")), ("useRouter", None)];

pub(crate) struct NavigationHooks;

impl Pass for NavigationHooks {
  fn name(&self) -> &'static str {
    "next-navigation-hooks"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let scripts: Vec<String> = tree.paths().filter(|p| p.starts_with("app/") && is_script(p)).map(str::to_owned).collect();
    for path in scripts {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      if !text.contains(NEXT_NAVIGATION) {
        continue;
      }
      let allocator = Allocator::default();
      let Ok(parsed) = parse(&allocator, &path, &text) else { continue };
      if let Some(moved) = rewritten(&path, &text, &parsed, report) {
        tree.insert(path, moved);
      }
    }
  }
}

/// A hook the file imports from `next/navigation`: which one and the name the file calls it by.
struct Imported {
  hook: &'static str,
  local: String,
}

fn rewritten(path: &str, text: &str, parsed: &Parsed, report: &mut Report) -> Option<String> {
  let mut edits = Edits::default();
  let mut imported: Vec<Imported> = Vec::new();
  // Each import of `next/navigation` this pass rewrites: its whole line and what is left of it.
  let mut imports: Vec<(Range<usize>, String)> = Vec::new();
  for item in parsed.body() {
    let Statement::ImportDeclaration(import) = item else { continue };
    if lossy(import.source.value) != NEXT_NAVIGATION || import.import_kind.is_type() {
      continue;
    }
    let mut kept: Vec<String> = Vec::new();
    let mut moved = false;
    for specifier in import_specifiers(import) {
      let ImportDeclarationSpecifier::ImportSpecifier(named) = specifier else {
        kept.push(text[parsed.range(specifier.span())].to_owned());
        continue;
      };
      let name = match &named.imported {
        ModuleExportName::IdentifierName(i) => i.name.to_string(),
        ModuleExportName::IdentifierReference(i) => i.name.to_string(),
        ModuleExportName::StringLiteral(s) => lossy(s.value),
      };
      match HOOKS.iter().find(|(hook, _)| *hook == name) {
        Some((hook, _)) if !named.import_kind.is_type() => {
          imported.push(Imported { hook, local: named.local.name.to_string() });
          moved = true;
        }
        _ => kept.push(text[parsed.range(named.span)].to_owned()),
      }
    }
    if !moved {
      continue;
    }
    let line = if kept.is_empty() { String::new() } else { format!("import {{ {} }} from \"{NEXT_NAVIGATION}\";\n", kept.join(", ")) };
    imports.push((line_range(text, parsed.range(import.span)), line));
  }
  if imported.is_empty() {
    return None;
  }

  let mut found = Found { imported: &imported, calls: Vec::new(), bound: Vec::new(), methods: Vec::new(), references: Vec::new(), listed: Vec::new() };
  found.visit_program(&parsed.program);

  let mut adapter: BTreeSet<String> = BTreeSet::new();
  let mut client: BTreeSet<&'static str> = BTreeSet::new();
  let mut router_kept: BTreeSet<String> = BTreeSet::new();
  for (hook, local, callee) in &found.calls {
    let Some((_, Some(ours))) = HOOKS.iter().find(|(name, _)| name == hook) else { continue };
    match local == hook {
      true => {
        edits.replace(parsed.range(*callee), *ours);
        adapter.insert((*ours).to_owned());
      }
      false => {
        adapter.insert(format!("{ours} as {local}"));
      }
    }
  }

  for bound in &found.bound {
    let mut handled: Vec<Range<usize>> = Vec::new();
    let mut left = false;
    for method in found.methods.iter().filter(|method| method.object == bound.name) {
      let args: Vec<&str> = method.args.iter().map(|span| &text[parsed.range(*span)]).collect();
      let with = match (bound.hook, method.name.as_str(), args.as_slice()) {
        ("useRouter", "push", [to]) => Some(call(&mut client, "navigate", &[to])),
        ("useRouter", "push", [to, options]) => Some(call(&mut client, "navigate", &[to, "true", options])),
        ("useRouter", "replace", [to]) => Some(call(&mut client, "navigate", &[to, "false"])),
        ("useRouter", "replace", [to, options]) => Some(call(&mut client, "navigate", &[to, "false", options])),
        ("useRouter", "refresh", []) => Some(call(&mut client, "refresh", &[])),
        ("useRouter", "prefetch", [to]) => Some(call(&mut client, "prefetch", &[to])),
        ("useRouter", "back", []) => Some("history.back()".to_owned()),
        ("useRouter", "forward", []) => Some("history.forward()".to_owned()),
        ("useSearchParams", "get", [key]) => literal(key).map(|key| format!("({} ?? null)", field(&bound.name, &key))),
        ("useSearchParams", "has", [key]) => literal(key).map(|key| format!("(\"{key}\" in {})", bound.name)),
        _ => None,
      };
      match with {
        Some(with) => {
          let call = parsed.range(method.call);
          // What the arguments hold is rewritten on its own, so only what stands around them is replaced here.
          match (bound.hook, method.args.as_slice()) {
            ("useRouter", [first, .., last]) => {
              let (first, last) = (parsed.range(*first), parsed.range(*last));
              edits.replace(call.start..first.start, format!("{}(", with.split('(').next().unwrap_or_default()));
              edits.replace(last.start..last.start, if method.name == "push" { "true, " } else { "false, " });
              edits.replace(last.end..call.end, ")");
            }
            ("useRouter", [only]) => {
              let only = parsed.range(*only);
              edits.replace(call.start..only.start, format!("{}(", with.split('(').next().unwrap_or_default()));
              edits.replace(only.end..call.end, if method.name == "replace" { ", false)" } else { ")" });
            }
            _ => edits.replace(call, with),
          }
          handled.push(parsed.range(method.object_span));
        }
        None => {
          left = true;
          handled.push(parsed.range(method.object_span));
          report.note(path, parsed.line(method.call), format!("`{}.{}` has no counterpart this pass writes; {}, so it was left for you", bound.name, method.name, what(bound.hook)));
        }
      }
    }
    for (name, span) in &found.references {
      let at = parsed.range(*span);
      if *name != bound.name || handled.iter().any(|range| *range == at) {
        continue;
      }
      match bound.hook == "useRouter" && found.listed.iter().any(|listed| parsed.range(*listed) == at) {
        true => edits.replace(with_comma(text, at), ""),
        false => {
          left = true;
          report.note(path, parsed.line(*span), format!("`{}` is used as a value; {}, so it was left for you", bound.name, what(bound.hook)));
        }
      }
    }
    match (bound.hook, left) {
      ("useRouter", false) => edits.replace(line_range(text, parsed.range(bound.declaration)), ""),
      ("useRouter", true) => router_kept.extend(imported.iter().filter(|imported| imported.hook == "useRouter").map(|imported| if imported.local == "useRouter" { imported.local.clone() } else { format!("useRouter as {}", imported.local) })),
      _ => {}
    }
  }

  let mut lines = String::new();
  if !router_kept.is_empty() {
    lines.push_str(&format!("import {{ {} }} from \"{NEXT_NAVIGATION}\";\n", router_kept.into_iter().collect::<Vec<_>>().join(", ")));
  }
  if !adapter.is_empty() {
    lines.push_str(&format!("import {{ {} }} from \"{REACT_ADAPTER}\";\n", adapter.into_iter().collect::<Vec<_>>().join(", ")));
  }
  if !client.is_empty() {
    lines.push_str(&format!("import {{ {} }} from \"{CLIENT}\";\n", client.into_iter().collect::<Vec<_>>().join(", ")));
  }
  for (i, (range, line)) in imports.into_iter().enumerate() {
    edits.replace(range, if i == 0 { format!("{line}{lines}") } else { line });
  }
  // `search.get("q") ?? "a"` has its own default.
  let mut out = edits.apply(text);
  for operator in ["??", "||"] {
    let left = format!(" ?? null) {operator}");
    while let Some(at) = out.find(&left) {
      let Some(open) = out[..at].rfind('(') else { break };
      out.replace_range(at..at + left.len(), &format!(" {operator}"));
      out.replace_range(open..open + 1, "");
    }
  }
  Some(crate::items::tidy(&out))
}

/// What a note says FSR has in place of the hook's answer.
fn what(hook: &str) -> &'static str {
  match hook {
    "useRouter" => "FSR has no router object: `navigate`, `refresh` and `prefetch` from `@snapfire/fsr/client` move between pages",
    _ => "`useQuery()` answers an object of the query's values by name",
  }
}

/// A call of `function` from the client with `args`, which the file then imports.
fn call(client: &mut BTreeSet<&'static str>, function: &'static str, args: &[&str]) -> String {
  client.insert(function);
  format!("{function}({})", args.join(", "))
}

/// The text of a string literal written with either quote and no escape. None for anything else.
fn literal(source: &str) -> Option<String> {
  let inner = source.strip_prefix('"').and_then(|rest| rest.strip_suffix('"')).or_else(|| source.strip_prefix('\'').and_then(|rest| rest.strip_suffix('\'')))?;
  (!inner.contains(['\\', '"', '\''])).then(|| inner.to_owned())
}

/// `object.key` when `key` is an identifier, else `object["key"]`.
fn field(object: &str, key: &str) -> String {
  let identifier = key.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$') && key.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '$');
  if identifier { format!("{object}.{key}") } else { format!("{object}[\"{key}\"]") }
}

/// `range` with the comma that follows it and the space after, else with the comma before it: an element of a list taken out whole.
pub(crate) fn with_comma(text: &str, range: Range<usize>) -> Range<usize> {
  let after = &text[range.end..];
  let spaces = after.len() - after.trim_start_matches([' ', '\t']).len();
  if after[spaces..].starts_with(',') {
    let rest = &after[spaces + 1..];
    let gap = rest.len() - rest.trim_start_matches([' ', '\t']).len();
    return range.start..range.end + spaces + 1 + gap;
  }
  let before = text[..range.start].trim_end_matches([' ', '\t']);
  match before.ends_with(',') {
    true => before.len() - 1..range.end,
    false => range,
  }
}

/// A name bound to what a hook answered: `const router = useRouter()`.
struct Bound {
  hook: &'static str,
  name: String,
  declaration: Span,
}

/// A method called on a name: `router.push(to)`.
struct Method {
  object: String,
  object_span: Span,
  name: String,
  call: Span,
  args: Vec<Span>,
}

struct Found<'i> {
  imported: &'i [Imported],
  /// Each call of an imported hook: the hook, the name it is called by and the callee.
  calls: Vec<(&'static str, String, Span)>,
  bound: Vec<Bound>,
  methods: Vec<Method>,
  references: Vec<(String, Span)>,
  /// Each identifier that is an element of an array, as a dependency list holds one.
  listed: Vec<Span>,
}

impl<'i> Found<'i> {
  fn hook_called<'a>(&self, e: &Expression<'a>) -> Option<(&'static str, String, Span)> {
    let Expression::CallExpression(call) = e else { return None };
    let Expression::Identifier(callee) = &call.callee else { return None };
    let imported = self.imported.iter().find(|imported| imported.local == callee.name.as_str())?;
    Some((imported.hook, imported.local.clone(), callee.span))
  }
}

impl<'a, 'i> Visit<'a> for Found<'i> {
  fn visit_variable_declaration(&mut self, declaration: &js::VariableDeclaration<'a>) {
    if let [declarator] = declaration.declarations.as_slice() {
      if let (BindingPattern::BindingIdentifier(name), Some(init)) = (&declarator.id, &declarator.init) {
        if let Some((hook, _, _)) = self.hook_called(init) {
          if hook == "useRouter" || hook == "useSearchParams" {
            self.bound.push(Bound { hook, name: name.name.to_string(), declaration: declaration.span });
          }
        }
      }
    }
    walk::walk_variable_declaration(self, declaration);
  }

  fn visit_call_expression(&mut self, call: &js::CallExpression<'a>) {
    if let Expression::Identifier(callee) = &call.callee {
      if let Some(imported) = self.imported.iter().find(|imported| imported.local == callee.name.as_str()) {
        self.calls.push((imported.hook, imported.local.clone(), callee.span));
      }
    }
    if let Expression::StaticMemberExpression(member) = &call.callee {
      if let Expression::Identifier(object) = &member.object {
        self.methods.push(Method { object: object.name.to_string(), object_span: object.span, name: member.property.name.to_string(), call: call.span, args: call.arguments.iter().map(|argument| argument.span()).collect() });
      }
    }
    walk::walk_call_expression(self, call);
  }

  fn visit_array_expression(&mut self, array: &js::ArrayExpression<'a>) {
    for element in &array.elements {
      if let ArrayExpressionElement::Identifier(identifier) = element {
        self.listed.push(identifier.span);
      }
    }
    walk::walk_array_expression(self, array);
  }

  fn visit_identifier_reference(&mut self, identifier: &js::IdentifierReference<'a>) {
    self.references.push((identifier.name.to_string(), identifier.span));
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

  const PACKAGE: (&str, &str) = ("package.json", r#"{ "dependencies": { "next": "latest" } }"#);
  const PAGE: (&str, &str) = ("app/page.tsx", "export default function Page() {\n  return <main />;\n}\n");

  /// REQUESTS 11.137.
  #[test]
  fn the_read_hooks_are_imported_from_the_react_adapter_under_fsrs_names() {
    let nav = "\"use client\";\nimport { useParams, usePathname, useSearchParams } from \"next/navigation\";\n\nexport function Crumbs() {\n  const pathname = usePathname();\n  const params = useParams();\n  const searchParams = useSearchParams();\n  const tag = searchParams.get(\"tag\");\n  const sorted = searchParams.has(\"sort-by\");\n  return <p>{pathname} {params.id} {tag} {String(sorted)}</p>;\n}\n";
    let (out, report) = migrate(&tree(&[PACKAGE, PAGE, ("components/crumbs.tsx", nav)]));
    let nav = out.text("app/src/components/crumbs.tsx").unwrap();
    assert!(nav.contains("import { useParams, usePath, useQuery } from \"@snapfire/fsr/client/react\";"), "{nav}");
    assert!(!nav.contains("next/navigation") && !nav.contains("usePathname") && !nav.contains("useSearchParams"), "{nav}");
    assert!(nav.contains("const pathname = usePath();") && nav.contains("const params = useParams();") && nav.contains("const searchParams = useQuery();"), "{nav}");
    assert!(nav.contains("const tag = (searchParams.tag ?? null);") && nav.contains("const sorted = (\"sort-by\" in searchParams);"), "{nav}");
    let notes: Vec<String> = report.notes.iter().map(|n| n.to_string()).collect();
    assert!(!notes.iter().any(|n| n.contains("crumbs.tsx")), "{notes:?}");
  }

  /// REQUESTS 11.137.
  #[test]
  fn what_a_router_is_called_for_becomes_the_clients_functions() {
    let filter = "\"use client\";\nimport { useEffect } from \"react\";\nimport { notFound, useRouter } from \"next/navigation\";\n\nexport function Filter({ tags }: { tags: string[] }) {\n  const router = useRouter();\n  useEffect(() => {\n    router.prefetch(\"/shop\");\n  }, [router, tags]);\n  if (tags.length === 0) notFound();\n  return (\n    <div>\n      <button onClick={() => router.push(`/shop?tag=${tags[0]}`)}>first</button>\n      <button onClick={() => router.replace(\"/shop\", { scroll: false })}>clear</button>\n      <button onClick={() => router.refresh()}>again</button>\n      <button onClick={() => router.back()}>back</button>\n    </div>\n  );\n}\n";
    let (out, report) = migrate(&tree(&[PACKAGE, PAGE, ("components/filter.tsx", filter)]));
    let filter = out.text("app/src/components/filter.tsx").unwrap();
    assert!(filter.contains("import { navigate, prefetch, refresh } from \"@snapfire/fsr/client\";"), "{filter}");
    assert!(!filter.contains("useRouter") && !filter.contains("router"), "{filter}");
    assert!(filter.contains("prefetch(\"/shop\");") && filter.contains("}, [tags]);"), "{filter}");
    assert!(filter.contains("navigate(`/shop?tag=${tags[0]}`)") && filter.contains("navigate(\"/shop\", false, { scroll: false })"), "{filter}");
    assert!(filter.contains("onClick={() => refresh()}") && filter.contains("onClick={() => history.back()}"), "{filter}");
    let notes: Vec<String> = report.notes.iter().map(|n| n.to_string()).collect();
    assert!(!notes.iter().any(|n| n.contains("filter.tsx") && n.contains("router")), "{notes:?}");
  }

  /// REQUESTS 11.137.
  #[test]
  fn a_use_the_pass_cannot_write_is_a_note_and_the_binding_stays() {
    let odd = "\"use client\";\nimport { useRouter, useSearchParams } from \"next/navigation\";\n\nexport function Odd() {\n  const router = useRouter();\n  const searchParams = useSearchParams();\n  track(router);\n  return <p>{searchParams.toString()}</p>;\n}\n";
    let (out, report) = migrate(&tree(&[PACKAGE, PAGE, ("components/odd.tsx", odd)]));
    let odd = out.text("app/src/components/odd.tsx").unwrap();
    assert!(odd.contains("const router = useRouter();") && odd.contains("track(router);"), "{odd}");
    assert!(odd.contains("const searchParams = useQuery();") && odd.contains("searchParams.toString()"), "{odd}");
    let notes: Vec<String> = report.notes.iter().map(|n| n.to_string()).collect();
    assert!(notes.iter().any(|n| n.contains("odd.tsx") && n.contains("`router` is used as a value")), "{notes:?}");
    assert!(notes.iter().any(|n| n.contains("odd.tsx") && n.contains("`searchParams.toString`")), "{notes:?}");
  }
}
