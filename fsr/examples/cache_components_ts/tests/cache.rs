use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use cache_components_ts::backend::{self, Runs};
use snapfire_fsr_core::{Value, ValueMap};
use snapfire_fsr_host::{Config, Host, RenderMode};
use snapfire_fsr_runtime::SessionCell;

fn shop() -> (Host, Arc<Runs>) {
  let config = Config::load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
  let (catalog, runs) = backend::catalog(Duration::from_millis(0));
  (Host::from_config(config).unwrap().services_over(catalog).build().unwrap_or_else(|e| panic!("{e}")), runs)
}

async fn page(host: &Host, path: &str) -> String {
  host.render_to_string(path, RenderMode::Html, SessionCell::default()).await.unwrap_or_else(|e| panic!("{e}"))
}

fn restock(sku: &str) -> Value {
  let mut input = ValueMap::default();
  input.insert("sku".to_owned(), Value::str(sku));
  Value::Map(input)
}

#[tokio::test]
async fn the_shelf_report_runs_once_until_a_restock_writes_its_tag() {
  let (host, runs) = shop();
  let first = page(&host, "/").await;
  assert!(first.contains("<strong class=\"count\">1</strong>"), "{first}");
  page(&host, "/").await;
  assert_eq!(runs.shelf(), 1, "the second load was answered by the function memo");
  host.call_action("$root.restock", SessionCell::default(), restock("tea")).await.unwrap_or_else(|e| panic!("{e}"));
  let after = page(&host, "/").await;
  assert_eq!(runs.shelf(), 2, "restock writes catalog, so shelfReport ran again");
  assert!(after.contains("<strong class=\"count\">2</strong>"), "{after}");
  assert!(after.contains("<td class=\"stock\">4</td>"), "the new run sees the new stock: {after}");
}

#[tokio::test]
async fn the_shelf_report_runs_again_once_its_ttl_has_passed() {
  let (host, runs) = shop();
  page(&host, "/").await;
  page(&host, "/").await;
  assert_eq!(runs.shelf(), 1);
  tokio::time::sleep(Duration::from_millis(5300)).await;
  page(&host, "/").await;
  assert_eq!(runs.shelf(), 2, "five seconds is the policy's ttl");
}

#[tokio::test]
async fn the_search_page_runs_once_per_value_of_q() {
  let (host, runs) = shop();
  for path in ["/search?q=tea", "/search?q=tea", "/search?q=jam", "/search?q=tea", "/search?q=jam&page=2"] {
    page(&host, path).await;
  }
  assert_eq!(runs.search(), 2, "tea and jam, each once; a key the loader does not read changes nothing");
  let jam = page(&host, "/search?q=jam").await;
  assert!(jam.contains("Damson jam") && !jam.contains("Assam tea"), "{jam}");
}

#[tokio::test]
async fn the_cached_page_keeps_its_data_across_a_restock_while_its_loader_answer_lives() {
  let (host, runs) = shop();
  page(&host, "/featured").await;
  host.call_action("$root.restock", SessionCell::default(), restock("tea")).await.unwrap_or_else(|e| panic!("{e}"));
  let after = page(&host, "/featured").await;
  assert_eq!(runs.featured(), 1, "featuredPick names no tag, so the restock leaves its answer");
  assert!(after.contains("<strong class=\"count\">1</strong>"), "{after}");
}
