// Copyright 2019-2024 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! Native OpenGL runtime for Tauri.
//!
//! This crate replaces the previous WebView based runtime. Windows are created
//! with [`winit`], OpenGL 3.3 Core contexts are created with [`glutin`] and the
//! interface is rendered directly through OpenGL using the [`tauri_ui`] engine.

#![doc(
  html_logo_url = "https://github.com/tauri-apps/tauri/raw/dev/.github/icon.png",
  html_favicon_url = "https://github.com/tauri-apps/tauri/raw/dev/.github/icon.png"
)]

mod app;
mod builder;
mod window;

use std::{
  any::TypeId,
  cell::Cell,
  fmt,
  marker::PhantomData,
  sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
    mpsc,
  },
  thread::ThreadId,
};

use app::AppHandler;
use raw_window_handle::{DisplayHandle, HandleError, RawDisplayHandle, RawWindowHandle};
use tauri_runtime::{
  DeviceEventFilter, Error, EventLoopProxy, Result, RunEvent, Runtime, RuntimeHandle, UserEvent,
  dpi::{PhysicalPosition, PhysicalSize},
  monitor::Monitor,
  webview::{DetachedWebview, PendingWebview},
  window::{DetachedWindow, PendingWindow, RawWindow, WindowId},
};
use tauri_utils::Theme;
use winit::{
  event_loop::{ActiveEventLoop, EventLoop},
  monitor::MonitorHandle,
};

pub use builder::WindowBuilderWrapper;
pub(crate) use window::{MainThreadState, WindowEntry};
pub use window::{NativeWebview, OpenGlWebviewDispatcher, WindowDispatcher};

/// Converts a winit monitor into a Tauri monitor descriptor.
pub(crate) fn monitor_from_winit(monitor: MonitorHandle) -> Monitor {
  let size = monitor.size();
  let position = monitor.position();
  Monitor {
    name: monitor.name(),
    size: PhysicalSize::new(size.width, size.height),
    position: PhysicalPosition::new(position.x, position.y),
    work_area: tauri_runtime::dpi::PhysicalRect {
      position: PhysicalPosition::new(position.x, position.y),
      size: PhysicalSize::new(size.width, size.height),
    },
    scale_factor: monitor.scale_factor(),
  }
}

pub(crate) fn monitor_from_point(event_loop: &ActiveEventLoop, x: f64, y: f64) -> Option<Monitor> {
  event_loop
    .available_monitors()
    .find(|monitor| {
      let position = monitor.position();
      let size = monitor.size();
      x >= position.x as f64
        && y >= position.y as f64
        && x < position.x as f64 + size.width as f64
        && y < position.y as f64 + size.height as f64
    })
    .map(monitor_from_winit)
}

/// A raw display handle that can be sent between threads.
#[derive(Clone, Copy)]
pub(crate) struct SendRawDisplayHandle(pub RawDisplayHandle);
unsafe impl Send for SendRawDisplayHandle {}
unsafe impl Sync for SendRawDisplayHandle {}

/// A raw window handle that can be sent between threads.
#[derive(Clone, Copy)]
pub(crate) struct SendRawWindowHandle(pub RawWindowHandle);
unsafe impl Send for SendRawWindowHandle {}
unsafe impl Sync for SendRawWindowHandle {}

/// Task executed on the event loop thread with access to the active event loop,
/// runtime context and main-thread state.
pub(crate) type TaskFn<T> =
  Box<dyn FnOnce(&ActiveEventLoop, &Context<T>, &MainThreadState<T>) + Send + 'static>;

/// Internal messages sent to the winit event loop.
pub(crate) enum Message<T: UserEvent> {
  UserEvent(T),
  Task(TaskFn<T>),
  Accessibility(accesskit_winit::Event),
  RequestExit(i32),
}

impl<T: UserEvent> fmt::Debug for Message<T> {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::UserEvent(e) => f.debug_tuple("UserEvent").field(e).finish(),
      Self::Task(_) => f.write_str("Task"),
      Self::Accessibility(_) => f.write_str("Accessibility"),
      Self::RequestExit(code) => f.debug_tuple("RequestExit").field(code).finish(),
    }
  }
}

/// Shared runtime context that can be cloned across threads.
pub(crate) struct Context<T: UserEvent> {
  pub proxy: winit::event_loop::EventLoopProxy<Message<T>>,
  pub main_thread_id: ThreadId,
  pub next_window_id: AtomicU32,
  pub next_webview_id: AtomicU32,
  pub next_event_id: AtomicU32,
  pub raw_display_handle: SendRawDisplayHandle,
}

