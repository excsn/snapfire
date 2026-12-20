//! Files dragged in from the system reach a page that listens as native drag events, never through the webview's own drag and drop.

use std::path::PathBuf;

use snapfire_fsr_desktop::{BRIDGE_SCRIPT, FileDragKind, FileDrags, Method, bridge_call, file_drag_script};
use wry::DragDropEvent;

fn enter(paths: &[&str], x: i32, y: i32) -> DragDropEvent {
  DragDropEvent::Enter { paths: paths.iter().map(PathBuf::from).collect(), position: (x, y) }
}

#[test]
fn a_page_that_does_not_listen_keeps_the_webviews_own_drag_and_drop() {
  let drags = FileDrags::default();
  assert!(drags.take(enter(&["/a.wav"], 10, 20)).is_none());
  assert!(drags.take(DragDropEvent::Over { position: (11, 21) }).is_none());
  assert!(drags.take(DragDropEvent::Drop { paths: vec![PathBuf::from("/a.wav")], position: (11, 21) }).is_none());
  assert!(drags.take(DragDropEvent::Leave).is_none());
}

#[test]
fn a_listening_page_gets_every_step_of_a_file_drag_with_its_position_and_paths() {
  let drags = FileDrags::default();
  drags.watch();
  let entered = drags.take(enter(&["/a.wav", "/b c.sfs"], 10, 20)).unwrap();
  assert_eq!((entered.kind, entered.x, entered.y), (FileDragKind::Enter, 10, 20));
  assert_eq!(entered.paths, [PathBuf::from("/a.wav"), PathBuf::from("/b c.sfs")]);
  let over = drags.take(DragDropEvent::Over { position: (30, 40) }).unwrap();
  assert_eq!((over.kind, over.x, over.y), (FileDragKind::Over, 30, 40));
  let dropped = drags.take(DragDropEvent::Drop { paths: vec![PathBuf::from("/a.wav")], position: (31, 41) }).unwrap();
  assert_eq!((dropped.kind, dropped.x, dropped.y), (FileDragKind::Drop, 31, 41));
  assert_eq!(dropped.paths, [PathBuf::from("/a.wav")]);
  assert!(drags.take(DragDropEvent::Over { position: (1, 1) }).is_none(), "a drag is over once it drops");
}

#[test]
fn a_drag_that_leaves_is_handed_over_and_ends() {
  let drags = FileDrags::default();
  drags.watch();
  drags.take(enter(&["/a.wav"], 1, 2)).unwrap();
  assert_eq!(drags.take(DragDropEvent::Leave).unwrap().kind, FileDragKind::Leave);
  assert!(drags.take(DragDropEvent::Leave).is_none());
  assert_eq!(drags.take(enter(&["/a.wav"], 3, 4)).unwrap().kind, FileDragKind::Enter, "a later drag is taken again");
}

#[test]
fn a_drag_with_no_files_stays_with_the_webview() {
  let drags = FileDrags::default();
  drags.watch();
  assert!(drags.take(enter(&[], 5, 6)).is_none());
  assert!(drags.take(DragDropEvent::Over { position: (7, 8) }).is_none());
  assert!(drags.take(DragDropEvent::Drop { paths: Vec::new(), position: (7, 8) }).is_none());
}

#[test]
fn the_page_hears_a_drag_through_the_bridge() {
  let drags = FileDrags::default();
  drags.watch();
  let dropped = drags.take(DragDropEvent::Enter { paths: vec![PathBuf::from("/x/<a>.wav")], position: (3, 4) }).unwrap();
  assert_eq!(file_drag_script(&dropped), r#"window.__sfDesktop&&window.__sfDesktop.fileDrag({"kind":"enter","paths":["/x/\u003ca>.wav"],"x":3,"y":4})"#);
  assert!(BRIDGE_SCRIPT.contains("onFileDrag(listener)") && BRIDGE_SCRIPT.contains("fileDrag(drag)") && BRIDGE_SCRIPT.contains("\"watchFileDrags\""), "{BRIDGE_SCRIPT}");
  assert_eq!(bridge_call(r#"{"id":3,"method":"watchFileDrags","args":{}}"#).unwrap().method, Method::WatchFileDrags);
}
