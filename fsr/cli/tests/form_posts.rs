//! What a form posted to an action carries through the host built from an application: a name posted more than once, a failure sent back with what was typed and a notice for an action that succeeded.

use std::path::PathBuf;

use bytes::Bytes;
use snapfire_fsr_cli::new::{create, NewOptions};
use snapfire_fsr_cli::{build, write, Options};
use snapfire_fsr_host::config::Config;
use snapfire_fsr_host::Host;

static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

const PAGE: &str = r#"export default function Page({ csrf_token }: { csrf_token?: string }) {
  return (
    <form method="post" action="/_sf/action/$root.bulk">
      <input type="hidden" name="_csrf" value={csrf_token ?? ""} />
    </form>
  );
}
"#;

const INPUTS: &str = "export interface BulkInput {\n  ids: number[];\n  name: string;\n}\n";

const ACTIONS: &str = r#"import { action } from "@snapfire/fsr/host";
import type { ActionCtx } from "@snapfire/fsr/host";
import type { BulkInput } from "@schemas/inputs";

export const bulk = action(async ({ input }: ActionCtx<BulkInput>) => {
  return { ids: input.ids, name: input.name };
});

export const loose = action(async ({ input }: ActionCtx) => {
  return input;
});
"#;

fn project(files: &[(&str, &str)]) -> PathBuf {
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-form-posts-{}-{n}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  create(&root, NewOptions::default().fetch(false)).unwrap();
  let app = root.join("app");
  for (path, text) in files {
    let file = app.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
  }
  let config = root.join("config/fsr.common.toml");
  let text = std::fs::read_to_string(&config).unwrap().replacen("[session]\n", "[session]\ncsrf = \"always\"\ncsrf_scheme = \"session\"\n", 1);
  std::fs::write(&config, text).unwrap();
  root
}

fn boot(root: &std::path::Path) -> Host {
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  Host::from_config(Config::load(root).unwrap()).unwrap().build().unwrap_or_else(|e| panic!("boots: {e}"))
}

struct Answer {
  status: u16,
  location: Option<String>,
  set_cookie: Option<String>,
  body: String,
}

fn send(host: &Host, req: http::Request<Bytes>) -> Answer {
  tokio::runtime::Runtime::new().unwrap().block_on(async {
    use http_body_util::BodyExt as _;
    let response = host.handle(req).await;
    let status = response.status().as_u16();
    let location = response.headers().get("location").and_then(|v| v.to_str().ok()).map(str::to_owned);
    let set_cookie = response.headers().get_all("set-cookie").iter().filter_map(|v| v.to_str().ok()).find(|v| v.starts_with("sf_session=")).map(|v| v.split(';').next().unwrap().to_owned());
    let body = String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
    Answer { status, location, set_cookie, body }
  })
}

/// The session cookie and the token a page rendered for it.
fn session(host: &Host, path: &str) -> (String, String) {
  let first = send(host, http::Request::get(path).body(Bytes::new()).unwrap());
  assert_eq!(first.status, 200, "{}", first.body);
  let cookie = first.set_cookie.expect("the page that renders a token starts a session");
  let at = first.body.find("name=\"_csrf\" value=\"").map(|i| i + 20).unwrap_or_else(|| panic!("a token field: {}", first.body));
  let token = first.body[at..at + first.body[at..].find('"').unwrap()].to_owned();
  (cookie, token)
}

/// A form post to `action` from `page`, asking for the action's value when `json`.
fn post(host: &Host, cookie: &str, page: &str, action: &str, body: String, json: bool) -> Answer {
  let mut request = http::Request::post(format!("/_sf/action/{action}")).header("cookie", cookie).header("content-type", "application/x-www-form-urlencoded").header("referer", format!("http://localhost{page}"));
  if json {
    request = request.header("accept", "application/json");
  }
  send(host, request.body(Bytes::from(body)).unwrap())
}

