//! An offset from UTC as `Intl.DateTimeFormat` writes it under `timeZoneName: "shortOffset"` and `"longOffset"`, against HeadlessChrome 158's answers for 2025-07-09.

use snapfire_i18n::offset_name;

#[test]
fn an_offset_is_written_in_the_locales_gmt_format_with_its_sign_even_at_zero() {
  let cases = [
    ("en", 0, "GMT+0", "GMT+00:00"),
    ("en", 19_800, "GMT+5:30", "GMT+05:30"),
    ("en", -14_400, "GMT-4", "GMT-04:00"),
    ("de", 7_200, "GMT+2", "GMT+02:00"),
    ("ar-EG", 19_800, "غرينتش+٥:٣٠", "غرينتش+٠٥:٣٠"),
    ("fr", 0, "UTC+0", "UTC+00:00"),
  ];
  for (tag, offset, short, long) in cases {
    assert_eq!((offset_name(tag, offset, false).as_str(), offset_name(tag, offset, true).as_str()), (short, long), "{tag} {offset}");
  }
}
