use std::path::PathBuf;

use snapfire_fsr_ir::{Expr, Stmt};
use snapfire_fsr_lower::component::ComponentSet;

fn let_at(body: &[Stmt], local: &str) -> Option<usize> {
  body.iter().position(|s| matches!(s, Stmt::Let { name, .. } if name == local))
}

fn loop_body(body: &[Stmt]) -> &[Stmt] {
  body.iter().find_map(|s| match s {
    Stmt::ForOf { body, .. } => Some(body.as_slice()),
    _ => None,
  }).unwrap_or_else(|| panic!("no loop: {body:?}"))
}

/// `stmt` writes the local `name`: a `Set` of it or a write in place through it.
fn writes(stmt: &Stmt, name: &str) -> bool {
  match stmt {
    Stmt::Set { name: set, .. } => set == name,
    Stmt::Expr(expr) => {
      let text = format!("{expr:?}");
      text.contains("Overwrite") && text.contains(&format!("Var(\"{name}\")"))
    }
    _ => false,
  }
}

fn app(tag: &str, files: &[(&str, &str)]) -> PathBuf {
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr_builtins_{}_{tag}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  for (name, source) in files {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, source).unwrap();
  }
  dir
}

#[test]
fn a_loader_reads_a_class_declared_at_module_level() {
  let source = "class Foo {\n  a: number;\n  constructor() {\n    this.a = 1;\n  }\n  get() {\n    return this.a + 1;\n  }\n}\nexport async function load() {\n  const f = new Foo();\n  return { a: f.a, b: f.get() };\n}\n";
  let dir = app("module_class", &[("routes/a/page.loader.ts", source)]);
  ComponentSet::new(&dir).lower_loader("routes/a/page.loader.ts").unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn a_function_value_lowers_behind_a_condition_and_behind_an_optional_call() {
  let lowers = |tag: &str, helper: &str| {
    let source = format!("const pick = (f, x) => {helper};\nexport async function load() {{\n  return {{ a: pick((n) => n + 1, 1) }};\n}}\n");
    let dir = app(tag, &[("routes/a/page.loader.ts", &source)]);
    ComponentSet::new(&dir).lower_loader("routes/a/page.loader.ts").map(|_| ()).map_err(|e| e.to_string())
  };
  assert_eq!(lowers("cond_call", "(f ? f(x) : null)"), Ok(()));
  assert_eq!(lowers("opt_call", "f?.(x)"), Ok(()));
}

#[test]
fn find_index_lowers_beside_find() {
  let dir = app(
    "find_index",
    &[(
      "routes/a/page.loader.ts",
      "export async function load({ params }) {\n  const at = [\"a\", \"b\", \"c\"].findIndex((s) => s === params.slug);\n  const hit = [\"a\", \"b\", \"c\"].find((s) => s === params.slug);\n  return { at, hit };\n}\n",
    )],
  );
  let body = ComponentSet::new(&dir).lower_loader("routes/a/page.loader.ts").unwrap();
  assert!(matches!(&body[0], Stmt::Let { expr: Expr::FindIndex(..), .. }), "{body:?}");
  assert!(matches!(&body[1], Stmt::Let { expr: Expr::Find(..), .. }), "{body:?}");
}

#[test]
fn a_residue_names_the_rewrite_that_does_the_same_thing() {
  let dir = app(
    "hint",
    &[(
      "routes/a/page.loader.ts",
      "export async function load({ query }) {\n  while (query.more) {\n    poll();\n  }\n  return {};\n}\n",
    )],
  );
  let err = ComponentSet::new(&dir).lower_loader("routes/a/page.loader.ts").unwrap_err().to_string();
  let (first, hint) = err.split_once('\n').unwrap_or_else(|| panic!("a residue is two lines: {err}"));
  assert!(first.ends_with("`while`, a loop whose length the build cannot know"), "{first}");
  assert!(first.starts_with("routes/a/page.loader.ts:2:3:"), "the line and column stay first: {first}");
  assert!(hint.starts_with("  ") && hint.contains("`map`, `filter`, `reduce`"), "the hint is indented and names the rewrite: {hint:?}");
}

/// Weight enough to be worth a name: ten rows of two fields.
const BIG: &str = "export const ROWS = [\n  { slug: \"a\", n: 1, on: true },\n  { slug: \"b\", n: 2, on: true },\n  { slug: \"c\", n: 3, on: true },\n  { slug: \"d\", n: 4, on: true },\n  { slug: \"e\", n: 5, on: true },\n  { slug: \"f\", n: 6, on: true },\n  { slug: \"g\", n: 7, on: true },\n  { slug: \"h\", n: 8, on: true },\n  { slug: \"i\", n: 9, on: true },\n  { slug: \"j\", n: 10, on: true },\n  { slug: \"k\", n: 11, on: true },\n  { slug: \"l\", n: 12, on: true },\n  { slug: \"m\", n: 13, on: true },\n  { slug: \"n\", n: 14, on: true },\n  { slug: \"o\", n: 15, on: true },\n  { slug: \"p\", n: 16, on: true },\n];\nexport const ONE = { slug: \"a\" };\nexport const LIMIT = 3;\n";

#[test]
fn a_large_module_constant_is_named_once_however_many_bodies_read_it() {
  let dir = app(
    "consts",
    &[
      ("src/rows.ts", BIG),
      ("routes/a/page.loader.ts", "import { ROWS } from \"@src/rows\";\nexport async function load({ params }) {\n  return { at: ROWS.findIndex((r) => r.slug === params.slug), all: ROWS };\n}\n"),
      ("routes/b/page.loader.ts", "import { ROWS } from \"@src/rows\";\nexport async function load() {\n  return { n: ROWS.length };\n}\n"),
    ],
  );
  let mut set = ComponentSet::new(&dir);
  let a = set.lower_loader("routes/a/page.loader.ts").unwrap();
  let b = set.lower_loader("routes/b/page.loader.ts").unwrap();

  assert_eq!(set.consts.keys().collect::<Vec<_>>(), vec!["src/rows.ts#ROWS"], "one entry for one constant");
  let refs = |body: &snapfire_fsr_ir::Body| {
    let mut n = 0;
    for stmt in body {
      if let Stmt::Return(expr) = stmt {
        expr.visit(&mut |e| {
          if matches!(e, Expr::Const(key) if key == "src/rows.ts#ROWS") {
            n += 1;
          }
        });
      }
    }
    n
  };
  assert_eq!(refs(&a), 2, "both reads in one body are references: {a:?}");
  assert_eq!(refs(&b), 1, "{b:?}");
}

#[test]
fn a_small_constant_stays_inline() {
  let dir = app(
    "consts_small",
    &[
      ("src/rows.ts", BIG),
      ("routes/a/page.loader.ts", "import { LIMIT } from \"@src/rows\";\nexport async function load() {\n  return { limit: LIMIT };\n}\n"),
    ],
  );
  let mut set = ComponentSet::new(&dir);
  let body = set.lower_loader("routes/a/page.loader.ts").unwrap();
  assert!(set.consts.is_empty(), "naming a small constant costs more than copying it: {:?}", set.consts.keys().collect::<Vec<_>>());
  let Stmt::Return(expr) = &body[0] else { panic!("{body:?}") };
  let mut named = false;
  expr.visit(&mut |e| named |= matches!(e, Expr::Const(_)));
  assert!(!named, "{expr:?}");
}

#[test]
fn a_small_data_object_is_named_so_every_read_is_the_one_object() {
  let dir = app(
    "consts_small_object",
    &[
      ("src/rows.ts", BIG),
      ("routes/a/page.loader.ts", "import { ONE } from \"@src/rows\";\nexport async function load() {\n  return { one: ONE, again: ONE };\n}\n"),
    ],
  );
  let mut set = ComponentSet::new(&dir);
  let body = set.lower_loader("routes/a/page.loader.ts").unwrap();
  assert_eq!(set.consts.keys().collect::<Vec<_>>(), ["src/rows.ts#ONE"]);
  let Stmt::Return(expr) = &body[0] else { panic!("{body:?}") };
  let mut reads = 0;
  expr.visit(&mut |e| reads += usize::from(matches!(e, Expr::Const(key) if key == "src/rows.ts#ONE")));
  assert_eq!(reads, 2, "{expr:?}");
}

/// The four string builtins, each in a loader body so the assertion reads the
/// `Expr` rather than a render tree.
fn lowered(tag: &str, expr: &str) -> Result<Vec<Stmt>, String> {
  let dir = app(tag, &[("routes/a/page.loader.ts", &format!("export async function load({{ params }}) {{\n  const out = {expr};\n  return {{ out }};\n}}\n"))]);
  ComponentSet::new(&dir).lower_loader("routes/a/page.loader.ts").map_err(|e| e.to_string())
}

fn builtin_of(body: &[Stmt]) -> snapfire_fsr_ir::ast::Builtin {
  match &body[0] {
    Stmt::Let { expr: Expr::Builtin { name, .. }, .. } => *name,
    other => panic!("not a builtin: {other:?}"),
  }
}

#[test]
fn the_four_string_builtins_lower() {
  use snapfire_fsr_ir::ast::Builtin;
  assert_eq!(builtin_of(&lowered("split", "params.slug.split(\"-\")").unwrap()), Builtin::Split);
  assert_eq!(builtin_of(&lowered("starts", "params.slug.startsWith(\"/fr\")").unwrap()), Builtin::StartsWith);
  assert_eq!(builtin_of(&lowered("ends", "params.slug.endsWith(\".tsx\")").unwrap()), Builtin::EndsWith);
  assert_eq!(builtin_of(&lowered("replace", "params.slug.replace(\" \", \"-\")").unwrap()), Builtin::Replace);
}

#[test]
fn a_second_argument_is_residue_rather_than_one_the_interpreter_drops() {
  for (tag, expr, takes) in [
    ("starts_at", "params.slug.startsWith(\"a\", 3)", "`startsWith` takes 1 argument, got 2"),
    ("ends_at", "params.slug.endsWith(\"a\", 3)", "`endsWith` takes 1 argument, got 2"),
    ("replace_one", "params.slug.replace(\" \")", "`replace` takes 2 arguments, got 1"),
  ] {
    let err = lowered(tag, expr).unwrap_err();
    assert!(err.contains(takes), "{err}");
  }
}

#[test]
fn split_with_a_limit_lowers_with_the_limit_as_its_third_argument() {
  let body = lowered("split_limit", "params.slug.split(\",\", 2)").unwrap();
  assert!(matches!(&body[0], Stmt::Let { expr: Expr::Builtin { name: snapfire_fsr_ir::ast::Builtin::Split, args }, .. } if args.len() == 3), "{body:?}");
}

#[test]
fn split_on_an_empty_separator_lowers() {
  assert_eq!(builtin_of(&lowered("split_empty", "params.slug.split(\"\")").unwrap()), snapfire_fsr_ir::ast::Builtin::Split);
}

#[test]
fn a_regular_expression_lowers_and_one_past_the_caps_is_residue() {
  assert_eq!(builtin_of(&lowered("replace_regex", "params.slug.replace(/ /g, \"-\")").unwrap()), snapfire_fsr_ir::ast::Builtin::Replace);
  assert_eq!(builtin_of(&lowered("backref", "/(a)\\1/.test(params.slug)").unwrap()), snapfire_fsr_ir::ast::Builtin::RegexTest);
  assert_eq!(builtin_of(&lowered("lookahead", "params.slug.replace(/a(?=b)/, \"\")").unwrap()), snapfire_fsr_ir::ast::Builtin::Replace);
  assert_eq!(builtin_of(&lowered("sticky", "/a/y.test(params.slug)").unwrap()), snapfire_fsr_ir::ast::Builtin::RegexTest);
  assert_eq!(builtin_of(&lowered("nested", "/(a+)+$/.test(params.slug)").unwrap()), snapfire_fsr_ir::ast::Builtin::RegexTest, "the hybrid engine runs a nested quantifier in linear time");
  for (tag, expr, says) in [
    ("out_of_order", "/a{2,1}/.test(params.slug)", "a pattern JavaScript would not compile"),
    ("all_without_g", "params.slug.replaceAll(/a/, \"b\")", "without `g`"),
  ] {
    let err = lowered(tag, expr).unwrap_err();
    assert!(err.contains(says), "{tag}: {err}");
  }
}

#[test]
fn the_residue_hint_names_the_four() {
  let err = lowered("hint_four", "params.slug.bind()").unwrap_err();
  assert!(err.contains("`.bind()`, which is not a builtin"), "{err}");
  for name in ["`split`", "`startsWith`", "`endsWith`", "`replace`", "`toSorted`", "`slice`", "`padStart`"] {
    assert!(err.contains(name), "the hint names {name}: {err}");
  }
}

#[test]
fn sort_and_reverse_lower_over_a_new_array_and_are_residue_over_one_another_holder_sees() {
  let body = lowered("sort_copy", "[...params.tags].sort((a, b) => a.localeCompare === b ? 0 : 1)").unwrap();
  assert!(matches!(&body[0], Stmt::Let { expr: Expr::Sort(..), .. }), "{body:?}");
  let body = lowered("sort_sliced", "params.tags.slice().reverse()").unwrap();
  assert!(matches!(&body[0], Stmt::Let { expr: Expr::Builtin { name: snapfire_fsr_ir::ast::Builtin::Reverse, .. }, .. }), "{body:?}");
  let body = lowered("to_sorted", "params.tags.toSorted()").unwrap();
  assert!(matches!(&body[0], Stmt::Let { expr: Expr::Sort(_, f), .. } if matches!(**f, Expr::Lit(snapfire_fsr_ir::ast::Lit::Null))), "{body:?}");
  let err = lowered("sort_held", "params.tags.sort()").unwrap_err();
  assert!(err.contains("`.sort()` of an array something else holds") && err.contains("`[...items].sort()`"), "{err}");
  let err = lowered("reverse_held", "params.tags.reverse()").unwrap_err();
  assert!(err.contains("`items.slice().reverse()`"), "{err}");
}

#[test]
fn sort_lowers_over_the_new_array_flat_returns() {
  let body = lowered("sort_flat", "params.tags.flat().sort()").unwrap();
  assert!(matches!(&body[0], Stmt::Let { expr: Expr::Sort(..), .. }), "{body:?}");
}

#[test]
fn decode_uri_component_lowers_beside_encode() {
  assert_eq!(format!("{:?}", builtin_of(&lowered("decode_uri", "decodeURIComponent(params.slug)").unwrap())), "DecodeUriComponent");
}

#[test]
fn an_optional_call_of_a_method_and_one_of_a_function_value_lower_behind_their_guard() {
  let body = lowered("opt_method", "params.tags?.map((t) => t.length)").unwrap();
  assert!(matches!(&body[0], Stmt::Let { expr: Expr::Ternary(..), .. }), "{body:?}");
  let body = lowered("opt_value", "params.done?.()").unwrap();
  let Stmt::Let { expr: Expr::Ternary(missing, skipped, called), .. } = &body[0] else { panic!("{body:?}") };
  assert!(matches!(&**missing, Expr::Builtin { name: snapfire_fsr_ir::ast::Builtin::IsNullish, .. }), "{body:?}");
  assert!(matches!(&**skipped, Expr::Lit(snapfire_fsr_ir::ast::Lit::Undefined)) && matches!(&**called, Expr::Apply { .. }), "{body:?}");
}

#[test]
fn a_lambda_with_a_block_body_lowers_through_its_consts_and_returns() {
  let body = lowered("block_lambda", "params.tags.filter((t) => {\n    const n = t.length;\n    if (n > 3) return true;\n    return false;\n  })").unwrap();
  assert!(matches!(&body[0], Stmt::Let { expr: Expr::Filter(..), .. }), "{body:?}");
}

#[test]
fn math_min_and_max_take_a_spread_and_other_calls_do_not() {
  let body = lowered("max_spread", "Math.max(...params.sizes, 1)").unwrap();
  assert!(matches!(&body[0], Stmt::Let { expr: Expr::Builtin { name: snapfire_fsr_ir::ast::Builtin::MaxOf, .. }, .. }), "{body:?}");
  let body = lowered("concat_spread", "params.tags.concat(...params.more)").unwrap();
  assert!(matches!(&body[0], Stmt::Let { expr: Expr::Builtin { name: snapfire_fsr_ir::ast::Builtin::Spread, .. }, .. }), "{body:?}");
  let err = lowered("join_spread", "params.tags.join(...params.sep)").unwrap_err();
  assert!(err.contains("a spread argument"), "{err}");
}

#[test]
fn a_body_destructures_a_value_once_and_reads_its_parts() {
  let dir = app(
    "body_patterns",
    &[(
      "routes/a/page.loader.ts",
      "export async function load({ params }) {\n  const { slug, rest: [head, ...tail] = [] } = params.page;\n  const a = 1, b = a + 1;\n  for (const { n, by = 1 } of params.rows) {\n    if (n * by > 9) fail(\"invalid\", \"too big\");\n  }\n  return { slug, head, tail, a, b };\n}\n",
    )],
  );
  let body = ComponentSet::new(&dir).lower_loader("routes/a/page.loader.ts").unwrap();
  assert!(matches!(&body[0], Stmt::Let { name, expr: Expr::Param(_) } if name.starts_with("$d")), "{body:?}");
  assert_eq!(format!("{body:?}").matches("Param(\"page\")").count(), 1, "the value is bound once: {body:?}");
  let (a, b) = (let_at(&body, "a"), let_at(&body, "b"));
  assert!(a.is_some() && a < b, "{body:?}");
  assert!(body.iter().any(|s| matches!(s, Stmt::ForOf { name, .. } if name.starts_with("$d"))), "{body:?}");
}

#[test]
fn a_body_writes_its_locals_and_switches() {
  let dir = app(
    "body_writes",
    &[(
      "routes/a/page.loader.ts",
      "export async function load({ params }) {\n  let total = 0;\n  const seen = [];\n  for (const row of params.rows) {\n    total += row.n;\n    seen.push(row.id);\n    switch (row.kind) {\n      case \"a\":\n      case \"b\":\n        total++;\n        break;\n      default:\n        total = total - 1;\n    }\n  }\n  return { total, seen };\n}\n",
    )],
  );
  let body = ComponentSet::new(&dir).lower_loader("routes/a/page.loader.ts").unwrap();
  let inner = loop_body(&body);
  assert!(matches!(&inner[0], Stmt::Set { name, expr: Expr::Arith(..) } if name == "total"), "{inner:?}");
  assert!(writes(&inner[1], "seen"), "{inner:?}");
  assert_eq!(inner.iter().filter(|s| matches!(s, Stmt::Let { name, expr: Expr::Field(_, field) } if name.starts_with("$d") && field == "kind")).count(), 1, "the discriminant is held once: {inner:?}");
  assert!(inner.iter().any(|s| matches!(s, Stmt::If { then, r#else, .. } if writes(&then[0], "total") && writes(&r#else[0], "total"))), "{inner:?}");
}

#[test]
fn a_case_that_falls_through_into_the_next_is_residue() {
  let dir = app("write_param", &[("routes/a/page.loader.ts", "export async function load({ params }) {\n  switch (params.k) {\n    case \"a\":\n      params.k;\n    case \"b\":\n      break;\n  }\n  return {};\n}\n")]);
  let err = ComponentSet::new(&dir).lower_loader("routes/a/page.loader.ts").unwrap_err().to_string();
  assert!(err.contains("a `case` that falls through into the next"), "{err}");
}

#[test]
fn a_case_written_as_a_block_ends_where_its_block_does() {
  let dir = app("block_cases", &[("routes/a/page.loader.ts", "export async function load({ params }) {\n  let n = 0;\n  switch (params.k) {\n    case \"a\": {\n      n = 1;\n      break;\n    }\n    case \"b\": {\n      return { n: 2 };\n    }\n    default: {\n      n = 3;\n    }\n  }\n  return { n };\n}\n")]);
  let body = ComponentSet::new(&dir).lower_loader("routes/a/page.loader.ts").unwrap_or_else(|e| panic!("{e}"));
  assert!(body.iter().any(|s| matches!(s, Stmt::If { .. })), "{body:?}");
}

#[test]
fn new_lowers_dates_collections_and_query_strings_and_refuses_the_rest() {
  use snapfire_fsr_ir::ast::Builtin;
  let date = lowered("date_of", "new Date(params.at)").unwrap();
  assert_eq!(builtin_of(&date), Builtin::Tagged, "a date is tagged as one");
  assert!(format!("{date:?}").contains("DateMs"), "{date:?}");
  assert_eq!(builtin_of(&lowered("query", "new URLSearchParams({ q: params.q })").unwrap_or_else(|e| panic!("{e}"))), Builtin::FormEncode);
  assert!(matches!(&lowered("now", "new Date().getTime()").unwrap()[0], Stmt::Let { expr: Expr::Num(_), .. }), "a body reads the request's clock");
  let reads_offset = |body: &[Stmt]| format!("{body:?}").contains("localOffset");
  assert!(reads_offset(&lowered("local_getter", "new Date(params.at).getFullYear()").unwrap()), "a body reads this machine's time zone");
  assert!(reads_offset(&lowered("fields", "new Date(2026, 9, 5)").unwrap()), "a body reads this machine's time zone");
  let err = lowered("other_new", "Object.create({ a: 1 })").unwrap_err();
  assert!(err.contains("`Object.create`"), "{err}");
  let err = lowered("kept", "new Intl.NumberFormat()").unwrap_err();
  assert!(err.contains("kept as a value"), "a formatter read as a value is refused; `.format` on its name lowers: {err}");
}

#[test]
fn an_intl_formatter_lowers_to_the_intl_member_that_formats_alike() {
  let ext = |tag: &str, expr: &str| match lowered(tag, expr).unwrap_or_else(|e| panic!("{e}")).remove(0) {
    Stmt::Let { expr: Expr::Ext { module, name, .. }, .. } => format!("{module}.{name}"),
    other => panic!("{other:?}"),
  };
  assert_eq!(ext("number", "new Intl.NumberFormat(undefined, { maximumFractionDigits: 1 }).format(params.n)"), "intl.number");
  assert_eq!(ext("percent", "new Intl.NumberFormat(undefined, { style: \"percent\" }).format(params.n)"), "intl.number");
  assert_eq!(ext("currency", "new Intl.NumberFormat(undefined, { style: \"currency\", currency: \"EUR\", currencyDisplay: \"code\" }).format(params.n)"), "intl.currency");
  assert_eq!(ext("date", "new Intl.DateTimeFormat(undefined, { dateStyle: \"long\" }).format(new Date(params.at))"), "intl.date");
  assert_eq!(ext("locale_date", "new Date(params.at).toLocaleDateString(undefined, { dateStyle: \"short\", timeZone: \"UTC\" })"), "intl.date");
  assert_eq!(ext("no_style", "new Date(params.at).toLocaleDateString()"), "intl.localDate");
  assert_eq!(ext("zone", "new Intl.DateTimeFormat(undefined, { dateStyle: \"long\", timeZone: \"Europe/Paris\" }).format(params.at)"), "intl.date");
  for (tag, expr, says) in [
    ("compact", "new Intl.NumberFormat(undefined, { notation: \"compact\" }).format(params.n)", "`notation`"),
  ] {
    let err = lowered(tag, expr).unwrap_err();
    assert!(err.contains(says), "{tag}: {err}");
  }
}

#[test]
fn a_body_writes_its_local_map_and_set() {
  let dir = app(
    "collection_writes",
    &[(
      "routes/a/page.loader.ts",
      "export async function load({ params }) {\n  const seen = new Set();\n  const totals = new Map();\n  for (const row of params.rows) {\n    seen.add(row.kind);\n    totals.set(row.kind, (totals.get(row.kind) ?? 0) + row.n);\n  }\n  return { kinds: [...seen], totals: Object.fromEntries(totals), size: totals.size };\n}\n",
    )],
  );
  let body = ComponentSet::new(&dir).lower_loader("routes/a/page.loader.ts").unwrap();
  let inner = loop_body(&body);
  assert!(writes(&inner[0], "seen"), "{inner:?}");
  assert!(writes(&inner[1], "totals"), "{inner:?}");
}

#[test]
fn a_module_level_collection_reads_as_one_in_a_body_and_a_template() {
  use snapfire_fsr_ir::ast::Builtin;
  let dir = app(
    "module_collections",
    &[
      ("src/langs.ts", "export const LANGS = new Set([\"en\", \"de\"]);\nexport const NAMES = new Map([[\"en\", \"English\"]]);\n"),
      ("routes/a/page.loader.ts", "import { LANGS, NAMES } from \"@src/langs\";\nconst KEPT = new Set([\"x\"]);\nexport async function load({ params }) {\n  return { ok: LANGS.has(params.l), kept: KEPT.has(params.l), name: NAMES.get(params.l), n: NAMES.size };\n}\n"),
      ("routes/a/page.tsx", "import { LANGS } from \"@src/langs\";\nexport default function A({ l }: { l: string }) {\n  return <p>{LANGS.has(l) ? \"known\" : \"other\"}</p>;\n}\n"),
    ],
  );
  let mut set = ComponentSet::new(&dir);
  let body = set.lower_loader("routes/a/page.loader.ts").unwrap_or_else(|e| panic!("{e}"));
  let Stmt::Return(Expr::Object(fields)) = &body[0] else { panic!("{body:?}") };
  let field = |name: &str| fields.iter().find_map(|f| match f { snapfire_fsr_ir::ast::Entry::Field(n, e) if n == name => Some(e), _ => None }).unwrap_or_else(|| panic!("{name}: {fields:?}"));
  assert!(matches!(field("ok"), Expr::Builtin { name: Builtin::Includes, .. }), "an imported `Set`: {fields:?}");
  assert!(matches!(field("kept"), Expr::Builtin { name: Builtin::Includes, .. }), "a `Set` of the same file: {fields:?}");
  assert!(matches!(field("name"), Expr::Index(..)), "an imported `Map`: {fields:?}");
  assert!(matches!(field("n"), Expr::Length(_)), "{fields:?}");
  set.lower("routes/a/page.tsx#default").unwrap_or_else(|e| panic!("{e}"));
  let (_, component) = &set.components[0];
  let mut includes = false;
  component.visit(&mut |e| includes |= matches!(e, Expr::Builtin { name: Builtin::Includes, .. }));
  assert!(includes, "{:?}", component.render);
}

#[test]
fn url_search_params_reads_a_value_by_its_key() {
  use snapfire_fsr_ir::ast::Builtin;
  let read = |body: &[Stmt]| match body.last() {
    Some(Stmt::Return(Expr::Object(fields))) => match &fields[0] {
      snapfire_fsr_ir::ast::Entry::Field(_, Expr::Builtin { name, args }) => (*name, matches!(&args[0], Expr::Builtin { name: Builtin::FormEncode, .. } | Expr::Var(_))),
      other => panic!("{other:?}"),
    },
    other => panic!("{other:?}"),
  };
  let loader = |tag: &str, source: &str| {
    let dir = app(tag, &[("routes/a/page.loader.ts", source)]);
    ComponentSet::new(&dir).lower_loader("routes/a/page.loader.ts").map_err(|e| e.to_string())
  };
  let inline = loader("query_inline", "export async function load({ params }) {\n  return { a: new URLSearchParams(params.q).get(\"a\") };\n}\n").unwrap_or_else(|e| panic!("{e}"));
  assert_eq!(read(&inline), (Builtin::FormGet, true), "{inline:?}");
  let local = loader("query_local", "export async function load({ params }) {\n  const p = new URLSearchParams(params.q);\n  return { a: p.get(\"a\") };\n}\n").unwrap_or_else(|e| panic!("{e}"));
  assert_eq!(read(&local), (Builtin::FormGet, true), "{local:?}");
  let has = loader("query_has", "export async function load({ params }) {\n  const p = new URLSearchParams(params.q);\n  return { a: p.has(\"a\") };\n}\n").unwrap_or_else(|e| panic!("{e}"));
  assert_eq!(read(&has), (Builtin::FormHas, true), "{has:?}");
  let all = loader("query_get_all", "export async function load({ params }) {\n  const p = new URLSearchParams(params.q);\n  return { a: p.getAll(\"a\") };\n}\n").unwrap_or_else(|e| panic!("{e}"));
  assert_eq!(read(&all), (Builtin::FormGetAll, true), "{all:?}");
  let err = loader("query_sort", "export async function load({ params }) {\n  const p = new URLSearchParams(params.q);\n  return { a: p.sort() };\n}\n").unwrap_err();
  assert!(err.contains("`.sort()` of a `URLSearchParams`"), "{err}");
}

#[test]
fn in_tests_a_key() {
  let body = lowered("in_key", "\"slug\" in params.page").unwrap_or_else(|e| panic!("{e}"));
  assert!(matches!(&body[0], Stmt::Let { expr: Expr::Builtin { name: snapfire_fsr_ir::ast::Builtin::HasKey, args }, .. } if matches!(&args[1], Expr::Str(_) | Expr::Lit(_))), "{body:?}");
}

#[test]
fn a_bitwise_operator_on_a_bigint_is_refused() {
  let err = lowered("bitand_bigint", "7n & 3n").unwrap_err();
  assert!(err.contains("the `&` operator on a `bigint`"), "{err}");
  let err = lowered("tilde_bigint", "~BigInt(params.a)").unwrap_err();
  assert!(err.contains("the `~` operator on a `bigint`"), "{err}");
}

#[test]
fn array_is_array_is_a_builtin() {
  let body = lowered("is_array", "Array.isArray(params.tags) ? params.tags : []").unwrap_or_else(|e| panic!("{e}"));
  assert!(matches!(&body[0], Stmt::Let { expr: Expr::Ternary(c, ..), .. } if matches!(&**c, Expr::Builtin { name: snapfire_fsr_ir::ast::Builtin::IsArray, .. })), "{body:?}");
}

#[test]
fn filter_takes_boolean_as_its_callback() {
  let body = lowered("filter_boolean", "params.tags.filter(Boolean)").unwrap_or_else(|e| panic!("{e}"));
  assert!(matches!(&body[0], Stmt::Let { expr: Expr::Filter(_, f), .. } if matches!(&**f, Expr::Lambda { .. })), "{body:?}");
  let err = lowered("filter_named", "params.tags.filter(keep)").unwrap_err();
  assert!(err.contains("`filter` takes a function; `keep` is not bound here"), "{err}");
}

#[test]
fn boolean_lowers_as_a_double_negation() {
  let loader = |expr: &str| format!("export async function load({{ session, params }}) {{\n  return {{ watched: {expr} }};\n}}\n");
  let lowered = |tag: &str, expr: &str| {
    let dir = app(tag, &[("routes/a/page.loader.ts", &loader(expr))]);
    let body = ComponentSet::new(&dir).lower_loader("routes/a/page.loader.ts").unwrap_or_else(|e| panic!("{expr}: {e}"));
    let _ = std::fs::remove_dir_all(&dir);
    body
  };
  assert_eq!(lowered("boolean", "Boolean(session.watching[params.id])"), lowered("bangs", "!!session.watching[params.id]"));
}


fn division_of(body: &[Stmt]) -> snapfire_fsr_ir::ast::ArithOp {
  match &body[0] {
    Stmt::Let { expr: Expr::Arith(op, ..), .. } => *op,
    other => panic!("not a division: {other:?}"),
  }
}

#[test]
fn a_division_with_a_bigint_side_truncates_and_any_other_divides_as_numbers() {
  use snapfire_fsr_ir::ast::ArithOp;
  assert_eq!(division_of(&lowered("divide-number", "Number(params.a) / 2").unwrap()), ArithOp::Div);
  assert_eq!(division_of(&lowered("divide-bigint", "7n / 2n").unwrap()), ArithOp::Quot);
  assert_eq!(division_of(&lowered("divide-bigint-call", "BigInt(params.a) / 2n").unwrap()), ArithOp::Quot);
}

/// How many lambdas with this one parameter a loader's lowered body holds.
fn lambdas_taking(body: &[Stmt], param: &str) -> usize {
  let mut found = 0;
  let mut look = |e: &Expr| {
    if let Expr::Lambda { params, .. } = e {
      found += usize::from(params.len() == 1 && params[0] == param);
    }
  };
  for stmt in body {
    match stmt {
      Stmt::Let { expr, .. } | Stmt::Return(expr) | Stmt::Expr(expr) => expr.visit(&mut look),
      _ => {}
    }
  }
  found
}

#[test]
fn a_helper_const_holding_a_loop_runs_once_however_often_it_is_read() {
  let dir = app(
    "consts_once",
    &[
      ("src/rows.ts", "export const summary = (ys: number[]) => {\n  const bigger = ys.map((y) => y + 1);\n  return [bigger.length, bigger[0], bigger[1]];\n};\n"),
      ("routes/a/page.loader.ts", "import { summary } from \"@src/rows\";\nexport async function load() {\n  return { held: summary([1, 2]) };\n}\n"),
    ],
  );
  let mut set = ComponentSet::new(&dir);
  let body = set.lower_loader("routes/a/page.loader.ts").unwrap();
  assert_eq!(lambdas_taking(&body, "y"), 1, "three reads are one loop: {body:?}");
}
