//! `fsr dev --terminal`: the root page lowered, drawn and stepped by keys read the way Ink reads them.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use snapfire_fsr_cli::terminal::{key_event, Press, Report, Session};
use snapfire_fsr_core::Value;

const COUNTER: &str = "import { useState } from \"react\";\nimport { Box, Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Counter() {\n  const [count, setCount] = useState(0);\n  useInput((input, key) => {\n    if (input === \"+\" || key.upArrow) setCount(count + 1);\n  });\n  return (\n    <Box borderStyle=\"round\" paddingX={1}>\n      <Text>Count: {count}</Text>\n    </Box>\n  );\n}\n";

static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn app(page: &str) -> std::path::PathBuf {
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let app = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-terminal-{}-{n}", std::process::id())).join("app");
  let _ = std::fs::remove_dir_all(&app);
  std::fs::create_dir_all(app.join("routes")).unwrap();
  std::fs::write(app.join("routes/page.tsx"), page).unwrap();
  app
}

fn middle(session: &mut Session) -> String {
  let node = session.view().unwrap();
  snapfire_fsr_terminal::render(&node, 20).lines()[1].clone()
}

#[test]
fn a_session_draws_the_root_page_steps_it_on_a_key_and_keeps_its_state_across_a_reload() {
  let app = app(COUNTER);
  let mut session = Session::open(&app).unwrap();
  assert_eq!(middle(&mut session), "│ Count: 0         │");
  let Some(Press::Input(plus)) = key_event(KeyEvent::new(KeyCode::Char('+'), KeyModifiers::NONE)) else { panic!("+ is input") };
  session.press(&plus).unwrap();
  assert_eq!(middle(&mut session), "│ Count: 1         │");
  std::fs::write(app.join("routes/page.tsx"), COUNTER.replace("Count:", "Total:")).unwrap();
  session.reload().unwrap();
  assert_eq!(middle(&mut session), "│ Total: 1         │", "a reload keeps the state");
}

#[test]
fn a_page_that_is_not_ink_says_so() {
  let mut session = Session::open(&app("export default function Page() {\n  return <div>web</div>;\n}\n")).unwrap();
  assert!(session.view().unwrap_err().contains("div"));
}

#[test]
fn keys_read_as_ink_reads_them() {
  let field = |press: Option<Press>, path: &[&str]| -> Value {
    let Some(Press::Input(Value::Map(mut map))) = press else { panic!("an input") };
    for name in &path[..path.len() - 1] {
      let Some(Value::Map(inner)) = map.get(*name).cloned() else { panic!("{name}") };
      map = inner;
    }
    map[path[path.len() - 1]].clone()
  };
  let plain = |code| key_event(KeyEvent::new(code, KeyModifiers::NONE));
  assert_eq!(field(plain(KeyCode::Char('a')), &["input"]), Value::Str("a".into()));
  assert_eq!(field(plain(KeyCode::Char('a')), &["key", "ctrl"]), Value::Bool(false));
  assert_eq!(field(plain(KeyCode::Up), &["key", "upArrow"]), Value::Bool(true));
  assert_eq!(field(plain(KeyCode::Up), &["input"]), Value::Str("".into()));
  assert_eq!(field(plain(KeyCode::Enter), &["key", "return"]), Value::Bool(true));
  assert_eq!(field(key_event(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT)), &["key", "tab"]), Value::Bool(true));
  assert_eq!(field(key_event(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL)), &["key", "ctrl"]), Value::Bool(true));
  assert!(matches!(key_event(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)), Some(Press::Exit)), "Ctrl-C exits, as Ink's exitOnCtrlC does");
}

#[test]
fn a_session_lists_the_timers_its_page_started_and_a_fired_one_steps_the_state() {
  use std::time::Duration;
  let clock = "import { useEffect, useState } from \"react\";\nimport { Text } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Clock() {\n  const [ticks, setTicks] = useState(0);\n  useEffect(() => {\n    const timer = setInterval(() => setTicks((t) => t + 1), 100);\n    return () => clearInterval(timer);\n  }, []);\n  useEffect(() => {\n    setTimeout(() => setTicks(100), 2000);\n  }, []);\n  return <Text>ticks {ticks}</Text>;\n}\n";
  let mut session = Session::open(&app(clock)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 20).lines()[0].clone();
  assert_eq!(line(session.view().unwrap()), "ticks 0");
  let timers = session.take_started();
  assert_eq!(timers.iter().map(|t| (t.path.as_str(), t.every, t.repeats)).collect::<Vec<_>>(), [("", Duration::from_millis(100), true), ("", Duration::from_millis(2000), false)]);
  session.fire(&timers[0]).unwrap();
  assert_eq!(line(session.fire(&timers[0]).unwrap()), "ticks 2");
  assert_eq!(line(session.fire(&timers[1]).unwrap()), "ticks 100");
}

#[test]
fn a_timer_a_mount_effect_starts_reads_the_values_of_the_render_that_started_it() {
  let page = "import { useEffect, useState } from \"react\";\nimport { Text } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Clock() {\n  const [now, setNow] = useState(0);\n  useEffect(() => {\n    const timer = setInterval(() => setNow(now + 1), 1000);\n    return () => clearInterval(timer);\n  }, []);\n  return <Text>now {now}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 20).lines()[0].trim_end().to_owned();
  assert_eq!(line(session.view().unwrap()), "now 0");
  let timers = session.take_started();
  session.fire(&timers[0]).unwrap();
  assert_eq!(line(session.fire(&timers[0]).unwrap()), "now 1", "the callback holds the first render's now, as in React");
}

#[test]
fn a_mount_timer_on_a_callback_the_component_holds_runs_it() {
  let page = "import { useCallback, useEffect, useState } from \"react\";\nimport { Text } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Ticks() {\n  const [n, setN] = useState(0);\n  const tick = useCallback(() => {\n    setN((n) => n + 1);\n  }, []);\n  useEffect(() => {\n    const timer = setInterval(tick, 100);\n    return () => clearInterval(timer);\n  }, [tick]);\n  return <Text>ticks {n}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 20).lines()[0].trim_end().to_owned();
  assert_eq!(line(session.view().unwrap()), "ticks 0");
  let timers = session.take_started();
  session.fire(&timers[0]).unwrap();
  assert_eq!(line(session.fire(&timers[0]).unwrap()), "ticks 2");
}

#[test]
fn a_component_that_would_render_in_a_browser_refuses_the_page_naming_it() {
  let page = "import { Box, Text } from \"@snapfire/fsr/terminal/ink\";\nimport { measureElement } from \"@snapfire/fsr/terminal/ink\";\n\nfunction Item() {\n  const { width } = measureElement(null);\n  return <Text>{width}</Text>;\n}\n\nexport default function Page() {\n  return <Box><Item /></Box>;\n}\n";
  let why = Session::open(&app(page)).err().expect("refused");
  assert!(why.contains("Item") && why.contains("measureElement"), "{why}");
}

#[test]
fn a_page_refused_when_the_session_opens_shows_why_and_opens_once_it_is_fixed() {
  let page = "import { Text } from \"@snapfire/fsr/terminal/ink\";\nimport { measureElement } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Page() {\n  const { width } = measureElement(null);\n  return <Text>{width}</Text>;\n}\n";
  let app = app(page);
  let mut shown = Vec::new();
  let session = snapfire_fsr_cli::terminal::open_watching(&app, &[], |why| {
    shown.push(why.to_owned());
    std::fs::write(app.join("routes/page.tsx"), "import { Text } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Page() {\n  return <Text>fixed</Text>;\n}\n")?;
    Ok(true)
  });
  let mut session = session.unwrap().expect("opened after the edit");
  assert!(shown.len() == 1 && shown[0].contains("measureElement"), "{shown:?}");
  assert_eq!(snapfire_fsr_terminal::render(&session.view().unwrap(), 10).lines()[0].trim_end(), "fixed");
}

#[test]
fn a_session_has_exited_once_the_page_calls_exit() {
  let quits = "import { Text, useApp, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Quits() {\n  const { exit: leave } = useApp();\n  useInput((input) => {\n    if (input === \"q\") leave();\n  });\n  return <Text>press q</Text>;\n}\n";
  let mut session = Session::open(&app(quits)).unwrap();
  session.view().unwrap();
  assert!(!session.exited());
  let Some(Press::Input(q)) = key_event(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE)) else { panic!() };
  session.press(&q).unwrap();
  assert!(session.exited());
}

#[test]
fn a_session_draws_at_the_terminal_size_and_prints_what_the_page_writes_above_it() {
  let page = "import { useEffect } from \"react\";\nimport { Text, useStdout, useWindowSize } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Sized() {\n  const { write } = useStdout();\n  const { columns } = useWindowSize();\n  useEffect(() => {\n    const timer = setInterval(() => write(\"hello\\n\"), 500);\n    return () => clearInterval(timer);\n  }, [write]);\n  return <Text>width {columns}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  session.resize(120, 40);
  let lines = |node| snapfire_fsr_terminal::render(&node, 30).lines();
  assert_eq!(lines(session.view().unwrap()), ["width 120"]);
  let timers = session.take_started();
  session.fire(&timers[0]).unwrap();
  assert_eq!(lines(session.fire(&timers[0]).unwrap()), ["hello", "hello", "width 120"]);
}

const NESTED: &str = "import { useEffect, useState } from \"react\";\nimport { Box, Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nfunction Counter({ label }: { label: string }) {\n  const [count, setCount] = useState(0);\n  useInput((input) => {\n    if (input === \"+\") setCount(count + 1);\n  });\n  return <Text>{label}: {count}</Text>;\n}\n\nfunction Ticker() {\n  const [ticks, setTicks] = useState(0);\n  useEffect(() => {\n    const timer = setInterval(() => setTicks((n) => n + 1), 50);\n    return () => clearInterval(timer);\n  }, []);\n  return <Text>ticks: {ticks}</Text>;\n}\n\nexport default function Page() {\n  return (\n    <Box flexDirection=\"column\">\n      <Counter label=\"a\" />\n      <Counter label=\"b\" />\n      <Ticker />\n    </Box>\n  );\n}\n";

#[test]
fn a_stateful_component_a_page_places_draws_in_place_and_every_one_steps() {
  let mut session = Session::open(&app(NESTED)).unwrap();
  let lines = |session: &mut Session| snapfire_fsr_terminal::render(&session.view().unwrap(), 20).lines().iter().map(|line| line.trim_end().to_owned()).collect::<Vec<_>>();
  assert_eq!(lines(&mut session), ["a: 0", "b: 0", "ticks: 0"]);
  let Some(Press::Input(plus)) = key_event(KeyEvent::new(KeyCode::Char('+'), KeyModifiers::NONE)) else { panic!("+ is input") };
  session.press(&plus).unwrap();
  assert_eq!(lines(&mut session), ["a: 1", "b: 1", "ticks: 0"], "every useInput hears a key, as in Ink");
  let timers = session.take_started();
  assert_eq!(timers.len(), 1);
  session.fire(&timers[0]).unwrap();
  assert_eq!(lines(&mut session), ["a: 1", "b: 1", "ticks: 1"]);
}

const CLOSES: &str = "import { useState } from \"react\";\nimport { Box, Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nfunction Field({ onDone }: { onDone: () => void }) {\n  const [typed, setTyped] = useState(\"\");\n  useInput((input, key) => {\n    if (key.return) onDone();\n    else setTyped(typed + input);\n  });\n  return <Text>field: {typed}</Text>;\n}\n\nexport default function Page() {\n  const [open, setOpen] = useState(false);\n  useInput((input, key) => {\n    if (!open && input === \"a\") setOpen(true);\n    if (key.escape) setOpen(false);\n  });\n  return (\n    <Box flexDirection=\"column\">\n      <Text>{open ? \"open\" : \"closed\"}</Text>\n      {open ? <Field onDone={() => setOpen(false)} /> : null}\n    </Box>\n  );\n}\n";

#[test]
fn a_key_runs_only_the_handlers_of_components_still_rendered_when_their_turn_comes() {
  let mut session = Session::open(&app(CLOSES)).unwrap();
  let lines = |session: &mut Session| snapfire_fsr_terminal::render(&session.view().unwrap(), 20).lines().iter().map(|line| line.trim_end().to_owned()).filter(|line| !line.is_empty()).collect::<Vec<_>>();
  let press = |session: &mut Session, code| {
    let Some(Press::Input(press)) = key_event(KeyEvent::new(code, KeyModifiers::NONE)) else { panic!("{code:?} is input") };
    session.press(&press)
  };
  press(&mut session, KeyCode::Char('a')).unwrap();
  assert_eq!(lines(&mut session), ["open", "field:"], "a component the key mounts does not hear that key");
  press(&mut session, KeyCode::Char('b')).unwrap();
  assert_eq!(lines(&mut session), ["open", "field: b"]);
  press(&mut session, KeyCode::Esc).expect("the field the page's handler closed is not run");
  assert_eq!(lines(&mut session), ["closed"]);
  press(&mut session, KeyCode::Char('a')).unwrap();
  press(&mut session, KeyCode::Enter).expect("a field that closes itself on a key");
  assert_eq!(lines(&mut session), ["closed"]);
}

const FOCUS: &str = "import { Box, Text, useFocus, useFocusManager, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nfunction Item({ label, id }: { label: string; id?: string }) {\n  const { isFocused } = useFocus({ id });\n  return <Text>{label}{isFocused ? \" *\" : \"\"}</Text>;\n}\n\nexport default function Page() {\n  const { focus } = useFocusManager();\n  useInput((input) => {\n    if (input === \"3\") focus(\"third\");\n  });\n  return (\n    <Box flexDirection=\"column\">\n      <Item label=\"one\" />\n      <Item label=\"two\" />\n      <Item label=\"three\" id=\"third\" />\n    </Box>\n  );\n}\n";

#[test]
fn tab_moves_the_focus_through_the_focusables_in_order_and_focus_names_one() {
  let mut session = Session::open(&app(FOCUS)).unwrap();
  let lines = |node| snapfire_fsr_terminal::render(&node, 20).lines().iter().map(|line| line.trim_end().to_owned()).collect::<Vec<_>>();
  let press = |code, modifiers| match key_event(KeyEvent::new(code, modifiers)) {
    Some(Press::Input(press)) => press,
    _ => panic!("an input"),
  };
  assert_eq!(lines(session.view().unwrap()), ["one", "two", "three"]);
  assert_eq!(lines(session.press(&press(KeyCode::Tab, KeyModifiers::NONE)).unwrap()), ["one *", "two", "three"]);
  assert_eq!(lines(session.press(&press(KeyCode::Tab, KeyModifiers::NONE)).unwrap()), ["one", "two *", "three"]);
  assert_eq!(lines(session.press(&press(KeyCode::BackTab, KeyModifiers::SHIFT)).unwrap()), ["one *", "two", "three"]);
  assert_eq!(lines(session.press(&press(KeyCode::BackTab, KeyModifiers::SHIFT)).unwrap()), ["one", "two", "three *"], "Shift+Tab from the first wraps to the last");
  assert_eq!(lines(session.press(&press(KeyCode::Esc, KeyModifiers::NONE)).unwrap()), ["one", "two", "three"]);
  assert_eq!(lines(session.press(&press(KeyCode::Char('3'), KeyModifiers::NONE)).unwrap()), ["one", "two", "three *"]);
}

#[test]
fn esc_clears_the_focus_an_autofocused_item_took_when_it_mounted() {
  let page = FOCUS.replace("useFocus({ id })", "useFocus({ id, autoFocus: label === \"two\" })");
  let mut session = Session::open(&app(&page)).unwrap();
  let lines = |node| snapfire_fsr_terminal::render(&node, 20).lines().iter().map(|line| line.trim_end().to_owned()).collect::<Vec<_>>();
  let press = |code| match key_event(KeyEvent::new(code, KeyModifiers::NONE)) {
    Some(Press::Input(press)) => press,
    _ => panic!("an input"),
  };
  assert_eq!(lines(session.view().unwrap()), ["one", "two *", "three"]);
  assert_eq!(lines(session.press(&press(KeyCode::Esc)).unwrap()), ["one", "two", "three"]);
  assert_eq!(lines(session.press(&press(KeyCode::Char('x'))).unwrap()), ["one", "two", "three"], "Ink autofocuses on mount only");
}

const SEARCH: &str = "import { useState, useTransition } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nconst segmenter = new Intl.Segmenter(undefined, { granularity: \"grapheme\" });\n\nfunction deleteLastGrapheme(text: string): string {\n  const last = segmenter.segment(text).containing(text.length - 1);\n  return text.slice(0, last?.index ?? 0);\n}\n\nexport default function Search() {\n  const [query, setQuery] = useState(\"\");\n  const [deferred, setDeferred] = useState(\"\");\n  const [isPending, startTransition] = useTransition();\n  useInput((input, key) => {\n    if (key.backspace) {\n      setQuery(deleteLastGrapheme);\n      startTransition(() => {\n        setDeferred(deleteLastGrapheme);\n      });\n    } else if (input !== \"\") {\n      setQuery((q) => q + input);\n      startTransition(() => setDeferred((q) => q + input));\n    }\n  });\n  return <Text>{query}|{deferred}|{isPending ? \"pending\" : \"done\"}</Text>;\n}\n";

#[test]
fn a_backspace_deletes_the_last_grapheme_and_a_transition_runs_in_place() {
  let mut session = Session::open(&app(SEARCH)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 30).lines()[0].clone();
  let press = |code| match key_event(KeyEvent::new(code, KeyModifiers::NONE)) {
    Some(Press::Input(press)) => press,
    _ => panic!("an input"),
  };
  session.press(&press(KeyCode::Char('a'))).unwrap();
  assert_eq!(line(session.press(&press(KeyCode::Char('👍'))).unwrap()), "a👍|a👍|done");
  assert_eq!(line(session.press(&press(KeyCode::Backspace)).unwrap()), "a|a|done", "the emoji is one grapheme of two UTF-16 units");
}

#[test]
fn a_ref_written_while_rendering_keeps_the_value_for_the_next_render() {
  let page = "import { useRef, useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Even() {\n  const [n, setN] = useState(0);\n  const last = useRef(0);\n  if (n % 2 === 0) {\n    last.current = n;\n  }\n  useInput(() => setN(n + 1));\n  return <Text>{n} {last.current}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 20).lines()[0].clone();
  let Some(Press::Input(key)) = key_event(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)) else { panic!("x is input") };
  assert_eq!(line(session.view().unwrap()), "0 0");
  assert_eq!(line(session.press(&key).unwrap()), "1 0");
  assert_eq!(line(session.press(&key).unwrap()), "2 2");
  assert_eq!(line(session.press(&key).unwrap()), "3 2");
}

#[test]
fn a_mount_effect_runs_once_and_a_timer_its_function_restarts_counts_with_its_own_let() {
  let page = "import { useEffect, useState } from \"react\";\nimport { Text } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Tests() {\n  const [done, setDone] = useState(0);\n  useEffect(() => {\n    let completed = 0;\n    let timer: ReturnType<typeof setTimeout> | undefined;\n    const run = () => {\n      if (completed++ >= 3) {\n        return;\n      }\n      setDone((n) => n + 1);\n      timer = setTimeout(run, 100);\n    };\n    run();\n    return () => clearTimeout(timer);\n  }, []);\n  return <Text>done {done}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 20).lines()[0].clone();
  assert_eq!(line(session.view().unwrap()), "done 1", "the effect ran its function once on mount");
  for done in 2..=3 {
    let started = session.take_started();
    assert_eq!(started.len(), 1, "the function started one timeout");
    assert_eq!(started[0].every, std::time::Duration::from_millis(100));
    assert_eq!(line(session.fire(&started[0]).unwrap()), format!("done {done}"));
  }
  let last = session.take_started();
  assert_eq!(line(session.fire(&last[0]).unwrap()), "done 3", "the fourth run returns early");
  assert!(session.take_started().is_empty(), "and starts no timer");
}

#[test]
fn static_draws_its_items_in_a_column_above_the_rest() {
  let page = "import { useState } from \"react\";\nimport { Box, Static, Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Log() {\n  const [done, setDone] = useState([\"a\"]);\n  useInput(() => setDone((d) => [...d, `t${d.length}`]));\n  return (\n    <>\n      <Static items={done} style={{ paddingLeft: 1 }}>\n        {(item, i) => <Text key={item}>✔ {i} {item}</Text>}\n      </Static>\n      <Text>count {done.length}</Text>\n    </>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let lines = |node| snapfire_fsr_terminal::render(&node, 20).lines().iter().map(|l| l.trim_end().to_owned()).collect::<Vec<_>>();
  assert_eq!(lines(session.view().unwrap())[..2], [" ✔ 0 a", "count 1"]);
  let Some(Press::Input(key)) = key_event(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)) else { panic!("x is input") };
  assert_eq!(lines(session.press(&key).unwrap())[..3], [" ✔ 0 a", " ✔ 1 t1", "count 2"]);
}

