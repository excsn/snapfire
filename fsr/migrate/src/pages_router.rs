//! The Pages Router's `useRouter` and `Router` from `next/router`, rewritten onto FSR. What a component read from the router reads the React adapter's hooks and what it called becomes the client's functions.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, ArrayExpressionElement, BindingPattern, Expression, ImportDeclarationSpecifier, Statement};
use oxc_ast_visit::{walk, Visit};
use oxc_span::{GetSpan, Span};
use oxc_syntax::scope::ScopeFlags;

use crate::edit::Edits;
use crate::items::line_range;
use crate::navigation::with_comma;
use crate::relocate::dirname;
use crate::syntax::{export_ident, import_specifiers, is_script, key_name, lossy, parse, Parsed};
use crate::{Pass, Report, Tree};

const NEXT_ROUTER: &str = "next/router";
const REACT_ADAPTER: &str = "@snapfire/fsr/client/react";
const CLIENT: &str = "@snapfire/fsr/client";
const NO_ROUTER: &str = "FSR has no router object: `navigate` and `prefetch` from `@snapfire/fsr/client` move between pages and the React adapter's `usePath`, `useQuery`, `useParams`, `useLocale` and `useLocales` read the address";

pub(crate) struct PagesRouter;

impl Pass for PagesRouter {
  fn name(&self) -> &'static str {
    "next-pages-router"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let default = crate::catalogs::declared_default(report);
    let scripts: Vec<String> = tree.paths().filter(|path| path.starts_with("app/") && is_script(path)).map(str::to_owned).collect();
    for path in scripts {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      if !text.contains(NEXT_ROUTER) {
        continue;
      }
      let allocator = Allocator::default();
      let Ok(parsed) = parse(&allocator, &path, &text) else { continue };
      if let Some(moved) = rewritten(&path, &text, &parsed, default.as_deref(), report) {
        tree.insert(path, moved);
      }
    }
  }
}

/// What a field of the router is in FSR.
enum Field {
  /// What a hook of the React adapter answers, with the name it is bound to when the component gives none.
  Hook(&'static str, &'static str),
  /// The query and the route's parameters as one object, the parameters over the query.
  Query,
  /// `[locales] default`.
  DefaultLocale,
  Literal(&'static str),
}

fn field(name: &str) -> Option<Field> {
  Some(match name {
    "locale" => Field::Hook("useLocale", "locale"),
    "locales" => Field::Hook("useLocales", "locales"),
    "pathname" | "route" | "asPath" => Field::Hook("usePath", "path"),
    "query" => Field::Query,
    "defaultLocale" => Field::DefaultLocale,
    "isFallback" | "isPreview" => Field::Literal("false"),
    "isReady" => Field::Literal("true"),
    "basePath" => Field::Literal("\"\""),
    _ => return None,
  })
}

/// What a read of the router is written as: a name bound where the hook was called or a value written out.
enum Value {
  Local(String),
  Literal(String),
}

/// Where a component called `useRouter()`, with the names bound there in its place.
struct Site {
  function: Option<Span>,
  bound: Vec<(String, String)>,
  hooks: BTreeMap<&'static str, String>,
  query: Option<String>,
}

struct Rewrite<'t, 'p, 'a, 'r> {
  path: &'t str,
  text: &'t str,
  parsed: &'p Parsed<'a>,
  found: &'p Found<'p>,
  default: Option<&'t str>,
  report: &'r mut Report,
  edits: Edits,
  /// Each adapter hook the file comes to call, with the name it is imported under.
  adapter: BTreeMap<&'static str, String>,
  /// The names the file already imports from the adapter.
  imported: Vec<String>,
  client: BTreeSet<&'static str>,
  /// The fields and the differences already noted, each once for the file.
  noted: BTreeSet<String>,
  /// The parameters of the route the file is a page or a layout of. None for any other file, which cannot tell a parameter from a key of the query.
  route: Option<Vec<String>>,
}

impl Rewrite<'_, '_, '_, '_> {
  fn source(&self, span: Span) -> &str {
    &self.text[self.parsed.range(span)]
  }

  fn note_once(&mut self, key: &str, at: Span, message: String) {
    if self.noted.insert(key.to_owned()) {
      self.report.note(self.path, self.parsed.line(at), message);
    }
  }

  /// How often `name` is bound inside the function a site sits in, the whole file for a site at its top.
  fn bindings(&self, site: &Site, name: &str) -> usize {
    self.found.bindings.iter().filter(|(bound, at)| bound == name && site.function.is_none_or(|function| inside(function, *at))).count()
  }

