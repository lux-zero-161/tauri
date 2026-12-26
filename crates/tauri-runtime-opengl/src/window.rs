// Copyright 2019-2024 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! Main-thread window state and the window/webview dispatchers.

use std::{
  cell::{Cell, RefCell},
  collections::HashMap,
  rc::Rc,
  sync::Arc,
  time::Instant,
};

use glutin::{
  context::{PossiblyCurrentContext, PossiblyCurrentGlContext},
  prelude::GlSurface,
  surface::{Surface, WindowSurface},
};
use raw_window_handle::{HandleError, WindowHandle};
use tauri_runtime::{
  DeviceEventFilter, Error, Icon, ProgressBarState, ResizeDirection, Result, UserAttentionType,
  UserEvent, WebviewDispatch, WebviewEventId, WindowDispatch, WindowEventId,
  dpi::{PhysicalPosition, PhysicalSize, Position, Rect, Size},
  monitor::Monitor,
  webview::{DetachedWebview, PendingWebview},
  window::{
    CursorIcon, DetachedWindow, PendingWindow, WebviewEvent, WindowEvent, WindowId,
    WindowSizeConstraints,
  },
};
use tauri_ui::{Modifiers, Ui};
use tauri_utils::{Theme, config::Color};
use winit::{
  dpi::{
    LogicalPosition as WinitLogicalPosition, LogicalSize as WinitLogicalSize,
    PhysicalPosition as WinitPhysicalPosition, PhysicalSize as WinitPhysicalSize,
    Position as WinitPosition, Size as WinitSize,
  },
  event_loop::ActiveEventLoop,
  window::{
    CursorGrabMode, CursorIcon as WinitCursorIcon, Fullscreen, Icon as WinitIcon,
    ResizeDirection as WinitResizeDirection, UserAttentionType as WinitUserAttentionType,
    Window as WinitWindow, WindowButtons, WindowLevel,
  },
};

use crate::{
  Context, SendRawWindowHandle, WindowBuilderWrapper,
  builder::{to_ui_color, to_winit_theme},
  monitor_from_point, monitor_from_winit,
};

/// Persistent interaction state of a native webview surface.
///
/// In the native OpenGL runtime the UI is rendered on the window surface, so a
/// webview only carries its label and virtual URL for API compatibility.
pub(crate) struct WebviewEntry {
  pub label: String,
  pub url: String,
}

/// Window flags tracked by the runtime because winit does not expose getters
/// for every builder option.
#[derive(Debug, Clone)]
pub(crate) struct WindowFlags {
  pub resizable: bool,
  pub maximizable: bool,
  pub minimizable: bool,
  pub closable: bool,
  pub focusable: bool,
  pub decorations: bool,
  pub always_on_top: bool,
  pub always_on_bottom: bool,
  pub visible: bool,
  pub enabled: bool,
}

impl Default for WindowFlags {
  fn default() -> Self {
    Self {
      resizable: true,
      maximizable: true,
      minimizable: true,
      closable: true,
      focusable: true,
      decorations: true,
      always_on_top: false,
      always_on_bottom: false,
      visible: true,
      enabled: true,
    }
  }
}

/// All main-thread resources of a native window.
pub struct WindowEntry {
  pub(crate) id: WindowId,
  pub(crate) label: String,
  pub(crate) window: Arc<WinitWindow>,
  pub(crate) gl_surface: Surface<WindowSurface>,
  pub(crate) gl_context: PossiblyCurrentContext,
  pub(crate) gl: Arc<glow::Context>,
  pub(crate) renderer: tauri_ui::Renderer,
  pub(crate) ui: Ui,
  pub(crate) background: tauri_ui::Color,
  pub(crate) scale_factor: f64,
  pub(crate) theme: Option<Theme>,
  pub(crate) cursor_pos: (f64, f64),
  pub(crate) modifiers: Modifiers,
  pub(crate) next_deadline: Option<Instant>,
  pub(crate) listeners: HashMap<WindowEventId, Rc<dyn Fn(&WindowEvent)>>,
  pub(crate) webview_listeners: HashMap<WebviewEventId, Rc<dyn Fn(&WebviewEvent)>>,
  pub(crate) webviews: HashMap<u64, WebviewEntry>,
  pub(crate) raw_window_handle: SendRawWindowHandle,
  pub(crate) flags: WindowFlags,
  pub(crate) last_frame: Instant,
  pub(crate) created_at: Instant,
  pub(crate) screenshot_taken: bool,
  pub(crate) pointer_cursor: bool,
  pub(crate) active_touch: Option<u64>,
  pub(crate) accesskit: Option<accesskit_winit::Adapter>,
  pub(crate) destroyed: bool,
}

impl std::fmt::Debug for WindowEntry {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("WindowEntry")
      .field("id", &self.id)
      .field("label", &self.label)
      .field("scale_factor", &self.scale_factor)
      .finish_non_exhaustive()
  }
}

