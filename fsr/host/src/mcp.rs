//! MCP, the Model Context Protocol: the native methods a build marked `#[mcp]`, offered as tools to an AI client over stdio
//! or at `/__fsr/mcp`. A call goes to the same `Native` a body's `ctx.native` call reaches.

use std::path::Path;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value as Json, json};
use snapfire_fsr_core::{Value, ValueMap};
use snapfire_fsr_runtime::{NativeHandle, Natives};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};

/// Where `fsr build` writes the tools, under the application directory.
pub const TOOLS_FILE: &str = "generated/mcp.json";

/// The protocol versions this server speaks, newest first. A client asking for another is answered with the first.
pub const PROTOCOL_VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// The path the HTTP transport answers at.
pub const ROUTE: &str = "/__fsr/mcp";

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

/// One tool as `generated/mcp.json` lists it: what the client is shown and the native method that answers it.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tool {
  pub name: String,
  pub module: String,
  pub method: String,
  #[serde(default)]
  pub description: Option<String>,
  pub input_schema: Json,
  #[serde(default)]
  pub output_schema: Option<Json>,
  #[serde(default)]
  pub annotations: Option<Json>,
}

#[derive(Debug, Default, Deserialize)]
struct Manifest {
  #[serde(default)]
  tools: Vec<Tool>,
}

/// The tools in `app`'s `TOOLS_FILE`. A missing file is no tools; one that does not parse is an error naming it.
pub fn read_tools(app: &Path) -> Result<Vec<Tool>, String> {
  let path = app.join(TOOLS_FILE);
  match std::fs::read_to_string(&path) {
    Ok(text) => serde_json::from_str::<Manifest>(&text).map(|m| m.tools).map_err(|e| format!("{}: {e}", path.display())),
    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
    Err(e) => Err(format!("{}: {e}", path.display())),
  }
}

/// Answers MCP messages for one application. Cheap to clone.
#[derive(Clone)]
pub struct Server {
  tools: Arc<Vec<Tool>>,
  natives: NativeHandle,
  name: String,
  version: String,
  instructions: Option<String>,
}

impl Server {
  pub fn new(tools: Vec<Tool>, natives: Arc<Natives>, name: impl Into<String>, version: impl Into<String>, instructions: Option<String>) -> Self {
    Server { tools: Arc::new(tools), natives: NativeHandle::new(natives), name: name.into(), version: version.into(), instructions }
  }

  pub fn tools(&self) -> &[Tool] {
    &self.tools
  }

  /// The answer to one JSON-RPC message, `None` for a notification or a response, which get none.
  pub async fn answer(&self, message: Json) -> Option<Json> {
    let Some(object) = message.as_object() else {
      return Some(error(Json::Null, INVALID_REQUEST, "a message is a JSON object; batches are not accepted"));
    };
    let id = object.get("id").cloned();
    let Some(method) = object.get("method").and_then(Json::as_str) else {
      return id.is_none().then(|| error(Json::Null, INVALID_REQUEST, "a request names its method"));
    };
    let id = id?;
    let params = object.get("params").cloned().unwrap_or(Json::Null);
    Some(match method {
      "initialize" => result(id, self.initialize(&params)),
      "ping" => result(id, json!({})),
      "tools/list" => result(id, json!({ "tools": self.tools.iter().map(listed).collect::<Vec<_>>() })),
      "tools/call" => match self.call(&params).await {
        Ok(answered) => result(id, answered),
        Err(why) => error(id, INVALID_PARAMS, &why),
      },
      other => error(id, METHOD_NOT_FOUND, &format!("no method `{other}`; this server offers tools")),
    })
  }

  fn initialize(&self, params: &Json) -> Json {
    let asked = params.get("protocolVersion").and_then(Json::as_str);
    let version = asked.filter(|v| PROTOCOL_VERSIONS.contains(v)).unwrap_or(PROTOCOL_VERSIONS[0]);
    let mut answer = json!({
      "protocolVersion": version,
      "capabilities": { "tools": { "listChanged": false } },
      "serverInfo": { "name": self.name, "version": self.version },
    });
    if let Some(instructions) = &self.instructions {
      answer["instructions"] = json!(instructions);
    }
    answer
  }

