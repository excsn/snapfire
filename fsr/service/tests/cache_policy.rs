use std::time::Duration;

use snapfire_fsr_macros::service;
use snapfire_fsr_runtime::{CachePolicy, CachePolicyError, CacheScope};
use snapfire_fsr_service::{import, Contract, DataCache, DataCacheError, DeclaredService, Freshness, ImportError, Method, Service, Type};

fn catalog_policy() -> CachePolicy {
  CachePolicy::new(Duration::from_secs(30), Some(Duration::from_secs(120)), ["catalog", "stock"], CacheScope::Shared).unwrap()
}

#[derive(Clone, Default)]
pub struct Catalog;

#[service]
impl Catalog {
  #[cache(ttl = "30s", tags = ["catalog", "stock"], scope = "shared", stale = "2m")]
  pub fn get_stock(&self, product: String) -> String {
    product
  }
}

#[derive(Clone, Default)]
pub struct Basket;

#[service]
impl Basket {
  #[cache(ttl = "30s", tags = ["catalog"], scope = "subject", stale = "2m")]
  pub fn mine(&self, product: String) -> String {
    product
  }
}

fn openapi(cache: &str) -> String {
  format!(
    r##"{{
    "openapi": "3.0.3", "info": {{ "title": "Shop", "version": "1" }},
    "paths": {{
      "/stock": {{ "get": {{ "operationId": "getStock", "x-sf-cache": {cache},
        "responses": {{ "200": {{ "description": "stock", "content": {{ "application/json": {{ "schema": {{ "type": "string" }} }} }} }} }} }} }}
    }}
  }}"##
  )
}

fn method_policy(contract: &Contract, service: &str, method: &str) -> Result<CachePolicy, CachePolicyError> {
  contract.method(service, method).and_then(|m| m.cache.as_ref()).expect("the method is cached").policy()
}

#[test]
fn every_contract_spelling_of_one_policy_reads_to_the_same_cache_policy() {
  let builder = Freshness::ttl("30s").tags(["catalog", "stock"]).shared().stale("2m");
  assert_eq!(builder.policy(), Ok(catalog_policy()));

  let imported = import(&openapi(r#"{ "ttl": "30s", "tags": ["catalog", "stock"], "scope": "shared", "stale": "2m" }"#), "shop").unwrap();
  assert_eq!(method_policy(&imported.contract, "shop", "getStock"), Ok(catalog_policy()));

  assert_eq!(method_policy(&Catalog::contract(), Catalog::NAME, "getStock"), Ok(catalog_policy()));

  #[cfg(feature = "grpc")]
  {
    let proto = r#"
syntax = "proto3";
package shop;
import "snapfire/fsr.proto";
message StockRequest { string product = 1; }
message StockLevel { string product = 1; }
service Shop {
  rpc GetStock (StockRequest) returns (StockLevel) {
    option (snapfire.fsr.cache) = { ttl: "30s", tags: ["catalog", "stock"], scope: SHARED, stale: "2m" };
  }
}
"#;
    let imported = snapfire_fsr_service::import_proto_source("shop.proto", proto, "shop").unwrap();
    assert_eq!(method_policy(&imported.contract, "shop", "getStock"), Ok(catalog_policy()));
  }
}

#[test]
fn a_policy_reads_its_durations_tags_and_scope() {
  let policy = catalog_policy();
  assert_eq!(policy.ttl(), Duration::from_secs(30));
  assert_eq!(policy.stale(), Some(Duration::from_secs(120)));
  assert_eq!(policy.tags(), ["catalog".to_owned(), "stock".to_owned()]);
  assert_eq!(policy.scope(), CacheScope::Shared);

  let plain = Freshness::ttl("5s").policy().unwrap();
  assert_eq!(plain, CachePolicy::new(Duration::from_secs(5), None, Vec::<String>::new(), CacheScope::Private).unwrap());
  assert_eq!(Freshness::ttl("1h").per_subject().policy().unwrap().scope(), CacheScope::Subject);

  assert_eq!(Freshness::ttl("soon").policy(), Err(CachePolicyError::Ttl("soon".to_owned())));
  assert_eq!(Freshness::ttl("5s").shared().stale("later").policy(), Err(CachePolicyError::Stale("later".to_owned())));
}

#[test]
fn a_stale_window_without_shared_scope_is_refused_in_every_spelling() {
  for scope in [CacheScope::Private, CacheScope::Subject] {
    assert_eq!(CachePolicy::new(Duration::from_secs(30), Some(Duration::from_secs(120)), ["catalog"], scope), Err(CachePolicyError::StaleScope));
    assert_eq!(CachePolicy::parse("30s", Some("2m"), ["catalog"], scope), Err(CachePolicyError::StaleScope));
  }

  assert_eq!(Freshness::ttl("30s").stale("2m").policy(), Err(CachePolicyError::StaleScope));
  assert_eq!(Freshness::ttl("30s").per_subject().stale("2m").policy(), Err(CachePolicyError::StaleScope));

  let Err(ImportError::Malformed { what, .. }) = import(&openapi(r#"{ "ttl": "30s", "scope": "subject", "stale": "2m" }"#), "shop") else { panic!("imported") };
  assert!(what.contains("shared"), "{what}");

  let basket = Basket::contract();
  assert_eq!(method_policy(&basket, Basket::NAME, "mine"), Err(CachePolicyError::StaleScope));
  assert!(basket.validate().unwrap_err().to_string().contains("shared"));

  let built = Contract::new().service("feed", Service::new().method("latest", Method::new(vec![], Type::Str).cached(Freshness::ttl("30s").stale("2m"))));
  let Err(DataCacheError::Policy { method, error }) = DataCache::from_contract(&built, 10) else { panic!("built") };
  assert_eq!((method.as_str(), error), ("feed.latest", CachePolicyError::StaleScope));

  #[cfg(feature = "grpc")]
  {
    let proto = r#"
syntax = "proto3";
package shop;
import "snapfire/fsr.proto";
message StockRequest { string product = 1; }
message StockLevel { string product = 1; }
service Shop {
  rpc GetStock (StockRequest) returns (StockLevel) {
    option (snapfire.fsr.cache) = { ttl: "30s", scope: SUBJECT, stale: "2m" };
  }
}
"#;
    let Err(ImportError::Malformed { what, .. }) = snapfire_fsr_service::import_proto_source("shop.proto", proto, "shop") else { panic!("imported") };
    assert!(what.contains("shared"), "{what}");
  }
}