impl WindowEntry {
  /// Advances UI animations, renders the UI tree and swaps the buffers.
  pub(crate) fn render(&mut self, now: Instant) {
    if let Some(title) = self.ui.take_window_title() {
      if self.window.title() != title {
        self.window.set_title(&title);
      }
    }
    let size = self.window.inner_size();
    if size.width == 0 || size.height == 0 {
      return;
    }
    let scale = self.window.scale_factor();
    self.scale_factor = scale;
    self.ui.set_viewport(size.width, size.height, scale);
    let prepared = self.ui.prepare(now);
    self.next_deadline = prepared.next_deadline;
    let wants_pointer = self.ui.wants_pointer_cursor();
    if wants_pointer != self.pointer_cursor {
      self.pointer_cursor = wants_pointer;
      self.window.set_cursor(if wants_pointer {
        winit::window::CursorIcon::Pointer
      } else {
        winit::window::CursorIcon::Default
      });
    }
    if let Err(err) = self.gl_context.make_current(&self.gl_surface) {
      log::error!("failed to make OpenGL context current: {err}");
      return;
    }
    self.renderer.render(&self.gl, &self.ui, now);
    #[cfg(debug_assertions)]
    if !self.screenshot_taken {
      if let Some(path) = std::env::var_os("TAURI_OPENGL_SCREENSHOT") {
        let delay_ms = std::env::var("TAURI_OPENGL_SCREENSHOT_DELAY_MS")
          .ok()
          .and_then(|v| v.parse::<u64>().ok())
          .unwrap_or(900);
        if now.saturating_duration_since(self.created_at)
          >= std::time::Duration::from_millis(delay_ms)
        {
          self.screenshot_taken = true;
          if let Err(err) =
            tauri_ui::Renderer::save_screenshot(&self.gl, &path, size.width, size.height)
          {
            log::warn!("failed to save screenshot: {err}");
          }
        }
      }
    }
    if let Some(adapter) = self.accesskit.as_mut() {
      let ui = &self.ui;
      adapter.update_if_active(|| ui.accesskit_tree_update());
    }
    if let Err(err) = self.gl_surface.swap_buffers(&self.gl_context) {
      log::error!("failed to swap OpenGL buffers: {err}");
    }
    self.last_frame = now;
  }

  /// Updates the OpenGL surface and UI viewport after a resize or DPI change.
  pub(crate) fn handle_resize(&mut self, width: u32, height: u32, scale: f64) {
    self.scale_factor = scale;
    self.ui.set_viewport(width.max(1), height.max(1), scale);
    if let (Some(w), Some(h)) = (
      std::num::NonZeroU32::new(width),
      std::num::NonZeroU32::new(height),
    ) {
      let _ = self.gl_context.make_current(&self.gl_surface);
      self.gl_surface.resize(&self.gl_context, w, h);
    }
    self.window.request_redraw();
  }
}

/// A native webview handle handed to `with_webview` closures.
#[derive(Clone, Debug)]
pub struct NativeWebview {
  /// Window that owns the native UI surface.
  pub window_id: WindowId,
  /// Webview label.
  pub label: String,
}

/// State shared by all runtime operations on the event loop thread.
pub struct MainThreadState<T: UserEvent> {
  pub(crate) windows: RefCell<HashMap<WindowId, Rc<RefCell<WindowEntry>>>>,
  pub(crate) callback: RefCell<Option<Box<dyn FnMut(tauri_runtime::RunEvent<T>)>>>,
  pub(crate) exit_code: Cell<i32>,
  pub(crate) device_event_filter: Cell<DeviceEventFilter>,
  pub(crate) had_window: Cell<bool>,
}

impl<T: UserEvent> std::fmt::Debug for MainThreadState<T> {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("MainThreadState")
      .field("windows", &self.windows.borrow().len())
      .field("exit_code", &self.exit_code.get())
      .finish()
  }
}

impl<T: UserEvent> MainThreadState<T> {
  pub(crate) fn new(callback: Box<dyn FnMut(tauri_runtime::RunEvent<T>)>) -> Self {
    Self {
      windows: RefCell::new(HashMap::new()),
      callback: RefCell::new(Some(callback)),
      exit_code: Cell::new(0),
      device_event_filter: Cell::new(DeviceEventFilter::default()),
      had_window: Cell::new(false),
    }
  }

  pub(crate) fn first_window(&self) -> Option<Rc<RefCell<WindowEntry>>> {
    self.windows.borrow().values().next().cloned()
  }

  pub(crate) fn window(&self, id: WindowId) -> Option<Rc<RefCell<WindowEntry>>> {
    self.windows.borrow().get(&id).cloned()
  }

  pub(crate) fn set_theme(&self, theme: Option<Theme>) {
    for entry in self.windows.borrow().values() {
      let mut entry = entry.borrow_mut();
      entry.theme = theme;
      entry.window.set_theme(to_winit_theme(theme));
      match theme {
        Some(Theme::Dark) => entry.ui.set_dark_mode(true),
        Some(Theme::Light) => entry.ui.set_dark_mode(false),
        _ => {}
      }
      entry.window.request_redraw();
    }
  }

  pub(crate) fn set_device_event_filter(&self, filter: DeviceEventFilter) {
    self.device_event_filter.set(filter);
  }

  pub(crate) fn emit(&self, event: tauri_runtime::RunEvent<T>) {
    if let Ok(mut callback) = self.callback.try_borrow_mut() {
      if let Some(callback) = callback.as_mut() {
        callback(event);
      }
    }
  }
}

// ---------------------------------------------------------------------------
// Conversion helpers
// ---------------------------------------------------------------------------

pub(crate) fn to_winit_size(size: Size) -> WinitSize {
  match size {
    Size::Logical(l) => WinitSize::Logical(WinitLogicalSize::new(l.width, l.height)),
    Size::Physical(p) => WinitSize::Physical(WinitPhysicalSize::new(p.width, p.height)),
  }
}

pub(crate) fn to_winit_position(position: Position) -> WinitPosition {
  match position {
    Position::Logical(l) => WinitPosition::Logical(WinitLogicalPosition::new(l.x, l.y)),
    Position::Physical(p) => WinitPosition::Physical(WinitPhysicalPosition::new(p.x, p.y)),
  }
}

