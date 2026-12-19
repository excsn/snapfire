//! The pages `fsr new --site` writes link the site's root as `<at>/`.

use snapfire_fsr_cli::new::{create, NewOptions, SiteScaffold};

#[test]
fn a_scaffolded_site_links_its_root_with_a_slash() {
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-site-scaffold-root-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  create(&root, NewOptions::default().fetch(false).site(Some(SiteScaffold::new("/billing".to_owned())))).unwrap();
  for page in ["layout.tsx", "not-found.tsx", "error.tsx"] {
    let source = std::fs::read_to_string(root.join("app/routes").join(page)).unwrap();
    assert!(source.contains(r#"href="/billing/""#), "{page}: {source}");
    assert!(!source.contains(r#"href="/billing""#), "{page}: {source}");
  }
  std::fs::remove_dir_all(&root).unwrap();
}
