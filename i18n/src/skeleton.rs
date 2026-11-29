//! The pattern an `Intl.DateTimeFormat` formats in, as V8 resolves its options through ICU's `DateTimePatternGenerator` and CLDR's `availableFormats`.
//!
//! [`Generator`] is ICU4C's `DateTimePatternGenerator` (`dtptngen.cpp`) over the records `zone.rs` describes: UTS 35's skeleton matching with its field types, distances, field length adjustment, append items and date and time glue. [`Data::date_pattern`] is the part of V8's `JSDateTimeFormat` that builds a skeleton from the options and applies `hour12` and `hourCycle`.

use std::collections::HashSet;

use crate::data::fields;
use crate::Data;

/// The options of an `Intl.DateTimeFormat` that choose its pattern, as ECMA-402 names them and their values.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DateOptions<'a> {
  pub weekday: Option<&'a str>,
  pub era: Option<&'a str>,
  pub year: Option<&'a str>,
  pub month: Option<&'a str>,
  pub day: Option<&'a str>,
  pub hour: Option<&'a str>,
  pub minute: Option<&'a str>,
  pub second: Option<&'a str>,
  pub fractional_second_digits: Option<u8>,
  pub time_zone_name: Option<&'a str>,
  pub hour12: Option<bool>,
  pub hour_cycle: Option<&'a str>,
  pub date_style: Option<&'a str>,
  pub time_style: Option<&'a str>,
}

/// Why [`Data::date_pattern`] gives no pattern.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DateOptionsError {
  /// An option given a value ECMA-402 does not list for it, as `RangeError` reports it.
  Value { option: &'static str, value: String },
  /// A field option beside `dateStyle` or `timeStyle`, which `Intl.DateTimeFormat` refuses with a `TypeError`.
  FieldWithStyle(&'static str),
  /// A locale whose calendar this crate holds no patterns for, named by a `-u-ca-` keyword.
  Calendar,
}

impl std::fmt::Display for DateOptionsError {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match self {
      DateOptionsError::Value { option, value } => write!(f, "RangeError: Value {value} out of range for Intl.DateTimeFormat options property {option}"),
      DateOptionsError::FieldWithStyle(option) => write!(f, "TypeError: Can't set option {option} when dateStyle or timeStyle is used"),
      DateOptionsError::Calendar => write!(f, "a calendar other than the Gregorian, the Persian or the Buddhist"),
    }
  }
}

impl std::error::Error for DateOptionsError {}

const FIELDS: usize = 16;
const ERA: usize = 0;
const YEAR: usize = 1;
const QUARTER: usize = 2;
const MONTH: usize = 3;
const WEEK_OF_YEAR: usize = 4;
const WEEK_OF_MONTH: usize = 5;
const WEEKDAY: usize = 6;
const DAY_OF_YEAR: usize = 7;
const DAY_OF_WEEK_IN_MONTH: usize = 8;
const DAY: usize = 9;
const DAY_PERIOD: usize = 10;
const HOUR: usize = 11;
const MINUTE: usize = 12;
const SECOND: usize = 13;
const FRACTION: usize = 14;
const ZONE: usize = 15;
const DATE_MASK: u32 = (1 << 10) - 1;
const TIME_MASK: u32 = ((1 << FIELDS) - 1) & !DATE_MASK;
const SECOND_AND_FRACTION: u32 = (1 << SECOND) | (1 << FRACTION);

const NUMERIC: i32 = 0x100;
const NARROW: i32 = -0x101;
const SHORTER: i32 = -0x102;
const SHORT: i32 = -0x103;
const LONG: i32 = -0x104;
const DELTA: i32 = 0x10;
const EXTRA_FIELD: i32 = 0x10000;
const MISSING_FIELD: i32 = 0x1000;

/// One row of ICU's `dtTypes`: a pattern letter, its field, its type and the shortest run it covers.
struct Row {
  letter: char,
  field: usize,
  kind: i32,
  min: usize,
}

const fn row(letter: char, field: usize, kind: i32, min: usize) -> Row {
  Row { letter, field, kind, min }
}

