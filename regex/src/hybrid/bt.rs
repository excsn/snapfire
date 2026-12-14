//! The bounded backtracker, for patterns with backreferences. A search ends with an error once it
//! takes more steps than its budget or holds more backtracking frames than its limit allows.

use super::compile::{Inst, Prog, Unit, accepts, assertion_holds, same_text, step};
use crate::Limits;

pub const NONE: usize = usize::MAX;

/// Why a search was stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aborted {
  Steps,
  Stack,
}

/// Where a match can begin.
#[derive(Clone, Debug)]
enum First {
  /// One of up to three ASCII bytes, found with memchr in an ASCII subject.
  Bytes(Vec<u8>),
  /// A position where one of these consuming instructions matches.
  Pcs,
}

pub struct Backtracker {
  prog: Prog,
  /// ASCII bitmaps for every set, [lo 64, hi 64].
  ascii: Vec<[u64; 2]>,
  first: Option<First>,
  /// The consuming instructions a match can begin with.
  first_pcs: Vec<u32>,
  /// The ASCII characters a match can begin with, and whether it can begin with any other.
  first_map: [u64; 2],
  first_wide: bool,
  /// For a greedy forward `Star1` at a pc: the ASCII characters its continuation can begin with
  /// and whether it can begin with any other, so backing off skips positions it cannot resume at.
  cont: Vec<Option<([u64; 2], bool)>>,
}

#[derive(Clone, Copy, Debug)]
enum Frame {
  Try(u32, usize, bool),
  Restore(u32, usize),
  /// A greedy single-character loop at `pc` last tried its continuation at `at`; the next try is
  /// one position back toward `lo`. `start` and `left` are where the loop began and its loop bit.
  StarBack { pc: u32, at: usize, lo: usize, start: usize, left: bool },
  /// A lazy single-character loop at `pc` last tried its continuation at `at`; the next try takes
  /// one more character.
  StarMore { pc: u32, at: usize },
}

impl Backtracker {
  pub fn new(prog: Prog) -> Self {
    let ascii = prog
      .sets
      .iter()
      .map(|set| {
        let mut m = [0u64; 2];
        for b in 0u32..128 {
          if super::compile::in_set(set, b) {
            m[(b / 64) as usize] |= 1 << (b % 64);
          }
        }
        m
      })
      .collect();
    let cont = (0..prog.insts.len())
      .map(|pc| match prog.insts[pc] {
        Inst::Star1 { greedy: true, .. } if !prog.back[pc] => {
          let pcs = first_consuming(&prog, pc as u32 + 2)?;
          if pcs.iter().any(|&p| prog.back[p as usize]) {
            return None;
          }
          let mut map = [0u64; 2];
          for b in 0u32..128 {
            if pcs.iter().any(|&p| accepts(&prog, p as usize, b)) {
              map[(b / 64) as usize] |= 1 << (b % 64);
            }
          }
          Some((map, pcs.iter().any(|&p| !matches!(prog.insts[p as usize], Inst::Char(c) if c < 128))))
        }
        _ => None,
      })
      .collect();
    let mut bt = Backtracker { prog, ascii, first: None, first_pcs: Vec::new(), first_map: [0; 2], first_wide: true, cont };
    if let Some(pcs) = first_consuming(&bt.prog, bt.prog.start) {
      let prog = &bt.prog;
      let mut bytes: Vec<u8> = Vec::new();
      let all_chars = pcs.iter().all(|&pc| match prog.insts[pc as usize] {
        Inst::Char(c) if c < 128 => {
          if !bytes.contains(&(c as u8)) {
            bytes.push(c as u8);
          }
          true
        }
        _ => false,
      });
      let mut map = [0u64; 2];
      for b in 0u32..128 {
        if pcs.iter().any(|&pc| accepts(prog, pc as usize, b)) {
          map[(b / 64) as usize] |= 1 << (b % 64);
        }
      }
      bt.first_map = map;
      bt.first_wide = pcs.iter().any(|&pc| !matches!(prog.insts[pc as usize], Inst::Char(c) if c < 128));
      bt.first = Some(if all_chars && bytes.len() <= 3 { First::Bytes(bytes) } else { First::Pcs });
      bt.first_pcs = pcs;
    }
    bt
  }

