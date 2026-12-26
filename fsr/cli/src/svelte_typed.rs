//! Svelte components as TypeScript the checker reads: `snapfirec-svelte` turns each `.svelte` file under the source directories into `generated/svelte/<file>.tsx` through svelte2tsx, beside a source map, so the component's script and every expression its template holds are checked. A diagnostic in that code is named where the component wrote it.
//!
//! The files are checked in a program of their own, [`CONFIG`] beside them, which `tsconfig.json` leaves them out of. A page or a module that imports a component still reads it through the foreign shim, since a page places it in FSR's templates rather than Svelte's. Svelte's own declarations of `*.svelte` stay out of that program. A component that imports another reaches the other's converted file by its relative path. Any other relative import is pointed back at the component's own directory.

use std::path::Path;

use snapfire_compiler_wire::{Options, Outcome, Unit};

use crate::plugins::{Plugins, Refusal};
use crate::BuildError;

/// Where the converted components and the declarations they read are written, under the application.
pub const DIR: &str = "generated/svelte";

/// The declaration that gives svelte2tsx's element list the elements it lacks, in [`DIR`].
const ELEMENTS: &str = "svelte-elements.d.ts";

/// The special elements `svelte/elements` declares and svelte2tsx's `svelte-jsx-v4.d.ts` does not list, whose attributes otherwise fall to that list's index signature and type as `any`.
const UNLISTED_ELEMENTS: &[&str] = &["svelte:boundary"];

/// Each of [`UNLISTED_ELEMENTS`] merged into `svelteHTML.IntrinsicElements` with the attributes `svelte/elements` declares for it.
fn elements() -> String {
  let mut out = String::from("declare namespace svelteHTML {\n  interface IntrinsicElements {\n");
  for element in UNLISTED_ELEMENTS {
    out.push_str(&format!("    \"{element}\": import(\"svelte/elements\").SvelteHTMLElements[\"{element}\"];\n"));
  }
  out.push_str("  }\n}\n");
  out
}

/// The module a converted component reads FSR's components from, in [`DIR`] without its extension.
const COMPONENTS: &str = "fsr-components";

/// FSR's components as the Svelte components the bundle gives a `.svelte` file, for the checker: each of `SVELTE_COMPONENT_FILES` as a Svelte component over the props the template dialect declares for it, with `children` a snippet and `class` where the dialect writes `className`. The dialect's declarations are read whatever framework the application's own `@snapfire/fsr/components` types as. Every type of that module is exported as it is. `types` is the application's types directory.
fn components(types: &str) -> String {
  let up = "../".repeat(DIR.matches('/').count() + 1);
  let module = format!("{up}{}/{}/template", types.trim_end_matches('/'), crate::types::AUTHORING_PACKAGE);
  let mut out = format!("import type {{ Component, ComponentConstructorOptions, Snippet, SvelteComponent }} from \"svelte\";\nimport type * as fsr from \"{module}\";\n\nexport type * from \"{module}\";\n\ntype Props<C> = C extends (props: infer P) => unknown ? Omit<P, \"children\" | \"className\"> & {{ class?: string; children?: Snippet }} : never;\ntype Of<C> = Component<Props<C>> & (new (options: ComponentConstructorOptions<Props<C>>) => SvelteComponent<Props<C>> & {{ $on(event: string, handler: (event: any) => any): () => void }});\n\n");
  for (name, _) in crate::SVELTE_COMPONENT_FILES {
    out.push_str(&format!("export declare const {name}: Of<typeof fsr.{name}>;\n"));
  }
  out
}

/// The tsconfig the converted components are checked under, in [`DIR`]: `tsconfig.json`'s options over the converted components alone.
pub const CONFIG: &str = "generated/svelte/tsconfig.json";

/// [`CONFIG`]'s text.
pub fn config() -> String {
  "{\n  \"extends\": \"../../tsconfig.json\",\n  \"include\": [\"./**/*\", \"../assets.d.ts\"],\n  \"exclude\": []\n}\n".to_owned()
}