#[test]
fn use_box_metrics_reads_the_layout_and_a_content_offset_scrolls_a_hidden_overflow() {
  let page = "import { useRef, useState } from \"react\";\nimport { Box, Text, useBoxMetrics, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Scroll() {\n  const ref = useRef(null);\n  const contentRef = useRef(null);\n  const { clientHeight } = useBoxMetrics(ref);\n  const content = useBoxMetrics(contentRef);\n  const [top, setTop] = useState(0);\n  const max = Math.max(0, content.height - clientHeight);\n  useInput(() => setTop((t) => Math.min(max, t + 1)));\n  return (\n    <Box flexDirection=\"column\">\n      <Box ref={ref} height={4} overflow=\"hidden\" contentOffsetY={top} borderStyle=\"round\" flexDirection=\"column\">\n        <Box ref={contentRef} flexDirection=\"column\" flexShrink={0}>\n          <Text>a</Text>\n          <Text>b</Text>\n          <Text>c</Text>\n        </Box>\n      </Box>\n      <Text>{top}/{max}</Text>\n    </Box>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let lines = |node| snapfire_fsr_terminal::render(&node, 6).lines().iter().map(|l| l.trim_end().to_owned()).collect::<Vec<_>>();
  assert_eq!(lines(session.view().unwrap()), ["╭────╮", "│a   │", "│b   │", "╰────╯", "0/1"]);
  let Some(Press::Input(key)) = key_event(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)) else { panic!("down is input") };
  assert_eq!(lines(session.press(&key).unwrap()), ["╭────╮", "│b   │", "│c   │", "╰────╯", "1/1"]);
  assert_eq!(lines(session.press(&key).unwrap())[4], "1/1", "clamped at the bottom");
}

#[test]
fn the_cursor_goes_where_the_page_set_it_and_is_hidden_when_it_sets_none() {
  let page = "import { useState } from \"react\";\nimport { Text, useCursor, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Prompt() {\n  const [text, setText] = useState(\"\");\n  const { setCursorPosition } = useCursor();\n  useInput((input) => setText((t) => t + input));\n  if (text !== \"done\") {\n    setCursorPosition({ x: 2 + text.length, y: 0 });\n  }\n  return <Text>&gt; {text}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  session.view().unwrap();
  assert_eq!(session.cursor(), Some((2, 0)));
  let Some(Press::Input(key)) = key_event(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE)) else { panic!("a is input") };
  session.press(&key).unwrap();
  assert_eq!(session.cursor(), Some((3, 0)));
  let mut done = Session::open(&app(&page.replace("useState(\"\")", "useState(\"done\")"))).unwrap();
  done.view().unwrap();
  assert_eq!(done.cursor(), None);
}

#[test]
fn a_spawned_process_is_handed_to_the_terminal_and_its_output_and_exit_step_the_page() {
  let page = "import { system } from \"@snapfire/fsr/terminal\";\nimport { useEffect, useState } from \"react\";\nimport { Text } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Out() {\n  const [output, setOutput] = useState(\"\");\n  const [code, setCode] = useState(-1);\n  useEffect(() => {\n    const sub = system.spawn(\"echo\", [\"hi\"]);\n    sub.on(\"error\", (error) => {\n      setOutput(error.message);\n    });\n    sub.stdout.setEncoding(\"utf8\");\n    sub.stdout.on(\"data\", (chunk: string) => {\n      setOutput((o) => o + chunk);\n    });\n    sub.on(\"exit\", (exitCode) => setCode(exitCode));\n  }, [setOutput]);\n  return <Text>{output}|{code}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 20).lines()[0].clone();
  assert_eq!(line(session.view().unwrap()), "|-1");
  let spawns = session.take_spawns();
  assert_eq!(spawns.len(), 1);
  assert_eq!((spawns[0].command.as_str(), spawns[0].args.clone()), ("echo", vec!["hi".to_owned()]));
  assert!(session.take_spawns().is_empty(), "a process starts once");
  assert_eq!(line(session.deliver(&spawns[0], Report::Stdout, &Value::Str("hi".into())).unwrap()), "hi|-1");
  let mut exit = snapfire_fsr_core::ValueMap::default();
  exit.insert("code".to_owned(), Value::Int(0));
  exit.insert("signal".to_owned(), Value::Null);
  assert_eq!(line(session.deliver(&spawns[0], Report::Exit, &Value::Map(exit)).unwrap()), "hi|0");
  let mut failed = snapfire_fsr_core::ValueMap::default();
  failed.insert("message".to_owned(), Value::Str("spawn echo ENOENT".into()));
  assert_eq!(line(session.deliver(&spawns[0], Report::Error, &Value::Map(failed)).unwrap()), "spawn echo ENOENT|0");
}

#[test]
fn an_effect_runs_again_after_a_render_that_changed_its_dependencies_and_not_otherwise() {
  let page = "import { useEffect, useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Doubled() {\n  const [n, setN] = useState(1);\n  const [other, setOther] = useState(0);\n  const [doubled, setDoubled] = useState(0);\n  const [runs, setRuns] = useState(0);\n  useInput((input) => {\n    if (input === \"+\") setN((v) => v + 1);\n    if (input === \"o\") setOther((v) => v + 1);\n  });\n  useEffect(() => {\n    setDoubled(n * 2);\n    setRuns((r) => r + 1);\n  }, [n]);\n  return <Text>{n} {doubled} {runs} {other}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 20).lines()[0].clone();
  assert_eq!(line(session.view().unwrap()), "1 2 1 0", "it runs after the first render");
  let press = |c: char| {
    let Some(Press::Input(key)) = key_event(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)) else { panic!("{c} is input") };
    key
  };
  assert_eq!(line(session.press(&press('+')).unwrap()), "2 4 2 0");
  assert_eq!(line(session.press(&press('o')).unwrap()), "2 4 2 1", "a render that left n alone does not run it");
}

#[test]
fn a_component_that_throws_a_pending_promise_shows_its_suspense_fallback_until_the_promise_settles() {
  let page = "import { Suspense } from \"react\";\nimport { Text } from \"@snapfire/fsr/terminal/ink\";\n\nlet promise: Promise<void> | undefined;\nlet state: string | undefined;\nlet value: string | undefined;\n\nconst read = () => {\n  if (!promise) {\n    promise = new Promise((resolve) => {\n      setTimeout(resolve, 500);\n    });\n    state = \"pending\";\n    (async () => {\n      await promise;\n      state = \"done\";\n      value = \"Hello World\";\n    })();\n  }\n  if (state === \"pending\") {\n    throw promise;\n  }\n  if (state === \"done\") {\n    return value;\n  }\n};\n\nfunction Example() {\n  const message = read();\n  return <Text>{message}</Text>;\n}\n\nfunction Fallback() {\n  return <Text>Loading...</Text>;\n}\n\nexport default function Root() {\n  return (\n    <Suspense fallback={<Fallback />}>\n      <Example />\n    </Suspense>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 20).lines()[0].clone();
  assert_eq!(line(session.view().unwrap()), "Loading...");
  let started = session.take_started();
  assert_eq!(started.len(), 1, "the promise's timer: {started:?}");
  assert_eq!(started[0].every, std::time::Duration::from_millis(500));
  assert_eq!(line(session.fire(&started[0]).unwrap()), "Hello World");
  assert!(session.take_started().is_empty(), "the promise is made once");
  assert_eq!(line(session.view().unwrap()), "Hello World");
}

#[test]
fn a_timer_callback_carries_what_it_reads_and_a_module_map_it_changes_lasts() {
  let page = "import { Suspense } from \"react\";\nimport { Text } from \"@snapfire/fsr/terminal/ink\";\n\nconst cache = new Map<string, { done: boolean; promise?: Promise<void> }>();\n\nfunction load(key: string, ms: number): string {\n  const held = cache.get(key);\n  if (held?.done) {\n    return `${key} after ${ms}`;\n  }\n  if (held) {\n    throw held.promise;\n  }\n  const promise = new Promise<void>((resolve) => {\n    setTimeout(() => {\n      cache.set(key, { done: true });\n      resolve();\n    }, ms);\n  });\n  cache.set(key, { done: false, promise });\n  throw promise;\n}\n\nfunction Item({ name, ms }: { name: string; ms: number }) {\n  return <Text>{load(name, ms)}</Text>;\n}\n\nexport default function Page() {\n  return (\n    <Suspense fallback={<Text>waiting</Text>}>\n      <Item name=\"a\" ms={30} />\n    </Suspense>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 20).lines()[0].clone();
  assert_eq!(line(session.view().unwrap()), "waiting");
  let started = session.take_started();
  assert_eq!(started.iter().map(|t| t.every).collect::<Vec<_>>(), [std::time::Duration::from_millis(30)]);
  assert_eq!(line(session.fire(&started[0]).unwrap()), "a after 30", "the callback read key and ms from what it carried");
}

#[test]
fn suspend_terminal_gives_up_the_screen_until_the_child_it_waits_on_exits() {
  let page = "import { system } from \"@snapfire/fsr/terminal\";\nimport { useState } from \"react\";\nimport { Text, useApp, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nconst runChild = async (command: string, args: string[]): Promise<void> =>\n  new Promise((resolve, reject) => {\n    const child = system.spawn(command, args, { stdio: \"inherit\" });\n    child.on(\"exit\", (code, signal) => {\n      if (code === 0) {\n        resolve();\n      } else {\n        reject(new Error(`exited with ${code}`));\n      }\n    });\n    child.on(\"error\", reject);\n  });\n\nexport default function Page() {\n  const { suspendTerminal } = useApp();\n  const [status, setStatus] = useState(\"ready\");\n  useInput((input) => {\n    void (async () => {\n      setStatus(\"suspended\");\n      try {\n        await suspendTerminal(async () => {\n          await runChild(\"sh\", [\"-c\", input]);\n        });\n        setStatus(\"resumed\");\n      } catch (error) {\n        setStatus(`failed: ${(error as Error).message}`);\n      }\n    })();\n  });\n  return <Text>{status}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 30).lines()[0].clone();
  assert_eq!(line(session.view().unwrap()), "ready");
  let press = |c: char| {
    let Some(Press::Input(key)) = key_event(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)) else { panic!("{c} is input") };
    key
  };
  assert_eq!(line(session.press(&press('r')).unwrap()), "suspended");
  assert!(!session.wants_screen(), "the child owns the terminal");
  let spawns = session.take_spawns();
  assert_eq!((spawns[0].command.as_str(), spawns[0].args.clone()), ("sh", vec!["-c".to_owned(), "r".to_owned()]));
  let exit = |code: i128| {
    let mut exit = snapfire_fsr_core::ValueMap::default();
    exit.insert("code".to_owned(), Value::Int(code));
    exit.insert("signal".to_owned(), Value::Null);
    Value::Map(exit)
  };
  assert_eq!(line(session.deliver(&spawns[0], Report::Exit, &exit(0)).unwrap()), "resumed");
  assert!(session.wants_screen(), "the screen is back once the child exits");
  session.press(&press('x')).unwrap();
  let failing = session.take_spawns();
  assert_eq!(line(session.deliver(&failing[0], Report::Exit, &exit(1)).unwrap()), "failed: exited with 1");
  assert!(session.wants_screen());
}

#[test]
fn an_async_helper_catches_a_rejected_await_inside_its_try_and_runs_what_follows_the_try_either_way() {
  let page = "import { system } from \"@snapfire/fsr/terminal\";\nimport { useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nconst run = (command: string): Promise<void> =>\n  new Promise((resolve, reject) => {\n    const child = system.spawn(\"sh\", [\"-c\", command]);\n    child.on(\"exit\", (code) => {\n      if (code === 0) {\n        resolve();\n      } else {\n        reject(new Error(`exited with ${code}`));\n      }\n    });\n  });\n\nasync function attempt(command: string): Promise<string> {\n  let said = \"\";\n  try {\n    await run(command);\n    said = \"ok\";\n  } catch (error) {\n    said = `failed: ${(error as Error).message}`;\n  }\n  return `${command} ${said}`;\n}\n\nexport default function Page() {\n  const [status, setStatus] = useState(\"ready\");\n  useInput((input) => {\n    void (async () => {\n      const said = await attempt(input);\n      setStatus(said);\n    })();\n  });\n  return <Text>{status}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 30).lines()[0].clone();
  let press = |c: char| {
    let Some(Press::Input(key)) = key_event(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)) else { panic!("{c} is input") };
    key
  };
  let exit = |code: i128| {
    let mut exit = snapfire_fsr_core::ValueMap::default();
    exit.insert("code".to_owned(), Value::Int(code));
    exit.insert("signal".to_owned(), Value::Null);
    Value::Map(exit)
  };
  session.press(&press('a')).unwrap();
  let spawns = session.take_spawns();
  assert_eq!(line(session.deliver(&spawns[0], Report::Exit, &exit(0)).unwrap()), "a ok");
  session.press(&press('b')).unwrap();
  let spawns = session.take_spawns();
  assert_eq!(line(session.deliver(&spawns[0], Report::Exit, &exit(2)).unwrap()), "b failed: exited with 2");
}

#[test]
fn an_interval_an_effect_starts_without_a_cleanup_keeps_ticking_after_the_effect_runs_again() {
  let page = "import { useEffect, useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Page() {\n  const [running, setRunning] = useState(false);\n  const [n, setN] = useState(0);\n  useEffect(() => {\n    if (!running) return;\n    setInterval(() => {\n      setN((n) => n + 1);\n    }, 1000);\n  }, [running]);\n  useInput(() => setRunning(!running));\n  return <Text>{n} {running ? \"running\" : \"paused\"}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 30).lines()[0].clone();
  let space = || {
    let Some(Press::Input(key)) = key_event(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE)) else { panic!("space is input") };
    key
  };
  session.view().unwrap();
  session.take_started();
  session.press(&space()).unwrap();
  let first = session.take_started();
  session.press(&space()).unwrap();
  assert_eq!(line(session.fire(&first[0]).unwrap()), "1 paused", "nothing cleared the interval");
  session.press(&space()).unwrap();
  let second = session.take_started();
  session.fire(&first[0]).unwrap();
  assert_eq!(line(session.fire(&second[0]).unwrap()), "3 running", "a second interval runs beside the first");
}

#[test]
fn a_store_key_a_handler_writes_holds_its_value_for_the_next_step_and_every_component_reading_it() {
  let page = "import { Box, Text, useInput } from \"@snapfire/fsr/terminal/ink\";\nimport { useStore } from \"@snapfire/fsr/client/react\";\nimport { key, set } from \"@snapfire/fsr/client/store\";\n\nconst count = key<number>(\"demo/count\");\n\nfunction Shown() {\n  const [n] = useStore(count, 0);\n  return <Text>shown {n}</Text>;\n}\n\nexport default function Page() {\n  const [n, setN] = useStore(count, 0);\n  useInput((input) => {\n    if (input === \"+\") set(count, n + 1);\n    if (input === \"u\") setN((n: number) => n + 10);\n  });\n  return (\n    <Box flexDirection=\"column\">\n      <Text>page {n}</Text>\n      <Shown />\n    </Box>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let press = |c: char| {
    let Some(Press::Input(key)) = key_event(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)) else { panic!("{c} is input") };
    key
  };
  let lines = |node| snapfire_fsr_terminal::render(&node, 30).lines().iter().map(|l| l.trim_end().to_owned()).collect::<Vec<_>>();
  session.view().unwrap();
  session.press(&press('+')).unwrap();
  assert_eq!(lines(session.press(&press('+')).unwrap()), ["page 2", "shown 2"], "the second write reads what the first wrote");
  assert_eq!(lines(session.press(&press('u')).unwrap()), ["page 12", "shown 12"], "an updater starts from the value held");
  assert_eq!(lines(session.view().unwrap()), ["page 12", "shown 12"], "a render with no handler reads it too");
}

#[test]
fn a_module_let_written_after_an_await_in_another_file_reaches_the_component_that_reads_it() {
  let page = "import { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\nimport { count, bump } from \"../src/count\";\n\nexport default function Page() {\n  useInput(() => {\n    bump();\n  });\n  return <Text>{count}</Text>;\n}\n";
  let app = app(page);
  std::fs::create_dir_all(app.join("src")).unwrap();
  std::fs::write(app.join("src/count.ts"), "export let count = 0;\n\nasync function settle() {\n  return 1;\n}\n\nexport async function bump() {\n  await settle();\n  count = count + 1;\n}\n").unwrap();
  let mut session = Session::open(&app).unwrap();
  let Some(Press::Input(key)) = key_event(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)) else { panic!("x is input") };
  let line = |node| snapfire_fsr_terminal::render(&node, 30).lines()[0].trim_end().to_owned();
  assert_eq!(line(session.view().unwrap()), "0");
  session.press(&key).unwrap();
  assert_eq!(line(session.view().unwrap()), "1");
  session.press(&key).unwrap();
  assert_eq!(line(session.view().unwrap()), "2");
}

#[test]
fn a_handler_awaits_a_resolved_promise_and_catches_a_rejected_one() {
  let page = "import { useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\nimport { later } from \"../src/later\";\n\nexport default function Page() {\n  const [n, setN] = useState(1);\n  const [why, setWhy] = useState(\"none\");\n  useInput(async (input) => {\n    if (input === \"r\") {\n      const by = await Promise.resolve(2);\n      const more = await later();\n      setN(n + by + more);\n    } else {\n      try {\n        await Promise.reject(new Error(\"refused\"));\n      } catch (e) {\n        setWhy(e.message);\n      }\n    }\n  });\n  return <Text>{n} {why}</Text>;\n}\n";
  let app = app(page);
  std::fs::create_dir_all(app.join("src")).unwrap();
  std::fs::write(app.join("src/later.ts"), "export async function later() {\n  await Promise.resolve();\n  return 10;\n}\n").unwrap();
  let mut session = Session::open(&app).unwrap();
  let press = |c: char| {
    let Some(Press::Input(press)) = key_event(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)) else { panic!("{c} is input") };
    press
  };
  let line = |node| snapfire_fsr_terminal::render(&node, 20).lines()[0].trim_end().to_owned();
  assert_eq!(line(session.view().unwrap()), "1 none");
  session.press(&press('r')).unwrap();
  assert_eq!(line(session.view().unwrap()), "13 none");
  session.press(&press('x')).unwrap();
  assert_eq!(line(session.view().unwrap()), "13 refused");
}

#[test]
fn an_effect_writes_to_a_spawned_process_and_hears_what_it_writes_back() {
  let page = "import { useEffect, useState } from \"react\";\nimport { Text } from \"@snapfire/fsr/terminal/ink\";\nimport { system } from \"@snapfire/fsr/terminal\";\n\nexport default function Echo() {\n  const [heard, setHeard] = useState(\"\");\n  useEffect(() => {\n    const sub = system.spawn(\"cat\", []);\n    sub.stdout.on(\"data\", (chunk) => setHeard((held) => held + chunk));\n    sub.stdin.write(\"hello\");\n    sub.stdin.write(\" there\");\n    sub.stdin.end();\n  }, []);\n  return <Text>{heard}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  session.view().unwrap();
  let spawns = session.take_spawns();
  assert!(spawns.len() == 1 && spawns[0].stdin, "{spawns:?}");
  let input = session.take_stdin();
  for (spawn, report, event) in snapfire_fsr_cli::terminal::spawned(spawns[0].clone(), input) {
    session.deliver(&spawn, report, &event).unwrap();
  }
  assert_eq!(snapfire_fsr_terminal::render(&session.view().unwrap(), 20).lines()[0].trim_end(), "hello there");
}

#[test]
fn a_handler_calling_an_imported_helper_that_sets_a_store_key_steps_the_page() {
  let page = "import { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\nimport { useStore } from \"@snapfire/fsr/client/react\";\nimport { count, step } from \"../src/count\";\n\nexport default function Page() {\n  const [n] = useStore(count, 0);\n  useInput(() => step(n));\n  return <Text>{n}</Text>;\n}\n";
  let app = app(page);
  std::fs::create_dir_all(app.join("src")).unwrap();
  std::fs::write(app.join("src/count.ts"), "import { key, set } from \"@snapfire/fsr/client/store\";\n\nexport const count = key<number>(\"demo/count\");\n\nexport const step = (n: number) => set(count, n + 2);\n").unwrap();
  let mut session = Session::open(&app).unwrap();
  let Some(Press::Input(key)) = key_event(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)) else { panic!("x is input") };
  let line = |node| snapfire_fsr_terminal::render(&node, 30).lines()[0].clone();
  session.view().unwrap();
  session.press(&key).unwrap();
  assert_eq!(line(session.press(&key).unwrap()), "4");
}

