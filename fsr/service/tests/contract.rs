use snapfire_fsr_core::{TypedArray, Value, ValueMap};
use snapfire_fsr_service::{
  Contract, ContractError, Field, Method, Service, Type, TypeDef, TypedElement, Variant,
};

fn users() -> Contract {
  Contract::new()
    .record(
      "User",
      vec![
        Field::new("id", Type::U64),
        Field::new("name", Type::Str),
        Field::new("nickname", Type::optional(Type::Str)),
      ],
    )
    .union(
      "Tier",
      vec![Variant::unit("free"), Variant::unit("paid"), Variant::with("trial", Type::U32)],
    )
    .service(
      "users",
      Service::new()
        .method("get", Method::new(vec![Field::new("id", Type::U64)], Type::named("User")))
        .method(
          "list",
          Method::new(vec![Field::new("limit", Type::optional(Type::U32))], Type::list(Type::named("User"))),
        )
        .method("tier", Method::new(vec![], Type::named("Tier"))),
    )
}

fn user_value(id: i128, name: &str) -> Value {
  let mut map = ValueMap::default();
  map.insert("id".to_owned(), Value::Int(id));
  map.insert("name".to_owned(), Value::str(name));
  Value::Map(map)
}

fn args(pairs: Vec<(&str, Value)>) -> ValueMap {
  pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
}

#[test]
fn conform_makes_an_integral_number_a_double_and_nothing_else() {
  let contract = Contract::new().record("Line", vec![Field::new("total", Type::F64), Field::new("n", Type::I64), Field::new("more", Type::optional(Type::list(Type::F32)))]);
  let mut line = ValueMap::default();
  line.insert("total".to_owned(), Value::Int(320));
  line.insert("n".to_owned(), Value::Int(2));
  line.insert("more".to_owned(), Value::seq(vec![Value::UInt(7), Value::F32(1.5)]));
  let mut value = Value::Map(line);
  assert!(contract.check_value(&Type::named("Line"), &value, "line").is_err(), "an integer where the contract says double is a mismatch before conforming");
  contract.conform(&Type::named("Line"), &mut value);
  let Value::Map(line) = &value else { panic!("{value:?}") };
  assert_eq!(line["total"], Value::F64(320.0));
  assert_eq!(line["n"], Value::Int(2));
  assert_eq!(line["more"], Value::seq(vec![Value::F32(7.0), Value::F32(1.5)]));
  contract.check_value(&Type::named("Line"), &value, "line").unwrap();

  let mut fractional = Value::Map(ValueMap::from_iter([("total".to_owned(), Value::F64(1.5)), ("n".to_owned(), Value::F64(2.5))]));
  contract.conform(&Type::named("Line"), &mut fractional);
  assert!(contract.check_value(&Type::named("Line"), &fractional, "line").is_err(), "a fraction where the contract says integer stays a mismatch");
}

#[test]
fn the_artifact_round_trips_through_json() {
  let contract = users();
  let back = Contract::from_json(&contract.to_json()).unwrap();
  assert_eq!(back, contract, "the artifact is the truth both front ends produce");
  assert!(contract.to_json().contains("\"u64\""), "widths survive the artifact");
}

#[test]
fn validate_catches_a_dangling_type_reference() {
  let contract = Contract::new().service(
    "users",
    Service::new().method("get", Method::new(vec![], Type::named("Ghost"))),
  );
  assert!(matches!(
    contract.validate().unwrap_err(),
    ContractError::UnknownType { name, .. } if name == "Ghost"
  ));
  assert!(users().validate().is_ok());
}

#[test]
fn a_call_is_checked_against_the_signature() {
  let contract = users();
  assert!(contract.check_call("users", "get", &args(vec![("id", Value::Int(7))])).is_ok());
  assert!(contract.check_call("users", "list", &ValueMap::default()).is_ok(), "an optional param may be omitted");

  assert!(matches!(
    contract.check_call("billing", "get", &ValueMap::default()).unwrap_err(),
    ContractError::UnknownService(name) if name == "billing"
  ));
  assert!(matches!(
    contract.check_call("users", "purge", &ValueMap::default()).unwrap_err(),
    ContractError::UnknownMethod { .. }
  ));
  assert!(matches!(
    contract.check_call("users", "get", &ValueMap::default()).unwrap_err(),
    ContractError::MissingField { field, .. } if field == "id"
  ));
  assert!(matches!(
    contract.check_call("users", "get", &args(vec![("id", Value::Int(7)), ("extra", Value::Null)])).unwrap_err(),
    ContractError::UnknownField { field, .. } if field == "extra"
  ));
  let err = contract
    .check_call("users", "get", &args(vec![("id", Value::str("7"))]))
    .unwrap_err();
  assert_eq!(err.to_string(), "users.get.id: expected u64, found str");
}

