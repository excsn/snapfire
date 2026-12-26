//! `terminal`: the text functions of the npm packages Ink applications import, `ms`, `strip-ansi`, `string-width` and `wrap-ansi`, run natively. Terminal reach: a terminal page calls them where it runs and there is no browser half.

use crate::ext::{number, option, text, Ambient, Extensions, Reach};
use crate::interp::Fail;
use snapfire_fsr_core::Value;

pub fn register(extensions: &mut Extensions) {
  extensions.register("terminal.ms", Reach::Terminal, ms);
  extensions.register("terminal.stripAnsi", Reach::Terminal, |_, args| Ok(Value::str(strip(text("terminal.stripAnsi", args, 0)?).map_err(Fail::internal)?)));
  extensions.register("terminal.stringWidth", Reach::Terminal, |_, args| Ok(Value::F64(width(text("terminal.stringWidth", args, 0)?).map_err(Fail::internal)? as f64)));
  extensions.register("terminal.wrapAnsi", Reach::Terminal, wrap_ansi);
  extensions.register("terminal.terminalLink", Reach::Terminal, terminal_link);
  extensions.register("terminal.styleAnsi", Reach::Terminal, style_ansi);
  extensions.register("terminal.ansiStyle", Reach::Terminal, ansi_style);
  extensions.register("terminal.gradient", Reach::Terminal, gradient);
}

/// The flags of a style, as `Text` names them, each with the codes that turn it on and off and the name `ansiStyle` knows it by.
const FLAGS: [(&str, &str, &str, &str); 6] = [("bold", "1", "22", "bold"), ("dimColor", "2", "22", "dim"), ("italic", "3", "23", "italic"), ("underline", "4", "24", "underline"), ("inverse", "7", "27", "inverse"), ("strikethrough", "9", "29", "strikethrough")];

const COLORS: [&str; 8] = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"];

/// The palette entry a color name stands for: `red`, `redBright`, `gray`.
fn palette(name: &str) -> Option<u8> {
  if name == "gray" || name == "grey" {
    return Some(8);
  }
  let (name, bright) = match name.strip_suffix("Bright") {
    Some(name) => (name, 8),
    None => (name, 0),
  };
  COLORS.iter().position(|known| *known == name).map(|at| at as u8 + bright)
}

/// The codes that turn on a color as `Text` takes one: a name, `#rrggbb` or `rgb(r, g, b)`. `None` for one `Text` would not draw.
fn color_codes(color: &str, background: bool) -> Option<String> {
  let color = color.trim();
  let rgb = |r: u8, g: u8, b: u8| format!("{};2;{r};{g};{b}", if background { 48 } else { 38 });
  if let Some(hex) = color.strip_prefix('#') {
    if hex.len() != 6 || !hex.is_ascii() {
      return None;
    }
    let byte = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
    return Some(rgb(byte(0)?, byte(2)?, byte(4)?));
  }
  if let Some(inner) = color.strip_prefix("rgb(").and_then(|rest| rest.strip_suffix(')')) {
    let parts: Vec<u8> = inner.split(',').map(|part| part.trim().parse().ok()).collect::<Option<_>>()?;
    return match parts[..] {
      [r, g, b] => Some(rgb(r, g, b)),
      _ => None,
    };
  }
  let entry = u16::from(palette(color)?);
  Some(match (entry < 8, background) {
    (true, false) => 30 + entry,
    (true, true) => 40 + entry,
    (false, false) => 90 + entry - 8,
    (false, true) => 100 + entry - 8,
  }.to_string())
}

