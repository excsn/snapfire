//! `fsr package`: the application as a macOS app. The binary is the crate's
//! own built in release. An application with no crate gets `fsr-desktop`.
//! The deploy tree `fsr bundle` writes goes under `Contents/Resources/fsr`,
//! where `Loader::packaged` finds it. Beside the app, the output directory
//! keeps the Info.plist template, the icon and the tree it was assembled
//! from, which a `release_app.toml` names.

use std::path::{Path, PathBuf};
use std::process::Command;

use snapfire_fsr_host::config::{Config, Deployment, DesktopDocument, DesktopFolder, DocumentRole, Loader, PACKAGED_TREE};

use crate::BuildError;
use crate::serve::project_root;

/// Where the output goes under the project root when no `--out` is given.
pub const OUT: &str = "dist/macos";

/// The Info.plist template in the output directory.
pub const PLIST: &str = "Info.plist";

/// The icon in the output directory and in `Contents/Resources`.
pub const ICON_FILE: &str = "AppIcon.icns";

/// The names the About panel reads its credits from, in the output
/// directory and in `Contents/Resources`.
pub const CREDITS_FILES: [&str; 2] = ["Credits.html", "Credits.rtf"];

/// The scripting dictionary of an app with `#[tool]` tools, in the output directory and in `Contents/Resources`.
pub const SDEF: &str = "Tools.sdef";

/// The entitlements a sandboxed app is signed with, in the output directory.
pub const ENTITLEMENTS: &str = "Entitlements.plist";

/// The deploy tree in the output directory, copied whole into `Contents/Resources`.
pub const TREE: &str = PACKAGED_TREE;

/// What the template carries in place of the version.
pub const VERSION_MARK: &str = "@VERSION@";

/// The oldest macOS an app runs on when `[desktop] minimum_macos` is absent.
pub const MINIMUM_MACOS: &str = "12.0";

/// What the Info.plist says about the app.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct AppSpec {
  pub name: String,
  pub identifier: String,
  pub executable: String,
  /// Whether `Contents/Resources` holds `AppIcon.icns`.
  pub icon: bool,
  pub minimum_macos: String,
  pub documents: Vec<DesktopDocument>,
  /// `[desktop] sandbox`: signed with `entitlements`.
  pub sandbox: bool,
  /// `[desktop] folders`: the standard folders the sandbox opens.
  pub folders: Vec<DesktopFolder>,
  /// `[desktop] category`, without the `public.app-category.` prefix.
  pub category: Option<String>,
  /// `[tools] http`: the app listens, which a sandbox must allow.
  pub listens: bool,
  /// The app has `#[tool]` tools, so it carries `SDEF` and AppleScript can call them.
  pub scriptable: bool,
  /// `[desktop] shortcuts`: the tools as App Intents, compiled into the binary.
  pub shortcuts: bool,
  /// `[desktop] help`: the app carries `<name>.help`, which the Info.plist names.
  pub help: bool,
}

/// The configuration the packaged app will run with: the project's, read for `Deployment::packaged`. The app is
/// described and entitled from this one, since a setting such as `[tools] http` may be on in production alone.
pub fn packaged_config(root: &Path) -> Result<Config, BuildError> {
  Loader::at(root).keep_undecrypted(true).deployment(Deployment::packaged()).config().map_err(|e| BuildError::Bundle(e.to_string()))
}

/// The app `config`'s `[desktop]` section describes. The name is
/// `[desktop] name`, else `fallback`. The identifier is required.
pub fn spec_of(config: &Config, executable: &str, fallback: &str, icon: bool) -> Result<AppSpec, BuildError> {
  let section = config.desktop.clone().unwrap_or_default();
  let name = section.name.filter(|name| !name.trim().is_empty()).unwrap_or_else(|| fallback.to_owned());
  let identifier = section.identifier.filter(|id| !id.trim().is_empty()).ok_or_else(|| BuildError::Bundle("package: [desktop] identifier is needed, the bundle identifier macOS knows the app by, such as `com.example.notes`".to_owned()))?;
  let minimum_macos = section.minimum_macos.unwrap_or_else(|| MINIMUM_MACOS.to_owned());
  if section.shortcuts && !at_least(&minimum_macos, (13, 0)) {
    return Err(BuildError::Bundle(format!("package: [desktop] shortcuts needs minimum_macos = \"13.0\" or later, since App Intents arrived in macOS 13; it is {minimum_macos}")));
  }
  Ok(AppSpec { name, identifier, executable: executable.to_owned(), icon, minimum_macos, documents: section.documents, sandbox: section.sandbox, folders: section.folders, category: section.category, listens: config.tools.http, scriptable: false, shortcuts: section.shortcuts, help: section.help.is_some() })
}

/// Whether the version `version`, such as `13.4`, is at least `(major, minor)`.
fn at_least(version: &str, (major, minor): (u32, u32)) -> bool {
  let mut parts = version.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
  let found = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
  found >= (major, minor)
}

