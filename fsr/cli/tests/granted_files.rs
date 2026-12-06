//! A path the person chose, outside every `[files]` root, read by a loader once the host is told it was granted: what a desktop window does with each path a dialog answers.

use bytes::Bytes;
use snapfire_fsr_cli::new::{create, NewOptions};
use snapfire_fsr_cli::{build, write, Options};
use snapfire_fsr_host::config::Config;
use snapfire_fsr_host::Host;

const PAGE: &str = "export default function Page({ shown }: { shown: string }) {\n  return <main><p>{shown}</p></main>;\n}\n";

const LOADER: &str = "import { file } from \"@snapfire/fsr/host\";\nimport type { Ctx } from \"@snapfire/fsr/host\";\n\nexport async function load({ query }: Ctx) {\n  return { shown: file.read(query.path ?? \"\") };\n}\n";

fn get(host: &Host, path: &str) -> (u16, String) {
  let req = http::Request::get(path).body(Bytes::new()).unwrap();
  tokio::runtime::Runtime::new().unwrap().block_on(async {
    use http_body_util::BodyExt as _;
    let response = host.handle(req).await;
    let status = response.status().as_u16();
    let bytes = response.into_body().collect().await.unwrap().to_bytes().to_vec();
    (status, String::from_utf8_lossy(&bytes).into_owned())
  })
}

#[test]
fn a_loader_reads_a_granted_file_outside_every_root_and_is_refused_once_it_is_revoked() {
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-granted-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  create(&root, NewOptions::default().fetch(false)).unwrap();
  std::fs::write(root.join("app/routes/page.tsx"), PAGE).unwrap();
  std::fs::write(root.join("app/routes/page.loader.ts"), LOADER).unwrap();
  let chosen = root.join("elsewhere/picked.md");
  std::fs::create_dir_all(chosen.parent().unwrap()).unwrap();
  std::fs::write(&chosen, "the picked note").unwrap();
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  let host = Host::from_config(Config::load(&root).unwrap()).unwrap().build().unwrap();
  let asked = format!("/?path={}", chosen.display());

  let (status, body) = get(&host, &asked);
  assert_ne!(status, 200, "nothing grants the file yet: {body}");

  host.file_grants().grant(&chosen);
  let (status, body) = get(&host, &asked);
  assert_eq!(status, 200, "{body}");
  assert!(body.contains("the picked note"), "{body}");

  host.reload_with(Host::from_config(Config::load(&root).unwrap()).unwrap()).unwrap();
  let (status, body) = get(&host, &asked);
  assert_eq!(status, 200, "a grant outlives a reload: {body}");

  host.file_grants().revoke(&chosen);
  let (status, _) = get(&host, &asked);
  assert_ne!(status, 200, "a revoked file is refused again");
  std::fs::remove_dir_all(&root).unwrap();
}
