use std::path::PathBuf;

use snapfire_fsr_cli::new::{create, NewOptions, SiteScaffold};
use snapfire_fsr_cli::{build, Options};

static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn root(tag: &str) -> PathBuf {
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-new-{}-{n}-{tag}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  dir
}

fn offline() -> NewOptions {
  NewOptions::default().fetch(false)
}

#[test]
fn a_scaffolded_project_builds_with_every_module_lowered() {
  let root = root("builds");
  let created = create(&root, offline()).unwrap();
  assert!(created.written.iter().any(|p| p.ends_with("config/fsr.common.toml")), "{:?}", created.written);
  assert!(created.written.iter().any(|p| p.ends_with("app/src/main.ts")), "{:?}", created.written);

  let map = std::fs::read_to_string(root.join("app/importmap.json")).unwrap();
  assert!(!map.contains("react"), "a bare scaffold serves no framework: {map}");
  assert!(!map.contains("@snapfire/fsr"), "the host names the client modules the bundle imports: {map}");
  assert!(std::fs::read_to_string(root.join("app/routes/layout.tsx")).unwrap().contains("@snapfire/fsr/template"));

  let built = build(&root.join("app"), &Options::beside(&root.join("app"))).unwrap();
  assert!(built.manifest.frameworks.is_empty(), "{}", built.report);
  assert_eq!(built.report.routes.len(), 1, "{}", built.report);
  assert_eq!(built.report.sources, vec![("$root".to_owned(), "routes/page.loader.ts".to_owned())], "{}", built.report);
  let residue: Vec<&(String, String, String)> = built.report.components.iter().filter(|(_, how, _)| how != "lowered").collect();
  assert!(residue.is_empty(), "every module lowers, but {residue:?}\n{}", built.report);
}

#[test]
fn a_terminal_scaffold_is_an_ink_page_the_configuration_runs_in_a_terminal() {
  let dir = root("terminal");
  let created = create(&dir, offline().terminal(true)).unwrap();
  let config = std::fs::read_to_string(dir.join("config/fsr.common.toml")).unwrap();
  assert!(config.contains("[app]\nruns = \"terminal\""), "{config}");
  assert!(std::fs::read_to_string(dir.join("app/routes/page.tsx")).unwrap().contains("@snapfire/fsr/terminal/ink"));
  for web in ["app/importmap.json", "app/src/main.ts", "app/routes/layout.tsx", "app/styles/app.css"] {
    assert!(!dir.join(web).exists(), "a terminal program has no {web}");
  }
  assert!(snapfire_fsr_cli::is_terminal_app(&dir.join("app")));
  assert!(created.next.last().unwrap().starts_with("fsr dev"), "{:?}", created.next);
  let refused = create(&root("terminal-with"), offline().terminal(true).with(vec!["react".to_owned()])).unwrap_err().to_string();
  assert!(refused.contains("--terminal"), "{refused}");
}

#[test]
fn an_offline_scaffold_names_the_steps_it_skipped() {
  let created = create(&root("offline"), offline()).unwrap();
  assert!(created.vendored.is_empty());
  assert!(!created.next.iter().any(|s| s.contains("fsr add")), "a bare scaffold vendors nothing: {:?}", created.next);
  assert!(created.next.iter().any(|s| s.starts_with("fsr types")), "{:?}", created.next);
  assert!(created.next.iter().any(|s| s.starts_with("fsr use") && s.contains(" react ") && s.contains("only if")), "a bare scaffold says how React is added: {:?}", created.next);
  assert!(created.next.last().unwrap().starts_with("fsr dev"), "{:?}", created.next);
}

#[test]
fn with_adopts_each_direction_after_the_template() {
  let root = root("with");
  let created = create(&root, offline().with(vec!["react".to_owned(), "htmx".to_owned()])).unwrap();
  let map: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(root.join("app/importmap.json")).unwrap()).unwrap();
  assert!(map["imports"].as_object().unwrap().keys().all(|key| !key.starts_with("@snapfire/fsr")), "{map}");
  assert!(!created.next.iter().any(|s| s.starts_with("fsr use")), "a scaffold with a direction is not told to add one: {:?}", created.next);
  let add = created.next.iter().find(|s| s.starts_with("fsr add")).expect("the vendoring step is named offline");
  let react = snapfire_fsr_cli::direction::REACT;
  assert!(add.contains(&format!("react@{react}/jsx-runtime")) && add.contains(&format!("react-dom@{react}/client")) && add.contains("htmx.org@4.0.0"), "{add}");
  let main = std::fs::read_to_string(root.join("app/src/main.ts")).unwrap();
  assert!(main.contains("import htmx from \"htmx.org\";") && main.ends_with("enableNavigation();\nbindHtmx(htmx);\n"), "{main}");
  let layout = std::fs::read_to_string(root.join("app/routes/layout.tsx")).unwrap();
  assert!(layout.contains("from \"@snapfire/fsr/template\""), "the one layout is the portable one: {layout}");
  assert!(created.next.last().unwrap().starts_with("fsr dev"), "{:?}", created.next);
}

