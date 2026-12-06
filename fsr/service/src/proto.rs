//! A `.proto` file as a contract: messages become records, services become
//! services with unary methods and the descriptors are kept so `GrpcTransport`
//! can encode a call without generated code. Compiled by protox, so no protoc.

use std::path::Path;

use indexmap::IndexMap;
use prost_reflect::{DescriptorPool, DynamicMessage, FieldDescriptor, Kind, MessageDescriptor, MethodDescriptor, Value};
use protox::file::{ChainFileResolver, File, FileResolver, GoogleFileResolver, IncludeFileResolver};

use crate::contract::{Contract, Field, Freshness, Method, Scope, Service, Type, TypeDef};
use crate::openapi::ImportError;

/// How one contract method reaches a gRPC server: the request path and the
/// full names of its request and response messages in the pool.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct GrpcMethod {
  pub path: String,
  pub input: String,
  pub output: String,
}

/// What one `.proto` lowers to: the neutral contract, the descriptor pool the
/// transport encodes with and one `GrpcMethod` per `service.method` key.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ImportedProto {
  pub contract: Contract,
  pub(crate) pool: DescriptorPool,
  pub methods: Vec<(String, GrpcMethod)>,
}

impl ImportedProto {
  /// `args` as the wire bytes of the message named `message`, such as `shop.inventory.StockRequest`.
  pub fn encode(&self, message: &str, args: &snapfire_fsr_core::ValueMap) -> Result<Vec<u8>, String> {
    crate::grpc::encode_request(&self.descriptor(message)?, args)
  }

  /// The wire bytes of the message named `message`, as a value.
  pub fn decode(&self, message: &str, bytes: &[u8]) -> Result<snapfire_fsr_core::Value, String> {
    crate::grpc::decode_response(&self.descriptor(message)?, bytes)
  }

  fn descriptor(&self, message: &str) -> Result<prost_reflect::MessageDescriptor, String> {
    self.pool.get_message_by_name(message).ok_or_else(|| format!("no message `{message}` in the imported proto"))
  }
}

fn malformed(at: impl Into<String>, what: impl Into<String>) -> ImportError {
  ImportError::Malformed { at: at.into(), what: what.into() }
}

fn unsupported(at: impl Into<String>, what: impl Into<String>) -> ImportError {
  ImportError::Unsupported { at: at.into(), what: what.into() }
}

/// The file a `.proto` imports as `snapfire/fsr.proto` to annotate a method:
/// `option (snapfire.fsr.cache) = { ttl: "30s", tags: ["catalog"], scope: SHARED, stale: "2m" };`
/// and `option (snapfire.fsr.writes) = "catalog";`, the spelling `x-sf-cache`
/// and `x-sf-writes` have on an OpenAPI operation. Every import resolves it,
/// so no application places it.
pub const FSR_PROTO_NAME: &str = "snapfire/fsr.proto";
pub const FSR_PROTO: &str = include_str!("../proto/fsr.proto");

/// Writes `snapfire/fsr.proto` under `dir` and answers `dir`, an include path
/// for a build that compiles an annotated `.proto` itself, with protoc, protox
/// or tonic: `protox::compile([file], [clients, fsr_proto_include(&out_dir)?])`.
pub fn fsr_proto_include(dir: &Path) -> std::io::Result<std::path::PathBuf> {
  let file = dir.join(FSR_PROTO_NAME);
  if let Some(parent) = file.parent() {
    std::fs::create_dir_all(parent)?;
  }
  std::fs::write(&file, FSR_PROTO)?;
  Ok(dir.to_path_buf())
}

const CACHE_OPTION: &str = "snapfire.fsr.cache";
const WRITES_OPTION: &str = "snapfire.fsr.writes";
const SERVER_ONLY_OPTION: &str = "snapfire.fsr.server_only";

struct SourceResolver {
  name: String,
  source: String,
}

fn fsr_resolver() -> SourceResolver {
  SourceResolver { name: FSR_PROTO_NAME.to_owned(), source: FSR_PROTO.to_owned() }
}

