//! Extensions: the named synchronous functions an `Expr::Ext` calls, the
//! standard library and whatever a host registers beside it. Each carries a
//! reach: `render` runs on both sides of a render and must agree byte for
//! byte with its browser half; `body` runs on the server only; `terminal` runs
//! in a terminal page only.

use std::collections::BTreeMap;
use std::sync::Arc;

use snapfire_fsr_core::Value;
pub use snapfire_fsr_core::ext::{number, option, text, text_opt, Ambient, Field, Reach, Signature, Ty};

use crate::interp::Fail;

pub type ExtFn = dyn Fn(&Ambient, &[Value]) -> Result<Value, Fail> + Send + Sync;

#[derive(Clone)]
#[non_exhaustive]
pub struct Extension {
  pub reach: Reach,
  f: Arc<ExtFn>,
}

impl Extension {
  pub fn call(&self, ambient: &Ambient, args: &[Value]) -> Result<Value, Fail> {
    (self.f)(ambient, args)
  }
}

/// A standard member: its module, its name, its reach and, for one with no TypeScript in the client to declare it, its signatures, which a terminal app's declarations are written from.
#[derive(Debug, Clone, Copy)]
pub struct Member {
  pub module: &'static str,
  pub name: &'static str,
  pub reach: Reach,
  pub signatures: &'static [Signature],
  /// The platform code the lowerer writes this member for, such as `new Intl.RelativeTimeFormat(locale, options).format(value, unit)`. A member with one is under no side's modules: code writes the platform form.
  pub platform: Option<&'static str>,
}

const fn member(module: &'static str, name: &'static str, reach: Reach) -> Member {
  Member { module, name, reach, signatures: &[], platform: None }
}

const fn written_for(platform: &'static str, module: &'static str, name: &'static str, reach: Reach) -> Member {
  Member { module, name, reach, signatures: &[], platform: Some(platform) }
}

/// The style `styleAnsi` wraps text in: the keys `Text` takes.
const ANSI_STYLE: &[Field] = &[
  Field::optional("color", Ty::String),
  Field::optional("backgroundColor", Ty::String),
  Field::optional("bold", Ty::Boolean),
  Field::optional("dimColor", Ty::Boolean),
  Field::optional("italic", Ty::Boolean),
  Field::optional("underline", Ty::Boolean),
  Field::optional("strikethrough", Ty::Boolean),
  Field::optional("inverse", Ty::Boolean),
];

