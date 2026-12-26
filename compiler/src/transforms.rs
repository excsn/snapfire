use std::cell::RefCell;
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

use crate::assets::{self, Emitted};
use snapfire_compiler_wire::driven::{AssetMap, MappedAsset};
use crate::config::Aliases;

use swc_core::common::{Mark, SyntaxContext, DUMMY_SP};
use swc_core::ecma::ast::{
  BindingIdent, CallExpr, Callee, Decl, Expr, ExprOrSpread, ExprStmt, ExportSpecifier, Ident, IdentName,
  ImportDecl, ImportNamedSpecifier, ImportSpecifier, Invalid, KeyValueProp, Lit, MemberExpr, MemberProp, MetaPropExpr, MetaPropKind, ModuleDecl,
  ModuleExportName, ModuleItem, NewExpr, Number, ObjectLit, ParenExpr, Pat, Prop, PropName, PropOrSpread, Stmt, Str, VarDecl,
  VarDeclKind, VarDeclarator,
};
use swc_core::ecma::visit::{Fold, FoldWith};

/// Renamed to `.js`, never suffixed: these are what the compiler emits `.js` for.
const COMPILED_TO_JS: [&str; 3] = ["ts", "tsx", "jsx"];

const BROWSER_READY: [&str; 3] = ["js", "mjs", "cjs"];

/// One edge out of a module, named as the specifier actually emitted.
///
/// A dynamic import is deliberately deferred by the author, so it is an edge for dependency
/// purposes but never something to preload.
#[derive(Clone)]
#[non_exhaustive]
pub struct Import {
  pub specifier: String,
  pub dynamic: bool,
  /// Names taken from the target, as the target spells them. A namespace or
  /// dynamic import takes none, since neither names anything at the import.
  pub names: Vec<String>,
}

/// How an emitted asset is named from a module: by the public path when the
/// build has one, else relative to the module through `import.meta.url`. With
/// a map, by the row the driver wrote for it, with nothing emitted.
#[derive(Clone, Default)]
#[non_exhaustive]
pub struct AssetUrls {
  pub root_dir: PathBuf,
  pub out_dir: PathBuf,
  pub public_path: Option<String>,
  pub map: Option<std::sync::Arc<AssetMap>>,
  /// What the names of this build's CSS module classes are worked out under, besides each module's path.
  pub module_scope: Option<String>,
}

/// What a reference to an asset resolves to under a map.
#[non_exhaustive]
pub enum Mapped<'a> {
  /// The driver's row.
  Row(&'a MappedAsset),
  /// A map was given and has no row for the file: the driver has to define it.
  Missing,
  /// No map: the compiler hashes and emits the file itself.
  Unmapped,
}

impl AssetUrls {
  /// What a CSS module at `source` is named by: its key under the build's scope.
  pub fn module_key(&self, source: &Path) -> Option<String> {
    self.key(source).map(|path| snapfire_compiler_wire::css_modules::key(self.module_scope.as_deref(), &path))
  }

  /// The key a file is looked up under in the map: its path under the root
  /// with forward slashes.
  pub fn key(&self, source: &Path) -> Option<String> {
    source.strip_prefix(&self.root_dir).ok().map(crate::graph::slashed)
  }

  pub fn mapped(&self, source: &Path) -> Mapped<'_> {
    let Some(map) = &self.map else { return Mapped::Unmapped };
    match self.key(source).and_then(|key| map.assets.get(&key)) {
      Some(row) => Mapped::Row(row),
      None => Mapped::Missing,
    }
  }

  /// The URL of `asset` as a page serving this build reaches it, when the
  /// public path makes that knowable.
  pub fn public(&self, asset: &Emitted) -> Option<String> {
    let prefix = self.public_path.as_deref()?.trim_end_matches('/');
    let relative = asset.source.strip_prefix(&self.root_dir).ok()?;
    let dir = relative.parent().filter(|p| !p.as_os_str().is_empty());
    Some(match dir {
      Some(dir) => format!("{prefix}/{}/{}", crate::graph::slashed(dir), asset.name),
      None => format!("{prefix}/{}", asset.name),
    })
  }
}

