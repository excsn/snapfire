use std::ops::Range;

use super::*;
use crate::{MAX_INPUT, compiled};

#[test]
fn the_classes_mean_what_they_mean_in_javascript() {
  let re = compiled(r"\d+\w*", "").unwrap();
  assert!(!re.is_match("٣").unwrap(), "an Arabic-Indic digit is no `\\d`");
  assert!(re.is_match("3x").unwrap());
  assert!(!compiled("a.b", "").unwrap().is_match("a\u{2028}b").unwrap(), "`.` stops at a line terminator");
  assert!(compiled("a.b", "s").unwrap().is_match("a\nb").unwrap());
  assert!(!compiled("[]a", "").unwrap().is_match("a").unwrap(), "`[]` matches nothing");
  assert!(compiled("[[a]", "").unwrap().is_match("[").unwrap(), "`[` inside a class is itself");
}

#[test]
fn a_pattern_that_backtracks_polynomially_answers_a_megabyte_at_once() {
  let spaces = format!("{}x", " ".repeat(MAX_INPUT - 1));
  let started = std::time::Instant::now();
  let found = compiled(r"\s*\s*$", "").unwrap().first(&spaces).unwrap().unwrap();
  assert_eq!(found.whole(), spaces.len()..spaces.len());
  assert!(!compiled(r"(.+?)-(.+?)$", "").unwrap().is_match(&"a".repeat(MAX_INPUT)).unwrap());
  assert!(started.elapsed() < std::time::Duration::from_secs(2), "{:?}", started.elapsed());
}

#[test]
fn a_nested_quantifier_compiles_and_answers_in_linear_time() {
  let subject = "a".repeat(MAX_INPUT - 1);
  let started = std::time::Instant::now();
  for pattern in ["(a+)+b", "(a|a)*b", "(a*)*b", r"(?:\s*\w+)*$!"] {
    assert!(!compiled(pattern, "").unwrap().is_match(&subject).unwrap(), "{pattern}");
  }
  assert!(started.elapsed() < std::time::Duration::from_secs(10), "{:?}", started.elapsed());
}

#[test]
fn every_match_on_the_regex_crate_costs_time_linear_in_the_subject() {
  let subject = "12 ".repeat(300 * 1024);
  let before = HANDOFFS.with(|n| n.get());
  let all = compiled(r"\d+", "g").unwrap().all(&subject).unwrap();
  assert_eq!(all.len(), 300 * 1024);
  assert_eq!(HANDOFFS.with(|n| n.get()), before, "a walk that finds a match every few bytes stays on the regex crate");
  let sticky = compiled(r"\d+ ", "y").unwrap();
  assert_eq!(sticky.all(&subject).unwrap().len(), 300 * 1024, "a sticky walk follows each match from where the one before ended");
}

#[test]
fn every_match_of_a_pattern_that_scans_to_the_end_takes_time_linear_in_the_subject() {
  let subject = "A".repeat(256 * 1024);
  let started = std::time::Instant::now();
  let all = compiled(".*[^A-Z]|[A-Z]", "g").unwrap().all(&subject).unwrap();
  assert!(started.elapsed() < std::time::Duration::from_secs(5), "{:?}", started.elapsed());
  let tiers = Hybrid { linear: None, ..Hybrid::new(".*[^A-Z]|[A-Z]", "").unwrap() };
  assert_eq!(all, tiers.matches(&subject, 0, usize::MAX, false).unwrap(), "the walk handed to the PikeVM finds what the PikeVM finds alone");
}

#[test]
fn a_backreference_past_its_budget_fails_by_name_within_a_second() {
  let started = std::time::Instant::now();
  let err = compiled(r"(a*)\1b", "").unwrap().is_match(&"a".repeat(4096)).unwrap_err();
  assert!(err.contains("step budget"), "{err}");
  assert!(started.elapsed() < std::time::Duration::from_secs(1), "{:?}", started.elapsed());
  assert_eq!(compiled(r"(a*)\1b", "").unwrap().first("aaaab").unwrap().unwrap().whole(), 0..5);
}

#[test]
fn the_patterns_regex_matches_differently_stay_on_the_hybrid_tiers() {
  for (pattern, flags) in [(r"(a)\1", ""), ("a(?=b)", ""), ("(?<=a)b", ""), (r"\p{L}", "u"), ("(a|)*", ""), ("((a)|b)+", ""), ("é", "i"), (r"\w", "iu"), ("[a&&b]", "v")] {
    assert!(linear::translate_lines(pattern, flags).is_none(), "{pattern} /{flags}");
  }
  for (pattern, flags) in [(r"\s*\s*$", ""), (r"(\w+\s?)*$", ""), ("(?<year>\\d{4})-(?<month>\\d{2})", ""), ("[a-f]+", "i"), ("k", "iu"), ("a.b", "s"), ("x{2,3}?", "")] {
    assert!(linear::translate_lines(pattern, flags).is_some(), "{pattern} /{flags}");
  }
}