impl<T: UserEvent> fmt::Debug for Context<T> {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.debug_struct("Context")
      .field("main_thread_id", &self.main_thread_id)
      .finish()
  }
}

impl<T: UserEvent> From<accesskit_winit::Event> for Message<T> {
  fn from(event: accesskit_winit::Event) -> Self {
    Self::Accessibility(event)
  }
}

impl<T: UserEvent> Context<T> {
  fn next_window_id(&self) -> WindowId {
    self.next_window_id.fetch_add(1, Ordering::Relaxed).into()
  }

  fn next_webview_id(&self) -> u64 {
    self.next_webview_id.fetch_add(1, Ordering::Relaxed) as u64
  }

  fn next_event_id(&self) -> u32 {
    self.next_event_id.fetch_add(1, Ordering::Relaxed)
  }

  /// Runs `f` immediately if called from the event loop thread while an active
  /// event loop context is installed, otherwise queues it as a user message.
  pub(crate) fn send_task<F>(&self, f: F) -> Result<()>
  where
    F: FnOnce(&ActiveEventLoop, &Context<T>, &MainThreadState<T>) + Send + 'static,
  {
    if is_active::<T>() {
      let _ = with_active::<T, ()>(|event_loop, context, state| f(event_loop, context, state));
      return Ok(());
    }
    self
      .proxy
      .send_event(Message::Task(Box::new(f)))
      .map_err(|_| Error::EventLoopClosed)
  }

  /// Runs `f` on the event loop thread and waits for its result.
  pub(crate) fn request<F, R>(&self, f: F) -> Result<R>
  where
    F: FnOnce(&ActiveEventLoop, &Context<T>, &MainThreadState<T>) -> R + Send + 'static,
    R: Send + 'static,
  {
    if is_active::<T>() {
      return with_active::<T, R>(f).ok_or(Error::EventLoopClosed);
    }
    if std::thread::current().id() == self.main_thread_id {
      // The main thread can only execute runtime operations from inside an
      // active event loop callback; blocking here would deadlock.
      return Err(Error::EventLoopClosed);
    }
    let (tx, rx) = mpsc::sync_channel(1);
    self
      .proxy
      .send_event(Message::Task(Box::new(
        move |event_loop, context, state| {
          let _ = tx.send(f(event_loop, context, state));
        },
      )))
      .map_err(|_| Error::EventLoopClosed)?;
    rx.recv().map_err(|_| Error::FailedToReceiveMessage)
  }

  fn next_window_id_for_task(&self) -> WindowId {
    self.next_window_id()
  }

  pub(crate) fn next_webview_id_for_task(&self) -> u64 {
    self.next_webview_id()
  }
}

struct ActiveCtx<T: UserEvent> {
  event_loop: *const ActiveEventLoop,
  context: *const Context<T>,
  state: *const MainThreadState<T>,
  type_id: TypeId,
}

thread_local! {
  static ACTIVE: Cell<*const ()> = const { Cell::new(std::ptr::null()) };
}

pub(crate) fn is_active<T: UserEvent>() -> bool {
  ACTIVE.with(|cell| {
    let ptr = cell.get();
    if ptr.is_null() {
      return false;
    }
    // SAFETY: the pointer is only ever set from `ActiveGuard<T>`.
    let ctx = unsafe { &*(ptr as *const ActiveCtx<T>) };
    ctx.type_id == TypeId::of::<T>()
  })
}

pub(crate) fn with_active<T: UserEvent, R>(
  f: impl FnOnce(&ActiveEventLoop, &Context<T>, &MainThreadState<T>) -> R,
) -> Option<R> {
  ACTIVE.with(|cell| {
    let ptr = cell.get();
    if ptr.is_null() {
      return None;
    }
    let ctx = unsafe { &*(ptr as *const ActiveCtx<T>) };
    if ctx.type_id != TypeId::of::<T>() {
      return None;
    }
    Some(f(
      unsafe { &*ctx.event_loop },
      unsafe { &*ctx.context },
      unsafe { &*ctx.state },
    ))
  })
}

/// Installs the active event loop context for the duration of an event loop
/// callback, allowing runtime operations called from user code to run inline.
pub(crate) struct ActiveGuard<T: UserEvent> {
  prev: *const (),
  _ctx: Box<ActiveCtx<T>>,
}

