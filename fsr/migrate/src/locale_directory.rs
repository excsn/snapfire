//! A route directory named for the locale, `app/routes/[lang]/`, moved up one directory once `[locales]` is declared. The host takes a supported locale off the front of the path before it routes, so no request for a locale reaches the directory. What read the parameter reads the request's locale.

use std::collections::{BTreeMap, BTreeSet};

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, BindingPattern, Expression, Statement};
use oxc_ast_visit::{walk, Visit};
use oxc_span::{GetSpan, Span};
use oxc_syntax::scope::ScopeFlags;

use crate::edit::Edits;
use crate::items::{describe, line_range, prune, tidy};
use crate::lift::{ctx_type, props_name, route_id};
use crate::navigation::with_comma;
use crate::relocate::{dirname, relocate, script_blocks, Aliases};
use crate::syntax::{export_ident, import_specifiers, is_script, key_name, lossy, parse, Parsed};
use crate::zod::mentions;
use crate::{Pass, Report, Tree};

/// The names a route parameter that holds the locale goes by.
const NAMES: [&str; 4] = ["locale", "lang", "lng", "language"];
const ROUTES: &str = "app/routes";
const REACT_ADAPTER: &str = "@snapfire/fsr/client/react";
const SVELTE_ADAPTER: &str = "@snapfire/fsr/client/svelte";
const READ: &str = "The locale is `ctx.locale` in a loader and `useLocale()` in a component";

pub(crate) struct LocaleDirectory;

impl Pass for LocaleDirectory {
  fn name(&self) -> &'static str {
    "locale-directory"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let Some((dir, name)) = held(tree) else { return };
    if !report.config.iter().any(|table| table.starts_with("[locales]")) {
      let Some(listed) = crate::static_locales::listed(tree, &dir, name) else { return };
      let supported: Vec<String> = listed.locales.iter().map(|tag| format!("{tag:?}")).collect();
      report.config.push(format!("[locales]\nsupported = [{}]\ndefault = {:?}\n", supported.join(", "), listed.default));
      let named = match listed.locales.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => listed.locales.join(""),
      };
      report.note(&listed.file, 0, format!("`[locales]` is declared from the locales `{}` listed for `[{name}]`: {named}, with {} the default. FSR picks a request's locale from the path, the cookie and the `Accept-Language` header itself, so a middleware that redirected to a locale can go", listed.function, listed.default));
    }
    let above = dirname(&dir).to_owned();
    let within = format!("{dir}/");
    let inside: Vec<String> = tree.paths().filter(|path| path.starts_with(&within)).map(str::to_owned).collect();
    let held_locale = format!("`[{name}]` held the locale in the path, which FSR reads from the front of the path itself");

    let answered_above = inside.iter().find_map(|path| {
      let moved = format!("{above}/{}", &path[within.len()..]);
      let kind = ["page.", "route."].into_iter().find(|kind| moved.rsplit('/').next().is_some_and(|file| file.starts_with(kind)))?;
      let beside = format!("{}/{kind}", dirname(&moved));
      tree.paths().find(|other| other.starts_with(&beside)).map(|other| (other.to_owned(), path.clone()))
    });
    let group = format!("{above}/({name})");
    let grouped = inside.iter().any(|path| tree.contains(&format!("{above}/{}", &path[within.len()..])));
    let into = match answered_above {
      Some((other, own)) => {
        report.note(&dir, 0, format!("{held_locale}, so no request for a locale reaches this directory. Its files were left where they are, since `{other}` already answers the address `{own}` would move to. Keep one of the two, move the rest up one directory and read the locale with `ctx.locale` in a loader and `useLocale()` in a component"));
        return;
      }
      None if grouped && tree.paths().any(|path| path.starts_with(&format!("{group}/"))) => {
        report.note(&dir, 0, format!("{held_locale}, so no request for a locale reaches this directory. Its files were left where they are, since the directory above holds files of the same names and a route group `({name})` already. Move them up one directory and read the locale with `ctx.locale` in a loader and `useLocale()` in a component"));
        return;
      }
      None if grouped => group,
      None => above.clone(),
    };

    let moves: BTreeMap<String, String> = tree.paths().map(|path| (path.to_owned(), path.strip_prefix(&within).map_or_else(|| path.to_owned(), |rest| format!("{into}/{rest}")))).collect();
    let aliases = Aliases::default().with("@src/*", "app/src/*").with("@routes/*", "app/routes/*");
    let mut unread = Report::default();
    *tree = relocate(tree, &moves, &aliases, &mut unread);
    for note in unread.notes.iter().filter(|note| note.file.starts_with(&within)) {
      report.note(&moves[&note.file], note.line, note.message.clone());
    }
    for note in &mut report.notes {
      if let Some(moved) = moves.get(&note.file).filter(|_| note.file.starts_with(&within)) {
        note.file = moved.clone();
      }
    }

    for old in &inside {
      let new = &moves[old];
      let Some(text) = tree.text(new).map(str::to_owned) else { continue };
      let rewritten = match new {
        new if new.ends_with(".svelte") => svelte(&text, name).unwrap_or(text),
        new if is_script(new) => script(old, new, &text, name, report),
        _ => text,
      };
      for line in left(new, &rewritten, name) {
        report.note(new, line, format!("still reads the `{name}` parameter, which the path no longer holds. {READ}"));
      }
      tree.insert(new.clone(), rewritten);
    }
    match into == above {
      true => report.note(&above, 0, format!("{held_locale}, so its files moved up one directory. {READ}")),
      false => report.note(&above, 0, format!("{held_locale}, so its files moved into the route group `({name})`, which adds nothing to the path and keeps the layout they had under the one above. {READ}")),
    }
  }
}

