use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use snapfire_fsr_core::{Value, ValueMap};
use snapfire_fsr_runtime::{FailureKind, ServiceError};
use snapfire_fsr_service::{LocalTransport, Transport};

const PRODUCTS: [(&str, &str, f64); 4] = [
  ("tea", "Assam tea", 3.0),
  ("jam", "Damson jam", 5.0),
  ("oats", "Rolled oats", 8.0),
  ("honey", "Heather honey", 2.0),
];

/// How many times each method has run since the backend started.
#[derive(Default)]
pub struct Runs {
  shelf: AtomicU64,
  search: AtomicU64,
  quote: AtomicU64,
  featured: AtomicU64,
}

impl Runs {
  pub fn shelf(&self) -> u64 {
    self.shelf.load(Ordering::SeqCst)
  }

  pub fn search(&self) -> u64 {
    self.search.load(Ordering::SeqCst)
  }

  pub fn quote(&self) -> u64 {
    self.quote.load(Ordering::SeqCst)
  }

  pub fn featured(&self) -> u64 {
    self.featured.load(Ordering::SeqCst)
  }
}

struct Catalog {
  stock: Mutex<Vec<(&'static str, &'static str, f64)>>,
  runs: Arc<Runs>,
}

/// The wall clock as `HH:MM:SS` in UTC.
fn stamp() -> String {
  let seconds = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) % 86_400;
  format!("{:02}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
}

fn product(sku: &str, name: &str, stock: f64) -> Value {
  let mut map = ValueMap::default();
  map.insert("sku".to_owned(), Value::str(sku));
  map.insert("name".to_owned(), Value::str(name));
  map.insert("stock".to_owned(), Value::F64(stock));
  Value::Map(map)
}

fn ran(mut map: ValueMap, counter: &AtomicU64) -> Value {
  let run = counter.fetch_add(1, Ordering::SeqCst) + 1;
  map.insert("run".to_owned(), Value::F64(run as f64));
  map.insert("at".to_owned(), Value::str(&stamp()));
  Value::Map(map)
}

fn string(args: &ValueMap, key: &str) -> String {
  match args.get(key) {
    Some(Value::Str(text)) => text.to_string(),
    _ => String::new(),
  }
}

impl Catalog {
  fn products(&self, keep: impl Fn(&str) -> bool) -> Value {
    Value::Seq(self.stock.lock().iter().filter(|(_, name, _)| keep(name)).map(|(sku, name, stock)| product(sku, name, *stock)).collect())
  }

  fn shelf(&self) -> Value {
    let mut map = ValueMap::default();
    map.insert("products".to_owned(), self.products(|_| true));
    ran(map, &self.runs.shelf)
  }

  fn search(&self, q: &str) -> Value {
    let q = q.to_lowercase();
    let mut map = ValueMap::default();
    map.insert("q".to_owned(), Value::str(&q));
    map.insert("products".to_owned(), self.products(|name| name.to_lowercase().contains(&q)));
    ran(map, &self.runs.search)
  }

  fn quote(&self) -> Value {
    let run = self.runs.quote() + 1;
    let mut map = ValueMap::default();
    map.insert("pence".to_owned(), Value::F64((350 + run * 5) as f64));
    ran(map, &self.runs.quote)
  }

  fn featured(&self) -> Value {
    let stock = self.stock.lock();
    let (sku, name, count) = stock[self.runs.featured() as usize % stock.len()];
    let mut map = ValueMap::default();
    map.insert("product".to_owned(), product(sku, name, count));
    drop(stock);
    ran(map, &self.runs.featured)
  }

  fn restock(&self, sku: &str) -> Result<Value, ServiceError> {
    let mut stock = self.stock.lock();
    let Some(row) = stock.iter_mut().find(|(at, _, _)| *at == sku) else {
      return Err(ServiceError::new(FailureKind::NotFound, "catalog", "restock", format!("there is no product `{sku}`")));
    };
    row.2 += 1.0;
    Ok(product(row.0, row.1, row.2))
  }
}

/// The catalog in process. `quote` takes `pause` to answer, so a quote served from the stale window comes back at once and a fresh one does not.
pub fn catalog(pause: Duration) -> (Arc<dyn Transport>, Arc<Runs>) {
  let runs = Arc::new(Runs::default());
  let catalog = Arc::new(Catalog { stock: Mutex::new(PRODUCTS.to_vec()), runs: runs.clone() });
  let (shelf, search, quote, featured, restock) = (catalog.clone(), catalog.clone(), catalog.clone(), catalog.clone(), catalog);
  let transport = LocalTransport::new()
    .method("catalog.listShelf", move |_| {
      let value = shelf.shelf();
      async move { Ok(value) }
    })
    .method("catalog.search", move |call| {
      let value = search.search(&string(&call.args, "q"));
      async move { Ok(value) }
    })
    .method("catalog.quote", move |_| {
      let quote = quote.clone();
      async move {
        tokio::time::sleep(pause).await;
        Ok(quote.quote())
      }
    })
    .method("catalog.featured", move |_| {
      let value = featured.featured();
      async move { Ok(value) }
    })
    .method("catalog.restock", move |call| {
      let value = restock.restock(&string(&call.args, "sku"));
      async move { value }
    });
  (Arc::new(transport), runs)
}
