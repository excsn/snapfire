//! The CLDR data the crate reads and where it comes from: the tables built into the crate or bytes the caller holds.
//!
//! `build.rs` writes the embedded tables from the text files `datagen` writes under `data/`. A key is a record's kind and what it is of, joined by tabs. A value's fields are separated by tabs.
//!
//! - `sV`: the [`crate::SCHEMA`] the records are laid out for.
//! - `cV`: the CLDR release.
//! - `cF CODE`: a currency's fraction digits, `*` for the default.
//! - `cL locale`: the ids of a locale's numbers, currency symbols and relative-time fields.
//! - `cA tag`: the locale a tag with no data of its own reads.
//! - `cN id`: number patterns and symbols: the percent pattern, the currency pattern, the `standard-alphaNextToNumber` currency pattern or nothing, the percent sign, the minus sign and the plus sign.
//! - `cS id CODE`: one currency's symbol and narrow symbol, each followed by its letters. An empty symbol means the code, an empty narrow means the symbol. The letters have bit 1 set when the symbol starts with a letter and bit 0 when it ends with one.
//! - `cR id field`: the id of one unit and width of relative time.
//! - `cr id`: the literals, `offset US text` joined by RS, then the future and past patterns, `form US pattern` joined by RS.
//! - `zV`: the CLDR release the zone names come from.
//! - `zE locale`: a locale the zone records hold, under its own name.
//! - `zK name`: the zone a name is of, as CLDR names it.
//! - `zM zone`: the metazones a zone belongs to, `metazone US from US to` joined by RS, both bounds milliseconds since 1970 UTC and empty for none.
//! - `zG metazone`: the zone whose rules stand for the metazone's.
//! - `zR region`: the calendars a region prefers, most preferred first.
//! - `zZ region`: the zones a region holds.
//! - `zP`, `zD`, `zF`, `zY`, `zJ`, `zO`, `zH`, `zT`, `zW` and `zX` `locale`, `zN`, `zS` and `zC` `locale key`, `zA` and `zB` `locale calendar` and `zU locale width unit plural`: the records `zone.rs` describes under the same letters.
//! - `nV`: the CLDR release the display names come from.
//! - `nQ locale` and `nL`, `nR`, `nS`, `nC`, `nK` and `nF` `locale code`: the records `names.rs` describes under the same letters.

use std::collections::BTreeSet;

use crate::table::Table;
use crate::Error;

/// CLDR data to format from. [`Data::embedded`] is what the crate's own functions read. [`Data::from_static`] reads what [`Data::trimmed`] wrote.
#[derive(Clone, Copy)]
pub struct Data {
  core: Table<'static>,
  names: Option<Table<'static>>,
}

impl std::fmt::Debug for Data {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("Data").field("cldr", &self.cldr_version()).field("display_names", &self.has_display_names()).finish()
  }
}

/// A value's fields, an absent one empty.
pub(crate) fn fields<const N: usize>(value: &'static str) -> [&'static str; N] {
  let mut out = [""; N];
  let mut rest = value;
  for slot in &mut out {
    match rest.as_bytes().iter().position(|byte| *byte == b'\t') {
      Some(at) => {
        *slot = &rest[..at];
        rest = &rest[at + 1..];
      }
      None => {
        *slot = rest;
        break;
      }
    }
  }
  out
}

pub(crate) struct Numbers {
  pub percent: &'static str,
  pub currency: &'static str,
  pub currency_alpha: Option<&'static str>,
  pub percent_sign: &'static str,
  pub minus: &'static str,
  pub plus: &'static str,
}

const LOCALE_KINDS: [&str; 25] = ["cL", "zE", "zP", "zD", "zF", "zY", "zJ", "zO", "zH", "zT", "zN", "zS", "zC", "zU", "zA", "zB", "zW", "zX", "nQ", "nL", "nR", "nS", "nC", "nK", "nF"];