  /// A name nothing else in the site's function binds: `wanted`, else `router` before it.
  fn fresh(&self, site: &Site, wanted: &str) -> String {
    let taken = |name: &str| self.bindings(site, name) > 0 || site.bound.iter().any(|(bound, _)| bound == name);
    if !taken(wanted) {
      return wanted.to_owned();
    }
    let mut chars = wanted.chars();
    let first = chars.next().map(|c| c.to_ascii_uppercase()).unwrap_or('X');
    format!("router{first}{}", chars.as_str())
  }

  /// The name the site binds `hook()` to. `alias` is the name a destructuring gave the field, taken when nothing else binds it.
  fn hook(&mut self, site: &mut Site, hook: &'static str, wanted: &'static str, alias: Option<&str>) -> String {
    if let Some(held) = site.hooks.get(hook) {
      return held.clone();
    }
    let name = match alias {
      Some(alias) if self.bindings(site, alias) == 1 && !site.bound.iter().any(|(bound, _)| bound == alias) => alias.to_owned(),
      _ => self.fresh(site, wanted),
    };
    let called = self.adapter.get(hook).cloned().unwrap_or_else(|| {
      let another = !self.imported.iter().any(|held| held == hook) && self.found.bindings.iter().any(|(bound, _)| bound == hook);
      if another { format!("useRoute{}", &hook[3..]) } else { hook.to_owned() }
    });
    site.bound.push((name.clone(), format!("{called}()")));
    site.hooks.insert(hook, name.clone());
    self.adapter.insert(hook, called);
    name
  }

  /// What `name` of the router is written as at `at`. None for a field FSR has no counterpart for, which is noted.
  fn value(&mut self, site: &mut Site, object: &str, name: &str, alias: Option<&str>, at: Span) -> Option<Value> {
    let Some(field) = field(name) else {
      self.note_once(&format!("field {name}"), at, format!("`{object}.{name}` has no counterpart this pass writes; {NO_ROUTER}, so it was left for you"));
      return None;
    };
    Some(match field {
      Field::Hook(hook, wanted) => {
        let pattern = !self.path.starts_with("app/routes/") || dirname(self.path).contains('[');
        match name {
          "asPath" => self.note_once("asPath", at, "`asPath` held the query string too. `usePath()` answers the path alone, so add `useQuery()` where the query matters".to_owned()),
          "pathname" | "route" if pattern => self.note_once("pattern", at, format!("`{name}` named the route's pattern, `/post/[id]`. `usePath()` answers the path asked for, `/post/7`")),
          _ => {}
        }
        Value::Local(self.hook(site, hook, wanted, alias))
      }
      Field::Query => Value::Local(match &site.query {
        Some(held) => held.clone(),
        None => {
          let query = self.hook(site, "useQuery", "routeQuery", None);
          let params = self.hook(site, "useParams", "routeParams", None);
          let name = match alias {
            Some(alias) if self.bindings(site, alias) == 1 && !site.bound.iter().any(|(bound, _)| bound == alias) => alias.to_owned(),
            _ => self.fresh(site, "query"),
          };
          site.bound.push((name.clone(), format!("{{ ...{query}, ...{params} }}")));
          site.query = Some(name.clone());
          name
        }
      }),
      Field::DefaultLocale => match self.default {
        Some(default) => Value::Literal(format!("{default:?}")),
        None => {
          self.note_once("defaultLocale", at, format!("`{object}.defaultLocale` is `[locales] default` in the configuration, which this application does not declare, so it was left for you"));
          return None;
        }
      },
      Field::Literal(written) => Value::Literal(written.to_owned()),
    })
  }

  /// The name a key of `query` is read from in a page or a layout: the route's parameters when the route has one of that name, else the query. None in any other file.
  fn keyed(&mut self, site: &mut Site, key: &str) -> Option<String> {
    let parameter = self.route.as_ref()?.iter().any(|held| held == key);
    Some(match parameter {
      true => self.hook(site, "useParams", "routeParams", None),
      false => self.hook(site, "useQuery", "routeQuery", None),
    })
  }

  /// A destructuring of the router written as one binding for each field. Answers the lines that stand in its place and whether a field was left in it.
  fn taken(&mut self, site: &mut Site, taken: &Taken, object: &str, from: &str) -> (Vec<String>, bool) {
    let mut kept: Vec<String> = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    for property in &taken.properties {
      let (Some(key), Some(local)) = (&property.key, &property.local) else {
        kept.push(self.source(property.span).to_owned());
        continue;
      };
      if key == "query" && self.route.is_some() {
        let found = self.found;
        let within = |at: Span| site.function.is_none_or(|function| inside(function, at));
        let reads: Vec<&Member> = found.members.iter().filter(|member| member.object.as_deref() == Some(local.as_str()) && within(member.whole)).collect();
        let references = found.references.iter().filter(|(name, at)| name == local && within(*at)).count();
        if !reads.is_empty() && reads.len() == references && self.bindings(site, local) == 1 {
          for read in reads {
            if let Some(from) = self.keyed(site, &read.field) {
              self.edits.replace(self.parsed.range(read.whole), format!("{from}.{}", read.field));
            }
          }
          continue;
        }
      }
      match self.value(site, object, key, Some(local), property.span) {
        Some(Value::Local(name)) if name == *local => {}
        Some(Value::Local(name)) => lines.push(format!("{} {local} = {name};", taken.kind)),
        Some(Value::Literal(written)) => lines.push(format!("{} {local} = {written};", taken.kind)),
        None => kept.push(self.source(property.span).to_owned()),
      }
    }
    kept.extend(taken.rest.map(|rest| self.source(rest).to_owned()));
    let left = !kept.is_empty();
    if left {
      lines.insert(0, format!("{} {{ {} }} = {from};", taken.kind, kept.join(", ")));
    }
    (lines, left)
  }

