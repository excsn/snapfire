use crate::assets::{self, Emitted};
use crate::config::{Aliases, Jsx, MapMode, MapOptions};
use crate::transforms::{AssetUrls, Mapped, Import, ImportRewriter, IntlReplay, PageLocale, StripConsole, relative_specifier};
use anyhow::{Context, Result, anyhow};
use lightningcss::dependencies::{Dependency, DependencyOptions};
use lightningcss::rules::CssRule;
use lightningcss::stylesheet::{MinifyOptions, ParserFlags, ParserOptions, PrinterOptions, StyleSheet};
use lightningcss::targets::{Browsers, Targets};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use swc_core::common::source_map::SourceMapGenConfig;
use swc_core::common::comments::SingleThreadedComments;
use swc_core::common::{FileName, GLOBALS, Globals, Mark, SourceMap, Spanned, sync::Lrc};
use swc_core::ecma::{
  ast::{Decl, EsVersion, ExportSpecifier, ModuleDecl, ModuleItem, ObjectPatProp, Pat, Program},
  codegen::{Config as CodegenConfig, Emitter, text_writer::JsWriter},
  parser::{EsSyntax, Parser, StringInput, Syntax, TsSyntax, error::Error as ParserError, lexer::Lexer},
  transforms::base::{fixer::fixer, hygiene::hygiene, resolver},
  transforms::react::{Options as ReactOptions, Runtime as ReactRuntime, react},
  transforms::typescript::{strip, tsx},
  visit::fold_pass,
};

#[derive(Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Dialect {
  TypeScript,
  JavaScript,
}

/// Whether the angle-bracket forms in a file are markup or type syntax.
///
/// The extension decides, as it does for `tsc`: in a `.ts` file `<T>(x: T) => x`
/// is a generic arrow, and parsing it as TSX reads the `<T>` as an unclosed tag.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Markup {
  Allowed,
  Denied,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, clap::ValueEnum)]
#[non_exhaustive]
pub enum Minify {
  /// Strip whitespace at codegen. Identifiers survive, so stack traces stay readable.
  Compact,
  /// Mangle, inline and drop dead code. Requires the `minify` cargo feature.
  Full,
}

/// Whether the full minifier was compiled in, so a request for it can be refused up front rather
/// than silently downgraded to compaction.
pub const FULL_MINIFIER: bool = cfg!(feature = "minify");

/// A compiled file, its source map when one was asked for, and every relative specifier the source
/// named.
///
/// The caller decides which of those paths are assets it has to deliver; the rewriter only reports
/// what the emitted file points at.
#[non_exhaustive]
pub struct Output {
  pub code: String,
  pub map: Option<String>,
  pub referenced: Vec<PathBuf>,
  /// The images and fonts the source named, each emitted under its hash.
  pub assets: Vec<Emitted>,
  /// The images and fonts the source named that the asset map does not
  /// define, under the root. Empty without a map.
  pub misses: Vec<PathBuf>,
  pub externals: Vec<String>,
  pub imports: Vec<Import>,
  /// Names this module exports under its own roof.
  pub exports: Vec<String>,
  /// Specifiers of `export * from`, which contribute whatever the target exports.
  pub star_sources: Vec<String>,
  /// Set by an `export *` from a bare specifier, whose contribution only the page
  /// that supplies it can know.
  pub open_exports: bool,
}

impl Output {
  /// An emit that is only text: no map, and nothing for the caller to deliver or resolve.
  pub fn text(code: String) -> Self {
    Self {
      code,
      map: None,
      misses: Vec::new(),
      referenced: Vec::new(),
      assets: Vec::new(),
      externals: Vec::new(),
      imports: Vec::new(),
      exports: Vec::new(),
      star_sources: Vec::new(),
      open_exports: false,
    }
  }
}

/// What a module offers importers: the names it declares, and the modules an
/// `export *` defers to.
#[derive(Default)]
struct Surface {
  names: Vec<String>,
  stars: Vec<String>,
  open: bool,
}

