//! A promise chain in an async function is written with `await`, each callback bound to a name the build calls.

use snapfire_fsr_migrate::{migrate, Tree};

fn tree(files: &[(&str, &str)]) -> Tree {
  let mut t = Tree::new();
  for (p, s) in files {
    t.insert(*p, *s);
  }
  t
}

const PACKAGE: &str = r#"{ "name": "tool", "type": "module", "dependencies": { "ink": "^5", "react": "^18" } }"#;
const ENTRY: &str = "import React from 'react';\nimport {render, Text} from 'ink';\n\nrender(<Text>hi</Text>);\n";

fn migrated(data: &str) -> (String, Vec<String>) {
  let t = tree(&[("package.json", PACKAGE), ("src/cli.tsx", ENTRY), ("src/data.ts", data)]);
  let (out, report) = migrate(&t);
  (out.text("app/src/data.ts").unwrap().to_owned(), report.notes.iter().map(|n| format!("{}:{}: {}", n.file, n.line, n.message)).collect())
}

#[test]
fn then_calls_its_callback_with_the_awaited_value() {
  let (out, notes) = migrated("export async function load(read) {\n  const text = await read().then((r) => r.trim()).then(parse);\n  return text;\n}\nconst parse = (s) => s.length;\n");
  assert_eq!(out, "export async function load(read) {\n  const $then1 = (r) => r.trim();\n  const text = await parse(await $then1(await read()));\n  return text;\n}\nconst parse = (s) => s.length;\n", "{notes:?}");
  assert!(notes.is_empty(), "{notes:?}");
}

#[test]
fn catch_and_finally_become_a_try() {
  let (out, notes) = migrated("export async function load(read, done) {\n  let n = await read().then(count).catch((e) => 0).finally(done);\n  return n;\n}\nconst count = (s) => s.length;\n");
  assert_eq!(
    out,
    "export async function load(read, done) {\n  let $settled1;\n  try {\n    let $settled2;\n    const $then3 = (e) => 0;\n    try {\n      $settled2 = await count(await read());\n    } catch ($caught4) {\n      $settled2 = await $then3($caught4);\n    }\n    $settled1 = $settled2;\n  } finally {\n    await done();\n  }\n  let n = $settled1;\n  return n;\n}\nconst count = (s) => s.length;\n",
    "{notes:?}"
  );
  assert!(notes.is_empty(), "{notes:?}");
}

#[test]
fn a_returned_chain_and_an_awaited_one_are_written_too() {
  let (out, notes) = migrated("export async function load(read, log) {\n  await read().then(log);\n  return read().then(String);\n}\n");
  assert_eq!(out, "export async function load(read, log) {\n  await log(await read());\n  return await String(await read());\n}\n", "{notes:?}");
  assert!(notes.is_empty(), "{notes:?}");
}

#[test]
fn a_chain_the_pass_cannot_write_is_left_with_a_note() {
  let source = "export function load(read) {\n  return read().then(String);\n}\nexport async function both(read) {\n  const v = await read().then(String, () => \"\");\n  const later = read().then(String);\n  return v;\n}\n";
  let (out, notes) = migrated(source);
  assert_eq!(out, source);
  assert_eq!(notes.len(), 3, "{notes:?}");
  assert!(notes[0].contains("outside an async function"), "{notes:?}");
  assert!(notes[1].contains("rejection handler"), "{notes:?}");
  assert!(notes[2].contains("not awaited or returned whole"), "{notes:?}");
}

#[test]
fn a_chain_that_is_a_statement_of_its_own_runs_in_an_async_function_called_in_place() {
  let source = "export function start(setLoad) {\n  fetchIndex()\n    .then(entries => {\n      setLoad({ status: 'loaded', entries });\n    })\n    .catch((err: Error) => {\n      setLoad({ status: 'error', message: err.message });\n    });\n}\n";
  let (out, notes) = migrated(source);
  assert_eq!(out, "export function start(setLoad) {\n  void (async () => {\n    try {\n      const entries = await fetchIndex();\n      setLoad({ status: 'loaded', entries });\n    } catch ($caught1) {\n      const err = $caught1 as Error;\n      setLoad({ status: 'error', message: err.message });\n    }\n  })();\n}\n", "{notes:?}");
  assert!(notes.is_empty(), "{notes:?}");
}

