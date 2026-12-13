# API Reference: snapfire_regex

JavaScript regular expressions for a server, on the `hybrid` or the `regress` engine.

## Contents

* [1. Compiling](#1-compiling)
  * [compiled](#compiled)
  * [Regex](#regex)
  * [Constants](#constants)
* [2. Matches](#2-matches)
  * [Found](#found)
  * [utf16_index](#utf16_index)
* [3. Budget](#3-budget)
  * [Limits](#limits)
* [4. Features](#4-features)
* [5. Error Handling](#5-error-handling)

## 1. Compiling

### compiled

* `compiled(pattern: &str, flags: &str) -> Result<Arc<Regex>, String>`: the compiled pattern, cached by source and flags, 512 at most.
* Flags are any of `dgimsuvy`. `u` and `v` together, a flag given twice and any other flag are refused.

### Regex

A compiled pattern.

* `is_match(&self, subject: &str) -> Result<bool, String>`
* `first(&self, subject: &str) -> Result<Option<Found>, String>`
* `all(&self, subject: &str) -> Result<Vec<Found>, String>`: every match left to right, one unit past an empty match.
* `at(&self, subject: &str, from: usize) -> Result<Option<Found>, String>`: the first match at or after the UTF-16 index `from`. With `y` it must start at `from`.
* Without `u` or `v`, a subject holding a character past U+FFFF is matched as UTF-16 code units.

### Constants

* `MAX_PATTERN: usize = 1024`: the longest pattern compiled, in characters.
* `MAX_INPUT: usize = 1 << 20`: the longest subject matched, in bytes.
* `ENGINE: &str`: `"hybrid"`, `"regress"` or `"none"`, the engine the build holds.

## 2. Matches

### Found

One match as byte ranges into the subject. `#[derive(Debug, Clone, PartialEq, Eq)]`.

* `whole(&self) -> Range<usize>`
* `len(&self) -> usize`: the number of groups, the whole match counted.
* `is_empty(&self) -> bool`: always `false`.
* `group(&self, index: usize) -> Option<Range<usize>>`: `None` for a group that did not take part.
* `named(&self, name: &str) -> Option<Range<usize>>`: under duplicate names, the group that took part.
* `has_names(&self) -> bool`
* `texts<'a, 's: 'a>(&'a self, subject: &'s str) -> impl Iterator<Item = Option<&'s str>> + 'a`

### utf16_index

* `utf16_index(s: &str, byte: usize) -> usize`: a UTF-8 byte offset into `s` as a UTF-16 index.

## 3. Budget

### Limits

The budget of one search by the `hybrid` engine's backtracker, which runs the patterns with backreferences. `#[derive(Debug, Clone, Copy, PartialEq, Eq)]`.

* `step_factor: u64`: steps per instruction of the pattern per unit of the subject plus one. Default 64.
* `step_ceiling: u64`: the most steps a search takes whatever the subject's length. Default 100,000,000.
* `stack_bytes: usize`: the most bytes of backtracking frames a search holds. Default 64 MiB.
* `set_limits(limits: Limits)`: the budget for every later search in the process.
* `limits() -> Limits`: the budget in force.

## 4. Features

| Feature | Default | Engine |
| --- | --- | --- |
| `hybrid` | on | The `regex` crate where a pattern means the same there, a lazy DFA and a PikeVM for other patterns without backreferences, the budgeted backtracker for patterns with them |
| `regress` | off | `regress` for every pattern, with no budget |

* `hybrid` and `regress` together do not compile.
* With neither, `compiled` refuses every pattern.

## 5. Error Handling

Every error is a `String` naming what was refused:

* a pattern JavaScript would not compile, prefixed `a pattern JavaScript would not compile:`;
* a flag outside `dgimsuvy`, as ``the flag `q` ``;
* a pattern over `MAX_PATTERN` characters or a subject over `MAX_INPUT` bytes;
* a match without `u` or `v` that splits a surrogate pair;
* under `hybrid`, a search past `step_ceiling` or `step_factor` as `... ran past its step budget`;
* under `hybrid`, a search past `stack_bytes` as `... ran past its backtracking memory budget`;
* under `regress`, an unbounded quantifier over a group with an alternative made only of repeating atoms, as `a nested quantifier, ...`;
* with neither engine, every pattern, naming `regex_hybrid` and `regex_regress`.