/// The directory under `app/routes/` that is named for the locale and has nothing but route groups above it, with the parameter's name.
fn held(tree: &Tree) -> Option<(String, &'static str)> {
  for path in tree.paths() {
    let Some((dirs, _)) = path.strip_prefix(ROUTES).and_then(|rest| rest.strip_prefix('/')).and_then(|rest| rest.rsplit_once('/')) else { continue };
    let mut dir = ROUTES.to_owned();
    for segment in dirs.split('/') {
      dir = format!("{dir}/{segment}");
      if let Some(name) = NAMES.iter().find(|name| segment.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) == Some(**name)) {
        return Some((dir, name));
      }
      if !(segment.starts_with('(') && segment.ends_with(')')) {
        break;
      }
    }
  }
  None
}

/// The lines of `text` that read `params.name` still.
fn left(path: &str, text: &str, name: &str) -> Vec<usize> {
  if is_script(path) {
    let allocator = Allocator::default();
    let Ok(parsed) = parse(&allocator, path, text) else { return Vec::new() };
    let mut found = Found::new(name, hooks(&parsed));
    found.visit_program(&parsed.program);
    let mut lines: Vec<usize> = found.members.iter().filter(|member| found.ours(&member.from, member.whole)).map(|member| parsed.line(member.whole)).chain(found.taken.iter().filter(|taken| found.ours(&taken.from, taken.declaration)).map(|taken| parsed.line(taken.declaration))).collect();
    lines.sort_unstable();
    lines.dedup();
    return lines;
  }
  let read = format!("params.{name}");
  let word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '$';
  text.lines().enumerate().filter(|(_, line)| line.match_indices(&read).any(|(at, _)| !line[at + read.len()..].chars().next().is_some_and(word))).map(|(n, _)| n + 1).collect()
}

/// A Svelte component's `$params.name` as `$locale`, the store of `useLocale()`. `None` when it reads none or holds a `locale` of its own.
fn svelte(text: &str, name: &str) -> Option<String> {
  let read = format!("$params.{name}");
  let block = script_blocks(text).into_iter().find(|block| text[block.clone()].contains(SVELTE_ADAPTER))?;
  let script = &text[block.clone()];
  let import = script.lines().find(|line| line.contains(SVELTE_ADAPTER) && line.trim_start().starts_with("import"))?;
  let stored = script.lines().find(|line| line.trim() == "const params = useParams();")?;
  if !mentions(text, &read) || mentions(text, "locale") || mentions(text, "$locale") {
    return None;
  }
  let word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '$';
  let mut rewritten = String::with_capacity(text.len());
  let mut at = 0;
  for (found, _) in text.match_indices(&read) {
    if text[found + read.len()..].chars().next().is_some_and(word) {
      continue;
    }
    rewritten.push_str(&text[at..found]);
    rewritten.push_str("$locale");
    at = found + read.len();
  }
  rewritten.push_str(&text[at..]);

  let indent: String = stored.chars().take_while(|c| c.is_whitespace()).collect();
  let apart = rewritten.replacen(stored, "", 1).replacen(import, "", 1);
  let params_read = mentions(&apart, "params") || mentions(&apart, "$params");
  let mut names: Vec<&str> = import.split_once('{').and_then(|(_, rest)| rest.split_once('}')).map(|(names, _)| names.split(',').map(str::trim).filter(|name| !name.is_empty()).collect()).unwrap_or_default();
  if !params_read {
    names.retain(|name| *name != "useParams");
  }
  names.push("useLocale");
  let lines = format!("{indent}import {{ {} }} from \"{SVELTE_ADAPTER}\";", names.join(", "));
  let locale = format!("{indent}const locale = useLocale();");
  let rewritten = rewritten.replacen(import, &lines, 1);
  Some(rewritten.replacen(stored, &if params_read { format!("{stored}\n{locale}") } else { locale }, 1))
}

/// A moved script with the types named for its route renamed, each read of the parameter rewritten and the paths it listed for the parameter alone taken out.
fn script(old: &str, new: &str, text: &str, name: &str, report: &mut Report) -> String {
  let mut text = text.to_owned();
  let (ctx_old, ctx_new) = (ctx_type(old), ctx_type(new));
  if ctx_old != ctx_new {
    text = text.replace(&ctx_old, &ctx_new);
  }
  let (props_old, props_new) = (props_name(&route_id(old)), props_name(&route_id(new)));
  if mentions(&text, &props_old) {
    text = renamed(&text, &props_old, &props_new);
  }
  text = reads(new, &text, name).unwrap_or(text);
  listed(new, &text, name, report)
}

/// `text` with each whole word `from` written as `to`.
fn renamed(text: &str, from: &str, to: &str) -> String {
  let word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '$';
  let mut out = String::with_capacity(text.len());
  let mut at = 0;
  for (found, _) in text.match_indices(from) {
    if text[..found].chars().next_back().is_some_and(word) || text[found + from.len()..].chars().next().is_some_and(word) {
      continue;
    }
    out.push_str(&text[at..found]);
    out.push_str(to);
    at = found + from.len();
  }
  out.push_str(&text[at..]);
  out
}

