//! The port an AI client reaches the open window's tools on.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use snapfire_fsr_host::Host;

use crate::Error;

/// The file in an application's data directory that keeps whether its port is closed.
pub const PORT_FILE: &str = "agent-port.toml";

static HERE: OnceLock<Arc<AgentPort>> = OnceLock::new();

/// The port this process's window serves, once `Desktop::run_on` has started it.
pub(crate) fn here() -> Option<&'static Arc<AgentPort>> {
  HERE.get()
}

pub(crate) fn serve(port: Arc<AgentPort>) {
  let _ = HERE.set(port);
}

/// Where `[tools] http` answers `/__fsr/mcp` while the window is open. The person can close the port and open it
/// again from the window. The choice is kept in a file for later launches.
pub struct AgentPort {
  listen: String,
  token: String,
  kept: Option<PathBuf>,
  serving: Mutex<Serving>,
}

#[derive(Default)]
struct Serving {
  with: Option<(Arc<Host>, tokio::runtime::Handle)>,
  task: Option<(tokio::task::JoinHandle<()>, std::net::SocketAddr)>,
}

/// What the window shows of the port: the address an AI client connects to, the bearer token it sends and whether
/// the application is listening.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortState {
  pub url: String,
  pub token: String,
  pub on: bool,
}

impl PortState {
  /// The form the page's `agentPort` answers.
  pub fn json(&self) -> serde_json::Value {
    serde_json::json!({ "url": self.url, "token": self.token, "on": self.on })
  }
}

impl AgentPort {
  /// The port at `listen` taking `token`. `kept` is the file that remembers a closed port, `None` to remember nothing.
  pub fn new(listen: impl Into<String>, token: impl Into<String>, kept: Option<PathBuf>) -> Self {
    Self { listen: listen.into(), token: token.into(), kept, serving: Mutex::new(Serving::default()) }
  }

  /// Whether the person left the port open, which it is until they close it.
  pub fn wanted(&self) -> bool {
    let Some(file) = &self.kept else { return true };
    !std::fs::read_to_string(file).unwrap_or_default().lines().any(|line| line.trim() == "on = false")
  }

  /// Serves `host`'s tools on `runtime` when the port is wanted and keeps both for a later `set`.
  pub fn start(&self, host: Arc<Host>, runtime: tokio::runtime::Handle) -> Result<(), Error> {
    let mut serving = self.serving.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    serving.with = Some((host, runtime));
    if self.wanted() {
      self.open(&mut serving)?;
    }
    Ok(())
  }

  /// Opens or closes the port, keeps the choice and answers the state it is left in. Closing waits until nothing
  /// listens. Must not be called from a thread of the runtime.
  pub fn set(&self, on: bool) -> Result<PortState, Error> {
    let mut serving = self.serving.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    match on {
      true => self.open(&mut serving)?,
      false => {
        if let (Some((task, _)), Some((_, runtime))) = (serving.task.take(), &serving.with) {
          task.abort();
          let _ = runtime.block_on(task);
        }
      }
    }
    if let Some(file) = &self.kept {
      let failed = |e: std::io::Error| Error(format!("desktop: the AI client port: {}: {e}", file.display()));
      if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(failed)?;
      }
      std::fs::write(file, format!("on = {on}\n")).map_err(failed)?;
    }
    Ok(self.state_of(&serving))
  }

  pub fn state(&self) -> PortState {
    self.state_of(&self.serving.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
  }

  fn state_of(&self, serving: &Serving) -> PortState {
    let address = serving.task.as_ref().map_or_else(|| self.listen.clone(), |(_, bound)| bound.to_string());
    PortState { url: format!("http://{address}{}", snapfire_fsr_host::tools::mcp::ROUTE), token: self.token.clone(), on: serving.task.is_some() }
  }

  fn open(&self, serving: &mut Serving) -> Result<(), Error> {
    if serving.task.is_some() {
      return Ok(());
    }
    let Some((host, runtime)) = serving.with.clone() else { return Err(Error("desktop: the AI client port has no window to serve".to_owned())) };
    let failed = |e: std::io::Error| Error(format!("desktop: [tools] http on {}: {e}", self.listen));
    let listener = runtime.block_on(async { snapfire_fsr_host::tokio_listener(&self.listen) }).map_err(failed)?;
    let bound = listener.local_addr().map_err(failed)?;
    let task = runtime.spawn(async move {
      if let Err(e) = host.serve_mcp_listener(listener).await {
        eprintln!("desktop: MCP over HTTP stopped: {e}");
      }
    });
    serving.task = Some((task, bound));
    Ok(())
  }
}
