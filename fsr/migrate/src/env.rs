//! `process.env` reads. A `NEXT_PUBLIC_` variable becomes a `[public]` key:
//! a module imports it from the config module and a loader reads it from
//! `config`. `NODE_ENV` becomes the release environment the same two ways.
//! Any other variable is read with `env` from the host module, except in a
//! file that holds JSX, where it is a note.

use std::collections::BTreeSet;

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, BindingPattern, Declaration, Expression, MemberExpression, Statement};
use oxc_ast_visit::{walk, Visit};
use oxc_span::{GetSpan, Span};

use snapfire_fsr_core::context::{route_files, BodyKind};
use crate::edit::Edits;
use crate::items::tidy;
use crate::lift::ctx_type;
use crate::syntax::{is_script, last_property, lossy, params, parse, Param, Parsed};
use crate::{Pass, Report, Tree};

pub(crate) struct PublicEnv;

impl Pass for PublicEnv {
  fn name(&self) -> &'static str {
    "public-env"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let scripts: Vec<String> = tree.paths().filter(|p| p.starts_with("app/") && is_script(p)).map(str::to_owned).collect();
    // A file that holds a component and every file one imports may be loaded by the browser, where nothing of the host is.
    let components: BTreeSet<String> = scripts.iter().filter(|path| holds_component(tree, path)).cloned().collect();
    let graph = crate::unused::imports(tree);
    let mut browser = components.clone();
    let mut waiting: Vec<String> = browser.iter().cloned().collect();
    while let Some(path) = waiting.pop() {
      for imported in graph.get(&path).into_iter().flatten() {
        if browser.insert(imported.clone()) {
          waiting.push(imported.clone());
        }
      }
    }
    for path in scripts.iter().filter(|path| !browser.contains(*path)) {
      let Some(text) = tree.text(path).map(str::to_owned) else { continue };
      if !text.contains("process") {
        continue;
      }
      let allocator = Allocator::default();
      let Ok(parsed) = parse(&allocator, path, &text) else { continue };
      if let Some(read) = server_reads(&text, &parsed) {
        tree.insert(path.clone(), read);
      }
    }
    let mut keys = BTreeSet::new();
    for path in scripts {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      if !text.contains("process") {
        continue;
      }
      let allocator = Allocator::default();
      let Ok(parsed) = parse(&allocator, &path, &text) else { continue };
      let mut reads = EnvReads { found: Vec::new() };
      reads.visit_program(&parsed.program);
      if reads.found.is_empty() {
        continue;
      }
      let mut public = Vec::new();
      for read in reads.found {
        match deployment_key(&read.name) {
          Some(key) => public.push((read, key)),
          None => {
            let held = if components.contains(&path) { "a file that holds a component, which cannot read the environment" } else { "a file a component imports, which the browser may load and where nothing reads the environment" };
            report.note(&path, parsed.line(read.span), format!("`{}` is a server-only variable read in {held}; read it in the route's loader with `env(\"{}\")` from `@snapfire/fsr/host` and pass down what the page shows, so it was left for you", read.name, read.name));
          }
        }
      }
      if public.is_empty() {
        continue;
      }
      let file = path.rsplit('/').next().unwrap_or(&path);
      let loader = path.ends_with(route_files::LOADER_ENDING) || path.ends_with(".loader.js");
      let used = match (loader, BodyKind::names_file(file)) {
        (true, _) => loader_reads(tree, &path, &text, &parsed, &public, report),
        (false, true) => {
          for (read, key) in &public {
            report.note(&path, parsed.line(read.span), format!("`{}` is read in a body, which reads a deployment value as `config.{key}` from its context, so it was left for you", read.name));
          }
          None
        }
        (false, false) => Some(module_reads(tree, &path, &text, &parsed, &public)),
      };
      keys.extend(used.into_iter().flatten().filter(|key| key != RELEASE_KEY));
    }
    if !keys.is_empty() {
      report.config.push(format!("[public]\n{}", keys.iter().map(|k| format!("{k} = \"\"\n")).collect::<String>()));
    }
  }
}

