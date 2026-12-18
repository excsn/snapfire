//! The application's own Rust, read the way a body is read: syntactically,
//! without compiling it. A `#[native]` `impl` block names the methods a body
//! may reach as `ctx.native.<module>.<method>()`, typed from the structs and
//! enums beside it. A `#[service]` `impl` block is named and placed here and
//! its contract is asked of the built binary, see [`crate::linked`].

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::BuildError;

/// One method a body may call.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct NativeMethod {
  /// The name a body calls it by: `list_rooms` reads as `listRooms`.
  pub name: String,
  pub args: Vec<(String, String)>,
  pub returns: String,
  /// `fn` rather than `async fn`, so it can answer without suspending.
  pub is_sync: bool,
  /// `#[tool]`: the method is also a tool.
  pub tool: Option<ToolMark>,
  /// The method's doc comment, each line without its leading space.
  pub doc: Option<String>,
  /// The arguments as a JSON Schema object, keyed by their camelCase names.
  pub input_schema: serde_json::Value,
  /// The answer as a JSON Schema when it is a record, which MCP's structured output requires.
  pub output_schema: Option<serde_json::Value>,
  /// The Rust name, `replace_all`, which the tool's name is made from.
  pub rust_name: String,
}

/// What `#[tool(...)]` said about a tool.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ToolMark {
  pub read_only: bool,
  pub destructive: bool,
  pub idempotent: bool,
}

/// One module, under the name the host registers it with.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct NativeModule {
  pub name: String,
  pub rust_type: String,
  pub methods: Vec<NativeMethod>,
}

/// A struct or an enum a method mentions, so the declaration can name its
/// fields or its arms. `variants` is the enum's arms, each a tag and the
/// TypeScript of its payload, and `None` for a struct.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct NativeType {
  pub name: String,
  pub fields: Vec<(String, String)>,
  pub variants: Option<Vec<(String, Option<String>)>>,
}

/// The structs and enums under `src/`, by name.
struct Items {
  structs: HashMap<String, syn::ItemStruct>,
  enums: HashMap<String, syn::ItemEnum>,
}

/// One `#[service]` block, under the name a body calls it by and the file it
/// was read from, relative to the project. Its contract comes from the built
/// binary, see [`crate::linked`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct RustService {
  pub name: String,
  pub rust_type: String,
  pub file: String,
}

#[derive(Debug, Default, Clone, PartialEq)]
#[non_exhaustive]
pub struct Natives {
  pub modules: Vec<NativeModule>,
  pub types: Vec<NativeType>,
  pub services: Vec<RustService>,
}

impl Natives {
  pub fn is_empty(&self) -> bool {
    self.modules.is_empty()
  }
}

/// Every `.rs` file under `dir`, read for `#[native]` and `#[service]` impls
/// and the types they name. A directory that does not exist is not an error:
/// an application with no Rust has no natives.
pub fn read(dir: &Path) -> Result<Natives, BuildError> {
  let mut sources = Vec::new();
  collect(dir, &mut sources)?;
  let mut files = Vec::new();
  for (path, text) in &sources {
    let file = syn::parse_file(text).map_err(|e| BuildError::Manifest(path.clone(), format!("native read: {e}")))?;
    files.push((path.clone(), file));
  }
  let mut items = Items { structs: HashMap::new(), enums: HashMap::new() };
  for (_, file) in &files {
    for item in &file.items {
      match item {
        syn::Item::Struct(s) => {
          items.structs.entry(s.ident.to_string()).or_insert_with(|| s.clone());
        }
        syn::Item::Enum(e) => {
          items.enums.entry(e.ident.to_string()).or_insert_with(|| e.clone());
        }
        _ => {}
      }
    }
  }
  let mut found = Natives::default();
  for (path, file) in &files {
    read_file(path, dir, file, &items, &mut found)?;
  }
  found.modules.sort_by(|a, b| a.name.cmp(&b.name));
  found.types.sort_by(|a, b| a.name.cmp(&b.name));
  found.types.dedup();
  found.services.sort_by(|a, b| a.name.cmp(&b.name));
  Ok(found)
}

