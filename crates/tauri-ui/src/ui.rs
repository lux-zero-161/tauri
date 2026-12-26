// Copyright 2019-2024 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! Builder, interaction state and input handling of the native UI.

use std::{
  collections::{HashMap, hash_map::DefaultHasher},
  hash::{Hash, Hasher},
  sync::{Arc, Mutex},
  time::{Duration, Instant},
};

use crate::{
  color::Color,
  font::{FontStore, SharedFonts},
  geometry::{AlignItems, FlexDirection, FontWeight, JustifyContent, Padding, Rect, TextAlign},
  theme::Theme,
  widget::{
    Action, AnimationSpec, BoolAction, ButtonKind, ContainerStyle, ContextMenuItem, CustomPaint,
    FloatAction, Icon, ImageSource, IndexAction, MENUBAR_H, MenuBarMenu, Node, StringAction,
    TABLE_HEADER_H, TABLE_ROW_H, TREE_ROW_H, TableColumn, TextSpan, TrackSize, TreeNode,
    VirtualLabel, WidgetId, WidgetKind, flatten_tree,
  },
};

const ROOT_SCOPE_ID: u64 = 0x726f_6f74;
const TOOLTIP_DELAY: Duration = Duration::from_millis(550);

fn make_id(scope: u64, key: &str) -> u64 {
  let mut hasher = DefaultHasher::new();
  0x9e37_79b9u64.hash(&mut hasher);
  scope.hash(&mut hasher);
  key.hash(&mut hasher);
  hasher.finish()
}

fn make_auto_id(scope: u64, counter: u32) -> u64 {
  let mut hasher = DefaultHasher::new();
  0x51ed_270bu64.hash(&mut hasher);
  scope.hash(&mut hasher);
  counter.hash(&mut hasher);
  hasher.finish()
}

/// Mouse button involved in a pointer event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerButton {
  /// Left button.
  Left,
  /// Right button.
  Right,
  /// Middle button.
  Middle,
  /// Any other button.
  Other,
}

/// Keyboard modifiers state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
  /// Shift pressed.
  pub shift: bool,
  /// Control pressed.
  pub ctrl: bool,
  /// Alt pressed.
  pub alt: bool,
  /// Meta/Super/Command pressed.
  pub super_key: bool,
}

/// Non-text keys handled by the native UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
  /// Enter / Return.
  Enter,
  /// Space bar.
  Space,
  /// Backspace.
  Backspace,
  /// Delete.
  Delete,
  /// Tab.
  Tab,
  /// Escape.
  Escape,
  /// Left arrow.
  Left,
  /// Right arrow.
  Right,
  /// Up arrow.
  Up,
  /// Down arrow.
  Down,
  /// Home.
  Home,
  /// End.
  End,
  /// Select all text in the focused input (Ctrl/Cmd+A).
  SelectAll,
  /// Copy selected text (Ctrl/Cmd+C).
  Copy,
  /// Cut selected text (Ctrl/Cmd+X).
  Cut,
  /// Paste clipboard text (Ctrl/Cmd+V).
  Paste,
  /// Undo text edit (Ctrl/Cmd+Z).
  Undo,
  /// Redo text edit (Ctrl/Cmd+Y / Ctrl+Shift+Z).
  Redo,
}

/// Input event delivered to a [`Ui`] by the runtime.
#[derive(Clone, Debug)]
pub enum UiInput {
  /// Pointer moved to physical pixel coordinates relative to the window.
  PointerMoved {
    /// Physical X coordinate.
    x: f32,
    /// Physical Y coordinate.
    y: f32,
  },
  /// A pointer button was pressed or released at physical pixel coordinates.
  PointerButton {
    /// Physical X coordinate.
    x: f32,
    /// Physical Y coordinate.
    y: f32,
    /// Button.
    button: PointerButton,
    /// True on press, false on release.
    pressed: bool,
    /// Keyboard modifiers held during the click.
    modifiers: Modifiers,
  },
  /// Pointer left the window.
  PointerLeft,
  /// Mouse wheel scrolled; positive values scroll content up.
  MouseWheel {
    /// Scroll delta in logical pixels.
    y: f32,
  },
  /// A non-text key was pressed or released.
  Key {
    /// Key.
    key: Key,
    /// True on press, false on release.
    pressed: bool,
    /// Modifiers held during the event.
    modifiers: Modifiers,
  },
  /// Text input (already filtered for control characters).
  Text {
    /// Text to insert into the focused text input.
    text: String,
  },
  /// IME composition preview shown at the caret (empty string clears it).
  Preedit {
    /// Current composition text.
    text: String,
  },
  /// Window focus changed.
  FocusChanged {
    /// New focus state.
    focused: bool,
  },
}

/// Result of preparing a frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct PrepareResult {
  /// Earliest instant at which the runtime should render again, if any.
  pub next_deadline: Option<Instant>,
  /// Whether an animation is currently running.
  pub animating: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum BoundValue {
  Bool(bool),
  Text(String),
  Index(usize),
  Float(f32),
}

/// Persistent interaction state of a widget, keyed by [`WidgetId`].
#[derive(Clone, Debug)]
pub(crate) struct NodeState {
  pub hover_t: f32,
  pub press_t: f32,
  pub bound: Option<BoundValue>,
  pub checked: bool,
  pub selected: bool,
  pub text: String,
  /// Cursor position as a byte index into `text`.
  pub cursor: usize,
  /// Anchor of a text selection (byte index); the cursor is the active end.
  pub selection_anchor: Option<usize>,
  pub undo_stack: Vec<String>,
  pub redo_stack: Vec<String>,
  pub index: usize,
  pub slider_value: f32,
  pub open: bool,
  pub toggle_t: f32,
  pub dropdown_open: bool,
  pub open_t: f32,
  pub hovered_option: Option<usize>,
  pub scroll: f32,
  pub scroll_target: f32,
  /// Expanded/collapsed overrides for tree views (`path` or `!path`).
  pub open_paths: Vec<String>,
  /// `(start pointer y, start scroll)` while dragging the scrollbar.
  pub scroll_drag: Option<(f32, f32)>,
  pub anim_started: Option<Instant>,
  pub seen: u64,
}

impl Default for NodeState {
  fn default() -> Self {
    Self {
      hover_t: 0.0,
      press_t: 0.0,
      bound: None,
      checked: false,
      selected: false,
      text: String::new(),
      cursor: 0,
      selection_anchor: None,
      undo_stack: Vec::new(),
      redo_stack: Vec::new(),
      index: 0,
      slider_value: 0.0,
      open: false,
      toggle_t: 0.0,
      dropdown_open: false,
      open_t: 0.0,
      hovered_option: None,
      scroll: 0.0,
      scroll_target: 0.0,
      open_paths: Vec::new(),
      scroll_drag: None,
      anim_started: None,
      seen: 0,
    }
  }
}

#[derive(Debug)]
pub(crate) struct DropdownOverlay {
  pub node_id: WidgetId,
  pub rect: Rect,
  pub option_rects: Vec<Rect>,
}

#[derive(Debug)]
pub(crate) struct MenuOverlay {
  pub node_id: WidgetId,
  pub rect: Rect,
  pub item_rects: Vec<Rect>,
  pub items: Vec<ContextMenuItem>,
  pub hovered: Option<usize>,
  /// Optional anchor (x, y) for menu-bar menus instead of pointer placement.
  pub anchor: Option<(f32, f32)>,
  /// Index of the primary item whose submenu is open.
  pub submenu_open: Option<usize>,
  pub submenu_rect: Option<Rect>,
  pub submenu_item_rects: Vec<Rect>,
  pub submenu_items: Vec<ContextMenuItem>,
  pub submenu_hovered: Option<usize>,
}

#[derive(Clone, Debug)]
pub(crate) struct ToastOverlay {
  pub text: String,
  pub shown_at: Option<Instant>,
  pub duration_ms: u32,
  pub rect: Rect,
}

#[derive(Debug)]
pub(crate) struct TooltipOverlay {
  pub node_id: WidgetId,
  pub text: String,
  pub rect: Rect,
}

pub(crate) struct ModalState {
  pub node_id: WidgetId,
  pub panel: Node,
  pub on_close: Action,
  pub rect: Rect,
}

impl std::fmt::Debug for ModalState {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("ModalState")
      .field("node_id", &self.node_id)
      .field("rect", &self.rect)
      .finish()
  }
}

struct BuildScope {
  nodes: Vec<Node>,
  counter: u32,
  id: u64,
}

/// A handle used to configure a widget right after it has been created.
pub struct Response<'a> {
  pub(crate) ui: &'a mut Ui,
  pub(crate) id: WidgetId,
}

impl Response<'_> {
  /// The widget's node id.
  pub fn id(&self) -> WidgetId {
    self.id
  }

  /// Attaches a tooltip shown on hover.
  pub fn tooltip(self, text: impl Into<String>) -> Self {
    if let Some(node) = self.ui.node_mut(self.id) {
      node.tooltip = Some(text.into());
    }
    self
  }

  /// Attaches a context menu shown on right click.
  pub fn context_menu(self, items: Vec<ContextMenuItem>) -> Self {
    if let Some(node) = self.ui.node_mut(self.id) {
      node.context_menu = Some(items);
    }
    self
  }

  /// Applies a declarative entrance animation when the widget first appears.
  pub fn animate(self, spec: AnimationSpec) -> Self {
    if let Some(node) = self.ui.node_mut(self.id) {
      node.animation = Some(spec);
    }
    self
  }

  /// Sets an explicit width in logical pixels.
  pub fn width(self, width: f32) -> Self {
    if let Some(node) = self.ui.node_mut(self.id) {
      node.style.width = Some(width);
    }
    self
  }

  /// Sets an explicit height in logical pixels.
  pub fn height(self, height: f32) -> Self {
    if let Some(node) = self.ui.node_mut(self.id) {
      node.style.height = Some(height);
    }
    self
  }

  /// Sets the width as a percentage of the parent's inner width.
  pub fn width_percent(self, percent: f32) -> Self {
    if let Some(node) = self.ui.node_mut(self.id) {
      node.style.width_percent = Some(percent.clamp(0.0, 100.0));
    }
    self
  }

  /// Sets the minimum width in logical pixels.
  pub fn min_width(self, width: f32) -> Self {
    if let Some(node) = self.ui.node_mut(self.id) {
      node.style.min_width = Some(width);
    }
    self
  }

  /// Sets the maximum width in logical pixels.
  pub fn max_width(self, width: f32) -> Self {
    if let Some(node) = self.ui.node_mut(self.id) {
      node.style.max_width = Some(width);
    }
    self
  }

  /// Sets the minimum height in logical pixels.
  pub fn min_height(self, height: f32) -> Self {
    if let Some(node) = self.ui.node_mut(self.id) {
      node.style.min_height = Some(height);
    }
    self
  }

  /// Sets the maximum height in logical pixels.
  pub fn max_height(self, height: f32) -> Self {
    if let Some(node) = self.ui.node_mut(self.id) {
      node.style.max_height = Some(height);
    }
    self
  }

  /// Positions the widget absolutely relative to its parent content box,
  /// removing it from the flex layout flow.
  pub fn absolute(self, x: f32, y: f32) -> Self {
    if let Some(node) = self.ui.node_mut(self.id) {
      node.style.absolute = Some((x, y));
    }
    self
  }

  /// Sets the flex-grow factor.
  pub fn grow(self, factor: f32) -> Self {
    if let Some(node) = self.ui.node_mut(self.id) {
      node.style.grow = factor;
    }
    self
  }

  /// CSS-like `fr` shorthand for [`Response::grow`].
  pub fn fr(self, factor: f32) -> Self {
    self.grow(factor)
  }

  /// Enables a blurred backdrop behind this widget.
  pub fn backdrop_blur(self, radius: f32) -> Self {
    if let Some(node) = self.ui.node_mut(self.id) {
      node.style.backdrop_blur = radius.max(0.0);
    }
    self
  }

  /// Sets the opacity multiplier.
  pub fn opacity(self, opacity: f32) -> Self {
    if let Some(node) = self.ui.node_mut(self.id) {
      node.style.opacity = opacity.clamp(0.0, 1.0);
    }
    self
  }

  /// Sets how an image widget scales its texture inside its box.
  pub fn image_fit(self, fit: crate::widget::ImageFit) -> Self {
    if let Some(node) = self.ui.node_mut(self.id) {
      if let WidgetKind::Image { fit: node_fit, .. } = &mut node.kind {
        *node_fit = fit;
      }
    }
    self
  }

  /// Sets a linear gradient background on this widget/container.
  pub fn gradient(self, start: Color, end: Color, vertical: bool) -> Self {
    if let Some(node) = self.ui.node_mut(self.id) {
      node.style.gradient = Some((start, end, vertical));
    }
    self
  }

  /// Sets the stacking order among siblings (higher paints on top).
  pub fn z_index(self, z_index: i32) -> Self {
    if let Some(node) = self.ui.node_mut(self.id) {
      node.style.z_index = z_index;
    }
    self
  }

  /// Sets the height as a percentage of the parent's inner height when the
  /// parent has a definite height.
  pub fn height_percent(self, percent: f32) -> Self {
    if let Some(node) = self.ui.node_mut(self.id) {
      node.style.height_percent = Some(percent.clamp(0.0, 100.0));
    }
    self
  }

  /// Sets the font family used for text rendered by this widget.
  pub fn font(self, name: impl Into<String>) -> Self {
    if let Some(node) = self.ui.node_mut(self.id) {
      node.font = Some(name.into());
    }
    self
  }
}

/// The retained native UI tree of a window.
///
/// Build the interface with [`Ui::apply`] (called through
/// `Window::ui`/`AppHandle::window` on the Tauri side). Layout, input handling
/// and rendering are driven by the OpenGL runtime on the main thread.
pub struct Ui {
  pub(crate) root: Vec<Node>,
  pub(crate) fonts: SharedFonts,
  pub(crate) theme: Theme,
  theme_explicit: bool,
  title: Option<String>,
  font_stack: Vec<String>,
  build_stack: Vec<BuildScope>,
  generation: u64,
  pending_actions: Vec<Box<dyn FnOnce() + Send>>,
  pub(crate) states: HashMap<WidgetId, NodeState>,
  radio_groups: HashMap<String, String>,
  explicit_keys: HashMap<String, WidgetId>,
  pub(crate) focused: Option<WidgetId>,
  pub(crate) active: Option<WidgetId>,
  text_selecting: Option<WidgetId>,
  dragging_slider: Option<WidgetId>,
  last_click: Option<(Instant, WidgetId)>,
  modifiers: Modifiers,
  pressed_on: Option<WidgetId>,
  pub(crate) hovered: Option<WidgetId>,
  pub(crate) pointer: Option<(f32, f32)>,
  pointer_phys: Option<(f32, f32)>,
  dirty_regions: Vec<Rect>,
  needs_full_redraw: bool,
  pub(crate) viewport: (u32, u32),
  pub(crate) scale: f64,
  pub(crate) dirty_layout: bool,
  last_prepare: Option<Instant>,
  focus_time: Option<Instant>,
  hover_start: Option<(WidgetId, Instant)>,
  now: Option<Instant>,
  pub(crate) ime_preedit: Option<String>,
  pub(crate) modal: Option<ModalState>,
  next_modal: Option<ModalState>,
  pub(crate) dropdown_overlay: Option<DropdownOverlay>,
  pub(crate) menu_overlay: Option<MenuOverlay>,
  pub(crate) tooltip_overlay: Option<TooltipOverlay>,
  pub(crate) toasts: Vec<ToastOverlay>,
  pub(crate) menu_bar_active: Option<(WidgetId, usize)>,
  pub(crate) animations_running: bool,
}

impl std::fmt::Debug for Ui {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("Ui")
      .field("title", &self.title)
      .field("nodes", &self.root.len())
      .field("focused", &self.focused)
      .field("hovered", &self.hovered)
      .field("viewport", &self.viewport)
      .field("scale", &self.scale)
      .finish()
  }
}

impl Default for Ui {
  fn default() -> Self {
    Self::new()
  }
}

impl Ui {
  /// Creates an empty UI tree with the default dark theme and the platform
  /// default font.
  pub fn new() -> Self {
    let fonts: SharedFonts = std::sync::Arc::new(std::sync::Mutex::new(FontStore::new()));
    Self {
      root: Vec::new(),
      fonts,
      theme: Theme::dark(),
      theme_explicit: false,
      title: None,
      font_stack: Vec::new(),
      build_stack: Vec::new(),
      generation: 0,
      pending_actions: Vec::new(),
      states: HashMap::new(),
      radio_groups: HashMap::new(),
      explicit_keys: HashMap::new(),
      focused: None,
      active: None,
      text_selecting: None,
      dragging_slider: None,
      last_click: None,
      modifiers: Modifiers::default(),
      pressed_on: None,
      hovered: None,
      pointer: None,
      pointer_phys: None,
      dirty_regions: Vec::new(),
      needs_full_redraw: true,
      viewport: (0, 0),
      scale: 1.0,
      dirty_layout: true,
      last_prepare: None,
      focus_time: None,
      hover_start: None,
      now: None,
      ime_preedit: None,
      modal: None,
      next_modal: None,
      dropdown_overlay: None,
      menu_overlay: None,
      tooltip_overlay: None,
      toasts: Vec::new(),
      menu_bar_active: None,
      animations_running: false,
    }
  }

  /// Access to the shared font store (used by the renderer).
  pub fn fonts(&self) -> &SharedFonts {
    &self.fonts
  }

  /// Registers a custom font from TTF/OTF bytes under `name`.
  ///
  /// Widgets can reference it through [`Ui::set_default_font`] or styled text
  /// constructors.
  pub fn load_font(&mut self, name: &str, data: impl Into<Vec<u8>>) -> bool {
    let result = self
      .fonts
      .lock()
      .unwrap()
      .register(name.to_string(), data.into());
    match result {
      Ok(()) => true,
      Err(err) => {
        log::warn!("tauri-ui: failed to load font `{name}`: {err}");
        false
      }
    }
  }