/// `process.env.NAME` or `process.env["NAME"]`, by `NAME`.
fn env_name(e: &MemberExpression) -> Option<String> {
  let Expression::StaticMemberExpression(inner) = e.object() else { return None };
  let Expression::Identifier(process) = &inner.object else { return None };
  if process.name != "process" || inner.property.name != "env" {
    return None;
  }
  match e {
    MemberExpression::StaticMemberExpression(m) => Some(m.property.name.to_string()),
    MemberExpression::ComputedMemberExpression(c) => match &c.expression {
      Expression::StringLiteral(s) => Some(lossy(s.value)),
      _ => None,
    },
    MemberExpression::PrivateFieldExpression(_) => None,
  }
}

struct EnvRead {
  span: Span,
  name: String,
}

struct EnvReads {
  found: Vec<EnvRead>,
}

impl<'a> Visit<'a> for EnvReads {
  fn visit_member_expression(&mut self, n: &MemberExpression<'a>) {
    match env_name(n) {
      Some(name) => self.found.push(EnvRead { span: n.span(), name }),
      None => walk::walk_member_expression(self, n),
    }
  }
}

fn lower_camel(key: &str) -> String {
  let mut out = String::new();
  for (i, part) in key.split('_').filter(|p| !p.is_empty()).enumerate() {
    let mut chars = part.chars();
    if let Some(first) = chars.next() {
      if i == 0 {
        out.extend(first.to_lowercase());
      } else {
        out.extend(first.to_uppercase());
      }
      out.push_str(chars.as_str());
    }
  }
  out
}

/// The key `config` and the config module hold the release environment under, which the host fills and no `[public]` section declares.
const RELEASE_KEY: &str = "releaseEnv";

/// The key a variable is read by once it is FSR's: a `NEXT_PUBLIC_` variable's `[public]` key or the release environment for `NODE_ENV`. None for a server-only variable.
fn deployment_key(name: &str) -> Option<String> {
  match name {
    "NODE_ENV" => Some(RELEASE_KEY.to_owned()),
    _ => name.strip_prefix("NEXT_PUBLIC_").map(str::to_lowercase),
  }
}

/// `text` with each read of a server-only variable written as `env("NAME")` and `env` imported from the host module. None when it reads no such variable.
fn server_reads(text: &str, parsed: &Parsed) -> Option<String> {
  let mut reads = EnvReads { found: Vec::new() };
  reads.visit_program(&parsed.program);
  let server: Vec<&EnvRead> = reads.found.iter().filter(|read| deployment_key(&read.name).is_none()).collect();
  if server.is_empty() {
    return None;
  }
  let mut edits = Edits::default();
  for read in server {
    edits.replace(parsed.range(read.span), format!("env(\"{}\")", read.name));
  }
  let at = parsed.body().first().map_or(0, |first| parsed.range(first.span()).start);
  edits.replace(at..at, format!("import {{ env }} from \"{}\";\n", snapfire_fsr_lower::meaning::HOST_ROOT));
  Some(tidy(&edits.apply(text)))
}

/// Whether the script at `path` holds a component: it is a `.tsx` or `.jsx` file or it writes an element.
fn holds_component(tree: &Tree, path: &str) -> bool {
  if path.ends_with(".tsx") || path.ends_with(".jsx") {
    return true;
  }
  let Some(text) = tree.text(path) else { return false };
  if !text.contains('<') {
    return false;
  }
  struct Elements(bool);
  impl<'a> Visit<'a> for Elements {
    fn visit_jsx_element(&mut self, _: &oxc_ast::ast::JSXElement<'a>) {
      self.0 = true;
    }
    fn visit_jsx_fragment(&mut self, _: &oxc_ast::ast::JSXFragment<'a>) {
      self.0 = true;
    }
  }
  let allocator = Allocator::default();
  let Ok(parsed) = parse(&allocator, path, text) else { return false };
  let mut elements = Elements(false);
  elements.visit_program(&parsed.program);
  elements.0
}

/// Whether `name` stands as a whole identifier in `text` outside `reads`, where a new import of that name would collide with it.
fn names(text: &str, name: &str, reads: &[std::ops::Range<usize>]) -> bool {
  let word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
  text.match_indices(name).any(|(at, _)| {
    let before = text[..at].chars().next_back().is_some_and(word);
    let after = text[at + name.len()..].chars().next().is_some_and(word);
    !before && !after && !reads.iter().any(|read| read.start <= at && at < read.end)
  })
}

