//! Ink's `Box` and `Text` laid out with flexbox and drawn to a terminal as cells.
//!
//! [`render`] lays a [`Node`] tree out across a number of columns the way Ink
//! lays its root out at the terminal's width. It returns a [`Frame`]: a grid
//! of styled cells that reads back as plain lines, as ANSI text or as the
//! escape sequences that turn one frame into the next.

mod clipboard;
mod frame;
mod layout;
mod markup;
mod props;
mod style;

pub use clipboard::{clipboard_copy, clipboard_in_attributes, DEVICE_ATTRIBUTES};
pub use frame::{Cell, Frame, BEGIN_SYNCHRONIZED, END_SYNCHRONIZED};
pub use layout::{render, render_measured, Metrics};
pub use markup::from_markup;
pub use style::transformed;
pub use props::{prop_declarations, Prop, Value, BOX_PROPS, TEXT_PROPS};
pub use style::{Color, Style};

#[derive(Debug, Clone)]
pub enum Node {
  Box(Boxed),
  Text(Text),
}

impl From<Boxed> for Node {
  fn from(boxed: Boxed) -> Self {
    Node::Box(boxed)
  }
}

impl From<Text> for Node {
  fn from(text: Text) -> Self {
    Node::Text(text)
  }
}

/// Ink's `flexDirection`. A `Box` is a row unless it says otherwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Direction {
  #[default]
  Row,
  Column,
  RowReverse,
  ColumnReverse,
}

/// Ink's `justifyContent`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Justify {
  Start,
  Center,
  End,
  SpaceBetween,
  SpaceAround,
  SpaceEvenly,
}

/// Ink's `alignItems`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
  Start,
  Center,
  End,
  Stretch,
}

/// Ink's `borderStyle`, the boxes of `cli-boxes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Border {
  Single,
  Double,
  Round,
  Bold,
  SingleDouble,
  DoubleSingle,
  Classic,
  Arrow,
}

impl Border {
  /// Top left, top right, bottom left, bottom right, top, bottom, left, right.
  pub(crate) fn glyphs(self) -> [char; 8] {
    match self {
      Border::Single => ['┌', '┐', '└', '┘', '─', '─', '│', '│'],
      Border::Double => ['╔', '╗', '╚', '╝', '═', '═', '║', '║'],
      Border::Round => ['╭', '╮', '╰', '╯', '─', '─', '│', '│'],
      Border::Bold => ['┏', '┓', '┗', '┛', '━', '━', '┃', '┃'],
      Border::SingleDouble => ['╓', '╖', '╙', '╜', '─', '─', '║', '║'],
      Border::DoubleSingle => ['╒', '╕', '╘', '╛', '═', '═', '│', '│'],
      Border::Classic => ['+', '+', '+', '+', '-', '-', '|', '|'],
      Border::Arrow => ['↘', '↙', '↗', '↖', '↓', '↑', '→', '←'],
    }
  }
}

/// A `Box`'s width or height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Extent {
  Cells(u16),
  /// A share of the parent's size, `50%` as 50.0. A parent with no definite size gives it nothing to share, so it sizes to its content, as Yoga does.
  Percent(f32),
}

/// Ink's `Box` props, in cells.
#[derive(Debug, Clone, Default)]
pub struct BoxStyle {
  pub direction: Direction,
  pub gap: u16,
  /// Top, right, bottom, left.
  pub padding: [f32; 4],
  /// Top, right, bottom, left.
  pub margin: [f32; 4],
  pub width: Option<Extent>,
  pub height: Option<Extent>,
  pub grow: f32,
  pub shrink: Option<f32>,
  /// Ink's `flexBasis`; `None` is `auto`.
  pub basis: Option<Extent>,
  pub justify: Option<Justify>,
  pub align: Option<Align>,
  pub border: Option<Border>,
  /// The sides of the border that are off, as Ink's `borderTop`, `borderRight`, `borderBottom` and `borderLeft` written `false`: top, right, bottom, left. A side that is off is not drawn and takes no room.
  pub border_off: [bool; 4],
  pub border_color: Option<Color>,
  /// Ink's `alignSelf`; `None` is `auto`.
  pub align_self: Option<Align>,
  /// Whether what overflows the box is cut at its inner border edge, across and down, as Ink's `overflowX` and `overflowY` set to `hidden`.
  pub overflow_x: bool,
  pub overflow_y: bool,
  /// Ink's `contentOffsetX` and `contentOffsetY`: how far the children are drawn left and up of where they lie.
  pub content_offset: (i32, i32),
}

/// Ink's `Box`.
#[derive(Debug, Clone, Default)]
pub struct Boxed {
  pub style: BoxStyle,
  pub children: Vec<Node>,
  /// The name [`render_measured`] reports the box's metrics under.
  pub id: Option<String>,
}

impl Boxed {
  pub fn new() -> Self {
    Self::default()
  }