  /// Sets the default font family by name.
  pub fn set_default_font(&mut self, name: &str) {
    self.fonts.lock().unwrap().set_default(name);
    self.dirty_layout = true;
  }

  /// Runs `f` with `font` as the font family for all widgets created inside,
  /// e.g. `ui.with_font("Inter", |ui| { ui.text("Hello"); })`.
  pub fn with_font<R>(&mut self, font: &str, f: impl FnOnce(&mut Ui) -> R) -> R {
    self.font_stack.push(font.to_string());
    let result = f(self);
    self.font_stack.pop();
    result
  }

  fn current_font(&self) -> Option<String> {
    self.font_stack.last().cloned()
  }

  /// Returns the names of all registered fonts.
  pub fn font_names(&self) -> Vec<String> {
    self.fonts.lock().unwrap().names()
  }

  /// Sets the UI theme explicitly (disables automatic system theme changes).
  pub fn set_theme(&mut self, theme: Theme) {
    self.theme = theme;
    self.theme_explicit = true;
    self.dirty_layout = true;
  }

  /// Sets the theme from the system dark-mode preference unless the
  /// application explicitly set a theme.
  pub fn set_dark_mode(&mut self, dark: bool) {
    if !self.theme_explicit {
      self.theme = Theme::from_dark(dark);
      self.dirty_layout = true;
    }
  }

  /// Returns the current theme.
  pub fn theme(&self) -> &Theme {
    &self.theme
  }

  /// Returns the current window title requested through [`Ui::window_title`].
  pub fn title(&self) -> Option<&str> {
    self.title.as_deref()
  }

  /// Requests a native window title. The runtime applies it on the next frame.
  pub fn window_title(&mut self, title: impl Into<String>) {
    self.title = Some(title.into());
  }

  /// Takes the pending window title request.
  pub fn take_window_title(&mut self) -> Option<String> {
    self.title.take()
  }

  /// Rebuilds the widget tree by running `f`.
  ///
  /// Interaction state (text input contents, checked state, scroll offsets,
  /// focus and animations) persists across rebuilds for widgets that keep the
  /// same id.
  pub fn apply(&mut self, f: impl FnOnce(&mut Ui)) {
    self.generation += 1;
    self.explicit_keys.clear();
    self.next_modal = None;
    self.modal = None;
    self.build_stack.clear();
    self.build_stack.push(BuildScope {
      nodes: Vec::new(),
      counter: 0,
      id: ROOT_SCOPE_ID,
    });
    f(self);
    let scope = self.build_stack.pop().expect("build scope");
    self.root = scope.nodes;
    self.modal = self.next_modal.take();
    let generation = self.generation;
    self.states.retain(|_, s| s.seen == generation);
    self.validate_focus_and_overlays();
    self.dirty_layout = true;
    self.layout_if_needed();
    self.update_hovered();
  }

  /// Current viewport in physical pixels.
  pub fn viewport(&self) -> (u32, u32) {
    self.viewport
  }

  /// Updates the viewport size and DPI scale factor.
  pub fn set_viewport(&mut self, width: u32, height: u32, scale: f64) {
    let width = width.max(1);
    let height = height.max(1);
    let scale = if scale.is_finite() && scale > 0.1 {
      scale
    } else {
      1.0
    };
    if self.viewport != (width, height) || (self.scale - scale).abs() > f64::EPSILON {
      self.viewport = (width, height);
      self.scale = scale;
      self.dirty_layout = true;
    }
  }

  /// Takes all callbacks queued by the last input events. The runtime invokes
  /// them on the main thread after releasing its borrow of the UI tree.
  pub fn take_actions(&mut self) -> Vec<Box<dyn FnOnce() + Send>> {
    std::mem::take(&mut self.pending_actions)
  }

  // ---------------------------------------------------------------------
  // Node helpers
  // ---------------------------------------------------------------------

  fn push_node(&mut self, mut node: Node) {
    if node.font.is_none() {
      node.font = self.current_font();
    }
    self
      .build_stack
      .last_mut()
      .expect("UI builders must be called inside `Ui::apply`")
      .nodes
      .push(node);
  }

  fn next_id(&mut self) -> u64 {
    let scope = self.build_stack.last_mut().expect("build scope");
    let id = make_auto_id(scope.id, scope.counter);
    scope.counter += 1;
    id
  }

  fn named_id(&mut self, key: &str) -> u64 {
    let scope = self.build_stack.last_mut().expect("build scope");
    let id = make_id(scope.id, key);
    scope.counter += 1;
    id
  }

  fn scope_children(&mut self, id: u64, f: impl FnOnce(&mut Ui)) -> Vec<Node> {
    self.build_stack.push(BuildScope {
      nodes: Vec::new(),
      counter: 0,
      id,
    });
    f(self);
    self.build_stack.pop().expect("build scope").nodes
  }

  pub(crate) fn node_mut(&mut self, id: WidgetId) -> Option<&mut Node> {
    fn find(nodes: &mut [Node], id: WidgetId) -> Option<&mut Node> {
      for node in nodes {
        if node.id == id {
          return Some(node);
        }
        if let Some(found) = find(&mut node.children, id) {
          return Some(found);
        }
      }
      None
    }
    for scope in self.build_stack.iter_mut().rev() {
      if let Some(found) = find(&mut scope.nodes, id) {
        return Some(found);
      }
    }
    if let Some(found) = find(&mut self.root, id) {
      return Some(found);
    }
    if let Some(modal) = self.modal.as_mut() {
      if let Some(found) = find(std::slice::from_mut(&mut modal.panel), id) {
        return Some(found);
      }
    }
    None
  }

  pub(crate) fn node(&self, id: WidgetId) -> Option<&Node> {
    fn find(nodes: &[Node], id: WidgetId) -> Option<&Node> {
      for node in nodes {
        if node.id == id {
          return Some(node);
        }
        if let Some(found) = find(&node.children, id) {
          return Some(found);
        }
      }
      None
    }
    for scope in self.build_stack.iter().rev() {
      if let Some(found) = find(&scope.nodes, id) {
        return Some(found);
      }
    }
    if let Some(found) = find(&self.root, id) {
      return Some(found);
    }
    if let Some(modal) = self.modal.as_ref() {
      if let Some(found) = find(std::slice::from_ref(&modal.panel), id) {
        return Some(found);
      }
    }
    None
  }

  pub(crate) fn state(&self, id: WidgetId) -> Option<&NodeState> {
    self.states.get(&id)
  }

  fn state_mut(&mut self, id: WidgetId) -> &mut NodeState {
    self.states.entry(id).or_default()
  }

  fn prepare_state(&mut self, id: WidgetId) -> &mut NodeState {
    let generation = self.generation;
    let state = self.states.entry(id).or_default();
    state.seen = generation;
    state
  }

  fn register_explicit_key(&mut self, key: &str, id: WidgetId) {
    self.explicit_keys.insert(key.to_string(), id);
  }

  /// Returns the absolute rectangle of a stateful widget created with an
  /// explicit `id`, if present in the current tree.
  pub fn widget_rect(&self, id: &str) -> Option<Rect> {
    let wid = *self.explicit_keys.get(id)?;
    self.node(wid).map(|n| n.layout.rect)
  }

  /// Returns the absolute rectangle of the first label or button showing the
  /// given text.
  pub fn rect_of_label(&self, text: &str) -> Option<Rect> {
    fn matches(node: &Node, text: &str) -> bool {
      match &node.kind {
        WidgetKind::Label { text: t, .. } => t == text,
        WidgetKind::Button { label, .. } => label == text,
        _ => false,
      }
    }
    fn find(nodes: &[Node], text: &str) -> Option<Rect> {
      for node in nodes {
        if matches(node, text) {
          return Some(node.layout.rect);
        }
        if let Some(rect) = find(&node.children, text) {
          return Some(rect);
        }
      }
      None
    }
    find(&self.root, text)
  }

  /// Returns the option rectangles of an open dropdown, in logical pixels.
  pub fn dropdown_option_rects(&self, dropdown_id: &str) -> Vec<Rect> {
    let Some(wid) = self.explicit_keys.get(dropdown_id) else {
      return Vec::new();
    };
    self
      .dropdown_overlay
      .as_ref()
      .filter(|o| o.node_id == *wid)
      .map(|o| o.option_rects.clone())
      .unwrap_or_default()
  }

  /// Returns the item rectangles of the open context menu, in logical pixels.
  pub fn context_menu_item_rects(&self) -> Vec<Rect> {
    self
      .menu_overlay
      .as_ref()
      .map(|m| m.item_rects.clone())
      .unwrap_or_default()
  }

  /// Returns rectangles of the currently open submenu items, if any.
  pub fn context_submenu_item_rects(&self) -> Vec<Rect> {
    self
      .menu_overlay
      .as_ref()
      .map(|m| m.submenu_item_rects.clone())
      .unwrap_or_default()
  }

  /// Returns the title rectangles of an in-window menu bar.
  pub fn menu_bar_title_rects(&self, id: &str) -> Vec<Rect> {
    let Some(wid) = self.explicit_keys.get(id).copied() else {
      return Vec::new();
    };
    let Some(node) = self.node(wid) else {
      return Vec::new();
    };
    let rect = node.layout.rect;
    node
      .layout
      .item_rects
      .iter()
      .map(|local| {
        Rect::new(
          rect.x + local.x,
          rect.y + local.y,
          local.width,
          local.height,
        )
      })
      .collect()
  }

  /// Returns the absolute rectangle of a widget by its id.
  pub fn widget_rect_by_id(&self, id: WidgetId) -> Option<Rect> {
    self.node(id).map(|n| n.layout.rect)
  }

  /// Returns the text of the currently visible tooltip, if any.
  pub fn tooltip_text(&self) -> Option<&str> {
    self.tooltip_overlay.as_ref().map(|t| t.text.as_str())
  }

  /// Returns the logical rectangles of the tabs of a tabs widget.
  pub fn tab_rects(&self, tabs_id: &str) -> Vec<Rect> {
    let Some(wid) = self.explicit_keys.get(tabs_id) else {
      return Vec::new();
    };
    let Some(node) = self.node(*wid) else {
      return Vec::new();
    };
    let WidgetKind::Tabs { tabs, .. } = &node.kind else {
      return Vec::new();
    };
    let font_px = 15.0 * self.scale as f32;
    let mut fonts = self.fonts.lock().unwrap();
    compute_tab_rects(
      &node.layout.rect,
      tabs,
      node.font.as_deref(),
      &mut fonts,
      font_px,
      self.scale as f32,
    )
  }

  // ---------------------------------------------------------------------
  // Containers
  // ---------------------------------------------------------------------

  fn container_node(
    &mut self,
    id: u64,
    key: Option<String>,
    kind: WidgetKind,
    style: ContainerStyle,
    children: Vec<Node>,
  ) {
    let mut node = Node::new(id, kind, style.into_node_style());
    node.children = children;
    node.key = key;
    self.push_node(node);
  }

