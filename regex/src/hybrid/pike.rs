//! Lockstep NFA simulation with the ECMAScript extensions of Barrière and Pit-Claudel (PLDI 2024):
//! a consumed-since-loop-entry bit per thread (§4.1) and a table of where each lookaround holds
//! (§4.3). It runs in time linear in the subject for patterns without backreferences.
//!
//! With no live thread, a search skips to the next position where the pattern's first consuming
//! instructions can match. Once a search has scanned well past the match it found, a backward pass
//! records, per position, which instructions can still reach Match; a thread that cannot is never
//! added, so iterating over every match stops scanning ahead for threads that can never finish.

use super::bt::NONE;
use super::compile::{Inst, Prog, Unit, assertion_holds, main_end, step};

pub struct Pike {
  prog: Prog,
  slots: usize,
  main_end: usize,
  /// Consuming instructions a match can start with; None when the pattern can match empty.
  first: Option<Vec<u32>>,
  /// Epsilon predecessors within the main program, for the reach pass.
  rev: Vec<Vec<u32>>,
}

struct Thread {
  pc: u32,
  slots: Box<[usize]>,
}

/// How far past its match a search may scan before the reach table is built.
const LAZY_GAP: usize = 64;

enum Mode {
  /// Leftmost match by priority, seeding a thread at every position until one matches.
  Search,
  /// Highest-priority match starting at the given position only.
  Anchored,
  /// Every position where some path reaches Match, seeding at every position.
  Oracle,
}

pub struct Run<'s, U: Unit> {
  pike: &'s Pike,
  s: &'s [U],
  oracle: Vec<Vec<bool>>,
  reach: Vec<u64>,
  words: usize,
  stamp: Vec<u32>,
  generation: u32,
  /// The furthest position the last simulation reached.
  scanned: usize,
  /// Capture arrays of threads that died, reused instead of allocating a new one per fork.
  pool: Vec<Box<[usize]>>,
  /// Emptied thread lists kept between searches.
  lists: Vec<Vec<Thread>>,
}

impl Pike {
  /// None for a pattern with backreferences, which the simulation does not run.
  pub fn new(prog: Prog) -> Option<Self> {
    if prog.has_backrefs() || prog.insts.iter().any(|i| matches!(i, Inst::Star1 { .. })) {
      return None;
    }
    let end = main_end(&prog);
    let g = prog.groups as usize;
    let mut pike = Pike { slots: g * 3 + prog.looks.len(), main_end: end, first: None, rev: vec![Vec::new(); end], prog };
    pike.first = pike.first_set();
    for p in 0..end {
      for q in epsilon_successors(&pike.prog, p) {
        if (q as usize) < end {
          pike.rev[q as usize].push(p as u32);
        }
      }
    }
    Some(pike)
  }

  pub fn prog(&self) -> &Prog {
    &self.prog
  }

  /// The consuming instructions reachable from the start without consuming, ignoring what
  /// assertions would refuse, or None when Match is reachable that way.
  fn first_set(&self) -> Option<Vec<u32>> {
    let prog = &self.prog;
    let mut seen = vec![false; prog.insts.len()];
    let mut stack = vec![prog.start];
    let mut out = Vec::new();
    while let Some(pc) = stack.pop() {
      if std::mem::replace(&mut seen[pc as usize], true) {
        continue;
      }
      match &prog.insts[pc as usize] {
        Inst::Match | Inst::Backref(_) => return None,
        Inst::Char(_) | Inst::Any(_) | Inst::Set(_) => out.push(pc),
        _ => stack.extend(epsilon_successors(prog, pc as usize)),
      }
    }
    Some(out)
  }

  pub fn on<'s, U: Unit>(&'s self, s: &'s [U]) -> Run<'s, U> {
    let mut run = Run {
      pike: self,
      s,
      oracle: Vec::new(),
      reach: Vec::new(),
      words: 0,
      stamp: vec![0; self.prog.insts.len() * 2],
      generation: 0,
      scanned: 0,
      pool: Vec::new(),
      lists: Vec::new(),
    };
    run.build_oracle();
    run
  }
}

