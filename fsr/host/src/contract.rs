//! Whether a mounted site still fits the shell contract it was built against.

use std::path::Path;

/// Where a site's build records the shell contract it compiled against, inside its app directory.
pub const SHELL_BUILT_FILE: &str = "generated/shell.built.json";

/// Where a shell's build writes its own contract, inside its app directory.
pub(crate) const SHELL_FILE: &str = "generated/shell.json";

/// `Ok(true)` when the site at `site_app` was checked and fits the shell at `shell_app`, `Ok(false)` when either side has no contract on disk, so nothing could be checked. `Err` names the first difference: a store key the site reads that the shell no longer seeds or seeds with another type, or a framework at another version.
pub(crate) fn fits(shell_app: &Path, site_app: &Path) -> Result<bool, String> {
  let (Some(theirs), Some(ours)) = (read(&site_app.join(SHELL_BUILT_FILE))?, read(&shell_app.join(SHELL_FILE))?) else { return Ok(false) };
  for (key, ty) in entries(&theirs, "store") {
    match entries(&ours, "store").into_iter().find(|(k, _)| *k == key) {
      Some((_, now)) if now == ty => {}
      Some((_, now)) => return Err(format!("it reads store key `{key}` as `{ty}` and this shell seeds it as `{now}`; rebuild the site against this shell")),
      None => return Err(format!("it reads store key `{key}`, which this shell no longer seeds; rebuild the site against this shell")),
    }
  }
  for (package, version) in entries(&theirs, "frameworks") {
    match entries(&ours, "frameworks").into_iter().find(|(p, _)| *p == package) {
      Some((_, now)) if now == version => {}
      Some((_, now)) => return Err(format!("it was built against {package} {version} and this shell vendors {package} {now}; rebuild the site against this shell")),
      None => return Err(format!("it was built against {package} {version}, which this shell does not vendor; rebuild the site against this shell")),
    }
  }
  Ok(true)
}

fn read(path: &Path) -> Result<Option<serde_json::Value>, String> {
  match std::fs::read_to_string(path) {
    Ok(text) => serde_json::from_str(&text).map(Some).map_err(|e| format!("{}: {e}", path.display())),
    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
    Err(e) => Err(format!("{}: {e}", path.display())),
  }
}

fn entries(contract: &serde_json::Value, field: &str) -> Vec<(String, String)> {
  contract.get(field).and_then(serde_json::Value::as_object).map(|map| map.iter().map(|(k, v)| (k.clone(), v.as_str().map(str::to_owned).unwrap_or_else(|| v.to_string()))).collect()).unwrap_or_default()
}
