//! `snapfire_i18n_datagen --zones <cldr-json> <zone.tab> <out>`: the date and time patterns (`availableFormats`, `appendItems` and `atTime` among them) and the time zone names of the `cldr-dates-full`, `cldr-cal-persian-full`, `cldr-cal-buddhist-full`, `cldr-numbers-full`, `cldr-core` and `cldr-bcp47` packages and the regions of a tz database `zone.tab`, in the line format `snapfire_i18n`'s `src/zone.rs` describes.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::path::Path;

use serde_json::Value;

use crate::{field, locales, read, str_at};

/// Milliseconds since 1970-01-01 UTC of a CLDR `YYYY-MM-DD HH:MM` or `YYYY-MM-DD HH:MM:SS` time.
fn millis(text: &str) -> Result<i64, String> {
  let bad = || format!("`{text}` is not a CLDR time");
  let (date, time) = text.split_once(' ').ok_or_else(bad)?;
  let d: Vec<i64> = date.split('-').map(|p| p.parse().map_err(|_| bad())).collect::<Result<_, _>>()?;
  let t: Vec<i64> = time.split(':').map(|p| p.parse().map_err(|_| bad())).collect::<Result<_, _>>()?;
  let [year, month, day] = d[..] else { return Err(bad()) };
  let (hour, minute, second) = match t[..] {
    [hour, minute] => (hour, minute, 0),
    [hour, minute, second] => (hour, minute, second),
    _ => return Err(bad()),
  };
  let y = if month <= 2 { year - 1 } else { year };
  let era = y.div_euclid(400);
  let yoe = y - era * 400;
  let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
  let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
  Ok((((days * 24 + hour) * 60 + minute) * 60 + second) * 1000)
}

/// Each zone under `node` by its path, with the metazone periods it lists.
fn periods(node: &Value, path: &mut Vec<String>, out: &mut Vec<String>) -> Result<(), String> {
  match node {
    Value::Array(uses) => {
      let zone = path.join("/");
      for entry in uses {
        let used = entry.get("usesMetazone").ok_or_else(|| format!("{zone}: no usesMetazone"))?;
        let metazone = str_at(used, &["_mzone"]).ok_or_else(|| format!("{zone}: no _mzone"))?;
        let from = str_at(used, &["_from"]).map(millis).transpose()?.map_or(String::new(), |ms| ms.to_string());
        let to = str_at(used, &["_to"]).map(millis).transpose()?.map_or(String::new(), |ms| ms.to_string());
        out.push(format!("M\t{zone}\t{metazone}\t{from}\t{to}"));
      }
    }
    Value::Object(children) => {
      for (name, child) in children {
        path.push(name.clone());
        periods(child, path, out)?;
        path.pop();
      }
    }
    _ => {}
  }
  Ok(())
}

/// The standard and daylight names under `node` at `width`, `long` or `short`, keyed by metazone or by zone path.
fn names(node: &Value, width: &str, path: &mut Vec<String>, out: &mut BTreeMap<String, (String, String)>) {
  let Value::Object(children) = node else { return };
  if let Some(named) = children.get(width) {
    let standard = str_at(named, &["standard"]).unwrap_or("").to_owned();
    let daylight = str_at(named, &["daylight"]).unwrap_or("").to_owned();
    if !standard.is_empty() || !daylight.is_empty() {
      out.insert(path.join("/"), (standard, daylight));
    }
  }
  for (name, child) in children {
    if name != "long" && name != "short" && child.is_object() {
      path.push(name.clone());
      names(child, width, path, out);
      path.pop();
    }
  }
}

