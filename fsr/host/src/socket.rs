//! `[ws]`: `/_sf/socket`, the direction `/_sf/live` does not go. A page opens
//! one per topic, sends into it and what the application makes of what it
//! sent is broadcast to everyone else on that topic as store rows. Behind the
//! `ws` feature.

#![cfg(feature = "ws")]

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use futures_util::{SinkExt, StreamExt};
use snapfire_fsr_core::Value;
use snapfire_fsr_runtime::{Identity, SessionCell};
use fibre::mpsc;
use tokio_tungstenite::tungstenite::Message;

/// One store row on the wire: the key an island reads and the value it takes.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Row {
  pub key: String,
  pub value: Value,
}

impl Row {
  pub fn new(key: impl Into<String>, value: Value) -> Self {
    Self { key: key.into(), value }
  }
}

/// What happened on a topic, for the application to answer. `Joined` and
/// `Left` are how presence is written without the framework deciding what
/// presence means; `Said` is one row a page sent.
#[derive(Debug, Clone)]
pub enum On {
  Joined,
  Said(Row),
  Left,
}

/// Who it happened to. The session is the one the socket's cookie named when
/// it opened, read as it was then.
#[non_exhaustive]
pub struct Who {
  pub topic: String,
  pub session: SessionCell,
  pub identity: Option<Identity>,
  /// This connection, distinct from every other on the same topic, which is
  /// what tells two windows of one session apart.
  pub connection: u64,
}

/// The rows to send back and to whom. `Everyone` includes the sender, which
/// is what a transcript wants; `Others` is what a typing indicator wants.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct Reply {
  pub everyone: Vec<Row>,
  pub others: Vec<Row>,
  pub sender: Vec<Row>,
}

impl Reply {
  pub fn everyone(rows: impl IntoIterator<Item = Row>) -> Self {
    Self {
      everyone: rows.into_iter().collect(),
      ..Self::default()
    }
  }

  pub fn others(rows: impl IntoIterator<Item = Row>) -> Self {
    Self {
      others: rows.into_iter().collect(),
      ..Self::default()
    }
  }

  pub fn sender(rows: impl IntoIterator<Item = Row>) -> Self {
    Self {
      sender: rows.into_iter().collect(),
      ..Self::default()
    }
  }
}

/// What an application makes of what a page sent. Returning `Reply::default()`
/// drops it, which is what an unrecognised key deserves.
pub type SocketHandler = Arc<dyn Fn(&Who, On) -> Reply + Send + Sync>;

/// Rows on their way to one or more connections. The first connection task
/// to write them encodes them and every other one reuses the bytes, so a send
/// to a whole topic is encoded once and the encoding never runs on the
/// caller, which may be an application's single controller task.
pub(crate) struct Frame {
  rows: Vec<Row>,
  text: std::sync::OnceLock<tokio_tungstenite::tungstenite::Utf8Bytes>,
}

impl Frame {
  fn new(rows: Vec<Row>) -> Arc<Self> {
    Arc::new(Self { rows, text: std::sync::OnceLock::new() })
  }

  pub(crate) fn text(&self) -> tokio_tungstenite::tungstenite::Utf8Bytes {
    self.text.get_or_init(|| encode(&self.rows).into()).clone()
  }
}

/// A socket the host accepted for a binding that does its own upgrade, which is what such a binding serves once it has.
pub(crate) struct Accepted {
  pub(crate) who: Who,
  pub(crate) sockets: Arc<Sockets>,
  pub(crate) handler: SocketHandler,
}

/// A socket the host serves over something other than a WebSocket, such as a desktop window's bridge. It is in the registry with every other socket on its topic: the application hears it join, say and leave and what is pushed to the topic reaches it. Dropping it leaves the topic.
pub struct Pipe {
  who: Who,
  sockets: Arc<Sockets>,
  handler: SocketHandler,
  inbox: mpsc::UnboundedAsyncReceiver<Arc<Frame>>,
}

