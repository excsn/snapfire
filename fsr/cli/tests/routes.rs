use std::path::{Path, PathBuf};

use snapfire_fsr_cli::{build, BuildError, Hoisted, Options};
use snapfire_fsr_ir::{ShadowMode, ShadowRoot};

static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn app(files: &[(&str, &str)]) -> PathBuf {
  snapfire_fsr_test_internal::use_build_tools();
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-routes-{}-{n}-{nanos}", std::process::id()));
  std::fs::create_dir_all(dir.join("routes")).unwrap();
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{"@snapfire/fsr/client/react":"/r","react":"/r","react-dom/client":"/d"}}"#).unwrap();
  vendor_react(&dir, "18.3.1");
  for (name, source) in files {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, source).unwrap();
  }
  dir
}

/// What `fsr add` records for the React it vendored, one row per package a
/// client adapter imports.
fn vendor_react(dir: &Path, version: &str) {
  std::fs::create_dir_all(dir.join("vendor")).unwrap();
  std::fs::write(dir.join("vendor/.fsr-vendor.json"), format!(r#"{{"packages":{{"react":{{"version":"{version}"}},"react-dom":{{"version":"{version}"}}}}}}"#)).unwrap();
}

const LAYOUT: &str = "import { Slot } from \"@snapfire/fsr/client/react\";\nexport default function Layout({ children, feed }: { children: unknown; feed: unknown }) {\n  return <div>{children}{feed}<Slot name=\"modal\"><p>closed</p></Slot><Slot name=\"drawer\" /></div>;\n}\n";
const PAGE: &str = "export default function Page() {\n  return <p>page</p>;\n}\n";

fn fails(dir: &Path) -> BuildError {
  match build(dir, &Options::default()) {
    Ok(_) => panic!("{} built", dir.display()),
    Err(e) => e,
  }
}

fn plan_of(dir: &Path) -> snapfire_fsr_plan::Manifest {
  build(dir, &Options::default()).unwrap().manifest
}

/// The words of plan text, each symbol and string a word of its own.
fn tokens(text: &str) -> std::collections::HashSet<&str> {
  text.split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '"' | '|')).filter(|w| !w.is_empty()).collect()
}

const HANDLED: &str = "export default function Page() {\n  async function go(): Promise<void> {}\n  return <button onClick={() => void go()}>go</button>;\n}\n";

fn placing(component: &str) -> String {
  format!("import {{ Island }} from \"@snapfire/fsr/client/react\";\nimport Chart from \"../src/ui/{component}\";\nexport default function Page() {{\n  return <Island><Chart /></Island>;\n}}\n")
}

