//! A translated message as its parts and the reader of ICU MessageFormat 1 that makes one.
//!
//! The parts are what a formatter needs and nothing of how the message was written: text, an argument, a formatted argument, a choice by plural or by value and markup. A catalog is read into them once, so neither the host nor the browser parses a message while it serves a request.

use std::fmt;

/// One message: what it writes, in order.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Message(pub Vec<Part>);

// A plural's offset and exact keys are finite: `parse` and `from_wire` refuse any other number.
impl Eq for Message {}

/// One piece of a message.
#[derive(Debug, Clone, PartialEq)]
pub enum Part {
  /// Text written as it is.
  Text(String),
  /// `{name}`: the argument as text.
  Arg(String),
  /// `{name, number}`, `{name, date}` or `{name, time}` with what the style written after it asks for.
  Formatted { arg: String, format: Format },
  /// `{name, plural, ...}` or `{name, selectordinal, ...}`: the case whose key the number takes. An exact key, `=0`, is tried before the category.
  Plural { arg: String, ordinal: bool, offset: f64, cases: Vec<(PluralKey, Message)> },
  /// `{name, select, ...}`: the case named by the argument's text, else `other`.
  Select { arg: String, cases: Vec<(String, Message)> },
  /// `#` inside a plural: the number less the offset, formatted.
  Pound,
  /// `<name>...</name>`: what the caller wraps the inner message in.
  Tag { name: String, children: Message },
}

/// How a formatted argument is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Format {
  Number(Number),
  /// A date at a `dateStyle`, in UTC.
  Date(Length),
  /// A time of day at a `timeStyle`, in UTC. `Long` and `Full` name the time zone and are not read.
  Time(Length),
}

/// What a number's style asks for. The default is what `{name, number}` writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Number {
  pub unit: Unit,
  pub min_fraction: Option<u8>,
  pub max_fraction: Option<u8>,
  pub grouped: bool,
  pub sign: Sign,
}

impl Default for Number {
  fn default() -> Self {
    Self { unit: Unit::Plain, min_fraction: None, max_fraction: None, grouped: true, sign: Sign::Auto }
  }
}

/// What a number counts.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Unit {
  #[default]
  Plain,
  Percent,
  /// An ISO 4217 code, written with the locale's symbol for it.
  Currency(String),
}

/// When a number shows its sign.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sign {
  #[default]
  Auto,
  Always,
  ExceptZero,
}

/// One value of an `Intl.NumberFormat` option.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
  Text(&'static str),
  Count(u8),
  Flag(bool),
}

impl Number {
  /// The `Intl.NumberFormat` options the style sets beside the unit's own, by the names `Intl` gives them. The server's formatter and the browser's are both handed these.
  pub fn options(&self) -> Vec<(&'static str, Setting)> {
    let mut out = Vec::new();
    if let Some(digits) = self.min_fraction {
      out.push(("minimumFractionDigits", Setting::Count(digits)));
    }
    if let Some(digits) = self.max_fraction {
      out.push(("maximumFractionDigits", Setting::Count(digits)));
    }
    if !self.grouped {
      out.push(("useGrouping", Setting::Flag(false)));
    }
    match self.sign {
      Sign::Auto => {}
      Sign::Always => out.push(("signDisplay", Setting::Text("always"))),
      Sign::ExceptZero => out.push(("signDisplay", Setting::Text("exceptZero"))),
    }
    out
  }
}

/// A `dateStyle` or a `timeStyle`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Length {
  Short,
  Medium,
  Long,
  Full,
}

impl Length {
  pub const ALL: [Length; 4] = [Length::Short, Length::Medium, Length::Long, Length::Full];

  pub fn name(self) -> &'static str {
    match self {
      Length::Short => "short",
      Length::Medium => "medium",
      Length::Long => "long",
      Length::Full => "full",
    }
  }

  pub fn from_name(name: &str) -> Option<Length> {
    Length::ALL.into_iter().find(|length| length.name() == name)
  }
}

/// The word after an argument's name that says it is formatted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
  Number,
  Date,
  Time,
}

impl Kind {
  const ALL: [Kind; 3] = [Kind::Number, Kind::Date, Kind::Time];

  fn name(self) -> &'static str {
    match self {
      Kind::Number => "number",
      Kind::Date => "date",
      Kind::Time => "time",
    }
  }

  fn from_name(name: &str) -> Option<Kind> {
    Kind::ALL.into_iter().find(|kind| kind.name() == name)
  }

  /// What `style`, the text after the second comma, asks for. The fault is the reason alone.
  fn format(self, arg: &str, style: Option<&str>) -> Result<Format, String> {
    match self {
      Kind::Number => number_format(arg, style).map(Format::Number),
      Kind::Date => match style {
        None => Ok(Format::Date(Length::Medium)),
        Some(style) => match Length::from_name(style) {
          Some(length) => Ok(Format::Date(length)),
          None => Err(format!("`{style}` is not a date style; the styles are `short`, `medium`, `long` and `full`. For any other form, format the date in the code and pass the text")),
        },
      },
      Kind::Time => match style {
        None => Ok(Format::Time(Length::Medium)),
        Some(style) => match Length::from_name(style) {
          Some(length @ (Length::Short | Length::Medium)) => Ok(Format::Time(length)),
          Some(_) => Err(format!("a time style of `{style}` names the time zone, which a message does not know; the styles are `short` and `medium`")),
          None => Err(format!("`{style}` is not a time style; the styles are `short` and `medium`. For any other form, format the time in the code and pass the text")),
        },
      },
    }
  }
}