/// The route's `paths` or `generateStaticParams` taken out when the route has no parameter left, with what it alone read. One that lists the parameter beside others is noted.
fn listed(path: &str, text: &str, name: &str, report: &mut Report) -> String {
  let allocator = Allocator::default();
  let Ok(parsed) = parse(&allocator, path, text) else { return text.to_owned() };
  let mut edits = Edits::default();
  let mut read: BTreeSet<String> = BTreeSet::new();
  for item in parsed.body() {
    if !matches!(item, Statement::ExportDeclaration(_)) {
      continue;
    }
    let described = describe(item, &parsed);
    if !described.binds.iter().any(|bound| bound == "paths" || bound == "generateStaticParams") {
      continue;
    }
    match dirname(path).contains('[') {
      false => {
        edits.replace(line_range(text, described.range.clone()), "");
        read.extend(described.reads);
      }
      true if mentions(&text[described.range.clone()], name) => report.note(path, parsed.line(item.span()), format!("`{}` lists `{name}` among each path's parameters, which the path no longer holds, so take it out of each", described.binds[0])),
      true => {}
    }
  }
  if edits.is_empty() {
    return text.to_owned();
  }
  tidy(&prune(path, &edits.apply(text), &read))
}

/// The names the file imports the React adapter's `useParams` under.
fn hooks(parsed: &Parsed) -> Vec<String> {
  let mut out = Vec::new();
  for item in parsed.body() {
    let Statement::ImportDeclaration(import) = item else { continue };
    if lossy(import.source.value) != REACT_ADAPTER {
      continue;
    }
    for specifier in import_specifiers(import) {
      let js::ImportDeclarationSpecifier::ImportSpecifier(named) = specifier else { continue };
      if export_ident(&named.imported) == Some("useParams") {
        out.push(named.local.name.to_string());
      }
    }
  }
  out
}

/// `text` with each read of the parameter `name` reading the request's locale: `locale` of a loader's context and `useLocale()` in a component. `None` when the script reads none.
fn reads(path: &str, text: &str, name: &str) -> Option<String> {
  let allocator = Allocator::default();
  let parsed = parse(&allocator, path, text).ok()?;
  let mut found = Found::new(name, hooks(&parsed));
  found.visit_program(&parsed.program);
  let top = parsed.body().iter().flat_map(|item| describe(item, &parsed).binds).collect();
  let mut rewrite = Rewrite { text, parsed: &parsed, found: &found, top, edits: Edits::default() };
  rewrite.contexts();
  rewrite.whole_contexts();
  rewrite.component();
  (!rewrite.edits.is_empty()).then(|| rewrite.edits.apply(text))
}

struct Rewrite<'t, 'p, 'a, 'n> {
  text: &'t str,
  parsed: &'p Parsed<'a>,
  found: &'p Found<'n>,
  /// The names the module binds at its top.
  top: Vec<String>,
  edits: Edits,
}

impl Rewrite<'_, '_, '_, '_> {
  /// Whether `locale` names something already, in the module's top or inside `within`. Without `within`, anywhere.
  fn binds_locale(&self, within: Option<Span>) -> bool {
    self.top.iter().any(|bound| bound == "locale") || self.found.bindings.iter().any(|(bound, at)| bound == "locale" && within.is_none_or(|within| inside(within, *at)))
  }

  fn source(&self, span: Span) -> &str {
    &self.text[self.parsed.range(span)]
  }

  /// `properties` as the pattern of a context, with `locale` bound to `local`.
  fn pattern(&mut self, context: &Context, mut properties: Vec<String>, local: Option<&str>) {
    properties.extend(local.map(|local| if local == "locale" { local.to_owned() } else { format!("locale: {local}") }));
    properties.extend(context.rest.map(|rest| self.source(rest).to_owned()));
    self.edits.replace(self.parsed.range(context.pattern), format!("{{ {} }}", properties.join(", ")));
  }

  /// A loader that names `params` in its context: each read of the parameter reads `locale` and the context binds it. `params` goes from the context when nothing reads it any longer.
  fn contexts(&mut self) {
    let found = self.found;
    for (n, context) in found.contexts.iter().enumerate() {
      let innermost = |at: Span| found.contexts.iter().enumerate().filter(|(_, other)| inside(other.function, at) && other.local == context.local).min_by_key(|(_, other)| other.function.size()).is_some_and(|(m, _)| m == n);
      let others = |params: bool| context.properties.iter().filter(|(key, _)| params || key.as_deref() != Some("params")).map(|(_, span)| self.source(*span).to_owned()).collect::<Vec<String>>();
      if let Some(local) = &context.nested {
        let kept: Vec<&str> = context.nested_kept.iter().map(|span| self.source(*span)).collect();
        let mut properties = others(false);
        if !kept.is_empty() {
          properties.push(format!("params: {{ {} }}", kept.join(", ")));
        }
        self.pattern(context, properties, Some(local));
        continue;
      }
      let Some(params) = &context.local else { continue };
      let from = From::Name(params.clone());
      let members: Vec<&Member> = found.members.iter().filter(|member| member.from == from && innermost(member.whole)).collect();
      let taken: Vec<&Taken> = found.taken.iter().filter(|taken| taken.from == from && taken.local.is_some() && innermost(taken.declaration)).collect();
      if members.is_empty() && taken.is_empty() {
        continue;
      }
      let locale = match &context.locale {
        Some(bound) => bound.clone(),
        None if self.binds_locale(Some(context.function)) => "requestLocale".to_owned(),
        None => "locale".to_owned(),
      };
      let used = found.references.iter().filter(|(reference, at)| reference == params && innermost(*at)).count();
      let properties = others(used > members.len() + taken.iter().filter(|taken| taken.alone).count());
      for member in &members {
        self.edits.replace(self.parsed.range(member.whole), locale.clone());
      }
      for taken in &taken {
        rebound(self.text, self.parsed, taken, &locale, &mut self.edits);
      }
      self.pattern(context, properties, context.locale.is_none().then_some(locale.as_str()));
    }
  }

