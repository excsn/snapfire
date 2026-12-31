//! Reads a Vue single-file component the plugin described and lowers it to a
//! render tree, the way `component` reads a `.tsx` module. The `<script
//! setup>` block is TypeScript and goes through the body lowerer: `ref` and
//! `computed` bind the way `useState` and a `const` do, `defineProps` is
//! `$props` and a function is a handler body an `@event` can name. The
//! template is Vue's own parse tree, its expressions parsed one at a time in
//! the file's coordinates. An `@event` lowers as a handler a server island
//! steps or leaves its reason on the element. Anything else outside that is
//! residue and the component stays foreign.

use std::collections::HashMap;
use std::rc::Rc;

/// What a top-level `await` in `<script setup>` is told: the IR has no await in a render and the route's loader runs before it.
const SETUP_AWAIT: &str = "a top-level `await` in `<script setup>`; what it awaits belongs in the route's loader, `page.loader.ts`, which runs before the page renders";

use serde::Deserialize;
use snapfire_compiler_wire::Described;
use snapfire_fsr_ir::ast::{Builtin, CompareOp, Component, Entry, Expr, Handler, Lit, LogicOp, ScopedStyle, Stmt, Tmpl};
use snapfire_fsr_ir::render::{CONTEXT_PREFIX, HANDLER_ATTR, RAW_ATTR, SLOT_CONTENT_PREFIX, SLOT_OUT_PREFIX, SLOT_PROPS, UNLOWERED_ATTR};
use snapfire_fsr_ir::Owner;
use oxc_span::GetSpan;
use oxc_ast::ast as js;

use crate::assets::AssetResolver;
use crate::component::{action_alias_of, arrow_body, bind_object, bind_pattern, block_to_expr, generated_action_of, holds_act, reach_under, FunctionBody, HandlerWalk, HeadRow};
use crate::lowerer::refs::unwrapped;
use crate::placements::{self, At, Attr, Placer, Value};
use crate::{Lowered, Lowerer, Residue};

/// The client's Vue adapter, where `useStore` and `useLocale` come from.
pub const VUE_CLIENT: &str = "@snapfire/fsr/client/vue";

/// The template tree as the plugin's `describeNode` writes it.
#[derive(Debug, Deserialize)]
#[non_exhaustive]
pub struct Template {
  #[serde(default)]
  pub children: Vec<Node>,
}

#[derive(Debug, Clone, Deserialize)]
#[non_exhaustive]
pub struct Node {
  pub node: String,
  #[serde(default)]
  pub tag: String,
  /// Vue's `ElementTypes`: element 0, component 1, slot 2, template 3.
  #[serde(default)]
  pub kind: u8,
  #[serde(default)]
  pub props: Vec<Prop>,
  #[serde(default)]
  pub children: Vec<Node>,
  #[serde(default)]
  pub content: String,
  /// Vue's `NodeTypes` number of a node the plugin passed through unread.
  #[serde(default, rename = "type")]
  pub other: u32,
  #[serde(default)]
  pub line: usize,
  #[serde(default)]
  pub column: usize,
}

#[derive(Debug, Clone, Deserialize)]
#[non_exhaustive]
pub struct Prop {
  pub prop: String,
  pub name: String,
  #[serde(default)]
  pub value: Option<String>,
  #[serde(default)]
  pub arg: Option<String>,
  #[serde(default, rename = "argStatic")]
  pub arg_static: bool,
  #[serde(default)]
  pub exp: Option<String>,
  #[serde(default)]
  pub modifiers: Vec<String>,
  #[serde(default)]
  pub line: usize,
  #[serde(default)]
  pub column: usize,
  /// Where a directive's expression starts, for a residue inside it.
  #[serde(default, rename = "expLine")]
  pub exp_line: usize,
  #[serde(default, rename = "expColumn")]
  pub exp_column: usize,
}

impl Prop {
  fn is_directive(&self, name: &str) -> bool {
    self.prop == "directive" && self.name == name
  }

  fn binds(&self, arg: &str) -> bool {
    self.is_directive("bind") && self.arg_static && self.arg.as_deref() == Some(arg)
  }
}

/// `@vue/shared`'s `isBooleanAttr`, which decides how a bound value prints.
const BOOLEAN: &[&str] = &["itemscope", "allowfullscreen", "formnovalidate", "ismap", "nomodule", "novalidate", "readonly", "async", "autofocus", "autoplay", "controls", "default", "defer", "disabled", "hidden", "inert", "loop", "open", "required", "reversed", "scoped", "seamless", "checked", "muted", "multiple", "selected"];

/// Calls at the top of `<script setup>` that are the browser's alone.
const BROWSER_CALLS: &[&str] = &["onMounted", "onBeforeMount", "onUnmounted", "onBeforeUnmount", "onUpdated", "onBeforeUpdate", "onActivated", "onDeactivated", "onErrorCaptured", "onRenderTracked", "onRenderTriggered", "onServerPrefetch", "watch", "watchEffect", "watchPostEffect", "watchSyncEffect", "nextTick", "defineEmits", "defineExpose", "defineOptions", "defineSlots", "defineProps"];

/// An element placed among its siblings or a branch that joins the `v-if`
/// before it.
enum Placed {
  Node(Tmpl),
  Else { cond: Option<Expr>, body: Tmpl },
}

/// A Vue child the template placed: the import's local name, where it was placed and the attributes it was given, by their prop spelling and as written.
pub(crate) struct ChildRef {
  pub(crate) local: String,
  pub(crate) attrs: Vec<String>,
  pub(crate) written: Vec<String>,
  pub(crate) line: usize,
  pub(crate) column: usize,
}

/// Where the declaration of a described component's props lives under `generated/`, which the editor tsconfig reaches through `rootDirs` and a second `paths` target: `src/ui/Card.vue` is `generated/vue/src/ui/Card.d.vue.ts`, the name TypeScript's `allowArbitraryExtensions` reads for an import of `Card.vue`.
pub const PROPS_DECLARATION_DIR: &str = "generated/vue";

/// The path, relative to the app, of the declaration [`props_declaration`] writes for `file`.
pub fn props_declaration_path(file: &str) -> String {
  let stem = file.strip_suffix(".vue").unwrap_or(file);
  format!("{PROPS_DECLARATION_DIR}/{stem}.d.vue.ts")
}

/// A declaration module typing a described component as a function of the props its `<script setup lang="ts">` declares, so a TSX placement of it is checked. The props are `defineProps<T>()`'s `T`, with each key `withDefaults` gives a default made optional, plus the `children` a placement may pass. The script's interfaces, type aliases and type-only imports are copied beside it, since `T` may name them. `None` for a script that is not TypeScript or declares its props any other way, which leaves the component to the catch-all `*.vue` declaration.
pub fn props_declaration(file: &str, described: &Described) -> Option<String> {
  let script = described.script.as_ref()?;
  if script.lang != snapfire_compiler_wire::Lang::Ts {
    return None;
  }
  let arena = oxc_allocator::Allocator::default();
  let parsed = crate::parse_with(&arena, file, &script.content, false).ok()?;
  let text = |span: oxc_span::Span| script.content[parsed.range(span)].to_owned();
  let mut kept: Vec<String> = Vec::new();
  let mut props: Option<String> = None;
  for item in &parsed.module().body {
    match item {
      js::Statement::ImportDeclaration(import) => {
        let specifiers = import.specifiers.as_ref().map(|s| s.as_slice()).unwrap_or_default();
        let type_only = import.import_kind.is_type() || (!specifiers.is_empty() && specifiers.iter().all(|s| matches!(s, js::ImportDeclarationSpecifier::ImportSpecifier(named) if named.import_kind.is_type())));
        if type_only {
          kept.push(text(import.span));
        }
      }
      js::Statement::TSInterfaceDeclaration(decl) => kept.push(text(decl.span)),
      js::Statement::TSTypeAliasDeclaration(decl) => kept.push(text(decl.span)),
      js::Statement::ExportDeclaration(export) if matches!(export.declaration, js::Declaration::TSInterfaceDeclaration(_) | js::Declaration::TSTypeAliasDeclaration(_)) => kept.push(text(export.span)),
      js::Statement::VariableDeclaration(var) => {
        for decl in &var.declarations {
          if let Some(found) = decl.init.as_ref().and_then(|init| declared_props(init, &text)) {
            props = Some(found);
          }
        }
      }
      js::Statement::ExpressionStatement(stmt) => {
        if let Some(found) = declared_props(&stmt.expression, &text) {
          props = Some(found);
        }
      }
      _ => {}
    }
  }
  let props = props?;
  let mut out = String::new();
  for declaration in kept {
    out.push_str(&declaration);
    out.push('\n');
  }
  out.push_str(&format!("declare const component: (props: {props} & {{ children?: unknown }}) => any;\nexport default component;\n"));
  Some(out)
}

/// The props type of `defineProps<T>()` or of `withDefaults(defineProps<T>(), { ... })` with each defaulted key optional.
const FRAGMENT_OPEN: &str = "<!--[-->";
const TELEPORT_OPEN: &str = "<!--teleport start-->";
const TELEPORT_CLOSE: &str = "<!--teleport end-->";
const TELEPORT_ANCHOR_OPEN: &str = "<!--teleport start anchor-->";
const TELEPORT_ANCHOR: &str = "<!--teleport anchor-->";
/// The `Tmpl::Let` a `<TransitionGroup>` holds its children under, whose lists Vue writes without anchors.
const GROUP: &str = "$transition-group";
const FRAGMENT_CLOSE: &str = "<!--]-->";
/// Where a `v-if` chain rendered no branch.
const EMPTY: &str = "<!---->";

/// A component's tree with Vue's hydration anchors placed where
/// `@vue/server-renderer` writes them: fragment anchors around a root of more
/// than one node, at least one of them not text; around each `v-for` list and
/// each item or branch that is not exactly one element; around slot content.
/// `<!---->` stands where a `v-if` chain renders no branch.
/// Puts the outlet for `name` in the element of `tree` whose id is written as `name`, when there is one: a `<Teleport>` into the component's own markup, which Vue hydrates from the run written inside it. Answers whether it found one.
fn own_outlet(tree: &mut Tmpl, name: &str) -> bool {
  match tree {
    Tmpl::Element { attrs, children, .. } => {
      if attrs.iter().any(|a| matches!(a, Entry::Field(n, Expr::Lit(Lit::Str(id))) if n == "id" && id == name)) {
        children.push(Tmpl::Outlet { name: name.to_owned(), hydrated: true });
        return true;
      }
      children.iter_mut().any(|c| own_outlet(c, name))
    }
    Tmpl::Fragment(children) => children.iter_mut().any(|c| own_outlet(c, name)),
    Tmpl::If { then, r#else, .. } => own_outlet(then, name) || r#else.as_deref_mut().is_some_and(|e| own_outlet(e, name)),
    Tmpl::For { body, .. } => own_outlet(body, name),
    Tmpl::Let { then, .. } => own_outlet(then, name),
    _ => false,
  }
}

fn anchored(render: Tmpl) -> Tmpl {
  let root = root_fragment(&render);
  let placed = anchors(render);
  match root {
    true => fragment(placed),
    false => placed,
  }
}

fn fragment(inner: Tmpl) -> Tmpl {
  Tmpl::Fragment(vec![Tmpl::Marker(FRAGMENT_OPEN.to_owned()), inner, Tmpl::Marker(FRAGMENT_CLOSE.to_owned())])
}

fn root_fragment(render: &Tmpl) -> bool {
  match render {
    Tmpl::Fragment(children) => children.len() > 1 && children.iter().any(|c| !matches!(c, Tmpl::Text(_) | Tmpl::Expr(_))),
    Tmpl::Let { name, then, .. } if name.starts_with(CONTEXT_PREFIX) => root_fragment(then),
    _ => false,
  }
}

/// Whether Vue wraps a branch or a list item in fragment anchors: anything but exactly one element.
fn wraps(tmpl: &Tmpl) -> bool {
  match tmpl {
    Tmpl::Let { name, .. } if name.starts_with(SLOT_OUT_PREFIX) => false,
    Tmpl::Let { name, then, .. } if name.starts_with(CONTEXT_PREFIX) => wraps(then),
    other => !matches!(other, Tmpl::Element { .. } | Tmpl::Baked { .. } | Tmpl::For { .. } | Tmpl::If { .. } | Tmpl::Component { .. } | Tmpl::Island { .. } | Tmpl::Slot(_)),
  }
}

fn branch(tmpl: Tmpl) -> Tmpl {
  let wrapped = wraps(&tmpl);
  let placed = anchors(tmpl);
  match wrapped {
    true => fragment(placed),
    false => placed,
  }
}

fn anchors(tmpl: Tmpl) -> Tmpl {
  let walk = |children: Vec<Tmpl>| children.into_iter().map(anchors).collect::<Vec<_>>();
  match tmpl {
    Tmpl::If { cond, then, r#else } => Tmpl::If {
      cond,
      then: Box::new(branch(*then)),
      r#else: Some(Box::new(match r#else {
        Some(other) => branch(*other),
        None => Tmpl::Marker(EMPTY.to_owned()),
      })),
    },
    Tmpl::For { over, params, body } => fragment(Tmpl::For { over, params, body: Box::new(branch(*body)) }),
    Tmpl::Slot(name) => fragment(Tmpl::Slot(name)),
    Tmpl::Let { name, expr, then } if name.starts_with(SLOT_OUT_PREFIX) => fragment(Tmpl::Let { name, expr, then: Box::new(anchors(*then)) }),
    Tmpl::Let { name, expr, then } if name == GROUP => {
      let children = match *then {
        Tmpl::Fragment(children) => children,
        other => vec![other],
      };
      let children = children
        .into_iter()
        .map(|child| match child {
          Tmpl::For { over, params, body } => Tmpl::For { over, params, body: Box::new(branch(*body)) },
          other => anchors(other),
        })
        .collect();
      Tmpl::Let { name, expr, then: Box::new(Tmpl::Fragment(children)) }
    }
    Tmpl::Let { name, expr, then } => Tmpl::Let { name, expr, then: Box::new(anchors(*then)) },
    Tmpl::Element { tag, attrs, children } => Tmpl::Element { tag, attrs, children: walk(children) },
    Tmpl::Fragment(children) => Tmpl::Fragment(walk(children)),
    Tmpl::Component { module, props, children, id, keyed } => Tmpl::Component { module, props, children: walk(children), id, keyed },
    Tmpl::Island { module, props, children, when, mode, id, define } => Tmpl::Island { module, props, children: walk(children), when, mode, id, define },
    Tmpl::Baked { open, tag, children } => Tmpl::Baked { open, tag, children: walk(children) },
    Tmpl::Place { target, children } => Tmpl::Place { target, children: walk(children) },
    other => other,
  }
}