#[test]
fn a_line_anchor_under_m_ends_a_line_where_javascript_does() {
  let lines = format!("x\n{}x", " ".repeat(MAX_INPUT - 3));
  let started = std::time::Instant::now();
  assert!(!compiled(r"^\s*\s*$", "m").unwrap().is_match(&lines).unwrap());
  assert!(started.elapsed() < std::time::Duration::from_secs(2), "{:?}", started.elapsed());
  let re = compiled("^b$", "m").unwrap();
  for subject in ["a\nb", "a\rb", "a\u{2028}b", "a\u{2029}b\r\nc"] {
    assert_eq!(re.first(subject).unwrap().map(|f| f.whole().start), subject.find('b'), "{subject:?}");
  }
}

#[test]
fn an_empty_match_is_followed_by_one_starting_where_it_ended_as_in_javascript() {
  let all: Vec<Range<usize>> = compiled("b*", "g").unwrap().all("abc").unwrap().iter().map(Found::whole).collect();
  assert_eq!(all, [0..0, 1..2, 2..2, 3..3]);
  let all: Vec<Range<usize>> = compiled("(?=b)|c", "g").unwrap().all("abc").unwrap().iter().map(Found::whole).collect();
  assert_eq!(all, [1..1, 2..3]);
}

#[test]
fn case_folds_as_javascript_folds_with_and_without_u() {
  assert!(!compiled("s", "i").unwrap().is_match("ſ").unwrap(), "without u, ſ uppercases to ASCII and is not folded");
  assert!(compiled("s", "iu").unwrap().is_match("ſ").unwrap(), "with u, simple case folding takes ſ to s");
  assert!(compiled("[^a]", "i").unwrap().first("Ab").unwrap().unwrap().whole() == (1..2));
  assert!(!compiled(r"(?=s)\w", "i").unwrap().is_match("ſ").unwrap());
  assert!(compiled(r"(\w)\1", "iu").unwrap().is_match("kK").unwrap());
  assert!(compiled(r"(\w)\1", "iu").unwrap().is_match("k\u{212A}").unwrap());
  assert!(!compiled(r"(.)\1", "i").unwrap().is_match("k\u{212A}").unwrap());
  assert!(compiled(r"(é)\1", "i").unwrap().is_match("éÉ").unwrap());
}

#[test]
fn modifiers_named_groups_and_v_sets_parse_as_javascript_reads_them() {
  assert!(compiled("a(?i:b)c", "").unwrap().is_match("aBc").unwrap());
  assert!(!compiled("a(?i:b)c", "").unwrap().is_match("aBC").unwrap());
  assert!(compiled("(?-i:a)b", "i").unwrap().is_match("aB").unwrap());
  assert!(!compiled("(?-i:a)b", "i").unwrap().is_match("AB").unwrap());
  let f = compiled(r"(?<y>\d{4})-\k<y>", "").unwrap().first("2026-2026").unwrap().unwrap();
  assert_eq!(f.named("y"), Some(0..4));
  let dup = compiled(r"(?:(?<x>a)|(?<x>b))\k<x>", "").unwrap();
  assert!(dup.is_match("bb").unwrap() && dup.is_match("aa").unwrap() && !dup.is_match("ab").unwrap());
  assert_eq!(dup.first("bb").unwrap().unwrap().named("x"), Some(0..1));
  assert!(compiled(r"[\p{L}--[a-z]]", "v").unwrap().is_match("Q").unwrap());
  assert!(!compiled(r"^[\p{L}--[a-z]]$", "v").unwrap().is_match("q").unwrap());
  assert!(compiled(r"^[[a-z]&&[aeiou]]+$", "v").unwrap().is_match("aei").unwrap());
  assert_eq!(compiled(r"[\q{abc|d}x]", "v").unwrap().first("zabc").unwrap().unwrap().whole(), 1..4);
  assert!(compiled(r"\k", "").unwrap().is_match("k").unwrap(), "without names or u, `\\k` is a k");
  assert!(compiled(r"\8", "").unwrap().is_match("8").unwrap());
  assert!(compiled(r"\101", "").unwrap().is_match("A").unwrap(), "a legacy octal escape");
  assert!(compiled(r"\cJ", "").unwrap().is_match("\n").unwrap());
  assert!(compiled(r"\c1", "").unwrap().is_match("\\c1").unwrap());
  assert!(compiled(r"a{,2}", "").unwrap().is_match("a{,2}").unwrap());
  assert!(compiled(r"\u{1F600}", "u").unwrap().is_match("😀").unwrap());
  assert!(compiled(r"^😀$", "u").unwrap().is_match("😀").unwrap());
  for (pattern, flags) in [("a{", "u"), (r"\c", "u"), (r"(?<a>x)(?<a>y)", "")] {
    let _ = compiled(pattern, flags).map(|_| ()).unwrap_err();
  }
}