fn epsilon_successors(prog: &Prog, pc: usize) -> Vec<u32> {
  match &prog.insts[pc] {
    Inst::Split(a, b) => vec![*a, *b],
    Inst::Jmp(a) => vec![*a],
    Inst::Match | Inst::Char(_) | Inst::Any(_) | Inst::Set(_) | Inst::Backref(_) => Vec::new(),
    _ => vec![pc as u32 + 1],
  }
}

impl<'s, U: Unit> Run<'s, U> {
  fn entry(&self, g: u32) -> usize {
    self.pike.prog.groups as usize * 2 + g as usize
  }

  fn look_slot(&self, id: u32) -> usize {
    self.pike.prog.groups as usize * 3 + id as usize
  }

  fn build_oracle(&mut self) {
    let pike = self.pike;
    let prog = &pike.prog;
    let n = self.s.len();
    self.oracle = vec![Vec::new(); prog.looks.len()];
    for id in (0..prog.looks.len()).rev() {
      let info = prog.looks[id].clone();
      let mut row = vec![false; n + 1];
      // A lookbehind holds where a forward match of its body ends; a lookahead where a backward match ends.
      let backward = !info.behind;
      self.simulate_to(info.oracle, backward, if backward { n } else { 0 }, usize::MAX, Mode::Oracle, Some(&mut row));
      self.oracle[id] = row;
    }
  }

  /// Per position, the main-program instructions from which Match is still reachable. Loop-entry
  /// bits are ignored, so the set can only be larger than the truth and never drops a live thread.
  fn build_reach(&mut self) {
    let pike = self.pike;
    let prog = &pike.prog;
    let (n, end) = (self.s.len(), self.pike.main_end);
    let words = end.div_ceil(64);
    self.words = words;
    self.reach = vec![0; (n + 1) * words];
    let mut work = Vec::new();
    for pos in (0..=n).rev() {
      let base = pos * words;
      for p in 0..end {
        let hit = match &prog.insts[p] {
          Inst::Match => true,
          Inst::Char(_) | Inst::Any(_) | Inst::Set(_) => pos < n && step(prog, p, self.s, pos).is_some() && self.reach_has(pos + 1, p + 1),
          _ => false,
        };
        if hit {
          self.reach[base + p / 64] |= 1 << (p % 64);
          work.push(p as u32);
        }
      }
      while let Some(q) = work.pop() {
        for &p in &self.pike.rev[q as usize] {
          let p = p as usize;
          if self.reach[base + p / 64] & (1 << (p % 64)) != 0 {
            continue;
          }
          let open = match &prog.insts[p] {
            Inst::Assert(a) => assertion_holds(*a, self.s, pos),
            Inst::Look(id) => self.holds(*id, pos),
            _ => true,
          };
          if open {
            self.reach[base + p / 64] |= 1 << (p % 64);
            work.push(p as u32);
          }
        }
      }
    }
  }

  fn reach_has(&self, pos: usize, pc: usize) -> bool {
    pc >= self.pike.main_end || self.reach[pos * self.words + pc / 64] & (1 << (pc % 64)) != 0
  }

  fn holds(&self, id: u32, pos: usize) -> bool {
    let info = &self.pike.prog.looks[id as usize];
    self.oracle[id as usize][pos] != info.negate
  }

  /// Whether this thread state is new in the current step; marks it seen.
  #[inline(always)]
  fn first_visit(&mut self, pc: u32, left: bool) -> bool {
    let key = pc as usize * 2 + left as usize;
    if self.stamp[key] == self.generation {
      return false;
    }
    self.stamp[key] = self.generation;
    true
  }

  /// A copy of `slots` in a recycled array.
  #[inline]
  fn copy_slots(&mut self, slots: &[usize]) -> Box<[usize]> {
    match self.pool.pop() {
      Some(mut b) => {
        b.copy_from_slice(slots);
        b
      }
      None => slots.to_vec().into_boxed_slice(),
    }
  }

