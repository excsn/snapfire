use std::path::{Path, PathBuf};

use snapfire_fsr_cli::new::{create, NewOptions};
use snapfire_fsr_cli::sites;

static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn root(tag: &str) -> PathBuf {
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-sites-{}-{n}-{tag}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  dir
}

/// A shell and a site scaffolded side by side, so the relative paths a link
/// writes have somewhere to point.
fn pair(tag: &str) -> (PathBuf, PathBuf) {
  let base = root(tag);
  let shell = base.join("shell");
  let site = base.join("handbook");
  create(&shell, NewOptions::default().fetch(false)).unwrap();
  create(&site, NewOptions::default().fetch(false)).unwrap();
  (shell, site)
}

fn config(project: &Path) -> String {
  std::fs::read_to_string(project.join("config/fsr.common.toml")).unwrap()
}

#[test]
fn a_link_writes_both_halves_and_the_paths_point_at_each_other() {
  let (shell, site) = pair("link");
  let linked = sites::link(&shell, &site, "/examples/handbook", None).unwrap();

  assert_eq!(linked.name, "handbook");
  assert_eq!(linked.artifact, "../handbook");
  assert_eq!(linked.shell_json, "../shell/app/generated/shell.json");
  assert!(!linked.site_kept);

  let site_toml = config(&site);
  assert!(site_toml.contains("[site]"), "{site_toml}");
  assert!(site_toml.contains("name = \"handbook\""), "{site_toml}");
  assert!(site_toml.contains("at = \"/examples/handbook\""), "{site_toml}");
  assert!(site_toml.contains("shell = \"../shell/app/generated/shell.json\""), "{site_toml}");
  assert!(config(&shell).contains("[sites.handbook]"), "{}", config(&shell));

  let rows = sites::list(&shell).unwrap();
  assert_eq!(rows.len(), 1);
  assert_eq!(rows[0].name, "handbook");
  assert_eq!(rows[0].at.as_deref(), Some("/examples/handbook"));
  assert_eq!(rows[0].note.as_deref(), None, "the row resolves");

  assert!(linked.next.iter().any(|c| c.starts_with("fsr build") && c.contains("shell")), "{:?}", linked.next);
}

/// Every line is back except the blank ones at the end of the file, which the
/// removal collapses.
#[test]
fn an_unlink_takes_both_halves_back_out() {
  let (shell, site) = pair("unlink");
  let before_shell = config(&shell);
  let before_site = config(&site);

  sites::link(&shell, &site, "/handbook", None).unwrap();
  let unlinked = sites::unlink(&shell, "handbook", false).unwrap();

  assert_eq!(unlinked.name, "handbook");
  assert!(unlinked.site_config.is_some(), "the site's own [site] came out too");
  assert_eq!(config(&shell).trim_end(), before_shell.trim_end(), "the shell's configuration is back as it was");
  assert_eq!(config(&site).trim_end(), before_site.trim_end(), "the site's configuration is back as it was");
  assert!(sites::list(&shell).unwrap().is_empty());
}

#[test]
fn keep_site_leaves_the_site_a_site() {
  let (shell, site) = pair("keep");
  sites::link(&shell, &site, "/handbook", None).unwrap();
  let unlinked = sites::unlink(&shell, "handbook", true).unwrap();

  assert!(unlinked.site_config.is_none());
  assert!(config(&site).contains("[site]"), "{}", config(&site));
  assert!(!config(&shell).contains("[sites.handbook]"), "{}", config(&shell));
}

#[test]
fn a_shell_that_is_a_site_mounts_nothing() {
  let (shell, site) = pair("nested");
  sites::link(&shell, &site, "/handbook", None).unwrap();

  let third = root("nested-third");
  create(&third, NewOptions::default().fetch(false)).unwrap();
  let refused = sites::link(&site, &third, "/deeper", None).unwrap_err().to_string();
  assert!(refused.contains("a site cannot mount sites"), "{refused}");
}

#[test]
fn a_name_the_table_holds_is_refused_before_anything_is_written() {
  let (shell, site) = pair("twice");
  sites::link(&shell, &site, "/handbook", None).unwrap();
  let after_first = config(&shell);

  let refused = sites::link(&shell, &site, "/elsewhere", Some("handbook")).unwrap_err().to_string();
  assert!(refused.contains("already mounted"), "{refused}");
  assert_eq!(config(&shell), after_first, "a refused link writes nothing");
}

