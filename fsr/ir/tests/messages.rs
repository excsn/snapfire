use std::collections::BTreeMap;
use std::sync::Arc;

use snapfire_fsr_core::message::Message;
use snapfire_fsr_core::Value;
use snapfire_fsr_ir::{Ambient, Catalogs, Extensions};

const WHEN: f64 = 1_757_090_467_250.0;

fn catalogs() -> Arc<Catalogs> {
  let table = |pairs: &[(&str, &str)]| pairs.iter().map(|(key, source)| ((*key).to_owned(), Message::parse(source).unwrap_or_else(|fault| panic!("{key}: {fault}")))).collect::<BTreeMap<_, _>>();
  let mut tables = BTreeMap::new();
  tables.insert(
    "en-US".to_owned(),
    table(&[
      ("hi", "Hello {name}"),
      ("items", "{count, plural, =0 {No items} one {# item} other {# items}}"),
      ("place", "{place, selectordinal, one {#st} two {#nd} few {#rd} other {#th}}"),
      ("guests", "{count, plural, offset:1 =0 {nobody} =1 {{name}} one {{name} and one other} other {{name} and # others}}"),
      ("theirs", "{gender, select, female {her} male {his} other {their}} cart"),
      ("plain", "{n, number}"),
      ("whole", "{n, number, integer}"),
      ("share", "{n, number, percent}"),
      ("price", "{n, number, ::currency/USD}"),
      ("fixed", "{n, number, ::.00 group-off}"),
      ("updated", "Updated {when, date, short} at {when, time, short}"),
      ("long", "{when, date, long}"),
      ("bold", "Read <b>the guide</b>"),
      ("nested", "<link>the <b>terms</b></link>, {name}"),
      ("quoted", "'{name}' is {name}, it''s l'heure"),
      ("only.en", "English only"),
    ]),
  );
  tables.insert("fr-FR".to_owned(), table(&[("hi", "Bonjour {name}"), ("items", "{count, plural, one {# article} other {# articles}}"), ("plain", "{n, number}"), ("long", "{when, date, long}")]));
  tables.insert("uk".to_owned(), table(&[("items", "{count, plural, one {# річ} few {# речі} many {# речей} other {# речі}}")]));
  Arc::new(Catalogs::from_tables("en-US", tables))
}

fn named(pairs: Vec<(&str, Value)>) -> Value {
  let mut map = snapfire_fsr_core::ValueMap::default();
  for (key, value) in pairs {
    map.insert(key.to_owned(), value);
  }
  Value::Map(map)
}

fn t(locale: &str, key: &str, args: Vec<(&str, Value)>) -> Result<String, String> {
  let ambient = Ambient::default().locale(locale.to_owned()).now(0).catalogs(Some(catalogs()));
  match Extensions::standard().call("i18n.t", &ambient, &[Value::from(key), named(args)]) {
    Ok(Value::Str(text)) => Ok(text.to_string()),
    Ok(other) => Err(format!("{other:?}")),
    Err(fail) => Err(fail.message),
  }
}

fn intl(locale: &str, member: &str, args: Vec<Value>) -> String {
  match Extensions::standard().call(member, &Ambient::default().locale(locale.to_owned()).now(0), &args) {
    Ok(Value::Str(text)) => text.to_string(),
    other => panic!("{member}: {other:?}"),
  }
}

fn count(n: i128) -> Vec<(&'static str, Value)> {
  vec![("count", Value::Int(n))]
}

#[test]
fn an_argument_is_filled_and_one_that_is_absent_stays_as_written() {
  assert_eq!(t("fr-FR", "hi", vec![("name", Value::from("Norm"))]), Ok("Bonjour Norm".to_owned()));
  assert_eq!(t("en-US", "hi", vec![]), Ok("Hello {name}".to_owned()));
  assert_eq!(t("en-US", "hi", vec![("name", Value::Null)]), Ok("Hello {name}".to_owned()));
  assert_eq!(t("en-US", "hi", vec![("name", Value::Int(7))]), Ok("Hello 7".to_owned()));
  assert_eq!(t("en-US", "quoted", vec![("name", Value::from("x"))]), Ok("{name} is x, it's l'heure".to_owned()));
}

