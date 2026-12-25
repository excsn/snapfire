use snapfire_fsr_runtime::{EntryId, HandlerMatcher, Matcher, PathMatcher, RouteConflict};

#[test]
fn a_conflicting_page_pattern_is_a_route_conflict() {
  let mut matcher = PathMatcher::new();
  matcher.insert("/products/{slug}", EntryId(0)).unwrap();
  let conflict: RouteConflict = matcher.insert("/products/{id}", EntryId(1)).unwrap_err();
  assert_eq!(conflict.pattern, "/products/{id}");
  assert!(!conflict.reason.is_empty());
  assert_eq!(conflict.to_string(), conflict.reason);
}

#[test]
fn a_conflicting_handler_pattern_is_a_route_conflict() {
  let mut matcher = HandlerMatcher::new();
  matcher.insert("get", "/api/{id}", "a").unwrap();
  matcher.insert("post", "/api/{other}", "b").unwrap();
  let conflict: RouteConflict = matcher.insert("GET", "/api/{other}", "c").unwrap_err();
  assert_eq!(conflict.pattern, "/api/{other}");
  assert_eq!(conflict.to_string(), conflict.reason);
}

/// DEFECTS 1.422.
#[test]
fn a_matched_param_is_decoded_as_a_querys_values_are() {
  let mut pages = PathMatcher::new();
  pages.insert("/product/{id}", EntryId(0)).unwrap();
  pages.insert("/docs/{*rest}", EntryId(1)).unwrap();
  assert_eq!(pages.match_path("/product/a%20b").unwrap().params.get("id").map(String::as_str), Some("a b"));
  assert_eq!(pages.match_path("/product/caf%C3%A9").unwrap().params.get("id").map(String::as_str), Some("café"));
  assert_eq!(pages.match_path("/docs/get%20started/first").unwrap().params.get("rest").map(String::as_str), Some("get started/first"));
  assert_eq!(pages.match_path("/product/%FF").unwrap().params.get("id").map(String::as_str), Some("%FF"), "what is not UTF-8 once decoded is kept as written");

  let mut handlers = HandlerMatcher::new();
  handlers.insert("get", "/api/{name}", "a").unwrap();
  assert_eq!(handlers.match_request("GET", "/api/a%2Fb").unwrap().params.get("name").map(String::as_str), Some("a/b"));
}

