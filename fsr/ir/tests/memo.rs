//! `Expr::Memo`: a call answered from the request's function memo when it holds the call's key, else run and kept there. With no memo bound it runs every time.

use std::sync::Arc;
use std::time::Duration;

use snapfire_fsr_core::{Params, Value};
use snapfire_fsr_ir::ast::{ArithOp, Stmt};
use snapfire_fsr_ir::{Expr, Interpreter};
use snapfire_fsr_runtime::{FunctionKeyer, FunctionMemo, MemoryCallMemo, RequestCtx};

const ID: &str = "src/lib/double.ts#double@00000000000000aa";

/// Keys a call of `ID` by its first argument.
struct ByFirst;

impl FunctionKeyer for ByFirst {
  fn key(&self, function: &str, args: &[Value], _ctx: &RequestCtx) -> Option<(String, Duration)> {
    (function == ID).then(|| (format!("{:?}", args[0]), Duration::from_secs(60)))
  }
}

fn double() -> Expr {
  Expr::Lambda { params: vec!["n".to_owned()], body: Box::new(Expr::Arith(ArithOp::Mul, Box::new(Expr::var("n")), Box::new(Expr::Lit(snapfire_fsr_ir::ast::Lit::Int(2))))) }
}

fn call(id: &str, n: i128) -> Expr {
  Expr::Memo { id: id.to_owned(), f: Box::new(double()), args: vec![Expr::Lit(snapfire_fsr_ir::ast::Lit::Int(n))] }
}

fn run(ctx: &RequestCtx, expr: Expr) -> Value {
  let body = vec![Stmt::Return(expr)];
  tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(Interpreter::default().run(&body, ctx, None)).unwrap_or_else(|f| panic!("{}", f.message)).value
}

#[test]
fn a_memo_call_is_kept_under_its_key_and_answered_from_it_after() {
  let store = Arc::new(MemoryCallMemo::new());
  let mut ctx = RequestCtx::anonymous(Params::new());
  ctx.memo = FunctionMemo::new(Arc::new(ByFirst), store.clone());
  assert_eq!(run(&ctx, call(ID, 3)), Value::Int(6));
  assert_eq!(store.len(), 1);
  ctx.memo.put("Int(4)".to_owned(), snapfire_fsr_runtime::CachedCall::new(Value::str("kept"), Vec::new()), Duration::from_secs(60));
  assert_eq!(run(&ctx, call(ID, 4)), Value::str("kept"), "a key the memo holds is answered without the call");
  assert_eq!(run(&ctx, call("src/lib/other.ts#other@00000000000000bb", 4)), Value::Int(8), "a function the keyer does not know runs");
}

#[test]
fn a_memo_call_runs_every_time_with_no_memo_bound() {
  let ctx = RequestCtx::anonymous(Params::new());
  assert_eq!(run(&ctx, call(ID, 5)), Value::Int(10));
}
