//! Literal zod schemas as types under `schemas/`. A schema with no check beyond its shape becomes a TypeScript interface and one with checks becomes a JSON Schema file, whose limits the host holds. `Schema.parse(await response.json())` becomes the read FSR checks, `(await response.json()) as T`, and `z.infer<typeof Schema>` becomes `T`. A schema the pass cannot write whole is left with a note. So is one used any other way.

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, BindingPattern, Expression, ImportDeclarationSpecifier, Statement};
use oxc_ast_visit::{walk, Visit};
use oxc_span::{GetSpan, Span};
use serde_json::{json, Map, Value as Json};

use crate::edit::Edits;
use crate::items::{import_text, line_range, local, tidy};
use crate::syntax::{argument, export_ident, import_specifiers, is_script, key_value, lossy, parse, Parsed};
use crate::{Pass, Report, Tree};

const PACKAGE: &str = "zod";

/// Where a body imports the types of the JSON Schema files from.
const GENERATED: &str = "@generated/schemas";

pub(crate) struct Zod;

enum Kind {
  Text,
  Number,
  Bool,
  List(Box<Shape>),
  Object(Vec<(String, Shape)>),
}

/// One zod schema: its kind, the JSON Schema keywords its checks come to and whether it may be left out or null.
struct Shape {
  kind: Kind,
  keywords: Vec<(&'static str, Json)>,
  optional: bool,
  nullable: bool,
  /// Whether a check carried a message of its own, which no type keeps.
  messages: bool,
}

impl Shape {
  fn of(kind: Kind) -> Self {
    Self { kind, keywords: Vec::new(), optional: false, nullable: false, messages: false }
  }

  fn with(mut self, keyword: &'static str, value: Json) -> Self {
    self.keywords.retain(|(held, _)| *held != keyword);
    self.keywords.push((keyword, value));
    self
  }

  fn limited(&self) -> bool {
    !self.keywords.is_empty()
      || match &self.kind {
        Kind::List(item) => item.limited(),
        Kind::Object(fields) => fields.iter().any(|(_, field)| field.limited()),
        _ => false,
      }
  }

  fn messages(&self) -> bool {
    self.messages
      || match &self.kind {
        Kind::List(item) => item.messages(),
        Kind::Object(fields) => fields.iter().any(|(_, field)| field.messages()),
        _ => false,
      }
  }

  fn json_schema(&self) -> Json {
    let mut out = Map::new();
    let kind = match &self.kind {
      Kind::Text => "string",
      Kind::Number => "number",
      Kind::Bool => "boolean",
      Kind::List(_) => "array",
      Kind::Object(_) => "object",
    };
    out.insert("type".to_owned(), if self.nullable { json!([kind, "null"]) } else { json!(kind) });
    match &self.kind {
      Kind::List(item) => {
        out.insert("items".to_owned(), item.json_schema());
      }
      Kind::Object(fields) => {
        let required: Vec<&str> = fields.iter().filter(|(_, field)| !field.optional).map(|(name, _)| name.as_str()).collect();
        if !required.is_empty() {
          out.insert("required".to_owned(), json!(required));
        }
        out.insert("properties".to_owned(), Json::Object(fields.iter().map(|(name, field)| (name.clone(), field.json_schema())).collect()));
      }
      _ => {}
    }
    for (keyword, value) in &self.keywords {
      out.insert((*keyword).to_owned(), value.clone());
    }
    Json::Object(out)
  }

