//! The native methods a build marked `#[tool]`, offered to everything outside the application: an AI client over MCP
//! (`mcp`), AppleScript and Shortcuts (`script`) and the binary's own command line (`command`). A call goes to the same
//! `Native` a body's `ctx.native` call reaches.

use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use snapfire_fsr_core::{Value, ValueMap};
use snapfire_fsr_runtime::{NativeHandle, Natives};

pub mod mcp;

/// How `/__fsr/mcp` is served over HTTP.
#[derive(Clone)]
pub(crate) enum Http {
  Off,
  /// The bearer token a client sends.
  Token(String),
  /// `http` on with no token. Stdio and the command line still work; a mode that serves HTTP refuses to start.
  Untokened,
}

impl Http {
  pub(crate) fn of(section: &crate::config::ToolsSection) -> Self {
    match (section.http, section.token.as_deref().filter(|t| !t.trim().is_empty())) {
      (false, _) => Http::Off,
      (true, Some(token)) => Http::Token(token.to_owned()),
      (true, None) => Http::Untokened,
    }
  }
}

pub(crate) const UNTOKENED: &str = "tools.http serves native methods to anything that can reach the port, so it needs tools.token, the bearer token a client sends";
pub mod reach;
pub mod script;

pub use reach::{Asked, Asking, Reach, Reaches, asks, folder_needed, on_denied, reach, reaches};

/// `work` run on a thread that may block, so a tool's encode or file walk does not hold up the async runtime. A panic
/// in `work` answers `Err` with tokio's message for it.
pub async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
  tokio::task::spawn_blocking(work).await.map_err(|e| e.to_string())
}

/// Where `fsr build` writes the tools, under the application directory.
pub const TOOLS_FILE: &str = "generated/tools.json";

/// One tool as `generated/tools.json` lists it: what the client is shown and the native method that answers it.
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

/// One chapter of the usage guide `[tools] guide` names: a `##` or `###` heading and the text under it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chapter {
  pub title: String,
  pub text: String,
}

/// The chapter the guide ends with, listing the tools, when the guide has none of that name.
pub const TOOLS_CHAPTER: &str = "Tools";

/// The name of the tool that answers the guide. A native tool is always `<module>_<method>`, so none can take it.
pub const GUIDE_TOOL: &str = "guide";

/// `markdown`'s `##` and `###` headings with the text under each, up to the next one. A heading inside a fenced block
/// is text. What comes before the first heading is left out.
pub fn guide_chapters(markdown: &str) -> Vec<Chapter> {
  let mut chapters: Vec<Chapter> = Vec::new();
  let mut fenced = false;
  for line in markdown.lines() {
    if line.trim_start().starts_with("```") {
      fenced = !fenced;
    }
    let heading = if fenced { None } else { line.strip_prefix("### ").or_else(|| line.strip_prefix("## ")) };
    match (heading, chapters.last_mut()) {
      (Some(title), _) => chapters.push(Chapter { title: title.trim().to_owned(), text: String::new() }),
      (None, Some(chapter)) => {
        chapter.text.push_str(line);
        chapter.text.push('\n');
      }
      (None, None) => {}
    }
  }
  for chapter in &mut chapters {
    chapter.text = chapter.text.trim().to_owned();
  }
  chapters
}

#[derive(Debug, Default, Deserialize)]
struct Manifest {
  #[serde(default)]
  tools: Vec<Tool>,
  #[serde(default)]
  guide: Vec<Chapter>,
}

fn read_manifest(app: &Path) -> Result<Manifest, String> {
  let path = app.join(TOOLS_FILE);
  match std::fs::read_to_string(&path) {
    Ok(text) => serde_json::from_str::<Manifest>(&text).map_err(|e| format!("{}: {e}", path.display())),
    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Manifest::default()),
    Err(e) => Err(format!("{}: {e}", path.display())),
  }
}

/// The tools in `app`'s `TOOLS_FILE`. A missing file is no tools; one that does not parse is an error naming it.
pub fn read_tools(app: &Path) -> Result<Vec<Tool>, String> {
  read_manifest(app).map(|m| m.tools)
}

