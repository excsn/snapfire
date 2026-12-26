//! `--desktop`: the address the window opens and the one `fsr serve` binds for it.

use snapfire_fsr_cli::desktop;
use snapfire_fsr_cli::serve::ServeOptions;

#[test]
fn a_wildcard_listen_address_opens_on_loopback() {
  assert_eq!(desktop::url("0.0.0.0:8140", false).unwrap(), "http://127.0.0.1:8140/");
  assert_eq!(desktop::url("[::]:8140", false).unwrap(), "http://[::1]:8140/");
}

#[test]
fn a_loopback_address_opens_as_given_and_tls_opens_https() {
  assert_eq!(desktop::url("127.0.0.1:9000", false).unwrap(), "http://127.0.0.1:9000/");
  assert_eq!(desktop::url("[::1]:9000", true).unwrap(), "https://[::1]:9000/");
  assert_eq!(desktop::url("localhost:9000", false).unwrap(), "http://localhost:9000/");
}

#[test]
fn a_listen_address_the_window_cannot_open_is_refused() {
  assert!(desktop::url("127.0.0.1:0", false).is_err());
  assert!(desktop::url("nowhere", false).is_err());
}

#[test]
fn serve_for_a_window_binds_an_ephemeral_loopback_port_unless_given_one() {
  assert_eq!(ServeOptions::default().desktop(true).address("0.0.0.0:8140"), "127.0.0.1:0");
  assert_eq!(ServeOptions::default().desktop(true).listen(Some("127.0.0.1:9000".to_owned())).address("0.0.0.0:8140"), "127.0.0.1:9000");
  assert_eq!(ServeOptions::default().address("0.0.0.0:8140"), "0.0.0.0:8140");
}

#[test]
fn the_window_title_leads_with_the_app_name_then_the_page_title() {
  assert_eq!(desktop::window_title("Uploads", "Tour"), "Uploads - Tour");
  assert_eq!(desktop::window_title("Uploads", "Uploads"), "Uploads");
  assert_eq!(desktop::window_title("Uploads", " "), "Uploads");
}

#[test]
fn the_app_name_is_the_configured_one_else_the_project_directory() {
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let project = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-desktop-{}-{nanos}", std::process::id())).join("storefront");
  std::fs::create_dir_all(project.join("app")).unwrap();
  let toml = "[app]\ndir = \"app\"\n\n[server]\nlisten = \"127.0.0.1:0\"\n\n[session]\nkey = \"k\"\n";
  std::fs::write(project.join("fsr.common.toml"), toml).unwrap();
  assert_eq!(desktop::name(&project.join("app")), "storefront");
  std::fs::write(project.join("fsr.common.toml"), format!("{toml}\n[desktop]\nname = \"Uploads\"\n")).unwrap();
  assert_eq!(desktop::name(&project.join("app")), "Uploads");
}

#[test]
fn every_menu_shortcut_on_every_platform_parses() {
  use desktop::{Command, Platform};
  for platform in [Platform::MacOs, Platform::Windows, Platform::Linux] {
    for &command in Command::ALL {
      if let Some(keys) = desktop::shortcut(command, platform) {
        assert!(keys.parse::<muda::accelerator::Accelerator>().is_ok(), "{platform:?} {command:?}: `{keys}` does not parse");
      }
    }
  }
}

#[test]
fn back_and_forward_walk_the_page_history_reload_reloads_and_quit_closes() {
  use desktop::{Command, Effect};
  assert_eq!(desktop::effect(Command::Back), Effect::Script("history.back()"));
  assert_eq!(desktop::effect(Command::Forward), Effect::Script("history.forward()"));
  assert_eq!(desktop::effect(Command::Reload), Effect::Reload);
  assert_eq!(desktop::effect(Command::Quit), Effect::Close);
}

#[test]
fn macos_leads_with_the_app_menu_and_windows_and_linux_with_file() {
  use desktop::Platform;
  let titles = |platform| desktop::menus(platform, "Uploads", false).iter().map(|menu| menu.title.clone()).collect::<Vec<_>>();
  assert_eq!(titles(Platform::MacOs), ["Uploads", "Edit", "History"]);
  assert_eq!(titles(Platform::Windows), ["File", "Edit", "History"]);
  assert_eq!(titles(Platform::Linux), ["File", "Edit", "History"]);
}