  /// Adds a vertical flex container.
  pub fn column(&mut self, f: impl FnOnce(&mut Ui)) -> Response<'_> {
    self.column_with(ContainerStyle::default(), f)
  }

  /// Adds a vertical flex container with custom style.
  pub fn column_with(
    &mut self,
    mut style: ContainerStyle,
    f: impl FnOnce(&mut Ui),
  ) -> Response<'_> {
    style.direction = FlexDirection::Column;
    let id = self.next_id();
    let children = self.scope_children(id, f);
    self.container_node(id, None, WidgetKind::Column, style, children);
    Response { ui: self, id }
  }

  /// Adds a horizontal flex container.
  pub fn row(&mut self, f: impl FnOnce(&mut Ui)) -> Response<'_> {
    self.row_with(ContainerStyle::default(), f)
  }

  /// Adds a horizontal flex container with custom style.
  pub fn row_with(&mut self, mut style: ContainerStyle, f: impl FnOnce(&mut Ui)) -> Response<'_> {
    style.direction = FlexDirection::Row;
    let id = self.next_id();
    let children = self.scope_children(id, f);
    self.container_node(id, None, WidgetKind::Column, style, children);
    Response { ui: self, id }
  }

  /// Adds a card-like panel with surface background, border, padding and shadow.
  pub fn panel(&mut self, f: impl FnOnce(&mut Ui)) -> Response<'_> {
    let theme = self.theme.clone();
    let style = ContainerStyle::default()
      .padding(16.0)
      .radius(10.0)
      .background(theme.surface)
      .border(1.0, theme.border)
      .shadow(true);
    self.panel_with(style, f)
  }

  /// Adds a panel with custom style.
  pub fn panel_with(&mut self, style: ContainerStyle, f: impl FnOnce(&mut Ui)) -> Response<'_> {
    let id = self.next_id();
    let children = self.scope_children(id, f);
    self.container_node(id, None, WidgetKind::Panel, style, children);
    Response { ui: self, id }
  }

  /// Adds a grid container with a fixed number of columns.
  pub fn grid(&mut self, columns: usize, f: impl FnOnce(&mut Ui)) -> Response<'_> {
    self.grid_with(columns, ContainerStyle::default(), f)
  }

  /// Adds a grid container with custom style.
  pub fn grid_with(
    &mut self,
    columns: usize,
    style: ContainerStyle,
    f: impl FnOnce(&mut Ui),
  ) -> Response<'_> {
    let columns = columns.max(1);
    let id = self.next_id();
    let children = self.scope_children(id, f);
    self.container_node(
      id,
      None,
      WidgetKind::Grid {
        columns,
        tracks: None,
      },
      style,
      children,
    );
    Response { ui: self, id }
  }

  /// Adds a grid container whose columns use relative width weights, e.g.
  /// `ui.grid_template(&[1.0, 2.0], ContainerStyle::new(), |ui| { ... })`.
  pub fn grid_template(
    &mut self,
    weights: &[f32],
    style: ContainerStyle,
    f: impl FnOnce(&mut Ui),
  ) -> Response<'_> {
    let tracks: Vec<TrackSize> = if weights.is_empty() {
      vec![TrackSize::fr(1.0)]
    } else {
      weights.iter().map(|w| TrackSize::fr(*w)).collect()
    };
    let columns = tracks.len();
    let id = self.next_id();
    let children = self.scope_children(id, f);
    self.container_node(
      id,
      None,
      WidgetKind::Grid {
        columns,
        tracks: Some(tracks),
      },
      style,
      children,
    );
    Response { ui: self, id }
  }

  /// Adds a grid container with explicit track sizes, e.g.
  /// `ui.grid_tracks(&[px(120.0), fr(1.0)], ContainerStyle::new(), |ui| { ... })`.
  pub fn grid_tracks(
    &mut self,
    tracks: &[TrackSize],
    style: ContainerStyle,
    f: impl FnOnce(&mut Ui),
  ) -> Response<'_> {
    let tracks: Vec<TrackSize> = if tracks.is_empty() {
      vec![TrackSize::fr(1.0)]
    } else {
      tracks.to_vec()
    };
    let columns = tracks.len();
    let id = self.next_id();
    let children = self.scope_children(id, f);
    self.container_node(
      id,
      None,
      WidgetKind::Grid {
        columns,
        tracks: Some(tracks),
      },
      style,
      children,
    );
    Response { ui: self, id }
  }

  /// Adds a vertically scrollable container.
  pub fn scroll(
    &mut self,
    id: &str,
    max_height: Option<f32>,
    f: impl FnOnce(&mut Ui),
  ) -> Response<'_> {
    self.scroll_with(id, ContainerStyle::default(), max_height, f)
  }

  /// Adds a scrollable container with custom style.
  pub fn scroll_with(
    &mut self,
    id: &str,
    style: ContainerStyle,
    max_height: Option<f32>,
    f: impl FnOnce(&mut Ui),
  ) -> Response<'_> {
    let wid = self.named_id(id);
    self.register_explicit_key(id, wid);
    self.prepare_state(wid);
    let children = self.scope_children(wid, f);
    let mut node = Node::new(
      wid,
      WidgetKind::Scroll { max_height },
      style.into_node_style(),
    );
    node.children = children;
    node.key = Some(id.to_string());
    self.push_node(node);
    Response { ui: self, id: wid }
  }

  /// Adds empty space of the given logical size.
  pub fn spacer(&mut self, width: f32, height: f32) {
    let id = self.next_id();
    let mut node = Node::new(id, WidgetKind::Spacer { width, height }, Default::default());
    node.style.width = Some(width);
    node.style.height = Some(height);
    self.push_node(node);
  }

  /// Adds a horizontal divider.
  pub fn separator(&mut self) -> Response<'_> {
    let id = self.next_id();
    let node = Node::new(id, WidgetKind::Separator, Default::default());
    self.push_node(node);
    Response { ui: self, id }
  }

  // ---------------------------------------------------------------------
  // Widgets
  // ---------------------------------------------------------------------

  /// Adds a body text label.
  pub fn text(&mut self, text: impl Into<String>) -> Response<'_> {
    self.label_styled(text, 15.0, FontWeight::Regular, None, TextAlign::Left, true)
  }

  /// Adds a body text label (alias of [`Ui::text`]).
  pub fn label(&mut self, text: impl Into<String>) -> Response<'_> {
    self.text(text)
  }

  /// Adds a section heading.
  pub fn heading(&mut self, text: impl Into<String>) -> Response<'_> {
    self.label_styled(text, 24.0, FontWeight::Bold, None, TextAlign::Left, true)
  }

  /// Adds a small muted caption.
  pub fn caption(&mut self, text: impl Into<String>) -> Response<'_> {
    let muted = self.theme.text_muted;
    self.label_styled(
      text,
      13.0,
      FontWeight::Regular,
      Some(muted),
      TextAlign::Left,
      true,
    )
  }

  /// Adds a label with explicit typography.
  pub fn label_styled(
    &mut self,
    text: impl Into<String>,
    size: f32,
    weight: FontWeight,
    color: Option<Color>,
    align: TextAlign,
    wrap: bool,
  ) -> Response<'_> {
    let id = self.next_id();
    let mut style = crate::widget::NodeStyle::default();
    if align == TextAlign::Center {
      style.align_self = Some(AlignItems::Center);
    }
    let node = Node::new(
      id,
      WidgetKind::Label {
        text: text.into(),
        size,
        weight,
        color,
        align,
        wrap,
      },
      style,
    );
    self.push_node(node);
    Response { ui: self, id }
  }

  /// Adds a primary button.
  pub fn button(
    &mut self,
    label: impl Into<String>,
    on_click: impl FnMut() + Send + 'static,
  ) -> Response<'_> {
    self.button_with(label, ButtonKind::Primary, true, on_click)
  }

  /// Adds a secondary (outlined) button.
  pub fn button_secondary(
    &mut self,
    label: impl Into<String>,
    on_click: impl FnMut() + Send + 'static,
  ) -> Response<'_> {
    self.button_with(label, ButtonKind::Secondary, true, on_click)
  }

  /// Adds a ghost (borderless) button.
  pub fn button_ghost(
    &mut self,
    label: impl Into<String>,
    on_click: impl FnMut() + Send + 'static,
  ) -> Response<'_> {
    self.button_with(label, ButtonKind::Ghost, true, on_click)
  }

  /// Adds a destructive button.
  pub fn button_danger(
    &mut self,
    label: impl Into<String>,
    on_click: impl FnMut() + Send + 'static,
  ) -> Response<'_> {
    self.button_with(label, ButtonKind::Danger, true, on_click)
  }

  /// Adds a button with explicit variant and enabled state.
  pub fn button_with(
    &mut self,
    label: impl Into<String>,
    kind: ButtonKind,
    enabled: bool,
    on_click: impl FnMut() + Send + 'static,
  ) -> Response<'_> {
    let id = self.next_id();
    let action: Action = Arc::new(Mutex::new(Box::new(on_click)));
    let node = Node::new(
      id,
      WidgetKind::Button {
        label: label.into(),
        kind,
        enabled,
        on_click: Some(action),
      },
      crate::widget::NodeStyle {
        radius: 8.0,
        padding: Padding::xy(16.0, 8.0),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        ..Default::default()
      },
    );
    self.push_node(node);
    Response { ui: self, id }
  }

  /// Adds a single-line text input with selection, clipboard and undo support.
  pub fn text_input(
    &mut self,
    id: &str,
    value: &str,
    placeholder: &str,
    on_change: impl FnMut(String) + Send + 'static,
  ) -> Response<'_> {
    self.text_input_impl(id, value, placeholder, false, on_change)
  }

  /// Adds a masked single-line password input.
  pub fn password_input(
    &mut self,
    id: &str,
    value: &str,
    placeholder: &str,
    on_change: impl FnMut(String) + Send + 'static,
  ) -> Response<'_> {
    self.text_input_impl(id, value, placeholder, true, on_change)
  }

  fn text_input_impl(
    &mut self,
    id: &str,
    value: &str,
    placeholder: &str,
    masked: bool,
    on_change: impl FnMut(String) + Send + 'static,
  ) -> Response<'_> {
    let wid = self.named_id(id);
    self.register_explicit_key(id, wid);
    let bound = BoundValue::Text(value.to_string());
    {
      let state = self.prepare_state(wid);
      if state.bound.as_ref() != Some(&bound) {
        state.bound = Some(bound);
        state.text = value.to_string();
        state.cursor = state.text.len();
        state.selection_anchor = None;
      }
    }
    let on_change: StringAction = Arc::new(Mutex::new(Box::new(on_change)));
    let mut style = crate::widget::NodeStyle::default();
    style.radius = 8.0;
    style.padding = Padding::xy(12.0, 0.0);
    style.align_items = AlignItems::Center;
    let node = Node::new(
      wid,
      WidgetKind::TextInput {
        bound: value.to_string(),
        placeholder: placeholder.to_string(),
        on_change: Some(on_change),
        on_submit: None,
        masked,
      },
      style,
    );
    self.push_node(node);
    Response { ui: self, id: wid }
  }

  /// Adds a multi-line text area. Pressing Enter inserts a new line.
  pub fn text_area(
    &mut self,
    id: &str,
    value: &str,
    placeholder: &str,
    rows: usize,
    on_change: impl FnMut(String) + Send + 'static,
  ) -> Response<'_> {
    let wid = self.named_id(id);
    self.register_explicit_key(id, wid);
    let bound = BoundValue::Text(value.to_string());
    {
      let state = self.prepare_state(wid);
      if state.bound.as_ref() != Some(&bound) {
        state.bound = Some(bound);
        state.text = value.to_string();
        state.cursor = state.text.len();
        state.selection_anchor = None;
      }
    }
    let on_change: StringAction = Arc::new(Mutex::new(Box::new(on_change)));
    let mut style = crate::widget::NodeStyle::default();
    style.radius = 8.0;
    style.padding = Padding::xy(12.0, 10.0);
    style.align_items = AlignItems::Start;
    let node = Node::new(
      wid,
      WidgetKind::TextArea {
        bound: value.to_string(),
        placeholder: placeholder.to_string(),
        rows: rows.max(2),
        on_change: Some(on_change),
      },
      style,
    );
    self.push_node(node);
    Response { ui: self, id: wid }
  }

  /// Adds a checkbox.
  pub fn checkbox(
    &mut self,
    id: &str,
    label: &str,
    checked: bool,
    on_change: impl FnMut(bool) + Send + 'static,
  ) -> Response<'_> {
    let wid = self.named_id(id);
    self.register_explicit_key(id, wid);
    let bound = BoundValue::Bool(checked);
    {
      let state = self.prepare_state(wid);
      if state.bound.as_ref() != Some(&bound) {
        state.bound = Some(bound);
        state.checked = checked;
      }
    }
    let on_change: BoolAction = Arc::new(Mutex::new(Box::new(on_change)));
    let mut style = crate::widget::NodeStyle::default();
    style.align_items = AlignItems::Center;
    let node = Node::new(
      wid,
      WidgetKind::Checkbox {
        label: label.to_string(),
        bound: checked,
        on_change: Some(on_change),
      },
      style,
    );
    self.push_node(node);
    Response { ui: self, id: wid }
  }

  /// Adds a standalone radio button. Clicking it marks it as selected.
  pub fn radio(
    &mut self,
    id: &str,
    label: &str,
    selected: bool,
    on_select: impl FnMut(bool) + Send + 'static,
  ) -> Response<'_> {
    self.radio_group(id, id, label, selected, on_select)
  }

  /// Adds a radio button that belongs to the given group. Selecting one radio
  /// automatically deselects the other radios of the same group.
  pub fn radio_group(
    &mut self,
    group: &str,
    id: &str,
    label: &str,
    selected: bool,
    on_select: impl FnMut(bool) + Send + 'static,
  ) -> Response<'_> {
    let wid = self.named_id(id);
    self.register_explicit_key(id, wid);
    let node_key = format!("{group}::{id}");
    let bound = BoundValue::Bool(selected);
    let mut newly_selected = selected;
    {
      let state_sel = self.states.get(&wid).and_then(|s| match &s.bound {
        Some(BoundValue::Bool(b)) => Some(*b),
        _ => None,
      });
      let current = self.radio_groups.get(group).map(|s| s.as_str()) == Some(node_key.as_str());
      if state_sel != Some(selected) {
        if selected {
          self
            .radio_groups
            .insert(group.to_string(), node_key.clone());
          newly_selected = true;
        } else if current {
          self.radio_groups.remove(group);
          newly_selected = false;
        }
      } else {
        newly_selected = current;
      }
      let state = self.prepare_state(wid);
      state.bound = Some(bound);
      state.selected = newly_selected;
      state.checked = newly_selected;
    }
    let on_change: BoolAction = Arc::new(Mutex::new(Box::new(on_select)));
    let mut style = crate::widget::NodeStyle::default();
    style.align_items = AlignItems::Center;
    let mut node = Node::new(
      wid,
      WidgetKind::Radio {
        group: group.to_string(),
        label: label.to_string(),
        bound_selected: selected,
        on_change: Some(on_change),
      },
      style,
    );
    node.key = Some(node_key);
    self.push_node(node);
    Response { ui: self, id: wid }
  }

  /// Adds a dropdown selector.
  pub fn dropdown(
    &mut self,
    id: &str,
    options: &[&str],
    selected: usize,
    on_change: impl FnMut(usize) + Send + 'static,
  ) -> Response<'_> {
    let wid = self.named_id(id);
    self.register_explicit_key(id, wid);
    let selected = selected.min(options.len().saturating_sub(1));
    let bound = BoundValue::Index(selected);
    {
      let state = self.prepare_state(wid);
      if state.bound.as_ref() != Some(&bound) {
        state.bound = Some(bound);
        state.index = selected;
      }
    }
    let on_change: IndexAction = Arc::new(Mutex::new(Box::new(on_change)));
    let mut style = crate::widget::NodeStyle::default();
    style.radius = 8.0;
    style.padding = Padding::xy(12.0, 0.0);
    style.align_items = AlignItems::Center;
    let node = Node::new(
      wid,
      WidgetKind::Dropdown {
        options: options.iter().map(|s| s.to_string()).collect(),
        bound_selected: selected,
        on_change: Some(on_change),
      },
      style,
    );
    self.push_node(node);
    Response { ui: self, id: wid }
  }

  /// Adds an image widget with a fixed logical size.
  pub fn image(&mut self, id: &str, source: ImageSource, width: f32, height: f32) -> Response<'_> {
    let wid = self.named_id(id);
    self.register_explicit_key(id, wid);
    let node = Node::new(
      wid,
      WidgetKind::Image {
        source,
        width,
        height,
        fit: crate::widget::ImageFit::Stretch,
      },
      crate::widget::NodeStyle {
        width: Some(width),
        height: Some(height),
        radius: 4.0,
        ..Default::default()
      },
    );
    self.push_node(node);
    Response { ui: self, id: wid }
  }

  /// Adds a built-in icon.
  pub fn icon(&mut self, icon: Icon, size: f32) -> Response<'_> {
    let id = self.next_id();
    let node = Node::new(
      id,
      WidgetKind::Icon {
        icon,
        size,
        color: None,
      },
      crate::widget::NodeStyle {
        width: Some(size),
        height: Some(size),
        ..Default::default()
      },
    );
    self.push_node(node);
    Response { ui: self, id }
  }

  // ---------------------------------------------------------------------
  // State helpers used during builds
  // ---------------------------------------------------------------------

  /// Adds a toggle switch control.
  pub fn switch(
    &mut self,
    id: &str,
    label: &str,
    checked: bool,
    on_change: impl FnMut(bool) + Send + 'static,
  ) -> Response<'_> {
    let wid = self.named_id(id);
    self.register_explicit_key(id, wid);
    let bound = BoundValue::Bool(checked);
    {
      let state = self.prepare_state(wid);
      if state.bound.as_ref() != Some(&bound) {
        state.bound = Some(bound);
        state.checked = checked;
        state.toggle_t = if checked { 1.0 } else { 0.0 };
      }
    }
    let on_change: BoolAction = Arc::new(Mutex::new(Box::new(on_change)));
    let mut style = crate::widget::NodeStyle::default();
    style.align_items = AlignItems::Center;
    let node = Node::new(
      wid,
      WidgetKind::Switch {
        label: label.to_string(),
        bound: checked,
        on_change: Some(on_change),
      },
      style,
    );
    self.push_node(node);
    Response { ui: self, id: wid }
  }

  /// Adds a horizontal slider.
  #[allow(clippy::too_many_arguments)]
  pub fn slider(
    &mut self,
    id: &str,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    on_change: impl FnMut(f32) + Send + 'static,
  ) -> Response<'_> {
    let wid = self.named_id(id);
    self.register_explicit_key(id, wid);
    let max = if max <= min { min + 1.0 } else { max };
    let clamped = value.clamp(min, max);
    let bound = BoundValue::Float(clamped);
    {
      let state = self.prepare_state(wid);
      let changed = match &state.bound {
        Some(BoundValue::Float(prev)) => (*prev - clamped).abs() > 1e-6,
        _ => true,
      };
      if changed {
        state.bound = Some(bound);
        state.slider_value = clamped;
      }
    }
    let on_change: FloatAction = Arc::new(Mutex::new(Box::new(on_change)));
    let mut style = crate::widget::NodeStyle::default();
    style.radius = 4.0;
    let node = Node::new(
      wid,
      WidgetKind::Slider {
        bound: clamped,
        min,
        max,
        step: step.max(0.0),
        on_change: Some(on_change),
      },
      style,
    );
    self.push_node(node);
    Response { ui: self, id: wid }
  }

  /// Adds a progress bar where `value` is clamped to `0.0..=1.0`.
  pub fn progress(&mut self, value: f32) -> Response<'_> {
    let id = self.next_id();
    let node = Node::new(
      id,
      WidgetKind::Progress {
        value: value.clamp(0.0, 1.0),
      },
      crate::widget::NodeStyle::default(),
    );
    self.push_node(node);
    Response { ui: self, id }
  }

  /// Adds a horizontal tab bar. Clicking a tab selects it.
  pub fn tabs(
    &mut self,
    id: &str,
    tabs: &[&str],
    selected: usize,
    on_change: impl FnMut(usize) + Send + 'static,
  ) -> Response<'_> {
    let wid = self.named_id(id);
    self.register_explicit_key(id, wid);
    let selected = selected.min(tabs.len().saturating_sub(1));
    let bound = BoundValue::Index(selected);
    {
      let state = self.prepare_state(wid);
      if state.bound.as_ref() != Some(&bound) {
        state.bound = Some(bound);
        state.index = selected;
      }
    }
    let on_change: IndexAction = Arc::new(Mutex::new(Box::new(on_change)));
    let style = crate::widget::NodeStyle {
      align_items: AlignItems::Center,
      gap: 4.0,
      radius: 8.0,
      ..Default::default()
    };
    let node = Node::new(
      wid,
      WidgetKind::Tabs {
        tabs: tabs.iter().map(|t| t.to_string()).collect(),
        bound_selected: selected,
        on_change: Some(on_change),
      },
      style,
    );
    self.push_node(node);
    Response { ui: self, id: wid }
  }

  /// Adds a collapsible section with a clickable header and child content.
  pub fn collapsible(
    &mut self,
    id: &str,
    title: &str,
    open: bool,
    on_toggle: impl FnMut(bool) + Send + 'static,
    f: impl FnOnce(&mut Ui),
  ) -> Response<'_> {
    let wid = self.named_id(id);
    self.register_explicit_key(id, wid);
    let bound = BoundValue::Bool(open);
    {
      let state = self.prepare_state(wid);
      if state.bound.as_ref() != Some(&bound) {
        state.bound = Some(bound);
        state.open = open;
      }
    }
    let on_toggle: BoolAction = Arc::new(Mutex::new(Box::new(on_toggle)));
    let children = self.scope_children(wid, f);
    let style = crate::widget::NodeStyle {
      padding: Padding::new(12.0, 0.0, 12.0, 12.0),
      gap: 8.0,
      radius: 10.0,
      ..Default::default()
    };
    let mut node = Node::new(
      wid,
      WidgetKind::Collapsible {
        title: title.to_string(),
        bound_open: open,
        on_toggle: Some(on_toggle),
      },
      style,
    );
    node.children = children;
    node.interactive = true;
    self.push_node(node);
    Response { ui: self, id: wid }
  }

  /// Adds an animated loading spinner.
  pub fn spinner(&mut self, size: f32) -> Response<'_> {
    let id = self.next_id();
    let style = crate::widget::NodeStyle {
      width: Some(size),
      height: Some(size),
      ..Default::default()
    };
    let node = Node::new(id, WidgetKind::Spinner { size }, style);
    self.push_node(node);
    Response { ui: self, id }
  }

  /// Adds a data table widget. Each entry of `rows` is one row of cell strings.
  pub fn table(
    &mut self,
    id: &str,
    columns: &[TableColumn],
    rows: Vec<Vec<String>>,
    selected: Option<usize>,
    on_select: impl FnMut(usize) + Send + 'static,
  ) -> Response<'_> {
    let wid = self.named_id(id);
    self.register_explicit_key(id, wid);
    let bound = BoundValue::Index(selected.unwrap_or(usize::MAX));
    {
      let state = self.prepare_state(wid);
      if state.bound.as_ref() != Some(&bound) {
        state.bound = Some(bound);
        state.index = selected.unwrap_or(usize::MAX);
      }
    }
    let on_select: IndexAction = Arc::new(Mutex::new(Box::new(on_select)));
    let style = crate::widget::NodeStyle {
      radius: 8.0,
      border_width: 1.0,
      background: Some(self.theme.surface),
      border_color: Some(self.theme.border),
      ..Default::default()
    };
    let node = Node::new(
      wid,
      WidgetKind::Table {
        columns: columns.to_vec(),
        rows,
        selected,
        on_select: Some(on_select),
      },
      style,
    );
    self.push_node(node);
    Response { ui: self, id: wid }
  }

  /// Adds a hierarchical tree view. Clicking the disclosure arrow expands or
  /// collapses a node; clicking a row reports its id.
  pub fn tree_view(
    &mut self,
    id: &str,
    nodes: Vec<TreeNode>,
    selected: Option<&str>,
    on_select: impl FnMut(String) + Send + 'static,
  ) -> Response<'_> {
    let wid = self.named_id(id);
    self.register_explicit_key(id, wid);
    let on_select: StringAction = Arc::new(Mutex::new(Box::new(on_select)));
    let style = crate::widget::NodeStyle {
      radius: 8.0,
      padding: Padding::xy(6.0, 4.0),
      background: Some(self.theme.surface),
      border_width: 1.0,
      border_color: Some(self.theme.border),
      ..Default::default()
    };
    let node = Node::new(
      wid,
      WidgetKind::TreeView {
        nodes,
        selected: selected.map(str::to_string),
        on_select: Some(on_select),
      },
      style,
    );
    self.push_node(node);
    Response { ui: self, id: wid }
  }

  /// Adds a virtualized list that only paints visible rows. The label closure
  /// is called per visible row at paint time, so large collections stay cheap.
  pub fn virtual_list(
    &mut self,
    id: &str,
    count: usize,
    item_height: f32,
    height: f32,
    on_select: impl FnMut(usize) + Send + 'static,
    label: impl Fn(usize) -> String + Send + Sync + 'static,
  ) -> Response<'_> {
    let wid = self.named_id(id);
    self.register_explicit_key(id, wid);
    let on_select: IndexAction = Arc::new(Mutex::new(Box::new(on_select)));
    let label: VirtualLabel = Arc::new(label);
    let style = crate::widget::NodeStyle {
      width: Some(260.0),
      height: Some(height.max(1.0)),
      radius: 8.0,
      border_width: 1.0,
      background: Some(self.theme.surface),
      border_color: Some(self.theme.border),
      ..Default::default()
    };
    let node = Node::new(
      wid,
      WidgetKind::VirtualList {
        count,
        item_height: item_height.max(1.0),
        label,
        on_select: Some(on_select),
      },
      style,
    );
    self.push_node(node);
    Response { ui: self, id: wid }
  }

  /// Adds an in-window menu bar. Clicking a title opens its items in a
  /// popup menu anchored below the title.
  pub fn menu_bar(&mut self, id: &str, menus: Vec<MenuBarMenu>) -> Response<'_> {
    let wid = self.named_id(id);
    self.register_explicit_key(id, wid);
    let style = crate::widget::NodeStyle {
      background: Some(self.theme.surface),
      border_width: 1.0,
      border_color: Some(self.theme.border),
      padding: Padding::xy(4.0, 0.0),
      ..Default::default()
    };
    let node = Node::new(wid, WidgetKind::MenuBar { menus }, style);
    self.push_node(node);
    Response { ui: self, id: wid }
  }

  /// Adds rich text built from styled spans.
  pub fn rich_text(&mut self, spans: Vec<TextSpan>) -> Response<'_> {
    let id = self.next_id();
    let style = crate::widget::NodeStyle::default();
    let node = Node::new(id, WidgetKind::RichText { spans, wrap: true }, style);
    self.push_node(node);
    Response { ui: self, id }
  }

  /// Adds rich text with control over wrapping.
  pub fn rich_text_with(&mut self, spans: Vec<TextSpan>, wrap: bool) -> Response<'_> {
    let id = self.next_id();
    let style = crate::widget::NodeStyle::default();
    let node = Node::new(id, WidgetKind::RichText { spans, wrap }, style);
    self.push_node(node);
    Response { ui: self, id }
  }

  /// Adds a custom-painted widget. The callback receives a [`crate::render::Painter`]
  /// with drawing primitives and access to the raw OpenGL context.
  pub fn custom(
    &mut self,
    id: &str,
    width: f32,
    height: f32,
    paint: impl Fn(&mut crate::render::Painter) + Send + Sync + 'static,
  ) -> Response<'_> {
    self.custom_with(id, ContainerStyle::new().width(width).height(height), paint)
  }

  /// Adds a custom-painted widget with a custom container style.
  pub fn custom_with(
    &mut self,
    id: &str,
    style: ContainerStyle,
    paint: impl Fn(&mut crate::render::Painter) + Send + Sync + 'static,
  ) -> Response<'_> {
    let wid = self.named_id(id);
    self.register_explicit_key(id, wid);
    let paint: CustomPaint = Arc::new(paint);
    let node = Node::new(
      wid,
      WidgetKind::Custom { paint },
      crate::widget::NodeStyle::from_container(&style),
    );
    self.push_node(node);
    Response { ui: self, id: wid }
  }

  /// Shows a transient toast notification (bottom-right stack).
  pub fn toast(&mut self, text: impl Into<String>, duration_ms: u32) {
    self.toasts.push(ToastOverlay {
      text: text.into(),
      shown_at: None,
      duration_ms: duration_ms.max(200),
      rect: Rect::default(),
    });
  }

  /// Returns the rectangles of the currently active toasts.
  pub fn toast_rects(&self) -> Vec<Rect> {
    self
      .toasts
      .iter()
      .filter(|t| t.shown_at.is_some())
      .map(|t| t.rect)
      .collect()
  }

  /// Adds a modal dialog overlay. Clicking the backdrop, the Close button or
  /// pressing Escape queues `on_close`; the caller is expected to update its
  /// `open` flag and rebuild the UI.
  pub fn modal(
    &mut self,
    id: &str,
    title: &str,
    open: bool,
    on_close: impl FnMut() + Send + 'static,
    f: impl FnOnce(&mut Ui),
  ) {
    if !open {
      return;
    }
    let modal_key = format!("modal::{id}");
    let wid = self.named_id(&modal_key);
    self.register_explicit_key(&modal_key, wid);
    let on_close: Action = Arc::new(Mutex::new(Box::new(on_close)));
    let close_cb = on_close.clone();
    let children = self.scope_children(wid, |ui| {
      ui.row_with(
        ContainerStyle::new()
          .justify(JustifyContent::SpaceBetween)
          .align(AlignItems::Center)
          .gap(10.0),
        |ui| {
          ui.heading(title);
          let cb = close_cb.clone();
          ui.button_ghost("Close", move || {
            (cb.lock().unwrap())();
          });
        },
      );
      f(ui);
    });
    let node_style = crate::widget::NodeStyle {
      padding: Padding::all(20.0),
      gap: 14.0,
      radius: 12.0,
      background: Some(self.theme.surface),
      border_color: Some(self.theme.border),
      border_width: 1.0,
      shadow: true,
      ..Default::default()
    };
    let mut panel = Node::new(wid, WidgetKind::Panel, node_style);
    panel.children = children;
    self.next_modal = Some(ModalState {
      node_id: wid,
      panel,
      on_close,
      rect: Rect::default(),
    });
  }

  fn validate_focus_and_overlays(&mut self) {
    if let Some(focused) = self.focused {
      if self.node(focused).is_none() {
        self.focused = None;
      }
    }
    if let Some(active) = self.active {
      if self.node(active).is_none() {
        self.active = None;
        self.pressed_on = None;
      }
    }
    if let Some(menu) = &self.menu_overlay {
      if self.node(menu.node_id).is_none() {
        self.menu_overlay = None;
        self.menu_bar_active = None;
      }
    }
    if let Some((id, _)) = self.menu_bar_active {
      if self.node(id).is_none() {
        self.menu_bar_active = None;
      }
    }
    if let Some(overlay) = &self.dropdown_overlay {
      let valid = self.node(overlay.node_id).is_some()
        && self
          .states
          .get(&overlay.node_id)
          .is_some_and(|s| s.dropdown_open);
      if !valid {
        self.dropdown_overlay = None;
      }
    } else {
      // Make sure overlay exists if a dropdown state was left open by a rebuild.
      let open = self
        .states
        .iter()
        .find(|(id, s)| s.dropdown_open && self.node(**id).is_some())
        .map(|(id, _)| *id);
      if let Some(node_id) = open {
        self.dropdown_overlay = Some(DropdownOverlay {
          node_id,
          rect: Rect::default(),
          option_rects: Vec::new(),
        });
      }
    }
    if let Some(menu) = &self.menu_overlay {
      if self.node(menu.node_id).is_none() {
        self.menu_overlay = None;
      }
    }
    if let Some(tip) = &self.tooltip_overlay {
      if self.node(tip.node_id).is_none() {
        self.tooltip_overlay = None;
      }
    }
  }
}

