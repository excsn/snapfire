//! What a page carries of the application's messages: the keys every page carries with those each segment of its plan adds. A navigation carries the next page's messages when the page it comes from lacked one of them.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use snapfire_fsr_core::PlanNode;
use snapfire_fsr_core::ext::Catalogs;

/// The keys the application's browser code names, by where it names them.
pub(crate) struct PageMessages {
  /// The keys named by a file every page loads.
  every: BTreeSet<String>,
  /// The keys named by the files a segment's module reaches, by module.
  segments: HashMap<String, BTreeSet<String>>,
  /// The keys of each set of segments asked for, by the modules that add any.
  keys: parking_lot::RwLock<HashMap<String, Arc<BTreeSet<String>>>>,
  /// What a document carries for a set of segments in a locale, none when it carries nothing.
  json: parking_lot::RwLock<HashMap<(String, String), Option<Arc<str>>>>,
}

impl PageMessages {
  pub(crate) fn new(every: BTreeSet<String>, segments: HashMap<String, BTreeSet<String>>) -> Self {
    Self { every, segments, keys: Default::default(), json: Default::default() }
  }

  /// The modules of `plan` that add a key, its fallbacks and error boundaries included, in plan order and joined by a line break.
  fn adding(&self, plan: &PlanNode) -> String {
    fn walk<'p>(segments: &HashMap<String, BTreeSet<String>>, plan: &'p PlanNode, out: &mut Vec<String>) {
      let own = std::iter::once(&plan.module).chain(plan.fallback.iter()).chain(plan.error.iter()).chain(plan.error_kinds.iter().map(|(_, module)| module));
      for module in own {
        let module = module.to_string();
        if segments.contains_key(&module) && !out.contains(&module) {
          out.push(module);
        }
      }
      for (_, child) in &plan.children {
        walk(segments, child, out);
      }
    }
    let mut out = Vec::new();
    walk(&self.segments, plan, &mut out);
    out.join("\n")
  }

  fn keys_of(&self, adding: &str) -> Arc<BTreeSet<String>> {
    if let Some(held) = self.keys.read().get(adding) {
      return held.clone();
    }
    let mut keys = self.every.clone();
    for module in adding.lines() {
      keys.extend(self.segments.get(module).into_iter().flatten().cloned());
    }
    let keys = Arc::new(keys);
    self.keys.write().insert(adding.to_owned(), keys.clone());
    keys
  }

  /// What a document of `plan` in `tag` carries, as JSON. None when its browser code names no message.
  pub(crate) fn json(&self, catalogs: &Catalogs, plan: &PlanNode, tag: &str) -> Option<Arc<str>> {
    let key = (self.adding(plan), snapfire_fsr_core::ext::tag_key(tag));
    if let Some(held) = self.json.read().get(&key) {
      return held.clone();
    }
    let json = catalogs.cut(tag, &self.keys_of(&key.0)).map(|json| Arc::from(json.as_str()));
    self.json.write().insert(key, json.clone());
    json
  }

  /// Whether a browser that was sent the messages of `from` holds every message `plan` carries.
  pub(crate) fn holds(&self, from: &PlanNode, plan: &PlanNode) -> bool {
    let (held, wanted) = (self.adding(from), self.adding(plan));
    held == wanted || self.keys_of(&wanted).is_subset(&self.keys_of(&held))
  }
}