#[test]
fn a_locale_reads_the_default_for_a_key_it_lacks_and_an_unknown_key_answers_itself() {
  assert_eq!(t("fr-FR", "only.en", vec![]), Ok("English only".to_owned()));
  assert_eq!(t("de", "hi", vec![("name", Value::from("Norm"))]), Ok("Hello Norm".to_owned()));
  assert_eq!(t("en-US", "missing.key", vec![]), Ok("missing.key".to_owned()));
  let bare = Extensions::standard().call("i18n.t", &Ambient::default(), &[Value::from("hi")]).unwrap();
  assert_eq!(bare, Value::from("hi"), "no catalogs at all answers the key");
}

#[test]
fn a_plural_takes_the_exact_case_then_the_locale_category_and_writes_the_number_in_the_locale() {
  assert_eq!(t("en-US", "items", count(0)), Ok("No items".to_owned()));
  assert_eq!(t("en-US", "items", count(1)), Ok("1 item".to_owned()));
  assert_eq!(t("en-US", "items", count(1234)), Ok("1,234 items".to_owned()));
  assert_eq!(t("fr-FR", "items", count(0)), Ok("0 article".to_owned()), "French counts zero as one");
  assert_eq!(t("fr-FR", "items", vec![("count", Value::F64(1.5))]), Ok("1,5 article".to_owned()));
  assert_eq!(t("fr-FR", "items", count(2)), Ok("2 articles".to_owned()));
  for (n, written) in [(1, "1 річ"), (3, "3 речі"), (5, "5 речей"), (21, "21 річ"), (12, "12 речей")] {
    assert_eq!(t("uk", "items", count(n)), Ok(written.to_owned()));
  }
  assert_eq!(t("en-US", "items", vec![]), Ok("{count} items".to_owned()), "no count reads the other case");
  assert_eq!(t("en-US", "items", vec![("count", Value::from("5"))]), Ok("{count} items".to_owned()), "a count that is not a number is no count");
}

#[test]
fn an_ordinal_and_an_offset_choose_as_icu_does() {
  for (n, written) in [(1, "1st"), (2, "2nd"), (3, "3rd"), (4, "4th"), (11, "11th"), (22, "22nd"), (103, "103rd")] {
    assert_eq!(t("en-US", "place", vec![("place", Value::Int(n))]), Ok(written.to_owned()));
  }
  let guests = |n: i128| t("en-US", "guests", vec![("count", Value::Int(n)), ("name", Value::from("Ann"))]).unwrap();
  assert_eq!(guests(0), "nobody");
  assert_eq!(guests(1), "Ann");
  assert_eq!(guests(2), "Ann and one other");
  assert_eq!(guests(4), "Ann and 3 others");
}

#[test]
fn a_select_takes_the_named_case_or_other() {
  assert_eq!(t("en-US", "theirs", vec![("gender", Value::from("female"))]), Ok("her cart".to_owned()));
  assert_eq!(t("en-US", "theirs", vec![("gender", Value::from("unknown"))]), Ok("their cart".to_owned()));
  assert_eq!(t("en-US", "theirs", vec![]), Ok("their cart".to_owned()));
}

