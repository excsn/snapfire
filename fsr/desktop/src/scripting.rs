//! AppleScript: the `#[mcp]` tools as the commands of the scripting dictionary `fsr package` writes, answered by
//! `snapfire_fsr_host::mcp::SCRIPT_COMMAND_CLASS`, which this module registers with the Objective-C runtime.

use std::sync::OnceLock;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{ClassType, define_class};
use objc2_foundation::{NSNumber, NSScriptCommand, NSString};
use serde_json::Value as Json;
use snapfire_fsr_host::mcp::{self, ScriptKind};

/// What the commands call: the window's host's MCP server and the runtime its calls run on.
static SERVING: OnceLock<(mcp::Server, tokio::runtime::Handle)> = OnceLock::new();

/// The AppleScript error a refused command raises, `errAEEventFailed`.
const COMMAND_FAILED: isize = -10000;

define_class!(
  // SAFETY: NSScriptCommand may be subclassed to override performDefaultImplementation, and the class has no Drop.
  #[unsafe(super(NSScriptCommand))]
  #[name = "FSRToolCommand"]
  struct ToolCommand;

  impl ToolCommand {
    #[unsafe(method_id(performDefaultImplementation))]
    fn perform(&self) -> Option<Retained<AnyObject>> {
      match self.answer() {
        Ok(text) => Some(Retained::into_super(Retained::into_super(NSString::from_str(&text)))),
        Err(why) => {
          self.setScriptErrorNumber(COMMAND_FAILED);
          self.setScriptErrorString(Some(&NSString::from_str(&why)));
          None
        }
      }
    }
  }
);

impl ToolCommand {
  /// Calls the tool the command names with the script's arguments, on the window's thread: the script waits for the
  /// answer and so does the window.
  fn answer(&self) -> Result<String, String> {
    let (server, runtime) = SERVING.get().ok_or("the window serves no tools")?;
    let name = self.commandDescription().commandName().to_string();
    let commands = mcp::script_commands(server.tools());
    let command = commands.iter().find(|c| c.name == name).ok_or_else(|| format!("no command `{name}`"))?;
    let mut arguments = serde_json::Map::new();
    if let Some(given) = self.evaluatedArguments() {
      for parameter in &command.parameters {
        let Some(value) = given.objectForKey(&NSString::from_str(&parameter.key)) else { continue };
        arguments.insert(parameter.key.clone(), json_of(&value, parameter.kind)?);
      }
    }
    runtime.block_on(mcp::script_call(server, &name, arguments))
  }
}

fn json_of(value: &AnyObject, kind: ScriptKind) -> Result<Json, String> {
  if let Some(number) = value.downcast_ref::<NSNumber>() {
    return Ok(match kind {
      ScriptKind::Boolean => Json::Bool(number.boolValue()),
      _ => serde_json::Number::from_f64(number.doubleValue()).map(Json::Number).unwrap_or(Json::Null),
    });
  }
  let Some(text) = value.downcast_ref::<NSString>() else { return Err("a parameter is text, a number or a boolean".to_owned()) };
  let text = text.to_string();
  match kind {
    ScriptKind::Json => serde_json::from_str(&text).map_err(|e| format!("a parameter is JSON: {e}")),
    _ => Ok(Json::String(text)),
  }
}

/// Registers the command class over `server`. The first call wins; a window opens once per process.
pub(crate) fn install(server: mcp::Server, runtime: tokio::runtime::Handle) {
  if server.tools().is_empty() {
    return;
  }
  let _ = SERVING.set((server, runtime));
  let _ = ToolCommand::class();
}
