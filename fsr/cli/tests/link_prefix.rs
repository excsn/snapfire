//! A `<Link match="prefix">` marks its own page and every page under it, whether its `href` ends in `/` or not. `href="/"` marks only the root.

use snapfire_fsr_cli::new::{create, NewOptions};
use snapfire_fsr_host::config::Config;

const LAYOUT: &str = r#"import type { Children } from "@snapfire/fsr/template";
import { Link } from "@snapfire/fsr/components";

export default function Layout({ children }: { children: Children }) {
  return (
    <div>
      <nav>
        <Link href="/" match="prefix">home</Link>
        <Link href="/billing/" match="prefix">billing</Link>
        <Link href="/docs" match="prefix">docs</Link>
      </nav>
      <main>{children}</main>
    </div>
  );
}
"#;

const PAGE: &str = "export default function Page() {\n  return <p>page</p>;\n}\n";

fn anchor<'a>(html: &'a str, href: &str) -> &'a str {
  let at = html.find(&format!("href=\"{href}\"")).unwrap_or_else(|| panic!("no link to {href} in {html}"));
  let start = html[..at].rfind('<').unwrap();
  &html[start..at + html[at..].find('>').unwrap()]
}

#[test]
fn a_prefix_link_marks_the_pages_under_it_with_or_without_a_trailing_slash() {
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-link-prefix-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  create(&root, NewOptions::default().fetch(false)).unwrap();
  let app = root.join("app");
  std::fs::write(app.join("routes/layout.tsx"), LAYOUT).unwrap();
  for route in ["billing", "billing/overdue", "docs", "docs/intro"] {
    std::fs::create_dir_all(app.join("routes").join(route)).unwrap();
    std::fs::write(app.join("routes").join(route).join("page.tsx"), PAGE).unwrap();
  }
  let built = snapfire_fsr_cli::build(&app, &snapfire_fsr_cli::Options::beside(&app)).expect("builds");
  snapfire_fsr_cli::write(&app, &built).expect("writes");
  let host = snapfire_fsr_host::Host::from_config(Config::load(&root).unwrap()).unwrap().build().unwrap();
  let runtime = tokio::runtime::Runtime::new().unwrap();
  let render = |path: &str| runtime.block_on(host.render_to_string(path, snapfire_fsr_host::RenderMode::Html, snapfire_fsr_runtime::SessionCell::default())).unwrap();

  let marked = |html: &str, href: &str| anchor(html, href).contains("aria-current=\"true\"");
  for (path, home, billing, docs) in [("/", true, false, false), ("/billing/overdue", false, true, false), ("/docs", false, false, true), ("/docs/intro", false, false, true)] {
    let html = render(path);
    assert_eq!((marked(&html, "/"), marked(&html, "/billing/"), marked(&html, "/docs")), (home, billing, docs), "{path}: {html}");
  }
  std::fs::remove_dir_all(&root).unwrap();
}
