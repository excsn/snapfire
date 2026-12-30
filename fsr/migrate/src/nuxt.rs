//! Nuxt: the file layout, then what Nuxt writes for a component without being asked. A page keeps its language: `pages/about.vue` is `routes/about/page.vue`. A page that names its layout moves into a route group whose layout is that file. A fetch with a fixed address moves into the route's loader.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, BindingPattern, Expression, Statement};
use oxc_ast_visit::Visit;

use snapfire_fsr_core::context::route_files;

use crate::edit::Edits;
use crate::items::line_range;
use crate::relocate::{relocate, script_blocks, Aliases};
use crate::syntax::{argument, key_name, key_value, lossy, parse};
use crate::{Pass, Report, Tree};

pub(crate) fn passes() -> Vec<Box<dyn Pass>> {
  vec![Box::new(crate::vue_i18n::VueI18n), Box::new(Layout), Box::new(Templates), Box::new(Fetches), Box::new(Imports), Box::new(Left)]
}

const VUE_ADAPTER: &str = "@snapfire/fsr/client/vue";

/// What Vue exports that Nuxt lets a component use without importing it.
const VUE_NAMES: &[&str] = &[
  "ref", "shallowRef", "computed", "reactive", "shallowReactive", "readonly", "watch", "watchEffect", "toRef", "toRefs", "unref", "isRef", "nextTick", "onMounted", "onBeforeMount", "onUnmounted", "onBeforeUnmount", "onUpdated", "onBeforeUpdate", "provide", "inject", "h", "defineComponent", "defineAsyncComponent", "useSlots", "useAttrs", "useTemplateRef", "toValue", "markRaw", "toRaw", "triggerRef", "customRef", "effectScope", "onScopeDispose", "useId",
];

/// What Nuxt provides that has no counterpart to import, with where the same thing lives in FSR.
fn nuxt_note(name: &str) -> Option<&'static str> {
  Some(match name {
    "useFetch" | "useAsyncData" | "useLazyFetch" | "useLazyAsyncData" | "$fetch" => "only a loader fetches: a fetch with a fixed address belongs in the route's `page.loader.ts` and one the browser's state drives is an action",
    "useState" => "state the server and several components share is a store key, `useStore(key, initial)` from `@snapfire/fsr/client/vue`",
    "useCookie" => "a cookie is read in the route's loader with `cookies.get(name)?.value` and handed to the page. An action writes it with `cookies.set(name, value)`",
    "useRuntimeConfig" | "useAppConfig" => "a server value is `env(\"NAME\")` in a loader and a public one is a key of `[public]` in the configuration",
    "useRoute" => "the address is `usePath()`, `useQuery()` and `useParams()` from `@snapfire/fsr/client/vue`",
    "useRouter" | "navigateTo" => "a navigation is a `Link` or an action that ends in `redirect(to)`",
    "useHead" | "useSeoMeta" | "useServerSeoMeta" => "the head is the `meta` a loader module exports",
    "setPageLayout" => "a route's layout is fixed by its directory: a frame that depends on the request is one layout with a condition on its loader's data",
    "useNuxtApp" | "defineNuxtPlugin" | "useNuxtData" | "refreshNuxtData" | "clearNuxtData" | "callOnce" => "Nuxt's application object and its plugins have no counterpart: what a plugin installed for the browser belongs in the component that uses it",
    "defineNuxtRouteMiddleware" | "abortNavigation" => "every navigation goes to the server, so a route middleware is a branch of `app/middleware.ts`",
    "useError" | "createError" | "showError" | "clearError" => "a loader fails with `fail(kind, message)` and the route's `error` file renders it",
    "useRequestHeaders" | "useRequestHeader" => "a request's header is read in the route's loader with `headers.get(name)` and handed to the page",
    "useRequestEvent" | "useRequestURL" | "useRequestFetch" => "the request is read in `app/middleware.ts` and in a loader's `params`, `query`, `headers` and `cookies`",
    "defineEventHandler" | "eventHandler" | "getQuery" | "readBody" | "setCookie" | "getCookie" | "sendRedirect" => "a route handler exports a function for each method, `export async function GET({ params, query })`, answering a `Response`",
    _ => return None,
  })
}

/// Where the application's own files start: `app/` in a Nuxt 4 project, the root before it.
fn source_root(tree: &Tree) -> &'static str {
  if tree.contains("app/app.vue") || tree.paths().any(|path| path.starts_with("app/pages/")) {
    "app/"
  } else {
    ""
  }
}

/// The route a page file under `pages/` answers, as the directories under `routes/`.
fn page_route(rest: &str) -> Vec<String> {
  let stem = rest.strip_suffix(".vue").unwrap_or(rest);
  stem.split('/').filter(|segment| *segment != "index").map(str::to_owned).collect()
}

fn pascal(name: &str) -> String {
  let mut out = String::new();
  for piece in name.split(|c: char| !c.is_ascii_alphanumeric()).filter(|piece| !piece.is_empty()) {
    let mut chars = piece.chars();
    out.extend(chars.next().map(|first| first.to_ascii_uppercase()));
    out.extend(chars);
  }
  out
}

/// The layout a page names with `definePageMeta({ layout: "name" })`. `Some(None)` is `layout: false`.
fn named_layout(text: &str) -> Option<Option<String>> {
  for block in script_blocks(text) {
    let allocator = Allocator::default();
    let Ok(parsed) = parse(&allocator, "component.ts", &text[block]) else { continue };
    for item in parsed.body() {
      let Statement::ExpressionStatement(statement) = item else { continue };
      let Expression::CallExpression(call) = &statement.expression else { continue };
      if !matches!(&call.callee, Expression::Identifier(callee) if callee.name == "definePageMeta") {
        continue;
      }
      let Some(Expression::ObjectExpression(meta)) = call.arguments.first().map(argument) else { continue };
      for property in &meta.properties {
        match key_value(property) {
          Some(("layout", Expression::StringLiteral(name))) => return Some(Some(lossy(name.value))),
          Some(("layout", Expression::BooleanLiteral(flag))) if !flag.value => return Some(None),
          _ => {}
        }
      }
    }
  }
  None
}

/// Moves `pages/` to `app/routes/`, `app.vue` to the root layout and each named layout to a route group. `components/`, `composables/`, `utils/` and `assets/` go under `app/src/`, `public/` to `app/public/` and `server/api/` to route handlers. Imports are rewritten to follow.
struct Layout;

