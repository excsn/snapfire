#![cfg(feature = "grpc")]

use snapfire_fsr_core::{Value, ValueMap};
use snapfire_fsr_service::typescript::declarations;
use snapfire_fsr_service::{import_proto_source, Freshness, ImportError, Type, TypeDef};

const INVENTORY: &str = r#"
syntax = "proto3";
package shop.inventory;
import "google/protobuf/timestamp.proto";
import "google/protobuf/empty.proto";

enum Status { UNKNOWN = 0; ACTIVE = 1; RETIRED = 2; }

message StockRequest { int64 product_id = 1; }

message StockLevel {
  int64 product_id = 1;
  int32 on_hand = 2;
  uint32 reserved = 3;
  string warehouse = 4;
  Status status = 5;
  repeated string bins = 6;
  map<string, int32> by_bin = 7;
  optional double weight_kg = 8;
  Location location = 9;
  google.protobuf.Timestamp counted_at = 10;
  message Location { string aisle = 1; }
}

service Inventory {
  rpc GetStock (StockRequest) returns (StockLevel);
  rpc Ping (google.protobuf.Empty) returns (google.protobuf.Empty);
}
"#;

#[test]
fn a_proto_lowers_to_a_contract_and_keeps_its_descriptors() {
  let imported = import_proto_source("inventory.proto", INVENTORY, "inventory").unwrap();
  let contract = &imported.contract;

  let get = contract.method("inventory", "getStock").expect("one service takes the client's name and methods go lowerCamel");
  assert_eq!(get.params.len(), 1, "the request message's fields spread into arguments");
  assert_eq!(get.params[0].name, "product_id");
  assert_eq!(get.params[0].ty, Type::I64);
  assert_eq!(get.returns, Type::named("StockLevel"));

  let ping = contract.method("inventory", "ping").unwrap();
  assert!(ping.params.is_empty(), "Empty in is no arguments");
  assert_eq!(ping.returns, Type::Null, "Empty out is null");

  let Some(TypeDef::Record { fields, .. }) = contract.types.get("StockLevel") else { panic!("StockLevel") };
  let field = |name: &str| fields.iter().find(|f| f.name == name).map(|f| f.ty.clone()).unwrap_or_else(|| panic!("{name}"));
  assert_eq!(field("product_id"), Type::I64);
  assert_eq!(field("on_hand"), Type::I32);
  assert_eq!(field("reserved"), Type::U32);
  assert_eq!(field("status"), Type::Str, "an enum is its value name");
  assert_eq!(field("bins"), Type::list(Type::Str));
  assert_eq!(field("by_bin"), Type::map(Type::I32));
  assert_eq!(field("weight_kg"), Type::optional(Type::F64), "proto3 optional has presence");
  assert_eq!(field("location"), Type::optional(Type::named("StockLevelLocation")), "a message field is nullable and a nested name joins");
  assert_eq!(field("counted_at"), Type::optional(Type::Str), "Timestamp is a nullable RFC 3339 string");
  assert!(contract.types.contains_key("StockLevelLocation"));

  assert_eq!(imported.methods[0].0, "inventory.getStock");
  assert_eq!(imported.methods[0].1.path, "/shop.inventory.Inventory/GetStock");
  assert_eq!(imported.methods[0].1.input, "shop.inventory.StockRequest");

  let ts = declarations(contract);
  assert!(ts.contains("getStock(args: { product_id: bigint; }): Promise<StockLevel>;"), "{ts}");
}

#[test]
fn a_streaming_method_and_a_non_string_map_key_are_refused() {
  let streaming = "syntax = \"proto3\"; message A {} service S { rpc Watch (A) returns (stream A); }";
  let err = import_proto_source("s.proto", streaming, "s").unwrap_err();
  assert!(matches!(err, ImportError::Unsupported { .. }), "{err}");
  assert!(err.to_string().contains("streaming"), "{err}");

  let keyed = "syntax = \"proto3\"; message A { map<int32, string> m = 1; } service S { rpc Get (A) returns (A); }";
  let err = import_proto_source("k.proto", keyed, "k").unwrap_err();
  assert!(err.to_string().contains("keyed by int32"), "{err}");
}

