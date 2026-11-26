//! The classes a stylesheet's own rules name, as against the utilities Tailwind generates.

/// The class names a stylesheet's selectors name, so a class an author wrote a rule for is not
/// mistaken for a misspelt utility. Declarations and strings are skipped.
pub fn defined_classes(css: &str) -> std::collections::BTreeSet<&str> {
  let mut defined = std::collections::BTreeSet::new();
  let bytes = css.as_bytes();
  let mut in_declaration = false;
  let mut i = 0;
  while i < bytes.len() {
    match bytes[i] {
      b'{' | b';' | b'}' => in_declaration = declaration_follows(&bytes[i + 1..]),
      b'"' | b'\'' => {
        let quote = bytes[i];
        i += 1;
        while i < bytes.len() && bytes[i] != quote {
          i += if bytes[i] == b'\\' { 2 } else { 1 };
        }
      }
      b'/' if bytes.get(i + 1) == Some(&b'*') => {
        i = css[i + 2..].find("*/").map_or(bytes.len(), |end| i + 2 + end + 1);
      }
      b'.' if !in_declaration && bytes.get(i + 1).is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_' || *b == b'-') => {
        let start = i + 1;
        let mut end = start;
        while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'-' || bytes[end] == b'_') {
          end += 1;
        }
        defined.insert(&css[start..end]);
        i = end;
        continue;
      }
      _ => {}
    }
    i += 1;
  }
  defined
}

/// Whether the text after a `{` starts with a declaration rather than a nested rule, so a
/// number like `.5` in a value is not read as a class.
fn declaration_follows(rest: &[u8]) -> bool {
  let text = String::from_utf8_lossy(&rest[..rest.len().min(200)]);
  let head = text.trim_start();
  let until = head.find([';', '{', '}']).unwrap_or(head.len());
  let first = &head[..until];
  first.contains(':') && !head[until..].starts_with('{')
}
