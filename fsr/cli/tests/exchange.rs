//! What server code reads of a request and adds to its response through the host built from an application: every header the request came with, a cookie by name and a header on the response.

use std::path::{Path, PathBuf};

use bytes::Bytes;
use snapfire_fsr_cli::new::{create, NewOptions};
use snapfire_fsr_cli::{build, test, write, Options};
use snapfire_fsr_host::config::Config;
use snapfire_fsr_host::Host;

const PAGE: &str = "export default function Page({ seen }: { seen: string }) {\n  return <main><p id=\"seen\">loader {seen}</p></main>;\n}\n";

const LOADER: &str = r#"export async function load({ headers, cookies, response }) {
  response.headers.set("cache-control", "private, max-age=60");
  response.headers.append("x-loaded", "a");
  response.headers.append("x-loaded", "b");
  return { seen: `${headers.get("X-Thing")}|${headers.get("x-missing")}|${headers.has("x-thing")}|${cookies.get("visitor")?.value ?? "none"}|${cookies.get("absent")}` };
}
"#;

const ROUTE: &str = r#"export async function GET({ headers, cookies, response }) {
  cookies.set("seen", "yes");
  cookies.set({ name: "pref", value: "dark", path: "/shop", maxAge: 60, sameSite: "strict", httpOnly: false });
  cookies.delete("old");
  response.headers.set("x-handled", "1");
  return { signature: headers.get("x-signature"), after: cookies.get("seen")?.value ?? null, gone: cookies.get("old"), kept: cookies.get("visitor")?.value ?? null };
}
"#;

const ACTIONS: &str = r#"import { action } from "@snapfire/fsr/host";

export const remember = action(async ({ input, headers, cookies, response }) => {
  cookies.set("visitor", String(input.name));
  response.headers.set("x-remembered", headers.get("x-thing") ?? "none");
  return { had: cookies.get("visitor")?.value };
});
"#;

const MIDDLEWARE: &str = r#"export async function middleware({ request, query, headers, cookies, next }) {
  if (request.path === "/mw") {
    cookies.set("from-mw", "1");
    return new Response(`mw ${request.headers["x-thing"]}|${headers.get("x-thing")}`);
  }
  if (query.mark) cookies.set("marked", query.mark);
  return next();
}
"#;

fn project(tag: &str, files: &[(&str, &str)]) -> PathBuf {
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-exchange-{tag}-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  create(&root, NewOptions::default().fetch(false)).unwrap();
  for (path, text) in files {
    let file = root.join("app").join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
  }
  root
}

fn boot(root: &Path) -> Host {
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  Host::from_config(Config::load(root).unwrap()).unwrap().build().unwrap_or_else(|e| panic!("boots: {e}"))
}

struct Answer {
  status: u16,
  headers: Vec<(String, String)>,
  body: String,
}

impl Answer {
  fn all(&self, name: &str) -> Vec<&str> {
    self.headers.iter().filter(|(n, _)| n == name).map(|(_, v)| v.as_str()).collect()
  }

  fn cookie(&self, name: &str) -> Option<&str> {
    self.all("set-cookie").into_iter().find(|v| v.starts_with(&format!("{name}=")))
  }
}

fn send(host: &Host, request: http::Request<Bytes>) -> Answer {
  tokio::runtime::Runtime::new().unwrap().block_on(async {
    use http_body_util::BodyExt as _;
    let response = host.handle(request).await;
    let status = response.status().as_u16();
    let headers = response.headers().iter().map(|(n, v)| (n.as_str().to_owned(), v.to_str().unwrap_or_default().to_owned())).collect();
    let body = String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
    Answer { status, headers, body }
  })
}

fn app(tag: &str) -> PathBuf {
  project(tag, &[("routes/probe/page.tsx", PAGE), ("routes/probe/page.loader.ts", LOADER), ("routes/api/hook/route.ts", ROUTE), ("routes/actions.ts", ACTIONS), ("middleware.ts", MIDDLEWARE)])
}