/// `styleAnsi(text, style)`: `text` between the codes that turn `style` on and the ones that turn it off. Styled text inside `text` turns `style` back on where it ends and a line break stands outside the style.
fn style_ansi(_: &Ambient, args: &[Value]) -> Result<Value, Fail> {
  let what = "terminal.styleAnsi";
  let shown = text(what, args, 0)?;
  let mut pairs: Vec<(String, String)> = Vec::new();
  for (key, on, off, _) in FLAGS {
    if option(what, args, 1, key)?.is_some_and(crate::interp::truthy) {
      pairs.push((format!("\u{1b}[{on}m"), format!("\u{1b}[{off}m")));
    }
  }
  for (key, background) in [("color", false), ("backgroundColor", true)] {
    if let Some(Value::Str(color)) = option(what, args, 1, key)? {
      if let Some(codes) = color_codes(color, background) {
        pairs.push((format!("\u{1b}[{codes}m"), format!("\u{1b}[{}m", if background { 49 } else { 39 })));
      }
    }
  }
  if pairs.is_empty() || shown.is_empty() {
    return Ok(Value::str(shown));
  }
  let mut inner = shown.to_owned();
  for (on, off) in &pairs {
    if inner.contains(off.as_str()) {
      inner = inner.replace(off.as_str(), &format!("{off}{on}"));
    }
  }
  let on: String = pairs.iter().map(|(on, _)| on.as_str()).collect();
  let off: String = pairs.iter().rev().map(|(_, off)| off.as_str()).collect();
  let mut out = on.clone();
  let mut rest = inner.as_str();
  while let Some(at) = rest.find('\n') {
    let line = rest[..at].strip_suffix('\r');
    out.push_str(line.unwrap_or(&rest[..at]));
    out.push_str(&off);
    out.push_str(if line.is_some() { "\r\n" } else { "\n" });
    out.push_str(&on);
    rest = &rest[at + 1..];
  }
  out.push_str(rest);
  out.push_str(&off);
  Ok(Value::str(out))
}

/// The key of a style that `name` sets and the color it sets it to, `None` for a flag it turns on. `None` for a name that is no style.
pub fn ansi_style_named(name: &str) -> Option<(&'static str, Option<String>)> {
  if let Some((key, ..)) = FLAGS.iter().find(|(.., known)| *known == name) {
    return Some((key, None));
  }
  if palette(name).is_some() {
    return Some(("color", Some(name.to_owned())));
  }
  let rest = name.strip_prefix("bg").filter(|rest| rest.starts_with(|c: char| c.is_ascii_uppercase()))?;
  let color = format!("{}{}", rest[..1].to_ascii_lowercase(), &rest[1..]);
  palette(&color).map(|_| ("backgroundColor", Some(color)))
}

/// `ansiStyle(name, base)`: `base` with the style `name` stands for set on it, `undefined` for a name that is no style. A name is a color such as `red` or `redBright`, a background such as `bgRed` or a flag: `bold`, `dim`, `italic`, `underline`, `inverse` and `strikethrough`.
fn ansi_style(_: &Ambient, args: &[Value]) -> Result<Value, Fail> {
  let what = "terminal.ansiStyle";
  let Some((key, color)) = ansi_style_named(text(what, args, 0)?) else { return Ok(Value::Undefined) };
  let value = color.map_or(Value::Bool(true), Value::str);
  let mut fields: Vec<(String, Value)> = match args.get(1) {
    None | Some(Value::Null | Value::Undefined) => Vec::new(),
    Some(Value::Map(map)) => map.iter().map(|(key, value)| (key.to_string(), value.clone())).collect(),
    Some(_) => return Err(Fail::internal(format!("{what} takes a style as argument 2"))),
  };
  match fields.iter_mut().find(|(held, _)| held == key) {
    Some((_, held)) => *held = value,
    None => fields.push((key.to_owned(), value)),
  }
  Ok(Value::Map(fields.into_iter().collect()))
}

/// `ms(x, { long })`: a number of milliseconds as `1m` or `1 minute`, a string such as `2 days` as milliseconds, null for one it cannot read.
fn ms(_: &Ambient, args: &[Value]) -> Result<Value, Fail> {
  let what = "terminal.ms";
  let long = option(what, args, 1, "long")?.is_some_and(crate::interp::truthy);
  match args.first() {
    Some(Value::Str(s)) if !s.is_empty() => Ok(parse_ms(s).map_or(Value::Null, Value::F64)),
    Some(Value::Int(_) | Value::UInt(_) | Value::F64(_) | Value::F32(_)) if number(what, args, 0)?.is_finite() => Ok(Value::str(format_ms(number(what, args, 0)?, long))),
    other => Err(Fail::internal(format!("{what}: val is not a non-empty string or a valid number. val={}", other.map(|v| crate::interp::stringify(v).unwrap_or_default()).unwrap_or_default()))),
  }
}