  /// A loader that takes its context whole: `ctx.params.lang` is `ctx.locale`.
  fn whole_contexts(&mut self) {
    let found = self.found;
    let whole = |ctx: &String, at: Span| found.wholes.iter().any(|(whole, function)| whole == ctx && inside(*function, at));
    for member in &found.members {
      if let From::Deep(ctx) = &member.from {
        if whole(ctx, member.whole) {
          self.edits.replace(self.parsed.range(member.whole), format!("{ctx}.locale"));
        }
      }
    }
    for taken in &found.taken {
      if let From::Deep(ctx) = &taken.from {
        if taken.local.is_some() && whole(ctx, taken.declaration) {
          rebound(self.text, self.parsed, taken, &format!("{ctx}.locale"), &mut self.edits);
        }
      }
    }
  }

  /// A component: what `useParams()` answered for the parameter is what `useLocale()` answers. `useParams` goes from the import when nothing calls it any longer.
  fn component(&mut self) {
    let found = self.found;
    let (text, parsed) = (self.text, self.parsed);
    let locale = if self.binds_locale(None) { "requestLocale" } else { "locale" };
    let mut calls_gone = 0;
    let mut reads_locale = false;
    for member in found.members.iter().filter(|member| member.from == From::Hook) {
      self.edits.replace(parsed.range(member.whole), "useLocale()");
      calls_gone += 1;
      reads_locale = true;
    }
    for taken in found.taken.iter().filter(|taken| taken.from == From::Hook && taken.local.is_some()) {
      calls_gone += usize::from(rebound(text, parsed, taken, "useLocale()", &mut self.edits));
      reads_locale = true;
    }
    for held in &found.hooked {
      let from = From::Name(held.name.clone());
      let members: Vec<&Member> = found.members.iter().filter(|member| member.from == from).collect();
      let taken: Vec<&Taken> = found.taken.iter().filter(|taken| taken.from == from && taken.local.is_some()).collect();
      if members.is_empty() && taken.is_empty() {
        continue;
      }
      reads_locale = true;
      let mut handled = members.len();
      for member in &members {
        self.edits.replace(parsed.range(member.whole), locale);
      }
      for taken in &taken {
        handled += usize::from(rebound(text, parsed, taken, "useLocale()", &mut self.edits));
      }
      let used = found.references.iter().filter(|(reference, _)| *reference == held.name).count();
      let declaration = parsed.range(held.declaration);
      let indent = text[line_range(text, declaration.clone()).start..declaration.start].to_owned();
      let bound = (!members.is_empty()).then(|| format!("const {locale} = useLocale();"));
      match (used == handled, bound) {
        (true, Some(bound)) => self.edits.replace(declaration, bound),
        (true, None) => self.edits.replace(line_range(text, declaration), ""),
        (false, Some(bound)) => self.edits.replace(declaration.end..declaration.end, format!("\n{indent}{bound}")),
        (false, None) => {}
      }
      calls_gone += usize::from(used == handled);
    }
    if !reads_locale {
      return;
    }
    let calls = found.references.iter().filter(|(reference, _)| found.hooks.contains(reference)).count();
    let adapter = parsed.body().iter().find_map(|item| match item {
      Statement::ImportDeclaration(import) if lossy(import.source.value) == REACT_ADAPTER && !import.import_kind.is_type() => Some(import),
      _ => None,
    });
    let Some(import) = adapter else { return };
    let is_hook = |specifier: &js::ImportDeclarationSpecifier| matches!(specifier, js::ImportDeclarationSpecifier::ImportSpecifier(named) if export_ident(&named.imported) == Some("useParams"));
    let mut names: Vec<&str> = import_specifiers(import).iter().filter(|specifier| calls > calls_gone || !is_hook(specifier)).map(|specifier| &text[parsed.range(specifier.span())]).collect();
    if !names.contains(&"useLocale") {
      names.push("useLocale");
    }
    self.edits.replace(line_range(text, parsed.range(import.span)), format!("import {{ {} }} from \"{REACT_ADAPTER}\";\n", names.join(", ")));
  }
}

/// Writes the parameter a destructuring took as a binding of its own, `const lang = locale`. Answers whether the destructuring is gone whole, which leaves what it read one read fewer.
fn rebound(text: &str, parsed: &Parsed, taken: &Taken, value: &str, edits: &mut Edits) -> bool {
  let Some(local) = &taken.local else { return false };
  let declaration = parsed.range(taken.declaration);
  let ended = if text[declaration.clone()].ends_with(';') { ";" } else { "" };
  let binding = format!("{} {local} = {value}", taken.kind);
  if taken.alone {
    edits.replace(declaration, format!("{binding}{ended}"));
    return true;
  }
  let indent: String = text[line_range(text, declaration.clone()).start..declaration.start].to_owned();
  edits.replace(with_comma(text, parsed.range(taken.property)), "");
  edits.replace(declaration.end..declaration.end, format!("\n{indent}{binding};"));
  false
}

fn inside(outer: Span, inner: Span) -> bool {
  outer.start <= inner.start && inner.end <= outer.end
}

/// Where a read of the parameter takes it from.
#[derive(PartialEq, Eq)]
enum From {
  /// `params.lang`, by the name `params` goes by.
  Name(String),
  /// `ctx.params.lang`, by the name the context goes by.
  Deep(String),
  /// `useParams().lang`.
  Hook,
}

/// `object.name`.
struct Member {
  whole: Span,
  from: From,
}