#[test]
fn without_u_a_pattern_sees_utf16_code_units() {
  assert!(!compiled("^.$", "").unwrap().is_match("😀").unwrap());
  assert!(compiled("^.$", "u").unwrap().is_match("😀").unwrap());
  assert!(compiled("^..$", "").unwrap().is_match("😀").unwrap());
  assert!(compiled(r"^\uD83D", "").unwrap().is_match("😀x").is_err(), "the match would split a surrogate pair");
  assert!(compiled(r"(?<=😀)b", "").unwrap().is_match("😀b").unwrap());
  assert_eq!(compiled(r"(a)\1", "").unwrap().first("😀aa").unwrap().unwrap().whole(), 4..6);
}

mod agree {
  use proptest::prelude::*;

  fn atom() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
      "a", "b", "A", "k", "-", " ", "é", "ſ", ".", "[ab]", "[^a]", "[a-c]", "[A-Z]", "[^]", r"\d", r"\w", r"\s", r"\W", r"\b", r"\B", "^", "$", r"\x41", r"\-", r"\.", "{", "}", "]", r"\1", r"\2", "(?=a)", "(?!b)", "(?<=a)", "(?<!b)", "(?=(a))",
    ])
    .prop_map(str::to_owned)
  }

  fn pattern() -> impl Strategy<Value = String> {
    atom().prop_recursive(3, 24, 4, |inner| {
      prop_oneof![
        prop::collection::vec(inner.clone(), 1..4).prop_map(|parts| parts.concat()),
        (inner.clone(), inner.clone()).prop_map(|(a, b)| format!("{a}|{b}")),
        inner.clone().prop_map(|a| format!("({a})")),
        inner.clone().prop_map(|a| format!("(?:{a})")),
        inner.clone().prop_map(|a| format!("(?<n>{a})")),
        (inner, prop::sample::select(vec!["*", "+", "?", "{1,2}", "{2}", "*?", "+?", "??", "{0,3}?"])).prop_map(|(a, q)| format!("(?:{a}){q}")),
      ]
    })
  }

  fn subject() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(vec!['a', 'b', 'A', 'B', 'k', 'K', '\u{212A}', '-', ' ', '\n', '\r', '\u{2028}', 'é', 'É', 'ſ', 'S', 's', '1', '_', '😀']), 0..12).prop_map(|chars| chars.into_iter().collect())
  }

  fn flags() -> impl Strategy<Value = String> {
    prop::sample::subsequence(vec!['g', 'i', 'm', 's', 'u'], 0..5).prop_map(|f| f.into_iter().collect())
  }

  type Answer = Result<Vec<(Vec<Option<std::ops::Range<usize>>>, Vec<(std::sync::Arc<str>, Option<std::ops::Range<usize>>)>)>, String>;

  fn hybrid(h: &super::Hybrid, subject: &str) -> Answer {
    Ok(h.matches(subject, 0, usize::MAX, false)?.into_iter().map(|f| {
      let (groups, names) = f.parts();
      (groups.to_vec(), names)
    })
    .collect())
  }

  fn regress(re: &regress::Regex, subject: &str, unicode: bool) -> Option<Answer> {
    if !unicode && subject.chars().any(|c| c > '\u{FFFF}') {
      return None;
    }
    let mut out = Vec::new();
    for m in re.find_iter(subject) {
      let groups = std::iter::once(Some(m.range())).chain(m.captures.iter().cloned()).collect();
      let names = m.named_groups().map(|(n, r)| (n.into(), r)).collect();
      out.push((groups, names));
    }
    Some(Ok(out))
  }

  proptest! {
    #![proptest_config(ProptestConfig { cases: 4096, ..ProptestConfig::default() })]

    #[test]
    fn every_tier_matches_as_regress_does(pattern in pattern(), flags in flags(), subjects in prop::collection::vec(subject(), 1..4)) {
      let Ok(re) = regress::Regex::with_flags(&pattern, flags.as_str()) else { return Ok(()) };
      let full = super::Hybrid::new(&pattern, &flags);
      prop_assert!(full.is_ok(), "{} /{}: regress compiles it and the hybrid refuses it: {:?}", pattern, flags, full.err());
      let full = full.unwrap();
      let tiers = super::Hybrid { linear: None, ..super::Hybrid::new(&pattern, &flags).unwrap() };
      let unicode = flags.contains('u');
      for subject in subjects {
        // regress folds ſ and U+212A KELVIN SIGN to ASCII under `i` without `u`, which JavaScript does not (QuickJS: `/\w/i.test("ſ")` and `/k/i.test("K")` are false), so it is no oracle there.
        if flags.contains('i') && !unicode && (subject.contains(['ſ', '\u{212A}']) || pattern.contains(['ſ', '\u{212A}'])) {
          continue;
        }
        let Some(want) = regress(&re, &subject, unicode) else { continue };
        prop_assert_eq!(hybrid(&tiers, &subject), want.clone(), "the hybrid's own tiers on {} /{} over {:?}", pattern, flags, subject);
        prop_assert_eq!(hybrid(&full, &subject), want, "the hybrid on {} /{} over {:?}", pattern, flags, subject);
      }
    }
  }
}
