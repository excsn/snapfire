//! A route pattern such as `/posts/{id}` or `/docs/{*rest}` and the directory names under `routes/` it is made from.

/// One segment of a route pattern, the text between two slashes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Segment<'p> {
  /// Text a path has as it is written.
  Fixed(&'p str),
  /// `{name}`: any one segment of a path.
  Param(&'p str),
  /// `{*name}`: the rest of a path.
  Rest(&'p str),
}

impl<'p> Segment<'p> {
  /// What `segment`, the text between two slashes of a pattern, is.
  pub fn of(segment: &'p str) -> Self {
    match segment.strip_prefix('{').and_then(|inner| inner.strip_suffix('}')) {
      Some(inner) => match inner.strip_prefix('*') {
        Some(name) => Segment::Rest(name),
        None => Segment::Param(inner),
      },
      None => Segment::Fixed(segment),
    }
  }

  /// What a directory under `routes/` named `name` adds to a pattern: `[id]` is a parameter, `[...rest]` the rest of a path and any other name is itself. `None` for a `(group)`, which adds nothing.
  pub fn of_dir(name: &'p str) -> Option<Self> {
    if name.starts_with('(') && name.ends_with(')') {
      return None;
    }
    Some(match name.strip_prefix('[').and_then(|inner| inner.strip_suffix(']')) {
      Some(inner) => match inner.strip_prefix("...") {
        Some(rest) => Segment::Rest(rest),
        None => Segment::Param(inner),
      },
      None => Segment::Fixed(name),
    })
  }

  /// The parameter the segment names. `None` for fixed text.
  pub fn param(self) -> Option<&'p str> {
    match self {
      Segment::Param(name) | Segment::Rest(name) => Some(name),
      Segment::Fixed(_) => None,
    }
  }
}

impl std::fmt::Display for Segment<'_> {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match self {
      Segment::Fixed(text) => f.write_str(text),
      Segment::Param(name) => write!(f, "{{{name}}}"),
      Segment::Rest(name) => write!(f, "{{*{name}}}"),
    }
  }
}

/// What a directory under `routes/` named `name` adds to a route's id: `$id` for `[id]` and `[...id]`, the name itself for a `(group)` and the name with each `.` as `~` for any other.
pub fn id_part(name: &str) -> String {
  match Segment::of_dir(name) {
    None => name.to_owned(),
    Some(Segment::Param(param) | Segment::Rest(param)) => format!("${param}"),
    Some(Segment::Fixed(text)) => text.replace('.', "~"),
  }
}

/// The segments of `pattern`, in order. The root pattern `/` has none.
pub fn segments(pattern: &str) -> impl Iterator<Item = Segment<'_>> {
  pattern.split('/').filter(|segment| !segment.is_empty()).map(Segment::of)
}

/// Whether `pattern` has a parameter, so it names more than one path.
pub fn has_params(pattern: &str) -> bool {
  segments(pattern).any(|segment| segment.param().is_some())
}

/// `pattern` split after its `{*rest}` segment, when anything follows it.
pub fn after_rest(pattern: &str) -> Option<(&str, &str)> {
  let start = pattern.find("{*")?;
  let end = start + pattern[start..].find('}')? + 1;
  (end < pattern.len()).then(|| pattern.split_at(end))
}

#[cfg(test)]
mod tests {
  use super::*;

  /// DEFECTS 1.416.
  #[test]
  fn a_pattern_reads_back_as_the_segments_it_was_written_from() {
    let written: Vec<String> = ["posts", "[id]", "(admin)", "[...rest]", "a.b"].into_iter().filter_map(Segment::of_dir).map(|segment| segment.to_string()).collect();
    assert_eq!(written, ["posts", "{id}", "{*rest}", "a.b"]);
    let pattern = format!("/{}", written.join("/"));
    assert_eq!(segments(&pattern).collect::<Vec<_>>(), [Segment::Fixed("posts"), Segment::Param("id"), Segment::Rest("rest"), Segment::Fixed("a.b")]);
    assert_eq!(segments(&pattern).filter_map(Segment::param).collect::<Vec<_>>(), ["id", "rest"]);
    assert!(has_params(&pattern) && !has_params("/posts/new") && !has_params("/"));
    assert_eq!(segments("/").count(), 0);
    assert_eq!(["posts", "[id]", "(admin)", "[...rest]", "a.b"].map(id_part), ["posts", "$id", "(admin)", "$rest", "a~b"]);
  }

  #[test]
  fn a_pattern_splits_after_its_rest_segment_only_when_more_follows() {
    assert_eq!(after_rest("/docs/{*rest}/opengraph-image"), Some(("/docs/{*rest}", "/opengraph-image")));
    assert_eq!(after_rest("/docs/{*rest}"), None);
    assert_eq!(after_rest("/docs/{id}/edit"), None);
  }
}
