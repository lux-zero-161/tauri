// Copyright 2019-2024 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! Winit application handler: window creation, OpenGL setup, event mapping and
//! the rendering loop.

use std::{
  cell::RefCell,
  marker::PhantomData,
  num::NonZeroU32,
  rc::Rc,
  sync::{Arc, mpsc},
};

use glutin::{
  config::{Config, ConfigTemplateBuilder, GlConfig},
  context::{ContextApi, ContextAttributesBuilder, GlProfile, Version},
  display::{GetGlDisplay, GlDisplay},
  prelude::*,
  surface::{SurfaceAttributesBuilder, SwapInterval, WindowSurface},
};
use glutin_winit::{DisplayBuilder, GlWindow};
use raw_window_handle::HasWindowHandle;
use tauri_runtime::{
  Error, ExitRequestedEventAction, Result, RunEvent, UserEvent,
  dpi::{PhysicalPosition, PhysicalSize},
  webview::{DetachedWebview, PendingWebview},
  window::{
    DetachedWindow, DetachedWindowWebview, DragDropEvent, PendingWindow, RawWindow, WindowEvent,
    WindowId,
  },
};
use tauri_ui::{Key as UiKey, Modifiers, PointerButton, Renderer, RendererOptions, Ui, UiInput};
use winit::{
  application::ApplicationHandler,
  event::{
    ElementState, Ime, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent as WinitWindowEvent,
  },
  event_loop::{ActiveEventLoop, ControlFlow},
  keyboard::{Key as WinitKey, NamedKey},
  window::WindowId as WinitWindowId,
};

use crate::window::MainThreadState;
use crate::window::WebviewEntry;
use crate::{
  ActiveGuard, Context, Message, OpenGlWebviewDispatcher, SendRawWindowHandle, WindowDispatcher,
  WindowEntry,
  builder::{WindowBuilderWrapper, from_winit_theme, to_ui_color},
  is_active,
  window::WindowFlags,
  with_active,
};

/// Runtime handler driven by the winit event loop.
pub struct AppHandler<T: UserEvent> {
  context: Arc<Context<T>>,
  state: MainThreadState<T>,
  ready_emitted: bool,
}

impl<T: UserEvent> std::fmt::Debug for AppHandler<T> {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("AppHandler")
      .field("state", &self.state)
      .finish()
  }
}

impl<T: UserEvent> AppHandler<T> {
  pub(crate) fn new(context: Arc<Context<T>>, callback: Box<dyn FnMut(RunEvent<T>)>) -> Self {
    let state = MainThreadState::new(callback);
    Self {
      context,
      state,
      ready_emitted: false,
    }
  }

  /// Exit code requested when the event loop stopped.
  pub fn exit_code(&self) -> i32 {
    self.state.exit_code.get()
  }
}

// ---------------------------------------------------------------------------
// Window / webview creation
// ---------------------------------------------------------------------------

fn config_score(config: &Config) -> i32 {
  let mut score = 0;
  score += config.num_samples() as i32 * 100;
  score += config.depth_size() as i32;
  if config.supports_transparency().unwrap_or(false) {
    score += 10;
  }
  score
}

fn center_position(
  event_loop: &ActiveEventLoop,
  builder: &WindowBuilderWrapper,
) -> Option<(f64, f64)> {
  let monitor = event_loop
    .primary_monitor()
    .or_else(|| event_loop.available_monitors().next())?;
  let scale = monitor.scale_factor();
  let msize = monitor.size();
  let mpos = monitor.position();
  let mw = msize.width as f64 / scale;
  let mh = msize.height as f64 / scale;
  let mx = mpos.x as f64 / scale;
  let my = mpos.y as f64 / scale;
  Some((
    mx + (mw - builder.inner_size.0) * 0.5,
    my + (mh - builder.inner_size.1) * 0.5,
  ))
}

#[cfg(windows)]
fn hwnd_from_raw(raw: raw_window_handle::RawWindowHandle) -> isize {
  match raw {
    raw_window_handle::RawWindowHandle::Win32(h) => h.hwnd.get() as isize,
    _ => 0,
  }
}

