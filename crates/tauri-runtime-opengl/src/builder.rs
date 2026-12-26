// Copyright 2019-2024 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! Window builder state and conversion to winit window attributes.

use tauri_runtime::{
  Icon,
  dpi::{PixelUnit, Size},
  window::{WindowBuilder, WindowBuilderBase, WindowSizeConstraints},
};
use tauri_utils::{
  Theme,
  config::{Color, WindowConfig},
};
use winit::{
  dpi::{LogicalPosition as WinitLogicalPosition, LogicalSize as WinitLogicalSize},
  window::{
    Fullscreen, Icon as WinitIcon, Theme as WinitTheme, Window, WindowAttributes, WindowButtons,
    WindowLevel,
  },
};

/// Converts a Tauri theme into a winit theme.
pub(crate) fn to_winit_theme(theme: Option<Theme>) -> Option<WinitTheme> {
  theme.and_then(|theme| match theme {
    Theme::Dark => Some(WinitTheme::Dark),
    Theme::Light => Some(WinitTheme::Light),
    _ => None,
  })
}

/// Converts a winit theme into a Tauri theme.
pub(crate) fn from_winit_theme(theme: WinitTheme) -> Theme {
  match theme {
    WinitTheme::Dark => Theme::Dark,
    WinitTheme::Light => Theme::Light,
  }
}

/// Converts a Tauri config color into a UI engine color.
pub(crate) fn to_ui_color(color: Color) -> tauri_ui::Color {
  tauri_ui::Color::from_rgba8(color.0, color.1, color.2, color.3)
}

/// Attributes collected by Tauri's [`WindowBuilder`] trait before the native
/// window is created.
#[derive(Clone)]
pub struct WindowBuilderWrapper {
  pub title: String,
  pub inner_size: (f64, f64),
  pub min_size: Option<(f64, f64)>,
  pub max_size: Option<(f64, f64)>,
  pub position: Option<(f64, f64)>,
  pub center: bool,
  pub resizable: bool,
  pub maximizable: bool,
  pub minimizable: bool,
  pub closable: bool,
  pub fullscreen: bool,
  pub focused: bool,
  pub focusable: bool,
  pub maximized: bool,
  pub visible: bool,
  pub transparent: bool,
  pub decorations: bool,
  pub always_on_top: bool,
  pub always_on_bottom: bool,
  pub visible_on_all_workspaces: bool,
  pub content_protected: bool,
  pub icon: Option<(Vec<u8>, u32, u32)>,
  pub skip_taskbar: bool,
  pub background_color: Option<Color>,
  pub shadow: bool,
  pub theme: Option<Theme>,
  pub drag_and_drop: bool,
  pub owner: Option<isize>,
  pub parent: Option<isize>,
  pub window_classname: Option<String>,
  pub no_redirection_bitmap: bool,
  pub title_bar_style: Option<tauri_utils::TitleBarStyle>,
  pub traffic_light_position: Option<(f64, f64)>,
  pub hidden_title: bool,
  pub prevent_overflow: bool,
  pub prevent_overflow_margin: Option<(f64, f64)>,
  pub tabbing_identifier: Option<String>,
}

impl std::fmt::Debug for WindowBuilderWrapper {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("WindowBuilderWrapper")
      .field("title", &self.title)
      .field("inner_size", &self.inner_size)
      .field("position", &self.position)
      .field("center", &self.center)
      .field("resizable", &self.resizable)
      .field("decorations", &self.decorations)
      .field("visible", &self.visible)
      .field("theme", &self.theme)
      .finish_non_exhaustive()
  }
}

impl Default for WindowBuilderWrapper {
  fn default() -> Self {
    Self {
      title: "Tauri App".to_string(),
      inner_size: (800.0, 600.0),
      min_size: None,
      max_size: None,
      position: None,
      center: false,
      resizable: true,
      maximizable: true,
      minimizable: true,
      closable: true,
      fullscreen: false,
      focused: true,
      focusable: true,
      maximized: false,
      visible: true,
      transparent: false,
      decorations: true,
      always_on_top: false,
      always_on_bottom: false,
      visible_on_all_workspaces: false,
      content_protected: false,
      icon: None,
      skip_taskbar: false,
      background_color: None,
      shadow: true,
      theme: None,
      drag_and_drop: true,
      owner: None,
      parent: None,
      window_classname: None,
      no_redirection_bitmap: false,
      title_bar_style: None,
      traffic_light_position: None,
      hidden_title: false,
      prevent_overflow: false,
      prevent_overflow_margin: None,
      tabbing_identifier: None,
    }
  }
}

