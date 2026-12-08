use std::sync::atomic::{AtomicI64, Ordering};

use super::*;
use crate::ast::Lit;

struct Ticking(AtomicI64);

impl Clock for Ticking {
  fn now(&self) -> i128 {
    self.0.fetch_add(1, Ordering::SeqCst) as i128
  }
}

fn int(n: i128) -> Expr {
  Expr::Lit(Lit::Int(n))
}

fn chapters() -> Expr {
  let lambda = Expr::Lambda { params: vec!["i".to_owned()], body: Box::new(Expr::object(vec![("n", Expr::var("i"))])) };
  Expr::Map(Box::new(Expr::Builtin { name: Builtin::Range, args: vec![int(3)] }), Box::new(lambda))
}

fn interpreter(consts: Vec<(&str, Expr)>) -> Interpreter {
  let consts: Consts = consts.into_iter().map(|(k, v)| (k.to_owned(), v)).collect();
  Interpreter::with_clock(Arc::new(Ticking(AtomicI64::new(0)))).with_consts(Some(Arc::new(consts)))
}

#[test]
fn a_pure_constant_is_held_after_its_first_read() {
  let interpreter = interpreter(vec![("a#CHAPTERS", chapters())]);
  assert!(interpreter.held.get("a#CHAPTERS").is_none());
  let mut env = Env::detached(&interpreter, Vec::new());
  let read = env.eval_sync(&Expr::Const("a#CHAPTERS".to_owned())).unwrap();
  assert_eq!(Some(&read), interpreter.held.get("a#CHAPTERS"));
  let mut fresh = Env::detached(&interpreter, Vec::new());
  assert_eq!(read, fresh.eval_sync(&chapters()).unwrap());
}

#[test]
fn a_held_constant_is_indexed_in_place() {
  let interpreter = interpreter(vec![("a#CHAPTERS", chapters())]);
  let mut env = Env::detached(&interpreter, vec![(Name::new_static("i"), Value::Int(2))]);
  let read = Expr::Const("a#CHAPTERS".to_owned()).index(Expr::var("i")).field("n");
  assert_eq!(env.eval_sync(&read).unwrap(), Value::F64(2.0));
  assert_eq!(env.eval_sync(&read).unwrap(), Value::F64(2.0));
}

#[test]
fn a_parameter_the_call_leaves_out_is_undefined_and_takes_its_default() {
  let pick = Expr::Lambda {
    params: vec!["a".to_owned(), "b".to_owned(), "c".to_owned()],
    body: Box::new(Expr::Coalesce(Box::new(Expr::var("c")), Box::new(Expr::lit_str("fallback")))),
  };
  let interpreter = interpreter(Vec::new());
  let mut env = Env::detached(&interpreter, Vec::new());
  let call = Expr::Apply { f: Box::new(pick), args: vec![int(1), int(2)] };
  assert_eq!(env.eval_sync(&call).unwrap(), Value::str("fallback"));
}

/// `p => { p.x = 2; }` as the lowerer writes it: the value and the parameter's last value, then the parameter's position.
fn sets_x(to: i128) -> Expr {
  let last = Expr::Object(vec![Entry::Spread(Expr::var("p")), Entry::Field("x".to_owned(), int(to))]);
  Expr::Lambda { params: vec!["p".to_owned()], body: Box::new(Expr::Builtin { name: Builtin::WriteBack, args: vec![Expr::Array(vec![Entry::Item(Expr::Lit(Lit::Undefined)), Entry::Item(last)]), Expr::Array(vec![Entry::Item(int(0))])] }) }
}