fn create_window_on_main<T: UserEvent, F: Fn(RawWindow<'_>) + Send + 'static>(
  event_loop: &ActiveEventLoop,
  context: &Arc<Context<T>>,
  state: &MainThreadState<T>,
  pending: PendingWindow<T, crate::OpenGl<T>>,
  after_window_creation: Option<F>,
) -> Result<DetachedWindow<T, crate::OpenGl<T>>> {
  let PendingWindow {
    label,
    mut window_builder,
    webview,
  } = pending;
  let desired_visible = window_builder.visible;
  let accesskit_enabled = std::env::var("TAURI_OPENGL_ACCESSKIT")
    .map(|v| v != "0")
    .unwrap_or(true);
  if accesskit_enabled {
    // The AccessKit winit adapter must be created while the window is hidden.
    window_builder.visible = false;
  }
  let window_id = context.next_window_id_for_task();
  let webview_https = webview
    .as_ref()
    .map(|w| w.webview_attributes.use_https_scheme)
    .unwrap_or(false);

  let center = if window_builder.center && window_builder.position.is_none() {
    center_position(event_loop, &window_builder)
  } else {
    None
  };
  let attrs = window_builder.to_window_attributes(center);
  let transparent = window_builder.transparent;

  let template = ConfigTemplateBuilder::new()
    .with_alpha_size(if transparent { 8 } else { 0 })
    .with_depth_size(0)
    .with_stencil_size(0)
    .with_transparency(transparent);

  let (window, gl_config) = DisplayBuilder::new()
    .with_window_attributes(Some(attrs))
    .build(event_loop, template, |configs| {
      configs
        .max_by_key(|config| config_score(config))
        .expect("at least one OpenGL configuration must be available")
    })
    .map_err(|err| {
      Error::WindowOperation(format!("failed to create window/OpenGL display: {err}"))
    })?;
  let window = window.ok_or(Error::CreateWindow)?;
  let accesskit = if accesskit_enabled {
    Some(accesskit_winit::Adapter::with_event_loop_proxy(
      event_loop,
      &window,
      context.proxy.clone(),
    ))
  } else {
    None
  };
  window.set_visible(desired_visible);
  window.set_ime_allowed(true);

  let raw_handle = window.window_handle().ok().map(|handle| handle.as_raw());
  let gl_display = gl_config.display();
  let context_attributes = ContextAttributesBuilder::new()
    .with_context_api(ContextApi::OpenGl(Some(Version::new(3, 3))))
    .with_profile(GlProfile::Core)
    .build(raw_handle);
  let not_current = unsafe { gl_display.create_context(&gl_config, &context_attributes) }
    .map_err(|err| Error::WindowOperation(format!("failed to create OpenGL 3.3 context: {err}")))?;
  let surface_attributes = window
    .build_surface_attributes(SurfaceAttributesBuilder::<WindowSurface>::new())
    .map_err(|err| Error::WindowOperation(format!("failed to create surface attributes: {err}")))?;
  let gl_surface = unsafe { gl_display.create_window_surface(&gl_config, &surface_attributes) }
    .map_err(|err| Error::WindowOperation(format!("failed to create window surface: {err}")))?;
  let gl_context = not_current.make_current(&gl_surface).map_err(|err| {
    Error::WindowOperation(format!("failed to make OpenGL context current: {err}"))
  })?;
  if std::env::var("TAURI_OPENGL_VSYNC")
    .map(|v| v != "0")
    .unwrap_or(true)
  {
    if let Some(interval) = NonZeroU32::new(1) {
      let _ = gl_surface.set_swap_interval(&gl_context, SwapInterval::Wait(interval));
    }
  } else {
    let _ = gl_surface.set_swap_interval(&gl_context, SwapInterval::DontWait);
  }

  let gl = Arc::new(unsafe {
    glow::Context::from_loader_function_cstr(|symbol| gl_display.get_proc_address(symbol))
  });
  let renderer = Renderer::new(&gl, RendererOptions::default())
    .map_err(|err| Error::CreateWebview(Box::new(std::io::Error::other(err))))?;

  let mut ui = Ui::new();
  let size = window.inner_size();
  let scale_factor = window.scale_factor();
  ui.set_viewport(size.width.max(1), size.height.max(1), scale_factor);
  let theme = window.theme().map(from_winit_theme);
  if let Some(theme) = theme {
    ui.set_dark_mode(theme == tauri_utils::Theme::Dark);
  }
  if let Some(color) = window_builder.background_color {
    let color = to_ui_color(color);
    let mut ui_theme = ui.theme().clone();
    ui_theme.background = color;
    ui.set_theme(ui_theme);
  }

  let raw_window_handle = raw_handle.unwrap_or_else(|| {
    raw_window_handle::RawWindowHandle::Win32(raw_window_handle::Win32WindowHandle::new(
      NonZeroU32::new(1).unwrap().try_into().unwrap(),
    ))
  });
  let background = window_builder
    .background_color
    .map(to_ui_color)
    .unwrap_or_else(|| ui.theme().background);
  let flags = WindowFlags {
    resizable: window_builder.resizable,
    maximizable: window_builder.maximizable,
    minimizable: window_builder.minimizable,
    closable: window_builder.closable,
    focusable: window_builder.focusable,
    decorations: window_builder.decorations,
    always_on_top: window_builder.always_on_top,
    always_on_bottom: window_builder.always_on_bottom,
    visible: window_builder.visible,
    enabled: true,
  };
  let entry = WindowEntry {
    id: window_id,
    label: label.clone(),
    window: Arc::new(window),
    gl_surface,
    gl_context,
    gl,
    renderer,
    ui,
    background,
    scale_factor,
    theme,
    cursor_pos: (0.0, 0.0),
    modifiers: Modifiers::default(),
    next_deadline: None,
    listeners: Default::default(),
    webview_listeners: Default::default(),
    webviews: Default::default(),
    raw_window_handle: SendRawWindowHandle(raw_window_handle),
    flags,
    last_frame: std::time::Instant::now(),
    created_at: std::time::Instant::now(),
    screenshot_taken: false,
    pointer_cursor: false,
    active_touch: None,
    accesskit,
    destroyed: false,
  };
  state
    .windows
    .borrow_mut()
    .insert(window_id, Rc::new(RefCell::new(entry)));
  state.had_window.set(true);

  if let Some(after) = after_window_creation {
    #[cfg(windows)]
    let raw = RawWindow {
      hwnd: hwnd_from_raw(raw_window_handle),
      _marker: &PhantomData,
    };
    #[cfg(not(windows))]
    let raw = RawWindow {
      _marker: &PhantomData,
    };
    after(raw);
  }

  let webview = if let Some(pending_webview) = webview {
    Some(create_webview_on_main(
      context,
      state,
      window_id,
      pending_webview,
    )?)
  } else {
    None
  };

  Ok(DetachedWindow {
    id: window_id,
    label,
    dispatcher: WindowDispatcher::new(window_id, context.clone()),
    webview: webview.map(|webview| DetachedWindowWebview {
      webview,
      use_https_scheme: webview_https,
    }),
  })
}

/// Creates a native window on the main thread.
pub(crate) fn create_window<T: UserEvent, F: Fn(RawWindow<'_>) + Send + 'static>(
  context: &Arc<Context<T>>,
  pending: PendingWindow<T, crate::OpenGl<T>>,
  after_window_creation: Option<F>,
) -> Result<DetachedWindow<T, crate::OpenGl<T>>> {
  if is_active::<T>() {
    let context = context.clone();
    let context_ref = context.clone();
    return with_active::<T, Result<DetachedWindow<T, crate::OpenGl<T>>>>(
      move |event_loop, _, state| {
        create_window_on_main(
          event_loop,
          &context_ref,
          state,
          pending,
          after_window_creation,
        )
      },
    )
    .ok_or(Error::EventLoopClosed)?;
  }
  if std::thread::current().id() == context.main_thread_id {
    return Err(Error::EventLoopClosed);
  }
  let (tx, rx) = mpsc::sync_channel(1);
  let ctx_for_task = context.clone();
  context
    .proxy
    .send_event(Message::Task(Box::new(move |event_loop, _, state| {
      let result = create_window_on_main(
        event_loop,
        &ctx_for_task,
        state,
        pending,
        after_window_creation,
      );
      let _ = tx.send(result);
    })))
    .map_err(|_| Error::EventLoopClosed)?;
  rx.recv().map_err(|_| Error::FailedToReceiveMessage)?
}

fn create_webview_on_main<T: UserEvent>(
  context: &Arc<Context<T>>,
  state: &MainThreadState<T>,
  window_id: WindowId,
  pending: PendingWebview<T, crate::OpenGl<T>>,
) -> Result<DetachedWebview<T, crate::OpenGl<T>>> {
  let label = pending.label.clone();
  let url = pending.url.clone();
  let webview_id = context.next_webview_id_for_task();
  let entry = state.window(window_id).ok_or(Error::WindowNotFound)?;
  entry.borrow_mut().webviews.insert(
    webview_id,
    WebviewEntry {
      label: label.clone(),
      url,
    },
  );
  Ok(DetachedWebview {
    label,
    dispatcher: OpenGlWebviewDispatcher::new(window_id, webview_id, context.clone()),
  })
}

/// Creates a native webview surface handle on the main thread.
pub(crate) fn create_webview<T: UserEvent>(
  context: &Arc<Context<T>>,
  window_id: WindowId,
  pending: PendingWebview<T, crate::OpenGl<T>>,
) -> Result<DetachedWebview<T, crate::OpenGl<T>>> {
  if is_active::<T>() {
    let context = context.clone();
    let context_ref = context.clone();
    return with_active::<T, Result<DetachedWebview<T, crate::OpenGl<T>>>>(move |_, _, state| {
      create_webview_on_main(&context_ref, state, window_id, pending)
    })
    .ok_or(Error::EventLoopClosed)?;
  }
  if std::thread::current().id() == context.main_thread_id {
    return Err(Error::EventLoopClosed);
  }
  let (tx, rx) = mpsc::sync_channel(1);
  let ctx_for_task = context.clone();
  context
    .proxy
    .send_event(Message::Task(Box::new(move |_, _, state| {
      let result = create_webview_on_main(&ctx_for_task, state, window_id, pending);
      let _ = tx.send(result);
    })))
    .map_err(|_| Error::EventLoopClosed)?;
  rx.recv().map_err(|_| Error::FailedToReceiveMessage)?
}

// ---------------------------------------------------------------------------
// Window events and lifecycle
// ---------------------------------------------------------------------------

fn emit_window_event<T: UserEvent>(
  context: &Context<T>,
  state: &MainThreadState<T>,
  window_id: WindowId,
  event: WindowEvent,
) {
  let Some(entry) = state.window(window_id) else {
    return;
  };
  let (label, listeners) = {
    let entry = entry.borrow();
    (
      entry.label.clone(),
      entry.listeners.values().cloned().collect::<Vec<_>>(),
    )
  };
  let _ = context;
  for listener in &listeners {
    listener(&event);
  }
  state.emit(RunEvent::WindowEvent { label, event });
}

/// Closes the window, giving Tauri's `CloseRequested` handlers a chance to
/// prevent the close.
pub(crate) fn close_window_request<T: UserEvent>(
  event_loop: &ActiveEventLoop,
  context: &Context<T>,
  state: &MainThreadState<T>,
  window_id: WindowId,
) {
  let (tx, rx) = mpsc::channel();
  emit_window_event(
    context,
    state,
    window_id,
    WindowEvent::CloseRequested { signal_tx: tx },
  );
  if matches!(rx.try_recv(), Ok(true)) {
    return;
  }
  destroy_window(event_loop, context, state, window_id);
}

/// Destroys the window immediately and emits `Destroyed`.
pub(crate) fn destroy_window<T: UserEvent>(
  event_loop: &ActiveEventLoop,
  context: &Context<T>,
  state: &MainThreadState<T>,
  window_id: WindowId,
) {
  let Some(rc) = state.window(window_id) else {
    return;
  };
  let (label, listeners) = {
    let mut entry = rc.borrow_mut();
    if entry.destroyed {
      return;
    }
    entry.destroyed = true;
    (
      entry.label.clone(),
      entry.listeners.values().cloned().collect::<Vec<_>>(),
    )
  };
  // Dropping the entry destroys the winit window, OpenGL surface and context.
  state.windows.borrow_mut().remove(&window_id);
  let event = WindowEvent::Destroyed;
  for listener in &listeners {
    listener(&event);
  }
  state.emit(RunEvent::WindowEvent { label, event });

  if state.windows.borrow().is_empty() {
    request_exit(event_loop, context, state, None);
  }
}

/// Processes an exit request through Tauri's `ExitRequested` event.
pub(crate) fn request_exit<T: UserEvent>(
  event_loop: &ActiveEventLoop,
  _context: &Context<T>,
  state: &MainThreadState<T>,
  code: Option<i32>,
) {
  let (tx, rx) = mpsc::channel();
  state.emit(RunEvent::ExitRequested { code, tx });
  if matches!(rx.try_recv(), Ok(ExitRequestedEventAction::Prevent)) {
    return;
  }
  state.exit_code.set(code.unwrap_or(0));
  event_loop.exit();
}

pub(crate) fn request_close_window<T: UserEvent>(context: &Context<T>, window_id: WindowId) {
  let _ = context.send_task(move |event_loop, context, state| {
    close_window_request(event_loop, context, state, window_id);
  });
}

/// Runs queued UI callbacks outside of any borrow of the UI tree.
fn drain_actions(entry: &Rc<RefCell<WindowEntry>>) {
  for _ in 0..32 {
    let actions = {
      let mut entry = match entry.try_borrow_mut() {
        Ok(entry) => entry,
        Err(_) => return,
      };
      entry.ui.take_actions()
    };
    if actions.is_empty() {
      break;
    }
    for action in actions {
      action();
    }
  }
}

fn window_id_for_winit<T: UserEvent>(
  state: &MainThreadState<T>,
  winit_id: WinitWindowId,
) -> Option<WindowId> {
  let windows = state.windows.borrow();
  windows.iter().find_map(|(id, entry)| {
    let entry = entry.borrow();
    (entry.window.id() == winit_id).then_some(*id)
  })
}

fn handle_window_event<T: UserEvent>(
  event_loop: &ActiveEventLoop,
  context: &Context<T>,
  state: &MainThreadState<T>,
  window_id: WindowId,
  event: WinitWindowEvent,
) {
  if let Some(cell) = state.window(window_id) {
    if let Ok(mut entry) = cell.try_borrow_mut() {
      let entry = &mut *entry;
      if let Some(adapter) = entry.accesskit.as_mut() {
        adapter.process_event(entry.window.as_ref(), &event);
      }
    }
  }
  match event {
    WinitWindowEvent::CloseRequested => {
      close_window_request(event_loop, context, state, window_id);
    }
    WinitWindowEvent::Destroyed => {
      destroy_window(event_loop, context, state, window_id);
    }
    WinitWindowEvent::RedrawRequested => {
      let Some(entry) = state.window(window_id) else {
        return;
      };
      let rendered = {
        let mut entry = match entry.try_borrow_mut() {
          Ok(entry) => entry,
          Err(_) => return,
        };
        if entry.destroyed {
          false
        } else {
          entry.render(std::time::Instant::now());
          true
        }
      };
      if rendered {
        drain_actions(&entry);
      }
    }
    WinitWindowEvent::Resized(size) => {
      let Some(entry) = state.window(window_id) else {
        return;
      };
      let now = std::time::Instant::now();
      {
        let mut entry = match entry.try_borrow_mut() {
          Ok(entry) => entry,
          Err(_) => return,
        };
        if entry.destroyed {
          return;
        }
        let scale = entry.window.scale_factor();
        entry.handle_resize(size.width, size.height, scale);
        entry.ui.handle_input(UiInput::PointerLeft, now);
      }
      emit_window_event(
        context,
        state,
        window_id,
        WindowEvent::Resized(PhysicalSize::new(size.width, size.height)),
      );
      drain_actions(&entry);
    }
    WinitWindowEvent::Moved(position) => {
      emit_window_event(
        context,
        state,
        window_id,
        WindowEvent::Moved(PhysicalPosition::new(position.x, position.y)),
      );
    }
    WinitWindowEvent::Focused(focused) => {
      let Some(entry) = state.window(window_id) else {
        return;
      };
      {
        let mut entry = match entry.try_borrow_mut() {
          Ok(entry) => entry,
          Err(_) => return,
        };
        entry
          .ui
          .handle_input(UiInput::FocusChanged { focused }, std::time::Instant::now());
        entry.window.request_redraw();
      }
      emit_window_event(context, state, window_id, WindowEvent::Focused(focused));
      drain_actions(&entry);
    }
    WinitWindowEvent::ScaleFactorChanged {
      scale_factor,
      inner_size_writer: _,
    } => {
      let Some(entry) = state.window(window_id) else {
        return;
      };
      let new_inner_size = {
        let mut entry = match entry.try_borrow_mut() {
          Ok(entry) => entry,
          Err(_) => return,
        };
        if entry.destroyed {
          return;
        }
        let size = entry.window.inner_size();
        entry.handle_resize(size.width, size.height, scale_factor);
        PhysicalSize::new(size.width, size.height)
      };
      emit_window_event(
        context,
        state,
        window_id,
        WindowEvent::ScaleFactorChanged {
          scale_factor,
          new_inner_size,
        },
      );
    }
    WinitWindowEvent::ThemeChanged(theme) => {
      let theme = from_winit_theme(theme);
      let Some(entry) = state.window(window_id) else {
        return;
      };
      {
        let mut entry = match entry.try_borrow_mut() {
          Ok(entry) => entry,
          Err(_) => return,
        };
        entry.theme = Some(theme);
        entry.ui.set_dark_mode(theme == tauri_utils::Theme::Dark);
        entry.window.request_redraw();
      }
      emit_window_event(context, state, window_id, WindowEvent::ThemeChanged(theme));
    }
    WinitWindowEvent::CursorMoved { position, .. } => {
      let Some(entry) = state.window(window_id) else {
        return;
      };
      {
        let mut entry = match entry.try_borrow_mut() {
          Ok(entry) => entry,
          Err(_) => return,
        };
        entry.cursor_pos = (position.x, position.y);
        entry.ui.handle_input(
          UiInput::PointerMoved {
            x: position.x as f32,
            y: position.y as f32,
          },
          std::time::Instant::now(),
        );
        entry.window.request_redraw();
      }
      drain_actions(&entry);
    }
    WinitWindowEvent::CursorLeft { .. } => {
      let Some(entry) = state.window(window_id) else {
        return;
      };
      {
        let mut entry = match entry.try_borrow_mut() {
          Ok(entry) => entry,
          Err(_) => return,
        };
        entry
          .ui
          .handle_input(UiInput::PointerLeft, std::time::Instant::now());
        entry.window.request_redraw();
      }
      drain_actions(&entry);
    }
    WinitWindowEvent::MouseInput {
      state: element_state,
      button,
      ..
    } => {
      let Some(entry) = state.window(window_id) else {
        return;
      };
      let pointer_button = match button {
        MouseButton::Left => PointerButton::Left,
        MouseButton::Right => PointerButton::Right,
        MouseButton::Middle => PointerButton::Middle,
        MouseButton::Back | MouseButton::Forward | MouseButton::Other(_) => PointerButton::Other,
      };
      let pressed = element_state == ElementState::Pressed;
      {
        let mut entry = match entry.try_borrow_mut() {
          Ok(entry) => entry,
          Err(_) => return,
        };
        let (x, y) = entry.cursor_pos;
        let modifiers = entry.modifiers;
        entry.ui.handle_input(
          UiInput::PointerButton {
            x: x as f32,
            y: y as f32,
            button: pointer_button,
            pressed,
            modifiers: modifiers,
          },
          std::time::Instant::now(),
        );
        entry.window.request_redraw();
      }
      drain_actions(&entry);
    }
    WinitWindowEvent::MouseWheel { delta, .. } => {
      let Some(entry) = state.window(window_id) else {
        return;
      };
      let (x, y) = {
        let entry = match entry.try_borrow() {
          Ok(entry) => entry,
          Err(_) => return,
        };
        let delta_y = match delta {
          MouseScrollDelta::LineDelta(_, y) => y * 48.0,
          MouseScrollDelta::PixelDelta(pos) => (pos.y as f32) / entry.scale_factor as f32,
        };
        (delta_y, 0.0f32)
      };
      let _ = y;
      {
        let mut entry = match entry.try_borrow_mut() {
          Ok(entry) => entry,
          Err(_) => return,
        };
        entry
          .ui
          .handle_input(UiInput::MouseWheel { y: x }, std::time::Instant::now());
        entry.window.request_redraw();
      }
      drain_actions(&entry);
    }
    WinitWindowEvent::ModifiersChanged(modifiers) => {
      let Some(entry) = state.window(window_id) else {
        return;
      };
      let state_modifiers = modifiers.state();
      let mut entry = match entry.try_borrow_mut() {
        Ok(entry) => entry,
        Err(_) => return,
      };
      entry.modifiers = Modifiers {
        shift: state_modifiers.shift_key(),
        ctrl: state_modifiers.control_key(),
        alt: state_modifiers.alt_key(),
        super_key: state_modifiers.super_key(),
      };
    }
    WinitWindowEvent::Ime(ime) => {
      let Some(entry) = state.window(window_id) else {
        return;
      };
      let input = match ime {
        Ime::Commit(text) => Some(UiInput::Text {
          text: text.to_string(),
        }),
        Ime::Preedit(text, _) => Some(UiInput::Preedit { text: text.clone() }),
        Ime::Enabled | Ime::Disabled => None,
      };
      if let Some(input) = input {
        {
          let mut entry = match entry.try_borrow_mut() {
            Ok(entry) => entry,
            Err(_) => return,
          };
          entry.ui.handle_input(input, std::time::Instant::now());
          entry.window.request_redraw();
        }
        drain_actions(&entry);
      }
    }
    WinitWindowEvent::HoveredFile(path) => {
      let position = state
        .window(window_id)
        .map(|entry| {
          let pos = entry.borrow().cursor_pos;
          PhysicalPosition::new(pos.0, pos.1)
        })
        .unwrap_or(PhysicalPosition::new(0.0, 0.0));
      emit_window_event(
        context,
        state,
        window_id,
        WindowEvent::DragDrop(DragDropEvent::Enter {
          paths: vec![path],
          position,
        }),
      );
    }
    WinitWindowEvent::DroppedFile(path) => {
      let position = state
        .window(window_id)
        .map(|entry| {
          let pos = entry.borrow().cursor_pos;
          PhysicalPosition::new(pos.0, pos.1)
        })
        .unwrap_or(PhysicalPosition::new(0.0, 0.0));
      emit_window_event(
        context,
        state,
        window_id,
        WindowEvent::DragDrop(DragDropEvent::Drop {
          paths: vec![path],
          position,
        }),
      );
    }
    WinitWindowEvent::HoveredFileCancelled => {
      emit_window_event(
        context,
        state,
        window_id,
        WindowEvent::DragDrop(DragDropEvent::Leave),
      );
    }
    WinitWindowEvent::Touch(touch) => {
      let Some(entry) = state.window(window_id) else {
        return;
      };
      let x = touch.location.x as f32;
      let y = touch.location.y as f32;
      let now = std::time::Instant::now();
      {
        let mut entry = match entry.try_borrow_mut() {
          Ok(entry) => entry,
          Err(_) => return,
        };
        let input = match touch.phase {
          TouchPhase::Started => {
            entry.active_touch = Some(touch.id);
            entry.cursor_pos = (touch.location.x, touch.location.y);
            Some(UiInput::PointerButton {
              x,
              y,
              button: PointerButton::Left,
              pressed: true,
              modifiers: Modifiers::default(),
            })
          }
          TouchPhase::Moved => {
            if entry.active_touch == Some(touch.id) {
              entry.cursor_pos = (touch.location.x, touch.location.y);
              Some(UiInput::PointerMoved { x, y })
            } else {
              None
            }
          }
          TouchPhase::Ended | TouchPhase::Cancelled => {
            if entry.active_touch == Some(touch.id) {
              entry.active_touch = None;
              Some(UiInput::PointerButton {
                x,
                y,
                button: PointerButton::Left,
                pressed: false,
                modifiers: Modifiers::default(),
              })
            } else {
              None
            }
          }
        };
        if let Some(input) = input {
          entry.ui.handle_input(input, now);
          entry.window.request_redraw();
        }
      }
      drain_actions(&entry);
    }
    WinitWindowEvent::KeyboardInput { event, .. } => {
      let Some(entry) = state.window(window_id) else {
        return;
      };
      if event.state != ElementState::Pressed {
        return;
      }
      let now = std::time::Instant::now();
      {
        let mut entry = match entry.try_borrow_mut() {
          Ok(entry) => entry,
          Err(_) => return,
        };
        let modifiers = entry.modifiers;
        let shortcut = if modifiers.ctrl || modifiers.super_key {
          match &event.logical_key {
            WinitKey::Character(s) => match s.to_lowercase().as_str() {
              "a" => Some(UiKey::SelectAll),
              "c" => Some(UiKey::Copy),
              "x" => Some(UiKey::Cut),
              "v" => Some(UiKey::Paste),
              "z" => Some(if modifiers.shift {
                UiKey::Redo
              } else {
                UiKey::Undo
              }),
              "y" => Some(UiKey::Redo),
              _ => None,
            },
            _ => None,
          }
        } else {
          None
        };
        let special = shortcut.or(match &event.logical_key {
          WinitKey::Named(NamedKey::Enter) => Some(UiKey::Enter),
          WinitKey::Named(NamedKey::Space) => Some(UiKey::Space),
          WinitKey::Named(NamedKey::Backspace) => Some(UiKey::Backspace),
          WinitKey::Named(NamedKey::Delete) => Some(UiKey::Delete),
          WinitKey::Named(NamedKey::Tab) => Some(UiKey::Tab),
          WinitKey::Named(NamedKey::Escape) => Some(UiKey::Escape),
          WinitKey::Named(NamedKey::ArrowLeft) => Some(UiKey::Left),
          WinitKey::Named(NamedKey::ArrowRight) => Some(UiKey::Right),
          WinitKey::Named(NamedKey::ArrowUp) => Some(UiKey::Up),
          WinitKey::Named(NamedKey::ArrowDown) => Some(UiKey::Down),
          WinitKey::Named(NamedKey::Home) => Some(UiKey::Home),
          WinitKey::Named(NamedKey::End) => Some(UiKey::End),
          _ => None,
        });
        if let Some(key) = special {
          if !event.repeat
            || matches!(
              key,
              UiKey::Backspace
                | UiKey::Delete
                | UiKey::Left
                | UiKey::Right
                | UiKey::Up
                | UiKey::Down
            )
          {
            entry.ui.handle_input(
              UiInput::Key {
                key,
                pressed: true,
                modifiers,
              },
              now,
            );
          }
        } else if !event.repeat && !modifiers.ctrl && !modifiers.super_key {
          if let Some(text) = event.text.as_ref() {
            let text = text.as_str();
            if !text.is_empty() && !text.chars().all(|c| c.is_control()) {
              entry.ui.handle_input(
                UiInput::Text {
                  text: text.to_string(),
                },
                now,
              );
            }
          }
        }
        entry.window.request_redraw();
      }
      drain_actions(&entry);
    }
    _ => {}
  }
}

// ---------------------------------------------------------------------------
// ApplicationHandler
// ---------------------------------------------------------------------------

impl<T: UserEvent> ApplicationHandler<Message<T>> for AppHandler<T> {
  fn resumed(&mut self, event_loop: &ActiveEventLoop) {
    let _guard = ActiveGuard::enter(event_loop, &self.context, &self.state);
    if !self.ready_emitted {
      self.ready_emitted = true;
      self.state.emit(RunEvent::Ready);
    } else {
      self.state.emit(RunEvent::Resumed);
    }
  }

  fn user_event(&mut self, event_loop: &ActiveEventLoop, event: Message<T>) {
    let _guard = ActiveGuard::enter(event_loop, &self.context, &self.state);
    match event {
      Message::UserEvent(event) => self.state.emit(RunEvent::UserEvent(event)),
      Message::Task(task) => task(event_loop, &self.context, &self.state),
      Message::Accessibility(event) => {
        if let Some(wid) = window_id_for_winit(&self.state, event.window_id) {
          if let Some(cell) = self.state.window(wid) {
            if let Ok(mut entry_ref) = cell.try_borrow_mut() {
              let entry = &mut *entry_ref;
              if let (Some(adapter), ui) = (entry.accesskit.as_mut(), &entry.ui) {
                if matches!(
                  event.window_event,
                  accesskit_winit::WindowEvent::InitialTreeRequested
                ) {
                  adapter.update_if_active(|| ui.accesskit_tree_update());
                }
              }
            }
          }
        }
      }
      Message::RequestExit(code) => {
        request_exit(event_loop, &self.context, &self.state, Some(code))
      }
    }
  }

  fn window_event(
    &mut self,
    event_loop: &ActiveEventLoop,
    window_id: WinitWindowId,
    event: WinitWindowEvent,
  ) {
    let Some(window_id) = window_id_for_winit(&self.state, window_id) else {
      return;
    };
    let _guard = ActiveGuard::enter(event_loop, &self.context, &self.state);
    handle_window_event(event_loop, &self.context, &self.state, window_id, event);
  }

  fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
    let now = std::time::Instant::now();
    let mut next_deadline: Option<std::time::Instant> = None;
    let mut request_redraw = Vec::new();
    {
      let windows = self.state.windows.borrow();
      for entry in windows.values() {
        let entry = entry.borrow();
        if entry.destroyed {
          continue;
        }
        if entry.ui.is_animating() {
          request_redraw.push(entry.window.clone());
        } else if cfg!(debug_assertions)
          && !entry.screenshot_taken
          && std::env::var_os("TAURI_OPENGL_SCREENSHOT").is_some()
        {
          request_redraw.push(entry.window.clone());
        } else if let Some(deadline) = entry.next_deadline {
          match next_deadline {
            Some(current) if current <= deadline => {}
            _ => next_deadline = Some(deadline),
          }
          if now >= deadline {
            request_redraw.push(entry.window.clone());
          }
        }
      }
    }
    for window in request_redraw {
      window.request_redraw();
    }
    match next_deadline {
      Some(deadline) if deadline > now => {
        event_loop.set_control_flow(ControlFlow::WaitUntil(deadline))
      }
      Some(_) => event_loop.set_control_flow(ControlFlow::Poll),
      None => event_loop.set_control_flow(ControlFlow::Wait),
    }
  }

  fn exiting(&mut self, event_loop: &ActiveEventLoop) {
    let _guard = ActiveGuard::enter(event_loop, &self.context, &self.state);
    self.state.emit(RunEvent::Exit);
  }
}