  pub fn child(mut self, child: impl Into<Node>) -> Self {
    self.children.push(child.into());
    self
  }

  pub fn id(mut self, id: impl Into<String>) -> Self {
    self.id = Some(id.into());
    self
  }

  pub fn column(mut self) -> Self {
    self.style.direction = Direction::Column;
    self
  }

  pub fn gap(mut self, cells: u16) -> Self {
    self.style.gap = cells;
    self
  }

  pub fn padding(mut self, cells: u16) -> Self {
    self.style.padding = [f32::from(cells); 4];
    self
  }

  pub fn padding_x(mut self, cells: u16) -> Self {
    self.style.padding[1] = f32::from(cells);
    self.style.padding[3] = f32::from(cells);
    self
  }

  pub fn padding_y(mut self, cells: u16) -> Self {
    self.style.padding[0] = f32::from(cells);
    self.style.padding[2] = f32::from(cells);
    self
  }

  pub fn margin(mut self, cells: u16) -> Self {
    self.style.margin = [f32::from(cells); 4];
    self
  }

  pub fn width(mut self, cells: u16) -> Self {
    self.style.width = Some(Extent::Cells(cells));
    self
  }

  pub fn width_percent(mut self, percent: f32) -> Self {
    self.style.width = Some(Extent::Percent(percent));
    self
  }

  pub fn height(mut self, cells: u16) -> Self {
    self.style.height = Some(Extent::Cells(cells));
    self
  }

  pub fn height_percent(mut self, percent: f32) -> Self {
    self.style.height = Some(Extent::Percent(percent));
    self
  }

  pub fn grow(mut self, grow: f32) -> Self {
    self.style.grow = grow;
    self
  }

  pub fn justify(mut self, justify: Justify) -> Self {
    self.style.justify = Some(justify);
    self
  }

  pub fn align(mut self, align: Align) -> Self {
    self.style.align = Some(align);
    self
  }

  pub fn border(mut self, border: Border) -> Self {
    self.style.border = Some(border);
    self
  }

  pub fn border_color(mut self, color: Color) -> Self {
    self.style.border_color = Some(color);
    self
  }
}

/// Ink's `wrap` on a `Text`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Wrap {
  #[default]
  Wrap,
  Truncate,
  TruncateStart,
  TruncateMiddle,
}

/// Ink's `Text`: strings and nested `Text`, each nested one adding its style
/// to the one around it.
#[derive(Debug, Clone, Default)]
pub struct Text {
  pub style: Style,
  pub wrap: Wrap,
  pub children: Vec<Inline>,
  /// Ink's `Transform` around these children: what a page's function made of their lines is drawn in their place.
  pub transform: Option<Transform>,
}

/// Ink's `Transform` as the page wrote it out: the id its lines are reported under and what to draw in place of its children, once the page has run its function over them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transform {
  pub id: String,
  pub shown: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Inline {
  Str(String),
  Text(Text),
}

impl Text {
  pub fn new() -> Self {
    Self::default()
  }

  pub fn plain(text: &str) -> Self {
    Self::new().str(text)
  }

  pub fn str(mut self, text: &str) -> Self {
    self.children.push(Inline::Str(text.to_owned()));
    self
  }

  pub fn child(mut self, text: Text) -> Self {
    self.children.push(Inline::Text(text));
    self
  }

  pub fn color(mut self, color: Color) -> Self {
    self.style.color = Some(color);
    self
  }

  pub fn background(mut self, color: Color) -> Self {
    self.style.background = Some(color);
    self
  }

  pub fn bold(mut self) -> Self {
    self.style.bold = true;
    self
  }

  pub fn dim(mut self) -> Self {
    self.style.dim = true;
    self
  }

  pub fn italic(mut self) -> Self {
    self.style.italic = true;
    self
  }

  pub fn underline(mut self) -> Self {
    self.style.underline = true;
    self
  }

  pub fn strikethrough(mut self) -> Self {
    self.style.strikethrough = true;
    self
  }

  pub fn inverse(mut self) -> Self {
    self.style.inverse = true;
    self
  }

  pub fn truncate(mut self) -> Self {
    self.wrap = Wrap::Truncate;
    self
  }

  /// Every character with the style it is drawn in, nested styles added on.
  pub(crate) fn styled(&self, around: &Style) -> Vec<(char, Style)> {
    let style = self.style.over(around);
    if let Some(Transform { shown: Some(shown), .. }) = &self.transform {
      return style::ansi_styled(shown, style);
    }
    self.styled_children(style)
  }

  /// The children's characters, whatever a `Transform` shows in their place.
  fn styled_children(&self, style: Style) -> Vec<(char, Style)> {
    let mut out = Vec::new();
    for child in &self.children {
      match child {
        Inline::Str(text) => out.extend(style::ansi_styled(text, style)),
        Inline::Text(text) => out.extend(text.styled(&style)),
      }
    }
    out
  }
}