  fn add(&mut self, list: &mut Vec<Thread>, pc: u32, left: bool, mut slots: Box<[usize]>, pos: usize, oracle_mode: bool) {
    if !self.reach.is_empty() && !oracle_mode && !self.reach_has(pos, pc as usize) {
      self.pool.push(slots);
      return;
    }
    if !self.first_visit(pc, left) {
      self.pool.push(slots);
      return;
    }
    let pike = self.pike;
    let prog = &pike.prog;
    match &prog.insts[pc as usize] {
      Inst::Jmp(a) => self.add(list, *a, left, slots, pos, oracle_mode),
      Inst::Split(a, b) => {
        let (a, b) = (*a, *b);
        let copy = self.copy_slots(&slots);
        self.add(list, a, left, copy, pos, oracle_mode);
        self.add(list, b, left, slots, pos, oracle_mode);
      }
      Inst::Enter(g) => {
        if !oracle_mode {
          slots[self.entry(*g)] = pos;
        }
        self.add(list, pc + 1, left, slots, pos, oracle_mode)
      }
      Inst::Commit(g) => {
        if !oracle_mode {
          let e = slots[self.entry(*g)];
          let g = *g as usize;
          slots[g * 2] = e.min(pos);
          slots[g * 2 + 1] = e.max(pos);
        }
        self.add(list, pc + 1, left, slots, pos, oracle_mode)
      }
      Inst::Clear(g0, g1, l0, l1) => {
        if !oracle_mode {
          for g in *g0..*g1 {
            slots[g as usize * 2] = NONE;
            slots[g as usize * 2 + 1] = NONE;
          }
          for l in *l0..*l1 {
            slots[self.look_slot(l)] = NONE;
          }
        }
        self.add(list, pc + 1, left, slots, pos, oracle_mode)
      }
      Inst::Assert(a) => {
        if assertion_holds(*a, self.s, pos) {
          self.add(list, pc + 1, left, slots, pos, oracle_mode)
        } else {
          self.pool.push(slots);
        }
      }
      Inst::BeginLoop => self.add(list, pc + 1, false, slots, pos, oracle_mode),
      Inst::EndLoop => {
        if left {
          self.add(list, pc + 1, left, slots, pos, oracle_mode)
        } else {
          self.pool.push(slots);
        }
      }
      Inst::Look(id) => {
        if self.holds(*id, pos) {
          if !oracle_mode {
            slots[self.look_slot(*id)] = pos;
          }
          self.add(list, pc + 1, left, slots, pos, oracle_mode)
        } else {
          self.pool.push(slots);
        }
      }
      Inst::Char(_) | Inst::Any(_) | Inst::Set(_) | Inst::Match => list.push(Thread { pc, slots }),
      Inst::Backref(_) | Inst::Star1 { .. } => unreachable!("refused in Pike::new"),
    }
  }

  fn first_matches(&self, pos: usize) -> bool {
    let Some(first) = &self.pike.first else { return true };
    first.iter().any(|&pc| step(&self.pike.prog, pc as usize, self.s, pos).is_some())
  }

  /// Runs from `start` in the given direction until position `stop` is done. Returns the winning
  /// thread's slots for Search and Anchored; Oracle marks every position a match ends at in `row`.
  fn simulate_to(&mut self, entry: u32, backward: bool, start: usize, stop: usize, mode: Mode, mut row: Option<&mut Vec<bool>>) -> Option<Box<[usize]>> {
    let n = self.s.len();
    let oracle_mode = matches!(mode, Mode::Oracle);
    let skipping = matches!(mode, Mode::Search) && self.pike.first.is_some() && !backward;
    let mut clist: Vec<Thread> = self.lists.pop().unwrap_or_default();
    let mut nlist: Vec<Thread> = self.lists.pop().unwrap_or_default();
    let mut matched: Option<Box<[usize]>> = None;
    let mut pos = start;
    if skipping {
      while pos < n && !self.first_matches(pos) {
        pos += 1;
      }
      if pos == n {
        self.lists.push(clist);
        self.lists.push(nlist);
        return None;
      }
    }
    self.generation += 1;
    let blank = self.blank_slots();
    self.add(&mut clist, entry, true, blank, pos, oracle_mode);
    loop {
      self.generation += 1;
      let at_end = if backward { pos == 0 } else { pos == n };
      let mut current = std::mem::take(&mut clist);
      let mut threads = current.drain(..);
      while let Some(t) = threads.next() {
        let i = t.pc as usize;
        if let Inst::Match = self.pike.prog.insts[i] {
          if let Some(r) = row.as_deref_mut() {
            r[pos] = true;
            self.pool.push(t.slots);
            continue;
          }
          if let Some(old) = matched.replace(t.slots) {
            self.pool.push(old);
          }
          for rest in threads.by_ref() {
            self.pool.push(rest.slots);
          }
          break;
        }
        if let Some(next) = step(&self.pike.prog, i, self.s, pos) {
          self.add(&mut nlist, t.pc + 1, true, t.slots, next, oracle_mode);
        } else {
          self.pool.push(t.slots);
        }
      }
      drop(threads);
      // keep the emptied buffer, so the list does not grow from nothing every step
      clist = current;
      if at_end || (!backward && pos >= stop) {
        break;
      }
      pos = if backward { pos - 1 } else { pos + 1 };
      self.scanned = pos;
      std::mem::swap(&mut clist, &mut nlist);
      let seed = match mode {
        Mode::Search => matched.is_none(),
        Mode::Anchored => false,
        Mode::Oracle => true,
      };
      if seed && skipping && clist.is_empty() {
        while pos < n && !self.first_matches(pos) {
          pos += 1;
        }
        if pos == n {
          break;
        }
        self.generation += 1;
      }
      if seed {
        let blank = self.blank_slots();
        self.add(&mut clist, entry, true, blank, pos, oracle_mode);
      }
      if clist.is_empty() && !seed {
        break;
      }
    }
    for mut list in [clist, nlist] {
      self.pool.extend(list.drain(..).map(|t| t.slots));
      self.lists.push(list);
    }
    matched
  }

