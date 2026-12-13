# snapfire_regex

[![Crates.io](https://img.shields.io/crates/v/snapfire_regex.svg)](https://crates.io/crates/snapfire_regex)
[![Docs.rs](https://docs.rs/snapfire_regex/badge.svg)](https://docs.rs/snapfire_regex)
[![License: MPL-2.0](https://img.shields.io/badge/License-MPL%202.0-brightgreen.svg)](https://opensource.org/licenses/MPL-2.0)

**snapfire_regex** runs JavaScript regular expressions on a server, with JavaScript's meaning and a bound on what one search can cost. A pattern means what V8 says it means: UTF-16 code units without `u`, case folding by `Canonicalize` or simple case folding, lookbehind, named and duplicate named groups, modifiers and `v` set notation. A request field cannot hold a server thread for minutes, whatever pattern the application wrote.

SnapFire FSR's host matches with it. It stands alone for any server that runs patterns written for JavaScript.

* The task guide is [README.USAGE.md](README.USAGE.md).
* The call surface is [API_REFERENCE.md](API_REFERENCE.md).

## Two engines, one at a time

You pick the engine with a feature. The two are exclusive and a build with both does not compile.

* `hybrid`, on by default, sends each pattern to the fastest engine that gives JavaScript's answer:
  * the `regex` crate, when the pattern means the same there;
  * a lazy DFA and a PikeVM for the other patterns without backreferences, in time linear in the subject;
  * a backtracker for patterns with backreferences, under a step budget and a memory budget.
* `regress` runs every pattern on [regress](https://crates.io/crates/regress). It has no budget, so the crate refuses a pattern with a nested unbounded quantifier such as `(a+)+`.

A build with neither compiles. It refuses every pattern, naming both features. Every engine refuses a pattern over 1,024 characters and a subject over 1 MiB.

## What the budget does

Only patterns with backreferences can backtrack under `hybrid`. Everything else runs in time linear in the subject, `(a+)+b`, `(a|a)*b` and `\s*\s*$` included.

A search on the backtracker may take `step_factor × instructions × (subject length + 1)` steps and never more than `step_ceiling`. The defaults are 64 and 100,000,000. At about 4.5 ns a step, a runaway search over a 1 MiB subject ends with an error in under half a second. Ordinary patterns with backreferences, such as `\b(\w+)\s+\1\b` or `<(\w+)>[^<]*</\1>`, finish well inside a budget of 1. The limit costs them under 1%.

Patterns whose cost grows faster than the subject are what reach it. `(a*)\1b` over 256 `a`s needs a factor of 37.

## Install

```toml
[dependencies]
snapfire_regex = "0"
```

For regress instead:

```toml
[dependencies]
snapfire_regex = { version = "0", default-features = false, features = ["regress"] }
```

## A first match

```rust
let re = snapfire_regex::compiled(r"(?<year>\d{4})-(?<month>\d\d)", "g")?;
for found in re.all("2026-10 and 1999-01")? {
  println!("{:?} {:?}", found.named("year"), found.named("month"));
}
```

## Checked against JavaScript

The crate's tests run random patterns, flags and subjects against QuickJS and against regress, over every engine the hybrid holds. A pattern that QuickJS runs and the crate refuses fails the test.

## License

MPL-2.0.