impl Pass for Layout {
  fn name(&self) -> &'static str {
    "nuxt-layout"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let root = source_root(tree);
    let pages = format!("{root}pages/");
    let layouts = format!("{root}layouts/");
    let has_default = tree.contains(&format!("{layouts}default.vue"));
    let page_files: Vec<String> = tree.paths().filter(|path| path.starts_with(&pages) && path.ends_with(".vue")).map(str::to_owned).collect();
    let mut moves = BTreeMap::new();
    let mut used_layouts: BTreeSet<String> = BTreeSet::new();
    // Each page as it is placed: its source, the group of the layout it names, its segments and whether it holds pages nested under it.
    let mut placed: Vec<(String, Option<String>, Vec<String>, bool)> = Vec::new();
    for path in &page_files {
      let rest = &path[pages.len()..];
      let segments = page_route(rest);
      for segment in &segments {
        let dynamic = segment.starts_with('[') && segment.ends_with(']') && segment.matches('[').count() == 1;
        if segment.contains('[') && !dynamic {
          report.note(path, 0, format!("`{segment}` mixes text with a parameter or is optional, which an FSR route has no form for; make the whole segment the parameter and read the rest of it in the loader"));
        }
      }
      // A page with a directory of pages under its own name renders them through `<NuxtPage>`, which is what a layout does.
      let nested = format!("{pages}{}/", rest.strip_suffix(".vue").unwrap_or(rest));
      let parent = !rest.ends_with("index.vue") && page_files.iter().any(|other| other.starts_with(&nested));
      let layout = match tree.text(path).and_then(named_layout) {
        Some(Some(name)) if tree.contains(&format!("{layouts}{name}.vue")) => Some(name),
        Some(Some(name)) => {
          report.note(path, 0, format!("names the layout `{name}`, which `layouts/` does not hold"));
          None
        }
        Some(None) => None,
        None => has_default.then(|| "default".to_owned()),
      };
      let mut to = vec!["app/routes".to_owned()];
      if let Some(layout) = &layout {
        used_layouts.insert(layout.clone());
        to.push(format!("({layout})"));
      }
      placed.push((path.clone(), layout.clone(), segments.clone(), parent));
      to.extend(segments);
      to.push(if parent { format!("{}.vue", route_files::LAYOUT) } else { format!("{}.vue", route_files::PAGE) });
      moves.insert(path.clone(), to.join("/"));
    }
    for path in tree.paths() {
      if path == format!("{root}app.vue") {
        let whole = tree.text(path).is_some_and(|text| !text.contains("<NuxtPage"));
        moves.insert(path.to_owned(), if whole { format!("app/routes/{}.vue", route_files::PAGE) } else { format!("app/routes/{}.vue", route_files::LAYOUT) });
      } else if path == format!("{root}error.vue") {
        moves.insert(path.to_owned(), "app/routes/error.vue".to_owned());
      } else if let Some(name) = path.strip_prefix(&layouts).and_then(|rest| rest.strip_suffix(".vue")) {
        match used_layouts.contains(name) {
          true => {
            moves.insert(path.to_owned(), format!("app/routes/({name})/{}.vue", route_files::LAYOUT));
          }
          false => report.note(path, 0, "no page names this layout, so it was left out; a layout is the `layout.vue` of the directory or the route group its pages sit in"),
        }
      } else if let Some(rest) = ["components/", "composables/", "utils/", "assets/", "stores/", "types/", "lib/"].iter().find_map(|dir| path.strip_prefix(&format!("{root}{dir}")).map(|rest| format!("{dir}{rest}"))) {
        moves.insert(path.to_owned(), format!("app/src/{rest}"));
      } else if let Some(rest) = path.strip_prefix("public/") {
        moves.insert(path.to_owned(), format!("app/public/{rest}"));
      } else if path.starts_with("app/locales/") && path.ends_with(".yaml") {
        // A catalog a translation pass wrote where FSR reads it.
        moves.insert(path.to_owned(), path.to_owned());
      } else if let Some(rest) = path.strip_prefix("server/api/").or_else(|| path.strip_prefix("server/routes/")) {
        let api = if path.starts_with("server/api/") { "api/" } else { "" };
        let stem = rest.rsplit_once('.').map_or(rest, |(stem, _)| stem);
        let stem = stem.strip_suffix(".get").or_else(|| stem.strip_suffix(".post")).or_else(|| stem.strip_suffix(".put")).or_else(|| stem.strip_suffix(".delete")).or_else(|| stem.strip_suffix(".patch")).unwrap_or(stem);
        let dir = stem.strip_suffix("/index").unwrap_or(stem);
        moves.insert(path.to_owned(), format!("app/routes/{api}{dir}/{}", route_files::HANDLER));
        report.note(path, 0, "a server route; an FSR route handler exports a function for each method, `export async function GET({ params, query })`, answering a `Response`, so write this handler in that form");
      } else if path.starts_with(&format!("{root}middleware/")) || path.starts_with("server/middleware/") {
        report.note(path, 0, "a middleware; every navigation goes to the server in FSR, so what it does is a branch of `app/middleware.ts`");
      } else if path.starts_with(&format!("{root}plugins/")) || path.starts_with("server/plugins/") || path.starts_with("modules/") {
        report.note(path, 0, "a Nuxt plugin or module, which has no counterpart; what it installed for the browser belongs in the component that uses it and what it did on the server in a loader or the middleware");
      }
    }
    let mut aliases = Aliases::read(tree);
    for alias in ["~", "@"] {
      aliases = aliases.with(&format!("{alias}/*"), &format!("{root}*"));
    }
    for alias in ["~~", "@@"] {
      aliases = aliases.with(&format!("{alias}/*"), "*");
    }
    *tree = relocate(tree, &moves, &aliases, report);
    // A page nested under another takes that page's markup whatever layout it names. A route group holds every layout on a page's path, so a parent page whose child names another layout is written in that layout's group too.
    let group = |layout: &Option<String>| layout.as_ref().map(|name| format!("({name})/")).unwrap_or_default();
    for (source, layout, segments, _) in placed.iter().filter(|(_, _, _, parent)| *parent) {
      let held = format!("app/routes/{}{}/{}.vue", group(layout), segments.join("/"), route_files::LAYOUT);
      let others: BTreeSet<&Option<String>> = placed.iter().filter(|(_, other, under, _)| other != layout && under.len() > segments.len() && under[..segments.len()] == segments[..]).map(|(_, other, _, _)| other).collect();
      for other in others {
        let again = format!("app/routes/{}{}/{}.vue", group(other), segments.join("/"), route_files::LAYOUT);
        let Some(bytes) = tree.get(&held).filter(|_| !tree.contains(&again)).map(<[u8]>::to_vec) else { continue };
        tree.insert(again.clone(), bytes);
        let named = other.as_deref().map_or("no layout".to_owned(), |name| format!("the layout `{name}`"));
        report.note(source, 0, format!("a page nested under this one names {named}, where this one does not. A route group holds every layout on a page's path, so this page is written twice, as `{held}` and as `{again}`; move what they share into a component under `app/src/` to keep one copy"));
      }
    }
  }
}