fn to_winit_cursor_icon(icon: CursorIcon) -> WinitCursorIcon {
  match icon {
    CursorIcon::Default => WinitCursorIcon::Default,
    CursorIcon::Crosshair => WinitCursorIcon::Crosshair,
    CursorIcon::Hand => WinitCursorIcon::Pointer,
    CursorIcon::Arrow => WinitCursorIcon::Default,
    CursorIcon::Move => WinitCursorIcon::Move,
    CursorIcon::Text => WinitCursorIcon::Text,
    CursorIcon::Wait => WinitCursorIcon::Wait,
    CursorIcon::Help => WinitCursorIcon::Help,
    CursorIcon::Progress => WinitCursorIcon::Progress,
    CursorIcon::NotAllowed => WinitCursorIcon::NotAllowed,
    CursorIcon::ContextMenu => WinitCursorIcon::ContextMenu,
    CursorIcon::Cell => WinitCursorIcon::Cell,
    CursorIcon::VerticalText => WinitCursorIcon::VerticalText,
    CursorIcon::Alias => WinitCursorIcon::Alias,
    CursorIcon::Copy => WinitCursorIcon::Copy,
    CursorIcon::NoDrop => WinitCursorIcon::NoDrop,
    CursorIcon::Grab => WinitCursorIcon::Grab,
    CursorIcon::Grabbing => WinitCursorIcon::Grabbing,
    CursorIcon::AllScroll => WinitCursorIcon::AllScroll,
    CursorIcon::ZoomIn => WinitCursorIcon::ZoomIn,
    CursorIcon::ZoomOut => WinitCursorIcon::ZoomOut,
    CursorIcon::EResize => WinitCursorIcon::EResize,
    CursorIcon::NResize => WinitCursorIcon::NResize,
    CursorIcon::NeResize => WinitCursorIcon::NeResize,
    CursorIcon::NwResize => WinitCursorIcon::NwResize,
    CursorIcon::SResize => WinitCursorIcon::SResize,
    CursorIcon::SeResize => WinitCursorIcon::SeResize,
    CursorIcon::SwResize => WinitCursorIcon::SwResize,
    CursorIcon::WResize => WinitCursorIcon::WResize,
    CursorIcon::EwResize => WinitCursorIcon::EwResize,
    CursorIcon::NsResize => WinitCursorIcon::NsResize,
    CursorIcon::NeswResize => WinitCursorIcon::NeswResize,
    CursorIcon::NwseResize => WinitCursorIcon::NwseResize,
    CursorIcon::ColResize => WinitCursorIcon::ColResize,
    CursorIcon::RowResize => WinitCursorIcon::RowResize,
    _ => WinitCursorIcon::Default,
  }
}

fn to_winit_resize_direction(direction: ResizeDirection) -> WinitResizeDirection {
  match direction {
    ResizeDirection::East => WinitResizeDirection::East,
    ResizeDirection::North => WinitResizeDirection::North,
    ResizeDirection::NorthEast => WinitResizeDirection::NorthEast,
    ResizeDirection::NorthWest => WinitResizeDirection::NorthWest,
    ResizeDirection::South => WinitResizeDirection::South,
    ResizeDirection::SouthEast => WinitResizeDirection::SouthEast,
    ResizeDirection::SouthWest => WinitResizeDirection::SouthWest,
    ResizeDirection::West => WinitResizeDirection::West,
  }
}

fn enabled_buttons(flags: &WindowFlags) -> WindowButtons {
  let mut buttons = WindowButtons::all();
  if !flags.closable {
    buttons.remove(WindowButtons::CLOSE);
  }
  if !flags.minimizable {
    buttons.remove(WindowButtons::MINIMIZE);
  }
  if !flags.maximizable || !flags.resizable {
    buttons.remove(WindowButtons::MAXIMIZE);
  }
  buttons
}

fn window_level(flags: &WindowFlags) -> WindowLevel {
  if flags.always_on_top {
    WindowLevel::AlwaysOnTop
  } else if flags.always_on_bottom {
    WindowLevel::AlwaysOnBottom
  } else {
    WindowLevel::Normal
  }
}

fn window_op_err(err: impl std::fmt::Display) -> Error {
  Error::WindowOperation(err.to_string())
}

// ---------------------------------------------------------------------------
// Context helpers
// ---------------------------------------------------------------------------

impl<T: UserEvent> Context<T> {
  pub(crate) fn with_window<F>(&self, id: WindowId, f: F) -> Result<()>
  where
    F:
      FnOnce(&ActiveEventLoop, &Context<T>, &MainThreadState<T>, &mut WindowEntry) + Send + 'static,
  {
    self.send_task(move |event_loop, context, state| {
      if let Some(entry) = state.window(id) {
        let mut entry = entry.borrow_mut();
        if !entry.destroyed {
          f(event_loop, context, state, &mut entry);
        }
      }
    })
  }

  pub(crate) fn window_request<F, R>(&self, id: WindowId, f: F) -> Result<R>
  where
    F: FnOnce(&ActiveEventLoop, &Context<T>, &MainThreadState<T>, &mut WindowEntry) -> Result<R>
      + Send
      + 'static,
    R: Send + 'static,
  {
    self.request(move |event_loop, context, state| {
      let entry = state.window(id).ok_or(Error::WindowNotFound)?;
      let mut entry = entry.borrow_mut();
      if entry.destroyed {
        return Err(Error::WindowNotFound);
      }
      f(event_loop, context, state, &mut entry)
    })?
  }

  pub(crate) fn create_window_from_handle<
    F: Fn(tauri_runtime::window::RawWindow<'_>) + Send + 'static,
  >(
    self: &Arc<Self>,
    pending: PendingWindow<T, crate::OpenGl<T>>,
    after_window_creation: Option<F>,
  ) -> Result<DetachedWindow<T, crate::OpenGl<T>>> {
    let context = self.clone();
    crate::app::create_window(&context, pending, after_window_creation)
  }

  pub(crate) fn create_webview_for_window(
    self: &Arc<Self>,
    window_id: WindowId,
    pending: PendingWebview<T, crate::OpenGl<T>>,
  ) -> Result<DetachedWebview<T, crate::OpenGl<T>>> {
    let context = self.clone();
    crate::app::create_webview(&context, window_id, pending)
  }
}

// ---------------------------------------------------------------------------
// Window dispatcher
// ---------------------------------------------------------------------------

/// Dispatcher for window operations.
pub struct WindowDispatcher<T: UserEvent> {
  window_id: WindowId,
  context: Arc<Context<T>>,
}

impl<T: UserEvent> std::fmt::Debug for WindowDispatcher<T> {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("WindowDispatcher")
      .field("window_id", &self.window_id)
      .finish()
  }
}

