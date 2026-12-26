//! A JSON Schema's validation keywords as a field's limits and what holds a value against them.

use serde_json::{Map, Value as Json};
use snapfire_fsr_core::record::{Bound, Finite, Limits, TextFormat};
use snapfire_fsr_core::Value;

/// The flags a `pattern` compiles with. JSON Schema reads a pattern as Unicode.
const PATTERN_FLAGS: &str = "u";

fn count(schema: &Map<String, Json>, key: &str) -> Result<Option<u64>, String> {
  match schema.get(key) {
    None => Ok(None),
    Some(value) => match value.as_u64().or_else(|| value.as_f64().filter(|f| *f >= 0.0 && f.fract() == 0.0).map(|f| f as u64)) {
      Some(n) => Ok(Some(n)),
      None => Err(format!("`{key}` must be a whole number that is not negative")),
    },
  }
}

fn number(schema: &Map<String, Json>, key: &str) -> Result<Option<Finite>, String> {
  match schema.get(key) {
    None | Some(Json::Bool(_)) => Ok(None),
    Some(value) => match value.as_f64().and_then(Finite::new) {
      Some(n) => Ok(Some(n)),
      None => Err(format!("`{key}` must be a number")),
    },
  }
}

/// One end of a range from `key` and its exclusive form. Draft 4 and OpenAPI 3.0 write the exclusive form as a flag beside `key`. Later drafts write it as a number of its own, and the tighter of the two holds when both are written.
fn bound(schema: &Map<String, Json>, key: &str, exclusive_key: &str, tighter: fn(f64, f64) -> bool) -> Result<Option<Bound>, String> {
  let inclusive = number(schema, key)?;
  let flagged = schema.get(exclusive_key).and_then(Json::as_bool).unwrap_or(false);
  let exclusive = number(schema, exclusive_key)?;
  Ok(match (inclusive, exclusive) {
    (Some(value), Some(strict)) if tighter(value.get(), strict.get()) => Some(Bound { value, exclusive: false }),
    (_, Some(value)) => Some(Bound { value, exclusive: true }),
    (Some(value), None) => Some(Bound { value, exclusive: flagged }),
    (None, None) => None,
  })
}

/// The limits `schema` writes on its own value, with `items` as the limits on each item of a list. A keyword whose value is the wrong kind and a `pattern` that does not compile are refused. A `format` that is not one of [`TextFormat`]'s is left out, since JSON Schema lets a reader ignore a format it does not know.
pub(crate) fn read(schema: &Map<String, Json>, items: Option<Limits>) -> Result<Limits, String> {
  let mut limits = Limits::default();
  limits.min_length = count(schema, "minLength")?;
  limits.max_length = count(schema, "maxLength")?;
  if let Some(pattern) = schema.get("pattern") {
    let pattern = pattern.as_str().ok_or("`pattern` must be a string")?;
    snapfire_regex::compiled(pattern, PATTERN_FLAGS).map_err(|why| format!("`pattern` {pattern:?}: {why}"))?;
    limits.pattern = Some(pattern.to_owned());
  }
  limits.format = schema.get("format").and_then(Json::as_str).and_then(TextFormat::named);
  limits.minimum = bound(schema, "minimum", "exclusiveMinimum", |inclusive, exclusive| inclusive > exclusive)?;
  limits.maximum = bound(schema, "maximum", "exclusiveMaximum", |inclusive, exclusive| inclusive < exclusive)?;
  limits.multiple_of = number(schema, "multipleOf")?;
  if limits.multiple_of.is_some_and(|step| step.get() <= 0.0) {
    return Err("`multipleOf` must be more than zero".to_owned());
  }
  limits.min_items = count(schema, "minItems")?;
  limits.max_items = count(schema, "maxItems")?;
  limits.unique_items = schema.get("uniqueItems").and_then(Json::as_bool).unwrap_or(false);
  limits.items = items.filter(|items| !items.is_empty()).map(Box::new);
  Ok(limits)
}

