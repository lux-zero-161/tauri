// Copyright 2019-2024 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! Color primitives for the native UI engine.

/// An RGBA color with components in the `0.0..=1.0` range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
  /// Red channel.
  pub r: f32,
  /// Green channel.
  pub g: f32,
  /// Blue channel.
  pub b: f32,
  /// Alpha channel.
  pub a: f32,
}

impl Color {
  /// Transparent black.
  pub const TRANSPARENT: Self = Self::rgba(0.0, 0.0, 0.0, 0.0);
  /// Opaque white.
  pub const WHITE: Self = Self::rgba(1.0, 1.0, 1.0, 1.0);
  /// Opaque black.
  pub const BLACK: Self = Self::rgba(0.0, 0.0, 0.0, 1.0);

  /// Creates a color from normalized components.
  pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
    Self { r, g, b, a }
  }

  /// Creates an opaque color from normalized components.
  pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
    Self { r, g, b, a: 1.0 }
  }

  /// Creates an opaque color from 8-bit components.
  pub const fn from_rgb8(r: u8, g: u8, b: u8) -> Self {
    Self::rgba(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0)
  }

  /// Creates a color from 8-bit components.
  pub const fn from_rgba8(r: u8, g: u8, b: u8, a: u8) -> Self {
    Self::rgba(
      r as f32 / 255.0,
      g as f32 / 255.0,
      b as f32 / 255.0,
      a as f32 / 255.0,
    )
  }

  /// Creates a color from a hex RGB value such as `0x1e293b`.
  pub const fn from_hex(rgb: u32) -> Self {
    Self::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
  }

  /// Returns a copy of this color with a new alpha channel.
  pub const fn with_alpha(self, a: f32) -> Self {
    Self { a, ..self }
  }

  /// Returns the color with its alpha multiplied by `factor`.
  pub fn fade(self, factor: f32) -> Self {
    Self {
      a: (self.a * factor).clamp(0.0, 1.0),
      ..self
    }
  }

  /// Linearly interpolates between two colors.
  pub fn mix(self, other: Self, t: f32) -> Self {
    let t = t.clamp(0.0, 1.0);
    Self {
      r: self.r + (other.r - self.r) * t,
      g: self.g + (other.g - self.g) * t,
      b: self.b + (other.b - self.b) * t,
      a: self.a + (other.a - self.a) * t,
    }
  }

  /// Converts the color to an `[r, g, b, a]` array.
  pub const fn to_array(self) -> [f32; 4] {
    [self.r, self.g, self.b, self.a]
  }
}

/// Linearly interpolates two scalars.
#[inline]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
  a + (b - a) * t
}

/// Easing functions used by UI animations.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Easing {
  /// Constant speed.
  Linear,
  /// Decelerating curve.
  #[default]
  EaseOutCubic,
  /// Accelerate then decelerate.
  EaseInOutCubic,
  /// Slight overshoot at the end.
  EaseOutBack,
}

impl Easing {
  /// Applies the easing curve to a normalized progress value.
  pub fn apply(self, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    match self {
      Self::Linear => t,
      Self::EaseOutCubic => 1.0 - (1.0 - t).powi(3),
      Self::EaseInOutCubic => {
        if t < 0.5 {
          4.0 * t * t * t
        } else {
          1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
        }
      }
      Self::EaseOutBack => {
        const C1: f32 = 1.70158;
        const C3: f32 = C1 + 1.0;
        1.0 + C3 * (t - 1.0).powi(3) + C1 * (t - 1.0).powi(2)
      }
    }
  }
}
