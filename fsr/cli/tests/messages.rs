//! Message catalogs: `locales/<tag>.yaml` holding ICU MessageFormat, read by the build and written by `t`. REQUESTS 11.141.

use std::path::{Path, PathBuf};

use bytes::Bytes;
use http::Request;
use http_body_util::BodyExt;
use snapfire_fsr_cli::new::{create, NewOptions};
use snapfire_fsr_cli::{build, write, Options};
use snapfire_fsr_host::config::Config;
use snapfire_fsr_host::Host;

fn project(tag: &str, files: &[(&str, &str)]) -> PathBuf {
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-messages-{}-{tag}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  create(&root, NewOptions::default().fetch(false)).unwrap();
  let toml = root.join("config/fsr.common.toml");
  let text = std::fs::read_to_string(&toml).unwrap();
  std::fs::write(&toml, format!("{text}\n[locales]\nsupported = [\"en-US\", \"fr-FR\"]\ndefault = \"en-US\"\n")).unwrap();
  for (path, text) in files {
    let file = root.join("app").join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
  }
  root
}

fn documents(root: &Path, paths: &[&str]) -> Vec<String> {
  let host = Host::from_config(Config::load(root).unwrap()).unwrap().build().unwrap_or_else(|e| panic!("boots: {e}"));
  let runtime = tokio::runtime::Runtime::new().unwrap();
  runtime.block_on(async {
    let mut out = Vec::new();
    for path in paths {
      let response = host.handle(Request::get(*path).body(Bytes::new()).unwrap()).await;
      let body = response.into_body().collect().await.unwrap().to_bytes();
      out.push(String::from_utf8_lossy(&body).into_owned());
    }
    out
  })
}

const EN: &str = "# What the cart page says.\ncart:\n  title: Your cart\n  count: \"{count, plural, =0 {Nothing yet} one {# item} other {# items}}\"\n  total: \"Total {amount, number, ::currency/USD}\"\n  owner: \"{name}'s cart\"\n";

const FR: &str = "cart:\n  title: Votre panier\n  count: \"{count, plural, =0 {Rien encore} one {# article} other {# articles}}\"\n";

const PAGE: &str = "import { t } from \"@snapfire/fsr/client\";\n\nexport default function Page() {\n  return (\n    <main>\n      <h1>{t(\"cart.title\")}</h1>\n      <p>{t(\"cart.count\", { count: 0 })}</p>\n      <p>{t(\"cart.count\", { count: 1 })}</p>\n      <p>{t(\"cart.count\", { count: 1234 })}</p>\n      <p>{t(\"cart.total\", { amount: 12.5 })}</p>\n      <p>{t(\"cart.owner\", { name: \"Ann\" })}</p>\n    </main>\n  );\n}\n";

#[test]
fn a_page_writes_icu_messages_from_the_yaml_catalogs_under_the_request_locale() {
  let root = project("read", &[("locales/en-US.yaml", EN), ("locales/fr-FR.yaml", FR), ("routes/page.tsx", PAGE)]);
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  let compiled = std::fs::read_to_string(app.join("generated/messages.json")).expect("the build writes the compiled catalogs");
  assert!(compiled.contains("\"cart.title\":\"Your cart\"") && compiled.contains("\"fr-FR\""), "{compiled}");
  assert!(compiled.starts_with("{\"browser\":[],"), "the page lowers whole, so no browser code names a message: {compiled}");
  let pages = documents(&root, &["/", "/fr-FR/"]);
  assert!(!pages[0].contains("data-sf-i18n"), "a document carries no table when the browser names no message: {}", pages[0]);
  for written in ["<h1>Your cart</h1>", "<p>Nothing yet</p>", "<p>1 item</p>", "<p>1,234 items</p>", "<p>Total $12.50</p>", "<p>Ann&#x27;s cart</p>"] {
    assert!(pages[0].contains(written) || pages[0].contains(&written.replace("&#x27;", "'")), "`{written}` in {}", pages[0]);
  }
  for written in ["<h1>Votre panier</h1>", "<p>Rien encore</p>", "<p>1 article</p>", "<p>Total 12,50", "$US</p>", "<p>Ann's cart</p>"] {
    assert!(pages[1].contains(written), "`{written}` in {}", pages[1]);
  }
  assert!(!pages[1].contains("1,234"), "a message read from the default locale still writes its numbers for the request's: {}", pages[1]);
  assert!(built.report.messages.iter().any(|line| line.contains("fr-FR") && line.contains("`cart.owner`") && line.contains("`cart.total`")), "the build says what the other locale lacks: {:?}", built.report.messages);
  std::fs::remove_dir_all(&root).unwrap();
}

