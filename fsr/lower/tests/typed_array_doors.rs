//! A typed array a body makes leaves it in the value model's form through each door: a service argument, the body's answer, a session write and an island's props. Bytes that come in read as a `Uint8Array`.

use std::path::PathBuf;
use std::sync::Arc;

use futures::future::BoxFuture;
use parking_lot::Mutex;
use snapfire_fsr_core::{TypedArray, TypedElement, Value, ValueMap};
use snapfire_fsr_ir::render::{prepare, Components};
use snapfire_fsr_ir::Interpreter;
use snapfire_fsr_lower::component::ComponentSet;
use snapfire_fsr_runtime::{RequestCtx, ServiceCaller, ServiceError, ServiceHandle};

#[derive(Default)]
struct Vault(Mutex<Vec<ValueMap>>);

impl ServiceCaller for Vault {
  fn call(&self, _service: &str, method: &str, args: ValueMap) -> BoxFuture<'static, Result<Value, ServiceError>> {
    let answer = if method == "get" { Value::Bytes(b"hello".to_vec()) } else { Value::Null };
    self.0.lock().push(args);
    Box::pin(async move { Ok(answer) })
  }
}

fn ctx(vault: &Arc<Vault>) -> RequestCtx {
  let mut ctx = RequestCtx::anonymous(Default::default());
  ctx.services = ServiceHandle::new(vault.clone());
  ctx
}

fn field(fields: &ValueMap, name: &str) -> Value {
  fields.get(name).cloned().unwrap_or_else(|| panic!("no `{name}` in {fields:?}"))
}

fn loaded(source: &str, ctx: &RequestCtx) -> ValueMap {
  let body = snapfire_fsr_lower::lower_loader("page.loader.ts", source).unwrap_or_else(|e| panic!("{e}"));
  match futures::executor::block_on(Interpreter::default().run(&body, ctx, None)).map(|outcome| outcome.value) {
    Ok(Value::Map(fields)) => fields,
    Ok(other) => panic!("{other:?}"),
    Err(fail) => panic!("{}", fail.message),
  }
}

fn f32s(items: &[f32]) -> Value {
  Value::TypedArray(TypedArray::from_f32s(items))
}

fn i16s(items: &[i16]) -> Value {
  Value::TypedArray(TypedArray::from_i16s(items))
}

fn i64s(items: &[i64]) -> Value {
  Value::TypedArray(TypedArray::from_i64s(items))
}

const HEAD: &str = "import type { Ctx } from \"@snapfire/fsr/host\";\n";

#[test]
fn a_typed_array_given_to_a_service_is_the_value_model_s() {
  let source = format!("{HEAD}export async function load({{ services }}: Ctx) {{\n  const written = new Uint8Array(2);\n  written[0] = 260;\n  written[1] = 9;\n  await services.vault.put({{ text: new TextEncoder().encode(\"hi\"), made: new Uint8Array([1, 2]), written, decoded: Uint8Array.fromBase64(\"aGk=\"), samples: new Float32Array([1.5, -2]), big: new BigInt64Array([5n, -1n]), wide: new BigUint64Array([18446744073709551615n]), clamped: new Uint8ClampedArray([300, -5, 7.5]), half: new Float16Array([1.5, 1.337]), nested: {{ inner: [new Int16Array([-2, 40000])] }} }});\n  return {{}};\n}}\n");
  let vault = Arc::new(Vault::default());
  loaded(&source, &ctx(&vault));
  let calls = vault.0.lock().clone();
  let args = &calls[0];
  assert_eq!(field(args, "text"), Value::Bytes(b"hi".to_vec()));
  assert_eq!(field(args, "made"), Value::Bytes(vec![1, 2]));
  assert_eq!(field(args, "written"), Value::Bytes(vec![4, 9]));
  assert_eq!(field(args, "decoded"), Value::Bytes(b"hi".to_vec()));
  assert_eq!(field(args, "samples"), f32s(&[1.5, -2.0]));
  assert_eq!(field(args, "big"), i64s(&[5, -1]));
  assert_eq!(field(args, "wide"), Value::TypedArray(TypedArray::from_u64s(&[u64::MAX])));
  assert_eq!(field(args, "clamped"), Value::TypedArray(TypedArray::from_clamped(&[255, 0, 8])));
  let Value::TypedArray(half) = field(args, "half") else { panic!("{args:?}") };
  assert_eq!((half.element(), half.items()), (TypedElement::Float16, vec![Value::F64(1.5), Value::F64(1.3369140625)]));
  let mut nested = ValueMap::default();
  nested.insert("inner".to_owned(), Value::seq(vec![i16s(&[-2, -25536])]));
  assert_eq!(field(args, "nested"), Value::Map(nested));
}