#[test]
fn a_number_is_written_as_intl_writes_it_with_the_style() {
  let n = |value: f64| vec![("n", Value::F64(value))];
  assert_eq!(t("en-US", "plain", n(1234.5)), Ok("1,234.5".to_owned()));
  assert_eq!(t("fr-FR", "plain", n(1234.5)), Ok(intl("fr-FR", "intl.number", vec![Value::F64(1234.5)])));
  assert_ne!(t("fr-FR", "plain", n(1234.5)), t("en-US", "plain", n(1234.5)));
  assert_eq!(t("en-US", "whole", n(3.7)), Ok("4".to_owned()));
  assert_eq!(t("en-US", "share", n(0.256)), Ok("26%".to_owned()));
  assert_eq!(t("en-US", "price", n(12.5)), Ok("$12.50".to_owned()));
  assert_eq!(t("en-US", "fixed", n(1234.0)), Ok("1234.00".to_owned()));
  assert_eq!(t("en-US", "plain", vec![("n", Value::from("many"))]), Ok("{n}".to_owned()), "what is not a number stays as written");
}

#[test]
fn a_date_and_a_time_are_written_in_utc_at_the_style() {
  let when = || vec![("when", Value::F64(WHEN))];
  assert_eq!(t("en-US", "updated", when()), Ok("Updated 9/5/25 at 4:41 PM".to_owned()));
  assert_eq!(t("en-US", "long", when()), Ok("September 5, 2025".to_owned()));
  assert_eq!(t("fr-FR", "long", when()), Ok(intl("fr-FR", "intl.date", vec![Value::F64(WHEN), Value::from("long")])));
  assert_eq!(t("en-US", "long", vec![("when", Value::from("2025-09-05T16:41:07Z"))]), Ok("September 5, 2025".to_owned()));
  assert_eq!(t("en-US", "long", vec![("when", Value::from("soon"))]), Ok("{when}".to_owned()));
  assert_eq!(t("en-US", "long", vec![]), Ok("{when}".to_owned()));
}

#[test]
fn t_refuses_a_message_that_holds_a_tag() {
  let refused = t("en-US", "bold", vec![]).unwrap_err();
  assert!(refused.contains("`bold`") && refused.contains("<b>") && refused.contains("rich"), "{refused}");
}

#[test]
fn rich_answers_the_pieces_of_a_message_with_each_tag_and_what_it_wraps() {
  let ambient = Ambient::default().locale("en-US".to_owned()).now(0).catalogs(Some(catalogs()));
  let pieces = |key: &str, args: Vec<(&str, Value)>| snapfire_fsr_core::json::to_json(&Extensions::standard().call("i18n.rich", &ambient, &[Value::from(key), named(args)]).unwrap_or_else(|fail| panic!("{}", fail.message))).unwrap();
  assert_eq!(pieces("bold", vec![]), serde_json::json!(["Read ", { "tag": "b", "children": ["the guide"] }]));
  assert_eq!(pieces("nested", vec![("name", Value::from("Ann"))]), serde_json::json!([{ "tag": "link", "children": ["the ", { "tag": "b", "children": ["terms"] }] }, ", Ann"]));
  assert_eq!(pieces("hi", vec![("name", Value::from("Ann"))]), serde_json::json!(["Hello Ann"]));
  assert_eq!(pieces("missing.key", vec![]), serde_json::json!(["missing.key"]));
}

#[test]
fn the_table_a_document_carries_is_the_merged_one_in_parts() {
  let catalogs = catalogs();
  let sent: serde_json::Value = serde_json::from_str(&catalogs.json("fr-FR").unwrap()).unwrap();
  assert_eq!(sent["hi"], serde_json::json!(["Bonjour ", ["a", "name"]]));
  assert_eq!(sent["only.en"], serde_json::json!("English only"), "a key the locale lacks is the default's");
  assert_eq!(catalogs.rows(), vec![("en-US".to_owned(), 16), ("fr-FR".to_owned(), 4), ("uk".to_owned(), 1)]);
  assert_eq!(catalogs.text("fr-FR", "only.en").as_deref(), Some("English only"));
  assert_eq!(catalogs.text("fr-FR", "hi").as_deref(), Some("Bonjour {name}"), "a plain argument stays as written");
  assert_eq!(catalogs.text("fr-FR", "items"), None, "a message that chooses a case is not text");
}