#[test]
fn the_plan_records_the_vendored_react() {
  let dir = app(&[("routes/page.tsx", PAGE)]);
  assert_eq!(build(&dir, &Options::default()).unwrap().manifest.frameworks.get("react").map(String::as_str), Some("18.3.1"));
  vendor_react(&dir, "19.3.1");
  let built = build(&dir, &Options::default()).unwrap();
  assert_eq!(built.manifest.frameworks.get("react").map(String::as_str), Some("19.3.1"));
  assert_eq!(built.manifest.frameworks.get("react-dom").map(String::as_str), Some("19.3.1"));
  assert!(built.manifest.to_sexpr().contains("(framework react"), "{}", built.manifest.to_sexpr());
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_map_serving_react_with_no_vendored_version_is_refused() {
  let dir = app(&[("routes/page.tsx", PAGE)]);
  std::fs::remove_file(dir.join("vendor/.fsr-vendor.json")).unwrap();
  match fails(&dir) {
    BuildError::FrameworkUnrecorded { package, manifest, version, .. } => {
      assert_eq!(package, "react");
      assert!(manifest.contains(".fsr-vendor.json"), "{manifest}");
      assert_eq!(version, snapfire_fsr_cli::direction::REACT);
    }
    other => panic!("{other}"),
  }
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_react_the_renderer_has_no_rules_for_is_refused() {
  let dir = app(&[("routes/page.tsx", PAGE)]);
  vendor_react(&dir, "17.0.2");
  match fails(&dir) {
    BuildError::ReactMajor { version, supported } => {
      assert_eq!(version, "17.0.2");
      assert_eq!(supported, "18 and 19");
    }
    other => panic!("{other}"),
  }
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_framework_older_than_the_release_the_renderer_was_checked_against_is_refused() {
  let dir = app(&[("routes/page.tsx", PAGE)]);
  vendor_react(&dir, "19.0.0");
  match fails(&dir) {
    BuildError::FrameworkUnchecked { package, version, floor, add, .. } => {
      assert_eq!((package.as_str(), version.as_str(), floor.as_str()), ("react", "19.0.0", "19.3.1"));
      assert!(add.contains("react@19.3.1"), "{add}");
    }
    other => panic!("{other}"),
  }
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{"@snapfire/fsr/client/vue":"/v","vue":"/v"}}"#).unwrap();
  std::fs::write(dir.join("vendor/.fsr-vendor.json"), r#"{"packages":{"vue":{"version":"3.4.38"}}}"#).unwrap();
  assert!(matches!(fails(&dir), BuildError::FrameworkUnchecked { package, .. } if package == "vue"));
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_framework_newer_than_the_release_the_renderer_was_checked_against_builds_with_a_warning() {
  let dir = app(&[("routes/page.tsx", PAGE)]);
  vendor_react(&dir, "19.4.0");
  let built = build(&dir, &Options::default()).unwrap();
  assert_eq!(built.report.unchecked, [("react".to_owned(), "19.4.0".to_owned(), "19.3.1".to_owned())]);
  assert!(built.report.to_string().contains("react@19.4.0 is newer than 19.3.1"), "{}", built.report);
  vendor_react(&dir, "19.3.1");
  assert!(build(&dir, &Options::default()).unwrap().report.unchecked.is_empty());
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_app_with_no_react_records_no_framework() {
  let dir = app(&[("routes/page.tsx", PAGE)]);
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{}}"#).unwrap();
  std::fs::remove_file(dir.join("vendor/.fsr-vendor.json")).unwrap();
  assert!(build(&dir, &Options::default()).unwrap().manifest.frameworks.is_empty());
  std::fs::remove_dir_all(&dir).unwrap();
}

/// The options a site is built with, against the contract at `shell`.
fn site_against(shell: PathBuf) -> Options {
  let mut options = Options::default();
  options.site = Some(snapfire_fsr_cli::SiteOptions::new("billing".to_owned(), "/billing".to_owned()).shell(Some(shell)));
  options
}

#[test]
fn a_sites_vendored_package_is_mapped_under_its_own_prefix() {
  let dir = app(&[("routes/page.tsx", PAGE)]);
  let shell = shell_json(&dir, r#","frameworks":{"react":"18.3.1","react-dom":"18.3.1"}"#);
  std::fs::write(dir.join("vendor/.fsr-vendor.json"), r#"{"packages":{"sweetalert2":{"version":"11.6.15","entries":{"sweetalert2":"sweetalert2/sweetalert2.bundle.mjs"}}}}"#).unwrap();
  let map = |url: &str| format!(r#"{{"imports":{{"@snapfire/fsr/client/react":"/r","react":"/r","react-dom/client":"/d","sweetalert2":"{url}"}}}}"#);

  std::fs::write(dir.join("importmap.json"), map("/static/js/vendor/sweetalert2/sweetalert2.bundle.mjs")).unwrap();
  let refused = match build(&dir, &site_against(shell.clone())) {
    Ok(_) => panic!("{} built", dir.display()),
    Err(e) => e.to_string(),
  };
  assert!(refused.contains("sweetalert2") && refused.contains("/billing/static/js/vendor/sweetalert2/sweetalert2.bundle.mjs"), "{refused}");

  std::fs::write(dir.join("importmap.json"), map("/billing/static/js/vendor/sweetalert2/sweetalert2.bundle.mjs")).unwrap();
  build(&dir, &site_against(shell)).unwrap();
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_standalone_apps_vendor_urls_keep_the_default_prefix() {
  let dir = app(&[("routes/page.tsx", PAGE)]);
  std::fs::write(dir.join("vendor/.fsr-vendor.json"), r#"{"packages":{"react":{"version":"18.3.1","entries":{"react":"react/react.bundle.mjs"}},"react-dom":{"version":"18.3.1"}}}"#).unwrap();
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{"@snapfire/fsr/client/react":"/r","react":"/static/js/vendor/react/react.bundle.mjs","react-dom/client":"/d"}}"#).unwrap();
  build(&dir, &Options::default()).unwrap();
  std::fs::remove_dir_all(&dir).unwrap();
}

/// A shell contract on disk, as a shell's build writes it.
fn shell_json(dir: &Path, frameworks: &str) -> PathBuf {
  let path = dir.join("shell.json");
  std::fs::write(&path, format!(r#"{{"version":1,"imports":{{"react":"/r","react-dom/client":"/d"}}{frameworks}}}"#)).unwrap();
  path
}

#[test]
fn a_shell_records_the_react_it_vendors_in_its_contract() {
  let dir = app(&[("routes/page.tsx", PAGE)]);
  vendor_react(&dir, "19.3.1");
  let built = build(&dir, &Options::default()).unwrap();
  let (_, contract) = built.files.iter().find(|(n, _)| n == "generated/shell.json").expect("a shell writes its contract");
  let json: serde_json::Value = serde_json::from_str(contract).unwrap();
  assert_eq!(json["frameworks"]["react"], "19.3.1");
  assert_eq!(json["frameworks"]["react-dom"], "19.3.1");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_site_takes_the_react_it_renders_under_from_its_shell() {
  let dir = app(&[("routes/page.tsx", PAGE)]);
  std::fs::remove_dir_all(dir.join("vendor")).unwrap();
  let shell = shell_json(&dir, r#","frameworks":{"react":"19.3.1","react-dom":"19.3.1"}"#);
  let built = build(&dir, &site_against(shell)).expect("the shell says which React it serves, so the site vendors none");
  assert_eq!(built.manifest.frameworks.get("react").map(String::as_str), Some("19.3.1"));
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_site_whose_shell_does_not_say_which_react_it_serves_is_refused() {
  let dir = app(&[("routes/page.tsx", PAGE)]);
  std::fs::remove_dir_all(dir.join("vendor")).unwrap();
  let shell = shell_json(&dir, "");
  match build(&dir, &site_against(shell)) {
    Err(BuildError::FrameworkShellUnrecorded { package, contract, version, .. }) => {
      assert_eq!(package, "react");
      assert!(contract.contains("shell.json"), "{contract}");
      assert_eq!(version, snapfire_fsr_cli::direction::REACT);
    }
    Ok(_) => panic!("a site built against a contract naming no React version"),
    Err(other) => panic!("{other}"),
  }
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_site_takes_a_framework_its_shell_pins_over_its_own_copy() {
  let dir = app(&[("routes/page.tsx", PAGE)]);
  vendor_react(&dir, "19.3.1");
  let path = shell_json(&dir, r#","frameworks":{"react":"18.3.1","react-dom":"18.3.1"}"#);
  let built = build(&dir, &site_against(path)).expect("a site builds under its shell's React");
  assert_eq!(built.manifest.frameworks.get("react").map(String::as_str), Some("18.3.1"));
  assert!(built.report.shadowed.contains(&("react".to_owned(), "19.3.1".to_owned(), "18.3.1".to_owned())), "{:?}", built.report.shadowed);
  assert!(built.report.to_string().contains("the site's own react@19.3.1 is unused"), "{}", built.report);
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_site_vendoring_the_react_its_shell_serves_builds() {
  let dir = app(&[("routes/page.tsx", PAGE)]);
  let shell = shell_json(&dir, r#","frameworks":{"react":"18.3.1","react-dom":"18.3.1"}"#);
  let built = build(&dir, &site_against(shell)).expect("the site and the shell agree");
  assert_eq!(built.manifest.frameworks.get("react").map(String::as_str), Some("18.3.1"));
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_site_mapping_a_framework_specifier_away_from_its_shell_is_refused() {
  let dir = app(&[("routes/page.tsx", PAGE)]);
  std::fs::remove_dir_all(dir.join("vendor")).unwrap();
  let shell = shell_json(&dir, r#","frameworks":{"react":"18.3.1","react-dom":"18.3.1"}"#);
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{"@snapfire/fsr/client/react":"/r","react":"/billing/static/js/vendor/react/react.bundle.mjs","react-dom/client":"/d"}}"#).unwrap();
  match build(&dir, &site_against(shell)) {
    Err(BuildError::ShellUrl { specifier, found, want, .. }) => {
      assert_eq!(specifier, "react");
      assert_eq!(found, "/billing/static/js/vendor/react/react.bundle.mjs");
      assert_eq!(want, "/r");
    }
    Ok(_) => panic!("a site mapping react away from its shell built"),
    Err(other) => panic!("{other}"),
  }
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_shell_contract_recording_no_react_dom_is_refused() {
  let dir = app(&[("routes/page.tsx", PAGE)]);
  std::fs::remove_dir_all(dir.join("vendor")).unwrap();
  let shell = shell_json(&dir, r#","frameworks":{"react":"18.3.1"}"#);
  match build(&dir, &site_against(shell)) {
    Err(BuildError::FrameworkShellUnrecorded { package, specifier, .. }) => {
      assert_eq!(package, "react-dom");
      assert_eq!(specifier, "react-dom/client");
    }
    Ok(_) => panic!("a site built against a contract naming no react-dom version"),
    Err(other) => panic!("{other}"),
  }
  std::fs::remove_dir_all(&dir).unwrap();
}

const GRID: &str = "export default function Grid({ rows, title }: { rows: number[]; title: string }) {\n  return <><b>{title}</b>{rows.length}</>;\n}\n";

#[test]
fn a_custom_element_with_a_template_under_elements_is_marked_where_it_is_placed() {
  let page = "export default function Page({ rows }: { rows: number[] }) {\n  return <x-grid title=\"t\" rows={rows}>light</x-grid>;\n}\n";
  let dir = app(&[("routes/page.tsx", page), ("elements/x-grid.tsx", GRID)]);
  let built = build(&dir, &Options::default()).unwrap();
  let text = built.manifest.to_sexpr();
  assert!(tokens(&text).contains("$shadow") && text.contains("elements/x-grid.tsx#default"), "{text}");
  let template = built.manifest.components.iter().find(|c| c.module == "elements/x-grid.tsx#default").expect("the template is lowered");
  assert_eq!(template.body.owner, snapfire_fsr_ir::Owner::Fsr, "an element template is static");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_element_template_with_a_handler_is_refused() {
  let dir = app(&[("routes/page.tsx", PAGE), ("elements/x-grid.tsx", HANDLED)]);
  match fails(&dir) {
    BuildError::ElementTemplate { module, .. } => assert_eq!(module, "elements/x-grid.tsx#default"),
    other => panic!("{other}"),
  }
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_element_template_not_named_for_a_tag_is_refused() {
  let dir = app(&[("routes/page.tsx", PAGE), ("elements/Grid.tsx", GRID)]);
  match fails(&dir) {
    BuildError::ElementName { file } => assert_eq!(file, "Grid.tsx"),
    other => panic!("{other}"),
  }
  std::fs::remove_dir_all(&dir).unwrap();
}

const PLACES_BOX: &str = "export default function Page() {\n  return <x-box>light</x-box>;\n}\n";

fn lowered_box(template: &str) -> (snapfire_fsr_ir::Component, String) {
  let dir = app(&[("routes/page.tsx", PLACES_BOX), ("elements/x-box.tsx", template)]);
  let built = build(&dir, &Options::default()).unwrap();
  std::fs::remove_dir_all(&dir).unwrap();
  let component = built.manifest.components.iter().find(|c| c.module == "elements/x-box.tsx#default").expect("the template is lowered").body.clone();
  (component, built.manifest.to_sexpr())
}

#[test]
fn an_element_template_rooted_in_a_shadow_template_declares_its_shadow_root() {
  let (component, plan) = lowered_box("export default function Box({ title }: { title: string }) {\n  return <template shadowrootmode=\"closed\" shadowrootdelegatesfocus><p>{title}</p></template>;\n}\n");
  assert_eq!(component.shadow, Some(ShadowRoot { mode: ShadowMode::Closed, delegates_focus: true, clonable: false, serializable: false }));
  assert!(!format!("{:?}", component.render).contains("\"template\""), "the root template is the record and not markup: {:?}", component.render);
  assert!(plan.contains("(shadow closed delegatesfocus)"), "{plan}");
}

#[test]
fn an_element_template_is_lowered_without_hoisting() {
  let page = "export default function Page({ rows }: { rows: number[] }) {\n  return <x-grid title=\"t\" rows={rows}>light</x-grid>;\n}\n";
  let dir = app(&[("routes/page.tsx", page), ("elements/x-grid.tsx", GRID)]);
  let built = build(&dir, &Options::default()).unwrap();
  std::fs::remove_dir_all(&dir).unwrap();
  let template = &built.manifest.components.iter().find(|c| c.module == "elements/x-grid.tsx#default").expect("the template is lowered").body;
  let lowered = format!("{:?}", template.render);
  assert!(!lowered.contains("$chunk") && !lowered.contains("Hoist"), "{lowered}");
  assert!(!built.report.hoisted.iter().any(|h| h.module == "elements/x-grid.tsx#default"), "{:?}", built.report.hoisted);
}

#[test]
fn a_shadow_template_deeper_in_an_element_template_is_markup() {
  let (component, _) = lowered_box("export default function Box() {\n  return <div><inner-box><template shadowrootmode=\"open\"><p>in</p></template></inner-box></div>;\n}\n");
  assert_eq!(component.shadow, None);
  assert!(format!("{:?}", component.render).contains("\"template\""), "{:?}", component.render);
}

#[test]
fn an_element_template_whose_root_template_cannot_be_the_shadow_root_is_refused() {
  for (root, says) in [
    ("<template><p>in</p></template>", "has no `shadowrootmode`"),
    ("<template shadowrootmode={mode}><p>in</p></template>", "`shadowrootmode` on its root `<template>` is not the string"),
    ("<template shadowrootmode=\"closed\" id=\"box\"><p>in</p></template>", "`id` on its root `<template>` would be lost"),
    ("<><template shadowrootmode=\"open\"><p>in</p></template><p>beside</p></>", "shares the root with other nodes"),
    ("mode === \"closed\" ? <template shadowrootmode=\"closed\"><p>in</p></template> : <p>in</p>", "or sits in a branch"),
  ] {
    let template = format!("export default function Box({{ mode }}: {{ mode: \"open\" | \"closed\" }}) {{\n  return {root};\n}}\n");
    let dir = app(&[("routes/page.tsx", PLACES_BOX), ("elements/x-box.tsx", &template)]);
    match fails(&dir) {
      BuildError::ElementTemplate { module, reason } => {
        assert_eq!(module, "elements/x-box.tsx#default");
        assert!(reason.contains(says), "{root}: {reason}");
      }
      other => panic!("{root}: {other}"),
    }
    std::fs::remove_dir_all(&dir).unwrap();
  }
}

#[test]
fn an_actions_file_in_a_directory_with_no_page_is_refused_by_directory() {
  let action = "import { action } from \"@snapfire/fsr/host\";\nexport const ping = action(async () => {\n  return 1;\n});\n";
  for (dir, beside) in [("routes/admin", None), ("routes/api", Some(("routes/api/route.ts", "export function GET() {\n  return { ok: true };\n}\n")))] {
    let actions = format!("{dir}/actions.ts");
    let mut files = vec![("routes/page.tsx", PAGE), (actions.as_str(), action)];
    files.extend(beside);
    let app_dir = app(&files);
    let err = fails(&app_dir);
    assert!(err.to_string().contains("holds `actions.ts` but no `page.tsx`"), "{err}");
    match err {
      BuildError::ActionsWithoutPage(path) => assert!(path.ends_with(dir), "{}", path.display()),
      other => panic!("{dir}: {other}"),
    }
    std::fs::remove_dir_all(&app_dir).unwrap();
  }
}

#[test]
fn each_element_template_types_its_tag_for_the_jsx_the_templates_are_read_as() {
  let dir = app(&[("routes/page.tsx", PLACES_BOX), ("elements/x-box.tsx", GRID)]);
  let declarations = |dir: &Path| build(dir, &Options::default()).unwrap().files.into_iter().find(|(name, _)| name == "generated/elements.d.ts").map(|(_, text)| text).expect("the build declares its element templates");
  let react = declarations(&dir);
  assert!(react.contains("import type Template0 from \"../elements/x-box\";"), "{react}");
  assert!(react.contains("declare module \"react\" {\n  namespace JSX {\n    interface IntrinsicElements {\n      [custom: `${string}-${string}`]: Omit<Host, Taken> & Loose;\n      \"x-box\": Placed<typeof Template0>;\n"), "{react}");
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{}}"#).unwrap();
  std::fs::remove_file(dir.join("vendor/.fsr-vendor.json")).unwrap();
  let dialect = declarations(&dir);
  assert!(dialect.contains("type Host = Attributes;"), "{dialect}");
  assert!(dialect.contains("declare module \"@snapfire/fsr/template\" {\n  interface ElementTemplates {\n    \"x-box\": Placed<typeof Template0>;\n"), "{dialect}");
  assert!(!dialect.contains("react"), "{dialect}");
  std::fs::remove_file(dir.join("elements/x-box.tsx")).unwrap();
  assert!(declarations(&dir).ends_with("\n\nexport {};\n"), "a dialect app with no template declares nothing");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_tag_with_no_template_leaves_unchecked_only_the_attributes_some_template_redefines() {
  let dir = app(&[("routes/page.tsx", PLACES_BOX), ("elements/x-box.tsx", GRID), ("elements/x-row.tsx", "export default function Row({ hidden }: { hidden: number }) {\n  return <p>{hidden}</p>;\n}\n")]);
  let declarations = |dir: &Path| build(dir, &Options::default()).unwrap().files.into_iter().find(|(name, _)| name == "generated/elements.d.ts").map(|(_, text)| text).unwrap();
  let two = declarations(&dir);
  assert!(two.contains("type Taken = keyof Props<typeof Template0> | keyof Props<typeof Template1>;\n"), "{two}");
  assert!(two.contains("[custom: `${string}-${string}`]: Omit<Host, Taken> & Loose;\n      \"x-box\": Placed<typeof Template0>;\n      \"x-row\": Placed<typeof Template1>;\n"), "{two}");
  std::fs::remove_file(dir.join("elements/x-box.tsx")).unwrap();
  std::fs::remove_file(dir.join("elements/x-row.tsx")).unwrap();
  let none = declarations(&dir);
  assert!(none.contains("type Taken = never;\n"), "{none}");
  assert!(none.contains("[custom: `${string}-${string}`]: Omit<Host, Taken> & Loose;\n      install: Host & { manifest?: string } & Loose;\n    }"), "{none}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_vue_island_registers_through_the_vue_adapter_without_react_in_the_map() {
  let page = placing("Chart.vue");
  let dir = app(&[("routes/page.tsx", &page), ("src/ui/Chart.vue", "<template><p /></template>\n")]);
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{"@snapfire/fsr/client/vue":"/v","vue":"/v"}}"#).unwrap();
  std::fs::write(dir.join("vendor/.fsr-vendor.json"), r#"{"packages":{"vue":{"version":"3.5.44"}}}"#).unwrap();
  let built = build(&dir, &Options::default()).unwrap();
  let islands = built.files.iter().find(|(name, _)| name == "generated/islands.ts").map(|(_, text)| text.clone()).unwrap();
  assert!(islands.contains("const vue = () => import(\"@snapfire/fsr/client/vue\").then((m) => ({ mount: m.vueMounter, patch: m.vuePatcher, unmount: m.vueUnmounter }));"), "{islands}");
  assert!(islands.contains("registerDeferredIsland(\"src/ui/Chart.vue#default\""), "{islands}");
  assert!(!islands.contains("@snapfire/fsr/client/react"), "a page with no React island imports no React adapter: {islands}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_svelte_island_whose_adapter_the_import_map_does_not_name_is_refused_with_the_direction() {
  let page = placing("Chart.svelte");
  let dir = app(&[("routes/page.tsx", &page), ("src/ui/Chart.svelte", "<p>chart</p>\n")]);
  match fails(&dir) {
    BuildError::IslandImports { module, adapter, remedy, .. } => {
      assert_eq!(module, "src/ui/Chart.svelte#default");
      assert_eq!(adapter, "@snapfire/fsr/client/svelte");
      assert!(remedy.contains("`fsr use <app dir> svelte` writes it"), "{remedy}");
    }
    other => panic!("{other}"),
  }
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_modules_a_svelte_island_imports_reach_the_browser_whether_or_not_it_lowers() {
  let page = placing("Chart.svelte");
  let lowered = "<script lang=\"ts\">\n  import { count } from \"@src/store\";\n  import { held } from \"./held.svelte.js\";\n  let n: number = count + held.n;\n</script>\n\n<p>{n}</p>\n";
  let refused = "<script lang=\"ts\">\n  import { count } from \"@src/store\";\n  import { held } from \"./held.svelte.js\";\n  let n: number = count + held.n;\n</script>\n\n<svelte:head><title>{n}</title></svelte:head><p>{n}</p>\n";
  for (chart, lowers) in [(lowered, true), (refused, false)] {
    let dir = app(&[
      ("routes/page.tsx", &page),
      ("src/ui/Chart.svelte", chart),
      ("src/ui/held.svelte.ts", "export const held = $state({ n: 1 });\n"),
      ("src/store.ts", "export const count = 2;\n"),
    ]);
    std::fs::write(dir.join("importmap.json"), r#"{"imports":{"@snapfire/fsr/client/svelte":"/s","svelte":"/s","svelte/":"/s/"}}"#).unwrap();
    std::fs::write(dir.join("vendor/.fsr-vendor.json"), r#"{"packages":{"svelte":{"version":"5.57.2"}}}"#).unwrap();
    let built = build(&dir, &Options::default()).unwrap();
    let config = built.files.iter().find(|(name, _)| name == "tsconfig.build.json").map(|(_, text)| text.clone()).unwrap();
    assert!(config.contains("\"src/store.ts\""), "{config}");
    assert!(config.contains("\"src/ui/held.svelte.ts\""), "{config}");
    let row = built.report.components.iter().find(|(module, _, _)| module == "src/ui/Chart.svelte#default").cloned();
    match lowers {
      true => assert_eq!(row.map(|(_, how, detail)| (how, detail)), Some(("lowered".to_owned(), "svelte".to_owned())), "{}", built.report),
      false => {
        let why: Vec<&str> = built.report.foreign.iter().filter(|cause| cause.pages.iter().any(|(module, _)| module == "src/ui/Chart.svelte#default")).map(|cause| cause.message.as_str()).collect();
        assert!(why.iter().any(|message| message.contains("<svelte:head>")), "{why:?}");
      }
    }
    std::fs::remove_dir_all(&dir).unwrap();
  }
}

#[test]
fn an_island_no_framework_claims_is_refused() {
  let page = placing("Chart.astro");
  let dir = app(&[("routes/page.tsx", &page), ("src/ui/Chart.astro", "<p>chart</p>\n")]);
  match fails(&dir) {
    BuildError::UnknownComponent { module } => assert_eq!(module, "src/ui/Chart.astro#default"),
    other => panic!("{other}"),
  }
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_island_whose_adapter_the_import_map_cannot_supply_is_refused_by_name() {
  let dir = app(&[("routes/page.tsx", HANDLED)]);
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{"react":"/r"}}"#).unwrap();
  assert_eq!(fails(&dir).to_string(), "`routes/page.island0.tsx#default` mounts through `@snapfire/fsr/client/react`, but the import map does not name `react-dom/client`; `fsr use <app dir> react` writes it");
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{"react":"/r","react-dom/":"/d/"}}"#).unwrap();
  build(&dir, &Options::default()).expect("a trailing-slash key covers the specifier beneath it");
  std::fs::remove_file(dir.join("importmap.json")).unwrap();
  build(&dir, &Options::default()).expect("an app with no import map has nothing to check against");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_page_calling_the_desktop_module_builds_with_the_call_in_the_browser() {
  let page = "import { openExternal } from \"@snapfire/fsr/desktop\";\nexport default function Page() {\n  return <button onClick={() => void openExternal(\"https://example.com\")}>open</button>;\n}\n";
  let dir = app(&[("routes/page.tsx", page)]);
  let built = build(&dir, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
  let island = built.files.iter().find(|(name, _)| name.ends_with(".island0.tsx")).map(|(_, text)| text.clone()).unwrap_or_else(|| panic!("{}", built.report));
  assert!(island.contains("@snapfire/fsr/desktop") && island.contains("openExternal"), "{island}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_adapter_the_host_serves_need_not_be_in_the_apps_import_map() {
  let project = app(&[]);
  let dir = project.join("app");
  std::fs::create_dir_all(dir.join("routes")).unwrap();
  std::fs::write(dir.join("routes/page.tsx"), HANDLED).unwrap();
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{"react":"/r","react-dom/client":"/d"}}"#).unwrap();
  vendor_react(&dir, "18.3.1");
  build(&dir, &Options::default()).expect("the host adds `@snapfire/fsr/client/react` to the map it serves");
  std::fs::create_dir_all(project.join("config")).unwrap();
  std::fs::write(project.join("config/fsr.common.toml"), "[[static]]\nroute = \"/static/js/fsr\"\ndir = \"client\"\n").unwrap();
  assert_eq!(fails(&dir).to_string(), "`routes/page.island0.tsx#default` mounts through `@snapfire/fsr/client/react`, but the import map does not name `@snapfire/fsr/client/react`; `fsr use <app dir> react` writes it");
  std::fs::remove_dir_all(&project).unwrap();
}

#[test]
fn a_site_is_checked_against_the_shells_import_map_as_well_as_its_own() {
  let dir = app(&[("routes/page.tsx", HANDLED)]);
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{}}"#).unwrap();
  let shell = dir.join("shell.json");
  std::fs::write(&shell, r#"{"version":1,"imports":{"@snapfire/fsr/client/react":"/r","react":"/r","react-dom/client":"/d"}}"#).unwrap();
  let mut options = Options::default();
  options.site = Some(snapfire_fsr_cli::SiteOptions::new("billing".to_owned(), "/billing".to_owned()).shell(Some(shell)));
  build(&dir, &options).expect("the shell serves React, so the site need not");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_layouts_slots_directory_is_a_parallel_segment_beside_its_page() {
  let dir = app(&[
    ("routes/layout.tsx", LAYOUT),
    ("routes/index/page.tsx", PAGE),
    ("routes/slots/feed/page.tsx", "export default function Feed() {\n  return <ul>feed</ul>;\n}\n"),
    ("routes/slots/feed/page.loader.ts", "export async function load() {\n  return { items: [] };\n}\n"),
    ("routes/slots/feed/loading.tsx", "export default function Loading() {\n  return <p>soon</p>;\n}\n"),
  ]);
  let built = build(&dir, &Options::default()).unwrap();
  assert!(built.report.slots.contains(&("layout.feed".to_owned(), "routes/slots/feed/page.tsx#default".to_owned())), "{}", built.report);
  let plan = plan_of(&dir);
  let layout = &plan.routes[0].plan.children[0].node;
  assert_eq!(layout.module, "routes/layout.tsx#default");
  assert_eq!(layout.children[0].slot, "content");
  assert_eq!(layout.children[1].slot, "feed");
  let feed = &layout.children[1].node;
  assert_eq!(feed.source.as_deref(), Some("layout.feed"));
  assert!(feed.deferred);
  assert_eq!(feed.fallback.as_deref(), Some("routes/slots/feed/loading.tsx#default"));
  let ids: Vec<u32> = [&plan.routes[0].plan, layout, &layout.children[0].node, feed].iter().map(|n| n.id).collect();
  assert_eq!(ids, vec![0, 1, 2, 3], "ids run in tree order");
  assert!(built.files.iter().any(|(name, text)| name == "generated/client.ts" && text.contains("export type LayoutFeedProps")), "the slot's props type is generated");
  assert!(built.report.verbose().to_string().contains("slots     layout.feed"), "{}", built.report);
  std::fs::remove_dir_all(&dir).unwrap();
}

/// REQUESTS 11.133.
#[test]
fn an_intercept_leaves_out_the_layouts_between_its_slot_and_its_page() {
  let dir = app(&[
    ("routes/layout.tsx", LAYOUT),
    ("routes/index/page.tsx", PAGE),
    ("routes/photo/layout.tsx", "export default function Section({ children }: { children: unknown }) {\n  return <section>{children}</section>;\n}\n"),
    ("routes/photo/[id]/page.tsx", PAGE),
    ("routes/photo/[id]/page.modal.tsx", "export default function Modal() {\n  return <dialog>photo</dialog>;\n}\n"),
  ]);
  build(&dir, &Options::default()).unwrap();
  let plan = plan_of(&dir);
  let route = plan.routes.iter().find(|r| r.pattern == "/photo/{id}").unwrap();
  let root = &route.plan.children[0].node;
  assert_eq!(root.children.iter().find(|c| c.slot == "content").unwrap().node.module, "routes/photo/layout.tsx#default", "the page is wrapped by its section's layout");
  let intercept = &plan.intercepts[0];
  let root = &intercept.plan.children[0].node;
  assert_eq!(root.module, "routes/layout.tsx#default");
  assert_eq!(root.children.len(), 1);
  assert_eq!((root.children[0].slot.as_str(), root.children[0].node.module.as_str()), ("modal", "routes/photo/[id]/page.modal.tsx#default"), "the variant sits in the slot with no section layout around it");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_page_slot_variant_is_an_intercept_under_the_layout_declaring_the_slot() {
  let dir = app(&[
    ("routes/layout.tsx", LAYOUT),
    ("routes/index/page.tsx", PAGE),
    ("routes/slots/feed/page.tsx", "export default function Feed() {\n  return <ul>feed</ul>;\n}\n"),
    ("routes/photo/[id]/page.tsx", PAGE),
    ("routes/photo/[id]/page.modal.tsx", "export default function Modal() {\n  return <dialog>photo</dialog>;\n}\n"),
    ("routes/photo/[id]/loading.tsx", "export default function Loading() {\n  return <p>page soon</p>;\n}\n"),
    ("routes/photo/[id]/loading.modal.tsx", "export default function Loading() {\n  return <p>modal soon</p>;\n}\n"),
  ]);
  let built = build(&dir, &Options::default()).unwrap();
  assert!(built.report.intercepts.contains(&("/photo/{id} into modal".to_owned(), "routes/photo/[id]/page.modal.tsx#default".to_owned())), "{}", built.report);
  let plan = plan_of(&dir);
  assert_eq!(plan.intercepts.len(), 1);
  let intercept = &plan.intercepts[0];
  assert_eq!(intercept.pattern, "/photo/{id}");
  let layout = &intercept.plan.children[0].node;
  assert_eq!(layout.module, "routes/layout.tsx#default");
  assert_eq!(layout.keep, ["content", "feed", "drawer"], "the page and the other slots stay as the browser has them");
  assert_eq!(layout.children.len(), 1);
  assert_eq!(layout.children[0].slot, "modal");
  let variant = &layout.children[0].node;
  assert_eq!(variant.module, "routes/photo/[id]/page.modal.tsx#default");
  assert!(variant.deferred);
  assert_eq!(variant.fallback.as_deref(), Some("routes/photo/[id]/loading.modal.tsx#default"), "a variant streams behind its own loading module, not the page's");
  let route = plan.routes.iter().find(|r| r.pattern == "/photo/{id}").unwrap();
  assert_eq!(route.plan.children[0].node.children[0].node.fallback.as_deref(), Some("routes/photo/[id]/loading.tsx#default"));
  let islands = built.files.iter().find(|(name, _)| name == "generated/islands.ts").map(|(_, text)| text.clone()).unwrap();
  assert!(!islands.contains("page.modal") && !islands.contains("loading.modal"), "a variant with no state is static, so nothing registers it: {islands}");
  assert!(built.report.components.iter().any(|(module, owner, detail)| module == "routes/photo/[id]/page.modal.tsx#default" && owner == "lowered" && detail == "static"), "{}", built.report);
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_build_writes_the_configuration_schema_an_editor_validates_app_toml_against() {
  let dir = app(&[("routes/page.tsx", PAGE)]);
  let built = build(&dir, &Options::default()).unwrap();
  let text = built.files.iter().find(|(name, _)| name == "generated/config.schema.json").map(|(_, text)| text.clone()).expect("written");
  let schema: serde_json::Value = serde_json::from_str(&text).unwrap();
  assert_eq!(schema, snapfire_fsr_host::config::config_schema());
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn route_files_written_in_javascript_are_read_like_their_typescript_forms() {
  let dir = app(&[
    ("routes/layout.jsx", "export default function Layout({ children }) {\n  return <main>{children}</main>;\n}\n"),
    ("routes/page.jsx", PAGE),
    ("routes/error.js", "export default function Failed({ error }) {\n  return <p>{error}</p>;\n}\n"),
    ("routes/not-found.jsx", "export default function Missing() {\n  return <p>missing</p>;\n}\n"),
    ("routes/about/page.js", PAGE),
    ("routes/about/loading.jsx", "export default function Loading() {\n  return <p>soon</p>;\n}\n"),
  ]);
  let built = build(&dir, &Options::default()).unwrap();
  let patterns: Vec<&str> = built.report.routes.iter().map(|(p, _)| p.as_str()).collect();
  assert_eq!(patterns, ["/", "/about"], "{}", built.report);
  let plan = plan_of(&dir);
  let about = plan.routes.iter().find(|r| r.pattern == "/about").unwrap();
  let layout = &about.plan.children[0].node;
  assert_eq!(layout.module, "routes/layout.jsx#default");
  assert_eq!(layout.children[0].node.module, "routes/about/page.js#default");
  assert_eq!(layout.children[0].node.fallback.as_deref(), Some("routes/about/loading.jsx#default"));
  let text = plan.to_sexpr();
  assert!(text.contains("routes/error.js#default"), "{text}");
  assert!(text.contains("routes/not-found.jsx#default"), "{text}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_loader_exporting_meta_without_load_titles_its_route_and_loads_nothing() {
  let dir = app(&[
    ("routes/layout.tsx", "export default function Layout({ children }: { children: unknown }) {\n  return <main>{children as any}</main>;\n}\n"),
    ("routes/layout.loader.ts", "export const meta = () => ({ title: \"Acme\" });\n"),
    ("routes/about/page.tsx", PAGE),
    ("routes/about/page.loader.ts", "export const meta = () => ({ title: \"About\", description: \"Who we are\" });\n"),
  ]);
  let built = build(&dir, &Options::default()).unwrap();
  let about = built.manifest.sources.iter().find(|s| s.module.as_deref() == Some("routes/about/page.loader.ts")).expect("a source for the page loader");
  assert!(about.meta.is_some());
  let layout = built.manifest.sources.iter().find(|s| s.module.as_deref() == Some("routes/layout.loader.ts")).expect("a source for the layout loader");
  assert!(layout.meta.is_some());
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_loader_exporting_neither_load_nor_anything_of_its_data_is_refused() {
  let dir = app(&[("routes/page.tsx", PAGE), ("routes/page.loader.ts", "export async function loda() {\n  return {};\n}\n")]);
  assert!(fails(&dir).to_string().contains("no exported `load`"));
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_page_written_in_both_typescript_and_javascript_is_refused_naming_both() {
  let dir = app(&[("routes/page.tsx", PAGE), ("routes/page.jsx", PAGE)]);
  match fails(&dir) {
    BuildError::PageAndTemplate { first, second, .. } => assert_eq!((first.as_str(), second.as_str()), ("page.tsx", "page.jsx")),
    other => panic!("{other}"),
  }
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_layout_declared_tree_is_refused() {
  let dir = app(&[
    (
      "routes/layout.tsx",
      "import { tree } from \"@snapfire/fsr/client/react\";\nfunction Layout({ children }: { children: unknown }) {\n  return <main>{children}</main>;\n}\nexport default tree(Layout);\n",
    ),
    ("routes/page.tsx", PAGE),
  ]);
  let error = fails(&dir).to_string();
  assert!(error.contains("routes/layout.tsx") && error.contains("`tree(...)` is gone"), "{error}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_handler_in_a_page_moves_into_an_island_and_a_component_placed_as_an_island_is_registered_whatever_it_holds() {
  let dir = app(&[
    (
      "routes/index/page.tsx",
      "import { Island } from \"@snapfire/fsr/client/react\";\nimport { Tips } from \"../../src/ui/Tips\";\nexport default function Page() {\n  async function go(): Promise<void> {}\n  return <div><button onClick={() => void go()}>go</button><Island when=\"idle\"><Tips /></Island></div>;\n}\n",
    ),
    ("src/ui/Tips.tsx", "export function Tips() {\n  return <details><summary>tips</summary></details>;\n}\n"),
  ]);
  let built = build(&dir, &Options::default()).unwrap();
  let islands = built.files.iter().find(|(name, _)| name == "generated/islands.ts").map(|(_, text)| text.clone()).unwrap();
  assert!(islands.contains("registerDeferredIsland(\"routes/index/page.island0.tsx#default\""), "a handler the lowerer cannot lower is still the browser's to run: {islands}");
  assert!(islands.contains("registerDeferredIsland(\"src/ui/Tips.tsx#Tips\""), "the page placed it as an island, so it mounts though it holds nothing: {islands}");
  assert!(built.report.components.iter().any(|(module, _, detail)| module == "routes/index/page.tsx#default" && detail == "static"), "the page is composition: {}", built.report);
  assert!(!built.report.components.iter().any(|(module, _, detail)| module == "src/ui/Tips.tsx#Tips" && detail == "static"), "{}", built.report);
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn slots_and_variants_out_of_place_are_refused() {
  let stray = app(&[("routes/index/page.tsx", PAGE), ("routes/slots/feed/page.tsx", PAGE)]);
  assert!(matches!(fails(&stray), BuildError::SlotsWithoutLayout(_)));

  let empty = app(&[("routes/layout.tsx", LAYOUT), ("routes/index/page.tsx", PAGE), ("routes/slots/feed/page.loader.ts", "export async function load() {\n  return {};\n}\n")]);
  assert!(matches!(fails(&empty), BuildError::SlotWithoutPage(_)));

  let nested = app(&[("routes/layout.tsx", LAYOUT), ("routes/index/page.tsx", PAGE), ("routes/slots/feed/page.tsx", PAGE), ("routes/slots/feed/more/page.tsx", PAGE)]);
  assert!(matches!(fails(&nested), BuildError::SlotRoute(_)));

  let undeclared = app(&[("routes/layout.tsx", LAYOUT), ("routes/index/page.tsx", PAGE), ("routes/photo/page.tsx", PAGE), ("routes/photo/page.panel.tsx", PAGE)]);
  assert!(matches!(fails(&undeclared), BuildError::SlotUndeclared { slot, .. } if slot == "panel"));

  for dir in [stray, empty, nested, undeclared] {
    std::fs::remove_dir_all(&dir).unwrap();
  }
}

#[test]
fn a_route_may_carry_a_variant_per_slot() {
  let dir = app(&[("routes/layout.tsx", LAYOUT), ("routes/index/page.tsx", PAGE), ("routes/photo/page.tsx", PAGE), ("routes/photo/page.modal.tsx", PAGE), ("routes/photo/page.drawer.tsx", PAGE)]);
  let built = build(&dir, &Options::default()).unwrap();
  assert_eq!(built.report.intercepts.iter().map(|(a, _)| a.as_str()).collect::<Vec<_>>(), vec!["/photo into drawer", "/photo into modal"], "one entry per variant, in file order");
  let plan = plan_of(&dir);
  let slots: Vec<String> = plan.intercepts.iter().map(|e| e.plan.children[0].node.children[0].slot.clone()).collect();
  assert_eq!(slots, vec!["drawer", "modal"]);
  assert_eq!(plan.intercepts[0].plan.children[0].node.keep, ["content", "modal"], "the other variant's slot is kept, and `feed` is no slot without a slots/ directory");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_loaders_store_export_lowers_beside_its_meta() {
  let dir = app(&[
    ("routes/layout.tsx", LAYOUT),
    (
      "routes/layout.loader.ts",
      "export async function load() {\n  return { count: 2 };\n}\nexport const meta = ({ data }: { data: { count: number } }) => ({ title: `${data.count} in the cart` });\nexport const store = ({ data }: { data: { count: number } }) => ({ \"cart/count\": data.count });\n",
    ),
    ("routes/index/page.tsx", PAGE),
  ]);
  let plan = plan_of(&dir);
  let layout = plan.sources.iter().find(|s| s.id == "layout").expect("the layout is a source");
  assert!(layout.meta.is_some(), "{layout:?}");
  let store = layout.store.as_deref().unwrap_or_default();
  let first = match store.first() {
    Some(snapfire_fsr_ir::Stmt::Return(snapfire_fsr_ir::Expr::Object(entries))) => entries.first(),
    _ => None,
  };
  assert!(matches!(first, Some(snapfire_fsr_ir::Entry::Field(name, _)) if name == "cart/count"), "{layout:?}");
}

#[test]
fn a_page_loaders_paths_export_lowers_on_a_route_with_a_parameter_and_nowhere_else() {
  let dir = app(&[
    ("routes/layout.tsx", LAYOUT),
    ("routes/index/page.tsx", PAGE),
    ("routes/blog/[slug]/page.tsx", PAGE),
    (
      "routes/blog/[slug]/page.loader.ts",
      "import type { Ctx } from \"@snapfire/fsr/host\";\nexport async function load({ params }: Ctx<\"/blog/{slug}\">) {\n  return { slug: params.slug };\n}\nexport const paths = () => [{ slug: \"hello\" }, { slug: \"world\" }];\n",
    ),
  ]);
  let plan = plan_of(&dir);
  let post = plan.sources.iter().find(|s| s.id == "blog.$slug").expect("the post is a source");
  use snapfire_fsr_ir::{Entry, Expr, Lit, Stmt};
  let first = match post.paths.as_deref().unwrap_or_default().first() {
    Some(Stmt::Return(Expr::Array(items))) => match items.first() {
      Some(Entry::Item(Expr::Object(fields))) => fields.first(),
      _ => None,
    },
    _ => None,
  };
  assert!(matches!(first, Some(Entry::Field(name, Expr::Lit(Lit::Str(value)))) if name == "slug" && value == "hello"), "{post:?}");
  std::fs::remove_dir_all(&dir).unwrap();

  let dir = app(&[
    ("routes/layout.tsx", LAYOUT),
    ("routes/index/page.tsx", PAGE),
    ("routes/index/page.loader.ts", "export async function load() {\n  return { n: 1 };\n}\nexport const paths = () => [{}];\n"),
  ]);
  let err = build(&dir, &Options::default()).err().expect("refused");
  assert!(matches!(err, BuildError::PathsWithoutParameter { ref pattern, .. } if pattern == "/index"), "{err}");
  std::fs::remove_dir_all(&dir).unwrap();

  let dir = app(&[
    ("routes/layout.tsx", LAYOUT),
    ("routes/layout.loader.ts", "export async function load() {\n  return { n: 1 };\n}\nexport const paths = () => [{}];\n"),
    ("routes/index/page.tsx", PAGE),
  ]);
  let err = build(&dir, &Options::default()).err().expect("refused");
  assert!(matches!(err, BuildError::PathsOffPage(ref module) if module == "routes/layout.loader.ts"), "{err}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_graphql_document_under_clients_is_a_contract_a_loader_calls() {
  let dir = app(&[
    ("routes/layout.tsx", LAYOUT),
    ("routes/[slug]/page.tsx", "import type { SlugProps } from \"@generated/client\";\nexport default function Page({ post }: SlugProps) {\n  return <h1>{post.post?.title}</h1>;\n}\n"),
    ("routes/[slug]/page.loader.ts", "import type { Ctx } from \"@snapfire/fsr/host\";\nexport async function load({ params, services }: Ctx<\"/{slug}\">) {\n  return { post: await services.cms.postBySlug({ slug: params.slug }) };\n}\n"),
    ("clients/cms.graphql", "type Query {\n  post(slug: String!): Post\n}\n\ntype Post {\n  title: String!\n}\n\nquery PostBySlug($slug: String!) {\n  post(slug: $slug) {\n    title\n  }\n}\n"),
  ]);
  let built = build(&dir, &Options::default()).unwrap();
  assert!(built.contract.method("cms", "postBySlug").is_some(), "{:?}", built.contract.services.keys().collect::<Vec<_>>());
  let file = |name: &str| built.files.iter().find(|(n, _)| n == name).map(|(_, t)| t.clone()).unwrap();
  assert!(file("generated/services.d.ts").contains("postBySlug(args: { slug: string; }): Promise<PostBySlugQuery>;"), "{}", file("generated/services.d.ts"));
  assert!(file("generated/contracts/cms.json").contains("PostBySlugQueryPost"));
  assert!(built.report.services.iter().any(|(s, d)| s == "cms" && d == "clients/cms.graphql"), "{:?}", built.report.services);
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_site_build_prefixes_every_id_and_puts_every_pattern_under_its_prefix() {
  let dir = app(&[
    ("routes/layout.tsx", LAYOUT),
    ("routes/page.tsx", "import { useState } from \"react\";\nimport { TipList } from \"../src/Tips\";\nexport default function Page() {\n  const [open, setOpen] = useState(false);\n  return <section><button onClick={() => setOpen(!open)}>{open ? \"hide\" : \"show\"}</button><div><TipList /></div></section>;\n}\n"),
    ("routes/page.loader.ts", "import type { Ctx } from \"@snapfire/fsr/host\";\nexport async function load(ctx: Ctx<\"/\">) {\n  return { items: await ctx.services.ledger.list({}) };\n}\n"),
    ("routes/actions.ts", "import { action } from \"@snapfire/fsr/host\";\nimport type { ActionCtx } from \"@snapfire/fsr/host\";\nimport type { Add } from \"../schemas/inputs\";\nexport const add = action(async ({ input }: ActionCtx<Add>) => {\n  return input.n;\n});\n"),
    ("schemas/inputs.ts", "export interface Add {\n  n: number;\n}\n"),
    ("routes/api/ping/route.ts", "import type { Ctx } from \"@snapfire/fsr/host\";\nexport async function GET(ctx: Ctx) {\n  return { ok: true, locale: ctx.locale };\n}\n"),
    ("src/Tips.tsx", "import { money } from \"./money\";\nexport function TipList({ cents = 5 }: { cents?: number }) {\n  return <ul>{money(cents)}</ul>;\n}\n"),
    ("src/money.ts", "export function money(cents: number): string {\n  return `$${cents}`;\n}\n"),
    ("clients/ledger.openapi.json", r##"{"openapi":"3.0.0","info":{"title":"ledger","version":"1"},"paths":{"/list":{"get":{"operationId":"list","responses":{"200":{"description":"ok","content":{"application/json":{"schema":{"type":"array","items":{"$ref":"#/components/schemas/Invoice"}}}}}}}}},"components":{"schemas":{"Invoice":{"type":"object","required":["id"],"properties":{"id":{"type":"integer","format":"int64"}}}}}}"##),
  ]);
  let mut options = Options::default();
  options.site = Some(snapfire_fsr_cli::SiteOptions::new("billing".to_owned(), "/billing".to_owned()).shell(None));
  let built = build(&dir, &options).unwrap();
  let manifest = &built.manifest;
  assert!(manifest.routes.iter().any(|r| r.pattern == "/billing/"), "{manifest:?}");
  assert!(manifest.handlers.iter().any(|h| h.pattern == "/billing/api/ping" && h.id == "billing:api.ping.GET"), "{manifest:?}");
  assert!(manifest.sources.iter().any(|s| s.id == "billing:$root"), "{manifest:?}");
  assert!(manifest.actions.iter().any(|a| a.id == "billing:$root.add"), "{manifest:?}");
  let plan = manifest.to_sexpr();
  let words = tokens(&plan);
  for expected in ["shell#document", "billing:routes/layout.tsx#default", "billing:ledger", "billing:src/Tips.tsx#TipList"] {
    assert!(words.contains(expected), "missing {expected} in {plan}\n{}", built.report);
  }
  assert!(built.contract.services.contains_key("billing:ledger") && built.contract.types.contains_key("billing:Invoice"), "{:?}", built.contract.services.keys().collect::<Vec<_>>());
  let file = |name: &str| built.files.iter().find(|(n, _)| n == name).map(|(_, t)| t.clone()).unwrap();
  let islands = file("generated/islands.ts");
  assert!(islands.contains("registerDeferredIsland(\"billing:routes/page.island0.tsx#default\", { loader: () => import(\"../routes/page.island0.js\")"), "{islands}");
  let client = file("generated/client.ts");
  assert!(client.contains("call(\"billing:$root.add\")") && client.contains("  $root: {"), "{client}");
  let declarations = file("generated/services.d.ts");
  assert!(declarations.contains("ledger") && !declarations.contains("billing:"), "the TypeScript surface keeps the unprefixed names: {declarations}");
  let fsr = file("generated/host.ts");
  assert!(fsr.contains("\"/\":") && !fsr.contains("/billing"), "route keys stay as written: {fsr}");
  let overlay = file(".fsr/bundle/src/Tips.tsx");
  assert!(overlay.contains("__sfUseHoisted(\"billing:src/Tips.tsx#TipList\")") && overlay.contains("__sfh.c(1, (__sfHtml) => <ul dangerouslySetInnerHTML={__sfHtml} />)"), "the reader keys under the prefixed module the host renders and the list is a proven subtree: {overlay}");
  assert_eq!(built.report.hoisted, vec![Hoisted { module: "billing:routes/page.tsx#default".to_owned(), subtrees: 1, ..Hoisted::default() }, Hoisted { module: "billing:src/Tips.tsx#TipList".to_owned(), subtrees: 1, ..Hoisted::default() }], "the page's div around the pure TipList is a subtree of its own and the list's read is carried by its markup: {}", built.report);
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_shell_emits_its_contract_and_a_site_built_against_it_gets_the_declarations() {
  let shell = app(&[
    ("routes/layout.tsx", LAYOUT),
    ("routes/layout.loader.ts", "export async function load() {\n  return { count: 2, who: \"norm\" };\n}\nexport const store = ({ data }: { data: { count: number; who: string } }) => ({ \"cart/count\": data.count, \"session/who\": data.who });\n"),
    ("routes/index/page.tsx", PAGE),
    ("importmap.json", r#"{"imports":{"react":"/static/js/vendor/react/react.bundle.mjs","@snapfire/fsr/client":"/static/js/fsr/index.js"}}"#),
  ]);
  let built = build(&shell, &Options::default()).unwrap();
  let (_, contract) = built.files.iter().find(|(n, _)| n == "generated/shell.json").expect("a shell writes its contract");
  let json: serde_json::Value = serde_json::from_str(contract).unwrap();
  assert_eq!(json["version"], 1);
  assert_eq!(json["store"]["cart/count"], "number");
  assert_eq!(json["store"]["session/who"], "string");
  assert_eq!(json["imports"]["react"], "/static/js/vendor/react/react.bundle.mjs");
  std::fs::create_dir_all(shell.join("generated")).unwrap();
  std::fs::write(shell.join("generated/shell.json"), contract).unwrap();

  let site = app(&[
    ("routes/index/page.tsx", PAGE),
    ("importmap.json", r#"{"imports":{"react":"/elsewhere/react.mjs","chart":"/billing/static/js/vendor/chart.mjs"}}"#),
  ]);
  let mut options = Options::default();
  options.site = Some(snapfire_fsr_cli::SiteOptions::new("billing".to_owned(), "/billing".to_owned()).shell(Some(shell.join("generated/shell.json"))));
  let built = build(&site, &options).unwrap();
  assert!(built.files.iter().all(|(n, _)| n != "generated/shell.json"), "a site emits no contract of its own");
  let (_, recorded) = built.files.iter().find(|(n, _)| n == snapfire_fsr_host::SHELL_BUILT_FILE).expect("a site records the contract it was built against");
  assert_eq!(serde_json::from_str::<serde_json::Value>(recorded).unwrap(), serde_json::from_str::<serde_json::Value>(contract).unwrap());
  let (_, declarations) = built.files.iter().find(|(n, _)| n == "generated/shell.d.ts").expect("a site gets the shell's declarations");
  assert!(declarations.contains("export interface ShellStore {\n  \"cart/count\": number;\n  \"session/who\": string;\n}"), "{declarations}");
  assert!(declarations.contains("export type ShellImport = \"@snapfire/fsr/client\" | \"react\";"), "{declarations}");
  let report = built.report.verbose().to_string();
  assert!(report.contains("shell     ") && report.contains("2 store keys, 2 imports") && report.contains("react mapped differently here"), "{report}");
  std::fs::remove_dir_all(&shell).unwrap();
  std::fs::remove_dir_all(&site).unwrap();
}

#[test]
fn a_route_and_its_parameterised_child_get_ids_of_their_own() {
  let dir = app(&[
    ("routes/agents/page.tsx", PAGE),
    ("routes/agents/page.loader.ts", "export async function load() {\n  return { list: 1 };\n}\n"),
    ("routes/agents/[id]/page.tsx", PAGE),
    ("routes/agents/[id]/page.loader.ts", "export async function load() {\n  return { one: 2 };\n}\n"),
    ("routes/docs/[...rest]/page.tsx", PAGE),
    ("routes/docs/[...rest]/page.loader.ts", "export async function load() {\n  return { path: \"x\" };\n}\n"),
  ]);
  let built = build(&dir, &Options::default()).unwrap();

  let sources: Vec<&str> = built.report.sources.iter().map(|(id, _)| id.as_str()).collect();
  assert!(sources.contains(&"agents") && sources.contains(&"agents.$id"), "{sources:?}");
  assert!(sources.contains(&"docs.$rest"), "a catch-all is a parameter like any other: {sources:?}");

  let client = &built.files.iter().find(|(name, _)| name == "generated/client.ts").unwrap().1;
  assert!(client.contains("export type AgentsProps = Loaded<typeof import(\"../routes/agents/page.loader\"), \"load\"> & HostProps;"), "{client}");
  assert!(client.contains("export type AgentsIdProps = Loaded<typeof import(\"../routes/agents/[id]/page.loader\"), \"load\"> & HostProps;"), "the marker is not part of the name: {client}");
}

#[test]
fn an_action_imports_redirect_from_the_module_it_imports_action_from() {
  let dir = app(&[
    ("routes/posts/page.tsx", PAGE),
    ("routes/posts/actions.ts", "import { action, redirect } from \"@snapfire/fsr/host\";\n\nexport const save = action(async () => {\n  redirect(\"/posts\");\n});\n"),
  ]);
  let built = build(&dir, &Options::default()).unwrap();
  let fsr = &built.files.iter().find(|(name, _)| name == "generated/host.ts").unwrap().1;
  assert!(fsr.contains("import { after, cached, env, fail, notice, redirect, taint } from \"@snapfire/fsr/authoring\";"), "{fsr}");
  assert!(fsr.contains("\nexport function action<"), "{fsr}");
  assert!(fsr.contains("\nexport { after, cached, env, fail, notice, redirect, taint };\n"), "{fsr}");
}

#[test]
fn a_page_and_a_layout_props_type_carries_what_the_host_gives_every_page() {
  let dir = app(&[
    ("routes/layout.tsx", PAGE),
    ("routes/layout.loader.ts", "export async function load() {\n  return { site: \"x\" };\n}\n"),
    ("routes/posts/[id]/page.tsx", PAGE),
    ("routes/posts/[id]/page.loader.ts", "export async function load() {\n  return { one: 2 };\n}\n"),
    ("routes/about/page.tsx", PAGE),
  ]);
  let built = build(&dir, &Options::default()).unwrap();
  let client = &built.files.iter().find(|(name, _)| name == "generated/client.ts").unwrap().1;
  assert!(
    client.contains("export interface HostProps {\n  params?: Record<string, string>;\n  locale?: string;\n  identity?: { subject: string; claims: Record<string, unknown> };\n  csp_nonce?: string;\n  csrf_token?: string;\n  action_failure?: { kind: string; message: string; fields?: Record<string, string | string[]> };\n  action_notice?: string;\n}\n"),
    "{client}"
  );
  assert!(client.contains("export type PostsIdProps = Loaded<typeof import(\"../routes/posts/[id]/page.loader\"), \"load\"> & HostProps;"), "{client}");
  assert!(client.contains("export type AboutProps = {} & HostProps;"), "{client}");
  assert!(client.contains("export type LayoutProps = Loaded<typeof import(\"../routes/layout.loader\"), \"load\"> & HostProps;"), "{client}");
}

#[test]
fn a_directory_named_after_the_parameter_beside_it_is_refused_on_the_type_name() {
  let dir = app(&[("routes/agents/page.tsx", PAGE), ("routes/agents/x/page.tsx", PAGE), ("routes/agents/[x]/page.tsx", PAGE)]);
  match fails(&dir) {
    BuildError::ClaimedId { kind, id, first, second } => {
      assert_eq!(kind, "props type");
      assert_eq!(id, "AgentsXProps");
      assert!([first.as_str(), second.as_str()] == ["agents.x", "agents.$x"], "the ids differ; the name the marker is dropped from does not: {first} and {second}");
    }
    other => panic!("{other}"),
  }
}

#[test]
fn two_rows_claiming_one_id_are_refused_by_name() {
  let dir = app(&[
    ("routes/layout.tsx", LAYOUT),
    ("routes/index/page.tsx", PAGE),
    ("routes/slots/promo/page.tsx", PAGE),
    ("routes/slots/promo/page.loader.ts", "export async function load() {\n  return { a: 1 };\n}\n"),
    ("routes/layout/promo/page.tsx", PAGE),
    ("routes/layout/promo/page.loader.ts", "export async function load() {\n  return { b: 2 };\n}\n"),
  ]);
  match fails(&dir) {
    BuildError::ClaimedId { kind, id, first, second } => {
      assert_eq!(kind, "source");
      assert_eq!(id, "layout.promo", "a slot under the root layout and a route at `layout/promo` derive the same id");
      assert!(first.contains("promo") && second.contains("promo"), "{first} and {second}");
    }
    other => panic!("{other}"),
  }
}

#[test]
fn an_island_in_server_mode_needs_no_framework_in_the_map_and_has_no_registry_entry() {
  let page = "import { Island } from \"@snapfire/fsr/client/react\";\nimport { Widget } from \"../../src/Widget\";\nexport default function Page() {\n  return <Island mode=\"server\"><Widget /></Island>;\n}\n";
  let dir = app(&[
    ("routes/index/page.tsx", page),
    ("src/Widget.tsx", "import { useState } from \"react\";\nexport function Widget() {\n  const [n, setN] = useState(0);\n  return <button onClick={() => setN(n + 1)}>{n}</button>;\n}\n"),
  ]);
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{"@snapfire/fsr/client":"/c"}}"#).unwrap();
  std::fs::write(dir.join("vendor/.fsr-vendor.json"), r#"{"packages":{}}"#).unwrap();
  let built = build(&dir, &Options::default()).unwrap();
  let islands = built.files.iter().find(|(name, _)| name == "generated/islands.ts").map(|(_, text)| text.clone()).unwrap();
  assert!(!islands.contains("src/Widget.tsx#Widget"), "the server renders every step, so nothing mounts it: {islands}");
  assert!(!islands.contains("@snapfire/fsr/client/react"), "{islands}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_module_placed_in_server_mode_and_as_a_browser_island_is_refused() {
  let page = "import { Island } from \"@snapfire/fsr/client/react\";\nimport { Widget } from \"../../src/Widget\";\nexport default function Page() {\n  return <div><Island mode=\"server\"><Widget /></Island><Island><Widget /></Island></div>;\n}\n";
  let dir = app(&[
    ("routes/index/page.tsx", page),
    ("src/Widget.tsx", "import { useState } from \"react\";\nexport function Widget() {\n  const [n, setN] = useState(0);\n  return <button onClick={() => setN(n + 1)}>{n}</button>;\n}\n"),
  ]);
  let err = fails(&dir).to_string();
  assert!(err.contains("src/Widget.tsx#Widget") && err.contains("has one owner"), "{err}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_island_in_server_mode_is_refused_over_a_handler_it_passes_a_child_that_did_not_lower() {
  let page = "import { Island } from \"@snapfire/fsr/client/react\";\nimport { Widget } from \"../../src/Widget\";\nexport default function Page() {\n  return <Island mode=\"server\"><Widget /></Island>;\n}\n";
  let dir = app(&[
    ("routes/layout.tsx", LAYOUT),
    ("routes/index/page.tsx", page),
    ("src/Widget.tsx", "import { useState } from \"react\";\nimport { Pill } from \"./Pill\";\nexport function Widget() {\n  const [n, setN] = useState(0);\n  return <Pill n={n} press={() => alert(n)} />;\n}\n"),
    ("src/Pill.tsx", "export function Pill({ n, press }: { n: number; press: () => void }) {\n  return <button onClick={press}>{n}</button>;\n}\n"),
  ]);
  let err = match build(&dir, &Options::default()) {
    Err(e) => e.to_string(),
    Ok(_) => panic!("built"),
  };
  assert!(err.contains("`src/Widget.tsx#Widget` cannot be an island in server mode") && err.contains("a handler did not lower") && err.contains("a call to `alert`"), "{err}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_island_in_server_mode_is_refused_over_a_handler_that_did_not_lower_or_an_impure_component_inside() {
  let page = "import { Island } from \"@snapfire/fsr/client/react\";\nimport { Widget } from \"../../src/Widget\";\nexport default function Page() {\n  return <Island mode=\"server\"><Widget /></Island>;\n}\n";
  let shouting = app(&[
    ("routes/layout.tsx", LAYOUT),
    ("routes/index/page.tsx", page),
    ("src/Widget.tsx", "import { useState } from \"react\";\nexport function Widget() {\n  const [n, setN] = useState(0);\n  return <button onClick={() => alert(n)}>{n}</button>;\n}\n"),
  ]);
  let err = match build(&shouting, &Options::default()) {
    Err(e) => e.to_string(),
    Ok(_) => panic!("built"),
  };
  assert!(err.contains("`src/Widget.tsx#Widget` cannot be an island in server mode") && err.contains("a handler did not lower") && err.contains("a call to `alert`"), "{err}");
  std::fs::remove_dir_all(&shouting).unwrap();

  // A handler that closes over what the markup bound: the browser would keep
  // it in the closure, the host has no such name when the step runs.
  let captured = app(&[
    ("routes/layout.tsx", LAYOUT),
    ("routes/index/page.tsx", page),
    (
      "src/Widget.tsx",
      "import { useState } from \"react\";\nexport function Widget({ rows }: { rows: number[] }) {\n  const [n, setN] = useState(0);\n  return <ul>{rows.map((row) => <li key={row}><button onClick={() => setN(row)}>{n}</button></li>)}</ul>;\n}\n",
    ),
  ]);
  let err = match build(&captured, &Options::default()) {
    Err(e) => e.to_string(),
    Ok(_) => panic!("built"),
  };
  assert!(
    err.contains("`src/Widget.tsx#Widget` cannot be an island in server mode") && err.contains("handler 0 reads `row`") && err.contains("read it from `e.target`"),
    "{err}"
  );
  std::fs::remove_dir_all(&captured).unwrap();

  let nested = app(&[
    ("routes/layout.tsx", LAYOUT),
    ("routes/index/page.tsx", page),
    ("src/Widget.tsx", "import { useState } from \"react\";\nimport { Inner } from \"./Inner\";\nexport function Widget() {\n  const [n, setN] = useState(0);\n  return <div><button onClick={() => setN(n + 1)}>{n}</button><Inner /></div>;\n}\n"),
    ("src/Inner.tsx", "import { useState } from \"react\";\nexport function Inner() {\n  const [x, setX] = useState(0);\n  return <i onClick={() => setX(x + 1)}>{x}</i>;\n}\n"),
  ]);
  let built = build(&nested, &Options::default()).unwrap();
  assert_eq!(built.report.islands, vec![("src/Widget.tsx#Widget".to_owned(), 2)], "a component inside the island holds state and handlers of its own, counted with the island's: {}", built.report);
  std::fs::remove_dir_all(&nested).unwrap();

  let nested_unlowered = app(&[
    ("routes/layout.tsx", LAYOUT),
    ("routes/index/page.tsx", page),
    ("src/Widget.tsx", "import { useState } from \"react\";\nimport { Inner } from \"./Inner\";\nexport function Widget() {\n  const [n, setN] = useState(0);\n  return <div><button onClick={() => setN(n + 1)}>{n}</button><Inner /></div>;\n}\n"),
    ("src/Inner.tsx", "import { useState } from \"react\";\nexport function Inner() {\n  const [x, setX] = useState(0);\n  return <i onClick={() => alert(x)}>{x}</i>;\n}\n"),
  ]);
  let err = match build(&nested_unlowered, &Options::default()) {
    Err(e) => e.to_string(),
    Ok(_) => panic!("built"),
  };
  assert!(err.contains("a handler of `src/Inner.tsx#Inner` inside it did not lower") && err.contains("`alert`"), "{err}");
  std::fs::remove_dir_all(&nested_unlowered).unwrap();

  let fine = app(&[
    ("routes/layout.tsx", LAYOUT),
    ("routes/index/page.tsx", page),
    ("src/Widget.tsx", "import { useState } from \"react\";\nimport { Inner } from \"./Inner\";\nexport function Widget() {\n  const [n, setN] = useState(0);\n  return <div><button onClick={() => setN(n + 1)}>{n}</button><Inner n={n} /></div>;\n}\n"),
    ("src/Inner.tsx", "export function Inner({ n }: { n: number }) {\n  return <i>{n * 2}</i>;\n}\n"),
  ]);
  let built = build(&fine, &Options::default()).unwrap();
  assert_eq!(built.report.islands, vec![("src/Widget.tsx#Widget".to_owned(), 1)], "{}", built.report);
  assert!(built.report.verbose().to_string().contains("islands   src/Widget.tsx#Widget              server      1 handler"), "{}", built.report);
  std::fs::remove_dir_all(&fine).unwrap();
}

#[test]
fn a_vue_island_in_server_mode_answers_its_handlers_or_is_refused_over_one_that_did_not_lower() {
  let page = "import { Island } from \"@snapfire/fsr/client/react\";\nimport Counter from \"../../src/Counter.vue\";\nexport default function Page() {\n  return <Island mode=\"server\"><Counter /></Island>;\n}\n";
  let counter = |handler: &str| format!("<script setup lang=\"ts\">\nimport {{ ref }} from \"vue\";\nconst n = ref(0);\nfunction bump(by: number) {{\n  n.value += by;\n}}\n</script>\n\n<template>\n  <div><button class=\"one\" @click=\"n++\">{{{{ n }}}}</button><button class=\"two\" {handler}>more</button></div>\n</template>\n");
  let answered = app(&[("routes/layout.tsx", LAYOUT), ("routes/index/page.tsx", page), ("src/Counter.vue", &counter("@click=\"bump(2)\""))]);
  let built = build(&answered, &Options::default()).unwrap();
  assert_eq!(built.report.islands, vec![("src/Counter.vue#default".to_owned(), 2)], "{}", built.report);
  std::fs::remove_dir_all(&answered).unwrap();

  let keyed = app(&[("routes/layout.tsx", LAYOUT), ("routes/index/page.tsx", page), ("src/Counter.vue", &counter("@keyup.enter=\"bump(2)\""))]);
  let err = match build(&keyed, &Options::default()) {
    Err(e) => e.to_string(),
    Ok(_) => panic!("built"),
  };
  assert!(err.contains("`src/Counter.vue#default` cannot be an island in server mode") && err.contains("a handler did not lower") && err.contains("`.enter` on `@keyup`"), "{err}");
  std::fs::remove_dir_all(&keyed).unwrap();
}

#[test]
fn a_typed_vue_component_s_props_are_declared_where_the_editor_tsconfig_finds_them_first() {
  let page = "import { Island } from \"@snapfire/fsr/client/react\";\nimport Card from \"../../src/Card.vue\";\nexport default function Page() {\n  return <Island mode=\"server\"><Card title=\"t\" /></Island>;\n}\n";
  let card = "<script setup lang=\"ts\">\ndefineProps<{ title: string }>();\n</script>\n\n<template>\n  <p>{{ title }}</p>\n</template>\n";
  let dir = app(&[("routes/layout.tsx", LAYOUT), ("routes/index/page.tsx", page), ("src/Card.vue", card)]);
  let built = build(&dir, &Options::default()).unwrap();
  let file = |name: &str| built.files.iter().find(|(path, _)| path == name).map(|(_, text)| text.clone());
  let declared = file("generated/vue/src/Card.d.vue.ts").expect("the declaration is written");
  assert!(declared.contains("(props: ({ title: string }) & { children?: unknown }) => any"), "{declared}");
  let tsconfig = file("tsconfig.json").unwrap();
  assert!(tsconfig.contains("\"allowArbitraryExtensions\": true") && tsconfig.contains("\"rootDirs\": [\".\", \"./generated/vue\"]") && tsconfig.contains("\"@src/*\": [\"./src/*\", \"./generated/vue/src/*\"]"), "{tsconfig}");
  assert!(!file("tsconfig.build.json").unwrap().contains("rootDirs"), "the compile reads no declarations");
  std::fs::remove_dir_all(&dir).unwrap();

  let untyped = app(&[("routes/layout.tsx", LAYOUT), ("routes/index/page.tsx", page), ("src/Card.vue", "<script setup>\ndefineProps({ title: String });\n</script>\n\n<template>\n  <p>{{ title }}</p>\n</template>\n")]);
  let built = build(&untyped, &Options::default()).unwrap();
  assert!(!built.files.iter().any(|(path, _)| path.starts_with("generated/vue/")), "nothing to declare");
  assert!(!built.files.iter().find(|(path, _)| path == "tsconfig.json").unwrap().1.contains("rootDirs"));
  std::fs::remove_dir_all(&untyped).unwrap();
}

/// A step renders the island with nothing on the slot stack, so a slot in its
/// markup comes back empty and the patch removes whatever filled it.
#[test]
fn an_island_in_server_mode_is_refused_over_a_slot_it_renders() {
  let page = "import { Island } from \"@snapfire/fsr/client/react\";\nimport { Widget } from \"../../src/Widget\";\nexport default function Page() {\n  return <Island mode=\"server\"><Widget><b>held</b></Widget></Island>;\n}\n";
  let slotted = app(&[
    ("routes/layout.tsx", LAYOUT),
    ("routes/index/page.tsx", page),
    ("src/Widget.tsx", "import { useState } from \"react\";\nexport function Widget({ children }: { children: unknown }) {\n  const [n, setN] = useState(0);\n  return <div><button onClick={() => setN(n + 1)}>{n}</button>{children}</div>;\n}\n"),
  ]);
  let err = match build(&slotted, &Options::default()) {
    Err(e) => e.to_string(),
    Ok(_) => panic!("built"),
  };
  assert!(err.contains("`src/Widget.tsx#Widget` cannot be an island in server mode") && err.contains("renders `children`, which a step would drop"), "{err}");
  std::fs::remove_dir_all(&slotted).unwrap();
}

#[test]
fn a_loader_reads_the_navigations_own_request_as_the_address() {
  let dir = app(&[
    ("routes/layout.tsx", LAYOUT),
    ("routes/layout.loader.ts", "import type { Ctx } from \"@generated/client\";\nexport async function load({ address }: Ctx) {\n  return { peeked: address ? address.params.id : null };\n}\n"),
    ("routes/index/page.tsx", "export default function Page() {\n  return <p>hi</p>;\n}\n"),
  ]);
  let built = build(&dir, &Options::default()).unwrap();
  let file = |name: &str| built.files.iter().find(|(n, _)| n == name).map(|(_, t)| t.clone()).unwrap();
  assert!(file("generated/plan.sexp").contains("(address)"), "{}", file("generated/plan.sexp"));
  let ctx = file("generated/host.ts");
  assert_eq!((ctx.matches("export interface Address {").count(), ctx.matches("  address: Address | null;").count()), (1, 1), "{ctx}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_handler_the_browser_runs_as_written_is_a_browser_row() {
  let page = "export default function Page() {\n  return <button onClick={() => window.alert(\"hi\")}>hi</button>;\n}\n";
  let dir = app(&[("routes/layout.tsx", LAYOUT), ("routes/index/page.tsx", page)]);
  let built = build(&dir, &Options::default()).unwrap();
  assert_eq!(built.report.browser.len(), 1, "{}", built.report);
  let (module, site) = &built.report.browser[0];
  assert_eq!(module, "routes/index/page.island0.tsx#default", "the handler moved into the island beside the page");
  assert!(site.starts_with("routes/index/page.island0.tsx:") && site.contains("`.alert()` in a handler"), "{site}");
  assert!(built.report.to_string().contains("browser   routes/index/page.island0.tsx#default"), "{}", built.report);
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn extensions_under_ext_are_reported_and_a_render_path_body_member_or_an_unlowerable_export_fails_the_build() {
  let page = "import { text } from \"@snapfire/fsr/client\";\nimport { weight } from \"@ext/fmt\";\nimport { useState } from \"react\";\nexport default function Page({ grams }: { grams: number }) {\n  const [n, setN] = useState(1);\n  return <p onClick={() => setN(n + 1)} title={weight(grams)}>{text.truncate(String(n * grams), 8)}</p>;\n}\n";
  let fine = app(&[
    ("routes/layout.tsx", LAYOUT),
    ("routes/index/page.tsx", page),
    ("routes/index/page.loader.ts", "import { weight } from \"@ext/fmt\";\nexport async function load() {\n  return { grams: 1500, label: weight(1500), at: Date.now() };\n}\n"),
    ("ext/fmt.ts", "import { native } from \"@snapfire/fsr\";\nexport function weight(grams: number): string {\n  return `${new Intl.NumberFormat(undefined).format(grams / 1000)} kg`;\n}\nexport const pretty = native(\"fmt.pretty\", (n: number) => String(n));\nexport const stamp = native<() => string>(\"fmt.stamp\");\n"),
  ]);
  let built = build(&fine, &Options::default()).unwrap();
  assert_eq!(
    built.report.extensions,
    vec![("ext/fmt.ts#weight".to_owned(), "lowered".to_owned()), ("ext/fmt.ts#pretty".to_owned(), "native render".to_owned()), ("ext/fmt.ts#stamp".to_owned(), "native body".to_owned())]
  );
  assert_eq!(built.report.browser.len(), 1, "{}", built.report);
  assert_eq!(built.report.browser[0].0, "routes/index/page.island0.tsx#default", "the state and its handler moved into the island: {}", built.report);
  assert!(built.report.browser[0].1.starts_with("routes/index/page.island0.tsx:"), "{}", built.report);
  assert_eq!(built.report.hoisted, vec![Hoisted { module: "routes/index/page.island0.tsx#default".to_owned(), values: 1, ..Hoisted::default() }, Hoisted { module: "routes/index/page.tsx#default".to_owned(), keyed: 1, ..Hoisted::default() }], "{}", built.report);
  let text = built.report.verbose().to_string();
  assert!(text.contains("extensions ext/fmt.ts#weight      lowered") && text.contains("browser   routes/index/page.island0.tsx#default"), "{text}");
  let page_row = text.lines().skip_while(|l| !l.starts_with("hoisted")).find(|l| l.split_whitespace().any(|w| w == "routes/index/page.tsx#default")).expect("a hoisted row for the page");
  assert!(page_row.trim_end().ends_with("routes/index/page.tsx#default      1 keyed placement"), "DEFECTS 1.168: the row names what the rewrite holds: {page_row:?}");
  let plan = built.manifest.to_sexpr();
  let words = tokens(&plan);
  assert!(words.contains("ext") && words.contains("intl") && words.contains("time"), "{plan}");
  std::fs::remove_dir_all(&fine).unwrap();

  let reach = app(&[("routes/layout.tsx", LAYOUT), ("routes/index/page.tsx", "import { id } from \"@snapfire/fsr/host\";\nexport default function Page() {\n  return <p>{id.new()}</p>;\n}\n")]);
  let err = fails(&reach).to_string();
  assert!(err.contains("routes/index/page.tsx:3:14: `id.new` from `@snapfire/fsr/host` in code the browser also runs"), "{err}");
  std::fs::remove_dir_all(&reach).unwrap();

  let unlowerable = app(&[("routes/layout.tsx", LAYOUT), ("routes/index/page.tsx", PAGE), ("ext/bad.ts", "export function stamp(): string {\n  return String(Object.create({ a: 1 }));\n}\n")]);
  let err = fails(&unlowerable).to_string();
  assert!(err.contains("ext/bad.ts:2:") && err.contains("must lower"), "{err}");
  std::fs::remove_dir_all(&unlowerable).unwrap();
}

#[cfg(feature = "tera")]
#[test]
fn a_page_tera_is_a_route_the_plan_names_and_nothing_lowers() {
  let dir = app(&[
    ("routes/layout.tsx", LAYOUT),
    ("routes/index/page.tsx", PAGE),
    ("routes/board/page.tera", "<h1>{{ title }}</h1>\n"),
    ("routes/board/page.loader.ts", "export async function load() {\n  return { title: \"Board\" };\n}\n"),
    ("routes/board/actions.ts", "import { action } from \"@snapfire/fsr/host\";\nexport const poke = action(async () => 1);\n"),
    ("routes/wall/layout.tera", "<section>{{ slot(name=\"content\") }}{{ island(module=\"src/Tips.tsx#TipList\", props=dict(cents=7), when=\"visible\") }}</section>\n"),
    ("routes/wall/page.tsx", PAGE),
    ("src/Tips.tsx", "import { useState } from \"react\";\nexport function TipList({ cents = 5 }: { cents?: number }) {\n  const [n, setN] = useState(cents);\n  return <button onClick={() => setN(n + 1)}>{n}</button>;\n}\n"),
  ]);
  let built = build(&dir, &Options::default()).unwrap();
  let plan = plan_of(&dir);
  let board = plan.routes.iter().find(|r| r.pattern == "/board").expect("the template is a route");
  let leaf = &board.plan.children[0].node.children[0].node;
  assert_eq!(leaf.module, "routes/board/page.tera#default", "{board:?}");
  assert_eq!(leaf.source.as_deref(), Some("board"));
  assert!(plan.components.iter().all(|c| !c.module.ends_with(".tera#default")), "no component is lowered for a template");
  assert!(plan.actions.iter().any(|a| a.id == "board.poke"), "actions beside a template page lower as beside a page.tsx");
  let wall = plan.routes.iter().find(|r| r.pattern == "/wall").unwrap();
  assert_eq!(wall.plan.children[0].node.children[0].node.module, "routes/wall/layout.tera#default", "a template layout wraps its pages");
  let report = built.report.verbose().to_string();
  assert!(report.contains("routes/board/page.tera#default") && report.contains("template"), "{report}");
  let islands = built.files.iter().find(|(name, _)| name == "generated/islands.ts").map(|(_, text)| text.clone()).expect("the islands registry is written");
  assert!(!islands.contains(".tera"), "a template is never bundled: {islands}");
  assert!(islands.contains("src/Tips.tsx"), "an island a template places is registered: {islands}");
  assert!(plan.components.iter().any(|c| c.module == "src/Tips.tsx#TipList"), "and lowered");
  std::fs::remove_dir_all(&dir).unwrap();

  let dir = app(&[
    ("routes/layout.tsx", LAYOUT),
    ("routes/index/page.tsx", PAGE),
    ("routes/board/page.tera", "<p>x</p>\n{{ island(module=which) }}\n"),
  ]);
  let err = build(&dir, &Options::default()).err().expect("refused");
  assert!(matches!(err, BuildError::TemplateIsland { line: 2, .. }), "{err}");
  std::fs::remove_dir_all(&dir).unwrap();

  let dir = app(&[
    ("routes/layout.tsx", LAYOUT),
    ("routes/index/page.tsx", PAGE),
    ("routes/index/page.tera", "<p>two</p>\n"),
  ]);
  let err = build(&dir, &Options::default()).err().expect("refused");
  assert!(matches!(err, BuildError::PageAndTemplate { ref first, ref second, .. } if first == "page.tsx" && second == "page.tera"), "{err}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(not(feature = "tera"))]
#[test]
fn a_page_tera_is_refused_by_an_fsr_built_without_the_feature() {
  let dir = app(&[("routes/layout.tsx", LAYOUT), ("routes/board/page.tera", "<h1>hi</h1>\n")]);
  let err = build(&dir, &Options::default()).err().expect("refused");
  assert!(matches!(err, BuildError::TemplateFeature(_)), "{err}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_island_takes_the_dialects_placements_from_its_own_framework() {
  const PAGE: &str = "import { useState } from \"react\";\nimport { Link } from \"@snapfire/fsr/template\";\nexport default function Page() {\n  const [n, set] = useState(0);\n  return <section><button onClick={() => set(n + 1)}>{n}</button><Link href=\"/\">home</Link></section>;\n}\n";
  let dir = app(&[("routes/page.tsx", PAGE)]);
  let built = build(&dir, &Options::default()).unwrap();
  let islands = built.files.iter().find(|(name, _)| name == "generated/islands.ts").map(|(_, text)| text.clone()).unwrap();
  assert!(islands.contains("registerDeferredIsland(\"routes/page.island0.tsx#default\"") && islands.contains("adapter: react }"), "{islands}");
  let island = built.files.iter().find(|(name, _)| name == ".fsr/bundle/routes/page.island0.tsx").map(|(_, text)| text.clone()).expect("the island's bundle copy");
  assert!(island.contains("import { Link } from \"@snapfire/fsr/client/react\";"), "{island}");
  assert!(!island.contains("@snapfire/fsr/template"), "the map need not serve the dialect for an island: {island}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_static_page_on_the_dialect_needs_no_template_line() {
  const PAGE: &str = "import { Link } from \"@snapfire/fsr/template\";\nexport default function Page() {\n  return <Link href=\"/\">home</Link>;\n}\n";
  let dir = app(&[("routes/page.tsx", PAGE)]);
  let built = build(&dir, &Options::default()).unwrap();
  assert!(built.report.components.iter().any(|(module, _, detail)| module == "routes/page.tsx#default" && detail == "static"), "{}", built.report);
  std::fs::remove_dir_all(&dir).unwrap();
}


#[test]
fn a_module_that_does_not_lower_travels_in_the_plan_with_its_cause() {
  let dir = app(&[
    ("routes/layout.tsx", LAYOUT),
    ("routes/index/page.tsx", "import { Stars } from \"../../src/ui/Stars\";\nexport default function Page() {\n  return <Stars />;\n}\n"),
    ("routes/other/page.tsx", "import { Stars } from \"../../src/ui/Stars\";\nexport default function Page() {\n  return <div><Stars /></div>;\n}\n"),
    ("src/ui/Stars.tsx", "export function Stars() {\n  return <p>{String(Object.create({ a: 1 }))}</p>;\n}\n"),
  ]);
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{"@snapfire/fsr/client/react":"/r","react":"/r","react-dom/client":"/d","@snapfire/fsr/client/jsx-runtime":"/j"}}"#).unwrap();
  let built = build(&dir, &Options::default()).unwrap();
  let cause = built.report.causes.iter().find(|c| c.at.starts_with("src/ui/Stars.tsx:")).unwrap_or_else(|| panic!("{}", built.report));
  let mut clients: Vec<(&str, &str, &str, Option<&str>)> = built.manifest.clients.iter().map(|c| (c.module.as_str(), c.at.as_str(), c.message.as_str(), c.hint.as_deref())).collect();
  clients.sort();
  assert_eq!(
    clients,
    vec![("src/ui/Stars.tsx#Stars", cause.at.as_str(), cause.message.as_str(), cause.hint.as_deref())],
    "the pages lower around the component, which travels alone"
  );
  let plan = built.files.iter().find(|(n, _)| n == "generated/plan.sexp").map(|(_, t)| t.clone()).unwrap();
  assert!(plan.contains("(client src/ui/Stars.tsx#Stars") && plan.contains(&format!("\"{}\"", cause.at)), "{plan}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_route_names_an_error_module_for_each_kind_it_declares() {
  let dir = app(&[
    ("routes/page.tsx", PAGE),
    ("routes/error.tsx", "export default function Failed() {\n  return <p>failed</p>;\n}\n"),
    ("routes/error.not-found.tsx", "export default function Missing() {\n  return <p>missing</p>;\n}\n"),
  ]);
  let plan = plan_of(&dir);
  let page = &plan.routes[0].plan.children[0].node;
  assert_eq!(page.error.as_deref(), Some("routes/error.tsx#default"));
  assert_eq!(page.error_kinds[0], ("not_found".to_owned(), "routes/error.not-found.tsx#default".to_owned()));
  let sexpr = build(&dir, &Options::default()).unwrap().manifest.to_sexpr();
  assert!(
    sexpr.contains("(error-kind not_found routes/error.not-found.tsx#default)"),
    "the kind survives the sexpr: {sexpr}"
  );
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_route_with_no_error_file_names_no_kinds() {
  let dir = app(&[("routes/page.tsx", PAGE)]);
  let plan = plan_of(&dir);
  let page = &plan.routes[0].plan.children[0].node;
  assert!(page.error.is_none(), "no error module: {page:?}");
  assert!(page.error_kinds.is_empty(), "and no kinds: {page:?}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn every_failure_kind_has_a_boundary_file_named_after_it() {
  let dir = app(&[
    ("routes/page.tsx", PAGE),
    ("routes/error.tsx", "export default function Failed() {\n  return <p>failed</p>;\n}\n"),
    ("routes/error.too-many-requests.tsx", "export default function Slow() {\n  return <p>slow</p>;\n}\n"),
    ("routes/error.forbidden.tsx", "export default function Denied() {\n  return <p>denied</p>;\n}\n"),
    ("routes/error.bad-gateway.ts", "export default function Upstream() {\n  return null;\n}\n"),
  ]);
  let plan = plan_of(&dir);
  let kinds = plan.routes[0].plan.children[0].node.error_kinds.clone();
  assert_eq!(
    kinds,
    [
      ("forbidden".to_owned(), "routes/error.forbidden.tsx#default".to_owned()),
      ("too_many_requests".to_owned(), "routes/error.too-many-requests.tsx#default".to_owned()),
      ("bad_gateway".to_owned(), "routes/error.bad-gateway.ts#default".to_owned()),
    ],
    "in status order, each file named by its kind with `-` for `_`"
  );
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_browser_and_the_declarations_name_every_failure_kind_the_server_has() {
  use snapfire_fsr_core::ext::FailureKind;
  let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
  let declarations = std::fs::read_to_string(root.join("embedded/authoring/index.d.ts")).unwrap();
  let actions = std::fs::read_to_string(root.join("../client/src/actions.ts")).unwrap();
  let start = declarations.find("export type FailureKind =").unwrap();
  let union = &declarations[start..start + declarations[start..].find(';').unwrap()];
  let declared: Vec<&str> = union.split('"').skip(1).step_by(2).collect();
  let all: Vec<&str> = FailureKind::ALL.iter().map(|k| k.as_str()).collect();
  assert_eq!(declared, all, "the `FailureKind` the authoring declarations export");
  for kind in FailureKind::ALL {
    let row = format!("[{}, \"{}\"]", kind.http_status(), kind.as_str());
    assert!(actions.contains(&row), "client/src/actions.ts reads {} as `{}`", kind.http_status(), kind.as_str());
  }
}

#[test]
fn a_routes_own_boundary_owns_every_kind() {
  let dir = app(&[
    ("routes/error.tsx", "export default function Failed() {\n  return <p>root</p>;\n}\n"),
    ("routes/error.not-found.tsx", "export default function Missing() {\n  return <p>root missing</p>;\n}\n"),
    ("routes/deep/page.tsx", PAGE),
    ("routes/deep/error.tsx", "export default function Failed() {\n  return <p>deep</p>;\n}\n"),
  ]);
  let plan = plan_of(&dir);
  let route = plan.routes.iter().find(|r| r.pattern == "/deep").unwrap();
  let page = &route.plan.children[0].node;
  assert_eq!(page.error.as_deref(), Some("routes/deep/error.tsx#default"));
  assert!(
    page.error_kinds.is_empty(),
    "the root's not-found does not pair with a route's own error page: {page:?}"
  );
  std::fs::remove_dir_all(&dir).unwrap();
}

const NO_REACT: &str = r#"{"imports":{"@snapfire/fsr/client/jsx-runtime":"/j"}}"#;

fn generated(built: &snapfire_fsr_cli::Built, name: &str) -> Option<String> {
  built.files.iter().find(|(file, _)| file == name).map(|(_, text)| text.clone())
}

#[test]
fn a_component_that_does_not_lower_is_a_component_of_the_apps_jsx_framework() {
  let page = "import { Clock } from \"../src/ui/Clock\";\nimport { Ticker } from \"../src/ui/Ticker\";\nexport default function Page() {\n  return <main><Clock /><Ticker /></main>;\n}\n";
  let dir = app(&[
    ("routes/page.tsx", page),
    ("src/ui/Clock.tsx", "export function Clock() {\n  return <p>{currentZone()}</p>;\n}\n"),
    ("src/ui/Ticker.tsx", "import { useEffect } from \"react\";\nexport function Ticker() {\n  return <p>{window.location.host}</p>;\n}\n"),
  ]);
  let built = build(&dir, &Options::default()).unwrap();
  assert!(built.report.components.iter().any(|(module, owner, detail)| module == "routes/page.tsx#default" && owner == "lowered" && detail == "static"), "the page lowers around them: {}", built.report);
  let islands = generated(&built, "generated/islands.ts").unwrap();
  assert!(islands.contains("registerDeferredIsland(\"src/ui/Clock.tsx#Clock\", { loader: () => import(\"../src/ui/Clock.js\").then((m) => m.Clock), adapter: react }"), "JSX that imports nothing is the app's framework's: {islands}");
  assert!(islands.contains("registerDeferredIsland(\"src/ui/Ticker.tsx#Ticker\", { loader: () => import(\"../src/ui/Ticker.js\").then((m) => m.Ticker), adapter: react }"), "{islands}");
  assert!(generated(&built, "tsconfig.build.json").unwrap().contains("\"jsxImportSource\": \"react\""));
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_island_registry_imports_no_framework_adapter_until_a_page_shows_an_island() {
  let statically = |islands: &str, module: &str| islands.lines().any(|line| line.starts_with("import ") && line.contains(&format!("\"{module}\"")));
  let page = "import { Clock } from \"../src/ui/Clock\";\nexport default function Page() {\n  return <main><Clock /></main>;\n}\n";
  let dir = app(&[("routes/page.tsx", page), ("src/ui/Clock.tsx", "export function Clock() {\n  return <p>{window.location.host}</p>;\n}\n")]);
  let islands = generated(&build(&dir, &Options::default()).unwrap(), "generated/islands.ts").unwrap();
  assert!(!statically(&islands, "@snapfire/fsr/client/react"), "{islands}");
  assert!(islands.contains("import(\"@snapfire/fsr/client/react\")"), "{islands}");
  std::fs::remove_dir_all(&dir).unwrap();

  let dir = app(&[("routes/page.tsx", &placing("Chart.vue")), ("src/ui/Chart.vue", "<template><p /></template>\n")]);
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{"@snapfire/fsr/client/vue":"/v","vue":"/v"}}"#).unwrap();
  std::fs::write(dir.join("vendor/.fsr-vendor.json"), r#"{"packages":{"vue":{"version":"3.5.44"}}}"#).unwrap();
  let islands = generated(&build(&dir, &Options::default()).unwrap(), "generated/islands.ts").unwrap();
  assert!(!statically(&islands, "@snapfire/fsr/client/vue"), "{islands}");
  assert!(islands.contains("import(\"@snapfire/fsr/client/vue\")"), "{islands}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_application_without_a_jsx_framework_refuses_a_component_that_does_not_lower() {
  let page = "import { Clock } from \"../src/ui/Clock\";\nexport default function Page() {\n  return <main><Clock /></main>;\n}\n";
  let dir = app(&[("routes/page.tsx", page), ("src/ui/Clock.tsx", "export function Clock() {\n  return <p>{currentZone()}</p>;\n}\n")]);
  std::fs::write(dir.join("importmap.json"), NO_REACT).unwrap();
  let error = fails(&dir).to_string();
  assert!(error.contains("`src/ui/Clock.tsx#Clock` does not lower (src/ui/Clock.tsx:2:14:") && error.contains("no JSX framework") && error.contains("Vue or Svelte component or a custom element"), "{error}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_page_whose_body_reads_what_only_a_browser_knows_lowers_around_a_react_island_and_is_refused_without_react() {
  let page = "export default function Venue() {\n  const zone = currentZone();\n  return <section><h2>venue</h2><p>{zone}</p></section>;\n}\n";
  let dir = app(&[("routes/page.tsx", page)]);
  let built = build(&dir, &Options::default()).unwrap();
  assert!(built.report.components.iter().any(|(module, owner, detail)| module == "routes/page.tsx#default" && owner == "lowered" && detail == "static"), "{}", built.report);
  assert!(built.report.extracted.iter().any(|(module, island, _)| module == "routes/page.tsx#default" && island == "routes/page.island0.tsx#default"), "{}", built.report);
  let islands = generated(&built, "generated/islands.ts").unwrap();
  assert!(islands.contains("registerDeferredIsland(\"routes/page.island0.tsx#default\", { loader: () => import(\"../routes/page.island0.js\").then((m) => m.default), adapter: react }"), "{islands}");
  std::fs::write(dir.join("importmap.json"), NO_REACT).unwrap();
  std::fs::remove_file(dir.join("vendor/.fsr-vendor.json")).unwrap();
  let error = fails(&dir).to_string();
  assert!(error.contains("routes/page.island0.tsx#default") && error.contains("no JSX framework"), "{error}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_island_takes_the_dialects_placements_from_its_own_framework_wherever_it_reaches() {
  let page = "import { Link } from \"@snapfire/fsr/template\";\nexport default function Venue() {\n  const zone = currentZone();\n  return <section><h2>venue</h2><p>{zone} <Link href=\"/\">home</Link></p></section>;\n}\n";
  let dir = app(&[("routes/page.tsx", page)]);
  let built = build(&dir, &Options::default()).unwrap();
  let island = generated(&built, ".fsr/bundle/routes/page.island0.tsx").expect("the island's bundle copy");
  assert!(island.contains("import { Link } from \"@snapfire/fsr/client/react\";"), "{island}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_page_whose_residue_no_island_can_hold_is_refused_with_that_residue() {
  let page = "import { Island } from \"@snapfire/fsr/template\";\nexport default function Page({ rooms }: { rooms: string[] }) {\n  return (\n    <main>\n      <Island define=\"@src/elements/room-count.ts\">\n        <room-count n={Object.create({ rooms }) ? 1 : 0}>rooms</room-count>\n      </Island>\n    </main>\n  );\n}\n";
  let dir = app(&[("routes/page.tsx", page), ("src/elements/room-count.ts", "customElements.define(\"room-count\", class extends HTMLElement {});\n")]);
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{"@snapfire/fsr/client/jsx-runtime":"/j"}}"#).unwrap();
  let error = fails(&dir).to_string();
  assert!(error.contains("routes/page.tsx:6:") && error.contains("`Object.create`"), "the residue that started it, not what the split left behind: {error}");
  std::fs::remove_dir_all(&dir).unwrap();
}

const PANEL_PAGE: &str = "import { Island } from \"@snapfire/fsr/template\";\nimport { Panel } from \"../src/ui/Panel\";\nexport default function Page() {\n  return <main><Island><Panel /></Island></main>;\n}\n";

const REACT_AND_VUE: &str = r#"{"imports":{"@snapfire/fsr/client/react":"/r","react":"/r","react-dom/client":"/d","@snapfire/fsr/client/vue":"/v","vue":"/v"}}"#;

fn panel_app(chart: &str) -> PathBuf {
  let dir = app(&[("routes/page.tsx", PANEL_PAGE), ("src/ui/Panel.tsx", &panel(chart)), ("src/ui/Chart.vue", "<template><p /></template>\n")]);
  std::fs::write(dir.join("importmap.json"), REACT_AND_VUE).unwrap();
  std::fs::write(dir.join("vendor/.fsr-vendor.json"), r#"{"packages":{"react":{"version":"18.3.1"},"react-dom":{"version":"18.3.1"},"vue":{"version":"3.5.44"}}}"#).unwrap();
  dir
}

fn panel(chart: &str) -> String {
  format!("import {{ useState }} from \"react\";\nimport Chart from \"./Chart.vue\";\nexport function Panel() {{\n  const [n, setN] = useState(0);\n  return <section><button onClick={{() => setN(n + 1)}}>{{n}}</button>{chart}</section>;\n}}\n")
}

#[test]
fn a_react_island_places_a_component_another_framework_mounts_through_foreign() {
  let dir = panel_app("<Chart label=\"x\" />");
  let built = build(&dir, &Options::default()).unwrap();
  let islands = generated(&built, "generated/islands.ts").unwrap();
  assert!(islands.contains("registerDeferredIsland(\"src/ui/Chart.vue#default\""), "the build registers what the island mounts by id: {islands}");
  let copy = generated(&built, ".fsr/bundle/src/ui/Panel.tsx").expect("the island's bundle copy");
  assert!(copy.contains("const Chart = __sfForeign(\"src/ui/Chart.vue#default\");") && !copy.contains("import Chart"), "{copy}");
  let panel = built.manifest.components.iter().find(|c| c.module == "src/ui/Panel.tsx#Panel").unwrap();
  let render = snapfire_fsr_ir::sexpr::print(&[snapfire_fsr_ir::sexpr::tmpl_to_sx(&panel.body.render)]);
  assert!(tokens(&render).contains("sf-s") && render.contains("data-sf-island") && !render.contains("Chart.vue"), "the server writes the empty region Mount fills: {render}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_component_another_framework_mounts_takes_no_children_from_a_react_island() {
  let dir = panel_app("<Chart label=\"x\"><b>y</b></Chart>");
  let error = fails(&dir).to_string();
  assert!(error.contains("`Chart` is a component another framework mounts, so it takes no children from a React component"), "{error}");
  std::fs::remove_dir_all(&dir).unwrap();
}

const DIGEST: &str = "use snapfire_fsr_macros::native;\n\npub struct Summary {\n  pub words: i64,\n  pub longest: String,\n}\n\npub struct Digest;\n\n#[native]\nimpl Digest {\n  pub fn words(&self, bodies: Vec<String>) -> i64 {\n    bodies.len() as i64\n  }\n\n  pub fn summary(&self, bodies: Vec<String>) -> Summary {\n    Summary { words: bodies.len() as i64, longest: String::new() }\n  }\n}\n";

const DIGEST_LOADER: &str = "import type { Ctx } from \"@snapfire/fsr/host\";\n\nexport async function load({ native }: Ctx<\"/\">) {\n  return { words: native.digest.words({ bodies: [\"a b\"] }), summary: native.digest.summary({ bodies: [] }) };\n}\n";

#[test]
fn a_pages_props_type_a_native_result_as_the_rust_returns_it() {
  let project = app(&[]);
  let dir = project.join("app");
  std::fs::create_dir_all(&dir).unwrap();
  std::fs::rename(project.join("importmap.json"), dir.join("importmap.json")).unwrap();
  std::fs::rename(project.join("vendor"), dir.join("vendor")).unwrap();
  for (name, source) in [("app/routes/page.tsx", PAGE), ("app/routes/page.loader.ts", DIGEST_LOADER), ("src/native.rs", DIGEST)] {
    std::fs::create_dir_all(project.join(name).parent().unwrap()).unwrap();
    std::fs::write(project.join(name), source).unwrap();
  }
  let built = build(&dir, &Options::default()).unwrap();
  let client = built.files.iter().find(|(n, _)| n == "generated/client.ts").map(|(_, t)| t.clone()).unwrap();
  assert!(client.contains("export type RootProps = Loaded<typeof import(\"../routes/page.loader\"), \"load\"> & HostProps;"), "the loader's own type, the native call's result included: {client}");
  std::fs::remove_dir_all(&project).unwrap();
}

const CLOCK: &str = "use snapfire_fsr_macros::native;\n\npub struct Clock;\n\n#[native]\nimpl Clock {\n  pub fn year(&self) -> i64 {\n    2026\n  }\n\n  pub async fn zone(&self) -> String {\n    String::new()\n  }\n}\n";

const CLOCK_LOADER: &str = "import type { Ctx } from \"@snapfire/fsr/host\";\n\nexport async function load({ native }: Ctx<\"/\">) {\n  return { year: native.clock.year(), zone: await native.clock.zone() };\n}\n";

#[test]
fn a_native_method_written_as_fn_is_called_without_a_future() {
  let project = app(&[]);
  let dir = project.join("app");
  std::fs::create_dir_all(&dir).unwrap();
  std::fs::rename(project.join("importmap.json"), dir.join("importmap.json")).unwrap();
  std::fs::rename(project.join("vendor"), dir.join("vendor")).unwrap();
  for (name, source) in [("app/routes/page.tsx", PAGE), ("app/routes/page.loader.ts", CLOCK_LOADER), ("src/native.rs", CLOCK)] {
    std::fs::create_dir_all(project.join(name).parent().unwrap()).unwrap();
    std::fs::write(project.join(name), source).unwrap();
  }
  let built = build(&dir, &Options::default()).unwrap();
  let mut calls = Vec::new();
  for row in &built.manifest.sources {
    snapfire_fsr_ir::ast::body_visit(row.body.as_ref().unwrap(), &mut |e| {
      if let snapfire_fsr_ir::Expr::NativeCall { method, sync, .. } = e {
        calls.push((method.clone(), *sync));
      }
    });
  }
  calls.sort();
  assert_eq!(calls, vec![("year".to_owned(), true), ("zone".to_owned(), false)]);
  std::fs::remove_dir_all(&project).unwrap();
}

/// The bundle's roots, as `tsconfig.build.json` names them.
fn included(built: &snapfire_fsr_cli::Built) -> Vec<String> {
  let config: serde_json::Value = serde_json::from_str(&generated(built, "tsconfig.build.json").unwrap()).unwrap();
  config["include"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_owned()).collect()
}

const BARE: &str = r#"{"imports":{"@snapfire/fsr/client":"/f","@snapfire/fsr/client/elements":"/e"}}"#;

/// A template nothing mounts was compiled for the browser, which
/// in an application without React asked the import map for the dialect.
#[test]
fn the_bundle_compiles_what_the_browser_loads_and_not_a_template_nothing_mounts() {
  let page = "import { Home } from \"@src/ui/Home\";\nexport default function Page() {\n  return <main><Home /></main>;\n}\n";
  let dir = app(&[
    ("routes/page.tsx", page),
    ("src/ui/Home.tsx", "import { Link } from \"@snapfire/fsr/template\";\nexport function Home() {\n  return <Link href=\"/\">home</Link>;\n}\n"),
    ("src/main.ts", "document.documentElement.dataset.booted = \"1\";\n"),
  ]);
  std::fs::write(dir.join("importmap.json"), BARE).unwrap();
  let built = build(&dir, &Options::default()).unwrap();
  let include = included(&built);
  assert!(include.contains(&"src/main.ts".to_owned()), "{include:?}");
  assert!(!include.iter().any(|i| i.starts_with("src/ui/") || i.contains("**/*.ts")), "{include:?}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_server_island_and_a_static_component_are_not_bundle_roots_and_a_browser_island_is() {
  let page = "import { Island } from \"@snapfire/fsr/client/react\";\nimport { Clock } from \"@src/ui/Clock\";\nimport { Help } from \"@src/ui/Help\";\nimport { Card } from \"@src/ui/Card\";\nexport default function Page() {\n  return <main><Island><Clock /></Island><Island mode=\"server\"><Help /></Island><Card /></main>;\n}\n";
  let dir = app(&[
    ("routes/page.tsx", page),
    ("src/ui/Clock.tsx", "import { useState } from \"react\";\nexport function Clock() {\n  const [n, setN] = useState(0);\n  return <button onClick={() => setN(n + 1)}>{n}</button>;\n}\n"),
    ("src/ui/Help.tsx", "import { useState } from \"react\";\nexport function Help() {\n  const [open, setOpen] = useState(false);\n  return <button onClick={() => setOpen(!open)}>{open ? \"x\" : \"?\"}</button>;\n}\n"),
    ("src/ui/Card.tsx", "export function Card() {\n  return <p>card</p>;\n}\n"),
  ]);
  let include = included(&build(&dir, &Options::default()).unwrap());
  assert!(include.contains(&"src/ui/Clock.tsx".to_owned()), "{include:?}");
  assert!(!include.contains(&"src/ui/Help.tsx".to_owned()), "a server island mounts no module: {include:?}");
  assert!(!include.contains(&"src/ui/Card.tsx".to_owned()), "nothing loads a static component: {include:?}");
  std::fs::remove_dir_all(&dir).unwrap();
}

/// An application without a JSX framework has nothing to compile JSX the browser loads.
#[test]
fn jsx_the_browser_loads_in_an_application_without_a_jsx_framework_is_refused_naming_both() {
  let dir = app(&[("routes/page.tsx", "export default function Page() {\n  return <main>page</main>;\n}\n"), ("src/ui/Badge.tsx", "export const LABEL = \"new\";\nexport function Badge() {\n  return <b>{LABEL}</b>;\n}\n"), ("src/main.ts", "import { LABEL } from \"./ui/Badge\";\nconsole.log(LABEL);\n")]);
  std::fs::write(dir.join("importmap.json"), BARE).unwrap();
  let error = fails(&dir).to_string();
  assert!(error.contains("src/ui/Badge.tsx") && error.contains("src/main.ts"), "{error}");
  std::fs::remove_dir_all(&dir).unwrap();
}

/// One copy, compiled for the root that renders it, shared by the one that does not.
#[test]
fn jsx_a_react_island_also_reaches_is_shared_by_a_plain_root() {
  let page = "import { Island } from \"@snapfire/fsr/client/react\";\nimport { Badge } from \"@src/ui/Badge\";\nexport default function Page() {\n  return <main><Island><Badge /></Island></main>;\n}\n";
  let dir = app(&[
    ("routes/page.tsx", page),
    ("src/ui/Badge.tsx", "import { useState } from \"react\";\nexport const LABEL = \"new\";\nexport function Badge() {\n  const [n, setN] = useState(0);\n  return <b onClick={() => setN(n + 1)}>{LABEL} {n}</b>;\n}\n"),
    ("src/main.ts", "import { LABEL } from \"./ui/Badge\";\nconsole.log(LABEL);\n"),
  ]);
  let include = included(&build(&dir, &Options::default()).unwrap());
  assert!(include.contains(&"src/ui/Badge.tsx".to_owned()) && include.contains(&"src/main.ts".to_owned()), "{include:?}");
  std::fs::remove_dir_all(&dir).unwrap();
}

/// `[document] entry` is a URL under the public path, `/static/js/app` with no trailing slash.
#[test]
fn the_document_entry_the_configuration_names_is_a_bundle_root() {
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-routes-entry-{}-{n}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  snapfire_fsr_cli::new::create(&root, snapfire_fsr_cli::new::NewOptions::default().fetch(false)).unwrap();
  let config = root.join("config/fsr.common.toml");
  let text = std::fs::read_to_string(&config).unwrap().replacen("[document]\n", "[document]\nentry = \"/static/js/app/src/boot.js\"\n", 1);
  std::fs::write(&config, text).unwrap();
  let app = root.join("app");
  std::fs::create_dir_all(app.join("src")).unwrap();
  std::fs::write(app.join("src/boot.ts"), "import \"./elements/x-hi.js\";\n").unwrap();
  let include = included(&build(&app, &Options::default()).unwrap());
  assert!(include.contains(&"src/boot.ts".to_owned()), "{include:?}");
  std::fs::remove_dir_all(&root).unwrap();
}

fn scaffold_linking(name: &str, styles: &str) -> (PathBuf, PathBuf) {
  snapfire_fsr_test_internal::use_build_tools();
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-routes-{name}-{}-{n}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  snapfire_fsr_cli::new::create(&root, snapfire_fsr_cli::new::NewOptions::default().fetch(false)).unwrap();
  let config = root.join("config/fsr.common.toml");
  let text = std::fs::read_to_string(&config).unwrap().replacen("[document]\n", &format!("[document]\nstyles = {styles}\n"), 1);
  std::fs::write(&config, text).unwrap();
  let app = root.join("app");
  (root, app)
}

/// DEFECTS 1.329: `gallery_react_ts` links `/static/js/app/src/ui/wall.css`, which nothing imports.
#[test]
fn a_stylesheet_the_document_links_into_the_bundle_is_compiled() {
  let (root, app) = scaffold_linking("linked", r#"["/static/js/app/src/ui/wall.css", "/static/css/site.css", "https://cdn.example.com/x.css"]"#);
  std::fs::create_dir_all(app.join("src/ui")).unwrap();
  std::fs::write(app.join("src/ui/wall.css"), ".wall { display: grid; }\n").unwrap();
  let built = build(&app, &Options::default()).unwrap();
  let include = included(&built);
  assert!(include.contains(&"src/ui/wall.css".to_owned()), "{include:?}");
  assert!(built.browser_files.iter().any(|f| f == "src/ui/wall.css"), "{:?}", built.browser_files);
  assert!(!include.iter().any(|f| f.contains("site.css") || f.contains("cdn.example.com")), "a link outside the bundle is not compiled: {include:?}");
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_stylesheet_the_document_links_into_the_bundle_with_no_source_fails_the_build() {
  let (root, app) = scaffold_linking("linked-gone", r#"["/static/js/app/src/ui/gone.css"]"#);
  let err = fails(&app).to_string();
  assert!(err.contains("/static/js/app/src/ui/gone.css") && err.contains("src/ui/gone.css"), "{err}");
  std::fs::remove_dir_all(&root).unwrap();
}

/// The plugin compiling `Badge.vue` writes `Badge.vue.css`, so no source on disk holds it.
#[test]
fn a_component_stylesheet_the_document_links_by_name_builds() {
  let (root, app) = scaffold_linking("linked-vue", r#"["/static/js/app/src/ui/Badge.vue.css"]"#);
  std::fs::create_dir_all(app.join("src/ui")).unwrap();
  std::fs::write(app.join("src/ui/Badge.vue"), "<template><b class=\"badge\">new</b></template>\n\n<style>\n.badge { color: green; }\n</style>\n").unwrap();
  let built = build(&app, &Options::default()).expect("builds");
  assert!(!included(&built).contains(&"src/ui/Badge.vue.css".to_owned()), "the plugin writes it, the bundle does not compile it");
  std::fs::remove_dir_all(&root).unwrap();
}

/// A previous build's facts name a plugin's stylesheet, which the host links and no source on disk holds.
#[test]
fn a_stylesheet_a_previous_build_produced_is_not_taken_for_one_the_document_links() {
  let (root, app) = scaffold_linking("linked-facts", "[]");
  std::fs::create_dir_all(app.join("dist")).unwrap();
  std::fs::write(app.join("dist/.snapfire-build.json"), r#"{"publicPath":"/static/js/app/","styles":["src/ui/Gone.vue.css"],"outputs":["src/ui/Gone.vue.css"]}"#).unwrap();
  build(&app, &Options::default()).expect("builds");
  std::fs::remove_dir_all(&root).unwrap();
}

/// The toolshed's entry imports its elements as `./elements/shed-tally.js`, which TypeScript resolves to the `.ts` source.
#[test]
fn a_file_the_entry_imports_by_its_compiled_name_is_compiled() {
  let dir = app(&[("routes/page.tsx", "export default function Page() {\n  return <main>page</main>;\n}\n"), ("src/main.ts", "import \"./elements/x-a.js\";\n"), ("src/elements/x-a.ts", "customElements.define(\"x-a\", class extends HTMLElement {});\n")]);
  std::fs::write(dir.join("importmap.json"), BARE).unwrap();
  let include = included(&build(&dir, &Options::default()).unwrap());
  assert!(include.contains(&"src/elements/x-a.ts".to_owned()), "{include:?}");
  std::fs::remove_dir_all(&dir).unwrap();
}

const SHELL: &str = "export default function Layout({ children }: { children: unknown }) {\n  return <div>{children}</div>;\n}\n";

fn layouts_of(route: &snapfire_fsr_plan::RouteEntry) -> Vec<String> {
  let mut out = Vec::new();
  let mut node = &route.plan;
  while let Some(child) = node.children.first() {
    node = &child.node;
    out.push(node.module.clone());
  }
  out
}

#[test]
fn a_group_directory_adds_nothing_to_the_url_and_keeps_its_own_layout() {
  let dir = app(&[
    ("routes/layout.tsx", SHELL),
    ("routes/(marketing)/layout.tsx", SHELL),
    ("routes/(marketing)/page.tsx", PAGE),
    ("routes/(marketing)/about/page.tsx", PAGE),
    ("routes/(marketing)/about/page.loader.ts", "export async function load() {\n  return { team: 3 };\n}\n"),
    ("routes/(app)/layout.tsx", SHELL),
    ("routes/(app)/dashboard/[id]/page.tsx", PAGE),
  ]);
  let built = build(&dir, &Options::default()).unwrap();
  let patterns: Vec<&str> = built.report.routes.iter().map(|(pattern, _)| pattern.as_str()).collect();
  assert_eq!(patterns.len(), 3, "{patterns:?}");
  for pattern in ["/", "/about", "/dashboard/{id}"] {
    assert!(patterns.contains(&pattern), "{patterns:?}");
  }
  let sources: Vec<&str> = built.report.sources.iter().map(|(id, _)| id.as_str()).collect();
  assert!(sources.contains(&"(marketing).about"), "{sources:?}");
  let client = &built.files.iter().find(|(name, _)| name == "generated/client.ts").unwrap().1;
  assert!(client.contains("export type MarketingAboutProps = Loaded<typeof import(\"../routes/(marketing)/about/page.loader\"), \"load\"> & HostProps;"), "{client}");

  let plan = plan_of(&dir);
  let route = |pattern: &str| plan.routes.iter().find(|r| r.pattern == pattern).cloned().unwrap_or_else(|| panic!("no {pattern} in {plan:?}"));
  assert_eq!(layouts_of(&route("/about")), ["routes/layout.tsx#default", "routes/(marketing)/layout.tsx#default", "routes/(marketing)/about/page.tsx#default"]);
  assert_eq!(layouts_of(&route("/dashboard/{id}")), ["routes/layout.tsx#default", "routes/(app)/layout.tsx#default", "routes/(app)/dashboard/[id]/page.tsx#default"]);
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn two_groups_answering_one_url_are_refused() {
  let dir = app(&[("routes/(shop)/cart/[id]/page.tsx", PAGE), ("routes/(account)/cart/[slug]/page.tsx", PAGE)]);
  match fails(&dir) {
    BuildError::ClaimedPattern { pattern, first, second } => {
      assert!(pattern == "/cart/{id}" || pattern == "/cart/{slug}", "{pattern}");
      assert!(format!("{first} {second}").contains("(account)") && format!("{first} {second}").contains("(shop)"), "{first} and {second}");
    }
    other => panic!("{other}"),
  }
  std::fs::remove_dir_all(&dir).unwrap();
  let dir = app(&[("routes/page.tsx", PAGE), ("routes/(home)/page.tsx", PAGE)]);
  assert!(matches!(fails(&dir), BuildError::ClaimedPattern { pattern, .. } if pattern == "/"));
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_group_needs_a_name() {
  let dir = app(&[("routes/()/page.tsx", PAGE)]);
  assert!(matches!(fails(&dir), BuildError::Segment { name, .. } if name == "()"));
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn fsr_components_point_at_the_framework_of_each_file_that_imports_them_the_overlay_s_own_among_them() {
  let layout = "import { Link } from \"@snapfire/fsr/components\";\nexport default function Layout({ children }: { children: unknown }) {\n  return <div><Link href=\"/\">home</Link>{children}</div>;\n}\n";
  let page = "import { useState } from \"react\";\nimport { Link } from \"@snapfire/fsr/components\";\nexport default function Page() {\n  const [n, setN] = useState(0);\n  return <div><button onClick={() => setN(n + 1)}>{n}</button><Link href=\"/next\">next</Link></div>;\n}\n";
  let dir = app(&[("routes/layout.tsx", layout), ("routes/page.tsx", page)]);
  let built = build(&dir, &Options::default()).unwrap();
  let file = |name: &str| built.files.iter().find(|(n, _)| n == name).map(|(_, t)| t.clone()).unwrap_or_else(|| panic!("no {name}"));
  for name in [".fsr/bundle/routes/page.island0.tsx", ".fsr/bundle/routes/layout.tsx"] {
    let overlay = file(name);
    assert!(overlay.contains("import { Link } from \"@snapfire/fsr/client/react\";") && !overlay.contains("@snapfire/fsr/components"), "{name}: {overlay}");
  }
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_svelte_file_importing_fsr_components_gets_the_svelte_components_the_build_writes() {
  let page = placing("Chart.svelte");
  let chart = "<script lang=\"ts\">\n  import { Link, Picture as Shot } from \"@snapfire/fsr/components\";\n</script>\n\n<Link href=\"/next\">next</Link><Shot src=\"/p.png\" alt=\"p\" />\n";
  let dir = app(&[("routes/page.tsx", &page), ("src/ui/Chart.svelte", chart)]);
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{"@snapfire/fsr/client/react":"/r","react":"/r","react-dom/client":"/d","@snapfire/fsr/client/svelte":"/s","svelte":"/s","svelte/":"/s/"}}"#).unwrap();
  std::fs::write(dir.join("vendor/.fsr-vendor.json"), r#"{"packages":{"react":{"version":"18.3.1"},"react-dom":{"version":"18.3.1"},"svelte":{"version":"5.57.2"}}}"#).unwrap();
  let built = build(&dir, &Options::default()).unwrap();
  let file = |name: &str| built.files.iter().find(|(n, _)| n == name).map(|(_, t)| t.clone()).unwrap_or_else(|| panic!("no {name}"));
  let overlay = file(".fsr/bundle/src/ui/Chart.svelte");
  assert!(overlay.contains("import Link from \"@generated/components/Link.svelte\";\n  import Shot from \"@generated/components/Picture.svelte\";") && !overlay.contains("@snapfire/fsr/components"), "each component from its own file, so only what is used loads: {overlay}");
  assert!(file("generated/components/index.ts").contains("export { default as Link } from \"./Link.svelte\";"));
  assert!(file("generated/components/Link.svelte").contains("link(options)"));
  let config = file("tsconfig.build.json");
  for name in ["Link", "Picture", "Mount", "Embed", "Place"] {
    assert!(config.contains(&format!("\"generated/components/{name}.svelte\"")), "{config}");
  }
  assert!(config.contains("\"generated/components/index.ts\""), "{config}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_vendored_module_importing_a_package_the_import_map_does_not_name_is_refused() {
  let dir = app(&[("routes/page.tsx", PAGE)]);
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{"@snapfire/fsr/client/react":"/r","react":"/static/js/vendor/react/react.bundle.mjs","react-dom/client":"/static/js/vendor/react-dom/client.bundle.mjs"}}"#).unwrap();
  std::fs::write(dir.join("vendor/.fsr-vendor.json"), r#"{"packages":{"react":{"version":"19.3.1","entries":{"react":"react/react.bundle.mjs"}},"react-dom":{"version":"19.3.1","externals":["react"],"entries":{"react-dom/client":"react-dom/client.bundle.mjs"}}}}"#).unwrap();
  std::fs::create_dir_all(dir.join("vendor/react")).unwrap();
  std::fs::create_dir_all(dir.join("vendor/react-dom")).unwrap();
  std::fs::write(dir.join("vendor/react/react.bundle.mjs"), "export const r = 1;\n").unwrap();
  std::fs::write(dir.join("vendor/react-dom/client.bundle.mjs"), "import*as a from\"react\";import*as b from\"react-dom\";export const c = 1;\n").unwrap();
  match fails(&dir) {
    BuildError::VendorImports { file, specifier, .. } => {
      assert_eq!(file, "react-dom/client.bundle.mjs");
      assert_eq!(specifier, "react-dom");
    }
    other => panic!("{other}"),
  }
  std::fs::write(dir.join("vendor/react-dom/client.bundle.mjs"), "import*as a from\"react\";export const c = 1;\n").unwrap();
  build(&dir, &Options::default()).unwrap();
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_dotted_directory_is_a_route_at_that_name_and_its_id_cannot_meet_a_nested_one() {
  let dir = app(&[
    ("routes/layout.tsx", LAYOUT),
    ("routes/page.tsx", PAGE),
    ("routes/robots.txt/route.ts", "export function GET() {\n  return new Response(\"User-agent: *\\n\");\n}\n"),
    ("routes/robots/txt/route.ts", "export function GET() {\n  return { nested: true };\n}\n"),
    ("routes/.well-known/security.txt/route.ts", "export function GET() {\n  return new Response(\"Contact: mailto:a@b.example\\n\");\n}\n"),
  ]);
  let plan = plan_of(&dir);
  let handlers: Vec<(String, String)> = plan.handlers.iter().map(|h| (h.pattern.clone(), h.id.clone())).collect();
  for pattern in ["/robots.txt", "/robots/txt", "/.well-known/security.txt"] {
    assert!(handlers.iter().any(|(p, _)| p == pattern), "{pattern} in {handlers:?}");
  }
  let mut ids: Vec<&String> = handlers.iter().map(|(_, id)| id).collect();
  ids.sort();
  ids.dedup();
  assert_eq!(ids.len(), handlers.len(), "every handler has an id of its own: {handlers:?}");
  std::fs::remove_dir_all(&dir).unwrap();
}

/// The build splits the button's state out of the page and leaves `Users` in it, so the page it writes exports `Users` and the file the checker reads does not.
#[test]
fn a_component_a_split_page_keeps_is_marked_for_the_checker() {
  let dir = app(&[(
    "routes/page.tsx",
    "import { useState } from \"react\";\n\nfunction Users() {\n  const [names, setNames] = useState([\"Ada\"]);\n  return <ul onClick={() => setNames([...names, \"Bo\"])}>{names.map((name) => <li key={name}>{name}</li>)}</ul>;\n}\n\nexport default function Page() {\n  const [open, setOpen] = useState(true);\n  return (\n    <main>\n      <h1>Users</h1>\n      <Users />\n      <section>\n        <button onClick={() => setOpen(!open)}>{open ? \"Shut\" : \"Open\"}</button>\n      </section>\n    </main>\n  );\n}\n",
  )]);
  let built = build(&dir, &Options::default()).unwrap();
  let islands = built.files.iter().find(|(name, _)| name == "generated/islands.ts").map(|(_, text)| text.clone()).unwrap();
  assert!(islands.contains("page.island0.tsx#default"), "the page was split: {islands}");
  assert!(islands.contains("// @ts-ignore: the bundle overlay exports this component, which its file declares without exporting\n  registerDeferredIsland(\"routes/page.tsx#Users\""), "{islands}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_segment_with_a_character_a_url_path_does_not_carry_plainly_is_refused() {
  for bad in ["a b", "a%20b", "a?b", "...", "[[lang]]", "[[...slug]]", "[]", "[...]", "[a b]"] {
    let dir = app(&[("routes/page.tsx", PAGE), (&format!("routes/{bad}/route.ts"), "export function GET() {\n  return {};\n}\n")]);
    assert!(matches!(fails(&dir), BuildError::Segment { .. }), "{bad}");
    std::fs::remove_dir_all(&dir).unwrap();
  }
}

#[test]
fn a_site_is_told_the_classes_its_shells_stylesheets_define() {
  let shell = app(&[
    ("routes/index/page.tsx", PAGE),
    ("styles/app.css", "@import \"tailwindcss\";\n@layer components {\n  .card { padding: 1rem; }\n  .chip:hover { color: red; }\n}\n"),
    ("styles/extra.css", ".wrap > .section { margin: 0 auto; }\n"),
  ]);
  let built = build(&shell, &Options::default()).unwrap();
  let (_, contract) = built.files.iter().find(|(n, _)| n == "generated/shell.json").expect("a shell writes its contract");
  let json: serde_json::Value = serde_json::from_str(contract).unwrap();
  assert_eq!(json["classes"], serde_json::json!(["card", "chip", "section", "wrap"]));
  std::fs::create_dir_all(shell.join("generated")).unwrap();
  std::fs::write(shell.join("generated/shell.json"), contract).unwrap();

  let site = app(&[("routes/index/page.tsx", "export default function Page() {\n  return <p className=\"card\">news</p>;\n}\n")]);
  let mut options = Options::default();
  options.site = Some(snapfire_fsr_cli::SiteOptions::new("news".to_owned(), "/news".to_owned()).shell(Some(shell.join("generated/shell.json"))));
  let built = build(&site, &options).unwrap();
  let (_, classes) = built.files.iter().find(|(n, _)| n == "generated/shell.classes").expect("a site writes its shell's classes for the compiler");
  assert_eq!(classes, "card\nchip\nsection\nwrap\n");
  std::fs::remove_dir_all(&shell).unwrap();
  std::fs::remove_dir_all(&site).unwrap();
}

#[test]
fn a_client_document_cannot_take_the_name_of_a_contract_file_the_build_writes_for_itself() {
  let openapi = r##"{"openapi":"3.0.0","info":{"title":"x","version":"1"},"paths":{"/list":{"get":{"operationId":"list","responses":{"200":{"description":"ok","content":{"application/json":{"schema":{"type":"array","items":{"type":"string"}}}}}}}}}}"##;
  for name in ["schemas", "rust"] {
    let document = format!("clients/{name}.openapi.json");
    let dir = app(&[("routes/page.tsx", PAGE), (document.as_str(), openapi), ("schemas/inputs.ts", "export interface Add {\n  n: number;\n}\n")]);
    match build(&dir, &Options::default()) {
      Ok(built) => {
        let written: Vec<&String> = built.files.iter().map(|(rel, _)| rel).filter(|rel| rel.starts_with("generated/contracts/")).collect();
        panic!("{document} built; the contract files are {written:?}");
      }
      Err(e) => {
        let message = e.to_string();
        assert!(message.contains(&document) && message.contains(&format!("{name}.json")), "{message}");
      }
    }
    std::fs::remove_dir_all(&dir).unwrap();
  }
}

#[test]
fn the_plan_names_each_function_a_loader_calls_with_its_fingerprint() {
  let dir = app(&[
    ("routes/layout.tsx", LAYOUT),
    ("routes/page.tsx", PAGE),
    ("routes/page.loader.ts", "function total(a: number, b: number): number {\n  return a + b;\n}\nexport async function load() {\n  return { sum: total(1, 2) };\n}\n"),
  ]);
  let built = build(&dir, &Options::default()).unwrap();
  let total = built.manifest.functions.iter().find(|f| f.path == "total").unwrap_or_else(|| panic!("no id for total: {:?}", built.manifest.functions));
  assert_eq!(total.module, "routes/page.loader.ts");
  let text = built.files.iter().find(|(n, _)| n == "generated/plan.sexp").map(|(_, t)| t.clone()).unwrap();
  assert!(text.contains(&format!("(function routes/page.loader.ts total {:016x})", total.fingerprint)), "{text}");
}

const CACHED_LOADER: &str = "import { search } from \"../src/lib/search\";\nexport async function load({ query }: { query: { q?: string } }) {\n  return { found: await search(query.q ?? \"\") };\n}\n";

fn cached_app(lib: &str) -> PathBuf {
  let dir = app(&[("routes/layout.tsx", LAYOUT), ("routes/page.tsx", PAGE), ("routes/page.loader.ts", CACHED_LOADER)]);
  std::fs::create_dir_all(dir.join("src/lib")).unwrap();
  std::fs::write(dir.join("src/lib/search.ts"), lib).unwrap();
  dir
}

#[test]
fn the_plan_carries_a_cached_functions_policy_on_its_function_row() {
  let dir = cached_app("import { cached } from \"@snapfire/fsr/host\";\nexport const search = cached(async (term: string) => term.toUpperCase(), { ttl: \"5m\", tags: [\"catalog\"], scope: \"shared\" });\n");
  let built = build(&dir, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
  let [entry] = built.manifest.cached.as_slice() else { panic!("{:?}", built.manifest.cached) };
  assert_eq!((entry.id.module.as_str(), entry.id.path.as_str()), ("src/lib/search.ts", "search"));
  assert_eq!(entry.policy.ttl(), std::time::Duration::from_secs(300));
  assert!(built.manifest.functions.contains(&entry.id));
  let text = built.files.iter().find(|(n, _)| n == "generated/plan.sexp").map(|(_, t)| t.clone()).unwrap();
  let folded = text.split_whitespace().collect::<Vec<_>>().join(" ");
  assert!(folded.contains(&format!("(function src/lib/search.ts search {:016x} (cache (ttl 5m) (scope shared) (tags \"catalog\")))", entry.id.fingerprint)), "{text}");
  assert!(folded.contains(&format!("(memo \"{}\"", entry.id)), "{text}");
}

#[test]
fn a_cached_function_reading_the_clock_is_refused_naming_the_function_and_the_read() {
  let dir = cached_app("import { cached } from \"@snapfire/fsr/host\";\nexport const search = cached(async (term: string) => term + Date.now(), { ttl: \"5m\" });\n");
  let refused = fails(&dir).to_string();
  assert!(refused.contains("src/lib/search.ts#search"), "{refused}");
  assert!(refused.contains("the clock"), "{refused}");
}

#[test]
fn a_cached_function_taking_the_query_builds_since_its_arguments_are_its_key() {
  let dir = cached_app("import { cached } from \"@snapfire/fsr/host\";\nimport type { Ctx } from \"@snapfire/fsr/host\";\nexport const search = cached(async (query: Ctx[\"query\"]) => String(query.q ?? \"\"), { ttl: \"5m\" });\n");
  std::fs::write(dir.join("routes/page.loader.ts"), "import { search } from \"../src/lib/search\";\nimport type { Ctx } from \"@snapfire/fsr/host\";\nexport async function load({ query }: Ctx) {\n  return { found: await search(query) };\n}\n").unwrap();
  let built = build(&dir, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
  assert_eq!(built.manifest.cached.len(), 1);
}

#[test]
fn the_plan_carries_a_cached_pages_policy_on_a_row_of_its_own() {
  let page = "import { cached } from \"@snapfire/fsr/host\";\nexport default cached(function Page() {\n  return <p>page</p>;\n}, { ttl: \"10m\", tags: [\"catalog\"], scope: \"shared\" });\n";
  let dir = app(&[("routes/layout.tsx", LAYOUT), ("routes/page.tsx", page)]);
  let built = build(&dir, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
  let [entry] = built.manifest.cached_components.as_slice() else { panic!("{:?}", built.manifest.cached_components) };
  assert_eq!(entry.module, "routes/page.tsx#default");
  assert_eq!(entry.policy.ttl(), std::time::Duration::from_secs(600));
  assert!(built.manifest.cached.is_empty(), "a cached page is not a cached function");
  let text = built.files.iter().find(|(n, _)| n == "generated/plan.sexp").map(|(_, t)| t.clone()).unwrap();
  let folded = text.split_whitespace().collect::<Vec<_>>().join(" ");
  assert!(folded.contains("(cached-component routes/page.tsx#default (cache (ttl 10m) (scope shared) (tags \"catalog\")))"), "{text}");
  assert!(built.manifest.components.iter().any(|c| c.module == "routes/page.tsx#default"), "the page it wraps is lowered");
}

#[test]
fn a_cached_component_that_is_not_a_page_or_a_layout_is_refused_at_its_line() {
  let card = "import { cached } from \"@snapfire/fsr/host\";\n\nexport const Card = cached(function Card() {\n  return <b>card</b>;\n}, { ttl: \"10m\" });\n";
  let page = "import { Card } from \"../src/Card\";\nexport default function Page() {\n  return <p><Card /></p>;\n}\n";
  let dir = app(&[("routes/layout.tsx", LAYOUT), ("routes/page.tsx", page)]);
  std::fs::create_dir_all(dir.join("src")).unwrap();
  std::fs::write(dir.join("src/Card.tsx"), card).unwrap();
  let refused = fails(&dir).to_string();
  assert!(refused.contains("src/Card.tsx:3"), "{refused}");
  assert!(refused.contains("src/Card.tsx#Card"), "{refused}");
  assert!(refused.contains("page's or a layout's"), "{refused}");
}

#[test]
fn a_shared_cached_page_whose_loader_reads_the_session_is_refused_by_the_build_naming_the_loader_and_the_key() {
  let page = "import { cached } from \"@snapfire/fsr/host\";\nexport default cached(function Page({ name }: { name: string }) {\n  return <p>{name}</p>;\n}, { ttl: \"10m\", scope: \"shared\" });\n";
  let loader = "export async function load({ session }: { session: { name: string } }) {\n  return { name: session.name };\n}\n";
  let dir = app(&[("routes/layout.tsx", LAYOUT), ("routes/page.tsx", page), ("routes/page.loader.ts", loader)]);
  let refused = fails(&dir).to_string();
  assert!(refused.contains("`routes/page.tsx#default` is `cached` with `scope: \"shared\"`"), "{refused}");
  assert!(refused.contains("the session key `name` in the loader"), "{refused}");
}

#[test]
fn a_shared_cached_page_reading_the_identity_prop_is_refused_by_the_build_naming_the_prop() {
  let page = "import { cached } from \"@snapfire/fsr/host\";\nexport default cached(function Page({ identity }: { identity?: { subject: string } }) {\n  return <p>{identity?.subject}</p>;\n}, { ttl: \"10m\", scope: \"shared\" });\n";
  let dir = app(&[("routes/layout.tsx", LAYOUT), ("routes/page.tsx", page)]);
  let refused = fails(&dir).to_string();
  assert!(refused.contains("the `identity` prop in `routes/page.tsx#default`"), "{refused}");
}

#[test]
fn a_subject_cached_page_reading_the_identity_prop_builds() {
  let page = "import { cached } from \"@snapfire/fsr/host\";\nexport default cached(function Page({ identity }: { identity?: { subject: string } }) {\n  return <p>{identity?.subject}</p>;\n}, { ttl: \"10m\", scope: \"subject\" });\n";
  let dir = app(&[("routes/layout.tsx", LAYOUT), ("routes/page.tsx", page)]);
  build(&dir, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
}
