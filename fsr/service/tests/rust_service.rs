use std::sync::Arc;

use futures::executor::block_on;
use snapfire_fsr_core::{Value, ValueMap};
use snapfire_fsr_macros::{service, Record};
use snapfire_fsr_runtime::{FailureKind, FromNativeValue, IntoNativeValue, ServiceError};
use snapfire_fsr_runtime::Identity;
use snapfire_fsr_service::{Call, Caller, Contract, ContractType, DeclaredService, Field, NoCredentials, Scope, Services, Transport, Type, TypeDef, Variant};

#[derive(Record, Debug, PartialEq)]
pub struct Server {
  pub name: String,
  pub load_avg: f64,
}

#[derive(Record)]
pub struct Added {
  pub count: u32,
  pub first: Option<Server>,
}

#[derive(Clone, Default)]
pub struct ServerFleet;

#[service]
impl ServerFleet {
  #[cache(ttl = "15s", tags = ["servers"], scope = "shared", stale = "2m")]
  pub async fn list_servers(&self, section: String) -> Result<Vec<Server>, ServiceError> {
    match section.as_str() {
      "down" => Err(ServiceError::new(FailureKind::Unavailable, "server_fleet", "listServers", "unreachable")),
      _ => Ok(vec![Server { name: format!("{section}-1"), load_avg: 0.5 }]),
    }
  }

  pub fn count(&self) -> u32 {
    self.tally()
  }

  #[writes("servers")]
  pub async fn add(&self, server: Server, note: Option<String>) -> Added {
    let _ = note;
    Added { count: 1, first: Some(server) }
  }

  pub fn touch(&self) {}

  pub fn mine(&self, caller: Caller, section: String) -> Result<String, ServiceError> {
    Ok(format!("{}:{section}", caller.require()?.subject))
  }

  pub fn whoami(&self, caller: Caller) -> Option<String> {
    caller.identity.map(|who| who.subject)
  }

  fn tally(&self) -> u32 {
    2
  }
}

fn call(method: &str, args: ValueMap) -> Call {
  Call::new("server_fleet", method, args)
}

#[test]
fn the_contract_is_read_off_the_signatures() {
  assert_eq!(ServerFleet::NAME, "server_fleet");
  let contract = ServerFleet::contract();
  contract.validate().unwrap();
  let service = &contract.services["server_fleet"];
  assert_eq!(service.methods.keys().collect::<Vec<_>>(), vec!["listServers", "count", "add", "touch", "mine", "whoami"]);
  assert_eq!(service.methods["mine"].params.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), vec!["section"]);
  assert!(service.methods["whoami"].params.is_empty());
  let list = &service.methods["listServers"];
  assert_eq!(list.params.len(), 1);
  assert_eq!((list.params[0].name.as_str(), &list.params[0].ty), ("section", &Type::Str));
  assert_eq!(list.returns, Type::list(Type::named("Server")));
  let cache = list.cache.as_ref().unwrap();
  assert_eq!((cache.ttl.as_str(), cache.tags.as_slice(), cache.scope, cache.stale.as_deref()), ("15s", &["servers".to_owned()][..], Scope::Shared, Some("2m")));
  assert_eq!(service.methods["count"].returns, Type::U32);
  let add = &service.methods["add"];
  assert_eq!(add.params[0].ty, Type::named("Server"));
  assert_eq!(add.params[1].ty, Type::optional(Type::Str));
  assert_eq!(add.writes, vec!["servers".to_owned()]);
  assert_eq!(service.methods["touch"].returns, Type::Null);
  let TypeDef::Record { fields, .. } = &contract.types["Server"] else { panic!("a record") };
  assert_eq!(fields.iter().map(|f| (f.name.as_str(), f.ty.clone())).collect::<Vec<_>>(), vec![("name", Type::Str), ("loadAvg", Type::F64)]);
  let TypeDef::Record { fields, .. } = &contract.types["Added"] else { panic!("a record") };
  assert_eq!(fields[1].ty, Type::optional(Type::named("Server")));
}

