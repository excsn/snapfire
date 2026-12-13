//! Sets of code units or code points as sorted, disjoint, inclusive ranges.

pub type Ranges = Vec<(u32, u32)>;

pub const SPACE: &[(u32, u32)] = &[
  (0x09, 0x0D),
  (0x20, 0x20),
  (0xA0, 0xA0),
  (0x1680, 0x1680),
  (0x2000, 0x200A),
  (0x2028, 0x2029),
  (0x202F, 0x202F),
  (0x205F, 0x205F),
  (0x3000, 0x3000),
  (0xFEFF, 0xFEFF),
];
pub const WORD: &[(u32, u32)] = &[(0x30, 0x39), (0x41, 0x5A), (0x5F, 0x5F), (0x61, 0x7A)];
/// `\w` under `u` or `v` with `i`: ſ and U+212A KELVIN SIGN fold to word characters, so they are ones.
pub const WORD_WIDE: &[(u32, u32)] = &[(0x30, 0x39), (0x41, 0x5A), (0x5F, 0x5F), (0x61, 0x7A), (0x17F, 0x17F), (0x212A, 0x212A)];
pub const DIGIT: &[(u32, u32)] = &[(0x30, 0x39)];

pub fn single(c: u32) -> Ranges {
  vec![(c, c)]
}

pub fn normalize(mut r: Ranges) -> Ranges {
  r.sort_unstable();
  let mut out: Ranges = Vec::with_capacity(r.len());
  for (lo, hi) in r {
    match out.last_mut() {
      Some(last) if lo <= last.1.saturating_add(1) => last.1 = last.1.max(hi),
      _ => out.push((lo, hi)),
    }
  }
  out
}

pub fn union(a: &[(u32, u32)], b: &[(u32, u32)]) -> Ranges {
  normalize(a.iter().chain(b).copied().collect())
}

pub fn complement(r: &[(u32, u32)], max: u32) -> Ranges {
  let mut out = Vec::new();
  let mut next = 0u32;
  for &(lo, hi) in normalize(r.to_vec()).iter() {
    if lo > max {
      break;
    }
    if lo > next {
      out.push((next, lo - 1));
    }
    next = hi.saturating_add(1);
  }
  if next <= max {
    out.push((next, max));
  }
  out
}

pub fn intersect(a: &[(u32, u32)], b: &[(u32, u32)]) -> Ranges {
  let (a, b) = (normalize(a.to_vec()), normalize(b.to_vec()));
  let (mut i, mut j) = (0, 0);
  let mut out = Vec::new();
  while i < a.len() && j < b.len() {
    let lo = a[i].0.max(b[j].0);
    let hi = a[i].1.min(b[j].1);
    if lo <= hi {
      out.push((lo, hi));
    }
    if a[i].1 < b[j].1 { i += 1 } else { j += 1 }
  }
  out
}

pub fn subtract(a: &[(u32, u32)], b: &[(u32, u32)]) -> Ranges {
  intersect(a, &complement(b, 0x10FFFF))
}

#[inline]
pub fn contains(r: &[(u32, u32)], c: u32) -> bool {
  if r.len() <= 4 {
    return r.iter().any(|&(lo, hi)| lo <= c && c <= hi);
  }
  let i = r.partition_point(|&(_, hi)| hi < c);
  i < r.len() && r[i].0 <= c
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn operations_agree_with_membership() {
    let a = normalize(vec![(5, 10), (20, 30), (1, 2)]);
    let b = normalize(vec![(8, 22), (40, 41)]);
    for c in 0..50 {
      let (x, y) = (contains(&a, c), contains(&b, c));
      assert_eq!(contains(&union(&a, &b), c), x || y, "{c}");
      assert_eq!(contains(&intersect(&a, &b), c), x && y, "{c}");
      assert_eq!(contains(&subtract(&a, &b), c), x && !y, "{c}");
      assert_eq!(contains(&complement(&a, 0xFFFF), c), !x, "{c}");
    }
  }
}