struct Own {
  names: BTreeMap<String, (String, String)>,
  /// The short names, as resolved for the locale: one missing is blocked, as `∅∅∅` blocks it in CLDR's XML.
  short: BTreeMap<String, (String, String)>,
  formats: [String; 3],
  digits: Option<(String, String)>,
  dates: [String; 2],
  /// The `atTime` pattern a short date and a time are joined by.
  at_time: String,
  /// The Gregorian `hms` and `Hms` patterns and the abbreviated `am` and `pm` markers.
  clock: [String; 4],
  hours: [String; 4],
  /// For the Persian and the Buddhist calendars, the `yMd` and `yyyyMd` patterns, the abbreviated and narrow names of the current era and the calendar's own `hms` and `Hms` patterns and `am` and `pm` markers.
  calendars: BTreeMap<&'static str, [String; 8]>,
  /// Duration unit patterns by width, unit and plural form, and the time separator.
  units: BTreeMap<String, String>,
  /// Each calendar's `availableFormats`, skeleton and pattern, the `-alt-` and `-count-` forms left out.
  skeletons: BTreeMap<&'static str, BTreeMap<String, String>>,
  /// Each calendar's date patterns from full to short, then its time patterns from full to short.
  styles: BTreeMap<&'static str, [String; 8]>,
  /// The Gregorian `atTime` patterns from full to short, which join a date to a time in every calendar, as ICU joins them.
  glue: [String; 4],
  /// The Gregorian `appendItems` pattern of each field in ICU's field order, then each field's display name.
  append: [String; 32],
}

/// The `appendItems` key of each field in ICU's `UDateTimePatternField` order, `*` for a field CLDR appends none for.
const APPEND_KEYS: [&str; 16] = ["Era", "Year", "Quarter", "Month", "Week", "*", "Day-Of-Week", "*", "*", "Day", "*", "Hour", "Minute", "Second", "*", "Timezone"];

/// The `dateFields` key whose display name each field of [`APPEND_KEYS`] is appended under.
const FIELD_KEYS: [&str; 16] = ["era", "year", "quarter", "month", "week", "weekOfMonth", "weekday", "dayOfYear", "weekdayOfMonth", "day", "dayperiod", "hour", "minute", "second", "*", "zone"];

/// A calendar's skeletons with their patterns and its style patterns, read from its `ca-*.json`.
fn calendar_formats(at: Option<&Value>) -> (BTreeMap<String, String>, [String; 8]) {
  let mut skeletons = BTreeMap::new();
  if let Some(formats) = at.and_then(|at| at.pointer("/dateTimeFormats/availableFormats")).and_then(Value::as_object) {
    for (skeleton, pattern) in formats {
      if skeleton.contains("-alt-") || skeleton.contains("-count-") {
        continue;
      }
      if let Some(pattern) = pattern.as_str() {
        skeletons.insert(skeleton.clone(), pattern.to_owned());
      }
    }
  }
  let styles = std::array::from_fn(|i| {
    let (group, style) = (if i < 4 { "dateFormats" } else { "timeFormats" }, ["full", "long", "medium", "short"][i % 4]);
    text_at(at, &[group, style])
  });
  (skeletons, styles)
}

/// The calendars besides the Gregorian whose numeric dates are written from CLDR, with the index of the era their dates fall in.
const CALENDARS: [(&str, &str); 2] = [("persian", "0"), ("buddhist", "0")];

/// The string in `node` at `path`; the empty string when there is none.
fn text_at(node: Option<&Value>, path: &[&str]) -> String {
  node.and_then(|n| str_at(n, path)).unwrap_or("").to_owned()
}

const DURATION_UNITS: [&str; 10] = ["year", "month", "week", "day", "hour", "minute", "second", "millisecond", "microsecond", "nanosecond"];