/// The byte range of a component's template, between its outermost `<template>` tags.
fn template_range(text: &str) -> Option<Range<usize>> {
  let open = text.find("<template")?;
  let start = open + text[open..].find('>')? + 1;
  let end = text.rfind("</template>")?;
  (start <= end).then_some(start..end)
}

/// The opening tag of an element.
struct Tag {
  open: Range<usize>,
}

/// Every element named `tag` in the part of `text` that `within` covers.
fn tags(text: &str, within: &Range<usize>, tag: &str) -> Vec<Tag> {
  let mut out = Vec::new();
  let needle = format!("<{tag}");
  let mut at = within.start;
  while let Some(found) = text[at..within.end].find(&needle) {
    let start = at + found;
    let after = start + needle.len();
    at = after;
    if text[after..].chars().next().is_some_and(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
      continue;
    }
    let mut quote = None;
    let mut end = None;
    for (offset, c) in text[after..within.end].char_indices() {
      match (quote, c) {
        (None, '"' | '\'') => quote = Some(c),
        (Some(open), c) if c == open => quote = None,
        (None, '>') => {
          end = Some(after + offset + 1);
          break;
        }
        _ => {}
      }
    }
    let Some(end) = end else { break };
    out.push(Tag { open: start..end });
    at = end;
  }
  out
}

/// Adds `line` to the component's `<script setup>`, else to the script it has, else in a block of its own.
fn with_import(text: &str, line: &str) -> String {
  if text.contains(line.trim_end()) {
    return text.to_owned();
  }
  let setup = text.match_indices("<script").find(|(at, _)| text[*at..].find('>').is_some_and(|end| text[*at..*at + end].contains("setup")));
  match setup {
    Some((at, _)) => {
      let start = at + text[at..].find('>').expect("checked") + 1;
      format!("{}\n{}{}", &text[..start], line.trim_end(), &text[start..])
    }
    // A component in the options API keeps its one script.
    None => match text.find("<script").and_then(|at| text[at..].find('>').map(|end| at + end + 1)) {
      Some(start) => format!("{}\n{}{}", &text[..start], line.trim_end(), &text[start..]),
      None => format!("<script setup lang=\"ts\">\n{}</script>\n\n{text}", line),
    },
  }
}

/// Rewrites what a template asks Nuxt for: `<NuxtPage>` is the layout's `<slot />`, `<NuxtLayout>` goes since a route's directory names its layout, `<NuxtLink to>` is FSR's `Link` with `href` and the loading indicator and the route announcer go.
struct Templates;

impl Pass for Templates {
  fn name(&self) -> &'static str {
    "nuxt-templates"
  }

  fn run(&self, tree: &mut Tree, _report: &mut Report) {
    let paths: Vec<String> = tree.paths().filter(|path| path.starts_with("app/") && path.ends_with(".vue")).map(str::to_owned).collect();
    for path in paths {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      let Some(template) = template_range(&text) else { continue };
      let mut edits = Edits::default();
      let closing = |edits: &mut Edits, tag: &str, with: &str| {
        let needle = format!("</{tag}>");
        let mut at = template.start;
        while let Some(found) = text[at..template.end].find(&needle) {
          let range = at + found..at + found + needle.len();
          edits.replace(if with.is_empty() { line_range(&text, range) } else { range }, with);
          at += found + needle.len();
        }
      };
      for tag in tags(&text, &template, "NuxtPage") {
        edits.replace(tag.open.clone(), "<slot />");
      }
      closing(&mut edits, "NuxtPage", "");
      for tag in tags(&text, &template, "NuxtLayout") {
        edits.replace(line_range(&text, tag.open.clone()), "");
      }
      closing(&mut edits, "NuxtLayout", "");
      for gone in ["NuxtLoadingIndicator", "NuxtRouteAnnouncer"] {
        for tag in tags(&text, &template, gone) {
          edits.replace(line_range(&text, tag.open.clone()), "");
        }
        closing(&mut edits, gone, "");
      }
      let links = tags(&text, &template, "NuxtLink");
      for tag in &links {
        let open = &text[tag.open.clone()];
        let renamed = open.replacen("<NuxtLink", "<Link", 1).replace(" :to=", " :href=").replace(" to=", " href=").replace("\n:to=", "\n:href=").replace("\nto=", "\nhref=");
        edits.replace(tag.open.clone(), renamed);
      }
      closing(&mut edits, "NuxtLink", "</Link>");
      if edits.is_empty() {
        continue;
      }
      let mut rewritten = edits.apply(&text);
      if !links.is_empty() {
        rewritten = with_import(&rewritten, &format!("import {{ Link }} from \"{VUE_ADAPTER}\";\n"));
      }
      tree.insert(path, rewritten);
    }
  }
}

/// The route directory of a page file under `app/routes/`.
fn route_dir(path: &str) -> Option<&str> {
  path.strip_suffix(&format!("/{}.vue", route_files::PAGE))
}

/// What a page read that its loader reads for it now.
enum Moved {
  /// A `useFetch` of this address.
  Fetch(String),
  /// A `useLazyFetch` of this address, which the loader does not wait for.
  Late(String),
  /// A `useCookie` of this name.
  Cookie(String),
}

/// Moves a page's `useFetch` of a fixed address and its `useCookie` of a fixed name into the route's loader. The page takes what each answered as a prop under the name it read it by. One the pass cannot move is left for the note every remaining call gets.
struct Fetches;