#[test]
fn the_macos_app_menu_opens_with_about_and_the_others_have_none() {
  use desktop::{AppItem, Platform, Standard};
  let first = |platform| desktop::menus(platform, "Uploads", false).remove(0).items;
  assert_eq!(first(Platform::MacOs), [AppItem::Standard(Standard::About), AppItem::Separator, AppItem::Standard(Standard::Quit)]);
  assert_eq!(first(Platform::Windows), [AppItem::Standard(Standard::Quit)]);
  assert_eq!(first(Platform::Linux), [AppItem::Standard(Standard::Quit)]);
}

#[test]
fn the_jar_sends_back_what_the_host_set_until_it_expires_or_is_cleared() {
  let mut jar = desktop::CookieJar::default();
  jar.store("sf_session=abc; Path=/; HttpOnly; SameSite=Lax; Max-Age=3600", 1_000);
  jar.store("sf_locale=fr_FR; Path=/; Max-Age=31536000; SameSite=Lax", 1_000);
  assert_eq!(jar.header(1_000).as_deref(), Some("sf_session=abc; sf_locale=fr_FR"));
  assert_eq!(jar.header(4_601).as_deref(), Some("sf_locale=fr_FR"), "the session's Max-Age ran out");
  jar.store("sf_session=xyz; Path=/; HttpOnly; Max-Age=60", 1_000);
  jar.store("sf_locale=; Path=/; Max-Age=0", 1_000);
  assert_eq!(jar.header(1_000).as_deref(), Some("sf_session=xyz"), "a value replaces its name and Max-Age=0 clears it");
  jar.store("sf_session=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0", 1_000);
  assert_eq!(jar.header(1_000), None);
}

#[test]
fn a_jar_on_disk_keeps_what_has_not_expired_and_no_cookie_without_an_end() {
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let file = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-jar-{}-{nanos}", std::process::id())).join("cookies.json");
  let mut jar = desktop::CookieJar::default();
  jar.store("sf_session=abc; Path=/; HttpOnly; Max-Age=3600", 1_000);
  jar.store("short=1; Max-Age=10", 1_000);
  jar.store("run=1; Path=/", 1_000);
  jar.save(&file).unwrap();
  let read = desktop::CookieJar::load(&file, 1_100);
  assert_eq!(read.header(1_100).as_deref(), Some("sf_session=abc"));
  assert_eq!(desktop::CookieJar::load(&file.with_file_name("absent.json"), 1_100).header(1_100), None);
}

#[test]
fn a_scheme_request_reaches_the_host_as_a_path_on_localhost_carrying_the_jar() {
  let request = http::Request::post("app://localhost/_sf/action/cart.add?x=1").header("content-type", "text/plain").body(b"hello".to_vec()).unwrap();
  let request = desktop::to_host(request, Some("sf_session=abc".to_owned()));
  assert_eq!(request.uri().to_string(), "/_sf/action/cart.add?x=1");
  assert_eq!(request.headers()["host"], "localhost");
  assert_eq!(request.headers()["cookie"], "sf_session=abc");
  assert_eq!(request.headers()["content-type"], "text/plain");
  assert_eq!(&request.body()[..], b"hello");
}

#[test]
fn the_cookie_file_lives_in_each_platforms_data_directory() {
  use desktop::Platform;
  use std::path::{Path, PathBuf};
  let home = Path::new("/home/u");
  assert_eq!(desktop::data_dir(Platform::MacOs, "Uploads", home, None, None), PathBuf::from("/home/u/Library/Application Support/Uploads"));
  assert_eq!(desktop::data_dir(Platform::Windows, "Uploads", home, Some(Path::new("C:/AppData")), None), PathBuf::from("C:/AppData/Uploads"));
  assert_eq!(desktop::data_dir(Platform::Linux, "Uploads", home, None, None), PathBuf::from("/home/u/.local/share/Uploads"));
  assert_eq!(desktop::data_dir(Platform::Linux, "Uploads", home, None, Some(Path::new("/xdg"))), PathBuf::from("/xdg/Uploads"));
}

