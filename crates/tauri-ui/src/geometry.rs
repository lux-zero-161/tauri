// Copyright 2019-2024 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! Geometry and layout primitives.

/// A rectangle in logical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
  /// Left edge.
  pub x: f32,
  /// Top edge.
  pub y: f32,
  /// Width.
  pub width: f32,
  /// Height.
  pub height: f32,
}

impl Rect {
  /// Creates a new rectangle.
  pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
    Self {
      x,
      y,
      width,
      height,
    }
  }

  /// Right edge.
  pub const fn right(self) -> f32 {
    self.x + self.width
  }

  /// Bottom edge.
  pub const fn bottom(self) -> f32 {
    self.y + self.height
  }

  /// Center point.
  pub const fn center(self) -> (f32, f32) {
    (self.x + self.width * 0.5, self.y + self.height * 0.5)
  }

  /// Whether the point lies inside the rectangle.
  pub fn contains(self, x: f32, y: f32) -> bool {
    x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
  }

  /// Grows or shrinks the rectangle on each side.
  pub fn inset(self, padding: Padding) -> Self {
    Self {
      x: self.x + padding.left,
      y: self.y + padding.top,
      width: (self.width - padding.horizontal()).max(0.0),
      height: (self.height - padding.vertical()).max(0.0),
    }
  }

  /// Returns the intersection of two rectangles.
  pub fn intersection(self, other: Self) -> Self {
    let x = self.x.max(other.x);
    let y = self.y.max(other.y);
    let right = self.right().min(other.right());
    let bottom = self.bottom().min(other.bottom());
    Self {
      x,
      y,
      width: (right - x).max(0.0),
      height: (bottom - y).max(0.0),
    }
  }

  /// Returns true when the rectangle has no area.
  pub fn is_empty(self) -> bool {
    self.width <= 0.0 || self.height <= 0.0
  }
}

/// Edge insets.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Padding {
  /// Left inset.
  pub left: f32,
  /// Top inset.
  pub top: f32,
  /// Right inset.
  pub right: f32,
  /// Bottom inset.
  pub bottom: f32,
}

impl Padding {
  /// Creates insets for each side.
  pub const fn new(left: f32, top: f32, right: f32, bottom: f32) -> Self {
    Self {
      left,
      top,
      right,
      bottom,
    }
  }

  /// Applies the same inset on every side.
  pub const fn all(value: f32) -> Self {
    Self::new(value, value, value, value)
  }

  /// Applies horizontal and vertical insets.
  pub const fn symmetric(horizontal: f32, vertical: f32) -> Self {
    Self::new(horizontal, vertical, horizontal, vertical)
  }

  /// Applies horizontal (`x`) and vertical (`y`) insets.
  pub const fn xy(x: f32, y: f32) -> Self {
    Self::symmetric(x, y)
  }

  /// Total horizontal inset.
  pub const fn horizontal(self) -> f32 {
    self.left + self.right
  }

  /// Total vertical inset.
  pub const fn vertical(self) -> f32 {
    self.top + self.bottom
  }
}

/// Cross-axis alignment inside a flex container.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AlignItems {
  /// Align to the start of the cross axis.
  Start,
  /// Center on the cross axis.
  Center,
  /// Align to the end of the cross axis.
  End,
  /// Stretch to fill the cross axis.
  #[default]
  Stretch,
}

/// Main-axis distribution inside a flex container.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum JustifyContent {
  /// Pack at the start.
  #[default]
  Start,
  /// Center along the main axis.
  Center,
  /// Pack at the end.
  End,
  /// Distribute remaining space between children.
  SpaceBetween,
}

/// Direction of a flex container.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FlexDirection {
  /// Stack children vertically.
  #[default]
  Column,
  /// Stack children horizontally.
  Row,
}

/// Horizontal text alignment inside its block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextAlign {
  /// Align to the left edge.
  #[default]
  Left,
  /// Center horizontally.
  Center,
  /// Align to the right edge.
  Right,
}

/// Font weight used by text widgets.
///
/// The native renderer synthesizes heavier weights by overdrawing glyphs with a
/// sub-pixel offset, since the default font lookup uses a single font file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FontWeight {
  /// Regular weight.
  #[default]
  Regular,
  /// Medium weight.
  Medium,
  /// Semibold weight.
  Semibold,
  /// Bold weight.
  Bold,
}

impl FontWeight {
  /// Extra overdraw offset in physical pixels for this weight.
  pub(crate) fn overdraw(self) -> f32 {
    match self {
      Self::Regular => 0.0,
      Self::Medium => 0.25,
      Self::Semibold => 0.4,
      Self::Bold => 0.55,
    }
  }
}