impl Data {
  /// The data built into the crate, every locale of the CLDR release.
  #[cfg(feature = "embedded")]
  pub fn embedded() -> Data {
    static DATA: std::sync::OnceLock<Data> = std::sync::OnceLock::new();
    *DATA.get_or_init(|| {
      let core = Table::open(include_bytes!(concat!(env!("OUT_DIR"), "/core.table"))).expect("snapfire_i18n data: the embedded table is not one");
      #[cfg(feature = "display_names")]
      let names = Table::open(include_bytes!(concat!(env!("OUT_DIR"), "/names.table")));
      #[cfg(not(feature = "display_names"))]
      let names = None;
      Data { core, names }
    })
  }

  /// The data `bytes` hold, as [`Data::trimmed`] wrote them. Data laid out for another [`crate::SCHEMA`] is refused.
  pub fn from_static(bytes: &'static [u8]) -> Result<Data, Error> {
    let table = Self::opened(bytes)?;
    Ok(Data { core: table, names: table.get(&["nV"]).map(|_| table) })
  }

  /// Whether `bytes` are data [`Data::from_static`] reads: a table [`Data::trimmed`] wrote, laid out for this [`crate::SCHEMA`]. The records are not read.
  pub fn check(bytes: &[u8]) -> Result<(), Error> {
    Self::opened(bytes).map(|_| ())
  }

  fn opened(bytes: &[u8]) -> Result<Table<'_>, Error> {
    let table = Table::open(bytes).ok_or(Error::NotData)?;
    table.get(&["cV"]).ok_or(Error::NotData)?;
    let schema = table.get(&["sV"]);
    if schema != Some(crate::SCHEMA.to_string().as_str()) {
      return Err(Error::Schema(schema.map(str::to_owned)));
    }
    Ok(table)
  }

  /// The CLDR release the data was generated from.
  pub fn cldr_version(&self) -> &'static str {
    self.get(&["cV"]).unwrap_or("")
  }

  /// A hash of the records the data holds, which changes when a build of the crate changes any of them under the same CLDR release.
  pub fn digest(&self) -> u64 {
    match self.names {
      Some(names) if !names.is(&self.core) => self.core.digest().rotate_left(1) ^ names.digest(),
      _ => self.core.digest(),
    }
  }

  /// Whether the data holds the display names.
  pub fn has_display_names(&self) -> bool {
    self.names.is_some()
  }

  pub(crate) fn get(&self, parts: &[&str]) -> Option<&'static str> {
    self.core.get(parts)
  }

  pub(crate) fn name(&self, parts: &[&str]) -> Option<&'static str> {
    self.names?.get(parts)
  }

  pub(crate) fn numbers(&self, id: &str) -> Numbers {
    let [percent, currency, alpha, percent_sign, minus, plus] = fields(self.get(&["cN", id]).unwrap_or("#,##0%\t¤\u{a0}#,##0.00\t\t%\t-\t+"));
    Numbers { percent, currency, currency_alpha: (!alpha.is_empty()).then_some(alpha), percent_sign, minus, plus }
  }

  /// The bytes of data that formats `locales` as this data does and holds no other locale's records. Each locale keeps the locales it falls back to. [`Data::from_static`] reads the bytes.
  pub fn trimmed(&self, locales: &[&str]) -> Vec<u8> {
    let mut kept: BTreeSet<String> = BTreeSet::new();
    let mut ids: BTreeSet<(&str, &'static str)> = BTreeSet::new();
    for tag in locales.iter().copied().chain(["und"]) {
      kept.extend(self.locale_chain(tag).into_iter().map(str::to_owned));
      for name in crate::locale::candidates(tag) {
        kept.extend(self.get(&["cA", &name]).map(str::to_owned));
        kept.insert(name);
      }
    }
    for name in &kept {
      let [numbers, symbols, relative] = fields(self.get(&["cL", name]).unwrap_or(""));
      ids.extend([("cN", numbers), ("cS", symbols), ("cR", relative)]);
    }
    let relative: BTreeSet<&'static str> = self.core.records().filter(|(key, _)| key.split('\t').next() == Some("cR") && key.split('\t').nth(1).is_some_and(|id| ids.contains(&("cR", id)))).map(|(_, id)| id).collect();
    let keeps = |key: &str| {
      let mut parts = key.split('\t');
      let (kind, of) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
      match kind {
        "cN" | "cS" | "cR" => ids.contains(&(kind, of)),
        "cr" => relative.contains(of),
        kind if LOCALE_KINDS.contains(&kind) => kept.contains(of),
        _ => true,
      }
    };
    let names = self.names.filter(|names| !names.is(&self.core));
    let records = self.core.records().chain(names.into_iter().flat_map(|names| names.records())).filter(|(key, _)| keeps(key));
    crate::table::write(records).expect("snapfire_i18n data: records read from a table fit one")
  }
}

