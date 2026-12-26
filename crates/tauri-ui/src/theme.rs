// Copyright 2019-2024 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! Default color themes for the native UI engine.

use crate::color::Color;

/// A complete set of semantic colors used to render native widgets.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
  /// Whether this is a dark theme.
  pub dark: bool,
  /// Window background color.
  pub background: Color,
  /// Default panel/card surface.
  pub surface: Color,
  /// Hovered surface.
  pub surface_hover: Color,
  /// Pressed surface.
  pub surface_active: Color,
  /// Alternate surface (inputs, dropdowns).
  pub surface_alt: Color,
  /// Standard border.
  pub border: Color,
  /// Strong border (focus, emphasized elements).
  pub border_strong: Color,
  /// Primary text.
  pub text: Color,
  /// Secondary text.
  pub text_muted: Color,
  /// Disabled text.
  pub text_disabled: Color,
  /// Accent color (primary buttons, selection).
  pub accent: Color,
  /// Hovered accent.
  pub accent_hover: Color,
  /// Pressed accent.
  pub accent_active: Color,
  /// Text drawn on top of the accent color.
  pub accent_text: Color,
  /// Danger color.
  pub danger: Color,
  /// Hovered danger color.
  pub danger_hover: Color,
  /// Text drawn on top of the danger color.
  pub danger_text: Color,
  /// Selection / focus ring color.
  pub focus_ring: Color,
  /// Scrollbar thumb.
  pub scrollbar: Color,
  /// Hovered scrollbar thumb.
  pub scrollbar_hover: Color,
  /// Tooltip background.
  pub tooltip_bg: Color,
  /// Tooltip text.
  pub tooltip_text: Color,
  /// Text input background.
  pub input_bg: Color,
  /// Disabled control background.
  pub disabled_bg: Color,
  /// Disabled control foreground.
  pub disabled_fg: Color,
  /// Drop shadow color for elevated surfaces.
  pub shadow: Color,
  /// Overlay scrim behind menus.
  pub separator: Color,
}

impl Theme {
  /// Returns the dark or light default theme.
  pub fn from_dark(dark: bool) -> Self {
    if dark {
      Self::dark()
    } else {
      Self::light()
    }
  }

  /// Modern dark theme.
  pub fn dark() -> Self {
    Self {
      dark: true,
      background: Color::from_hex(0x0b1120),
      surface: Color::from_hex(0x111827),
      surface_hover: Color::from_hex(0x1f2937),
      surface_active: Color::from_hex(0x273244),
      surface_alt: Color::from_hex(0x1e293b),
      border: Color::from_hex(0x334155),
      border_strong: Color::from_hex(0x475569),
      text: Color::from_hex(0xf1f5f9),
      text_muted: Color::from_hex(0x94a3b8),
      text_disabled: Color::from_hex(0x64748b),
      accent: Color::from_hex(0x3b82f6),
      accent_hover: Color::from_hex(0x60a5fa),
      accent_active: Color::from_hex(0x2563eb),
      accent_text: Color::from_hex(0xffffff),
      danger: Color::from_hex(0xef4444),
      danger_hover: Color::from_hex(0xf87171),
      danger_text: Color::from_hex(0xffffff),
      focus_ring: Color::rgba(0.23, 0.51, 0.96, 0.55),
      scrollbar: Color::rgba(1.0, 1.0, 1.0, 0.22),
      scrollbar_hover: Color::rgba(1.0, 1.0, 1.0, 0.38),
      tooltip_bg: Color::from_hex(0x020617),
      tooltip_text: Color::from_hex(0xe2e8f0),
      input_bg: Color::from_hex(0x0f172a),
      disabled_bg: Color::from_hex(0x1e293b),
      disabled_fg: Color::from_hex(0x64748b),
      shadow: Color::rgba(0.0, 0.0, 0.0, 0.35),
      separator: Color::from_hex(0x1e293b),
    }
  }

  /// Modern light theme.
  pub fn light() -> Self {
    Self {
      dark: false,
      background: Color::from_hex(0xf8fafc),
      surface: Color::from_hex(0xffffff),
      surface_hover: Color::from_hex(0xf1f5f9),
      surface_active: Color::from_hex(0xe2e8f0),
      surface_alt: Color::from_hex(0xf1f5f9),
      border: Color::from_hex(0xcbd5e1),
      border_strong: Color::from_hex(0x94a3b8),
      text: Color::from_hex(0x0f172a),
      text_muted: Color::from_hex(0x64748b),
      text_disabled: Color::from_hex(0x94a3b8),
      accent: Color::from_hex(0x2563eb),
      accent_hover: Color::from_hex(0x3b82f6),
      accent_active: Color::from_hex(0x1d4ed8),
      accent_text: Color::from_hex(0xffffff),
      danger: Color::from_hex(0xdc2626),
      danger_hover: Color::from_hex(0xef4444),
      danger_text: Color::from_hex(0xffffff),
      focus_ring: Color::rgba(0.15, 0.39, 0.92, 0.45),
      scrollbar: Color::rgba(0.0, 0.0, 0.0, 0.2),
      scrollbar_hover: Color::rgba(0.0, 0.0, 0.0, 0.35),
      tooltip_bg: Color::from_hex(0x0f172a),
      tooltip_text: Color::from_hex(0xf8fafc),
      input_bg: Color::from_hex(0xffffff),
      disabled_bg: Color::from_hex(0xe2e8f0),
      disabled_fg: Color::from_hex(0x94a3b8),
      shadow: Color::rgba(0.0, 0.0, 0.0, 0.18),
      separator: Color::from_hex(0xe2e8f0),
    }
  }
}

impl Default for Theme {
  fn default() -> Self {
    Self::dark()
  }
}