#[test]
fn a_direction_outside_the_table_leaves_no_project() {
  let root = root("direction");
  let refused = create(&root, offline().with(vec!["solid".to_owned()])).unwrap_err().to_string();
  assert!(refused.contains("`solid` is not a direction") && refused.contains("react, vue, svelte, elements, htmx, tailwind"), "{refused}");
  assert!(!root.join("config").exists(), "the refusal left a project behind");
}

#[test]
fn a_second_run_refuses_rather_than_overwriting() {
  let root = root("twice");
  create(&root, offline()).unwrap();
  let again = create(&root, offline()).unwrap_err().to_string();
  assert!(again.contains("already exists"), "{again}");
}

#[test]
fn a_body_calls_the_head_helpers_before_anything_is_generated() {
  let root = root("head");
  create(&root, offline()).unwrap();
  let app = root.join("app");
  std::fs::create_dir_all(app.join("vendor")).unwrap();
  std::fs::write(app.join("vendor/.fsr-vendor.json"), r#"{"packages":{"react":{"version":"18.3.1"},"react-dom":{"version":"18.3.1"}}}"#).unwrap();
  std::fs::write(
    app.join("routes/page.loader.ts"),
    "import type { Ctx } from \"@snapfire/fsr/host\";\nimport { canonical, og } from \"@snapfire/fsr/head\";\n\nexport async function load(_ctx: Ctx<\"/\">) {\n  return { greeting: \"hi\" };\n}\n\nexport const meta = ({ data }: { data: { greeting: string } }) => ({\n  title: data.greeting,\n  head: [og(\"title\", data.greeting), canonical(\"/\")],\n});\n",
  )
  .unwrap();
  assert!(!app.join("generated").exists(), "nothing is generated yet");

  let built = build(&app, &Options::beside(&app)).unwrap();
  assert_eq!(built.report.sources, vec![("$root".to_owned(), "routes/page.loader.ts".to_owned())], "{}", built.report);
}

#[test]
fn a_shell_is_scaffolded_with_a_table_to_mount_into() {
  let root = root("shell");
  create(&root, offline().shell(true)).unwrap();
  let toml = std::fs::read_to_string(root.join("config/fsr.common.toml")).unwrap();
  assert!(toml.contains("[sites]"), "{toml}");
  assert!(!toml.contains("[site]\n"), "a shell is not a site: {toml}");
}

#[test]
fn a_site_is_scaffolded_at_the_path_it_is_given() {
  let root = root("site");
  create(&root, offline().site(Some(SiteScaffold::new("/docs".to_owned()).name(None).into(None)))).unwrap();
  let toml = std::fs::read_to_string(root.join("config/fsr.common.toml")).unwrap();
  assert!(toml.contains("[site]"), "{toml}");
  assert!(toml.contains("at = \"/docs\""), "{toml}");
  assert!(!toml.contains("shell = "), "no shell was named: {toml}");
}

#[test]
fn a_site_scaffold_keeps_its_styles_and_links_inside_its_prefix() {
  let root = root("scoped");
  create(&root, offline().site(Some(SiteScaffold::new("/docs".to_owned()).name(Some("docs".to_owned())).into(None)))).unwrap();
  assert!(!root.join("app/styles/app.css").exists(), "a site does not write the shell's stylesheet");
  let css = std::fs::read_to_string(root.join("app/styles/docs.css")).unwrap();
  assert!(!css.contains("body") && !css.contains(":root"), "a mounted site's sheet lands on the shell's page: {css}");
  for rule in css.split('}').map(str::trim).filter(|r| !r.is_empty() && !r.starts_with('@') && !r.starts_with(".docs")) {
    assert!(rule.starts_with('{') || rule.contains(".docs"), "an unscoped rule: {rule}");
  }
  let layout = std::fs::read_to_string(root.join("app/routes/layout.tsx")).unwrap();
  assert!(layout.contains("className=\"docs\"") && layout.contains("href=\"/docs/\""), "{layout}");
  for page in ["not-found.tsx", "error.tsx"] {
    let text = std::fs::read_to_string(root.join("app/routes").join(page)).unwrap();
    assert!(text.contains("href=\"/docs/\"") && !text.contains("href=\"/\""), "{page}: {text}");
  }
  let toml = std::fs::read_to_string(root.join("config/fsr.common.toml")).unwrap();
  assert!(toml.contains("127.0.0.1:3001") && !toml.contains("[cache]"), "{toml}");
}

#[test]
fn an_application_starts_on_a_report_only_policy_and_a_site_on_its_shell_s() {
  let app = root("policy");
  create(&app, offline()).unwrap();
  let toml = std::fs::read_to_string(app.join("config/fsr.common.toml")).unwrap();
  assert!(toml.contains("[document.csp_report_only]") && toml.contains("default-src = [\"'self'\"]"), "{toml}");
  assert!(!toml.lines().any(|l| l.trim() == "[document.csp]"), "nothing is enforced until the table is renamed: {toml}");
  let config = snapfire_fsr_host::config::Config::load(app.join("config")).unwrap();
  assert!(config.document.csp_report_only.is_some() && config.document.csp.is_none());

  let site = root("policy-site");
  create(&site, offline().site(Some(SiteScaffold::new("/docs".to_owned()).name(None).into(None)))).unwrap();
  let toml = std::fs::read_to_string(site.join("config/fsr.common.toml")).unwrap();
  assert!(!toml.contains("csp"), "a site's document is its shell's: {toml}");
}

#[test]
fn a_build_names_a_policy_that_turns_the_entry_module_off() {
  let app = root("trap");
  create(&app, offline()).unwrap();
  let config = app.join("config/fsr.common.toml");
  let toml = std::fs::read_to_string(&config).unwrap().replace("[document.csp_report_only]", "[document.csp]");
  std::fs::write(&config, toml.replace("script-src = [\"'self'\"]", "script-src = [\"'self'\", \"'strict-dynamic'\"]")).unwrap();
  let built = build(&app.join("app"), &Options::beside(&app.join("app"))).unwrap();
  assert_eq!(built.report.csp.len(), 1, "{}", built.report);
  assert!(built.report.to_string().contains("csp       `document.csp` names `'strict-dynamic'`"), "{}", built.report);

  std::fs::write(&config, toml.replace("script-src = [\"'self'\"]", "script-src = [\"'self'\", \"'unsafe-inline'\"]")).unwrap();
  let built = build(&app.join("app"), &Options::beside(&app.join("app"))).unwrap();
  assert!(built.report.csp.is_empty(), "the host adds no hash beside 'unsafe-inline', so it is no trap: {}", built.report);

  let quiet = root("no-trap");
  create(&quiet, offline()).unwrap();
  let built = build(&quiet.join("app"), &Options::beside(&quiet.join("app"))).unwrap();
  assert!(built.report.csp.is_empty(), "the starting policy is not a trap: {}", built.report);
}

#[test]
fn an_application_scaffold_keeps_the_page_wide_styles() {
  let root = root("whole");
  create(&root, offline()).unwrap();
  let css = std::fs::read_to_string(root.join("app/styles/app.css")).unwrap();
  assert!(css.contains("body"), "{css}");
  let toml = std::fs::read_to_string(root.join("config/fsr.common.toml")).unwrap();
  assert!(toml.contains("127.0.0.1:3000") && toml.contains("[cache]"), "{toml}");
  let layout = std::fs::read_to_string(root.join("app/routes/layout.tsx")).unwrap();
  assert!(layout.contains("className=\"shell\"") && layout.contains("href=\"/\""), "{layout}");
}

#[test]
fn into_writes_both_halves_and_the_site_names_the_shell() {
  let base = root("into");
  let shell = base.join("portal");
  let site = base.join("docs");
  create(&shell, offline().shell(true)).unwrap();
  let created = create(&site, offline().site(Some(SiteScaffold::new("/docs".to_owned()).name(None).into(Some(shell.clone()))))).unwrap();

  let linked = created.linked.expect("the project was linked into the shell");
  assert_eq!(linked.name, "docs");
  assert_eq!(linked.artifact, "../docs");
  assert!(std::fs::read_to_string(shell.join("config/fsr.common.toml")).unwrap().contains("[sites.docs]"));
  let toml = std::fs::read_to_string(site.join("config/fsr.common.toml")).unwrap();
  assert!(toml.contains("shell = \"../portal/app/generated/shell.json\""), "{toml}");
  assert_eq!(toml.matches("[site]").count(), 1, "the section is written once: {toml}");
}

#[test]
fn a_scaffold_refused_by_the_host_s_rules_leaves_no_project() {
  for (at, name) in [("docs", None), ("/docs/", None), ("/ok", Some("BadName".to_owned()))] {
    let root = root("refused");
    let options = offline().site(Some(SiteScaffold::new(at.to_owned()).name(name).into(None)));
    assert!(create(&root, options).is_err(), "{at} was accepted");
    assert!(!root.join("config").exists(), "{at} left a project behind");
  }
}

#[test]
fn a_shell_that_is_also_a_site_is_refused() {
  let root = root("both");
  let options = offline().shell(true).site(Some(SiteScaffold::new("/x".to_owned()).name(None).into(None)));
  let refused = create(&root, options).unwrap_err().to_string();
  assert!(refused.contains("a site cannot mount sites"), "{refused}");
}

#[test]
fn a_site_with_a_direction_takes_the_framework_its_shell_serves() {
  let base = root("shell-direction");
  let shell = base.join("portal");
  let site = base.join("blog");
  create(&shell, offline().shell(true)).unwrap();
  std::fs::create_dir_all(shell.join("app/generated")).unwrap();
  let react = snapfire_fsr_cli::direction::REACT;
  std::fs::write(shell.join("app/generated/shell.json"), &format!(r#"{{"version":1,"imports":{{"react":"/static/js/vendor/react/react.bundle.mjs","react/jsx-runtime":"/static/js/vendor/react/jsx-runtime.bundle.mjs","react-dom/client":"/static/js/vendor/react-dom/client.bundle.mjs"}},"frameworks":{{"react":"{react}","react-dom":"{react}"}}}}"#)).unwrap();
  let created = create(&site, offline().with(vec!["react".to_owned()]).site(Some(SiteScaffold::new("/blog".to_owned()).name(Some("blog".to_owned())).into(Some(shell.clone()))))).unwrap();
  assert!(created.linked.is_some());
  let map: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(site.join("app/importmap.json")).unwrap()).unwrap();
  assert_eq!(map["imports"]["react"], "/static/js/vendor/react/react.bundle.mjs", "the shell's URL, taken from the contract: {map}");
  assert!(map["imports"].get("@snapfire/fsr/client/react").is_none(), "{map}");
  assert!(created.vendored.is_empty() && !site.join("app/vendor").exists(), "nothing is vendored for a package the shell serves");
  assert!(!created.next.iter().any(|s| s.starts_with("fsr add")), "nothing is left to fetch: {:?}", created.next);
}


#[test]
fn a_scaffold_is_a_development_build_where_release_env_is_development_and_a_production_one_elsewhere() {
  use snapfire_fsr_host::config::{Deployment, Loader, SESSION_KEY_PLACEHOLDER};
  for site in [None, Some(SiteScaffold::new("/docs".to_owned()).name(None).into(None))] {
    let root = root("environments");
    create(&root, offline().site(site)).unwrap();
    let load = |release_env: &str| {
      let deployment = Deployment::default().release_env(release_env.to_owned()).app_env("local".to_owned()).region(None);
      Loader::at(&root).deployment(deployment).config().unwrap()
    };
    let development = load("development");
    assert_eq!(development.server.dev, Some(true));
    assert_eq!(development.session.key, None, "a development host makes its own key");
    let production = load("production");
    assert_eq!(production.server.dev, Some(false));
    assert_eq!(production.server.static_max_age, None, "a file with no hash in its name revalidates");
    assert!(production.session.secure);
    assert_eq!(production.session.key.as_ref().map(snapfire_fsr_host::config::Secret::expose), Some(SESSION_KEY_PLACEHOLDER), "the host refuses it until a deploy replaces it");
    std::fs::remove_dir_all(&root).unwrap();
  }
}

#[test]
fn a_configuration_that_does_not_load_fails_the_build() {
  let root = root("broken");
  create(&root, offline()).unwrap();
  let config = root.join("config/fsr.common.toml");
  let text = std::fs::read_to_string(&config).unwrap();
  std::fs::write(&config, text.replacen("[server]\n", "[server]\nnot_a_key = 1\n", 1)).unwrap();
  let app = root.join("app");
  let err = build(&app, &Options::beside(&app)).err().expect("refused");
  assert!(err.to_string().contains("not_a_key"), "{err}");
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_project_with_tailwind_imports_it_in_its_own_stylesheet_and_builds_its_classes() {
  let root = root("tailwind");
  let created = create(&root, offline().with(vec!["tailwind".to_owned()])).unwrap();
  let css = std::fs::read_to_string(root.join("app/styles/app.css")).unwrap();
  assert!(css.starts_with("@import \"tailwindcss\";\n"), "{css}");
  assert!(!root.join("app/styles/tailwind.css").exists(), "the scaffold's own sheet carries it: {:?}", created.written);
  std::fs::write(root.join("app/routes/page.tsx"), "export default function Page() {\n  return <p className=\"mt-4 text-sky-600\">page</p>;\n}\n").unwrap();
  let built = build(&root.join("app"), &Options::beside(&root.join("app"))).unwrap();
  let classes = built.files.iter().find(|(name, _)| name == "generated/tailwind.classes").map(|(_, text)| text.clone()).expect("the classes file");
  assert!(classes.contains("mt-4\t") && classes.contains("text-sky-600\t"), "{classes}");
}

#[test]
fn a_site_with_tailwind_takes_its_theme_and_utilities_and_leaves_the_reset_to_the_shell() {
  let root = root("tailwind-site");
  create(&root, offline().with(vec!["tailwind".to_owned()]).site(Some(SiteScaffold::new("/docs".to_owned()).name(Some("docs".to_owned())).into(None)))).unwrap();
  let css = std::fs::read_to_string(root.join("app/styles/docs.css")).unwrap();
  assert!(css.starts_with("@import \"tailwindcss/theme\" layer(theme.root);\n@import \"tailwindcss/utilities\" layer(utilities);\n"), "{css}");
}

#[test]
fn tailwind_in_an_application_that_lists_its_styles_says_to_list_the_new_sheet() {
  let root = root("tailwind-listed");
  create(&root, offline()).unwrap();
  let config = root.join("config/fsr.common.toml");
  let text = std::fs::read_to_string(&config).unwrap().replacen("[document]\n", "[document]\nstyles = [\"/static/css/app.css\"]\n", 1);
  std::fs::write(&config, text).unwrap();
  let adopted = snapfire_fsr_cli::direction::adopt(&root.join("app"), &["tailwind".to_owned()], snapfire_fsr_cli::direction::UseOptions::default().fetch(false).example(false)).unwrap();
  assert!(root.join("app/styles/tailwind.css").is_file());
  assert!(adopted.edits.iter().any(|(file, line)| file == "config/fsr.common.toml" && line.contains("styles/tailwind.css")), "{:?}", adopted.edits);
}

#[test]
fn tailwind_in_an_application_whose_styles_are_inferred_needs_no_edit() {
  let root = root("tailwind-inferred");
  create(&root, offline()).unwrap();
  let adopted = snapfire_fsr_cli::direction::adopt(&root.join("app"), &["tailwind".to_owned()], snapfire_fsr_cli::direction::UseOptions::default().fetch(false).example(false)).unwrap();
  assert!(!adopted.edits.iter().any(|(file, _)| file == "config/fsr.common.toml"), "the document links every styles/*.css: {:?}", adopted.edits);
}

/// DEFECTS 1.302: given a relative directory, every path `fsr new` prints is relative, the configuration it pins the checker's version in included.
#[cfg(unix)]
#[test]
fn every_path_new_prints_for_a_relative_directory_is_relative() {
  use std::os::unix::fs::PermissionsExt;
  let dir = root("relative");
  std::fs::create_dir_all(&dir).unwrap();
  let checker = dir.join("snapfiretc");
  std::fs::write(&checker, "#!/bin/sh\necho 'snapfiretc 0.4.0 (TypeScript 7.0.2 by default)'\n").unwrap();
  std::fs::set_permissions(&checker, std::fs::Permissions::from_mode(0o755)).unwrap();
  let output = std::process::Command::new(env!("CARGO_BIN_EXE_fsr")).args(["new", "shop"]).current_dir(&dir).env("SNAPFIRETC", &checker).output().unwrap();
  let printed = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
  assert!(output.status.success(), "{printed}");
  assert!(printed.contains("recorded  typecheck.version = \"7.0.2\" in shop/config/fsr.common.toml"), "{printed}");
  let canonical = dir.canonicalize().unwrap();
  for line in printed.lines() {
    assert!(!line.contains(&*dir.to_string_lossy()) && !line.contains(&*canonical.to_string_lossy()), "an absolute path: {line}\n{printed}");
  }
  std::fs::remove_dir_all(&dir).unwrap();
}