  /// `object.method(args)` as the client's function. None for a call this pass does not write, which is noted.
  fn method(&mut self, object: &str, method: &Method) -> Option<String> {
    let (text, parsed) = (self.text, self.parsed);
    let args: Vec<&str> = method.args.iter().map(|span| &text[parsed.range(*span)]).collect();
    if matches!(method.name.as_str(), "push" | "replace" | "prefetch") && args.iter().take(2).any(|arg| arg.trim_start().starts_with('{')) {
      self.report.note(self.path, self.parsed.line(method.call), format!("`{object}.{}` is given an object, where `navigate` and `prefetch` take the address as a string, so it was left for you", method.name));
      return None;
    }
    let written = match (method.name.as_str(), args.as_slice()) {
      ("push", [to]) | ("push", [_, to]) => self.call("navigate", &[to]),
      ("replace", [to]) | ("replace", [_, to]) => self.call("navigate", &[to, "false"]),
      ("prefetch", [to]) | ("prefetch", [_, to]) => self.call("prefetch", &[to]),
      ("back", []) => "history.back()".to_owned(),
      ("reload", []) => "location.reload()".to_owned(),
      _ => {
        self.report.note(self.path, self.parsed.line(method.call), format!("`{object}.{}` has no counterpart this pass writes; {NO_ROUTER}, so it was left for you", method.name));
        return None;
      }
    };
    Some(written)
  }

  fn call(&mut self, function: &'static str, args: &[&str]) -> String {
    self.client.insert(function);
    format!("{function}({})", args.join(", "))
  }

  fn indent(&self, declaration: &Range<usize>) -> String {
    self.text[line_range(self.text, declaration.clone()).start..declaration.start].to_owned()
  }

  /// Puts `lines` where `declaration` stands. With no lines the declaration's line is taken out.
  fn stand_in(&mut self, declaration: Span, lines: &[String]) {
    let declaration = self.parsed.range(declaration);
    match lines.is_empty() {
      true => self.edits.replace(line_range(self.text, declaration), ""),
      false => {
        let indent = self.indent(&declaration);
        self.edits.replace(declaration, lines.join(&format!("\n{indent}")));
      }
    }
  }