  /// The TypeScript type of a shape with no limits. An object under `name` is written into `interfaces` and named.
  fn typescript(&self, name: &str, interfaces: &mut Vec<String>) -> String {
    let ty = match &self.kind {
      Kind::Text => "string".to_owned(),
      Kind::Number => "number".to_owned(),
      Kind::Bool => "boolean".to_owned(),
      Kind::List(item) => {
        let item = item.typescript(&format!("{name}Item"), interfaces);
        if item.contains(' ') {
          format!("({item})[]")
        } else {
          format!("{item}[]")
        }
      }
      Kind::Object(fields) => {
        let at = interfaces.len();
        interfaces.push(String::new());
        let mut text = format!("export interface {name} {{\n");
        for (field, shape) in fields {
          let ty = shape.typescript(&format!("{name}{}", pascal(field)), interfaces);
          let key = if is_identifier(field) { field.clone() } else { format!("{field:?}") };
          text.push_str(&format!("  {key}{}: {ty};\n", if shape.optional { "?" } else { "" }));
        }
        text.push_str("}\n");
        interfaces[at] = text;
        name.to_owned()
      }
    };
    if self.nullable {
      format!("{ty} | null")
    } else {
      ty
    }
  }
}

fn is_identifier(name: &str) -> bool {
  name.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '$') && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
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

/// `CreateTodoInput` as `create-todo-input`.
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

fn bare<'b, 'a>(mut expr: &'b Expression<'a>) -> &'b Expression<'a> {
  while let Expression::ParenthesizedExpression(inner) = expr {
    expr = &inner.expression;
  }
  expr
}

fn number(expr: &Expression) -> Option<f64> {
  match bare(expr) {
    Expression::NumericLiteral(n) => Some(n.value),
    Expression::UnaryExpression(unary) if unary.operator == oxc_syntax::operator::UnaryOperator::UnaryNegation => number(&unary.argument).map(|n| -n),
    _ => None,
  }
}

fn finite(value: f64) -> Json {
  if value.fract() == 0.0 && value.abs() < 9e15 {
    json!(value as i64)
  } else {
    json!(value)
  }
}

struct Reader<'t> {
  z: &'t str,
  text: &'t str,
}

