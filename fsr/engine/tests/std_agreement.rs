//! The browser half of each `render` member that computes in JavaScript, the client's built `std.js` run in QuickJS, against the Rust half on the same arguments: `path` over generated paths, `text`, `time` and `crypto` over fixed cases. The `Intl` forms are checked against Chrome's own output in `ir/tests/intl_browser.rs`.

use proptest::prelude::*;
use rquickjs::loader::{ImportAttributes, Loader, Resolver};
use rquickjs::{Context, Ctx, Module, Object, Persistent, Runtime};
use snapfire_fsr_core::Value;
use snapfire_fsr_ir::{Ambient, Extensions};

/// An absolute name as given, a relative one against the importing file's directory.
struct Files;

impl Resolver for Files {
  fn resolve<'js>(&mut self, _ctx: &Ctx<'js>, base: &str, name: &str, _attributes: Option<ImportAttributes<'js>>) -> rquickjs::Result<String> {
    if name.starts_with('/') {
      return Ok(name.to_owned());
    }
    let dir = std::path::Path::new(base).parent().unwrap_or(std::path::Path::new("/"));
    Ok(dir.join(name.trim_start_matches("./")).to_string_lossy().into_owned())
  }
}

impl Loader for Files {
  fn load<'js>(&mut self, ctx: &Ctx<'js>, name: &str, _attributes: Option<ImportAttributes<'js>>) -> rquickjs::Result<Module<'js>> {
    let source = std::fs::read_to_string(name).unwrap_or_else(|e| panic!("{name}: {e}"));
    Module::declare(ctx.clone(), name, source)
  }
}

/// An argument both halves take.
#[derive(Clone, Copy)]
enum Arg<'a> {
  Str(&'a str),
  Num(f64),
  /// A value as JavaScript writes it and as the server holds it.
  Made(&'a str, &'a Value),
}

impl Arg<'_> {
  fn js(&self) -> String {
    match self {
      Arg::Str(s) => format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n")),
      Arg::Num(n) => format!("{n:?}"),
      Arg::Made(source, _) => (*source).to_owned(),
    }
  }

  fn value(&self) -> Value {
    match self {
      Arg::Str(s) => Value::str(*s),
      Arg::Num(n) => Value::F64(*n),
      Arg::Made(_, value) => (*value).clone(),
    }
  }
}

/// QuickJS with the embedded client's `std.js` imported and held as `globalThis.__std`.
struct Browser {
  context: Context,
  /// Dropped last: QuickJS frees the context and every handle into it before its runtime.
  runtime: Runtime,
}

impl Browser {
  fn new() -> Self {
    let std_js = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../host/embedded/client/std.js").canonicalize().unwrap();
    let runtime = Runtime::new().unwrap();
    runtime.set_loader(Files, Files);
    let context = Context::full(&runtime).unwrap();
    // Bare QuickJS has no TextEncoder; this one writes the UTF-8 bytes a browser's does.
    context.with(|ctx| ctx.eval::<(), _>("globalThis.TextEncoder = class { encode(s) { return Uint8Array.from(unescape(encodeURIComponent(s)), (c) => c.charCodeAt(0)); } };").unwrap());
    let promise = context.with(|ctx| Persistent::save(&ctx, Module::import(&ctx, std_js.to_str().unwrap()).unwrap()));
    context.with(|ctx| ctx.drain_jobs().unwrap());
    context.with(|ctx| {
      let namespace: Object = promise.restore(&ctx).unwrap().result::<Object>().expect("settled").unwrap_or_else(|_| panic!("importing std.js: {:?}", ctx.catch()));
      ctx.globals().set("__std", namespace).unwrap();
    });
    Self { context, runtime }
  }

  /// `module.name(args)` as text: a string as itself, `null` as `null`, anything else through `String`.
  fn call(&self, module: &str, name: &str, args: &[Arg]) -> String {
    let _ = &self.runtime;
    let list = args.iter().map(Arg::js).collect::<Vec<_>>().join(", ");
    let source = format!("(() => {{ const v = __std.{module}.{name}({list}); return v === null ? \"null\" : String(v); }})()");
    self.context.with(|ctx| ctx.eval::<String, _>(source.as_str()).unwrap_or_else(|_| panic!("{module}.{name}({list}): {:?}", ctx.catch())))
  }
}

fn rust(module: &str, name: &str, args: &[Arg]) -> String {
  let values: Vec<Value> = args.iter().map(Arg::value).collect();
  match Extensions::standard().call(&format!("{module}.{name}"), &Ambient::default(), &values).unwrap_or_else(|e| panic!("{module}.{name}: {}", e.message)) {
    Value::Bool(b) => b.to_string(),
    Value::Str(s) => s.to_string(),
    Value::Null => "null".to_owned(),
    Value::Int(n) => n.to_string(),
    Value::F64(f) if f.fract() == 0.0 && f.abs() < 1e21 => format!("{}", f as i64),
    Value::F64(f) => f.to_string(),
    other => panic!("{other:?}"),
  }
}