impl<T: UserEvent> Clone for WindowDispatcher<T> {
  fn clone(&self) -> Self {
    Self {
      window_id: self.window_id,
      context: self.context.clone(),
    }
  }
}

impl<T: UserEvent> WindowDispatcher<T> {
  pub(crate) fn new(window_id: WindowId, context: Arc<Context<T>>) -> Self {
    Self { window_id, context }
  }

  fn action<F>(&self, f: F) -> Result<()>
  where
    F:
      FnOnce(&ActiveEventLoop, &Context<T>, &MainThreadState<T>, &mut WindowEntry) + Send + 'static,
  {
    self.context.with_window(self.window_id, f)
  }

  fn try_action<F>(&self, f: F) -> Result<()>
  where
    F: FnOnce(&ActiveEventLoop, &Context<T>, &MainThreadState<T>, &mut WindowEntry) -> Result<()>
      + Send
      + 'static,
  {
    self.context.window_request(self.window_id, f)
  }

  fn get<F, R>(&self, f: F) -> Result<R>
  where
    F: FnOnce(&ActiveEventLoop, &Context<T>, &MainThreadState<T>, &mut WindowEntry) -> Result<R>
      + Send
      + 'static,
    R: Send + 'static,
  {
    self.context.window_request(self.window_id, f)
  }
}

impl<T: UserEvent> WindowDispatch<T> for WindowDispatcher<T> {
  type Runtime = crate::OpenGl<T>;
  type WindowBuilder = WindowBuilderWrapper;

