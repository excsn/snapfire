//! A build reads every manifest format from the oldest it still reads to its own, so a site published by an older fsr still installs after an upgrade.

use snapfire_fsr_sites::{Manifest, FORMAT, OLDEST_READABLE};

fn manifest_in(format: u32) -> std::path::PathBuf {
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-format-{format}-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  std::fs::create_dir_all(&dir).unwrap();
  let text = format!(r#"{{"format":{format},"name":"billing","version":"1.0.0","at":"/billing","hash":"00","files":[]}}"#);
  std::fs::write(dir.join(snapfire_fsr_sites::artifact::MANIFEST), text).unwrap();
  dir
}

#[test]
fn every_format_from_the_oldest_readable_to_the_newest_is_read() {
  assert!(OLDEST_READABLE <= FORMAT);
  for format in OLDEST_READABLE..=FORMAT {
    let dir = manifest_in(format);
    let read = Manifest::read(&dir);
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(read.is_ok(), "format {format}: {:?}", read.err());
  }
}

#[test]
fn a_format_past_the_newest_is_refused_naming_the_range_this_build_reads() {
  let dir = manifest_in(FORMAT + 1);
  let why = Manifest::read(&dir).err().map(|e| e.to_string()).unwrap_or_default();
  std::fs::remove_dir_all(&dir).unwrap();
  assert!(why.contains(&format!("format {}", FORMAT + 1)) && why.contains(&format!("{OLDEST_READABLE} to {FORMAT}")), "{why}");
}