impl ContainerStyle {
  pub(crate) fn into_node_style(self) -> crate::widget::NodeStyle {
    crate::widget::NodeStyle::from_container(&self)
  }
}

// ---------------------------------------------------------------------
// Input handling
// ---------------------------------------------------------------------

impl Ui {
  fn to_logical(&self, x: f32, y: f32) -> (f32, f32) {
    let scale = self.scale as f32;
    (x / scale, y / scale)
  }

  /// Marks a logical-pixel region as damaged for the next partial redraw.
  ///
  /// The runtime can forward the accumulated regions to
  /// [`Renderer::render_dirty`](crate::Renderer::render_dirty) (after scaling
  /// them to physical pixels) to redraw only the damaged area. Until
  /// [`Ui::take_dirty_state`] is called for the first time, or after
  /// [`Ui::invalidate_all`], the whole window must be redrawn.
  pub fn invalidate_rect(&mut self, rect: Rect) {
    if rect.is_empty() || self.needs_full_redraw {
      return;
    }
    self.dirty_regions.push(rect);
  }

  /// Requests a full redraw on the next frame.
  pub fn invalidate_all(&mut self) {
    self.needs_full_redraw = true;
    self.dirty_regions.clear();
  }

  /// Takes the dirty state for the next frame.
  ///
  /// Returns `None` when the whole window has to be redrawn, or
  /// `Some(regions)` (possibly empty) with the logical-pixel regions that
  /// changed since the last call.
  pub fn take_dirty_state(&mut self) -> Option<Vec<Rect>> {
    if self.needs_full_redraw {
      self.needs_full_redraw = false;
      self.dirty_regions.clear();
      None
    } else {
      Some(std::mem::take(&mut self.dirty_regions))
    }
  }

  /// Whether any full or partial invalidation is pending.
  pub fn has_dirty_regions(&self) -> bool {
    self.needs_full_redraw || !self.dirty_regions.is_empty()
  }

  /// Processes an input event. Callbacks are queued and returned by
  /// [`Ui::take_actions`].
  pub fn handle_input(&mut self, input: UiInput, now: Instant) {
    self.now = Some(now);
    self.layout_if_needed();
    match input {
      UiInput::PointerMoved { x, y } => {
        self.pointer_phys = Some((x, y));
        self.pointer = Some(self.to_logical(x, y));
        self.update_pointer_state(now);
      }
      UiInput::PointerButton {
        x,
        y,
        button,
        pressed,
        modifiers,
      } => {
        self.modifiers = modifiers;
        self.ime_preedit = None;
        self.pointer_phys = Some((x, y));
        self.pointer = Some(self.to_logical(x, y));
        self.update_pointer_state(now);
        if button == PointerButton::Right {
          if pressed {
            self.open_context_menu_at_pointer(now);
          }
          return;
        }
        if button != PointerButton::Left {
          return;
        }
        if pressed {
          self.handle_pointer_press(now);
        } else {
          self.handle_pointer_release(now);
        }
      }
      UiInput::PointerLeft => {
        self.pointer = None;
        self.pointer_phys = None;
        self.hovered = None;
        self.hover_start = None;
        self.tooltip_overlay = None;
        self.active = None;
        self.pressed_on = None;
        self.text_selecting = None;
        self.dragging_slider = None;
        for state in self.states.values_mut() {
          state.scroll_drag = None;
        }
      }
      UiInput::MouseWheel { y } => self.handle_wheel(y),
      UiInput::Key {
        key,
        pressed,
        modifiers,
      } => {
        if pressed {
          self.handle_key(key, modifiers, now);
        }
      }
      UiInput::Text { text } => self.handle_text(&text),
      UiInput::Preedit { text } => {
        let is_text = self.focused.and_then(|id| self.node(id)).is_some_and(|n| {
          matches!(
            n.kind,
            WidgetKind::TextInput { .. } | WidgetKind::TextArea { .. }
          )
        });
        if is_text {
          self.ime_preedit = if text.is_empty() { None } else { Some(text) };
        }
      }
      UiInput::FocusChanged { focused } => {
        if !focused {
          self.ime_preedit = None;
          self.active = None;
          self.pressed_on = None;
          self.text_selecting = None;
          self.dragging_slider = None;
          self.hovered = None;
          self.tooltip_overlay = None;
          for state in self.states.values_mut() {
            state.scroll_drag = None;
          }
        }
      }
    }
  }

  fn handle_wheel(&mut self, delta_y: f32) {
    let Some((px, py)) = self.pointer else {
      return;
    };
    let Some(scroll_id) = self.scroll_ancestor_at(px, py) else {
      return;
    };
    let Some(node) = self.node(scroll_id) else {
      return;
    };
    let max_scroll = (node.layout.content_height - node.layout.rect.height).max(0.0);
    if max_scroll <= 0.0 {
      return;
    }
    let state = self.state_mut(scroll_id);
    state.scroll_target = (state.scroll_target - delta_y).clamp(0.0, max_scroll);
  }

  fn scroll_ancestor_at(&self, x: f32, y: f32) -> Option<WidgetId> {
    fn walk(nodes: &[Node], x: f32, y: f32, found: &mut Option<WidgetId>, scale: f32) -> bool {
      for node in nodes {
        if !node.layout.rect.contains(x, y) {
          continue;
        }
        if matches!(
          node.kind,
          WidgetKind::Scroll { .. } | WidgetKind::VirtualList { .. }
        ) {
          *found = Some(node.id);
        }
        if walk(&node.children, x, y, found, scale) {
          return true;
        }
      }
      false
    }
    let mut found = None;
    walk(&self.root, x, y, &mut found, self.scale as f32);
    found
  }

  fn update_hovered(&mut self) {
    let Some((px, py)) = self.pointer else {
      self.hovered = None;
      return;
    };
    let hovered = self.hit_test_interactive(px, py);
    if hovered != self.hovered {
      self.hovered = hovered;
    }
  }

  fn update_pointer_state(&mut self, now: Instant) {
    // Text selection dragging.
    if let Some(id) = self.text_selecting {
      if let Some((px, py)) = self.pointer {
        self.set_cursor_from_pointer(id, px, py, true, false);
      }
      self.update_hovered();
      return;
    }
    // Slider dragging.
    if let Some(id) = self.dragging_slider {
      if let Some((px, _)) = self.pointer {
        self.set_slider_from_pointer(id, px);
      }
      self.update_hovered();
      return;
    }
    // Scrollbar dragging takes priority.
    let dragging = self
      .states
      .iter()
      .find_map(|(id, s)| s.scroll_drag.map(|d| (*id, d)));
    if let Some((id, _)) = dragging {
      if let Some((_px, py)) = self.pointer {
        self.drag_scrollbar(id, py);
      }
      self.update_hovered();
      return;
    }
    self.update_hovered();
    // Tooltip / hover tracking.
    let hover_node = self
      .pointer
      .and_then(|(px, py)| self.hit_test_any(px, py))
      .filter(|id| {
        self
          .node(*id)
          .is_some_and(|n| n.tooltip.is_some() || n.context_menu.is_some() || n.interactive)
      });
    match (hover_node, self.hover_start) {
      (Some(id), Some((prev, _))) if id == prev => {}
      (Some(id), _) => {
        self.hover_start = Some((id, now));
        self.tooltip_overlay = None;
      }
      (None, _) => {
        self.hover_start = None;
        self.tooltip_overlay = None;
      }
    }
    // Update dropdown/menu hovered options.
    let pointer = self.pointer;
    if let (Some(overlay), Some((px, py))) = (&mut self.dropdown_overlay, pointer) {
      let hovered = overlay
        .option_rects
        .iter()
        .position(|rect| rect.contains(px, py));
      if let Some(state) = self.states.get_mut(&overlay.node_id) {
        state.hovered_option = hovered;
      }
    }
    if let (Some(menu), Some((px, py))) = (&mut self.menu_overlay, pointer) {
      menu.hovered = menu.item_rects.iter().enumerate().position(|(i, rect)| {
        let item = &menu.items[i];
        item.enabled && !item.separator && rect.contains(px, py)
      });
      menu.submenu_hovered = menu
        .submenu_item_rects
        .iter()
        .enumerate()
        .position(|(i, rect)| {
          menu
            .submenu_items
            .get(i)
            .is_some_and(|item| item.enabled && !item.separator && rect.contains(px, py))
        });
    }
  }

  fn drag_scrollbar(&mut self, id: WidgetId, pointer_y: f32) {
    let Some(node) = self.node(id) else {
      return;
    };
    let Some(state) = self.states.get(&id) else {
      return;
    };
    let Some((start_y, start_scroll)) = state.scroll_drag else {
      return;
    };
    let max_scroll = (node.layout.content_height - node.layout.rect.height).max(0.0);
    if max_scroll <= 0.0 {
      return;
    }
    let track_h = (node.layout.rect.height - 8.0).max(1.0);
    let thumb_h =
      (track_h * (node.layout.rect.height / node.layout.content_height)).clamp(24.0, track_h);
    let travel = (track_h - thumb_h).max(1.0);
    let new_scroll =
      (start_scroll + (pointer_y - start_y) * max_scroll / travel).clamp(0.0, max_scroll);
    let state = self.state_mut(id);
    state.scroll = new_scroll;
    state.scroll_target = new_scroll;
    self.dirty_layout = true;
  }

  fn close_dropdown(&mut self, id: WidgetId) {
    if let Some(state) = self.states.get_mut(&id) {
      state.dropdown_open = false;
      state.hovered_option = None;
    }
    if self.dropdown_overlay.as_ref().map(|o| o.node_id) == Some(id) {
      self.dropdown_overlay = None;
    }
  }

  fn open_dropdown(&mut self, id: WidgetId) {
    // Close any other dropdown.
    let others: Vec<WidgetId> = self
      .states
      .iter()
      .filter(|(other, s)| **other != id && s.dropdown_open)
      .map(|(other, _)| *other)
      .collect();
    for other in others {
      self.close_dropdown(other);
    }
    if let Some(state) = self.states.get_mut(&id) {
      state.dropdown_open = true;
      state.open_t = 0.0;
      state.hovered_option = None;
    }
    let Some(node) = self.node(id) else {
      return;
    };
    let option_count = match &node.kind {
      WidgetKind::Dropdown { options, .. } => options.len(),
      _ => 0,
    };
    let (x, y, w) = (
      node.layout.rect.x,
      node.layout.rect.bottom() + 4.0,
      node.layout.rect.width,
    );
    let _ = (option_count, x, y, w);
    self.dropdown_overlay = Some(DropdownOverlay {
      node_id: id,
      rect: Rect::default(),
      option_rects: Vec::new(),
    });
    self.layout_if_needed();
    self.compute_overlays();
  }

  fn close_menu_overlay(&mut self) {
    self.menu_overlay = None;
    self.menu_bar_active = None;
  }

