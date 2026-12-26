mod assets;
mod build;
mod compiler;
mod config;
mod css_modules;
mod declarations;
mod driven;
mod graph;
mod importmap;
mod plugin;
mod sources;
mod tailwind;
mod transforms;
mod typecheck;
mod watch;

use anyhow::{Context, Result, bail};
use clap::Parser;
use compiler::Minify;
use std::path::{Path, PathBuf};

#[derive(Parser, Debug)]
#[command(author, version, about = "A bespoke build tool for typescript web libraries", long_about = None)]
struct Args {
  /// Root directory to operate in
  #[arg(long, default_value = ".")]
  root: PathBuf,

  /// Rebuild whenever a source changes
  #[arg(short, long)]
  watch: bool,

  /// Rebuild the paths named on stdin rather than watching: one path per line, an empty line ends
  /// a batch, an empty batch rebuilds everything, and a line naming the batch is printed when it
  /// has been compiled
  #[arg(long, conflicts_with = "watch")]
  driven: bool,

  /// Path to tsconfig.json (relative to root)
  #[arg(short, long, default_value = "tsconfig.json")]
  config: PathBuf,

  /// Output directory (relative to root)
  #[arg(short = 'd', long)]
  out_dir: Option<PathBuf>,

  /// Strip all `console.log` statements
  #[arg(long)]
  strip_log: bool,

  /// Strip all `console.debug` statements
  #[arg(long)]
  strip_debug: bool,

  /// Copy every selected file the compiler does not compile
  #[arg(long)]
  copy_assets: bool,

  /// Emit a .map alongside each output
  #[arg(long)]
  source_map: bool,

  /// Embed the source map in each output as a data URI
  #[arg(long)]
  inline_source_map: bool,

  /// Emit a .d.ts beside each TypeScript output
  #[arg(long)]
  declaration: bool,

  /// Additionally emit a minified `.min` graph
  #[arg(long, value_enum, num_args = 0..=1, default_missing_value = "compact")]
  minify: Option<Minify>,

  /// URL prefix the output will be served under, used for the preload manifest
  #[arg(long)]
  public_path: Option<String>,

  /// A name for this build among those whose pages share a document, which the class names of its CSS modules are worked out under
  #[arg(long, value_name = "NAME")]
  css_module_scope: Option<String>,

  /// The module whose `localeTag()` export is the page's locale: an `Intl` formatter, `toLocaleString`, `toLocaleDateString`, `toLocaleTimeString` or `localeCompare` written without a locale takes it
  #[arg(long, value_name = "SPECIFIER")]
  locale_from: Option<String>,

  /// The module every `Intl` call and every `toLocaleString`, `toLocaleDateString`, `toLocaleTimeString` and `localeCompare` call goes through, so a hydrating island answers the calls the server made with the server's results
  #[arg(long, value_name = "SPECIFIER")]
  intl_replay: Option<String>,

  /// Directory whose files stand in for the root's at the same relative path
  #[arg(long)]
  overlay: Option<PathBuf>,

  /// Import map to check every external against
  #[arg(long)]
  import_map: Option<PathBuf>,

  /// The asset map a driving process wrote: every image and font a module or a stylesheet
  /// names is rewritten from its row and none is emitted here.
  #[arg(long)]
  asset_map: Option<PathBuf>,

  /// The classes a stylesheet that uses Tailwind generates utilities for, relative to root: one
  /// class per line, optionally a tab and the modules using it
  #[arg(long)]
  tailwind_classes: Option<PathBuf>,

  /// Classes stylesheets outside this build define, relative to root, one per line: a site's
  /// shell's, which the page loads beside the site's own. A class it lists is not reported as unknown
  #[arg(long)]
  defined_classes: Option<PathBuf>,

  /// The vendor tree a stylesheet using Tailwind reads the imported packages' classes from,
  /// relative to root: a package's `tailwind.classes` when it ships one, else its modules
  #[arg(long, requires = "tailwind_vendor_base")]
  tailwind_vendor: Option<PathBuf>,

