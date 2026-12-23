//! Actions, route handlers and template islands: the call paths a request and a Rust caller share and the form and multipart bodies they read.

use super::*;

pub(crate) fn kind_of(value: &Value) -> &'static str {
  match value {
    Value::Null => "null",
    Value::Bool(_) => "a boolean",
    Value::Int(_) | Value::UInt(_) | Value::F32(_) | Value::F64(_) => "a number",
    Value::Str(_) => "a string",
    Value::Seq(_) => "an array",
    Value::Map(_) => "an object",
    _ => "a value",
  }
}

/// What one step of an island in server mode produced: the state after the
/// handler, the island's markup rendered from it with handler markers, and
/// the actions the handler called, in order, for the caller to dispatch.
#[non_exhaustive]
pub struct IslandStep {
  pub state: ValueMap,
  /// The store keys the handler wrote, with their values.
  pub store: ValueMap,
  pub html: String,
  pub acts: Vec<(String, Value)>,
}

impl IslandStep {
  /// The JSON a step answers with: `{ state, store, html, revalidate }`,
  /// `store` the keys the handler wrote for the browser to set and
  /// `revalidate` true when an action ran, so the browser refreshes the
  /// page's data.
  pub fn json(&self) -> serde_json::Value {
    serde_json::json!({ "state": snapfire_fsr_payload::value_to_json(&Value::Map(self.state.clone())), "store": snapfire_fsr_payload::value_to_json(&Value::Map(self.store.clone())), "html": self.html, "revalidate": !self.acts.is_empty() })
  }
}

/// What a step posted, before either path has judged it: the props the island
/// was mounted with, the state it holds, the handler that fired and the event
/// the browser saw. A lowered component wants an index and a map; a template
/// island wants a name and whatever its handlers agreed on, so the judging is
/// each path's own.
#[non_exhaustive]
pub struct IslandBody {
  pub props: ValueMap,
  pub state: Value,
  pub handler: Value,
  pub event: Value,
}

/// Reads a step's body. `locale` joins the props the way it does for a page,
/// so a template or a component renders in the document's language.
pub fn island_body(body: &[u8], locale: &str) -> Result<IslandBody, (StatusCode, serde_json::Value)> {
  let input = match serde_json::from_slice::<serde_json::Value>(body)
    .map_err(|e| e.to_string())
    .and_then(|json| snapfire_fsr_payload::json_to_value(&json).map_err(|e| e.to_string()))
  {
    Ok(Value::Map(map)) => map,
    Ok(_) => {
      return Err((
        StatusCode::BAD_REQUEST,
        serde_json::json!({ "kind": "invalid", "message": "an island step is an object" }),
      ));
    }
    Err(e) => {
      return Err((
        StatusCode::BAD_REQUEST,
        serde_json::json!({ "kind": "invalid", "message": format!("invalid island step: {e}") }),
      ));
    }
  };
  let mut props = match input.get("props") {
    Some(Value::Map(map)) => map.clone(),
    None | Some(Value::Null) => ValueMap::default(),
    Some(_) => {
      return Err((
        StatusCode::BAD_REQUEST,
        serde_json::json!({ "kind": "invalid", "message": "props must be an object" }),
      ));
    }
  };
  if !locale.is_empty() {
    props.entry("locale".to_owned()).or_insert_with(|| Value::str(locale.to_owned()));
  }
  Ok(IslandBody {
    props,
    state: input.get("state").cloned().unwrap_or(Value::Null),
    handler: input.get("handler").cloned().unwrap_or(Value::Null),
    event: input.get("event").cloned().unwrap_or(Value::Null),
  })
}

