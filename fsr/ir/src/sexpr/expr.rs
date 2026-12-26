//! Expressions and object entries, both directions.

use crate::ast::{Entry, Expr, Lit, LogicOp};

use super::atoms::*;
use super::syntax::Sx;
use super::{read_all, Res, SexprError};

pub fn expr_to_sx(expr: &Expr) -> Sx {
  let one = |head: &str, e: &Expr| form(head, vec![expr_to_sx(e)]);
  let two = |head: &str, a: &Expr, b: &Expr| form(head, vec![expr_to_sx(a), expr_to_sx(b)]);
  match expr {
    Expr::Lit(lit) => lit_to_sx(lit),
    Expr::Folded(_) => unreachable!("a folded value is never written to a plan"),
    Expr::Markup(tmpl) => form("markup", vec![super::tmpl::tmpl_to_sx(tmpl)]),
    Expr::Var(name) => {
      if reserved_atom(name) {
        form("var", vec![Sx::Sym(name.clone())])
      } else {
        Sx::Sym(name.clone())
      }
    }
    Expr::Param(n) => form("param", vec![Sx::Sym(n.clone())]),
    Expr::Query(n) => form("query", vec![Sx::Sym(n.clone())]),
    Expr::ParamsAll => form("params-all", vec![]),
    Expr::QueryAll => form("query-all", vec![]),
    Expr::Session(n) => form("session", vec![Sx::Sym(n.clone())]),
    Expr::Store(n) => form("store", vec![Sx::Sym(n.clone())]),
    Expr::Context(id) => form("context", vec![Sx::Str(id.clone())]),
    Expr::Const(n) => form("const", vec![Sx::Sym(n.clone())]),
    Expr::Identity(path) => form("identity", path.iter().map(|p| Sx::Sym(p.clone())).collect()),
    Expr::Locale => form("locale", vec![]),
    Expr::Locales => form("locales", vec![]),
    Expr::Path => form("path", vec![]),
    Expr::Document => form("document", vec![]),
    Expr::Host => form("host", vec![]),
    Expr::Origin => form("origin", vec![]),
    Expr::Address => form("address", vec![]),
    Expr::Headers => form("headers", vec![]),
    Expr::Cookies => form("cookies", vec![]),
    Expr::Config(n) => form("config", vec![Sx::Sym(n.clone())]),
    Expr::Input => form("input", vec![]),
    Expr::Now => form("now", vec![]),
    Expr::Object(entries) => form("obj", entries.iter().map(entry_to_sx).collect()),
    Expr::Array(entries) => form("arr", entries.iter().map(entry_to_sx).collect()),
    Expr::Field(base, name) => form(".", vec![expr_to_sx(base), Sx::Sym(name.clone())]),
    Expr::Index(base, index) => two("idx", base, index),
    Expr::Arith(op, a, b) => two(arith_sym(*op), a, b),
    Expr::Compare(op, a, b) => two(compare_sym(*op), a, b),
    Expr::Logic(LogicOp::And, a, b) => two("and", a, b),
    Expr::Logic(LogicOp::Or, a, b) => two("or", a, b),
    Expr::Not(e) => one("!", e),
    Expr::Coalesce(a, b) => two("??", a, b),
    Expr::Ternary(c, a, b) => form("if", vec![expr_to_sx(c), expr_to_sx(a), expr_to_sx(b)]),
    Expr::Template(parts) => form("concat", parts.iter().map(expr_to_sx).collect()),
    Expr::Call { service, method, args } => {
      let mut rest = vec![Sx::Sym(service.clone()), Sx::Sym(method.clone())];
      rest.extend(named_args(args));
      form("call", rest)
    }
    Expr::Next(request) => form("next", vec![expr_to_sx(request)]),
    Expr::After(work) => form("after", vec![expr_to_sx(work)]),
    Expr::Memo { id, f, args } => {
      let mut rest = vec![Sx::Str(id.clone()), expr_to_sx(f)];
      rest.extend(args.iter().map(expr_to_sx));
      form("memo", rest)
    }
    Expr::NativeCall { module, method, args, sync } => {
      let mut rest = vec![Sx::Sym(module.clone()), Sx::Sym(method.clone())];
      rest.extend(named_args(args));
      form(if *sync { "native-sync" } else { "native" }, rest)
    }
    Expr::Lambda { params, body } => form(
      "fn",
      vec![Sx::list(params.iter().map(|p| Sx::Sym(p.clone())).collect()), expr_to_sx(body)],
    ),
    Expr::Fix { name, f } => form("fix", vec![Sx::Sym(name.clone()), expr_to_sx(f)]),
    Expr::Apply { f, args } => {
      let mut rest = vec![expr_to_sx(f)];
      rest.extend(args.iter().map(expr_to_sx));
      form("apply", rest)
    }
    Expr::Block(body) => form("block", body.iter().map(crate::sexpr::body::stmt_to_sx).collect()),
    Expr::Builtin { name, args } => form(builtin_sym(*name), args.iter().map(expr_to_sx).collect()),
    Expr::Ext { module, name, args } => {
      let mut rest = vec![Sx::Sym(module.clone()), Sx::Sym(name.clone())];
      rest.extend(args.iter().map(expr_to_sx));
      form("ext", rest)
    }
    Expr::Map(a, b) => two("map", a, b),
    Expr::Filter(a, b) => two("filter", a, b),
    Expr::Reduce(a, b, c) => form("reduce", vec![expr_to_sx(a), expr_to_sx(b), expr_to_sx(c)]),
    Expr::Find(a, b) => two("find", a, b),
    Expr::FindIndex(a, b) => two("find-index", a, b),
    Expr::Some(a, b) => two("some", a, b),
    Expr::Every(a, b) => two("every", a, b),
    Expr::Sort(a, b) => two("sort", a, b),
    Expr::FlatMap(a, b) => two("flat-map", a, b),
    Expr::ApplyOf(a, b) => two("apply-of", a, b),
    Expr::ReplaceWith(a, b, c) => form("replace-with", vec![expr_to_sx(a), expr_to_sx(b), expr_to_sx(c)]),
    Expr::Entries(e) => one("entries", e),
    Expr::Keys(e) => one("keys", e),
    Expr::Values(e) => one("values", e),
    Expr::Length(e) => one("length", e),
    Expr::Str(e) => one("string", e),
    Expr::Num(e) => one("number", e),
    Expr::BigInt(e) => one("bigint", e),
    Expr::Hoist { id, expr } => form("hoist", vec![Sx::Sym(id.to_string()), expr_to_sx(expr)]),
    Expr::HoistId(id) => form("hoist-id", vec![Sx::Sym(id.to_string())]),
    Expr::Handler(index) => form("handler", vec![Sx::Sym(index.to_string())]),
    Expr::Cell(init) => one("cell", init),
    Expr::ModuleCell { key, init } => form("module-cell", vec![expr_to_sx(key), expr_to_sx(init)]),
    Expr::ReadCell(handle) => one("read-cell", handle),
    Expr::WriteCell(handle, value) => form("write-cell", vec![expr_to_sx(handle), expr_to_sx(value)]),
    Expr::WriteStore(key, value) => form("write-store", vec![Sx::Str(key.clone()), expr_to_sx(value)]),
  }
}