/// `const { name } = object`.
struct Taken {
  declaration: Span,
  kind: &'static str,
  /// The parameter's property in the pattern.
  property: Span,
  /// The name the parameter is bound to, when the property binds one name.
  local: Option<String>,
  /// Whether the declaration binds the parameter and nothing else.
  alone: bool,
  from: From,
}

/// A function's first parameter when it is a pattern that holds `params`.
struct Context {
  function: Span,
  pattern: Span,
  properties: Vec<(Option<String>, Span)>,
  rest: Option<Span>,
  /// The name `params` is bound to: `{ params }` or `{ params: named }`.
  local: Option<String>,
  /// The name the parameter is bound to in `{ params: { lang } }`, with the nested pattern's other properties.
  nested: Option<String>,
  nested_kept: Vec<Span>,
  /// The name the pattern gives the request's locale already.
  locale: Option<String>,
}

/// `const params = useParams()`.
struct Hooked {
  name: String,
  declaration: Span,
}

struct Found<'n> {
  name: &'n str,
  hooks: Vec<String>,
  contexts: Vec<Context>,
  /// Each function whose first parameter is one name, with that name.
  wholes: Vec<(String, Span)>,
  members: Vec<Member>,
  taken: Vec<Taken>,
  hooked: Vec<Hooked>,
  references: Vec<(String, Span)>,
  bindings: Vec<(String, Span)>,
}

impl<'n> Found<'n> {
  fn new(name: &'n str, hooks: Vec<String>) -> Self {
    Self { name, hooks, contexts: Vec::new(), wholes: Vec::new(), members: Vec::new(), taken: Vec::new(), hooked: Vec::new(), references: Vec::new(), bindings: Vec::new() }
  }

  /// Whether a read from `from` at `at` reads the route's parameters and no other object.
  fn ours(&self, from: &From, at: Span) -> bool {
    match from {
      From::Name(name) => self.hooked.iter().any(|held| held.name == *name) || self.contexts.iter().any(|context| context.local.as_ref() == Some(name) && inside(context.function, at)),
      From::Deep(ctx) => self.wholes.iter().any(|(whole, function)| whole == ctx && inside(*function, at)),
      From::Hook => true,
    }
  }

  fn from(&self, expression: &Expression) -> Option<From> {
    match expression {
      Expression::AwaitExpression(awaited) => self.from(&awaited.argument),
      Expression::ParenthesizedExpression(inner) => self.from(&inner.expression),
      Expression::Identifier(identifier) => Some(From::Name(identifier.name.to_string())),
      Expression::StaticMemberExpression(member) if member.property.name == "params" => match &member.object {
        Expression::Identifier(ctx) => Some(From::Deep(ctx.name.to_string())),
        _ => None,
      },
      Expression::CallExpression(call) => matches!(&call.callee, Expression::Identifier(callee) if self.hooks.iter().any(|hook| hook == callee.name.as_str())).then_some(From::Hook),
      _ => None,
    }
  }

  fn function(&mut self, span: Span, params: &js::FormalParameters) {
    let Some(first) = params.items.first() else { return };
    match &first.pattern {
      BindingPattern::BindingIdentifier(whole) => self.wholes.push((whole.name.to_string(), span)),
      BindingPattern::ObjectPattern(pattern) => {
        let bound = |wanted: &str| pattern.properties.iter().find(|property| key_name(&property.key) == Some(wanted));
        let Some(params) = bound("params") else { return };
        let mut context = Context {
          function: span,
          pattern: pattern.span,
          properties: pattern.properties.iter().map(|property| (key_name(&property.key).map(str::to_owned), property.span)).collect(),
          rest: pattern.rest.as_ref().map(|rest| rest.span),
          local: None,
          nested: None,
          nested_kept: Vec::new(),
          locale: bound("locale").and_then(|property| match &property.value {
            BindingPattern::BindingIdentifier(bound) => Some(bound.name.to_string()),
            _ => None,
          }),
        };
        match &params.value {
          BindingPattern::BindingIdentifier(local) => context.local = Some(local.name.to_string()),
          BindingPattern::ObjectPattern(nested) => {
            let Some(BindingPattern::BindingIdentifier(local)) = nested.properties.iter().find(|property| key_name(&property.key) == Some(self.name)).map(|property| &property.value) else { return };
            context.nested = Some(local.name.to_string());
            context.nested_kept = nested.properties.iter().filter(|property| key_name(&property.key) != Some(self.name)).map(|property| property.span).chain(nested.rest.as_ref().map(|rest| rest.span)).collect();
          }
          _ => return,
        }
        self.contexts.push(context);
      }
      _ => {}
    }
  }
}