fn declared_props(expr: &js::Expression, text: &dyn Fn(oxc_span::Span) -> String) -> Option<String> {
  let js::Expression::CallExpression(call) = unwrap_types(expr) else { return None };
  let callee = &call.callee;
  let js::Expression::Identifier(name) = callee else { return None };
  match name.name.as_str() {
    "defineProps" => {
      let given = call.type_arguments.as_ref()?.params.first()?;
      Some(format!("({})", text(given.span())))
    }
    "withDefaults" => {
      let declared = declared_props(crate::syntax::arg_expr(call.arguments.first()?), text)?;
      let js::Expression::ObjectExpression(defaults) = unwrap_types(crate::syntax::arg_expr(call.arguments.get(1)?)) else { return Some(declared) };
      let mut keys = Vec::new();
      for prop in &defaults.properties {
        let Some(prop) = crate::syntax::entry_prop(prop) else { return None };
        let key = match prop {
          crate::syntax::Prop::KeyValue(kv) if !kv.key.is_computed() => &kv.key,
          crate::syntax::Prop::Method(m) if !m.key.is_computed() => &m.key,
          crate::syntax::Prop::Shorthand(id) => {
            keys.push(serde_json::to_string(id.name.as_str()).expect("a string serializes"));
            continue;
          }
          _ => return None,
        };
        match key {
          js::PropertyKey::StaticIdentifier(id) => keys.push(serde_json::to_string(id.name.as_str()).expect("a string serializes")),
          js::PropertyKey::StaticStringLiteral(s) | js::PropertyKey::StringLiteral(s) => keys.push(serde_json::to_string(&crate::lossy(s.value)).expect("a string serializes")),
          _ => return None,
        }
      }
      if keys.is_empty() {
        return Some(declared);
      }
      let keys = keys.join(" | ");
      Some(format!("(Omit<{declared}, {keys}> & Partial<Pick<{declared}, {keys}>>)"))
    }
    _ => None,
  }
}

/// The props a `<script setup>` declares through `defineModel`: its name, `modelValue` when it names none.
pub(crate) fn model_props(parsed: &crate::Parsed) -> Vec<String> {
  let mut out = Vec::new();
  for item in &parsed.module().body {
    let js::Statement::VariableDeclaration(var) = item else { continue };
    for decl in &var.declarations {
      let Some(js::Expression::CallExpression(call)) = decl.init.as_ref().map(unwrap_types) else { continue };
      let callee = &call.callee;
      if !matches!(callee, js::Expression::Identifier(id) if id.name.as_str() == "defineModel") {
        continue;
      }
      out.push(match call.arguments.first().map(|a| unwrap_types(crate::syntax::arg_expr(a))) {
        Some(js::Expression::StringLiteral(s)) => crate::lossy(s.value),
        _ => "modelValue".to_owned(),
      });
    }
  }
  out
}

/// A property key's name when it is written out.
/// An entry of `computed` or `methods`: a method or a value written after its key.
enum OptionValue<'p> {
  Method(&'p js::Function<'p>),
  Expr(&'p js::Expression<'p>),
}

/// The names a function body reads, for the order computed values are lowered in.
fn names_read(body: &FunctionBody<'_>) -> Vec<String> {
  use crate::syntax::Walk;
  struct Names(Vec<String>);
  impl<'a> oxc_ast_visit::Visit<'a> for Names {
    fn visit_identifier_reference(&mut self, id: &js::IdentifierReference<'a>) {
      self.0.push(id.name.to_string());
    }
  }
  let mut names = Names(Vec::new());
  match body {
    FunctionBody::Expr(e) => e.walk(&mut names),
    FunctionBody::Block(stmts) => stmts.iter().for_each(|stmt| stmt.walk(&mut names)),
  }
  names.0
}

/// What a component's render has at its root, which decides where attributes it does not declare as props fall through to.
#[derive(Clone, Copy)]
pub(crate) enum RootKind {
  Element,
  Several,
  Component,
}

pub(crate) fn root_kind(render: &Tmpl) -> RootKind {
  match render {
    Tmpl::Let { then, .. } => root_kind(then),
    Tmpl::Fragment(children) if matches!(children.first(), Some(Tmpl::Marker(open)) if open == FRAGMENT_OPEN) => RootKind::Several,
    Tmpl::Component { .. } | Tmpl::Island { .. } | Tmpl::Slot(_) => RootKind::Component,
    Tmpl::If { then, r#else, .. } => match (root_kind(then), r#else.as_deref().map(root_kind)) {
      (RootKind::Element, None | Some(RootKind::Element)) => RootKind::Element,
      (RootKind::Several, _) | (_, Some(RootKind::Several)) => RootKind::Several,
      _ => RootKind::Component,
    },
    _ => RootKind::Element,
  }
}

/// Whether a component lets attributes it does not declare fall through onto its root: not when its options or `defineOptions` say `inheritAttrs: false`.
pub(crate) fn inherits_attrs(parsed: &crate::Parsed) -> bool {
  use crate::syntax::Walk;
  struct Finds(bool);
  impl<'a> oxc_ast_visit::Visit<'a> for Finds {
    fn visit_object_property(&mut self, kv: &js::ObjectProperty<'a>) {
      if prop_name_of_key(&kv.key).as_deref() == Some("inheritAttrs") && matches!(&kv.value, js::Expression::BooleanLiteral(b) if !b.value) {
        self.0 = true;
      }
      oxc_ast_visit::walk::walk_object_property(self, kv);
    }
  }
  let mut finds = Finds(false);
  parsed.module().walk(&mut finds);
  !finds.0
}

/// What a placement gives a child for an attribute with no value until [`fall_through`] knows whether the child declares it: `true` for a prop it does and `""`, as Vue passes it, for one it does not.
const UNVALUED: Expr = Expr::Folded(snapfire_fsr_core::Value::Bool(true));

fn unvalued(value: &Expr) -> bool {
  matches!(value, Expr::Folded(snapfire_fsr_core::Value::Bool(true)))
}

/// Moves each attribute a placement gives a child that the child does not declare into the placement's `$attrs` object under the name it was written with. It drops one where the child does not inherit attributes, named by an empty written name.
pub(crate) fn fall_through(tmpl: &mut Tmpl, strays: &HashMap<String, Vec<(String, String)>>) {
  match tmpl {
    Tmpl::Component { module, props, children, .. } => {
      if let Some(names) = strays.get(module.as_str()) {
        let mut attrs = Vec::new();
        props.retain(|entry| match entry {
          Entry::Field(name, value) => match names.iter().find(|(prop, _)| prop == name) {
            Some((_, written)) => {
              if !written.is_empty() {
                attrs.push(Entry::Field(written.clone(), if unvalued(value) { Expr::lit_str("") } else { value.clone() }));
              }
              false
            }
            None => true,
          },
          _ => true,
        });
        if !attrs.is_empty() {
          props.push(Entry::Field(snapfire_fsr_ir::render::FALLTHROUGH_PROP.to_owned(), Expr::Object(attrs)));
        }
      }
      for entry in props.iter_mut() {
        if let Entry::Field(_, value) = entry {
          if unvalued(value) {
            *value = Expr::Lit(Lit::Bool(true));
          }
        }
      }
      children.iter_mut().for_each(|child| fall_through(child, strays));
    }
    Tmpl::Element { children, .. } | Tmpl::Fragment(children) | Tmpl::Baked { children, .. } | Tmpl::Island { children, .. } => children.iter_mut().for_each(|child| fall_through(child, strays)),
    Tmpl::If { then, r#else, .. } => {
      fall_through(then, strays);
      if let Some(other) = r#else {
        fall_through(other, strays);
      }
    }
    Tmpl::For { body, .. } => fall_through(body, strays),
    Tmpl::Let { then, .. } => fall_through(then, strays),
    _ => {}
  }
}

/// The names an options object's `props` declares, as a list or as an object's keys, `defineComponent`'s included.
pub(crate) fn option_props(parsed: &crate::Parsed) -> Vec<String> {
  let mut names = Vec::new();
  for item in &parsed.module().body {
    let js::Statement::ExportDefaultDeclaration(e) = item else { continue };
    let Some(value) = e.declaration.as_expression() else { continue };
    let object = match unwrap_types(value) {
      js::Expression::ObjectExpression(object) => object,
      js::Expression::CallExpression(call) => match call.arguments.first().map(|a| unwrap_types(crate::syntax::arg_expr(a))) {
        Some(js::Expression::ObjectExpression(object)) => object,
        _ => continue,
      },
      _ => continue,
    };
    for prop in &object.properties {
      let Some(prop) = crate::syntax::entry_prop(prop) else { continue };
      let crate::syntax::Prop::KeyValue(kv) = prop else { continue };
      if prop_name_of_key(&kv.key).as_deref() != Some("props") {
        continue;
      }
      match unwrap_types(&kv.value) {
        js::Expression::ArrayExpression(list) => names.extend(list.elements.iter().filter_map(|item| item.as_expression()).filter_map(|item| match unwrap_types(item) {
          js::Expression::StringLiteral(name) => Some(crate::lossy(name.value)),
          _ => None,
        })),
        js::Expression::ObjectExpression(declared) => names.extend(declared.properties.iter().filter_map(|p| match p {
          object_entry @ (js::ObjectPropertyKind::ObjectProperty(_) | js::ObjectPropertyKind::MethodProperty(_)) => match crate::syntax::entry_prop(object_entry).expect("an entry other than a spread") {
            crate::syntax::Prop::KeyValue(kv) => prop_name_of_key(&kv.key),
            crate::syntax::Prop::Shorthand(id) => Some(id.name.to_string()),
            _ => None,
          },
          _ => None,
        })),
        _ => {}
      }
    }
  }
  names
}

/// Rewrites each `this.name` in an options object's own functions to the name, which the lowering binds to the prop, the `data` entry, the computed value or the method it reads. A `this` inside a nested `function` is that function's and is left alone.
pub(crate) fn name_this<'a>(arena: &'a oxc_allocator::Allocator, module: &mut js::Program<'a>) {
  use crate::syntax::WalkMut;
  struct NameThis<'a> {
    depth: usize,
    build: crate::syntax::Build<'a>,
  }
  impl<'a> oxc_ast_visit::VisitMut<'a> for NameThis<'a> {
    fn visit_function(&mut self, f: &mut js::Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
      self.depth += 1;
      if self.depth == 1 {
        oxc_ast_visit::walk_mut::walk_function(self, f, flags);
      }
      self.depth -= 1;
    }
    fn visit_expression(&mut self, expr: &mut js::Expression<'a>) {
      if self.depth == 1 {
        if let Some(member) = (expr).as_member_expression() {
          if let (js::Expression::ThisExpression(_), crate::syntax::MemberProp::Ident(prop)) = (member.object(), crate::syntax::prop(member)) {
            *expr = self.build.ident(prop.name.as_str(), member.span());
            return;
          }
        }
      }
      oxc_ast_visit::walk_mut::walk_expression(self, expr);
    }
  }
  module.walk_mut(&mut NameThis { depth: 0, build: crate::syntax::Build::new(arena) });
}

fn prop_name_of_key(key: &js::PropertyKey) -> Option<String> {
  match key {
    js::PropertyKey::StaticIdentifier(i) => Some(i.name.to_string()),
    js::PropertyKey::StaticStringLiteral(s) | js::PropertyKey::StringLiteral(s) => Some(crate::lossy(s.value)),
    _ => None,
  }
}

/// `child-card` as `ChildCard`, the binding a kebab-case tag resolves to.
fn pascal(tag: &str) -> String {
  tag.split('-').map(|part| {
    let mut chars = part.chars();
    match chars.next() {
      Some(first) => first.to_uppercase().chain(chars).collect::<String>(),
      None => String::new(),
    }
  }).collect()
}

/// `item-count` as `itemCount`, the prop a kebab-case attribute names.
fn camel(name: &str) -> String {
  let mut out = String::with_capacity(name.len());
  let mut upper = false;
  for c in name.chars() {
    if c == '-' {
      upper = true;
    } else if upper {
      out.extend(c.to_uppercase());
      upper = false;
    } else {
      out.push(c);
    }
  }
  out
}

pub(crate) struct VueLowerer<'a, 'p> {
  pub(crate) lowerer: Lowerer<'p>,
  described: &'a Described,
  /// The slots the plan fills when the component is a layout, `None` for any other component. A layout's default `<slot />` is its child segment and a `<slot name>` of one of these is that segment.
  pub(crate) plan_slots: Option<Vec<String>>,
  lets: Vec<Stmt>,
  state: Vec<String>,
  /// The `useStore` bindings among `state`, with the key each reads.
  stores: Vec<(String, String)>,
  /// How the template reads each name the script bound: a `ref` unwrapped,
  /// a store holder through `.value`.
  template_scope: Vec<(String, Expr)>,
  /// The refs a handler on a child component writes, which the child may call while it sets up: they are held in cells.
  component_writes: Vec<String>,
  /// The names `defineEmits` is bound to.
  emits: Vec<String>,
  /// The scope at the end of `<script setup>`, which a setup function's body reads.
  script_scope: Vec<(String, Expr)>,
  /// Setup functions by name, which a template handler names or calls.
  handler_fns: HashMap<String, (Vec<crate::Param<'p>>, FunctionBody<'p>)>,
  handlers: Vec<Handler>,
  /// The setup functions a handler is inside, outermost first.
  calling: Vec<String>,
  /// The Vue children the template placed, for the set to resolve and lower.
  pub(crate) child_refs: Vec<ChildRef>,
  /// The model of the `<select v-model>` the options being lowered sit in.
  select_model: Option<Expr>,
  /// What `provide` calls in `<script setup>` hand down, by context, in order.
  provides: Vec<(String, Expr)>,
  /// The names of the places this template's `<Teleport>`s write to, which may be elements of its own.
  teleport_targets: Vec<String>,
  assets: Rc<dyn AssetResolver>,
  /// The head rows the template asks for, a priority image's preload.
  pub(crate) heads: Vec<HeadRow>,
}

impl<'p> Placer<'p> for VueLowerer<'_, 'p> {
  fn lowerer(&mut self) -> &mut Lowerer<'p> {
    &mut self.lowerer
  }

  fn residue_at(&self, at: At, message: String) -> Residue {
    match at {
      At::Span(span) => self.lowerer.residue(span, message),
      At::Line(line, column) => self.at(line, column, message),
    }
  }

  fn assets(&self) -> Rc<dyn AssetResolver> {
    self.assets.clone()
  }

  fn head(&mut self, row: HeadRow) {
    if !self.heads.contains(&row) {
      self.heads.push(row);
    }
  }
}

impl<'a, 'p> VueLowerer<'a, 'p> {
  pub(crate) fn new(lowerer: Lowerer<'p>, described: &'a Described, assets: Rc<dyn AssetResolver>) -> Self {
    Self { lowerer, described, plan_slots: None, lets: Vec::new(), state: Vec::new(), stores: Vec::new(), template_scope: Vec::new(), script_scope: Vec::new(), handler_fns: HashMap::new(), handlers: Vec::new(), calling: Vec::new(), child_refs: Vec::new(), select_model: None, provides: Vec::new(), teleport_targets: Vec::new(), assets, heads: Vec::new(), component_writes: Vec::new(), emits: Vec::new() }
  }

  pub(crate) fn component(&mut self) -> Lowered<Component> {
    self.script()?;
    let render = anchored(self.template()?);
    Ok(Component { body: std::mem::take(&mut self.lets), render, state: std::mem::take(&mut self.state), stores: std::mem::take(&mut self.stores), handlers: std::mem::take(&mut self.handlers), owner: Owner::Vue, shadow: None, scope: self.described.scope.as_ref().map(|id| ScopedStyle { id: id.clone(), slotted: self.described.slotted }) })
  }

  fn at(&self, line: usize, column: usize, message: impl Into<String>) -> Residue {
    Residue { file: self.lowerer.parsed.file.clone(), line, column, message: message.into(), hint: None, via: Vec::new() }
  }

  fn at_with(&self, line: usize, column: usize, message: impl Into<String>, hint: impl Into<String>) -> Residue {
    Residue { hint: Some(hint.into()), ..self.at(line, column, message) }
  }

  /// Binds `name` for the rest of the script as `script` and for the template as `template`.
  fn bind(&mut self, name: String, script: Expr, template: Expr) {
    self.lowerer.scope.push((name.clone(), script));
    self.template_scope.push((name, template));
  }