  fn open_menu_bar_item(&mut self, id: WidgetId, idx: usize) {
    let (items, anchor) = {
      let Some(node) = self.node(id) else {
        return;
      };
      let WidgetKind::MenuBar { menus } = &node.kind else {
        return;
      };
      let Some(menu) = menus.get(idx) else {
        return;
      };
      if menu.items.is_empty() {
        return;
      }
      let rect = node.layout.rect;
      let local = node
        .layout
        .item_rects
        .get(idx)
        .copied()
        .unwrap_or(Rect::new(0.0, 0.0, 80.0, MENUBAR_H));
      let anchor = (rect.x + local.x, rect.y + local.y + local.height + 2.0);
      (menu.items.clone(), anchor)
    };
    self.menu_bar_active = Some((id, idx));
    self.menu_overlay = Some(MenuOverlay {
      node_id: id,
      rect: Rect::default(),
      item_rects: Vec::new(),
      items,
      hovered: None,
      anchor: Some(anchor),
      submenu_open: None,
      submenu_rect: None,
      submenu_item_rects: Vec::new(),
      submenu_items: Vec::new(),
      submenu_hovered: None,
    });
    self.compute_overlays();
  }

  fn open_context_menu_at_pointer(&mut self, _now: Instant) {
    let Some((px, py)) = self.pointer else {
      return;
    };
    // Close an open dropdown first.
    if let Some(overlay) = self.dropdown_overlay.take() {
      if let Some(state) = self.states.get_mut(&overlay.node_id) {
        state.dropdown_open = false;
      }
    }
    self.tooltip_overlay = None;
    let hit = self.hit_test_any(px, py);
    let Some(node_id) = hit else {
      self.menu_overlay = None;
      return;
    };
    let Some(node) = self.node(node_id) else {
      return;
    };
    let Some(items) = node.context_menu.clone() else {
      self.menu_overlay = None;
      return;
    };
    if items.is_empty() {
      self.menu_overlay = None;
      return;
    }
    self.menu_bar_active = None;
    let anchor = Some(self.pointer.unwrap_or((8.0, 8.0)));
    self.menu_overlay = Some(MenuOverlay {
      node_id,
      rect: Rect::default(),
      item_rects: Vec::new(),
      items,
      hovered: None,
      anchor,
      submenu_open: None,
      submenu_rect: None,
      submenu_item_rects: Vec::new(),
      submenu_items: Vec::new(),
      submenu_hovered: None,
    });
    self.compute_overlays();
  }

  fn handle_pointer_press(&mut self, now: Instant) {
    let Some((px, py)) = self.pointer else {
      return;
    };

    // Context menu / menu-bar popup overlay gets priority.
    if self.menu_overlay.is_some() {
      let mut invoke_action: Option<Action> = None;
      let mut keep_open = false;
      let anchored = self.menu_bar_active.is_some();
      {
        let menu = self.menu_overlay.as_ref().unwrap();
        if let Some(idx) = menu
          .submenu_item_rects
          .iter()
          .enumerate()
          .position(|(i, rect)| {
            let item = &menu.submenu_items[i];
            item.enabled && !item.separator && rect.contains(px, py)
          })
        {
          invoke_action = Some(menu.submenu_items[idx].action.clone());
        } else if let Some(idx) = menu.item_rects.iter().enumerate().position(|(i, rect)| {
          let item = &menu.items[i];
          item.enabled && !item.separator && rect.contains(px, py)
        }) {
          if !menu.items[idx].submenu.is_empty() {
            keep_open = true;
          } else {
            invoke_action = Some(menu.items[idx].action.clone());
          }
        } else if menu.submenu_rect.is_some_and(|r| r.contains(px, py)) {
          keep_open = true;
        }
      }
      if let Some(action) = invoke_action {
        self
          .pending_actions
          .push(Box::new(move || (action.lock().unwrap())()));
        self.close_menu_overlay();
        return;
      }
      if keep_open {
        if let Some(menu) = self.menu_overlay.as_mut() {
          if let Some(idx) = menu
            .item_rects
            .iter()
            .position(|rect| rect.contains(px, py))
          {
            if !menu.items[idx].submenu.is_empty() {
              menu.submenu_open = Some(idx);
              menu.submenu_items = menu.items[idx].submenu.clone();
              menu.submenu_hovered = None;
            }
          }
        }
        self.compute_overlays();
        return;
      }
      self.close_menu_overlay();
      if !anchored {
        return;
      }
      // An anchored menu-bar popup continues with normal click handling so
      // other menu titles can be selected directly.
    }

    // Dropdown overlay.
    if let Some(overlay) = self.dropdown_overlay.take() {
      let node_id = overlay.node_id;
      let clicked_option = overlay
        .option_rects
        .iter()
        .position(|rect| rect.contains(px, py));
      let clicked_trigger = self
        .node(node_id)
        .is_some_and(|n| n.layout.rect.contains(px, py));
      if let Some(idx) = clicked_option {
        let change = {
          let state = self.state_mut(node_id);
          state.index = idx;
          state.dropdown_open = false;
          state.hovered_option = None;
          let on_change = self.node(node_id).and_then(|n| match &n.kind {
            WidgetKind::Dropdown { on_change, .. } => on_change.clone(),
            _ => None,
          });
          on_change
        };
        self
          .states
          .get_mut(&node_id)
          .map(|s| s.dropdown_open = false);
        if let Some(cb) = change {
          self
            .pending_actions
            .push(Box::new(move || (cb.lock().unwrap())(idx)));
        }
        return;
      }
      if let Some(state) = self.states.get_mut(&node_id) {
        state.dropdown_open = false;
        state.hovered_option = None;
      }
      if clicked_trigger {
        // Clicking the trigger while open closes it; re-open handled below is
        // not desired, so consume the click.
        return;
      }
      // Click elsewhere closes the dropdown and continues as a normal click.
    }

    // Modal overlays block interaction with the background.
    if let Some(modal) = &self.modal {
      if !modal.rect.contains(px, py) {
        let cb = modal.on_close.clone();
        self
          .pending_actions
          .push(Box::new(move || (cb.lock().unwrap())()));
        return;
      }
    }

    let hit = self.hit_test_interactive(px, py);
    let Some(id) = hit else {
      self.focused = None;
      self.active = None;
      self.pressed_on = None;
      self.hover_start = None;
      self.tooltip_overlay = None;
      return;
    };
    let kind_tag = self.node(id).map(|n| match &n.kind {
      WidgetKind::TextInput { .. } | WidgetKind::TextArea { .. } => 1,
      WidgetKind::Scroll { .. } | WidgetKind::VirtualList { .. } => 2,
      WidgetKind::Button { .. } => 3,
      WidgetKind::Checkbox { .. } => 4,
      WidgetKind::Radio { .. } => 5,
      WidgetKind::Dropdown { .. } => 6,
      WidgetKind::Slider { .. } => 7,
      WidgetKind::Switch { .. } => 8,
      WidgetKind::Collapsible { .. } => 9,
      WidgetKind::Tabs { .. } => 10,
      WidgetKind::MenuBar { .. } => 11,
      WidgetKind::Table { .. } => 12,
      WidgetKind::TreeView { .. } => 13,
      _ => 0,
    });
    match kind_tag {
      Some(1) => {
        self.focused = Some(id);
        self.focus_time = Some(now);
        self.active = Some(id);
        self.pressed_on = Some(id);
        let double_click = self.last_click.is_some_and(|(t, prev)| {
          prev == id && now.saturating_duration_since(t) < Duration::from_millis(400)
        });
        self.last_click = Some((now, id));
        self.set_cursor_from_pointer(
          id,
          px,
          py,
          self.modifiers.shift || double_click,
          double_click,
        );
        self.text_selecting = Some(id);
      }
      Some(2) => {
        self.focused = None;
        // Check whether the press is on the scrollbar thumb.
        if let Some((thumb_top, thumb_h, track_top)) = self.scrollbar_geometry(id) {
          let rect = self.node(id).unwrap().layout.rect;
          let x = rect.right() - 14.0;
          if px >= x
            && py >= track_top
            && py <= track_top + (rect.height - 8.0)
            && py >= thumb_top
            && py <= thumb_top + thumb_h
          {
            let scroll = self.states.get(&id).map(|s| s.scroll).unwrap_or(0.0);
            let state = self.state_mut(id);
            state.scroll_drag = Some((py, scroll));
          }
        }
        if let Some((rect, pad, item_h, count)) = self.node(id).and_then(|n| match &n.kind {
          WidgetKind::VirtualList {
            count, item_height, ..
          } => Some((n.layout.rect, n.style.padding, *item_height, *count)),
          _ => None,
        }) {
          let scroll = self.states.get(&id).map(|s| s.scroll).unwrap_or(0.0);
          let content_h = count as f32 * item_h;
          let over_scrollbar = content_h > rect.height + 0.5 && px >= rect.right() - 14.0;
          let top = rect.y + pad.top;
          if !over_scrollbar && py >= top && py < rect.bottom() - pad.bottom {
            let row = (((py - top + scroll) / item_h.max(1.0)).floor()).max(0.0) as usize;
            if row < count {
              self.state_mut(id).index = row;
              let cb = self.node(id).and_then(|n| match &n.kind {
                WidgetKind::VirtualList { on_select, .. } => on_select.clone(),
                _ => None,
              });
              if let Some(cb) = cb {
                self
                  .pending_actions
                  .push(Box::new(move || (cb.lock().unwrap())(row)));
              }
            }
          }
        }
      }
      Some(3) | Some(4) | Some(5) => {
        self.focused = Some(id);
        self.focus_time = Some(now);
        self.active = Some(id);
        self.pressed_on = Some(id);
      }
      Some(6) => {
        self.focused = Some(id);
        self.focus_time = Some(now);
        self.active = Some(id);
        self.pressed_on = Some(id);
        self.open_dropdown(id);
      }
      Some(7) => {
        self.focused = Some(id);
        self.focus_time = Some(now);
        self.active = Some(id);
        self.pressed_on = Some(id);
        self.dragging_slider = Some(id);
        self.set_slider_from_pointer(id, px);
      }
      Some(8) | Some(9) | Some(10) => {
        self.focused = Some(id);
        self.focus_time = Some(now);
        self.active = Some(id);
        self.pressed_on = Some(id);
      }
      Some(11) => {
        let index = self.node(id).and_then(|n| {
          let rect = n.layout.rect;
          n.layout.item_rects.iter().position(|local| {
            let abs = Rect::new(
              rect.x + local.x,
              rect.y + local.y,
              local.width,
              local.height,
            );
            abs.contains(px, py)
          })
        });
        if let Some(idx) = index {
          if self.menu_bar_active == Some((id, idx)) {
            self.close_menu_overlay();
          } else {
            self.open_menu_bar_item(id, idx);
          }
        }
      }
      Some(12) => {
        let info = self.node(id).and_then(|n| match &n.kind {
          WidgetKind::Table { rows, .. } => Some((n.layout.rect, n.style.padding, rows.len())),
          _ => None,
        });
        if let Some((rect, pad, rows_len)) = info {
          let top = rect.y + pad.top + TABLE_HEADER_H;
          if py >= top {
            let row = (((py - top) / TABLE_ROW_H).floor()).max(0.0) as usize;
            if row < rows_len {
              self.state_mut(id).index = row;
              let cb = self.node(id).and_then(|n| match &n.kind {
                WidgetKind::Table { on_select, .. } => on_select.clone(),
                _ => None,
              });
              if let Some(cb) = cb {
                self
                  .pending_actions
                  .push(Box::new(move || (cb.lock().unwrap())(row)));
              }
            }
          }
        }
      }
      Some(13) => {
        let info = self.node(id).and_then(|n| match &n.kind {
          WidgetKind::TreeView { nodes, .. } => Some((
            nodes.clone(),
            n.layout.rect,
            n.style.padding,
            self
              .states
              .get(&id)
              .map(|s| s.open_paths.clone())
              .unwrap_or_default(),
          )),
          _ => None,
        });
        if let Some((nodes, rect, pad, open_paths)) = info {
          let mut rows = Vec::new();
          flatten_tree(&nodes, &open_paths, "", 0, &mut rows);
          let top = rect.y + pad.top;
          if py >= top {
            let row_idx = (((py - top) / TREE_ROW_H).floor()).max(0.0) as usize;
            if let Some(row) = rows.get(row_idx) {
              let row_left = rect.x + pad.left;
              let arrow_right = row_left + row.depth as f32 * 16.0 + 26.0;
              if row.has_children && px <= arrow_right {
                let path = row.path.clone();
                let expanded = row.expanded;
                let state = self.state_mut(id);
                state
                  .open_paths
                  .retain(|p| p != &path && p != &format!("!{path}"));
                if expanded {
                  state.open_paths.push(format!("!{path}"));
                } else {
                  state.open_paths.push(path);
                }
                self.dirty_layout = true;
              } else {
                self.state_mut(id).index = row_idx;
                let row_id = row.id.clone();
                let cb = self.node(id).and_then(|n| match &n.kind {
                  WidgetKind::TreeView { on_select, .. } => on_select.clone(),
                  _ => None,
                });
                if let Some(cb) = cb {
                  self
                    .pending_actions
                    .push(Box::new(move || (cb.lock().unwrap())(row_id)));
                }
              }
            }
          }
        }
      }
      _ => {}
    }
  }

  fn handle_pointer_release(&mut self, _now: Instant) {
    self.text_selecting = None;
    self.dragging_slider = None;
    let Some((px, py)) = self.pointer else {
      self.active = None;
      self.pressed_on = None;
      return;
    };
    // Finish scrollbar dragging.
    let dragging = self
      .states
      .iter()
      .find_map(|(id, s)| s.scroll_drag.map(|_| *id));
    if let Some(id) = dragging {
      if let Some(state) = self.states.get_mut(&id) {
        state.scroll_drag = None;
      }
    }
    let active = self.active.take();
    let pressed_on = self.pressed_on.take();
    let Some(id) = active else {
      return;
    };
    if pressed_on != Some(id) {
      return;
    }
    let over = self.hit_test_interactive(px, py) == Some(id);
    if !over {
      return;
    }
    enum ReleaseAction {
      None,
      Button(bool, Option<Action>),
      Checkbox(Option<BoolAction>),
      Radio(String, String, Option<BoolAction>),
      Switch(Option<BoolAction>),
      Collapsible(Option<BoolAction>, bool),
      Tabs(usize),
    }
    let release = match self.node(id).map(|n| (&n.kind, n.key.clone())) {
      Some((
        WidgetKind::Button {
          enabled, on_click, ..
        },
        _,
      )) => ReleaseAction::Button(*enabled, on_click.clone()),
      Some((WidgetKind::Checkbox { on_change, .. }, _)) => {
        ReleaseAction::Checkbox(on_change.clone())
      }
      Some((
        WidgetKind::Radio {
          group, on_change, ..
        },
        key,
      )) => ReleaseAction::Radio(group.clone(), key.unwrap_or_default(), on_change.clone()),
      Some((WidgetKind::Switch { on_change, .. }, _)) => ReleaseAction::Switch(on_change.clone()),
      Some((WidgetKind::Collapsible { on_toggle, .. }, _)) => {
        let header_hit = self.node(id).is_some_and(|n| py <= n.layout.rect.y + 36.0);
        ReleaseAction::Collapsible(on_toggle.clone(), header_hit)
      }
      Some((WidgetKind::Tabs { .. }, _)) => {
        ReleaseAction::Tabs(self.tab_index_at(id, px).unwrap_or(usize::MAX))
      }
      _ => ReleaseAction::None,
    };
    let action: Option<Box<dyn FnOnce() + Send>> = match release {
      ReleaseAction::None => None,
      ReleaseAction::Button(enabled, cb) => {
        if enabled {
          cb.map(|cb| Box::new(move || (cb.lock().unwrap())()) as Box<dyn FnOnce() + Send>)
        } else {
          None
        }
      }
      ReleaseAction::Checkbox(cb) => {
        let new_value = {
          let state = self.state_mut(id);
          state.checked = !state.checked;
          state.checked
        };
        cb.map(|cb| Box::new(move || (cb.lock().unwrap())(new_value)) as Box<dyn FnOnce() + Send>)
      }
      ReleaseAction::Radio(group, node_key, cb) => {
        self.radio_groups.insert(group, node_key);
        cb.map(|cb| Box::new(move || (cb.lock().unwrap())(true)) as Box<dyn FnOnce() + Send>)
      }
      ReleaseAction::Switch(cb) => {
        let new_value = {
          let state = self.state_mut(id);
          state.checked = !state.checked;
          state.checked
        };
        cb.map(|cb| Box::new(move || (cb.lock().unwrap())(new_value)) as Box<dyn FnOnce() + Send>)
      }
      ReleaseAction::Collapsible(cb, header_hit) => {
        if header_hit {
          let open = {
            let state = self.state_mut(id);
            state.open = !state.open;
            state.open
          };
          self.dirty_layout = true;
          cb.map(|cb| Box::new(move || (cb.lock().unwrap())(open)) as Box<dyn FnOnce() + Send>)
        } else {
          None
        }
      }
      ReleaseAction::Tabs(index) => {
        if index != usize::MAX {
          self.select_tab_index(id, index);
        }
        None
      }
    };
    if let Some(action) = action {
      self.pending_actions.push(action);
    }
  }

  fn set_slider_from_pointer(&mut self, id: WidgetId, px: f32) {
    let Some(node) = self.node(id) else {
      return;
    };
    let (min, max, step) = match &node.kind {
      WidgetKind::Slider { min, max, step, .. } => (*min, *max, *step),
      _ => return,
    };
    let rect = node.layout.rect;
    let track_left = rect.x + 8.0;
    let track_w = (rect.width - 16.0).max(1.0);
    let frac = ((px - track_left) / track_w).clamp(0.0, 1.0);
    let raw = min + frac * (max - min);
    self.set_slider_value(id, raw, step);
  }

  fn set_slider_value(&mut self, id: WidgetId, raw: f32, step: f32) {
    let (min, max) = match self.node(id).map(|n| &n.kind) {
      Some(WidgetKind::Slider { min, max, .. }) => (*min, *max),
      _ => return,
    };
    let mut value = raw.clamp(min, max);
    if step > 0.0 {
      value = min + ((value - min) / step).round() * step;
      value = value.clamp(min, max);
    }
    let changed = self
      .states
      .get(&id)
      .map(|s| (s.slider_value - value).abs() > 1e-5)
      .unwrap_or(true);
    if !changed {
      return;
    }
    self.state_mut(id).slider_value = value;
    let cb = self.node(id).and_then(|n| match &n.kind {
      WidgetKind::Slider { on_change, .. } => on_change.clone(),
      _ => None,
    });
    if let Some(cb) = cb {
      self
        .pending_actions
        .push(Box::new(move || (cb.lock().unwrap())(value)));
    }
  }