impl<T: UserEvent> ActiveGuard<T> {
  pub(crate) fn enter(
    event_loop: &ActiveEventLoop,
    context: &Context<T>,
    state: &MainThreadState<T>,
  ) -> Self {
    let ctx = Box::new(ActiveCtx {
      event_loop: event_loop as *const ActiveEventLoop,
      context: context as *const Context<T>,
      state: state as *const MainThreadState<T>,
      type_id: TypeId::of::<T>(),
    });
    let ptr = ctx.as_ref() as *const ActiveCtx<T> as *const ();
    let prev = ACTIVE.with(|cell| {
      let prev = cell.get();
      cell.set(ptr);
      prev
    });
    Self { prev, _ctx: ctx }
  }
}

impl<T: UserEvent> Drop for ActiveGuard<T> {
  fn drop(&mut self) {
    ACTIVE.with(|cell| cell.set(self.prev));
  }
}

/// Event loop proxy created by the runtime.
pub struct EventProxy<T: UserEvent> {
  context: Arc<Context<T>>,
}

impl<T: UserEvent> fmt::Debug for EventProxy<T> {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str("EventProxy")
  }
}

impl<T: UserEvent> Clone for EventProxy<T> {
  fn clone(&self) -> Self {
    Self {
      context: self.context.clone(),
    }
  }
}

impl<T: UserEvent> EventLoopProxy<T> for EventProxy<T> {
  fn send_event(&self, event: T) -> Result<()> {
    self
      .context
      .proxy
      .send_event(Message::UserEvent(event))
      .map_err(|_| Error::EventLoopClosed)
  }
}

/// The native OpenGL Tauri runtime.
pub struct OpenGl<T: UserEvent> {
  event_loop: Option<EventLoop<Message<T>>>,
  context: Arc<Context<T>>,
  _marker: PhantomData<T>,
}

impl<T: UserEvent> fmt::Debug for OpenGl<T> {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.debug_struct("OpenGl").finish_non_exhaustive()
  }
}

impl<T: UserEvent> OpenGl<T> {
  fn new_impl(any_thread: bool) -> Result<Self> {
    let mut builder = EventLoop::<Message<T>>::with_user_event();
    if any_thread {
      #[cfg(windows)]
      {
        use winit::platform::windows::EventLoopBuilderExtWindows;
        builder.with_any_thread(true);
      }
      #[cfg(any(
        target_os = "linux",
        target_os = "dragonfly",
        target_os = "freebsd",
        target_os = "netbsd",
        target_os = "openbsd"
      ))]
      {
        #[cfg(feature = "x11")]
        {
          use winit::platform::x11::EventLoopBuilderExtX11;
          builder.with_any_thread(true);
        }
        #[cfg(all(not(feature = "x11"), feature = "wayland"))]
        {
          use winit::platform::wayland::EventLoopBuilderExtWayland;
          builder.with_any_thread(true);
        }
      }
    }
    let event_loop = builder
      .build()
      .map_err(|e| Error::WindowOperation(e.to_string()))?;

    let raw_display_handle = {
      use raw_window_handle::HasDisplayHandle;
      let owned = event_loop.owned_display_handle();
      let raw = owned
        .display_handle()
        .map(|h| h.as_raw())
        .map_err(|e| Error::WindowOperation(e.to_string()))?;
      SendRawDisplayHandle(raw)
    };
    let proxy = event_loop.create_proxy();
    let context = Arc::new(Context {
      proxy,
      main_thread_id: std::thread::current().id(),
      next_window_id: AtomicU32::new(1),
      next_webview_id: AtomicU32::new(1),
      next_event_id: AtomicU32::new(1),
      raw_display_handle,
    });
    Ok(Self {
      event_loop: Some(event_loop),
      context,
      _marker: PhantomData,
    })
  }
}

impl<T: UserEvent> Runtime<T> for OpenGl<T> {
  type WindowDispatcher = WindowDispatcher<T>;
  type WebviewDispatcher = OpenGlWebviewDispatcher<T>;
  type Handle = OpenGlHandle<T>;
  type EventLoopProxy = EventProxy<T>;

  fn new(_args: tauri_runtime::RuntimeInitArgs) -> Result<Self> {
    Self::new_impl(false)
  }