/// The number skeleton tokens read after `::`, for a fault.
const NUMBER_SKELETON: &str = "`percent`, `currency/USD`, `precision-integer`, a fraction such as `.00` or `.0#`, `group-off`, `sign-always` and `sign-except-zero`";

fn number_format(arg: &str, style: Option<&str>) -> Result<Number, String> {
  let mut number = Number::default();
  let skeleton = match style {
    None => return Ok(number),
    Some("integer") => {
      number.max_fraction = Some(0);
      return Ok(number);
    }
    Some("percent") => {
      number.unit = Unit::Percent;
      return Ok(number);
    }
    Some("currency") => return Err(format!("a currency is written with its code: `{{{arg}, number, ::currency/USD}}`")),
    Some(style) => match style.strip_prefix("::") {
      Some(skeleton) => skeleton,
      None => return Err(format!("`{style}` is not a number style; the styles are `integer`, `percent` and a skeleton after `::`, which reads {NUMBER_SKELETON}")),
    },
  };
  for token in skeleton.split_whitespace() {
    match token {
      "percent" | "%" => number.unit = Unit::Percent,
      "precision-integer" => (number.min_fraction, number.max_fraction) = (Some(0), Some(0)),
      "group-off" | ",_" => number.grouped = false,
      "sign-always" | "+!" => number.sign = Sign::Always,
      "sign-except-zero" | "+?" => number.sign = Sign::ExceptZero,
      _ => {
        if let Some(code) = token.strip_prefix("currency/") {
          if code.len() != 3 || !code.chars().all(|c| c.is_ascii_alphabetic()) {
            return Err(format!("`{code}` is not a currency code; a code is three letters, `USD`"));
          }
          number.unit = Unit::Currency(code.to_ascii_uppercase());
        } else if let Some(digits) = token.strip_prefix('.').filter(|digits| !digits.is_empty() && digits.trim_start_matches('0').chars().all(|c| c == '#')) {
          let least = digits.chars().take_while(|c| *c == '0').count();
          number.min_fraction = Some(least.min(20) as u8);
          number.max_fraction = Some(digits.chars().count().min(20) as u8);
        } else {
          return Err(format!("`{token}` is not a number skeleton that is read; a skeleton reads {NUMBER_SKELETON}"));
        }
      }
    }
  }
  if matches!(number.unit, Unit::Currency(_)) && (!number.grouped || number.sign != Sign::Auto) {
    return Err("a currency is written with the locale's grouping and sign; `group-off` and the sign tokens are read on a plain number and a percent".to_owned());
  }
  Ok(number)
}

/// The key of a plural's case.
#[derive(Debug, Clone, PartialEq)]
pub enum PluralKey {
  /// `=2`: the number itself.
  Exact(f64),
  /// One of CLDR's categories.
  Category(Category),
}

/// A CLDR plural category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
  Zero,
  One,
  Two,
  Few,
  Many,
  Other,
}

impl Category {
  pub const ALL: [Category; 6] = [Category::Zero, Category::One, Category::Two, Category::Few, Category::Many, Category::Other];

  pub fn name(self) -> &'static str {
    match self {
      Category::Zero => "zero",
      Category::One => "one",
      Category::Two => "two",
      Category::Few => "few",
      Category::Many => "many",
      Category::Other => "other",
    }
  }

  pub fn from_name(name: &str) -> Option<Category> {
    Category::ALL.into_iter().find(|category| category.name() == name)
  }
}

/// What kind of value a message reads an argument as, the widest of its uses: a number where it is counted or formatted as one, a date where it is formatted as a date or a time, text otherwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reads {
  Text,
  Number,
  Date,
}

/// Why a message did not parse, with where: the count of characters before the fault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
  pub at: usize,
  pub message: String,
}

impl fmt::Display for Fault {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    write!(f, "{} (at character {})", self.message, self.at + 1)
  }
}

impl std::error::Error for Fault {}

impl Message {
  /// `source` read as ICU MessageFormat 1. An apostrophe quotes text only where it stands directly before `{`, `}`, `<`, `>` or, inside a plural, `#`; two apostrophes are one. A plural and a select must hold an `other` case.
  pub fn parse(source: &str) -> Result<Message, Fault> {
    let mut reader = Reader { chars: source.chars().collect(), at: 0 };
    let message = reader.message(Within::Top)?;
    match reader.peek() {
      None => Ok(message),
      Some('}') => Err(reader.fault("a `}` with no `{` before it; write a literal one as `'}'`")),
      Some(_) => Err(reader.fault("a closing tag with no tag open")),
    }
  }