#[test]
fn a_site_already_naming_something_else_is_refused() {
  let (shell, site) = pair("conflict");
  sites::link(&shell, &site, "/handbook", None).unwrap();
  sites::unlink(&shell, "handbook", true).unwrap();

  let refused = sites::link(&shell, &site, "/other", Some("other")).unwrap_err().to_string();
  assert!(refused.contains("already names site `handbook`"), "{refused}");
}

#[test]
fn the_host_s_own_rules_on_a_name_and_a_path_are_the_command_s() {
  let (shell, site) = pair("rules");
  for (at, name) in [("handbook", None), ("/handbook/", None), ("/{id}", None), ("/ok", Some("Handbook"))] {
    let refused = sites::link(&shell, &site, at, name).unwrap_err().to_string();
    assert!(refused.contains("must be"), "{at} {name:?}: {refused}");
  }
  assert!(!config(&shell).contains("[sites."), "{}", config(&shell));
}

#[test]
fn unlinking_a_name_the_table_does_not_hold_says_what_it_holds() {
  let (shell, site) = pair("missing");
  sites::link(&shell, &site, "/handbook", None).unwrap();
  let refused = sites::unlink(&shell, "nope", false).unwrap_err().to_string();
  assert!(refused.contains("`nope` is not mounted"), "{refused}");
  assert!(refused.contains("handbook"), "it names what is mounted: {refused}");
}

/// A shell whose table mounts a versioned artifact in its own cache.
fn pinnable() -> PathBuf {
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-pin-{}-{n}-{nanos}", std::process::id()));
  std::fs::create_dir_all(root.join("app/generated")).unwrap();
  std::fs::write(root.join("fsr.common.toml"), "[app]\ndir = \"app\"\n[document]\ntitle = \"t\"\n[sites]\nroot = \"sites\"\n\n[sites.billing]\nartifact = \"billing@1.0.0\"\n").unwrap();
  std::fs::write(root.join("app/generated/plan.sexp"), "(plan 2)\n").unwrap();

  let site = root.join("sites/billing/1.0.0");
  std::fs::create_dir_all(site.join("app/generated")).unwrap();
  std::fs::write(site.join("fsr.common.toml"), "[app]\ndir = \"app\"\n[document]\ntitle = \"b\"\n[site]\nname = \"billing\"\nat = \"/billing\"\n").unwrap();
  std::fs::write(site.join("app/generated/plan.sexp"), "(plan 2)\n").unwrap();
  root
}

#[test]
fn pinning_writes_the_hash_into_the_mount() {
  let shell = pinnable();
  let pinned = snapfire_fsr_cli::sites::pin(&shell, None, None).expect("pins");
  assert_eq!(pinned.len(), 1);
  assert_eq!(pinned[0].name, "billing");
  assert!(pinned[0].was.is_none());
  assert!(pinned[0].moved());

  let toml = std::fs::read_to_string(shell.join("fsr.common.toml")).unwrap();
  assert!(toml.contains(&format!("hash = \"{}\"", pinned[0].hash)), "{toml}");
  assert!(toml.contains("[sites.billing]"), "{toml}");
}

/// A pin written into a layer leaves the committed table as it is and is read
/// back through the configuration ladder, so the host and the doctor see it.
#[test]
fn pinning_into_a_layer_leaves_the_table_alone_and_the_ladder_reads_it() {
  let shell = pinnable();
  let pinned = snapfire_fsr_cli::sites::pin(&shell, None, Some("local")).expect("pins");
  assert_eq!(pinned.len(), 1);
  assert!(pinned[0].moved());
  assert_eq!(pinned[0].file, shell.join("fsr.local.toml"));
  let layer = std::fs::read_to_string(shell.join("fsr.local.toml")).unwrap();
  assert_eq!(layer, format!("[sites.billing]\nhash = \"{}\"\n", pinned[0].hash), "{layer}");
  assert!(!std::fs::read_to_string(shell.join("fsr.common.toml")).unwrap().contains("hash"), "the table is untouched");

  let config = snapfire_fsr_host::config::Loader::at(&shell)
    .deployment(snapfire_fsr_host::config::Deployment::default().release_env("development".to_owned()).app_env("local".to_owned()).region(None))
    .config()
    .unwrap();
  assert_eq!(config.sites.unwrap().mounts["billing"].hash.as_deref(), Some(pinned[0].hash.as_str()));

  let again = snapfire_fsr_cli::sites::pin(&shell, None, Some("local")).expect("pins");
  assert!(!again[0].moved(), "a pin the ladder already reads is held");

  std::fs::write(shell.join("fsr.staging.toml"), "[server]\ndev = false\n").unwrap();
  snapfire_fsr_cli::sites::pin(&shell, None, Some("staging")).expect("pins");
  let staging = std::fs::read_to_string(shell.join("fsr.staging.toml")).unwrap();
  assert_eq!(staging, format!("[server]\ndev = false\n\n[sites.billing]\nhash = \"{}\"\n", pinned[0].hash), "a layer that exists gains the section: {staging}");
}

