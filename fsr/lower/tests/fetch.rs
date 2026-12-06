//! `fetch(url, init)` in a body: a call to the built-in fetch service, answering a `Response` whose status, `ok`, `text()` and `json()` read as a route handler's do.

use snapfire_fsr_ir::ast::Body;
use snapfire_fsr_ir::Expr;
use snapfire_fsr_lower::lower_loader;

fn calls(body: &Body) -> Vec<(String, String, Vec<String>)> {
  let mut out = Vec::new();
  snapfire_fsr_ir::ast::body_visit(body, &mut |e| {
    if let Expr::Call { service, method, args } = e {
      out.push((service.clone(), method.clone(), args.iter().map(|(name, _)| name.clone()).collect()));
    }
  });
  out
}

#[test]
fn fetch_is_a_call_to_the_fetch_service_and_its_response_reads_as_one() {
  let source = "export async function load() {\n  const response = await fetch(\"https://raw.example.com/prompts.json\", { headers: { accept: \"application/json\" } });\n  if (response.status === 404) return { missing: true };\n  if (!response.ok) throw new Error(`HTTP ${response.status}: ${response.statusText}`);\n  const data = await response.json();\n  return { missing: false, data };\n}\n";
  let body = lower_loader("page.loader.ts", source).unwrap_or_else(|e| panic!("{e}"));
  assert_eq!(calls(&body), [("fetch".to_owned(), "request".to_owned(), vec!["url".to_owned(), "init".to_owned()])]);
}

#[test]
fn a_fetch_the_body_binds_itself_is_left_to_that_binding() {
  let source = "const fetch = (url: string) => ({ url });\n\nexport async function load() {\n  return fetch(\"https://x.example.com\");\n}\n";
  let body = lower_loader("page.loader.ts", source).unwrap_or_else(|e| panic!("{e}"));
  assert!(calls(&body).is_empty());
}