impl Pipe {
  pub(crate) fn open(accepted: Accepted) -> Self {
    let Accepted { who, sockets, handler } = accepted;
    let (connection, inbox) = sockets.join(&who.topic);
    let who = Who { connection, ..who };
    sockets.deliver(&who.topic, &handler(&who, On::Joined), connection);
    Self { who, sockets, handler, inbox }
  }

  /// This connection, as `Who::connection` names it.
  pub fn connection(&self) -> u64 {
    self.who.connection
  }

  pub fn topic(&self) -> &str {
    &self.who.topic
  }

  pub(crate) async fn frame(&mut self) -> Option<Arc<Frame>> {
    self.inbox.recv().await.ok()
  }

  /// The next frame for the page, as the text a WebSocket would carry.
  pub async fn next(&mut self) -> Option<String> {
    self.frame().await.map(|frame| frame.text().to_string())
  }

  /// A frame already waiting, without waiting for one.
  pub fn ready(&mut self) -> Option<String> {
    self.inbox.try_recv().ok().map(|frame| frame.text().to_string())
  }

  /// One text frame the page sent. Text that is not a row is dropped.
  pub fn said(&self, text: &str) {
    if let Some(row) = decode(text) {
      self.sockets.deliver(&self.who.topic, &(self.handler)(&self.who, On::Said(row)), self.who.connection);
    }
  }
}

impl Drop for Pipe {
  fn drop(&mut self) {
    self.sockets.leave(&self.who.topic, self.who.connection);
    self.sockets.deliver(&self.who.topic, &(self.handler)(&self.who, On::Left), self.who.connection);
  }
}

/// In a request's extensions from a binding with its own upgrade, where the host leaves what it accepted.
#[derive(Clone, Default)]
pub(crate) struct BindingUpgrade(pub(crate) Arc<parking_lot::Mutex<Option<Accepted>>>);

/// Every open socket, by topic. A connection is dropped from its topic when
/// its writer half goes, which happens when the browser closes the socket or
/// the connection breaks.
#[derive(Default)]
pub struct Sockets {
  open: parking_lot::Mutex<HashMap<String, Vec<(u64, mpsc::UnboundedSyncSender<Arc<Frame>>)>>>,
  next: AtomicU64,
}

impl Sockets {
  pub fn new() -> Self {
    Self::default()
  }

  /// Frames go out from `send` (synchronous) and are read by `serve` (not),
  /// so the sync half is kept and the receiver is converted.
  pub(crate) fn join(&self, topic: &str) -> (u64, mpsc::UnboundedAsyncReceiver<Arc<Frame>>) {
    let id = self.next.fetch_add(1, Ordering::Relaxed);
    let (tx, rx) = mpsc::unbounded();
    self.open.lock().entry(topic.to_owned()).or_default().push((id, tx));
    (id, rx.to_async())
  }

  pub(crate) fn leave(&self, topic: &str, id: u64) {
    let mut open = self.open.lock();
    if let Some(peers) = open.get_mut(topic) {
      peers.retain(|(peer, _)| *peer != id);
      if peers.is_empty() {
        open.remove(topic);
      }
    }
  }

  /// How many sockets are open on a topic, which is what a presence count is
  /// before the application decides what to call it.
  pub fn on(&self, topic: &str) -> usize {
    self.open.lock().get(topic).map(Vec::len).unwrap_or(0)
  }

  fn send(&self, topic: &str, rows: &[Row], to: Reach, from: u64) {
    if rows.is_empty() {
      return;
    }
    let frame = Frame::new(rows.to_vec());
    let mut open = self.open.lock();
    let Some(peers) = open.get_mut(topic) else { return };
    for (id, tx) in peers.iter_mut() {
      let wanted = match to {
        Reach::Everyone => true,
        Reach::Others => *id != from,
        Reach::Sender => *id == from,
      };
      if wanted {
        let _ = tx.send(frame.clone());
      }
    }
  }

