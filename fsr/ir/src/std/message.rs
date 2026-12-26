//! Fills a compiled message with its arguments under the ambient locale. The browser's `fill` in the client's `message.ts` writes the same text.

use snapfire_fsr_core::message::{Category, Format, Message, Number, Part, PluralKey, Setting, Unit};
use snapfire_fsr_core::{Value, ValueMap};

use crate::ext::Ambient;
use crate::interp::{stringify, Fail};

/// A piece of a filled message: text or a tag with what it wraps.
#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
  Text(String),
  Tag { name: String, children: Vec<Piece> },
}

/// `message` with `args` filled in. An argument that is absent or of the wrong kind is written `{name}`. A date and a time are written in UTC.
pub fn fill(ambient: &Ambient, message: &Message, args: Option<&ValueMap>) -> Result<Vec<Piece>, Fail> {
  let mut out = Vec::new();
  walk(ambient, message, args, "#", &mut out)?;
  Ok(out)
}

/// The pieces as one string. The error is the name of the first tag among them, which has no text.
pub fn text(pieces: Vec<Piece>) -> Result<String, String> {
  let mut out = String::new();
  for piece in pieces {
    match piece {
      Piece::Text(text) => out.push_str(&text),
      Piece::Tag { name, .. } => return Err(name),
    }
  }
  Ok(out)
}

fn write(out: &mut Vec<Piece>, text: &str) {
  if text.is_empty() {
    return;
  }
  match out.last_mut() {
    Some(Piece::Text(held)) => held.push_str(text),
    _ => out.push(Piece::Text(text.to_owned())),
  }
}

fn numeric(value: Option<&Value>) -> Option<f64> {
  match value? {
    Value::Int(n) => Some(*n as f64),
    Value::UInt(n) => Some(*n as f64),
    Value::F32(n) => Some(f64::from(*n)),
    Value::F64(n) => Some(*n),
    _ => None,
  }
}

/// A value a date is read from: milliseconds, a `Date` or an ISO 8601 string.
fn instant(value: Option<&Value>) -> Option<Value> {
  let value = value?;
  if let Some(ms) = snapfire_fsr_core::value::typed::date_ms(value) {
    return (!ms.is_nan()).then_some(Value::F64(ms));
  }
  match value {
    Value::Str(text) => super::time::parse_iso(text).map(Value::F64),
    other => numeric(Some(other)).filter(|ms| ms.is_finite()).map(Value::F64),
  }
}

fn written(value: Value) -> Result<String, Fail> {
  match value {
    Value::Str(text) => Ok(text.to_string()),
    other => stringify(&other),
  }
}

fn options(number: &Number) -> ValueMap {
  let mut map = ValueMap::default();
  for (name, setting) in number.options() {
    map.insert(name.to_owned(), match setting {
      Setting::Text(text) => Value::from(text),
      Setting::Count(count) => Value::Int(i128::from(count)),
      Setting::Flag(flag) => Value::Bool(flag),
    });
  }
  map
}

fn number(ambient: &Ambient, value: Value, number: &Number) -> Result<String, Fail> {
  let mut options = options(number);
  match &number.unit {
    Unit::Plain => written(super::intl::number_fn(ambient, &[value, Value::Map(options)])?),
    Unit::Percent => {
      options.insert("style".to_owned(), Value::from("percent"));
      written(super::intl::number_fn(ambient, &[value, Value::Map(options)])?)
    }
    Unit::Currency(code) => {
      options.insert("display".to_owned(), Value::from("symbol"));
      written(super::intl::currency(ambient, &[value, Value::from(code.as_str()), Value::Map(options)])?)
    }
  }
}

fn case<'m, K>(cases: &'m [(K, Message)], is: impl Fn(&K) -> bool) -> Option<&'m Message> {
  cases.iter().find(|(key, _)| is(key)).map(|(_, message)| message)
}

fn walk(ambient: &Ambient, message: &Message, args: Option<&ValueMap>, pound: &str, out: &mut Vec<Piece>) -> Result<(), Fail> {
  let arg = |name: &str| args.and_then(|args| args.get(name)).filter(|value| !matches!(value, Value::Null | Value::Undefined));
  for part in &message.0 {
    match part {
      Part::Text(text) => write(out, text),
      Part::Pound => write(out, pound),
      Part::Arg(name) => match arg(name) {
        Some(value @ (Value::Bool(_) | Value::Int(_) | Value::UInt(_) | Value::F32(_) | Value::F64(_) | Value::Str(_))) => write(out, &written(value.clone())?),
        _ => write(out, &format!("{{{name}}}")),
      },
      Part::Formatted { arg: name, format } => {
        let filled = match format {
          Format::Number(style) => match numeric(arg(name)) {
            Some(_) => Some(number(ambient, arg(name).cloned().unwrap_or(Value::Null), style)?),
            None => None,
          },
          Format::Date(length) => match instant(arg(name)) {
            Some(when) => Some(written(super::intl::date(ambient, &[when, Value::from(length.name())])?)?),
            None => None,
          },
          Format::Time(length) => match instant(arg(name)) {
            Some(when) => {
              let mut options = ValueMap::default();
              options.insert("timeStyle".to_owned(), Value::from(length.name()));
              Some(written(super::intl::date(ambient, &[when, Value::Map(options)])?)?)
            }
            None => None,
          },
        };
        write(out, &filled.unwrap_or_else(|| format!("{{{name}}}")));
      }
      Part::Plural { arg: name, ordinal, offset, cases } => {
        let other = || case(cases, |key| *key == PluralKey::Category(Category::Other));
        let Some(n) = numeric(arg(name)) else {
          if let Some(message) = other() {
            walk(ambient, message, args, &format!("{{{name}}}"), out)?;
          }
          continue;
        };
        let counted = match *offset == 0.0 {
          true => arg(name).cloned().unwrap_or(Value::F64(n)),
          false => Value::F64(n - offset),
        };
        let chosen = match case(cases, |key| *key == PluralKey::Exact(n)) {
          Some(exact) => Some(exact),
          None => {
            let category = Category::from_name(&super::intl::category(ambient, &counted, *ordinal)?);
            category.and_then(|category| case(cases, |key| *key == PluralKey::Category(category))).or_else(other)
          }
        };
        if let Some(message) = chosen {
          let shown = number(ambient, counted, &Number::default())?;
          walk(ambient, message, args, &shown, out)?;
        }
      }
      Part::Select { arg: name, cases } => {
        let key = match arg(name) {
          Some(value @ (Value::Bool(_) | Value::Int(_) | Value::UInt(_) | Value::F32(_) | Value::F64(_) | Value::Str(_))) => written(value.clone())?,
          _ => "other".to_owned(),
        };
        if let Some(message) = case(cases, |held: &String| *held == key).or_else(|| case(cases, |held: &String| held == "other")) {
          walk(ambient, message, args, pound, out)?;
        }
      }
      Part::Tag { name, children } => {
        let mut inner = Vec::new();
        walk(ambient, children, args, pound, &mut inner)?;
        out.push(Piece::Tag { name: name.clone(), children: inner });
      }
    }
  }
  Ok(())
}
