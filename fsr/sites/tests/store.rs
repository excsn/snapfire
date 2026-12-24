use std::path::{Path, PathBuf};

use snapfire_fsr_host::config::Config;
use snapfire_fsr_host::Host;
use snapfire_fsr_sites::{fetch_missing, pack, Cache};

fn dir(name: &str) -> PathBuf {
  let nanos = std::time::SystemTime::now()
    .duration_since(std::time::UNIX_EPOCH)
    .unwrap()
    .as_nanos();
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-store-{name}-{}-{nanos}", std::process::id()));
  std::fs::create_dir_all(&dir).unwrap();
  dir
}

const PLAN: &str = r#"(plan 2)
(route / (node 0 shell#document (slot content (node 1 routes/index/page.tsx#default))))
"#;

fn shell(root: &Path, sites: &str) {
  std::fs::create_dir_all(root.join("app/generated")).unwrap();
  let manifest = snapfire_fsr_plan::Manifest::from_text(PLAN).unwrap();
  std::fs::write(root.join("app/generated/plan.sexp"), manifest.to_sexpr()).unwrap();
  std::fs::write(
    root.join("fsr.common.toml"),
    format!("[app]\ndir = \"app\"\n[document]\ntitle = \"t\"\n[sites]\nroot = \"sites\"\n{sites}"),
  )
  .unwrap();
}

/// A billing site packed as `billing-<version>.tar.gz` into `store`.
fn packed(store: &Path, version: &str) {
  let at = dir("site");
  std::fs::create_dir_all(at.join("app/generated")).unwrap();
  let manifest = snapfire_fsr_plan::Manifest::from_text(PLAN)
    .unwrap()
    .namespaced("billing", "/billing", "shell#document");
  std::fs::write(at.join("app/generated/plan.sexp"), manifest.to_sexpr()).unwrap();
  std::fs::write(
    at.join("fsr.common.toml"),
    "[app]\ndir = \"app\"\n[document]\ntitle = \"t\"\n[site]\nname = \"billing\"\nat = \"/billing\"\n",
  )
  .unwrap();
  std::fs::create_dir_all(store).unwrap();
  pack(&at, version, &store.join(format!("billing-{version}.tar.gz"))).unwrap();
}

fn host(root: &Path) -> Result<Host, String> {
  let config = Config::load(root).map_err(|e| e.to_string())?;
  let builder = snapfire_fsr_sites::mountable(snapfire_fsr_sites::mount_all(Host::from_config(config).unwrap()).map_err(|e| e.to_string())?);
  builder.build().map_err(|e| e.to_string())
}

#[test]
fn a_shell_fetches_a_version_its_cache_lacks_from_the_store_it_names() {
  let root = dir("fetch");
  packed(&root.join("archives"), "1.0.0");
  shell(&root, "store = \"archives\"\n[sites.billing]\nartifact = \"billing@1.0.0\"\n");
  assert!(!root.join("sites/billing/1.0.0").exists());

  let host = host(&root).unwrap();
  assert!(root.join("sites/billing/1.0.0/config").is_dir(), "installed under the root");
  assert_eq!(host.report().sites[0].version, "1.0.0");
  assert!(host.report().app.routes.iter().any(|r| r.0 == "/billing/"));

  std::fs::remove_dir_all(root.join("archives")).unwrap();
  host.reload_sites().unwrap();
  assert_eq!(host.report().sites[0].version, "1.0.0", "a held version is not fetched again");
}

#[test]
fn a_version_the_store_lacks_refuses_the_mount_and_names_the_row() {
  let root = dir("absent");
  packed(&root.join("archives"), "1.0.0");
  shell(&root, "store = \"archives\"\n[sites.billing]\nartifact = \"billing@2.0.0\"\n");
  let e = host(&root).err().expect("refused");
  assert!(e.contains("sites.billing") && e.contains("2.0.0"), "{e}");
  assert!(!root.join("sites/billing/2.0.0").exists(), "nothing half-installed");
}

#[test]
fn a_fetched_version_is_still_held_to_its_pin() {
  let root = dir("pinned");
  packed(&root.join("archives"), "1.0.0");
  shell(&root, "store = \"archives\"\n[sites.billing]\nartifact = \"billing@1.0.0\"\nhash = \"0000000000000000\"\n");
  let e = host(&root).err().expect("refused");
  assert!(e.contains("pinned 0000000000000000"), "{e}");
}

#[test]
fn a_store_without_a_root_refuses_to_load() {
  let root = dir("rootless");
  std::fs::create_dir_all(root.join("app/generated")).unwrap();
  std::fs::write(
    root.join("fsr.common.toml"),
    "[app]\ndir = \"app\"\n[document]\ntitle = \"t\"\n[sites]\nstore = \"archives\"\n",
  )
  .unwrap();
  let e = Config::load(&root).unwrap_err().to_string();
  assert!(e.contains("sites.store") && e.contains("sites.root"), "{e}");
}

#[test]
fn fetch_missing_skips_a_path_row_and_a_held_version() {
  let root = dir("skip");
  packed(&root.join("archives"), "1.0.0");
  shell(&root, "[sites.billing]\nartifact = \"billing@1.0.0\"\n[sites.local]\nartifact = \"../elsewhere\"\n");
  let config = Config::load(&root).unwrap();
  let store = snapfire_fsr_sites::TarStore::new(root.join("archives"));
  assert_eq!(fetch_missing(&config, &store).unwrap().len(), 1);
  assert!(fetch_missing(&config, &store).unwrap().is_empty());
  assert!(Cache::new(root.join("sites")).holds("billing", "1.0.0"));
}

#[cfg(feature = "http")]
mod http {
  use std::io::{BufRead, BufReader, Write};
  use std::net::TcpListener;
  use std::path::PathBuf;

  use super::*;

  /// Serves `dir` over HTTP, answering 401 to a request without
  /// `x-token: t` and 404 to a name it does not hold.
  fn serve(dir: PathBuf) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
      for stream in listener.incoming().flatten() {
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut first = String::new();
        reader.read_line(&mut first).unwrap();
        let path = first.split_whitespace().nth(1).unwrap_or("/").to_owned();
        let mut token = false;
        loop {
          let mut line = String::new();
          if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
            break;
          }
          token |= line.to_ascii_lowercase().trim() == "x-token: t";
        }
        let mut stream = stream;
        let file = dir.join(path.trim_start_matches('/'));
        let (status, body) = match (token, std::fs::read(&file)) {
          (false, _) => ("401 Unauthorized", Vec::new()),
          (true, Ok(bytes)) => ("200 OK", bytes),
          (true, Err(_)) => ("404 Not Found", Vec::new()),
        };
        write!(stream, "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len()).unwrap();
        stream.write_all(&body).unwrap();
      }
    });
    base
  }

  #[test]
  fn an_http_store_fetches_with_its_header_and_verifies_what_lands() {
    let root = dir("http");
    packed(&root.join("served"), "1.0.0");
    let base = serve(root.join("served"));
    shell(&root, &format!("store = \"{base}\"\n[sites.billing]\nartifact = \"billing@1.0.0\"\n"));
    let config = Config::load(&root).unwrap();

    let bare = snapfire_fsr_sites::HttpStore::new(&base);
    let e = fetch_missing(&config, &bare).unwrap_err().to_string();
    assert!(e.contains("401"), "{e}");

    let store = snapfire_fsr_sites::HttpStore::new(&base).header("x-token", "t");
    let fetched = fetch_missing(&config, &store).unwrap();
    assert_eq!(fetched[0].version, "1.0.0");
    let host = snapfire_fsr_sites::mount_all_with(Host::from_config(config).unwrap(), &store).unwrap().build().unwrap();
    assert!(host.report().app.routes.iter().any(|r| r.0 == "/billing/"));
  }

  #[test]
  fn an_http_store_answering_404_is_a_version_it_does_not_hold() {
    let root = dir("http404");
    std::fs::create_dir_all(root.join("served")).unwrap();
    let base = serve(root.join("served"));
    shell(&root, &format!("store = \"{base}\"\n[sites.billing]\nartifact = \"billing@9.9.9\"\n"));
    let config = Config::load(&root).unwrap();
    let store = snapfire_fsr_sites::HttpStore::new(&base).header("x-token", "t");
    let e = fetch_missing(&config, &store).unwrap_err().to_string();
    assert!(e.contains("holds no billing at 9.9.9"), "{e}");
  }

  #[test]
  fn a_table_at_a_url_is_read_with_the_store_header_and_a_missing_one_is_refused() {
    let root = dir("httptable");
    std::fs::create_dir_all(root.join("served")).unwrap();
    std::fs::write(root.join("served/deploy.toml"), "[billing]\nversion = \"1.0.0\"\n").unwrap();
    let base = serve(root.join("served"));
    // SAFETY: each nextest test is its own process and nothing else reads the environment while this test sets it.
    unsafe { std::env::set_var(snapfire_fsr_sites::STORE_HEADER_ENV, "x-token: t") };

    shell(&root, &format!("table = \"{base}/deploy.toml\"\n"));
    let table = snapfire_fsr_sites::table_of(&Config::load(&root).unwrap()).unwrap().unwrap();
    assert_eq!(table["billing"].version, "1.0.0");

    shell(&root, &format!("table = \"{base}/missing.toml\"\n"));
    let e = snapfire_fsr_sites::table_of(&Config::load(&root).unwrap()).unwrap_err().to_string();
    assert!(e.contains("404"), "{e}");
  }
}