/// A module whose deployment reads become names imported from the config module, answering the keys it used. A key the file already names is imported under `<key>Value`.
fn module_reads(tree: &mut Tree, path: &str, text: &str, parsed: &Parsed, public: &[(EnvRead, String)]) -> BTreeSet<String> {
  let reads: Vec<std::ops::Range<usize>> = public.iter().map(|(read, _)| parsed.range(read.span)).collect();
  let keys: BTreeSet<String> = public.iter().map(|(_, key)| key.clone()).collect();
  let local = |key: &str| if names(text, key, &reads) { format!("{}Value", lower_camel(key)) } else { key.to_owned() };
  let mut edits = Edits::default();
  for (range, (_, key)) in reads.iter().zip(public) {
    edits.replace(range.clone(), local(key));
  }
  let imported: Vec<String> = keys.iter().map(|key| { let local = local(key); if local == *key { local } else { format!("{key} as {local}") } }).collect();
  let at = parsed.body().first().map_or(0, |first| parsed.range(first.span()).start);
  edits.replace(at..at, format!("import {{ {} }} from \"{}\";\n", imported.join(", "), snapfire_fsr_lower::meaning::CONFIG_MODULE));
  tree.insert(path.to_owned(), tidy(&edits.apply(text)));
  keys
}

fn ctx_import(text: &str) -> String {
  if text.lines().any(|l| l.starts_with("import") && l.contains("Ctx")) { String::new() } else { "import type { Ctx } from \"@snapfire/fsr/host\";\n".to_owned() }
}

/// How `load` reaches `config`, `config` from its destructuring or
/// `ctx.config`, with the edits that give it the field when it had none.
fn config_param(loader: &str, parsed: &Parsed, formals: &js::FormalParameters, body: &js::FunctionBody, path: &str, edits: &mut Edits) -> Option<String> {
  let first = params(formals).into_iter().next().map(|p| match p {
    Param::Plain(p) => Some(&p.pattern),
    Param::Other(_) => None,
  });
  match first {
    None => {
      let open = loader[..parsed.range(body.span).start].rfind('(')? + 1;
      edits.replace(open..open, format!("{{ config }}: {}", ctx_type(path)));
      Some("config".to_owned())
    }
    Some(Some(BindingPattern::ObjectPattern(obj))) => {
      let has = obj.properties.iter().any(|p| p.shorthand && matches!(&p.key, js::PropertyKey::StaticIdentifier(k) if k.name == "config"));
      if !has {
        match last_property(obj) {
          Some(last) => {
            let end = parsed.range(last).end;
            edits.replace(end..end, ", config");
          }
          None => {
            let open = parsed.range(obj.span).start + 1;
            edits.replace(open..open, " config ");
          }
        }
      }
      Some("config".to_owned())
    }
    Some(Some(BindingPattern::BindingIdentifier(i))) => Some(format!("{}.config", i.name)),
    Some(_) => None,
  }
}

/// A loader whose `load` reads `NEXT_PUBLIC_` variables, each read becoming
/// one of `config`, answering the keys it used.
fn loader_reads(tree: &mut Tree, path: &str, text: &str, parsed: &Parsed, public: &[(EnvRead, String)], report: &mut Report) -> Option<BTreeSet<String>> {
  let Some((formals, body)) = load_function(parsed) else {
    report.note(path, parsed.line(public[0].0.span), format!("`{}` is read outside `load`, where `config` does not reach, so it was left for you", public[0].0.name));
    return None;
  };
  let within = parsed.range(body.span);
  if let Some((read, _)) = public.iter().find(|(read, _)| { let at = parsed.range(read.span); at.start < within.start || at.end > within.end }) {
    report.note(path, parsed.line(read.span), format!("`{}` is read outside `load`, where `config` does not reach, so it was left for you", read.name));
    return None;
  }
  let mut edits = Edits::default();
  let config = config_param(text, parsed, formals, body, path, &mut edits)?;
  for (read, key) in public {
    edits.replace(parsed.range(read.span), format!("{config}.{key}"));
  }
  let import = if params(formals).is_empty() { ctx_import(text) } else { String::new() };
  tree.insert(path.to_owned(), tidy(&format!("{import}{}", edits.apply(text))));
  Some(public.iter().map(|(_, key)| key.clone()).collect())
}