/// What an import became under `asset_binding`.
enum Bound {
  Asset(ModuleItem),
  Kept,
  Other,
}

pub struct ImportRewriter {
  dir: PathBuf,
  aliases: Aliases,
  referenced: Rc<RefCell<Vec<PathBuf>>>,
  externals: Rc<RefCell<Vec<String>>>,
  imports: Rc<RefCell<Vec<Import>>>,
  assets: Rc<RefCell<Vec<Emitted>>>,
  /// Assets the map was asked about and does not name.
  misses: Rc<RefCell<Vec<PathBuf>>>,
  /// The imports of those, held out of the fold so they are neither rewritten nor recorded as references.
  kept: Rc<RefCell<Vec<ModuleItem>>>,
  urls: AssetUrls,
  /// Points every specifier at the `.min` graph, so a minified module never pulls in an
  /// unminified dependency.
  minified: bool,
}

impl ImportRewriter {
  #[allow(clippy::too_many_arguments)]
  pub fn new(
    source: &Path,
    aliases: Aliases,
    referenced: Rc<RefCell<Vec<PathBuf>>>,
    externals: Rc<RefCell<Vec<String>>>,
    imports: Rc<RefCell<Vec<Import>>>,
    assets: Rc<RefCell<Vec<Emitted>>>,
    misses: Rc<RefCell<Vec<PathBuf>>>,
    urls: AssetUrls,
    minified: bool,
  ) -> Self {
    Self {
      dir: source.parent().unwrap_or_else(|| Path::new(".")).to_path_buf(),
      aliases,
      referenced,
      externals,
      imports,
      assets,
      misses,
      kept: Rc::new(RefCell::new(Vec::new())),
      urls,
      minified,
    }
  }

  /// The binding an image or font import becomes: a `const` holding the URL
  /// the file is served at, plus the dimensions for an image. Under a map the
  /// row says both; otherwise the file is emitted here and has to sit under
  /// the root or there is nowhere to emit it. `Bound::Kept` is an import of
  /// an asset the map does not define, left as written and not a reference
  /// to copy; `Bound::Other` is not an asset import at all.
  fn asset_binding(&self, local: &Ident, specifier: &str) -> Bound {
    let (path, _) = assets::split_reference(specifier);
    let source = crate::graph::normalise(&self.dir.join(path));
    let Some(kind) = assets::kind(&source) else { return Bound::Other };
    if source.strip_prefix(&self.urls.root_dir).is_err() {
      return Bound::Other;
    }

    let (url, width, height): (Expr, Option<u32>, Option<u32>) = match self.urls.mapped(&source) {
      Mapped::Row(row) => (string(row.url.clone()), row.width, row.height),
      Mapped::Missing => {
        self.misses.borrow_mut().push(source);
        return Bound::Kept;
      }
      Mapped::Unmapped => {
        if !source.is_file() {
          return Bound::Other;
        }
        let Ok(emitted) = assets::emit(&source) else { return Bound::Other };
        let url = match self.urls.public(&emitted) {
          Some(url) => string(url),
          None => {
            let relative = relative_specifier(&self.dir, &source.with_file_name(&emitted.name));
            module_relative_url(relative)
          }
        };
        let (width, height) = (emitted.width, emitted.height);
        self.assets.borrow_mut().push(emitted);
        (url, width, height)
      }
    };

    let init = match kind {
      assets::Kind::Image => {
        let mut props = vec![property("src", url)];
        if let (Some(width), Some(height)) = (width, height) {
          props.push(property("width", number(width)));
          props.push(property("height", number(height)));
        }
        Expr::Object(ObjectLit { span: DUMMY_SP, props })
      }
      assets::Kind::Font => url,
    };

    Bound::Asset(ModuleItem::Stmt(Stmt::Decl(Decl::Var(Box::new(VarDecl {
      span: DUMMY_SP,
      ctxt: Default::default(),
      kind: VarDeclKind::Const,
      declare: false,
      decls: vec![VarDeclarator {
        span: DUMMY_SP,
        name: Pat::Ident(BindingIdent { id: local.clone(), type_ann: None }),
        init: Some(Box::new(init)),
        definite: false,
      }],
    })))))
  }