  /// A ref's holder: `x.value` reads the binding.
  fn holder(name: &str) -> Expr {
    Expr::Object(vec![Entry::Field("value".to_owned(), Expr::Var(name.to_owned()))])
  }

  fn script(&mut self) -> Lowered<()> {
    let Some(script) = &self.described.script else { return Ok(()) };
    if let Some(template) = self.described.template.as_ref().and_then(|value| serde_json::from_value::<Template>(value.clone()).ok()) {
      self.component_writes = component_handler_writes(self.lowerer.parsed, &template.children);
    }
    if script.plain && !script.setup {
      return self.options();
    }
    if script.plain {
      let (line, column) = (script.line as usize, script.column as usize);
      return Err(match script.setup {
        true => self.at(line, column, "a `<script>` beside `<script setup>`; the build reads one block"),
        false => self.at_with(line, column, "a `<script>` without `setup`", "the build reads `<script setup>`, where the bindings are declarations rather than an options object"),
      });
    }
    let parsed = self.lowerer.parsed;
    for item in &parsed.module().body {
      match item {
        js::Statement::ImportDeclaration(_) => {}
        other if other.is_module_declaration() => return Err(self.lowerer.residue(other.span(), "an export in `<script setup>`")),
        stmt => self.setup_stmt(stmt)?,
      }
    }
    self.script_scope = self.lowerer.scope.clone();
    Ok(())
  }