fn exported(program: &Program) -> Surface {
  let mut surface = Surface::default();

  let Some(module) = program.as_module() else {
    return surface;
  };

  for item in &module.body {
    let ModuleItem::ModuleDecl(declaration) = item else {
      continue;
    };

    match declaration {
      ModuleDecl::ExportDecl(export) => bound(&export.decl, &mut surface.names),
      ModuleDecl::ExportDefaultDecl(_) | ModuleDecl::ExportDefaultExpr(_) => {
        surface.names.push("default".to_string());
      }
      ModuleDecl::ExportNamed(export) => {
        for specifier in &export.specifiers {
          match specifier {
            ExportSpecifier::Named(named) => surface
              .names
              .push(crate::transforms::export_name(named.exported.as_ref().unwrap_or(&named.orig))),
            ExportSpecifier::Namespace(namespace) => {
              surface.names.push(crate::transforms::export_name(&namespace.name))
            }
            ExportSpecifier::Default(default) => surface.names.push(default.exported.sym.to_string()),
          }
        }
      }
      ModuleDecl::ExportAll(export) => {
        let source = export.src.value.to_string_lossy().into_owned();

        if source.starts_with('.') {
          surface.stars.push(source);
        } else {
          surface.open = true;
        }
      }
      _ => {}
    }
  }

  surface
}

/// Every name a declaration binds, so `export const { a, b } = x` counts as two.
fn bound(declaration: &Decl, into: &mut Vec<String>) {
  match declaration {
    Decl::Class(class) => into.push(class.ident.sym.to_string()),
    Decl::Fn(function) => into.push(function.ident.sym.to_string()),
    Decl::Var(var) => {
      for declarator in &var.decls {
        pattern(&declarator.name, into);
      }
    }
    _ => {}
  }
}

fn pattern(pat: &Pat, into: &mut Vec<String>) {
  match pat {
    Pat::Ident(ident) => into.push(ident.id.sym.to_string()),
    Pat::Array(array) => array.elems.iter().flatten().for_each(|element| pattern(element, into)),
    Pat::Object(object) => {
      for property in &object.props {
        match property {
          ObjectPatProp::KeyValue(entry) => pattern(&entry.value, into),
          ObjectPatProp::Assign(entry) => into.push(entry.key.sym.to_string()),
          ObjectPatProp::Rest(rest) => pattern(&rest.arg, into),
        }
      }
    }
    Pat::Assign(assign) => pattern(&assign.left, into),
    Pat::Rest(rest) => pattern(&rest.arg, into),
    _ => {}
  }
}

/// How a map should name the file it came from, relative to where the map itself will be written.
#[non_exhaustive]
pub struct MapRequest<'a> {
  pub options: MapOptions,
  pub source_name: &'a str,
}

impl MapRequest<'_> {
  fn wanted(&self) -> bool {
    self.options.mode != MapMode::Off
  }
}

pub struct Compiler {
  targets: Option<Browsers>,
  jsx: Jsx,
  aliases: Aliases,
  urls: AssetUrls,
  /// The root the sources are under and the directory read in its place when it holds the same relative path.
  overlay: Option<(PathBuf, PathBuf)>,
  /// The module whose `localeTag()` a formatter written without a locale takes.
  locale_from: Option<String>,
  /// The module whose `Intl` and `toLocaleString`, `toLocaleDateString`, `toLocaleTimeString` and `localeCompare` every call goes through.
  intl_replay: Option<String>,
}

impl Compiler {
  pub fn new(targets: Option<Browsers>, jsx: Jsx, aliases: Aliases, urls: AssetUrls) -> Self {
    Self { targets, jsx, aliases, urls, overlay: None, locale_from: None, intl_replay: None }
  }

  pub fn with_locale_from(mut self, specifier: Option<String>) -> Self {
    self.locale_from = specifier;
    self
  }