  /// `tools/call` of `tool` with `arguments`, answered as MCP's call result.
  pub async fn call_tool(&self, tool: &str, arguments: Json) -> Result<Json, String> {
    self.call(&json!({ "name": tool, "arguments": arguments })).await
  }

  /// A tool's answer. A record with a non-empty `error` string and a call the method refused are both `isError` results,
  /// which the model reads; an unknown tool is a protocol error.
  async fn call(&self, params: &Json) -> Result<Json, String> {
    let name = params.get("name").and_then(Json::as_str).ok_or("tools/call names the tool in `name`")?;
    let tool = self.tools.iter().find(|t| t.name == name).ok_or_else(|| format!("no tool `{name}`"))?;
    let args = match params.get("arguments") {
      None | Some(Json::Null) => ValueMap::default(),
      Some(arguments @ Json::Object(_)) => match snapfire_fsr_core::json::to_value(arguments) {
        Value::Map(map) => map,
        _ => ValueMap::default(),
      },
      Some(_) => return Err("`arguments` is an object".to_owned()),
    };
    let answered = match self.natives.call_sync(&tool.module, &tool.method, args.clone()) {
      Some(answered) => answered,
      None => self.natives.call(&tool.module, &tool.method, args).await,
    };
    let answered = match answered {
      Ok(value) => value,
      Err(e) => return Ok(failed(&e.message)),
    };
    let structured = snapfire_fsr_core::json::to_json(&answered).map_err(|e| e.to_string())?;
    let text = serde_json::to_string(&structured).unwrap_or_default();
    let is_error = structured.get("error").and_then(Json::as_str).is_some_and(|e| !e.is_empty());
    let mut answer = json!({ "content": [{ "type": "text", "text": text }], "isError": is_error });
    if structured.is_object() {
      answer["structuredContent"] = structured;
    }
    Ok(answer)
  }
}

fn listed(tool: &Tool) -> Json {
  let mut entry = json!({ "name": tool.name, "inputSchema": tool.input_schema });
  if let Some(description) = &tool.description {
    entry["description"] = json!(description);
  }
  if let Some(output) = &tool.output_schema {
    entry["outputSchema"] = output.clone();
  }
  if let Some(annotations) = &tool.annotations {
    entry["annotations"] = annotations.clone();
  }
  entry
}

fn failed(message: &str) -> Json {
  json!({ "content": [{ "type": "text", "text": message }], "isError": true })
}