impl Pass for Fetches {
  fn name(&self) -> &'static str {
    "nuxt-fetch"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let pages: Vec<String> = tree.paths().filter(|path| path.starts_with("app/routes/") && route_dir(path).is_some()).map(str::to_owned).collect();
    for path in pages {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      let Some(block) = script_blocks(&text).into_iter().next() else { continue };
      let allocator = Allocator::default();
      let Ok(parsed) = parse(&allocator, "component.ts", &text[block.clone()]) else { continue };
      let script = &text[block.clone()];
      if script.contains("defineProps") {
        continue;
      }
      let mut moved: Vec<(String, Moved)> = Vec::new();
      // Each pending and answered pair of the template with the `<Suspense>` that takes its place.
      let mut awaits: Vec<(String, String)> = Vec::new();
      // What a fetch that has answered holds beside its data, declared for the template to read.
      let mut settled: Vec<String> = Vec::new();
      let mut edits = Edits::default();
      for item in parsed.body() {
        let Statement::VariableDeclaration(var) = item else { continue };
        let [declarator] = var.declarations.as_slice() else { continue };
        let Some(init) = &declarator.init else { continue };
        let awaited = match init {
          Expression::AwaitExpression(awaited) => &awaited.argument,
          other => other,
        };
        let Expression::CallExpression(call) = awaited else { continue };
        let Expression::Identifier(callee) = &call.callee else { continue };
        let [address] = call.arguments.as_slice() else { continue };
        let Expression::StringLiteral(address) = argument(address) else { continue };
        // What the fetch hands over beside its data, each by the key it has and the name the page calls it.
        let mut beside: Vec<(&str, String)> = Vec::new();
        let name = match (callee.name.as_str(), &declarator.id) {
          ("useFetch" | "useLazyFetch", BindingPattern::ObjectPattern(pattern)) => {
            let mut data = None;
            let mut read = pattern.rest.is_none();
            for property in &pattern.properties {
              match (key_name(&property.key), &property.value) {
                (Some("data"), BindingPattern::BindingIdentifier(name)) => data = Some(name),
                (Some(key @ ("pending" | "status" | "error")), BindingPattern::BindingIdentifier(name)) => beside.push((key, name.name.to_string())),
                _ => read = false,
              }
            }
            match (data, read) {
              (Some(name), true) => name,
              _ => continue,
            }
          }
          ("useCookie", BindingPattern::BindingIdentifier(name)) => name,
          _ => continue,
        };
        // In the script the name is a ref, read through `.value`. As a prop it is the value itself.
        let name = name.name.to_string();
        let own = parsed.range(var.span);
        let mut reads = Reads { name: &name, own: var.span, found: false };
        reads.visit_program(&parsed.program);
        for (_, held) in &beside {
          let mut other = Reads { name: held, own: var.span, found: false };
          other.visit_program(&parsed.program);
          reads.found |= other.found;
        }
        if reads.found {
          continue;
        }
        let address = lossy(address.value);
        if callee.name == "useCookie" {
          report.note(&path, 0, format!("its loader reads the cookie `{address}` as text and hands it to the page. Nuxt read a value that was JSON as what it held, so parse it in the loader when the page needs more than the text. A page writes a cookie through an action that calls `cookies.set`"));
          moved.push((name, Moved::Cookie(address)));
        } else {
          if address.starts_with('/') {
            report.note(&path, 0, format!("its loader fetches `{address}` from this application over HTTP, since the page did; call what that route calls from the loader"));
          }
          // A lazy fetch whose template shows one element while it is pending and the next once it has answered is a field the loader does not wait for, read under Vue's own `<Suspense>`. Any other fetch has answered by the time the page renders.
          let pair = (callee.name == "useLazyFetch").then(|| beside.iter().find(|(key, _)| *key == "pending").and_then(|(_, pending)| pending_pair(&text, pending))).flatten();
          match pair {
            Some((whole, shown, waiting)) => {
              let indent: String = text[..whole.start].chars().rev().take_while(|c| matches!(c, ' ' | '\t')).collect();
              awaits.push((text[whole].to_owned(), format!("<Suspense>\n{indent}  {shown}\n{indent}  <template #fallback>\n{indent}    {waiting}\n{indent}  </template>\n{indent}</Suspense>")));
              moved.push((name, Moved::Late(address)));
            }
            None => {
              for (key, held) in &beside {
                settled.push(format!("const {held} = {};", match *key {
                  "pending" => "false",
                  "status" => "\"success\"",
                  _ => "null",
                }));
              }
              moved.push((name, Moved::Fetch(address)));
            }
          }
        }
        edits.replace(line_range(script, own), "");
      }
      if moved.is_empty() {
        continue;
      }
      let dir = route_dir(&path).expect("a page");
      let loader_path = format!("{dir}/{}", route_files::PAGE_LOADER);
      if tree.contains(&loader_path) {
        continue;
      }
      let reads_cookies = moved.iter().any(|(_, moved)| matches!(moved, Moved::Cookie(_)));
      let takes = if reads_cookies { format!("{{ cookies }}: {}", crate::lift::ctx_type(&loader_path)) } else { String::new() };
      let ctx_import = if reads_cookies { "import type { Ctx } from \"@snapfire/fsr/host\";\n\n" } else { "" };
      // A fetch the loader does not wait for is an `async` function it calls without `await`, which is what the build reads as a field that arrives late.
      let reader = if moved.iter().any(|(_, moved)| matches!(moved, Moved::Late(_))) { "async function read(address: string) {\n  const response = await fetch(address);\n  return await response.json();\n}\n\n" } else { "" };
      let mut loader = format!("{ctx_import}{reader}export async function load({takes}) {{\n");
      for (at, (name, moved)) in moved.iter().enumerate() {
        match moved {
          Moved::Fetch(address) => loader.push_str(&format!("  const response{at} = await fetch({address:?});\n  const {name} = await response{at}.json();\n")),
          Moved::Late(address) => loader.push_str(&format!("  const {name} = read({address:?});\n")),
          Moved::Cookie(cookie) => loader.push_str(&format!("  const {name} = cookies.get({cookie:?})?.value ?? null;\n")),
        }
      }
      loader.push_str(&format!("  return {{ {} }};\n}}\n", moved.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>().join(", ")));
      // A script that names no language is JavaScript, which has no type to declare the props by.
      let typed = text[..block.start].rfind("<script").is_some_and(|open| text[open..block.start].contains("lang=\"ts\"") || text[open..block.start].contains("lang='ts'"));
      let props = match typed {
        true => format!("defineProps<{{ {} }}>();\n", moved.iter().map(|(name, _)| format!("{name}: any")).collect::<Vec<_>>().join("; ")),
        false => format!("defineProps([{}]);\n", moved.iter().map(|(name, _)| format!("{name:?}")).collect::<Vec<_>>().join(", ")),
      };
      let kept = edits.apply(script);
      let mut lines: Vec<String> = Vec::new();
      lines.extend(Some(kept.trim_matches('\n').to_owned()).filter(|kept| !kept.is_empty()));
      lines.extend(settled);
      let script = match lines.is_empty() {
        true => format!("\n{props}"),
        false => format!("\n{}\n{props}", lines.join("\n")),
      };
      let mut rewritten = format!("{}{script}{}", &text[..block.start], &text[block.end..]);
      for (pair, with) in &awaits {
        rewritten = rewritten.replacen(pair.as_str(), with, 1);
      }
      tree.insert(path, rewritten);
      tree.insert(loader_path, loader);
    }
  }
}