  pub fn with_intl_replay(mut self, specifier: Option<String>) -> Self {
    self.intl_replay = specifier;
    self
  }

  pub fn urls(&self) -> &AssetUrls {
    &self.urls
  }

  /// The asset map every reference is resolved by from now on, `None` to go
  /// back to emitting files here.
  pub fn set_asset_map(&mut self, map: Option<std::sync::Arc<snapfire_compiler_wire::driven::AssetMap>>) {
    self.urls.map = map;
  }

  pub fn with_asset_map(mut self, map: Option<std::sync::Arc<snapfire_compiler_wire::driven::AssetMap>>) -> Self {
    self.urls.map = map;
    self
  }

  pub fn with_overlay(mut self, overlay: Option<(PathBuf, PathBuf)>) -> Self {
    self.overlay = overlay;
    self
  }

  /// Whether the overlay holds its own copy of `path`.
  pub fn overlay_holds(&self, path: &Path) -> bool {
    self.overlay.as_ref().is_some_and(|(root, overlay)| path.strip_prefix(root).is_ok_and(|relative| overlay.join(relative).is_file()))
  }

  /// The text of `path`: the overlay's copy when it has one, else the file itself.
  pub fn read_source(&self, path: &Path) -> Result<String> {
    if let Some((root, overlay)) = &self.overlay {
      if let Ok(relative) = path.strip_prefix(root) {
        let shadow = overlay.join(relative);
        if shadow.is_file() {
          return std::fs::read_to_string(&shadow).with_context(|| format!("Failed to read file: {:?}", shadow));
        }
      }
    }
    if crate::build::written_by_fsr(path) {
      anyhow::bail!("{:?} is compiled from the module `fsr build` writes for it under its bundle overlay, and the overlay holds none; build it with an fsr that has the `mdx` feature", path);
    }
    std::fs::read_to_string(path).with_context(|| format!("Failed to read file: {:?}", path))
  }

  pub fn aliases(&self) -> &Aliases {
    &self.aliases
  }

  pub fn compile_script(
    &self,
    path: &Path,
    dialect: Dialect,
    markup: Markup,
    strip_log: bool,
    strip_debug: bool,
    minify: Option<Minify>,
    map: MapRequest,
  ) -> Result<Output> {
    let content = self.read_source(path)?;
    self.compile_source(path, content, dialect, markup, strip_log, strip_debug, minify, map)
  }

