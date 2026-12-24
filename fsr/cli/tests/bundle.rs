//! `fsr bundle` and the check it runs first. A bundle is a thing about to be
//! shipped, so a finding stops it before anything is written.

use std::path::PathBuf;

use snapfire_fsr_cli::{bundle, BuildError};
use snapfire_fsr_host::config::Config;

static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// An application `fsr bundle` can read, with `toml` deciding whether doctor
/// finds anything in it.
fn app(toml: &str) -> PathBuf {
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-bundle-{}-{n}-{nanos}", std::process::id()));
  std::fs::create_dir_all(dir.join("app/generated/contracts")).unwrap();
  std::fs::create_dir_all(dir.join("app/public")).unwrap();
  std::fs::write(dir.join("app/public/app.css"), "a{}\n").unwrap();
  std::fs::write(
    dir.join("fsr.common.toml"),
    // a case that opens `[document]` supplies the title, since the table may
    // appear only once
    {
      let document = if toml.contains("[document]") { "" } else { "[document]\ntitle = \"t\"\n" };
      format!("[app]\ndir = \"app\"\n[session]\nkey = \"k\"\n{document}[[static]]\nroute = \"/static\"\ndir = \"public\"\n{toml}")
    },
  )
  .unwrap();
  std::fs::write(dir.join("app/generated/plan.sexp"), "(plan 2)\n").unwrap();
  dir
}

#[test]
fn a_finding_stops_the_bundle_before_anything_is_written() {
  // an origin is wanted once the deployment names its hosts
  let dir = app("[server]\nhosts = [\"example.com\"]\n");
  let out = dir.join("dist");
  match bundle::run(&dir, &out) {
    Err(BuildError::Doctor(report)) => {
      assert!(!report.is_clean());
      assert!(report.to_string().contains("canonical"), "{report}");
    }
    Err(other) => panic!("{other}"),
    Ok(_) => panic!("bundled over a finding"),
  }
  assert!(!out.exists(), "the bundle was written over a finding");
}

/// The error carries the findings rather than a summary, so the command prints
/// what to do rather than that something is wrong.
#[test]
fn the_refusal_carries_the_remedy() {
  let dir = app("[server]\nhosts = [\"example.com\"]\n");
  let Err(e) = bundle::run(&dir, &dir.join("dist")) else { panic!("bundled over a finding") };
  let text = e.to_string();
  assert!(text.contains("`[document] origin`"), "{text}");
  assert!(text.contains("set `[document] origin`"), "{text}");
}

/// `--no-doctor` is the caller that means to bundle anyway.
#[test]
fn the_check_can_be_skipped() {
  let dir = app("[server]\nhosts = [\"example.com\"]\n");
  let out = dir.join("dist");
  bundle::run_checked(&dir, &out, false).expect("bundles with the check off");
  assert!(out.join("serve/static/app.css").is_file(), "the static root did not land");
}

/// An application with nothing to report bundles without being asked twice.
#[test]
fn a_clean_application_bundles() {
  let dir = app("[server]\nhosts = [\"example.com\"]\n[document]\ntitle = \"t\"\norigin = \"https://example.com\"\n");
  let out = dir.join("dist");
  let bundled = bundle::run(&dir, &out).expect("bundles");
  assert_eq!(bundled.out, out);
  assert!(out.join("serve/static/app.css").is_file());
}

