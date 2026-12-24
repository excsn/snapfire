//! A cache policy as every cache reads it: lifetimes as durations, the tags a
//! write drops it under and who may share an answer.

use std::time::Duration;

/// Who a cached answer may be served to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CacheScope {
  /// An identified call neither reads nor writes the cache.
  #[default]
  Private,
  /// Every call reads one entry, identified or not.
  Shared,
  /// One entry per identity subject.
  Subject,
}

impl CacheScope {
  pub fn as_str(&self) -> &'static str {
    match self {
      Self::Private => "private",
      Self::Shared => "shared",
      Self::Subject => "subject",
    }
  }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum CachePolicyError {
  #[error("ttl `{0}` is not a duration")]
  Ttl(String),
  #[error("stale `{0}` is not a duration")]
  Stale(String),
  #[error("stale needs scope = \"shared\", since a background refresh carries no identity")]
  StaleScope,
}

/// A `stale` window is only held under `Shared` scope, since the refresh
/// behind it runs without the caller's identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachePolicy {
  ttl: Duration,
  stale: Option<Duration>,
  tags: Vec<String>,
  scope: CacheScope,
}

impl CachePolicy {
  pub fn new<I, S>(ttl: Duration, stale: Option<Duration>, tags: I, scope: CacheScope) -> Result<Self, CachePolicyError>
  where
    I: IntoIterator<Item = S>,
    S: Into<String>,
  {
    if stale.is_some() && scope != CacheScope::Shared {
      return Err(CachePolicyError::StaleScope);
    }
    Ok(Self { ttl, stale, tags: tags.into_iter().map(Into::into).collect(), scope })
  }

  /// `ttl` and `stale` in the duration spelling of `snapfire_fsr_core::parse_duration`.
  pub fn parse<I, S>(ttl: &str, stale: Option<&str>, tags: I, scope: CacheScope) -> Result<Self, CachePolicyError>
  where
    I: IntoIterator<Item = S>,
    S: Into<String>,
  {
    let parsed_ttl = snapfire_fsr_core::parse_duration(ttl).ok_or_else(|| CachePolicyError::Ttl(ttl.to_owned()))?;
    let parsed_stale = match stale {
      Some(text) => Some(snapfire_fsr_core::parse_duration(text).ok_or_else(|| CachePolicyError::Stale(text.to_owned()))?),
      None => None,
    };
    Self::new(parsed_ttl, parsed_stale, tags, scope)
  }

  pub fn ttl(&self) -> Duration {
    self.ttl
  }

  /// The window after `ttl` in which the last answer is served while a refresh runs.
  pub fn stale(&self) -> Option<Duration> {
    self.stale
  }

  pub fn tags(&self) -> &[String] {
    &self.tags
  }

  pub fn scope(&self) -> CacheScope {
    self.scope
  }
}

/// The policy of every subtree whose page or layout the application marked `cached(Component, policy)`, by plan `cache_key`, with the tags registry whose generations their memo keys fold.
#[derive(Clone, Default)]
pub struct RenderPolicies {
  by_key: std::collections::HashMap<String, CachePolicy>,
  tags: crate::Tags,
}

impl RenderPolicies {
  pub fn new(by_key: std::collections::HashMap<String, CachePolicy>, tags: crate::Tags) -> Self {
    Self { by_key, tags }
  }

  /// The policy of the subtree under the plan `cache_key`; `None` keeps it as the render memo keeps any subtree.
  pub fn get(&self, cache_key: &str) -> Option<&CachePolicy> {
    self.by_key.get(cache_key)
  }

  pub fn is_empty(&self) -> bool {
    self.by_key.is_empty()
  }

  pub fn tags(&self) -> &crate::Tags {
    &self.tags
  }
}

impl std::fmt::Debug for RenderPolicies {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("RenderPolicies").field("by_key", &self.by_key).finish()
  }
}