impl Reader<'_> {
  fn is_z(&self, expr: &Expression) -> bool {
    match bare(expr) {
      Expression::Identifier(id) => id.name == self.z,
      Expression::StaticMemberExpression(member) => member.property.name == "coerce" && self.is_z(&member.object),
      _ => false,
    }
  }

  /// The shape `expr` builds. `Err` is what in it no type can say.
  fn shape(&self, expr: &Expression) -> Result<Shape, String> {
    let Expression::CallExpression(call) = bare(expr) else { return Err("something other than a call of zod".to_owned()) };
    let Expression::StaticMemberExpression(callee) = bare(&call.callee) else { return Err("something other than a call of zod".to_owned()) };
    let name = callee.property.name.as_str();
    let args: Vec<&Expression> = call.arguments.iter().map(argument).collect();
    if self.is_z(&callee.object) {
      return self.base(name, &args);
    }
    let inner = self.shape(&callee.object)?;
    self.checked(inner, name, &args)
  }

  fn base(&self, name: &str, args: &[&Expression]) -> Result<Shape, String> {
    Ok(match (name, args) {
      ("string", []) => Shape::of(Kind::Text),
      ("number", []) => Shape::of(Kind::Number),
      ("int", []) => Shape::of(Kind::Number).with("multipleOf", json!(1)),
      ("boolean", []) => Shape::of(Kind::Bool),
      ("email", []) => Shape::of(Kind::Text).with("format", json!("email")),
      ("url", []) => Shape::of(Kind::Text).with("format", json!("uri")),
      ("uuid", []) => Shape::of(Kind::Text).with("format", json!("uuid")),
      ("array", [item]) => Shape::of(Kind::List(Box::new(self.shape(item)?))),
      ("enum", [values]) => {
        let Expression::ArrayExpression(list) = bare(values) else { return Err("`z.enum` of something other than a list of strings".to_owned()) };
        let mut cases = Vec::new();
        for element in &list.elements {
          let js::ArrayExpressionElement::StringLiteral(case) = element else { return Err("`z.enum` of something other than a list of strings".to_owned()) };
          cases.push(escaped(&lossy(case.value)));
        }
        Shape::of(Kind::Text).with("pattern", json!(format!("^(?:{})$", cases.join("|"))))
      }
      ("object", [fields]) => {
        let Expression::ObjectExpression(object) = bare(fields) else { return Err("`z.object` of something other than an object written out".to_owned()) };
        let mut out = Vec::new();
        for property in &object.properties {
          let Some((key, value)) = key_value(property) else { return Err("a spread or a computed key in `z.object`".to_owned()) };
          out.push((key.to_owned(), self.shape(value).map_err(|why| format!("{why} in `{key}`"))?));
        }
        Shape::of(Kind::Object(out))
      }
      _ => return Err(format!("`z.{name}`")),
    })
  }

  /// `shape` after the check or the modifier `.name(args)`. A second argument is a message.
  fn checked(&self, mut shape: Shape, name: &str, args: &[&Expression]) -> Result<Shape, String> {
    let unknown = || Err(format!("`.{name}()`"));
    let (first, message) = match args {
      [] => (None, false),
      [first] => (Some(*first), false),
      [first, _] => (Some(*first), true),
      _ => return unknown(),
    };
    let count = first.and_then(number).filter(|n| *n >= 0.0 && n.fract() == 0.0);
    let amount = first.and_then(number);
    let only_message = first.is_some_and(|first| matches!(bare(first), Expression::StringLiteral(_) | Expression::ObjectExpression(_))) && !message;
    let none = first.is_none() || only_message;
    let described = name == "describe";
    shape.messages |= !described && (message || only_message);
    let shape = match (name, &shape.kind) {
      ("optional", _) if first.is_none() => {
        shape.optional = true;
        shape
      }
      ("nullable", _) if first.is_none() => {
        shape.nullable = true;
        shape
      }
      ("nullish", _) if first.is_none() => {
        shape.optional = true;
        shape.nullable = true;
        shape
      }
      ("describe", _) if described && none => shape,
      ("min", Kind::Text) => shape.with("minLength", json!(count.ok_or("`.min()` of something other than a number")? as u64)),
      ("max", Kind::Text) => shape.with("maxLength", json!(count.ok_or("`.max()` of something other than a number")? as u64)),
      ("length", Kind::Text) => {
        let length = json!(count.ok_or("`.length()` of something other than a number")? as u64);
        shape.with("minLength", length.clone()).with("maxLength", length)
      }
      ("nonempty", Kind::Text) if none => shape.with("minLength", json!(1)),
      ("email", Kind::Text) if none => shape.with("format", json!("email")),
      ("url", Kind::Text) if none => shape.with("format", json!("uri")),
      ("uuid", Kind::Text) if none => shape.with("format", json!("uuid")),
      ("datetime", Kind::Text) if first.is_none() => shape.with("format", json!("date-time")),
      ("date", Kind::Text) if none => shape.with("format", json!("date")),
      ("regex", Kind::Text) => {
        let Some(Expression::RegExpLiteral(regex)) = first.map(bare) else { return Err("`.regex()` of something other than a pattern written out".to_owned()) };
        let source = &self.text[regex.span.start as usize..regex.span.end as usize];
        let end = source.rfind('/').filter(|end| *end > 0).ok_or("`.regex()` of something other than a pattern written out")?;
        if end + 1 != source.len() {
          return Err(format!("`.regex()` with the flags `{}`, which a JSON Schema pattern has no place for", &source[end + 1..]));
        }
        shape.with("pattern", json!(&source[1..end]))
      }
      ("int", Kind::Number) if none => shape.with("multipleOf", json!(1)),
      ("min" | "gte", Kind::Number) => shape.with("minimum", finite(amount.ok_or("a range that is not a number written out")?)),
      ("max" | "lte", Kind::Number) => shape.with("maximum", finite(amount.ok_or("a range that is not a number written out")?)),
      ("gt", Kind::Number) => shape.with("exclusiveMinimum", finite(amount.ok_or("a range that is not a number written out")?)),
      ("lt", Kind::Number) => shape.with("exclusiveMaximum", finite(amount.ok_or("a range that is not a number written out")?)),
      ("positive", Kind::Number) if none => shape.with("exclusiveMinimum", json!(0)),
      ("nonnegative", Kind::Number) if none => shape.with("minimum", json!(0)),
      ("negative", Kind::Number) if none => shape.with("exclusiveMaximum", json!(0)),
      ("nonpositive", Kind::Number) if none => shape.with("maximum", json!(0)),
      ("multipleOf" | "step", Kind::Number) => shape.with("multipleOf", finite(amount.filter(|n| *n > 0.0).ok_or("a step that is not a number over zero")?)),
      ("finite", Kind::Number) if none => shape,
      ("min", Kind::List(_)) => shape.with("minItems", json!(count.ok_or("`.min()` of something other than a number")? as u64)),
      ("max", Kind::List(_)) => shape.with("maxItems", json!(count.ok_or("`.max()` of something other than a number")? as u64)),
      ("length", Kind::List(_)) => {
        let length = json!(count.ok_or("`.length()` of something other than a number")? as u64);
        shape.with("minItems", length.clone()).with("maxItems", length)
      }
      ("nonempty", Kind::List(_)) if none => shape.with("minItems", json!(1)),
      ("strict", Kind::Object(_)) if none => shape.with("additionalProperties", json!(false)),
      ("strip", Kind::Object(_)) if first.is_none() => shape,
      _ => return unknown(),
    };
    Ok(shape)
  }
}

