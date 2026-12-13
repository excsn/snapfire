//! The linear tier as one engine. On an ASCII subject a forward DFA finds where the leftmost-first
//! match ends and a reverse DFA where it starts; the PikeVM then runs only over that span, and only
//! when the pattern has capture groups beyond the whole match. A pattern a DFA cannot run, a subject
//! that is not ASCII, or a walk over every match where the forward DFA scans far past each match
//! goes to the PikeVM, which stops scanning ahead once it has a table of where a match can still end.

use parking_lot::Mutex;

use super::compile::{Prog, Unit};
use super::dfa::Dfa;
use super::pike::{Pike, Run};

/// How far past a match the forward DFA may scan before the rest of the subject goes to the PikeVM.
const OVERSCAN: usize = 64;

pub struct Meta {
  pike: Pike,
  /// The forward and reverse DFAs as built so far, one pair per search running at once.
  dfas: Option<Mutex<Vec<(Dfa, Dfa)>>>,
  fresh: Option<(Dfa, Dfa)>,
}

impl Meta {
  /// None for a pattern with backreferences.
  pub fn new(prog: Prog, reverse: Prog) -> Option<Meta> {
    let fwd = Dfa::new(prog.clone(), false);
    let rev = if fwd.is_some() { Dfa::new(reverse, true) } else { None };
    let fresh = fwd.zip(rev);
    let pike = Pike::new(prog)?;
    Some(Meta { pike, dfas: fresh.as_ref().map(|_| Mutex::new(Vec::new())), fresh })
  }

  pub fn groups(&self) -> u32 {
    self.pike.prog().groups
  }

  pub fn on<'s, U: Unit>(&'s self, s: &'s [U], bytes: Option<&'s [u8]>) -> MetaRun<'s, U> {
    let bytes = bytes.filter(|b| b.len() == s.len());
    let dfas = match (bytes, &self.dfas, &self.fresh) {
      (Some(_), Some(pool), Some(fresh)) => Some(pool.lock().pop().unwrap_or_else(|| fresh.clone())),
      _ => None,
    };
    MetaRun { meta: self, bytes, dfas, run: self.pike.on(s) }
  }
}

pub struct MetaRun<'s, U: Unit> {
  meta: &'s Meta,
  bytes: Option<&'s [u8]>,
  /// The DFA pair this search holds; None once the search has handed the rest to the PikeVM.
  dfas: Option<(Dfa, Dfa)>,
  run: Run<'s, U>,
}

impl<U: Unit> MetaRun<'_, U> {
  pub fn exec(&mut self, from: usize, sticky: bool) -> Option<Vec<usize>> {
    if let (Some(b), Some((fwd, rev))) = (self.bytes, self.dfas.as_mut()) {
      match fwd.end(b, from, sticky) {
        Ok((None, _)) => return None,
        Ok((Some(end), scanned)) => {
          let overscanned = scanned > end + OVERSCAN;
          let start = if sticky { Ok(Some(from)) } else { rev.start(b, from, end) };
          if overscanned {
            self.hand_off();
          }
          if let Ok(Some(start)) = start {
            if self.meta.groups() <= 1 {
              return Some(vec![start, end]);
            }
            return self.run.exec_span(start, end);
          }
        }
        Err(_) => self.hand_off(),
      }
    }
    self.run.exec(from, sticky)
  }

  /// Gives the DFA pair back for later searches; the rest of this subject runs on the PikeVM.
  fn hand_off(&mut self) {
    if let (Some(pair), Some(pool)) = (self.dfas.take(), &self.meta.dfas) {
      pool.lock().push(pair);
    }
  }
}

impl<U: Unit> Drop for MetaRun<'_, U> {
  fn drop(&mut self) {
    self.hand_off();
  }
}