  fn select_tab_index(&mut self, id: WidgetId, index: usize) {
    let count = self
      .node(id)
      .and_then(|n| match &n.kind {
        WidgetKind::Tabs { tabs, .. } => Some(tabs.len()),
        _ => None,
      })
      .unwrap_or(0);
    if count == 0 {
      return;
    }
    let index = index.min(count - 1);
    let changed = self
      .states
      .get(&id)
      .map(|s| s.index != index)
      .unwrap_or(true);
    if !changed {
      return;
    }
    self.state_mut(id).index = index;
    let cb = self.node(id).and_then(|n| match &n.kind {
      WidgetKind::Tabs { on_change, .. } => on_change.clone(),
      _ => None,
    });
    if let Some(cb) = cb {
      self
        .pending_actions
        .push(Box::new(move || (cb.lock().unwrap())(index)));
    }
  }

  fn tab_index_at(&self, id: WidgetId, px: f32) -> Option<usize> {
    let node = self.node(id)?;
    let tabs = match &node.kind {
      WidgetKind::Tabs { tabs, .. } => tabs.clone(),
      _ => return None,
    };
    let font_px = 15.0 * self.scale as f32;
    let mut fonts = self.fonts.lock().unwrap();
    let rects = compute_tab_rects(
      &node.layout.rect,
      &tabs,
      node.font.as_deref(),
      &mut fonts,
      font_px,
      self.scale as f32,
    );
    let py = self.pointer.map(|(_, y)| y).unwrap_or(node.layout.rect.y);
    rects.iter().position(|r| r.contains(px, py))
  }

  fn set_cursor_from_pointer(
    &mut self,
    id: WidgetId,
    px: f32,
    py: f32,
    extend: bool,
    select_word: bool,
  ) {
    let Some(node) = self.node(id) else {
      return;
    };
    let is_textarea = matches!(node.kind, WidgetKind::TextArea { .. });
    let state = self.states.get(&id).cloned().unwrap_or_default();
    let font_px = 15.0 * self.scale as f32;
    let scale = self.scale as f32;
    let rect = node.layout.rect;
    let new_cursor;
    {
      let mut fonts = self.fonts.lock().unwrap();
      if is_textarea {
        let font = node.font.clone();
        let line_h = fonts.line_metrics(font.as_deref(), font_px).1 / scale;
        let pad_top = node.style.padding.top;
        let pad_left = node.style.padding.left;
        let lines = visual_lines(&state.text);
        let mut line_idx = (((py - rect.y - pad_top) / line_h.max(1.0)).floor()).max(0.0) as usize;
        line_idx = line_idx.min(lines.len().saturating_sub(1));
        let (line_start, line) = &lines[line_idx];
        let target = (px - rect.x - pad_left).max(0.0);
        let mut advance = 0.0f32;
        let mut best = 0usize;
        let mut best_dist = f32::MAX;
        let mut idx = 0usize;
        loop {
          let dist = (advance / scale - target).abs();
          if dist < best_dist {
            best_dist = dist;
            best = idx;
          }
          if idx >= line.len() {
            break;
          }
          let ch = line[idx..].chars().next().unwrap();
          advance += fonts.advance(font.as_deref(), ch, font_px);
          idx += ch.len_utf8();
        }
        new_cursor = (*line_start + best).min(state.text.len());
      } else {
        let text_left = rect.x + node.style.padding.left;
        let input_scroll = input_scroll_for(
          &state,
          &mut fonts,
          node.font.as_deref(),
          font_px,
          scale,
          node,
        );
        let target = px - text_left + input_scroll;
        let text = &state.text;
        let mut advance = 0.0f32;
        let mut best = 0usize;
        let mut best_dist = f32::MAX;
        let mut idx = 0usize;
        loop {
          let dist = (advance / scale - target).abs();
          if dist < best_dist {
            best_dist = dist;
            best = idx;
          }
          if idx >= text.len() {
            break;
          }
          let ch = text[idx..].chars().next().unwrap();
          advance += fonts.advance(node.font.as_deref(), ch, font_px);
          idx += ch.len_utf8();
        }
        new_cursor = best;
      }
    }
    let (final_anchor, final_cursor) = if select_word {
      let (start, end) = word_bounds(&state.text, new_cursor);
      (Some(start), end)
    } else if extend {
      (
        Some(state.selection_anchor.unwrap_or(state.cursor)),
        new_cursor,
      )
    } else {
      (Some(new_cursor), new_cursor)
    };
    let state = self.state_mut(id);
    state.cursor = final_cursor;
    state.selection_anchor = final_anchor;
    self.focus_time = Some(Instant::now());
  }

  fn handle_key(&mut self, key: Key, modifiers: Modifiers, now: Instant) {
    // Overlays first.
    if key == Key::Escape {
      if let Some(menu) = self.menu_overlay.as_mut() {
        if menu.submenu_open.is_some() {
          menu.submenu_open = None;
          menu.submenu_items.clear();
          menu.submenu_rect = None;
          menu.submenu_item_rects.clear();
          menu.submenu_hovered = None;
        } else {
          self.menu_overlay = None;
          self.menu_bar_active = None;
        }
        return;
      }
      if let Some(overlay) = self.dropdown_overlay.take() {
        if let Some(state) = self.states.get_mut(&overlay.node_id) {
          state.dropdown_open = false;
          state.hovered_option = None;
        }
        return;
      }
      if let Some(modal) = &self.modal {
        let cb = modal.on_close.clone();
        self
          .pending_actions
          .push(Box::new(move || (cb.lock().unwrap())()));
        return;
      }
      self.ime_preedit = None;
      self.focused = None;
      return;
    }

    if let Some(overlay) = &mut self.menu_overlay {
      let count = overlay.items.len();
      let selectable = |item: &ContextMenuItem| item.enabled && !item.separator;
      let mut action: Option<Action> = None;
      let mut close = false;
      if let Some(sub_idx) = overlay.submenu_open {
        let sub_count = overlay.submenu_items.len();
        match key {
          Key::Down | Key::Up => {
            if sub_count > 0 {
              let step: isize = if key == Key::Down { 1 } else { -1 };
              if let Some(mut idx) = overlay.submenu_hovered {
                for _ in 0..sub_count {
                  idx = ((idx as isize + step).rem_euclid(sub_count as isize)) as usize;
                  if selectable(&overlay.submenu_items[idx]) {
                    overlay.submenu_hovered = Some(idx);
                    break;
                  }
                }
              } else {
                overlay.submenu_hovered = overlay.submenu_items.iter().position(selectable);
              }
            }
          }
          Key::Enter | Key::Space => {
            if let Some(idx) = overlay.submenu_hovered {
              if idx < sub_count && selectable(&overlay.submenu_items[idx]) {
                action = Some(overlay.submenu_items[idx].action.clone());
              }
            }
            close = true;
          }
          Key::Left => {
            overlay.submenu_open = None;
            overlay.submenu_items.clear();
            overlay.submenu_rect = None;
            overlay.submenu_item_rects.clear();
            overlay.submenu_hovered = None;
          }
          _ => {}
        }
        let _ = sub_idx;
      } else if count > 0 {
        match key {
          Key::Down | Key::Up => {
            if let Some(mut idx) = overlay.hovered {
              let step: isize = if key == Key::Down { 1 } else { -1 };
              for _ in 0..count {
                idx = ((idx as isize + step).rem_euclid(count as isize)) as usize;
                if selectable(&overlay.items[idx]) {
                  overlay.hovered = Some(idx);
                  break;
                }
              }
            } else {
              overlay.hovered = overlay.items.iter().position(selectable);
            }
          }
          Key::Right => {
            if let Some(idx) = overlay.hovered {
              if idx < count && !overlay.items[idx].submenu.is_empty() {
                overlay.submenu_open = Some(idx);
                overlay.submenu_items = overlay.items[idx].submenu.clone();
                overlay.submenu_hovered = overlay.submenu_items.iter().position(selectable);
              }
            }
          }
          Key::Enter | Key::Space => {
            if let Some(idx) = overlay.hovered {
              if idx < count && selectable(&overlay.items[idx]) {
                if !overlay.items[idx].submenu.is_empty() {
                  overlay.submenu_open = Some(idx);
                  overlay.submenu_items = overlay.items[idx].submenu.clone();
                  overlay.submenu_hovered = overlay.submenu_items.iter().position(selectable);
                } else {
                  action = Some(overlay.items[idx].action.clone());
                  close = true;
                }
              }
            }
          }
          _ => {}
        }
      }
      if let Some(action) = action {
        self
          .pending_actions
          .push(Box::new(move || (action.lock().unwrap())()));
      }
      if close {
        self.menu_overlay = None;
        self.menu_bar_active = None;
      } else if key == Key::Right {
        self.compute_overlays();
      } else {
        // refresh submenu geometry for keyboard selection
        self.compute_overlays();
      }
      return;
    }

    // Dropdown navigation while open.
    if let Some(overlay) = &self.dropdown_overlay {
      let node_id = overlay.node_id;
      let option_count = self
        .node(node_id)
        .and_then(|n| match &n.kind {
          WidgetKind::Dropdown { options, .. } => Some(options.len()),
          _ => None,
        })
        .unwrap_or(0);
      match key {
        Key::Down | Key::Up => {
          if option_count > 0 {
            let state = self.state_mut(node_id);
            let current = state.hovered_option.unwrap_or(state.index) as isize;
            let delta = if key == Key::Down { 1 } else { -1 };
            state.hovered_option =
              Some(((current + delta).rem_euclid(option_count as isize)) as usize);
          }
          return;
        }
        Key::Enter => {
          let selected = self
            .states
            .get(&node_id)
            .and_then(|s| s.hovered_option.or(Some(s.index)))
            .unwrap_or(0);
          self.close_dropdown(node_id);
          let change = self.node(node_id).and_then(|n| match &n.kind {
            WidgetKind::Dropdown { on_change, .. } => on_change.clone(),
            _ => None,
          });
          if let Some(state) = self.states.get_mut(&node_id) {
            state.index = selected;
          }
          if let Some(cb) = change {
            self
              .pending_actions
              .push(Box::new(move || (cb.lock().unwrap())(selected)));
          }
          return;
        }
        _ => {}
      }
    }

    if let Some(id) = self.focused {
      let kind = self.node(id).map(|n| match &n.kind {
        WidgetKind::Slider { .. } => 1,
        WidgetKind::Tabs { .. } => 2,
        _ => 0,
      });
      match kind {
        Some(1) => {
          let (min, max, step) = match self.node(id).map(|n| &n.kind) {
            Some(WidgetKind::Slider { min, max, step, .. }) => (*min, *max, *step),
            _ => (0.0, 1.0, 0.0),
          };
          let cur = self.states.get(&id).map(|s| s.slider_value).unwrap_or(min);
          let delta = if step > 0.0 { step } else { (max - min) / 10.0 };
          let new_value = match key {
            Key::Left => Some(cur - delta),
            Key::Right => Some(cur + delta),
            Key::Home => Some(min),
            Key::End => Some(max),
            _ => None,
          };
          if let Some(value) = new_value {
            self.set_slider_value(id, value, step);
            self.focus_time = Some(now);
            return;
          }
        }
        Some(2) => {
          let count = self
            .node(id)
            .and_then(|n| match &n.kind {
              WidgetKind::Tabs { tabs, .. } => Some(tabs.len()),
              _ => None,
            })
            .unwrap_or(0);
          let cur = self.states.get(&id).map(|s| s.index).unwrap_or(0);
          let new_index = match key {
            Key::Left if cur > 0 => Some(cur - 1),
            Key::Right if cur + 1 < count => Some(cur + 1),
            Key::Home => Some(0),
            Key::End if count > 0 => Some(count - 1),
            _ => None,
          };
          if let Some(index) = new_index {
            self.select_tab_index(id, index);
            self.focus_time = Some(now);
            return;
          }
        }
        _ => {}
      }
    }

    if key == Key::Tab {
      self.focus_next(modifiers.shift, now);
      return;
    }

    // Text input editing.
    let focused_text = self.focused.and_then(|id| self.node(id)).is_some_and(|n| {
      matches!(
        n.kind,
        WidgetKind::TextInput { .. } | WidgetKind::TextArea { .. }
      )
    });
    if focused_text {
      let id = self.focused.unwrap();
      self.handle_text_input_key(id, key, modifiers, now);
      return;
    }

    // Activate the focused control with Enter/Space.
    if matches!(key, Key::Enter | Key::Space) {
      if let Some(id) = self.focused {
        let tag = self.node(id).map(|n| match &n.kind {
          WidgetKind::Button { .. } => 3,
          WidgetKind::Checkbox { .. } => 4,
          WidgetKind::Radio { .. } => 5,
          WidgetKind::Dropdown { .. } => 6,
          WidgetKind::TextInput { .. } => 1,
          WidgetKind::Switch { .. } => 8,
          WidgetKind::Collapsible { .. } => 9,
          _ => 0,
        });
        match tag {
          Some(3) => {
            let action = self.node(id).and_then(|n| match &n.kind {
              WidgetKind::Button {
                enabled: true,
                on_click,
                ..
              } => on_click.clone(),
              _ => None,
            });
            if let Some(cb) = action {
              self
                .pending_actions
                .push(Box::new(move || (cb.lock().unwrap())()));
            }
          }
          Some(4) => {
            let new_value = {
              let state = self.state_mut(id);
              state.checked = !state.checked;
              state.checked
            };
            let change = self.node(id).and_then(|n| match &n.kind {
              WidgetKind::Checkbox { on_change, .. } => on_change.clone(),
              _ => None,
            });
            if let Some(cb) = change {
              self
                .pending_actions
                .push(Box::new(move || (cb.lock().unwrap())(new_value)));
            }
          }
          Some(5) => {
            let info = self.node(id).and_then(|n| match &n.kind {
              WidgetKind::Radio {
                group, on_change, ..
              } => Some((
                group.clone(),
                n.key.clone().unwrap_or_default(),
                on_change.clone(),
              )),
              _ => None,
            });
            if let Some((group, key, cb)) = info {
              self.radio_groups.insert(group, key);
              if let Some(cb) = cb {
                self
                  .pending_actions
                  .push(Box::new(move || (cb.lock().unwrap())(true)));
              }
            }
          }
          Some(6) => self.open_dropdown(id),
          Some(8) => {
            let new_value = {
              let state = self.state_mut(id);
              state.checked = !state.checked;
              state.checked
            };
            let change = self.node(id).and_then(|n| match &n.kind {
              WidgetKind::Switch { on_change, .. } => on_change.clone(),
              _ => None,
            });
            if let Some(cb) = change {
              self
                .pending_actions
                .push(Box::new(move || (cb.lock().unwrap())(new_value)));
            }
          }
          Some(9) => {
            let open = {
              let state = self.state_mut(id);
              state.open = !state.open;
              state.open
            };
            let change = self.node(id).and_then(|n| match &n.kind {
              WidgetKind::Collapsible { on_toggle, .. } => on_toggle.clone(),
              _ => None,
            });
            if let Some(cb) = change {
              self
                .pending_actions
                .push(Box::new(move || (cb.lock().unwrap())(open)));
            }
          }
          _ => {}
        }
      }
    }
  }

  fn handle_text_input_key(&mut self, id: WidgetId, key: Key, modifiers: Modifiers, now: Instant) {
    let is_textarea = matches!(
      self.node(id).map(|n| &n.kind),
      Some(WidgetKind::TextArea { .. })
    );
    let ctrl = modifiers.ctrl || modifiers.super_key;
    match key {
      Key::Backspace => {
        let state = self.states.get(&id).cloned().unwrap_or_default();
        if let Some((s, e)) = Self::selection_range(&state) {
          self.edit_text(id, Some((s, e)), "", Some(s), now);
        } else if state.cursor > 0 {
          let prev = prev_char_boundary(&state.text, state.cursor);
          self.edit_text(id, Some((prev, state.cursor)), "", Some(prev), now);
        }
      }
      Key::Delete => {
        let state = self.states.get(&id).cloned().unwrap_or_default();
        if let Some((s, e)) = Self::selection_range(&state) {
          self.edit_text(id, Some((s, e)), "", Some(s), now);
        } else if state.cursor < state.text.len() {
          let next = next_char_boundary(&state.text, state.cursor);
          self.edit_text(id, Some((state.cursor, next)), "", None, now);
        }
      }
      Key::Left | Key::Right | Key::Up | Key::Down | Key::Home | Key::End => {
        self.move_text_cursor(id, key, modifiers.shift, ctrl, is_textarea);
        self.focus_time = Some(now);
      }
      Key::Enter => {
        if is_textarea {
          self.edit_text(id, None, "\n", None, now);
        } else {
          let submit = self.node(id).and_then(|n| match &n.kind {
            WidgetKind::TextInput { on_submit, .. } => on_submit.clone(),
            _ => None,
          });
          if let Some(cb) = submit {
            self
              .pending_actions
              .push(Box::new(move || (cb.lock().unwrap())()));
          }
        }
      }
      Key::Space => {
        self.edit_text(id, None, " ", None, now);
      }
      Key::SelectAll => {
        let len = self.states.get(&id).map(|s| s.text.len()).unwrap_or(0);
        let state = self.state_mut(id);
        state.selection_anchor = Some(0);
        state.cursor = len;
        self.focus_time = Some(now);
      }
      Key::Copy => {
        if let Some(state) = self.states.get(&id) {
          if let Some((s, e)) = Self::selection_range(state) {
            set_clipboard(&state.text[s..e]);
          }
        }
      }
      Key::Cut => {
        let state = self.states.get(&id).cloned().unwrap_or_default();
        if let Some((s, e)) = Self::selection_range(&state) {
          set_clipboard(&state.text[s..e]);
          self.edit_text(id, Some((s, e)), "", Some(s), now);
        }
      }
      Key::Paste => {
        if let Some(clip) = get_clipboard() {
          let insert = if is_textarea {
            clip
          } else {
            clip.replace("\r", "").replace("\n", " ")
          };
          self.edit_text(id, None, &insert, None, now);
        }
      }
      Key::Undo => self.undo_text(id, now),
      Key::Redo => self.redo_text(id, now),
      _ => {}
    }
  }