#[test]
fn a_pin_refuses_a_layer_that_is_not_one() {
  let shell = pinnable();
  for layer in ["common", "bundle", "config/local", "fsr.local.toml"] {
    let e = snapfire_fsr_cli::sites::pin(&shell, None, Some(layer)).unwrap_err().to_string();
    assert!(e.contains(layer), "{e}");
  }
}

/// Pinning twice is one pin: the second run has nothing to write.
#[test]
fn pinning_again_holds_when_nothing_moved() {
  let shell = pinnable();
  let first = snapfire_fsr_cli::sites::pin(&shell, None, None).expect("pins");
  let again = snapfire_fsr_cli::sites::pin(&shell, None, None).expect("pins");
  assert_eq!(again[0].was.as_deref(), Some(first[0].hash.as_str()));
  assert!(!again[0].moved(), "the hash moved without the artifact moving");
  assert_eq!(std::fs::read_to_string(shell.join("fsr.common.toml")).unwrap().matches("hash = ").count(), 1);
}

/// A changed artifact repins to the new content rather than appending a second key.
#[test]
fn repinning_replaces_the_hash_it_had() {
  let shell = pinnable();
  let before = snapfire_fsr_cli::sites::pin(&shell, None, None).expect("pins")[0].hash.clone();
  std::fs::write(shell.join("sites/billing/1.0.0/app/generated/plan.sexp"), "(plan 2)\n(route / (node 0 shell#document))\n").unwrap();
  let after = snapfire_fsr_cli::sites::pin(&shell, None, None).expect("pins");
  assert_eq!(after[0].was.as_deref(), Some(before.as_str()));
  assert_ne!(after[0].hash, before);
  let toml = std::fs::read_to_string(shell.join("fsr.common.toml")).unwrap();
  assert_eq!(toml.matches("hash = ").count(), 1, "{toml}");
  assert!(toml.contains(&after[0].hash), "{toml}");
}

/// A mount naming a path is a working tree, so it is never pinned.
#[test]
fn a_path_mount_is_not_pinned() {
  let shell = pinnable();
  let toml = std::fs::read_to_string(shell.join("fsr.common.toml")).unwrap();
  std::fs::write(shell.join("fsr.common.toml"), toml.replace("artifact = \"billing@1.0.0\"", "artifact = \"sites/billing/1.0.0\"")).unwrap();
  assert!(snapfire_fsr_cli::sites::pin(&shell, None, None).expect("pins").is_empty());
  assert!(!std::fs::read_to_string(shell.join("fsr.common.toml")).unwrap().contains("hash = "));
}

#[test]
fn pinning_one_mount_leaves_the_others() {
  let shell = pinnable();
  let toml = std::fs::read_to_string(shell.join("fsr.common.toml")).unwrap();
  std::fs::write(shell.join("fsr.common.toml"), format!("{toml}\n[sites.other]\nartifact = \"other@2.0.0\"\n")).unwrap();
  let site = shell.join("sites/other/2.0.0");
  std::fs::create_dir_all(site.join("app/generated")).unwrap();
  std::fs::write(site.join("fsr.common.toml"), "[app]\ndir = \"app\"\n[document]\ntitle = \"o\"\n[site]\nname = \"other\"\nat = \"/other\"\n").unwrap();
  std::fs::write(site.join("app/generated/plan.sexp"), "(plan 2)\n").unwrap();

  let pinned = snapfire_fsr_cli::sites::pin(&shell, Some("billing"), None).expect("pins");
  assert_eq!(pinned.len(), 1);
  let toml = std::fs::read_to_string(shell.join("fsr.common.toml")).unwrap();
  assert_eq!(toml.matches("hash = ").count(), 1, "{toml}");
}

