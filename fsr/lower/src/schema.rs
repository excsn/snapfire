//! Reads the TypeScript interface subset the contract accepts, so a session
//! schema or an action input declared in TypeScript becomes contract types.

use oxc_ast::ast as js;
use oxc_span::GetSpan;
use snapfire_fsr_service::{Field, Type, TypeDef, Variant};

use crate::{parse, LowerError, Lowerer, Parsed, Residue, SessionDefaults};

/// A named type read from a schema module.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct SchemaType {
  pub name: String,
  pub def: TypeDef,
}

pub use snapfire_fsr_core::record::UPLOAD;

/// The types every contract has without an application declaring them.
pub fn builtin_types() -> Vec<SchemaType> {
  vec![SchemaType { name: UPLOAD.to_owned(), def: snapfire_fsr_core::record::Upload::record() }]
}

/// `ty` as the TypeScript `interface` a schema would declare it with, which `read_schema` reads back as `ty`. `None` for a union and for a record with a field whose type has no one spelling here.
pub fn interface_of(ty: &SchemaType) -> Option<String> {
  let TypeDef::Record { fields, .. } = &ty.def else { return None };
  let mut out = format!("interface {} {{\n", ty.name);
  for field in fields {
    let spelled = match &field.ty {
      Type::Str => "string",
      Type::F64 => "number",
      Type::I64 => "bigint",
      Type::Bool => "boolean",
      Type::Bytes => "Uint8Array",
      _ => return None,
    };
    out.push_str(&format!("  {}: {spelled};\n", field.name));
  }
  out.push_str("}\n");
  Some(out)
}

/// Every exported `interface` and string-literal-union `type` in the module.
pub fn read_schema(file: &str, source: &str) -> Result<Vec<SchemaType>, LowerError> {
  let arena = oxc_allocator::Allocator::default();
  let parsed = parse(&arena, file, source)?;
  let mut out = Vec::new();
  for stmt in &parsed.module().body {
    let js::Statement::ExportDeclaration(export) = stmt else {
      continue;
    };
    match &export.declaration {
      js::Declaration::TSInterfaceDeclaration(interface) => {
        if !interface.extends.is_empty() {
          return Err(parsed.residue(interface.span, "`extends` on a schema interface").into());
        }
        if interface.type_parameters.is_some() {
          return Err(parsed.residue(interface.span, "a generic schema interface").into());
        }
        out.push(SchemaType { name: interface.id.name.to_string(), def: TypeDef::record(fields(&parsed, &interface.body.body)?) });
      }
      js::Declaration::TSTypeAliasDeclaration(alias) => {
        let js::TSType::TSUnionType(union) = &alias.type_annotation else {
          return Err(parsed.residue(alias.span, "a type alias that is not a union of string literals; use an interface").into());
        };
        let mut variants = Vec::new();
        for arm in &union.types {
          match arm {
            js::TSType::TSLiteralType(lit) => match &lit.literal {
              js::TSLiteral::StringLiteral(s) => variants.push(Variant::unit(crate::lossy(s.value))),
              _ => return Err(parsed.residue(lit.span, "a union arm that is not a string literal").into()),
            },
            other => return Err(parsed.residue(other.span(), "a union arm that is not a string literal").into()),
          }
        }
        out.push(SchemaType { name: alias.id.name.to_string(), def: TypeDef::Union { variants } });
      }
      _ => {}
    }
  }
  Ok(out)
}

/// The fields of an interface body or an object type literal.
fn fields(parsed: &Parsed, members: &[js::TSSignature]) -> Result<Vec<Field>, Residue> {
  let mut out = Vec::new();
  for member in members {
    let js::TSSignature::TSPropertySignature(prop) = member else {
      return Err(parsed.residue(member.span(), "a method or index signature in a schema"));
    };
    let (js::PropertyKey::StaticIdentifier(key), false) = (&prop.key, prop.key.is_computed()) else {
      return Err(parsed.residue(prop.key.span(), "a computed property name in a schema"));
    };
    let ann = prop.type_annotation.as_ref().ok_or_else(|| parsed.residue(prop.span, "a schema field without a type"))?;
    let mut ty = ts_type(parsed, &ann.type_annotation)?;
    if prop.optional && !matches!(ty, Type::Optional(_)) {
      ty = Type::optional(ty);
    }
    out.push(Field::new(key.name.to_string(), ty));
  }
  Ok(out)
}

