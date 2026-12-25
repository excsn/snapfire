//! A context field reads the same whether a body destructures it or reaches it through its `ctx` parameter, in every kind of body.

use snapfire_fsr_core::context::{Access, ContextField};
use snapfire_fsr_lower::{lower_loader, lower_meta_with, lower_middleware, lower_theme, SessionDefaults};

fn destructured(field: &str, read: &str) -> String {
  format!("export async function load({{ {field} }}: Ctx) {{\n  return {{ v: {read} }};\n}}\n")
}

fn through_ctx(read: &str) -> String {
  format!("export async function load(ctx: Ctx) {{\n  return {{ v: ctx.{read} }};\n}}\n")
}

const FILE: &str = "routes/page.loader.ts";

#[test]
fn a_field_read_whole_lowers_alike_destructured_and_through_ctx() {
  for field in ContextField::ALL.iter().filter(|field| field.access().whole()).map(|field| field.name()) {
    let plain = lower_loader(FILE, &destructured(field, field)).unwrap_or_else(|e| panic!("`{field}` destructured: {e}"));
    let via = lower_loader(FILE, &through_ctx(field)).unwrap_or_else(|e| panic!("`ctx.{field}`: {e}"));
    assert_eq!(via, plain, "{field}");
  }
}

#[test]
fn a_field_read_by_key_lowers_alike_destructured_and_through_ctx() {
  for field in ContextField::ALL.iter().filter(|field| field.access().keyed() || field.access() == Access::WholeOrPath).map(|field| field.name()) {
    let read = format!("{field}.subject");
    let plain = lower_loader(FILE, &destructured(field, &read)).unwrap_or_else(|e| panic!("`{read}` destructured: {e}"));
    let via = lower_loader(FILE, &through_ctx(&read)).unwrap_or_else(|e| panic!("`ctx.{read}`: {e}"));
    assert_eq!(via, plain, "{read}");
  }
}

#[test]
fn a_field_read_only_by_key_is_refused_whole_in_both_spellings() {
  for field in ContextField::ALL.iter().filter(|field| field.access() == Access::Key).map(|field| field.name()) {
    let plain = lower_loader(FILE, &destructured(field, field)).unwrap_err().to_string();
    let via = lower_loader(FILE, &through_ctx(field)).unwrap_err().to_string();
    assert!(plain.contains(&format!("`{field}` as a whole; read one of its fields")), "{plain}");
    assert!(via.contains(&format!("`ctx.{field}` as a whole; read one of its fields")), "{via}");
  }
}

#[test]
fn a_field_read_only_by_a_call_is_refused_as_a_value_in_both_spellings() {
  for field in ContextField::ALL.iter().filter(|field| field.access() == Access::Calls).map(|field| field.name()) {
    let plain = lower_loader(FILE, &destructured(field, field)).unwrap_err().to_string();
    let via = lower_loader(FILE, &through_ctx(field)).unwrap_err().to_string();
    assert!(plain.contains(&format!("`{field}` as a value; call a method on it")), "{plain}");
    assert!(via.contains(&format!("`ctx.{field}` as a value; call a method on it")), "{via}");
  }
}

#[test]
fn a_name_the_context_does_not_have_is_refused_in_both_spellings() {
  let plain = lower_loader(FILE, &destructured("bogus", "bogus")).unwrap_err().to_string();
  let via = lower_loader(FILE, &through_ctx("bogus")).unwrap_err().to_string();
  assert!(plain.contains("`bogus` is not a field of the context"), "{plain}");
  assert!(via.contains("`bogus` is not a field of the context"), "{via}");
}

#[test]
fn data_is_a_field_of_a_metas_context_and_not_of_a_loaders() {
  let via = lower_loader(FILE, &through_ctx("data")).unwrap_err().to_string();
  assert!(via.contains("`data` is not a field of the context"), "{via}");
}

#[test]
fn a_meta_reads_its_data_alike_destructured_and_through_ctx() {
  let load = "export async function load() {\n  return { name: \"x\" };\n}\n";
  let plain = format!("{load}export const meta = ({{ data, locale }}) => ({{ title: data.name, description: locale }});\n");
  let via = format!("{load}export const meta = (ctx) => ({{ title: ctx.data.name, description: ctx.locale }});\n");
  let defaults = SessionDefaults::new();
  let plain = lower_meta_with(FILE, &plain, &defaults).expect("lowers").expect("a meta");
  let via = lower_meta_with(FILE, &via, &defaults).unwrap_or_else(|e| panic!("through ctx: {e}")).expect("a meta");
  assert_eq!(via, plain);
}

#[test]
fn a_theme_reads_its_theme_alike_destructured_and_through_ctx() {
  let plain = lower_theme("theme.ts", "export function theme({ theme }) {\n  return { name: theme.name };\n}\n").expect("lowers");
  let via = lower_theme("theme.ts", "export function theme(ctx) {\n  return { name: ctx.theme.name };\n}\n").unwrap_or_else(|e| panic!("through ctx: {e}"));
  assert_eq!(via, plain);
}

#[test]
fn a_middleware_reads_its_request_alike_destructured_and_through_ctx() {
  let plain = "export async function middleware({ request, next }) {\n  if (request.path === \"/old\") {\n    return next(\"/new\");\n  }\n  return next();\n}\n";
  let via = "export async function middleware(ctx) {\n  if (ctx.request.path === \"/old\") {\n    return ctx.next(\"/new\");\n  }\n  return ctx.next();\n}\n";
  let plain = lower_middleware("middleware.ts", plain).expect("lowers");
  let via = lower_middleware("middleware.ts", via).unwrap_or_else(|e| panic!("through ctx: {e}"));
  assert_eq!(via, plain);
}
