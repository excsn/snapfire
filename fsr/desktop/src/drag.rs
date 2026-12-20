//! Files dragged onto the window from the system: Finder, the desktop or
//! another application. A page that calls `onFileDrag` gets each step of the
//! drag from the window itself. The webview's own drag and drop never sees it.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use wry::DragDropEvent;

/// A step of a file drag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FileDragKind {
  Enter,
  Over,
  Drop,
  Leave,
}

impl FileDragKind {
  fn name(self) -> &'static str {
    match self {
      FileDragKind::Enter => "enter",
      FileDragKind::Over => "over",
      FileDragKind::Drop => "drop",
      FileDragKind::Leave => "leave",
    }
  }
}

/// One step of a file drag as the page gets it. `x` and `y` are in CSS pixels from the page's top left corner, 0 on `Leave`.
/// `paths` is the dragged files on `Enter` and `Drop`, empty otherwise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDrag {
  pub kind: FileDragKind,
  pub x: i32,
  pub y: i32,
  pub paths: Vec<PathBuf>,
}

/// Whether the page listens for file drags and whether the drag going on now carries files.
#[derive(Debug, Default)]
pub struct FileDrags {
  watched: AtomicBool,
  carrying: AtomicBool,
}

impl FileDrags {
  /// The page listens from now on.
  pub fn watch(&self) {
    self.watched.store(true, Ordering::SeqCst);
  }

  /// The step to hand the page, or `None` to leave the event to the webview. A drag is the page's when it listens and the drag
  /// enters carrying files. A drag with no files, such as an element dragged inside the page, stays with the webview.
  pub fn take(&self, event: DragDropEvent) -> Option<FileDrag> {
    match event {
      DragDropEvent::Enter { paths, position: (x, y) } => {
        let ours = self.watched.load(Ordering::SeqCst) && !paths.is_empty();
        self.carrying.store(ours, Ordering::SeqCst);
        ours.then_some(FileDrag { kind: FileDragKind::Enter, x, y, paths })
      }
      DragDropEvent::Over { position: (x, y) } => self.carrying.load(Ordering::SeqCst).then_some(FileDrag { kind: FileDragKind::Over, x, y, paths: Vec::new() }),
      DragDropEvent::Drop { paths, position: (x, y) } => self.carrying.swap(false, Ordering::SeqCst).then_some(FileDrag { kind: FileDragKind::Drop, x, y, paths }),
      DragDropEvent::Leave => self.carrying.swap(false, Ordering::SeqCst).then_some(FileDrag { kind: FileDragKind::Leave, x: 0, y: 0, paths: Vec::new() }),
      _ => None,
    }
  }
}

/// The script that hands `drag` to the page's `onFileDrag` listeners.
pub fn file_drag_script(drag: &FileDrag) -> String {
  let paths: Vec<String> = drag.paths.iter().map(|path| path.display().to_string()).collect();
  let value = serde_json::json!({ "kind": drag.kind.name(), "paths": paths, "x": drag.x, "y": drag.y });
  let value = serde_json::to_string(&value).unwrap_or_else(|_| "null".to_owned()).replace('<', "\\u003c");
  format!("window.__sfDesktop&&window.__sfDesktop.fileDrag({value})")
}
