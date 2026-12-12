//! The ticker's tools, as an AI client, a script or the command line calls them: no window and no browser.

use std::sync::Arc;

use snapfire_fsr_host::Host;
use ticker_desktop_ts::{Ticker, Tools};

fn call(host: &Host, tool: &str) -> Result<serde_json::Value, String> {
  let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
  let args = ["call".to_owned(), tool.to_owned()];
  runtime.block_on(snapfire_fsr_host::tools::command(&host.tools(), &args)).map(|text| serde_json::from_str(&text).expect("a tool answers JSON"))
}

#[test]
fn the_tools_count_the_words_start_over_and_say_when_there_is_no_window_to_look_at() {
  let ticker = Arc::new(Ticker::new(false));
  let host = Host::from(env!("CARGO_MANIFEST_DIR")).unwrap().native("ticker", Arc::new(Tools::new(ticker.clone()))).build().unwrap();
  let mut names: Vec<String> = host.tools().tools().iter().map(|tool| tool.name.clone()).collect();
  names.sort();
  assert_eq!(names, ["ticker_look", "ticker_pushed", "ticker_start_over"], "{names:?}");

  ticker.next();
  ticker.next();
  assert_eq!(call(&host, "ticker_pushed").unwrap()["words"], 2);
  call(&host, "ticker_start_over").unwrap();
  assert_eq!(call(&host, "ticker_pushed").unwrap()["words"], 0);

  let looked = call(&host, "ticker_look").unwrap_err();
  assert!(looked.contains("no window"), "{looked}");
}