  /// Each argument the message reads with what it is read as, in the order first met. An argument met twice is listed once under the wider reading.
  pub fn args(&self) -> Vec<(String, Reads)> {
    let mut out: Vec<(String, Reads)> = Vec::new();
    self.collect_args(&mut out);
    out
  }

  fn collect_args(&self, out: &mut Vec<(String, Reads)>) {
    let note = |name: &str, reads: Reads, out: &mut Vec<(String, Reads)>| match out.iter_mut().find(|(seen, _)| seen == name) {
      Some((_, held)) => *held = (*held).max(reads),
      None => out.push((name.to_owned(), reads)),
    };
    for part in &self.0 {
      match part {
        Part::Text(_) | Part::Pound => {}
        Part::Arg(name) => note(name, Reads::Text, out),
        Part::Formatted { arg, format } => note(arg, if matches!(format, Format::Number(_)) { Reads::Number } else { Reads::Date }, out),
        Part::Plural { arg, cases, .. } => {
          note(arg, Reads::Number, out);
          cases.iter().for_each(|(_, message)| message.collect_args(out));
        }
        Part::Select { arg, cases } => {
          note(arg, Reads::Text, out);
          cases.iter().for_each(|(_, message)| message.collect_args(out));
        }
        Part::Tag { children, .. } => children.collect_args(out),
      }
    }
  }

  /// The name of each tag the message holds, in the order first met.
  pub fn tags(&self) -> Vec<String> {
    let mut out = Vec::new();
    self.collect_tags(&mut out);
    out
  }

  fn collect_tags(&self, out: &mut Vec<String>) {
    for part in &self.0 {
      match part {
        Part::Tag { name, children } => {
          if !out.contains(name) {
            out.push(name.clone());
          }
          children.collect_tags(out);
        }
        Part::Plural { cases, .. } => cases.iter().for_each(|(_, message)| message.collect_tags(out)),
        Part::Select { cases, .. } => cases.iter().for_each(|(_, message)| message.collect_tags(out)),
        Part::Text(_) | Part::Arg(_) | Part::Formatted { .. } | Part::Pound => {}
      }
    }
  }

  /// The message as text when it holds text and plain arguments alone, each argument left as `{name}`.
  pub fn plain(&self) -> Option<String> {
    let mut out = String::new();
    for part in &self.0 {
      match part {
        Part::Text(text) => out.push_str(text),
        Part::Arg(name) => {
          out.push('{');
          out.push_str(name);
          out.push('}');
        }
        _ => return None,
      }
    }
    Some(out)
  }

  /// Whether the message is text alone, which needs no formatter.
  pub fn is_text(&self) -> bool {
    self.0.iter().all(|part| matches!(part, Part::Text(_)))
  }
}

/// The first item of each part's wire form that is not text.
mod wire {
  pub const ARG: &str = "a";
  pub const NUMBER: &str = "n";
  pub const DATE: &str = "d";
  pub const TIME: &str = "c";
  pub const PLURAL: &str = "p";
  pub const ORDINAL: &str = "o";
  pub const SELECT: &str = "s";
  pub const POUND: &str = "#";
  pub const TAG: &str = "t";
}

impl Message {
  /// The message as the host and the browser hold it: a string when it is text alone, else a list of parts. A part is a string of text or a list that starts with one letter: `["a", name]`, `["n", name, options]` with the `Intl.NumberFormat` options, `["d", name, style]` for a date and `"c"` for a time, `["p", name, offset, cases]` for a plural and `"o"` for an ordinal one, `["s", name, cases]`, `["#"]` and `["t", name, message]`. A plural's exact key is written `=2`.
  pub fn to_wire(&self) -> serde_json::Value {
    use serde_json::{json, Value};
    if let [Part::Text(text)] = self.0.as_slice() {
      return Value::String(text.clone());
    }
    if self.0.is_empty() {
      return Value::String(String::new());
    }
    Value::Array(
      self
        .0
        .iter()
        .map(|part| match part {
          Part::Text(text) => Value::String(text.clone()),
          Part::Arg(name) => json!([wire::ARG, name]),
          Part::Formatted { arg, format: Format::Number(number) } => json!([wire::NUMBER, arg, number.to_wire()]),
          Part::Formatted { arg, format: Format::Date(length) } => json!([wire::DATE, arg, length.name()]),
          Part::Formatted { arg, format: Format::Time(length) } => json!([wire::TIME, arg, length.name()]),
          Part::Plural { arg, ordinal, offset, cases } => {
            let cases: serde_json::Map<String, Value> = cases
              .iter()
              .map(|(key, message)| {
                let key = match key {
                  PluralKey::Exact(number) => format!("={number}"),
                  PluralKey::Category(category) => category.name().to_owned(),
                };
                (key, message.to_wire())
              })
              .collect();
            json!([if *ordinal { wire::ORDINAL } else { wire::PLURAL }, arg, offset, cases])
          }
          Part::Select { arg, cases } => {
            let cases: serde_json::Map<String, Value> = cases.iter().map(|(key, message)| (key.clone(), message.to_wire())).collect();
            json!([wire::SELECT, arg, cases])
          }
          Part::Pound => json!([wire::POUND]),
          Part::Tag { name, children } => json!([wire::TAG, name, children.to_wire()]),
        })
        .collect(),
    )
  }