/// `terminalLink(text, url, { fallback })` as `terminal-link` 3 answers where the terminal draws no links, which FSR's does not yet: the text with the address after it in brackets, set off by zero-width spaces so a terminal that links addresses on its own leaves the bracket out; the text alone when `fallback` is false.
fn terminal_link(_: &Ambient, args: &[Value]) -> Result<Value, Fail> {
  let what = "terminal.terminalLink";
  let (shown, url) = (text(what, args, 0)?, text(what, args, 1)?);
  match option(what, args, 2, "fallback")? {
    Some(Value::Bool(false)) => Ok(Value::str(shown)),
    None | Some(Value::Bool(true) | Value::Null | Value::Undefined) => Ok(Value::str(format!("{shown} (\u{200b}{url}\u{200b})"))),
    Some(_) => Err(Fail::internal(format!("{what}: a `fallback` that is not true or false; write the text it would answer in place of the call"))),
  }
}

// The gradient below follows tinygradient 2.0.1 (MIT, Copyright (c) 2014-2025 Damien Sorel), the colour conversions of tinycolor2 (MIT, Copyright (c) Brian Grinstead) and `multiline` of gradient-string 3.0.0 (MIT, Copyright (c) 2017 Boris K).

/// A colour of a gradient as red, green and blue from 0 to 255, each a fraction between its stops.
type Rgb = [f64; 3];

/// A colour a gradient takes: `#rgb`, `#rrggbb` or `rgb(r, g, b)`.
fn gradient_colour(written: &str) -> Option<Rgb> {
  let written = written.trim();
  if let Some(hex) = written.strip_prefix('#').filter(|hex| hex.is_ascii()) {
    let byte = |text: &str| u8::from_str_radix(text, 16).ok().map(f64::from);
    return match hex.len() {
      3 => Some([byte(&hex[0..1].repeat(2))?, byte(&hex[1..2].repeat(2))?, byte(&hex[2..3].repeat(2))?]),
      6 => Some([byte(&hex[0..2])?, byte(&hex[2..4])?, byte(&hex[4..6])?]),
      _ => None,
    };
  }
  let inner = written.strip_prefix("rgb(")?.strip_suffix(')')?;
  let parts: Vec<f64> = inner.split(',').map(|part| part.trim().parse::<u8>().ok().map(f64::from)).collect::<Option<_>>()?;
  match parts[..] {
    [r, g, b] => Some([r, g, b]),
    _ => None,
  }
}

/// tinycolor's `rgbToHsv` with the hue in degrees, as its `toHsv` answers.
fn to_hsv([r, g, b]: Rgb) -> [f64; 3] {
  let (r, g, b) = (r / 255.0, g / 255.0, b / 255.0);
  let (max, min) = (r.max(g).max(b), r.min(g).min(b));
  let d = max - min;
  let s = if max == 0.0 { 0.0 } else { d / max };
  let h = if max == min {
    0.0
  } else if max == r {
    (g - b) / d + if g < b { 6.0 } else { 0.0 }
  } else if max == g {
    (b - r) / d + 2.0
  } else {
    (r - g) / d + 4.0
  };
  [h / 6.0 * 360.0, s, max]
}

/// tinycolor's reading of `{ h, s, v }`: a saturation and a value up to 1 are read as percentages cut to two places, then `hsvToRgb`.
fn from_hsv([h, s, v]: [f64; 3]) -> Rgb {
  let percent = |n: f64| {
    let n = if n <= 1.0 { n * 100.0 } else { n };
    let n = (n.clamp(0.0, 100.0) * 100.0).trunc() / 100.0;
    if (n - 100.0).abs() < 0.000001 { 1.0 } else { (n % 100.0) / 100.0 }
  };
  let h = h.clamp(0.0, 360.0);
  let h = (if (h - 360.0).abs() < 0.000001 { 1.0 } else { (h % 360.0) / 360.0 }) * 6.0;
  let (s, v) = (percent(s), percent(v));
  let i = h.floor();
  let f = h - i;
  let (p, q, t) = (v * (1.0 - s), v * (1.0 - f * s), v * (1.0 - (1.0 - f) * s));
  let (r, g, b) = match (i as i64).rem_euclid(6) {
    0 => (v, t, p),
    1 => (q, v, p),
    2 => (p, v, t),
    3 => (p, q, v),
    4 => (t, p, v),
    _ => (v, p, q),
  };
  [r * 255.0, g * 255.0, b * 255.0]
}