  #[cfg(any(
    windows,
    target_os = "linux",
    target_os = "dragonfly",
    target_os = "freebsd",
    target_os = "netbsd",
    target_os = "openbsd"
  ))]
  fn new_any_thread(_args: tauri_runtime::RuntimeInitArgs) -> Result<Self> {
    Self::new_impl(true)
  }

  fn create_proxy(&self) -> Self::EventLoopProxy {
    EventProxy {
      context: self.context.clone(),
    }
  }

  fn handle(&self) -> Self::Handle {
    OpenGlHandle {
      context: self.context.clone(),
    }
  }

  fn create_window<F: Fn(RawWindow<'_>) + Send + 'static>(
    &self,
    pending: PendingWindow<T, Self>,
    after_window_creation: Option<F>,
  ) -> Result<DetachedWindow<T, Self>> {
    app::create_window(&self.context, pending, after_window_creation)
  }

  fn create_webview(
    &self,
    window_id: WindowId,
    pending: PendingWebview<T, Self>,
  ) -> Result<DetachedWebview<T, Self>> {
    app::create_webview(&self.context, window_id, pending)
  }

  fn primary_monitor(&self) -> Option<Monitor> {
    self
      .context
      .request(|event_loop, _, _| event_loop.primary_monitor().map(monitor_from_winit))
      .ok()
      .flatten()
  }

  fn monitor_from_point(&self, x: f64, y: f64) -> Option<Monitor> {
    self
      .context
      .request(move |event_loop, _, _| monitor_from_point(event_loop, x, y))
      .ok()
      .flatten()
  }

  fn available_monitors(&self) -> Vec<Monitor> {
    self
      .context
      .request(|event_loop, _, _| {
        event_loop
          .available_monitors()
          .map(monitor_from_winit)
          .collect()
      })
      .unwrap_or_default()
  }

  fn cursor_position(&self) -> Result<PhysicalPosition<f64>> {
    self.context.request(|_, _, state| {
      state
        .first_window()
        .and_then(|entry| {
          let pos = entry.borrow().cursor_pos;
          Some(PhysicalPosition::new(pos.0, pos.1))
        })
        .ok_or(Error::FailedToGetCursorPosition)
    })?
  }

  fn set_theme(&self, theme: Option<Theme>) {
    let _ = self.context.send_task(move |_, _, state| {
      state.set_theme(theme);
    });
  }

  #[cfg(target_os = "macos")]
  fn set_activation_policy(&mut self, _activation_policy: tauri_runtime::ActivationPolicy) {}

  #[cfg(target_os = "macos")]
  fn set_activate_ignoring_other_apps(&mut self, _ignore: bool) {}

  #[cfg(target_os = "macos")]
  fn set_dock_visibility(&mut self, _visible: bool) {}

  #[cfg(target_os = "macos")]
  fn show(&self) {}

  #[cfg(target_os = "macos")]
  fn hide(&self) {}

  fn set_device_event_filter(&mut self, filter: DeviceEventFilter) {
    let _ = self.context.send_task(move |_, _, state| {
      state.set_device_event_filter(filter);
    });
  }

  #[cfg(desktop)]
  fn run_iteration<F: FnMut(RunEvent<T>) + 'static>(&mut self, callback: F) {
    // Winit's high-level event loop cannot be stepped manually. Running the
    // full loop here is the closest behaviour for this deprecated API; it
    // returns once the application exits.
    if let Some(event_loop) = self.event_loop.take() {
      let mut handler = AppHandler::new(self.context.clone(), Box::new(callback));
      let _ = event_loop.run_app(&mut handler);
    }
  }

  fn run_return<F: FnMut(RunEvent<T>) + 'static>(mut self, callback: F) -> i32 {
    let event_loop = match self.event_loop.take() {
      Some(event_loop) => event_loop,
      None => return 0,
    };
    let mut handler = AppHandler::new(self.context.clone(), Box::new(callback));
    let _ = event_loop.run_app(&mut handler);
    handler.exit_code()
  }

  fn run<F: FnMut(RunEvent<T>) + 'static>(self, callback: F) {
    let code = self.run_return(callback);
    if code != 0 {
      log::debug!("native runtime exiting with code {code}");
    }
  }
}

/// A [`Send`] handle to the native OpenGL runtime.
pub struct OpenGlHandle<T: UserEvent> {
  context: Arc<Context<T>>,
}

impl<T: UserEvent> fmt::Debug for OpenGlHandle<T> {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str("OpenGlHandle")
  }
}

