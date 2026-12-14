//! JavaScript regular expressions for a server, with the engine chosen by feature.
//!
//! * `hybrid`, the default: the `regex` crate for each pattern it runs with JavaScript's meaning, a
//!   linear-time engine for the other patterns without backreferences, and a backtracker with a
//!   step and memory budget for patterns with them. No subject makes a search run past its budget.
//! * `regress`: the `regress` crate for every pattern. It backtracks without a budget, so a pattern
//!   with a nested unbounded quantifier is refused.
//!
//! The two are exclusive. A build with neither compiles and refuses every pattern by name.

#![cfg_attr(not(any(feature = "hybrid", feature = "regress")), allow(unused_variables, dead_code))]

#[cfg(all(feature = "hybrid", feature = "regress"))]
compile_error!("snapfire_regex: turn on one engine, `hybrid` or `regress`, not both");

#[cfg(feature = "hybrid")]
mod hybrid;
#[cfg(feature = "regress")]
mod regress_engine;

use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, OnceLock};

use parking_lot::{Mutex, RwLock};

/// The longest pattern compiled, in characters.
pub const MAX_PATTERN: usize = 1024;
/// The longest subject matched, in bytes.
pub const MAX_INPUT: usize = 1 << 20;

const CACHED: usize = 512;

/// The budget of one search by the backtracker the `hybrid` engine runs patterns with
/// backreferences on. A search past it ends with an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
  /// Steps per instruction of the pattern per unit of the subject.
  pub step_factor: u64,
  /// The most steps a search takes, whatever the subject's length.
  pub step_ceiling: u64,
  /// The most bytes of backtracking frames a search holds.
  pub stack_bytes: usize,
}

impl Default for Limits {
  fn default() -> Self {
    Limits { step_factor: 64, step_ceiling: 100_000_000, stack_bytes: 64 << 20 }
  }
}

fn limits_cell() -> &'static RwLock<Limits> {
  static LIMITS: OnceLock<RwLock<Limits>> = OnceLock::new();
  LIMITS.get_or_init(|| RwLock::new(Limits::default()))
}

/// Sets the budget every later search runs under.
pub fn set_limits(limits: Limits) {
  *limits_cell().write() = limits;
}

pub fn limits() -> Limits {
  *limits_cell().read()
}

/// The engine this build runs patterns on: `hybrid`, `regress` or `none`.
pub const ENGINE: &str = if cfg!(feature = "hybrid") {
  "hybrid"
} else if cfg!(feature = "regress") {
  "regress"
} else {
  "none"
};

/// One match as byte ranges into the subject: the whole match, then each group, `None` for a group that did not take part.
#[derive(Clone)]
pub struct Found {
  walk: Arc<Walk>,
  index: usize,
}

/// Every match of one search, its groups in one list and its named groups in another.
struct Walk {
  groups: Vec<Option<Range<usize>>>,
  per: usize,
  names: Arc<[Arc<str>]>,
  named: Vec<Option<Range<usize>>>,
}

/// Gathers the matches of one search, each pushed as its groups and then its named groups.
pub(crate) struct Collect {
  walk: Walk,
}

impl Collect {
  pub(crate) fn new(per: usize, names: Arc<[Arc<str>]>) -> Self {
    Collect { walk: Walk { groups: Vec::new(), per, names, named: Vec::new() } }
  }

  pub(crate) fn group(&mut self, range: Option<Range<usize>>) {
    self.walk.groups.push(range);
  }

  pub(crate) fn named(&mut self, range: Option<Range<usize>>) {
    self.walk.named.push(range);
  }

  /// The groups of the match being pushed, once all of them are.
  #[cfg(feature = "hybrid")]
  pub(crate) fn current(&self) -> &[Option<Range<usize>>] {
    &self.walk.groups[self.walk.groups.len() - self.walk.per..]
  }

  pub(crate) fn len(&self) -> usize {
    self.walk.groups.len() / self.walk.per
  }

  pub(crate) fn finish(self) -> Vec<Found> {
    let count = self.len();
    let walk = Arc::new(self.walk);
    (0..count).map(|index| Found { walk: walk.clone(), index }).collect()
  }
}

impl Found {
  fn groups(&self) -> &[Option<Range<usize>>] {
    let per = self.walk.per;
    &self.walk.groups[self.index * per..(self.index + 1) * per]
  }

  fn names(&self) -> impl Iterator<Item = (&Arc<str>, Option<Range<usize>>)> + '_ {
    let count = self.walk.names.len();
    self.walk.names.iter().zip(self.walk.named[self.index * count..(self.index + 1) * count].iter().cloned())
  }

  pub fn whole(&self) -> Range<usize> {
    self.groups()[0].clone().expect("a match has its whole")
  }

  /// The number of groups counting the whole match.
  pub fn len(&self) -> usize {
    self.walk.per
  }

  pub fn is_empty(&self) -> bool {
    false
  }

  pub fn group(&self, index: usize) -> Option<Range<usize>> {
    self.groups().get(index).cloned().flatten()
  }

  pub fn named(&self, name: &str) -> Option<Range<usize>> {
    self.names().find(|(n, _)| &***n == name).and_then(|(_, r)| r)
  }

  /// Whether the pattern names any group, which decides whether `$<` in a replacement is a reference.
  pub fn has_names(&self) -> bool {
    !self.walk.names.is_empty()
  }

  /// The whole match and each group as text, `None` for a group that did not take part.
  pub fn texts<'a, 's: 'a>(&'a self, subject: &'s str) -> impl Iterator<Item = Option<&'s str>> + 'a {
    self.groups().iter().map(move |g| g.clone().map(|r| &subject[r]))
  }

  /// The groups and names, for comparing two engines' answers.
  #[doc(hidden)]
  pub fn parts(&self) -> (&[Option<Range<usize>>], NamedRanges) {
    (self.groups(), self.names().map(|(n, r)| (n.clone(), r)).collect())
  }
}

