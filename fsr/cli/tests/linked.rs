//! A `#[service]` contract taken from the application's built binary: the records the derive writes, from the crate or another one, and what a build refuses.

use std::path::{Path, PathBuf};

use snapfire_fsr_cli::{build, dev, emit, DevOptions, Options};

const FSR: &str = env!("CARGO_MANIFEST_DIR");

fn dep(name: &str) -> String {
  let dir = Path::new(FSR).join("..").join(name).canonicalize().unwrap();
  format!("snapfire_fsr_{name} = {{ path = {:?} }}\n", dir.display().to_string())
}

fn deps() -> String {
  ["core", "macros", "runtime", "service"].iter().map(|name| dep(name)).collect::<String>() + "futures-util = \"0.3\"\n"
}

const DOMAIN: &str = "use snapfire_fsr_macros::Record;\n\n#[derive(Record)]\npub struct Task {\n  pub title: String,\n  pub created_at: i64,\n}\n\n#[derive(Record)]\npub enum Layout {\n  Table,\n  Board,\n}\n";

const MAIN: &str = "use std::sync::Arc;\n\nuse domain::{Layout, Task};\nuse snapfire_fsr_macros::service;\n\n#[derive(Clone)]\npub struct Views;\n\n#[service]\nimpl Views {\n  pub fn tasks(&self) -> Vec<Task> {\n    Vec::new()\n  }\n\n  pub fn layout(&self) -> Layout {\n    Layout::Board\n  }\n}\n\nfn main() {\n  let _ = snapfire_fsr_service::Services::builder().transport(\"views\", Arc::new(Views)).build();\n  std::thread::sleep(std::time::Duration::from_secs(600));\n}\n";

fn project(tag: &str) -> PathBuf {
  project_with(tag, &deps())
}