/// The parameters and body of the `load` a loader exports.
fn load_function<'p, 'a>(parsed: &'p Parsed<'a>) -> Option<(&'p js::FormalParameters<'a>, &'p js::FunctionBody<'a>)> {
  for item in parsed.body() {
    let Statement::ExportDeclaration(export) = item else { continue };
    match &export.declaration {
      Declaration::FunctionDeclaration(f) if f.id.as_ref().is_some_and(|id| id.name == "load") => return Some((&f.params, f.body.as_ref()?)),
      Declaration::VariableDeclaration(var) => {
        for decl in &var.declarations {
          let (BindingPattern::BindingIdentifier(name), Some(init)) = (&decl.id, &decl.init) else { continue };
          if name.name != "load" {
            continue;
          }
          match init {
            Expression::ArrowFunctionExpression(a) => match &a.body {
              js::ArrowFunctionBody::FunctionBody(b) => return Some((&a.params, b)),
              _ => return None,
            },
            Expression::FunctionExpression(f) => return Some((&f.params, f.body.as_ref()?)),
            _ => return None,
          }
        }
      }
      _ => {}
    }
  }
  None
}

#[cfg(test)]
mod tests {
  use crate::{migrate, Tree};

  fn tree(files: &[(&str, &str)]) -> Tree {
    let mut t = Tree::new();
    for (p, s) in files {
      t.insert(*p, *s);
    }
    t
  }

