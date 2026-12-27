//! What an AI client needs to start the app's `#[tool]` tools, shown from the application menu.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use snapfire_fsr_host::config::DesktopFolder;

use crate::{CommandsPanel, Copyable, shell_word};

/// The setup for one app: the Claude Code command, the server entry other clients take, the panel's text and the
/// clients the panel connects in one click. The text shows neither the command nor the entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentSetup {
  pub claude_code: String,
  pub json: String,
  pub text: String,
  pub connects: Vec<Client>,
}

static GIVEN: OnceLock<Vec<DesktopFolder>> = OnceLock::new();

/// Tells the panel which folders `[desktop] folders` gave this process.
pub(crate) fn given(folders: Vec<DesktopFolder>) {
  let _ = GIVEN.set(folders);
}

/// The setup for the app named `name` whose binary is `exe`. `sandbox` is `None` outside the App Sandbox. Inside it,
/// it lists the folders `[desktop] folders` gave the app, which the text names beside what the person opened.
pub fn agent_setup(name: &str, exe: &Path, sandbox: Option<&[DesktopFolder]>) -> AgentSetup {
  let server = server_name(name);
  let binary = exe.display().to_string();
  let claude_code = format!("claude mcp add --scope user {server} -- {} --mcp", shell_word(&binary));
  let json = serde_json::to_string_pretty(&serde_json::json!({ "mcpServers": { &server: { "command": binary, "args": ["--mcp"] } } })).unwrap_or_default();
  let (text, connects) = match sandbox {
    Some(folders) => {
      let named: Vec<&str> = folders.iter().map(|folder| folder.name()).collect();
      let reach = if named.is_empty() { String::new() } else { format!("{} and ", named.join(", ")) };
      (format!("Copy the command for Claude Code or the server entry for Claude Desktop, Cursor and other MCP clients.\n\n{name} runs in the App Sandbox. Its tools reach {reach}the files and folders you opened in its window."), Vec::new())
    }
    None => ("Connect Claude Code, Claude Desktop or Codex in one click. For Cursor and other MCP clients, copy the server entry.".to_owned(), Client::ALL.to_vec()),
  };
  AgentSetup { claude_code, json, text, connects }
}

fn server_name(name: &str) -> String {
  let lowered: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
  lowered.split('-').filter(|part| !part.is_empty()).collect::<Vec<_>>().join("-")
}

impl AgentSetup {
  /// The labels of the panel's buttons other than Done: a Connect button for each client, then the copy buttons.
  pub fn buttons(&self) -> Vec<String> {
    self.connects.iter().map(|client| format!("Connect {}", client.name())).chain(["Copy Claude Code Command".to_owned(), "Copy Server JSON".to_owned()]).collect()
  }

  /// The panel the application menu shows for the app named `name`: the Claude Code command shown and copyable, then the
  /// server entry.
  pub fn panel(&self, name: &str) -> CommandsPanel {
    CommandsPanel {
      title: format!("Use {name} with AI Agents"),
      text: self.text.clone(),
      commands: vec![
        Copyable { label: "Copy Claude Code Command".to_owned(), text: self.claude_code.clone() },
        Copyable { label: "Copy Server JSON".to_owned(), text: self.json.clone() },
      ],
    }
  }
}

/// Shows the setup for the running binary. A Connect button connects its client and says how that went. A copy
/// button copies its command.
pub(crate) fn show(name: &str) {
  let exe = std::env::current_exe().unwrap_or_default();
  let setup = agent_setup(name, &exe, crate::sandboxed().then(|| GIVEN.get().map_or(&[][..], Vec::as_slice)));
  let panel = setup.panel(name);
  let Some(pressed) = crate::panel::ask(&panel.title, &panel.text, Some(&setup.claude_code), &setup.buttons()) else {
    return;
  };
  match setup.connects.get(pressed) {
    Some(client) => match connect(*client, name, &exe, &Places::here()) {
      Ok(said) => crate::panel::tell(&format!("{name} is connected to {}", client.name()), &said),
      Err(why) => crate::panel::tell(&format!("{name} could not be connected to {}", client.name()), &why),
    },
    None => {
      if let Some(command) = panel.commands.get(pressed - setup.connects.len()) {
        let _ = crate::copy_text(&command.text);
      }
    }
  }
}

