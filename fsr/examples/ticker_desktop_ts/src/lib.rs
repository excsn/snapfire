//! A backend that pushes: a word a second to everyone on the socket topic `ticker` and the live topic `clock` every fifth word. It also answers one question slowly, which the page shows behind a loading boundary.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, Instant};

use snapfire_fsr_core::{Value, ValueMap};
use snapfire_fsr_host::Host;
use snapfire_fsr_host::socket::{On, Reply, Row, Who};
use snapfire_fsr_macros::{Record, native, tool};
use snapfire_fsr_service::{LocalTransport, Transport};

pub const TOPIC: &str = "ticker";
pub const CLOCK: &str = "clock";

/// How long the backend takes to say how many words it has pushed.
pub const COUNTING: Duration = Duration::from_secs(3);

const WORDS: [&str; 12] = ["a", "page", "in", "a", "desktop", "window", "hears", "its", "backend", "without", "asking", "again"];

pub struct Ticker {
  count: AtomicI64,
  pushed: parking_lot::Mutex<Instant>,
  counted: parking_lot::Mutex<Instant>,
  verbose: bool,
}

impl Ticker {
  pub fn new(verbose: bool) -> Self {
    Self { count: AtomicI64::new(0), pushed: parking_lot::Mutex::new(Instant::now()), counted: parking_lot::Mutex::new(Instant::now()), verbose }
  }

  /// The rows of the next word.
  pub fn next(&self) -> [Row; 2] {
    let count = self.count.fetch_add(1, Ordering::SeqCst) + 1;
    *self.pushed.lock() = Instant::now();
    let word = WORDS[(count as usize - 1) % WORDS.len()];
    [Row::new("word", Value::str(format!("{count}. {word}"))), Row::new("count", Value::Int(count.into()))]
  }

  pub fn count(&self) -> i64 {
    self.count.load(Ordering::SeqCst)
  }

  /// Starts the count over: the next word pushed is word 1.
  pub fn start_over(&self) {
    self.count.store(0, Ordering::SeqCst);
  }

  /// What the application makes of a page on the topic: one that joins is told the count, `seen` says which word a page has shown and `reset` starts the count over for everyone.
  pub fn on(&self, who: &Who, on: On) -> Reply {
    match on {
      On::Joined => Reply::sender([Row::new("count", Value::Int(self.count().into()))]),
      On::Said(row) if row.key == "seen" => {
        if self.verbose {
          eprintln!("ticker: connection {} showed word {:?} {} ms after it was pushed", who.connection, row.value, self.pushed.lock().elapsed().as_millis());
        }
        Reply::sender([Row::new("seen", row.value)])
      }
      On::Said(row) if row.key == "tally" => {
        if self.verbose {
          eprintln!("ticker: connection {} showed the tally {} ms after the backend counted it", who.connection, self.counted.lock().elapsed().as_millis());
        }
        Reply::default()
      }
      On::Said(row) if row.key == "reset" => {
        self.start_over();
        Reply::everyone([Row::new("count", Value::Int(0))])
      }
      _ => Reply::default(),
    }
  }

  /// Pushes a word a second for as long as the process runs.
  pub async fn run(self: Arc<Self>, host: Arc<Host>) {
    let mut every = tokio::time::interval(Duration::from_secs(1));
    loop {
      every.tick().await;
      host.sockets().push(TOPIC, self.next());
      if self.count() % 5 == 0 {
        host.publish(CLOCK);
      }
    }
  }
}


/// The service the page's slow panel asks: how many words were pushed, answered after `pause`.
pub fn almanac(ticker: Arc<Ticker>, pause: Duration) -> Arc<dyn Transport> {
  Arc::new(LocalTransport::new().method("almanac.getTally", move |_| {
    let ticker = ticker.clone();
    async move {
      tokio::time::sleep(pause).await;
      *ticker.counted.lock() = Instant::now();
      let mut tally = ValueMap::default();
      tally.insert("words".to_owned(), Value::Int(ticker.count().into()));
      tally.insert("seconds".to_owned(), Value::Int(pause.as_secs().into()));
      Ok(Value::Map(tally))
    }
  }))
}

/// How many words the ticker has pushed since it started or was last started over.
#[derive(Record)]
pub struct Words {
  pub words: i64,
}

/// A picture of the window, written as a PNG.
#[derive(Record)]
pub struct Looked {
  /// Where the PNG was written.
  pub path: String,
  /// The window's size in points.
  pub width: f64,
  pub height: f64,
  /// The page's title as the window shows it.
  pub title: String,
  /// Why there is no picture, empty when there is one.
  pub error: String,
}

/// The count written as a file.
#[derive(Record)]
pub struct Saved {
  /// Where the file was written, empty when it was not.
  pub path: String,
  pub words: i64,
  /// Why nothing was written, empty when it was.
  pub error: String,
}

/// What an AI client, a script, AppleScript, Shortcuts or the command line can call, beside the page.
#[derive(Clone)]
pub struct Tools {
  ticker: Arc<Ticker>,
}

impl Tools {
  pub fn new(ticker: Arc<Ticker>) -> Self {
    Self { ticker }
  }
}

#[native(name = "ticker")]
impl Tools {
  /// How many words the ticker has pushed since it started or was last started over. Changes nothing.
  #[tool(read_only)]
  pub async fn pushed(&self) -> Words {
    Words { words: self.ticker.count() }
  }

  /// Starts the count over for every page: the next word pushed is word 1.
  #[tool(destructive)]
  pub async fn start_over(&self) -> Words {
    self.ticker.start_over();
    Words { words: 0 }
  }

  /// Writes how many words the ticker has pushed as a line of text at `path`, replacing a file that is there. In the
  /// App Sandbox the person is asked for the folder first when the app cannot reach it.
  #[tool]
  pub async fn save(&self, path: std::path::PathBuf) -> Saved {
    let words = self.ticker.count();
    match std::fs::write(&path, format!("{words} words pushed\n")) {
      Ok(()) => Saved { path: path.to_string_lossy().into_owned(), words, error: String::new() },
      Err(why) => Saved { path: String::new(), words, error: format!("{}: {why}", path.display()) },
    }
  }

  /// A picture of the Ticker window as it shows now, written as a PNG in the system's temporary folder, with the
  /// window's size and the page's title. Fails when the app runs without a window, such as for a browser or the
  /// command line.
  #[tool(read_only)]
  pub async fn look(&self) -> Looked {
    let failed = |error: String| Looked { path: String::new(), width: 0.0, height: 0.0, title: String::new(), error };
    let look = match snapfire_fsr_host::window::look(Some("document.title")).await {
      Ok(look) => look,
      Err(why) => return failed(why),
    };
    let path = std::env::temp_dir().join("ticker-look.png");
    match std::fs::write(&path, &look.picture) {
      Ok(()) => Looked { path: path.to_string_lossy().into_owned(), width: look.width, height: look.height, title: look.page, error: String::new() },
      Err(why) => failed(format!("{}: {why}", path.display())),
    }
  }
}
