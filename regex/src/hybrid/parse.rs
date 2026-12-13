//! ECMAScript pattern syntax, with the Annex B forms a pattern without `u` or `v` allows.
//!
//! Without `u` or `v` a pattern and its subject are UTF-16 code units; with either they are code
//! points. Case-insensitive characters and classes are closed over their case variants here, so a
//! node already holds every unit it accepts and the engines never fold.

use super::fold;
use super::set::{self, Ranges};

#[derive(Clone, Debug)]
pub enum Node {
  Empty,
  Char(u32),
  /// `.`, with whether it takes line terminators.
  Any(bool),
  Set(Set),
  /// `^`, with whether it also holds after a line terminator.
  LineStart(bool),
  /// `$`, with whether it also holds before a line terminator.
  LineEnd(bool),
  /// `\b` or, negated, `\B`, with whether ſ and U+212A count as word characters.
  WordB { negate: bool, wide: bool },
  Group(Box<Node>, Option<u32>),
  Concat(Vec<Node>),
  Alt(Vec<Node>),
  Repeat { node: Box<Node>, min: u32, max: Option<u32>, greedy: bool },
  Look { node: Box<Node>, behind: bool, negate: bool, id: u32 },
  /// A backreference to whichever of these groups took part; more than one under duplicate names.
  Backref { groups: Vec<u32>, icase: bool, unicode: bool },
}

#[derive(Clone, Debug)]
pub struct Set {
  pub ranges: Ranges,
  pub negate: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
  pub icase: bool,
  pub multiline: bool,
  pub dotall: bool,
  /// `u` or `v`.
  pub unicode: bool,
  /// `v`.
  pub sets: bool,
}

impl Flags {
  pub fn parse(flags: &str) -> Result<Flags, String> {
    let mut f = Flags::default();
    for c in flags.chars() {
      let seen = match c {
        'i' => std::mem::replace(&mut f.icase, true),
        'm' => std::mem::replace(&mut f.multiline, true),
        's' => std::mem::replace(&mut f.dotall, true),
        'u' => std::mem::replace(&mut f.unicode, true) && !f.sets,
        'v' => {
          let seen = f.sets;
          f.sets = true;
          f.unicode = true;
          seen
        }
        'd' | 'g' | 'y' => false,
        other => return Err(format!("the flag `{other}`")),
      };
      if seen {
        return Err(format!("the flag `{c}` given twice"));
      }
    }
    if flags.contains('u') && flags.contains('v') {
      return Err("the flags `u` and `v` together".into());
    }
    Ok(f)
  }
}

pub struct Pattern {
  pub node: Node,
  /// Capture groups counting the whole match as group 0.
  pub groups: u32,
  pub looks: u32,
  pub flags: Flags,
  /// Each group name with the groups that carry it, in the order the names first appear.
  pub names: Vec<(String, Vec<u32>)>,
}

/// The most times a counted repetition is written out; past it the pattern is refused.
const MAX_REPEAT: u32 = 100_000;

pub fn parse(src: &str, flags: &str) -> Result<Pattern, String> {
  let flags = Flags::parse(flags)?;
  let s: Vec<u32> = if flags.unicode { src.chars().map(|c| c as u32).collect() } else { src.encode_utf16().map(u32::from).collect() };
  let (total, has_names) = count_groups(&s, flags.sets);
  let mut p = Parser { s, i: 0, groups: 0, looks: 0, total, has_names, flags, names: Vec::new(), refs: Vec::new(), path: Vec::new(), disjunctions: 0, named_paths: Vec::new() };
  let node = p.alternation()?;
  if p.i != p.s.len() {
    return Err(match p.peek() {
      Some(c) if c == ')' as u32 => "an unmatched `)`".into(),
      _ => "a pattern JavaScript would not compile".into(),
    });
  }
  for name in &p.refs {
    if !p.names.iter().any(|(n, _)| n == name) {
      return Err(format!("a backreference to `{name}`, which no group is named"));
    }
  }
  let mut node = node;
  resolve_names(&mut node, &p.refs, &p.names);
  Ok(Pattern { node, groups: p.groups + 1, looks: p.looks, flags, names: p.names })
}