/// `text` with every character a regular expression reads as syntax escaped.
fn escaped(text: &str) -> String {
  let mut out = String::new();
  for c in text.chars() {
    if "\\^$.*+?()[]{}|/-".contains(c) {
      out.push('\\');
    }
    out.push(c);
  }
  out
}

/// A schema a `const` holds: where it is declared and what it builds.
struct Declared {
  name: String,
  /// The function it is declared in, innermost last. Empty at the top of the module.
  within: Vec<Span>,
  /// The name of the function it is declared in, for a schema whose own name says nothing.
  function: Option<String>,
  statement: Span,
  line: usize,
  exported: bool,
  shape: Result<Shape, String>,
}

enum Use {
  /// `X.parse(await response.json())`: the call and its argument.
  Parse(Span, Span),
  /// `z.infer<typeof X>`.
  Infer(Span),
  /// `type T = z.infer<typeof X>`: the declaration and `T`.
  Alias(Span, String),
  Other(Span),
}

struct Scan<'t, 'a> {
  reader: Reader<'t>,
  parsed: &'t Parsed<'a>,
  functions: Vec<(Span, Option<String>)>,
  named: Option<String>,
  exported: bool,
  declared: Vec<Declared>,
  uses: Vec<(String, Vec<Span>, Use)>,
  /// Every place the module names `z`.
  z: Vec<Span>,
}

impl Scan<'_, '_> {
  fn within(&self) -> Vec<Span> {
    self.functions.iter().map(|(span, _)| *span).collect()
  }
}

fn fetched_json(expr: &Expression) -> bool {
  let Expression::AwaitExpression(awaited) = bare(expr) else { return false };
  let Expression::CallExpression(call) = bare(&awaited.argument) else { return false };
  matches!(bare(&call.callee), Expression::StaticMemberExpression(member) if member.property.name == "json") && call.arguments.is_empty()
}

impl<'a> Visit<'a> for Scan<'_, 'a> {
  fn visit_function(&mut self, function: &js::Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
    let name = function.id.as_ref().map(|id| id.name.to_string()).or_else(|| self.named.take());
    self.exported = false;
    self.functions.push((function.span, name));
    walk::walk_function(self, function, flags);
    self.functions.pop();
  }

  fn visit_arrow_function_expression(&mut self, arrow: &js::ArrowFunctionExpression<'a>) {
    let name = self.named.take();
    self.exported = false;
    self.functions.push((arrow.span, name));
    walk::walk_arrow_function_expression(self, arrow);
    self.functions.pop();
  }

  fn visit_export_declaration(&mut self, export: &js::ExportDeclaration<'a>) {
    self.exported = true;
    walk::walk_export_declaration(self, export);
    self.exported = false;
  }

  fn visit_variable_declaration(&mut self, declaration: &js::VariableDeclaration<'a>) {
    let exported = std::mem::take(&mut self.exported);
    if let [declarator] = declaration.declarations.as_slice() {
      if let (BindingPattern::BindingIdentifier(name), Some(init)) = (&declarator.id, &declarator.init) {
        let built = matches!(bare(init), Expression::CallExpression(call) if matches!(bare(&call.callee), Expression::StaticMemberExpression(_))) && self.roots_at_z(init);
        if built {
          let shape = self.reader.shape(init).and_then(|shape| match shape.kind {
            Kind::Object(_) if !shape.optional && !shape.nullable => Ok(shape),
            _ => Err("no object at its root".to_owned()),
          });
          self.declared.push(Declared { name: name.name.to_string(), within: self.within(), function: self.functions.iter().rev().find_map(|(_, name)| name.clone()), statement: declaration.span, line: self.parsed.line(declaration.span), exported, shape });
          self.z.extend(self.z_inside(init));
          return;
        }
        if matches!(bare(init), Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)) {
          self.named = Some(name.name.to_string());
        }
      }
    }
    walk::walk_variable_declaration(self, declaration);
    self.named = None;
  }

  fn visit_call_expression(&mut self, call: &js::CallExpression<'a>) {
    if let Expression::StaticMemberExpression(callee) = bare(&call.callee) {
      if let (Expression::Identifier(schema), "parse", [arg]) = (bare(&callee.object), callee.property.name.as_str(), call.arguments.as_slice()) {
        let arg = argument(arg);
        if fetched_json(arg) {
          self.uses.push((schema.name.to_string(), self.within(), Use::Parse(call.span, arg.span())));
          self.visit_expression(arg);
          return;
        }
      }
    }
    walk::walk_call_expression(self, call);
  }

  fn visit_ts_type_alias_declaration(&mut self, alias: &js::TSTypeAliasDeclaration<'a>) {
    let exported = std::mem::take(&mut self.exported);
    if let (js::TSType::TSTypeReference(reference), None) = (&alias.type_annotation, &alias.type_parameters) {
      if let Some((schema, z)) = self.inferred(reference) {
        let used = if exported { Use::Other(alias.span) } else { Use::Alias(alias.span, alias.id.name.to_string()) };
        self.uses.push((schema, self.within(), used));
        self.z.push(z);
        return;
      }
    }
    walk::walk_ts_type_alias_declaration(self, alias);
  }

  fn visit_ts_type_reference(&mut self, reference: &js::TSTypeReference<'a>) {
    match self.inferred(reference) {
      Some((schema, z)) => {
        self.uses.push((schema, self.within(), Use::Infer(reference.span)));
        self.z.push(z);
      }
      None => walk::walk_ts_type_reference(self, reference),
    }
  }

  fn visit_identifier_reference(&mut self, identifier: &js::IdentifierReference<'a>) {
    if identifier.name == self.reader.z {
      self.z.push(identifier.span);
    } else {
      self.uses.push((identifier.name.to_string(), self.within(), Use::Other(identifier.span)));
    }
  }
}