pub(crate) fn generate(root: &Path, zone_tab: &Path) -> Result<String, String> {
  let core = root.join("cldr-core");
  let version = str_at(&read(&core.join("package.json"))?, &["version"]).ok_or("no cldr-core version")?.to_owned();
  let mut out = String::new();
  writeln!(out, "V\t{version}").unwrap();

  let zones = read(&root.join("cldr-bcp47/bcp47/timezone.json"))?;
  let keys = zones.pointer("/keyword/u/tz").and_then(Value::as_object).ok_or("no bcp47 time zones")?;
  let canonical = |key: &str| keys.get(key).and_then(|k| str_at(k, &["_alias"])).and_then(|a| a.split(' ').next()).map(str::to_owned);
  for (key, info) in keys {
    let Some(aliases) = str_at(info, &["_alias"]) else { continue };
    let names: Vec<&str> = aliases.split(' ').collect();
    let target = match str_at(info, &["_preferred"]) {
      Some(preferred) => canonical(preferred).ok_or_else(|| format!("{key}: preferred `{preferred}` has no zone"))?,
      None => names[0].to_owned(),
    };
    let rest: Vec<&str> = names.into_iter().filter(|n| *n != target).collect();
    writeln!(out, "K\t{target}\t{}", rest.join("\t")).unwrap();
  }
  let mut alias_of = HashMap::new();
  for info in keys.values() {
    let Some(aliases) = str_at(info, &["_alias"]) else { continue };
    let target = match str_at(info, &["_preferred"]) {
      Some(preferred) => canonical(preferred).unwrap_or_default(),
      None => aliases.split(' ').next().unwrap_or_default().to_owned(),
    };
    for name in aliases.split(' ') {
      alias_of.insert(name.to_owned(), target.clone());
    }
  }
  let tab = std::fs::read_to_string(zone_tab).map_err(|e| format!("read {}: {e}", zone_tab.display()))?;
  let mut regions: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
  for line in tab.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
    let f: Vec<&str> = line.split('\t').collect();
    let (Some(region), Some(zone)) = (f.first(), f.get(2)) else { return Err(format!("{}: `{line}` is not a zone line", zone_tab.display())) };
    regions.entry(region).or_default().insert(alias_of.get(*zone).cloned().unwrap_or_else(|| (*zone).to_owned()));
  }
  for (region, zones) in &regions {
    writeln!(out, "Z\t{region}\t{}", zones.iter().cloned().collect::<Vec<_>>().join("\t")).unwrap();
  }
  let preferred = read(&core.join("supplemental/calendarPreferenceData.json"))?;
  let preferred = preferred.pointer("/supplemental/calendarPreferenceData").and_then(Value::as_object).ok_or("no calendar preferences")?;
  for (region, list) in preferred {
    let names: Vec<&str> = list.as_array().ok_or("a calendar preference that is not a list")?.iter().filter_map(Value::as_str).map(|name| match name {
      "gregorian" => "gregory",
      "ethiopic-amete-alem" => "ethioaa",
      other => other,
    }).collect();
    writeln!(out, "R\t{region}\t{}", names.join("\t")).unwrap();
  }

  let meta = read(&core.join("supplemental/metaZones.json"))?;
  let mut lines = Vec::new();
  periods(meta.pointer("/supplemental/metaZones/metazoneInfo/timezone").ok_or("no metazoneInfo")?, &mut Vec::new(), &mut lines)?;
  for line in lines {
    writeln!(out, "{line}").unwrap();
  }
  for entry in meta.pointer("/supplemental/metaZones/metazones").and_then(Value::as_array).ok_or("no metazones")? {
    let Some(map) = entry.get("mapZone") else { continue };
    if str_at(map, &["_territory"]) == Some("001") {
      let (metazone, zone) = (str_at(map, &["_other"]).ok_or("mapZone without _other")?, str_at(map, &["_type"]).ok_or("mapZone without _type")?);
      writeln!(out, "G\t{metazone}\t{zone}").unwrap();
    }
  }

  let systems = read(&core.join("supplemental/numberingSystems.json"))?;
  let systems = systems.pointer("/supplemental/numberingSystems").and_then(Value::as_object).ok_or("no numbering systems")?;
  let parents = read(&core.join("supplemental/parentLocales.json"))?;
  let parents = parents.pointer("/supplemental/parentLocales/parentLocale").and_then(Value::as_object).ok_or("no parent locales")?;
  let dates = root.join("cldr-dates-full/main");
  let numbers = root.join("cldr-numbers-full/main");
  let mut own: HashMap<String, Own> = HashMap::new();
  for locale in locales(&dates)? {
    let json = read(&dates.join(&locale).join("timeZoneNames.json"))?;
    let tz = json.pointer(&format!("/main/{locale}/dates/timeZoneNames")).ok_or_else(|| format!("{locale}: no timeZoneNames"))?;
    let mut found = BTreeMap::new();
    let mut short = BTreeMap::new();
    if let Some(metazones) = tz.get("metazone") {
      names(metazones, "long", &mut Vec::new(), &mut found);
      names(metazones, "short", &mut Vec::new(), &mut short);
    }
    let mut zoned = BTreeMap::new();
    if let Some(zones) = tz.get("zone") {
      names(zones, "long", &mut Vec::new(), &mut zoned);
      names(zones, "short", &mut Vec::new(), &mut short);
    }
    found.extend(zoned);
    let format = |key: &str| str_at(tz, &[key]).unwrap_or("").to_owned();
    let calendar = read(&dates.join(&locale).join("ca-gregorian.json"))?;
    let formats = calendar.pointer(&format!("/main/{locale}/dates/calendars/gregorian/dateTimeFormats")).ok_or_else(|| format!("{locale}: no dateTimeFormats"))?;
    let glue_short = match formats.get("short") {
      Some(Value::String(glue)) => glue.clone(),
      Some(other) => str_at(other, &["_value"]).unwrap_or("").to_owned(),
      None => String::new(),
    };
    let numeric = str_at(formats, &["availableFormats", "yMd"]).unwrap_or("").to_owned();
    let gregorian = calendar.pointer(&format!("/main/{locale}/dates/calendars/gregorian"));
    let at_time = text_at(gregorian, &["dateTimeFormats-atTime", "standard", "short"]);
    let clock = [
      text_at(gregorian, &["dateTimeFormats", "availableFormats", "hms"]),
      text_at(gregorian, &["dateTimeFormats", "availableFormats", "Hms"]),
      text_at(gregorian, &["dayPeriods", "format", "abbreviated", "am"]),
      text_at(gregorian, &["dayPeriods", "format", "abbreviated", "pm"]),
    ];
    let hours = ["h", "H", "hm", "Hm"].map(|skeleton| text_at(gregorian, &["dateTimeFormats", "availableFormats", skeleton]));
    let mut skeletons = BTreeMap::new();
    let mut styles = BTreeMap::new();
    let (own_skeletons, own_styles) = calendar_formats(gregorian);
    skeletons.insert("gregorian", own_skeletons);
    styles.insert("gregorian", own_styles);
    let glue = ["full", "long", "medium", "short"].map(|style| Some(text_at(gregorian, &["dateTimeFormats-atTime", "standard", style])).filter(|g| !g.is_empty()).unwrap_or_else(|| text_at(gregorian, &["dateTimeFormats", style])));
    let fields_json = read(&dates.join(&locale).join("dateFields.json")).ok();
    let date_fields = fields_json.as_ref().and_then(|json| json.pointer(&format!("/main/{locale}/dates/fields")));
    let append = std::array::from_fn(|i| if i < 16 { text_at(gregorian, &["dateTimeFormats", "appendItems", APPEND_KEYS[i]]) } else { text_at(date_fields, &[FIELD_KEYS[i - 16], "displayName"]) });
    let mut calendars = BTreeMap::new();
    for (name, era) in CALENDARS {
      let Ok(json) = read(&root.join(format!("cldr-cal-{name}-full/main")).join(&locale).join(format!("ca-{name}.json"))) else { continue };
      let at = json.pointer(&format!("/main/{locale}/dates/calendars/{name}"));
      let (own_skeletons, own_styles) = calendar_formats(at);
      skeletons.insert(name, own_skeletons);
      styles.insert(name, own_styles);
      calendars.insert(name, [
        text_at(at, &["dateTimeFormats", "availableFormats", "yMd"]),
        text_at(at, &["dateTimeFormats", "availableFormats", "yyyyMd"]),
        text_at(at, &["eras", "eraAbbr", era]),
        text_at(at, &["eras", "eraNarrow", era]),
        text_at(at, &["dateTimeFormats", "availableFormats", "hms"]),
        text_at(at, &["dateTimeFormats", "availableFormats", "Hms"]),
        text_at(at, &["dayPeriods", "format", "abbreviated", "am"]),
        text_at(at, &["dayPeriods", "format", "abbreviated", "pm"]),
      ]);
    }
    let mut units = BTreeMap::new();
    if let Ok(json) = read(&root.join("cldr-units-full/main").join(&locale).join("units.json")) {
      if let Some(all) = json.pointer(&format!("/main/{locale}/units")) {
        for width in ["long", "short", "narrow"] {
          for unit in DURATION_UNITS {
            let Some(patterns) = all.pointer(&format!("/{width}/duration-{unit}")).and_then(Value::as_object) else { continue };
            for (key, pattern) in patterns {
              if let (Some(plural), Some(pattern)) = (key.strip_prefix("unitPattern-count-"), pattern.as_str()) {
                units.insert(format!("{width}\u{1f}{unit}\u{1f}{plural}"), pattern.to_owned());
              }
            }
          }
        }
      }
    }
    if let Some(separator) = read(&numbers.join(&locale).join("numbers.json")).ok().and_then(|n| str_at(&n, &["main", &locale, "numbers", "symbols-numberSystem-latn", "timeSeparator"]).map(str::to_owned)) {
      units.insert("timeSeparator".to_owned(), separator);
    }
    let system = read(&numbers.join(&locale).join("numbers.json")).ok().and_then(|n| str_at(&n, &["main", &locale, "numbers", "defaultNumberingSystem"]).map(str::to_owned));
    let digits = system.filter(|s| s != "latn").and_then(|s| systems.get(&s).and_then(|info| str_at(info, &["_digits"])).map(|digits| (digits.to_owned(), s)));
    own.insert(locale, Own { names: found, short, formats: [format("gmtFormat"), format("gmtZeroFormat"), format("hourFormat")], digits, dates: [numeric, glue_short], at_time, clock, hours, calendars, units, skeletons, styles, glue, append });
  }
  let parent_of = |locale: &str| -> Option<String> {
    if locale == "und" {
      return None;
    }
    let mut parent = parents.get(locale).and_then(Value::as_str).map(str::to_owned).or_else(|| locale.rfind('-').map(|at| locale[..at].to_owned())).unwrap_or_else(|| "und".to_owned());
    while parent != "und" && !own.contains_key(&parent) {
      parent = parents.get(&parent).and_then(Value::as_str).map(str::to_owned).or_else(|| parent.rfind('-').map(|at| parent[..at].to_owned())).unwrap_or_else(|| "und".to_owned());
    }
    Some(if parent == "root" { "und".to_owned() } else { parent })
  };
  let chain = |locale: &str| -> Vec<String> {
    let mut chain = vec![locale.to_owned()];
    while let Some(parent) = parent_of(chain.last().expect("a chain is never empty")) {
      chain.push(parent);
    }
    chain
  };
  let resolved_name = |locale: &str, key: &str| -> (String, String) {
    let (mut standard, mut daylight) = (String::new(), String::new());
    for l in chain(locale) {
      if let Some((s, d)) = own.get(&l).and_then(|o| o.names.get(key)) {
        if standard.is_empty() {
          standard = s.clone();
        }
        if daylight.is_empty() {
          daylight = d.clone();
        }
      }
    }
    (standard, daylight)
  };
  let resolved_short = |locale: &str, key: &str| -> (String, String) { own.get(locale).and_then(|o| o.short.get(key)).cloned().unwrap_or_default() };
  let resolved_formats = |locale: &str| -> [String; 3] {
    let mut formats: [String; 3] = Default::default();
    for l in chain(locale) {
      if let Some(o) = own.get(&l) {
        for (slot, value) in formats.iter_mut().zip(&o.formats) {
          if slot.is_empty() {
            *slot = value.clone();
          }
        }
      }
    }
    formats
  };
  let resolved_dates = |locale: &str| -> [String; 2] {
    let mut dates: [String; 2] = Default::default();
    for l in chain(locale) {
      if let Some(o) = own.get(&l) {
        for (slot, value) in dates.iter_mut().zip(&o.dates) {
          if slot.is_empty() {
            *slot = value.clone();
          }
        }
      }
    }
    dates
  };
  let resolve = |locale: &str, pick: &dyn Fn(&Own) -> &str| -> String { chain(locale).iter().filter_map(|l| own.get(l)).map(pick).find(|v| !v.is_empty()).unwrap_or("").to_owned() };
  let resolved_dates = |locale: &str| -> [String; 2] {
    let [numeric, glue] = resolved_dates(locale);
    let at_time = resolve(locale, &|o| &o.at_time);
    [numeric, if at_time.is_empty() { glue } else { at_time }]
  };
  let resolved_clock = |locale: &str| -> [String; 4] { std::array::from_fn(|i| resolve(locale, &|o| &o.clock[i])) };
  let resolved_hours = |locale: &str| -> [String; 4] { std::array::from_fn(|i| resolve(locale, &|o| &o.hours[i])) };
  let resolved_calendar = |locale: &str, name: &str| -> [String; 7] {
    let slot = |i: usize| resolve(locale, &|o| o.calendars.get(name).map_or("", |c| &c[i]));
    let pattern = [slot(0), slot(1)].into_iter().find(|p| !p.is_empty()).unwrap_or_else(|| "GGGGG y-MM-dd".to_owned());
    let clock = resolved_clock(locale);
    let or_gregorian = |i: usize| Some(slot(i)).filter(|v| !v.is_empty()).unwrap_or_else(|| clock[i - 4].clone());
    [pattern, slot(2), slot(3), or_gregorian(4), or_gregorian(5), or_gregorian(6), or_gregorian(7)]
  };
  let likely = read(&core.join("supplemental/likelySubtags.json"))?;
  let likely = likely.pointer("/supplemental/likelySubtags").and_then(Value::as_object).ok_or("no likely subtags")?.clone();
  let hours = read(&core.join("supplemental/timeData.json"))?;
  let hours = hours.pointer("/supplemental/timeData").and_then(Value::as_object).ok_or("no time data")?.clone();
  let preferred = read(&core.join("supplemental/calendarPreferenceData.json"))?;
  let preferred = preferred.pointer("/supplemental/calendarPreferenceData").and_then(Value::as_object).ok_or("no calendar preferences")?.clone();
  let defaults = |locale: &str| -> (String, String) {
    let parts: Vec<&str> = locale.split('-').collect();
    let named = parts[1..].iter().find(|p| (p.len() == 2 && p.chars().all(|c| c.is_ascii_alphabetic())) || (p.len() == 3 && p.chars().all(|c| c.is_ascii_digit())));
    let region = match named {
      Some(region) => (*region).to_owned(),
      None => [parts[..parts.len().min(2)].join("-"), parts[0].to_owned()].iter().find_map(|k| likely.get(k).and_then(Value::as_str)).and_then(|full| full.rsplit('-').next()).unwrap_or("001").to_owned(),
    };
    let hour = [format!("{}-{region}", parts[0]), region.clone(), "001".to_owned()].iter().find_map(|k| hours.get(k).and_then(|h| str_at(h, &["_preferred"]))).unwrap_or("H").to_owned();
    let first = preferred.get(&region).and_then(Value::as_array).and_then(|list| list.first()).and_then(Value::as_str).unwrap_or("gregorian");
    let calendar = if CALENDARS.iter().any(|(name, _)| *name == first) { first } else { "gregorian" };
    (hour, calendar.to_owned())
  };
  let mut sorted: Vec<&String> = own.keys().collect();
  sorted.sort();
  for locale in sorted {
    let mine = &own[locale];
    let parent = parent_of(locale);
    if let Some(parent) = &parent {
      writeln!(out, "P\t{locale}\t{parent}").unwrap();
    }
    if let Some((digits, system)) = &mine.digits {
      writeln!(out, "D\t{locale}\t{}\t{system}", field(digits)?).unwrap();
    }
    let formats = resolved_formats(locale);
    if parent.as_deref().is_none_or(|p| resolved_formats(p) != formats) {
      writeln!(out, "F\t{locale}\t{}\t{}\t{}", field(&formats[0])?, field(&formats[1])?, field(&formats[2])?).unwrap();
    }
    let dates = resolved_dates(locale);
    if parent.as_deref().is_none_or(|p| resolved_dates(p) != dates) {
      writeln!(out, "Y\t{locale}\t{}\t{}", field(&dates[0])?, field(&dates[1])?).unwrap();
    }
    let hours = resolved_hours(locale);
    if parent.as_deref().is_none_or(|p| resolved_hours(p) != hours) {
      writeln!(out, "J\t{locale}\t{}\t{}\t{}\t{}", field(&hours[0])?, field(&hours[1])?, field(&hours[2])?, field(&hours[3])?).unwrap();
    }
    let clock = resolved_clock(locale);
    if parent.as_deref().is_none_or(|p| resolved_clock(p) != clock) {
      writeln!(out, "O\t{locale}\t{}\t{}\t{}\t{}", field(&clock[0])?, field(&clock[1])?, field(&clock[2])?, field(&clock[3])?).unwrap();
    }
    let (hour, calendar) = defaults(locale);
    if parent.as_deref().is_none_or(|p| defaults(p) != (hour.clone(), calendar.clone())) {
      writeln!(out, "H\t{locale}\t{hour}\t{calendar}").unwrap();
    }
    for (name, _) in CALENDARS {
      let here = resolved_calendar(locale, name);
      if parent.as_deref().is_none_or(|p| resolved_calendar(p, name) != here) {
        let fields = here.iter().map(|f| field(f)).collect::<Result<Vec<_>, _>>()?;
        writeln!(out, "C\t{locale}\t{name}\t{}", fields.join("\t")).unwrap();
      }
    }
    let parent_own = parent.as_deref().and_then(|p| own.get(p));
    for name in std::iter::once("gregorian").chain(CALENDARS.map(|(name, _)| name)) {
      let Some(here) = mine.skeletons.get(name) else { continue };
      let above = parent_own.and_then(|p| p.skeletons.get(name));
      let mut entries = Vec::new();
      for (skeleton, pattern) in here {
        if above.and_then(|a| a.get(skeleton)) != Some(pattern) {
          entries.push(format!("{}\t{}", field(skeleton)?, field(pattern)?));
        }
      }
      for skeleton in above.into_iter().flat_map(|a| a.keys()).filter(|s| !here.contains_key(*s)) {
        entries.push(format!("{}\t", field(skeleton)?));
      }
      if !entries.is_empty() {
        writeln!(out, "A\t{locale}\t{name}\t{}", entries.join("\t")).unwrap();
      }
      let styles = &mine.styles[name];
      if parent_own.and_then(|p| p.styles.get(name)) != Some(styles) {
        let fields = styles.iter().map(|f| field(f)).collect::<Result<Vec<_>, _>>()?;
        writeln!(out, "B\t{locale}\t{name}\t{}", fields.join("\t")).unwrap();
      }
    }
    if parent_own.map(|p| &p.glue) != Some(&mine.glue) {
      let fields = mine.glue.iter().map(|f| field(f)).collect::<Result<Vec<_>, _>>()?;
      writeln!(out, "W\t{locale}\t{}", fields.join("\t")).unwrap();
    }
    if parent_own.map(|p| &p.append) != Some(&mine.append) {
      let fields = mine.append.iter().map(|f| field(f)).collect::<Result<Vec<_>, _>>()?;
      writeln!(out, "X\t{locale}\t{}", fields.join("\t")).unwrap();
    }
    let resolved_unit = |locale: &str, key: &str| chain(locale).iter().find_map(|l| own.get(l).and_then(|o| o.units.get(key)).cloned());
    for key in mine.units.keys() {
      let here = resolved_unit(locale, key);
      if parent.as_deref().is_none_or(|p| resolved_unit(p, key) != here) {
        let value = here.unwrap_or_default();
        match key.split('\u{1f}').collect::<Vec<_>>()[..] {
          [width, unit, plural] => writeln!(out, "U\t{locale}\t{width}\t{unit}\t{plural}\t{}", field(&value)?).unwrap(),
          _ => writeln!(out, "T\t{locale}\t{}", field(&value)?).unwrap(),
        }
      }
    }
    let shorts: std::collections::BTreeSet<&String> = [Some(locale.as_str()), parent.as_deref()].into_iter().flatten().filter_map(|l| own.get(l)).flat_map(|o| o.short.keys()).collect();
    for key in shorts {
      let here = resolved_short(locale, key);
      if parent.as_deref().is_none_or(|p| resolved_short(p, key) != here) {
        writeln!(out, "S\t{locale}\t{key}\t{}\t{}", field(&here.0)?, field(&here.1)?).unwrap();
      }
    }
    for key in mine.names.keys() {
      let here = resolved_name(locale, key);
      if parent.as_deref().is_none_or(|p| resolved_name(p, key) != here) {
        writeln!(out, "N\t{locale}\t{key}\t{}\t{}", field(&here.0)?, field(&here.1)?).unwrap();
      }
    }
  }
  Ok(out)
}

#[cfg(test)]
mod tests {
  use super::millis;

  #[test]
  fn a_cldr_time_reads_with_or_without_its_seconds() {
    assert_eq!(millis("1972-01-07 00:44"), Ok(63_593_040_000));
    assert_eq!(millis("1972-01-07 00:44:30"), Ok(63_593_070_000));
    assert!(millis("1972-01-07").is_err());
  }
}
