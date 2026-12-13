//! A JavaScript pattern rewritten for the `regex` crate, whose engine runs in time linear in the subject, when the rewrite means exactly what JavaScript means. `None` leaves the pattern to the backtracking engine.
//!
//! Left to the backtracker: backreferences, lookaround, property escapes, `v` set notation, a quantified atom that can match empty, a capture inside a quantified group, a case-insensitive letter outside ASCII without `u`, and `\w` or `\b` under `i` with `u`. Each of those matches differently in the two engines or not at all in `regex`.

/// JavaScript's `\s`: WhiteSpace and LineTerminator.
const SPACE: &str = r"\t\n\x{B}\x{C}\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}";
/// What `.` does not match without `s`: the line terminators.
const TERMINATORS: &str = r"\n\r\x{2028}\x{2029}";

struct Flags {
  ignore_case: bool,
  multiline: bool,
  dot_all: bool,
  unicode: bool,
}

/// `pattern` under `flags` as `regex` syntax, when it means the same there.
pub(super) fn translate(pattern: &str, flags: &str) -> Option<String> {
  translate_lines(pattern, flags).map(|(rewritten, _)| rewritten)
}

/// `translate`, with whether the rewrite holds a line anchor: `^` or `$` under `m`. JavaScript ends a line at `\n`, `\r`, U+2028 and U+2029 and `regex` at `\n` alone, so such a rewrite means the same only over a subject holding none of the other three.
pub(super) fn translate_lines(pattern: &str, flags: &str) -> Option<(String, bool)> {
  if flags.contains('v') {
    return None;
  }
  let flags = Flags { ignore_case: flags.contains('i'), multiline: flags.contains('m'), dot_all: flags.contains('s'), unicode: flags.contains('u') };
  let chars: Vec<char> = pattern.chars().collect();
  if !flags.unicode && chars.iter().any(|c| *c > '\u{FFFF}') {
    return None;
  }
  let mut writer = Writer { chars: &chars, at: 0, flags, out: String::new(), lines: false };
  writer.alternation(0)?;
  (writer.at == chars.len()).then_some((writer.out, writer.lines))
}

struct Writer<'a> {
  chars: &'a [char],
  at: usize,
  flags: Flags,
  out: String,
  lines: bool,
}

/// What an atom just written is: whether it is or holds a capture group, whether it holds one inside a group of its own and whether it can match the empty string. JavaScript clears the captures inside a quantified atom at each repetition and fails a repetition that matches empty, which `regex` does neither of, so neither may be quantified.
#[derive(Clone, Copy)]
struct Atom {
  captures: bool,
  inner: bool,
  nullable: bool,
}

const PLAIN: Atom = Atom { captures: false, inner: false, nullable: false };
const ASSERTION: Atom = Atom { captures: false, inner: false, nullable: true };

