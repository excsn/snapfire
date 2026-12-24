//! Each module-level function the build lowers has an id: its file, its path in the file and a hash of its own lowered body.

use snapfire_fsr_core::FunctionId;
use snapfire_fsr_lower::component::ComponentSet;
use snapfire_fsr_lower::lower_functions;

const FILE: &str = "src/lib/totals.ts";

const TOTAL: &str = "  let sum = 0;\n  for (const item of items) {\n    sum += item.price;\n  }\n  return sum;";
const TOTAL_CHANGED: &str = "  let sum = 0;\n  for (const item of items) {\n    sum += item.price * 2;\n  }\n  return Math.round(sum * 100) / 100;";
const LABEL: &str = "  let first = \"\";\n  let last = \"\";\n  ({ first, last } = user);\n  return first + \" \" + last;";
const LABEL_CHANGED: &str = "  let first = \"\";\n  let last = \"\";\n  ({ first, last } = user);\n  return last + \", \" + first;";

fn module(total: &str, label: &str) -> String {
  format!(
    "export function total(items: {{ price: number }}[]) {{\n{total}\n}}\n\nfunction label(user: {{ first: string; last: string }}) {{\n{label}\n}}\n\nexport const format = {{\n  price(n: number) {{\n    return `${{n}} EUR`;\n  }},\n}};\n\nconst RATES = {{ eur: 1, usd: 2 }};\n\nexport const rate = (code: \"eur\" | \"usd\") => RATES[code];\n"
  )
}

fn ids(source: &str) -> Vec<FunctionId> {
  lower_functions(FILE, source).unwrap_or_else(|e| panic!("{e}")).into_iter().map(|f| f.id).collect()
}

fn id<'a>(ids: &'a [FunctionId], path: &str) -> &'a FunctionId {
  ids.iter().find(|id| id.path == path).unwrap_or_else(|| panic!("no `{path}` in {ids:?}"))
}

#[test]
fn each_function_is_named_by_its_file_and_its_path() {
  let ids = ids(&module(TOTAL, LABEL));
  let mut paths: Vec<(&str, &str)> = ids.iter().map(|id| (id.module.as_str(), id.path.as_str())).collect();
  paths.sort();
  assert_eq!(paths, [(FILE, "format.price"), (FILE, "label"), (FILE, "rate"), (FILE, "total")]);
}

#[test]
fn a_function_keeps_its_fingerprint_when_another_function_changes() {
  let before = ids(&module(TOTAL, LABEL));
  let total_changed = ids(&module(TOTAL_CHANGED, LABEL));
  assert_ne!(id(&before, "total"), id(&total_changed, "total"));
  for path in ["label", "format.price", "rate"] {
    assert_eq!(id(&before, path), id(&total_changed, path), "`{path}` changed with `total`");
  }
  let label_changed = ids(&module(TOTAL, LABEL_CHANGED));
  assert_ne!(id(&before, "label"), id(&label_changed, "label"));
  for path in ["total", "format.price", "rate"] {
    assert_eq!(id(&before, path), id(&label_changed, path), "`{path}` changed with `label`");
  }
}

#[test]
fn a_function_keeps_its_fingerprint_when_the_text_before_it_moves() {
  let before = ids(&module(TOTAL, LABEL));
  let moved = ids(&format!("// a comment that moves every offset after it\n\n{}", module(TOTAL, LABEL)));
  assert_eq!(before, moved);
}

#[test]
fn a_function_changes_its_fingerprint_when_a_constant_it_reads_changes() {
  let before = ids(&module(TOTAL, LABEL));
  let changed = ids(&module(TOTAL, LABEL).replace("usd: 2", "usd: 3"));
  assert_ne!(id(&before, "rate"), id(&changed, "rate"));
  assert_eq!(id(&before, "total"), id(&changed, "total"));
}

#[test]
fn a_loader_calling_a_helper_records_the_helper_by_the_same_id() {
  let source = module(TOTAL, LABEL);
  let loader = "import { total } from \"../src/lib/totals\";\n\nexport async function load() {\n  return { sum: total([{ price: 1 }, { price: 2 }]) };\n}\n";
  let mut set = ComponentSet::new(std::path::Path::new("")).provide(FILE, source.as_str()).provide("routes/page.loader.ts", loader);
  set.lower_loader("routes/page.loader.ts").unwrap_or_else(|e| panic!("{e}"));
  let expected = ids(&source);
  assert_eq!(set.functions(), [id(&expected, "total").clone()]);
}
