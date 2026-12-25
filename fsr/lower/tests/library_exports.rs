//! Every export the build gives a meaning under one of FSR's own modules is an export of that module's source in `client/src`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use oxc_allocator::Allocator;
use oxc_ast::ast::{BindingPattern, Declaration, ModuleExportName, Statement};
use oxc_parser::Parser;
use oxc_span::SourceType;
use snapfire_fsr_lower::meaning::{library_exports, REFUSED_EXPORTS};

fn client_src() -> PathBuf {
  Path::new(env!("CARGO_MANIFEST_DIR")).join("../client/src")
}

fn name_of(name: &ModuleExportName) -> String {
  match name {
    ModuleExportName::IdentifierName(id) => id.name.to_string(),
    ModuleExportName::IdentifierReference(id) => id.name.to_string(),
    ModuleExportName::StringLiteral(s) => lossy(s.value),
  }
}

fn lossy(value: oxc_str::JSStr<'_>) -> String {
  value.as_str().expect("a specifier of the client's source is well-formed text").to_owned()
}

/// Every name `file` exports, following `export * from` into the files beside it.
fn exports(file: &Path, into: &mut BTreeSet<String>) {
  let source = std::fs::read_to_string(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
  let allocator = Allocator::default();
  let parsed = Parser::new(&allocator, &source, SourceType::ts()).parse();
  assert!(parsed.diagnostics.is_empty(), "{}: {:?}", file.display(), parsed.diagnostics);
  for statement in &parsed.program.body {
    match statement {
      Statement::ExportNamedDeclaration(export) => into.extend(export.specifiers.iter().map(|specifier| name_of(&specifier.exported))),
      Statement::ExportFromDeclaration(export) => into.extend(export.specifiers.iter().map(|specifier| name_of(&specifier.exported))),
      Statement::ExportDeclaration(export) => match &export.declaration {
        Declaration::FunctionDeclaration(function) => into.extend(function.id.iter().map(|id| id.name.to_string())),
        Declaration::ClassDeclaration(class) => into.extend(class.id.iter().map(|id| id.name.to_string())),
        Declaration::VariableDeclaration(variables) => {
          for declared in &variables.declarations {
            if let BindingPattern::BindingIdentifier(id) = &declared.id {
              into.insert(id.name.to_string());
            }
          }
        }
        Declaration::TSInterfaceDeclaration(interface) => {
          into.insert(interface.id.name.to_string());
        }
        Declaration::TSTypeAliasDeclaration(alias) => {
          into.insert(alias.id.name.to_string());
        }
        Declaration::TSEnumDeclaration(declared) => {
          into.insert(declared.id.name.to_string());
        }
        _ => {}
      },
      Statement::ExportAllDeclaration(all) => match &all.exported {
        Some(name) => {
          into.insert(name_of(name));
        }
        None => {
          let source = lossy(all.source.value);
          let beside = source.trim_start_matches("./").trim_end_matches(".js").to_owned();
          exports(&file.with_file_name(format!("{beside}.ts")), into);
        }
      },
      _ => {}
    }
  }
}

/// The source of one of FSR's modules that `client/src` holds, by its specifier.
fn source_of(module: &str) -> Option<PathBuf> {
  let rest = match module {
    "@snapfire/fsr/client" => "index".to_owned(),
    "@snapfire/fsr/template" => "template".to_owned(),
    "@snapfire/fsr/terminal" => "terminal/index".to_owned(),
    _ => {
      let rest = module.strip_prefix("@snapfire/fsr/")?;
      rest.strip_prefix("client/").unwrap_or(rest).to_owned()
    }
  };
  let file = client_src().join(format!("{rest}.ts"));
  file.is_file().then_some(file)
}

/// DEFECTS 1.395 and 1.402.
#[test]
fn every_export_the_build_reads_from_an_fsr_module_is_one_the_module_has() {
  let mut unread = BTreeSet::new();
  let mut wrong = Vec::new();
  let modules: BTreeSet<&str> = library_exports().map(|(module, _)| module).filter(|module| module.starts_with("@snapfire/fsr")).collect();
  for module in modules {
    let Some(file) = source_of(module) else {
      unread.insert(module);
      continue;
    };
    let mut has = BTreeSet::new();
    exports(&file, &mut has);
    if module == snapfire_fsr_lower::meaning::TERMINAL_ROOT {
      has.extend(snapfire_fsr_ir::STANDARD.iter().filter(|member| member.module == "terminal").map(|member| member.name.to_owned()));
    }
    for (_, export) in library_exports().filter(|(of, _)| *of == module) {
      if !has.contains(export) && !REFUSED_EXPORTS.contains(&export) {
        wrong.push(format!("`{export}` from `{module}`"));
      }
    }
  }
  assert!(wrong.is_empty(), "the build gives a meaning to what the module does not export: {}", wrong.join(", "));
  assert_eq!(unread.into_iter().collect::<Vec<_>>(), ["@snapfire/fsr", "@snapfire/fsr/components", "@snapfire/fsr/host", "@snapfire/fsr/terminal/core", "@snapfire/fsr/terminal/ink"], "the modules whose source is not a file of client/src");
}

/// DEFECTS 1.395.
#[test]
fn a_placement_is_read_from_exactly_the_modules_that_export_it() {
  let modules = ["@snapfire/fsr/template", "@snapfire/fsr/client/react", "@snapfire/fsr/client/vue", "@snapfire/fsr/client/jsx-runtime"];
  let names = ["Island", "island", "Link", "Slot", "Picture", "Mount", "Embed", "Place"];
  for module in modules {
    let mut has = BTreeSet::new();
    exports(&source_of(module).unwrap(), &mut has);
    for name in names {
      let read = library_exports().any(|row| row == (module, name));
      assert_eq!(read, has.contains(name), "`{name}` from `{module}`: the build reads it: {read}");
    }
  }
}

