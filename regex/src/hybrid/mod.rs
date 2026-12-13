//! The hybrid engine. A pattern the `regex` crate runs with JavaScript's meaning goes there. Any
//! other pattern without backreferences runs in time linear in the subject on a lazy DFA and a
//! PikeVM. A pattern with backreferences runs on a backtracker under the step and memory budget
//! `crate::limits` sets.

mod bt;
mod compile;
mod dfa;
mod fold;
mod linear;
mod meta;
mod parse;
mod pike;
mod set;

use std::ops::Range;

use crate::{Found, SPLIT_PAIR, byte_offsets, utf16_index};
use bt::{Aborted, Backtracker, NONE};
use compile::Unit;
use meta::Meta;

#[derive(Debug)]
pub struct Hybrid {
  /// The same pattern for the `regex` crate, when it means the same there.
  linear: Option<regex::Regex>,
  /// Whether `linear` holds a line anchor, which it reads right only over a subject with no `\r`, U+2028 or U+2029.
  lines: bool,
  tier: Tier,
  unicode: bool,
  groups: u32,
  names: Vec<(Box<str>, Vec<u32>)>,
}

enum Tier {
  Linear(Meta),
  Bounded(Backtracker),
}

impl std::fmt::Debug for Tier {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.write_str(match self {
      Tier::Linear(_) => "Linear",
      Tier::Bounded(_) => "Bounded",
    })
  }
}

/// A subject as the units a search walks.
enum Units<'a> {
  /// An ASCII subject: one byte per unit, and each byte offset is its UTF-16 index.
  Bytes(&'a [u8]),
  /// Code points, with each one's byte offset and UTF-16 index, then the subject's end.
  Chars(Vec<char>, Vec<usize>, Vec<usize>),
  /// UTF-16 code units, for a pattern without `u` or `v` over a subject past U+FFFF.
  Wide(Vec<u16>, Vec<Option<usize>>),
}

impl Units<'_> {
  fn len(&self) -> usize {
    match self {
      Units::Bytes(b) => b.len(),
      Units::Chars(c, _, _) => c.len(),
      Units::Wide(w, _) => w.len(),
    }
  }

  fn utf16(&self, pos: usize) -> usize {
    match self {
      Units::Bytes(_) | Units::Wide(..) => pos,
      Units::Chars(_, _, u16s) => u16s[pos],
    }
  }

  fn byte(&self, pos: usize) -> Result<usize, String> {
    match self {
      Units::Bytes(_) => Ok(pos),
      Units::Chars(_, bytes, _) => Ok(bytes[pos]),
      Units::Wide(_, offsets) => offsets[pos].ok_or_else(|| SPLIT_PAIR.to_owned()),
    }
  }

  /// The unit at the UTF-16 index `from`, or the first after it.
  fn unit_at(&self, from: usize) -> usize {
    match self {
      Units::Bytes(_) | Units::Wide(..) => from,
      Units::Chars(_, _, u16s) => u16s.partition_point(|&u| u < from),
    }
  }
}

impl Hybrid {
  pub fn new(pattern: &str, flags: &str) -> Result<Self, String> {
    let parsed = parse::parse(pattern, flags).map_err(|why| format!("a pattern JavaScript would not compile: {why}"))?;
    let (linear, lines) = match linear::translate_lines(pattern, flags).and_then(|(rewritten, lines)| Some((regex::Regex::new(&rewritten).ok()?, lines))) {
      Some((linear, lines)) => (Some(linear), lines),
      None => (None, false),
    };
    let prog = compile::compile(&parsed)?;
    let tier = if prog.has_backrefs() {
      Tier::Bounded(Backtracker::new(compile::compile_with(&parsed, true)?))
    } else {
      Tier::Linear(Meta::new(prog, compile::compile_reverse(&parsed)?).expect("a pattern without backreferences"))
    };
    let names = parsed.names.into_iter().map(|(n, g)| (n.into_boxed_str(), g)).collect();
    Ok(Hybrid { linear, lines, tier, unicode: parsed.flags.unicode, groups: parsed.groups, names })
  }

  /// Without `u` or `v` JavaScript matches UTF-16 code units, which differs from matching characters only when the subject holds one past U+FFFF.
  fn needs_units(&self, subject: &str) -> bool {
    !self.unicode && subject.chars().any(|c| c > '\u{FFFF}')
  }