  /// What an import of a CSS module becomes: a `const` for each name it binds, holding the class names the module answers. The module and each one it composes from stay edges of the graph, as a stylesheet imported for its effect is. `None` when the module cannot be read, which leaves the import as written.
  fn module_binding(&self, import: &swc_core::ecma::ast::ImportDecl, specifier: &str) -> Option<ModuleItem> {
    let (path, _) = assets::split_reference(specifier);
    let source = crate::graph::normalise(&self.dir.join(path));
    let (classes, composed) = crate::css_modules::classes(&self.urls.root_dir, self.urls.module_scope.as_deref(), &source).ok()?;
    let whole = || {
      let props = classes
        .iter()
        .map(|(local, names)| PropOrSpread::Prop(Box::new(Prop::KeyValue(KeyValueProp { key: PropName::Str(Str { span: DUMMY_SP, value: local.as_str().into(), raw: None }), value: Box::new(string(names.clone())) }))))
        .collect();
      Expr::Object(ObjectLit { span: DUMMY_SP, props })
    };
    let mut decls = Vec::new();
    for bound in &import.specifiers {
      let (local, init) = match bound {
        ImportSpecifier::Default(default) => (&default.local, whole()),
        ImportSpecifier::Namespace(namespace) => (&namespace.local, whole()),
        ImportSpecifier::Named(named) => {
          let name = match &named.imported {
            Some(imported) => export_name(imported),
            None => named.local.sym.to_string(),
          };
          (&named.local, string(classes.get(&name)?.clone()))
        }
      };
      decls.push(VarDeclarator { span: DUMMY_SP, name: Pat::Ident(BindingIdent { id: local.clone(), type_ann: None }), init: Some(Box::new(init)), definite: false });
    }
    let mut src = (*import.src).clone();
    self.rewrite(&mut src, false, Vec::new());
    for other in composed {
      let mut src = Str { span: DUMMY_SP, value: relative_specifier(&self.dir, &other).into(), raw: None };
      self.rewrite(&mut src, false, Vec::new());
    }
    Some(match decls.is_empty() {
      true => ModuleItem::Stmt(Stmt::Empty(swc_core::ecma::ast::EmptyStmt { span: DUMMY_SP })),
      false => ModuleItem::Stmt(Stmt::Decl(Decl::Var(Box::new(VarDecl { span: DUMMY_SP, ctxt: Default::default(), kind: VarDeclKind::Const, declare: false, decls })))),
    })
  }

  fn rewrite(&self, src: &mut Str, dynamic: bool, names: Vec<String>) {
    let written = src.value.to_string_lossy();

    let specifier: String = if written.starts_with('.') {
      written.into_owned()
    } else {
      match self.aliases.expand(&written) {
        Some(target) => relative_specifier(&self.dir, &target),
        None => {
          if is_bare(&written) {
            self.externals.borrow_mut().push(written.into_owned());
          }
          return;
        }
      }
    };

    self.referenced.borrow_mut().push(self.dir.join(&specifier));

    let mut resolved = self.resolve(&specifier);

    if self.minified {
      resolved = minified_name(&resolved);
    }

    self.imports.borrow_mut().push(Import {
      specifier: resolved.clone(),
      dynamic,
      names,
    });

    if resolved == src.value.to_string_lossy() {
      return;
    }

    src.value = resolved.into();
    src.raw = None;
  }

  fn resolve(&self, specifier: &str) -> String {
    resolve_specifier(&self.dir, specifier)
  }
}

