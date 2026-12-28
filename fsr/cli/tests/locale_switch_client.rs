//! In the browser a navigation to the page it shows under another locale patches the document in place: the chrome keeps its nodes, a component the browser draws keeps its state and both read the new locale's messages.

use std::path::PathBuf;

use snapfire_fsr_cli::{test, Options};

fn app(tag: &str, files: &[(&str, &str)]) -> PathBuf {
  snapfire_fsr_test_internal::use_build_tools();
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-locale-switch-{tag}-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  let dir = root.join("app");
  std::fs::create_dir_all(dir.join("routes")).unwrap();
  std::fs::create_dir_all(root.join("config")).unwrap();
  std::fs::write(
    root.join("config/fsr.common.toml"),
    "[server]\nlisten = \"127.0.0.1:0\"\n\n[session]\nkey = \"runner-test-key\"\nttl = \"1h\"\n\n[locales]\nsupported = [\"en\", \"fr\"]\ndefault = \"en\"\n",
  )
  .unwrap();
  let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/ops_console_react_ts/app");
  for package in ["react", "react-dom"] {
    let to = dir.join("vendor").join(package);
    std::fs::create_dir_all(&to).unwrap();
    for entry in std::fs::read_dir(example.join("vendor").join(package)).unwrap() {
      let entry = entry.unwrap();
      std::fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
    }
  }
  std::fs::copy(example.join("vendor/.fsr-vendor.json"), dir.join("vendor/.fsr-vendor.json")).unwrap();
  std::fs::write(
    dir.join("importmap.json"),
    r#"{"imports":{"@snapfire/fsr/client":"/static/js/fsr/index.js","@snapfire/fsr/client/react":"/static/js/fsr/react.js","react":"/static/js/vendor/react/react.bundle.mjs","react/jsx-runtime":"/static/js/vendor/react/jsx-runtime.bundle.mjs","react-dom/client":"/static/js/vendor/react-dom/client.bundle.mjs"}}"#,
  )
  .unwrap();
  for (name, source) in files {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, source).unwrap();
  }
  dir
}

const EN: &str = "cart:\n  title: Your cart\n  count: \"{count, plural, one {# item} other {# items}}\"\n";
const FR: &str = "cart:\n  title: Votre panier\n  count: \"{count, plural, one {# article} many {# articles} other {# articles}}\"\n";

const LAYOUT: &str = r#"import type { Children } from "@snapfire/fsr/template";

export default function Layout({ children }: { children: Children }) {
  return (
    <div>
      <p id="chrome">chrome</p>
      <main>{children}</main>
    </div>
  );
}
"#;

const STATIC_PAGE: &str = r#"import { t } from "@snapfire/fsr/client";

export default function Page() {
  return <h1>{t("cart.title")}</h1>;
}
"#;

const STATIC_SPEC: &str = r#"import { localePath, navigate } from "@snapfire/fsr/client";
import { expect, load, settle, test } from "@snapfire/fsr/client/testing";

test("a navigation to the same page under another locale keeps the chrome and writes the page in that locale", async () => {
  await load("/");
  const chrome = document.getElementById("chrome") as HTMLElement & { held?: boolean };
  chrome.held = true;
  expect(document.querySelector("h1")?.textContent).toEqual("Your cart");
  await navigate(localePath("fr"));
  await settle();
  expect(window.location.pathname, "the address").toEqual("/fr");
  expect(document.documentElement.getAttribute("lang"), "the document's language").toEqual("fr");
  expect(document.querySelector("h1")?.textContent, "the page").toEqual("Votre panier");
  expect((document.getElementById("chrome") as HTMLElement & { held?: boolean }).held, "the chrome's own node").toEqual(true);
  await navigate(localePath("en"));
  await settle();
  expect(window.location.pathname, "the address back in the default locale").toEqual("/en");
  expect(document.documentElement.getAttribute("lang"), "the document's language back in the default locale").toEqual("en");
  expect(document.querySelector("h1")?.textContent, "the page back in the default locale").toEqual("Your cart");
  expect((document.getElementById("chrome") as HTMLElement & { held?: boolean }).held, "the chrome's own node after both").toEqual(true);
});
"#;

const DRAWN_PAGE: &str = r#"import Cart from "@src/Cart";

export default function Page() {
  return <Cart />;
}
"#;

const DRAWN_CART: &str = r#"import { useState } from "react";
import { t } from "@snapfire/fsr/client";
import { useLocale } from "@snapfire/fsr/client/react";

let draws = 0;

export default function Cart() {
  draws += 1;
  const locale = useLocale();
  const [count, setCount] = useState(1);
  return (
    <button id="cart" data-locale={locale} onClick={() => setCount(count + 1)}>
      {t("cart.count", { count })}
    </button>
  );
}
"#;

const DRAWN_SPEC: &str = r#"import { localePath, navigate } from "@snapfire/fsr/client";
import { expect, fireEvent, load, settle, test } from "@snapfire/fsr/client/testing";

test("a component the browser draws keeps its state through a change of locale and reads the new messages", async () => {
  await load("/");
  await settle();
  await fireEvent.click(document.getElementById("cart")!);
  await fireEvent.click(document.getElementById("cart")!);
  await settle();
  expect(document.getElementById("cart")?.textContent).toEqual("3 items");
  await navigate(localePath("fr"));
  await settle();
  expect(document.documentElement.getAttribute("lang"), "the document's language").toEqual("fr");
  expect(document.getElementById("cart")?.getAttribute("data-locale"), "what useLocale answers").toEqual("fr");
  expect(document.getElementById("cart")?.textContent, "the count it held, in the new locale's words").toEqual("3 articles");
});
"#;

#[test]
fn a_navigation_to_the_same_page_under_another_locale_keeps_the_chrome() {
  let dir = app("static", &[("locales/en.yaml", EN), ("locales/fr.yaml", FR), ("routes/layout.tsx", LAYOUT), ("routes/page.tsx", STATIC_PAGE), ("tests/locale.spec.tsx", STATIC_SPEC)]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!(summary.failed, 0, "{summary}");
  assert_eq!(summary.passed, 1, "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_component_the_browser_draws_keeps_its_state_through_a_change_of_locale() {
  let dir = app(
    "drawn",
    &[("locales/en.yaml", EN), ("locales/fr.yaml", FR), ("routes/layout.tsx", LAYOUT), ("routes/page.tsx", DRAWN_PAGE), ("src/Cart.tsx", DRAWN_CART), ("tests/locale.spec.tsx", DRAWN_SPEC)],
  );
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!(summary.failed, 0, "{summary}");
  assert_eq!(summary.passed, 1, "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}
