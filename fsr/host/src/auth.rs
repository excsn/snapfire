//! What the `/auth/` routes and the action routes share: redirects, same-origin paths and the
//! parameters a callback carries.

use super::*;

pub(crate) fn see_other(location: &str) -> Response<Body> {
  match Response::builder()
    .status(StatusCode::SEE_OTHER)
    .header(header::LOCATION, location)
    .body(Body::default())
  {
    Ok(response) => response,
    Err(_) => text_response(StatusCode::BAD_REQUEST, format!("`{location}` is not a location")),
  }
}

/// A path on this origin: `/` first and not a scheme-relative `//host`.
pub(crate) fn same_origin_path(candidate: &str) -> Option<String> {
  let own = candidate.starts_with('/') && !candidate.starts_with("//") && !candidate.starts_with("/\\");
  own.then(|| candidate.to_owned())
}

/// The path and query of the request's `Referer` when it names a page of this origin, which is
/// where a form post lands again. `None` when the request has none or it names another origin.
/// A `Referer` is of this origin when it is a bare path or its authority is the one the request
/// was sent to: its `Host` or the configured `origin`.
pub fn referer_path(headers: &header::HeaderMap, origin: Option<&str>) -> Option<String> {
  let referer = headers.get(header::REFERER)?.to_str().ok()?;
  if referer.starts_with('/') {
    return same_origin_path(referer);
  }
  let rest = referer.split_once("://")?.1;
  let (authority, path) = match rest.find('/') {
    Some(at) => (&rest[..at], &rest[at..]),
    None => (rest, "/"),
  };
  crate::live::sent_to(authority, headers, origin).then(|| same_origin_path(path)).flatten()
}

/// The path of the page a write says it came from, its query cut off: `x-sf-from`, which the
/// client sends on an action call and an island step, else the `Referer` a form post carries.
/// `None` when the request names no page of this origin. The browser says it, so it is no more
/// to be trusted than any other header.
pub fn calling_page(headers: &header::HeaderMap, origin: Option<&str>) -> Option<String> {
  let from = match headers.get("x-sf-from").and_then(|v| v.to_str().ok()) {
    Some(from) => same_origin_path(from),
    None => referer_path(headers, origin),
  }?;
  Some(from.split(['?', '#']).next().unwrap_or(&from).to_owned())
}