impl FileResolver for SourceResolver {
  fn open_file(&self, name: &str) -> Result<File, protox::Error> {
    if name == self.name {
      File::from_source(name, &self.source)
    } else {
      Err(protox::Error::file_not_found(name))
    }
  }
}

/// Imports the file at `path`, resolving its imports against its directory,
/// `snapfire/fsr.proto` and the well-known Google types.
pub fn import_proto(path: &Path, default_service: &str) -> Result<ImportedProto, ImportError> {
  let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
  let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
  let mut resolver = ChainFileResolver::new();
  resolver.add(IncludeFileResolver::new(dir));
  resolver.add(fsr_resolver());
  resolver.add(GoogleFileResolver::new());
  compile(resolver, &name, default_service)
}

/// Imports proto source held in memory as `name`; only `snapfire/fsr.proto`
/// and the well-known Google types can be imported from it.
pub fn import_proto_source(name: &str, source: &str, default_service: &str) -> Result<ImportedProto, ImportError> {
  let mut resolver = ChainFileResolver::new();
  resolver.add(SourceResolver { name: name.to_owned(), source: source.to_owned() });
  resolver.add(fsr_resolver());
  resolver.add(GoogleFileResolver::new());
  compile(resolver, name, default_service)
}

fn compile<R: FileResolver + 'static>(resolver: R, name: &str, default_service: &str) -> Result<ImportedProto, ImportError> {
  let mut compiler = protox::Compiler::with_file_resolver(resolver);
  compiler.include_imports(true);
  compiler.open_file(name).map_err(|e| malformed(name, e.to_string()))?;
  let set = compiler.encode_file_descriptor_set();
  let pool = DescriptorPool::decode(set.as_slice()).map_err(|e| malformed(name, e.to_string()))?;
  let file = pool.get_file_by_name(name).ok_or_else(|| malformed(name, "the compiler did not keep the file"))?;

  let mut lower = Lower { pool: pool.clone(), types: IndexMap::new(), package: file.package_name().to_owned() };
  let services: Vec<_> = file.services().collect();
  let mut contract = Contract::new();
  let mut methods = Vec::new();
  for service in &services {
    let service_name = if services.len() == 1 { default_service.to_owned() } else { service.name().to_owned() };
    let mut def = Service::new();
    for method in service.methods() {
      let at = format!("{}.{}", service.full_name(), method.name());
      if method.is_client_streaming() || method.is_server_streaming() {
        return Err(unsupported(at, "a streaming method"));
      }
      let method_name = lower_camel(method.name());
      let params = lower.params(&method, &at)?;
      let returns = lower.returns(&method, &at)?;
      let mut lowered = Method::new(params, returns);
      if let Some(freshness) = cache_option(&pool, &method, &at)? {
        lowered = lowered.cached(freshness);
      }
      let writes = writes_option(&pool, &method, &at)?;
      if !writes.is_empty() {
        lowered = lowered.writes(writes);
      }
      def = def.method(method_name.clone(), lowered);
      methods.push((
        format!("{service_name}.{method_name}"),
        GrpcMethod { path: format!("/{}/{}", service.full_name(), method.name()), input: method.input().full_name().to_owned(), output: method.output().full_name().to_owned() },
      ));
    }
    contract = contract.service(service_name, def);
  }
  for (name, def) in lower.types {
    contract = contract.define(name, def);
  }
  contract.validate()?;
  Ok(ImportedProto { contract, pool, methods })
}

/// The value of a method option `name`, when the method carries it.
fn method_option(pool: &DescriptorPool, method: &MethodDescriptor, name: &str) -> Option<Value> {
  let extension = pool.get_extension_by_name(name)?;
  let options = method.options();
  options.has_extension(&extension).then(|| options.get_extension(&extension).into_owned())
}

/// Whether a field carries `[(snapfire.fsr.server_only) = true]`.
fn server_only_option(pool: &DescriptorPool, field: &FieldDescriptor) -> bool {
  let Some(extension) = pool.get_extension_by_name(SERVER_ONLY_OPTION) else { return false };
  let options = field.options();
  options.has_extension(&extension) && matches!(options.get_extension(&extension).as_ref(), Value::Bool(true))
}

