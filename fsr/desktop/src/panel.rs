//! Parts an app builds its own panels and setup instructions from: a panel of commands to copy, the system clipboard,
//! quoting a word for a shell and whether the app runs in the App Sandbox.

/// A panel with a title, some text and commands the user copies with a button each. The first command is shown in a
/// monospaced box under the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandsPanel {
  pub title: String,
  pub text: String,
  pub commands: Vec<Copyable>,
}

/// One command of a `CommandsPanel`: the label of its button and the text the button copies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copyable {
  pub label: String,
  pub text: String,
}

/// `word` as one word for a POSIX shell: as written when every character is safe there, else in single quotes.
pub fn shell_word(word: &str) -> String {
  if !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+".contains(c)) {
    return word.to_owned();
  }
  format!("'{}'", word.replace('\'', r"'\''"))
}

/// Whether this process runs in the macOS App Sandbox.
pub fn sandboxed() -> bool {
  std::env::var_os("APP_SANDBOX_CONTAINER_ID").is_some()
}

/// The width of the command under the panel's text, in points.
#[cfg(target_os = "macos")]
const COMMAND_WIDTH: f64 = 420.0;

/// Shows `panel` and copies the command whose button the user pressed. Answers that command's index, `None` when the
/// user closed the panel with Done. Runs on the main thread; elsewhere, and off macOS, it shows nothing.
pub fn show_commands(panel: &CommandsPanel) -> Option<usize> {
  let labels: Vec<String> = panel.commands.iter().map(|command| command.label.clone()).collect();
  let pressed = ask(&panel.title, &panel.text, panel.commands.first().map(|command| command.text.as_str()), &labels)?;
  copy_text(&panel.commands.get(pressed)?.text).ok()?;
  Some(pressed)
}

/// Shows a panel titled `title` saying `text`, with `shown` under it in a monospaced font and a button for each of
/// `labels` followed by Done. Answers the index of the button pressed, `None` for Done. Runs on the main thread. On
/// another thread or off macOS it shows nothing.
#[cfg(target_os = "macos")]
pub(crate) fn ask(title: &str, text: &str, shown: Option<&str>, labels: &[String]) -> Option<usize> {
  use objc2::MainThreadMarker;
  use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSFont, NSFontWeightRegular, NSTextField};
  use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

  let main = MainThreadMarker::new()?;
  let alert = NSAlert::new(main);
  alert.setMessageText(&NSString::from_str(title));
  alert.setInformativeText(&NSString::from_str(text));
  if let Some(shown) = shown {
    let command = NSTextField::wrappingLabelWithString(&NSString::from_str(shown), main);
    command.setSelectable(true);
    // SAFETY: NSFontWeightRegular is a constant AppKit defines.
    command.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(12.0, unsafe { NSFontWeightRegular })));
    command.setPreferredMaxLayoutWidth(COMMAND_WIDTH);
    let height = command.fittingSize().height;
    command.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(COMMAND_WIDTH, height)));
    alert.setAccessoryView(Some(&command));
  }
  for label in labels {
    alert.addButtonWithTitle(&NSString::from_str(label));
  }
  alert.addButtonWithTitle(&NSString::from_str("Done"));
  let pressed = usize::try_from(alert.runModal() - NSAlertFirstButtonReturn).ok()?;
  (pressed < labels.len()).then_some(pressed)
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn ask(_title: &str, _text: &str, _shown: Option<&str>, _labels: &[String]) -> Option<usize> {
  None
}

/// Shows a panel titled `title` saying `text` with an OK button. Runs on the main thread. On another thread or off
/// macOS it shows nothing.
#[cfg(target_os = "macos")]
pub(crate) fn tell(title: &str, text: &str) {
  use objc2::MainThreadMarker;
  use objc2_app_kit::NSAlert;
  use objc2_foundation::NSString;

  let Some(main) = MainThreadMarker::new() else {
    return;
  };
  let alert = NSAlert::new(main);
  alert.setMessageText(&NSString::from_str(title));
  alert.setInformativeText(&NSString::from_str(text));
  alert.runModal();
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn tell(_title: &str, _text: &str) {}

/// Puts `text` on the system clipboard in place of what was there.
#[cfg(target_os = "macos")]
pub fn copy_text(text: &str) -> Result<(), crate::Error> {
  use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
  use objc2_foundation::NSString;

  let board = NSPasteboard::generalPasteboard();
  board.clearContents();
  // SAFETY: NSPasteboardTypeString is a constant AppKit defines.
  match board.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString }) {
    true => Ok(()),
    false => Err(crate::Error("desktop: copyText: the clipboard refused the text".to_owned())),
  }
}

#[cfg(not(target_os = "macos"))]
pub fn copy_text(_text: &str) -> Result<(), crate::Error> {
  Err(crate::Error("desktop: copyText is macOS's for now".to_owned()))
}

/// Opens the system's help viewer on the app's help book, the one `CFBundleHelpBookName` names. Runs on the main
/// thread. On another thread or off macOS it does nothing.
pub fn show_help() {
  #[cfg(target_os = "macos")]
  if let Some(main) = objc2::MainThreadMarker::new() {
    let app = objc2_app_kit::NSApplication::sharedApplication(main);
    unsafe { app.showHelp(None) };
  }
}