#[test]
fn integer_widths_are_enforced_at_the_boundary() {
  let contract = users();
  let too_big = Value::Int(i128::from(u64::MAX) + 1);
  assert!(contract.check_call("users", "get", &args(vec![("id", too_big)])).is_err());
  assert!(contract.check_call("users", "get", &args(vec![("id", Value::Int(-1))])).is_err());
  assert!(contract
    .check_call("users", "get", &args(vec![("id", Value::Int(i128::from(u64::MAX)))]))
    .is_ok(), "the full u64 range survives, which JSON numbers would not");

  assert!(contract.check_value(&Type::U128, &Value::uint(u128::MAX), "x").is_ok());
  assert!(contract.check_value(&Type::I32, &Value::Int(i128::from(i32::MAX) + 1), "x").is_err());
  assert!(contract.check_value(&Type::F64, &Value::Int(1), "x").is_err(), "no silent numeric coercion");
}

#[test]
fn records_are_strict_in_both_directions() {
  let contract = users();
  assert!(contract.check_return("users", "get", &user_value(1, "alice")).is_ok());

  let mut missing = ValueMap::default();
  missing.insert("id".to_owned(), Value::Int(1));
  assert!(matches!(
    contract.check_return("users", "get", &Value::Map(missing)).unwrap_err(),
    ContractError::MissingField { field, .. } if field == "name"
  ));

  let Value::Map(mut extra) = user_value(1, "alice") else { unreachable!() };
  extra.insert("admin".to_owned(), Value::Bool(true));
  assert!(matches!(
    contract.check_return("users", "get", &Value::Map(extra)).unwrap_err(),
    ContractError::UnknownField { field, .. } if field == "admin"
  ));

  let Value::Map(mut with_optional) = user_value(1, "alice") else { unreachable!() };
  with_optional.insert("nickname".to_owned(), Value::Null);
  assert!(contract.check_return("users", "get", &Value::Map(with_optional)).is_ok());
}

#[test]
fn unions_carry_tags_and_payloads() {
  let contract = users();
  assert!(contract
    .check_return("users", "tier", &Value::Variant { tag: "free".into(), payload: None })
    .is_ok());
  assert!(contract
    .check_return(
      "users",
      "tier",
      &Value::Variant { tag: "trial".into(), payload: Some(Box::new(Value::Int(14))) }
    )
    .is_ok());

  let err = contract
    .check_return("users", "tier", &Value::Variant { tag: "enterprise".into(), payload: None })
    .unwrap_err();
  assert!(matches!(err, ContractError::UnknownVariant { .. }));
  assert!(err.to_string().contains("free, paid, trial"));

  assert!(contract
    .check_return("users", "tier", &Value::Variant { tag: "free".into(), payload: Some(Box::new(Value::Null)) })
    .is_err(), "a unit arm carries no payload");
}

#[test]
fn lists_maps_bytes_and_typed_arrays_name_the_failing_position() {
  let contract = users();
  let good = Value::seq(vec![user_value(1, "alice"), user_value(2, "bob")]);
  assert!(contract.check_return("users", "list", &good).is_ok());

  let bad = Value::seq(vec![user_value(1, "alice"), Value::str("nope")]);
  let err = contract.check_return("users", "list", &bad).unwrap_err();
  assert!(err.to_string().starts_with("users.list()[1]:"), "{err}");

  assert!(contract.check_value(&Type::map(Type::I64), &Value::Map(args(vec![("a", Value::Int(1))])), "m").is_ok());
  assert!(contract.check_value(&Type::Bytes, &Value::Bytes(vec![1, 2]), "b").is_ok());
  assert!(contract
    .check_value(&Type::Array(TypedElement::Float64), &Value::TypedArray(TypedArray::from_f64s(&[1.5])), "a")
    .is_ok());
  assert!(contract
    .check_value(&Type::Array(TypedElement::Float64), &Value::TypedArray(TypedArray::from_f32s(&[1.5])), "a")
    .is_err(), "element width is part of the type");
  assert!(contract.check_value(&Type::Array(TypedElement::Uint8Clamped), &Value::TypedArray(TypedArray::from_clamped(&[255])), "a").is_ok());
  assert!(contract.check_value(&Type::Array(TypedElement::Float16), &Value::TypedArray(TypedArray::from_f16_bits(&[0x3c00])), "a").is_ok());
  assert!(contract.check_value(&Type::Array(TypedElement::Uint8Clamped), &Value::Bytes(vec![255]), "a").is_err(), "a clamped array is not bytes");
  assert!(contract.check_value(&Type::Bytes, &Value::TypedArray(TypedArray::from_clamped(&[255])), "b").is_err());
  assert!(contract.check_value(&Type::Array(TypedElement::Uint8), &Value::Bytes(vec![1]), "a").is_ok(), "a contract written before `Uint8Array` was bytes");
  let found = contract.check_value(&Type::Array(TypedElement::Float64), &Value::TypedArray(TypedArray::from_f16_bits(&[0x3c00])), "a").unwrap_err();
  assert_eq!(found.to_string(), "a: expected array<f64>, found array<f16>");
}