  /// `compile_script` over source the caller already holds, for a module no
  /// file contains: what a framework compiler plugin handed back. `path` still
  /// names the original, so an import resolves against the directory the
  /// author wrote it in and a diagnostic names the file they would open.
  #[allow(clippy::too_many_arguments)]
  pub fn compile_source(
    &self,
    path: &Path,
    content: String,
    dialect: Dialect,
    markup: Markup,
    strip_log: bool,
    strip_debug: bool,
    minify: Option<Minify>,
    map: MapRequest,
  ) -> Result<Output> {
    let cm: Lrc<SourceMap> = Default::default();
    let globals = Globals::new();
    let referenced: Rc<RefCell<Vec<PathBuf>>> = Default::default();
    let externals: Rc<RefCell<Vec<String>>> = Default::default();
    let imports: Rc<RefCell<Vec<Import>>> = Default::default();
    let assets: Rc<RefCell<Vec<Emitted>>> = Default::default();
    let misses: Rc<RefCell<Vec<PathBuf>>> = Default::default();

    GLOBALS.set(&globals, || {
      let fm = cm.new_source_file(Lrc::new(FileName::Real(path.to_path_buf())), content);
      let comments = SingleThreadedComments::default();

      let is_ts = dialect == Dialect::TypeScript;
      let markup = markup == Markup::Allowed;

      let syntax = if is_ts {
        Syntax::Typescript(TsSyntax {
          tsx: markup,
          decorators: true,
          ..Default::default()
        })
      } else {
        Syntax::Es(EsSyntax {
          jsx: markup,
          decorators: true,
          ..Default::default()
        })
      };

      let lexer = Lexer::new(syntax, EsVersion::latest(), StringInput::from(&*fm), Some(&comments));
      let mut parser = Parser::new_from(lexer);

      let parsed = parser.parse_module();
      let recovered = parser.take_errors();

      let module = match parsed {
        Ok(module) => module,
        Err(fatal) => {
          let mut reported = vec![describe(&cm, &fatal)];
          reported.extend(recovered.iter().map(|e| describe(&cm, e)));
          return Err(anyhow!("{}", reported.join("\n")));
        }
      };

      if !recovered.is_empty() {
        let reported: Vec<_> = recovered.iter().map(|e| describe(&cm, e)).collect();
        return Err(anyhow!("{}", reported.join("\n")));
      }

      let program = Program::Module(module);
      let unresolved_mark = Mark::new();
      let top_level_mark = Mark::new();

      let program = program.apply(&mut resolver(unresolved_mark, top_level_mark, is_ts));

      // TSX stripping tracks JSX identifier usage, so an import referenced only
      // by an element name survives. Plain `strip` would drop it.
      let program = match (is_ts, markup) {
        (true, true) => program.apply(&mut tsx(
          cm.clone(),
          Default::default(),
          Default::default(),
          &comments,
          unresolved_mark,
          top_level_mark,
        )),
        (true, false) => program.apply(&mut strip(unresolved_mark, top_level_mark)),
        (false, _) => program,
      };

      // Before the rewriter, so the runtime import it injects is resolved and
      // checked like any other bare specifier.
      let program = match (&self.jsx, markup) {
        (Jsx::Automatic { import_source, development }, true) => program.apply(&mut react(
          cm.clone(),
          Some(&comments),
          ReactOptions {
            runtime: Some(ReactRuntime::Automatic),
            import_source: Some(import_source.as_str().into()),
            development: Some(*development),
            ..Default::default()
          },
          top_level_mark,
          unresolved_mark,
        )),
        _ => program,
      };

      let program = match &self.locale_from {
        Some(specifier) => program.apply(&mut fold_pass(PageLocale::new(specifier.clone(), unresolved_mark))),
        None => program,
      };

      let program = match &self.intl_replay {
        Some(specifier) => program.apply(&mut fold_pass(IntlReplay::new(specifier.clone(), unresolved_mark))),
        None => program,
      };

      let mut passes = (
        fold_pass(StripConsole { strip_log, strip_debug }),
        fold_pass(ImportRewriter::new(
          path,
          self.aliases.clone(),
          referenced.clone(),
          externals.clone(),
          imports.clone(),
          assets.clone(),
          misses.clone(),
          self.urls.clone(),
          minify.is_some(),
        )),
        // `fixer` inserts the parentheses the grammar requires; without it the namespace and enum
        // forms `strip` emits are printed as invalid JavaScript.
        hygiene(),
        fixer(None),
      );
      let program = program.apply(&mut passes);

      // Read before compression, which is free to rename anything that is not
      // part of the module's public surface.
      let surface = exported(&program);

      let program = compress(program, minify, unresolved_mark, top_level_mark);

      let mut buf = vec![];
      let mut mappings = vec![];
      {
        let writer = if map.wanted() {
          JsWriter::new(cm.clone(), "\n", &mut buf, Some(&mut mappings))
        } else {
          JsWriter::new(cm.clone(), "\n", &mut buf, None)
        };

        let mut emitter = Emitter {
          cfg: CodegenConfig::default().with_minify(minify.is_some()),
          cm: cm.clone(),
          comments: None,
          wr: writer,
        };

        emitter.emit_program(&program).context("Failed to emit module")?;
      }

      let serialised = if map.wanted() {
        let built = cm.build_source_map(
          &mappings,
          None,
          NamedSource {
            source_name: map.source_name.to_string(),
            inline_sources: map.options.inline_sources,
          },
        );

        let mut json = vec![];
        built.to_writer(&mut json).context("Failed to serialise the source map")?;
        Some(String::from_utf8(json)?)
      } else {
        None
      };

      Ok(Output {
        code: String::from_utf8(buf)?,
        map: serialised,
        referenced: referenced.borrow().clone(),
        assets: assets.take(),
        misses: misses.take(),
        externals: externals.borrow().clone(),
        imports: imports.take(),
        exports: surface.names,
        star_sources: surface.stars,
        open_exports: surface.open,
      })
    })
  }