impl<'a> Visit<'a> for Found<'_> {
  fn visit_function(&mut self, function: &js::Function<'a>, flags: ScopeFlags) {
    self.function(function.span, &function.params);
    walk::walk_function(self, function, flags);
  }

  fn visit_arrow_function_expression(&mut self, arrow: &js::ArrowFunctionExpression<'a>) {
    self.function(arrow.span, &arrow.params);
    walk::walk_arrow_function_expression(self, arrow);
  }

  fn visit_static_member_expression(&mut self, member: &js::StaticMemberExpression<'a>) {
    if member.property.name == self.name {
      if let Some(from) = self.from(&member.object) {
        self.members.push(Member { whole: member.span, from });
      }
    }
    walk::walk_static_member_expression(self, member);
  }

  fn visit_variable_declaration(&mut self, declaration: &js::VariableDeclaration<'a>) {
    for declarator in &declaration.declarations {
      let Some(init) = &declarator.init else { continue };
      match &declarator.id {
        BindingPattern::ObjectPattern(pattern) => {
          let Some(property) = pattern.properties.iter().find(|property| key_name(&property.key) == Some(self.name)) else { continue };
          let Some(from) = self.from(init) else { continue };
          let local = match &property.value {
            BindingPattern::BindingIdentifier(local) => Some(local.name.to_string()),
            _ => None,
          };
          self.taken.push(Taken { declaration: declaration.span, kind: declaration.kind.as_str(), property: property.span, local, alone: declaration.declarations.len() == 1 && pattern.properties.len() == 1 && pattern.rest.is_none(), from });
        }
        BindingPattern::BindingIdentifier(name) if declaration.declarations.len() == 1 && self.from(init) == Some(From::Hook) => self.hooked.push(Hooked { name: name.name.to_string(), declaration: declaration.span }),
        _ => {}
      }
    }
    walk::walk_variable_declaration(self, declaration);
  }

  fn visit_identifier_reference(&mut self, identifier: &js::IdentifierReference<'a>) {
    self.references.push((identifier.name.to_string(), identifier.span));
  }

  fn visit_binding_identifier(&mut self, identifier: &js::BindingIdentifier<'a>) {
    self.bindings.push((identifier.name.to_string(), identifier.span));
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  const LOCALES: &str = "[locales]\nsupported = [\"en\", \"de\"]\ndefault = \"en\"\n";

  fn run(files: &[(&str, &str)]) -> (Tree, Vec<String>) {
    let mut tree = Tree::new();
    for (path, text) in files {
      tree.insert(*path, *text);
    }
    let mut report = Report { config: vec![LOCALES.to_owned()], ..Report::default() };
    LocaleDirectory.run(&mut tree, &mut report);
    (tree, report.notes.iter().map(ToString::to_string).collect())
  }

  /// REQUESTS 11.148.
  #[test]
  fn nothing_moves_until_locales_are_declared() {
    let mut tree = Tree::new();
    tree.insert("app/routes/[lang]/page.tsx", "export default function Page() {\n  return <main />;\n}\n");
    let mut report = Report::default();
    LocaleDirectory.run(&mut tree, &mut report);
    assert!(tree.contains("app/routes/[lang]/page.tsx") && report.notes.is_empty(), "{:?}", report.notes);
  }

  /// REQUESTS 11.150.
  #[test]
  fn the_locales_a_directory_lists_as_its_static_parameters_are_declared_and_the_directory_moves() {
    let config = "export const i18n = {\n  defaultLocale: \"de\",\n  locales: [\"en\", \"de\", \"cs\"],\n} as const;\n\nexport type Locale = (typeof i18n)[\"locales\"][number];\n";
    let layout = "import { i18n, type Locale } from \"../../i18n-config\";\n\nexport async function generateStaticParams() {\n  return i18n.locales.map((locale) => ({ lang: locale }));\n}\n\nexport default async function Root(props: { children: React.ReactNode; params: Promise<{ lang: Locale }> }) {\n  const params = await props.params;\n  return (\n    <html lang={params.lang}>\n      <body>{props.children}</body>\n    </html>\n  );\n}\n";
    let page = "export default async function Page(props: { params: Promise<{ lang: string }> }) {\n  const { lang } = await props.params;\n  return <p>{lang}</p>;\n}\n";
    let mut input = Tree::new();
    for (path, text) in [("package.json", r#"{ "dependencies": { "next": "latest" } }"#), ("i18n-config.ts", config), ("app/[lang]/layout.tsx", layout), ("app/[lang]/page.tsx", page)] {
      input.insert(path, text);
    }
    let (tree, report) = crate::migrate(&input);
    assert_eq!(report.config, ["[locales]\nsupported = [\"en\", \"de\", \"cs\"]\ndefault = \"de\"\n"]);
    assert!(tree.contains("app/routes/page.tsx") && tree.contains("app/routes/layout.tsx") && !tree.paths().any(|path| path.contains("[lang]")), "{:?}", tree.paths().collect::<Vec<_>>());
    assert!(!tree.text("app/routes/layout.tsx").unwrap().contains("generateStaticParams"));
    let notes: Vec<String> = report.notes.iter().map(ToString::to_string).collect();
    assert!(notes.iter().any(|note| note.starts_with("app/routes/layout.tsx: `[locales]` is declared from the locales `generateStaticParams` listed for `[lang]`: en, de and cs, with de the default.")), "{notes:#?}");

    let listed = "export function generateStaticParams() {\n  return [{ lang: \"en\" }, { lang: \"fr\" }];\n}\n\nexport default function Page() {\n  return <p>home</p>;\n}\n";
    let mut input = Tree::new();
    for (path, text) in [("package.json", r#"{ "dependencies": { "next": "latest" } }"#), ("app/layout.tsx", "export default function Root({ children }) {\n  return (\n    <html>\n      <body>{children}</body>\n    </html>\n  );\n}\n"), ("app/[lang]/page.tsx", listed)] {
      input.insert(path, text);
    }
    let (tree, report) = crate::migrate(&input);
    assert_eq!(report.config, ["[locales]\nsupported = [\"en\", \"fr\"]\ndefault = \"en\"\n"], "written out, the first is the default");
    assert!(tree.contains("app/routes/page.tsx") && !tree.paths().any(|path| path.contains("[lang]")));

    let unread = "export function generateStaticParams() {\n  return languages().map((lang) => ({ lang }));\n}\n\nexport default function Page() {\n  return <p>home</p>;\n}\n";
    let mut input = Tree::new();
    for (path, text) in [("package.json", r#"{ "dependencies": { "next": "latest" } }"#), ("app/[lang]/page.tsx", unread)] {
      input.insert(path, text);
    }
    let (tree, report) = crate::migrate(&input);
    assert!(report.config.is_empty() && tree.contains("app/routes/[lang]/page.tsx"), "a list the migration cannot read declares nothing: {:?}", report.config);
  }

  /// REQUESTS 11.148.
  #[test]
  fn a_loader_reads_the_locale_from_its_context_in_each_shape_it_read_the_parameter() {
    let (tree, notes) = run(&[
      ("app/routes/[lang]/page.loader.ts", "import type { Ctx } from \"@snapfire/fsr/host\";\nimport { locales } from \"@src/locales\";\n\nexport async function load({ params }: Ctx<\"/{lang}\">) {\n  return { lang: params.lang };\n}\n\nexport function paths() {\n  return locales.map((lang) => ({ lang }));\n}\n"),
      ("app/routes/[lang]/blog/[slug]/page.loader.ts", "import type { Ctx } from \"@snapfire/fsr/host\";\n\nexport async function load({ params, services }: Ctx<\"/{lang}/blog/{slug}\">) {\n  const { lang, slug } = params;\n  return { post: await services.posts.read(lang, slug) };\n}\n\nexport function paths() {\n  return [{ lang: \"en\", slug: \"first\" }];\n}\n"),
      ("app/routes/[lang]/whole/page.loader.ts", "export async function load(ctx) {\n  const { lang } = ctx.params;\n  return { lang, again: ctx.params.lang };\n}\n"),
      ("app/routes/[lang]/nested/page.loader.ts", "export const load = async ({ params: { lang }, query }) => ({ lang, query });\n"),
      ("app/routes/[lang]/named/page.loader.ts", "export async function load({ params }) {\n  const locale = params.lang.toUpperCase();\n  return { locale };\n}\n"),
      ("app/src/locales.ts", "export const locales = [\"en\", \"de\"];\n"),
    ]);
    assert_eq!(tree.text("app/routes/page.loader.ts").unwrap(), "import type { Ctx } from \"@snapfire/fsr/host\";\n\nexport async function load({ locale }: Ctx<\"/\">) {\n  return { lang: locale };\n}\n");
    assert_eq!(
      tree.text("app/routes/blog/[slug]/page.loader.ts").unwrap(),
      "import type { Ctx } from \"@snapfire/fsr/host\";\n\nexport async function load({ params, services, locale }: Ctx<\"/blog/{slug}\">) {\n  const { slug } = params;\n  const lang = locale;\n  return { post: await services.posts.read(lang, slug) };\n}\n\nexport function paths() {\n  return [{ lang: \"en\", slug: \"first\" }];\n}\n"
    );
    assert_eq!(tree.text("app/routes/whole/page.loader.ts").unwrap(), "export async function load(ctx) {\n  const lang = ctx.locale;\n  return { lang, again: ctx.locale };\n}\n");
    assert_eq!(tree.text("app/routes/nested/page.loader.ts").unwrap(), "export const load = async ({ query, locale: lang }) => ({ lang, query });\n");
    assert_eq!(tree.text("app/routes/named/page.loader.ts").unwrap(), "export async function load({ locale: requestLocale }) {\n  const locale = requestLocale.toUpperCase();\n  return { locale };\n}\n");
    assert_eq!(
      notes,
      [
        "app/routes/blog/[slug]/page.loader.ts:9: `paths` lists `lang` among each path's parameters, which the path no longer holds, so take it out of each",
        "app/routes: `[lang]` held the locale in the path, which FSR reads from the front of the path itself, so its files moved up one directory. The locale is `ctx.locale` in a loader and `useLocale()` in a component",
      ]
    );
  }

  /// REQUESTS 11.148.
  #[test]
  fn a_component_reads_the_locale_where_use_params_answered_the_parameter() {
    let switcher = "\"use client\";\nimport { useParams, usePath } from \"@snapfire/fsr/client/react\";\n\nexport default function Switcher() {\n  const params = useParams();\n  const path = usePath();\n  return <p lang={params.lang}>{path}</p>;\n}\n";
    let crumbs = "\"use client\";\nimport { useParams } from \"@snapfire/fsr/client/react\";\n\nexport default function Crumbs() {\n  const { lang, slug } = useParams();\n  return <p lang={lang}>{slug}</p>;\n}\n";
    let page = "import type { LangProps } from \"@generated/client\";\nimport Switcher from \"./switcher\";\nimport Crumbs from \"../../src/crumbs\";\n\nexport async function generateStaticParams() {\n  return [{ lang: \"en\" }, { lang: \"de\" }];\n}\n\nexport default function Page({ title }: LangProps) {\n  return <main><Switcher /><Crumbs />{title}</main>;\n}\n";
    let (tree, notes) = run(&[("app/routes/[lang]/page.tsx", page), ("app/routes/[lang]/switcher.tsx", switcher), ("app/routes/[lang]/blog/[slug]/crumbs.tsx", crumbs), ("app/src/crumbs.tsx", "export { default } from \"@routes/[lang]/blog/[slug]/crumbs\";\n")]);
    assert_eq!(tree.text("app/routes/switcher.tsx").unwrap(), "\"use client\";\nimport { usePath, useLocale } from \"@snapfire/fsr/client/react\";\n\nexport default function Switcher() {\n  const locale = useLocale();\n  const path = usePath();\n  return <p lang={locale}>{path}</p>;\n}\n");
    assert_eq!(tree.text("app/routes/blog/[slug]/crumbs.tsx").unwrap(), "\"use client\";\nimport { useParams, useLocale } from \"@snapfire/fsr/client/react\";\n\nexport default function Crumbs() {\n  const { slug } = useParams();\n  const lang = useLocale();\n  return <p lang={lang}>{slug}</p>;\n}\n");
    assert_eq!(tree.text("app/routes/page.tsx").unwrap(), "import type { RootProps } from \"@generated/client\";\nimport Switcher from \"./switcher\";\nimport Crumbs from \"../src/crumbs\";\n\nexport default function Page({ title }: RootProps) {\n  return <main><Switcher /><Crumbs />{title}</main>;\n}\n");
    assert_eq!(tree.text("app/src/crumbs.tsx").unwrap(), "export { default } from \"../routes/blog/[slug]/crumbs\";\n");
    assert_eq!(notes.len(), 1, "{notes:#?}");
  }

  /// REQUESTS 11.148.
  #[test]
  fn a_page_above_that_answers_the_same_address_leaves_the_directory_with_a_note() {
    let page = "export default function Page() {\n  return <main />;\n}\n";
    let (tree, notes) = run(&[("app/routes/page.tsx", page), ("app/routes/[locale]/page.js", page)]);
    assert!(tree.contains("app/routes/[locale]/page.js") && tree.contains("app/routes/page.tsx"));
    assert_eq!(
      notes,
      ["app/routes/[locale]: `[locale]` held the locale in the path, which FSR reads from the front of the path itself, so no request for a locale reaches this directory. Its files were left where they are, since `app/routes/page.tsx` already answers the address `app/routes/[locale]/page.js` would move to. Keep one of the two, move the rest up one directory and read the locale with `ctx.locale` in a loader and `useLocale()` in a component"]
    );
  }

  /// REQUESTS 11.148.
  #[test]
  fn a_layout_above_of_the_same_name_sends_the_directory_into_a_route_group() {
    let layout = "export default function Layout({ children }) {\n  return <div>{children}</div>;\n}\n";
    let (tree, notes) = run(&[("app/routes/layout.tsx", layout), ("app/routes/[lang]/layout.tsx", layout), ("app/routes/[lang]/page.tsx", "import \"../style.css\";\n\nexport default function Page() {\n  return <main />;\n}\n"), ("app/routes/style.css", "main {}\n")]);
    let paths: Vec<&str> = tree.paths().collect();
    assert_eq!(paths, ["app/routes/(lang)/layout.tsx", "app/routes/(lang)/page.tsx", "app/routes/layout.tsx", "app/routes/style.css"]);
    assert!(tree.text("app/routes/(lang)/page.tsx").unwrap().starts_with("import \"../style.css\";\n"));
    assert_eq!(notes, ["app/routes: `[lang]` held the locale in the path, which FSR reads from the front of the path itself, so its files moved into the route group `(lang)`, which adds nothing to the path and keeps the layout they had under the one above. The locale is `ctx.locale` in a loader and `useLocale()` in a component"]);
  }

  /// REQUESTS 11.148.
  #[test]
  fn a_read_the_pass_does_not_rewrite_is_a_note_at_its_line() {
    let vue = "<script setup>\nconst route = useRoute()\n</script>\n\n<template>\n  <p>{{ route.params.lang }}</p>\n</template>\n";
    let loader = "export async function load({ params }) {\n  const { lang: { length } } = params;\n  return { length };\n}\n";
    let (tree, notes) = run(&[("app/routes/[lang]/page.vue", vue), ("app/routes/[lang]/page.loader.ts", loader)]);
    assert_eq!(tree.text("app/routes/page.vue").unwrap(), vue);
    assert_eq!(tree.text("app/routes/page.loader.ts").unwrap(), loader);
    assert_eq!(notes.len(), 3, "{notes:#?}");
    assert_eq!(notes[0], "app/routes/page.loader.ts:2: still reads the `lang` parameter, which the path no longer holds. The locale is `ctx.locale` in a loader and `useLocale()` in a component");
    assert_eq!(notes[1], "app/routes/page.vue:6: still reads the `lang` parameter, which the path no longer holds. The locale is `ctx.locale` in a loader and `useLocale()` in a component");
  }

  /// REQUESTS 11.148.
  #[test]
  fn a_nuxt_page_under_a_locale_directory_moves_up_with_a_note_at_what_reads_the_parameter() {
    let mut input = Tree::new();
    for (path, text) in [
      ("package.json", r#"{ "dependencies": { "nuxt": "3", "vue": "3", "@nuxtjs/i18n": "9" } }"#),
      ("i18n/locales/en.json", r#"{ "title": "The shelf" }"#),
      ("i18n/locales/fr.json", r#"{ "title": "L'étagère" }"#),
      ("pages/[lang]/index.vue", "<template>\n  <h1>{{ $t('title') }}</h1>\n  <p>{{ $route.params.lang }}</p>\n</template>\n"),
    ] {
      input.insert(path, text);
    }
    let (tree, report) = crate::migrate(&input);
    assert!(tree.contains("app/routes/page.vue") && !tree.paths().any(|path| path.contains("[lang]")), "{:?}", tree.paths().collect::<Vec<_>>());
    let notes: Vec<String> = report.notes.iter().map(ToString::to_string).collect();
    assert!(notes.iter().any(|note| note.starts_with("app/routes/page.vue:7: still reads the `lang` parameter")), "{notes:#?}");
    assert!(notes.iter().any(|note| note.starts_with("app/routes: `[lang]` held the locale in the path")), "{notes:#?}");
  }
}