/// tinygradient's `interpolate` for one channel: a value under zero wraps up by `max` and one that is not a fraction wraps at `max`.
fn stepped(step: f64, start: f64, i: f64, max: f64) -> f64 {
  let value = step * i + start;
  if value < 0.0 {
    value + max
  } else if max != 1.0 {
    value % max
  } else {
    value
  }
}

/// tinygradient's `interpolateRgb`: `from` and the colours after it up to `to`, which is left out.
fn between_rgb(from: Rgb, to: Rgb, steps: usize) -> Vec<Rgb> {
  let step: Vec<f64> = (0..3).map(|k| if steps == 0 { 0.0 } else { (to[k] - from[k]) / steps as f64 }).collect();
  let mut out = vec![from];
  for i in 1..steps {
    out.push([stepped(step[0], from[0], i as f64, 256.0), stepped(step[1], from[1], i as f64, 256.0), stepped(step[2], from[2], i as f64, 256.0)]);
  }
  out
}

/// tinygradient's `interpolateHsv`: the same through hue, saturation and value, the hue turning the short way or the long way. A grey end has no hue, so the colours are taken through red, green and blue.
fn between_hsv(from: Rgb, to: Rgb, steps: usize, long: bool) -> Vec<Rgb> {
  let (start, end) = (to_hsv(from), to_hsv(to));
  if start[1] == 0.0 || end[1] == 0.0 {
    return between_rgb(from, to, steps);
  }
  let shortest = (start[0] < end[0] && end[0] - start[0] < 180.0) || (start[0] > end[0] && start[0] - end[0] > 180.0);
  let trigonometric = (long && shortest) || (!long && !shortest);
  let diff = if (start[0] <= end[0] && !trigonometric) || (start[0] >= end[0] && trigonometric) {
    end[0] - start[0]
  } else if trigonometric {
    360.0 - end[0] + start[0]
  } else {
    360.0 - start[0] + end[0]
  };
  let per = |k: usize| if steps == 0 { 0.0 } else { (end[k] - start[k]) / steps as f64 };
  let hue = (if trigonometric { -1.0 } else { 1.0 }) * diff.abs() / steps as f64;
  let mut out = vec![from];
  for i in 1..steps {
    out.push(from_hsv([stepped(hue, start[0], i as f64, 360.0), stepped(per(1), start[1], i as f64, 1.0), stepped(per(2), start[2], i as f64, 1.0)]));
  }
  out
}

/// tinygradient's `computeSubsteps`: how many colours each pair of neighbouring stops is given, `steps` in all with the last stop.
fn substeps(stops: usize, steps: usize) -> Vec<usize> {
  let mut out: Vec<usize> = (1..stops).map(|_| (((steps - 1) as f64) / (stops - 1) as f64).round().max(1.0) as usize).collect();
  let mut total: usize = 1 + out.iter().sum::<usize>();
  while total != steps {
    if total < steps {
      let least = *out.iter().min().expect("two stops at least");
      let at = out.iter().position(|n| *n == least).expect("the least is among them");
      out[at] += 1;
      total += 1;
    } else {
      let most = *out.iter().max().expect("two stops at least");
      let at = out.iter().position(|n| *n == most).expect("the most is among them");
      out[at] -= 1;
      total -= 1;
    }
  }
  out
}