#[test]
fn a_child_handler_calling_a_function_its_parent_passed_runs_the_parents_handler_in_the_same_step() {
  let page = "import { useState } from \"react\";\nimport { Box, Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nfunction Picker({ onPick }: { onPick: (n: number) => void }) {\n  useInput((input) => {\n    if (input >= \"0\" && input <= \"9\") onPick(Number(input));\n  });\n  return <Text>pick a digit</Text>;\n}\n\nexport default function Page() {\n  const [picked, setPicked] = useState(-1);\n  return (\n    <Box flexDirection=\"column\">\n      <Picker onPick={(n) => setPicked(n * 2)} />\n      <Text>picked {picked}</Text>\n    </Box>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let Some(Press::Input(key)) = key_event(KeyEvent::new(KeyCode::Char('4'), KeyModifiers::NONE)) else { panic!("4 is input") };
  let lines = |node| snapfire_fsr_terminal::render(&node, 30).lines().iter().map(|l| l.trim_end().to_owned()).collect::<Vec<_>>();
  assert_eq!(lines(session.view().unwrap()), ["pick a digit", "picked -1"]);
  assert_eq!(lines(session.press(&key).unwrap()), ["pick a digit", "picked 8"]);
}

#[test]
fn a_custom_hooks_effect_starts_a_timer_whose_callback_sets_the_hooks_own_state() {
  let page = "import { useEffect, useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nconst useDebounced = <T,>(value: T, delay: number): T => {\n  const [debounced, setDebounced] = useState(value);\n  useEffect(() => {\n    const timer = setTimeout(() => {\n      setDebounced(value);\n    }, delay);\n    return () => {\n      clearTimeout(timer);\n    };\n  }, [value, delay]);\n  return debounced;\n};\n\nexport default function Page() {\n  const [query, setQuery] = useState(\"\");\n  const shown = useDebounced(query, 200);\n  useInput((input) => setQuery(query + input));\n  return <Text>{query}|{shown}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let press = |c: char| {
    let Some(Press::Input(key)) = key_event(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)) else { panic!("{c} is input") };
    key
  };
  let line = |node| snapfire_fsr_terminal::render(&node, 30).lines()[0].clone();
  session.view().unwrap();
  session.take_started();
  session.press(&press('a')).unwrap();
  let first = session.take_started();
  assert_eq!(line(session.press(&press('b')).unwrap()), "ab|");
  let second = session.take_started();
  assert_eq!(line(session.fire(&first[0]).unwrap()), "ab|", "the cleanup cleared the timer the first key started");
  assert_eq!(line(session.fire(&second[0]).unwrap()), "ab|ab");
}

#[test]
fn an_effect_returning_undefined_early_has_no_cleanup_and_the_rest_runs_when_it_does_not() {
  let page = "import { useEffect, useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Page() {\n  const [query, setQuery] = useState(\"\");\n  const [runs, setRuns] = useState(0);\n  useEffect(() => {\n    if (query.length <= 1) {\n      return undefined;\n    }\n    setRuns((n) => n + 1);\n  }, [query]);\n  useInput((input) => setQuery(query + input));\n  return <Text>{query} {runs}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let press = |c: char| {
    let Some(Press::Input(key)) = key_event(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)) else { panic!("{c} is input") };
    key
  };
  let line = |node| snapfire_fsr_terminal::render(&node, 30).lines()[0].clone();
  assert_eq!(line(session.press(&press('a')).unwrap()), "a 0");
  assert_eq!(line(session.press(&press('b')).unwrap()), "ab 1");
}

#[test]
fn a_resize_runs_the_listeners_stdout_on_added_and_off_removes_the_one_an_effect_cleanup_names() {
  let page = "import { useEffect, useState } from \"react\";\nimport { Text, useStdout } from \"@snapfire/fsr/terminal/ink\";\nimport { useStdoutDimensions } from \"../src/use-stdout-dimensions\";\n\nexport default function Sized() {\n  const [columns, rows] = useStdoutDimensions();\n  const [heard, setHeard] = useState(0);\n  const { stdout } = useStdout();\n  useEffect(() => {\n    const count = () => setHeard((n) => n + 1);\n    stdout.on(\"resize\", count);\n    return () => stdout.off(\"resize\", count);\n  }, [stdout]);\n  return <Text>{columns}x{rows} heard {heard}</Text>;\n}\n";
  let app = app(page);
  std::fs::create_dir_all(app.join("src")).unwrap();
  std::fs::write(app.join("src/use-stdout-dimensions.ts"), "import { useEffect, useState } from \"react\";\nimport { useStdout } from \"@snapfire/fsr/terminal/ink\";\n\nexport function useStdoutDimensions(): [number, number] {\n  const { stdout } = useStdout();\n  const [dimensions, setDimensions] = useState<[number, number]>([\n    stdout.columns,\n    stdout.rows,\n  ]);\n\n  useEffect(() => {\n    const handler = () => setDimensions([stdout.columns, stdout.rows]);\n    stdout.on(\"resize\", handler);\n    return () => {\n      stdout.off(\"resize\", handler);\n    };\n  }, [stdout]);\n\n  return dimensions;\n}\n").unwrap();
  let mut session = Session::open(&app).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 30).lines()[0].clone();
  assert_eq!(line(session.view().unwrap()), "80x24 heard 0");
  session.resize(120, 40);
  assert_eq!(line(session.view().unwrap()), "120x40 heard 1");
  session.resize(90, 30);
  assert_eq!(line(session.view().unwrap()), "90x30 heard 2", "the listener the first run added is gone");
}

#[test]
fn ink_spinner_steps_through_the_frames_cli_spinners_names_at_its_interval() {
  use std::time::Duration;
  let page = "import { Text } from \"@snapfire/fsr/terminal/ink\";\nimport Spinner from \"@snapfire/fsr/terminal/spinner\";\nimport spinners from \"@snapfire/fsr/terminal/spinners\";\n\nexport default function Waiting() {\n  return (\n    <Text>\n      <Spinner type=\"line\" /> <Spinner /> {spinners.line.frames.length}\n    </Text>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 20).lines()[0].clone();
  assert_eq!(line(session.view().unwrap()), "- \u{280b} 4");
  let timers = session.take_started();
  assert_eq!(timers.iter().map(|t| t.every).collect::<Vec<_>>(), [Duration::from_millis(130), Duration::from_millis(80)]);
  session.fire(&timers[0]).unwrap();
  assert_eq!(line(session.fire(&timers[1]).unwrap()), "\\ \u{2819} 4");
}

#[test]
fn big_text_draws_the_font_file_the_application_ships() {
  let page = "import { Box, Text } from \"@snapfire/fsr/terminal/ink\";\nimport BigText from \"@snapfire/fsr/terminal/big-text\";\nimport tiny from \"../fonts/tiny.json\";\n\nexport default function Title() {\n  return (\n    <Box flexDirection=\"column\">\n      <BigText text=\"aa\" font={tiny} space={false} colors={[\"red\"]} />\n      <BigText text=\"a\" font={tiny} align=\"right\" />\n    </Box>\n  );\n}\n";
  let app = app(page);
  std::fs::create_dir_all(app.join("fonts")).unwrap();
  std::fs::write(app.join("fonts/tiny.json"), r#"{ "name": "tiny", "colors": 2, "lines": 2, "buffer": ["", ""], "letterspace": [" ", " "], "chars": { "A": ["<c1>/\\</c1>", "<c2>||</c2>"] } }"#).unwrap();
  let mut session = Session::open(&app).unwrap();
  session.resize(10, 12);
  let frame = snapfire_fsr_terminal::render(&session.view().unwrap(), 10);
  let lines: Vec<String> = frame.lines().iter().map(|l| l.trim_end().to_owned()).collect();
  assert_eq!(lines[..8], [" /\\ /\\", " || ||", "", "", "        /\\", "        ||", "", ""], "the second takes the terminal's width to align right and space around it");
  assert_eq!(frame.cell(1, 0).style.color, Some(snapfire_fsr_terminal::Color::Ansi(1)), "the first colour");
  assert_eq!(frame.cell(1, 1).style.color, None, "a second colour left out is the system's");
}

#[test]
fn a_large_constant_another_module_exports_reads_in_the_terminal() {
  let page = "import { Text } from \"@snapfire/fsr/terminal/ink\";\nimport WORDS from \"../src/words\";\n\nexport default function Word() {\n  return <Text>{WORDS[3]} of {WORDS.length}</Text>;\n}\n";
  let app = app(page);
  std::fs::create_dir_all(app.join("src")).unwrap();
  std::fs::write(app.join("src/words.ts"), "const WORDS = [\"alpha\", \"bravo\", \"charlie\", \"delta\", \"echo\", \"foxtrot\", \"golf\", \"hotel\", \"india\", \"juliet\", \"kilo\", \"lima\", \"mike\", \"november\", \"oscar\", \"papa\", \"quebec\", \"romeo\", \"sierra\", \"tango\", \"uniform\", \"victor\", \"whiskey\", \"xray\", \"yankee\", \"zulu\", \"one\", \"two\", \"three\", \"four\", \"five\", \"six\", \"seven\", \"eight\", \"nine\", \"ten\", \"eleven\", \"twelve\", \"thirteen\", \"fourteen\"];\n\nexport default WORDS;\n").unwrap();
  let mut session = Session::open(&app).unwrap();
  assert_eq!(snapfire_fsr_terminal::render(&session.view().unwrap(), 20).lines()[0], "delta of 40");
}

#[test]
fn use_input_runs_only_while_its_is_active_option_holds() {
  let page = "import { useState } from \"react\";\nimport { Box, Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nfunction Field({ name, active }: { name: string; active: boolean }) {\n  const [value, setValue] = useState(\"\");\n  useInput((input) => setValue(value + input), { isActive: active });\n  return <Text>{name}:{value}</Text>;\n}\n\nexport default function Fields() {\n  return (\n    <Box flexDirection=\"column\">\n      <Field name=\"a\" active={true} />\n      <Field name=\"b\" active={false} />\n    </Box>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let Some(Press::Input(x)) = key_event(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)) else { panic!("x is input") };
  let lines = |node| snapfire_fsr_terminal::render(&node, 10).lines()[..2].to_vec();
  assert_eq!(lines(session.view().unwrap()), ["a:", "b:"]);
  assert_eq!(lines(session.press(&x).unwrap()), ["a:x", "b:"]);
}

#[test]
fn a_let_declared_without_a_value_is_undefined() {
  let page = "import { Text } from \"@snapfire/fsr/terminal/ink\";\n\nlet described: string | undefined;\n\nconst describe = (): string => {\n  if (described !== undefined) {\n    return described;\n  }\n  described = \"set\";\n  return \"unset\";\n};\n\nexport default function Page() {\n  let local: number | undefined;\n  return <Text>{describe()} {local === undefined ? \"undefined\" : \"null\"}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  assert_eq!(snapfire_fsr_terminal::render(&session.view().unwrap(), 20).lines()[0], "unset undefined");
}

#[test]
fn ink_text_input_edits_its_value_at_the_cursor_and_submits_it() {
  let page = "import { useState } from \"react\";\nimport { Box, Text } from \"@snapfire/fsr/terminal/ink\";\nimport TextInput, { UncontrolledTextInput } from \"@snapfire/fsr/terminal/text-input\";\n\nexport default function Ask() {\n  const [query, setQuery] = useState(\"\");\n  const [sent, setSent] = useState(\"\");\n  return (\n    <Box flexDirection=\"column\">\n      <TextInput value={query} onChange={setQuery} onSubmit={setSent} placeholder=\"Search\" />\n      <Text>sent {sent}</Text>\n      <UncontrolledTextInput focus={false} initialValue=\"kept\" />\n    </Box>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let press = |code: KeyCode| {
    let Some(Press::Input(press)) = key_event(KeyEvent::new(code, KeyModifiers::NONE)) else { panic!("{code:?} is input") };
    press
  };
  let lines = |node| snapfire_fsr_terminal::render(&node, 12).lines()[..3].iter().map(|l| l.trim_end().to_owned()).collect::<Vec<_>>();
  assert_eq!(lines(session.view().unwrap()), ["Search", "sent", "kept"]);
  session.press(&press(KeyCode::Char('h'))).unwrap();
  assert_eq!(lines(session.press(&press(KeyCode::Char('i'))).unwrap()), ["hi", "sent", "kept"]);
  session.press(&press(KeyCode::Left)).unwrap();
  assert_eq!(lines(session.press(&press(KeyCode::Char('x'))).unwrap()), ["hxi", "sent", "kept"]);
  assert_eq!(lines(session.press(&press(KeyCode::Enter)).unwrap()), ["hxi", "sent hxi", "kept"]);
}

#[test]
fn a_handler_writes_its_own_let_in_a_branch_and_after_it() {
  let page = "import { useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Count() {\n  const [count, setCount] = useState(1);\n  useInput((input) => {\n    let next = count;\n    if (input === \"+\") {\n      next += 2;\n    } else {\n      next--;\n    }\n    next = next * 10;\n    setCount(next);\n  });\n  return <Text>{count}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let press = |c: char| {
    let Some(Press::Input(press)) = key_event(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)) else { panic!("{c} is input") };
    press
  };
  let line = |node| snapfire_fsr_terminal::render(&node, 10).lines()[0].trim_end().to_owned();
  assert_eq!(line(session.view().unwrap()), "1");
  assert_eq!(line(session.press(&press('+')).unwrap()), "30");
  assert_eq!(line(session.press(&press('-')).unwrap()), "290");
}

#[test]
fn a_handler_reads_a_const_the_component_declares_below_its_use_input() {
  let page = "import { useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Count() {\n  const [count, setCount] = useState(1);\n  useInput(() => {\n    setCount(shown + 1);\n  });\n  const shown = count * 2;\n  return <Text>{shown}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let Some(Press::Input(x)) = key_event(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)) else { panic!("x is input") };
  let line = |node| snapfire_fsr_terminal::render(&node, 10).lines()[0].trim_end().to_owned();
  assert_eq!(line(session.view().unwrap()), "2");
  assert_eq!(line(session.press(&x).unwrap()), "6");
}

#[test]
fn an_effect_reads_a_const_the_component_declares_below_it() {
  let page = "import { useEffect, useState } from \"react\";\nimport { Text } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Count() {\n  const [count, setCount] = useState(1);\n  useEffect(() => {\n    const timer = setTimeout(() => setCount(shown + 1), 100);\n    return () => clearTimeout(timer);\n  }, []);\n  const shown = count * 2;\n  return <Text>{shown}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 10).lines()[0].trim_end().to_owned();
  assert_eq!(line(session.view().unwrap()), "2");
  let timers = session.take_started();
  assert_eq!(line(session.fire(&timers[0]).unwrap()), "6");
}


#[test]
fn a_handler_calls_an_arrow_and_filters_a_list_the_component_declares_below_it() {
  let page = "import { useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Picks() {\n  const [count, setCount] = useState(0);\n  useInput(() => {\n    bump(open.filter((item) => item !== \"b\").length);\n  });\n  const open = [\"a\", \"b\", \"c\"];\n  const bump = (by: number) => setCount(count + by);\n  return <Text>{count}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let Some(Press::Input(x)) = key_event(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)) else { panic!("x is input") };
  let line = |node| snapfire_fsr_terminal::render(&node, 10).lines()[0].trim_end().to_owned();
  assert_eq!(line(session.view().unwrap()), "0");
  assert_eq!(line(session.press(&x).unwrap()), "2");
}

#[test]
fn a_handler_uses_state_a_ref_and_a_callback_the_component_declares_below_it() {
  let page = "import { useCallback, useRef, useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Count() {\n  useInput(() => {\n    presses.current = presses.current + 1;\n    bump();\n  });\n  const [n, setN] = useState(1);\n  const presses = useRef(0);\n  const bump = useCallback(() => setN(n + presses.current), [n]);\n  return <Text>{n}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let Some(Press::Input(x)) = key_event(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)) else { panic!("x is input") };
  let line = |node| snapfire_fsr_terminal::render(&node, 10).lines()[0].trim_end().to_owned();
  assert_eq!(line(session.view().unwrap()), "1");
  assert_eq!(line(session.press(&x).unwrap()), "2");
  assert_eq!(line(session.press(&x).unwrap()), "4");
}

#[test]
fn a_handler_reads_a_ref_it_wrote_earlier_in_the_same_step() {
  let page = "import { useCallback, useRef, useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Count() {\n  const [n, setN] = useState(1);\n  const presses = useRef(0);\n  const bump = useCallback(() => setN(n + presses.current), [n]);\n  useInput(() => {\n    presses.current = presses.current + 1;\n    setN(n + presses.current);\n  });\n  return <Text>{n}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let Some(Press::Input(x)) = key_event(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)) else { panic!("x is input") };
  let line = |node| snapfire_fsr_terminal::render(&node, 10).lines()[0].trim_end().to_owned();
  assert_eq!(line(session.view().unwrap()), "1");
  assert_eq!(line(session.press(&x).unwrap()), "2");
}

#[test]
fn a_custom_hooks_handler_sets_state_the_hook_declares_below_it() {
  let page = "import { useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nfunction useCounter() {\n  useInput(() => setCount(count + 10));\n  const [count, setCount] = useState(1);\n  return count;\n}\n\nexport default function Page() {\n  const count = useCounter();\n  return <Text>{count}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let Some(Press::Input(x)) = key_event(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)) else { panic!("x is input") };
  let line = |node| snapfire_fsr_terminal::render(&node, 10).lines()[0].trim_end().to_owned();
  assert_eq!(line(session.view().unwrap()), "1");
  assert_eq!(line(session.press(&x).unwrap()), "11");
}

#[test]
fn a_custom_hooks_handler_reads_a_const_the_hook_declares_below_it() {
  let page = "import { useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nfunction useCounter() {\n  const [count, setCount] = useState(1);\n  useInput(() => setCount(step + count));\n  const step = count * 10;\n  return count;\n}\n\nexport default function Page() {\n  const count = useCounter();\n  return <Text>{count}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let Some(Press::Input(x)) = key_event(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)) else { panic!("x is input") };
  let line = |node| snapfire_fsr_terminal::render(&node, 10).lines()[0].trim_end().to_owned();
  assert_eq!(line(session.view().unwrap()), "1");
  assert_eq!(line(session.press(&x).unwrap()), "11");
}

#[test]
fn a_state_setter_passed_as_a_prop_sets_the_parents_state_when_the_child_calls_it() {
  let page = "import { useState } from \"react\";\nimport { Box, Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nfunction Typer({ value, onChange }: { value: string; onChange: (value: string) => void }) {\n  useInput((input) => onChange(value + input));\n  return <Text>typed {value}</Text>;\n}\n\nexport default function Page() {\n  const [query, setQuery] = useState(\"\");\n  return (\n    <Box flexDirection=\"column\">\n      <Typer value={query} onChange={setQuery} />\n      <Text>query {query}</Text>\n    </Box>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let Some(Press::Input(h)) = key_event(KeyEvent::new(KeyCode::Char('h'), KeyModifiers::NONE)) else { panic!("h is input") };
  let lines = |node| snapfire_fsr_terminal::render(&node, 12).lines()[..2].iter().map(|l| l.trim_end().to_owned()).collect::<Vec<_>>();
  assert_eq!(lines(session.view().unwrap()), ["typed", "query"]);
  assert_eq!(lines(session.press(&h).unwrap()), ["typed h", "query h"]);
}

#[test]
fn an_effect_calls_an_async_function_it_declares_and_sets_state_when_it_settles() {
  let page = "import { useEffect, useState } from \"react\";\nimport { Text } from \"@snapfire/fsr/terminal/ink\";\n\nconst lookup = async (query: string) => query.toUpperCase();\n\nexport default function Found() {\n  const [query] = useState(\"ab\");\n  const [found, setFound] = useState(\"none\");\n  useEffect(() => {\n    let isCanceled = false;\n    const run = async () => {\n      const value = await lookup(query);\n      if (!isCanceled) {\n        setFound(value);\n      }\n    };\n    run();\n    return () => {\n      isCanceled = true;\n    };\n  }, [query]);\n  return <Text>{found}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 10).lines()[0].trim_end().to_owned();
  session.view().unwrap();
  assert_eq!(line(session.view().unwrap()), "AB");
}