#[test]
fn values_round_trip_through_the_messages() {
  let imported = import_proto_source("inventory.proto", INVENTORY, "inventory").unwrap();
  let request = "shop.inventory.StockRequest";
  let mut args = ValueMap::default();
  args.insert("product_id".to_owned(), Value::Int(9_007_199_254_740_993));
  let bytes = imported.encode(request, &args).unwrap();
  assert!(!bytes.is_empty());

  let mut extra = ValueMap::default();
  extra.insert("nope".to_owned(), Value::int(1));
  assert!(imported.encode(request, &extra).is_err(), "an argument the message lacks is refused");

  let level = "shop.inventory.StockLevel";
  let mut fields = ValueMap::default();
  fields.insert("product_id".to_owned(), Value::Int(9_007_199_254_740_993));
  fields.insert("on_hand".to_owned(), Value::int(12));
  fields.insert("warehouse".to_owned(), Value::str("north"));
  fields.insert("status".to_owned(), Value::str("ACTIVE"));
  fields.insert("bins".to_owned(), Value::seq(vec![Value::str("a1")]));
  fields.insert("counted_at".to_owned(), Value::str("2026-09-02T10:00:00Z"));
  let mut by_bin = ValueMap::default();
  by_bin.insert("a1".to_owned(), Value::int(3));
  fields.insert("by_bin".to_owned(), Value::Map(by_bin));
  let bytes = imported.encode(level, &fields).unwrap();
  let back = imported.decode(level, &bytes).unwrap();
  let Value::Map(map) = back else { panic!("a record") };
  assert_eq!(map.get("product_id"), Some(&Value::Int(9_007_199_254_740_993)), "int64 keeps its width past 2^53");
  assert_eq!(map.get("warehouse"), Some(&Value::str("north")));
  assert_eq!(map.get("status"), Some(&Value::str("ACTIVE")));
  assert_eq!(map.get("reserved"), Some(&Value::int(0)), "an unset scalar is present at its default");
  assert_eq!(map.get("location"), Some(&Value::Null), "an unset message is null");
  assert_eq!(map.get("counted_at"), Some(&Value::str("2026-09-02T10:00:00Z")));
  assert_eq!(map.get("weight_kg"), Some(&Value::Null), "an unset optional scalar is null");
  let Some(Value::Map(by_bin)) = map.get("by_bin") else { panic!("by_bin") };
  assert_eq!(by_bin.get("a1"), Some(&Value::int(3)));
}

const ANNOTATED: &str = r#"
syntax = "proto3";
package shop.inventory;
import "snapfire/fsr.proto";

message StockRequest { int64 product_id = 1; }
message StockLevel { int64 product_id = 1; int32 on_hand = 2; }
message Adjustment { int64 product_id = 1; int32 by = 2; }
message Adjusted { int32 on_hand = 1; }

service Inventory {
  rpc GetStock (StockRequest) returns (StockLevel) {
    option (snapfire.fsr.cache) = { ttl: "30s", tags: ["catalog", "stock"], scope: SHARED, stale: "2m" };
  }
  rpc Peek (StockRequest) returns (StockLevel) {
    option (snapfire.fsr.cache) = { ttl: "5s" };
  }
  rpc Adjust (Adjustment) returns (Adjusted) {
    option (snapfire.fsr.writes) = "catalog";
    option (snapfire.fsr.writes) = "stock";
  }
}
"#;

#[test]
fn a_method_option_from_the_shipped_file_is_the_cache_policy() {
  let imported = import_proto_source("inventory.proto", ANNOTATED, "inventory").unwrap();
  let contract = &imported.contract;
  let get = contract.method("inventory", "getStock").unwrap();
  assert_eq!(get.cache, Some(Freshness::ttl("30s").tags(["catalog", "stock"]).shared().stale("2m")));
  assert!(get.writes.is_empty());
  let peek = contract.method("inventory", "peek").unwrap();
  assert_eq!(peek.cache, Some(Freshness::ttl("5s")), "scope is private and stale absent unless said, as on an operation");
  let adjust = contract.method("inventory", "adjust").unwrap();
  assert_eq!(adjust.cache, None);
  assert_eq!(adjust.writes, ["catalog", "stock"]);
}

#[test]
fn a_cache_option_without_a_ttl_and_an_unknown_option_are_refused() {
  let no_ttl = ANNOTATED.replace(r#"{ ttl: "5s" }"#, r#"{ tags: ["stock"] }"#);
  let Err(ImportError::Malformed { at, what }) = import_proto_source("inventory.proto", &no_ttl, "inventory") else { panic!("imported") };
  assert_eq!(at, "shop.inventory.Inventory.Peek (snapfire.fsr.cache)");
  assert_eq!(what, "a cache without a ttl");

  let unimported = ANNOTATED.replace("import \"snapfire/fsr.proto\";\n", "");
  let Err(ImportError::Malformed { at, what }) = import_proto_source("inventory.proto", &unimported, "inventory") else { panic!("imported") };
  assert_eq!(at, "inventory.proto");
  assert!(what.contains("snapfire.fsr.cache"), "an option whose file was not imported is the compiler's error with the name: {what}");
}

const MARKED: &str = r#"
syntax = "proto3";
package shop.billing;
import "snapfire/fsr.proto";

message AccountRequest { int64 id = 1; }
message Account {
  string plan = 1;
  string key = 2 [(snapfire.fsr.server_only) = true];
}

service Billing {
  rpc GetAccount (AccountRequest) returns (Account);
}
"#;

#[test]
fn a_field_option_from_the_shipped_file_marks_the_field_server_only() {
  let imported = import_proto_source("billing.proto", MARKED, "billing").unwrap();
  let Some(TypeDef::Record { fields, .. }) = imported.contract.types.get("Account") else { panic!("Account is a record: {:?}", imported.contract.types.keys().collect::<Vec<_>>()) };
  let only: Vec<(&str, bool)> = fields.iter().map(|field| (field.name.as_str(), field.server_only)).collect();
  assert_eq!(only, [("plan", false), ("key", true)]);
}