/// `project`, its `domain` crate depending on `domain_deps`.
fn project_with(tag: &str, domain_deps: &str) -> PathBuf {
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-linked-{tag}-{}-{nanos}", std::process::id()));
  let files = [
    ("Cargo.toml", format!("[package]\nname = \"views\"\nversion = \"0.0.0\"\nedition = \"2024\"\npublish = false\n\n[workspace]\nmembers = [\"domain\"]\n\n[dependencies]\ndomain = {{ path = \"domain\" }}\n{}", deps())),
    ("src/main.rs", MAIN.to_owned()),
    ("domain/Cargo.toml", format!("[package]\nname = \"domain\"\nversion = \"0.0.0\"\nedition = \"2024\"\npublish = false\n\n[dependencies]\n{domain_deps}")),
    ("domain/src/lib.rs", DOMAIN.to_owned()),
    ("app/routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n".to_owned()),
    ("app/importmap.json", r#"{"imports":{"@snapfire/fsr/client/react":"/r","react":"/r","react-dom/client":"/d"}}"#.to_owned()),
    ("app/vendor/.fsr-vendor.json", r#"{"packages":{"react":{"version":"18.3.1"},"react-dom":{"version":"18.3.1"}}}"#.to_owned()),
  ];
  for (rel, text) in files {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
  }
  std::fs::copy(Path::new(FSR).join("../Cargo.lock"), root.join("Cargo.lock")).unwrap();
  root
}

/// One target directory for every run of these tests, so a run after the first builds only the two crates.
fn shared_target() {
  let target = std::env::temp_dir().join("fsr-cli-linked-target");
  // SAFETY: each nextest test is its own process and nothing else reads the environment while this test sets it.
  unsafe { std::env::set_var("CARGO_TARGET_DIR", target) };
}

fn generated(built: &snapfire_fsr_cli::Built, rel: &str) -> String {
  built.files.iter().find(|(name, _)| name == rel).map(|(_, text)| text.clone()).unwrap_or_else(|| panic!("no {rel}"))
}

#[test]
fn a_service_naming_records_from_another_crate_is_typed_from_the_built_binary() {
  shared_target();
  let root = project("typed");
  let app = root.join("app");
  assert!(dev::refresh_linked(&app).unwrap(), "the first refresh builds and asks");
  let built = build(&app, &Options::default()).unwrap();
  assert_eq!(built.report.services, vec![("views".to_owned(), "src/main.rs".to_owned())]);
  let declarations = generated(&built, "generated/services.d.ts");
  for expected in ["export interface Task {\n  title: string;\n  createdAt: bigint;\n}", "export type Layout =\n  | { tag: \"table\" }\n  | { tag: \"board\" };", "    tasks(): Promise<Task[]>;", "    layout(): Promise<Layout>;"] {
    assert!(declarations.contains(expected), "missing {expected} in {declarations}");
  }
  assert!(generated(&built, "generated/contracts/rust.json").contains("\"createdAt\""));
  assert!(!dev::refresh_linked(&app).unwrap(), "nothing changed, so nothing is built");

  std::fs::write(root.join("domain/src/lib.rs"), DOMAIN.replace("  pub created_at: i64,\n", "  pub created_at: i64,\n  pub done: bool,\n")).unwrap();
  let stale = build(&app, &Options::default()).err().map(|e| e.to_string()).unwrap_or_default();
  assert!(stale.contains("rust.linked is missing or older than the Rust sources"), "{stale}");
  assert!(dev::refresh_linked(&app).unwrap(), "an edit to the other crate is a stale contract");
  let declarations = generated(&build(&app, &Options::default()).unwrap(), "generated/services.d.ts");
  assert!(declarations.contains("  done: boolean;"), "{declarations}");
  let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_crate_of_records_depends_on_core_and_the_macros_alone() {
  shared_target();
  let root = project_with("light", &(dep("core") + &dep("macros")));
  let app = root.join("app");
  assert!(dev::refresh_linked(&app).unwrap(), "the first refresh builds and asks");
  let declarations = generated(&build(&app, &Options::default()).unwrap(), "generated/services.d.ts");
  for expected in ["export interface Task {\n  title: string;\n  createdAt: bigint;\n}", "    tasks(): Promise<Task[]>;", "    layout(): Promise<Layout>;"] {
    assert!(declarations.contains(expected), "missing {expected} in {declarations}");
  }
  let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_relative_app_path_builds_the_crate_from_its_directory() {
  let root = one_crate("relative_app", "#[derive(Clone)]\npub struct Fleet;\n\n#[service]\nimpl Fleet {\n  pub fn count(&self) -> u32 {\n    0\n  }\n}\n", &["Fleet"]);
  shared_target();
  std::env::set_current_dir(&root).unwrap();
  let app = Path::new("app");
  assert!(dev::refresh_linked(app).unwrap(), "the first refresh builds and asks");
  let built = build(app, &Options::default()).unwrap();
  assert!(generated(&built, "generated/contracts/rust.json").contains("\"count\""));
  let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_build_script_cannot_build_the_application_of_a_crate_with_a_service() {
  let root = project("script");
  let refused = emit(&root.join("app"), DevOptions::default()).err().map(|e| e.to_string()).unwrap_or_default();
  assert!(refused.contains("has a `#[service]`") && refused.contains("run `fsr build`"), "{refused}");
  let _ = std::fs::remove_dir_all(&root);
}

/// An application whose crate, named `package`, holds `services` as `src/services.rs` and a `main` registering `register`, each a `#[service]` type.
fn one_crate(package: &str, services: &str, register: &[&str]) -> PathBuf {
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-linked-{package}-{}-{nanos}", std::process::id()));
  let registered: String = register.iter().map(|ty| format!(".transport(\"{}\", Arc::new(services::{ty}))", ty.to_lowercase())).collect();
  let main = format!("use std::sync::Arc;\n\nmod services;\n\nfn main() {{\n  let _ = snapfire_fsr_service::Services::builder(){registered}.build();\n}}\n");
  let files = [
    ("Cargo.toml", format!("[package]\nname = \"{package}\"\nversion = \"0.0.0\"\nedition = \"2024\"\npublish = false\n\n[workspace]\n\n[dependencies]\n{}", deps())),
    ("src/main.rs", main),
    ("src/services.rs", format!("#![allow(dead_code, unused_variables)]\nuse snapfire_fsr_macros::{{service, Record}};\nuse snapfire_fsr_runtime::ServiceError;\nuse snapfire_fsr_service::Caller;\n\n{services}")),
    ("app/routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n".to_owned()),
    ("app/importmap.json", r#"{"imports":{"@snapfire/fsr/client/react":"/r","react":"/r","react-dom/client":"/d"}}"#.to_owned()),
    ("app/vendor/.fsr-vendor.json", r#"{"packages":{"react":{"version":"18.3.1"},"react-dom":{"version":"18.3.1"}}}"#.to_owned()),
  ];
  for (rel, text) in files {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
  }
  std::fs::copy(Path::new(FSR).join("../Cargo.lock"), root.join("Cargo.lock")).unwrap();
  root
}

fn built(root: &Path) -> snapfire_fsr_cli::Built {
  shared_target();
  dev::refresh_linked(&root.join("app")).unwrap();
  build(&root.join("app"), &Options::default()).unwrap()
}

fn refused(root: &Path) -> String {
  shared_target();
  dev::refresh_linked(&root.join("app")).err().map(|e| e.to_string()).unwrap_or_else(|| panic!("{} built", root.display()))
}

#[test]
fn a_service_impl_beside_the_app_is_a_contract_the_build_writes_and_types() {
  let root = one_crate(
    "fleet_app",
    "#[derive(Record)]\npub struct Server {\n  pub name: String,\n  pub load_avg: f64,\n}\n\n#[derive(Clone)]\npub struct Fleet;\n\n#[service]\nimpl Fleet {\n  #[cache(ttl = \"15s\", tags = [\"servers\"], scope = \"shared\")]\n  pub async fn list(&self, section: String) -> Result<Vec<Server>, ServiceError> {\n    Ok(Vec::new())\n  }\n\n  #[writes(\"servers\")]\n  pub fn add_server(&self, caller: Caller, server: Server, note: Option<String>) -> u32 {\n    0\n  }\n\n  fn tally(&self) -> u32 {\n    0\n  }\n}\n",
    &["Fleet"],
  );
  let built = built(&root);
  assert_eq!(built.report.services, vec![("fleet".to_owned(), "src/services.rs".to_owned())]);
  assert!(built.report.verbose().to_string().contains("services  fleet                  rust        src/services.rs"), "{}", built.report);
  let contract = generated(&built, "generated/contracts/rust.json");
  for expected in ["\"fleet\"", "\"list\"", "\"addServer\"", "\"loadAvg\"", "\"ttl\": \"15s\"", "\"scope\": \"shared\"", "\"writes\": ["] {
    assert!(contract.contains(expected), "missing {expected} in {contract}");
  }
  assert!(!contract.contains("tally") && !contract.contains("caller"), "only pub crosses and the caller is the call's: {contract}");
  let declarations = generated(&built, "generated/services.d.ts");
  for expected in ["export interface Server {\n  name: string;\n  loadAvg: number;\n}", "  fleet: {", "    list(args: { section: string; }): Promise<Server[]>;", "    addServer(args: { server: Server; note?: string | null; }): Promise<bigint>;"] {
    assert!(declarations.contains(expected), "missing {expected} in {declarations}");
  }
  let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_record_field_named_by_its_attribute_keeps_that_name_in_the_contract_and_the_types() {
  let root = one_crate("roadmap_app", "#[derive(Record)]\npub struct Feature {\n  pub feature_id: String,\n  #[record(name = \"created_at\")]\n  pub created_at: String,\n}\n\n#[derive(Clone)]\npub struct Roadmap;\n\n#[service]\nimpl Roadmap {\n  pub fn features(&self) -> Vec<Feature> {\n    Vec::new()\n  }\n}\n", &["Roadmap"]);
  let built = built(&root);
  let contract = generated(&built, "generated/contracts/rust.json");
  assert!(contract.contains("\"created_at\"") && contract.contains("\"featureId\""), "{contract}");
  assert!(generated(&built, "generated/services.d.ts").contains("export interface Feature {\n  featureId: string;\n  created_at: string;\n}"), "{}", generated(&built, "generated/services.d.ts"));
  let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_record_option_is_nullable_and_only_an_optional_one_may_be_absent() {
  let root = one_crate("db_app", "#[derive(Record)]\npub struct Product {\n  pub category: Option<String>,\n  #[record(optional)]\n  pub tag: Option<String>,\n}\n\n#[derive(Clone)]\npub struct Db;\n\n#[service]\nimpl Db {\n  pub fn products(&self) -> Vec<Product> {\n    Vec::new()\n  }\n}\n", &["Db"]);
  let declarations = generated(&built(&root), "generated/services.d.ts");
  assert!(declarations.contains("export interface Product {\n  category: string | null;\n  tag?: string | null;\n}"), "{declarations}");
  let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_service_taking_a_vec_of_u8_is_typed_as_taking_a_uint8array() {
  let root = one_crate("vault_app", "#[derive(Record)]\npub struct Blob {\n  pub name: String,\n  pub data: Vec<u8>,\n}\n\n#[derive(Clone)]\npub struct Vault;\n\n#[service]\nimpl Vault {\n  pub fn put(&self, name: String, data: Vec<u8>) -> u64 {\n    0\n  }\n\n  pub fn get(&self, name: String) -> Option<Vec<u8>> {\n    None\n  }\n\n  pub fn blobs(&self) -> Vec<Blob> {\n    Vec::new()\n  }\n}\n", &["Vault"]);
  let built = built(&root);
  let contract: serde_json::Value = serde_json::from_str(&generated(&built, "generated/contracts/rust.json")).unwrap();
  let put = &contract["services"]["vault"]["methods"]["put"];
  assert_eq!(put["params"][1], serde_json::json!({ "name": "data", "type": "bytes" }), "{put}");
  let declarations = generated(&built, "generated/services.d.ts");
  for expected in ["export interface Blob {\n  name: string;\n  data: Uint8Array;\n}", "    put(args: { name: string; data: Uint8Array; }): Promise<bigint>;", "    get(args: { name: string; }): Promise<Uint8Array | null>;", "    blobs(): Promise<Blob[]>;"] {
    assert!(declarations.contains(expected), "missing {expected} in {declarations}");
  }
  let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_enum_record_a_service_names_is_typed_as_a_tagged_union() {
  let root = one_crate("views_app", "#[derive(Record)]\npub enum Layout {\n  Table,\n  Board,\n}\n\n#[derive(Record)]\npub enum Order {\n  Kind,\n  Sorted { is_descending: bool },\n}\n\n#[derive(Clone)]\npub struct Views;\n\n#[service]\nimpl Views {\n  pub fn layout(&self, order: Order) -> Layout {\n    Layout::Table\n  }\n}\n", &["Views"]);
  let declarations = generated(&built(&root), "generated/services.d.ts");
  for expected in ["export type Layout =\n  | { tag: \"table\" }\n  | { tag: \"board\" };", "export type Order =\n  | { tag: \"kind\" }\n  | { tag: \"sorted\"; payload: OrderSorted };", "export interface OrderSorted {\n  isDescending: boolean;\n}", "    layout(args: { order: Order; }): Promise<Layout>;"] {
    assert!(declarations.contains(expected), "missing {expected} in {declarations}");
  }
  let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_enum_record_is_the_union_its_derive_writes() {
  use snapfire_fsr_service::{Field, Type, TypeDef, Variant};
  let root = one_crate("orders_app", "#[derive(Record)]\npub enum Layout {\n  Table,\n  CreatedAt,\n  #[record(name = \"cal\")]\n  Calendar,\n}\n\n#[derive(Record)]\npub enum Order {\n  Kind,\n  Property(u32),\n  Sorted { property: String, is_descending: bool, #[record(optional)] note: Option<Layout> },\n}\n\n#[derive(Clone)]\npub struct Views;\n\n#[service]\nimpl Views {\n  pub fn layouts(&self) -> Vec<Layout> {\n    Vec::new()\n  }\n\n  pub fn order_of(&self, order: Order) -> Order {\n    order\n  }\n}\n", &["Views"]);
  built(&root);
  let contract = snapfire_fsr_cli::linked::fresh(&root.join("app"), &root).expect("a fresh answer").contract;
  assert_eq!(contract.services["views"].methods["layouts"].returns, Type::list(Type::named("Layout")));
  assert_eq!(contract.types["Order"], TypeDef::Union { variants: vec![Variant::unit("kind"), Variant::with("property", Type::U32), Variant::with("sorted", Type::named("OrderSorted"))] });
  assert_eq!(contract.types["OrderSorted"], TypeDef::record(vec![Field::new("property", Type::Str).present(true), Field::new("isDescending", Type::Bool).present(true), Field::new("note", Type::optional(Type::named("Layout")))]));
  assert_eq!(contract.types["Layout"], TypeDef::Union { variants: vec![Variant::unit("table"), Variant::unit("createdAt"), Variant::unit("cal")] });
  let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_raw_identifier_field_is_keyed_without_its_prefix() {
  let root = one_crate("gifts_app", "#[derive(Record)]\npub struct Gift {\n  pub r#type: String,\n}\n\n#[derive(Clone)]\npub struct Gifts;\n\n#[service]\nimpl Gifts {\n  pub fn gift(&self) -> Gift {\n    Gift { r#type: String::new() }\n  }\n}\n", &["Gifts"]);
  let contract = generated(&built(&root), "generated/contracts/rust.json");
  assert!(contract.contains("\"type\"") && !contract.contains("r#type"), "{contract}");
  let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_service_method_naming_a_type_outside_the_value_model_fails_the_build() {
  let root = one_crate("since_app", "#[derive(Clone)]\npub struct Fleet;\n\n#[service]\nimpl Fleet {\n  pub fn since(&self, at: std::time::Instant) -> u32 {\n    0\n  }\n}\n", &["Fleet"]);
  assert!(refused(&root).contains("cargo build exited"), "the crate does not compile, since `Instant` has no ContractType");
  let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_variant_carrying_two_unnamed_values_fails_the_build() {
  let root = one_crate("span_app", "#[derive(Record)]\npub enum Span {\n  Between(u32, u32),\n}\n\n#[derive(Clone)]\npub struct Views;\n\n#[service]\nimpl Views {\n  pub fn span(&self) -> Span {\n    Span::Between(0, 0)\n  }\n}\n", &["Views"]);
  assert!(refused(&root).contains("cargo build exited"), "the derive refuses the variant");
  let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_variant_record_named_like_a_struct_fails_the_build() {
  let root = one_crate("clash_app", "#[derive(Record)]\npub struct OrderSorted {\n  pub at: u32,\n}\n\n#[derive(Record)]\npub enum Order {\n  Sorted { by: String },\n}\n\n#[derive(Clone)]\npub struct Views;\n\n#[service]\nimpl Views {\n  pub fn order(&self, sorted: OrderSorted) -> Order {\n    Order::Sorted { by: String::new() }\n  }\n}\n", &["Views"]);
  let refused = refused(&root);
  assert!(refused.contains("two records are named `OrderSorted`"), "{refused}");
  let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_service_with_no_crate_beside_the_app_is_refused() {
  let root = one_crate("orphan_app", "#[derive(Clone)]\npub struct Fleet;\n\n#[service]\nimpl Fleet {\n  pub fn count(&self) -> u32 {\n    0\n  }\n}\n", &["Fleet"]);
  std::fs::remove_file(root.join("Cargo.toml")).unwrap();
  let refused = build(&root.join("app"), &Options::default()).err().map(|e| e.to_string()).unwrap_or_default();
  assert!(refused.contains("src/services.rs has a `#[service]` and no Cargo.toml beside the app"), "{refused}");
  let _ = std::fs::remove_dir_all(&root);
}
