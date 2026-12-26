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
    Action, AnimationSpec, BoolAction, ButtonKind, ContainerStyle, ContextMenuItem, Icon,
    ImageSource, IndexAction, Node, StringAction, WidgetId, WidgetKind,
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
  pub index: usize,
  pub dropdown_open: bool,
  pub open_t: f32,
  pub hovered_option: Option<usize>,
  pub scroll: f32,
  pub scroll_target: f32,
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
      index: 0,
      dropdown_open: false,
      open_t: 0.0,
      hovered_option: None,
      scroll: 0.0,
      scroll_target: 0.0,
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
}

#[derive(Debug)]
pub(crate) struct TooltipOverlay {
  pub node_id: WidgetId,
  pub text: String,
  pub rect: Rect,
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

  /// Sets the flex-grow factor.
  pub fn grow(self, factor: f32) -> Self {
    if let Some(node) = self.ui.node_mut(self.id) {
      node.style.grow = factor;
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
  build_stack: Vec<BuildScope>,
  generation: u64,
  pending_actions: Vec<Box<dyn FnOnce() + Send>>,
  pub(crate) states: HashMap<WidgetId, NodeState>,
  radio_groups: HashMap<String, String>,
  explicit_keys: HashMap<String, WidgetId>,
  pub(crate) focused: Option<WidgetId>,
  pub(crate) active: Option<WidgetId>,
  pressed_on: Option<WidgetId>,
  pub(crate) hovered: Option<WidgetId>,
  pointer: Option<(f32, f32)>,
  pointer_phys: Option<(f32, f32)>,
  pub(crate) viewport: (u32, u32),
  pub(crate) scale: f64,
  pub(crate) dirty_layout: bool,
  last_prepare: Option<Instant>,
  focus_time: Option<Instant>,
  hover_start: Option<(WidgetId, Instant)>,
  now: Option<Instant>,
  pub(crate) dropdown_overlay: Option<DropdownOverlay>,
  pub(crate) menu_overlay: Option<MenuOverlay>,
  pub(crate) tooltip_overlay: Option<TooltipOverlay>,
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
      build_stack: Vec::new(),
      generation: 0,
      pending_actions: Vec::new(),
      states: HashMap::new(),
      radio_groups: HashMap::new(),
      explicit_keys: HashMap::new(),
      focused: None,
      active: None,
      pressed_on: None,
      hovered: None,
      pointer: None,
      pointer_phys: None,
      viewport: (0, 0),
      scale: 1.0,
      dirty_layout: true,
      last_prepare: None,
      focus_time: None,
      hover_start: None,
      now: None,
      dropdown_overlay: None,
      menu_overlay: None,
      tooltip_overlay: None,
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
    self.build_stack.clear();
    self.build_stack.push(BuildScope {
      nodes: Vec::new(),
      counter: 0,
      id: ROOT_SCOPE_ID,
    });
    f(self);
    let scope = self.build_stack.pop().expect("build scope");
    self.root = scope.nodes;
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

  fn push_node(&mut self, node: Node) {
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
    find(&mut self.root, id)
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
    find(&self.root, id)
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

  /// Returns the text of the currently visible tooltip, if any.
  pub fn tooltip_text(&self) -> Option<&str> {
    self.tooltip_overlay.as_ref().map(|t| t.text.as_str())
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
    self.container_node(id, None, WidgetKind::Grid { columns }, style, children);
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

  /// Adds a single-line text input.
  pub fn text_input(
    &mut self,
    id: &str,
    value: &str,
    placeholder: &str,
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
      } => {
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
      UiInput::FocusChanged { focused } => {
        if !focused {
          self.active = None;
          self.pressed_on = None;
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
        if matches!(node.kind, WidgetKind::Scroll { .. }) {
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
      menu.hovered = menu
        .item_rects
        .iter()
        .enumerate()
        .position(|(i, rect)| menu.items[i].enabled && rect.contains(px, py));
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
    self.menu_overlay = Some(MenuOverlay {
      node_id,
      rect: Rect::default(),
      item_rects: Vec::new(),
      items,
      hovered: None,
    });
    self.compute_overlays();
  }

  fn handle_pointer_press(&mut self, now: Instant) {
    let Some((px, py)) = self.pointer else {
      return;
    };

    // Context menu overlay gets priority.
    if let Some(menu) = &self.menu_overlay {
      if let Some(idx) = menu
        .item_rects
        .iter()
        .enumerate()
        .position(|(i, rect)| menu.items[i].enabled && rect.contains(px, py))
      {
        let action = menu.items[idx].action.clone();
        self
          .pending_actions
          .push(Box::new(move || (action.lock().unwrap())()));
      }
      self.menu_overlay = None;
      return;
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
      WidgetKind::TextInput { .. } => 1,
      WidgetKind::Scroll { .. } => 2,
      WidgetKind::Button { .. } => 3,
      WidgetKind::Checkbox { .. } => 4,
      WidgetKind::Radio { .. } => 5,
      WidgetKind::Dropdown { .. } => 6,
      _ => 0,
    });
    match kind_tag {
      Some(1) => {
        self.focused = Some(id);
        self.focus_time = Some(now);
        self.active = Some(id);
        self.pressed_on = Some(id);
        self.set_cursor_from_pointer(id, px, py);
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
      _ => {}
    }
  }

  fn handle_pointer_release(&mut self, _now: Instant) {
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
    };
    if let Some(action) = action {
      self.pending_actions.push(action);
    }
  }

  fn set_cursor_from_pointer(&mut self, id: WidgetId, px: f32, _py: f32) {
    let Some(node) = self.node(id) else {
      return;
    };
    let text_left = node.layout.rect.x + 12.0;
    let state = self.states.get(&id).cloned().unwrap_or_default();
    let font_px = 15.0 * self.scale as f32;
    let input_scroll = self.input_scroll_x(node, &state, font_px);
    let target = px - text_left + input_scroll;
    let text = state.text.clone();
    let scale = self.scale as f32;
    let mut best = 0usize;
    let mut best_dist = f32::MAX;
    let mut advance = 0.0f32;
    let mut idx = 0usize;
    {
      let mut fonts = self.fonts.lock().unwrap();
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
        advance += fonts.advance(None, ch, font_px);
        idx += ch.len_utf8();
      }
    }
    if let Some(state) = self.states.get_mut(&id) {
      state.cursor = best;
    }
    self.focus_time = Some(Instant::now());
  }

  fn handle_key(&mut self, key: Key, modifiers: Modifiers, now: Instant) {
    // Overlays first.
    if key == Key::Escape {
      if let Some(menu) = self.menu_overlay.take() {
        let _ = menu;
        return;
      }
      if let Some(overlay) = self.dropdown_overlay.take() {
        if let Some(state) = self.states.get_mut(&overlay.node_id) {
          state.dropdown_open = false;
          state.hovered_option = None;
        }
        return;
      }
      self.focused = None;
      return;
    }

    if let Some(overlay) = &mut self.menu_overlay {
      let count = overlay.items.len();
      if count > 0 {
        let current = overlay.hovered.unwrap_or(0) as isize;
        match key {
          Key::Down => overlay.hovered = Some(((current + 1).rem_euclid(count as isize)) as usize),
          Key::Up => {
            overlay.hovered =
              Some(((current - 1 + count as isize).rem_euclid(count as isize)) as usize)
          }
          Key::Enter | Key::Space => {
            if let Some(idx) = overlay.hovered {
              if overlay.items[idx].enabled {
                let action = overlay.items[idx].action.clone();
                self
                  .pending_actions
                  .push(Box::new(move || (action.lock().unwrap())()));
              }
            }
            self.menu_overlay = None;
          }
          _ => {}
        }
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

    if key == Key::Tab {
      self.focus_next(modifiers.shift, now);
      return;
    }

    // Text input editing.
    let focused_is_input = self
      .focused
      .and_then(|id| self.node(id))
      .is_some_and(|n| matches!(n.kind, WidgetKind::TextInput { .. }));
    if focused_is_input {
      let id = self.focused.unwrap();
      match key {
        Key::Backspace => {
          let (changed, text) = {
            let state = self.state_mut(id);
            let mut new_cursor = state.cursor;
            let mut changed = false;
            if new_cursor > 0 {
              let prev = state.text[..new_cursor]
                .char_indices()
                .next_back()
                .map(|(i, _)| i)
                .unwrap_or(0);
              state.text.replace_range(prev..new_cursor, "");
              new_cursor = prev;
              state.cursor = new_cursor;
              changed = true;
            }
            (changed, state.text.clone())
          };
          if changed {
            self.focus_time = Some(now);
            self.fire_input_change(id, text);
          }
        }
        Key::Delete => {
          let (changed, text) = {
            let state = self.state_mut(id);
            let mut changed = false;
            if state.cursor < state.text.len() {
              let next = state.text[state.cursor..]
                .char_indices()
                .nth(1)
                .map(|(i, _)| state.cursor + i)
                .unwrap_or(state.text.len());
              state.text.replace_range(state.cursor..next, "");
              changed = true;
            }
            (changed, state.text.clone())
          };
          if changed {
            self.focus_time = Some(now);
            self.fire_input_change(id, text);
          }
        }
        Key::Left => {
          let state = self.state_mut(id);
          if state.cursor > 0 {
            state.cursor = state.text[..state.cursor]
              .char_indices()
              .next_back()
              .map(|(i, _)| i)
              .unwrap_or(0);
          }
          self.focus_time = Some(now);
        }
        Key::Right => {
          let state = self.state_mut(id);
          if state.cursor < state.text.len() {
            let ch = state.text[state.cursor..].chars().next().unwrap();
            state.cursor += ch.len_utf8();
          }
          self.focus_time = Some(now);
        }
        Key::Home => {
          self.state_mut(id).cursor = 0;
          self.focus_time = Some(now);
        }
        Key::End => {
          let len = self.state_mut(id).text.len();
          self.state_mut(id).cursor = len;
          self.focus_time = Some(now);
        }
        Key::Enter => {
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
        _ => {}
      }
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
          _ => {}
        }
      }
    }
  }

  fn handle_text(&mut self, text: &str) {
    let Some(id) = self.focused else {
      return;
    };
    if !self
      .node(id)
      .is_some_and(|n| matches!(n.kind, WidgetKind::TextInput { .. }))
    {
      return;
    }
    {
      let state = self.state_mut(id);
      state.text.insert_str(state.cursor, text);
      state.cursor += text.len();
    }
    self.focus_time = Some(Instant::now());
    let value = self
      .states
      .get(&id)
      .map(|s| s.text.clone())
      .unwrap_or_default();
    self.fire_input_change(id, value);
  }

  fn fire_input_change(&mut self, id: WidgetId, value: String) {
    let change = self.node(id).and_then(|n| match &n.kind {
      WidgetKind::TextInput { on_change, .. } => on_change.clone(),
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
    walk(&self.root, &mut out);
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

  fn input_scroll_x(&self, node: &Node, state: &NodeState, font_px: f32) -> f32 {
    let scale = self.scale as f32;
    let mut fonts = self.fonts.lock().unwrap();
    let prefix = &state.text[..state.cursor.min(state.text.len())];
    let cursor_x = fonts.line_width(None, prefix, font_px) / scale;
    let visible = (node.layout.rect.width - 24.0).max(1.0);
    (cursor_x - visible + 6.0).max(0.0)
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
      let pad = 4.0;
      let mut width = 170.0f32;
      for item in &menu.items {
        let w = fonts.line_width(None, &item.label, font_px) / scale + 32.0;
        width = width.max(w);
      }
      let height = menu.items.len() as f32 * item_h + pad * 2.0;
      let (mut x, mut y) = pointer_pos.unwrap_or((8.0, 8.0));
      if x + width > viewport_w - 4.0 {
        x = (viewport_w - width - 4.0).max(4.0);
      }
      if y + height > viewport_h - 4.0 {
        y = (viewport_h - height - 4.0).max(4.0);
      }
      x = x.max(4.0);
      y = y.max(4.0);
      menu.rect = Rect::new(x, y, width, height);
      menu.item_rects = (0..menu.items.len())
        .map(|i| {
          Rect::new(
            x + pad,
            y + pad + i as f32 * item_h,
            width - pad * 2.0,
            item_h,
          )
        })
        .collect();
      menu.hovered = pointer_pos.and_then(|(px, py)| {
        menu
          .item_rects
          .iter()
          .enumerate()
          .position(|(i, r)| menu.items[i].enabled && r.contains(px, py))
      });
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
      let is_input = self
        .node(focused)
        .is_some_and(|n| matches!(n.kind, WidgetKind::TextInput { .. }));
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

  /// Returns the caret visibility for a focused text input at `now`.
  pub(crate) fn caret_visible(&self, now: Instant) -> bool {
    let base = self.focus_time.unwrap_or(now);
    (now.saturating_duration_since(base).as_millis() / 530) % 2 == 0
  }
}

fn collect_scroll_max(node: &Node) -> Vec<(WidgetId, f32)> {
  let mut out = Vec::new();
  if matches!(node.kind, WidgetKind::Scroll { .. }) {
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
    fn walk(nodes: &[Node], x: f32, y: f32, clip: Option<Rect>) -> Option<WidgetId> {
      for node in nodes.iter().rev() {
        let rect = node.layout.rect;
        let clip_rect = match clip {
          Some(c) => c.intersection(rect),
          None => rect,
        };
        if !rect.contains(x, y) {
          continue;
        }
        let child_clip = if node.style.clip || matches!(node.kind, WidgetKind::Scroll { .. }) {
          Some(match clip {
            Some(c) => c.intersection(rect),
            None => rect,
          })
        } else {
          clip
        };
        if let Some(id) = walk(&node.children, x, y, child_clip) {
          return Some(id);
        }
        if clip_rect.contains(x, y)
          && (node.interactive || node.tooltip.is_some() || node.context_menu.is_some())
        {
          return Some(node.id);
        }
      }
      None
    }
    walk(&self.root, x, y, None)
  }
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
  let child_clip = if matches!(node.kind, WidgetKind::Scroll { .. }) {
    Some(effective_clip)
  } else {
    clip
  };
  for child in node.children.iter().rev() {
    if let Some(id) = hit_node_interactive(child, x, y, child_clip) {
      return Some(id);
    }
  }
  if node.interactive && effective_clip.contains(x, y) {
    Some(node.id)
  } else {
    None
  }
}