  /// DEFECTS 1.424.
  #[test]
  fn a_server_read_in_a_file_a_component_imports_is_left_with_a_note() {
    let auth = "const SECRET = process.env.TOKEN_SECRET;\n\nexport function sign(value) {\n  return value + SECRET;\n}\n";
    let panel = "import { sign } from \"../lib/auth\";\n\nexport default function Panel() {\n  return <p>{typeof window === \"undefined\" ? sign(\"a\") : null}</p>;\n}\n";
    let page = "import Panel from \"../components/panel\";\n\nexport default function Home() {\n  return <Panel />;\n}\n";
    let input = tree(&[("package.json", r#"{ "dependencies": { "next": "latest" } }"#), ("lib/auth.js", auth), ("components/panel.js", panel), ("pages/index.js", page)]);
    let (out, report) = migrate(&input);
    let (path, moved) = out.iter().find(|(path, _)| path.contains("lib/auth")).map(|(path, bytes)| (path.to_owned(), String::from_utf8_lossy(bytes).into_owned())).expect("the module is kept");
    assert!(moved.contains("process.env.TOKEN_SECRET") && !moved.contains("@snapfire/fsr/host"), "a file the browser loads imports nothing of the host: {moved}");
    assert!(report.notes.iter().any(|note| note.file == path && note.message.contains("`TOKEN_SECRET`") && note.message.contains("a component imports")), "{:?}", report.notes);
  }

  /// REQUESTS 11.136.
  #[test]
  fn a_layout_reading_a_public_variable_imports_it_from_the_config_module() {
    let layout = "import { GoogleAnalytics } from \"@next/third-parties/google\";\n\nexport default function RootLayout({\n  children,\n}: {\n  children: React.ReactNode;\n}) {\n  return (\n    <html lang=\"en\">\n      <GoogleAnalytics gaId={process.env.NEXT_PUBLIC_GA_ID as string} />\n      <body>{children}</body>\n    </html>\n  );\n}\n";
    let input = tree(&[("package.json", r#"{ "dependencies": { "next": "latest" } }"#), ("app/layout.tsx", layout), ("app/page.tsx", "export default function Page() {\n  return <main />;\n}\n")]);
    let (out, report) = migrate(&input);
    let layout = out.text("app/routes/layout.tsx").unwrap();
    assert!(layout.contains("<GoogleAnalytics gaId={ga_id as string} />"), "{layout}");
    assert!(layout.contains("import { ga_id } from \"@snapfire/fsr/config\";"), "{layout}");
    assert!(!layout.contains("process.env") && !layout.contains("LayoutProps"), "{layout}");
    assert!(out.text("app/routes/layout.loader.ts").is_none(), "no loader is written for a value the module imports");
    assert_eq!(report.config.iter().filter(|t| t.starts_with("[public]")).collect::<Vec<_>>(), ["[public]\nga_id = \"\"\n"]);
  }

  /// REQUESTS 11.136.
  #[test]
  fn a_module_constant_holding_a_public_variable_reads_the_config_module() {
    let page = "const API_KEY = process.env.NEXT_PUBLIC_GOOGLE_API_KEY;\n\nexport default function Page() {\n  return <iframe src={`https://maps.example/?key=${API_KEY}`} />;\n}\n";
    let input = tree(&[("package.json", r#"{ "dependencies": { "next": "latest" } }"#), ("app/page.tsx", page)]);
    let (out, report) = migrate(&input);
    let page = out.text("app/routes/page.tsx").unwrap();
    assert!(page.contains("import { google_api_key } from \"@snapfire/fsr/config\";"), "{page}");
    assert!(page.contains("const API_KEY = google_api_key;") && page.contains("export default function Page() {"), "{page}");
    assert!(!page.contains("process.env"), "{page}");
    assert!(report.config.iter().any(|t| t == "[public]\ngoogle_api_key = \"\"\n"), "{:?}", report.config);
  }

  /// REQUESTS 11.136.
  #[test]
  fn a_page_with_a_loader_of_its_own_imports_the_value_and_its_loader_takes_no_config() {
    let page = "export default async function Page() {\n  const posts = await fetchPosts();\n  return <Feed posts={posts} site={process.env.NEXT_PUBLIC_SITE_NAME} />;\n}\n\nasync function fetchPosts() {\n  return [];\n}\n";
    let input = tree(&[("package.json", r#"{ "dependencies": { "next": "latest" } }"#), ("app/page.tsx", page)]);
    let (out, _) = migrate(&input);
    let loader = out.text("app/routes/page.loader.ts").unwrap();
    assert!(loader.contains("return { posts };") && !loader.contains("config"), "{loader}");
    let page = out.text("app/routes/page.tsx").unwrap();
    assert!(page.contains("site={site_name}") && page.contains("import { site_name } from \"@snapfire/fsr/config\";"), "{page}");
  }

  #[test]
  fn a_loader_reads_a_public_variable_from_config() {
    let lift = crate::lift(&tree(&[("app/routes/blog/page.loader.ts", "export async function load({ params }) {\n  const token = process.env.NEXT_PUBLIC_BUTTER_CMS_API_KEY;\n  return { token, slug: params.slug };\n}\n")])).0;
    let mut out = lift.clone();
    let mut report = crate::Report::default();
    crate::Pass::run(&super::PublicEnv, &mut out, &mut report);
    let loader = out.text("app/routes/blog/page.loader.ts").unwrap();
    assert!(loader.contains("export async function load({ params, config }) {\n  const token = config.butter_cms_api_key;"), "{loader}");
    assert_eq!(report.config, ["[public]\nbutter_cms_api_key = \"\"\n"]);
  }

  /// REQUESTS 11.136.
  #[test]
  fn a_server_only_variable_is_a_note_and_a_module_below_a_route_imports_a_public_one() {
    let page = "export default function Page() {\n  return <p>{process.env.SECRET_TOKEN}</p>;\n}\n";
    let helper = "export const key = () => process.env.NEXT_PUBLIC_KEY;\n";
    let actions = "export async function save() {\n  return process.env.NEXT_PUBLIC_SITE_NAME;\n}\n";
    let input = tree(&[("package.json", r#"{ "dependencies": { "next": "latest" } }"#), ("app/page.tsx", page), ("lib/key.ts", helper)]);
    let (mut out, mut report) = migrate(&input);
    assert!(out.text("app/routes/page.tsx").unwrap().contains("process.env.SECRET_TOKEN"));
    let notes: Vec<String> = report.notes.iter().map(|n| n.to_string()).collect();
    assert!(notes.iter().any(|n| n.contains("app/routes/page.tsx:2") && n.contains("`SECRET_TOKEN`") && n.contains("env(\"SECRET_TOKEN\")")), "{notes:?}");
    assert!(!notes.iter().any(|n| n.contains("NEXT_PUBLIC_KEY")), "{notes:?}");
    let helper = out.text("app/src/lib/key.ts").unwrap();
    assert_eq!(helper, "import { key as keyValue } from \"@snapfire/fsr/config\";\nexport const key = () => keyValue;\n", "the file names `key` itself, so the import takes another name");
    assert!(report.config.iter().any(|t| t == "[public]\nkey = \"\"\n"), "{:?}", report.config);

    out.insert("app/routes/actions.ts", actions);
    crate::Pass::run(&super::PublicEnv, &mut out, &mut report);
    assert!(out.text("app/routes/actions.ts").unwrap().contains("process.env.NEXT_PUBLIC_SITE_NAME"), "a body other than a loader is left as written");
    let notes: Vec<String> = report.notes.iter().map(|n| n.to_string()).collect();
    assert!(notes.iter().any(|n| n.contains("app/routes/actions.ts:2") && n.contains("`config.site_name`")), "{notes:?}");
  }

  /// REQUESTS 11.135.
  #[test]
  fn node_env_reads_the_release_environment_the_host_fills() {
    let page = "export default function Page() {\n  return <main>{process.env.NODE_ENV === \"production\" ? <Analytics /> : null}</main>;\n}\n";
    let input = tree(&[("package.json", r#"{ "dependencies": { "next": "latest" } }"#), ("app/page.tsx", page)]);
    let (mut out, mut report) = migrate(&input);
    let page = out.text("app/routes/page.tsx").unwrap();
    assert!(page.contains("import { releaseEnv } from \"@snapfire/fsr/config\";") && page.contains("{releaseEnv === \"production\" ? <Analytics /> : null}"), "{page}");
    assert!(!report.config.iter().any(|t| t.starts_with("[public]")), "the host fills it, so no `[public]` key is declared: {:?}", report.config);

    out.insert("app/routes/blog/page.loader.ts", "export async function load({ params }) {\n  return { live: process.env.NODE_ENV === \"production\", slug: params.slug };\n}\n");
    crate::Pass::run(&super::PublicEnv, &mut out, &mut report);
    let loader = out.text("app/routes/blog/page.loader.ts").unwrap();
    assert!(loader.contains("export async function load({ params, config }) {\n  return { live: config.releaseEnv === \"production\","), "{loader}");
    assert!(!report.config.iter().any(|t| t.starts_with("[public]")), "{:?}", report.config);
  }

  /// REQUESTS 11.138.
  #[test]
  fn a_server_only_variable_is_read_with_env_from_the_host_module() {
    let lib = "export async function posts() {\n  const res = await fetch(`${process.env.API_URL}/posts`, { headers: { Authorization: `Bearer ${process.env[\"API_TOKEN\"]}` } });\n  return res.json();\n}\n";
    let input = tree(&[("package.json", r#"{ "dependencies": { "next": "latest" } }"#), ("app/page.tsx", "export default function Page() {\n  return <main />;\n}\n"), ("lib/posts.ts", lib)]);
    let (out, report) = migrate(&input);
    let lib = out.text("app/src/lib/posts.ts").unwrap();
    assert!(lib.starts_with("import { env } from \"@snapfire/fsr/host\";\n"), "{lib}");
    assert!(lib.contains("fetch(`${env(\"API_URL\")}/posts`") && lib.contains("`Bearer ${env(\"API_TOKEN\")}`"), "{lib}");
    assert!(!lib.contains("process.env"), "{lib}");
    let notes: Vec<String> = report.notes.iter().map(|n| n.to_string()).collect();
    assert!(!notes.iter().any(|n| n.contains("API_URL") || n.contains("API_TOKEN")), "{notes:?}");
    assert!(!report.config.iter().any(|t| t.starts_with("[public]")), "{:?}", report.config);
  }
}