/// What a relative specifier becomes in the emitted graph, resolved against the directory the
/// importing file sits in.
///
/// Declaration emit resolves specifiers with this too, so a `.d.ts` names what its `.js` names and
/// TypeScript reaches the sibling declaration through the same path the browser uses for the
/// module.
pub fn resolve_specifier(dir: &Path, specifier: &str) -> String {
  let extension = Path::new(specifier)
    .extension()
    .and_then(|e| e.to_str())
    .map(|e| e.to_ascii_lowercase());

  match extension.as_deref() {
    Some(ext) if COMPILED_TO_JS.contains(&ext) || crate::build::WRITTEN_BY_FSR.contains(&ext) => format!("{}.js", &specifier[..specifier.len() - ext.len() - 1]),
    Some(ext) if crate::plugin::claimed(ext).is_some() => specifier.to_string(),
    Some(ext) if BROWSER_READY.contains(&ext) => specifier.to_string(),
    // `./transport.nextjs` beside `transport.nextjs.ts`: the dot is part of the name, not an extension.
    Some(_) if !dir.join(specifier).is_file() && COMPILED_TO_JS.iter().any(|ext| dir.join(format!("{specifier}.{ext}")).is_file()) => format!("{specifier}.js"),
    Some(_) => specifier.to_string(),
    None => {
      let trimmed = specifier.trim_end_matches('/');
      if dir.join(trimmed).is_dir() {
        format!("{trimmed}/index.js")
      } else {
        format!("{specifier}.js")
      }
    }
  }
}

/// `target` as a relative specifier from `dir`, with the `./` a browser needs to
/// tell a path from a package. Pure path arithmetic, so both should be absolute.
pub fn relative_specifier(dir: &Path, target: &Path) -> String {
  let (dir, target) = (crate::graph::normalise(dir), crate::graph::normalise(target));
  let from: Vec<Component> = dir.components().collect();
  let to: Vec<Component> = target.components().collect();
  let shared = from.iter().zip(to.iter()).take_while(|(a, b)| a == b).count();
  let mut parts: Vec<String> = Vec::new();
  for _ in shared..from.len() {
    parts.push("..".to_owned());
  }
  for component in &to[shared..] {
    parts.push(component.as_os_str().to_string_lossy().into_owned());
  }
  if parts.first().is_some_and(|p| p != "..") {
    parts.insert(0, ".".to_owned());
  }
  parts.join("/")
}

/// A name as the exporting module spells it, whether written as an identifier or
/// as a string literal.
pub fn export_name(name: &ModuleExportName) -> String {
  match name {
    ModuleExportName::Ident(ident) => ident.sym.to_string(),
    ModuleExportName::Str(literal) => literal.value.to_string_lossy().into_owned(),
  }
}

/// A specifier only a package resolver can satisfy, which in a browser means an import map. A URL
/// or a root-relative path resolves natively and is nobody's problem.
fn is_bare(specifier: &str) -> bool {
  !specifier.starts_with('/') && !specifier.contains(':')
}

/// Inserts `.min` before the extension of a specifier that names something the compiler emits a
/// minified variant of. Assets have no `.min` counterpart, so they are delivered once and both
/// graphs point at the same copy.
fn minified_name(specifier: &str) -> String {
  for ext in ["js", "mjs", "css"].iter().chain(snapfire_compiler_wire::EXTENSIONS) {
    if let Some(stem) = specifier.strip_suffix(&format!(".{ext}")) {
      return format!("{stem}.min.{ext}");
    }
  }

  specifier.to_string()
}

fn string(value: String) -> Expr {
  Expr::Lit(Lit::Str(Str { span: DUMMY_SP, value: value.into(), raw: None }))
}

fn number(value: u32) -> Expr {
  Expr::Lit(Lit::Num(Number { span: DUMMY_SP, value: f64::from(value), raw: None }))
}

