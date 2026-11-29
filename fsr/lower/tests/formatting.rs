//! `Intl` formatting on the server: a locale written in the code, a currency
//! with its symbol, a date by its parts and a formatter kept as a value.

use std::path::PathBuf;
use std::sync::Arc;

use snapfire_fsr_core::ValueMap;
use snapfire_fsr_ir::render::{prepare, Components};
use snapfire_fsr_ir::Interpreter;
use snapfire_fsr_lower::component::ComponentSet;

fn app(tag: &str, files: &[(&str, &str)]) -> PathBuf {
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr_formatting_{}_{tag}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  for (name, text) in files {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
  }
  dir
}

fn html(tag: &str, files: &[(&str, &str)]) -> Result<String, String> {
  let dir = app(tag, files);
  let mut set = ComponentSet::new(&dir);
  let result = set.lower("routes/page.tsx#default").map_err(|e| e.to_string());
  std::fs::remove_dir_all(&dir).unwrap();
  result?;
  set.settle_fills();
  if let Some((module, residue)) = set.browser_only.first() {
    return Err(format!("{module}: {}", residue.message));
  }
  let library: Components = set.components.iter().map(|(module, component)| (module.clone(), Arc::new(prepare(component)))).collect();
  let module = "routes/page.tsx#default";
  Interpreter::default().with_consts(Some(Arc::new(set.consts.clone()))).render_module(module, &library[module], &ValueMap::default(), &library).map(|r| r.html).map_err(|e| format!("{e:?}"))
}

fn page(body: &str) -> Result<String, String> {
  let tag = format!("{:x}", body.len() ^ body.bytes().map(|b| b as usize).sum::<usize>());
  html(&tag, &[("routes/page.tsx", &format!("export default function Page() {{\n  const when = new Date(\"2025-06-15T12:00:00Z\");\n  return <p>{body}</p>;\n}}\n"))])
}

#[test]
fn a_locale_written_in_the_code_formats_under_it() {
  assert_eq!(page("{new Intl.NumberFormat(\"de-DE\").format(1234.5)}").as_deref(), Ok("<p>1.234,5</p>"));
  assert_eq!(page("{new Intl.NumberFormat(\"en-US\", { maximumFractionDigits: 1 }).format(1234.56)}").as_deref(), Ok("<p>1,234.6</p>"));
  assert_eq!(page("{new Intl.DateTimeFormat(\"en-US\", { dateStyle: \"medium\", timeZone: \"UTC\" }).format(when)}").as_deref(), Ok("<p>Jun 15, 2025</p>"));
  assert_eq!(page("{when.toLocaleDateString(\"de-DE\", { dateStyle: \"long\" })}").as_deref(), Ok("<p>15. Juni 2025</p>"));
}

#[test]
fn a_locale_read_at_render_time_formats_under_it() {
  let page = "function List({ locale, items }: { locale: string; items: string[] }) {\n  return <p>{new Intl.ListFormat(locale, { type: \"conjunction\" }).format(items)} {new Intl.NumberFormat(locale).format(1234.5)}</p>;\n}\nexport default function Page() {\n  return <main><List locale=\"fr-FR\" items={[\"a\", \"b\", \"c\"]} /><List locale=\"en-US\" items={[\"a\", \"b\", \"c\"]} /></main>;\n}\n";
  assert_eq!(html("runtime_locale", &[("routes/page.tsx", page)]).as_deref(), Ok("<main><p>a, b et c 1\u{202f}234,5</p><p>a, b, and c 1,234.5</p></main>"));
}

#[test]
fn to_locale_string_reads_its_options_as_number_format_does() {
  assert_eq!(page("{(100000).toLocaleString(\"en-US\", { minimumFractionDigits: 2, maximumFractionDigits: 2 })}").as_deref(), Ok("<p>100,000.00</p>"));
  assert_eq!(page("{(1234.5678).toLocaleString(\"en-US\", { maximumFractionDigits: 1 })}").as_deref(), Ok("<p>1,234.6</p>"));
  assert_eq!(page("{(9999).toLocaleString(\"en-US\", { style: \"currency\", currency: \"USD\" })}").as_deref(), Ok("<p>$9,999.00</p>"));
  assert_eq!(page("{(1234567).toLocaleString()}").as_deref(), Ok("<p>1,234,567</p>"));
  assert_eq!(page("{(1234567).toLocaleString(\"en-US\")}").as_deref(), Ok("<p>1,234,567</p>"));
  assert_eq!(page("{(0.5).toLocaleString(\"en-US\", { style: \"percent\" })}").as_deref(), Ok("<p>50%</p>"));
  let out = page("{(0.5).toLocaleString(\"en-US\", { style: \"unit\", unit: \"meter\" })}");
  assert!(out.as_ref().is_err_and(|e| e.contains("`style: \"unit\"`")), "{out:?}");
}

