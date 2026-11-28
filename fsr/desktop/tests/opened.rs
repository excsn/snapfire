//! The files the system opens with the application reach the page through the bridge.

use std::path::PathBuf;

use snapfire_fsr_desktop::{BRIDGE_SCRIPT, Method, OPENED_SCRIPT, Opened, bridge_call, launch_files, settle_script};

fn scratch(name: &str) -> PathBuf {
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-opened-{name}-{}-{nanos}", std::process::id()));
  std::fs::create_dir_all(&dir).unwrap();
  dir
}

#[test]
fn opened_files_wait_until_the_page_takes_them_once_in_the_order_they_came() {
  let mut opened = Opened::default();
  assert!(!opened.push(Vec::<PathBuf>::new()), "nothing new, nothing to tell the page");
  assert!(opened.push([PathBuf::from("/a b.md"), PathBuf::from("/c.png")]));
  assert!(opened.push([PathBuf::from("/a b.md")]), "a file opened again is opened again");
  assert_eq!(opened.take(), ["/a b.md", "/c.png", "/a b.md"]);
  assert!(opened.take().is_empty(), "a file is handed over once");
}

#[test]
fn the_page_takes_opened_files_as_a_list_of_paths() {
  let call = bridge_call(r#"{"id":12,"method":"takeOpenedFiles","args":{}}"#).unwrap();
  assert_eq!(call.method, Method::TakeOpenedFiles);
  let mut opened = Opened::default();
  opened.push([PathBuf::from("/notes/a <b>.md")]);
  let taken = serde_json::Value::from(opened.take());
  assert_eq!(settle_script(12, &Ok(taken)), r#"window.__sfDesktop.settle(12,true,["/notes/a \u003cb>.md"])"#);
}

#[test]
fn the_bridge_hands_opened_files_to_every_page_listener_and_asks_again_when_more_arrive() {
  assert!(BRIDGE_SCRIPT.contains("onOpenFiles(listener)") && BRIDGE_SCRIPT.contains("\"takeOpenedFiles\""), "{BRIDGE_SCRIPT}");
  assert!(BRIDGE_SCRIPT.contains("opened(){"), "{BRIDGE_SCRIPT}");
  assert_eq!(OPENED_SCRIPT, "window.__sfDesktop&&window.__sfDesktop.opened()");
}

#[test]
fn a_launch_opens_the_files_its_arguments_name_and_skips_flags_and_missing_paths() {
  let dir = scratch("launch");
  let note = dir.join("note.md");
  std::fs::write(&note, "# note").unwrap();
  let args = ["-psn_0_12345".into(), note.clone().into_os_string(), dir.join("missing.md").into_os_string(), "--verbose".into()];
  assert_eq!(launch_files(args), [note.canonicalize().unwrap()]);
  std::fs::remove_dir_all(&dir).unwrap();
}