const RICH_EN: &str = "cart:\n  terms: \"Read <b>the <link>terms</link></b>, {name}.\"\n  plain: No tags here\n";

const RICH_FR: &str = "cart:\n  terms: \"{name}, lisez <link>les <b>conditions</b></link>.\"\n";

const RICH_PAGE: &str = "import { rich } from \"@snapfire/fsr/client\";\n\nexport default function Page() {\n  const tags = {\n    b: (children: unknown, key: number) => <b key={key}>{children}</b>,\n    link: (children: unknown, key: number) => <a key={key} href=\"/terms\">{children}</a>,\n  };\n  return (\n    <main>\n      <p>{rich(\"cart.terms\", { name: \"Ann\" }, tags)}</p>\n      <p>{rich(\"cart.plain\", null, tags)}</p>\n    </main>\n  );\n}\n";

#[test]
fn rich_writes_each_tag_of_a_message_as_what_its_function_makes() {
  let root = project("rich", &[("locales/en-US.yaml", RICH_EN), ("locales/fr-FR.yaml", RICH_FR), ("routes/page.tsx", RICH_PAGE)]);
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  let pages = documents(&root, &["/", "/fr-FR/"]);
  assert!(pages[0].contains("<p>Read <b>the <a href=\"/terms\">terms</a></b>, Ann.</p><p>No tags here</p>"), "{}", pages[0]);
  assert!(pages[1].contains("<p>Ann, lisez <a href=\"/terms\">les <b>conditions</b></a>.</p>"), "a locale orders and nests the tags its own way: {}", pages[1]);
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_message_that_does_not_parse_stops_the_build_with_its_file_and_key() {
  let broken = "cart:\n  title: Your cart\n  count: \"{count, plural, one {# item}}\"\n  flag: true\n";
  let root = project("broken", &[("locales/en-US.yaml", broken), ("routes/page.tsx", PAGE)]);
  let app = root.join("app");
  let refused = build(&app, &Options::beside(&app)).err().expect("the build refuses the catalog").to_string();
  assert!(refused.contains("locales/en-US.yaml") && refused.contains("`cart.count`") && refused.contains("hold no `other`"), "{refused}");
  assert!(refused.contains("`cart.flag`") && refused.contains("put it in quotes"), "{refused}");
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn two_catalogs_for_one_locale_stop_the_build() {
  let root = project("twice", &[("locales/en-US.yaml", EN), ("locales/en_US.yaml", EN), ("routes/page.tsx", PAGE)]);
  let app = root.join("app");
  let refused = build(&app, &Options::beside(&app)).err().expect("the build refuses the second catalog").to_string();
  assert!(refused.contains("the same locale under another spelling"), "{refused}");
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_catalog_in_the_first_form_stops_the_build_and_names_the_command_that_converts_it() {
  let root = project("toml", &[("locales/en-US.toml", "[cart]\ntitle = \"Your cart\"\n"), ("routes/page.tsx", PAGE)]);
  let app = root.join("app");
  let refused = build(&app, &Options::beside(&app)).err().expect("the build refuses a TOML catalog").to_string();
  assert!(refused.contains("locales/en-US.toml") && refused.contains("fsr migrate"), "{refused}");
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_host_with_catalogs_and_no_compiled_messages_says_to_build() {
  let root = project("unbuilt", &[("locales/en-US.yaml", EN), ("routes/page.tsx", PAGE)]);
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  std::fs::remove_file(app.join("generated/messages.json")).unwrap();
  let refused = match Host::from_config(Config::load(&root).unwrap()).unwrap().build() {
    Ok(_) => panic!("the host boots without the compiled catalogs"),
    Err(e) => e.to_string(),
  };
  assert!(refused.contains("generated/messages.json") && refused.contains("fsr build"), "{refused}");
  std::fs::remove_dir_all(&root).unwrap();
}

const TYPED_EN: &str = "cart:\n  title: Your cart\n  count: \"{count, plural, one {# item} other {# items}}\"\n  since: \"Since {when, date, long}\"\n  terms: \"Read <b>the <link>terms</link></b>, {name}.\"\n";

const TYPED_PAGE: &str = "import { rich, t } from \"@snapfire/fsr/client\";\nimport type { MessageKey } from \"@snapfire/fsr/client/i18n\";\n\nconst heading: MessageKey = \"cart.title\";\n\nexport default function Page() {\n  return (\n    <main>\n      <h1>{t(\"cart.title\")}</h1>\n      <p>{t(\"cart.count\", { count: 2 })}</p>\n      <p>{t(\"cart.since\", { when: Date.UTC(2026, 0, 1) })}</p>\n      <p>{rich(\"cart.terms\", { name: \"Ann\" }, { b: (children, key) => <b key={key}>{children}</b>, link: (children, key) => <a key={key} href=\"/terms\">{children}</a> })}</p>\n      <p>{heading}</p>\n    </main>\n  );\n}\n";

/// The key no catalog has and the message with tags are held in constants, which the build's own scan does not follow and the type check does.
const MISTYPED_PAGE: &str = "import { rich, t } from \"@snapfire/fsr/client\";\n\nconst nope = \"cart.nope\";\nconst terms = \"cart.terms\";\n\nexport default function Page() {\n  return (\n    <main>\n      <h1>{t(nope)}</h1>\n      <p>{t(\"cart.count\")}</p>\n      <p>{t(\"cart.count\", { count: \"two\" })}</p>\n      <p>{t(terms, { name: \"Ann\" })}</p>\n      <p>{rich(\"cart.terms\", { name: \"Ann\" }, { b: (children, key) => <b key={key}>{children}</b> })}</p>\n    </main>\n  );\n}\n";

/// Needs `snapfiretc` on PATH, as `fsr build` does.
#[test]
fn the_type_check_holds_each_call_against_the_catalog() {
  use snapfire_fsr_cli::typecheck::{self, Typecheck};
  let errors = |tag: &str, page: &str| {
    let root = project(tag, &[("locales/en-US.yaml", TYPED_EN), ("routes/page.tsx", page)]);
    let app = root.join("app");
    let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
    write(&app, &built).unwrap();
    let declared = std::fs::read_to_string(app.join("generated/messages.d.ts")).expect("the build declares the messages");
    assert!(declared.contains("\"cart.count\": { args: { count: number | bigint }; tags: never };") && declared.contains("\"cart.terms\": { args: { name: string | number | boolean | bigint }; tags: \"b\" | \"link\" };"), "{declared}");
    let checked = typecheck::run(&app, &Typecheck::default().enabled(true)).unwrap().expect("snapfiretc is on PATH");
    let lines: Vec<String> = checked.diagnostics.iter().map(|d| d.to_string()).collect();
    std::fs::remove_dir_all(&root).unwrap();
    lines
  };
  let clean = errors("typed", TYPED_PAGE);
  assert!(clean.is_empty(), "{clean:#?}");
  let found = errors("mistyped", MISTYPED_PAGE);
  for (line, what) in [(9, "a key no catalog has"), (10, "a missing argument"), (11, "an argument of the wrong kind"), (12, "a message with tags read by t"), (13, "a tag with no function")] {
    assert!(found.iter().any(|error| error.contains(&format!("routes/page.tsx({line},"))), "{what} on line {line}: {found:#?}");
  }
  assert_eq!(found.len(), 5, "{found:#?}");
}

/// REQUESTS 11.141. Needs `snapfiretc` on PATH, as `fsr build` does.
#[test]
fn the_type_check_takes_rich_without_tags_as_the_pieces_of_the_message() {
  use snapfire_fsr_cli::typecheck::{self, Typecheck};
  let page = "import { rich } from \"@snapfire/fsr/client\";\nimport type { MessagePiece } from \"@snapfire/fsr/client/i18n\";\n\nconst terms: MessagePiece[] = rich(\"cart.terms\", { name: \"Ann\" });\nconst title: MessagePiece[] = rich(\"cart.title\");\nconst unnamed = rich(\"cart.terms\");\n\nexport default function Page() {\n  return <p>{terms.length + title.length + unnamed.length}</p>;\n}\n";
  let root = project("pieces", &[("locales/en-US.yaml", TYPED_EN), ("routes/page.tsx", page)]);
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  let checked = typecheck::run(&app, &Typecheck::default().enabled(true)).unwrap().expect("snapfiretc is on PATH");
  let found: Vec<String> = checked.diagnostics.iter().map(|d| d.to_string()).collect();
  std::fs::remove_dir_all(&root).unwrap();
  assert_eq!(found.len(), 1, "{found:#?}");
  assert!(found[0].contains("routes/page.tsx(6,"), "the call that leaves out the argument its message reads: {found:#?}");
}

const MISNAMED_PAGE: &str = "import { i18n, t } from \"@snapfire/fsr/client\";\n\nexport default function Page({ which }: { which: string }) {\n  return (\n    <main>\n      <h1>{t(\"cart.titel\")}</h1>\n      <p>{i18n.t(\"cart.count\", { count: 2 })}</p>\n      <p>{t(\"cart.terms\", { name: \"Ann\" })}</p>\n    </main>\n  );\n}\n";

#[test]
fn a_key_written_out_that_no_catalog_has_stops_the_build_at_its_line() {
  let root = project("misnamed", &[("locales/en-US.yaml", TYPED_EN), ("routes/page.tsx", MISNAMED_PAGE)]);
  let app = root.join("app");
  let refused = build(&app, &Options::beside(&app)).err().expect("the build refuses the key").to_string();
  assert!(refused.contains("routes/page.tsx:6: `t(\"cart.titel\")`") && refused.contains("no catalog has") && refused.contains("`cart.title`"), "the call, its line and the nearest key: {refused}");
  assert!(refused.contains("routes/page.tsx:8: `t(\"cart.terms\")`") && refused.contains("`rich`"), "a message with tags read by t: {refused}");
  assert!(!refused.contains("cart.count"), "a key the catalog has is not named: {refused}");
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_build_says_which_keys_no_code_names() {
  let root = project("unused", &[("locales/en-US.yaml", TYPED_EN), ("routes/page.tsx", "import { t } from \"@snapfire/fsr/client\";\n\nexport default function Page() {\n  return <h1>{t(\"cart.title\")}</h1>;\n}\n")]);
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  assert!(built.report.messages.iter().any(|line| line.contains("no code names") && line.contains("`cart.count`") && line.contains("`cart.since`") && line.contains("`cart.terms`") && !line.contains("`cart.title`")), "{:?}", built.report.messages);
  std::fs::write(app.join("routes/page.tsx"), "import { t } from \"@snapfire/fsr/client\";\nimport type { MessageKey } from \"@snapfire/fsr/client/i18n\";\n\nexport default function Page({ which }: { which: MessageKey }) {\n  return <h1>{t(which)}</h1>;\n}\n").unwrap();
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  assert!(!built.report.messages.iter().any(|line| line.contains("no code names")), "a key worked out as the program runs may be any of them: {:?}", built.report.messages);
  std::fs::remove_dir_all(&root).unwrap();
}

/// REQUESTS 11.141.
#[test]
fn a_page_carries_the_messages_its_own_browser_code_names_and_a_navigation_adds_the_next_pages() {
  let island = |name: &str, key: &str| format!("import {{ useState }} from \"react\";\nimport {{ t }} from \"@snapfire/fsr/client\";\n\nexport default function {name}() {{\n  const [n, setN] = useState(0);\n  return <button onClick={{() => setN(n + 1)}}>{{t(\"{key}\")}} {{n}}</button>;\n}}\n");
  let page = |name: &str| format!("import {name} from \"@src/{name}\";\nimport {{ t }} from \"@snapfire/fsr/client\";\n\nexport default function Page() {{\n  return (\n    <main>\n      <h1>{{t(\"pages.heading\")}}</h1>\n      <{name} />\n    </main>\n  );\n}}\n");
  let (save, count) = (island("Save", "buttons.save"), island("Count", "cart.title"));
  let (home, cart) = (page("Save"), page("Count"));
  let root = project(
    "per-page",
    &[
      ("locales/en-US.yaml", "pages:\n  heading: Only the server writes this\nbuttons:\n  save: Save\ncart:\n  title: Your cart\n"),
      ("routes/page.tsx", &home),
      ("routes/cart/page.tsx", &cart),
      ("src/Save.tsx", &save),
      ("src/Count.tsx", &count),
      ("importmap.json", r#"{"imports":{"@snapfire/fsr/client":"/f","@snapfire/fsr/client/react":"/r","react":"/r","react-dom/client":"/d"}}"#),
      ("vendor/.fsr-vendor.json", r#"{"packages":{"react":{"version":"19.3.1"},"react-dom":{"version":"19.3.1"}}}"#),
    ],
  );
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  let host = Host::from_config(Config::load(&root).unwrap()).unwrap().build().unwrap_or_else(|e| panic!("boots: {e}"));
  let ask = |path: &str, headers: &[(&str, &str)]| {
    let mut request = Request::get(path);
    for (name, value) in headers {
      request = request.header(*name, *value);
    }
    tokio::runtime::Runtime::new().unwrap().block_on(async {
      let response = host.handle(request.body(Bytes::new()).unwrap()).await;
      String::from_utf8_lossy(&response.into_body().collect().await.unwrap().to_bytes()).into_owned()
    })
  };
  let table = |document: &str| {
    let at = document.find("data-sf-i18n=").expect("the document carries a table");
    document[at..document[at..].find("</script>").map_or(document.len(), |end| at + end)].to_owned()
  };
  let (home, cart) = (table(&ask("/", &[])), table(&ask("/cart", &[])));
  assert!(home.contains("\"buttons.save\"") && !home.contains("cart.title") && !home.contains("pages.heading"), "the home page carries its own island's message alone: {home}");
  assert!(cart.contains("\"cart.title\"") && !cart.contains("buttons.save"), "and the cart page its own: {cart}");

  let from_home = ask("/cart?__payload", &[("x-sf-catalog", "en-US"), ("x-sf-from", "/")]);
  assert!(from_home.lines().any(|row| row.starts_with("D ") && row.contains("\"cart.title\"")), "a navigation from a page that lacks a message carries it: {from_home}");
  let from_cart = ask("/cart?__payload", &[("x-sf-catalog", "en-US"), ("x-sf-from", "/cart")]);
  assert!(!from_cart.lines().any(|row| row.starts_with("D ")), "a navigation from a page that holds every message carries none: {from_cart}");
  let unheld = ask("/cart?__payload", &[("x-sf-from", "/")]);
  assert!(unheld.lines().any(|row| row.starts_with("D ") && row.contains("\"cart.title\"")), "a navigator holding no table gets the page's: {unheld}");
  std::fs::remove_dir_all(&root).unwrap();
}