/// GAPS 9.100.
#[test]
fn a_loader_an_action_a_handler_and_a_middleware_read_every_header_the_request_came_with() {
  let root = app("headers");
  let host = boot(&root);
  let page = send(&host, http::Request::get("/probe").header("X-Thing", "thing").body(Bytes::new()).unwrap());
  assert_eq!(page.status, 200, "{}", page.body);
  assert!(page.body.contains("loader thing|null|true|none|null"), "{}", &page.body[..page.body.len().min(900)]);
  let handled = send(&host, http::Request::get("/api/hook").header("x-signature", "sig-1").body(Bytes::new()).unwrap());
  assert_eq!(handled.status, 200, "{}", handled.body);
  assert!(handled.body.contains("\"signature\":\"sig-1\""), "{}", handled.body);
  let called = send(&host, http::Request::post("/_sf/action/$root.remember").header("content-type", "application/json").header("x-thing", "from-action").body(Bytes::from(r#"{"name":"ada"}"#)).unwrap());
  assert_eq!(called.status, 200, "{}", called.body);
  assert_eq!(called.all("x-remembered"), ["from-action"], "{:?}", called.headers);
  let passed = send(&host, http::Request::get("/mw").header("x-thing", "seen").body(Bytes::new()).unwrap());
  assert_eq!(passed.body, "mw seen|seen", "a middleware reads a header nothing listed, as `request.headers` and as `headers`");
  std::fs::remove_dir_all(&root).unwrap();
}

/// GAPS 9.100.
#[test]
fn a_cookie_is_read_by_name_and_written_by_an_action_a_handler_and_a_middleware() {
  let root = app("cookies");
  let host = boot(&root);
  let page = send(&host, http::Request::get("/probe").header("cookie", "a=1; visitor=v1; b=2").body(Bytes::new()).unwrap());
  assert!(page.body.contains("|v1|null"), "a loader reads a cookie by name: {}", &page.body[..page.body.len().min(900)]);
  let handled = send(&host, http::Request::get("/api/hook").header("cookie", "old=x; visitor=v1").body(Bytes::new()).unwrap());
  assert_eq!(handled.status, 200, "{}", handled.body);
  assert!(handled.body.contains("\"after\":\"yes\"") && handled.body.contains("\"gone\":null") && handled.body.contains("\"kept\":\"v1\""), "a cookie written is read back and one deleted is gone: {}", handled.body);
  assert_eq!(handled.cookie("seen"), Some("seen=yes; Path=/; HttpOnly; SameSite=Lax"), "{:?}", handled.headers);
  assert_eq!(handled.cookie("pref"), Some("pref=dark; Path=/shop; SameSite=Strict; Max-Age=60"), "{:?}", handled.headers);
  assert_eq!(handled.cookie("old"), Some("old=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0"), "{:?}", handled.headers);
  assert_eq!(handled.all("x-handled"), ["1"], "{:?}", handled.headers);
  let called = send(&host, http::Request::post("/_sf/action/$root.remember").header("content-type", "application/json").body(Bytes::from(r#"{"name":"ada"}"#)).unwrap());
  assert_eq!(called.status, 200, "{}", called.body);
  assert!(called.body.contains("\"had\":\"ada\""), "{}", called.body);
  assert_eq!(called.cookie("visitor"), Some("visitor=ada; Path=/; HttpOnly; SameSite=Lax"), "{:?}", called.headers);
  let answered = send(&host, http::Request::get("/mw").body(Bytes::new()).unwrap());
  assert_eq!(answered.cookie("from-mw"), Some("from-mw=1; Path=/; HttpOnly; SameSite=Lax"), "a middleware that answers: {:?}", answered.headers);
  let marked = send(&host, http::Request::get("/probe?mark=m1").body(Bytes::new()).unwrap());
  assert_eq!(marked.status, 200, "{}", marked.body);
  assert_eq!(marked.cookie("marked"), Some("marked=m1; Path=/; HttpOnly; SameSite=Lax"), "a middleware that goes on to the route: {:?}", marked.headers);
  std::fs::remove_dir_all(&root).unwrap();
}

/// GAPS 9.100.
#[test]
fn a_loader_and_an_action_set_a_header_on_the_response() {
  let root = app("reply");
  let host = boot(&root);
  let page = send(&host, http::Request::get("/probe").body(Bytes::new()).unwrap());
  assert_eq!(page.status, 200, "{}", page.body);
  assert_eq!(page.all("cache-control"), ["private, max-age=60"], "{:?}", page.headers);
  assert_eq!(page.all("x-loaded"), ["a", "b"], "{:?}", page.headers);
  let called = send(&host, http::Request::post("/_sf/action/$root.remember").header("content-type", "application/json").body(Bytes::from(r#"{"name":"ada"}"#)).unwrap());
  assert_eq!(called.all("x-remembered"), ["none"], "{:?}", called.headers);
  std::fs::remove_dir_all(&root).unwrap();
}

const VISITED: &str = "export async function load({ cookies, response }) {\n  const before = cookies.get(\"visited\")?.value ?? \"no\";\n  cookies.set(\"visited\", \"yes\");\n  response.headers.append(\"Set-Cookie\", \"raw=1; Path=/\");\n  return { seen: `${before}|${cookies.get(\"visited\")?.value}` };\n}\n";

/// QUESTIONS 7.47.
#[test]
fn a_loader_sets_a_cookie_as_it_writes_the_session() {
  let root = project("loader-sets", &[("routes/probe/page.tsx", PAGE), ("routes/probe/page.loader.ts", VISITED)]);
  let host = boot(&root);
  let first = send(&host, http::Request::get("/probe").body(Bytes::new()).unwrap());
  assert_eq!(first.status, 200, "{}", first.body);
  assert!(first.body.contains("loader no|yes"), "{}", &first.body[..first.body.len().min(900)]);
  assert_eq!(first.cookie("visited"), Some("visited=yes; Path=/; HttpOnly; SameSite=Lax"), "{:?}", first.headers);
  assert_eq!(first.cookie("raw"), Some("raw=1; Path=/"), "{:?}", first.headers);
  let again = send(&host, http::Request::get("/probe").header("cookie", "visited=yes").body(Bytes::new()).unwrap());
  assert!(again.body.contains("loader yes|yes"), "{}", &again.body[..again.body.len().min(900)]);
  std::fs::remove_dir_all(&root).unwrap();
}

/// GAPS 9.100.
#[test]
fn a_cookie_written_inside_after_is_refused_when_the_application_is_built() {
  let actions = "import { action, after } from \"@snapfire/fsr/host\";\n\nexport const late = action(async ({ cookies }) => {\n  after(() => {\n    cookies.set(\"late\", \"1\");\n  });\n});\n";
  let root = project("refused-after", &[("routes/probe/page.tsx", PAGE), ("routes/actions.ts", actions)]);
  let app = root.join("app");
  let refused = build(&app, &Options::beside(&app)).err().unwrap_or_else(|| panic!("the action builds")).to_string();
  assert!(refused.contains("a header or a cookie written inside `after`"), "{refused}");
  std::fs::remove_dir_all(&root).unwrap();
}

const TESTS: &str = r#"import { load } from "@routes/probe/page.loader";
import { GET } from "@routes/api/hook/route";
import { ctx, expect, test } from "@snapfire/fsr/testing";

test("a body reads the headers and the cookies its context holds", async () => {
  const c = ctx({ headers: { "X-Thing": "thing" }, cookies: { visitor: "v1" } });
  const data = await load(c);
  expect(data.seen).toEqual("thing|null|true|v1|null");
  expect(c.trace.headers).toEqual([["set", "cache-control", "private, max-age=60"], ["append", "x-loaded", "a"], ["append", "x-loaded", "b"]]);
});

test("a body's cookies are what the test reads back", async () => {
  const c = ctx({ headers: { "x-signature": "sig-1" }, cookies: { old: "x" } });
  const answered = await GET(c);
  expect(answered.signature).toEqual("sig-1");
  expect(answered.after).toEqual("yes");
  expect(c.trace.cookies.map((cookie) => cookie.name)).toEqual(["seen", "pref", "old"]);
  expect(c.trace.cookies[1]).toEqual({ name: "pref", value: "dark", path: "/shop", maxAge: 60, sameSite: "strict", httpOnly: false });
  expect(c.trace.cookies[2].value).toEqual(null);
});
"#;

/// GAPS 9.100.
#[test]
fn a_body_test_sets_the_headers_and_the_cookies_and_reads_back_what_the_body_wrote() {
  let root = project("tested", &[("routes/probe/page.tsx", PAGE), ("routes/probe/page.loader.ts", LOADER), ("routes/api/hook/route.ts", ROUTE), ("tests/exchange.test.ts", TESTS)]);
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  let summary = test::run(&app, &Options::beside(&app), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (2, 0), "{summary}");
  std::fs::remove_dir_all(&root).unwrap();
}