/// The element that opens at `open`, a `<` in `text`, through its closing tag. Elements of the same name inside it are passed over.
fn element_at(text: &str, open: usize) -> Option<Range<usize>> {
  let tag_end = |from: usize| {
    let mut quote: Option<char> = None;
    text[from..].char_indices().find_map(|(at, c)| match (quote, c) {
      (Some(q), c) if c == q => {
        quote = None;
        None
      }
      (Some(_), _) => None,
      (None, '"' | '\'') => {
        quote = Some(c);
        None
      }
      (None, '>') => Some(from + at + 1),
      _ => None,
    })
  };
  let name: String = text[open + 1..].chars().take_while(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.')).collect();
  let head = tag_end(open)?;
  if name.is_empty() || text[open..head].ends_with("/>") {
    return (!name.is_empty()).then_some(open..head);
  }
  let (opening, closing) = (format!("<{name}"), format!("</{name}>"));
  let (mut depth, mut at) = (1usize, head);
  loop {
    let close = text[at..].find(&closing).map(|found| at + found)?;
    let nested = text[at..close].find(&opening).map(|found| at + found).filter(|found| !text[found + opening.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '-'));
    match nested {
      Some(found) => {
        let end = tag_end(found)?;
        depth += usize::from(!text[found..end].ends_with("/>"));
        at = end;
      }
      None => {
        depth -= 1;
        if depth == 0 {
          return Some(open..close + closing.len());
        }
        at = close + closing.len();
      }
    }
  }
}

/// The two elements a template shows for a lazy fetch, one under `v-if` on `pending` and the next under `v-else`: the range of both, then the one shown once the fetch has answered and the one shown while it is pending, each without its condition.
fn pending_pair(text: &str, pending: &str) -> Option<(Range<usize>, String, String)> {
  let template = template_range(text)?;
  let (condition, waits_first) = [(format!(" v-if=\"{pending}\""), true), (format!(" v-if=\"!{pending}\""), false)].into_iter().find(|(condition, _)| text[template.clone()].contains(condition.as_str()))?;
  let at = template.start + text[template.clone()].find(&condition)?;
  let first = element_at(text, text[..at].rfind('<')?)?;
  let gap = text[first.end..].len() - text[first.end..].trim_start().len();
  let second = element_at(text, first.end + gap).filter(|_| text[first.end + gap..].starts_with('<'))?;
  let head = &text[second.start..second.start + text[second.clone()].find('>')?];
  let otherwise = head.find(" v-else").filter(|found| !head[found + " v-else".len()..].starts_with("-if"))?;
  let (first_text, mut second_text) = (text[first.clone()].replacen(&condition, "", 1), text[second.clone()].to_owned());
  second_text.replace_range(otherwise..otherwise + " v-else".len(), "");
  let (shown, waiting) = if waits_first { (second_text, first_text) } else { (first_text, second_text) };
  Some((first.start..second.end, shown, waiting))
}

/// Whether a script reads `name` anywhere but in the declaration at `own`.
struct Reads<'n> {
  name: &'n str,
  own: oxc_span::Span,
  found: bool,
}

impl<'a> Visit<'a> for Reads<'_> {
  fn visit_identifier_reference(&mut self, identifier: &js::IdentifierReference<'a>) {
    let inside = self.own.start <= identifier.span.start && identifier.span.end <= self.own.end;
    self.found |= identifier.name == self.name && !inside;
  }
}

#[derive(Default)]
struct Names {
  read: BTreeSet<String>,
  bound: BTreeSet<String>,
}

impl<'a> Visit<'a> for Names {
  fn visit_identifier_reference(&mut self, identifier: &js::IdentifierReference<'a>) {
    self.read.insert(identifier.name.to_string());
  }

  fn visit_binding_identifier(&mut self, identifier: &js::BindingIdentifier<'a>) {
    self.bound.insert(identifier.name.to_string());
  }
}

/// The name Nuxt gives a component by its path under `components/`: each directory then the file, in PascalCase, with a directory the file's name already starts with left out.
fn component_name(rest: &str) -> String {
  let stem = rest.strip_suffix(".vue").unwrap_or(rest);
  let mut name = String::new();
  let segments: Vec<&str> = stem.split('/').collect();
  for (at, segment) in segments.iter().enumerate() {
    let piece = pascal(segment);
    if at + 1 == segments.len() && piece.starts_with(&name) {
      return piece;
    }
    name.push_str(&piece);
  }
  name
}

/// `ThePanel` as `the-panel`.
fn kebab(name: &str) -> String {
  let mut out = String::new();
  for (at, c) in name.chars().enumerate() {
    if c.is_ascii_uppercase() && at > 0 {
      out.push('-');
    }
    out.push(c.to_ascii_lowercase());
  }
  out
}

/// Writes the imports Nuxt adds without being asked: what a script uses of Vue, each component under `components/` a template places and each function `composables/`, `utils/` and `stores/` export that a script calls. `@pinia/nuxt` brings `defineStore` the same way.
struct Imports;

impl Pass for Imports {
  fn name(&self) -> &'static str {
    "nuxt-imports"
  }

  fn run(&self, tree: &mut Tree, _report: &mut Report) {
    let components: Vec<(String, String)> = tree.paths().filter_map(|path| path.strip_prefix("app/src/components/").filter(|rest| rest.ends_with(".vue")).map(|rest| (component_name(rest), format!("@src/components/{rest}")))).collect();
    // Each exported function: its name, the module it is imported from and the file that declares it.
    let mut functions: Vec<(String, String, String)> = Vec::new();
    for path in tree.paths().filter(|path| ["app/src/composables/", "app/src/utils/", "app/src/stores/"].iter().any(|dir| path.starts_with(dir)) && crate::syntax::is_script(path)) {
      let Some(text) = tree.text(path) else { continue };
      let allocator = Allocator::default();
      let Ok(parsed) = parse(&allocator, path, text) else { continue };
      let rel = path.strip_prefix("app/src/").expect("checked");
      let module = format!("@src/{}", rel.rsplit_once('.').map_or(rel, |(stem, _)| stem));
      for item in parsed.body() {
        let Statement::ExportDeclaration(export) = item else { continue };
        match &export.declaration {
          js::Declaration::FunctionDeclaration(function) => functions.extend(function.id.iter().map(|id| (id.name.to_string(), module.clone(), path.to_owned()))),
          js::Declaration::VariableDeclaration(var) => {
            for declarator in &var.declarations {
              if let BindingPattern::BindingIdentifier(id) = &declarator.id {
                functions.push((id.name.to_string(), module.clone(), path.to_owned()));
              }
            }
          }
          _ => {}
        }
      }
    }
    let paths: Vec<String> = tree.paths().filter(|path| path.starts_with("app/") && (path.ends_with(".vue") || crate::syntax::is_script(path))).map(str::to_owned).collect();
    for path in paths {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      let vue = path.ends_with(".vue");
      let blocks = if vue { script_blocks(&text) } else { vec![0..text.len()] };
      let mut names = Names::default();
      for block in &blocks {
        let allocator = Allocator::default();
        if let Ok(parsed) = parse(&allocator, if vue { "component.ts" } else { &path }, &text[block.clone()]) {
          names.visit_program(&parsed.program);
        }
      }
      let mut lines = Vec::new();
      let from_vue: Vec<&str> = VUE_NAMES.iter().copied().filter(|name| names.read.contains(*name) && !names.bound.contains(*name)).collect();
      if !from_vue.is_empty() {
        lines.push(format!("import {{ {} }} from \"vue\";\n", from_vue.join(", ")));
      }
      let of_pinia: Vec<&str> = ["defineStore", "storeToRefs"].into_iter().filter(|name| names.read.contains(*name) && !names.bound.contains(*name)).collect();
      if !of_pinia.is_empty() {
        lines.push(format!("import {{ {} }} from \"pinia\";\n", of_pinia.join(", ")));
      }
      for (name, module, file) in &functions {
        if names.read.contains(name) && !names.bound.contains(name) && *file != path {
          lines.push(format!("import {{ {name} }} from \"{module}\";\n"));
        }
      }
      if let (true, Some(template)) = (vue, template_range(&text)) {
        for (name, module) in &components {
          let placed = !tags(&text, &template, name).is_empty() || !tags(&text, &template, &kebab(name)).is_empty() || !tags(&text, &template, &format!("Lazy{name}")).is_empty();
          if placed && !names.bound.contains(name) && !path.ends_with(module.trim_start_matches("@src/")) {
            lines.push(format!("import {name} from \"{module}\";\n"));
          }
        }
      }
      if lines.is_empty() {
        continue;
      }
      let rewritten = match vue {
        true => lines.iter().rev().fold(text.clone(), |text, line| with_import(&text, line)),
        false => format!("{}{text}", lines.concat()),
      };
      tree.insert(path, rewritten);
    }
  }
}