impl WindowBuilderWrapper {
  /// Converts the collected attributes into winit window attributes.
  pub fn to_window_attributes(&self, center_position: Option<(f64, f64)>) -> WindowAttributes {
    let mut buttons = WindowButtons::all();
    if !self.closable {
      buttons.remove(WindowButtons::CLOSE);
    }
    if !self.minimizable {
      buttons.remove(WindowButtons::MINIMIZE);
    }
    if !self.maximizable || !self.resizable {
      buttons.remove(WindowButtons::MAXIMIZE);
    }
    let level = if self.always_on_top {
      WindowLevel::AlwaysOnTop
    } else if self.always_on_bottom {
      WindowLevel::AlwaysOnBottom
    } else {
      WindowLevel::Normal
    };

    let mut attrs = Window::default_attributes()
      .with_title(self.title.clone())
      .with_inner_size(WinitLogicalSize::new(self.inner_size.0, self.inner_size.1))
      .with_resizable(self.resizable)
      .with_decorations(self.decorations)
      .with_transparent(self.transparent)
      .with_visible(self.visible)
      .with_maximized(self.maximized)
      .with_active(self.focused)
      .with_content_protected(self.content_protected)
      .with_window_level(level)
      .with_enabled_buttons(buttons)
      .with_theme(to_winit_theme(self.theme));
    if self.fullscreen {
      attrs = attrs.with_fullscreen(Some(Fullscreen::Borderless(None)));
    }
    if let Some((w, h)) = self.min_size {
      attrs = attrs.with_min_inner_size(WinitLogicalSize::new(w, h));
    }
    if let Some((w, h)) = self.max_size {
      attrs = attrs.with_max_inner_size(WinitLogicalSize::new(w, h));
    }
    if let Some((x, y)) = self.position.or(center_position) {
      attrs = attrs.with_position(WinitLogicalPosition::new(x, y));
    }
    if let Some((rgba, w, h)) = &self.icon {
      if let Ok(icon) = WinitIcon::from_rgba(rgba.clone(), *w, *h) {
        attrs = attrs.with_window_icon(Some(icon));
      }
    }
    attrs
  }

  /// Window class name used on Windows (informational).
  pub fn class_name(&self) -> Option<&str> {
    self.window_classname.as_deref()
  }
}

impl WindowBuilderBase for WindowBuilderWrapper {}

impl WindowBuilder for WindowBuilderWrapper {
  fn new() -> Self {
    Self::default()
  }

  fn with_config(config: &WindowConfig) -> Self {
    let mut builder = Self::default();
    builder.title = config.title.clone();
    builder.inner_size = (config.width, config.height);
    builder.min_size = match (config.min_width, config.min_height) {
      (Some(w), Some(h)) => Some((w, h)),
      (Some(w), None) => Some((w, 0.0)),
      (None, Some(h)) => Some((0.0, h)),
      (None, None) => None,
    };
    builder.max_size = match (config.max_width, config.max_height) {
      (Some(w), Some(h)) => Some((w, h)),
      (Some(w), None) => Some((w, f64::MAX)),
      (None, Some(h)) => Some((f64::MAX, h)),
      (None, None) => None,
    };
    builder.position = match (config.x, config.y) {
      (Some(x), Some(y)) => Some((x, y)),
      _ => None,
    };
    builder.center = config.center;
    builder.resizable = config.resizable;
    builder.maximizable = config.maximizable;
    builder.minimizable = config.minimizable;
    builder.closable = config.closable;
    builder.fullscreen = config.fullscreen;
    builder.focused = config.focus;
    builder.focusable = config.focusable;
    builder.maximized = config.maximized;
    builder.visible = config.visible;
    builder.transparent = config.transparent;
    builder.decorations = config.decorations;
    builder.always_on_top = config.always_on_top;
    builder.always_on_bottom = config.always_on_bottom;
    builder.visible_on_all_workspaces = config.visible_on_all_workspaces;
    builder.content_protected = config.content_protected;
    builder.skip_taskbar = config.skip_taskbar;
    builder.background_color = config.background_color;
    builder.shadow = config.shadow;
    builder.theme = config.theme;
    builder.drag_and_drop = config.drag_drop_enabled;
    builder.window_classname = config.window_classname.clone();
    builder.no_redirection_bitmap = config.no_redirection_bitmap;
    builder.title_bar_style = Some(config.title_bar_style);
    builder.traffic_light_position = config.traffic_light_position.as_ref().map(|p| (p.x, p.y));
    builder.hidden_title = config.hidden_title;
    builder.prevent_overflow = config.prevent_overflow.is_some();
    builder.tabbing_identifier = config.tabbing_identifier.clone();
    builder
  }

