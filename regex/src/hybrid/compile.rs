//! A parsed pattern as one instruction list every engine runs.

use super::parse::{Node, Pattern, Set};
use super::{fold, set};

/// Past this many instructions a pattern is refused; a counted repetition is written out in full.
const MAX_INSTS: usize = 1 << 18;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Assertion {
  LineStart { multiline: bool },
  LineEnd { multiline: bool },
  Word { negate: bool, wide: bool },
}

#[derive(Clone, Debug)]
pub enum Inst {
  Char(u32),
  /// `.`, with whether it takes line terminators.
  Any(bool),
  Set(u32),
  Split(u32, u32),
  Jmp(u32),
  /// Records where group g was entered.
  Enter(u32),
  /// Sets group g's capture from its entry to here.
  Commit(u32),
  /// Clears the captures of groups [a, b) and the last-use slots of lookarounds [c, d).
  Clear(u32, u32, u32, u32),
  Assert(Assertion),
  BeginLoop,
  EndLoop,
  Look(u32),
  /// A backreference, by its index in `Prog::backrefs`.
  Backref(u32),
  /// A loop over the single consuming instruction that follows: match it as many times as it
  /// goes (at least `min`), then back off one position at a time. Only the backtracker's own
  /// program has it; the continuation is two instructions on.
  Star1 { min: u32, greedy: bool },
  Match,
}

#[derive(Clone, Debug)]
pub struct LookInfo {
  /// Entry of the body compiled in its own direction (backward for a lookbehind).
  pub body: u32,
  /// Entry of the body compiled in the other direction, for the PikeVM's table of where it holds.
  pub oracle: u32,
  pub behind: bool,
  pub negate: bool,
  pub groups: (u32, u32),
  pub inner: (u32, u32),
}

#[derive(Clone, Debug)]
pub struct BackrefInfo {
  /// The groups it reads: the first that took part.
  pub groups: Vec<u32>,
  pub icase: bool,
  pub unicode: bool,
}

#[derive(Clone, Debug)]
pub struct Prog {
  pub insts: Vec<Inst>,
  pub back: Vec<bool>,
  pub sets: Vec<Set>,
  pub looks: Vec<LookInfo>,
  pub backrefs: Vec<BackrefInfo>,
  pub groups: u32,
  pub start: u32,
}

impl Prog {
  pub fn has_backrefs(&self) -> bool {
    !self.backrefs.is_empty()
  }

  /// The group a backreference reads with these captures, the first of its groups that took part.
  #[inline]
  pub fn backref_group(&self, k: u32, slots: &[usize]) -> Option<u32> {
    match self.backrefs[k as usize].groups.as_slice() {
      &[g] => (slots[g as usize * 2] != usize::MAX).then_some(g),
      groups => groups.iter().copied().find(|&g| slots[g as usize * 2] != usize::MAX),
    }
  }
}

pub fn compile(p: &Pattern) -> Result<Prog, String> {
  compile_with(p, false)
}

/// `compile`, with single-character loops as one `Star1` instruction when `star1` is set.
pub fn compile_with(p: &Pattern, star1: bool) -> Result<Prog, String> {
  let mut c = Compiler { insts: Vec::new(), back: Vec::new(), sets: Vec::new(), backrefs: Vec::new(), bodies: Vec::new(), star1 };
  let mut looks: Vec<Option<LookInfo>> = vec![None; p.looks as usize];
  let start = c.here();
  c.emit(Inst::Enter(0), false);
  c.node(&p.node, false);
  c.emit(Inst::Commit(0), false);
  c.emit(Inst::Match, false);
  let mut k = 0;
  while k < c.bodies.len() {
    let (id, node, behind, negate) = c.bodies[k].clone();
    k += 1;
    let groups = group_range(&node);
    let inner = look_range(&node, id + 1);
    let body = c.here();
    c.node(&node, behind);
    c.emit(Inst::Match, behind);
    let oracle = c.here();
    c.node(&node, !behind);
    c.emit(Inst::Match, !behind);
    looks[id as usize] = Some(LookInfo { body, oracle, behind, negate, groups, inner });
  }
  if c.insts.len() > MAX_INSTS {
    return Err("a pattern too large to compile".into());
  }
  Ok(Prog {
    insts: c.insts,
    back: c.back,
    sets: c.sets,
    looks: looks.into_iter().map(|l| l.expect("every lookaround compiled")).collect(),
    backrefs: c.backrefs,
    groups: p.groups,
    start,
  })
}