#[test]
fn a_currency_writes_its_symbol_unless_the_code_is_asked_for() {
  assert_eq!(page("{new Intl.NumberFormat(\"en-US\", { style: \"currency\", currency: \"USD\", minimumFractionDigits: 0 }).format(9999)}").as_deref(), Ok("<p>$9,999</p>"));
  assert_eq!(page("{new Intl.NumberFormat(\"en-US\", { style: \"currency\", currency: \"USD\" }).format(1234.5)}").as_deref(), Ok("<p>$1,234.50</p>"));
  assert_eq!(page("{new Intl.NumberFormat(\"de-DE\", { style: \"currency\", currency: \"EUR\" }).format(1234.5)}").as_deref(), Ok("<p>1.234,50\u{a0}€</p>"));
  assert_eq!(page("{new Intl.NumberFormat(\"en-US\", { style: \"currency\", currency: \"USD\", currencyDisplay: \"code\" }).format(1234.5)}").as_deref(), Ok("<p>USD\u{a0}1,234.50</p>"));
  assert_eq!(page("{new Intl.NumberFormat(\"en-US\", { style: \"currency\", currency: \"CAD\", currencyDisplay: \"narrowSymbol\" }).format(5)}").as_deref(), Ok("<p>$5.00</p>"));
  assert_eq!(page("{new Intl.NumberFormat(\"en-US\", { style: \"currency\", currency: \"CAD\" }).format(5)}").as_deref(), Ok("<p>CA$5.00</p>"));
}

#[test]
fn a_date_formats_by_its_parts() {
  assert_eq!(page("{new Intl.DateTimeFormat(\"en-US\", { weekday: \"long\", timeZone: \"UTC\" }).format(when)}").as_deref(), Ok("<p>Sunday</p>"));
  assert_eq!(page("{new Intl.DateTimeFormat(\"en-US\", { weekday: \"short\" }).format(when)}").as_deref(), Ok("<p>Sun</p>"));
  assert_eq!(page("{new Intl.DateTimeFormat(\"en-US\", { month: \"long\", day: \"numeric\" }).format(when)}").as_deref(), Ok("<p>June 15</p>"));
  assert_eq!(page("{new Intl.DateTimeFormat(\"en-US\", { year: \"numeric\", month: \"short\", day: \"numeric\" }).format(when)}").as_deref(), Ok("<p>Jun 15, 2025</p>"));
  assert_eq!(page("{new Intl.DateTimeFormat(\"en-US\", { weekday: \"long\", year: \"numeric\", month: \"long\", day: \"numeric\" }).format(when)}").as_deref(), Ok("<p>Sunday, June 15, 2025</p>"));
  assert_eq!(page("{new Intl.DateTimeFormat(\"de-DE\", { weekday: \"long\" }).format(when)}").as_deref(), Ok("<p>Sonntag</p>"));
  assert_eq!(page("{new Intl.DateTimeFormat(\"en-US\", { year: \"numeric\", month: \"long\" }).format(when)}").as_deref(), Ok("<p>June 2025</p>"));
  assert_eq!(page("{new Intl.DateTimeFormat(\"en-US\", { year: \"numeric\", month: \"numeric\", day: \"numeric\" }).format(when)}").as_deref(), Ok("<p>6/15/2025</p>"));
  let viewer = "export default function Page() {\n  return <p>{new Intl.DateTimeFormat(\"en-US\", { hour: \"numeric\" }).format(new Date(\"2025-06-15T12:00:00Z\"))}</p>;\n}\n";
  let dir = app("hour_viewer_zone", &[("routes/page.tsx", viewer)]);
  let mut set = ComponentSet::new(&dir);
  set.lower("routes/page.tsx#default").unwrap_or_else(|e| panic!("{e}"));
  let texts = format!("{:?}", set.browser_texts);
  assert!(texts.contains("viewer's time zone"), "{texts}");
}