/// The vocabulary has to receive proto3 and OpenAPI without a redesign, since
/// a brownfield shop imports contracts it already maintains.
#[test]
fn the_vocabulary_receives_a_proto3_message() {
  let contract = Contract::new()
    .union("Status", vec![Variant::unit("ACTIVE"), Variant::unit("SUSPENDED")])
    .union(
      "Payment",
      vec![Variant::with("card", Type::Str), Variant::with("invoice", Type::U64)],
    )
    .record(
      "Account",
      vec![
        Field::new("id", Type::U64),
        Field::new("balance_cents", Type::I64),
        Field::new("labels", Type::list(Type::Str)),
        Field::new("annotations", Type::map(Type::Str)),
        Field::new("status", Type::named("Status")),
        Field::new("payment", Type::named("Payment")),
        Field::new("blob", Type::Bytes),
        Field::new("closed_at", Type::optional(Type::I64)),
      ],
    )
    .service(
      "accounts",
      Service::new().method("get", Method::new(vec![Field::new("id", Type::U64)], Type::named("Account"))),
    );
  contract.validate().unwrap();

  let account = Value::Map(args(vec![
    ("id", Value::Int(9)),
    ("balance_cents", Value::Int(-250)),
    ("labels", Value::seq(vec![Value::str("vip")])),
    ("annotations", Value::Map(args(vec![("region", Value::str("eu"))]))),
    ("status", Value::Variant { tag: "ACTIVE".into(), payload: None }),
    ("payment", Value::Variant { tag: "card".into(), payload: Some(Box::new(Value::str("4242"))) }),
    ("blob", Value::Bytes(vec![0, 1, 2])),
  ]));
  contract.check_return("accounts", "get", &account).unwrap();
}

#[test]
fn a_union_of_records_covers_openapi_oneof() {
  let contract = Contract::new()
    .record("Dog", vec![Field::new("bark", Type::Bool)])
    .record("Cat", vec![Field::new("purr", Type::Bool)])
    .union("Pet", vec![Variant::with("dog", Type::named("Dog")), Variant::with("cat", Type::named("Cat"))])
    .service("pets", Service::new().method("get", Method::new(vec![], Type::named("Pet"))));
  contract.validate().unwrap();

  let pet = Value::Variant {
    tag: "cat".into(),
    payload: Some(Box::new(Value::Map(args(vec![("purr", Value::Bool(true))])))),
  };
  contract.check_return("pets", "get", &pet).unwrap();

  let wrong = Value::Variant {
    tag: "cat".into(),
    payload: Some(Box::new(Value::Map(args(vec![("bark", Value::Bool(true))])))),
  };
  assert!(contract.check_return("pets", "get", &wrong).is_err());
}

#[test]
fn a_typedef_is_data_the_build_can_read_back() {
  let json = users().to_json();
  let back = Contract::from_json(&json).unwrap();
  let Some(TypeDef::Record { fields, .. }) = back.types.get("User") else { panic!("User is a record") };
  assert_eq!(fields[0], Field::new("id", Type::U64));
  assert_eq!(back.method("users", "get").unwrap().returns, Type::named("User"));
}

/// A route template naming an argument the call does not
/// carry and metadata that is not a string, are refused rather than skipped.
#[cfg(feature = "http")]
#[test]
fn a_route_argument_and_metadata_that_cannot_be_sent_are_refused() {
  use futures::executor::block_on;
  use snapfire_fsr_service::{Call, HttpTransport, Route, Transport};

  let transport =
    HttpTransport::new("http://127.0.0.1:1").route("fleet.getServer", Route::get("/servers/{id}"));
  let call = |args: ValueMap, metadata: ValueMap| {
    let mut call = Call::new("fleet", "getServer", args);
    call.metadata = metadata;
    call
  };

  let mut args = ValueMap::default();
  args.insert("other".to_owned(), Value::str("x"));
  let error = block_on(transport.call(call(args, ValueMap::default()))).expect_err("the id is not there");
  assert!(error.message.contains("does not carry"), "{}", error.message);

  let mut args = ValueMap::default();
  args.insert("id".to_owned(), Value::str("7"));
  let mut metadata = ValueMap::default();
  metadata.insert("x-count".to_owned(), Value::Int(3));
  let error = block_on(transport.call(call(args, metadata))).expect_err("a header is a string");
  assert!(error.message.contains("not a string"), "{}", error.message);
}

