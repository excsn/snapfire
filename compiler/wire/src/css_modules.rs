//! CSS modules: which file is one, the name each of its classes is written as and what an import of it answers. snapfirec compiles the stylesheet and binds the import from this. A host that renders on the server reads the same names from it.

use std::collections::BTreeMap;

/// What a CSS module's file name ends in.
pub const SUFFIX: &str = ".module.css";

/// Whether `path` names a CSS module.
pub fn is_module(path: &str) -> bool {
  let path = path.split(['?', '#']).next().unwrap_or(path);
  path.len() > SUFFIX.len() && path[path.len() - SUFFIX.len()..].eq_ignore_ascii_case(SUFFIX)
}

/// What a module is named by: its path under the root the build compiles, with forward slashes, after `scope:` when the build has a scope. A scope tells apart two builds that share a document, a shell's and a site's, whose modules may sit at the same path.
pub fn key(scope: Option<&str>, path: &str) -> String {
  match scope {
    Some(scope) if !scope.is_empty() => format!("{scope}:{path}"),
    _ => path.to_owned(),
  }
}

/// The path of the module `key` names, without the build's scope.
pub fn path_of<'k>(scope: Option<&str>, key: &'k str) -> &'k str {
  match scope {
    Some(scope) if !scope.is_empty() => key.strip_prefix(scope).and_then(|rest| rest.strip_prefix(':')).unwrap_or(key),
    _ => key,
  }
}

/// The start of every scoped name of the module at `file`: its file name without the suffix, as an identifier.
fn stem(file: &str) -> String {
  let name = file.rsplit('/').next().unwrap_or(file);
  let name = &name[..name.len().saturating_sub(SUFFIX.len())];
  let mut stem: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect();
  if !stem.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
    stem.insert(0, '_');
  }
  stem
}

/// Six characters that tell the module at `file` from another of the same file name: FNV-1a over the path, in base 36.
fn tag(file: &str) -> String {
  let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
  for byte in file.bytes() {
    hash ^= u64::from(byte);
    hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
  }
  let mut out = String::new();
  for _ in 0..6 {
    out.push(char::from_digit((hash % 36) as u32, 36).unwrap_or('0'));
    hash /= 36;
  }
  out
}

/// The name the class `local` of the module at `file` is written as, `card_title_htyun2`. `file` is the module's [`key`].
pub fn scoped(file: &str, local: &str) -> String {
  format!("{}_{local}_{}", stem(file), tag(file))
}

/// The scoped name of every class of the module at `file` with `[local]` where the class's own name goes: the pattern a CSS compiler is given.
pub fn pattern(file: &str) -> String {
  scoped(file, "[local]")
}

/// One name a CSS module exports: the scoped name it compiled to and what it composes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Export {
  pub name: String,
  pub composes: Vec<Reference>,
}

/// What a `composes` names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reference {
  /// A class of the same module, by the scoped name it compiled to.
  Local(String),
  /// A class no module scopes.
  Global(String),
  /// The class `name` of the module `specifier` names, relative to the composing module.
  From { name: String, specifier: String },
}

/// The file a `composes ... from` names, under the same root as the composing module at `file`.
pub fn composed_file(file: &str, specifier: &str) -> String {
  let mut parts: Vec<&str> = file.split('/').collect();
  parts.pop();
  for part in specifier.split('/') {
    match part {
      "" | "." => {}
      ".." => {
        parts.pop();
      }
      part => parts.push(part),
    }
  }
  parts.join("/")
}

/// Each module the one at `file` composes from, once, in the order it names them.
pub fn composed_files(file: &str, exports: &BTreeMap<String, Export>) -> Vec<String> {
  let mut files = Vec::new();
  for export in exports.values() {
    for reference in &export.composes {
      if let Reference::From { specifier, .. } = reference {
        let other = composed_file(file, specifier);
        if !files.contains(&other) {
          files.push(other);
        }
      }
    }
  }
  files
}

/// What an import of the module at `file` answers: each class by its own name with the class names an element takes for it, its scoped name first and then every name it composes. `other` answers the exports of another module by its file. A module `other` cannot read contributes the scoped name alone.
pub fn classes(file: &str, exports: &BTreeMap<String, Export>, other: &dyn Fn(&str) -> Option<BTreeMap<String, Export>>) -> BTreeMap<String, String> {
  exports
    .keys()
    .map(|local| {
      let mut names = Vec::new();
      collect(file, local, exports, other, &mut names, &mut vec![(file.to_owned(), local.clone())]);
      (local.clone(), names.join(" "))
    })
    .collect()
}

