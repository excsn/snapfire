use std::path::PathBuf;

use snapfire_fsr_cli::native;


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
fn a_native_module_declares_an_enum_it_names_as_a_tagged_union() {
  let dir = src("native", &[("clock.rs", "pub enum Phase {\n  Day,\n  Night(u32),\n  Dusk { minutes: u32 },\n}\n\npub struct Clock;\n\n#[native]\nimpl Clock {\n  pub fn phase(&self) -> Phase {\n    todo!()\n  }\n}\n")]);
  let declarations = native::declarations(&native::read(&dir).unwrap());
  assert!(declarations.contains("export type Phase =\n  | { tag: \"day\" }\n  | { tag: \"night\"; payload: number }\n  | { tag: \"dusk\"; payload: PhaseDusk };\n"), "{declarations}");
  assert!(declarations.contains("export interface PhaseDusk {\n  minutes: number;\n}\n"), "{declarations}");
  assert!(declarations.contains("export type PhaseTag = Phase[\"tag\"];\n"), "{declarations}");
  assert!(declarations.contains("    phase(): Phase;"), "{declarations}");
  std::fs::remove_dir_all(&dir).unwrap();
}

