//! The paths a native method is called with: which of its arguments hold them and what hears them before the method
//! runs. One test, since what hears them is the process's own.

use std::path::PathBuf;
use std::sync::Arc;

use futures::executor::block_on;
use parking_lot::Mutex;
use snapfire_fsr_core::{Value, ValueMap};
use snapfire_fsr_macros::native;
use snapfire_fsr_runtime::{Native, NativeHandle, Natives, before_paths};

#[derive(Clone, Default)]
struct Sheets {
  log: Arc<Mutex<Vec<String>>>,
}

#[native]
impl Sheets {
  pub fn count(&self, of: String) -> u64 {
    of.len() as u64
  }

  pub async fn export(&self, file: PathBuf, to: Option<PathBuf>, scale: f64, beside: Vec<PathBuf>) -> String {
    self.log.lock().push(format!("exported {} at {scale} with {} beside", file.display(), beside.len()));
    to.map_or_else(|| "nowhere".to_owned(), |to| to.display().to_string())
  }

  pub async fn name_of(&self, title: String) -> String {
    self.log.lock().push(format!("named {title}"));
    title
  }
}

fn args(pairs: &[(&str, Value)]) -> ValueMap {
  pairs.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect()
}

fn list(items: &[&str]) -> Value {
  Value::Seq(items.iter().map(|item| Value::from(*item)).collect())
}

#[test]
fn a_method_called_with_paths_is_heard_before_it_runs() {
  let sheets = Sheets::default();
  assert_eq!(sheets.paths("export"), ["file", "to", "beside"], "an argument typed PathBuf, alone or in an Option or a Vec, holds paths");
  assert!(sheets.paths("count").is_empty() && sheets.paths("nameOf").is_empty() && sheets.paths("missing").is_empty());

  let log = sheets.log.clone();
  let heard = log.clone();
  before_paths(move |paths| {
    let heard = heard.clone();
    Box::pin(async move {
      heard.lock().push(format!("heard {}", paths.iter().map(|path| path.display().to_string()).collect::<Vec<_>>().join(" ")));
    })
  });
  let mut natives = Natives::new();
  natives.register("sheets", Arc::new(sheets));
  let handle = NativeHandle::new(Arc::new(natives));

  let beside = list(&["/art/a.png", "/art/b.png"]);
  let exported = block_on(handle.call("sheets", "export", args(&[("file", Value::from("/art/hero.sprix")), ("to", Value::from("/out/hero.png")), ("scale", Value::F64(2.0)), ("beside", beside)]))).unwrap();
  assert_eq!(exported, Value::from("/out/hero.png"));
  assert_eq!(*log.lock(), ["heard /art/hero.sprix /out/hero.png /art/a.png /art/b.png", "exported /art/hero.sprix at 2 with 2 beside"]);

  log.lock().clear();
  block_on(handle.call("sheets", "export", args(&[("file", Value::from("/art/hero.sprix")), ("to", Value::Null), ("scale", Value::F64(1.0)), ("beside", list(&[]))]))).unwrap();
  assert_eq!(log.lock()[0], "heard /art/hero.sprix", "an optional path left out is not heard");

  log.lock().clear();
  block_on(handle.call("sheets", "nameOf", args(&[("title", Value::from("/art/hero.sprix"))]))).unwrap();
  assert_eq!(*log.lock(), ["named /art/hero.sprix"], "a method with no path argument is not heard, whatever its text looks like");
}