  /// A search over `s`; `bytes` is the subject when it is ASCII and `s` holds its bytes.
  pub fn on<'s, U: Unit>(&'s self, s: &'s [U], bytes: Option<&'s [u8]>, limits: Limits) -> Search<'s, U> {
    Search {
      bt: self,
      s,
      bytes: bytes.filter(|b| b.len() == s.len()),
      limits,
      max_frames: limits.stack_bytes / std::mem::size_of::<Frame>(),
      aborted: None,
      cap_at: u64::MAX,
      slots: vec![NONE; self.prog.groups as usize * 3],
      stack: Vec::new(),
      look_cache: vec![Vec::new(); self.prog.looks.len()],
      look_caps: std::collections::HashMap::new(),
      steps: 0,
      end: 0,
    }
  }
}

pub struct Search<'s, U: Unit> {
  bt: &'s Backtracker,
  s: &'s [U],
  bytes: Option<&'s [u8]>,
  limits: Limits,
  /// The most frames the stack holds, from the memory budget.
  max_frames: usize,
  aborted: Option<Aborted>,
  /// The step count at which this search hits its limit.
  cap_at: u64,
  /// caps (2 per group), then entries (1 per group)
  slots: Vec<usize>,
  stack: Vec<Frame>,
  look_cache: Vec<Vec<u8>>,
  look_caps: std::collections::HashMap<(u32, usize), Vec<(u32, usize)>>,
  steps: u64,
  /// Where the last `Match` reached was, which ends group 0.
  end: usize,
}

impl<'s, U: Unit> Search<'s, U> {
  fn entry(&self, g: u32) -> usize {
    self.bt.prog.groups as usize * 2 + g as usize
  }

  /// Drops the frames above `base` once a match is found, keeping or undoing their captures.
  fn settle(&mut self, base: usize, restore: bool) {
    while self.stack.len() > base {
      if let Some(Frame::Restore(k, v)) = self.stack.pop()
        && restore
      {
        self.slots[k as usize] = v;
      }
    }
  }

  /// The consuming instruction at `pc` against the subject at `pos`, by the ASCII bitmap for a set.
  #[inline(always)]
  fn consume(&self, pc: usize, pos: usize) -> Option<usize> {
    let bt = self.bt;
    let prog = &bt.prog;
    if let Inst::Set(k) = &prog.insts[pc] {
      let (c, next) = if prog.back[pc] {
        if pos == 0 {
          return None;
        }
        (self.s[pos - 1].code(), pos - 1)
      } else {
        if pos >= self.s.len() {
          return None;
        }
        (self.s[pos].code(), pos + 1)
      };
      if c < 128 {
        let m = &self.bt.ascii[*k as usize];
        return (m[(c / 64) as usize] & (1 << (c % 64)) != 0).then_some(next);
      }
    }
    step(prog, pc, self.s, pos)
  }

  /// The next position at or after `from` where a match can start, by the start predicate.
  fn next_start(&self, from: usize) -> Option<usize> {
    let n = self.s.len();
    let bt = self.bt;
    match (&bt.first, self.bytes) {
      (None, _) => (from <= n).then_some(from),
      (Some(First::Bytes(bytes)), Some(hay)) => {
        let hay = &hay[from.min(n)..];
        let found = match bytes.as_slice() {
          [a] => memchr::memchr(*a, hay),
          [a, b] => memchr::memchr2(*a, *b, hay),
          [a, b, c] => memchr::memchr3(*a, *b, *c, hay),
          _ => Some(0),
        };
        found.map(|i| from + i)
      }
      _ => (from..n).find(|&p| {
        let c = self.s[p].code();
        if c < 128 {
          bt.first_map[(c / 64) as usize] & (1 << (c % 64)) != 0
        } else {
          bt.first_wide && bt.first_pcs.iter().any(|&pc| self.consume(pc as usize, p).is_some())
        }
      }),
    }
  }

  /// The last position below `at` and at or above `lo` where a continuation with these first
  /// characters can begin.
  #[inline(always)]
  fn back_off(&self, cont: &([u64; 2], bool), at: usize, lo: usize) -> Option<usize> {
    let (map, wide) = cont;
    (lo..at).rev().find(|&p| {
      let c = self.s[p].code();
      if c < 128 { map[(c / 64) as usize] & (1 << (c % 64)) != 0 } else { *wide }
    })
  }

  fn set(&mut self, k: usize, v: usize) {
    self.stack.push(Frame::Restore(k as u32, self.slots[k]));
    self.slots[k] = v;
  }

