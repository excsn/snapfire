//! `fsr package`: the Info.plist an app's `[desktop]` section renders, the
//! binary a crate build names and the `.app` laid out from them.

use std::path::{Path, PathBuf};
use std::process::Command;

use snapfire_fsr_cli::package::{self, AppSpec};
use snapfire_fsr_host::config::Config;

static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn scratch(name: &str) -> PathBuf {
  let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-package-{name}-{}-{next}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  std::fs::create_dir_all(&dir).unwrap();
  dir
}

fn project(desktop: &str) -> PathBuf {
  let root = scratch("project").join("notes");
  std::fs::create_dir_all(root.join("config")).unwrap();
  std::fs::create_dir_all(root.join("app")).unwrap();
  std::fs::write(root.join("config/fsr.common.toml"), format!("[app]\ndir = \"app\"\n\n[server]\nlisten = \"127.0.0.1:0\"\n{desktop}")).unwrap();
  root
}

/// The plist as JSON, read back by the system's own `plutil`.
fn read_plist(text: &str) -> serde_json::Value {
  let file = scratch("plist").join("Info.plist");
  std::fs::write(&file, text).unwrap();
  let lint = Command::new("plutil").arg("-lint").arg(&file).output().unwrap();
  assert!(lint.status.success(), "{}", String::from_utf8_lossy(&lint.stdout));
  let json = Command::new("plutil").args(["-convert", "json", "-o", "-"]).arg(&file).output().unwrap();
  serde_json::from_slice(&json.stdout).unwrap()
}

const NOTES: &str = "\n[desktop]\nname = \"Notes & <Co>\"\nidentifier = \"com.example.notes\"\nminimum_macos = \"13.0\"\n\n[[desktop.documents]]\nname = \"Note\"\nextensions = [\"md\", \"txt\"]\n\n[[desktop.documents]]\nname = \"Image\"\nextensions = [\"png\"]\nrole = \"editor\"\n";

#[test]
fn the_info_plist_carries_the_sections_identity_documents_and_a_version_to_fill_in() {
  let config = Config::load(project(NOTES)).unwrap();
  let spec = package::spec_of(&config, "notes-app", "notes", true).unwrap();
  let template = package::info_plist(&spec);
  assert!(template.contains(package::VERSION_MARK), "{template}");
  let plist = read_plist(&template.replace(package::VERSION_MARK, "1.4.0"));
  assert_eq!(plist["CFBundleName"], "Notes & <Co>");
  assert_eq!(plist["CFBundleDisplayName"], "Notes & <Co>");
  assert_eq!(plist["CFBundleIdentifier"], "com.example.notes");
  assert_eq!(plist["CFBundleExecutable"], "notes-app");
  assert_eq!(plist["CFBundlePackageType"], "APPL");
  assert_eq!(plist["CFBundleShortVersionString"], "1.4.0");
  assert_eq!(plist["CFBundleVersion"], "1.4.0");
  assert_eq!(plist["LSMinimumSystemVersion"], "13.0");
  assert_eq!(plist["CFBundleIconFile"], "AppIcon");
  assert_eq!(plist["NSHighResolutionCapable"], true);
  let documents = plist["CFBundleDocumentTypes"].as_array().unwrap();
  assert_eq!(documents.len(), 2);
  assert_eq!(documents[0]["CFBundleTypeName"], "Note");
  assert_eq!(documents[0]["CFBundleTypeExtensions"], serde_json::json!(["md", "txt"]));
  assert_eq!(documents[0]["CFBundleTypeRole"], "Viewer");
  assert_eq!(documents[0]["LSHandlerRank"], "Alternate");
  assert_eq!(documents[1]["CFBundleTypeRole"], "Editor");
}