/// An AI client the app's tools can be connected to from the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Client {
  ClaudeCode,
  ClaudeDesktop,
  Codex,
}

impl Client {
  pub const ALL: [Client; 3] = [Client::ClaudeCode, Client::ClaudeDesktop, Client::Codex];

  pub fn name(self) -> &'static str {
    match self {
      Client::ClaudeCode => "Claude Code",
      Client::ClaudeDesktop => "Claude Desktop",
      Client::Codex => "Codex",
    }
  }
}

/// Where the clients keep their settings: the home folder and the `PATH` to look for the `claude` command in.
#[derive(Debug, Clone)]
pub struct Places {
  pub home: PathBuf,
  pub path: Option<OsString>,
}

impl Places {
  /// This user's home folder and `PATH`.
  pub fn here() -> Places {
    Places { home: std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default(), path: std::env::var_os("PATH") }
  }
}

/// Sets up `client` to start the tools of the app named `name` from the binary `exe` and answers what to do next.
///
/// A server entry that already starts a binary of the same file name is pointed at `exe` under its own name, so the
/// client never starts the same tools twice. Claude Code is set up through its `claude` command. Claude Desktop's
/// JSON and Codex's TOML are written in place, keeping every other setting and Codex's comments. A client never opened
/// on this Mac, a missing `claude` command and settings that cannot be read are refused and nothing is written.
pub fn connect(client: Client, name: &str, exe: &Path, places: &Places) -> Result<String, String> {
  match client {
    Client::ClaudeCode => connect_claude_code(name, exe, places),
    Client::ClaudeDesktop => connect_claude_desktop(name, exe, places),
    Client::Codex => connect_codex(name, exe, places),
  }
}

/// Whether `command` starts a binary with the file name of `exe`.
fn same_app(command: &str, exe: &Path) -> bool {
  Path::new(command).file_name().is_some_and(|file| Some(file) == exe.file_name())
}

/// The name of the entry in `servers`, a JSON `mcpServers` object, that already starts the app.
fn named_in_json(servers: Option<&serde_json::Value>, exe: &Path) -> Option<String> {
  servers?.as_object()?.iter().find(|(_, entry)| entry["command"].as_str().is_some_and(|command| same_app(command, exe))).map(|(name, _)| name.clone())
}

/// Writes `text` to `path` through a file beside it, so a failed write leaves the old settings whole.
fn write_whole(path: &Path, text: &str) -> Result<(), String> {
  let beside = path.with_extension("fsr-writing");
  std::fs::write(&beside, text).map_err(|why| format!("{} could not be written: {why}", beside.display()))?;
  std::fs::rename(&beside, path).map_err(|why| format!("{} could not be replaced: {why}", path.display()))
}

fn connect_claude_desktop(name: &str, exe: &Path, places: &Places) -> Result<String, String> {
  let folder = places.home.join("Library/Application Support/Claude");
  if !folder.is_dir() {
    return Err("Claude Desktop has not been opened on this Mac. Open it once, then connect again.".to_owned());
  }
  let path = folder.join("claude_desktop_config.json");
  let mut settings: serde_json::Value = match std::fs::read_to_string(&path) {
    Ok(text) if !text.trim().is_empty() => serde_json::from_str(&text).map_err(|why| format!("{} could not be read, so it was left as it is: {why}", path.display()))?,
    _ => serde_json::json!({}),
  };
  let Some(top) = settings.as_object_mut() else {
    return Err(format!("{} does not hold settings Claude Desktop reads, so it was left as it is", path.display()));
  };
  let server = named_in_json(top.get("mcpServers"), exe).unwrap_or_else(|| server_name(name));
  let servers = top.entry("mcpServers").or_insert_with(|| serde_json::json!({}));
  let Some(servers) = servers.as_object_mut() else {
    return Err(format!("mcpServers in {} is not a list of servers, so it was left as it is", path.display()));
  };
  let entry = servers.entry(server.clone()).or_insert_with(|| serde_json::json!({}));
  if !entry.is_object() {
    *entry = serde_json::json!({});
  }
  entry["command"] = exe.display().to_string().into();
  entry["args"] = serde_json::json!(["--mcp"]);
  let text = serde_json::to_string_pretty(&settings).map_err(|why| why.to_string())?;
  write_whole(&path, &text)?;
  Ok(format!("Claude Desktop starts {name}'s tools as {server}. Quit Claude Desktop and open it again to use them."))
}