impl Scan<'_, '_> {
  /// The schema `z.infer<typeof X>` names and where it writes `z`. `z.output` and `z.input` read the same.
  fn inferred(&self, reference: &js::TSTypeReference) -> Option<(String, Span)> {
    let (js::TSTypeName::QualifiedName(qualified), Some(arguments)) = (&reference.type_name, &reference.type_arguments) else { return None };
    let of_z = matches!(&qualified.left, js::TSTypeName::IdentifierReference(left) if left.name == self.reader.z) && matches!(qualified.right.name.as_str(), "infer" | "output" | "input");
    match (of_z, arguments.params.as_slice()) {
      (true, [js::TSType::TSTypeQuery(query)]) => match &query.expr_name {
        js::TSTypeQueryExprName::IdentifierReference(schema) => Some((schema.name.to_string(), qualified.left.span())),
        _ => None,
      },
      _ => None,
    }
  }

  /// Whether the receiver chain of `expr` starts at `z`.
  fn roots_at_z(&self, expr: &Expression) -> bool {
    match bare(expr) {
      Expression::CallExpression(call) => match bare(&call.callee) {
        Expression::StaticMemberExpression(callee) => self.reader.is_z(&callee.object) || self.roots_at_z(&callee.object),
        _ => false,
      },
      _ => false,
    }
  }

  fn z_inside(&self, expr: &Expression) -> Vec<Span> {
    struct Names<'z> {
      z: &'z str,
      found: Vec<Span>,
    }
    impl<'a> Visit<'a> for Names<'_> {
      fn visit_identifier_reference(&mut self, identifier: &js::IdentifierReference<'a>) {
        if identifier.name == self.z {
          self.found.push(identifier.span);
        }
      }
    }
    let mut names = Names { z: self.reader.z, found: Vec::new() };
    names.visit_expression(expr);
    names.found
  }
}

/// The type a schema held in `name` is called: `TodoSchema` is `Todo`. A name that says nothing, `schema`, takes the function it is declared in: `createTodo` gives `CreateTodoInput`.
fn type_name(name: &str, function: Option<&str>) -> String {
  let stem = name.strip_suffix("Schema").or_else(|| name.strip_suffix("schema")).unwrap_or(name).trim_end_matches('_');
  match (pascal(stem), function) {
    (stem, _) if !stem.is_empty() && stem != "Schema" => stem,
    (_, Some(function)) => format!("{}Input", pascal(function)),
    _ => "Schema".to_owned(),
  }
}