fn result(id: Json, result: Json) -> Json {
  json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error(id: Json, code: i64, message: &str) -> Json {
  json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// The stdio transport: one JSON-RPC message per line in, one answer per line out, until `input` ends. A line that is not
/// JSON is answered with a parse error.
pub async fn serve_lines(server: Server, mut input: impl AsyncBufRead + Unpin, mut output: impl AsyncWrite + Unpin) -> std::io::Result<()> {
  let mut line = String::new();
  loop {
    line.clear();
    if input.read_line(&mut line).await? == 0 {
      return Ok(());
    }
    if line.trim().is_empty() {
      continue;
    }
    let answer = match serde_json::from_str::<Json>(&line) {
      Ok(message) => server.answer(message).await,
      Err(e) => Some(error(Json::Null, PARSE_ERROR, &format!("not JSON: {e}"))),
    };
    if let Some(answer) = answer {
      let mut text = serde_json::to_string(&answer).unwrap_or_default();
      text.push('\n');
      output.write_all(text.as_bytes()).await?;
      output.flush().await?;
    }
  }
}

/// Whether a request's `Origin` may reach the HTTP transport: none, or a page on this machine.
pub(crate) fn local_origin(origin: Option<&str>) -> bool {
  let Some(origin) = origin else { return true };
  let rest = origin.strip_prefix("http://").or_else(|| origin.strip_prefix("https://"));
  let Some(rest) = rest else { return false };
  let host = match rest.strip_prefix('[') {
    Some(v6) => v6.split(']').next().unwrap_or_default(),
    None => rest.split(':').next().unwrap_or_default(),
  };
  matches!(host, "localhost" | "127.0.0.1" | "::1")
}

/// Compares a presented token with the configured one in time that does not depend on where they differ.
pub(crate) fn token_matches(presented: &str, expected: &str) -> bool {
  let (a, b) = (presented.as_bytes(), expected.as_bytes());
  if a.len() != b.len() {
    return false;
  }
  a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// The command line over the same tools, for an application's binary to answer with: `tools` lists them and
/// `call <tool> key=value...` calls one, each value read as the tool's input schema types it (a number, `true` or
/// `false`, JSON for an array or an object, the text itself for a string). A call answers its record as indented JSON;
/// a failed one, or a refused command, answers `Err` with what to tell the user.
pub async fn command(server: &Server, args: &[String]) -> Result<String, String> {
  match args.first().map(String::as_str) {
    Some("tools") => Ok(listing(server.tools())),
    Some("call") => {
      let name = args.get(1).ok_or("call names a tool: call <tool> key=value...")?;
      let tool = server.tools().iter().find(|t| &t.name == name).ok_or_else(|| format!("no tool `{name}`; `tools` lists them"))?;
      let arguments = arguments_for(tool, &args[2..])?;
      let answer = server.call(&json!({ "name": name, "arguments": arguments })).await?;
      let text = answer["content"][0]["text"].as_str().unwrap_or_default().to_owned();
      match (answer["isError"].as_bool().unwrap_or(false), answer.get("structuredContent")) {
        (true, _) => Err(text),
        (false, Some(structured)) => Ok(serde_json::to_string_pretty(structured).unwrap_or(text)),
        (false, None) => Ok(text),
      }
    }
    _ => Err("usage: tools | call <tool> key=value...".to_owned()),
  }
}

fn properties(tool: &Tool) -> Vec<(String, Json)> {
  tool.input_schema.get("properties").and_then(Json::as_object).map(|p| p.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default()
}

fn required(tool: &Tool) -> Vec<String> {
  tool.input_schema.get("required").and_then(Json::as_array).map(|r| r.iter().filter_map(Json::as_str).map(str::to_owned).collect()).unwrap_or_default()
}

fn kind(schema: &Json) -> String {
  match schema.get("type") {
    Some(Json::String(t)) => t.clone(),
    Some(Json::Array(types)) => types.iter().filter_map(Json::as_str).find(|t| *t != "null").unwrap_or("json").to_owned(),
    _ => "json".to_owned(),
  }
}

fn listing(tools: &[Tool]) -> String {
  let mut out = String::new();
  for tool in tools {
    let summary = tool.description.as_deref().map(first_sentence).unwrap_or_default();
    out.push_str(&format!("{}  {summary}\n", tool.name));
    let needed = required(tool);
    for (key, schema) in properties(tool) {
      let optional = if needed.contains(&key) { "" } else { "  (optional)" };
      out.push_str(&format!("  {key}=<{}>{optional}\n", kind(&schema)));
    }
  }
  out
}

/// The first paragraph of `text` on one line, up to the end of its first sentence.
fn first_sentence(text: &str) -> String {
  let paragraph = text.split("\n\n").next().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
  match paragraph.find(". ") {
    Some(end) => paragraph[..=end].to_owned(),
    None => paragraph,
  }
}

fn arguments_for(tool: &Tool, pairs: &[String]) -> Result<Json, String> {
  let properties = properties(tool);
  let mut arguments = serde_json::Map::new();
  for pair in pairs {
    let (key, raw) = pair.split_once('=').ok_or_else(|| format!("`{pair}` is not key=value"))?;
    let Some((_, schema)) = properties.iter().find(|(k, _)| k == key) else {
      let keys: Vec<&str> = properties.iter().map(|(k, _)| k.as_str()).collect();
      return Err(format!("{} takes {}", tool.name, and_list(&keys)));
    };
    let value = match kind(schema).as_str() {
      "number" => raw.parse::<f64>().map(|n| json!(n)).map_err(|_| format!("{key} is a number"))?,
      "boolean" => match raw {
        "true" => json!(true),
        "false" => json!(false),
        _ => return Err(format!("{key} is true or false")),
      },
      "string" => json!(raw),
      _ => serde_json::from_str(raw).map_err(|e| format!("{key} is JSON: {e}"))?,
    };
    arguments.insert(key.to_owned(), value);
  }
  if let Some(missing) = required(tool).into_iter().find(|key| !arguments.contains_key(key)) {
    return Err(format!("{} needs {missing}", tool.name));
  }
  Ok(Json::Object(arguments))
}

fn and_list(items: &[&str]) -> String {
  match items {
    [] => "no arguments".to_owned(),
    [one] => (*one).to_owned(),
    [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
  }
}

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
