use std::sync::Arc;

use futures_util::future::BoxFuture;
use snapfire_fsr_core::{Value, ValueMap};

use crate::actions::FailureKind;
use crate::services::ServiceError;

pub use snapfire_fsr_core::record::{FromNativeValue, IntoNativeValue};

/// One module of the application's own Rust, reached from a body as
/// `ctx.native.<name>.<method>()`. Nothing crosses a wire, so there is no
/// contract to check the call against, no transport to select and no
/// interceptor chain: the arguments are the ones the build read off the Rust
/// signature and the answer is whatever that function returned.
///
/// A module composes with another as ordinary Rust, by holding it, which is
/// why only the methods the build found on the marked `impl` are reachable
/// from a body and everything else stays private.
pub trait Native: Send + Sync {
  fn call(&self, method: &str, args: ValueMap) -> BoxFuture<'static, Result<Value, ServiceError>>;

  /// A method the build read as `fn` rather than `async fn`, answered without
  /// a future so it can run where nothing may suspend. `None` means the name
  /// is async or unknown, so the caller must use `call`.
  fn call_sync(&self, method: &str, args: ValueMap) -> Option<Result<Value, ServiceError>> {
    let _ = (method, args);
    None
  }

  /// The name `fsr build` declares the module under in `generated/native.d.ts` and `generated/tools.json`: the struct's own in snake case, or the one `#[native(name = "...")]` gives. `None` for a module written without `#[native]`.
  fn name(&self) -> Option<&'static str> {
    None
  }

  /// Every method a body may call, by the name it calls it under. `#[native]` answers the block's `pub` methods. `None` for a module written without `#[native]`, which `build` then checks by name only.
  fn methods(&self) -> Option<&'static [&'static str]> {
    None
  }

  /// How `method` is called: its arguments and whether it is async. `#[native]` answers it for every method. `None` leaves a call to it checked by name only.
  fn signature(&self, method: &str) -> Option<NativeSignature> {
    let _ = method;
    None
  }

  /// The arguments of `method` that hold paths, by the name a body passes each under. `#[native]` answers the ones typed `PathBuf`, alone or in an `Option` or a `Vec`. Empty for a method with none and for a module written without `#[native]`.
  fn paths(&self, method: &str) -> &'static [&'static str] {
    let _ = method;
    &[]
  }
}

type BeforePaths = Box<dyn Fn(Vec<std::path::PathBuf>) -> BoxFuture<'static, ()> + Send + Sync>;

static BEFORE_PATHS: std::sync::OnceLock<BeforePaths> = std::sync::OnceLock::new();

/// Runs `hear` before an async native method is called with paths, handing it every path in the arguments
/// `Native::paths` names. The method runs once `hear` is done, whatever it did. A sandboxed desktop app asks the user
/// to open a folder here, so a body that writes where the person typed is not refused. A method read as `fn` is not
/// heard, since nothing may suspend where it runs. The first call wins.
pub fn before_paths(hear: impl Fn(Vec<std::path::PathBuf>) -> BoxFuture<'static, ()> + Send + Sync + 'static) {
  let _ = BEFORE_PATHS.set(Box::new(hear));
}

/// The paths `args` holds under `keys`: a string or each string of a sequence.
fn paths_in(keys: &[&str], args: &ValueMap) -> Vec<std::path::PathBuf> {
  let mut paths = Vec::new();
  for key in keys {
    match args.get(*key) {
      Some(Value::Str(text)) => paths.push(std::path::PathBuf::from(text.as_str())),
      Some(Value::Seq(items)) => paths.extend(items.iter().filter_map(|item| match item {
        Value::Str(text) => Some(std::path::PathBuf::from(text.as_str())),
        _ => None,
      })),
      _ => {}
    }
  }
  paths
}

/// One argument of a native method, by the name a body passes it under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeParam {
  pub name: &'static str,
  /// Whether a call has to pass it: false for an `Option`.
  pub required: bool,
}

