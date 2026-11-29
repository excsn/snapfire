# Usage Guide: snapfire_i18n

How to write currency amounts, percentages and relative times with snapfire_i18n, how to map case under a locale, how to name a time zone and how to regenerate its data.

## Table of Contents

* [Core Concepts](#core-concepts)
* [Quick Start](#quick-start)
* [Writing a Currency Amount](#writing-a-currency-amount)
  * [Choosing the code or a symbol](#choosing-the-code-or-a-symbol)
  * [Rounding to the currency's digits](#rounding-to-the-currencys-digits)
* [Writing a Percentage](#writing-a-percentage)
* [Writing a Relative Time](#writing-a-relative-time)
  * [Words for nearby offsets](#words-for-nearby-offsets)
  * [Choosing the plural](#choosing-the-plural)
* [Writing the Digits](#writing-the-digits)
* [Mapping Case Under a Locale](#mapping-case-under-a-locale)
* [Naming a Time Zone](#naming-a-time-zone)
* [Writing a Date With No Options](#writing-a-date-with-no-options)
* [Finding the Pattern a Date Formats In](#finding-the-pattern-a-date-formats-in)
* [Reading What a Formatter Resolves](#reading-what-a-formatter-resolves)
* [Naming a Language, a Region or a Currency](#naming-a-language-a-region-or-a-currency)
* [Cutting the Data to a Few Locales](#cutting-the-data-to-a-few-locales)
* [Regenerating the Data](#regenerating-the-data)
* [Error Handling](#error-handling)

## Core Concepts

* **Tag**: a BCP 47 locale tag such as `en-US`, `de-DE` or `zh-TW`, passed as `&str`.
* **Locale fallback**: a tag reads the most specific CLDR locale it falls back to, ending at the root locale.
* **Digits**: the absolute number already written in the locale's digits and separators, `1,234.50` or `١٬٢٣٤٫٥٠`. The caller writes them.
* **Sign**: `None`, `Minus` or `Plus`, placed where the locale's pattern puts it.
* **Pattern**: CLDR's text around a number, such as `¤#,##0.00` or `#,##0 %`.
* **Negative subpattern**: the part of a pattern after `;`, used for a negative number instead of a minus before the positive pattern.
* **Display**: whether a currency is written as its code, its symbol or its narrow symbol.
* **Alpha next to number**: the pattern a locale uses when the currency text has a letter touching the number, which adds a space: `USD 1,234.50` against `$1,234.50`.
* **Fraction digits**: the decimals a currency is written with by default: 2 for `USD`, 0 for `JPY`, 3 for `KWD`.
* **Unit**: the unit of a relative time, `Second` to `Year`.
* **Width**: `Long`, `Short` or `Narrow` wording.
* **Plural**: the CLDR plural category the locale's rules give the number.
* **Literal**: a word for a nearby offset, such as "yesterday", which `numeric: "auto"` writes instead of a number.
* **Metazone**: CLDR's group of zones that share a name over a period, such as `Europe_Central`.
* **Data**: the CLDR records the crate formats from. `Data::embedded()` holds every locale and is what the crate's own functions read. Every function is also a method on `Data`.
* **Zone rules**: the offsets and daylight saving a zone observes, which the caller supplies through `ZoneRules`.
* **Case mapping**: upper or lower case as Unicode defines it, changed for a few languages. Turkish, Azerbaijani, Lithuanian and Greek have their own rules. Every other tag maps as Unicode's default does.

## Quick Start

```rust
use snapfire_i18n::{Currency, Display, Percent, Plural, Relative, Sign, Unit, Width};

fn main() {
  let euro = Currency::new("de-DE", "EUR", Display::Symbol).unwrap();
  assert_eq!(euro.format("1.234,50", Sign::None), "1.234,50\u{a0}€");

  assert_eq!(Percent::new("fr-FR").format("26", Sign::None), "26\u{a0}%");

  let days = Relative::new("en-US", Unit::Day, Width::Long);
  assert_eq!(days.format("3", false, Plural::Other, None), "in 3 days");
  assert_eq!(days.literal(-1), Some("yesterday"));
}
```

## Writing a Currency Amount

Make a `Currency` once for a tag, a code and a display, then format any number of amounts with it:

```rust
use snapfire_i18n::{Currency, Display, Sign};

let usd = Currency::new("en-US", "USD", Display::Code)?;
assert_eq!(usd.format("1,234.50", Sign::None), "USD\u{a0}1,234.50");
assert_eq!(usd.format("1,234.50", Sign::Minus), "-USD\u{a0}1,234.50");
```

### Choosing the code or a symbol

`Display::Code` writes the ISO code. `Display::Symbol` writes the locale's symbol and `Display::NarrowSymbol` its narrow one, each falling back to the code:

```rust
use snapfire_i18n::{Currency, Display};

assert_eq!(Currency::new("en-US", "USD", Display::Symbol)?.shown(), "$");
assert_eq!(Currency::new("zh-TW", "USD", Display::Symbol)?.shown(), "US$");
assert_eq!(Currency::new("es-ES", "EGP", Display::NarrowSymbol)?.shown(), "EGP");
```

### Rounding to the currency's digits

`digits()` is what `Intl.NumberFormat` uses for both fraction bounds unless told otherwise. Round the amount to it, half away from zero as the browser does, before writing the digits:

```rust
use snapfire_i18n::{Currency, Display, Sign};

let yen = Currency::new("ja-JP", "JPY", Display::Code)?;
assert_eq!(yen.digits(), 0);
assert_eq!(yen.format("1,235", Sign::None), "JPY\u{a0}1,235");
assert_eq!(Currency::new("en-US", "KWD", Display::Code)?.digits(), 3);
```

## Writing a Percentage

Multiply by 100 before writing the digits. The percent sign and its spacing come from the locale:

```rust
use snapfire_i18n::{Percent, Sign};

assert_eq!(Percent::new("en-US").format("26", Sign::None), "26%");
assert_eq!(Percent::new("de-DE").format("4,2", Sign::Minus), "-4,2\u{a0}%");
assert_eq!(Percent::new("ar-EG").format("٢٦", Sign::None), "٢٦٪\u{61c}");
```

## Writing a Relative Time

`past` is true for a negative value. Pass the absolute value as the digits:

```rust
use snapfire_i18n::{Plural, Relative, Unit, Width};

let hours = Relative::new("en-US", Unit::Hour, Width::Short);
assert_eq!(hours.format("2", false, Plural::Other, None), "in 2 hr.");
assert_eq!(hours.format("2", true, Plural::Other, None), "2 hr. ago");
```

### Words for nearby offsets

`literal` is the word `numeric: "auto"` writes for a whole offset, where the locale has one. Fall back to `format` when it returns `None`:

```rust
use snapfire_i18n::{Plural, Relative, Unit, Width};

let weeks = Relative::new("en-US", Unit::Week, Width::Long);
let text = weeks.literal(1).map(str::to_owned).unwrap_or_else(|| weeks.format("1", false, Plural::One, Some(1)));
assert_eq!(text, "next week");
```

### Choosing the plural

The plural category comes from the locale's plural rules, for example from `icu_plurals`. `exact` is the value when it is exactly 0 or 1:

```rust
use snapfire_i18n::{Plural, Relative, Unit, Width};

let days = Relative::new("ar-EG", Unit::Day, Width::Long);
assert_eq!(days.format("١", true, Plural::One, Some(1)), "قبل يوم واحد");
```

## Writing the Digits

The digits are the caller's, so grouping, rounding and the numbering system follow whatever formatter writes them. With `icu_decimal`:

```rust
use fixed_decimal::Decimal;
use icu_decimal::DecimalFormatter;
use icu_locale_core::locale;
use snapfire_i18n::{Currency, Display, Sign};

let formatter = DecimalFormatter::try_new(locale!("de-DE").into(), Default::default())?;
let amount: Decimal = "1234.50".parse()?;
let digits = formatter.format(&amount).to_string();
let euro = Currency::new("de-DE", "EUR", Display::Symbol)?;
assert_eq!(euro.format(&digits, Sign::None), "1.234,50\u{a0}€");
```

## Mapping Case Under a Locale

`upper_case` and `lower_case` take the text and a tag and answer what `toLocaleUpperCase` and `toLocaleLowerCase` answer in a browser:

```rust
use snapfire_i18n::{lower_case, upper_case};

assert_eq!(upper_case("istanbul", "tr"), "İSTANBUL");
assert_eq!(lower_case("ISPARTA", "tr-TR"), "ısparta");
assert_eq!(upper_case("άλφα", "el"), "ΑΛΦΑ");
assert_eq!(upper_case("άλφα", "en"), "ΆΛΦΑ");
assert_eq!(lower_case("I\u{300}", "lt"), "i\u{307}\u{300}");
assert_eq!(upper_case("straße", "de"), "STRASSE");
```

Only the language subtag matters. A tag that is not well formed maps as Unicode's default does, so check it first if it comes from outside.

## Naming a Time Zone

`zone_name` writes the zone name `Date.prototype.toString` ends with. `in_daylight` says whether ICU counts an instant as daylight time. Supply the zone rules by implementing `ZoneRules`, here from snapfire_time:

```rust
use snapfire_i18n::{in_daylight, zone_name, ZoneRules};
use snapfire_time::{observed_in, saving_in_year, Source};

struct Rules;

impl ZoneRules for Rules {
  fn observed(&self, zone: &str, ms: f64) -> Option<(i32, i32)> {
    observed_in(Source::Compiled, zone, ms).ok().map(|o| (o.offset, o.saving))
  }

  fn saving_in_year(&self, zone: &str, ms: f64) -> Option<i32> {
    saving_in_year(Source::Compiled, zone, ms).ok().flatten()
  }
}

let (july, now) = (1_720_000_000_000.0, 1_794_312_000_000.0);
let daylight = in_daylight("Europe/Berlin", july, &Rules);
assert_eq!(zone_name("en", "Europe/Berlin", daylight, now, &Rules), "Central European Summer Time");
assert_eq!(zone_name("de-DE", "Europe/Berlin", daylight, now, &Rules), "Mitteleuropäische Sommerzeit");
assert_eq!(zone_name("en", "Etc/GMT+5", false, now, &Rules), "GMT-05:00");
```

`short_zone_name` gives the name a formatted date writes under `timeZoneName: "short"`, judged at the instant written. A locale with no short name for the zone writes the short GMT format:

With the same `Rules`:

```rust
use snapfire_i18n::short_zone_name;

let september = 1_725_969_600_000.0;
assert_eq!(short_zone_name("en-US", "America/New_York", september, &Rules), "EDT");
assert_eq!(short_zone_name("en-GB", "America/New_York", september, &Rules), "GMT-4");
assert_eq!(short_zone_name("en-US", "Europe/Paris", september, &Rules), "GMT+2");
```

ICU picks the metazone at the moment of the call, not at the instant being named, so pass the current time as `now`. Kathmandu in 1970 is `Nepal Time` even though Nepal then kept India's offset.

`offset_name` writes an offset in seconds as `timeZoneName: "shortOffset"` and `"longOffset"` write it, the sign written even at zero:

```rust
use snapfire_i18n::offset_name;

assert_eq!(offset_name("en", 19_800, false), "GMT+5:30");
assert_eq!(offset_name("en", 19_800, true), "GMT+05:30");
assert_eq!(offset_name("en", 0, false), "GMT+0");
assert_eq!(offset_name("de", 7_200, true), "GMT+02:00");
```

## Writing a Date With No Options

`numeric_date` writes a Gregorian date as `toLocaleDateString()` does with no options. `clock` writes a time as `toLocaleTimeString()` does. `date_with_time` joins the two, as `toLocaleString()` does:

```rust
use snapfire_i18n::{clock, date_with_time, numeric_date};

assert_eq!(numeric_date("en-US", 2024, 9, 10).as_deref(), Some("9/10/2024"));
assert_eq!(numeric_date("de-DE", 2024, 9, 10).as_deref(), Some("10.9.2024"));
assert_eq!(clock("en-US", 19, 37, 20), "7:37:20 PM");
assert_eq!(clock("de-DE", 19, 37, 20), "19:37:20");
assert_eq!(date_with_time("en-US", "9/10/2024", "7:37:20 PM"), "9/10/2024, 7:37:20 PM");
assert_eq!(date_with_time("pt-BR", "10/09/2024", "19:37:20"), "10/09/2024, 19:37:20");
```

A locale whose region keeps the Persian or the Buddhist calendar has its date converted to that calendar, as ICU does. A `-u-ca-` keyword picks the calendar:

```rust
use snapfire_i18n::{calendar, numeric_date, Calendar};

assert_eq!(calendar("fa"), Some(Calendar::Persian));
assert_eq!(numeric_date("fa", 2024, 9, 10).as_deref(), Some("۱۴۰۳/۶/۲۰"));
assert_eq!(numeric_date("th", 2024, 9, 10).as_deref(), Some("10/9/2567"));
assert_eq!(numeric_date("en-u-ca-persian", 2024, 9, 10).as_deref(), Some("6/20/1403 AP"));
assert_eq!(numeric_date("fa-u-ca-gregory", 2024, 9, 10).as_deref(), Some("۲۰۲۴/۹/۱۰"));
```

A keyword naming any other calendar, such as `ja-JP-u-ca-japanese`, gives `None`.

## Finding the Pattern a Date Formats In

`date_pattern` gives the CLDR pattern `new Intl.DateTimeFormat(tag, options)` writes in, resolved as V8 resolves it. A style is the locale's own pattern. Field options are a skeleton matched against the locale's `availableFormats` by ICU's pattern generator. Format the pattern with the locale's names and digits:

```rust
use snapfire_i18n::{date_pattern, DateOptions};

let time = DateOptions { hour: Some("numeric"), minute: Some("2-digit"), ..Default::default() };
assert_eq!(date_pattern("en-GB", &time).unwrap(), "H:mm");
let digits = DateOptions { month: Some("2-digit"), day: Some("2-digit"), ..Default::default() };
assert_eq!(date_pattern("de", &digits).unwrap(), "dd.MM.");
let style = DateOptions { time_style: Some("short"), hour12: Some(false), ..Default::default() };
assert_eq!(date_pattern("en", &style).unwrap(), "HH:mm");
```

A date and a time no single pattern holds are joined by the `atTime` glue the month and the weekday choose. A zone name is appended as the locale appends one:

```rust
use snapfire_i18n::{date_pattern, DateOptions};

let both = DateOptions { year: Some("numeric"), month: Some("long"), hour: Some("numeric"), ..Default::default() };
assert_eq!(date_pattern("en", &both).unwrap(), "MMMM y 'at' h\u{202f}a");
let zoned = DateOptions { hour: Some("numeric"), minute: Some("2-digit"), time_zone_name: Some("short"), ..Default::default() };
assert_eq!(date_pattern("en", &zoned).unwrap(), "h:mm\u{202f}a z");
```

`best_pattern` answers a UTS 35 skeleton directly, `j` standing for the locale's hour:

```rust
use snapfire_i18n::best_pattern;

assert_eq!(best_pattern("en-GB", "j").unwrap(), "HH");
```

Fractional seconds come back as `s.SSS`, the decimal separator left to the formatter. A value ECMA-402 does not list, a field beside a style and a calendar the data holds no patterns for are a `DateOptionsError`.

## Reading What a Formatter Resolves

`hour_cycle`, `time_widths` and `numbering_system` answer what `resolvedOptions()` reports for a locale: the hour cycle, whether each field of a time is two digits and the digits numbers are written in:

```rust
use snapfire_i18n::{hour_cycle, numbering_system, time_widths};

assert_eq!(hour_cycle("en"), "h12");
assert_eq!(hour_cycle("de"), "h23");
assert_eq!(hour_cycle("en-u-hc-h23"), "h23");
assert_eq!(time_widths("ru", "h23", false, false), [false, false, false]);
assert_eq!(time_widths("ru", "h23", true, false), [true, true, false]);
assert_eq!(time_widths("en", "h12", true, true), [false, true, true]);
assert_eq!(time_widths("en", "h23", false, false), [true, false, false]);
assert_eq!(numbering_system("ar-EG"), "arab");
assert_eq!(numbering_system("en"), "latn");
```

## Naming a Language, a Region or a Currency

`display_name` gives the name `Intl.DisplayNames` writes. The data is the `display_names` feature, on by default, about 5.9 MB:

```rust
use snapfire_i18n::{display_name, NameKind};

assert_eq!(display_name("en", NameKind::Region, "GB", "long", false).as_deref(), Some("United Kingdom"));
assert_eq!(display_name("en", NameKind::Region, "GB", "short", false).as_deref(), Some("UK"));
assert_eq!(display_name("en", NameKind::Language, "en-US", "long", false).as_deref(), Some("American English"));
assert_eq!(display_name("en", NameKind::Language, "en-US", "long", true).as_deref(), Some("English (United States)"));
```

Leave the feature out to drop the data. Every name is then `None`:

```toml
snapfire_i18n = { version = "0", default-features = false }
```

## Cutting the Data to a Few Locales

`Data::trimmed` writes the records of the locales it is given and of the locales they fall back to. `en` alone is about 155 KB and five locales about 430 KB, against 12 MB for every locale:

```rust
use snapfire_i18n::Data;

let bytes = Data::embedded().trimmed(&["en-GB", "fr"]);
std::fs::write("locale.table", bytes)?;
```

A program built without the `embedded` feature reads the file and formats through the `Data` it gives. The bytes live for as long as the program does:

```toml
[dependencies]
snapfire_i18n = { version = "0", default-features = false }
```

```rust
use snapfire_i18n::{Data, Display, NameKind, Sign};

let bytes: &'static [u8] = Box::leak(std::fs::read("locale.table")?.into_boxed_slice());
let data = Data::from_static(bytes)?;

let price = data.currency("en-GB", "GBP", Display::Symbol)?;
assert_eq!(price.format("1,234.50", Sign::None), "£1,234.50");
assert_eq!(data.display_name("en-GB", NameKind::Region, "US", "long", false).as_deref(), Some("United States"));
```

A locale the data was not cut for reads the root locale's records, as a tag CLDR does not know does:

```rust
assert!(data.supported("fr-CA"));
assert!(!data.supported("de"));
```

## Regenerating the Data

`build.rs` compiles the text files under `data/` into the tables the crate embeds, so a regenerated file takes effect at the next build.


`data/cldr.txt` is written by the `datagen` crate beside this one from a cldr-json release. It reads the `cldr-core`, `cldr-numbers-full` and `cldr-dates-full` packages:

```sh
curl -LO https://github.com/unicode-org/cldr-json/releases/download/49.0.0/cldr-49.0.0-json-full.zip
unzip -q cldr-49.0.0-json-full.zip -d cldr
cargo run --release -p snapfire_i18n_datagen -- cldr i18n/data/cldr.txt
```

Use the CLDR release the number formatter's data was built from, so the digits and the patterns agree.

`data/zones.txt`, the zone names and the date patterns, `availableFormats` included, is written from the same cldr-json release with `--zones`. It also reads the `cldr-bcp47` package and the `zone.tab` of a tz database release, which lists the zones of each region:

```sh
curl -LO https://data.iana.org/time-zones/releases/tzdata2026e.tar.gz
mkdir tzdata && tar -xzf tzdata2026e.tar.gz -C tzdata
cargo run --release -p snapfire_i18n_datagen -- --zones cldr tzdata/zone.tab i18n/data/zones.txt
```

`data/names.txt`, the display names, is written from the same release with `--names`. It also reads the `cldr-localenames-full` package:

```sh
cargo run --release -p snapfire_i18n_datagen -- --names cldr i18n/data/names.txt
```

`data/ucd.txt` is written by the same crate from a Unicode Character Database release, with `--ucd`:

```sh
mkdir ucd
for f in UnicodeData.txt DerivedCoreProperties.txt PropList.txt Scripts.txt; do curl -so ucd/$f https://www.unicode.org/Public/17.0.0/ucd/$f; done
cargo run --release -p snapfire_i18n_datagen -- --ucd ucd i18n/data/ucd.txt
```

Use the Unicode release of the Rust toolchain that builds the crate, since the default mapping is the standard library's.

## Error Handling

`Currency::new` and `Data::currency` fail with `Error::NotACurrency`, which holds the code that is not three ASCII letters. `Data::from_static` fails with `Error::NotData` for bytes `Data::trimmed` did not write. It fails with `Error::Schema` for data another release of the crate wrote under a different record layout, which `Data::trimmed` from the release that reads it writes again:

```rust
use snapfire_i18n::{Currency, Display, Error};

match Currency::new("en-US", "dollars", Display::Code) {
  Err(Error::NotACurrency(code)) => assert_eq!(code, "dollars"),
  Err(other) => panic!("{other}"),
  Ok(_) => unreachable!(),
}
```

`date_pattern` fails with a `DateOptionsError` for a field beside a style, a value ECMA-402 does not list and a calendar the data holds no patterns for:

```rust
use snapfire_i18n::{date_pattern, DateOptions, DateOptionsError};

let styled = DateOptions { date_style: Some("short"), month: Some("long"), ..Default::default() };
assert_eq!(date_pattern("en", &styled), Err(DateOptionsError::FieldWithStyle("month")));
let japanese = DateOptions { year: Some("numeric"), ..Default::default() };
assert_eq!(date_pattern("ja-u-ca-japanese", &japanese), Err(DateOptionsError::Calendar));
```
