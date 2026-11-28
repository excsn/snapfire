//! Where the window was and how large, kept in the application's data
//! directory so the next launch opens it the same way.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::Error;

/// The size a window opens at the first time and the smallest it can be
/// made, in logical pixels: `[desktop] width`, `height`, `min_width` and
/// `min_height`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowSize {
  pub width: f64,
  pub height: f64,
  pub min_width: Option<f64>,
  pub min_height: Option<f64>,
}

impl Default for WindowSize {
  fn default() -> Self {
    WindowSize { width: 1280.0, height: 800.0, min_width: None, min_height: None }
  }
}

impl WindowSize {
  pub fn from_section(section: &snapfire_fsr_host::config::DesktopSection) -> Self {
    let defaults = Self::default();
    WindowSize {
      width: section.width.map_or(defaults.width, f64::from),
      height: section.height.map_or(defaults.height, f64::from),
      min_width: section.min_width.map(f64::from),
      min_height: section.min_height.map(f64::from),
    }
  }

  /// Where and how large the window opens: as `kept` was when it closed,
  /// placed on `screens`, else at this size where the system puts it. Never
  /// below the minimum.
  pub fn opening(&self, kept: Option<WindowState>, screens: &[Screen]) -> (Option<(f64, f64)>, (f64, f64)) {
    let (at, (width, height)) = match kept {
      Some(state) => state.placed(screens),
      None => (None, (self.width, self.height)),
    };
    (at, (width.max(self.min_width.unwrap_or(0.0)), height.max(self.min_height.unwrap_or(0.0))))
  }
}

/// The file under the data directory that holds the window's place.
pub const WINDOW_FILE: &str = "window.json";

/// A screen's area in logical pixels, as the system lays the screens out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
  pub x: f64,
  pub y: f64,
  pub width: f64,
  pub height: f64,
}

/// The window's outer top-left corner and inner size in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WindowState {
  pub x: f64,
  pub y: f64,
  pub width: f64,
  pub height: f64,
}

impl WindowState {
  pub const MIN_WIDTH: f64 = 480.0;
  pub const MIN_HEIGHT: f64 = 320.0;

  /// The state kept in `dir`. None when nothing was kept or the file cannot be read.
  pub fn load(dir: &Path) -> Option<Self> {
    let text = std::fs::read_to_string(dir.join(WINDOW_FILE)).ok()?;
    let state: Self = serde_json::from_str(&text).ok()?;
    [state.x, state.y, state.width, state.height].iter().all(|v| v.is_finite()).then_some(state)
  }

  pub fn save(&self, dir: &Path) -> Result<(), Error> {
    let failed = |e: &dyn std::fmt::Display| Error(format!("desktop: keeping the window's place in {}: {e}", dir.display()));
    std::fs::create_dir_all(dir).map_err(|e| failed(&e))?;
    let text = serde_json::to_string(self).map_err(|e| failed(&e))?;
    std::fs::write(dir.join(WINDOW_FILE), text).map_err(|e| failed(&e))
  }

  /// Where and how large to open the window on `screens`. The size is kept
  /// between the smallest usable one and the largest screen. The corner is
  /// kept only while a screen still holds enough of the title bar to drag the
  /// window by; otherwise the system places it.
  pub fn placed(&self, screens: &[Screen]) -> (Option<(f64, f64)>, (f64, f64)) {
    let widest = screens.iter().map(|s| s.width).fold(0.0, f64::max);
    let tallest = screens.iter().map(|s| s.height).fold(0.0, f64::max);
    let (most_w, most_h) = if screens.is_empty() { (f64::INFINITY, f64::INFINITY) } else { (widest, tallest) };
    let width = self.width.max(Self::MIN_WIDTH).min(most_w.max(Self::MIN_WIDTH));
    let height = self.height.max(Self::MIN_HEIGHT).min(most_h.max(Self::MIN_HEIGHT));
    const GRIP_X: f64 = 100.0;
    const GRIP_Y: f64 = 20.0;
    let shown = screens.iter().any(|s| self.x + GRIP_X > s.x && self.x < s.x + s.width - GRIP_X && self.y >= s.y && self.y + GRIP_Y <= s.y + s.height);
    (shown.then_some((self.x, self.y)), (width, height))
  }
}
