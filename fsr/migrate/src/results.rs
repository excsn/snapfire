//! `migration_results.md`: what a migration left for a person, what it left out of the project and what to run next. The command writes it into the new project.

use crate::Report;

/// The file the results are written to, at the project's root.
pub const RESULTS_FILE: &str = "migration_results.md";

/// A file the migration left out of the project, with why.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Removed {
  pub file: String,
  pub why: String,
}

impl Report {
  /// Leaves `file` out of the results' project for `why`.
  pub(crate) fn removed(&mut self, file: impl Into<String>, why: impl Into<String>) {
    let removed = Removed { file: file.into(), why: why.into() };
    if !self.removed.iter().any(|held| held.file == removed.file) {
      self.removed.push(removed);
    }
  }

  /// What `fsr add` takes to vendor every module the project imports of [`Report::packages`]: `msw@^2/node` for `msw/node`.
  pub fn specs(&self) -> Vec<String> {
    let mut specs = Vec::new();
    for (name, range) in &self.packages {
      let range = match range.as_str() {
        "" | "*" | "latest" => "latest",
        range => range,
      };
      let subpaths: Vec<&str> = self.modules.iter().filter_map(|module| module.strip_prefix(name.as_str())?.strip_prefix('/')).collect();
      if self.modules.contains(name) {
        specs.push(format!("{name}@{range}"));
      }
      specs.extend(subpaths.into_iter().map(|subpath| format!("{name}@{range}/{subpath}")));
    }
    specs.into_iter().map(|spec| if spec.contains([' ', '>', '<', '|', '*']) { format!("'{spec}'") } else { spec }).collect()
  }

  /// The text of [`RESULTS_FILE`] for a project whose application the commands name as `app`.
  pub fn results(&self, app: &str) -> String {
    let source = self.source.map_or("an application", |source| source.name());
    let mut out = format!("# Migration results\n\nMigrated from {source} by `fsr migrate`. The application it was migrated from is as it was.\n");
    if !self.notes.is_empty() {
      out.push_str("\n## Left for a person\n\nEach line is something `fsr migrate` had no rewrite for.\n");
      let mut files: Vec<&str> = Vec::new();
      for note in &self.notes {
        if !files.contains(&note.file.as_str()) {
          files.push(&note.file);
        }
      }
      for file in files {
        out.push_str(&format!("\n### `{file}`\n\n"));
        for note in self.notes.iter().filter(|note| note.file == file) {
          match note.line {
            0 => out.push_str(&format!("- {}\n", note.message)),
            line => out.push_str(&format!("- Line {line}: {}\n", note.message)),
          }
        }
      }
    }
    if !self.removed.is_empty() {
      out.push_str("\n## Removed\n\nThese files are not in the project. Each is still in the application it was migrated from.\n\n| File | Why |\n| --- | --- |\n");
      for removed in &self.removed {
        out.push_str(&format!("| `{}` | {} |\n", removed.file, removed.why.replace('|', "\\|")));
      }
    }
    out.push_str("\n## Next\n\n");
    if !self.packages.is_empty() {
      out.push_str(&format!("- `fsr add {app} {}`\n", self.specs().join(" ")));
    }
    for command in &self.commands {
      out.push_str(&format!("- `{command}`\n"));
    }
    out.push_str(&format!("- `fsr check {app}`\n"));
    out
  }
}
