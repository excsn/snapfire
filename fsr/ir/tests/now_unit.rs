//! `ctx.now` is milliseconds since the Unix epoch, which the guide's session example and `Ctx`'s declaration state.

use std::time::{SystemTime, UNIX_EPOCH};

use snapfire_fsr_core::{Params, Value};
use snapfire_fsr_ir::ast::Stmt;
use snapfire_fsr_ir::{Expr, Interpreter};
use snapfire_fsr_runtime::RequestCtx;

fn millis() -> i128 {
  SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i128
}

#[test]
fn now_reads_the_system_clock_in_milliseconds_since_the_epoch() {
  let body = vec![Stmt::Return(Expr::Now)];
  let before = millis();
  let out = tokio::runtime::Runtime::new().unwrap().block_on(Interpreter::default().run(&body, &RequestCtx::anonymous(Params::new()), None)).unwrap();
  let after = millis();
  let Value::Int(now) = out.value else { panic!("now is an integer: {:?}", out.value) };
  assert!((before..=after).contains(&now), "{before} <= {now} <= {after}");
}