/// `gradient(text, colors, { interpolation, hsvSpin })`: what gradient-string's `multiline` answers. Each line is coloured from the first colour on, one colour a character, the colours spread over the longest line through the stops. `interpolation` is `rgb` or `hsv` and `hsvSpin` is `short` or `long`. Each character stands between the codes of its colour as 24-bit.
fn gradient(_: &Ambient, args: &[Value]) -> Result<Value, Fail> {
  let what = "terminal.gradient";
  let shown = text(what, args, 0)?;
  let Some(Value::Seq(written)) = args.get(1) else { return Err(Fail::internal(format!("{what}: the colours are a list, `[\"#ff0000\", \"#0000ff\"]`"))) };
  let mut stops: Vec<Rgb> = Vec::new();
  for colour in written.iter() {
    let Value::Str(colour) = colour else { return Err(Fail::internal(format!("{what}: a colour is a string, `#rgb`, `#rrggbb` or `rgb(r, g, b)`"))) };
    stops.push(gradient_colour(colour).ok_or_else(|| Fail::internal(format!("{what}: `{colour}` is not a colour this reads; a colour is `#rgb`, `#rrggbb` or `rgb(r, g, b)`")))?);
  }
  if stops.len() < 2 {
    return Err(Fail::internal(format!("{what}: a gradient runs between two colours at least")));
  }
  let word = |key: &str, default: &str| -> Result<String, Fail> {
    match option(what, args, 2, key)? {
      None => Ok(default.to_owned()),
      Some(Value::Str(word)) => Ok(word.to_ascii_lowercase()),
      Some(_) => Err(Fail::internal(format!("{what}: `{key}` is a word"))),
    }
  };
  let hsv = match word("interpolation", "rgb")?.as_str() {
    "rgb" => false,
    "hsv" => true,
    other => return Err(Fail::internal(format!("{what}: `interpolation` is `rgb` or `hsv`, got `{other}`"))),
  };
  let long = match word("hsvSpin", "short")?.as_str() {
    "short" => false,
    "long" => true,
    other => return Err(Fail::internal(format!("{what}: `hsvSpin` is `short` or `long`, got `{other}`"))),
  };
  let lines: Vec<&str> = shown.split('\n').collect();
  let steps = lines.iter().map(|line| line.encode_utf16().count()).max().unwrap_or(0).max(stops.len());
  let mut colours: Vec<Rgb> = Vec::with_capacity(steps);
  for (pair, count) in substeps(stops.len(), steps).into_iter().enumerate() {
    colours.extend(match hsv {
      true => between_hsv(stops[pair], stops[pair + 1], count, long),
      false => between_rgb(stops[pair], stops[pair + 1], count),
    });
  }
  colours.push(stops[stops.len() - 1]);
  let byte = |channel: f64| channel.clamp(0.0, 255.0).round() as u8;
  let mut out = String::with_capacity(shown.len() * 20);
  for (at, line) in lines.iter().enumerate() {
    if at > 0 {
      out.push('\n');
    }
    for (column, c) in line.chars().enumerate() {
      let [r, g, b] = colours.get(column).copied().unwrap_or([0.0, 0.0, 0.0]);
      out.push_str(&format!("\u{1b}[38;2;{};{};{}m{c}\u{1b}[39m", byte(r), byte(g), byte(b)));
    }
  }
  Ok(Value::str(out))
}

/// `wrapAnsi(s, columns, { hard, trim, wordWrap })`.
fn wrap_ansi(_: &Ambient, args: &[Value]) -> Result<Value, Fail> {
  let what = "terminal.wrapAnsi";
  let flag = |key: &str, default: bool| -> Result<bool, Fail> { Ok(option(what, args, 2, key)?.map_or(default, crate::interp::truthy)) };
  let columns = number(what, args, 1)?.max(0.0) as usize;
  Ok(Value::str(wrap(text(what, args, 0)?, columns, flag("hard", false)?, flag("trim", true)?, flag("wordWrap", true)?).map_err(Fail::internal)?))
}


use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// `ansi-regex` 6.1's pattern: CSI and OSC sequences, terminated by BEL, `ESC \` or ST.
const ANSI: &str = r"[\u001B\u009B][[\]()#;?]*(?:(?:(?:(?:;[-a-zA-Z\d\/#&.:=?%@~_]+)*|[a-zA-Z\d]+(?:;[-a-zA-Z\d\/#&.:=?%@~_]*)*)?(?:\u0007|\u001B\|\u009C))|(?:(?:\d{1,4}(?:;\d{0,4})*)?[\dA-PR-TZcf-nq-uy=><~]))";

