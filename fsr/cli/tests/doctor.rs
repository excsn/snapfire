//! `fsr doctor` over applications built to a temporary directory. Each check
//! is exercised both ways: the condition it reports and the shape that must
//! stay quiet, since a check that fires on a healthy application is worse than
//! no check at all.

use std::path::{Path, PathBuf};

use snapfire_fsr_cli::doctor;

static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// A minimal application: an `fsr.common.toml`, a plan and whatever else a case adds.
fn app(toml: &str, files: &[(&str, &str)]) -> PathBuf {
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-doctor-{}-{n}-{nanos}", std::process::id()));
  std::fs::create_dir_all(dir.join("app/generated")).unwrap();
  std::fs::create_dir_all(dir.join("app/routes")).unwrap();
  // a case that opens `[document]` itself supplies the title, since the table
  // may appear only once
  let document = if toml.contains("[document]") { "" } else { "[document]\ntitle = \"t\"\n" };
  std::fs::write(dir.join("fsr.common.toml"), format!("[app]\ndir = \"app\"\n[session]\nkey = \"k\"\n{document}{toml}")).unwrap();
  std::fs::write(dir.join("app/generated/plan.sexp"), PLAN).unwrap();
  for (name, source) in files {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, source).unwrap();
  }
  dir
}

const PLAN: &str = "(plan 2)\n(route / (node 0 shell#document))\n";

/// A plan whose loader reads `ctx.host`.
const HOST_PLAN: &str = "(plan 2)\n(route / (node 0 shell#document (source index)))\n(source index lowered (module routes/page.loader.ts) (body (ret (obj (h (host))))))\n";

/// A plan whose loader reads `ctx.config.analytics_id`.
const CONFIG_PLAN: &str = "(plan 2)\n(route / (node 0 shell#document (source index)))\n(source index lowered (module routes/page.loader.ts) (body (ret (obj (id (config analytics_id))))))\n";

fn findings(dir: &Path) -> Vec<String> {
  doctor::run(dir).expect("doctor runs").findings.into_iter().map(|f| f.check.to_owned()).collect()
}

fn report(dir: &Path) -> String {
  doctor::run(dir).expect("doctor runs").to_string()
}

#[test]
fn a_healthy_application_reports_nothing() {
  let dir = app("", &[]);
  let out = doctor::run(&dir).expect("runs");
  assert!(out.is_clean(), "{out}");
  assert_eq!(out.clean.len(), 22, "{out}");
  assert!(out.to_string().contains("nothing to report"), "{out}");
}

