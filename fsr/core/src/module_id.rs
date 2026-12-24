use std::fmt;
use std::str::FromStr;

/// Source path plus export name, `components/ServerChart.tsx#default`.
/// The content hash lives in the build manifest, never here.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub struct ModuleId {
  pub path: String,
  pub export: String,
}

impl ModuleId {
  pub fn new(path: impl Into<String>, export: impl Into<String>) -> Self {
    Self { path: path.into(), export: export.into() }
  }
}

impl fmt::Display for ModuleId {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    write!(f, "{}#{}", self.path, self.export)
  }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseModuleIdError;

impl fmt::Display for ParseModuleIdError {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str("module id must be `path#export` with a non-empty path and export")
  }
}

impl std::error::Error for ParseModuleIdError {}

impl FromStr for ModuleId {
  type Err = ParseModuleIdError;

  fn from_str(s: &str) -> Result<Self, Self::Err> {
    let (path, export) = s.rsplit_once('#').ok_or(ParseModuleIdError)?;
    if path.is_empty() || export.is_empty() {
      return Err(ParseModuleIdError);
    }
    Ok(Self::new(path, export))
  }
}

/// A function the build lowered: the file that defines it, its path in that
/// file and a hash of its lowered body. The path is the export's name for an
/// exported function, the binding's name for one the module does not export
/// and the dotted path down an object for a function held in one,
/// `format.price`. A change to the body changes `fingerprint`; a change
/// elsewhere in the file leaves it as it was.
///
/// Spelled `path#function@fingerprint`, the fingerprint in sixteen hex digits:
/// `src/lib/format.ts#format.price@00c0ffee00c0ffee`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub struct FunctionId {
  pub module: String,
  pub path: String,
  pub fingerprint: u64,
}

impl FunctionId {
  pub fn new(module: impl Into<String>, path: impl Into<String>, fingerprint: u64) -> Self {
    Self { module: module.into(), path: path.into(), fingerprint }
  }
}

impl fmt::Display for FunctionId {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    write!(f, "{}#{}@{:016x}", self.module, self.path, self.fingerprint)
  }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseFunctionIdError;

impl fmt::Display for ParseFunctionIdError {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str("function id must be `path#function@fingerprint` with a non-empty path and function and a fingerprint of sixteen hex digits")
  }
}

impl std::error::Error for ParseFunctionIdError {}

impl FromStr for FunctionId {
  type Err = ParseFunctionIdError;

  fn from_str(s: &str) -> Result<Self, Self::Err> {
    let (named, hex) = s.rsplit_once('@').ok_or(ParseFunctionIdError)?;
    if hex.len() != 16 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
      return Err(ParseFunctionIdError);
    }
    let fingerprint = u64::from_str_radix(hex, 16).map_err(|_| ParseFunctionIdError)?;
    let (module, path) = named.rsplit_once('#').ok_or(ParseFunctionIdError)?;
    if module.is_empty() || path.is_empty() {
      return Err(ParseFunctionIdError);
    }
    Ok(Self::new(module, path, fingerprint))
  }
}
