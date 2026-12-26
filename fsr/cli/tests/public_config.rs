//! `@snapfire/fsr/config`: the deployment's `[public]` values read by a module anywhere in the application, not only by a loader through `ctx.config`.

use std::path::{Path, PathBuf};

use bytes::Bytes;
use http::Request;
use http_body_util::BodyExt;
use snapfire_fsr_cli::new::{create, NewOptions};
use snapfire_fsr_cli::typecheck::{self, Typecheck};
use snapfire_fsr_cli::{build, write, Options};
use snapfire_fsr_host::config::Config;
use snapfire_fsr_host::Host;

fn project(tag: &str, files: &[(&str, &str)]) -> PathBuf {
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-public-config-{}-{tag}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  create(&root, NewOptions::default().fetch(false)).unwrap();
  let toml = root.join("config/fsr.common.toml");
  let text = std::fs::read_to_string(&toml).unwrap();
  std::fs::write(&toml, format!("{text}\n[public]\nenvironment = \"production\"\nsite_name = \"Gift <Cards>\"\n")).unwrap();
  for (path, text) in files {
    let file = root.join("app").join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
  }
  root
}

fn document(root: &Path, path: &str) -> String {
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  let host = Host::from_config(Config::load(root).unwrap()).unwrap().build().unwrap_or_else(|e| panic!("boots: {e}"));
  let runtime = tokio::runtime::Runtime::new().unwrap();
  runtime.block_on(async {
    let response = host.handle(Request::get(path).body(Bytes::new()).unwrap()).await;
    let body = response.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8_lossy(&body).into_owned()
  })
}

const IDS: &str = "import { environment } from \"@snapfire/fsr/config\";\n\nexport const appId = { staging: \"111\", production: \"222\" }[environment];\n";

const PAGE: &str = "import { config } from \"@snapfire/fsr/config\";\nimport { appId } from \"@src/ids\";\n\nexport default function Page() {\n  return <main><p>{config.site_name}</p><p>{appId}</p></main>;\n}\n";

#[test]
fn a_module_reads_public_values_through_the_config_module() {
  let root = project("read", &[("src/ids.ts", IDS), ("routes/page.tsx", PAGE)]);
  let html = document(&root, "/");
  assert!(html.contains("<p>Gift &lt;Cards&gt;</p><p>222</p>"), "a page and a module-level constant read the deployment's values: {html}");
  assert!(html.contains("<script type=\"application/json\" id=\"sf-config\">"), "the browser's module reads them from the document: {html}");
  assert!(!html.contains("Gift <Cards>"), "the values cannot close the script: {html}");
  let module = std::fs::read_to_string(root.join("app/generated/config.ts")).unwrap();
  assert!(module.contains("export const environment = config.environment;") && module.contains("export const site_name = config.site_name;"), "{module}");
  std::fs::remove_dir_all(&root).unwrap();
}

/// Needs `snapfiretc` on PATH, as `fsr build` does.
#[test]
fn an_app_with_public_values_typechecks() {
  let root = project("typed", &[("src/ids.ts", IDS), ("routes/page.tsx", PAGE)]);
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  let checked = typecheck::run(&app, &Typecheck::default().enabled(true)).unwrap().expect("snapfiretc is on PATH");
  let errors: Vec<String> = checked.diagnostics.iter().map(|d| d.to_string()).collect();
  assert_eq!(checked.errors(), 0, "{errors:#?}");
  std::fs::remove_dir_all(&root).unwrap();
}

const ENV_PAGE: &str = "import { releaseEnv } from \"@snapfire/fsr/config\";\n\nexport default function Page() {\n  return <main><p>{releaseEnv === \"production\" ? \"live\" : releaseEnv}</p></main>;\n}\n";