fn collect(dir: &Path, out: &mut Vec<(PathBuf, String)>) -> Result<(), BuildError> {
  let Ok(entries) = std::fs::read_dir(dir) else {
    return Ok(());
  };
  let mut paths: Vec<_> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
  paths.sort();
  for path in paths {
    if path.is_dir() {
      collect(&path, out)?;
    } else if path.extension().is_some_and(|e| e == "rs") {
      let text = std::fs::read_to_string(&path).map_err(|e| BuildError::Io(path.clone(), e))?;
      out.push((path, text));
    }
  }
  Ok(())
}

fn read_file(
  path: &Path,
  dir: &Path,
  file: &syn::File,
  items: &Items,
  out: &mut Natives,
) -> Result<(), BuildError> {
  let mut wanted: Vec<String> = Vec::new();
  for item in &file.items {
    let syn::Item::Impl(block) = item else { continue };
    let Some(rust_type) = type_name(&block.self_ty) else { continue };
    if block.attrs.iter().any(|a| is_attr(a, "service")) {
      let file = match path.strip_prefix(dir.parent().unwrap_or(dir)) {
        Ok(rel) => rel.display().to_string(),
        Err(_) => path.display().to_string(),
      };
      out.services.push(RustService { name: snake(&rust_type), rust_type, file });
      continue;
    }
    let Some(attr) = block.attrs.iter().find(|a| is_attr(a, "native")) else { continue };
    let name = match declared_name(attr) {
      Ok(declared) => declared.unwrap_or_else(|| snake(&rust_type)),
      Err(e) => return Err(BuildError::Manifest(path.to_path_buf(), format!("`#[native]` on `{rust_type}`: {e}"))),
    };
    let mut methods = Vec::new();
    for item in &block.items {
      let syn::ImplItem::Fn(f) = item else { continue };
      if !matches!(f.vis, syn::Visibility::Public(_)) {
        continue;
      }
      if f.sig.ident == "then" {
        return Err(BuildError::Manifest(path.to_path_buf(), format!("`{rust_type}::then`: a native method named `then` makes TypeScript read its module as a promise; give it another name")));
      }
      let mut args = Vec::new();
      for arg in &f.sig.inputs {
        let syn::FnArg::Typed(typed) = arg else { continue };
        let syn::Pat::Ident(name) = &*typed.pat else { continue };
        let ts = ts_type(&typed.ty, &mut wanted);
        args.push((camel(&name.ident.to_string()), ts));
      }
      let returns = match &f.sig.output {
        syn::ReturnType::Default => "void".to_owned(),
        syn::ReturnType::Type(_, ty) => ts_type(ty, &mut wanted),
      };
      let mut properties = serde_json::Map::new();
      let mut required = Vec::new();
      for arg in &f.sig.inputs {
        let syn::FnArg::Typed(typed) = arg else { continue };
        let syn::Pat::Ident(name) = &*typed.pat else { continue };
        let key = camel(&name.ident.to_string());
        if !is_option(&typed.ty) {
          required.push(serde_json::Value::String(key.clone()));
        }
        properties.insert(key, schema(&typed.ty, items, &mut Vec::new()));
      }
      let mut input_schema = serde_json::json!({ "type": "object", "properties": properties });
      if !required.is_empty() {
        input_schema["required"] = serde_json::Value::Array(required);
      }
      let output_schema = match &f.sig.output {
        syn::ReturnType::Type(_, ty) => Some(schema(ty, items, &mut Vec::new())).filter(|s| s["type"] == "object"),
        syn::ReturnType::Default => None,
      };
      methods.push(NativeMethod {
        name: camel(&f.sig.ident.to_string()),
        args,
        returns,
        is_sync: f.sig.asyncness.is_none(),
        tool: tool_mark(&f.attrs),
        doc: doc_of(&f.attrs),
        input_schema,
        output_schema,
        rust_name: f.sig.ident.to_string().trim_start_matches("r#").to_owned(),
      });
    }
    out.modules.push(NativeModule { name, rust_type, methods });
  }

  let mut seen = Vec::new();
  while let Some(name) = wanted.pop() {
    if seen.contains(&name) {
      continue;
    }
    seen.push(name.clone());
    if let Some(s) = items.structs.get(&name) {
      let fields = ts_fields(s.fields.iter().filter(|f| matches!(f.vis, syn::Visibility::Public(_))), &mut wanted);
      out.types.push(NativeType { name, fields, variants: None });
      continue;
    }
    let Some(e) = items.enums.get(&name) else { continue };
    let mut variants = Vec::new();
    for variant in &e.variants {
      let payload = match &variant.fields {
        syn::Fields::Unit => None,
        syn::Fields::Unnamed(f) if f.unnamed.len() == 1 => Some(ts_type(&f.unnamed[0].ty, &mut wanted)),
        syn::Fields::Unnamed(_) => Some("unknown".to_owned()),
        syn::Fields::Named(f) => {
          let payload = format!("{name}{}", variant.ident);
          let fields = ts_fields(f.named.iter(), &mut wanted);
          out.types.push(NativeType { name: payload.clone(), fields, variants: None });
          Some(payload)
        }
      };
      variants.push((variant_tag(variant), payload));
    }
    out.types.push(NativeType { name, fields: Vec::new(), variants: Some(variants) });
  }
  Ok(())
}

