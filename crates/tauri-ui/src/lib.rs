// Copyright 2019-2024 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! Native UI engine and OpenGL 3.3 renderer for Tauri.
//!
//! Instead of rendering HTML/CSS through a webview, Tauri applications built
//! with this fork describe their interface with Rust widgets ([`Ui`]) which are
//! laid out with a flexbox-like engine and rendered directly through OpenGL.

mod a11y;
mod color;
mod font;
mod geometry;
mod layout;
mod render;
mod theme;
mod ui;
mod widget;

pub use a11y::{AccessibilityNode, AccessibilityRole};
pub use color::{Color, Easing};
pub use font::FontStore;
pub use geometry::{
  AlignItems, FlexDirection, FontWeight, JustifyContent, Padding, Rect, TextAlign,
};
pub use render::{Framebuffer, Renderer, RendererOptions, RendererStats};
pub use theme::Theme;
pub use ui::{Key, Modifiers, PointerButton, PrepareResult, Response, Ui, UiInput};
pub use widget::{
  AnimationKind, AnimationSpec, ButtonKind, ContainerStyle, ContextMenuItem, CustomPaint, Icon,
  ImageFit, ImageSource, MenuBarMenu, TableColumn, TextSpan, TrackSize, TreeNode, VirtualLabel,
  WidgetId, fr, percent, px,
};
