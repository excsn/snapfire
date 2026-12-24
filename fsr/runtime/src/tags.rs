//! The host's one tag registry: a generation per cache tag. A memo folds the
//! generations of the tags it depends on into its key, so moving one makes
//! every entry under it unreachable without an index.

use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::RwLock;
use snapfire_fsr_core::CanonicalKey;

/// `Clone` shares the registry. A tag nothing has moved is at generation 0.
#[derive(Clone, Default)]
pub struct Tags {
  generations: Arc<RwLock<HashMap<String, u64>>>,
}

impl Tags {
  pub fn new() -> Self {
    Self::default()
  }

  pub fn generation(&self, tag: &str) -> u64 {
    self.generations.read().get(tag).copied().unwrap_or(0)
  }

  /// Moves each named tag on by one generation.
  pub fn invalidate<I, S>(&self, tags: I)
  where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
  {
    let mut generations = self.generations.write();
    for tag in tags {
      *generations.entry(tag.as_ref().to_owned()).or_insert(0) += 1;
    }
  }

  /// Pushes the count of `tags`, then each tag with its current generation, in the order given.
  pub fn fold(&self, key: &mut CanonicalKey, tags: &[String]) {
    key.push_u64(tags.len() as u64);
    let generations = self.generations.read();
    for tag in tags {
      key.push_str(tag).push_u64(generations.get(tag).copied().unwrap_or(0));
    }
  }
}

impl std::fmt::Debug for Tags {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("Tags").field("moved", &self.generations.read().len()).finish()
  }
}