/// Each named field as a TypeScript key and type, `?` on a field
/// `#[record(optional)]` may leave out.
fn ts_fields<'a>(fields: impl Iterator<Item = &'a syn::Field>, wanted: &mut Vec<String>) -> Vec<(String, String)> {
  let mut out = Vec::new();
  for field in fields {
    let Some(ident) = &field.ident else { continue };
    let key = match record_attrs(field).1 {
      true => format!("{}?", field_key(field, ident)),
      false => field_key(field, ident),
    };
    out.push((key, ts_type(&field.ty, wanted)));
  }
  out
}

/// A variant's tag as the `Record` derive writes it: `#[record(name = "...")]`
/// when written, the variant's name with its first letter lowered otherwise.
fn variant_tag(variant: &syn::Variant) -> String {
  let mut named = None;
  for attr in variant.attrs.iter().filter(|a| a.path().is_ident("record")) {
    let _ = attr.parse_nested_meta(|meta| {
      if meta.path.is_ident("name") {
        named = Some(meta.value()?.parse::<syn::LitStr>()?.value());
      }
      Ok(())
    });
  }
  named.unwrap_or_else(|| {
    let name = variant.ident.to_string();
    let name = name.strip_prefix("r#").unwrap_or(&name).to_owned();
    let mut chars = name.chars();
    match chars.next() {
      Some(first) => first.to_lowercase().chain(chars).collect(),
      None => String::new(),
    }
  })
}

/// The name `#[native(name = "...")]` gives, if it gives one.
fn declared_name(attr: &syn::Attribute) -> syn::Result<Option<String>> {
  if matches!(attr.meta, syn::Meta::Path(_)) {
    return Ok(None);
  }
  let mut named = None;
  attr.parse_nested_meta(|meta| {
    if meta.path.is_ident("name") {
      named = Some(meta.value()?.parse::<syn::LitStr>()?.value());
      Ok(())
    } else {
      Err(meta.error("takes `name = \"...\"` and nothing else"))
    }
  })?;
  Ok(named)
}

fn is_attr(attr: &syn::Attribute, name: &str) -> bool {
  attr.path().segments.last().is_some_and(|s| s.ident == name)
}

fn type_name(ty: &syn::Type) -> Option<String> {
  match ty {
    syn::Type::Path(p) => p.path.segments.last().map(|s| s.ident.to_string()),
    _ => None,
  }
}

fn generic_args(segment: &syn::PathSegment) -> Vec<&syn::Type> {
  let syn::PathArguments::AngleBracketed(a) = &segment.arguments else { return Vec::new() };
  a.args
    .iter()
    .filter_map(|arg| match arg {
      syn::GenericArgument::Type(t) => Some(t),
      _ => None,
    })
    .collect()
}

