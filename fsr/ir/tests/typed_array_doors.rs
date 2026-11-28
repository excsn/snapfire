//! A typed array a body holds reaches a native method in the value model's form on every path that calls one. A hash reads its bytes.

use std::sync::Arc;

use parking_lot::Mutex;
use snapfire_fsr_core::{Collection, Params, TypedArray, TypedElement, Value, ValueMap, ValueSeq};
use snapfire_fsr_ir::ast::{Builtin, Entry, Lit, Stmt};
use snapfire_fsr_ir::compiled::Program;
use snapfire_fsr_ir::{Ambient, Body, Expr, Extensions, Interpreter, Prepared};
use snapfire_fsr_runtime::{RequestCtx, ServiceError};

#[derive(Default)]
struct Files(Mutex<Vec<ValueMap>>);

impl snapfire_fsr_runtime::Native for Files {
  fn call(&self, _: &str, args: ValueMap) -> futures_util::future::BoxFuture<'static, Result<Value, ServiceError>> {
    self.0.lock().push(args);
    Box::pin(async { Ok(Value::Null) })
  }

  fn call_sync(&self, method: &str, args: ValueMap) -> Option<Result<Value, ServiceError>> {
    (method == "keep").then(|| {
      self.0.lock().push(args);
      Ok(Value::Null)
    })
  }
}

fn made(element: &str, items: &[f64]) -> Expr {
  Expr::Builtin { name: Builtin::TypedNew, args: vec![Expr::lit_str(element), Expr::Array(items.iter().map(|n| Entry::Item(Expr::Lit(Lit::Float(*n)))).collect())] }
}

fn body(method: &str, sync: bool) -> Body {
  vec![Stmt::Return(Expr::NativeCall { module: "files".to_owned(), method: method.to_owned(), args: vec![("data".to_owned(), made("Uint8", &[104.0, 105.0])), ("samples".to_owned(), made("Float32", &[1.5]))], sync })]
}

fn given(body: &Body, prepared: Prepared<'_>) -> ValueMap {
  let files = Arc::new(Files::default());
  let mut natives = snapfire_fsr_runtime::Natives::new();
  natives.register("files", files.clone());
  let mut ctx = RequestCtx::anonymous(Params::new());
  ctx.natives = snapfire_fsr_runtime::NativeHandle::new(Arc::new(natives));
  tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(Interpreter::default().run_with(body, prepared, &ctx, None)).unwrap_or_else(|f| panic!("{}", f.message));
  let calls = files.0.lock().clone();
  assert_eq!(calls.len(), 1);
  calls[0].clone()
}

fn f32s(items: &[f32]) -> Value {
  Value::TypedArray(TypedArray::from_f32s(items))
}

fn in_the_models_form(args: &ValueMap) {
  assert_eq!(args.get("data"), Some(&Value::Bytes(b"hi".to_vec())));
  assert_eq!(args.get("samples"), Some(&f32s(&[1.5])));
}

#[test]
fn a_typed_array_given_to_an_async_native_method_is_the_value_model_s() {
  in_the_models_form(&given(&body("put", false), Prepared::No));
}

#[test]
fn a_typed_array_given_to_a_sync_native_method_is_the_value_model_s() {
  in_the_models_form(&given(&body("keep", true), Prepared::No));
}

#[test]
fn a_typed_array_given_to_a_native_method_by_a_prepared_body_is_the_value_model_s() {
  let body = body("keep", true);
  let program = Program::of(&body).expect("a sync native call prepares");
  in_the_models_form(&given(&body, Prepared::Compiled(&program)));
}

fn digest(part: Value) -> Result<Value, String> {
  Extensions::standard().call("crypto.digest", &Ambient::default(), &[Value::str("sha256"), Value::str("hex"), part]).map_err(|e| e.message)
}

#[test]
fn a_hash_reads_the_bytes_of_a_uint8array_in_every_form_a_body_holds_one() {
  let of_bytes = digest(Value::Bytes(b"hi".to_vec()));
  assert_eq!(of_bytes, Ok(Value::str("8f434346648f6b96df89dda901c5176b10a6d83961dd3c1ac88b59b2dc327aa4")));
  let working = Value::Seq(ValueSeq::from(vec![Value::F64(104.0), Value::F64(105.0)]).with_kind(Collection::Typed(TypedElement::Uint8)));
  assert_eq!(digest(working), of_bytes, "what `new TextEncoder().encode(\"hi\")` makes");
  assert_eq!(digest(Value::str("hi")), of_bytes, "a string part is its UTF-8");
  let halves = Value::Seq(ValueSeq::from(vec![Value::F64(1.5)]).with_kind(Collection::Typed(TypedElement::Float16)));
  assert_eq!(digest(halves), digest(Value::Bytes(vec![0x00, 0x3e])), "any typed array's bytes, little-endian");
  assert_eq!(digest(Value::TypedArray(TypedArray::from_f16_bits(&[0x3e00]))), digest(Value::Bytes(vec![0x00, 0x3e])));
}
