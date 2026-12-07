//! A backend that pushes: a word a second to everyone on the socket topic `ticker` and the live topic `clock` every fifth word.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, Instant};

use snapfire_fsr_core::Value;
use snapfire_fsr_host::Host;
use snapfire_fsr_host::socket::{On, Reply, Row, Who};

pub const TOPIC: &str = "ticker";
pub const CLOCK: &str = "clock";

const WORDS: [&str; 12] = ["a", "page", "in", "a", "desktop", "window", "hears", "its", "backend", "without", "asking", "again"];

pub struct Ticker {
  count: AtomicI64,
  pushed: parking_lot::Mutex<Instant>,
  verbose: bool,
}

impl Ticker {
  pub fn new(verbose: bool) -> Self {
    Self { count: AtomicI64::new(0), pushed: parking_lot::Mutex::new(Instant::now()), verbose }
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
      On::Said(row) if row.key == "reset" => {
        self.count.store(0, Ordering::SeqCst);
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
