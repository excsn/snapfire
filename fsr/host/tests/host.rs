//! The stock host over a small application written to a temporary directory:
//! a plan with one lowered loader and one lowered action, a contract, a
//! static root and an `fsr.common.toml`.

use std::path::PathBuf;
use std::sync::Arc;

use bytes::Bytes;
use http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use snapfire_fsr_core::{Value, ValueMap};
use snapfire_fsr_host::{Host, RenderMode};
use snapfire_fsr_runtime::SessionCell;
use snapfire_fsr_service::{MockTransport, Recording};
use snapfire_fsr_test_internal::body_of;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn write_plan(dir: &std::path::Path, text: &str) {
  write_manifest(dir, &snapfire_fsr_plan::Manifest::from_text(text).expect("a plan"));
}

fn read_plan(dir: &std::path::Path) -> snapfire_fsr_plan::Manifest {
  let text = std::fs::read_to_string(dir.join("generated/plan.sexp")).unwrap();
  snapfire_fsr_plan::Manifest::from_text(&text).expect("a plan")
}

fn write_manifest(dir: &std::path::Path, manifest: &snapfire_fsr_plan::Manifest) {
  std::fs::write(dir.join("generated/plan.sexp"), manifest.to_sexpr()).unwrap();
}

/// Statements as the plan file writes them, read as a body.
fn body(statements: &str) -> snapfire_fsr_ir::Body {
  snapfire_fsr_plan::Manifest::from_text(&format!("(plan 7)\n(middleware {statements})\n")).expect("a body").middleware.expect("the body")
}

/// An expression as the plan file writes it.
fn expr(text: &str) -> snapfire_fsr_ir::Expr {
  snapfire_fsr_plan::Manifest::from_text(&format!("(plan 7)\n(const x {text})\n")).expect("an expression").consts.remove("x").expect("the expression")
}

/// A `(component ...)` row as the plan file writes it.
fn component(form: &str) -> snapfire_fsr_plan::ComponentEntry {
  snapfire_fsr_plan::Manifest::from_text(&format!("(plan 7)\n{form}\n")).expect("a component").components.remove(0)
}

const PLAN: &str = r#"(plan 2)
(route /
  (node 0 shell#document (slot content (node 1 routes/index/page.tsx#default (source index)))))
(route |/hello/{name}|
  (node 0
    shell#document
    (slot content
      (node 1
        routes/hello/page.tsx#default
        (source hello)
        (cache-key routes/hello/page.tsx#default)))))
(route /where
  (node 0 shell#document (slot content (node 1 routes/where/page.tsx#default (source where)))))
(route /feed
  (node 0
    shell#document
    (slot content
      (node 1 routes/feed/layout.tsx#default (slot content (node 2 routes/feed/page.tsx#default))))))
(route |/feed/photo/{id}|
  (node 0
    shell#document
    (slot content
      (node 1
        routes/feed/layout.tsx#default
        (slot content (node 2 routes/feed/photo/page.tsx#default))))))
(route /deck
  (node 0
    shell#document
    (slot content
      (node 1
        routes/layout.tsx#default
        (slot content
          (node 2
            routes/deck/layout.tsx#default
            (slot content (node 3 routes/deck/page.tsx#default))))))))
(route |/deck/card/{id}|
  (node 0
    shell#document
    (slot content
      (node 1
        routes/layout.tsx#default
        (slot content
          (node 2
            routes/deck/layout.tsx#default
            (slot content (node 3 routes/deck/card/page.tsx#default))))))))
(route /missing
  (node 0 shell#document (slot content (node 1 routes/index/page.tsx#default (source missing)))))
(route /broken
  (node 0
    shell#document
    (slot content
      (node 1
        routes/console/layout.tsx#default
        (source broken.layout)
        (slot content (node 2 routes/index/page.tsx#default (source index)))))))
(route /console
  (node 0
    shell#document
    (slot content
      (node 1
        routes/console/layout.tsx#default
        (source console.layout)
        (slot content (node 2 routes/console/page.tsx#default (source console.page)))))))
(intercept |/feed/photo/{id}|
  (node 0
    shell#document
    (slot content
      (node 1
        routes/feed/layout.tsx#default
        (keep content drawer)
        (slot modal (node 2 routes/feed/photo/page.modal.tsx#default))))))
(intercept |/feed/photo/{id}|
  (node 0
    shell#document
    (slot content
      (node 1
        routes/feed/layout.tsx#default
        (keep content modal)
        (slot drawer (node 2 routes/feed/photo/page.drawer.tsx#default))))))
(intercept |/deck/card/{id}|
  (node 0
    shell#document
    (slot content
      (node 1
        routes/layout.tsx#default
        (keep side)
        (slot content
          (node 2
            routes/deck/layout.tsx#default
            (keep content)
            (slot peek (node 3 routes/deck/card/page.peek.tsx#default))))))))
(source index
  lowered
  (module routes/index/page.loader.ts)
  (body (ret (obj (items (call shop list))))))
(source hello
  lowered
  (module routes/hello/page.loader.ts)
  (body (ret (obj (greeting (concat "hi " (param name) " via " (query from)))))))
(source where lowered (module routes/where/page.loader.ts) (body (ret (obj (here (path))))))
(source console.layout
  lowered
  (module routes/console/layout.loader.ts)
  (body (ret (obj (density (?? (session density) "cosy"))))))
(source missing
  lowered
  (module routes/missing/page.loader.ts)
  (body (guard #t not_found "no such thing") (ret (obj))))
(source broken.layout
  lowered
  (module routes/broken/layout.loader.ts)
  (body (guard #t unavailable "the frame is down") (ret (obj))))
(source console.page
  lowered
  (module routes/console/page.loader.ts)
  (body (ret (obj (rows (call shop list))))))
(action index.where lowered (module routes/index/actions.ts) (body (ret (locale))))
(action index.bump
  lowered
  (module routes/index/actions.ts)
  (input Bump)
  (body (session-set count () (+ (?? (session count) 0) (. (input) by))) (ret (session count))))
(action index.stay
  lowered
  (module routes/index/actions.ts)
  (body (session-extend 7200) (ret (locale))))
(handler index.POST
  POST
  /bump
  lowered
  (module routes/index/route.ts)
  (input Bump)
  (body (ret (obj (by (. (input) by))))))
(handler robots.GET
  GET
  /robots.txt
  lowered
  (module routes/robots.txt/route.ts)
  (body
    (ret (response "User-agent: *\nAllow: /\n" (obj (headers (obj (content-type "text/plain"))))))))
(handler pixel.GET
  GET
  /pixel
  lowered
  (module routes/pixel/route.ts)
  (body
    (ret
      (response
        (uint8-array (arr (: 71) (: 73) (: 70)))
        (obj (headers (obj (content-type "image/gif"))))))))
(handler made.POST
  POST
  /made
  lowered
  (module routes/made/route.ts)
  (body (ret (response-json (obj (id 7.0)) (obj (status 201))))))
(handler counts.GET
  GET
  /counts
  lowered
  (module routes/counts/route.ts)
  (body (ret (obj (none 0.0) (half 0.5) (big 9007199254740993) ($ "x") (gone undefined)))))
(handler echo.POST POST /echo lowered (module routes/echo/route.ts) (body (ret (input))))
(handler away.GET
  GET
  /away
  lowered
  (module routes/away/route.ts)
  (body (ret (response-redirect "https://auth.example/authorize"))))
(handler done.POST
  POST
  /done
  lowered
  (module routes/done/route.ts)
  (body (ret (redirect-to "/thanks"))))
(handler later.POST
  POST
  /later
  lowered
  (module routes/later/route.ts)
  (body (do (after (fn () (block (ret (call shop list)))))) (ret (obj (ok #t)))))
"#;

const CONTRACT: &str = r#"{
  "types": { "Bump": { "record": { "fields": [ { "name": "by", "type": "i64" } ] } } },
  "services": { "shop": { "methods": { "list": { "params": [], "returns": { "list": "str" } } } } }
}"#;

/// Writes the compiled catalogs a build leaves under `dir`: each locale's messages by dotted key, parsed from ICU MessageFormat.
fn compiled_catalogs(dir: &std::path::Path, locales: &[(&str, &[(&str, &str)])]) {
  compiled_catalogs_carrying(dir, locales, None);
}

/// `compiled_catalogs` with the keys the build found the browser's code to name, which is all a document carries. `None` is every key.
fn compiled_catalogs_carrying(dir: &std::path::Path, locales: &[(&str, &[(&str, &str)])], browser: Option<&[&str]>) {
  let whole: serde_json::Map<String, serde_json::Value> = locales
    .iter()
    .map(|(tag, messages)| ((*tag).to_owned(), serde_json::Value::Object(messages.iter().map(|(key, source)| ((*key).to_owned(), snapfire_fsr_core::message::Message::parse(source).unwrap().to_wire())).collect())))
    .collect();
  let file = dir.join(snapfire_fsr_host::locale::MESSAGES_FILE);
  std::fs::create_dir_all(file.parent().unwrap()).unwrap();
  std::fs::write(file, serde_json::to_string(&serde_json::json!({ "browser": browser, "locales": whole })).unwrap()).unwrap();
}

fn app_dir() -> PathBuf {
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-host-test-{}-{}", std::process::id(), rand_suffix()));
  std::fs::create_dir_all(dir.join("generated/contracts")).unwrap();
  std::fs::create_dir_all(dir.join("public")).unwrap();
  write_plan(&dir, PLAN);
  std::fs::write(dir.join("generated/contracts/shop.json"), CONTRACT).unwrap();
  std::fs::write(dir.join("public/app.js"), "console.log('hello')").unwrap();
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{}}"#).unwrap();
  std::fs::write(
    dir.join("fsr.common.toml"),
    r#"
[app]
dir = "."

[server]
listen = "127.0.0.1:0"

[document]
title = "Test <app>"
entry = "/static/app.js"

[session]
key = "test-key"
ttl = "10m"

[[static]]
route = "/static"
dir = "public"
"#,
  )
  .unwrap();
  dir
}

fn rand_suffix() -> u128 {
  static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
  let nanos = std::time::SystemTime::now()
    .duration_since(std::time::UNIX_EPOCH)
    .unwrap()
    .as_nanos();
  nanos * 1000 + u128::from(NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 1000)
}

fn host() -> (Arc<Host>, Arc<Recording>) {
  let transport =
    Arc::new(Recording::over(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a"), Value::str("b")]))));
  let host = Host::from(app_dir().join("fsr.common.toml"))
    .unwrap()
    .services_over(transport.clone())
    .build()
    .unwrap();
  (Arc::new(host), transport)
}

#[tokio::test]
async fn a_route_renders_through_the_stock_shell_with_the_configured_head() {
  let (host, _) = host();
  let html = host
    .render_to_string("/", RenderMode::Html, SessionCell::default())
    .await
    .unwrap();
  assert!(html.contains("<!doctype html>"), "{html}");
  assert!(
    html.contains("<title>Test &lt;app&gt;</title>"),
    "the title is escaped: {html}"
  );
  assert!(
    html.contains("<script type=\"importmap\">{\"imports\":{") && html.contains("\"@snapfire/fsr/client/intl\":\"/static/js/fsr/intl"),
    "{html}"
  );
  assert!(
    html.contains("<script type=\"module\" src=\"/static/app.js\"></script>"),
    "{html}"
  );
  assert!(
    html.contains("data-sf-module=\"routes/index/page.tsx#default\""),
    "{html}"
  );
  assert!(html.contains("\"a\""), "the lowered loader ran: {html}");
  assert_eq!(host.report().app.sources.len(), 7);
  assert!(host.report().to_string().contains("lowered"), "{}", host.report());
  assert!(host.report().to_string().contains("/static"), "{}", host.report());
}

#[tokio::test]
async fn params_and_query_reach_a_lowered_loader() {
  let (host, _) = host();
  let payload = host
    .render_to_string("/hello/norm?from=test", RenderMode::Payload, SessionCell::default())
    .await
    .unwrap();
  assert!(payload.contains("hi norm via test"), "{payload}");
}

#[tokio::test]
async fn a_payload_names_the_version_of_the_document_it_belongs_to() {
  let (host, _) = host();
  let html = host.render_to_string("/hello/norm", RenderMode::Html, SessionCell::default()).await.unwrap();
  let payload = host.render_to_string("/hello/norm", RenderMode::Payload, SessionCell::default()).await.unwrap();
  let meta = html.split("<meta name=\"sf-version\" content=\"").nth(1).and_then(|rest| rest.split('"').next()).unwrap_or_else(|| panic!("no version in {html}"));
  assert_eq!(meta.len(), 16, "{meta}");
  let v: serde_json::Value = serde_json::from_str(payload.lines().next().unwrap().strip_prefix("V ").unwrap()).unwrap();
  assert_eq!(v["ver"], meta, "{payload}");
}

#[tokio::test]
async fn a_body_over_the_limit_is_refused_before_anything_reads_it() {
  let (host, _) = host();
  let response = host
    .handle(
      Request::post("/_sf/action/index.bump")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Bytes::from(vec![b' '; (1 << 20) + 1]))
        .unwrap(),
    )
    .await;
  assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
  assert!(
    response.headers().get(header::SET_COOKIE).is_none(),
    "no session was opened for it"
  );
  let body = response.into_body().collect().await.unwrap().to_bytes();
  assert!(
    std::str::from_utf8(&body).unwrap().contains("server.max_body"),
    "{body:?}"
  );
}

#[tokio::test]
async fn a_page_loaders_failure_sets_the_documents_status_and_a_layouts_does_not() {
  let (host, _) = host();
  let response = host.handle(Request::get("/missing").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::NOT_FOUND);
  let body = response.into_body().collect().await.unwrap().to_bytes();
  let html = std::str::from_utf8(&body).unwrap();
  assert!(html.contains("<!doctype html>") && html.contains("no such thing"), "the document renders around the error segment: {html}");

  let response = host.handle(Request::get("/missing?__payload").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::NOT_FOUND, "a navigation answers the same status");
  assert!(response.headers().get(header::CONTENT_TYPE).unwrap().to_str().unwrap().contains("x-sf-payload"), "and still carries the payload");

  let response = host.handle(Request::get("/broken").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::OK, "a layout failing degrades its segment and leaves the status alone");
  let body = response.into_body().collect().await.unwrap().to_bytes();
  assert!(std::str::from_utf8(&body).unwrap().contains("the frame is down"));
}

#[tokio::test]
async fn the_client_serves_the_dialects_template_entry() {
  let (host, _) = host();
  let response = host
    .handle(Request::get("/static/js/fsr/template.js").body(Bytes::new()).unwrap())
    .await;
  assert_eq!(response.status(), StatusCode::OK);
  let body = response.into_body().collect().await.unwrap().to_bytes();
  let text = std::str::from_utf8(&body).unwrap();
  // Either spelling: the minified build names its sibling `./jsx-runtime.min.js`.
  let from_fsr = text.contains("from \"./jsx-runtime.js\"") || text.contains("from\"./jsx-runtime.min.js\"");
  assert!(from_fsr && text.contains("Island") && text.contains("Link"), "the dialect loads FSR's own runtime and no framework: {text}");
  assert!(!text.contains("react"), "{text}");
  assert!(snapfire_fsr_host::client::TYPES.iter().any(|(name, _)| *name == "template.d.ts"));
}

#[tokio::test]
async fn the_import_map_names_the_client_modules_the_bundle_imports() {
  let page = |externals: Option<&'static str>| async move {
    let dir = app_dir();
    if let Some(externals) = externals {
      std::fs::create_dir_all(dir.join("dist")).unwrap();
      std::fs::write(dir.join("dist/.snapfire-build.json"), format!(r#"{{"version":2,"publicPath":"/static/js/app/","entries":[],"externals":{externals},"outputs":[]}}"#)).unwrap();
    }
    let host = Arc::new(Host::from(dir.join("fsr.common.toml")).unwrap().services_over(Arc::new(MockTransport::new())).build().unwrap());
    let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
    let response = host.handle(Request::get("/static/js/fsr/desktop.js").body(Bytes::new()).unwrap()).await;
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (html, status, String::from_utf8_lossy(&body).into_owned())
  };
  let desktop = "\"@snapfire/fsr/desktop\":\"/static/js/fsr/desktop";
  let intl = "\"@snapfire/fsr/client/intl\"";
  let (html, status, body) = page(Some(r#"["@snapfire/fsr/client","@snapfire/fsr/desktop","react"]"#)).await;
  assert!(html.contains(desktop) && html.contains("\"@snapfire/fsr/client\":"), "{html}");
  assert!(!html.contains(intl), "a module the bundle does not import is not named: {html}");
  assert_eq!(status, StatusCode::OK);
  assert!(body.contains("openFile"), "{body}");
  let (html, status, _) = page(Some(r#"["@snapfire/fsr/client"]"#)).await;
  assert!(!html.contains("fsr/desktop") && !html.contains(intl), "{html}");
  assert_eq!(status, StatusCode::OK, "the file is served; only the map leaves it out");
  let (html, _, _) = page(None).await;
  assert!(html.contains(desktop) && html.contains(intl), "without the bundle's facts every client module is named: {html}");
}

#[tokio::test]
async fn an_action_is_refused_a_body_a_cross_site_page_can_send_without_preflight() {
  let (host, _) = host();
  let call = |content_type: Option<&'static str>, origin: Option<&'static str>| {
    let mut req = Request::post("/_sf/action/index.bump").header(header::HOST, "app.example");
    if let Some(ct) = content_type {
      req = req.header(header::CONTENT_TYPE, ct);
    }
    if let Some(o) = origin {
      req = req.header(header::ORIGIN, o);
    }
    req.body(Bytes::from(r#"{"by": 1}"#)).unwrap()
  };
  assert_eq!(host.handle(call(Some("text/plain"), None)).await.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE, "a text/plain body is what a page on another origin sends without a preflight");
  assert_eq!(host.handle(call(None, None)).await.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
  assert_eq!(host.handle(call(Some("application/json"), Some("https://evil.example"))).await.status(), StatusCode::FORBIDDEN);
  assert_eq!(host.handle(call(Some("application/json"), Some("https://sub.app.example"))).await.status(), StatusCode::FORBIDDEN, "a sibling subdomain is another origin");
  assert_eq!(host.handle(call(Some("application/json; charset=utf-8"), Some("https://app.example"))).await.status(), StatusCode::OK);
  assert_eq!(host.handle(call(Some("application/json"), None)).await.status(), StatusCode::OK, "a client that sends no Origin is not a browser");
}

#[tokio::test]
async fn the_edge_serves_static_files_actions_and_pages_with_a_session_cookie() {
  let (host, _) = host();

  let response = host
    .handle(Request::get("/static/app.js").body(Bytes::new()).unwrap())
    .await;
  assert_eq!(response.status(), StatusCode::OK);
  let body = response.into_body().collect().await.unwrap().to_bytes();
  assert_eq!(&body[..], b"console.log('hello')");

  let response = host
    .handle(Request::get("/static/missing.js").body(Bytes::new()).unwrap())
    .await;
  assert_eq!(response.status(), StatusCode::NOT_FOUND);

  let response = host
    .handle(
      Request::post("/_sf/action/index.bump")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Bytes::from(r#"{"by": 2}"#))
        .unwrap(),
    )
    .await;
  assert_eq!(response.status(), StatusCode::OK);
  let cookie = response
    .headers()
    .get(header::SET_COOKIE)
    .expect("a fresh session sets its cookie")
    .to_str()
    .unwrap()
    .to_owned();
  let body = response.into_body().collect().await.unwrap().to_bytes();
  assert_eq!(&body[..], b"2");

  let cookie_value = cookie.split(';').next().unwrap().to_owned();
  let response = host
    .handle(
      Request::post("/_sf/action/index.bump")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, &cookie_value)
        .body(Bytes::from(r#"{"by": 3}"#))
        .unwrap(),
    )
    .await;
  let body = response.into_body().collect().await.unwrap().to_bytes();
  assert_eq!(&body[..], b"5", "the session carried across requests");

  let response = host
    .handle(
      Request::post("/_sf/action/index.bump")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Bytes::from(r#"{"by": "two"}"#))
        .unwrap(),
    )
    .await;
  assert_eq!(
    response.status(),
    StatusCode::BAD_REQUEST,
    "the input is checked against the contract"
  );

  let response = host
    .handle(Request::get("/hello/x?from=y&__payload").body(Bytes::new()).unwrap())
    .await;
  assert_eq!(
    response.headers().get(header::CONTENT_TYPE).unwrap(),
    "application/x-sf-payload+json; charset=utf-8"
  );

  let response = host.handle(Request::get("/nope").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn hyper_serves_the_same_edge() {
  let (host, _) = host();
  let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
  let addr = listener.local_addr().unwrap();
  tokio::spawn(host.clone().serve_listener(listener));

  let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
  stream
    .write_all(b"GET /hello/hyper?from=tcp HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
    .await
    .unwrap();
  let mut response = String::new();
  stream.read_to_string(&mut response).await.unwrap();
  assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
  assert!(response.contains("text/html"), "{response}");
  assert!(response.contains("hi hyper via tcp"), "{response}");
}

/// A host serving on port zero until `fire` is sent. The handle finishes once it has drained.
async fn served_until(host: Arc<Host>) -> (std::net::SocketAddr, tokio::sync::oneshot::Sender<()>, tokio::task::JoinHandle<std::io::Result<()>>) {
  let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
  let addr = listener.local_addr().unwrap();
  let (fire, fired) = tokio::sync::oneshot::channel::<()>();
  let server = tokio::spawn(host.serve_until(listener, async {
    let _ = fired.await;
  }));
  (addr, fire, server)
}

#[tokio::test]
async fn a_shutdown_stops_accepting_and_finishes_the_request_in_flight() {
  let (host, _) = host();
  let (addr, fire, server) = served_until(host).await;
  let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
  stream.write_all(b"GET /hello/hyper HTTP/1.1\r\nHost: localhost\r\nContent-Length: 2\r\n\r\na").await.unwrap();
  tokio::time::sleep(std::time::Duration::from_millis(100)).await;
  fire.send(()).unwrap();
  tokio::time::sleep(std::time::Duration::from_millis(100)).await;
  assert!(tokio::net::TcpStream::connect(addr).await.is_err(), "the listener is closed");
  assert!(!server.is_finished(), "a request is still in flight");

  stream.write_all(b"b").await.unwrap();
  let mut response = String::new();
  tokio::time::timeout(std::time::Duration::from_secs(5), stream.read_to_string(&mut response))
    .await
    .expect("the connection closes once its answer is written")
    .unwrap();
  assert!(response.starts_with("HTTP/1.1 200 OK") && response.contains("hi hyper"), "{response}");
  tokio::time::timeout(std::time::Duration::from_secs(5), server).await.expect("drained").unwrap().unwrap();
}

#[tokio::test]
async fn an_idle_connection_does_not_hold_a_shutdown_and_a_stuck_one_is_cut_at_the_grace() {
  let (host, _) = host();
  let (addr, fire, server) = served_until(host).await;
  let mut idle = tokio::net::TcpStream::connect(addr).await.unwrap();
  idle.write_all(b"GET /hello/hyper HTTP/1.1\r\nHost: localhost\r\n\r\n").await.unwrap();
  let mut head = [0u8; 15];
  idle.read_exact(&mut head).await.unwrap();
  assert_eq!(&head, b"HTTP/1.1 200 OK");
  fire.send(()).unwrap();
  tokio::time::timeout(std::time::Duration::from_secs(2), server).await.expect("a keep-alive connection between requests closes at once").unwrap().unwrap();

  let dir = app_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), toml.replacen("[server]\n", "[server]\nshutdown_grace = 1\n", 1)).unwrap();
  let host = Arc::new(Host::from(dir.join("fsr.common.toml")).unwrap().services_over(Arc::new(MockTransport::new())).build().unwrap());
  let (addr, fire, server) = served_until(host).await;
  let mut stuck = tokio::net::TcpStream::connect(addr).await.unwrap();
  stuck.write_all(b"GET /hello/hyper HTTP/1.1\r\nHost: localhost\r\nContent-Length: 2\r\n\r\na").await.unwrap();
  tokio::time::sleep(std::time::Duration::from_millis(100)).await;
  let at = std::time::Instant::now();
  fire.send(()).unwrap();
  tokio::time::timeout(std::time::Duration::from_secs(5), server).await.expect("the grace bounds the wait").unwrap().unwrap();
  assert!(at.elapsed() >= std::time::Duration::from_millis(900), "{:?}", at.elapsed());
}

/// `app_dir` with `lines` added under `[server]`.
fn server_with(lines: &str) -> PathBuf {
  let dir = app_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), toml.replacen("[server]\n", &format!("[server]\n{lines}\n"), 1)).unwrap();
  dir
}

#[tokio::test]
async fn health_and_ready_answer_ok_before_anything_else_and_an_empty_path_turns_one_off() {
  let (host, _) = host();
  for path in ["/health", "/ready"] {
    let response = host.handle(Request::get(path).body(Bytes::new()).unwrap()).await;
    assert_eq!(response.status(), StatusCode::OK, "{path}");
    assert_eq!(response.headers().get(header::CACHE_CONTROL).unwrap(), "no-store");
    assert!(response.headers().get(header::SET_COOKIE).is_none(), "a probe opens no session");
    assert_eq!(body_of(response).await, "ok");
    let head = host.handle(Request::head(path).body(Bytes::new()).unwrap()).await;
    assert_eq!(head.status(), StatusCode::OK, "{path}");
  }

  let dir = server_with("health = \"/livez\"\nready = \"\"");
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().services_over(Arc::new(MockTransport::new())).build().unwrap();
  assert_eq!(host.handle(Request::get("/livez").body(Bytes::new()).unwrap()).await.status(), StatusCode::OK);
  assert_eq!(host.handle(Request::get("/ready").body(Bytes::new()).unwrap()).await.status(), StatusCode::NOT_FOUND);
}

#[test]
fn a_probe_path_an_app_route_also_takes_is_refused_at_boot() {
  let dir = server_with("health = \"/where\"");
  let Err(e) = Host::from(dir.join("fsr.common.toml")).unwrap().services_over(Arc::new(MockTransport::new())).build() else { panic!("the host booted") };
  assert!(e.to_string().contains("route /where is also `server.health`"), "{e}");
}

#[tokio::test]
async fn ready_answers_503_once_a_shutdown_has_begun() {
  let (host, _) = host();
  let (addr, fire, server) = served_until(host).await;
  let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
  stream.write_all(b"GET /ready HTTP/1.1\r\nHost: localhost\r\nContent-Length: 2\r\n\r\na").await.unwrap();
  tokio::time::sleep(std::time::Duration::from_millis(100)).await;
  fire.send(()).unwrap();
  tokio::time::sleep(std::time::Duration::from_millis(100)).await;
  stream.write_all(b"b").await.unwrap();
  let mut response = String::new();
  tokio::time::timeout(std::time::Duration::from_secs(5), stream.read_to_string(&mut response)).await.unwrap().unwrap();
  assert!(response.starts_with("HTTP/1.1 503"), "{response}");
  tokio::time::timeout(std::time::Duration::from_secs(5), server).await.unwrap().unwrap().unwrap();
}

#[tokio::test]
async fn an_event_stream_ends_when_the_drain_begins_so_shutdown_does_not_wait_out_the_grace() {
  let (host, _) = host();
  let (addr, fire, server) = served_until(host).await;
  let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
  stream.write_all(b"GET /_sf/live?topics=board HTTP/1.1\r\nHost: localhost\r\n\r\n").await.unwrap();
  let mut opened = [0u8; 256];
  let read = tokio::time::timeout(std::time::Duration::from_secs(5), stream.read(&mut opened)).await.unwrap().unwrap();
  assert!(String::from_utf8_lossy(&opened[..read]).contains(": open"), "the stream is open before the shutdown");
  fire.send(()).unwrap();
  let mut rest = Vec::new();
  tokio::time::timeout(std::time::Duration::from_secs(5), stream.read_to_end(&mut rest)).await.expect("the stream ends with the drain").unwrap();
  tokio::time::timeout(std::time::Duration::from_secs(5), server).await.expect("the server stops inside the grace").unwrap().unwrap();
}

#[tokio::test]
async fn a_host_whose_listener_is_someone_elses_answers_503_on_ready_once_it_begins_to_drain() {
  let (host, _) = host();
  let ready = || Request::get("/ready").body(Bytes::new()).unwrap();
  assert_eq!(host.handle(ready()).await.status(), StatusCode::OK);
  assert!(!host.draining());
  host.begin_drain();
  assert!(host.draining());
  let response = host.handle(ready()).await;
  assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
  assert_eq!(response.headers().get(header::CACHE_CONTROL).unwrap(), "no-store");
  assert_eq!(body_of(response).await, "shutting down");
  assert_eq!(host.handle(Request::get("/health").body(Bytes::new()).unwrap()).await.status(), StatusCode::OK, "liveness holds through a drain");
}

#[tokio::test]
async fn an_http_1_0_keep_alive_request_gets_a_streamed_document_that_ends_with_the_connection() {
  let (host, _) = host();
  let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
  let addr = listener.local_addr().unwrap();
  tokio::spawn(host.clone().serve_listener(listener));

  let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
  stream
    .write_all(b"GET /hello/hyper HTTP/1.0\r\nHost: localhost\r\nConnection: keep-alive\r\n\r\n")
    .await
    .unwrap();
  let mut response = String::new();
  tokio::time::timeout(std::time::Duration::from_secs(5), stream.read_to_string(&mut response))
    .await
    .expect("the server closes the connection after the body")
    .unwrap();
  let head = response.split("\r\n\r\n").next().unwrap().to_ascii_lowercase();
  assert!(head.starts_with("http/1.0 200 ok"), "{head}");
  assert!(!head.contains("keep-alive") && !head.contains("content-length"), "{head}");
  assert!(response.contains("hi hyper"), "{response}");
}

/// One request over a prior-knowledge HTTP/2 connection, since the listener
/// carries no TLS and so no ALPN.
async fn over_h2(
  addr: std::net::SocketAddr,
  path: &str,
) -> Result<(http::Version, String), Box<dyn std::error::Error + Send + Sync>> {
  let io = hyper_util::rt::TokioIo::new(tokio::net::TcpStream::connect(addr).await?);
  let (mut sender, conn) = hyper::client::conn::http2::handshake(hyper_util::rt::TokioExecutor::new(), io).await?;
  tokio::spawn(conn);
  let request = Request::get(path)
    .header(header::HOST, "localhost")
    .body(http_body_util::Empty::<Bytes>::new())?;
  let response = sender.send_request(request).await?;
  let version = response.version();
  let body = response.into_body().collect().await?.to_bytes();
  Ok((version, String::from_utf8_lossy(&body).into_owned()))
}

#[tokio::test]
async fn http2_is_off_until_the_configuration_asks_for_it() {
  let (host, _) = host();
  assert!(!host.report().http2, "the default is http/1.1 alone");
  assert!(!host.report().to_string().contains("h2c"), "{}", host.report());

  let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
  let addr = listener.local_addr().unwrap();
  tokio::spawn(host.clone().serve_listener(listener));

  let attempt = tokio::time::timeout(std::time::Duration::from_secs(5), over_h2(addr, "/hello/h2?from=two")).await;
  assert!(
    matches!(attempt, Ok(Err(_))),
    "an http/1.1 listener refuses the preface rather than answering it"
  );
}

#[tokio::test]
async fn http2_serves_a_prior_knowledge_client_beside_http1() {
  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
  let host = Arc::new(
    Host::from(app_dir().join("fsr.common.toml"))
      .unwrap()
      .services_over(transport)
      .http2(true)
      .build()
      .unwrap(),
  );
  assert!(host.report().http2);
  assert!(
    host.report().to_string().contains("h2c beside http/1.1"),
    "{}",
    host.report()
  );

  let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
  let addr = listener.local_addr().unwrap();
  tokio::spawn(host.clone().serve_listener(listener));

  let (version, body) = tokio::time::timeout(std::time::Duration::from_secs(5), over_h2(addr, "/hello/h2?from=two"))
    .await
    .unwrap()
    .unwrap();
  assert_eq!(version, http::Version::HTTP_2);
  assert!(body.contains("hi h2 via two"), "{body}");

  let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
  stream
    .write_all(b"GET /hello/one?from=tcp HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
    .await
    .unwrap();
  let mut response = String::new();
  stream.read_to_string(&mut response).await.unwrap();
  assert!(
    response.starts_with("HTTP/1.1 200 OK"),
    "the same listener still answers http/1.1: {response}"
  );
  assert!(response.contains("hi one via tcp"), "{response}");
}

#[tokio::test]
async fn the_tower_service_answers_like_the_edge() {
  use tower::ServiceExt;

  let (host, _) = host();
  let response = host
    .service()
    .oneshot(
      Request::get("/hello/tower?from=svc")
        .body(http_body_util::Full::new(Bytes::new()))
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::OK);
  let body = response.into_body().collect().await.unwrap().to_bytes();
  assert!(String::from_utf8_lossy(&body).contains("hi tower via svc"));
}

#[tokio::test]
async fn call_action_runs_the_lowered_body_against_a_given_session() {
  let (host, _) = host();
  let session = SessionCell::default();
  let mut input = ValueMap::default();
  input.insert("by".to_owned(), Value::int(4i64));
  let out = host
    .call_action("index.bump", session.clone(), Value::Map(input))
    .await
    .unwrap();
  assert_eq!(out, Value::int(4i64));
  assert_eq!(session.get("count"), Some(Value::int(4i64)));
}

#[test]
fn a_missing_session_key_refuses_a_host_outside_development_and_a_development_host_makes_one() {
  for dev in [false, true] {
    let dir = app_dir();
    let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
    let toml = toml.replacen("key = \"test-key\"\n", "", 1).replace("[server]\n", &format!("[server]\ndev = {dev}\n"));
    std::fs::write(dir.join("fsr.common.toml"), toml).unwrap();
    let builder = Host::from(dir.join("fsr.common.toml")).expect("the configuration loads without a key");
    assert_eq!(builder.config().session.key, None);
    match (dev, builder.build()) {
      (false, Err(e)) => assert!(e.to_string().contains("session.key") && e.to_string().contains("C5_SESSION__KEY"), "{e}"),
      (false, Ok(_)) => panic!("a host outside development started without a key"),
      (true, built) => assert!(built.is_ok(), "a development host signs with a key it makes"),
    }
  }
}

#[test]
fn an_unknown_key_refuses_to_start() {
  let dir = app_dir();
  std::fs::write(
    dir.join("fsr.common.toml"),
    "[session]\nkey = \"k\"\n[server]\nlisten = \"x\"\nport = 1\n",
  )
  .unwrap();
  let err = Host::from(dir.join("fsr.common.toml")).unwrap_err();
  assert!(err.to_string().contains("port"), "an unknown key names itself: {err}");

  std::fs::write(dir.join("fsr.common.toml"), "[session]\nkey = \"k\"\n[nonsense]\nx = 1\n").unwrap();
  let err = Host::from(dir.join("fsr.common.toml")).unwrap_err();
  assert!(
    !err.to_string().contains("nonsense") && err.to_string().contains("plan"),
    "a section the host does not own is not an error; the boot goes on to the plan: {err}"
  );
}

#[test]
fn a_declared_route_nothing_registers_is_named_by_the_report() {
  let dir = app_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), format!("{toml}\n[[route]]\npattern = \"/about\"\n")).unwrap();
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().build().unwrap();
  assert_eq!(host.report().unanswered_routes, vec!["/about".to_owned()]);
  assert!(host.report().to_string().contains("/about                 declared by [[route]], registered by nothing here"), "{}", host.report());
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().route("/about", snapfire_fsr::Plan::of("shell#document")).build().unwrap();
  assert!(host.report().unanswered_routes.is_empty());
  assert!(host.report().app.routes.iter().any(|(pattern, _)| pattern == "/about"), "{:?}", host.report().app.routes);
}

#[tokio::test]
async fn axum_nests_the_host_under_a_prefix() {
  use axum::Router;
  use tower::ServiceExt;

  let (host, _) = host();
  let app = Router::new().nest_service("/shop", host.service());
  let response = app
    .oneshot(
      Request::get("/shop/hello/axum?from=router")
        .body(axum::body::Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::OK);
  let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
  assert!(
    String::from_utf8_lossy(&body).contains("hi axum via router"),
    "{}",
    String::from_utf8_lossy(&body)
  );
}

#[test]
fn the_environment_overrides_the_file_and_the_report_says_where_config_came_from() {
  let dir = app_dir();
  unsafe { std::env::set_var("C5_SERVER__LISTEN", "127.0.0.1:9") };
  let host = Host::from(dir.join("fsr.common.toml"))
    .unwrap()
    .services_over(Arc::new(MockTransport::new()))
    .build()
    .unwrap();
  unsafe { std::env::remove_var("C5_SERVER__LISTEN") };
  assert_eq!(host.listen(), "127.0.0.1:9");
  assert!(host.report().to_string().contains("config"), "{}", host.report());
}

#[test]
fn the_environment_sets_a_key_whose_name_holds_an_underscore() {
  let dir = app_dir();
  unsafe { std::env::set_var("C5_SERVER__STATIC_MAX_AGE", "77") };
  let config = snapfire_fsr_host::Config::load(dir.join("fsr.common.toml"));
  unsafe { std::env::remove_var("C5_SERVER__STATIC_MAX_AGE") };
  assert_eq!(config.unwrap().server.static_max_age, Some(77));
}

#[test]
fn a_project_root_with_a_config_directory_infers_the_rest_from_the_app() {
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-host-root-{}-{}", std::process::id(), rand_suffix()));
  let app = root.join("app");
  std::fs::create_dir_all(root.join("config")).unwrap();
  std::fs::create_dir_all(app.join("generated/contracts")).unwrap();
  std::fs::create_dir_all(app.join("dist/src")).unwrap();
  std::fs::create_dir_all(app.join("vendor/react")).unwrap();
  std::fs::create_dir_all(app.join("clients")).unwrap();
  std::fs::create_dir_all(app.join("styles")).unwrap();
  std::fs::write(app.join("styles/app.css"), "body{}").unwrap();
  std::fs::write(app.join("styles/notes.txt"), "not a sheet").unwrap();
  write_plan(&app, PLAN);
  std::fs::write(app.join("generated/contracts/shop.json"), CONTRACT).unwrap();
  std::fs::write(app.join("dist/src/main.js"), "boot()").unwrap();
  std::fs::write(
    app.join("dist/.snapfire-build.json"),
    r#"{"version":1,"entries":["src/main.js"],"publicPath":"/static/js/app/","outputs":[],"externals":[],"graph":{}}"#,
  )
  .unwrap();
  std::fs::write(app.join("vendor/react/react.js"), "react").unwrap();
  std::fs::write(
    app.join("importmap.json"),
    r#"{"imports":{"react":"/static/js/vendor/react/react.js"}}"#,
  )
  .unwrap();
  std::fs::write(app.join("clients/shop.openapi.json"), r#"{"openapi":"3.0.0","info":{"title":"shop","version":"1"},"paths":{"/items":{"get":{"operationId":"list","responses":{"200":{"description":"ok","content":{"application/json":{"schema":{"type":"array","items":{"type":"string"}}}}}}}}}}"#).unwrap();
  std::fs::write(root.join("config/fsr.common.toml"), "[server]\nlisten = \"127.0.0.1:0\"\n[document]\ntitle = \"Inferred\"\n[session]\nkey = \"k\"\n[clients.shop]\nbase_url = \"http://127.0.0.1:1\"\n").unwrap();
  std::fs::write(root.join("config/fsr.local.toml"), "[document]\ntitle = \"Layered\"\n").unwrap();

  let host = Host::from(&root).unwrap().build().unwrap();
  let report = host.report().to_string();
  assert!(
    report.contains("/static/js/app"),
    "dist is served at the build's publicPath: {report}"
  );
  assert!(
    report.contains("/static/js/vendor"),
    "vendor/ is served by convention: {report}"
  );
  assert!(report.contains("inferred"), "{report}");
  assert!(
    report.contains("shop"),
    "the client document was found under clients/: {report}"
  );

  let rt = tokio::runtime::Runtime::new().unwrap();
  let html = rt
    .block_on(host.render_to_string("/hello/x?from=y", RenderMode::Html, SessionCell::default()))
    .unwrap();
  assert!(
    html.contains("<title>Layered</title>"),
    "the later file in config/ wins: {html}"
  );
  assert!(
    html.contains("src=\"/static/js/app/src/main.js\""),
    "the entry is inferred: {html}"
  );
  assert!(html.contains("\"react\""), "the import map is inferred: {html}");
  assert!(
    html.contains("<link rel=\"stylesheet\" href=\"/static/css/app.css\">"),
    "the stylesheet is inferred: {html}"
  );
  assert!(!html.contains("notes.txt"), "{html}");
  let response = rt.block_on(host.handle(Request::get("/static/css/app.css").body(Bytes::new()).unwrap()));
  assert_eq!(response.status(), StatusCode::OK);

  let response = rt.block_on(
    host.handle(
      Request::get("/static/js/vendor/react/react.js")
        .body(Bytes::new())
        .unwrap(),
    ),
  );
  assert_eq!(response.status(), StatusCode::OK);
  let response = rt.block_on(host.handle(Request::get("/static/js/app/src/main.js").body(Bytes::new()).unwrap()));
  assert_eq!(response.status(), StatusCode::OK);
}

#[test]
fn every_example_configuration_validates_against_the_schema_and_a_misspelt_key_does_not() {
  use snapfire_fsr_host::config::{config_schema, host_sections};

  let schema = config_schema();
  let properties: Vec<&str> = schema["properties"].as_object().unwrap().keys().map(String::as_str).collect();
  assert_eq!(properties, host_sections());
  assert_eq!(schema["additionalProperties"], true, "a table the host does not read is the application's own");
  let session = schema["properties"]["session"]["$ref"].as_str().unwrap().rsplit('/').next().unwrap();
  assert_eq!(schema["$defs"][session]["properties"]["key"]["x-runtime"], "C5_SESSION__KEY");
  let validator = jsonschema::validator_for(&schema).expect("a valid schema");

  let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples");
  let mut checked = 0;
  for entry in std::fs::read_dir(&examples).unwrap().flatten() {
    let file = entry.path().join("config/fsr.common.toml");
    let Ok(text) = std::fs::read_to_string(&file) else { continue };
    let config: serde_json::Value = serde_json::to_value(toml::from_str::<toml::Value>(&text).unwrap()).unwrap();
    let errors: Vec<String> = validator.iter_errors(&config).map(|e| format!("{} at {}", e, e.instance_path())).collect();
    assert!(errors.is_empty(), "{}: {errors:?}", file.display());
    checked += 1;
  }
  assert!(checked > 10, "{checked} example configurations");

  let misspelt: serde_json::Value = serde_json::to_value(toml::from_str::<toml::Value>("[session]\nttll = \"1h\"\n").unwrap()).unwrap();
  assert!(!validator.is_valid(&misspelt), "a key no section declares is refused, as the host refuses it");
}

#[test]
fn a_section_the_host_reads_is_never_listed_as_left_to_the_application() {
  use snapfire_fsr_host::config::{Deployment, Loader};

  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-host-store-section-{}-{}", std::process::id(), rand_suffix()));
  std::fs::create_dir_all(root.join("config")).unwrap();
  std::fs::write(root.join("config/fsr.common.toml"), "[session]\nkey = \"k\"\n[store]\nslot_order = [\"content\"]\n[metrics]\non = true\n").unwrap();
  let config = Loader::at(&root).deployment(Deployment::default()).config().unwrap();
  assert_eq!(config.store.slot_order, ["content"]);
  assert_eq!(config.ignored, ["metrics"], "[store] is the host's own");
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_loaded_configuration_is_development_by_the_deployment_it_was_loaded_for() {
  use snapfire_fsr_host::config::{env_name, Deployment, Loader, RuntimeValue, ValueState};

  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-host-deployment-{}-{}", std::process::id(), rand_suffix()));
  std::fs::create_dir_all(root.join("config")).unwrap();
  std::fs::write(root.join("config/fsr.common.toml"), "[document]\ntitle = \"App\"\n").unwrap();
  let production = Loader::at(&root).deployment(Deployment::default().release_env("production".to_owned())).config().unwrap();
  assert!(!production.dev(), "loaded for production, whatever RELEASE_ENV this process has");
  assert_eq!(production.runtime_values(), [RuntimeValue::new("session.key", ValueState::Missing)]);
  let development = Loader::at(&root).deployment(Deployment::default()).config().unwrap();
  assert!(development.dev());
  assert_eq!(development.runtime_values(), [RuntimeValue::new("session.key", ValueState::Set)], "development mints the key");
  assert_eq!(env_name("session.key"), "C5_SESSION__KEY");
  assert_eq!(env_name("clients.cms.base_url"), "C5_CLIENTS__CMS__BASE_URL");
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_config_directory_loads_the_deployment_ladder_in_order_and_nothing_else() {
  use snapfire_fsr_host::config::{Deployment, Loader, config_paths};

  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-host-ladder-{}-{}", std::process::id(), rand_suffix()));
  let dir = root.join("config");
  std::fs::create_dir_all(&dir).unwrap();
  std::fs::write(
    dir.join("fsr.common.toml"),
    "[session]\nkey = \"k\"\nttl = \"1h\"\n[document]\ntitle = \"App\"\n",
  )
  .unwrap();
  std::fs::write(
    dir.join("fsr.staging.toml"),
    "[document]\ntitle = \"Staging\"\n[session]\nttl = \"2h\"\n",
  )
  .unwrap();
  std::fs::write(dir.join("fsr.local.yaml"), "document:\n  title: Local\n").unwrap();
  std::fs::write(dir.join("fsr.eu.toml"), "[session]\nttl = \"3h\"\n").unwrap();
  std::fs::write(dir.join("fsr.local-eu.toml"), "[session]\nttl = \"4h\"\n").unwrap();
  std::fs::write(dir.join("aaa.toml"), "[document]\ntitle = \"Alphabetical\"\n").unwrap();
  std::fs::write(dir.join("zzz.toml"), "[session]\nttl = \"9h\"\n").unwrap();
  std::fs::write(root.join("override.toml"), "[document]\ntitle = \"Extra\"\n").unwrap();

  let deployment = Deployment::default().release_env("staging".to_owned()).app_env("local".to_owned()).region(Some("eu".to_owned()));
  let names: Vec<String> = config_paths(&dir, &deployment)
    .iter()
    .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
    .collect();
  assert_eq!(
    names,
    ["fsr.common.toml", "fsr.staging.toml", "fsr.local.yaml", "fsr.eu.toml", "fsr.local-eu.toml"]
  );

  let config = Loader::at(&root).deployment(deployment.clone()).config().unwrap();
  assert_eq!(
    config.document.title.literal(), "Local",
    "the app env overlay loads after the release env overlay"
  );
  assert_eq!(config.session.ttl, "4h", "the env-region file loads last");
  assert_eq!(config.sources.len(), 5);

  let config = Loader::at(&root).deployment(Deployment::default()).config().unwrap();
  assert_eq!(config.document.title.literal(), "Local");
  assert_eq!(
    config.session.ttl, "1h",
    "no region and no fsr.development.toml, so fsr.common.toml's value stands"
  );

  let config = Loader::at(&root).deployment(deployment).extra("../override.toml").config().unwrap();
  assert_eq!(
    config.document.title.literal(), "Extra",
    "an extra file loads last, relative to the config directory"
  );
  assert_eq!(config.session.ttl, "4h");

  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_config_directory_reads_only_files_named_fsr() {
  use snapfire_fsr_host::config::{Deployment, Loader, config_paths};

  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-host-fsr-names-{}-{}", std::process::id(), rand_suffix()));
  let dir = root.join("config");
  std::fs::create_dir_all(&dir).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), "[session]\nkey = \"k\"\nttl = \"1h\"\n[document]\ntitle = \"App\"\n").unwrap();
  std::fs::write(dir.join("fsr.development.toml"), "[session]\nttl = \"2h\"\n").unwrap();
  std::fs::write(dir.join("fsr.local.yaml"), "document:\n  title: Local\n").unwrap();
  std::fs::write(dir.join("fsr.sfo1.toml"), "[session]\nttl = \"3h\"\n").unwrap();
  std::fs::write(dir.join("fsr.bundle.toml"), "[session]\nttl = \"5h\"\n").unwrap();
  std::fs::write(dir.join("common.yaml"), "fsr:\n  .provider: file\n").unwrap();
  std::fs::write(dir.join("development.yaml"), "server:\n  dev: true\n").unwrap();
  std::fs::write(dir.join("local.yaml"), "clients:\n  xd_api:\n    http: {}\n").unwrap();
  std::fs::write(dir.join("sfo1.yaml"), "site: lab\n").unwrap();
  std::fs::write(dir.join("development.toml"), "[document]\ntitle = \"Unprefixed\"\n").unwrap();

  let deployment = Deployment::default().region(Some("sfo1".to_owned()));
  let names: Vec<String> = config_paths(&dir, &deployment).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
  assert_eq!(names, ["fsr.common.toml", "fsr.development.toml", "fsr.local.yaml", "fsr.sfo1.toml", "fsr.bundle.toml"]);

  let config = Loader::at(&root).deployment(deployment).config().unwrap();
  assert_eq!(config.document.title.literal(), "Local");
  assert_eq!(config.session.ttl, "5h");
  assert!(config.clients.is_empty());

  std::fs::remove_dir_all(&root).unwrap();
}

#[tokio::test]
async fn a_cache_section_installs_the_render_memo_and_the_report_says_so() {
  let dir = app_dir();
  let base = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), format!("{base}\n[cache]\nttl = \"5m\"\n")).unwrap();
  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
  let host = Host::from(dir.join("fsr.common.toml"))
    .unwrap()
    .services_over(transport)
    .build()
    .unwrap();
  assert!(
    host.report().to_string().contains("cache     1000 entries, ttl 5m"),
    "{}",
    host.report()
  );

  host
    .render_to_string("/hello/norm", RenderMode::Html, SessionCell::default())
    .await
    .unwrap();
  host
    .render_to_string("/hello/norm", RenderMode::Html, SessionCell::default())
    .await
    .unwrap();
  host
    .render_to_string("/hello/ada", RenderMode::Html, SessionCell::default())
    .await
    .unwrap();
  assert_eq!(
    host.invalidate("routes/hello/page.tsx#default").await,
    2,
    "one entry per distinct params"
  );
  assert_eq!(host.invalidate("routes/hello/page.tsx#default").await, 0);

  std::fs::write(dir.join("fsr.common.toml"), format!("{base}\n[cache]\nttl = \"soon\"\n")).unwrap();
  let Err(err) = Host::from(dir.join("fsr.common.toml"))
    .unwrap()
    .services_over(Arc::new(MockTransport::new()))
    .build()
  else {
    panic!("a lifetime nobody can parse must refuse to start")
  };
  assert!(err.to_string().contains("cache.ttl"), "{err}");
}

#[tokio::test]
async fn without_a_cache_section_nothing_is_cached() {
  let (host, _) = host();
  assert!(!host.report().to_string().contains("cache "), "{}", host.report());
  host
    .render_to_string("/hello/norm", RenderMode::Html, SessionCell::default())
    .await
    .unwrap();
  assert_eq!(host.invalidate("routes/hello/page.tsx#default").await, 0);
}

#[tokio::test]
async fn development_documents_carry_the_refresh_script_and_the_host_announces_changes() {
  use http_body_util::BodyExt;

  let dir = app_dir();
  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
  let host = Host::from(dir.join("fsr.common.toml"))
    .unwrap()
    .services_over(transport)
    .build()
    .unwrap();
  assert!(host.report().dev, "RELEASE_ENV is unset, so this is development");
  assert!(
    host
      .report()
      .to_string()
      .contains("dev       live refresh on /__fsr/events"),
    "{}",
    host.report()
  );
  let html = host
    .render_to_string("/hello/norm", RenderMode::Html, SessionCell::default())
    .await
    .unwrap();
  assert!(html.contains("new EventSource(\"/__fsr/events\")"), "{html}");
  assert!(html.contains("addEventListener(\"pagehide\",function(){s.close()})"), "a page leaving closes its stream: {html}");
  assert!(
    html.contains("<title>Test &lt;app&gt;</title>"),
    "the head is otherwise the same: {html}"
  );

  let response = host
    .handle(Request::get("/__fsr/events").body(Bytes::new()).unwrap())
    .await;
  assert_eq!(response.status(), StatusCode::OK);
  assert_eq!(response.headers().get("content-type").unwrap(), "text/event-stream");
  let mut body = response.into_body();
  let first = dev_event(&body.frame().await.unwrap().unwrap().into_data().unwrap());
  assert_eq!(first["bundle"], "-", "no bundle under this app, so its id is `-`");
  assert_eq!(first["generation"], 0);
  assert!(
    html.contains("var b=\"-\""),
    "the document carries the id it was rendered against: {html}"
  );
  let told = host
    .handle(Request::post("/__fsr/changed").body(Bytes::new()).unwrap())
    .await;
  assert_eq!(told.status(), StatusCode::NO_CONTENT);
  let next = dev_event(&body.frame().await.unwrap().unwrap().into_data().unwrap());
  assert_eq!(next["bundle"], "-");
  assert_eq!(next["generation"], 1, "a build landed");
  assert_eq!(next["boot"], first["boot"], "in the same process, which a reconnect tells from a restart");
  std::fs::create_dir_all(dir.join("dist")).unwrap();
  std::fs::write(
    dir.join("dist/.snapfire-build.json"),
    "{\"outputs\":[\"main.js\",\"main.js.map\",\"styles/app.css\"]}",
  )
  .unwrap();
  std::fs::write(dir.join("dist/main.js"), "one").unwrap();
  host.changed();
  let with_bundle = dev_event(&body.frame().await.unwrap().unwrap().into_data().unwrap())["bundle"].clone();
  assert!(with_bundle.is_string() && with_bundle != "-", "a bundle that appeared has an id: {with_bundle}");
  std::fs::write(dir.join("dist/main.js.map"), "a map").unwrap();
  host.changed();
  let same = dev_event(&body.frame().await.unwrap().unwrap().into_data().unwrap())["bundle"].clone();
  assert_eq!(same, with_bundle, "a source map is not part of the id");
  std::fs::create_dir_all(dir.join("dist/styles")).unwrap();
  std::fs::write(dir.join("dist/styles/app.css"), "h1{color:red}").unwrap();
  host.changed();
  let restyled = dev_event(&body.frame().await.unwrap().unwrap().into_data().unwrap())["bundle"].clone();
  assert_eq!(restyled, with_bundle, "nor is a stylesheet, which the document re-links in place");
  std::fs::write(dir.join("dist/main.js"), "two").unwrap();
  host.changed();
  let edited = dev_event(&body.frame().await.unwrap().unwrap().into_data().unwrap())["bundle"].clone();
  assert_ne!(edited, with_bundle, "an edited module changes the id");
  let served = host
    .handle(Request::get("/static/app.js").body(Bytes::new()).unwrap())
    .await;
  assert_eq!(
    served.headers().get("cache-control").unwrap(),
    "no-cache",
    "statics revalidate in development"
  );
}

#[tokio::test]
async fn a_development_document_carries_the_bundle_id_the_last_build_left_until_the_next_one_lands() {
  let dir = app_dir();
  std::fs::create_dir_all(dir.join("dist")).unwrap();
  std::fs::write(dir.join("dist/.snapfire-build.json"), "{\"outputs\":[\"main.js\"]}").unwrap();
  std::fs::write(dir.join("dist/main.js"), "one").unwrap();
  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().services_over(transport).build().unwrap();
  let id = |html: &str| html.split("var b=\"").nth(1).and_then(|rest| rest.split('"').next()).unwrap().to_owned();
  let first = id(&host.render_to_string("/hello/norm", RenderMode::Html, SessionCell::default()).await.unwrap());
  std::fs::write(dir.join("dist/main.js"), "two").unwrap();
  let held = id(&host.render_to_string("/hello/norm", RenderMode::Html, SessionCell::default()).await.unwrap());
  assert_eq!(held, first, "a write nothing announced leaves the id as the last build left it, so no request hashes the outputs");
  host.changed();
  let next = id(&host.render_to_string("/hello/norm", RenderMode::Html, SessionCell::default()).await.unwrap());
  assert_ne!(next, first, "the build that landed has an id of its own");
}

#[tokio::test]
async fn a_development_document_and_every_dev_event_name_the_documents_stylesheets() {
  use http_body_util::BodyExt;

  let dir = app_dir();
  let styled = |styles: &str| {
    let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
    let toml = match toml.find("\nstyles = ") {
      Some(at) => format!("{}{}", &toml[..at], &toml[at..].splitn(2, ']').nth(1).unwrap()),
      None => toml,
    };
    std::fs::write(dir.join("fsr.common.toml"), toml.replace("entry = \"/static/app.js\"", &format!("entry = \"/static/app.js\"\nstyles = {styles}"))).unwrap();
  };
  styled(r#"["/static/a.css"]"#);
  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
  let reload_from = dir.clone();
  let reload_with = transport.clone();
  let host = Host::from(dir.join("fsr.common.toml"))
    .unwrap()
    .services_over(transport)
    .reloader(move || Host::from(reload_from.join("fsr.common.toml")).map(|b| b.services_over(reload_with.clone())))
    .build()
    .unwrap();
  let html = host.render_to_string("/hello/norm", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(html.contains(r#",st=["/static/a.css"],"#), "the document carries the stylesheets it was rendered with: {html}");

  let mut body = host.handle(Request::get("/__fsr/events").body(Bytes::new()).unwrap()).await.into_body();
  let first = dev_event(&body.frame().await.unwrap().unwrap().into_data().unwrap());
  assert_eq!(first["styles"], serde_json::json!(["/static/a.css"]));

  styled(r#"["/static/a.css", "/static/b.css"]"#);
  host.reload().unwrap();
  host.changed();
  let next = dev_event(&body.frame().await.unwrap().unwrap().into_data().unwrap());
  assert_eq!(next["styles"], serde_json::json!(["/static/a.css", "/static/b.css"]), "a stylesheet the reload added is named to every open document");
}

/// One `/__fsr/events` frame as the JSON it carries.
fn dev_event(frame: &[u8]) -> serde_json::Value {
  let text = std::str::from_utf8(frame).unwrap();
  serde_json::from_str(text.strip_prefix("data: ").unwrap().trim_end()).unwrap()
}

#[tokio::test]
async fn type_errors_reach_every_open_document_beside_a_build_that_landed() {
  use http_body_util::BodyExt;

  let dir = app_dir();
  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().services_over(transport).build().unwrap();
  let html = host.render_to_string("/hello/norm", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(html.contains("sf-dev-types"), "the document can show type errors: {html}");
  let mut body = host.handle(Request::get("/__fsr/events").body(Bytes::new()).unwrap()).await.into_body();
  let greeting = dev_event(&body.frame().await.unwrap().unwrap().into_data().unwrap());
  assert!(greeting.get("types").is_none(), "{greeting}");

  let told = host.handle(Request::post("/__fsr/types").body(Bytes::from_static(b"routes/page.tsx(3,7): error TS2322: nope")).unwrap()).await;
  assert_eq!(told.status(), StatusCode::NO_CONTENT);
  let event = dev_event(&body.frame().await.unwrap().unwrap().into_data().unwrap());
  assert_eq!(event["types"], "routes/page.tsx(3,7): error TS2322: nope");
  assert!(event.get("error").is_none(), "a type error refuses nothing: {event}");
  assert_eq!(event["generation"], greeting["generation"], "so the page does not reload: {event}");

  let mut late = host.handle(Request::get("/__fsr/events").body(Bytes::new()).unwrap()).await.into_body();
  let opened = dev_event(&late.frame().await.unwrap().unwrap().into_data().unwrap());
  assert_eq!(opened["types"], "routes/page.tsx(3,7): error TS2322: nope", "a page opened later hears them too");

  let cleared = host.handle(Request::post("/__fsr/types").body(Bytes::new()).unwrap()).await;
  assert_eq!(cleared.status(), StatusCode::NO_CONTENT);
  let event = dev_event(&body.frame().await.unwrap().unwrap().into_data().unwrap());
  assert!(event.get("types").is_none(), "{event}");

  let from_a_page = host.handle(Request::post("/__fsr/types").header("origin", "http://x.test").body(Bytes::from_static(b"forged")).unwrap()).await;
  assert_eq!(from_a_page.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_refused_build_reaches_every_open_document_and_the_next_build_clears_it() {
  use http_body_util::BodyExt;

  let dir = app_dir();
  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().services_over(transport).build().unwrap();
  let html = host.render_to_string("/hello/norm", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(html.contains("sf-dev-error"), "the document can show a refusal: {html}");
  let mut body = host.handle(Request::get("/__fsr/events").body(Bytes::new()).unwrap()).await.into_body();
  let _greeting = body.frame().await.unwrap().unwrap().into_data().unwrap();

  let told = host.handle(Request::post("/__fsr/failed").body(Bytes::from_static(b"routes/page.loader.ts:3:7: an optional call")).unwrap()).await;
  assert_eq!(told.status(), StatusCode::NO_CONTENT);
  let refused = dev_event(&body.frame().await.unwrap().unwrap().into_data().unwrap());
  assert_eq!((&refused["bundle"], &refused["error"]), (&serde_json::json!("-"), &serde_json::json!("routes/page.loader.ts:3:7: an optional call")));

  let mut late = host.handle(Request::get("/__fsr/events").body(Bytes::new()).unwrap()).await.into_body();
  let greeting = String::from_utf8(late.frame().await.unwrap().unwrap().into_data().unwrap().to_vec()).unwrap();
  assert!(greeting.contains("an optional call"), "a document opened after the refusal is told on arrival: {greeting}");

  host.changed();
  let cleared = dev_event(&body.frame().await.unwrap().unwrap().into_data().unwrap());
  assert!(cleared.get("error").is_none() && cleared["bundle"] == "-", "a build that lands clears it: {cleared}");
}

#[tokio::test]
async fn dev_off_in_the_configuration_drops_the_script_and_the_endpoints() {
  let dir = app_dir();
  let base = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(
    dir.join("fsr.common.toml"),
    base.replace("[server]\n", "[server]\ndev = false\n"),
  )
  .unwrap();
  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
  let host = Host::from(dir.join("fsr.common.toml"))
    .unwrap()
    .services_over(transport)
    .build()
    .unwrap();
  assert!(!host.report().dev);
  assert!(!host.report().to_string().contains("dev "), "{}", host.report());
  let html = host
    .render_to_string("/hello/norm", RenderMode::Html, SessionCell::default())
    .await
    .unwrap();
  assert!(!html.contains("EventSource"), "{html}");
  let response = host
    .handle(Request::get("/__fsr/events").body(Bytes::new()).unwrap())
    .await;
  assert_ne!(response.status(), StatusCode::OK);
  host.changed();
}

#[tokio::test]
async fn a_soft_navigation_is_intercepted_when_its_origin_shares_the_declaring_layout() {
  let (host, _) = host();
  assert!(
    host.intercept_for("/feed/photo/3", Some("/feed"), None).is_some(),
    "the feed sits under the layout declaring the slot"
  );
  assert!(
    host
      .intercept_for("/feed/photo/3", Some("/feed/photo/2"), None)
      .is_some(),
    "so does another photo"
  );
  assert!(
    host.intercept_for("/feed/photo/3", Some("/"), None).is_none(),
    "the index has no such layout"
  );
  assert!(
    host.intercept_for("/feed/photo/3", None, None).is_none(),
    "no origin is a document"
  );
  assert!(
    host.intercept_for("/feed/photo/3", None, Some("modal")).is_some(),
    "`into` names the slot outright"
  );
  assert!(
    host
      .intercept_for("/feed/photo/3", Some("/feed"), Some("panel"))
      .is_none(),
    "a slot the route has no variant for"
  );
  let (drawer, _) = host.intercept_for("/feed/photo/3", None, Some("drawer")).unwrap();
  assert_eq!(
    drawer.children[0].1.children[0].0.0, "drawer",
    "`into` picks among a route's variants"
  );
  let (first, _) = host.intercept_for("/feed/photo/3", Some("/feed"), None).unwrap();
  assert_eq!(
    first.children[0].1.children[0].0.0, "modal",
    "without `into`, the first variant whose layout the origin shares"
  );
  assert!(
    host.intercept_for("/feed", Some("/feed"), None).is_none(),
    "a route without a variant"
  );

  let (peek, _) = host
    .intercept_for("/deck/card/3", None, Some("peek"))
    .expect("a slot a nested layout declares");
  assert_eq!(peek.children[0].1.children[0].1.children[0].0.0, "peek");
  assert!(
    host.intercept_for("/deck/card/3", Some("/deck"), None).is_some(),
    "the origin shares both layouts down to the declaring one"
  );
  assert!(
    host.intercept_for("/deck/card/3", Some("/"), None).is_none(),
    "the index shares neither"
  );
  assert!(
    host.intercept_for("/deck/card/3", None, Some("content")).is_none(),
    "the layout on the way down is not the declaring one"
  );

  let payload = host
    .render_navigation_to_string("/feed/photo/3", Some("/feed"), None, SessionCell::default())
    .await
    .unwrap();
  let sidecar = payload.lines().find(|l| l.starts_with("G ")).unwrap();
  assert!(sidecar.contains("\"keep\":[\"content\",\"drawer\"]"), "{sidecar}");
  let plain = host
    .render_navigation_to_string("/feed/photo/3", Some("/"), None, SessionCell::default())
    .await
    .unwrap();
  assert!(!plain.contains("keep"), "{plain}");

  let response = host
    .handle(
      Request::get("/feed/photo/3?__payload")
        .header("x-sf-from", "/feed?x=1")
        .body(Bytes::new())
        .unwrap(),
    )
    .await;
  assert_eq!(response.status(), StatusCode::OK);
  let body = String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
  assert!(
    body.contains("\"keep\":[\"content\",\"drawer\"]"),
    "the edge reads the origin header: {body}"
  );
  let response = host
    .handle(Request::get("/feed/photo/3?__payload").body(Bytes::new()).unwrap())
    .await;
  let body = String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
  assert!(!body.contains("keep"), "without it the payload is the page's: {body}");
  let response = host
    .handle(
      Request::get("/feed/photo/3")
        .header("x-sf-from", "/feed")
        .body(Bytes::new())
        .unwrap(),
    )
    .await;
  let body = String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
  assert!(
    body.contains("<!doctype html>") && !body.contains("page.modal"),
    "a document is never intercepted: {body}"
  );
}

fn localised_dir() -> PathBuf {
  let dir = app_dir();
  std::fs::write(
    dir.join("fsr.common.toml"),
    r#"
[app]
dir = "."

[server]
listen = "127.0.0.1:0"

[document]
title = "Test <app>"

[session]
key = "test-key"
ttl = "10m"

[locales]
supported = ["en_US", "fr_FR", "de"]
default = "en_US"
remember = true

[[static]]
route = "/static"
dir = "public"
"#,
  )
  .unwrap();
  dir
}

#[tokio::test]
async fn a_source_reads_the_path_the_request_carried() {
  let (host, _) = host();
  let html = host
    .render_to_string("/where?view=active", RenderMode::Html, SessionCell::default())
    .await
    .unwrap();
  assert!(
    html.contains("\"/where\""),
    "the loader read the path, and the query is not part of it: {html}"
  );
}

fn localised() -> Arc<Host> {
  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
  let host = Host::from(localised_dir().join("fsr.common.toml"))
    .unwrap()
    .services_over(transport)
    .middleware(|ctx, input| async move {
      let path = match &input {
        Value::Map(map) => map.get("path").cloned().unwrap_or(Value::Null),
        _ => Value::Null,
      };
      let path = match path {
        Value::Str(path) => path.to_string(),
        _ => String::new(),
      };
      let locale = ctx.locale.tag.clone();
      route_with(ctx, vec![("x-locale", locale), ("x-path", path)]).await
    })
    .build()
    .unwrap();
  Arc::new(host)
}

/// REQUESTS 11.134 and DEFECTS 1.420.
#[test]
fn a_locale_is_one_whichever_separator_it_is_written_with() {
  use snapfire_fsr_host::{Locales, LocalesSection};
  let locales = Locales::from_section(&LocalesSection::new(vec!["en".to_owned(), "fr-FR".to_owned()])).unwrap();
  assert_eq!(locales.find("fr_FR"), Some("fr-FR"));
  assert_eq!(locales.split_prefix("/fr-FR/about"), Some(("fr-FR", "/about")));
  assert_eq!(locales.split_prefix("/fr_FR/about"), Some(("fr-FR", "/about")));

  let dir = app_dir();
  compiled_catalogs(&dir, &[("en", &[("hello", "hello")]), ("fr_FR", &[("hello", "bonjour")])]);
  let catalogs = snapfire_fsr_host::locale::load_catalogs(&dir, "en").unwrap();
  assert_eq!(catalogs.text("fr-FR", "hello").as_deref(), Some("bonjour"));
  compiled_catalogs(&dir, &[("en", &[("hello", "hello")]), ("fr_FR", &[("hello", "bonjour")]), ("fr-FR", &[("hello", "salut")])]);
  let err = snapfire_fsr_host::locale::load_catalogs(&dir, "en").unwrap_err();
  assert!(err.contains("are one locale"), "{err}");
}

#[tokio::test]
async fn the_path_a_source_reads_keeps_the_locale_prefix() {
  let host = localised();
  let html = host
    .render_to_string("/fr_FR/where", RenderMode::Html, SessionCell::default())
    .await
    .unwrap();
  assert!(
    html.contains("\"/fr_FR/where\""),
    "a link built from it stays in the locale the reader asked for: {html}"
  );

  let html = host
    .render_to_string("/where", RenderMode::Html, SessionCell::default())
    .await
    .unwrap();
  assert!(
    html.contains("\"/where\""),
    "and an unprefixed request carries no prefix: {html}"
  );

  let html = host
    .render_to_string("/en-us/where", RenderMode::Html, SessionCell::default())
    .await
    .unwrap();
  assert!(
    html.contains("\"/en_US/where\""),
    "a prefix is spelled the way the configuration spells it: {html}"
  );
}

#[tokio::test]
async fn a_locale_prefix_is_stripped_and_marks_the_document_and_every_segment() {
  let host = localised();
  assert_eq!(
    host.report().locales,
    vec!["en_US".to_owned(), "fr_FR".to_owned(), "de".to_owned()]
  );
  assert!(
    host
      .report()
      .to_string()
      .contains("locales   en_US (default, unprefixed), fr_FR, de"),
    "{}",
    host.report()
  );

  let html = host
    .render_to_string("/fr_FR/hello/norm?from=test", RenderMode::Html, SessionCell::default())
    .await
    .unwrap();
  assert!(
    html.contains("<html lang=\"fr-FR\" data-sf-locale=\"fr_FR\" data-sf-locales=\"en_US fr_FR de\">"),
    "{html}"
  );
  assert!(
    html.contains("hi norm via test"),
    "the route matched without its prefix: {html}"
  );
  assert!(html.contains("<!--sf-g:shell#document@fr_FR-->"), "{html}");
  assert!(
    html.contains("<!--sf-g:routes/hello/page.tsx#default?name=norm&from=test@fr_FR-->"),
    "{html}"
  );
  assert!(!html.contains("rel=\"canonical\""), "{html}");

  let html = host
    .render_to_string("/hello/norm?from=test", RenderMode::Html, SessionCell::default())
    .await
    .unwrap();
  assert!(
    html.contains("<html lang=\"en-US\" data-sf-locale=\"en_US\" data-sf-locales=\"en_US fr_FR de\">"),
    "{html}"
  );
  assert!(
    html.contains("<!--sf-g:shell#document-->"),
    "the default locale leaves the key bare: {html}"
  );

  let html = host
    .render_to_string("/en-us/hello/norm?from=test", RenderMode::Html, SessionCell::default())
    .await
    .unwrap();
  assert!(
    html.contains("<html lang=\"en-US\" data-sf-locale=\"en_US\" data-sf-locales=\"en_US fr_FR de\">"),
    "the prefix matches whatever its spelling: {html}"
  );
  assert!(
    html.contains("<link rel=\"canonical\" href=\"/hello/norm\">"),
    "a prefixed default locale points at the bare path: {html}"
  );
  assert!(html.contains("hi norm via test"), "{html}");

  let payload = host
    .render_to_string("/de/hello/norm", RenderMode::Payload, SessionCell::default())
    .await
    .unwrap();
  assert!(payload.contains("\nL \"de\"\n"), "{payload}");

  assert!(
    matches!(
      host
        .render_to_string("/ja/hello/norm", RenderMode::Html, SessionCell::default())
        .await,
      Err(snapfire_fsr_host::HostError::NotFound(_))
    ),
    "an unsupported prefix is a path"
  );
}

#[tokio::test]
async fn the_edge_takes_the_locale_from_the_prefix_the_cookie_then_the_header_and_remembers_a_prefix() {
  let host = localised();

  let response = host
    .handle(Request::get("/fr_FR/hello/x?from=y").body(Bytes::new()).unwrap())
    .await;
  assert_eq!(response.status(), StatusCode::OK);
  assert_eq!(
    response.headers().get("x-locale").unwrap(),
    "fr_FR",
    "the middleware reads the locale"
  );
  assert_eq!(
    response.headers().get("x-path").unwrap(),
    "/hello/x",
    "and the stripped path"
  );
  let cookies: Vec<String> = response
    .headers()
    .get_all(header::SET_COOKIE)
    .iter()
    .map(|v| v.to_str().unwrap().to_owned())
    .collect();
  assert!(
    cookies
      .iter()
      .any(|c| c.starts_with("sf_locale=fr_FR; Path=/; Max-Age=")),
    "the prefix is remembered: {cookies:?}"
  );
  let html = body_of(response).await;
  assert!(html.contains("lang=\"fr-FR\""), "{html}");

  let response = host
    .handle(
      Request::get("/hello/x?from=y")
        .header(header::COOKIE, "sf_locale=fr_FR")
        .body(Bytes::new())
        .unwrap(),
    )
    .await;
  assert_eq!(
    response.headers().get("x-locale").unwrap(),
    "fr_FR",
    "an unprefixed path follows the cookie"
  );
  assert!(
    !response
      .headers()
      .get_all(header::SET_COOKIE)
      .iter()
      .any(|v| v.to_str().unwrap().starts_with("sf_locale=")),
    "nothing to remember"
  );

  let response = host
    .handle(
      Request::get("/hello/x?from=y")
        .header(header::ACCEPT_LANGUAGE, "ja, de-AT;q=0.8, fr;q=0.5")
        .body(Bytes::new())
        .unwrap(),
    )
    .await;
  assert_eq!(
    response.headers().get("x-locale").unwrap(),
    "de",
    "the header's best supported language"
  );

  let response = host
    .handle(Request::get("/hello/x?from=y").body(Bytes::new()).unwrap())
    .await;
  assert_eq!(
    response.headers().get("x-locale").unwrap(),
    "en_US",
    "nothing says: the default"
  );

  let response = host
    .handle(
      Request::get("/fr_FR/hello/x?from=y")
        .header(header::COOKIE, "sf_locale=fr_FR")
        .body(Bytes::new())
        .unwrap(),
    )
    .await;
  assert!(
    !response
      .headers()
      .get_all(header::SET_COOKIE)
      .iter()
      .any(|v| v.to_str().unwrap().starts_with("sf_locale=")),
    "the cookie already holds the prefix's locale"
  );

  let response = host
    .handle(Request::get("/fr_FR/static/app.js").body(Bytes::new()).unwrap())
    .await;
  assert_eq!(
    response.status(),
    StatusCode::NOT_FOUND,
    "static roots are never prefixed"
  );
  let response = host
    .handle(
      Request::post("/fr_FR/_sf/action/index.where")
        .body(Bytes::from("{}"))
        .unwrap(),
    )
    .await;
  assert_eq!(response.status(), StatusCode::NOT_FOUND, "nor is the action route");
}

fn varies_by(response: &http::Response<snapfire_fsr_host::Body>) -> Vec<String> {
  response
    .headers()
    .get_all(header::VARY)
    .iter()
    .flat_map(|value| value.to_str().unwrap().split(','))
    .map(|name| name.trim().to_ascii_lowercase())
    .collect()
}

#[tokio::test]
async fn a_document_names_in_vary_the_header_its_locale_was_read_from() {
  let host = localised();
  let get = |path: &'static str, headers: &'static [(header::HeaderName, &'static str)]| {
    let host = host.clone();
    async move {
      let mut request = Request::get(path);
      for (name, value) in headers {
        request = request.header(name, *value);
      }
      host.handle(request.body(Bytes::new()).unwrap()).await
    }
  };

  let by_header = get("/hello/x", &[(header::ACCEPT_LANGUAGE, "de")]).await;
  assert_eq!(by_header.headers().get("x-locale").unwrap(), "de");
  assert_eq!(varies_by(&by_header), ["cookie", "accept-language"], "the header chose the locale");

  let by_default = get("/hello/x", &[]).await;
  assert_eq!(by_default.headers().get("x-locale").unwrap(), "en_US");
  assert_eq!(varies_by(&by_default), ["cookie", "accept-language"], "a request that sent the header would be answered in its language");

  let by_prefix = get("/fr_FR/hello/x", &[(header::ACCEPT_LANGUAGE, "de")]).await;
  assert_eq!(by_prefix.headers().get("x-locale").unwrap(), "fr_FR");
  assert_eq!(varies_by(&by_prefix), ["cookie"], "the address chose the locale");

  let by_cookie = get("/hello/x", &[(header::COOKIE, "sf_locale=fr_FR"), (header::ACCEPT_LANGUAGE, "de")]).await;
  assert_eq!(by_cookie.headers().get("x-locale").unwrap(), "fr_FR");
  assert_eq!(varies_by(&by_cookie), ["cookie"], "the cookie chose the locale before the header was read");

  let dir = localised_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), toml.replace("remember = true", "order = [\"prefix\", \"cookie\"]")).unwrap();
  let unread = host_at(&dir).unwrap();
  let response = unread.handle(Request::get("/hello/x").header(header::ACCEPT_LANGUAGE, "de").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::OK);
  assert_eq!(varies_by(&response), ["cookie"], "an application that does not read the header does not vary by it");
}

#[tokio::test]
async fn an_action_runs_in_the_locale_of_the_document_that_called_it() {
  let host = localised();
  let response = host
    .handle(
      Request::post("/_sf/action/index.where")
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-sf-from", "/fr_FR/hello/x?from=y")
        .body(Bytes::from("{}"))
        .unwrap(),
    )
    .await;
  assert_eq!(response.status(), StatusCode::OK);
  assert_eq!(body_of(response).await, "\"fr_FR\"", "the document's prefix");

  let response = host
    .handle(
      Request::post("/_sf/action/index.where")
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-sf-from", "/hello/x")
        .header(header::COOKIE, "sf_locale=de")
        .body(Bytes::from("{}"))
        .unwrap(),
    )
    .await;
  assert_eq!(body_of(response).await, "\"de\"", "an unprefixed document's cookie");

  let response = host
    .handle(
      Request::post("/_sf/action/index.where")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Bytes::from("{}"))
        .unwrap(),
    )
    .await;
  assert!(
    !response
      .headers()
      .get_all(header::SET_COOKIE)
      .iter()
      .any(|v| v.to_str().unwrap().starts_with("sf_locale=")),
    "an action never writes the locale cookie"
  );
  assert_eq!(body_of(response).await, "\"en_US\"", "nothing says: the default");

  let value = host
    .call_action_in(
      "index.where",
      SessionCell::default(),
      host.locales().locale("fr_FR"),
      Value::Map(ValueMap::default()),
    )
    .await
    .unwrap();
  assert_eq!(value, Value::str("fr_FR"));
  let value = host
    .call_action("index.where", SessionCell::default(), Value::Map(ValueMap::default()))
    .await
    .unwrap();
  assert_eq!(value, Value::str("en_US"));
}

/// A minified client is loaded by `.min.js` names: a production document's
/// import map and each module's imports of its siblings. A directory a static
/// host serves held only the plain names, so every page 404ed on `index.min.js`.
/// A production document names each client module by its hashed name, so a directory a static
/// host serves needs every URL its import map gives.
#[tokio::test]
async fn prerender_writes_every_client_url_the_documents_import_map_names() {
  let out = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-host-prerender-hashed-{}-{}", std::process::id(), rand_suffix()));
  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
  let host = Host::from(production(localised_dir()).join("fsr.common.toml")).unwrap().services_over(transport).prerendered(&out).build().unwrap();
  host.prerender(&out).await.unwrap();
  let html = std::fs::read_to_string(out.join("index.html")).unwrap();
  let mut rest = html.as_str();
  let mut checked = 0;
  while let Some(at) = rest.find("\"/static/js/fsr/") {
    rest = &rest[at + 1..];
    let url = &rest[..rest.find('"').unwrap()];
    assert!(out.join(url.trim_start_matches('/')).is_file(), "the document names {url}, which was not written");
    checked += 1;
  }
  assert!(checked > 0, "the document names no client module: {html}");
  std::fs::remove_dir_all(&out).ok();
}

#[tokio::test]
async fn prerender_writes_the_names_a_minified_client_is_loaded_by() {
  let out = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-host-prerender-min-{}-{}", std::process::id(), rand_suffix()));
  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
  let host = Host::from(production(localised_dir()).join("fsr.common.toml")).unwrap().services_over(transport).prerendered(&out).build().unwrap();
  assert!(host.report().to_string().contains("modules, minified,"), "{}", host.report());
  host.prerender(&out).await.unwrap();
  let dir = out.join("static/js/fsr");
  let mut checked = 0;
  for entry in std::fs::read_dir(&dir).unwrap().flatten() {
    let body = std::fs::read_to_string(entry.path()).unwrap();
    for sibling in body.split("\"./").skip(1).filter_map(|rest| rest.split('"').next()).filter(|name| name.ends_with(".min.js")) {
      assert!(dir.join(sibling).is_file(), "{} imports ./{sibling}, which was not written", entry.path().display());
      checked += 1;
    }
  }
  assert!(checked > 0, "the minified modules import their siblings by name");
  assert!(dir.join("index.min.js").is_file());
  std::fs::remove_dir_all(&out).ok();
}

#[tokio::test]
async fn prerender_writes_every_locale_and_the_edge_serves_each_from_its_own_directory() {
  let out = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-host-prerender-{}-{}", std::process::id(), rand_suffix()));
  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
  let host = Host::from(production(localised_dir()).join("fsr.common.toml"))
    .unwrap()
    .services_over(transport)
    .prerendered(&out)
    .build()
    .unwrap();
  assert!(host.prerenderable().contains(&"/".to_owned()), "{}", host.report());

  let written = host.prerender(&out).await.unwrap();
  let served: Vec<&str> = written.iter().map(|(p, _)| p.as_str()).collect();
  for path in ["/", "/fr_FR", "/de"] {
    assert_eq!(
      served.iter().filter(|p| **p == path).count(),
      2,
      "a document and a payload for {path}: {served:?}"
    );
  }
  assert!(out.join("index.html").is_file());
  assert!(out.join("fr_FR/index.html").is_file());
  assert!(out.join("de/index.payload").is_file());
  assert!(out.join("static/js/fsr/index.js").is_file(), "the client the documents' import map names is written beside them");
  assert!(out.join("static/js/fsr/react.js").is_file());
  assert!(served.contains(&"/static/js/fsr/index.js"), "and listed as written: {served:?}");
  let listed = std::fs::read_to_string(out.join(snapfire_fsr_host::WRITTEN_FILE)).unwrap();
  assert!(listed.contains("static/js/fsr/index.js"), "so the next run clears it: {listed}");

  assert!(
    host
      .prerendered("/", RenderMode::Html)
      .unwrap()
      .contains("lang=\"en-US\"")
  );
  assert!(
    host
      .prerendered("/fr_FR", RenderMode::Html)
      .unwrap()
      .contains("lang=\"fr-FR\"")
  );
  assert!(
    host
      .prerendered("/fr-fr/", RenderMode::Html)
      .unwrap()
      .contains("lang=\"fr-FR\"")
  );
  assert!(
    host
      .prerendered("/de", RenderMode::Payload)
      .unwrap()
      .contains("\nL \"de\"\n")
  );
  assert_eq!(host.prerendered("/ja", RenderMode::Html), None);

  let response = host.handle(Request::get("/fr_FR").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.headers().get("x-sf-prerendered").unwrap(), "1");
  assert!(body_of(response).await.contains("lang=\"fr-FR\""));
  let response = host
    .handle(
      Request::get("/")
        .header(header::COOKIE, "sf_locale=de")
        .body(Bytes::new())
        .unwrap(),
    )
    .await;
  assert_eq!(response.headers().get("x-sf-prerendered").unwrap(), "1");
  assert!(
    body_of(response).await.contains("lang=\"de\""),
    "the cookie picks the prerendered locale"
  );
  std::fs::remove_dir_all(&out).unwrap();
}

#[tokio::test]
async fn a_prerendered_page_is_answered_from_what_the_host_holds_not_read_from_disk_per_request() {
  let out = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-host-prerender-held-{}-{}", std::process::id(), rand_suffix()));
  let transport = || Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
  let host = Host::from(production(localised_dir()).join("fsr.common.toml")).unwrap().services_over(transport()).prerendered(&out).build().unwrap();
  host.prerender(&out).await.unwrap();
  let booted = Host::from(production(localised_dir()).join("fsr.common.toml")).unwrap().services_over(transport()).prerendered(&out).build().unwrap();
  std::fs::remove_file(out.join("index.html")).unwrap();
  std::fs::remove_file(out.join("fr_FR/index.html")).unwrap();

  let response = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.headers().get("x-sf-prerendered").map(|v| v.to_str().unwrap()), Some("1"), "the host that wrote the directory holds what it wrote");
  assert!(body_of(response).await.contains("lang=\"en-US\""));
  let response = booted.handle(Request::get("/fr_FR").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.headers().get("x-sf-prerendered").map(|v| v.to_str().unwrap()), Some("1"), "a host booted over the directory holds what it found at boot");
  assert!(body_of(response).await.contains("lang=\"fr-FR\""));
  std::fs::remove_dir_all(&out).unwrap();
}

/// DEFECTS 1.393 and 1.394.
#[test]
fn a_section_refuses_a_key_in_the_words_its_type_writes() {
  for (section, key) in [("build", "entry"), ("vendor", "mirror"), ("regex", "steps"), ("desktop", "titel"), ("tools", "htpp"), ("pwa", "colour"), ("mdx", "plugins")] {
    let dir = app_dir();
    std::fs::write(dir.join("fsr.common.toml"), format!("[app]\ndir = \".\"\n[session]\nkey = \"k\"\n[{section}]\n{key} = \"x\"\n")).unwrap();
    let err = match Host::from(dir.join("fsr.common.toml")) {
      Err(e) => e.to_string(),
      Ok(host) => match host.build() {
        Ok(_) => panic!("[{section}] took `{key}`"),
        Err(e) => e.to_string(),
      },
    };
    assert!(err.contains(&format!("{section}: unknown field `{key}`, expected")), "[{section}] {key}: {err}");
  }
}

/// DEFECTS 1.348.
#[test]
fn a_key_a_section_does_not_take_refuses_to_start_whichever_section_it_is_in() {
  for (section, written, key) in [
    ("locales", "supported = [\"en\"]\nsuported = [\"fr\"]", "suported"),
    ("auth", "logn = \"/login\"", "logn"),
    ("typecheck", "versoin = \"7.0.2\"", "versoin"),
    ("trace", "not_a_key = true", "not_a_key"),
    ("crawl", "sitemaps = \"/s.xml\"", "sitemaps"),
    ("site", "nmae = \"blog\"", "nmae"),
  ] {
    let dir = app_dir();
    std::fs::write(dir.join("fsr.common.toml"), format!("[app]\ndir = \".\"\n[session]\nkey = \"k\"\n[{section}]\n{written}\n")).unwrap();
    let err = match Host::from(dir.join("fsr.common.toml")) {
      Err(e) => e.to_string(),
      Ok(host) => match host.build() {
        Ok(_) => panic!("[{section}] took `{key}`"),
        Err(e) => e.to_string(),
      },
    };
    assert!(err.contains(section) && err.contains(&format!("`{key}`")), "[{section}] {key}: {err}");
  }
}

#[test]
fn a_bad_locales_section_refuses_to_start() {
  let dir = app_dir();
  std::fs::write(
    dir.join("fsr.common.toml"),
    "[app]\ndir = \".\"\n[session]\nkey = \"k\"\n[locales]\nsupported = [\"en\"]\ndefault = \"fr\"\n",
  )
  .unwrap();
  let err = match Host::from(dir.join("fsr.common.toml")).unwrap().build() {
    Ok(_) => panic!("a default outside the supported locales started"),
    Err(e) => e.to_string(),
  };
  assert!(
    err.contains("locales.default `fr` is not among locales.supported"),
    "{err}"
  );
}

const WHO_PLAN: &str = r#"(plan 2)
(route / (node 0 shell#document (slot content (node 1 routes/index/page.tsx#default))))
(route /login (node 0 shell#document (slot content (node 1 routes/login/page.tsx#default))))
(route /who
  (node 0 shell#document (slot content (node 1 routes/who/page.tsx#default (source who)))))
(source who
  lowered
  (module routes/who/page.loader.ts)
  (body (ret (obj (subject (?? (identity subject) "anonymous")) (items (call shop list))))))
"#;

const SHOP_OPENAPI: &str = r#"{
  "openapi": "3.0.3",
  "info": { "title": "Shop", "version": "1.0.0" },
  "paths": { "/list": { "get": { "operationId": "list", "responses": { "200": { "description": "the items",
    "content": { "application/json": { "schema": { "type": "array", "items": { "type": "string" } } } } } } } } }
}"#;

fn identified_dir(users: &str) -> PathBuf {
  let dir = app_dir();
  std::fs::create_dir_all(dir.join("clients")).unwrap();
  write_plan(&dir, WHO_PLAN);
  std::fs::write(dir.join("clients/shop.openapi.json"), SHOP_OPENAPI).unwrap();
  std::fs::write(dir.join("auth.toml"), users).unwrap();
  std::fs::write(
    dir.join("fsr.common.toml"),
    r#"
[app]
dir = "."

[server]
listen = "127.0.0.1:0"

[document]
title = "Test <app>"

[session]
key = "test-key"
ttl = "10m"
csrf = "identified"

[locales]
supported = ["en_US", "fr_FR"]

[auth]
provider = "file"
login = "/login"

[clients.shop]
base_url = "http://127.0.0.1:1"
bearer = true
"#,
  )
  .unwrap();
  dir
}

const USERS: &str = r#"
[[users]]
name = "alice"
password = "wonder"
claims = { role = "admin" }

[[users]]
name = "bob"
password = "builder"
"#;

fn identified() -> (Arc<Host>, Arc<Recording>) {
  let transport = Arc::new(Recording::over(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")]))));
  let host = Host::from(identified_dir(USERS).join("fsr.common.toml"))
    .unwrap()
    .services_over(transport.clone())
    .build()
    .unwrap();
  (Arc::new(host), transport)
}

fn location(response: &http::Response<snapfire_fsr_host::Body>) -> String {
  response
    .headers()
    .get(header::LOCATION)
    .expect("a location")
    .to_str()
    .unwrap()
    .to_owned()
}

fn cookie_of(response: &http::Response<snapfire_fsr_host::Body>) -> String {
  let set = response
    .headers()
    .get_all(header::SET_COOKIE)
    .iter()
    .find(|v| v.to_str().unwrap().starts_with("sf_session="))
    .expect("a session cookie");
  set.to_str().unwrap().split(';').next().unwrap().to_owned()
}

/// A token minted by rendering the index under `cookie`; single use is the
/// default, so every post takes a fresh one.
async fn fresh_token(host: &Host, cookie: &str) -> String {
  let response = host.handle(Request::get("/").header(header::COOKIE, cookie).body(Bytes::new()).unwrap()).await;
  field(&body_of(response).await, "csrf_token").expect("a token on the page")
}

fn field(text: &str, name: &str) -> Option<String> {
  let start = text.find(&format!("\"{name}\":\"")).map(|i| i + name.len() + 4)?;
  let end = text[start..].find('"').map(|i| start + i)?;
  Some(text[start..end].to_owned())
}

#[tokio::test]
async fn the_login_flow_signs_a_session_in_through_the_file_provider() {
  let (host, transport) = identified();
  assert_eq!(host.report().auth, Some(("file".to_owned(), "/login".to_owned())));
  assert_eq!(
    host.report().bearer,
    vec![("shop".to_owned(), "access_token".to_owned())]
  );
  let report = host.report().to_string();
  assert!(report.contains("auth      file, login page /login"), "{report}");
  assert!(
    report.contains("bearer    shop                   access_token"),
    "{report}"
  );

  let response = host.handle(Request::get("/who").body(Bytes::new()).unwrap()).await;
  let html = body_of(response).await;
  assert!(html.contains("anonymous"), "{html}");
  assert!(!html.contains("csrf_token"), "no token before sign-in: {html}");
  assert_eq!(
    transport.last_metadata("authorization"),
    None,
    "an anonymous call carries no bearer"
  );

  let response = host
    .handle(Request::get("/auth/login?return_to=/who").body(Bytes::new()).unwrap())
    .await;
  assert_eq!(response.status(), StatusCode::SEE_OTHER);
  assert_eq!(location(&response), "/login?return_to=%2Fwho");
  let cookie = cookie_of(&response);

  let response = host
    .handle(
      Request::get("/login?return_to=%2Fwho")
        .header(header::COOKIE, &cookie)
        .body(Bytes::new())
        .unwrap(),
    )
    .await;
  assert_eq!(
    response.status(),
    StatusCode::OK,
    "the login page is the application's route"
  );

  let response = host
    .handle(
      Request::post("/auth/callback")
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Bytes::from("user=alice&password=wonder"))
        .unwrap(),
    )
    .await;
    let fixed = cookie.clone();
    let cookie = cookie_of(&response);
  assert_eq!(response.status(), StatusCode::SEE_OTHER);
  assert_eq!(location(&response), "/who");

  let response = host
    .handle(
      Request::get("/who")
        .header(header::COOKIE, &cookie)
        .body(Bytes::new())
        .unwrap(),
    )
    .await;
  let html = body_of(response).await;
  assert!(html.contains("alice"), "the loader read the identity: {html}");
  assert_eq!(
    transport.last_metadata("authorization").as_deref(),
    Some("Bearer dev-token-alice"),
    "the loader's call carried the bearer"
  );
  let token = field(&html, "csrf_token").expect("the token is a prop once signed in");
  assert!(!html.contains("dev-token-alice"), "custody never renders: {html}");
  let before = host.handle(Request::get("/who").header(header::COOKIE, &fixed).body(Bytes::new()).unwrap()).await;
  assert!(body_of(before).await.contains("anonymous"), "the id the browser held before sign-in is not the signed-in one");

  let response = host
    .handle(
      Request::post("/auth/logout")
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Bytes::from("_csrf=nope"))
        .unwrap(),
    )
    .await;
  assert_eq!(response.status(), StatusCode::FORBIDDEN);

  let response = host
    .handle(
      Request::post("/auth/logout")
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Bytes::from(format!("_csrf={token}")))
        .unwrap(),
    )
    .await;
  assert_eq!(response.status(), StatusCode::SEE_OTHER);
  assert_eq!(location(&response), "/");
  let expiring = response.headers().get(header::SET_COOKIE).unwrap().to_str().unwrap();
  assert!(
    expiring.starts_with("sf_session=;") && expiring.contains("Max-Age=0"),
    "{expiring}"
  );

  let response = host
    .handle(
      Request::get("/who")
        .header(header::COOKIE, &cookie)
        .body(Bytes::new())
        .unwrap(),
    )
    .await;
  let html = body_of(response).await;
  assert!(html.contains("anonymous"), "signed out: {html}");
}

#[tokio::test]
async fn a_wrong_password_returns_to_the_login_page_and_a_replay_is_invalid() {
  let (host, _) = identified();
  let response = host
    .handle(Request::get("/auth/login?return_to=/who").body(Bytes::new()).unwrap())
    .await;
  let cookie = cookie_of(&response);
  let callback = |body: &str| {
    Request::post("/auth/callback")
      .header(header::COOKIE, &cookie)
      .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
      .body(Bytes::from(body.to_owned()))
      .unwrap()
  };

  let response = host.handle(callback("user=alice&password=nope")).await;
  assert_eq!(response.status(), StatusCode::SEE_OTHER);
  assert_eq!(location(&response), "/login?error=denied&return_to=%2Fwho");

  let response = host.handle(callback("user=alice&password=wonder")).await;
  assert_eq!(response.status(), StatusCode::BAD_REQUEST, "the flow was consumed");

  let response = host
    .handle(
      Request::get("/login")
        .header(header::COOKIE, &cookie)
        .header(header::REFERER, "http://localhost/who?x=1")
        .body(Bytes::new())
        .unwrap(),
    )
    .await;
  assert_eq!(response.status(), StatusCode::OK);
  let response = host.handle(callback("user=alice&password=wonder")).await;
  assert_eq!(
    location(&response),
    "/who?x=1",
    "the login page reseeded the flow from the referer"
  );

  let response = host
    .handle(
      Request::get("/auth/callback?user=bob&password=builder")
        .body(Bytes::new())
        .unwrap(),
    )
    .await;
  assert_eq!(
    response.status(),
    StatusCode::BAD_REQUEST,
    "a callback with no flow in progress"
  );
}

#[tokio::test]
async fn return_to_never_leaves_the_origin_and_the_routes_are_never_prefixed() {
  let (host, _) = identified();
  for bad in ["https://evil.example/x", "//evil.example", "evil"] {
    let response = host
      .handle(
        Request::get(format!("/auth/login?return_to={bad}"))
          .body(Bytes::new())
          .unwrap(),
      )
      .await;
    assert_eq!(location(&response), "/login?return_to=%2F", "{bad}");
  }
  let response = host
    .handle(
      Request::get("/auth/login")
        .header(header::REFERER, "http://localhost/who")
        .body(Bytes::new())
        .unwrap(),
    )
    .await;
  assert_eq!(location(&response), "/login?return_to=%2Fwho");

  let response = host
    .handle(Request::get("/fr_FR/auth/login").body(Bytes::new()).unwrap())
    .await;
  assert_eq!(response.status(), StatusCode::NOT_FOUND);

  let (plain, _) = self::host();
  let response = plain
    .handle(Request::get("/auth/login").body(Bytes::new()).unwrap())
    .await;
  assert_eq!(response.status(), StatusCode::NOT_FOUND, "no section, no routes");
}

#[test]
fn the_auth_section_and_the_users_file_are_checked() {
  let dir = identified_dir("");
  let err = Host::from(dir.join("fsr.common.toml"))
    .unwrap()
    .build()
    .err()
    .expect("an empty table is an error")
    .to_string();
  assert!(err.contains("no [[users]] row"), "{err}");

  let dir = identified_dir(USERS);
  std::fs::write(
    dir.join("fsr.common.toml"),
    std::fs::read_to_string(dir.join("fsr.common.toml"))
      .unwrap()
      .replace("provider = \"file\"", "provider = \"carrier-pigeon\""),
  )
  .unwrap();
  let err = Host::from(dir.join("fsr.common.toml"))
    .err()
    .expect("an unknown provider is an error")
    .to_string();
  assert!(err.contains("auth.provider `carrier-pigeon` is not a provider"), "{err}");
}

fn formed_dir() -> PathBuf {
  let dir = app_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml"))
    .unwrap()
    .replace("ttl = \"10m\"", "ttl = \"10m\"\ncsrf = \"always\"");
  std::fs::write(dir.join("fsr.common.toml"), toml).unwrap();
  dir
}

struct ItemsTitle;

impl snapfire_fsr_runtime::Metadata for ItemsTitle {
  fn describe(
    &self,
    ctx: &snapfire_fsr_runtime::RequestCtx,
    data: &snapfire_fsr_core::Data,
  ) -> futures::future::BoxFuture<'static, Result<snapfire_fsr_runtime::Meta, snapfire_fsr_runtime::LoadError>> {
    let count = match data.get("items") {
      Some(Value::Seq(items)) => items.len(),
      _ => 0,
    };
    let who = ctx
      .session
      .identity()
      .map(|i| i.subject)
      .unwrap_or_else(|| "nobody".to_owned());
    Box::pin(async move {
      Ok(snapfire_fsr_runtime::Meta::default().title(Some(format!("{count} items for {who}"))))
    })
  }
}

fn formed() -> Arc<Host> {
  formed_over(Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a"), Value::str("b")]))))
}

fn formed_over(transport: Arc<dyn snapfire_fsr_service::Transport>) -> Arc<Host> {
  let host = Host::from(formed_dir().join("fsr.common.toml"))
    .unwrap()
    .services_over(transport)
    .action("remember", |ctx, input| async move {
      let word = match &input {
        Value::Map(map) => map.get("word").cloned().unwrap_or(Value::Null),
        _ => Value::Null,
      };
      ctx.session.insert("word", word.clone());
      Ok(word)
    })
    .action("recall", |ctx, _input| async move {
      Ok(ctx.session.get("word").unwrap_or(Value::Null))
    })
    .meta("index", Arc::new(ItemsTitle))
    .build()
    .unwrap();
  Arc::new(host)
}

/// A write is verified by where the browser says it came from, `Sec-Fetch-Site` and then `Origin`, so an anonymous visitor's form needs no token and no session; another site, a sibling subdomain included, is refused unless trusted.
#[tokio::test]
async fn a_write_is_verified_by_where_the_browser_says_it_came_from() {
  let dir = server_with("trusted_origins = [\"https://pay.example\"]");
  let host = Host::from(dir.join("fsr.common.toml"))
    .unwrap()
    .services_over(Arc::new(MockTransport::new().returns("shop.list", Value::seq(Vec::new()))))
    .action("remember", |_ctx, input| async move { Ok(input) })
    .build()
    .unwrap();
  let post = |headers: &[(&str, &str)]| {
    let mut request = Request::post("/_sf/action/remember").header(header::HOST, "localhost").header(header::CONTENT_TYPE, "application/x-www-form-urlencoded").header(header::REFERER, "http://localhost/");
    for (name, value) in headers {
      request = request.header(*name, *value);
    }
    request.body(Bytes::from("word=hi")).unwrap()
  };
  let status = |response: http::Response<snapfire_fsr_host::Body>| response.status();
  assert_eq!(status(host.handle(post(&[("sec-fetch-site", "same-origin"), ("origin", "http://localhost")])).await), StatusCode::SEE_OTHER, "an anonymous form posts with no token");
  assert_eq!(status(host.handle(post(&[("origin", "http://localhost")])).await), StatusCode::SEE_OTHER, "a browser that sends only Origin");
  assert_eq!(status(host.handle(post(&[("sec-fetch-site", "cross-site"), ("origin", "https://evil.example")])).await), StatusCode::FORBIDDEN);
  assert_eq!(status(host.handle(post(&[("sec-fetch-site", "same-site"), ("origin", "http://sub.localhost")])).await), StatusCode::FORBIDDEN, "a sibling subdomain is another site");
  assert_eq!(status(host.handle(post(&[("origin", "https://evil.example")])).await), StatusCode::FORBIDDEN);
  assert_eq!(status(host.handle(post(&[("sec-fetch-site", "cross-site"), ("origin", "https://pay.example")])).await), StatusCode::SEE_OTHER, "a trusted origin");
  let html = body_of(host.handle(Request::get("/").body(Bytes::new()).unwrap()).await).await;
  assert!(!html.contains("csrf_token"), "no token is minted unless session.csrf asks for one: {html}");
}

#[tokio::test]
async fn a_form_posts_an_action_with_its_token_and_lands_back_on_the_referer() {
  let host = formed();
  let response = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
  let cookie = cookie_of(&response);
  let html = body_of(response).await;
  let token = field(&html, "csrf_token").expect("csrf = always mints a token for an anonymous session");
  assert!(
    !cookie.is_empty(),
    "and establishes the session so the token verifies next time"
  );
  assert!(
    html.contains("<title>2 items for nobody</title>"),
    "the Rust metadata titled the document: {html}"
  );

  let form = |body: String| {
    Request::post("/_sf/action/remember")
      .header(header::COOKIE, &cookie)
      .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
      .header(header::REFERER, "http://localhost/hello/norm?from=form")
      .body(Bytes::from(body))
      .unwrap()
  };
  let response = host.handle(form("word=hi&_csrf=nope".to_owned())).await;
  assert_eq!(response.status(), StatusCode::FORBIDDEN);

  let response = host.handle(form(format!("word=hi&_csrf={token}"))).await;
  assert_eq!(response.status(), StatusCode::SEE_OTHER);
  assert_eq!(location(&response), "/hello/norm?from=form");

  let response = host
    .handle(
      Request::post("/_sf/action/recall")
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Bytes::from("null"))
        .unwrap(),
    )
    .await;
  assert_eq!(
    body_of(response).await,
    "\"hi\"",
    "the form's field reached the action as a string and the session kept it"
  );

  let response = host.handle(form(format!("word=again&_csrf={token}"))).await;
  assert_eq!(response.status(), StatusCode::FORBIDDEN, "a token verifies once");
  let token = fresh_token(&host, &cookie).await;
  let response = host.handle(form(format!("word=again&_csrf={token}"))).await;
  assert_eq!(response.status(), StatusCode::SEE_OTHER, "a fresh token from a fresh render verifies");
}

#[tokio::test]
async fn an_action_that_redirects_sends_a_form_there_and_tells_a_json_caller_where() {
  let host = Arc::new(
    Host::from(formed_dir().join("fsr.common.toml"))
      .unwrap()
      .services_over(Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![]))))
      .action("away", |ctx, _input| async move {
        ctx.redirect.set("/posts/7")?;
        Ok(Value::str("saved"))
      })
      .action("off", |ctx, _input| async move {
        ctx.redirect.set("https://elsewhere.example/")?;
        Ok(Value::Null)
      })
      .build()
      .unwrap(),
  );
  let response = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
  let cookie = cookie_of(&response);
  let token = field(&body_of(response).await, "csrf_token").unwrap();
  let form = |action: &str, token: &str| {
    Request::post(format!("/_sf/action/{action}"))
      .header(header::COOKIE, &cookie)
      .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
      .header(header::REFERER, "http://localhost/posts/new")
      .body(Bytes::from(format!("_csrf={token}")))
      .unwrap()
  };
  let response = host.handle(form("away", &token)).await;
  assert_eq!(response.status(), StatusCode::SEE_OTHER);
  assert_eq!(location(&response), "/posts/7");

  let token = fresh_token(&host, &cookie).await;
  let response = host.handle(form("away?__fragment", &token)).await;
  assert_eq!(location(&response), "/posts/7?__fragment", "a form posted from a fragment gets the fragment of where it was sent");

  let token = fresh_token(&host, &cookie).await;
  let response = host.handle(form("off", &token)).await;
  assert_eq!(response.status(), StatusCode::SEE_OTHER);
  assert_eq!(location(&response), "/posts/new", "a refused target fails the action, which lands back on its page");

  let json = |action: &str| {
    Request::post(format!("/_sf/action/{action}"))
      .header(header::COOKIE, &cookie)
      .header(header::CONTENT_TYPE, "application/json")
      .body(Bytes::from("null"))
      .unwrap()
  };
  let response = host.handle(json("away")).await;
  assert_eq!(response.status(), StatusCode::OK);
  assert_eq!(response.headers().get("x-sf-redirect").and_then(|v| v.to_str().ok()), Some("/posts/7"));
  assert_eq!(body_of(response).await, "\"saved\"");
  let response = host.handle(json("off")).await;
  assert_eq!(response.status(), StatusCode::BAD_REQUEST);
  assert!(response.headers().get("x-sf-redirect").is_none());
  assert!(body_of(response).await.contains("a path on this origin"));
}

#[tokio::test]
async fn a_payload_request_may_only_name_an_encoding_that_exists() {
  let host = formed();
  let response = host
    .handle(Request::get("/?__payload&enc=cbor").body(Bytes::new()).unwrap())
    .await;
  assert_eq!(response.status(), StatusCode::NOT_ACCEPTABLE);
  assert!(body_of(response).await.contains("unsupported payload encoding `cbor`"));
  let response = host
    .handle(Request::get("/?__payload&enc=json").body(Bytes::new()).unwrap())
    .await;
  assert_eq!(response.status(), StatusCode::OK);
  assert!(body_of(response).await.starts_with("V {\"fmt\":"));
  let response = host
    .handle(Request::get("/?enc=cbor").body(Bytes::new()).unwrap())
    .await;
  assert_eq!(response.status(), StatusCode::OK, "a document request ignores enc");

  let plain = self::host().0;
  let response = plain.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
  assert!(
    !body_of(response).await.contains("csrf_token"),
    "csrf = identified is the default"
  );
}

fn mocked_dir(responses: &str, transport: &str) -> PathBuf {
  let dir = app_dir();
  std::fs::create_dir_all(dir.join("clients")).unwrap();
  write_plan(&dir, WHO_PLAN);
  std::fs::write(dir.join("clients/shop.openapi.json"), SHOP_OPENAPI).unwrap();
  std::fs::write(dir.join("clients/shop.mock.json"), responses).unwrap();
  std::fs::write(
    dir.join("fsr.common.toml"),
    format!(
      r#"
[app]
dir = "."

[server]
listen = "127.0.0.1:0"

[document]
title = "Mocked"

[session]
key = "test-key"

[clients.shop]
transport = "{transport}"
"#
    ),
  )
  .unwrap();
  dir
}

#[tokio::test]
async fn a_mock_client_answers_from_its_responses_file_and_reaches_nothing() {
  let host = Host::from(mocked_dir(r#"{"list": ["socks", "hat"]}"#, "mock").join("fsr.common.toml"))
    .unwrap()
    .build()
    .unwrap();
  assert_eq!(
    host.report().services,
    vec![(
      "shop".to_owned(),
      "mock".to_owned(),
      "clients/shop.mock.json".to_owned()
    )]
  );
  let report = host.report().to_string();
  assert!(
    report.contains("services  shop                   mock        clients/shop.mock.json"),
    "{report}"
  );

  let response = host.handle(Request::get("/who").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::OK);
  let html = body_of(response).await;
  assert!(
    html.contains("socks") && html.contains("hat"),
    "the loader's call answered from the file: {html}"
  );
}

#[tokio::test]
async fn a_mock_response_can_be_a_failure_and_the_transport_name_is_checked() {
  let host = Host::from(
    mocked_dir(
      r#"{"list": {"$fail": {"kind": "unavailable", "message": "the shop is closed"}}}"#,
      "mock",
    )
    .join("fsr.common.toml"),
  )
  .unwrap()
  .build()
  .unwrap();
  let response = host.handle(Request::get("/who").body(Bytes::new()).unwrap()).await;
  let html = body_of(response).await;
  assert!(
    html.contains("the shop is closed"),
    "the failure reached the render: {html}"
  );

  let error = Host::from(mocked_dir("{}", "smtp").join("fsr.common.toml"))
    .err()
    .expect("an unknown transport is refused")
    .to_string();
  assert!(
    error.contains("clients.shop.transport") && error.contains("smtp"),
    "{error}"
  );
}

const IDENTITY_OPENAPI: &str = r##"{
  "openapi": "3.0.3",
  "info": { "title": "Identity", "version": "1.0.0" },
  "paths": {
    "/authenticate": { "post": { "operationId": "authenticate",
      "requestBody": { "required": true, "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Credentials" } } } },
      "responses": { "200": { "description": "signed", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Signed" } } } } } } },
    "/sessions/{id}": {
      "get": { "operationId": "getSession", "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
        "responses": { "200": { "description": "stored", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Stored" } } } } } },
      "put": { "operationId": "putSession", "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
        "requestBody": { "required": true, "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Stored" } } } },
        "responses": { "204": { "description": "stored" } } },
      "delete": { "operationId": "deleteSession", "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
        "responses": { "204": { "description": "forgotten" } } }
    }
  },
  "components": { "schemas": {
    "Credentials": { "type": "object", "required": ["user", "password"], "properties": { "user": { "type": "string" }, "password": { "type": "string" } } },
    "Signed": { "type": "object", "required": ["subject", "claims", "access_token"], "properties": { "subject": { "type": "string" }, "claims": { "type": "object", "additionalProperties": { "type": "string" } }, "access_token": { "type": "string" } } },
    "Stored": { "type": "object", "required": ["record"], "properties": { "record": { "type": "string" } } }
  } }
}"##;

/// The identity service as a transport with state: accounts and the sessions
/// the host hands it, plus the last bearer the shop saw.
#[derive(Default)]
struct IdentityService {
  sessions: parking_lot::Mutex<std::collections::HashMap<String, String>>,
  shop_bearer: parking_lot::Mutex<Option<String>>,
}

fn str_arg(args: &ValueMap, key: &str) -> String {
  match args.get(key) {
    Some(Value::Str(s)) => s.to_string(),
    other => panic!("{key} is not a string: {other:?}"),
  }
}

impl snapfire_fsr_service::Transport for IdentityService {
  fn call(
    &self,
    call: snapfire_fsr_service::Call,
  ) -> futures::future::BoxFuture<'static, Result<Value, snapfire_fsr_runtime::ServiceError>> {
    use snapfire_fsr_runtime::{FailureKind, ServiceError};
    let path = format!("{}.{}", call.service, call.method);
    let result = match path.as_str() {
      "shop.list" => {
        *self.shop_bearer.lock() = match call.metadata.get("authorization") {
          Some(Value::Str(s)) => Some(s.to_string()),
          _ => None,
        };
        Ok(Value::seq(vec![Value::str("a")]))
      }
      "identity.authenticate" => {
        if str_arg(&call.args, "user") == "alice" && str_arg(&call.args, "password") == "wonder" {
          let mut claims = ValueMap::default();
          claims.insert("role".to_owned(), Value::str("admin"));
          let mut signed = ValueMap::default();
          signed.insert("subject".to_owned(), Value::str("alice"));
          signed.insert("claims".to_owned(), Value::Map(claims));
          signed.insert("access_token".to_owned(), Value::str("svc-token-alice"));
          Ok(Value::Map(signed))
        } else {
          Err(ServiceError::new(
            FailureKind::Unauthorized,
            "identity",
            "authenticate",
            "unknown user or wrong password",
          ))
        }
      }
      "identity.getSession" => match self.sessions.lock().get(&str_arg(&call.args, "id")) {
        Some(record) => {
          let mut stored = ValueMap::default();
          stored.insert("record".to_owned(), Value::str(record.clone()));
          Ok(Value::Map(stored))
        }
        None => Err(ServiceError::new(
          FailureKind::NotFound,
          "identity",
          "getSession",
          "no such session",
        )),
      },
      "identity.putSession" => {
        self
          .sessions
          .lock()
          .insert(str_arg(&call.args, "id"), str_arg(&call.args, "record"));
        Ok(Value::Null)
      }
      "identity.deleteSession" => {
        self.sessions.lock().remove(&str_arg(&call.args, "id"));
        Ok(Value::Null)
      }
      other => Err(ServiceError::new(
        FailureKind::Internal,
        call.service.clone(),
        call.method.clone(),
        format!("unexpected {other}"),
      )),
    };
    Box::pin(futures::future::ready(result))
  }
}

fn remote_dir() -> PathBuf {
  let dir = app_dir();
  std::fs::create_dir_all(dir.join("clients")).unwrap();
  write_plan(&dir, WHO_PLAN);
  std::fs::write(dir.join("clients/shop.openapi.json"), SHOP_OPENAPI).unwrap();
  std::fs::write(dir.join("clients/identity.openapi.json"), IDENTITY_OPENAPI).unwrap();
  std::fs::write(
    dir.join("fsr.common.toml"),
    r#"
[app]
dir = "."

[server]
listen = "127.0.0.1:0"

[document]
title = "Remote"

[session]
key = "test-key"
csrf = "identified"
store = "service"
client = "identity"

[auth]
provider = "service"
client = "identity"
login = "/login"

[clients.shop]
base_url = "http://127.0.0.1:1"
bearer = true

[clients.identity]
base_url = "http://127.0.0.1:1"
"#,
  )
  .unwrap();
  dir
}

#[tokio::test]
async fn sessions_and_sign_in_live_behind_the_identity_client() {
  let identity = Arc::new(IdentityService::default());
  let host = Host::from(remote_dir().join("fsr.common.toml"))
    .unwrap()
    .services_over(identity.clone())
    .build()
    .unwrap();
  let report = host.report().to_string();
  assert!(report.contains("session   service via identity"), "{report}");
  assert!(
    report.contains("auth      service via identity, login page /login"),
    "{report}"
  );

  let response = host
    .handle(Request::get("/auth/login?return_to=/who").body(Bytes::new()).unwrap())
    .await;
  assert_eq!(response.status(), StatusCode::SEE_OTHER);
  let cookie = cookie_of(&response);
  assert_eq!(
    identity.sessions.lock().len(),
    1,
    "the flow state was stored through putSession"
  );

  let response = host
    .handle(
      Request::post("/auth/callback")
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Bytes::from("user=alice&password=nope"))
        .unwrap(),
    )
    .await;
  assert_eq!(
    location(&response),
    "/login?error=denied&return_to=%2Fwho",
    "the service's 401 is a denial"
  );

  let response = host
    .handle(
      Request::get("/login?return_to=%2Fwho")
        .header(header::COOKIE, &cookie)
        .body(Bytes::new())
        .unwrap(),
    )
    .await;
  assert_eq!(response.status(), StatusCode::OK);
  let response = host
    .handle(
      Request::post("/auth/callback")
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Bytes::from("user=alice&password=wonder"))
        .unwrap(),
    )
    .await;
    let cookie = cookie_of(&response);
  assert_eq!(location(&response), "/who");
  let stored = identity
    .sessions
    .lock()
    .values()
    .next()
    .cloned()
    .expect("the session is in the service");
  assert!(
    stored.contains("\"alice\"") && stored.contains("svc-token-alice"),
    "identity and custody travel in the record: {stored}"
  );

  let response = host
    .handle(
      Request::get("/who")
        .header(header::COOKIE, &cookie)
        .body(Bytes::new())
        .unwrap(),
    )
    .await;
  let html = body_of(response).await;
  assert!(
    html.contains("alice"),
    "the loader read the identity the service holds: {html}"
  );
  assert_eq!(
    identity.shop_bearer.lock().as_deref(),
    Some("Bearer svc-token-alice"),
    "the token the service issued rides the shop call"
  );
  let token = field(&html, "csrf_token").expect("a token once signed in");

  let response = host
    .handle(
      Request::post("/auth/logout")
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Bytes::from(format!("_csrf={token}")))
        .unwrap(),
    )
    .await;
  assert_eq!(response.status(), StatusCode::SEE_OTHER);
  assert_eq!(
    identity.sessions.lock().len(),
    0,
    "logout deleted the session in the service"
  );
}

#[test]
fn a_service_store_or_provider_needs_a_client_that_exists() {
  let dir = remote_dir();
  let text = std::fs::read_to_string(dir.join("fsr.common.toml"))
    .unwrap()
    .replace("client = \"identity\"\n\n[auth]", "client = \"vault\"\n\n[auth]");
  std::fs::write(dir.join("fsr.common.toml"), text).unwrap();
  let error = Host::from(dir.join("fsr.common.toml"))
    .err()
    .expect("a client that is not declared is refused")
    .to_string();
  assert!(error.contains("session.client") && error.contains("vault"), "{error}");
}

const CACHED_OPENAPI: &str = r##"{
  "openapi": "3.0.3",
  "info": { "title": "Shop", "version": "1.0.0" },
  "paths": {
    "/list": { "get": { "operationId": "list", "x-sf-cache": { "ttl": "1m", "tags": ["items"], "scope": "shared" },
      "responses": { "200": { "description": "the items", "content": { "application/json": { "schema": { "type": "array", "items": { "type": "string" } } } } } } } },
    "/add": { "post": { "operationId": "add", "x-sf-writes": ["items"], "responses": { "204": { "description": "added" } } } }
  }
}"##;

fn cached_dir() -> PathBuf {
  let dir = app_dir();
  std::fs::create_dir_all(dir.join("clients")).unwrap();
  write_plan(&dir, WHO_PLAN);
  std::fs::write(dir.join("clients/shop.openapi.json"), CACHED_OPENAPI).unwrap();
  std::fs::write(
    dir.join("fsr.common.toml"),
    r#"
[app]
dir = "."

[server]
listen = "127.0.0.1:0"

[document]
title = "Cached"

[session]
key = "test-key"

[cache]
capacity = 100
ttl = "1m"

[cache.data]
capacity = 50

[clients.shop]
base_url = "http://127.0.0.1:1"
"#,
  )
  .unwrap();
  dir
}

#[tokio::test]
async fn a_cached_method_answers_renders_from_memory_until_a_write_or_a_drop() {
  let transport = Arc::new(
    Recording::over(MockTransport::new()
      .returns("shop.list", Value::seq(vec![Value::str("socks")]))
      .returns("shop.add", Value::Null)),
  );
  let host = Host::from(cached_dir().join("fsr.common.toml"))
    .unwrap()
    .services_over(transport.clone())
    .build()
    .unwrap();
  let report = host.report().to_string();
  assert!(
    report.contains("cached    shop.list              ttl 1m shared [items]"),
    "{report}"
  );
  assert!(report.contains("writes    shop.add               [items]"), "{report}");

  let list_calls = || transport.calls().iter().filter(|(p, _, _)| p == "shop.list").count();
  for _ in 0..2 {
    let response = host.handle(Request::get("/who").body(Bytes::new()).unwrap()).await;
    assert!(body_of(response).await.contains("socks"));
  }
  assert_eq!(list_calls(), 1, "the second render read the entry");

  host.invalidate_tags(["items"]);
  host.handle(Request::get("/who").body(Bytes::new()).unwrap()).await;
  assert_eq!(list_calls(), 2, "an out-of-band drop");

  host
    .services()
    .bind_anonymous()
    .call("shop", "add", ValueMap::default())
    .await
    .unwrap();
  host.handle(Request::get("/who").body(Bytes::new()).unwrap()).await;
  assert_eq!(list_calls(), 3, "a write dropped the tag it names");
}

#[test]
fn without_cache_data_no_method_is_cached_whatever_the_contract_says() {
  let dir = cached_dir();
  let text = std::fs::read_to_string(dir.join("fsr.common.toml"))
    .unwrap()
    .replace("[cache.data]\ncapacity = 50\n", "");
  std::fs::write(dir.join("fsr.common.toml"), text).unwrap();
  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("socks")])));
  let host = Host::from(dir.join("fsr.common.toml"))
    .unwrap()
    .services_over(transport.clone())
    .build()
    .unwrap();
  assert!(host.report().cached.is_empty());
  assert!(host.services().data_cache().is_none());
}

#[tokio::test]
async fn a_reload_swaps_the_tables_in_place_and_keeps_the_sessions() {
  let dir = app_dir();
  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
  let reload_from = dir.clone();
  let reload_with = transport.clone();
  let host = Host::from(dir.join("fsr.common.toml"))
    .unwrap()
    .services_over(transport.clone())
    .reloader(move || Host::from(reload_from.join("fsr.common.toml")).map(|b| b.services_over(reload_with.clone())))
    .build()
    .unwrap();

  let response = host
    .handle(
      Request::post("/_sf/action/index.bump")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Bytes::from(r#"{"by": 2}"#))
        .unwrap(),
    )
    .await;
  let cookie = response
    .headers()
    .get(header::SET_COOKIE)
    .unwrap()
    .to_str()
    .unwrap()
    .split(';')
    .next()
    .unwrap()
    .to_owned();
  let html = host
    .render_to_string("/hello/x?from=y", RenderMode::Html, SessionCell::default())
    .await
    .unwrap();
  assert!(
    html.contains("hi x via y") && html.contains("<title>Test &lt;app&gt;</title>"),
    "{html}"
  );

  write_plan(&dir, &PLAN.replace("\"hi \"", "\"hey \""));
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), toml.replace("Test <app>", "Reloaded")).unwrap();
  let response = host
    .handle(Request::post("/__fsr/reload").body(Bytes::new()).unwrap())
    .await;
  let status = response.status();
  let printed = body_of(response).await;
  assert_eq!(status, StatusCode::OK, "{printed}");
  assert!(
    printed.contains("lowered"),
    "the reload answers with the new report: {printed}"
  );

  let html = host
    .render_to_string("/hello/x?from=y", RenderMode::Html, SessionCell::default())
    .await
    .unwrap();
  assert!(
    html.contains("hey x via y") && html.contains("<title>Reloaded</title>"),
    "the new plan and head serve: {html}"
  );
  let response = host
    .handle(
      Request::post("/_sf/action/index.bump")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, &cookie)
        .body(Bytes::from(r#"{"by": 3}"#))
        .unwrap(),
    )
    .await;
  assert_eq!(body_of(response).await, "5", "the session outlived the reload");

  std::fs::write(dir.join("fsr.common.toml"), toml.replace("ttl = \"10m\"", "ttl = \"11m\"")).unwrap();
  let refused = host.reload().unwrap_err().to_string();
  assert!(
    refused.contains("`session`") && refused.contains("restart"),
    "{refused}"
  );
  let html = host
    .render_to_string("/hello/x?from=y", RenderMode::Html, SessionCell::default())
    .await
    .unwrap();
  assert!(
    html.contains("hey x via y"),
    "a refused reload leaves the tables alone: {html}"
  );

  let (plain, _) = self::host();
  plain.reload().unwrap_or_else(|e| panic!("a host given services reloads without a reloader: {e}"));
}

/// The route trims a trailing slash off the public path and the entry has to
/// put one back, so a build written either way yields the same URL. Everything
/// snapfirec writes ends in a slash; `fsr build --public-path` does not.
#[test]
fn the_inferred_entry_is_a_url_under_the_route_however_the_public_path_is_written() {
  for public_path in ["/static/js/app/", "/static/js/app"] {
    let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-host-entry-{}-{}", std::process::id(), rand_suffix()));
    std::fs::create_dir_all(dir.join("generated/contracts")).unwrap();
    std::fs::create_dir_all(dir.join("dist/src")).unwrap();
    write_plan(&dir, PLAN);
    std::fs::write(dir.join("dist/src/main.js"), "boot()").unwrap();
    std::fs::write(
      dir.join("dist/.snapfire-build.json"),
      format!(r#"{{"version":1,"entries":["src/main.js"],"publicPath":"{public_path}","outputs":[],"graph":{{}}}}"#),
    )
    .unwrap();
    std::fs::write(
      dir.join("fsr.common.toml"),
      "[app]\ndir = \".\"\n[server]\nlisten = \"127.0.0.1:0\"\n[document]\ntitle = \"t\"\n[session]\nkey = \"k\"\n",
    )
    .unwrap();

    let config = snapfire_fsr_host::config::Config::load(&dir).unwrap();
    assert_eq!(
      config.document.entry.as_deref(),
      Some("/static/js/app/src/main.js"),
      "public path {public_path}"
    );
    assert!(
      config.statics.iter().any(|s| s.route == "/static/js/app" && s.dir == "dist"),
      "public path {public_path}: {:?}",
      config.statics
    );
    std::fs::remove_dir_all(&dir).ok();
  }
}

#[test]
fn a_bundle_carrying_a_server_module_refuses_to_start() {
  let dir = app_dir();
  std::fs::create_dir_all(dir.join("dist")).unwrap();
  let build = |facts: &str| {
    std::fs::write(dir.join("dist/.snapfire-build.json"), facts).unwrap();
    Host::from(dir.join("fsr.common.toml"))
      .and_then(|b| b.build())
      .map(|_| ())
      .map_err(|e| e.to_string())
  };
  let leaked =
    build(r#"{"outputs": ["routes/index/page.js", "routes/index/page.loader.js"], "graph": {}}"#).unwrap_err();
  assert!(
    leaked
      .contains("server modules in the bundle: routes/index/page.loader.js is a loader, routes/index/page.loader.ts"),
    "{leaked}"
  );
  let imported =
    build(r#"{"outputs": ["routes/index/page.js"], "graph": {"routes/index/page.js": ["routes/index/actions.js"]}}"#)
      .unwrap_err();
  assert!(
    imported.contains("routes/index/page.js imports routes/index/actions.js"),
    "{imported}"
  );
  build(r#"{"outputs": ["routes/index/page.js"], "graph": {"routes/index/page.js": []}}"#).unwrap();
}

fn site_dir() -> PathBuf {
  let dir = app_dir();
  let manifest = snapfire_fsr_plan::Manifest::from_text(PLAN)
    .unwrap()
    .namespaced("shop", "/shop", "shell#document");
  write_manifest(&dir, &manifest);
  let contract = snapfire_fsr_service::Contract::from_json(CONTRACT)
    .unwrap()
    .namespaced("shop");
  std::fs::write(dir.join("generated/contracts/shop.json"), contract.to_json()).unwrap();
  std::fs::create_dir_all(dir.join("styles")).unwrap();
  std::fs::write(dir.join("styles/site.css"), "body{}").unwrap();
  std::fs::create_dir_all(dir.join("vendor/react")).unwrap();
  std::fs::write(dir.join("vendor/react/react.js"), "react").unwrap();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(
    dir.join("fsr.common.toml"),
    toml + "\n[site]\nname = \"shop\"\nat = \"/shop\"\n",
  )
  .unwrap();
  dir
}

#[tokio::test]
async fn a_site_serves_standalone_under_its_prefix_with_its_ids_prefixed() {
  let dir = site_dir();
  let transport = Arc::new(Recording::over(MockTransport::new().returns("shop:shop.list", Value::seq(vec![Value::str("a")]))));
  let host = Host::from(dir.join("fsr.common.toml"))
    .unwrap()
    .services_over(transport.clone())
    .build()
    .unwrap();
  let report = host.report().to_string();
  assert!(report.contains("site      shop                   at /shop"), "{report}");
  assert!(report.contains("/shop/static/css"), "{report}");
  assert!(report.contains("/shop/static/js/vendor"), "the inferred vendor root sits under the prefix: {report}");
  assert!(
    report.contains("/shop/hello/{name}") && report.contains("shop:index.bump"),
    "{report}"
  );

  let html = host
    .render_to_string("/shop/", RenderMode::Html, SessionCell::default())
    .await
    .unwrap();
  assert!(
    html.contains("data-sf-module=\"shop:routes/index/page.tsx#default\"") && html.contains("\"a\""),
    "{html}"
  );
  assert!(html.contains("href=\"/shop/static/css/site.css\""), "{html}");
  assert_eq!(transport.calls().len(), 1, "the body called the prefixed client");
  let html = host
    .render_to_string("/shop/hello/x?from=y", RenderMode::Html, SessionCell::default())
    .await
    .unwrap();
  assert!(html.contains("hi x via y"), "{html}");
  assert!(
    host
      .render_to_string("/hello/x", RenderMode::Html, SessionCell::default())
      .await
      .is_err(),
    "nothing serves outside the prefix"
  );

  let response = host
    .handle(
      Request::post("/_sf/action/shop:index.bump")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Bytes::from(r#"{"by": 2}"#))
        .unwrap(),
    )
    .await;
  assert_eq!(response.status(), StatusCode::OK, "{}", body_of(response).await);
}

/// A site whose `[site] shell` names a shell tree holding `app/vendor/`.
fn site_over_shell() -> PathBuf {
  let dir = site_dir();
  std::fs::create_dir_all(dir.join("shell/app/generated")).unwrap();
  std::fs::write(dir.join("shell/app/generated/shell.json"), r#"{"version":1,"store":{},"imports":{},"frameworks":{}}"#).unwrap();
  std::fs::create_dir_all(dir.join("shell/app/vendor/react")).unwrap();
  std::fs::write(dir.join("shell/app/vendor/react/react.bundle.mjs"), "shell react").unwrap();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), toml + "shell = \"shell/app/generated/shell.json\"\n").unwrap();
  dir
}

#[tokio::test]
async fn a_site_running_alone_serves_the_shell_vendor_tree() {
  let dir = site_over_shell();
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().services_over(Arc::new(MockTransport::new())).build().unwrap();
  let report = host.report().to_string();
  assert!(report.contains("static /static/js/vendor from the shell's vendor/"), "{report}");

  let response = host.handle(Request::get("/static/js/vendor/react/react.bundle.mjs").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::OK);
  assert_eq!(body_of(response).await, "shell react");
  let response = host.handle(Request::get("/shop/static/js/vendor/react/react.js").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::OK, "the site's own vendor root stays under its prefix");
}

#[tokio::test]
async fn a_mounted_site_never_carries_the_shell_vendor_tree() {
  let site = site_over_shell();
  let host = shell_with(&site);
  let response = host.handle(Request::get("/static/js/vendor/react/react.bundle.mjs").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::NOT_FOUND, "the shell serves its own vendor tree, never the one a site names");
}

#[test]
fn a_bad_site_section_refuses_to_start() {
  let dir = site_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), toml.replace("at = \"/shop\"", "at = \"shop/\"")).unwrap();
  let e = Host::from(dir.join("fsr.common.toml")).map(|_| ()).unwrap_err().to_string();
  assert!(e.contains("site.at"), "{e}");
  std::fs::write(dir.join("fsr.common.toml"), toml.replace("name = \"shop\"", "name = \"Shop\"")).unwrap();
  let e = Host::from(dir.join("fsr.common.toml")).map(|_| ()).unwrap_err().to_string();
  assert!(e.contains("site.name"), "{e}");
}

const SITE_MIDDLEWARE: &str = r#"(let r (next undefined)) (set r (response-header-set r "set" "x-site" "shop")) (ret r)"#;

/// What a middleware that goes on to the route answers once it has added `headers` to the route's response.
async fn route_with(ctx: snapfire_fsr_runtime::RequestCtx, headers: Vec<(&'static str, String)>) -> Result<Value, snapfire_fsr_runtime::ActionError> {
  let next = ctx.next.clone().expect("next in a middleware's context");
  let answered = next.call(Value::Null).await?;
  let mut response = snapfire_fsr_runtime::HttpResponse::from_value(&answered).expect("a response").expect("a response's fields");
  for (name, value) in headers {
    response.headers.push((name.to_owned(), value));
  }
  Ok(response.to_value())
}

const SHELL_LAYOUT: &str = r#"(component routes/layout.tsx#default
  (owner react)
  (render (el main ((class "shell")) (el header () "the shell") (slot content))))"#;

/// A shell over the fixture whose root layout renders in Rust, so a mounted
/// site's pages land inside it.
fn shell_dir() -> PathBuf {
  let dir = app_dir();
  let mut plan = read_plan(&dir);
  plan.components = vec![component(SHELL_LAYOUT)];
  write_manifest(&dir, &plan);
  dir
}

fn shell_with(site: &std::path::Path) -> Arc<Host> {
  let transport = Arc::new(
    MockTransport::new()
      .returns("shop.list", Value::seq(vec![Value::str("a")]))
      .returns("shop:shop.list", Value::seq(vec![Value::str("b")])),
  );
  let mount = snapfire_fsr_host::Mount::new("shop", "dev", "deadbeef", false, snapfire_fsr_host::Loader::at(site).load().unwrap());
  let host = Host::from(shell_dir().join("fsr.common.toml"))
    .unwrap()
    .services_over(transport)
    .middleware(|ctx, input| async move {
      let site = match &input {
        Value::Map(map) => match map.get("site") {
          Some(Value::Str(name)) => name.to_string(),
          _ => "none".to_owned(),
        },
        _ => "none".to_owned(),
      };
      route_with(ctx, vec![("x-shell", site)]).await
    })
    .mount(mount)
    .build()
    .unwrap();
  Arc::new(host)
}

#[tokio::test]
async fn a_mounted_site_serves_under_the_shells_root_layout_with_its_own_middleware_head_and_clients() {
  let site = site_dir();
  let mut plan = read_plan(&site);
  plan.middleware = Some(body(SITE_MIDDLEWARE));
  write_manifest(&site, &plan);
  let toml = std::fs::read_to_string(site.join("fsr.common.toml")).unwrap();
  std::fs::write(
    site.join("fsr.common.toml"),
    toml.replace(
      "entry = \"/static/app.js\"",
      "entry = \"/shop/static/js/app/src/main.js\"",
    ),
  )
  .unwrap();
  let host = shell_with(&site);

  let report = host.report().to_string();
  assert!(
    report.contains("sites     shop                   at /shop from") && report.contains("dev deadbeef"),
    "{report}"
  );
  assert!(report.contains("ignored [static /static, session]"), "{report}");
  assert!(
    report.contains("/shop/hello/{name}")
      && report.contains("shop:index")
      && report.contains("static    /static")
      && report.contains("/shop/static/css"),
    "{report}"
  );

  let response = host.handle(Request::get("/shop/").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::OK);
  assert_eq!(
    response.headers().get("x-shell").unwrap(),
    "shop",
    "the shell's middleware saw the site"
  );
  assert_eq!(
    response.headers().get("x-site").unwrap(),
    "shop",
    "the site's middleware ran after it"
  );
  let html = body_of(response).await;
  assert!(
    html.contains("<header>the shell</header>"),
    "the shell's root layout wraps the site: {html}"
  );
  assert!(
    html.contains("data-sf-module=\"shop:routes/index/page.tsx#default\"") && html.contains("\"b\""),
    "the site's page rendered inside it through its own client: {html}"
  );
  assert!(
    html.contains("<link rel=\"stylesheet\" data-sf-css=\"\" href=\"/shop/static/css/site.css\">")
      && html.contains("<script type=\"module\" src=\"/shop/static/js/app/src/main.js\"></script>"),
    "{html}"
  );
  let (before, after) = html.split_once("<title>").expect("a title");
  assert!(
    !before.contains("/shop/static/css/site.css") && after.contains("/shop/static/css/site.css"),
    "the site's stylesheet comes after the document's own, so its rules win: {html}"
  );

  let response = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.headers().get("x-shell").unwrap(), "none");
  assert!(
    response.headers().get("x-site").is_none(),
    "the site's middleware stays under its prefix"
  );
  let html = body_of(response).await;
  assert!(
    !html.contains("/shop/static/js/app/src/main.js") && html.contains("\"a\""),
    "the shell's page renders through the shell's client: {html}"
  );

  let payload = body_of(
    host
      .handle(
        Request::get("/shop/hello/x?from=y&__payload")
          .body(Bytes::new())
          .unwrap(),
      )
      .await,
  )
  .await;
  assert!(
    payload.contains("E \"/shop/static/js/app/src/main.js\"") && payload.contains("hi x via y"),
    "{payload}"
  );
  let payload = body_of(
    host
      .handle(Request::get("/hello/x?from=y&__payload").body(Bytes::new()).unwrap())
      .await,
  )
  .await;
  assert!(!payload.contains("\nE "), "{payload}");

  let response = host
    .handle(Request::get("/shop/static/css/site.css").body(Bytes::new()).unwrap())
    .await;
  assert_eq!(
    response.status(),
    StatusCode::OK,
    "the site's stylesheet is served under its prefix"
  );
  let response = host
    .handle(
      Request::post("/_sf/action/shop:index.bump")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Bytes::from(r#"{"by": 4}"#))
        .unwrap(),
    )
    .await;
  assert_eq!(
    body_of(response).await,
    "4",
    "the site's action runs under its prefixed id"
  );
  let status = body_of(
    host
      .handle(Request::get("/__fsr/sites").body(Bytes::new()).unwrap())
      .await,
  )
  .await;
  assert!(
    status.contains("\"name\":\"shop\"") && status.contains("\"hash\":\"deadbeef\""),
    "{status}"
  );
}

#[tokio::test]
async fn a_mounted_sites_middleware_reads_the_constants_its_plan_declares() {
  let site = site_dir();
  let mut plan = read_plan(&site);
  plan.middleware = Some(body(&SITE_MIDDLEWARE.replace(r#""shop""#, "(const src/moved.ts#WHERE)")));
  plan.consts = [("src/moved.ts#WHERE".to_owned(), expr(r#""moved""#))].into_iter().collect();
  write_manifest(&site, &plan);
  let host = shell_with(&site);

  let response = host.handle(Request::get("/shop/").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::OK, "{}", body_of(response).await);
  assert_eq!(response.headers().get("x-site").unwrap(), "moved");
}

#[test]
fn a_mount_is_refused_when_its_name_differs_it_carries_engine_rows_or_the_shell_is_a_site() {
  let site = site_dir();
  let mount = snapfire_fsr_host::Mount::new("billing", "dev", "-", false, snapfire_fsr_host::Loader::at(&site).load().unwrap());
  let e = Host::from(app_dir().join("fsr.common.toml"))
    .unwrap()
    .mount(mount)
    .build()
    .map(|_| ())
    .unwrap_err()
    .to_string();
  assert!(e.contains("site `billing`") && e.contains("is the site `shop`"), "{e}");

  let mut plan = read_plan(&site);
  plan.sources[0].owner = snapfire_fsr_plan::RowOwner::Engine;
  plan.sources[0].export = Some("load".to_owned());
  write_manifest(&site, &plan);
  let mount = snapfire_fsr_host::Mount::new("shop", "dev", "-", false, snapfire_fsr_host::Loader::at(&site).load().unwrap());
  let e = Host::from(app_dir().join("fsr.common.toml"))
    .unwrap()
    .mount(mount)
    .build()
    .map(|_| ())
    .unwrap_err()
    .to_string();
  assert!(e.contains("engine-owned rows shop:index"), "{e}");

  let shell = app_dir();
  let toml = std::fs::read_to_string(shell.join("fsr.common.toml")).unwrap();
  std::fs::write(
    shell.join("fsr.common.toml"),
    toml + "\n[sites]\nroot = \"sites\"\n[sites.shop]\nartifact = \"shop@1\"\n[site]\nname = \"x\"\nat = \"/x\"\n",
  )
  .unwrap();
  let e = Host::from(shell.join("fsr.common.toml")).map(|_| ()).unwrap_err().to_string();
  assert!(e.contains("cannot mount sites"), "{e}");
}

const FILES_PLAN: &str = r#"(plan 2)
(route /
  (node 0 shell#document (slot content (node 1 routes/index/page.tsx#default (source index)))))
(route /secret
  (node 0 shell#document (slot content (node 1 routes/index/page.tsx#default (source secret)))))
(source index
  lowered
  (module routes/index/page.loader.ts)
  (body (ret (obj (text (ext file read "content/a.md"))))))
(source secret
  lowered
  (module routes/secret/page.loader.ts)
  (body (ret (obj (text (ext file read "fsr.common.toml"))))))
"#;

#[tokio::test]
async fn a_loader_reads_a_file_under_the_configured_roots_relative_to_the_app_and_nothing_outside() {
  let dir = app_dir_with("\n[files]\nroots = [\"content\"]\n");
  write_plan(&dir, FILES_PLAN);
  std::fs::create_dir_all(dir.join("content")).unwrap();
  std::fs::write(dir.join("content/a.md"), "# From the content root").unwrap();
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().build().unwrap();
  let read = host.render_to_string("/", RenderMode::Payload, SessionCell::default()).await.unwrap();
  assert!(read.contains("# From the content root"), "{read}");
  let refused = host.render_to_string("/secret", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(refused.contains("[files] roots") && !refused.contains("test-key"), "{refused}");
  assert!(!refused.contains(&dir.to_string_lossy().into_owned()), "the page names the path as the body wrote it, not where the host keeps it: {refused}");

  let unconfigured = app_dir();
  write_plan(&unconfigured, FILES_PLAN);
  let host = Host::from(unconfigured.join("fsr.common.toml")).unwrap().build().unwrap();
  let refused = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(refused.contains("no `[files] roots`"), "{refused}");
}

const EXT_PLAN: &str = r#"(plan 2)
(route /
  (node 0 shell#document (slot content (node 1 routes/index/page.tsx#default (source index)))))
(source index
  lowered
  (module routes/index/page.loader.ts)
  (body (ret (obj (label (ext fmt pretty 1234.5)) (n (ext intl number 1234.5))))))
"#;

#[tokio::test]
async fn a_registered_native_pair_answers_a_lowered_body_and_an_unregistered_one_refuses_to_build() {
  let dir = app_dir();
  write_plan(&dir, EXT_PLAN);
  let err = Host::from(dir.join("fsr.common.toml"))
    .unwrap()
    .build()
    .err()
    .map(|e| e.to_string())
    .unwrap_or_default();
  assert!(
    err.contains("`index` calls extension `fmt.pretty`, which nothing registers"),
    "{err}"
  );

  let host = Host::from(dir.join("fsr.common.toml"))
    .unwrap()
    .extension("fmt.pretty", snapfire_fsr_ir::Reach::Render, |ambient, args| {
      Ok(Value::str(format!("{}:{}", ambient.bcp47(), args.len())))
    })
    .build()
    .unwrap();
  let payload = host
    .render_to_string("/", RenderMode::Payload, SessionCell::default())
    .await
    .unwrap();
  assert!(
    payload.contains("en:1"),
    "the pair ran under the default locale: {payload}"
  );
  assert!(
    payload.contains("1,234.5"),
    "the standard library is there too: {payload}"
  );
  assert_eq!(host.report().extensions, vec!["fmt.pretty".to_owned()]);
  assert!(
    host
      .report()
      .to_string()
      .contains("natives   fmt.pretty             rust"),
    "{}",
    host.report()
  );
}

#[tokio::test]
async fn a_keyed_title_and_template_read_the_catalog_of_the_request_locale() {
  let dir = app_dir();
  compiled_catalogs(&dir, &[("en", &[("document.title", "Shop"), ("document.template", "{page} · {title}")]), ("fr", &[("document.title", "Boutique"), ("document.template", "{title} : {page}")])]);
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml"))
    .unwrap()
    .replace(
      "title = \"Test <app>\"",
      "title = { key = \"document.title\", default = \"Test <app>\" }\ntitle_template = { key = \"document.template\", default = \"{page} - {title}\" }",
    )
    .replace("[session]", "[locales]\nsupported = [\"en\", \"fr\", \"de\"]\ndefault = \"en\"\n\n[session]");
  std::fs::write(dir.join("fsr.common.toml"), toml).unwrap();
  write_plan(
    &dir,
    r#"(plan 2)
(route /
  (node 0 shell#document (slot content (node 1 routes/index/page.tsx#default (source index)))))
(route /named
  (node 2 shell#document (slot content (node 3 routes/index/page.tsx#default (source named)))))
(route /bare
  (node 4 shell#document (slot content (node 5 routes/index/page.tsx#default (source bare)))))
(source index lowered (module routes/index/page.loader.ts) (body (ret (obj))))
(source named
  lowered
  (module routes/named/page.loader.ts)
  (body (ret (obj)))
  (meta (ret (obj (title "Nozzle")))))
(source bare
  lowered
  (module routes/bare/page.loader.ts)
  (body (ret (obj)))
  (meta (ret (obj (title "Sign in") (absolute #t)))))
"#,
  );
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().build().unwrap();
  let render = |path: &'static str| async { host.render_to_string(path, RenderMode::Html, SessionCell::default()).await.unwrap() };
  assert!(render("/").await.contains("<title>Shop</title>"), "the key under the default locale");
  assert!(render("/fr/").await.contains("<title>Boutique</title>"), "the key under the request's locale");
  assert!(render("/de/").await.contains("<title>Shop</title>"), "a locale without a catalog reads the default locale's");
  assert!(render("/named").await.contains("<title>Nozzle · Shop</title>"), "the template under the default locale");
  assert!(render("/fr/named").await.contains("<title>Boutique : Nozzle</title>"), "the template under the request's locale");
  assert!(render("/bare").await.contains("<title>Sign in</title>"), "an absolute title is written as given");
  assert!(render("/fr/bare").await.contains("<title>Sign in</title>"));
  let payload = host.render_to_string("/fr/named", RenderMode::Payload, SessionCell::default()).await.unwrap();
  assert!(payload.contains("\nH {\"title\":\"Boutique : Nozzle\","), "the payload carries the title as the document shows it: {payload}");

  std::fs::remove_file(dir.join(snapfire_fsr_host::locale::MESSAGES_FILE)).unwrap();
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().build().unwrap();
  let html = host.render_to_string("/named", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(html.contains("<title>Nozzle - Test &lt;app&gt;</title>"), "without catalogs both keys fall back to their literals: {html}");
}

/// REQUESTS 11.141.
#[tokio::test]
async fn a_document_carries_the_messages_the_browser_names_and_the_host_reads_them_all() {
  const ROUTE: &str = r#"(plan 2)
(route /
  (node 0 shell#document (slot content (node 1 routes/index/page.tsx#default (source index)))))
(source index
  lowered
  (module routes/index/page.loader.ts)
  (body
    (ret
      (obj
        (hi (ext i18n t "hello.world" (obj (name "Norm"))))
        (n (ext i18n t "server.only"))))))
"#;
  let messages: &[(&str, &str)] = &[("hello.world", "Hello {name}"), ("server.only", "Only the server writes this"), ("button.save", "Save")];
  let dir = app_dir();
  compiled_catalogs_carrying(&dir, &[("en", messages)], Some(&["button.save"]));
  write_plan(&dir, ROUTE);
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().build().unwrap();
  let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(html.contains("<script type=\"application/json\" data-sf-i18n=\"en\">{\"button.save\":\"Save\"}</script>"), "the document carries the one message the browser's code names: {html}");
  assert!(html.contains("Hello Norm") && html.contains("Only the server writes this"), "the host reads every message: {html}");
  let payload = host.render_to_string("/", RenderMode::Payload, SessionCell::default()).await.unwrap();
  assert!(payload.contains("\nD {\"button.save\":\"Save\"}"), "{payload}");

  let dir = app_dir();
  compiled_catalogs_carrying(&dir, &[("en", messages)], Some(&[]));
  write_plan(&dir, ROUTE);
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().build().unwrap();
  let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(!html.contains("data-sf-i18n") && html.contains("Hello Norm"), "no browser code names a message, so the document carries none: {html}");
  let payload = host.render_to_string("/", RenderMode::Payload, SessionCell::default()).await.unwrap();
  assert!(!payload.contains("\nD "), "{payload}");
}

#[tokio::test]
async fn catalogs_under_locales_reach_the_document_the_payload_and_t() {
  let dir = app_dir();
  compiled_catalogs(&dir, &[("en", &[("hello.world", "Hello {name}"), ("hello.num", "3"), ("items", "{count, plural, one {# item} other {# items}}")])]);
  write_plan(
    &dir,
    r#"(plan 2)
(route /
  (node 0 shell#document (slot content (node 1 routes/index/page.tsx#default (source index)))))
(source index
  lowered
  (module routes/index/page.loader.ts)
  (body
    (ret
      (obj
        (hi (ext i18n t "hello.world" (obj (name "Norm"))))
        (n (ext i18n t "items" (obj (count 2.0))))))))
"#,
  );
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().build().unwrap();
  assert_eq!(host.report().catalogs, vec![("en".to_owned(), 3)]);
  assert!(
    host.report().to_string().contains("catalogs  en 3 keys"),
    "{}",
    host.report()
  );
  assert_eq!(host.catalogs().unwrap().text("en", "hello.num").as_deref(), Some("3"));

  let html = host
    .render_to_string("/", RenderMode::Html, SessionCell::default())
    .await
    .unwrap();
  assert!(html.contains("<script type=\"application/json\" data-sf-i18n=\"en\">{\"hello.num\":\"3\",\"hello.world\":[\"Hello \",[\"a\",\"name\"]],\"items\":[[\"p\",\"count\","), "the document carries each message in parts: {html}");
  assert!(
    html.contains("Hello Norm") && html.contains("2 items"),
    "t ran in the loader: {html}"
  );

  let payload = host
    .render_to_string("/", RenderMode::Payload, SessionCell::default())
    .await
    .unwrap();
  assert!(
    payload.contains("\nD {\"hello.num\""),
    "a payload carries the catalog when nothing says it is held: {payload}"
  );

  let host = Arc::new(host);
  let held = host
    .handle(
      Request::get("/?__payload")
        .header("x-sf-catalog", "en")
        .body(Bytes::new())
        .unwrap(),
    )
    .await;
  let text = body_of(held).await;
  assert!(
    text.contains("\nL \"en\"") && !text.contains("\nD "),
    "the row is dropped for a navigator holding it: {text}"
  );
  let missing = host
    .handle(
      Request::get("/?__payload")
        .header("x-sf-catalog", "fr")
        .body(Bytes::new())
        .unwrap(),
    )
    .await;
  assert!(
    body_of(missing).await.contains("\nD {"),
    "a navigator holding another locale gets it"
  );
}

#[test]
fn a_host_lists_its_route_patterns_for_whoever_files_reports_by_route() {
  let host = Host::from(production(identified_dir(USERS)).join("fsr.common.toml")).unwrap().build().unwrap();
  let mut patterns = host.route_patterns();
  patterns.sort();
  assert_eq!(patterns, vec!["/".to_owned(), "/login".to_owned(), "/who".to_owned()]);
}

#[tokio::test]
async fn a_route_reading_only_the_identity_prerenders_for_anonymous_visitors_and_renders_live_for_a_signed_in_one() {
  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
  let out = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-host-prerender-{}-{}", std::process::id(), rand_suffix()));
  let host = Host::from(production(identified_dir(USERS)).join("fsr.common.toml"))
    .unwrap()
    .services_over(transport)
    .prerendered(&out)
    .build()
    .unwrap();
  assert_eq!(host.prerenderable(), vec!["/".to_owned(), "/login".to_owned()]);
  assert_eq!(
    host.prerenderable_anonymous(),
    vec!["/who".to_owned()],
    "the loader reads identity and calls a bearer client, nothing else"
  );
  assert!(
    host.report().to_string().contains("/who                   ")
      && host.report().to_string().contains("for anonymous visitors"),
    "{}",
    host.report()
  );

  let written = host.prerender(&out).await.unwrap();
  assert!(written.iter().any(|(path, _)| path == "/who"), "{written:?}");
  let host = Arc::new(host);

  let response = host.handle(Request::get("/who").body(Bytes::new()).unwrap()).await;
  assert_eq!(
    response.headers().get("x-sf-prerendered").map(|v| v.to_str().unwrap()),
    Some("1")
  );
  assert!(body_of(response).await.contains("anonymous"));

  let response = host
    .handle(Request::get("/auth/login?return_to=/who").body(Bytes::new()).unwrap())
    .await;
  let cookie = cookie_of(&response);
  let response = host
    .handle(
      Request::post("/auth/callback")
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Bytes::from("user=alice&password=wonder"))
        .unwrap(),
    )
    .await;
    let cookie = cookie_of(&response);
  assert_eq!(response.status(), StatusCode::SEE_OTHER);
  let response = host
    .handle(
      Request::get("/who")
        .header(header::COOKIE, &cookie)
        .body(Bytes::new())
        .unwrap(),
    )
    .await;
  assert!(
    response.headers().get("x-sf-prerendered").is_none(),
    "a signed-in visitor is rendered live"
  );
  let html = body_of(response).await;
  assert!(html.contains("alice") && !html.contains("anonymous"), "{html}");

  let response = host
    .handle(
      Request::get("/login")
        .header(header::COOKIE, &cookie)
        .body(Bytes::new())
        .unwrap(),
    )
    .await;
  assert_eq!(
    response.headers().get("x-sf-prerendered").map(|v| v.to_str().unwrap()),
    Some("1"),
    "a route reading nothing serves its file to everyone"
  );
  let _ = std::fs::remove_dir_all(&out);
}

/// The `tls` feature. Two throwaway chains under `tests/tls/` stand in for a
/// deployment's certificate: `<pair>-cert.pem` is a leaf for `localhost` and
/// the CA that signed it, `<pair>-ca.pem` is what a client trusts. `a` and `b`
/// share nothing, so a handshake says which one the listener presented.
#[cfg(feature = "tls")]
mod tls {
  use super::*;

  fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/tls").join(name)).unwrap()
  }

  /// An app whose `[server.tls]` names a directory and takes the default
  /// `cert.pem` and `key.pem` under it.
  fn app_with_tls(pair: &str, reload: &str) -> PathBuf {
    let dir = production(app_dir());
    std::fs::create_dir_all(dir.join("certs")).unwrap();
    put(&dir, pair);
    let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap().replace(
      "listen = \"127.0.0.1:0\"",
      &format!("listen = \"127.0.0.1:0\"\nhttp2 = true\n\n[server.tls]\ndir = \"certs\"\nreload = \"{reload}\""),
    );
    std::fs::write(dir.join("fsr.common.toml"), toml).unwrap();
    dir
  }

  fn put(dir: &std::path::Path, pair: &str) {
    std::fs::write(dir.join("certs/cert.pem"), fixture(&format!("{pair}-cert.pem"))).unwrap();
    std::fs::write(dir.join("certs/key.pem"), fixture(&format!("{pair}-key.pem"))).unwrap();
  }

  fn served(dir: &std::path::Path) -> Arc<Host> {
    let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
    Arc::new(
      Host::from(dir.join("fsr.common.toml"))
        .unwrap()
        .services_over(transport)
        .build()
        .unwrap(),
    )
  }

  /// Trusts one certificate and no other, so a swap the client did not expect
  /// fails rather than passing quietly.
  fn client(pair: &str) -> tokio_rustls::TlsConnector {
    use rustls_pki_types::pem::PemObject;
    let mut roots = rustls::RootCertStore::empty();
    for cert in rustls_pki_types::CertificateDer::pem_slice_iter(&fixture(&format!("{pair}-ca.pem"))) {
      roots.add(cert.unwrap()).unwrap();
    }
    let mut config = rustls::ClientConfig::builder_with_provider(fibre_tls::crypto_provider())
      .with_safe_default_protocol_versions()
      .unwrap()
      .with_root_certificates(roots)
      .with_no_client_auth();
    config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    tokio_rustls::TlsConnector::from(Arc::new(config))
  }

  /// One request over TLS, answering with the protocol ALPN chose, the
  /// certificate the listener presented and the body.
  async fn get(
    addr: std::net::SocketAddr,
    pair: &str,
    path: &str,
  ) -> Result<(Vec<u8>, Vec<u8>, String), Box<dyn std::error::Error + Send + Sync>> {
    let stream = tokio::net::TcpStream::connect(addr).await?;
    let name = rustls_pki_types::ServerName::try_from("localhost")?;
    let stream = client(pair).connect(name, stream).await?;
    let (_, session) = stream.get_ref();
    let alpn = session.alpn_protocol().unwrap_or_default().to_vec();
    let presented = session
      .peer_certificates()
      .and_then(|c| c.first())
      .map(|c| c.to_vec())
      .unwrap_or_default();

    let io = hyper_util::rt::TokioIo::new(stream);
    let (mut sender, conn) = hyper::client::conn::http2::handshake(hyper_util::rt::TokioExecutor::new(), io).await?;
    tokio::spawn(conn);
    let request = Request::get(path)
      .header(header::HOST, "localhost")
      .body(http_body_util::Empty::<Bytes>::new())?;
    let body = sender
      .send_request(request)
      .await?
      .into_body()
      .collect()
      .await?
      .to_bytes();
    Ok((alpn, presented, String::from_utf8_lossy(&body).into_owned()))
  }

  async fn listening(host: Arc<Host>) -> std::net::SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(host.serve_listener(listener));
    addr
  }

  #[tokio::test]
  async fn the_listener_presents_the_configured_certificate_and_alpn_picks_http2() {
    let dir = app_with_tls("a", "hup");
    let host = served(&dir);
    let report = host.report().to_string();
    assert!(report.contains("certs/cert.pem with"), "{report}");
    assert!(report.contains("re-read on SIGHUP"), "{report}");
    assert!(report.contains("alpn [h2, http/1.1]"), "{report}");

    let addr = listening(host).await;
    let (alpn, presented, body) = get(addr, "a", "/hello/tls?from=alpn").await.unwrap();
    assert_eq!(alpn, b"h2", "the handshake chose HTTP/2");
    assert_eq!(presented, first_der("a"), "the certificate the configuration named");
    assert!(body.contains("hi tls via alpn"), "{body}");
  }

  #[tokio::test]
  async fn the_listener_agrees_the_post_quantum_hybrid_with_a_client_that_offers_it() {
    let addr = listening(served(&app_with_tls("a", "hup"))).await;
    let stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let name = rustls_pki_types::ServerName::try_from("localhost").unwrap();
    let stream = client("a").connect(name, stream).await.unwrap();
    let group = stream.get_ref().1.negotiated_key_exchange_group().map(|group| group.name());
    assert_eq!(group, Some(rustls::NamedGroup::X25519MLKEM768));
  }

  #[tokio::test]
  async fn a_reload_swaps_the_certificate_and_a_bad_one_leaves_the_running_certificate() {
    let dir = app_with_tls("a", "hup");
    let host = served(&dir);
    let addr = listening(host.clone()).await;
    let (_, presented, _) = get(addr, "a", "/hello/tls?from=one").await.unwrap();
    assert_eq!(presented, first_der("a"));

    put(&dir, "b");
    host.reload_tls().unwrap();
    let (_, presented, body) = get(addr, "b", "/hello/tls?from=two").await.unwrap();
    assert_eq!(
      presented,
      first_der("b"),
      "the next handshake presents what the files now hold"
    );
    assert!(body.contains("hi tls via two"), "{body}");
    assert!(
      get(addr, "a", "/hello/tls?from=old").await.is_err(),
      "a client trusting only the old certificate is refused"
    );

    std::fs::write(dir.join("certs/cert.pem"), "not a certificate").unwrap();
    let failed = host.reload_tls().unwrap_err().to_string();
    assert!(failed.contains("cert.pem"), "the error names the file: {failed}");
    let (_, presented, _) = get(addr, "b", "/hello/tls?from=three").await.unwrap();
    assert_eq!(
      presented,
      first_der("b"),
      "a failed reload leaves the running certificate in place"
    );
  }

  #[tokio::test]
  async fn a_certificate_that_is_not_there_is_a_configuration_error() {
    let dir = app_with_tls("a", "hup");
    std::fs::remove_file(dir.join("certs/cert.pem")).unwrap();
    let error = match Host::from(dir.join("fsr.common.toml")).unwrap().build() {
      Ok(_) => panic!("the build should have refused it"),
      Err(e) => e.to_string(),
    };
    assert!(error.contains("cert.pem"), "{error}");
  }

  #[tokio::test]
  async fn the_reload_signal_is_checked() {
    let dir = app_with_tls("a", "sigterm");
    let error = match Host::from(dir.join("fsr.common.toml")).unwrap().build() {
      Ok(_) => panic!("the build should have refused it"),
      Err(e) => e.to_string(),
    };
    assert!(error.contains("hup, usr1, usr2 or none"), "{error}");
  }

  fn first_der(pair: &str) -> Vec<u8> {
    use rustls_pki_types::pem::PemObject;
    rustls_pki_types::CertificateDer::from_pem_slice(&fixture(&format!("{pair}-cert.pem")))
      .unwrap()
      .to_vec()
  }
}

#[tokio::test]
async fn live_streams_the_topics_a_listener_asked_for_and_nothing_else() {
  let (host, _) = host();
  let response = host
    .handle(
      Request::get("/_sf/live?topics=board,weather")
        .body(Bytes::new())
        .unwrap(),
    )
    .await;
  assert_eq!(response.status(), StatusCode::OK);
  assert_eq!(
    response.headers().get(header::CONTENT_TYPE).unwrap(),
    "text/event-stream"
  );
  assert_eq!(response.headers().get(header::CACHE_CONTROL).unwrap(), "no-cache");

  let mut body = response.into_body();
  let opened = body.frame().await.unwrap().unwrap().into_data().unwrap();
  assert_eq!(
    &opened[..],
    b": open\n\n",
    "a comment frame opens the stream before anything is published"
  );

  host.publish("gates");
  host.publish("board");
  let event = body.frame().await.unwrap().unwrap().into_data().unwrap();
  assert_eq!(
    String::from_utf8_lossy(&event),
    "data: {\"topic\":\"board\"}\n\n",
    "the topic nobody asked for was skipped"
  );

  host.publish("weather");
  let event = body.frame().await.unwrap().unwrap().into_data().unwrap();
  assert_eq!(String::from_utf8_lossy(&event), "data: {\"topic\":\"weather\"}\n\n");
}

#[tokio::test]
async fn live_needs_topics_and_publishing_to_nobody_costs_nothing() {
  let (host, _) = host();
  host.publish("board");

  let response = host.handle(Request::get("/_sf/live").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::BAD_REQUEST);
  let body = response.into_body().collect().await.unwrap().to_bytes();
  assert!(
    String::from_utf8_lossy(&body).contains("topics=a,b"),
    "the error says how to ask"
  );
}

#[tokio::test]
async fn a_topic_rule_decides_who_may_follow_what() {
  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
  let host = Host::from(app_dir().join("fsr.common.toml"))
    .unwrap()
    .services_over(transport)
    .topics(|topic, session, identity| match topic.strip_prefix("room/") {
      Some(room) => match session.get("rooms") {
        Some(Value::Map(rooms)) => rooms.contains_key(room) && identity.is_some(),
        _ => false,
      },
      None => true,
    })
    .build()
    .unwrap();

  let response = host
    .handle(Request::get("/_sf/live?topics=room/42").body(Bytes::new()).unwrap())
    .await;
  assert_eq!(
    response.status(),
    StatusCode::FORBIDDEN,
    "a visitor in no room follows no room"
  );
  let body = response.into_body().collect().await.unwrap().to_bytes();
  assert!(
    String::from_utf8_lossy(&body).contains("room/42"),
    "the refusal names the topic"
  );

  let response = host
    .handle(Request::get("/_sf/live?topics=board").body(Bytes::new()).unwrap())
    .await;
  assert_eq!(
    response.status(),
    StatusCode::OK,
    "a topic the rule allows is still open to anyone"
  );

  let response = host
    .handle(
      Request::get("/_sf/live?topics=board,room/42")
        .body(Bytes::new())
        .unwrap(),
    )
    .await;
  assert_eq!(
    response.status(),
    StatusCode::FORBIDDEN,
    "one refused topic refuses the stream rather than half of it"
  );
}

#[cfg(all(feature = "ws", feature = "actix"))]
#[actix_web::test]
async fn a_socket_opens_through_the_actix_binding() {
  use futures::{SinkExt, StreamExt};
  use snapfire_fsr_host::socket::{On, Reply, Row};
  use std::sync::atomic::{AtomicBool, Ordering};
  use tokio_tungstenite::tungstenite::Message;

  let left = Arc::new(AtomicBool::new(false));
  let saw_left = left.clone();
  let dir = app_dir();
  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
  let host = Host::from(dir.join("fsr.common.toml"))
    .unwrap()
    .services_over(transport)
    .socket(move |who, on| match on {
      On::Joined => Reply::sender([Row::new("joined", Value::str(who.topic.clone()))]),
      On::Said(row) => Reply::everyone([row]),
      On::Left => {
        saw_left.store(true, Ordering::SeqCst);
        Reply::default()
      }
    })
    .build()
    .unwrap();
  let host = Arc::new(host);

  let app_host = host.clone();
  let server = actix_web::HttpServer::new(move || actix_web::App::new().app_data(actix_web::web::Data::new(app_host.clone())).default_service(actix_web::web::to(snapfire_fsr_host::actix::handle)))
    .workers(1)
    .disable_signals()
    .bind(("127.0.0.1", 0))
    .unwrap();
  let address = server.addrs()[0];
  let running = server.run();
  let stopper = running.handle();
  actix_web::rt::spawn(running);

  let patience = std::time::Duration::from_secs(5);
  let tcp = tokio::net::TcpStream::connect(address).await.unwrap();
  let opened = tokio::time::timeout(patience, tokio_tungstenite::client_async(format!("ws://{address}/_sf/socket?topic=wave/1"), tcp)).await.expect("the handshake answered");
  let (mut socket, _) = opened.unwrap_or_else(|e| panic!("{e}"));
  let next_text = |frame: Option<Result<Message, tokio_tungstenite::tungstenite::Error>>| match frame {
    Some(Ok(Message::Text(text))) => text.to_string(),
    other => panic!("{other:?}"),
  };
  let joined = next_text(tokio::time::timeout(patience, socket.next()).await.expect("a frame arrived"));
  assert!(joined.contains("joined") && joined.contains("wave/1"), "{joined}");

  socket.send(Message::Text(r#"{"key":"typed","value":"hi"}"#.into())).await.unwrap();
  let echoed = next_text(tokio::time::timeout(patience, socket.next()).await.expect("a frame arrived"));
  assert!(echoed.contains("typed") && echoed.contains("hi"), "{echoed}");

  assert_eq!(host.sockets().on("wave/1"), 1);
  host.sockets().push("wave/1", [Row::new("pushed", Value::str("from the server"))]);
  let pushed = next_text(tokio::time::timeout(patience, socket.next()).await.expect("a frame arrived"));
  assert!(pushed.contains("from the server"), "{pushed}");

  socket.close(None).await.unwrap();
  let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
  while (host.sockets().on("wave/1") != 0 || !left.load(Ordering::SeqCst)) && std::time::Instant::now() < until {
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
  }
  assert_eq!(host.sockets().on("wave/1"), 0);
  assert!(left.load(Ordering::SeqCst));

  let plain = tokio::net::TcpStream::connect(address).await.unwrap();
  let refused = tokio::time::timeout(patience, tokio_tungstenite::client_async(format!("ws://{address}/_sf/socket"), plain)).await.expect("the refusal answered");
  assert!(refused.is_err(), "a socket with no topic is refused");
  stopper.stop(false).await;
}

#[cfg(feature = "ws")]
#[tokio::test]
async fn a_socket_is_refused_without_a_handler_a_topic_or_the_rule_s_blessing() {
  use snapfire_fsr_host::socket::{On, Reply, Row};

  let (host, _) = host();
  let response = host
    .handle(Request::get("/_sf/socket?topic=wave/1").body(Bytes::new()).unwrap())
    .await;
  assert_eq!(response.status(), StatusCode::NOT_FOUND, "no handler, no socket");

  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
  let host = Host::from(app_dir().join("fsr.common.toml"))
    .unwrap()
    .services_over(transport)
    .topics(|topic, _, _| topic == "wave/1")
    .socket(|_, on| match on {
      On::Said(row) => Reply::everyone([Row::new(format!("seen/{}", row.key), row.value)]),
      _ => Reply::default(),
    })
    .build()
    .unwrap();

  let response = host
    .handle(Request::get("/_sf/socket").body(Bytes::new()).unwrap())
    .await;
  assert_eq!(
    response.status(),
    StatusCode::BAD_REQUEST,
    "a socket is opened on one topic"
  );

  let response = host
    .handle(Request::get("/_sf/socket?topic=wave/2").body(Bytes::new()).unwrap())
    .await;
  assert_eq!(
    response.status(),
    StatusCode::FORBIDDEN,
    "the same rule guards the socket and the stream"
  );

  let response = host
    .handle(Request::get("/_sf/socket?topic=wave/1").body(Bytes::new()).unwrap())
    .await;
  assert_eq!(
    response.status(),
    StatusCode::BAD_REQUEST,
    "an allowed topic still needs a handshake"
  );
  assert_eq!(host.sockets().on("wave/1"), 0, "nothing was opened");
}

#[cfg(feature = "ws")]
#[tokio::test]
async fn a_pipe_is_a_socket_in_the_registry_carried_by_whoever_holds_it() {
  use snapfire_fsr_host::socket::{On, Reply, Row};
  use std::sync::atomic::{AtomicBool, Ordering};

  let left = Arc::new(AtomicBool::new(false));
  let saw_left = left.clone();
  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
  let host = Host::from(app_dir().join("fsr.common.toml"))
    .unwrap()
    .services_over(transport)
    .topics(|topic, _, _| topic == "wave/1")
    .socket(move |who, on| match on {
      On::Joined => Reply::sender([Row::new("joined", Value::str(who.topic.clone()))]),
      On::Said(row) => Reply::everyone([row]),
      On::Left => {
        saw_left.store(true, Ordering::SeqCst);
        Reply::default()
      }
    })
    .build()
    .unwrap();
  let asking = |path: &str| Request::get(path).body(Bytes::new()).unwrap();
  let rows = |frame: Option<String>| serde_json::from_str::<serde_json::Value>(&frame.expect("a frame")).unwrap()["rows"].clone();

  let refused = host.pipe(asking("/_sf/socket?topic=wave/2")).await.err().expect("the rule refuses the topic");
  let over_http = host.handle(asking("/_sf/socket?topic=wave/2")).await;
  assert_eq!(refused.status(), over_http.status());
  assert_eq!(body_of(refused).await, body_of(over_http).await, "a pipe is refused as a request is");
  assert_eq!(host.pipe(asking("/_sf/socket")).await.err().expect("no topic").status(), StatusCode::BAD_REQUEST);

  let mut pipe = host.pipe(asking("/_sf/socket?topic=wave/1")).await.ok().expect("the topic opens");
  assert_eq!(host.sockets().on("wave/1"), 1);
  assert_eq!(host.sockets().connections("wave/1"), [pipe.connection()]);
  assert_eq!(rows(pipe.next().await), serde_json::json!([{ "key": "joined", "value": "wave/1" }]));
  pipe.said(r#"{"key":"draft","value":"hi"}"#);
  assert_eq!(rows(pipe.next().await), serde_json::json!([{ "key": "draft", "value": "hi" }]));
  host.sockets().push("wave/1", [Row::new("tick", Value::Int(1)), Row::new("tock", Value::Int(2))]);
  host.sockets().push("wave/1", [Row::new("tick", Value::Int(3))]);
  assert_eq!(rows(pipe.ready()), serde_json::json!([{ "key": "tick", "value": 1 }, { "key": "tock", "value": 2 }]));
  assert_eq!(rows(pipe.next().await), serde_json::json!([{ "key": "tick", "value": 3 }]));
  assert_eq!(pipe.ready(), None, "nothing more is waiting");

  drop(pipe);
  assert_eq!(host.sockets().on("wave/1"), 0, "a pipe let go leaves its topic");
  assert!(left.load(Ordering::SeqCst), "the application is told it left");
  host.sockets().push("wave/1", [Row::new("tick", Value::Int(4))]);
}

#[cfg(feature = "ws")]
fn stalling_host(left: Arc<parking_lot::Mutex<Vec<u64>>>) -> Arc<Host> {
  use snapfire_fsr_host::socket::{On, Reply};

  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
  let host = Host::from(app_dir().join("fsr.common.toml"))
    .unwrap()
    .services_over(transport)
    .socket(move |who, on| {
      if matches!(on, On::Left) {
        left.lock().push(who.connection);
      }
      Reply::default()
    })
    .build()
    .unwrap();
  Arc::new(host)
}

#[cfg(feature = "ws")]
#[tokio::test]
async fn a_pipe_nobody_reads_leaves_its_topic_at_the_bound_and_ends() {
  use snapfire_fsr_host::socket::Row;

  let left = Arc::new(parking_lot::Mutex::new(Vec::new()));
  let host = stalling_host(left.clone());
  let asking = || Request::get("/_sf/socket?topic=wave/1").body(Bytes::new()).unwrap();
  let mut stalled = host.pipe(asking()).await.ok().expect("the topic opens");
  let mut reading = host.pipe(asking()).await.ok().expect("the topic opens");
  let bound = 4096;
  for n in 0..bound {
    host.sockets().push("wave/1", [Row::new("n", Value::Int(n))]);
    assert!(reading.ready().is_some(), "a pipe that reads gets row {n}");
  }
  assert_eq!(host.sockets().on("wave/1"), 2, "a pipe holding the bound is still on its topic");
  host.sockets().push("wave/1", [Row::new("n", Value::Int(bound))]);
  assert_eq!(host.sockets().connections("wave/1"), [reading.connection()], "the pipe past the bound left its topic");
  assert!(reading.ready().is_some(), "the pipe that reads is still served");
  let ended = tokio::time::timeout(std::time::Duration::from_secs(5), stalled.next()).await.expect("the pipe ends without being read to its end");
  assert_eq!(ended, None, "what was kept for the pipe is dropped");
  assert_eq!(stalled.ready(), None);
  assert!(left.lock().is_empty(), "the application hears it left when its holder lets go");
  let connection = stalled.connection();
  drop(stalled);
  assert_eq!(*left.lock(), [connection]);
}

/// Opens one socket that reads and one that stops, pushes until the host lets the stopped one go and reads what it was sent.
#[cfg(feature = "ws")]
async fn a_socket_that_stops_reading_is_closed(address: std::net::SocketAddr, host: Arc<Host>, left: Arc<parking_lot::Mutex<Vec<u64>>>) {
  use futures::StreamExt;
  use snapfire_fsr_host::socket::Row;
  use tokio_tungstenite::tungstenite::Message;
  use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

  let patience = std::time::Duration::from_secs(10);
  let open = || async {
    let tcp = tokio::net::TcpStream::connect(address).await.unwrap();
    let opened = tokio::time::timeout(patience, tokio_tungstenite::client_async(format!("ws://{address}/_sf/socket?topic=wave/1"), tcp)).await.expect("the handshake answered");
    opened.unwrap_or_else(|e| panic!("{e}")).0
  };
  let mut stalled = open().await;
  let stalled_connection = host.sockets().connections("wave/1")[0];
  let mut reading = open().await;
  assert_eq!(host.sockets().on("wave/1"), 2);

  let numbered = |frame: Option<Result<Message, tokio_tungstenite::tungstenite::Error>>| match frame {
    Some(Ok(Message::Text(text))) => {
      let json: serde_json::Value = serde_json::from_str(&text).unwrap();
      assert_eq!(json["rows"][1]["value"].as_str().map(str::len), Some(8192), "a frame arrives whole");
      i128::from(json["rows"][0]["value"].as_i64().unwrap())
    }
    other => panic!("{other:?}"),
  };
  let pad = "x".repeat(8192);
  let mut pushed = 0i128;
  while host.sockets().on("wave/1") == 2 && pushed < 12_000 {
    for _ in 0..256 {
      host.sockets().push("wave/1", [Row::new("n", Value::Int(pushed)), Row::new("pad", Value::str(pad.clone()))]);
      pushed += 1;
    }
    for expected in pushed - 256..pushed {
      assert_eq!(numbered(tokio::time::timeout(patience, reading.next()).await.expect("the socket that reads is served")), expected);
    }
  }
  assert_eq!(host.sockets().connections("wave/1").len(), 1, "the socket that stopped reading left its topic after {pushed} rows");
  assert!(!host.sockets().connections("wave/1").contains(&stalled_connection));

  let mut next = 0;
  let closed = loop {
    match tokio::time::timeout(patience, stalled.next()).await.expect("the socket is closed") {
      Some(Ok(Message::Close(frame))) => break frame,
      frame => {
        assert_eq!(numbered(frame), next, "what it was sent before it was closed is in order");
        next += 1;
      }
    }
  };
  let closed = closed.expect("the close says why");
  assert_eq!(closed.code, CloseCode::Again);
  assert_eq!(closed.reason.as_str(), "the page fell behind what was pushed to it");
  assert!(next < pushed, "the rows kept for it were dropped");
  let until = std::time::Instant::now() + patience;
  while left.lock().is_empty() && std::time::Instant::now() < until {
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
  }
  assert_eq!(*left.lock(), [stalled_connection], "the application hears it left");
}

#[cfg(feature = "ws")]
#[tokio::test]
async fn a_socket_that_stops_reading_is_closed_at_the_bound_with_the_reason() {
  let left = Arc::new(parking_lot::Mutex::new(Vec::new()));
  let host = stalling_host(left.clone());
  let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
  let address = listener.local_addr().unwrap();
  tokio::spawn(host.clone().serve_listener(listener));
  a_socket_that_stops_reading_is_closed(address, host, left).await;
}

#[cfg(all(feature = "ws", feature = "actix"))]
#[actix_web::test]
async fn a_socket_that_stops_reading_is_closed_at_the_bound_through_the_actix_binding() {
  let left = Arc::new(parking_lot::Mutex::new(Vec::new()));
  let host = stalling_host(left.clone());
  let app_host = host.clone();
  let server = actix_web::HttpServer::new(move || actix_web::App::new().app_data(actix_web::web::Data::new(app_host.clone())).default_service(actix_web::web::to(snapfire_fsr_host::actix::handle)))
    .workers(1)
    .disable_signals()
    .bind(("127.0.0.1", 0))
    .unwrap();
  let address = server.addrs()[0];
  let running = server.run();
  let stopper = running.handle();
  actix_web::rt::spawn(running);
  a_socket_that_stops_reading_is_closed(address, host, left).await;
  stopper.stop(false).await;
}

#[tokio::test]
async fn a_payload_into_a_site_carries_its_stylesheets_and_one_out_of_it_carries_none() {
  let site = site_dir();
  let host = shell_with(&site);

  let payload = host
    .render_to_string("/shop/", RenderMode::Payload, SessionCell::default())
    .await
    .unwrap();
  let row = payload
    .lines()
    .find(|line| line.starts_with("C "))
    .expect(&format!("a C row: {payload}"));
  assert_eq!(row, "C [\"/shop/static/css/site.css\"]");
  assert!(
    payload.lines().any(|line| line.starts_with("E ")),
    "the entry still rides its own row: {payload}"
  );

  // A route outside the site names no stylesheet at all, which is what tells
  // the browser to drop the ones the site added.
  let payload = host
    .render_to_string("/", RenderMode::Payload, SessionCell::default())
    .await
    .unwrap();
  assert!(!payload.lines().any(|line| line.starts_with("C ")), "{payload}");
}

#[tokio::test]
async fn an_application_with_no_document_section_still_renders_a_document() {
  // `document.shell` carries a `serde(default)` naming a function, which a
  // fallback to `Default` drops: the empty module then matches no evaluator
  // and the document shell never runs, so the response is a bare fragment.
  let dir = app_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  let stripped: String = toml
    .lines()
    .filter(|line| !line.starts_with("[document]") && !line.starts_with("title =") && !line.starts_with("entry ="))
    .collect::<Vec<_>>()
    .join("\n");
  std::fs::write(dir.join("fsr.common.toml"), stripped).unwrap();

  let config = snapfire_fsr_host::config::Config::load(&dir.join("fsr.common.toml")).unwrap();
  assert_eq!(config.document.shell, "shell#document");

  let host = Host::from(dir.join("fsr.common.toml")).unwrap().build().unwrap();
  let html = host
    .render_to_string("/", RenderMode::Html, SessionCell::default())
    .await
    .unwrap();
  assert!(html.contains("<!doctype html>"), "{html}");
}

#[tokio::test]
async fn a_warmed_load_answers_a_route_the_layout_keeps_dynamic() {
  let out = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-host-warm-{}-{}", std::process::id(), rand_suffix()));
  let (host, _) = host();
  assert!(
    !host.prerenderable().contains(&"/console".to_owned())
      && !host.prerenderable_anonymous().contains(&"/console".to_owned()),
    "the layout reads the session: {}",
    host.report()
  );
  assert!(
    host.report().app.warmable.contains(&"console.page".to_owned()),
    "the page under it reads nothing: {}",
    host.report()
  );
  assert!(
    !host.report().app.warmable.contains(&"console.layout".to_owned()),
    "{}",
    host.report()
  );
  host.prerender(&out).await.unwrap();

  let warmed: serde_json::Value =
    serde_json::from_str(&std::fs::read_to_string(out.join("loads.json")).unwrap()).unwrap();
  assert_eq!(warmed["console.page"]["rows"][0], serde_json::json!("a"));
  assert!(warmed.get("console.layout").is_none(), "{warmed}");

  let moved = Arc::new(Recording::over(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("moved on")]))));
  let warm = Host::from(production(app_dir()).join("fsr.common.toml"))
    .unwrap()
    .services_over(moved.clone())
    .prerendered(&out)
    .build()
    .unwrap();
  let html = warm
    .render_to_string("/console", RenderMode::Html, SessionCell::default())
    .await
    .unwrap();
  assert!(html.contains("\"a\""), "the page came from the warm pass: {html}");
  assert!(!html.contains("moved on"), "its loader did not run: {html}");
  assert!(html.contains("cosy"), "the layout loaded live: {html}");
  assert!(moved.calls().is_empty(), "no service call was made: {:?}", moved.calls());

  let dense = SessionCell::default();
  dense.insert("density", Value::str("dense"));
  let html = warm.render_to_string("/console", RenderMode::Html, dense).await.unwrap();
  assert!(html.contains("dense"), "the layout is still per request: {html}");
  assert!(html.contains("\"a\""), "and the page is still memoized: {html}");

  assert!(warm.report().to_string().contains("loads memoized"), "{}", warm.report());
  std::fs::remove_dir_all(&out).ok();
}

#[tokio::test]
async fn without_a_warm_pass_every_load_runs() {
  let (host, transport) = host();
  host
    .render_to_string("/console", RenderMode::Html, SessionCell::default())
    .await
    .unwrap();
  host
    .render_to_string("/console", RenderMode::Html, SessionCell::default())
    .await
    .unwrap();
  assert_eq!(transport.calls().len(), 2, "nothing is memoized without a warm pass");
  assert!(host.report().to_string().contains("not warmed"), "{}", host.report());
}

#[tokio::test]
async fn a_source_reading_the_request_is_never_warmed() {
  let out = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-host-warm-{}-{}", std::process::id(), rand_suffix()));
  let (host, _) = host();
  host.prerender(&out).await.unwrap();
  let warmed: serde_json::Value =
    serde_json::from_str(&std::fs::read_to_string(out.join("loads.json")).unwrap()).unwrap();
  assert!(warmed.get("hello").is_none(), "it reads a param and the query: {warmed}");
  assert!(
    warmed.get("where").is_none(),
    "it reads the path, which one source answers for many routes: {warmed}"
  );

  let moved = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("moved on")])));
  let warm = Host::from(app_dir().join("fsr.common.toml"))
    .unwrap()
    .services_over(moved)
    .prerendered(&out)
    .build()
    .unwrap();
  let payload = warm
    .render_to_string("/hello/norm?from=test", RenderMode::Payload, SessionCell::default())
    .await
    .unwrap();
  assert!(payload.contains("hi norm via test"), "{payload}");
  std::fs::remove_dir_all(&out).ok();
}

#[tokio::test]
async fn a_second_warm_pass_writes_documents_from_the_loads_it_just_took() {
  let app = production(app_dir());
  let out = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-host-warm-{}-{}", std::process::id(), rand_suffix()));
  let first = Host::from(app.join("fsr.common.toml"))
    .unwrap()
    .services_over(Arc::new(
      MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("first")])),
    ))
    .prerendered(&out)
    .build()
    .unwrap();
  first.prerender(&out).await.unwrap();
  assert!(first.prerendered("/", RenderMode::Html).unwrap().contains("first"));

  let second = Host::from(app.join("fsr.common.toml"))
    .unwrap()
    .services_over(Arc::new(
      MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("second")])),
    ))
    .prerendered(&out)
    .build()
    .unwrap();
  assert_eq!(second.report().warmed, 2, "it booted on the first pass's file");
  second.prerender(&out).await.unwrap();
  let html = second.prerendered("/", RenderMode::Html).unwrap();
  assert!(
    html.contains("second") && !html.contains("first"),
    "the document is not a generation behind: {html}"
  );
  std::fs::remove_dir_all(&out).ok();
}

#[tokio::test]
async fn a_source_reading_the_identity_is_warmed_for_anonymous_visitors_alone() {
  let out = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-host-warm-{}-{}", std::process::id(), rand_suffix()));
  let host = Host::from(identified_dir(USERS).join("fsr.common.toml"))
    .unwrap()
    .services_over(Arc::new(
      MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])),
    ))
    .prerendered(&out)
    .build()
    .unwrap();
  assert_eq!(host.report().app.warmable, vec!["who".to_owned()]);
  host.prerender(&out).await.unwrap();
  let warmed: serde_json::Value =
    serde_json::from_str(&std::fs::read_to_string(out.join("loads.json")).unwrap()).unwrap();
  assert_eq!(warmed["who|anon"]["subject"], serde_json::json!("anonymous"));
  assert!(
    warmed.get("who").is_none(),
    "nothing is memoized for a signed-in visitor: {warmed}"
  );
  std::fs::remove_dir_all(&out).ok();
}

/// An app whose `/where` loader returns `ctx.host`, with `server.hosts` set to
/// `listed` and left out entirely when that is empty.
fn host_reading_host(listed: &[&str]) -> Arc<Host> {
  let dir = app_dir();
  write_plan(&dir, &PLAN.replace("(here (path))", "(here (host))"));
  if !listed.is_empty() {
    let quoted: Vec<String> = listed.iter().map(|h| format!("\"{h}\"")).collect();
    let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap().replace(
      "listen = \"127.0.0.1:0\"",
      &format!("listen = \"127.0.0.1:0\"\nhosts = [{}]", quoted.join(", ")),
    );
    std::fs::write(dir.join("fsr.common.toml"), toml).unwrap();
  }
  let transport =
    Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a"), Value::str("b")])));
  Arc::new(
    Host::from(dir.join("fsr.common.toml"))
      .unwrap()
      .services_over(transport)
      .build()
      .unwrap(),
  )
}

async fn where_with_host(host: &Host, sent: &str) -> String {
  let response = host
    .handle(Request::get("/where").header(header::HOST, sent).body(Bytes::new()).unwrap())
    .await;
  assert_eq!(response.status(), StatusCode::OK);
  body_of(response).await
}

#[tokio::test]
async fn ctx_host_answers_only_a_host_the_configuration_lists() {
  let host = host_reading_host(&["example.com", "www.example.com"]);

  let html = where_with_host(&host, "example.com").await;
  assert!(html.contains(r#"{"here":"example.com","#), "a listed host reaches the body: {html}");

  let html = where_with_host(&host, "WWW.Example.COM").await;
  assert!(
    html.contains(r#"{"here":"www.example.com","#),
    "matched case-insensitively, answered as configured: {html}"
  );

  let html = where_with_host(&host, "evil.com").await;
  assert!(
    html.contains(r#"{"here":null,"#),
    "a host the list does not hold never reaches the body: {html}"
  );

  let html = where_with_host(&host, "example.com:8080").await;
  assert!(
    html.contains(r#"{"here":null,"#),
    "the comparison is whole, so a port is part of the entry or it does not match: {html}"
  );
}

#[tokio::test]
async fn a_source_reading_the_host_is_neither_memoized_nor_prerendered() {
  let host = host_reading_host(&["example.com", "other.example.com"]);
  let report = host.report();
  assert!(
    !report.app.warmable.iter().any(|s| s == "where"),
    "a host read is dynamic, so the load is not memoized: {:?}",
    report.app.warmable
  );
  assert!(
    !report.app.prerenderable.iter().any(|p| p == "/where")
      && !report.app.prerenderable_anonymous.iter().any(|p| p == "/where"),
    "and the route is not prerendered; one host would otherwise answer the other"
  );
  assert_eq!(report.hosts, vec!["example.com".to_owned(), "other.example.com".to_owned()]);
}

/// An app whose index route's `meta` carries a canonical and two alternates,
/// with `document.origin` set to `origin` when it is given.
fn host_with_origin(origin: Option<&str>) -> Arc<Host> {
  let dir = app_dir();
  if let Some(origin) = origin {
    let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
    let toml = toml.replace("title = \"Test <app>\"", &format!("title = \"Test <app>\"\norigin = \"{origin}\""));
    std::fs::write(dir.join("fsr.common.toml"), toml).unwrap();
  }
  let mut plan = snapfire_fsr_plan::Manifest::from_text(PLAN).unwrap();
  let link = |attrs: &[(&str, &str)]| {
    let fields: String = attrs.iter().map(|(k, v)| format!(" ({k} {v:?})")).collect();
    format!("(: (obj (tag \"link\"){fields}))")
  };
  let links = [
    link(&[("rel", "canonical"), ("href", "/about")]),
    link(&[("rel", "alternate"), ("hreflang", "fr"), ("href", "/fr/about")]),
    link(&[("rel", "alternate"), ("hreflang", "de"), ("href", "https://de.example.org/about")]),
    link(&[("rel", "icon"), ("href", "/icon.png")]),
  ];
  plan.sources[0].meta = Some(body(&format!("(ret (obj (head (arr {}))))", links.join(" "))));
  write_manifest(&dir, &plan);
  let transport =
    Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a"), Value::str("b")])));
  Arc::new(
    Host::from(dir.join("fsr.common.toml"))
      .unwrap()
      .services_over(transport)
      .build()
      .unwrap(),
  )
}

#[tokio::test]
async fn an_origin_makes_canonical_and_alternate_hrefs_absolute() {
  let host = host_with_origin(Some("https://example.com"));
  let html = host
    .render_to_string("/", RenderMode::Html, SessionCell::default())
    .await
    .unwrap();

  assert!(
    html.contains(r#"rel="canonical" href="https://example.com/about""#),
    "a path on rel=canonical is absolute, which is the only form a crawler reads: {html}"
  );
  assert!(
    html.contains(r#"hreflang="fr" href="https://example.com/fr/about""#),
    "and so is one on rel=alternate: {html}"
  );
  assert!(
    html.contains(r#"hreflang="de" href="https://de.example.org/about""#),
    "an href already absolute is left as written, wherever it points: {html}"
  );
  assert!(
    html.contains(r#"rel="icon" href="/icon.png""#),
    "every other rel keeps its path, since a crawler reads those relative: {html}"
  );
}

#[tokio::test]
async fn without_an_origin_every_href_is_written_as_the_application_wrote_it() {
  let host = host_with_origin(None);
  let html = host
    .render_to_string("/", RenderMode::Html, SessionCell::default())
    .await
    .unwrap();
  assert!(html.contains(r#"rel="canonical" href="/about""#), "{html}");
  assert!(html.contains(r#"hreflang="fr" href="/fr/about""#), "{html}");
}

#[test]
fn an_origin_that_is_not_a_scheme_and_a_host_refuses_to_start() {
  for (written, want) in [
    ("example.com", "scheme"),
    ("https://", "names no host"),
    ("https://example.com/docs", "carries a path"),
    ("https://example.com/", "carries a path"),
  ] {
    let dir = app_dir();
    let toml = std::fs::read_to_string(dir.join("fsr.common.toml"))
      .unwrap()
      .replace("title = \"Test <app>\"", &format!("title = \"Test <app>\"\norigin = \"{written}\""));
    std::fs::write(dir.join("fsr.common.toml"), toml).unwrap();
    let err = match Host::from(dir.join("fsr.common.toml")).unwrap().build() {
      Ok(_) => panic!("`{written}` must be refused"),
      Err(e) => e,
    };
    assert!(
      err.to_string().contains(want),
      "`{written}` must be refused with `{want}`, got `{err}`"
    );
  }
}

#[tokio::test]
async fn the_locale_canonical_is_absolute_once_an_origin_is_configured() {
  let dir = localised_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml"))
    .unwrap()
    .replace("title = \"Test <app>\"", "title = \"Test <app>\"\norigin = \"https://example.com\"");
  std::fs::write(dir.join("fsr.common.toml"), toml).unwrap();
  let transport =
    Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a"), Value::str("b")])));
  let host = Host::from(dir.join("fsr.common.toml"))
    .unwrap()
    .services_over(transport)
    .build()
    .unwrap();

  let html = host
    .render_to_string("/en-us/hello/norm?from=test", RenderMode::Html, SessionCell::default())
    .await
    .unwrap();
  assert!(
    html.contains("<link rel=\"canonical\" href=\"https://example.com/hello/norm\">"),
    "the host's own locale canonical carries the origin too: {html}"
  );
}

/// `app_dir()` with `extra` appended to its `fsr.common.toml`.
fn app_dir_with(extra: &str) -> PathBuf {
  let dir = app_dir();
  let mut toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  toml.push_str(extra);
  std::fs::write(dir.join("fsr.common.toml"), toml).unwrap();
  dir
}

/// `dir` with `server.dev` off, as a deployment boots it: only then does the
/// host answer from its prerender directory unasked.
fn production(dir: PathBuf) -> PathBuf {
  let file = dir.join("fsr.common.toml");
  let text = std::fs::read_to_string(&file).unwrap();
  let text = if text.contains("[server]\n") { text.replacen("[server]\n", "[server]\ndev = false\n", 1) } else { format!("{text}\n[server]\ndev = false\n") };
  std::fs::write(&file, text).unwrap();
  dir
}

fn host_at(dir: &std::path::Path) -> Result<Host, snapfire_fsr_host::HostError> {
  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a"), Value::str("b")])));
  Host::from(dir.join("fsr.common.toml"))?.services_over(transport).build()
}

#[tokio::test]
async fn a_public_value_reaches_a_body_as_ctx_config() {
  let dir = app_dir_with("\n[public]\nanalytics_id = \"G-TEST-1\"\nrollout = 3\nbeta = true\n");
  let mut plan = snapfire_fsr_plan::Manifest::from_text(PLAN).unwrap();
  plan.sources[1].body = Some(body(r#"(ret (obj (greeting (concat (config analytics_id) " " (config rollout) " " (config beta) " " (config missing)))))"#));
  write_manifest(&dir, &plan);
  let host = host_at(&dir).unwrap();
  let html = host.render_to_string("/hello/x", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(html.contains("G-TEST-1 3 true "), "{html}");
  let report = host.report().to_string();
  assert!(report.contains("public    analytics_id"), "{report}");
  assert!(report.contains("\"G-TEST-1\""), "{report}");
  assert_eq!(host.public().get("rollout"), Some(&Value::int(3)));
}

#[test]
fn a_public_value_is_a_scalar_under_an_identifier() {
  let dir = app_dir_with("\n[public]\nnested = { a = 1 }\n");
  let e = host_at(&dir).err().expect("a table is refused").to_string();
  assert!(e.contains("public.nested: a table") && e.contains("string, integer, float or boolean"), "{e}");

  let dir = app_dir_with("\n[public]\n\"not-a-name\" = 1\n");
  let e = host_at(&dir).err().expect("a dashed key is refused").to_string();
  assert!(e.contains("public.not-a-name") && e.contains("identifier"), "{e}");
}

#[test]
fn a_document_head_table_is_refused() {
  let dir = app_dir_with("\n[[document.head]]\ntag = \"meta\"\nname = \"robots\"\ncontent = \"index\"\n");
  let e = host_at(&dir).err().expect("document.head is not a key").to_string();
  assert!(e.contains("head"), "{e}");
}

#[test]
fn a_key_the_host_does_not_own_is_left_alone_and_reported() {
  let dir = app_dir_with("\n[http]\nworker_threads = 2\n\n[config]\ndomain = \"x\"\n");
  let host = host_at(&dir).expect("foreign sections do not stop the boot");
  let report = host.report().to_string();
  assert!(report.contains("ignored   config, http, not the host's"), "{report}");
}

#[tokio::test]
async fn a_favicon_ico_under_icons_is_linked() {
  let dir = app_dir();
  std::fs::create_dir_all(dir.join("icons")).unwrap();
  std::fs::write(dir.join("icons/favicon.ico"), b"ico").unwrap();
  std::fs::write(dir.join("icons/favicon.svg"), b"<svg/>").unwrap();
  let host = host_at(&dir).unwrap();
  let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(html.contains(r#"<link href="/static/icons/favicon.ico" rel="icon" type="image/x-icon">"#), "{html}");
  assert!(html.contains(r#"<link href="/static/icons/favicon.svg" rel="icon" type="image/svg+xml">"#), "{html}");
}

#[tokio::test]
async fn the_root_favicon_answers_from_icons() {
  let dir = app_dir();
  std::fs::create_dir_all(dir.join("icons")).unwrap();
  std::fs::write(dir.join("icons/favicon.ico"), b"ico").unwrap();
  let host = host_at(&dir).unwrap();
  assert!(host.report().to_string().contains("/favicon.ico from /static/icons/favicon.ico"), "{}", host.report());
  let response = host.handle(Request::get("/favicon.ico").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::OK);
  assert!(response.headers().get(header::CACHE_CONTROL).is_some(), "the icons root's cache header rides along");
  assert_eq!(&body_of(response).await, "ico");

  let host = host_at(&app_dir()).unwrap();
  let response = host.handle(Request::get("/favicon.ico").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::NO_CONTENT, "no icons/ answers that there is none, which a browser does not log as a failure");
  assert!(response.headers().get(header::CACHE_CONTROL).is_some(), "so the browser stops asking");
  assert_eq!(&body_of(response).await, "");
}

#[tokio::test]
async fn a_site_alone_answers_the_root_favicon_from_under_its_prefix() {
  let dir = site_dir();
  std::fs::create_dir_all(dir.join("icons")).unwrap();
  std::fs::write(dir.join("icons/favicon.ico"), b"shop").unwrap();
  let transport = Arc::new(MockTransport::new());
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().services_over(transport).build().unwrap();
  assert!(host.report().to_string().contains("/favicon.ico from /shop/static/icons/favicon.ico"), "{}", host.report());
  let response = host.handle(Request::get("/favicon.ico").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::OK);
  assert_eq!(&body_of(response).await, "shop");
}

const EMPTY_ICON: &str = r#"<link href="data:," rel="icon">"#;

#[tokio::test]
async fn an_app_with_no_icon_links_an_empty_one() {
  let host = host_at(&app_dir()).unwrap();
  let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(html.contains(EMPTY_ICON), "{html}");
  assert!(host.report().to_string().contains("document.head links an empty icon"));
}

#[tokio::test]
async fn an_app_with_icons_links_no_empty_one() {
  let dir = app_dir();
  std::fs::create_dir_all(dir.join("icons")).unwrap();
  std::fs::write(dir.join("icons/favicon.svg"), b"<svg/>").unwrap();
  let host = host_at(&dir).unwrap();
  let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(!html.contains("data:,"), "{html}");
}

#[tokio::test]
async fn empty_icon_false_turns_the_empty_icon_off() {
  let dir = app_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), toml.replace("title = \"Test <app>\"", "title = \"Test <app>\"\nempty_icon = false")).unwrap();
  let host = host_at(&dir).unwrap();
  let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(!html.contains("data:,"), "{html}");
}

#[tokio::test]
async fn the_empty_icon_widens_img_src_without_narrowing_it() {
  let host = csp_host("[document.csp]\ndefault-src = [\"'self'\"]", false);
  let policy = csp_of(&host, "/").await.unwrap();
  assert!(policy.contains("img-src 'self' data:"), "img-src starts from default-src: {policy}");

  let host = csp_host("[document.csp]\nimg-src = [\"https://cdn.example\"]", false);
  let policy = csp_of(&host, "/").await.unwrap();
  assert!(policy.contains("img-src https://cdn.example data:"), "{policy}");

  let host = csp_host("[document.csp]\nobject-src = [\"'none'\"]", false);
  let policy = csp_of(&host, "/").await.unwrap();
  assert!(!policy.contains("img-src"), "a policy that restricts no image is left so: {policy}");
}

#[tokio::test]
async fn the_longest_static_route_answers_whatever_order_the_roots_were_written_in() {
  let dir = app_dir_with("\n[[static]]\nroute = \"/static/deep\"\ndir = \"deep\"\n");
  std::fs::create_dir_all(dir.join("deep")).unwrap();
  std::fs::write(dir.join("deep/x.txt"), b"deep").unwrap();
  std::fs::create_dir_all(dir.join("public/deep")).unwrap();
  std::fs::write(dir.join("public/deep/x.txt"), b"shallow").unwrap();
  let host = host_at(&dir).unwrap();
  let response = host.handle(Request::get("/static/deep/x.txt").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::OK);
  let body = response.into_body().collect().await.unwrap().to_bytes();
  assert_eq!(&body[..], b"deep");
  let response = host.handle(Request::get("/static/app.js").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::OK);
}

async fn answered(host: &Host, method: &str, path: &str) -> (StatusCode, String) {
  let response = host.handle(Request::builder().method(method).uri(path).body(Bytes::new()).unwrap()).await;
  let status = response.status();
  let body = response.into_body().collect().await.unwrap().to_bytes();
  (status, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn a_static_root_with_a_fallback_answers_it_for_a_path_under_its_route_that_names_no_file() {
  let dir = app_dir_with("\n[[static]]\nroute = \"/play\"\ndir = \"play\"\nfallback = \"index.html\"\n\n[[static]]\nroute = \"/docs\"\ndir = \"docs\"\n");
  std::fs::create_dir_all(dir.join("play")).unwrap();
  std::fs::write(dir.join("play/index.html"), "<p>the game</p>").unwrap();
  std::fs::write(dir.join("play/main.js"), "run()").unwrap();
  std::fs::create_dir_all(dir.join("docs")).unwrap();
  std::fs::write(dir.join("docs/index.html"), "<p>the docs</p>").unwrap();
  let host = host_at(&dir).unwrap();
  for path in ["/play", "/play/", "/play/map", "/play/quests/3", "/play/quests/3/"] {
    assert_eq!(answered(&host, "GET", path).await, (StatusCode::OK, "<p>the game</p>".to_owned()), "{path}");
  }
  let head = host.handle(Request::head("/play/map").body(Bytes::new()).unwrap()).await;
  assert_eq!((head.status(), head.headers()["content-type"].to_str().unwrap()), (StatusCode::OK, "text/html"));
  assert_eq!(answered(&host, "GET", "/play/main.js").await, (StatusCode::OK, "run()".to_owned()));
  assert_eq!(answered(&host, "GET", "/play/missing.js").await.0, StatusCode::NOT_FOUND, "a missing asset still fails");
  let posted = answered(&host, "POST", "/play/map").await;
  assert!(posted.0 != StatusCode::OK && !posted.1.contains("the game"), "{posted:?}");
  for path in ["/playground", "/docs/guide", "/nowhere"] {
    let (status, body) = answered(&host, "GET", path).await;
    assert!(status == StatusCode::NOT_FOUND && !body.contains("the game") && !body.contains("the docs"), "{path}: {status} {body}");
  }
}

#[test]
fn a_fallback_on_the_root_route_or_outside_the_root_s_directory_is_refused() {
  for (row, expected) in [
    ("route = \"/\"\ndir = \"play\"\nfallback = \"index.html\"", "a root at `/` takes no `fallback`"),
    ("route = \"/play\"\ndir = \"play\"\nfallback = \"../secret.html\"", "`fallback` names a file inside the root"),
    ("route = \"/play\"\ndir = \"play\"\nfallback = \"/index.html\"", "`fallback` names a file inside the root"),
    ("route = \"/play\"\ndir = \"play\"\nfallback = \"\"", "`fallback` names a file inside the root"),
  ] {
    let dir = app_dir_with(&format!("\n[[static]]\n{row}\n"));
    let refused = host_at(&dir).err().map(|e| e.to_string()).unwrap_or_default();
    assert!(refused.contains(expected), "{row}: {refused}");
  }
}

const SHELF_PLAN: &str = r#"(plan 2)
(route /shelf
  (node 0
    shell#document
    (slot content
      (node 1
        routes/layout.tsx#default
        (source shelf.layout)
        (slot content (node 2 routes/shelf/page.tsx#default (source shelf.page)))
        (slot side (node 3 routes/slots/side/page.tsx#default (source shelf.side)))
        (slot late
          (node 4
            routes/slots/late/page.tsx#default
            (source shelf.late)
            (deferred)
            (fallback routes/slots/late/loading.tsx#default)))))))
(source shelf.layout lowered (module routes/layout.loader.ts) (body (ret (obj (name "The Shed")))))
(source shelf.page
  lowered
  (module routes/shelf/page.loader.ts)
  (body (ret (obj (tools (call shop list))))))
(source shelf.side lowered (module routes/slots/side/page.loader.ts) (body (ret (obj (who "Sam")))))
(source shelf.late
  lowered
  (module routes/slots/late/page.loader.ts)
  (body (ret (obj (day "Monday")))))
"#;

fn shelved() -> Arc<Host> {
  let dir = app_dir();
  write_plan(&dir, SHELF_PLAN);
  let transport =
    Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("drill"), Value::str("saw")])));
  let host = Host::from(dir.join("fsr.common.toml"))
    .unwrap()
    .services_over(transport)
    .build()
    .unwrap();
  Arc::new(host)
}

/// Every executable inline script a streamed document carries is fixed text the policy names by hash, so an enforced `script-src` lets a deferred segment fill its slot.
#[tokio::test]
async fn a_streamed_documents_scripts_are_all_hashed_into_the_policy() {
  use base64::Engine;
  use sha2::Digest;
  let dir = app_dir();
  write_plan(&dir, SHELF_PLAN);
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), format!("{toml}\n[document.csp]\ndefault-src = [\"'self'\"]\n")).unwrap();
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().services_over(Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("drill")])))).build().unwrap();
  let response = host.handle(Request::get("/shelf").body(Bytes::new()).unwrap()).await;
  let policy = response.headers().get("content-security-policy").and_then(|v| v.to_str().ok()).expect("a policy").to_owned();
  let html = body_of(response).await;
  let mut scripts = 0;
  for part in html.split("<script>").skip(1) {
    let text = &part[..part.find("</script>").expect("closed")];
    let hash = format!("'sha256-{}'", base64::engine::general_purpose::STANDARD.encode(sha2::Sha256::digest(text.as_bytes())));
    assert!(policy.contains(&hash), "{text:?} is not in {policy}");
    scripts += 1;
  }
  assert!(scripts >= 2, "the fill script and a fill call: {html}");
}

#[tokio::test]
async fn a_fragment_is_one_segment_as_markup_with_nothing_around_it() {
  let host = shelved();
  let page = host
    .render_to_string("/shelf", RenderMode::Fragment(None), SessionCell::default())
    .await
    .unwrap();
  assert!(page.contains("routes/shelf/page.tsx"), "the page's island is there: {page}");
  assert!(page.contains("drill"), "with its data: {page}");
  assert!(!page.contains("<!doctype html>") && !page.contains("<html"), "no shell: {page}");
  assert!(!page.contains("routes/layout.tsx"), "no layout: {page}");
  assert!(!page.contains("<!--sf-g:") && !page.contains("data-sf-segments"), "no delimiters and no sidecar: {page}");

  let side = host
    .render_to_string("/shelf", RenderMode::Fragment(Some("side".to_owned())), SessionCell::default())
    .await
    .unwrap();
  assert!(side.contains("routes/slots/side/page.tsx") && side.contains("Sam"), "{side}");
  assert!(!side.contains("routes/shelf/page.tsx"), "a slot fragment is the slot alone: {side}");

  let late = host
    .render_to_string("/shelf", RenderMode::Fragment(Some("late".to_owned())), SessionCell::default())
    .await
    .unwrap();
  assert!(late.contains("routes/slots/late/page.tsx") && late.contains("Monday"), "a deferred slot is resolved, not streamed: {late}");
  assert!(!late.contains("data-sf-slot") && !late.contains("loading.tsx"), "and no fallback is written: {late}");

  let missing = host
    .render_to_string("/shelf", RenderMode::Fragment(Some("nope".to_owned())), SessionCell::default())
    .await;
  assert!(matches!(&missing, Err(snapfire_fsr_host::HostError::NoSlot(name)) if name == "nope"), "{missing:?}");
}

#[tokio::test]
async fn the_edge_answers_a_fragment_from_the_query_and_a_missing_slot_with_not_found() {
  let host = shelved();
  let response = host
    .handle(Request::get("/shelf?__fragment=side").body(Bytes::new()).unwrap())
    .await;
  assert_eq!(response.status(), StatusCode::OK);
  assert_eq!(
    response.headers().get(header::CONTENT_TYPE).unwrap(),
    "text/html; charset=utf-8"
  );
  let body = body_of(response).await;
  assert!(body.contains("Sam") && !body.contains("<!doctype html>"), "{body}");

  let response = host
    .handle(Request::get("/shelf?__fragment").body(Bytes::new()).unwrap())
    .await;
  let body = body_of(response).await;
  assert!(body.contains("drill") && !body.contains("routes/layout.tsx"), "bare `__fragment` is the page: {body}");

  let response = host
    .handle(Request::get("/shelf?__fragment=nope").body(Bytes::new()).unwrap())
    .await;
  assert_eq!(response.status(), StatusCode::NOT_FOUND);
  assert_eq!(body_of(response).await, "no slot named `nope` on this route");

  let response = host
    .handle(Request::get("/nowhere?__fragment").body(Bytes::new()).unwrap())
    .await;
  assert_eq!(response.status(), StatusCode::NOT_FOUND, "a fragment of no route is not found like a document of one");
}

#[tokio::test]
async fn an_empty_fragment_value_is_the_page_like_the_bare_key() {
  let host = shelved();
  let response = host
    .handle(Request::get("/shelf?__fragment=&n=3&by=1").body(Bytes::new()).unwrap())
    .await;
  assert_eq!(response.status(), StatusCode::OK);
  let body = body_of(response).await;
  assert!(body.contains("drill") && !body.contains("routes/layout.tsx"), "`__fragment=` is the page: {body}");
}

#[tokio::test]
async fn an_empty_payload_value_asks_for_the_payload_like_the_bare_key() {
  let host = shelved();
  for query in ["__payload=", "n=3&__payload=&by=1", "%5F%5Fpayload"] {
    let response = host
      .handle(Request::get(format!("/shelf?{query}")).body(Bytes::new()).unwrap())
      .await;
    assert_eq!(
      response.headers().get(header::CONTENT_TYPE).unwrap(),
      "application/x-sf-payload+json; charset=utf-8",
      "{query}"
    );
  }
}

#[tokio::test]
async fn the_middleware_sees_a_payload_asked_for_with_an_empty_value() {
  let dir = app_dir();
  write_plan(&dir, SHELF_PLAN);
  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("drill")])));
  let host = Host::from(dir.join("fsr.common.toml"))
    .unwrap()
    .services_over(transport)
    .middleware(|ctx, input| async move {
      let payload = match &input {
        Value::Map(map) => matches!(map.get("payload"), Some(Value::Bool(true))),
        _ => false,
      };
      route_with(ctx, vec![("x-payload", payload.to_string())]).await
    })
    .build()
    .unwrap();
  for (query, expected) in [("__payload", "true"), ("__payload=", "true"), ("%5F%5Fpayload", "true"), ("__payloads", "false"), ("", "false")] {
    let response = host
      .handle(Request::get(format!("/shelf?{query}")).body(Bytes::new()).unwrap())
      .await;
    assert_eq!(response.headers().get("x-payload").unwrap(), expected, "{query}");
  }
}

#[tokio::test]
async fn an_action_path_decodes_only_a_percent_and_two_hex_digits() {
  let host = shelved();
  for (path, id) in [("/_sf/action/%a\u{e9}", "%a\u{e9}"), ("/_sf/action/%+1x", "%+1x"), ("/_sf/action/a%3Ab", "a:b")] {
    let response = host
      .handle(Request::post(path).header(header::CONTENT_TYPE, "application/json").body(Bytes::from("{}")).unwrap())
      .await;
    let body = body_of(response).await;
    assert!(body.contains(&format!("`{id}`")), "{path}: {body}");
  }
}

#[tokio::test]
async fn a_form_posted_from_a_fragment_is_sent_back_to_a_fragment() {
  let host = formed();
  let response = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
  let cookie = cookie_of(&response);
  let token = field(&body_of(response).await, "csrf_token").unwrap();
  let form = |path: &str, referer: &str, token: &str| {
    Request::post(path)
      .header(header::COOKIE, &cookie)
      .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
      .header(header::REFERER, referer)
      .body(Bytes::from(format!("word=hi&_csrf={token}")))
      .unwrap()
  };
  let response = host
    .handle(form("/_sf/action/remember?__fragment", "http://localhost/hello/norm?from=form", &token))
    .await;
  assert_eq!(response.status(), StatusCode::SEE_OTHER);
  assert_eq!(location(&response), "/hello/norm?from=form&__fragment");

  let token = fresh_token(&host, &cookie).await;
  let response = host
    .handle(form("/_sf/action/remember?__fragment=side", "http://localhost/hello/norm", &token))
    .await;
  assert_eq!(location(&response), "/hello/norm?__fragment=side");

  let token = fresh_token(&host, &cookie).await;
  let response = host
    .handle(form("/_sf/action/remember", "http://localhost/hello/norm", &token))
    .await;
  assert_eq!(location(&response), "/hello/norm", "a form posted from a document goes back to the document");
}

fn state_cookie_of(response: &http::Response<snapfire_fsr_host::Body>) -> Option<String> {
  response
    .headers()
    .get_all(header::SET_COOKIE)
    .iter()
    .filter_map(|v| v.to_str().ok())
    .find(|v| v.starts_with("sf_state="))
    .map(|v| v.split(';').next().unwrap_or(v).to_owned())
}

#[tokio::test]
async fn a_written_session_stamps_a_state_cookie_the_page_can_read() {
  let host = formed();
  let response = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
  let cookie = cookie_of(&response);
  assert!(state_cookie_of(&response).is_none(), "a session nothing wrote to moves nothing");
  let token = field(&body_of(response).await, "csrf_token").unwrap();

  let response = host
    .handle(Request::get("/hello/norm").header(header::COOKIE, &cookie).body(Bytes::new()).unwrap())
    .await;
  assert!(state_cookie_of(&response).is_none(), "nor does a read");

  let form = |body: String| {
    Request::post("/_sf/action/remember")
      .header(header::COOKIE, &cookie)
      .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
      .header(header::REFERER, "http://localhost/hello/norm")
      .body(Bytes::from(body))
      .unwrap()
  };
  let response = host.handle(form(format!("word=hi&_csrf={token}"))).await;
  let first = state_cookie_of(&response).expect("an action that wrote the session stamps the generation");
  let header = response
    .headers()
    .get_all(header::SET_COOKIE)
    .iter()
    .filter_map(|v| v.to_str().ok())
    .find(|v| v.starts_with("sf_state="))
    .unwrap()
    .to_owned();
  assert!(!header.contains("HttpOnly"), "the page reads it: {header}");
  assert!(header.contains("Path=/") && header.contains("SameSite=Lax") && header.contains("Max-Age="), "{header}");

  let token = fresh_token(&host, &cookie).await;
  let response = host.handle(form(format!("word=again&_csrf={token}"))).await;
  let second = state_cookie_of(&response).unwrap();
  assert_ne!(first, second, "every write is a new generation");
}

#[tokio::test]
async fn a_form_field_is_read_as_the_type_the_action_declares() {
  let host = formed();
  let response = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
  let cookie = cookie_of(&response);
  let html = body_of(response).await;
  let token = field(&html, "csrf_token").expect("csrf = always mints a token");

  let response = host
    .handle(
      Request::post("/_sf/action/index.bump")
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(header::REFERER, "http://localhost/hello/norm")
        .body(Bytes::from(format!("by=2&_csrf={token}")))
        .unwrap(),
    )
    .await;
  assert_eq!(response.status(), StatusCode::SEE_OTHER, "the form post was accepted");

  let response = host
    .handle(
      Request::post("/_sf/action/index.bump")
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Bytes::from(r#"{"by": 3}"#))
        .unwrap(),
    )
    .await;
  let body = response.into_body().collect().await.unwrap().to_bytes();
  assert_eq!(&body[..], b"5", "the form's `by` was added as the number 2, not appended as text");

  let token = fresh_token(&host, &cookie).await;
  let response = host
    .handle(
      Request::post("/_sf/action/index.bump")
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(header::REFERER, "http://localhost/hello/norm")
        .body(Bytes::from(format!("by=two&_csrf={token}")))
        .unwrap(),
    )
    .await;
  assert_eq!(
    response.status(),
    StatusCode::SEE_OTHER,
    "a browser is answered its page, refused or not"
  );

  let html = body_of(
    host
      .handle(
        Request::get("/hello/norm")
          .header(header::COOKIE, &cookie)
          .body(Bytes::new())
          .unwrap(),
      )
      .await,
  )
  .await;
  assert!(
    html.contains("action_failure"),
    "a field that is not the declared type is still refused, and the page says so: {html}"
  );

  let response = host
    .handle(
      Request::post("/_sf/action/index.bump")
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Bytes::from(r#"{"by": 0}"#))
        .unwrap(),
    )
    .await;
  let body = response.into_body().collect().await.unwrap().to_bytes();
  assert_eq!(&body[..], b"5", "and the refused post changed nothing");
}

#[tokio::test]
async fn a_route_handler_answers_the_response_it_returns() {
  let host = formed();
  let get = |path: &str| Request::get(path).body(Bytes::new()).unwrap();
  let response = host.handle(get("/robots.txt")).await;
  assert_eq!(response.status(), StatusCode::OK);
  assert_eq!(response.headers()[header::CONTENT_TYPE], "text/plain");
  assert_eq!(body_of(response).await, "User-agent: *\nAllow: /\n");

  let response = host.handle(get("/pixel")).await;
  assert_eq!(response.headers()[header::CONTENT_TYPE], "image/gif");
  assert_eq!(&response.into_body().collect().await.unwrap().to_bytes()[..], b"GIF");

  let response = host.handle(Request::post("/made").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::CREATED);
  assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
  assert_eq!(body_of(response).await, r#"{"id":7}"#);

  let response = host.handle(get("/away")).await;
  assert_eq!(response.status(), StatusCode::FOUND);
  assert_eq!(response.headers()[header::LOCATION], "https://auth.example/authorize");

  let response = host.handle(Request::post("/done").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::SEE_OTHER);
  assert_eq!(response.headers()[header::LOCATION], "/thanks");
}

#[tokio::test]
async fn a_route_handler_speaks_plain_json_both_ways() {
  let host = formed();
  let response = host.handle(Request::get("/counts").body(Bytes::new()).unwrap()).await;
  assert_eq!(body_of(response).await, r#"{"none":0,"half":0.5,"big":9007199254740993,"$":"x"}"#, "numbers as JSON writes them and an integer as its digits");

  let response = host
    .handle(Request::post("/echo").header(header::CONTENT_TYPE, "application/json").body(Bytes::from(r#"{"$":"f","v":1}"#)).unwrap())
    .await;
  assert_eq!(body_of(response).await, r#"{"$":"f","v":1}"#, "a `$` key is a key, not a tag");
}

#[tokio::test]
async fn a_method_a_route_does_not_export_is_answered_405_with_the_ones_it_does() {
  let host = formed();
  let response = host.handle(Request::put("/made").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
  assert_eq!(response.headers()[header::ALLOW], "POST");

  let response = host.handle(Request::delete("/robots.txt").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
  assert_eq!(response.headers()[header::ALLOW], "GET, HEAD");

  let response = host.handle(Request::head("/robots.txt").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::OK, "a GET handler answers HEAD");
  assert_eq!(response.headers()[header::CONTENT_TYPE], "text/plain");

  let response = host.handle(Request::put("/nowhere").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::NOT_FOUND, "a path no route claims is still not found");
}

#[tokio::test]
async fn work_after_the_response_runs_once_its_body_is_read() {
  let transport = Arc::new(Recording::over(MockTransport::new().returns("shop.list", Value::seq(Vec::new()))));
  let host = formed_over(transport.clone());
  let response = host.handle(Request::post("/later").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::OK);
  tokio::task::yield_now().await;
  assert!(transport.calls().is_empty(), "nothing runs while the response is unwritten");
  assert_eq!(body_of(response).await, r#"{"ok":true}"#);
  tokio::time::timeout(std::time::Duration::from_secs(5), host.after_settled()).await.expect("the work finishes");
  let calls: Vec<String> = transport.calls().into_iter().map(|(path, ..)| path).collect();
  assert_eq!(calls, ["shop.list"]);
}

#[tokio::test]
async fn a_route_handler_takes_a_form_the_way_an_action_does() {
  let host = formed();
  let response = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
  let cookie = cookie_of(&response);
  let token = field(&body_of(response).await, "csrf_token").expect("csrf = always mints a token");

  let response = host
    .handle(
      Request::post("/bump")
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Bytes::from(r#"{"by": 4}"#))
        .unwrap(),
    )
    .await;
  assert_eq!(body_of(response).await, r#"{"by":4}"#, "a handler answers its value as JSON");

  let response = host
    .handle(
      Request::post("/bump")
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Bytes::from(format!("by=4&_csrf={token}")))
        .unwrap(),
    )
    .await;
  assert_eq!(body_of(response).await, r#"{"by":4}"#, "a form field is read as the declared type, answered the same way");

  let response = host
    .handle(
      Request::post("/bump")
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Bytes::from("by=4&_csrf=nope"))
        .unwrap(),
    )
    .await;
  assert_eq!(response.status(), StatusCode::FORBIDDEN, "a form body carries the same csrf rule an action's does");
}

/// A step renders with nothing on the slot stack, so a slot in the markup
/// would come back as nothing and the patch would take its content out of
/// the document.
#[test]
fn a_lowered_island_step_refuses_a_slot_rather_than_answering_it_empty() {
  use snapfire_fsr_ir::{Component, IrEvaluator, Tmpl};
  let frame = Component {
    body: Vec::new(),
    render: Tmpl::Element { tag: "div".to_owned(), attrs: Vec::new(), children: vec![Tmpl::Slot("content".to_owned())] },
    state: Vec::new(),
    stores: Vec::new(),
    handlers: Vec::new(),
    owner: snapfire_fsr_ir::Owner::React,
    shadow: None, scope: None,
  };
  let evaluator = IrEvaluator::new([("src/Frame.tsx#Frame".to_owned(), frame)]);
  let Err((status, json)) = snapfire_fsr_host::island_step(Some(&evaluator), "src/Frame.tsx#Frame", br#"{"props":{},"state":{},"handler":null,"event":null}"#, "en") else {
    panic!("stepped");
  };
  assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
  assert!(json["message"].as_str().unwrap_or("").contains("renders the slot `content`"), "{json}");
}

fn evaluated(evaluator: &snapfire_fsr_ir::IrEvaluator, module: &str, props: ValueMap) -> String {
  use futures::StreamExt;
  use snapfire_fsr_runtime::{Chunk, Evaluator};
  let module: snapfire_fsr_core::ModuleId = module.parse().unwrap();
  let chunks: Vec<_> = futures::executor::block_on(evaluator.evaluate(&module, &props).collect());
  let nodes: Vec<snapfire_fsr_core::Node> = chunks
    .into_iter()
    .map(|chunk| match chunk {
      Ok(Chunk::Node(node)) => node,
      other => panic!("{other:?}"),
    })
    .collect();
  snapfire_fsr_payload::html_serialize(&snapfire_fsr_core::Node::Seq(nodes))
}

fn framed(children: Vec<snapfire_fsr_ir::Tmpl>) -> snapfire_fsr_ir::Component {
  snapfire_fsr_ir::Component {
    body: Vec::new(),
    render: snapfire_fsr_ir::Tmpl::Element { tag: "section".to_owned(), attrs: Vec::new(), children },
    state: Vec::new(),
    stores: Vec::new(),
    handlers: Vec::new(),
    owner: snapfire_fsr_ir::Owner::React,
    shadow: None, scope: None,
  }
}

#[test]
fn a_root_the_server_rendered_around_a_slot_is_marked_rendered() {
  use snapfire_fsr_ir::{IrEvaluator, Tmpl};
  let layout = framed(vec![Tmpl::Element { tag: "button".to_owned(), attrs: Vec::new(), children: vec![Tmpl::Text("menu".to_owned())] }, Tmpl::Slot("content".to_owned())]);
  let evaluator = IrEvaluator::new([("routes/layout.tsx#default".to_owned(), layout)]);
  let mut props = ValueMap::default();
  props.insert("$slots".to_owned(), Value::seq(vec![Value::str("content")]));
  let html = evaluated(&evaluator, "routes/layout.tsx#default", props);
  assert!(html.contains("data-sf-module=\"routes/layout.tsx#default\" data-sf-ssr>"), "{html}");
  assert!(html.contains("<button>menu</button>"), "{html}");
}

#[test]
fn a_root_whose_render_the_server_could_not_finish_is_left_to_the_browser() {
  use snapfire_fsr_ir::{IrEvaluator, Tmpl};
  let layout = framed(vec![Tmpl::Component { module: "src/Unlowered.tsx#Unlowered".to_owned(), props: Vec::new(), children: Vec::new(), id: 1, keyed: false }, Tmpl::Slot("content".to_owned())]);
  let evaluator = IrEvaluator::new([("routes/layout.tsx#default".to_owned(), layout)]);
  let mut props = ValueMap::default();
  props.insert("$slots".to_owned(), Value::seq(vec![Value::str("content")]));
  let html = evaluated(&evaluator, "routes/layout.tsx#default", props);
  assert!(html.contains("data-sf-module=\"routes/layout.tsx#default\">"), "{html}");
  assert!(!html.contains("data-sf-ssr"), "{html}");
  assert!(html.contains("<sf-s>"), "the slot region is still offered: {html}");
}

/// A handler lowered with a branch: the key it sets under the branch keeps
/// the state where the branch did not run and the action inside it is
/// dispatched only where it did.
#[test]
fn a_lowered_island_step_runs_a_handler_branch_both_ways() {
  use snapfire_fsr_ir::ast::Handler;
  use snapfire_fsr_ir::{Component, Entry, Expr, IrEvaluator, Lit, Stmt, Tmpl};
  let open = || Expr::var("open");
  let n = || Expr::var("n");
  let bumped = Expr::Arith(snapfire_fsr_ir::ArithOp::Add, Box::new(n()), Box::new(Expr::Lit(Lit::Int(1))));
  let gate = Component {
    body: vec![Stmt::Let { name: "n".to_owned(), expr: Expr::Lit(Lit::Int(0)) }, Stmt::Let { name: "open".to_owned(), expr: Expr::Lit(Lit::Bool(false)) }],
    render: Tmpl::Element { tag: "p".to_owned(), attrs: Vec::new(), children: vec![Tmpl::Expr(n())] },
    state: vec!["n".to_owned(), "open".to_owned()],
    stores: Vec::new(),
    handlers: vec![Handler {
      event: "click".to_owned(),
      body: vec![
        Stmt::If { cond: open(), then: vec![Stmt::Act { action: "desk.save".to_owned(), input: Expr::Object(vec![Entry::Field("n".to_owned(), n())]) }], r#else: Vec::new() },
        Stmt::Return(Expr::Object(vec![Entry::Field("n".to_owned(), Expr::Ternary(Box::new(open()), Box::new(bumped), Box::new(n())))])),
      ],
    }],
    owner: snapfire_fsr_ir::Owner::React,
    shadow: None, scope: None,
  };
  let evaluator = IrEvaluator::new([("src/Gate.tsx#Gate".to_owned(), gate)]);
  let step = |state: &str| {
    let body = format!(r#"{{"props":{{}},"state":{state},"handler":0,"event":null}}"#);
    snapfire_fsr_host::island_step(Some(&evaluator), "src/Gate.tsx#Gate", body.as_bytes(), "en").unwrap_or_else(|(status, json)| panic!("{status} {json}"))
  };
  let number = |value: Option<&Value>| match value {
    Some(Value::Int(i)) => *i as f64,
    Some(Value::F64(f)) => *f,
    other => panic!("{other:?}"),
  };
  let closed = step(r#"{"n":2,"open":false}"#);
  assert_eq!(number(closed.state.get("n")), 2.0, "the key set only under the branch is the state as it stood");
  assert!(closed.acts.is_empty(), "the action under the branch was not called: {:?}", closed.acts);
  assert!(closed.html.contains(">2<"), "{}", closed.html);
  let opened = step(r#"{"n":2,"open":true}"#);
  assert_eq!(number(opened.state.get("n")), 3.0);
  assert_eq!(opened.acts.len(), 1, "{:?}", opened.acts);
  assert_eq!(opened.acts[0].0, "desk.save");
  let Value::Map(input) = &opened.acts[0].1 else { panic!("{:?}", opened.acts) };
  assert_eq!(number(input.get("n")), 2.0, "the input read the state before the patch");
  assert!(opened.html.contains(">3<"), "{}", opened.html);
}

/// A handler token naming a component inside the island reaches that
/// component's handler and its state under the address.
#[test]
fn a_lowered_island_step_reaches_a_component_inside_it_by_address() {
  use snapfire_fsr_ir::ast::Handler;
  use snapfire_fsr_ir::{Component, Entry, Expr, IrEvaluator, Lit, Stmt, Tmpl};
  let bump = |name: &str| Handler { event: "click".to_owned(), body: vec![Stmt::Return(Expr::Object(vec![Entry::Field(name.to_owned(), Expr::Arith(snapfire_fsr_ir::ArithOp::Add, Box::new(Expr::var(name)), Box::new(Expr::Lit(Lit::Int(1)))))]))] };
  let inner = Component {
    body: vec![Stmt::Let { name: "x".to_owned(), expr: Expr::var("$props").field("start") }],
    render: Tmpl::Element { tag: "i".to_owned(), attrs: vec![Entry::Field("$on:click".to_owned(), Expr::Lit(Lit::Int(0)))], children: vec![Tmpl::Expr(Expr::var("x"))] },
    state: vec!["x".to_owned()],
    stores: Vec::new(),
    handlers: vec![bump("x")],
    owner: snapfire_fsr_ir::Owner::React,
    shadow: None, scope: None,
  };
  let widget = Component {
    body: vec![Stmt::Let { name: "n".to_owned(), expr: Expr::Lit(Lit::Int(1)) }],
    render: Tmpl::Element {
      tag: "div".to_owned(),
      attrs: Vec::new(),
      children: vec![Tmpl::Component { module: "src/Inner.tsx#Inner".to_owned(), props: vec![Entry::Field("start".to_owned(), Expr::var("n"))], children: Vec::new(), id: 1, keyed: true }],
    },
    state: vec!["n".to_owned()],
    stores: Vec::new(),
    handlers: vec![bump("n")],
    owner: snapfire_fsr_ir::Owner::React,
    shadow: None, scope: None,
  };
  let evaluator = IrEvaluator::new([("src/Widget.tsx#Widget".to_owned(), widget), ("src/Inner.tsx#Inner".to_owned(), inner)]);
  let step = |body: &str| snapfire_fsr_host::island_step(Some(&evaluator), "src/Widget.tsx#Widget", body.as_bytes(), "en");
  let stepped = step(r#"{"props":{},"state":{"n":1,"c1/x":1},"handler":"c1/0","event":null}"#).unwrap_or_else(|(status, json)| panic!("{status} {json}"));
  let number = |value: Option<&Value>| match value {
    Some(Value::Int(i)) => *i as f64,
    Some(Value::F64(f)) => *f,
    other => panic!("{other:?}"),
  };
  assert_eq!(number(stepped.state.get("c1/x")), 2.0);
  assert_eq!(number(stepped.state.get("n")), 1.0);
  assert!(stepped.html.contains("<i data-sf-on=\"click:c1/0\">2</i>"), "{}", stepped.html);
  let refused = |body: &str| match step(body) {
    Err((status, json)) => (status, json),
    Ok(_) => panic!("stepped"),
  };
  let (status, json) = refused(r#"{"props":{},"state":{},"handler":"c9/0","event":null}"#);
  assert_eq!(status, StatusCode::NOT_FOUND, "{json}");
  let (status, json) = refused(r#"{"props":{},"state":{},"handler":"c1/x","event":null}"#);
  assert_eq!(status, StatusCode::BAD_REQUEST, "{json}");
  let (status, json) = refused(r#"{"props":{},"state":{"y":1},"handler":null,"event":null}"#);
  assert_eq!(status, StatusCode::BAD_REQUEST, "a bare key the island lacks is still refused: {json}");
  let carried = step(r#"{"props":{},"state":{"c1/x":5},"handler":null,"event":null}"#).unwrap_or_else(|(status, json)| panic!("{status} {json}"));
  assert_eq!(number(carried.state.get("c1/x")), 5.0, "an addressed key passes the check and the render reads it");
}

const BLOG_PLAN: &str = r#"(plan 2)
(route /blog
  (node 0 shell#document (slot content (node 1 routes/blog/page.tsx#default (source blog)))))
(route |/blog/{slug}|
  (node 0 shell#document (slot content (node 1 routes/blog/post/page.tsx#default (source post)))))
(route |/me/{slug}|
  (node 0 shell#document (slot content (node 1 routes/me/page.tsx#default (source mine)))))
(source blog
  lowered
  (module routes/blog/page.loader.ts)
  (body (ret (obj (posts (arr (: "hello") (: "world")))))))
(source post
  lowered
  (module routes/blog/post/page.loader.ts)
  (body (ret (obj (slug (param slug)))))
  (paths (ret (arr (: (obj (slug "hello"))) (: (obj (slug "world")))))))
(source mine
  lowered
  (module routes/me/page.loader.ts)
  (body (ret (obj (slug (param slug)) (who (?? (identity subject) "anonymous")))))
  (paths (ret (arr (: (obj (slug "a")))))))
(component routes/blog/page.tsx#default (owner react) (render (el h1 () "blog")))
(component
  routes/blog/post/page.tsx#default
  (owner react)
  (render (el h1 () "post " {(. $props slug)})))
(component routes/me/page.tsx#default
  (owner react)
  (render (el p () {(. $props who)} " at " {(. $props slug)})))
"#;

fn blog_dir() -> PathBuf {
  let dir = identified_dir(USERS);
  write_plan(&dir, BLOG_PLAN);
  dir
}

#[tokio::test]
async fn a_route_with_paths_is_prerendered_once_per_set_per_locale() {
  let out = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-host-prerender-{}-{}", std::process::id(), rand_suffix()));
  let host = Host::from(production(blog_dir()).join("fsr.common.toml")).unwrap().prerendered(&out).build().unwrap();
  assert_eq!(host.prerenderable(), vec!["/blog".to_owned(), "/blog/{slug}".to_owned()], "{}", host.report());
  assert_eq!(host.prerenderable_anonymous(), vec!["/me/{slug}".to_owned()]);
  assert!(host.report().to_string().contains("/blog/{slug}") && host.report().to_string().contains("per paths"), "{}", host.report());

  let written = host.prerender(&out).await.unwrap();
  let served: Vec<&str> = written.iter().map(|(p, _)| p.as_str()).collect();
  for path in ["/blog", "/blog/hello", "/blog/world", "/fr_FR/blog/hello", "/fr_FR/blog/world", "/me/a"] {
    assert_eq!(served.iter().filter(|p| **p == path).count(), 2, "a document and a payload for {path}: {served:?}");
  }
  assert!(!served.contains(&"/blog/{slug}"), "{served:?}");
  assert!(out.join("blog/hello/index.html").is_file());
  assert!(out.join("fr_FR/blog/world/index.payload").is_file());
  assert!(out.join(snapfire_fsr_host::WRITTEN_FILE).is_file());
  assert!(host.prerendered("/blog/world", RenderMode::Html).unwrap().contains("world</h1>"));
  assert_eq!(host.prerendered("/blog/nope", RenderMode::Html), None, "a slug outside the set has no file");

  let response = host.handle(Request::get("/blog/hello").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.headers().get("x-sf-prerendered").unwrap(), "1");
  assert!(body_of(response).await.contains("hello</h1>"));
  let response = host.handle(Request::get("/blog/nope").body(Bytes::new()).unwrap()).await;
  assert!(response.headers().get("x-sf-prerendered").is_none(), "a slug outside the set renders live");
  assert!(body_of(response).await.contains("nope</h1>"));
  let _ = std::fs::remove_dir_all(&out);
}

#[tokio::test]
async fn an_identified_visitor_on_an_expanded_anonymous_route_renders_live() {
  let out = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-host-prerender-{}-{}", std::process::id(), rand_suffix()));
  let host = Host::from(production(blog_dir()).join("fsr.common.toml")).unwrap().prerendered(&out).build().unwrap();
  host.prerender(&out).await.unwrap();
  let host = Arc::new(host);

  let response = host.handle(Request::get("/me/a").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.headers().get("x-sf-prerendered").unwrap(), "1");
  assert!(body_of(response).await.contains("anonymous"));

  let response = host.handle(Request::get("/auth/login?return_to=/me/a").body(Bytes::new()).unwrap()).await;
  let cookie = cookie_of(&response);
  let response = host
    .handle(
      Request::post("/auth/callback")
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Bytes::from("user=alice&password=wonder"))
        .unwrap(),
    )
    .await;
    let cookie = cookie_of(&response);
  assert_eq!(response.status(), StatusCode::SEE_OTHER);
  let response = host.handle(Request::get("/me/a").header(header::COOKIE, &cookie).body(Bytes::new()).unwrap()).await;
  assert!(response.headers().get("x-sf-prerendered").is_none(), "a signed-in visitor is rendered live");
  assert!(body_of(response).await.contains("alice"));
  let response = host.handle(Request::get("/blog/hello").header(header::COOKIE, &cookie).body(Bytes::new()).unwrap()).await;
  assert_eq!(response.headers().get("x-sf-prerendered").unwrap(), "1", "a route reading nothing serves its file to everyone");
  let _ = std::fs::remove_dir_all(&out);
}

#[tokio::test]
async fn a_set_dropped_from_paths_leaves_no_file_behind() {
  let out = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-host-prerender-{}-{}", std::process::id(), rand_suffix()));
  let dir = blog_dir();
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().prerendered(&out).build().unwrap();
  host.prerender(&out).await.unwrap();
  assert!(out.join("blog/world/index.html").is_file());
  std::fs::write(out.join("blog/keep.txt"), "mine").unwrap();

  let mut plan = snapfire_fsr_plan::Manifest::from_text(BLOG_PLAN).unwrap();
  plan.sources[1].paths = Some(body(r#"(ret (arr (: (obj (slug "hello")))))"#));
  write_manifest(&dir, &plan);
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().prerendered(&out).build().unwrap();
  host.prerender(&out).await.unwrap();
  assert!(out.join("blog/hello/index.html").is_file());
  assert!(!out.join("blog/world").exists(), "the dropped set's directory is gone");
  assert!(!out.join("fr_FR/blog/world").exists());
  assert_eq!(std::fs::read_to_string(out.join("blog/keep.txt")).unwrap(), "mine", "a file the run never wrote survives");
  assert_eq!(host.prerendered("/blog/world", RenderMode::Html), None);
  let _ = std::fs::remove_dir_all(&out);
}

const CONSOLE_PLAN: &str = r#"(plan 2)
(route /help
  (node 0
    shell#document
    (slot content
      (node 1
        routes/layout.tsx#default
        (source layout)
        (cache-key routes/layout.tsx#default)
        (slot content
          (node 2
            routes/help/page.tsx#default
            (source help)
            (cache-key routes/help/page.tsx#default)))))))
(source layout
  lowered
  (module routes/layout.loader.ts)
  (body (ret (obj (who (?? (session user) "nobody"))))))
(source help lowered (module routes/help/page.loader.ts) (body (ret (obj (title "Help")))))
(component routes/layout.tsx#default
  (owner react)
  (render (el div ((data-who (. $props who))) (slot content))))
(component routes/help/page.tsx#default (owner react) (render (el h1 () {(. $props title)})))
"#;

#[tokio::test]
async fn a_build_renders_a_fixed_page_under_a_session_reading_layout_and_a_boot_serves_it() {
  let out = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-host-prerender-{}-{}", std::process::id(), rand_suffix()));
  let dir = production(identified_dir(USERS));
  write_plan(&dir, CONSOLE_PLAN);
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().prerendered(&out).build().unwrap();
  assert!(host.prerenderable().is_empty(), "the layout reads the session: {}", host.report());
  let report = host.report().to_string();
  assert!(report.contains("render    /help") && report.contains("routes/help/page.tsx#default not rendered"), "{report}");

  let written = host.prerender(&out).await.unwrap();
  assert!(written.iter().any(|(name, _)| name == snapfire_fsr_host::RENDERS_FILE), "{written:?}");
  let renders = std::fs::read_to_string(out.join(snapfire_fsr_host::RENDERS_FILE)).unwrap();
  assert!(renders.contains("routes/help/page.tsx#default|"), "keyed by the page: {renders}");

  std::fs::write(out.join(snapfire_fsr_host::RENDERS_FILE), renders.replace("<h1>Help</h1>", "<h1>Help from the build</h1>")).unwrap();
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().prerendered(&out).build().unwrap();
  assert_eq!(host.report().rendered, 2, "one entry per locale: {}", host.report());
  let response = host.handle(Request::get("/help").body(Bytes::new()).unwrap()).await;
  assert!(response.headers().get("x-sf-prerendered").is_none(), "the document is rendered live");
  let html = body_of(response).await;
  assert!(html.contains("<h1>Help from the build</h1>") && html.contains("data-who=\"nobody\""), "the page comes from the build's render inside the live layout: {html}");

  let mut plan = snapfire_fsr_plan::Manifest::from_text(CONSOLE_PLAN).unwrap();
  let snapfire_fsr_ir::Tmpl::Element { tag, .. } = &mut plan.components[1].body.render else { panic!("the page renders an element") };
  *tag = "h2".to_owned();
  write_manifest(&dir, &plan);
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().prerendered(&out).build().unwrap();
  assert_eq!(host.report().rendered, 0, "another build's renders are not read: {}", host.report());
  let html = body_of(host.handle(Request::get("/help").body(Bytes::new()).unwrap()).await).await;
  assert!(html.contains("<h2>Help</h2>"), "the changed plan renders live: {html}");

  let host = Host::from(dir.join("fsr.common.toml")).unwrap().build().unwrap();
  let html = body_of(host.handle(Request::get("/help").body(Bytes::new()).unwrap()).await).await;
  assert!(html.contains("<h2>Help</h2>"), "without the directory the page renders live: {html}");
  let _ = std::fs::remove_dir_all(&out);
}

const BOARD_PLAN: &str = r#"(plan 2)
(route /board
  (node 0 shell#document (slot content (node 1 routes/board/page.tera#default (source board)))))
(source board
  lowered
  (module routes/board/page.loader.ts)
  (body (ret (obj (title "Board") (items (call shop list))))))
"#;

#[cfg(feature = "tera")]
#[tokio::test]
async fn a_template_route_is_rendered_by_the_stock_host_from_the_file_under_the_app() {
  let dir = app_dir();
  write_plan(&dir, BOARD_PLAN);
  std::fs::create_dir_all(dir.join("routes/board")).unwrap();
  std::fs::create_dir_all(dir.join("templates")).unwrap();
  std::fs::write(dir.join("templates/nav.tera"), "<nav>{{ title }}</nav>").unwrap();
  std::fs::write(dir.join("routes/board/page.tera"), "{% include \"templates/nav.tera\" %}<h1>{{ title }}</h1><ul>{% for item in items %}<li>{{ item }}</li>{% endfor %}</ul>").unwrap();
  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a"), Value::str("b")])));
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().services_over(transport).build().unwrap();
  let response = host.handle(Request::get("/board").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::OK);
  let html = body_of(response).await;
  assert!(html.contains("<nav>Board</nav><h1>Board</h1><ul><li>a</li><li>b</li></ul>"), "the loader's object is the template's context and a partial resolves by its path: {html}");

  std::fs::remove_file(dir.join("routes/board/page.tera")).unwrap();
  let err = Host::from(dir.join("fsr.common.toml")).unwrap().build().err().expect("refused");
  assert!(matches!(err, snapfire_fsr_host::HostError::TemplateMissing(ref m) if m == "routes/board/page.tera#default"), "{err}");
}

#[cfg(not(feature = "tera"))]
#[tokio::test]
async fn a_plan_naming_a_template_is_refused_without_the_feature() {
  let dir = app_dir();
  write_plan(&dir, BOARD_PLAN);
  let err = Host::from(dir.join("fsr.common.toml")).unwrap().build().err().expect("refused");
  assert!(matches!(err, snapfire_fsr_host::HostError::Uncovered(ref m) if m == "routes/board/page.tera#default"), "{err}");
}

mod rust_service {
  use std::sync::Arc;

  use snapfire_fsr_host::{Host, HostError};
  use snapfire_fsr_macros::service;

  #[derive(Clone)]
  pub struct Shop;

  #[service]
  impl Shop {
    pub fn list(&self) -> Vec<String> {
      vec!["a".to_owned(), "b".to_owned()]
    }
  }

  #[derive(Clone)]
  pub struct WrongShop;

  #[service]
  impl WrongShop {
    pub fn list(&self) -> Vec<u32> {
      vec![1]
    }
  }

  #[test]
  fn a_rust_service_agreeing_with_the_contracts_directory_serves_under_its_name() {
    let dir = super::app_dir();
    let host = Host::from(dir.join("fsr.common.toml")).unwrap().service(Arc::new(Shop)).build().unwrap();
    let report = host.report().to_string();
    assert!(report.contains("services  shop                   rust        host::rust_service::Shop"), "{report}");
    let handle = host.services().bind_anonymous();
    let answered = futures::executor::block_on(handle.call("shop", "list", Default::default())).unwrap();
    assert_eq!(answered, snapfire_fsr_core::Value::seq(vec![snapfire_fsr_core::Value::str("a"), snapfire_fsr_core::Value::str("b")]));
    std::fs::remove_dir_all(&dir).unwrap();
  }

  #[test]
  fn a_rust_service_disagreeing_with_the_contracts_directory_refuses_to_boot() {
    let dir = super::app_dir();
    std::fs::write(
      dir.join("generated/contracts/wrong_shop.json"),
      r#"{ "services": { "wrong_shop": { "methods": { "list": { "params": [], "returns": { "list": "str" } } } } } }"#,
    )
    .unwrap();
    let err = match Host::from(dir.join("fsr.common.toml")).unwrap().service(Arc::new(WrongShop)).build() {
      Ok(_) => panic!("a differing contract boots"),
      Err(e) => e,
    };
    assert!(matches!(&err, HostError::Service(name, _) if name == "wrong_shop"), "{err}");
    assert!(err.to_string().contains("service `wrong_shop`: service `wrong_shop` is already defined and `host::rust_service::WrongShop` defines it again; the contracts directory and the Rust disagree, so run fsr build"), "{err}");
    std::fs::remove_dir_all(&dir).unwrap();
  }
}

mod csrf_schemes {
  use std::sync::Arc;

  use bytes::Bytes;
  use http::{header, Request, StatusCode};
  use snapfire_fsr_core::Value;
  use snapfire_fsr_host::Host;
  use snapfire_fsr_service::MockTransport;
  use snapfire_fsr_session::PerSession;

  use super::{body_of, cookie_of, field, formed_dir, fresh_token};

  fn formed_with(scheme_lines: &str) -> Arc<Host> {
    let dir = formed_dir();
    let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap().replace("csrf = \"always\"", &format!("csrf = \"always\"\n{scheme_lines}"));
    std::fs::write(dir.join("fsr.common.toml"), toml).unwrap();
    let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
    Arc::new(Host::from(dir.join("fsr.common.toml")).unwrap().services_over(transport).build().unwrap())
  }

  fn post(cookie: &str, token: &str) -> Request<Bytes> {
    Request::post("/_sf/action/index.bump")
      .header(header::COOKIE, cookie)
      .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
      .header(header::REFERER, "http://localhost/hello/norm")
      .body(Bytes::from(format!("by=1&_csrf={token}")))
      .unwrap()
  }

  #[tokio::test]
  async fn the_derived_scheme_keeps_one_token_for_the_sessions_life() {
    let host = formed_with("csrf_scheme = \"derived\"");
    let response = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
    let cookie = cookie_of(&response);
    let token = field(&body_of(response).await, "csrf_token").unwrap();
    assert_eq!(fresh_token(&host, &cookie).await, token, "every render carries the same token");
    assert_eq!(host.handle(post(&cookie, &token)).await.status(), StatusCode::SEE_OTHER);
    assert_eq!(host.handle(post(&cookie, &token)).await.status(), StatusCode::SEE_OTHER, "not single use");
  }

  #[tokio::test]
  async fn a_scheme_on_the_builder_wins_over_the_configuration() {
    let dir = formed_dir();
    let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
    let host = Host::from(dir.join("fsr.common.toml")).unwrap().services_over(transport).csrf(Arc::new(PerSession::new())).build().unwrap();
    let response = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
    let cookie = cookie_of(&response);
    let token = field(&body_of(response).await, "csrf_token").unwrap();
    assert_eq!(token.len(), 64);
    assert_eq!(fresh_token(&host, &cookie).await, token, "one token per session");
    assert_eq!(host.handle(post(&cookie, &token)).await.status(), StatusCode::SEE_OTHER);
    assert_eq!(host.handle(post(&cookie, &token)).await.status(), StatusCode::SEE_OTHER);
  }

  #[tokio::test]
  async fn single_use_keeps_the_configured_number_of_forms_open() {
    let host = formed_with("csrf_outstanding = 2");
    let response = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
    let cookie = cookie_of(&response);
    let first = field(&body_of(response).await, "csrf_token").unwrap();
    let second = fresh_token(&host, &cookie).await;
    let third = fresh_token(&host, &cookie).await;
    assert_eq!(host.handle(post(&cookie, &first)).await.status(), StatusCode::FORBIDDEN, "the oldest fell off");
    assert_eq!(host.handle(post(&cookie, &second)).await.status(), StatusCode::SEE_OTHER);
    assert_eq!(host.handle(post(&cookie, &third)).await.status(), StatusCode::SEE_OTHER);
  }

  #[test]
  fn a_scheme_name_the_host_does_not_know_refuses_to_start() {
    let dir = formed_dir();
    let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap().replace("csrf = \"always\"", "csrf = \"always\"\ncsrf_scheme = \"rotating\"");
    std::fs::write(dir.join("fsr.common.toml"), toml).unwrap();
    let err = match Host::from(dir.join("fsr.common.toml")) {
      Ok(_) => panic!("an unknown scheme booted"),
      Err(e) => e.to_string(),
    };
    assert!(err.contains("session.csrf_scheme `rotating` is not a choice; single_use, session or derived"), "{err}");
  }
}

#[tokio::test]
async fn signing_in_rotates_the_csrf_token() {
  let dir = identified_dir(USERS);
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap().replace("csrf = \"identified\"", "csrf = \"always\"");
  std::fs::write(dir.join("fsr.common.toml"), toml).unwrap();
  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().services_over(transport).build().unwrap();

  let response = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
  let cookie = cookie_of(&response);
  let before = field(&body_of(response).await, "csrf_token").expect("a token before sign-in under csrf = always");
  host.handle(Request::get("/login").header(header::COOKIE, &cookie).body(Bytes::new()).unwrap()).await;

  let response = host
    .handle(
      Request::post("/auth/callback")
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Bytes::from("user=alice&password=wonder"))
        .unwrap(),
    )
    .await;
  assert_eq!(response.status(), StatusCode::SEE_OTHER);

  let logout = |token: &str| {
    Request::post("/auth/logout")
      .header(header::COOKIE, &cookie)
      .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
      .body(Bytes::from(format!("_csrf={token}")))
      .unwrap()
  };
  assert_eq!(host.handle(logout(&before)).await.status(), StatusCode::FORBIDDEN, "a token learned before sign-in is worthless after");
  let after = fresh_token(&host, &cookie).await;
  assert_eq!(host.handle(logout(&after)).await.status(), StatusCode::SEE_OTHER);
}

mod secrets {
  use super::*;
  use snapfire_fsr_host::Loader;

  const ENCRYPTED_KEY: &str = r#"key = { ".c5encval" = ["base64", "app", "dGVzdC1rZXk="] }"#;

  fn encrypted_dir() -> PathBuf {
    let dir = app_dir();
    let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
    std::fs::write(dir.join("fsr.common.toml"), toml.replace("key = \"test-key\"", ENCRYPTED_KEY)).unwrap();
    dir
  }

  #[test]
  fn a_c5encval_in_the_configuration_decrypts_with_a_key_beside_it() {
    let dir = encrypted_dir();
    std::fs::create_dir_all(dir.join("private_keys")).unwrap();
    std::fs::write(dir.join("private_keys/app.txt"), "unused by base64").unwrap();
    let builder = Host::from(dir.join("fsr.common.toml")).unwrap();
    assert_eq!(builder.config().session.key.as_ref().map(snapfire_fsr_host::config::Secret::expose), Some("test-key"));
    builder.build().unwrap();
  }

  /// `app_dir` with `[session] key` sealed to a new group key under `name`, and the group's opening key.
  fn sealed_dir(name: &str) -> (PathBuf, fibre_crypt::seal::OpeningKey) {
    let group = fibre_crypt::seal::OpeningKey::generate().unwrap();
    let sealed = group.sealing_key().seal(b"c5encval", b"sealed-key").unwrap();
    let value = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, sealed);
    let dir = app_dir();
    let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
    std::fs::write(dir.join("fsr.common.toml"), toml.replace("key = \"test-key\"", &format!(r#"key = {{ ".c5encval" = ["x25519_mlkem768", "{name}", "{value}"] }}"#))).unwrap();
    (dir, group)
  }

  #[test]
  fn a_value_sealed_to_a_group_key_opens_with_the_key_file_beside_it() {
    let (dir, group) = sealed_dir("group");
    std::fs::create_dir_all(dir.join("private_keys")).unwrap();
    std::fs::write(dir.join("private_keys/group.txt"), group.to_text().as_bytes()).unwrap();
    let builder = Host::from(dir.join("fsr.common.toml")).unwrap();
    assert_eq!(builder.config().session.key.as_ref().map(snapfire_fsr_host::config::Secret::expose), Some("sealed-key"));
  }

  #[test]
  fn a_value_sealed_to_a_group_key_opens_with_the_key_in_the_environment() {
    let (dir, group) = sealed_dir("fleet");
    let seeds = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, group.to_text().strip_prefix(fibre_crypt::seal::SECRET_PREFIX).unwrap()).unwrap();
    unsafe { std::env::set_var("C5_SECRETKEY_FLEET", base64::Engine::encode(&base64::engine::general_purpose::STANDARD, seeds)) };
    let builder = Host::from(dir.join("fsr.common.toml")).unwrap();
    assert_eq!(builder.config().session.key.as_ref().map(snapfire_fsr_host::config::Secret::expose), Some("sealed-key"));
  }

  #[test]
  fn a_value_sealed_to_another_group_fails_the_load() {
    let (dir, _) = sealed_dir("group");
    std::fs::create_dir_all(dir.join("private_keys")).unwrap();
    std::fs::write(dir.join("private_keys/group.txt"), fibre_crypt::seal::OpeningKey::generate().unwrap().to_text().as_bytes()).unwrap();
    let err = match Host::from(dir.join("fsr.common.toml")) {
      Ok(_) => panic!("loaded with the wrong key"),
      Err(e) => e.to_string(),
    };
    assert!(err.contains("session.key") && err.contains("decrypt"), "{err}");
  }

  #[test]
  fn a_value_with_no_key_to_decrypt_it_fails_the_load() {
    let dir = encrypted_dir();
    let err = match Host::from(dir.join("fsr.common.toml")) {
      Ok(_) => panic!("loaded without a key"),
      Err(e) => e.to_string(),
    };
    assert!(err.contains("session.key") && err.contains("decrypt"), "{err}");
  }

  #[test]
  fn the_secrets_hook_names_another_key_directory() {
    let dir = encrypted_dir();
    let elsewhere = dir.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(elsewhere.join("app.txt"), "unused by base64").unwrap();
    let keys = elsewhere.clone();
    let loader = Loader::at(dir.join("fsr.common.toml")).secrets(move |s| s.secret_keys_path = Some(keys.clone()));
    assert_eq!(loader.config().unwrap().session.key.as_ref().map(snapfire_fsr_host::config::Secret::expose), Some("test-key"));
    assert!(Loader::at(dir.join("fsr.common.toml")).config().is_err(), "the default key directory does not exist");
  }

  #[test]
  fn a_mount_loader_carries_the_shell_s_secrets_and_none_of_its_extra_files() {
    let shell = app_dir();
    std::fs::write(shell.join("extra.toml"), "[document]\ntitle = \"Extra\"\n").unwrap();
    let site = encrypted_dir();
    let keys = shell.join("keys");
    std::fs::create_dir_all(&keys).unwrap();
    std::fs::write(keys.join("app.txt"), "unused by base64").unwrap();
    let loader = Loader::at(shell.join("fsr.common.toml"))
      .extra("extra.toml")
      .secrets(move |s| s.secret_keys_path = Some(keys.clone()));
    assert_eq!(loader.config().unwrap().document.title.literal(), "Extra");
    let mounted = loader.mount(site.join("fsr.common.toml")).config().unwrap();
    assert_eq!(mounted.session.key.as_ref().map(snapfire_fsr_host::config::Secret::expose), Some("test-key"));
    assert_eq!(mounted.document.title.literal(), "Test <app>");
  }
}

mod reload_paths {
  use super::*;

  #[test]
  fn a_host_with_no_reloader_rereads_its_artifact() {
    let dir = app_dir();
    let host = Host::from(dir.join("fsr.common.toml")).unwrap().build().unwrap();
    let patterns = |host: &Host| host.report().app.routes.iter().map(|r| r.0.clone()).collect::<Vec<_>>();
    assert!(!patterns(&host).contains(&"/reread".to_owned()));
    write_plan(&dir, &format!("{PLAN}(route /reread (node 0 shell#document (slot content (node 1 routes/feed/page.tsx#default))))\n"));
    host.reload().unwrap();
    assert!(patterns(&host).contains(&"/reread".to_owned()), "{:?}", patterns(&host));
  }

  #[tokio::test]
  async fn a_host_given_services_and_no_reloader_reloads_onto_the_same_services() {
    let (host, transport) = super::host();
    host.reload().unwrap_or_else(|e| panic!("{e}"));
    host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
    assert!(transport.calls().iter().any(|(name, _, _)| name.contains("list")), "the rebuilt tables call the transport the builder was given: {:?}", transport.calls());
  }

  #[test]
  fn a_host_from_an_artifact_in_memory_refuses_to_reload_by_name() {
    let dir = app_dir();
    let config = snapfire_fsr_host::Config::load(dir.join("fsr.common.toml")).unwrap();
    let host = Host::from_config(config).unwrap().build().unwrap();
    let e = host.reload().unwrap_err().to_string();
    assert!(e.contains("in memory") && e.contains("reloader"), "{e}");
  }
}

mod key_rotation {
  use super::*;
  use snapfire_fsr_session::{CookieCodec, HmacCodec, Keyring, SessionId};

  fn cookie_under(key: &[u8], id: &str) -> String {
    format!("sf_session={}", HmacCodec::new(key).encode(&SessionId(id.to_owned())))
  }

  fn session_cookie_of(response: &http::Response<snapfire_fsr_host::Body>) -> Option<String> {
    response
      .headers()
      .get_all(header::SET_COOKIE)
      .iter()
      .filter_map(|v| v.to_str().ok())
      .find_map(|v| v.strip_prefix("sf_session=").map(|rest| rest.split(';').next().unwrap_or(rest).to_owned()))
  }

  fn with_session(dir: &std::path::Path, session: &str) {
    let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
    std::fs::write(dir.join("fsr.common.toml"), toml.replace("key = \"test-key\"", session)).unwrap();
  }

  async fn get_with(host: &Host, cookie: &str) -> http::Response<snapfire_fsr_host::Body> {
    host.handle(Request::get("/hello/x").header(header::COOKIE, cookie).body(Bytes::new()).unwrap()).await
  }

  #[tokio::test]
  async fn a_cookie_under_a_previous_key_is_accepted_and_set_again_under_the_current_one() {
    let dir = app_dir();
    with_session(&dir, "key = \"new-key\"\nprevious_keys = [\"test-key\"]");
    let host = host_at(&dir).unwrap();
    let response = get_with(&host, &cookie_under(b"test-key", "s1")).await;
    assert_eq!(response.status(), StatusCode::OK);
    let reset = session_cookie_of(&response).expect("set again under the current key");
    assert_eq!(HmacCodec::new(b"new-key").decode(&reset), Some(SessionId("s1".to_owned())));
    let response = get_with(&host, &format!("sf_session={reset}")).await;
    assert!(session_cookie_of(&response).is_none(), "a current cookie is left alone");
    let response = get_with(&host, &cookie_under(b"unknown", "s1")).await;
    assert!(session_cookie_of(&response).is_none(), "a foreign cookie opens fresh and a read sets nothing");
  }

  #[tokio::test]
  async fn a_document_for_a_visitor_with_a_session_is_private_and_every_document_varies_by_cookie() {
    let dir = app_dir();
    let host = host_at(&dir).unwrap();
    let anonymous = host.handle(Request::get("/hello/x").body(Bytes::new()).unwrap()).await;
    assert_eq!(anonymous.status(), StatusCode::OK);
    assert_eq!(anonymous.headers().get(header::VARY).map(|v| v.to_str().unwrap()), Some("Cookie"));
    assert_eq!(anonymous.headers().get(header::CACHE_CONTROL), None, "{:?}", anonymous.headers());
    let held = get_with(&host, &cookie_under(b"test-key", "s1")).await;
    assert_eq!(held.headers().get(header::VARY).map(|v| v.to_str().unwrap()), Some("Cookie"));
    assert_eq!(held.headers().get(header::CACHE_CONTROL).map(|v| v.to_str().unwrap()), Some("private, no-cache"));
  }

  #[tokio::test]
  async fn a_reload_rotates_the_keys_and_retires_one_removed_from_the_list() {
    let dir = app_dir();
    with_session(&dir, "key = \"a\"");
    let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
    let reload_from = dir.clone();
    let reload_with = transport.clone();
    let host = Host::from(dir.join("fsr.common.toml"))
      .unwrap()
      .services_over(transport)
      .reloader(move || Host::from(reload_from.join("fsr.common.toml")).map(|b| b.services_over(reload_with.clone())))
      .build()
      .unwrap();
    assert!(session_cookie_of(&get_with(&host, &cookie_under(b"a", "s1")).await).is_none());

    let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
    std::fs::write(dir.join("fsr.common.toml"), toml.replace("key = \"a\"", "key = \"b\"\nprevious_keys = [\"a\"]")).unwrap();
    host.reload().expect("a changed key list is a rotation, not a refused reload");
    let reset = session_cookie_of(&get_with(&host, &cookie_under(b"a", "s1")).await).expect("moved to b");
    assert_eq!(HmacCodec::new(b"b").decode(&reset), Some(SessionId("s1".to_owned())));

    let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
    std::fs::write(dir.join("fsr.common.toml"), toml.replace("previous_keys = [\"a\"]\n", "")).unwrap();
    host.reload().unwrap();
    assert!(session_cookie_of(&get_with(&host, &cookie_under(b"a", "s1")).await).is_none(), "a retired key opens fresh");
    assert!(session_cookie_of(&get_with(&host, &format!("sf_session={reset}")).await).is_none(), "b is current");

    let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
    std::fs::write(dir.join("fsr.common.toml"), toml.replace("ttl = \"10m\"", "ttl = \"11m\"")).unwrap();
    let e = host.reload().unwrap_err().to_string();
    assert!(e.contains("session"), "the rest of [session] still refuses a reload: {e}");
  }

  #[tokio::test]
  async fn a_keyring_the_application_holds_rotates_without_a_reload() {
    let dir = app_dir();
    let ring = Arc::new(Keyring::new(b"k1"));
    let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
    let host = Host::from(dir.join("fsr.common.toml")).unwrap().services_over(transport).keyring(ring.clone()).build().unwrap();
    assert!(session_cookie_of(&get_with(&host, &cookie_under(b"k1", "s1")).await).is_none());
    assert!(session_cookie_of(&get_with(&host, &cookie_under(b"test-key", "s1")).await).is_none(), "the configured key is not on the ring");
    ring.rotate(b"k2");
    let reset = session_cookie_of(&get_with(&host, &cookie_under(b"k1", "s1")).await).expect("moved to k2");
    assert_eq!(HmacCodec::new(b"k2").decode(&reset), Some(SessionId("s1".to_owned())));
  }

  #[tokio::test]
  async fn a_codec_of_the_applications_own_signs_and_reads_the_cookie() {
    struct Plain;
    impl CookieCodec for Plain {
      fn encode(&self, id: &SessionId) -> String {
        format!("plain:{}", id.0)
      }
      fn decode(&self, value: &str) -> Option<SessionId> {
        value.strip_prefix("plain:").map(|id| SessionId(id.to_owned()))
      }
    }
    let dir = app_dir();
    with_session(&dir, "key = \"test-key\"\ncsrf = \"always\"");
    let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
    let host = Host::from(dir.join("fsr.common.toml")).unwrap().services_over(transport).codec(Arc::new(Plain)).build().unwrap();
    let response = host.handle(Request::get("/hello/x").body(Bytes::new()).unwrap()).await;
    let minted = session_cookie_of(&response).expect("csrf = always establishes the fresh session");
    assert!(minted.starts_with("plain:"), "{minted}");
    assert!(session_cookie_of(&get_with(&host, &format!("sf_session={minted}")).await).is_none(), "read back through the codec");
    assert!(session_cookie_of(&get_with(&host, &cookie_under(b"test-key", "s1")).await).is_some(), "an hmac cookie is foreign to it and a fresh session is established");
  }
}

#[tokio::test]
async fn an_action_that_extends_the_session_sets_the_cookie_to_the_new_end_and_a_read_sets_nothing() {
  let (host, _) = host();
  let session_cookie = |response: &http::Response<_>| {
    response
      .headers()
      .get_all(header::SET_COOKIE)
      .iter()
      .filter_map(|v| v.to_str().ok())
      .find(|v| v.starts_with("sf_session="))
      .map(str::to_owned)
  };
  let max_age = |cookie: &str| -> u64 {
    cookie
      .split(';')
      .map(str::trim)
      .find_map(|part| part.strip_prefix("Max-Age="))
      .unwrap_or_else(|| panic!("no Max-Age: {cookie}"))
      .parse()
      .unwrap()
  };

  let response = host
    .handle(Request::post("/_sf/action/index.bump").header(header::CONTENT_TYPE, "application/json").body(Bytes::from(r#"{"by": 1}"#)).unwrap())
    .await;
  let opened = session_cookie(&response).expect("a fresh session sets its cookie");
  assert!((590..=600).contains(&max_age(&opened)), "a new session ends one ttl from open: {opened}");
  let cookie_value = opened.split(';').next().unwrap().to_owned();

  let response = host
    .handle(Request::post("/_sf/action/index.stay").header(header::COOKIE, &cookie_value).header(header::CONTENT_TYPE, "application/json").body(Bytes::from("{}")).unwrap())
    .await;
  assert_eq!(response.status(), StatusCode::OK);
  let extended = session_cookie(&response).expect("an extension sets the cookie again");
  assert!((7190..=7200).contains(&max_age(&extended)), "the cookie counts down to the new end: {extended}");

  let response = host
    .handle(Request::post("/_sf/action/index.where").header(header::COOKIE, &cookie_value).header(header::CONTENT_TYPE, "application/json").body(Bytes::from("{}")).unwrap())
    .await;
  assert_eq!(response.status(), StatusCode::OK);
  assert!(session_cookie(&response).is_none(), "a request that only reads the session writes nothing");
}

/// `document.csp` with `{import_map}` in it, plus `server.dev` from `dev`.
fn csp_app(policy: &str, dev: bool) -> PathBuf {
  tuned_app_with(dev, "", "", policy)
}

fn csp_host(policy: &str, dev: bool) -> Arc<Host> {
  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
  Arc::new(
    Host::from(csp_app(policy, dev).join("fsr.common.toml"))
      .unwrap()
      .services_over(transport)
      .build()
      .unwrap(),
  )
}

const NONCE_PLAN: &str = r#"(plan 2)
(route /nonce
  (node 0
    shell#document
    (slot content (node 1 routes/nonce/page.tsx#default (cache-key routes/nonce/page.tsx#default)))))
(component routes/nonce/page.tsx#default
  (owner react)
  (render (el script ((nonce (. $props csp_nonce))) "window.counted = 1")))
"#;

/// An application's own inline script carries the response's nonce: a fresh one per live response, named in that response's policy, which the development refresh script carries too. With a render cache too, since a memoized render would carry the nonce of the response it was made for.
#[tokio::test]
async fn each_live_response_carries_a_fresh_nonce_its_policy_names() {
  for (dev, cache) in [(false, ""), (true, ""), (false, "\n[cache]\nttl = \"1m\"\n"), (true, "\n[cache]\nttl = \"1m\"\n")] {
    let dir = csp_app(&format!("[document.csp]\nscript-src = [\"'self'\"]\n{cache}"), dev);
    write_plan(&dir, NONCE_PLAN);
    let host = Host::from(dir.join("fsr.common.toml")).unwrap().services_over(Arc::new(MockTransport::new())).build().unwrap();
    let mut seen = Vec::new();
    for _ in 0..2 {
      let response = host.handle(Request::get("/nonce").body(Bytes::new()).unwrap()).await;
      let policy = response.headers().get(header::CONTENT_SECURITY_POLICY).and_then(|v| v.to_str().ok()).expect("a policy").to_owned();
      let html = body_of(response).await;
      let at = html.find("<script nonce=\"").map(|i| i + "<script nonce=\"".len()).unwrap_or_else(|| panic!("the page's script carries a nonce: {html}"));
      let nonce = html[at..at + html[at..].find('"').unwrap()].to_owned();
      assert!(policy.contains(&format!("'nonce-{nonce}'")), "dev {dev}, cache {}: {policy}", !cache.is_empty());
      assert_eq!(html.matches(&format!("nonce=\"{nonce}\"")).count(), if dev { 2 } else { 1 }, "the refresh script carries the same nonce under dev: {html}");
      seen.push(nonce);
    }
    assert_ne!(seen[0], seen[1], "dev {dev}, cache {}: each response its own", !cache.is_empty());
  }
}

const FORM_ACTION_PLAN: &str = r#"(plan 2)
(route /form
  (node 0
    shell#document
    (slot content (node 1 routes/form/page.tsx#default (cache-key routes/form/page.tsx#default)))))
(component routes/form/page.tsx#default
  (owner react)
  (render (el form ((action "javascript:throw new Error('React form unexpectedly submitted.')")) (el button () "Go"))))
"#;

/// A form whose action is a function holds a submission made before its island hydrates: the document carries React's replay script once and an enforced `script-src` names it by hash.
#[tokio::test]
async fn a_function_form_action_carries_reacts_replay_script_which_the_policy_names() {
  use base64::Engine;
  use sha2::Digest;
  let dir = csp_app("[document.csp]\nscript-src = [\"'self'\"]\n", false);
  write_plan(&dir, FORM_ACTION_PLAN);
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().services_over(Arc::new(MockTransport::new())).build().unwrap();
  let response = host.handle(Request::get("/form").body(Bytes::new()).unwrap()).await;
  let policy = response.headers().get(header::CONTENT_SECURITY_POLICY).and_then(|v| v.to_str().ok()).expect("a policy").to_owned();
  let html = body_of(response).await;
  let script = html.split("<script>").skip(1).map(|part| &part[..part.find("</script>").expect("closed")]).find(|text| text.contains("$$reactFormReplay")).unwrap_or_else(|| panic!("the replay script: {html}"));
  assert_eq!(html.matches("$$reactFormReplay=").count(), 1, "{html}");
  assert!(html.find(script).unwrap() > html.find("</form>").unwrap(), "after the form: {html}");
  let hash = format!("'sha256-{}'", base64::engine::general_purpose::STANDARD.encode(sha2::Sha256::digest(script.as_bytes())));
  assert!(policy.contains(&hash), "{policy}");
}

async fn csp_of(host: &Host, path: &str) -> Option<String> {
  let response = host.handle(Request::get(path).body(Bytes::new()).unwrap()).await;
  response
    .headers()
    .get(header::CONTENT_SECURITY_POLICY)
    .map(|v| v.to_str().unwrap().to_owned())
}

#[tokio::test]
async fn a_document_carries_the_configured_csp_with_the_import_map_substituted() {
  let host = csp_host("[document.csp]\nscript-src = [\"'self'\"]\nobject-src = [\"'none'\"]", false);
  let policy = csp_of(&host, "/").await.expect("a policy on the document");
  assert!(policy.contains("object-src 'none'"), "{policy}");
  assert!(
    policy.contains("script-src 'self' 'sha256-"),
    "the host did not add the import map's source: {policy}"
  );
  let (boot, nonce) = policy.rsplit_once(" 'nonce-").expect("a live document's policy names its nonce");
  assert!(nonce.ends_with('\'') && !nonce.contains(' '), "{policy}");
  assert_eq!(Some(boot.to_owned()), host.report().csp.clone(), "the report shows the policy without a response's nonce");
}

#[tokio::test]
async fn a_policy_restricting_styles_admits_style_attributes_on_their_own_directive() {
  let host = csp_host("[document.csp]\nstyle-src = [\"'self'\"]", false);
  let policy = csp_of(&host, "/").await.expect("a policy on the document");
  assert!(policy.contains("style-src 'self'"), "{policy}");
  assert!(policy.contains("style-src-attr 'unsafe-inline'"), "{policy}");
  assert!(!policy.contains("style-src 'self' 'unsafe-inline'"), "{policy}");

  let host = csp_host("[document.csp]\ndefault-src = [\"'self'\"]", false);
  let policy = csp_of(&host, "/").await.expect("a policy on the document");
  assert!(policy.contains("style-src-attr 'unsafe-inline'"), "default-src restricts attributes too: {policy}");

  let host = csp_host("[document.csp]\nstyle-src = [\"'self'\"]\nstyle-src-attr = [\"'none'\"]", false);
  let policy = csp_of(&host, "/").await.expect("a policy on the document");
  assert!(policy.contains("style-src-attr 'none'") && !policy.contains("'unsafe-inline'"), "a declared style-src-attr is kept: {policy}");

  let host = csp_host("[document.csp]\nscript-src = [\"'self'\"]", false);
  let policy = csp_of(&host, "/").await.expect("a policy on the document");
  assert!(!policy.contains("style-src-attr"), "a policy that leaves styles alone gains nothing: {policy}");
}

/// REQUESTS 11.147.
#[tokio::test]
async fn the_document_carries_the_supported_locales_when_there_is_more_than_one() {
  let host = tuned_host(&tuned_app_with(false, "", "", "[locales]\nsupported = [\"en\", \"fr_FR\"]"));
  let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(html.contains("<html lang=\"en\" data-sf-locale=\"en\" data-sf-locales=\"en fr_FR\">"), "{}", &html[..html.find("<head").unwrap_or(200)]);
  let host = tuned_host(&tuned_app_with(false, "", "", "[locales]\nsupported = [\"en\"]"));
  let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(!html.contains("data-sf-locales"), "one locale, nothing carried: {}", &html[..html.find("<head").unwrap_or(200)]);
}

#[tokio::test]
async fn the_document_carries_the_slot_order_the_store_merges_by() {
  let host = tuned_host(&tuned_app_with(false, "", "", "[store]\nslot_order = [\"modal\", \"content\"]"));
  let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(html.contains("<html lang=\"en\" data-sf-locale=\"en\" data-sf-slot-order=\"[&quot;modal&quot;,&quot;content&quot;]\">"), "{html}");
  let host = tuned_host(&tuned_app_with(false, "", "", ""));
  let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(!html.contains("data-sf-slot-order"), "nothing configured, nothing carried: {html}");
  let twice = tuned_app_with(false, "", "", "[store]\nslot_order = [\"modal\", \"modal\"]");
  let err = Host::from(twice.join("fsr.common.toml")).err().map(|e| e.to_string()).unwrap_or_default();
  assert!(err.contains("store.slot_order names `modal` twice"), "{err}");
}

#[test]
fn the_build_section_reads_a_target_and_lib_and_refuses_what_tsc_or_snapfirec_cannot_use() {
  let read = |toml: &str| snapfire_fsr_host::config::Config::load(tuned_app_with(false, "", "", toml).join("fsr.common.toml"));
  let config = read("[build]\ntarget = \"es2023\"\nlib = [\"es2023\", \"dom\"]").unwrap();
  let build = config.build.expect("the section is read");
  assert_eq!(build.target.as_deref(), Some("es2023"));
  assert_eq!(build.lib, Some(vec!["es2023".to_owned(), "dom".to_owned()]));
  assert!(read("[build]\ntarget = \"ESNext\"").is_ok(), "case is tsc's to ignore");
  for (toml, why) in [
    ("[build]\ntarget = \"es2016\"", "build.target `es2016` is older than es2017"),
    ("[build]\ntarget = \"es5\"", "build.target `es5` is not a target"),
    ("[build]\ntarget = \"es2O23\"", "build.target `es2O23` is not a target"),
    ("[build]\nlib = [\"es2023\", \" \"]", "build.lib names an empty library"),
  ] {
    let err = read(toml).err().map(|e| e.to_string()).unwrap_or_default();
    assert!(err.contains(why), "{toml}: {err}");
  }
}

#[test]
fn the_build_section_reads_before_and_after_in_order_and_refuses_a_key_it_does_not_take() {
  let read = |toml: &str| snapfire_fsr_host::config::Config::load(tuned_app_with(false, "", "", toml).join("fsr.common.toml"));
  let build = read("[build]\nbefore = [\"contents\"]\nafter = [\"generate\", \"sitemap\"]").unwrap().build.expect("the section is read");
  assert_eq!(build.before, ["contents"]);
  assert_eq!(build.after, ["generate", "sitemap"]);
  assert!(read("[build]\ntarget = \"es2023\"").unwrap().build.unwrap().after.is_empty());
  for (toml, why) in [
    ("[build]\nentry = \"generate\"", "build: unknown field `entry`"),
    ("[build]\nafter = [\"\"]", "build.after names an empty project"),
    ("[build]\nbefore = \"contents\"", "build: invalid type: string"),
  ] {
    let err = read(toml).err().map(|e| e.to_string()).unwrap_or_default();
    assert!(err.contains(why), "{toml}: {err}");
  }
}

#[tokio::test]
async fn no_csp_key_sends_no_policy() {
  let (host, _) = host();
  assert_eq!(csp_of(&host, "/").await, None);
  assert_eq!(host.report().csp, None);
}

#[tokio::test]
async fn a_payload_carries_no_csp() {
  let host = csp_host("[document.csp]\nscript-src = [\"'self'\"]", false);
  assert!(csp_of(&host, "/").await.is_some());
  assert_eq!(csp_of(&host, "/?__payload").await, None);
}

/// The refresh script a development host injects is inline and carries the
/// bundle id it was rendered against, so its text changes per request and no
/// source computed at boot covers it. A policy would block it and take the
/// live reload with it.
#[tokio::test]
async fn a_development_host_nonces_its_own_refresh_script() {
  let host = csp_host("[document.csp]\nscript-src = [\"'self'\"]", true);
  let response = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
  let policy = response.headers().get(header::CONTENT_SECURITY_POLICY).and_then(|v| v.to_str().ok()).expect("development still enforces the policy").to_owned();
  let html = body_of(response).await;
  assert!(html.contains("EventSource"), "the fixture is not a development host: {html}");
  let nonce = html
    .split("<script nonce=\"")
    .nth(1)
    .and_then(|rest| rest.split('"').next())
    .expect("the refresh script carries a nonce");
  assert!(policy.contains(&format!("'nonce-{nonce}'")), "{policy} does not name {nonce}");
}

#[tokio::test]
async fn a_development_document_lists_its_policy_violations_and_a_production_one_does_not() {
  let dev = csp_host("[document.csp_report_only]\nscript-src = [\"'self'\"]", true);
  let html = body_of(dev.handle(Request::get("/").body(Bytes::new()).unwrap()).await).await;
  let script = html.split("<script nonce=\"").nth(1).expect("the development script carries the nonce");
  assert!(script.contains("securitypolicyviolation") && script.contains("sf-dev-csp"), "{html}");
  assert!(script.contains("[document.\"+table(e)+\"]"), "a violation names the table that would admit it: {html}");
  let production = csp_host("[document.csp_report_only]\nscript-src = [\"'self'\"]", false);
  let html = production.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(!html.contains("securitypolicyviolation"), "{html}");
}

/// An fsr.common.toml with `dev` pinned and extra `[server]` or `[document]` keys,
/// so a test never depends on `RELEASE_ENV`.
fn tuned_app(dev: bool, server: &str, document: &str) -> PathBuf {
  tuned_app_with(dev, server, document, "")
}

/// `tables` is appended whole, for a sub-table like `[document.csp]` that has
/// to follow every bare key of the table it belongs to.
fn tuned_app_with(dev: bool, server: &str, document: &str, tables: &str) -> PathBuf {
  let dir = app_dir();
  let base = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  let base = base
    .replace("listen = \"127.0.0.1:0\"", &format!("listen = \"127.0.0.1:0\"\ndev = {dev}\n{server}"))
    .replace("entry = \"/static/app.js\"", &format!("entry = \"/static/app.js\"\n{document}"));
  std::fs::write(dir.join("fsr.common.toml"), format!("{base}\n{tables}\n")).unwrap();
  dir
}

fn tuned_host(dir: &std::path::Path) -> Arc<Host> {
  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
  Arc::new(
    Host::from(dir.join("fsr.common.toml"))
      .unwrap()
      .services_over(transport)
      .build()
      .unwrap(),
  )
}

async fn header_of(host: &Host, path: &str, name: &str) -> Option<String> {
  let response = host.handle(Request::get(path).body(Bytes::new()).unwrap()).await;
  response.headers().get(name).map(|v| v.to_str().unwrap().to_owned())
}

async fn served(host: &Host, path: &str) -> String {
  body_of(host.handle(Request::get(path).body(Bytes::new()).unwrap()).await).await
}

#[tokio::test]
async fn a_static_root_carries_the_configured_lifetime_and_the_embedded_client_revalidates_under_its_plain_names() {
  let host = tuned_host(&tuned_app(false, "static_max_age = 120", ""));
  assert_eq!(header_of(&host, "/static/app.js", "cache-control").await.as_deref(), Some("public, max-age=120"));
  assert_eq!(
    header_of(&host, "/static/js/fsr/index.js", "cache-control").await.as_deref(),
    Some("no-cache"),
    "every build answers a plain client name, so a lifetime there would pair the old client with new markup"
  );
}

#[tokio::test]
async fn a_zero_lifetime_sends_no_cache_control() {
  let host = tuned_host(&tuned_app(false, "static_max_age = 0", ""));
  assert_eq!(header_of(&host, "/static/app.js", "cache-control").await, None);
  assert_eq!(header_of(&host, "/static/js/fsr/index.js", "cache-control").await, None);
}

#[tokio::test]
async fn an_embedded_client_module_answers_304_to_its_own_etag() {
  for dev in [false, true] {
    let host = tuned_host(&tuned_app(dev, "", ""));
    let first = host.handle(Request::get("/static/js/fsr/index.js").body(Bytes::new()).unwrap()).await;
    let tag = first.headers().get(header::ETAG).expect("a client module carries a validator").clone();
    let body = body_of(first).await;
    let again = host.handle(Request::get("/static/js/fsr/index.js").header(header::IF_NONE_MATCH, tag.clone()).body(Bytes::new()).unwrap()).await;
    assert_eq!(again.status(), StatusCode::NOT_MODIFIED, "dev {dev}");
    assert_eq!(again.headers().get(header::ETAG), Some(&tag));
    assert_eq!(again.headers().get(header::CACHE_CONTROL).map(|v| v.to_str().unwrap()), Some("no-cache"));
    assert!(body_of(again).await.is_empty());
    let other = host.handle(Request::get("/static/js/fsr/index.js").header(header::IF_NONE_MATCH, "\"00000000\"").body(Bytes::new()).unwrap()).await;
    assert_eq!(other.status(), StatusCode::OK);
    assert_eq!(body_of(other).await, body);
  }
}

#[tokio::test]
async fn an_unhashed_file_revalidates_by_default_and_an_unchanged_one_answers_304() {
  let host = tuned_host(&tuned_app(false, "", ""));
  assert_eq!(header_of(&host, "/static/app.js", "cache-control").await.as_deref(), Some("no-cache"), "a deploy never pairs fresh HTML with a module the browser kept");
  assert_eq!(header_of(&host, "/static/js/fsr/index.js", "cache-control").await.as_deref(), Some("no-cache"), "the client's own modules are unhashed too");
  let first = host.handle(Request::get("/static/app.js").body(Bytes::new()).unwrap()).await;
  let modified = first.headers().get(header::LAST_MODIFIED).expect("a static answer says when its file changed").clone();
  let again = host.handle(Request::get("/static/app.js").header(header::IF_MODIFIED_SINCE, modified).body(Bytes::new()).unwrap()).await;
  assert_eq!(again.status(), StatusCode::NOT_MODIFIED, "asking again costs a round trip and no body");
}

#[tokio::test]
async fn a_development_host_revalidates_whatever_the_lifetime_says() {
  let host = tuned_host(&tuned_app(true, "static_max_age = 120", ""));
  assert_eq!(header_of(&host, "/static/app.js", "cache-control").await.as_deref(), Some("no-cache"));
  assert_eq!(header_of(&host, "/static/js/fsr/index.js", "cache-control").await.as_deref(), Some("no-cache"));
}

#[tokio::test]
async fn the_client_build_follows_dev_and_then_document_client() {
  let readable = tuned_host(&tuned_app(true, "", ""));
  assert!(served(&readable, "/static/js/fsr/index.js").await.contains("from \"./values.js\""));
  assert!(readable.report().to_string().contains("modules, readable,"), "{}", readable.report());

  let minified = tuned_host(&tuned_app(false, "", ""));
  assert!(served(&minified, "/static/js/fsr/index.js").await.contains("from\"./values.min.js\""));
  assert!(minified.report().to_string().contains("modules, minified,"), "{}", minified.report());

  let pinned = tuned_host(&tuned_app(false, "", "client = \"readable\""));
  assert!(served(&pinned, "/static/js/fsr/index.js").await.contains("from \"./values.js\""));
}

#[tokio::test]
async fn a_min_name_is_answered_whatever_the_build() {
  for dev in [true, false] {
    let host = tuned_host(&tuned_app(dev, "", ""));
    let body = served(&host, "/static/js/fsr/values.min.js").await;
    assert!(!body.is_empty(), "values.min.js was not answered with dev = {dev}");
  }
}

#[tokio::test]
async fn the_import_map_source_changes_with_the_map() {
  let one = tuned_app_with(false, "", "", "[document.csp]\nscript-src = [\"'self'\"]");
  let two = tuned_app_with(false, "", "", "[document.csp]\nscript-src = [\"'self'\"]");
  std::fs::write(two.join("importmap.json"), r#"{"imports":{"a":"/static/a.js"}}"#).unwrap();
  let (a, b) = (tuned_host(&one), tuned_host(&two));
  let (sa, sb) = (a.report().import_map_csp.clone(), b.report().import_map_csp.clone());
  assert!(sa.is_some() && sb.is_some(), "{sa:?} {sb:?}");
  assert_ne!(sa, sb, "two import maps hashed the same");
  assert!(a.report().csp.clone().unwrap().contains(&sa.unwrap()));
}

#[test]
fn the_reports_csp_rows_sit_under_the_csp_label_with_or_without_an_import_map() {
  for (dev, map) in [(true, false), (false, false), (true, true), (false, true)] {
    let dir = tuned_app_with(dev, "", "", "[document.csp]\nscript-src = [\"'self'\"]");
    match map {
      true => std::fs::write(dir.join("importmap.json"), r#"{"imports":{"a":"/static/a.js"}}"#).unwrap(),
      false => {
        let _ = std::fs::remove_file(dir.join("importmap.json"));
      }
    }
    let report = tuned_host(&dir).report().to_string();
    let lines: Vec<&str> = report.lines().collect();
    let sent = lines.iter().position(|line| line.contains("sent as")).unwrap_or_else(|| panic!("no sent as row: {report}"));
    let first = match map {
      true => sent - 1,
      false => sent,
    };
    assert!(lines[first].starts_with("csp "), "dev {dev}, import map {map}: the csp group has no label:\n{report}");
    assert!(lines[first + 1..=sent].iter().all(|line| line.starts_with(' ')), "{report}");
  }
}

/// An application whose entry has a static import and whose import map names
/// the client, which is what a preload walk has to have to find anything.
fn preload_app(dev: bool, tables: &str) -> PathBuf {
  let dir = tuned_app_with(dev, "", "module_preload = true", tables);
  // The graph is keyed on paths under the bundle's public path, so an entry
  // outside it matches nothing.
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(
    dir.join("fsr.common.toml"),
    toml.replace("entry = \"/static/app.js\"", "entry = \"/static/js/app/src/main.js\""),
  )
  .unwrap();
  std::fs::create_dir_all(dir.join("dist")).unwrap();
  std::fs::write(
    dir.join("importmap.json"),
    r#"{"imports":{"@snapfire/fsr/client":"/static/js/fsr/index.js"}}"#,
  )
  .unwrap();
  std::fs::write(
    dir.join("dist/.snapfire-build.json"),
    r#"{"publicPath":"/static/js/app/","entries":["src/main.js"],
        "graph":{"src/main.js":["generated/islands.js"]},
        "externals":["@snapfire/fsr/client"]}"#,
  )
  .unwrap();
  dir
}

#[tokio::test]
async fn module_preload_links_the_entry_graph_and_the_import_map() {
  let host = tuned_host(&preload_app(false, ""));
  let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(
    html.contains(r#"<link rel="modulepreload" href="/static/js/app/generated/islands.js">"#),
    "the entry's static import is not preloaded: {html}"
  );
  let index = mapped(&html, "@snapfire/fsr/client");
  assert!(html.contains(&format!(r#"href="{index}">"#)), "the import map's target is not preloaded: {html}");
  let values = mapped(&html, "/static/js/fsr/values.min.js");
  assert!(html.contains(&format!(r#"href="{values}">"#)), "a host outside development serves the minified graph: {html}");
  assert!(
    !html.contains(r#"modulepreload" href="/static/js/app/src/main.js"#),
    "the entry preloads itself: {html}"
  );
}

#[tokio::test]
async fn module_preload_is_off_by_default() {
  let host = tuned_host(&tuned_app(false, "", ""));
  let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(!html.contains("modulepreload"), "{html}");
}

const REPORT_ONLY: &str = "content-security-policy-report-only";

#[tokio::test]
async fn a_report_only_policy_goes_in_the_report_only_header() {
  let host = tuned_host(&tuned_app_with(false, "", "", "[document.csp_report_only]\nscript-src = [\"'self'\"]"));
  let observed = header_of(&host, "/", REPORT_ONLY).await.expect("a report-only policy");
  assert!(observed.contains("'sha256-"), "the host did not add its source: {observed}");
  assert_eq!(header_of(&host, "/", "content-security-policy").await, None, "it enforced as well");
}

#[tokio::test]
async fn a_policy_can_enforce_and_another_can_observe_at_once() {
  let dir = tuned_app_with(
    false,
    "",
    "",
    "[document.csp]\nscript-src = [\"'self'\", \"'unsafe-inline'\"]\n[document.csp_report_only]\nscript-src = [\"'self'\"]",
  );
  let host = tuned_host(&dir);
  let enforced = header_of(&host, "/", "content-security-policy").await.expect("an enforced policy");
  let observed = header_of(&host, "/", REPORT_ONLY).await.expect("a report-only policy");
  assert!(enforced.contains("'unsafe-inline'"), "{enforced}");
  assert!(!observed.contains("'unsafe-inline'"), "{observed}");
}

#[tokio::test]
async fn a_directive_that_allows_inline_scripts_gains_no_hash_or_nonce_that_would_switch_it_off() {
  for dev in [false, true] {
    let host = tuned_host(&tuned_app_with(dev, "", "", "[document.csp]\nscript-src = [\"'self'\", \"'unsafe-inline'\"]"));
    let enforced = header_of(&host, "/", "content-security-policy").await.expect("an enforced policy");
    let script_src = enforced.split(';').map(str::trim).find(|d| d.starts_with("script-src ")).expect("script-src");
    assert_eq!(script_src, "script-src 'self' 'unsafe-inline'", "dev {dev}");
  }
}

#[tokio::test]
async fn a_development_host_nonces_both_policies() {
  let host = tuned_host(&tuned_app_with(
    true,
    "",
    "",
    "[document.csp]\nscript-src = [\"'self'\"]\n[document.csp_report_only]\nscript-src = [\"'self'\"]",
  ));
  let enforced = header_of(&host, "/", "content-security-policy").await.expect("enforced");
  let observed = header_of(&host, "/", REPORT_ONLY).await.expect("reported");
  assert!(enforced.contains("'nonce-"), "{enforced}");
  assert!(observed.contains("'nonce-"), "{observed}");
}

#[tokio::test]
async fn a_payload_carries_neither_policy() {
  let host = tuned_host(&tuned_app_with(
    false,
    "",
    "",
    "[document.csp]\nscript-src = [\"'self'\"]\n[document.csp_report_only]\nscript-src = [\"'self'\"]",
  ));
  assert!(header_of(&host, "/", REPORT_ONLY).await.is_some());
  assert_eq!(header_of(&host, "/?__payload", REPORT_ONLY).await, None);
  assert_eq!(header_of(&host, "/?__payload", "content-security-policy").await, None);
}

/// A development host serves the readable modules, so preloading the minified
/// spellings would name files nothing on the page asks for.
#[tokio::test]
async fn the_client_preload_follows_the_build_the_host_serves() {
  let host = tuned_host(&preload_app(true, ""));
  let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(html.contains(r#"href="/static/js/fsr/values.js">"#), "{html}");
  assert!(!html.contains(".min.js"), "{html}");
}

/// A `[[static]]` root on the client prefix serves the application's own copy.
/// The host answers nothing there, so it names the plain modules the import
/// map names rather than a build it has not read.
#[tokio::test]
async fn the_client_preload_names_plain_modules_when_a_static_root_serves_them() {
  let dir = preload_app(false, "[[static]]\nroute = \"/static/js/fsr\"\ndir = \"client\"\n");
  std::fs::create_dir_all(dir.join("client")).unwrap();
  std::fs::write(dir.join("client/index.js"), "export {}\n").unwrap();
  let host = tuned_host(&dir);
  let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(html.contains(r#"href="/static/js/fsr/values.js">"#), "{html}");
  assert!(!html.contains(".min.js"), "{html}");
}

/// A minified module imports its siblings by their `.min.js` names, so a specifier the import
/// map resolves to a plain name is a second copy of that module holding its own store.
#[tokio::test]
async fn the_import_map_names_the_build_the_host_serves() {
  let host = tuned_host(&preload_app(false, ""));
  let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(is_hashed(mapped(&html, "@snapfire/fsr/client"), "/static/js/fsr/index.min."), "{html}");
  assert!(!html.contains(r#""/static/js/fsr/index.js""#), "{html}");
}

/// The URL `specifier` maps to in the document's import map.
fn mapped<'a>(html: &'a str, specifier: &str) -> &'a str {
  let key = format!("\"{specifier}\":\"");
  let at = html.find(&key).unwrap_or_else(|| panic!("no {specifier} in the import map: {html}")) + key.len();
  &html[at..at + html[at..].find('"').unwrap()]
}

fn is_hashed(url: &str, stem: &str) -> bool {
  url.strip_prefix(stem).and_then(|rest| rest.strip_suffix(".js")).is_some_and(|hash| hash.len() == 8 && hash.chars().all(|c| c.is_ascii_hexdigit()))
}

/// A browser keeps a module under its URL for as long as the cache allows it to, so a client whose URLs survived an upgrade would run the old client against the new markup.
#[tokio::test]
async fn a_host_outside_development_names_the_client_by_its_content() {
  let host = tuned_host(&preload_app(false, ""));
  let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  let index = mapped(&html, "@snapfire/fsr/client");
  assert!(is_hashed(index, "/static/js/fsr/index.min."), "{index}");
  let values = mapped(&html, "/static/js/fsr/values.min.js");
  assert!(is_hashed(values, "/static/js/fsr/values.min."), "a module a sibling imports by its plain name is mapped to its hashed one: {values}");
  assert_eq!(served(&host, index).await, served(&host, "/static/js/fsr/index.min.js").await);
  assert!(html.contains(&format!(r#"<link rel="modulepreload" href="{index}">"#)), "the preload names what the page imports: {html}");
  assert!(html.contains(&format!(r#"<link rel="modulepreload" href="{values}">"#)), "{html}");
  assert!(!html.contains(r#"href="/static/js/fsr/values.min.js""#), "a plain name preloaded is a second fetch: {html}");
}

#[tokio::test]
async fn the_client_s_hashed_names_are_immutable_and_its_plain_names_revalidate_whatever_the_lifetime() {
  let dir = preload_app(false, "");
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), toml.replace("dev = false\n", "dev = false\nstatic_max_age = 120\n")).unwrap();
  let host = tuned_host(&dir);
  let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  let index = mapped(&html, "@snapfire/fsr/client").to_owned();
  assert_eq!(header_of(&host, &index, "cache-control").await.as_deref(), Some("public, max-age=31536000, immutable"));
  assert_eq!(header_of(&host, "/static/js/fsr/index.min.js", "cache-control").await.as_deref(), Some("no-cache"), "an unhashed name revalidates, as an application's own does");
  assert_eq!(header_of(&host, "/static/app.js", "cache-control").await.as_deref(), Some("public, max-age=120"), "a file with no hashed twin keeps the lifetime");
  let stale = index.replace(&index[index.len() - 11..index.len() - 3], "00000000");
  let response = host.handle(Request::get(stale.as_str()).body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::NOT_FOUND, "a hash this build does not have names nothing: {stale}");
}

#[tokio::test]
async fn a_development_import_map_names_the_readable_client() {
  let host = tuned_host(&preload_app(true, ""));
  let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(html.contains(r#""@snapfire/fsr/client":"/static/js/fsr/index.js""#), "{html}");
  assert!(!html.contains(".min.js"), "{html}");
}

/// A `[[static]]` root on the client prefix serves the application's own copy, which the host
/// has not read, so it renames nothing there.
#[tokio::test]
async fn an_application_serving_its_own_client_keeps_the_urls_it_wrote() {
  let dir = preload_app(false, "[[static]]\nroute = \"/static/js/fsr\"\ndir = \"client\"\n");
  std::fs::create_dir_all(dir.join("client")).unwrap();
  std::fs::write(dir.join("client/index.js"), "export {}\n").unwrap();
  let host = tuned_host(&dir);
  let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(html.contains(r#""@snapfire/fsr/client":"/static/js/fsr/index.js""#), "{html}");
  assert!(!html.contains(".min.js"), "{html}");
}

/// Two spellings of one module are two modules to a browser, each with its own state, so a
/// document that names both has split whatever they hold.
#[tokio::test]
async fn every_client_url_in_a_document_has_one_spelling() {
  for dev in [false, true] {
    let host = tuned_host(&preload_app(dev, ""));
    let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
    let mut rest = html.as_str();
    let mut named: Vec<String> = Vec::new();
    while let Some(at) = rest.find("/static/js/fsr/") {
      rest = &rest[at..];
      let end = rest.find(['"', '\'']).unwrap_or(rest.len());
      named.push(rest[..end].to_owned());
      rest = &rest[end..];
    }
    assert!(named.len() > 2, "dev {dev}: the document names no client modules: {html}");
    let minified = named.iter().filter(|url| url.contains(".min.")).count();
    assert!(
      minified == 0 || minified == named.len(),
      "dev {dev}: {minified} of {} client urls are minified: {named:?}",
      named.len()
    );
  }
}

/// The policy carries the hash of the map the document holds, so a rewrite that ran after the
/// hash was taken would refuse the script it names.
#[tokio::test]
async fn the_policy_hashes_the_import_map_the_document_carries() {
  use base64::Engine;
  use sha2::Digest;
  let dir = tuned_app_with(false, "", "module_preload = true", "[document.csp]\nscript-src = [\"'self'\"]\n");
  std::fs::write(
    dir.join("importmap.json"),
    r#"{"imports":{"@snapfire/fsr/client":"/static/js/fsr/index.js"}}"#,
  )
  .unwrap();
  let host = tuned_host(&dir);
  let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  let map = html
    .split_once(r#"<script type="importmap">"#)
    .and_then(|(_, rest)| rest.split_once("</script>"))
    .expect("the document carries an import map")
    .0;
  let digest = base64::engine::general_purpose::STANDARD.encode(sha2::Sha256::digest(map.as_bytes()));
  let policy = header_of(&host, "/", "content-security-policy").await.expect("a policy");
  assert!(policy.contains(&format!("'sha256-{digest}'")), "{policy}\n{map}");
}

/// One `multipart/form-data` body: `parts` is (name, optional filename, content type, bytes).
fn multipart_body(boundary: &str, parts: &[(&str, Option<&str>, &str, &[u8])]) -> Bytes {
  let mut out: Vec<u8> = Vec::new();
  for (name, filename, content_type, bytes) in parts {
    out.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    match filename {
      Some(filename) => out.extend_from_slice(
        format!("Content-Disposition: form-data; name=\"{name}\"; filename=\"{filename}\"\r\nContent-Type: {content_type}\r\n\r\n").as_bytes(),
      ),
      None => out.extend_from_slice(format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes()),
    }
    out.extend_from_slice(bytes);
    out.extend_from_slice(b"\r\n");
  }
  out.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
  Bytes::from(out)
}

#[tokio::test]
async fn a_multipart_text_part_reaches_an_action_conformed_like_a_form_field() {
  let dir = app_dir();
  let mut toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  toml = toml.replace("[session]\nkey = \"test-key\"", "[session]\ncsrf = \"always\"\nkey = \"test-key\"");
  std::fs::write(dir.join("fsr.common.toml"), toml).unwrap();
  let host = host_at(&dir).unwrap();

  let opened = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
  let cookie = opened
    .headers()
    .get(header::SET_COOKIE)
    .expect("a session opens for an anonymous visitor")
    .to_str()
    .unwrap()
    .split(';')
    .next()
    .unwrap()
    .to_owned();

  // A token is spent by the post that carries it, so each one is read fresh.
  async fn token_now(host: &Host, cookie: &str) -> String {
    let page = host
      .handle(Request::get("/").header(header::COOKIE, cookie).body(Bytes::new()).unwrap())
      .await;
    field(&body_of(page).await, "csrf_token").expect("csrf = always mints one for an anonymous session")
  }

  let token = token_now(&host, &cookie).await;
  let response = host
    .handle(
      Request::post("/_sf/action/index.bump")
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "multipart/form-data; boundary=xbound")
        .body(multipart_body(
          "xbound",
          &[("_csrf", None, "text/plain", token.as_bytes()), ("by", None, "text/plain", b"2")],
        ))
        .unwrap(),
    )
    .await;
  assert_eq!(
    response.status(),
    StatusCode::SEE_OTHER,
    "a multipart post is a form post, so a browser gets its page back"
  );

  let token = token_now(&host, &cookie).await;
  let response = host
    .handle(
      Request::post("/_sf/action/index.bump")
        .header(header::COOKIE, &cookie)
        .header(header::ACCEPT, "application/json")
        .header(header::CONTENT_TYPE, "multipart/form-data; boundary=xbound")
        .body(multipart_body(
          "xbound",
          &[("_csrf", None, "text/plain", token.as_bytes()), ("by", None, "text/plain", b"2")],
        ))
        .unwrap(),
    )
    .await;
  assert_eq!(response.status(), StatusCode::OK, "a caller naming JSON is answered the value");
  let body = response.into_body().collect().await.unwrap().to_bytes();
  assert_eq!(&body[..], b"4", "the text part was coerced to the contract's i64, twice over one session");
}

#[tokio::test]
async fn a_part_over_max_upload_is_refused_before_the_body_runs() {
  let dir = app_dir();
  let mut toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  toml = toml.replace("[server]\nlisten", "[server]\nmax_upload = 8\nlisten");
  std::fs::write(dir.join("fsr.common.toml"), toml).unwrap();
  let host = host_at(&dir).unwrap();
  let body = multipart_body(
    "xbound",
    &[("by", None, "text/plain", b"1"), ("avatar", Some("big.png"), "image/png", &[0u8; 9])],
  );
  let response = host
    .handle(
      Request::post("/_sf/action/index.bump")
        .header(header::CONTENT_TYPE, "multipart/form-data; boundary=xbound")
        .body(body)
        .unwrap(),
    )
    .await;
  assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
  let text = String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
  assert!(text.contains("avatar"), "the refusal names the field: {text}");
  assert!(text.contains("max_upload"), "and the setting: {text}");

  let small = multipart_body(
    "xbound",
    &[("by", None, "text/plain", b"1"), ("avatar", Some("ok.png"), "image/png", &[0u8; 8])],
  );
  let response = host
    .handle(
      Request::post("/_sf/action/index.bump")
        .header(header::CONTENT_TYPE, "multipart/form-data; boundary=xbound")
        .body(small)
        .unwrap(),
    )
    .await;
  assert_ne!(
    response.status(),
    StatusCode::PAYLOAD_TOO_LARGE,
    "a part at the cap passes the size gate and goes on to the csrf check"
  );
}

#[tokio::test]
async fn a_multipart_body_that_is_not_one_is_refused_as_invalid() {
  let (host, _) = host();
  let response = host
    .handle(
      Request::post("/_sf/action/index.bump")
        .header(header::CONTENT_TYPE, "multipart/form-data; boundary=xbound")
        .body(Bytes::from_static(b"not a multipart body at all"))
        .unwrap(),
    )
    .await;
  assert_eq!(response.status(), StatusCode::BAD_REQUEST);
  let text = String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
  assert!(text.contains("multipart"), "{text}");
}

#[tokio::test]
async fn a_form_post_that_fails_gets_its_page_back_with_the_failure_on_it() {
  let dir = app_dir();
  let mut toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  toml = toml.replace("[session]\nkey = \"test-key\"", "[session]\ncsrf = \"always\"\nkey = \"test-key\"");
  std::fs::write(dir.join("fsr.common.toml"), toml).unwrap();

  // A guard the input always trips, so the action fails rather than returning.
  let mut plan = snapfire_fsr_plan::Manifest::from_text(PLAN).unwrap();
  plan.actions[1].body = Some(body(r#"(guard #t invalid "that is not a number") (ret 0)"#));
  write_manifest(&dir, &plan);
  let host = host_at(&dir).unwrap();

  let opened = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
  let cookie = opened
    .headers()
    .get(header::SET_COOKIE)
    .unwrap()
    .to_str()
    .unwrap()
    .split(';')
    .next()
    .unwrap()
    .to_owned();
  let token = field(&body_of(opened).await, "csrf_token").expect("a token for an anonymous session");

  let response = host
    .handle(
      Request::post("/_sf/action/index.bump")
        .header(header::COOKIE, &cookie)
        .header(header::REFERER, "http://x/hello/norm")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Bytes::from(format!("_csrf={token}&by=2")))
        .unwrap(),
    )
    .await;
  assert_eq!(
    response.status(),
    StatusCode::SEE_OTHER,
    "a browser gets its page back rather than a page of JSON"
  );
  assert_eq!(location(&response), "/hello/norm");

  let page = host
    .handle(
      Request::get("/hello/norm")
        .header(header::COOKIE, &cookie)
        .body(Bytes::new())
        .unwrap(),
    )
    .await;
  let html = body_of(page).await;
  assert!(
    html.contains("that is not a number"),
    "the render the redirect landed on carries the failure: {html}"
  );
  assert!(html.contains("invalid"), "with its kind: {html}");

  let again = host
    .handle(
      Request::get("/hello/norm")
        .header(header::COOKIE, &cookie)
        .body(Bytes::new())
        .unwrap(),
    )
    .await;
  let html = body_of(again).await;
  assert!(
    !html.contains("that is not a number"),
    "and only that render: a reload is clean: {html}"
  );
}

#[tokio::test]
async fn a_form_caller_naming_json_gets_the_failure_as_json_rather_than_the_redirect() {
  let dir = app_dir();
  let mut toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  toml = toml.replace("[session]\nkey = \"test-key\"", "[session]\ncsrf = \"always\"\nkey = \"test-key\"");
  std::fs::write(dir.join("fsr.common.toml"), toml).unwrap();
  let mut plan = snapfire_fsr_plan::Manifest::from_text(PLAN).unwrap();
  plan.actions[1].body = Some(body(r#"(guard #t invalid "no") (ret 0)"#));
  write_manifest(&dir, &plan);
  let host = host_at(&dir).unwrap();

  let opened = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
  let cookie = cookie_of(&opened);
  let token = field(&body_of(opened).await, "csrf_token").expect("a token");

  let response = host
    .handle(
      Request::post("/_sf/action/index.bump")
        .header(header::COOKIE, &cookie)
        .header(header::ACCEPT, "application/json")
        .header(header::REFERER, "http://x/hello/norm")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Bytes::from(format!("_csrf={token}&by=2")))
        .unwrap(),
    )
    .await;
  assert_eq!(response.status(), StatusCode::BAD_REQUEST, "a caller awaiting a value is not redirected");
  let text = String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
  assert!(text.contains("\"kind\":\"invalid\""), "{text}");

  let html = body_of(
    host
      .handle(Request::get("/hello/norm").header(header::COOKIE, &cookie).body(Bytes::new()).unwrap())
      .await,
  )
  .await;
  assert!(
    !html.contains("action_failure"),
    "and nothing was left on the session for a later render: {html}"
  );
}

#[tokio::test]
async fn a_json_caller_still_gets_the_failure_as_json() {
  let dir = app_dir();
  let mut plan = snapfire_fsr_plan::Manifest::from_text(PLAN).unwrap();
  plan.actions[1].body = Some(body(r#"(guard #t invalid "no") (ret 0)"#));
  write_manifest(&dir, &plan);
  let host = host_at(&dir).unwrap();

  let response = host
    .handle(
      Request::post("/_sf/action/index.bump")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Bytes::from(r#"{"by": 2}"#))
        .unwrap(),
    )
    .await;
  assert_eq!(response.status(), StatusCode::BAD_REQUEST);
  let text = String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
  assert!(text.contains("\"kind\":\"invalid\""), "{text}");
}

#[tokio::test]
async fn the_import_map_hash_widens_script_src_without_narrowing_it() {
  let host = csp_host("[document.csp]\ndefault-src = [\"'self'\"]", false);
  let policy = csp_of(&host, "/").await.unwrap();
  assert!(policy.contains("script-src 'self' 'sha256-"), "script-src starts from default-src: {policy}");
}

#[test]
fn the_asset_sections_fill_their_defaults_when_absent() {
  let dir = app_dir();
  let config = snapfire_fsr_host::config::Config::load(&dir.join("fsr.common.toml")).unwrap();
  assert_eq!(config.dirs.styles, "styles");
  assert_eq!(config.dirs.fonts, "fonts");
  assert_eq!(config.dirs.images, "images");
  assert_eq!(config.dirs.icons, "icons");
  assert_eq!(config.images.widths, [640, 960, 1280, 1920, 2560]);
  assert_eq!(config.images.formats, ["avif", "webp"]);
  assert!(config.images.quality.is_empty());
  assert!(config.images.rewrite);
  assert!(config.images.base.is_none());
  assert!(config.images.sources.is_empty());
  assert!(config.fonts.base.is_none());
  assert!(config.fonts.faces.is_empty());
}

#[test]
fn dirs_move_where_the_styles_and_icons_are_read_from_and_the_routes_stay() {
  let dir = app_dir();
  std::fs::create_dir_all(dir.join("assets/css")).unwrap();
  std::fs::create_dir_all(dir.join("assets/icons")).unwrap();
  std::fs::write(dir.join("assets/css/site.css"), "body{}").unwrap();
  std::fs::write(dir.join("assets/icons/favicon.svg"), "<svg/>").unwrap();
  let mut toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  toml.push_str("\n[dirs]\nstyles = \"assets/css\"\nicons = \"assets/icons\"\n");
  std::fs::write(dir.join("fsr.common.toml"), toml).unwrap();

  let config = snapfire_fsr_host::config::Config::load(&dir.join("fsr.common.toml")).unwrap();
  assert_eq!(config.document.styles.as_deref(), Some(&["/static/css/site.css".to_owned()][..]));
  assert!(config.statics.iter().any(|s| s.route == "/static/css" && s.dir == "assets/css"), "{:?}", config.statics);
  assert!(config.statics.iter().any(|s| s.route == "/static/icons" && s.dir == "assets/icons"), "{:?}", config.statics);
  assert!(config.inferred.iter().any(|l| l == "static /static/css from assets/css/"), "{:?}", config.inferred);
  assert!(config.inferred.iter().any(|l| l == "static /static/icons from assets/icons/"), "{:?}", config.inferred);
  assert!(config.document.head.iter().any(|t| t.get("href").is_some_and(|h| h == "/static/icons/favicon.svg")), "{:?}", config.document.head);
}

#[test]
fn the_images_section_is_read_and_its_mistakes_are_named() {
  let dir = app_dir();
  let base = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  let load = |extra: &str| {
    std::fs::write(dir.join("fsr.common.toml"), format!("{base}\n{extra}\n")).unwrap();
    snapfire_fsr_host::config::Config::load(&dir.join("fsr.common.toml"))
  };

  let config = load("[images]\nwidths = [320, 640]\nformats = [\"webp\"]\nquality = { webp = 70 }\nrewrite = false\nbase = \"https://cdn.example.com/static\"\n\n[images.sources.cms]\ntemplate = \"https://img.example.com/{src}?w={width}&auto=format\"\n").unwrap();
  assert_eq!(config.images.widths, [320, 640]);
  assert_eq!(config.images.formats, ["webp"]);
  assert_eq!(config.images.quality.get("webp"), Some(&70));
  assert!(!config.images.rewrite);
  assert_eq!(config.images.base.as_deref(), Some("https://cdn.example.com/static"));
  assert_eq!(config.images.sources["cms"].template, "https://img.example.com/{src}?w={width}&auto=format");

  for (extra, names) in [
    ("[images]\nformats = [\"jpeg\"]\n", "`jpeg` is not `avif` or `webp`"),
    ("[images]\nquality = { avif = 120 }\n", "120 is above 100"),
    ("[images]\nwidths = [0]\n", "a width is at least 1"),
    ("[images]\nbase = \"cdn.example.com\"\n", "must be `scheme://host/path`"),
    ("[images]\nbase = \"https://cdn.example.com/\"\n", "no trailing slash"),
    ("[images.sources.cms]\ntemplate = \"https://img.example.com/x?w={width}\"\n", "must carry `{src}`"),
  ] {
    let err = load(extra).unwrap_err().to_string();
    assert!(err.contains(names), "{extra}: {err}");
  }
}

#[test]
fn the_image_origins_and_the_asset_origin_are_read_and_their_mistakes_are_named() {
  let dir = app_dir();
  let base = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  let load = |extra: &str| {
    std::fs::write(dir.join("fsr.common.toml"), format!("{base}\n{extra}\n")).unwrap();
    snapfire_fsr_host::config::Config::load(&dir.join("fsr.common.toml"))
  };

  let config = load("[images]\norigins = [\"https://cdn.example.com\", \"http://127.0.0.1:10111\"]\n\n[assets]\norigin = \"https://art.example.com\"\n").unwrap();
  assert_eq!(config.images.origins, ["https://cdn.example.com", "http://127.0.0.1:10111"]);
  assert_eq!(config.assets.origin.as_deref(), Some("https://art.example.com"));
  assert_eq!(config.public.get("assetOrigin").map(|v| v.to_value()), Some(Value::str("https://art.example.com")));
  assert!(load("").unwrap().assets.origin.is_none());

  for (extra, names) in [
    ("[images]\norigins = [\"cdn.example.com\"]\n", "images.origins: `cdn.example.com` must be `scheme://host`"),
    ("[images]\norigins = [\"https://cdn.example.com/static\"]\n", "images.origins: `https://cdn.example.com/static` must be `scheme://host`"),
    ("[assets]\norigin = \"ftp://art.example.com\"\n", "assets.origin: `ftp://art.example.com` must be `scheme://host`"),
    ("[assets]\norigin = \"https://art.example.com/\"\n", "assets.origin: `https://art.example.com/` must be `scheme://host`"),
    ("[assets]\norigin = \"https://art.example.com\"\n\n[public]\nassetOrigin = \"x\"\n", "public.assetOrigin: `[assets] origin` sets it"),
  ] {
    let err = load(extra).unwrap_err().to_string();
    assert!(err.contains(names), "{extra}: {err}");
  }
}

/// REQUESTS 11.135.
#[test]
fn the_release_environment_is_a_public_value_the_host_fills() {
  use snapfire_fsr_host::config::{Deployment, Loader};
  let dir = app_dir();
  let file = dir.join("fsr.common.toml");
  let base = std::fs::read_to_string(&file).unwrap();
  let under = |env: &str| Loader::at(&file).deployment(Deployment::default().release_env(env.to_owned())).config();
  for env in ["production", "staging", "development"] {
    assert_eq!(under(env).unwrap().public.get("releaseEnv").map(|v| v.to_value()), Some(Value::str(env)), "{env}");
  }
  std::fs::write(&file, format!("{base}\n[public]\nreleaseEnv = \"x\"\n")).unwrap();
  let err = under("production").unwrap_err().to_string();
  assert!(err.contains("public.releaseEnv: `RELEASE_ENV` sets it"), "{err}");
}

#[tokio::test]
async fn the_image_origins_and_the_asset_origin_widen_img_src() {
  let host = csp_host("[images]\norigins = [\"https://cdn.example\"]\n\n[assets]\norigin = \"https://art.example\"\n\n[document.csp]\ndefault-src = [\"'self'\"]", false);
  let policy = csp_of(&host, "/").await.unwrap();
  let img_src = policy.split("; ").find(|d| d.starts_with("img-src")).unwrap_or_default();
  assert!(img_src.contains("'self'") && img_src.contains("https://cdn.example") && img_src.contains("https://art.example"), "{policy}");
}

#[test]
fn the_fonts_section_is_read_by_key_and_its_mistakes_are_named() {
  let dir = app_dir();
  let base = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  let load = |extra: &str| {
    std::fs::write(dir.join("fsr.common.toml"), format!("{base}\n{extra}\n")).unwrap();
    snapfire_fsr_host::config::Config::load(&dir.join("fsr.common.toml"))
  };

  let config = load("[fonts]\nbase = \"https://cdn.example.com/fonts\"\n\n[fonts.sans]\nfamily = \"Inter\"\nfallback = \"Arial\"\ndisplay = \"swap\"\npreload = true\nvariable = \"--font-body\"\n\n[fonts.mono]\nfamily = \"JetBrains Mono\"\n\n[fonts.display]\nremote = \"https://fonts.googleapis.com/css2?family=Fraunces\"\n").unwrap();
  assert_eq!(config.fonts.base.as_deref(), Some("https://cdn.example.com/fonts"));
  let sans = &config.fonts.faces["sans"];
  assert_eq!(sans.family.as_deref(), Some("Inter"));
  assert_eq!(sans.fallback.as_deref(), Some("Arial"));
  assert_eq!(sans.preload, Some(true));
  assert_eq!(sans.variable.as_deref(), Some("--font-body"));
  assert_eq!(config.fonts.faces["mono"].family.as_deref(), Some("JetBrains Mono"));
  assert_eq!(config.fonts.faces["display"].remote.as_deref(), Some("https://fonts.googleapis.com/css2?family=Fraunces"));
  assert_eq!(config.fonts.faces.len(), 3);

  for (extra, names) in [
    ("[fonts.Sans]\nfamily = \"Inter\"\n", "a key is lowercase letters"),
    ("[fonts.sans]\nremote = \"fonts.googleapis.com\"\n", "must be a URL"),
    ("[fonts.sans]\nremote = \"https://x/y.css\"\nfiles = [\"a.woff2\"]\n", "two sources for one key"),
    ("[fonts.sans]\nvariable = \"font-sans\"\n", "must start with `--`"),
    ("[fonts.sans]\nweight = 400\n", "unknown field"),
  ] {
    let err = load(extra).unwrap_err().to_string();
    assert!(err.contains(names), "{extra}: {err}");
  }
}

const ASSETS_MANIFEST: &str = r#"{
  "version": 1,
  "images": { "widths": [640, 1280], "formats": ["avif", "webp"], "quality": { "avif": 60, "webp": 80 }, "base": "https://cdn.example.com", "sources": { "cms": "https://img.example.com/{src}?w={width}" } },
  "entries": [
    { "source": "src/img/hero.png", "src": "https://cdn.example.com/static/js/app/src/img/hero.0a1b2c3d.png", "hash": "0a1b2c3d", "width": 1600, "height": 900, "widths": [640, 1280, 1600], "variants": [
      { "width": 640, "format": "avif", "url": "https://cdn.example.com/static/js/app/src/img/hero.0a1b2c3d.640.avif", "path": "src/img/hero.0a1b2c3d.640.avif" },
      { "width": 1600, "format": "avif", "url": "https://cdn.example.com/static/js/app/src/img/hero.0a1b2c3d.1600.avif", "path": "src/img/hero.0a1b2c3d.1600.avif" },
      { "width": 640, "format": "webp", "url": "https://cdn.example.com/static/js/app/src/img/hero.0a1b2c3d.640.webp", "path": "src/img/hero.0a1b2c3d.640.webp" } ] },
    { "source": "src/img/logo.svg", "src": "/static/js/app/src/img/logo.9f9f9f9f.svg", "hash": "9f9f9f9f", "width": 120, "height": 40, "passthrough": true }
  ],
  "fonts": {
    "base": "https://fonts.example.com",
    "faces": [ { "key": "sans", "family": "Inter", "weight": 400, "style": "normal", "source": "fonts/Inter-Regular.woff2", "url": "https://fonts.example.com/static/js/app/fonts/Inter-Regular.8b1d0e77.woff2", "path": "fonts/Inter-Regular.8b1d0e77.woff2", "preload": true } ],
    "css": "@font-face{font-family:\"Inter\";src:url(https://fonts.example.com/static/js/app/fonts/Inter-Regular.8b1d0e77.woff2) format(\"woff2\");}:root{--font-sans:\"Inter\", sans-serif;}",
    "preload": ["https://fonts.example.com/static/js/app/fonts/Inter-Regular.8b1d0e77.woff2"],
    "remote": [ { "key": "display", "family": "Fraunces", "href": "https://fonts.googleapis.com/css2?family=Fraunces", "preconnect": ["https://fonts.googleapis.com", "https://fonts.gstatic.com"] } ],
    "variables": { "--font-sans": "\"Inter\", sans-serif" }
  }
}"#;

#[tokio::test]
async fn the_assets_manifest_puts_the_policy_the_font_css_and_the_preloads_in_the_head() {
  let dir = csp_app("[document.csp]\ndefault-src = [\"'self'\"]", false);
  std::fs::write(dir.join("generated/assets.json"), ASSETS_MANIFEST).unwrap();
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().services_over(Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])))).build().unwrap();
  let response = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
  let policy = response.headers().get(header::CONTENT_SECURITY_POLICY).unwrap().to_str().unwrap().to_owned();
  let html = body_of(response).await;

  assert!(html.contains("<meta name=\"sf:images\" content=\"{&quot;widths&quot;:[640,1280],&quot;formats&quot;:[&quot;avif&quot;,&quot;webp&quot;]"), "{html}");
  assert!(html.contains("<link rel=\"preconnect\" href=\"https://fonts.gstatic.com\" crossorigin>"), "{html}");
  assert!(html.contains("<link rel=\"preload\" as=\"font\" href=\"https://fonts.example.com/static/js/app/fonts/Inter-Regular.8b1d0e77.woff2\" crossorigin>"), "{html}");
  assert!(html.contains("<style data-sf-fonts>@font-face{font-family:\"Inter\";"), "{html}");
  assert!(html.contains("<link rel=\"stylesheet\" href=\"https://fonts.googleapis.com/css2?family=Fraunces\">"), "{html}");

  assert!(policy.contains("style-src 'self' 'sha256-"), "the inline font css is hashed into style-src: {policy}");
  assert!(policy.contains("https://fonts.googleapis.com"), "{policy}");
  assert!(policy.contains("font-src 'self' https://fonts.example.com"), "{policy}");
  let img_src = policy.split("; ").find(|d| d.starts_with("img-src")).unwrap_or_default();
  assert!(img_src.contains("https://cdn.example.com") && img_src.contains("https://img.example.com"), "{policy}");
}

#[tokio::test]
async fn a_file_rewritten_in_the_second_it_was_served_is_served_again_in_development() {
  let dir = tuned_app_with(true, "", "", "");
  let css = dir.join("public/app.css");
  let second = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_800_000_000);
  let write = |text: &str| {
    std::fs::write(&css, text).unwrap();
    std::fs::File::options().write(true).open(&css).unwrap().set_modified(second).unwrap();
  };
  write("a { color: red }");
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().build().unwrap();
  let first = host.handle(Request::get("/static/app.css").body(Bytes::new()).unwrap()).await;
  assert_eq!(first.status(), StatusCode::OK);
  let validators: Vec<(header::HeaderName, String)> = [(header::LAST_MODIFIED, header::IF_MODIFIED_SINCE), (header::ETAG, header::IF_NONE_MATCH)]
    .into_iter()
    .filter_map(|(sent, asked)| first.headers().get(&sent).map(|v| (asked, v.to_str().unwrap().to_owned())))
    .collect();
  write("a { color: blue }");
  let mut again = Request::get("/static/app.css");
  for (name, value) in &validators {
    again = again.header(name, value);
  }
  let again = host.handle(again.body(Bytes::new()).unwrap()).await;
  assert_eq!(again.status(), StatusCode::OK, "the browser's copy is the old bytes, so a 304 keeps it");
  assert_eq!(body_of(again).await, "a { color: blue }");
}

#[tokio::test]
async fn a_hashed_static_name_is_immutable_and_a_plain_one_revalidates() {
  let dir = tuned_app_with(false, "", "", "");
  std::fs::write(dir.join("public/hero.0a1b2c3d.png"), b"png").unwrap();
  std::fs::write(dir.join("public/hero.0a1b2c3d.640.avif"), b"avif").unwrap();
  std::fs::write(dir.join("public/hero.png"), b"png").unwrap();
  std::fs::write(dir.join("public/notes.v2.min.js"), b"js").unwrap();
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().build().unwrap();
  async fn cache(host: &Host, path: &str) -> Option<String> {
    let response = host.handle(Request::get(path).body(Bytes::new()).unwrap()).await;
    assert_eq!(response.status(), StatusCode::OK, "{path}");
    response.headers().get(header::CACHE_CONTROL).map(|v| v.to_str().unwrap().to_owned())
  }
  assert_eq!(cache(&host, "/static/hero.0a1b2c3d.png").await.as_deref(), Some("public, max-age=31536000, immutable"));
  assert_eq!(cache(&host, "/static/hero.0a1b2c3d.640.avif").await.as_deref(), Some("public, max-age=31536000, immutable"));
  assert_eq!(cache(&host, "/static/hero.png").await.as_deref(), Some("no-cache"));
  assert_eq!(cache(&host, "/static/notes.v2.min.js").await.as_deref(), Some("no-cache"));

  async fn cors(host: &Host, path: &str) -> Option<String> {
    let response = host.handle(Request::get(path).body(Bytes::new()).unwrap()).await;
    response.headers().get(header::ACCESS_CONTROL_ALLOW_ORIGIN).map(|v| v.to_str().unwrap().to_owned())
  }
  assert_eq!(cors(&host, "/static/hero.0a1b2c3d.png").await.as_deref(), Some("*"), "a hashed file is fetched across origins under a base");
  assert_eq!(cors(&host, "/static/hero.0a1b2c3d.640.avif").await.as_deref(), Some("*"));
  assert_eq!(cors(&host, "/static/hero.png").await, None, "a plain file is not");
}

#[tokio::test]
async fn a_components_head_rows_reach_the_document_of_every_page_rendering_it() {
  let dir = app_dir();
  let mut plan = read_plan(&dir);
  plan.components = vec![component(
    r#"(component routes/index/page.tsx#default (owner react) (render (el section () "the index"))
  (head link "rel" "preload" "as" "image" "imagesrcset" "/static/js/app/img/hero.0a1b2c3d.640.avif 640w" "imagesizes" "100vw" "fetchpriority" "high"))"#,
  )];
  write_manifest(&dir, &plan);
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().services_over(Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])))).build().unwrap();
  let html = body_of(host.handle(Request::get("/").body(Bytes::new()).unwrap()).await).await;
  let head = html.split("</head>").next().unwrap();
  assert!(head.contains("<link rel=\"preload\" as=\"image\" imagesrcset=\"/static/js/app/img/hero.0a1b2c3d.640.avif 640w\" imagesizes=\"100vw\" fetchpriority=\"high\">"), "{head}");
  let other = body_of(host.handle(Request::get("/where").body(Bytes::new()).unwrap()).await).await;
  assert!(!other.contains("imagesrcset"), "a page not rendering the module carries no preload: {other}");
}

#[cfg(feature = "tera")]
#[tokio::test]
async fn a_template_writes_a_picture_and_the_fonts_from_the_manifest() {
  let dir = app_dir();
  write_plan(&dir, BOARD_PLAN);
  std::fs::write(dir.join("generated/assets.json"), ASSETS_MANIFEST).unwrap();
  std::fs::create_dir_all(dir.join("routes/board")).unwrap();
  std::fs::write(dir.join("routes/board/page.tera"), "{{ fsr_picture(src=\"src/img/hero.png\", alt=\"The harbour\", priority=true) }}{{ fsr_picture(src=\"src/img/logo.svg\", alt=\"logo\", class=\"mark\") }}<footer>{{ fsr_fonts() }}</footer>").unwrap();
  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().services_over(transport).build().unwrap();
  let html = body_of(host.handle(Request::get("/board").body(Bytes::new()).unwrap()).await).await;
  assert!(html.contains("<picture><source type=\"image/avif\" srcset=\"https://cdn.example.com/static/js/app/src/img/hero.0a1b2c3d.640.avif 640w, https://cdn.example.com/static/js/app/src/img/hero.0a1b2c3d.1600.avif 1600w\" sizes=\"(max-width: 1600px) 100vw, 1600px\"><source type=\"image/webp\" srcset=\"https://cdn.example.com/static/js/app/src/img/hero.0a1b2c3d.640.webp 640w\" sizes=\"(max-width: 1600px) 100vw, 1600px\"><img src=\"https://cdn.example.com/static/js/app/src/img/hero.0a1b2c3d.png\" width=\"1600\" height=\"900\" alt=\"The harbour\" loading=\"eager\" decoding=\"async\" fetchpriority=\"high\"></picture>"), "{html}");
  assert!(html.contains("<img src=\"/static/js/app/src/img/logo.9f9f9f9f.svg\" width=\"120\" height=\"40\" alt=\"logo\" class=\"mark\" loading=\"lazy\" decoding=\"async\">"), "{html}");
  assert!(html.contains("<footer><link rel=\"preconnect\" href=\"https://fonts.googleapis.com\" crossorigin>"), "{html}");
  assert!(html.contains("<style data-sf-fonts>@font-face{font-family:\"Inter\";"), "{html}");

  std::fs::write(dir.join("routes/board/page.tera"), "{{ fsr_picture(src=\"src/img/absent.png\") }}").unwrap();
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().services_over(Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])))).build().unwrap();
  let response = host.handle(Request::get("/board").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR, "an image the build did not see fails the render rather than writing a broken picture");
}

fn traced_host(dev: bool, trace_section: &str) -> (Host, snapfire_fsr_host::trace::Traces, tracing::subscriber::DefaultGuard) {
  use tracing_subscriber::layer::SubscriberExt;
  let (layer, traces) = fibre_tracing::layer();
  let guard = tracing::subscriber::set_default(tracing_subscriber::registry().with(layer));
  let dir = app_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  let toml = toml.replace("[server]\n", &format!("[server]\ndev = {dev}\n"));
  std::fs::write(dir.join("fsr.common.toml"), format!("{toml}\n{trace_section}")).unwrap();
  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().services_over(transport).traces(Some(traces.clone())).build().unwrap();
  (host, traces, guard)
}

#[tokio::test]
async fn a_request_trace_stays_open_until_its_body_has_been_sent() {
  let (host, traces, _guard) = traced_host(false, "");
  let response = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
  assert!(traces.recent(1).is_empty(), "the body is still to come, so the trace is not finished");
  body_of(response).await;
  let finished = traces.recent(1);
  assert_eq!(finished.len(), 1, "reading the body ends the trace");
  assert_eq!(finished[0].root().unwrap().name, "request");
}

#[tokio::test]
async fn a_request_the_caller_got_wrong_is_rejected_not_an_error() {
  let (host, traces, _guard) = traced_host(false, "");
  let found = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
  assert_eq!(found.status(), 200);
  body_of(found).await;
  assert_eq!(traces.recent(1)[0].root().unwrap().outcome(), Some("ok"));
  let missing = host.handle(Request::get("/no/such/page").body(Bytes::new()).unwrap()).await;
  assert_eq!(missing.status(), 404);
  body_of(missing).await;
  assert_eq!(traces.recent(1)[0].root().unwrap().outcome(), Some("rejected"));
}

#[tokio::test]
async fn an_exposed_page_reads_back_its_own_trace_by_the_signed_token() {
  let (host, _traces, _guard) = traced_host(false, "[trace]\nexpose = [\"/\"]\n");
  let response = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
  let token = response.headers().get("x-sf-request").expect("an exposed path carries the token").to_str().unwrap().to_owned();
  let (id, signature) = token.split_once('.').unwrap();
  assert!(id.parse::<u64>().is_ok() && signature.len() == 64, "{token}");
  let html = body_of(response).await;
  assert!(html.contains(&format!("<meta name=\"sf-request\" content=\"{token}\">")), "{html}");

  let response = host.handle(Request::get(format!("/__fsr/trace/{token}")).body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::OK);
  assert_eq!(response.headers().get(header::CACHE_CONTROL).unwrap(), "no-store");
  let json: serde_json::Value = serde_json::from_str(&body_of(response).await).unwrap();
  assert_eq!(json["id"].as_u64(), Some(id.parse().unwrap()), "{json}");
  let spans = json["spans"].as_array().unwrap();
  assert_eq!(spans[0]["name"], "request", "{json}");
  assert_eq!(spans[0]["fields"]["path"], "/", "{json}");
  assert!(spans.iter().any(|s| s["name"] == "render"), "{json}");
  let order: Vec<String> = spans
    .iter()
    .filter(|s| ["session", "middleware", "match"].contains(&s["name"].as_str().unwrap()))
    .map(|s| format!("{}{}", s["name"].as_str().unwrap(), s["fields"]["op"].as_str().map(|op| format!(":{op}")).unwrap_or_default()))
    .collect();
  assert_eq!(order, ["session:open", "match", "session:save"], "an app with no middleware records no middleware span: {json}");
  let matched = spans.iter().find(|s| s["name"] == "match").unwrap();
  assert_eq!(matched["fields"]["pattern"], "/", "{json}");

  let forged = format!("{}.{signature}", id.parse::<u64>().unwrap() + 1);
  let response = host.handle(Request::get(format!("/__fsr/trace/{forged}")).body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::NOT_FOUND, "a signature does not carry over to another id");
}

#[tokio::test]
async fn a_path_outside_trace_expose_carries_no_token_and_no_route_answers_without_the_section() {
  let (host, _traces, _guard) = traced_host(false, "[trace]\nexpose = [\"/docs\"]\n");
  let response = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
  assert!(response.headers().get("x-sf-request").is_none());
  assert!(!body_of(response).await.contains("sf-request"));

  let (host, _traces, _guard) = traced_host(false, "");
  let response = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
  assert!(response.headers().get("x-sf-request").is_none());
  let response = host.handle(Request::get("/__fsr/trace/1.00").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::NOT_FOUND);
  assert!(!body_of(response).await.contains("no such trace"), "with nothing exposed the route does not exist");

  let (host, _traces, _guard) = traced_host(true, "");
  let response = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
  assert!(response.headers().get("x-sf-request").is_some(), "development exposes every path");
}

fn tail_of(html: &str) -> Option<serde_json::Value> {
  let open = "<script type=\"application/json\" id=\"sf-trace\">";
  let start = html.find(open)? + open.len();
  let end = start + html[start..].find("</script>")?;
  Some(serde_json::from_str(&html[start..end]).unwrap())
}

#[tokio::test]
async fn an_inlined_page_ends_with_its_own_trace_through_the_session_save() {
  let (host, _traces, _guard) = traced_host(false, "[trace]\ninline = [\"/\"]\n");
  let response = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
  assert!(response.headers().get(header::CACHE_CONTROL).unwrap().to_str().unwrap().contains("private"), "a page carrying its own trace is never shared");
  let html = body_of(response).await;
  let json = tail_of(&html).unwrap_or_else(|| panic!("no sf-trace script: {html}"));
  assert!(html.find("id=\"sf-trace\"").unwrap() < html.rfind("</body>").unwrap(), "the trace is written inside the body: {html}");
  let spans = json["spans"].as_array().unwrap();
  assert_eq!(spans[0]["name"], "request", "{json}");
  assert_eq!(spans[0]["fields"]["path"], "/", "{json}");
  assert!(spans.iter().any(|s| s["name"] == "render"), "{json}");
  assert!(spans[0]["ms"].as_f64().is_some_and(|ms| ms > 0.0), "the open root reports its time so far: {json}");
  assert!(spans.iter().any(|s| s["name"] == "session" && s["fields"]["op"] == "save"), "the session save ran before the tail: {json}");
  assert!(json["ms"].as_f64().or_else(|| json["ms"]["v"].as_f64()).unwrap() > 0.0, "the root's time is measured although it is still open: {json}");
}

#[tokio::test]
async fn an_inlined_page_behind_a_loading_boundary_is_sent_before_its_loader_answers_and_ends_with_its_trace() {
  use tracing_subscriber::layer::SubscriberExt;
  let (layer, traces) = fibre_tracing::layer();
  let _guard = tracing::subscriber::set_default(tracing_subscriber::registry().with(layer));
  let dir = app_dir();
  let plan = SHELF_PLAN.replace(r#"(body (ret (obj (day "Monday"))))"#, "(body (ret (obj (day (call shop list)))))").replace("(body (ret (obj (tools (call shop list)))))", r#"(body (ret (obj (tools "none"))))"#);
  write_plan(&dir, &plan);
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), format!("{toml}\n[trace]\ninline = [\"/shelf\"]\n")).unwrap();
  let gate = Arc::new(tokio::sync::Semaphore::new(0));
  let held = gate.clone();
  let transport = Arc::new(snapfire_fsr_service::LocalTransport::new().method("shop.list", move |_| {
    let held = held.clone();
    async move {
      held.acquire().await.expect("the gate stays open").forget();
      Ok(Value::seq(vec![Value::str("Monday")]))
    }
  }));
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().services_over(transport).traces(Some(traces)).build().unwrap();

  let mut body = host.handle(Request::get("/shelf").body(Bytes::new()).unwrap()).await.into_body();
  let first = tokio::time::timeout(std::time::Duration::from_secs(5), body.frame()).await.expect("the document is sent while its loader is still running");
  let first = String::from_utf8(first.unwrap().unwrap().into_data().unwrap().to_vec()).unwrap();
  assert!(first.contains("routes/slots/late/loading.tsx") && first.contains("</html>"), "the whole document with its fallback: {first}");
  assert!(!first.contains("Monday") && !first.contains("id=\"sf-trace\""), "{first}");

  gate.add_permits(1);
  let mut rest = String::new();
  while let Some(frame) = body.frame().await {
    rest.push_str(&String::from_utf8(frame.unwrap().into_data().unwrap().to_vec()).unwrap());
  }
  assert!(rest.contains("<template data-sf-fill") && rest.contains("Monday"), "{rest}");
  let json = tail_of(&rest).unwrap_or_else(|| panic!("no sf-trace script: {rest}"));
  assert!(rest.find("id=\"sf-trace\"").unwrap() > rest.rfind("__sfFill(").unwrap() && rest.ends_with("</script>"), "the trace is the last thing written, after the fill: {rest}");
  assert_eq!(json["spans"][0]["name"], "request", "{json}");
  assert!(json["spans"].as_array().unwrap().iter().any(|span| span["name"] == "call"), "the loader that answered late is in the trace: {json}");
}

#[tokio::test]
async fn a_path_outside_trace_inline_and_a_payload_carry_no_tail() {
  let (host, _traces, _guard) = traced_host(false, "[trace]\ninline = [\"/docs\"]\n");
  let html = body_of(host.handle(Request::get("/").body(Bytes::new()).unwrap()).await).await;
  assert!(!html.contains("sf-trace"), "{html}");

  let (host, _traces, _guard) = traced_host(false, "[trace]\ninline = [\"/\"]\n");
  let payload = body_of(host.handle(Request::get("/?__payload").body(Bytes::new()).unwrap()).await).await;
  assert!(!payload.contains("sf-trace"), "{payload}");
}

#[tokio::test]
async fn a_trace_span_names_its_parent_so_calls_from_concurrent_loaders_sit_under_the_loader_that_made_them() {
  use tracing_subscriber::layer::SubscriberExt;
  let (layer, traces) = fibre_tracing::layer();
  let _guard = tracing::subscriber::set_default(tracing_subscriber::registry().with(layer));
  let dir = app_dir();
  let plan = SHELF_PLAN.replace(
    r#"(body (ret (obj (name "The Shed")))))"#,
    "(body (let first (call shop list)) (ret (obj (name (call shop list))))))",
  );
  write_plan(&dir, &plan);
  let transport = Arc::new(snapfire_fsr_service::LocalTransport::new().method("shop.list", |_| async {
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    Ok(Value::seq(vec![Value::str("drill")]))
  }));
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().services_over(transport).traces(Some(traces.clone())).build().unwrap();
  let response = host.handle(Request::get("/shelf").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), 200);
  body_of(response).await;

  let json: serde_json::Value = serde_json::from_str(&snapfire_fsr_core::json::stringify(&snapfire_fsr_host::trace::to_value(&traces.recent(1)), "", snapfire_fsr_core::json::Integers::Digits).unwrap()).unwrap();
  let spans = json[0]["spans"].as_array().unwrap();
  assert_eq!(spans[0]["parent"], serde_json::Value::Null, "the root has no parent: {json}");
  for (i, span) in spans.iter().enumerate().skip(1) {
    let parent = span["parent"].as_u64().unwrap_or_else(|| panic!("span {i} names no parent: {json}")) as usize;
    assert!(parent < i, "a parent opens before its child: {json}");
    assert_eq!(span["depth"].as_u64().unwrap(), spans[parent]["depth"].as_u64().unwrap() + 1, "{json}");
  }
  let calls_under = |id: &str| {
    let at = spans.iter().position(|span| span["name"] == "source" && span["fields"]["id"] == id).unwrap_or_else(|| panic!("no source {id}: {json}"));
    spans.iter().filter(|span| span["name"] == "call" && span["parent"].as_u64() == Some(at as u64)).count()
  };
  assert_eq!((calls_under("shelf.layout"), calls_under("shelf.page")), (2, 1), "{json}");
  let page = spans.iter().position(|span| span["fields"]["id"] == "shelf.page").unwrap();
  let layout = spans.iter().position(|span| span["fields"]["id"] == "shelf.layout").unwrap();
  let last_layout_call = spans.iter().rposition(|span| span["name"] == "call" && span["parent"].as_u64() == Some(layout as u64)).unwrap();
  assert!(last_layout_call > page, "the loaders overlapped, so a call of the layout opens after the page's loader: {json}");
}

#[test]
fn a_trace_field_cannot_close_the_inline_script() {
  let mut fields = std::collections::HashMap::new();
  fields.insert("path".to_owned(), fibre_tracing::Value::Str("/</script><script>alert(1)</script>".to_owned()));
  let trace = fibre_tracing::Trace {
    id: 1,
    trace_id: vec![1],
    parent_ref: None,
    started_at: std::time::SystemTime::UNIX_EPOCH,
    duration: std::time::Duration::from_millis(1),
    spans: vec![fibre_tracing::Span {
      name: "request",
      target: "fsr::trace".to_owned(),
      level: tracing::Level::INFO,
      parent: None,
      depth: 0,
      at: std::time::Duration::ZERO,
      duration: std::time::Duration::from_millis(1),
      fields,
    }],
  };
  let script = snapfire_fsr_host::trace::tail_script(&trace);
  assert!(script.starts_with("<script type=\"application/json\" id=\"sf-trace\">") && script.ends_with("</script>"), "{script}");
  assert_eq!(script.matches("</script>").count(), 1, "{script}");
  let json = tail_of(&script).unwrap();
  assert_eq!(json["spans"][0]["fields"]["path"], "/</script><script>alert(1)</script>", "the field reads back whole: {json}");
}

#[tokio::test]
async fn trace_paths_are_route_patterns_so_the_root_is_the_home_page_alone() {
  let (host, _traces, _guard) = traced_host(false, "[trace]\nexpose = [\"/\"]\ninline = [\"/\"]\n");
  let home = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
  assert!(home.headers().get("x-sf-request").is_some());
  assert!(tail_of(&body_of(home).await).is_some());
  let other = host.handle(Request::get("/where").body(Bytes::new()).unwrap()).await;
  assert!(other.headers().get("x-sf-request").is_none(), "`/` is the home page, not a prefix");
  assert!(tail_of(&body_of(other).await).is_none());

  let (host, _traces, _guard) = traced_host(false, "[trace]\nexpose = [\"/{*rest}\"]\ninline = [\"/{*rest}\"]\n");
  let other = host.handle(Request::get("/where").body(Bytes::new()).unwrap()).await;
  assert!(other.headers().get("x-sf-request").is_some(), "a catch-all covers the paths under it");
  assert!(tail_of(&body_of(other).await).is_some());
}

#[test]
fn a_trace_entry_that_is_not_a_route_pattern_is_refused() {
  let dir = app_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), format!("{toml}\n[trace]\ninline = [\"/{{\"]\n")).unwrap();
  let err = Host::from(dir.join("fsr.common.toml")).err().expect("refused").to_string();
  assert!(err.contains("trace.inline `/{` is not a route pattern"), "{err}");
}

#[test]
fn a_trace_inline_entry_that_is_not_a_path_is_refused() {
  let dir = app_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), format!("{toml}\n[trace]\ninline = [\"docs\"]\n")).unwrap();
  let err = Host::from(dir.join("fsr.common.toml")).err().expect("refused").to_string();
  assert!(err.contains("trace.inline `docs` must be a path"), "{err}");
}

#[test]
fn a_trace_expose_entry_that_is_not_a_path_is_refused() {
  let dir = app_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), format!("{toml}\n[trace]\nexpose = [\"docs\"]\n")).unwrap();
  let err = Host::from(dir.join("fsr.common.toml")).err().expect("refused").to_string();
  assert!(err.contains("trace.expose `docs` must be a path"), "{err}");
}

#[test]
fn an_application_runs_on_the_web_unless_its_app_section_says_terminal() {
  use snapfire_fsr_host::config::{Config, Runs};
  let dir = app_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  assert_eq!(Config::load(dir.join("fsr.common.toml")).unwrap().runs, Runs::Web);
  std::fs::write(dir.join("fsr.common.toml"), toml.replacen("[app]\n", "[app]\nruns = \"terminal\"\n", 1)).unwrap();
  assert_eq!(Config::load(dir.join("fsr.common.toml")).unwrap().runs, Runs::Terminal);
  std::fs::write(dir.join("fsr.common.toml"), toml.replacen("[app]\n", "[app]\nruns = \"window\"\n", 1)).unwrap();
  let err = Config::load(dir.join("fsr.common.toml")).unwrap_err().to_string();
  assert!(err.contains("window"), "{err}");
}

#[test]
fn the_hosts_fsr_add_fetches_from_are_read_from_the_vendor_section() {
  let dir = app_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  assert_eq!(snapfire_fsr_host::config::Config::load(dir.join("fsr.common.toml")).unwrap().vendor, None);
  std::fs::write(dir.join("fsr.common.toml"), format!("{toml}\n[vendor]\nhosts = [\"https://esm.internal\", \"https://esm.sh\"]\n")).unwrap();
  let config = snapfire_fsr_host::config::Config::load(dir.join("fsr.common.toml")).unwrap();
  assert_eq!(config.vendor.map(|v| v.hosts), Some(vec!["https://esm.internal".to_owned(), "https://esm.sh".to_owned()]));
}

/// REQUESTS 11.130.
#[test]
fn a_registry_its_token_variable_and_sources_are_read_from_the_vendor_section() {
  use snapfire_fsr_host::config::VendorSource;
  let dir = app_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(
    dir.join("fsr.common.toml"),
    format!("{toml}\n[vendor]\nregistry = \"https://npm.acme.test\"\ntoken_env = \"ACME_NPM_TOKEN\"\n\n[vendor.sources]\n\"beta\" = \"disk\"\n\"htmx.org\" = \"npm\"\n\"@acme/\" = {{ registry = \"https://npm.scoped.test\", token_env = \"SCOPED_TOKEN\" }}\n"),
  )
  .unwrap();
  let vendor = snapfire_fsr_host::config::Config::load(dir.join("fsr.common.toml")).unwrap().vendor.unwrap();
  assert_eq!(vendor.registry.as_deref(), Some("https://npm.acme.test"));
  assert_eq!(vendor.token_env.as_deref(), Some("ACME_NPM_TOKEN"));
  assert_eq!(vendor.sources.get("beta"), Some(&VendorSource::Disk), "{:?}", vendor.sources);
  assert_eq!(vendor.sources.get("htmx.org"), Some(&VendorSource::Npm), "a key with a dot is one name: {:?}", vendor.sources);
  assert_eq!(vendor.sources.get("@acme/"), Some(&VendorSource::Registry { registry: "https://npm.scoped.test".to_owned(), token_env: Some("SCOPED_TOKEN".to_owned()) }), "{:?}", vendor.sources);
  std::fs::write(dir.join("fsr.common.toml"), format!("{toml}\n[vendor.sources]\n\"beta\" = \"elsewhere\"\n")).unwrap();
  let refused = snapfire_fsr_host::config::Config::load(dir.join("fsr.common.toml")).unwrap_err().to_string();
  assert!(refused.contains("elsewhere"), "{refused}");
}

/// DEFECTS 1.320.
#[test]
fn a_config_error_names_the_file_that_wrote_the_key_and_its_path() {
  let dir = app_dir();
  std::fs::write(dir.join("fsr.local.yaml"), "clients:\n  shop:\n    http:\n      host: \"\"\n").unwrap();
  let refused = snapfire_fsr_host::config::Config::load(&dir).unwrap_err().to_string();
  assert!(refused.contains("fsr.local.yaml"), "the error names the file that wrote the key: {refused}");
  assert!(!refused.contains("fsr.common.toml:"), "and not the first file found: {refused}");
  assert!(refused.contains("clients.shop.http"), "and the key's path: {refused}");
}

#[test]
fn a_desktop_name_is_read_from_its_section_and_absent_without_one() {
  let dir = app_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  assert_eq!(snapfire_fsr_host::config::Config::load(dir.join("fsr.common.toml")).unwrap().desktop, None);
  std::fs::write(dir.join("fsr.common.toml"), format!("{toml}\n[desktop]\nname = \"Uploads\"\n")).unwrap();
  let config = snapfire_fsr_host::config::Config::load(dir.join("fsr.common.toml")).unwrap();
  assert_eq!(config.desktop.and_then(|d| d.name).as_deref(), Some("Uploads"));
}

#[test]
fn a_desktop_window_serves_over_loopback_with_cookies_in_memory_unless_the_section_says_otherwise() {
  use snapfire_fsr_host::config::{Config, DesktopCookies, DesktopServe};
  let dir = app_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), format!("{toml}\n[desktop]\nname = \"Uploads\"\n")).unwrap();
  let desktop = Config::load(dir.join("fsr.common.toml")).unwrap().desktop.unwrap();
  assert_eq!((desktop.serve, desktop.cookies), (DesktopServe::Loopback, DesktopCookies::Memory));
  std::fs::write(dir.join("fsr.common.toml"), format!("{toml}\n[desktop]\nserve = \"scheme\"\ncookies = \"disk\"\n")).unwrap();
  let desktop = Config::load(dir.join("fsr.common.toml")).unwrap().desktop.unwrap();
  assert_eq!((desktop.serve, desktop.cookies), (DesktopServe::Scheme, DesktopCookies::Disk));
}

#[test]
fn a_desktop_package_reads_its_identifier_icon_version_minimum_and_document_types() {
  use snapfire_fsr_host::config::{Config, DocumentRole};
  let dir = app_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  let section = "\n[desktop]\nname = \"Notes\"\nidentifier = \"com.example.notes\"\nicon = \"icon.png\"\nversion = \"1.2.3\"\nminimum_macos = \"13.0\"\n\n[[desktop.documents]]\nname = \"Note\"\nextensions = [\"md\", \"txt\"]\n\n[[desktop.documents]]\nname = \"Image\"\nextensions = [\"png\"]\nrole = \"editor\"\n";
  std::fs::write(dir.join("fsr.common.toml"), format!("{toml}{section}")).unwrap();
  let desktop = Config::load(dir.join("fsr.common.toml")).unwrap().desktop.unwrap();
  assert_eq!(desktop.identifier.as_deref(), Some("com.example.notes"));
  assert_eq!(desktop.icon.as_deref(), Some("icon.png"));
  assert_eq!(desktop.version.as_deref(), Some("1.2.3"));
  assert_eq!(desktop.minimum_macos.as_deref(), Some("13.0"));
  assert_eq!(desktop.documents.len(), 2);
  assert_eq!((desktop.documents[0].name.as_str(), desktop.documents[0].extensions.clone(), desktop.documents[0].role), ("Note", vec!["md".to_owned(), "txt".to_owned()], DocumentRole::Viewer));
  assert_eq!(desktop.documents[1].role, DocumentRole::Editor);
}

#[test]
fn a_desktop_key_the_section_does_not_take_is_refused() {
  let dir = app_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), format!("{toml}\n[desktop]\nidentifer = \"com.example.notes\"\n")).unwrap();
  let err = snapfire_fsr_host::config::Config::load(dir.join("fsr.common.toml")).err().expect("refused").to_string();
  assert!(err.contains("desktop: unknown field `identifer`") && err.contains("`identifier`"), "{err}");
}

fn packaged_app(root: &std::path::Path) -> PathBuf {
  let tree = root.join("Notes.app/Contents/Resources").join(snapfire_fsr_host::config::PACKAGED_TREE);
  std::fs::create_dir_all(tree.join("config")).unwrap();
  std::fs::create_dir_all(root.join("Notes.app/Contents/MacOS")).unwrap();
  std::fs::write(tree.join("config/fsr.common.toml"), "[app]\ndir = \"app\"\n\n[server]\nlisten = \"127.0.0.1:0\"\n").unwrap();
  tree
}

#[test]
fn an_executable_inside_a_macos_bundle_finds_the_tree_in_its_resources() {
  use snapfire_fsr_host::config::packaged_tree;
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-packaged-{}-{}", std::process::id(), rand_suffix()));
  assert_eq!(packaged_tree(&root.join("Notes.app/Contents/MacOS/notes")), None, "no tree, no bundle");
  let tree = packaged_app(&root);
  assert_eq!(packaged_tree(&root.join("Notes.app/Contents/MacOS/notes")), Some(tree.clone()));
  assert_eq!(packaged_tree(&root.join("target/release/notes")), None);
  assert_eq!(packaged_tree(&root.join("Notes.app/Contents/Resources/notes")), None, "only an executable under Contents/MacOS");
  std::fs::create_dir_all(root.join("plain/Contents/MacOS")).unwrap();
  std::fs::create_dir_all(root.join("plain/Contents/Resources").join(snapfire_fsr_host::config::PACKAGED_TREE)).unwrap();
  assert_eq!(packaged_tree(&root.join("plain/Contents/MacOS/notes")), None, "only inside a directory named .app");
}

#[test]
fn a_packaged_loader_reads_the_bundles_tree_in_production_and_the_development_path_outside_one() {
  use snapfire_fsr_host::config::Loader;
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-packaged-loader-{}-{}", std::process::id(), rand_suffix()));
  let tree = packaged_app(&root);
  let dev = app_dir();
  let inside = Loader::packaged(&root.join("Notes.app/Contents/MacOS/notes"), &dev);
  assert_eq!(inside.path(), tree);
  let config = inside.config().unwrap();
  assert_eq!(config.root, tree);
  let expected = std::env::var("RELEASE_ENV").ok().filter(|v| !v.trim().is_empty()).unwrap_or_else(|| "production".to_owned());
  assert_eq!(config.deployment.unwrap().release_env, expected);
  let outside = Loader::packaged(&root.join("target/release/notes"), &dev);
  assert_eq!(outside.path(), dev);
}

#[test]
fn a_desktop_serve_the_window_cannot_use_is_refused() {
  let dir = app_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), format!("{toml}\n[desktop]\nserve = \"pipe\"\n")).unwrap();
  let err = snapfire_fsr_host::config::Config::load(dir.join("fsr.common.toml")).err().expect("refused").to_string();
  assert!(err.contains("desktop") && err.contains("pipe"), "{err}");
}

/// `preload_app` with a bundle the compiler built minified: every output has a `.min` twin but
/// `src/ui/Late.js`. The import map names two of the bundle's modules by bare specifiers.
fn minified_app(dev: bool, minified: bool) -> PathBuf {
  let dir = preload_app(dev, "");
  std::fs::write(
    dir.join("importmap.json"),
    r#"{"imports":{"@snapfire/fsr/client":"/static/js/fsr/index.js","@app/shared":"/static/js/app/src/shared.js","@app/late":"/static/js/app/src/ui/Late.js"}}"#,
  )
  .unwrap();
  let suffix = if minified { r#""minified":".min","# } else { "" };
  std::fs::write(
    dir.join("dist/.snapfire-build.json"),
    format!(
      r#"{{"publicPath":"/static/js/app/","entries":["src/main.js"],{suffix}
        "styles":["src/ui/Card.vue.css"],
        "outputs":["generated/islands.js","generated/islands.min.js","src/main.js","src/main.min.js","src/shared.js","src/shared.min.js","src/ui/Card.vue.css","src/ui/Card.vue.min.css","src/ui/Late.js"],
        "graph":{{"src/main.js":["generated/islands.js"]}},
        "externals":["@snapfire/fsr/client"]}}"#
    ),
  )
  .unwrap();
  dir
}

#[test]
fn the_styles_the_configuration_wrote_are_kept_apart_from_the_sheets_the_host_adds() {
  for (written, expected) in [(r#"styles = ["/static/js/app/src/ui/wall.css"]"#, vec!["/static/js/app/src/ui/wall.css"]), ("", vec![])] {
    let dir = tuned_app_with(false, "", written, "");
    std::fs::create_dir_all(dir.join("dist")).unwrap();
    std::fs::write(dir.join("dist/.snapfire-build.json"), r#"{"publicPath":"/static/js/app/","styles":["src/ui/Card.vue.css"],"outputs":["src/ui/Card.vue.css"]}"#).unwrap();
    let config = snapfire_fsr_host::config::Config::load(dir.join("fsr.common.toml")).unwrap();
    assert_eq!(config.document.written_styles, expected, "{written}");
    let mut all = expected.clone();
    all.push("/static/js/app/src/ui/Card.vue.css");
    assert_eq!(config.document.styles.as_deref().unwrap_or_default(), all, "{written}");
  }
}

#[test]
fn a_bundle_url_and_the_application_file_it_serves_map_both_ways() {
  use snapfire_fsr_host::config::{bundle_file, bundle_url};
  for route in ["/static/js/app", "/static/js/app/"] {
    assert_eq!(bundle_file(route, "/static/js/app/src/ui/wall.css"), Some("src/ui/wall.css"), "{route}");
    assert_eq!(bundle_file(route, "/static/js/app/src/ui/wall.css?v=2"), Some("src/ui/wall.css"), "{route}");
    assert_eq!(bundle_file(route, "/static/js/application/x.css"), None, "{route}");
    assert_eq!(bundle_file(route, "/static/css/site.css"), None, "{route}");
    assert_eq!(bundle_file(route, "https://cdn.example.com/static/js/app/x.css"), None, "{route}");
    assert_eq!(bundle_url(route, "src/ui/wall.css"), "/static/js/app/src/ui/wall.css", "{route}");
  }
}

/// A minified module imports its siblings by their `.min` names, so a page naming any module of a
/// minified bundle by its plain name loads it twice.
#[tokio::test]
async fn a_host_outside_development_serves_the_application_s_minified_bundle() {
  let host = tuned_host(&minified_app(false, true));
  let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(html.contains(r#"src="/static/js/app/src/main.min.js""#), "the entry: {html}");
  assert!(html.contains(r#"modulepreload" href="/static/js/app/generated/islands.min.js""#), "the preload: {html}");
  assert!(html.contains(r#"href="/static/js/app/src/ui/Card.vue.min.css""#), "the component stylesheet: {html}");
  assert!(html.contains(r#""@app/shared":"/static/js/app/src/shared.min.js""#), "the import map: {html}");
  assert!(html.contains(r#""@app/late":"/static/js/app/src/ui/Late.js""#), "an output with no twin keeps its name: {html}");
  assert!(!html.contains("/static/js/app/src/main.js"), "{html}");
}

#[tokio::test]
async fn a_development_host_or_an_unminified_bundle_serves_the_readable_one() {
  for (dev, minified) in [(true, true), (false, false)] {
    let host = tuned_host(&minified_app(dev, minified));
    let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
    assert!(html.contains(r#"src="/static/js/app/src/main.js""#), "dev {dev} minified {minified}: {html}");
    assert!(!html.contains("/static/js/app/src/main.min.js") && !html.contains("islands.min.js") && !html.contains("Card.vue.min.css") && !html.contains("shared.min.js"), "dev {dev} minified {minified}: {html}");
  }
}

fn hashed_app(dev: bool) -> PathBuf {
  let dir = minified_app(dev, true);
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), toml.replace("[server]\n", "[server]\nstatic_max_age = 3600\n")).unwrap();
  for (path, body) in [
    ("src/main.js", "import './shared.js';"),
    ("src/main.min.js", "import'./shared.min.js';"),
    ("src/shared.js", "export const a = 1;"),
    ("src/shared.min.js", "export const a=1;"),
    ("generated/islands.js", "export {};"),
    ("generated/islands.min.js", "export{};"),
    ("src/ui/Card.vue.css", ".card { color: red; }"),
    ("src/ui/Card.vue.min.css", ".card{color:red}"),
    ("src/ui/Late.js", "export const late = 1;"),
  ] {
    let file = dir.join("dist").join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, body).unwrap();
  }
  dir
}

fn content_hash(body: &str) -> String {
  use sha2::Digest;
  sha2::Sha256::digest(body.as_bytes()).iter().take(4).map(|b| format!("{b:02x}")).collect()
}

#[tokio::test]
async fn a_host_outside_development_names_the_bundle_s_modules_by_their_content() {
  let host = tuned_host(&hashed_app(false));
  let main = format!("/static/js/app/src/main.min.{}.js", content_hash("import'./shared.min.js';"));
  let shared = format!("/static/js/app/src/shared.min.{}.js", content_hash("export const a=1;"));
  let islands = format!("/static/js/app/generated/islands.min.{}.js", content_hash("export{};"));
  let card = format!("/static/js/app/src/ui/Card.vue.min.{}.css", content_hash(".card{color:red}"));
  let late = format!("/static/js/app/src/ui/Late.{}.js", content_hash("export const late = 1;"));
  let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(html.contains(&format!(r#"src="{main}""#)), "the entry: {html}");
  assert!(html.contains(&format!(r#"modulepreload" href="{islands}""#)), "the preload: {html}");
  assert!(html.contains(&format!(r#"href="{card}""#)), "the component stylesheet: {html}");
  assert!(html.contains(&format!(r#""@app/shared":"{shared}""#)), "a bare specifier: {html}");
  assert!(html.contains(&format!(r#""/static/js/app/src/shared.min.js":"{shared}""#)), "a relative import resolves through the map: {html}");
  assert!(html.contains(&format!(r#""@app/late":"{late}""#)), "an output with no twin: {html}");

  let response = host.handle(Request::get(shared.as_str()).body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::OK);
  assert_eq!(response.headers().get("cache-control").unwrap(), "public, max-age=31536000, immutable");
  assert_eq!(body_of(response).await, "export const a=1;");
  let stale = host.handle(Request::get("/static/js/app/src/shared.min.00000000.js").body(Bytes::new()).unwrap()).await;
  assert_eq!(stale.status(), StatusCode::NOT_FOUND, "a name for content the build no longer holds");
  assert_eq!(header_of(&host, "/static/js/app/src/shared.min.js", "cache-control").await.as_deref(), Some("no-cache"), "a module by its own name is revalidated whatever static_max_age says");
  assert_eq!(header_of(&host, "/static/app.js", "cache-control").await.as_deref(), Some("public, max-age=3600"), "a file outside the bundle keeps the lifetime");
}

/// `hashed_app` laid out as `fsr bundle` writes it: the build facts stay in `dist/` and the outputs
/// move under the static root that serves the bundle's route.
fn deployed_app() -> PathBuf {
  let dir = hashed_app(false);
  let served = dir.join("serve/static/js/app");
  std::fs::create_dir_all(served.parent().unwrap()).unwrap();
  std::fs::rename(dir.join("dist"), &served).unwrap();
  std::fs::create_dir_all(dir.join("dist")).unwrap();
  std::fs::copy(served.join(".snapfire-build.json"), dir.join("dist/.snapfire-build.json")).unwrap();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), format!("{toml}\n[[static]]\nroute = \"/static/js/app\"\ndir = \"serve/static/js/app\"\n")).unwrap();
  dir
}

#[tokio::test]
async fn a_deploy_tree_names_the_bundle_s_modules_by_the_content_its_static_root_serves() {
  let host = tuned_host(&deployed_app());
  let main = format!("/static/js/app/src/main.min.{}.js", content_hash("import'./shared.min.js';"));
  let shared = format!("/static/js/app/src/shared.min.{}.js", content_hash("export const a=1;"));
  let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(html.contains(&format!(r#"src="{main}""#)), "the entry: {html}");
  let response = host.handle(Request::get(shared.as_str()).body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::OK);
  assert_eq!(response.headers().get("cache-control").unwrap(), "public, max-age=31536000, immutable");
  assert_eq!(body_of(response).await, "export const a=1;");
}

#[tokio::test]
async fn a_development_host_names_the_bundle_s_modules_as_written() {
  let host = tuned_host(&hashed_app(true));
  let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(html.contains(r#"src="/static/js/app/src/main.js""#), "{html}");
  assert!(!html.contains("\"/static/js/app/src/shared.js\":"), "{html}");
}

/// `hashed_app` with a Vue component the compiler wrote under its source name.
fn component_app(dev: bool) -> PathBuf {
  let dir = hashed_app(dev);
  let facts = std::fs::read_to_string(dir.join("dist/.snapfire-build.json")).unwrap();
  std::fs::write(dir.join("dist/.snapfire-build.json"), facts.replace(r#""src/ui/Late.js"]"#, r#""src/ui/Late.js","src/ui/Card.vue","src/ui/Card.min.vue"]"#)).unwrap();
  std::fs::write(dir.join("dist/src/ui/Card.vue"), "export default { name: 'Card' };").unwrap();
  std::fs::write(dir.join("dist/src/ui/Card.min.vue"), "export default{name:'Card'};").unwrap();
  dir
}

#[tokio::test]
async fn a_compiled_component_is_served_as_a_module_under_its_source_name() {
  let host = tuned_host(&component_app(true));
  let response = host.handle(Request::get("/static/js/app/src/ui/Card.vue").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::OK);
  assert_eq!(response.headers().get("content-type").unwrap(), "text/javascript; charset=utf-8");

  let host = tuned_host(&component_app(false));
  let hashed = format!("/static/js/app/src/ui/Card.min.{}.vue", content_hash("export default{name:'Card'};"));
  let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(html.contains(&format!(r#""/static/js/app/src/ui/Card.min.vue":"{hashed}""#)), "{html}");
  let response = host.handle(Request::get(hashed.as_str()).body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::OK);
  assert_eq!(response.headers().get("content-type").unwrap(), "text/javascript; charset=utf-8");
  assert_eq!(response.headers().get("cache-control").unwrap(), "public, max-age=31536000, immutable");
}

#[tokio::test]
async fn a_mounted_site_s_minified_bundle_is_served_by_a_shell_outside_development() {
  let site = site_dir();
  let toml = std::fs::read_to_string(site.join("fsr.common.toml")).unwrap();
  std::fs::write(site.join("fsr.common.toml"), toml.replace("entry = \"/static/app.js\"", "entry = \"/shop/static/js/app/src/main.js\"")).unwrap();
  std::fs::create_dir_all(site.join("dist")).unwrap();
  std::fs::write(
    site.join("dist/.snapfire-build.json"),
    r#"{"publicPath":"/shop/static/js/app/","entries":["src/main.js"],"minified":".min",
        "outputs":["src/main.js","src/main.min.js"],"graph":{"src/main.js":[]}}"#,
  )
  .unwrap();
  let shell = shell_dir();
  let toml = std::fs::read_to_string(shell.join("fsr.common.toml")).unwrap();
  std::fs::write(shell.join("fsr.common.toml"), toml.replace("[server]\n", "[server]\ndev = false\n")).unwrap();
  let transport = Arc::new(MockTransport::new().returns("shop:shop.list", Value::seq(vec![Value::str("b")])));
  let mount = snapfire_fsr_host::Mount::new("shop", "dev", "deadbeef", false, snapfire_fsr_host::Loader::at(&site).load().unwrap());
  let host = Host::from(shell.join("fsr.common.toml")).unwrap().services_over(transport).mount(mount).build().unwrap();

  let html = body_of(host.handle(Request::get("/shop/").body(Bytes::new()).unwrap()).await).await;
  assert!(html.contains(r#"<script type="module" src="/shop/static/js/app/src/main.min.js"></script>"#), "{html}");
  let payload = body_of(host.handle(Request::get("/shop/?__payload").body(Bytes::new()).unwrap()).await).await;
  assert!(payload.contains("E \"/shop/static/js/app/src/main.min.js\""), "{payload}");
}

#[test]
fn a_session_key_left_at_the_scaffold_s_placeholder_refuses_to_start() {
  let dir = app_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  let toml = toml.replacen("key = \"test-key\"", &format!("key = \"{}\"", snapfire_fsr_host::config::SESSION_KEY_PLACEHOLDER), 1);
  std::fs::write(dir.join("fsr.common.toml"), toml).unwrap();
  let err = Host::from(dir.join("fsr.common.toml")).unwrap().build().err().expect("refused");
  assert!(err.to_string().contains("placeholder"), "{err}");
}

/// `minified_app`'s bundle with a stylesheet under `styles/` among its outputs, as `fsr build`
/// compiles one, and the directory beside the app the host infers `document.styles` from.
fn styled_app(dev: bool, compiled: bool) -> PathBuf {
  let dir = minified_app(dev, true);
  std::fs::create_dir_all(dir.join("styles")).unwrap();
  std::fs::write(dir.join("styles/site.css"), "body { color: black; }\n").unwrap();
  let facts = std::fs::read_to_string(dir.join("dist/.snapfire-build.json")).unwrap();
  let facts = match compiled {
    true => facts.replace("\"src/ui/Late.js\"]", "\"src/ui/Late.js\",\"styles/site.css\",\"styles/site.min.css\"]"),
    false => facts,
  };
  std::fs::write(dir.join("dist/.snapfire-build.json"), facts).unwrap();
  dir
}

#[tokio::test]
async fn a_stylesheet_under_styles_is_linked_as_the_bundle_compiled_it() {
  let render = |dir: PathBuf| async move { tuned_host(&dir).render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap() };
  let html = render(styled_app(false, true)).await;
  assert!(html.contains(r#"href="/static/js/app/styles/site.min.css""#), "outside development, the minified twin: {html}");
  assert!(!html.contains("/static/css/site.css"), "{html}");
  let html = render(styled_app(true, true)).await;
  assert!(html.contains(r#"href="/static/js/app/styles/site.css""#), "in development, the readable copy: {html}");
  let html = render(styled_app(false, false)).await;
  assert!(html.contains(r#"href="/static/css/site.css""#), "a bundle that did not compile it leaves the directory's own file: {html}");
}

#[tokio::test]
async fn the_named_theme_sheets_the_bundle_compiled_are_linked_after_the_others() {
  let dir = styled_app(false, true);
  std::fs::create_dir_all(dir.join("styles/themes")).unwrap();
  std::fs::write(dir.join("styles/themes/ocean.css"), "@theme {\n  --color-brand: #0e7490;\n}\n").unwrap();
  let facts = std::fs::read_to_string(dir.join("dist/.snapfire-build.json")).unwrap();
  let facts = facts.replace("\"styles/site.min.css\"]", "\"styles/site.min.css\",\"styles/themes/default.css\",\"styles/themes/default.min.css\",\"styles/themes/ocean.css\",\"styles/themes/ocean.min.css\"]");
  std::fs::write(dir.join("dist/.snapfire-build.json"), facts).unwrap();
  let html = tuned_host(&dir).render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  let site = html.find(r#"href="/static/js/app/styles/site.min.css""#).expect(&html);
  let default = html.find(r#"href="/static/js/app/styles/themes/default.min.css""#).expect(&html);
  let ocean = html.find(r#"href="/static/js/app/styles/themes/ocean.min.css""#).expect(&html);
  assert!(site < default && default < ocean, "{html}");
}

fn app_with_public() -> PathBuf {
  let dir = app_dir_with("\n[dirs]\npublic = \"web\"\n");
  std::fs::create_dir_all(dir.join("web/.well-known")).unwrap();
  std::fs::write(dir.join("web/robots.txt"), "User-agent: *\nDisallow:\n").unwrap();
  std::fs::write(dir.join("web/.well-known/security.txt"), "Contact: mailto:a@b.example\n").unwrap();
  std::fs::write(dir.join("web/hand book.pdf"), "pdf").unwrap();
  dir
}

#[tokio::test]
async fn a_public_file_answers_at_the_root_under_its_own_name() {
  let dir = app_with_public();
  let host = host_at(&dir).unwrap();
  assert!(host.report().to_string().contains("static / from web/"), "{}", host.report());
  for (path, body) in [("/robots.txt", "User-agent: *\nDisallow:\n"), ("/.well-known/security.txt", "Contact: mailto:a@b.example\n"), ("/hand%20book.pdf", "pdf")] {
    let response = host.handle(Request::get(path).body(Bytes::new()).unwrap()).await;
    assert_eq!(response.status(), StatusCode::OK, "{path}");
    assert_eq!(&body_of(response).await, body, "{path}");
  }
}

#[tokio::test]
async fn a_path_no_public_file_answers_reaches_the_routes() {
  let dir = app_with_public();
  let host = host_at(&dir).unwrap();
  let response = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::OK);
  assert!(body_of(response).await.contains("<html"), "the root page, not the directory");
  let response = host.handle(Request::get("/static/app.js").body(Bytes::new()).unwrap()).await;
  assert_eq!(&body_of(response).await, "console.log('hello')", "a prefix root still answers its own files");
  for path in ["/.well-known", "/../fsr.common.toml", "/%2e%2e/fsr.common.toml", "/nothing.txt"] {
    let response = host.handle(Request::get(path).body(Bytes::new()).unwrap()).await;
    let status = response.status();
    let body = body_of(response).await;
    assert!(!body.contains("[server]") && !body.contains("Contact:"), "{path} answered {status} with {body}");
  }
}

#[tokio::test]
async fn a_favicon_in_the_public_directory_answers_the_root_icon() {
  let dir = app_with_public();
  std::fs::write(dir.join("web/favicon.ico"), b"ico").unwrap();
  let host = host_at(&dir).unwrap();
  let response = host.handle(Request::get("/favicon.ico").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::OK);
  assert_eq!(&body_of(response).await, "ico");
}

#[tokio::test]
async fn a_public_directory_a_written_root_already_serves_is_not_served_again_at_the_root() {
  let host = host_at(&app_dir()).unwrap();
  assert!(!host.report().to_string().contains("static / from"), "{}", host.report());
  let response = host.handle(Request::get("/app.js").body(Bytes::new()).unwrap()).await;
  assert_ne!(&body_of(response).await, "console.log('hello')");
}

#[test]
fn an_empty_data_cache_table_is_refused_with_how_to_turn_it_on() {
  let dir = app_dir_with("\n[cache]\nttl = \"1m\"\n\n[cache.data]\n");
  let error = snapfire_fsr_host::config::Config::load(&dir.join("fsr.common.toml")).unwrap_err().to_string();
  assert!(error.contains("[cache.data]") && error.contains("enabled = true"), "{error}");
}

#[test]
fn the_data_cache_is_on_with_enabled_true_and_off_with_enabled_false() {
  let on = app_dir_with("\n[cache]\nttl = \"1m\"\n\n[cache.data]\nenabled = true\n");
  let config = snapfire_fsr_host::config::Config::load(&on.join("fsr.common.toml")).unwrap();
  assert!(config.cache.expect("the cache section is read").data_cache().is_some());
  let off = app_dir_with("\n[cache]\nttl = \"1m\"\n\n[cache.data]\nenabled = false\ncapacity = 50\n");
  let config = snapfire_fsr_host::config::Config::load(&off.join("fsr.common.toml")).unwrap();
  assert!(config.cache.expect("the cache section is read").data_cache().is_none());
}

#[test]
fn a_store_the_application_loaded_itself_turns_the_data_cache_on_with_enabled() {
  let dir = app_dir_with("\n[cache]\nttl = \"1m\"\n\n[cache.data]\nenabled = true\n");
  let (store, _mgr) = c5store::create_c5store(vec![dir.join("fsr.common.toml")], None).unwrap();
  let config = snapfire_fsr_host::config::Config::from_store_at(&store, &dir).unwrap();
  assert!(config.cache.expect("the cache section is read").data_cache().is_some());
}

#[tokio::test]
async fn an_action_whose_session_write_is_over_max_bytes_is_refused_and_nothing_is_saved() {
  let dir = app_dir();
  let file = dir.join("fsr.common.toml");
  let toml = std::fs::read_to_string(&file).unwrap().replacen("ttl = \"10m\"", "ttl = \"10m\"\nmax_bytes = 4", 1);
  std::fs::write(&file, toml).unwrap();
  let host = Host::from(file).unwrap().build().unwrap();
  let response = host
    .handle(Request::post("/_sf/action/index.bump").header(header::CONTENT_TYPE, "application/json").body(Bytes::from(r#"{"by": 2}"#)).unwrap())
    .await;
  assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
  assert!(response.headers().get(header::SET_COOKIE).is_none(), "no session was saved, so none is named");
}

/// A server answering `body` to each of `count` requests and keeping each
/// request's line and headers.
fn record(count: usize, body: &'static str) -> (String, Arc<parking_lot::Mutex<Vec<(String, Vec<String>)>>>) {
  use std::io::{BufRead, BufReader, Write};
  let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
  let base = format!("http://{}", listener.local_addr().unwrap());
  let seen = Arc::new(parking_lot::Mutex::new(Vec::new()));
  let keep = seen.clone();
  std::thread::spawn(move || {
    for _ in 0..count {
      let Ok((stream, _)) = listener.accept() else { return };
      let mut reader = BufReader::new(stream);
      let mut line = String::new();
      reader.read_line(&mut line).unwrap();
      let mut headers = Vec::new();
      loop {
        let mut header = String::new();
        reader.read_line(&mut header).unwrap();
        if header.trim().is_empty() {
          break;
        }
        headers.push(header.trim().to_ascii_lowercase());
      }
      let length = headers.iter().find_map(|h| h.strip_prefix("content-length:")).and_then(|n| n.trim().parse::<usize>().ok()).unwrap_or(0);
      let mut request_body = vec![0u8; length];
      let _ = std::io::Read::read_exact(&mut reader, &mut request_body);
      keep.lock().push((line.trim().to_owned(), headers));
      let mut stream = reader.into_inner();
      let _ = stream.write_all(format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).as_bytes());
    }
  });
  (base, seen)
}

fn credential_dir(base: &str, credential: &str, secrets: &str) -> PathBuf {
  let dir = app_dir();
  std::fs::create_dir_all(dir.join("clients")).unwrap();
  write_plan(&dir, WHO_PLAN);
  std::fs::write(dir.join("clients/shop.openapi.json"), SHOP_OPENAPI).unwrap();
  std::fs::write(
    dir.join("fsr.common.toml"),
    format!("[app]\ndir = \".\"\n\n[server]\nlisten = \"127.0.0.1:0\"\ndev = true\n\n[document]\ntitle = \"t\"\n\n[session]\nkey = \"test-key\"\n\n{secrets}\n[clients.shop]\nbase_url = \"{base}\"\ncredential = {credential}\n"),
  )
  .unwrap();
  dir
}

#[test]
fn a_client_credential_goes_out_as_the_header_or_the_query_parameter_it_names() {
  let rt = tokio::runtime::Runtime::new().unwrap();
  let secret = "[secrets.shop]\nvalue = \"app-secret\"\n";
  let (base, seen) = record(1, r#"["a"]"#);
  let host = Host::from(credential_dir(&base, r#"{ secret = "shop", header = "x-api-key" }"#, secret).join("fsr.common.toml")).unwrap().build().unwrap();
  let response = rt.block_on(host.handle(Request::get("/who").body(Bytes::new()).unwrap()));
  assert_eq!(response.status(), StatusCode::OK);
  assert!(seen.lock()[0].1.contains(&"x-api-key: app-secret".to_owned()), "{:?}", seen.lock());

  let (base, seen) = record(1, r#"["a"]"#);
  let host = Host::from(credential_dir(&base, r#"{ secret = "shop", query = "key" }"#, secret).join("fsr.common.toml")).unwrap().build().unwrap();
  rt.block_on(host.handle(Request::get("/who").body(Bytes::new()).unwrap()));
  assert_eq!(seen.lock()[0].0.split(' ').nth(1), Some("/list?key=app-secret"), "{:?}", seen.lock());

  let (base, seen) = record(1, r#"["a"]"#);
  let host = Host::from(credential_dir(&base, r#"{ secret = "shop" }"#, secret).join("fsr.common.toml")).unwrap().build().unwrap();
  rt.block_on(host.handle(Request::get("/who").body(Bytes::new()).unwrap()));
  assert!(seen.lock()[0].1.contains(&"authorization: bearer app-secret".to_owned()), "a bearer token by default: {:?}", seen.lock());
}

#[test]
fn a_graphql_client_posts_its_operation_to_the_endpoint_with_its_credential() {
  let rt = tokio::runtime::Runtime::new().unwrap();
  let (base, seen) = record(1, r#"{"data":{"items":["a","b"]}}"#);
  let dir = credential_dir(&format!("{base}/graphql"), r#"{ secret = "shop", header = "x-api-key" }"#, "[secrets.shop]\nvalue = \"app-secret\"\n");
  std::fs::remove_file(dir.join("clients/shop.openapi.json")).unwrap();
  std::fs::write(dir.join("clients/shop.graphql"), "type Query {\n  items: [String!]!\n}\n\nquery List {\n  items\n}\n").unwrap();
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().build().unwrap();
  assert!(host.report().to_string().contains("graphql"), "{}", host.report());
  let response = rt.block_on(host.handle(Request::get("/who").body(Bytes::new()).unwrap()));
  assert_eq!(response.status(), StatusCode::OK);
  let seen = seen.lock();
  assert_eq!(seen[0].0.split(' ').take(2).collect::<Vec<_>>(), ["POST", "/graphql"], "{seen:?}");
  assert!(seen[0].1.contains(&"x-api-key: app-secret".to_owned()), "{seen:?}");
}

#[test]
fn a_credential_is_refused_at_load_when_it_cannot_be_sent_as_written() {
  use snapfire_fsr_host::config::{Deployment, Loader};
  let load = |credential: &str, secrets: &str, deployment: Deployment| {
    let dir = credential_dir("http://127.0.0.1:1", credential, secrets);
    Loader::at(dir.join("fsr.common.toml")).deployment(deployment).config().map(|_| ()).map_err(|e| e.to_string())
  };
  let declared = "[secrets.shop]\nvalue = \"app-secret\"\n";
  let undeclared = load(r#"{ secret = "nope" }"#, declared, Deployment::default()).unwrap_err();
  assert!(undeclared.contains("clients.shop.credential") && undeclared.contains("[secrets.nope]"), "{undeclared}");
  let both = load(r#"{ secret = "shop", header = "x-key", query = "key" }"#, declared, Deployment::default()).unwrap_err();
  assert!(both.contains("header or a query parameter"), "{both}");
  let plain = {
    let dir = credential_dir("http://127.0.0.1:1", r#"{ secret = "shop" }"#, declared);
    std::fs::write(dir.join("fsr.production.toml"), "[server]\ndev = false\n").unwrap();
    Loader::at(&dir).deployment(Deployment::default().release_env("production".to_owned())).config().map(|_| ()).unwrap_err().to_string()
  };
  assert!(plain.contains("secrets.shop.value") && plain.contains("C5_SECRETS__SHOP__VALUE"), "{plain}");
  assert!(load(r#"{ secret = "shop" }"#, declared, Deployment::default()).is_ok(), "development may write a value in its files");
  let session_bearer = {
    let dir = credential_dir("http://127.0.0.1:1", r#"{ secret = "shop" }"#, declared);
    let text = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap().replace("[clients.shop]\n", "[clients.shop]\nbearer = true\n");
    std::fs::write(dir.join("fsr.common.toml"), text).unwrap();
    Loader::at(&dir).deployment(Deployment::default()).config().map(|_| ()).unwrap_err().to_string()
  };
  assert!(session_bearer.contains("`bearer` already sends"), "{session_bearer}");
  let grpc = {
    let dir = credential_dir("http://127.0.0.1:1", r#"{ secret = "shop", query = "key" }"#, declared);
    std::fs::remove_file(dir.join("clients/shop.openapi.json")).unwrap();
    std::fs::write(dir.join("clients/shop.proto"), "syntax = \"proto3\";\n").unwrap();
    Loader::at(&dir).deployment(Deployment::default()).config().map(|_| ()).unwrap_err().to_string()
  };
  assert!(grpc.contains("no query string"), "{grpc}");
}

#[test]
fn a_secret_a_client_sends_is_a_runtime_value_and_never_prints() {
  use snapfire_fsr_host::config::{Deployment, Loader, RuntimeValue, ValueState};
  let dir = credential_dir("http://127.0.0.1:1", r#"{ secret = "shop" }"#, "[secrets.shop]\ndescription = \"the shop's API key\"\n");
  let production = Loader::at(dir.join("fsr.common.toml")).deployment(Deployment::default().release_env("production".to_owned())).config().unwrap();
  assert!(production.runtime_values().contains(&RuntimeValue::new("secrets.shop.value", ValueState::Missing)), "{:?}", production.runtime_values());
  assert_eq!(snapfire_fsr_host::config::env_name("secrets.shop.value"), "C5_SECRETS__SHOP__VALUE");

  let dir = credential_dir("http://127.0.0.1:1", r#"{ secret = "shop" }"#, "[secrets.shop]\nvalue = \"app-secret\"\n");
  let development = Loader::at(dir.join("fsr.common.toml")).deployment(Deployment::default()).config().unwrap();
  assert!(development.runtime_values().contains(&RuntimeValue::new("secrets.shop.value", ValueState::Set)));
  assert!(!format!("{development:?}").contains("app-secret"), "a secret's value never prints");
  let Err(e) = Host::from(credential_dir("http://127.0.0.1:1", r#"{ secret = "shop" }"#, "[secrets.shop]\n").join("fsr.common.toml")).unwrap().build() else { panic!("booted without the secret") };
  assert!(e.to_string().contains("C5_SECRETS__SHOP__VALUE"), "{e}");
}

#[test]
fn a_record_field_named_by_its_attribute_crosses_under_that_name_both_ways() {
  use snapfire_fsr_runtime::{FromNativeValue, IntoNativeValue};

  #[derive(snapfire_fsr_macros::Record, Debug, PartialEq)]
  pub struct Feature {
    pub feature_id: String,
    #[record(name = "created_at")]
    pub created_at: String,
  }

  let value = Feature { feature_id: "f1".to_owned(), created_at: "2026-10-21".to_owned() }.into_native_value();
  let Value::Map(map) = &value else { panic!("{value:?}") };
  assert_eq!(map.keys().map(|k| k.as_str()).collect::<Vec<_>>(), ["featureId", "created_at"]);
  assert_eq!(Feature::from_native_value(value.clone()).unwrap(), Feature { feature_id: "f1".to_owned(), created_at: "2026-10-21".to_owned() });
}

#[test]
fn a_record_writes_a_none_as_null_unless_the_field_is_optional() {
  use snapfire_fsr_runtime::{FromNativeValue, IntoNativeValue};

  #[derive(snapfire_fsr_macros::Record, Debug, PartialEq)]
  pub struct Product {
    pub category: Option<String>,
    #[record(optional)]
    pub tag: Option<String>,
  }

  let value = Product { category: None, tag: None }.into_native_value();
  let Value::Map(map) = &value else { panic!("{value:?}") };
  assert_eq!(map.iter().map(|(k, v)| (k.as_str(), v.clone())).collect::<Vec<_>>(), [("category", Value::Null)]);
  assert_eq!(Product::from_native_value(value).unwrap(), Product { category: None, tag: None });
  let full = Product { category: Some("hats".to_owned()), tag: Some("new".to_owned()) }.into_native_value();
  assert_eq!(Product::from_native_value(full).unwrap(), Product { category: Some("hats".to_owned()), tag: Some("new".to_owned()) });
}


fn pwa_app(dev: bool, pwa: &str) -> PathBuf {
  let dir = hashed_app(dev);
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), format!("{toml}\n[pwa]\n{pwa}\n")).unwrap();
  std::fs::create_dir_all(dir.join("icons")).unwrap();
  std::fs::write(dir.join("icons/android-chrome-192x192.png"), [0x89, 0x50, 0x4e, 0x47]).unwrap();
  std::fs::write(dir.join("icons/android-chrome-512x512.png"), [0x89, 0x50, 0x4e, 0x47]).unwrap();
  std::fs::write(dir.join("icons/site.webmanifest"), "{}").unwrap();
  dir
}

const PWA: &str = "name = \"Trails\"\nshort_name = \"Trails\"\ntheme_color = \"#2f5d3a\"\nbackground_color = \"#f4f1ea\"\noffline = \"/offline\"\n";

#[tokio::test]
async fn a_pwa_section_serves_a_manifest_and_a_worker_that_precaches_the_build() {
  let host = tuned_host(&pwa_app(false, PWA));
  let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(html.contains(r#"<link rel="manifest" href="/manifest.webmanifest">"#), "{html}");
  assert!(!html.contains("site.webmanifest"), "[pwa] replaces the icons directory's manifest: {html}");
  assert!(html.contains(r#"<meta name="sf:worker" content="/sw.js">"#), "{html}");
  assert!(html.contains(r##"<meta name="theme-color" content="#2f5d3a">"##), "{html}");

  let response = host.handle(Request::get("/manifest.webmanifest").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.headers().get("content-type").unwrap(), "application/manifest+json");
  let manifest: serde_json::Value = serde_json::from_str(&body_of(response).await).unwrap();
  assert_eq!(manifest["name"], "Trails");
  assert_eq!(manifest["start_url"], "/");
  assert_eq!(manifest["display"], "standalone");
  assert_eq!(manifest["theme_color"], "#2f5d3a");
  assert_eq!(manifest["icons"][0], serde_json::json!({ "src": "/static/icons/android-chrome-192x192.png", "sizes": "192x192", "type": "image/png" }));
  assert_eq!(manifest["icons"][1]["sizes"], "512x512");

  let response = host.handle(Request::get("/sw.js").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.headers().get("content-type").unwrap(), "text/javascript; charset=utf-8");
  assert_eq!(response.headers().get("cache-control").unwrap(), "no-cache");
  let worker = body_of(response).await;
  let main = format!("/static/js/app/src/main.min.{}.js", content_hash("import'./shared.min.js';"));
  assert!(worker.contains(&format!("\"{main}\"")), "the build's modules are precached: {worker}");
  assert!(!worker.contains("\"/static/js/app/src/main.min.js\""), "{worker}");
  assert!(worker.contains("\"/offline\""), "{worker}");
  assert!(worker.contains("\"/manifest.webmanifest\""), "a page shown offline still finds its manifest: {worker}");
  let warmed = worker.find("\"/static/js/fsr/index.min.").map(|at| &worker[at + 1..at + 1 + worker[at + 1..].find('"').unwrap()]).unwrap_or_default();
  assert!(is_hashed(warmed, "/static/js/fsr/index.min."), "the client is warmed under the name the page asks for: {worker}");
  assert!(worker.contains("searchParams.delete(\"__payload\")"), "a payload kept keeps its page's document too, so a reload offline finds it: {worker}");
  assert!(worker.contains("self.clients.matchAll({ type: \"window\" })"), "the pages opened before the worker took control are kept on activation: {worker}");
}

#[tokio::test]
async fn a_manifest_without_an_id_carries_the_one_the_browser_computes_and_the_report_says_so() {
  let host = tuned_host(&pwa_app(false, PWA));
  let response = host.handle(Request::get("/manifest.webmanifest").body(Bytes::new()).unwrap()).await;
  let manifest: serde_json::Value = serde_json::from_str(&body_of(response).await).unwrap();
  assert_eq!(manifest["id"], "/", "the start_url, which a browser takes as the id when the manifest names none");
  let pwa = host.report().pwa.clone().expect("a pwa row");
  assert_eq!((pwa.id.as_str(), pwa.id_derived), ("/", true));
  let brief = host.report().brief().to_string();
  assert!(brief.contains("pwa") && brief.contains("from start_url") && brief.contains("[pwa] id = \"/\""), "{brief}");
}

#[tokio::test]
async fn a_manifest_id_set_in_the_section_is_written_as_given_and_not_reported() {
  let host = tuned_host(&pwa_app(false, &format!("{PWA}id = \"/trails\"\n")));
  let response = host.handle(Request::get("/manifest.webmanifest").body(Bytes::new()).unwrap()).await;
  let manifest: serde_json::Value = serde_json::from_str(&body_of(response).await).unwrap();
  assert_eq!(manifest["id"], "/trails");
  let pwa = host.report().pwa.clone().expect("a pwa row");
  assert_eq!((pwa.id.as_str(), pwa.id_derived), ("/trails", false));
  assert!(!host.report().brief().to_string().contains("from start_url"), "{}", host.report().brief());
  assert!(host.report().to_string().contains("/trails"), "{}", host.report());
}

#[tokio::test]
async fn a_pwa_no_browser_would_install_says_so_in_the_brief() {
  let dir = pwa_app(false, PWA);
  std::fs::remove_file(dir.join("icons/android-chrome-192x192.png")).unwrap();
  std::fs::remove_file(dir.join("icons/android-chrome-512x512.png")).unwrap();
  std::fs::write(dir.join("icons/favicon-32x32.png"), [0x89, 0x50, 0x4e, 0x47]).unwrap();
  let host = tuned_host(&dir);
  let problems = host.report().pwa.clone().expect("a pwa row").problems;
  assert!(problems.iter().any(|p| p.contains("144x144")), "{problems:?}");
  assert!(host.report().brief().to_string().contains("144x144"), "{}", host.report().brief());
}

#[tokio::test]
async fn a_development_host_links_the_manifest_and_registers_no_worker() {
  let host = tuned_host(&pwa_app(true, PWA));
  let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(html.contains(r#"<link rel="manifest" href="/manifest.webmanifest">"#), "{html}");
  assert!(!html.contains("sf:worker"), "{html}");
  let response = host.handle(Request::get("/sw.js").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_pwa_section_serves_the_application_s_own_manifest_and_worker() {
  let dir = pwa_app(false, "file = \"pwa/app.webmanifest\"\nworker = \"pwa/worker.js\"\n");
  std::fs::create_dir_all(dir.join("pwa")).unwrap();
  std::fs::write(dir.join("pwa/app.webmanifest"), "{\"name\":\"Own\"}").unwrap();
  std::fs::write(dir.join("pwa/worker.js"), "self.addEventListener('fetch', () => {});").unwrap();
  let host = tuned_host(&dir);
  assert_eq!(served(&host, "/manifest.webmanifest").await, "{\"name\":\"Own\"}");
  assert_eq!(served(&host, "/sw.js").await, "self.addEventListener('fetch', () => {});");
}

#[test]
fn a_pwa_section_naming_a_manifest_file_and_its_fields_or_neither_is_refused() {
  for (pwa, says) in [("file = \"m.json\"\nname = \"Trails\"\n", "either `file` or the manifest's fields"), ("theme_color = \"#000\"\n", "`name`"), ("name = \"Trails\"\ntheme_colour = \"#000\"\n", "`theme_colour`")] {
    let dir = pwa_app(false, pwa);
    let err = Host::from(dir.join("fsr.common.toml")).err().expect("refused").to_string();
    assert!(err.contains("pwa") && err.contains(says), "{err}");
  }
}

#[tokio::test]
async fn a_pwa_section_names_its_play_store_app_and_whether_the_browser_prefers_it() {
  let pwa = format!("{PWA}prefer_related = true\n\n[[pwa.related]]\nplatform = \"play\"\nid = \"com.example.trails\"\n\n[[pwa.related]]\nplatform = \"play\"\nurl = \"https://play.google.com/store/apps/details?id=com.example.trails\"\n");
  let host = tuned_host(&pwa_app(false, &pwa));
  let manifest: serde_json::Value = serde_json::from_str(&served(&host, "/manifest.webmanifest").await).unwrap();
  assert_eq!(
    manifest["related_applications"],
    serde_json::json!([{ "platform": "play", "id": "com.example.trails" }, { "platform": "play", "url": "https://play.google.com/store/apps/details?id=com.example.trails" }])
  );
  assert_eq!(manifest["prefer_related_applications"], true);

  let plain: serde_json::Value = serde_json::from_str(&served(&tuned_host(&pwa_app(false, PWA)), "/manifest.webmanifest").await).unwrap();
  assert!(plain.get("related_applications").is_none() && plain.get("prefer_related_applications").is_none(), "{plain}");
}

#[test]
fn a_related_app_needs_a_platform_and_an_id_or_a_url_and_prefer_related_needs_one() {
  for (pwa, says) in [
    (format!("{PWA}\n[[pwa.related]]\nplatform = \"play\"\n"), "an `id` or a `url`"),
    (format!("{PWA}\n[[pwa.related]]\nplatform = \"\"\nid = \"com.example.trails\"\n"), "`platform`"),
    (format!("{PWA}prefer_related = true\n"), "`related`"),
    ("file = \"m.json\"\n\n[[pwa.related]]\nplatform = \"play\"\nid = \"com.example.trails\"\n".to_owned(), "either `file` or the manifest's fields"),
  ] {
    let dir = pwa_app(false, &pwa);
    let err = Host::from(dir.join("fsr.common.toml")).err().unwrap_or_else(|| panic!("refused: {pwa}")).to_string();
    assert!(err.contains("pwa") && err.contains(says), "{pwa}: {err}");
  }
}

#[tokio::test]
async fn a_routes_own_stylesheets_are_linked_on_its_documents_alone() {
  let dir = minified_app(false, false);
  let facts = std::fs::read_to_string(dir.join("dist/.snapfire-build.json")).unwrap();
  std::fs::write(dir.join("dist/.snapfire-build.json"), facts.replace(r#""src/ui/Late.js"]"#, r#""src/ui/Late.js","src/card.css"]"#)).unwrap();
  std::fs::create_dir_all(dir.join("dist/src/ui")).unwrap();
  std::fs::write(dir.join("dist/src/card.css"), ".card { color: red; }").unwrap();
  std::fs::write(dir.join("dist/src/ui/Card.vue.css"), ".card { color: red; }").unwrap();
  let mut plan = read_plan(&dir);
  plan.sheets = vec![snapfire_fsr_plan::ModuleSheets { module: "routes/index/page.tsx#default".to_owned(), sheets: vec!["src/card.css".to_owned(), "src/ui/Card.vue.css".to_owned(), "src/ui/Plain.vue.css".to_owned()] }];
  write_manifest(&dir, &plan);
  let host = tuned_host(&dir);

  let html = host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(html.contains(r#"data-sf-css="" href="/static/js/app/src/card."#), "{html}");
  assert!(html.contains(r#"data-sf-css="" href="/static/js/app/src/ui/Card.vue."#), "{html}");
  assert!(!html.contains("Plain.vue.css"), "a component with no style block compiles no sheet: {html}");
  let payload = served(&host, "/?__payload").await;
  assert!(payload.contains("/static/js/app/src/card.") && payload.contains("/static/js/app/src/ui/Card.vue."), "{payload}");

  let html = host.render_to_string("/where", RenderMode::Html, SessionCell::default()).await.unwrap();
  assert!(!html.contains("src/card.") && !html.contains("Card.vue."), "{html}");
  let payload = served(&host, "/where?__payload").await;
  assert!(!payload.contains("src/card.") && !payload.contains("Card.vue."), "{payload}");
}

#[tokio::test]
async fn a_body_reads_the_configured_locales_in_their_declared_order() {
  let dir = localised_dir();
  let mut plan = read_plan(&dir);
  for source in plan.sources.iter_mut().filter(|source| source.id == "where") {
    source.body = Some(body("(ret (obj (tags (locales))))"));
  }
  write_manifest(&dir, &plan);
  let host = tuned_host(&dir);
  for path in ["/where", "/fr_FR/where"] {
    let html = host.render_to_string(path, RenderMode::Html, SessionCell::default()).await.unwrap();
    assert!(html.contains(r#"["en_US","fr_FR","de"]"#), "{path}: {html}");
  }
}

#[tokio::test]
async fn a_cookie_only_session_signs_in_with_the_record_sealed_in_the_cookie() {
  let dir = identified_dir(USERS);
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), toml.replace("ttl = \"10m\"", "ttl = \"10m\"\nstore = \"cookie\"")).unwrap();
  let transport = Arc::new(Recording::over(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")]))));
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().services_over(transport.clone()).build().unwrap();

  let response = host.handle(Request::get("/auth/login?return_to=/who").body(Bytes::new()).unwrap()).await;
  let cookie = cookie_of(&response);
  let response = host
    .handle(
      Request::post("/auth/callback")
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Bytes::from("user=alice&password=wonder"))
        .unwrap(),
    )
    .await;
  assert_eq!(response.status(), StatusCode::SEE_OTHER);
  let cookie = cookie_of(&response);
  assert!(cookie.starts_with("sf_session=v1.") && !cookie.contains("alice") && !cookie.contains("dev-token"), "{cookie}");

  let rebuilt = Host::from(dir.join("fsr.common.toml")).unwrap().services_over(transport.clone()).build().unwrap();
  let html = body_of(rebuilt.handle(Request::get("/who").header(header::COOKIE, &cookie).body(Bytes::new()).unwrap()).await).await;
  assert!(html.contains("alice"), "another host with the same key opens the session: {html}");
  assert_eq!(transport.last_metadata("authorization").as_deref(), Some("Bearer dev-token-alice"), "the custody token rode in the cookie");
}

mod sign_in_steps {
  use super::*;
  use snapfire_fsr_runtime::{FailureKind, ServiceError};

  const STEPS_OPENAPI: &str = r##"{
  "openapi": "3.0.3",
  "info": { "title": "Identity", "version": "1.0.0" },
  "paths": {
    "/sign-in/begin": { "post": { "operationId": "beginSignIn",
      "requestBody": { "required": true, "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Start" } } } },
      "responses": { "200": { "description": "a step", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Next" } } } } } } },
    "/sign-in/advance": { "post": { "operationId": "advanceSignIn",
      "requestBody": { "required": true, "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Answer" } } } },
      "responses": { "200": { "description": "a step", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Next" } } } } } } }
  },
  "components": { "schemas": {
    "Start": { "type": "object", "required": ["intent", "return_to"], "properties": { "intent": { "type": "string" }, "return_to": { "type": "string" }, "method": { "type": "string", "nullable": true }, "identity": { "type": "string", "nullable": true } } },
    "Answer": { "type": "object", "required": ["params", "state"], "properties": { "params": { "type": "string" }, "state": { "type": "string" } } },
    "Next": { "type": "object", "required": ["next"], "properties": { "next": { "type": "string" }, "to": { "type": "string" }, "kind": { "type": "string" }, "data": { "type": "string" }, "state": { "type": "string" }, "subject": { "type": "string" }, "claims": { "type": "string" }, "tokens": { "type": "string" } } }
  } }
}"##;

  /// An identity service speaking the step contract: a redirect to its identity provider, then
  /// signed in; an enrolment that presents passkey options.
  #[derive(Default)]
  struct Steps {
    begun: parking_lot::Mutex<Vec<ValueMap>>,
  }

  fn map(pairs: &[(&str, Value)]) -> ValueMap {
    pairs.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect()
  }

  fn blob(pairs: &[(&str, Value)]) -> Value {
    Value::str(snapfire_fsr_payload::value_to_json(&Value::Map(map(pairs))).to_string())
  }

  fn unblob(value: Option<&Value>) -> ValueMap {
    match value {
      Some(Value::Str(text)) => match snapfire_fsr_payload::json_to_value(&serde_json::from_str(text).unwrap()).unwrap() {
        Value::Map(map) => map,
        other => panic!("{other:?}"),
      },
      other => panic!("{other:?}"),
    }
  }

  impl snapfire_fsr_service::Transport for Steps {
    fn call(&self, call: snapfire_fsr_service::Call) -> futures::future::BoxFuture<'static, Result<Value, ServiceError>> {
      let result = match format!("{}.{}", call.service, call.method).as_str() {
        "shop.list" => Ok(Value::seq(vec![Value::str("a")])),
        "identity.beginSignIn" => {
          self.begun.lock().push(call.args.clone());
          if str_arg(&call.args, "intent") == "enrol" {
            Ok(Value::Map(map(&[("next", Value::str("present")), ("kind", Value::str("webauthn.create")), ("data", blob(&[("challenge", Value::str("c1"))])), ("state", blob(&[("enrol", Value::str("cora"))]))])))
          } else {
            Ok(Value::Map(map(&[("next", Value::str("redirect")), ("to", Value::str("https://idp.example/authorize")), ("state", blob(&[("nonce", Value::str("n1"))]))])))
          }
        }
        "identity.advanceSignIn" => {
          let (params, state) = (unblob(call.args.get("params")), unblob(call.args.get("state")));
          let enrolling = state.get("enrol").is_some();
          if (state.get("nonce") == Some(&Value::str("n1")) && params.get("code") == Some(&Value::str("ok"))) || enrolling {
            let tokens = if enrolling { blob(&[("passkey", Value::str("pk1"))]) } else { blob(&[("access_token", Value::str("t-cora"))]) };
            Ok(Value::Map(map(&[("next", Value::str("complete")), ("subject", Value::str("cora")), ("claims", blob(&[])), ("tokens", tokens)])))
          } else {
            Err(ServiceError::new(FailureKind::Unauthorized, "identity", "advanceSignIn", "no"))
          }
        }
        other => Err(ServiceError::new(FailureKind::Internal, call.service.clone(), call.method.clone(), format!("unexpected {other}"))),
      };
      Box::pin(futures::future::ready(result))
    }
  }

  fn host() -> (Host, Arc<Steps>) {
    let dir = remote_dir();
    std::fs::write(dir.join("clients/identity.openapi.json"), STEPS_OPENAPI).unwrap();
    let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
    std::fs::write(dir.join("fsr.common.toml"), toml.replace("store = \"service\"\nclient = \"identity\"\n", "")).unwrap();
    let steps = Arc::new(Steps::default());
    (Host::from(dir.join("fsr.common.toml")).unwrap().services_over(steps.clone()).build().unwrap(), steps)
  }

  async fn json_of(response: http::Response<snapfire_fsr_host::Body>) -> serde_json::Value {
    serde_json::from_str(&body_of(response).await).unwrap()
  }

  #[tokio::test]
  async fn a_service_that_declares_the_steps_drives_a_redirect_sign_in() {
    let (host, steps) = host();
    let response = host.handle(Request::get("/auth/login?return_to=/who&method=corp").body(Bytes::new()).unwrap()).await;
    assert_eq!(location(&response), "https://idp.example/authorize");
    let cookie = cookie_of(&response);
    let begun = steps.begun.lock()[0].clone();
    assert_eq!((str_arg(&begun, "intent"), str_arg(&begun, "return_to"), str_arg(&begun, "method")), ("sign_in".to_owned(), "/who".to_owned(), "corp".to_owned()));

    let refused = host.handle(Request::get("/auth/callback?code=forged").header(header::COOKIE, &cookie).body(Bytes::new()).unwrap()).await;
    assert_eq!(location(&refused), "/login?error=denied&return_to=%2Fwho");

    host.handle(Request::get("/auth/login?return_to=/who").header(header::COOKIE, &cookie).body(Bytes::new()).unwrap()).await;
    let response = host.handle(Request::get("/auth/callback?code=ok").header(header::COOKIE, &cookie).body(Bytes::new()).unwrap()).await;
    assert_eq!(location(&response), "/who");
    let html = body_of(host.handle(Request::get("/who").header(header::COOKIE, &cookie_of(&response)).body(Bytes::new()).unwrap()).await).await;
    assert!(html.contains("cora"), "{html}");
  }

  #[tokio::test]
  async fn a_client_asking_for_json_gets_each_step_as_json() {
    let (host, _) = host();
    let response = host.handle(Request::get("/auth/login?return_to=/who").header(header::ACCEPT, "application/json").body(Bytes::new()).unwrap()).await;
    assert_eq!(response.status(), StatusCode::OK);
    let cookie = cookie_of(&response);
    assert_eq!(json_of(response).await, serde_json::json!({ "next": "redirect", "to": "https://idp.example/authorize" }));
    let response = host.handle(Request::get("/auth/callback?code=ok").header(header::COOKIE, &cookie).header(header::ACCEPT, "application/json").body(Bytes::new()).unwrap()).await;
    assert!(cookie_of(&response) != cookie, "signing in renews the session");
    assert_eq!(json_of(response).await, serde_json::json!({ "next": "complete", "to": "/who" }));
    let refused = host.handle(Request::get("/auth/callback?code=ok").header(header::ACCEPT, "application/json").body(Bytes::new()).unwrap()).await;
    assert_eq!(refused.status(), StatusCode::BAD_REQUEST);
    assert_eq!(json_of(refused).await["error"], "invalid");
  }

  #[tokio::test]
  async fn enrolling_presents_the_services_step_to_a_signed_in_session_with_its_token() {
    let (host, steps) = host();
    let anonymous = host.handle(Request::post("/auth/enrol").body(Bytes::new()).unwrap()).await;
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED, "an anonymous session enrols nothing; it needs no token to be told so");

    let response = host.handle(Request::get("/auth/login?return_to=/who").body(Bytes::new()).unwrap()).await;
    let response = host.handle(Request::get("/auth/callback?code=ok").header(header::COOKIE, &cookie_of(&response)).body(Bytes::new()).unwrap()).await;
    let cookie = cookie_of(&response);
    let token = field(&body_of(host.handle(Request::get("/who").header(header::COOKIE, &cookie).body(Bytes::new()).unwrap()).await).await, "csrf_token").expect("a token once signed in");

    let response = host
      .handle(Request::post("/auth/enrol?return_to=/who").header(header::COOKIE, &cookie).header(header::ACCEPT, "application/json").header("x-sf-csrf", &token).body(Bytes::new()).unwrap())
      .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json_of(response).await, serde_json::json!({ "next": "present", "kind": "webauthn.create", "data": { "challenge": "c1" } }));
    let begun = steps.begun.lock().last().cloned().unwrap();
    assert_eq!(str_arg(&begun, "intent"), "enrol");
    assert_eq!(unblob(begun.get("identity")).get("subject"), Some(&Value::str("cora")), "{begun:?}");

    let response = host.handle(Request::post("/auth/callback").header(header::COOKIE, &cookie).header(header::ACCEPT, "application/json").header(header::CONTENT_TYPE, "application/json").body(Bytes::from("{}")).unwrap()).await;
    assert_eq!(json_of(response).await, serde_json::json!({ "next": "complete", "to": "/who" }));
  }
}

#[test]
fn an_auth_client_that_declares_no_way_to_sign_in_is_refused_at_boot() {
  let dir = remote_dir();
  std::fs::write(dir.join("clients/identity.openapi.json"), IDENTITY_OPENAPI.replace("\"operationId\": \"authenticate\"", "\"operationId\": \"login\"")).unwrap();
  let error = match Host::from(dir.join("fsr.common.toml")).unwrap().build() {
    Ok(_) => panic!("a client nobody can sign in through booted"),
    Err(error) => error.to_string(),
  };
  assert!(error.contains("authenticate") && error.contains("beginSignIn") && error.contains("advanceSignIn"), "{error}");
}

mod token_refresh {
  use super::*;
  use futures_util::future::{ready, BoxFuture};
  use snapfire_fsr_auth::{AuthError, AuthOutcome, IdentityProvider, Next, Start};
  use snapfire_fsr_runtime::Identity;

  /// Signs anyone in with a token that has already expired and trades its refresh token for a new one.
  struct Expiring;

  fn tokens(pairs: &[(&str, Value)]) -> ValueMap {
    pairs.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect()
  }

  impl IdentityProvider for Expiring {
    fn begin(&self, _start: Start) -> BoxFuture<'_, Result<Next, AuthError>> {
      Box::pin(ready(Ok(snapfire_fsr_auth::password_form())))
    }

    fn advance(&self, _params: ValueMap, _state: ValueMap) -> BoxFuture<'_, Result<Next, AuthError>> {
      let custody = tokens(&[("access_token", Value::str("stale")), ("refresh_token", Value::str("r1")), ("expires_at", Value::Int(1))]);
      Box::pin(ready(Ok(Next::Complete(AuthOutcome::new(Identity::new("alice".to_owned(), ValueMap::default()), custody)))))
    }

    fn refresh(&self, held: ValueMap) -> BoxFuture<'_, Result<Option<ValueMap>, AuthError>> {
      let renewed = (held.get("refresh_token") == Some(&Value::str("r1"))).then(|| tokens(&[("access_token", Value::str("fresh")), ("expires_at", Value::Int(4_000_000_000))]));
      Box::pin(ready(Ok(renewed)))
    }
  }

  #[tokio::test]
  async fn a_loaders_call_carries_the_token_the_provider_renewed() {
    let transport = Arc::new(Recording::over(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")]))));
    let host = Host::from(identified_dir(USERS).join("fsr.common.toml")).unwrap().services_over(transport.clone()).identity(Arc::new(Expiring)).build().unwrap();
    let response = host.handle(Request::get("/auth/login?return_to=/who").body(Bytes::new()).unwrap()).await;
    let cookie = cookie_of(&response);
    let response = host
      .handle(Request::post("/auth/callback").header(header::COOKIE, &cookie).header(header::CONTENT_TYPE, "application/x-www-form-urlencoded").body(Bytes::from("user=alice&password=x")).unwrap())
      .await;
    let cookie = cookie_of(&response);
    let html = body_of(host.handle(Request::get("/who").header(header::COOKIE, &cookie).body(Bytes::new()).unwrap()).await).await;
    assert!(html.contains("alice"), "{html}");
    assert_eq!(transport.last_metadata("authorization").as_deref(), Some("Bearer fresh"), "the expired token was renewed before the call");
  }
}

mod auth_methods {
  use super::*;
  use snapfire_fsr_runtime::{FailureKind, ServiceError};

  const CODE_OPENAPI: &str = r##"{
  "openapi": "3.0.3",
  "info": { "title": "Codes", "version": "1.0.0" },
  "paths": {
    "/begin": { "post": { "operationId": "beginSignIn",
      "requestBody": { "required": true, "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Start" } } } },
      "responses": { "200": { "description": "a step", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Next" } } } } } } },
    "/advance": { "post": { "operationId": "advanceSignIn",
      "requestBody": { "required": true, "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Answer" } } } },
      "responses": { "200": { "description": "a step", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Next" } } } } } } }
  },
  "components": { "schemas": {
    "Start": { "type": "object", "required": ["intent", "return_to"], "properties": { "intent": { "type": "string" }, "return_to": { "type": "string" }, "method": { "type": "string", "nullable": true }, "identity": { "type": "string", "nullable": true } } },
    "Answer": { "type": "object", "required": ["params", "state"], "properties": { "params": { "type": "string" }, "state": { "type": "string" } } },
    "Next": { "type": "object", "required": ["next"], "properties": { "next": { "type": "string" }, "kind": { "type": "string" }, "data": { "type": "string" }, "state": { "type": "string" }, "subject": { "type": "string" }, "claims": { "type": "string" }, "tokens": { "type": "string" } } }
  } }
}"##;

  fn json_map(text: Option<&Value>) -> serde_json::Value {
    match text {
      Some(Value::Str(text)) => serde_json::from_str(text).unwrap(),
      _ => serde_json::Value::Null,
    }
  }

  /// A code sent to whoever `beginSignIn` names; `123` completes for them.
  struct Codes;

  impl snapfire_fsr_service::Transport for Codes {
    fn call(&self, call: snapfire_fsr_service::Call) -> futures::future::BoxFuture<'static, Result<Value, ServiceError>> {
      let mut answer = ValueMap::default();
      let result = match format!("{}.{}", call.service, call.method).as_str() {
        "shop.list" => Ok(Value::seq(vec![Value::str("a")])),
        "codes.beginSignIn" => {
          let subject = json_map(call.args.get("identity"))["subject"].as_str().unwrap_or("nobody").to_owned();
          answer.insert("next".to_owned(), Value::str("present"));
          answer.insert("kind".to_owned(), Value::str("notice"));
          answer.insert("data".to_owned(), Value::str(r#"{"sent":"sms"}"#));
          answer.insert("state".to_owned(), Value::str(serde_json::json!({ "subject": subject }).to_string()));
          Ok(Value::Map(answer))
        }
        "codes.advanceSignIn" => {
          let (params, state) = (json_map(call.args.get("params")), json_map(call.args.get("state")));
          if params["code"] == "123" {
            answer.insert("next".to_owned(), Value::str("complete"));
            answer.insert("subject".to_owned(), Value::str(state["subject"].as_str().unwrap_or_default()));
            answer.insert("tokens".to_owned(), Value::str(r#"{"factor":"sms"}"#));
            Ok(Value::Map(answer))
          } else {
            Err(ServiceError::new(FailureKind::Unauthorized, "codes", "advanceSignIn", "wrong code"))
          }
        }
        other => Err(ServiceError::new(FailureKind::Internal, call.service.clone(), call.method.clone(), format!("unexpected {other}"))),
      };
      Box::pin(futures::future::ready(result))
    }
  }

  fn host(auth: &str) -> Result<Host, String> {
    let dir = identified_dir(USERS);
    std::fs::create_dir_all(dir.join("clients")).unwrap();
    std::fs::write(dir.join("clients/codes.openapi.json"), CODE_OPENAPI).unwrap();
    let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
    let toml = toml.replace("[auth]\nprovider = \"file\"\nlogin = \"/login\"\n", auth) + "\n[clients.codes]\nbase_url = \"http://127.0.0.1:1\"\n";
    std::fs::write(dir.join("fsr.common.toml"), toml).unwrap();
    match Host::from(dir.join("fsr.common.toml")).map_err(|e| e.to_string())?.services_over(Arc::new(Codes)).build() {
      Ok(host) => Ok(host),
      Err(e) => Err(e.to_string()),
    }
  }

  const METHODS: &str = "[auth]\nlogin = \"/login\"\n\n[[auth.methods]]\nname = \"password\"\nprovider = \"file\"\n\n[[auth.methods]]\nname = \"code\"\nprovider = \"service\"\nclient = \"codes\"\n";

  async fn json(host: &Host, request: Request<Bytes>) -> (String, serde_json::Value) {
    let response = host.handle(request).await;
    let cookie = response.headers().get_all(header::SET_COOKIE).iter().filter_map(|v| v.to_str().ok()).find(|v| v.starts_with("sf_session=")).map(|v| v.split(';').next().unwrap().to_owned()).unwrap_or_default();
    (cookie, serde_json::from_str(&body_of(response).await).unwrap())
  }

  fn post(cookie: &str, body: &str) -> Request<Bytes> {
    Request::post("/auth/callback").header(header::COOKIE, cookie).header(header::ACCEPT, "application/json").header(header::CONTENT_TYPE, "application/x-www-form-urlencoded").body(Bytes::from(body.to_owned())).unwrap()
  }

  #[tokio::test]
  async fn several_methods_offer_a_choice_in_their_order() {
    let host = host(METHODS).unwrap();
    assert!(host.report().to_string().contains("auth      methods password, code, login page /login"), "{}", host.report());
    let (cookie, step) = json(&host, Request::get("/auth/login?return_to=/who").header(header::ACCEPT, "application/json").body(Bytes::new()).unwrap()).await;
    assert_eq!(step, serde_json::json!({ "next": "present", "kind": "choose", "data": { "methods": ["password", "code"] } }));
    let (_, step) = json(&host, post(&cookie, "method=password")).await;
    assert_eq!(step["kind"], "form");
    let (_, step) = json(&host, post(&cookie, "user=alice&password=wonder")).await;
    assert_eq!(step, serde_json::json!({ "next": "complete", "to": "/who" }));
  }

  #[tokio::test]
  async fn a_second_factor_follows_every_other_method() {
    let host = host(&METHODS.replace("login = \"/login\"\n", "login = \"/login\"\nsecond_factor = \"code\"\n")).unwrap();
    assert!(host.report().to_string().contains("methods password then code"), "{}", host.report());
    let (cookie, step) = json(&host, Request::get("/auth/login?return_to=/who").header(header::ACCEPT, "application/json").body(Bytes::new()).unwrap()).await;
    assert_eq!(step["kind"], "form", "one method before the second factor needs no choice");
    let (_, step) = json(&host, post(&cookie, "user=alice&password=wonder")).await;
    assert_eq!(step, serde_json::json!({ "next": "present", "kind": "notice", "data": { "sent": "sms" } }));
    let (cookie, step) = json(&host, post(&cookie, "code=123")).await;
    assert_eq!(step, serde_json::json!({ "next": "complete", "to": "/who" }));
    let html = body_of(host.handle(Request::get("/who").header(header::COOKIE, &cookie).body(Bytes::new()).unwrap()).await).await;
    assert!(html.contains("alice"), "{html}");
  }

  #[test]
  fn a_section_naming_both_or_neither_or_an_unknown_second_factor_is_refused() {
    let both = host(&METHODS.replace("login = \"/login\"\n", "login = \"/login\"\nprovider = \"file\"\n")).err().unwrap();
    assert!(both.contains("both a `provider` and `[[auth.methods]]`"), "{both}");
    let neither = host("[auth]\nlogin = \"/login\"\n").err().unwrap();
    assert!(neither.contains("no `provider` and no `[[auth.methods]]`"), "{neither}");
    let unknown = host(&METHODS.replace("login = \"/login\"\n", "login = \"/login\"\nsecond_factor = \"totp\"\n")).err().unwrap();
    assert!(unknown.contains("second_factor `totp`"), "{unknown}");
  }
}

mod oidc_method {
  use super::*;

  /// An issuer that answers its discovery document and nothing else.
  async fn discovery_only() -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let doc = serde_json::json!({ "issuer": base, "authorization_endpoint": format!("{base}/authorize"), "token_endpoint": format!("{base}/token"), "jwks_uri": format!("{base}/jwks") }).to_string();
    tokio::spawn(async move {
      while let Ok((mut stream, _)) = listener.accept().await {
        let mut buffer = [0u8; 4096];
        let _ = stream.read(&mut buffer).await;
        let response = format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{doc}", doc.len());
        let _ = stream.write_all(response.as_bytes()).await;
      }
    });
    base
  }

  fn dir_with(auth: &str, extra: &str) -> PathBuf {
    let dir = identified_dir(USERS);
    let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
    std::fs::write(dir.join("fsr.common.toml"), toml.replace("[auth]\nprovider = \"file\"\nlogin = \"/login\"\n", auth) + extra).unwrap();
    dir
  }

  #[tokio::test]
  async fn in_development_an_oidc_method_without_its_secret_is_a_stand_in_over_the_users_table() {
    let dir = dir_with("[auth]\nprovider = \"oidc\"\npreset = \"google\"\nclient_id = \"app\"\nclient_secret = \"google\"\n", "\n[secrets.google]\ndescription = \"the Google client secret\"\n");
    let host = Host::from(dir.join("fsr.common.toml")).unwrap().build().unwrap();
    assert!(host.report().to_string().contains("oidc google, a stand-in until secrets.google has a value"), "{}", host.report());
    assert!(host.report().brief().to_string().contains("oidc google, a stand-in until secrets.google has a value"), "the brief report fsr dev prints names the stand-in: {}", host.report().brief());
    let response = host.handle(Request::get("/auth/login?return_to=/who").header(header::ACCEPT, "application/json").body(Bytes::new()).unwrap()).await;
    let step: serde_json::Value = serde_json::from_str(&body_of(response).await).unwrap();
    assert_eq!(step, serde_json::json!({ "next": "present", "kind": "form", "data": { "fields": ["user"], "users": ["alice", "bob"] } }));
  }

  #[test]
  fn outside_development_an_oidc_method_without_its_secret_is_refused() {
    let dir = dir_with("[auth]\nprovider = \"oidc\"\npreset = \"google\"\nclient_id = \"app\"\nclient_secret = \"google\"\n", "\n[secrets.google]\ndescription = \"the Google client secret\"\n");
    let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
    std::fs::write(dir.join("fsr.common.toml"), toml.replace("[server]\n", "[server]\ndev = false\n")).unwrap();
    let error = match Host::from(dir.join("fsr.common.toml")).unwrap().build() {
      Ok(_) => panic!("booted without the client secret"),
      Err(error) => error.to_string(),
    };
    assert!(error.contains("secrets.google.value") && error.contains("C5_SECRETS__GOOGLE__VALUE"), "{error}");
  }

  #[tokio::test]
  async fn with_its_secret_an_oidc_method_sends_the_browser_to_the_issuer() {
    let issuer = discovery_only().await;
    let dir = dir_with(&format!("[auth]\nprovider = \"oidc\"\nissuer = \"{issuer}\"\nclient_id = \"app\"\nclient_secret = \"idp\"\n"), "\n[secrets.idp]\nvalue = \"shh\"\n");
    let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
    std::fs::write(dir.join("fsr.common.toml"), toml.replace("[document]\n", "[document]\norigin = \"https://shop.example\"\n")).unwrap();
    let host = Host::from(dir.join("fsr.common.toml")).unwrap().build().unwrap();
    let response = host.handle(Request::get("/auth/login?return_to=/who").body(Bytes::new()).unwrap()).await;
    let to = location(&response);
    assert!(to.starts_with(&format!("{issuer}/authorize?")), "{to}");
    assert!(to.contains("redirect_uri=https%3A%2F%2Fshop.example%2Fauth%2Fcallback") && to.contains("code_challenge_method=S256"), "{to}");
  }

  #[test]
  fn an_oidc_method_names_its_issuer_and_client() {
    let refused = |auth: &str| match Host::from(dir_with(auth, "").join("fsr.common.toml")) {
      Ok(_) => panic!("{auth} loaded"),
      Err(e) => e.to_string(),
    };
    assert!(refused("[auth]\nprovider = \"oidc\"\npreset = \"google\"\n").contains("needs `client_id`"));
    assert!(refused("[auth]\nprovider = \"oidc\"\nclient_id = \"app\"\n").contains("needs `issuer` or a `preset`"));
    assert!(refused("[auth]\nprovider = \"oidc\"\npreset = \"yahoo\"\nclient_id = \"app\"\n").contains("preset `yahoo`"));
    assert!(refused("[auth]\nprovider = \"oidc\"\npreset = \"google\"\nclient_id = \"app\"\nclient_secret = \"nowhere\"\n").contains("no [secrets.nowhere]"));
  }
}

mod passkey_method {
  use super::*;

  fn host(auth: &str) -> Host {
    let dir = identified_dir(USERS);
    let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
    let toml = toml.replace("[auth]\nprovider = \"file\"\nlogin = \"/login\"\n", auth).replace("[document]\n", "[document]\norigin = \"https://shop.example\"\n");
    std::fs::write(dir.join("fsr.common.toml"), toml).unwrap();
    Host::from(dir.join("fsr.common.toml")).unwrap().build().unwrap()
  }

  async fn json(host: &Host, request: Request<Bytes>) -> (String, serde_json::Value) {
    let response = host.handle(request).await;
    let cookie = response.headers().get_all(header::SET_COOKIE).iter().filter_map(|v| v.to_str().ok()).find(|v| v.starts_with("sf_session=")).map(|v| v.split(';').next().unwrap().to_owned()).unwrap_or_default();
    (cookie, serde_json::from_str(&body_of(response).await).unwrap())
  }

  #[tokio::test]
  async fn a_passkey_sign_in_presents_a_discoverable_ceremony_for_the_origins_host() {
    let host = host("[auth]\nlogin = \"/login\"\n\n[[auth.methods]]\nname = \"password\"\nprovider = \"file\"\n\n[[auth.methods]]\nname = \"passkey\"\nprovider = \"passkey\"\nstore = \"data/passkeys\"\n");
    let (_, step) = json(&host, Request::get("/auth/login?method=passkey").header(header::ACCEPT, "application/json").body(Bytes::new()).unwrap()).await;
    assert_eq!(step["kind"], "webauthn.get");
    assert_eq!(step["data"]["publicKey"]["rpId"], "shop.example");
    assert_eq!(step["data"]["publicKey"]["allowCredentials"], serde_json::json!([]));
  }

  /// A login page seeds a `choose` when two methods are listed; the plain password form answers it by naming its method beside its fields.
  #[tokio::test]
  async fn a_plain_password_form_signs_in_when_the_page_offers_a_passkey_too() {
    let host = host("[auth]\nlogin = \"/login\"\n\n[[auth.methods]]\nname = \"password\"\nprovider = \"file\"\n\n[[auth.methods]]\nname = \"passkey\"\nprovider = \"passkey\"\nstore = \"data/passkeys\"\n");
    let (cookie, step) = json(&host, Request::get("/auth/login?return_to=/account").header(header::ACCEPT, "application/json").body(Bytes::new()).unwrap()).await;
    assert_eq!(step["kind"], "choose", "{step}");
    let request = Request::post("/auth/callback").header(header::COOKIE, &cookie).header(header::ACCEPT, "application/json").header(header::CONTENT_TYPE, "application/x-www-form-urlencoded").body(Bytes::from("method=password&user=alice&password=wonder")).unwrap();
    let (_, step) = json(&host, request).await;
    assert_eq!(step["next"], "complete", "{step}");
    assert_eq!(step["to"], "/account", "{step}");
  }

  #[tokio::test]
  async fn a_passkey_second_factor_after_a_password_creates_the_first_passkey() {
    let host = host("[auth]\nlogin = \"/login\"\nsecond_factor = \"passkey\"\n\n[[auth.methods]]\nname = \"password\"\nprovider = \"file\"\n\n[[auth.methods]]\nname = \"passkey\"\nprovider = \"passkey\"\nstore = \"data/passkeys\"\nverification = \"required\"\n");
    let (cookie, step) = json(&host, Request::get("/auth/login").header(header::ACCEPT, "application/json").body(Bytes::new()).unwrap()).await;
    assert_eq!(step["kind"], "form");
    let request = Request::post("/auth/callback").header(header::COOKIE, &cookie).header(header::ACCEPT, "application/json").header(header::CONTENT_TYPE, "application/x-www-form-urlencoded").body(Bytes::from("user=alice&password=wonder")).unwrap();
    let (_, step) = json(&host, request).await;
    assert_eq!(step["kind"], "webauthn.create", "{step}");
    let public = &step["data"]["publicKey"];
    assert_eq!(public["rp"]["id"], "shop.example");
    assert_eq!(public["user"]["id"], "YWxpY2U", "alice, base64url");
    assert_eq!(public["authenticatorSelection"]["userVerification"], "required");
  }

  #[test]
  fn passkeys_as_the_only_way_in_are_refused() {
    let refused = |auth: &str| {
      let dir = identified_dir(USERS);
      let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
      std::fs::write(dir.join("fsr.common.toml"), toml.replace("[auth]\nprovider = \"file\"\nlogin = \"/login\"\n", auth)).unwrap();
      Host::from(dir.join("fsr.common.toml")).err().map(|e| e.to_string()).unwrap_or_default()
    };
    let alone = refused("[auth]\nprovider = \"passkey\"\nstore = \"data/passkeys\"\n");
    assert!(alone.contains("a passkey needs another method"), "{alone}");
    let only = refused("[auth]\nlogin = \"/login\"\n\n[[auth.methods]]\nname = \"laptop\"\nprovider = \"passkey\"\nstore = \"data/passkeys\"\n\n[[auth.methods]]\nname = \"phone\"\nprovider = \"passkey\"\nstore = \"data/passkeys\"\n");
    assert!(only.contains("a passkey needs another method"), "{only}");
  }

  /// Passkeys are data the host writes, so the configuration names where they live and it is not the configuration directory, whose every change restarts `fsr dev`.
  #[test]
  fn a_passkey_method_names_a_store_outside_the_configuration() {
    let refused = |store: &str| {
      let dir = identified_dir(USERS);
      let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
      let auth = format!("[auth]\nlogin = \"/login\"\n\n[[auth.methods]]\nname = \"password\"\nprovider = \"file\"\n\n[[auth.methods]]\nname = \"passkey\"\nprovider = \"passkey\"\n{store}");
      std::fs::write(dir.join("fsr.common.toml"), toml.replace("[auth]\nprovider = \"file\"\nlogin = \"/login\"\n", &auth)).unwrap();
      Host::from(dir.join("fsr.common.toml")).err().map(|e| e.to_string()).unwrap_or_default()
    };
    let unnamed = refused("");
    assert!(unnamed.contains("a passkey method needs `store`"), "{unnamed}");
    let configured = refused("store = \"config/passkeys\"\n");
    assert!(configured.contains("is inside the configuration directory"), "{configured}");
  }

  #[test]
  fn a_passkey_method_with_an_unknown_verification_is_refused() {
    let dir = identified_dir(USERS);
    let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
    std::fs::write(dir.join("fsr.common.toml"), toml.replace("[auth]\nprovider = \"file\"\nlogin = \"/login\"\n", "[auth]\nlogin = \"/login\"\n\n[[auth.methods]]\nname = \"password\"\nprovider = \"file\"\n\n[[auth.methods]]\nname = \"passkey\"\nprovider = \"passkey\"\nverification = \"sometimes\"\n")).unwrap();
    let error = Host::from(dir.join("fsr.common.toml")).err().map(|e| e.to_string()).unwrap_or_default();
    assert!(error.contains("verification is `required` or `preferred`"), "{error}");
  }
}

fn session_cookies(response: &http::Response<snapfire_fsr_host::Body>) -> usize {
  response.headers().get_all(header::SET_COOKIE).iter().filter(|v| v.to_str().unwrap().starts_with("sf_session=")).count()
}

#[tokio::test]
async fn a_session_write_after_a_middleware_ran_the_route_is_saved() {
  let dir = server_with("");
  let host = Host::from(dir.join("fsr.common.toml"))
    .unwrap()
    .services_over(Arc::new(MockTransport::new().returns("shop.list", Value::seq(Vec::new()))))
    .middleware(|ctx, _input| async move {
      let session = ctx.session.clone();
      let answered = route_with(ctx, Vec::new()).await?;
      session.insert("after", Value::str("kept"));
      Ok(answered)
    })
    .build()
    .unwrap();
  let response = host.handle(Request::get("/").header(header::HOST, "localhost").body(Bytes::new()).unwrap()).await;
  assert_eq!(session_cookies(&response), 1, "the write reaches a cookie, once");
}

#[tokio::test]
async fn a_session_write_before_a_middleware_runs_the_route_is_saved_once() {
  let dir = server_with("");
  let host = Host::from(dir.join("fsr.common.toml"))
    .unwrap()
    .services_over(Arc::new(MockTransport::new().returns("shop.list", Value::seq(Vec::new()))))
    .middleware(|ctx, _input| async move {
      ctx.session.insert("before", Value::str("kept"));
      route_with(ctx, Vec::new()).await
    })
    .build()
    .unwrap();
  let response = host.handle(Request::get("/").header(header::HOST, "localhost").body(Bytes::new()).unwrap()).await;
  assert_eq!(session_cookies(&response), 1, "the route saved it and the middleware's end has nothing new");
}

/// The headers a middleware saw, as `name=value` lines.
async fn headers_a_middleware_sees(server_lines: &str, sent: &[(&str, &str)]) -> Vec<String> {
  let dir = server_with(server_lines);
  let seen = Arc::new(parking_lot::Mutex::new(Vec::new()));
  let record = seen.clone();
  let host = Host::from(dir.join("fsr.common.toml"))
    .unwrap()
    .services_over(Arc::new(MockTransport::new().returns("shop.list", Value::seq(Vec::new()))))
    .middleware(move |ctx, input| {
      let record = record.clone();
      async move {
        if let Value::Map(request) = &input {
          if let Some(Value::Map(headers)) = request.get("headers") {
            for (name, value) in headers.iter() {
              if let Value::Str(value) = value {
                record.lock().push(format!("{name}={value}"));
              }
            }
          }
        }
        route_with(ctx, Vec::new()).await
      }
    })
    .build()
    .unwrap();
  let mut request = Request::get("/").header(header::HOST, "localhost");
  for (name, value) in sent {
    request = request.header(*name, *value);
  }
  host.handle(request.body(Bytes::new()).unwrap()).await;
  let mut seen = seen.lock().clone();
  seen.sort();
  seen
}

#[tokio::test]
async fn a_middleware_reads_every_header_the_request_came_with() {
  let seen = headers_a_middleware_sees("", &[("Authorization", "Bearer t"), ("x-other", "a"), ("X-Other", "b")]).await;
  assert_eq!(seen, ["authorization=Bearer t", "host=localhost", "x-other=a, b"], "each under its lowercase name with a repeat joined");
}

#[tokio::test]
async fn a_configuration_that_still_lists_request_headers_is_told_the_key_is_gone() {
  let dir = server_with("request_headers = [\"authorization\"]");
  let refused = match Host::from(dir.join("fsr.common.toml")) {
    Err(e) => e.to_string(),
    Ok(builder) => builder.build().err().map(|e| e.to_string()).unwrap_or_default(),
  };
  assert!(refused.contains("`server.request_headers` is gone"), "{refused}");
}

/// Refuses a form field, then answers what the page says when `between` has run on the same session.
async fn failure_after(host: Arc<Host>, between: Option<&str>) -> String {
  let response = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
  let cookie = cookie_of(&response);
  let token = field(&body_of(response).await, "csrf_token").expect("csrf = always mints a token");
  let response = host
    .handle(
      Request::post("/_sf/action/index.bump")
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(header::REFERER, "http://localhost/hello/norm")
        .body(Bytes::from(format!("by=two&_csrf={token}")))
        .unwrap(),
    )
    .await;
  assert_eq!(response.status(), StatusCode::SEE_OTHER);
  if let Some(path) = between {
    host.handle(Request::get(path).header(header::COOKIE, &cookie).body(Bytes::new()).unwrap()).await;
  }
  body_of(host.handle(Request::get("/hello/norm").header(header::COOKIE, &cookie).body(Bytes::new()).unwrap()).await).await
}

#[tokio::test]
async fn a_form_failure_reaches_the_page_through_a_middleware() {
  let host = Host::from(formed_dir().join("fsr.common.toml"))
    .unwrap()
    .services_over(Arc::new(MockTransport::new().returns("shop.list", Value::seq(Vec::new()))))
    .middleware(|ctx, _input| async move { route_with(ctx, Vec::new()).await })
    .build()
    .unwrap();
  let html = failure_after(Arc::new(host), None).await;
  assert!(html.contains("action_failure"), "the middleware's context must not take it: {html}");
}

#[tokio::test]
async fn a_form_failure_waits_for_a_page_past_a_request_that_renders_nothing() {
  let host = Host::from(formed_dir().join("fsr.common.toml"))
    .unwrap()
    .services_over(Arc::new(MockTransport::new().returns("shop.list", Value::seq(Vec::new()))))
    .handler("GET", "/ping", |_ctx, _input| async move { Ok(Value::str("pong")) })
    .build()
    .unwrap();
  let html = failure_after(Arc::new(host), Some("/ping")).await;
  assert!(html.contains("action_failure"), "a handler renders nothing, so it must not take it: {html}");
}

#[tokio::test]
async fn a_form_failure_shows_once() {
  let host = formed();
  let response = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
  let cookie = cookie_of(&response);
  let token = field(&body_of(response).await, "csrf_token").unwrap();
  host
    .handle(
      Request::post("/_sf/action/index.bump")
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(header::REFERER, "http://localhost/hello/norm")
        .body(Bytes::from(format!("by=two&_csrf={token}")))
        .unwrap(),
    )
    .await;
  let page = || host.handle(Request::get("/hello/norm").header(header::COOKIE, &cookie).body(Bytes::new()).unwrap());
  assert!(body_of(page().await).await.contains("action_failure"));
  assert!(!body_of(page().await).await.contains("action_failure"), "a reload does not show it again");
}

#[tokio::test]
async fn a_reported_page_names_its_trace_id_and_gives_no_way_to_read_the_trace() {
  let (host, _traces, _guard) = traced_host(false, "[trace]\nreport = [\"/\"]\n");
  let response = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
  assert!(response.headers().get("x-sf-request").is_none(), "report does not expose");
  let html = body_of(response).await;
  let from = html.find("<meta name=\"sf-trace\" content=\"").expect(&html) + "<meta name=\"sf-trace\" content=\"".len();
  let id = &html[from..from + html[from..].find('"').unwrap()];
  assert!(id.len() >= 16 && id.chars().all(|c| c.is_ascii_hexdigit()), "{id}");
  let response = host.handle(Request::get(format!("/__fsr/trace/{id}")).body(Bytes::new()).unwrap()).await;
  assert_ne!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_page_not_reported_names_no_trace_id() {
  let (host, _traces, _guard) = traced_host(false, "[trace]\nreport = [\"/docs\"]\n");
  let html = body_of(host.handle(Request::get("/").body(Bytes::new()).unwrap()).await).await;
  assert!(!html.contains("sf-trace"), "{html}");
}

#[tokio::test]
async fn a_payload_names_its_route_pattern_and_on_a_reported_path_its_trace() {
  let (host, traces, _guard) = traced_host(false, "[trace]\nreport = [\"/hello/{name}\"]\n");
  let response = host.handle(Request::get("/hello/norm?__payload").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.headers().get("x-sf-route").map(|v| v.to_str().unwrap().to_owned()).as_deref(), Some("/hello/{name}"));
  let trace = response.headers().get("x-sf-trace").expect("a reported path names its trace").to_str().unwrap().to_owned();
  body_of(response).await;
  let finished = traces.recent(1);
  let id: String = finished[0].trace_id.iter().map(|byte| format!("{byte:02x}")).collect();
  assert_eq!(trace, id);
  assert_eq!(finished[0].root().unwrap().fields.get("route").map(ToString::to_string).as_deref(), Some("/hello/{name}"), "the root span records the route");

  let unreported = host.handle(Request::get("/?__payload").body(Bytes::new()).unwrap()).await;
  assert_eq!(unreported.headers().get("x-sf-route").map(|v| v.to_str().unwrap().to_owned()).as_deref(), Some("/"));
  assert!(unreported.headers().get("x-sf-trace").is_none());
  let html = host.handle(Request::get("/hello/norm").body(Bytes::new()).unwrap()).await;
  assert!(html.headers().get("x-sf-route").is_none(), "a page names its route in its meta");
}

#[tokio::test]
async fn a_page_names_the_route_pattern_it_was_served_by() {
  let (host, _traces, _guard) = traced_host(false, "");
  let response = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
  let html = body_of(response).await;
  assert!(html.contains("<meta name=\"sf-route\" content=\"/\">"), "{html}");
}

#[test]
fn the_reference_lists_the_sections_the_host_reads() {
  let fsr = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
  let sections = snapfire_fsr_core::context::listed(snapfire_fsr_host::config::host_sections(), "and");
  let stale = snapfire_fsr_test_internal::stale_lists(&fsr, &[("host/API_REFERENCE.md", "host-sections", sections)]);
  assert!(stale.is_empty(), "these differ from `host_sections`; FSR_WRITE_REFERENCE=1 rewrites them:\n{}", stale.join("\n"));
}

/// DEFECTS 1.356.
#[test]
fn a_referer_names_a_page_of_this_origin_or_nothing() {
  use snapfire_fsr_host::{calling_page, referer_path};
  let asked = |pairs: &[(&str, &str)]| {
    let mut headers = http::HeaderMap::new();
    for (name, value) in pairs {
      headers.insert(http::HeaderName::from_bytes(name.as_bytes()).unwrap(), http::HeaderValue::from_str(value).unwrap());
    }
    headers
  };
  let own = Some("/tool/3?tab=a".to_owned());
  assert_eq!(referer_path(&asked(&[("host", "shop.example"), ("referer", "https://shop.example/tool/3?tab=a")]), None), own);
  assert_eq!(referer_path(&asked(&[("host", "10.0.0.4:8080"), ("referer", "https://shop.example/tool/3?tab=a")]), Some("https://shop.example")), own, "behind a proxy the configured origin is the page's");
  assert_eq!(referer_path(&asked(&[("referer", "/tool/3?tab=a")]), None), own);
  assert_eq!(referer_path(&asked(&[("host", "shop.example"), ("referer", "https://evil.example/tool/3?tab=a")]), None), None, "a page of another origin");
  assert_eq!(referer_path(&asked(&[("host", "shop.example"), ("referer", "https://shop.example//evil.example/x")]), None), None);
  assert_eq!(referer_path(&asked(&[("host", "shop.example")]), None), None);
  assert_eq!(calling_page(&asked(&[("host", "shop.example"), ("x-sf-from", "/fr/tool/3?tab=a"), ("referer", "https://shop.example/other")]), None), Some("/fr/tool/3".to_owned()), "the client's own word first, its query cut off");
  assert_eq!(calling_page(&asked(&[("host", "shop.example"), ("referer", "https://shop.example/tool/3?tab=a#top")]), None), Some("/tool/3".to_owned()));
  assert_eq!(calling_page(&asked(&[("host", "shop.example"), ("x-sf-from", "//evil.example/x"), ("referer", "https://shop.example/tool/3")]), None), None, "a page the client names wrongly is no page");
}

/// DEFECTS 1.347.
#[test]
fn a_section_the_host_reads_is_never_reported_as_the_applications_own() {
  let dir = app_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), format!("{toml}\n[regex]\nstep_factor = 8\n\n[time]\n\n[metrics]\nport = 9100\n")).unwrap();
  let config = snapfire_fsr_host::config::Config::load(dir.join("fsr.common.toml")).unwrap();
  assert_eq!(config.ignored, ["metrics"]);
  let schema = snapfire_fsr_host::config::config_schema();
  for section in ["time", "regex"] {
    assert!(snapfire_fsr_host::config::host_sections().contains(&section), "{section}");
  }
  for section in snapfire_fsr_host::config::host_sections() {
    assert!(schema["properties"].get(*section).is_some(), "the schema has no `{section}`");
  }
}

#[test]
fn time_zones_names_a_source_the_build_holds() {
  let dir = app_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), format!("{toml}\n[time]\nzones = \"weekly\"\n")).unwrap();
  let err = Host::from(dir.join("fsr.common.toml")).err().expect("refused").to_string();
  assert!(err.contains("time: unknown variant `weekly`, expected `compiled` or `system`"), "{err}");
  if !cfg!(feature = "tz_system") {
    std::fs::write(dir.join("fsr.common.toml"), format!("{toml}\n[time]\nzones = \"system\"\n")).unwrap();
    let err = Host::from(dir.join("fsr.common.toml")).err().expect("refused").to_string();
    assert!(err.contains("enable the `tz_system` feature"), "{err}");
  }
  std::fs::write(dir.join("fsr.common.toml"), format!("{toml}\n[time]\nzones = \"compiled\"\n")).unwrap();
  assert!(Host::from(dir.join("fsr.common.toml")).is_ok());
}

/// What the actix binding hands the host for one request, against what the host answers when it is
/// handed the request as sent, which is what the hyper server does.
#[cfg(feature = "actix")]
async fn through_actix_and_as_sent(body: Vec<u8>, encoding: Option<&str>) -> ((u16, String), (u16, String)) {
  use actix_web::{App, test, web};

  let (host, _) = host();
  let mut direct = Request::post("/_sf/action/index.bump").header(header::CONTENT_TYPE, "application/json");
  let mut via = test::TestRequest::post().uri("/_sf/action/index.bump").insert_header(("content-type", "application/json"));
  if let Some(encoding) = encoding {
    direct = direct.header(header::CONTENT_ENCODING, encoding);
    via = via.insert_header(("content-encoding", encoding));
  }
  let answered = host.handle(direct.body(Bytes::from(body.clone())).unwrap()).await;
  let status = answered.status().as_u16();
  let text = String::from_utf8_lossy(&answered.into_body().collect().await.unwrap().to_bytes()).into_owned();

  let app = test::init_service(App::new().app_data(web::Data::new(host.clone())).default_service(web::to(snapfire_fsr_host::actix::handle))).await;
  let response = test::call_service(&app, via.set_payload(body).to_request()).await;
  let via_status = response.status().as_u16();
  let via_text = String::from_utf8_lossy(&test::read_body(response).await).into_owned();
  ((via_status, via_text), (status, text))
}

#[cfg(feature = "actix")]
#[actix_web::test]
async fn under_actix_a_compressed_body_reaches_the_host_as_sent() {
  let gzipped = vec![31, 139, 8, 0, 0, 0, 0, 0, 0, 255, 171, 174, 5, 0, 67, 191, 166, 163, 2, 0, 0, 0];
  let (via, direct) = through_actix_and_as_sent(gzipped, Some("gzip")).await;
  assert_eq!(via, direct, "actix answered {via:?}, the host as sent {direct:?}");
}

#[cfg(feature = "actix")]
#[actix_web::test]
async fn under_actix_the_body_limit_is_server_max_body() {
  let (via, direct) = through_actix_and_as_sent(vec![b' '; 300 * 1024], None).await;
  assert_eq!(via.0, direct.0, "a body under server.max_body: actix answered {via:?}, the host as sent {direct:?}");
  let (via, _) = through_actix_and_as_sent(vec![b' '; (1 << 20) + 1], None).await;
  assert_eq!(via.0, 413, "{via:?}");
  assert!(via.1.contains("server.max_body"), "the host's own refusal: {via:?}");
}

/// Each host feature an application's configuration or files call for, named with what calls for it.
#[test]
fn needs_names_each_feature_with_what_calls_for_it() {
  let dir = app_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  let extra = "\n[time]\nzones = \"compiled\"\n\n[clients.stock]\ndocument = \"clients/stock.proto\"\nbase_url = \"http://127.0.0.1:1\"\n\n[clients.ledger]\ndocument = \"clients/ledger.graphql\"\nbase_url = \"http://127.0.0.1:1\"\n\n[clients.mocked]\ntransport = \"mock\"\n";
  std::fs::write(dir.join("fsr.common.toml"), format!("{toml}{extra}")).unwrap();
  std::fs::create_dir_all(dir.join("routes/about")).unwrap();
  std::fs::write(dir.join("routes/about/page.tera"), "<p>about</p>").unwrap();
  let config = snapfire_fsr_host::config::Config::load(dir.join("fsr.common.toml")).unwrap();
  let needs = snapfire_fsr_host::features::needs(&config, true, false).unwrap();
  let named: Vec<String> = needs.iter().map(|need| need.to_string()).collect();
  for want in ["`tz_compiled` for [time] zones = \"compiled\"", "`grpc` for clients/stock.proto", "`graphql` for clients/ledger.graphql", "`tera` for routes/about/page.tera", "`share_cards` for a card image the plan draws"] {
    assert!(named.iter().any(|need| need == want), "{want} in {named:?}");
  }
  assert!(!named.iter().any(|need| need.contains("mocked")), "a mocked client calls for nothing: {named:?}");
  assert!(needs.iter().filter(|need| need.instead.is_some()).all(|need| ["grpc", "graphql", "http", "tera"].contains(&need.feature)));
}

/// A plan that holds a regular expression needs one of the two engines. Either one answers it.
#[test]
fn a_plan_with_a_regular_expression_needs_an_engine() {
  let config = snapfire_fsr_host::config::Config::load(app_dir().join("fsr.common.toml")).unwrap();
  let needs = snapfire_fsr_host::features::needs(&config, false, true).unwrap();
  let need = needs.iter().find(|need| need.feature == "regex_hybrid").expect("a need for an engine");
  assert_eq!(need.to_string(), "`regex_hybrid` or `regex_regress` for a regular expression the plan runs");
  assert!(need.met_by(|feature| feature == "regex_regress"));
  assert!(!need.met_by(|feature| feature == "tls"));
  assert!(!snapfire_fsr_host::features::needs(&config, false, false).unwrap().iter().any(|need| need.feature == "regex_hybrid"));
}

#[test]
fn regex_sets_the_backtracker_budget_and_refuses_what_it_does_not_take() {
  let dir = app_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), format!("{toml}\n[regex]\nstep_factor = 8\nstep_ceiling = 1000\nstack_bytes = 4096\n")).unwrap();
  assert!(Host::from(dir.join("fsr.common.toml")).is_ok());
  assert_eq!(snapfire_fsr_ir::jsregex::limits(), snapfire_fsr_ir::jsregex::Limits { step_factor: 8, step_ceiling: 1000, stack_bytes: 4096 });
  std::fs::write(dir.join("fsr.common.toml"), format!("{toml}\n[regex]\nsteps = 1\n")).unwrap();
  let err = Host::from(dir.join("fsr.common.toml")).err().expect("refused").to_string();
  assert!(err.contains("regex: unknown field `steps`"), "{err}");
  std::fs::write(dir.join("fsr.common.toml"), format!("{toml}\n[regex]\nstep_factor = 0\n")).unwrap();
  let err = Host::from(dir.join("fsr.common.toml")).err().expect("refused").to_string();
  assert!(err.contains("regex.step_factor is 0"), "{err}");
}

/// A host built without a feature the configuration calls for refuses at boot, naming the feature and what calls for it. A client's transport is not asked of a host handed its services.
#[test]
fn a_host_without_a_feature_the_application_calls_for_refuses_naming_both() {
  let dir = app_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), format!("{toml}\n[clients.stock]\ndocument = \"clients/stock.proto\"\nbase_url = \"http://127.0.0.1:1\"\n")).unwrap();
  let refused = Host::from(dir.join("fsr.common.toml")).unwrap().build().err().map(|e| e.to_string());
  match snapfire_fsr_host::features::built("grpc") {
    true => assert!(refused.as_deref().is_none_or(|e| !e.contains("built without")), "{refused:?}"),
    false => assert!(refused.as_deref().is_some_and(|e| e.contains("`grpc` for clients/stock.proto")), "{refused:?}"),
  }
  let handed = Host::from(dir.join("fsr.common.toml")).unwrap().services(snapfire_fsr_service::registry::Services::builder().build()).build().err().map(|e| e.to_string());
  assert!(handed.as_deref().is_none_or(|e| !e.contains("built without")), "{handed:?}");
}

/// `middleware.ts` as `fsr build` lowers it: a signed-out visit to `/who` goes to sign-in with its path and its query,
/// and every response says the `search` the middleware read.
const RETURN_TO_MIDDLEWARE: &str = r#"(if
    (and (== (. (input) path) "/who") (! (identity)))
    ((ret (response-redirect (concat "/auth/login?return_to=" (encode-uri (+ (. (input) path) (. (input) search)))) 302.0))))
  (let response (next undefined))
  (set response (response-header-set response "set" "x-search" (concat "[" (. (input) search) "]")))
  (ret response)"#;

fn identified_with_return_to() -> Arc<Host> {
  let dir = identified_dir(USERS);
  let mut plan = read_plan(&dir);
  plan.middleware = Some(body(RETURN_TO_MIDDLEWARE));
  write_manifest(&dir, &plan);
  let transport = Arc::new(MockTransport::new().returns("shop.list", Value::seq(vec![Value::str("a")])));
  Arc::new(Host::from(dir.join("fsr.common.toml")).unwrap().services_over(transport).build().unwrap())
}

#[tokio::test]
async fn a_middleware_sends_a_signed_out_visit_to_sign_in_with_its_query_and_sign_in_returns_there() {
  let host = identified_with_return_to();
  let response = host.handle(Request::get("/who?ns=a&name=b").body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::FOUND);
  assert_eq!(location(&response), "/auth/login?return_to=%2Fwho%3Fns%3Da%26name%3Db");

  let response = host.handle(Request::get(location(&response)).body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::SEE_OTHER);
  assert_eq!(location(&response), "/login?return_to=%2Fwho%3Fns%3Da%26name%3Db");
  let cookie = cookie_of(&response);

  let response = host
    .handle(
      Request::post("/auth/callback")
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Bytes::from("user=alice&password=wonder"))
        .unwrap(),
    )
    .await;
  assert_eq!(response.status(), StatusCode::SEE_OTHER);
  assert_eq!(location(&response), "/who?ns=a&name=b", "sign-in ends where the visit asked for, query and all");
  let cookie = cookie_of(&response);

  let response = host.handle(Request::get("/who?ns=a&name=b").header(header::COOKIE, &cookie).body(Bytes::new()).unwrap()).await;
  assert_eq!(response.status(), StatusCode::OK);
  assert_eq!(response.headers().get("x-search").unwrap(), "[?ns=a&name=b]");
}

#[tokio::test]
async fn the_middleware_reads_the_query_as_it_arrived_and_an_empty_search_without_one() {
  let host = identified_with_return_to();
  for (asked, search) in [("/login", "[]"), ("/login?", "[]"), ("/login?q=a%20b&x=%2F", "[?q=a%20b&x=%2F]"), ("/login?flag", "[?flag]")] {
    let response = host.handle(Request::get(asked).body(Bytes::new()).unwrap()).await;
    assert_eq!(response.headers().get("x-search").unwrap(), search, "{asked}");
  }
}

#[tokio::test]
async fn return_to_with_a_query_never_leaves_the_origin() {
  let (host, _) = identified();
  for bad in ["https://evil.example/x?ns=a", "//evil.example?ns=a%26name%3Db", "evil?ns=a"] {
    let response = host.handle(Request::get(format!("/auth/login?return_to={}", bad)).body(Bytes::new()).unwrap()).await;
    assert_eq!(location(&response), "/login?return_to=%2F", "{bad}");
  }
  let kept = host.handle(Request::get("/auth/login?return_to=%2Fwho%3Fns%3Da%26name%3Db").body(Bytes::new()).unwrap()).await;
  assert_eq!(location(&kept), "/login?return_to=%2Fwho%3Fns%3Da%26name%3Db", "a path on this origin keeps its query");
}

mod file_responses {
  use super::*;
  use snapfire_fsr_runtime::HttpResponse;

  /// A host whose `/video` handler answers the 1000-byte file `bytes[i] = i % 251` and whose `/gone` answers a file that is not there.
  fn host_with_file() -> (Host, Vec<u8>) {
    let dir = app_dir();
    let bytes: Vec<u8> = (0..1000u32).map(|i| (i % 251) as u8).collect();
    let path = dir.join("clip.mp4");
    std::fs::write(&path, &bytes).unwrap();
    let served = path.to_string_lossy().into_owned();
    let missing = dir.join("gone.mp4").to_string_lossy().into_owned();
    let host = Host::from(dir.join("fsr.common.toml"))
      .unwrap()
      .services_over(Arc::new(MockTransport::new()))
      .handler("GET", "/video", move |_ctx, _input| {
        let served = served.clone();
        async move {
          let mut response = HttpResponse::file(served, "video/mp4");
          response.headers.push(("cache-control".into(), "no-cache".into()));
          Ok(response.to_value())
        }
      })
      .handler("GET", "/gone", move |_ctx, _input| {
        let missing = missing.clone();
        async move { Ok(HttpResponse::file(missing, "video/mp4").to_value()) }
      })
      .build()
      .unwrap();
    (host, bytes)
  }

  async fn get(host: &Host, path: &str, range: Option<&str>) -> http::Response<snapfire_fsr_host::Body> {
    let mut request = Request::get(path);
    if let Some(range) = range {
      request = request.header(header::RANGE, range);
    }
    host.handle(request.body(Bytes::new()).unwrap()).await
  }

  fn header_of<'a>(response: &'a http::Response<snapfire_fsr_host::Body>, name: &str) -> Option<&'a str> {
    response.headers().get(name).and_then(|value| value.to_str().ok())
  }

  async fn bytes_of(response: http::Response<snapfire_fsr_host::Body>) -> Vec<u8> {
    response.into_body().collect().await.unwrap().to_bytes().to_vec()
  }

  #[tokio::test]
  async fn a_file_response_is_the_whole_file_and_offers_ranges() {
    let (host, bytes) = host_with_file();
    let response = get(&host, "/video", None).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(header_of(&response, "content-type"), Some("video/mp4"));
    assert_eq!(header_of(&response, "content-length"), Some("1000"));
    assert_eq!(header_of(&response, "accept-ranges"), Some("bytes"));
    assert_eq!(header_of(&response, "cache-control"), Some("no-cache"));
    assert!(response.headers().get(snapfire_fsr_runtime::response::FILE_HEADER).is_none(), "the path must not reach the client");
    assert_eq!(bytes_of(response).await, bytes);
  }

  #[tokio::test]
  async fn a_range_request_gets_only_the_bytes_asked_for() {
    let (host, bytes) = host_with_file();
    for (asked, from, to) in [("bytes=10-19", 10, 19), ("bytes=990-", 990, 999), ("bytes=-5", 995, 999), ("bytes=0-1", 0, 1), ("bytes=900-5000", 900, 999)] {
      let response = get(&host, "/video", Some(asked)).await;
      assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT, "{asked}");
      let expected_range = format!("bytes {from}-{to}/1000");
      assert_eq!(header_of(&response, "content-range"), Some(expected_range.as_str()), "{asked}");
      let expected_length = (to - from + 1).to_string();
      assert_eq!(header_of(&response, "content-length"), Some(expected_length.as_str()), "{asked}");
      assert_eq!(bytes_of(response).await, bytes[from..=to].to_vec(), "{asked}");
    }
  }

  #[tokio::test]
  async fn a_range_past_the_end_is_refused_with_the_length() {
    let (host, _) = host_with_file();
    let response = get(&host, "/video", Some("bytes=1000-1100")).await;
    assert_eq!(response.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(header_of(&response, "content-range"), Some("bytes */1000"));
  }

  #[tokio::test]
  async fn a_range_it_cannot_read_gets_the_whole_file() {
    let (host, bytes) = host_with_file();
    for asked in ["bytes=0-1,5-6", "items=0-1", "bytes=x-y"] {
      let response = get(&host, "/video", Some(asked)).await;
      assert_eq!(response.status(), StatusCode::OK, "{asked}");
      assert_eq!(bytes_of(response).await, bytes, "{asked}");
    }
  }

  #[tokio::test]
  async fn a_file_that_is_not_there_is_not_found() {
    let (host, _) = host_with_file();
    let response = get(&host, "/gone", None).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let text = String::from_utf8(bytes_of(response).await).unwrap();
    assert!(!text.contains("gone.mp4"), "the path must not reach the client: {text}");
  }
}

#[test]
fn static_directories_are_given_in_the_order_the_host_asks_them() {
  let dir = app_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  let rows = "\n[[static]]\nroute = \"/\"\ndir = \"site\"\n\n[[static]]\nroute = \"/kept\"\ndir = \"assets\"\n\n[[static]]\nroute = \"/kept/img/\"\ndir = \"pictures\"\n";
  std::fs::write(dir.join("fsr.common.toml"), format!("{toml}{rows}")).unwrap();
  let config = snapfire_fsr_host::config::Config::read(dir.join("fsr.common.toml")).unwrap();
  let routes: Vec<String> = config.static_dirs().into_iter().map(|(route, _)| route).filter(|route| ["", "/kept", "/kept/img"].contains(&route.as_str())).collect();
  assert_eq!(routes, ["/kept/img", "/kept", ""]);
  assert!(config.serves_client(), "no root has the client's route");

  std::fs::write(dir.join("fsr.common.toml"), format!("{toml}\n[[static]]\nroute = \"{}/\"\ndir = \"own\"\n", snapfire_fsr_host::client::ROUTE)).unwrap();
  let config = snapfire_fsr_host::config::Config::read(dir.join("fsr.common.toml")).unwrap();
  assert!(!config.serves_client(), "a root on the client's route, written with a trailing slash, has it");
}

#[test]
fn a_static_root_whose_directory_is_missing_is_named_by_the_report() {
  let dir = app_dir();
  let toml = std::fs::read_to_string(dir.join("fsr.common.toml")).unwrap();
  std::fs::create_dir_all(dir.join("present")).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), format!("{toml}\n[[static]]\nroute = \"/gone\"\ndir = \"nowhere\"\n\n[[static]]\nroute = \"/here\"\ndir = \"present\"\n")).unwrap();
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().build().unwrap();
  let report = host.report();
  let absent: Vec<&str> = report.absent_statics.iter().map(|(route, _)| route.as_str()).collect();
  assert_eq!(absent, ["/gone"]);
  let brief = report.brief().to_string();
  assert!(brief.contains("/gone") && brief.contains("nowhere") && !brief.contains("/here"), "{brief}");
  assert!(host.report().to_string().contains("does not exist"), "{}", host.report());
}