/// Named backreferences are parsed before every group is known; each holds its name's index in
/// `refs` encoded as `u32::MAX - index` until here.
fn resolve_names(n: &mut Node, refs: &[String], names: &[(String, Vec<u32>)]) {
  match n {
    Node::Backref { groups, .. } if groups.len() == 1 && groups[0] > u32::MAX - refs.len() as u32 => {
      let name = &refs[(u32::MAX - groups[0]) as usize];
      *groups = names.iter().find(|(n, _)| n == name).map(|(_, g)| g.clone()).unwrap_or_default();
    }
    Node::Group(inner, _) | Node::Repeat { node: inner, .. } | Node::Look { node: inner, .. } => resolve_names(inner, refs, names),
    Node::Concat(items) | Node::Alt(items) => items.iter_mut().for_each(|i| resolve_names(i, refs, names)),
    _ => {}
  }
}

/// The capture groups the pattern opens and whether any is named, so `\10` and `\k` read as the
/// pattern means them before the groups after them are parsed.
fn count_groups(s: &[u32], sets: bool) -> (u32, bool) {
  let (mut i, mut n, mut depth, mut named) = (0, 0, 0u32, false);
  let at = |k: usize, c: char| s.get(k) == Some(&(c as u32));
  while i < s.len() {
    let c = s[i];
    if c == '\\' as u32 {
      i += 2;
      continue;
    }
    if c == '[' as u32 && (depth == 0 || sets) {
      depth += 1;
    } else if c == ']' as u32 && depth > 0 {
      depth -= 1;
    } else if c == '(' as u32 && depth == 0 {
      if !at(i + 1, '?') {
        n += 1;
      } else if at(i + 2, '<') && !at(i + 3, '=') && !at(i + 3, '!') {
        n += 1;
        named = true;
      }
    }
    i += 1;
  }
  (n, named)
}