#[test]
fn a_function_a_handler_calls_takes_the_arguments_of_the_call_and_its_defaults() {
  let page = "import { useCallback, useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Log() {\n  const [log, setLog] = useState(\"\");\n  const add = useCallback((word: string, twice = false) => {\n    setLog(log + (twice ? word + word : word));\n  }, [log]);\n  useInput((input) => {\n    if (input === \"a\") {\n      add(\"x\");\n    } else {\n      add(\"y\", true);\n    }\n  });\n  return <Text>log {log}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let press = |c: char| {
    let Some(Press::Input(press)) = key_event(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)) else { panic!("{c} is input") };
    press
  };
  let line = |node| snapfire_fsr_terminal::render(&node, 12).lines()[0].trim_end().to_owned();
  session.view().unwrap();
  assert_eq!(line(session.press(&press('a')).unwrap()), "log x");
  assert_eq!(line(session.press(&press('b')).unwrap()), "log xyy");
}

#[test]
fn a_handler_prop_a_component_hands_on_to_the_one_it_places_reaches_the_parents_handler() {
  let page = "import { useCallback, useState } from \"react\";\nimport { Box, Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nfunction Keys({ onKey }: { onKey: (key: string) => void }) {\n  useInput((input) => onKey(input));\n  return <Text>keys</Text>;\n}\n\nfunction Middle({ onKey }: { onKey: (key: string) => void }) {\n  return <Keys onKey={onKey} />;\n}\n\nexport default function Page() {\n  const [last, setLast] = useState(\"none\");\n  const heard = useCallback((key: string) => {\n    setLast(key);\n  }, []);\n  return (\n    <Box flexDirection=\"column\">\n      <Middle onKey={heard} />\n      <Text>last {last}</Text>\n    </Box>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let Some(Press::Input(q)) = key_event(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE)) else { panic!("q is input") };
  let lines = |node| snapfire_fsr_terminal::render(&node, 12).lines()[..2].iter().map(|l| l.trim_end().to_owned()).collect::<Vec<_>>();
  assert_eq!(lines(session.view().unwrap()), ["keys", "last none"]);
  assert_eq!(lines(session.press(&q).unwrap()), ["keys", "last q"]);
}

#[test]
fn a_mount_timer_whose_delay_is_computed_starts_when_the_effect_runs() {
  let page = "import { useEffect, useState } from \"react\";\nimport { Text } from \"@snapfire/fsr/terminal/ink\";\n\nconst speed = { ms: 80 };\n\nexport default function Ticks() {\n  const [n, setN] = useState(0);\n  const [named, setNamed] = useState(0);\n  useEffect(() => {\n    const timer = setInterval(() => setN((n) => n + 1), speed.ms);\n    return () => clearInterval(timer);\n  }, []);\n  useEffect(() => {\n    const tick = () => setNamed((n) => n + 1);\n    const timer = setInterval(tick, speed.ms * 2);\n    return () => clearInterval(timer);\n  }, []);\n  return <Text>{n} {named}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 10).lines()[0].trim_end().to_owned();
  assert_eq!(line(session.view().unwrap()), "0 0");
  let started = session.take_started();
  assert_eq!(started.iter().map(|t| (t.every, t.repeats)).collect::<Vec<_>>(), [(std::time::Duration::from_millis(80), true), (std::time::Duration::from_millis(160), true)], "{started:?}");
  assert_eq!(line(session.fire(&started[0]).unwrap()), "1 0");
  assert_eq!(line(session.fire(&started[1]).unwrap()), "1 1");
  assert_eq!(line(session.fire(&started[0]).unwrap()), "2 1");
}

fn host_dir(name: &str) -> std::path::PathBuf {
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-terminal-host-{}-{name}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  std::fs::create_dir_all(&dir).unwrap();
  dir
}

#[test]
fn a_page_reads_a_file_and_the_paths_around_it() {
  let dir = host_dir("read");
  std::fs::write(dir.join("cards.txt"), "ace\nking\n").unwrap();
  unsafe { std::env::set_var("FSR_TEST_DIR", &dir); }
  let page = "import { Text, Box } from \"@snapfire/fsr/terminal/ink\";\nimport { file, path } from \"@snapfire/fsr/host\";\nimport { system } from \"@snapfire/fsr/terminal\";\n\nexport default function Cards() {\n  const dir = system.env(\"FSR_TEST_DIR\");\n  const at = path.join(dir, \"cards.txt\");\n  const cards = file.read(at).trim().split(\"\\n\");\n  return (\n    <Box flexDirection=\"column\">\n      <Text>{cards.length} cards from {path.basename(at)} {path.extname(at)}</Text>\n      <Text>{file.exists(path.join(dir, \"missing.txt\")) ? \"has\" : \"no\"} missing, {file.list(dir).join(\",\")}</Text>\n      <Text>{system.home().length > 0 ? \"home\" : \"nowhere\"} {system.cwd().length > 0 ? \"cwd\" : \"nowhere\"} {system.platform()}</Text>\n    </Box>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let lines = |node| snapfire_fsr_terminal::render(&node, 60).lines()[..3].iter().map(|l| l.trim_end().to_owned()).collect::<Vec<_>>();
  assert_eq!(lines(session.view().unwrap()), ["2 cards from cards.txt .txt".to_owned(), "no missing, cards.txt".to_owned(), format!("home cwd {}", std::env::consts::OS)]);
}

#[test]
fn a_page_joins_lines_with_the_systems_line_end() {
  let page = "import { Text } from \"@snapfire/fsr/terminal/ink\";\nimport { system } from \"@snapfire/fsr/terminal\";\n\nexport default function Lines() {\n  const text = [\"a\", \"b\"].join(system.lineEnd()) + system.lineEnd();\n  return <Text>{JSON.stringify(text)}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 20).lines()[0].trim_end().to_owned();
  let eol = if cfg!(windows) { "\\r\\n" } else { "\\n" };
  assert_eq!(line(session.view().unwrap()), format!("\"a{eol}b{eol}\""));
}

#[test]
fn a_page_that_imports_a_node_module_is_refused_naming_fsrs() {
  let page = "import { Text } from \"@snapfire/fsr/terminal/ink\";\nimport { readFileSync } from \"node:fs\";\n\nexport default function Read() {\n  return <Text>{readFileSync(\"cards.txt\", \"utf8\")}</Text>;\n}\n";
  let refused = Session::open(&app(page)).err().expect("refused");
  assert!(refused.contains("`readFileSync` from `node:fs`, which is not FSR's") && refused.contains("`file` and `path` from `@snapfire/fsr/host`") && refused.contains("`system` from `@snapfire/fsr/terminal`"), "{refused}");
}

#[test]
fn a_page_that_reads_process_is_refused_naming_fsrs() {
  let page = "import { Text } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Home() {\n  return <Text>{process.env.HOME}</Text>;\n}\n";
  let refused = Session::open(&app(page)).err().expect("refused");
  assert!(refused.contains("`process`, which is not FSR's") && refused.contains("fsr migrate"), "{refused}");
}

#[test]
fn a_module_constant_that_reads_a_file_is_read_once_a_session() {
  let dir = host_dir("once");
  let conf = dir.join("conf.json");
  std::fs::write(&conf, "{ \"n\": 1 }").unwrap();
  unsafe { std::env::set_var("FSR_TEST_CONF", &conf); }
  let page = "import { useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\nimport { file } from \"@snapfire/fsr/host\";\nimport { system } from \"@snapfire/fsr/terminal\";\n\nconst config = JSON.parse(file.read(system.env(\"FSR_TEST_CONF\")));\n\nexport default function Conf() {\n  const [presses, setPresses] = useState(0);\n  useInput(() => setPresses((n) => n + 1));\n  return <Text>n {config.n} after {presses}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 20).lines()[0].trim_end().to_owned();
  assert_eq!(line(session.view().unwrap()), "n 1 after 0");
  std::fs::write(&conf, "{ \"n\": 2 }").unwrap();
  let Some(Press::Input(x)) = key_event(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)) else { panic!("x is input") };
  assert_eq!(line(session.press(&x).unwrap()), "n 1 after 1", "the module ran once, when the session opened");
}

#[test]
fn an_effect_awaits_a_file_read() {
  let dir = host_dir("promises");
  std::fs::write(dir.join("hello.txt"), "hello").unwrap();
  unsafe { std::env::set_var("FSR_TEST_HELLO", dir.join("hello.txt")); }
  let page = "import { useEffect, useState } from \"react\";\nimport { Text } from \"@snapfire/fsr/terminal/ink\";\nimport { file } from \"@snapfire/fsr/host\";\nimport { system } from \"@snapfire/fsr/terminal\";\n\nexport default function Hello() {\n  const [text, setText] = useState(\"loading\");\n  useEffect(() => {\n    const run = async () => {\n      const read = await file.read(system.env(\"FSR_TEST_HELLO\"));\n      setText(`loaded: ${read}`);\n    };\n    run();\n  }, []);\n  return <Text>{text}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 20).lines()[0].trim_end().to_owned();
  session.view().unwrap();
  assert_eq!(line(session.view().unwrap()), "loaded: hello");
}

#[test]
fn a_page_stats_a_file_and_catches_enoent_for_a_missing_one() {
  let dir = host_dir("stat");
  std::fs::write(dir.join("five.txt"), "hello").unwrap();
  unsafe { std::env::set_var("FSR_TEST_STAT_DIR", &dir); }
  let page = "import { useEffect, useState } from \"react\";\nimport { Text } from \"@snapfire/fsr/terminal/ink\";\nimport { file } from \"@snapfire/fsr/host\";\nimport { system } from \"@snapfire/fsr/terminal\";\n\nexport default function Stat() {\n  const [text, setText] = useState(\"checking\");\n  useEffect(() => {\n    const run = async () => {\n      const s = await file.stat(`${system.env(\"FSR_TEST_STAT_DIR\")}/five.txt`);\n      try {\n        await file.stat(`${system.env(\"FSR_TEST_STAT_DIR\")}/missing.txt`);\n        setText(\"found\");\n      } catch (error) {\n        setText(`${s.size} ${s.isFile ? \"file\" : \"other\"} ${error.code}`);\n      }\n    };\n    run();\n  }, []);\n  const d = file.stat(system.env(\"FSR_TEST_STAT_DIR\"));\n  return <Text>{d.isDirectory ? \"dir\" : \"not\"} {text}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 30).lines()[0].trim_end().to_owned();
  session.view().unwrap();
  assert_eq!(line(session.view().unwrap()), "dir 5 file ENOENT");
}

#[test]
fn an_await_of_a_value_that_is_not_a_promise_continues_with_it() {
  let page = "import { useEffect, useState } from \"react\";\nimport { Text } from \"@snapfire/fsr/terminal/ink\";\n\nconst five = () => 5;\n\nexport default function Five() {\n  const [n, setN] = useState(0);\n  useEffect(() => {\n    const run = async () => {\n      const v = await five();\n      setN(v + 1);\n    };\n    run();\n  }, []);\n  return <Text>{n}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 10).lines()[0].trim_end().to_owned();
  session.view().unwrap();
  assert_eq!(line(session.view().unwrap()), "6");
}

#[test]
fn exit_in_a_handler_ends_the_session_with_its_code() {
  let page = "import { Text, useApp, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Quits() {\n  const { exit } = useApp();\n  useInput((input) => {\n    if (input === \"q\") exit(3);\n  });\n  return <Text>running</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  session.view().unwrap();
  let Some(Press::Input(x)) = key_event(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)) else { panic!("x is input") };
  session.press(&x).unwrap();
  assert!(!session.exited());
  let Some(Press::Input(q)) = key_event(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE)) else { panic!("q is input") };
  session.press(&q).unwrap();
  assert!(session.exited());
  assert_eq!(session.exit_code(), Some(3));
}

#[test]
fn stdout_columns_and_rows_are_the_terminals_size() {
  let page = "import { Text, useStdout } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Size() {\n  const { stdout } = useStdout();\n  return <Text>{stdout.columns}x{stdout.rows}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 20).lines()[0].trim_end().to_owned();
  assert_eq!(line(session.view().unwrap()), "80x24");
  session.resize(100, 30);
  assert_eq!(line(session.view().unwrap()), "100x30");
}

#[test]
fn a_resize_runs_the_listener_stdout_on_added_with_a_function_the_effect_declares() {
  let page = "import { useEffect, useState } from \"react\";\nimport { Text, useStdout } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Sized() {\n  const { stdout } = useStdout();\n  const [size, setSize] = useState({ columns: stdout.columns || 80, rows: stdout.rows || 24 });\n  useEffect(() => {\n    function updateSize() {\n      setSize({ columns: stdout.columns || 80, rows: stdout.rows || 24 });\n    }\n    stdout.on(\"resize\", updateSize);\n    return () => {\n      stdout.off(\"resize\", updateSize);\n    };\n  }, []);\n  return <Text>{size.columns}x{size.rows}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 30).lines()[0].clone();
  assert_eq!(line(session.view().unwrap()), "80x24");
  session.resize(120, 40);
  assert_eq!(line(session.view().unwrap()), "120x40");
}

#[test]
fn a_resize_runs_the_listener_a_custom_hook_adds_on_use_stdout_with_a_template_event_name() {
  let page = "import { useEffect, useState } from \"react\";\nimport { Text, useStdout } from \"@snapfire/fsr/terminal/ink\";\n\nfunction useScreenSize() {\n  const { stdout } = useStdout() as any;\n  const [size, setSize] = useState(() => ({ width: stdout.columns, height: stdout.rows }));\n  useEffect(() => {\n    const onResize = () => setSize({ width: stdout.columns, height: stdout.rows });\n    stdout.on(`resize`, onResize);\n    return () => void stdout.off(`resize`, onResize);\n  }, [stdout]);\n  return size;\n}\n\nexport default function Sized() {\n  const { width, height } = useScreenSize();\n  return <Text>{width}x{height}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 30).lines()[0].clone();
  assert_eq!(line(session.view().unwrap()), "80x24");
  session.resize(120, 40);
  assert_eq!(line(session.view().unwrap()), "120x40");
}

#[test]
fn a_handler_calls_an_async_module_function_as_a_statement() {
  let dir = host_dir("save");
  unsafe { std::env::set_var("FSR_TEST_SAVE", dir.join("saved.txt")); }
  let page = "import { useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\nimport { save } from \"./save\";\n\nexport default function Saves() {\n  const [last, setLast] = useState(\"none\");\n  useInput((input) => {\n    setLast(input);\n    save(input);\n  });\n  return <Text>{last}</Text>;\n}\n";
  let store = "import { file } from \"@snapfire/fsr/host\";\nimport { system } from \"@snapfire/fsr/terminal\";\n\nlet saves = 0;\n\nexport const save = async (text: string) => {\n  saves += 1;\n  await file.write(system.env(\"FSR_TEST_SAVE\"), `${text} ${saves}`);\n};\n";
  let app = app(page);
  std::fs::write(app.join("routes/save.ts"), store).unwrap();
  let mut session = Session::open(&app).unwrap();
  session.view().unwrap();
  for c in ['x', 'y'] {
    let Some(Press::Input(press)) = key_event(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)) else { panic!("{c} is input") };
    session.press(&press).unwrap();
  }
  assert_eq!(std::fs::read_to_string(dir.join("saved.txt")).unwrap(), "y 2");
}

#[test]
fn a_handler_calls_an_async_module_function_whose_only_effect_is_an_act() {
  let dir = host_dir("act-only");
  unsafe { std::env::set_var("FSR_TEST_ACT_ONLY", dir.join("saved.txt")); }
  let page = "import { useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\nimport { update } from \"./save\";\n\nexport default function Saves() {\n  const [last, setLast] = useState(\"none\");\n  useInput((input) => {\n    setLast(input);\n    update((c) => `${c}${input}`);\n  });\n  return <Text>{last}</Text>;\n}\n";
  let store = "import { file } from \"@snapfire/fsr/host\";\nimport { system } from \"@snapfire/fsr/terminal\";\n\nexport const update = async (fn: (c: string) => string) => {\n  const next = fn(\"a\");\n  await file.write(system.env(\"FSR_TEST_ACT_ONLY\"), next);\n};\n";
  let app = app(page);
  std::fs::write(app.join("routes/save.ts"), store).unwrap();
  let mut session = Session::open(&app).unwrap();
  session.view().unwrap();
  let Some(Press::Input(x)) = key_event(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)) else { panic!("x is input") };
  session.press(&x).unwrap();
  assert_eq!(std::fs::read_to_string(dir.join("saved.txt")).unwrap(), "ax");
}

#[test]
fn a_callback_that_changes_the_object_it_is_passed_changes_the_callers_object() {
  let dir = host_dir("write-back");
  unsafe { std::env::set_var("FSR_TEST_WRITE_BACK", dir.join("config.json")); }
  let page = "import { useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\nimport { update } from \"./config\";\n\nexport default function Settings() {\n  const [last, setLast] = useState(\"none\");\n  useInput((input) => {\n    setLast(input);\n    update((cfg) => {\n      if (input === \"q\") return;\n      cfg.n = cfg.n + 1;\n      cfg.name = input;\n    });\n  });\n  return <Text>{last}</Text>;\n}\n";
  let config = "import { file } from \"@snapfire/fsr/host\";\nimport { system } from \"@snapfire/fsr/terminal\";\n\nlet config = { n: 0, name: \"none\" };\n\nexport const update = async (fn: (c: { n: number; name: string }) => void) => {\n  fn(config);\n  await file.write(system.env(\"FSR_TEST_WRITE_BACK\"), JSON.stringify(config));\n};\n";
  let app = app(page);
  std::fs::write(app.join("routes/config.ts"), config).unwrap();
  let mut session = Session::open(&app).unwrap();
  session.view().unwrap();
  for c in ['x', 'q', 'y'] {
    let Some(Press::Input(press)) = key_event(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)) else { panic!("{c} is input") };
    session.press(&press).unwrap();
  }
  assert_eq!(std::fs::read_to_string(dir.join("config.json")).unwrap(), "{\"n\":2,\"name\":\"y\"}");
}

#[test]
fn a_function_that_replaces_a_parameter_it_also_changes_runs_as_javascript_does() {
  let page = "import { useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\nimport { update } from \"./config\";\n\nexport default function Settings() {\n  const [last, setLast] = useState(\"none\");\n  useInput((input) => {\n    setLast(input);\n    update((cfg) => {\n      cfg = { n: 9 };\n      cfg.n = 1;\n    });\n  });\n  return <Text>{last}</Text>;\n}\n";
  let config = "let config = { n: 0 };\n\nexport const update = (fn: (c: { n: number }) => void) => {\n  fn(config);\n};\n";
  let app = app(page);
  std::fs::write(app.join("routes/config.ts"), config).unwrap();
  let mut session = Session::open(&app).expect("the replaced parameter is a local the callback writes, as in JavaScript");
  let Some(Press::Input(press)) = key_event(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)) else { panic!("x is input") };
  let shown = snapfire_fsr_terminal::render(&session.press(&press).unwrap(), 20).lines()[0].trim_end().to_owned();
  assert_eq!(shown, "x", "the page shows the key it was given");
}

#[test]
fn an_async_function_that_writes_a_field_of_its_parameter_before_it_awaits_changes_the_callers_object() {
  let dir = host_dir("async-write-back");
  unsafe { std::env::set_var("FSR_TEST_ASYNC_SAVE", dir.join("saved.json")); }
  unsafe { std::env::set_var("FSR_TEST_ASYNC_AFTER", dir.join("after.json")); }
  let page = "import { useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\nimport { updateConfigFile } from \"./config\";\n\nexport default function Settings() {\n  const [last, setLast] = useState(\"none\");\n  useInput((input) => {\n    setLast(input);\n    updateConfigFile();\n  });\n  return <Text>{last}</Text>;\n}\n";
  let config = "import { file } from \"@snapfire/fsr/host\";\nimport { system } from \"@snapfire/fsr/terminal\";\n\nlet lastConfig = { n: 0, lastModified: \"never\" };\n\nconst saveConfig = async (config: { n: number; lastModified: string }) => {\n  try {\n    config.lastModified = `saved ${config.n}`;\n    await file.write(system.env(\"FSR_TEST_ASYNC_SAVE\"), JSON.stringify(config));\n  } catch (e) {\n    console.error(e);\n  }\n};\n\nexport const updateConfigFile = async () => {\n  lastConfig.n = lastConfig.n + 1;\n  await saveConfig(lastConfig);\n  await file.write(system.env(\"FSR_TEST_ASYNC_AFTER\"), JSON.stringify(lastConfig));\n};\n";
  let app = app(page);
  std::fs::write(app.join("routes/config.ts"), config).unwrap();
  let mut session = Session::open(&app).unwrap_or_else(|e| panic!("{e}"));
  session.view().unwrap();
  for c in ['x', 'y'] {
    let Some(Press::Input(press)) = key_event(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)) else { panic!("{c} is input") };
    session.press(&press).unwrap();
  }
  assert_eq!(std::fs::read_to_string(dir.join("saved.json")).unwrap(), "{\"n\":2,\"lastModified\":\"saved 2\"}");
  assert_eq!(std::fs::read_to_string(dir.join("after.json")).unwrap(), "{\"n\":2,\"lastModified\":\"saved 2\"}", "the caller holds the field the function wrote");
}

