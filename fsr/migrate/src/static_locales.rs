//! The locales an application lists as the static parameters of its locale directory, `generateStaticParams` under `app/[lang]/`, read so `[locales]` can be declared for an application that has no translation library to declare it.

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, BindingPattern, Declaration, Expression, ImportDeclarationSpecifier, ObjectPropertyKind, Statement};
use oxc_ast_visit::{walk, Visit};

use crate::items::describe;
use crate::syntax::{argument, export_ident, import_specifiers, is_script, key_name, lossy, parse, Parsed};
use crate::Tree;

/// The names a module gives its default locale.
const DEFAULT_NAMES: [&str; 6] = ["defaultLocale", "defaultLanguage", "defaultLang", "defaultLng", "fallbackLng", "fallbackLocale"];

/// The locales a directory lists, the default among them, the file that lists them and the function's name there.
pub(crate) struct Listed {
  pub locales: Vec<String>,
  pub default: String,
  pub file: String,
  pub function: &'static str,
}

/// What `generateStaticParams` or `paths` in the layout, the page or the page's loader of `dir` lists for the parameter `name`. `None` when none of them lists it in a form written out or one import away.
pub(crate) fn listed(tree: &Tree, dir: &str, name: &str) -> Option<Listed> {
  let files: Vec<&str> = tree.paths().filter(|path| path.strip_prefix(dir).and_then(|rest| rest.strip_prefix('/')).is_some_and(|file| !file.contains('/') && (file.starts_with("layout.") || file.starts_with("page.")) && is_script(file))).collect();
  for file in files {
    let Some(text) = tree.text(file) else { continue };
    let allocator = Allocator::default();
    let Ok(parsed) = parse(&allocator, file, text) else { continue };
    for item in parsed.body() {
      let described = describe(item, &parsed);
      let Some(function) = ["generateStaticParams", "paths"].into_iter().find(|function| described.binds.iter().any(|bound| bound == function)) else { continue };
      if !matches!(item, Statement::ExportDeclaration(_)) {
        continue;
      }
      let mut found = Source { name, tree, file, parsed: &parsed, list: None };
      found.visit_statement(item);
      let Some((locales, default)) = found.list else { continue };
      let tags = !locales.is_empty() && locales.iter().all(|tag| !tag.is_empty() && tag.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'));
      if tags {
        let default = default.filter(|default| locales.contains(default)).unwrap_or_else(|| locales[0].clone());
        return Some(Listed { locales, default, file: file.to_owned(), function });
      }
    }
  }
  None
}

/// Finds the locales a static parameter function lists: an array written out or what `.map` runs over, with the default locale named beside them.
struct Source<'n, 'p, 'a> {
  name: &'n str,
  tree: &'n Tree,
  file: &'n str,
  parsed: &'p Parsed<'a>,
  list: Option<(Vec<String>, Option<String>)>,
}

/// The value `object` gives the parameter `name`, as itself or under `params`.
fn named<'o, 'a>(object: &'o js::ObjectExpression<'a>, name: &str) -> Option<&'o Expression<'a>> {
  object.properties.iter().find_map(|property| {
    let ObjectPropertyKind::ObjectProperty(property) = property else { return None };
    match (key_name(&property.key), plain(&property.value)) {
      (Some(key), value) if key == name => Some(value),
      (Some("params"), Expression::ObjectExpression(params)) => named(params, name),
      _ => None,
    }
  })
}

/// `expression` without the parentheses and the type assertions around it.
fn plain<'e, 'a>(expression: &'e Expression<'a>) -> &'e Expression<'a> {
  match expression {
    Expression::ParenthesizedExpression(inner) => plain(&inner.expression),
    Expression::TSAsExpression(inner) => plain(&inner.expression),
    Expression::TSSatisfiesExpression(inner) => plain(&inner.expression),
    Expression::TSNonNullExpression(inner) => plain(&inner.expression),
    other => other,
  }
}

impl<'a> Visit<'a> for Source<'_, '_, 'a> {
  fn visit_array_expression(&mut self, array: &js::ArrayExpression<'a>) {
    let written: Option<Vec<String>> = array
      .elements
      .iter()
      .map(|element| match element.as_expression().map(plain) {
        Some(Expression::ObjectExpression(object)) => match named(object, self.name) {
          Some(Expression::StringLiteral(tag)) => Some(lossy(tag.value)),
          _ => None,
        },
        _ => None,
      })
      .collect();
    match written {
      Some(written) if !written.is_empty() && self.list.is_none() => self.list = Some((written, None)),
      _ => walk::walk_array_expression(self, array),
    }
  }

  fn visit_call_expression(&mut self, call: &js::CallExpression<'a>) {
    if self.list.is_none() {
      if let (Expression::StaticMemberExpression(callee), Some(callback)) = (&call.callee, call.arguments.first().map(argument)) {
        let (parameter, answered) = match callback {
          Expression::ArrowFunctionExpression(arrow) => (
            arrow.params.items.first().and_then(|first| match &first.pattern {
              BindingPattern::BindingIdentifier(id) => Some(id.name.as_str()),
              _ => None,
            }),
            match &arrow.body {
              js::ArrowFunctionBody::FunctionBody(body) => match body.statements.as_slice() {
                [js::Statement::ReturnStatement(returned)] => returned.argument.as_ref(),
                _ => None,
              },
              answered => answered.as_expression(),
            },
          ),
          _ => (None, None),
        };
        if let (true, Some(parameter), Some(Expression::ObjectExpression(object))) = (callee.property.name == "map", parameter, answered.map(plain)) {
          if matches!(named(object, self.name), Some(Expression::Identifier(value)) if value.name == parameter) {
            self.list = mapped(self.tree, self.file, self.parsed, &callee.object);
            if self.list.is_some() {
              return;
            }
          }
        }
      }
    }
    walk::walk_call_expression(self, call);
  }
}