  fn run_on_main_thread<F: FnOnce() + Send + 'static>(&self, f: F) -> Result<()> {
    self.context.send_task(move |_, _, _| f())
  }

  fn on_window_event<F: Fn(&WindowEvent) + Send + 'static>(&self, f: F) -> WindowEventId {
    let id = self.context.next_event_id();
    let _ = self.action(move |_, _, _, entry| {
      entry.listeners.insert(id, Rc::new(f));
    });
    id
  }

  fn set_ui(&self, ui: Ui) -> Result<()> {
    self.action(move |_, _, _, entry| {
      let (size, scale) = (entry.window.inner_size(), entry.window.scale_factor());
      entry.ui = ui;
      entry.ui.set_viewport(size.width, size.height, scale);
      entry.window.request_redraw();
    })
  }

  fn with_ui<F: FnOnce(&mut Ui) + Send + 'static>(&self, f: F) -> Result<()> {
    self.action(move |_, _, _, entry| {
      entry.ui.apply(f);
      entry.window.request_redraw();
    })
  }

  fn request_redraw(&self) -> Result<()> {
    self.action(|_, _, _, entry| {
      entry.window.request_redraw();
    })
  }

  fn scale_factor(&self) -> Result<f64> {
    self.get(|_, _, _, entry| Ok(entry.window.scale_factor()))
  }

  fn inner_position(&self) -> Result<PhysicalPosition<i32>> {
    self.get(|_, _, _, entry| {
      entry
        .window
        .inner_position()
        .map(|p| PhysicalPosition::new(p.x, p.y))
        .map_err(window_op_err)
    })
  }

  fn outer_position(&self) -> Result<PhysicalPosition<i32>> {
    self.get(|_, _, _, entry| {
      entry
        .window
        .outer_position()
        .map(|p| PhysicalPosition::new(p.x, p.y))
        .map_err(window_op_err)
    })
  }

  fn inner_size(&self) -> Result<PhysicalSize<u32>> {
    self.get(|_, _, _, entry| {
      let s = entry.window.inner_size();
      Ok(PhysicalSize::new(s.width, s.height))
    })
  }

  fn outer_size(&self) -> Result<PhysicalSize<u32>> {
    self.get(|_, _, _, entry| {
      let s = entry.window.outer_size();
      Ok(PhysicalSize::new(s.width, s.height))
    })
  }

  fn is_fullscreen(&self) -> Result<bool> {
    self.get(|_, _, _, entry| Ok(entry.window.fullscreen().is_some()))
  }

  fn is_minimized(&self) -> Result<bool> {
    self.get(|_, _, _, entry| Ok(entry.window.is_minimized().unwrap_or(false)))
  }

  fn is_maximized(&self) -> Result<bool> {
    self.get(|_, _, _, entry| Ok(entry.window.is_maximized()))
  }

  fn is_focused(&self) -> Result<bool> {
    self.get(|_, _, _, entry| Ok(entry.window.has_focus()))
  }

  fn is_decorated(&self) -> Result<bool> {
    self.get(|_, _, _, entry| Ok(entry.flags.decorations))
  }

  fn is_resizable(&self) -> Result<bool> {
    self.get(|_, _, _, entry| Ok(entry.flags.resizable))
  }

  fn is_maximizable(&self) -> Result<bool> {
    self.get(|_, _, _, entry| Ok(entry.flags.maximizable))
  }

  fn is_minimizable(&self) -> Result<bool> {
    self.get(|_, _, _, entry| Ok(entry.flags.minimizable))
  }

  fn is_closable(&self) -> Result<bool> {
    self.get(|_, _, _, entry| Ok(entry.flags.closable))
  }

  fn is_visible(&self) -> Result<bool> {
    self.get(|_, _, _, entry| Ok(entry.window.is_visible().unwrap_or(entry.flags.visible)))
  }

  fn is_enabled(&self) -> Result<bool> {
    self.get(|_, _, _, entry| Ok(entry.flags.enabled))
  }

  fn is_always_on_top(&self) -> Result<bool> {
    self.get(|_, _, _, entry| Ok(entry.flags.always_on_top))
  }

  fn title(&self) -> Result<String> {
    self.get(|_, _, _, entry| Ok(entry.window.title()))
  }

  fn current_monitor(&self) -> Result<Option<Monitor>> {
    self.get(|_, _, _, entry| Ok(entry.window.current_monitor().map(monitor_from_winit)))
  }

  fn primary_monitor(&self) -> Result<Option<Monitor>> {
    self.get(|event_loop, _, _, _| Ok(event_loop.primary_monitor().map(monitor_from_winit)))
  }

  fn monitor_from_point(&self, x: f64, y: f64) -> Result<Option<Monitor>> {
    self.get(move |event_loop, _, _, _| Ok(monitor_from_point(event_loop, x, y)))
  }

  fn available_monitors(&self) -> Result<Vec<Monitor>> {
    self.get(|event_loop, _, _, _| {
      Ok(
        event_loop
          .available_monitors()
          .map(monitor_from_winit)
          .collect(),
      )
    })
  }

  fn window_handle(&self) -> std::result::Result<WindowHandle<'_>, HandleError> {
    let raw: Result<SendRawWindowHandle> = self.get(|_, _, _, entry| Ok(entry.raw_window_handle));
    match raw {
      Ok(raw) => Ok(unsafe { WindowHandle::borrow_raw(raw.0) }),
      Err(_) => Err(HandleError::Unavailable),
    }
  }

  fn theme(&self) -> Result<Theme> {
    self.get(|_, _, _, entry| {
      Ok(entry.theme.unwrap_or(if entry.ui.theme().dark {
        Theme::Dark
      } else {
        Theme::Light
      }))
    })
  }

  fn center(&self) -> Result<()> {
    self.action(|_, _, _, entry| {
      if let Some(monitor) = entry
        .window
        .current_monitor()
        .or(entry.window.primary_monitor())
      {
        let monitor_size = monitor.size();
        let monitor_pos = monitor.position();
        let outer = entry.window.outer_size();
        let x = monitor_pos.x + (monitor_size.width as i32 - outer.width as i32) / 2;
        let y = monitor_pos.y + (monitor_size.height as i32 - outer.height as i32) / 2;
        entry
          .window
          .set_outer_position(WinitPhysicalPosition::new(x, y));
      }
    })
  }

  fn request_user_attention(&self, request_type: Option<UserAttentionType>) -> Result<()> {
    self.action(move |_, _, _, entry| {
      entry
        .window
        .request_user_attention(request_type.map(|t| match t {
          UserAttentionType::Critical => WinitUserAttentionType::Critical,
          UserAttentionType::Informational => WinitUserAttentionType::Informational,
        }));
    })
  }

  fn create_window<F: Fn(tauri_runtime::window::RawWindow<'_>) + Send + 'static>(
    &mut self,
    pending: PendingWindow<T, Self::Runtime>,
    after_window_creation: Option<F>,
  ) -> Result<DetachedWindow<T, Self::Runtime>> {
    self
      .context
      .create_window_from_handle(pending, after_window_creation)
  }

  fn create_webview(
    &mut self,
    pending: PendingWebview<T, Self::Runtime>,
  ) -> Result<DetachedWebview<T, Self::Runtime>> {
    self
      .context
      .create_webview_for_window(self.window_id, pending)
  }

  fn set_resizable(&self, resizable: bool) -> Result<()> {
    self.action(move |_, _, _, entry| {
      entry.flags.resizable = resizable;
      entry.window.set_resizable(resizable);
      entry
        .window
        .set_enabled_buttons(enabled_buttons(&entry.flags));
    })
  }

  fn set_enabled(&self, enabled: bool) -> Result<()> {
    self.action(move |_, _, _, entry| {
      entry.flags.enabled = enabled;
      log::debug!("set_enabled is not supported by the native OpenGL runtime on this platform");
    })
  }

  fn set_maximizable(&self, maximizable: bool) -> Result<()> {
    self.action(move |_, _, _, entry| {
      entry.flags.maximizable = maximizable;
      entry
        .window
        .set_enabled_buttons(enabled_buttons(&entry.flags));
    })
  }

  fn set_minimizable(&self, minimizable: bool) -> Result<()> {
    self.action(move |_, _, _, entry| {
      entry.flags.minimizable = minimizable;
      entry
        .window
        .set_enabled_buttons(enabled_buttons(&entry.flags));
    })
  }

  fn set_closable(&self, closable: bool) -> Result<()> {
    self.action(move |_, _, _, entry| {
      entry.flags.closable = closable;
      entry
        .window
        .set_enabled_buttons(enabled_buttons(&entry.flags));
    })
  }

  fn set_title<S: Into<String>>(&self, title: S) -> Result<()> {
    let title = title.into();
    self.action(move |_, _, _, entry| {
      entry.window.set_title(&title);
    })
  }

  fn maximize(&self) -> Result<()> {
    self.action(|_, _, _, entry| {
      entry.window.set_maximized(true);
    })
  }

  fn unmaximize(&self) -> Result<()> {
    self.action(|_, _, _, entry| {
      entry.window.set_maximized(false);
    })
  }

  fn minimize(&self) -> Result<()> {
    self.action(|_, _, _, entry| {
      entry.window.set_minimized(true);
    })
  }

  fn unminimize(&self) -> Result<()> {
    self.action(|_, _, _, entry| {
      entry.window.set_minimized(false);
    })
  }

  fn show(&self) -> Result<()> {
    self.action(|_, _, _, entry| {
      entry.flags.visible = true;
      entry.window.set_visible(true);
    })
  }

  fn hide(&self) -> Result<()> {
    self.action(|_, _, _, entry| {
      entry.flags.visible = false;
      entry.window.set_visible(false);
    })
  }

  fn close(&self) -> Result<()> {
    crate::app::request_close_window(&self.context, self.window_id);
    Ok(())
  }

  fn destroy(&self) -> Result<()> {
    let window_id = self.window_id;
    self.context.send_task(move |event_loop, context, state| {
      crate::app::destroy_window(event_loop, context, state, window_id);
    })
  }

  fn set_decorations(&self, decorations: bool) -> Result<()> {
    self.action(move |_, _, _, entry| {
      entry.flags.decorations = decorations;
      entry.window.set_decorations(decorations);
    })
  }

  fn set_shadow(&self, enable: bool) -> Result<()> {
    self.action(move |_, _, _, _entry| {
      log::debug!("set_shadow({enable}) is not supported by the native OpenGL runtime");
    })
  }

  fn set_always_on_bottom(&self, always_on_bottom: bool) -> Result<()> {
    self.action(move |_, _, _, entry| {
      entry.flags.always_on_bottom = always_on_bottom;
      if always_on_bottom {
        entry.flags.always_on_top = false;
      }
      entry.window.set_window_level(window_level(&entry.flags));
    })
  }

  fn set_always_on_top(&self, always_on_top: bool) -> Result<()> {
    self.action(move |_, _, _, entry| {
      entry.flags.always_on_top = always_on_top;
      if always_on_top {
        entry.flags.always_on_bottom = false;
      }
      entry.window.set_window_level(window_level(&entry.flags));
    })
  }

  fn set_visible_on_all_workspaces(&self, visible_on_all_workspaces: bool) -> Result<()> {
    self.action(move |_, _, _, _entry| {
      log::debug!(
        "set_visible_on_all_workspaces({visible_on_all_workspaces}) is not supported by the native OpenGL runtime"
      );
    })
  }

  fn set_background_color(&self, color: Option<Color>) -> Result<()> {
    self.action(move |_, _, _, entry| {
      if let Some(color) = color {
        let ui_color = to_ui_color(color);
        entry.background = ui_color;
        entry.ui.set_theme({
          let mut theme = entry.ui.theme().clone();
          theme.background = ui_color;
          theme
        });
      }
      entry.window.request_redraw();
    })
  }

  fn set_content_protected(&self, protected: bool) -> Result<()> {
    self.action(move |_, _, _, entry| {
      entry.window.set_content_protected(protected);
    })
  }

  fn set_size(&self, size: Size) -> Result<()> {
    self.action(move |_, _, _, entry| {
      let _ = entry.window.request_inner_size(to_winit_size(size));
    })
  }

  fn set_min_size(&self, size: Option<Size>) -> Result<()> {
    self.action(move |_, _, _, entry| {
      entry.window.set_min_inner_size(size.map(to_winit_size));
    })
  }

  fn set_max_size(&self, size: Option<Size>) -> Result<()> {
    self.action(move |_, _, _, entry| {
      entry.window.set_max_inner_size(size.map(to_winit_size));
    })
  }

  fn set_size_constraints(&self, constraints: WindowSizeConstraints) -> Result<()> {
    self.action(move |_, _, _, entry| {
      let min = match (constraints.min_width, constraints.min_height) {
        (Some(w), Some(h)) => Some(WinitSize::Logical(WinitLogicalSize::new(
          pixel_unit(w),
          pixel_unit(h),
        ))),
        _ => None,
      };
      let max = match (constraints.max_width, constraints.max_height) {
        (Some(w), Some(h)) => Some(WinitSize::Logical(WinitLogicalSize::new(
          pixel_unit(w),
          pixel_unit(h),
        ))),
        _ => None,
      };
      entry.window.set_min_inner_size(min);
      entry.window.set_max_inner_size(max);
    })
  }

  fn set_position(&self, position: Position) -> Result<()> {
    self.action(move |_, _, _, entry| {
      entry.window.set_outer_position(to_winit_position(position));
    })
  }

  fn set_fullscreen(&self, fullscreen: bool) -> Result<()> {
    self.action(move |_, _, _, entry| {
      entry
        .window
        .set_fullscreen(fullscreen.then_some(Fullscreen::Borderless(None)));
    })
  }

  fn set_fullscreen_on_monitor(&self, position: PhysicalPosition<f64>) -> Result<()> {
    self.action(move |event_loop, _, _, entry| {
      let monitor = event_loop.available_monitors().find(|monitor| {
        let pos = monitor.position();
        let size = monitor.size();
        position.x >= pos.x as f64
          && position.y >= pos.y as f64
          && position.x < pos.x as f64 + size.width as f64
          && position.y < pos.y as f64 + size.height as f64
      });
      entry
        .window
        .set_fullscreen(Some(Fullscreen::Borderless(monitor)));
    })
  }

  #[cfg(target_os = "macos")]
  fn set_simple_fullscreen(&self, enable: bool) -> Result<()> {
    self.set_fullscreen(enable)
  }

  fn set_focus(&self) -> Result<()> {
    self.action(|_, _, _, entry| {
      entry.window.focus_window();
    })
  }

  fn set_focusable(&self, focusable: bool) -> Result<()> {
    self.action(move |_, _, _, entry| {
      entry.flags.focusable = focusable;
    })
  }

  fn set_icon(&self, icon: Icon<'_>) -> Result<()> {
    let winit_icon = WinitIcon::from_rgba(icon.rgba.to_vec(), icon.width, icon.height)
      .map_err(|e| Error::InvalidIcon(Box::new(e)))?;
    self.action(move |_, _, _, entry| {
      entry.window.set_window_icon(Some(winit_icon));
    })
  }

  fn set_skip_taskbar(&self, skip: bool) -> Result<()> {
    self.action(move |_, _, _, _entry| {
      log::debug!("set_skip_taskbar({skip}) is not supported by the native OpenGL runtime");
    })
  }

  fn set_cursor_grab(&self, grab: bool) -> Result<()> {
    self.try_action(move |_, _, _, entry| {
      let result = if grab {
        entry
          .window
          .set_cursor_grab(CursorGrabMode::Locked)
          .or_else(|_| entry.window.set_cursor_grab(CursorGrabMode::Confined))
      } else {
        entry.window.set_cursor_grab(CursorGrabMode::None)
      };
      result.map_err(window_op_err)
    })
  }

  fn set_cursor_visible(&self, visible: bool) -> Result<()> {
    self.action(move |_, _, _, entry| {
      entry.window.set_cursor_visible(visible);
    })
  }

  fn set_cursor_icon(&self, icon: CursorIcon) -> Result<()> {
    self.action(move |_, _, _, entry| {
      entry.window.set_cursor(to_winit_cursor_icon(icon));
    })
  }

  fn set_cursor_position<Pos: Into<Position>>(&self, position: Pos) -> Result<()> {
    let position = to_winit_position(position.into());
    self.try_action(move |_, _, _, entry| {
      entry
        .window
        .set_cursor_position(position)
        .map_err(window_op_err)
    })
  }

  fn set_ignore_cursor_events(&self, ignore: bool) -> Result<()> {
    self.try_action(move |_, _, _, entry| {
      entry
        .window
        .set_cursor_hittest(!ignore)
        .map_err(window_op_err)
    })
  }

  fn start_dragging(&self) -> Result<()> {
    self.try_action(|_, _, _, entry| entry.window.drag_window().map_err(window_op_err))
  }

  fn start_resize_dragging(&self, direction: ResizeDirection) -> Result<()> {
    self.try_action(move |_, _, _, entry| {
      entry
        .window
        .drag_resize_window(to_winit_resize_direction(direction))
        .map_err(window_op_err)
    })
  }

  fn set_badge_count(&self, _count: Option<i64>, _desktop_filename: Option<String>) -> Result<()> {
    log::debug!("set_badge_count is not supported by the native OpenGL runtime");
    Ok(())
  }

  fn set_badge_label(&self, _label: Option<String>) -> Result<()> {
    log::debug!("set_badge_label is not supported by the native OpenGL runtime");
    Ok(())
  }

  fn set_overlay_icon(&self, _icon: Option<Icon<'_>>) -> Result<()> {
    log::debug!("set_overlay_icon is not supported by the native OpenGL runtime");
    Ok(())
  }

  fn set_progress_bar(&self, _progress_state: ProgressBarState) -> Result<()> {
    log::debug!("set_progress_bar is not supported by the native OpenGL runtime");
    Ok(())
  }

  fn set_title_bar_style(&self, _style: tauri_utils::TitleBarStyle) -> Result<()> {
    log::debug!("set_title_bar_style is not supported by the native OpenGL runtime");
    Ok(())
  }

  fn set_traffic_light_position(&self, _position: Position) -> Result<()> {
    log::debug!("set_traffic_light_position is not supported by the native OpenGL runtime");
    Ok(())
  }

  fn set_theme(&self, theme: Option<Theme>) -> Result<()> {
    self.action(move |_, _, _, entry| {
      entry.theme = theme;
      entry.window.set_theme(to_winit_theme(theme));
      match theme {
        Some(Theme::Dark) => entry.ui.set_dark_mode(true),
        Some(Theme::Light) => entry.ui.set_dark_mode(false),
        _ => {}
      }
      entry.window.request_redraw();
    })
  }
}