#[test]
fn an_async_function_that_writes_a_field_of_its_parameter_after_an_await_writes_the_callers_object() {
  let page = "import { useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\nimport { update } from \"./config\";\n\nexport default function Settings() {\n  const [last, setLast] = useState(\"none\");\n  useInput(async (input) => {\n    const at = await update();\n    setLast(at);\n  });\n  return <Text>{last}</Text>;\n}\n";
  let mut wrong = Vec::new();
  for (body, written) in [("config.at = \"before\";\n  await Promise.resolve(1);", "before"), ("await Promise.resolve(1);\n  config.at = \"later\";", "later"), ("config.at = await Promise.resolve(\"later\");", "later"), ("for (const k of [1, 2]) {\n    config.at = \"loop\";\n    await Promise.resolve(k);\n  }", "loop")] {
    let config = format!("let shared = {{ at: \"never\" }};\n\nconst stamp = async (config: {{ at: string }}) => {{\n  {body}\n}};\n\nexport const update = async () => {{\n  await stamp(shared);\n  return shared.at;\n}};\n");
    let app = app(page);
    std::fs::write(app.join("routes/config.ts"), config).unwrap();
    let mut session = Session::open(&app).unwrap_or_else(|why| panic!("{body}: {why}"));
    let Some(Press::Input(press)) = key_event(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::NONE)) else { panic!("u is input") };
    session.press(&press).unwrap();
    let seen = snapfire_fsr_terminal::render(&session.view().unwrap(), 20).lines()[0].trim_end().to_owned();
    if seen != written { wrong.push(format!("{body} => {seen}")); }
  }
  assert!(wrong.is_empty(), "{wrong:#?}");
}

fn app_with_loader(page: &str, loader: &str) -> std::path::PathBuf {
  let app = app(page);
  std::fs::write(app.join("routes/page.loader.ts"), loader).unwrap();
  app
}

#[test]
fn a_terminal_loader_reads_a_file_and_the_system_as_the_page_may() {
  let page = "import { Text } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Notes({ notes, platform }: { notes: string; platform: string }) {\n  return <Text>{notes} on {platform === \"\" ? \"nothing\" : \"a platform\"}</Text>;\n}\n";
  let loader = "import { file, path } from \"@snapfire/fsr/host\";\nimport { system } from \"@snapfire/fsr/terminal\";\n\nexport async function load({ params }: { params: { dir: string } }) {\n  return { notes: file.read(path.join(params.dir, \"notes.txt\")), platform: system.platform() };\n}\n";
  let app = app_with_loader(page, loader);
  std::fs::write(app.join("notes.txt"), "three notes").unwrap();
  let args = ["--dir".to_owned(), app.display().to_string()];
  let mut session = Session::open_with(&app, snapfire_fsr_cli::terminal::params(&args)).unwrap();
  let node = session.view().unwrap();
  assert_eq!(snapfire_fsr_terminal::render(&node, 40).lines()[0].trim_end(), "three notes on a platform");
}

#[test]
fn the_root_page_takes_what_its_loader_returns_as_its_props() {
  let page = "import { Text } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Hello({ name }: { name: string }) {\n  return <Text>hello {name}</Text>;\n}\n";
  let loader = "export async function load() {\n  return { name: \"world\" };\n}\n";
  let mut session = Session::open(&app_with_loader(page, loader)).unwrap();
  let node = session.view().unwrap();
  assert_eq!(snapfire_fsr_terminal::render(&node, 30).lines()[0], "hello world");
}

#[test]
fn the_command_line_after_the_dashes_is_the_loaders_params() {
  let args: Vec<String> = ["--name", "norm", "cards.txt", "--yes", "--limit=3", "extra"].iter().map(|s| s.to_string()).collect();
  let params = snapfire_fsr_cli::terminal::params(&args);
  assert_eq!(params.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect::<Vec<_>>(), [("name", "norm"), ("0", "cards.txt"), ("yes", "true"), ("limit", "3"), ("1", "extra")]);
  let page = "import { Text } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Hello({ name, file }: { name: string; file: string }) {\n  return <Text>hello {name} from {file}</Text>;\n}\n";
  let loader = "export async function load({ params }: { params: Record<string, string> }) {\n  return { name: params.name ?? \"world\", file: params[\"0\"] ?? \"nothing\" };\n}\n";
  let mut session = Session::open_with(&app_with_loader(page, loader), params).unwrap();
  let node = session.view().unwrap();
  assert_eq!(snapfire_fsr_terminal::render(&node, 40).lines()[0], "hello norm from cards.txt");
}

#[test]
fn node_crypto_members_run_in_a_terminal_loader() {
  let page = "import { Text } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Ids({ id, hex, digest, b64 }: { id: string; hex: string; digest: string; b64: string }) {\n  return <Text>{id.length} {hex.length} {digest} {b64}</Text>;\n}\n";
  let loader = "import { crypto } from \"@snapfire/fsr/host\";\n\nexport async function load() {\n  const digest = crypto.digest(\"sha256\", \"hex\", \"ab\", \"c\");\n  const b64 = crypto.digest(\"sha256\", \"base64\", \"abc\");\n  return { id: crypto.randomUUID(), hex: crypto.random(4), digest, b64 };\n}\n";
  let mut session = Session::open(&app_with_loader(page, loader)).unwrap();
  let node = session.view().unwrap();
  assert_eq!(snapfire_fsr_terminal::render(&node, 120).lines()[0], "36 8 ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0=");
}

#[test]
fn performance_now_reads_a_clock_that_advances_within_a_loader() {
  let page = "import { Text } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Took({ ok }: { ok: string }) {\n  return <Text>{ok}</Text>;\n}\n";
  let loader = "export async function load() {\n  const started = performance.now();\n  const later = performance.now();\n  return { ok: started >= 0 && later >= started && later < 3_600_000 ? \"yes\" : \"no\" };\n}\n";
  let mut session = Session::open(&app_with_loader(page, loader)).unwrap();
  let node = session.view().unwrap();
  assert_eq!(snapfire_fsr_terminal::render(&node, 20).lines()[0], "yes");
}

#[test]
fn a_page_reads_its_resident_memory() {
  let page = "import { Text } from \"@snapfire/fsr/terminal/ink\";\nimport { system } from \"@snapfire/fsr/terminal\";\n\nexport default function Memory() {\n  return <Text>{system.memory() > 0 ? \"resident\" : \"none\"}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let node = session.view().unwrap();
  assert_eq!(snapfire_fsr_terminal::render(&node, 30).lines()[0].trim_end(), "resident");
}

#[test]
fn a_mount_effect_branches_before_it_sets_state() {
  let page = "import { useEffect, useState } from \"react\";\nimport { Text } from \"@snapfire/fsr/terminal/ink\";\n\nconst startup = { wasUpdated: true, oldVersion: \"1.0\" };\n\nexport default function Note() {\n  const [note, setNote] = useState<string | null>(null);\n  const [applied, setApplied] = useState(true);\n  useEffect(() => {\n    if (startup.wasUpdated && startup.oldVersion) {\n      setNote(`updated from ${startup.oldVersion}`);\n      setApplied(false);\n    }\n  }, []);\n  return <Text>{note ?? \"fresh\"} {applied ? \"applied\" : \"pending\"}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let node = session.view().unwrap();
  assert_eq!(snapfire_fsr_terminal::render(&node, 40).lines()[0].trim_end(), "updated from 1.0 pending");
}

#[test]
fn a_module_let_takes_an_awaited_value_by_assignment_in_an_async_function() {
  let page = "import { useEffect, useState } from \"react\";\nimport { Text } from \"@snapfire/fsr/terminal/ink\";\n\nlet cached: string | null = null;\nconst lookup = async (query: string) => query.toUpperCase();\nconst ensure = async (query: string) => {\n  if (!cached) {\n    cached = await lookup(query);\n  }\n  return cached;\n};\n\nexport default function Found() {\n  const [found, setFound] = useState(\"none\");\n  useEffect(() => {\n    const run = async () => {\n      const value = await ensure(\"ab\");\n      setFound(value);\n    };\n    run();\n  }, []);\n  return <Text>{found}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 10).lines()[0].trim_end().to_owned();
  session.view().unwrap();
  assert_eq!(line(session.view().unwrap()), "AB");
}

#[test]
fn a_function_deletes_a_field_of_the_object_it_normalizes() {
  let page = "import { Text } from \"@snapfire/fsr/terminal/ink\";\n\ntype Verbs = { punctuation?: string; format?: string };\n\nconst normalize = (config: { verbs: Verbs }) => {\n  if (config.verbs.punctuation) {\n    config.verbs.format = \"{}\" + config.verbs.punctuation;\n    delete config.verbs.punctuation;\n  }\n  return config;\n};\n\nexport default function Shown() {\n  const config = normalize({ verbs: { punctuation: \"...\" } });\n  return <Text>{config.verbs.format} {\"punctuation\" in config.verbs ? \"kept\" : \"dropped\"}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let node = session.view().unwrap();
  assert_eq!(snapfire_fsr_terminal::render(&node, 30).lines()[0].trim_end(), "{}... dropped");
}

#[test]
fn instanceof_error_tells_a_thrown_error_from_another_value() {
  let page = "import { Text } from \"@snapfire/fsr/terminal/ink\";\n\nconst explain = (e: unknown) => (e instanceof Error ? `${e.name}: ${e.message}` : \"not an error\");\n\nexport default function Explained() {\n  return <Text>{explain(new Error(\"boom\"))} | {explain(\"text\")} | {explain({ message: \"shape\" })}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let node = session.view().unwrap();
  assert_eq!(snapfire_fsr_terminal::render(&node, 60).lines()[0].trim_end(), "Error: boom | not an error | not an error");
}

#[test]
fn a_write_through_a_field_alias_reaches_the_object_it_came_from() {
  let page = "import { Text } from \"@snapfire/fsr/terminal/ink\";\n\ntype Verbs = { punctuation?: string; format?: string };\ntype Config = { settings: { verbs: Verbs; theme: string } };\n\nconst normalize = (config: Config) => {\n  const verbs = config.settings.verbs;\n  if (verbs.punctuation) {\n    verbs.format = \"{}\" + verbs.punctuation;\n    delete verbs.punctuation;\n  }\n  return config;\n};\n\nexport default function Shown() {\n  const config = normalize({ settings: { verbs: { punctuation: \"...\" }, theme: \"dark\" } });\n  return <Text>{config.settings.verbs.format ?? \"none\"} {\"punctuation\" in config.settings.verbs ? \"kept\" : \"dropped\"} {config.settings.theme}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let node = session.view().unwrap();
  assert_eq!(snapfire_fsr_terminal::render(&node, 40).lines()[0].trim_end(), "{}... dropped dark");
}

#[test]
fn an_async_function_awaits_inside_a_for_of_loop_and_a_counted_loop() {
  let dir = host_dir("loop");
  std::fs::write(dir.join("one.txt"), "one\n").unwrap();
  std::fs::write(dir.join("two.txt"), "two\n").unwrap();
  unsafe { std::env::set_var("FSR_TEST_LOOP_DIR", &dir); }
  let page = "import { useEffect, useState } from \"react\";\nimport { Text } from \"@snapfire/fsr/terminal/ink\";\nimport { file, path } from \"@snapfire/fsr/host\";\nimport { system } from \"@snapfire/fsr/terminal\";\n\nconst readAll = async (dir: string, names: string[]) => {\n  const out: string[] = [];\n  for (const name of names) {\n    const text = await file.read(path.join(dir, name));\n    out.push(text.trim());\n  }\n  let total = 0;\n  for (let i = 0; i < out.length; i++) {\n    const again = await file.read(path.join(dir, names[i]));\n    total += again.length;\n  }\n  return `${out.join(\",\")} ${total}`;\n};\n\nexport default function Files() {\n  const [text, setText] = useState(\"loading\");\n  useEffect(() => {\n    const run = async () => {\n      const joined = await readAll(system.env(\"FSR_TEST_LOOP_DIR\"), [\"one.txt\", \"two.txt\"]);\n      setText(joined);\n    };\n    run();\n  }, []);\n  return <Text>{text}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 30).lines()[0].trim_end().to_owned();
  session.view().unwrap();
  assert_eq!(line(session.view().unwrap()), "one,two 8");
}

#[test]
fn an_awaiting_loop_skips_an_item_with_continue() {
  let dir = host_dir("skip");
  std::fs::write(dir.join("one.txt"), "one\n").unwrap();
  std::fs::write(dir.join("two.txt"), "two\n").unwrap();
  unsafe { std::env::set_var("FSR_TEST_SKIP_DIR", &dir); }
  let page = "import { useEffect, useState } from \"react\";\nimport { Text } from \"@snapfire/fsr/terminal/ink\";\nimport { file, path } from \"@snapfire/fsr/host\";\nimport { system } from \"@snapfire/fsr/terminal\";\n\nconst readKept = async (dir: string, names: string[], skipped: Record<string, boolean | undefined>) => {\n  const out: string[] = [];\n  for (const name of names) {\n    if (skipped[name] === undefined) {\n      continue;\n    }\n    if (skipped[name]) continue;\n    const text = await file.read(path.join(dir, name));\n    out.push(text.trim());\n  }\n  return out.join(\",\");\n};\n\nexport default function Kept() {\n  const [text, setText] = useState(\"loading\");\n  useEffect(() => {\n    const run = async () => {\n      const joined = await readKept(system.env(\"FSR_TEST_SKIP_DIR\"), [\"zero.txt\", \"one.txt\", \"two.txt\"], { \"one.txt\": true, \"two.txt\": false });\n      setText(joined);\n    };\n    run();\n  }, []);\n  return <Text>{text}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 30).lines()[0].trim_end().to_owned();
  session.view().unwrap();
  assert_eq!(line(session.view().unwrap()), "two");
}

#[test]
fn an_async_local_storage_scopes_a_value_to_a_run_and_restores_the_one_before() {
  let page = "import { Text } from \"@snapfire/fsr/terminal/ink\";\nimport { Scope } from \"@snapfire/fsr/terminal\";\n\nconst scope = new Scope<{ id: string }>();\nconst current = () => scope.get()?.id ?? \"none\";\nconst within = (id: string, fn: () => string) => scope.run({ id }, fn);\n\nexport default function Scoped() {\n  const seen = within(\"a\", () => `${current()} ${within(\"b\", () => current())} ${current()}`);\n  return <Text>{seen} {current()}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let node = session.view().unwrap();
  assert_eq!(snapfire_fsr_terminal::render(&node, 30).lines()[0].trim_end(), "a b a none");
}

#[test]
fn an_awaiting_loop_returns_early_from_its_body() {
  let dir = host_dir("early");
  std::fs::write(dir.join("one.txt"), "one\n").unwrap();
  std::fs::write(dir.join("two.txt"), "two\n").unwrap();
  std::fs::write(dir.join("three.txt"), "three\n").unwrap();
  unsafe { std::env::set_var("FSR_TEST_EARLY_DIR", &dir); }
  let page = "import { useEffect, useState } from \"react\";\nimport { Text } from \"@snapfire/fsr/terminal/ink\";\nimport { file, path } from \"@snapfire/fsr/host\";\nimport { system } from \"@snapfire/fsr/terminal\";\n\nconst firstMatching = async (dir: string, names: string[], wanted: string) => {\n  let looked = 0;\n  for (const name of names) {\n    looked++;\n    const text = await file.read(path.join(dir, name));\n    if (text.trim() === wanted) {\n      return `${name} after ${looked}`;\n    }\n  }\n  return `none after ${looked}`;\n};\n\nexport default function Found() {\n  const [text, setText] = useState(\"loading\");\n  useEffect(() => {\n    const run = async () => {\n      const hit = await firstMatching(system.env(\"FSR_TEST_EARLY_DIR\"), [\"one.txt\", \"two.txt\", \"three.txt\"], \"two\");\n      const miss = await firstMatching(system.env(\"FSR_TEST_EARLY_DIR\"), [\"one.txt\"], \"zero\");\n      setText(`${hit} | ${miss}`);\n    };\n    run();\n  }, []);\n  return <Text>{text}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 60).lines()[0].trim_end().to_owned();
  session.view().unwrap();
  assert_eq!(line(session.view().unwrap()), "two.txt after 2 | none after 1");
}

#[test]
fn the_value_of_an_earlier_await_survives_a_later_one_in_a_handler_and_in_a_module_function() {
  let page = "import { useEffect, useState } from \"react\";\nimport { Text } from \"@snapfire/fsr/terminal/ink\";\n\nconst lookup = async (q: string) => q.toUpperCase();\nconst both = async () => {\n  const a = await lookup(\"x\");\n  const b = await lookup(\"y\");\n  return a + b;\n};\n\nexport default function Pairs() {\n  const [text, setText] = useState(\"loading\");\n  useEffect(() => {\n    const run = async () => {\n      const first = await lookup(\"p\");\n      const second = await lookup(\"q\");\n      const joined = await both();\n      setText(`${first}${second} ${joined}`);\n    };\n    run();\n  }, []);\n  return <Text>{text}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 30).lines()[0].trim_end().to_owned();
  session.view().unwrap();
  assert_eq!(line(session.view().unwrap()), "PQ XY");
}

#[test]
fn a_terminal_page_reads_and_writes_front_matter() {
  let page = "import { Text } from \"@snapfire/fsr/terminal/ink\";\nimport { text } from \"@snapfire/fsr/host\";\n\nconst source = text.withFrontMatter(\"Body\", { name: \"prompt\", tags: [\"a\", \"b\"] }, { delimiters: [\"<!--\", \"-->\"] });\n\nexport default function Matter() {\n  const parsed = text.frontMatter(source, { delimiters: [\"<!--\", \"-->\"] });\n  return <Text>{parsed.data.name} {parsed.data.tags.join(\"+\")} {parsed.content.trim()}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let node = session.view().unwrap();
  assert_eq!(snapfire_fsr_terminal::render(&node, 30).lines()[0].trim_end(), "prompt a+b Body");
}

#[test]
fn an_awaited_read_that_fails_inside_a_try_runs_its_catch() {
  let dir = host_dir("missing");
  unsafe { std::env::set_var("FSR_TEST_MISSING", &dir); }
  let page = "import { useEffect, useState } from \"react\";\nimport { Text } from \"@snapfire/fsr/terminal/ink\";\nimport { file } from \"@snapfire/fsr/host\";\nimport { system } from \"@snapfire/fsr/terminal\";\n\nexport default function Stat() {\n  const [text, setText] = useState(\"checking\");\n  useEffect(() => {\n    const run = async () => {\n      try {\n        await file.read(`${system.env(\"FSR_TEST_MISSING\")}/missing.txt`);\n        setText(\"found\");\n      } catch (error) {\n        setText(`${error.code}`);\n      }\n    };\n    run();\n  }, []);\n  return <Text>{text}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap();
  let line = |node| snapfire_fsr_terminal::render(&node, 30).lines()[0].trim_end().to_owned();
  session.view().unwrap();
  assert_eq!(line(session.view().unwrap()), "ENOENT");
}

#[test]
fn a_handler_calls_the_extensions_the_session_was_given() {
  let page = "import { useState } from \"react\";\nimport { clipboard } from \"@snapfire/fsr/terminal\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Copy() {\n  const [copied, setCopied] = useState(\"\");\n  useInput((input) => {\n    if (input === \"c\") {\n      clipboard.write(\"copied text\");\n      setCopied(\"yes\");\n    }\n  });\n  return <Text>copied {copied}</Text>;\n}\n";
  let app = app(page);
  let written = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
  let mut extensions = snapfire_fsr_ir::Extensions::standard();
  let into = written.clone();
  extensions.register("clipboard.write", snapfire_fsr_ir::ext::Reach::Process, move |_, args| {
    into.lock().unwrap().push(snapfire_fsr_ir::ext::text("clipboard.write", args, 0)?.to_owned());
    Ok(Value::Null)
  });
  let mut session = Session::open(&app).unwrap().with_extensions(std::sync::Arc::new(extensions));
  let Some(Press::Input(c)) = key_event(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE)) else { panic!("c is input") };
  session.press(&c).unwrap();
  assert_eq!(*written.lock().unwrap(), ["copied text"]);
}