/// The TypeScript a Rust type reads as. A type outside the value model is
/// `unknown` rather than a guess and a named struct is recorded so its own
/// declaration is written beside it.
fn ts_type(ty: &syn::Type, wanted: &mut Vec<String>) -> String {
  match ty {
    syn::Type::Reference(r) => ts_type(&r.elem, wanted),
    syn::Type::Path(p) => {
      let Some(last) = p.path.segments.last() else { return "unknown".to_owned() };
      let name = last.ident.to_string();
      let inner = |wanted: &mut Vec<String>| -> Option<String> { generic_args(last).first().map(|t| ts_type(t, wanted)) };
      match name.as_str() {
        "String" | "str" | "PathBuf" | "Path" => "string".to_owned(),
        "bool" => "boolean".to_owned(),
        "f32" | "f64" | "i8" | "i16" | "i32" | "u8" | "u16" | "u32" => "number".to_owned(),
        "i64" | "u64" | "i128" | "u128" | "usize" | "isize" => "bigint".to_owned(),
        "Option" => match inner(wanted) {
          Some(t) => format!("{t} | null"),
          None => "unknown".to_owned(),
        },
        "Vec" => match generic_args(last).first() {
          Some(item) if type_name(item).as_deref() == Some("u8") => "Uint8Array".to_owned(),
          Some(item) => match ts_type(item, wanted) {
            union if union.contains(" | ") => format!("({union})[]"),
            plain => format!("{plain}[]"),
          },
          None => "unknown[]".to_owned(),
        },
        "Result" => inner(wanted).unwrap_or_else(|| "unknown".to_owned()),
        "Value" | "Dynamic" => "unknown".to_owned(),
        other => {
          wanted.push(other.to_owned());
          other.to_owned()
        }
      }
    }
    _ => "unknown".to_owned(),
  }
}

/// `#[tool]` or `#[tool(read_only, ...)]` among `attrs`.
fn tool_mark(attrs: &[syn::Attribute]) -> Option<ToolMark> {
  let attr = attrs.iter().find(|a| is_attr(a, "tool"))?;
  let mut mark = ToolMark::default();
  if matches!(attr.meta, syn::Meta::List(_)) {
    let _ = attr.parse_nested_meta(|meta| {
      if meta.path.is_ident("read_only") {
        mark.read_only = true;
      } else if meta.path.is_ident("destructive") {
        mark.destructive = true;
      } else if meta.path.is_ident("idempotent") {
        mark.idempotent = true;
      }
      Ok(())
    });
  }
  Some(mark)
}

/// The `///` lines among `attrs`, each without its first space, joined and trimmed. `None` when there are none.
fn doc_of(attrs: &[syn::Attribute]) -> Option<String> {
  let lines: Vec<String> = attrs
    .iter()
    .filter(|a| a.path().is_ident("doc"))
    .filter_map(|a| match &a.meta {
      syn::Meta::NameValue(nv) => match &nv.value {
        syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(s), .. }) => Some(s.value()),
        _ => None,
      },
      _ => None,
    })
    .map(|line| line.strip_prefix(' ').map(str::to_owned).unwrap_or(line))
    .collect();
  let text = lines.join("\n").trim().to_owned();
  (!text.is_empty()).then_some(text)
}

fn is_option(ty: &syn::Type) -> bool {
  matches!(ty, syn::Type::Path(p) if p.path.segments.last().is_some_and(|s| s.ident == "Option"))
}

/// How deep a record may nest inside a schema before it is left open, which also ends a type that contains itself.
const SCHEMA_DEPTH: usize = 8;

/// The JSON Schema of what a Rust type crosses as: plain JSON, a record as an object keyed as the `Record` derive keys
/// it and an enum as its tagged union. A type outside the value model is an open `{}`.
fn schema(ty: &syn::Type, items: &Items, inside: &mut Vec<String>) -> serde_json::Value {
  use serde_json::json;
  let syn::Type::Path(p) = ty else {
    return match ty {
      syn::Type::Reference(r) => schema(&r.elem, items, inside),
      _ => json!({}),
    };
  };
  let Some(last) = p.path.segments.last() else { return json!({}) };
  let first = || generic_args(last).first().copied();
  match last.ident.to_string().as_str() {
    "String" | "str" => json!({ "type": "string" }),
    "PathBuf" | "Path" => json!({ "type": "string", "format": "path" }),
    "bool" => json!({ "type": "boolean" }),
    "f32" | "f64" | "i8" | "i16" | "i32" | "u8" | "u16" | "u32" | "i64" | "u64" | "i128" | "u128" | "usize" | "isize" => json!({ "type": "number" }),
    "Option" => match first().map(|t| schema(t, items, inside)) {
      Some(mut inner) => match inner.get("type").cloned() {
        Some(serde_json::Value::String(t)) => {
          inner["type"] = json!([t, "null"]);
          inner
        }
        _ => json!({ "anyOf": [inner, { "type": "null" }] }),
      },
      None => json!({}),
    },
    "Vec" => match first() {
      Some(item) if type_name(item).as_deref() == Some("u8") => json!({}),
      Some(item) => json!({ "type": "array", "items": schema(item, items, inside) }),
      None => json!({ "type": "array" }),
    },
    "Result" | "Box" | "Arc" => first().map(|t| schema(t, items, inside)).unwrap_or_else(|| json!({})),
    name if inside.len() >= SCHEMA_DEPTH || inside.iter().any(|held| held == name) => json!({}),
    name => {
      inside.push(name.to_owned());
      let answer = record_schema(name, items, inside);
      inside.pop();
      answer
    }
  }
}