/// The guide's chapters in `app`'s `TOOLS_FILE`, none when the build wrote no guide.
pub fn read_guide(app: &Path) -> Result<Vec<Chapter>, String> {
  read_manifest(app).map(|m| m.guide)
}

/// The name of the tool that answers what the application reaches, offered once `reaches` was called.
pub const FOLDERS_TOOL: &str = "folders";

fn folders_tool(app: &str) -> Tool {
  Tool {
    name: FOLDERS_TOOL.to_owned(),
    module: String::new(),
    method: String::new(),
    description: Some(format!("The folders and files {app} can read and write now. A path outside them is refused until the user opens its folder in {app}'s window.")),
    input_schema: json!({ "type": "object", "properties": {} }),
    output_schema: None,
    annotations: Some(json!({ "readOnlyHint": true })),
  }
}

/// The name of the tool that asks the user to open folders, offered once `asks` was called.
pub const FOLDERS_REQUEST_TOOL: &str = "folders_request";

fn folders_request_tool(app: &str) -> Tool {
  Tool {
    name: FOLDERS_REQUEST_TOOL.to_owned(),
    module: String::new(),
    method: String::new(),
    description: Some(format!(
      "Asks the user to let {app} read and write the files and folders in `paths`, which may not be written yet. {app} shows its folder chooser at each folder it cannot reach and waits for the user. Answers `granted` with the paths it can use now and `missing` with the ones the user did not open."
    )),
    input_schema: json!({
      "type": "object",
      "properties": {
        "paths": { "type": "array", "items": { "type": "string" }, "description": "The files and folders to work in, as absolute paths." },
        "reason": { "type": "string", "description": "A few words the user reads in the chooser, saying what the folder is for." }
      },
      "required": ["paths"]
    }),
    output_schema: None,
    annotations: None,
  }
}

fn guide_tool() -> Tool {
  Tool {
    name: GUIDE_TOOL.to_owned(),
    module: String::new(),
    method: String::new(),
    description: Some("The usage guide. With no `chapter`, its chapter titles. With a title, that chapter's text.".to_owned()),
    input_schema: json!({ "type": "object", "properties": { "chapter": { "type": "string", "description": "A chapter title as the list gives it; case is ignored." } } }),
    output_schema: None,
    annotations: Some(json!({ "readOnlyHint": true })),
  }
}

/// The tools of one application and the natives that answer them. Cheap to clone.
#[derive(Clone)]
pub struct Server {
  tools: Arc<Vec<Tool>>,
  guide: Arc<Vec<Chapter>>,
  natives: NativeHandle,
  name: String,
  version: String,
  instructions: Option<String>,
  window: bool,
}

impl Server {
  /// `name`, `version` and `instructions` are what an MCP client is told about the server.
  pub fn new(tools: Vec<Tool>, natives: Arc<Natives>, name: impl Into<String>, version: impl Into<String>, instructions: Option<String>) -> Self {
    Server { tools: Arc::new(tools), guide: Arc::new(Vec::new()), natives: NativeHandle::new(natives), name: name.into(), version: version.into(), instructions, window: false }
  }

  /// Whether the application has a window, where a refused path argument tells the user to open its folder.
  pub fn in_window(mut self, window: bool) -> Self {
    self.window = window;
    self
  }

  /// The usage guide's chapters, answered by the `guide` tool when there is at least one.
  pub fn with_guide(mut self, guide: Vec<Chapter>) -> Self {
    self.guide = Arc::new(guide);
    self
  }

  /// The native methods marked `#[tool]`, without the `guide` tool.
  pub fn tools(&self) -> &[Tool] {
    &self.tools
  }

  /// What a client is offered: the native tools, then `folders` for an application that said what it reaches and
  /// `guide` when there is a guide.
  pub fn offered(&self) -> Vec<Tool> {
    let mut offered = self.tools.as_ref().clone();
    if reach::says() {
      offered.push(folders_tool(&self.name));
    }
    if reach::can_ask() {
      offered.push(folders_request_tool(&self.name));
    }
    if !self.guide.is_empty() {
      offered.push(guide_tool());
    }
    offered
  }

