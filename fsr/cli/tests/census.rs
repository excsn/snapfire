//! `fsr census`: every residue an application holds, counted by cause, where
//! `fsr build` stops at the first.

use std::path::PathBuf;

use snapfire_fsr_cli::{build, census, Options};

static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn app(files: &[(&str, &str)]) -> PathBuf {
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-census-{}-{n}-{nanos}", std::process::id()));
  std::fs::create_dir_all(dir.join("routes")).unwrap();
  std::fs::create_dir_all(dir.join("vendor")).unwrap();
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{"@snapfire/fsr/client/react":"/r","react":"/r","react-dom/client":"/d"}}"#).unwrap();
  std::fs::write(dir.join("vendor/.fsr-vendor.json"), r#"{"packages":{"react":{"version":"18.3.1"},"react-dom":{"version":"18.3.1"}}}"#).unwrap();
  for (name, source) in files {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, source).unwrap();
  }
  dir
}

#[test]
fn a_census_counts_every_residue_by_cause_where_a_build_stops_at_the_first() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>home</p>;\n}\n"),
    ("routes/a/page.tsx", "export default function Page() {\n  return <p>a</p>;\n}\n"),
    ("routes/a/page.loader.ts", "export async function load({ params }) {\n  let total = 0;\n  while (total < 3) total += 1;\n  return { total };\n}\n"),
    ("routes/b/page.tsx", "export default function Page() {\n  return <p>b</p>;\n}\n"),
    ("routes/b/page.loader.ts", "export async function load({ params }) {\n  let sum = 0;\n  while (sum < 9) sum += 1;\n  return { sum };\n}\n"),
  ]);
  assert!(build(&dir, &Options::default()).is_err(), "a build stops at the residue");

  let census = census::run(&[dir.clone()]);
  assert!(census.failed.is_empty(), "{census}");
  let counted: Vec<(&str, usize)> = census.refused.iter().map(|(cause, seen)| (cause.as_str(), seen.len())).collect();
  assert_eq!(counted.len(), 1, "one construct under two names is one cause: {census}");
  assert_eq!(counted[0].1, 2, "{census}");
  let mut at: Vec<&str> = census.refused.values().next().unwrap().iter().map(|s| s.at.as_str()).collect();
  at.sort();
  assert!(at[0].starts_with("routes/a/page.loader.ts:3:") && at[1].starts_with("routes/b/page.loader.ts:3:"), "{at:?}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_census_of_applications_that_lower_says_so() {
  let dir = app(&[("routes/page.tsx", "export default function Page() {\n  return <p>home</p>;\n}\n")]);
  let census = census::run(&[dir.clone()]);
  assert!(census.refused.is_empty() && census.client.is_empty() && census.foreign.is_empty() && census.failed.is_empty(), "{census}");
  assert!(census.to_string().contains("every module lowered"), "{census}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_detailed_census_says_under_each_place_what_was_refused_there_by_name() {
  let mut census = census::Census::default();
  census.apps = 1;
  for (at, message) in [("a.ts:1:1", "a call to `one`, which the build cannot follow"), ("b.ts:2:2", "a call to `two`, which the build cannot follow"), ("c.ts:3:3", "no names")] {
    let seen = census::Sighting::new("app", at, message);
    census.refused.entry(census::cause_of(message)).or_default().push(seen);
  }
  let detailed = census.detailed();
  assert!(detailed.contains("a.ts:1:1  app\n                  a call to `one`, which the build cannot follow\n"), "{detailed}");
  assert!(detailed.contains("b.ts:2:2  app\n                  a call to `two`, which the build cannot follow\n"), "{detailed}");
  assert!(detailed.contains("c.ts:3:3  app\n") && detailed.matches("no names").count() == 1, "a message with no name is its cause, written once: {detailed}");
  assert!(!census.listing(usize::MAX).contains("`one`"), "the plain listing keeps to causes");
}

#[test]
fn a_cause_counts_one_construct_under_any_name() {
  assert_eq!(census::cause_of("`total` is not bound here"), "`…` is not bound here");
  assert_eq!(census::cause_of("`a` as a whole; read `b`"), "`…` as a whole; read `…`");
  assert_eq!(census::cause_of("no names"), "no names");
  assert_eq!(census::cause_of("an open `tick"), "an open `…`");
}

#[test]
fn a_census_of_a_terminal_application_names_every_component_that_does_not_lower() {
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-census-terminal-{}-{nanos}", std::process::id()));
  let dir = root.join("app");
  let files = [
    ("config/fsr.common.toml", "[app]\nruns = \"terminal\"\n"),
    ("app/routes/page.tsx", "import { Box } from \"@snapfire/fsr/terminal/ink\";\nimport { One } from \"../src/One\";\nimport { Two } from \"../src/Two\";\nimport { Fine } from \"../src/Fine\";\n\nexport default function Page() {\n  return (\n    <Box flexDirection=\"column\">\n      <One />\n      <Fine />\n      <Two />\n    </Box>\n  );\n}\n"),
    ("app/src/One.tsx", "import { useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport function One() {\n  const [n, setN] = useState(0);\n  useInput(() => {\n    for (;;) {\n      setN(n + 1);\n    }\n  });\n  return <Text>{n}</Text>;\n}\n"),
    ("app/src/Two.tsx", "import { Text } from \"@snapfire/fsr/terminal/ink\";\n\nexport function Two() {\n  return <Text>{missing()}</Text>;\n}\n"),
    ("app/src/Fine.tsx", "import { Text } from \"@snapfire/fsr/terminal/ink\";\n\nexport function Fine() {\n  return <Text>fine</Text>;\n}\n"),
  ];
  for (name, source) in files {
    let path = root.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, source).unwrap();
  }
  let stopped = build(&dir, &Options::default()).err().map(|e| e.to_string()).unwrap_or_default();
  assert!(stopped.contains("src/One.tsx#One") && !stopped.contains("src/Two.tsx"), "a build stops at the first component: {stopped}");

  let census = census::run(&[dir.clone()]);
  let mut at: Vec<&str> = census.refused.values().flatten().map(|s| s.at.as_str()).collect();
  at.sort();
  assert_eq!(at.len(), 2, "{census}");
  assert!(at[0].starts_with("src/One.tsx:7:") && at[1].starts_with("src/Two.tsx:4:"), "{at:?}");
  assert_eq!(census.refused.len(), 2, "two causes: {census}");
  assert!(census.failed.is_empty(), "{census}");
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_census_of_a_terminal_application_names_every_statement_a_handler_refuses() {
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-census-statements-{}-{nanos}", std::process::id()));
  let dir = root.join("app");
  let files = [
    ("config/fsr.common.toml", "[app]\nruns = \"terminal\"\n"),
    ("app/routes/page.tsx", "import { useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Page() {\n  const [n, setN] = useState(0);\n  useInput((input) => {\n    outer: n;\n    const xs = [n];\n    debugger;\n    if (input === \"a\") {\n      missing();\n    }\n    const got = absent();\n    setN(got + xs[0]);\n  });\n  return <Text>{n}</Text>;\n}\n"),
  ];
  for (name, source) in files {
    let path = root.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, source).unwrap();
  }
  let stopped = build(&dir, &Options::default()).err().map(|e| e.to_string()).unwrap_or_default();
  assert!(stopped.starts_with("`routes/page.tsx#default` does not lower, so only a browser could render it: routes/page.tsx:7:5: a statement a handler cannot hold"), "a page is refused as a component it places is: {stopped}");
  let census = census::run(&[dir.clone()]);
  let mut lines: Vec<u32> = census.refused.values().flatten().map(|s| s.at.split(':').nth(1).unwrap().parse().unwrap()).collect();
  lines.sort();
  assert_eq!(lines, [7, 9, 11, 13], "each refused statement once. The read of a name a refused statement declared adds nothing: {census}");
  assert!(census.failed.is_empty(), "{census}");
  std::fs::remove_dir_all(&root).unwrap();
}