/// REQUESTS 11.135. Needs `snapfiretc` on PATH, as `fsr build` does.
#[test]
fn a_module_reads_the_release_environment_the_host_was_started_under() {
  use snapfire_fsr_host::config::{Deployment, Loader};
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-public-config-{}-env", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  create(&root, NewOptions::default().fetch(false)).unwrap();
  std::fs::write(root.join("app/routes/page.tsx"), ENV_PAGE).unwrap();
  for env in ["staging", "production"] {
    std::fs::write(root.join(format!("config/fsr.{env}.toml")), "[session]\nkey = \"public-config-test-key-0123456789abcdef\"\n").unwrap();
  }
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  let module = std::fs::read_to_string(app.join("generated/config.ts")).unwrap();
  assert!(module.contains("export const releaseEnv = config.releaseEnv;"), "{module}");
  let checked = typecheck::run(&app, &Typecheck::default().enabled(true)).unwrap().expect("snapfiretc is on PATH");
  let errors: Vec<String> = checked.diagnostics.iter().map(|d| d.to_string()).collect();
  assert_eq!(checked.errors(), 0, "{errors:#?}");
  let under = |env: &str| {
    let config = Loader::at(&root).deployment(Deployment::default().release_env(env.to_owned())).config().unwrap();
    let host = Host::from_config(config).unwrap().build().unwrap_or_else(|e| panic!("boots: {e}"));
    tokio::runtime::Runtime::new().unwrap().block_on(async {
      let response = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
      String::from_utf8_lossy(&response.into_body().collect().await.unwrap().to_bytes()).into_owned()
    })
  };
  let staging = under("staging");
  assert!(staging.contains("<p>staging</p>"), "{staging}");
  let production = under("production");
  assert!(production.contains("<p>live</p>"), "{production}");
  assert!(!production.contains("id=\"sf-config\""), "nothing the browser loads reads the config module, so the document does not carry it: {production}");
  std::fs::remove_dir_all(&root).unwrap();
}

const ENV_LOADER: &str = "import { env } from \"@snapfire/fsr/host\";\n\nexport async function load() {\n  return { shop: env(\"SF_TEST_SHOP_NAME\", { plain: true }), token: env(\"SF_TEST_API_TOKEN\") };\n}\n";

fn env_page(shown: &str) -> String {
  format!("import type {{ RootProps }} from \"@generated/client\";\n\nexport default function Page({{ shop, token }}: RootProps) {{\n  return <main><p>{{{shown}}}</p><i>{{token.length}}</i><b>{{shop.length}}</b></main>;\n}}\n")
}

/// REQUESTS 11.138. Needs `snapfiretc` on PATH, as `fsr build` does.
#[test]
fn a_loader_reads_the_environment_and_a_marked_value_stays_on_the_server() {
  // Safe: nextest runs each test in a process of its own and nothing else here reads the environment yet.
  unsafe {
    std::env::set_var("SF_TEST_SHOP_NAME", "Corner Shop");
    std::env::set_var("SF_TEST_API_TOKEN", "sk_test_9f3a71c2d4");
  }
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-public-config-{}-environment", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  create(&root, NewOptions::default().fetch(false)).unwrap();
  let app = root.join("app");
  std::fs::write(app.join("routes/page.loader.ts"), ENV_LOADER).unwrap();
  let answer = |shown: &str| {
    std::fs::write(app.join("routes/page.tsx"), env_page(shown)).unwrap();
    let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
    write(&app, &built).unwrap();
    let host = Host::from_config(Config::load(&root).unwrap()).unwrap().build().unwrap_or_else(|e| panic!("boots: {e}"));
    tokio::runtime::Runtime::new().unwrap().block_on(async {
      let response = host.handle(Request::get("/").body(Bytes::new()).unwrap()).await;
      let status = response.status().as_u16();
      (status, String::from_utf8_lossy(&response.into_body().collect().await.unwrap().to_bytes()).into_owned())
    })
  };

  let (status, html) = answer("shop");
  assert_eq!(status, 200, "{html}");
  assert!(html.contains("<p>Corner Shop</p><i>18</i><b>11</b>"), "the plain value is shown and the marked one is read on the server: {html}");
  let checked = typecheck::run(&app, &Typecheck::default().enabled(true)).unwrap().expect("snapfiretc is on PATH");
  let errors: Vec<String> = checked.diagnostics.iter().map(|d| d.to_string()).collect();
  assert_eq!(checked.errors(), 0, "{errors:#?}");

  let (status, html) = answer("token");
  assert_eq!(status, 500, "a page that shows the marked value is refused: {html}");
  assert!(!html.contains("sk_test_9f3a71c2d4"), "{html}");

  unsafe {
    std::env::remove_var("SF_TEST_API_TOKEN");
  }
  let refused = Host::from_config(Config::load(&root).unwrap()).map(|_| ()).err().expect("a host with a variable missing does not start").to_string();
  assert!(refused.contains("the environment has no `SF_TEST_API_TOKEN`"), "{refused}");

  std::fs::write(app.join("routes/page.loader.ts"), "import { env } from \"@snapfire/fsr/host\";\n\nexport async function load({ query }: { query: { name: string } }) {\n  return { shop: env(query.name), token: \"\" };\n}\n").unwrap();
  let refused = build(&app, &Options::beside(&app)).err().expect("a name that is computed is refused").to_string();
  assert!(refused.contains("a name that is not a string written out"), "{refused}");
  std::fs::remove_dir_all(&root).unwrap();
}