/// Whether a component's script is TypeScript, `<script lang="ts">`. A component in JavaScript is left unchecked, as a JavaScript module is.
fn typescript(source: &str) -> bool {
  let mut rest = source;
  while let Some(at) = rest.find("<script") {
    let tag = &rest[at..rest[at..].find('>').map_or(rest.len(), |end| at + end)];
    if ["lang=\"ts\"", "lang='ts'", "lang=\"typescript\"", "lang='typescript'"].iter().any(|lang| tag.contains(lang)) {
      return true;
    }
    rest = &rest[at + "<script".len()..];
  }
  false
}

/// The `.svelte` files under the application's source directories, relative to it, sorted.
fn sources(app: &Path) -> Vec<String> {
  fn walk(app: &Path, dir: &Path, into: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
      let path = entry.path();
      if path.is_dir() {
        walk(app, &path, into);
      } else if path.extension().is_some_and(|ext| ext == "svelte") {
        if let Ok(rel) = path.strip_prefix(app) {
          into.push(rel.to_string_lossy().replace('\\', "/"));
        }
      }
    }
  }
  let mut out = Vec::new();
  for dir in crate::types::source_dirs(app) {
    walk(app, &app.join(dir), &mut out);
  }
  out.sort();
  out
}

/// The files a build writes for the checker: each component as `<DIR>/<file>.tsx` with its map beside it and the declarations that code reads. Empty when the application has no Svelte component or its plugin answers no typed request. A component that does not parse is left to the build's own reading of it.
pub(crate) fn files(app: &Path, plugins: &mut Plugins) -> Result<Vec<(String, String)>, BuildError> {
  let files = sources(app);
  if files.is_empty() {
    return Ok(Vec::new());
  }
  let mut units = Vec::new();
  for file in &files {
    let path = app.join(file);
    let source = std::fs::read_to_string(&path).map_err(|e| BuildError::Io(path.clone(), e))?;
    if typescript(&source) {
      units.push(Unit { filename: file.clone(), path: path.to_string_lossy().into_owned(), source, options: Options::default(), files: Default::default() });
    }
  }
  if units.is_empty() {
    return Ok(Vec::new());
  }
  let files: Vec<String> = units.iter().map(|unit| unit.filename.clone()).collect();
  let (outcomes, declarations) = match plugins.typed("svelte", units) {
    Ok(Some(answered)) => answered,
    Ok(None) | Err(Refusal::Missing { .. }) => return Ok(Vec::new()),
    Err(Refusal::Failed(why)) => return Err(BuildError::Plugin(why)),
  };
  let entry = svelte_entry(app);
  let mut out = Vec::new();
  for (file, outcome) in files.iter().zip(outcomes) {
    if let Outcome::Typed(typed) = outcome {
      out.push((format!("{DIR}/{file}.tsx"), referenced(&typed.code, file, entry.as_deref())));
      out.push((format!("{DIR}/{file}.tsx.map"), typed.map));
    }
  }
  if !out.is_empty() {
    out.extend(declarations.into_iter().map(|(name, text)| (format!("{DIR}/{name}"), text)));
    let layout = crate::layout::Layout::of(app)?;
    out.push((format!("{DIR}/{COMPONENTS}.d.ts"), components(&layout.types)));
    out.push((format!("{DIR}/{ELEMENTS}"), elements()));
  }
  Ok(out)
}

/// Removes the converted components an earlier build wrote, [`CONFIG`] with them, so a component that went or stopped being TypeScript is not checked as it was. The build writes what is still converted.
pub(crate) fn clear(app: &Path) -> Result<(), BuildError> {
  let dir = app.join(DIR);
  if dir.exists() {
    std::fs::remove_dir_all(&dir).map_err(|e| BuildError::Io(dir.clone(), e))?;
  }
  Ok(())
}

/// `svelte`'s declaration entry relative to the application, when its declarations are under the types directory.
fn svelte_entry(app: &Path) -> Option<String> {
  let layout = crate::layout::Layout::of(app).ok()?;
  let (_, typed) = crate::types::present(app, &layout).ok()?.into_iter().find(|(name, _)| name == "svelte")?;
  Some(format!("{}/svelte/{}", layout.types.trim_end_matches('/'), typed.entry))
}