fn connect_codex(name: &str, exe: &Path, places: &Places) -> Result<String, String> {
  let folder = places.home.join(".codex");
  if !folder.is_dir() {
    return Err("Codex has not been set up on this Mac: there is no ~/.codex folder. Run Codex once, then connect again.".to_owned());
  }
  let path = folder.join("config.toml");
  let text = std::fs::read_to_string(&path).unwrap_or_default();
  let mut settings: toml_edit::DocumentMut = text.parse().map_err(|why| format!("{} could not be read, so it was left as it is: {why}", path.display()))?;
  let servers = settings.entry("mcp_servers").or_insert_with(|| {
    let mut table = toml_edit::Table::new();
    table.set_implicit(true);
    toml_edit::Item::Table(table)
  });
  let Some(servers) = servers.as_table_like_mut() else {
    return Err(format!("mcp_servers in {} is not a table, so it was left as it is", path.display()));
  };
  let found = servers.iter().find(|(_, entry)| entry.get("command").and_then(|command| command.as_str()).is_some_and(|command| same_app(command, exe))).map(|(server, _)| server.to_owned());
  let server = found.unwrap_or_else(|| server_name(name));
  let entry = servers.entry(&server).or_insert(toml_edit::Item::Table(toml_edit::Table::new()));
  let Some(entry) = entry.as_table_like_mut() else {
    return Err(format!("mcp_servers.{server} in {} is not a table, so it was left as it is", path.display()));
  };
  entry.insert("command", toml_edit::value(exe.display().to_string()));
  let mut args = toml_edit::Array::new();
  args.push("--mcp");
  entry.insert("args", toml_edit::value(args));
  write_whole(&path, &settings.to_string())?;
  Ok(format!("Codex starts {name}'s tools as {server} in its next session."))
}

/// The `claude` command: on `PATH` or where its installers put it.
fn claude_command(places: &Places) -> Option<PathBuf> {
  let on_path = places.path.iter().flat_map(std::env::split_paths).map(|folder| folder.join("claude"));
  let usual = [places.home.join(".local/bin/claude"), places.home.join(".claude/local/claude"), PathBuf::from("/opt/homebrew/bin/claude"), PathBuf::from("/usr/local/bin/claude")];
  on_path.chain(usual).find(|candidate| candidate.is_file())
}

fn connect_claude_code(name: &str, exe: &Path, places: &Places) -> Result<String, String> {
  let claude = claude_command(places).ok_or_else(|| "Claude Code's claude command was not found on PATH or where its installer puts it. Copy the command instead and run it where Claude Code is installed.".to_owned())?;
  let kept: Option<serde_json::Value> = std::fs::read_to_string(places.home.join(".claude.json")).ok().and_then(|text| serde_json::from_str(&text).ok());
  let existing = named_in_json(kept.as_ref().and_then(|kept| kept.get("mcpServers")), exe);
  let server = existing.clone().unwrap_or_else(|| server_name(name));
  let run = |arguments: &[&str]| std::process::Command::new(&claude).args(arguments).output().map_err(|why| format!("{} could not be run: {why}", claude.display()));
  if let Some(old) = &existing {
    run(&["mcp", "remove", "--scope", "user", old])?;
  }
  let binary = exe.display().to_string();
  let added = run(&["mcp", "add", "--scope", "user", &server, "--", &binary, "--mcp"])?;
  if !added.status.success() {
    let said = String::from_utf8_lossy(&added.stderr);
    return Err(format!("claude mcp add did not add {server}: {}", said.trim()));
  }
  Ok(format!("Claude Code starts {name}'s tools as {server} in every project. Start a new Claude Code session to use them."))
}