#[test]
fn a_reload_after_the_row_moves_fetches_the_new_version() {
  let root = dir("moves");
  packed(&root.join("archives"), "1.0.0");
  shell(&root, "store = \"archives\"\n[sites.billing]\nartifact = \"billing@1.0.0\"\n");
  let builder = snapfire_fsr_sites::mountable(snapfire_fsr_sites::mount_all(Host::from(&root).unwrap()).unwrap());
  let host = builder.build().unwrap();
  assert_eq!(host.report().sites[0].version, "1.0.0");

  packed(&root.join("archives"), "1.1.0");
  shell(&root, "store = \"archives\"\n[sites.billing]\nartifact = \"billing@1.1.0\"\n");
  host.reload().unwrap();
  assert_eq!(host.report().sites[0].version, "1.1.0");
  assert!(root.join("sites/billing/1.1.0").is_dir());
}

/// Several hosts, `fsr sites install` and a boot's staging sweep share one cache: each install of a version the cache lacks must land once and none may fail on another's half-finished work.
#[test]
fn installs_racing_into_one_cache_all_land() {
  let root = dir("race");
  packed(&root.join("archives"), "1.0.0");
  let archive = root.join("archives/billing-1.0.0.tar.gz");
  let cache_dir = root.join("sites");
  let racers: Vec<_> = (0..8)
    .map(|i| {
      let (archive, cache_dir) = (archive.clone(), cache_dir.clone());
      std::thread::spawn(move || {
        let cache = Cache::new(cache_dir);
        if i % 4 == 3 {
          cache.sweep_staging().map(|_| ()).map_err(|e| e.to_string())
        } else {
          cache.install(&snapfire_fsr_sites::ArchiveStore::new(archive), "billing", "billing", "1.0.0", Some(1)).map(|_| ()).map_err(|e| e.to_string())
        }
      })
    })
    .collect();
  let outcomes: Vec<Result<(), String>> = racers.into_iter().map(|r| r.join().unwrap()).collect();
  assert!(outcomes.iter().all(Result::is_ok), "{outcomes:?}");
  assert!(Cache::new(root.join("sites")).holds("billing", "1.0.0"));
}
