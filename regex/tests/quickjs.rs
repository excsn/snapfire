//! The engine against QuickJS, a JavaScript engine, on random patterns, flags and subjects.

#![cfg(feature = "hybrid")]

use proptest::prelude::*;
use rquickjs::{CatchResultExt, Context, Runtime};

thread_local! {
  static JS: (Runtime, Context) = {
    let rt = Runtime::new().unwrap();
    let ctx = Context::full(&rt).unwrap();
    (rt, ctx)
  };
}

type Matches = Vec<Vec<Option<(usize, usize)>>>;

/// Every match `matchAll` finds, each as its groups' UTF-16 index pairs; Err when QuickJS refuses the pattern.
fn quickjs(pattern: &str, flags: &str, subject: &str) -> Result<Matches, String> {
  let code = format!(
    "JSON.stringify([...{}.matchAll(new RegExp({}, {}))].map(function(r){{ return r.indices.map(function(x){{ return x ? x : null; }}); }}))",
    serde_json::to_string(subject).unwrap(),
    serde_json::to_string(pattern).unwrap(),
    serde_json::to_string(&format!("{flags}gd")).unwrap()
  );
  let out: String = JS.with(|(_, ctx)| ctx.with(|ctx| ctx.eval::<String, _>(code).catch(&ctx).map_err(|e| e.to_string())))?;
  let v: serde_json::Value = serde_json::from_str(&out).unwrap();
  Ok(
    v.as_array()
      .unwrap()
      .iter()
      .map(|m| m.as_array().unwrap().iter().map(|x| x.as_array().map(|p| (p[0].as_u64().unwrap() as usize, p[1].as_u64().unwrap() as usize))).collect())
      .collect(),
  )
}

fn ours(pattern: &str, flags: &str, subject: &str) -> Result<Matches, String> {
  let re = snapfire_regex::compiled(pattern, &format!("{flags}g"))?;
  let all = re.all(subject)?;
  let at = |b: usize| snapfire_regex::utf16_index(subject, b);
  Ok(all.iter().map(|f| (0..f.len()).map(|g| f.group(g).map(|r| (at(r.start), at(r.end)))).collect()).collect())
}

fn atom() -> impl Strategy<Value = String> {
  prop::sample::select(vec![
    "a", "b", "A", "k", "s", "-", " ", "é", "É", "ſ", "😀", ".", "[ab]", "[^a]", "[a-c]", "[A-Z]", "[^]", "[é-ê]", r"\d", r"\w", r"\s", r"\W", r"\b", r"\B", "^", "$", r"\x41", r"é",
    r"\-", r"\.", r"\1", r"\2", r"\k<n>", "(?=a)", "(?!b)", "(?<=a)", "(?<!b)", "(?=(a))", "(?<=(b))", "(?i:a)", "(?-i:b)", "(?m:^)", "(?s:.)",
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
  prop::collection::vec(prop::sample::select(vec!['a', 'b', 'A', 'B', 'k', 'K', '\u{212A}', '-', ' ', '\n', '\r', '\u{2028}', 'é', 'É', 'ê', 'ſ', 'S', 's', '1', '_', '😀']), 0..12)
    .prop_map(|chars| chars.into_iter().collect())
}

fn flags() -> impl Strategy<Value = String> {
  prop_oneof![
    prop::sample::subsequence(vec!['i', 'm', 's', 'u'], 0..4).prop_map(|f| f.into_iter().collect::<String>()),
    prop::sample::subsequence(vec!['i', 'm', 's'], 0..3).prop_map(|f| format!("{}v", f.into_iter().collect::<String>())),
  ]
}

proptest! {
  #![proptest_config(ProptestConfig { cases: 8192, ..ProptestConfig::default() })]

  #[test]
  fn every_match_agrees_with_quickjs(pattern in pattern(), flags in flags(), subjects in prop::collection::vec(subject(), 1..4)) {
    for subject in subjects {
      let want = quickjs(&pattern, &flags, &subject);
      let got = ours(&pattern, &flags, &subject);
      match (&want, &got) {
        (Ok(w), Ok(g)) => prop_assert_eq!(g, w, "/{}/{} over {:?}", pattern, flags, subject),
        (Ok(_), Err(why)) if why.contains("surrogate pair") => {}
        // QuickJS takes a group name twice in one alternative, which ECMAScript 2025 refuses (V8 and regress refuse it too)
        (Ok(_), Err(why)) if why.contains("twice in one alternative") => {}
        (Ok(_), Err(why)) => prop_assert!(false, "/{}/{} over {:?}: QuickJS runs it and we refuse it: {}", pattern, flags, subject, why),
        (Err(_), _) => {}
      }
    }
  }
}

#[test]
fn fixed_cases_agree_with_quickjs() {
  let cases: &[(&str, &str, &str)] = &[
    (r"\d(?=(\d{3})+$)", "", "1234567"),
    (r"(?<=\$)\d+", "", "cost $42 and $7"),
    (r"(\w)\1", "", "hello aabb"),
    (r"(?<y>\d{4})-(?<m>\d\d)", "", "2026-10 and 1999-01"),
    (r"(\d)+", "", "a1b22c"),
    (r"\p{L}+", "v", "é1ab"),
    (r"(?<=(\d+)(\d+))$", "", "1053"),
    (r"(?<=\1(a))b", "", "aab"),
    (r"^(?:(a)|b)*$", "", "ab"),
    (r"(a|ab)(c|bcd)(d*)", "", "abcd"),
    (r"(?:(?<x>a)|(?<x>b))\k<x>", "", "aa bb ab"),
    (r"[\q{abc|d}x]", "v", "zabcdx"),
    (r"[\p{L}--[a-z]]+", "v", "abcDEFé"),
    (r"\b\w+\b", "iu", "ſtop kelvin \u{212A}"),
    (r"^.$", "", "😀"),
    (r"...", "", "a😀"),
    (r"a{,2}", "", "a{,2}"),
    (r"\101\8", "", "A8"),
    (r"(?i:É)é", "", "ÉéEé"),
    (r"[^\W\d]+", "", "ab12_c"),
    (r"(a*)*b", "", "aaaaaaaaaaaaaaaaaaaaaab"),
    (r"(?=(a+))a*b\1", "", "baaabac"),
    (r"(.*?)a(?!(a+)b\2c)\2(.*)", "", "baaabaac"),
  ];
  for (pattern, flags, subject) in cases {
    let want = quickjs(pattern, flags, subject);
    assert!(want.is_ok(), "QuickJS refuses /{pattern}/{flags}: {want:?}");
    assert_eq!(ours(pattern, flags, subject), want, "/{pattern}/{flags} over {subject:?}");
  }
}
