//! A terminal page's handlers and timers write files through `file` from `@snapfire/fsr/host`, inline or through a plain function that does.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use snapfire_fsr_cli::terminal::{key_event, Press, Session};

static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn app(files: &[(&str, &str)]) -> std::path::PathBuf {
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-terminal-file-writes-{}-{n}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  let app = root.join("app");
  for (name, source) in files {
    let path = app.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, source).unwrap();
  }
  app
}

/// The directory the page writes under, passed to it in the environment variable `var`.
fn written_under(var: &str) -> std::path::PathBuf {
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-terminal-file-writes-{}-{var}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  std::fs::create_dir_all(&dir).unwrap();
  unsafe { std::env::set_var(var, &dir) };
  dir
}

fn press(session: &mut Session, c: char) {
  let Some(Press::Input(input)) = key_event(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)) else { panic!("{c} is input") };
  session.press(&input).unwrap_or_else(|e| panic!("{e}"));
}

fn open(app: &std::path::Path) -> Session {
  let mut session = Session::open(app).unwrap_or_else(|e| panic!("{e}"));
  session.view().unwrap_or_else(|e| panic!("{e}"));
  session
}

const SAVE: &str = "function save(where: string, tasks: string[]) {\n  file.makeDir(path.dirname(where), { recursive: true });\n  file.write(where, JSON.stringify(tasks));\n}\n";

#[test]
fn a_handler_calling_a_plain_function_that_makes_a_directory_and_writes_a_file_writes_it() {
  let dir = written_under("FSR_TEST_PLAIN_SAVE");
  let page = format!("import {{ useState }} from \"react\";\nimport {{ file, path }} from \"@snapfire/fsr/host\";\nimport {{ system }} from \"@snapfire/fsr/terminal\";\nimport {{ Text, useInput }} from \"@snapfire/fsr/terminal/ink\";\n\n{SAVE}\nexport default function Tasks() {{\n  const where = path.join(system.env(\"FSR_TEST_PLAIN_SAVE\"), \"nested\", \"tasks.json\");\n  const [tasks, setTasks] = useState<string[]>([]);\n  useInput((input) => {{\n    const next = [...tasks, input];\n    setTasks(next);\n    save(where, next);\n  }});\n  return <Text>{{tasks.length}}</Text>;\n}}\n");
  let mut session = open(&app(&[("routes/page.tsx", &page)]));
  press(&mut session, 'a');
  press(&mut session, 'b');
  assert_eq!(std::fs::read_to_string(dir.join("nested/tasks.json")).unwrap(), "[\"a\",\"b\"]");
}

#[test]
fn a_handler_writing_a_file_inline_writes_it() {
  let dir = written_under("FSR_TEST_INLINE_SAVE");
  let page = "import { file, path } from \"@snapfire/fsr/host\";\nimport { system } from \"@snapfire/fsr/terminal\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Keys() {\n  const where = path.join(system.env(\"FSR_TEST_INLINE_SAVE\"), \"made\");\n  useInput((input) => {\n    file.makeDir(where, { recursive: true });\n    file.write(path.join(where, \"key.txt\"), input);\n  });\n  return <Text>keys</Text>;\n}\n";
  let mut session = open(&app(&[("routes/page.tsx", page)]));
  press(&mut session, 'k');
  assert_eq!(std::fs::read_to_string(dir.join("made/key.txt")).unwrap(), "k");
}

#[test]
fn a_handler_calling_an_imported_plain_function_that_writes_a_file_writes_it() {
  let dir = written_under("FSR_TEST_IMPORTED_SAVE");
  let store = format!("import {{ file, path }} from \"@snapfire/fsr/host\";\n\nexport {SAVE}");
  let page = "import { useState } from \"react\";\nimport { path } from \"@snapfire/fsr/host\";\nimport { system } from \"@snapfire/fsr/terminal\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\nimport { save } from \"../src/store\";\n\nexport default function Tasks() {\n  const where = path.join(system.env(\"FSR_TEST_IMPORTED_SAVE\"), \"tasks.json\");\n  const [tasks, setTasks] = useState<string[]>([]);\n  useInput((input) => {\n    const next = [...tasks, input];\n    setTasks(next);\n    save(where, next);\n  });\n  return <Text>{tasks.length}</Text>;\n}\n";
  let mut session = open(&app(&[("routes/page.tsx", page), ("src/store.ts", &store)]));
  press(&mut session, 'x');
  assert_eq!(std::fs::read_to_string(dir.join("tasks.json")).unwrap(), "[\"x\"]");
}

#[test]
fn a_timer_callback_calling_a_plain_function_that_writes_a_file_writes_it() {
  let dir = written_under("FSR_TEST_TIMER_SAVE");
  let page = format!("import {{ useEffect, useState }} from \"react\";\nimport {{ file, path }} from \"@snapfire/fsr/host\";\nimport {{ system }} from \"@snapfire/fsr/terminal\";\nimport {{ Text, useInput }} from \"@snapfire/fsr/terminal/ink\";\n\n{SAVE}\nexport default function Tasks() {{\n  const where = path.join(system.env(\"FSR_TEST_TIMER_SAVE\"), \"tasks.json\");\n  const [tasks, setTasks] = useState<string[]>([]);\n  const [saving, setSaving] = useState(false);\n  useInput((input) => {{\n    setTasks([...tasks, input]);\n    setSaving(true);\n  }});\n  useEffect(() => {{\n    if (!saving) return;\n    const timer = setTimeout(() => {{\n      save(where, tasks);\n      setSaving(false);\n    }}, 500);\n    return () => clearTimeout(timer);\n  }}, [tasks]);\n  return <Text>{{saving ? \"saving\" : \"saved\"}}</Text>;\n}}\n");
  let mut session = open(&app(&[("routes/page.tsx", &page)]));
  session.take_started();
  press(&mut session, 'q');
  let timers = session.take_started();
  assert_eq!(timers.len(), 1, "the effect starts one timer");
  session.fire(&timers[0]).unwrap_or_else(|e| panic!("{e}"));
  assert_eq!(std::fs::read_to_string(dir.join("tasks.json")).unwrap(), "[\"q\"]");
}
