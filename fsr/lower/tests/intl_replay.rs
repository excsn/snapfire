//! A hydrating component's `Intl` results ride with its hoisted values, each under the call the browser's copy makes, so its first render in the browser writes what the server wrote whatever locale data the browser holds.

use std::path::PathBuf;
use std::sync::Arc;

use snapfire_fsr_core::{Value, ValueMap};
use snapfire_fsr_ir::render::{prepare, Components, Rendered};
use snapfire_fsr_ir::Interpreter;
use snapfire_fsr_lower::component::ComponentSet;

fn app(tag: &str, files: &[(&str, &str)]) -> PathBuf {
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr_intl_replay_{}_{tag}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  for (name, text) in files {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
  }
  dir
}

fn rendered(tag: &str, page: &str) -> Rendered {
  let dir = app(tag, &[("routes/page.tsx", page)]);
  let mut set = ComponentSet::new(&dir);
  let result = set.lower("routes/page.tsx#default").map_err(|e| e.to_string());
  std::fs::remove_dir_all(&dir).unwrap();
  result.unwrap();
  set.settle_fills();
  let library: Components = set.components.iter().map(|(module, component)| (module.clone(), Arc::new(prepare(component)))).collect();
  let module = "routes/page.tsx#default";
  Interpreter::default().with_consts(Some(Arc::new(set.consts.clone()))).render_module(module, &library[module], &ValueMap::default(), &library).unwrap()
}

fn island(state: &str, shown: &str) -> String {
  format!("import {{ useState }} from \"react\";\nexport default function Page() {{\n  const [v, setV] = useState({state});\n  return <button onClick={{() => setV(v)}}>{{{shown}}}</button>;\n}}\n")
}

fn held<'r>(rendered: &'r Rendered, key: &str) -> Option<&'r Value> {
  rendered.hoisted.get(key)
}

#[test]
fn a_formatters_result_on_state_rides_under_the_call_the_browser_makes() {
  let out = rendered("number_format", &island("1234.5", "new Intl.NumberFormat().format(v)"));
  assert_eq!(out.html, "<button>1,234.5</button>");
  assert_eq!(held(&out, r#"$i["NumberFormat#format","en",null,1234.5]"#), Some(&Value::str("1,234.5")), "{:?}", out.hoisted);
}

#[test]
fn a_written_locale_and_options_are_part_of_the_call() {
  let out = rendered("plural", &island("3", "new Intl.PluralRules(\"es-ES\", { type: \"ordinal\" }).select(v)"));
  let key = r#"$i["PluralRules#select","es-ES",{"type":"ordinal"},3]"#;
  let shown = out.html.trim_start_matches("<button>").trim_end_matches("</button>");
  assert_eq!(held(&out, key), Some(&Value::str(shown)), "{:?}", out.hoisted);
}

#[test]
fn a_numbers_to_locale_string_rides_under_its_own_form() {
  let out = rendered("number_locale", &island("1234.5", "v.toLocaleString(undefined, { maximumFractionDigits: 0 })"));
  assert_eq!(out.html, "<button>1,235</button>");
  assert_eq!(held(&out, r#"$i["Number#toLocaleString","en",{"maximumFractionDigits":0},1234.5]"#), Some(&Value::str("1,235")), "{:?}", out.hoisted);
}

#[test]
fn a_dates_to_locale_date_string_rides_under_its_milliseconds() {
  let out = rendered("date_locale", &island("0", "new Date(v).toLocaleDateString(\"en-US\", { dateStyle: \"medium\", timeZone: \"UTC\" })"));
  assert_eq!(out.html, "<button>Jan 1, 1970</button>");
  assert_eq!(held(&out, r#"$i["Date#toLocaleDateString","en-US",{"dateStyle":"medium","timeZone":"UTC"},0]"#), Some(&Value::str("Jan 1, 1970")), "{:?}", out.hoisted);
}

#[test]
fn a_locale_compare_rides_with_both_strings() {
  let out = rendered("locale_compare", &island("\"a\"", "String(v.localeCompare(\"b\"))"));
  assert_eq!(out.html, "<button>-1</button>");
  let compared = held(&out, r#"$i["String#localeCompare","en",null,"a","b"]"#);
  assert!(matches!(compared, Some(Value::Int(-1))) || compared == Some(&Value::F64(-1.0)), "{:?}", out.hoisted);
}

#[test]
fn a_collators_compare_given_as_a_callback_rides_for_every_pair_it_compares() {
  let out = rendered("collator", &island("[\"b\", \"a\"]", "[...v].sort(new Intl.Collator().compare).join(\" \")"));
  assert_eq!(out.html, "<button>a b</button>");
  assert!(out.hoisted.keys().any(|k| k.starts_with(r#"$i["Collator#compare","en",null,"#)), "{:?}", out.hoisted);
}

#[test]
fn format_to_parts_rides_under_its_own_method() {
  let out = rendered("parts", &island("1234.5", "new Intl.NumberFormat().formatToParts(v).map((p) => p.value).join(\"\")"));
  assert_eq!(out.html, "<button>1,234.5</button>");
  assert!(held(&out, r#"$i["NumberFormat#formatToParts","en",null,1234.5]"#).is_some(), "{:?}", out.hoisted);
}