fn as_number(value: &Value) -> Option<f64> {
  match value {
    Value::Int(i) => Some(*i as f64),
    Value::UInt(u) => Some(*u as f64),
    Value::F32(f) => Some(f64::from(*f)),
    Value::F64(f) => Some(*f),
    _ => None,
  }
}

fn shown(number: f64) -> String {
  if number.fract() == 0.0 && number.abs() < 1e15 {
    format!("{}", number as i64)
  } else {
    format!("{number}")
  }
}

/// Holds `value` against `limits`: `Err` says which limit it is past. A limit about another kind of value than `value` says nothing.
pub(crate) fn check(limits: &Limits, value: &Value) -> Result<(), String> {
  match value {
    Value::Str(text) => {
      let text = text.as_str();
      if limits.min_length.is_some() || limits.max_length.is_some() {
        let length = text.chars().count() as u64;
        if let Some(least) = limits.min_length.filter(|least| length < *least) {
          return Err(format!("{length} characters, under `minLength` {least}"));
        }
        if let Some(most) = limits.max_length.filter(|most| length > *most) {
          return Err(format!("{length} characters, over `maxLength` {most}"));
        }
      }
      if let Some(pattern) = &limits.pattern {
        let matched = snapfire_regex::compiled(pattern, PATTERN_FLAGS).and_then(|regex| regex.is_match(text)).map_err(|why| format!("`pattern` {pattern:?}: {why}"))?;
        if !matched {
          return Err(format!("no match of `pattern` {pattern:?}"));
        }
      }
      if let Some(format) = limits.format.filter(|format| !fits(*format, text)) {
        return Err(format!("not `format` {}", format.name()));
      }
    }
    Value::Seq(items) => {
      let length = items.len() as u64;
      if let Some(least) = limits.min_items.filter(|least| length < *least) {
        return Err(format!("{length} items, under `minItems` {least}"));
      }
      if let Some(most) = limits.max_items.filter(|most| length > *most) {
        return Err(format!("{length} items, over `maxItems` {most}"));
      }
      if limits.unique_items {
        for (at, item) in items.iter().enumerate() {
          if let Some(first) = items.iter().take(at).position(|earlier| earlier == item) {
            return Err(format!("items {first} and {at} are equal, against `uniqueItems`"));
          }
        }
      }
      if let Some(each) = &limits.items {
        for (at, item) in items.iter().enumerate() {
          check(each, item).map_err(|why| format!("item {at}: {why}"))?;
        }
      }
    }
    other => {
      let Some(number) = as_number(other) else { return Ok(()) };
      if let Some(least) = limits.minimum {
        let low = least.value.get();
        if number < low || (least.exclusive && number == low) {
          return Err(format!("{}, {} `{}` {}", shown(number), if least.exclusive { "not over" } else { "under" }, if least.exclusive { "exclusiveMinimum" } else { "minimum" }, shown(low)));
        }
      }
      if let Some(most) = limits.maximum {
        let high = most.value.get();
        if number > high || (most.exclusive && number == high) {
          return Err(format!("{}, {} `{}` {}", shown(number), if most.exclusive { "not under" } else { "over" }, if most.exclusive { "exclusiveMaximum" } else { "maximum" }, shown(high)));
        }
      }
      if let Some(step) = limits.multiple_of {
        let ratio = number / step.get();
        if (ratio - ratio.round()).abs() > 1e-9 * ratio.abs().max(1.0) {
          return Err(format!("{}, no multiple of `multipleOf` {}", shown(number), shown(step.get())));
        }
      }
    }
  }
  Ok(())
}

fn digits(text: &str, length: usize) -> Option<u32> {
  (text.len() == length && text.bytes().all(|b| b.is_ascii_digit())).then(|| text.parse().ok()).flatten()
}