#[test]
fn a_call_writes_what_the_function_changed_back_to_the_name_it_was_passed() {
  let interpreter = interpreter(Vec::new());
  let mut env = Env::detached(&interpreter, vec![(Name::new_static("f"), Value::Null)]);
  let o = Expr::Object(vec![Entry::Field("x".to_owned(), int(1)), Entry::Field("y".to_owned(), int(5))]);
  let body = Expr::Block(vec![
    Stmt::Let { name: "o".to_owned(), expr: o.clone() },
    Stmt::Expr(Expr::Apply { f: Box::new(sets_x(2)), args: vec![Expr::var("o")] }),
    Stmt::Return(Expr::var("o")),
  ]);
  let Value::Map(out) = env.eval_sync(&body).unwrap() else { panic!("a map") };
  assert_eq!((out.get("x"), out.get("y")), (Some(&Value::Int(2)), Some(&Value::Int(5))));
  let nested = Expr::Block(vec![
    Stmt::Let { name: "w".to_owned(), expr: Expr::Object(vec![Entry::Field("inner".to_owned(), o)]) },
    Stmt::Expr(Expr::Apply { f: Box::new(sets_x(3)), args: vec![Expr::var("w").field("inner")] }),
    Stmt::Return(Expr::var("w").field("inner").field("x")),
  ]);
  assert_eq!(env.eval_sync(&nested).unwrap(), Value::Int(3));
  let unheld = Expr::Apply { f: Box::new(sets_x(4)), args: vec![Expr::Object(Vec::new())] };
  assert_eq!(env.eval_sync(&unheld).unwrap(), Value::Undefined, "a value no name holds takes the change nowhere");
}

#[test]
fn a_callback_of_an_array_method_that_changes_its_item_fails() {
  let interpreter = interpreter(Vec::new());
  let mut env = Env::detached(&interpreter, Vec::new());
  let items = Expr::Array(vec![Entry::Item(Expr::Object(vec![Entry::Field("x".to_owned(), int(1))]))]);
  let mapped = Expr::Map(Box::new(items), Box::new(sets_x(2)));
  assert!(env.eval_sync(&mapped).unwrap_err().message.contains("callback of an array method"));
}

#[test]
fn one_name_passed_for_two_parameters_the_function_changes_fails() {
  let both = Expr::Lambda {
    params: vec!["p".to_owned(), "q".to_owned()],
    body: Box::new(Expr::Builtin { name: Builtin::WriteBack, args: vec![Expr::Array(vec![Entry::Item(Expr::Lit(Lit::Undefined)), Entry::Item(Expr::var("p")), Entry::Item(Expr::var("q"))]), Expr::Array(vec![Entry::Item(int(0)), Entry::Item(int(1))])] }),
  };
  let interpreter = interpreter(Vec::new());
  let mut env = Env::detached(&interpreter, Vec::new());
  let body = Expr::Block(vec![Stmt::Let { name: "o".to_owned(), expr: Expr::Object(Vec::new()) }, Stmt::Expr(Expr::Apply { f: Box::new(both), args: vec![Expr::var("o"), Expr::var("o")] })]);
  assert!(env.eval_sync(&body).unwrap_err().message.contains("`o`"));
}

#[test]
fn a_pure_application_is_held() {
  let double = Expr::Lambda { params: vec!["x".to_owned()], body: Box::new(Expr::Arith(ArithOp::Mul, Box::new(Expr::var("x")), Box::new(int(2)))) };
  let interpreter = interpreter(vec![("a#SIX", Expr::Apply { f: Box::new(double), args: vec![int(3)] })]);
  let mut env = Env::detached(&interpreter, Vec::new());
  env.eval_sync(&Expr::Const("a#SIX".to_owned())).unwrap();
  assert!(interpreter.held.get("a#SIX").is_some());
}

