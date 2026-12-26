//! Scans of a file read as text, for the Svelte and Vue passes: a component's template is not a script the parser reads whole.

use std::ops::Range;

/// Each call of `name` in `text`: the range of the whole call and the text of each argument. A call whose parentheses do not close is left out.
pub(crate) fn calls(text: &str, name: &str) -> Vec<(Range<usize>, Vec<String>)> {
  let mut out = Vec::new();
  let mut from = 0;
  while let Some(found) = text[from..].find(name) {
    let start = from + found;
    let open = start + name.len();
    from = open;
    let before = text[..start].chars().next_back();
    let named = before.is_none_or(|c| !(c.is_alphanumeric() || matches!(c, '_' | '$' | '.')));
    if !named || !text[open..].starts_with('(') {
      continue;
    }
    let Some((end, args)) = arguments(text, open) else { continue };
    out.push((start..end, args));
    from = end;
  }
  out
}


/// The arguments of the call whose `(` is at `open`: where the call ends and each argument's text.
pub(crate) fn arguments(text: &str, open: usize) -> Option<(usize, Vec<String>)> {
  let bytes = text.as_bytes();
  let mut args = Vec::new();
  let mut depth = 0usize;
  let mut quote: Option<u8> = None;
  let mut from = open + 1;
  let mut at = open;
  while at < bytes.len() {
    let c = bytes[at];
    match quote {
      Some(q) => {
        if c == b'\\' {
          at += 1;
        } else if c == q {
          quote = None;
        }
      }
      None => match c {
        b'\'' | b'"' | b'`' => quote = Some(c),
        b'(' | b'[' | b'{' => depth += 1,
        b')' | b']' | b'}' => {
          depth -= 1;
          if depth == 0 {
            let last = text[from..at].trim();
            if !last.is_empty() {
              args.push(last.to_owned());
            }
            return Some((at + 1, args));
          }
        }
        b',' if depth == 1 => {
          args.push(text[from..at].trim().to_owned());
          from = at + 1;
        }
        _ => {}
      },
    }
    at += 1;
  }
  None
}


/// A string argument's text without its quotes.
pub(crate) fn unquoted(arg: &str) -> Option<&str> {
  let quote = arg.chars().next().filter(|c| matches!(c, '"' | '\'' | '`'))?;
  arg[1..].strip_suffix(quote).filter(|inner| !inner.contains(quote) && !inner.contains("${"))
}


/// The properties of an object written out, `{ a: 1, b }`: each name with the text of its value, a shorthand's name being its value. `None` when `text` is not such an object or spreads another into it.
pub(crate) fn properties(text: &str) -> Option<Vec<(String, String)>> {
  let text = text.trim();
  if !text.starts_with('{') {
    return None;
  }
  let (end, parts) = arguments(text, 0)?;
  if end != text.len() {
    return None;
  }
  parts
    .into_iter()
    .map(|part| {
      if part.starts_with("...") {
        return None;
      }
      let mut quote: Option<char> = None;
      let colon = part.char_indices().find_map(|(at, c)| match quote {
        Some(q) => {
          if c == q {
            quote = None;
          }
          None
        }
        None if matches!(c, '"' | '\'') => {
          quote = Some(c);
          None
        }
        None => (c == ':').then_some(at),
      });
      Some(match colon {
        Some(at) => (part[..at].trim().trim_matches(['"', '\'']).to_owned(), part[at + 1..].trim().to_owned()),
        None => (part.clone(), part),
      })
    })
    .collect()
}

/// An import statement found in a file's text.
pub(crate) struct Import {
  /// Its whole line, the indentation before it and the line end after it included.
  pub(crate) range: Range<usize>,
  pub(crate) indent: String,
  pub(crate) specifier: String,
  /// Each name it brings in, as the module exports it and as the file calls it.
  pub(crate) named: Vec<(String, String)>,
  /// The name of `* as name`.
  pub(crate) namespace: Option<String>,
}

/// Every `import ... from "<specifier>"` in `text` whose specifier `wanted` takes. An `import type` is left out.
pub(crate) fn imports(text: &str, wanted: &dyn Fn(&str) -> bool) -> Vec<Import> {
  let mut out = Vec::new();
  let mut from = 0;
  while let Some(found) = text[from..].find("import") {
    let start = from + found;
    from = start + "import".len();
    let line_start = text[..start].rfind('\n').map_or(0, |at| at + 1);
    let indent = &text[line_start..start];
    if !indent.chars().all(char::is_whitespace) || !text[from..].starts_with(|c: char| c.is_whitespace() || matches!(c, '{' | '*')) {
      continue;
    }
    let Some(keyword) = text[from..].find(" from").map(|at| from + at) else { break };
    let clause = text[from..keyword].trim();
    if clause.contains(';') || clause.contains("import ") || clause.starts_with("type ") {
      continue;
    }
    let after = text[keyword + " from".len()..].trim_start();
    let Some(quote) = after.chars().next().filter(|c| matches!(c, '"' | '\'')) else { continue };
    let Some((specifier, rest)) = after[1..].split_once(quote) else { continue };
    if !wanted(specifier) {
      continue;
    }
    let mut end = text.len() - rest.len();
    if text[end..].starts_with(';') {
      end += 1;
    }
    if let Some(line_end) = text[end..].find('\n').filter(|at| text[end..end + at].trim().is_empty()) {
      end += line_end + 1;
    }
    let mut named = Vec::new();
    let mut namespace = None;
    if let Some(name) = clause.strip_prefix("* as ") {
      namespace = Some(name.trim().to_owned());
    } else if let Some((_, inner)) = clause.split_once('{') {
      for name in inner.trim_end_matches('}').split(',').map(str::trim).filter(|name| !name.is_empty()) {
        named.push(match name.split_once(" as ") {
          Some((imported, local)) => (imported.trim().to_owned(), local.trim().to_owned()),
          None => (name.to_owned(), name.to_owned()),
        });
      }
    }
    out.push(Import { range: line_start..end, indent: indent.to_owned(), specifier: specifier.to_owned(), named, namespace });
    from = end;
  }
  out
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn an_import_is_found_with_its_names_and_its_whole_line() {
    let text = "<script>\n  import { _, locale as current } from 'svelte-i18n';\n  import * as m from \"$lib/paraglide/messages.js\"\n  import type { X } from 'svelte-i18n';\n  import {\n    json,\n  } from 'svelte-i18n';\n</script>\n";
    let found = imports(text, &|specifier| specifier == "svelte-i18n");
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].named, [("_".to_owned(), "_".to_owned()), ("locale".to_owned(), "current".to_owned())]);
    assert_eq!(&text[found[0].range.clone()], "  import { _, locale as current } from 'svelte-i18n';\n");
    assert_eq!(found[0].indent, "  ");
    assert_eq!(found[1].named, [("json".to_owned(), "json".to_owned())]);
    let messages = imports(text, &|specifier| specifier.ends_with("paraglide/messages.js"));
    assert_eq!(messages[0].namespace.as_deref(), Some("m"));
    assert_eq!(messages[0].specifier, "$lib/paraglide/messages.js");
  }

  #[test]
  fn an_objects_properties_are_read_with_the_text_of_each_value() {
    assert_eq!(properties("{ values: { n: 2, who: 'a:b' }, default: \"x, y\", name }").unwrap(), [("values".to_owned(), "{ n: 2, who: 'a:b' }".to_owned()), ("default".to_owned(), "\"x, y\"".to_owned()), ("name".to_owned(), "name".to_owned())]);
    assert!(properties("{ ...rest }").is_none() && properties("values").is_none());
  }
}