/// The type an action or a route handler checks its input against.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ActionInput {
  /// A name the contract defines: an interface under `schemas/` or a client's type.
  Named(String),
  /// A type written in the module itself: inline or as a type alias or an interface declared there.
  Declared(InputType),
}

/// An input type an action's module writes: its definition and every type the module declares that a field reaches, under the name the module declares it by.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct InputType {
  pub def: TypeDef,
  pub locals: Vec<SchemaType>,
}

/// A type alias or an interface the module declares at its top level, exported or not.
enum LocalType<'p, 'a> {
  Alias(&'p js::TSTypeAliasDeclaration<'a>),
  Interface(&'p js::TSInterfaceDeclaration<'a>),
}

fn local_type<'p, 'a>(parsed: &'p Parsed<'a>, name: &str) -> Option<LocalType<'p, 'a>> {
  parsed.module().body.iter().find_map(|stmt| {
    let local = match stmt {
      js::Statement::TSTypeAliasDeclaration(alias) => LocalType::Alias(alias),
      js::Statement::TSInterfaceDeclaration(interface) => LocalType::Interface(interface),
      js::Statement::ExportDeclaration(export) => match &export.declaration {
        js::Declaration::TSTypeAliasDeclaration(alias) => LocalType::Alias(alias),
        js::Declaration::TSInterfaceDeclaration(interface) => LocalType::Interface(interface),
        _ => return None,
      },
      _ => return None,
    };
    let declared = match &local {
      LocalType::Alias(alias) => alias.id.name.as_str(),
      LocalType::Interface(interface) => interface.id.name.as_str(),
    };
    (declared == name).then_some(local)
  })
}

/// How deep a chain of type aliases in one module is followed.
const ALIAS_DEPTH: usize = 16;

/// The input type an action's type argument or `ActionCtx<T>` writes. A name the module does not declare is the contract's. An object type written inline is read here as a schema interface is. So is a type alias or an interface the module declares. `None` for a qualified name and for `void`, `undefined`, `unknown` or `any`, which leave the input unchecked.
pub(crate) fn action_input(parsed: &Parsed, ty: &js::TSType, export: &str) -> Result<Option<ActionInput>, Residue> {
  action_input_at(parsed, ty, &format!("{}Input", pascal(export)), 0)
}

fn action_input_at(parsed: &Parsed, ty: &js::TSType, owner: &str, depth: usize) -> Result<Option<ActionInput>, Residue> {
  if depth > ALIAS_DEPTH {
    return Err(parsed.residue(ty.span(), "an action input reached through too many type aliases"));
  }
  let mut locals = Vec::new();
  let def = match ty {
    js::TSType::TSParenthesizedType(p) => return action_input_at(parsed, &p.type_annotation, owner, depth),
    js::TSType::TSTypeLiteral(lit) => TypeDef::record(input_fields(parsed, &lit.members, owner, &mut locals, depth)?),
    js::TSType::TSTypeReference(r) => {
      let js::TSTypeName::IdentifierReference(id) = &r.type_name else { return Ok(None) };
      match local_type(parsed, id.name.as_str()) {
        None => return Ok(Some(ActionInput::Named(id.name.to_string()))),
        Some(_) if r.type_arguments.is_some() => return Err(parsed.residue(r.span, format!("a generic action input `{}`", id.name))),
        Some(LocalType::Alias(alias)) => {
          if alias.type_parameters.is_some() {
            return Err(parsed.residue(alias.span, "a generic type alias as an action input"));
          }
          return action_input_at(parsed, &alias.type_annotation, owner, depth + 1);
        }
        Some(LocalType::Interface(interface)) => {
          if !interface.extends.is_empty() {
            return Err(parsed.residue(interface.span, "`extends` on an action input interface"));
          }
          if interface.type_parameters.is_some() {
            return Err(parsed.residue(interface.span, "a generic action input interface"));
          }
          TypeDef::record(input_fields(parsed, &interface.body.body, owner, &mut locals, depth)?)
        }
      }
    }
    js::TSType::TSVoidKeyword(_) | js::TSType::TSUndefinedKeyword(_) | js::TSType::TSUnknownKeyword(_) | js::TSType::TSAnyKeyword(_) => return Ok(None),
    other => return Err(parsed.residue(other.span(), "an action input that is not an object type; write `{ ... }`, an interface or a type alias of one")),
  };
  Ok(Some(ActionInput::Declared(InputType { def, locals })))
}

/// `field` with its first letter raised.
fn pascal(field: &str) -> String {
  let mut chars = field.chars();
  chars.next().map(|first| first.to_ascii_uppercase().to_string() + chars.as_str()).unwrap_or_default()
}