/// Notes each thing a migrated file still asks Nuxt for.
struct Left;

impl Pass for Left {
  fn name(&self) -> &'static str {
    "nuxt-left"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let paths: Vec<String> = tree.paths().filter(|path| path.starts_with("app/") && (path.ends_with(".vue") || crate::syntax::is_script(path))).map(str::to_owned).collect();
    for path in paths {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      let vue = path.ends_with(".vue");
      let blocks = if vue { script_blocks(&text) } else { vec![0..text.len()] };
      let mut edits = Edits::default();
      if let (true, Some(template)) = (vue, template_range(&text)) {
        for tag in tags(&text, &template, "ClientOnly") {
          let line = text[..tag.open.start].matches('\n').count() + 1;
          report.note(&path, line, "`<ClientOnly>` is Nuxt's; put what it holds in a component that shows it once mounted, `const mounted = ref(false)` and `onMounted(() => { mounted.value = true })`, with the fallback under `v-else`");
        }
      }
      for block in blocks {
        let before = text[..block.start].matches('\n').count();
        let allocator = Allocator::default();
        let Ok(parsed) = parse(&allocator, if vue { "component.ts" } else { &path }, &text[block.clone()]) else { continue };
        let mut calls = Calls { found: Vec::new() };
        calls.visit_program(&parsed.program);
        for (name, span) in calls.found {
          if name == "definePageMeta" {
            continue;
          }
          if let Some(instead) = nuxt_note(&name) {
            report.note(&path, before + parsed.line(span), format!("`{name}` is Nuxt's; {instead}"));
          }
        }
        for item in parsed.body() {
          let Statement::ImportDeclaration(import) = item else { continue };
          let source = lossy(import.source.value);
          if source == "pinia" || source.starts_with("@src/stores/") {
            report.note(&path, before + parsed.line(import.span), "a Pinia store needs the plugin of one Vue application and each island of FSR's is one; state several components share is a store key, `useStore(key, initial)` from `@snapfire/fsr/client/vue`");
          }
        }
        for item in parsed.body() {
          let Statement::ExpressionStatement(statement) = item else { continue };
          let Expression::CallExpression(call) = &statement.expression else { continue };
          if !matches!(&call.callee, Expression::Identifier(callee) if callee.name == "definePageMeta") {
            continue;
          }
          let keys: Vec<&str> = match call.arguments.first().map(argument) {
            Some(Expression::ObjectExpression(meta)) => meta.properties.iter().filter_map(|property| key_value(property).map(|(key, _)| key)).collect(),
            _ => Vec::new(),
          };
          for key in keys.iter().filter(|key| **key != "layout") {
            let instead = match *key {
              "middleware" => "what a route's middleware checks is a branch of `app/middleware.ts`",
              "title" | "description" => "the head is the `meta` a loader module exports",
              _ => "a route has no metadata of its own to read back",
            };
            report.note(&path, before + parsed.line(statement.span), format!("`definePageMeta` sets `{key}`; {instead}"));
          }
          let range = parsed.range(statement.span);
          edits.replace(line_range(&text, block.start + range.start..block.start + range.end), "");
        }
      }
      if !edits.is_empty() {
        tree.insert(path, edits.apply(&text));
      }
    }
  }
}

struct Calls {
  found: Vec<(String, oxc_span::Span)>,
}

