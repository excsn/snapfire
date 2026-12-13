//! JavaScript regular expressions. `regress` parses every pattern as ECMAScript and matches the ones `linear` cannot rewrite. `linear` rewrites the rest for the `regex` crate, whose engine runs in time linear in the subject, so a pattern such as `\s*\s*$` over a long request field answers at once instead of backtracking for minutes. Callers see `JsRegex` and `Found`, never the engines' types. `regress` backtracks without a step budget, so for what it matches the caps below are the bound: a pattern length, a subject length and a refusal of nested unbounded quantifiers.

mod linear;

use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, OnceLock};

use parking_lot::Mutex;
use snapfire_fsr_core::{Value, ValueMap};

/// The field a lowered regular expression keeps its source under.
pub const PATTERN: &str = snapfire_fsr_core::value::typed::REGEX;
/// The field it keeps its flags under.
pub const FLAGS: &str = snapfire_fsr_core::value::typed::REGEX_FLAGS;
/// The longest pattern compiled, in characters.
pub const MAX_PATTERN: usize = 1024;
/// The longest subject matched, in bytes.
pub const MAX_INPUT: usize = 1 << 20;

const CACHED: usize = 512;

/// A regular expression as a value: its source and flags.
pub fn value(pattern: &str, flags: &str) -> Value {
  let mut map = ValueMap::default();
  map.insert(PATTERN.to_owned(), Value::str(pattern));
  map.insert(FLAGS.to_owned(), Value::str(flags));
  map.insert(LAST_INDEX.to_owned(), Value::F64(0.0));
  Value::Map(map)
}

/// The field it keeps `lastIndex` under, where `exec` and `test` of a global or sticky expression start; absent is 0.
pub const LAST_INDEX: &str = "lastIndex";

/// The source and flags of a value that is a regular expression.
pub fn of(value: &Value) -> Option<(&str, &str)> {
  let Value::Map(map) = value else { return None };
  match (map.get(PATTERN), map.get(FLAGS)) {
    (Some(Value::Str(pattern)), Some(Value::Str(flags))) => Some((pattern, flags)),
    _ => None,
  }
}

/// A compiled pattern.
#[derive(Debug)]
pub struct JsRegex {
  re: regress::Regex,
  /// The same pattern for the linear engine, when it means the same there.
  linear: Option<regex::Regex>,
  /// Whether `linear` holds a line anchor, which it reads right only over a subject with no `\r`, U+2028 or U+2029.
  lines: bool,
  unicode: bool,
  sticky: bool,
}

/// One match as byte ranges into the subject: the whole match, then each group, `None` for a group that did not take part.
#[derive(Debug, Clone)]
pub struct Found {
  groups: Vec<Option<Range<usize>>>,
  names: Vec<(Box<str>, Option<Range<usize>>)>,
}

impl Found {
  pub fn whole(&self) -> Range<usize> {
    self.groups[0].clone().expect("a match has its whole")
  }

  /// The number of groups counting the whole match.
  pub fn len(&self) -> usize {
    self.groups.len()
  }

  pub fn is_empty(&self) -> bool {
    false
  }

  pub fn group(&self, index: usize) -> Option<Range<usize>> {
    self.groups.get(index).cloned().flatten()
  }

  pub fn named(&self, name: &str) -> Option<Range<usize>> {
    self.names.iter().find(|(n, _)| &**n == name).and_then(|(_, r)| r.clone())
  }

  /// Whether the pattern names any group, which decides whether `$<` in a replacement is a reference.
  pub fn has_names(&self) -> bool {
    !self.names.is_empty()
  }

  /// The whole match and each group as text, `None` for a group that did not take part.
  pub fn texts<'a, 's: 'a>(&'a self, subject: &'s str) -> impl Iterator<Item = Option<&'s str>> + 'a {
    self.groups.iter().map(move |g| g.clone().map(|r| &subject[r]))
  }
}

impl JsRegex {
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

  /// Without `u` or `v` JavaScript matches UTF-16 code units, which differs from matching characters only when the subject holds one past U+FFFF.
  fn needs_units(&self, subject: &str) -> bool {
    !self.unicode && subject.chars().any(|c| c > '\u{FFFF}')
  }

