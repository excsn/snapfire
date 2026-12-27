use std::path::Path;

use snapfire_fsr_host::config::DesktopFolder;
use snapfire_fsr_desktop::{AppItem, Command, CommandsPanel, Copyable, Effect, Platform, Standard, agent_setup, effect, menus, sandboxed, shell_word};

#[test]
fn an_app_with_tools_offers_its_ai_agent_setup_in_the_application_menu() {
  let first = |tools| menus(Platform::MacOs, "Pymizer", tools).remove(0).items;
  assert_eq!(first(true), [AppItem::Standard(Standard::About), AppItem::Standard(Standard::Agents), AppItem::Separator, AppItem::Standard(Standard::Quit)]);
  assert_eq!(first(false), [AppItem::Standard(Standard::About), AppItem::Separator, AppItem::Standard(Standard::Quit)]);
  assert!(!menus(Platform::Windows, "Pymizer", true).iter().flat_map(|m| &m.items).any(|e| *e == AppItem::Standard(Standard::Agents)), "the panel is macOS's");
  assert_eq!(effect(Command::Agents), Effect::Agents);
}

#[test]
fn the_setup_names_the_binary_the_app_runs_from() {
  let setup = agent_setup("Pymizer", Path::new("/Applications/Pymizer.app/Contents/MacOS/pymizer"), None);
  assert_eq!(setup.claude_code, "claude mcp add --scope user pymizer -- /Applications/Pymizer.app/Contents/MacOS/pymizer --mcp");
  let json: serde_json::Value = serde_json::from_str(&setup.json).unwrap();
  assert_eq!(json, serde_json::json!({ "mcpServers": { "pymizer": { "command": "/Applications/Pymizer.app/Contents/MacOS/pymizer", "args": ["--mcp"] } } }));
  assert!(!setup.text.contains("Downloads"), "{}", setup.text);
  assert!(!setup.text.contains("mcpServers") && !setup.text.contains("claude mcp"), "the command and the entry are shown and copied apart from the text: {}", setup.text);

  let spaced = agent_setup("Photo Tool", Path::new("/Applications/Photo Tool.app/Contents/MacOS/photo-tool"), Some(&[]));
  assert_eq!(spaced.claude_code, "claude mcp add --scope user photo-tool -- '/Applications/Photo Tool.app/Contents/MacOS/photo-tool' --mcp");
  assert!(spaced.text.contains("Its tools reach the files and folders you opened in its window."), "a sandboxed app says what its tools reach: {}", spaced.text);
  assert!(!spaced.text.contains("Downloads"), "an app names no folder `[desktop] folders` did not give it: {}", spaced.text);
  let given = agent_setup("Photo Tool", Path::new("/Applications/Photo Tool.app/Contents/MacOS/photo-tool"), Some(&[DesktopFolder::Pictures, DesktopFolder::Music]));
  assert!(given.text.contains("Its tools reach Pictures, Music and the files and folders you opened in its window."), "{}", given.text);
}

#[test]
fn the_agent_panel_is_a_commands_panel_showing_the_claude_code_command_with_both_copyable() {
  let setup = agent_setup("Pymizer", Path::new("/Applications/Pymizer.app/Contents/MacOS/pymizer"), None);
  assert_eq!(
    setup.panel("Pymizer"),
    CommandsPanel {
      title: "Use Pymizer with AI Agents".to_owned(),
      text: setup.text.clone(),
      commands: vec![
        Copyable { label: "Copy Claude Code Command".to_owned(), text: setup.claude_code.clone() },
        Copyable { label: "Copy Server JSON".to_owned(), text: setup.json.clone() },
      ],
    }
  );
}

#[test]
fn a_word_is_quoted_for_a_shell_only_when_it_needs_it() {
  assert_eq!(shell_word("/Applications/Pymizer.app/Contents/MacOS/pymizer"), "/Applications/Pymizer.app/Contents/MacOS/pymizer");
  assert_eq!(shell_word("/Applications/Texture Packer FSR.app/Contents/MacOS/texture-packer"), "'/Applications/Texture Packer FSR.app/Contents/MacOS/texture-packer'");
  assert_eq!(shell_word("it's"), r"'it'\''s'");
  assert_eq!(shell_word("$HOME"), "'$HOME'");
  assert_eq!(shell_word(""), "''", "an empty word is still one word");
}

#[test]
fn an_app_is_sandboxed_when_the_system_gave_it_a_container() {
  // SAFETY: nextest runs each test in its own process, so nothing else reads the environment meanwhile.
  unsafe { std::env::remove_var("APP_SANDBOX_CONTAINER_ID") };
  assert!(!sandboxed());
  // SAFETY: as above.
  unsafe { std::env::set_var("APP_SANDBOX_CONTAINER_ID", "com.example.tool") };
  assert!(sandboxed());
}

#[test]
fn an_app_outside_the_sandbox_offers_to_connect_each_client_in_one_click() {
  use snapfire_fsr_desktop::Client;
  let setup = agent_setup("Shoteur Studio", Path::new("/Applications/Shoteur Studio.app/Contents/MacOS/shoteur_studio"), None);
  assert_eq!(setup.connects, Client::ALL);
  assert_eq!(setup.buttons(), ["Connect Claude Code", "Connect Claude Desktop", "Connect Codex", "Copy Claude Code Command", "Copy Server JSON"]);
  assert!(setup.text.contains("Connect"), "{}", setup.text);
  let sandboxed = agent_setup("Pymizer", Path::new("/Applications/Pymizer.app/Contents/MacOS/pymizer"), Some(&[]));
  assert!(sandboxed.connects.is_empty(), "a sandboxed app cannot write another app's settings");
  assert_eq!(sandboxed.buttons(), ["Copy Claude Code Command", "Copy Server JSON"]);
}