#[test]
fn a_section_without_documents_or_an_icon_writes_neither_and_a_name_falls_back() {
  let config = Config::load(project("\n[desktop]\nidentifier = \"com.example.notes\"\n")).unwrap();
  let spec: AppSpec = package::spec_of(&config, "notes", "notes", false).unwrap();
  assert_eq!(spec.name, "notes");
  assert_eq!(spec.minimum_macos, package::MINIMUM_MACOS);
  let plist = read_plist(&package::info_plist(&spec).replace(package::VERSION_MARK, "0.1.0"));
  assert!(plist.get("CFBundleDocumentTypes").is_none(), "{plist}");
  assert!(plist.get("CFBundleIconFile").is_none(), "{plist}");
  assert_eq!(plist["LSMinimumSystemVersion"], package::MINIMUM_MACOS);
}

#[test]
fn an_app_needs_a_bundle_identifier() {
  let config = Config::load(project("\n[desktop]\nname = \"Notes\"\n")).unwrap();
  let err = package::spec_of(&config, "notes", "notes", false).unwrap_err().to_string();
  assert!(err.contains("[desktop] identifier"), "{err}");
}

#[test]
fn credits_are_read_from_the_section_and_kept_beside_the_app_as_credits_html_or_rtf() {
  let root = project("\n[desktop]\nidentifier = \"com.example.notes\"\ncredits = \"about/credits.html\"\n");
  let config = Config::load(&root).unwrap();
  assert_eq!(config.desktop.and_then(|d| d.credits).as_deref(), Some("about/credits.html"));

  let out = scratch("credits");
  std::fs::create_dir_all(root.join("about")).unwrap();
  std::fs::write(root.join("about/credits.html"), "<p>Built with <a href=\"https://example.com\">FSR</a></p>").unwrap();
  let kept = package::credits_into(Some(&root.join("about/credits.html")), &out).unwrap();
  assert_eq!(kept, Some(out.join("Credits.html")));
  assert!(std::fs::read_to_string(out.join("Credits.html")).unwrap().contains("FSR"));

  std::fs::write(root.join("about/credits.rtf"), "{\\rtf1 FSR}").unwrap();
  assert_eq!(package::credits_into(Some(&root.join("about/credits.rtf")), &out).unwrap(), Some(out.join("Credits.rtf")));
  assert!(!out.join("Credits.html").exists(), "one credits file at a time");

  assert_eq!(package::credits_into(None, &out).unwrap(), None);
  assert!(!out.join("Credits.rtf").exists(), "a section without credits leaves none from an earlier package");

  std::fs::write(root.join("about/credits.txt"), "FSR").unwrap();
  let err = package::credits_into(Some(&root.join("about/credits.txt")), &out).unwrap_err().to_string();
  assert!(err.contains(".html or .rtf"), "{err}");
}

#[test]
fn the_crate_build_names_the_packages_binary_and_its_version() {
  let manifest = Path::new("/w/pymizer/Cargo.toml");
  let messages = [
    r#"{"reason":"compiler-artifact","package_id":"registry+https://github.com/rust-lang/crates.io-index#serde@1.0.0","manifest_path":"/r/serde/Cargo.toml","target":{"kind":["lib"],"name":"serde"},"executable":null}"#,
    r#"{"reason":"compiler-artifact","package_id":"path+file:///w/pymizer#0.3.1","manifest_path":"/w/pymizer/Cargo.toml","target":{"kind":["lib"],"name":"pymizer"},"executable":null}"#,
    r#"{"reason":"compiler-artifact","package_id":"path+file:///w/pymizer#0.3.1","manifest_path":"/w/pymizer/Cargo.toml","target":{"kind":["bin"],"name":"pymizer"},"executable":"/w/pymizer/target/release/pymizer"}"#,
    r#"{"reason":"build-finished","success":true}"#,
  ]
  .join("\n");
  let built = package::crate_binary(&messages, manifest).unwrap();
  assert_eq!(built.executable, PathBuf::from("/w/pymizer/target/release/pymizer"));
  assert_eq!(built.name, "pymizer");
  assert_eq!(built.version, "0.3.1");
  let named = messages.replace("path+file:///w/pymizer#0.3.1", "path+file:///w/app#pymizer@2.0.0");
  assert_eq!(package::crate_binary(&named, manifest).unwrap().version, "2.0.0");
  assert!(package::crate_binary(&messages, Path::new("/elsewhere/Cargo.toml")).is_err(), "no binary of that package");
}