  /// Up to `limit` matches from the UTF-16 index `from`. With `y` each must start where the one before it ended, one unit on past an empty one, and the first at `from`.
  fn matches(&self, subject: &str, from: usize, limit: usize) -> Result<Vec<Found>, String> {
    within_cap(subject)?;
    let offsets = byte_offsets(subject);
    let Some(&Some(start)) = offsets.get(from) else { return Ok(Vec::new()) };
    let mut expected = from;
    let mut out = Vec::new();
    let mut take = |range16: Range<usize>, made: Result<Found, String>| -> Result<bool, String> {
      if self.sticky && range16.start != expected {
        return Ok(false);
      }
      expected = if range16.is_empty() { range16.end + 1 } else { range16.end };
      out.push(made?);
      Ok(out.len() < limit)
    };
    let lines_agree = !self.lines || !subject.contains(['\r', '\u{2028}', '\u{2029}']);
    if let (Some(linear), false, true) = (&self.linear, self.needs_units(subject), lines_agree) {
      let mut at = start;
      while at <= subject.len() {
        let Some(captures) = linear.captures_at(subject, at) else { break };
        let whole = captures.get(0).expect("a match has its whole").range();
        let range16 = utf16_index(subject, whole.start)..utf16_index(subject, whole.end);
        if !take(range16, Ok(found_linear(linear, &captures)))? {
          break;
        }
        at = match whole.is_empty() {
          true => subject[whole.end..].chars().next().map_or(subject.len() + 1, |c| whole.end + c.len_utf8()),
          false => whole.end,
        };
      }
    } else if !self.needs_units(subject) {
      for m in self.re.find_from(subject, start) {
        let range = m.range();
        let range16 = utf16_index(subject, range.start)..utf16_index(subject, range.end);
        if !take(range16, found(&m, |r| Ok(r)))? {
          break;
        }
      }
    } else {
      let units: Vec<u16> = subject.encode_utf16().collect();
      let byte = |at: usize| offsets[at].ok_or_else(|| "a match that splits a surrogate pair, which no Rust string can hold".to_owned());
      for m in self.re.find_from_ucs2(&units, from) {
        if !take(m.range(), found(&m, |r| Ok(byte(r.start)?..byte(r.end)?)))? {
          break;
        }
      }
    }
    Ok(out)
  }
}