fn property(key: &str, value: Expr) -> PropOrSpread {
  PropOrSpread::Prop(Box::new(Prop::KeyValue(KeyValueProp {
    key: PropName::Ident(IdentName::new(key.into(), DUMMY_SP)),
    value: Box::new(value),
  })))
}

/// `new URL(relative, import.meta.url).href`, which the browser resolves
/// against the module rather than the page, so the build stays mountable
/// anywhere.
fn module_relative_url(relative: String) -> Expr {
  let meta_url = Expr::Member(MemberExpr {
    span: DUMMY_SP,
    obj: Box::new(Expr::MetaProp(MetaPropExpr { span: DUMMY_SP, kind: MetaPropKind::ImportMeta })),
    prop: MemberProp::Ident(IdentName::new("url".into(), DUMMY_SP)),
  });
  let constructed = Expr::New(NewExpr {
    span: DUMMY_SP,
    ctxt: Default::default(),
    callee: Box::new(Expr::Ident(Ident::new_no_ctxt("URL".into(), DUMMY_SP))),
    args: Some(vec![
      ExprOrSpread { spread: None, expr: Box::new(string(relative)) },
      ExprOrSpread { spread: None, expr: Box::new(meta_url) },
    ]),
    type_args: None,
  });
  Expr::Member(MemberExpr {
    span: DUMMY_SP,
    obj: Box::new(constructed),
    prop: MemberProp::Ident(IdentName::new("href".into(), DUMMY_SP)),
  })
}

impl Fold for ImportRewriter {
  /// An image or font imported as a default binding is replaced by a `const`
  /// before the import itself is rewritten, so it never becomes an edge in the
  /// module graph. Any other shape of import is left to resolve as written.
  fn fold_module_items(&mut self, items: Vec<ModuleItem>) -> Vec<ModuleItem> {
    let items: Vec<ModuleItem> = items
      .into_iter()
      .map(|item| {
        let ModuleItem::ModuleDecl(ModuleDecl::Import(import)) = &item else {
          return item;
        };
        let written = import.src.value.to_string_lossy();
        let specifier = match self.aliases.expand(&written) {
          Some(target) if !written.starts_with('.') => relative_specifier(&self.dir, &target),
          _ => written.into_owned(),
        };
        if specifier.starts_with('.') && import.specifiers.is_empty() && specifier.to_ascii_lowercase().ends_with(".css") {
          let mut src = (*import.src).clone();
          self.rewrite(&mut src, false, Vec::new());
          return ModuleItem::Stmt(Stmt::Empty(swc_core::ecma::ast::EmptyStmt { span: DUMMY_SP }));
        }
        if specifier.starts_with('.') && snapfire_compiler_wire::css_modules::is_module(&specifier) {
          return self.module_binding(import, &specifier).unwrap_or(item);
        }
        if !specifier.starts_with('.') || import.specifiers.len() != 1 {
          return item;
        }
        let ImportSpecifier::Default(default) = &import.specifiers[0] else {
          return item;
        };
        match self.asset_binding(&default.local, &specifier) {
          Bound::Asset(bound) => bound,
          Bound::Kept => {
            self.kept.borrow_mut().push(item);
            ModuleItem::Stmt(Stmt::Empty(swc_core::ecma::ast::EmptyStmt { span: DUMMY_SP }))
          }
          Bound::Other => item,
        }
      })
      .collect();

    items.fold_children_with(self)
  }

  fn fold_import_decl(&mut self, mut n: swc_core::ecma::ast::ImportDecl) -> swc_core::ecma::ast::ImportDecl {
    let names = n
      .specifiers
      .iter()
      .filter_map(|specifier| match specifier {
        ImportSpecifier::Named(named) if !named.is_type_only => Some(match &named.imported {
          Some(imported) => export_name(imported),
          None => named.local.sym.to_string(),
        }),
        ImportSpecifier::Default(_) => Some("default".to_string()),
        // A namespace binding names nothing, so there is nothing to check.
        ImportSpecifier::Namespace(_) | ImportSpecifier::Named(_) => None,
      })
      .collect();

    self.rewrite(&mut n.src, false, names);
    n
  }

