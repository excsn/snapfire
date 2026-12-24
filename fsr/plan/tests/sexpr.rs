use snapfire_fsr_ir::ast::{ArithOp, Builtin, CompareOp, Entry, Expr, Handler, Lit, LogicOp, Stmt, Tmpl};
use snapfire_fsr_ir::Component;
use snapfire_fsr_plan::{ClientEntry, 
  ActionEntry, Child, ComponentEntry, HandlerEntry, Manifest, Node, RouteEntry, RowOwner,
  SourceEntry,
};

fn v(name: &str) -> Box<Expr> {
  Box::new(Expr::Var(name.to_owned()))
}

fn s(text: &str) -> Expr {
  Expr::Lit(Lit::Str(text.to_owned()))
}

/// Every `Expr` variant once, plus the atoms whose bare spelling would other-
/// wise read back as something else.
fn every_expr() -> Vec<Expr> {
  vec![
    Expr::Param("id".to_owned()),
    Expr::Query("page".to_owned()),
    Expr::Session("cart".to_owned()),
    Expr::Store("theme".to_owned()),
    Expr::Identity(vec!["claims".to_owned(), "sub".to_owned()]),
    Expr::Locale,
    Expr::Path,
    Expr::Document,
    Expr::Host,
    Expr::Input,
    Expr::Now,
    Expr::Var("$props".to_owned()),
    Expr::Var("nil".to_owned()),
    Expr::Var("#t".to_owned()),
    Expr::Var("42".to_owned()),
    Expr::Var("a b".to_owned()),
    Expr::Const("src/x.ts#RATE".to_owned()),
    Expr::Lit(Lit::Null),
    Expr::Lit(Lit::Bool(true)),
    Expr::Lit(Lit::Bool(false)),
    Expr::Lit(Lit::Int(i128::MIN)),
    Expr::Lit(Lit::Int(0)),
    Expr::Lit(Lit::Float(1.5)),
    Expr::Lit(Lit::Float(2.0)),
    Expr::Lit(Lit::Float(f64::INFINITY)),
    Expr::Lit(Lit::Float(f64::NEG_INFINITY)),
    s(""),
    s("a \"quoted\" \\ line\nand a tab\t"),
    s("nil"),
    Expr::Object(every_entry()),
    Expr::Array(vec![Entry::Item(s("one")), Entry::Spread(*v("rest"))]),
    Expr::Field(v("row"), "total".to_owned()),
    Expr::Index(v("rows"), Box::new(Expr::Lit(Lit::Int(2)))),
    Expr::Arith(ArithOp::Add, v("a"), v("b")),
    Expr::Arith(ArithOp::Sub, v("a"), v("b")),
    Expr::Arith(ArithOp::Mul, v("a"), v("b")),
    Expr::Arith(ArithOp::Div, v("a"), v("b")),
    Expr::Arith(ArithOp::Rem, v("a"), v("b")),
    Expr::Compare(CompareOp::Eq, v("a"), v("b")),
    Expr::Compare(CompareOp::Ne, v("a"), v("b")),
    Expr::Compare(CompareOp::Lt, v("a"), v("b")),
    Expr::Compare(CompareOp::Le, v("a"), v("b")),
    Expr::Compare(CompareOp::Gt, v("a"), v("b")),
    Expr::Compare(CompareOp::Ge, v("a"), v("b")),
    Expr::Logic(LogicOp::And, v("a"), v("b")),
    Expr::Logic(LogicOp::Or, v("a"), v("b")),
    Expr::Not(v("a")),
    Expr::Coalesce(v("a"), v("b")),
    Expr::Ternary(v("a"), v("b"), v("c")),
    Expr::Template(vec![s("total "), *v("n")]),
    Expr::Call {
      service: "cart".to_owned(),
      method: "add".to_owned(),
      args: vec![("id".to_owned(), *v("id")), ("qty".to_owned(), Expr::Lit(Lit::Int(1)))],
    },
    Expr::Call { service: "cart".to_owned(), method: "clear".to_owned(), args: Vec::new() },
    Expr::NativeCall {
      module: "img".to_owned(),
      method: "thumb".to_owned(),
      args: vec![("src".to_owned(), *v("src"))],
      sync: false,
    },
    Expr::NativeCall {
      module: "img".to_owned(),
      method: "blur".to_owned(),
      args: Vec::new(),
      sync: true,
    },
    Expr::Lambda { params: vec!["n".to_owned(), "q".to_owned()], body: v("n") },
    Expr::Lambda { params: Vec::new(), body: v("n") },
    Expr::Apply { f: v("helper"), args: vec![*v("a"), *v("b")] },
    Expr::Builtin { name: Builtin::Round, args: vec![*v("n")] },
    Expr::Builtin { name: Builtin::ToFixed, args: vec![*v("n"), Expr::Lit(Lit::Int(2))] },
    Expr::Builtin { name: Builtin::EncodeUriComponent, args: vec![*v("q")] },
    Expr::Builtin { name: Builtin::LocaleNumber, args: vec![*v("n")] },
    Expr::Builtin { name: Builtin::Range, args: vec![Expr::Lit(Lit::Int(3))] },
    Expr::Builtin { name: Builtin::Omit, args: vec![*v("o"), s("key")] },
    Expr::Ext { module: "intl".to_owned(), name: "number".to_owned(), args: vec![*v("n")] },
    Expr::Map(v("rows"), v("f")),
    Expr::Filter(v("rows"), v("f")),
    Expr::Reduce(v("rows"), v("seed"), v("f")),
    Expr::Find(v("rows"), v("f")),
    Expr::FindIndex(v("rows"), v("f")),
    Expr::Some(v("rows"), v("f")),
    Expr::Every(v("rows"), v("f")),
    Expr::Entries(v("o")),
    Expr::Keys(v("o")),
    Expr::Values(v("o")),
    Expr::Length(v("rows")),
    Expr::Str(v("n")),
    Expr::Num(v("s")),
    Expr::BigInt(v("n")),
    Expr::Hoist { id: 7, expr: v("n") },
    Expr::Cell(v("n")),
    Expr::ModuleCell { key: Box::new(Expr::lit_str("src/C.svelte#made")), init: v("n") },
    Expr::ReadCell(v("n")),
    Expr::WriteCell(v("n"), v("n")),
    Expr::Locales,
    Expr::Memo { id: "src/lib/totals.ts#total@0123456789abcdef".to_owned(), f: v("helper"), args: vec![*v("a"), *v("b")] },
  ]
}