#[test]
fn a_scheme_window_over_a_route_that_streams_is_no_finding() {
  let plan = snapfire_fsr_plan::Manifest::from_text(
    r#"(plan 2)
(route /cart
  (node 0
    shell#document
    (slot content
      (node 1 routes/cart/page.tsx#default (deferred) (fallback routes/cart/loading.tsx#default)))))
"#,
  )
  .unwrap()
  .to_sexpr();
  let scheme = app("[desktop]\nserve = \"scheme\"\n", &[("app/generated/plan.sexp", &plan)]);
  assert!(findings(&scheme).is_empty(), "a scheme window streams such a route: {}", report(&scheme));
  let loopback = app("[desktop]\nname = \"Shop\"\n", &[("app/generated/plan.sexp", &plan)]);
  assert!(findings(&loopback).is_empty(), "{}", report(&loopback));
}

#[test]
fn an_origin_is_wanted_once_the_deployment_names_its_hosts() {
  let dir = app("[server]\nhosts = [\"example.com\"]\n", &[]);
  assert_eq!(findings(&dir), vec!["canonical"]);
  assert!(report(&dir).contains("example.com"), "{}", report(&dir));

  let with = app("[server]\nhosts = [\"example.com\"]\n[document]\ntitle = \"t\"\norigin = \"https://example.com\"\n", &[]);
  assert!(doctor::run(&with).unwrap().is_clean());
}

#[test]
fn a_body_reading_an_undeclared_public_key_is_reported() {
  let dir = app("", &[("app/generated/plan.sexp", CONFIG_PLAN)]);
  assert_eq!(findings(&dir), vec!["ctx.config"]);
  assert!(report(&dir).contains("`[public]` does not declare `analytics_id`"), "{}", report(&dir));

  let declared = app("[public]\nanalytics_id = \"\"\n", &[("app/generated/plan.sexp", CONFIG_PLAN)]);
  assert!(doctor::run(&declared).unwrap().is_clean(), "{}", report(&declared));
}

#[test]
fn an_origin_is_wanted_once_the_application_prerenders() {
  let dir = app("[server]\nprerender = \"dist\"\n", &[]);
  assert_eq!(findings(&dir), vec!["canonical"]);
  assert!(report(&dir).contains("prerenders"), "{}", report(&dir));
}

/// A prerender directory on an application whose every route reads the
/// request is dead configuration, and not a reason to want an origin.
#[test]
fn a_prerender_directory_nothing_can_be_written_into_is_reported_and_wants_no_origin() {
  let dir = app("[server]\nprerender = \"dist/prerender\"\nhosts = [\"example.com\"]\n[document]\ntitle = \"t\"\norigin = \"https://example.com\"\n", &[("app/generated/plan.sexp", HOST_PLAN)]);
  assert_eq!(findings(&dir), vec!["prerender"]);
  assert!(report(&dir).contains("`dist/prerender`") && report(&dir).contains("no route is prerenderable"), "{}", report(&dir));

  let unset = app("[server]\nprerender = \"dist/prerender\"\nhosts = [\"example.com\"]\n", &[("app/generated/plan.sexp", HOST_PLAN)]);
  let found = findings(&unset);
  assert!(found.contains(&"prerender".to_owned()) && found.contains(&"canonical".to_owned()), "{found:?}");
  assert!(report(&unset).contains("`server.hosts` names example.com"), "the origin is wanted for the hosts, not for a prerender that writes nothing: {}", report(&unset));
}

#[test]
fn a_body_reading_the_host_against_an_empty_list_is_reported() {
  let dir = app("", &[("app/generated/plan.sexp", HOST_PLAN)]);
  assert_eq!(findings(&dir), vec!["ctx.host"]);
  assert!(report(&dir).contains("always answers null"), "{}", report(&dir));

  let listed = app("[server]\nhosts = [\"example.com\"]\n[document]\ntitle = \"t\"\norigin = \"https://example.com\"\n", &[("app/generated/plan.sexp", HOST_PLAN)]);
  assert!(doctor::run(&listed).unwrap().is_clean(), "{}", report(&listed));
}

#[test]
fn a_site_setting_the_slot_order_is_reported() {
  let site = app("[site]\nname = \"docs\"\nat = \"/docs\"\n[store]\nslot_order = [\"content\"]\n", &[]);
  assert_eq!(findings(&site), vec!["store"]);
  assert!(report(&site).contains("the shell's `[store] slot_order`"), "{}", report(&site));
  let shell = app("[store]\nslot_order = [\"content\"]\n", &[]);
  assert!(doctor::run(&shell).unwrap().is_clean(), "{}", report(&shell));
}

#[test]
fn a_locale_with_no_catalog_is_reported() {
  let dir = app("[locales]\nsupported = [\"en\", \"fr\"]\n", &[("app/locales/en.toml", "[a]\nb = \"c\"\n")]);
  assert_eq!(findings(&dir), vec!["locales"]);
  let out = report(&dir);
  assert!(out.contains("fr") && !out.contains("names en"), "{out}");

  let both = app("[locales]\nsupported = [\"en\", \"fr\"]\n", &[("app/locales/en.toml", "[a]\nb = \"c\"\n"), ("app/locales/fr.toml", "[a]\nb = \"c\"\n")]);
  assert!(doctor::run(&both).unwrap().is_clean(), "{}", report(&both));
}

#[test]
fn a_plan_older_than_its_sources_is_reported() {
  let dir = app("", &[]);
  // touching a route after the plan is what a build leaves behind when it is
  // not re-run, so the file's own time is the check
  std::thread::sleep(std::time::Duration::from_millis(20));
  std::fs::write(dir.join("app/routes/page.tsx"), "export default function P() { return <p/>; }\n").unwrap();
  assert_eq!(findings(&dir), vec!["stale"]);
  assert!(report(&dir).contains("`routes/`"), "{}", report(&dir));
}

#[test]
fn a_missing_plan_is_reported_rather_than_failing_every_check() {
  let dir = app("", &[]);
  std::fs::remove_file(dir.join("app/generated/plan.sexp")).unwrap();
  let out = doctor::run(&dir).expect("doctor still runs without a plan");
  assert_eq!(out.findings.iter().map(|f| f.check).collect::<Vec<_>>(), vec!["stale"]);
  assert!(out.to_string().contains("does not exist"), "{out}");
}

#[test]
fn an_import_map_naming_an_unvendored_package_is_reported() {
  let dir = app(
    "[document]\ntitle = \"t\"\nimport_map = \"importmap.json\"\n",
    &[("app/importmap.json", r#"{"imports":{"react":"/static/js/vendor/react/react.js"}}"#)],
  );
  assert_eq!(findings(&dir), vec!["vendor"]);
  assert!(report(&dir).contains("react"), "{}", report(&dir));

  let vendored = app(
    "[document]\ntitle = \"t\"\nimport_map = \"importmap.json\"\n",
    &[
      ("app/importmap.json", r#"{"imports":{"react":"/static/js/vendor/react/react.js"}}"#),
      ("app/vendor/react/react.js", "export default 1;\n"),
    ],
  );
  assert!(doctor::run(&vendored).unwrap().is_clean(), "{}", report(&vendored));
}

#[test]
fn the_client_the_binary_serves_needs_no_file_under_a_static_root() {
  let embedded = app(
    "[document]\ntitle = \"t\"\nimport_map = \"importmap.json\"\n",
    &[
      ("app/importmap.json", r#"{"imports":{"@snapfire/fsr/client":"/static/js/fsr/index.js"}}"#),
      ("app/public/robots.txt", "User-agent: *\n"),
    ],
  );
  assert!(doctor::run(&embedded).unwrap().is_clean(), "{}", report(&embedded));

  let own = app(
    "[document]\ntitle = \"t\"\nimport_map = \"importmap.json\"\n[[static]]\ndir = \"client\"\nroute = \"/static/js/fsr\"\n",
    &[("app/importmap.json", r#"{"imports":{"@snapfire/fsr/client":"/static/js/fsr/index.js"}}"#), ("app/client/.keep", "")],
  );
  assert_eq!(findings(&own), vec!["vendor"], "{}", report(&own));
}

/// A tree laid out the way `fsr bundle` writes one: the configuration under `config/` with `fsr.bundle.toml` serving the vendored files from `serve/`.
fn deploy_tree(files: &[(&str, &str)]) -> PathBuf {
  let dir = app("", &[]);
  std::fs::remove_file(dir.join("fsr.common.toml")).unwrap();
  let config = "[app]\ndir = \"app\"\n[session]\nkey = \"k\"\n[document]\ntitle = \"t\"\nimport_map = \"importmap.json\"\n";
  let bundle = "[[static]]\ndir = \"../serve/static/js/vendor\"\nroute = \"/static/js/vendor\"\n";
  for (name, source) in [("config/fsr.common.toml", config), ("config/fsr.bundle.toml", bundle), ("app/importmap.json", r#"{"imports":{"react":"/static/js/vendor/react/react.js"}}"#)].iter().chain(files) {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, source).unwrap();
  }
  dir
}

#[test]
fn a_deploy_tree_is_checked_where_it_serves_the_vendored_files_and_not_by_file_times() {
  let tree = deploy_tree(&[("serve/static/js/vendor/react/react.js", "export default 1;\n")]);
  std::thread::sleep(std::time::Duration::from_millis(20));
  std::fs::write(tree.join("app/routes/page.tsx"), "export default function P() { return <p/>; }\n").unwrap();
  assert!(doctor::run(&tree).unwrap().is_clean(), "{}", report(&tree));

  let missing = deploy_tree(&[]);
  assert!(findings(&missing).contains(&"vendor".to_owned()), "{}", report(&missing));
}

#[test]
fn an_import_map_that_is_absent_or_malformed_is_reported() {
  let missing = app("[document]\ntitle = \"t\"\nimport_map = \"importmap.json\"\n", &[]);
  assert_eq!(findings(&missing), vec!["vendor"]);
  assert!(report(&missing).contains("does not exist"), "{}", report(&missing));

  let broken = app("[document]\ntitle = \"t\"\nimport_map = \"importmap.json\"\n", &[("app/importmap.json", "{ not json")]);
  assert_eq!(findings(&broken), vec!["vendor"]);
  assert!(report(&broken).contains("is not JSON"), "{}", report(&broken));
}

#[test]
fn a_render_setting_is_reported_as_gone() {
  let dir = app("[server]\nrender = \"islands\"\n", &[]);
  assert_eq!(findings(&dir), vec!["render"]);
  assert!(report(&dir).contains("`server.render` is gone"), "{}", report(&dir));
}

#[test]
fn several_findings_are_all_reported_and_counted() {
  let dir = app(
    "[server]\nhosts = [\"example.com\"]\nrender = \"islands\"\n[locales]\nsupported = [\"fr\"]\n",
    &[],
  );
  let out = doctor::run(&dir).expect("runs");
  assert_eq!(out.findings.iter().map(|f| f.check).collect::<Vec<_>>(), vec!["canonical", "locales", "render"]);
  assert!(out.to_string().contains("3 of 22 checks"), "{out}");
  assert!(!out.is_clean());
}

/// Every finding names what to do, since a report that only says what is wrong
/// is a report nobody acts on.
#[test]
fn every_finding_carries_a_remedy() {
  let dir = app(
    "[server]\nhosts = [\"example.com\"]\nrender = \"islands\"\n[document]\ntitle = \"t\"\nimport_map = \"importmap.json\"\n[locales]\nsupported = [\"fr\"]\n",
    &[],
  );
  let out = doctor::run(&dir).expect("runs");
  assert!(!out.findings.is_empty());
  for finding in &out.findings {
    assert!(!finding.remedy.trim().is_empty(), "{} has no remedy", finding.check);
    assert!(!finding.what.trim().is_empty(), "{} says nothing", finding.check);
  }
}

#[test]
fn a_directory_with_no_configuration_is_an_error_rather_than_a_finding() {
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-doctor-none-{}", std::process::id()));
  std::fs::create_dir_all(&dir).unwrap();
  assert!(doctor::run(&dir).is_err());
}

/// A shell with one mounted site and the site's own artifact beside it.
fn shell(sites_toml: &str, site_toml: &str, site_files: &[(&str, &str)]) -> PathBuf {
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-doctor-shell-{}-{n}-{nanos}", std::process::id()));
  std::fs::create_dir_all(root.join("app/generated")).unwrap();
  std::fs::create_dir_all(root.join("app/routes")).unwrap();
  std::fs::write(root.join("fsr.common.toml"), format!("[app]\ndir = \"app\"\n[document]\ntitle = \"t\"\n[session]\nkey = \"k\"\n[sites]\nroot = \"sites\"\n{sites_toml}")).unwrap();
  std::fs::write(root.join("app/generated/plan.sexp"), PLAN).unwrap();

  let site = root.join("sites/billing/1.0.0");
  std::fs::create_dir_all(site.join("app/generated")).unwrap();
  std::fs::create_dir_all(site.join("app/routes")).unwrap();
  std::fs::write(site.join("fsr.common.toml"), format!("[app]\ndir = \"app\"\n[document]\ntitle = \"b\"\n[session]\nkey = \"k\"\n[site]\nname = \"billing\"\nat = \"/billing\"\n{site_toml}")).unwrap();
  std::fs::write(site.join("app/generated/plan.sexp"), PLAN).unwrap();
  for (name, source) in site_files {
    let path = site.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, source).unwrap();
  }
  root
}

const MOUNT: &str = "[sites.billing]\nartifact = \"billing@1.0.0\"\n";

#[test]
fn a_mount_that_pins_no_hash_is_reported() {
  let dir = shell(MOUNT, "", &[]);
  let out = doctor::run(&dir).expect("runs");
  let text = out.to_string();
  assert!(text.contains("pins no hash"), "{text}");
  assert!(text.contains("fsr sites hash"), "{text}");
}

/// A mount naming a path rather than a version is a linked working tree, which
/// changes on every build. Asking that to be pinned would be asking for a pin
/// that is stale by the next one.
#[test]
fn a_linked_working_tree_is_not_asked_to_pin() {
  let dir = shell("[sites.billing]\nartifact = \"sites/billing/1.0.0\"\n", "", &[]);
  let text = doctor::run(&dir).expect("runs").to_string();
  assert!(!text.contains("pins no hash"), "{text}");
}

#[test]
fn a_site_whose_plan_is_older_than_its_routes_is_reported() {
  let dir = shell(MOUNT, "", &[]);
  std::thread::sleep(std::time::Duration::from_millis(20));
  std::fs::write(dir.join("sites/billing/1.0.0/app/routes/page.tsx"), "export default function P() { return <p/>; }\n").unwrap();
  let text = doctor::run(&dir).expect("runs").to_string();
  assert!(text.contains("the site `billing` has a plan older than `routes/`"), "{text}");
}

#[test]
fn a_site_with_no_plan_is_reported() {
  let dir = shell(MOUNT, "", &[]);
  std::fs::remove_file(dir.join("sites/billing/1.0.0/app/generated/plan.sexp")).unwrap();
  let text = doctor::run(&dir).expect("runs").to_string();
  assert!(text.contains("the site `billing` has no plan"), "{text}");
}

/// An artifact under the root that the table never names is what an install
/// leaves behind.
#[test]
fn an_unmounted_artifact_under_the_root_is_reported() {
  let dir = shell(MOUNT, "", &[]);
  std::fs::create_dir_all(dir.join("sites/billing/0.9.0/app")).unwrap();
  std::fs::create_dir_all(dir.join("sites/invoices/2.0.0/app")).unwrap();
  let text = doctor::run(&dir).expect("runs").to_string();
  assert!(text.contains("billing@0.9.0") && text.contains("invoices@2.0.0"), "{text}");
  assert!(text.contains("2 sits under the sites root"), "{text}");
}

/// A shell whose mount points at nothing is a host that will not start, and
/// the check exists to say so before the deploy.
#[test]
fn a_mount_pointing_at_nothing_is_reported_as_a_refusal_to_start() {
  let dir = shell("[sites.missing]\nartifact = \"missing@1.0.0\"\n", "", &[]);
  let text = doctor::run(&dir).expect("runs").to_string();
  assert!(text.contains("will refuse to start"), "{text}");
}

#[test]
fn a_shell_with_no_sites_table_reports_nothing_about_sites() {
  let dir = app("", &[]);
  let out = doctor::run(&dir).expect("runs");
  assert!(out.clean.contains(&"sites"), "{out}");
}

#[test]
fn a_static_root_with_no_directory_is_reported() {
  let dir = app("[[static]]\nroute = \"/assets\"\ndir = \"public\"\n", &[]);
  assert_eq!(findings(&dir), vec!["statics"]);
  assert!(report(&dir).contains("/assets"), "{}", report(&dir));

  let there = app("[[static]]\nroute = \"/assets\"\ndir = \"public\"\n", &[("app/public/x.css", "a{}")]);
  assert!(doctor::run(&there).unwrap().is_clean(), "{}", report(&there));
}

/// A pin the artifact has moved out from under is the common sites failure,
/// and it gets the answer for that rather than the generic one.
#[test]
fn a_pin_the_artifact_no_longer_matches_is_reported_with_how_to_repin() {
  let dir = shell("[sites.billing]\nartifact = \"billing@1.0.0\"\nhash = \"0000000000000000\"\n", "", &[]);
  let out = doctor::run(&dir).expect("runs");
  let text = out.to_string();
  assert!(text.contains("will refuse to start"), "{text}");
  assert!(text.contains("pinned 0000000000000000"), "{text}");
  assert!(text.contains("moved under its pin"), "{text}");
  assert!(text.contains("fsr sites pin"), "{text}");
}

/// A mount pointing at nothing is a different fault, so it gets different advice.
#[test]
fn a_mount_pointing_at_nothing_is_not_told_to_repin() {
  let dir = shell("[sites.missing]\nartifact = \"missing@1.0.0\"\n", "", &[]);
  let text = doctor::run(&dir).expect("runs").to_string();
  assert!(text.contains("will refuse to start"), "{text}");
  assert!(!text.contains("moved under its pin"), "{text}");
  assert!(text.contains("fsr sites unlink"), "{text}");
}

/// A client's document is imported at boot and no other check names it, so a
/// tree that would not carry it is the one thing this check is for.
#[test]
fn a_client_document_that_would_not_ship_is_reported() {
  let dir = app("[clients.billing]\nbase_url = \"https://b\"\n", &[]);
  assert_eq!(findings(&dir), vec!["tree"]);
  let out = report(&dir);
  assert!(out.contains("app/clients/billing.openapi.json"), "{out}");

  let dir = app(
    "[clients.billing]\nbase_url = \"https://b\"\n",
    &[("app/clients/billing.openapi.json", "{}")],
  );
  std::fs::write(dir.join("app/generated/plan.sexp"), PLAN).unwrap();
  assert!(findings(&dir).is_empty(), "{}", report(&dir));
}

/// A route that would place a file outside the tree is refused by the layout,
/// and the doctor says so before `fsr bundle` gets there.
#[test]
fn a_route_that_leaves_the_tree_is_reported() {
  let dir = app("[[static]]\nroute = \"/../outside\"\ndir = \"public\"\n", &[("app/public/a.css", "a{}")]);
  assert_eq!(findings(&dir), vec!["tree"]);
  let out = report(&dir);
  assert!(out.contains("cannot be laid out") && out.contains("outside the tree"), "{out}");
}

/// A static root returns rather than falling through, so a route under one can
/// never run. The boot refuses a route two plans both claim and is silent
/// about this pair.
#[test]
fn a_static_root_swallowing_a_route_is_reported() {
  const CART: &str = "(plan 2)\n(route / (node 0 shell#document))\n(route /cart (node 1 shell#document))\n";
  let dir = app(
    "[[static]]\nroute = \"/cart\"\ndir = \"public\"\n",
    &[("app/public/a.css", "a{}"), ("app/generated/plan.sexp", CART)],
  );
  assert_eq!(findings(&dir), vec!["shadow"]);
  let out = report(&dir);
  assert!(out.contains("/cart") && out.contains("never runs"), "{out}");

  // A static root on a prefix of its own takes nothing from the plan.
  let dir = app(
    "[[static]]\nroute = \"/assets\"\ndir = \"public\"\n",
    &[("app/public/a.css", "a{}"), ("app/generated/plan.sexp", CART)],
  );
  assert!(findings(&dir).is_empty(), "{}", report(&dir));
}

/// Only an `[auth]` provider writes a token into custody, so a client asking
/// for one without a provider sends nothing.
#[test]
fn a_bearer_client_with_no_auth_provider_is_reported() {
  let bearer = |toml: &str, files: &[(&str, &str)]| {
    let dir = app(toml, files);
    std::fs::write(dir.join("app/generated/plan.sexp"), PLAN).unwrap();
    (findings(&dir), report(&dir))
  };

  let (found, out) = bearer(
    "[clients.ledger]\nbase_url = \"https://l\"\nbearer = true\n",
    &[("app/clients/ledger.openapi.json", OPENAPI)],
  );
  assert_eq!(found, vec!["bearer"], "{out}");
  assert!(out.contains("ledger") && out.contains("in custody"), "{out}");

  let (found, out) = bearer(
    "[auth]\nprovider = \"file\"\nusers = \"users.toml\"\n[clients.ledger]\nbase_url = \"https://l\"\nbearer = true\n",
    &[("app/clients/ledger.openapi.json", OPENAPI), ("users.toml", "[alice]\npassword = \"x\"\n")],
  );
  assert!(!found.contains(&"bearer".to_owned()), "{out}");

  // A client that asks for no token is not asked about a provider.
  let (found, out) = bearer(
    "[clients.ledger]\nbase_url = \"https://l\"\n",
    &[("app/clients/ledger.openapi.json", OPENAPI)],
  );
  assert!(!found.contains(&"bearer".to_owned()), "{out}");
}

/// A cache tag is a string two sides spell. A mismatch is a stale page
/// rather than an error.
#[test]
fn a_cache_tag_only_one_side_names_is_reported() {
  let contract = |cached: &str, writes: &str| {
    format!(
      r#"{{"services":{{"ledger":{{"methods":{{"list":{{"params":[],"returns":{{"named":"Row"}}{cached}}},"pay":{{"params":[],"returns":{{"named":"Row"}}{writes}}}}}}}}}}}"#
    )
  };
  let of = |cached: &str, writes: &str| {
    let dir = app("", &[("app/generated/contracts/ledger.json", &contract(cached, writes))]);
    std::fs::write(dir.join("app/generated/plan.sexp"), PLAN).unwrap();
    (findings(&dir), report(&dir))
  };

  // A typo either way leaves a written tag nothing caches.
  let (found, out) = of(r#","cache":{"ttl":"30s","tags":["invoices"]}"#, r#","writes":["invoice"]"#);
  assert_eq!(found, vec!["cache.tags"], "{out}");
  assert!(out.contains("invoice is dropped by a call and cached by none"), "{out}");

  let (found, out) = of(r#","cache":{"ttl":"30s","tags":["invoice"]}"#, r#","writes":["invoices"]"#);
  assert_eq!(found, vec!["cache.tags"], "{out}");
  assert!(out.contains("invoices is dropped by a call and cached by none"), "{out}");

  // Spelled the same on both sides, nothing to say.
  let (found, out) = of(r#","cache":{"ttl":"30s","tags":["invoices"]}"#, r#","writes":["invoices"]"#);
  assert!(found.is_empty(), "{out}");

  // A read-only service expires by ttl and writes nothing, which is a design
  // rather than a defect.
  let (found, out) = of(r#","cache":{"ttl":"30s","tags":["invoices"]}"#, "");
  assert!(found.is_empty(), "{out}");
}

const OPENAPI: &str = r#"{"openapi":"3.0.0","info":{"title":"ledger","version":"1"},"paths":{}}"#;

#[test]
fn a_link_inside_prebuilt_markup_is_checked_like_one_in_an_element() {
  let plan = |markup: &str| {
    format!("(plan 2)\n(route / (node 0 shell#document))\n(component routes/page.tsx#default\n  (render (<> (el div () (marker {markup:?})))))\n")
  };
  let of = |markup: &str| {
    let dir = app("", &[("app/generated/plan.sexp", &plan(markup))]);
    (findings(&dir), report(&dir))
  };

  let (found, out) = of("<p class=\"lead\"><a class=\"x\" href=\"/about?from=home&amp;x=1\">go</a> and <a href=\"/\">home</a></p>");
  assert_eq!(found, vec!["links"], "{out}");
  assert!(out.contains("/about") && !out.contains("from=home"), "{out}");

  let (found, out) = of("<p><a href=\"https://example.com/about\">away</a><a href=\"//cdn.example.com/x\">cdn</a><area href=\"/nope\"></p>");
  assert!(!found.contains(&"links".to_owned()), "{out}");
}

/// A literal internal link against everything the deployment answers. Nothing
/// here needs a crawler: the plan already holds the link and the routes.
#[test]
fn a_link_to_a_path_nothing_answers_is_reported() {
  let plan = |href: &str| {
    format!(
      "(plan 2)\n(route / (node 0 shell#document))\n(route |/product/{{id}}| (node 1 shell#document))\n\
       (handler export~csv.GET GET /export.csv lowered (module routes/export.csv/route.ts) (body (ret \"id\")))\n\
       (component routes/page.tsx#default\n  (render (el a ((href \"{href}\")) \"go\")))\n"
    )
  };
  let of = |toml: &str, href: &str, files: &[(&str, &str)]| {
    let mut all: Vec<(&str, String)> = files.iter().map(|(a, b)| (*a, (*b).to_owned())).collect();
    all.push(("app/generated/plan.sexp", plan(href)));
    let borrowed: Vec<(&str, &str)> = all.iter().map(|(a, b)| (*a, b.as_str())).collect();
    let dir = app(toml, &borrowed);
    (findings(&dir), report(&dir))
  };

  let (found, out) = of("", "/about", &[]);
  assert_eq!(found, vec!["links"], "{out}");
  assert!(out.contains("/about"), "{out}");

  // A route with a parameter answers the path that fills it.
  let (found, out) = of("", "/product/9", &[]);
  assert!(!found.contains(&"links".to_owned()), "{out}");

  // A route handler answers its path, a file name in it or not.
  let (found, out) = of("", "/export.csv", &[]);
  assert!(!found.contains(&"links".to_owned()), "{out}");

  // A route the application registers in Rust is declared, so the doctor answers it.
  let (found, out) = of("[[route]]\npattern = \"/about\"\n", "/about", &[]);
  assert!(!found.contains(&"links".to_owned()), "{out}");
  let (found, out) = of("[[route]]\npattern = \"/about/{section}\"\n", "/about/team", &[]);
  assert!(!found.contains(&"links".to_owned()), "{out}");

  // A path under a static root is answered from the directory.
  let (found, out) = of(
    "[[static]]\nroute = \"/assets\"\ndir = \"public\"\n",
    "/assets/logo.svg",
    &[("app/public/logo.svg", "<svg/>")],
  );
  assert!(!found.contains(&"links".to_owned()), "{out}");

  // A locale prefix is stripped before the route is looked for, the way the
  // host strips one.
  let (found, out) = of("[locales]\nsupported = [\"en\", \"fr\"]\n", "/fr/product/9", &[("app/locales/fr.toml", "a = \"b\"\n"), ("app/locales/en.toml", "a = \"b\"\n")]);
  assert!(!found.contains(&"links".to_owned()), "{out}");

  // A query or a fragment is not part of the path.
  let (found, out) = of("", "/product/9?ref=home", &[]);
  assert!(!found.contains(&"links".to_owned()), "{out}");

  // Another origin is nobody's business here.
  let (found, out) = of("", "https://example.com/about", &[]);
  assert!(!found.contains(&"links".to_owned()), "{out}");
}

/// The root at `/` inferred from `public/` answers a path that names a file
/// in it and nothing else.
#[test]
fn a_link_to_a_file_under_public_is_answered() {
  let plan = |href: &str| {
    format!("(plan 2)\n(route / (node 0 shell#document))\n(component routes/page.tsx#default\n  (render (el a ((href \"{href}\")) \"go\")))\n")
  };
  let of = |href: &str| {
    let plan = plan(href);
    let dir = app("", &[("app/generated/plan.sexp", plan.as_str()), ("app/public/llms.txt", "# llms\n"), ("app/public/docs/guide.txt", "guide\n")]);
    (findings(&dir), report(&dir))
  };

  let (found, out) = of("/llms.txt");
  assert!(!found.contains(&"links".to_owned()), "{out}");
  let (found, out) = of("/docs/guide.txt?v=2");
  assert!(!found.contains(&"links".to_owned()), "{out}");

  let (found, out) = of("/missing.txt");
  assert_eq!(found, vec!["links"], "{out}");
  assert!(out.contains("/missing.txt"), "{out}");

  // A directory under the root is not a file it answers.
  let (found, out) = of("/docs");
  assert_eq!(found, vec!["links"], "{out}");
}

/// A site's links reach into a shell it cannot see. The shell it was built
/// against need not be the one it runs in.
#[test]
fn a_sites_links_are_not_checked() {
  let dir = app(
    "[site]\nname = \"billing\"\nat = \"/billing\"\nshell = \"../shell/app/generated/shell.json\"\n",
    &[(
      "app/generated/plan.sexp",
      "(plan 2)\n(route /billing (node 0 shell#document))\n(component routes/page.tsx#default\n  (render (el a ((href \"/help\")) \"help\")))\n",
    )],
  );
  assert!(!findings(&dir).contains(&"links".to_owned()), "{}", report(&dir));
}

/// The host adds no hash to a directive that allows `'unsafe-inline'`, so the pair breaks nothing.
#[test]
fn unsafe_inline_beside_an_import_map_is_quiet() {
  let dir = app(
    "[document]\ntitle = \"t\"\nimport_map = \"importmap.json\"\n[document.csp]\nscript-src = [\"'self'\", \"'unsafe-inline'\"]\n",
    &[("app/importmap.json", r#"{"imports":{}}"#)],
  );
  assert!(!findings(&dir).contains(&"csp".to_owned()), "{}", report(&dir));
}

#[test]
fn unsafe_inline_without_an_import_map_is_quiet() {
  let dir = app("[document]\ntitle = \"t\"\n[document.csp]\nscript-src = [\"'self'\", \"'unsafe-inline'\"]\n", &[]);
  assert!(!findings(&dir).contains(&"csp".to_owned()), "{}", report(&dir));
}

#[test]
fn strict_dynamic_is_reported() {
  let dir = app("[document]\ntitle = \"t\"\n[document.csp]\nscript-src = [\"'self'\", \"'strict-dynamic'\"]\n", &[]);
  assert!(findings(&dir).contains(&"csp".to_owned()), "{}", report(&dir));
  assert!(report(&dir).contains("strict-dynamic"), "{}", report(&dir));
}

#[test]
fn a_report_only_policy_is_checked_the_same_way() {
  let dir = app(
    "[document]\ntitle = \"t\"\nimport_map = \"importmap.json\"\n[document.csp_report_only]\nscript-src = [\"'self'\", \"'strict-dynamic'\"]\n",
    &[("app/importmap.json", r#"{"imports":{}}"#)],
  );
  assert!(report(&dir).contains("csp_report_only"), "{}", report(&dir));
}

#[test]
fn an_ordinary_policy_is_quiet() {
  let dir = app(
    "[document]\ntitle = \"t\"\nimport_map = \"importmap.json\"\n[document.csp]\nscript-src = [\"'self'\"]\nobject-src = [\"'none'\"]\n",
    &[("app/importmap.json", r#"{"imports":{}}"#)],
  );
  assert!(!findings(&dir).contains(&"csp".to_owned()), "{}", report(&dir));
}

#[test]
fn a_mounted_site_leaves_the_policy_to_its_shell() {
  let dir = app(
    "[document]\ntitle = \"t\"\nimport_map = \"importmap.json\"\n[site]\nname = \"docs\"\nat = \"/docs\"\n[document.csp]\nscript-src = [\"'strict-dynamic'\"]\n",
    &[("app/importmap.json", r#"{"imports":{}}"#)],
  );
  assert!(!findings(&dir).contains(&"csp".to_owned()), "{}", report(&dir));
}

#[test]
fn no_policy_at_all_is_quiet() {
  let dir = app("", &[]);
  assert!(!findings(&dir).contains(&"csp".to_owned()), "{}", report(&dir));
}

/// An application whose manifest names one AVIF original, `with_xmp` deciding whether its file carries a packet.
fn with_avif(toml: &str, with_xmp: bool) -> PathBuf {
  let dir = app(toml, &[]);
  std::fs::create_dir_all(dir.join("app/src/img")).unwrap();
  let mut avif = b"\x00\x00\x00\x1cftypavif\x00\x00\x00\x00avifmif1miaf".to_vec();
  if with_xmp {
    avif.extend(b"<x:xmpmeta><rdf:Description exif:GPSLatitude=\"51,30N\"/></x:xmpmeta>");
  }
  std::fs::write(dir.join("app/src/img/shot.avif"), avif).unwrap();
  let manifest = r#"{"version":1,"images":{"widths":[],"formats":[]},"entries":[{"source":"src/img/shot.avif","src":"/static/js/app/src/img/shot.0.avif","path":"src/img/shot.0.avif","hash":"0","width":1,"height":1,"passthrough":true}]}"#;
  std::fs::write(dir.join("app/generated/assets.json"), manifest).unwrap();
  dir
}

#[test]
fn an_avif_original_carrying_metadata_is_reported_since_the_build_does_not_strip_one() {
  let found = report(&with_avif("", true));
  assert!(found.contains("src/img/shot.avif carries EXIF or XMP metadata"), "{found}");
  assert!(!findings(&with_avif("", false)).contains(&"images".to_owned()), "an AVIF with nothing to strip is fine");
  assert!(!findings(&with_avif("[images]\nstrip = false\n", true)).contains(&"images".to_owned()), "an application serving its originals as saved chose to");
}

#[test]
fn verbose_names_each_check_that_found_nothing() {
  let dir = app("", &[]);
  let out = doctor::run(&dir).unwrap();
  assert!(out.is_clean(), "{out}");
  let quiet = out.to_string();
  let verbose = out.verbose().to_string();
  for check in &out.clean {
    assert!(verbose.lines().any(|l| l.starts_with(check) && l.ends_with("nothing to report")), "{check}: {verbose}");
  }
  assert_eq!(quiet.lines().count(), 1, "{quiet}");
  assert!(verbose.ends_with(&quiet), "{verbose}");
}

fn production() -> doctor::DoctorOptions {
  doctor::DoctorOptions::default().deployment(snapfire_fsr_host::config::Deployment::default().release_env("production".to_owned()))
}

#[test]
fn the_deployment_doctor_is_named_is_the_ladder_it_checks() {
  let dir = app("", &[("fsr.production.toml", "[server]\nlisten = 5\n")]);
  assert!(doctor::run(&dir).is_ok(), "development does not read fsr.production.toml");
  let error = doctor::run_with(&dir, &production()).expect_err("production's overlay is wrong").to_string();
  assert!(error.contains("server"), "{error}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_value_the_files_leave_to_the_environment_is_expected_and_missing_only_at_runtime() {
  let dir = app("", &[("fsr.production.toml", "[session]\nkey = \"replace-this-with-a-generated-key\"\n")]);
  let ci = doctor::run_with(&dir, &production()).expect("runs");
  assert!(ci.is_clean(), "{ci}");
  assert_eq!(ci.expected, ["session.key: the files hold the placeholder; this deployment needs C5_SESSION__KEY when it starts"], "{ci}");
  assert!(ci.to_string().contains("expects      session.key"), "{ci}");
  let runtime = doctor::run_with(&dir, &production().runtime(true)).expect("runs");
  assert_eq!(runtime.findings.iter().map(|f| f.check).collect::<Vec<_>>(), ["runtime"], "{runtime}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_value_a_file_of_the_deployment_sets_is_neither_expected_nor_missing() {
  let dir = app("", &[("fsr.production.toml", "[session]\nkey = \"a-real-key-for-production\"\n")]);
  let ci = doctor::run_with(&dir, &production()).expect("runs");
  assert!(ci.is_clean() && ci.expected.is_empty(), "{ci}");
  let runtime = doctor::run_with(&dir, &production().runtime(true)).expect("runs");
  assert!(runtime.is_clean(), "{runtime}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_section_one_edit_from_the_hosts_own_is_reported_as_a_misspelling() {
  let dir = app("[sesion]\nttl = \"1h\"\n[metrics]\nenabled = true\n", &[]);
  let out = doctor::run(&dir).expect("runs");
  assert_eq!(out.findings.iter().map(|f| f.check).collect::<Vec<_>>(), ["sections"], "{out}");
  assert!(out.to_string().contains("[sesion]") && out.to_string().contains("[session]"), "{out}");
  assert!(!out.to_string().contains("[metrics]"), "an application's own section is not a misspelling: {out}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_secret_this_machine_cannot_decrypt_is_expected_and_the_deployment_refuses_it_at_runtime() {
  let secret = "[session.key]\n\".c5encval\" = [\"ecies_x25519\", \"absent_key\", \"AAAA\"]\n";
  let dir = app("", &[("fsr.production.toml", secret)]);
  let ci = doctor::run_with(&dir, &production()).expect("a check machine without the key still runs");
  assert!(ci.is_clean(), "{ci}");
  assert_eq!(ci.expected, ["session.key: encrypted in the files; this deployment needs the key that decrypts it when it starts"], "{ci}");
  let error = doctor::run_with(&dir, &production().runtime(true)).expect_err("the deployment itself refuses it").to_string();
  assert!(error.contains("does not decrypt"), "{error}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_secret_no_client_sends_and_one_named_like_a_public_key_are_reported() {
  let dir = app("[secrets.cms]\n[secrets.maps]\n[public]\nmaps = \"x\"\n[clients.shop]\ntransport = \"mock\"\ncredential = { secret = \"cms\" }\n", &[("app/clients/shop.openapi.json", "{\"openapi\":\"3.0.3\",\"info\":{\"title\":\"s\",\"version\":\"1\"},\"paths\":{}}"), ("app/clients/shop.mock.json", "{}")]);
  let out = doctor::run(&dir).expect("runs");
  let secrets: Vec<&str> = out.findings.iter().filter(|f| f.check == "secrets").map(|f| f.what.as_str()).collect();
  assert_eq!(secrets.len(), 2, "{out}");
  let text = out.to_string();
  assert!(text.contains("[secrets.maps] is declared and no client sends it"), "{text}");
  assert!(!text.contains("[secrets.cms] is declared"), "a mock client still names its secret: {text}");
  assert!(text.contains("`public.maps` shares its name with [secrets.maps]"), "{text}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_secret_a_client_sends_is_expected_from_the_deployments_environment() {
  let dir = app("[secrets.cms]\ndescription = \"the CMS token\"\n[clients.cms]\nbase_url = \"http://127.0.0.1:1\"\ncredential = { secret = \"cms\" }\n", &[("clients/cms.openapi.json", "{\"openapi\":\"3.0.3\",\"info\":{\"title\":\"c\",\"version\":\"1\"},\"paths\":{}}")]);
  let ci = doctor::run_with(&dir, &production()).expect("runs");
  assert!(ci.expected.contains(&"secrets.cms.value: no file sets it; this deployment needs C5_SECRETS__CMS__VALUE when it starts".to_owned()), "{ci}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_pwa_no_browser_would_install_is_reported_with_what_it_lacks() {
  let small = app("[pwa]\nname = \"Trails\"\n", &[("app/icons/favicon-32x32.png", "x")]);
  assert!(findings(&small).contains(&"pwa".to_owned()), "{}", report(&small));
  assert!(report(&small).contains("144x144"), "{}", report(&small));

  let large = app("[pwa]\nname = \"Trails\"\n", &[("app/icons/android-chrome-192x192.png", "x")]);
  assert!(!findings(&large).contains(&"pwa".to_owned()), "{}", report(&large));
  let any = app("[pwa]\nname = \"Trails\"\n", &[("app/icons/logo.svg", "<svg/>")]);
  assert!(!findings(&any).contains(&"pwa".to_owned()), "an SVG of any size installs: {}", report(&any));

  let own = app("[pwa]\nfile = \"pwa.json\"\n", &[("app/pwa.json", r#"{"start_url":"/","icons":[{"src":"/i.png","sizes":"192x192"}]}"#)]);
  let said = report(&own);
  assert!(findings(&own).contains(&"pwa".to_owned()) && said.contains("`id`") && said.contains("`name`"), "{said}");
}


/// DEFECTS 1.411.
#[test]
fn a_plan_older_than_any_directory_a_build_reads_is_reported() {
  for source in snapfire_fsr_lower::BUILT_DIRS {
    let dir = app("", &[]);
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::create_dir_all(dir.join("app").join(source)).unwrap();
    std::fs::write(dir.join("app").join(source).join("changed.ts"), "export const changed = true;\n").unwrap();
    assert_eq!(findings(&dir), vec!["stale"], "a change under `{source}/`");
    assert!(report(&dir).contains(&format!("`{source}/`")), "{}", report(&dir));
  }
}