  /// A plain `<script>` exporting an options object (or `defineComponent` of one): `props` read from `$props` with their defaults, `data()` as state, `computed` in the order they read each other and `methods` as the functions handlers and the template call. The browser alone runs the lifecycle hooks and `watch`.
  fn options(&mut self) -> Lowered<()> {
    let parsed = self.lowerer.parsed;
    let mut object: Option<&'p js::ObjectExpression<'p>> = None;
    for item in &parsed.module().body {
      match item {
        js::Statement::ImportDeclaration(_) => {}
        js::Statement::ExportDefaultDeclaration(e) if e.declaration.is_expression() => {
          object = Some(match unwrap_types(e.declaration.to_expression()) {
            js::Expression::ObjectExpression(object) => object,
            js::Expression::CallExpression(call) if matches!(self.callee(call), Some((name, Some(source))) if name == "defineComponent" && source == "vue") => match call.arguments.first().map(|a| unwrap_types(crate::syntax::arg_expr(a))) {
              Some(js::Expression::ObjectExpression(object)) => object,
              _ => return Err(self.lowerer.residue(call.span, "`defineComponent` of something other than an options object")),
            },
            other => return Err(self.lowerer.residue(other.span(), "a default export that is not an options object")),
          });
        }
        other if other.is_module_declaration() => return Err(self.lowerer.residue(other.span(), "an export beside the options object")),
        stmt => self.setup_stmt(stmt)?,
      }
    }
    let Some(object) = object else {
      let (line, column) = self.described.script.as_ref().map_or((1, 1), |s| (s.line as usize, s.column as usize));
      return Err(self.at(line, column, "a `<script>` without `setup` that exports no options object"));
    };
    let mut options: Vec<(String, crate::syntax::Prop<'p>)> = Vec::new();
    for prop in &object.properties {
      let Some(prop) = crate::syntax::entry_prop(prop) else { return Err(self.lowerer.residue(object.span, "a spread in the options object")) };
      let prop = prop;
      let key = match prop {
        crate::syntax::Prop::KeyValue(kv) => prop_name_of_key(&kv.key),
        crate::syntax::Prop::Method(m) => prop_name_of_key(&m.key),
        crate::syntax::Prop::Shorthand(id) => Some(id.name.to_string()),
        _ => None,
      };
      let key = key.ok_or_else(|| self.lowerer.residue(prop.span(), "an option the build does not read"))?;
      match key.as_str() {
        "name" | "components" | "emits" | "inheritAttrs" | "expose" | "watch" | "beforeMount" | "mounted" | "beforeUpdate" | "updated" | "beforeUnmount" | "unmounted" | "activated" | "deactivated" | "errorCaptured" | "renderTracked" | "renderTriggered" => {}
        "props" | "data" | "computed" | "methods" | "created" => options.push((key, prop)),
        other => return Err(self.lowerer.residue(prop.span(), format!("the `{other}` option, which the build does not read"))),
      }
    }
    let option = |key: &str| options.iter().find(|(k, _)| k == key).map(|(_, prop)| *prop);
    if let Some(prop) = option("props") {
      self.options_props(prop)?;
    }
    if let Some(prop) = option("data") {
      let returned = self.returned_object(prop, "data")?;
      let mut lifted = Vec::new();
      let build = crate::syntax::Build::new(self.lowerer.parsed.arena());
      let whole = build.expr_stmt(js::Expression::ObjectExpression(build.boxed(build.copy(returned))));
      self.lowerer.lift_updates(&whole, &mut lifted)?;
      self.lets.extend(lifted.into_iter().map(|step| match step {
        Stmt::Set { name, expr } => Stmt::Let { name, expr },
        other => other,
      }));
      for entry in &returned.properties {
        let Some(found) = crate::syntax::entry_prop(entry) else { return Err(self.lowerer.residue(returned.span, "a spread in what `data` returns")) };
        let name: String = match found {
          crate::syntax::Prop::KeyValue(kv) => prop_name_of_key(&kv.key).ok_or_else(|| self.lowerer.residue(kv.key.span(), "a computed `data` key"))?,
          crate::syntax::Prop::Shorthand(id) => id.name.to_string(),
          other => return Err(self.lowerer.residue(other.span(), "a `data` entry the build does not read")),
        };
        let expr = self.lowerer.expr(&entry.as_property().expect("a key-value or shorthand entry").value)?;
        if self.component_writes.contains(&name) {
          let read = Expr::ReadCell(Box::new(Expr::Var(name.clone())));
          self.lets.push(Stmt::Let { name: name.clone(), expr: Expr::Cell(Box::new(expr)) });
          self.lowerer.cells.push((name.clone(), Expr::Var(name.clone())));
          self.bind(name.clone(), read.clone(), read);
          continue;
        }
        self.lets.push(Stmt::Let { name: name.clone(), expr });
        self.state.push(name.clone());
        self.bind(name.clone(), Expr::Var(name.clone()), Expr::Var(name));
      }
    }
    if let Some(prop) = option("computed") {
      let entries = self.option_entries(prop, "computed")?;
      let mut getters: Vec<(String, FunctionBody<'p>)> = Vec::new();
      for (name, value) in entries {
        let body = match value {
          OptionValue::Method(f) => FunctionBody::Block(f.body.as_ref().map(|b| b.statements.as_slice()).unwrap_or_default()),
          OptionValue::Expr(js::Expression::FunctionExpression(f)) => FunctionBody::Block(f.body.as_ref().map(|b| b.statements.as_slice()).unwrap_or_default()),
          OptionValue::Expr(js::Expression::ArrowFunctionExpression(arrow)) => arrow_body(arrow),
          OptionValue::Expr(other) => return Err(self.lowerer.residue(other.span(), "a computed value other than a getter; a writable computed is not lowered")),
        };
        getters.push((name, body));
      }
      let names: Vec<String> = getters.iter().map(|(name, _)| name.clone()).collect();
      while !getters.is_empty() {
        let ready = getters.iter().position(|(_, body)| {
          let read = names_read(body);
          !read.iter().any(|name| names.contains(name) && !self.lowerer.scope.iter().any(|(bound, _)| bound == name))
        });
        let Some(ready) = ready else {
          return Err(self.lowerer.residue(object.span, "computed values that read each other in a cycle"));
        };
        let (name, body) = getters.remove(ready);
        let expr = match body {
          FunctionBody::Expr(e) => self.lowerer.expr(e)?,
          FunctionBody::Block(stmts) => block_to_expr(&mut self.lowerer, stmts)?,
        };
        self.lets.push(Stmt::Let { name: name.clone(), expr });
        self.bind(name.clone(), Expr::Var(name.clone()), Expr::Var(name));
      }
    }
    if let Some(prop) = option("methods") {
      for (name, value) in self.option_entries(prop, "methods")? {
        match value {
          OptionValue::Method(f) => {
            if let Some(body) = &f.body {
              self.handler_fns.insert(name.clone(), (crate::params_of(&f.params), FunctionBody::Block(&body.statements)));
              let build = crate::syntax::Build::new(self.lowerer.parsed.arena());
              let function = js::Expression::FunctionExpression(build.boxed(build.copy(f)));
              self.callable(&name, &function);
            }
          }
          OptionValue::Expr(function @ js::Expression::FunctionExpression(f)) => {
            if let Some(body) = &f.body {
              self.handler_fns.insert(name.clone(), (crate::params_of(&f.params), FunctionBody::Block(&body.statements)));
              self.callable(&name, function);
            }
          }
          OptionValue::Expr(function @ js::Expression::ArrowFunctionExpression(arrow)) => {
            self.handler_fns.insert(name.clone(), (crate::params_of(&arrow.params), arrow_body(arrow)));
            self.callable(&name, function);
          }
          OptionValue::Expr(other) => return Err(self.lowerer.residue(other.span(), "a method that is not a function")),
        }
      }
    }
    if let Some(prop) = option("created") {
      let function = match prop {
        crate::syntax::Prop::Method(method) => &*method.value,
        crate::syntax::Prop::KeyValue(kv) => match unwrap_types(&kv.value) {
          js::Expression::FunctionExpression(f) => &**f,
          _ => return Err(self.lowerer.residue(prop.span(), "a `created` option that is not a function")),
        },
        _ => return Err(self.lowerer.residue(prop.span(), "a `created` option that is not a function")),
      };
      for stmt in function.body.as_ref().map(|b| b.statements.as_slice()).unwrap_or_default() {
        let emitted = match stmt {
          js::Statement::ExpressionStatement(e) => match &e.expression {
            js::Expression::CallExpression(call) => self.this_emitted(call)?,
            _ => None,
          },
          _ => None,
        };
        let Some(emitted) = emitted else { return Err(self.lowerer.residue(stmt.span(), "a statement in `created` other than `this.$emit`, which the build does not read")) };
        let name = self.lowerer.temp();
        self.lets.push(Stmt::Let { name, expr: emitted });
      }
    }
    self.script_scope = self.lowerer.scope.clone();
    Ok(())
  }

  /// `this.$emit("event", ...args)` in an options component, read as `$emit` once `this.` is taken off, which calls the parent's listener as `emit` does in `<script setup>`.
  fn this_emitted(&mut self, call: &js::CallExpression) -> Lowered<Option<Expr>> {
    let callee = &call.callee;
    let emits = match callee {
      js::Expression::Identifier(id) => id.name == "$emit",
      member_expr if member_expr.is_member_expression() => { let member = member_expr.as_member_expression().expect("matched as a member"); matches!(member.object(), js::Expression::ThisExpression(_)) && matches!(crate::syntax::prop(member), crate::syntax::MemberProp::Ident(prop) if prop.name == "$emit") },
      _ => false,
    };
    match emits {
      true => self.emit_call(call),
      false => Ok(None),
    }
  }

  /// Binds `name` to `function` as a value the template calls when its body lowers; one that does not stays a handler the browser runs.
  fn callable(&mut self, name: &str, function: &js::Expression) {
    if matches!(function, js::Expression::FunctionExpression(f) if f.r#async || f.generator) || matches!(function, js::Expression::ArrowFunctionExpression(a) if a.r#async) {
      return;
    }
    let before = self.lowerer.scope.len();
    let lowered = self.lowerer.expr(function);
    self.lowerer.scope.truncate(before);
    match lowered {
      Ok(lambda) => {
        self.lets.push(Stmt::Let { name: name.to_owned(), expr: lambda });
        self.bind(name.to_owned(), Expr::Var(name.to_owned()), Expr::Var(name.to_owned()));
      }
      Err(_) => self.lowerer.unbound = None,
    }
  }

  /// The `props` option, a list of names or an object of each prop's type or `{ type, default }`, with the defaults under `$props`.
  fn options_props(&mut self, prop: crate::syntax::Prop<'p>) -> Lowered<()> {
    let crate::syntax::Prop::KeyValue(kv) = prop else { return Err(self.lowerer.residue(prop.span(), "a `props` option that is not a list or an object")) };
    let mut names: Vec<String> = Vec::new();
    let mut defaults: Vec<Entry> = Vec::new();
    match unwrap_types(&kv.value) {
      js::Expression::ArrayExpression(list) => {
        for item in &list.elements {
          let item = match item {
            js::ArrayExpressionElement::Elision(_) => continue,
            js::ArrayExpressionElement::SpreadElement(s) => &s.argument,
            other => other.to_expression(),
          };
          let js::Expression::StringLiteral(name) = unwrap_types(item) else { return Err(self.lowerer.residue(item.span(), "a prop name that is not a string")) };
          names.push(crate::lossy(name.value));
        }
      }
      js::Expression::ObjectExpression(object) => {
        for entry in &object.properties {
          let Some(entry) = crate::syntax::entry_prop(entry) else { return Err(self.lowerer.residue(object.span, "a spread in `props`")) };
          let crate::syntax::Prop::KeyValue(declared) = entry else { return Err(self.lowerer.residue(entry.span(), "a prop declared other than `name: type`")) };
          let name = prop_name_of_key(&declared.key).ok_or_else(|| self.lowerer.residue(declared.key.span(), "a computed prop name"))?;
          if let js::Expression::ObjectExpression(spec) = unwrap_types(&declared.value) {
            let default = spec.properties.iter().find_map(|p| match p {
              object_entry @ (js::ObjectPropertyKind::ObjectProperty(_) | js::ObjectPropertyKind::MethodProperty(_)) => match crate::syntax::entry_prop(object_entry).expect("an entry other than a spread") {
                crate::syntax::Prop::KeyValue(kv) if prop_name_of_key(&kv.key).as_deref() == Some("default") => Some(&kv.value),
                _ => None,
              },
              _ => None,
            });
            if let Some(default) = default {
              let value = match unwrap_types(default) {
                js::Expression::ArrowFunctionExpression(arrow) if crate::params_of(&arrow.params).is_empty() => match arrow_body(arrow) {
                  FunctionBody::Expr(e) => self.lowerer.expr(e)?,
                  FunctionBody::Block(stmts) => block_to_expr(&mut self.lowerer, stmts)?,
                },
                js::Expression::FunctionExpression(_) | js::Expression::ArrowFunctionExpression(_) => return Err(self.lowerer.residue(default.span(), "a prop default made by a function with parameters")),
                other => self.lowerer.expr(other)?,
              };
              defaults.push(Entry::Field(name.clone(), value));
            }
          }
          names.push(name);
        }
      }
      other => return Err(self.lowerer.residue(other.span(), "a `props` option that is not a list or an object")),
    }
    if !defaults.is_empty() {
      self.lets.push(Stmt::Let { name: "$props".to_owned(), expr: Expr::Object(vec![Entry::Spread(Expr::Object(defaults)), Entry::Spread(Expr::Var("$props".to_owned()))]) });
    }
    for name in names {
      let read = Expr::Var("$props".to_owned()).field(name.clone());
      self.bind(name, read.clone(), read);
    }
    Ok(())
  }

  /// The object a `data`-style option returns: `data() { return { … } }`, `data: () => ({ … })` or `data: function () { return { … } }`.
  fn returned_object(&self, prop: crate::syntax::Prop<'p>, option: &str) -> Lowered<&'p js::ObjectExpression<'p>> {
    let body = match prop {
      crate::syntax::Prop::Method(m) => m.value.body.as_ref().map(|b| FunctionBody::Block(&b.statements)),
      crate::syntax::Prop::KeyValue(kv) => match unwrap_types(&kv.value) {
        js::Expression::ArrowFunctionExpression(arrow) => Some(arrow_body(arrow)),
        js::Expression::FunctionExpression(f) => f.body.as_ref().map(|b| FunctionBody::Block(&b.statements)),
        _ => None,
      },
      _ => None,
    };
    let returned = match body {
      Some(FunctionBody::Expr(e)) => Some(e),
      Some(FunctionBody::Block([js::Statement::ReturnStatement(ret)])) => ret.argument.as_ref(),
      _ => None,
    };
    match returned.map(unwrap_types) {
      Some(js::Expression::ObjectExpression(object)) => Ok(object),
      _ => Err(self.lowerer.residue(prop.span(), format!("a `{option}` option other than a function returning an object literal"))),
    }
  }

  /// The entries of an object-valued option, `computed` or `methods`, by name.
  fn option_entries(&self, prop: crate::syntax::Prop<'p>, option: &str) -> Lowered<Vec<(String, OptionValue<'p>)>> {
    let crate::syntax::Prop::KeyValue(kv) = prop else { return Err(self.lowerer.residue(prop.span(), format!("a `{option}` option that is not an object"))) };
    let js::Expression::ObjectExpression(object) = unwrap_types(&kv.value) else { return Err(self.lowerer.residue(kv.value.span(), format!("a `{option}` option that is not an object"))) };
    let mut out = Vec::new();
    for entry in &object.properties {
      let Some(entry) = crate::syntax::entry_prop(entry) else { return Err(self.lowerer.residue(object.span, format!("a spread in `{option}`"))) };
      match entry {
        crate::syntax::Prop::Method(m) => out.push((prop_name_of_key(&m.key).ok_or_else(|| self.lowerer.residue(m.span, "a computed name"))?, OptionValue::Method(&m.value))),
        crate::syntax::Prop::KeyValue(kv) => out.push((prop_name_of_key(&kv.key).ok_or_else(|| self.lowerer.residue(kv.key.span(), "a computed name"))?, OptionValue::Expr(unwrap_types(&kv.value)))),
        other => return Err(self.lowerer.residue(other.span(), format!("a `{option}` entry the build does not read"))),
      }
    }
    Ok(out)
  }

  fn setup_stmt(&mut self, stmt: &'p js::Statement<'p>) -> Lowered<()> {
    match stmt {
      js::Statement::VariableDeclaration(var) => {
        let mut lifted = Vec::new();
        self.lowerer.lift_updates(stmt, &mut lifted)?;
        self.lets.extend(lifted.into_iter().map(|step| match step {
          Stmt::Set { name, expr } => Stmt::Let { name, expr },
          other => other,
        }));
        for decl in &var.declarations {
          self.setup_decl(decl)?;
        }
        Ok(())
      }
      js::Statement::FunctionDeclaration(f) => {
        if let (Some(body), Some(id)) = (&f.body, &f.id) {
          self.handler_fns.insert(id.name.to_string(), (crate::params_of(&f.params), FunctionBody::Block(&body.statements)));
          let build = crate::syntax::Build::new(self.lowerer.parsed.arena());
          let mut copied = build.copy(&**f);
          copied.id = None;
          let function = js::Expression::FunctionExpression(build.boxed(copied));
          self.callable(&id.name, &function);
        }
        Ok(())
      }
      js::Statement::TSInterfaceDeclaration(_) | js::Statement::TSTypeAliasDeclaration(_) => Ok(()),
      js::Statement::TSEnumDeclaration(e) => Err(self.lowerer.residue(e.span, "an enum in `<script setup>`")),
      js::Statement::ClassDeclaration(c) => Err(self.lowerer.residue(c.span, "a class in `<script setup>`")),
      js::Statement::ExpressionStatement(e) => {
        if let js::Expression::CallExpression(call) = &e.expression {
          if matches!(self.callee(call), Some((name, Some(source))) if name == "provide" && source == "vue") {
            let (Some(key), Some(value)) = (call.arguments.first(), call.arguments.get(1)) else { return Err(self.lowerer.residue(call.span, "`provide` takes a key and a value")) };
            let key = self.injection_key(crate::syntax::arg_expr(key))?;
            let value = match self.lowerer.expr(crate::syntax::arg_expr(value))? {
              Expr::Object(entries) if matches!(entries.as_slice(), [Entry::Field(field, _)] if field == "value") => match entries.into_iter().next() {
                Some(Entry::Field(_, inner)) => inner,
                _ => unreachable!("matched one field"),
              },
              other => other,
            };
            self.provides.push((key, value));
            return Ok(());
          }
          if let Some(emitted) = self.emitted(call)? {
            let name = self.lowerer.temp();
            self.lets.push(Stmt::Let { name, expr: emitted });
            return Ok(());
          }
          match self.callee(call) {
            Some((name, _)) if BROWSER_CALLS.contains(&name.as_str()) => return Ok(()),
            Some((name, _)) if name == "defineModel" => return Ok(()),
            Some((name, _)) if name == "withDefaults" => {
              if let Some((call, defaults)) = self.props_call(&e.expression) {
                return self.props_defaults(call, defaults);
              }
            }
            _ => {}
          }
        }
        if let js::Expression::AwaitExpression(a) = &e.expression {
          return Err(self.lowerer.residue(a.span, SETUP_AWAIT));
        }
        Err(self.setup_residue(e.span))
      }
      other => Err(self.setup_residue(other.span())),
    }
  }

  /// `emit("event", ...args)` through a `defineEmits` binding: a call of the handler the parent passed as `onEvent`, nothing when it passed none, as Vue's `emit` calls the listener while the child sets up.
  fn emitted(&mut self, call: &js::CallExpression) -> Lowered<Option<Expr>> {
    let callee = &call.callee;
    let js::Expression::Identifier(id) = callee else { return Ok(None) };
    if !self.emits.iter().any(|name| *name == id.name.as_str()) {
      return Ok(None);
    }
    self.emit_call(call)
  }

  /// The call of the parent's listener an emit names: its first argument the event, the rest the listener's arguments.
  fn emit_call(&mut self, call: &js::CallExpression) -> Lowered<Option<Expr>> {
    let Some(js::Expression::StringLiteral(event)) = call.arguments.first().map(|a| unwrap_types(crate::syntax::arg_expr(a))) else {
      return Err(self.lowerer.residue(call.span, "an `emit` whose event is not a string literal"));
    };
    let handler = Expr::Var("$props".to_owned()).field(handler_key(&crate::lossy(event.value)));
    let mut args = Vec::new();
    for arg in &call.arguments[1..] {
      args.push(self.lowerer.expr(crate::syntax::arg_expr(arg))?);
    }
    Ok(Some(Expr::Ternary(Box::new(handler.clone()), Box::new(Expr::Apply { f: Box::new(handler), args }), Box::new(Expr::Lit(Lit::Null)))))
  }

  fn setup_residue(&self, span: oxc_span::Span) -> Residue {
    self.lowerer.residue_with(span, "a statement in `<script setup>` the build cannot follow", "a setup block the build reads is `const` bindings, `ref`, `computed`, `defineProps`, functions and the lifecycle calls the browser alone runs")
  }

  /// The construct a call's callee is, by its library's name for it, with the
  /// library: Vue's composition functions as `vue`, the client's `useStore` as
  /// its Vue adapter. Any other binding is its own name with an empty library,
  /// and a name nothing binds, a compiler macro like `defineProps`, has none.
  fn callee(&self, call: &js::CallExpression) -> Option<(String, Option<String>)> {
    let callee = &call.callee;
    let js::Expression::Identifier(id) = callee else { return None };
    let meant = self.lowerer.meanings.as_ref().and_then(|meanings| meanings.of_ident(id));
    Some(match meant {
      Some(meant) if meant.vue().is_some() => (meant.vue().unwrap_or_default().to_owned(), Some("vue".to_owned())),
      Some(meant) if meant.hook().is_some() => (meant.hook().unwrap_or_default().to_owned(), Some(VUE_CLIENT.to_owned())),
      Some(_) => (id.name.to_string(), Some(String::new())),
      None => (id.name.to_string(), None),
    })
  }

  fn setup_decl(&mut self, decl: &'p js::VariableDeclarator<'p>) -> Lowered<()> {
    let init = decl.init.as_ref().ok_or_else(|| self.lowerer.residue(decl.span, "a declaration without a value"))?;
    let init = unwrap_types(init);
    if let js::Expression::AwaitExpression(a) = init {
      return Err(self.lowerer.residue(a.span, SETUP_AWAIT));
    }
    match &decl.id {
      js::BindingPattern::BindingIdentifier(name) => self.setup_binding(name.name.to_string(), init, decl.span),
      pattern @ (js::BindingPattern::ObjectPattern(_) | js::BindingPattern::ArrayPattern(_)) => {
        let before = self.lowerer.scope.len();
        match (pattern, self.props_call(init)) {
          (js::BindingPattern::ObjectPattern(obj), Some((call, defaults))) => {
            self.props_defaults(call, defaults)?;
            bind_object(&mut self.lowerer, obj, Expr::Var("$props".to_owned()))?;
          }
          _ => {
            let expr = self.lowerer.expr(init)?;
            let name = self.lowerer.temp();
            self.lets.push(Stmt::Let { name: name.clone(), expr });
            bind_pattern(&mut self.lowerer, pattern, Expr::Var(name))?;
          }
        }
        for (name, expr) in self.lowerer.scope[before..].to_vec() {
          self.template_scope.push((name, unwrapped(expr)));
        }
        Ok(())
      }
      other => Err(self.lowerer.residue(other.span(), "a declaration pattern the build does not read")),
    }
  }

  /// `defineProps(...)` or `withDefaults(defineProps(...), { ... })`: the
  /// call and the defaults object when there is one.
  fn props_call<'e>(&self, init: &'e js::Expression<'e>) -> Option<(&'e js::CallExpression<'e>, Option<&'e js::Expression<'e>>)> {
    let js::Expression::CallExpression(call) = init else { return None };
    match self.callee(call)?.0.as_str() {
      "defineProps" => Some((&**call, None)),
      "withDefaults" => {
        let inner = call.arguments.first().map(|a| unwrap_types(crate::syntax::arg_expr(a)))?;
        let js::Expression::CallExpression(inner) = inner else { return None };
        (self.callee(inner)?.0 == "defineProps").then(|| (&**inner, call.arguments.get(1).map(|a| crate::syntax::arg_expr(a))))
      }
      _ => None,
    }
  }

  /// Rebinds `$props` with the defaults under it, so a prop the placement
  /// left out reads its default wherever it is read.
  fn props_defaults(&mut self, _call: &js::CallExpression, defaults: Option<&js::Expression>) -> Lowered<()> {
    let Some(defaults) = defaults else { return Ok(()) };
    let js::Expression::ObjectExpression(_) = defaults else {
      return Err(self.lowerer.residue(defaults.span(), "`withDefaults` takes its defaults as an object literal"));
    };
    let defaults = self.lowerer.expr(defaults)?;
    self.lets.push(Stmt::Let { name: "$props".to_owned(), expr: Expr::Object(vec![Entry::Spread(defaults), Entry::Spread(Expr::Var("$props".to_owned()))]) });
    Ok(())
  }

  fn setup_binding(&mut self, name: String, init: &'p js::Expression<'p>, span: oxc_span::Span) -> Lowered<()> {
    if let Some((call, defaults)) = self.props_call(init) {
      self.props_defaults(call, defaults)?;
      self.bind(name, Expr::Var("$props".to_owned()), Expr::Var("$props".to_owned()));
      return Ok(());
    }
    if let js::Expression::CallExpression(call) = init {
      if matches!(self.lowerer.meanings.as_ref().and_then(|m| m.of_expr(&call.callee)), Some(crate::meaning::Meaning::Library(crate::meaning::Construct::AsyncComponent))) {
        return Ok(());
      }
      if let Some((callee, source)) = self.callee(call) {
        let from_vue = source.as_deref() == Some("vue");
        match callee.as_str() {
          "ref" | "shallowRef" if from_vue => {
            let expr = match call.arguments.first() {
              Some(a) => self.lowerer.expr(crate::syntax::arg_expr(a))?,
              None => Expr::Lit(Lit::Null),
            };
            if self.component_writes.contains(&name) {
              let read = Expr::ReadCell(Box::new(Expr::Var(name.clone())));
              self.lets.push(Stmt::Let { name: name.clone(), expr: Expr::Cell(Box::new(expr)) });
              self.lowerer.cells.push((name.clone(), Expr::Var(name.clone())));
              self.bind(name.clone(), Expr::Object(vec![Entry::Field("value".to_owned(), read.clone())]), read);
              return Ok(());
            }
            self.lets.push(Stmt::Let { name: name.clone(), expr });
            self.state.push(name.clone());
            self.bind(name.clone(), Self::holder(&name), Expr::Var(name));
            return Ok(());
          }
          "computed" if from_vue => {
            let Some(arg) = call.arguments.first() else { return Err(self.lowerer.residue(call.span, "`computed` without a getter")) };
            let js::Expression::ArrowFunctionExpression(arrow) = unwrap_types(crate::syntax::arg_expr(arg)) else {
              return Err(self.lowerer.residue(crate::syntax::arg_expr(arg).span(), "`computed` of something other than an arrow; a writable computed is not lowered"));
            };
            if !crate::params_of(&arrow.params).is_empty() {
              return Err(self.lowerer.residue(arrow.span, "a `computed` getter with a parameter"));
            }
            let expr = match &arrow.body {
              js::ArrowFunctionBody::FunctionBody(b) => block_to_expr(&mut self.lowerer, &b.statements)?,
              e => self.lowerer.expr(e.as_expression().expect("an arrow body is a block or an expression"))?,
            };
            self.lets.push(Stmt::Let { name: name.clone(), expr });
            self.bind(name.clone(), Self::holder(&name), Expr::Var(name));
            return Ok(());
          }
          "reactive" | "shallowReactive" | "readonly" if from_vue => {
            let Some(arg) = call.arguments.first() else { return Err(self.lowerer.residue(call.span, format!("`{callee}` without a value"))) };
            let expr = self.lowerer.expr(crate::syntax::arg_expr(arg))?;
            self.lets.push(Stmt::Let { name: name.clone(), expr });
            self.bind(name.clone(), Expr::Var(name.clone()), Expr::Var(name));
            return Ok(());
          }
          "useStore" if source.as_deref() == Some(VUE_CLIENT) => {
            let Some(first) = call.arguments.first() else { return Err(self.lowerer.residue(call.span, "`useStore` without a key")) };
            let key = match self.lowerer.expr(crate::syntax::arg_expr(first))? {
              Expr::Lit(Lit::Str(key)) => key,
              _ => return Err(self.lowerer.residue(crate::syntax::arg_expr(first).span(), "a `useStore` key that is not a string the build can read")),
            };
            let initial = match call.arguments.get(1) {
              Some(a) => self.lowerer.expr(crate::syntax::arg_expr(a))?,
              None => Expr::Lit(Lit::Null),
            };
            self.lets.push(Stmt::Let { name: name.clone(), expr: Expr::Coalesce(Box::new(Expr::Store(key.clone())), Box::new(initial)) });
            self.state.push(name.clone());
            self.stores.push((name.clone(), key));
            self.bind(name.clone(), Self::holder(&name), Self::holder(&name));
            return Ok(());
          }
          "useLocale" | "useLocales" if source.as_deref() == Some(VUE_CLIENT) => {
            self.lets.push(Stmt::Let { name: name.clone(), expr: if callee == "useLocale" { Expr::Locale } else { Expr::Locales } });
            self.bind(name.clone(), Self::holder(&name), Expr::Var(name));
            return Ok(());
          }
          hook if source.as_deref() == Some(VUE_CLIENT) && crate::meaning::address_hook(hook).is_some() => {
            self.lets.push(Stmt::Let { name: name.clone(), expr: crate::meaning::address_hook(hook).expect("an address hook") });
            self.bind(name.clone(), Self::holder(&name), Expr::Var(name));
            return Ok(());
          }
          "useLinkStatus" if source.as_deref() == Some(VUE_CLIENT) => {
            self.lets.push(Stmt::Let { name: name.clone(), expr: Expr::Object(vec![Entry::Field("pending".to_owned(), Expr::Lit(Lit::Bool(false)))]) });
            self.bind(name.clone(), Expr::Var(name.clone()), Expr::Var(name));
            return Ok(());
          }
          "defineEmits" => {
            self.emits.push(name);
            return Ok(());
          }
          "defineModel" => {
            let (prop, options) = match call.arguments.first().map(|a| unwrap_types(crate::syntax::arg_expr(a))) {
              Some(js::Expression::StringLiteral(s)) => (crate::lossy(s.value), call.arguments.get(1).map(|a| unwrap_types(crate::syntax::arg_expr(a)))),
              Some(js::Expression::ObjectExpression(_)) => ("modelValue".to_owned(), call.arguments.first().map(|a| unwrap_types(crate::syntax::arg_expr(a)))),
              None => ("modelValue".to_owned(), None),
              Some(other) => return Err(self.lowerer.residue(other.span(), "a `defineModel` name that is not a string literal")),
            };
            let read = Expr::Var("$props".to_owned()).field(prop);
            let expr = match options {
              Some(js::Expression::ObjectExpression(obj)) => {
                let default = obj.properties.iter().find_map(|p| match p {
                  object_entry @ (js::ObjectPropertyKind::ObjectProperty(_) | js::ObjectPropertyKind::MethodProperty(_)) => match crate::syntax::entry_prop(object_entry).expect("an entry other than a spread") {
                    crate::syntax::Prop::KeyValue(kv) if prop_name_of_key(&kv.key).as_deref() == Some("default") => Some(&kv.value),
                    _ => None,
                  },
                  _ => None,
                });
                match default {
                  Some(default) => Expr::Coalesce(Box::new(read), Box::new(self.lowerer.expr(default)?)),
                  None => read,
                }
              }
              _ => read,
            };
            self.lets.push(Stmt::Let { name: name.clone(), expr });
            self.bind(name.clone(), Self::holder(&name), Expr::Var(name));
            return Ok(());
          }
          "toRef" | "toRefs" | "customRef" | "useTemplateRef" | "useId" if from_vue => return Err(self.lowerer.residue(call.span, format!("`{callee}`"))),
          "inject" if from_vue => {
            let key = match call.arguments.first() {
              Some(arg) => self.injection_key(crate::syntax::arg_expr(arg))?,
              None => return Err(self.lowerer.residue(call.span, "`inject` without a key")),
            };
            let default = match call.arguments.get(1) {
              Some(arg) if call.arguments.len() > 2 => return Err(self.lowerer.residue(crate::syntax::arg_expr(arg).span(), "`inject` with a default factory")),
              Some(arg) => self.lowerer.expr(crate::syntax::arg_expr(arg))?,
              None => Expr::Lit(Lit::Null),
            };
            self.lets.push(Stmt::Let { name: name.clone(), expr: Expr::Coalesce(Box::new(Expr::Context(key)), Box::new(default)) });
            self.bind(name.clone(), Self::holder(&name), Expr::Var(name));
            return Ok(());
          }
          "useAttrs" | "useSlots" if from_vue => return Err(self.lowerer.residue(call.span, format!("`{callee}`, which reads what a parent component passes beyond its props"))),
          _ => {}
        }
      }
    }
    match init {
      js::Expression::ArrowFunctionExpression(arrow) => {
        self.handler_fns.insert(name, (crate::params_of(&arrow.params), arrow_body(arrow)));
        return Ok(());
      }
      js::Expression::FunctionExpression(f) => {
        if let Some(body) = &f.body {
          self.handler_fns.insert(name, (crate::params_of(&f.params), FunctionBody::Block(&body.statements)));
        }
        return Ok(());
      }
      _ => {}
    }
    let expr = self.lowerer.expr(init).map_err(|residue| match residue.line {
      0 => self.lowerer.residue(span, residue.message),
      _ => residue,
    })?;
    self.lets.push(Stmt::Let { name: name.clone(), expr });
    let hands_on = init.is_member_expression() || matches!(init, js::Expression::CallExpression(_) | js::Expression::Identifier(_) | js::Expression::ConditionalExpression(_) | js::Expression::LogicalExpression(_));
    let read = match hands_on && self.lowerer.kind_of(init).is_none() {
      true => unwrapped(Expr::Var(name.clone())),
      false => Expr::Var(name.clone()),
    };
    self.bind(name.clone(), Expr::Var(name.clone()), read);
    self.lowerer.note_kind(&name, init);
    Ok(())
  }

  fn template(&mut self) -> Lowered<Tmpl> {
    let Some(value) = &self.described.template else { return Ok(Tmpl::Fragment(Vec::new())) };
    let template: Template = serde_json::from_value(value.clone()).map_err(|e| self.at(1, 1, format!("the template description did not read: {e}")))?;
    let mut scope: Vec<(String, Expr)> = self.described.bindings.iter().filter(|(_, kind)| kind.as_str() == "props").map(|(name, _)| (name.clone(), Expr::Var("$props".to_owned()).field(name.clone()))).collect();
    scope.extend(std::mem::take(&mut self.template_scope));
    self.lowerer.scope = scope;
    let mut children = self.children(&template.children)?;
    let mut tree = match children.len() {
      1 => children.pop().expect("one child"),
      _ => Tmpl::Fragment(children),
    };
    for name in std::mem::take(&mut self.teleport_targets) {
      own_outlet(&mut tree, &name);
    }
    for (key, value) in std::mem::take(&mut self.provides).into_iter().rev() {
      tree = Tmpl::Let { name: format!("{CONTEXT_PREFIX}{key}"), expr: value, then: Box::new(tree) };
    }
    Ok(tree)
  }

  /// The context an `inject` or a `provide` key names: `vue:` and a string key, `vue:` and the name a key binding is declared under for a name, followed through its import.
  fn injection_key(&self, key: &js::Expression) -> Lowered<String> {
    self.lowerer.context_key("vue", key)
  }

  /// A template expression parsed where it is written. A name the script imports is marked as the module's own, so it means in the template what it means in the script: `t` from the client is the catalog's `t`.
  fn parsed_at(&self, source: &str, line: usize, column: usize) -> Result<js::Expression<'p>, String> {
    struct Imported<'m, 'a> {
      lowerer: &'m Lowerer<'a>,
    }
    impl<'a> oxc_ast_visit::Visit<'a> for Imported<'_, '_> {
      fn visit_identifier_reference(&mut self, id: &js::IdentifierReference<'a>) {
        let name = id.name.as_str();
        let imported = self.lowerer.meanings.as_ref().is_some_and(|meanings| meanings.bindings.contains_key(name));
        if imported && !self.lowerer.scope.iter().any(|(bound, _)| bound == name) {
          self.lowerer.parsed.scope.mark_top(id);
        }
      }
    }
    let expr = self.lowerer.parsed.parse_expr_at(source, line, column)?;
    oxc_ast_visit::Visit::visit_expression(&mut Imported { lowerer: &self.lowerer }, &expr);
    Ok(expr)
  }