#[test]
fn every_field_option_the_browser_reads_formats_in_the_pattern_v8_resolves() {
  assert_eq!(page("{new Intl.DateTimeFormat(\"en-US\", { month: \"2-digit\", day: \"2-digit\", timeZone: \"UTC\" }).format(when)}").as_deref(), Ok("<p>06/15</p>"));
  assert_eq!(page("{new Intl.DateTimeFormat(\"en-US\", { hour: \"numeric\", minute: \"2-digit\", timeZone: \"UTC\" }).format(when)}").as_deref(), Ok("<p>12:00 PM</p>"));
  assert_eq!(page("{new Intl.DateTimeFormat(\"en-US\", { hour: \"numeric\", hour12: false, timeZone: \"UTC\" }).format(when)}").as_deref(), Ok("<p>12</p>"));
  assert_eq!(page("{new Intl.DateTimeFormat(\"en-US\", { timeStyle: \"long\", timeZone: \"UTC\" }).format(when)}").as_deref(), Ok("<p>12:00:00 PM UTC</p>"));
  assert_eq!(page("{new Intl.DateTimeFormat(\"en-US\", { era: \"short\", year: \"numeric\", timeZone: \"UTC\" }).format(when)}").as_deref(), Ok("<p>2025 AD</p>"));
  assert_eq!(page("{new Intl.DateTimeFormat(\"en-US\", { minute: \"2-digit\", second: \"2-digit\", fractionalSecondDigits: 3, timeZone: \"UTC\" }).format(when)}").as_deref(), Ok("<p>00:00.000</p>"));
  assert_eq!(page("{new Intl.DateTimeFormat(\"en-US\", { hour: \"numeric\", minute: \"2-digit\", timeZoneName: \"short\", timeZone: \"America/New_York\" }).format(when)}").as_deref(), Ok("<p>8:00 AM EDT</p>"));
}

#[test]
fn each_to_locale_method_adds_the_fields_ecma_402_defaults_it_to() {
  assert_eq!(page("{when.toLocaleTimeString(\"en-US\", { timeZone: \"UTC\", hour12: false })}").as_deref(), Ok("<p>12:00:00</p>"));
  assert_eq!(page("{when.toLocaleDateString(\"en-US\", { timeZone: \"UTC\", month: \"short\" })}").as_deref(), Ok("<p>Jun</p>"));
  assert_eq!(page("{when.toLocaleString(\"en-US\", { timeZone: \"UTC\", hour12: false })}").as_deref(), Ok("<p>6/15/2025, 12:00:00</p>"));
  let out = page("{when.toLocaleTimeString(\"en-US\", { dateStyle: \"short\", timeZone: \"UTC\" })}");
  assert!(out.as_ref().is_err_and(|e| e.contains("`dateStyle`")), "{out:?}");
}

#[test]
fn a_date_option_the_server_cannot_write_is_named() {
  for (options, named) in [
    ("{ hour: \"numeric\", dayPeriod: \"short\", timeZone: \"UTC\" }", "`dayPeriod`"),
    ("{ hour: \"numeric\", hourCycle: \"h24\", timeZone: \"UTC\" }", "h24"),
    ("{ hour: \"numeric\", timeZoneName: \"shortGeneric\", timeZone: \"UTC\" }", "generic"),
    ("{ dateStyle: \"short\", month: \"long\", timeZone: \"UTC\" }", "`month`"),
  ] {
    let out = page(&format!("{{new Intl.DateTimeFormat(\"en-US\", {options}).format(when)}}"));
    assert!(out.as_ref().is_err_and(|e| e.contains(named)), "{options}: {out:?}");
  }
  let loader = "export async function load() {\n  return { at: new Intl.DateTimeFormat(\"en-US\", { hour: \"numeric\", timeZoneName: \"short\" }).format(new Date(0)) };\n}\n";
  let dir = app("loader_zone_name", &[("routes/a/page.loader.ts", loader)]);
  let err = ComponentSet::new(&dir).lower_loader("routes/a/page.loader.ts").err().map(|e| e.to_string()).unwrap_or_default();
  assert!(err.contains("`timeZoneName`") && err.contains("this machine's zone"), "{err}");
}

