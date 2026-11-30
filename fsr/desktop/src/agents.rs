//! What an AI client needs to start the app's `#[tool]` tools, shown from the application menu.

use std::path::Path;

use crate::{CommandsPanel, Copyable, shell_word};

/// The setup for one app: the Claude Code command, the server entry other clients take and the panel's text, which
/// shows neither.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentSetup {
  pub claude_code: String,
  pub json: String,
  pub text: String,
}

/// The setup for the app named `name` whose binary is `exe`. `sandboxed` adds what the tools can reach.
pub fn agent_setup(name: &str, exe: &Path, sandboxed: bool) -> AgentSetup {
  let server = server_name(name);
  let binary = exe.display().to_string();
  let claude_code = format!("claude mcp add --scope user {server} -- {} --mcp", shell_word(&binary));
  let json = serde_json::to_string_pretty(&serde_json::json!({ "mcpServers": { &server: { "command": binary, "args": ["--mcp"] } } })).unwrap_or_default();
  let mut text = "Copy the command for Claude Code, or the server entry for Claude Desktop, Cursor and other MCP clients.".to_owned();
  if sandboxed {
    text.push_str(&format!("\n\n{name} runs in the App Sandbox. Its tools reach Downloads and the folders you opened in its window."));
  }
  AgentSetup { claude_code, json, text }
}

fn server_name(name: &str) -> String {
  let lowered: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
  lowered.split('-').filter(|part| !part.is_empty()).collect::<Vec<_>>().join("-")
}

impl AgentSetup {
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

/// Shows the setup for the running binary.
pub(crate) fn show(name: &str) {
  let exe = std::env::current_exe().unwrap_or_default();
  crate::show_commands(&agent_setup(name, &exe, crate::sandboxed()).panel(name));
}