static ROWS: &[Row] = &[
  row('G', ERA, SHORT, 1),
  row('G', ERA, LONG, 4),
  row('G', ERA, NARROW, 5),
  row('y', YEAR, NUMERIC, 1),
  row('Y', YEAR, NUMERIC + DELTA, 1),
  row('u', YEAR, NUMERIC + 2 * DELTA, 1),
  row('r', YEAR, NUMERIC + 3 * DELTA, 1),
  row('U', YEAR, SHORT, 1),
  row('U', YEAR, LONG, 4),
  row('U', YEAR, NARROW, 5),
  row('Q', QUARTER, NUMERIC, 1),
  row('Q', QUARTER, SHORT, 3),
  row('Q', QUARTER, LONG, 4),
  row('Q', QUARTER, NARROW, 5),
  row('q', QUARTER, NUMERIC + DELTA, 1),
  row('q', QUARTER, SHORT - DELTA, 3),
  row('q', QUARTER, LONG - DELTA, 4),
  row('q', QUARTER, NARROW - DELTA, 5),
  row('M', MONTH, NUMERIC, 1),
  row('M', MONTH, SHORT, 3),
  row('M', MONTH, LONG, 4),
  row('M', MONTH, NARROW, 5),
  row('L', MONTH, NUMERIC + DELTA, 1),
  row('L', MONTH, SHORT - DELTA, 3),
  row('L', MONTH, LONG - DELTA, 4),
  row('L', MONTH, NARROW - DELTA, 5),
  row('l', MONTH, NUMERIC + DELTA, 1),
  row('w', WEEK_OF_YEAR, NUMERIC, 1),
  row('W', WEEK_OF_MONTH, NUMERIC, 1),
  row('E', WEEKDAY, SHORT, 1),
  row('E', WEEKDAY, LONG, 4),
  row('E', WEEKDAY, NARROW, 5),
  row('E', WEEKDAY, SHORTER, 6),
  row('c', WEEKDAY, NUMERIC + 2 * DELTA, 1),
  row('c', WEEKDAY, SHORT - 2 * DELTA, 3),
  row('c', WEEKDAY, LONG - 2 * DELTA, 4),
  row('c', WEEKDAY, NARROW - 2 * DELTA, 5),
  row('c', WEEKDAY, SHORTER - 2 * DELTA, 6),
  row('e', WEEKDAY, NUMERIC + DELTA, 1),
  row('e', WEEKDAY, SHORT - DELTA, 3),
  row('e', WEEKDAY, LONG - DELTA, 4),
  row('e', WEEKDAY, NARROW - DELTA, 5),
  row('e', WEEKDAY, SHORTER - DELTA, 6),
  row('d', DAY, NUMERIC, 1),
  row('g', DAY, NUMERIC + DELTA, 1),
  row('D', DAY_OF_YEAR, NUMERIC, 1),
  row('F', DAY_OF_WEEK_IN_MONTH, NUMERIC, 1),
  row('a', DAY_PERIOD, SHORT, 1),
  row('a', DAY_PERIOD, LONG, 4),
  row('a', DAY_PERIOD, NARROW, 5),
  row('b', DAY_PERIOD, SHORT - DELTA, 1),
  row('b', DAY_PERIOD, LONG - DELTA, 4),
  row('b', DAY_PERIOD, NARROW - DELTA, 5),
  row('B', DAY_PERIOD, SHORT - 3 * DELTA, 1),
  row('B', DAY_PERIOD, LONG - 3 * DELTA, 4),
  row('B', DAY_PERIOD, NARROW - 3 * DELTA, 5),
  row('h', HOUR, NUMERIC + 10 * DELTA, 1),
  row('k', HOUR, NUMERIC + 11 * DELTA, 1),
  row('H', HOUR, NUMERIC + 10 * DELTA, 1),
  row('K', HOUR, NUMERIC + 11 * DELTA, 1),
  row('J', HOUR, NUMERIC + 5 * DELTA, 1),
  row('j', HOUR, NUMERIC + 6 * DELTA, 1),
  row('C', HOUR, NUMERIC + 7 * DELTA, 1),
  row('m', MINUTE, NUMERIC, 1),
  row('s', SECOND, NUMERIC, 1),
  row('A', SECOND, NUMERIC + DELTA, 1),
  row('S', FRACTION, NUMERIC, 1),
  row('v', ZONE, SHORT - 2 * DELTA, 1),
  row('v', ZONE, LONG - 2 * DELTA, 4),
  row('z', ZONE, SHORT, 1),
  row('z', ZONE, LONG, 4),
  row('Z', ZONE, NARROW - DELTA, 1),
  row('Z', ZONE, LONG - DELTA, 4),
  row('Z', ZONE, SHORT - DELTA, 5),
  row('O', ZONE, SHORT - DELTA, 1),
  row('O', ZONE, LONG - DELTA, 4),
  row('V', ZONE, SHORT - DELTA, 1),
  row('V', ZONE, LONG - DELTA, 2),
  row('V', ZONE, LONG - 1 - DELTA, 3),
  row('V', ZONE, LONG - 2 - DELTA, 4),
  row('X', ZONE, NARROW - DELTA, 1),
  row('X', ZONE, SHORT - DELTA, 2),
  row('X', ZONE, LONG - DELTA, 4),
  row('x', ZONE, NARROW - DELTA, 1),
  row('x', ZONE, SHORT - DELTA, 2),
  row('x', ZONE, LONG - DELTA, 4),
];