/// The Swift target triple for `minimum` on this machine's architecture.
fn swift_target(minimum: &str) -> String {
  let arch = match std::env::consts::ARCH {
    "aarch64" => "arm64",
    other => other,
  };
  format!("{arch}-apple-macos{minimum}")
}

fn xcrun(args: &[&str]) -> Result<String, BuildError> {
  let output = Command::new("xcrun").args(args).output().map_err(|e| BuildError::Bundle(format!("package: xcrun: {e}; [desktop] shortcuts needs Xcode")))?;
  match output.status.success() {
    true => Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned()),
    false => Err(BuildError::Bundle(format!("package: xcrun {}: {}; [desktop] shortcuts needs Xcode", args.join(" "), String::from_utf8_lossy(&output.stderr).trim()))),
  }
}

/// Writes and compiles `swift_intents` into `dir`, answering the linker arguments that put it in the binary.
fn compile_intents(dir: &Path, tools: &[snapfire_fsr_host::tools::Tool], minimum: &str) -> Result<Vec<String>, BuildError> {
  std::fs::create_dir_all(dir).map_err(|e| BuildError::Io(dir.to_path_buf(), e))?;
  std::fs::write(dir.join("Intents.swift"), swift_intents(tools)).map_err(|e| BuildError::Io(dir.join("Intents.swift"), e))?;
  std::fs::write(dir.join("protocols.json"), INTENT_PROTOCOLS).map_err(|e| BuildError::Io(dir.join("protocols.json"), e))?;
  let sdk = xcrun(&["--show-sdk-path"])?;
  let swiftc = xcrun(&["--find", "swiftc"])?;
  let target = swift_target(minimum);
  let dir = dir.canonicalize().map_err(|e| BuildError::Io(dir.to_path_buf(), e))?;
  tool(
    Command::new(&swiftc)
      .args(["-parse-as-library", "-O", "-module-name", INTENTS_MODULE, "-target", &target, "-sdk", &sdk, "-c"])
      .arg(dir.join("Intents.swift"))
      .arg("-o")
      .arg(dir.join("Intents.o"))
      .arg("-emit-const-values-path")
      .arg(dir.join("Intents.swiftconstvalues"))
      .args(["-Xfrontend", "-const-gather-protocols-file", "-Xfrontend"])
      .arg(dir.join("protocols.json")),
  )?;
  let toolchain = Path::new(&swiftc).parent().and_then(Path::parent).map(Path::to_path_buf).unwrap_or_default();
  Ok(vec![
    dir.join("Intents.o").display().to_string(),
    format!("-L{sdk}/usr/lib/swift"),
    format!("-L{}", toolchain.join("lib/swift/macosx").display()),
    "-Wl,-rpath,/usr/lib/swift".to_owned(),
  ])
}

/// Runs Xcode's App Intents metadata processor over the compiled intents into `<out>/Metadata.appintents`.
fn intents_metadata(dir: &Path, out: &Path, minimum: &str) -> Result<(), BuildError> {
  let dir = dir.canonicalize().map_err(|e| BuildError::Io(dir.to_path_buf(), e))?;
  let metadata = out.join(INTENTS_METADATA);
  if metadata.exists() {
    std::fs::remove_dir_all(&metadata).map_err(|e| BuildError::Io(metadata.clone(), e))?;
  }
  std::fs::write(dir.join("sources.txt"), format!("{}\n", dir.join("Intents.swift").display())).map_err(|e| BuildError::Io(dir.join("sources.txt"), e))?;
  std::fs::write(dir.join("consts.txt"), format!("{}\n", dir.join("Intents.swiftconstvalues").display())).map_err(|e| BuildError::Io(dir.join("consts.txt"), e))?;
  let sdk = xcrun(&["--show-sdk-path"])?;
  let swiftc = xcrun(&["--find", "swiftc"])?;
  let toolchain = Path::new(&swiftc).ancestors().nth(3).map(Path::to_path_buf).unwrap_or_default();
  let build = Command::new("xcodebuild").arg("-version").output().ok().and_then(|o| String::from_utf8_lossy(&o.stdout).lines().find_map(|l| l.strip_prefix("Build version ").map(str::to_owned))).unwrap_or_default();
  let processor = xcrun(&["--find", "appintentsmetadataprocessor"])?;
  tool(
    Command::new(processor)
      .arg("--output")
      .arg(out)
      .arg("--toolchain-dir")
      .arg(&toolchain)
      .args(["--module-name", INTENTS_MODULE, "--sdk-root", &sdk, "--xcode-version", &build, "--platform-family", "macOS", "--deployment-target", minimum, "--target-triple", &swift_target(minimum)])
      .arg("--source-file-list")
      .arg(dir.join("sources.txt"))
      .arg("--swift-const-vals-list")
      .arg(dir.join("consts.txt"))
      .arg("--force"),
  )?;
  match metadata.is_dir() {
    true => Ok(()),
    false => Err(BuildError::Bundle(format!("package: the App Intents processor wrote no {}", metadata.display()))),
  }
}