/// REQUESTS 11.127.
#[test]
fn a_name_posted_more_than_once_reaches_a_field_declared_as_a_list_as_every_value() {
  let root = project(&[("routes/page.tsx", PAGE), ("routes/actions.ts", ACTIONS), ("schemas/inputs.ts", INPUTS)]);
  let host = boot(&root);
  let (cookie, token) = session(&host, "/");
  let many = post(&host, &cookie, "/", "$root.bulk", format!("_csrf={token}&ids=3&ids=5&name=first&name=last"), true);
  assert_eq!(many.status, 200, "{}", many.body);
  let value: serde_json::Value = serde_json::from_str(&many.body).unwrap();
  let numbers = |ids: &serde_json::Value| ids.as_array().map(|ids| ids.iter().map(|id| id["v"].as_f64()).collect::<Vec<_>>());
  assert_eq!(numbers(&value["ids"]), Some(vec![Some(3.0), Some(5.0)]), "each value read as the declared number: {}", many.body);
  assert_eq!(value["name"], "last", "a text field posted twice keeps the last value: {}", many.body);
  let one = post(&host, &cookie, "/", "$root.bulk", format!("_csrf={token}&ids=7&name=x"), true);
  let value: serde_json::Value = serde_json::from_str(&one.body).unwrap();
  assert_eq!(numbers(&value["ids"]), Some(vec![Some(7.0)]), "one value is a list of one: {}", one.body);
  let loose = post(&host, &cookie, "/", "$root.loose", format!("_csrf={token}&ids=3&ids=5"), true);
  let value: serde_json::Value = serde_json::from_str(&loose.body).unwrap();
  assert_eq!(value["ids"], "5", "an action that declares no input keeps the last value: {}", loose.body);
  let _ = std::fs::remove_dir_all(&root);
}

const EDITOR: &str = r#"export default function Editor({ csrf_token, action_failure, action_notice }: { csrf_token?: string; action_failure?: { kind: string; message: string; fields?: Record<string, string | string[]> }; action_notice?: string }) {
  const typed = action_failure?.fields?.name;
  return (
    <main>
      {action_failure ? <p className="failure">{action_failure.message}</p> : null}
      {action_notice ? <p className="notice">{action_notice}</p> : null}
      <form method="post" action="/_sf/action/editor.save">
        <input type="hidden" name="_csrf" value={csrf_token ?? ""} />
        <input name="name" defaultValue={typeof typed === "string" ? typed : "stored"} />
      </form>
    </main>
  );
}
"#;

const EDITOR_ACTIONS: &str = r#"import { action, fail, notice, redirect } from "@snapfire/fsr/host";
import type { ActionCtx } from "@snapfire/fsr/host";

export const save = action(async ({ input }: ActionCtx) => {
  if (input.name === "taken") fail("invalid", "that name is taken");
  notice(`Saved ${input.name}`);
  redirect("/editor");
});
"#;

/// REQUESTS 11.128.
#[test]
fn a_failed_form_post_gives_the_page_it_was_sent_back_to_what_was_typed_once() {
  let root = project(&[("routes/editor/page.tsx", EDITOR), ("routes/editor/actions.ts", EDITOR_ACTIONS)]);
  let host = boot(&root);
  let (cookie, token) = session(&host, "/editor");
  let refused = post(&host, &cookie, "/editor", "editor.save", format!("_csrf={token}&name=taken"), false);
  assert_eq!((refused.status, refused.location.as_deref()), (303, Some("/editor")), "{}", refused.body);
  let shown = send(&host, http::Request::get("/editor").header("cookie", &cookie).body(Bytes::new()).unwrap()).body;
  assert!(shown.contains("that name is taken") && shown.contains("value=\"taken\""), "the form comes back as it was typed: {shown}");
  let next = send(&host, http::Request::get("/editor").header("cookie", &cookie).body(Bytes::new()).unwrap()).body;
  assert!(next.contains("value=\"stored\"") && !next.contains("that name is taken"), "what was typed is shown on one render: {next}");
  let _ = std::fs::remove_dir_all(&root);
}

/// REQUESTS 11.129.
#[test]
fn an_action_that_succeeded_leaves_a_notice_for_the_next_render_once() {
  let root = project(&[("routes/editor/page.tsx", EDITOR), ("routes/editor/actions.ts", EDITOR_ACTIONS)]);
  let host = boot(&root);
  let (cookie, token) = session(&host, "/editor");
  let saved = post(&host, &cookie, "/editor", "editor.save", format!("_csrf={token}&name=Ada"), false);
  assert_eq!((saved.status, saved.location.as_deref()), (303, Some("/editor")), "{}", saved.body);
  let shown = send(&host, http::Request::get("/editor").header("cookie", &cookie).body(Bytes::new()).unwrap()).body;
  assert!(shown.contains("<p class=\"notice\">Saved Ada</p>"), "{shown}");
  let next = send(&host, http::Request::get("/editor").header("cookie", &cookie).body(Bytes::new()).unwrap()).body;
  assert!(!next.contains("Saved Ada"), "a notice is shown on one render: {next}");
  let _ = std::fs::remove_dir_all(&root);
}

const UPLOADS: &str = "export interface AvatarInput {\n  file: Upload;\n}\n";

const UPLOAD_ACTIONS: &str = r#"import { action } from "@snapfire/fsr/host";
import type { ActionCtx } from "@snapfire/fsr/host";
import type { AvatarInput } from "@schemas/inputs";