/// The fields of an action input record named `owner`, read as `fields` reads a schema's. An object type written inline in a field is read into `locals` as `<owner><Field>`. A type the module declares that a field names is read into `locals` under its own name.
fn input_fields(parsed: &Parsed, members: &[js::TSSignature], owner: &str, locals: &mut Vec<SchemaType>, depth: usize) -> Result<Vec<Field>, Residue> {
  let mut out = Vec::new();
  for member in members {
    let js::TSSignature::TSPropertySignature(prop) = member else {
      return Err(parsed.residue(member.span(), "a method or index signature in an action input"));
    };
    let (js::PropertyKey::StaticIdentifier(key), false) = (&prop.key, prop.key.is_computed()) else {
      return Err(parsed.residue(prop.key.span(), "a computed property name in an action input"));
    };
    let ann = prop.type_annotation.as_ref().ok_or_else(|| parsed.residue(prop.span, "an action input field without a type"))?;
    let mut ty = input_field_type(parsed, &ann.type_annotation, &format!("{owner}{}", pascal(&key.name)), None, locals, depth)?;
    if prop.optional && !matches!(ty, Type::Optional(_)) {
      ty = Type::optional(ty);
    }
    out.push(Field::new(key.name.to_string(), ty));
  }
  Ok(out)
}

/// The type of an action input field. An object type written inline, under any lists, maps or `| null`, is read into `locals` as `name`. `expanding` is the type alias whose body this is, which may give its name to that object type.
fn input_field_type(parsed: &Parsed, ty: &js::TSType, name: &str, expanding: Option<&str>, locals: &mut Vec<SchemaType>, depth: usize) -> Result<Type, Residue> {
  let inner = |ty: &js::TSType, locals: &mut Vec<SchemaType>| input_field_type(parsed, ty, name, expanding, locals, depth);
  Ok(match ty {
    js::TSType::TSParenthesizedType(p) => inner(&p.type_annotation, locals)?,
    js::TSType::TSArrayType(a) => Type::list(inner(&a.element_type, locals)?),
    js::TSType::TSTypeReference(r) if matches!(&r.type_name, js::TSTypeName::IdentifierReference(id) if id.name.as_str() == "Array") && r.type_arguments.as_ref().is_some_and(|a| a.params.len() == 1) => {
      Type::list(inner(&r.type_arguments.as_ref().expect("one argument").params[0], locals)?)
    }
    js::TSType::TSTypeReference(r) if matches!(&r.type_name, js::TSTypeName::IdentifierReference(id) if id.name.as_str() == "Record") && r.type_arguments.as_ref().is_some_and(|a| a.params.len() == 2 && matches!(a.params[0], js::TSType::TSStringKeyword(_))) => {
      Type::map(inner(&r.type_arguments.as_ref().expect("two arguments").params[1], locals)?)
    }
    js::TSType::TSUnionType(union) if union.types.iter().any(nullish) && union.types.iter().filter(|arm| !nullish(arm)).count() == 1 => {
      let arm = union.types.iter().find(|arm| !nullish(arm)).expect("one arm");
      Type::optional(inner(arm, locals)?)
    }
    js::TSType::TSTypeLiteral(lit) => {
      if locals.iter().any(|t| t.name == name) || (local_type(parsed, name).is_some() && expanding != Some(name)) {
        return Err(parsed.residue(lit.span, format!("the object type written here is named `{name}`, which the module declares already; declare it under another name and name it here")));
      }
      let at = locals.len();
      locals.push(SchemaType { name: name.to_owned(), def: TypeDef::record(Vec::new()) });
      locals[at].def = TypeDef::record(input_fields(parsed, &lit.members, name, locals, depth)?);
      Type::Named(name.to_owned())
    }
    other => localise(parsed, ts_type(parsed, other)?, locals, depth)?,
  })
}

/// `ty` with each name the module declares resolved: an alias of a list, a map or a contract name is replaced by what it stands for. An object type, an interface or a union of string literals is read into `locals` under its own name.
fn localise(parsed: &Parsed, ty: Type, locals: &mut Vec<SchemaType>, depth: usize) -> Result<Type, Residue> {
  Ok(match ty {
    Type::Optional(inner) => Type::optional(localise(parsed, *inner, locals, depth)?),
    Type::List(inner) => Type::list(localise(parsed, *inner, locals, depth)?),
    Type::Map(inner) => Type::map(localise(parsed, *inner, locals, depth)?),
    Type::Named(name) => match local_type(parsed, &name) {
      None => Type::Named(name),
      Some(_) if locals.iter().any(|t| t.name == name) => Type::Named(name),
      Some(local) => return local_named(parsed, name, local, locals, depth),
    },
    other => other,
  })
}