/// `stripAnsi(s)`. The error names what the regular expression engine refused, a build without one included.
pub fn strip(s: &str) -> Result<String, String> {
  let found = snapfire_regex::compiled(ANSI, "")?.all(s)?;
  let mut out = String::with_capacity(s.len());
  let mut at = 0;
  for m in found {
    let whole = m.whole();
    out.push_str(&s[at..whole.start]);
    at = whole.end;
  }
  out.push_str(&s[at..]);
  Ok(out)
}

/// `stringWidth(s)`: the columns `s` takes once its escape codes are gone, each grapheme cluster as wide as its widest form up to two; a control character or a cluster of marks alone takes none.
pub fn width(s: &str) -> Result<usize, String> {
  let plain = strip(s)?;
  Ok(
    plain
      .graphemes(true)
      .map(|cluster| match cluster.chars().next() {
        Some(c) if c.is_control() => 0,
        _ => cluster.width().min(2),
      })
      .sum(),
  )
}

/// `wrapAnsi(s, columns, { hard, trim, wordWrap })` as `wrap-ansi` 9 lays out the rows. Escape codes stay where they stand; a style is not reopened on the next row as `wrap-ansi` does.
pub fn wrap(s: &str, columns: usize, hard: bool, trim: bool, word_wrap: bool) -> Result<String, String> {
  let s: String = s.nfc().collect();
  Ok(s.replace("\r\n", "\n").split('\n').map(|line| wrap_line(line, columns, hard, trim, word_wrap)).collect::<Result<Vec<_>, _>>()?.join("\n"))
}

fn wrap_line(line: &str, columns: usize, hard: bool, trim: bool, word_wrap: bool) -> Result<String, String> {
  if trim && line.trim_matches(is_js_space).is_empty() {
    return Ok(String::new());
  }
  let words: Vec<&str> = line.split(' ').collect();
  let lengths: Vec<usize> = words.iter().map(|w| width(w)).collect::<Result<_, _>>()?;
  let mut rows = vec![String::new()];
  for (index, word) in words.iter().enumerate() {
    if trim {
      let last = rows.last_mut().expect("a row");
      *last = last.trim_start_matches(is_js_space).to_owned();
    }
    let mut row_length = width(rows.last().expect("a row"))?;
    if index != 0 {
      if row_length >= columns && (!word_wrap || !trim) {
        rows.push(String::new());
        row_length = 0;
      }
      if row_length > 0 || !trim {
        rows.last_mut().expect("a row").push(' ');
        row_length += 1;
      }
    }
    let length = lengths[index];
    if hard && length > columns {
      let (length, columns_i, row) = (length as i64, columns.max(1) as i64, row_length as i64);
      let remaining = columns_i - row;
      let starting_here = 1 + (length - remaining - 1).div_euclid(columns_i);
      let starting_next = (length - 1).div_euclid(columns_i);
      if starting_next < starting_here {
        rows.push(String::new());
      }
      wrap_word(&mut rows, word, columns)?;
      continue;
    }
    if row_length + length > columns && row_length > 0 && length > 0 {
      if !word_wrap && row_length < columns {
        wrap_word(&mut rows, word, columns)?;
        continue;
      }
      rows.push(String::new());
    }
    if row_length + length > columns && !word_wrap {
      wrap_word(&mut rows, word, columns)?;
      continue;
    }
    rows.last_mut().expect("a row").push_str(word);
  }
  if trim {
    rows = rows.iter().map(|row| trim_spaces_right(row)).collect::<Result<_, _>>()?;
  }
  Ok(rows.join("\n"))
}