#[test]
fn a_call_is_answered_by_the_method_it_names() {
  let fleet = ServerFleet;
  let mut args = ValueMap::default();
  args.insert("section".to_owned(), Value::str("web"));
  let Value::Seq(servers) = block_on(fleet.call(call("listServers", args))).unwrap() else { panic!("a list") };
  assert_eq!(Vec::<Server>::from_native_value(Value::Seq(servers)).unwrap(), vec![Server { name: "web-1".to_owned(), load_avg: 0.5 }]);
  assert_eq!(block_on(fleet.call(call("count", ValueMap::default()))).unwrap(), Value::Int(2));
  assert_eq!(block_on(fleet.call(call("touch", ValueMap::default()))).unwrap(), Value::Null);

  let mut args = ValueMap::default();
  args.insert("server".to_owned(), Server { name: "db-1".to_owned(), load_avg: 0.1 }.into_native_value());
  let Value::Map(added) = block_on(fleet.call(call("add", args))).unwrap() else { panic!("a map") };
  assert_eq!(added.get("count"), Some(&Value::Int(1)));
  assert!(matches!(added.get("first"), Some(Value::Map(first)) if first.get("name") == Some(&Value::str("db-1"))));
}

#[test]
fn a_failure_travels_as_the_calls_error() {
  let fleet = ServerFleet;
  let mut args = ValueMap::default();
  args.insert("section".to_owned(), Value::str("down"));
  let err = block_on(fleet.call(call("listServers", args))).unwrap_err();
  assert_eq!((err.kind, err.message.as_str()), (FailureKind::Unavailable, "unreachable"));

  let err = block_on(fleet.call(call("purge", ValueMap::default()))).unwrap_err();
  assert_eq!((err.kind, err.service.as_str(), err.method.as_str()), (FailureKind::NotFound, "server_fleet", "purge"));

  let mut wrong = ValueMap::default();
  wrong.insert("section".to_owned(), Value::Int(1));
  let err = block_on(fleet.call(call("listServers", wrong))).unwrap_err();
  assert_eq!((err.kind, err.service.as_str(), err.method.as_str()), (FailureKind::Invalid, "server_fleet", "listServers"));
}

#[test]
fn the_registry_checks_a_call_against_the_written_contract() {
  let services = Services::builder()
    .contract(ServerFleet::contract())
    .transport(ServerFleet::NAME, Arc::new(ServerFleet))
    .build();
  let handle = services.bind_anonymous();
  let mut args = ValueMap::default();
  args.insert("section".to_owned(), Value::str("web"));
  assert!(matches!(block_on(handle.call("server_fleet", "listServers", args)).unwrap(), Value::Seq(_)));
  let err = block_on(handle.call("server_fleet", "listServers", ValueMap::default())).unwrap_err();
  assert_eq!(err.kind, FailureKind::Invalid);
}

#[test]
fn a_caller_parameter_is_filled_from_the_call_and_kept_out_of_the_arguments() {
  let fleet = ServerFleet;
  assert_eq!(block_on(fleet.call(call("whoami", ValueMap::default()))).unwrap(), Value::Null);
  let mut args = ValueMap::default();
  args.insert("section".to_owned(), Value::str("web"));
  let err = block_on(fleet.call(call("mine", args.clone()))).unwrap_err();
  assert_eq!((err.kind, err.method.as_str(), err.message.as_str()), (FailureKind::Unauthorized, "mine", "`mine` needs an identified caller"));

  let mut identified = call("mine", args);
  identified.identity = Some(Identity::new("alice".to_owned(), ValueMap::default()));
  assert_eq!(block_on(fleet.call(identified)).unwrap(), Value::str("alice:web"));

  let services = Services::builder().contract(ServerFleet::contract()).transport(ServerFleet::NAME, Arc::new(ServerFleet)).build();
  let handle = services.bind(Some(Identity::new("bob".to_owned(), ValueMap::default())), Arc::new(NoCredentials));
  assert_eq!(block_on(handle.call("server_fleet", "whoami", ValueMap::default())).unwrap(), Value::str("bob"));
  let mut leaked = ValueMap::default();
  leaked.insert("caller".to_owned(), Value::str("mallory"));
  assert_eq!(block_on(handle.call("server_fleet", "whoami", leaked)).unwrap_err().kind, FailureKind::Invalid);
}

#[derive(Record, Debug, PartialEq)]
pub struct Tagged {
  pub r#type: String,
}