/// `(snapfire.fsr.cache)` on a method as a `Freshness`.
fn cache_option(pool: &DescriptorPool, method: &MethodDescriptor, at: &str) -> Result<Option<Freshness>, ImportError> {
  let Some(Value::Message(cache)) = method_option(pool, method, CACHE_OPTION) else { return Ok(None) };
  let at = format!("{at} ({CACHE_OPTION})");
  let ttl = string_field(&cache, "ttl");
  if ttl.is_empty() {
    return Err(malformed(at, "a cache without a ttl"));
  }
  let scope = match cache.get_field_by_name("scope").as_deref() {
    Some(Value::EnumNumber(0)) | None => Scope::Private,
    Some(Value::EnumNumber(1)) => Scope::Shared,
    Some(Value::EnumNumber(2)) => Scope::Subject,
    other => return Err(malformed(at, format!("a scope of {other:?}"))),
  };
  let stale = cache.has_field_by_name("stale").then(|| string_field(&cache, "stale")).filter(|s| !s.is_empty());
  Ok(Some(Freshness { ttl, tags: strings_field(&cache, "tags"), scope, stale }))
}

/// `(snapfire.fsr.writes)` on a method, empty when it carries none.
fn writes_option(pool: &DescriptorPool, method: &MethodDescriptor, at: &str) -> Result<Vec<String>, ImportError> {
  match method_option(pool, method, WRITES_OPTION) {
    None => Ok(Vec::new()),
    Some(Value::List(items)) => items
      .into_iter()
      .map(|item| match item {
        Value::String(tag) => Ok(tag),
        other => Err(malformed(format!("{at} ({WRITES_OPTION})"), format!("a tag of {other:?}"))),
      })
      .collect(),
    Some(other) => Err(malformed(format!("{at} ({WRITES_OPTION})"), format!("{other:?}"))),
  }
}

fn string_field(message: &DynamicMessage, name: &str) -> String {
  match message.get_field_by_name(name).as_deref() {
    Some(Value::String(s)) => s.clone(),
    _ => String::new(),
  }
}

fn strings_field(message: &DynamicMessage, name: &str) -> Vec<String> {
  match message.get_field_by_name(name).as_deref() {
    Some(Value::List(items)) => items.iter().filter_map(|item| item.as_str().map(str::to_owned)).collect(),
    _ => Vec::new(),
  }
}

fn lower_camel(name: &str) -> String {
  let mut chars = name.chars();
  match chars.next() {
    Some(first) => first.to_lowercase().collect::<String>() + chars.as_str(),
    None => String::new(),
  }
}

struct Lower {
  pool: DescriptorPool,
  types: IndexMap<String, TypeDef>,
  package: String,
}

impl Lower {
  /// `pkg.Outer.Inner` is `OuterInner`: the package drops, nesting joins.
  fn type_name(&self, message: &MessageDescriptor) -> String {
    let full = message.full_name();
    let local = full.strip_prefix(&self.package).map(|s| s.trim_start_matches('.')).unwrap_or(full);
    local.replace('.', "")
  }

  fn params(&mut self, method: &MethodDescriptor, at: &str) -> Result<Vec<Field>, ImportError> {
    let input = method.input();
    if input.full_name() == "google.protobuf.Empty" {
      return Ok(Vec::new());
    }
    let mut params = Vec::new();
    for field in input.fields() {
      params.push(Field::new(field.name(), self.field_type(&field, &format!("{at}({})", field.name()))?));
    }
    Ok(params)
  }

  fn returns(&mut self, method: &MethodDescriptor, at: &str) -> Result<Type, ImportError> {
    let output = method.output();
    if output.full_name() == "google.protobuf.Empty" {
      return Ok(Type::Null);
    }
    self.message(&output, at)
  }

