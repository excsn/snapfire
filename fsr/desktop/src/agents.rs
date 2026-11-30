//! What an AI client needs to start the app's `#[tool]` tools, shown from the application menu.

use std::path::Path;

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

fn shell_word(word: &str) -> String {
  if word.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+".contains(c)) {
    return word.to_owned();
  }
  format!("'{}'", word.replace('\'', r"'\''"))
}

/// The width of the command under the panel's text, in points.
#[cfg(target_os = "macos")]
const COMMAND_WIDTH: f64 = 420.0;

/// Shows the setup for the running binary: the command in a monospaced box and buttons that copy it and the server
/// entry.
#[cfg(target_os = "macos")]
pub(crate) fn show(name: &str) {
  use objc2::MainThreadMarker;
  use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSFont, NSFontWeightRegular, NSPasteboard, NSPasteboardTypeString, NSTextField};
  use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

  let Some(main) = MainThreadMarker::new() else { return };
  let exe = std::env::current_exe().unwrap_or_default();
  let setup = agent_setup(name, &exe, std::env::var_os("APP_SANDBOX_CONTAINER_ID").is_some());
  let alert = NSAlert::new(main);
  alert.setMessageText(&NSString::from_str(&format!("Use {name} with AI Agents")));
  alert.setInformativeText(&NSString::from_str(&setup.text));
  let command = NSTextField::wrappingLabelWithString(&NSString::from_str(&setup.claude_code), main);
  command.setSelectable(true);
  // SAFETY: NSFontWeightRegular is a constant AppKit defines.
  command.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(12.0, unsafe { NSFontWeightRegular })));
  command.setPreferredMaxLayoutWidth(COMMAND_WIDTH);
  let height = command.fittingSize().height;
  command.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(COMMAND_WIDTH, height)));
  alert.setAccessoryView(Some(&command));
  alert.addButtonWithTitle(&NSString::from_str("Copy Claude Code Command"));
  alert.addButtonWithTitle(&NSString::from_str("Copy Server JSON"));
  alert.addButtonWithTitle(&NSString::from_str("Done"));
  let answer = alert.runModal();
  let copied = if answer == NSAlertFirstButtonReturn {
    Some(setup.claude_code)
  } else if answer == NSAlertSecondButtonReturn {
    Some(setup.json)
  } else {
    None
  };
  if let Some(text) = copied {
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    // SAFETY: NSPasteboardTypeString is a constant AppKit defines.
    board.setString_forType(&NSString::from_str(&text), unsafe { NSPasteboardTypeString });
  }
}
