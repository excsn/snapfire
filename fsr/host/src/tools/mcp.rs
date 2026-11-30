//! MCP, the Model Context Protocol: the tools offered to an AI client over stdio or at `/__fsr/mcp`.

use serde_json::{Value as Json, json};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};

use super::{Server, Tool};

/// The protocol versions this server speaks, newest first. A client asking for another is answered with the first.
pub const PROTOCOL_VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// The path the HTTP transport answers at.
pub const ROUTE: &str = "/__fsr/mcp";

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

impl Server {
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
      "tools/list" => result(id, json!({ "tools": self.offered().iter().map(listed).collect::<Vec<_>>() })),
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
    if let Some(instructions) = self.instructions() {
      answer["instructions"] = json!(instructions);
    }
    answer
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
