//! JavaScript regular expressions as values with `replace`'s replacement strings. Patterns compile and match in `snapfire_regex`, on the engine its feature chose: `regex_hybrid` or `regex_regress` here.

use std::ops::Range;

use snapfire_fsr_core::{Value, ValueMap};

pub use snapfire_regex::{Found, Limits, MAX_INPUT, MAX_PATTERN, Regex as JsRegex, compiled, limits, set_limits, utf16_index};

/// The field a lowered regular expression keeps its source under.
pub const PATTERN: &str = snapfire_fsr_core::value::typed::REGEX;
/// The field it keeps its flags under.
pub const FLAGS: &str = snapfire_fsr_core::value::typed::REGEX_FLAGS;

/// A regular expression as a value: its source and flags.
pub fn value(pattern: &str, flags: &str) -> Value {
  let mut map = ValueMap::default();
  map.insert(PATTERN.to_owned(), Value::str(pattern));
  map.insert(FLAGS.to_owned(), Value::str(flags));
  map.insert(LAST_INDEX.to_owned(), Value::F64(0.0));
  Value::Map(map)
}

/// The field it keeps `lastIndex` under, where `exec` and `test` of a global or sticky expression start; absent is 0.
pub const LAST_INDEX: &str = "lastIndex";

/// The source and flags of a value that is a regular expression.
pub fn of(value: &Value) -> Option<(&str, &str)> {
  let Value::Map(map) = value else { return None };
  match (map.get(PATTERN), map.get(FLAGS)) {
    (Some(Value::Str(pattern)), Some(Value::Str(flags))) => Some((pattern, flags)),
    _ => None,
  }
}

/// `replace`'s replacement string for one match: `$$`, `$&`, `` $` ``, `$'`, `$1` to `$99` and `$<name>`, a group that did not take part as nothing.
pub fn expand(out: &mut String, replacement: &str, subject: &str, found: &Found) {
  let whole = found.whole();
  let text = |g: Option<Range<usize>>| g.map_or("", |r| &subject[r]);
  let bytes = replacement.as_bytes();
  let mut i = 0;
  while i < bytes.len() {
    if bytes[i] != b'$' || i + 1 >= bytes.len() {
      let ch = replacement[i..].chars().next().expect("in bounds");
      out.push(ch);
      i += ch.len_utf8();
      continue;
    }
    match bytes[i + 1] {
      b'$' => {
        out.push('$');
        i += 2;
      }
      b'&' => {
        out.push_str(&subject[whole.clone()]);
        i += 2;
      }
      b'`' => {
        out.push_str(&subject[..whole.start]);
        i += 2;
      }
      b'\'' => {
        out.push_str(&subject[whole.end..]);
        i += 2;
      }
      b'0'..=b'9' => {
        let one = (bytes[i + 1] - b'0') as usize;
        let two = bytes.get(i + 2).filter(|b| b.is_ascii_digit()).map(|b| one * 10 + (b - b'0') as usize);
        match two.filter(|n| *n >= 1 && *n < found.len()) {
          Some(n) => {
            out.push_str(text(found.group(n)));
            i += 3;
          }
          None if one >= 1 && one < found.len() => {
            out.push_str(text(found.group(one)));
            i += 2;
          }
          None => {
            out.push('$');
            i += 1;
          }
        }
      }
      b'<' if found.has_names() => match replacement[i + 2..].find('>') {
        Some(end) => {
          out.push_str(text(found.named(&replacement[i + 2..i + 2 + end])));
          i += 3 + end;
        }
        None => {
          out.push('$');
          i += 1;
        }
      },
      _ => {
        out.push('$');
        i += 1;
      }
    }
  }
}