/// The row ICU's `FormatParser::getCanonicalIndex` gives a run of `len` of `letter`: the last of the letter's rows whose minimum it reaches.
fn canonical(letter: char, len: usize) -> Option<&'static Row> {
  let mut best = None;
  for (i, at) in ROWS.iter().enumerate() {
    if at.letter != letter {
      continue;
    }
    best = Some(at);
    match ROWS.get(i + 1) {
      Some(next) if next.letter == letter && next.min <= len => continue,
      _ => return best,
    }
  }
  best
}

/// A piece of a pattern: literal text as written with its quotes kept or a run of one letter.
#[derive(Clone, Debug)]
enum Item {
  Text(String),
  Field(char, usize),
}

fn items(pattern: &str) -> Vec<Item> {
  let mut out = Vec::new();
  let mut text = String::new();
  let mut chars = pattern.chars().peekable();
  while let Some(c) = chars.next() {
    if c == '\'' {
      text.push('\'');
      while let Some(q) = chars.next() {
        text.push(q);
        if q == '\'' {
          if chars.peek() == Some(&'\'') {
            text.push('\'');
            chars.next();
            continue;
          }
          break;
        }
      }
      continue;
    }
    if c.is_ascii_alphabetic() {
      if !text.is_empty() {
        out.push(Item::Text(std::mem::take(&mut text)));
      }
      let mut n = 1;
      while chars.peek() == Some(&c) {
        chars.next();
        n += 1;
      }
      out.push(Item::Field(c, n));
      continue;
    }
    text.push(c);
  }
  if !text.is_empty() {
    out.push(Item::Text(text));
  }
  out
}

fn written(items: &[Item]) -> String {
  let mut out = String::new();
  for item in items {
    match item {
      Item::Text(t) => out.push_str(t),
      Item::Field(c, n) => out.extend(std::iter::repeat_n(*c, *n)),
    }
  }
  out
}

/// ICU's `PtnSkeleton`: each field's type, the letters it was written with and the canonical letters of its row.
#[derive(Clone, Debug, Default, PartialEq)]
struct Skeleton {
  kind: [i32; FIELDS],
  original: [Option<(char, usize)>; FIELDS],
  base: [Option<(char, usize)>; FIELDS],
}

impl Skeleton {
  /// ICU's `DateTimeMatcher::set`. A 12-hour hour without a day period gains `a`; a 24-hour hour drops one.
  fn of(pattern: &str) -> Skeleton {
    let mut s = Skeleton::default();
    for item in items(pattern) {
      let Item::Field(c, n) = item else { continue };
      let Some(at) = canonical(c, n) else { continue };
      s.original[at.field] = Some((c, n));
      s.base[at.field] = Some((at.letter, at.min));
      s.kind[at.field] = if at.kind > 0 { at.kind + n as i32 } else { at.kind };
    }
    if let Some((hour, _)) = s.original[HOUR] {
      if hour == 'h' || hour == 'K' {
        if s.original[DAY_PERIOD].is_none() {
          s.original[DAY_PERIOD] = Some(('a', 1));
          s.base[DAY_PERIOD] = Some(('a', 1));
          s.kind[DAY_PERIOD] = SHORT;
        }
      } else if s.original[DAY_PERIOD].is_some() {
        s.original[DAY_PERIOD] = None;
        s.base[DAY_PERIOD] = None;
        s.kind[DAY_PERIOD] = 0;
      }
    }
    s
  }

