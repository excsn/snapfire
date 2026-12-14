//! Every pattern on `regress`. It backtracks without a step budget, so the bounds are a pattern
//! length, a subject length and a refusal of nested unbounded quantifiers.

use std::ops::Range;

use std::sync::Arc;

use crate::{Collect, Found, SPLIT_PAIR, byte_offsets, utf16_index};

#[derive(Debug)]
pub struct Regress {
  re: regress::Regex,
  unicode: bool,
}

impl Regress {
  pub fn new(pattern: &str, flags: &str) -> Result<Self, String> {
    let sets = flags.contains('v');
    bounded_repetition(pattern, sets)?;
    let re = regress::Regex::with_flags(pattern, flags).map_err(|e| format!("a pattern JavaScript would not compile: {e}"))?;
    Ok(Regress { re, unicode: flags.contains('u') || sets })
  }

  /// Without `u` or `v` JavaScript matches UTF-16 code units, which differs from matching characters only when the subject holds one past U+FFFF.
  fn needs_units(&self, subject: &str) -> bool {
    !self.unicode && subject.chars().any(|c| c > '\u{FFFF}')
  }

  pub fn matches(&self, subject: &str, from: usize, limit: usize, sticky: bool) -> Result<Vec<Found>, String> {
    let offsets = byte_offsets(subject);
    let Some(&Some(start)) = offsets.get(from) else { return Ok(Vec::new()) };
    let mut expected = from;
    let mut out: Option<Collect> = None;
    let mut take = |range16: Range<usize>, m: &regress::Match, map: &dyn Fn(Range<usize>) -> Result<Range<usize>, String>| -> Result<bool, String> {
      if sticky && range16.start != expected {
        return Ok(false);
      }
      expected = if range16.is_empty() { range16.end + 1 } else { range16.end };
      let out = out.get_or_insert_with(|| Collect::new(1 + m.captures.len(), m.named_groups().map(|(name, _)| Arc::from(name)).collect::<Vec<Arc<str>>>().into()));
      found(out, m, map)?;
      Ok(out.len() < limit)
    };
    if !self.needs_units(subject) {
      for m in self.re.find_from(subject, start) {
        let range = m.range();
        let range16 = utf16_index(subject, range.start)..utf16_index(subject, range.end);
        if !take(range16, &m, &|r| Ok(r))? {
          break;
        }
      }
    } else {
      let units: Vec<u16> = subject.encode_utf16().collect();
      let byte = |at: usize| offsets[at].ok_or_else(|| SPLIT_PAIR.to_owned());
      for m in self.re.find_from_ucs2(&units, from) {
        if !take(m.range(), &m, &|r| Ok(byte(r.start)?..byte(r.end)?))? {
          break;
        }
      }
    }
    Ok(out.map_or_else(Vec::new, Collect::finish))
  }
}

fn found(out: &mut Collect, m: &regress::Match, map: &dyn Fn(Range<usize>) -> Result<Range<usize>, String>) -> Result<(), String> {
  for g in std::iter::once(Some(m.range())).chain(m.captures.iter().cloned()) {
    out.group(g.map(map).transpose()?);
  }
  for (_, r) in m.named_groups() {
    out.named(r.map(map).transpose()?);
  }
  Ok(())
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

#[cfg(test)]
mod tests {
  #[test]
  fn a_nested_unbounded_quantifier_is_refused_at_compile_time() {
    for pattern in ["(a+)+$", "(a*)*b", r"(?:\s*\w+)*$", "(a|b+)+c", "((a+))+"] {
      let err = crate::compiled(pattern, "").unwrap_err();
      assert!(err.contains("a nested quantifier"), "{pattern}: {err}");
    }
    for pattern in [r"(\d+,)*\d+", r"(\d{2})+", "(ab)+", r"(?:\s*,\s*\w)+", "(a?)+", r"[(+]+"] {
      assert!(crate::compiled(pattern, "").is_ok(), "{pattern} has a fixed atom in every repetition");
    }
  }
}
