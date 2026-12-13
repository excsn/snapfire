//! Case folding and Unicode properties as JavaScript defines them.
//!
//! Without `u` or `v`, two code units match under `i` when `Canonicalize` gives the same unit: the
//! unit's uppercase form when that is one unit and does not take a non-ASCII unit to ASCII. With
//! `u` or `v` they match when simple case folding (CaseFolding.txt, statuses C and S) does.

use std::sync::OnceLock;

use regex_syntax::hir::{Class, ClassUnicode, ClassUnicodeRange, HirKind};

use super::set::{self, Ranges};

/// `Canonicalize` without `u` or `v`, over one UTF-16 code unit.
pub fn canonicalize(c: u32) -> u32 {
  let Some(ch) = char::from_u32(c) else { return c };
  let mut upper = ch.to_uppercase();
  let (Some(u), None) = (upper.next(), upper.next()) else { return c };
  let u = u as u32;
  if u > 0xFFFF || (c >= 128 && u < 128) {
    return c;
  }
  u
}

/// Every unit whose canonical form is shared with another, with the units sharing it.
fn orbits() -> &'static (Vec<(u32, u32)>, Vec<Vec<u32>>) {
  static ORBITS: OnceLock<(Vec<(u32, u32)>, Vec<Vec<u32>>)> = OnceLock::new();
  ORBITS.get_or_init(|| {
    let mut by_canon: std::collections::HashMap<u32, Vec<u32>> = std::collections::HashMap::new();
    for c in 0..=0xFFFFu32 {
      by_canon.entry(canonicalize(c)).or_default().push(c);
    }
    let mut classes: Vec<Vec<u32>> = by_canon.into_values().filter(|v| v.len() > 1).collect();
    classes.sort();
    let mut members: Vec<(u32, u32)> = classes.iter().enumerate().flat_map(|(k, v)| v.iter().map(move |&c| (c, k as u32))).collect();
    members.sort_unstable();
    (members, classes)
  })
}

/// `r` with every unit or code point that matches one of its members under `i`.
pub fn close(r: &[(u32, u32)], unicode: bool) -> Ranges {
  let r = set::normalize(r.to_vec());
  if unicode {
    let mut chars = Vec::new();
    let mut surrogates = Vec::new();
    for &(lo, hi) in &r {
      if lo < 0xD800 {
        chars.push((lo, hi.min(0xD7FF)));
      }
      if hi > 0xDFFF {
        chars.push((lo.max(0xE000), hi));
      }
      if lo <= 0xDFFF && hi >= 0xD800 {
        surrogates.push((lo.max(0xD800), hi.min(0xDFFF)));
      }
    }
    let mut class = ClassUnicode::new(chars.iter().map(|&(lo, hi)| ClassUnicodeRange::new(char::from_u32(lo).expect("not a surrogate"), char::from_u32(hi).expect("not a surrogate"))));
    class.case_fold_simple();
    let folded: Ranges = class.iter().map(|r| (r.start() as u32, r.end() as u32)).collect();
    return set::union(&folded, &surrogates);
  }
  let (members, classes) = orbits();
  let mut out = r.clone();
  for &(c, k) in members {
    if set::contains(&r, c) {
      out.extend(classes[k as usize].iter().map(|&m| (m, m)));
    }
  }
  set::normalize(out)
}

/// Whether two units or code points match under `i`.
pub fn same(a: u32, b: u32, unicode: bool) -> bool {
  if a == b {
    return true;
  }
  if a < 128 && b < 128 {
    return (a as u8).eq_ignore_ascii_case(&(b as u8));
  }
  if !unicode {
    return canonicalize(a) == canonicalize(b);
  }
  set::contains(&close(&set::single(a), true), b)
}

/// The code points of `\p{text}`: a General_Category value, a binary property or
/// `Script=`, `sc=`, `Script_Extensions=` or `scx=` with a script.
pub fn property(text: &str) -> Result<Ranges, String> {
  let refused = || format!("the property `\\p{{{text}}}`");
  if text.is_empty() || !text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '=') {
    return Err(refused());
  }
  let hir = regex_syntax::ParserBuilder::new().unicode(true).utf8(false).build().parse(&format!(r"\p{{{text}}}")).map_err(|_| refused())?;
  match hir.kind() {
    HirKind::Class(Class::Unicode(class)) => Ok(class.iter().map(|r| (r.start() as u32, r.end() as u32)).collect()),
    _ => Err(refused()),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn folding_matches_javascript_with_and_without_u() {
    assert!(!same('s' as u32, 0x17F, false), "without u, ſ uppercases to ASCII S and is kept apart");
    assert!(same('s' as u32, 0x17F, true), "with u, ſ folds to s");
    assert!(!same('k' as u32, 0x212A, false));
    assert!(same('k' as u32, 0x212A, true));
    assert!(same('é' as u32, 'É' as u32, false));
    assert!(same('é' as u32, 'É' as u32, true));
    let closed = close(&set::single('k' as u32), true);
    assert!(set::contains(&closed, 'K' as u32) && set::contains(&closed, 0x212A));
    assert!(!set::contains(&close(&set::single('k' as u32), false), 0x212A));
  }

  #[test]
  fn properties_are_read_by_their_javascript_names() {
    assert!(set::contains(&property("L").unwrap(), 'é' as u32));
    assert!(set::contains(&property("Script=Greek").unwrap(), 'λ' as u32));
    assert!(set::contains(&property("scx=Latn").unwrap(), 'a' as u32));
    assert!(property("RGI_Emoji").is_err());
  }
}
