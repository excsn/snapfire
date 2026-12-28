//! A seed that lands over an island's write: the key reads as the seed, its
//! listeners hear the change and every key derived from it is computed again.

use std::path::PathBuf;

use snapfire_fsr_cli::{test, Options};

const SPEC: &str = r#"import { contribute, derive, get, key, reset, seed, set, subscribe } from "@snapfire/fsr/client/store";
import { expect, test } from "@snapfire/fsr/client/testing";

const price = key<number>("order/price");
const size = key<string>("order/size");
const line = key<string>("order/line");

derive(line, [size, price], (read) => `${read(size) ?? "250g"} at $${read(price) ?? 0}`);

function heard(k: string): unknown[] {
  const values: unknown[] = [];
  subscribe(k, (value) => values.push(value));
  return values;
}

test("a segment's seed over an island's write notifies the key and recomputes what derives from it", () => {
  reset();
  contribute([{ k: "page", p: [], v: { "order/price": 12 } }]);
  set(size, "1kg");
  set(price, 40);
  expect(get(line)).toEqual("1kg at $40");
  const prices = heard("order/price");
  const lines = heard("order/line");
  contribute([{ k: "page", p: [], v: { "order/price": 12 } }]);
  expect(get(price), "the seed replaced the write").toEqual(12);
  expect(prices, "the price's listener heard the seed").toEqual([12]);
  expect(get(line), "the derived key was computed again").toEqual("1kg at $12");
  expect(lines, "the derived key's listener heard it").toEqual(["1kg at $12"]);
});

test("a seed() over an island's write notifies the key and recomputes what derives from it", () => {
  reset();
  seed({ "order/price": 12 });
  set(size, "1kg");
  set(price, 40);
  const prices = heard("order/price");
  const lines = heard("order/line");
  seed({ "order/price": 12 });
  expect(get(price)).toEqual(12);
  expect(prices).toEqual([12]);
  expect(get(line)).toEqual("1kg at $12");
  expect(lines).toEqual(["1kg at $12"]);
});

test("a seed of a key no segment held before, over an island's write, notifies the key", () => {
  reset();
  set(price, 40);
  const prices = heard("order/price");
  contribute([{ k: "page", p: [], v: { "order/price": 12 } }]);
  expect(get(price)).toEqual(12);
  expect(prices).toEqual([12]);
});

test("a seed equal to the island's write changes nothing and notifies nobody", () => {
  reset();
  contribute([{ k: "page", p: [], v: { "order/price": 12 } }]);
  set(price, 40);
  const prices = heard("order/price");
  contribute([{ k: "page", p: [], v: { "order/price": 40 } }]);
  expect(get(price)).toEqual(40);
  expect(prices).toEqual([]);
});

test("a default under an island's write keeps the write and notifies nobody", () => {
  reset();
  contribute([{ k: "page", p: [], v: {}, d: { "order/price": 12 } }]);
  set(price, 40);
  const prices = heard("order/price");
  contribute([{ k: "page", p: [], v: {}, d: { "order/price": 12 } }]);
  expect(get(price)).toEqual(40);
  expect(prices).toEqual([]);
});
"#;

fn app() -> PathBuf {
  snapfire_fsr_test_internal::use_build_tools();
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-store-reseed-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  let dir = root.join("app");
  std::fs::create_dir_all(root.join("config")).unwrap();
  std::fs::write(root.join("config/fsr.common.toml"), "[server]\nlisten = \"127.0.0.1:0\"\n\n[session]\nkey = \"reseed-key\"\nttl = \"1h\"\n").unwrap();
  for (name, source) in [
    ("importmap.json", r#"{"imports":{"@snapfire/fsr/client":"/static/js/fsr/index.js","@snapfire/fsr/client/store":"/static/js/fsr/store.js"}}"#),
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("tests/store.spec.ts", SPEC),
  ] {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, source).unwrap();
  }
  dir
}

#[test]
fn a_seed_over_an_island_s_write_notifies_its_listeners_and_its_derived_keys() {
  let dir = app();
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  let _ = std::fs::remove_dir_all(dir.parent().unwrap());
  assert_eq!((summary.failed, summary.passed), (0, 5), "{summary}");
}