fn record_schema(name: &str, items: &Items, inside: &mut Vec<String>) -> serde_json::Value {
  use serde_json::json;
  if let Some(s) = items.structs.get(name) {
    let mut properties = serde_json::Map::new();
    let mut required = Vec::new();
    for field in s.fields.iter().filter(|f| matches!(f.vis, syn::Visibility::Public(_))) {
      let Some(ident) = &field.ident else { continue };
      let key = field_key(field, ident);
      let mut field_schema = schema(&field.ty, items, inside);
      if let Some(doc) = doc_of(&field.attrs) {
        field_schema["description"] = json!(doc);
      }
      if !record_attrs(field).1 {
        required.push(json!(key.clone()));
      }
      properties.insert(key, field_schema);
    }
    return json!({ "type": "object", "properties": properties, "required": required });
  }
  let Some(e) = items.enums.get(name) else { return json!({}) };
  let arms: Vec<serde_json::Value> = e
    .variants
    .iter()
    .map(|variant| {
      let tag = variant_tag(variant);
      let payload = match &variant.fields {
        syn::Fields::Unit => None,
        syn::Fields::Unnamed(f) if f.unnamed.len() == 1 => Some(schema(&f.unnamed[0].ty, items, inside)),
        syn::Fields::Unnamed(_) => Some(json!({})),
        syn::Fields::Named(f) => {
          let mut properties = serde_json::Map::new();
          for field in &f.named {
            let Some(ident) = &field.ident else { continue };
            properties.insert(field_key(field, ident), schema(&field.ty, items, inside));
          }
          let required: Vec<serde_json::Value> = properties.keys().map(|k| json!(k)).collect();
          Some(json!({ "type": "object", "properties": properties, "required": required }))
        }
      };
      match payload {
        None => json!({ "type": "object", "properties": { "tag": { "const": tag } }, "required": ["tag"] }),
        Some(payload) => json!({ "type": "object", "properties": { "tag": { "const": tag }, "payload": payload }, "required": ["tag", "payload"] }),
      }
    })
    .collect();
  json!({ "oneOf": arms })
}

/// `generated/tools.json`: every `#[tool]` method as a tool named `<module>_<method>`, with the module and the
/// method name the host dispatches it to. An application with none writes an empty list.
pub fn tools_file(found: &Natives) -> String {
  tools_file_with_guide(found, &[])
}

/// `tools_file` with the guide's chapters under `guide`, left out when there are none.
pub fn tools_file_with_guide(found: &Natives, guide: &[snapfire_fsr_host::tools::Chapter]) -> String {
  use serde_json::json;
  let mut tools = Vec::new();
  for module in &found.modules {
    for method in &module.methods {
      let Some(mark) = method.tool else { continue };
      let mut tool = json!({
        "name": format!("{}_{}", module.name, method.rust_name),
        "module": module.name,
        "method": method.name,
        "inputSchema": method.input_schema,
      });
      if let Some(doc) = &method.doc {
        tool["description"] = json!(doc);
      }
      if let Some(output) = &method.output_schema {
        tool["outputSchema"] = output.clone();
      }
      if mark.read_only {
        tool["annotations"] = json!({ "readOnlyHint": true });
      } else if mark.destructive || mark.idempotent {
        tool["annotations"] = json!({ "readOnlyHint": false, "destructiveHint": mark.destructive, "idempotentHint": mark.idempotent });
      }
      tools.push(tool);
    }
  }
  let mut manifest = json!({ "tools": tools });
  if !guide.is_empty() {
    manifest["guide"] = json!(guide);
  }
  serde_json::to_string_pretty(&manifest).expect("tools serialize") + "\n"
}