#[test]
fn a_statement_chain_calls_a_named_callback_and_takes_a_catch_and_a_finally() {
  let source = "export function start(load, show, fail, done) {\n  load().then(show).catch(err => {\n    fail(err);\n  }).finally(done);\n}\n";
  let (out, notes) = migrated(source);
  assert_eq!(out, "export function start(load, show, fail, done) {\n  void (async () => {\n    try {\n      try {\n        await show(await load());\n      } catch (err: any) {\n        fail(err);\n      }\n    } finally {\n      await done();\n    }\n  })();\n}\n", "{notes:?}");
  assert!(notes.is_empty(), "{notes:?}");
}

#[test]
fn a_statement_chain_whose_callback_returns_to_another_then_keeps_the_callback_as_a_function() {
  let source = "export async function start(read, use) {\n  read().then((r) => {\n    if (!r) return 0;\n    return r;\n  }).then(use);\n}\n";
  let (out, notes) = migrated(source);
  assert_eq!(out, "export async function start(read, use) {\n  void (async () => {\n    const $then1 = (r) => {\n    if (!r) return 0;\n    return r;\n  };\n    await use(await $then1(await read()));\n  })();\n}\n", "{notes:?}");
  assert!(notes.is_empty(), "{notes:?}");
}

#[test]
fn the_last_then_of_a_statement_chain_runs_as_its_own_statements_when_it_returns_or_is_async() {
  let source = "export function start(read, use, clear, fail) {\n  read().then(async (r) => {\n    if (!r) {\n      use(null);\n      return;\n    }\n    await clear();\n    use(r);\n  });\n  read().then((r) => {\n    if (!r) return;\n    use(r);\n  }).catch((e) => {\n    if (!e) return;\n    fail(e);\n  });\n}\n";
  let (out, notes) = migrated(source);
  assert_eq!(out, "export function start(read, use, clear, fail) {\n  void (async () => {\n    const r = await read();\n    if (!r) {\n      use(null);\n      return;\n    }\n    await clear();\n    use(r);\n  })();\n  void (async () => {\n    try {\n      const r = await read();\n      if (!r) return;\n      use(r);\n    } catch (e: any) {\n      if (!e) return;\n      fail(e);\n    }\n  })();\n}\n", "{notes:?}");
  assert!(notes.is_empty(), "{notes:?}");
}

fn page(name: &str, source: &str) -> String {
  let t = tree(&[("package.json", r#"{ "dependencies": { "next": "latest" } }"#), (&format!("pages/{name}"), source)]);
  let (out, _) = migrate(&t);
  out.text(&format!("app/routes/{}", name.replace("index", "page"))).unwrap().to_owned()
}

#[test]
fn a_chain_in_an_effect_or_an_event_handler_stays_as_written() {
  let effect = "  useEffect(() => {\n    navigator.serviceWorker.register(\"/sw.js\").then((r) => console.log(r.scope)).catch((err) => console.log(err));\n  }, []);\n";
  let click = "<button onClick={() => { fetch(\"/api\").then((r) => r.json()).then(setData); }}>Go</button>";
  let out = page("index.tsx", &format!("import {{ useEffect, useState }} from \"react\";\n\nexport default function Home() {{\n  const [data, setData] = useState(null);\n{effect}  return <main>{click}{{data}}</main>;\n}}\n"));
  assert!(out.contains(effect), "{out}");
  assert!(out.contains(click), "{out}");
}

#[test]
fn a_catch_in_a_javascript_file_takes_no_type() {
  let source = "export function start(load, fail) {\n  load().catch((error) => {\n    fail(error);\n  });\n}\n";
  let t = tree(&[("package.json", r#"{ "dependencies": { "next": "latest" } }"#), ("pages/index.js", "import { start } from \"../lib/start\";\n\nexport default function Home() {\n  return <p>{String(start)}</p>;\n}\n"), ("lib/start.js", source)]);
  let (out, _) = migrate(&t);
  let text = out.text("app/src/lib/start.js").unwrap();
  assert!(text.contains("catch (error) {") && !text.contains(": any"), "{text}");
}