/// The standard library: the table the lowerer checks a call against and the registry fills.
pub const STANDARD: &[Member] = &[
  written_for("new Intl.NumberFormat(locale, options).format(n)", "intl", "number", Reach::Render),
  written_for("new Intl.NumberFormat(locale, { style: \"currency\", currency }).format(n)", "intl", "currency", Reach::Render),
  written_for("new Intl.DateTimeFormat(locale, options).format(when)", "intl", "date", Reach::Render),
  written_for("new Intl.PluralRules(locale, options).select(n)", "intl", "plural", Reach::Render),
  written_for("new Intl.ListFormat(locale, options).format(items)", "intl", "list", Reach::Render),
  written_for("new Intl.Collator(locale, options).compare(a, b)", "intl", "compare", Reach::Render),
  written_for("new Intl.RelativeTimeFormat(locale, options).format(value, unit)", "intl", "relative", Reach::Render),
  member("intl", "localeTag", Reach::Render),
  member("text", "slug", Reach::Render),
  member("text", "truncate", Reach::Render),
  member("text", "frontMatter", Reach::Body),
  member("text", "withFrontMatter", Reach::Body),
  member("time", "format", Reach::Render),
  member("time", "add", Reach::Render),
  member("time", "diff", Reach::Render),
  member("time", "parse", Reach::Render),
  written_for("Date.now()", "time", "now", Reach::Body),
  written_for("performance.now()", "time", "monotonic", Reach::Body),
  member("crypto", "hash", Reach::Render),
  member("crypto", "verify", Reach::Render),
  member("crypto", "random", Reach::Body),
  written_for("crypto.randomUUID()", "crypto", "uuid", Reach::Body),
  member("crypto", "digest", Reach::Render),
  written_for("btoa(text)", "encoding", "btoa", Reach::Render),
  written_for("atob(text)", "encoding", "atob", Reach::Render),
  written_for("new TextEncoder().encode(text)", "encoding", "encode", Reach::Render),
  written_for("new TextDecoder().decode(bytes)", "encoding", "decode", Reach::Render),
  member("id", "new", Reach::Body),
  member("i18n", "t", Reach::Render),
  member("i18n", "rich", Reach::Render),
  written_for("new Date(ms).toLocaleTimeString(locale)", "intl", "localTime", Reach::Body),
  written_for("new Date(ms).toLocaleDateString(locale) and toLocaleString(locale) with no options", "intl", "localDate", Reach::Body),
  written_for("new Date(ms).toLocaleString(locale, { timeZone }) and its date and time forms", "intl", "numeric", Reach::Render),
  written_for("formatter.formatToParts(date) of an Intl.DateTimeFormat given only a timeZone", "intl", "numericParts", Reach::Render),
  written_for("formatter.formatToParts(items) of an Intl.ListFormat", "intl", "listParts", Reach::Render),
  written_for("formatter.formatToParts(value, unit) of an Intl.RelativeTimeFormat", "intl", "relativeParts", Reach::Render),
  written_for("new Date(ms).toTimeString()", "intl", "timeString", Reach::Body),
  written_for("new Date(ms).toString(), String(date) and a date in a template", "intl", "dateTimeString", Reach::Body),
  written_for("text.toLocaleUpperCase(locale), in a component the page's locale when none is given", "intl", "upper", Reach::Render),
  written_for("text.toLocaleLowerCase(locale), in a component the page's locale when none is given", "intl", "lower", Reach::Render),
  written_for("text.toLocaleUpperCase() and text.toLocaleLowerCase() with no locale in a body, under the system's", "intl", "systemLocale", Reach::Body),
  member("time", "localOffset", Reach::Body),
  written_for("a `timeZone` named in `Intl.DateTimeFormat` options", "time", "offsetIn", Reach::Render),
  written_for("Intl.DateTimeFormat().resolvedOptions().timeZone", "time", "zone", Reach::Body),
  written_for("formatter.formatToParts(date) of an Intl.DateTimeFormat", "intl", "dateParts", Reach::Render),
  written_for("formatter.formatToParts(n) of an Intl.NumberFormat", "intl", "numberParts", Reach::Render),
  written_for("new Intl.Locale(tag), its maximize, minimize, getCalendars, getHourCycles, getNumberingSystems, getTextInfo, getTimeZones and getWeekInfo and Intl.getCanonicalLocales", "intl", "locale", Reach::Render),
  written_for("Intl.supportedValuesOf(key)", "intl", "supported", Reach::Render),
  written_for("new Intl.DurationFormat(locale, options).format(duration)", "intl", "duration", Reach::Render),
  written_for("new Intl.DisplayNames(locale, options).of(code)", "intl", "displayNames", Reach::Render),
  written_for("bytes.toBase64(options) of a Uint8Array", "encoding", "toBase64", Reach::Render),
  written_for("bytes.toHex() of a Uint8Array", "encoding", "toHex", Reach::Render),
  written_for("Uint8Array.fromBase64(text, options)", "encoding", "fromBase64", Reach::Render),
  written_for("Uint8Array.fromHex(text)", "encoding", "fromHex", Reach::Render),
  written_for("formatter.resolvedOptions() of each Intl formatter", "intl", "resolvedOptions", Reach::Render),
  written_for("Intl.<formatter>.supportedLocalesOf(locales)", "intl", "supportedLocales", Reach::Render),
  written_for("new Temporal.<type>(...args)", "temporal", "new", Reach::Render),
  written_for("Temporal.<type>.from(...) and Temporal.<type>.compare(a, b)", "temporal", "static", Reach::Render),
  written_for("value.<field> of a Temporal value", "temporal", "get", Reach::Render),
  written_for("value.<method>(...) of a Temporal value", "temporal", "call", Reach::Render),
  written_for("Temporal.Now.<method>(...)", "temporal", "now", Reach::Body),
  Member { module: "terminal", name: "ms", reach: Reach::Terminal, signatures: &[
    Signature { doc: "Milliseconds for a duration such as `\"2 days\"` or `\"1h\"`; `undefined` for one it cannot read.", generics: &[], params: &[Field::required("value", Ty::String)], returns: Ty::Union(&[Ty::Number, Ty::Undefined]) },
    Signature { doc: "A duration in milliseconds written short as `\"2d\"` or long as `\"2 days\"`.", generics: &[], params: &[Field::required("value", Ty::Number), Field::optional("options", Ty::Object(&[Field::optional("long", Ty::Boolean)]))], returns: Ty::String },
  ], platform: None },
  Member { module: "terminal", name: "stripAnsi", reach: Reach::Terminal, signatures: &[Signature { doc: "`text` with its ANSI escape codes removed.", generics: &[], params: &[Field::required("text", Ty::String)], returns: Ty::String }], platform: None },
  Member { module: "terminal", name: "stringWidth", reach: Reach::Terminal, signatures: &[Signature { doc: "The columns `text` takes in a terminal, its escape codes left out and wide characters counted twice.", generics: &[], params: &[Field::required("text", Ty::String)], returns: Ty::Number }], platform: None },
  Member { module: "terminal", name: "wrapAnsi", reach: Reach::Terminal, signatures: &[Signature {
    doc: "`text` wrapped to `columns`, its escape codes kept where they stand.",
    generics: &[],
    params: &[Field::required("text", Ty::String), Field::required("columns", Ty::Number), Field::optional("options", Ty::Object(&[Field::optional("hard", Ty::Boolean), Field::optional("wordWrap", Ty::Boolean), Field::optional("trim", Ty::Boolean)]))],
    returns: Ty::String,
  }], platform: None },
  Member { module: "terminal", name: "terminalLink", reach: Reach::Terminal, signatures: &[Signature {
    doc: "`text` as a link to `url` where the terminal draws one. FSR's terminal draws none yet, so this is `text` with the address after it in brackets; `fallback: false` leaves `text` alone.",
    generics: &[],
    params: &[Field::required("text", Ty::String), Field::required("url", Ty::String), Field::optional("options", Ty::Object(&[Field::optional("fallback", Ty::Boolean)]))],
    returns: Ty::String,
  }], platform: None },
  Member { module: "terminal", name: "styleAnsi", reach: Reach::Terminal, signatures: &[Signature {
    doc: "`text` between the escape codes that turn `style` on and off. `style` takes the keys `Text` takes. Styled text inside `text` turns `style` back on where it ends.",
    generics: &[],
    params: &[Field::required("text", Ty::String), Field::optional("style", Ty::Object(ANSI_STYLE))],
    returns: Ty::String,
  }], platform: None },
  Member { module: "terminal", name: "ansiStyle", reach: Reach::Terminal, signatures: &[Signature {
    doc: "`base` with the style `name` stands for set on it, `undefined` for a name that is no style. A name is a color such as `red` or `redBright`, a background such as `bgRed` or a flag: `bold`, `dim`, `italic`, `underline`, `inverse` and `strikethrough`.",
    generics: &[],
    params: &[Field::required("name", Ty::String), Field::optional("base", Ty::Object(ANSI_STYLE))],
    returns: Ty::Union(&[Ty::Object(ANSI_STYLE), Ty::Undefined]),
  }], platform: None },
  Member { module: "terminal", name: "gradient", reach: Reach::Terminal, signatures: &[Signature {
    doc: "`text` with each character in a colour of the gradient between `colors`, as escape codes. Each line starts from the first colour and the colours are spread over the longest line. A colour is `#rgb`, `#rrggbb` or `rgb(r, g, b)`. `interpolation` is `rgb` or `hsv` and `hsvSpin` turns the hue the `short` way or the `long` way.",
    generics: &[],
    params: &[Field::required("text", Ty::String), Field::required("colors", Ty::Array(&Ty::String)), Field::optional("options", Ty::Object(&[Field::optional("interpolation", Ty::String), Field::optional("hsvSpin", Ty::String)]))],
    returns: Ty::String,
  }], platform: None },
  Member { module: "terminal", name: "bigText", reach: Reach::Terminal, signatures: &[Signature {
    doc: "`text` drawn in `font`, a font file of cfonts' format, as rows joined by newlines with the font's colours as escape codes. A character the font lacks is left out and `|` starts a row.",
    generics: &[],
    params: &[
      Field::required("font", Ty::Unknown),
      Field::required("text", Ty::String),
      Field::optional("options", Ty::Object(&[
        Field::optional("align", Ty::String),
        Field::optional("colors", Ty::Unknown),
        Field::optional("background", Ty::String),
        Field::optional("letterSpacing", Ty::Number),
        Field::optional("lineHeight", Ty::Number),
        Field::optional("space", Ty::Boolean),
        Field::optional("maxLength", Ty::Number),
        Field::optional("width", Ty::Number),
      ])),
    ],
    returns: Ty::String,
  }], platform: None },
  member("path", "join", Reach::Render),
  member("path", "resolve", Reach::Body),
  member("path", "normalize", Reach::Render),
  member("path", "dirname", Reach::Render),
  member("path", "basename", Reach::Render),
  member("path", "extname", Reach::Render),
  member("path", "relative", Reach::Body),
  member("path", "isAbsolute", Reach::Render),
  member("deep", "equal", Reach::Render),
  member("system", "env", Reach::Process),
  member("system", "home", Reach::Process),
  member("system", "platform", Reach::Process),
  member("system", "tempDir", Reach::Process),
  member("system", "lineEnd", Reach::Process),
  member("system", "cwd", Reach::Process),
  member("system", "argv", Reach::Process),
  member("system", "memory", Reach::Process),
  member("system", "which", Reach::Process),
  member("log", "trace", Reach::Render),
  member("log", "debug", Reach::Render),
  member("log", "info", Reach::Render),
  member("log", "warn", Reach::Render),
  member("log", "error", Reach::Render),
  member("log", "fatal", Reach::Render),
  member("file", "read", Reach::Body),
  member("file", "write", Reach::Body),
  member("file", "exists", Reach::Body),
  member("file", "list", Reach::Body),
  member("file", "makeDir", Reach::Body),
  member("file", "stat", Reach::Body),
  member("file", "readBytes", Reach::Body),
  member("file", "remove", Reach::Body),
  member("file", "chmod", Reach::Body),
  member("file", "digest", Reach::Body),
  member("file", "copy", Reach::Body),
  member("file", "move", Reach::Body),
  member("file", "realPath", Reach::Body),
  member("file", "makeTempDir", Reach::Body),
  member("content", "collection", Reach::Body),
  member("content", "installable", Reach::Body),
  member("clipboard", "write", Reach::Process),
  member("clipboard", "read", Reach::Process),
  written_for("taint(value, why)", "server", "taint", Reach::Body),
  written_for("env(name, options?)", "server", "env", Reach::Body),
  written_for("(await response.json()) as T", "server", "checked", Reach::Body),
];

