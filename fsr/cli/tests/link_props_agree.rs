//! The authoring `LinkProps`, the client's `LinkOptions` and the React adapter's `LinkProps` declare exactly the props the lowering reads on `<Link>`, beside `href` and the anchor's own attributes.

use std::collections::BTreeSet;
use std::path::Path;

fn declared(file: &str, opening: &str) -> BTreeSet<String> {
  let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(file)).unwrap();
  let start = text.find(opening).unwrap_or_else(|| panic!("no `{opening}` in {file}")) + opening.len();
  let body = &text[start..start + text[start..].find("\n}").unwrap()];
  body
    .lines()
    .filter_map(|line| {
      let line = line.trim();
      let name: String = line.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
      (!name.is_empty() && line[name.len()..].trim_start_matches('?').starts_with(':')).then_some(name)
    })
    .filter(|name| name != "href")
    .collect()
}

fn lowered() -> BTreeSet<String> {
  snapfire_fsr_lower::LINK_PROPS.iter().map(|prop| (*prop).to_owned()).collect()
}

#[test]
fn the_authoring_link_props_are_the_ones_the_lowering_reads() {
  assert_eq!(declared("embedded/authoring/template.d.ts", "export interface LinkProps extends AnchorAttributes {"), lowered());
}

#[test]
fn the_client_link_options_are_the_ones_the_lowering_reads() {
  assert_eq!(declared("../client/src/link.ts", "export interface LinkOptions {"), lowered());
}

#[test]
fn the_react_link_props_are_the_ones_the_lowering_reads() {
  assert_eq!(declared("../client/src/react.ts", "export interface LinkProps extends AnchorHTMLAttributes<HTMLAnchorElement> {"), lowered());
}