  fn expr_at(&mut self, source: &str, line: usize, column: usize) -> Lowered<Expr> {
    let expr = self.parsed_at(source, line, column).map_err(|message| self.at(line, column, format!("`{}`: {message}", source.trim())))?;
    self.lowerer.expr(&expr)
  }

  fn children(&mut self, nodes: &[Node]) -> Lowered<Vec<Tmpl>> {
    let mut out: Vec<Tmpl> = Vec::new();
    for node in nodes {
      match node.node.as_str() {
        "text" => out.push(Tmpl::Text(node.content.clone())),
        "interpolation" => out.push(Tmpl::Expr(self.expr_at(&node.content, node.line, node.column)?)),
        "element" => match self.element(node)? {
          Placed::Node(tmpl) => out.push(tmpl),
          Placed::Else { cond, body } => {
            while matches!(out.last(), Some(Tmpl::Text(text)) if text.trim().is_empty()) {
              out.pop();
            }
            let Some(chain @ Tmpl::If { .. }) = out.last_mut() else {
              return Err(self.at(node.line, node.column, "`v-else` with no `v-if` on the element before it"));
            };
            let branch = match cond {
              Some(cond) => Tmpl::If { cond, then: Box::new(body), r#else: None },
              None => body,
            };
            if !attach(chain, branch) {
              return Err(self.at(node.line, node.column, "`v-else` after a `v-else`"));
            }
          }
        },
        _ => return Err(self.at(node.line, node.column, format!("a template node the build does not read (Vue node type {})", node.other))),
      }
    }
    Ok(out)
  }

  /// An element with its structural directives: `v-if` outermost, then
  /// `v-for`, then the element itself, which is the order Vue gives them. A
  /// `v-if` condition is lowered before the loop's names are in scope, since
  /// it cannot see them.
  fn element(&mut self, node: &Node) -> Lowered<Placed> {
    let mut branch: Option<Branch> = None;
    let mut each: Option<(Expr, Vec<(String, Option<&'p js::BindingPattern<'p>>)>)> = None;
    for prop in node.props.iter().filter(|p| p.prop == "directive") {
      match prop.name.as_str() {
        "if" | "else-if" => {
          let Some(exp) = &prop.exp else { return Err(self.at(prop.line, prop.column, format!("`v-{}` without a condition", prop.name))) };
          let cond = self.expr_at(exp, prop.exp_line, prop.exp_column)?;
          branch = Some(if prop.name == "if" { Branch::If(cond) } else { Branch::ElseIf(cond) });
        }
        "else" => branch = Some(Branch::Else),
        "for" => {
          let Some(exp) = &prop.exp else { return Err(self.at(prop.line, prop.column, "`v-for` without an expression")) };
          let (aliases, source) = for_parts(exp).ok_or_else(|| self.at(prop.line, prop.column, format!("`v-for=\"{exp}\"`; write `item in items` or `(item, index) in items`")))?;
          let over = self.expr_at(source, prop.exp_line, prop.exp_column)?;
          let parsed = self.lowerer.parsed.parse_expr_at(&format!("({aliases}) => 0"), prop.exp_line, prop.exp_column).map_err(|message| self.at(prop.line, prop.column, format!("`v-for` aliases `{aliases}`: {message}")))?;
          let parsed: &'p js::Expression<'p> = self.lowerer.parsed.arena().alloc(parsed);
          let js::Expression::ArrowFunctionExpression(arrow) = parsed else { return Err(self.at(prop.line, prop.column, format!("`v-for` aliases `{aliases}`"))) };
          let aliased = crate::params_of(&arrow.params);
          if aliased.len() > 3 {
            return Err(self.at(prop.line, prop.column, "`v-for` with more than three aliases; an object has a value, a key and an index"));
          }
          let mut params = Vec::new();
          for param in aliased {
            if param.default.is_some() || param.rest {
              return Err(self.at(prop.line, prop.column, format!("`v-for` aliases `{aliases}`")));
            }
            match param.pattern {
              js::BindingPattern::BindingIdentifier(id) => params.push((id.name.to_string(), None)),
              pattern => params.push((self.lowerer.temp(), Some(pattern))),
            }
          }
          each = Some((over, params));
        }
        _ => {}
      }
    }
    let depth = self.lowerer.scope.len();
    if let Some((_, params)) = &each {
      for (param, pattern) in params {
        self.lowerer.scope.push((param.clone(), Expr::Var(param.clone())));
        if let Some(pattern) = pattern {
          if let Err(residue) = bind_pattern(&mut self.lowerer, pattern, Expr::Var(param.clone())) {
            self.lowerer.scope.truncate(depth);
            return Err(residue);
          }
        }
      }
    }
    let body = match node.kind {
      3 => self.template_element(node),
      2 => self.slot(node),
      1 => self.component_node(node),
      _ => self.plain_element(node),
    };
    self.lowerer.scope.truncate(depth);
    let body = body?;
    let body = match each {
      Some((over, params)) => Tmpl::For { over, params: params.into_iter().map(|(param, _)| param).collect(), body: Box::new(body) },
      None => body,
    };
    Ok(match branch {
      None => Placed::Node(body),
      Some(Branch::If(cond)) => Placed::Node(Tmpl::If { cond, then: Box::new(body), r#else: None }),
      Some(Branch::ElseIf(cond)) => Placed::Else { cond: Some(cond), body },
      Some(Branch::Else) => Placed::Else { cond: None, body },
    })
  }

  /// A component in the template: a placement the client's adapters share,
  /// lowered the way every front end lowers it, or any other component,
  /// which the browser mounts.
  fn component_node(&mut self, node: &Node) -> Lowered<Tmpl> {
    match self.lowerer.meanings.as_ref().and_then(|meanings| meanings.bindings.get(node.tag.as_str())).and_then(|meant| meant.placement()) {
      Some("Link") => {
        let attrs = self.placement_attrs(node)?;
        let children = self.children(&node.children)?;
        placements::link(self, &attrs, children)
      }
      Some("Picture") => {
        let attrs = self.placement_attrs(node)?;
        placements::picture(self, &attrs, At::Line(node.line, node.column), false)
      }
      Some("Mount") => {
        let attrs = self.placement_attrs(node)?;
        placements::mount(self, &attrs, At::Line(node.line, node.column))
      }
      Some("Place") => {
        let attrs = self.placement_attrs(node)?;
        placements::place(self, &attrs, !node.children.is_empty(), At::Line(node.line, node.column))
      }
      Some("Embed") => {
        let attrs = self.placement_attrs(node)?;
        placements::embed(self, &attrs, At::Line(node.line, node.column))
      }
      _ => match node.tag.as_str() {
        // In a route file `<Suspense>` is how a page waits for a loader field, and the server has the field. In any other component it is Vue's own, around a child that is still loading in the browser, so it stays with the browser.
        "Suspense" | "suspense" if crate::component::is_route_file(&self.lowerer.parsed.file) => self.suspense_node(node),
        "Transition" | "transition" | "KeepAlive" | "keep-alive" => {
          let mut children = self.children(&node.children)?;
          Ok(match children.len() {
            1 => children.pop().expect("one child"),
            _ => Tmpl::Fragment(children),
          })
        }
        "TransitionGroup" | "transition-group" => self.transition_group(node),
        "Teleport" | "teleport" => {
          let disabled = node.props.iter().any(|prop| (prop.prop == "attribute" && prop.name == "disabled" && prop.value.as_deref().is_none_or(|v| v != "false")) || (prop.binds("disabled") && prop.exp.as_deref().map(str::trim) == Some("true")));
          let deferred = node.props.iter().any(|prop| (prop.prop == "attribute" && prop.name == "defer") || (prop.binds("defer") && prop.exp.as_deref().map(str::trim) != Some("false")));
          if deferred {
            return Err(self.at(node.line, node.column, "`<Teleport defer>`, whose content Vue never updates once it has hydrated it"));
          }
          let to = node.props.iter().find(|prop| prop.prop == "attribute" && prop.name == "to").and_then(|prop| prop.value.as_deref());
          let target = to.and_then(snapfire_fsr_ir::Place::parse).map(|place| place.spelling().into_owned());
          if let Some(name) = to.and_then(|to| to.strip_prefix('#')).filter(|_| target.is_some()) {
            if !self.teleport_targets.iter().any(|t| t == name) {
              self.teleport_targets.push(name.to_owned());
            }
          }
          if !disabled {
            let Some(target) = target else {
              return Err(self.at(node.line, node.column, "`<Teleport>` to a target that is neither `body` nor `#` and an id; the server places content only at the end of the body or at a `<Place>`"));
            };
            let mut placed = vec![Tmpl::Marker(TELEPORT_ANCHOR_OPEN.to_owned())];
            placed.extend(self.children(&node.children)?);
            placed.push(Tmpl::Marker(TELEPORT_ANCHOR.to_owned()));
            return Ok(Tmpl::Fragment(vec![Tmpl::Marker(TELEPORT_OPEN.to_owned()), Tmpl::Marker(TELEPORT_CLOSE.to_owned()), Tmpl::Place { target, children: placed }]));
          }
          let mut out = vec![Tmpl::Marker(TELEPORT_OPEN.to_owned())];
          out.extend(self.children(&node.children)?);
          out.push(Tmpl::Marker(TELEPORT_CLOSE.to_owned()));
          if let Some(target) = target {
            out.push(Tmpl::Place { target, children: vec![Tmpl::Marker(TELEPORT_ANCHOR_OPEN.to_owned()), Tmpl::Marker(TELEPORT_ANCHOR.to_owned())] });
          }
          Ok(Tmpl::Fragment(out))
        }
        _ => self.child_component(node),
      },
    }
  }

  /// `<TransitionGroup>`: its `tag` element carrying its other attributes as written (a fragment when it names no tag), with its children in place and no anchors around a list.
  fn transition_group(&mut self, node: &Node) -> Lowered<Tmpl> {
    let mut tag: Option<String> = None;
    let mut attrs = Vec::new();
    for prop in &node.props {
      if prop.prop == "attribute" {
        match prop.name.as_str() {
          "tag" => tag = prop.value.clone(),
          name => attrs.push(Entry::Field(name.to_owned(), match &prop.value {
            Some(value) => Expr::lit_str(value.clone()),
            None => Expr::Lit(Lit::Bool(true)),
          })),
        }
        continue;
      }
      match (prop.name.as_str(), &prop.arg, prop.arg_static) {
        ("on", _, _) => {}
        ("bind", Some(arg), true) if arg != "tag" => {
          let Some(exp) = &prop.exp else { return Err(self.at(prop.line, prop.column, "`v-bind` without a value")) };
          attrs.push(Entry::Field(arg.clone(), self.expr_at(exp, prop.exp_line, prop.exp_column)?));
        }
        (other, _, _) => return Err(self.at(prop.line, prop.column, format!("`{other}` on `<TransitionGroup>` written other than as a static attribute or a named binding"))),
      }
    }
    let children = Tmpl::Let { name: GROUP.to_owned(), expr: Expr::Lit(Lit::Null), then: Box::new(Tmpl::Fragment(self.children(&node.children)?)) };
    Ok(match tag {
      Some(tag) => Tmpl::Element { tag, attrs, children: vec![children] },
      None => Tmpl::Fragment(vec![Tmpl::Marker(FRAGMENT_OPEN.to_owned()), children, Tmpl::Marker(FRAGMENT_CLOSE.to_owned())]),
    })
  }

  /// A child's slot contents: each `<template #name="params">` as a `SLOT_CONTENT_PREFIX` wrapper, the rest as the default slot, which a `v-slot` on the child itself gives params to.
  fn slot_contents(&mut self, node: &Node) -> Lowered<Vec<Tmpl>> {
    let mut defaults: Vec<&Node> = Vec::new();
    let mut named = Vec::new();
    for child in &node.children {
      let slot = (child.node == "element" && child.kind == 3).then(|| child.props.iter().find(|p| p.is_directive("slot"))).flatten();
      match slot {
        Some(prop) => {
          let name = match (&prop.arg, prop.arg_static) {
            (None, _) => "default".to_owned(),
            (Some(arg), true) => arg.clone(),
            (Some(_), false) => return Err(self.at(prop.line, prop.column, "a slot whose name is an expression")),
          };
          let mut when = Expr::Lit(Lit::Bool(true));
          for other in child.props.iter().filter(|p| p.prop == "directive") {
            match other.name.as_str() {
              "slot" => {}
              "if" => {
                let Some(exp) = &other.exp else { return Err(self.at(other.line, other.column, "`v-if` without a condition")) };
                when = self.expr_at(exp, other.exp_line, other.exp_column)?;
              }
              name => return Err(self.at(other.line, other.column, format!("`v-{name}` on a slot's `<template>`"))),
            }
          }
          let content = self.slot_body(&child.children, prop)?;
          named.push(Tmpl::Let { name: format!("{SLOT_CONTENT_PREFIX}{name}"), expr: when, then: Box::new(Tmpl::Fragment(content)) });
        }
        None => defaults.push(child),
      }
    }
    let own = node.props.iter().find(|p| p.is_directive("slot"));
    let defaults: Vec<Node> = defaults.into_iter().cloned().collect();
    let mut out = match own {
      Some(prop) => {
        let content = self.slot_body(&defaults, prop)?;
        vec![Tmpl::Let { name: format!("{SLOT_CONTENT_PREFIX}default"), expr: Expr::Lit(Lit::Bool(true)), then: Box::new(Tmpl::Fragment(content)) }]
      }
      None => self.children(&defaults)?,
    };
    out.extend(named);
    Ok(out)
  }

  /// `<Suspense>`: its default slot. The server has every value by the time it renders, so the `#fallback` slot is not written here.
  fn suspense_node(&mut self, node: &Node) -> Lowered<Tmpl> {
    fn slot_of(child: &Node) -> Option<&Prop> {
      (child.node == "element" && child.kind == 3).then(|| child.props.iter().find(|p| p.is_directive("slot"))).flatten()
    }
    let named = node.children.iter().find(|child| slot_of(child).is_some_and(|slot| slot.arg.as_deref().unwrap_or("default") == "default"));
    let content = match named {
      Some(child) => self.children(&child.children)?,
      None => {
        let rest: Vec<Node> = node.children.iter().filter(|child| slot_of(child).is_none()).cloned().collect();
        self.children(&rest)?
      }
    };
    Ok(Tmpl::Fragment(content))
  }

  /// A slot's content with its params, `v-slot="{ item }"`, bound to the props the child hands it.
  fn slot_body(&mut self, nodes: &[Node], prop: &Prop) -> Lowered<Vec<Tmpl>> {
    let depth = self.lowerer.scope.len();
    if let Some(exp) = prop.exp.as_deref().filter(|e| !e.trim().is_empty()) {
      let arrow = self.lowerer.parsed.parse_expr_at(&format!("({exp}) => 0"), prop.exp_line, prop.exp_column.saturating_sub(1)).map_err(|message| self.at(prop.exp_line, prop.exp_column, format!("`{}`: {message}", exp.trim())))?;
      let js::Expression::ArrowFunctionExpression(arrow) = &arrow else { return Err(self.at(prop.exp_line, prop.exp_column, "slot params that are not a pattern")) };
      if let Some(param) = crate::params_of(&arrow.params).into_iter().next() {
        crate::component::bind_param(&mut self.lowerer, &param, Expr::Var(SLOT_PROPS.to_owned()))?;
      }
    }
    let content = self.children(nodes);
    self.lowerer.scope.truncate(depth);
    content
  }

  /// An element's own `value`: the static attribute as text or `:value` as its expression.
  fn own_value(&mut self, node: &Node) -> Lowered<Option<Expr>> {
    for prop in &node.props {
      if prop.prop == "attribute" && prop.name == "value" {
        return Ok(Some(Expr::lit_str(prop.value.clone().unwrap_or_default())));
      }
      if prop.binds("value") {
        let Some(exp) = &prop.exp else { return Ok(None) };
        return Ok(Some(self.expr_at(exp, prop.exp_line, prop.exp_column)?));
      }
    }
    Ok(None)
  }

  /// `<Child :prop="x">content</Child>` with `Child` a `.vue` file the script imports: a `Tmpl::Component` named by the import's local name, which the set resolves, lowers and checks the attributes of.
  fn child_component(&mut self, node: &Node) -> Lowered<Tmpl> {
    let local = pascal(&node.tag);
    let declared = self.lowerer.meanings.as_ref().and_then(|meanings| meanings.bindings.get(&local)).and_then(|meant| meant.origin().map(|(f, _)| f.to_owned()));
    let unfollowed = crate::component::find_import(self.lowerer.parsed, &local).is_some_and(|(source, _)| source.ends_with(".vue"));
    let own_name = std::path::Path::new(&self.lowerer.parsed.file).file_stem().and_then(|stem| stem.to_str()).map(pascal);
    let local = match declared.is_none() && !unfollowed && own_name.as_deref() == Some(local.as_str()) {
      true => crate::svelte::SELF.to_owned(),
      false => local,
    };
    if local != crate::svelte::SELF && !declared.as_deref().is_some_and(|f| f.ends_with(".vue")) && !unfollowed {
      return Err(self.at(node.line, node.column, format!("`<{}>`, a component the script does not import from a `.vue` file; the build lowers a Vue child and the browser mounts anything else", node.tag)));
    }
    let mut props = Vec::new();
    let mut names = Vec::new();
    let mut written = Vec::new();
    for prop in &node.props {
      if prop.prop == "attribute" {
        let name = camel(&prop.name);
        props.push(Entry::Field(name.clone(), match &prop.value {
          Some(value) => Expr::lit_str(value.clone()),
          None => UNVALUED,
        }));
        names.push(name);
        written.push(prop.name.clone());
        continue;
      }
      match prop.name.as_str() {
        "on" => {
          if let (Some(event), true, Some(exp)) = (&prop.arg, prop.arg_static, &prop.exp) {
            if let Ok(handler @ Expr::Lambda { .. }) = self.expr_at(exp, prop.exp_line, prop.exp_column) {
              props.push(Entry::Field(handler_key(event), handler));
            }
            self.lowerer.unbound = None;
          }
        }
        "if" | "else-if" | "else" | "for" | "slot" => {}
        "model" => {
          let Some(exp) = &prop.exp else { return Err(self.at(prop.line, prop.column, "`v-model` without a binding")) };
          let value = self.expr_at(exp, prop.exp_line, prop.exp_column)?;
          let name = match (&prop.arg, prop.arg_static) {
            (None, _) => "modelValue".to_owned(),
            (Some(arg), true) => camel(arg),
            (Some(_), false) => return Err(self.at(prop.line, prop.column, "a `v-model` whose name is an expression")),
          };
          props.push(Entry::Field(name.clone(), value));
          written.push(name.clone());
          names.push(name);
        }
        "bind" => {
          let Some(exp) = &prop.exp else { return Err(self.at(prop.line, prop.column, "`v-bind` without a value")) };
          let value = self.expr_at(exp, prop.exp_line, prop.exp_column)?;
          match (&prop.arg, prop.arg_static) {
            (Some(arg), true) if arg == "key" => {}
            (Some(arg), true) => {
              let name = camel(arg);
              props.push(Entry::Field(name.clone(), value));
              names.push(name);
              written.push(arg.clone());
            }
            (None, _) => props.push(Entry::Spread(value)),
            (Some(arg), false) => props.push(Entry::Computed(self.expr_at(arg, prop.line, prop.column)?, value)),
          }
        }
        other => return Err(self.at(prop.line, prop.column, format!("`v-{other}` on `<{}>`", node.tag))),
      }
    }
    if let Some(scope) = &self.described.scope {
      props.push(Entry::Field(snapfire_fsr_ir::render::PARENT_SCOPE_PROP.to_owned(), Expr::lit_str(scope.clone())));
    }
    let children = self.slot_contents(node)?;
    self.child_refs.push(ChildRef { local: local.clone(), attrs: names, written, line: node.line, column: node.column });
    Ok(Tmpl::Component { module: local, props, children, id: 0, keyed: false })
  }

  /// A placement's props as the shared placements read them: a static
  /// attribute as text, `:name` as its expression and `v-bind` as a spread.
  /// Event handlers belong to the browser and the structural directives were
  /// read by the element already.
  fn placement_attrs(&mut self, node: &Node) -> Lowered<Vec<Attr<'p>>> {
    let mut out = Vec::new();
    for prop in &node.props {
      let at = At::Line(prop.line, prop.column);
      if prop.prop == "attribute" {
        let value = match &prop.value {
          Some(text) => Value::Text(text.clone()),
          None => Value::Present,
        };
        out.push(Attr { name: prop.name.clone(), value, at });
        continue;
      }
      match prop.name.as_str() {
        "if" | "else-if" | "else" | "for" | "on" => {}
        "bind" => {
          let Some(exp) = &prop.exp else { return Err(self.at(prop.line, prop.column, "`v-bind` without an expression")) };
          let expr = self.parsed_at(exp, prop.exp_line, prop.exp_column).map_err(|message| self.at(prop.exp_line, prop.exp_column, format!("`{}`: {message}", exp.trim())))?;
          match (&prop.arg, prop.arg_static) {
            (Some(name), true) => out.push(Attr { name: name.clone(), value: Value::Script(self.lowerer.parsed.arena().alloc(expr)), at }),
            (None, _) => out.push(Attr { name: String::new(), value: Value::Spread(self.lowerer.parsed.arena().alloc(expr)), at }),
            (Some(_), false) => return Err(self.at(prop.line, prop.column, "a bound attribute whose name is an expression")),
          }
        }
        other => return Err(self.at(prop.line, prop.column, format!("`v-{other}` on `<{}>`", node.tag))),
      }
    }
    Ok(out)
  }

  /// `<template v-if>` or `<template v-for>`: its children as one node when
  /// there is one element, else a fragment Vue wraps in anchors.
  fn template_element(&mut self, node: &Node) -> Lowered<Tmpl> {
    for prop in &node.props {
      match (prop.prop.as_str(), prop.name.as_str()) {
        ("directive", "if" | "else-if" | "else" | "for") => {}
        ("directive", "bind") if prop.binds("key") => {}
        ("directive", "slot") => return Err(self.at(prop.line, prop.column, "`v-slot` here; it goes on a `.vue` child or a `<template>` directly inside one")),
        ("directive", other) => return Err(self.at(prop.line, prop.column, format!("`v-{other}` on `<template>`"))),
        (_, other) => return Err(self.at(prop.line, prop.column, format!("`{other}` on `<template>`, which is not an element"))),
      }
    }
    let mut children = self.children(&node.children)?;
    Ok(match children.len() {
      1 if matches!(children[0], Tmpl::Element { .. }) => children.pop().expect("one child"),
      _ => Tmpl::Fragment(children),
    })
  }

  /// `<slot />`: the island's children. A name or a bound value is refused,
  /// since an island's children fill the default slot alone and carry no
  /// scope. The fallback is never written: the server always writes the
  /// children region, empty or not.
  /// `<slot />` as the island's children; a named slot, one handing props or one with a fallback as a `SLOT_OUT_PREFIX` wrapper the renderer fills from the caller's content for it.
  fn slot(&mut self, node: &Node) -> Lowered<Tmpl> {
    let mut name = "default".to_owned();
    let mut props = Vec::new();
    for prop in &node.props {
      match (prop.prop.as_str(), prop.name.as_str()) {
        ("attribute", "name") => name = prop.value.clone().unwrap_or_else(|| "default".to_owned()),
        ("attribute", other) => props.push(Entry::Field(camel(other), match &prop.value {
          Some(value) => Expr::lit_str(value.clone()),
          None => Expr::Lit(Lit::Bool(true)),
        })),
        ("directive", "bind") => {
          let Some(exp) = &prop.exp else { return Err(self.at(prop.line, prop.column, "`v-bind` without a value")) };
          let value = self.expr_at(exp, prop.exp_line, prop.exp_column)?;
          match (&prop.arg, prop.arg_static) {
            (Some(arg), true) if arg == "name" => return Err(self.at(prop.line, prop.column, "a slot whose name is an expression")),
            (Some(arg), true) => props.push(Entry::Field(camel(arg), value)),
            (None, _) => props.push(Entry::Spread(value)),
            (Some(arg), false) => props.push(Entry::Computed(self.expr_at(arg, prop.line, prop.column)?, value)),
          }
        }
        (_, other) => return Err(self.at(prop.line, prop.column, format!("`{other}` on `<slot>`"))),
      }
    }
    let fallback = self.children(&node.children)?;
    if let Some(slots) = &self.plan_slots {
      let segment = if name == "default" { Some("content") } else { slots.iter().find(|slot| **slot == name).map(String::as_str) };
      if let (Some(segment), true) = (segment, props.is_empty() && fallback.is_empty()) {
        return Ok(crate::component::plan_slot(segment));
      }
    }
    if name == "default" && props.is_empty() && fallback.is_empty() {
      return Ok(Tmpl::Slot("content".to_owned()));
    }
    Ok(Tmpl::Let { name: format!("{SLOT_OUT_PREFIX}{name}"), expr: Expr::Object(props), then: Box::new(Tmpl::Fragment(fallback)) })
  }

  fn plain_element(&mut self, node: &Node) -> Lowered<Tmpl> {
    let custom = node.tag.contains('-');
    let dynamic_class = node.props.iter().any(|p| p.binds("class"));
    let static_class = node.props.iter().find(|p| p.prop == "attribute" && p.name == "class").and_then(|p| p.value.clone());
    let mut attrs: Vec<Entry> = Vec::new();
    let mut styles: Vec<Expr> = Vec::new();
    let mut style_at: Option<usize> = None;
    let mut text: Option<Tmpl> = None;
    let mut select_model: Option<Expr> = None;
    for prop in &node.props {
      if prop.prop == "attribute" {
        match prop.name.as_str() {
          "class" if dynamic_class => {}
          "class" => attrs.push(Entry::Field("class".to_owned(), Expr::lit_str(prop.value.clone().unwrap_or_default()))),
          "style" => {
            let entries = parse_style(prop.value.as_deref().unwrap_or("")).into_iter().map(|(name, value)| Entry::Field(name, Expr::lit_str(value))).collect();
            styles.push(Expr::Object(entries));
            style_at.get_or_insert_with(|| {
              attrs.push(Entry::Field("style".to_owned(), Expr::Lit(Lit::Null)));
              attrs.len() - 1
            });
          }
          "key" | "ref" => {}
          "value" if node.tag == "textarea" => return Err(self.at(prop.line, prop.column, "`value` on a `<textarea>`, which Vue writes as its content")),
          name => attrs.push(Entry::Field(name.to_owned(), match &prop.value {
            Some(value) => Expr::lit_str(value.clone()),
            None => Expr::Lit(Lit::Bool(true)),
          })),
        }
        continue;
      }
      match prop.name.as_str() {
        "if" | "else-if" | "else" | "for" | "once" | "memo" | "cloak" => {}
        "on" => match self.on(prop) {
          Ok((event, index)) => attrs.push(Entry::Field(format!("{HANDLER_ATTR}{event}"), Expr::Lit(Lit::Int(index as i128)))),
          Err(residue) => {
            if !attrs.iter().any(|e| matches!(e, Entry::Field(n, _) if n == UNLOWERED_ATTR)) {
              attrs.push(Entry::Field(UNLOWERED_ATTR.to_owned(), Expr::lit_str(format!("{}:{}: {}", residue.line, residue.column, residue.message))));
            }
          }
        },
        "bind" => {
          if prop.modifiers.iter().any(|m| m == "prop") {
            return Err(self.at(prop.line, prop.column, "`.prop`, which sets a property the markup never shows"));
          }
          let Some(exp) = &prop.exp else { return Err(self.at(prop.line, prop.column, "`v-bind` without a value")) };
          let Some(arg) = &prop.arg else {
            let value = self.expr_at(exp, prop.exp_line, prop.exp_column)?;
            attrs.push(Entry::Spread(value));
            continue;
          };
          let value = self.expr_at(exp, prop.exp_line, prop.exp_column)?;
          if !prop.arg_static {
            let name = self.expr_at(arg, prop.line, prop.column)?;
            attrs.push(Entry::Computed(name, value));
            continue;
          }
          match arg.as_str() {
            "class" => {
              let mut items = vec![Entry::Item(value)];
              if let Some(held) = &static_class {
                items.push(Entry::Item(Expr::lit_str(held.clone())));
              }
              attrs.push(Entry::Field("class".to_owned(), Expr::Array(items)));
            }
            "style" => {
              styles.push(value);
              style_at.get_or_insert_with(|| {
                attrs.push(Entry::Field("style".to_owned(), Expr::Lit(Lit::Null)));
                attrs.len() - 1
              });
            }
            "key" | "ref" => {}
            "is" => return Err(self.at(prop.line, prop.column, "`:is`, a tag chosen at run time")),
            "value" if node.tag == "textarea" => return Err(self.at(prop.line, prop.column, "`:value` on a `<textarea>`, which Vue writes as its content")),
            other => {
              let (name, boolean) = attr_name(other, custom);
              let value = bound_attr(boolean, value);
              attrs.push(Entry::Field(name, value));
            }
          }
        }
        "html" => {
          let Some(exp) = &prop.exp else { return Err(self.at(prop.line, prop.column, "`v-html` without a value")) };
          let value = self.expr_at(exp, prop.exp_line, prop.exp_column)?;
          attrs.push(Entry::Field(RAW_ATTR.to_owned(), value));
        }
        "text" => {
          let Some(exp) = &prop.exp else { return Err(self.at(prop.line, prop.column, "`v-text` without a value")) };
          text = Some(Tmpl::Expr(self.expr_at(exp, prop.exp_line, prop.exp_column)?));
        }
        "show" => {
          let Some(exp) = &prop.exp else { return Err(self.at(prop.line, prop.column, "`v-show` without a condition")) };
          let cond = self.expr_at(exp, prop.exp_line, prop.exp_column)?;
          let hidden = Expr::Object(vec![Entry::Field("display".to_owned(), Expr::lit_str("none"))]);
          styles.push(Expr::Ternary(Box::new(cond), Box::new(Expr::Lit(Lit::Null)), Box::new(hidden)));
          style_at.get_or_insert_with(|| {
            attrs.push(Entry::Field("style".to_owned(), Expr::Lit(Lit::Null)));
            attrs.len() - 1
          });
        }
        "model" => {
          let Some(exp) = &prop.exp else { return Err(self.at(prop.line, prop.column, "`v-model` without a binding")) };
          let model = self.expr_at(exp, prop.exp_line, prop.exp_column)?;
          let kind = node.props.iter().find(|p| p.prop == "attribute" && p.name == "type").and_then(|p| p.value.clone());
          if node.props.iter().any(|p| p.binds("type")) {
            return Err(self.at(prop.line, prop.column, "`v-model` on an input whose `type` is bound"));
          }
          match (node.tag.as_str(), kind.as_deref()) {
            ("input", Some("checkbox")) => {
              let own = self.own_value(node)?.unwrap_or(Expr::Lit(Lit::Null));
              attrs.push(Entry::Field("checked".to_owned(), bound_attr(true, Expr::Builtin { name: Builtin::Checked, args: vec![model, own] })));
            }
            ("input", Some("radio")) => {
              let Some(own) = self.own_value(node)? else { return Err(self.at(prop.line, prop.column, "a radio's `v-model` without a `value`")) };
              attrs.push(Entry::Field("checked".to_owned(), bound_attr(true, Expr::Builtin { name: Builtin::LooseMatch, args: vec![model, own] })));
            }
            ("input", _) => attrs.push(Entry::Field("value".to_owned(), bound_attr(false, model))),
            ("textarea", _) => text = Some(Tmpl::Expr(model)),
            ("select", _) => select_model = Some(model),
            (tag, _) => return Err(self.at(prop.line, prop.column, format!("`v-model` on `<{tag}>`"))),
          }
        }
        "slot" => return Err(self.at(prop.line, prop.column, "`v-slot` on an element")),
        "pre" => return Err(self.at(prop.line, prop.column, "`v-pre`")),
        other => return Err(self.at(prop.line, prop.column, format!("`v-{other}`, a directive the build does not read"))),
      }
    }
    if let Some(at) = style_at {
      attrs[at] = Entry::Field("style".to_owned(), Expr::Array(styles.into_iter().map(Entry::Item).collect()));
    }
    if node.tag == "option" {
      if let (Some(model), Some(own)) = (self.select_model.clone(), self.own_value(node)?) {
        attrs.push(Entry::Field("selected".to_owned(), bound_attr(true, Expr::Builtin { name: Builtin::LooseMatch, args: vec![model, own] })));
      }
    }
    if let Some(scope) = &self.described.scope {
      attrs.push(Entry::Field(scope.clone(), Expr::Lit(Lit::Bool(true))));
    }
    let inner = match select_model {
      Some(model) => Some(model),
      None if node.tag == "select" => None,
      None => self.select_model.clone(),
    };
    let outer = std::mem::replace(&mut self.select_model, inner);
    let children = match text {
      Some(text) => Ok(vec![text]),
      None => self.children(&node.children),
    };
    self.select_model = outer;
    Ok(Tmpl::Element { tag: node.tag.clone(), attrs, children: children? })
  }
}

/// A handler's walk: the patch and statements, plus each state name written so far with the `let` holding its latest value, which later reads see.
#[derive(Default)]
struct VueWalk {
  walk: HandlerWalk,
  written: Vec<(String, String)>,
  values: usize,
}

impl VueLowerer<'_, '_> {
  /// `@event` on an element as a lowered handler: its event and index. A handler is a setup function's name, an arrow or statements over `$event`; its statements are `const`s, branches, writes to a `ref` or a store, calls to setup functions and calls to actions.
  fn on(&mut self, prop: &Prop) -> Lowered<(String, usize)> {
    let event = match (&prop.arg, prop.arg_static) {
      (Some(arg), true) => arg.to_ascii_lowercase(),
      _ => return Err(self.at(prop.line, prop.column, "`v-on` without an event name written out")),
    };
    if let Some(modifier) = prop.modifiers.iter().find(|m| !matches!(m.as_str(), "prevent" | "stop")) {
      return Err(self.at(prop.line, prop.column, format!("`.{modifier}` on `@{event}`, a modifier the build does not lower")));
    }
    let Some(exp) = &prop.exp else { return Err(self.at(prop.line, prop.column, format!("`@{event}` without a handler"))) };
    let expr = self.parsed_at(exp, prop.exp_line, prop.exp_column).map_err(|message| self.at(prop.exp_line, prop.exp_column, format!("`{}`: {message}", exp.trim())))?;
    let hoisting = self.lowerer.hoisting.take();
    let was_handler = std::mem::replace(&mut self.lowerer.in_handler, true);
    let depth = self.lowerer.scope.len();
    let result = self.on_body(&expr);
    self.lowerer.scope.truncate(depth);
    self.lowerer.hoisting = hoisting;
    self.lowerer.in_handler = was_handler;
    let body = result?;
    self.handlers.push(Handler { event: event.clone(), body });
    Ok((event, self.handlers.len() - 1))
  }

  fn on_body(&mut self, expr: &js::Expression) -> Lowered<Vec<Stmt>> {
    let mut walk = VueWalk::default();
    let event = || vec![Expr::Var("$event".to_owned())];
    match unwrap_types(expr) {
      js::Expression::ArrowFunctionExpression(arrow) => self.handler_fn(&crate::params_of(&arrow.params), arrow_body(arrow), event(), &mut walk)?,
      js::Expression::FunctionExpression(f) => {
        let Some(body) = &f.body else { return Err(self.lowerer.residue(f.span, "a handler without a body")) };
        self.handler_fn(&crate::params_of(&f.params), FunctionBody::Block(&body.statements), event(), &mut walk)?
      }
      js::Expression::Identifier(id) if self.handler_fns.contains_key(id.name.as_str()) => self.call_setup(id.name.as_str(), event(), id.span, &mut walk)?,
      other => {
        self.lowerer.scope.push(("$event".to_owned(), Expr::Var("$event".to_owned())));
        self.handler_stmt(other, &mut walk)?;
      }
    }
    if walk.walk.patch.is_empty() && !holds_act(&walk.walk.out) {
      return Err(self.lowerer.residue(expr.span(), "a handler that sets no state and calls no action"));
    }
    walk.walk.out.push(Stmt::Return(Expr::Object(walk.walk.patch)));
    Ok(walk.walk.out)
  }

  /// A function's body with its parameters bound to `args`, in the scope that holds it.
  fn handler_fn(&mut self, params: &[crate::Param], body: FunctionBody<'_>, args: Vec<Expr>, walk: &mut VueWalk) -> Lowered<()> {
    let depth = self.lowerer.scope.len();
    for (param, arg) in params.iter().zip(args.into_iter().chain(std::iter::repeat(Expr::Lit(Lit::Null)))) {
      let Some(id) = param.ident() else { return Err(self.lowerer.residue(param.span, "a handler parameter that is not a name")) };
      self.lowerer.scope.push((id.name.to_string(), arg));
    }
    let result = match body {
      FunctionBody::Expr(e) => self.handler_stmt(e, walk),
      FunctionBody::Block(stmts) => self.handler_block(stmts, walk).map(|_| ()),
    };
    self.lowerer.scope.truncate(depth);
    self.rebind(walk);
    result
  }

  /// A setup function inlined: its body reads the script's scope, with what the handler wrote so far.
  fn call_setup(&mut self, name: &str, args: Vec<Expr>, span: oxc_span::Span, walk: &mut VueWalk) -> Lowered<()> {
    if self.calling.iter().any(|c| c == name) {
      return Err(self.lowerer.residue(span, format!("`{name}` calls itself")));
    }
    let (params, body) = self.handler_fns.get(name).cloned().expect("a setup function");
    let outer = std::mem::replace(&mut self.lowerer.scope, self.script_scope.clone());
    self.rebind(walk);
    self.calling.push(name.to_owned());
    let result = self.handler_fn(&params, body, args, walk);
    self.calling.pop();
    self.lowerer.scope = outer;
    self.rebind(walk);
    result
  }

  /// Binds each written state name to its latest value, as a holder where the scope reads it through `.value`.
  fn rebind(&mut self, walk: &VueWalk) {
    for (state, value) in &walk.written {
      let expr = match self.bound(state) {
        Some(bound) if is_holder(bound) => Self::holder(value),
        _ => Expr::Var(value.clone()),
      };
      self.lowerer.scope.push((state.clone(), expr));
    }
  }

  fn bound(&self, name: &str) -> Option<&Expr> {
    self.lowerer.scope.iter().rev().find(|(n, _)| n == name).map(|(_, e)| e)
  }

  /// The state an assignment target writes: a `ref` by its name where the scope unwraps it, `x.value` where the scope holds it.
  fn target_state(&self, target: &js::Expression, walk: &VueWalk) -> Option<String> {
    let (name, held) = match unwrap_types(target) {
      js::Expression::Identifier(id) => (id.name.to_string(), false),
      m_expr if m_expr.is_member_expression() => { let m = m_expr.as_member_expression().expect("matched as a member"); match (m.object(), crate::syntax::prop(m)) {
        (js::Expression::Identifier(id), crate::syntax::MemberProp::Ident(prop)) if prop.name.as_str() == "value" => (id.name.to_string(), true),
        _ => return None,
      } },
      _ => return None,
    };
    if !self.state.contains(&name) {
      return None;
    }
    let latest = walk.written.iter().find(|(s, _)| *s == name).map_or(name.as_str(), |(_, v)| v.as_str());
    let reads = match self.bound(&name)? {
      Expr::Object(entries) if held => match entries.as_slice() {
        [Entry::Field(field, Expr::Var(v))] if field == "value" => v,
        _ => return None,
      },
      Expr::Var(v) if !held => v,
      _ => return None,
    };
    (reads == latest).then_some(name)
  }

  fn write(&mut self, state: String, value: Expr, walk: &mut VueWalk) {
    walk.walk.set(state.clone(), value);
    let Some(Entry::Field(_, held)) = walk.walk.patch.iter_mut().find(|e| matches!(e, Entry::Field(n, _) if *n == state)) else { return };
    walk.values += 1;
    let name = format!("{state}$v{}", walk.values);
    let expr = std::mem::replace(held, Expr::Var(name.clone()));
    walk.walk.out.push(Stmt::Let { name: name.clone(), expr });
    let shape = self.bound(&state).is_some_and(is_holder);
    walk.written.retain(|(s, _)| *s != state);
    walk.written.push((state.clone(), name.clone()));
    self.lowerer.scope.push((state, if shape { Self::holder(&name) } else { Expr::Var(name) }));
  }

  fn handler_block(&mut self, stmts: &[js::Statement], walk: &mut VueWalk) -> Lowered<bool> {
    for stmt in stmts {
      match stmt {
        js::Statement::ExpressionStatement(e) => self.handler_stmt(&e.expression, walk)?,
        js::Statement::VariableDeclaration(var) => {
          for decl in &var.declarations {
            let js::BindingPattern::BindingIdentifier(name) = &decl.id else { return Err(self.lowerer.residue(decl.span, "a destructuring in a handler")) };
            let init = decl.init.as_ref().ok_or_else(|| self.lowerer.residue(decl.span, "a declaration without a value"))?;
            let expr = self.lowerer.expr(init)?;
            let local = name.name.to_string();
            walk.walk.locals += 1;
            let bound = format!("{local}${}", walk.walk.locals);
            let expr = match &walk.walk.reach {
              None => expr,
              Some(reach) => Expr::Ternary(Box::new(reach.clone()), Box::new(expr), Box::new(Expr::Lit(Lit::Null))),
            };
            self.lowerer.scope.push((local, Expr::Var(bound.clone())));
            walk.walk.out.push(Stmt::Let { name: bound, expr });
          }
        }
        js::Statement::ReturnStatement(r) if r.argument.is_none() => return Ok(true),
        js::Statement::IfStatement(branch) => self.handler_if(branch, walk)?,
        js::Statement::BlockStatement(block) => {
          let depth = self.lowerer.scope.len();
          let returned = self.handler_block(&block.body, walk);
          self.lowerer.scope.truncate(depth);
          self.rebind(walk);
          if returned? {
            return Ok(true);
          }
        }
        other => return Err(self.lowerer.residue(other.span(), "a statement a handler cannot hold; a handler is `const`s, branches, writes to a `ref` or a store, calls to setup functions and calls to actions")),
      }
    }
    Ok(false)
  }

  fn handler_if(&mut self, branch: &js::IfStatement, walk: &mut VueWalk) -> Lowered<()> {
    let cond = self.lowerer.expr(&branch.test)?;
    let outer = walk.walk.reach.clone();
    let depth = self.lowerer.scope.len();
    walk.walk.reach = Some(reach_under(&outer, cond.clone()));
    let then_returned = self.handler_branch(&branch.consequent, walk);
    self.lowerer.scope.truncate(depth);
    self.rebind(walk);
    let then_returned = then_returned?;
    let mut else_returned = false;
    if let Some(alt) = &branch.alternate {
      walk.walk.reach = Some(reach_under(&outer, Expr::Not(Box::new(cond.clone()))));
      let returned = self.handler_branch(alt, walk);
      self.lowerer.scope.truncate(depth);
      self.rebind(walk);
      else_returned = returned?;
    }
    walk.walk.reach = match (then_returned, else_returned) {
      (false, false) => outer,
      (true, false) => Some(reach_under(&outer, Expr::Not(Box::new(cond)))),
      (false, true) => Some(reach_under(&outer, cond)),
      (true, true) => Some(Expr::Lit(Lit::Bool(false))),
    };
    Ok(())
  }

  fn handler_branch(&mut self, stmt: &js::Statement, walk: &mut VueWalk) -> Lowered<bool> {
    match stmt {
      js::Statement::BlockStatement(block) => self.handler_block(&block.body, walk),
      other => self.handler_block(std::slice::from_ref(other), walk),
    }
  }

  fn handler_stmt(&mut self, e: &js::Expression, walk: &mut VueWalk) -> Lowered<()> {
    match e {
      js::Expression::ParenthesizedExpression(p) => self.handler_stmt(&p.expression, walk),
      js::Expression::UnaryExpression(u) if u.operator == js::UnaryOperator::Void => self.handler_stmt(&u.argument, walk),
      js::Expression::AwaitExpression(a) => self.handler_stmt(&a.argument, walk),
      js::Expression::SequenceExpression(seq) => seq.expressions.iter().try_for_each(|e| self.handler_stmt(e, walk)),
      js::Expression::AssignmentExpression(assign) => {
        let b = self.lowerer.build();
        let target = match &assign.left {
          js::AssignmentTarget::AssignmentTargetIdentifier(id) => js::Expression::Identifier(b.boxed(b.copy(&**id))),
          other => match other.as_member_expression() {
            Some(m) => js::Expression::from(b.copy(m)),
            None => return Err(self.lowerer.residue(assign.span, "an assignment a handler cannot make")),
          },
        };
        let target = b.alloc(target);
        let Some(state) = self.target_state(&target, walk) else {
          return Err(self.lowerer.residue(assign.span, "an assignment to something other than a `ref` or a store this component holds"));
        };
        let value = match crate::syntax::compound(b, assign.operator, b.copy(target), b.copy(&assign.right), assign.span) {
          None => self.lowerer.expr(&assign.right)?,
          Some(combined) => self.lowerer.expr(&combined)?,
        };
        self.write(state, value, walk);
        Ok(())
      }
      js::Expression::UpdateExpression(update) => {
        let b = self.lowerer.build();
        let target = match &update.argument {
          js::SimpleAssignmentTarget::AssignmentTargetIdentifier(id) => js::Expression::Identifier(b.boxed(b.copy(&**id))),
          other => match other.as_member_expression() {
            Some(m) => js::Expression::from(b.copy(m)),
            None => return Err(self.lowerer.residue(update.span, "an update to something other than a `ref` or a store this component holds")),
          },
        };
        let target = b.alloc(target);
        let Some(state) = self.target_state(target, walk) else {
          return Err(self.lowerer.residue(update.span, "an update to something other than a `ref` or a store this component holds"));
        };
        let op = match update.operator {
          js::UpdateOperator::Increment => js::BinaryOperator::Addition,
          js::UpdateOperator::Decrement => js::BinaryOperator::Subtraction,
        };
        let value = self.lowerer.expr(&b.binary(b.copy(target), op, b.number(1.0, update.span), update.span))?;
        self.write(state, value, walk);
        Ok(())
      }
      js::Expression::CallExpression(call) => {
        let callee = &call.callee;
        match unwrap_types(callee) {
          js::Expression::Identifier(id) => {
            let name = id.name.to_string();
            if self.handler_fns.contains_key(&name) {
              let args = call.arguments.iter().map(|a| self.lowerer.expr(crate::syntax::arg_expr(a))).collect::<Lowered<Vec<_>>>()?;
              return self.call_setup(&name, args, call.span, walk);
            }
            if let Some(action) = action_alias_of(self.lowerer.parsed, &name) {
              let input = match call.arguments.first() {
                Some(arg) => self.lowerer.expr(crate::syntax::arg_expr(arg))?,
                None => Expr::Object(Vec::new()),
              };
              walk.walk.act(action, input);
              return Ok(());
            }
            Err(self.lowerer.residue(id.span, format!("a call to `{name}`, which is not an action or a function this component declares")))
          }
          m_expr if m_expr.is_member_expression() => {
let m = m_expr.as_member_expression().expect("matched as a member");
            let method = match crate::syntax::prop(m) {
              crate::syntax::MemberProp::Ident(i) => i.name.to_string(),
              _ => String::new(),
            };
            if method == "preventDefault" || method == "stopPropagation" {
              return Ok(());
            }
            if let Some(action) = generated_action_of(self.lowerer.parsed, callee) {
              let input = match call.arguments.first() {
                Some(arg) => self.lowerer.expr(crate::syntax::arg_expr(arg))?,
                None => Expr::Object(Vec::new()),
              };
              walk.walk.act(action, input);
              return Ok(());
            }
            Err(self.lowerer.residue(call.span, format!("`.{method}()` in a handler; a handler is `const`s, branches, writes to a `ref` or a store, calls to setup functions and calls to actions")))
          }
          other => Err(self.lowerer.residue(other.span(), "a call a handler cannot make")),
        }
      }
      other => Err(self.lowerer.residue(other.span(), "a statement a handler cannot hold; a handler is `const`s, branches, writes to a `ref` or a store, calls to setup functions and calls to actions")),
    }
  }
}

fn is_holder(expr: &Expr) -> bool {
  matches!(expr, Expr::Object(entries) if matches!(entries.as_slice(), [Entry::Field(field, _)] if field == "value"))
}

enum Branch {
  If(Expr),
  ElseIf(Expr),
  Else,
}

/// The attribute a bound name prints as and whether Vue treats it as a
/// boolean. On an ordinary element Vue maps the few camelCase spellings it
/// knows and lowercases the rest to decide that; a boolean prints under the
/// mapped name and anything else as written. A custom element's attributes
/// are taken as given.
fn attr_name(arg: &str, custom: bool) -> (String, bool) {
  if custom {
    return (arg.to_owned(), false);
  }
  let mapped = match arg {
    "className" => "class".to_owned(),
    "htmlFor" => "for".to_owned(),
    "httpEquiv" => "http-equiv".to_owned(),
    "acceptCharset" => "accept-charset".to_owned(),
    other => other.to_ascii_lowercase(),
  };
  match BOOLEAN.contains(&mapped.as_str()) {
    true => (mapped, true),
    false => (arg.to_owned(), false),
  }
}

/// A bound value as Vue prints it: a boolean attribute is present when the
/// value is truthy or the empty string; any other attribute takes the value's
/// text and is absent for `null`.
fn bound_attr(boolean: bool, value: Expr) -> Expr {
  if boolean {
    let empty = Expr::Compare(CompareOp::Eq, Box::new(Expr::Str(Box::new(value.clone()))), Box::new(Expr::lit_str("")));
    let present = Expr::Logic(LogicOp::Or, Box::new(value), Box::new(empty));
    return Expr::Ternary(Box::new(present), Box::new(Expr::Lit(Lit::Bool(true))), Box::new(Expr::Lit(Lit::Null)));
  }
  let absent = Expr::Builtin { name: Builtin::IsNullish, args: vec![value.clone()] };
  Expr::Ternary(Box::new(absent), Box::new(Expr::Lit(Lit::Null)), Box::new(Expr::Str(Box::new(value))))
}

/// A static `style` as Vue's `parseStringStyle` reads it: declarations
/// split on `;` outside parentheses, each `name:value` trimmed.
fn parse_style(text: &str) -> Vec<(String, String)> {
  let mut out = Vec::new();
  let mut depth = 0usize;
  let mut start = 0;
  let mut pieces: Vec<&str> = Vec::new();
  for (i, b) in text.bytes().enumerate() {
    match b {
      b'(' => depth += 1,
      b')' => depth = depth.saturating_sub(1),
      b';' if depth == 0 => {
        pieces.push(&text[start..i]);
        start = i + 1;
      }
      _ => {}
    }
  }
  pieces.push(&text[start..]);
  for piece in pieces {
    let Some((name, value)) = piece.split_once(':') else { continue };
    let (name, value) = (name.trim(), value.trim());
    if !name.is_empty() {
      out.push((name.to_owned(), value.to_owned()));
    }
  }
  out
}

/// Puts `branch` at the end of a `v-if` chain; false when the chain already ends in a `v-else`.
fn attach(chain: &mut Tmpl, branch: Tmpl) -> bool {
  let Tmpl::If { r#else, .. } = chain else { return false };
  match r#else {
    None => {
      *r#else = Some(Box::new(branch));
      true
    }
    Some(next) => attach(next, branch),
  }
}

/// `v-for`'s two halves: the aliases before `in` or `of`, parentheses
/// stripped and the source after it.
fn for_parts(exp: &str) -> Option<(&str, &str)> {
  let trimmed = exp.trim();
  let (lhs, rhs) = [" in ", " of "].iter().filter_map(|word| trimmed.find(word).map(|at| (&trimmed[..at], &trimmed[at + word.len()..]))).min_by_key(|(lhs, _)| lhs.len())?;
  let lhs = lhs.trim();
  let lhs = lhs.strip_prefix('(').and_then(|l| l.strip_suffix(')')).unwrap_or(lhs);
  let rhs = rhs.trim();
  (!lhs.is_empty() && !rhs.is_empty()).then_some((lhs, rhs))
}

/// The expression under the TypeScript forms that change nothing at run time.
fn unwrap_types<'e>(expr: &'e js::Expression<'e>) -> &'e js::Expression<'e> {
  match expr {
    js::Expression::TSAsExpression(a) => unwrap_types(&a.expression),
    js::Expression::TSNonNullExpression(a) => unwrap_types(&a.expression),
    js::Expression::TSSatisfiesExpression(a) => unwrap_types(&a.expression),
    js::Expression::TSTypeAssertion(a) => unwrap_types(&a.expression),
    js::Expression::ParenthesizedExpression(p) => unwrap_types(&p.expression),
    other => other,
  }
}

/// The prop Vue passes a listener for `event` under: `on` and the event camel-cased with its first letter raised.
fn handler_key(event: &str) -> String {
  let camel = camel(event);
  let mut chars = camel.chars();
  match chars.next() {
    Some(first) => format!("on{}{}", first.to_uppercase(), chars.as_str()),
    None => "on".to_owned(),
  }
}

/// The names the `@event` handlers on child components write, which a child may run while it sets up.
fn component_handler_writes(parsed_module: &crate::Parsed, nodes: &[Node]) -> Vec<String> {
  let mut out = Vec::new();
  for node in nodes {
    if node.kind == 1 {
      for prop in node.props.iter().filter(|p| p.prop == "directive" && p.name == "on") {
        let Some(exp) = &prop.exp else { continue };
        let Ok(parsed) = parsed_module.parse_expr_at(exp, prop.exp_line, prop.exp_column) else { continue };
        let stmt = crate::syntax::Build::new(parsed_module.arena()).expr_stmt(parsed);
        for name in crate::component::written_names(std::slice::from_ref(&stmt), true) {
          if !out.contains(&name) {
            out.push(name);
          }
        }
      }
    }
    for name in component_handler_writes(parsed_module, &node.children) {
      if !out.contains(&name) {
        out.push(name);
      }
    }
  }
  out
}