impl Pass for Zod {
  fn name(&self) -> &'static str {
    "zod"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let paths: Vec<String> = tree.paths().filter(|p| p.starts_with("app/") && is_script(p)).map(str::to_owned).collect();
    let mut taken: Vec<String> = Vec::new();
    for path in paths {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      if !text.contains(PACKAGE) {
        continue;
      }
      let allocator = Allocator::default();
      let Ok(parsed) = parse(&allocator, &path, &text) else { continue };
      let Some((import, z)) = parsed.body().iter().find_map(|item| match item {
        Statement::ImportDeclaration(import) if lossy(import.source.value) == PACKAGE => import_specifiers(import).iter().find_map(|specifier| match specifier {
          ImportDeclarationSpecifier::ImportSpecifier(named) if export_ident(&named.imported) == Some("z") => Some((import, local(specifier))),
          ImportDeclarationSpecifier::ImportNamespaceSpecifier(_) | ImportDeclarationSpecifier::ImportDefaultSpecifier(_) => Some((import, local(specifier))),
          _ => None,
        }),
        _ => None,
      }) else {
        continue;
      };
      let mut scan = Scan { reader: Reader { z: &z, text: &text }, parsed: &parsed, functions: Vec::new(), named: None, exported: false, declared: Vec::new(), uses: Vec::new(), z: Vec::new() };
      for item in parsed.body() {
        if !matches!(item, Statement::ImportDeclaration(_)) {
          scan.visit_statement(item);
        }
      }
      let Scan { declared, uses, z: z_names, .. } = scan;

      let mut edits = Edits::default();
      let mut gone: Vec<std::ops::Range<usize>> = Vec::new();
      let mut imports: Vec<(String, String)> = Vec::new();
      for (at, schema) in declared.iter().enumerate() {
        let mine: Vec<&Use> = uses.iter().filter(|(name, within, _)| owner(&declared, name, within) == Some(at)).map(|(_, _, used)| used).collect();
        let shape = match &schema.shape {
          Ok(shape) => shape,
          Err(why) => {
            report.note(&path, schema.line, format!("`{}` is a zod schema with {why}, which no type under `schemas/` says; write the type and the check it stands for by hand, so it was left for you", schema.name));
            continue;
          }
        };
        if schema.exported {
          report.note(&path, schema.line, format!("`{}` is a zod schema other modules import; declare its type under `schemas/` and read each answer as that type, so it was left for you", schema.name));
          continue;
        }
        if let Some(other) = mine.iter().find_map(|used| match used {
          Use::Other(span) => Some(*span),
          _ => None,
        }) {
          report.note(&path, parsed.line(other), format!("`{}` is used here other than as `{}.parse(await response.json())` or `z.infer`; FSR holds a fetched answer read as a type against it and an action's input against `ActionCtx<T>`, with no check a body branches on, so the schema was left for you", schema.name, schema.name));
          continue;
        }

        let alias = mine.iter().find_map(|used| match used {
          Use::Alias(_, name) => Some(name.clone()),
          _ => None,
        });
        let base = match &alias {
          Some(name) => name.clone(),
          None => {
            let mut name = type_name(&schema.name, schema.function.as_deref());
            while mentions(&text, &name) {
              name.push_str("Data");
            }
            name
          }
        };
        let mut name = base.clone();
        let mut n = 2;
        while taken.contains(&name) {
          name = format!("{base}{n}");
          n += 1;
        }
        if alias.as_ref().is_some_and(|alias| *alias != name) {
          report.note(&path, schema.line, format!("`{}` would be the type `{base}`, a name another schema took; rename one of them, so it was left for you", schema.name));
          continue;
        }
        taken.push(name.clone());
        let file = kebab(&name);
        if shape.limited() {
          let mut schema_json = Map::new();
          schema_json.insert("title".to_owned(), json!(name));
          if let Json::Object(rest) = shape.json_schema() {
            schema_json.extend(rest);
          }
          tree.insert(format!("app/schemas/{file}.schema.json"), serde_json::to_string_pretty(&Json::Object(schema_json)).expect("a schema serializes") + "\n");
          imports.push((name.clone(), GENERATED.to_owned()));
        } else {
          let mut interfaces = Vec::new();
          shape.typescript(&name, &mut interfaces);
          tree.insert(format!("app/schemas/{file}.ts"), interfaces.join("\n"));
          imports.push((name.clone(), format!("@schemas/{file}")));
        }
        if shape.messages() {
          report.note(&path, schema.line, format!("`{}` gave its checks messages of their own, which `{name}` does not keep; a failed check names the field and the limit", schema.name));
        }

        let statement = line_range(&text, parsed.range(schema.statement));
        gone.push(statement.clone());
        edits.replace(statement, "");
        for used in mine {
          match used {
            Use::Parse(call, arg) => {
              let call = parsed.range(*call);
              gone.push(call.start..parsed.range(*arg).start);
              edits.replace(call, format!("({}) as {name}", &text[parsed.range(*arg)]));
            }
            Use::Infer(reference) => {
              gone.push(parsed.range(*reference));
              edits.replace(parsed.range(*reference), name.clone());
            }
            Use::Alias(declaration, _) => {
              let declaration = line_range(&text, parsed.range(*declaration));
              gone.push(declaration.clone());
              edits.replace(declaration, "");
            }
            Use::Other(_) => {}
          }
        }
      }
      if imports.is_empty() {
        continue;
      }

      let unused = z_names.iter().all(|span| gone.iter().any(|range| range.start <= span.start as usize && span.end as usize <= range.end));
      let added: String = imports.iter().map(|(name, module)| format!("import type {{ {name} }} from \"{module}\";\n")).collect();
      let whole = line_range(&text, parsed.range(import.span));
      if unused {
        let kept: Vec<&ImportDeclarationSpecifier> = import_specifiers(import).iter().filter(|specifier| local(specifier) != z).collect();
        let rest = if kept.is_empty() { String::new() } else { import_text(&text, &parsed, import, &kept) };
        edits.replace(whole, format!("{rest}{added}"));
      } else {
        edits.replace(whole.end..whole.end, added);
      }
      tree.insert(path, tidy(&edits.apply(&text)));
    }
  }
}

