//! `content`: the collections the sites mounted in a host publish. `Body`
//! reach, since the browser holds no mount table.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::ext::{text, Ambient, Extensions, Reach};
use crate::interp::Fail;
use snapfire_fsr_core::Value;

pub fn register(extensions: &mut Extensions) {
  extensions.register("content.collection", Reach::Body, collections(Ok(BTreeMap::new())));
  extensions.register("content.installable", Reach::Body, installable(Value::seq(Vec::new())));
}

/// `content.installable()` answering `apps`: each site mounted here that is an app of its own, `{ name, at, manifest, id }`. A host registers it over its mounts. The standard one holds none.
pub fn installable(apps: Value) -> impl Fn(&Ambient, &[Value]) -> Result<Value, Fail> + Clone + Send + Sync + 'static {
  let apps = Arc::new(apps);
  move |_, _| Ok((*apps).clone())
}

/// `content.collection` over `held`, the collections by `<site>:<collection>`. When `held`
/// is the reason they could not be read, every call fails with it. A host or a test
/// runner registers it in place of the standard one, which holds none.
pub fn collections(held: Result<BTreeMap<String, Value>, String>) -> impl Fn(&Ambient, &[Value]) -> Result<Value, Fail> + Clone + Send + Sync + 'static {
  let held = Arc::new(held);
  move |_, args| match held.as_ref() {
    Ok(held) => collection(held, args),
    Err(why) => Err(Fail::internal(format!("content.collection: {why}"))),
  }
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