#[test]
fn a_typed_array_a_body_answers_is_the_value_model_s() {
  let source = format!("{HEAD}export async function load() {{\n  return {{ text: new TextEncoder().encode(\"hi\"), samples: new Float32Array([1.5]), sliced: new Uint8Array([1, 2, 3]).slice(1), list: [new Int16Array([-2])], plain: [1, 2] }};\n}}\n");
  let fields = loaded(&source, &RequestCtx::anonymous(Default::default()));
  assert_eq!(field(&fields, "text"), Value::Bytes(b"hi".to_vec()));
  assert_eq!(field(&fields, "samples"), f32s(&[1.5]));
  assert_eq!(field(&fields, "sliced"), Value::Bytes(vec![2, 3]));
  assert_eq!(field(&fields, "list"), Value::seq(vec![i16s(&[-2])]));
  assert_eq!(field(&fields, "plain"), Value::seq(vec![Value::F64(1.0), Value::F64(2.0)]), "an array of numbers stays one");
}

#[test]
fn a_typed_array_written_to_the_session_is_the_value_model_s() {
  let source = format!("{HEAD}export async function POST({{ session }}: Ctx) {{\n  session.blob = new TextEncoder().encode(\"hi\");\n  session.samples = new Float32Array([1.5]);\n  return {{}};\n}}\n");
  let handlers = snapfire_fsr_lower::lower_handlers("routes/api/route.ts", &source).unwrap_or_else(|e| panic!("{e}"));
  let ctx = RequestCtx::anonymous(Default::default());
  futures::executor::block_on(Interpreter::default().run(&handlers[0].body, &ctx, None)).unwrap_or_else(|f| panic!("{}", f.message));
  assert_eq!(ctx.session.get("blob"), Some(Value::Bytes(b"hi".to_vec())));
  assert_eq!(ctx.session.get("samples"), Some(f32s(&[1.5])));
}

#[test]
fn bytes_a_service_answers_read_as_a_uint8array_and_leave_as_bytes() {
  let source = format!("{HEAD}function head(bytes: Uint8Array): Uint8Array {{\n  return bytes.slice(0, 2);\n}}\nfunction size(bytes: Uint8Array): number {{\n  return bytes.length + bytes[0];\n}}\nexport async function load({{ services }}: Ctx) {{\n  const blob: Uint8Array = await services.vault.get({{}});\n  await services.vault.put({{ data: blob }});\n  return {{ head: head(blob), size: size(blob), same: blob, text: new TextDecoder().decode(blob) }};\n}}\n");
  let vault = Arc::new(Vault::default());
  let fields = loaded(&source, &ctx(&vault));
  assert_eq!(field(&fields, "head"), Value::Bytes(b"he".to_vec()));
  assert_eq!(field(&fields, "size"), Value::F64(5.0 + 104.0));
  assert_eq!(field(&fields, "same"), Value::Bytes(b"hello".to_vec()));
  assert_eq!(field(&fields, "text"), Value::str("hello"));
  assert_eq!(field(&vault.0.lock()[1], "data"), Value::Bytes(b"hello".to_vec()));
}