  pub fn matches(&self, subject: &str, from: usize, limit: usize, sticky: bool) -> Result<Vec<Found>, String> {
    let lines_agree = !self.lines || !subject.contains(['\r', '\u{2028}', '\u{2029}']);
    let wide = self.needs_units(subject);
    if let (Some(linear), false, true) = (&self.linear, wide, lines_agree) {
      return self.on_linear(linear, subject, from, limit, sticky);
    }
    let units = if wide {
      Units::Wide(subject.encode_utf16().collect(), byte_offsets(subject))
    } else if subject.is_ascii() {
      Units::Bytes(subject.as_bytes())
    } else {
      let mut chars = Vec::new();
      let mut bytes = Vec::new();
      let mut u16s = Vec::new();
      let mut at16 = 0;
      for (at, c) in subject.char_indices() {
        chars.push(c);
        bytes.push(at);
        u16s.push(at16);
        at16 += c.len_utf16();
      }
      bytes.push(subject.len());
      u16s.push(at16);
      Units::Chars(chars, bytes, u16s)
    };
    if from > units.utf16(units.len()) {
      return Ok(Vec::new());
    }
    match &units {
      Units::Bytes(b) => self.on_units(b, Some(b), &units, from, limit, sticky),
      Units::Chars(c, _, _) => self.on_units(c, None, &units, from, limit, sticky),
      Units::Wide(w, _) => self.on_units(w, None, &units, from, limit, sticky),
    }
  }

  fn on_units<U: Unit>(&self, s: &[U], bytes: Option<&[u8]>, units: &Units, from: usize, limit: usize, sticky: bool) -> Result<Vec<Found>, String> {
    let mut out = Vec::new();
    let mut at = units.unit_at(from);
    let mut exec: Box<dyn FnMut(usize) -> Result<Option<Vec<usize>>, String> + '_> = match &self.tier {
      Tier::Linear(meta) => {
        let mut run = meta.on(s, bytes);
        Box::new(move |at| Ok(run.exec(at, sticky)))
      }
      Tier::Bounded(bt) => {
        let mut search = bt.on(s, bytes, crate::limits());
        Box::new(move |at| {
          search.exec(at, sticky).map_err(|why| match why {
            Aborted::Steps => "a regular expression that ran past its step budget".to_owned(),
            Aborted::Stack => "a regular expression that ran past its backtracking memory budget".to_owned(),
          })
        })
      }
    };
    while at <= s.len() && out.len() < limit {
      let Some(caps) = exec(at)? else { break };
      let (start, end) = (caps[0], caps[1]);
      if sticky && start != at {
        break;
      }
      out.push(self.found(&caps, units)?);
      at = if start == end { end + 1 } else { end };
    }
    Ok(out)
  }

  fn found(&self, caps: &[usize], units: &Units) -> Result<Found, String> {
    let range = |g: usize| -> Result<Option<Range<usize>>, String> {
      match (caps.get(g * 2), caps.get(g * 2 + 1)) {
        (Some(&a), Some(&b)) if a != NONE => Ok(Some(units.byte(a)?..units.byte(b)?)),
        _ => Ok(None),
      }
    };
    let groups = (0..self.groups as usize).map(range).collect::<Result<Vec<_>, _>>()?;
    let names = self.names.iter().map(|(name, gs)| (name.clone(), gs.iter().find_map(|&g| groups[g as usize].clone()))).collect();
    Ok(Found { groups, names })
  }

  fn on_linear(&self, linear: &regex::Regex, subject: &str, from: usize, limit: usize, sticky: bool) -> Result<Vec<Found>, String> {
    let offsets = byte_offsets(subject);
    let Some(&Some(start)) = offsets.get(from) else { return Ok(Vec::new()) };
    let mut expected = from;
    let mut out = Vec::new();
    let mut at = start;
    while at <= subject.len() && out.len() < limit {
      let Some(captures) = linear.captures_at(subject, at) else { break };
      let whole = captures.get(0).expect("a match has its whole").range();
      let range16 = utf16_index(subject, whole.start)..utf16_index(subject, whole.end);
      if sticky && range16.start != expected {
        break;
      }
      expected = if range16.is_empty() { range16.end + 1 } else { range16.end };
      let groups = (0..captures.len()).map(|g| captures.get(g).map(|m| m.range())).collect();
      let names = linear.capture_names().enumerate().filter_map(|(g, name)| name.map(|name| (name.into(), captures.get(g).map(|m| m.range())))).collect();
      out.push(Found { groups, names });
      at = match whole.is_empty() {
        true => subject[whole.end..].chars().next().map_or(subject.len() + 1, |c| whole.end + c.len_utf8()),
        false => whole.end,
      };
    }
    Ok(out)
  }
}

#[cfg(test)]
mod tests;