thread_local! {
  static BROWSER: Browser = Browser::new();
}

fn browser(module: &str, name: &str, args: &[Arg]) -> String {
  BROWSER.with(|b| b.call(module, name, args))
}

fn a_path() -> impl Strategy<Value = String> {
  prop::collection::vec(prop_oneof![Just(""), Just("."), Just(".."), Just("a"), Just("b.md"), Just(".env"), Just("x.tar.gz")], 0..6)
    .prop_flat_map(|parts| (Just(parts), any::<bool>(), any::<bool>()))
    .prop_map(|(parts, lead, trail)| format!("{}{}{}", if lead { "/" } else { "" }, parts.join("/"), if trail { "/" } else { "" }))
}

/// A value `deep.equal` is given, which writes itself for both halves.
#[derive(Debug, Clone)]
enum Tree {
  Null,
  Undefined,
  Bool(bool),
  Num(f64),
  Str(&'static str),
  Date(f64),
  List(Vec<Tree>),
  Object(Vec<(&'static str, Tree)>),
  Map(Vec<(&'static str, Tree)>),
  /// Its items are lists, which a `Set` never folds into one.
  Set(Vec<Vec<Tree>>),
}

impl Tree {
  fn js(&self) -> String {
    let fields = |fields: &[(&str, Tree)], open: &str, close: &str, pair: fn(&str, String) -> String| format!("{open}{}{close}", fields.iter().map(|(key, held)| pair(key, held.js())).collect::<Vec<_>>().join(", "));
    match self {
      Tree::Null => "null".to_owned(),
      Tree::Undefined => "undefined".to_owned(),
      Tree::Bool(b) => b.to_string(),
      Tree::Num(n) => format!("{n:?}"),
      Tree::Str(s) => format!("{s:?}"),
      Tree::Date(ms) => format!("new Date({ms:?})"),
      Tree::List(items) => format!("[{}]", items.iter().map(Tree::js).collect::<Vec<_>>().join(", ")),
      Tree::Object(held) => fields(held, "({", "})", |key, value| format!("{key:?}: {value}")),
      Tree::Map(held) => fields(held, "new Map([", "])", |key, value| format!("[{key:?}, {value}]")),
      Tree::Set(items) => format!("new Set([{}])", items.iter().map(|item| Tree::List(item.clone()).js()).collect::<Vec<_>>().join(", ")),
    }
  }

  fn value(&self) -> Value {
    use snapfire_fsr_core::value::Collection;
    let fields = |fields: &[(&str, Tree)]| snapfire_fsr_core::ValueMap::from_iter(fields.iter().map(|(key, held)| ((*key).to_owned(), held.value())));
    match self {
      Tree::Null => Value::Null,
      Tree::Undefined => Value::Undefined,
      Tree::Bool(b) => Value::Bool(*b),
      Tree::Num(n) => Value::F64(*n),
      Tree::Str(s) => Value::str(*s),
      Tree::Date(ms) => Value::Variant { tag: "$date".to_owned(), payload: Some(Box::new(Value::F64(*ms))) },
      Tree::List(items) => Value::seq(items.iter().map(Tree::value).collect::<Vec<_>>()),
      Tree::Object(held) => Value::Map(fields(held)),
      Tree::Map(held) => Value::Map(fields(held).with_kind(Collection::Map)),
      Tree::Set(items) => Value::Seq(snapfire_fsr_core::ValueSeq::from(items.iter().map(|item| Tree::List(item.clone()).value()).collect::<Vec<_>>()).with_kind(Collection::Set)),
    }
  }
}

fn a_tree() -> impl Strategy<Value = Tree> {
  let keyed = |inner: BoxedStrategy<Tree>| prop::collection::vec((prop_oneof![Just("a"), Just("b"), Just("c")], inner), 0..3).prop_map(|mut held| {
    held.sort_by_key(|(key, _)| *key);
    held.dedup_by_key(|(key, _)| *key);
    held
  });
  let leaf = prop_oneof![
    Just(Tree::Null),
    Just(Tree::Undefined),
    any::<bool>().prop_map(Tree::Bool),
    prop_oneof![Just(0.0), Just(-0.0), Just(f64::NAN), Just(1.0), Just(1.5), Just(-2.0), Just(1e21)].prop_map(Tree::Num),
    prop_oneof![Just(""), Just("a"), Just("1")].prop_map(Tree::Str),
    prop_oneof![Just(0.0), Just(86_400_000.0)].prop_map(Tree::Date),
  ];
  leaf.prop_recursive(3, 24, 3, move |inner| {
    prop_oneof![
      prop::collection::vec(inner.clone(), 0..3).prop_map(Tree::List),
      keyed(inner.clone().boxed()).prop_map(Tree::Object),
      keyed(inner.clone().boxed()).prop_map(Tree::Map),
      prop::collection::vec(prop::collection::vec(inner, 0..2), 0..3).prop_map(Tree::Set),
    ]
  })
}

/// `tree` with its keys and its `Set` items in the other order, which is the same value.
fn reordered(tree: &Tree) -> Tree {
  match tree {
    Tree::List(items) => Tree::List(items.iter().map(reordered).collect()),
    Tree::Object(held) => Tree::Object(held.iter().rev().map(|(key, value)| (*key, reordered(value))).collect()),
    Tree::Map(held) => Tree::Map(held.iter().rev().map(|(key, value)| (*key, reordered(value))).collect()),
    Tree::Set(items) => Tree::Set(items.iter().rev().map(|item| item.iter().map(reordered).collect()).collect()),
    other => other.clone(),
  }
}

fn agree(name: &str, args: &[&str]) -> Result<(), TestCaseError> {
  let args: Vec<Arg> = args.iter().map(|a| Arg::Str(a)).collect();
  prop_assert_eq!(browser("path", name, &args), rust("path", name, &args), "path.{}({:?})", name, args.iter().map(Arg::js).collect::<Vec<_>>());
  Ok(())
}

proptest! {
  #[test]
  fn deep_equal_answers_in_the_browser_as_on_the_server(a in a_tree(), b in a_tree()) {
    for (x, y, same) in [(&a, &b, None), (&a, &a.clone(), Some("true")), (&a, &reordered(&a), Some("true")), (&b, &reordered(&b), Some("true"))] {
      let (written, held) = ([x.js(), y.js()], [x.value(), y.value()]);
      let args = [Arg::Made(&written[0], &held[0]), Arg::Made(&written[1], &held[1])];
      let answered = browser("deep", "equal", &args);
      prop_assert_eq!(&answered, &rust("deep", "equal", &args), "deep.equal({}, {})", written[0], written[1]);
      if let Some(same) = same {
        prop_assert_eq!(answered.as_str(), same, "deep.equal({}, {})", written[0], written[1]);
      }
    }
  }

  #[test]
  fn each_pure_path_member_answers_in_the_browser_as_on_the_server(a in a_path(), b in a_path(), ext in prop_oneof![Just(".md"), Just(".gz"), Just(""), Just("b.md")]) {
    agree("normalize", &[&a])?;
    agree("dirname", &[&a])?;
    agree("basename", &[&a])?;
    agree("basename", &[&a, ext])?;
    agree("extname", &[&a])?;
    agree("isAbsolute", &[&a])?;
    agree("join", &[&a, &b])?;
    agree("join", &[])?;
  }
}

#[test]
fn the_path_edges_agree() {
  for p in ["", "/", "//", "//b", "a//b/", "/a/../..", "../../a", ".", "./", "a/..", "/.hidden", "a.b/c"] {
    for name in ["normalize", "dirname", "basename", "extname", "isAbsolute"] {
      assert_eq!(browser("path", name, &[Arg::Str(p)]), rust("path", name, &[Arg::Str(p)]), "path.{name}({p:?})");
    }
  }
}

#[test]
fn text_time_and_crypto_answer_in_the_browser_as_on_the_server() {
  use Arg::{Num, Str};
  let day = 20_701.0 * 86_400_000.0 + 60_067_250.0;
  let long = "a".repeat(200);
  let cases: Vec<(&str, &str, Vec<Arg>)> = vec![
    ("text", "slug", vec![Str("  Crème Brûlée & Café! ")]),
    ("text", "slug", vec![Str("Ünïcödé--stuff__2026 ß Straße")]),
    ("text", "truncate", vec![Str("héllo wörld 🌍!"), Num(13.0)]),
    ("text", "truncate", vec![Str("short"), Num(10.0)]),
    ("time", "format", vec![Num(day), Str("YYYY-MM-DD HH:mm:ss.SSS")]),
    ("time", "add", vec![Num(day), Num(36.0), Str("h")]),
    ("time", "diff", vec![Num(day), Num(0.0), Str("d")]),
    ("time", "parse", vec![Str("2026-09-05T16:41:07.250Z")]),
    ("time", "parse", vec![Str("2026-09-05T18:41+02:00")]),
    ("time", "parse", vec![Str("2026-09-05")]),
    ("time", "parse", vec![Str("Sep 5 2026")]),
    ("crypto", "hash", vec![Str("hello")]),
    ("crypto", "hash", vec![Str("")]),
    ("crypto", "hash", vec![Str(&long)]),
    ("crypto", "verify", vec![Str("hello"), Str("2CF24DBA5FB0A30E26E83B2AC5B9E29E1B161E5C1FA7425E73043362938B9824")]),
    ("crypto", "verify", vec![Str("hello"), Str("nope")]),
    ("crypto", "digest", vec![Str("sha256"), Str("hex"), Str("abc")]),
    ("crypto", "digest", vec![Str("SHA-256"), Str("base64"), Str("ab"), Str("c")]),
  ];
  let mut wrong = Vec::new();
  for (module, name, args) in &cases {
    let (js, rs) = (browser(module, name, args), rust(module, name, args));
    if js != rs {
      wrong.push(format!("{module}.{name}({}): browser {js:?}, rust {rs:?}", args.iter().map(Arg::js).collect::<Vec<_>>().join(", ")));
    }
  }
  assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
