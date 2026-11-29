//! AppleScript and Shortcuts: the tools as the commands of a scripting dictionary.

use serde_json::{Value as Json, json};

use super::{Server, Tool, first_sentence, kind, properties, required};

/// The Objective-C class a desktop window registers to answer the commands of `scripting_definition`.
pub const SCRIPT_COMMAND_CLASS: &str = "FSRToolCommand";

/// The four-character code of the one suite the tools are in.
const SCRIPT_SUITE: &str = "FSRt";

/// What an AppleScript parameter is read as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptKind {
  Text,
  Real,
  Boolean,
  /// An array or an object, written as JSON text.
  Json,
}

/// One labelled parameter: its words in a script, the argument it fills and its type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptParameter {
  pub name: String,
  pub key: String,
  pub code: String,
  pub kind: ScriptKind,
  pub optional: bool,
}

/// One tool as an AppleScript command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptCommand {
  pub name: String,
  pub code: String,
  pub tool: String,
  pub description: String,
  pub parameters: Vec<ScriptParameter>,
}

/// The tools as AppleScript commands, each named by its method in words (`replace_all` as `replace all`), with the
/// module kept when two methods share a name. A parameter's code is the same wherever its name appears.
pub fn script_commands(tools: &[Tool]) -> Vec<ScriptCommand> {
  let method_of = |tool: &Tool| {
    let prefix = format!("{}_", tool.module);
    tool.name.strip_prefix(&prefix).or_else(|| tool.name.split_once('_').map(|(_, rest)| rest)).unwrap_or(&tool.name).replace('_', " ")
  };
  let mut codes: Vec<String> = Vec::new();
  let mut commands = Vec::new();
  for (i, tool) in tools.iter().enumerate() {
    let method = method_of(tool);
    let shared = tools.iter().filter(|other| method_of(other) == method).count() > 1;
    let name = if shared { tool.name.replace('_', " ") } else { method };
    let needed = required(tool);
    let parameters = properties(tool)
      .into_iter()
      .map(|(key, schema)| {
        let words = camel_words(&key);
        let at = codes.iter().position(|held| *held == words).unwrap_or_else(|| {
          codes.push(words.clone());
          codes.len() - 1
        });
        let kind = match kind(&schema).as_str() {
          "string" => ScriptKind::Text,
          "number" => ScriptKind::Real,
          "boolean" => ScriptKind::Boolean,
          _ => ScriptKind::Json,
        };
        ScriptParameter { name: words, optional: !needed.contains(&key), key, code: format!("P{:03}", at + 1), kind }
      })
      .collect();
    let description = tool.description.as_deref().map(first_sentence).unwrap_or_default();
    commands.push(ScriptCommand { name, code: format!("{SCRIPT_SUITE}C{:03}", i + 1), tool: tool.name.clone(), description, parameters });
  }
  commands
}

fn camel_words(key: &str) -> String {
  let mut out = String::new();
  for c in key.chars() {
    if c.is_ascii_uppercase() {
      out.push(' ');
      out.push(c.to_ascii_lowercase());
    } else {
      out.push(c);
    }
  }
  out
}

fn xml(text: &str) -> String {
  text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The scripting dictionary of an app named `title` offering `tools`: one suite with a command per tool that answers
/// the tool's result as JSON text, answered by `SCRIPT_COMMAND_CLASS`.
pub fn scripting_definition(title: &str, tools: &[Tool]) -> String {
  let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE dictionary SYSTEM \"file://localhost/System/Library/DTDs/sdef.dtd\">\n");
  out.push_str(&format!("<dictionary title=\"{} Terminology\">\n", xml(title)));
  out.push_str(&format!("  <suite name=\"{} Suite\" code=\"{SCRIPT_SUITE}\" description=\"What {} offers to scripts.\">\n", xml(title), xml(title)));
  for command in script_commands(tools) {
    out.push_str(&format!("    <command name=\"{}\" code=\"{}\" description=\"{}\">\n", xml(&command.name), command.code, xml(&command.description)));
    out.push_str(&format!("      <cocoa class=\"{SCRIPT_COMMAND_CLASS}\"/>\n"));
    for p in &command.parameters {
      let kind = match p.kind {
        ScriptKind::Text | ScriptKind::Json => "text",
        ScriptKind::Real => "real",
        ScriptKind::Boolean => "boolean",
      };
      let optional = if p.optional { "yes" } else { "no" };
      out.push_str(&format!("      <parameter name=\"{}\" code=\"{}\" type=\"{kind}\" optional=\"{optional}\" description=\"{}\"><cocoa key=\"{}\"/></parameter>\n", xml(&p.name), p.code, xml(&p.key), xml(&p.key)));
    }
    out.push_str("      <result type=\"text\" description=\"the answer as JSON\"/>\n    </command>\n");
  }
  out.push_str("  </suite>\n</dictionary>\n");
  out
}

/// What a script's command answers: the tool's result as JSON text, or the error to raise in the script.
pub async fn script_call(server: &Server, command: &str, arguments: serde_json::Map<String, Json>) -> Result<String, String> {
  let commands = script_commands(server.tools());
  let found = commands.iter().find(|c| c.name == command).ok_or_else(|| format!("no command `{command}`"))?;
  let answer = server.call(&json!({ "name": found.tool, "arguments": Json::Object(arguments) })).await?;
  let text = answer["content"][0]["text"].as_str().unwrap_or_default().to_owned();
  match answer["isError"].as_bool().unwrap_or(false) {
    true => Err(text),
    false => Ok(text),
  }
}
