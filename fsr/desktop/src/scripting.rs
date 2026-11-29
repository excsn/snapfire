//! AppleScript: the `#[tool]` tools as the commands of the scripting dictionary `fsr package` writes, answered by
//! `snapfire_fsr_host::tools::script::SCRIPT_COMMAND_CLASS`, which this module registers with the Objective-C runtime.

use std::sync::OnceLock;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{ClassType, define_class};
use objc2_foundation::{NSNumber, NSScriptCommand, NSString};
use serde_json::Value as Json;
use snapfire_fsr_host::tools::{self, script::{self, ScriptKind}};

/// What the commands call: the window's host's tools and the runtime its calls run on.
static SERVING: OnceLock<(tools::Server, tokio::runtime::Handle)> = OnceLock::new();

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
    let commands = script::script_commands(server.tools());
    let command = commands.iter().find(|c| c.name == name).ok_or_else(|| format!("no command `{name}`"))?;
    let mut arguments = serde_json::Map::new();
    if let Some(given) = self.evaluatedArguments() {
      for parameter in &command.parameters {
        let Some(value) = given.objectForKey(&NSString::from_str(&parameter.key)) else { continue };
        arguments.insert(parameter.key.clone(), json_of(&value, parameter.kind)?);
      }
    }
    runtime.block_on(script::script_call(server, &name, arguments))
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

/// Whether the window serves `#[tool]` tools, so its menu offers their AI client setup.
pub(crate) fn has_tools() -> bool {
  SERVING.get().is_some()
}

/// Registers the command class over `server`. The first call wins; a window opens once per process.
pub(crate) fn install(server: tools::Server, runtime: tokio::runtime::Handle) {
  if server.tools().is_empty() {
    return;
  }
  let _ = SERVING.set((server, runtime));
  let _ = ToolCommand::class();
}

/// What a Shortcuts action `fsr package` compiled into the binary calls: the tool `tool` with the JSON object
/// `arguments`, answered as JSON `{"ok": bool, "text": string}` that `fsr_intent_free` releases.
///
/// # Safety
///
/// Both pointers are NUL-terminated UTF-8 that outlive the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fsr_intent_call(tool: *const std::ffi::c_char, arguments: *const std::ffi::c_char) -> *mut std::ffi::c_char {
  // SAFETY: the caller passes NUL-terminated strings.
  let (tool, arguments) = unsafe { (std::ffi::CStr::from_ptr(tool).to_string_lossy().into_owned(), std::ffi::CStr::from_ptr(arguments).to_string_lossy().into_owned()) };
  let answered = intent_call(&tool, &arguments);
  let reply = match answered {
    Ok(text) => serde_json::json!({ "ok": true, "text": text }),
    Err(text) => serde_json::json!({ "ok": false, "text": text }),
  };
  std::ffi::CString::new(reply.to_string()).map_or(std::ptr::null_mut(), std::ffi::CString::into_raw)
}

/// Releases an answer of `fsr_intent_call`.
///
/// # Safety
///
/// `text` is null or a pointer `fsr_intent_call` returned, released once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fsr_intent_free(text: *mut std::ffi::c_char) {
  if !text.is_null() {
    // SAFETY: made by `CString::into_raw` in `fsr_intent_call`.
    drop(unsafe { std::ffi::CString::from_raw(text) });
  }
}

fn intent_call(tool: &str, arguments: &str) -> Result<String, String> {
  let (server, runtime) = SERVING.get().ok_or("the app's window has not started its tools")?;
  let arguments: Json = serde_json::from_str(arguments).map_err(|e| format!("arguments: {e}"))?;
  let answer = runtime.block_on(server.call_tool(tool, arguments))?;
  let text = answer["content"][0]["text"].as_str().unwrap_or_default().to_owned();
  match answer["isError"].as_bool().unwrap_or(false) {
    true => Err(text),
    false => Ok(text),
  }
}