  fn message(&mut self, message: &MessageDescriptor, at: &str) -> Result<Type, ImportError> {
    if let Some(ty) = well_known(message.full_name()) {
      return ty.map_err(|what| unsupported(at, what));
    }
    let name = self.type_name(message);
    if !self.types.contains_key(&name) {
      self.types.insert(name.clone(), TypeDef::open_record(Vec::new()));
      let mut fields = Vec::new();
      for field in message.fields() {
        let ty = self.field_type(&field, &format!("{}.{}", message.full_name(), field.name()))?;
        fields.push(Field::new(field.name(), ty).server_only(server_only_option(&self.pool, &field)));
      }
      self.types.insert(name.clone(), TypeDef::open_record(fields));
    }
    Ok(Type::named(name))
  }

  fn field_type(&mut self, field: &FieldDescriptor, at: &str) -> Result<Type, ImportError> {
    if field.is_map() {
      let Kind::Message(entry) = field.kind() else { return Err(malformed(at, "a map field without an entry message")) };
      let key = entry.map_entry_key_field();
      if !matches!(key.kind(), Kind::String) {
        return Err(unsupported(at, format!("a map keyed by {}", describe(&key.kind()))));
      }
      let value = entry.map_entry_value_field();
      return Ok(Type::map(self.scalar_or_message(&value.kind(), at)?));
    }
    let inner = self.scalar_or_message(&field.kind(), at)?;
    if field.is_list() {
      return Ok(Type::list(inner));
    }
    let nullable = matches!(field.kind(), Kind::Message(_)) || field.supports_presence() || field.containing_oneof().is_some();
    Ok(if nullable && !matches!(inner, Type::Optional(_)) { Type::optional(inner) } else { inner })
  }

  fn scalar_or_message(&mut self, kind: &Kind, at: &str) -> Result<Type, ImportError> {
    Ok(match kind {
      Kind::Double => Type::F64,
      Kind::Float => Type::F32,
      Kind::Int32 | Kind::Sint32 | Kind::Sfixed32 => Type::I32,
      Kind::Int64 | Kind::Sint64 | Kind::Sfixed64 => Type::I64,
      Kind::Uint32 | Kind::Fixed32 => Type::U32,
      Kind::Uint64 | Kind::Fixed64 => Type::U64,
      Kind::Bool => Type::Bool,
      Kind::String => Type::Str,
      Kind::Bytes => Type::Bytes,
      Kind::Enum(_) => Type::Str,
      Kind::Message(message) => {
        let message = self.pool.get_message_by_name(message.full_name()).unwrap_or_else(|| message.clone());
        self.message(&message, at)?
      }
    })
  }
}

fn describe(kind: &Kind) -> String {
  match kind {
    Kind::Message(m) => m.full_name().to_owned(),
    Kind::Enum(e) => e.full_name().to_owned(),
    other => format!("{other:?}").to_lowercase(),
  }
}

/// The Google well-known types the JSON mapping renders as scalars and the
/// ones the value model has no shape for.
fn well_known(full_name: &str) -> Option<Result<Type, String>> {
  Some(match full_name {
    "google.protobuf.Timestamp" | "google.protobuf.Duration" => Ok(Type::Str),
    "google.protobuf.StringValue" => Ok(Type::optional(Type::Str)),
    "google.protobuf.BytesValue" => Ok(Type::optional(Type::Bytes)),
    "google.protobuf.BoolValue" => Ok(Type::optional(Type::Bool)),
    "google.protobuf.Int32Value" => Ok(Type::optional(Type::I32)),
    "google.protobuf.Int64Value" => Ok(Type::optional(Type::I64)),
    "google.protobuf.UInt32Value" => Ok(Type::optional(Type::U32)),
    "google.protobuf.UInt64Value" => Ok(Type::optional(Type::U64)),
    "google.protobuf.FloatValue" => Ok(Type::optional(Type::F32)),
    "google.protobuf.DoubleValue" => Ok(Type::optional(Type::F64)),
    "google.protobuf.Empty" => Ok(Type::Null),
    "google.protobuf.Struct" | "google.protobuf.Value" | "google.protobuf.ListValue" => Ok(Type::Dynamic),
    "google.protobuf.Any" | "google.protobuf.FieldMask" => Err(format!("{full_name}, which the value model has no shape for")),
    _ => return None,
  })
}