#[test]
fn a_redirect_answering_a_navigation_reaches_the_window_as_a_page_that_replaces_itself() {
  let redirect = || http::Response::builder().status(303).header("location", "/?q=\"x\"&a=<b>").header("set-cookie", "sf_state=1").body(Vec::new()).unwrap();
  let page = desktop::followable(redirect(), true);
  assert_eq!(page.status(), 200);
  assert_eq!(page.headers()["content-type"], "text/html; charset=utf-8");
  assert!(page.headers().get("location").is_none());
  assert_eq!(page.headers()["set-cookie"], "sf_state=1");
  let body = String::from_utf8(page.into_body()).unwrap();
  assert!(body.contains(r#"<meta http-equiv="refresh" content="0;url=/?q=&quot;x&quot;&amp;a=&lt;b&gt;">"#), "{body}");
  assert!(body.contains(r#"location.replace("/?q=\"x\"&a=\u003cb>")"#), "{body}");

  assert_eq!(desktop::followable(redirect(), false).status(), 303, "a fetch reads the redirect itself");
  let ok = http::Response::builder().status(200).body(b"page".to_vec()).unwrap();
  assert_eq!(desktop::followable(ok, true).into_body(), b"page");
}

#[test]
fn a_stream_is_refused_with_no_content_so_the_page_stops_asking() {
  let stream = http::HeaderMap::from_iter([(http::header::CONTENT_TYPE, http::HeaderValue::from_static("text/event-stream"))]);
  assert!(desktop::streams(&stream));
  let page = http::HeaderMap::from_iter([(http::header::CONTENT_TYPE, http::HeaderValue::from_static("text/html; charset=utf-8"))]);
  assert!(!desktop::streams(&page));
  assert!(!desktop::streams(&http::HeaderMap::new()));
}

#[test]
fn a_bridge_call_reads_its_id_method_and_arguments() {
  use desktop::Method;
  let open = desktop::bridge_call(r#"{"id":3,"method":"openFile","args":{"multiple":true,"filters":[{"name":"Images","extensions":["png","jpg"]}]}}"#).unwrap();
  assert_eq!(open.id, 3);
  assert_eq!(open.method, Method::OpenFile { multiple: true, filters: vec![("Images".to_owned(), vec!["png".to_owned(), "jpg".to_owned()])] });
  let plain = desktop::bridge_call(r#"{"id":4,"method":"openFile","args":{}}"#).unwrap();
  assert_eq!(plain.method, Method::OpenFile { multiple: false, filters: Vec::new() });
  let external = desktop::bridge_call(r#"{"id":5,"method":"openExternal","args":{"url":"https://example.com/a"}}"#).unwrap();
  assert_eq!(external.method, Method::OpenExternal { url: "https://example.com/a".to_owned() });
  let folder = desktop::bridge_call(r#"{"id":7,"method":"openFolder","args":{"title":"Export to","directory":"/tmp","remember":true}}"#).unwrap();
  assert_eq!(folder.method, Method::OpenFolder { title: Some("Export to".to_owned()), directory: Some("/tmp".to_owned()), remember: true });
  let bare_folder = desktop::bridge_call(r#"{"id":8,"method":"openFolder","args":{}}"#).unwrap();
  assert_eq!(bare_folder.method, Method::OpenFolder { title: None, directory: None, remember: false });
  assert_eq!(desktop::bridge_call(r#"{"id":12,"method":"allowedFolders"}"#).unwrap().method, Method::AllowedFolders);
  assert_eq!(desktop::bridge_call(r#"{"id":13,"method":"forgetFolder","args":{"path":"/tmp/x"}}"#).unwrap().method, Method::ForgetFolder { path: "/tmp/x".to_owned() });
  assert!(desktop::bridge_call(r#"{"id":14,"method":"forgetFolder","args":{}}"#).unwrap_err().1.contains("path"));
  let save = desktop::bridge_call(r#"{"id":9,"method":"saveFile","args":{"name":"atlas.zip","directory":"/tmp","filters":[{"name":"Zip","extensions":["zip"]}]}}"#).unwrap();
  assert_eq!(save.method, Method::SaveFile { name: Some("atlas.zip".to_owned()), directory: Some("/tmp".to_owned()), filters: vec![("Zip".to_owned(), vec!["zip".to_owned()])] });
  let show = desktop::bridge_call(r#"{"id":10,"method":"showInFolder","args":{"path":"/tmp/atlas.png"}}"#).unwrap();
  assert_eq!(show.method, Method::ShowInFolder { path: "/tmp/atlas.png".to_owned() });
  let pathless = desktop::bridge_call(r#"{"id":11,"method":"showInFolder","args":{}}"#).unwrap_err();
  assert_eq!(pathless.0, Some(11));
  assert!(pathless.1.contains("path"), "{}", pathless.1);
  let unknown = desktop::bridge_call(r#"{"id":6,"method":"shell","args":{}}"#).unwrap_err();
  assert_eq!(unknown.0, Some(6), "an unknown method still answers its caller");
  assert!(unknown.1.contains("shell"), "{}", unknown.1);
  assert_eq!(desktop::bridge_call("not json").unwrap_err().0, None);
}

#[test]
fn only_web_and_mail_links_open_outside_the_window() {
  for allowed in ["https://example.com", "http://localhost:3000/x", "mailto:a@example.com"] {
    assert!(desktop::external_allowed(allowed), "{allowed}");
  }
  for refused in ["file:///etc/passwd", "javascript:alert(1)", "smb://host/share", "vscode://x", "/relative", ""] {
    assert!(!desktop::external_allowed(refused), "{refused}");
  }
}

#[test]
fn a_result_reaches_the_page_through_the_bridge_it_installed() {
  assert!(desktop::BRIDGE_SCRIPT.contains("window.__sfDesktop") && desktop::BRIDGE_SCRIPT.contains("window.ipc.postMessage"));
  assert_eq!(desktop::settle_script(3, &Ok(serde_json::json!(["/a b.png"]))), r#"window.__sfDesktop.settle(3,true,["/a b.png"])"#);
  assert_eq!(desktop::settle_script(4, &Ok(serde_json::Value::Null)), "window.__sfDesktop.settle(4,true,null)");
  assert_eq!(desktop::settle_script(5, &Err("no \"x\" </script>".to_owned())), r#"window.__sfDesktop.settle(5,false,"no \"x\" \u003c/script>")"#);
}

#[test]
fn show_in_folder_opens_a_folder_itself_and_a_file_by_its_folder() {
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-show-{}", std::process::id()));
  std::fs::create_dir_all(&dir).unwrap();
  let file = dir.join("atlas.png");
  std::fs::write(&file, b"png").unwrap();
  assert_eq!(desktop::folder_to_show(&dir), Some(dir.clone()));
  assert_eq!(desktop::folder_to_show(&file), Some(dir.clone()));
  assert_eq!(desktop::folder_to_show(&dir.join("missing.png")), None);
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_bridge_call_reads_remember_remembered_files_and_request_access() {
  use desktop::Method;
  let remember = desktop::bridge_call(r#"{"id":1,"method":"remember","args":{"paths":["/art/hero.ftpp"]}}"#).unwrap();
  assert_eq!(remember.method, Method::Remember { paths: vec!["/art/hero.ftpp".to_owned()], create: false });
  let created = desktop::bridge_call(r#"{"id":2,"method":"remember","args":{"paths":["/art/new.ftpp"],"create":true}}"#).unwrap();
  assert_eq!(created.method, Method::Remember { paths: vec!["/art/new.ftpp".to_owned()], create: true });
  assert!(desktop::bridge_call(r#"{"id":3,"method":"remember","args":{}}"#).unwrap_err().1.contains("paths"));
  assert_eq!(desktop::bridge_call(r#"{"id":4,"method":"rememberedFiles"}"#).unwrap().method, Method::RememberedFiles);
  let access = desktop::bridge_call(r#"{"id":5,"method":"requestAccess","args":{"paths":["/art/a.png","/art/b.png"],"reason":"The project's sprites"}}"#).unwrap();
  assert_eq!(access.method, Method::RequestAccess { paths: vec!["/art/a.png".to_owned(), "/art/b.png".to_owned()], reason: Some("The project's sprites".to_owned()) });
  assert!(desktop::bridge_call(r#"{"id":6,"method":"requestAccess","args":{"reason":"x"}}"#).unwrap_err().1.contains("paths"));
}

#[test]
fn a_bridge_call_reads_is_sandboxed_copy_text_and_show_commands() {
  use desktop::{CommandsPanel, Copyable, Method};
  assert_eq!(desktop::bridge_call(r#"{"id":1,"method":"isSandboxed"}"#).unwrap().method, Method::IsSandboxed);
  assert_eq!(desktop::bridge_call(r#"{"id":2,"method":"copyText","args":{"text":"fsr --version"}}"#).unwrap().method, Method::CopyText { text: "fsr --version".to_owned() });
  assert!(desktop::bridge_call(r#"{"id":3,"method":"copyText","args":{}}"#).unwrap_err().1.contains("text"));
  let shown = desktop::bridge_call(r#"{"id":4,"method":"showCommands","args":{"title":"Install the CLI","text":"Run it in a terminal.","commands":[{"label":"Copy Command","text":"ln -s a b"}]}}"#).unwrap();
  assert_eq!(
    shown.method,
    Method::ShowCommands(CommandsPanel { title: "Install the CLI".to_owned(), text: "Run it in a terminal.".to_owned(), commands: vec![Copyable { label: "Copy Command".to_owned(), text: "ln -s a b".to_owned() }] })
  );
  assert!(desktop::bridge_call(r#"{"id":5,"method":"showCommands","args":{"title":"x","commands":[]}}"#).unwrap_err().1.contains("commands"), "a panel copies at least one command");
  assert!(desktop::bridge_call(r#"{"id":6,"method":"showCommands","args":{"commands":[{"label":"a","text":"b"}]}}"#).unwrap_err().1.contains("title"));
}

/// REQUESTS 11.151.
#[test]
fn a_bridge_call_reads_share_with_the_paths_to_hand_the_share_sheet() {
  let share = desktop::bridge_call(r#"{"id":1,"method":"share","args":{"paths":["/art/hero.png","/art/notes.md"]}}"#).unwrap();
  assert_eq!(share.method, desktop::Method::Share { paths: vec!["/art/hero.png".to_owned(), "/art/notes.md".to_owned()] });
  for refused in [r#"{"id":2,"method":"share","args":{}}"#, r#"{"id":3,"method":"share","args":{"paths":[]}}"#, r#"{"id":4,"method":"share","args":{"paths":[7]}}"#] {
    let (id, why) = desktop::bridge_call(refused).unwrap_err();
    assert!(id.is_some() && why.contains("desktop.share needs paths"), "{refused}: {why}");
  }
}

/// REQUESTS 11.151.
#[test]
fn the_share_sheet_takes_files_and_folders_that_exist_and_refuses_the_rest() {
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-share-{}", std::process::id()));
  std::fs::create_dir_all(&dir).unwrap();
  let file = dir.join("hero.png");
  std::fs::write(&file, b"png").unwrap();
  let named = |path: &std::path::Path| path.display().to_string();
  assert_eq!(desktop::shareable(&[named(&file), named(&dir)]), Ok(vec![file.clone(), dir.clone()]));
  let missing = dir.join("missing.png");
  assert_eq!(desktop::shareable(&[named(&file), named(&missing)]), Err(format!("desktop.share: `{}` does not exist", missing.display())));
  assert_eq!(desktop::shareable(&[]), Err("desktop.share needs paths, a list of strings".to_owned()));
  std::fs::remove_dir_all(&dir).unwrap();
}

fn project(desktop: &str) -> std::path::PathBuf {
  static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-desktop-dev-{}-{n}", std::process::id()));
  std::fs::create_dir_all(dir.join("app")).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), format!("[app]\ndir = \"app\"\n[server]\nlisten = \"0.0.0.0:8177\"\n[session]\nkey = \"k\"\n[document]\ntitle = \"t\"\n{desktop}")).unwrap();
  dir
}

#[test]
fn fsr_dev_serves_its_window_over_the_scheme_when_the_configuration_says_scheme() {
  let loopback = project("[desktop]\nname = \"Shop\"\n");
  assert!(desktop::attended(&loopback.join("app"), false).unwrap().is_none(), "a window on loopback is opened on the server's address as before");
  assert!(desktop::attended(&project("").join("app"), false).unwrap().is_none());

  let scheme = project("[desktop]\nname = \"Shop\"\nserve = \"scheme\"\n");
  let (told, _handler) = desktop::attended(&scheme.join("app"), true).unwrap().expect("a scheme window is served by the server the dev loop starts");
  assert!(told.token.len() >= 32 && told.log, "{told:?}");
  assert_eq!(told.cookies, Some(scheme.join("app/.fsr/window-cookies.json")), "the window's cookies are kept beside the app so they outlive each server");
  let (again, _handler) = desktop::attended(&scheme.join("app"), false).unwrap().unwrap();
  assert_ne!(again.token, told.token, "each run has a token of its own");

  let disk = project("[desktop]\nname = \"Shop\"\nserve = \"scheme\"\ncookies = \"disk\"\n");
  let (told, _handler) = desktop::attended(&disk.join("app"), false).unwrap().unwrap();
  assert_eq!(told.cookies, desktop::cookie_file("Shop"), "kept where the packaged application keeps them");
  assert_eq!(desktop::address("0.0.0.0:8177").unwrap(), "127.0.0.1:8177");
}