/// Which of `declared` a use of `name` inside the functions `within` reads: the schema of that name declared in the innermost of them.
fn owner(declared: &[Declared], name: &str, within: &[Span]) -> Option<usize> {
  declared.iter().enumerate().filter(|(_, schema)| schema.name == name && within.starts_with(&schema.within)).max_by_key(|(_, schema)| schema.within.len()).map(|(at, _)| at)
}

/// Whether `text` holds `name` as a whole word.
pub(crate) fn mentions(text: &str, name: &str) -> bool {
  let word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '$';
  text.match_indices(name).any(|(at, _)| !text[..at].chars().next_back().is_some_and(word) && !text[at + name.len()..].chars().next().is_some_and(word))
}

#[cfg(test)]
mod tests {
  use super::*;

  fn run(files: &[(&str, &str)]) -> (Tree, Report) {
    let mut tree = Tree::new();
    for (path, text) in files {
      tree.insert(*path, *text);
    }
    let mut report = Report::default();
    Zod.run(&mut tree, &mut report);
    (tree, report)
  }

  #[test]
  fn a_schema_with_no_check_is_an_interface_and_its_parse_is_a_checked_read() {
    let loader = "import { z } from \"zod\";\n\nconst CardSchema = z.object({\n  id: z.string(),\n  balance: z.number(),\n  active: z.boolean().optional(),\n  owner: z.object({ name: z.string() }).nullable(),\n  codes: z.array(z.string()),\n});\n\ntype Card = z.infer<typeof CardSchema>;\n\nexport async function load() {\n  const response = await fetch(\"https://cards.example.com/1\");\n  const card: Card = CardSchema.parse(await response.json());\n  return { card };\n}\n";
    let (tree, report) = run(&[("app/routes/page.loader.ts", loader)]);
    assert!(report.notes.is_empty(), "{:?}", report.notes);
    assert_eq!(
      tree.text("app/schemas/card.ts").unwrap(),
      "export interface Card {\n  id: string;\n  balance: number;\n  active?: boolean;\n  owner: CardOwner | null;\n  codes: string[];\n}\n\nexport interface CardOwner {\n  name: string;\n}\n"
    );
    assert_eq!(
      tree.text("app/routes/page.loader.ts").unwrap(),
      "import type { Card } from \"@schemas/card\";\n\nexport async function load() {\n  const response = await fetch(\"https://cards.example.com/1\");\n  const card: Card = (await response.json()) as Card;\n  return { card };\n}\n"
    );
  }

