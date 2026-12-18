//! `generated/tools.json`: the `#[tool]` methods of the `#[native]` impls as tools, with schemas read from their signatures.

use std::path::PathBuf;

use serde_json::{Value, json};
use snapfire_fsr_cli::native;

fn src(name: &str, text: &str) -> PathBuf {
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-tools-file-{name}-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  std::fs::create_dir_all(&dir).unwrap();
  std::fs::write(dir.join("lib.rs"), text).unwrap();
  dir
}

const IMAGES: &str = r#"
pub enum Fit { Contain, Cover }

pub struct Size {
  pub width: f64,
  /// Pixels down.
  pub height: f64,
}

pub struct Shrunk {
  pub path: String,
  pub sizes: Vec<Size>,
  pub fit: Fit,
  pub note: Option<String>,
  pub error: String,
}

pub struct Images;

#[native]
impl Images {
  /// Shrinks the image at `path`.
  ///
  /// `target` is -1 for none.
  #[tool(read_only)]
  pub async fn shrink(&self, path: String, target: f64, tags: Vec<String>, strict: bool, limit: Option<u32>) -> Shrunk {
    todo!()
  }

  #[tool(destructive, idempotent)]
  pub fn replace_all(&self) -> bool {
    todo!()
  }

  pub async fn private_to_the_page(&self) -> String {
    todo!()
  }
}
"#;

fn tools(dir: &std::path::Path) -> Vec<Value> {
  let text = native::tools_file(&native::read(dir).unwrap());
  let manifest: Value = serde_json::from_str(&text).unwrap();
  manifest["tools"].as_array().unwrap().clone()
}

#[test]
fn a_marked_method_is_a_tool_named_after_its_module_and_described_by_its_doc() {
  let tools = tools(&src("names", IMAGES));
  let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
  assert_eq!(names, ["images_shrink", "images_replace_all"], "an unmarked method is left out");
  assert_eq!(tools[0]["module"], "images");
  assert_eq!(tools[0]["method"], "shrink");
  assert_eq!(tools[1]["method"], "replaceAll", "the method by the name the dispatcher answers to");
  assert_eq!(tools[0]["description"], "Shrinks the image at `path`.\n\n`target` is -1 for none.");
  assert_eq!(tools[0]["annotations"], json!({"readOnlyHint": true}));
  assert_eq!(tools[1]["annotations"], json!({"readOnlyHint": false, "destructiveHint": true, "idempotentHint": true}));
}

#[test]
fn the_input_schema_takes_each_argument_by_its_camel_case_name() {
  let tools = tools(&src("input", IMAGES));
  assert_eq!(
    tools[0]["inputSchema"],
    json!({
      "type": "object",
      "properties": {
        "path": {"type": "string"},
        "target": {"type": "number"},
        "tags": {"type": "array", "items": {"type": "string"}},
        "strict": {"type": "boolean"},
        "limit": {"type": ["number", "null"]}
      },
      "required": ["path", "target", "tags", "strict"]
    })
  );
  assert_eq!(tools[1]["inputSchema"], json!({"type": "object", "properties": {}}));
}

#[test]
fn the_output_schema_spells_out_a_record_and_a_plain_answer_has_none() {
  let tools = tools(&src("output", IMAGES));
  let output = &tools[0]["outputSchema"];
  assert_eq!(output["type"], "object");
  assert_eq!(output["properties"]["sizes"]["items"]["properties"]["height"], json!({"type": "number", "description": "Pixels down."}));
  let arm = |tag: &str| json!({"type": "object", "properties": {"tag": {"const": tag}}, "required": ["tag"]});
  assert_eq!(output["properties"]["fit"], json!({"oneOf": [arm("contain"), arm("cover")]}), "an enum crosses as its tagged union");
  assert_eq!(output["properties"]["note"], json!({"type": ["string", "null"]}));
  assert_eq!(output["required"], json!(["path", "sizes", "fit", "note", "error"]));
  assert!(tools[1].get("outputSchema").is_none(), "MCP structured output is an object, so a bool has no schema: {}", tools[1]);
}

#[test]
fn an_app_with_no_marked_method_writes_an_empty_list() {
  let dir = src("none", "pub struct Plain;\n\n#[native]\nimpl Plain {\n  pub fn one(&self) -> String {\n    todo!()\n  }\n}\n");
  assert!(tools(&dir).is_empty());
}

#[test]
fn a_path_argument_or_field_is_a_string_in_the_path_format() {
  let dir = src(
    "paths",
    r#"
pub struct Job {
  pub sprites: Vec<std::path::PathBuf>,
  pub name: String,
}

pub struct Packer;

#[native]
impl Packer {
  #[tool]
  pub async fn pack(&self, job: Job, out: PathBuf, also: Option<PathBuf>) -> String {
    todo!()
  }
}
"#,
  );
  let schema = &tools(&dir)[0]["inputSchema"];
  assert_eq!(schema["properties"]["out"], json!({"type":"string","format":"path"}));
  assert_eq!(schema["properties"]["also"], json!({"type":["string","null"],"format":"path"}));
  assert_eq!(schema["properties"]["job"]["properties"]["sprites"], json!({"type":"array","items":{"type":"string","format":"path"}}));
  assert_eq!(schema["properties"]["job"]["properties"]["name"], json!({"type":"string"}));
}

#[test]
fn a_method_with_a_raw_name_is_a_tool_named_without_the_raw_mark() {
  let raw = "pub struct Looks;\n\n#[native]\nimpl Looks {\n  /// Matches two looks.\n  #[tool(destructive)]\n  pub async fn r#match(&self, name: String) -> bool {\n    todo!()\n  }\n}\n";
  let tools = tools(&src("raw", raw));
  assert_eq!(tools[0]["name"], "looks_match");
  assert_eq!(tools[0]["method"], "match");
}