  fn center(mut self) -> Self {
    self.center = true;
    self
  }

  fn position(mut self, x: f64, y: f64) -> Self {
    self.position = Some((x, y));
    self
  }

  fn inner_size(mut self, width: f64, height: f64) -> Self {
    self.inner_size = (width, height);
    self
  }

  fn min_inner_size(mut self, min_width: f64, min_height: f64) -> Self {
    self.min_size = Some((min_width, min_height));
    self
  }

  fn max_inner_size(mut self, max_width: f64, max_height: f64) -> Self {
    self.max_size = Some((max_width, max_height));
    self
  }

  fn inner_size_constraints(mut self, constraints: WindowSizeConstraints) -> Self {
    let px = |unit: Option<PixelUnit>| -> Option<f64> {
      unit.map(|u| match u {
        PixelUnit::Physical(v) => v.0 as f64,
        PixelUnit::Logical(v) => v.0,
      })
    };
    let (min_w, min_h) = (px(constraints.min_width), px(constraints.min_height));
    let (max_w, max_h) = (px(constraints.max_width), px(constraints.max_height));
    if min_w.is_some() || min_h.is_some() {
      self.min_size = Some((min_w.unwrap_or(0.0), min_h.unwrap_or(0.0)));
    }
    if max_w.is_some() || max_h.is_some() {
      self.max_size = Some((max_w.unwrap_or(f64::MAX), max_h.unwrap_or(f64::MAX)));
    }
    self
  }

  fn prevent_overflow(mut self) -> Self {
    self.prevent_overflow = true;
    self
  }

  fn prevent_overflow_with_margin(mut self, margin: Size) -> Self {
    self.prevent_overflow = true;
    self.prevent_overflow_margin = Some(match margin {
      Size::Logical(size) => (size.width, size.height),
      Size::Physical(size) => (size.width as f64, size.height as f64),
    });
    self
  }

  fn resizable(mut self, resizable: bool) -> Self {
    self.resizable = resizable;
    self
  }

  fn maximizable(mut self, maximizable: bool) -> Self {
    self.maximizable = maximizable;
    self
  }

  fn minimizable(mut self, minimizable: bool) -> Self {
    self.minimizable = minimizable;
    self
  }

  fn closable(mut self, closable: bool) -> Self {
    self.closable = closable;
    self
  }

  fn title<S: Into<String>>(mut self, title: S) -> Self {
    self.title = title.into();
    self
  }

  fn fullscreen(mut self, fullscreen: bool) -> Self {
    self.fullscreen = fullscreen;
    self
  }

  fn focused(mut self, focused: bool) -> Self {
    self.focused = focused;
    self
  }

  fn focusable(mut self, focusable: bool) -> Self {
    self.focusable = focusable;
    self
  }

  fn maximized(mut self, maximized: bool) -> Self {
    self.maximized = maximized;
    self
  }

  fn visible(mut self, visible: bool) -> Self {
    self.visible = visible;
    self
  }

  fn transparent(mut self, transparent: bool) -> Self {
    self.transparent = transparent;
    self
  }

  fn decorations(mut self, decorations: bool) -> Self {
    self.decorations = decorations;
    self
  }

  fn always_on_bottom(mut self, always_on_bottom: bool) -> Self {
    self.always_on_bottom = always_on_bottom;
    self
  }

  fn always_on_top(mut self, always_on_top: bool) -> Self {
    self.always_on_top = always_on_top;
    self
  }

  fn visible_on_all_workspaces(mut self, visible_on_all_workspaces: bool) -> Self {
    self.visible_on_all_workspaces = visible_on_all_workspaces;
    self
  }

  fn content_protected(mut self, protected: bool) -> Self {
    self.content_protected = protected;
    self
  }

  fn icon(mut self, icon: Icon) -> tauri_runtime::Result<Self> {
    self.icon = Some((icon.rgba.into_owned(), icon.width, icon.height));
    Ok(self)
  }

  fn skip_taskbar(mut self, skip: bool) -> Self {
    self.skip_taskbar = skip;
    self
  }

  fn background_color(mut self, color: Color) -> Self {
    self.background_color = Some(color);
    self
  }

  fn shadow(mut self, enable: bool) -> Self {
    self.shadow = enable;
    self
  }