/// One round trip of an island in server mode: the body is `{ props, state,
/// handler, event }`; `handler` is the index of the handler that fired or
/// null to render as is. Answers the state after the handler, the island's
/// markup rendered from it and the actions the handler called, which the
/// caller dispatches before answering; a failure is the status and JSON body
/// to answer with.
pub fn island_step(
  lowered: Option<&snapfire_fsr_ir::IrEvaluator>,
  module: &str,
  body: &[u8],
  locale: &str,
) -> Result<IslandStep, (StatusCode, serde_json::Value)> {
  let Some(evaluator) = lowered else {
    return Err((
      StatusCode::NOT_FOUND,
      serde_json::json!({ "kind": "not_found", "message": "no lowered component" }),
    ));
  };
  let components = evaluator.components();
  let Some(component) = components.get(module).cloned() else {
    return Err((
      StatusCode::NOT_FOUND,
      serde_json::json!({ "kind": "not_found", "message": format!("`{module}` is not a lowered component") }),
    ));
  };
  let posted = island_body(body, locale)?;
  let state = match posted.state {
    Value::Map(map) => map,
    Value::Null => ValueMap::default(),
    _ => {
      return Err((
        StatusCode::BAD_REQUEST,
        serde_json::json!({ "kind": "invalid", "message": "state must be an object" }),
      ));
    }
  };
  if let Some(unknown) = state.keys().find(|k| !k.contains('/') && !component.state.iter().any(|name| name == k.as_str())) {
    return Err((
      StatusCode::BAD_REQUEST,
      serde_json::json!({ "kind": "invalid", "message": format!("`{unknown}` is not state of `{module}`") }),
    ));
  }
  let handler = match &posted.handler {
    Value::Null => None,
    Value::Int(i) if *i >= 0 => Some(HandlerRef::own(*i as usize)),
    Value::F64(f) if *f >= 0.0 && f.fract() == 0.0 => Some(HandlerRef::own(*f as usize)),
    Value::Str(token) if HandlerRef::parse(token.as_str()).is_some() => HandlerRef::parse(token.as_str()),
    _ => {
      return Err((
        StatusCode::BAD_REQUEST,
        serde_json::json!({ "kind": "invalid", "message": "a lowered component's handler is an index or `<path>/<index>` for a component inside it" }),
      ));
    }
  };
  if let Some(own) = handler.as_ref().filter(|h| h.path.is_empty() && h.index >= component.handlers.len()) {
    return Err((
      StatusCode::NOT_FOUND,
      serde_json::json!({ "kind": "not_found", "message": format!("`{module}` has no handler {}", own.index) }),
    ));
  }
  match evaluator
    .interpreter()
    .island_step(module, &component, &posted.props, &state, handler, &posted.event, &components)
  {
    Ok(stepped) => {
      let nodes = Node::Seq(snapfire_fsr_ir::rendered_nodes(&stepped.rendered));
      if let Some(slot) = slot_in(&nodes) {
        let message = format!("`{module}` renders the slot `{slot}`, which a step has no child to fill");
        return Err((StatusCode::INTERNAL_SERVER_ERROR, serde_json::json!({ "kind": "internal", "message": message })));
      }
      let html = snapfire_fsr_payload::html_serialize(&nodes);
      Ok(IslandStep { state: stepped.state, store: stepped.store, html, acts: stepped.acts })
    }
    Err(fail) => Err((
      StatusCode::from_u16(fail.kind.http_status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
      serde_json::json!({ "kind": fail.kind.as_str(), "message": fail.message }),
    )),
  }
}

/// The first slot anywhere under `node`. The serializer writes nothing for
/// one, which in a step's answer would take the slot's content out of the
/// document.
pub(crate) fn slot_in(node: &Node) -> Option<&str> {
  match node {
    Node::Slot(name) => Some(&name.0),
    Node::Seq(items) | Node::Placed { nodes: items, .. } | Node::Client { children: items, .. } => items.iter().find_map(slot_in),
    Node::Pending { fallback, .. } => slot_in(fallback),
    Node::Text(_) | Node::Raw(_) | Node::Outlet(_) => None,
  }
}

/// Whether a form post asked for the action's value rather than its page back.
/// A browser navigating a form takes the redirect; a caller that named JSON in
/// `Accept`, which `upload` in the client does, is answered the value.
pub fn wants_json(headers: &http::HeaderMap) -> bool {
  headers
    .get(header::ACCEPT)
    .and_then(|v| v.to_str().ok())
    .is_some_and(|accept| accept.split(',').any(|part| part.trim().starts_with("application/json")))
}

/// `response` with `x-sf-redirect` naming where the action sent its caller,
/// which the client's action call navigates to.
pub(crate) fn redirecting(mut response: Response<Body>, to: Option<String>) -> Response<Body> {
  if let Some(value) = to.and_then(|to| http::HeaderValue::from_str(&to).ok()) {
    response.headers_mut().insert("x-sf-redirect", value);
  }
  response
}

/// The boundary a `multipart/form-data` content type names, or `None` when the
/// header is some other type.
pub fn multipart_boundary(headers: &http::HeaderMap) -> Option<String> {
  let raw = headers.get(header::CONTENT_TYPE)?.to_str().ok()?;
  multer::parse_boundary(raw).ok()
}

/// What one refused part says, so the caller answers the same way for a part
/// too large as for one whose type the deployment does not accept.
pub(crate) struct PartRefused {
  pub(crate) field: String,
  pub(crate) why: String,
}

/// Reads a buffered `multipart/form-data` body into the fields an action or a
/// handler receives: a part with no filename is text, one with a filename is an
/// `Upload`. The whole request is already in memory, bounded by
/// `server.max_body`, so this is bounded by it too; `max_upload` caps one part
/// below that.
pub(crate) async fn multipart_params(body: &[u8], boundary: &str, max_upload: usize) -> Result<Result<ValueMap, PartRefused>, String> {
  let owned = bytes::Bytes::copy_from_slice(body);
  let stream = futures_util::stream::once(async move { Ok::<_, std::io::Error>(owned) });
  let mut parts = multer::Multipart::new(stream, boundary.to_owned());
  let mut fields = ValueMap::default();

  while let Some(part) = parts.next_field().await.map_err(|e| e.to_string())? {
    let Some(name) = part.name().map(str::to_owned) else { continue };
    let filename = part.file_name().map(str::to_owned);
    let content_type = part.content_type().map(|m| m.to_string());
    let bytes = part.bytes().await.map_err(|e| e.to_string())?;

    match filename {
      None => {
        let text = String::from_utf8_lossy(&bytes).into_owned();
        gather(&mut fields, name, Value::str(text));
      }
      Some(filename) => {
        if max_upload > 0 && bytes.len() > max_upload {
          return Ok(Err(PartRefused {
            field: name,
            why: format!("{} bytes, over the host's server.max_upload of {max_upload}", bytes.len()),
          }));
        }
        let mut upload = ValueMap::default();
        upload.insert("filename".to_owned(), Value::str(filename));
        upload.insert("content_type".to_owned(), Value::str(content_type.unwrap_or_else(|| "application/octet-stream".to_owned())));
        upload.insert("size".to_owned(), Value::Int(bytes.len() as i128));
        upload.insert("bytes".to_owned(), Value::Bytes(bytes.to_vec()));
        gather(&mut fields, name, Value::Map(upload));
      }
    }
  }
  Ok(Ok(fields))
}

pub(crate) fn form_params(body: &[u8]) -> ValueMap {
  let mut fields = ValueMap::default();
  for (name, value) in form_urlencoded::parse(body) {
    gather(&mut fields, name.into_owned(), Value::str(value.into_owned()));
  }
  fields
}

/// Puts `value` under `name`, beside what is already there: a name posted more than once holds every value in order, which the action's declared type then reads.
fn gather(fields: &mut ValueMap, name: String, value: Value) {
  match fields.get_mut(&name) {
    None => {
      fields.insert(name, value);
    }
    Some(Value::Seq(held)) => held.extend([value]),
    Some(held) => {
      let first = std::mem::replace(held, Value::Null);
      *held = Value::seq(vec![first, value]);
    }
  }
}

/// The fields of a form a failed post gives back to the page it is sent back to: each text field as it was typed, a name posted more than once as every value. A file is not given back.
pub fn typed_back(fields: &ValueMap) -> ValueMap {
  fields
    .iter()
    .filter(|(_, value)| match value {
      Value::Str(_) => true,
      Value::Seq(items) => items.iter().all(|item| matches!(item, Value::Str(_))),
      _ => false,
    })
    .map(|(name, value)| (name.clone(), value.clone()))
    .collect()
}

/// Why a request body was not read: the status and the JSON to answer with.
pub type Unread = (StatusCode, serde_json::Value);

/// A form body's fields and its `_csrf` token, taken out of the fields. The body is multipart when `boundary` names one and urlencoded otherwise. A token that is not text reads as empty.
pub async fn form_input(body: &[u8], boundary: Option<&str>, max_upload: usize) -> Result<(ValueMap, String), Unread> {
  let mut fields = match boundary {
    Some(boundary) => match multipart_params(body, boundary, max_upload).await {
      Ok(Ok(fields)) => fields,
      Ok(Err(refused)) => return Err((StatusCode::PAYLOAD_TOO_LARGE, serde_json::json!({ "kind": "invalid", "message": format!("`{}` is {}", refused.field, refused.why) }))),
      Err(e) => return Err((StatusCode::BAD_REQUEST, serde_json::json!({ "kind": "invalid", "message": format!("invalid multipart body: {e}") }))),
    },
    None => form_params(body),
  };
  let token = match fields.shift_remove("_csrf") {
    Some(Value::Str(token)) => token.to_string(),
    _ => String::new(),
  };
  Ok((fields, token))
}

/// An action's JSON body, in the payload encoding the client posts.
pub(crate) fn action_input(body: &[u8]) -> Result<Value, Unread> {
  serde_json::from_slice::<serde_json::Value>(body)
    .map_err(|e| e.to_string())
    .and_then(|json| snapfire_fsr_payload::json_to_value(&json).map_err(|e| e.to_string()))
    .map_err(|e| (StatusCode::BAD_REQUEST, serde_json::json!({ "kind": "invalid", "message": format!("invalid action input: {e}") })))
}

/// A route handler's JSON body, read as plain JSON.
pub(crate) fn handler_input(body: &[u8]) -> Result<Value, Unread> {
  serde_json::from_slice::<serde_json::Value>(body)
    .map(|json| snapfire_fsr_core::json::to_value(&json))
    .map_err(|e| (StatusCode::BAD_REQUEST, serde_json::json!({ "kind": "invalid", "message": format!("invalid request body: {e}") })))
}

impl Host {
  /// The handler matching `method` and `path`, run with `input` as the
  /// request body. `path` may carry a locale prefix and a query string.
  /// `NotFound` when no handler matches.
  pub async fn call_handler(
    &self,
    method: &str,
    path: &str,
    session: SessionCell,
    input: Value,
  ) -> Result<Value, ActionError> {
    let t = self.tables();
    let (bare, raw_query) = path.split_once('?').unwrap_or((path, ""));
    let visit = t.locales.resolve(bare, None, None);
    self
      .answering(self.call_handler_in(
        &t,
        method,
        &visit.path,
        raw_query,
        Incoming::anonymous(session),
        &visit.locale,
        input,
        false,
      ))
      .await
  }

  /// `text` says the body was a form, whose values are all strings, so the
  /// input is read against the handler's declared type before it is checked.
  pub(crate) async fn call_handler_in(
    &self,
    t: &Tables,
    method: &str,
    path: &str,
    raw_query: &str,
    incoming: Incoming,
    locale: &Locale,
    mut input: Value,
    text: bool,
  ) -> Result<Value, ActionError> {
    let Some(found) = t.app.handlers.match_request(method, path) else {
      return Err(ActionError::new(
        snapfire_fsr_runtime::FailureKind::NotFound,
        format!("no handler for {} {path}", method.to_ascii_uppercase()),
      ));
    };
    if text {
      t.app.conform_text_input(&found.id, &mut input);
    }
    let ctx = self.ctx(t, incoming, found.params, parse_query(raw_query), path, locale.clone());
    t.app.handlers.dispatch(&found.id, ctx, input).await
  }

  /// `call_action_in` under the default locale.
  pub async fn call_action(&self, id: &str, session: SessionCell, input: Value) -> Result<Value, ActionError> {
    let locale = self.tables().locales.default_locale();
    self.call_action_in(id, session, locale, input).await
  }

  /// Runs an action with `locale` as its `ctx.locale`, which at the edge is
  /// the locale of the document that called it.
  pub async fn call_action_in(
    &self,
    id: &str,
    session: SessionCell,
    locale: Locale,
    input: Value,
  ) -> Result<Value, ActionError> {
    let t = self.tables();
    self
      .answering(self.dispatch_action(&t, id, Incoming::anonymous(session), "", locale, input))
      .await
  }

  /// The answer to a step that failed. An internal failure is logged with
  /// the module and its message, which outside development the answer leaves
  /// out. Any other kind describes the request and keeps its message.
  pub(crate) fn step_failed(&self, module: &str, status: StatusCode, json: &serde_json::Value) -> Response<Body> {
    if json["kind"] != "internal" {
      return json_response(status, json);
    }
    let message = json["message"].as_str().unwrap_or_default();
    tracing::error!(target: "fsr::island", module, error = message, "the island step failed");
    if self.changed.is_some() {
      return json_response(status, json);
    }
    json_response(status, &serde_json::json!({ "kind": "internal", "message": "the island step failed" }))
  }

  /// One round trip of an island a template renders. The handler the markup
  /// named answers with the state to render from next, then the module is
  /// rendered again through its own evaluator with that state beside the
  /// props. A step whose handler wrote the session asks the page to
  /// revalidate, since what the rest of it renders from has moved.
  pub(crate) async fn template_island(
    &self,
    t: &Tables,
    module: &str,
    body: &[u8],
    incoming: Incoming,
    visit: &Resolution,
  ) -> Response<Body> {
    let posted = match island_body(body, &visit.locale.tag) {
      Ok(posted) => posted,
      Err((status, json)) => return json_response(status, &json),
    };
    let name = match &posted.handler {
      Value::Null => None,
      Value::Str(name) => Some(name.to_string()),
      _ => {
        return json_response(
          StatusCode::BAD_REQUEST,
          &serde_json::json!({ "kind": "invalid", "message": "a template island's handler is a name" }),
        );
      }
    };
    let session = incoming.session.clone();
    let was_dirty = session.is_dirty();
    let mut state = posted.state.clone();
    if let Some(name) = name {
      if !t.app.islands.names(module).iter().any(|held| *held == name) {
        return json_response(
          StatusCode::NOT_FOUND,
          &serde_json::json!({ "kind": "not_found", "message": format!("`{module}` has no handler `{name}`") }),
        );
      }
      let ctx = self.ctx(t, incoming, Params::new(), Params::new(), &visit.path, visit.locale.clone());
      let event = IslandEvent::new(Value::Map(posted.props.clone()), state.clone(), posted.event.clone());
      match t.app.islands.dispatch(module, &name, ctx, event).await {
        Ok(next) => state = next,
        Err(e) => {
          let status = StatusCode::from_u16(e.kind.http_status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
          return self.step_failed(module, status, &serde_json::json!({ "kind": e.kind.as_str(), "message": e.message }));
        }
      }
    }
    let id: ModuleId = match module.parse() {
      Ok(id) => id,
      Err(e) => {
        return json_response(
          StatusCode::BAD_REQUEST,
          &serde_json::json!({ "kind": "invalid", "message": format!("island module id: {e}") }),
        );
      }
    };
    let data = snapfire_fsr_runtime::island_data(&posted.props, &state);
    let mut chunks = t.app.runtime.evaluators.select(&id).evaluate(&id, &data);
    let mut nodes = Vec::new();
    while let Some(chunk) = chunks.next().await {
      match chunk {
        Ok(Chunk::Node(node)) => nodes.push(node),
        Ok(Chunk::Slot(slot)) => {
          let message = format!("`{module}` emitted the slot `{}`, which an island has no child to fill", slot.0);
          return self.step_failed(module, StatusCode::INTERNAL_SERVER_ERROR, &serde_json::json!({ "kind": "internal", "message": message }));
        }
        Err(e) => {
          return self.step_failed(module, StatusCode::INTERNAL_SERVER_ERROR, &serde_json::json!({ "kind": "internal", "message": e.to_string() }));
        }
      }
    }
    let html = snapfire_fsr_payload::html_serialize(&Node::Seq(nodes));
    let revalidate = !was_dirty && session.is_dirty();
    json_response(
      StatusCode::OK,
      &serde_json::json!({ "state": snapfire_fsr_payload::value_to_json(&state), "html": html, "revalidate": revalidate }),
    )
  }

  pub(crate) async fn dispatch_action(
    &self,
    t: &Tables,
    id: &str,
    incoming: Incoming,
    path: &str,
    locale: Locale,
    input: Value,
  ) -> Result<Value, ActionError> {
    self.dispatch_action_to(t, id, incoming, path, locale, input).await.map(|(value, _)| value)
  }

  /// [`Host::dispatch_action`] with the path the action redirected to, through `ctx.redirect` or as the redirect response it returned; that path must be on this origin. Any other response is a route handler's to answer, not an action's.
  pub(crate) async fn dispatch_action_to(
    &self,
    t: &Tables,
    id: &str,
    incoming: Incoming,
    path: &str,
    locale: Locale,
    input: Value,
  ) -> Result<(Value, Option<String>), ActionError> {
    let ctx = self.ctx(t, incoming, Params::new(), Params::new(), path, locale);
    let redirect = ctx.redirect.clone();
    let value = t.app.actions.dispatch(id, ctx, input).await?;
    match snapfire_fsr_runtime::HttpResponse::from_value(&value) {
      None => Ok((value, redirect.get())),
      Some(Ok(response)) => match response.location() {
        Some(to) => {
          snapfire_fsr_runtime::RedirectHandle::check(to)?;
          Ok((Value::Null, Some(to.to_owned())))
        }
        None => Err(ActionError::new(snapfire_fsr_runtime::FailureKind::Internal, format!("action `{id}` answered a {} response; an action answers data or a redirect", response.status))),
      },
      Some(Err(message)) => Err(ActionError::new(snapfire_fsr_runtime::FailureKind::Internal, message)),
    }
  }
}

#[cfg(test)]
mod repeated {
  use super::*;

  fn read(body: &str, boundary: Option<&str>) -> ValueMap {
    futures::executor::block_on(form_input(body.as_bytes(), boundary, 0)).map(|(fields, _)| fields).unwrap_or_else(|(status, json)| panic!("{status}: {json}"))
  }

  /// REQUESTS 11.127.
  #[test]
  fn a_name_posted_more_than_once_is_read_as_every_value_in_order() {
    let urlencoded = read("_csrf=t&id=1&id=2&id=3&name=x", None);
    assert_eq!(urlencoded["id"], Value::seq(vec![Value::str("1"), Value::str("2"), Value::str("3")]));
    assert_eq!(urlencoded["name"], Value::str("x"), "a name posted once stays one value");
    let multipart = read("--b\r\ncontent-disposition: form-data; name=\"id\"\r\n\r\n1\r\n--b\r\ncontent-disposition: form-data; name=\"id\"\r\n\r\n2\r\n--b\r\ncontent-disposition: form-data; name=\"name\"\r\n\r\nx\r\n--b--\r\n", Some("b"));
    assert_eq!(multipart["id"], Value::seq(vec![Value::str("1"), Value::str("2")]));
    assert_eq!(multipart["name"], Value::str("x"));
  }
}

/// Coverage-guided fuzzing of the request-body readers. Under `cargo test` these run as randomised checks; under `cargo bolero test --package snapfire_fsr_host <name>` they run an engine with coverage feedback.
#[cfg(test)]
mod fuzz {
  use super::*;
  use bolero::check;

  const FORM_ALPHABET: &[u8] = b"%&=+_csrf09aAfF \xc3\xa9";
  const JSON_ALPHABET: &[u8] = b"{}[]\":,-.0129eEtrufalsn\\u$ ";
  const BOUNDARY: &str = "b";
  const MULTIPART_PIECES: &[&str] = &["--b", "--b--", "\r\n", "\r\n\r\n", "Content-Disposition: form-data", "; name=\"", "; filename=\"", "\"", "_csrf", "file", "Content-Type: ", "text/plain", "image/png", "x", "é", "--", ";", "="];

  fn drawn(picks: &[u8], alphabet: &[u8]) -> Vec<u8> {
    picks.iter().map(|pick| alphabet[*pick as usize % alphabet.len()]).collect()
  }

  fn form_input_now(body: &[u8], boundary: Option<&str>, max_upload: usize) -> Result<(ValueMap, String), Unread> {
    futures::executor::block_on(form_input(body, boundary, max_upload))
  }

  fn holds_no_token(read: &Result<(ValueMap, String), Unread>) {
    if let Ok((fields, _)) = read {
      assert!(!fields.contains_key("_csrf"), "the token stays among the fields: {fields:?}");
    }
  }

  /// Any bytes: the urlencoded reader answers.
  #[test]
  fn fuzz_any_bytes_are_read_as_a_form() {
    check!().with_type::<Vec<u8>>().for_each(|body| {
      let _ = form_params(body);
    });
  }

  /// Bytes drawn from a form's own alphabet: the token is taken out of the fields whatever else the body holds.
  #[test]
  fn fuzz_a_form_from_its_alphabet_gives_up_its_token() {
    check!().with_type::<Vec<u8>>().for_each(|picks| {
      holds_no_token(&form_input_now(&drawn(picks, FORM_ALPHABET), None, 0));
    });
  }

  /// Any content type: the boundary reader answers.
  #[test]
  fn fuzz_any_content_type_is_read_for_a_boundary() {
    check!().with_type::<String>().for_each(|content_type| {
      let mut headers = http::HeaderMap::new();
      if let Ok(value) = http::HeaderValue::from_str(content_type) {
        headers.insert(header::CONTENT_TYPE, value);
      }
      let _ = multipart_boundary(&headers);
    });
  }

  /// Any bytes as a multipart body: it is read or refused.
  #[test]
  fn fuzz_any_bytes_are_read_or_refused_as_multipart() {
    check!().with_type::<Vec<u8>>().for_each(|body| {
      holds_no_token(&form_input_now(body, Some(BOUNDARY), 0));
    });
  }

  /// A multipart body put together from the pieces of the format, with a part limit low enough to be reached: it is read or refused with 400 or 413. The token never stays among the fields.
  #[test]
  fn fuzz_multipart_from_its_pieces_is_read_or_refused() {
    check!().with_type::<Vec<u8>>().for_each(|picks| {
      let body: String = picks.iter().map(|pick| MULTIPART_PIECES[*pick as usize % MULTIPART_PIECES.len()]).collect();
      let read = form_input_now(body.as_bytes(), Some(BOUNDARY), 4);
      if let Err((status, _)) = &read {
        assert!(matches!(*status, StatusCode::BAD_REQUEST | StatusCode::PAYLOAD_TOO_LARGE), "{status}");
      }
      holds_no_token(&read);
    });
  }

  /// Any bytes: an action's input and a route handler's input are read or refused with 400.
  #[test]
  fn fuzz_any_bytes_are_read_or_refused_as_json_input() {
    check!().with_type::<Vec<u8>>().for_each(|body| {
      for read in [action_input(body), handler_input(body)] {
        if let Err((status, _)) = read {
          assert_eq!(status, StatusCode::BAD_REQUEST);
        }
      }
    });
  }

  /// Bytes drawn from JSON's own alphabet, where the payload encoding's tagged values live: both readers answer.
  #[test]
  fn fuzz_json_from_its_alphabet_is_read_or_refused() {
    check!().with_type::<Vec<u8>>().for_each(|picks| {
      let body = drawn(picks, JSON_ALPHABET);
      let _ = (action_input(&body), handler_input(&body));
    });
  }

  /// Any bytes and any locale: an island step's body is read or refused.
  #[test]
  fn fuzz_any_bytes_are_read_or_refused_as_an_island_step() {
    check!().with_type::<(Vec<u8>, String)>().for_each(|(body, locale)| {
      let _ = island_body(body, locale);
    });
  }

  /// Bytes drawn from JSON's alphabet inside an island step's object: read or refused.
  #[test]
  fn fuzz_an_island_step_from_its_alphabet_is_read_or_refused() {
    check!().with_type::<Vec<u8>>().for_each(|picks| {
      let mut body = b"{\"props\":".to_vec();
      body.extend(drawn(picks, JSON_ALPHABET));
      let _ = island_body(&body, "en");
    });
  }
}