  /// A router held in a name: each read and call of it, then the names bound where the hook was called. Answers whether the name is still read.
  fn held(&mut self, held: &Bound) -> bool {
    let found = self.found;
    let mut site = Site { function: held.function, bound: Vec::new(), hooks: BTreeMap::new(), query: None };
    let ours = |at: Span| found.bound.iter().filter(|other| other.name == held.name && other.function.is_none_or(|function| inside(function, at))).min_by_key(|other| other.function.map_or(u32::MAX, |function| function.size())).is_some_and(|other| other.declaration == held.declaration);
    enum Use<'u> {
      Member(&'u Member),
      Method(&'u Method),
      Taken(&'u Taken),
    }
    let mut uses: Vec<(u32, Use)> = Vec::new();
    uses.extend(found.members.iter().filter(|member| member.object.as_deref() == Some(held.name.as_str()) && ours(member.whole)).map(|member| (member.whole.start, Use::Member(member))));
    uses.extend(found.methods.iter().filter(|method| method.object == held.name && ours(method.call)).map(|method| (method.call.start, Use::Method(method))));
    uses.extend(found.taken.iter().filter(|taken| taken.from.as_deref() == Some(held.name.as_str()) && ours(taken.declaration)).map(|taken| (taken.declaration.start, Use::Taken(taken))));
    uses.sort_by_key(|(at, _)| *at);

    let mut answered: Vec<Span> = Vec::new();
    let mut left = false;
    for (_, used) in uses {
      match used {
        Use::Member(member) if member.field == "query" && self.route.is_some() && found.keyed.iter().any(|(inner, outer, _)| *inner == member.whole && !found.callees.contains(outer)) => {
          let Some((_, outer, key)) = found.keyed.iter().find(|(inner, _, _)| *inner == member.whole) else { continue };
          if let Some(from) = self.keyed(&mut site, key) {
            self.edits.replace(self.parsed.range(*outer), format!("{from}.{key}"));
            answered.push(member.object_span);
          }
        }
        Use::Member(member) => match self.value(&mut site, &held.name, &member.field, None, member.whole) {
          Some(Value::Local(written)) | Some(Value::Literal(written)) => {
            self.edits.replace(self.parsed.range(member.whole), written);
            answered.push(member.object_span);
          }
          None => left = true,
        },
        Use::Method(method) => match self.method(&held.name, method) {
          Some(written) => {
            self.edits.replace(self.parsed.range(method.call), written);
            answered.push(method.object_span);
          }
          None => left = true,
        },
        Use::Taken(taken) => {
          let (lines, kept) = self.taken(&mut site, taken, &held.name, &held.name);
          self.stand_in(taken.declaration, &lines);
          left |= kept;
          answered.extend(taken.from_span);
        }
      }
    }
    let others: Vec<Span> = found.references.iter().filter(|(name, at)| *name == held.name && ours(*at) && !answered.contains(at)).map(|(_, at)| *at).collect();
    let listed = |at: &Span| found.listed.contains(at);
    if !left {
      if let Some(at) = others.iter().find(|at| !listed(at)) {
        left = true;
        self.report.note(self.path, self.parsed.line(*at), format!("`{}` is used as a value; {NO_ROUTER}, so it was left for you", held.name));
      }
    }
    let bound: Vec<String> = site.bound.iter().map(|(name, init)| format!("const {name} = {init};")).collect();
    match left {
      false => {
        for at in others {
          self.edits.replace(with_comma(self.text, self.parsed.range(at)), "");
        }
        self.stand_in(held.declaration, &bound);
      }
      true if !bound.is_empty() => {
        let declaration = self.parsed.range(held.declaration);
        let indent = self.indent(&declaration);
        self.edits.replace(declaration.end..declaration.end, bound.iter().map(|line| format!("\n{indent}{line}")).collect::<String>());
      }
      true => {}
    }
    left
  }
}

fn rewritten(path: &str, text: &str, parsed: &Parsed, default: Option<&str>, report: &mut Report) -> Option<String> {
  let import = parsed.body().iter().find_map(|item| match item {
    Statement::ImportDeclaration(import) if lossy(import.source.value) == NEXT_ROUTER && !import.import_kind.is_type() => Some(import),
    _ => None,
  })?;
  let mut hooks: Vec<String> = Vec::new();
  let mut singleton: Option<String> = None;
  for specifier in import_specifiers(import) {
    match specifier {
      ImportDeclarationSpecifier::ImportDefaultSpecifier(default) => singleton = Some(default.local.name.to_string()),
      ImportDeclarationSpecifier::ImportSpecifier(named) if export_ident(&named.imported) == Some("useRouter") => hooks.push(named.local.name.to_string()),
      ImportDeclarationSpecifier::ImportSpecifier(named) if export_ident(&named.imported) == Some("withRouter") => report.note(path, parsed.line(named.span), format!("`withRouter` hands a component the router as a prop; {NO_ROUTER}, so it was left for you")),
      _ => {}
    }
  }
  if hooks.is_empty() && singleton.is_none() {
    return None;
  }
  let mut found = Found { hooks: &hooks, functions: Vec::new(), bound: Vec::new(), taken: Vec::new(), members: Vec::new(), methods: Vec::new(), called: Vec::new(), keyed: Vec::new(), callees: Vec::new(), references: Vec::new(), bindings: Vec::new(), listed: Vec::new() };
  found.visit_program(&parsed.program);
  let imported: Vec<String> = parsed
    .body()
    .iter()
    .filter_map(|item| match item {
      Statement::ImportDeclaration(held) if lossy(held.source.value) == REACT_ADAPTER => Some(import_specifiers(held).iter().map(crate::items::local)),
      _ => None,
    })
    .flatten()
    .collect();
  let mut rewrite = Rewrite { path, text, parsed, found: &found, default, report, edits: Edits::default(), adapter: BTreeMap::new(), imported, client: BTreeSet::new(), noted: BTreeSet::new(), route: route_params(path) };

  let mut hook_left = false;
  for held in &found.bound {
    hook_left |= rewrite.held(held);
  }
  for taken in found.taken.iter().filter(|taken| taken.from.is_none()) {
    let mut site = Site { function: taken.function, bound: Vec::new(), hooks: BTreeMap::new(), query: None };
    let (mut lines, left) = rewrite.taken(&mut site, taken, "useRouter()", rewrite.source(taken.init).to_owned().as_str());
    let at = usize::from(left);
    lines.splice(at..at, site.bound.iter().map(|(name, init)| format!("const {name} = {init};")));
    rewrite.stand_in(taken.declaration, &lines);
    hook_left |= left;
  }
  for member in found.members.iter().filter(|member| member.object.is_none()) {
    hook_left = true;
    rewrite.report.note(path, parsed.line(member.whole), format!("`useRouter().{}` reads the router where it is called, which this pass does not move. Bind it first, `const router = useRouter()`", member.field));
  }
  let bound_calls = found.bound.len() + found.taken.iter().filter(|taken| taken.from.is_none()).count() + found.members.iter().filter(|member| member.object.is_none()).count();
  if found.references.iter().filter(|(name, _)| hooks.contains(name)).count() > bound_calls {
    hook_left = true;
  }

  let mut singleton_left = false;
  if let Some(singleton) = &singleton {
    let mut answered: Vec<Span> = Vec::new();
    for method in found.methods.iter().filter(|method| method.object == *singleton) {
      match rewrite.method(singleton, method) {
        Some(written) => {
          rewrite.edits.replace(parsed.range(method.call), written);
          answered.push(method.object_span);
        }
        None => singleton_left = true,
      }
    }
    if let Some((_, at)) = found.references.iter().find(|(name, at)| name == singleton && !answered.contains(at)) {
      if !singleton_left {
        rewrite.report.note(path, parsed.line(*at), format!("`{singleton}` is read for more than a call this pass writes; {NO_ROUTER}, so it was left for you"));
      }
      singleton_left = true;
    }
  }

  let Rewrite { mut edits, adapter, client, .. } = rewrite;
  let adapter: Vec<String> = adapter.into_iter().map(|(hook, called)| if called == hook { called } else { format!("{hook} as {called}") }).collect();
  let client: Vec<String> = client.into_iter().map(str::to_owned).collect();
  let kept: Vec<&ImportDeclarationSpecifier> = import_specifiers(import)
    .iter()
    .filter(|specifier| match specifier {
      ImportDeclarationSpecifier::ImportDefaultSpecifier(_) => singleton_left,
      ImportDeclarationSpecifier::ImportSpecifier(named) if export_ident(&named.imported) == Some("useRouter") => hook_left,
      _ => true,
    })
    .collect();
  let mut lines = if kept.is_empty() { String::new() } else { crate::items::import_text(text, parsed, import, &kept) };
  for (module, names) in [(REACT_ADAPTER, &adapter), (CLIENT, &client)] {
    if names.is_empty() {
      continue;
    }
    let held = parsed.body().iter().find_map(|item| match item {
      Statement::ImportDeclaration(held) if lossy(held.source.value) == module && !held.import_kind.is_type() && import_specifiers(held).iter().all(|specifier| matches!(specifier, ImportDeclarationSpecifier::ImportSpecifier(_))) => Some(held),
      _ => None,
    });
    match held {
      Some(held) => {
        let mut all: Vec<&str> = import_specifiers(held).iter().map(|specifier| &text[parsed.range(specifier.span())]).collect();
        all.extend(names.iter().map(String::as_str).filter(|name| !import_specifiers(held).iter().any(|specifier| crate::items::local(specifier) == *name)));
        edits.replace(line_range(text, parsed.range(held.span)), format!("import {{ {} }} from \"{module}\";\n", all.join(", ")));
      }
      None => lines.push_str(&format!("import {{ {} }} from \"{module}\";\n", names.join(", "))),
    }
  }
  edits.replace(line_range(text, parsed.range(import.span)), lines);
  Some(crate::items::tidy(&edits.apply(text)))
}

/// The parameters of the route `path` is the page or the layout of: each `[name]`, `[...name]` and `[[...name]]` directory above it. None for a file that is neither.
fn route_params(path: &str) -> Option<Vec<String>> {
  crate::lift::route_kind(path)?;
  let dirs = dirname(path.strip_prefix("app/routes/")?);
  Some(dirs.split('/').filter_map(|part| Some(part.strip_prefix('[')?.strip_suffix(']')?.trim_start_matches('[').trim_end_matches(']').trim_start_matches("...").to_owned())).collect())
}

fn inside(outer: Span, inner: Span) -> bool {
  outer.start <= inner.start && inner.end <= outer.end
}

/// `const router = useRouter()`.
struct Bound {
  name: String,
  declaration: Span,
  function: Option<Span>,
}

/// One property of a destructuring: its key, the one name it binds and its text.
struct Property {
  key: Option<String>,
  local: Option<String>,
  span: Span,
}

/// `const { locale } = router` or `const { locale } = useRouter()`.
struct Taken {
  declaration: Span,
  kind: &'static str,
  properties: Vec<Property>,
  rest: Option<Span>,
  /// The name destructured, none for the hook's call.
  from: Option<String>,
  from_span: Option<Span>,
  init: Span,
  function: Option<Span>,
}

/// `router.locale`, read and not called.
struct Member {
  whole: Span,
  /// The name read from, none for the hook's call.
  object: Option<String>,
  object_span: Span,
  field: String,
}

/// `router.push(to)`.
struct Method {
  object: String,
  object_span: Span,
  name: String,
  call: Span,
  args: Vec<Span>,
}

struct Found<'h> {
  hooks: &'h [String],
  functions: Vec<Span>,
  bound: Vec<Bound>,
  taken: Vec<Taken>,
  members: Vec<Member>,
  methods: Vec<Method>,
  /// The member each method call calls, which is no read of a field.
  called: Vec<Span>,
  /// Each read of a key of a member, `router.query.id`: the member, the whole read and the key.
  keyed: Vec<(Span, Span, String)>,
  /// Every member a call calls, whatever it is a member of.
  callees: Vec<Span>,
  references: Vec<(String, Span)>,
  bindings: Vec<(String, Span)>,
  /// Each identifier that is an element of an array, as a dependency list holds one.
  listed: Vec<Span>,
}

impl Found<'_> {
  fn hook_called(&self, expression: &Expression) -> bool {
    matches!(expression, Expression::CallExpression(call) if call.arguments.is_empty() && matches!(&call.callee, Expression::Identifier(callee) if self.hooks.iter().any(|hook| hook == callee.name.as_str())))
  }
}

impl<'a> Visit<'a> for Found<'_> {
  fn visit_function(&mut self, function: &js::Function<'a>, flags: ScopeFlags) {
    self.functions.push(function.span);
    walk::walk_function(self, function, flags);
    self.functions.pop();
  }

