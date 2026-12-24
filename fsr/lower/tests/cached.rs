//! `const f = cached(fn, policy)`: the build reads the policy off the call, gives the function its id and lowers every call of `f` to a memo call under that id.

use snapfire_fsr_core::Value;
use snapfire_fsr_ir::{Expr, Interpreter};
use snapfire_fsr_lower::component::ComponentSet;
use snapfire_fsr_lower::LowerError;
use snapfire_fsr_runtime::{CacheScope, RequestCtx};

const LIB: &str = "src/lib/search.ts";
const LOADER: &str = "routes/page.loader.ts";
const CALLER: &str = "import { search } from \"../src/lib/search\";\n\nexport async function load() {\n  return { found: await search(\"socks\", 2) };\n}\n";

fn set(lib: &str) -> ComponentSet {
  ComponentSet::new(std::path::Path::new("")).provide(LIB, lib).provide(LOADER, CALLER)
}

fn residue(lib: &str) -> String {
  match set(lib).lower_loader(LOADER) {
    Ok(body) => panic!("lowered: {body:?}"),
    Err(LowerError::Residue(residue)) => residue.to_string(),
    Err(other) => panic!("{other}"),
  }
}

fn memo_ids(body: &snapfire_fsr_ir::Body) -> Vec<String> {
  let mut ids = Vec::new();
  snapfire_fsr_ir::body_visit(body, &mut |e| {
    if let Expr::Memo { id, .. } = e {
      ids.push(id.clone());
    }
  });
  ids
}

fn found(body: &snapfire_fsr_ir::Body) -> Value {
  let outcome = futures::executor::block_on(Interpreter::default().run(body, &RequestCtx::anonymous(Default::default()), None)).unwrap_or_else(|f| panic!("{}", f.message));
  match outcome.value {
    Value::Map(map) => map.get("found").cloned().unwrap_or(Value::Undefined),
    other => panic!("{other:?}"),
  }
}

const ARROW: &str = "import { cached } from \"@snapfire/fsr/host\";\n\nexport const search = cached(async (term: string, limit: number) => {\n  return term.toUpperCase() + \":\" + limit;\n}, { ttl: \"5m\", tags: [\"catalog\", \"search\"], scope: \"shared\", stale: \"1m\" });\n";

#[test]
fn a_cached_function_has_an_id_and_its_policy_and_a_call_of_it_is_a_memo_call_under_that_id() {
  let mut set = set(ARROW);
  let body = set.lower_loader(LOADER).unwrap_or_else(|e| panic!("{e}"));
  let cached = set.cached();
  assert_eq!(cached.len(), 1, "{cached:?}");
  let entry = &cached[0];
  assert_eq!((entry.id.module.as_str(), entry.id.path.as_str()), (LIB, "search"));
  assert_eq!(entry.policy.ttl(), std::time::Duration::from_secs(300));
  assert_eq!(entry.policy.stale(), Some(std::time::Duration::from_secs(60)));
  assert_eq!(entry.policy.tags(), ["catalog", "search"]);
  assert_eq!(entry.policy.scope(), CacheScope::Shared);
  assert_eq!(entry.id.fingerprint, snapfire_fsr_ir::function_fingerprint(&entry.function, &set.consts), "the id is the wrapped function's own");
  assert!(set.functions().contains(&entry.id), "{:?}", set.functions());
  assert_eq!(memo_ids(&body), [entry.id.to_string()]);
  assert_eq!(found(&body), Value::str("SOCKS:2"), "with no memo bound the function runs");
}

#[test]
fn a_named_function_wrapped_by_cached_is_the_same_memo_call() {
  let lib = "import { cached } from \"@snapfire/fsr/host\";\n\nasync function lookup(term: string, limit: number) {\n  return term + limit;\n}\n\nexport const search = cached(lookup, { ttl: \"1m\" });\n";
  let mut set = set(lib);
  let body = set.lower_loader(LOADER).unwrap_or_else(|e| panic!("{e}"));
  let cached = set.cached();
  assert_eq!(cached.len(), 1, "{cached:?}");
  assert_eq!(cached[0].id.path, "search");
  assert_eq!(cached[0].policy.scope(), CacheScope::Private, "a policy naming no scope is private, as a contract method's is");
  assert_eq!(memo_ids(&body), [cached[0].id.to_string()]);
  assert_eq!(found(&body), Value::str("socks2"));
}

#[test]
fn a_change_to_the_function_changes_its_id_and_a_change_to_the_policy_does_not() {
  let id = |lib: &str| {
    let mut set = set(lib);
    set.lower_loader(LOADER).unwrap_or_else(|e| panic!("{e}"));
    set.cached()[0].id.clone()
  };
  let before = id(ARROW);
  assert_ne!(before, id(&ARROW.replace("toUpperCase", "toLowerCase")));
  assert_eq!(before, id(&ARROW.replace("\"5m\"", "\"10m\"")));
}

#[test]
fn a_policy_that_is_not_an_object_literal_is_refused_at_its_file_and_line() {
  let lib = "import { cached } from \"@snapfire/fsr/host\";\n\nconst policy = { ttl: \"5m\" };\n\nexport const search = cached(async (term: string, limit: number) => term + limit, policy);\n";
  let refused = residue(lib);
  assert!(refused.contains("src/lib/search.ts:5"), "{refused}");
  assert!(refused.contains("policy"), "{refused}");
}