impl<'a> Visit<'a> for Calls {
  fn visit_call_expression(&mut self, call: &js::CallExpression<'a>) {
    if let Expression::Identifier(callee) = &call.callee {
      self.found.push((callee.name.to_string(), call.span));
    }
    oxc_ast_visit::walk::walk_call_expression(self, call);
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn migrated(files: &[(&str, &str)]) -> (Tree, Report) {
    let mut tree = Tree::new();
    tree.insert("package.json", "{ \"dependencies\": { \"nuxt\": \"^4.0.0\", \"vue\": \"^3.5.0\" } }");
    for (path, text) in files {
      tree.insert(*path, *text);
    }
    crate::migrate(&tree)
  }

  #[test]
  fn pages_are_route_files_and_a_named_layout_is_a_route_group() {
    let (tree, report) = migrated(&[
      ("app.vue", "<template>\n  <NuxtLayout>\n    <NuxtPage />\n  </NuxtLayout>\n</template>\n"),
      ("layouts/default.vue", "<template>\n  <div class=\"default\"><slot /></div>\n</template>\n"),
      ("layouts/custom.vue", "<template>\n  <div class=\"custom\"><slot /></div>\n</template>\n"),
      ("layouts/unused.vue", "<template>\n  <slot />\n</template>\n"),
      ("pages/index.vue", "<template>\n  <p>home</p>\n</template>\n"),
      ("pages/custom.vue", "<script setup>\ndefinePageMeta({\n  layout: 'custom',\n})\n</script>\n\n<template>\n  <p>custom</p>\n</template>\n"),
      ("pages/bare.vue", "<script setup>\ndefinePageMeta({ layout: false })\n</script>\n\n<template>\n  <p>bare</p>\n</template>\n"),
      ("pages/parent.vue", "<template>\n  <h1>Parent</h1>\n  <NuxtPage />\n</template>\n"),
      ("pages/parent/index.vue", "<template>\n  <p>child</p>\n</template>\n"),
      ("pages/users/[id].vue", "<template>\n  <p>user</p>\n</template>\n"),
      ("pages/catchall/[...id].vue", "<template>\n  <p>all</p>\n</template>\n"),
      ("public/favicon.ico", ""),
      ("nuxt.config.ts", "export default defineNuxtConfig({})\n"),
    ]);
    assert_eq!(report.source, Some(crate::Source::Nuxt));
    let mut paths: Vec<&str> = tree.paths().collect();
    paths.sort();
    assert_eq!(
      paths,
      [
        "app/public/favicon.ico",
        "app/routes/(custom)/custom/page.vue",
        "app/routes/(custom)/layout.vue",
        "app/routes/(default)/catchall/[...id]/page.vue",
        "app/routes/(default)/layout.vue",
        "app/routes/(default)/page.vue",
        "app/routes/(default)/parent/layout.vue",
        "app/routes/(default)/parent/page.vue",
        "app/routes/(default)/users/[id]/page.vue",
        "app/routes/bare/page.vue",
        "app/routes/layout.vue",
      ]
    );
    assert_eq!(tree.text("app/routes/layout.vue").unwrap(), "<template>\n    <slot />\n</template>\n");
    assert_eq!(tree.text("app/routes/(default)/parent/layout.vue").unwrap(), "<template>\n  <h1>Parent</h1>\n  <slot />\n</template>\n");
    assert_eq!(tree.text("app/routes/(custom)/custom/page.vue").unwrap(), "<script setup>\n</script>\n\n<template>\n  <p>custom</p>\n</template>\n");
    assert!(report.notes.iter().any(|note| note.file == "layouts/unused.vue"), "{:?}", report.notes);
  }

  #[test]
  fn a_cookie_a_page_only_shows_is_read_by_its_loader() {
    let page = "<script setup lang=\"ts\">\nconst theme = useCookie<string>('theme')\nconst logins = useCookie<number>('logins')\nconst bump = () => { logins.value = (logins.value || 0) + 1 }\n</script>\n\n<template>\n  <p :class=\"theme\">{{ logins }}</p>\n</template>\n";
    let (tree, report) = migrated(&[("pages/index.vue", page)]);
    assert_eq!(tree.text("app/routes/page.loader.ts").unwrap(), "import type { Ctx } from \"@snapfire/fsr/host\";\n\nexport async function load({ cookies }: Ctx<\"/\">) {\n  const theme = cookies.get(\"theme\")?.value ?? null;\n  return { theme };\n}\n");
    let page = tree.text("app/routes/page.vue").unwrap();
    assert!(page.contains("defineProps<{ theme: any }>();") && page.contains("const logins = useCookie<number>('logins')") && !page.contains("useCookie<string>"), "{page}");
    let notes: Vec<String> = report.notes.iter().map(ToString::to_string).collect();
    assert!(notes.iter().any(|note| note.starts_with("app/routes/page.vue: its loader reads the cookie `theme` as text")), "{notes:#?}");
    assert!(notes.iter().any(|note| note.contains("`useCookie` is Nuxt's") && note.contains("cookies.get(name)?.value")), "the cookie the page writes keeps its note: {notes:#?}");
  }

  #[test]
  fn an_application_that_is_one_file_is_one_page() {
    let (tree, _) = migrated(&[("app.vue", "<template>\n  <h1>Hello</h1>\n</template>\n")]);
    assert_eq!(tree.paths().collect::<Vec<_>>(), ["app/routes/page.vue"]);
  }

  #[test]
  fn what_nuxt_imports_without_being_asked_is_written_out() {
    let page = "<script setup lang=\"ts\">\nconst count = ref(0)\nconst double = computed(() => count.value * 2)\nconst label = useLabel()\n</script>\n\n<template>\n  <TheQuote :id=\"1\" />\n  <base-button />\n  <NuxtLink to=\"/about\">About</NuxtLink>\n  <NuxtLink :to=\"{ path: '/x' }\" class=\"x\">X</NuxtLink>\n</template>\n";
    let (tree, _) = migrated(&[
      ("pages/index.vue", page),
      ("components/TheQuote.vue", "<template>\n  <p>quote</p>\n</template>\n"),
      ("components/base/Button.vue", "<template>\n  <button />\n</template>\n"),
      ("composables/useLabel.ts", "export function useLabel() {\n  return useState('label', () => 'x')\n}\n"),
    ]);
    let page = tree.text("app/routes/page.vue").unwrap();
    for line in ["import { ref, computed } from \"vue\";", "import { useLabel } from \"@src/composables/useLabel\";", "import TheQuote from \"@src/components/TheQuote.vue\";", "import BaseButton from \"@src/components/base/Button.vue\";", "import { Link } from \"@snapfire/fsr/client/vue\";"] {
      assert!(page.contains(line), "no `{line}` in {page}");
    }
    assert!(page.contains("<Link href=\"/about\">About</Link>") && page.contains("<Link :href=\"{ path: '/x' }\" class=\"x\">X</Link>"), "{page}");
  }

  #[test]
  fn a_fetch_of_a_fixed_address_moves_into_the_loader() {
    let page = "<script setup>\nconst { data: quote } = await useFetch('https://quotes.example.com/1')\n</script>\n\n<template>\n  <pre>{{ quote }}</pre>\n</template>\n";
    let (tree, report) = migrated(&[("pages/quote.vue", page)]);
    assert_eq!(tree.text("app/routes/quote/page.loader.ts").unwrap(), "export async function load() {\n  const response0 = await fetch(\"https://quotes.example.com/1\");\n  const quote = await response0.json();\n  return { quote };\n}\n");
    assert_eq!(tree.text("app/routes/quote/page.vue").unwrap(), "<script setup>\ndefineProps([\"quote\"]);\n</script>\n\n<template>\n  <pre>{{ quote }}</pre>\n</template>\n");
    assert!(report.notes.is_empty(), "{:?}", report.notes);
  }

  /// DEFECTS 1.428.
  #[test]
  fn the_props_a_moved_fetch_adds_are_typed_only_in_a_typescript_script() {
    let page = |open: &str| format!("{open}\nconst {{ data: quote }} = await useFetch('https://quotes.example.com/1')\n</script>\n\n<template>\n  <pre>{{{{ quote }}}}</pre>\n</template>\n");
    let (plain, typed) = (page("<script setup>"), page("<script setup lang=\"ts\">"));
    let (tree, _) = migrated(&[("pages/plain.vue", plain.as_str()), ("pages/typed.vue", typed.as_str())]);
    assert!(tree.text("app/routes/plain/page.vue").unwrap().starts_with("<script setup>\ndefineProps([\"quote\"]);\n</script>"));
    assert!(tree.text("app/routes/typed/page.vue").unwrap().starts_with("<script setup lang=\"ts\">\ndefineProps<{ quote: any }>();\n</script>"));
  }

  /// REQUESTS 11.144.
  #[test]
  fn a_lazy_fetch_moves_into_the_loader_unawaited_and_its_pending_branch_is_the_fallback() {
    let page = "<script setup>\nconst { data: posts, pending } = useLazyFetch('https://api.example.com/posts')\n</script>\n\n<template>\n  <div>\n    <p v-if=\"pending\">Loading</p>\n    <ul v-else>\n      <li v-for=\"post in posts\" :key=\"post.id\">{{ post.title }}</li>\n    </ul>\n  </div>\n</template>\n";
    let (tree, report) = migrated(&[("pages/posts.vue", page)]);
    assert_eq!(tree.text("app/routes/posts/page.loader.ts").unwrap(), "async function read(address: string) {\n  const response = await fetch(address);\n  return await response.json();\n}\n\nexport async function load() {\n  const posts = read(\"https://api.example.com/posts\");\n  return { posts };\n}\n");
    assert_eq!(
      tree.text("app/routes/posts/page.vue").unwrap(),
      "<script setup>\ndefineProps([\"posts\"]);\n</script>\n\n<template>\n  <div>\n    <Suspense>\n      <ul>\n      <li v-for=\"post in posts\" :key=\"post.id\">{{ post.title }}</li>\n    </ul>\n      <template #fallback>\n        <p>Loading</p>\n      </template>\n    </Suspense>\n  </div>\n</template>\n"
    );
    assert!(report.notes.is_empty(), "{:?}", report.notes);
  }

  /// REQUESTS 11.144.
  #[test]
  fn what_a_fetch_hands_over_beside_its_data_is_what_a_fetch_that_has_answered_holds() {
    let page = "<script setup>\nconst { data: quote, pending, error } = await useFetch('https://quotes.example.com/1')\n</script>\n\n<template>\n  <p v-if=\"error\">failed</p>\n  <pre :class=\"{ dim: pending }\">{{ quote }}</pre>\n</template>\n";
    let (tree, _) = migrated(&[("pages/quote.vue", page)]);
    assert_eq!(tree.text("app/routes/quote/page.vue").unwrap(), "<script setup>\nconst pending = false;\nconst error = null;\ndefineProps([\"quote\"]);\n</script>\n\n<template>\n  <p v-if=\"error\">failed</p>\n  <pre :class=\"{ dim: pending }\">{{ quote }}</pre>\n</template>\n");
    assert!(tree.text("app/routes/quote/page.loader.ts").unwrap().contains("const quote = await response0.json();"));
  }

  #[test]
  fn what_has_no_counterpart_is_left_with_a_note() {
    let page = "<script setup>\ndefinePageMeta({ middleware: 'auth' })\nconst props = defineProps({ id: Number })\nconst { data, pending } = await useFetch(() => `/api/quotes/${props.id}`)\nconst counter = useState('counter', () => 0)\nconst route = useRoute()\n</script>\n\n<template>\n  <p>{{ data }}</p>\n</template>\n";
    let (tree, report) = migrated(&[
      ("pages/index.vue", page),
      ("pages/static-[id].vue", "<template>\n  <p>x</p>\n</template>\n"),
      ("server/api/hello.ts", "export default defineEventHandler(() => ({ ok: true }))\n"),
      ("middleware/auth.ts", "export default defineNuxtRouteMiddleware(() => {})\n"),
      ("plugins/thing.ts", "export default defineNuxtPlugin(() => {})\n"),
    ]);
    assert!(tree.contains("app/routes/api/hello/route.ts"));
    assert!(!tree.contains("app/routes/page.loader.ts"), "a fetch a prop drives stays where it is");
    let notes: Vec<String> = report.notes.iter().map(ToString::to_string).collect();
    for expected in [
      "app/routes/page.vue:2: `definePageMeta` sets `middleware`",
      "app/routes/page.vue:4: `useFetch` is Nuxt's",
      "app/routes/page.vue:5: `useState` is Nuxt's",
      "app/routes/page.vue:6: `useRoute` is Nuxt's",
      "pages/static-[id].vue: `static-[id]` mixes text with a parameter",
      "server/api/hello.ts: a server route",
      "app/routes/api/hello/route.ts:1: `defineEventHandler` is Nuxt's",
      "middleware/auth.ts: a middleware",
      "plugins/thing.ts: a Nuxt plugin or module",
    ] {
      assert!(notes.iter().any(|note| note.starts_with(expected)), "no note starting `{expected}` among {notes:#?}");
    }
  }
  /// REQUESTS 11.144.
  #[test]
  fn a_parent_page_is_written_in_the_group_of_each_layout_its_nested_pages_name() {
    let (tree, report) = migrated(&[
      ("layouts/default.vue", "<template>\n  <div class=\"default\"><slot /></div>\n</template>\n"),
      ("layouts/wide.vue", "<template>\n  <div class=\"wide\"><slot /></div>\n</template>\n"),
      ("pages/parent.vue", "<template>\n  <h1>Parent</h1>\n  <NuxtPage />\n</template>\n"),
      ("pages/parent/index.vue", "<template>\n  <p>child</p>\n</template>\n"),
      ("pages/parent/special.vue", "<script setup>\ndefinePageMeta({ layout: 'wide' })\n</script>\n\n<template>\n  <p>special</p>\n</template>\n"),
      ("nuxt.config.ts", "export default defineNuxtConfig({})\n"),
    ]);
    let mut paths: Vec<&str> = tree.paths().collect();
    paths.sort();
    assert_eq!(paths, ["app/routes/(default)/layout.vue", "app/routes/(default)/parent/layout.vue", "app/routes/(default)/parent/page.vue", "app/routes/(wide)/layout.vue", "app/routes/(wide)/parent/layout.vue", "app/routes/(wide)/parent/special/page.vue"]);
    assert_eq!(tree.text("app/routes/(wide)/parent/layout.vue"), tree.text("app/routes/(default)/parent/layout.vue"));
    assert!(tree.text("app/routes/(wide)/parent/layout.vue").unwrap().contains("<slot />"));
    let notes: Vec<String> = report.notes.iter().map(ToString::to_string).collect();
    assert!(notes.iter().any(|note| note.starts_with("pages/parent.vue: a page nested under this one names the layout `wide`, where this one does not.")), "{notes:#?}");
  }

}