  /// Runs from `pc` until a match or until every frame above `base` is spent. The limits are
  /// checked each time a frame is popped: between two pops the search follows one path forward,
  /// which the loop-entry bit bounds by the program's length times the subject's.
  fn run(&mut self, pc: u32, pos: usize, left: bool, base: usize) -> bool {
    let bt = self.bt;
    let prog = &bt.prog;
    let s = self.s;
    self.stack.push(Frame::Try(pc, pos, left));
    while self.stack.len() > base {
      if self.aborted.is_some() {
        return false;
      }
      if self.steps > self.cap_at {
        self.aborted = Some(Aborted::Steps);
        return false;
      }
      if self.stack.len() > self.max_frames {
        self.aborted = Some(Aborted::Stack);
        return false;
      }
      let (mut pc, mut pos, mut left) = match self.stack.pop().expect("above base") {
        Frame::Restore(k, v) => {
          self.slots[k as usize] = v;
          continue;
        }
        Frame::Try(pc, pos, left) => (pc, pos, left),
        Frame::StarBack { pc, at, lo, start, left } => {
          if at == lo {
            continue;
          }
          let next = match &bt.cont[pc as usize] {
            Some(cont) => match self.back_off(cont, at, lo) {
              Some(p) => p,
              None => continue,
            },
            None if prog.back[pc as usize] => at + 1,
            None => at - 1,
          };
          if next != lo {
            self.stack.push(Frame::StarBack { pc, at: next, lo, start, left });
          }
          (pc + 2, next, left || next != start)
        }
        Frame::StarMore { pc, at } => match self.consume(pc as usize + 1, at) {
          Some(next) => {
            self.stack.push(Frame::StarMore { pc, at: next });
            (pc + 2, next, true)
          }
          None => continue,
        },
      };
      loop {
        self.steps += 1;
        let i = pc as usize;
        match &prog.insts[i] {
          Inst::Star1 { min, greedy } => {
            let (min, greedy) = (*min as usize, *greedy);
            let start = pos;
            let mut at = pos;
            let mut count = 0;
            let most = if greedy { usize::MAX } else { min };
            while count < most {
              match self.consume(i + 1, at) {
                Some(next) => {
                  at = next;
                  count += 1;
                }
                None => break,
              }
            }
            if count < min {
              break;
            }
            if greedy {
              let lo = if prog.back[i] { start - min } else { start + min };
              if at != lo {
                self.stack.push(Frame::StarBack { pc, at, lo, start, left });
              }
            } else {
              self.stack.push(Frame::StarMore { pc, at });
            }
            if at != start {
              left = true;
            }
            pos = at;
            pc += 2;
          }
          Inst::Char(_) | Inst::Any(_) | Inst::Set(_) => match self.consume(i, pos) {
            Some(next) => {
              pos = next;
              left = true;
              pc += 1;
            }
            None => break,
          },
          Inst::Split(a, b) => {
            self.stack.push(Frame::Try(*b, pos, left));
            pc = *a;
          }
          Inst::Jmp(a) => pc = *a,
          Inst::Enter(0) | Inst::Commit(0) => pc += 1,
          Inst::Enter(g) => {
            let k = self.entry(*g);
            self.set(k, pos);
            pc += 1;
          }
          Inst::Commit(g) => {
            let e = self.slots[self.entry(*g)];
            let g = *g as usize;
            self.set(g * 2, e.min(pos));
            self.set(g * 2 + 1, e.max(pos));
            pc += 1;
          }
          Inst::Clear(g0, g1, _, _) => {
            for g in *g0..*g1 {
              let g = g as usize;
              if self.slots[g * 2] != NONE {
                self.set(g * 2, NONE);
                self.set(g * 2 + 1, NONE);
              }
            }
            pc += 1;
          }
          Inst::Assert(a) => {
            if !assertion_holds(*a, s, pos) {
              break;
            }
            pc += 1;
          }
          Inst::BeginLoop => {
            left = false;
            pc += 1;
          }
          Inst::EndLoop => {
            if !left {
              break;
            }
            pc += 1;
          }
          Inst::Look(id) => {
            if !self.look(*id, pos) {
              break;
            }
            pc += 1;
          }
          Inst::Backref(k) => {
            if let Some(g) = prog.backref_group(*k, &self.slots) {
              let g = g as usize;
              let (a, b) = (self.slots[g * 2], self.slots[g * 2 + 1]);
              let len = b - a;
              let back = prog.back[i];
              let at = if back { pos.checked_sub(len) } else { (pos + len <= s.len()).then_some(pos) };
              let ok = at.is_some_and(|at| same_text(s, at, a, len, &prog.backrefs[*k as usize]));
              if !ok {
                break;
              }
              pos = if back { pos - len } else { pos + len };
              if len > 0 {
                left = true;
              }
            }
            pc += 1;
          }
          Inst::Match => {
            self.end = pos;
            return true;
          }
        }
      }
    }
    false
  }