  /// The message `to_wire` wrote. None for anything else.
  pub fn from_wire(value: &serde_json::Value) -> Option<Message> {
    use serde_json::Value;
    match value {
      Value::String(text) if text.is_empty() => Some(Message(Vec::new())),
      Value::String(text) => Some(Message(vec![Part::Text(text.clone())])),
      Value::Array(parts) => parts.iter().map(Part::from_wire).collect::<Option<Vec<Part>>>().map(Message),
      _ => None,
    }
  }
}

impl Number {
  /// The options `new Intl.NumberFormat(locale, options)` takes to write the number: the unit's `style` and `currency` with what [`Number::options`] lists.
  fn to_wire(&self) -> serde_json::Value {
    use serde_json::Value;
    let mut options = serde_json::Map::new();
    match &self.unit {
      Unit::Plain => {}
      Unit::Percent => {
        options.insert("style".to_owned(), Value::from("percent"));
      }
      Unit::Currency(code) => {
        options.insert("style".to_owned(), Value::from("currency"));
        options.insert("currency".to_owned(), Value::from(code.as_str()));
      }
    }
    for (name, setting) in self.options() {
      options.insert(name.to_owned(), match setting {
        Setting::Text(text) => Value::from(text),
        Setting::Count(count) => Value::from(count),
        Setting::Flag(flag) => Value::from(flag),
      });
    }
    Value::Object(options)
  }

  fn from_wire(value: &serde_json::Value) -> Option<Number> {
    let options = value.as_object()?;
    let mut number = Number::default();
    for (name, value) in options {
      match name.as_str() {
        "style" => match value.as_str()? {
          "percent" => number.unit = Unit::Percent,
          "currency" => number.unit = Unit::Currency(options.get("currency")?.as_str()?.to_owned()),
          _ => return None,
        },
        "currency" => {}
        "minimumFractionDigits" => number.min_fraction = Some(u8::try_from(value.as_u64()?).ok()?),
        "maximumFractionDigits" => number.max_fraction = Some(u8::try_from(value.as_u64()?).ok()?),
        "useGrouping" => number.grouped = value.as_bool()?,
        "signDisplay" => {
          number.sign = match value.as_str()? {
            "always" => Sign::Always,
            "exceptZero" => Sign::ExceptZero,
            _ => return None,
          }
        }
        _ => return None,
      }
    }
    Some(number)
  }
}

impl Part {
  fn from_wire(value: &serde_json::Value) -> Option<Part> {
    use serde_json::Value;
    let items = match value {
      Value::String(text) => return Some(Part::Text(text.clone())),
      Value::Array(items) => items,
      _ => return None,
    };
    let text = |at: usize| items.get(at).and_then(Value::as_str).map(str::to_owned);
    let cases = |at: usize| items.get(at).and_then(Value::as_object);
    match items.first()?.as_str()? {
      wire::ARG => Some(Part::Arg(text(1)?)),
      wire::NUMBER => Some(Part::Formatted { arg: text(1)?, format: Format::Number(Number::from_wire(items.get(2)?)?) }),
      wire::DATE => Some(Part::Formatted { arg: text(1)?, format: Format::Date(Length::from_name(items.get(2)?.as_str()?)?) }),
      wire::TIME => Some(Part::Formatted { arg: text(1)?, format: Format::Time(Length::from_name(items.get(2)?.as_str()?)?) }),
      letter @ (wire::PLURAL | wire::ORDINAL) => {
        let cases = cases(3)?
          .iter()
          .map(|(key, message)| {
            let key = match key.strip_prefix('=') {
              Some(number) => PluralKey::Exact(number.parse().ok().filter(|number: &f64| number.is_finite())?),
              None => PluralKey::Category(Category::from_name(key)?),
            };
            Some((key, Message::from_wire(message)?))
          })
          .collect::<Option<Vec<_>>>()?;
        Some(Part::Plural { arg: text(1)?, ordinal: letter == wire::ORDINAL, offset: items.get(2)?.as_f64().filter(|offset| offset.is_finite())?, cases })
      }
      wire::SELECT => Some(Part::Select { arg: text(1)?, cases: cases(2)?.iter().map(|(key, message)| Some((key.clone(), Message::from_wire(message)?))).collect::<Option<Vec<_>>>()? }),
      wire::POUND => Some(Part::Pound),
      wire::TAG => Some(Part::Tag { name: text(1)?, children: Message::from_wire(items.get(2)?)? }),
      _ => None,
    }
  }
}

/// What the reader is inside of, which decides where a message ends and what `#` is.
#[derive(Clone, Copy, PartialEq)]
enum Within {
  Top,
  /// A case of a select.
  Case,
  /// A case of a plural, where `#` is the number.
  PluralCase,
}

struct Reader {
  chars: Vec<char>,
  at: usize,
}

impl Reader {
  fn peek(&self) -> Option<char> {
    self.chars.get(self.at).copied()
  }

  fn ahead(&self, by: usize) -> Option<char> {
    self.chars.get(self.at + by).copied()
  }

  fn fault(&self, message: impl Into<String>) -> Fault {
    Fault { at: self.at, message: message.into() }
  }