fn local_named(parsed: &Parsed, name: String, local: LocalType, locals: &mut Vec<SchemaType>, depth: usize) -> Result<Type, Residue> {
  if depth > ALIAS_DEPTH {
    return Err(parsed.residue(parsed.module().span, format!("`{name}` is reached through too many type aliases")));
  }
  let at = locals.len();
  match local {
    LocalType::Interface(interface) => {
      if !interface.extends.is_empty() {
        return Err(parsed.residue(interface.span, "`extends` on an interface an action input names"));
      }
      if interface.type_parameters.is_some() {
        return Err(parsed.residue(interface.span, "a generic interface an action input names"));
      }
      locals.push(SchemaType { name: name.clone(), def: TypeDef::record(Vec::new()) });
      locals[at].def = TypeDef::record(input_fields(parsed, &interface.body.body, &name, locals, depth + 1)?);
    }
    LocalType::Alias(alias) => {
      if alias.type_parameters.is_some() {
        return Err(parsed.residue(alias.span, "a generic type alias an action input names"));
      }
      match &alias.type_annotation {
        js::TSType::TSTypeLiteral(lit) => {
          locals.push(SchemaType { name: name.clone(), def: TypeDef::record(Vec::new()) });
          locals[at].def = TypeDef::record(input_fields(parsed, &lit.members, &name, locals, depth + 1)?);
        }
        js::TSType::TSUnionType(union) if union.types.iter().all(|arm| matches!(arm, js::TSType::TSLiteralType(lit) if matches!(lit.literal, js::TSLiteral::StringLiteral(_)))) => {
          let variants = union.types.iter().filter_map(|arm| match arm {
            js::TSType::TSLiteralType(lit) => match &lit.literal {
              js::TSLiteral::StringLiteral(s) => Some(Variant::unit(crate::lossy(s.value))),
              _ => None,
            },
            _ => None,
          });
          locals.push(SchemaType { name: name.clone(), def: TypeDef::Union { variants: variants.collect() } });
        }
        other => return input_field_type(parsed, other, &name, Some(&name), locals, depth + 1),
      }
    }
  }
  Ok(Type::Named(name))
}

/// Whether `t` is `null` or `undefined`.
fn nullish(t: &js::TSType) -> bool {
  matches!(t, js::TSType::TSNullKeyword(_) | js::TSType::TSUndefinedKeyword(_))
}

fn ts_type(parsed: &Parsed, ty: &js::TSType) -> Result<Type, Residue> {
  Ok(match ty {
    js::TSType::TSParenthesizedType(p) => ts_type(parsed, &p.type_annotation)?,
    js::TSType::TSStringKeyword(_) => Type::Str,
    js::TSType::TSNumberKeyword(_) => Type::F64,
    js::TSType::TSBigIntKeyword(_) => Type::I64,
    js::TSType::TSBooleanKeyword(_) => Type::Bool,
    t if nullish(t) => Type::Null,
    js::TSType::TSAnyKeyword(_) | js::TSType::TSUnknownKeyword(_) | js::TSType::TSNeverKeyword(_) | js::TSType::TSObjectKeyword(_) | js::TSType::TSSymbolKeyword(_) | js::TSType::TSVoidKeyword(_) | js::TSType::TSIntrinsicKeyword(_) => {
      return Err(parsed.residue(ty.span(), "a keyword type outside the contract; use string, number, bigint, boolean or null"));
    }
    js::TSType::TSArrayType(a) => Type::list(ts_type(parsed, &a.element_type)?),
    js::TSType::TSTypeReference(r) => {
      let js::TSTypeName::IdentifierReference(id) = &r.type_name else {
        return Err(parsed.residue(r.span, "a qualified type name"));
      };
      let args: Vec<&js::TSType> = r.type_arguments.as_ref().map(|p| p.params.iter().collect()).unwrap_or_default();
      match (id.name.as_str(), args.as_slice()) {
        ("Array", [inner]) => Type::list(ts_type(parsed, inner)?),
        ("Record", [key, value]) => {
          if !matches!(key, js::TSType::TSStringKeyword(_)) {
            return Err(parsed.residue(key.span(), "a `Record` key that is not `string`"));
          }
          Type::map(ts_type(parsed, value)?)
        }
        (name, []) => match snapfire_fsr_service::TypedElement::of_constructor(name) {
          Some(element) => Type::typed_array(element),
          None => Type::named(name),
        },
        (name, _) => return Err(parsed.residue(r.span, format!("a generic reference to `{name}`"))),
      }
    }
    js::TSType::TSUnionType(union) => {
      let mut inner = None;
      let mut nullable = false;
      for arm in &union.types {
        if nullish(arm) {
          nullable = true;
          continue;
        }
        if inner.is_some() {
          return Err(parsed.residue(union.span, "a union of two types; declare a named union of string literals instead"));
        }
        inner = Some(ts_type(parsed, arm)?);
      }
      match (inner, nullable) {
        (Some(t), true) => Type::optional(t),
        (Some(t), false) => t,
        (None, _) => Type::Null,
      }
    }
    js::TSType::TSTypeLiteral(lit) => return Err(parsed.residue(lit.span, "an inline object type; declare an interface and name it")),
    js::TSType::TSLiteralType(lit) => return Err(parsed.residue(lit.span, "a literal type outside a named union")),
    other => return Err(parsed.residue(other.span(), "a type outside the contract")),
  })
}