/// The protocols whose conformances the Swift compiler records for the App Intents processor.
const INTENT_PROTOCOLS: &str = r#"["AppIntent","AppEntity","TransientAppEntity","AppEnum","EntityQuery","AppShortcutsProvider","AppIntentsPackage","DynamicOptionsProvider","_IntentValue"]"#;

/// The Swift module `[desktop] shortcuts` compiles into the app's binary.
pub const INTENTS_MODULE: &str = "FSRIntents";

/// The App Intents metadata `fsr package` writes beside the app and into `Contents/Resources`.
pub const INTENTS_METADATA: &str = "Metadata.appintents";

const SWIFT_KEYWORDS: &[&str] = &["associatedtype", "class", "deinit", "enum", "extension", "func", "import", "init", "inout", "let", "operator", "protocol", "struct", "subscript", "typealias", "var", "break", "case", "continue", "default", "defer", "do", "else", "fallthrough", "for", "guard", "if", "in", "repeat", "return", "switch", "where", "while", "as", "catch", "false", "is", "nil", "rethrows", "super", "self", "throw", "throws", "true", "try"];

fn swift_name(key: &str) -> String {
  match SWIFT_KEYWORDS.contains(&key) {
    true => format!("`{key}`"),
    false => key.to_owned(),
  }
}

fn swift_text(text: &str) -> String {
  format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', " "))
}