  fn fold_named_export(&mut self, mut n: swc_core::ecma::ast::NamedExport) -> swc_core::ecma::ast::NamedExport {
    if let Some(src) = &mut n.src {
      let names = n
        .specifiers
        .iter()
        .filter_map(|specifier| match specifier {
          ExportSpecifier::Named(named) if !named.is_type_only => Some(export_name(&named.orig)),
          ExportSpecifier::Default(default) => Some(default.exported.sym.to_string()),
          ExportSpecifier::Namespace(_) | ExportSpecifier::Named(_) => None,
        })
        .collect();

      self.rewrite(src, false, names);
    }
    n
  }

  fn fold_export_all(&mut self, mut n: swc_core::ecma::ast::ExportAll) -> swc_core::ecma::ast::ExportAll {
    self.rewrite(&mut n.src, false, Vec::new());
    n
  }

  fn fold_call_expr(&mut self, n: CallExpr) -> CallExpr {
    let mut n = n.fold_children_with(self);

    if matches!(n.callee, Callee::Import(_))
      && let Some(arg) = n.args.first_mut()
      && arg.spread.is_none()
      && let Expr::Lit(Lit::Str(src)) = &mut *arg.expr
    {
      self.rewrite(src, true, Vec::new());
    }

    n
  }
}

#[non_exhaustive]
pub struct StripConsole {
  pub strip_log: bool,
  pub strip_debug: bool,
}

impl StripConsole {
  fn is_stripped(&self, stmt: &Stmt) -> bool {
    let Stmt::Expr(ExprStmt { expr, .. }) = stmt else {
      return false;
    };
    let Expr::Call(call) = &**expr else {
      return false;
    };
    let Callee::Expr(callee) = &call.callee else {
      return false;
    };
    let Expr::Member(MemberExpr { obj, prop, .. }) = &**callee else {
      return false;
    };
    let Expr::Ident(obj) = &**obj else {
      return false;
    };

    if obj.sym != "console" {
      return false;
    }

    let MemberProp::Ident(prop) = prop else {
      return false;
    };

    (self.strip_log && prop.sym == "log") || (self.strip_debug && prop.sym == "debug")
  }
}

impl Fold for StripConsole {
  fn fold_stmts(&mut self, stmts: Vec<Stmt>) -> Vec<Stmt> {
    let stmts = stmts.fold_children_with(self);
    stmts.into_iter().filter(|stmt| !self.is_stripped(stmt)).collect()
  }

  fn fold_module_items(&mut self, items: Vec<ModuleItem>) -> Vec<ModuleItem> {
    let items = items.fold_children_with(self);

    items
      .into_iter()
      .filter(|item| match item {
        ModuleItem::Stmt(stmt) => !self.is_stripped(stmt),
        _ => true,
      })
      .collect()
  }
}

/// The `Intl` constructors whose first argument is the locale.
const FORMATTERS: [&str; 6] = ["NumberFormat", "DateTimeFormat", "ListFormat", "PluralRules", "Collator", "RelativeTimeFormat"];

/// A formatter, `toLocaleString`, `toLocaleDateString`, `toLocaleTimeString`, `toLocaleUpperCase`, `toLocaleLowerCase` or `localeCompare` written with no locale, or with `undefined`, given `localeTag()` from `specifier`, so the browser formats and maps case under the page's locale as the server does rather than under its own language. A call that names a locale is left as written, and so is a local named `Intl`.
pub struct PageLocale {
  specifier: String,
  unresolved: Mark,
  local: Ident,
  used: bool,
}

impl PageLocale {
  pub fn new(specifier: String, unresolved: Mark) -> Self {
    let local = Ident::new("__sf_localeTag".into(), DUMMY_SP, SyntaxContext::empty().apply_mark(Mark::new()));
    Self { specifier, unresolved, local, used: false }
  }