/// The name an export specifier exports under.
pub(crate) fn export_name(name: &js::ModuleExportName) -> String {
  match name {
    js::ModuleExportName::IdentifierName(id) => id.name.to_string(),
    js::ModuleExportName::IdentifierReference(id) => id.name.to_string(),
    js::ModuleExportName::StringLiteral(s) => crate::lossy(s.value),
  }
}

/// `export const defaults: Session = { ... }` in a schema module: one literal
/// per session key. Absent when the module declares none.
pub fn read_session_defaults(file: &str, source: &str) -> Result<SessionDefaults, LowerError> {
  let arena = oxc_allocator::Allocator::default();
  let parsed = parse(&arena, file, source)?;
  let empty = SessionDefaults::new();
  for stmt in &parsed.module().body {
    let specifiers = match stmt {
      js::Statement::ExportNamedDeclaration(named) => Some(&named.specifiers),
      js::Statement::ExportFromDeclaration(from) => Some(&from.specifiers),
      _ => None,
    };
    if let Some(specifiers) = specifiers {
      for spec in specifiers {
        if export_name(&spec.exported) == "defaults" {
          return Err(parsed.residue(spec.span, "`defaults` exported apart from its declaration; the build reads `export const defaults = { … }`").into());
        }
      }
      continue;
    }
    let js::Statement::ExportDeclaration(export) = stmt else {
      continue;
    };
    let js::Declaration::VariableDeclaration(var) = &export.declaration else { continue };
    for decl in &var.declarations {
      let js::BindingPattern::BindingIdentifier(name) = &decl.id else {
        return Err(parsed.residue(decl.span, "a destructuring export in a session module; `defaults` is an object literal bound to its own name").into());
      };
      if name.name.as_str() != "defaults" {
        continue;
      }
      let Some(init) = &decl.init else {
        return Err(parsed.residue(decl.span, "`defaults` without a value").into());
      };
      let js::Expression::ObjectExpression(obj) = init else {
        return Err(parsed.residue(init.span(), "`defaults` must be an object literal").into());
      };
      let mut out = SessionDefaults::new();
      let mut lowerer = Lowerer::new(&parsed, &empty);
      for prop in &obj.properties {
        let p = match prop {
          js::ObjectPropertyKind::ObjectProperty(p) => p,
          js::ObjectPropertyKind::MethodProperty(m) => return Err(parsed.residue(m.span, "`defaults` entries are `key: literal`").into()),
          js::ObjectPropertyKind::SpreadProperty(_) => return Err(parsed.residue(prop.span(), "a spread in `defaults`").into()),
        };
        if p.shorthand {
          return Err(parsed.residue(p.span, "`defaults` entries are `key: literal`").into());
        }
        let key = match &p.key {
          js::PropertyKey::StaticIdentifier(id) if !p.key.is_computed() => id.name.to_string(),
          js::PropertyKey::StaticStringLiteral(s) | js::PropertyKey::StringLiteral(s) if !p.key.is_computed() => crate::lossy(s.value),
          other => return Err(parsed.residue(other.span(), "a computed key in `defaults`").into()),
        };
        out.push((key, lowerer.literal(&p.value)?));
      }
      return Ok(out);
    }
  }
  Ok(empty)
}
