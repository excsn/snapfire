//! `#[derive(Options)]`: a settings struct listed key by key for a client, from its fields, its serde names and its `Default`.

use serde::{Deserialize, Serialize};
use snapfire_fsr_core::Value;
use snapfire_fsr_core::options::{OptionInfo, OptionKind, Options};
use snapfire_fsr_core::record::{ContractType, IntoNativeValue, Type, Types};
use snapfire_fsr_macros::Options;

#[derive(Serialize, Deserialize, Options, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum Tune {
  Ssim,
  #[serde(rename = "psnr-hvs")]
  Psnr,
}

#[derive(Serialize, Deserialize, Options)]
#[serde(rename_all = "camelCase")]
struct Avif {
  /// Lower is smaller.
  /// Past 90 it looks the same.
  #[option(min = 0, max = 100)]
  quality: u8,
  alpha_quality: Option<f32>,
  lossless: bool,
  tune: Tune,
  #[option(choices = "420, 444")]
  subsample: String,
  #[serde(skip)]
  #[allow(dead_code)]
  scratch: u32,
  #[serde(rename = "sharp")]
  sharpness: f64,
  #[option(skip)]
  hidden: bool,
}

impl Default for Avif {
  fn default() -> Self {
    Avif { quality: 50, alpha_quality: None, lossless: false, tune: Tune::Ssim, subsample: "420".to_owned(), scratch: 7, sharpness: 0.5, hidden: true }
  }
}

fn by_key(options: &[OptionInfo], key: &str) -> OptionInfo {
  options.iter().find(|o| o.key == key).cloned().unwrap_or_else(|| panic!("no {key} in {:?}", options.iter().map(|o| &o.key).collect::<Vec<_>>()))
}

#[test]
fn each_serialized_field_is_listed_under_its_serde_name_in_order() {
  let keys: Vec<String> = Avif::options().into_iter().map(|o| o.key).collect();
  assert_eq!(keys, ["quality", "alphaQuality", "lossless", "tune", "subsample", "sharp"], "a skipped field is left out");
}

#[test]
fn the_kind_comes_from_the_field_type() {
  let options = Avif::options();
  assert_eq!(by_key(&options, "quality").kind, "integer");
  assert_eq!(by_key(&options, "alphaQuality").kind, "number", "an Option is its inner type");
  assert_eq!(by_key(&options, "lossless").kind, "boolean");
  assert_eq!(by_key(&options, "tune").kind, "string");
  assert_eq!(by_key(&options, "subsample").kind, "string");
  assert_eq!(by_key(&options, "sharp").kind, "number");
}

#[test]
fn the_default_is_the_default_values_serialized_field() {
  let options = Avif::options();
  assert_eq!(by_key(&options, "quality").default, "50");
  assert_eq!(by_key(&options, "alphaQuality").default, "", "None has no default to show");
  assert_eq!(by_key(&options, "lossless").default, "false");
  assert_eq!(by_key(&options, "tune").default, "ssim", "a string is shown without quotes");
  assert_eq!(by_key(&options, "subsample").default, "420");
  assert_eq!(by_key(&options, "sharp").default, "0.5");
}

#[test]
fn a_range_choices_and_the_doc_comment_are_carried() {
  let options = Avif::options();
  let quality = by_key(&options, "quality");
  assert_eq!((quality.min, quality.max), (Some(0.0), Some(100.0)));
  assert_eq!(quality.description, "Lower is smaller. Past 90 it looks the same.", "doc lines joined");
  assert_eq!(by_key(&options, "subsample").values, ["420", "444"]);
  assert_eq!(by_key(&options, "tune").values, ["ssim", "psnr-hvs"], "an enum field lists its variants by their serde names");
  assert!(by_key(&options, "lossless").values.is_empty());
  assert_eq!(by_key(&options, "lossless").min, None);
  assert_eq!(by_key(&options, "lossless").description, "");
}

#[test]
fn an_enum_is_a_string_kind_with_its_serde_names() {
  assert_eq!(<Tune as OptionKind>::kind(), "string");
  assert_eq!(<Tune as OptionKind>::values(), ["ssim", "psnr-hvs"]);
}

#[test]
fn an_option_info_crosses_as_a_record() {
  let info = by_key(&Avif::options(), "quality");
  let Value::Map(map) = info.into_native_value() else { panic!("a map") };
  let keys: Vec<&str> = map.keys().map(|k| k.as_str()).collect();
  assert_eq!(keys, ["key", "kind", "default", "min", "max", "values", "description"]);
  assert_eq!(OptionInfo::contract_type(), Type::named("OptionInfo"));
  let mut types = Types::default();
  OptionInfo::define(&mut types);
  assert!(types.contains_key("OptionInfo"));
}

fn sizes() -> Vec<&'static str> {
  vec!["1024", "2048"]
}

#[derive(Serialize, Options)]
#[serde(rename_all = "camelCase")]
struct Sheet {
  width: f64,
  scale: f64,
  #[option(values = sizes)]
  max_size: String,
}

impl Default for Sheet {
  fn default() -> Self {
    Sheet { width: 2048.0, scale: 0.5, max_size: "2048".to_owned() }
  }
}

#[test]
fn a_whole_number_in_a_float_field_shows_without_a_fraction() {
  let options = Sheet::options();
  assert_eq!(by_key(&options, "width").default, "2048");
  assert_eq!(by_key(&options, "scale").default, "0.5");
}

#[test]
fn values_can_come_from_a_function_in_the_code() {
  assert_eq!(by_key(&Sheet::options(), "maxSize").values, ["1024", "2048"]);
}