type NamedRanges = Vec<(Arc<str>, Option<Range<usize>>)>;

impl PartialEq for Found {
  fn eq(&self, other: &Self) -> bool {
    self.parts() == other.parts()
  }
}

impl Eq for Found {}

impl std::fmt::Debug for Found {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    let (groups, names) = self.parts();
    f.debug_struct("Found").field("groups", &groups).field("names", &names).finish()
  }
}

#[derive(Debug)]
enum Engine {
  #[cfg(feature = "hybrid")]
  Hybrid(hybrid::Hybrid),
  #[cfg(feature = "regress")]
  Regress(regress_engine::Regress),
}

/// A compiled pattern.
#[derive(Debug)]
pub struct Regex {
  engine: Engine,
  sticky: bool,
}

impl Regex {
  pub fn is_match(&self, subject: &str) -> Result<bool, String> {
    Ok(self.first(subject)?.is_some())
  }

  pub fn first(&self, subject: &str) -> Result<Option<Found>, String> {
    Ok(self.matches(subject, 0, 1)?.pop())
  }

  /// Every match left to right, as a global expression walks the subject.
  pub fn all(&self, subject: &str) -> Result<Vec<Found>, String> {
    self.matches(subject, 0, usize::MAX)
  }

  /// The first match at or after the UTF-16 index `from`, as `exec` reads one from `lastIndex`. With `y` only a match that starts at `from` counts.
  pub fn at(&self, subject: &str, from: usize) -> Result<Option<Found>, String> {
    Ok(self.matches(subject, from, 1)?.pop())
  }

  /// Up to `limit` matches from the UTF-16 index `from`. With `y` each must start where the one before it ended, one unit on past an empty one, and the first at `from`.
  fn matches(&self, subject: &str, from: usize, limit: usize) -> Result<Vec<Found>, String> {
    if subject.len() > MAX_INPUT {
      return Err(format!("a regular expression over a subject longer than {MAX_INPUT} bytes"));
    }
    match &self.engine {
      #[cfg(feature = "hybrid")]
      Engine::Hybrid(h) => h.matches(subject, from, limit, self.sticky),
      #[cfg(feature = "regress")]
      Engine::Regress(r) => r.matches(subject, from, limit, self.sticky),
      #[cfg(not(any(feature = "hybrid", feature = "regress")))]
      _ => unreachable!("a build without an engine compiles no pattern"),
    }
  }
}

fn cache() -> &'static Mutex<HashMap<(String, String), Arc<Regex>>> {
  static CACHE: OnceLock<Mutex<HashMap<(String, String), Arc<Regex>>>> = OnceLock::new();
  CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The compiled expression, built once per source and flags; the error names what is refused.
pub fn compiled(pattern: &str, flags: &str) -> Result<Arc<Regex>, String> {
  let key = (pattern.to_owned(), flags.to_owned());
  if let Some(found) = cache().lock().get(&key) {
    return Ok(found.clone());
  }
  if pattern.chars().count() > MAX_PATTERN {
    return Err(format!("a pattern longer than {MAX_PATTERN} characters"));
  }
  for flag in flags.chars() {
    if !matches!(flag, 'd' | 'g' | 'i' | 'm' | 's' | 'u' | 'v' | 'y') {
      return Err(format!("the flag `{flag}`"));
    }
  }
  let sticky = flags.contains('y');
  let engine_flags: String = flags.chars().filter(|f| *f != 'y').collect();
  let engine = build(pattern, &engine_flags)?;
  let compiled = Arc::new(Regex { engine, sticky });
  let mut held = cache().lock();
  if held.len() >= CACHED {
    held.clear();
  }
  held.insert(key, compiled.clone());
  Ok(compiled)
}

#[cfg(feature = "hybrid")]
fn build(pattern: &str, flags: &str) -> Result<Engine, String> {
  Ok(Engine::Hybrid(hybrid::Hybrid::new(pattern, flags)?))
}

#[cfg(all(feature = "regress", not(feature = "hybrid")))]
fn build(pattern: &str, flags: &str) -> Result<Engine, String> {
  Ok(Engine::Regress(regress_engine::Regress::new(pattern, flags)?))
}

#[cfg(not(any(feature = "hybrid", feature = "regress")))]
fn build(_: &str, _: &str) -> Result<Engine, String> {
  Err("a regular expression, and this build has no engine for one: turn on the `regex_hybrid` or `regex_regress` feature".into())
}

/// A UTF-8 byte offset into `s` as the UTF-16 index JavaScript reports.
pub fn utf16_index(s: &str, byte: usize) -> usize {
  s[..byte].encode_utf16().count()
}

/// The byte offset of each UTF-16 index, `None` between the halves of a surrogate pair.
fn byte_offsets(subject: &str) -> Vec<Option<usize>> {
  let mut out = Vec::with_capacity(subject.len() + 1);
  for (at, c) in subject.char_indices() {
    out.push(Some(at));
    if c.len_utf16() == 2 {
      out.push(None);
    }
  }
  out.push(Some(subject.len()));
  out
}

const SPLIT_PAIR: &str = "a match that splits a surrogate pair, which no Rust string can hold";

#[cfg(all(test, not(any(feature = "hybrid", feature = "regress"))))]
mod without_an_engine {
  #[test]
  fn every_pattern_is_refused_naming_both_features() {
    let err = crate::compiled("a", "").unwrap_err();
    assert!(err.contains("regex_hybrid") && err.contains("regex_regress"), "{err}");
    assert_eq!(crate::ENGINE, "none");
  }
}
