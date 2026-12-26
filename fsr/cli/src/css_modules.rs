//! What a CSS module answers a component the server renders. The names are `snapfire_compiler_wire::css_modules`'s, the ones snapfirec compiles the sheet with, so the markup and the sheet agree.

use std::collections::BTreeMap;
use std::path::Path;

use lightningcss::css_modules::{Config, CssModuleReference, Pattern};
use lightningcss::stylesheet::{ParserFlags, ParserOptions, PrinterOptions, StyleSheet};
use snapfire_compiler_wire::css_modules::{self as wire, Export, Reference};
use snapfire_fsr_lower::assets::StyleModule;

/// The names the module `content` named by `key` exports. `None` when it does not parse, which the bundle reports when it compiles the sheet.
fn exports(key: &str, content: &str) -> Option<BTreeMap<String, Export>> {
  let config = Config { pattern: Pattern::parse(&wire::pattern(key)).ok()?, ..Config::default() };
  let sheet = StyleSheet::parse(content, ParserOptions { filename: key.to_owned(), flags: ParserFlags::NESTING, css_modules: Some(config), ..Default::default() }).ok()?;
  let printed = sheet.to_css(PrinterOptions::default()).ok()?;
  Some(
    printed
      .exports?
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

/// The module at `file` under `app` as a component reads it. `scope` is the build's name among those that share a document, which the compiler is given too.
pub(crate) fn read(app: &Path, scope: Option<&str>, file: &str) -> Option<StyleModule> {
  let other = |key: &str| std::fs::read_to_string(app.join(wire::path_of(scope, key))).ok().and_then(|content| exports(key, &content));
  let key = wire::key(scope, file);
  let held = other(&key)?;
  let classes = wire::classes(&key, &held, &other).into_iter().collect();
  Some(StyleModule::new(classes, wire::composed_files(&key, &held).iter().map(|composed| wire::path_of(scope, composed).to_owned()).collect()))
}
