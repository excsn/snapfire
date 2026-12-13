# Usage Guide: snapfire_regex

How to compile JavaScript patterns, walk their matches, set the backtracker's budget and choose the engine.

## Table of Contents

* [Core Concepts](#core-concepts)
* [Quick Start](#quick-start)
* [Compiling a Pattern](#compiling-a-pattern)
* [Reading Matches](#reading-matches)
  * [Groups and names](#groups-and-names)
  * [Every match and lastIndex](#every-match-and-lastindex)
  * [UTF-16 indices](#utf-16-indices)
* [Setting the Budget](#setting-the-budget)
* [Choosing the Engine](#choosing-the-engine)
* [Error Handling](#error-handling)

## Core Concepts

* **Pattern**: an ECMAScript regular expression's source, as `new RegExp(source, flags)` takes it.
* **Flags**: `d`, `g`, `i`, `m`, `s`, `u`, `v` and `y`, as JavaScript reads them. `u` and `v` together are refused.
* **Regex**: a compiled pattern, shared and cached by source and flags.
* **Found**: one match as byte ranges into the subject, with each group and each name.
* **Unit**: what a pattern without `u` or `v` matches one of, a UTF-16 code unit. With either flag it is a code point.
* **Engine**: what runs a pattern, `hybrid` or `regress`, chosen by feature.
* **Tier**: inside `hybrid`, the `regex` crate, the linear engine or the backtracker.
* **Linear engine**: a lazy DFA over ASCII subjects and a PikeVM, for patterns without backreferences.
* **Backtracker**: the tier for patterns with backreferences, under the budget.
* **Budget**: the steps and the memory one search on the backtracker may take.
* **Step**: one instruction the backtracker carries out.
* **Limits**: the budget as a value, set for the process.

## Quick Start

```rust
fn main() -> Result<(), String> {
  let price = snapfire_regex::compiled(r"\B(?=(\d{3})+(?!\d))", "g")?;
  let subject = "1250000";
  let mut out = String::new();
  let mut at = 0;
  for found in price.all(subject)? {
    out.push_str(&subject[at..found.whole().start]);
    out.push(',');
    at = found.whole().end;
  }
  out.push_str(&subject[at..]);
  assert_eq!(out, "1,250,000");
  Ok(())
}
```

## Compiling a Pattern

`compiled` parses the pattern as JavaScript does and keeps it for the next call with the same source and flags:

```rust
let quoted = snapfire_regex::compiled(r#"(["'])(.+?)\1"#, "g")?;
let word = snapfire_regex::compiled(r"\bstair", "i")?;
```

A pattern JavaScript would refuse is refused with what is wrong in it:

```rust
let err = snapfire_regex::compiled("a{2,1}", "").unwrap_err();
assert!(err.contains("out of order"));
```

## Reading Matches

### Groups and names

```rust
let date = snapfire_regex::compiled(r"(?<y>\d{4})-(?<m>\d\d)", "")?;
let subject = "due 2026-10";
let found = date.first(subject)?.expect("a date");
assert_eq!(&subject[found.whole()], "2026-10");
assert_eq!(found.group(1).map(|r| &subject[r]), Some("2026"));
assert_eq!(found.named("m").map(|r| &subject[r]), Some("10"));
```

A group that did not take part is `None`. Under duplicate names, `named` answers the group that took part:

```rust
let either = snapfire_regex::compiled(r"(?:(?<x>a)|(?<x>b))\k<x>", "")?;
assert_eq!(either.first("bb")?.and_then(|f| f.named("x")), Some(0..1));
```

### Every match and lastIndex

`all` walks the subject as a global expression does, one unit past an empty match:

```rust
let ends: Vec<_> = snapfire_regex::compiled("b*", "g")?.all("abc")?.iter().map(|f| f.whole()).collect();
assert_eq!(ends, [0..0, 1..2, 2..2, 3..3]);
```

`at` starts from a UTF-16 index, as `exec` starts from `lastIndex`. With `y` the match has to start there:

```rust
let sticky = snapfire_regex::compiled("a", "y")?;
assert!(sticky.at("ba", 0)?.is_none());
assert!(sticky.at("ba", 1)?.is_some());
```

### UTF-16 indices

Ranges are bytes. `utf16_index` turns one into the index JavaScript reports:

```rust
let subject = "😀b";
let found = snapfire_regex::compiled("b", "")?.first(subject)?.unwrap();
assert_eq!(snapfire_regex::utf16_index(subject, found.whole().start), 2);
```

Without `u` or `v`, a match that would split a surrogate pair is an error, since no Rust string holds half a pair.

## Setting the Budget

The budget applies to patterns with backreferences under `hybrid`. Set it once, before serving:

```rust
snapfire_regex::set_limits(snapfire_regex::Limits { step_factor: 64, step_ceiling: 100_000_000, stack_bytes: 64 << 20 });
assert_eq!(snapfire_regex::limits().step_factor, 64);
```

A search past it ends with an error that names the budget:

```rust
let err = snapfire_regex::compiled(r"(a*)\1b", "")?.is_match(&"a".repeat(4096)).unwrap_err();
assert!(err.contains("step budget"));
```

The defaults are the values above. `regress` reads none of them.

## Choosing the Engine

`hybrid` is the default. For `regress`:

```toml
[dependencies]
snapfire_regex = { version = "0", default-features = false, features = ["regress"] }
```

`ENGINE` names the engine the build holds:

```rust
println!("{}", snapfire_regex::ENGINE); // "hybrid", "regress" or "none"
```

## Error Handling

Every call answers `Result<_, String>`. The string says what was refused, for a person to read:

```rust
match snapfire_regex::compiled(pattern, flags).and_then(|re| re.first(subject)) {
  Ok(Some(found)) => println!("{:?}", found.whole()),
  Ok(None) => println!("no match"),
  Err(why) => eprintln!("refused: {why}"),
}
```

Every engine refuses a pattern JavaScript would not compile, an unknown flag, a pattern over `MAX_PATTERN` characters, a subject over `MAX_INPUT` bytes and a match that splits a surrogate pair. `hybrid` also ends a search past the step or memory budget. `regress` also refuses a nested unbounded quantifier.