fn within_cap(subject: &str) -> Result<(), String> {
  if subject.len() > MAX_INPUT {
    return Err(format!("a regular expression over a subject longer than {MAX_INPUT} bytes"));
  }
  Ok(())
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

fn found(m: &regress::Match, map: impl Fn(Range<usize>) -> Result<Range<usize>, String>) -> Result<Found, String> {
  let groups = std::iter::once(Some(m.range())).chain(m.captures.iter().cloned()).map(|g| g.map(&map).transpose()).collect::<Result<_, _>>()?;
  let names = m.named_groups().map(|(name, r)| Ok((name.into(), r.map(&map).transpose()?))).collect::<Result<_, String>>()?;
  Ok(Found { groups, names })
}

fn found_linear(re: &regex::Regex, captures: &regex::Captures) -> Found {
  let groups = (0..captures.len()).map(|at| captures.get(at).map(|m| m.range())).collect();
  let names = re.capture_names().enumerate().filter_map(|(at, name)| name.map(|name| (name.into(), captures.get(at).map(|m| m.range())))).collect();
  Found { groups, names }
}

fn cache() -> &'static Mutex<HashMap<(String, String), Arc<JsRegex>>> {
  static CACHE: OnceLock<Mutex<HashMap<(String, String), Arc<JsRegex>>>> = OnceLock::new();
  CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The compiled expression, built once per source and flags; the error names what is refused.
pub fn compiled(pattern: &str, flags: &str) -> Result<Arc<JsRegex>, String> {
  let key = (pattern.to_owned(), flags.to_owned());
  if let Some(found) = cache().lock().get(&key) {
    return Ok(found.clone());
  }
  if pattern.chars().count() > MAX_PATTERN {
    return Err(format!("a pattern longer than {MAX_PATTERN} characters"));
  }
  let mut unicode = false;
  let mut sets = false;
  let mut sticky = false;
  for flag in flags.chars() {
    match flag {
      'd' | 'g' | 'i' | 'm' | 's' => {}
      'u' => unicode = true,
      'v' => (unicode, sets) = (true, true),
      'y' => sticky = true,
      other => return Err(format!("the flag `{other}`")),
    }
  }
  bounded_repetition(pattern, sets)?;
  let engine_flags: String = flags.chars().filter(|f| *f != 'y').collect();
  let re = regress::Regex::with_flags(pattern, engine_flags.as_str()).map_err(|e| format!("a pattern JavaScript would not compile: {e}"))?;
  let (linear, lines) = match linear::translate_lines(pattern, &engine_flags).and_then(|(rewritten, lines)| Some((regex::Regex::new(&rewritten).ok()?, lines))) {
    Some((linear, lines)) => (Some(linear), lines),
    None => (None, false),
  };
  let compiled = Arc::new(JsRegex { re, linear, lines, unicode, sticky });
  let mut held = cache().lock();
  if held.len() >= CACHED {
    held.clear();
  }
  held.insert(key, compiled.clone());
  Ok(compiled)
}

/// How an atom repeats: `Fixed` must match once each time its alternative does, `Varying` matches a number of times the subject decides, `Empty` may match nothing.
#[derive(Clone, Copy, PartialEq)]
enum Atom {
  Fixed,
  Varying,
  Empty,
}

#[derive(Default)]
struct Group {
  start: usize,
  zero_width: bool,
  fixed: bool,
  varying: bool,
  any_fixed: bool,
  loose: bool,
}

impl Group {
  fn add(&mut self, atom: Atom) {
    match atom {
      Atom::Fixed => self.fixed = true,
      Atom::Varying => self.varying = true,
      Atom::Empty => {}
    }
  }

  fn end_alternative(&mut self) {
    self.loose |= self.varying && !self.fixed;
    self.any_fixed |= self.fixed;
    self.fixed = false;
    self.varying = false;
  }
}

/// Refuses an unbounded quantifier over a group with an alternative made only of repeating atoms, `(a+)+` or `(\s*\w+)*`, which backtracks for time exponential in the subject. A group with a fixed atom in every alternative, `(\d+,)*`, passes.
fn bounded_repetition(pattern: &str, sets: bool) -> Result<(), String> {
  let chars: Vec<char> = pattern.chars().collect();
  let mut stack = vec![Group::default()];
  let mut pending: Option<(Atom, Option<(usize, bool)>)> = None;
  let mut i = 0;
  while i < chars.len() {
    let c = chars[i];
    let quantifier = match c {
      '*' => Some((0, None, i + 1)),
      '+' => Some((1, None, i + 1)),
      '?' => Some((0, Some(1), i + 1)),
      '{' => braces(&chars, i),
      _ => None,
    };
    if let (Some((min, max, next)), Some((atom, group))) = (quantifier, pending) {
      if max.is_none() && atom != Atom::Empty {
        if let Some((start, true)) = group {
          let source: String = chars[start..next].iter().collect();
          return Err(format!("a nested quantifier, `{source}`, which can backtrack for time exponential in the subject"));
        }
      }
      let repeated = match max {
        _ if atom == Atom::Empty => Atom::Empty,
        Some(0) => Atom::Empty,
        Some(1) if min == 0 => Atom::Empty,
        Some(max) if max == min => atom,
        _ => Atom::Varying,
      };
      pending = Some((repeated, None));
      i = if chars.get(next) == Some(&'?') { next + 1 } else { next };
      continue;
    }
    if let Some((atom, _)) = pending.take() {
      stack.last_mut().expect("the pattern's own group").add(atom);
    }
    match c {
      '\\' => {
        let next = chars.get(i + 1).copied();
        i += 2;
        match next {
          Some('b' | 'B') => pending = Some((Atom::Empty, None)),
          Some('p' | 'P' | 'u') if chars.get(i) == Some(&'{') => {
            i = skip_to(&chars, i, '}');
            pending = Some((Atom::Fixed, None));
          }
          Some('k') if chars.get(i) == Some(&'<') => {
            i = skip_to(&chars, i, '>');
            pending = Some((Atom::Fixed, None));
          }
          _ => pending = Some((Atom::Fixed, None)),
        }
        continue;
      }
      '[' => {
        i = class_end(&chars, i, sets);
        pending = Some((Atom::Fixed, None));
        continue;
      }
      '(' => {
        let rest: String = chars[i + 1..chars.len().min(i + 4)].iter().collect();
        let zero_width = ["?=", "?!", "?<=", "?<!"].iter().any(|p| rest.starts_with(p));
        stack.push(Group { start: i, zero_width, ..Group::default() });
        i = match rest.as_str() {
          _ if zero_width => i + 1 + if rest.starts_with("?<") { 3 } else { 2 },
          _ if rest.starts_with("?<") => skip_to(&chars, i, '>'),
          _ if rest.starts_with('?') => skip_to(&chars, i, ':'),
          _ => i + 1,
        };
        continue;
      }
      ')' if stack.len() > 1 => {
        let mut group = stack.pop().expect("checked");
        group.end_alternative();
        let atom = if group.zero_width {
          Atom::Empty
        } else if group.loose {
          Atom::Varying
        } else if group.any_fixed {
          Atom::Fixed
        } else {
          Atom::Empty
        };
        pending = Some((atom, Some((group.start, group.loose && !group.zero_width))));
      }
      '|' => stack.last_mut().expect("the pattern's own group").end_alternative(),
      '^' | '$' => pending = Some((Atom::Empty, None)),
      _ => pending = Some((Atom::Fixed, None)),
    }
    i += 1;
  }
  Ok(())
}

/// `{min}`, `{min,}` or `{min,max}` at `at`, with the index past it; anything else is a literal brace.
fn braces(chars: &[char], at: usize) -> Option<(u32, Option<u32>, usize)> {
  let close = chars[at..].iter().position(|&c| c == '}')? + at;
  let body: String = chars[at + 1..close].iter().collect();
  let (min, max) = match body.split_once(',') {
    None => {
      let n = body.parse().ok()?;
      (n, Some(n))
    }
    Some((min, "")) => (min.parse().ok()?, None),
    Some((min, max)) => (min.parse().ok()?, Some(max.parse().ok()?)),
  };
  Some((min, max, close + 1))
}

fn skip_to(chars: &[char], from: usize, end: char) -> usize {
  chars[from..].iter().position(|&c| c == end).map_or(chars.len(), |p| from + p + 1)
}

/// The index past the class opening at `at`; under `v` a class nests.
fn class_end(chars: &[char], at: usize, sets: bool) -> usize {
  let mut depth = 0;
  let mut i = at;
  while i < chars.len() {
    match chars[i] {
      '\\' => i += 1,
      '[' if depth == 0 || sets => depth += 1,
      ']' => {
        depth -= 1;
        if depth == 0 {
          return i + 1;
        }
      }
      _ => {}
    }
    i += 1;
  }
  chars.len()
}

/// A UTF-8 byte offset into `s` as the UTF-16 index JavaScript reports.
pub fn utf16_index(s: &str, byte: usize) -> usize {
  s[..byte].encode_utf16().count()
}

/// `replace`'s replacement string for one match: `$$`, `$&`, `` $` ``, `$'`, `$1` to `$99` and `$<name>`, a group that did not take part as nothing.
pub fn expand(out: &mut String, replacement: &str, subject: &str, found: &Found) {
  let whole = found.whole();
  let text = |g: Option<Range<usize>>| g.map_or("", |r| &subject[r]);
  let bytes = replacement.as_bytes();
  let mut i = 0;
  while i < bytes.len() {
    if bytes[i] != b'$' || i + 1 >= bytes.len() {
      let ch = replacement[i..].chars().next().expect("in bounds");
      out.push(ch);
      i += ch.len_utf8();
      continue;
    }
    match bytes[i + 1] {
      b'$' => {
        out.push('$');
        i += 2;
      }
      b'&' => {
        out.push_str(&subject[whole.clone()]);
        i += 2;
      }
      b'`' => {
        out.push_str(&subject[..whole.start]);
        i += 2;
      }
      b'\'' => {
        out.push_str(&subject[whole.end..]);
        i += 2;
      }
      b'0'..=b'9' => {
        let one = (bytes[i + 1] - b'0') as usize;
        let two = bytes.get(i + 2).filter(|b| b.is_ascii_digit()).map(|b| one * 10 + (b - b'0') as usize);
        match two.filter(|n| *n >= 1 && *n < found.len()) {
          Some(n) => {
            out.push_str(text(found.group(n)));
            i += 3;
          }
          None if one >= 1 && one < found.len() => {
            out.push_str(text(found.group(one)));
            i += 2;
          }
          None => {
            out.push('$');
            i += 1;
          }
        }
      }
      b'<' if found.has_names() => match replacement[i + 2..].find('>') {
        Some(end) => {
          out.push_str(text(found.named(&replacement[i + 2..i + 2 + end])));
          i += 3 + end;
        }
        None => {
          out.push('$');
          i += 1;
        }
      },
      _ => {
        out.push('$');
        i += 1;
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn the_classes_mean_what_they_mean_in_javascript() {
    let re = compiled(r"\d+\w*", "").unwrap();
    assert!(!re.is_match("٣").unwrap(), "an Arabic-Indic digit is no `\\d`");
    assert!(re.is_match("3x").unwrap());
    assert!(!compiled("a.b", "").unwrap().is_match("a\u{2028}b").unwrap(), "`.` stops at a line terminator");
    assert!(compiled("a.b", "s").unwrap().is_match("a\nb").unwrap());
    assert!(!compiled("[]a", "").unwrap().is_match("a").unwrap(), "`[]` matches nothing");
    assert!(compiled("[[a]", "").unwrap().is_match("[").unwrap(), "`[` inside a class is itself");
  }
}

#[cfg(test)]
mod linear_tests {
  use super::*;

  #[test]
  fn a_pattern_that_backtracks_polynomially_answers_a_megabyte_at_once() {
    let spaces = format!("{}x", " ".repeat(MAX_INPUT - 1));
    let started = std::time::Instant::now();
    let found = compiled(r"\s*\s*$", "").unwrap().first(&spaces).unwrap().unwrap();
    assert_eq!(found.whole(), spaces.len()..spaces.len());
    assert!(!compiled(r"(.+?)-(.+?)$", "").unwrap().is_match(&"a".repeat(MAX_INPUT)).unwrap());
    assert!(started.elapsed() < std::time::Duration::from_secs(2), "{:?}", started.elapsed());
  }

  #[test]
  fn the_patterns_regex_matches_differently_stay_on_the_backtracker() {
    for (pattern, flags) in [(r"(a)\1", ""), ("a(?=b)", ""), ("(?<=a)b", ""), (r"\p{L}", "u"), ("(a|)*", ""), ("((a)|b)+", ""), ("é", "i"), (r"\w", "iu"), ("[a&&b]", "v")] {
      assert!(linear::translate_lines(pattern, flags).is_none(), "{pattern} /{flags}");
    }
    for (pattern, flags) in [(r"\s*\s*$", ""), (r"(\w+\s?)*$", ""), ("(?<year>\\d{4})-(?<month>\\d{2})", ""), ("[a-f]+", "i"), ("k", "iu"), ("a.b", "s"), ("x{2,3}?", "")] {
      assert!(linear::translate_lines(pattern, flags).is_some(), "{pattern} /{flags}");
    }
  }

  #[test]
  fn a_line_anchor_under_m_ends_a_line_where_javascript_does() {
    let lines = format!("x\n{}x", " ".repeat(MAX_INPUT - 3));
    let started = std::time::Instant::now();
    assert!(!compiled(r"^\s*\s*$", "m").unwrap().is_match(&lines).unwrap());
    assert!(started.elapsed() < std::time::Duration::from_secs(2), "{:?}", started.elapsed());
    let re = compiled("^b$", "m").unwrap();
    for subject in ["a\nb", "a\rb", "a\u{2028}b", "a\u{2029}b\r\nc"] {
      assert_eq!(re.first(subject).unwrap().map(|f| f.whole().start), subject.find('b'), "{subject:?}");
    }
  }

  #[test]
  fn an_empty_match_is_followed_by_one_starting_where_it_ended_as_in_javascript() {
    let all: Vec<Range<usize>> = compiled("b*", "g").unwrap().all("abc").unwrap().iter().map(Found::whole).collect();
    assert_eq!(all, [0..0, 1..2, 2..2, 3..3]);
  }

  #[test]
  fn case_folds_as_javascript_folds_with_and_without_u() {
    assert!(!compiled("s", "i").unwrap().is_match("ſ").unwrap(), "without u, ſ uppercases to ASCII and is not folded");
    assert!(compiled("s", "iu").unwrap().is_match("ſ").unwrap(), "with u, simple case folding takes ſ to s");
    assert!(compiled("[^a]", "i").unwrap().first("Ab").unwrap().unwrap().whole() == (1..2));
  }
}

#[cfg(test)]
mod linear_agrees {
  use super::*;
  use proptest::prelude::*;

  fn atom() -> impl Strategy<Value = String> {
    prop::sample::select(vec!["a", "b", "A", "k", "-", " ", "é", "ſ", ".", "[ab]", "[^a]", "[a-c]", "[A-Z]", "[^]", r"\d", r"\w", r"\s", r"\W", r"\b", r"\B", "^", "$", r"\x41", r"é", r"\-", r"\.", "{", "}", "]"]).prop_map(str::to_owned)
  }

  fn pattern() -> impl Strategy<Value = String> {
    atom().prop_recursive(3, 24, 4, |inner| {
      prop_oneof![
        prop::collection::vec(inner.clone(), 1..4).prop_map(|parts| parts.concat()),
        (inner.clone(), inner.clone()).prop_map(|(a, b)| format!("{a}|{b}")),
        inner.clone().prop_map(|a| format!("({a})")),
        inner.clone().prop_map(|a| format!("(?:{a})")),
        inner.clone().prop_map(|a| format!("(?<n>{a})")),
        (inner, prop::sample::select(vec!["*", "+", "?", "{1,2}", "{2}", "*?", "+?", "??", "{0,3}?"])).prop_map(|(a, q)| format!("(?:{a}){q}")),
      ]
    })
  }

  fn subject() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(vec!['a', 'b', 'A', 'B', 'k', 'K', '\u{212A}', '-', ' ', '\n', '\r', '\u{2028}', 'é', 'É', 'ſ', 'S', 's', '1', '_']), 0..12).prop_map(|chars| chars.into_iter().collect())
  }

  fn flags() -> impl Strategy<Value = String> {
    prop::sample::subsequence(vec!['g', 'i', 'm', 's', 'u'], 0..5).prop_map(|f| f.into_iter().collect())
  }

  fn matches(re: &JsRegex, subject: &str) -> Result<Vec<(Vec<Option<Range<usize>>>, Vec<(Box<str>, Option<Range<usize>>)>)>, String> {
    Ok(re.all(subject)?.into_iter().map(|f| (f.groups, f.names)).collect())
  }

  proptest! {
    #![proptest_config(ProptestConfig { cases: 4096, ..ProptestConfig::default() })]

    #[test]
    fn every_pattern_the_linear_engine_takes_matches_as_the_backtracker_does(pattern in pattern(), flags in flags(), subjects in prop::collection::vec(subject(), 1..4)) {
      let Ok(re) = regress::Regex::with_flags(&pattern, flags.as_str()) else { return Ok(()) };
      let Some((rewritten, _)) = linear::translate_lines(&pattern, &flags) else { return Ok(()) };
      let Ok(linear) = regex::Regex::new(&rewritten) else { return Ok(()) };
      let lines = linear::translate_lines(&pattern, &flags).is_some_and(|(_, lines)| lines);
      let unicode = flags.contains('u');
      let backtracking = JsRegex { re: re.clone(), linear: None, lines: false, unicode, sticky: false };
      let rewritten_re = JsRegex { re, linear: Some(linear), lines, unicode, sticky: false };
      for subject in subjects {
        // regress folds ſ and U+212A KELVIN SIGN to ASCII under `i` without `u`, which JavaScript does not (QuickJS: `/\w/i.test("\u017F")` and `/k/i.test("\u212A")` are false), so it is no oracle there.
        if flags.contains('i') && !unicode && subject.contains(['ſ', '\u{212A}']) {
          continue;
        }
        prop_assert_eq!(matches(&rewritten_re, &subject), matches(&backtracking, &subject), "{} /{} as {} over {:?}", pattern, flags, rewritten, subject);
      }
    }
  }
}
