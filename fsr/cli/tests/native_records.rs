use std::path::PathBuf;

use snapfire_fsr_cli::native;
use snapfire_fsr_service::{Field, Type, TypeDef, Variant};

const ENUMS: &str = "use snapfire_fsr_macros::{service, Record};\n\n#[derive(Record)]\npub enum Layout {\n  Table,\n  CreatedAt,\n  #[record(name = \"cal\")]\n  Calendar,\n}\n\n#[derive(Record)]\npub enum Order {\n  Kind,\n  Property(u32),\n  Sorted { property: String, is_descending: bool, #[record(optional)] note: Option<Layout> },\n}\n\n#[derive(Clone)]\npub struct Views;\n\n#[service]\nimpl Views {\n  pub fn layouts(&self) -> Vec<Layout> {\n    todo!()\n  }\n\n  pub fn order_of(&self, order: Order) -> Order {\n    order\n  }\n}\n";

fn src(name: &str, files: &[(&str, &str)]) -> PathBuf {
  let dir = std::env::temp_dir().join(format!("fsr-native-records-{name}-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  std::fs::create_dir_all(&dir).unwrap();
  for (file, text) in files {
    std::fs::write(dir.join(file), text).unwrap();
  }
  dir
}

#[test]
fn an_enum_record_reads_as_the_union_its_derive_writes() {
  let dir = src("union", &[("views.rs", ENUMS)]);
  let found = native::read(&dir).unwrap();
  let contract = &found.services[0].contract;
  assert_eq!(contract.services["views"].methods["layouts"].returns, Type::list(Type::named("Layout")));
  assert_eq!(contract.services["views"].methods["orderOf"].params[0].ty, Type::named("Order"));
  assert_eq!(contract.types["Order"], TypeDef::Union { variants: vec![Variant::unit("kind"), Variant::with("property", Type::U32), Variant::with("sorted", Type::named("OrderSorted"))] });
  assert_eq!(
    contract.types["OrderSorted"],
    TypeDef::record(vec![
      Field::new("property", Type::Str).present(true),
      Field::new("isDescending", Type::Bool).present(true),
      Field::new("note", Type::optional(Type::named("Layout"))),
    ])
  );
  assert_eq!(contract.types["Layout"], TypeDef::Union { variants: vec![Variant::unit("table"), Variant::unit("createdAt"), Variant::unit("cal")] });
  contract.validate().unwrap();
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_variant_carrying_two_unnamed_values_fails_the_build() {
  let dir = src("pair", &[("views.rs", "pub enum Span {\n  Between(u32, u32),\n}\n\n#[service]\nimpl Views {\n  pub fn span(&self) -> Span {\n    todo!()\n  }\n}\n")]);
  let err = native::read(&dir).unwrap_err().to_string();
  assert!(err.contains("service `views`: `Span::Between` carries one value or named fields"), "{err}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_variant_record_named_like_a_struct_fails_the_build() {
  let dir = src("clash", &[("views.rs", "pub struct OrderSorted {\n  pub at: u32,\n}\n\npub enum Order {\n  Sorted { by: String },\n}\n\n#[service]\nimpl Views {\n  pub fn order(&self) -> Order {\n    todo!()\n  }\n}\n")]);
  let err = native::read(&dir).unwrap_err().to_string();
  assert!(err.contains("service `views`: `Order::Sorted` carries a record named `OrderSorted`, which a struct under `src/` is named too"), "{err}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_native_module_declares_an_enum_it_names_as_a_tagged_union() {
  let dir = src("native", &[("clock.rs", "pub enum Phase {\n  Day,\n  Night(u32),\n  Dusk { minutes: u32 },\n}\n\npub struct Clock;\n\n#[native]\nimpl Clock {\n  pub fn phase(&self) -> Phase {\n    todo!()\n  }\n}\n")]);
  let declarations = native::declarations(&native::read(&dir).unwrap());
  assert!(declarations.contains("export type Phase =\n  | { tag: \"day\" }\n  | { tag: \"night\"; payload: number }\n  | { tag: \"dusk\"; payload: PhaseDusk };\n"), "{declarations}");
  assert!(declarations.contains("export interface PhaseDusk {\n  minutes: number;\n}\n"), "{declarations}");
  assert!(declarations.contains("export type PhaseTag = Phase[\"tag\"];\n"), "{declarations}");
  assert!(declarations.contains("    phase(): Phase;"), "{declarations}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_raw_identifier_field_reads_without_its_prefix_as_the_derive_keys_it() {
  let dir = src("raw", &[("views.rs", "pub struct Gift {\n  pub r#type: String,\n}\n\n#[service]\nimpl Views {\n  pub fn gift(&self) -> Gift {\n    todo!()\n  }\n}\n")]);
  let found = native::read(&dir).unwrap();
  assert_eq!(found.services[0].contract.types["Gift"], TypeDef::record(vec![Field::new("type", Type::Str).present(true)]));
  std::fs::remove_dir_all(&dir).unwrap();
}
