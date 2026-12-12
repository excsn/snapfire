//! Looking at the window: a picture of what the page shows, for the application's own tools. A window in this process
//! answers through the capture it registers with [`capture_here`]. Under `fsr dev --desktop` the window is in the dev
//! loop's process, so the host started for it asks on the scripts stream and the window posts the picture back.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use fibre::{mpsc, oneshot};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

/// What the window shows: a PNG of the page at the window's size, the size in points and what the asked script
/// answered in the page, empty without one.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
  pub picture: Vec<u8>,
  pub width: f64,
  pub height: f64,
  pub page: String,
}

/// What a capture hands its answer to, once.
pub type Reply = Box<dyn FnOnce(Result<Look, String>) + Send>;

type Capture = Arc<dyn Fn(Option<String>, Reply) + Send + Sync>;

/// How long a look waits for the window.
const WAIT: Duration = Duration::from_secs(10);

/// The line on the scripts stream that asks the window for a look, followed by its JSON. The window takes it before
/// anything reaches the page.
pub(crate) const LOOK_LINE: &str = "\u{1}look ";

/// Where the window posts the picture it took for the host that asked.
pub(crate) const LOOKED: &str = "/__fsr/window/looked";

/// The capture of the window open in this process.
static HERE: Mutex<Option<(u64, Capture)>> = Mutex::new(None);
static CAPTURES: AtomicU64 = AtomicU64::new(1);

/// The host started for a window in another process, once that window has asked for anything.
static THERE: Mutex<Option<There>> = Mutex::new(None);

struct There {
  sink: Arc<Mutex<mpsc::UnboundedSyncSender<String>>>,
  waiting: Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Look, String>>>>>,
}

static ASKED: AtomicU64 = AtomicU64::new(1);

/// Keeps a capture registered until dropped, as long as the window it takes is open.
#[must_use = "the capture is let go when this is dropped"]
pub struct Captured(u64);

impl Drop for Captured {
  fn drop(&mut self) {
    let mut here = HERE.lock();
    if here.as_ref().is_some_and(|(held, _)| *held == self.0) {
      *here = None;
    }
  }
}

/// Registers how the window in this process is pictured: `capture` takes the page's script, when one is asked, and
/// hands its answer to the reply once. It is called on whatever thread asks, so it passes the work to the window's
/// own thread.
pub fn capture_here(capture: impl Fn(Option<String>, Reply) + Send + Sync + 'static) -> Captured {
  let number = CAPTURES.fetch_add(1, Ordering::Relaxed);
  *HERE.lock() = Some((number, Arc::new(capture)));
  Captured(number)
}

/// A picture of the window, with what `script` answers in its page. A host started for a window in another process
/// asks that window. Otherwise the window open in this process answers. Waits up to ten seconds. Never call it on the
/// window's own thread, which has to be free to take the picture.
pub async fn look(script: Option<&str>) -> Result<Look, String> {
  let (answered, mut answer) = oneshot::oneshot::<Result<Look, String>>();
  ask(script.map(str::to_owned), answered)?;
  match tokio::time::timeout(WAIT, answer.recv()).await {
    Ok(Ok(looked)) => looked,
    Ok(Err(_)) => Err("the window closed before it answered".into()),
    Err(_) => Err(format!("the window did not answer in {} seconds", WAIT.as_secs())),
  }
}

fn ask(script: Option<String>, answered: oneshot::Sender<Result<Look, String>>) -> Result<(), String> {
  if let Some(there) = THERE.lock().as_ref() {
    let id = ASKED.fetch_add(1, Ordering::Relaxed);
    there.waiting.lock().insert(id, answered);
    let line = format!("{LOOK_LINE}{}", serde_json::json!({ "id": id, "script": script }));
    if there.sink.lock().send(line).is_err() {
      there.waiting.lock().remove(&id);
      return Err("the window this host was started for is not reading".into());
    }
    return Ok(());
  }
  let capture = HERE.lock().as_ref().map(|(_, capture)| capture.clone()).ok_or_else(|| "no window is open to look at: the application runs without one, such as for MCP, the command line or a browser".to_owned())?;
  capture(script, Box::new(move |looked| drop(answered.send(looked))));
  Ok(())
}

/// A look asked on the scripts stream.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Asked {
  pub(crate) id: u64,
  pub(crate) script: Option<String>,
}

/// The head of the picture a window posts back, before the PNG.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Answered {
  pub(crate) id: u64,
  #[serde(default)]
  pub(crate) width: f64,
  #[serde(default)]
  pub(crate) height: f64,
  #[serde(default)]
  pub(crate) page: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub(crate) error: Option<String>,
}

/// Marks this process's host as the one that asks a window in another process, over `sink`.
pub(crate) fn attended_over(sink: Arc<Mutex<mpsc::UnboundedSyncSender<String>>>) {
  *THERE.lock() = Some(There { sink, waiting: Arc::default() });
}

/// Hands what a window posted back to the look that asked for it.
pub(crate) fn looked(packed: &[u8]) -> bool {
  let Some((head, picture)) = super::relay::unpack(packed) else { return false };
  let Ok(head) = serde_json::from_value::<Answered>(head) else { return false };
  let Some(answered) = THERE.lock().as_ref().and_then(|there| there.waiting.lock().remove(&head.id)) else { return false };
  let looked = match head.error {
    Some(why) => Err(why),
    None => Ok(Look { picture: picture.to_vec(), width: head.width, height: head.height, page: head.page }),
  };
  drop(answered.send(looked));
  true
}

/// What the window in this process does with a look asked on the scripts stream: takes the picture and hands the head
/// and the PNG to `post`.
pub(crate) fn answer_here(asked: &str, post: impl FnOnce(Vec<u8>) + Send + 'static) {
  let Ok(asked) = serde_json::from_str::<Asked>(asked) else { return };
  let id = asked.id;
  let packed = move |head: Answered, picture: &[u8]| super::relay::pack(&serde_json::to_value(head).unwrap_or_default(), picture);
  let Some(capture) = HERE.lock().as_ref().map(|(_, capture)| capture.clone()) else {
    post(packed(Answered { id, error: Some("the window is not open".into()), ..Answered::default() }, &[]));
    return;
  };
  capture(
    asked.script,
    Box::new(move |looked| {
      post(match looked {
        Ok(look) => packed(Answered { id, width: look.width, height: look.height, page: look.page, error: None }, &look.picture),
        Err(why) => packed(Answered { id, error: Some(why), ..Answered::default() }, &[]),
      })
    }),
  );
}