  pub(crate) fn selection_range(state: &NodeState) -> Option<(usize, usize)> {
    let anchor = state.selection_anchor?;
    let cursor = state.cursor.min(state.text.len());
    let anchor = anchor.min(state.text.len());
    if anchor == cursor {
      None
    } else if anchor < cursor {
      Some((anchor, cursor))
    } else {
      Some((cursor, anchor))
    }
  }

  fn move_text_cursor(
    &mut self,
    id: WidgetId,
    key: Key,
    shift: bool,
    word: bool,
    is_textarea: bool,
  ) {
    let state = self.states.get(&id).cloned().unwrap_or_default();
    let text = &state.text;
    let cursor = state.cursor.min(text.len());
    let selection = Self::selection_range(&state);
    let mut new_cursor = cursor;
    match key {
      Key::Left => {
        if !shift {
          if let Some((s, _)) = selection {
            new_cursor = s;
          } else if word {
            new_cursor = prev_word_boundary(text, cursor);
          } else {
            new_cursor = prev_char_boundary(text, cursor);
          }
        } else {
          new_cursor = if word {
            prev_word_boundary(text, cursor)
          } else {
            prev_char_boundary(text, cursor)
          };
        }
      }
      Key::Right => {
        if !shift {
          if let Some((_, e)) = selection {
            new_cursor = e;
          } else if word {
            new_cursor = next_word_boundary(text, cursor);
          } else {
            new_cursor = next_char_boundary(text, cursor);
          }
        } else {
          new_cursor = if word {
            next_word_boundary(text, cursor)
          } else {
            next_char_boundary(text, cursor)
          };
        }
      }
      Key::Home => {
        if is_textarea {
          new_cursor = line_start(text, cursor);
        } else {
          new_cursor = 0;
        }
      }
      Key::End => {
        if is_textarea {
          new_cursor = line_end(text, cursor);
        } else {
          new_cursor = text.len();
        }
      }
      Key::Up | Key::Down => {
        if !is_textarea {
          return;
        }
        let start = line_start(text, cursor);
        let end = line_end(text, cursor);
        let column = cursor - start;
        if key == Key::Up {
          if start > 0 {
            let prev_end = start - 1;
            let prev_start = line_start(text, prev_end);
            let prev_len = prev_end - prev_start;
            new_cursor = prev_start + column.min(prev_len);
            while new_cursor > prev_start && !text.is_char_boundary(new_cursor) {
              new_cursor -= 1;
            }
          }
        } else if end < text.len() {
          let next_start = end + 1;
          let next_end = line_end(text, next_start);
          let next_len = next_end - next_start;
          new_cursor = next_start + column.min(next_len);
          while new_cursor > next_start && !text.is_char_boundary(new_cursor) {
            new_cursor -= 1;
          }
        }
      }
      _ => return,
    }
    let state = self.state_mut(id);
    if shift {
      let anchor = state.selection_anchor.unwrap_or(cursor);
      state.selection_anchor = Some(anchor);
      state.cursor = new_cursor;
    } else {
      state.selection_anchor = None;
      state.cursor = new_cursor;
    }
  }

  fn edit_text(
    &mut self,
    id: WidgetId,
    delete: Option<(usize, usize)>,
    insert: &str,
    new_cursor: Option<usize>,
    now: Instant,
  ) -> bool {
    let (changed, text) = {
      let state = self.state_mut(id);
      let (s, e) = delete
        .unwrap_or_else(|| Self::selection_range(state).unwrap_or((state.cursor, state.cursor)));
      let s = s.min(state.text.len());
      let e = e.min(state.text.len()).max(s);
      let mut new_text = String::with_capacity(state.text.len() + insert.len());
      new_text.push_str(&state.text[..s]);
      new_text.push_str(insert);
      new_text.push_str(&state.text[e..]);
      let changed = new_text != state.text;
      if changed {
        state.undo_stack.push(state.text.clone());
        if state.undo_stack.len() > 100 {
          state.undo_stack.remove(0);
        }
        state.redo_stack.clear();
        state.text = new_text;
        state.cursor = new_cursor.unwrap_or(s + insert.len()).min(state.text.len());
        state.selection_anchor = None;
      }
      (changed, state.text.clone())
    };
    if changed {
      self.focus_time = Some(now);
      self.fire_input_change(id, text);
    }
    changed
  }

  fn undo_text(&mut self, id: WidgetId, now: Instant) {
    let result = {
      let state = self.state_mut(id);
      if let Some(prev) = state.undo_stack.pop() {
        let current = std::mem::replace(&mut state.text, prev);
        state.redo_stack.push(current);
        state.cursor = state.text.len();
        state.selection_anchor = None;
        Some(state.text.clone())
      } else {
        None
      }
    };
    if let Some(text) = result {
      self.focus_time = Some(now);
      self.fire_input_change(id, text);
    }
  }

  fn redo_text(&mut self, id: WidgetId, now: Instant) {
    let result = {
      let state = self.state_mut(id);
      if let Some(next) = state.redo_stack.pop() {
        let current = std::mem::replace(&mut state.text, next);
        state.undo_stack.push(current);
        state.cursor = state.text.len();
        state.selection_anchor = None;
        Some(state.text.clone())
      } else {
        None
      }
    };
    if let Some(text) = result {
      self.focus_time = Some(now);
      self.fire_input_change(id, text);
    }
  }

  fn handle_text(&mut self, text: &str) {
    let Some(id) = self.focused else {
      return;
    };
    if !self.node(id).is_some_and(|n| {
      matches!(
        n.kind,
        WidgetKind::TextInput { .. } | WidgetKind::TextArea { .. }
      )
    }) {
      return;
    }
    let now = self.now.unwrap_or_else(Instant::now);
    self.ime_preedit = None;
    self.edit_text(id, None, text, None, now);
  }

  fn fire_input_change(&mut self, id: WidgetId, value: String) {
    let change = self.node(id).and_then(|n| match &n.kind {
      WidgetKind::TextInput { on_change, .. } | WidgetKind::TextArea { on_change, .. } => {
        on_change.clone()
      }
      _ => None,
    });
    if let Some(cb) = change {
      self
        .pending_actions
        .push(Box::new(move || (cb.lock().unwrap())(value)));
    }
  }

  fn focusable_ids(&self) -> Vec<WidgetId> {
    fn walk(nodes: &[Node], out: &mut Vec<WidgetId>) {
      for node in nodes {
        let focusable = node.kind.is_focusable()
          && !matches!(&node.kind, WidgetKind::Button { enabled: false, .. });
        if focusable {
          out.push(node.id);
        }
        walk(&node.children, out);
      }
    }
    let mut out = Vec::new();
    if let Some(modal) = &self.modal {
      walk(std::slice::from_ref(&modal.panel), &mut out);
    } else {
      walk(&self.root, &mut out);
    }
    out
  }

  fn focus_next(&mut self, reverse: bool, now: Instant) {
    let ids = self.focusable_ids();
    if ids.is_empty() {
      return;
    }
    let next = match self
      .focused
      .and_then(|cur| ids.iter().position(|id| *id == cur))
    {
      Some(idx) => {
        if reverse {
          (idx + ids.len() - 1) % ids.len()
        } else {
          (idx + 1) % ids.len()
        }
      }
      None => {
        if reverse {
          ids.len() - 1
        } else {
          0
        }
      }
    };
    self.focused = Some(ids[next]);
    self.focus_time = Some(now);
  }

  fn scrollbar_geometry(&self, id: WidgetId) -> Option<(f32, f32, f32)> {
    let node = self.node(id)?;
    let state = self.state(id)?;
    let rect = node.layout.rect;
    let content_h = node.layout.content_height;
    if content_h <= rect.height + 0.5 {
      return None;
    }
    let track_top = rect.y + 4.0;
    let track_h = (rect.height - 8.0).max(1.0);
    let thumb_h = (track_h * (rect.height / content_h)).clamp(24.0, track_h);
    let max_scroll = content_h - rect.height;
    let frac = if max_scroll > 0.0 {
      (state.scroll / max_scroll).clamp(0.0, 1.0)
    } else {
      0.0
    };
    let thumb_top = track_top + (track_h - thumb_h) * frac;
    Some((thumb_top, thumb_h, track_top))
  }

  // ---------------------------------------------------------------------
  // Prepare / overlays
  // ---------------------------------------------------------------------

  pub(crate) fn compute_overlays(&mut self) {
    let pointer = self.pointer;
    let viewport_w = self.viewport.0 as f32 / self.scale as f32;
    let viewport_h = self.viewport.1 as f32 / self.scale as f32;

    // Dropdown overlays.
    let open_dropdown: Option<WidgetId> = self
      .states
      .iter()
      .find(|(id, s)| s.dropdown_open && self.node(**id).is_some())
      .map(|(id, _)| *id);
    if let Some(id) = open_dropdown {
      if let Some(node) = self.node(id) {
        if let WidgetKind::Dropdown { options, .. } = &node.kind {
          let rect = node.layout.rect;
          let item_h = 32.0;
          let pad = 4.0;
          let height = options.len() as f32 * item_h + pad * 2.0;
          let width = rect.width.max(140.0);
          let mut y = rect.bottom() + 4.0;
          if y + height > viewport_h - 4.0 {
            y = (rect.y - height - 4.0).max(4.0);
          }
          let x = rect.x.min((viewport_w - width - 4.0).max(4.0)).max(4.0);
          let overlay_rect = Rect::new(x, y, width, height);
          let option_rects = (0..options.len())
            .map(|i| {
              Rect::new(
                x + pad,
                y + pad + i as f32 * item_h,
                width - pad * 2.0,
                item_h,
              )
            })
            .collect::<Vec<_>>();
          let hovered =
            pointer.and_then(|(px, py)| option_rects.iter().position(|r| r.contains(px, py)));
          if let Some(state) = self.states.get_mut(&id) {
            state.hovered_option = hovered;
          }
          self.dropdown_overlay = Some(DropdownOverlay {
            node_id: id,
            rect: overlay_rect,
            option_rects,
          });
        }
      }
    } else {
      self.dropdown_overlay = None;
    }

    // Context menu overlay.
    if let Some(menu) = self.menu_overlay.as_mut() {
      let pointer_pos = pointer;
      let mut fonts = self.fonts.lock().unwrap();
      let scale = self.scale as f32;
      let font_px = 15.0 * scale;
      let item_h = 30.0;
      let separator_h = 9.0;
      let pad = 4.0;
      let heights: Vec<f32> = menu
        .items
        .iter()
        .map(|item| if item.separator { separator_h } else { item_h })
        .collect();
      let mut width = 170.0f32;
      for item in &menu.items {
        if item.separator {
          continue;
        }
        let extra = if item.checked.is_some() { 56.0 } else { 32.0 };
        let mut w = fonts.line_width(None, &item.label, font_px) / scale + extra;
        if !item.submenu.is_empty() {
          w += 16.0;
        }
        width = width.max(w);
      }
      let height: f32 = heights.iter().sum::<f32>() + pad * 2.0;
      let (mut x, mut y) = menu
        .anchor
        .unwrap_or_else(|| pointer_pos.unwrap_or((8.0, 8.0)));
      if x + width > viewport_w - 4.0 {
        x = (viewport_w - width - 4.0).max(4.0);
      }
      if y + height > viewport_h - 4.0 {
        y = (viewport_h - height - 4.0).max(4.0);
      }
      x = x.max(4.0);
      y = y.max(4.0);
      menu.rect = Rect::new(x, y, width, height);
      let mut rects = Vec::with_capacity(menu.items.len());
      let mut cursor_y = y + pad;
      for h in &heights {
        rects.push(Rect::new(x + pad, cursor_y, width - pad * 2.0, *h));
        cursor_y += *h;
      }
      menu.item_rects = rects;
      menu.hovered = pointer_pos.and_then(|(px, py)| {
        menu.item_rects.iter().enumerate().position(|(i, r)| {
          let item = &menu.items[i];
          item.enabled && !item.separator && r.contains(px, py)
        })
      });
      let pointer_in_submenu = pointer_pos
        .zip(menu.submenu_rect)
        .is_some_and(|((px, py), r)| r.contains(px, py));
      if let Some(idx) = menu.hovered {
        if !menu.items[idx].submenu.is_empty() {
          if menu.submenu_open != Some(idx) {
            menu.submenu_open = Some(idx);
            menu.submenu_items = menu.items[idx].submenu.clone();
            menu.submenu_hovered = None;
          }
        } else if pointer_pos.is_some() && !pointer_in_submenu {
          menu.submenu_open = None;
          menu.submenu_items.clear();
          menu.submenu_hovered = None;
          menu.submenu_rect = None;
          menu.submenu_item_rects.clear();
        }
      } else if pointer_pos.is_some() && !pointer_in_submenu && menu.submenu_open.is_some() {
        menu.submenu_open = None;
        menu.submenu_items.clear();
        menu.submenu_hovered = None;
        menu.submenu_rect = None;
        menu.submenu_item_rects.clear();
      }
      if let Some(idx) = menu.submenu_open {
        if let Some(item_rect) = menu.item_rects.get(idx).copied() {
          if menu.submenu_items.is_empty() && !menu.items[idx].submenu.is_empty() {
            menu.submenu_items = menu.items[idx].submenu.clone();
          }
          let sub_heights: Vec<f32> = menu
            .submenu_items
            .iter()
            .map(|item| if item.separator { separator_h } else { item_h })
            .collect();
          let mut sub_w = 170.0f32;
          for item in &menu.submenu_items {
            if item.separator {
              continue;
            }
            let extra = if item.checked.is_some() { 56.0 } else { 32.0 };
            let w = fonts.line_width(None, &item.label, font_px) / scale + extra;
            sub_w = sub_w.max(w);
          }
          let sub_h: f32 = sub_heights.iter().sum::<f32>() + pad * 2.0;
          let mut sx = menu.rect.right() - 2.0;
          if sx + sub_w > viewport_w - 4.0 {
            sx = menu.rect.x - sub_w + 2.0;
          }
          sx = sx.max(4.0);
          let mut sy = item_rect.y - pad;
          if sy + sub_h > viewport_h - 4.0 {
            sy = (viewport_h - sub_h - 4.0).max(4.0);
          }
          sy = sy.max(4.0);
          let sub_rect = Rect::new(sx, sy, sub_w, sub_h);
          let mut sub_rects = Vec::with_capacity(menu.submenu_items.len());
          let mut cy = sy + pad;
          for h in &sub_heights {
            sub_rects.push(Rect::new(sx + pad, cy, sub_w - pad * 2.0, *h));
            cy += *h;
          }
          menu.submenu_rect = Some(sub_rect);
          menu.submenu_item_rects = sub_rects;
          menu.submenu_hovered = pointer_pos.and_then(|(px, py)| {
            menu
              .submenu_item_rects
              .iter()
              .enumerate()
              .position(|(i, r)| {
                let item = &menu.submenu_items[i];
                item.enabled && !item.separator && r.contains(px, py)
              })
          });
        }
      } else {
        menu.submenu_rect = None;
        menu.submenu_item_rects.clear();
        menu.submenu_hovered = None;
      }
    }

    // Toast notification geometry (bottom-right stack).
    if !self.toasts.is_empty() {
      let mut fonts = self.fonts.lock().unwrap();
      let scale = self.scale as f32;
      let font_px = 14.0 * scale;
      let max_w = (viewport_w - 32.0).max(120.0);
      let gap = 8.0;
      let h = 38.0;
      let total = self.toasts.len() as f32 * h + gap * self.toasts.len().saturating_sub(1) as f32;
      let mut y = (viewport_h - 16.0 - total).max(8.0);
      for toast in &mut self.toasts {
        let w = (fonts.line_width(None, &toast.text, font_px) / scale + 40.0).clamp(150.0, max_w);
        toast.rect = Rect::new((viewport_w - 16.0 - w).max(8.0), y, w, h);
        y += h + gap;
      }
    }

    // Tooltip overlay (shown after the hover delay).
    if let Some((node_id, start)) = self.hover_start {
      let due = self
        .now
        .is_some_and(|n| n.saturating_duration_since(start) >= TOOLTIP_DELAY);
      let can_show = due
        && self.menu_overlay.is_none()
        && self.dropdown_overlay.is_none()
        && self.active.is_none();
      if can_show {
        if let Some(text) = self.node(node_id).and_then(|n| n.tooltip.clone()) {
          let mut fonts = self.fonts.lock().unwrap();
          let scale = self.scale as f32;
          let font_px = 13.0 * scale;
          let text_w = fonts.line_width(None, &text, font_px) / scale;
          let (w, h) = ((text_w + 18.0).max(32.0), 28.0);
          let (px, py) = self.pointer.unwrap_or((0.0, 0.0));
          let mut x = px + 14.0;
          let mut y = py + 18.0;
          if x + w > viewport_w - 4.0 {
            x = (px - w - 10.0).max(4.0);
          }
          if y + h > viewport_h - 4.0 {
            y = (py - h - 10.0).max(4.0);
          }
          self.tooltip_overlay = Some(TooltipOverlay {
            node_id,
            text,
            rect: Rect::new(x, y, w, h),
          });
        } else {
          self.tooltip_overlay = None;
        }
      } else {
        self.tooltip_overlay = None;
      }
    } else {
      self.tooltip_overlay = None;
    }
  }