#[cfg(all(test, feature = "display_names"))]
mod tests {
  use std::collections::BTreeMap;

  use super::Data;
  use crate::SCHEMA;

  /// Each record kind with the parts of its key and the fields of its value, `None` where the count varies between records.
  const LAYOUT: &[(&str, usize, Option<usize>)] = &[
    ("cA", 2, Some(1)),
    ("cF", 2, Some(1)),
    ("cL", 2, Some(3)),
    ("cN", 2, Some(6)),
    ("cR", 3, Some(1)),
    ("cS", 3, Some(4)),
    ("cV", 1, Some(1)),
    ("cr", 2, Some(3)),
    ("nC", 3, Some(1)),
    ("nF", 3, Some(1)),
    ("nK", 3, Some(1)),
    ("nL", 3, Some(1)),
    ("nQ", 2, Some(2)),
    ("nR", 3, Some(1)),
    ("nS", 3, Some(1)),
    ("nV", 1, Some(1)),
    ("sV", 1, Some(1)),
    ("zA", 3, None),
    ("zB", 3, Some(8)),
    ("zC", 3, Some(7)),
    ("zD", 2, Some(2)),
    ("zE", 2, Some(1)),
    ("zF", 2, Some(3)),
    ("zG", 2, Some(1)),
    ("zH", 2, Some(2)),
    ("zJ", 2, Some(4)),
    ("zK", 2, Some(1)),
    ("zM", 2, Some(1)),
    ("zN", 3, Some(2)),
    ("zO", 2, Some(4)),
    ("zP", 2, Some(1)),
    ("zR", 2, None),
    ("zS", 3, Some(2)),
    ("zT", 2, Some(1)),
    ("zU", 5, Some(1)),
    ("zV", 1, Some(1)),
    ("zW", 2, Some(4)),
    ("zX", 2, Some(32)),
    ("zY", 2, Some(2)),
    ("zZ", 2, None),
  ];

  #[test]
  fn the_record_layout_is_the_one_its_schema_names() {
    let data = Data::embedded();
    let mut layout: BTreeMap<&str, (usize, Option<usize>)> = BTreeMap::new();
    let names = data.names.filter(|names| !names.is(&data.core));
    for (key, value) in data.core.records().chain(names.into_iter().flat_map(|names| names.records())) {
      let kind = key.split('\t').next().unwrap_or("");
      let (parts, fields) = (key.split('\t').count(), value.split('\t').count());
      layout.entry(kind).and_modify(|held| held.1 = held.1.filter(|count| *count == fields)).or_insert((parts, Some(fields)));
    }
    let found: Vec<(&str, usize, Option<usize>)> = layout.into_iter().map(|(kind, (parts, fields))| (kind, parts, fields)).collect();
    assert_eq!((SCHEMA, found.as_slice()), (1, LAYOUT), "a change to the record layout raises SCHEMA and pins the new layout here");
  }
}