#[test]
fn conform_text_reads_a_form_body_as_the_type_the_contract_declares() {
  let contract = Contract::new().record(
    "Reserve",
    vec![
      Field::new("tool_id", Type::Str),
      Field::new("days", Type::optional(Type::F64)),
      Field::new("count", Type::I64),
      Field::new("keep", Type::Bool),
    ],
  );
  let mut posted = Value::Map(ValueMap::from_iter([
    ("tool_id".to_owned(), Value::str("3")),
    ("days".to_owned(), Value::str("5")),
    ("count".to_owned(), Value::str(" 12 ")),
    ("keep".to_owned(), Value::str("on")),
  ]));
  assert!(contract.check_value(&Type::named("Reserve"), &posted, "input").is_err(), "text where the contract says a number is a mismatch before conforming");
  contract.conform_text(&Type::named("Reserve"), &mut posted);
  let Value::Map(fields) = &posted else { panic!("{posted:?}") };
  assert_eq!(fields["tool_id"], Value::str("3"), "a declared string stays the string it was");
  assert_eq!(fields["days"], Value::F64(5.0));
  assert_eq!(fields["count"], Value::Int(12));
  assert_eq!(fields["keep"], Value::Bool(true));
  contract.check_value(&Type::named("Reserve"), &posted, "input").unwrap();
}

/// REQUESTS 11.127.
#[test]
fn conform_text_gathers_a_field_declared_as_a_list_and_reads_a_repeated_text_field_as_its_last_value() {
  let contract = Contract::new().record(
    "Bulk",
    vec![Field::new("ids", Type::list(Type::U64)), Field::new("tags", Type::optional(Type::list(Type::Str))), Field::new("name", Type::Str), Field::new("one", Type::list(Type::Str))],
  );
  let mut posted = Value::Map(ValueMap::from_iter([
    ("ids".to_owned(), Value::seq(vec![Value::str("3"), Value::str("5")])),
    ("tags".to_owned(), Value::seq(vec![Value::str("a"), Value::str("b")])),
    ("name".to_owned(), Value::seq(vec![Value::str("first"), Value::str("last")])),
    ("one".to_owned(), Value::str("only")),
  ]));
  contract.conform_text(&Type::named("Bulk"), &mut posted);
  let Value::Map(fields) = &posted else { panic!("{posted:?}") };
  assert_eq!(fields["ids"], Value::seq(vec![Value::Int(3), Value::Int(5)]), "each value read as the list's item type");
  assert_eq!(fields["tags"], Value::seq(vec![Value::str("a"), Value::str("b")]));
  assert_eq!(fields["name"], Value::str("last"), "a text field posted twice keeps the last value");
  assert_eq!(fields["one"], Value::seq(vec![Value::str("only")]), "a single value of a list is a list of one");
  contract.check_value(&Type::named("Bulk"), &posted, "input").unwrap();
}

#[test]
fn conform_text_leaves_what_it_cannot_read_for_the_check_to_refuse() {
  let contract = Contract::new().record("Reserve", vec![Field::new("days", Type::optional(Type::F64)), Field::new("count", Type::I64)]);
  let mut empty = Value::Map(ValueMap::from_iter([("days".to_owned(), Value::str("")), ("count".to_owned(), Value::str("2"))]));
  contract.conform_text(&Type::named("Reserve"), &mut empty);
  let Value::Map(fields) = &empty else { panic!("{empty:?}") };
  assert_eq!(fields["days"], Value::Null, "an empty field of an optional is the absent one");
  contract.check_value(&Type::named("Reserve"), &empty, "input").unwrap();

  let mut nonsense = Value::Map(ValueMap::from_iter([("days".to_owned(), Value::str("soon")), ("count".to_owned(), Value::str("2"))]));
  contract.conform_text(&Type::named("Reserve"), &mut nonsense);
  let err = contract.check_value(&Type::named("Reserve"), &nonsense, "input").unwrap_err();
  assert_eq!(err.to_string(), "input.days: expected f64, found str");
}

#[test]
fn a_contract_that_is_not_json_is_a_contract_error() {
  let error: snapfire_fsr_service::ContractError = Contract::from_json("{").unwrap_err();
  assert!(!error.to_string().is_empty());
}