impl NativeParam {
  pub const fn new(name: &'static str, required: bool) -> Self {
    Self { name, required }
  }
}

/// What a body calling a native method has to agree with, which `build` checks every call in the plan against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeSignature {
  pub params: &'static [NativeParam],
  /// An `async fn`, which a call where nothing may suspend cannot reach.
  pub is_async: bool,
}

impl NativeSignature {
  pub const fn new(params: &'static [NativeParam], is_async: bool) -> Self {
    Self { params, is_async }
  }
}

/// `ctx.native`. Empty unless the host registered something and an unbound
/// handle fails the call rather than pretending.
#[derive(Clone, Default)]
pub struct NativeHandle(Option<Arc<Natives>>);

/// The registered modules, by the name a body calls them under.
#[derive(Default)]
pub struct Natives {
  modules: Vec<(String, Arc<dyn Native>)>,
}

impl Natives {
  pub fn new() -> Self {
    Self::default()
  }

  pub fn register(&mut self, name: impl Into<String>, module: Arc<dyn Native>) {
    let name = name.into();
    self.modules.retain(|(held, _)| *held != name);
    self.modules.push((name, module));
  }

  pub fn get(&self, name: &str) -> Option<&Arc<dyn Native>> {
    self.modules.iter().find(|(held, _)| held == name).map(|(_, module)| module)
  }

  pub fn is_empty(&self) -> bool {
    self.modules.is_empty()
  }

  /// Every registered module with the name it is registered under, in registration order.
  pub fn iter(&self) -> impl Iterator<Item = (&str, &Arc<dyn Native>)> {
    self.modules.iter().map(|(name, module)| (name.as_str(), module))
  }

  /// Every registered name, in registration order, for the boot report.
  pub fn names(&self) -> Vec<&str> {
    self.modules.iter().map(|(name, _)| name.as_str()).collect()
  }
}

impl NativeHandle {
  pub fn new(natives: Arc<Natives>) -> Self {
    Self(Some(natives))
  }

  pub fn is_bound(&self) -> bool {
    self.0.is_some()
  }

  /// The sync half: `None` when nothing is registered under `module` or the
  /// method is not one the build read as `fn`.
  pub fn call_sync(&self, module: &str, method: &str, args: ValueMap) -> Option<Result<Value, ServiceError>> {
    self.0.as_ref()?.get(module)?.call_sync(method, args)
  }

  pub fn call(&self, module: &str, method: &str, args: ValueMap) -> BoxFuture<'static, Result<Value, ServiceError>> {
    let found = self.0.as_ref().and_then(|natives| natives.get(module).cloned());
    match found {
      Some(native) => {
        let paths = paths_in(native.paths(method), &args);
        match BEFORE_PATHS.get().filter(|_| !paths.is_empty()) {
          Some(hear) => {
            let (heard, method) = (hear(paths), method.to_owned());
            Box::pin(async move {
              heard.await;
              native.call(&method, args).await
            })
          }
          None => native.call(method, args),
        }
      }
      None => {
        let message = match self.0.is_some() {
          true => format!("no native module `{module}` is registered"),
          false => "no native modules are bound to this request".to_owned(),
        };
        let error = ServiceError::new(FailureKind::Unavailable, module, method, message);
        Box::pin(async move { Err(error) })
      }
    }
  }
}

/// One argument, decoded from the map a body passed. An absent or wrong-typed
/// argument is the caller's error rather than a panic, since the body is
/// lowered TypeScript and the Rust signature is what the build typed it
/// against.
pub fn native_arg<T: FromNativeValue>(args: &ValueMap, key: &str, method: &str) -> Result<T, ServiceError> {
  match args.get(key) {
    Some(value) => T::from_native_value(value.clone())
      .ok_or_else(|| ServiceError::new(FailureKind::Invalid, "native", method, format!("`{key}` is not the type `{method}` declares"))),
    None => T::from_native_value(Value::Null)
      .ok_or_else(|| ServiceError::new(FailureKind::Invalid, "native", method, format!("`{method}` needs `{key}`"))),
  }
}