  /// TypeScript with its types removed and nothing else changed, imports as
  /// written: what a plugin is handed for a claimed suffix ending in `.ts`.
  pub fn strip_types(&self, path: &Path, content: String) -> Result<String> {
    let cm: Lrc<SourceMap> = Default::default();
    GLOBALS.set(&Globals::new(), || {
      let fm = cm.new_source_file(Lrc::new(FileName::Real(path.to_path_buf())), content);
      let comments = SingleThreadedComments::default();
      let syntax = Syntax::Typescript(TsSyntax { decorators: true, ..Default::default() });
      let lexer = Lexer::new(syntax, EsVersion::latest(), StringInput::from(&*fm), Some(&comments));
      let mut parser = Parser::new_from(lexer);
      let parsed = parser.parse_module();
      let recovered = parser.take_errors();
      let module = match parsed {
        Ok(module) if recovered.is_empty() => module,
        Ok(_) => return Err(anyhow!("{}", recovered.iter().map(|e| describe(&cm, e)).collect::<Vec<_>>().join("\n"))),
        Err(fatal) => return Err(anyhow!("{}", describe(&cm, &fatal))),
      };
      let unresolved_mark = Mark::new();
      let top_level_mark = Mark::new();
      let program = Program::Module(module)
        .apply(&mut resolver(unresolved_mark, top_level_mark, true))
        .apply(&mut strip(unresolved_mark, top_level_mark))
        .apply(&mut (hygiene(), fixer(None)));
      let mut buf = vec![];
      {
        let mut emitter = Emitter { cfg: CodegenConfig::default(), cm: cm.clone(), comments: Some(&comments), wr: JsWriter::new(cm.clone(), "\n", &mut buf, None) };
        emitter.emit_program(&program).context("Failed to emit module")?;
      }
      Ok(String::from_utf8(buf)?)
    })
  }

  pub fn compile_css(&self, path: &Path, minify: bool, map: MapRequest) -> Result<Output> {
    let content = self.read_source(path)?;
    self.compile_style(path, content, minify, map)
  }