#[test]
fn a_policy_field_that_is_not_a_literal_is_refused_at_its_line() {
  let lib = "import { cached } from \"@snapfire/fsr/host\";\n\nconst TTL = \"5m\";\n\nexport const search = cached(async (term: string, limit: number) => term + limit, {\n  ttl: TTL,\n});\n";
  let refused = residue(lib);
  assert!(refused.contains("src/lib/search.ts:6"), "{refused}");
  assert!(refused.contains("ttl"), "{refused}");
}

#[test]
fn a_policy_the_cache_cannot_read_is_refused_with_why() {
  for (policy, why) in [
    ("{ ttl: \"5 minutes\" }", "is not a duration"),
    ("{ ttl: \"5m\", stale: \"1m\" }", "stale needs scope"),
    ("{ ttl: \"5m\", scope: \"session\" }", "scope"),
    ("{ tags: [\"a\"] }", "ttl"),
    ("{ ttl: \"5m\", colour: \"red\" }", "colour"),
  ] {
    let lib = format!("import {{ cached }} from \"@snapfire/fsr/host\";\n\nexport const search = cached(async (term: string, limit: number) => term + limit, {policy});\n");
    let refused = residue(&lib);
    assert!(refused.contains(why), "{policy}: {refused}");
    assert!(refused.contains("src/lib/search.ts:3"), "{policy}: {refused}");
  }
}

#[test]
fn cached_anywhere_but_a_module_level_const_is_refused() {
  let lib = "import { cached } from \"@snapfire/fsr/host\";\n\nexport async function search(term: string, limit: number) {\n  const inner = cached(async (t: string) => t, { ttl: \"5m\" });\n  return inner(term) + limit;\n}\n";
  let refused = residue(lib);
  assert!(refused.contains("`cached` wraps a function where a module-level `const` declares it"), "{refused}");
  assert!(refused.contains("src/lib/search.ts:4"), "{refused}");
}

#[test]
fn a_cached_function_with_a_rest_parameter_is_refused() {
  let lib = "import { cached } from \"@snapfire/fsr/host\";\n\nexport const search = cached(async (...terms: string[]) => terms.join(\",\"), { ttl: \"5m\" });\n";
  let refused = residue(lib);
  assert!(refused.contains("rest parameter"), "{refused}");
}

const PAGE: &str = "routes/page.tsx";

fn page_set(page: &str) -> ComponentSet {
  ComponentSet::new(std::path::Path::new("")).provide(PAGE, page)
}

#[test]
fn a_page_wrapped_in_cached_lowers_as_its_component_with_the_policy_and_the_line_recorded() {
  let page = "import { cached } from \"@snapfire/fsr/host\";\n\nexport default cached(function Page({ title }: { title: string }) {\n  return <h1>{title}</h1>;\n}, { ttl: \"10m\", tags: [\"catalog\"] });\n";
  let mut set = page_set(page);
  set.lower("routes/page.tsx#default").unwrap_or_else(|e| panic!("{e}"));
  let [entry] = set.cached_components() else { panic!("{:?}", set.cached_components()) };
  assert_eq!(entry.module, "routes/page.tsx#default");
  assert_eq!(entry.policy.ttl(), std::time::Duration::from_secs(600));
  assert_eq!(entry.policy.tags(), ["catalog"]);
  assert_eq!(entry.policy.scope(), CacheScope::Private);
  assert_eq!(entry.at, "routes/page.tsx:3");
  assert!(set.components.iter().any(|(module, _)| module == "routes/page.tsx#default"), "the component it wraps is lowered");
  assert!(set.cached().is_empty(), "a cached component is not a cached function");
}

#[test]
fn a_const_wrapped_in_cached_and_exported_by_default_carries_its_policy() {
  let page = "import { cached } from \"@snapfire/fsr/host\";\n\nconst Page = cached(({ title }: { title: string }) => <h1>{title}</h1>, { ttl: \"1m\", scope: \"shared\", stale: \"5m\" });\n\nexport default Page;\n";
  let mut set = page_set(page);
  set.lower("routes/page.tsx#default").unwrap_or_else(|e| panic!("{e}"));
  let [entry] = set.cached_components() else { panic!("{:?}", set.cached_components()) };
  assert_eq!(entry.policy.scope(), CacheScope::Shared);
  assert_eq!(entry.policy.stale(), Some(std::time::Duration::from_secs(300)));
  assert_eq!(entry.at, "routes/page.tsx:3");
}

#[test]
fn a_component_policy_that_is_not_a_literal_is_refused_at_its_line() {
  let page = "import { cached } from \"@snapfire/fsr/host\";\n\nconst policy = { ttl: \"5m\" };\n\nexport default cached(function Page() {\n  return <p>hi</p>;\n}, policy);\n";
  let refused = match page_set(page).lower("routes/page.tsx#default") {
    Ok(()) => panic!("lowered"),
    Err(LowerError::Residue(residue)) => residue.to_string(),
    Err(other) => panic!("{other}"),
  };
  assert!(refused.contains("routes/page.tsx:7"), "{refused}");
  assert!(refused.contains("object literal"), "{refused}");
}

#[test]
fn a_component_without_cached_records_no_policy() {
  let mut set = page_set("export default function Page() {\n  return <p>hi</p>;\n}\n");
  set.lower("routes/page.tsx#default").unwrap_or_else(|e| panic!("{e}"));
  assert!(set.cached_components().is_empty());
}
