//! CSS modules in a build: what a module exports and what an import of it is bound to. The names come from `snapfire_compiler_wire::css_modules`, so a host that renders on the server writes the same ones.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow};
use lightningcss::css_modules::{Config, CssModuleReference, Pattern};
use lightningcss::stylesheet::{ParserFlags, ParserOptions, PrinterOptions, StyleSheet};
use snapfire_compiler_wire::css_modules::{self as wire, Export, Reference};

/// The configuration that gives the classes of the module at `key` their scoped names. `key` is `snapfire_compiler_wire::css_modules::key` of the module.
pub fn config(key: &str) -> Result<Config> {
  let pattern = Pattern::parse(&wire::pattern(key)).map_err(|e| anyhow!("the class name pattern of {key}: {e}"))?;
  Ok(Config { pattern, ..Config::default() })
}

/// The names the module `content` at `key` exports.
pub fn exports(key: &str, content: &str) -> Result<BTreeMap<String, Export>> {
  let options = ParserOptions { filename: key.to_owned(), flags: ParserFlags::NESTING, css_modules: Some(config(key)?), ..Default::default() };
  let sheet = StyleSheet::parse(content, options).map_err(|e| anyhow!("Failed to parse CSS: {e}"))?;
  let printed = sheet.to_css(PrinterOptions::default()).map_err(|e| anyhow!("Failed to generate CSS: {e}"))?;
  Ok(
    printed
      .exports
      .unwrap_or_default()
      .into_iter()
      .map(|(local, export)| {
        let composes = export
          .composes
          .into_iter()
          .map(|reference| match reference {
            CssModuleReference::Local { name } => Reference::Local(name),
            CssModuleReference::Global { name } => Reference::Global(name),
            CssModuleReference::Dependency { name, specifier } => Reference::From { name, specifier },
          })
          .collect();
        (local, Export { name: export.name, composes })
      })
      .collect(),
  )
}

/// What an import of the module at `source` answers, each class by its own name, with the modules it composes from. `root` is the directory the build compiles and `scope` the build's name among those that share a document.
pub fn classes(root: &Path, scope: Option<&str>, source: &Path) -> Result<(BTreeMap<String, String>, Vec<PathBuf>)> {
  let path = source.strip_prefix(root).map(crate::graph::slashed).map_err(|_| anyhow!("{} is outside {}", source.display(), root.display()))?;
  let key = wire::key(scope, &path);
  let read = |key: &str| std::fs::read_to_string(root.join(wire::path_of(scope, key))).ok().and_then(|content| exports(key, &content).ok());
  let held = exports(&key, &std::fs::read_to_string(source).map_err(|e| anyhow!("{}: {e}", source.display()))?)?;
  let composed = wire::composed_files(&key, &held).into_iter().map(|file| root.join(wire::path_of(scope, &file))).collect();
  Ok((wire::classes(&key, &held, &read), composed))
}