  fn is_global(&self, id: &Ident, name: &str) -> bool {
    id.sym == name && id.ctxt.outer() == self.unresolved
  }

  /// An `Intl.<formatter>` callee.
  fn is_formatter(&self, callee: &Expr) -> bool {
    match callee {
      Expr::Member(MemberExpr { obj, prop: MemberProp::Ident(prop), .. }) => matches!(&**obj, Expr::Ident(id) if self.is_global(id, "Intl")) && FORMATTERS.contains(&&*prop.sym),
      _ => false,
    }
  }

  /// Puts `localeTag()` at `at` in `args` when nothing or `undefined` is there; a spread before it leaves the call as written.
  fn give(&mut self, args: &mut Vec<ExprOrSpread>, at: usize) {
    if args.iter().take(at + 1).any(|a| a.spread.is_some()) || args.len() < at {
      return;
    }
    let call = ExprOrSpread {
      spread: None,
      expr: Box::new(Expr::Call(CallExpr { span: DUMMY_SP, ctxt: Default::default(), callee: Callee::Expr(Box::new(Expr::Ident(self.local.clone()))), args: Vec::new(), type_args: None })),
    };
    match args.get(at) {
      None => args.push(call),
      Some(ExprOrSpread { expr, .. }) if matches!(&**expr, Expr::Ident(id) if self.is_global(id, "undefined")) => args[at] = call,
      Some(_) => return,
    }
    self.used = true;
  }
}

impl Fold for PageLocale {
  fn fold_new_expr(&mut self, n: NewExpr) -> NewExpr {
    let mut n = n.fold_children_with(self);
    if self.is_formatter(&n.callee) {
      let mut args = n.args.take().unwrap_or_default();
      self.give(&mut args, 0);
      n.args = Some(args);
    }
    n
  }

  fn fold_call_expr(&mut self, n: CallExpr) -> CallExpr {
    let mut n = n.fold_children_with(self);
    let Callee::Expr(callee) = &n.callee else { return n };
    let at = match &**callee {
      callee if self.is_formatter(callee) => Some(0),
      Expr::Member(MemberExpr { prop: MemberProp::Ident(prop), .. }) => match &*prop.sym {
        "toLocaleString" | "toLocaleDateString" | "toLocaleTimeString" | "toLocaleUpperCase" | "toLocaleLowerCase" => Some(0),
        "localeCompare" if !n.args.is_empty() => Some(1),
        _ => None,
      },
      _ => None,
    };
    if let Some(at) = at {
      self.give(&mut n.args, at);
    }
    n
  }

  fn fold_module_items(&mut self, items: Vec<ModuleItem>) -> Vec<ModuleItem> {
    let mut items = items.fold_children_with(self);
    if self.used {
      let import = ImportDecl {
        span: DUMMY_SP,
        specifiers: vec![ImportSpecifier::Named(ImportNamedSpecifier {
          span: DUMMY_SP,
          local: self.local.clone(),
          imported: Some(ModuleExportName::Ident(Ident::new_no_ctxt("localeTag".into(), DUMMY_SP))),
          is_type_only: false,
        })],
        src: Box::new(Str { span: DUMMY_SP, value: self.specifier.clone().into(), raw: None }),
        type_only: false,
        with: None,
        phase: Default::default(),
      };
      items.insert(0, ModuleItem::ModuleDecl(ModuleDecl::Import(import)));
    }
    items
  }
}

/// What a call of one of these on a value is routed through in the replay module, which exports a function of the same name taking the value first.
const REPLAYED_METHODS: [&str; 4] = ["toLocaleString", "toLocaleDateString", "toLocaleTimeString", "localeCompare"];

