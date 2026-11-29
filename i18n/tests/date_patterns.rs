//! The pattern an `Intl.DateTimeFormat` writes in, as V8 resolves its options through ICU's `DateTimePatternGenerator`. Each expectation is read off CLDR 49's `availableFormats`, `timeFormats`, `dateFormats`, `atTime` and `appendItems` for the locale.

use snapfire_i18n::{date_pattern, DateOptions, DateOptionsError};

fn pattern(tag: &str, options: DateOptions) -> String {
  date_pattern(tag, &options).unwrap_or_else(|e| panic!("{tag} {options:?}: {e}"))
}

#[test]
fn a_numeric_hour_beside_minutes_takes_the_short_time_style_and_drops_its_padding() {
  assert_eq!(pattern("en-GB", DateOptions { hour: Some("numeric"), minute: Some("2-digit"), ..Default::default() }), "H:mm");
  assert_eq!(pattern("en-GB", DateOptions { hour: Some("2-digit"), minute: Some("2-digit"), ..Default::default() }), "HH:mm");
}

#[test]
fn an_hour_alone_keeps_the_length_its_available_format_writes() {
  assert_eq!(pattern("en-GB", DateOptions { hour: Some("numeric"), ..Default::default() }), "HH");
}

#[test]
fn numeric_and_two_digit_fields_take_the_widths_asked_for() {
  assert_eq!(pattern("de", DateOptions { month: Some("numeric"), day: Some("numeric"), ..Default::default() }), "d.M.");
  assert_eq!(pattern("de", DateOptions { month: Some("2-digit"), day: Some("2-digit"), ..Default::default() }), "dd.MM.");
  assert_eq!(pattern("en", DateOptions { minute: Some("2-digit"), second: Some("2-digit"), ..Default::default() }), "mm:ss");
}

#[test]
fn a_date_and_a_time_no_format_holds_together_are_joined_by_the_glue_the_month_and_weekday_choose() {
  assert_eq!(pattern("en", DateOptions { year: Some("numeric"), month: Some("long"), hour: Some("numeric"), ..Default::default() }), "MMMM y 'at' h\u{202f}a");
  let full = DateOptions { weekday: Some("long"), year: Some("numeric"), month: Some("long"), day: Some("numeric"), hour: Some("numeric"), minute: Some("2-digit"), second: Some("2-digit"), ..Default::default() };
  assert_eq!(pattern("en", full), "EEEE, MMMM d, y 'at' h:mm:ss\u{202f}a");
  let short = DateOptions { year: Some("numeric"), month: Some("2-digit"), day: Some("2-digit"), hour: Some("numeric"), minute: Some("2-digit"), ..Default::default() };
  assert_eq!(pattern("de", short), "dd.MM.y, H:mm");
}

#[test]
fn a_zone_name_is_appended_as_the_locale_appends_a_timezone() {
  assert_eq!(pattern("en", DateOptions { hour: Some("numeric"), minute: Some("2-digit"), time_zone_name: Some("short"), ..Default::default() }), "h:mm\u{202f}a z");
}

#[test]
fn fractional_seconds_follow_the_seconds_after_a_decimal_point() {
  let options = DateOptions { hour: Some("numeric"), minute: Some("2-digit"), second: Some("2-digit"), fractional_second_digits: Some(3), ..Default::default() };
  assert_eq!(pattern("en", options), "h:mm:ss.SSS\u{202f}a");
}

#[test]
fn hour12_and_hour_cycle_choose_the_hour_field() {
  assert_eq!(pattern("en", DateOptions { hour: Some("numeric"), minute: Some("2-digit"), hour12: Some(false), ..Default::default() }), "HH:mm");
  assert_eq!(pattern("en-GB", DateOptions { hour: Some("numeric"), minute: Some("2-digit"), hour12: Some(true), ..Default::default() }), "h:mm\u{202f}a");
  assert_eq!(pattern("en-GB", DateOptions { hour: Some("numeric"), minute: Some("2-digit"), hour_cycle: Some("h11"), ..Default::default() }), "K:mm\u{202f}a");
}

#[test]
fn a_style_with_an_hour_cycle_is_found_again_from_its_skeleton() {
  assert_eq!(pattern("en", DateOptions { time_style: Some("short"), hour12: Some(false), ..Default::default() }), "HH:mm");
  assert_eq!(pattern("en-GB", DateOptions { date_style: Some("short"), time_style: Some("short"), hour12: Some(true), ..Default::default() }), "dd/MM/y, hh:mm\u{202f}a");
}

#[test]
fn a_style_alone_is_its_own_pattern_and_a_date_and_time_style_join_by_the_date_styles_glue() {
  assert_eq!(pattern("en-GB", DateOptions { date_style: Some("short"), ..Default::default() }), "dd/MM/y");
  assert_eq!(pattern("en-GB", DateOptions { time_style: Some("short"), ..Default::default() }), "HH:mm");
  assert_eq!(pattern("de", DateOptions { date_style: Some("short"), time_style: Some("short"), ..Default::default() }), "dd.MM.yy, HH:mm");
}

#[test]
fn a_field_beside_a_style_and_a_value_ecma_402_does_not_list_are_refused() {
  assert_eq!(date_pattern("en", &DateOptions { date_style: Some("short"), month: Some("long"), ..Default::default() }), Err(DateOptionsError::FieldWithStyle("month")));
  assert_eq!(date_pattern("en", &DateOptions { month: Some("tiny"), ..Default::default() }), Err(DateOptionsError::Value { option: "month", value: "tiny".to_owned() }));
  assert_eq!(date_pattern("ja-u-ca-japanese", &DateOptions { year: Some("numeric"), ..Default::default() }), Err(DateOptionsError::Calendar));
}