  /// `compile_css` over text the caller already holds: a stylesheet a plugin
  /// produced from a component, which no file on disk contains.
  pub fn compile_style(&self, path: &Path, content: String, minify: bool, map: MapRequest) -> Result<Output> {
    let dir = path.parent().unwrap_or_else(|| Path::new(".")).to_path_buf();

    let module = match self.urls.module_key(path) {
      Some(key) if snapfire_compiler_wire::css_modules::is_module(&key) => Some(crate::css_modules::config(&key)?),
      _ => None,
    };
    let parser_options = ParserOptions {
      filename: map.source_name.to_string(),
      flags: ParserFlags::NESTING,
      css_modules: module,
      ..Default::default()
    };

    let mut stylesheet =
      StyleSheet::parse(&content, parser_options).map_err(|e| anyhow!("Failed to parse CSS: {}", e))?;

    let targets: Targets = self.targets.into();

    // Lowering for the targets happens in this pass: the printer rewrites `light-dark()` on its
    // own, but only this pass writes the `--lightningcss-light`/`-dark` switches it reads.
    stylesheet
      .minify(MinifyOptions {
        targets,
        ..Default::default()
      })
      .map_err(|e| anyhow!("Failed to lower CSS: {}", e))?;

    if minify {
      point_imports_at_minified(&mut stylesheet.rules.0);
    }

    let mut built = parcel_sourcemap::SourceMap::new("/");
    built.add_source(map.source_name);

    if map.options.inline_sources {
      built
        .set_source_content(0, &content)
        .map_err(|e| anyhow!("Failed to embed CSS source: {}", e))?;
    }

    let res = stylesheet
      .to_css(PrinterOptions {
        minify,
        targets,
        source_map: map.wanted().then_some(&mut built),
        analyze_dependencies: Some(DependencyOptions { remove_imports: false }),
        ..Default::default()
      })
      .map_err(|e| anyhow!("Failed to generate CSS: {}", e))?;

    let serialised = if map.wanted() {
      let json = built.to_json(None).map_err(|e| anyhow!("Failed to serialise the source map: {}", e))?;
      Some(css_map(&json, map.source_name)?)
    } else {
      None
    };

    let (code, emitted, misses) = rewrite_urls(&dir, &self.urls, res.code, res.dependencies.unwrap_or_default());

    Ok(Output {
      code,
      map: serialised,
      referenced: Vec::new(),
      assets: emitted,
      misses,
      externals: Vec::new(),
      imports: Vec::new(),
      exports: Vec::new(),
      star_sources: Vec::new(),
      open_exports: false,
    })
  }
}

/// The URL of every `@import` at the top of a stylesheet, as written. Empty when it does not parse.
pub(crate) fn style_imports(content: &str) -> Vec<String> {
  let Ok(stylesheet) = StyleSheet::parse(content, ParserOptions { flags: ParserFlags::NESTING, ..Default::default() }) else {
    return Vec::new();
  };
  stylesheet
    .rules
    .0
    .iter()
    .filter_map(|rule| match rule {
      CssRule::Import(import) => Some(import.url.to_string()),
      _ => None,
    })
    .collect()
}

/// Puts every `url()` and `@import` back where LightningCSS left a placeholder.
/// A relative `url()` naming an image or a font under the root takes the map's
/// URL when there is a map. Without one the file is emitted under its hash and
/// the reference points at the emitted name, still relative to the stylesheet,
/// since a stylesheet's URLs resolve against the stylesheet wherever it is
/// served from. Everything else goes back as written.
fn rewrite_urls(dir: &Path, urls: &AssetUrls, mut code: String, dependencies: Vec<Dependency>) -> (String, Vec<Emitted>, Vec<PathBuf>) {
  let mut emitted = Vec::new();
  let mut misses = Vec::new();

  for dependency in dependencies {
    let (placeholder, written) = match &dependency {
      Dependency::Import(import) => (import.placeholder.as_str(), import.url.as_str()),
      Dependency::Url(url) => (url.placeholder.as_str(), url.url.as_str()),
    };

    let replacement = match &dependency {
      Dependency::Url(url) if assets::is_relative(&url.url) => {
        let (path, fragment) = assets::split_reference(&url.url);
        let source = crate::graph::normalise(&dir.join(path));
        match assets::kind(&source).filter(|_| source.strip_prefix(&urls.root_dir).is_ok()) {
          Some(_) => match urls.mapped(&source) {
            Mapped::Row(row) => format!("{}{fragment}", row.url),
            Mapped::Missing => {
              misses.push(source);
              written.to_owned()
            }
            Mapped::Unmapped if source.is_file() => match assets::emit(&source) {
              Ok(asset) => {
                let relative = relative_specifier(dir, &source.with_file_name(&asset.name));
                emitted.push(asset);
                format!("{relative}{fragment}")
              }
              Err(_) => written.to_owned(),
            },
            Mapped::Unmapped => written.to_owned(),
          },
          None => written.to_owned(),
        }
      }
      _ => written.to_owned(),
    };

    code = code.replace(placeholder, &replacement);
  }

  (code, emitted, misses)
}

