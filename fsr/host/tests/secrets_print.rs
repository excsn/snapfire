//! A secret's value never prints, wherever the configuration holding it is printed.

use snapfire_fsr_host::Config;

const KEY: &str = "a-session-key-nobody-may-read-0123456789";
const PREVIOUS: &str = "an-older-session-key-nobody-may-read-987";
const CREDENTIAL: &str = "a-client-credential-nobody-may-read-42";

#[test]
fn printing_the_configuration_shows_no_secret_value() {
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-secrets-print-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  std::fs::create_dir_all(dir.join("generated")).unwrap();
  std::fs::write(dir.join("generated/plan.sexp"), "(plan 7)\n").unwrap();
  std::fs::write(
    dir.join("fsr.common.toml"),
    format!("[app]\ndir = \".\"\n\n[session]\nkey = \"{KEY}\"\nprevious_keys = [\"{PREVIOUS}\"]\n\n[secrets.cms]\nvalue = \"{CREDENTIAL}\"\n"),
  )
  .unwrap();
  let config = Config::load(&dir).unwrap();
  std::fs::remove_dir_all(&dir).unwrap();
  let printed = format!("{config:?}");
  for secret in [KEY, PREVIOUS, CREDENTIAL] {
    assert!(!printed.contains(secret), "the printed configuration holds {secret}");
  }
  assert!(printed.contains("Secret(***)"), "{printed}");
}
