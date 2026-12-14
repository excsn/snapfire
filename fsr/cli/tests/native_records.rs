use std::path::PathBuf;

use snapfire_fsr_cli::native;


fn src(name: &str, files: &[(&str, &str)]) -> PathBuf {
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-native-records-{name}-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  std::fs::create_dir_all(&dir).unwrap();
  for (file, text) in files {
    std::fs::write(dir.join(file), text).unwrap();
  }
  dir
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
fn a_native_module_declares_a_vec_of_u8_as_a_uint8array() {
  let dir = src(
    "bytes",
    &[("vault.rs", "pub struct Blob {\n  pub data: Vec<u8>,\n  pub parts: Vec<Vec<u8>>,\n  pub sizes: Vec<u16>,\n}\n\npub struct Vault;\n\n#[native]\nimpl Vault {\n  pub fn put(&self, data: Vec<u8>, thumb: Option<Vec<u8>>) -> Blob {\n    todo!()\n  }\n\n  pub async fn get(&self, name: &str) -> Result<Vec<u8>, ServiceError> {\n    todo!()\n  }\n}\n")],
  );
  let declarations = native::declarations(&native::read(&dir).unwrap());
  assert!(declarations.contains("export interface Blob {\n  data: Uint8Array;\n  parts: Uint8Array[];\n  sizes: number[];\n}\n"), "{declarations}");
  assert!(declarations.contains("    put(input: { data: Uint8Array; thumb: Uint8Array | null }): Blob;"), "{declarations}");
  assert!(declarations.contains("    get(input: { name: string }): Promise<Uint8Array>;"), "{declarations}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_native_module_declares_a_vec_of_options_as_an_array_of_nullable_items() {
  let dir = src("nullable", &[("notes.rs", "pub struct Notes;\n\n#[native]\nimpl Notes {\n  pub fn all(&self) -> Vec<Option<String>> {\n    todo!()\n  }\n}\n")]);
  let declarations = native::declarations(&native::read(&dir).unwrap());
  assert!(declarations.contains("    all(): (string | null)[];"), "{declarations}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_native_module_takes_the_name_its_attribute_gives() {
  let dir = src("named", &[("catalog.rs", "pub struct SizeCatalog;\n\n#[native(name = \"catalog\")]\nimpl SizeCatalog {\n  /// Lists the sizes.\n  #[tool(read_only)]\n  pub async fn list(&self) -> String {\n    todo!()\n  }\n}\n\npub struct WordList;\n\n#[native]\nimpl WordList {\n  pub fn count(&self) -> f64 {\n    todo!()\n  }\n}\n")]);
  let found = native::read(&dir).unwrap();
  let declarations = native::declarations(&found);
  assert!(declarations.contains("  catalog: {\n    list(): Promise<string>;\n  };\n"), "{declarations}");
  assert!(declarations.contains("  word_list: {\n"), "{declarations}");
  assert!(!declarations.contains("size_catalog"), "{declarations}");
  let tools = native::tools_file(&found);
  assert!(tools.contains("\"name\": \"catalog_list\"") && tools.contains("\"module\": \"catalog\""), "{tools}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_native_method_named_then_is_refused() {
  let dir = src("then", &[("later.rs", "pub struct Later;\n\n#[native]\nimpl Later {\n  pub async fn then(&self) -> String {\n    todo!()\n  }\n}\n")]);
  let why = native::read(&dir).err().map(|e| e.to_string()).unwrap_or_default();
  std::fs::remove_dir_all(&dir).unwrap();
  assert!(why.contains("later.rs") && why.contains("`then`"), "{why}");
}