  #[cfg(windows)]
  fn owner(mut self, owner: windows::Win32::Foundation::HWND) -> Self {
    self.owner = Some(owner.0 as isize);
    self
  }

  #[cfg(windows)]
  fn parent(mut self, parent: windows::Win32::Foundation::HWND) -> Self {
    self.parent = Some(parent.0 as isize);
    self
  }

  #[cfg(windows)]
  fn drag_and_drop(mut self, enabled: bool) -> Self {
    self.drag_and_drop = enabled;
    self
  }

  #[cfg(target_os = "macos")]
  fn parent(mut self, parent: *mut std::ffi::c_void) -> Self {
    self.parent = Some(parent as isize);
    self
  }

  #[cfg(target_os = "macos")]
  fn title_bar_style(mut self, style: tauri_utils::TitleBarStyle) -> Self {
    self.title_bar_style = Some(style);
    self
  }

  #[cfg(target_os = "macos")]
  fn traffic_light_position<P: Into<tauri_runtime::dpi::Position>>(mut self, position: P) -> Self {
    if let tauri_runtime::dpi::Position::Logical(pos) = position.into() {
      self.traffic_light_position = Some((pos.x, pos.y));
    }
    self
  }

  #[cfg(target_os = "macos")]
  fn hidden_title(mut self, hidden: bool) -> Self {
    self.hidden_title = hidden;
    self
  }

  #[cfg(target_os = "macos")]
  fn tabbing_identifier(mut self, identifier: &str) -> Self {
    self.tabbing_identifier = Some(identifier.to_string());
    self
  }

  fn theme(mut self, theme: Option<Theme>) -> Self {
    self.theme = theme;
    self
  }

  fn has_icon(&self) -> bool {
    self.icon.is_some()
  }

  fn get_theme(&self) -> Option<Theme> {
    self.theme
  }

  fn window_classname<S: Into<String>>(mut self, window_classname: S) -> Self {
    self.window_classname = Some(window_classname.into());
    self
  }

  fn no_redirection_bitmap(mut self, enable: bool) -> Self {
    self.no_redirection_bitmap = enable;
    self
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use tauri_runtime::window::WindowBuilder;
  use winit::dpi::Size as WinitDpiSize;

  #[test]
  fn default_builder_converts_to_window_attributes() {
    let builder = WindowBuilderWrapper::default()
      .title("Native Window")
      .inner_size(640.0, 480.0)
      .resizable(false)
      .decorations(false)
      .always_on_top(true)
      .position(12.0, 34.0);
    let attrs = builder.to_window_attributes(None);
    assert_eq!(attrs.title, "Native Window");
    assert!(matches!(
      attrs.inner_size,
      Some(WinitDpiSize::Logical(size)) if size.width == 640.0 && size.height == 480.0
    ));
    assert!(!attrs.resizable);
    assert!(!attrs.decorations);
    assert_eq!(attrs.window_level, WindowLevel::AlwaysOnTop);
  }

  #[test]
  fn builder_tracks_theme_icon_and_buttons() {
    let icon = Icon {
      rgba: std::borrow::Cow::Owned(vec![255, 0, 0, 255]),
      width: 1,
      height: 1,
    };
    let builder = WindowBuilderWrapper::default()
      .theme(Some(Theme::Light))
      .icon(icon)
      .expect("icon accepted")
      .closable(false)
      .maximizable(false)
      .minimizable(false);
    assert_eq!(builder.get_theme(), Some(Theme::Light));
    assert!(builder.has_icon());
    let attrs = builder.to_window_attributes(None);
    assert_eq!(attrs.preferred_theme, Some(WinitTheme::Light));
    assert_eq!(attrs.enabled_buttons, WindowButtons::empty());
    assert!(attrs.window_icon.is_some());
  }

  #[test]
  fn window_size_constraints_update_min_and_max() {
    let constraints = WindowSizeConstraints {
      min_width: Some(tauri_runtime::dpi::PixelUnit::Logical(100.0.into())),
      min_height: Some(tauri_runtime::dpi::PixelUnit::Physical(80.into())),
      max_width: Some(tauri_runtime::dpi::PixelUnit::Logical(1200.0.into())),
      max_height: None,
    };
    let builder = WindowBuilderWrapper::default().inner_size_constraints(constraints);
    assert_eq!(builder.min_size, Some((100.0, 80.0)));
    assert_eq!(builder.max_size, Some((1200.0, f64::MAX)));
  }
}