#[test]
fn a_raw_identifier_field_is_keyed_without_its_prefix() {
  let Value::Map(map) = Tagged { r#type: "gift".to_owned() }.into_native_value() else { panic!("a map") };
  assert_eq!(map.keys().collect::<Vec<_>>(), vec!["type"]);
  assert_eq!(Tagged::from_native_value(Value::Map(map)).unwrap(), Tagged { r#type: "gift".to_owned() });
}

#[derive(Record, Debug, Clone, PartialEq)]
pub enum Layout {
  Table,
  CreatedAt,
  #[record(name = "cal")]
  Calendar,
}

#[derive(Record, Debug, Clone, PartialEq)]
pub enum Order {
  Kind,
  Property(u32),
  Sorted { property: String, is_descending: bool, #[record(optional)] note: Option<Layout> },
}

#[test]
fn an_enum_record_is_a_union_whose_arms_are_its_variants() {
  let mut contract = Contract::new();
  <Order as ContractType>::define(&mut contract.types);
  assert_eq!(<Order as ContractType>::contract_type(), Type::named("Order"));
  assert_eq!(contract.types["Order"], TypeDef::Union { variants: vec![Variant::unit("kind"), Variant::with("property", Type::U32), Variant::with("sorted", Type::named("OrderSorted"))] });
  assert_eq!(
    contract.types["OrderSorted"],
    TypeDef::record(vec![
      Field::new("property", Type::Str).present(true),
      Field::new("isDescending", Type::Bool).present(true),
      Field::new("note", Type::optional(Type::named("Layout"))),
    ])
  );
  assert_eq!(contract.types["Layout"], TypeDef::Union { variants: vec![Variant::unit("table"), Variant::unit("createdAt"), Variant::unit("cal")] });
  contract.validate().unwrap();
}

#[test]
fn an_enum_record_crosses_as_a_variant_the_contract_accepts_and_comes_back_whole() {
  let mut contract = Contract::new();
  <Order as ContractType>::define(&mut contract.types);
  let sorted = Order::Sorted { property: "title".to_owned(), is_descending: true, note: None };
  let cases = [
    (Order::Kind, Value::Variant { tag: "kind".to_owned(), payload: None }),
    (Order::Property(3), Value::Variant { tag: "property".to_owned(), payload: Some(Box::new(Value::Int(3))) }),
  ];
  for (order, value) in cases {
    assert_eq!(order.clone().into_native_value(), value);
    assert_eq!(Order::from_native_value(value), Some(order));
  }
  let value = sorted.clone().into_native_value();
  let Value::Variant { tag, payload: Some(payload) } = &value else { panic!("a variant with a payload: {value:?}") };
  let Value::Map(fields) = &**payload else { panic!("a record payload") };
  assert_eq!((tag.as_str(), fields.keys().map(|k| k.as_str()).collect::<Vec<_>>()), ("sorted", vec!["property", "isDescending"]));
  contract.check_value(&Type::named("Order"), &value, "order").unwrap();
  assert_eq!(Order::from_native_value(value), Some(sorted));
  let noted = Order::Sorted { property: "title".to_owned(), is_descending: false, note: Some(Layout::Calendar) }.into_native_value();
  contract.check_value(&Type::named("Order"), &noted, "order").unwrap();

  assert_eq!(Order::from_native_value(Value::Variant { tag: "cancelled".to_owned(), payload: None }), None);
  assert_eq!(Order::from_native_value(Value::Variant { tag: "kind".to_owned(), payload: Some(Box::new(Value::Null)) }), None);
  assert_eq!(Order::from_native_value(Value::Variant { tag: "property".to_owned(), payload: None }), None);
  assert_eq!(Order::from_native_value(Value::str("kind")), None);
}

#[derive(Clone, Default)]
pub struct Views;

#[service]
impl Views {
  pub fn layouts(&self) -> Vec<Layout> {
    vec![Layout::Table, Layout::Calendar]
  }

  pub fn order_of(&self, order: Order) -> Order {
    order
  }
}

#[test]
fn a_service_answers_and_takes_an_enum_record_through_the_checked_registry() {
  let contract = Views::contract();
  contract.validate().unwrap();
  assert_eq!(contract.services["views"].methods["layouts"].returns, Type::list(Type::named("Layout")));
  let services = Services::builder().contract(Views::contract()).transport(Views::NAME, Arc::new(Views)).build();
  let handle = services.bind_anonymous();
  let answer = block_on(handle.call("views", "layouts", ValueMap::default())).unwrap();
  assert_eq!(Vec::<Layout>::from_native_value(answer), Some(vec![Layout::Table, Layout::Calendar]));
  let mut args = ValueMap::default();
  args.insert("order".to_owned(), Order::Property(7).into_native_value());
  assert_eq!(Order::from_native_value(block_on(handle.call("views", "orderOf", args)).unwrap()), Some(Order::Property(7)));
}

#[derive(Record, Debug, Clone, PartialEq)]
pub struct Blob {
  pub name: String,
  pub data: Vec<u8>,
  pub thumb: Option<Vec<u8>>,
}

#[derive(Clone, Default)]
pub struct Vault;

#[service]
impl Vault {
  pub fn put(&self, name: String, data: Vec<u8>) -> u64 {
    (name.len() + data.len()) as u64
  }

  pub fn get(&self, name: String) -> Vec<u8> {
    name.into_bytes()
  }

  pub async fn keep(&self, blob: Blob) -> Result<Blob, ServiceError> {
    Ok(blob)
  }
}

#[test]
fn a_vec_of_u8_is_bytes_in_the_contract_and_its_typescript() {
  let contract = Vault::contract();
  contract.validate().unwrap();
  let methods = &contract.services["vault"].methods;
  assert_eq!(methods["put"].params.iter().map(|p| (p.name.as_str(), p.ty.clone())).collect::<Vec<_>>(), vec![("name", Type::Str), ("data", Type::Bytes)]);
  assert_eq!(methods["get"].returns, Type::Bytes);
  assert_eq!(
    contract.types["Blob"],
    TypeDef::record(vec![
      Field::new("name", Type::Str).present(true),
      Field::new("data", Type::Bytes).present(true),
      Field::new("thumb", Type::optional(Type::Bytes)).present(true),
    ])
  );
  let declarations = snapfire_fsr_service::typescript::declarations(&contract);
  for expected in ["export interface Blob {\n  name: string;\n  data: Uint8Array;\n  thumb: Uint8Array | null;\n}", "    put(args: { name: string; data: Uint8Array; }): Promise<bigint>;", "    get(args: { name: string; }): Promise<Uint8Array>;"] {
    assert!(declarations.contains(expected), "missing {expected} in {declarations}");
  }
}

#[test]
fn a_service_takes_and_answers_bytes_through_the_checked_registry() {
  let services = Services::builder().contract(Vault::contract()).transport(Vault::NAME, Arc::new(Vault)).build();
  let handle = services.bind_anonymous();

  let mut args = ValueMap::default();
  args.insert("name".to_owned(), Value::str("a.png"));
  args.insert("data".to_owned(), Value::Bytes(vec![137, 80, 78, 71]));
  assert_eq!(block_on(handle.call("vault", "put", args)).unwrap(), Value::Int(9));

  let mut args = ValueMap::default();
  args.insert("name".to_owned(), Value::str("hi"));
  assert_eq!(block_on(handle.call("vault", "get", args)).unwrap(), Value::Bytes(vec![104, 105]));

  let blob = Blob { name: "a".to_owned(), data: vec![0, 255], thumb: Some(vec![1]) };
  let mut args = ValueMap::default();
  args.insert("blob".to_owned(), blob.clone().into_native_value());
  let kept = block_on(handle.call("vault", "keep", args)).unwrap();
  let Value::Map(fields) = &kept else { panic!("a record: {kept:?}") };
  assert_eq!((fields.get("data"), fields.get("thumb")), (Some(&Value::Bytes(vec![0, 255])), Some(&Value::Bytes(vec![1]))));
  assert_eq!(Blob::from_native_value(kept), Some(blob));

  let mut args = ValueMap::default();
  args.insert("name".to_owned(), Value::str("a.png"));
  args.insert("data".to_owned(), Value::seq(vec![Value::Int(137), Value::Int(80)]));
  let err = block_on(handle.call("vault", "put", args)).unwrap_err();
  assert_eq!(err.kind, FailureKind::Invalid, "a list of numbers is not bytes: {err}");
}

#[test]
fn every_service_linked_into_the_binary_is_in_one_contract() {
  let linked = snapfire_fsr_service::linked_contract().unwrap();
  assert_eq!(linked.services.keys().collect::<Vec<_>>(), vec!["server_fleet", "vault", "views"]);
  let mut all = ServerFleet::contract();
  all.adopt(Views::contract(), "views").unwrap();
  all.adopt(Vault::contract(), "vault").unwrap();
  for (name, def) in &all.types {
    assert_eq!(linked.types.get(name), Some(def), "{name}");
  }
  assert_eq!(linked.types.len(), all.types.len());
}

#[test]
fn a_binary_asked_for_its_contract_writes_it_before_main_and_exits() {
  let out = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-linked-contract-{}.json", std::process::id()));
  let _ = std::fs::remove_file(&out);
  let status = std::process::Command::new(std::env::current_exe().unwrap())
    .arg("--exact")
    .arg("a_test_that_does_not_exist")
    .env(snapfire_fsr_service::CONTRACT_OUT, &out)
    .output()
    .unwrap();
  assert!(status.status.success(), "{}", String::from_utf8_lossy(&status.stderr));
  assert!(status.stdout.is_empty(), "the test harness never ran: {}", String::from_utf8_lossy(&status.stdout));
  let written: Contract = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
  assert_eq!(written, snapfire_fsr_service::linked_contract().unwrap());
  std::fs::remove_file(&out).unwrap();
}