fn is_syntax(c: u32) -> bool {
  matches!(char::from_u32(c), Some('^' | '$' | '\\' | '.' | '*' | '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '|'))
}

struct Parser {
  s: Vec<u32>,
  i: usize,
  groups: u32,
  looks: u32,
  total: u32,
  has_names: bool,
  /// The flags in force here; a modifier group changes them for its body.
  flags: Flags,
  names: Vec<(String, Vec<u32>)>,
  refs: Vec<String>,
  /// The alternatives the cursor stands in, outermost first: each disjunction's number and the branch.
  path: Vec<(u32, u32)>,
  disjunctions: u32,
  /// Where each named group stands, to refuse a name used twice in one alternative.
  named_paths: Vec<(String, Vec<(u32, u32)>)>,
}

enum ClassAtom {
  Char(u32),
  Set(Ranges),
}

/// A v-mode class operand: characters and the strings `\q{...}` adds.
struct ClassSet {
  ranges: Ranges,
  strings: Vec<Vec<u32>>,
}

impl Parser {
  fn peek(&self) -> Option<u32> {
    self.s.get(self.i).copied()
  }

  fn is(&self, c: char) -> bool {
    self.peek() == Some(c as u32)
  }

  fn at(&self, text: &str) -> bool {
    text.chars().enumerate().all(|(k, c)| self.s.get(self.i + k) == Some(&(c as u32)))
  }

  fn eat(&mut self, c: char) -> bool {
    let hit = self.is(c);
    if hit {
      self.i += 1;
    }
    hit
  }

  fn alternation(&mut self) -> Result<Node, String> {
    let id = self.disjunctions;
    self.disjunctions += 1;
    self.path.push((id, 0));
    let mut alts = vec![self.concat()];
    while alts.last().is_some_and(|a| a.is_ok()) && self.eat('|') {
      self.path.last_mut().expect("pushed").1 += 1;
      alts.push(self.concat());
    }
    self.path.pop();
    let mut alts = alts.into_iter().collect::<Result<Vec<_>, _>>()?;
    Ok(if alts.len() == 1 { alts.pop().expect("one") } else { Node::Alt(alts) })
  }

  fn concat(&mut self) -> Result<Node, String> {
    let mut items = Vec::new();
    while let Some(c) = self.peek() {
      if c == '|' as u32 || c == ')' as u32 {
        break;
      }
      items.push(self.term()?);
    }
    Ok(match items.len() {
      0 => Node::Empty,
      1 => items.pop().expect("one"),
      _ => Node::Concat(items),
    })
  }

  fn term(&mut self) -> Result<Node, String> {
    let atom = self.atom()?;
    let quantifiable = match &atom {
      Node::LineStart(_) | Node::LineEnd(_) | Node::WordB { .. } => false,
      Node::Look { behind: true, .. } => false,
      Node::Look { behind: false, .. } => !self.flags.unicode,
      _ => true,
    };
    let Some((min, max)) = self.quantifier()? else { return Ok(atom) };
    if !quantifiable {
      return Err("a quantifier with nothing to repeat".into());
    }
    let greedy = !self.eat('?');
    if min > MAX_REPEAT || max.is_some_and(|m| m > MAX_REPEAT) {
      return Err(format!("a repetition count over {MAX_REPEAT}"));
    }
    Ok(Node::Repeat { node: Box::new(atom), min, max, greedy })
  }

  fn quantifier(&mut self) -> Result<Option<(u32, Option<u32>)>, String> {
    let found = match self.peek().and_then(char::from_u32) {
      Some('*') => Some((0, None)),
      Some('+') => Some((1, None)),
      Some('?') => Some((0, Some(1))),
      Some('{') => match self.braces() {
        Some((min, max, len)) => {
          if max.is_some_and(|m| m < min) {
            return Err("a repetition count whose numbers are out of order".into());
          }
          self.i += len - 1;
          Some((min, max))
        }
        None => None,
      },
      _ => None,
    };
    if found.is_some() {
      self.i += 1;
    }
    Ok(found)
  }

  /// `{n}`, `{n,}` or `{n,m}` at the cursor, with its length; a count too large to hold reads as `u32::MAX`.
  fn braces(&self) -> Option<(u32, Option<u32>, usize)> {
    let mut j = self.i + 1;
    let num = |j: &mut usize| -> Option<u32> {
      let start = *j;
      let mut v: u64 = 0;
      while let Some(d) = self.s.get(*j).and_then(|&c| char::from_u32(c)).and_then(|c| c.to_digit(10)) {
        v = (v * 10 + d as u64).min(u32::MAX as u64);
        *j += 1;
      }
      (*j > start).then_some(v as u32)
    };
    let min = num(&mut j)?;
    let max = if self.s.get(j) == Some(&(',' as u32)) {
      j += 1;
      if self.s.get(j) == Some(&('}' as u32)) { None } else { Some(num(&mut j)?) }
    } else {
      Some(min)
    };
    (self.s.get(j) == Some(&('}' as u32))).then_some((min, max, j + 1 - self.i))
  }

  fn char_node(&self, c: u32) -> Node {
    if !self.flags.icase {
      return Node::Char(c);
    }
    let closed = fold::close(&set::single(c), self.flags.unicode);
    if closed.len() == 1 && closed[0].0 == closed[0].1 { Node::Char(closed[0].0) } else { Node::Set(Set { ranges: closed, negate: false }) }
  }

  fn set_node(&self, ranges: Ranges, negate: bool) -> Node {
    let ranges = if self.flags.icase { fold::close(&ranges, self.flags.unicode) } else { set::normalize(ranges) };
    Node::Set(Set { ranges, negate })
  }

  fn atom(&mut self) -> Result<Node, String> {
    let c = self.peek().ok_or("a pattern that ends too soon")?;
    self.i += 1;
    let flags = self.flags;
    Ok(match char::from_u32(c) {
      Some('^') => Node::LineStart(flags.multiline),
      Some('$') => Node::LineEnd(flags.multiline),
      Some('.') => Node::Any(flags.dotall),
      Some('[') => self.class()?,
      Some('\\') => self.escape()?,
      Some('(') => self.group()?,
      Some('*' | '+' | '?') => return Err("a quantifier with nothing to repeat".into()),
      Some('{') => {
        self.i -= 1;
        if self.braces().is_some() {
          return Err("a quantifier with nothing to repeat".into());
        }
        self.i += 1;
        if flags.unicode {
          return Err("a lone `{`, which `u` and `v` refuse".into());
        }
        self.char_node(c)
      }
      Some('}' | ']') if flags.unicode => return Err(format!("a lone `{}`, which `u` and `v` refuse", char::from_u32(c).expect("ascii"))),
      Some(')') => return Err("an unmatched `)`".into()),
      _ => self.char_node(c),
    })
  }

  fn group_name(&mut self) -> Result<String, String> {
    let mut name = String::new();
    loop {
      let c = self.peek().ok_or("an unterminated group name")?;
      self.i += 1;
      if c == '>' as u32 {
        break;
      }
      let c = if c == '\\' as u32 {
        if !self.eat('u') {
          return Err("an escape in a group name other than `\\u`".into());
        }
        self.unicode_escape(true)?.ok_or("an invalid `\\u` in a group name")?
      } else if (0xD800..0xDC00).contains(&c) && self.peek().is_some_and(|d| (0xDC00..0xE000).contains(&d)) {
        let lo = self.peek().expect("checked");
        self.i += 1;
        0x10000 + ((c - 0xD800) << 10) + (lo - 0xDC00)
      } else {
        c
      };
      let ch = char::from_u32(c).ok_or("a group name with a lone surrogate")?;
      let ok = if name.is_empty() { ch == '$' || ch == '_' || ch.is_alphabetic() } else { ch == '$' || ch == '_' || ch == '\u{200C}' || ch == '\u{200D}' || ch.is_alphanumeric() };
      if !ok {
        return Err(format!("`{ch}` in a group name"));
      }
      name.push(ch);
    }
    if name.is_empty() {
      return Err("an empty group name".into());
    }
    Ok(name)
  }

  fn group(&mut self) -> Result<Node, String> {
    let look = if self.at("?=") {
      Some((false, false, 2))
    } else if self.at("?!") {
      Some((false, true, 2))
    } else if self.at("?<=") {
      Some((true, false, 3))
    } else if self.at("?<!") {
      Some((true, true, 3))
    } else {
      None
    };
    let node = if let Some((behind, negate, len)) = look {
      self.i += len;
      let id = self.looks;
      self.looks += 1;
      let body = self.alternation()?;
      Node::Look { node: Box::new(body), behind, negate, id }
    } else if self.at("?:") {
      self.i += 2;
      Node::Group(Box::new(self.alternation()?), None)
    } else if self.at("?<") {
      self.i += 2;
      let name = self.group_name()?;
      for (other, path) in &self.named_paths {
        let apart = path.iter().any(|(id, branch)| self.path.iter().any(|(id2, branch2)| id == id2 && branch != branch2));
        if *other == name && !apart {
          return Err(format!("the group name `{name}` twice in one alternative"));
        }
      }
      self.named_paths.push((name.clone(), self.path.clone()));
      self.groups += 1;
      let g = self.groups;
      match self.names.iter_mut().find(|(n, _)| *n == name) {
        Some((_, groups)) => groups.push(g),
        None => self.names.push((name, vec![g])),
      }
      Node::Group(Box::new(self.alternation()?), Some(g))
    } else if self.is('?') {
      self.i += 1;
      self.modified()?
    } else {
      self.groups += 1;
      let g = self.groups;
      Node::Group(Box::new(self.alternation()?), Some(g))
    };
    if !self.eat(')') {
      return Err("an unterminated group".into());
    }
    Ok(node)
  }

  /// `(?ims-ims:...)`: the body with the flags it names turned on or off.
  fn modified(&mut self) -> Result<Node, String> {
    let mut on = Vec::new();
    let mut off = Vec::new();
    let mut removing = false;
    loop {
      let c = self.peek().and_then(char::from_u32).ok_or("an unterminated group")?;
      self.i += 1;
      match c {
        ':' => break,
        '-' if !removing => removing = true,
        'i' | 'm' | 's' => {
          if on.contains(&c) || off.contains(&c) {
            return Err(format!("the modifier `{c}` given twice"));
          }
          if removing { off.push(c) } else { on.push(c) }
        }
        _ => return Err("a group syntax JavaScript would not compile".into()),
      }
    }
    if on.is_empty() && off.is_empty() && removing {
      return Err("a modifier group that changes nothing".into());
    }
    let saved = self.flags;
    for (list, value) in [(&on, true), (&off, false)] {
      for c in list {
        match c {
          'i' => self.flags.icase = value,
          'm' => self.flags.multiline = value,
          _ => self.flags.dotall = value,
        }
      }
    }
    let body = self.alternation();
    self.flags = saved;
    Ok(Node::Group(Box::new(body?), None))
  }

  fn escape(&mut self) -> Result<Node, String> {
    let c = self.peek().ok_or("a `\\` at the end of the pattern")?;
    self.i += 1;
    let flags = self.flags;
    Ok(match char::from_u32(c) {
      Some('b') => Node::WordB { negate: false, wide: flags.unicode && flags.icase },
      Some('B') => Node::WordB { negate: true, wide: flags.unicode && flags.icase },
      Some(e @ ('d' | 'D' | 'w' | 'W' | 's' | 'S')) => {
        let (ranges, negate) = self.class_escape(e);
        self.set_node(ranges, negate)
      }
      Some(e @ ('p' | 'P')) if flags.unicode => {
        let (ranges, negate) = self.property(e == 'P')?;
        self.set_node(ranges, negate)
      }
      Some('k') if flags.unicode || self.has_names => {
        if !self.eat('<') {
          return Err("a `\\k` without a group name".into());
        }
        let name = self.group_name()?;
        let k = match self.refs.iter().position(|r| *r == name) {
          Some(k) => k,
          None => {
            self.refs.push(name);
            self.refs.len() - 1
          }
        };
        Node::Backref { groups: vec![u32::MAX - k as u32], icase: flags.icase, unicode: flags.unicode }
      }
      Some('1'..='9') => {
        let start = self.i - 1;
        let mut n: u64 = 0;
        let mut j = start;
        while let Some(d) = self.s.get(j).and_then(|&c| char::from_u32(c)).and_then(|c| c.to_digit(10)) {
          n = (n * 10 + d as u64).min(u32::MAX as u64);
          j += 1;
        }
        if n as u32 <= self.total {
          self.i = j;
          Node::Backref { groups: vec![n as u32], icase: flags.icase, unicode: flags.unicode }
        } else if flags.unicode {
          return Err(format!("a backreference to group {n}, which the pattern does not have"));
        } else if c >= '8' as u32 {
          self.char_node(c)
        } else {
          self.i = start;
          let v = self.legacy_octal();
          self.char_node(v)
        }
      }
      _ => {
        let ch = self.char_escape(c, false)?;
        match ch {
          Some(ch) => self.char_node(ch),
          None => {
            self.i -= 1;
            self.char_node('\\' as u32)
          }
        }
      }
    })
  }

  /// An escape that stands for one character, the cursor past `c`; `None` for `\c` not followed by
  /// a control letter outside `u` and `v`, which is a literal backslash.
  fn char_escape(&mut self, c: u32, in_class: bool) -> Result<Option<u32>, String> {
    let unicode = self.flags.unicode;
    let Some(ch) = char::from_u32(c) else { return Ok(Some(c)) };
    Ok(Some(match ch {
      'n' => 0x0A,
      'r' => 0x0D,
      't' => 0x09,
      'f' => 0x0C,
      'v' => 0x0B,
      '0' if !self.peek().and_then(char::from_u32).is_some_and(|d| d.is_ascii_digit()) => 0,
      '0'..='7' if !unicode => {
        self.i -= 1;
        self.legacy_octal()
      }
      '8' | '9' if !unicode => c,
      'c' => {
        let next = self.peek().and_then(char::from_u32);
        match next {
          Some(l) if l.is_ascii_alphabetic() => {
            self.i += 1;
            l as u32 % 32
          }
          Some(d) if in_class && !unicode && (d.is_ascii_digit() || d == '_') => {
            self.i += 1;
            d as u32 % 32
          }
          _ if unicode => return Err("a `\\c` without a control letter".into()),
          _ => return Ok(None),
        }
      }
      'x' => {
        let hex = self.hex(2);
        match hex {
          Some(v) => {
            self.i += 2;
            v
          }
          None if unicode => return Err("a `\\x` without two hex digits".into()),
          None => c,
        }
      }
      'u' => match self.unicode_escape(unicode)? {
        Some(v) => v,
        None if unicode => return Err("a `\\u` JavaScript would not compile".into()),
        None => c,
      },
      '-' if in_class && unicode => c,
      _ if unicode && !is_syntax(c) && c != '/' as u32 => return Err(format!("the escape `\\{ch}`, which `u` and `v` refuse")),
      'k' if !unicode && self.has_names => return Err("a `\\k` without a group name".into()),
      _ => c,
    }))
  }

  fn hex(&self, len: usize) -> Option<u32> {
    let digits = self.s.get(self.i..self.i + len)?;
    let mut v = 0;
    for &d in digits {
      v = v * 16 + char::from_u32(d)?.to_digit(16)?;
    }
    Some(v)
  }

  /// `\uXXXX`, a surrogate pair of them under `u` or `v`, or `\u{...}` under `u` or `v`; the cursor
  /// is past the `u`.
  fn unicode_escape(&mut self, unicode: bool) -> Result<Option<u32>, String> {
    if unicode && self.is('{') {
      let mut j = self.i + 1;
      let mut v: u32 = 0;
      while let Some(d) = self.s.get(j).and_then(|&c| char::from_u32(c)).and_then(|c| c.to_digit(16)) {
        v = v.saturating_mul(16).saturating_add(d);
        j += 1;
      }
      if j == self.i + 1 || self.s.get(j) != Some(&('}' as u32)) || v > 0x10FFFF {
        return Err("a `\\u{...}` JavaScript would not compile".into());
      }
      self.i = j + 1;
      return Ok(Some(v));
    }
    let Some(v) = self.hex(4) else { return Ok(None) };
    self.i += 4;
    if unicode && (0xD800..0xDC00).contains(&v) && self.at("\\u") {
      self.i += 2;
      match self.hex(4) {
        Some(lo) if (0xDC00..0xE000).contains(&lo) => {
          self.i += 4;
          return Ok(Some(0x10000 + ((v - 0xD800) << 10) + (lo - 0xDC00)));
        }
        _ => self.i -= 2,
      }
    }
    Ok(Some(v))
  }

  /// Annex B's `\0` to `\377`, from the first octal digit at the cursor.
  fn legacy_octal(&mut self) -> u32 {
    let digit = |p: &Self| p.peek().and_then(char::from_u32).and_then(|c| c.to_digit(8));
    let first = digit(self).expect("an octal digit");
    self.i += 1;
    let mut v = first;
    let most = if first <= 3 { 3 } else { 2 };
    for _ in 1..most {
      match digit(self) {
        Some(d) => {
          v = v * 8 + d;
          self.i += 1;
        }
        None => break,
      }
    }
    v
  }

  fn class_escape(&self, c: char) -> (Ranges, bool) {
    let flags = self.flags;
    let ranges = match c.to_ascii_lowercase() {
      'd' => set::DIGIT.to_vec(),
      'w' if flags.unicode && flags.icase => set::WORD_WIDE.to_vec(),
      'w' => set::WORD.to_vec(),
      _ => set::SPACE.to_vec(),
    };
    (ranges, c.is_ascii_uppercase())
  }

  /// `\p{...}` or `\P{...}` under `u` or `v`, the cursor past the `p`.
  fn property(&mut self, negate: bool) -> Result<(Ranges, bool), String> {
    if !self.eat('{') {
      return Err("a `\\p` without a property".into());
    }
    let start = self.i;
    while self.peek().is_some_and(|c| c != '}' as u32) {
      self.i += 1;
    }
    if !self.eat('}') {
      return Err("an unterminated `\\p{`".into());
    }
    let text: String = self.s[start..self.i - 1].iter().filter_map(|&c| char::from_u32(c)).collect();
    Ok((fold::property(&text)?, negate))
  }

  fn class(&mut self) -> Result<Node, String> {
    if self.flags.sets {
      let negate = self.eat('^');
      let set = self.class_set_expression()?;
      if negate && !set.strings.is_empty() {
        return Err("a negated class that holds strings".into());
      }
      return Ok(self.class_node(set, negate));
    }
    let negate = self.eat('^');
    let mut ranges = Vec::new();
    loop {
      let c = self.peek().ok_or("an unterminated class")?;
      self.i += 1;
      if c == ']' as u32 {
        break;
      }
      let lo = match self.class_atom(c)? {
        ClassAtom::Set(set) => {
          if self.flags.unicode && self.is('-') && self.s.get(self.i + 1).is_some_and(|&c| c != ']' as u32) {
            return Err("a class range with a class escape at one end".into());
          }
          ranges.extend(set);
          continue;
        }
        ClassAtom::Char(ch) => ch,
      };
      if self.is('-') && self.s.get(self.i + 1).is_some_and(|&c| c != ']' as u32) {
        self.i += 1;
        let c2 = self.peek().ok_or("an unterminated class")?;
        self.i += 1;
        match self.class_atom(c2)? {
          ClassAtom::Char(hi) => {
            if hi < lo {
              return Err("a class range out of order".into());
            }
            ranges.push((lo, hi));
          }
          ClassAtom::Set(set) => {
            if self.flags.unicode {
              return Err("a class range with a class escape at one end".into());
            }
            ranges.push((lo, lo));
            ranges.push(('-' as u32, '-' as u32));
            ranges.extend(set);
          }
        }
      } else {
        ranges.push((lo, lo));
      }
    }
    Ok(self.set_node(ranges, negate))
  }

  fn class_atom(&mut self, c: u32) -> Result<ClassAtom, String> {
    if c != '\\' as u32 {
      return Ok(ClassAtom::Char(c));
    }
    let e = self.peek().ok_or("a `\\` at the end of the pattern")?;
    self.i += 1;
    Ok(match char::from_u32(e) {
      Some(k @ ('d' | 'D' | 'w' | 'W' | 's' | 'S')) => {
        let (set, negate) = self.class_escape(k);
        ClassAtom::Set(if negate { set::complement(&set, self.max()) } else { set })
      }
      Some(k @ ('p' | 'P')) if self.flags.unicode => {
        let (set, negate) = self.property(k == 'P')?;
        ClassAtom::Set(if negate { set::complement(&set, self.max()) } else { set })
      }
      Some('b') => ClassAtom::Char(8),
      Some('B') if self.flags.unicode => return Err("`\\B` in a class".into()),
      Some('1'..='9') if self.flags.unicode => return Err("a backreference in a class".into()),
      Some('k') if !self.flags.unicode => ClassAtom::Char(e),
      _ => match self.char_escape(e, true)? {
        Some(ch) => ClassAtom::Char(ch),
        None => {
          self.i -= 1;
          ClassAtom::Char('\\' as u32)
        }
      },
    })
  }

  fn max(&self) -> u32 {
    if self.flags.unicode { 0x10FFFF } else { 0xFFFF }
  }

  /// A v-mode class's members as a node: the strings longest first, then the characters.
  fn class_node(&self, mut set: ClassSet, negate: bool) -> Node {
    let chars = self.set_node(set.ranges, negate);
    if set.strings.is_empty() {
      return chars;
    }
    set.strings.sort_by_key(|s| std::cmp::Reverse(s.len()));
    set.strings.dedup();
    let mut alts: Vec<Node> = set.strings.iter().map(|s| Node::Concat(s.iter().map(|&c| self.char_node(c)).collect())).collect();
    if let Node::Set(s) = &chars
      && !s.ranges.is_empty()
    {
      alts.push(chars);
    }
    Node::Group(Box::new(Node::Alt(alts)), None)
  }

  /// The body of a v-mode class up to and past its `]`: a union, an intersection or a difference.
  fn class_set_expression(&mut self) -> Result<ClassSet, String> {
    if self.eat(']') {
      return Ok(ClassSet { ranges: Vec::new(), strings: Vec::new() });
    }
    let first = self.class_set_member()?;
    let op = if self.at("&&") {
      Some(true)
    } else if self.at("--") {
      Some(false)
    } else {
      None
    };
    if let Some(and) = op {
      let mut acc = first;
      while self.at(if and { "&&" } else { "--" }) {
        self.i += 2;
        let rhs = self.class_set_operand()?;
        acc = if and {
          if !acc.strings.is_empty() || !rhs.strings.is_empty() {
            return Err("strings in a class intersection".into());
          }
          ClassSet { ranges: set::intersect(&acc.ranges, &rhs.ranges), strings: Vec::new() }
        } else {
          ClassSet { ranges: set::subtract(&acc.ranges, &rhs.ranges), strings: acc.strings.into_iter().filter(|s| !rhs.strings.contains(s)).collect() }
        };
      }
      if !self.eat(']') {
        return Err("a class that mixes its operators".into());
      }
      return Ok(acc);
    }
    let mut acc = first;
    loop {
      if self.eat(']') {
        return Ok(acc);
      }
      if self.at("&&") || self.at("--") {
        return Err("a class that mixes a union with an operator".into());
      }
      let next = self.class_set_member()?;
      acc.ranges = set::union(&acc.ranges, &next.ranges);
      acc.strings.extend(next.strings);
    }
  }

  /// An operand of a union, which may be a range.
  fn class_set_member(&mut self) -> Result<ClassSet, String> {
    let operand = self.class_set_operand()?;
    if !self.is('-') || self.at("--") {
      return Ok(operand);
    }
    self.i += 1;
    let lo = single(&operand).ok_or("a class range with a set at one end")?;
    let hi = single(&self.class_set_operand()?).ok_or("a class range with a set at one end")?;
    if hi < lo {
      return Err("a class range out of order".into());
    }
    Ok(ClassSet { ranges: vec![(lo, hi)], strings: Vec::new() })
  }

  fn class_set_operand(&mut self) -> Result<ClassSet, String> {
    let c = self.peek().ok_or("an unterminated class")?;
    self.i += 1;
    let chars = |r: Ranges| ClassSet { ranges: r, strings: Vec::new() };
    if c == '[' as u32 {
      let negate = self.eat('^');
      let inner = self.class_set_expression()?;
      if negate {
        if !inner.strings.is_empty() {
          return Err("a negated class that holds strings".into());
        }
        return Ok(chars(set::complement(&inner.ranges, 0x10FFFF)));
      }
      return Ok(inner);
    }
    if c == '\\' as u32 {
      let e = self.peek().ok_or("a `\\` at the end of the pattern")?;
      if e == 'q' as u32 && self.s.get(self.i + 1) == Some(&('{' as u32)) {
        self.i += 2;
        let mut out = ClassSet { ranges: Vec::new(), strings: Vec::new() };
        let mut current = Vec::new();
        loop {
          let c = self.peek().ok_or("an unterminated `\\q{`")?;
          self.i += 1;
          if c == '}' as u32 || c == '|' as u32 {
            if current.len() == 1 {
              out.ranges = set::union(&out.ranges, &set::single(current[0]));
            } else {
              out.strings.push(std::mem::take(&mut current));
            }
            current.clear();
            if c == '}' as u32 {
              break;
            }
            continue;
          }
          if c == '\\' as u32 {
            let e = self.peek().ok_or("a `\\` at the end of the pattern")?;
            self.i += 1;
            current.push(self.char_escape(e, true)?.ok_or("a `\\c` without a control letter")?);
          } else {
            current.push(c);
          }
        }
        return Ok(out);
      }
      return Ok(match self.class_atom(c)? {
        ClassAtom::Char(ch) => chars(set::single(ch)),
        ClassAtom::Set(r) => chars(set::normalize(r)),
      });
    }
    let reserved = matches!(char::from_u32(c), Some('(' | ')' | '{' | '}' | '/' | '|'))
      || (c == '-' as u32)
      || ["&&", "!!", "##", "$$", "%%", "**", "++", ",,", "..", "::", ";;", "<<", "==", ">>", "??", "@@", "^^", "``", "~~"].iter().any(|p| {
        let mut it = p.chars();
        let (a, b) = (it.next().expect("two"), it.next().expect("two"));
        c == a as u32 && self.peek() == Some(b as u32)
      });
    if reserved {
      return Err(format!("`{}` unescaped in a `v` class", char::from_u32(c).unwrap_or('?')));
    }
    Ok(chars(set::single(c)))
  }
}

fn single(set: &ClassSet) -> Option<u32> {
  match (set.ranges.as_slice(), set.strings.is_empty()) {
    ([(a, b)], true) if a == b => Some(*a),
    _ => None,
  }
}
