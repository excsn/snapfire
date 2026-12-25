//! What a lowered body reads and the memo that follows from it: one row per
//! read kind, each against whether the body can be memoized, the reason when
//! it cannot and the request parts its key carries when it can.

use snapfire_fsr::reach::{BodyReach, Call, Memo, Part, Read, Within};
use snapfire_fsr_core::{Params, Value, ValueMap};
use snapfire_fsr_ir::{Body, Extensions, Reach};
use snapfire_fsr_runtime::{Identity, RequestCtx, SessionCell, Static};
use snapfire_fsr_service::Contract;

const CONTRACT: &str = r#"{ "services": {
  "cat": { "methods": { "list": { "params": [], "returns": { "list": "str" }, "cache": { "ttl": "5m", "scope": "shared", "tags": ["catalog"] } } } },
  "ledger": { "methods": { "pay": { "params": [], "returns": "str", "writes": ["catalog"] } } },
  "cms": { "methods": { "list": { "params": [], "returns": { "list": "str" } } } } } }"#;

const CONSTS: &str = r#"(const src/q.ts#Q (query q))
(const src/q.ts#term (fn () (query term)))
(const src/q.ts#deep (obj (inner (const src/q.ts#Q))))"#;

struct Parsed {
  body: Body,
  meta: Option<Body>,
  consts: snapfire_fsr_ir::ast::Consts,
}

fn parse(body: &str, meta: Option<&str>) -> Parsed {
  let meta = meta.map(|m| format!(" (meta {m})")).unwrap_or_default();
  let text = format!("(plan 7)\n(source s lowered (module m.ts) (body {body}){meta})\n{CONSTS}\n");
  let mut manifest = snapfire_fsr_plan::Manifest::from_text(&text).unwrap_or_else(|e| panic!("{text}: {e}"));
  let row = manifest.sources.remove(0);
  Parsed { body: row.body.unwrap(), meta: row.meta, consts: manifest.consts }
}

fn reach_of(body: &str, meta: Option<&str>) -> BodyReach {
  let parsed = parse(body, meta);
  let contract = Contract::from_json(CONTRACT).unwrap();
  let mut extensions = Extensions::standard();
  extensions.register("shop.stock", Reach::Body, |_, _| Ok(Value::Null));
  extensions.register("shop.label", Reach::Render, |_, _| Ok(Value::Null));
  let bearer = vec!["cms".to_owned()];
  let within = Within::new().consts(&parsed.consts).contract(&contract).extensions(&extensions).bearer(&bearer);
  BodyReach::of(&parsed.body, parsed.meta.as_ref(), &within)
}

enum Expect {
  Keyed { parts: Vec<Part>, anonymous: bool },
  Refused(Vec<Read>),
}

fn keyed(parts: Vec<Part>) -> Expect {
  Expect::Keyed { parts, anonymous: false }
}

fn call(service: &str, method: &str, writes: bool, bearer: bool) -> Call {
  Call::new(service, method).writes(writes).bearer(bearer)
}

#[test]
fn each_read_kind_answers_its_memo_and_class() {
  use Expect::Refused;
  let rows: Vec<(&str, &str, Option<&str>, Expect, Static)> = vec![
    ("nothing", "(ret (obj (n 1)))", None, keyed(vec![]), Static::Fixed),
    ("a query key", "(ret (obj (q (query q))))", None, keyed(vec![Part::Query("q".into())]), Static::Dynamic),
    ("a query key through a module constant", "(ret (obj (q (const src/q.ts#Q))))", None, keyed(vec![Part::Query("q".into())]), Static::Dynamic),
    ("a query key through a constant a constant reads", "(ret (obj (q (const src/q.ts#deep))))", None, keyed(vec![Part::Query("q".into())]), Static::Dynamic),
    ("a query key through a called helper", "(ret (obj (t (apply (const src/q.ts#term)))))", None, keyed(vec![Part::Query("term".into())]), Static::Dynamic),
    ("the whole query", "(ret (obj (q (query-all))))", None, keyed(vec![Part::QueryAll]), Static::Dynamic),
    ("a route parameter", "(ret (obj (slug (param slug))))", None, keyed(vec![Part::Param("slug".into())]), Static::Fixed),
    ("every route parameter", "(ret (obj (p (params-all))))", None, keyed(vec![Part::ParamsAll]), Static::Fixed),
    ("the path", "(ret (obj (at (path))))", None, keyed(vec![Part::Path]), Static::Fixed),
    ("the document's path", "(ret (obj (at (document))))", None, keyed(vec![Part::Document]), Static::Fixed),
    ("the locale", "(ret (obj (l (locale))))", None, keyed(vec![]), Static::Fixed),
    ("the configured locales", "(ret (obj (l (locales))))", None, keyed(vec![]), Static::Fixed),
    ("the host", "(ret (obj (h (host))))", None, keyed(vec![Part::Host]), Static::Dynamic),
    ("the address", "(ret (obj (a (address))))", None, keyed(vec![Part::Address]), Static::Dynamic),
    ("the identity", "(ret (obj (who (identity subject))))", None, Expect::Keyed { parts: vec![], anonymous: true }, Static::Anonymous),
    ("a call through a bearer service", "(ret (obj (posts (call cms list))))", None, Expect::Keyed { parts: vec![], anonymous: true }, Static::Anonymous),
    ("a call to a cached method", "(ret (obj (items (call cat list))))", None, keyed(vec![]), Static::Fixed),
    ("a session key", "(ret (obj (n (session count))))", None, Refused(vec![Read::Session("count".into())]), Static::Dynamic),
    ("a session write", "(session-set count () 1) (ret (obj))", None, Refused(vec![Read::SessionWrite]), Static::Dynamic),
    ("the clock", "(ret (obj (at (now))))", None, Refused(vec![Read::Clock]), Static::Dynamic),
    ("the clock through the standard library", "(ret (obj (at (ext time now))))", None, Refused(vec![Read::Clock]), Static::Dynamic),
    ("randomness", "(ret (obj (id (ext crypto random 8))))", None, Refused(vec![Read::Random]), Static::Dynamic),
    ("a fresh id", "(ret (obj (id (ext id new))))", None, Refused(vec![Read::Random]), Static::Dynamic),
    ("a store key", "(ret (obj (c (store cart/count))))", None, Refused(vec![Read::Store("cart/count".into())]), Static::Dynamic),
    ("a call to a method that writes tags", "(ret (obj (r (call ledger pay))))", None, Refused(vec![Read::Call(call("ledger", "pay", true, false))]), Static::Fixed),
    ("a native call", "(ret (obj (r (native shop price))))", None, Refused(vec![Read::Native { module: "shop".into(), method: "price".into() }]), Static::Fixed),
    ("a standard member reading the machine", "(ret (obj (r (ext file read \"a.txt\"))))", None, Refused(vec![Read::Machine { module: "file".into(), name: "read".into() }]), Static::Dynamic),
    ("a render member of the standard library", "(ret (obj (n (ext intl number 3.5))))", None, keyed(vec![]), Static::Fixed),
    ("an application extension of body reach", "(ret (obj (n (ext shop stock))))", None, Refused(vec![Read::Extension("shop.stock".into())]), Static::Fixed),
    ("an application extension of render reach", "(ret (obj (n (ext shop label))))", None, keyed(vec![]), Static::Fixed),
    ("a loader's input", "(ret (obj (i (input))))", None, Refused(vec![Read::Input]), Static::Dynamic),
    ("a meta reading its input, the loader's data", "(ret (obj (n 1)))", Some("(ret (obj (title (. (input) n))))"), keyed(vec![]), Static::Fixed),
    ("a meta reading a query key", "(ret (obj (n 1)))", Some("(ret (obj (title (query q))))"), keyed(vec![Part::Query("q".into())]), Static::Dynamic),
    (
      "a session read beside a query key",
      "(ret (obj (q (query q)) (n (session count)) (at (now))))",
      None,
      Refused(vec![Read::Session("count".into()), Read::Clock]),
      Static::Dynamic,
    ),
  ];
  let mut wrong = Vec::new();
  for (name, body, meta, expect, class) in rows {
    let reach = reach_of(body, meta);
    if reach.class() != class {
      wrong.push(format!("{name}: class {:?}, expected {class:?}", reach.class()));
    }
    match (reach.memo(), expect) {
      (Memo::Keyed(key), Expect::Keyed { parts, anonymous }) if key.parts() == parts.as_slice() && key.anonymous() == anonymous => {}
      (Memo::Refused(reasons), Expect::Refused(expected)) if reasons == expected => {}
      (memo, _) => wrong.push(format!("{name}: {memo:?}")),
    }
  }
  assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_service_call_names_whether_its_method_writes() {
  let reach = reach_of("(ret (obj (a (call cat list)) (b (call ledger pay)) (c (call cms list))))", None);
  let calls: Vec<&Call> = reach.calls().collect();
  assert_eq!(calls, vec![&call("cat", "list", false, false), &call("cms", "list", false, true), &call("ledger", "pay", true, false)]);
}

fn ctx(query: &[(&str, &str)]) -> RequestCtx {
  let mut ctx = RequestCtx::anonymous(Params::new());
  ctx.query = query.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
  ctx
}

#[test]
fn a_key_carries_the_value_of_each_part_read_and_nothing_else() {
  let Memo::Keyed(key) = reach_of("(ret (obj (q (query q))))", None).memo() else { panic!("keyed") };
  let a = key.of(&ctx(&[("q", "a")])).unwrap();
  assert_eq!(key.of(&ctx(&[("q", "a"), ("page", "2")])).unwrap(), a, "a key the body does not read leaves the key alone");
  assert_ne!(key.of(&ctx(&[("q", "b")])).unwrap(), a);
  assert_ne!(key.of(&ctx(&[])).unwrap(), key.of(&ctx(&[("q", "")])).unwrap(), "an absent key and an empty one differ");
  assert_ne!(key.of(&ctx(&[("q", "a|q=b")])).unwrap(), key.of(&ctx(&[("q", "a")])).unwrap());

  let Memo::Keyed(all) = reach_of("(ret (obj (q (query-all))))", None).memo() else { panic!("keyed") };
  assert_ne!(all.of(&ctx(&[("q", "a")])).unwrap(), all.of(&ctx(&[("q", "a"), ("page", "2")])).unwrap());
  assert_eq!(all.of(&ctx(&[("q", "a"), ("page", "2")])).unwrap(), all.of(&ctx(&[("page", "2"), ("q", "a")])).unwrap(), "the query's order does not matter");
}

#[test]
fn a_key_for_a_body_reading_the_identity_is_for_an_anonymous_request_only() {
  let Memo::Keyed(key) = reach_of("(ret (obj (who (identity subject))))", None).memo() else { panic!("keyed") };
  let anonymous = ctx(&[]);
  assert!(key.of(&anonymous).is_some());
  let mut signed_in = ctx(&[]);
  signed_in.session = SessionCell::new(ValueMap::default(), Some(Identity::new("u1".into(), ValueMap::default())));
  assert_eq!(key.of(&signed_in), None);

  let Memo::Keyed(plain) = reach_of("(ret (obj (n 1)))", None).memo() else { panic!("keyed") };
  assert!(plain.of(&signed_in).is_some(), "a body reading nothing of the identity is keyed for anyone");
  assert!(plain.for_anonymous().of(&signed_in).is_none());
}

#[test]
fn a_body_calling_a_cached_function_reads_it_and_what_it_reads() {
  let id = "src/lib/search.ts#search@00000000000000aa";
  let reach = reach_of(&format!("(ret (memo \"{id}\" (fn (t) (call cat list)) 1))"), None);
  assert_eq!(reach.cached().collect::<Vec<_>>(), [id]);
  assert!(reach.calls().any(|c| c.service == "cat"), "the function's own calls are the body's");
  assert_eq!(reach.class(), Static::Fixed);
  assert!(matches!(reach.memo(), Memo::Keyed(_)));
  let refused = reach_of(&format!("(ret (memo \"{id}\" (fn (t) (concat t (session user) (now))) 1))"), None);
  let Memo::Refused(reads) = refused.memo() else { panic!("{refused:?}") };
  assert_eq!(snapfire_fsr::reach::named(&reads), "the session key `user`, the clock");
}
