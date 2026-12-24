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

  /// The answer kept under `key`, its server-only marks set again on this request.
  pub(super) fn memo_hit(&self, key: &str) -> Option<Value> {
    let hit = self.ctx.memo.get(key)?;
    self.ctx.taints.extend(hit.taints);
    Some(if self.heap_live { own_copy(&hit.value) } else { hit.value })
  }

  /// Keeps `value` under `key` for `ttl`, with the server-only marks it holds. An answer holding a function or a cell is not kept.
  pub(super) fn memo_keep(&self, key: String, ttl: Duration, value: &Value) {
    let Ok(plain) = leaves(self.settled(value.clone())) else { return };
    if holds_handle(&plain) {
      return;
    }
    let mut held = ValueMap::default();
    held.insert("value".to_owned(), plain.clone());
    let taints = self.ctx.taints.held_in(&held);
    self.ctx.memo.put(key, CachedCall::new(plain, taints), ttl);
  }
}
