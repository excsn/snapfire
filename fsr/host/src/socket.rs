//! `[ws]`: `/_sf/socket`, the direction `/_sf/live` does not go. A page opens
//! one per topic, sends into it and what the application makes of what it
//! sent is broadcast to everyone else on that topic as store rows. Behind the
//! `ws` feature.

#![cfg(feature = "ws")]

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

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

/// The frames a registry keeps for one socket that is not reading, unless it is made with another number.
pub const QUEUED: usize = 4096;

/// The close code of a socket the host let go because it fell behind, 1013.
pub const BEHIND_CODE: u16 = 1013;

/// The reason such a socket is closed with.
pub const BEHIND: &str = "the page fell behind what was pushed to it";

/// How long a close waits on a connection that is not reading before the connection is dropped.
pub(crate) const CLOSING: std::time::Duration = std::time::Duration::from_secs(5);

/// Whether the registry let a socket go and what wakes whoever holds it.
#[derive(Default)]
pub(crate) struct Gate {
  behind: AtomicBool,
  told: tokio::sync::Notify,
}

impl Gate {
  /// Ends when the registry lets the socket go.
  pub(crate) async fn fallen(&self) {
    while !self.behind.load(Ordering::Acquire) {
      self.told.notified().await;
    }
  }
}

/// A socket the host serves over something other than a WebSocket, such as a desktop window's bridge. It is in the registry with every other socket on its topic: the application hears it join, say and leave and what is pushed to the topic reaches it. Dropping it leaves the topic. The registry lets it go when more frames wait on it than the registry keeps: it then ends and `behind` says so.
pub struct Pipe {
  who: Who,
  sockets: Arc<Sockets>,
  handler: SocketHandler,
  inbox: mpsc::UnboundedAsyncReceiver<Arc<Frame>>,
  gate: Arc<Gate>,
}

impl Pipe {
  pub(crate) fn open(accepted: Accepted) -> Self {
    let Accepted { who, sockets, handler } = accepted;
    let (connection, inbox, gate) = sockets.join(&who.topic);
    let who = Who { connection, ..who };
    sockets.deliver(&who.topic, &handler(&who, On::Joined), connection);
    Self { who, sockets, handler, inbox, gate }
  }

  /// This connection, as `Who::connection` names it.
  pub fn connection(&self) -> u64 {
    self.who.connection
  }

  pub fn topic(&self) -> &str {
    &self.who.topic
  }

  /// Whether the registry let this socket go for falling behind. What it kept for the socket is dropped.
  pub fn behind(&self) -> bool {
    self.gate.behind.load(Ordering::Acquire)
  }

  pub(crate) fn gate(&self) -> Arc<Gate> {
    self.gate.clone()
  }

  pub(crate) async fn frame(&mut self) -> Option<Arc<Frame>> {
    tokio::select! {
      biased;
      _ = self.gate.fallen() => None,
      frame = self.inbox.recv() => frame.ok(),
    }
  }

  /// The next frame for the page, as the text a WebSocket would carry.
  pub async fn next(&mut self) -> Option<String> {
    self.frame().await.map(|frame| frame.text().to_string())
  }

  /// A frame already waiting, without waiting for one.
  pub fn ready(&mut self) -> Option<String> {
    if self.behind() {
      return None;
    }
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

struct Peer {
  id: u64,
  tx: mpsc::UnboundedSyncSender<Arc<Frame>>,
  gate: Arc<Gate>,
}

/// Every open socket, by topic. A connection is dropped from its topic when
/// its writer half goes, which happens when the browser closes the socket or
/// the connection breaks. A socket with more frames waiting on it than the
/// registry keeps is dropped from its topic too and closed with `BEHIND`.
pub struct Sockets {
  open: parking_lot::Mutex<HashMap<String, Vec<Peer>>>,
  next: AtomicU64,
  queued: usize,
}

impl Default for Sockets {
  fn default() -> Self {
    Self::holding(QUEUED)
  }
}

impl Sockets {
  pub fn new() -> Self {
    Self::default()
  }

  /// A registry that keeps up to `queued` frames for a socket that is not reading.
  pub fn holding(queued: usize) -> Self {
    Self { open: parking_lot::Mutex::default(), next: AtomicU64::new(0), queued }
  }

  /// Frames go out from `send` (synchronous) and are read by `serve` (not),
  /// so the sync half is kept and the receiver is converted.
  fn join(&self, topic: &str) -> (u64, mpsc::UnboundedAsyncReceiver<Arc<Frame>>, Arc<Gate>) {
    let id = self.next.fetch_add(1, Ordering::Relaxed);
    let (tx, rx) = mpsc::unbounded();
    let gate = Arc::new(Gate::default());
    self.open.lock().entry(topic.to_owned()).or_default().push(Peer { id, tx, gate: gate.clone() });
    (id, rx.to_async(), gate)
  }

  fn leave(&self, topic: &str, id: u64) {
    let mut open = self.open.lock();
    if let Some(peers) = open.get_mut(topic) {
      peers.retain(|peer| peer.id != id);
      if peers.is_empty() {
        open.remove(topic);
      }
    }
  }

  /// Puts `frame` on each wanted socket of a topic and drops the ones that already hold all the registry keeps.
  fn give(&self, topic: &str, frame: &Arc<Frame>, wanted: impl Fn(u64) -> bool) {
    let mut open = self.open.lock();
    let Some(peers) = open.get_mut(topic) else { return };
    peers.retain_mut(|peer| {
      if !wanted(peer.id) {
        return true;
      }
      if peer.tx.len() >= self.queued {
        peer.gate.behind.store(true, Ordering::Release);
        peer.gate.told.notify_one();
        return false;
      }
      let _ = peer.tx.send(frame.clone());
      true
    });
    if peers.is_empty() {
      open.remove(topic);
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
    self.give(topic, &Frame::new(rows.to_vec()), |id| match to {
      Reach::Everyone => true,
      Reach::Others => id != from,
      Reach::Sender => id == from,
    });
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
    self.give(topic, &Frame::new(rows), |id| connections.contains(&id));
  }

  /// The connections a topic holds, in the order they arrived.
  pub fn connections(&self, topic: &str) -> Vec<u64> {
    self
      .open
      .lock()
      .get(topic)
      .map(|peers| peers.iter().map(|peer| peer.id).collect())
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
/// to the topic. A connection the registry let go for falling behind is closed
/// with `BEHIND_CODE` and `BEHIND`.
pub async fn serve<S>(stream: S, sockets: Arc<Sockets>, handler: SocketHandler, who: Who)
where
  S: futures_util::Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>>
    + futures_util::Sink<Message, Error = tokio_tungstenite::tungstenite::Error>
    + Unpin,
{
  let mut pipe = Pipe::open(Accepted { who, sockets, handler });
  let gate = pipe.gate();
  let (mut writer, mut reader) = stream.split();
  loop {
    tokio::select! {
      frame = pipe.frame() => match frame {
        Some(frame) => {
          let sent = tokio::select! {
            sent = writer.send(Message::Text(frame.text())) => sent.is_ok(),
            _ = gate.fallen() => false,
          };
          if !sent {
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
  if pipe.behind() {
    drop(pipe);
    let close = tokio_tungstenite::tungstenite::protocol::CloseFrame { code: BEHIND_CODE.into(), reason: BEHIND.into() };
    let _ = tokio::time::timeout(CLOSING, writer.send(Message::Close(Some(close)))).await;
  }
}