  /// The URL prefix the import map names the vendor tree under
  #[arg(long, requires = "tailwind_vendor")]
  tailwind_vendor_base: Option<String>,

  /// A framework plugin's compiler as `<ext>=<path>`: the application's own, which the plugin
  /// boots in place of the one it carries, so the output matches the runtime the application vendors
  #[arg(long, value_parser = plugin_compiler)]
  plugin_compiler: Vec<(String, PathBuf)>,

  /// Writes the classes the sources name to `tailwind.classes` in the output directory, the
  /// class list a package carries to the applications that vendor it
  #[arg(long)]
  emit_tailwind_classes: bool,

  /// Typecheck the same tsconfig with `snapfiretc`, which compiles nothing
  #[arg(long)]
  typecheck: bool,

  /// A `tsc` for the typechecker to use as given; its version must be the requested one
  #[arg(long)]
  tsc: Option<PathBuf>,

  /// The TypeScript version to typecheck with
  #[arg(long)]
  tsc_version: Option<String>,

  /// The typechecker; beside this binary or on PATH when absent
  #[arg(long)]
  snapfiretc: Option<PathBuf>,
}

fn main() -> Result<()> {
  let args = Args::parse();

  if args.root != Path::new(".") {
    std::env::set_current_dir(&args.root).context(format!("Failed to set working directory to {:?}", args.root))?;
  }

  if args.minify == Some(Minify::Full) && !compiler::FULL_MINIFIER {
    bail!("'--minify=full' needs a binary built with the 'minify' feature: cargo install snapfire_compiler --features minify");
  }

  let options = build::Options {
    root: std::env::current_dir().context("Failed to resolve the working directory")?,
    config_path: args.config,
    out_dir_flag: args.out_dir,
    strip_log: args.strip_log,
    strip_debug: args.strip_debug,
    copy_assets: args.copy_assets,
    source_map: args.source_map,
    inline_source_map: args.inline_source_map,
    minify: args.minify,
    declaration: args.declaration,
    public_path: args.public_path.map(|p| if p.ends_with('/') { p } else { format!("{p}/") }),
    css_module_scope: args.css_module_scope,
    locale_from: args.locale_from,
    intl_replay: args.intl_replay,
    import_map: args.import_map,
    overlay: args.overlay,
    asset_map: args.asset_map,
    tailwind_classes: args.tailwind_classes,
    defined_classes: args.defined_classes,
    tailwind_vendor: args.tailwind_vendor.zip(args.tailwind_vendor_base),
    plugin_compilers: args.plugin_compiler.into_iter().collect(),
    emit_tailwind_classes: args.emit_tailwind_classes,
    driven: args.driven,
  };

  if args.driven {
    println!("{}", snapfire_compiler_wire::driven::hello());
    std::io::Write::flush(&mut std::io::stdout())?;
  }

  let outcome = build::full(&options, true)?;
  if !args.driven {
    outcome.report_misses(&options);
    outcome.report_unknown_classes();
  }

  if args.typecheck && !outcome.failed() {
    let checking = typecheck::Options { tsc: args.tsc, version: args.tsc_version, checker: args.snapfiretc };
    typecheck::run(&options.root, &options.config_path, &checking)?;
  }

  if args.watch {
    return watch::run(&options, outcome);
  }

  if args.driven {
    return driven::run(&options, outcome);
  }

  if outcome.emitted == 0 && !outcome.failed() {
    bail!(
      "No inputs were found in {:?}. Specified 'include' paths were {:?}.",
      options.config_path,
      outcome.include_patterns
    );
  }

  if outcome.failed() {
    bail!("Build failed. See the errors above.");
  }

  Ok(())
}

fn plugin_compiler(raw: &str) -> Result<(String, PathBuf), String> {
  let (ext, path) = raw.split_once('=').ok_or_else(|| format!("`{raw}` is not `<ext>=<path>`"))?;
  match snapfire_compiler_wire::claimed(ext) {
    Some(ext) => Ok((ext.to_owned(), PathBuf::from(path))),
    None => Err(format!("`{ext}` is not an extension a plugin compiles")),
  }
}