/// Every use of the global `Intl` and every call of a [`REPLAYED_METHODS`] method on a value routed through `specifier`, whose `Intl` and functions answer a call the server made while it rendered a hydrating island with the server's result. A local named `Intl`, an optional call and a call on `super` are left as written.
pub struct IntlReplay {
  specifier: String,
  unresolved: Mark,
  locals: Vec<(&'static str, Ident)>,
  used: Vec<&'static str>,
}

impl IntlReplay {
  pub fn new(specifier: String, unresolved: Mark) -> Self {
    let locals = std::iter::once("Intl").chain(REPLAYED_METHODS).map(|name| (name, Ident::new(format!("__sf_{name}").into(), DUMMY_SP, SyntaxContext::empty().apply_mark(Mark::new())))).collect();
    Self { specifier, unresolved, locals, used: Vec::new() }
  }

  fn local(&mut self, name: &str) -> Ident {
    let (name, ident) = self.locals.iter().find(|(n, _)| *n == name).expect("a replayed name");
    if !self.used.contains(name) {
      self.used.push(name);
    }
    ident.clone()
  }
}

impl Fold for IntlReplay {
  fn fold_expr(&mut self, e: Expr) -> Expr {
    let e = e.fold_children_with(self);
    match e {
      Expr::Ident(id) if id.sym == "Intl" && id.ctxt.outer() == self.unresolved => Expr::Ident(self.local("Intl")),
      Expr::Call(mut call) => {
        let Callee::Expr(callee) = &mut call.callee else { return Expr::Call(call) };
        let Expr::Member(MemberExpr { obj, prop: MemberProp::Ident(prop), .. }) = &mut **callee else { return Expr::Call(call) };
        let Some(method) = REPLAYED_METHODS.iter().find(|m| prop.sym == **m) else { return Expr::Call(call) };
        let target = std::mem::replace(obj, Box::new(Expr::Invalid(Invalid { span: DUMMY_SP })));
        let target = match *target {
          Expr::Paren(ParenExpr { expr, .. }) => expr,
          other => Box::new(other),
        };
        let mut args = vec![ExprOrSpread { spread: None, expr: target }];
        args.append(&mut call.args);
        call.callee = Callee::Expr(Box::new(Expr::Ident(self.local(method))));
        call.args = args;
        Expr::Call(call)
      }
      other => other,
    }
  }

  fn fold_module_items(&mut self, items: Vec<ModuleItem>) -> Vec<ModuleItem> {
    let mut items = items.fold_children_with(self);
    if self.used.is_empty() {
      return items;
    }
    let mut used = self.used.clone();
    used.sort_unstable();
    let specifiers = used
      .into_iter()
      .map(|name| {
        let local = self.locals.iter().find(|(n, _)| *n == name).map(|(_, ident)| ident.clone()).expect("a replayed name");
        ImportSpecifier::Named(ImportNamedSpecifier { span: DUMMY_SP, local, imported: Some(ModuleExportName::Ident(Ident::new_no_ctxt(name.into(), DUMMY_SP))), is_type_only: false })
      })
      .collect();
    let import = ImportDecl { span: DUMMY_SP, specifiers, src: Box::new(Str { span: DUMMY_SP, value: self.specifier.clone().into(), raw: None }), type_only: false, with: None, phase: Default::default() };
    items.insert(0, ModuleItem::ModuleDecl(ModuleDecl::Import(import)));
    items
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_relative_specifier_walks_up_then_down_with_a_dot_when_it_stays_below() {
    assert_eq!(relative_specifier(Path::new("/app/routes/index"), Path::new("/app/src/ui/Header")), "../../src/ui/Header");
    assert_eq!(relative_specifier(Path::new("/app/src/ui"), Path::new("/app/src/ui/Stars")), "./Stars");
    assert_eq!(relative_specifier(Path::new("/app/src"), Path::new("/app/src/ui/Stars")), "./ui/Stars");
    assert_eq!(relative_specifier(Path::new("/app/src/ui"), Path::new("/app/generated/client")), "../../generated/client");
  }
}