pub(super) fn entry_to_sx(entry: &Entry) -> Sx {
  match entry {
    Entry::Baked(text) => form("!", vec![Sx::Str(text.clone())]),
    Entry::Field(name, value) => {
      if ENTRY_MARKERS.contains(&name.as_str()) {
        form("=", vec![Sx::Sym(name.clone()), expr_to_sx(value)])
      } else {
        Sx::list(vec![Sx::Sym(name.clone()), expr_to_sx(value)])
      }
    }
    Entry::Item(value) => form(":", vec![expr_to_sx(value)]),
    Entry::Spread(value) => form("...", vec![expr_to_sx(value)]),
    Entry::Computed(key, value) => form("@", vec![expr_to_sx(key), expr_to_sx(value)]),
  }
}
pub fn expr_from_sx(sx: &Sx) -> Res<Expr> {
  let items = match sx {
    Sx::Str(s) => return Ok(Expr::Lit(Lit::Str(s.clone()))),
    Sx::Sym(s) => return Ok(atom_to_expr(s)),
    Sx::Interp(_) => {
      return Err(SexprError::shape("`{...}` belongs in a template, not an expression"))
    }
    Sx::List(items) => items,
  };
  let head = sx
    .head()
    .ok_or_else(|| SexprError::shape("an expression form starts with a symbol"))?;
  if let Some(op) = arith_of(head) {
    let a = args(items, head, 2)?;
    return Ok(Expr::Arith(op, boxed(&a[0])?, boxed(&a[1])?));
  }
  if let Some(op) = compare_of(head) {
    let a = args(items, head, 2)?;
    return Ok(Expr::Compare(op, boxed(&a[0])?, boxed(&a[1])?));
  }
  let two = |head: &str| -> Res<(Box<Expr>, Box<Expr>)> {
    let a = args(items, head, 2)?;
    Ok((boxed(&a[0])?, boxed(&a[1])?))
  };
  let one = |head: &str| -> Res<Box<Expr>> { boxed(&args(items, head, 1)?[0]) };
  Ok(match head {
    "var" => Expr::Var(sym_of(&args(items, head, 1)?[0])?),
    "param" => Expr::Param(sym_of(&args(items, head, 1)?[0])?),
    "query" => Expr::Query(sym_of(&args(items, head, 1)?[0])?),
    "params-all" => {
      args(items, head, 0)?;
      Expr::ParamsAll
    }
    "query-all" => {
      args(items, head, 0)?;
      Expr::QueryAll
    }
    "session" => Expr::Session(sym_of(&args(items, head, 1)?[0])?),
    "store" => Expr::Store(sym_of(&args(items, head, 1)?[0])?),
    "context" => Expr::Context(str_of(&args(items, head, 1)?[0])?),
    "const" => Expr::Const(sym_of(&args(items, head, 1)?[0])?),
    "config" => Expr::Config(sym_of(&args(items, head, 1)?[0])?),
    "identity" => Expr::Identity(read_all(&items[1..], sym_of)?),
    "locale" => {
      args(items, head, 0)?;
      Expr::Locale
    }
    "locales" => {
      args(items, head, 0)?;
      Expr::Locales
    }
    "path" => {
      args(items, head, 0)?;
      Expr::Path
    }
    "document" => {
      args(items, head, 0)?;
      Expr::Document
    }
    "host" => {
      args(items, head, 0)?;
      Expr::Host
    }
    "origin" => {
      args(items, head, 0)?;
      Expr::Origin
    }
    "address" => {
      args(items, head, 0)?;
      Expr::Address
    }
    "headers" => {
      args(items, head, 0)?;
      Expr::Headers
    }
    "cookies" => {
      args(items, head, 0)?;
      Expr::Cookies
    }
    "input" => {
      args(items, head, 0)?;
      Expr::Input
    }
    "now" => {
      args(items, head, 0)?;
      Expr::Now
    }
    "obj" => Expr::Object(read_all(&items[1..], entry_from_sx)?),
    "arr" => Expr::Array(read_all(&items[1..], entry_from_sx)?),
    "." => {
      let a = args(items, head, 2)?;
      Expr::Field(boxed(&a[0])?, sym_of(&a[1])?)
    }
    "idx" => {
      let (a, b) = two(head)?;
      Expr::Index(a, b)
    }
    "and" => {
      let (a, b) = two(head)?;
      Expr::Logic(LogicOp::And, a, b)
    }
    "or" => {
      let (a, b) = two(head)?;
      Expr::Logic(LogicOp::Or, a, b)
    }
    "!" => Expr::Not(one(head)?),
    "??" => {
      let (a, b) = two(head)?;
      Expr::Coalesce(a, b)
    }
    "if" => {
      let a = args(items, head, 3)?;
      Expr::Ternary(boxed(&a[0])?, boxed(&a[1])?, boxed(&a[2])?)
    }
    "concat" => Expr::Template(read_all(&items[1..], expr_from_sx)?),
    "call" => {
      let a = at_least(items, head, 2)?;
      Expr::Call { service: sym_of(&a[0])?, method: sym_of(&a[1])?, args: named_args_from(&a[2..])? }
    }
    "next" => Expr::Next(Box::new(expr_from_sx(&args(items, head, 1)?[0])?)),
    "after" => Expr::After(Box::new(expr_from_sx(&args(items, head, 1)?[0])?)),
    "memo" => {
      let a = at_least(items, head, 2)?;
      Expr::Memo { id: str_of(&a[0])?, f: boxed(&a[1])?, args: read_all(&a[2..], expr_from_sx)? }
    }
    "native" | "native-sync" => {
      let a = at_least(items, head, 2)?;
      Expr::NativeCall {
        module: sym_of(&a[0])?,
        method: sym_of(&a[1])?,
        args: named_args_from(&a[2..])?,
        sync: head == "native-sync",
      }
    }
    "fn" => {
      let a = args(items, head, 2)?;
      Expr::Lambda {
        params: read_all(a[0].as_list()?, sym_of)?,
        body: boxed(&a[1])?,
      }
    }
    "fix" => {
      let a = args(items, head, 2)?;
      Expr::Fix { name: sym_of(&a[0])?, f: boxed(&a[1])? }
    }
    "apply" => {
      let a = at_least(items, head, 1)?;
      Expr::Apply { f: boxed(&a[0])?, args: read_all(&a[1..], expr_from_sx)? }
    }
    "block" => Expr::Block(read_all(&items[1..], crate::sexpr::body::stmt_from_sx)?),
    "ext" => {
      let a = at_least(items, head, 2)?;
      Expr::Ext {
        module: sym_of(&a[0])?,
        name: sym_of(&a[1])?,
        args: read_all(&a[2..], expr_from_sx)?,
      }
    }
    "map" => {
      let (a, b) = two(head)?;
      Expr::Map(a, b)
    }
    "filter" => {
      let (a, b) = two(head)?;
      Expr::Filter(a, b)
    }
    "reduce" => {
      let a = args(items, head, 3)?;
      Expr::Reduce(boxed(&a[0])?, boxed(&a[1])?, boxed(&a[2])?)
    }
    "replace-with" => {
      let a = args(items, head, 3)?;
      Expr::ReplaceWith(boxed(&a[0])?, boxed(&a[1])?, boxed(&a[2])?)
    }
    "find" => {
      let (a, b) = two(head)?;
      Expr::Find(a, b)
    }
    "find-index" => {
      let (a, b) = two(head)?;
      Expr::FindIndex(a, b)
    }
    "some" => {
      let (a, b) = two(head)?;
      Expr::Some(a, b)
    }
    "every" => {
      let (a, b) = two(head)?;
      Expr::Every(a, b)
    }
    "sort" => {
      let (a, b) = two(head)?;
      Expr::Sort(a, b)
    }
    "flat-map" => {
      let (a, b) = two(head)?;
      Expr::FlatMap(a, b)
    }
    "apply-of" => {
      let (a, b) = two(head)?;
      Expr::ApplyOf(a, b)
    }
    "entries" => Expr::Entries(one(head)?),
    "keys" => Expr::Keys(one(head)?),
    "values" => Expr::Values(one(head)?),
    "length" => Expr::Length(one(head)?),
    "string" => Expr::Str(one(head)?),
    "number" => Expr::Num(one(head)?),
    "bigint" => Expr::BigInt(one(head)?),
    "hoist" => {
      let a = args(items, head, 2)?;
      Expr::Hoist { id: u32_of(&a[0])?, expr: boxed(&a[1])? }
    }
    "hoist-id" => Expr::HoistId(u32_of(&args(items, head, 1)?[0])?),
    "handler" => Expr::Handler(u32_of(&args(items, head, 1)?[0])?),
    "cell" => Expr::Cell(boxed(&args(items, head, 1)?[0])?),
    "module-cell" => {
      let a = args(items, head, 2)?;
      Expr::ModuleCell { key: boxed(&a[0])?, init: boxed(&a[1])? }
    }
    "read-cell" => Expr::ReadCell(boxed(&args(items, head, 1)?[0])?),
    "write-cell" => {
      let a = args(items, head, 2)?;
      Expr::WriteCell(boxed(&a[0])?, boxed(&a[1])?)
    }
    "write-store" => {
      let a = args(items, head, 2)?;
      Expr::WriteStore(str_of(&a[0])?, boxed(&a[1])?)
    }
    "markup" => Expr::Markup(std::sync::Arc::new(super::tmpl::tmpl_from_sx(args(items, head, 1)?[0].clone())?)),
    other => match builtin_of(other) {
      Some(name) => Expr::Builtin {
        name,
        args: read_all(&items[1..], expr_from_sx)?,
      },
      None => return Err(SexprError::shape(format!("`{other}` is not an expression form"))),
    },
  })
}