fn collect(file: &str, local: &str, exports: &BTreeMap<String, Export>, other: &dyn Fn(&str) -> Option<BTreeMap<String, Export>>, names: &mut Vec<String>, seen: &mut Vec<(String, String)>) {
  let mut push = |name: String, names: &mut Vec<String>| {
    if !names.contains(&name) {
      names.push(name);
    }
  };
  let Some(export) = exports.get(local) else {
    push(scoped(file, local), names);
    return;
  };
  push(export.name.clone(), names);
  for reference in &export.composes {
    match reference {
      Reference::Global(name) => push(name.clone(), names),
      Reference::Local(compiled) => {
        let Some(composed) = exports.iter().find(|(_, held)| held.name == *compiled).map(|(composed, _)| composed.clone()) else {
          push(compiled.clone(), names);
          continue;
        };
        if !seen.contains(&(file.to_owned(), composed.clone())) {
          seen.push((file.to_owned(), composed.clone()));
          collect(file, &composed, exports, other, names, seen);
        }
      }
      Reference::From { name, specifier } => {
        let from = composed_file(file, specifier);
        if seen.contains(&(from.clone(), name.clone())) {
          continue;
        }
        seen.push((from.clone(), name.clone()));
        match other(&from) {
          Some(held) => collect(&from, name, &held, other, names, seen),
          None => push(scoped(&from, name), names),
        }
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn export(name: &str, composes: &[Reference]) -> Export {
    Export { name: name.to_owned(), composes: composes.to_vec() }
  }

  #[test]
  fn a_file_is_a_module_by_its_suffix_and_a_class_is_named_for_its_file() {
    assert!(is_module("src/ui/Card.module.css") && is_module("./Card.MODULE.CSS?v=1"));
    assert!(!is_module("src/ui/card.css") && !is_module(".module.css") && !is_module("src/module.css.ts"));
    let title = scoped("src/ui/Card.module.css", "title");
    assert!(title.starts_with("Card_title_") && title.len() == "Card_title_".len() + 6, "{title}");
    assert_eq!((scoped("ui/card.module.css", "title"), pattern("ui/card.module.css")), ("card_title_htyun2".to_owned(), "card_[local]_htyun2".to_owned()), "the names the guides print");
    assert_eq!(pattern("src/ui/Card.module.css"), title.replace("title", "[local]"));
    assert_ne!(scoped("src/ui/Card.module.css", "title"), scoped("src/shop/Card.module.css", "title"), "the path tells two modules of one name apart");
    assert!(scoped("src/2col.module.css", "a").starts_with("_2col_a_") && scoped("src/my card.module.css", "a").starts_with("my_card_a_"));
    let (shell, site) = (key(None, "src/ui/Card.module.css"), key(Some("blog"), "src/ui/Card.module.css"));
    assert_eq!((shell.as_str(), site.as_str()), ("src/ui/Card.module.css", "blog:src/ui/Card.module.css"));
    assert_ne!(scoped(&shell, "title"), scoped(&site, "title"), "a scope tells a site's module from the shell's at the same path");
    assert!(scoped(&site, "title").starts_with("Card_title_"));
    assert_eq!((path_of(Some("blog"), &site), path_of(None, &shell), composed_file(&site, "../shared.module.css")), ("src/ui/Card.module.css", "src/ui/Card.module.css", "blog:src/shared.module.css".to_owned()));
  }

  #[test]
  fn an_import_answers_each_class_with_every_name_it_composes() {
    let file = "src/ui/Card.module.css";
    let exports = BTreeMap::from([
      ("title".to_owned(), export(&scoped(file, "title"), &[])),
      ("badge".to_owned(), export(&scoped(file, "badge"), &[Reference::Local(scoped(file, "title")), Reference::Global("pill".to_owned())])),
      ("lead".to_owned(), export(&scoped(file, "lead"), &[Reference::Local(scoped(file, "badge")), Reference::From { name: "base".to_owned(), specifier: "../shared.module.css".to_owned() }])),
      ("lost".to_owned(), export(&scoped(file, "lost"), &[Reference::From { name: "x".to_owned(), specifier: "./missing.module.css".to_owned() }])),
    ]);
    let shared = BTreeMap::from([
      ("base".to_owned(), export(&scoped("src/shared.module.css", "base"), &[Reference::Local(scoped("src/shared.module.css", "reset"))])),
      ("reset".to_owned(), export(&scoped("src/shared.module.css", "reset"), &[])),
    ]);
    let other = |path: &str| (path == "src/shared.module.css").then(|| shared.clone());
    let classes = classes(file, &exports, &other);
    assert_eq!(classes["title"], scoped(file, "title"));
    assert_eq!(classes["badge"], format!("{} {} pill", scoped(file, "badge"), scoped(file, "title")));
    assert_eq!(classes["lead"], format!("{} {} {} pill {} {}", scoped(file, "lead"), scoped(file, "badge"), scoped(file, "title"), scoped("src/shared.module.css", "base"), scoped("src/shared.module.css", "reset")));
    assert_eq!(classes["lost"], format!("{} {}", scoped(file, "lost"), scoped("src/ui/missing.module.css", "x")));
    assert_eq!(composed_files(file, &exports), ["src/shared.module.css", "src/ui/missing.module.css"]);
  }
}