#[test]
fn pinning_a_name_the_table_does_not_mount_says_so() {
  let shell = pinnable();
  let e = snapfire_fsr_cli::sites::pin(&shell, Some("nope"), None).unwrap_err().to_string();
  assert!(e.contains("`nope` is not mounted"), "{e}");
}

// --------------------------------------------------- a shell over the wire

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;

/// A server that answers each request with the next canned response, so the
/// client is exercised without a host behind it. Returns the address and the
/// requests it saw.
fn serving(answers: Vec<(u16, String)>) -> (String, std::sync::mpsc::Receiver<String>) {
  let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
  let addr = listener.local_addr().expect("an address").to_string();
  let (tx, rx) = std::sync::mpsc::channel();
  std::thread::spawn(move || {
    for (status, body) in answers {
      let Ok((stream, _)) = listener.accept() else { return };
      let mut reader = BufReader::new(&stream);
      let mut line = String::new();
      reader.read_line(&mut line).ok();
      let mut headers = String::new();
      loop {
        let mut header = String::new();
        if reader.read_line(&mut header).unwrap_or(0) <= 2 {
          break;
        }
        headers.push_str(&header);
      }
      tx.send(format!("{}{headers}", line.trim_end())).ok();
      let reason = if status == 200 { "OK" } else { "Conflict" };
      let out = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
      );
      (&stream).write_all(out.as_bytes()).ok();
    }
  });
  (addr, rx)
}

const SERVING_ONE: &str = r#"{"sites":[{"name":"billing","at":"/billing","version":"1.0.0","hash":"aaaa"}]}"#;

#[test]
fn a_header_is_name_and_value_or_it_is_refused() {
  assert_eq!(snapfire_fsr_cli::sites::header("Authorization: Bearer x").unwrap(), ("Authorization".to_owned(), "Bearer x".to_owned()));
  assert_eq!(snapfire_fsr_cli::sites::header("  X-Key :  v  ").unwrap(), ("X-Key".to_owned(), "v".to_owned()));
  for bad in ["nocolon", ": value", "name:", ""] {
    assert!(snapfire_fsr_cli::sites::header(bad).is_err(), "{bad:?} was taken as a header");
  }
}

#[test]
fn asking_an_instance_reports_what_it_serves() {
  let (addr, seen) = serving(vec![(200, SERVING_ONE.to_owned())]);
  let instance = snapfire_fsr_cli::sites::mounted(&addr, &[]).expect("asks");
  assert_eq!(instance.host, addr);
  assert_eq!(instance.sites.len(), 1);
  assert_eq!(instance.sites[0].name, "billing");
  assert_eq!(instance.sites[0].hash, "aaaa");
  assert!(seen.recv().expect("a request").starts_with("GET /__fsr/sites "));
}

/// Headers are forwarded as given: the command carries a proxy's credentials
/// and creates none of its own.
#[test]
fn headers_are_forwarded_to_the_instance() {
  let (addr, seen) = serving(vec![(200, SERVING_ONE.to_owned())]);
  let headers = vec![("Authorization".to_owned(), "Bearer tok".to_owned())];
  snapfire_fsr_cli::sites::mounted(&addr, &headers).expect("asks");
  let request = seen.recv().expect("a request").to_lowercase();
  assert!(request.contains("authorization: bearer tok"), "{request}");
}