fn capitalized(words: &str) -> String {
  let mut chars = words.chars();
  chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// The Swift of one App Intent per tool, named and described as the AppleScript commands are, each calling the tool
/// through `fsr_intent_call`, which `snapfire_fsr_desktop` exports. A tool's result is the intent's string value; a
/// failed call throws its text.
pub fn swift_intents(tools: &[snapfire_fsr_host::tools::Tool]) -> String {
  use snapfire_fsr_host::tools::script::{ScriptKind, script_commands};
  let mut out = String::from(SWIFT_PRELUDE);
  for command in script_commands(tools) {
    let type_name: String = command.name.split(' ').map(capitalized).collect::<String>() + "Intent";
    out.push_str(&format!("\nstruct {type_name}: AppIntent {{\n"));
    out.push_str(&format!("  static let title: LocalizedStringResource = {}\n", swift_text(&capitalized(&command.name))));
    if !command.description.is_empty() {
      out.push_str(&format!("  static let description = IntentDescription({})\n", swift_text(&command.description)));
    }
    for p in &command.parameters {
      let ty = match p.kind {
        ScriptKind::Text | ScriptKind::Json => "String",
        ScriptKind::Real => "Double",
        ScriptKind::Boolean => "Bool",
      };
      let optional = if p.optional { "?" } else { "" };
      let described = if p.kind == ScriptKind::Json { ", description: \"JSON\"" } else { "" };
      out.push_str(&format!("  @Parameter(title: {}{described}) var {}: {ty}{optional}\n", swift_text(&capitalized(&p.name)), swift_name(&p.key)));
    }
    out.push_str("\n  func perform() async throws -> some IntentResult & ReturnsValue<String> {\n    var arguments: [String: Any] = [:]\n");
    for p in &command.parameters {
      let name = swift_name(&p.key);
      let value = match p.kind {
        ScriptKind::Json => "try JSONSerialization.jsonObject(with: Data(value.utf8), options: [.fragmentsAllowed])".to_owned(),
        _ => "value".to_owned(),
      };
      match p.optional {
        true => out.push_str(&format!("    if let value = {name} {{ arguments[{}] = {value} }}\n", swift_text(&p.key))),
        false => out.push_str(&format!("    do {{ let value = {name}; arguments[{}] = {value} }}\n", swift_text(&p.key))),
      }
    }
    out.push_str(&format!("    return .result(value: try callTool({}, arguments))\n  }}\n}}\n", swift_text(&command.tool)));
  }
  out
}

const SWIFT_PRELUDE: &str = r#"// Written by fsr package from generated/tools.json.
import AppIntents
import Foundation

@_silgen_name("fsr_intent_call") func fsrIntentCall(_ tool: UnsafePointer<CChar>, _ arguments: UnsafePointer<CChar>) -> UnsafeMutablePointer<CChar>?
@_silgen_name("fsr_intent_free") func fsrIntentFree(_ text: UnsafeMutablePointer<CChar>?)

struct ToolError: Error, CustomLocalizedStringResourceConvertible {
  let message: String
  var localizedStringResource: LocalizedStringResource { LocalizedStringResource(stringLiteral: message) }
}

func callTool(_ tool: String, _ arguments: [String: Any]) throws -> String {
  let data = try JSONSerialization.data(withJSONObject: arguments)
  guard let answer = fsrIntentCall(tool, String(decoding: data, as: UTF8.self)) else { throw ToolError(message: "\(tool) did not answer") }
  defer { fsrIntentFree(answer) }
  let reply = (try? JSONSerialization.jsonObject(with: Data(String(cString: answer).utf8))) as? [String: Any] ?? [:]
  let text = reply["text"] as? String ?? ""
  if reply["ok"] as? Bool != true { throw ToolError(message: text) }
  return text
}
"#;

fn text_of(out: &mut String, key: &str, value: &str) {
  out.push_str(&format!("\t<key>{key}</key>\n\t<string>{}</string>\n", escape(value)));
}

fn escape(text: &str) -> String {
  text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// The Info.plist for `spec`, with `VERSION_MARK` where the version goes.
pub fn info_plist(spec: &AppSpec) -> String {
  let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n");
  let mut text = |key: &str, value: &str| out.push_str(&format!("\t<key>{key}</key>\n\t<string>{}</string>\n", escape(value)));
  text("CFBundleDevelopmentRegion", "en");
  text("CFBundleName", &spec.name);
  text("CFBundleDisplayName", &spec.name);
  text("CFBundleIdentifier", &spec.identifier);
  text("CFBundleExecutable", &spec.executable);
  text("CFBundlePackageType", "APPL");
  text("CFBundleInfoDictionaryVersion", "6.0");
  text("CFBundleShortVersionString", VERSION_MARK);
  text("CFBundleVersion", VERSION_MARK);
  text("LSMinimumSystemVersion", &spec.minimum_macos);
  if let Some(category) = &spec.category {
    text("LSApplicationCategoryType", &format!("public.app-category.{category}"));
  }
  if spec.icon {
    text("CFBundleIconFile", ICON_FILE.trim_end_matches(".icns"));
  }
  if spec.help {
    text("CFBundleHelpBookFolder", &format!("{}.help", spec.name));
    text("CFBundleHelpBookName", &help_book_id(&spec.identifier));
  }
  out.push_str("\t<key>NSHighResolutionCapable</key>\n\t<true/>\n");
  if spec.scriptable {
    out.push_str("\t<key>NSAppleScriptEnabled</key>\n\t<true/>\n");
    text_of(&mut out, "OSAScriptingDefinition", SDEF);
  }
  if !spec.documents.is_empty() {
    out.push_str("\t<key>CFBundleDocumentTypes</key>\n\t<array>\n");
    for document in &spec.documents {
      let role = match document.role {
        DocumentRole::Viewer => "Viewer",
        DocumentRole::Editor => "Editor",
      };
      out.push_str("\t\t<dict>\n");
      out.push_str(&format!("\t\t\t<key>CFBundleTypeName</key>\n\t\t\t<string>{}</string>\n", escape(&document.name)));
      out.push_str(&format!("\t\t\t<key>CFBundleTypeRole</key>\n\t\t\t<string>{role}</string>\n"));
      out.push_str("\t\t\t<key>LSHandlerRank</key>\n\t\t\t<string>Alternate</string>\n");
      out.push_str("\t\t\t<key>CFBundleTypeExtensions</key>\n\t\t\t<array>\n");
      for extension in &document.extensions {
        out.push_str(&format!("\t\t\t\t<string>{}</string>\n", escape(extension.trim_start_matches('.'))));
      }
      out.push_str("\t\t\t</array>\n\t\t</dict>\n");
    }
    out.push_str("\t</array>\n");
  }
  out.push_str("</dict>\n</plist>\n");
  out
}

/// The entitlements plist for a sandboxed `spec`, `None` for one outside the sandbox: the App Sandbox, read and write
/// access to what the user chooses in a dialog, app-scoped bookmarks so a chosen folder stays readable across launches,
/// outgoing connections, which WebKit's networking process needs even for an app's own pages, listening when
/// `[tools] http` serves on a port and each folder `[desktop] folders` names.
pub fn entitlements(spec: &AppSpec) -> Option<String> {
  if !spec.sandbox {
    return None;
  }
  let mut keys = vec!["com.apple.security.app-sandbox", "com.apple.security.files.user-selected.read-write", "com.apple.security.files.bookmarks.app-scope", "com.apple.security.network.client"];
  if spec.listens {
    keys.push("com.apple.security.network.server");
  }
  for folder in &spec.folders {
    if !keys.contains(&folder.entitlement()) {
      keys.push(folder.entitlement());
    }
  }
  let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n");
  for key in keys {
    out.push_str(&format!("\t<key>{key}</key>\n\t<true/>\n"));
  }
  out.push_str("</dict>\n</plist>\n");
  Some(out)
}

/// The binary a crate's release build produced.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct CrateBinary {
  pub executable: PathBuf,
  /// The binary target's name, which `Contents/MacOS` keeps.
  pub name: String,
  pub version: String,
}

/// The one binary of the package at `manifest` among cargo's
/// `--message-format=json` lines, with the package's version. A package
/// with several binaries packages the one named after it.
pub fn crate_binary(messages: &str, manifest: &Path) -> Result<CrateBinary, BuildError> {
  let mut binaries = Vec::new();
  for line in messages.lines() {
    let Ok(message) = serde_json::from_str::<serde_json::Value>(line) else { continue };
    if message["reason"] != "compiler-artifact" || message["manifest_path"].as_str().map(Path::new) != Some(manifest) {
      continue;
    }
    let is_bin = message["target"]["kind"].as_array().is_some_and(|kinds| kinds.iter().any(|kind| kind == "bin"));
    let (Some(executable), Some(name), Some(id), true) = (message["executable"].as_str(), message["target"]["name"].as_str(), message["package_id"].as_str(), is_bin) else { continue };
    let version = id.rsplit_once('#').map_or(id, |(_, rest)| rest);
    let version = version.rsplit_once('@').map_or(version, |(_, version)| version);
    binaries.push(CrateBinary { executable: PathBuf::from(executable), name: name.to_owned(), version: version.to_owned() });
  }
  let package = manifest.parent().and_then(Path::file_name).map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
  match binaries.len() {
    0 => Err(BuildError::Bundle(format!("package: the build of {} produced no binary", manifest.display()))),
    1 => Ok(binaries.remove(0)),
    _ => {
      let names: Vec<String> = binaries.iter().map(|binary| binary.name.clone()).collect();
      binaries.into_iter().find(|binary| binary.name == package).ok_or_else(|| BuildError::Bundle(format!("package: {} builds {}; the app's binary is the one named after the package", manifest.display(), names.join(", "))))
    }
  }
}

/// Builds the crate at `root` in release for macOS `minimum` and later, answering its binary. With `link` the binary is
/// built by `cargo rustc` with each as a linker argument, which relinks the binary alone.
fn build_crate(root: &Path, link: &[String], minimum: &str) -> Result<CrateBinary, BuildError> {
  let manifest = root.join("Cargo.toml").canonicalize().map_err(|e| BuildError::Io(root.join("Cargo.toml"), e))?;
  let mut cargo = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
  cargo.env("MACOSX_DEPLOYMENT_TARGET", minimum);
  match link.is_empty() {
    true => cargo.arg("build"),
    false => cargo.args(["rustc", "--bins"]),
  };
  cargo.args(["--release", "--message-format=json-render-diagnostics", "--manifest-path"]).arg(&manifest);
  if !link.is_empty() {
    cargo.arg("--");
    for arg in link {
      cargo.arg(format!("-Clink-arg={arg}"));
    }
  }
  let output = cargo
    .stderr(std::process::Stdio::inherit())
    .output()
    .map_err(|e| BuildError::Bundle(format!("package: cargo build: {e}")))?;
  if !output.status.success() {
    return Err(BuildError::Bundle(format!("package: cargo build --release {}: {}", manifest.display(), output.status)));
  }
  crate_binary(&String::from_utf8_lossy(&output.stdout), &manifest)
}

/// `fsr-desktop`: `$FSR_DESKTOP`, else the cached build for this version and target.
pub fn desktop_binary() -> Result<PathBuf, BuildError> {
  crate::server::cached(&crate::server::Cached {
    bin: "fsr-desktop",
    env: "FSR_DESKTOP",
    krate: "snapfire_fsr_desktop",
    checkout: concat!(env!("CARGO_MANIFEST_DIR"), "/../desktop"),
    feature: "stock",
    version: snapfire_fsr_desktop::VERSION,
    kind: "desktop",
  })
}

/// Turns a `.png` into `AppIcon.icns` at `to` with `sips` and `iconutil`. An `.icns` is copied.
fn icon_into(from: &Path, to: &Path) -> Result<(), BuildError> {
  if from.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("icns")) {
    std::fs::copy(from, to).map_err(|e| BuildError::Io(from.to_path_buf(), e))?;
    return Ok(());
  }
  let set = to.with_extension("iconset");
  if set.exists() {
    std::fs::remove_dir_all(&set).map_err(|e| BuildError::Io(set.clone(), e))?;
  }
  std::fs::create_dir_all(&set).map_err(|e| BuildError::Io(set.clone(), e))?;
  for size in [16, 32, 128, 256, 512] {
    for (scale, suffix) in [(1, ""), (2, "@2x")] {
      let file = set.join(format!("icon_{size}x{size}{suffix}.png"));
      let pixels = (size * scale).to_string();
      tool(Command::new("sips").args(["-z", &pixels, &pixels]).arg(from).arg("--out").arg(&file))?;
    }
  }
  tool(Command::new("iconutil").args(["-c", "icns"]).arg(&set).arg("-o").arg(to))?;
  std::fs::remove_dir_all(&set).map_err(|e| BuildError::Io(set, e))
}