/// The members past `Render` reach whose answer depends on nothing a request holds, so a body calling one can still be warmed and prerendered. `env` reads the deployment's environment, which is one value for every request the way `[public]` is. `taint` writes the request's list of marked values, which a cached load carries with its data.
const READS_NOTHING: [(&str, &str); 3] = [("server", "taint"), ("server", "env"), ("server", "checked")];

/// Whether a call to a standard member reads the request or the machine it runs on, which keeps the body calling it from being warmed, prerendered or shared.
pub fn reads_request(module: &str, name: &str) -> bool {
  standard_reach(module, name).is_some_and(|reach| reach != Reach::Render) && !READS_NOTHING.contains(&(module, name))
}

/// The reach of a standard member or `None` when no such member exists.
pub fn standard_reach(module: &str, name: &str) -> Option<Reach> {
  STANDARD.iter().find(|member| member.module == module && member.name == name).map(|member| member.reach)
}

/// The extensions an interpreter answers, by `module.name`.
#[derive(Clone, Default)]
pub struct Extensions {
  map: BTreeMap<String, Extension>,
}

impl Extensions {
  /// No extensions at all, not even the standard library.
  pub fn empty() -> Self {
    Self::default()
  }

  /// The standard library.
  pub fn standard() -> Self {
    let mut extensions = Self::empty();
    crate::std::register(&mut extensions);
    extensions
  }

  /// Registers `f` under `name`, `module.member`, replacing what the name held.
  pub fn register<F>(&mut self, name: impl Into<String>, reach: Reach, f: F)
  where
    F: Fn(&Ambient, &[Value]) -> Result<Value, Fail> + Send + Sync + 'static,
  {
    self.map.insert(name.into(), Extension { reach, f: Arc::new(f) });
  }

  pub fn get(&self, name: &str) -> Option<&Extension> {
    self.map.get(name)
  }

  pub fn contains(&self, name: &str) -> bool {
    self.map.contains_key(name)
  }

  /// Every registered name, sorted.
  pub fn names(&self) -> Vec<String> {
    self.map.keys().cloned().collect()
  }

  pub fn call(&self, name: &str, ambient: &Ambient, args: &[Value]) -> Result<Value, Fail> {
    let extension = self.map.get(name).ok_or_else(|| Fail::internal(format!("extension `{name}` is not registered")))?;
    extension.call(ambient, args)
  }
}

impl std::fmt::Debug for Extensions {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_list().entries(self.map.iter().map(|(name, e)| format!("{name} ({})", e.reach.as_str()))).finish()
  }
}