fn pixel_unit(unit: tauri_runtime::dpi::PixelUnit) -> f64 {
  match unit {
    tauri_runtime::dpi::PixelUnit::Physical(v) => v.0 as f64,
    tauri_runtime::dpi::PixelUnit::Logical(v) => v.0,
  }
}

// ---------------------------------------------------------------------------
// Webview dispatcher
// ---------------------------------------------------------------------------

/// Dispatcher for the native UI surface exposed through Tauri's webview API.
pub struct OpenGlWebviewDispatcher<T: UserEvent> {
  window_id: WindowId,
  webview_id: u64,
  context: Arc<Context<T>>,
}

impl<T: UserEvent> std::fmt::Debug for OpenGlWebviewDispatcher<T> {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("OpenGlWebviewDispatcher")
      .field("window_id", &self.window_id)
      .field("webview_id", &self.webview_id)
      .finish()
  }
}

impl<T: UserEvent> Clone for OpenGlWebviewDispatcher<T> {
  fn clone(&self) -> Self {
    Self {
      window_id: self.window_id,
      webview_id: self.webview_id,
      context: self.context.clone(),
    }
  }
}

impl<T: UserEvent> OpenGlWebviewDispatcher<T> {
  pub(crate) fn new(window_id: WindowId, webview_id: u64, context: Arc<Context<T>>) -> Self {
    Self {
      window_id,
      webview_id,
      context,
    }
  }