/// Copies `from` into `out` as `Credits.html` or `Credits.rtf` after its
/// extension, removing the other. With no `from`, removes both.
pub fn credits_into(from: Option<&Path>, out: &Path) -> Result<Option<PathBuf>, BuildError> {
  let kept = match from {
    None => None,
    Some(from) => {
      let extension = from.extension().map(|ext| ext.to_string_lossy().to_ascii_lowercase());
      let name = match extension.as_deref() {
        Some("html") => CREDITS_FILES[0],
        Some("rtf") => CREDITS_FILES[1],
        _ => return Err(BuildError::Bundle(format!("package: [desktop] credits {} must be a .html or .rtf file", from.display()))),
      };
      Some((from, out.join(name)))
    }
  };
  for name in CREDITS_FILES {
    let stale = out.join(name);
    if stale.exists() && kept.as_ref().is_none_or(|(_, to)| *to != stale) {
      std::fs::remove_file(&stale).map_err(|e| BuildError::Io(stale, e))?;
    }
  }
  match kept {
    None => Ok(None),
    Some((from, to)) => {
      std::fs::copy(from, &to).map_err(|e| BuildError::Io(from.to_path_buf(), e))?;
      Ok(Some(to))
    }
  }
}

fn help_book_id(identifier: &str) -> String {
  format!("{identifier}.help")
}