#[test]
fn a_flag_the_loader_sets_through_a_module_function_is_what_the_page_reads() {
  let flags = "let debugOn = false;\nlet seen = 0;\n\nexport const isDebug = (): boolean => debugOn;\nexport const enableDebug = (): void => {\n  debugOn = true;\n  seen = seen + 1;\n};\nexport const timesSeen = (): number => seen;\n";
  let page = "import { Text } from \"@snapfire/fsr/terminal/ink\";\nimport { isDebug, timesSeen } from \"./flags\";\n\nexport default function Page({ name }: { name: string }) {\n  return <Text>{name} {isDebug() ? \"debug\" : \"quiet\"} {timesSeen()}</Text>;\n}\n";
  let loader = "import { enableDebug } from \"./flags\";\n\nexport async function load({ params }: { params: Record<string, string> }) {\n  if (params.debug === \"true\") enableDebug();\n  return { name: \"tool\" };\n}\n";
  let app = app_with_loader(page, loader);
  std::fs::write(app.join("routes/flags.ts"), flags).unwrap();
  let args = ["--debug".to_owned()];
  let mut session = Session::open_with(&app, snapfire_fsr_cli::terminal::params(&args)).unwrap_or_else(|why| panic!("{why}"));
  let node = session.view().unwrap();
  assert_eq!(snapfire_fsr_terminal::render(&node, 30).lines()[0].trim_end(), "tool debug 1");
  let mut quiet = Session::open(&app).unwrap_or_else(|why| panic!("{why}"));
  let node = quiet.view().unwrap();
  assert_eq!(snapfire_fsr_terminal::render(&node, 30).lines()[0].trim_end(), "tool quiet 0", "a session the loader set nothing for starts from the module's own values");
}

/// Answers one HTTP request at `/` with `body`, the address to reach it at.
fn answering(body: &'static str) -> String {
  use std::io::{BufRead, BufReader, Write};
  let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
  let base = format!("http://{}", listener.local_addr().unwrap());
  std::thread::spawn(move || {
    let Ok((stream, _)) = listener.accept() else { return };
    let mut reader = BufReader::new(stream);
    loop {
      let mut line = String::new();
      if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
        break;
      }
    }
    let mut stream = reader.into_inner();
    let _ = write!(stream, "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
  });
  base
}

