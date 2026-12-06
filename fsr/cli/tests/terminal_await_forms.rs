//! The forms an awaited value can be bound in, in a module async function and in a handler a terminal page runs.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use snapfire_fsr_cli::terminal::{key_event, Press, Session};
use snapfire_fsr_core::Value;

static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn app(page: &str) -> std::path::PathBuf {
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let app = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-terminal-await-forms-{}-{n}", std::process::id())).join("app");
  let _ = std::fs::remove_dir_all(&app);
  std::fs::create_dir_all(app.join("routes")).unwrap();
  std::fs::write(app.join("routes/page.tsx"), page).unwrap();
  app
}

fn press(c: char) -> Value {
  let Some(Press::Input(key)) = key_event(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)) else { panic!("{c} is input") };
  key
}

fn line(node: snapfire_fsr_terminal::Node) -> String {
  snapfire_fsr_terminal::render(&node, 60).lines()[0].trim_end().to_owned()
}

const HEAD: &str = "import { useEffect, useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nconst load = async (version: string) => ({ file: `strings-${version}.json`, dataVersion: 7 });\nconst pairOf = async (version: string) => [version, \"b\"];\nconst fileOf = async (version: string) => `strings-${version}.json`;\nconst refuse = async (why: string): Promise<string> => {\n  throw new Error(why);\n};\n\n";

#[test]
fn a_module_async_function_binds_an_awaited_value_to_object_and_array_patterns() {
  let page = format!("{HEAD}const sync = async (version: string) => {{\n  try {{\n    const {{ file, dataVersion }} = await load(version);\n    const [first, second = \"none\", third = \"none\"] = await pairOf(version);\n    let {{ dataVersion: kept }} = await load(version);\n    kept = kept + 1;\n    return `${{file}} ${{dataVersion}} ${{first}}${{second}}${{third}} ${{kept}}`;\n  }} catch (e) {{\n    return \"caught\";\n  }}\n}};\n\nexport default function Page() {{\n  const [text, setText] = useState(\"loading\");\n  useEffect(() => {{\n    const run = async () => {{\n      const said = await sync(\"1\");\n      setText(said);\n    }};\n    run();\n  }}, []);\n  return <Text>{{text}}</Text>;\n}}\n");
  let mut session = Session::open(&app(&page)).unwrap();
  session.view().unwrap();
  assert_eq!(line(session.view().unwrap()), "strings-1.json 7 1bnone 8");
}

#[test]
fn a_module_async_function_binds_awaited_patterns_across_a_later_await() {
  let page = format!("{HEAD}const both = async () => {{\n  const {{ file }} = await load(\"x\");\n  const {{ dataVersion }} = await load(\"y\");\n  return `${{file}} ${{dataVersion}}`;\n}};\n\nexport default function Page() {{\n  const [text, setText] = useState(\"loading\");\n  useEffect(() => {{\n    const run = async () => {{\n      const said = await both();\n      setText(said);\n    }};\n    run();\n  }}, []);\n  return <Text>{{text}}</Text>;\n}}\n");
  let mut session = Session::open(&app(&page)).unwrap();
  session.view().unwrap();
  assert_eq!(line(session.view().unwrap()), "strings-x.json 7");
}

#[test]
fn a_handler_binds_an_awaited_value_to_object_and_array_patterns() {
  let page = format!("{HEAD}export default function Page() {{\n  const [text, setText] = useState(\"ready\");\n  useInput(async (input) => {{\n    const {{ file, dataVersion }} = await load(input);\n    const [first, second] = await pairOf(input);\n    setText(`${{file}} ${{dataVersion}} ${{first}}${{second}}`);\n  }});\n  return <Text>{{text}}</Text>;\n}}\n");
  let mut session = Session::open(&app(&page)).unwrap();
  assert_eq!(line(session.view().unwrap()), "ready");
  session.press(&press('a')).unwrap();
  assert_eq!(line(session.view().unwrap()), "strings-a.json 7 ab");
}

#[test]
fn a_handler_assigns_an_awaited_value_to_a_local() {
  let page = format!("{HEAD}export default function Page() {{\n  const [text, setText] = useState(\"ready\");\n  useInput(async (input) => {{\n    let file = \"none\";\n    if (input === \"a\") {{\n      file = await fileOf(input);\n    }}\n    setText(file);\n  }});\n  return <Text>{{text}}</Text>;\n}}\n");
  let mut session = Session::open(&app(&page)).unwrap();
  session.press(&press('a')).unwrap();
  assert_eq!(line(session.view().unwrap()), "strings-a.json");
  session.press(&press('b')).unwrap();
  assert_eq!(line(session.view().unwrap()), "none");
}

#[test]
fn a_catch_around_an_await_binds_what_was_thrown_to_a_pattern() {
  let page = format!("{HEAD}const attempt = async (why: string) => {{\n  try {{\n    const said = await refuse(why);\n    return said;\n  }} catch ({{ message }}) {{\n    return `module ${{message}}`;\n  }}\n}};\n\nexport default function Page() {{\n  const [text, setText] = useState(\"ready\");\n  useInput(async (input) => {{\n    try {{\n      await refuse(input);\n    }} catch ({{ message }}) {{\n      const said = await attempt(message);\n      setText(`handler ${{message}} | ${{said}}`);\n    }}\n  }});\n  return <Text>{{text}}</Text>;\n}}\n");
  let mut session = Session::open(&app(&page)).unwrap();
  session.press(&press('q')).unwrap();
  assert_eq!(line(session.view().unwrap()), "handler q | module q");
}