/// `generated/native.d.ts`: the modules as `ctx.native` sees them.
pub fn declarations(found: &Natives) -> String {
  let mut out = String::from("// Generated by fsr build from the `#[native]` impls. Do not edit.\n\n");
  for ty in &found.types {
    if let Some(variants) = &ty.variants {
      let arms: Vec<String> = variants
        .iter()
        .map(|(tag, payload)| match payload {
          None => format!("{{ tag: \"{tag}\" }}"),
          Some(payload) => format!("{{ tag: \"{tag}\"; payload: {payload} }}"),
        })
        .collect();
      let _ = match arms.is_empty() {
        true => writeln!(out, "export type {} = never;", ty.name),
        false => writeln!(out, "export type {} =\n  | {};", ty.name, arms.join("\n  | ")),
      };
      let tag = format!("{}Tag", ty.name);
      if !found.types.iter().any(|other| other.name == tag) {
        let _ = writeln!(out, "export type {tag} = {}[\"tag\"];", ty.name);
      }
      out.push('\n');
      continue;
    }
    let _ = writeln!(out, "export interface {} {{", ty.name);
    for (name, ts) in &ty.fields {
      let _ = writeln!(out, "  {name}: {ts};");
    }
    out.push_str("}\n\n");
  }
  out.push_str("export interface Natives {\n");
  for module in &found.modules {
    let _ = writeln!(out, "  {}: {{", module.name);
    for m in &module.methods {
      let args: Vec<String> = m.args.iter().map(|(n, t)| format!("{n}: {t}")).collect();
      let input = match args.is_empty() {
        true => String::new(),
        false => format!("input: {{ {} }}", args.join("; ")),
      };
      let returns = match m.is_sync {
        true => m.returns.clone(),
        false => format!("Promise<{}>", m.returns),
      };
      let _ = writeln!(out, "    {}({input}): {returns};", m.name);
    }
    out.push_str("  };\n");
  }
  out.push_str("}\n");
  out
}

/// A record field's key: `#[record(name = "...")]` when written, the field
/// camelCased otherwise, as the `Record` derive keys it.
fn field_key(field: &syn::Field, ident: &syn::Ident) -> String {
  record_attrs(field).0.unwrap_or_else(|| camel(&ident.to_string()))
}

/// `#[record(...)]` on a field: the key `name` gives it and whether
/// `optional` leaves the key out on `None`, read as the derive reads them.
fn record_attrs(field: &syn::Field) -> (Option<String>, bool) {
  let mut named = None;
  let mut optional = false;
  for attr in field.attrs.iter().filter(|a| a.path().is_ident("record")) {
    let _ = attr.parse_nested_meta(|meta| {
      if meta.path.is_ident("name") {
        named = Some(meta.value()?.parse::<syn::LitStr>()?.value());
      } else if meta.path.is_ident("optional") {
        optional = true;
      }
      Ok(())
    });
  }
  (named, optional)
}

fn camel(name: &str) -> String {
  let name = name.strip_prefix("r#").unwrap_or(name);
  let mut out = String::with_capacity(name.len());
  let mut upper = false;
  for c in name.chars() {
    match c {
      '_' => upper = true,
      c if upper => {
        out.extend(c.to_uppercase());
        upper = false;
      }
      c => out.push(c),
    }
  }
  out
}

/// `Rooms` registers as `rooms`, which is the name a body calls it by unless
/// the host says otherwise.
fn snake(name: &str) -> String {
  let mut out = String::with_capacity(name.len() + 4);
  for (i, c) in name.chars().enumerate() {
    if c.is_ascii_uppercase() {
      if i > 0 {
        out.push('_');
      }
      out.extend(c.to_lowercase());
    } else {
      out.push(c);
    }
  }
  out
}