  fn visit_arrow_function_expression(&mut self, arrow: &js::ArrowFunctionExpression<'a>) {
    self.functions.push(arrow.span);
    walk::walk_arrow_function_expression(self, arrow);
    self.functions.pop();
  }

  fn visit_variable_declaration(&mut self, declaration: &js::VariableDeclaration<'a>) {
    if let [declarator] = declaration.declarations.as_slice() {
      if let Some(init) = &declarator.init {
        let function = self.functions.last().copied();
        match &declarator.id {
          BindingPattern::BindingIdentifier(name) if self.hook_called(init) => self.bound.push(Bound { name: name.name.to_string(), declaration: declaration.span, function }),
          BindingPattern::ObjectPattern(pattern) => {
            let from = match init {
              Expression::Identifier(name) => Some((Some(name.name.to_string()), Some(name.span))),
              init if self.hook_called(init) => Some((None, None)),
              _ => None,
            };
            if let Some((from, from_span)) = from {
              let properties = pattern
                .properties
                .iter()
                .map(|property| Property {
                  key: key_name(&property.key).map(str::to_owned),
                  local: match &property.value {
                    BindingPattern::BindingIdentifier(local) => Some(local.name.to_string()),
                    _ => None,
                  },
                  span: property.span,
                })
                .collect();
              self.taken.push(Taken { declaration: declaration.span, kind: declaration.kind.as_str(), properties, rest: pattern.rest.as_ref().map(|rest| rest.span), from, from_span, init: init.span(), function });
            }
          }
          _ => {}
        }
      }
    }
    walk::walk_variable_declaration(self, declaration);
  }

