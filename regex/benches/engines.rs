//! Each pattern family JavaScript code runs on a server, through `snapfire_regex` with the engine this build holds, against `regress` and the `regex` crate on the same subjects.
//!
//! `cargo bench -p snapfire_regex` benches `hybrid`; `cargo bench -p snapfire_regex --no-default-features --features regress` benches `regress` through the crate.
//!
//! * P and I: patterns that backtrack for time polynomial or exponential in the subject, at 4 KiB and 1 MiB. `regress` is left out, raw or through the crate, where it finishes no operation in 10 s: P1 to P4 at any size, I1, P5 and P6 at 1 MiB.
//! * B: `(a*)\1b`, whose cost grows faster than its subject, so the hybrid's budget ends it at 4096.
//! * O: ordinary patterns over 64 KiB of text, every match.
//! * N: ordinary patterns with backreferences over 64 KiB, every match.

use std::hint::black_box;
use std::time::Duration;

use criterion::{criterion_group, criterion_main, Criterion};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
  First,
  All,
}

struct Cell {
  name: String,
  pattern: &'static str,
  flags: &'static str,
  /// The same pattern in `regex` syntax, where the `regex` crate gives the same matches.
  regex: Option<&'static str>,
  subject: String,
  mode: Mode,
}

fn text(len: usize) -> String {
  let words = ["lorem", "ipsum", "dolor", "sit", "amet", "consectetur", "adipiscing", "elit", "sed", "do"];
  let mut out = String::new();
  let mut k: u64 = 1;
  while out.len() < len {
    k = k.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    let r = (k >> 33) as usize;
    match r % 23 {
      0 => out.push_str(&format!("user{}.name+tag@example-{}.com ", r % 997, r % 13)),
      1 => out.push_str(&format!("{}-{:02}-{:02} ", 1990 + r % 40, 1 + r % 12, 1 + r % 28)),
      2 => out.push_str(&format!("\"{}\" ", words[r % words.len()])),
      3 => out.push_str("\n  "),
      _ => {
        out.push_str(words[r % words.len()]);
        out.push(' ');
      }
    }
  }
  out.truncate(len);
  out
}