fn help_book_plist(name: &str, identifier: &str) -> String {
  let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n");
  for (key, value) in [
    ("CFBundleDevelopmentRegion", "en".to_owned()),
    ("CFBundleIdentifier", help_book_id(identifier)),
    ("CFBundleInfoDictionaryVersion", "6.0".to_owned()),
    ("CFBundleName", name.to_owned()),
    ("CFBundlePackageType", "BNDL".to_owned()),
    ("CFBundleShortVersionString", "1.0".to_owned()),
    ("CFBundleSignature", "hbwr".to_owned()),
    ("CFBundleVersion", "1".to_owned()),
    ("HPDBookAccessPath", "index.html".to_owned()),
    ("HPDBookIndexPath", format!("{name}.cshelpindex")),
    ("HPDBookTitle", format!("{name} Help")),
    ("HPDBookType", "3".to_owned()),
  ] {
    text_of(&mut out, key, &value);
  }
  out.push_str("</dict>\n</plist>\n");
  out
}

/// Builds `<name>.help` in `out` from the pages in `from`, the help book the Help menu and its search read. A folder
/// of `*.lproj` folders gives one book per language; any other folder is English. Each language needs an
/// `index.html` for the book to open on. Each is indexed with `hiutil`. With no `from`, removes an earlier book.
pub fn help_book_into(from: Option<&Path>, out: &Path, name: &str, identifier: &str) -> Result<Option<PathBuf>, BuildError> {
  let book = out.join(format!("{name}.help"));
  if book.exists() {
    std::fs::remove_dir_all(&book).map_err(|e| BuildError::Io(book.clone(), e))?;
  }
  let Some(from) = from else { return Ok(None) };
  let resources = book.join("Contents").join("Resources");
  let mut languages = Vec::new();
  for entry in std::fs::read_dir(from).map_err(|e| BuildError::Io(from.to_path_buf(), e))? {
    let path = entry.map_err(|e| BuildError::Io(from.to_path_buf(), e))?.path();
    if path.is_dir() && path.extension().is_some_and(|ext| ext == "lproj") {
      languages.push(path);
    }
  }
  let placed: Vec<PathBuf> = match languages.is_empty() {
    true => {
      copy_tree(from, &resources.join("en.lproj"))?;
      vec![resources.join("en.lproj")]
    }
    false => {
      languages.sort();
      let mut placed = Vec::new();
      for language in &languages {
        let to = resources.join(language.file_name().unwrap_or_default());
        copy_tree(language, &to)?;
        placed.push(to);
      }
      placed
    }
  };
  for language in &placed {
    if !language.join("index.html").is_file() {
      let _ = std::fs::remove_dir_all(&book);
      let which = language.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
      return Err(BuildError::Bundle(format!("package: [desktop] help {}: {which} has no index.html, the page the help book opens on", from.display())));
    }
    tool(Command::new("hiutil").args(["-I", "corespotlight", "-Caf"]).arg(language.join(format!("{name}.cshelpindex"))).arg(language))?;
  }
  let plist = book.join("Contents").join("Info.plist");
  std::fs::write(&plist, help_book_plist(name, identifier)).map_err(|e| BuildError::Io(plist.clone(), e))?;
  Ok(Some(book))
}