  #[test]
  fn a_schema_with_checks_is_a_json_schema_file() {
    let loader = "import { z } from \"zod\";\n\nconst policySchema = z.object({\n  title: z.string().min(1).max(80),\n  contact: z.string().email(\"Not an email\"),\n  code: z.string().regex(/^[A-Z]{3}$/),\n  days: z.number().int().positive(),\n  rate: z.number().min(0).lt(1).optional(),\n  kind: z.enum([\"refund\", \"store-credit\"]),\n  tags: z.array(z.string().max(12)).nonempty().max(5),\n});\n\nexport async function load() {\n  const response = await fetch(\"https://policy.example.com\");\n  return { policy: policySchema.parse(await response.json()) };\n}\n";
    let (tree, report) = run(&[("app/routes/page.loader.ts", loader)]);
    let schema: Json = serde_json::from_str(tree.text("app/schemas/policy.schema.json").unwrap()).unwrap();
    assert_eq!(
      schema,
      json!({
        "title": "Policy",
        "type": "object",
        "required": ["title", "contact", "code", "days", "kind", "tags"],
        "properties": {
          "title": { "type": "string", "minLength": 1, "maxLength": 80 },
          "contact": { "type": "string", "format": "email" },
          "code": { "type": "string", "pattern": "^[A-Z]{3}$" },
          "days": { "type": "number", "multipleOf": 1, "exclusiveMinimum": 0 },
          "rate": { "type": "number", "minimum": 0, "exclusiveMaximum": 1 },
          "kind": { "type": "string", "pattern": "^(?:refund|store\\-credit)$" },
          "tags": { "type": "array", "items": { "type": "string", "maxLength": 12 }, "minItems": 1, "maxItems": 5 }
        }
      })
    );
    let rewritten = tree.text("app/routes/page.loader.ts").unwrap();
    assert!(rewritten.starts_with("import type { Policy } from \"@generated/schemas\";\n"), "{rewritten}");
    assert!(rewritten.contains("return { policy: (await response.json()) as Policy };"), "{rewritten}");
    assert!(!rewritten.contains("zod"), "{rewritten}");
    assert_eq!(report.notes.len(), 1, "{:?}", report.notes);
    assert!(report.notes[0].message.contains("messages of their own"), "{:?}", report.notes);
  }

  #[test]
  fn two_schemas_of_one_name_in_two_functions_are_two_types() {
    let module = "import { z } from \"zod\";\n\nexport async function first() {\n  const schema = z.object({ a: z.string() });\n  const r = await fetch(\"https://a.example.com\");\n  return schema.parse(await r.json());\n}\n\nexport async function second() {\n  const schema = z.object({ b: z.number().min(1) });\n  const r = await fetch(\"https://b.example.com\");\n  return schema.parse(await r.json());\n}\n";
    let (tree, report) = run(&[("app/src/api.ts", module)]);
    assert!(report.notes.is_empty(), "{:?}", report.notes);
    assert!(tree.text("app/schemas/first-input.ts").unwrap().contains("export interface FirstInput {\n  a: string;\n}"));
    assert!(tree.contains("app/schemas/second-input.schema.json"));
    let rewritten = tree.text("app/src/api.ts").unwrap();
    assert!(rewritten.contains("return (await r.json()) as FirstInput;") && rewritten.contains("return (await r.json()) as SecondInput;"), "{rewritten}");
    assert!(rewritten.starts_with("import type { FirstInput } from \"@schemas/first-input\";\nimport type { SecondInput } from \"@generated/schemas\";\n"), "{rewritten}");
  }

  #[test]
  fn a_schema_no_type_says_or_one_used_another_way_is_left_with_a_note() {
    let action = "import { z } from \"zod\";\n\nexport async function createTodo(formData: FormData) {\n  const schema = z.object({ todo: z.string().min(1) });\n  const parse = schema.safeParse({ todo: formData.get(\"todo\") });\n  return parse.success;\n}\n\nconst Loose = z.object({ when: z.string().transform((s) => new Date(s)) });\n\nexport const Shared = z.object({ id: z.string() });\n";
    let (tree, report) = run(&[("app/src/actions.ts", action)]);
    assert_eq!(tree.text("app/src/actions.ts").unwrap(), action);
    assert!(!tree.paths().any(|path| path.starts_with("app/schemas/")));
    let notes: Vec<&str> = report.notes.iter().map(|note| note.message.as_str()).collect();
    assert_eq!(notes.len(), 3, "{notes:?}");
    assert!(notes.iter().any(|note| note.starts_with("`schema` is used here other than as `schema.parse(await response.json())`")), "{notes:?}");
    assert!(notes.iter().any(|note| note.starts_with("`Loose` is a zod schema with `.transform()` in `when`")), "{notes:?}");
    assert!(notes.iter().any(|note| note.starts_with("`Shared` is a zod schema other modules import")), "{notes:?}");
  }
}