fn cells() -> Vec<Cell> {
  let mut v = Vec::new();
  // the largest subject a cell builds is two bytes past n, which keeps it inside `MAX_INPUT`
  let big = [4096usize, snapfire_regex::MAX_INPUT - 2];
  for &n in &big {
    let tag = |n: usize| if n > 4096 { "1MiB".to_owned() } else { format!("{}KiB", n >> 10) };
    v.push(Cell { name: format!("P1 \\s*\\s*$ {}", tag(n)), pattern: r"\s*\s*$", flags: "", regex: Some(r"\s*\s*$"), subject: format!("{}x", " ".repeat(n)), mode: Mode::First });
    v.push(Cell {
      name: format!("P2 (.+?)-(.+?)$ {}", tag(n)),
      pattern: r"(.+?)-(.+?)$",
      flags: "",
      regex: Some(r"(.+?)-(.+?)$"),
      subject: format!("{}\nx", "a-".repeat(n / 2)),
      mode: Mode::First,
    });
    v.push(Cell { name: format!("P3 (a|a)*b {}", tag(n)), pattern: r"(a|a)*b", flags: "", regex: Some(r"(a|a)*b"), subject: "a".repeat(n), mode: Mode::First });
    v.push(Cell { name: format!("P4 (a+)+b {}", tag(n)), pattern: r"(a+)+b", flags: "", regex: Some(r"(a+)+b"), subject: "a".repeat(n), mode: Mode::First });
    v.push(Cell { name: format!("P5 b(?:a(?<=ba*))* {}", tag(n)), pattern: r"b(?:a(?<=ba*))*", flags: "", regex: None, subject: format!("b{}", "a".repeat(n)), mode: Mode::First });
    v.push(Cell {
      name: format!("P6 c(?:a(?=a*(?<=c(a*))b))* {}", tag(n)),
      pattern: r"c(?:a(?=a*(?<=c(a*))b))*",
      flags: "",
      regex: None,
      subject: format!("c{}b", "a".repeat(n)),
      mode: Mode::First,
    });
    v.push(Cell { name: format!("I1 .*[^A-Z]|[A-Z] all {}", tag(n)), pattern: r".*[^A-Z]|[A-Z]", flags: "", regex: Some(r".*[^A-Z]|[A-Z]"), subject: "A".repeat(n), mode: Mode::All });
  }
  for &n in &[256usize, 4096] {
    v.push(Cell { name: format!("B1 (a*)\\1b {n}"), pattern: r"(a*)\1b", flags: "", regex: None, subject: "a".repeat(n), mode: Mode::First });
  }
  let t = text(64 * 1024);
  v.push(Cell { name: "O1 email all 64KiB".into(), pattern: r"[\w.+-]+@[\w-]+\.[\w.]+", flags: "", regex: Some(r"[\w.+-]+@[\w-]+\.[\w.]+"), subject: t.clone(), mode: Mode::All });
  v.push(Cell { name: "O2 date all 64KiB".into(), pattern: r"(\d{4})-(\d{2})-(\d{2})", flags: "", regex: Some(r"(\d{4})-(\d{2})-(\d{2})"), subject: t.clone(), mode: Mode::All });
  v.push(Cell { name: "O3 \\b\\w+\\b all 64KiB".into(), pattern: r"\b\w+\b", flags: "", regex: Some(r"\b\w+\b"), subject: t.clone(), mode: Mode::All });
  v.push(Cell { name: "O4 trim ^\\s+|\\s+$ all m 64KiB".into(), pattern: r"^\s+|\s+$", flags: "m", regex: Some(r"(?m)^\s+|\s+$"), subject: t.clone(), mode: Mode::All });
  v.push(Cell { name: "O5 (['\"])\\w+\\1 all 64KiB".into(), pattern: r#"(['"])\w+\1"#, flags: "", regex: None, subject: t, mode: Mode::All });
  let r = repeats(64 * 1024);
  v.push(Cell { name: "N1 \\b(\\w+)\\s+\\1\\b all 64KiB".into(), pattern: r"\b(\w+)\s+\1\b", flags: "", regex: None, subject: r.clone(), mode: Mode::All });
  v.push(Cell { name: "N2 <(\\w+)>[^<]*</\\1> all 64KiB".into(), pattern: r"<(\w+)>[^<]*</\1>", flags: "", regex: None, subject: markup(64 * 1024), mode: Mode::All });
  v.push(Cell { name: "N3 (.)\\1{3,} all 64KiB".into(), pattern: r"(.)\1{3,}", flags: "", regex: None, subject: r, mode: Mode::All });
  v
}

/// Prose with doubled words and runs of one character, for the backreference cells.
fn repeats(len: usize) -> String {
  let words = ["the", "cat", "sat", "on", "a", "mat", "and", "then", "it", "slept"];
  let mut out = String::new();
  let mut k: u64 = 7;
  while out.len() < len {
    k = k.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    let r = (k >> 33) as usize;
    let w = words[r % words.len()];
    match r % 17 {
      0 => out.push_str(&format!("{w} {w} ")),
      1 => out.push_str(&format!("{} ", "z".repeat(3 + r % 5))),
      _ => out.push_str(&format!("{w} ")),
    }
  }
  out.truncate(len);
  out
}

/// Markup with matched and mismatched tag pairs.
fn markup(len: usize) -> String {
  let tags = ["p", "div", "span", "em", "li"];
  let mut out = String::new();
  let mut k: u64 = 11;
  while out.len() < len {
    k = k.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    let r = (k >> 33) as usize;
    let (a, b) = (tags[r % tags.len()], tags[(r / 7) % tags.len()]);
    out.push_str(&format!("<{a}>text {r}</{b}> "));
  }
  out.truncate(len);
  out
}


/// The cells `regress` finishes no operation on in 10 s: P1 to P4 at any size, I1, P5 and P6 at 1 MiB.
fn regress_hangs(cell: &Cell) -> bool {
  ["P1", "P2", "P3", "P4"].iter().any(|p| cell.name.starts_with(p)) || (cell.name.ends_with("1MiB") && ["I1", "P5", "P6"].iter().any(|p| cell.name.starts_with(p)))
}

fn engines(c: &mut Criterion) {
  for cell in cells() {
    let mut group = c.benchmark_group(cell.name.clone());
    group.sample_size(10).warm_up_time(Duration::from_secs(1)).measurement_time(Duration::from_secs(3));
    match snapfire_regex::compiled(cell.pattern, cell.flags) {
      Ok(_) if snapfire_regex::ENGINE == "regress" && regress_hangs(&cell) => {}
      Ok(ours) => {
        let once = match cell.mode {
          Mode::First => ours.first(&cell.subject).map(|_| ()),
          Mode::All => ours.all(&cell.subject).map(|_| ()),
        };
        if let Err(why) = once
          && !why.contains("budget")
        {
          panic!("{}: {why}", cell.name);
        }
        group.bench_function(snapfire_regex::ENGINE, |b| {
          b.iter(|| match cell.mode {
            Mode::First => black_box(ours.first(black_box(&cell.subject)).map(|f| f.is_some() as usize)),
            Mode::All => black_box(ours.all(black_box(&cell.subject)).map(|all| all.len())),
          })
        });
      }
      Err(why) => eprintln!("{}: {} refuses the pattern: {why}", cell.name, snapfire_regex::ENGINE),
    }
    // walking every match rescans to the end from each start, so the regex crate finishes no walk over 1 MiB
    let regex_hangs = cell.name.starts_with("I1") && cell.name.ends_with("1MiB");
    if let Some(source) = cell.regex.filter(|_| !regex_hangs) {
      let re = regex::Regex::new(source).expect("the regex form compiles");
      group.bench_function("regex", |b| {
        b.iter(|| match cell.mode {
          Mode::First => black_box(re.captures(black_box(&cell.subject)).is_some() as usize),
          // `count` on the iterator finds only where each match ends, so each match is read
          Mode::All => black_box(re.captures_iter(black_box(&cell.subject)).map(|c| black_box(c).len()).fold(0, usize::wrapping_add)),
        })
      });
    }
    if !regress_hangs(&cell) {
      let re = regress::Regex::with_flags(cell.pattern, cell.flags).expect("regress compiles every cell");
      group.bench_function("regress", |b| {
        b.iter(|| match cell.mode {
          Mode::First => black_box(re.find(black_box(&cell.subject)).is_some() as usize),
          Mode::All => black_box(re.find_iter(black_box(&cell.subject)).count()),
        })
      });
    }
    group.finish();
  }
}

criterion_group!(benches, engines);
criterion_main!(benches);