/// What a module binds a name to, as far as it is written out.
enum Literal {
  Text(String),
  List(Vec<String>),
  Object(Vec<(String, Literal)>),
}

fn literal(expression: &Expression) -> Option<Literal> {
  match plain(expression) {
    Expression::StringLiteral(text) => Some(Literal::Text(lossy(text.value))),
    Expression::ArrayExpression(array) => array
      .elements
      .iter()
      .map(|element| match element.as_expression().map(plain) {
        Some(Expression::StringLiteral(text)) => Some(lossy(text.value)),
        _ => None,
      })
      .collect::<Option<Vec<String>>>()
      .map(Literal::List),
    Expression::ObjectExpression(object) => Some(Literal::Object(
      object
        .properties
        .iter()
        .filter_map(|property| {
          let ObjectPropertyKind::ObjectProperty(property) = property else { return None };
          Some((key_name(&property.key)?.to_owned(), literal(&property.value)?))
        })
        .collect(),
    )),
    _ => None,
  }
}

/// What the module `parsed` at `file` binds `name` to at its top, with the default locale its top names. A name the module imports is read from the module it comes from, one import away and no further.
fn bound(tree: &Tree, file: &str, parsed: &Parsed, name: &str, follow: bool) -> Option<(Literal, Option<String>)> {
  let mut held = None;
  let mut default = None;
  for item in parsed.body() {
    let declaration = match item {
      Statement::ExportDeclaration(export) => Some(&export.declaration),
      other => other.as_declaration(),
    };
    let Some(Declaration::VariableDeclaration(variables)) = declaration else { continue };
    for declarator in &variables.declarations {
      let (BindingPattern::BindingIdentifier(id), Some(init)) = (&declarator.id, &declarator.init) else { continue };
      match literal(init) {
        Some(value) if id.name == name => held = Some(value),
        Some(Literal::Text(text)) if DEFAULT_NAMES.contains(&id.name.as_str()) => default = Some(text),
        _ => {}
      }
    }
  }
  if let Some(held) = held {
    return Some((held, default));
  }
  if !follow {
    return None;
  }
  for item in parsed.body() {
    let Statement::ImportDeclaration(import) = item else { continue };
    for specifier in import_specifiers(import) {
      let imported = match specifier {
        ImportDeclarationSpecifier::ImportSpecifier(named) if named.local.name == name => export_ident(&named.imported),
        _ => None,
      };
      let Some(imported) = imported else { continue };
      let other = crate::unused::resolve(tree, file, &lossy(import.source.value))?;
      let allocator = Allocator::default();
      let module = parse(&allocator, &other, tree.text(&other)?).ok()?;
      return bound(tree, &other, &module, imported, false);
    }
  }
  None
}

/// The locales `.map` runs over in `source`, with the default locale named beside them, when they are written out.
fn mapped(tree: &Tree, file: &str, parsed: &Parsed, source: &Expression) -> Option<(Vec<String>, Option<String>)> {
  let source = plain(source);
  match source {
    Expression::ArrayExpression(_) => match literal(source)? {
      Literal::List(locales) => Some((locales, None)),
      _ => None,
    },
    Expression::Identifier(name) => match bound(tree, file, parsed, &name.name, true)? {
      (Literal::List(locales), default) => Some((locales, default)),
      _ => None,
    },
    Expression::StaticMemberExpression(member) => {
      let Expression::Identifier(object) = plain(&member.object) else { return None };
      let (Literal::Object(fields), _) = bound(tree, file, parsed, &object.name, true)? else { return None };
      let default = fields.iter().find_map(|(key, value)| match value {
        Literal::Text(text) if DEFAULT_NAMES.contains(&key.as_str()) => Some(text.clone()),
        _ => None,
      });
      fields.into_iter().find_map(|(key, value)| match value {
        Literal::List(locales) if key == member.property.name.as_str() => Some((locales, default.clone())),
        _ => None,
      })
    }
    _ => None,
  }
}