#[test]
fn a_formatter_kept_as_a_value_formats_as_the_inline_form_would() {
  let total = "const formatter = new Intl.NumberFormat('en-US', {\n  style: 'currency',\n  currency: 'USD',\n  minimumFractionDigits: 0,\n});\n\nexport default function Total({quantity}) {\n  return (\n    <div className=\"row total\">\n      <span>Total</span>\n      <span>{formatter.format(quantity * 9999)}</span>\n    </div>\n  );\n}\n";
  let out = html("module_level", &[("src/Total.js", total), ("routes/page.tsx", "import Total from \"@src/Total\";\nexport default function Page() {\n  return <Total quantity={2} />;\n}\n")]);
  assert_eq!(out.as_deref(), Ok("<div class=\"row total\"><span>Total</span><span>$19,998</span></div>"));
  let local = "export default function Page() {\n  const money = new Intl.NumberFormat(\"de-DE\", { style: \"currency\", currency: \"EUR\" });\n  const day = new Intl.DateTimeFormat(\"en-US\", { weekday: \"long\" });\n  return <p>{money.format(12.5)} {day.format(new Date(\"2025-06-15T12:00:00Z\"))}</p>;\n}\n";
  assert_eq!(html("local", &[("routes/page.tsx", local)]).as_deref(), Ok("<p>12,50\u{a0}€ Sunday</p>"));
  let shared = "export const money = new Intl.NumberFormat(\"en-US\", { style: \"currency\", currency: \"USD\" });\n";
  let out = html("imported", &[("src/money.ts", shared), ("routes/page.tsx", "import { money } from \"@src/money\";\nexport default function Page() {\n  return <p>{money.format(3)}</p>;\n}\n")]);
  assert_eq!(out.as_deref(), Ok("<p>$3.00</p>"));
}

#[test]
fn plural_rules_a_collator_and_relative_time_format_on_the_server() {
  assert_eq!(page("{new Intl.PluralRules(\"en-US\").select(1)}").as_deref(), Ok("<p>one</p>"));
  assert_eq!(page("{new Intl.PluralRules(\"en-US\", { type: \"ordinal\" }).select(22)}").as_deref(), Ok("<p>two</p>"));
  assert_eq!(page("{new Intl.Collator(\"en-US\", { sensitivity: \"base\" }).compare(\"a\", \"á\")}").as_deref(), Ok("<p>0</p>"));
  assert_eq!(page("{[\"item10\", \"item2\"].toSorted(new Intl.Collator(\"en-US\", { numeric: true }).compare).join(\" \")}").as_deref(), Ok("<p>item2 item10</p>"));
  assert_eq!(page("{\"a\".localeCompare(\"A\", \"en-US\", { sensitivity: \"base\" })}").as_deref(), Ok("<p>0</p>"));
  assert_eq!(page("{new Intl.RelativeTimeFormat(\"en-US\", { numeric: \"auto\" }).format(-1, \"day\")}").as_deref(), Ok("<p>yesterday</p>"));
  assert_eq!(page("{new Intl.RelativeTimeFormat(\"fr-FR\").format(3, \"hours\")}").as_deref(), Ok("<p>dans 3 heures</p>"));
  assert_eq!(page("{new Intl.Collator(\"en-US\", { caseFirst: \"upper\" }).compare(\"a\", \"A\")}").as_deref(), Ok("<p>1</p>"));
  assert_eq!(page("{new Intl.Collator(\"en-US\", { ignorePunctuation: true }).compare(\"a-b\", \"ab\")}").as_deref(), Ok("<p>0</p>"));
}