#[test]
fn a_constant_that_reads_the_request_is_evaluated_on_every_read() {
  let interpreter = interpreter(vec![("a#NOW", Expr::Now), ("a#LOCALE", Expr::Locale), ("a#LATER", Expr::Arith(ArithOp::Add, Box::new(Expr::Const("a#NOW".to_owned())), Box::new(int(1))))]);
  let mut env = Env::detached(&interpreter, Vec::new());
  let first = env.eval_sync(&Expr::Const("a#LATER".to_owned())).unwrap();
  let second = env.eval_sync(&Expr::Const("a#LATER".to_owned())).unwrap();
  assert_ne!(first, second);
  env.eval_sync(&Expr::Const("a#LOCALE".to_owned())).unwrap();
  assert!(interpreter.held.get("a#NOW").is_none());
  assert!(interpreter.held.get("a#LATER").is_none());
  assert!(interpreter.held.get("a#LOCALE").is_none());
}

#[test]
fn a_pure_constant_that_holds_a_function_is_made_once_for_the_process() {
  let same = Expr::Lambda { params: vec!["x".to_owned()], body: Box::new(Expr::var("x")) };
  let interpreter = interpreter(vec![("a#FNS", Expr::object(vec![("same", same)]))]);
  let mut env = Env::detached(&interpreter, Vec::new());
  let read = Expr::Const("a#FNS".to_owned()).field("same");
  let first = env.eval_sync(&read).unwrap();
  assert_eq!(first, env.eval_sync(&read).unwrap());
  assert!(holds_closure(&first), "what is read is still a function value");
  assert_eq!(Some(&first), interpreter.held.get("a#FNS").and_then(|held| match held { Value::Map(map) => map.get("same"), _ => None }), "the process holds the constant with its function");

  let call = Expr::Apply { f: Box::new(read.clone()), args: vec![int(7)] };
  let mut other = Env::detached(&interpreter, Vec::new());
  assert_eq!(other.eval_sync(&read).unwrap(), first, "another run reads the same function");
  assert_eq!(other.eval_sync(&call).unwrap(), Value::Int(7));
  assert_eq!(0, other.closures.as_ref().unwrap().len(), "and makes none of its own to do it");
  assert_eq!(env.eval_sync(&call).unwrap(), Value::Int(7));
}

/// `((k) => ({ add: (x) => x + k, both: [(x) => x * k, (f) => (x) => f(x) + k] }))(3)`: functions that took a value, one of them answering a function when it is called.
fn made_with_three() -> Expr {
  let plus = |left: Expr, right: Expr| Expr::Arith(ArithOp::Add, Box::new(left), Box::new(right));
  let add = Expr::lambda(&["x"], plus(Expr::var("x"), Expr::var("k")));
  let times = Expr::lambda(&["x"], Expr::Arith(ArithOp::Mul, Box::new(Expr::var("x")), Box::new(Expr::var("k"))));
  let after = Expr::lambda(&["f"], Expr::lambda(&["x"], plus(Expr::Apply { f: Box::new(Expr::var("f")), args: vec![Expr::var("x")] }, Expr::var("k"))));
  let made = Expr::object(vec![("add", add), ("both", Expr::Array(vec![Entry::Item(times), Entry::Item(after)]))]);
  Expr::Apply { f: Box::new(Expr::lambda(&["k"], made)), args: vec![int(3)] }
}