/// svelte2tsx's code with its `/// <reference types="svelte" />`, which a checker reads through `typeRoots`, pointed at the entry `svelte`'s declarations are under. Each relative import of anything but a component is pointed back at the component's own directory. Without an entry the reference is dropped.
fn referenced(code: &str, file: &str, entry: Option<&str>) -> String {
  let depth = format!("{DIR}/{file}").matches('/').count();
  let up = "../".repeat(depth);
  let home = match file.rsplit_once('/') {
    Some((dir, _)) => format!("{up}{dir}/"),
    None => up.clone(),
  };
  let module = snapfire_fsr_lower::COMPONENTS_MODULE;
  let components = format!("{up}{DIR}/{COMPONENTS}");
  let mut out = String::with_capacity(code.len());
  for line in code.split_inclusive('\n') {
    let bare = line.trim().replace(' ', "");
    if bare == "///<referencetypes=\"svelte\"/>" {
      if let Some(entry) = entry {
        out.push_str(&format!("/// <reference path=\"{up}{entry}\" />\n"));
      } else {
        out.push('\n');
      }
    } else {
      out.push_str(&homed(line, &home).replace(&format!("\"{module}\""), &format!("\"{components}\"")).replace(&format!("'{module}'"), &format!("'{components}'")));
    }
  }
  out
}

/// `line` with each quoted relative specifier that follows `from`, `import` or `import(` and does not name a `.svelte` file resolved from `home`.
fn homed(line: &str, home: &str) -> String {
  let mut out = String::with_capacity(line.len());
  let mut rest = line;
  while let Some(at) = rest.find(['"', '\'']) {
    let quote = rest.as_bytes()[at] as char;
    let before = rest[..at].trim_end();
    let Some(end) = rest[at + 1..].find(quote) else { break };
    let specifier = &rest[at + 1..at + 1 + end];
    let imported = before.ends_with("from") || before.ends_with("import") || before.ends_with("import(");
    let relative = specifier.starts_with("./") || specifier.starts_with("../");
    out.push_str(&rest[..=at]);
    match imported && relative && !specifier.ends_with(".svelte") {
      true => out.push_str(&format!("{home}{}", specifier.trim_start_matches("./"))),
      false => out.push_str(specifier),
    }
    out.push(quote);
    rest = &rest[at + end + 2..];
  }
  out.push_str(rest);
  out
}

/// The markers svelte2tsx writes around code of its own whose diagnostics svelte-check never shows.
const IGNORE_START: &str = "/*Ωignore_startΩ*/";
const IGNORE_END: &str = "/*Ωignore_endΩ*/";

/// A converted component's mapping by generated line and the stretches between its ignore markers, as one-based line and column pairs.
struct Converted {
  lines: Vec<Vec<Segment>>,
  ignored: Vec<((u32, u32), (u32, u32))>,
}

impl Converted {
  fn read(app: &Path, file: &str) -> Option<Self> {
    let map: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(app.join(format!("{file}.map"))).ok()?).ok()?;
    let code = std::fs::read_to_string(app.join(file)).ok()?;
    let at = |offset: usize| {
      let before = &code[..offset];
      let line = before.matches('\n').count() as u32 + 1;
      let column = before.rsplit('\n').next().map_or(0, |last| last.encode_utf16().count()) as u32 + 1;
      (line, column)
    };
    let mut ignored = Vec::new();
    let mut from = 0;
    while let Some(start) = code[from..].find(IGNORE_START).map(|i| from + i) {
      let end = code[start..].find(IGNORE_END).map_or(code.len(), |i| start + i + IGNORE_END.len());
      ignored.push((at(start), at(end)));
      from = end;
    }
    Some(Self { lines: decode(map["mappings"].as_str()?), ignored })
  }

  fn is_ignored(&self, line: u32, column: u32) -> bool {
    self.ignored.iter().any(|(start, end)| (line, column) >= *start && (line, column) < *end)
  }
}

