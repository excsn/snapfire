use std::path::{Path, PathBuf};

use snapfire_fsr_desktop::{Client, Places, connect};

const EXE: &str = "/Applications/Shoteur Studio.app/Contents/MacOS/shoteur_studio";

fn home(name: &str) -> PathBuf {
  let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("connect").join(name);
  let _ = std::fs::remove_dir_all(&folder);
  std::fs::create_dir_all(&folder).unwrap();
  folder
}

fn places(home: &Path) -> Places {
  Places { home: home.to_owned(), path: Some(home.join("bin").into_os_string()) }
}

fn desktop_config(home: &Path) -> PathBuf {
  home.join("Library/Application Support/Claude/claude_desktop_config.json")
}

/// A `claude` command in `home`/bin that writes each call's arguments as a line of `home`/calls.
fn fake_claude(home: &Path) {
  use std::os::unix::fs::PermissionsExt;
  let bin = home.join("bin");
  std::fs::create_dir_all(&bin).unwrap();
  let script = bin.join("claude");
  std::fs::write(&script, format!("#!/bin/sh\nprintf '%s|' \"$@\" >> '{}'\necho >> '{}'\n", home.join("calls").display(), home.join("calls").display())).unwrap();
  std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn calls(home: &Path) -> Vec<String> {
  std::fs::read_to_string(home.join("calls")).unwrap_or_default().lines().map(str::to_owned).collect()
}

#[test]
fn claude_desktop_gets_the_server_and_keeps_everything_else_in_its_settings() {
  let home = home("desktop");
  let config = desktop_config(&home);
  std::fs::create_dir_all(config.parent().unwrap()).unwrap();
  std::fs::write(&config, r#"{"globalShortcut":"Alt+Space","mcpServers":{"other":{"command":"/bin/other","args":[]}}}"#).unwrap();
  let said = connect(Client::ClaudeDesktop, "Shoteur Studio", Path::new(EXE), &places(&home)).unwrap();
  let written: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&config).unwrap()).unwrap();
  assert_eq!(written["globalShortcut"], "Alt+Space");
  assert_eq!(written["mcpServers"]["other"]["command"], "/bin/other");
  assert_eq!(written["mcpServers"]["shoteur-studio"], serde_json::json!({ "command": EXE, "args": ["--mcp"] }));
  assert!(said.contains("Claude Desktop") && said.contains("Quit"), "{said}");
}

#[test]
fn an_entry_that_already_starts_the_app_is_pointed_at_this_copy_under_its_own_name() {
  let home = home("desktop again");
  let config = desktop_config(&home);
  std::fs::create_dir_all(config.parent().unwrap()).unwrap();
  std::fs::write(&config, r#"{"mcpServers":{"shoteur_studio":{"command":"/Users/me/build/debug/shoteur_studio","args":["--mcp"],"env":{"A":"1"}}}}"#).unwrap();
  connect(Client::ClaudeDesktop, "Shoteur Studio", Path::new(EXE), &places(&home)).unwrap();
  let written: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&config).unwrap()).unwrap();
  let servers = written["mcpServers"].as_object().unwrap();
  assert_eq!(servers.len(), 1, "no second entry starting the same tools: {written}");
  assert_eq!(servers["shoteur_studio"]["command"], EXE);
  assert_eq!(servers["shoteur_studio"]["env"]["A"], "1", "the rest of the entry is kept");
}

#[test]
fn settings_that_cannot_be_read_are_left_alone() {
  let home = home("desktop broken");
  let config = desktop_config(&home);
  std::fs::create_dir_all(config.parent().unwrap()).unwrap();
  std::fs::write(&config, "{ not json").unwrap();
  let refused = connect(Client::ClaudeDesktop, "Shoteur Studio", Path::new(EXE), &places(&home)).unwrap_err();
  assert!(refused.contains("claude_desktop_config.json"), "{refused}");
  assert_eq!(std::fs::read_to_string(&config).unwrap(), "{ not json");
}

#[test]
fn a_client_never_opened_on_this_mac_is_named_and_nothing_is_written() {
  let home = home("none");
  let refused = connect(Client::ClaudeDesktop, "Shoteur Studio", Path::new(EXE), &places(&home)).unwrap_err();
  assert!(refused.contains("Claude Desktop"), "{refused}");
  assert!(!desktop_config(&home).exists());
  let refused = connect(Client::Codex, "Shoteur Studio", Path::new(EXE), &places(&home)).unwrap_err();
  assert!(refused.contains("Codex"), "{refused}");
  assert!(!home.join(".codex").exists());
  let refused = connect(Client::ClaudeCode, "Shoteur Studio", Path::new(EXE), &places(&home)).unwrap_err();
  assert!(refused.contains("claude"), "{refused}");
}

#[test]
fn codex_gets_the_server_in_its_toml_with_its_comments_kept() {
  let home = home("codex");
  std::fs::create_dir_all(home.join(".codex")).unwrap();
  let config = home.join(".codex/config.toml");
  std::fs::write(&config, "# my settings\nmodel = \"gpt-5\"\n\n[mcp_servers.other]\ncommand = \"/bin/other\"\n").unwrap();
  let said = connect(Client::Codex, "Shoteur Studio", Path::new(EXE), &places(&home)).unwrap();
  let text = std::fs::read_to_string(&config).unwrap();
  assert!(text.starts_with("# my settings\nmodel = \"gpt-5\""), "{text}");
  let read: toml::Table = toml::from_str(&text).unwrap();
  assert_eq!(read["mcp_servers"]["other"]["command"].as_str(), Some("/bin/other"));
  assert_eq!(read["mcp_servers"]["shoteur-studio"]["command"].as_str(), Some(EXE));
  assert_eq!(read["mcp_servers"]["shoteur-studio"]["args"].as_array().unwrap().len(), 1);
  assert!(said.contains("Codex"), "{said}");
  connect(Client::Codex, "Shoteur Studio", Path::new(EXE), &places(&home)).unwrap();
  let again: toml::Table = toml::from_str(&std::fs::read_to_string(&config).unwrap()).unwrap();
  assert_eq!(again["mcp_servers"].as_table().unwrap().len(), 2, "connecting twice keeps one entry");
}

#[test]
fn claude_code_is_connected_through_its_own_command_replacing_an_entry_for_the_same_app() {
  let home = home("code");
  fake_claude(&home);
  connect(Client::ClaudeCode, "Shoteur Studio", Path::new(EXE), &places(&home)).unwrap();
  assert_eq!(calls(&home), [format!("mcp|add|--scope|user|shoteur-studio|--|{EXE}|--mcp|")]);
  std::fs::remove_file(home.join("calls")).unwrap();
  std::fs::write(home.join(".claude.json"), r#"{"mcpServers":{"shoteur_studio":{"type":"stdio","command":"/Users/me/build/debug/shoteur_studio","args":["--mcp"]}}}"#).unwrap();
  let said = connect(Client::ClaudeCode, "Shoteur Studio", Path::new(EXE), &places(&home)).unwrap();
  assert_eq!(calls(&home), ["mcp|remove|--scope|user|shoteur_studio|".to_owned(), format!("mcp|add|--scope|user|shoteur_studio|--|{EXE}|--mcp|")]);
  assert!(said.contains("Claude Code"), "{said}");
}