  fn skip_space(&mut self) {
    while self.peek().is_some_and(char::is_whitespace) {
      self.at += 1;
    }
  }

  /// Parts up to the `}` that closes a case, a closing tag or the end.
  fn message(&mut self, within: Within) -> Result<Message, Fault> {
    let mut parts: Vec<Part> = Vec::new();
    let mut text = String::new();
    let flush = |text: &mut String, parts: &mut Vec<Part>| {
      if !text.is_empty() {
        parts.push(Part::Text(std::mem::take(text)));
      }
    };
    while let Some(c) = self.peek() {
      match c {
        '}' => break,
        '<' if self.ahead(1) == Some('/') => break,
        '{' => {
          flush(&mut text, &mut parts);
          parts.push(self.argument()?);
        }
        '<' if self.ahead(1).is_some_and(|next| next.is_ascii_alphabetic()) => {
          flush(&mut text, &mut parts);
          parts.push(self.tag(within)?);
        }
        '#' if within == Within::PluralCase => {
          flush(&mut text, &mut parts);
          parts.push(Part::Pound);
          self.at += 1;
        }
        '\'' => self.apostrophe(within, &mut text),
        _ => {
          text.push(c);
          self.at += 1;
        }
      }
    }
    flush(&mut text, &mut parts);
    Ok(Message(parts))
  }

  /// An apostrophe: one of a doubled pair, the start of quoted text or itself.
  fn apostrophe(&mut self, within: Within, text: &mut String) {
    let quotes = |c: char| matches!(c, '{' | '}' | '<' | '>') || (c == '#' && within == Within::PluralCase);
    match self.ahead(1) {
      Some('\'') => {
        text.push('\'');
        self.at += 2;
      }
      Some(next) if quotes(next) => {
        self.at += 1;
        while let Some(c) = self.peek() {
          self.at += 1;
          match (c, self.peek()) {
            ('\'', Some('\'')) => {
              text.push('\'');
              self.at += 1;
            }
            ('\'', _) => return,
            _ => text.push(c),
          }
        }
      }
      _ => {
        text.push('\'');
        self.at += 1;
      }
    }
  }

  fn name(&mut self, what: &str) -> Result<String, Fault> {
    self.skip_space();
    let start = self.at;
    while self.peek().is_some_and(|c| c.is_alphanumeric() || c == '_') {
      self.at += 1;
    }
    match self.at == start {
      true => Err(self.fault(format!("{what} is missing"))),
      false => Ok(self.chars[start..self.at].iter().collect()),
    }
  }

  fn expect(&mut self, wanted: char, after: &str) -> Result<(), Fault> {
    self.skip_space();
    match self.peek() == Some(wanted) {
      true => {
        self.at += 1;
        Ok(())
      }
      false => Err(self.fault(format!("`{wanted}` is missing after {after}"))),
    }
  }

  /// `{name}`, `{name, kind}`, `{name, kind, style}` or a plural or a select with its cases.
  fn argument(&mut self) -> Result<Part, Fault> {
    self.at += 1;
    let arg = self.name("an argument's name")?;
    self.skip_space();
    match self.peek() {
      Some('}') => {
        self.at += 1;
        return Ok(Part::Arg(arg));
      }
      Some(',') => self.at += 1,
      _ => return Err(self.fault(format!("`}}` or `,` is missing after `{arg}`"))),
    }
    let start = self.at;
    let kind = self.name("what the argument is formatted as")?;
    match kind.as_str() {
      "plural" | "selectordinal" => self.plural(arg, kind == "selectordinal"),
      "select" => self.select(arg),
      name => match Kind::from_name(name) {
        Some(kind) => self.formatted(arg, kind),
        None => {
          self.at = start;
          self.skip_space();
          Err(self.fault(format!("`{name}` is not a way to format an argument; the ways are `number`, `date`, `time`, `plural`, `select` and `selectordinal`")))
        }
      },
    }
  }

  fn formatted(&mut self, arg: String, kind: Kind) -> Result<Part, Fault> {
    self.skip_space();
    match self.peek() {
      Some('}') => {
        let at = self.at;
        self.at += 1;
        kind.format(&arg, None).map(|format| Part::Formatted { arg, format }).map_err(|message| Fault { at, message })
      }
      Some(',') => {
        self.at += 1;
        self.skip_space();
        let start = self.at;
        let mut depth = 0usize;
        while let Some(c) = self.peek() {
          match c {
            '{' => depth += 1,
            '}' if depth == 0 => break,
            '}' => depth -= 1,
            _ => {}
          }
          self.at += 1;
        }
        let style: String = self.chars[start..self.at].iter().collect::<String>().trim().to_owned();
        if self.peek() != Some('}') {
          return Err(self.fault(format!("`}}` is missing after the style of `{arg}`")));
        }
        self.at += 1;
        if style.is_empty() {
          return Err(Fault { at: start, message: format!("the style of `{arg}` is empty; leave the second comma out or write a style after it") });
        }
        kind.format(&arg, Some(&style)).map(|format| Part::Formatted { arg, format }).map_err(|message| Fault { at: start, message })
      }
      _ => Err(self.fault(format!("`}}` or `,` is missing after `{}`", kind.name()))),
    }
  }