/// The main pattern compiled to run right to left, for finding where a match starts once its end
/// is known. Lookarounds and backreferences are left as their instructions; callers refuse them.
pub fn compile_reverse(p: &Pattern) -> Result<Prog, String> {
  let mut c = Compiler { insts: Vec::new(), back: Vec::new(), sets: Vec::new(), backrefs: Vec::new(), bodies: Vec::new(), star1: false };
  let start = c.here();
  c.node(&p.node, true);
  c.emit(Inst::Match, true);
  if c.insts.len() > MAX_INSTS {
    return Err("a pattern too large to compile".into());
  }
  Ok(Prog { insts: c.insts, back: c.back, sets: c.sets, looks: Vec::new(), backrefs: c.backrefs, groups: p.groups, start })
}

struct Compiler {
  star1: bool,
  insts: Vec<Inst>,
  back: Vec<bool>,
  sets: Vec<Set>,
  backrefs: Vec<BackrefInfo>,
  bodies: Vec<(u32, Node, bool, bool)>,
}

impl Compiler {
  fn here(&self) -> u32 {
    self.insts.len() as u32
  }

  fn emit(&mut self, i: Inst, back: bool) -> u32 {
    self.insts.push(i);
    self.back.push(back);
    self.here() - 1
  }

  fn node(&mut self, n: &Node, back: bool) {
    if self.insts.len() > MAX_INSTS {
      return;
    }
    match n {
      Node::Empty => {}
      Node::Char(c) => {
        self.emit(Inst::Char(*c), back);
      }
      Node::Any(dotall) => {
        self.emit(Inst::Any(*dotall), back);
      }
      Node::Set(s) => {
        self.sets.push(s.clone());
        let k = self.sets.len() as u32 - 1;
        self.emit(Inst::Set(k), back);
      }
      Node::LineStart(multiline) => {
        self.emit(Inst::Assert(Assertion::LineStart { multiline: *multiline }), back);
      }
      Node::LineEnd(multiline) => {
        self.emit(Inst::Assert(Assertion::LineEnd { multiline: *multiline }), back);
      }
      Node::WordB { negate, wide } => {
        self.emit(Inst::Assert(Assertion::Word { negate: *negate, wide: *wide }), back);
      }
      Node::Group(inner, g) => {
        if let Some(g) = g {
          self.emit(Inst::Enter(*g), back);
        }
        self.node(inner, back);
        if let Some(g) = g {
          self.emit(Inst::Commit(*g), back);
        }
      }
      Node::Concat(items) => {
        if back {
          for it in items.iter().rev() {
            self.node(it, back);
          }
        } else {
          for it in items {
            self.node(it, back);
          }
        }
      }
      Node::Alt(alts) => {
        let mut jumps = Vec::new();
        for (k, alt) in alts.iter().enumerate() {
          if k + 1 < alts.len() {
            let split = self.emit(Inst::Split(0, 0), back);
            self.node(alt, back);
            jumps.push(self.emit(Inst::Jmp(0), back));
            let next = self.here();
            self.insts[split as usize] = Inst::Split(split + 1, next);
          } else {
            self.node(alt, back);
          }
        }
        let end = self.here();
        for j in jumps {
          self.insts[j as usize] = Inst::Jmp(end);
        }
      }
      Node::Repeat { node, min, max, greedy } => self.repeat(node, *min, *max, *greedy, back),
      Node::Look { node, behind, negate, id } => {
        if !self.bodies.iter().any(|b| b.0 == *id) {
          self.bodies.push((*id, (**node).clone(), *behind, *negate));
        }
        self.emit(Inst::Look(*id), back);
      }
      Node::Backref { groups, icase, unicode } => {
        self.backrefs.push(BackrefInfo { groups: groups.clone(), icase: *icase, unicode: *unicode });
        let k = self.backrefs.len() as u32 - 1;
        self.emit(Inst::Backref(k), back);
      }
    }
  }