  pub(crate) fn deliver(&self, topic: &str, reply: &Reply, from: u64) {
    self.send(topic, &reply.everyone, Reach::Everyone, from);
    self.send(topic, &reply.others, Reach::Others, from);
    self.send(topic, &reply.sender, Reach::Sender, from);
  }

  /// Sends rows to a topic from outside any connection, which is how a
  /// backend pushes into a wave nobody typed into.
  pub fn push(&self, topic: &str, rows: impl IntoIterator<Item = Row>) {
    let rows: Vec<Row> = rows.into_iter().collect();
    self.send(topic, &rows, Reach::Everyone, u64::MAX);
  }

  /// Sends rows to one connection, which is what an application building a
  /// view per recipient needs: the same topic, a different answer each.
  pub fn push_to(&self, topic: &str, connection: u64, rows: impl IntoIterator<Item = Row>) {
    let rows: Vec<Row> = rows.into_iter().collect();
    self.send(topic, &rows, Reach::Sender, connection);
  }

  /// Sends the same rows to several connections on a topic, encoded once,
  /// which is what a view shared by everyone on a topic needs.
  pub fn push_to_each(&self, topic: &str, connections: &[u64], rows: impl IntoIterator<Item = Row>) {
    let rows: Vec<Row> = rows.into_iter().collect();
    if rows.is_empty() || connections.is_empty() {
      return;
    }
    let frame = Frame::new(rows);
    let mut open = self.open.lock();
    let Some(peers) = open.get_mut(topic) else { return };
    for (id, tx) in peers.iter_mut() {
      if connections.contains(id) {
        let _ = tx.send(frame.clone());
      }
    }
  }

  /// The connections a topic holds, in the order they arrived.
  pub fn connections(&self, topic: &str) -> Vec<u64> {
    self
      .open
      .lock()
      .get(topic)
      .map(|peers| peers.iter().map(|(id, _)| *id).collect())
      .unwrap_or_default()
  }
}

#[derive(Clone, Copy)]
enum Reach {
  Everyone,
  Others,
  Sender,
}

fn encode(rows: &[Row]) -> String {
  let rows: Vec<serde_json::Value> = rows
    .iter()
    .map(|row| serde_json::json!({ "key": row.key, "value": snapfire_fsr_payload::value_to_json(&row.value) }))
    .collect();
  serde_json::json!({ "rows": rows }).to_string()
}

pub(crate) fn decode(text: &str) -> Option<Row> {
  let json: serde_json::Value = serde_json::from_str(text).ok()?;
  let key = json.get("key")?.as_str()?.to_owned();
  let value = snapfire_fsr_payload::json_to_value(json.get("value")?).ok()?;
  Some(Row { key, value })
}

/// Serves one upgraded connection: the application is told when it joined,
/// once per row it sends and once when it left. Whatever it answers goes out
/// to the topic.
pub async fn serve<S>(stream: S, sockets: Arc<Sockets>, handler: SocketHandler, who: Who)
where
  S: futures_util::Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>>
    + futures_util::Sink<Message, Error = tokio_tungstenite::tungstenite::Error>
    + Unpin,
{
  let mut pipe = Pipe::open(Accepted { who, sockets, handler });
  let (mut writer, mut reader) = stream.split();
  loop {
    tokio::select! {
      frame = pipe.frame() => match frame {
        Some(frame) => {
          if writer.send(Message::Text(frame.text())).await.is_err() {
            break;
          }
        }
        None => break,
      },
      frame = reader.next() => match frame {
        Some(Ok(Message::Text(text))) => pipe.said(&text),
        Some(Ok(Message::Close(_))) | None => break,
        Some(Ok(_)) => {}
        Some(Err(e)) => {
          tracing::debug!(target: "fsr::host", error = %e, "socket ended");
          break;
        }
      },
    }
  }
}