  fn plural(&mut self, arg: String, ordinal: bool) -> Result<Part, Fault> {
    self.expect(',', "the word that names the choice")?;
    self.skip_space();
    let mut offset = 0.0;
    if self.chars[self.at..].starts_with(&['o', 'f', 'f', 's', 'e', 't', ':']) {
      self.at += 7;
      offset = self.number("the offset")?;
    }
    let mut cases: Vec<(PluralKey, Message)> = Vec::new();
    loop {
      self.skip_space();
      let at = self.at;
      let key = match self.peek() {
        Some('}') => break,
        Some('=') => {
          self.at += 1;
          PluralKey::Exact(self.number("the number after `=`")?)
        }
        Some(_) => {
          let name = self.name("a case's key")?;
          match Category::from_name(&name) {
            Some(category) => PluralKey::Category(category),
            None => return Err(Fault { at, message: format!("`{name}` is not a plural case; a case is `zero`, `one`, `two`, `few`, `many`, `other` or a number written `=2`") }),
          }
        }
        None => return Err(self.fault(format!("`}}` is missing after the cases of `{arg}`"))),
      };
      if cases.iter().any(|(seen, _)| *seen == key) {
        return Err(Fault { at, message: format!("the cases of `{arg}` hold one key twice") });
      }
      cases.push((key, self.case(Within::PluralCase)?));
    }
    self.at += 1;
    if !cases.iter().any(|(key, _)| *key == PluralKey::Category(Category::Other)) {
      return Err(self.fault(format!("the cases of `{arg}` hold no `other`, which answers for every number no other case takes")));
    }
    Ok(Part::Plural { arg, ordinal, offset, cases })
  }

  fn select(&mut self, arg: String) -> Result<Part, Fault> {
    self.expect(',', "`select`")?;
    let mut cases: Vec<(String, Message)> = Vec::new();
    loop {
      self.skip_space();
      let at = self.at;
      let key = match self.peek() {
        Some('}') => break,
        Some(_) => self.name("a case's key")?,
        None => return Err(self.fault(format!("`}}` is missing after the cases of `{arg}`"))),
      };
      if cases.iter().any(|(seen, _)| *seen == key) {
        return Err(Fault { at, message: format!("the cases of `{arg}` hold `{key}` twice") });
      }
      cases.push((key, self.case(Within::Case)?));
    }
    self.at += 1;
    if !cases.iter().any(|(key, _)| key == "other") {
      return Err(self.fault(format!("the cases of `{arg}` hold no `other`, which answers for every value no other case names")));
    }
    Ok(Part::Select { arg, cases })
  }

  /// `{ message }` after a case's key.
  fn case(&mut self, within: Within) -> Result<Message, Fault> {
    self.skip_space();
    if self.peek() != Some('{') {
      return Err(self.fault("`{` is missing after a case's key"));
    }
    self.at += 1;
    let message = self.message(within)?;
    match self.peek() {
      Some('}') => {
        self.at += 1;
        Ok(message)
      }
      Some(_) => Err(self.fault("a closing tag with no tag open in this case")),
      None => Err(self.fault("`}` is missing at the end of a case")),
    }
  }

  fn number(&mut self, what: &str) -> Result<f64, Fault> {
    self.skip_space();
    let start = self.at;
    if self.peek() == Some('-') {
      self.at += 1;
    }
    while self.peek().is_some_and(|c| c.is_ascii_digit() || c == '.') {
      self.at += 1;
    }
    let written: String = self.chars[start..self.at].iter().collect();
    written.parse::<f64>().ok().filter(|number| number.is_finite()).ok_or_else(|| Fault { at: start, message: format!("{what} is not a number") })
  }

  /// `<name>message</name>`.
  fn tag(&mut self, within: Within) -> Result<Part, Fault> {
    let opened = self.at;
    self.at += 1;
    let name = self.tag_name();
    if self.peek() == Some('/') {
      return Err(Fault { at: opened, message: format!("`<{name}/>` closes itself, which a message's tag cannot; write `<{name}></{name}>`") });
    }
    if self.peek() != Some('>') {
      return Err(Fault { at: opened, message: format!("`<{name}` is not closed with `>`; a tag takes no attributes; a literal `<` is written `'<'`") });
    }
    self.at += 1;
    let children = self.message(within)?;
    if !(self.peek() == Some('<') && self.ahead(1) == Some('/')) {
      return Err(Fault { at: opened, message: format!("`<{name}>` is never closed") });
    }
    let closing = self.at;
    self.at += 2;
    let closed = self.tag_name();
    if closed != name || self.peek() != Some('>') {
      return Err(Fault { at: closing, message: format!("`</{closed}>` closes `<{name}>`, which is the tag open here") });
    }
    self.at += 1;
    Ok(Part::Tag { name, children })
  }