  fn clears(&mut self, n: &Node, back: bool) {
    let (g0, g1) = group_range(n);
    let (l0, l1) = look_range_any(n);
    if g0 < g1 || l0 < l1 {
      self.emit(Inst::Clear(g0, g1, l0, l1), back);
    }
  }

  fn repeat(&mut self, n: &Node, min: u32, max: Option<u32>, greedy: bool, back: bool) {
    if self.star1 && max.is_none() && matches!(n, Node::Char(_) | Node::Any(_) | Node::Set(_)) {
      self.emit(Inst::Star1 { min, greedy }, back);
      self.node(n, back);
      return;
    }
    let checked = nullable(n);
    for _ in 0..min {
      if self.insts.len() > MAX_INSTS {
        return;
      }
      self.clears(n, back);
      self.node(n, back);
    }
    match max {
      None => {
        let top = self.emit(Inst::Split(0, 0), back);
        if checked {
          self.emit(Inst::BeginLoop, back);
        }
        self.clears(n, back);
        self.node(n, back);
        if checked {
          self.emit(Inst::EndLoop, back);
        }
        self.emit(Inst::Jmp(top), back);
        let exit = self.here();
        self.insts[top as usize] = if greedy { Inst::Split(top + 1, exit) } else { Inst::Split(exit, top + 1) };
      }
      Some(mx) => {
        let mut splits = Vec::new();
        for _ in min..mx {
          if self.insts.len() > MAX_INSTS {
            return;
          }
          splits.push(self.emit(Inst::Split(0, 0), back));
          if checked {
            self.emit(Inst::BeginLoop, back);
          }
          self.clears(n, back);
          self.node(n, back);
          if checked {
            self.emit(Inst::EndLoop, back);
          }
        }
        let exit = self.here();
        for s in splits {
          self.insts[s as usize] = if greedy { Inst::Split(s + 1, exit) } else { Inst::Split(exit, s + 1) };
        }
      }
    }
  }
}

/// Whether the node can match without consuming, counting assertions and lookarounds as able to.
pub fn nullable(n: &Node) -> bool {
  match n {
    Node::Char(_) | Node::Any(_) | Node::Set(_) => false,
    Node::Empty | Node::LineStart(_) | Node::LineEnd(_) | Node::WordB { .. } | Node::Look { .. } | Node::Backref { .. } => true,
    Node::Group(inner, _) => nullable(inner),
    Node::Concat(items) => items.iter().all(nullable),
    Node::Alt(alts) => alts.iter().any(nullable),
    Node::Repeat { node, min, .. } => *min == 0 || nullable(node),
  }
}

fn walk(n: &Node, f: &mut impl FnMut(&Node)) {
  f(n);
  match n {
    Node::Group(inner, _) | Node::Repeat { node: inner, .. } | Node::Look { node: inner, .. } => walk(inner, f),
    Node::Concat(items) | Node::Alt(items) => items.iter().for_each(|i| walk(i, f)),
    _ => {}
  }
}

/// The capture groups inside n, as a half-open range.
pub fn group_range(n: &Node) -> (u32, u32) {
  let (mut lo, mut hi) = (u32::MAX, 0);
  walk(n, &mut |x| {
    if let Node::Group(_, Some(g)) = x {
      lo = lo.min(*g);
      hi = hi.max(*g + 1);
    }
  });
  if lo == u32::MAX { (0, 0) } else { (lo, hi) }
}