/// Points a minified stylesheet's `@import`s at the minified siblings.
///
/// The JavaScript graph gets this from `transforms::minified_name` as it folds
/// the module, but a stylesheet never reaches that fold: LightningCSS parses and
/// prints it whole. Without this the minified entry imports the unminified
/// files, so loading `x.min.css` pulls the full graph and the two builds are not
/// separable, which is the same defect `minified_name` exists to prevent for
/// modules.
///
/// Only relative targets are moved. A bare specifier is an external the consumer
/// supplies and has no minified twin here, and an absolute URL is fetched by the
/// browser unaided.
fn point_imports_at_minified(rules: &mut [CssRule<'_>]) {
  for rule in rules {
    let CssRule::Import(import) = rule else {
      continue;
    };

    if let Some(minified) = minified_import(import.url.as_ref()) {
      import.url = minified.into();
    }
  }
}

fn minified_import(specifier: &str) -> Option<String> {
  let relative = specifier.starts_with("./") || specifier.starts_with("../") || specifier.starts_with('/');

  if !relative || specifier.starts_with("//") {
    return None;
  }

  let stem = specifier.strip_suffix(".css")?;

  if stem.ends_with(".min") {
    return None;
  }

  Some(format!("{stem}.min.css"))
}

#[cfg(feature = "minify")]
fn compress(program: Program, minify: Option<Minify>, unresolved_mark: Mark, top_level_mark: Mark) -> Program {
  use swc_core::ecma::minifier::optimize;
  use swc_core::ecma::minifier::option::{ExtraOptions, MangleOptions, MinifyOptions as Compress};

  if minify != Some(Minify::Full) {
    return program;
  }

  optimize(
    program,
    Default::default(),
    None,
    None,
    &Compress {
      compress: Some(Default::default()),
      mangle: Some(MangleOptions::default()),
      ..Default::default()
    },
    &ExtraOptions {
      unresolved_mark,
      top_level_mark,
      mangle_name_cache: None,
    },
  )
}

#[cfg(not(feature = "minify"))]
fn compress(program: Program, _: Option<Minify>, _: Mark, _: Mark) -> Program {
  program
}

/// Names the one source a map covers, since the path swc knows is absolute and the map has to point
/// at something reachable from where it is written.
struct NamedSource {
  source_name: String,
  inline_sources: bool,
}

impl SourceMapGenConfig for NamedSource {
  fn file_name_to_source(&self, _: &FileName) -> String {
    self.source_name.clone()
  }

  fn inline_sources_content(&self, _: &FileName) -> bool {
    self.inline_sources
  }
}

pub(crate) fn describe(cm: &SourceMap, error: &ParserError) -> String {
  let loc = cm.lookup_char_pos(error.span().lo);
  format!(
    "{}:{}:{}: {}",
    loc.file.name,
    loc.line,
    loc.col_display + 1,
    error.kind().msg()
  )
}

/// parcel_sourcemap writes `"sourceRoot": null`, an empty `sourcesContent`
/// when no source is inlined and its one source relative to the map's root,
/// which drops the leading slash of a public path. A browser rejects the first
/// and resolves the last against the map's own URL.
fn css_map(json: &str, source_name: &str) -> Result<String> {
  let mut map: serde_json::Value = serde_json::from_str(json).map_err(|e| anyhow!("Failed to read the source map: {}", e))?;
  let Some(fields) = map.as_object_mut() else { return Ok(json.to_owned()) };
  if fields.get("sourceRoot").is_some_and(serde_json::Value::is_null) {
    fields.remove("sourceRoot");
  }
  if fields.get("sourcesContent").and_then(serde_json::Value::as_array).is_some_and(Vec::is_empty) {
    fields.remove("sourcesContent");
  }
  fields.insert("sources".to_owned(), serde_json::json!([source_name]));
  serde_json::to_string(&map).map_err(|e| anyhow!("Failed to serialise the source map: {}", e))
}