#[test]
fn number_and_date_formats_read_grouping_sign_integer_digits_and_time_styles() {
  assert_eq!(page("{new Intl.NumberFormat(\"en-US\", { useGrouping: false }).format(1234567)}").as_deref(), Ok("<p>1234567</p>"));
  assert_eq!(page("{new Intl.NumberFormat(\"en-US\", { minimumIntegerDigits: 3 }).format(7)}").as_deref(), Ok("<p>007</p>"));
  assert_eq!(page("{new Intl.NumberFormat(\"en-US\", { signDisplay: \"always\" }).format(5)}").as_deref(), Ok("<p>+5</p>"));
  assert_eq!(page("{new Intl.DateTimeFormat(\"en-US\", { timeStyle: \"short\", timeZone: \"UTC\" }).format(when)}").as_deref(), Ok("<p>12:00 PM</p>"));
  assert_eq!(page("{new Intl.DateTimeFormat(\"en-US\", { dateStyle: \"medium\", timeStyle: \"short\", timeZone: \"UTC\" }).format(when)}").as_deref(), Ok("<p>Jun 15, 2025, 12:00 PM</p>"));
  assert_eq!(page("{when.toLocaleString(\"en-US\", { timeZone: \"UTC\" })}").as_deref(), Ok("<p>6/15/2025, 12:00:00 PM</p>"));
  assert_eq!(page("{when.toLocaleDateString(\"fa\", { timeZone: \"Asia/Tehran\" })}").as_deref(), Ok("<p>۱۴۰۴/۳/۲۵</p>"));
  assert_eq!(page("{when.toLocaleTimeString(\"de-DE\", { timeZone: \"Asia/Tokyo\" })}").as_deref(), Ok("<p>21:00:00</p>"));
  assert_eq!(page("{new Intl.DateTimeFormat(\"th\", { timeZone: \"UTC\" }).format(when)}").as_deref(), Ok("<p>15/6/2568</p>"));
  let viewer = "export default function Page() {\n  return <p>{new Intl.DateTimeFormat(\"en-US\", { timeStyle: \"short\" }).format(new Date(\"2025-06-15T12:00:00Z\"))}</p>;\n}\n";
  let dir = app("viewer_zone", &[("routes/page.tsx", viewer)]);
  let mut set = ComponentSet::new(&dir);
  set.lower("routes/page.tsx#default").unwrap_or_else(|e| panic!("{e}"));
  let texts = format!("{:?}", set.browser_texts);
  assert!(texts.contains("viewer's time zone") && texts.contains("timeZone: \\\"UTC\\\""), "{texts}");
  assert_eq!(page("{new Intl.DateTimeFormat(\"en-US\", { timeStyle: \"full\", timeZone: \"UTC\" }).format(when)}").as_deref(), Ok("<p>12:00:00 PM Coordinated Universal Time</p>"));
  let out = page("{new Intl.NumberFormat(\"en-US\", { notation: \"compact\" }).format(1234)}");
  assert!(out.as_ref().is_err_and(|e| e.contains("`notation`")), "{out:?}");
}

#[test]
fn a_loader_formats_with_intl_as_a_component_does_and_names_a_call_it_cannot_read() {
  let loader = "export async function load() {\n  return { share: new Intl.NumberFormat(\"en-US\", { style: \"percent\" }).format(0.25), ago: new Intl.RelativeTimeFormat(\"en-US\").format(-2, \"day\"), order: new Intl.PluralRules(\"en-US\", { type: \"ordinal\" }).select(3) };\n}\n";
  let dir = app("loader", &[("routes/a/page.loader.ts", loader)]);
  let body = ComponentSet::new(&dir).lower_loader("routes/a/page.loader.ts").unwrap_or_else(|e| panic!("{e}"));
  let printed = format!("{body:?}");
  assert!(printed.contains("\"number\"") && printed.contains("\"relative\"") && printed.contains("\"plural\""), "{printed}");
  let refused = "export async function load() {\n  return { short: new Intl.NumberFormat(\"en-US\", { notation: \"compact\" }).format(1234) };\n}\n";
  let dir = app("loader_refused", &[("routes/a/page.loader.ts", refused)]);
  let err = ComponentSet::new(&dir).lower_loader("routes/a/page.loader.ts").err().map(|e| e.to_string()).unwrap_or_default();
  assert!(err.contains("`notation`") && err.contains("Intl.NumberFormat"), "{err}");
}

#[test]
fn a_formatter_made_with_the_documents_locale_formats_under_the_requests() {
  let page = "import { localeTag } from \"@snapfire/fsr/client/intl\";\nexport default function Page() {\n  return <p>{new Intl.NumberFormat(localeTag()).format(1234.5)} {localeTag()}</p>;\n}\n";
  assert_eq!(html("locale_tag", &[("routes/page.tsx", page)]).as_deref(), Ok("<p>1,234.5 en</p>"));
  let root = "import { localeTag } from \"@snapfire/fsr/client\";\nexport default function Page() {\n  return <p>{localeTag()}</p>;\n}\n";
  assert_eq!(html("locale_tag_root", &[("routes/page.tsx", root)]).as_deref(), Ok("<p>en</p>"));
}

#[test]
fn a_bare_to_locale_string_formats_under_the_requests_locale_as_the_browser_formats_under_the_documents() {
  let dir = app("bare_locale", &[("routes/page.tsx", "export default function Page({ n }: { n: number }) {\n  return <p>{n.toLocaleString()}</p>;\n}\n")]);
  let mut set = ComponentSet::new(&dir);
  set.lower("routes/page.tsx#default").unwrap_or_else(|e| panic!("{e}"));
  let tree = format!("{:?}", set.components.iter().find(|(m, _)| m == "routes/page.tsx#default").unwrap().1.render);
  assert!(tree.contains("name: \"number\"") && !tree.contains("LocaleNumber"), "{tree}");
}