impl Writer<'_> {
  fn peek(&self) -> Option<char> {
    self.chars.get(self.at).copied()
  }

  fn peek_at(&self, offset: usize) -> Option<char> {
    self.chars.get(self.at + offset).copied()
  }

  /// Alternatives up to a `)` at `depth` above zero or the end: whether any holds a capture, whether any can match empty.
  fn alternation(&mut self, depth: usize) -> Option<(bool, bool)> {
    let (mut captures, mut nullable) = self.sequence(depth)?;
    while self.peek() == Some('|') {
      self.at += 1;
      self.out.push('|');
      let (c, n) = self.sequence(depth)?;
      captures |= c;
      nullable |= n;
    }
    Some((captures, nullable))
  }

  fn sequence(&mut self, depth: usize) -> Option<(bool, bool)> {
    let mut captures = false;
    let mut nullable = true;
    loop {
      match self.peek() {
        None => return (depth == 0).then_some((captures, nullable)),
        Some('|') => return Some((captures, nullable)),
        Some(')') => return (depth > 0).then_some((captures, nullable)),
        Some(_) => {
          let atom = self.term(depth)?;
          captures |= atom.captures;
          nullable &= atom.nullable;
        }
      }
    }
  }

  /// One atom and the quantifier after it.
  fn term(&mut self, depth: usize) -> Option<Atom> {
    let start = self.out.len();
    let atom = self.atom(depth)?;
    let Some((min_zero, text)) = self.quantifier()? else { return Some(atom) };
    if atom.nullable || atom.inner {
      return None;
    }
    let atom_text = self.out.split_off(start);
    self.out.push_str("(?:");
    self.out.push_str(&atom_text);
    self.out.push(')');
    self.out.push_str(&text);
    Some(Atom { captures: atom.captures, inner: atom.captures, nullable: min_zero })
  }

  /// A quantifier at the cursor as `regex` syntax, with whether it allows zero repetitions. `Some(None)` when there is none. A `{` that is not a quantifier is a literal without `u`, which `atom` reads.
  fn quantifier(&mut self) -> Option<Option<(bool, String)>> {
    let (min_zero, mut text) = match self.peek() {
      Some('*') => (true, "*".to_owned()),
      Some('+') => (false, "+".to_owned()),
      Some('?') => (true, "?".to_owned()),
      Some('{') => match self.braces() {
        Some((min, max, len)) => {
          self.at += len - 1;
          let text = match max {
            Some(max) if max == min => format!("{{{min}}}"),
            Some(max) => format!("{{{min},{max}}}"),
            None => format!("{{{min},}}"),
          };
          (min == 0, text)
        }
        None => return Some(None),
      },
      _ => return Some(None),
    };
    self.at += 1;
    if self.peek() == Some('?') {
      self.at += 1;
      text.push('?');
    }
    if matches!(self.peek(), Some('*' | '+' | '?')) || (self.peek() == Some('{') && self.braces().is_some()) {
      return None;
    }
    Some(Some((min_zero, text)))
  }

  /// `{n}`, `{n,}` or `{n,m}` at the cursor: the bounds and the length.
  fn braces(&self) -> Option<(u32, Option<u32>, usize)> {
    let mut at = self.at + 1;
    let digits = |at: &mut usize| -> Option<u32> {
      let from = *at;
      while self.chars.get(*at).is_some_and(char::is_ascii_digit) {
        *at += 1;
      }
      (*at > from).then(|| self.chars[from..*at].iter().collect::<String>().parse().ok()).flatten()
    };
    let min = digits(&mut at)?;
    let max = match self.chars.get(at) {
      Some('}') => Some(min),
      Some(',') => {
        at += 1;
        if self.chars.get(at) == Some(&'}') { None } else { Some(digits(&mut at)?) }
      }
      _ => return None,
    };
    if self.chars.get(at) != Some(&'}') || max.is_some_and(|max| max < min) {
      return None;
    }
    Some((min, max, at + 1 - self.at))
  }

  fn atom(&mut self, depth: usize) -> Option<Atom> {
    let c = self.peek()?;
    if c == '{' && self.braces().is_some() {
      return None;
    }
    self.at += 1;
    match c {
      '^' | '$' => {
        if self.flags.multiline {
          self.lines = true;
          self.out.push_str(if c == '^' { "(?m:^)" } else { "(?m:$)" });
        } else {
          self.out.push_str(if c == '^' { r"\A" } else { r"\z" });
        }
        Some(ASSERTION)
      }
      '.' => {
        if self.flags.dot_all {
          self.out.push_str(r"[\x{0}-\x{10FFFF}]");
        } else {
          self.out.push_str(&format!("[^{TERMINATORS}]"));
        }
        Some(PLAIN)
      }
      '(' => self.group(depth),
      '[' => {
        self.class()?;
        Some(PLAIN)
      }
      '\\' => self.escape(),
      '*' | '+' | '?' | ')' | '|' => None,
      '{' | '}' | ']' if self.flags.unicode => None,
      other => {
        self.literal(other)?;
        Some(PLAIN)
      }
    }
  }

  fn group(&mut self, depth: usize) -> Option<Atom> {
    let capturing = if self.peek() == Some('?') {
      match (self.peek_at(1), self.peek_at(2)) {
        (Some(':'), _) => {
          self.at += 2;
          self.out.push_str("(?:");
          false
        }
        (Some('<'), Some(c)) if c != '=' && c != '!' => {
          self.at += 2;
          let from = self.at;
          while self.peek().is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
            self.at += 1;
          }
          if self.peek() != Some('>') || self.at == from || self.chars[from].is_ascii_digit() {
            return None;
          }
          let name: String = self.chars[from..self.at].iter().collect();
          self.at += 1;
          self.out.push_str(&format!("(?P<{name}>"));
          true
        }
        _ => return None,
      }
    } else {
      self.out.push('(');
      true
    };
    let (captures, nullable) = self.alternation(depth + 1)?;
    if self.peek() != Some(')') {
      return None;
    }
    self.at += 1;
    self.out.push(')');
    Some(Atom { captures: capturing || captures, inner: captures, nullable })
  }

  /// An escape outside a class.
  fn escape(&mut self) -> Option<Atom> {
    let c = self.peek()?;
    self.at += 1;
    match c {
      'b' | 'B' => {
        if self.flags.ignore_case && self.flags.unicode {
          return None;
        }
        self.out.push_str(if c == 'b' { r"(?-u:\b)" } else { r"(?-u:\B)" });
        Some(ASSERTION)
      }
      'd' | 'D' | 'w' | 'W' | 's' | 'S' => {
        let set = self.set_escape(c)?;
        self.out.push_str(&format!("[{}{set}]", if c.is_ascii_uppercase() { "^" } else { "" }));
        Some(PLAIN)
      }
      _ => {
        let ch = self.char_escape(c)?;
        self.literal(ch)?;
        Some(PLAIN)
      }
    }
  }

  /// The members of `\d`, `\w` or `\s` and their negations, for use inside a class.
  fn set_escape(&self, c: char) -> Option<&'static str> {
    match c.to_ascii_lowercase() {
      'd' => Some("0-9"),
      'w' if self.flags.ignore_case && self.flags.unicode => None,
      'w' => Some("A-Za-z0-9_"),
      's' => Some(SPACE),
      _ => None,
    }
  }

  /// The character an escape other than a class escape stands for.
  fn char_escape(&mut self, c: char) -> Option<char> {
    match c {
      't' => Some('\t'),
      'n' => Some('\n'),
      'v' => Some('\u{B}'),
      'f' => Some('\u{C}'),
      'r' => Some('\r'),
      '0' if !self.peek().is_some_and(|c| c.is_ascii_digit()) => Some('\0'),
      'x' => {
        let value = self.hex(2)?;
        char::from_u32(value)
      }
      'u' if self.peek() == Some('{') => {
        if !self.flags.unicode {
          return None;
        }
        self.at += 1;
        let from = self.at;
        while self.peek().is_some_and(|c| c.is_ascii_hexdigit()) {
          self.at += 1;
        }
        if self.peek() != Some('}') || self.at == from {
          return None;
        }
        let value = u32::from_str_radix(&self.chars[from..self.at].iter().collect::<String>(), 16).ok()?;
        self.at += 1;
        char::from_u32(value)
      }
      'u' => {
        let value = self.hex(4)?;
        if (0xD800..=0xDFFF).contains(&value) {
          return None;
        }
        char::from_u32(value)
      }
      'c' => {
        let letter = self.peek().filter(char::is_ascii_alphabetic)?;
        self.at += 1;
        char::from_u32(letter as u32 % 32)
      }
      '^' | '$' | '\\' | '.' | '*' | '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '|' | '/' => Some(c),
      _ => None,
    }
  }

  fn hex(&mut self, digits: usize) -> Option<u32> {
    let text: String = self.chars.get(self.at..self.at + digits)?.iter().collect();
    if !text.chars().all(|c| c.is_ascii_hexdigit()) {
      return None;
    }
    self.at += digits;
    u32::from_str_radix(&text, 16).ok()
  }

  /// A literal character, matched as JavaScript matches it under `i`.
  fn literal(&mut self, c: char) -> Option<()> {
    let folded = self.folded(c)?;
    self.out.push_str(&folded);
    Some(())
  }

  /// `c` as `regex` syntax for one character: both cases of an ASCII letter under `i`, the character itself otherwise. Under `i` with `u` JavaScript folds by simple case folding, which `(?i)` does too.
  fn folded(&self, c: char) -> Option<String> {
    if !self.flags.ignore_case || !has_case(c) {
      return Some(escaped(c));
    }
    if self.flags.unicode {
      return Some(format!("(?i:{})", escaped(c)));
    }
    c.is_ascii_alphabetic().then(|| format!("[{}{}]", c.to_ascii_lowercase(), c.to_ascii_uppercase()))
  }

  /// A class from after its `[` through its `]`.
  fn class(&mut self) -> Option<()> {
    let negated = self.peek() == Some('^');
    if negated {
      self.at += 1;
    }
    let mut members = String::new();
    loop {
      let c = self.peek()?;
      self.at += 1;
      if c == ']' {
        break;
      }
      let start = match c {
        '\\' => {
          let e = self.peek()?;
          self.at += 1;
          match e {
            'd' | 'D' | 'w' | 'W' | 's' | 'S' => {
              let set = self.set_escape(e)?;
              if e.is_ascii_uppercase() {
                members.push_str(&format!("[^{set}]"));
              } else {
                members.push_str(set);
              }
              continue;
            }
            'b' => '\u{8}',
            '-' if self.flags.unicode => '-',
            other => self.char_escape(other)?,
          }
        }
        '[' if self.flags.unicode => return None,
        other => other,
      };
      if self.peek() == Some('-') && self.peek_at(1).is_some_and(|c| c != ']') {
        self.at += 1;
        let end = match self.peek()? {
          '\\' => {
            self.at += 1;
            let e = self.peek()?;
            self.at += 1;
            match e {
              'b' => '\u{8}',
              'd' | 'D' | 'w' | 'W' | 's' | 'S' => return None,
              other => self.char_escape(other)?,
            }
          }
          other => {
            self.at += 1;
            other
          }
        };
        if end < start {
          return None;
        }
        members.push_str(&self.range(start, end)?);
      } else {
        members.push_str(&self.range(start, start)?);
      }
    }
    if members.is_empty() {
      self.out.push_str(if negated { r"[\x{0}-\x{10FFFF}]" } else { r"[^\x{0}-\x{10FFFF}]" });
      return Some(());
    }
    let class = format!("[{}{members}]", if negated { "^" } else { "" });
    if self.flags.ignore_case && self.flags.unicode {
      self.out.push_str(&format!("(?i:{class})"));
    } else {
      self.out.push_str(&class);
    }
    Some(())
  }

  /// A class range as `regex` members, widened to both cases under `i` when its letters are ASCII.
  fn range(&self, start: char, end: char) -> Option<String> {
    let one = |c: char| escaped(c);
    let plain = if start == end { one(start) } else { format!("{}-{}", one(start), one(end)) };
    if !self.flags.ignore_case || self.flags.unicode {
      return Some(plain);
    }
    if !(start..=end).any(has_case) {
      return Some(plain);
    }
    if !end.is_ascii() {
      return None;
    }
    let mut out = plain;
    for c in start..=end {
      if c.is_ascii_alphabetic() {
        let other = if c.is_ascii_lowercase() { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() };
        out.push_str(&one(other));
      }
    }
    Some(out)
  }
}

/// Whether `c` has another case, which is what JavaScript's `i` compares under.
fn has_case(c: char) -> bool {
  let one = |mut chars: std::iter::Peekable<std::vec::IntoIter<char>>| chars.next() != Some(c) || chars.peek().is_some();
  one(c.to_lowercase().collect::<Vec<_>>().into_iter().peekable()) || one(c.to_uppercase().collect::<Vec<_>>().into_iter().peekable())
}

/// `c` as one character of `regex` syntax: a hex escape for anything that is not a plain letter, digit, space or underscore, inside a class or out.
fn escaped(c: char) -> String {
  if c.is_ascii_alphanumeric() || c == ' ' || c == '_' {
    c.to_string()
  } else {
    format!(r"\x{{{:X}}}", c as u32)
  }
}
