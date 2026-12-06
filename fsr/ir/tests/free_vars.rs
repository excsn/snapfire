//! `Expr::free_vars`: the names an expression reads or writes that it does not declare, which a continuation carries.

use snapfire_fsr_ir::ast::{Expr, Lit, Stmt};

fn var(name: &str) -> Expr {
  Expr::Var(name.to_owned())
}

fn free(expr: &Expr) -> Vec<String> {
  let mut out = Vec::new();
  expr.free_vars(&mut out);
  out.sort();
  out
}

#[test]
fn a_local_a_block_declares_and_sets_inside_a_loop_is_not_free() {
  let block = Expr::Block(vec![
    Stmt::Let { name: "seen".to_owned(), expr: Expr::Lit(Lit::Int(0)) },
    Stmt::ForOf { name: "x".to_owned(), over: var("xs"), body: vec![Stmt::Set { name: "seen".to_owned(), expr: var("x") }, Stmt::Set { name: "total".to_owned(), expr: var("seen") }] },
    Stmt::Return(var("seen")),
  ]);
  assert_eq!(free(&block), ["total", "xs"]);
}

#[test]
fn a_name_read_or_set_in_a_while_body_or_step_is_free_unless_declared_there() {
  let block = Expr::Block(vec![Stmt::While {
    cond: var("going"),
    body: vec![Stmt::Let { name: "inner".to_owned(), expr: var("source") }, Stmt::Set { name: "sum".to_owned(), expr: var("inner") }],
    step: vec![Stmt::Set { name: "i".to_owned(), expr: var("next") }],
  }]);
  assert_eq!(free(&block), ["going", "i", "next", "source", "sum"]);
}