/// The defect the layout exists to make impossible. A static root outside the
/// project used to be joined onto `--out`, where its `..` segments resolved
/// outside it; on this machine that reached the filesystem root.
#[test]
fn a_static_root_outside_the_project_is_written_inside_the_output() {
  let dir = app("[[static]]\nroute = \"/static/js\"\ndir = \"../../shared/client/dist\"\n");
  // The project moves one level down so the root it points outside of is a
  // directory the test owns, which is where a monorepo's shared client sits.
  let base = dir.with_extension("base");
  let project = base.join("project");
  std::fs::create_dir_all(&base).unwrap();
  std::fs::rename(&dir, &project).unwrap();
  let dir = project;
  let escapes = base.join("shared/client/dist");
  std::fs::create_dir_all(&escapes).unwrap();
  std::fs::write(escapes.join("main.js"), "export {}\n").unwrap();

  let out = dir.join("dist");
  let bundled = bundle::run_checked(&dir, &out, false).expect("bundles");
  assert!(out.join("serve/static/js/main.js").is_file());
  assert!(bundled.served.iter().any(|(route, at)| route == "/static/js" && at == "serve/static/js"));

  // Every file written is under the output directory and the directory the
  // configuration pointed outside the project holds only what it started with.
  for entry in walk(&out) {
    assert!(entry.starts_with(&out), "{} is outside {}", entry.display(), out.display());
  }
  assert_eq!(walk(&escapes).len(), 1);

  // The tree names the moved path back, so the host resolves it from the
  // application directory the tree carries.
  let layer = std::fs::read_to_string(out.join("config/fsr.bundle.toml")).unwrap();
  assert!(layer.contains(r#"dir = "../serve/static/js""#), "{layer}");
}

/// The seam between the two halves, which each half's own tests leave out: a
/// tree the host cannot load is a boot panic on a deployment, so the bundle is
/// read back through the host's own loader rather than as text.
///
/// `fsr bundle` moves `app/icons/` under `serve/`, so the icon links are
/// inferred from the root serving them rather than from a directory the tree
/// no longer has. Nothing about them is written into the configuration.
#[test]
fn the_host_loads_the_configuration_the_bundle_wrote() {
  let dir = app("[server]\nhosts = [\"example.com\"]\n[document]\ntitle = \"t\"\norigin = \"https://example.com\"\n");
  std::fs::create_dir_all(dir.join("app/icons")).unwrap();
  std::fs::write(dir.join("app/icons/favicon.ico"), [0u8; 4]).unwrap();

  let project = Config::load(&dir).expect("the host loads the project");
  assert!(
    project.document.head.iter().any(|row| row.get("href").is_some_and(|h| h == "/static/icons/favicon.ico")),
    "the project inferred no icon: {:?}",
    project.document.head
  );

  let out = dir.join("dist");
  bundle::run(&dir, &out).expect("bundles");
  assert!(out.join("serve/static/icons/favicon.ico").is_file(), "the icon did not move");

  let layer = std::fs::read_to_string(out.join("config/fsr.bundle.toml")).unwrap();
  assert!(!layer.contains("document.head"), "an inferred value was written into the tree: {layer}");

  let bundled = Config::load(&out).expect("the host loads the tree it was handed");
  assert_eq!(bundled.document.title.literal(), "t");
  assert_eq!(
    bundled.document.head, project.document.head,
    "the tree's document differs from the project's"
  );
}

#[cfg(feature = "tera")]
#[test]
fn a_bundled_tera_application_boots_and_renders_its_templates() {
  let dir = app("");
  for (name, source) in [
    ("app/importmap.json", "{\"imports\":{}}\n"),
    ("app/routes/layout.tera", "<div class=\"frame\">{% include \"templates/nav.tera\" %}<main>{{ slot(name=\"content\") }}</main></div>\n"),
    ("app/routes/page.tera", "<h1>board</h1>\n"),
    ("app/templates/nav.tera", "<nav>home</nav>\n"),
  ] {
    std::fs::write(dir.join(name), source).unwrap_or_else(|_| {
      std::fs::create_dir_all(dir.join(name).parent().unwrap()).unwrap();
      std::fs::write(dir.join(name), source).unwrap();
    });
  }
  let app_dir = dir.join("app");
  let built = snapfire_fsr_cli::build(&app_dir, &snapfire_fsr_cli::Options::beside(&app_dir)).expect("builds");
  snapfire_fsr_cli::write(&app_dir, &built).expect("writes");
  let rendered = |root: &std::path::Path| {
    let config = Config::load(root).expect("the host loads the configuration");
    let host = snapfire_fsr_host::Host::from_config(config).unwrap().build().map_err(|e| e.to_string())?;
    tokio::runtime::Runtime::new()
      .unwrap()
      .block_on(host.render_to_string("/", snapfire_fsr_host::RenderMode::Html, snapfire_fsr_runtime::SessionCell::default()))
      .map_err(|e| e.to_string())
  };
  let complete = |html: &str| html.contains("<h1>board</h1>") && html.contains("class=\"frame\"") && html.contains("<nav>home</nav>");
  let source = rendered(&dir).expect("the project boots from its sources");
  assert!(complete(&source), "{source}");

  let out = dir.join("dist");
  bundle::run(&dir, &out).expect("bundles");
  let bundled = rendered(&out).expect("the host boots from the tree");
  assert!(complete(&bundled), "{bundled}");
}

fn walk(dir: &std::path::Path) -> Vec<PathBuf> {
  let mut out = Vec::new();
  let Ok(entries) = std::fs::read_dir(dir) else { return out };
  for entry in entries.flatten() {
    let path = entry.path();
    if path.is_dir() {
      out.extend(walk(&path));
    } else {
      out.push(path);
    }
  }
  out
}

#[test]
fn the_tree_of_an_application_with_no_crate_holds_the_server_binary() {
  let dir = app("");
  let out = dir.join("dist");
  bundle::run_checked(&dir, &out, false).expect("bundles");
  let server = dir.join("fsr-server-stand-in");
  std::fs::write(&server, "#!/bin/sh\n").unwrap();
  // SAFETY: nextest runs each test in a process of its own.
  unsafe { std::env::set_var(snapfire_fsr_cli::server::SERVER_ENV, &server) };
  let placed = bundle::place_server(&dir, &out).expect("places the server");
  assert_eq!(placed.as_deref(), Some(out.join(snapfire_fsr_cli::server::SERVER_BIN).as_path()));
  assert_eq!(std::fs::read(out.join(snapfire_fsr_cli::server::SERVER_BIN)).unwrap(), b"#!/bin/sh\n");
}

#[test]
fn the_tree_of_an_application_with_its_own_crate_holds_no_server_binary() {
  let dir = app("");
  std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"own\"\nversion = \"0.1.0\"\n").unwrap();
  let out = dir.join("dist");
  bundle::run_checked(&dir, &out, false).expect("bundles");
  assert_eq!(bundle::place_server(&dir, &out).expect("answers"), None);
  assert!(!out.join(snapfire_fsr_cli::server::SERVER_BIN).exists());
}
