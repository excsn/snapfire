use std::time::Duration;

use snapfire_fsr_runtime::CachedCall;

use super::*;

/// Whether `value` holds a function or a cell, which name a place in one run's tables and mean nothing to another request.
fn holds_handle(value: &Value) -> bool {
  match value {
    Value::Variant { tag, payload } => tag == FUNCTION_VALUE || tag == CELL_VALUE || payload.as_deref().is_some_and(holds_handle),
    Value::Map(map) => map.values().any(holds_handle),
    Value::Seq(items) => items.iter().any(holds_handle),
    _ => false,
  }
}

impl Env {
  /// The key a call of the `cached` function `id` with `values` is kept under and for how long. `None` when the request binds no memo, its keyer keeps nothing for this call or an argument holds a function or a cell.
  pub(super) fn memo_key(&self, id: &str, values: &[Value]) -> Option<(String, Duration)> {
    if !self.ctx.memo.is_bound() {
      return None;
    }
    let settled: Vec<Value> = values.iter().map(|value| self.settled(value.clone())).collect();
    if settled.iter().any(holds_handle) {
      return None;
    }
    self.ctx.memo.key(id, &settled, &self.ctx)
  }

  /// The answer kept under `key`, its server-only marks set again on this request. A stale answer is served while `f` runs again with `values` in the background and its answer replaces it; with nothing to run that, a stale answer is a miss.
  pub(super) fn memo_hit(&self, id: &str, key: &str, ttl: Duration, f: &Expr, values: &[Value]) -> Option<Value> {
    let hit = self.ctx.memo.get(key)?;
    if hit.is_stale() && !self.ctx.memo.refresh(key.to_owned(), self.memo_refresh(id, key.to_owned(), ttl, f, values.to_vec())) {
      return None;
    }
    self.ctx.taints.extend(hit.taints);
    Some(if self.heap_live { own_copy(&hit.value) } else { hit.value })
  }

  /// `f` applied to `values` again for no one in particular, its answer kept under `key`. A failure keeps the stale answer.
  fn memo_refresh(&self, id: &str, key: String, ttl: Duration, f: &Expr, values: Vec<Value>) -> futures_util::future::BoxFuture<'static, ()> {
    let interpreter = Interpreter {
      clock: self.clock.clone(),
      store_keys: self.store_keys.clone(),
      extensions: self.extensions.clone(),
      catalogs: self.catalogs.clone(),
      files: self.files.clone(),
      types: self.types.clone(),
      consts: self.consts.clone(),
      held: self.held.clone(),
      functions: self.functions.clone(),
      frameworks: self.frameworks,
      island_reads: self.island_reads.clone(),
      derives: self.derives.clone(),
      config: Arc::default(),
      locales: Arc::default(),
      closures: Closures::default(),
      module_cells: Arc::default(),
    };
    let mut ctx = self.ctx.clone();
    ctx.session = SessionCell::default();
    ctx.taints = Default::default();
    ctx.after = Default::default();
    let f = f.clone();
    let id = id.to_owned();
    Box::pin(async move {
      let mut env = interpreter.request_env(&ctx, None);
      match env.apply(&f, values).await {
        Ok(value) => {
          let stale = ctx.memo.stale(&id);
          env.memo_keep(key, ttl, stale, &value);
        }
        Err(fail) => tracing::warn!(target: "fsr::cache", function = %id, "the refresh of a stale answer failed, keeping it: {}", fail.message),
      }
    })
  }

  /// Keeps `value` under `key` for `ttl`, then stale for `stale` more, with the server-only marks it holds. An answer holding a function or a cell is not kept.
  pub(super) fn memo_keep(&self, key: String, ttl: Duration, stale: Option<Duration>, value: &Value) {
    let Ok(plain) = leaves(self.settled(value.clone())) else { return };
    if holds_handle(&plain) {
      return;
    }
    let mut held = ValueMap::default();
    held.insert("value".to_owned(), plain.clone());
    let taints = self.ctx.taints.held_in(&held);
    let call = CachedCall::new(plain, taints);
    match stale {
      Some(stale) => self.ctx.memo.put_stale(key, call, ttl, stale),
      None => self.ctx.memo.put(key, call, ttl),
    }
  }
}