#[test]
fn a_named_catch_parameter_keeps_what_was_thrown_across_an_await_in_the_catch() {
  let page = format!("{HEAD}const attempt = async (why: string) => {{\n  try {{\n    const said = await refuse(why);\n    return said;\n  }} catch (e) {{\n    const file = await fileOf(\"m\");\n    return `module ${{e.message}} ${{file}}`;\n  }}\n}};\n\nexport default function Page() {{\n  const [text, setText] = useState(\"ready\");\n  useInput(async (input) => {{\n    try {{\n      await refuse(input);\n    }} catch (e) {{\n      const said = await attempt(e.message);\n      setText(`handler ${{e.message}} | ${{said}}`);\n    }}\n  }});\n  return <Text>{{text}}</Text>;\n}}\n");
  let mut session = Session::open(&app(&page)).unwrap();
  session.press(&press('q')).unwrap();
  assert_eq!(line(session.view().unwrap()), "handler q | module q strings-m.json");
}

/// What `sync` answers when its body runs, with `note` and `later` answering what they are given.
fn module_said(body: &str) -> String {
  let page = format!("{HEAD}const note = (what: string) => what;\nconst later = async (what: string) => what;\n\nconst sync = async (version: string) => {{\n{body}\n}};\n\nexport default function Page() {{\n  const [text, setText] = useState(\"loading\");\n  useEffect(() => {{\n    const run = async () => {{\n      const said = await sync(\"1\");\n      setText(said);\n    }};\n    run();\n  }}, []);\n  return <Text>{{text}}</Text>;\n}}\n");
  let mut session = Session::open(&app(&page)).unwrap_or_else(|why| panic!("{body}: {why}"));
  session.view().unwrap();
  line(session.view().unwrap())
}

#[test]
fn an_await_inside_a_returned_object_in_a_try_whose_catch_awaits_is_taken() {
  let page = format!("{HEAD}const sync = async (version: string) => {{\n  try {{\n    return {{ file: (await load(version)).file, dataVersion: version }};\n  }} catch (e) {{\n    await refuse(\"again\");\n    return {{ file: \"none\", dataVersion: \"none\" }};\n  }}\n}};\n\nexport default function Page() {{\n  const [text, setText] = useState(\"loading\");\n  useEffect(() => {{\n    const run = async () => {{\n      const said = await sync(\"1\");\n      setText(`${{said.file}} ${{said.dataVersion}}`);\n    }};\n    run();\n  }}, []);\n  return <Text>{{text}}</Text>;\n}}\n");
  let mut session = Session::open(&app(&page)).unwrap_or_else(|why| panic!("{why}"));
  session.view().unwrap();
  assert_eq!(line(session.view().unwrap()), "strings-1.json 1");
}

#[test]
fn an_await_inside_an_expression_answers_into_its_place() {
  assert_eq!(module_said("  const parts = [note(\"a\"), await later(\"b\"), note(\"c\")];\n  return parts.join(\"\");"), "abc");
  assert_eq!(module_said("  const sum = note(\"1\") + (await later(\"2\")) + note(\"3\");\n  return sum;"), "123");
  assert_eq!(module_said("  return [note(\"x\"), await later(\"y\")].join(\"-\");"), "x-y");
  assert_eq!(module_said("  const both = `${note(\"p\")}${await later(\"q\")}`;\n  return both;"), "pq");
  assert_eq!(module_said("  const called = [note(\"m\"), await later(\"n\")].length + (await later(\"op\")).length;\n  return String(called);"), "4");
  assert_eq!(module_said("  return note(await later(\"z\"));"), "z");
}

#[test]
fn an_await_on_one_branch_of_a_condition_is_refused_naming_the_branch() {
  for (body, branch) in [("  const v = version === \"1\" && (await later(\"b\"));\n  return String(v);", "`&&`"), ("  const v = version === \"2\" ? await later(\"b\") : \"c\";\n  return v;", "`?`")] {
    let page = format!("{HEAD}const later = async (what: string) => what;\nconst sync = async (version: string) => {{\n{body}\n}};\n\nexport default function Page() {{\n  const [text, setText] = useState(\"loading\");\n  useEffect(() => {{\n    const run = async () => {{\n      setText(await sync(\"1\"));\n    }};\n    run();\n  }}, []);\n  return <Text>{{text}}</Text>;\n}}\n");
    let refused = Session::open(&app(&page)).err().unwrap_or_else(|| panic!("refused: {body}"));
    assert!(refused.contains("await") && refused.contains(branch) && !refused.contains("switch"), "{body}: {refused}");
  }
}
#[test]
fn a_local_function_called_after_an_await_answers_and_writes_what_it_closes_over() {
  let page = format!("{HEAD}const later = async (what: string) => what;\n\nconst sync = async () => {{\n  const order: string[] = [];\n  const note = (what: string) => {{\n    order.push(what);\n    return what;\n  }};\n  const b = await later(\"b\");\n  const c = note(\"c\");\n  return `${{b}}${{c}} | ${{order.join(\",\")}}`;\n}};\n\nexport default function Page() {{\n  const [text, setText] = useState(\"loading\");\n  useEffect(() => {{\n    const run = async () => {{\n      setText(await sync());\n    }};\n    run();\n  }}, []);\n  return <Text>{{text}}</Text>;\n}}\n");
  let mut session = Session::open(&app(&page)).unwrap_or_else(|why| panic!("{why}"));
  session.view().unwrap();
  assert_eq!(line(session.view().unwrap()), "bc | c");
}
