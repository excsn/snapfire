use std::path::Path;

use snapfire_fsr_desktop::{Command, Effect, Entry, Platform, agent_setup, effect, menus};

#[test]
fn an_app_with_tools_offers_its_ai_agent_setup_in_the_application_menu() {
  let first = |tools| menus(Platform::MacOs, "Pymizer", tools).remove(0).entries;
  assert_eq!(first(true), [Entry::About, Entry::Command(Command::Agents), Entry::Separator, Entry::Command(Command::Quit)]);
  assert_eq!(first(false), [Entry::About, Entry::Separator, Entry::Command(Command::Quit)]);
  assert!(!menus(Platform::Windows, "Pymizer", true).iter().flat_map(|m| &m.entries).any(|e| *e == Entry::Command(Command::Agents)), "the panel is macOS's");
  assert_eq!(effect(Command::Agents), Effect::Agents);
}

#[test]
fn the_setup_names_the_binary_the_app_runs_from() {
  let setup = agent_setup("Pymizer", Path::new("/Applications/Pymizer.app/Contents/MacOS/pymizer"), false);
  assert_eq!(setup.claude_code, "claude mcp add --scope user pymizer -- /Applications/Pymizer.app/Contents/MacOS/pymizer --mcp");
  let json: serde_json::Value = serde_json::from_str(&setup.json).unwrap();
  assert_eq!(json, serde_json::json!({ "mcpServers": { "pymizer": { "command": "/Applications/Pymizer.app/Contents/MacOS/pymizer", "args": ["--mcp"] } } }));
  assert!(!setup.text.contains("Downloads"), "{}", setup.text);
  assert!(!setup.text.contains("mcpServers") && !setup.text.contains("claude mcp"), "the command and the entry are shown and copied apart from the text: {}", setup.text);

  let spaced = agent_setup("Photo Tool", Path::new("/Applications/Photo Tool.app/Contents/MacOS/photo-tool"), true);
  assert_eq!(spaced.claude_code, "claude mcp add --scope user photo-tool -- '/Applications/Photo Tool.app/Contents/MacOS/photo-tool' --mcp");
  assert!(spaced.text.contains("Downloads") && spaced.text.contains("folders you opened"), "a sandboxed app says what its tools reach: {}", spaced.text);
}