#[test]
fn a_page_effect_fetches_off_the_step_and_continues_with_the_response() {
  let base = answering(r#"{"name":"fetched"}"#);
  let page = format!("import {{ useEffect, useState }} from \"react\";\nimport {{ Text }} from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Page() {{\n  const [text, setText] = useState(\"waiting\");\n  useEffect(() => {{\n    const run = async () => {{\n      const response = await fetch(\"{base}/\");\n      if (!response.ok) {{\n        setText(`failed ${{response.status}}`);\n        return;\n      }}\n      const data = await response.json();\n      setText(data.name);\n    }};\n    run();\n  }}, []);\n  return <Text>{{text}}</Text>;\n}}\n");
  let mut session = Session::open(&app(&page)).unwrap_or_else(|why| panic!("{why}"));
  let line = |node| snapfire_fsr_terminal::render(&node, 30).lines()[0].trim_end().to_owned();
  assert_eq!(line(session.view().unwrap()), "waiting", "the fetch does not hold the step");
  let calls = session.take_calls();
  assert_eq!(calls.len(), 1, "the effect asked for one call");
  for call in calls {
    let answer = call.perform(session.services());
    session.answer(call, answer).unwrap();
  }
  assert_eq!(line(session.view().unwrap()), "fetched");
}

#[test]
fn a_loader_fetches_before_the_page_draws() {
  let base = answering(r#"{"name":"loaded"}"#);
  let page = "import { Text } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Page({ name }: { name: string }) {\n  return <Text>{name}</Text>;\n}\n";
  let loader = format!("export async function load() {{\n  const response = await fetch(\"{base}/\");\n  const data = await response.json();\n  return {{ name: data.name }};\n}}\n");
  let mut session = Session::open(&app_with_loader(page, &loader)).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(snapfire_fsr_terminal::render(&session.view().unwrap(), 30).lines()[0].trim_end(), "loaded");
}

/// A page whose effect shows what `download(url)` resolves to, `download` a module async function holding `inner` inside a `try` that awaits `fetch`.
fn nested_try_page(base: &str, inner: &str) -> String {
  format!("import {{ useEffect, useState }} from \"react\";\nimport {{ Text }} from \"@snapfire/fsr/terminal/ink\";\n\nasync function download(url: string): Promise<string> {{\n  try {{\n    const response = await fetch(url);\n    if (response.status === 404) {{\n      throw new Error(\"not found\");\n    }}\n    const data = await response.json();\n    let note = \"none\";\n{inner}\n    return `${{data.name}} ${{note}}`;\n  }} catch (error) {{\n    return `failed: ${{(error as Error).message}}`;\n  }}\n}}\n\nexport default function Page() {{\n  const [text, setText] = useState(\"waiting\");\n  useEffect(() => {{\n    const run = async () => {{\n      setText(await download(\"{base}/\"));\n    }};\n    run();\n  }}, []);\n  return <Text>{{text}}</Text>;\n}}\n")
}

/// The first line of `session` once every service call it makes is answered, along with each call those answers lead to.
fn answered_line(session: &mut Session) -> String {
  session.view().unwrap();
  loop {
    let calls = session.take_calls();
    if calls.is_empty() {
      break;
    }
    for call in calls {
      let answer = call.perform(session.services());
      session.answer(call, answer).unwrap();
    }
  }
  snapfire_fsr_terminal::render(&session.view().unwrap(), 40).lines()[0].trim_end().to_owned()
}

#[test]
fn a_try_that_awaits_inside_another_catches_its_own_rejection_and_goes_on_under_the_outer() {
  let base = answering(r#"{"name":"fetched"}"#);
  let inner = "    try {\n      await Promise.reject(new Error(\"inner\"));\n      note = \"missed\";\n    } catch (e) {\n      note = (e as Error).message;\n    }";
  let mut session = Session::open(&app(&nested_try_page(&base, inner))).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(answered_line(&mut session), "fetched inner");
}

#[test]
fn a_throw_after_a_try_that_awaits_inside_another_reaches_the_outer_catch() {
  let base = answering(r#"{"name":"fetched"}"#);
  let inner = "    try {\n      await Promise.resolve(1);\n    } catch {\n      note = \"wrong\";\n    }\n    throw new Error(\"late\");";
  let mut session = Session::open(&app(&nested_try_page(&base, inner))).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(answered_line(&mut session), "failed: late");
}

#[test]
fn a_rejection_in_the_catch_of_a_try_inside_another_reaches_the_outer_catch() {
  let base = answering(r#"{"name":"fetched"}"#);
  let inner = "    try {\n      await Promise.reject(new Error(\"inner\"));\n    } catch {\n      await Promise.reject(new Error(\"again\"));\n    }";
  let mut session = Session::open(&app(&nested_try_page(&base, inner))).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(answered_line(&mut session), "failed: again");
}

#[test]
fn a_throw_after_an_await_in_a_try_reaches_its_catch() {
  let page = "import { useEffect, useState } from \"react\";\nimport { Text } from \"@snapfire/fsr/terminal/ink\";\n\nasync function check(): Promise<string> {\n  try {\n    const n = await Promise.resolve(404);\n    if (n === 404) {\n      throw new Error(\"not found\");\n    }\n    return \"found\";\n  } catch (error) {\n    return `failed: ${(error as Error).message}`;\n  }\n}\n\nexport default function Page() {\n  const [text, setText] = useState(\"waiting\");\n  useEffect(() => {\n    const run = async () => {\n      setText(await check());\n    };\n    run();\n  }, []);\n  return <Text>{text}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(answered_line(&mut session), "failed: not found");
}

/// The first line of a page whose effect shows what `work()` resolves to, `module` the module's async functions, once every promise it waits on has settled.
fn worked(module: &str) -> String {
  let page = format!("import {{ useEffect, useState }} from \"react\";\nimport {{ Text }} from \"@snapfire/fsr/terminal/ink\";\n\n{module}\n\nexport default function Page() {{\n  const [text, setText] = useState(\"waiting\");\n  useEffect(() => {{\n    const run = async () => {{\n      setText(await work());\n    }};\n    run();\n  }}, []);\n  return <Text>{{text}}</Text>;\n}}\n");
  let mut session = Session::open(&app(&page)).unwrap_or_else(|why| panic!("{why}"));
  answered_line(&mut session)
}

#[test]
fn a_break_leaves_a_loop_that_awaits_and_runs_what_follows_it() {
  let module = "async function work(): Promise<string> {\n  let seen = \"\";\n  for (let i = 0; i < 5; i++) {\n    const v = await Promise.resolve(i);\n    if (v === 3) break;\n    seen = seen + v;\n  }\n  return `${seen} after`;\n}";
  assert_eq!(worked(module), "012 after");
}

#[test]
fn a_loop_that_awaits_returns_from_inside_a_try_and_breaks_from_its_catch() {
  let module = "async function attempt(n: number): Promise<string> {\n  await Promise.resolve(0);\n  if (n === 2) return \"two\";\n  throw new Error(n === 1 ? \"stop\" : \"missing\");\n}\n\nasync function find(from: number): Promise<string> {\n  for (let p = from; p >= 0; p--) {\n    try {\n      return `found ${await attempt(p)}`;\n    } catch (error) {\n      if ((error as Error).message === \"stop\") break;\n    }\n  }\n  return \"fell back\";\n}\n\nasync function work(): Promise<string> {\n  const high = await find(4);\n  const low = await find(1);\n  return `${high} | ${low}`;\n}";
  assert_eq!(worked(module), "found two | fell back");
}

#[test]
fn a_throw_in_a_try_inside_a_loop_that_awaits_runs_the_catch_and_the_next_pass() {
  let module = "async function work(): Promise<string> {\n  for (const text of [\"{bad\", \"[1\", '{\"name\":\"ok\"}']) {\n    try {\n      const raw = await Promise.resolve(text);\n      const parsed = JSON.parse(raw);\n      return `parsed ${parsed.name}`;\n    } catch {\n    }\n  }\n  return \"none\";\n}";
  assert_eq!(worked(module), "parsed ok");
}

#[test]
fn a_continue_nested_in_a_loop_that_awaits_runs_the_step_and_the_next_pass() {
  let module = "async function work(): Promise<string> {\n  let out = \"\";\n  for (let i = 0; i < 4; i++) {\n    const v = await Promise.resolve(i);\n    if (v > 0) {\n      if (v % 2 === 1) {\n        continue;\n      }\n      out = out + \"e\";\n    }\n    out = out + v;\n  }\n  return out;\n}";
  assert_eq!(worked(module), "0e2");
}

#[test]
fn a_throw_between_two_awaits_in_a_try_reaches_its_catch() {
  let module = "async function work(): Promise<string> {\n  try {\n    const a = await Promise.resolve(\"{bad\");\n    const parsed = JSON.parse(a);\n    const b = await Promise.resolve(parsed);\n    return `got ${b}`;\n  } catch (error) {\n    return \"caught\";\n  }\n}";
  assert_eq!(worked(module), "caught");
}

#[test]
fn a_throw_between_two_awaits_outside_any_try_rejects_the_functions_promise() {
  let module = "async function inner(): Promise<string> {\n  const a = await Promise.resolve(\"{bad\");\n  const parsed = JSON.parse(a);\n  await Promise.resolve(parsed);\n  return \"done\";\n}\n\nasync function work(): Promise<string> {\n  try {\n    return await inner();\n  } catch {\n    return \"rejected\";\n  }\n}";
  assert_eq!(worked(module), "rejected");
}

#[test]
fn a_catch_that_throws_inside_a_loop_that_awaits_rejects_the_functions_promise() {
  let module = "async function inner(): Promise<string> {\n  for (const n of [1, 2]) {\n    try {\n      await Promise.reject(new Error(`bad ${n}`));\n    } catch (error) {\n      throw error;\n    }\n  }\n  return \"done\";\n}\n\nasync function work(): Promise<string> {\n  try {\n    return await inner();\n  } catch (error) {\n    return `rejected ${(error as Error).message}`;\n  }\n}";
  assert_eq!(worked(module), "rejected bad 1");
}

#[test]
fn a_return_before_the_first_await_settles_the_functions_promise() {
  let module = "async function inner(skip: boolean): Promise<string> {\n  if (skip) return \"skipped\";\n  const v = await Promise.resolve(\"ran\");\n  return v;\n}\n\nasync function work(): Promise<string> {\n  const first = await inner(true);\n  const second = await inner(false);\n  return `${first} ${second}`;\n}";
  assert_eq!(worked(module), "skipped ran");
}

#[test]
fn a_return_inside_a_plain_loop_in_a_try_that_awaits_settles_and_a_local_written_there_reaches_what_follows() {
  let returns = "async function work(): Promise<string> {\n  try {\n    const xs = await Promise.resolve([1, 2, 3]);\n    let seen = 0;\n    for (const x of xs) {\n      seen = seen + 1;\n      if (x > 1) return `${x} after ${seen}`;\n    }\n    return \"none\";\n  } catch {\n    return \"caught\";\n  }\n}";
  assert_eq!(worked(returns), "2 after 2");
  let falls = "async function work(): Promise<string> {\n  let sum = 0;\n  try {\n    const xs = await Promise.resolve([1, 2, 3]);\n    for (const x of xs) {\n      sum = sum + x;\n      if (x > 5) return \"big\";\n    }\n  } catch {\n    return \"caught\";\n  }\n  return `sum ${sum}`;\n}";
  assert_eq!(worked(falls), "sum 6");
}

#[test]
fn a_function_whose_loop_writes_its_own_local_runs_after_an_await() {
  let module = "function pick(xs: number[]): string {\n  let seen = 0;\n  for (const x of xs) {\n    seen = seen + 1;\n    if (x > 1) return `${x} after ${seen}`;\n  }\n  return \"none\";\n}\n\nasync function work(): Promise<string> {\n  const xs = await Promise.resolve([1, 2, 3]);\n  return pick(xs);\n}";
  assert_eq!(worked(module), "2 after 2");
}

#[test]
fn a_call_on_a_standard_namespace_takes_an_awaited_argument() {
  let module = "async function work(): Promise<string> {\n  const parsed = JSON.parse(await Promise.resolve('{\"name\":\"ok\"}'));\n  const top = Math.max(await Promise.resolve(2), 1);\n  return `${parsed.name} ${top}`;\n}";
  assert_eq!(worked(module), "ok 2");
}

#[test]
fn an_await_that_runs_only_on_one_side_of_an_operator_runs_only_then() {
  let module = "let calls = 0;\n\nasync function load(n: number): Promise<number> {\n  calls = calls + 1;\n  return await Promise.resolve(n * 2);\n}\n\nasync function work(): Promise<string> {\n  const none: number | undefined = undefined;\n  const seven: number | undefined = 7;\n  const a = none ?? (await load(1));\n  const b = seven ?? (await load(100));\n  const c = seven > 5 && (await load(3));\n  const d = seven > 9 || (await load(4));\n  const e = seven > 9 ? await load(5) : (await load(6)) + 1;\n  const f = seven < 9 || (await load(200));\n  return `${a} ${b} ${c} ${d} ${e} ${f} after ${calls}`;\n}";
  assert_eq!(worked(module), "2 7 6 8 13 true after 4");
}

#[test]
fn an_assignment_to_a_local_inside_an_expression_writes_the_local_and_reads_as_the_value() {
  let module = "function count(content: string): string {\n  const re = /v(\\d)/g;\n  const seen: string[] = [];\n  let match;\n  while ((match = re.exec(content)) !== null) {\n    seen.push(match[1]);\n  }\n  let n = 0;\n  const size = (n = seen.length) > 1 ? \"many\" : \"few\";\n  return `${seen.join(\",\")} ${size} ${n}`;\n}\n\nasync function work(): Promise<string> {\n  const text = await Promise.resolve(\"v1 v2 v3\");\n  return count(text);\n}";
  assert_eq!(worked(module), "1,2,3 many 3");
}

#[test]
fn a_terminal_program_reads_its_command_line_through_system_argv() {
  let page = "import { Text } from \"@snapfire/fsr/terminal/ink\";\nimport { system } from \"@snapfire/fsr/terminal\";\n\nexport default function Page({ first }: { first: string }) {\n  return <Text>{first} of {system.argv().length}</Text>;\n}\n";
  let loader = "import { system } from \"@snapfire/fsr/terminal\";\n\nexport async function load() {\n  const argv = system.argv();\n  return { first: `${argv[1]}|${argv.slice(2).join(\",\")}` };\n}\n";
  let app = app_with_loader(page, loader);
  let args = ["--apply".to_owned(), "now".to_owned()];
  let mut session = Session::open_args(&app, &args).unwrap_or_else(|why| panic!("{why}"));
  let node = session.view().unwrap();
  let program = std::fs::canonicalize(&app).unwrap();
  assert_eq!(snapfire_fsr_terminal::render(&node, 200).lines()[0].trim_end(), format!("{}|--apply,now of 4", program.display()));
}

/// A terminal application with the root page and loader given, a page at `/pick` and one at `/items/[id]`, each with its loader.
fn routed_app(root_page: &str, root_loader: &str) -> std::path::PathBuf {
  let app = app_with_loader(root_page, root_loader);
  let write = |at: &str, text: &str| {
    let file = app.join(at);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
  };
  write("src/mode.ts", "let mode = \"unset\";\n\nexport function setMode(next: string) {\n  mode = next;\n}\n\nexport function getMode(): string {\n  return mode;\n}\n");
  write("routes/pick/page.tsx", "import { Text } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Pick({ from, mode }: { from: string; mode: string }) {\n  return <Text>pick from {from} in {mode}</Text>;\n}\n");
  write("routes/pick/page.loader.ts", "import { getMode } from \"@src/mode\";\n\nexport async function load({ query }: { query: { from?: string } }) {\n  return { from: query.from ?? \"nowhere\", mode: getMode() };\n}\n");
  write("routes/items/[id]/page.tsx", "import { Text } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Item({ id, loud }: { id: string; loud: string }) {\n  return <Text>item {id} {loud}</Text>;\n}\n");
  write("routes/items/[id]/page.loader.ts", "export async function load({ params }: { params: { id: string; loud?: string } }) {\n  return { id: params.id, loud: params.loud === \"true\" ? \"loud\" : \"quiet\" };\n}\n");
  app
}

const ROOT_PAGE: &str = "import { Text } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Page({ shown }: { shown: string }) {\n  return <Text>root {shown}</Text>;\n}\n";

fn shown(session: &mut Session) -> Vec<String> {
  snapfire_fsr_terminal::render(&session.view().unwrap(), 20).lines().iter().map(|l| l.trim_end().to_owned()).filter(|l| !l.is_empty()).collect()
}

fn first_line(session: &mut Session) -> String {
  snapfire_fsr_terminal::render(&session.view().unwrap(), 60).lines()[0].trim_end().to_owned()
}

#[test]
fn a_session_opens_the_page_its_path_names_with_the_route_and_the_command_line_as_params() {
  let app = routed_app(ROOT_PAGE, "export async function load() {\n  return { shown: \"page\" };\n}\n");
  let mut item = Session::open_at(&app, "/items/7", &["--loud".to_owned()]).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(first_line(&mut item), "item 7 loud");
  let mut root = Session::open_at(&app, "/", &[]).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(first_line(&mut root), "root page");
}

#[test]
fn a_loader_that_redirects_moves_the_session_to_that_page_with_its_query_and_the_module_state_it_left() {
  let loader = "import { setMode } from \"@src/mode\";\n\nexport async function load({ params }: { params: { pick?: string } }) {\n  setMode(\"chosen\");\n  if (params.pick === \"true\") return Response.redirect(\"/pick?from=root\");\n  return { shown: \"stayed\" };\n}\n";
  let app = routed_app(ROOT_PAGE, loader);
  let mut picked = Session::open_args(&app, &["--pick".to_owned()]).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(first_line(&mut picked), "pick from root in chosen");
  let mut stayed = Session::open_args(&app, &[]).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(first_line(&mut stayed), "root stayed");
}

#[test]
fn a_path_no_page_answers_and_a_redirect_that_never_ends_are_refused_by_name() {
  let app = routed_app(ROOT_PAGE, "export async function load() {\n  return Response.redirect(\"/\");\n}\n");
  let missing = Session::open_at(&app, "/nowhere", &[]).err().expect("no page");
  assert!(missing.contains("/nowhere") && missing.contains("/pick") && missing.contains("/items/{id}"), "{missing}");
  let endless = Session::open_at(&app, "/", &[]).err().expect("a loop");
  assert!(endless.contains("redirect") && endless.contains("/"), "{endless}");
}

#[test]
fn a_loader_reads_back_module_state_that_only_the_modules_own_functions_touch() {
  let loader = "import { getMode, setMode } from \"@src/mode\";\n\nexport async function load() {\n  setMode(\"written\");\n  return { shown: getMode() };\n}\n";
  let app = routed_app(ROOT_PAGE, loader);
  let mut session = Session::open(&app).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(first_line(&mut session), "root written");
}

fn pressed(c: char) -> Value {
  let Some(Press::Input(key)) = key_event(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)) else { panic!("{c} is input") };
  key
}

const NAVIGATING_PAGE: &str = "import { useEffect, useState } from \"react\";\nimport { Text, navigate, useInput } from \"@snapfire/fsr/terminal/ink\";\nimport { setMode } from \"@src/mode\";\n\nexport default function Page({ shown }: { shown: string }) {\n  const [ticks, setTicks] = useState(0);\n  useEffect(() => {\n    const timer = setInterval(() => setTicks((n) => n + 1), 10);\n    return () => clearInterval(timer);\n  }, []);\n  useInput((input) => {\n    if (input === \"g\") {\n      setMode(\"moved\");\n      navigate(\"/pick?from=key\");\n    }\n    if (input === \"a\") {\n      void (async () => {\n        const id = await Promise.resolve(9);\n        navigate(`/items/${id}`);\n      })();\n    }\n  });\n  return <Text>root {shown} {ticks}</Text>;\n}\n";

#[test]
fn a_handler_that_navigates_moves_the_session_to_that_page_with_the_module_state_it_left() {
  let app = routed_app(NAVIGATING_PAGE, "export async function load() {\n  return { shown: \"page\" };\n}\n");
  let mut session = Session::open(&app).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(first_line(&mut session), "root page 0");
  session.press(&pressed('g')).unwrap();
  assert_eq!(first_line(&mut session), "pick from key in moved");
}

#[test]
fn an_async_function_navigates_after_an_await() {
  let app = routed_app(NAVIGATING_PAGE, "export async function load() {\n  return { shown: \"page\" };\n}\n");
  let mut session = Session::open(&app).unwrap_or_else(|why| panic!("{why}"));
  session.view().unwrap();
  session.press(&pressed('a')).unwrap();
  assert_eq!(first_line(&mut session), "item 9 quiet");
}

#[test]
fn a_timer_of_the_page_a_session_left_no_longer_fires() {
  let app = routed_app(NAVIGATING_PAGE, "export async function load() {\n  return { shown: \"page\" };\n}\n");
  let mut session = Session::open(&app).unwrap_or_else(|why| panic!("{why}"));
  session.view().unwrap();
  let timers = session.take_started();
  assert_eq!(timers.len(), 1, "the root page's interval");
  session.fire(&timers[0]).unwrap();
  assert_eq!(first_line(&mut session), "root page 1");
  session.press(&pressed('g')).unwrap();
  assert!(!session.holds(&timers[0]), "the interval belongs to the page the session left");
  session.fire(&timers[0]).unwrap();
  assert_eq!(first_line(&mut session), "pick from key in moved");
}

#[test]
fn a_handler_runs_the_function_a_child_passes_it_on_a_copy_and_sets_state_from_what_it_changed() {
  let page = "import { useCallback, useState } from \"react\";\nimport { Box, Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\ninterface Settings {\n  count: number;\n  name: string;\n}\n\nfunction Child({ update }: { update: (change: (settings: Settings) => void) => void }) {\n  useInput((input) => {\n    if (input === \"x\") {\n      update((settings) => {\n        settings.count = settings.count + 1;\n        settings.name = \"changed\";\n      });\n    }\n  });\n  return <Text>child</Text>;\n}\n\nexport default function Page() {\n  const [config, setConfig] = useState({ settings: { count: 0, name: \"first\" }, applied: true });\n  const updateSettings = useCallback(\n    (updateFn: (settings: Settings) => void) => {\n      const next = JSON.parse(JSON.stringify(config.settings)) as Settings;\n      updateFn(next);\n      setConfig((prev) => ({ ...prev, settings: next, applied: false }));\n    },\n    [config.settings]\n  );\n  return (\n    <Box flexDirection=\"column\">\n      <Text>{config.settings.count} {config.settings.name} {String(config.applied)}</Text>\n      <Child update={updateSettings} />\n    </Box>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(first_line(&mut session), "0 first true");
  session.press(&pressed('x')).unwrap();
  assert_eq!(first_line(&mut session), "1 changed false");
  session.press(&pressed('x')).unwrap();
  assert_eq!(first_line(&mut session), "2 changed false");
}

#[test]
fn a_handler_called_with_a_function_that_does_nothing_still_runs_the_rest_of_itself() {
  let page = "import { useCallback, useEffect, useState } from \"react\";\nimport { Text } from \"@snapfire/fsr/terminal/ink\";\n\ninterface Settings {\n  count: number;\n}\n\nexport default function Page() {\n  const [config, setConfig] = useState({ settings: { count: 0 }, applied: true });\n  const updateSettings = useCallback(\n    (updateFn: (settings: Settings) => void) => {\n      const next = JSON.parse(JSON.stringify(config.settings)) as Settings;\n      updateFn(next);\n      setConfig((prev) => ({ ...prev, settings: next, applied: false }));\n    },\n    [config.settings]\n  );\n  useEffect(() => {\n    updateSettings(() => {});\n  }, []);\n  return <Text>{config.settings.count} {String(config.applied)}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(first_line(&mut session), "0 false");
}

#[test]
fn a_for_each_statement_runs_in_a_function_an_async_function_calls_in_a_module_that_writes_a_module_let() {
  let module = "let last = \"none\";\n\nconst warn = (): void => {\n  const items = [\"a\", \"b\", null].filter(item => item !== null);\n  const kept = items.filter(item => {\n    try {\n      return item !== \"z\";\n    } catch {\n      return false;\n    }\n  });\n  if (kept.length > 0) {\n    console.warn(\"some\");\n    kept.forEach(item => {\n      console.warn(`  - ${item}`);\n    });\n    console.warn(\"done\");\n  }\n};\n\nasync function work(): Promise<string> {\n  try {\n    warn();\n    const read = await Promise.resolve(\"read\");\n    last = read;\n    return `${read} ${last}`;\n  } catch {\n    return \"failed\";\n  }\n}";
  assert_eq!(worked(module), "read read");
}

#[test]
fn a_page_that_does_not_lower_is_refused_for_what_neither_pass_takes() {
  let module = "let last = \"none\";\n\nconst warn = (): void => {\n  const items = [\"a\", \"b\"];\n  if (items.length > 0) {\n    console.warn(\"some\");\n    items.forEach(item => {\n      console.warn(`  - ${item}`);\n    });\n  }\n};\n\nasync function work(): Promise<string> {\n  warn();\n  const read = await Promise.resolve(\"read\");\n  last = read;\n  mystery(read);\n  return last;\n}";
  let page = format!("import {{ useEffect, useState }} from \"react\";\nimport {{ Text }} from \"@snapfire/fsr/terminal/ink\";\n\n{module}\n\nexport default function Page() {{\n  const [text, setText] = useState(\"waiting\");\n  useEffect(() => {{\n    const run = async () => {{\n      setText(await work());\n    }};\n    run();\n  }}, []);\n  return <Text>{{text}}</Text>;\n}}\n");
  let refused = Session::open(&app(&page)).err().expect("`mystery` is declared nowhere");
  assert!(refused.contains("`mystery`"), "{refused}");
}

#[test]
fn an_enum_is_the_object_of_its_members_with_numbers_read_back_by_value() {
  let kinds = "export enum Menu {\n  THEMES = 'Themes',\n  MISC = 'Misc',\n}\n\nexport enum Level {\n  Low,\n  Mid = 5,\n  High,\n  Mask = 1 << 3,\n  Both = Low | Mask,\n}\n";
  let page = "import { useState } from \"react\";\nimport { Text } from \"@snapfire/fsr/terminal/ink\";\nimport { Level, Menu } from \"@src/kinds\";\n\nenum Local {\n  On = 'on',\n}\n\nexport default function Page() {\n  const [view] = useState<Menu>(Menu.MISC);\n  return (\n    <Text>\n      {Menu.THEMES} {Level.Low} {Level.High} {Level.Mask} {Level.Both} {Level[6]} {Object.keys(Menu).join(\",\")} {view === Menu.MISC ? \"misc\" : \"other\"} {Local.On}\n    </Text>\n  );\n}\n";
  let app = app(page);
  std::fs::create_dir_all(app.join("src")).unwrap();
  std::fs::write(app.join("src/kinds.ts"), kinds).unwrap();
  let mut session = Session::open(&app).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(first_line(&mut session), "Themes 0 6 8 8 High THEMES,MISC misc on");
}

#[test]
fn a_transform_runs_its_function_over_each_line_of_what_its_children_draw() {
  let page = "import { Box, Text, Transform } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Page() {\n  return (\n    <Box flexDirection=\"column\">\n      <Transform transform={(line, index) => `${index}:${line.toUpperCase()}`}>\n        <Text>ab{\"\\n\"}cd</Text>\n      </Transform>\n      <Text>plain</Text>\n    </Box>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap_or_else(|why| panic!("{why}"));
  let drawn = snapfire_fsr_terminal::render(&session.view().unwrap(), 20);
  let lines: Vec<String> = drawn.lines().iter().map(|line| line.trim_end().to_owned()).collect();
  assert_eq!(lines, ["0:AB", "1:CD", "plain"]);
}

#[test]
fn a_transform_is_handed_the_styles_of_its_children_as_escape_codes() {
  let page = "import { Text, Transform } from \"@snapfire/fsr/terminal/ink\";\nimport { stripAnsi } from \"@snapfire/fsr/terminal\";\n\nexport default function Page() {\n  return (\n    <Transform transform={(line) => `${stripAnsi(line)} ${line.length > stripAnsi(line).length ? \"styled\" : \"bare\"}`}>\n      <Text color=\"red\">hot</Text>\n    </Transform>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(first_line(&mut session), "hot styled");
}

#[test]
fn a_link_component_written_over_transform_and_terminal_link_draws_its_text_and_address() {
  let page = "import type { ReactNode } from \"react\";\nimport { Text, Transform } from \"@snapfire/fsr/terminal/ink\";\nimport { terminalLink } from \"@snapfire/fsr/terminal\";\n\nconst Link = ({ children, url, fallback = true }: { children: ReactNode; url: string; fallback?: boolean }) => (\n  <Transform transform={text => terminalLink(text, url, { fallback })}>\n    <Text>{children}</Text>\n  </Transform>\n);\n\nexport default function Page() {\n  return <Link url=\"https://x.dev\">docs</Link>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(first_line(&mut session).replace('\u{200b}', ""), "docs (https://x.dev)");
}

/// REQUESTS 11.145.
#[test]
fn fsrs_link_draws_its_text_with_the_address_and_without_it_when_told() {
  let page = "import { Text } from \"@snapfire/fsr/terminal/ink\";\nimport Link from \"@snapfire/fsr/terminal/link\";\n\nexport default function Page() {\n  return (\n    <Text>\n      <Link url=\"https://x.dev\">docs</Link> <Link url=\"https://y.dev\" fallback={false}>more</Link>\n    </Text>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(first_line(&mut session).replace('\u{200b}', ""), "docs (https://x.dev) more");
}

/// REQUESTS 11.145.
#[test]
fn fsrs_select_input_moves_with_the_arrows_and_selects_with_return_or_a_number() {
  let page = |limit: &str| format!("import {{ useState }} from \"react\";\nimport {{ Box, Text }} from \"@snapfire/fsr/terminal/ink\";\nimport SelectInput from \"@snapfire/fsr/terminal/select-input\";\n\nconst items = [\n  {{ label: \"First\", value: \"first\" }},\n  {{ label: \"Second\", value: \"second\" }},\n  {{ label: \"Third\", value: \"third\" }},\n];\n\nexport default function Pick() {{\n  const [picked, setPicked] = useState(\"\");\n  const [over, setOver] = useState(\"\");\n  return (\n    <Box flexDirection=\"column\">\n      <SelectInput items={{items}}{limit} onSelect={{(item) => setPicked(item.value)}} onHighlight={{(item) => setOver(item.value)}} />\n      <Text>picked {{picked}} over {{over}}</Text>\n    </Box>\n  );\n}}\n");
  let press = |code: KeyCode| {
    let Some(Press::Input(press)) = key_event(KeyEvent::new(code, KeyModifiers::NONE)) else { panic!("{code:?} is input") };
    press
  };
  let lines = |node| snapfire_fsr_terminal::render(&node, 30).lines().iter().map(|l| l.trim_end().to_owned()).filter(|l| !l.is_empty()).collect::<Vec<_>>();

  let mut session = Session::open(&app(&page(""))).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(lines(session.view().unwrap()), ["\u{276f} First", "  Second", "  Third", "picked  over"]);
  assert_eq!(lines(session.press(&press(KeyCode::Down)).unwrap()), ["  First", "\u{276f} Second", "  Third", "picked  over second"]);
  session.press(&press(KeyCode::Char('j'))).unwrap();
  assert_eq!(lines(session.press(&press(KeyCode::Down)).unwrap()), ["\u{276f} First", "  Second", "  Third", "picked  over first"], "down from the last item is the first");
  assert_eq!(lines(session.press(&press(KeyCode::Up)).unwrap()), ["  First", "  Second", "\u{276f} Third", "picked  over third"], "up from the first item is the last");
  assert_eq!(lines(session.press(&press(KeyCode::Enter)).unwrap())[3], "picked third over third");
  assert_eq!(lines(session.press(&press(KeyCode::Char('1'))).unwrap())[3], "picked first over third", "a number selects the item at that place");

  let mut session = Session::open(&app(&page(" limit={2}"))).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(lines(session.view().unwrap()), ["\u{276f} First", "  Second", "picked  over"]);
  session.press(&press(KeyCode::Down)).unwrap();
  assert_eq!(lines(session.press(&press(KeyCode::Down)).unwrap()), ["  Second", "\u{276f} Third", "picked  over third"], "past the last line shown the list turns");
}

/// REQUESTS 11.145.
#[test]
fn fsrs_symbols_are_the_figures_and_the_log_marks_a_terminal_draws() {
  let page = "import { Box, Text } from \"@snapfire/fsr/terminal/ink\";\nimport figures, { fallbackSymbols, isUnicodeSupported, logSymbols, replaceSymbols } from \"@snapfire/fsr/terminal/symbols\";\n\nexport default function Page() {\n  return (\n    <Box flexDirection=\"column\">\n      <Text>\n        {figures.tick} {figures.pointer} {figures.arrowRight} {String(isUnicodeSupported())} {fallbackSymbols.tick} {replaceSymbols(\"\u{2714} ok\", { useFallback: true })}\n      </Text>\n      <Text>\n        {logSymbols.success} done {logSymbols.error} failed\n      </Text>\n    </Box>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap_or_else(|why| panic!("{why}"));
  let lines: Vec<String> = snapfire_fsr_terminal::render(&session.view().unwrap(), 40).lines().iter().map(|l| l.trim_end().to_owned()).collect();
  assert_eq!(lines[0], "\u{2714} \u{276f} \u{2192} true \u{221a} \u{221a} ok");
  assert!(lines[1].contains("\u{2714}") && lines[1].contains("done") && lines[1].contains("\u{2716}") && lines[1].contains("failed"), "{:?}", lines[1]);
}

/// REQUESTS 11.145.
#[test]
fn fsrs_gradient_colours_what_it_wraps_by_name_or_by_its_colours() {
  let page = "import { Box, Text } from \"@snapfire/fsr/terminal/ink\";\nimport Gradient from \"@snapfire/fsr/terminal/gradient\";\n\nexport default function Page() {\n  return (\n    <Box flexDirection=\"column\">\n      <Gradient colors={[\"#ff0000\", \"#0000ff\"]}>\n        <Text>abc</Text>\n      </Gradient>\n      <Gradient name=\"summer\">\n        <Text>ab</Text>\n      </Gradient>\n    </Box>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap_or_else(|why| panic!("{why}"));
  let frame = snapfire_fsr_terminal::render(&session.view().unwrap(), 10);
  assert_eq!(frame.lines()[..2].iter().map(|l| l.trim_end().to_owned()).collect::<Vec<_>>(), ["abc", "ab"]);
  use snapfire_fsr_terminal::Color;
  assert_eq!([frame.cell(0, 0).style.color, frame.cell(1, 0).style.color, frame.cell(2, 0).style.color], [Some(Color::Rgb(255, 0, 0)), Some(Color::Rgb(128, 0, 128)), Some(Color::Rgb(0, 0, 255))]);
  assert_eq!([frame.cell(0, 1).style.color, frame.cell(1, 1).style.color], [Some(Color::Rgb(0xfd, 0xbb, 0x2d)), Some(Color::Rgb(0x22, 0xc1, 0xc3))], "summer runs from #fdbb2d to #22c1c3");
}

#[test]
fn a_component_reads_a_context_the_file_that_places_it_exports() {
  let page = "import { createContext } from \"react\";\nimport { Child } from \"@src/Child\";\n\nexport const Settings = createContext({ name: \"default\", count: 0 });\n\nexport default function Page() {\n  return (\n    <Settings.Provider value={{ name: \"given\", count: 2 }}>\n      <Child />\n    </Settings.Provider>\n  );\n}\n";
  let child = "import { useContext } from \"react\";\nimport { Text } from \"@snapfire/fsr/terminal/ink\";\nimport { Settings } from \"../routes/page\";\n\nexport function Child() {\n  const { name, count } = useContext(Settings);\n  return (\n    <Text>\n      {name} {count}\n    </Text>\n  );\n}\n";
  let app = app(page);
  std::fs::create_dir_all(app.join("src")).unwrap();
  std::fs::write(app.join("src/Child.tsx"), child).unwrap();
  let mut session = Session::open(&app).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(first_line(&mut session), "given 2");
}

#[test]
fn an_effect_runs_an_async_function_called_in_place_under_void() {
  let page = "import { useEffect, useState } from \"react\";\nimport { Text } from \"@snapfire/fsr/terminal/ink\";\n\nconst load = async (ok: boolean): Promise<string[]> => {\n  await Promise.resolve(0);\n  if (!ok) throw new Error(\"offline\");\n  return [\"a\", \"b\"];\n};\n\nfunction Shown({ ok }: { ok: boolean }) {\n  const [state, setState] = useState<{ status: string; shown: string }>({ status: \"loading\", shown: \"\" });\n  useEffect(() => {\n    void (async () => {\n      try {\n        const entries = await load(ok);\n        setState({ status: \"loaded\", shown: entries.join(\",\") });\n      } catch ($caught1) {\n        const err = $caught1 as Error;\n        setState({ status: \"error\", shown: err.message });\n      }\n    })();\n  }, []);\n  return <Text>{state.status} {state.shown}</Text>;\n}\n\nexport default function Page() {\n  return (\n    <>\n      <Shown ok={true} />\n      <Shown ok={false} />\n    </>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap_or_else(|why| panic!("{why}"));
  session.view().unwrap();
  let drawn = snapfire_fsr_terminal::render(&session.view().unwrap(), 40);
  let lines: Vec<String> = drawn.lines().iter().map(|line| line.trim_end().to_owned()).collect();
  assert_eq!(lines, ["loaded a,b", "error offline"]);
}

#[test]
fn a_return_inside_a_try_of_an_async_handler_runs_its_finally_and_nothing_after_the_try() {
  let page = "import { useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Page() {\n  const [log, setLog] = useState(\"start\");\n  const [busy, setBusy] = useState(false);\n  useInput((input) => {\n    void (async () => {\n      setBusy(true);\n      try {\n        const value = await Promise.resolve(input);\n        if (value === \"2\") return;\n        if (value === \"3\") {\n          await Promise.reject(new Error(\"refused\"));\n        }\n        setLog(`loaded ${value}`);\n      } catch {\n        if (input === \"3\") return;\n        setLog(\"failed\");\n      } finally {\n        setBusy(false);\n      }\n      setLog((was) => `${was} after`);\n    })();\n  });\n  return (\n    <Text>\n      {log} {busy ? \"busy\" : \"idle\"}\n    </Text>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap_or_else(|why| panic!("{why}"));
  session.view().unwrap();
  session.press(&pressed('1')).unwrap();
  assert_eq!(first_line(&mut session), "loaded 1 after idle");
  session.press(&pressed('2')).unwrap();
  assert_eq!(first_line(&mut session), "loaded 1 after idle", "the return ran the finally and not what follows the try");
  session.press(&pressed('3')).unwrap();
  assert_eq!(first_line(&mut session), "loaded 1 after idle", "a return in the catch does the same");
  session.press(&pressed('4')).unwrap();
  assert_eq!(first_line(&mut session), "loaded 4 after idle");
}

#[test]
fn style_ansi_draws_what_the_same_style_on_text_draws() {
  let mut colors: Vec<String> = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"].iter().flat_map(|name| [(*name).to_owned(), format!("{name}Bright")]).collect();
  colors.extend(["gray", "grey", "#ff8800", "rgb(1, 2, 3)"].map(str::to_owned));
  let rows: String = colors.iter().map(|color| format!("      <Box>\n        <Text color=\"{color}\">a</Text>\n        <Text>{{styleAnsi(\"b\", {{ color: \"{color}\" }})}}</Text>\n        <Text backgroundColor=\"{color}\">c</Text>\n        <Text>{{styleAnsi(\"d\", {{ backgroundColor: \"{color}\" }})}}</Text>\n      </Box>\n")).collect();
  let page = format!("import {{ Box, Text }} from \"@snapfire/fsr/terminal/ink\";\nimport {{ ansiStyle, styleAnsi }} from \"@snapfire/fsr/terminal\";\n\nexport default function Page() {{\n  const flags = {{ bold: true, dimColor: true, italic: true, underline: true, strikethrough: true, inverse: true }};\n  return (\n    <Box flexDirection=\"column\">\n{rows}      <Box>\n        <Text bold dimColor italic underline strikethrough inverse>a</Text>\n        <Text>{{styleAnsi(\"b\", flags)}}</Text>\n      </Box>\n      <Text>{{styleAnsi(\"a\" + styleAnsi(\"b\", {{ color: \"blue\" }}) + \"c\", {{ color: \"red\" }})}}</Text>\n      <Text>{{styleAnsi(\"e\", ansiStyle(\"bgRed\", ansiStyle(\"bold\")) ?? {{}})}}</Text>\n      <Text>{{styleAnsi(\"f\", ansiStyle(\"sparkle\") ?? {{}})}}</Text>\n    </Box>\n  );\n}}\n");
  let mut session = Session::open(&app(&page)).unwrap_or_else(|why| panic!("{why}"));
  session.resize(12, 30);
  let frame = snapfire_fsr_terminal::render(&session.view().unwrap(), 12);
  for (y, color) in colors.iter().enumerate() {
    let parsed = snapfire_fsr_terminal::Color::parse(color);
    assert!(parsed.is_some(), "{color}");
    assert_eq!(frame.cell(0, y).style.color, parsed, "{color}");
    assert_eq!(frame.cell(1, y).style, frame.cell(0, y).style, "{color}");
    assert_eq!(frame.cell(2, y).style.background, parsed, "{color}");
    assert_eq!(frame.cell(3, y).style, frame.cell(2, y).style, "{color} as a background");
  }
  let y = colors.len();
  assert!(frame.cell(0, y).style.bold && frame.cell(0, y).style.inverse);
  assert_eq!(frame.cell(1, y).style, frame.cell(0, y).style, "every flag");
  let ansi = |n| Some(snapfire_fsr_terminal::Color::Ansi(n));
  assert_eq!([0, 1, 2].map(|x| frame.cell(x, y + 1).style.color), [ansi(1), ansi(4), ansi(1)], "the red comes back after the blue");
  assert_eq!((frame.cell(0, y + 2).style.background, frame.cell(0, y + 2).style.bold), (ansi(1), true));
  assert!(frame.cell(0, y + 3).style.is_plain(), "a name that is no style leaves the text plain");
  assert_eq!(frame.lines()[y + 1..y + 4].iter().map(|l| l.trim_end().to_owned()).collect::<Vec<_>>(), ["abc", "e", "f"]);
}

#[test]
fn an_arrow_called_in_place_inside_markup_draws_the_markup_its_branch_returns() {
  let page = "import { useState } from \"react\";\nimport { Box, Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nconst items = [\"a\", \"b\", \"c\"];\n\nexport default function Page() {\n  const [n, setN] = useState(0);\n  useInput(() => setN(n + 1));\n  return (\n    <Box flexDirection=\"column\">\n      <Text>top</Text>\n      {(() => {\n        const max = 2;\n        if (n < 1) {\n          const shown = items.slice(0, max);\n          return (\n            <>\n              {shown.map((item) => (\n                <Text key={item}>{item}</Text>\n              ))}\n            </>\n          );\n        }\n        return <Text>later {n + max}</Text>;\n      })()}\n      {n > 1 && (() => <Text>past one</Text>)()}\n    </Box>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(shown(&mut session), ["top", "a", "b"]);
  session.press(&pressed('x')).unwrap();
  assert_eq!(shown(&mut session), ["top", "later 3"]);
  session.press(&pressed('x')).unwrap();
  assert_eq!(shown(&mut session), ["top", "later 4", "past one"]);
}

#[test]
fn a_handler_calls_an_arrow_const_the_component_declares_below_it_for_its_value() {
  let page = "import { useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Page() {\n  const [a, setA] = useState(1);\n  useInput(() => {\n    adjust(1);\n  });\n  const adjust = (delta: number) => {\n    const [r] = doubled(a + delta);\n    setA(r);\n  };\n  const doubled = (n: number): [number] => {\n    n *= 2;\n    return [n];\n  };\n  return <Text>{a}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(first_line(&mut session), "1");
  session.press(&pressed('x')).unwrap();
  assert_eq!(first_line(&mut session), "4");
  session.press(&pressed('x')).unwrap();
  assert_eq!(first_line(&mut session), "10");
}

#[test]
fn a_setters_updater_calls_a_helper_the_component_declares_below_the_handler() {
  let page = "import { useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Page() {\n  const [a, setA] = useState({ h: 1 });\n  const [b, setB] = useState(0);\n  useInput(() => {\n    adjust(1);\n  });\n  const adjust = (delta: number) => {\n    setA((prev) => {\n      const next = { ...prev };\n      next.h = prev.h + delta;\n      const [r] = doubled(next.h);\n      setB(r);\n      return next;\n    });\n  };\n  const doubled = (n: number): [number] => {\n    n *= 2;\n    return [n];\n  };\n  return (\n    <Text>\n      {a.h} {b}\n    </Text>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(first_line(&mut session), "1 0");
  session.press(&pressed('x')).unwrap();
  assert_eq!(first_line(&mut session), "2 4");
  session.press(&pressed('x')).unwrap();
  assert_eq!(first_line(&mut session), "3 6");
}

#[test]
fn a_setter_an_updater_calls_on_one_branch_sets_only_when_the_branch_runs() {
  let page = "import { useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Page() {\n  const [a, setA] = useState(1);\n  const [b, setB] = useState(9);\n  const [c, setC] = useState(\"-\");\n  useInput((input) => {\n    if (input === \"n\") return;\n    setA((prev) => {\n      if (prev > 1) {\n        setB(prev);\n        if (prev > 2) return prev;\n      }\n      setC(`at ${prev}`);\n      return prev + 1;\n    });\n  });\n  return (\n    <Text>\n      {a} {b} {c}\n    </Text>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(first_line(&mut session), "1 9 -");
  session.press(&pressed('n')).unwrap();
  assert_eq!(first_line(&mut session), "1 9 -", "a handler that returned first runs no updater");
  session.press(&pressed('x')).unwrap();
  assert_eq!(first_line(&mut session), "2 9 at 1");
  session.press(&pressed('x')).unwrap();
  assert_eq!(first_line(&mut session), "3 2 at 2");
  session.press(&pressed('x')).unwrap();
  assert_eq!(first_line(&mut session), "3 3 at 2", "the early return keeps the state and skips the set after it");
}

const PICKING_CHILD: &str = "function Child({ onPick }: { onPick: (n: number) => void }) {\n  useInput(() => onPick(2));\n  return <Text>child</Text>;\n}\n";

#[test]
fn a_handler_handed_to_a_child_that_does_not_lower_refuses_the_page() {
  let page = format!("import {{ useState }} from \"react\";\nimport {{ Box, Text, useInput }} from \"@snapfire/fsr/terminal/ink\";\n\n{PICKING_CHILD}\nexport default function Page() {{\n  const [n, setN] = useState(0);\n  const pick = (v: number) => {{\n    missing(v);\n    setN(5);\n  }};\n  return (\n    <Box>\n      <Text>{{n}} </Text>\n      <Child onPick={{pick}} />\n    </Box>\n  );\n}}\n");
  let refused = Session::open(&app(&page)).err().map(|why| why.to_string()).unwrap_or_else(|| "the page opened".to_owned());
  assert!(refused.contains("routes/page.tsx:12:5: a call to `missing`, which the build cannot follow"), "{refused}");
  let inline = page.replace("onPick={pick}", "onPick={(v: number) => {\n          missing(v);\n          setN(5);\n        }}");
  let refused = Session::open(&app(&inline)).err().map(|why| why.to_string()).unwrap_or_else(|| "the page opened".to_owned());
  assert!(refused.contains("a call to `missing`, which the build cannot follow"), "an arrow written at the prop: {refused}");
}

#[test]
fn a_setter_handed_to_a_child_by_name_sets_the_state_when_the_child_calls_it() {
  let page = format!("import {{ useState }} from \"react\";\nimport {{ Box, Text, useInput }} from \"@snapfire/fsr/terminal/ink\";\n\n{PICKING_CHILD}\nexport default function Page() {{\n  const [n, setN] = useState(0);\n  return (\n    <Box>\n      <Text>{{n}} </Text>\n      <Child onPick={{setN}} />\n    </Box>\n  );\n}}\n");
  let mut session = Session::open(&app(&page)).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(first_line(&mut session), "0 child");
  session.press(&pressed('x')).unwrap();
  assert_eq!(first_line(&mut session), "2 child");
}

#[test]
fn a_switch_in_a_handler_runs_the_case_its_value_matches() {
  let page = "import { useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Page() {\n  const [a, setA] = useState(\"-\");\n  const [n, setN] = useState(0);\n  useInput((input) => {\n    setN(n + 1);\n    switch (input) {\n      case \"a\":\n      case \"b\":\n        setA(\"ab\");\n        break;\n      case \"c\":\n        setA(\"c\");\n        return;\n      case \"d\": {\n        const next = \"d\" + n;\n        setA(next);\n        break;\n      }\n      default:\n        setA(\"other\");\n    }\n    setN(n + 10);\n  });\n  return (\n    <Text>\n      {a} {n}\n    </Text>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(first_line(&mut session), "- 0");
  session.press(&pressed('a')).unwrap();
  assert_eq!(first_line(&mut session), "ab 10");
  session.press(&pressed('b')).unwrap();
  assert_eq!(first_line(&mut session), "ab 20", "a case with no statements shares the next one's");
  session.press(&pressed('c')).unwrap();
  assert_eq!(first_line(&mut session), "c 21", "a case that returns ends the handler");
  session.press(&pressed('d')).unwrap();
  assert_eq!(first_line(&mut session), "d21 31");
  session.press(&pressed('x')).unwrap();
  assert_eq!(first_line(&mut session), "other 41");
}

#[test]
fn a_loop_in_a_handler_sets_state_from_the_pass_it_stops_at() {
  let page = "import { useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nconst ROWS = [[\"a\", \"b\"], [\"c\"], [\"d\", \"e\", \"f\"]];\n\nexport default function Page() {\n  const [row, setRow] = useState(0);\n  const [col, setCol] = useState(0);\n  const [n, setN] = useState(0);\n  useInput((input) => {\n    if (input === \"q\") {\n      for (const cells of ROWS) {\n        if (cells.length === 1) {\n          setRow(9);\n          return;\n        }\n      }\n    }\n    for (let r = 0; r < ROWS.length; r++) {\n      const c = ROWS[r].indexOf(input);\n      if (c >= 0) {\n        setRow(r);\n        setCol(c);\n        break;\n      }\n    }\n    setN(n + 1);\n  });\n  return (\n    <Text>\n      {row} {col} {n}\n    </Text>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(first_line(&mut session), "0 0 0");
  session.press(&pressed('e')).unwrap();
  assert_eq!(first_line(&mut session), "2 1 1");
  session.press(&pressed('z')).unwrap();
  assert_eq!(first_line(&mut session), "2 1 2", "a loop that never reaches a setter leaves the state");
  session.press(&pressed('c')).unwrap();
  assert_eq!(first_line(&mut session), "1 0 3");
  session.press(&pressed('q')).unwrap();
  assert_eq!(first_line(&mut session), "9 0 3", "a return inside the loop ends the handler");
}

#[test]
fn a_destructuring_assignment_in_a_handler_writes_each_element_of_its_local() {
  let page = "import { useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Page() {\n  const [items, setItems] = useState([\"a\", \"b\", \"c\"]);\n  const [at, setAt] = useState(1);\n  useInput((input) => {\n    if (input === \"w\") {\n      if (at > 0) {\n        const next = [...items];\n        [next[at - 1], next[at]] = [next[at], next[at - 1]];\n        setItems(next);\n        setAt((prev) => prev - 1);\n      }\n    } else if (input === \"s\") {\n      if (at < items.length - 1) {\n        const next = [...items];\n        [next[at], next[at + 1]] = [next[at + 1], next[at]];\n        setItems(next);\n        setAt((prev) => prev + 1);\n      }\n    }\n  });\n  return (\n    <Text>\n      {items.join(\"\")} {at}\n    </Text>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(first_line(&mut session), "abc 1");
  session.press(&pressed('w')).unwrap();
  assert_eq!(first_line(&mut session), "bac 0");
  session.press(&pressed('w')).unwrap();
  assert_eq!(first_line(&mut session), "bac 0");
  session.press(&pressed('s')).unwrap();
  assert_eq!(first_line(&mut session), "abc 1");
  session.press(&pressed('s')).unwrap();
  assert_eq!(first_line(&mut session), "acb 2");
}

#[test]
fn a_function_handed_to_a_handler_swaps_two_elements_through_a_name_for_the_list() {
  let page = "import { useCallback, useState } from \"react\";\nimport { Box, Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\ninterface Settings {\n  names?: string[];\n}\n\nfunction Child({ update }: { update: (change: (settings: Settings) => void) => void }) {\n  const [at, setAt] = useState(1);\n  useInput((input) => {\n    if (input === \"u\") {\n      if (at > 0) {\n        update((s) => {\n          if (!s.names) return;\n          const arr = s.names;\n          [arr[at - 1], arr[at]] = [arr[at], arr[at - 1]];\n        });\n        setAt((prev) => prev - 1);\n      }\n    }\n  });\n  return <Text>at {at}</Text>;\n}\n\nexport default function Page() {\n  const [config, setConfig] = useState({ settings: { names: [\"a\", \"b\", \"c\"] } });\n  const updateSettings = useCallback(\n    (updateFn: (settings: Settings) => void) => {\n      const next = JSON.parse(JSON.stringify(config.settings)) as Settings;\n      updateFn(next);\n      setConfig((prev) => ({ ...prev, settings: next }));\n    },\n    [config.settings]\n  );\n  return (\n    <Box flexDirection=\"column\">\n      <Text>{config.settings.names.join(\"\")}</Text>\n      <Child update={updateSettings} />\n    </Box>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(shown(&mut session), ["abc", "at 1"]);
  session.press(&pressed('u')).unwrap();
  assert_eq!(shown(&mut session), ["bac", "at 0"]);
  session.press(&pressed('u')).unwrap();
  assert_eq!(shown(&mut session), ["bac", "at 0"]);
}

#[test]
fn an_expression_made_only_to_see_whether_it_throws_runs_inside_a_try() {
  let page = "import { useEffect, useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Page() {\n  const [text, setText] = useState(\"a\");\n  const [error, setError] = useState(\"-\");\n  useInput((input) => setText(input === \"x\" ? \"(\" : input));\n  useEffect(() => {\n    try {\n      new RegExp(text, \"g\");\n      setError(\"fine\");\n    } catch (e) {\n      setError(\"bad: \" + (e as Error).message);\n    }\n  }, [text]);\n  return <Text>{error}</Text>;\n}\n";
  let mut session = Session::open(&app(page)).unwrap_or_else(|why| panic!("{why}"));
  assert_eq!(first_line(&mut session), "fine");
  session.press(&pressed('x')).unwrap();
  assert!(first_line(&mut session).starts_with("bad: "), "{}", first_line(&mut session));
  session.press(&pressed('b')).unwrap();
  assert_eq!(first_line(&mut session), "fine");
}

#[test]
fn a_return_under_two_branches_of_a_handler_ends_the_handler() {
  let page = "import { useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Page() {\n  const [a, setA] = useState(0);\n  const [b, setB] = useState(0);\n  useInput((input) => {\n    if (input !== \"n\") {\n      if (input === \"x\") return;\n      setA(a + 1);\n    } else {\n      switch (input) {\n        case \"n\":\n          if (b > 0) return;\n          break;\n      }\n    }\n    setB(b + 1);\n  });\n  return (\n    <Text>\n      {a} {b}\n    </Text>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap_or_else(|why| panic!("{why}"));
  session.press(&pressed('x')).unwrap();
  assert_eq!(first_line(&mut session), "0 0", "the inner return leaves nothing after the outer branch to run");
  session.press(&pressed('y')).unwrap();
  assert_eq!(first_line(&mut session), "1 1");
  session.press(&pressed('n')).unwrap();
  assert_eq!(first_line(&mut session), "1 1", "a return under a case under a branch ends the handler too");
}

#[test]
fn a_return_in_a_function_a_handler_calls_ends_that_function_only() {
  let page = "import { useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Page() {\n  const [a, setA] = useState(0);\n  const [b, setB] = useState(0);\n  const bump = (input: string) => {\n    if (input === \"x\") return;\n    setA(a + 1);\n  };\n  useInput((input) => {\n    bump(input);\n    setB(b + 1);\n  });\n  return (\n    <Text>\n      {a} {b}\n    </Text>\n  );\n}\n";
  let mut session = Session::open(&app(page)).unwrap_or_else(|why| panic!("{why}"));
  session.press(&pressed('x')).unwrap();
  assert_eq!(first_line(&mut session), "0 1");
  session.press(&pressed('y')).unwrap();
  assert_eq!(first_line(&mut session), "1 2");
}

const MENU: &str = "import { useMemo, useState } from \"react\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\n\ninterface Item {\n  title: string;\n  toggle: () => void;\n  increment?: () => void;\n}\n\nfunction Menu() {\n  const [index, setIndex] = useState(0);\n  const [warned, setWarned] = useState(false);\n  const [count, setCount] = useState(0);\n  const items: Item[] = useMemo(\n    () => [\n      {\n        title: \"warn\",\n        toggle: () => {\n          if (!warned) {\n            setWarned(true);\n          } else {\n            setWarned(false);\n          }\n        },\n      },\n      {\n        title: \"count\",\n        toggle: () => {\n          setCount((c) => c + 1);\n        },\n        increment: () => {\n          setCount((c) => c + 10);\n        },\n      },\n    ],\n    [warned],\n  );\n  useInput((input, key) => {\n    if (key.downArrow) {\n      setIndex((i) => Math.min(items.length - 1, i + 1));\n    } else if (key.upArrow) {\n      setIndex((i) => Math.max(0, i - 1));\n    } else if (input === \" \") {\n      items[index]?.toggle();\n    } else if (key.rightArrow) {\n      items[index]?.increment?.();\n    } else if (input === \"x\") {\n      setCount(5);\n      items[1].toggle();\n      setCount((c) => c * 2);\n    }\n  });\n  return (\n    <Text>\n      {items[index].title} {String(warned)} {count}\n    </Text>\n  );\n}\n\nexport default function Page() {\n  return <Menu />;\n}\n";

#[test]
fn a_function_kept_in_data_sets_state_when_a_handler_calls_it() {
  let mut session = Session::open(&app(MENU)).unwrap_or_else(|why| panic!("{why}"));
  let plain = |code| {
    let Some(Press::Input(key)) = key_event(KeyEvent::new(code, KeyModifiers::NONE)) else { panic!("an input") };
    key
  };
  assert_eq!(first_line(&mut session), "warn false 0");
  session.press(&pressed(' ')).unwrap();
  assert_eq!(first_line(&mut session), "warn true 0", "the function the list holds sets the state");
  session.press(&pressed(' ')).unwrap();
  assert_eq!(first_line(&mut session), "warn false 0", "it reads the state of the render it was made in");
  session.press(&plain(KeyCode::Right)).unwrap();
  assert_eq!(first_line(&mut session), "warn false 0", "an item without the function is passed over");
  session.press(&plain(KeyCode::Down)).unwrap();
  session.press(&pressed(' ')).unwrap();
  assert_eq!(first_line(&mut session), "count false 1");
  session.press(&plain(KeyCode::Right)).unwrap();
  assert_eq!(first_line(&mut session), "count false 11");
  session.press(&pressed('x')).unwrap();
  assert_eq!(first_line(&mut session), "count false 12", "the function's set lands between the handler's own: (5 + 1) * 2");
}