  fn window_action<F>(&self, f: F) -> Result<()>
  where
    F:
      FnOnce(&ActiveEventLoop, &Context<T>, &MainThreadState<T>, &mut WindowEntry) + Send + 'static,
  {
    self.context.with_window(self.window_id, f)
  }

  fn window_get<F, R>(&self, f: F) -> Result<R>
  where
    F: FnOnce(&ActiveEventLoop, &Context<T>, &MainThreadState<T>, &mut WindowEntry) -> Result<R>
      + Send
      + 'static,
    R: Send + 'static,
  {
    self.context.window_request(self.window_id, f)
  }
}

impl<T: UserEvent> WebviewDispatch<T> for OpenGlWebviewDispatcher<T> {
  type Runtime = crate::OpenGl<T>;

  fn run_on_main_thread<F: FnOnce() + Send + 'static>(&self, f: F) -> Result<()> {
    self.context.send_task(move |_, _, _| f())
  }

  fn on_webview_event<F: Fn(&WebviewEvent) + Send + 'static>(&self, f: F) -> WebviewEventId {
    let id = self.context.next_event_id();
    let _ = self.window_action(move |_, _, _, entry| {
      entry.webview_listeners.insert(id, Rc::new(f));
    });
    id
  }

  fn with_webview<F: FnOnce(Box<dyn std::any::Any>) + Send + 'static>(&self, f: F) -> Result<()> {
    let window_id = self.window_id;
    let webview_id = self.webview_id;
    self.context.request(move |_, _, state| -> Result<()> {
      let entry = state.window(window_id).ok_or(Error::WindowNotFound)?;
      let entry = entry.borrow();
      let label = entry
        .webviews
        .get(&webview_id)
        .map(|w| w.label.clone())
        .unwrap_or_else(|| entry.label.clone());
      drop(entry);
      f(Box::new(NativeWebview { window_id, label }));
      Ok(())
    })?
  }

  #[cfg(any(debug_assertions, feature = "devtools"))]
  fn open_devtools(&self) {
    log::debug!("open_devtools is not supported by the native OpenGL runtime");
  }

  #[cfg(any(debug_assertions, feature = "devtools"))]
  fn close_devtools(&self) {
    log::debug!("close_devtools is not supported by the native OpenGL runtime");
  }

  #[cfg(any(debug_assertions, feature = "devtools"))]
  fn is_devtools_open(&self) -> Result<bool> {
    Ok(false)
  }

  fn url(&self) -> Result<String> {
    let webview_id = self.webview_id;
    self.window_get(move |_, _, _, entry| {
      Ok(
        entry
          .webviews
          .get(&webview_id)
          .map(|w| w.url.clone())
          .unwrap_or_else(|| "tauri://localhost".to_string()),
      )
    })
  }

  fn bounds(&self) -> Result<Rect> {
    self.window_get(|_, _, _, entry| {
      let size = entry.window.inner_size();
      Ok(Rect {
        position: Position::Physical(PhysicalPosition::new(0, 0)),
        size: Size::Physical(PhysicalSize::new(size.width, size.height)),
      })
    })
  }

  fn position(&self) -> Result<PhysicalPosition<i32>> {
    Ok(PhysicalPosition::new(0, 0))
  }

  fn size(&self) -> Result<PhysicalSize<u32>> {
    self.window_get(|_, _, _, entry| {
      let size = entry.window.inner_size();
      Ok(PhysicalSize::new(size.width, size.height))
    })
  }

  fn navigate(&self, _url: url::Url) -> Result<()> {
    Err(Error::Unsupported("webview navigation"))
  }

  fn reload(&self) -> Result<()> {
    Err(Error::Unsupported("webview reload"))
  }

  fn print(&self) -> Result<()> {
    Err(Error::Unsupported("webview printing"))
  }

  fn close(&self) -> Result<()> {
    crate::app::request_close_window(&self.context, self.window_id);
    Ok(())
  }

  fn set_bounds(&self, _bounds: Rect) -> Result<()> {
    // The native UI surface always fills the window.
    Ok(())
  }

  fn set_size(&self, _size: Size) -> Result<()> {
    Ok(())
  }

  fn set_position(&self, _position: Position) -> Result<()> {
    Ok(())
  }

  fn set_focus(&self) -> Result<()> {
    self.window_action(|_, _, _, entry| {
      entry.window.focus_window();
    })
  }

  fn hide(&self) -> Result<()> {
    self.window_action(|_, _, _, entry| {
      entry.flags.visible = false;
      entry.window.set_visible(false);
    })
  }

  fn show(&self) -> Result<()> {
    self.window_action(|_, _, _, entry| {
      entry.flags.visible = true;
      entry.window.set_visible(true);
    })
  }

  fn eval_script<S: Into<String>>(&self, _script: S) -> Result<()> {
    Err(Error::Unsupported("JavaScript evaluation"))
  }

  fn eval_script_with_callback<S: Into<String>>(
    &self,
    _script: S,
    _callback: impl Fn(String) + Send + 'static,
  ) -> Result<()> {
    Err(Error::Unsupported("JavaScript evaluation"))
  }

  fn reparent(&self, _window_id: WindowId) -> Result<()> {
    Err(Error::Unsupported("reparenting webviews"))
  }

  fn cookies_for_url(&self, _url: url::Url) -> Result<Vec<tauri_runtime::Cookie<'static>>> {
    Err(Error::Unsupported("cookies"))
  }

  fn cookies(&self) -> Result<Vec<tauri_runtime::Cookie<'static>>> {
    Err(Error::Unsupported("cookies"))
  }

  fn set_cookie(&self, _cookie: cookie::Cookie<'_>) -> Result<()> {
    Err(Error::Unsupported("cookies"))
  }

  fn delete_cookie(&self, _cookie: cookie::Cookie<'_>) -> Result<()> {
    Err(Error::Unsupported("cookies"))
  }

  fn set_auto_resize(&self, _auto_resize: bool) -> Result<()> {
    Ok(())
  }

  fn set_zoom(&self, _scale_factor: f64) -> Result<()> {
    Err(Error::Unsupported("webview zoom"))
  }

  fn set_background_color(&self, color: Option<Color>) -> Result<()> {
    self.window_action(move |_, _, _, entry| {
      if let Some(color) = color {
        let ui_color = to_ui_color(color);
        entry.background = ui_color;
        let mut theme = entry.ui.theme().clone();
        theme.background = ui_color;
        entry.ui.set_theme(theme);
      }
      entry.window.request_redraw();
    })
  }

  fn clear_all_browsing_data(&self) -> Result<()> {
    Ok(())
  }
}