  /// The instructions a client is told on connecting, with a line pointing to `folders` for an application that said
  /// what it reaches and one pointing to `guide` when there is a guide.
  pub fn instructions(&self) -> Option<String> {
    let app = &self.name;
    let folders = reach::says().then(|| match reach::can_ask() {
      true => format!("`folders` lists the folders and files {app} can read and write. To work anywhere else, call `{FOLDERS_REQUEST_TOOL}` with the paths you need: {app} asks the user to open their folders."),
      false => format!("`folders` lists the folders and files {app} can read and write. Work in them unless the user opens another folder in {app}'s window."),
    });
    let guide = (!self.guide.is_empty()).then(|| "`guide` answers the usage guide by chapter.".to_owned());
    let parts: Vec<String> = [self.instructions.clone(), folders, guide].into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join("\n\n"))
  }

  fn folders(&self, reaches: reach::Reaches) -> Json {
    let app = &self.name;
    let shown = |paths: &[std::path::PathBuf]| paths.iter().map(|path| path.display().to_string()).collect::<Vec<_>>();
    let note = match (reaches.folders.is_empty() && reaches.files.is_empty(), reach::can_ask()) {
      (true, true) => format!("{app} cannot reach any folder yet. Call `{FOLDERS_REQUEST_TOOL}` with the paths you need."),
      (false, true) => format!("Work in these. To use another folder, call `{FOLDERS_REQUEST_TOOL}` with the paths you need."),
      (true, false) => format!("{app} cannot reach any folder yet. Ask the user to open one in {app}'s window."),
      (false, false) => format!("Work in these. To use another folder, ask the user to open it in {app}'s window."),
    };
    answered(json!({ "folders": shown(&reaches.folders), "files": shown(&reaches.files), "note": note }))
  }

  /// Asks the user for the folders of the paths this process cannot use, then answers which paths it can use now.
  async fn request(&self, arguments: Option<&Json>) -> Json {
    let app = &self.name;
    let paths: Vec<std::path::PathBuf> = arguments.and_then(|a| a.get("paths")).and_then(Json::as_array).map(|paths| paths.iter().filter_map(Json::as_str).map(std::path::PathBuf::from).collect()).unwrap_or_default();
    if paths.is_empty() {
      return failed("`paths` lists at least one file or folder to ask for");
    }
    let reason = arguments.and_then(|a| a.get("reason")).and_then(Json::as_str).map(str::trim).filter(|reason| !reason.is_empty()).map(str::to_owned);
    let (_, missing, folders) = reach::sorted(&paths);
    if !missing.is_empty()
      && let Err(why) = reach::ask(reach::Asked { folders, paths: missing, reason }).await
    {
      return failed(&why);
    }
    let (granted, missing, folders) = reach::sorted(&paths);
    let shown = |paths: &[std::path::PathBuf]| paths.iter().map(|path| path.display().to_string()).collect::<Vec<_>>();
    let note = match folders.is_empty() {
      true => format!("{app} can use every one of these now."),
      false => format!("The user did not open {}. Work in what `{FOLDERS_TOOL}` lists or ask them why.", reach::named(&folders)),
    };
    answered(json!({ "granted": shown(&granted), "missing": shown(&missing), "note": note }))
  }

  /// The guide's chapters and then `Tools`, every offered tool with its arguments as the command line lists them,
  /// unless the guide has a chapter of that name.
  fn chapters(&self) -> Vec<Chapter> {
    let mut chapters = self.guide.as_ref().clone();
    if !chapters.iter().any(|c| c.title.eq_ignore_ascii_case(TOOLS_CHAPTER)) {
      chapters.push(Chapter { title: TOOLS_CHAPTER.to_owned(), text: listing(&self.offered()).trim_end().to_owned() });
    }
    chapters
  }

  fn guide(&self, arguments: Option<&Json>) -> Json {
    let chapters = self.chapters();
    let asked = arguments.and_then(|a| a.get("chapter")).and_then(Json::as_str).map(str::trim).unwrap_or_default();
    if asked.is_empty() {
      return answered(json!({ "chapters": chapters.iter().map(|c| &c.title).collect::<Vec<_>>() }));
    }
    match chapters.iter().find(|c| c.title.eq_ignore_ascii_case(asked)) {
      Some(chapter) => answered(json!({ "chapter": chapter.title, "text": chapter.text })),
      None => failed(&format!("no chapter named {asked}; the chapters are {}", chapters.iter().map(|c| c.title.as_str()).collect::<Vec<_>>().join(", "))),
    }
  }

  /// A call of `tool` with `arguments`, answered as MCP's call result.
  pub async fn call_tool(&self, tool: &str, arguments: Json) -> Result<Json, String> {
    self.call(&json!({ "name": tool, "arguments": arguments })).await
  }

  /// A tool's answer. A record with a non-empty `error` string and a call the method refused are both `isError` results,
  /// which the model reads; an unknown tool is a protocol error.
  async fn call(&self, params: &Json) -> Result<Json, String> {
    let name = params.get("name").and_then(Json::as_str).ok_or("tools/call names the tool in `name`")?;
    if name == GUIDE_TOOL && !self.guide.is_empty() {
      return Ok(self.guide(params.get("arguments")));
    }
    if name == FOLDERS_TOOL
      && let Some(reaches) = reach::refreshed()
    {
      return Ok(self.folders(reaches));
    }
    if name == FOLDERS_REQUEST_TOOL && reach::can_ask() {
      return Ok(self.request(params.get("arguments")).await);
    }
    let tool = self.tools.iter().find(|t| t.name == name).ok_or_else(|| format!("no tool `{name}`"))?;
    let args = match params.get("arguments") {
      None | Some(Json::Null) => ValueMap::default(),
      Some(arguments @ Json::Object(_)) => match snapfire_fsr_core::json::to_value(arguments) {
        Value::Map(map) => map,
        _ => ValueMap::default(),
      },
      Some(_) => return Err("`arguments` is an object".to_owned()),
    };
    let mut paths = Vec::new();
    reach::path_arguments(&tool.input_schema, params.get("arguments").unwrap_or(&Json::Null), &mut paths);
    if let Some(why) = reach::refusal(&paths, &self.name, self.window) {
      return Ok(failed(&why));
    }
    let answered = match self.natives.call_sync(&tool.module, &tool.method, args.clone()) {
      Some(answered) => answered,
      None => self.natives.call(&tool.module, &tool.method, args).await,
    };
    let answered = match answered {
      Ok(value) => value,
      Err(e) => return Ok(failed(&e.message)),
    };
    let structured = snapfire_fsr_core::json::to_json(&answered).map_err(|e| e.to_string())?;
    Ok(self::answered(structured))
  }
}