/// `wrap-ansi`'s `wrapWord`: `word` cut into the rows by code point, an escape sequence taking no column.
fn wrap_word(rows: &mut Vec<String>, word: &str, columns: usize) -> Result<(), String> {
  let characters: Vec<char> = word.chars().collect();
  let mut inside_escape = false;
  let mut inside_link = false;
  let mut visible = width(rows.last().expect("a row"))?;
  for (index, &character) in characters.iter().enumerate() {
    let length = width(character.encode_utf8(&mut [0; 4]))?;
    if visible + length <= columns {
      rows.last_mut().expect("a row").push(character);
    } else {
      rows.push(character.to_string());
      visible = 0;
    }
    if character == '\u{1b}' || character == '\u{9b}' {
      inside_escape = true;
      inside_link = characters.get(index + 1..index + 5).is_some_and(|next| next == [']', '8', ';', ';']);
    }
    if inside_escape {
      if inside_link {
        if character == '\u{7}' {
          inside_escape = false;
          inside_link = false;
        }
      } else if character == 'm' {
        inside_escape = false;
      }
      continue;
    }
    visible += length;
    if visible == columns && index + 1 < characters.len() {
      rows.push(String::new());
      visible = 0;
    }
  }
  if visible == 0 && rows.len() > 1 && !rows.last().expect("a row").is_empty() {
    let last = rows.pop().expect("a row");
    rows.last_mut().expect("a row").push_str(&last);
  }
  Ok(())
}

/// The row without its trailing spaces, an escape sequence after them kept.
fn trim_spaces_right(row: &str) -> Result<String, String> {
  let words: Vec<&str> = row.split(' ').collect();
  let mut last = words.len();
  while last > 0 && width(words[last - 1])? == 0 {
    last -= 1;
  }
  if last == words.len() {
    return Ok(row.to_owned());
  }
  Ok(words[..last].join(" ") + &words[last..].concat())
}

/// JavaScript's `trim` whitespace.
fn is_js_space(c: char) -> bool {
  c.is_whitespace() || c == '\u{feff}'
}

/// The `ms` package's `parse`: a number with an optional unit, `2 days`, `-.5h`, `100`.
fn parse_ms(s: &str) -> Option<f64> {
  if s.encode_utf16().count() > 100 {
    return None;
  }
  let lower = s.to_ascii_lowercase();
  let digits = lower.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).unwrap_or(lower.len());
  let (value, rest) = lower.split_at(digits);
  let number_shape = {
    let unsigned = value.strip_prefix('-').unwrap_or(value);
    let (whole, fraction) = unsigned.split_once('.').map_or((unsigned, None), |(w, f)| (w, Some(f)));
    whole.chars().all(|c| c.is_ascii_digit()) && match fraction {
      Some(f) => !f.is_empty() && f.chars().all(|c| c.is_ascii_digit()),
      None => !whole.is_empty(),
    }
  };
  if !number_shape {
    return None;
  }
  let n: f64 = value.parse().ok()?;
  const S: f64 = 1000.0;
  const M: f64 = S * 60.0;
  const H: f64 = M * 60.0;
  const D: f64 = H * 24.0;
  let unit = match rest.trim_start_matches(' ') {
    "years" | "year" | "yrs" | "yr" | "y" => D * 365.25,
    "weeks" | "week" | "w" => D * 7.0,
    "days" | "day" | "d" => D,
    "hours" | "hour" | "hrs" | "hr" | "h" => H,
    "minutes" | "minute" | "mins" | "min" | "m" => M,
    "seconds" | "second" | "secs" | "sec" | "s" => S,
    "milliseconds" | "millisecond" | "msecs" | "msec" | "ms" | "" => 1.0,
    _ => return None,
  };
  Some(n * unit)
}

/// The `ms` package's `format`: the largest unit the magnitude reaches, rounded as `Math.round` rounds.
fn format_ms(ms: f64, long: bool) -> String {
  const UNITS: [(f64, &str, &str); 4] = [(86_400_000.0, "d", "day"), (3_600_000.0, "h", "hour"), (60_000.0, "m", "minute"), (1000.0, "s", "second")];
  let round = |x: f64| (x + 0.5).floor();
  for (size, short, name) in UNITS {
    if ms.abs() >= size {
      let n = crate::interp::number_text(round(ms / size));
      return match long {
        true => format!("{n} {name}{}", if ms.abs() >= size * 1.5 { "s" } else { "" }),
        false => format!("{n}{short}"),
      };
    }
  }
  match long {
    true => format!("{} ms", crate::interp::number_text(ms)),
    false => format!("{}ms", crate::interp::number_text(ms)),
  }
}

