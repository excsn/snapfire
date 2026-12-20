//! `fsr window`: looking at the page of the window `fsr dev --desktop` opened, choosing the page events its log records
//! and reading the log.

use std::path::PathBuf;

use snapfire_fsr_cli::window;
use snapfire_fsr_desktop::diag::{self, Diagnostics, Order};
use snapfire_fsr_host::window::Look;

fn app(name: &str) -> PathBuf {
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-window-{name}-{}-{nanos}", std::process::id()));
  std::fs::create_dir_all(&dir).unwrap();
  dir
}

#[test]
fn the_dev_window_keeps_its_diagnostics_in_the_apps_fsr_dev_directory() {
  assert_eq!(window::dir(std::path::Path::new("/p/app")), PathBuf::from("/p/app/.fsr/dev"));
}

#[test]
fn look_writes_the_picture_and_reports_its_size_and_what_the_script_answered() {
  let app = app("look");
  let _running = diag::start(&Diagnostics::new(window::dir(&app)), |order| {
    if let Order::Look(script, reply) = order {
      reply(Ok(Look { picture: vec![137, 80, 78, 71], width: 1280.0, height: 800.0, page: format!("\"{}\"", script.unwrap_or_default()) }));
    }
  })
  .unwrap();
  let out = app.join("shot.png");
  let report = window::look(&app, Some("document.title".into()), Some(out.clone())).unwrap();
  assert_eq!(std::fs::read(&out).unwrap(), [137, 80, 78, 71]);
  assert!(report.contains(&out.display().to_string()) && report.contains("1280x800") && report.contains("\"document.title\""), "{report}");
  let default = window::look(&app, None, None).unwrap();
  assert!(window::dir(&app).join("look.png").is_file(), "{default}");
  std::fs::remove_dir_all(&app).unwrap();
}

#[test]
fn look_without_a_dev_window_says_how_to_open_one() {
  let app = app("closed");
  let refused = window::look(&app, None, None).unwrap_err();
  assert!(refused.contains("fsr dev --desktop"), "{refused}");
  std::fs::remove_dir_all(&app).unwrap();
}

#[test]
fn the_log_reads_as_one_line_per_record_with_its_time_and_fields() {
  let app = app("log");
  let running = diag::start(&Diagnostics::new(window::dir(&app)), |_| {}).unwrap();
  running.log.write("window", "file-drag", serde_json::json!({ "step": "enter", "x": 10, "y": 20, "paths": ["/a.wav"], "to": "page" }));
  running.log.write("page", "event", serde_json::json!({ "type": "drop", "target": "section.panel" }));
  let shown = window::log(&app, false).unwrap();
  let rows: Vec<&str> = shown.lines().collect();
  assert_eq!(rows.len(), 2, "{shown}");
  assert!(rows[0].contains("window") && rows[0].contains("file-drag") && rows[0].contains("step=enter") && rows[0].contains("paths=[\"/a.wav\"]") && rows[0].contains("to=page"), "{}", rows[0]);
  assert!(rows[1].contains("page") && rows[1].contains("type=drop") && rows[1].contains("target=section.panel"), "{}", rows[1]);
  assert_eq!(window::log(&app, true).unwrap(), "");
  assert_eq!(std::fs::metadata(window::dir(&app).join(diag::LOG_FILE)).unwrap().len(), 0);
  std::fs::remove_dir_all(&app).unwrap();
}

#[test]
fn watch_hands_the_window_the_event_names() {
  let app = app("watch");
  let heard = std::sync::Arc::new(parking_lot::Mutex::new(Vec::new()));
  let held = heard.clone();
  let _running = diag::start(&Diagnostics::new(window::dir(&app)), move |order| {
    if let Order::Watch(events) = order {
      held.lock().push(events);
    }
  })
  .unwrap();
  window::watch(&app, &["dragover".into(), "drop".into()]).unwrap();
  window::watch(&app, &[]).unwrap();
  assert_eq!(*heard.lock(), [vec!["dragover".to_owned(), "drop".to_owned()], Vec::new()]);
  std::fs::remove_dir_all(&app).unwrap();
}

#[test]
fn a_page_line_keeps_its_fields_in_the_order_the_page_sent_them() {
  let app = app("order");
  let running = diag::start(&Diagnostics::new(window::dir(&app)), |_| {}).unwrap();
  let (kind, fields) = diag::page_line(&format!("{}{}", diag::TRACE_PREFIX, r#"{"kind":"event","type":"click","target":"button","x":7,"y":9}"#)).unwrap();
  running.log.write("page", &kind, fields);
  let shown = window::log(&app, false).unwrap();
  assert!(shown.trim_end().ends_with("type=click target=button x=7 y=9"), "{shown}");
  std::fs::remove_dir_all(&app).unwrap();
}
