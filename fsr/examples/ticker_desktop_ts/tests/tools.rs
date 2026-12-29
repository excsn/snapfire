//! The ticker's tools, as an AI client, a script or the command line calls them: no window and no browser.

use std::sync::Arc;

use snapfire_fsr_host::Host;
use ticker_desktop_ts::{Ticker, Tools};

fn call(host: &Host, tool: &str) -> Result<serde_json::Value, String> {
  call_with(host, tool, &[])
}

fn call_with(host: &Host, tool: &str, given: &[String]) -> Result<serde_json::Value, String> {
  let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
  let args: Vec<String> = ["call".to_owned(), tool.to_owned()].into_iter().chain(given.iter().cloned()).collect();
  runtime.block_on(snapfire_fsr_host::tools::command(&host.tools(), &args)).map(|text| serde_json::from_str(&text).expect("a tool answers JSON"))
}

#[test]
fn the_tools_count_the_words_start_over_and_say_when_there_is_no_window_to_look_at() {
  let ticker = Arc::new(Ticker::new(false));
  let host = Host::from(env!("CARGO_MANIFEST_DIR")).unwrap().native("ticker", Arc::new(Tools::new(ticker.clone()))).build().unwrap();
  let mut names: Vec<String> = host.tools().tools().iter().map(|tool| tool.name.clone()).collect();
  names.sort();
  assert_eq!(names, ["ticker_look", "ticker_pushed", "ticker_save", "ticker_start_over"], "{names:?}");

  ticker.next();
  ticker.next();
  assert_eq!(call(&host, "ticker_pushed").unwrap()["words"], 2);
  call(&host, "ticker_start_over").unwrap();
  assert_eq!(call(&host, "ticker_pushed").unwrap()["words"], 0);

  let looked = call(&host, "ticker_look").unwrap_err();
  assert!(looked.contains("no window"), "{looked}");
}

#[test]
fn the_count_is_saved_at_the_path_a_caller_names() {
  let ticker = Arc::new(Ticker::new(false));
  let host = Host::from(env!("CARGO_MANIFEST_DIR")).unwrap().native("ticker", Arc::new(Tools::new(ticker.clone()))).build().unwrap();
  let dir = std::env::temp_dir().join(format!("ticker-save-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  std::fs::create_dir_all(&dir).unwrap();
  let path = dir.join("count.txt");
  ticker.next();
  ticker.next();

  let saved = call_with(&host, "ticker_save", &[format!("path={}", path.display())]).unwrap();
  assert_eq!(saved["words"], 2, "{saved}");
  assert_eq!(saved["path"], path.display().to_string(), "{saved}");
  assert_eq!(saved["error"], "", "{saved}");
  assert_eq!(std::fs::read_to_string(&path).unwrap(), "2 words pushed\n");

  let nowhere = dir.join("missing/count.txt");
  let refused = call_with(&host, "ticker_save", &[format!("path={}", nowhere.display())]).unwrap_err();
  assert!(refused.contains("missing/count.txt: No such file or directory"), "a folder that is not there is said with the path: {refused}");
  std::fs::remove_dir_all(&dir).unwrap();
}