fn tool(command: &mut Command) -> Result<(), BuildError> {
  let name = command.get_program().to_string_lossy().into_owned();
  let output = command.output().map_err(|e| BuildError::Bundle(format!("package: {name}: {e}")))?;
  match output.status.success() {
    true => Ok(()),
    false => Err(BuildError::Bundle(format!("package: {name}: {}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr)))),
  }
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), BuildError> {
  std::fs::create_dir_all(to).map_err(|e| BuildError::Io(to.to_path_buf(), e))?;
  for entry in std::fs::read_dir(from).map_err(|e| BuildError::Io(from.to_path_buf(), e))? {
    let entry = entry.map_err(|e| BuildError::Io(from.to_path_buf(), e))?;
    let (source, target) = (entry.path(), to.join(entry.file_name()));
    if source.is_dir() {
      copy_tree(&source, &target)?;
    } else {
      std::fs::copy(&source, &target).map_err(|e| BuildError::Io(source.clone(), e))?;
    }
  }
  Ok(())
}

/// Lays out `<name>.app` in `out` from what `out` holds: `binary` as
/// `Contents/MacOS/<executable>`, the Info.plist template with `version`
/// filled in, the icon and the credits when there are any and the tree. A previous app of
/// that name is replaced.
pub fn assemble(out: &Path, name: &str, binary: &Path, executable: &str, version: &str) -> Result<PathBuf, BuildError> {
  let app = out.join(format!("{name}.app"));
  if app.exists() {
    std::fs::remove_dir_all(&app).map_err(|e| BuildError::Io(app.clone(), e))?;
  }
  let contents = app.join("Contents");
  let (macos, resources) = (contents.join("MacOS"), contents.join("Resources"));
  for dir in [&macos, &resources] {
    std::fs::create_dir_all(dir).map_err(|e| BuildError::Io(dir.to_path_buf(), e))?;
  }
  std::fs::copy(binary, macos.join(executable)).map_err(|e| BuildError::Io(binary.to_path_buf(), e))?;
  let template = std::fs::read_to_string(out.join(PLIST)).map_err(|e| BuildError::Io(out.join(PLIST), e))?;
  std::fs::write(contents.join("Info.plist"), template.replace(VERSION_MARK, version)).map_err(|e| BuildError::Io(contents.join("Info.plist"), e))?;
  if out.join(ICON_FILE).is_file() {
    std::fs::copy(out.join(ICON_FILE), resources.join(ICON_FILE)).map_err(|e| BuildError::Io(out.join(ICON_FILE), e))?;
  }
  for name in CREDITS_FILES.into_iter().chain([SDEF]) {
    if out.join(name).is_file() {
      std::fs::copy(out.join(name), resources.join(name)).map_err(|e| BuildError::Io(out.join(name), e))?;
    }
  }
  if out.join(INTENTS_METADATA).is_dir() {
    copy_tree(&out.join(INTENTS_METADATA), &resources.join(INTENTS_METADATA))?;
  }
  let help = format!("{name}.help");
  if out.join(&help).is_dir() {
    copy_tree(&out.join(&help), &resources.join(&help))?;
  }
  copy_tree(&out.join(TREE), &resources.join(PACKAGED_TREE))?;
  Ok(app)
}

/// Signs `app` ad hoc or with `identity` under the hardened runtime and a
/// secure timestamp, with `entitlements` when given. Then checks the signature strictly.
pub fn sign(app: &Path, identity: Option<&str>, entitlements: Option<&Path>) -> Result<(), BuildError> {
  let mut codesign = Command::new("codesign");
  codesign.arg("--force");
  if let Some(entitlements) = entitlements {
    codesign.arg("--entitlements").arg(entitlements);
  }
  match identity {
    Some(identity) => codesign.args(["--sign", identity, "--options", "runtime", "--timestamp"]),
    None => codesign.args(["--sign", "-"]),
  };
  tool(codesign.arg(app))?;
  tool(Command::new("codesign").args(["--verify", "--strict", "--verbose=1"]).arg(app))
}

#[derive(Debug, Default)]
#[non_exhaustive]
pub struct PackageOptions {
  /// Overrides `<project>/dist/macos`.
  pub out: Option<PathBuf>,
  /// A signing identity in place of an ad hoc signature.
  pub sign: Option<String>,
  /// Runs `fsr doctor` before the tree is written, as `fsr bundle` does.
  pub check: bool,
}

impl PackageOptions {
  pub fn out(mut self, out: Option<PathBuf>) -> Self {
    self.out = out;
    self
  }

  pub fn sign(mut self, sign: Option<String>) -> Self {
    self.sign = sign;
    self
  }

  pub fn check(mut self, check: bool) -> Self {
    self.check = check;
    self
  }
}

/// What `run` wrote.
#[derive(Debug)]
#[non_exhaustive]
pub struct Packaged {
  pub app: PathBuf,
  pub version: String,
  pub out: PathBuf,
  /// The Info.plist template, the icon when there is one and the tree, each in `out`.
  pub plist: PathBuf,
  pub icon: Option<PathBuf>,
  pub credits: Option<PathBuf>,
  /// The entitlements the app was signed with, for a sandboxed app.
  pub entitlements: Option<PathBuf>,
  pub tree: PathBuf,
  pub signed: String,
}

/// Packages the application at `app`, already built: the tree, the binary,
/// the Info.plist and the icon into `<out>/<name>.app`, signed.
pub fn run(app: &Path, options: PackageOptions) -> Result<Packaged, BuildError> {
  let root = project_root(app);
  let config = packaged_config(&root)?;
  let out = options.out.clone().unwrap_or_else(|| root.join(OUT));
  std::fs::create_dir_all(&out).map_err(|e| BuildError::Io(out.clone(), e))?;
  let section = config.desktop.clone().unwrap_or_default();
  let directory = root.file_name().map_or_else(|| "app".to_owned(), |name| name.to_string_lossy().into_owned());
  let mut spec = spec_of(&config, "", &directory, false)?;

  let intents = out.join("Intents");
  let link = match section.shortcuts {
    true => {
      if !crate::server::has_crate(&root) {
        return Err(BuildError::Bundle("package: [desktop] shortcuts needs an application with a crate of its own, whose #[tool] methods are the actions".to_owned()));
      }
      let tools = snapfire_fsr_host::tools::read_tools(&config.app).map_err(BuildError::Bundle)?;
      if tools.is_empty() {
        return Err(BuildError::Bundle("package: [desktop] shortcuts needs #[tool] native methods; fsr build lists none".to_owned()));
      }
      compile_intents(&intents, &tools, &spec.minimum_macos)?
    }
    false => {
      for stale in [intents.clone(), out.join(INTENTS_METADATA)] {
        if stale.exists() {
          std::fs::remove_dir_all(&stale).map_err(|e| BuildError::Io(stale, e))?;
        }
      }
      Vec::new()
    }
  };
  let (binary, executable, crate_version) = match crate::server::has_crate(&root) {
    true => {
      let built = build_crate(&root, &link, &spec.minimum_macos)?;
      (built.executable, built.name, Some(built.version))
    }
    false => (desktop_binary()?, "fsr-desktop".to_owned(), None),
  };
  let version = section.version.clone().or(crate_version).unwrap_or_else(|| "0.1.0".to_owned());

  let icon = match &section.icon {
    Some(icon) => {
      let to = out.join(ICON_FILE);
      icon_into(&root.join(icon), &to)?;
      Some(to)
    }
    None => {
      let stale = out.join(ICON_FILE);
      if stale.exists() {
        std::fs::remove_file(&stale).map_err(|e| BuildError::Io(stale, e))?;
      }
      None
    }
  };
  let credits = credits_into(section.credits.as_ref().map(|file| root.join(file)).as_deref(), &out)?;
  let help = help_book_into(section.help.as_ref().map(|dir| root.join(dir)).as_deref(), &out, &spec.name, &spec.identifier)?;
  spec.help = help.is_some();
  spec.executable = executable.clone();
  spec.icon = icon.is_some();
  let tree = out.join(TREE);
  crate::bundle::run_checked(app, &tree, options.check)?;
  let tools = snapfire_fsr_host::tools::read_tools(&tree.join(snapfire_fsr_sites::layout::APP)).map_err(BuildError::Bundle)?;
  let sdef = out.join(SDEF);
  spec.scriptable = !tools.is_empty();
  match spec.scriptable {
    true => std::fs::write(&sdef, snapfire_fsr_host::tools::script::scripting_definition(&spec.name, &tools)).map_err(|e| BuildError::Io(sdef.clone(), e))?,
    false if sdef.exists() => std::fs::remove_file(&sdef).map_err(|e| BuildError::Io(sdef.clone(), e))?,
    false => {}
  }
  let plist = out.join(PLIST);
  std::fs::write(&plist, info_plist(&spec)).map_err(|e| BuildError::Io(plist.clone(), e))?;
  tool(Command::new("plutil").arg("-lint").arg(&plist))?;

  if section.shortcuts {
    intents_metadata(&intents, &out, &spec.minimum_macos)?;
  }
  let bundle = assemble(&out, &spec.name, &binary, &executable, &version)?;
  let entitled = match entitlements(&spec) {
    Some(text) => {
      let file = out.join(ENTITLEMENTS);
      std::fs::write(&file, text).map_err(|e| BuildError::Io(file.clone(), e))?;
      tool(Command::new("plutil").arg("-lint").arg(&file))?;
      Some(file)
    }
    None => {
      let stale = out.join(ENTITLEMENTS);
      if stale.exists() {
        std::fs::remove_file(&stale).map_err(|e| BuildError::Io(stale, e))?;
      }
      None
    }
  };
  if let Err(unsigned) = sign(&bundle, options.sign.as_deref(), entitled.as_deref()) {
    std::fs::remove_dir_all(&bundle).map_err(|e| BuildError::Io(bundle.clone(), e))?;
    return Err(unsigned);
  }
  Ok(Packaged { app: bundle, version, out, plist, icon, credits, entitlements: entitled, tree, signed: options.sign.unwrap_or_else(|| "ad hoc".to_owned()) })
}
