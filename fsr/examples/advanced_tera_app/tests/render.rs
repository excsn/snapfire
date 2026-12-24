mod common;

use common::{app, render};
use futures::executor::block_on;
use snapfire_fsr_host::{HostError, RenderMode};
use snapfire_fsr_runtime::SessionCell;

#[test]
fn html_serves_the_walked_page_shape() {
  let host = app();
  let html = render(&host, "/dash/servers");

  assert!(html.starts_with("<!--sf-g:"), "the root segment delimiter leads: {html}");
  assert!(html.contains("<!doctype html>"), "layout owns the shell: {html}");
  assert!(html.contains("data-sf-segments"), "the navigator sidecar ships with the page");
  assert!(html.contains("<title>servers (2 servers) - SnapFire FSR</title>"), "metadata computed from loader data: {html}");
  assert!(html.contains("class=\"brand\" href=\"/\">SnapFire FSR</a>"), "layout loader data rendered");
  assert!(html.contains("<a href=\"/slow/servers\">"), "nav links for the navigator");
  assert!(html.contains("<h1>servers</h1>"), "route param reached the template");
  assert!(html.contains("<td>web-1</td>") && html.contains("<td>0.41</td>"), "page loader data rendered");
  assert!(
    html.contains("<sf-i id=\"sf-i0\" data-sf-module=\"components/ServerChart.tsx#default\"></sf-i>"),
    "island survives as an empty marker under the null-ssr path: {html}"
  );
  assert!(
    html.contains("data-sf-props=\"sf-i0\">{\"series\":{\"$\":\"ta\",\"k\":\"f64\","),
    "island props embed as tagged JSON: {html}"
  );
  assert!(!html.contains('\u{F8FF}'), "no marker delimiters leak into output");
}

#[test]
fn payload_mode_serves_wire_rows() {
  let host = app();
  let payload = block_on(host.render_to_string("/dash/servers", RenderMode::Payload, SessionCell::default())).unwrap();

  assert!({
    let head = format!("V {{\"fmt\":{},\"enc\":\"json\",\"ver\":\"", snapfire_fsr_payload::FORMAT_VERSION);
    payload.strip_prefix(head.as_str()).and_then(|rest| rest.split_once("\"}\nN ")).is_some_and(|(ver, _)| ver.len() == 16 && ver.bytes().all(|b| b.is_ascii_hexdigit()))
  }, "version row with the document version, then tree row: {payload}");
  assert!(payload.contains("[\"c\",{\"m\":\"components/ServerChart.tsx#default\""), "island rides as a client row");
  assert!(payload.contains("\"$\":\"ta\""), "typed array props survive the JSON-backed template context");
}

#[test]
fn unmatched_paths_are_not_found() {
  let host = app();
  let err = block_on(host.render_to_string("/nope", RenderMode::Html, SessionCell::default())).unwrap_err();
  assert!(matches!(err, HostError::NotFound(_)));
}

#[test]
fn island_props_round_trip_through_the_degraded_tera_context() {
  use snapfire_fsr_core::Value;
  use snapfire_fsr_payload::json_to_value;

  let host = app();
  let html = render(&host, "/dash/servers");

  let props_json = html
    .split_once("data-sf-props=\"sf-i0\">")
    .and_then(|(_, rest)| rest.split_once("</script>"))
    .map(|(json, _)| json)
    .unwrap();
  let parsed: serde_json::Value = serde_json::from_str(props_json).unwrap();
  let decoded = json_to_value(&parsed).unwrap();
  let Value::Map(map) = decoded else { panic!("props decode to a map") };
  let Value::TypedArray(series) = &map["series"] else {
    panic!("series came back as a real typed array, not a degraded view")
  };
  assert_eq!(series.to_f64s(), Some(vec![12.0, 15.5, 9.25]));
}

#[test]
fn a_down_backend_degrades_the_segment_never_the_page() {
  let host = app();
  let html = render(&host, "/dash/down");

  assert!(html.contains("class=\"brand\" href=\"/\">SnapFire FSR</a>"), "the layout survives the failure");
  assert!(html.contains("<title>down (2 servers) - SnapFire FSR</title>"), "metadata still computes");
  assert!(html.contains("<h2>Backend unavailable</h2>"), "the route's error partial renders: {html}");
  assert!(html.contains("the servers backend is unreachable"));
  assert!(!html.contains("<td>web-1</td>"), "no partial data leaks into the failed segment");
}

#[test]
fn the_index_lists_the_routes_and_the_dev_credentials() {
  let host = app();
  let html = render(&host, "/");

  for route in ["/dash/servers", "/slow/servers", "/dash/down", "/hydrate", "/login"] {
    assert!(html.contains(&format!("href=\"{route}\"")), "the index links {route}: {html}");
  }
  assert!(html.contains("alice"), "the dev credentials are on the page: {html}");
  assert!(html.contains("class=\"brand\" href=\"/\">SnapFire FSR</a>"), "the index sits in the layout");
}

#[test]
fn the_hydrate_page_places_one_island_per_timing() {
  let host = app();
  let html = render(&host, "/hydrate");
  for when in ["load", "visible", "idle"] {
    assert!(html.contains(&format!("data-sf-module=\"components/MountStamp.tsx#{when}\"")), "an island registered for {when}: {html}");
    assert!(html.contains(&format!("{{\"when\":\"{when}\"}}")), "its props name the timing: {html}");
  }
}
