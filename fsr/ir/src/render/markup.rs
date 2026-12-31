//! Whose server markup a render matches. A component is written the way the
//! framework that hydrates it would write it, at the major the application
//! vendors. Markup nothing hydrates follows the renderer's own rules.

use std::borrow::Cow;

use snapfire_fsr_core::Value;

use super::react::{self, ReactMajor};
use super::svelte::SvelteMajor;
use super::vue::VueMajor;
use super::BOOLEAN;
use crate::ast::Owner;

/// The frameworks an application vendors, each at the major whose markup the
/// renderer writes. A framework left `None` is one the application does not
/// vendor, so a component it would hydrate is written as plain markup.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Frameworks {
  pub react: Option<ReactMajor>,
  pub vue: Option<VueMajor>,
  pub svelte: Option<SvelteMajor>,
}

impl Frameworks {
  pub fn react(mut self, react: Option<ReactMajor>) -> Self {
    self.react = react;
    self
  }

  pub fn vue(mut self, vue: Option<VueMajor>) -> Self {
    self.vue = vue;
    self
  }

  pub fn svelte(mut self, svelte: Option<SvelteMajor>) -> Self {
    self.svelte = svelte;
    self
  }
}

/// The rules a render is under at one point in the tree.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Markup {
  /// Nothing hydrates this markup, so there is no framework to agree with.
  #[default]
  Plain,
  React(ReactMajor),
  Vue(VueMajor),
  Svelte(SvelteMajor),
}

impl Markup {
  /// Every set of rules, so a bake keeps only what all of them print alike.
  pub(super) fn every() -> impl Iterator<Item = Markup> {
    std::iter::once(Markup::Plain).chain(ReactMajor::ALL.into_iter().map(Markup::React)).chain(VueMajor::ALL.into_iter().map(Markup::Vue)).chain(SvelteMajor::ALL.into_iter().map(Markup::Svelte))
  }

  /// The rules a component renders under. A component a vendored framework
  /// hydrates takes that framework's rules. One nothing hydrates renders
  /// inside its caller's tree, so it keeps its caller's.
  pub(crate) fn of(owner: Owner, frameworks: Frameworks, caller: Markup) -> Markup {
    match owner {
      Owner::React => frameworks.react.map_or(Markup::Plain, Markup::React),
      Owner::Vue => frameworks.vue.map_or(Markup::Plain, Markup::Vue),
      Owner::Svelte => frameworks.svelte.map_or(Markup::Plain, Markup::Svelte),
      Owner::Fsr => caller,
    }
  }

  pub(super) fn is_vue(self) -> bool {
    matches!(self, Markup::Vue(_))
  }

  pub(super) fn is_svelte(self) -> bool {
    matches!(self, Markup::Svelte(_))
  }

  /// Whether `name` is present or absent rather than valued: a truthy value writes `name=""`.
  pub(super) fn is_boolean(self, name: &str) -> bool {
    match self {
      Markup::Plain => BOOLEAN.contains(&name),
      Markup::React(major) => major.is_boolean(name),
      Markup::Vue(_) => super::vue::is_boolean(name),
      Markup::Svelte(_) => super::svelte::is_boolean(name),
    }
  }

  /// Whether `false` on `name` is written as `"false"` rather than omitted.
  pub(super) fn writes_false(self, name: &str) -> bool {
    match self {
      Markup::Plain | Markup::Vue(_) | Markup::Svelte(_) => false,
      Markup::React(major) => major.writes_false(name),
    }
  }

  /// Whether `true` on `name` writes nothing.
  pub(super) fn drops_true(self, name: &str) -> bool {
    match self {
      Markup::Plain | Markup::Vue(_) | Markup::Svelte(_) => false,
      Markup::React(_) => react::drops_true(name),
    }
  }

  /// Whether `true` on `name`, which takes text too, is written as `name=""`: a bare `download` saves under the file's own name and one that says `true` under that.
  pub(super) fn empties_true(self, name: &str) -> bool {
    match self {
      Markup::Plain => name == "popover" || react::is_overloaded(name),
      Markup::React(_) => react::is_overloaded(name),
      Markup::Vue(_) | Markup::Svelte(_) => false,
    }
  }

  /// Whether an empty string on `name` of `tag` writes nothing rather than `name=""`.
  pub(super) fn drops_empty(self, tag: &str, name: &str) -> bool {
    match self {
      Markup::Plain | Markup::Vue(_) | Markup::Svelte(_) => false,
      Markup::React(major) => major.drops_empty(tag, name),
    }
  }

  /// Whether these rules may move `tag` into the document head.
  pub(super) fn may_hoist(self, tag: &str) -> bool {
    match self {
      Markup::Plain | Markup::Vue(_) | Markup::Svelte(_) => false,
      Markup::React(major) => major.may_hoist(tag),
    }
  }

  /// Whether `tag` with these attributes is moved into the head. The caller
  /// answers for where it sits: nothing inside `<svg>` or `<noscript>` moves.
  pub(super) fn hoists(self, tag: &str, attrs: &[(Cow<'_, str>, Value)]) -> bool {
    match self {
      Markup::Plain | Markup::Vue(_) | Markup::Svelte(_) => false,
      Markup::React(major) => major.hoists(tag, attrs),
    }
  }
}