#[test]
fn a_held_function_keeps_what_it_took_and_a_function_it_answers_belongs_to_the_run_that_called_it() {
  let interpreter = interpreter(vec![("a#MADE", made_with_three()), ("a#TWICE", Expr::Array(vec![Entry::Item(Expr::Const("a#MADE".to_owned()).field("add")), Entry::Item(Expr::Const("a#MADE".to_owned()).field("add"))]))]);
  let made = Expr::Const("a#MADE".to_owned());
  let index = |of: Expr, at: i128| Expr::Index(Box::new(of), Box::new(int(at)));
  let apply = |f: Expr, arg: Expr| Expr::Apply { f: Box::new(f), args: vec![arg] };
  let mut first = Env::detached(&interpreter, Vec::new());
  assert_eq!(first.eval_sync(&apply(made.clone().field("add"), int(4))).unwrap(), Value::Int(7));
  assert!(interpreter.held.get("a#MADE").is_some());

  let mut run = Env::detached(&interpreter, Vec::new());
  assert_eq!(run.eval_sync(&apply(made.clone().field("add"), int(4))).unwrap(), Value::Int(7), "the function still adds the 3 it took in the run that made it");
  assert_eq!(run.eval_sync(&apply(index(made.clone().field("both"), 0), int(5))).unwrap(), Value::Int(15));
  assert_eq!(0, run.closures.as_ref().unwrap().len());
  let composed = apply(index(made.clone().field("both"), 1), made.clone().field("add"));
  assert_eq!(run.eval_sync(&apply(composed.clone(), int(1))).unwrap(), Value::Int(7), "(1 + 3) + 3, through a function made by calling a held one with a held one");
  assert_eq!(1, run.closures.as_ref().unwrap().len(), "the function it answered is this run's");
  let own = Expr::lambda(&["x"], Expr::Arith(ArithOp::Mul, Box::new(Expr::var("x")), Box::new(int(10))));
  assert_eq!(run.eval_sync(&apply(apply(index(made.clone().field("both"), 1), own), int(2))).unwrap(), Value::Int(23), "and a held function calls one a run hands it");

  let twice = run.eval_sync(&Expr::Const("a#TWICE".to_owned())).unwrap();
  let Value::Seq(pair) = &twice else { panic!("{twice:?}") };
  assert_eq!(pair[0], pair[1], "one function read twice into another constant is one function");
  assert_eq!(pair[0], first.eval_sync(&made.field("add")).unwrap());
  assert!(interpreter.held.get("a#TWICE").is_some());
}

#[test]
fn runs_that_first_read_a_constant_at_once_all_get_functions_that_work() {
  let interpreter = interpreter(vec![("a#MADE", made_with_three())]);
  let call = Expr::Apply { f: Box::new(Expr::Const("a#MADE".to_owned()).field("add")), args: vec![int(4)] };
  let answers: Vec<Value> = std::thread::scope(|scope| {
    let runs: Vec<_> = (0..8).map(|_| scope.spawn(|| (0..50).map(|_| Env::detached(&interpreter, Vec::new()).eval_sync(&call).unwrap()).collect::<Vec<_>>())).collect();
    runs.into_iter().flat_map(|run| run.join().unwrap()).collect()
  });
  assert!(answers.iter().all(|answer| *answer == Value::Int(7)), "{answers:?}");
  assert!(interpreter.held.closures() <= 3, "the process holds the three functions once, not once for each run that raced: {}", interpreter.held.closures());
}

#[test]
fn the_function_a_call_names_is_worked_out_once() {
  let bump = Expr::WriteCell(Box::new(Expr::var("c")), Box::new(Expr::Arith(ArithOp::Add, Box::new(Expr::ReadCell(Box::new(Expr::var("c")))), Box::new(int(1)))));
  let make = Expr::lambda(&[], Expr::Block(vec![Stmt::Expr(bump), Stmt::Return(Expr::lambda(&["x"], Expr::var("x")))]));
  let body = Expr::Block(vec![
    Stmt::Let { name: "c".to_owned(), expr: Expr::Cell(Box::new(int(0))) },
    Stmt::Let { name: "make".to_owned(), expr: make },
    Stmt::Let { name: "got".to_owned(), expr: Expr::Apply { f: Box::new(Expr::Apply { f: Box::new(Expr::var("make")), args: Vec::new() }), args: vec![int(5)] } },
    Stmt::Return(Expr::Array(vec![Entry::Item(Expr::var("got")), Entry::Item(Expr::ReadCell(Box::new(Expr::var("c"))))])),
  ]);
  let interpreter = interpreter(Vec::new());
  let mut env = Env::detached(&interpreter, Vec::new());
  assert_eq!(env.eval_sync(&body).unwrap(), Value::seq(vec![Value::Int(5), Value::Int(1)]), "`make()(5)` calls `make` once");
}