export const keep = action(async ({ input }: ActionCtx<AvatarInput>) => {
  return { filename: input.file.filename, content_type: input.file.content_type, size: input.file.size, length: input.file.bytes.length };
});

export const loose = action(async ({ input }: ActionCtx) => {
  return input;
});
"#;

/// DEFECTS 1.404.
#[test]
fn a_posted_file_reaches_an_action_with_the_fields_the_upload_record_declares() {
  let root = project(&[("routes/page.tsx", &PAGE.replace("$root.bulk", "$root.keep")), ("routes/actions.ts", UPLOAD_ACTIONS), ("schemas/inputs.ts", UPLOADS)]);
  let host = boot(&root);
  let declared = std::fs::read_to_string(root.join("app/generated/uploads.d.ts")).unwrap();
  let (cookie, token) = session(&host, "/");
  let body = format!("--edge\r\nContent-Disposition: form-data; name=\"_csrf\"\r\n\r\n{token}\r\n--edge\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.txt\"\r\nContent-Type: text/plain\r\n\r\nhello\r\n--edge--\r\n");
  let multipart = |action: &str| {
    let request = http::Request::post(format!("/_sf/action/{action}")).header("cookie", &cookie).header("content-type", "multipart/form-data; boundary=edge").header("referer", "http://localhost/").header("accept", "application/json");
    send(&host, request.body(Bytes::from(body.clone())).unwrap())
  };
  let kept = multipart("$root.keep");
  assert_eq!(kept.status, 200, "{}", kept.body);
  let value: serde_json::Value = serde_json::from_str(&kept.body).unwrap();
  assert_eq!((value["filename"].as_str(), value["content_type"].as_str()), (Some("a.txt"), Some("text/plain")), "{}", kept.body);
  let loose = multipart("$root.loose");
  assert_eq!(loose.status, 200, "{}", loose.body);
  let value: serde_json::Value = serde_json::from_str(&loose.body).unwrap();
  let received: Vec<&str> = value["file"].as_object().unwrap_or_else(|| panic!("{}", loose.body)).keys().map(String::as_str).collect();
  let snapfire_fsr_core::record::TypeDef::Record { fields, .. } = snapfire_fsr_core::record::Upload::record() else { panic!("a record") };
  for field in &fields {
    assert!(received.contains(&field.name.as_str()), "the action received no `{}`: {}", field.name, loose.body);
    assert!(declared.contains(&format!("  {}: ", field.name)), "generated/uploads.d.ts declares no `{}`: {declared}", field.name);
  }
  assert_eq!(received.len(), fields.len(), "{}", loose.body);
  let declared_fields = declared.split_once("interface Upload {").map(|(_, body)| body.lines().filter(|line| line.starts_with("  ")).count());
  assert_eq!(declared_fields, Some(fields.len()), "{declared}");
  let _ = std::fs::remove_dir_all(&root);
}


const TODO_SCHEMA: &str = r#"{
  "title": "NewTodo",
  "type": "object",
  "required": ["todo"],
  "properties": {
    "todo": { "type": "string", "minLength": 1, "maxLength": 20 },
    "priority": { "type": "integer", "minimum": 1, "maximum": 3 }
  }
}
"#;

const TODO_ACTIONS: &str = r#"import { action } from "@snapfire/fsr/host";
import type { ActionCtx } from "@snapfire/fsr/host";
import type { NewTodo } from "@generated/schemas";

export const add = action(async ({ input }: ActionCtx<NewTodo>) => {
  return { added: input.todo };
});
"#;

/// REQUESTS 11.139.
#[test]
fn an_input_typed_by_a_json_schema_is_held_against_its_limits() {
  let root = project(&[("routes/page.tsx", &PAGE.replace("$root.bulk", "$root.add")), ("routes/actions.ts", TODO_ACTIONS), ("schemas/todo.schema.json", TODO_SCHEMA)]);
  let host = boot(&root);
  let (cookie, token) = session(&host, "/");
  let added = post(&host, &cookie, "/", "$root.add", format!("_csrf={token}&todo=milk&priority=2"), true);
  assert_eq!(added.status, 200, "{}", added.body);
  assert!(added.body.contains("milk"), "{}", added.body);
  let empty = post(&host, &cookie, "/", "$root.add", format!("_csrf={token}&todo="), true);
  assert_eq!(empty.status, 400, "an empty todo is under `minLength`: {}", empty.body);
  assert!(empty.body.contains("minLength"), "the failure names the limit: {}", empty.body);
  let urgent = post(&host, &cookie, "/", "$root.add", format!("_csrf={token}&todo=milk&priority=9"), true);
  assert_eq!(urgent.status, 400, "a priority over `maximum`: {}", urgent.body);
  let _ = std::fs::remove_dir_all(&root);
}
