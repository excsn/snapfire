//! A server `fsr dev` started does not outlive it, even when `fsr dev` is killed and runs nothing on the way out.

use std::io;
use std::sync::Once;
use std::time::Duration;

/// Set by whatever starts a host and holds the write end of its stdin. The host stops when that end closes.
pub const LIFELINE: &str = "FSR_HOST_LIFELINE";

/// How long the application's own shutdown has before the process exits anyway.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(5);

/// The line that tells a host reading its lifeline that `path` was granted, or taken back when `granted` is false: how a desktop window in the process that started the host reaches the host's `file`.
pub fn grant_line(path: &std::path::Path, granted: bool) -> String {
  format!("{}\t{}\n", if granted { "grant" } else { "revoke" }, path.display())
}

/// Applies one line of the lifeline to `grants`: a `grant_line` grants or takes back its path; anything else is left alone.
fn apply(line: &str, grants: &snapfire_fsr_core::ext::FileGrants) {
  match line.trim_end_matches(['\r', '\n']).split_once('\t') {
    Some(("grant", path)) if !path.is_empty() => grants.grant(std::path::Path::new(path)),
    Some(("revoke", path)) if !path.is_empty() => grants.revoke(std::path::Path::new(path)),
    _ => {}
  }
}

/// Watches stdin when [`LIFELINE`] is set, applying each `grant_line` to `grants`. A signal rather than an exit when it closes, so a server shuts down the way it does for anything else.
pub(crate) fn hold(grants: snapfire_fsr_core::ext::FileGrants) {
  static WATCHING: Once = Once::new();
  if std::env::var_os(LIFELINE).is_none_or(|value| value.is_empty()) {
    return;
  }
  WATCHING.call_once(|| {
    std::thread::spawn(move || {
      let mut lines = io::stdin().lock();
      let mut line = String::new();
      loop {
        line.clear();
        match io::BufRead::read_line(&mut lines, &mut line) {
          Ok(0) => break,
          Ok(_) => apply(&line, &grants),
          Err(e) => {
            tracing::warn!(target: "fsr::host", error = %e, "cannot read the lifeline on stdin; this server will not stop with what started it");
            return;
          }
        }
      }
      terminate();
      std::thread::sleep(SHUTDOWN_GRACE);
      std::process::exit(0);
    });
  });
}

#[cfg(unix)]
fn terminate() {
  // SAFETY: kill with this process's own id and a valid signal touches no memory.
  unsafe {
    libc::kill(libc::getpid(), libc::SIGTERM);
  }
}

#[cfg(not(unix))]
fn terminate() {}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_grant_line_read_back_grants_its_path_and_a_revoke_line_takes_it_back() {
    let grants = snapfire_fsr_core::ext::FileGrants::default();
    let path = std::path::Path::new("/nowhere/at all/picked.md");
    apply(&grant_line(path, true), &grants);
    assert_eq!(grants.granted(), [path.to_path_buf()]);
    apply("something else\n", &grants);
    apply("grant\t\n", &grants);
    assert_eq!(grants.granted().len(), 1, "a line that is not a grant changes nothing");
    apply(&grant_line(path, false), &grants);
    assert!(grants.granted().is_empty());
  }
}