/// Each diagnostic in a converted component named where the component wrote it, from the map beside the code. One in a stretch svelte2tsx marks as its own stands in code svelte2tsx wrote around it and is dropped, as svelte-check drops it. So is one the map puts nowhere in the component.
pub fn remap(app: &Path, diagnostics: &mut Vec<crate::typecheck::Diagnostic>) {
  let prefix = format!("{DIR}/");
  let mut read: std::collections::BTreeMap<String, Option<Converted>> = Default::default();
  diagnostics.retain_mut(|diagnostic| {
    let Some(file) = diagnostic.file.clone() else { return true };
    let Some(component) = file.strip_prefix(&prefix).and_then(|rest| rest.strip_suffix(".tsx")) else { return true };
    let Some(converted) = read.entry(file.clone()).or_insert_with(|| Converted::read(app, &file)) else { return false };
    if converted.is_ignored(diagnostic.line, diagnostic.column) {
      return false;
    }
    match original(&converted.lines, diagnostic.line, diagnostic.column) {
      Some((line, column)) => {
        diagnostic.file = Some(component.to_owned());
        diagnostic.line = line;
        diagnostic.column = column;
        true
      }
      None => false,
    }
  });
}

/// One mapping segment: the generated column and, when it maps, the source line and column, all zero-based.
#[derive(Debug, Clone, Copy)]
struct Segment {
  column: u32,
  source: Option<(u32, u32)>,
}

/// The `mappings` of a version 3 source map, by generated line.
fn decode(mappings: &str) -> Vec<Vec<Segment>> {
  let mut lines = Vec::new();
  let (mut source_line, mut source_column) = (0i64, 0i64);
  for text in mappings.split(';') {
    let mut column = 0i64;
    let mut segments = Vec::new();
    for piece in text.split(',').filter(|piece| !piece.is_empty()) {
      let fields = vlq(piece);
      let Some(first) = fields.first() else { continue };
      column += first;
      let source = match fields.as_slice() {
        [_, _, line, col, ..] => {
          source_line += line;
          source_column += col;
          Some((source_line.max(0) as u32, source_column.max(0) as u32))
        }
        _ => None,
      };
      segments.push(Segment { column: column.max(0) as u32, source });
    }
    lines.push(segments);
  }
  lines
}

/// The base64 VLQ numbers of one segment.
fn vlq(piece: &str) -> Vec<i64> {
  const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  let mut out = Vec::new();
  let (mut value, mut shift) = (0i64, 0u32);
  for byte in piece.bytes() {
    let Some(digit) = ALPHABET.iter().position(|b| *b == byte) else { return out };
    let digit = digit as i64;
    value += (digit & 31) << shift;
    if digit & 32 == 0 {
      out.push(if value & 1 == 1 { -(value >> 1) } else { value >> 1 });
      value = 0;
      shift = 0;
    } else {
      shift += 5;
    }
  }
  out
}

/// The one-based source line and column the one-based generated position comes from: the last mapped segment on its line at or before its column, moved on by the distance past it.
fn original(lines: &[Vec<Segment>], line: u32, column: u32) -> Option<(u32, u32)> {
  let segments = lines.get(line.checked_sub(1)? as usize)?;
  let at = column.saturating_sub(1);
  let found = segments.iter().filter(|segment| segment.column <= at && segment.source.is_some()).last()?;
  let (source_line, source_column) = found.source?;
  Some((source_line + 1, source_column + (at - found.column) + 1))
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_segment_reads_as_its_vlq_numbers() {
    assert_eq!(vlq("AAAA"), vec![0, 0, 0, 0]);
    assert_eq!(vlq("AACA"), vec![0, 0, 1, 0]);
    assert_eq!(vlq("gBAAD"), vec![16, 0, 0, -1]);
  }

  #[test]
  fn a_generated_position_is_named_by_the_last_segment_before_it() {
    let lines = decode("AAAA;AACA,IAAI");
    assert_eq!(original(&lines, 2, 1), Some((2, 1)));
    assert_eq!(original(&lines, 2, 7), Some((2, 7)), "two past the segment at column 4, which maps to column 4");
    assert_eq!(original(&lines, 3, 1), None, "a line the map does not reach");
  }
}