fn app(tag: &str, files: &[(&str, &str)]) -> PathBuf {
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr_typed_array_doors_{}_{tag}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  for (name, text) in files {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
  }
  dir
}

#[test]
fn an_island_mounts_with_a_typed_array_prop_in_the_value_model_s_form() {
  let island = "import { useState } from \"react\";\nexport default function Viewer({ bytes, samples }: { bytes: Uint8Array; samples: Float32Array }) {\n  const [n, setN] = useState(0);\n  return <button onClick={() => setN(n + 1)}>{bytes.length}{samples.length}{n}</button>;\n}\n";
  let page = "import Viewer from \"@src/Viewer\";\nexport default function Page() {\n  return <Viewer bytes={new TextEncoder().encode(\"hi\")} samples={new Float32Array([1.5])} />;\n}\n";
  let dir = app("island", &[("src/Viewer.tsx", island), ("routes/page.tsx", page)]);
  let mut set = ComponentSet::new(&dir);
  let lowered = set.lower("routes/page.tsx#default").map_err(|e| e.to_string());
  std::fs::remove_dir_all(&dir).unwrap();
  lowered.unwrap_or_else(|e| panic!("{e}"));
  set.settle_fills();
  assert!(set.browser_only.is_empty(), "{:?}", set.browser_only.first().map(|(module, residue)| format!("{module}: {}", residue.message)));
  let library: Components = set.components.iter().map(|(module, component)| (module.clone(), Arc::new(prepare(component)))).collect();
  let module = "routes/page.tsx#default";
  let rendered = Interpreter::default().with_consts(Some(Arc::new(set.consts.clone()))).render_module(module, &library[module], &ValueMap::default(), &library).unwrap_or_else(|e| panic!("{e:?}"));
  assert_eq!(rendered.islands[0].body.html, "<button>210</button>");
  let mount = rendered.islands[0].mount_props();
  assert_eq!(mount.get("bytes"), Some(&Value::Bytes(b"hi".to_vec())));
  assert_eq!(mount.get("samples"), Some(&f32s(&[1.5])));
}

#[test]
fn bytes_a_service_answers_write_as_a_uint8array_does() {
  let source = format!("{HEAD}function hex(bytes: Uint8Array): string {{\n  return bytes.toHex();\n}}\nexport async function load({{ services }}: Ctx) {{\n  const bytes = await services.vault.get({{}});\n  const made = new TextEncoder().encode(\"hello\");\n  return {{ text: String(bytes), template: `${{bytes}}`, plain: bytes.toString(), made: String(made), hex: hex(bytes) }};\n}}\n");
  let fields = loaded(&source, &ctx(&Arc::new(Vault::default())));
  for (name, expected) in [("text", "104,101,108,108,111"), ("template", "104,101,108,108,111"), ("plain", "104,101,108,108,111"), ("made", "104,101,108,108,111"), ("hex", "68656c6c6f")] {
    assert_eq!(field(&fields, name), Value::str(expected), "{name}");
  }
}

#[test]
fn a_node_encoding_given_to_a_uint8arrays_to_string_is_refused_with_the_standard_methods() {
  let source = format!("{HEAD}export async function load({{ services }}: Ctx) {{\n  const bytes: Uint8Array = await services.vault.get({{}});\n  return {{ hex: bytes.toString(\"hex\") }};\n}}\n");
  let body = snapfire_fsr_lower::lower_loader("page.loader.ts", &source).unwrap_or_else(|e| panic!("{e}"));
  let failed = futures::executor::block_on(Interpreter::default().run(&body, &ctx(&Arc::new(Vault::default())), None)).err().map(|fail| fail.message);
  assert!(failed.as_deref().is_some_and(|message| message.contains("`toString(\"hex\")`") && message.contains("`.toHex()`") && message.contains("`.toBase64()`")), "{failed:?}");
}
