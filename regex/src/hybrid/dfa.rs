//! A lazily built DFA over the bytes of an ASCII subject, kept with the pattern between searches.
//!
//! A state is the ordered list of instructions threads stand at after consuming a character, plus
//! whether the search still starts new threads and what kind of character lies on the side already
//! read. The closure runs when the next character is known, so `^`, `$`, `\b` and `\B` are decided
//! from the characters on both sides. Transitions live in one table indexed by state and byte class.
//!
//! Forward, leftmost-first: a match cuts every thread of lower priority, as in the PikeVM, and the
//! scan stops once no thread is left. Reverse, run from a known end: every match position is kept and
//! the leftmost one is the start.

use std::collections::HashMap;

use super::compile::{Assertion, Inst, Prog, accepts, is_line_terminator, is_word};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Side {
  Edge,
  Word,
  Line,
  Other,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct State {
  kernel: Box<[u32]>,
  restart: bool,
  side: Side,
}

const UNKNOWN: u32 = u32::MAX;
const DEAD: u32 = 0;
const MAX_STATES: usize = 10_000;

#[derive(Debug)]
pub struct GaveUp;

#[derive(Clone)]
pub struct Dfa {
  prog: Prog,
  reverse: bool,
  classes: [u8; 128],
  sides: Vec<Side>,
  accepts: Vec<u128>,
  stride: usize,
  eof: usize,
  states: Vec<State>,
  map: HashMap<State, u32>,
  trans: Vec<u32>,
  stamp: Vec<u32>,
  generation: u32,
}

impl Dfa {
  /// None when the program has lookarounds or backreferences, which a DFA cannot run.
  pub fn new(prog: Prog, reverse: bool) -> Option<Dfa> {
    if prog
      .insts
      .iter()
      .any(|i| matches!(i, Inst::Look(_) | Inst::Backref(_) | Inst::Star1 { .. }))
    {
      return None;
    }
    let consuming: Vec<usize> = (0..prog.insts.len())
      .filter(|&pc| matches!(prog.insts[pc], Inst::Char(_) | Inst::Any(_) | Inst::Set(_)))
      .collect();
    let hit = |pc: usize, c: u32| accepts(&prog, pc, c);
    let mut ids: HashMap<Vec<bool>, u8> = HashMap::new();
    let mut classes = [0u8; 128];
    let mut reps: Vec<u32> = Vec::new();
    for b in 0u8..128 {
      let c = b as u32;
      let mut sig: Vec<bool> = consuming.iter().map(|&pc| hit(pc, c)).collect();
      sig.push(is_word(c, false));
      sig.push(is_line_terminator(c));
      let next = ids.len() as u8;
      let id = *ids.entry(sig).or_insert_with(|| {
        reps.push(c);
        next
      });
      classes[b as usize] = id;
    }
    let eof = reps.len();
    let mut sides: Vec<Side> = reps
      .iter()
      .map(|&c| {
        if is_word(c, false) {
          Side::Word
        } else if is_line_terminator(c) {
          Side::Line
        } else {
          Side::Other
        }
      })
      .collect();
    sides.push(Side::Edge);
    let mut accepts = vec![0u128; prog.insts.len()];
    for &pc in &consuming {
      for (k, &c) in reps.iter().enumerate() {
        if hit(pc, c) {
          accepts[pc] |= 1 << k;
        }
      }
    }
    let n = prog.insts.len();
    let mut dfa = Dfa {
      prog,
      reverse,
      classes,
      sides,
      accepts,
      stride: eof + 1,
      eof,
      states: Vec::new(),
      map: HashMap::new(),
      trans: Vec::new(),
      stamp: vec![0; n * 2],
      generation: 0,
    };
    dfa.states.push(State {
      kernel: Box::new([]),
      restart: false,
      side: Side::Edge,
    });
    dfa.trans.extend(std::iter::repeat_n(UNKNOWN, dfa.stride));
    Some(dfa)
  }

  fn side_of(&self, b: u8) -> Side {
    self.sides[self.classes[b as usize] as usize]
  }

  fn intern(&mut self, st: State) -> Result<u32, GaveUp> {
    if st.kernel.is_empty() && !st.restart {
      return Ok(DEAD);
    }
    if let Some(&id) = self.map.get(&st) {
      return Ok(id);
    }
    if self.states.len() >= MAX_STATES {
      return Err(GaveUp);
    }
    let id = self.states.len() as u32;
    self.states.push(st.clone());
    self.map.insert(st, id);
    self.trans.extend(std::iter::repeat_n(UNKNOWN, self.stride));
    Ok(id)
  }

  #[inline(always)]
  fn next(&mut self, sid: u32, class: usize) -> Result<u32, GaveUp> {
    let t = self.trans[sid as usize * self.stride + class];
    if t != UNKNOWN {
      return Ok(t);
    }
    let t = self.compute(sid, class)?;
    self.trans[sid as usize * self.stride + class] = t;
    Ok(t)
  }

  fn compute(&mut self, sid: u32, class: usize) -> Result<u32, GaveUp> {
    let st = self.states[sid as usize].clone();
    let here = self.sides[class];
    let (left, right) = if self.reverse { (here, st.side) } else { (st.side, here) };
    self.generation += 1;
    let mut out = Vec::new();
    let mut matched = false;
    let mut cut = false;
    for &pc in st.kernel.iter() {
      self.explore(pc, true, class, left, right, &mut out, &mut matched, &mut cut);
      if cut {
        break;
      }
    }
    if st.restart && !cut {
      let start = self.prog.start;
      self.explore(start, true, class, left, right, &mut out, &mut matched, &mut cut);
    }
    let restart = st.restart && !matched;
    let next = if class == self.eof {
      DEAD
    } else {
      self.intern(State {
        kernel: out.into_boxed_slice(),
        restart,
        side: here,
      })?
    };
    Ok(next << 1 | matched as u32)
  }

  #[allow(clippy::too_many_arguments)]
  fn explore(
    &mut self,
    pc: u32,
    left: bool,
    class: usize,
    l: Side,
    r: Side,
    out: &mut Vec<u32>,
    matched: &mut bool,
    cut: &mut bool,
  ) {
    if *cut {
      return;
    }
    // the loop bit only orders threads; reverse keeps every match, so it is dropped there
    let left = left || self.reverse;
    let key = pc as usize * 2 + left as usize;
    if self.stamp[key] == self.generation {
      return;
    }
    self.stamp[key] = self.generation;
    match &self.prog.insts[pc as usize] {
      Inst::Jmp(a) => self.explore(*a, left, class, l, r, out, matched, cut),
      Inst::Split(a, b) => {
        let (a, b) = (*a, *b);
        self.explore(a, left, class, l, r, out, matched, cut);
        self.explore(b, left, class, l, r, out, matched, cut);
      }
      Inst::Enter(_) | Inst::Commit(_) | Inst::Clear(..) => self.explore(pc + 1, left, class, l, r, out, matched, cut),
      Inst::Assert(a) => {
        // an ASCII subject: ſ and U+212A never stand on either side, so `wide` changes nothing
        let holds = match *a {
          Assertion::LineStart { multiline } => l == Side::Edge || (multiline && l == Side::Line),
          Assertion::LineEnd { multiline } => r == Side::Edge || (multiline && r == Side::Line),
          Assertion::Word { negate, .. } => ((l == Side::Word) != (r == Side::Word)) != negate,
        };
        if holds {
          self.explore(pc + 1, left, class, l, r, out, matched, cut);
        }
      }
      Inst::BeginLoop => self.explore(pc + 1, self.reverse, class, l, r, out, matched, cut),
      Inst::EndLoop => {
        if left {
          self.explore(pc + 1, left, class, l, r, out, matched, cut);
        }
      }
      Inst::Match => {
        *matched = true;
        if !self.reverse {
          *cut = true;
        }
      }
      Inst::Char(_) | Inst::Any(_) | Inst::Set(_) => {
        if class != self.eof && self.accepts[pc as usize] & (1 << class) != 0 {
          out.push(pc + 1);
        }
      }
      Inst::Look(_) | Inst::Backref(_) | Inst::Star1 { .. } => unreachable!("refused in new"),
    }
  }

  /// Forward: where the leftmost-first match at or after `from` ends, and how far the scan read
  /// to find it; anchored keeps the match at `from`.
  pub fn end(&mut self, s: &[u8], from: usize, anchored: bool) -> Result<(Option<usize>, usize), GaveUp> {
    debug_assert!(!self.reverse);
    let side = if from == 0 {
      Side::Edge
    } else {
      self.side_of(s[from - 1])
    };
    let kernel: Box<[u32]> = if anchored {
      Box::new([self.prog.start])
    } else {
      Box::new([])
    };
    let mut sid = self.intern(State {
      kernel,
      restart: !anchored,
      side,
    })?;
    let mut last = None;
    for (i, &b) in s.iter().enumerate().skip(from) {
      let t = self.next(sid, self.classes[b as usize] as usize)?;
      if t & 1 != 0 {
        last = Some(i);
      }
      sid = t >> 1;
      if sid == DEAD {
        return Ok((last, i + 1));
      }
    }
    if self.next(sid, self.eof)? & 1 != 0 {
      last = Some(s.len());
    }
    Ok((last, s.len()))
  }

  /// Reverse, anchored at `end`: the leftmost position at or after `from` where a match ending at
  /// `end` starts.
  pub fn start(&mut self, s: &[u8], from: usize, end: usize) -> Result<Option<usize>, GaveUp> {
    debug_assert!(self.reverse);
    let side = if end == s.len() {
      Side::Edge
    } else {
      self.side_of(s[end])
    };
    let mut sid = self.intern(State {
      kernel: Box::new([self.prog.start]),
      restart: false,
      side,
    })?;
    let mut last = None;
    let mut i = end;
    while i > from {
      let t = self.next(sid, self.classes[s[i - 1] as usize] as usize)?;
      if t & 1 != 0 {
        last = Some(i);
      }
      sid = t >> 1;
      i -= 1;
      if sid == DEAD {
        return Ok(last);
      }
    }
    let class = if from == 0 {
      self.eof
    } else {
      self.classes[s[from - 1] as usize] as usize
    };
    if self.next(sid, class)? & 1 != 0 {
      last = Some(from);
    }
    Ok(last)
  }
}
