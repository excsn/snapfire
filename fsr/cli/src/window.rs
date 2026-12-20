//! `fsr window`: the window `fsr dev --desktop` opened, from another terminal. `look` pictures its page and runs a
//! script there, `watch` chooses which page events its log records and `log` reads or clears that log.

use std::path::{Path, PathBuf};

use snapfire_fsr_desktop::diag::{self, Ask};

/// Where the window of the application in `app` keeps its log and its control channel: `.fsr/dev`.
pub fn dir(app: &Path) -> PathBuf {
  app.join(crate::FSR_DIR).join("dev")
}

/// Pictures the page into `out`, `.fsr/dev/look.png` when none is given, with what `script` answers there. Answers
/// where the picture went, its size and the script's answer.
pub fn look(app: &Path, script: Option<String>, out: Option<PathBuf>) -> Result<String, String> {
  let dir = dir(app);
  let asked = script.is_some();
  let (told, picture) = diag::ask(&dir, |token| Ask::Look { token, script })?;
  let out = out.unwrap_or_else(|| dir.join("look.png"));
  std::fs::write(&out, &picture).map_err(|e| format!("{}: {e}", out.display()))?;
  let mut report = format!("{} {}x{}\n", out.display(), told.width, told.height);
  if asked {
    report.push_str(&told.page);
    report.push('\n');
  }
  Ok(report)
}

/// Makes the log record the page events named in `events`, in place of the ones it recorded. None stops recording them.
pub fn watch(app: &Path, events: &[String]) -> Result<(), String> {
  diag::ask(&dir(app), |token| Ask::Watch { token, events: events.to_vec() }).map(drop)
}

/// The log, one line per record: seconds since the window opened, where it came from, its kind and its fields. With
/// `clear` the log is emptied instead and nothing is answered.
pub fn log(app: &Path, clear: bool) -> Result<String, String> {
  let dir = dir(app);
  if clear {
    return diag::ask(&dir, |token| Ask::Clear { token }).map(|_| String::new());
  }
  let path = dir.join(diag::LOG_FILE);
  let text = std::fs::read_to_string(&path).map_err(|_| format!("no window log at {}; start the window with `fsr dev --desktop`", path.display()))?;
  Ok(text.lines().filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok()).map(|record| row(&record)).collect())
}

fn row(record: &serde_json::Value) -> String {
  let ms = record["ms"].as_u64().unwrap_or_default();
  let text = |key: &str| record[key].as_str().unwrap_or_default().to_owned();
  let mut row = format!("{:>9.3}s {:<6} {:<10}", ms as f64 / 1000.0, text("source"), text("kind"));
  if let Some(fields) = record.as_object() {
    for (key, value) in fields.iter().filter(|(key, _)| !matches!(key.as_str(), "ms" | "source" | "kind")) {
      let value = match value {
        serde_json::Value::String(text) => text.clone(),
        other => other.to_string(),
      };
      row.push_str(&format!(" {key}={value}"));
    }
  }
  row.push('\n');
  row
}