#[test]
fn the_app_is_laid_out_from_the_plist_template_the_icon_and_the_tree_beside_it() {
  let out = scratch("layout");
  std::fs::write(out.join(package::PLIST), "<plist><string>@VERSION@</string></plist>").unwrap();
  std::fs::write(out.join(package::ICON_FILE), b"icns").unwrap();
  std::fs::create_dir_all(out.join(package::TREE).join("app/generated")).unwrap();
  std::fs::write(out.join(package::TREE).join("app/generated/plan.sexp"), "(plan 2)").unwrap();
  std::fs::create_dir_all(out.join(package::TREE).join("config")).unwrap();
  std::fs::write(out.join(package::TREE).join("config/fsr.common.toml"), "[app]\n").unwrap();
  let binary = out.join("built-binary");
  std::fs::write(&binary, b"#!/bin/sh\n").unwrap();
  #[cfg(unix)]
  std::fs::set_permissions(&binary, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
  let app = package::assemble(&out, "Notes", &binary, "notes-app", "1.4.0").unwrap();
  assert_eq!(app, out.join("Notes.app"));
  let contents = app.join("Contents");
  assert_eq!(std::fs::read(contents.join("MacOS/notes-app")).unwrap(), b"#!/bin/sh\n");
  assert_eq!(std::fs::read_to_string(contents.join("Info.plist")).unwrap(), "<plist><string>1.4.0</string></plist>");
  assert_eq!(std::fs::read(contents.join("Resources").join(package::ICON_FILE)).unwrap(), b"icns");
  assert!(!contents.join("Resources/Credits.html").exists(), "no credits beside the app, none inside it");
  let tree = contents.join("Resources").join(snapfire_fsr_host::config::PACKAGED_TREE);
  assert_eq!(std::fs::read_to_string(tree.join("app/generated/plan.sexp")).unwrap(), "(plan 2)");
  assert_eq!(snapfire_fsr_host::config::packaged_tree(&contents.join("MacOS/notes-app")), Some(tree));
  assert!(std::fs::read_to_string(out.join(package::PLIST)).unwrap().contains("@VERSION@"), "the template beside the app keeps its mark");

  std::fs::remove_file(out.join(package::ICON_FILE)).unwrap();
  std::fs::write(out.join("Credits.html"), "<p>FSR</p>").unwrap();
  let again = package::assemble(&out, "Notes", &binary, "notes-app", "1.5.0").unwrap();
  assert!(!again.join("Contents/Resources").join(package::ICON_FILE).exists(), "a second package starts from an empty app");
  assert_eq!(std::fs::read_to_string(again.join("Contents/Resources/Credits.html")).unwrap(), "<p>FSR</p>", "the standard About panel reads Credits.html from Resources");
}

#[test]
fn a_sandboxed_app_that_listens_in_production_alone_is_entitled_to_listen() {
  let root = project("\n[desktop]\nidentifier = \"com.example.notes\"\nsandbox = true\n");
  std::fs::write(root.join("config/fsr.production.toml"), "[tools]\nhttp = true\ntoken = \"t\"\n").unwrap();
  assert!(!Config::read(&root).unwrap().tools.http, "the development configuration does not listen");
  let config = package::packaged_config(&root).unwrap();
  let entitlements = read_plist(&package::entitlements(&package::spec_of(&config, "notes", "notes", false).unwrap()).unwrap());
  assert_eq!(entitlements["com.apple.security.network.server"], true, "the packaged app runs in production, where [tools] http listens");
}

#[test]
fn a_sandboxed_app_is_entitled_to_the_folders_the_user_chose_and_their_bookmarks() {
  let config = Config::load(project("\n[desktop]\nidentifier = \"com.example.notes\"\nsandbox = true\n")).unwrap();
  let spec = package::spec_of(&config, "notes", "notes", false).unwrap();
  assert!(spec.sandbox);
  let entitlements = read_plist(&package::entitlements(&spec).unwrap());
  assert_eq!(entitlements["com.apple.security.app-sandbox"], true);
  assert_eq!(entitlements["com.apple.security.files.user-selected.read-write"], true);
  assert_eq!(entitlements["com.apple.security.files.bookmarks.app-scope"], true);
  assert_eq!(entitlements["com.apple.security.network.client"], true, "the webview's own process needs it");
  assert!(entitlements.get("com.apple.security.network.server").is_none(), "{entitlements}");

  let served = Config::load(project("\n[desktop]\nidentifier = \"com.example.notes\"\nsandbox = true\n\n[tools]\nhttp = true\ntoken = \"t\"\n")).unwrap();
  let entitlements = read_plist(&package::entitlements(&package::spec_of(&served, "notes", "notes", false).unwrap()).unwrap());
  assert_eq!(entitlements["com.apple.security.network.server"], true, "[tools] http listens");

  let plain = Config::load(project("\n[desktop]\nidentifier = \"com.example.notes\"\n")).unwrap();
  assert!(package::entitlements(&package::spec_of(&plain, "notes", "notes", false).unwrap()).is_none(), "no sandbox, no entitlements");
}

#[test]
fn the_category_is_the_app_store_s_uti_in_the_info_plist() {
  let config = Config::load(project("\n[desktop]\nidentifier = \"com.example.notes\"\ncategory = \"graphics-design\"\n")).unwrap();
  let plist = read_plist(&package::info_plist(&package::spec_of(&config, "notes", "notes", false).unwrap()).replace(package::VERSION_MARK, "1"));
  assert_eq!(plist["LSApplicationCategoryType"], "public.app-category.graphics-design");

  let none = Config::load(project("\n[desktop]\nidentifier = \"com.example.notes\"\n")).unwrap();
  let plist = read_plist(&package::info_plist(&package::spec_of(&none, "notes", "notes", false).unwrap()).replace(package::VERSION_MARK, "1"));
  assert!(plist.get("LSApplicationCategoryType").is_none(), "{plist}");

  let unknown = Config::load(project("\n[desktop]\nidentifier = \"com.example.notes\"\ncategory = \"graphics\"\n")).unwrap_err().to_string();
  assert!(unknown.contains("graphics-design") && unknown.contains("photography"), "the refusal lists the categories: {unknown}");
}

#[test]
fn a_sandboxed_app_is_entitled_to_the_standard_folders_it_names() {
  let config = Config::load(project("\n[desktop]\nidentifier = \"com.example.notes\"\nsandbox = true\nfolders = [\"downloads\", \"pictures\", \"music\", \"movies\"]\n")).unwrap();
  let entitlements = read_plist(&package::entitlements(&package::spec_of(&config, "notes", "notes", false).unwrap()).unwrap());
  assert_eq!(entitlements["com.apple.security.files.downloads.read-write"], true);
  assert_eq!(entitlements["com.apple.security.assets.pictures.read-write"], true);
  assert_eq!(entitlements["com.apple.security.assets.music.read-write"], true);
  assert_eq!(entitlements["com.apple.security.assets.movies.read-write"], true);

  let none = Config::load(project("\n[desktop]\nidentifier = \"com.example.notes\"\nsandbox = true\n")).unwrap();
  let entitlements = read_plist(&package::entitlements(&package::spec_of(&none, "notes", "notes", false).unwrap()).unwrap());
  assert!(entitlements.get("com.apple.security.files.downloads.read-write").is_none(), "{entitlements}");

  let unknown = Config::load(project("\n[desktop]\nidentifier = \"com.example.notes\"\nsandbox = true\nfolders = [\"desktop\"]\n")).unwrap_err().to_string();
  assert!(unknown.contains("desktop"), "{unknown}");

  let unsandboxed = Config::load(project("\n[desktop]\nidentifier = \"com.example.notes\"\nfolders = [\"downloads\"]\n")).unwrap_err().to_string();
  assert!(unsandboxed.contains("sandbox"), "an app outside the sandbox reaches every folder already: {unsandboxed}");
}

#[test]
fn an_app_with_tools_is_scriptable_through_the_dictionary_written_beside_it() {
  let config = Config::load(project("\n[desktop]\nidentifier = \"com.example.notes\"\n")).unwrap();
  let mut spec = package::spec_of(&config, "notes", "notes", false).unwrap();
  assert!(read_plist(&package::info_plist(&spec).replace(package::VERSION_MARK, "1")).get("NSAppleScriptEnabled").is_none(), "no tools, no scripting");
  spec.scriptable = true;
  let plist = read_plist(&package::info_plist(&spec).replace(package::VERSION_MARK, "1"));
  assert_eq!(plist["NSAppleScriptEnabled"], true);
  assert_eq!(plist["OSAScriptingDefinition"], package::SDEF);
}

fn tools() -> Vec<snapfire_fsr_host::tools::Tool> {
  serde_json::from_value(serde_json::json!([
    {"name": "images_measure", "module": "images", "method": "measure", "description": "Measures an image. More.",
     "inputSchema": {"type": "object", "properties": {"path": {"type": "string"}, "decodingSpeed": {"type": "number"}, "strict": {"type": "boolean"}, "tags": {"type": "array"}}, "required": ["path", "strict"]}},
    {"name": "images_replace_all", "module": "images", "method": "replaceAll", "inputSchema": {"type": "object", "properties": {}}}
  ]))
  .unwrap()
}

#[test]
fn each_tool_is_an_app_intent_that_calls_back_into_the_host() {
  let swift = package::swift_intents(&tools());
  assert!(swift.contains("struct MeasureIntent: AppIntent {"), "{swift}");
  assert!(swift.contains("static let title: LocalizedStringResource = \"Measure\""), "{swift}");
  assert!(swift.contains("static let description = IntentDescription(\"Measures an image.\")"), "{swift}");
  assert!(swift.contains("@Parameter(title: \"Path\") var path: String"), "{swift}");
  assert!(swift.contains("@Parameter(title: \"Decoding speed\") var decodingSpeed: Double?"), "{swift}");
  assert!(swift.contains("@Parameter(title: \"Strict\") var strict: Bool"), "{swift}");
  assert!(swift.contains("@Parameter(title: \"Tags\", description: \"JSON\") var tags: String?"), "{swift}");
  assert!(swift.contains("struct ReplaceAllIntent: AppIntent {"), "{swift}");
  assert!(swift.contains("try callTool(\"images_measure\", arguments)"), "{swift}");

  let dir = scratch("swift");
  std::fs::write(dir.join("Intents.swift"), &swift).unwrap();
  let checked = Command::new("xcrun").args(["swiftc", "-typecheck", "-parse-as-library", "-target", "arm64-apple-macos13.0", "Intents.swift"]).current_dir(&dir).output().unwrap();
  assert!(checked.status.success(), "{}", String::from_utf8_lossy(&checked.stderr));
}

#[test]
fn shortcuts_need_macos_13() {
  let config = Config::load(project("\n[desktop]\nidentifier = \"com.example.notes\"\nshortcuts = true\n")).unwrap();
  let err = package::spec_of(&config, "notes", "notes", false).unwrap_err().to_string();
  assert!(err.contains("minimum_macos") && err.contains("13.0"), "{err}");
  let config = Config::load(project("\n[desktop]\nidentifier = \"com.example.notes\"\nshortcuts = true\nminimum_macos = \"14.2\"\n")).unwrap();
  assert!(package::spec_of(&config, "notes", "notes", false).unwrap().shortcuts);
}

fn help_page(dir: &Path, file: &str, title: &str) {
  std::fs::create_dir_all(dir).unwrap();
  std::fs::write(dir.join(file), format!("<!doctype html><html><head><meta charset=\"utf-8\"><title>{title}</title><meta name=\"AppleTitle\" content=\"{title}\"><meta name=\"description\" content=\"About {title}\"></head><body><h1>{title}</h1></body></html>")).unwrap();
}

fn help_titles(index: &Path) -> String {
  let listed = Command::new("hiutil").args(["-I", "corespotlight", "-Fvf"]).arg(index).output().unwrap();
  String::from_utf8_lossy(&listed.stdout).into_owned()
}

#[test]
fn a_help_folder_becomes_an_indexed_help_book_the_info_plist_names() {
  let root = project("\n[desktop]\nname = \"Notes\"\nidentifier = \"com.example.notes\"\nhelp = \"help\"\n");
  let config = Config::load(&root).unwrap();
  assert_eq!(config.desktop.as_ref().and_then(|d| d.help.clone()).as_deref(), Some("help"));
  help_page(&root.join("help"), "index.html", "Notes Help");
  help_page(&root.join("help"), "export.html", "Export notes");

  let out = scratch("help");
  let book = package::help_book_into(Some(&root.join("help")), &out, "Notes", "com.example.notes").unwrap();
  assert_eq!(book, Some(out.join("Notes.help")));
  let plist = read_plist(&std::fs::read_to_string(out.join("Notes.help/Contents/Info.plist")).unwrap());
  assert_eq!(plist["CFBundleIdentifier"], "com.example.notes.help");
  assert_eq!(plist["CFBundlePackageType"], "BNDL");
  assert_eq!(plist["HPDBookAccessPath"], "index.html");
  assert_eq!(plist["HPDBookIndexPath"], "Notes.cshelpindex");
  assert_eq!(plist["HPDBookTitle"], "Notes Help");
  assert_eq!(plist["HPDBookType"], "3");
  let english = out.join("Notes.help/Contents/Resources/en.lproj");
  assert!(english.join("export.html").is_file());
  let titles = help_titles(&english.join("Notes.cshelpindex"));
  assert!(titles.contains("Title: Notes Help") && titles.contains("Title: Export notes"), "{titles}");

  let mut spec = package::spec_of(&config, "notes", "notes", false).unwrap();
  spec.help = true;
  let app_plist = read_plist(&package::info_plist(&spec).replace(package::VERSION_MARK, "1"));
  assert_eq!(app_plist["CFBundleHelpBookFolder"], "Notes.help");
  assert_eq!(app_plist["CFBundleHelpBookName"], "com.example.notes.help");
  spec.help = false;
  assert!(read_plist(&package::info_plist(&spec).replace(package::VERSION_MARK, "1")).get("CFBundleHelpBookFolder").is_none());

  assert_eq!(package::help_book_into(None, &out, "Notes", "com.example.notes").unwrap(), None);
  assert!(!out.join("Notes.help").exists(), "a section without help leaves no book from an earlier package");
}

#[test]
fn a_help_folder_of_languages_keeps_each_and_needs_an_index_page() {
  let root = scratch("help-languages");
  help_page(&root.join("help/en.lproj"), "index.html", "Notes Help");
  help_page(&root.join("help/de.lproj"), "index.html", "Notizen-Hilfe");
  let out = scratch("help-languages-out");
  package::help_book_into(Some(&root.join("help")), &out, "Notes", "com.example.notes").unwrap();
  let resources = out.join("Notes.help/Contents/Resources");
  assert!(help_titles(&resources.join("de.lproj/Notes.cshelpindex")).contains("Title: Notizen-Hilfe"));
  assert!(help_titles(&resources.join("en.lproj/Notes.cshelpindex")).contains("Title: Notes Help"));

  let bare = scratch("help-bare");
  help_page(&bare.join("help"), "export.html", "Export notes");
  let err = package::help_book_into(Some(&bare.join("help")), &out, "Notes", "com.example.notes").unwrap_err().to_string();
  assert!(err.contains("index.html"), "{err}");
}

#[test]
fn the_help_book_beside_the_app_goes_into_its_resources() {
  let out = scratch("help-layout");
  std::fs::write(out.join(package::PLIST), "<plist><string>@VERSION@</string></plist>").unwrap();
  std::fs::create_dir_all(out.join(package::TREE)).unwrap();
  help_page(&out.join("Notes.help/Contents/Resources/en.lproj"), "index.html", "Notes Help");
  let binary = out.join("built-binary");
  std::fs::write(&binary, b"#!/bin/sh\n").unwrap();
  let app = package::assemble(&out, "Notes", &binary, "notes-app", "1.0.0").unwrap();
  assert!(app.join("Contents/Resources/Notes.help/Contents/Resources/en.lproj/index.html").is_file());
}