fn every_entry() -> Vec<Entry> {
  vec![
    Entry::Field("class".to_owned(), s("wide")),
    Entry::Field("...".to_owned(), s("a field whose name is a marker")),
    Entry::Item(s("loose")),
    Entry::Spread(*v("rest")),
    Entry::Computed(s("k"), *v("val")),
  ]
}

fn every_stmt() -> Vec<Stmt> {
  vec![
    Stmt::Let { name: "n".to_owned(), expr: *v("$props") },
    Stmt::If { cond: *v("ok"), then: vec![Stmt::Return(s("yes"))], r#else: Vec::new() },
    Stmt::If {
      cond: *v("ok"),
      then: vec![Stmt::Return(s("yes"))],
      r#else: vec![Stmt::Return(s("no"))],
    },
    Stmt::ForOf { name: "row".to_owned(), over: *v("rows"), body: vec![Stmt::Expr(*v("row"))] },
    Stmt::ForOf { name: "row".to_owned(), over: *v("rows"), body: Vec::new() },
    Stmt::Return(*v("out")),
    Stmt::Guard {
      cond: *v("missing"),
      kind: "NotFound".to_owned(),
      message: Expr::Lit(Lit::Str("no such order".to_owned())),
    },
    Stmt::SessionSet { key: "cart".to_owned(), path: vec![s("items")], value: *v("next") },
    Stmt::SessionSet { key: "cart".to_owned(), path: Vec::new(), value: *v("next") },
    Stmt::SessionDelete { key: "cart".to_owned(), path: vec![s("items")] },
    Stmt::SessionDelete { key: "cart".to_owned(), path: Vec::new() },
    Stmt::Act { action: "desk.save".to_owned(), input: *v("next") },
    Stmt::Expr(*v("side")),
  ]
}

fn every_tmpl() -> Vec<Tmpl> {
  vec![
    Tmpl::Text("plain".to_owned()),
    Tmpl::Text("<>&\"{}".to_owned()),
    Tmpl::Expr(*v("n")),
    Tmpl::Element { tag: "div".to_owned(), attrs: every_entry(), children: vec![Tmpl::Text("in".to_owned())] },
    Tmpl::Element { tag: "br".to_owned(), attrs: Vec::new(), children: Vec::new() },
    Tmpl::Fragment(vec![Tmpl::Text("a".to_owned()), Tmpl::Text("b".to_owned())]),
    Tmpl::Fragment(Vec::new()),
    Tmpl::If {
      cond: *v("ok"),
      then: Box::new(Tmpl::Text("yes".to_owned())),
      r#else: Some(Box::new(Tmpl::Text("no".to_owned()))),
    },
    Tmpl::If { cond: *v("ok"), then: Box::new(Tmpl::Text("yes".to_owned())), r#else: None },
    Tmpl::For {
      over: *v("rows"),
      params: vec!["row".to_owned(), "i".to_owned()],
      body: Box::new(Tmpl::Expr(*v("row"))),
    },
    Tmpl::Let {
      name: "n".to_owned(),
      expr: *v("count"),
      then: Box::new(Tmpl::Expr(*v("n"))),
    },
    Tmpl::Component {
      module: "src/Card.tsx#Card".to_owned(),
      props: vec![Entry::Field("title".to_owned(), s("hi"))],
      children: vec![Tmpl::Text("child".to_owned())],
      id: 3,
      keyed: false,
    },
    Tmpl::Component { module: "src/Card.tsx#Card".to_owned(), props: Vec::new(), children: Vec::new(), id: 0, keyed: false },
    Tmpl::Island {
      module: "src/Cart.tsx#Cart".to_owned(),
      props: vec![Entry::Field("open".to_owned(), Expr::Lit(Lit::Bool(true)))],
      children: vec![Tmpl::Text("fallback".to_owned())],
      when: Some("idle".to_owned()),
      mode: Some("server".to_owned()),
      id: 4, define: false },
    Tmpl::Island {
      module: "src/Cart.tsx#Cart".to_owned(),
      props: Vec::new(),
      children: Vec::new(),
      when: None,
      mode: None,
      id: 0, define: false },
    Tmpl::Island {
      module: "src/elements/time-ago.ts#default".to_owned(),
      props: Vec::new(),
      children: vec![Tmpl::Text("back Monday".to_owned())],
      when: Some("visible".to_owned()),
      mode: None,
      id: 5,
      define: true,
    },
    Tmpl::Slot("content".to_owned()),
    Tmpl::Baked {
      open: "<p class=\"x\">".to_owned(),
      tag: Some("p".to_owned()),
      children: vec![Tmpl::Text("in".to_owned())],
    },
    Tmpl::Baked { open: "<br/>".to_owned(), tag: None, children: Vec::new() },
    Tmpl::Marker("<!--[0-->".to_owned()),
    Tmpl::Html(Expr::var("raw")),
    Tmpl::Place { target: "body".to_owned(), children: vec![Tmpl::Text("modal".to_owned())] },
  ]
}

/// A manifest that reaches every row, every section and every variant of the
/// IR, so a variant added without a form to print it fails here.
fn every_manifest() -> Manifest {
  let body = every_stmt();
  let component = Component {
    body: body.clone(),
    render: Tmpl::Fragment(every_tmpl()),
    state: vec!["count".to_owned(), "open".to_owned()],
    stores: Vec::new(),
    handlers: vec![
      Handler { event: "click".to_owned(), body: body.clone() },
      Handler { event: "submit".to_owned(), body: Vec::new() },
    ],
    owner: snapfire_fsr_ir::Owner::React,
    shadow: Some(snapfire_fsr_ir::ShadowRoot { mode: snapfire_fsr_ir::ShadowMode::Closed, delegates_focus: true, clonable: true, serializable: true }),
    scope: None,
  };
  let tree = Component::new(snapfire_fsr_ir::Owner::React, Vec::new(), Tmpl::Slot("content".to_owned()));
  let node = Node {
    id: 0,
    module: "shell#document".to_owned(),
    source: Some("index".to_owned()),
    deferred: true,
    fallback: Some("routes/loading.tsx#default".to_owned()),
    error: Some("routes/error.tsx#default".to_owned()),
    error_kinds: vec![("not_found".to_owned(), "routes/error.not-found.tsx#default".to_owned())],
    cache_key: Some("page".to_owned()),
    children: vec![Child {
      slot: "content".to_owned(),
      node: Node {
        id: 1,
        module: "routes/page.tsx#default".to_owned(),
        source: None,
        deferred: false,
        fallback: None,
        error: None,
        error_kinds: Vec::new(),
        cache_key: None,
        children: Vec::new(),
        keep: vec!["modal".to_owned()],
      },
    }],
    keep: Vec::new(),
  };
  let mut consts = snapfire_fsr_ir::ast::Consts::new();
  for (i, expr) in every_expr().into_iter().enumerate() {
    consts.insert(format!("src/x.ts#c{i}"), expr);
  }
  Manifest {
    version: 2,
    routes: vec![RouteEntry { pattern: "/".to_owned(), plan: node.clone() }],
    sources: vec![
      SourceEntry {
        id: "index".to_owned(),
        owner: RowOwner::Lowered,
        module: Some("routes/page.loader.ts".to_owned()),
        export: Some("load".to_owned()),
        reason: Some("declared".to_owned()),
        body: Some(body.clone()),
        meta: Some(body.clone()),
        store: Some(body.clone()),
        defaults: Some(body.clone()),
        store_keys: Some(vec!["cart/count".to_owned(), "a key with spaces".to_owned()]),
        paths: Some(body.clone()),
      },
      SourceEntry::rust("declared"),
    ],
    actions: vec![
      ActionEntry {
        id: "cart.add".to_owned(),
        owner: RowOwner::Lowered,
        module: Some("routes/actions.ts".to_owned()),
        export: Some("add".to_owned()),
        input: Some("AddInput".to_owned()),
        reason: None,
        body: Some(body.clone()),
      },
      ActionEntry::rust("cart.clear"),
    ],
    components: vec![
      ComponentEntry { module: "routes/page.tsx#default".to_owned(), body: component, head: Vec::new() },
      ComponentEntry {
        module: "routes/layout.tsx#default".to_owned(),
        body: tree,
        head: vec![snapfire_fsr_plan::HeadRow {
          tag: "link".to_owned(),
          attrs: vec![
            ("rel".to_owned(), "preload".to_owned()),
            ("as".to_owned(), "image".to_owned()),
            ("imagesrcset".to_owned(), "/static/js/app/img/hero.0a1b2c3d.640.avif 640w".to_owned()),
            ("imagesizes".to_owned(), "100vw".to_owned()),
          ],
        }],
      },
      ComponentEntry {
        module: "src/ui/Card.svelte#default".to_owned(),
        body: Component::new(snapfire_fsr_ir::Owner::Svelte, vec![Stmt::Let { name: "half".to_owned(), expr: Expr::Arith(ArithOp::Quot, Box::new(Expr::var("$props").field("n")), Box::new(Expr::Lit(Lit::Int(2)))) }, Stmt::Let { name: "flags".to_owned(), expr: Expr::Arith(ArithOp::UShr, Box::new(Expr::Arith(ArithOp::Shr, Box::new(Expr::Arith(ArithOp::Shl, Box::new(Expr::Arith(ArithOp::BitXor, Box::new(Expr::Arith(ArithOp::BitOr, Box::new(Expr::Arith(ArithOp::BitAnd, Box::new(Expr::var("$props").field("n")), Box::new(Expr::Lit(Lit::Int(1))))), Box::new(Expr::Lit(Lit::Int(2))))), Box::new(Expr::Lit(Lit::Int(3))))), Box::new(Expr::Lit(Lit::Int(4))))), Box::new(Expr::Lit(Lit::Int(5))))), Box::new(Expr::Lit(Lit::Int(6)))) }], Tmpl::Fragment(vec![Tmpl::Marker("<!--[-->".to_owned()), Tmpl::Text("card".to_owned()), Tmpl::Element { tag: "input".to_owned(), attrs: vec![Entry::Baked(" disabled=\"false\"".to_owned())], children: Vec::new() }, Tmpl::Marker("<!--]-->".to_owned())])),
        head: Vec::new(),
      },
    ],
    consts,
    not_found: Some(node.clone()),
    handlers: vec![
      HandlerEntry::lowered("route.GET", "GET", "/api", "routes/route.ts", body.clone()),
      HandlerEntry::rust("route.POST", "POST", "/api"),
    ],
    clients: vec![
      ClientEntry { module: "routes/stars/page.tsx#default".to_owned(), at: "src/ui/Stars.tsx:2:17".to_owned(), message: "`.slice()`, which is not a builtin".to_owned(), hint: Some("the builtins are `map`, `filter`, ...".to_owned()) },
      ClientEntry { module: "routes/broken/page.tsx#default".to_owned(), at: "routes/broken/page.tsx".to_owned(), message: "Expected ';'".to_owned(), hint: None },
    ],
    middleware: Some(body.clone()),
    theme: Some(body),
    themes: vec![
      snapfire_fsr_plan::ThemeEntry { module: "routes/blog/layout.tsx#default".to_owned(), name: "editorial".to_owned(), force: false },
      snapfire_fsr_plan::ThemeEntry { module: "routes/sale/page.tsx#default".to_owned(), name: "a \"winter\" sale".to_owned(), force: true },
    ],
    intercepts: vec![RouteEntry { pattern: "/modal".to_owned(), plan: node }],
    frameworks: [("react".to_owned(), "18.3.1".to_owned()), ("svelte".to_owned(), "5.57.2".to_owned())].into_iter().collect(),
    reads: [("src/ui/Box.vue#default".to_owned(), vec!["cart/count".to_owned(), "user/name".to_owned()])].into_iter().collect(),
    derives: vec![
      snapfire_fsr_plan::DeriveEntry {
        key: "order/total".to_owned(),
        sources: vec!["order/price".to_owned(), "order/qty".to_owned()],
        body: Some(Expr::Arith(ArithOp::Mul, Box::new(Expr::Coalesce(Box::new(Expr::Store("order/price".to_owned())), Box::new(Expr::Lit(Lit::Float(0.0))))), Box::new(Expr::Coalesce(Box::new(Expr::Store("order/qty".to_owned())), Box::new(Expr::Lit(Lit::Float(0.0))))))),
        at: None,
        why: None,
      },
      snapfire_fsr_plan::DeriveEntry { key: "clock/now".to_owned(), sources: Vec::new(), body: None, at: Some("src/main.ts:4:1".to_owned()), why: Some("`Date.now`".to_owned()) },
    ],
    heads: vec![snapfire_fsr_plan::ModuleHead {
      module: "routes/blog/layout.tsx#default".to_owned(),
      head: vec![
        snapfire_fsr_plan::HeadRow { tag: "meta".to_owned(), attrs: vec![("property".to_owned(), "og:image".to_owned()), ("content".to_owned(), "/static/js/app/routes/blog/opengraph-image.1a2b3c4d.png".to_owned())] },
        snapfire_fsr_plan::HeadRow { tag: "meta".to_owned(), attrs: vec![("property".to_owned(), "og:image:alt".to_owned()), ("content".to_owned(), "A \"quoted\" line".to_owned())] },
      ],
    }],
    sheets: vec![snapfire_fsr_plan::ModuleSheets { module: "routes/page.tsx#default".to_owned(), sheets: vec!["src/ui/card.css".to_owned(), "src/ui/Pantry.vue.css".to_owned()] }],
    images: vec![
      snapfire_fsr_plan::ImageEntry { pattern: "/notice/{id}/opengraph-image.png".to_owned(), module: "routes/notice/[id]/opengraph-image.tsx#default".to_owned(), source: Some("notice.$id".to_owned()), width: 1200, height: 630, content_type: "image/png".to_owned(), page: "routes/notice/[id]/page.tsx#default".to_owned(), card: "og".to_owned(), hash: "1a2b3c4d".to_owned(), alt: Some("A \"notice\"".to_owned()), images: None },
      snapfire_fsr_plan::ImageEntry { pattern: "/twitter-image.jpg".to_owned(), module: "routes/twitter-image.tsx#default".to_owned(), source: None, width: 800, height: 418, content_type: "image/jpeg".to_owned(), page: "routes/page.tsx#default".to_owned(), card: "twitter".to_owned(), hash: "5e6f7a8b".to_owned(), alt: None, images: Some(every_stmt()) },
    ],
    functions: vec![
      snapfire_fsr_core::FunctionId::new("src/lib/totals.ts", "total", 0x0123_4567_89ab_cdef),
      snapfire_fsr_core::FunctionId::new("src/lib/format.ts", "format.price", 0),
    ],
    cached: vec![snapfire_fsr_plan::CachedFunction::new(
      snapfire_fsr_core::FunctionId::new("src/lib/totals.ts", "total", 0x0123_4567_89ab_cdef),
      snapfire_fsr_runtime::CachePolicy::parse("5m", Some("90s"), ["catalog", "@shared"], snapfire_fsr_runtime::CacheScope::Shared).unwrap(),
    )],
    cached_components: vec![snapfire_fsr_plan::CachedComponent::new(
      "routes/page.tsx#default",
      snapfire_fsr_runtime::CachePolicy::parse("10m", None, ["catalog"], snapfire_fsr_runtime::CacheScope::Private).unwrap(),
    )],
  }
}

#[test]
fn every_variant_survives_the_round_trip() {
  let manifest = every_manifest();
  let text = manifest.to_sexpr();
  let back = Manifest::from_sexpr(&text).unwrap_or_else(|e| panic!("{e}\n{text}"));
  assert_eq!(manifest, back);
  assert_eq!(text, back.to_sexpr(), "printing is stable");
}

/// `NaN` is the one value equality cannot check, so it is checked by hand.
#[test]
fn a_nan_literal_survives_the_round_trip() {
  let mut manifest = every_manifest();
  manifest.consts.clear();
  manifest.consts.insert("src/x.ts#nan".to_owned(), Expr::Lit(Lit::Float(f64::NAN)));
  let back = Manifest::from_sexpr(&manifest.to_sexpr()).expect("reads");
  match back.consts.get("src/x.ts#nan") {
    Some(Expr::Lit(Lit::Float(f))) => assert!(f.is_nan()),
    other => panic!("{other:?}"),
  }
}

#[test]
fn a_plan_without_a_version_is_refused() {
  let e = Manifest::from_sexpr("(route / (node 0 shell#document))").unwrap_err();
  assert!(e.to_string().contains("(plan"), "{e}");
}

#[test]
fn a_plan_that_does_not_parse_names_no_format_it_was_not_written_in() {
  let sexpr = Manifest::from_sexpr("(plan 7)\n(route /").unwrap_err().to_string();
  assert!(sexpr.starts_with("the plan file does not parse: "), "{sexpr}");
  assert!(!sexpr.contains("JSON"), "{sexpr}");
}

#[test]
fn every_kind_of_row_reads_back_through_from_text() {
  let manifest = every_manifest();
  let back = Manifest::from_text(&manifest.to_sexpr()).expect("sexp reads");
  assert_eq!(manifest, back);
}

#[test]
fn a_non_finite_float_survives_the_round_trip() {
  let mut manifest = every_manifest();
  manifest.consts.clear();
  manifest.consts.insert("src/x.ts#inf".to_owned(), Expr::Lit(Lit::Float(f64::INFINITY)));
  assert_eq!(manifest, Manifest::from_sexpr(&manifest.to_sexpr()).expect("sexp reads"));
}

/// The example plans are build output, so a clean checkout has none. Each one
/// that is there must survive the round trip byte for byte.
#[test]
fn example_plans_round_trip() {
  let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../examples");
  for entry in std::fs::read_dir(root).expect("the examples directory") {
    let dir = entry.expect("a directory entry").path().join("app/generated");
    let path = dir.join("plan.sexp");
    let Ok(source) = std::fs::read_to_string(&path) else { continue };
    let name = path.display();
    let manifest = Manifest::from_text(&source).unwrap_or_else(|e| panic!("{name}: {e}"));
    let text = manifest.to_sexpr();
    let back = Manifest::from_sexpr(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_eq!(manifest, back, "{name} did not survive the round trip");
    assert_eq!(text, back.to_sexpr(), "{name} does not print the same twice");
    assert_eq!(source, text, "{name} is not what the printer writes");
  }
}

// The expression and template layers are generated exhaustively in
// `snapfire_fsr_ir`'s own suite; here the generators stay small and the
// pressure is on the rows, the sections and the node tree.

use proptest::prelude::*;
use proptest::strategy::BoxedStrategy;

fn text() -> BoxedStrategy<String> {
  prop_oneof![
    2 => "[a-zA-Z0-9$#./:@_-]{0,12}",
    1 => "(?s).{0,8}",
    1 => prop_oneof![
      Just(String::new()),
      Just("nil".to_owned()),
      Just("a b".to_owned()),
      Just("(".to_owned()),
      Just("|".to_owned()),
      Just("\"".to_owned()),
      Just(";".to_owned()),
      Just("\n".to_owned()),
      Just("é🌍".to_owned()),
    ],
  ]
  .boxed()
}

fn small_expr() -> BoxedStrategy<Expr> {
  prop_oneof![
    text().prop_map(|s| Expr::Lit(Lit::Str(s))),
    any::<i128>().prop_map(|n| Expr::Lit(Lit::Int(n))),
    any::<f64>().prop_map(|f| Expr::Lit(Lit::Float(f))),
    text().prop_map(Expr::Var),
    text().prop_map(Expr::Param),
    Just(Expr::Locale),
    Just(Expr::Locales),
  ]
  .boxed()
}

fn small_body() -> BoxedStrategy<Vec<Stmt>> {
  prop::collection::vec(
    prop_oneof![
      (text(), small_expr()).prop_map(|(name, expr)| Stmt::Let { name, expr }),
      small_expr().prop_map(Stmt::Return),
      (small_expr(), text(), small_expr()).prop_map(|(cond, kind, message)| Stmt::Guard { cond, kind, message }),
    ],
    0..3,
  )
  .boxed()
}

fn owner() -> BoxedStrategy<RowOwner> {
  prop_oneof![Just(RowOwner::Lowered), Just(RowOwner::Engine), Just(RowOwner::Rust)].boxed()
}

fn node() -> BoxedStrategy<Node> {
  let leaf = (
    any::<u32>(),
    text(),
    prop::option::of(text()),
    any::<bool>(),
    prop::option::of(text()),
    prop::option::of(text()),
    prop::option::of(text()),
    prop::collection::vec(text(), 0..3),
    prop::collection::vec((text(), text()), 0..3),
  )
    .prop_map(|(id, module, source, deferred, fallback, error, cache_key, keep, error_kinds)| Node {
      id,
      module,
      source,
      deferred,
      fallback,
      error,
      error_kinds,
      cache_key,
      children: Vec::new(),
      keep,
    });
  leaf
    .prop_recursive(3, 12, 3, |inner| {
      (inner.clone(), prop::collection::vec((text(), inner), 0..3)).prop_map(|(mut parent, kids)| {
        parent.children = kids.into_iter().map(|(slot, node)| Child { slot, node }).collect();
        parent
      })
    })
    .boxed()
}

fn manifest() -> BoxedStrategy<Manifest> {
  (
    prop::collection::vec((text(), node()), 0..3),
    prop::collection::vec(
      (text(), owner(), prop::option::of(text()), prop::option::of(text()), prop::option::of(text()),
       prop::option::of(small_body()), prop::option::of(small_body()), prop::option::of(small_body()), prop::option::of(small_body())),
      0..3,
    ),
    prop::collection::vec(
      (text(), owner(), prop::option::of(text()), prop::option::of(text()), prop::option::of(text()), prop::option::of(small_body())),
      0..3,
    ),
    prop::collection::vec(
      (text(), text(), text(), owner(), prop::option::of(text()), prop::option::of(text()), prop::option::of(small_body())),
      0..3,
    ),
    prop::option::of(node()),
    prop::option::of(small_body()),
    prop::collection::vec((text(), node()), 0..2),
    prop::collection::vec((text(), small_expr()), 0..3),
    prop::collection::vec((text(), text(), text(), prop::option::of(text())), 0..3),
    prop::collection::vec((text(), text(), any::<u64>()), 0..3),
  )
    .prop_map(|(routes, sources, actions, handlers, not_found, middleware, intercepts, consts, clients, functions)| Manifest {
      version: 3,
      clients: clients.into_iter().map(|(module, at, message, hint)| ClientEntry { module, at, message, hint }).collect(),
      routes: routes.into_iter().map(|(pattern, plan)| RouteEntry { pattern, plan }).collect(),
      sources: sources
        .into_iter()
        .map(|(id, owner, module, export, reason, body, meta, store, paths)| SourceEntry {
          // a `lowered` row must carry a body, which is what the reader checks
          owner: if body.is_none() && owner == RowOwner::Lowered { RowOwner::Rust } else { owner },
          id, module, export, reason, body, meta, store, defaults: None, store_keys: None, paths,
        })
        .collect(),
      actions: actions
        .into_iter()
        .map(|(id, owner, module, export, input, body)| ActionEntry {
          owner: if body.is_none() && owner == RowOwner::Lowered { RowOwner::Rust } else { owner },
          id, module, export, input, reason: None, body,
        })
        .collect(),
      components: Vec::new(),
      consts: consts.into_iter().collect(),
      not_found,
      handlers: handlers
        .into_iter()
        .map(|(id, method, pattern, owner, module, input, body)| HandlerEntry {
          id, method, pattern, owner, module, input, reason: None, body,
        })
        .collect(),
      middleware,
      intercepts: intercepts.into_iter().map(|(pattern, plan)| RouteEntry { pattern, plan }).collect(),
      frameworks: Default::default(),
      reads: Default::default(),
      derives: Vec::new(),
      heads: Vec::new(),
      sheets: Vec::new(),
      images: Vec::new(),
      theme: None,
      themes: Vec::new(),
      functions: functions.into_iter().map(|(module, path, fingerprint)| snapfire_fsr_core::FunctionId::new(module, path, fingerprint)).collect(),
      cached: Vec::new(),
      cached_components: Vec::new(),
    })
    .boxed()
}

proptest! {
  #![proptest_config(ProptestConfig { cases: 384, ..ProptestConfig::default() })]

  /// A generated manifest survives the text and printing it twice is stable.
  #[test]
  fn a_manifest_survives_the_text(m in manifest()) {
    let text = m.to_sexpr();
    let back = Manifest::from_sexpr(&text).map_err(|e| TestCaseError::fail(format!("{e}\n{text}")))?;
    prop_assert_eq!(&back, &m);
    prop_assert_eq!(back.to_sexpr(), text);
  }

  /// Whatever the text is, reading a plan is an answer or an error.
  #[test]
  fn reading_arbitrary_text_as_a_plan_never_panics(src in "(?s).{0,400}") {
    let _ = Manifest::from_sexpr(&src);
    let _ = Manifest::from_text(&src);
  }

  #[test]
  fn plan_shaped_noise_never_panics(src in r#"[()"|; \na-z0-9]{0,200}"#) {
    let _ = Manifest::from_sexpr(&src);
  }

  /// One byte changed in a real plan leaves it readable or refused, never a panic.
  #[test]
  fn a_mutated_plan_never_panics(at in 0usize..65536, byte in prop::sample::select(
    vec![b'(', b')', b'"', b'|', b'\\', b';', b' ', b'\n', b'a', b'0']
  ), op in 0u8..3) {
    let text = every_manifest().to_sexpr();
    let mut bytes = text.into_bytes();
    let at = at % bytes.len();
    match op {
      0 => bytes[at] = byte,
      1 => { bytes.remove(at); }
      _ => bytes.insert(at, byte),
    }
    let _ = Manifest::from_sexpr(&String::from_utf8_lossy(&bytes));
  }

  #[test]
  fn a_truncated_plan_never_panics(cut in 0usize..65536) {
    let text = every_manifest().to_sexpr();
    let src: String = text.chars().take(cut % text.chars().count()).collect();
    let _ = Manifest::from_sexpr(&src);
  }
}

/// Every way a plan file can be malformed at the manifest layer.
#[test]
fn malformed_plans_are_refused() {
  let cases: &[(&str, &str)] = &[
    ("(plan 2)\n(nope)", "not a plan form"),
    ("(plan 2)\n(route /)", "`(route pattern node)`"),
    ("(plan 2)\n(route / (nope 0 m))", "a plan node is `(node"),
    ("(plan 2)\n(route / (node 0))", "needs an id and a module"),
    ("(plan 2)\n(route / (node x m))", "a node id is a number"),
    ("(plan 2)\n(route / (node 0 m (nope)))", "not a node section"),
    ("(plan 2)\n(route / (node 0 m (slot a)))", "`(slot name node)`"),
    ("(plan 2)\n(not-found)", "`not-found` takes one node"),
    ("(plan 2)\n(source id)", "needs an id and an owner"),
    ("(plan 2)\n(source id nope)", "not a row owner"),
    ("(plan 2)\n(source id rust (nope x))", "not a source section"),
    ("(plan 2)\n(action id rust (nope x))", "not an action section"),
    ("(plan 2)\n(handler id GET /)", "an id, a method, a pattern and an owner"),
    ("(plan 2)\n(handler id GET / rust (nope x))", "not a handler section"),
    ("(plan 2)\n(const only)", "`(const name expr)`"),
    ("(plan 2)\n(component)", "needs a module id"),
    ("(plan x)", "a plan version is a number"),
    ("(route / (node 0 m))", "no `(plan <version>)`"),
    ("(plan 99)", "version 99"),
    ("(plan 0)", "version 0"),
  ];
  for (src, want) in cases {
    let err = Manifest::from_sexpr(src).expect_err(&format!("`{src}` must not read")).to_string();
    assert!(err.contains(want), "`{src}`: wanted `{want}`, got `{err}`");
  }
}

/// A `lowered` row with no body is refused.
#[test]
fn a_lowered_row_without_a_body_is_refused() {
  let err = Manifest::from_sexpr("(plan 2)\n(source index lowered)").unwrap_err().to_string();
  assert!(err.contains("`index`") && err.contains("no body"), "{err}");
  let err = Manifest::from_sexpr("(plan 2)\n(action cart.add lowered)").unwrap_err().to_string();
  assert!(err.contains("`cart.add`") && err.contains("no body"), "{err}");
}

/// The manifest layer's own term errors: a head that is not a symbol, a name
/// that is not one and a section with nothing after its name.
#[test]
fn malformed_plan_terms_are_refused() {
  let cases: &[(&str, &str)] = &[
    ("(plan 2)\n((a) b)", "a form starts with a symbol"),
    ("(plan 2)\n(source (a) rust)", "expected a name"),
    ("(plan 2)\n(route / (node 0 m (source)))", "this node section needs a value"),
    ("(plan 2)\n(source id rust (module))", "`module` needs a value"),
    ("(plan)", "`plan` needs a value"),
  ];
  for (src, want) in cases {
    let err = Manifest::from_sexpr(src).expect_err(&format!("`{src}` must not read")).to_string();
    assert!(err.contains(want), "`{src}`: wanted `{want}`, got `{err}`");
  }
}

/// The bytes themselves. Every other test here is self-consistent: it prints,
/// reads back and compares to itself, so a change to the spelling of a form
/// passes all of them while making every `plan.sexp` already on disk unreadable
/// by the new code. This one pins the current format as text.
///
/// The file covers every variant, since `every_manifest` holds them all. When
/// it fails, either the change is a mistake or it is a format change and the
/// file is regenerated with `SEXP_GOLDEN=overwrite`. When the format it
/// changes has been published, that comes with a bump of `FORMAT_VERSION`
/// and a reader that still takes the old spelling, which the earlier format's
/// file below keeps pinned; when it has not, the number stays.
const GOLDEN: &str = include_str!("golden/format-8.sexp");

#[test]
fn the_printed_bytes_are_the_ones_format_8_promises() {
  let printed = every_manifest().to_sexpr();
  if std::env::var("SEXP_GOLDEN").as_deref() == Ok("overwrite") {
    std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/format-8.sexp"), &printed)
      .expect("the golden file is writable");
    return;
  }
  assert_eq!(printed, GOLDEN, "the printer no longer writes format 8");
}

/// The same file read back: a reader that stops accepting what earlier builds
/// wrote fails here rather than at someone's boot.
#[test]
fn the_promised_bytes_still_read() {
  let read = Manifest::from_sexpr(GOLDEN).expect("format 8 still reads");
  assert_eq!(read, every_manifest());
  assert_eq!(read.to_sexpr(), GOLDEN);
}

/// Format 7, as the builds before `function` rows wrote it.
const GOLDEN_7: &str = include_str!("golden/format-7.sexp");

#[test]
fn a_format_7_plan_still_reads() {
  let read = Manifest::from_sexpr(GOLDEN_7).expect("format 7 still reads");
  let mut expected = every_manifest();
  forget_functions(&mut expected);
  assert_eq!(read, expected);
  assert_eq!(read.to_sexpr(), expected.to_sexpr(), "and prints as format 8");
}

/// Every `function` row dropped, which is what a plan written before format 8 carries.
fn forget_functions(manifest: &mut Manifest) {
  manifest.functions.clear();
  manifest.cached.clear();
  manifest.cached_components.clear();
  manifest.consts.retain(|_, expr| !matches!(expr, Expr::Memo { .. }));
}

/// Format 6, as the builds before marker nodes and Svelte components wrote it.
const GOLDEN_6: &str = include_str!("golden/format-6.sexp");

#[test]
fn a_format_6_plan_still_reads() {
  let read = Manifest::from_sexpr(GOLDEN_6).expect("format 6 still reads");
  let mut expected = every_manifest();
  forget_svelte(&mut expected);
  forget_functions(&mut expected);
  assert_eq!(read, expected);
  assert_eq!(read.to_sexpr(), expected.to_sexpr(), "and prints as format 8");
}

/// Every marker, html and place node, every cell expression, the Svelte-owned component, the `svelte` framework and the module sheets dropped, which is what a plan written before format 7 carries.
fn forget_svelte(manifest: &mut Manifest) {
  manifest.sheets.clear();
  manifest.consts.retain(|_, expr| !matches!(expr, Expr::Cell(_) | Expr::ModuleCell { .. } | Expr::ReadCell(_) | Expr::WriteCell(..) | Expr::Locales));
  manifest.components.retain(|entry| entry.body.owner != snapfire_fsr_ir::Owner::Svelte);
  manifest.frameworks.remove("svelte");
  for entry in &mut manifest.components {
    if let Tmpl::Fragment(children) = &mut entry.body.render {
      children.retain(|child| !matches!(child, Tmpl::Marker(_) | Tmpl::Html(_) | Tmpl::Place { .. }));
    }
  }
}

/// Format 5, as the builds before `derive` rows wrote it.
const GOLDEN_5: &str = include_str!("golden/format-5.sexp");

#[test]
fn a_format_5_plan_still_reads() {
  let read = Manifest::from_sexpr(GOLDEN_5).expect("format 5 still reads");
  let mut expected = every_manifest();
  forget_derives(&mut expected);
  forget_svelte(&mut expected);
  forget_functions(&mut expected);
  assert_eq!(read, expected);
  assert_eq!(read.to_sexpr(), expected.to_sexpr(), "and prints as format 8");
}

/// Every `derive` row, every `module-head` row and every source's `defaults` dropped, which is what a plan written before format 6 carries.
fn forget_derives(manifest: &mut Manifest) {
  manifest.derives.clear();
  manifest.heads.clear();
  manifest.images.clear();
  manifest.theme = None;
  manifest.themes.clear();
  for source in &mut manifest.sources {
    source.defaults = None;
  }
}

/// Every source's `store-keys` and every island's `reads` dropped, which is
/// what a plan written before format 5 carries.
fn forget_store_reads(manifest: &mut Manifest) {
  manifest.reads.clear();
  for source in &mut manifest.sources {
    source.store_keys = None;
  }
}

/// The same plan with no component naming its owner, as the builds before
/// format 5 wrote it: a component that names none is React's.
const UNOWNED: &str = include_str!("golden/unowned.sexp");

#[test]
fn a_plan_whose_components_name_no_owner_still_reads() {
  let read = Manifest::from_sexpr(UNOWNED).expect("a plan without owners still reads");
  let mut expected = every_manifest();
  forget_store_reads(&mut expected);
  forget_derives(&mut expected);
  forget_svelte(&mut expected);
  forget_functions(&mut expected);
  assert_eq!(read, expected);
  assert_eq!(read.to_sexpr(), expected.to_sexpr(), "and prints as format 8");
}

/// Format 4, as the builds before a component's head rows wrote it.
const GOLDEN_4: &str = include_str!("golden/format-4.sexp");

#[test]
fn a_format_4_plan_still_reads() {
  let read = Manifest::from_sexpr(GOLDEN_4).expect("format 4 still reads");
  let mut expected = every_manifest();
  forget_heads(&mut expected);
  forget_store_reads(&mut expected);
  forget_derives(&mut expected);
  forget_svelte(&mut expected);
  forget_functions(&mut expected);
  assert_eq!(read, expected);
  assert_eq!(read.to_sexpr(), expected.to_sexpr(), "and prints as format 8");
}

/// Every component's head rows dropped, which is what a plan written before
/// format 5 carries.
fn forget_heads(manifest: &mut Manifest) {
  for entry in &mut manifest.components {
    entry.head.clear();
  }
}

/// Format 3, as the builds before per-kind error modules wrote it.
const GOLDEN_3: &str = include_str!("golden/format-3.sexp");

#[test]
fn a_format_3_plan_still_reads() {
  let read = Manifest::from_sexpr(GOLDEN_3).expect("format 3 still reads");
  let mut expected = every_manifest();
  forget_error_kinds(&mut expected);
  forget_heads(&mut expected);
  forget_store_reads(&mut expected);
  forget_derives(&mut expected);
  forget_svelte(&mut expected);
  forget_functions(&mut expected);
  assert_eq!(read, expected);
  assert_eq!(read.to_sexpr(), expected.to_sexpr(), "and prints as format 8");
}

/// Every node's per-kind error modules dropped, which is what a plan written
/// before format 4 carries.
fn forget_error_kinds(manifest: &mut Manifest) {
  fn strip(node: &mut snapfire_fsr_plan::Node) {
    node.error_kinds.clear();
    for child in &mut node.children {
      strip(&mut child.node);
    }
  }
  for route in manifest.routes.iter_mut().chain(manifest.intercepts.iter_mut()) {
    strip(&mut route.plan);
  }
  if let Some(node) = &mut manifest.not_found {
    strip(node);
  }
}

/// Format 2, as the builds before `client` rows wrote it: everything in it
/// still reads.
const GOLDEN_2: &str = include_str!("golden/format-2.sexp");

#[test]
fn a_format_2_plan_still_reads() {
  let read = Manifest::from_sexpr(GOLDEN_2).expect("format 2 still reads");
  let mut expected = every_manifest();
  expected.version = 2;
  expected.clients.clear();
  forget_error_kinds(&mut expected);
  forget_heads(&mut expected);
  forget_store_reads(&mut expected);
  forget_derives(&mut expected);
  forget_svelte(&mut expected);
  forget_functions(&mut expected);
  assert_eq!(read, expected);
  assert_eq!(read.to_sexpr(), expected.to_sexpr(), "and prints as format 8");
}

/// One row printed alone is the same bytes the whole file holds for it.
#[test]
fn a_row_views_as_the_file_writes_it_and_a_source_section_alone() {
  use snapfire_fsr_plan::sexpr::ViewError;
  let manifest = Manifest::from_sexpr(GOLDEN).unwrap();
  for id in ["index", "declared", "cart.add", "route.GET", "routes/page.tsx#default", "order/total"] {
    let row = manifest.view(id, None).unwrap();
    assert!(GOLDEN.contains(row.trim_end()), "{id} prints as the file holds it:\n{row}");
    assert!(row.ends_with(")\n"), "{id} is one form");
  }
  let meta = manifest.view("index", Some("meta")).unwrap();
  assert!(meta.starts_with("(meta\n  (let n $props)\n") && meta.ends_with("  (do side))\n"), "{meta}");
  assert!(!meta.contains("(body"), "the section prints without its neighbours:\n{meta}");
  assert_eq!(manifest.view("declared", Some("store")), Err(ViewError::Absent { id: "declared".into(), section: "store".into(), present: "no sections".into() }));
  assert_eq!(manifest.view("index", Some("head")), Err(ViewError::NoSuchSection { section: "head".into() }));
  assert_eq!(manifest.view("cart.add", Some("body")), Err(ViewError::OneBody { id: "cart.add".into() }));
  assert_eq!(manifest.view("nothing", None), Err(ViewError::Unknown { id: "nothing".into() }));
  assert_eq!(manifest.row_ids(), ["index", "declared", "cart.add", "cart.clear", "route.GET", "route.POST", "routes/page.tsx#default", "routes/layout.tsx#default", "src/ui/Card.svelte#default", "order/total", "clock/now"]);
}
