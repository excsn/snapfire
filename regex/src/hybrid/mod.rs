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

use std::sync::Arc;

use crate::{Collect, Found, SPLIT_PAIR, byte_offsets};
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
  names: Arc<[Arc<str>]>,
  /// The groups each of `names` may be, in order; a match's is the first that took part.
  name_groups: Vec<Vec<u32>>,
  /// The names of `linear`'s groups.
  linear_names: Arc<[Arc<str>]>,
  /// The group each of `linear_names` is.
  linear_name_groups: Vec<usize>,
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
    let (names, name_groups): (Vec<Arc<str>>, _) = parsed.names.into_iter().map(|(n, g)| (Arc::from(n), g)).unzip();
    let (linear_names, linear_name_groups): (Vec<Arc<str>>, _) = linear.iter().flat_map(|re| re.capture_names().enumerate().filter_map(|(g, name)| name.map(|name| (Arc::from(name), g)))).unzip();
    Ok(Hybrid { linear, lines, tier, unicode: parsed.flags.unicode, groups: parsed.groups, names: names.into(), name_groups, linear_names: linear_names.into(), linear_name_groups })
  }

  /// Without `u` or `v` JavaScript matches UTF-16 code units, which differs from matching characters only when the subject holds one past U+FFFF.
  fn needs_units(&self, subject: &str) -> bool {
    !self.unicode && !subject.is_ascii() && subject.bytes().any(|b| b >= 0xF0)
  }

  pub fn matches(&self, subject: &str, from: usize, limit: usize, sticky: bool) -> Result<Vec<Found>, String> {
    let lines_agree = !self.lines || !subject.contains(['\r', '\u{2028}', '\u{2029}']);
    let wide = self.needs_units(subject);
    let (mut out, from) = match (&self.linear, wide, lines_agree) {
      (Some(linear), false, true) => match self.on_linear(linear, subject, from, limit, sticky)? {
        (found, None) => return Ok(found),
        (found, Some(resume)) => (found, resume),
      },
      _ => (Vec::new(), from),
    };
    out.extend(self.on_tiers(subject, wide, from, limit - out.len(), sticky)?);
    Ok(out)
  }

  /// Up to `limit` matches from the UTF-16 index `from` on the hybrid's own tiers.
  fn on_tiers(&self, subject: &str, wide: bool, from: usize, limit: usize, sticky: bool) -> Result<Vec<Found>, String> {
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
    let mut out = Collect::new(self.groups as usize, self.names.clone());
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
      self.found(&mut out, &caps, units)?;
      at = if start == end { end + 1 } else { end };
    }
    Ok(out.finish())
  }

  fn found(&self, out: &mut Collect, caps: &[usize], units: &Units) -> Result<(), String> {
    for g in 0..self.groups as usize {
      out.group(match (caps.get(g * 2), caps.get(g * 2 + 1)) {
        (Some(&a), Some(&b)) if a != NONE => Some(units.byte(a)?..units.byte(b)?),
        _ => None,
      });
    }
    for gs in &self.name_groups {
      let range = gs.iter().find_map(|&g| out.current()[g as usize].clone());
      out.named(range);
    }
    Ok(())
  }

  /// Up to `limit` matches on the `regex` crate, with the UTF-16 index to go on from when the walk
  /// is handed to the hybrid's own tiers. A search for the next match can scan to the end of the
  /// subject each time, as `.*[^A-Z]|[A-Z]` over a run of capitals does, which makes a walk over
  /// every match quadratic; once the walk has taken far longer than its progress through the
  /// subject, the PikeVM takes the rest, which stops rescanning. Both answer the same matches.
  fn on_linear(&self, linear: &regex::Regex, subject: &str, from: usize, limit: usize, sticky: bool) -> Result<(Vec<Found>, Option<usize>), String> {
    let mut cursor = Utf16Cursor::new(subject);
    let Some(start) = cursor.byte(from) else { return Ok((Vec::new(), None)) };
    let mut expected = from;
    let mut out = Collect::new(linear.captures_len(), self.linear_names.clone());
    let mut at = start;
    let began = std::time::Instant::now();
    let mut locations = linear.capture_locations();
    while at <= subject.len() && out.len() < limit {
      if out.len() % HANDOFF_EVERY == HANDOFF_EVERY - 1 && began.elapsed().as_nanos() as usize > HANDOFF_SCALE * (HANDOFF_NS_PER_BYTE * (at - start) + HANDOFF_NS_PER_MATCH * out.len() + HANDOFF_SLACK_NS) {
        #[cfg(test)]
        HANDOFFS.with(|n| n.set(n.get() + 1));
        return Ok((out.finish(), Some(cursor.utf16(at))));
      }
      let Some(whole) = linear.captures_read_at(&mut locations, subject, at).map(|m| m.range()) else { break };
      if sticky {
        let range16 = cursor.utf16(whole.start)..cursor.utf16(whole.end);
        if range16.start != expected {
          break;
        }
        expected = if range16.is_empty() { range16.end + 1 } else { range16.end };
      }
      for g in 0..locations.len() {
        out.group(locations.get(g).map(|(a, b)| a..b));
      }
      for &g in &self.linear_name_groups {
        out.named(locations.get(g).map(|(a, b)| a..b));
      }
      at = match whole.is_empty() {
        true => subject[whole.end..].chars().next().map_or(subject.len() + 1, |c| whole.end + c.len_utf8()),
        false => whole.end,
      };
    }
    Ok((out.finish(), None))
  }
}

/// How many matches the `regex` crate walk takes between looks at the clock.
const HANDOFF_EVERY: usize = 16;
/// The walk goes to the PikeVM once it has taken longer than this per byte it has covered plus
/// [`HANDOFF_NS_PER_MATCH`] per match it has found plus [`HANDOFF_SLACK_NS`], all far above what a
/// search that does not rescan costs.
const HANDOFF_NS_PER_BYTE: usize = 20;
const HANDOFF_NS_PER_MATCH: usize = 2_000;
const HANDOFF_SLACK_NS: usize = 4_000_000;
/// A debug build runs the `regex` crate about twenty times slower.
const HANDOFF_SCALE: usize = if cfg!(debug_assertions) { 20 } else { 1 };

/// Byte offsets and UTF-16 indices into one subject, read in increasing order, so a walk over
/// every match converts positions in one pass over the subject.
struct Utf16Cursor<'s> {
  subject: &'s str,
  byte: usize,
  unit: usize,
}

impl<'s> Utf16Cursor<'s> {
  fn new(subject: &'s str) -> Self {
    Utf16Cursor { subject, byte: 0, unit: 0 }
  }

  /// The UTF-16 index of a byte offset; one at or after the last asked for costs only the bytes between.
  fn utf16(&mut self, byte: usize) -> usize {
    if byte < self.byte {
      self.byte = 0;
      self.unit = 0;
    }
    self.unit += self.subject[self.byte..byte].encode_utf16().count();
    self.byte = byte;
    self.unit
  }

  /// The byte offset of the UTF-16 index `unit`, `None` past the end or between the halves of a pair.
  fn byte(&mut self, unit: usize) -> Option<usize> {
    let mut at = 0;
    let mut at16 = 0;
    for c in self.subject.chars() {
      if at16 >= unit {
        break;
      }
      at16 += c.len_utf16();
      at += c.len_utf8();
    }
    (at16 == unit).then(|| {
      self.byte = at;
      self.unit = at16;
      at
    })
  }
}

#[cfg(test)]
thread_local! {
  static HANDOFFS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests;
