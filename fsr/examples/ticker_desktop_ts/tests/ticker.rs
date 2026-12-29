//! The ticker's backend, with no window and no browser: what a page on the topic is told and what the application makes of what it says.

use std::sync::Arc;

use bytes::Bytes;
use http::Request;
use snapfire_fsr_host::{Host, RenderMode};
use http_body_util::BodyExt;
use ticker_desktop_ts::{TOPIC, Ticker, Tools, almanac};

fn rows(frame: Option<String>) -> serde_json::Value {
  serde_json::from_str::<serde_json::Value>(&frame.expect("a frame")).expect("a frame is JSON")["rows"].clone()
}

#[tokio::test]
async fn a_page_on_the_topic_is_told_the_count_hears_each_word_and_starts_the_count_over() {
  let ticker = Arc::new(Ticker::new(false));
  let hearing = ticker.clone();
  let host = Host::from(env!("CARGO_MANIFEST_DIR")).unwrap().native("ticker", Arc::new(Tools::new(ticker.clone()))).socket(move |who, on| hearing.on(who, on)).build().unwrap();
  let page = host.render_to_string("/", RenderMode::Html, Default::default()).await.unwrap();
  assert!(page.contains("id=\"words\"") && page.contains("id=\"clock\""), "{page}");

  let mut pipe = host.pipe(Request::get(format!("/_sf/socket?topic={TOPIC}")).body(Bytes::new()).unwrap()).await.ok().expect("anyone may open the ticker");
  assert_eq!(rows(pipe.next().await), serde_json::json!([{ "key": "count", "value": 0 }]));
  host.sockets().push(TOPIC, ticker.next());
  host.sockets().push(TOPIC, ticker.next());
  assert_eq!(rows(pipe.next().await), serde_json::json!([{ "key": "word", "value": "1. a" }, { "key": "count", "value": 1 }]));
  assert_eq!(rows(pipe.next().await)[0], serde_json::json!({ "key": "word", "value": "2. page" }));

  pipe.said(r#"{"key":"seen","value":2}"#);
  assert_eq!(rows(pipe.next().await), serde_json::json!([{ "key": "seen", "value": 2 }]));
  pipe.said(r#"{"key":"reset","value":true}"#);
  assert_eq!(rows(pipe.next().await), serde_json::json!([{ "key": "count", "value": 0 }]));
  assert_eq!(ticker.count(), 0);
}

#[tokio::test]
async fn the_page_is_written_before_the_backend_has_counted_and_the_tally_follows_it() {
  let ticker = Arc::new(Ticker::new(false));
  ticker.next();
  let host = Host::from(env!("CARGO_MANIFEST_DIR")).unwrap().services_over(almanac(ticker.clone(), std::time::Duration::from_millis(50))).native("ticker", Arc::new(Tools::new(ticker.clone()))).socket(|_, _| Default::default()).build().unwrap();
  let mut body = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await.into_body();
  let mut frames = Vec::new();
  while let Some(frame) = body.frame().await {
    frames.push(String::from_utf8(frame.unwrap().into_data().unwrap().to_vec()).unwrap());
  }
  assert!(frames.len() >= 2, "the document and at least the tally: {} frames", frames.len());
  assert!(frames[0].contains("id=\"words\"") && frames[0].contains("is counting its words") && !frames[0].contains("had pushed"), "{}", frames[0]);
  let tally = frames[1..].concat();
  assert!(tally.contains("<template data-sf-fill") && tally.contains("had pushed") && tally.contains("data-words=\"1\""), "{tally}");
}