  fn look(&mut self, id: u32, pos: usize) -> bool {
    let bt = self.bt;
    let prog = &bt.prog;
    let info = &prog.looks[id as usize];
    let caching = !prog.has_backrefs();
    let has_groups = info.groups.0 < info.groups.1;
    let (negate, groups) = (info.negate, info.groups);
    if caching {
      if self.look_cache[id as usize].is_empty() {
        self.look_cache[id as usize] = vec![0; self.s.len() + 1];
      }
      match self.look_cache[id as usize][pos] {
        1 => return false,
        2 => {
          if let Some(caps) = self.look_caps.get(&(id, pos)).cloned() {
            for (k, v) in caps {
              self.set(k as usize, v);
            }
          }
          return true;
        }
        _ => {}
      }
    }
    let base = self.stack.len();
    let matched = self.run(info.body, pos, true, base);
    if self.aborted.is_some() {
      return false;
    }
    let mut caps = Vec::new();
    if matched && !negate && has_groups {
      for g in groups.0..groups.1 {
        caps.push((g * 2, self.slots[g as usize * 2]));
        caps.push((g * 2 + 1, self.slots[g as usize * 2 + 1]));
      }
    }
    if matched {
      self.settle(base, true);
    }
    let holds = matched != negate;
    if caching {
      self.look_cache[id as usize][pos] = if holds { 2 } else { 1 };
      if !caps.is_empty() {
        self.look_caps.insert((id, pos), caps.clone());
      }
    }
    for (k, v) in caps {
      self.set(k as usize, v);
    }
    holds
  }

  /// The first match at or after `from`, as capture slots (2 per group, NONE when unset), or the
  /// limit the search ran into.
  pub fn exec(&mut self, from: usize, sticky: bool) -> Result<Option<Vec<usize>>, Aborted> {
    let bt = self.bt;
    let prog = &bt.prog;
    let budget = self.limits.step_factor.saturating_mul(prog.insts.len() as u64).saturating_mul(self.s.len() as u64 + 1).min(self.limits.step_ceiling);
    self.cap_at = self.steps.saturating_add(budget);
    let mut start = from;
    // a failed run pops every Restore it pushed, so the slots are blank again after it
    self.slots.iter_mut().for_each(|x| *x = NONE);
    while start <= self.s.len() {
      let Some(next) = (if sticky { Some(start) } else { self.next_start(start) }) else { break };
      start = next;
      if self.run(self.bt.prog.start, start, true, 0) {
        let mut caps = self.slots[..self.bt.prog.groups as usize * 2].to_vec();
        caps[0] = start;
        caps[1] = self.end;
        self.settle(0, false);
        return Ok(Some(caps));
      }
      if let Some(why) = self.aborted.take() {
        self.stack.clear();
        return Err(why);
      }
      if sticky {
        break;
      }
      start += 1;
    }
    Ok(None)
  }
}

/// The consuming instructions a run from `from` can begin with, following everything that consumes
/// nothing and ignoring what assertions and lookarounds would refuse; None when the run can reach
/// `Match` without consuming or begin with a backreference.
fn first_consuming(prog: &Prog, from: u32) -> Option<Vec<u32>> {
  let mut seen = vec![false; prog.insts.len()];
  let mut stack = vec![from];
  let mut out = Vec::new();
  while let Some(pc) = stack.pop() {
    if std::mem::replace(&mut seen[pc as usize], true) {
      continue;
    }
    match &prog.insts[pc as usize] {
      Inst::Match | Inst::Backref(_) => return None,
      Inst::Char(_) | Inst::Any(_) | Inst::Set(_) => out.push(pc),
      Inst::Star1 { min, .. } => {
        out.push(pc + 1);
        if *min == 0 {
          stack.push(pc + 2);
        }
      }
      Inst::Split(a, b) => {
        stack.push(*a);
        stack.push(*b);
      }
      Inst::Jmp(a) => stack.push(*a),
      _ => stack.push(pc + 1),
    }
  }
  Some(out)
}