  fn blank_slots(&mut self) -> Box<[usize]> {
    match self.pool.pop() {
      Some(mut b) => {
        b.fill(NONE);
        b
      }
      None => vec![NONE; self.pike.slots].into_boxed_slice(),
    }
  }

  /// The first match at or after `from`, as capture slots (2 per group, NONE when unset).
  pub fn exec(&mut self, from: usize, sticky: bool) -> Option<Vec<usize>> {
    let mode = if sticky { Mode::Anchored } else { Mode::Search };
    self.scanned = from;
    let found = self.simulate_to(self.pike.prog.start, false, from, usize::MAX, mode, None);
    if self.reach.is_empty() {
      let end = found.as_ref().map(|c| c[1]).unwrap_or(self.s.len());
      if self.scanned > end + LAZY_GAP {
        self.build_reach();
      }
    }
    let slots = found?;
    let mut caps = slots.to_vec();
    self.pool.push(slots);
    self.reconstruct(&mut caps, 0, self.pike.prog.looks.len() as u32, true);
    caps.truncate(self.pike.prog.groups as usize * 2);
    Some(caps)
  }

  /// The match that starts at `start` and ends at `stop`, which a DFA has already found, with its
  /// captures. For patterns without lookarounds.
  pub fn exec_span(&mut self, start: usize, stop: usize) -> Option<Vec<usize>> {
    let found = self.simulate_to(self.pike.prog.start, false, start, stop, Mode::Anchored, None)?;
    let mut caps = found.to_vec();
    self.pool.push(found);
    caps.truncate(self.pike.prog.groups as usize * 2);
    Some(caps)
  }

  /// Fills in the captures of positive lookarounds the winning path used, by rerunning each body where it was last used.
  fn reconstruct(&mut self, caps: &mut [usize], l0: u32, l1: u32, outermost: bool) {
    let mut id = l0;
    while id < l1 {
      let info = self.pike.prog.looks[id as usize].clone();
      let at = caps[self.look_slot(id)];
      if (outermost || at != NONE) && at != NONE && !info.negate && info.groups.0 < info.groups.1 {
        if let Some(inner) = self.simulate_to(info.body, info.behind, at, usize::MAX, Mode::Anchored, None) {
          let mut inner = inner.to_vec();
          self.reconstruct(&mut inner, info.inner.0, info.inner.1, false);
          for g in info.groups.0..info.groups.1 {
            caps[g as usize * 2] = inner[g as usize * 2];
            caps[g as usize * 2 + 1] = inner[g as usize * 2 + 1];
          }
        }
      }
      // skip the lookarounds nested inside this one; they are handled by its own rerun
      id = info.inner.1.max(id + 1);
    }
  }
}
