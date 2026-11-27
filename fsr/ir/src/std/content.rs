//! `content`: the collections the sites mounted in a host publish. `Body`
//! reach, since the browser holds no mount table.

use std::collections::BTreeMap;

use crate::ext::{text, Extensions, Reach};
use crate::interp::Fail;
use snapfire_fsr_core::Value;

pub fn register(extensions: &mut Extensions) {
  let held = BTreeMap::new();
  extensions.register("content.collection", Reach::Body, move |_, args| collection(&held, args));
}

/// `content.collection(name)`: the entries of the collection a mounted site
/// publishes as `<site>:<collection>`, out of `held`. A host registers this
/// over what its mounts publish. The standard one holds none.
pub fn collection(held: &BTreeMap<String, Value>, args: &[Value]) -> Result<Value, Fail> {
  let name = text("content.collection", args, 0)?;
  if let Some(entries) = held.get(name) {
    return Ok(entries.clone());
  }
  let there = match held.is_empty() {
    true => "no site mounted here publishes a collection".to_owned(),
    false => format!("this host holds {}", held.keys().map(String::as_str).collect::<Vec<_>>().join(", ")),
  };
  Err(Fail::internal(format!("content.collection({name:?}): no mounted site publishes it; {there}")))
}