/// A call result carrying `structured` as text and, for an object, as structured content. A non-empty `error` string
/// makes it an `isError` result.
fn answered(structured: Json) -> Json {
  let text = serde_json::to_string(&structured).unwrap_or_default();
  let is_error = structured.get("error").and_then(Json::as_str).is_some_and(|e| !e.is_empty());
  let mut answer = json!({ "content": [{ "type": "text", "text": text }], "isError": is_error });
  if structured.is_object() {
    answer["structuredContent"] = structured;
  }
  answer
}

fn failed(message: &str) -> Json {
  json!({ "content": [{ "type": "text", "text": message }], "isError": true })
}

/// The command line over the same tools, for an application's binary to answer with: `tools` lists them and
/// `call <tool> key=value...` calls one, each value read as the tool's input schema types it (a number, `true` or
/// `false`, JSON for an array or an object, the text itself for a string). A call answers its record as indented JSON;
/// a failed one, or a refused command, answers `Err` with what to tell the user.
pub async fn command(server: &Server, args: &[String]) -> Result<String, String> {
  match args.first().map(String::as_str) {
    Some("tools") => Ok(listing(&server.offered())),
    Some("call") => {
      let name = args.get(1).ok_or("call names a tool: call <tool> key=value...")?;
      let offered = server.offered();
      let tool = offered.iter().find(|t| &t.name == name).ok_or_else(|| format!("no tool `{name}`; `tools` lists them"))?;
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