#[test]
fn reloading_reports_what_the_instance_serves_now() {
  let (addr, seen) = serving(vec![(200, r#"{"reloaded":true,"sites":[{"name":"billing","at":"/billing","version":"1.0.0","hash":"aaaa"}]}"#.to_owned())]);
  let answers = snapfire_fsr_cli::sites::reload(&[addr], &[], false).expect("reloads");
  assert_eq!(answers.len(), 1);
  assert!(answers[0].ok());
  assert_eq!(answers[0].sites.as_ref().unwrap()[0].name, "billing");
  assert!(seen.recv().unwrap().starts_with("POST /__fsr/sites/reload "));
}

/// A 409 carries the reason, which a signal cannot carry.
#[test]
fn a_refusal_carries_the_reason() {
  let (addr, _seen) = serving(vec![(409, r#"{"reloaded":false,"error":"sites.billing: hash bbbb, pinned aaaa"}"#.to_owned())]);
  let answers = snapfire_fsr_cli::sites::reload(&[addr], &[], false).expect("asks");
  assert!(!answers[0].ok());
  assert_eq!(answers[0].refused.as_deref(), Some("sites.billing: hash bbbb, pinned aaaa"));
}

/// A refusal stops the fleet: carrying on ships what was refused to the rest.
#[test]
fn a_refusal_stops_before_the_next_instance() {
  let (first, _a) = serving(vec![(409, r#"{"reloaded":false,"error":"no"}"#.to_owned())]);
  let (second, seen) = serving(vec![(200, r#"{"reloaded":true,"sites":[]}"#.to_owned())]);
  let answers = snapfire_fsr_cli::sites::reload(&[first, second], &[], false).expect("asks");
  assert_eq!(answers.len(), 1, "the second instance was asked after a refusal");
  assert!(seen.recv_timeout(std::time::Duration::from_millis(300)).is_err(), "the second instance saw a request");
}

#[test]
fn all_carries_on_past_a_refusal() {
  let (first, _a) = serving(vec![(409, r#"{"reloaded":false,"error":"no"}"#.to_owned())]);
  let (second, _b) = serving(vec![(200, r#"{"reloaded":true,"sites":[]}"#.to_owned())]);
  let answers = snapfire_fsr_cli::sites::reload(&[first, second], &[], true).expect("asks");
  assert_eq!(answers.len(), 2);
  assert!(!answers[0].ok());
  assert!(answers[1].ok());
}

/// A route the host does not serve says why, since that is a build-time fact
/// rather than a wrong URL.
#[test]
fn a_missing_route_says_the_host_was_not_built_for_it() {
  let (addr, _seen) = serving(vec![(404, "not found".to_owned())]);
  let e = snapfire_fsr_cli::sites::reload(&[addr], &[], false).unwrap_err().to_string();
  assert!(e.contains("sites_reload"), "{e}");
  assert!(e.contains("sites mounter"), "{e}");
}

#[test]
fn the_table_is_compared_against_every_instance() {
  let shell = pinnable();
  let hash = snapfire_fsr_cli::sites::pin(&shell, None, None).expect("pins")[0].hash.clone();
  let agrees = format!(r#"{{"sites":[{{"name":"billing","at":"/billing","version":"1.0.0","hash":"{hash}"}}]}}"#);
  let lags = r#"{"sites":[{"name":"billing","at":"/billing","version":"0.9.0","hash":"old"}]}"#;
  let (a, _x) = serving(vec![(200, agrees)]);
  let (b, _y) = serving(vec![(200, lags.to_owned())]);
  let rows = snapfire_fsr_cli::sites::compare(&shell, &[a.clone(), b.clone()], &[]).expect("compares");
  assert_eq!(rows.len(), 1);
  assert!(!rows[0].agrees(), "a lagging instance was reported as agreeing");
  assert_eq!(rows[0].against.iter().map(|(h, _)| h.clone()).collect::<Vec<_>>(), vec![a, b]);
}

/// An instance that does not mount the site at all does not agree either.
#[test]
fn an_instance_missing_the_site_does_not_agree() {
  let shell = pinnable();
  snapfire_fsr_cli::sites::pin(&shell, None, None).expect("pins");
  let (addr, _x) = serving(vec![(200, r#"{"sites":[]}"#.to_owned())]);
  let rows = snapfire_fsr_cli::sites::compare(&shell, &[addr], &[]).expect("compares");
  assert!(!rows[0].agrees());
  assert!(rows[0].against[0].1.is_none());
}

#[test]
fn a_host_comes_from_the_flag_then_the_shells_listen() {
  let shell = pinnable();
  let given = vec!["a.internal:8080".to_owned()];
  assert_eq!(snapfire_fsr_cli::sites::hosts_for(Some(&shell), &given).unwrap(), given);
  assert_eq!(snapfire_fsr_cli::sites::hosts_for(Some(&shell), &[]).unwrap().len(), 1);
  assert!(snapfire_fsr_cli::sites::hosts_for(None, &[]).is_err());
}

#[test]
fn a_pack_into_a_directory_writes_the_named_archive_there() {
  let base = root("pack-dir");
  let site = base.join("docs");
  let site_options = snapfire_fsr_cli::new::SiteScaffold::new("/docs".to_owned()).name(None).into(None);
  create(&site, NewOptions::default().fetch(false).site(Some(site_options))).unwrap();
  let out = base.join("out");
  std::fs::create_dir_all(&out).unwrap();
  let packed = sites::pack(&site, "1.0.0", Some(&out)).unwrap();
  assert_eq!(packed.out, out.join("docs-1.0.0.tar.gz"));
  assert!(packed.out.is_file());
  let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_pack_into_a_directory_named_with_a_trailing_slash_creates_it() {
  let base = root("pack-new-dir");
  let site = base.join("docs");
  let site_options = snapfire_fsr_cli::new::SiteScaffold::new("/docs".to_owned()).name(None).into(None);
  create(&site, NewOptions::default().fetch(false).site(Some(site_options))).unwrap();
  let out = base.join("dist");
  let packed = sites::pack(&site, "1.0.0", Some(&PathBuf::from(format!("{}/", out.display())))).unwrap();
  assert_eq!(packed.out, out.join("docs-1.0.0.tar.gz"));
  assert!(packed.out.is_file());
  let named = base.join("release/docs.tar.gz");
  let packed = sites::pack(&site, "1.0.0", Some(&named)).unwrap();
  assert_eq!(packed.out, named, "a path without a trailing slash names the archive");
  assert!(named.is_file());
  let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_sites_add_of_a_framework_its_shell_serves_drops_the_sites_own_copy() {
  use snapfire_fsr_cli::vendor::{add, read_import_map, Spec, VendorManifest};
  let (shell, site) = pair("drop");
  sites::link(&shell, &site, "/handbook", None).unwrap();
  let contract = shell.join("app/generated/shell.json");
  std::fs::create_dir_all(contract.parent().unwrap()).unwrap();
  std::fs::write(&contract, r#"{"version":1,"imports":{"react":"/static/js/vendor/react/react.bundle.mjs"},"frameworks":{"react":"19.3.1"}}"#).unwrap();
  let app = site.join("app");
  let layout = snapfire_fsr_cli::layout::Layout::of(&app).unwrap();
  let own = app.join(&layout.vendor).join("react");
  std::fs::create_dir_all(&own).unwrap();
  std::fs::write(own.join("react.bundle.mjs"), "export {};\n").unwrap();
  std::fs::write(app.join(&layout.vendor).join(".fsr-vendor.json"), r#"{"packages":{"react":{"version":"18.3.1","entries":{"react":"react/react.bundle.mjs"}}}}"#).unwrap();

  let report = add(&app, &[Spec::parse("react@19.3.1").unwrap()], &[], &snapfire_fsr_cli::vendor::hosts(&app, &[])).unwrap();
  assert_eq!(report.from_shell, [("react".to_owned(), "/static/js/vendor/react/react.bundle.mjs".to_owned())]);
  assert_eq!(report.dropped, ["react"]);
  assert!(!VendorManifest::read(&app, &layout).unwrap().packages.contains_key("react"));
  assert!(!own.exists(), "the site's own copy is gone");
  let map = read_import_map(&app, &layout).unwrap();
  assert_eq!(map["imports"]["react"], "/static/js/vendor/react/react.bundle.mjs");
}

#[test]
fn building_a_shell_builds_each_site_it_mounts_by_path_after_it() {
  let (shell, site) = pair("build");
  sites::link(&shell, &site, "/handbook", None).unwrap();
  let snapfire = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug");
  let out = std::process::Command::new(env!("CARGO_BIN_EXE_fsr"))
    .arg("build")
    .arg(shell.join("app"))
    .env("PATH", format!("{}:{}", snapfire.display(), std::env::var("PATH").unwrap_or_default()))
    .output()
    .unwrap();
  let printed = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
  assert!(out.status.success(), "{printed}");
  assert!(shell.join("app/generated/plan.sexp").is_file(), "{printed}");
  assert!(site.join("app/generated/plan.sexp").is_file(), "the site a fsr dev of the shell serves is built by a fsr build of it: {printed}");
  assert!(printed.contains("handbook"), "the site's build is reported under its name: {printed}");
}

/// A shell named `portal` at `base/portal` and a site at `base/billing` whose `[shell]` takes `portal@1.0.0` from `shells`.
fn shell_and_site(tag: &str) -> (PathBuf, PathBuf) {
  let base = root(tag);
  let shell = base.join("portal");
  std::fs::create_dir_all(shell.join("app/generated")).unwrap();
  std::fs::write(shell.join("fsr.common.toml"), "[app]\ndir = \"app\"\nname = \"portal\"\n[document]\ntitle = \"p\"\n").unwrap();
  std::fs::write(shell.join("app/generated/plan.sexp"), "(plan 2)\n").unwrap();
  let site = base.join("billing");
  std::fs::create_dir_all(site.join("app/generated")).unwrap();
  std::fs::write(site.join("fsr.common.toml"), "[app]\ndir = \"app\"\n[document]\ntitle = \"b\"\n[site]\nname = \"billing\"\nat = \"/billing\"\n[shell]\nartifact = \"portal@1.0.0\"\nroot = \"shells\"\n").unwrap();
  std::fs::write(site.join("app/generated/plan.sexp"), "(plan 2)\n").unwrap();
  (shell, site)
}

#[test]
fn a_site_with_a_shell_row_installs_the_shell_into_its_shell_root() {
  let (shell, site) = shell_and_site("shell-install");
  let packed = sites::pack(&shell, "1.0.0", Some(&shell.parent().unwrap().to_path_buf())).unwrap();
  let done = sites::install(&site, &packed.out, None, None, true, None).unwrap_or_else(|e| panic!("{e}"));
  assert_eq!(done.installed.path, site.join("shells/portal/1.0.0"));
  assert!(site.join("shells/portal/1.0.0/app/generated/plan.sexp").is_file());
}

#[test]
fn a_site_archive_is_refused_as_a_shell() {
  let (shell, site) = shell_and_site("shell-kind");
  let other = root("shell-kind-other");
  std::fs::create_dir_all(other.join("app/generated")).unwrap();
  std::fs::write(other.join("fsr.common.toml"), "[app]\ndir = \"app\"\n[document]\ntitle = \"o\"\n[site]\nname = \"portal\"\nat = \"/p\"\n").unwrap();
  std::fs::write(other.join("app/generated/plan.sexp"), "(plan 2)\n").unwrap();
  let packed = sites::pack(&other, "1.0.0", Some(&shell)).unwrap();
  let why = sites::install(&site, &packed.out, None, None, true, None).err().map(|e| e.to_string()).unwrap_or_default();
  assert!(why.contains("not a shell"), "{why}");
  assert!(!site.join("shells/portal/1.0.0").exists());
}

#[test]
fn a_shell_install_pins_the_hash_in_the_file_that_holds_the_shell_row() {
  let (shell, site) = shell_and_site("shell-pin");
  let row = "[shell]\nartifact = \"portal@1.0.0\"\nroot = \"shells\"\n";
  let text = std::fs::read_to_string(site.join("fsr.common.toml")).unwrap().replace(row, "");
  std::fs::create_dir_all(site.join("config")).unwrap();
  std::fs::write(site.join("config/fsr.common.toml"), text).unwrap();
  std::fs::remove_file(site.join("fsr.common.toml")).unwrap();
  std::fs::write(site.join("config/fsr.local.toml"), row).unwrap();
  let packed = sites::pack(&shell, "1.0.0", Some(&shell.parent().unwrap().to_path_buf())).unwrap();
  let done = sites::install(&site, &packed.out, None, None, true, None).unwrap_or_else(|e| panic!("{e}"));
  let pinned = done.pinned.expect("pinned");
  assert_eq!(pinned.name, "shell");
  let local = std::fs::read_to_string(site.join("config/fsr.local.toml")).unwrap();
  assert!(local.contains(&format!("hash = \"{}\"", done.installed.hash)), "{local}");
  assert!(!std::fs::read_to_string(site.join("config/fsr.common.toml")).unwrap().contains("hash"));
}

#[test]
fn keygen_writes_a_key_once_and_a_signed_shell_installs_where_it_is_trusted() {
  let (shell, site) = shell_and_site("keygen");
  let key = shell.parent().unwrap().join("publisher.key");
  let public = sites::keygen(&key).unwrap();
  assert!(public.starts_with("sha256:") && public.len() == 71);
  assert!(sites::keygen(&key).unwrap_err().to_string().contains("never overwritten"));
  #[cfg(unix)]
  assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&key).unwrap().permissions()) & 0o777, 0o600);

  let text = std::fs::read_to_string(site.join("fsr.common.toml")).unwrap();
  std::fs::write(site.join("fsr.common.toml"), format!("{text}require_signed = true\ntrust = [\"{public}\"]\n")).unwrap();
  let unsigned = sites::pack(&shell, "1.0.0", Some(&shell.parent().unwrap().to_path_buf())).unwrap();
  let why = sites::install(&site, &unsigned.out, None, None, true, None).err().map(|e| e.to_string()).unwrap_or_default();
  assert!(why.contains("unsigned"), "{why}");
  assert!(!site.join("shells/portal/1.0.0").exists());

  let signed = sites::pack_signed(&shell, "1.0.0", Some(&shell.parent().unwrap().to_path_buf()), Some(&key)).unwrap();
  assert_eq!(signed.manifest.signatures.len(), 1);
  sites::install(&site, &signed.out, None, None, true, None).unwrap_or_else(|e| panic!("{e}"));
  assert!(site.join("shells/portal/1.0.0").is_dir());
}

/// `shell_and_site` with the shell's contract written, the file a site's build compiles against.
fn contracted(tag: &str) -> (PathBuf, PathBuf) {
  let (shell, site) = shell_and_site(tag);
  std::fs::write(shell.join("app/generated/shell.json"), r#"{"version":1,"store":{"user":"string"}}"#).unwrap();
  (shell, site)
}

#[test]
fn a_site_with_no_site_shell_builds_against_the_contract_in_the_shell_its_shell_row_names() {
  let (shell, site) = contracted("shell-contract");
  let packed = sites::pack(&shell, "1.0.0", Some(&shell.parent().unwrap().to_path_buf())).unwrap();
  sites::install(&site, &packed.out, None, None, true, None).unwrap_or_else(|e| panic!("{e}"));
  let found = snapfire_fsr_cli::site_beside(&site.join("app")).expect("billing is a site").shell;
  assert_eq!(found.map(|p| p.canonicalize().unwrap()), Some(site.join("shells/portal/1.0.0/app/generated/shell.json").canonicalize().unwrap()));
}

#[test]
fn a_site_s_build_fetches_its_shell_from_the_shell_store_when_the_cache_lacks_it() {
  let (shell, site) = contracted("shell-contract-fetch");
  let store = shell.parent().unwrap().join("store");
  std::fs::create_dir_all(&store).unwrap();
  sites::pack(&shell, "1.0.0", Some(&store)).unwrap();
  let text = std::fs::read_to_string(site.join("fsr.common.toml")).unwrap();
  std::fs::write(site.join("fsr.common.toml"), format!("{text}store = \"../store\"\n")).unwrap();
  let found = snapfire_fsr_cli::site_beside(&site.join("app")).expect("billing is a site").shell;
  assert_eq!(found.map(|p| p.canonicalize().unwrap()), Some(site.join("shells/portal/1.0.0/app/generated/shell.json").canonicalize().unwrap()));
  assert!(site.join("shells/portal/1.0.0/app/generated/shell.json").is_file());
}

#[test]
fn a_site_s_build_refuses_a_shell_that_fails_its_pin() {
  let (shell, site) = contracted("shell-contract-pin");
  let packed = sites::pack(&shell, "1.0.0", Some(&shell.parent().unwrap().to_path_buf())).unwrap();
  sites::install(&site, &packed.out, None, None, true, None).unwrap_or_else(|e| panic!("{e}"));
  std::fs::write(site.join("shells/portal/1.0.0/app/generated/plan.sexp"), "(plan 2) ; changed\n").unwrap();
  let why = snapfire_fsr_cli::build(&site.join("app"), &snapfire_fsr_cli::Options::beside(&site.join("app"))).err().map(|e| e.to_string()).unwrap_or_default();
  assert!(why.contains("pinned"), "{why}");
}