  /// Updates animations, layout, overlays and returns the next redraw deadline.
  pub fn prepare(&mut self, now: Instant) -> PrepareResult {
    self.now = Some(now);
    let dt = self
      .last_prepare
      .map(|t| now.saturating_duration_since(t).as_secs_f32().min(0.1))
      .unwrap_or(0.016);
    self.last_prepare = Some(now);
    self.toasts.retain(|toast| match toast.shown_at {
      None => true,
      Some(shown) => now.saturating_duration_since(shown).as_millis() < toast.duration_ms as u128,
    });
    for toast in &mut self.toasts {
      if toast.shown_at.is_none() {
        toast.shown_at = Some(now);
      }
    }

    // 1. Smooth scrolling.
    let mut scroll_changed = false;
    {
      let smooth = 1.0 - (-dt * 18.0).exp();
      for state in self.states.values_mut() {
        if state.scroll_drag.is_some() {
          continue;
        }
        let diff = state.scroll_target - state.scroll;
        if diff.abs() > 0.05 {
          state.scroll += diff * smooth;
          scroll_changed = true;
        } else if state.scroll != state.scroll_target {
          state.scroll = state.scroll_target;
          scroll_changed = true;
        }
      }
    }
    if scroll_changed {
      self.dirty_layout = true;
    }
    self.layout_if_needed();
    self.clamp_scroll_targets();
    self.sync_radio_states();

    // 2. Animations and hover/press transitions.
    let mut animating = false;
    let hovered = if self.menu_overlay.is_some() {
      None
    } else {
      self.hovered
    };
    let active = self.active;
    for (id, state) in self.states.iter_mut() {
      let target_hover = if hovered == Some(*id) { 1.0 } else { 0.0 };
      let target_press = if active == Some(*id) { 1.0 } else { 0.0 };
      let rate = 1.0 - (-dt * 20.0).exp();
      if (state.hover_t - target_hover).abs() > 0.005 {
        state.hover_t += (target_hover - state.hover_t) * rate;
        animating = true;
      } else {
        state.hover_t = target_hover;
      }
      if (state.press_t - target_press).abs() > 0.005 {
        state.press_t += (target_press - state.press_t) * rate;
        animating = true;
      } else {
        state.press_t = target_press;
      }
      if state.dropdown_open && state.open_t < 1.0 {
        state.open_t = (state.open_t + dt * 9.0).min(1.0);
        animating = true;
      } else if !state.dropdown_open && state.open_t > 0.0 {
        state.open_t = 0.0;
      }
      let toggle_target = if state.checked { 1.0 } else { 0.0 };
      if (state.toggle_t - toggle_target).abs() > 0.01 {
        state.toggle_t += (toggle_target - state.toggle_t) * rate;
        animating = true;
      } else {
        state.toggle_t = toggle_target;
      }
    }
    // Declarative entrance animations.
    {
      let mut newly_started: Vec<(WidgetId, Instant)> = Vec::new();
      let mut active_anims: Vec<(WidgetId, AnimationSpec, Option<Instant>)> = Vec::new();
      fn collect(
        nodes: &[Node],
        states: &HashMap<WidgetId, NodeState>,
        out: &mut Vec<(WidgetId, AnimationSpec, Option<Instant>)>,
      ) {
        for node in nodes {
          if let Some(spec) = node.animation {
            let started = states.get(&node.id).and_then(|s| s.anim_started);
            out.push((node.id, spec, started));
          }
          collect(&node.children, states, out);
        }
      }
      collect(&self.root, &self.states, &mut active_anims);
      for (id, spec, started) in active_anims {
        match started {
          None => newly_started.push((id, now)),
          Some(t) => {
            let total = spec.delay_ms + spec.duration_ms;
            if now.saturating_duration_since(t) < Duration::from_millis(total as u64) {
              animating = true;
            }
          }
        }
      }
      for (id, t) in newly_started {
        let state = self.state_mut(id);
        state.anim_started = Some(t);
        animating = true;
      }
      if self.root.iter().any(node_has_spinner)
        || self
          .modal
          .as_ref()
          .is_some_and(|modal| node_has_spinner(&modal.panel))
      {
        animating = true;
      }
    }

    if !self.toasts.is_empty() {
      animating = true;
    }

    // 3. Recompute hovered node if layout may have changed or pointer events
    // moved things (cheap).
    self.update_hovered();

    // 4. Overlays (dropdown geometry, menu, tooltip visibility).
    self.compute_overlays();

    // Tooltip timing.
    let mut deadline: Option<Instant> = None;
    if animating {
      deadline = Some(now);
    } else if let Some((node_id, start)) = self.hover_start {
      if self.node(node_id).is_some_and(|n| n.tooltip.is_some())
        && self.tooltip_overlay.as_ref().map(|t| t.node_id) != Some(node_id)
      {
        let due = start + TOOLTIP_DELAY;
        if now >= due {
          // compute_overlays above may have run before the delay elapsed; force
          // creation on the next prepare tick.
          deadline = Some(now);
        } else {
          deadline = Some(due);
        }
      }
    }
    // Text input caret blink deadline.
    if let Some(focused) = self.focused {
      let is_input = self.node(focused).is_some_and(|n| {
        matches!(
          n.kind,
          WidgetKind::TextInput { .. } | WidgetKind::TextArea { .. }
        )
      });
      if is_input {
        let base = self.focus_time.unwrap_or(now);
        let elapsed = now.saturating_duration_since(base).as_millis() as u64;
        let period = 1060u64;
        let next = base + Duration::from_millis((elapsed / 530 + 1) * 530);
        let next = if next.saturating_duration_since(base).as_millis() as u64 > period {
          base + Duration::from_millis((elapsed / period + 1) * period)
        } else {
          next
        };
        deadline = Some(match deadline {
          Some(d) => d.min(next),
          None => next,
        });
      }
    }

    self.animations_running = animating;
    PrepareResult {
      next_deadline: deadline,
      animating,
    }
  }

  fn sync_radio_states(&mut self) {
    fn walk(nodes: &[Node], groups: &HashMap<String, String>, out: &mut Vec<(WidgetId, bool)>) {
      for node in nodes {
        if let WidgetKind::Radio { group, .. } = &node.kind {
          let selected = node
            .key
            .as_deref()
            .is_some_and(|k| groups.get(group).map(String::as_str) == Some(k));
          out.push((node.id, selected));
        }
        walk(&node.children, groups, out);
      }
    }
    let mut updates = Vec::new();
    walk(&self.root, &self.radio_groups, &mut updates);
    for (id, selected) in updates {
      if let Some(state) = self.states.get_mut(&id) {
        state.selected = selected;
      }
    }
  }

  fn clamp_scroll_targets(&mut self) {
    let maxes: Vec<(WidgetId, f32)> = self.root.iter().flat_map(collect_scroll_max).collect();
    for (id, max_scroll) in maxes {
      if let Some(state) = self.states.get_mut(&id) {
        state.scroll = state.scroll.clamp(0.0, max_scroll);
        state.scroll_target = state.scroll_target.clamp(0.0, max_scroll);
      }
    }
  }

  /// Whether an animation currently needs continuous redraws.
  pub fn is_animating(&self) -> bool {
    self.animations_running
  }

  /// Whether the pointer is hovering a control that uses the hand cursor.
  pub fn wants_pointer_cursor(&self) -> bool {
    let clickable = |node: &Node| {
      matches!(
        node.kind,
        WidgetKind::Button { enabled: true, .. }
          | WidgetKind::Checkbox { .. }
          | WidgetKind::Radio { .. }
          | WidgetKind::Dropdown { .. }
          | WidgetKind::Switch { .. }
          | WidgetKind::Tabs { .. }
          | WidgetKind::Collapsible { .. }
          | WidgetKind::Slider { .. }
          | WidgetKind::Table {
            on_select: Some(_),
            ..
          }
          | WidgetKind::TreeView { .. }
          | WidgetKind::VirtualList { .. }
          | WidgetKind::MenuBar { .. }
      )
    };
    if let Some(modal) = &self.modal {
      let Some((x, y)) = self.pointer else {
        return false;
      };
      if !modal.rect.contains(x, y) {
        return true;
      }
      return self
        .hit_test_interactive(x, y)
        .and_then(|id| self.node(id))
        .is_some_and(clickable);
    }
    self
      .hovered
      .and_then(|id| self.node(id))
      .is_some_and(clickable)
  }

  /// Returns the caret visibility for a focused text input at `now`.
  pub(crate) fn caret_visible(&self, now: Instant) -> bool {
    let base = self.focus_time.unwrap_or(now);
    (now.saturating_duration_since(base).as_millis() / 530) % 2 == 0
  }
}

fn collect_scroll_max(node: &Node) -> Vec<(WidgetId, f32)> {
  let mut out = Vec::new();
  if matches!(
    node.kind,
    WidgetKind::Scroll { .. } | WidgetKind::VirtualList { .. }
  ) {
    let max_scroll = (node.layout.content_height - node.layout.rect.height).max(0.0);
    out.push((node.id, max_scroll));
  }
  for child in &node.children {
    out.extend(collect_scroll_max(child));
  }
  out
}

// ---------------------------------------------------------------------
// Hit testing
// ---------------------------------------------------------------------

impl Ui {
  pub(crate) fn hit_test_interactive(&self, x: f32, y: f32) -> Option<WidgetId> {
    if let Some(modal) = &self.modal {
      if !modal.rect.contains(x, y) {
        return None;
      }
      return hit_node_interactive(&modal.panel, x, y, None);
    }
    let mut found = None;
    for node in self.root.iter().rev() {
      if let Some(id) = hit_node_interactive(node, x, y, None) {
        found = Some(id);
        break;
      }
    }
    found
  }

  /// Deepest node under the pointer that carries interaction, tooltip or
  /// context menu metadata.
  pub(crate) fn hit_test_any(&self, x: f32, y: f32) -> Option<WidgetId> {
    if let Some(modal) = &self.modal {
      if !modal.rect.contains(x, y) {
        return Some(modal.node_id);
      }
      return hit_node_any(&modal.panel, x, y, None);
    }
    for node in self.root.iter().rev() {
      if let Some(id) = hit_node_any(node, x, y, None) {
        return Some(id);
      }
    }
    None
  }
}

fn hit_node_any(node: &Node, x: f32, y: f32, clip: Option<Rect>) -> Option<WidgetId> {
  let rect = node.layout.rect;
  if !rect.contains(x, y) {
    return None;
  }
  let clip_rect = match clip {
    Some(c) => c.intersection(rect),
    None => rect,
  };
  let child_clip = if node.style.clip
    || matches!(
      node.kind,
      WidgetKind::Scroll { .. } | WidgetKind::VirtualList { .. }
    ) {
    Some(match clip {
      Some(c) => c.intersection(rect),
      None => rect,
    })
  } else {
    clip
  };
  let mut order: Vec<usize> = (0..node.children.len()).collect();
  order.sort_by_key(|i| node.children[*i].style.z_index);
  for &i in order.iter().rev() {
    if let Some(id) = hit_node_any(&node.children[i], x, y, child_clip) {
      return Some(id);
    }
  }
  if clip_rect.contains(x, y)
    && (node.interactive || node.tooltip.is_some() || node.context_menu.is_some())
  {
    return Some(node.id);
  }
  None
}

fn hit_node_interactive(node: &Node, x: f32, y: f32, clip: Option<Rect>) -> Option<WidgetId> {
  let rect = node.layout.rect;
  if !rect.contains(x, y) {
    return None;
  }
  let effective_clip = match clip {
    Some(c) => c.intersection(rect),
    None => rect,
  };
  let child_clip = if matches!(
    node.kind,
    WidgetKind::Scroll { .. } | WidgetKind::VirtualList { .. }
  ) {
    Some(effective_clip)
  } else {
    clip
  };
  let mut order: Vec<usize> = (0..node.children.len()).collect();
  order.sort_by_key(|i| node.children[*i].style.z_index);
  for &i in order.iter().rev() {
    if let Some(id) = hit_node_interactive(&node.children[i], x, y, child_clip) {
      return Some(id);
    }
  }
  if node.interactive && effective_clip.contains(x, y) {
    Some(node.id)
  } else {
    None
  }
}

// ---------------------------------------------------------------------
// Text helpers and clipboard
// ---------------------------------------------------------------------

fn prev_char_boundary(text: &str, cursor: usize) -> usize {
  let cursor = cursor.min(text.len());
  if cursor == 0 {
    return 0;
  }
  text[..cursor]
    .char_indices()
    .next_back()
    .map(|(i, _)| i)
    .unwrap_or(0)
}

fn next_char_boundary(text: &str, cursor: usize) -> usize {
  let cursor = cursor.min(text.len());
  if cursor >= text.len() {
    return text.len();
  }
  let ch = text[cursor..].chars().next().unwrap();
  cursor + ch.len_utf8()
}

fn is_word_char(ch: char) -> bool {
  ch.is_alphanumeric() || ch == '_'
}

fn prev_word_boundary(text: &str, cursor: usize) -> usize {
  let cursor = cursor.min(text.len());
  let mut idx = cursor;
  // skip whitespace backwards
  while idx > 0 {
    let prev = prev_char_boundary(text, idx);
    let ch = text[prev..idx].chars().next().unwrap();
    if ch.is_whitespace() {
      idx = prev;
    } else {
      break;
    }
  }
  if idx == 0 {
    return 0;
  }
  let first = text[prev_char_boundary(text, idx)..idx]
    .chars()
    .next()
    .unwrap();
  if is_word_char(first) {
    while idx > 0 {
      let prev = prev_char_boundary(text, idx);
      let ch = text[prev..idx].chars().next().unwrap();
      if is_word_char(ch) {
        idx = prev;
      } else {
        break;
      }
    }
  }
  idx
}

fn next_word_boundary(text: &str, cursor: usize) -> usize {
  let len = text.len();
  let mut idx = cursor.min(len);
  while idx < len {
    let ch = text[idx..].chars().next().unwrap();
    if !ch.is_whitespace() {
      break;
    }
    idx += ch.len_utf8();
  }
  if idx >= len {
    return len;
  }
  let first = text[idx..].chars().next().unwrap();
  if is_word_char(first) {
    while idx < len {
      let ch = text[idx..].chars().next().unwrap();
      if is_word_char(ch) {
        idx += ch.len_utf8();
      } else {
        break;
      }
    }
  } else {
    idx += first.len_utf8();
  }
  idx
}

fn word_bounds(text: &str, cursor: usize) -> (usize, usize) {
  let cursor = cursor.min(text.len());
  let probe = if cursor >= text.len() {
    prev_char_boundary(text, cursor)
  } else {
    cursor
  };
  let ch = text[probe..].chars().next();
  if ch.is_none_or(|c| c.is_whitespace()) {
    // Select surrounding whitespace / single position.
    let mut start = cursor;
    if start > 0 {
      let prev = prev_char_boundary(text, start);
      let c = text[prev..start].chars().next().unwrap();
      if c.is_whitespace() {
        start = prev;
      }
    }
    return (
      start,
      (start
        + text[start..]
          .chars()
          .next()
          .map(char::len_utf8)
          .unwrap_or(0))
      .min(text.len()),
    );
  }
  let first = ch.unwrap();
  let mut start = probe;
  let mut end = probe + first.len_utf8();
  if is_word_char(first) {
    while start > 0 {
      let prev = prev_char_boundary(text, start);
      let c = text[prev..start].chars().next().unwrap();
      if is_word_char(c) {
        start = prev;
      } else {
        break;
      }
    }
    while end < text.len() {
      let c = text[end..].chars().next().unwrap();
      if is_word_char(c) {
        end += c.len_utf8();
      } else {
        break;
      }
    }
  }
  (start, end)
}

fn line_start(text: &str, cursor: usize) -> usize {
  let cursor = cursor.min(text.len());
  text[..cursor].rfind('\n').map(|i| i + 1).unwrap_or(0)
}

fn line_end(text: &str, cursor: usize) -> usize {
  let cursor = cursor.min(text.len());
  text[cursor..]
    .find('\n')
    .map(|i| cursor + i)
    .unwrap_or(text.len())
}

/// Splits text into visual lines by explicit newlines, returning
/// (start_byte_offset, line_text) pairs. Always contains at least one line.
pub(crate) fn visual_lines(text: &str) -> Vec<(usize, &str)> {
  let mut lines = Vec::new();
  let mut start = 0usize;
  loop {
    match text[start..].find('\n') {
      Some(offset) => {
        let end = start + offset;
        lines.push((start, &text[start..end]));
        start = end + 1;
      }
      None => {
        lines.push((start, &text[start..]));
        break;
      }
    }
  }
  lines
}

fn input_scroll_for(
  state: &NodeState,
  fonts: &mut crate::font::FontStore,
  font: Option<&str>,
  font_px: f32,
  scale: f32,
  node: &Node,
) -> f32 {
  let prefix = &state.text[..state.cursor.min(state.text.len())];
  let cursor_x = fonts.line_width(font, prefix, font_px) / scale;
  let visible = (node.layout.rect.width - 24.0).max(1.0);
  (cursor_x - visible + 6.0).max(0.0)
}

fn set_clipboard(text: &str) {
  match arboard::Clipboard::new() {
    Ok(mut clipboard) => {
      if let Err(err) = clipboard.set_text(text.to_string()) {
        log::debug!("tauri-ui: failed to write clipboard: {err}");
      }
    }
    Err(err) => log::debug!("tauri-ui: clipboard unavailable: {err}"),
  }
}

fn get_clipboard() -> Option<String> {
  match arboard::Clipboard::new() {
    Ok(mut clipboard) => clipboard.get_text().ok(),
    Err(err) => {
      log::debug!("tauri-ui: clipboard unavailable: {err}");
      None
    }
  }
}

/// Computes the rectangles of tab headers inside a tabs widget.
pub(crate) fn compute_tab_rects(
  container: &Rect,
  tabs: &[String],
  font: Option<&str>,
  fonts: &mut crate::font::FontStore,
  font_px: f32,
  scale: f32,
) -> Vec<Rect> {
  let mut rects = Vec::with_capacity(tabs.len());
  let mut x = container.x;
  for tab in tabs {
    let w = fonts.line_width(font, tab, font_px) / scale + 24.0;
    rects.push(Rect::new(x, container.y, w, container.height));
    x += w + 4.0;
  }
  rects
}

fn node_has_spinner(node: &Node) -> bool {
  if matches!(node.kind, WidgetKind::Spinner { .. }) {
    return true;
  }
  node.children.iter().any(node_has_spinner)
}