pub(super) fn entry_from_sx(sx: &Sx) -> Res<Entry> {
  let items = sx.as_list()?;
  let head = sx.head().ok_or_else(|| SexprError::shape("an entry starts with a symbol"))?;
  Ok(match head {
    "=" => {
      let a = args(items, head, 2)?;
      Entry::Field(sym_of(&a[0])?, expr_from_sx(&a[1])?)
    }
    ":" => Entry::Item(expr_from_sx(&args(items, head, 1)?[0])?),
    "!" => Entry::Baked(str_of(&args(items, head, 1)?[0])?),
    "..." => Entry::Spread(expr_from_sx(&args(items, head, 1)?[0])?),
    "@" => {
      let a = args(items, head, 2)?;
      Entry::Computed(expr_from_sx(&a[0])?, expr_from_sx(&a[1])?)
    }
    name => {
      let a = args(items, name, 1)?;
      Entry::Field(name.to_owned(), expr_from_sx(&a[0])?)
    }
  })
}

pub(super) fn named_args(args: &[(String, Expr)]) -> Vec<Sx> {
  args.iter().map(|(name, value)| Sx::list(vec![Sx::Sym(name.clone()), expr_to_sx(value)])).collect()
}

pub(super) fn named_args_from(items: &[Sx]) -> Res<Vec<(String, Expr)>> {
  items
    .iter()
    .map(|item| {
      let pair = item.as_list()?;
      if pair.len() != 2 {
        return Err(SexprError::shape("a named argument is `(name expr)`"));
      }
      Ok((sym_of(&pair[0])?, expr_from_sx(&pair[1])?))
    })
    .collect()
}

pub(super) fn boxed(sx: &Sx) -> Res<Box<Expr>> {
  expr_from_sx(sx).map(Box::new)
}

pub(super) fn atom_to_expr(s: &str) -> Expr {
  match s {
    "nil" => Expr::Lit(Lit::Null),
    "undefined" => Expr::Lit(Lit::Undefined),
    "#t" => Expr::Lit(Lit::Bool(true)),
    "#f" => Expr::Lit(Lit::Bool(false)),
    _ => {
      if let Ok(n) = s.parse::<i128>() {
        Expr::Lit(Lit::Int(n))
      } else if let Ok(f) = s.parse::<f64>() {
        Expr::Lit(Lit::Float(f))
      } else {
        Expr::Var(s.to_owned())
      }
    }
  }
}
