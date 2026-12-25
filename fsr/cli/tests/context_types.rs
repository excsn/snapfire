//! The context types an application writes against are declared once, in the generated host module, from the table of the context's fields.

use std::path::Path;

use snapfire_fsr_cli::new::{create, NewOptions};
use snapfire_fsr_cli::{build, Options};
use snapfire_fsr_core::context::ctx_members;
use snapfire_fsr_test_internal::Scratch;

const AUTHORING: &str = include_str!("../embedded/authoring/index.d.ts");

fn host_module(tag: &str) -> String {
  let root = Scratch::new(tag);
  create(root.path(), NewOptions::default().fetch(false)).unwrap();
  let app = root.join(Path::new("app"));
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("{e}"));
  built.files.iter().find(|(name, _)| name == "generated/host.ts").map(|(_, text)| text.clone()).expect("a generated/host.ts")
}

#[test]
fn the_generated_ctx_declares_the_fields_of_the_table() {
  let host = host_module("context-types-ctx");
  let declared = format!("export interface Ctx<P extends keyof Routes = keyof Routes> {{\n{}}}\n", ctx_members());
  assert!(host.contains(&declared), "{host}");
}

#[test]
fn the_authoring_module_declares_no_context_and_no_action_of_its_own() {
  for declaration in ["export interface Ctx", "export interface ActionCtx", "export function action"] {
    assert!(!AUTHORING.contains(declaration), "the authoring module declares `{declaration}`");
  }
  let host = host_module("context-types-action");
  assert!(!host.contains("action as declare"), "{host}");
  assert!(host.contains("export function action<"), "{host}");
}