  fn tag_name(&mut self) -> String {
    let start = self.at;
    while self.peek().is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ':')) {
      self.at += 1;
    }
    self.chars[start..self.at].iter().collect()
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn text(s: &str) -> Part {
    Part::Text(s.to_owned())
  }

  fn parts(source: &str) -> Vec<Part> {
    Message::parse(source).unwrap_or_else(|fault| panic!("`{source}`: {fault}")).0
  }

  fn fault(source: &str) -> Fault {
    Message::parse(source).expect_err(source)
  }

  #[test]
  fn text_and_plain_arguments_are_read_in_order() {
    assert_eq!(parts("Hello"), [text("Hello")]);
    assert_eq!(parts(""), []);
    assert_eq!(parts("Hello {name}, you are {  age  }."), [text("Hello "), Part::Arg("name".to_owned()), text(", you are "), Part::Arg("age".to_owned()), text(".")]);
  }

  fn number(arg: &str, number: Number) -> Part {
    Part::Formatted { arg: arg.to_owned(), format: Format::Number(number) }
  }

  #[test]
  fn a_formatted_argument_holds_what_its_style_asks_for() {
    assert_eq!(parts("{n, number}"), [number("n", Number::default())]);
    assert_eq!(parts("{n, number, percent}"), [number("n", Number { unit: Unit::Percent, ..Number::default() })]);
    assert_eq!(parts("{n, number, integer}"), [number("n", Number { max_fraction: Some(0), ..Number::default() })]);
    assert_eq!(parts("{n, number, ::currency/usd .00}"), [number("n", Number { unit: Unit::Currency("USD".to_owned()), min_fraction: Some(2), max_fraction: Some(2), ..Number::default() })]);
    assert_eq!(parts("{n, number, ::.0## group-off sign-always}"), [number("n", Number { min_fraction: Some(1), max_fraction: Some(3), grouped: false, sign: Sign::Always, ..Number::default() })]);
    assert_eq!(parts("{d, date}"), [Part::Formatted { arg: "d".to_owned(), format: Format::Date(Length::Medium) }]);
    assert_eq!(parts("{d, date, full}"), [Part::Formatted { arg: "d".to_owned(), format: Format::Date(Length::Full) }]);
    assert_eq!(parts("at {t,time,short}"), [text("at "), Part::Formatted { arg: "t".to_owned(), format: Format::Time(Length::Short) }]);
  }

  #[test]
  fn a_plural_reads_its_offset_its_exact_keys_and_the_pound() {
    let read = parts("{count, plural, offset:1 =0 {nobody} one {# other} other {# others}}");
    let [Part::Plural { arg, ordinal, offset, cases }] = read.as_slice() else { panic!("{read:?}") };
    assert_eq!((arg.as_str(), *ordinal, *offset), ("count", false, 1.0));
    assert_eq!(cases[0], (PluralKey::Exact(0.0), Message(vec![text("nobody")])));
    assert_eq!(cases[1], (PluralKey::Category(Category::One), Message(vec![Part::Pound, text(" other")])));
    assert_eq!(cases[2], (PluralKey::Category(Category::Other), Message(vec![Part::Pound, text(" others")])));
    let read = parts("{place, selectordinal, one {#st} two {#nd} few {#rd} other {#th}}");
    assert!(matches!(read.as_slice(), [Part::Plural { ordinal: true, cases, .. }] if cases.len() == 4), "{read:?}");
  }

  #[test]
  fn a_select_reads_its_cases_and_nests() {
    let read = parts("{gender, select, female {{count, plural, one {her item} other {her # items}}} other {their items}}");
    let [Part::Select { arg, cases }] = read.as_slice() else { panic!("{read:?}") };
    assert_eq!(arg, "gender");
    assert_eq!(cases[1], ("other".to_owned(), Message(vec![text("their items")])));
    assert!(matches!(cases[0].1 .0.as_slice(), [Part::Plural { cases, .. }] if cases.len() == 2), "{:?}", cases[0]);
    assert_eq!(parts("Switch to {locale, select, de {German} en {English} other {}}").len(), 2);
  }

  #[test]
  fn a_pound_is_the_number_only_inside_a_plural() {
    assert_eq!(parts("# of #"), [text("# of #")]);
    assert_eq!(parts("{g, select, other {#1}}"), [Part::Select { arg: "g".to_owned(), cases: vec![("other".to_owned(), Message(vec![text("#1")]))] }]);
  }

  #[test]
  fn an_apostrophe_quotes_only_before_syntax() {
    assert_eq!(parts("l'heure d'été"), [text("l'heure d'été")]);
    assert_eq!(parts("it''s"), [text("it's")]);
    assert_eq!(parts("'{'name'}' is {name}"), [text("{name} is "), Part::Arg("name".to_owned())]);
    assert_eq!(parts("'{not an argument}'"), [text("{not an argument}")]);
    assert_eq!(parts("'{it''s}'"), [text("{it's}")]);
    assert_eq!(parts("{n, plural, other {'#' is #}}"), [Part::Plural { arg: "n".to_owned(), ordinal: false, offset: 0.0, cases: vec![(PluralKey::Category(Category::Other), Message(vec![text("# is "), Part::Pound]))] }]);
    assert_eq!(parts("a '<' b"), [text("a < b")]);
    assert_eq!(parts("l'{name}"), [text("l{name}")], "an apostrophe directly before a brace quotes it");
    assert_eq!(parts("l''{name}"), [text("l'"), Part::Arg("name".to_owned())]);
  }

  #[test]
  fn a_tag_wraps_the_message_inside_it() {
    assert_eq!(parts("Read <link>the <b>guide</b></link>."), [text("Read "), Part::Tag { name: "link".to_owned(), children: Message(vec![text("the "), Part::Tag { name: "b".to_owned(), children: Message(vec![text("guide")]) }]) }, text(".")]);
    assert_eq!(parts("1 < 2 and <3"), [text("1 < 2 and <3")]);
    assert_eq!(parts("<code>./messages/{locale}.json</code>"), [Part::Tag { name: "code".to_owned(), children: Message(vec![text("./messages/"), Part::Arg("locale".to_owned()), text(".json")]) }]);
  }

  #[test]
  fn a_fault_says_what_is_wrong_and_where() {
    for (source, at, says) in [
      ("Hello {name", 11, "`}` or `,` is missing after `name`"),
      ("Hello {}", 7, "an argument's name is missing"),
      ("{n, plural, one {a}}", 20, "hold no `other`"),
      ("{g, select, a {x}}", 18, "hold no `other`"),
      ("{n, plural, one {a} one {b} other {c}}", 20, "hold one key twice"),
      ("{n, plural, some {a} other {c}}", 12, "`some` is not a plural case"),
      ("{n, money}", 4, "`money` is not a way to format an argument"),
      ("{n, number, }", 12, "the style of `n` is empty"),
      ("{n, number, currency}", 12, "a currency is written with its code"),
      ("{n, number, ::compact-short}", 12, "`compact-short` is not a number skeleton that is read"),
      ("{n, number, ::currency/USD group-off}", 12, "the locale's grouping and sign"),
      ("{d, date, ::yyyyMMdd}", 10, "is not a date style"),
      ("{t, time, long}", 10, "names the time zone"),
      ("a } b", 2, "a `}` with no `{` before it"),
      ("<b>bold", 0, "`<b>` is never closed"),
      ("<b>bold</i>", 7, "`</i>` closes `<b>`"),
      ("a <br/> b", 2, "closes itself"),
      ("<a href>x</a>", 0, "takes no attributes"),
      ("stray </b>", 6, "a closing tag with no tag open"),
      ("{n, plural, other {a}", 21, "`}` is missing after the cases of `n`"),
    ] {
      let fault = fault(source);
      assert!(fault.message.contains(says), "`{source}`: {fault}");
      assert_eq!(fault.at, at, "`{source}`: {fault}");
    }
  }

  #[test]
  fn the_arguments_a_message_reads_are_listed_with_their_widest_reading() {
    let message = Message::parse("{name} has {count, plural, one {# item} other {# items}} since {when, date, short} <b>{name}</b> {count}").unwrap();
    assert_eq!(message.args(), [("name".to_owned(), Reads::Text), ("count".to_owned(), Reads::Number), ("when".to_owned(), Reads::Date)]);
    assert_eq!(message.tags(), ["b"]);
    assert!(Message::parse("plain").unwrap().is_text());
    assert_eq!(Message::parse("{page} · {title}").unwrap().plain().as_deref(), Some("{page} · {title}"));
    assert_eq!(message.plain(), None);
    assert!(!message.is_text());
  }

  #[test]
  fn a_message_reads_back_from_the_form_it_is_sent_in() {
    for source in [
      "",
      "plain text",
      "Hello {name}",
      "{n, number, percent} of {d, date, long} at {t, time}",
      "{n, number, ::currency/EUR .00}",
      "{n, number, ::.0# group-off sign-except-zero}",
      "{count, plural, offset:1 =0 {nobody} one {# other} other {# others}}",
      "{place, selectordinal, one {#st} other {#th}}",
      "{gender, select, female {{count, plural, one {her item} other {her # items}}} other {their items}}",
      "Read <link>the <b>guide</b></link> for {name}.",
    ] {
      let message = Message::parse(source).unwrap();
      let sent = message.to_wire();
      let text = serde_json::to_string(&sent).unwrap();
      let read = Message::from_wire(&serde_json::from_str(&text).unwrap()).unwrap_or_else(|| panic!("`{source}` does not read back from {text}"));
      assert_eq!(read.to_wire(), sent, "`{source}`");
    }
    assert_eq!(serde_json::to_string(&Message::parse("Hello {name}").unwrap().to_wire()).unwrap(), r#"["Hello ",["a","name"]]"#);
    assert_eq!(serde_json::to_string(&Message::parse("plain").unwrap().to_wire()).unwrap(), r#""plain""#);
    assert_eq!(serde_json::to_string(&Message::parse("{n, number, percent}").unwrap().to_wire()).unwrap(), r#"[["n","n",{"style":"percent"}]]"#);
    assert_eq!(serde_json::to_string(&Message::parse("{d, date} {t, time, short}").unwrap().to_wire()).unwrap(), r#"[["d","d","medium"]," ",["c","t","short"]]"#);
    assert!(Message::from_wire(&serde_json::json!([["z", "x"]])).is_none());
  }
}