fn look_range_any(n: &Node) -> (u32, u32) {
  let (mut lo, mut hi) = (u32::MAX, 0);
  walk(n, &mut |x| {
    if let Node::Look { id, .. } = x {
      lo = lo.min(*id);
      hi = hi.max(*id + 1);
    }
  });
  if lo == u32::MAX { (0, 0) } else { (lo, hi) }
}

fn look_range(n: &Node, from: u32) -> (u32, u32) {
  let (lo, hi) = look_range_any(n);
  if lo == hi { (from, from) } else { (lo, hi) }
}

#[inline]
pub fn in_set(s: &Set, c: u32) -> bool {
  set::contains(&s.ranges, c) != s.negate
}

#[inline]
pub fn is_line_terminator(c: u32) -> bool {
  matches!(c, 0x0A | 0x0D | 0x2028 | 0x2029)
}

#[inline]
pub fn is_word(c: u32, wide: bool) -> bool {
  (c < 128 && ((c as u8).is_ascii_alphanumeric() || c == '_' as u32)) || (wide && (c == 0x17F || c == 0x212A))
}

/// A unit of the subject: a byte of an ASCII subject, a char, or a UTF-16 code unit.
pub trait Unit: Copy + Eq + 'static {
  fn code(self) -> u32;
}

impl Unit for u8 {
  #[inline(always)]
  fn code(self) -> u32 {
    self as u32
  }
}

impl Unit for char {
  #[inline(always)]
  fn code(self) -> u32 {
    self as u32
  }
}

impl Unit for u16 {
  #[inline(always)]
  fn code(self) -> u32 {
    self as u32
  }
}

#[inline]
pub fn assertion_holds<U: Unit>(a: Assertion, s: &[U], pos: usize) -> bool {
  match a {
    Assertion::LineStart { multiline } => pos == 0 || (multiline && is_line_terminator(s[pos - 1].code())),
    Assertion::LineEnd { multiline } => pos == s.len() || (multiline && is_line_terminator(s[pos].code())),
    Assertion::Word { negate, wide } => {
      let before = pos > 0 && is_word(s[pos - 1].code(), wide);
      let after = pos < s.len() && is_word(s[pos].code(), wide);
      (before != after) != negate
    }
  }
}

/// Whether the consuming instruction at `pc` takes the unit `c`.
#[inline]
pub fn accepts(prog: &Prog, pc: usize, c: u32) -> bool {
  match &prog.insts[pc] {
    Inst::Char(x) => c == *x,
    Inst::Any(dotall) => *dotall || !is_line_terminator(c),
    Inst::Set(k) => in_set(&prog.sets[*k as usize], c),
    _ => unreachable!("a step on an instruction that consumes nothing"),
  }
}

/// Whether the consuming instruction at pc matches the unit it would read at pos, and where it leaves the cursor.
#[inline]
pub fn step<U: Unit>(prog: &Prog, pc: usize, s: &[U], pos: usize) -> Option<usize> {
  let (c, next) = if prog.back[pc] {
    if pos == 0 {
      return None;
    }
    (s[pos - 1].code(), pos - 1)
  } else {
    if pos >= s.len() {
      return None;
    }
    (s[pos].code(), pos + 1)
  };
  accepts(prog, pc, c).then_some(next)
}

/// Whether the units at `a` and `b`, `len` long, match as a backreference compares them.
#[inline]
pub fn same_text<U: Unit>(s: &[U], a: usize, b: usize, len: usize, info: &BackrefInfo) -> bool {
  if !info.icase {
    if len <= 16 {
      return (0..len).all(|k| s[a + k] == s[b + k]);
    }
    return s[a..a + len] == s[b..b + len];
  }
  (0..len).all(|k| fold::same(s[a + k].code(), s[b + k].code(), info.unicode))
}

/// Where the main program ends: instructions from here on belong to lookaround bodies.
pub fn main_end(prog: &Prog) -> usize {
  prog.looks.iter().map(|l| l.body.min(l.oracle) as usize).min().unwrap_or(prog.insts.len())
}