  fn base_pattern(&self) -> String {
    self.base.iter().flatten().map(|(c, n)| std::iter::repeat_n(*c, *n).collect::<String>()).collect()
  }

  fn mask(&self) -> u32 {
    (0..FIELDS).filter(|i| self.kind[*i] != 0).fold(0, |m, i| m | 1 << i)
  }

  /// ICU's `DateTimeMatcher::getDistance` from this request to `other` over the fields `include` holds, with the fields `other` lacks and the fields it has beyond them.
  fn distance(&self, other: &Skeleton, include: u32) -> (i32, u32, u32) {
    let (mut distance, mut missing, mut extra) = (0, 0, 0);
    for i in 0..FIELDS {
      let mine = if include & (1 << i) == 0 { 0 } else { self.kind[i] };
      let theirs = other.kind[i];
      if mine == theirs {
        continue;
      }
      if mine == 0 {
        distance += EXTRA_FIELD;
        extra |= 1 << i;
      } else if theirs == 0 {
        distance += MISSING_FIELD;
        missing |= 1 << i;
      } else {
        distance += (mine - theirs).abs();
      }
    }
    (distance, missing, extra)
  }
}

struct Entry {
  skeleton: Skeleton,
  base: String,
  pattern: String,
  specified: bool,
}

/// ICU's `DateTimePatternGenerator` for one locale and calendar.
struct Generator {
  /// The patterns by the first letter of their base skeleton, `A` to `Z` then `a` to `z`, each in the order they were added.
  buckets: Vec<Vec<Entry>>,
  hour: char,
  append: [&'static str; FIELDS],
  names: [&'static str; FIELDS],
  glue: [&'static str; 4],
}

fn bucket(base: &str) -> usize {
  match base.chars().next() {
    Some(c @ 'A'..='Z') => c as usize - 'A' as usize,
    Some(c @ 'a'..='z') => 26 + c as usize - 'a' as usize,
    _ => 0,
  }
}

impl Generator {
  /// ICU's `addPatternWithSkeleton`. A pattern added without a skeleton is not added when one with its base is held; an `availableFormats` entry replaces one added without a skeleton.
  fn add(&mut self, pattern: &str, skeleton: Option<&str>) {
    let specified = skeleton.is_some();
    let parsed = Skeleton::of(skeleton.unwrap_or(pattern));
    let base = parsed.base_pattern();
    let at = bucket(&base);
    if !specified && self.buckets[at].iter().any(|e| e.base == base) {
      return;
    }
    if let Some(held) = self.buckets[at].iter_mut().find(|e| e.base == base && e.skeleton.kind == parsed.kind) {
      if !specified || held.specified {
        return;
      }
      held.pattern = pattern.to_owned();
      held.specified = true;
      held.skeleton = parsed;
      return;
    }
    self.buckets[at].push(Entry { skeleton: parsed, base, pattern: pattern.to_owned(), specified });
  }

  /// ICU's `hackTimes`: the minutes and seconds of the short time pattern as a pattern of their own.
  fn add_minutes_and_seconds(&mut self, short_time: &str) {
    let mut out = String::new();
    let mut minutes = false;
    for item in items(short_time) {
      match item {
        Item::Text(text) if minutes => out.push_str(&text),
        Item::Text(_) => {}
        Item::Field('m', n) => {
          minutes = true;
          out.extend(std::iter::repeat_n('m', n));
        }
        Item::Field('s', n) if minutes => {
          out.extend(std::iter::repeat_n('s', n));
          self.add(&out, None);
          return;
        }
        Item::Field(c, _) if minutes || matches!(c, 'z' | 'Z' | 'v' | 'V' | 's') => return,
        Item::Field(..) => {}
      }
    }
  }

  /// ICU's `getBestRaw`: the nearest pattern to `request` over the fields `include` holds, a tie going to the one that misses more, then to the first added, with the fields it misses.
  fn best_raw(&self, request: &Skeleton, include: u32) -> Option<(&Entry, u32)> {
    let mut best: Option<(&Entry, u32)> = None;
    let (mut best_distance, mut best_missing) = (i32::MAX, -1i64);
    for entry in self.buckets.iter().flatten() {
      let (distance, missing, _) = request.distance(&entry.skeleton, include);
      if distance < best_distance || (distance == best_distance && best_missing < i64::from(missing)) {
        best_distance = distance;
        best_missing = i64::from(missing);
        best = Some((entry, missing));
        if distance == 0 {
          break;
        }
      }
    }
    best
  }

  /// ICU's `adjustFieldTypes` with `UDATPG_MATCH_HOUR_FIELD_LENGTH`: each field of `pattern` the request holds takes the request's length, unless the pattern came with a skeleton that already gave that length or that differs in being numeric. Minutes and seconds keep the pattern's length. `fraction` puts the request's fractional seconds after the seconds.
  fn adjust(&self, pattern: &str, specified: Option<&Skeleton>, request: &Skeleton, fraction: bool) -> String {
    let mut out = Vec::new();
    for item in items(pattern) {
      let Item::Field(c, n) = item else {
        out.push(item);
        continue;
      };
      let Some(at) = canonical(c, n) else {
        out.push(Item::Field(c, n));
        continue;
      };
      let field = at.field;
      if fraction && field == SECOND {
        out.push(Item::Field(c, n));
        out.push(Item::Text(".".to_owned()));
        out.push(Item::Field('S', request.original[FRACTION].map_or(1, |(_, n)| n)));
        continue;
      }
      let Some((asked, mut asked_len)) = request.original[field] else {
        out.push(Item::Field(c, n));
        continue;
      };
      if asked == 'E' && asked_len < 3 {
        asked_len = 3;
      }
      let mut len = asked_len;
      if field == MINUTE || field == SECOND {
        len = n;
      } else if let Some(skeleton) = specified.filter(|_| asked != 'c' && asked != 'e') {
        let given = skeleton.original[field].map_or(0, |(_, n)| n);
        if given == asked_len || (at.kind > 0) != (skeleton.kind[field] > 0) {
          len = n;
        }
      }
      let mut letter = if field != HOUR && field != MONTH && field != WEEKDAY && (field != YEAR || asked == 'Y') { asked } else { c };
      if letter == 'E' && len < 3 {
        letter = 'e';
      }
      if field == HOUR {
        letter = match (asked, self.hour) {
          (asked, hour) if asked == hour => hour,
          ('h', 'K') => 'K',
          ('H', 'k') => 'k',
          ('k', 'H') => 'H',
          ('K', 'h') => 'h',
          _ => letter,
        };
      }
      out.push(Item::Field(letter, len));
    }
    written(&out)
  }

  /// ICU's `getBestAppending`: the nearest pattern to the fields `fields` holds, the fields it misses appended by the locale's `appendItems`.
  fn best_appending(&self, request: &Skeleton, fields: u32) -> String {
    if fields == 0 {
      return String::new();
    }
    let Some((entry, mut missing)) = self.best_raw(request, fields) else { return String::new() };
    let specified = entry.specified.then_some(&entry.skeleton);
    let mut result = self.adjust(&entry.pattern, specified, request, false);
    let mut last = 0;
    while missing != 0 && missing != last {
      if missing & SECOND_AND_FRACTION == 1 << FRACTION && fields & SECOND_AND_FRACTION == SECOND_AND_FRACTION {
        result = self.adjust(&result, specified, request, true);
        missing &= !(1 << FRACTION);
        continue;
      }
      let starting = missing;
      let Some((next, still)) = self.best_raw(request, missing) else { break };
      let found = self.adjust(&next.pattern, next.specified.then_some(&next.skeleton), request, false);
      missing = still;
      let top = (31 - (starting & !missing).leading_zeros()) as usize;
      if let Some(append) = self.append.get(top).filter(|a| !a.is_empty()) {
        result = append.replace("{0}", &result).replace("{1}", &found).replace("{2}", &format!("'{}'", self.names[top]));
      }
      last = missing;
    }
    result
  }

  /// ICU's `getBestPattern(skeleton, UDATPG_MATCH_HOUR_FIELD_LENGTH)`: `j` is the locale's hour, one pattern holding every field when there is one, else a date and a time joined by the glue the month and the weekday choose.
  fn best(&self, skeleton: &str) -> String {
    let mut mapped = String::new();
    let mut letters = skeleton.chars().peekable();
    while let Some(c) = letters.next() {
      if c != 'j' {
        mapped.push(c);
        continue;
      }
      let mut extra = 0;
      while letters.peek() == Some(&'j') {
        letters.next();
        extra += 1;
      }
      if self.hour == 'h' || self.hour == 'K' {
        let period = if extra < 2 { 1 } else { 3 + (extra >> 1) };
        mapped.extend(std::iter::repeat_n('a', period));
      }
      mapped.extend(std::iter::repeat_n(self.hour, 1 + (extra & 1)));
    }
    let request = Skeleton::of(&mapped);
    if let Some((entry, missing)) = self.best_raw(&request, u32::MAX) {
      let (_, _, extra) = request.distance(&entry.skeleton, u32::MAX);
      if missing == 0 && extra == 0 {
        return self.adjust(&entry.pattern, entry.specified.then_some(&entry.skeleton), &request, false);
      }
    }
    let needed = request.mask();
    let date = self.best_appending(&request, needed & DATE_MASK);
    let time = self.best_appending(&request, needed & TIME_MASK);
    if date.is_empty() || time.is_empty() {
      return date + &time;
    }
    let month = request.base[MONTH].map_or(0, |(_, n)| n);
    let style = match month {
      4 if request.base[WEEKDAY].is_some() => 0,
      4 => 1,
      3 => 2,
      _ => 3,
    };
    self.glue[style].replace("{1}", "\u{1}").replace("{0}", &time).replace('\u{1}', &date)
  }
}

/// The value of an option that must be one of `allowed`.
fn listed<'a>(option: &'static str, value: Option<&'a str>, allowed: &[&str]) -> Result<Option<&'a str>, DateOptionsError> {
  match value {
    Some(v) if !allowed.contains(&v) => Err(DateOptionsError::Value { option, value: v.to_owned() }),
    other => Ok(other),
  }
}

/// V8's `ReplaceHourCycleInPattern`: every hour field written with `hour`, a space put before one that directly follows the day.
fn with_hour(pattern: &str, hour: char) -> String {
  let mut replaced: Vec<Item> = Vec::new();
  for item in items(pattern) {
    match item {
      Item::Field('h' | 'H' | 'k' | 'K', n) => {
        if matches!(replaced.last(), Some(Item::Field('d', _))) {
          replaced.push(Item::Text(" ".to_owned()));
        }
        replaced.push(Item::Field(hour, n));
      }
      other => replaced.push(other),
    }
  }
  written(&replaced)
}

/// V8's `ReplaceSkeleton` over a style pattern's own fields: the day period dropped, the hour written with `hour`.
fn restyled(pattern: &str, hour: char) -> String {
  let mut out = String::new();
  for item in items(pattern) {
    if let Item::Field(c, n) = item {
      match c {
        'a' | 'b' | 'B' => {}
        'h' | 'H' | 'k' | 'K' => out.extend(std::iter::repeat_n(hour, n)),
        other => out.extend(std::iter::repeat_n(other, n)),
      }
    }
  }
  out
}

impl Data {
  fn generator(&self, tag: &str) -> Result<Generator, DateOptionsError> {
    let calendar = self.calendar(tag).ok_or(DateOptionsError::Calendar)?.name();
    let chain = self.locale_chain(tag);
    let mut available: Vec<(&'static str, &'static str)> = Vec::new();
    for locale in chain.iter().rev() {
      let Some(record) = self.get(&["zA", locale, calendar]) else { continue };
      let parts: Vec<&'static str> = record.split('\t').collect();
      let own: Vec<(&'static str, &'static str)> = parts.chunks(2).map(|pair| (pair[0], pair.get(1).copied().unwrap_or(""))).collect();
      let named: HashSet<&str> = own.iter().map(|(skeleton, _)| *skeleton).collect();
      available.retain(|(skeleton, _)| !named.contains(skeleton));
      let mut merged: Vec<(&'static str, &'static str)> = own.into_iter().filter(|(_, pattern)| !pattern.is_empty()).collect();
      merged.append(&mut available);
      available = merged;
    }
    let styles: [&'static str; 8] = chain.iter().find_map(|locale| self.get(&["zB", locale, calendar])).map_or([""; 8], fields);
    let glue: [&'static str; 4] = self.first_record(&chain, "zW").map_or(["{1} {0}"; 4], fields);
    let append: [&'static str; 32] = self.first_record(&chain, "zX").map_or([""; 32], fields);
    let hour = match self.hour_cycle(tag) {
      "h11" => 'K',
      "h23" => 'H',
      "h24" => 'k',
      _ => 'h',
    };
    let mut generator = Generator { buckets: (0..52).map(|_| Vec::new()).collect(), hour, append: std::array::from_fn(|i| append[i]), names: std::array::from_fn(|i| append[i + 16]), glue };
    for letter in ['G', 'y', 'Q', 'M', 'w', 'W', 'E', 'D', 'F', 'd', 'a', 'H', 'm', 's', 'S', 'v'] {
      generator.add(&letter.to_string(), None);
    }
    for style in 0..4 {
      for pattern in [styles[style], styles[style + 4]] {
        if !pattern.is_empty() {
          generator.add(pattern, None);
        }
      }
    }
    if !styles[7].is_empty() {
      generator.add_minutes_and_seconds(styles[7]);
    }
    for (skeleton, pattern) in available {
      generator.add(pattern, Some(skeleton));
    }
    Ok(generator)
  }

  fn first_record(&self, chain: &[&'static str], kind: &str) -> Option<&'static str> {
    chain.iter().find_map(|locale| self.get(&[kind, locale]))
  }

  /// The pattern ICU's `DateTimePatternGenerator::getBestPattern` answers for `skeleton` in `tag`'s [`calendar`](Data::calendar), the hour's length matched to the skeleton's, as V8 asks for it. `j` is the locale's hour.
  pub fn best_pattern(&self, tag: &str, skeleton: &str) -> Result<String, DateOptionsError> {
    Ok(self.generator(tag)?.best(skeleton))
  }

  /// The CLDR pattern `new Intl.DateTimeFormat(tag, options)` formats in, as V8 resolves it: a `dateStyle` or `timeStyle` is the locale's own pattern for it, a date and a time style joined by the date style's `atTime` glue; field options are a skeleton V8 builds and [`best_pattern`](Data::best_pattern) matches. No field and no style is a numeric year, month and day. `hour12` and `hourCycle` choose the hour field. A style given one is matched again from its own skeleton. Fractional seconds are written `s.SSS`, the decimal separator left to the formatter.
  pub fn date_pattern(&self, tag: &str, options: &DateOptions) -> Result<String, DateOptionsError> {
    const TEXT: &[&str] = &["narrow", "short", "long"];
    const NUMBER: &[&str] = &["numeric", "2-digit"];
    const STYLES: &[&str] = &["full", "long", "medium", "short"];
    let weekday = listed("weekday", options.weekday, TEXT)?;
    let era = listed("era", options.era, TEXT)?;
    let year = listed("year", options.year, NUMBER)?;
    let month = listed("month", options.month, &["numeric", "2-digit", "narrow", "short", "long"])?;
    let day = listed("day", options.day, NUMBER)?;
    let hour = listed("hour", options.hour, NUMBER)?;
    let minute = listed("minute", options.minute, NUMBER)?;
    let second = listed("second", options.second, NUMBER)?;
    if let Some(digits) = options.fractional_second_digits.filter(|d| !(1..=3).contains(d)) {
      return Err(DateOptionsError::Value { option: "fractionalSecondDigits", value: digits.to_string() });
    }
    let zone = listed("timeZoneName", options.time_zone_name, &["short", "long", "shortOffset", "longOffset", "shortGeneric", "longGeneric"])?;
    let cycle = listed("hourCycle", options.hour_cycle, &["h11", "h12", "h23", "h24"])?;
    let date_style = listed("dateStyle", options.date_style, STYLES)?;
    let time_style = listed("timeStyle", options.time_style, STYLES)?;
    let generator = self.generator(tag)?;
    let given = |hour_cycle: Option<&str>| match (options.hour12, hour_cycle) {
      (Some(true), _) => Some(if generator.hour == 'K' { 'K' } else { 'h' }),
      (Some(false), _) => Some(if generator.hour == 'k' { 'k' } else { 'H' }),
      (None, Some("h11")) => Some('K'),
      (None, Some("h12")) => Some('h'),
      (None, Some("h23")) => Some('H'),
      (None, Some(_)) => Some('k'),
      (None, None) => None,
    };
    if date_style.is_some() || time_style.is_some() {
      let named = [("weekday", weekday), ("era", era), ("year", year), ("month", month), ("day", day), ("hour", hour), ("minute", minute), ("second", second), ("timeZoneName", zone)];
      if let Some((option, _)) = named.iter().find(|(_, v)| v.is_some()) {
        return Err(DateOptionsError::FieldWithStyle(option));
      }
      if options.fractional_second_digits.is_some() {
        return Err(DateOptionsError::FieldWithStyle("fractionalSecondDigits"));
      }
      let calendar = self.calendar(tag).ok_or(DateOptionsError::Calendar)?.name();
      let chain = self.locale_chain(tag);
      let styles: [&'static str; 8] = chain.iter().find_map(|locale| self.get(&["zB", locale, calendar])).map_or([""; 8], fields);
      let at = |style: &str| STYLES.iter().position(|s| *s == style).unwrap_or(3);
      let pattern = match (date_style, time_style) {
        (Some(d), Some(t)) => generator.glue[at(d)].replace("{1}", "\u{1}").replace("{0}", styles[4 + at(t)]).replace('\u{1}', styles[at(d)]),
        (Some(d), None) => styles[at(d)].to_owned(),
        (None, Some(t)) => styles[4 + at(t)].to_owned(),
        (None, None) => unreachable!(),
      };
      return Ok(match given(cycle).filter(|_| time_style.is_some()) {
        Some(hour) => with_hour(&generator.best(&restyled(&pattern, hour)), hour),
        None => pattern,
      });
    }
    let hour_letter = hour.and(given(cycle));
    let mut skeleton = String::new();
    let text = |value: &str, letter: char| std::iter::repeat_n(letter, match value { "short" => 1, "long" => 4, _ => 5 }).collect::<String>();
    let any_field = weekday.is_some() || era.is_some() || year.is_some() || month.is_some() || day.is_some() || hour.is_some() || minute.is_some() || second.is_some() || options.fractional_second_digits.is_some();
    let (year, month, day) = if any_field { (year, month, day) } else { (Some("numeric"), Some("numeric"), Some("numeric")) };
    if let Some(v) = weekday {
      skeleton += &text(v, 'E');
    }
    if let Some(v) = era {
      skeleton += &text(v, 'G');
    }
    if let Some(v) = year {
      skeleton += if v == "2-digit" { "yy" } else { "y" };
    }
    if let Some(v) = month {
      skeleton += match v {
        "numeric" => "M",
        "2-digit" => "MM",
        "short" => "MMM",
        "long" => "MMMM",
        _ => "MMMMM",
      };
    }
    if let Some(v) = day {
      skeleton += if v == "2-digit" { "dd" } else { "d" };
    }
    if let Some(v) = hour {
      let letter = hour_letter.unwrap_or('j');
      skeleton.push(letter);
      if v == "2-digit" {
        skeleton.push(letter);
      }
    }
    if let Some(v) = minute {
      skeleton += if v == "2-digit" { "mm" } else { "m" };
    }
    if let Some(v) = second {
      skeleton += if v == "2-digit" { "ss" } else { "s" };
    }
    if let Some(digits) = options.fractional_second_digits {
      skeleton.extend(std::iter::repeat_n('S', usize::from(digits)));
    }
    if let Some(v) = zone {
      skeleton += match v {
        "short" => "z",
        "long" => "zzzz",
        "shortOffset" => "O",
        "longOffset" => "OOOO",
        "shortGeneric" => "v",
        _ => "vvvv",
      };
    }
    let pattern = generator.best(&skeleton);
    Ok(match hour_letter {
      Some(hour) => with_hour(&pattern, hour),
      None => pattern,
    })
  }
}