impl<T: UserEvent> Clone for OpenGlHandle<T> {
  fn clone(&self) -> Self {
    Self {
      context: self.context.clone(),
    }
  }
}

impl<T: UserEvent> RuntimeHandle<T> for OpenGlHandle<T> {
  type Runtime = OpenGl<T>;

  fn create_proxy(&self) -> EventProxy<T> {
    EventProxy {
      context: self.context.clone(),
    }
  }

  #[cfg(target_os = "macos")]
  fn set_activation_policy(
    &self,
    _activation_policy: tauri_runtime::ActivationPolicy,
  ) -> Result<()> {
    Ok(())
  }

  #[cfg(target_os = "macos")]
  fn set_dock_visibility(&self, _visible: bool) -> Result<()> {
    Ok(())
  }

  fn request_exit(&self, code: i32) -> Result<()> {
    self
      .context
      .proxy
      .send_event(Message::RequestExit(code))
      .map_err(|_| Error::EventLoopClosed)
  }

  fn create_window<F: Fn(RawWindow<'_>) + Send + 'static>(
    &self,
    pending: PendingWindow<T, Self::Runtime>,
    after_window_creation: Option<F>,
  ) -> Result<DetachedWindow<T, Self::Runtime>> {
    app::create_window(&self.context, pending, after_window_creation)
  }

  fn create_webview(
    &self,
    window_id: WindowId,
    pending: PendingWebview<T, Self::Runtime>,
  ) -> Result<DetachedWebview<T, Self::Runtime>> {
    app::create_webview(&self.context, window_id, pending)
  }

  fn run_on_main_thread<F: FnOnce() + Send + 'static>(&self, f: F) -> Result<()> {
    self.context.send_task(move |_, _, _| f())
  }

  /// **SAFETY:** the display handle is only valid while the event loop lives.
  fn display_handle(&self) -> std::result::Result<DisplayHandle<'_>, HandleError> {
    // SAFETY: the raw display handle is owned by the winit event loop which is
    // kept alive by the runtime for the lifetime of the application.
    Ok(unsafe { DisplayHandle::borrow_raw(self.context.raw_display_handle.0) })
  }

  fn primary_monitor(&self) -> Result<Option<Monitor>> {
    self
      .context
      .request(|event_loop, _, _| event_loop.primary_monitor().map(monitor_from_winit))
  }

  fn monitor_from_point(&self, x: f64, y: f64) -> Result<Option<Monitor>> {
    self
      .context
      .request(move |event_loop, _, _| monitor_from_point(event_loop, x, y))
  }

  fn available_monitors(&self) -> Result<Vec<Monitor>> {
    self.context.request(|event_loop, _, _| {
      event_loop
        .available_monitors()
        .map(monitor_from_winit)
        .collect()
    })
  }

  fn cursor_position(&self) -> Result<PhysicalPosition<f64>> {
    self.context.request(|_, _, state| {
      state
        .first_window()
        .and_then(|entry| {
          let pos = entry.borrow().cursor_pos;
          Some(PhysicalPosition::new(pos.0, pos.1))
        })
        .ok_or(Error::FailedToGetCursorPosition)
    })?
  }

  fn set_theme(&self, theme: Option<Theme>) {
    let _ = self.context.send_task(move |_, _, state| {
      state.set_theme(theme);
    });
  }

  #[cfg(target_os = "macos")]
  fn show(&self) -> Result<()> {
    Ok(())
  }

  #[cfg(target_os = "macos")]
  fn hide(&self) -> Result<()> {
    Ok(())
  }

  fn set_device_event_filter(&self, filter: DeviceEventFilter) {
    let _ = self.context.send_task(move |_, _, state| {
      state.set_device_event_filter(filter);
    });
  }

  #[cfg(target_os = "android")]
  fn find_class<'a>(
    &self,
    _env: &mut jni::JNIEnv<'a>,
    _activity: &jni::objects::JObject<'_>,
    _name: impl Into<String>,
  ) -> std::result::Result<jni::objects::JClass<'a>, jni::errors::Error> {
    unimplemented!("the native OpenGL runtime does not support Android")
  }

  #[cfg(target_os = "android")]
  fn run_on_android_context<F>(&self, _f: F)
  where
    F: FnOnce(&mut jni::JNIEnv, &jni::objects::JObject, &jni::objects::JObject) + Send + 'static,
  {
    unimplemented!("the native OpenGL runtime does not support Android")
  }
}