/// `YYYY-MM-DD` naming a day the calendar has.
fn is_date(text: &str) -> bool {
  let mut parts = text.split('-');
  let (Some(year), Some(month), Some(day), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else { return false };
  let (Some(year), Some(month), Some(day)) = (digits(year, 4), digits(month, 2), digits(day, 2)) else { return false };
  let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
  let days = match month {
    1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
    4 | 6 | 9 | 11 => 30,
    2 if leap => 29,
    2 => 28,
    _ => return false,
  };
  (1..=days).contains(&day)
}

/// `hh:mm:ss`, a fraction of a second or none, then `Z` or an offset `+hh:mm`, as RFC 3339 writes a time.
fn is_time(text: &str) -> bool {
  let (clock, offset) = match text.char_indices().find(|(_, c)| matches!(c, 'Z' | 'z' | '+' | '-')) {
    Some((at, _)) => text.split_at(at),
    None => return false,
  };
  let (whole, fraction) = clock.split_once('.').map_or((clock, None), |(whole, fraction)| (whole, Some(fraction)));
  if fraction.is_some_and(|fraction| fraction.is_empty() || !fraction.bytes().all(|b| b.is_ascii_digit())) {
    return false;
  }
  let mut parts = whole.split(':');
  let (Some(hour), Some(minute), Some(second), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else { return false };
  let (Some(hour), Some(minute), Some(second)) = (digits(hour, 2), digits(minute, 2), digits(second, 2)) else { return false };
  if hour > 23 || minute > 59 || second > 60 {
    return false;
  }
  if offset.eq_ignore_ascii_case("z") {
    return true;
  }
  let Some((hours, minutes)) = offset[1..].split_once(':') else { return false };
  matches!((digits(hours, 2), digits(minutes, 2)), (Some(hours), Some(minutes)) if hours <= 23 && minutes <= 59)
}

fn is_email(text: &str) -> bool {
  let Some((local, domain)) = text.rsplit_once('@') else { return false };
  let plain = |part: &str| !part.is_empty() && !part.chars().any(|c| c.is_whitespace() || c.is_control());
  plain(local)
    && !local.contains('@')
    && !local.starts_with('.')
    && !local.ends_with('.')
    && !local.contains("..")
    && plain(domain)
    && domain.contains('.')
    && domain.split('.').all(|label| !label.is_empty() && !label.starts_with('-') && !label.ends_with('-') && label.chars().all(|c| c.is_alphanumeric() || c == '-'))
}

fn is_uri(text: &str) -> bool {
  let Some((scheme, rest)) = text.split_once(':') else { return false };
  scheme.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
    && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    && !rest.is_empty()
    && !text.chars().any(|c| c.is_whitespace() || c.is_control())
}

fn is_uuid(text: &str) -> bool {
  let groups: Vec<&str> = text.split('-').collect();
  groups.len() == 5 && groups.iter().zip([8, 4, 4, 4, 12]).all(|(group, length)| group.len() == length && group.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn fits(format: TextFormat, text: &str) -> bool {
  match format {
    TextFormat::Email => is_email(text),
    TextFormat::Uri => is_uri(text),
    TextFormat::Uuid => is_uuid(text),
    TextFormat::Date => is_date(text),
    TextFormat::DateTime => text.split_once(['T', 't']).is_some_and(|(date, time)| is_date(date) && is_time(time)),
    _ => true,
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn limits(schema: &str) -> Limits {
    let schema: Json = serde_json::from_str(schema).unwrap();
    read(schema.as_object().unwrap(), None).unwrap()
  }

  #[test]
  fn a_string_is_held_to_its_length_pattern_and_format() {
    let held = limits(r#"{ "minLength": 2, "maxLength": 4, "pattern": "^[a-z]+$" }"#);
    assert_eq!(check(&held, &Value::str("abc")), Ok(()));
    assert!(check(&held, &Value::str("a")).unwrap_err().contains("minLength"));
    assert!(check(&held, &Value::str("abcde")).unwrap_err().contains("maxLength"));
    assert!(check(&held, &Value::str("ABC")).unwrap_err().contains("pattern"));
    assert_eq!(check(&limits(r#"{ "maxLength": 2 }"#), &Value::str("é漢")), Ok(()), "a length counts characters");
    assert_eq!(check(&held, &Value::Int(7)), Ok(()), "a limit on a string says nothing of a number");

    for (format, good, bad) in [
      ("email", "a.b@example.com", "a@b"),
      ("email", "a@sub.example.com", "a b@example.com"),
      ("uri", "https://example.com/a?b=c", "example.com/a"),
      ("uuid", "123e4567-e89b-12d3-a456-426614174000", "123e4567-e89b-12d3-a456"),
      ("date", "2024-02-29", "2023-02-29"),
      ("date-time", "2026-12-25T21:44:14.5-08:00", "2026-12-25 21:44:14"),
      ("date-time", "2026-12-25T21:44:14Z", "2026-12-25T24:00:00Z"),
    ] {
      let held = limits(&format!(r#"{{ "format": "{format}" }}"#));
      assert_eq!(check(&held, &Value::str(good)), Ok(()), "{good} is {format}");
      assert!(check(&held, &Value::str(bad)).is_err(), "{bad} is not {format}");
    }
    assert!(limits(r#"{ "format": "hostname" }"#).is_empty(), "a format that is not held is left out");
  }

  #[test]
  fn a_number_is_held_to_its_range_and_step() {
    let held = limits(r#"{ "minimum": 0, "exclusiveMaximum": 10, "multipleOf": 0.5 }"#);
    assert_eq!(check(&held, &Value::Int(0)), Ok(()));
    assert_eq!(check(&held, &Value::F64(9.5)), Ok(()));
    assert!(check(&held, &Value::Int(-1)).unwrap_err().contains("minimum"));
    assert!(check(&held, &Value::Int(10)).unwrap_err().contains("exclusiveMaximum"));
    assert!(check(&held, &Value::F64(0.3)).unwrap_err().contains("multipleOf"));

    let flagged = limits(r#"{ "minimum": 0, "exclusiveMinimum": true }"#);
    assert!(check(&flagged, &Value::Int(0)).is_err(), "draft 4 writes the exclusive form as a flag");
    assert_eq!(check(&flagged, &Value::F64(0.1)), Ok(()));
  }

  #[test]
  fn a_list_is_held_to_its_count_and_each_item_to_its_own_limits() {
    let each = limits(r#"{ "maxLength": 3 }"#);
    let schema: Json = serde_json::from_str(r#"{ "minItems": 1, "maxItems": 2, "uniqueItems": true }"#).unwrap();
    let held = read(schema.as_object().unwrap(), Some(each)).unwrap();
    let list = |items: &[&str]| Value::seq(items.iter().map(|item| Value::str(*item)).collect::<Vec<_>>());
    assert_eq!(check(&held, &list(&["a", "b"])), Ok(()));
    assert!(check(&held, &list(&[])).unwrap_err().contains("minItems"));
    assert!(check(&held, &list(&["a", "b", "c"])).unwrap_err().contains("maxItems"));
    assert!(check(&held, &list(&["a", "a"])).unwrap_err().contains("uniqueItems"));
    assert!(check(&held, &list(&["long"])).unwrap_err().contains("item 0"));
  }

  #[test]
  fn a_keyword_of_the_wrong_kind_is_refused() {
    let refused = |schema: &str| {
      let schema: Json = serde_json::from_str(schema).unwrap();
      read(schema.as_object().unwrap(), None).unwrap_err()
    };
    assert!(refused(r#"{ "minLength": -1 }"#).contains("minLength"));
    assert!(refused(r#"{ "maximum": "ten" }"#).contains("maximum"));
    assert!(refused(r#"{ "pattern": "(" }"#).contains("pattern"));
    assert!(refused(r#"{ "multipleOf": 0 }"#).contains("multipleOf"));
  }
}