  fn visit_call_expression(&mut self, call: &js::CallExpression<'a>) {
    if let Expression::StaticMemberExpression(member) = &call.callee {
      self.callees.push(member.span);
      if let Expression::Identifier(object) = &member.object {
        self.called.push(member.span);
        self.methods.push(Method { object: object.name.to_string(), object_span: object.span, name: member.property.name.to_string(), call: call.span, args: call.arguments.iter().map(|argument| argument.span()).collect() });
      }
    }
    walk::walk_call_expression(self, call);
  }

  fn visit_static_member_expression(&mut self, member: &js::StaticMemberExpression<'a>) {
    if let Expression::StaticMemberExpression(inner) = &member.object {
      self.keyed.push((inner.span, member.span, member.property.name.to_string()));
    }
    if !self.called.contains(&member.span) {
      match &member.object {
        Expression::Identifier(object) => self.members.push(Member { whole: member.span, object: Some(object.name.to_string()), object_span: object.span, field: member.property.name.to_string() }),
        object if self.hook_called(object) => self.members.push(Member { whole: member.span, object: None, object_span: object.span(), field: member.property.name.to_string() }),
        _ => {}
      }
    }
    walk::walk_static_member_expression(self, member);
  }

  fn visit_array_expression(&mut self, array: &js::ArrayExpression<'a>) {
    for element in &array.elements {
      if let ArrayExpressionElement::Identifier(identifier) = element {
        self.listed.push(identifier.span);
      }
    }
    walk::walk_array_expression(self, array);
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
  use crate::{migrate, Tree};

  fn migrated(files: &[(&str, &str)]) -> (Tree, Vec<String>) {
    let mut tree = Tree::new();
    tree.insert("package.json", r#"{ "dependencies": { "next": "latest" } }"#);
    tree.insert("next.config.js", "module.exports = {\n  i18n: { locales: [\"en\", \"fr\", \"nl\"], defaultLocale: \"en\" },\n};\n");
    tree.insert("pages/index.tsx", "export default function Home() {\n  return <main />;\n}\n");
    for (path, text) in files {
      tree.insert(*path, *text);
    }
    let (out, report) = migrate(&tree);
    (out, report.notes.iter().map(ToString::to_string).collect())
  }

  /// REQUESTS 11.147.
  #[test]
  fn what_a_component_takes_from_the_router_at_once_reads_the_adapters_hooks() {
    let nav = "import { useRouter } from \"next/router\";\n\nexport default function Nav() {\n  const { locale, locales, asPath } = useRouter();\n  return (\n    <nav>\n      {locales?.map((tag) => (\n        <a key={tag} href={`/${tag}${asPath}`} className={tag === locale ? \"on\" : undefined}>\n          {tag}\n        </a>\n      ))}\n    </nav>\n  );\n}\n";
    let (tree, notes) = migrated(&[("components/Nav.tsx", nav)]);
    assert_eq!(
      tree.text("app/src/components/Nav.tsx").unwrap(),
      "import { useLocale, useLocales, usePath } from \"@snapfire/fsr/client/react\";\n\nexport default function Nav() {\n  const locale = useLocale();\n  const locales = useLocales();\n  const asPath = usePath();\n  return (\n    <nav>\n      {locales?.map((tag) => (\n        <a key={tag} href={`/${tag}${asPath}`} className={tag === locale ? \"on\" : undefined}>\n          {tag}\n        </a>\n      ))}\n    </nav>\n  );\n}\n"
    );
    let about: Vec<&String> = notes.iter().filter(|note| note.contains("Nav.tsx")).collect();
    assert_eq!(about.len(), 1, "{notes:#?}");
    assert!(about[0].starts_with("app/src/components/Nav.tsx:4: `asPath` held the query string too. `usePath()` answers the path alone"), "{notes:#?}");
  }

  /// REQUESTS 11.147.
  #[test]
  fn a_router_held_in_a_name_is_read_and_called_through_fsrs_hooks_and_functions() {
    let switcher = "import { useRouter } from \"next/router\";\n\nexport default function Switcher() {\n  const router = useRouter();\n  const { locales, locale: activeLocale } = router;\n  const others = (locales || []).filter((locale) => locale !== activeLocale);\n  return (\n    <ul>\n      {others.map((locale) => {\n        const { pathname, query } = router;\n        return (\n          <li key={locale}>\n            <button onClick={() => router.push(`/${locale}${pathname}`)}>\n              {locale} {query.tab}\n            </button>\n          </li>\n        );\n      })}\n      <li>{router.isFallback ? \"wait\" : router.defaultLocale}</li>\n      <li>{router.locale}</li>\n    </ul>\n  );\n}\n";
    let (tree, notes) = migrated(&[("components/Switcher.tsx", switcher)]);
    assert_eq!(
      tree.text("app/src/components/Switcher.tsx").unwrap(),
      "import { useLocale, useLocales, useParams, usePath, useQuery } from \"@snapfire/fsr/client/react\";\nimport { navigate } from \"@snapfire/fsr/client\";\n\nexport default function Switcher() {\n  const locales = useLocales();\n  const activeLocale = useLocale();\n  const pathname = usePath();\n  const routeQuery = useQuery();\n  const routeParams = useParams();\n  const query = { ...routeQuery, ...routeParams };\n  const others = (locales || []).filter((locale) => locale !== activeLocale);\n  return (\n    <ul>\n      {others.map((locale) => {\n        return (\n          <li key={locale}>\n            <button onClick={() => navigate(`/${locale}${pathname}`)}>\n              {locale} {query.tab}\n            </button>\n          </li>\n        );\n      })}\n      <li>{false ? \"wait\" : \"en\"}</li>\n      <li>{activeLocale}</li>\n    </ul>\n  );\n}\n"
    );
    let about: Vec<&String> = notes.iter().filter(|note| note.contains("Switcher.tsx")).collect();
    assert_eq!(about.len(), 1, "{notes:#?}");
    assert!(about[0].starts_with("app/src/components/Switcher.tsx:10: `pathname` named the route's pattern, `/post/[id]`. `usePath()` answers the path asked for"), "{notes:#?}");
  }

  /// REQUESTS 11.153.
  #[test]
  fn a_page_reads_a_key_of_query_from_the_routes_parameters_or_from_the_query_alone() {
    let post = "import { useRouter } from \"next/router\";\n\nexport default function Post() {\n  const { query } = useRouter();\n  return (\n    <p>\n      {query.id} {query.tab}\n    </p>\n  );\n}\n";
    let user = "import { useRouter } from \"next/router\";\n\nexport default function User() {\n  const router = useRouter();\n  const all = router.query;\n  return (\n    <p>\n      {router.query.name} {router.query.tab} {Object.keys(all).length}\n    </p>\n  );\n}\n";
    let (tree, notes) = migrated(&[("pages/post/[id].tsx", post), ("pages/user/[name].tsx", user)]);
    assert_eq!(
      tree.text("app/routes/post/[id]/page.tsx").unwrap(),
      "import { useParams, useQuery } from \"@snapfire/fsr/client/react\";\n\nexport default function Post() {\n  const routeParams = useParams();\n  const routeQuery = useQuery();\n  return (\n    <p>\n      {routeParams.id} {routeQuery.tab}\n    </p>\n  );\n}\n",
      "each key is read where the route says it is"
    );
    assert_eq!(
      tree.text("app/routes/user/[name]/page.tsx").unwrap(),
      "import { useParams, useQuery } from \"@snapfire/fsr/client/react\";\n\nexport default function User() {\n  const routeQuery = useQuery();\n  const routeParams = useParams();\n  const query = { ...routeQuery, ...routeParams };\n  const all = query;\n  return (\n    <p>\n      {routeParams.name} {routeQuery.tab} {Object.keys(all).length}\n    </p>\n  );\n}\n",
      "a read of the whole object keeps both"
    );
    assert!(!notes.iter().any(|note| note.contains("post/") || note.contains("user/")), "{notes:#?}");
  }

  /// REQUESTS 11.147.
  #[test]
  fn what_the_pass_cannot_write_keeps_the_router_with_a_note() {
    let track = "import { useEffect } from \"react\";\nimport Router, { useRouter } from \"next/router\";\n\nexport default function Track({ done }) {\n  const router = useRouter();\n  useEffect(() => {\n    router.events.on(\"routeChangeComplete\", done);\n  }, [router.events, done]);\n  return (\n    <p>\n      <button onClick={() => Router.push(\"/done\")}>{router.query.id}</button>\n      <button onClick={() => Router.replace(\"/post/[id]\", \"/post/1\")}>first</button>\n      <button onClick={() => router.reload()}>again</button>\n      <button onClick={() => router.push({ pathname: \"/x\" })}>object</button>\n    </p>\n  );\n}\n";
    let (tree, notes) = migrated(&[("components/Track.tsx", track), ("components/Viewer.tsx", "import { useQuery } from \"@apollo/client\";\nimport { useRouter } from \"next/router\";\n\nexport default function Viewer() {\n  const { query } = useRouter();\n  const { data } = useQuery(query.id);\n  return <p>{data}</p>;\n}\n")]);
    assert_eq!(
      tree.text("app/src/components/Viewer.tsx").unwrap(),
      "import { useQuery } from \"@apollo/client\";\nimport { useParams, useQuery as useRouteQuery } from \"@snapfire/fsr/client/react\";\n\nexport default function Viewer() {\n  const routeQuery = useRouteQuery();\n  const routeParams = useParams();\n  const query = { ...routeQuery, ...routeParams };\n  const { data } = useQuery(query.id);\n  return <p>{data}</p>;\n}\n",
      "a hook of the same name from another package keeps its name"
    );
    assert_eq!(
      tree.text("app/src/components/Track.tsx").unwrap(),
      "import { useEffect } from \"react\";\nimport { useRouter } from \"next/router\";\nimport { useParams, useQuery } from \"@snapfire/fsr/client/react\";\nimport { navigate } from \"@snapfire/fsr/client\";\n\nexport default function Track({ done }) {\n  const router = useRouter();\n  const routeQuery = useQuery();\n  const routeParams = useParams();\n  const query = { ...routeQuery, ...routeParams };\n  useEffect(() => {\n    router.events.on(\"routeChangeComplete\", done);\n  }, [router.events, done]);\n  return (\n    <p>\n      <button onClick={() => navigate(\"/done\")}>{query.id}</button>\n      <button onClick={() => navigate(\"/post/1\", false)}>first</button>\n      <button onClick={() => location.reload()}>again</button>\n      <button onClick={() => router.push({ pathname: \"/x\" })}>object</button>\n    </p>\n  );\n}\n"
    );
    let about: Vec<&String> = notes.iter().filter(|note| note.contains("Track.tsx")).collect();
    assert_eq!(about.len(), 2, "{notes:#?}");
    assert!(about.iter().any(|note| note.starts_with("app/src/components/Track.tsx:7: `router.events` has no counterpart this pass writes")), "{notes:#?}");
    assert!(about.iter().any(|note| note.starts_with("app/src/components/Track.tsx:14: `router.push` is given an object")), "{notes:#?}");
  }
}
