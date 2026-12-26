// Copyright 2019-2024 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! Widget descriptions, styles and public configuration types.

use std::{
  collections::hash_map::DefaultHasher,
  hash::{Hash, Hasher},
  path::PathBuf,
  sync::{Arc, Mutex},
};

use crate::{
  color::{Color, Easing},
  geometry::{AlignItems, FlexDirection, FontWeight, JustifyContent, Padding, Rect, TextAlign},
};

/// Unique identifier of a node in a [`Ui`](crate::Ui) tree.
pub type WidgetId = u64;

pub(crate) type Action = Arc<Mutex<Box<dyn FnMut() + Send + 'static>>>;
pub(crate) type BoolAction = Arc<Mutex<Box<dyn FnMut(bool) + Send + 'static>>>;
pub(crate) type StringAction = Arc<Mutex<Box<dyn FnMut(String) + Send + 'static>>>;
pub(crate) type IndexAction = Arc<Mutex<Box<dyn FnMut(usize) + Send + 'static>>>;
pub(crate) type FloatAction = Arc<Mutex<Box<dyn FnMut(f32) + Send + 'static>>>;

/// Where an image widget loads its pixels from.
#[derive(Clone, Debug, PartialEq)]
pub enum ImageSource {
  /// Load and decode an image file (PNG, JPEG, GIF, BMP, WebP).
  File(PathBuf),
  /// Decode an image from encoded bytes.
  Bytes {
    /// Cache key/name for the encoded image.
    name: String,
    /// Encoded image bytes.
    data: Arc<Vec<u8>>,
  },
  /// Raw RGBA8 pixels.
  Rgba {
    /// Width in pixels.
    width: u32,
    /// Height in pixels.
    height: u32,
    /// Row-major RGBA pixels, `width * height * 4` bytes.
    pixels: Arc<Vec<u8>>,
  },
}

impl ImageSource {
  /// Builds a source from encoded bytes.
  pub fn from_bytes(name: impl Into<String>, data: impl Into<Vec<u8>>) -> Self {
    Self::Bytes {
      name: name.into(),
      data: Arc::new(data.into()),
    }
  }

  /// Builds a source from raw RGBA8 pixels.
  pub fn from_rgba(width: u32, height: u32, pixels: impl Into<Vec<u8>>) -> Self {
    Self::Rgba {
      width,
      height,
      pixels: Arc::new(pixels.into()),
    }
  }

  pub(crate) fn cache_key(&self) -> u64 {
    let mut hasher = DefaultHasher::new();
    match self {
      Self::File(path) => {
        0u8.hash(&mut hasher);
        path.hash(&mut hasher);
      }
      Self::Bytes { name, data } => {
        1u8.hash(&mut hasher);
        name.hash(&mut hasher);
        data.len().hash(&mut hasher);
        data.as_ptr().hash(&mut hasher);
      }
      Self::Rgba {
        width,
        height,
        pixels,
      } => {
        2u8.hash(&mut hasher);
        width.hash(&mut hasher);
        height.hash(&mut hasher);
        pixels.len().hash(&mut hasher);
        pixels.as_ptr().hash(&mut hasher);
      }
    }
    hasher.finish()
  }
}

/// Built-in vector icons rasterized by the native renderer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
  /// Check mark.
  Check,
  /// Cross / close.
  Close,
  /// Downward chevron.
  ChevronDown,
  /// Rightward chevron.
  ChevronRight,
  /// Plus sign.
  Plus,
  /// Minus sign.
  Minus,
  /// Magnifying glass.
  Search,
  /// Information circle.
  Info,
  /// Warning triangle.
  Warning,
  /// Gear / settings.
  Settings,
  /// Hamburger menu.
  Menu,
  /// Trash can.
  Trash,
  /// Folder.
  Folder,
  /// Document / file.
  File,
  /// Star.
  Star,
  /// Heart.
  Heart,
  /// Right arrow.
  ArrowRight,
  /// Light / sun (light theme).
  Sun,
  /// Moon (dark theme).
  Moon,
}

/// How an image is scaled inside its widget box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ImageFit {
  /// Stretch to fill the box (may distort).
  #[default]
  Stretch,
  /// Preserve aspect ratio and fit entirely inside the box.
  Contain,
  /// Preserve aspect ratio and cover the box, clipping the overflow.
  Cover,
}

/// Visual variants of [`Ui::button`](crate::Ui::button)-family widgets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonKind {
  /// Accent filled button.
  #[default]
  Primary,
  /// Neutral outlined button.
  Secondary,
  /// Borderless button.
  Ghost,
  /// Destructive action button.
  Danger,
}

/// Easing configuration of a declarative entrance animation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AnimationKind {
  /// Fade from transparent to opaque.
  FadeIn,
  /// Slide in from an X offset while fading.
  SlideInX(f32),
  /// Slide in from a Y offset while fading.
  SlideInY(f32),
  /// Scale up from a starting factor while fading.
  ScaleIn(f32),
}

/// Declarative animation applied when a widget first appears.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnimationSpec {
  /// Animation duration in milliseconds.
  pub duration_ms: u32,
  /// Delay before the animation starts in milliseconds.
  pub delay_ms: u32,
  /// Easing curve.
  pub easing: Easing,
  /// Animation kind.
  pub kind: AnimationKind,
}

impl AnimationSpec {
  /// Fade-in animation.
  pub fn fade_in(duration_ms: u32) -> Self {
    Self {
      duration_ms,
      delay_ms: 0,
      easing: Easing::EaseOutCubic,
      kind: AnimationKind::FadeIn,
    }
  }

  /// Slide and fade in horizontally from `offset` logical pixels.
  pub fn slide_in_x(offset: f32, duration_ms: u32) -> Self {
    Self {
      kind: AnimationKind::SlideInX(offset),
      ..Self::fade_in(duration_ms)
    }
  }

  /// Slide and fade in vertically from `offset` logical pixels.
  pub fn slide_in_y(offset: f32, duration_ms: u32) -> Self {
    Self {
      kind: AnimationKind::SlideInY(offset),
      ..Self::fade_in(duration_ms)
    }
  }

  /// Scale and fade in from `from` factor.
  pub fn scale_in(from: f32, duration_ms: u32) -> Self {
    Self {
      kind: AnimationKind::ScaleIn(from),
      ..Self::fade_in(duration_ms)
    }
  }

  /// Sets a delay in milliseconds.
  pub fn delay(mut self, delay_ms: u32) -> Self {
    self.delay_ms = delay_ms;
    self
  }

  /// Sets the easing curve.
  pub fn easing(mut self, easing: Easing) -> Self {
    self.easing = easing;
    self
  }
}

/// An entry of a context menu attached to a widget.
#[derive(Clone)]
pub struct ContextMenuItem {
  /// Label shown in the menu.
  pub label: String,
  /// Whether the item can be activated.
  pub enabled: bool,
  /// Optional checked state. When set, a check indicator is drawn when true.
  pub checked: Option<bool>,
  /// Whether this entry is a horizontal separator instead of an item.
  pub separator: bool,
  pub(crate) action: Action,
}

impl ContextMenuItem {
  /// Creates an enabled menu item.
  pub fn new(label: impl Into<String>, action: impl FnMut() + Send + 'static) -> Self {
    Self {
      label: label.into(),
      enabled: true,
      checked: None,
      separator: false,
      action: Arc::new(Mutex::new(Box::new(action))),
    }
  }

  /// Creates a horizontal separator entry.
  pub fn separator() -> Self {
    Self {
      label: String::new(),
      enabled: false,
      checked: None,
      separator: true,
      action: Arc::new(Mutex::new(Box::new(|| {}))),
    }
  }

  /// Enables or disables the item.
  pub fn enabled(mut self, enabled: bool) -> Self {
    self.enabled = enabled;
    self
  }

  /// Marks the item as a checkable entry with the given state.
  pub fn checked(mut self, checked: bool) -> Self {
    self.checked = Some(checked);
    self
  }
}

impl std::fmt::Debug for ContextMenuItem {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("ContextMenuItem")
      .field("label", &self.label)
      .field("enabled", &self.enabled)
      .field("checked", &self.checked)
      .field("separator", &self.separator)
      .finish()
  }
}

/// Style of a layout container, configured with builder methods.
#[derive(Clone, Debug)]
pub struct ContainerStyle {
  /// Direction children are stacked in.
  pub direction: FlexDirection,
  /// Gap between children.
  pub gap: f32,
  /// Inner padding.
  pub padding: Padding,
  /// Cross-axis alignment of children.
  pub align_items: AlignItems,
  /// Main-axis distribution of children.
  pub justify_content: JustifyContent,
  /// Wrap children onto multiple lines (rows only).
  pub wrap: bool,
  /// Background fill.
  pub background: Option<Color>,
  /// Optional linear gradient background: (start, end, vertical).
  pub gradient: Option<(Color, Color, bool)>,
  /// Stacking order among siblings (higher paints on top).
  pub z_index: i32,
  /// Height as a percentage (0..=100) of the parent's inner height when definite.
  pub height_percent: Option<f32>,
  /// Border color.
  pub border_color: Option<Color>,
  /// Border width.
  pub border_width: f32,
  /// Corner radius.
  pub radius: f32,
  /// Explicit width in logical pixels.
  pub width: Option<f32>,
  /// Width as a percentage (0..=100) of the parent's inner width.
  pub width_percent: Option<f32>,
  /// Explicit height in logical pixels.
  pub height: Option<f32>,
  /// Minimum width in logical pixels.
  pub min_width: Option<f32>,
  /// Maximum width in logical pixels.
  pub max_width: Option<f32>,
  /// Minimum height in logical pixels.
  pub min_height: Option<f32>,
  /// Maximum height in logical pixels.
  pub max_height: Option<f32>,
  /// Absolute position (x, y) relative to the parent content box; removes the
  /// node from the layout flow.
  pub absolute: Option<(f32, f32)>,
  /// Flex-grow factor inside a `row` or `column`.
  pub grow: f32,
  /// Whether to draw a drop shadow (panels and dropdown popups).
  pub shadow: bool,
  /// Whether the container clips its children (scroll containers always clip).
  pub clip: bool,
  /// Opacity multiplier.
  pub opacity: f32,
}

impl Default for ContainerStyle {
  fn default() -> Self {
    Self {
      direction: FlexDirection::Column,
      gap: 8.0,
      padding: Padding::default(),
      align_items: AlignItems::Stretch,
      justify_content: JustifyContent::Start,
      wrap: false,
      background: None,
      gradient: None,
      z_index: 0,
      height_percent: None,
      border_color: None,
      border_width: 0.0,
      radius: 0.0,
      width: None,
      width_percent: None,
      height: None,
      min_width: None,
      max_width: None,
      min_height: None,
      max_height: None,
      absolute: None,
      grow: 0.0,
      shadow: false,
      clip: false,
      opacity: 1.0,
    }
  }
}

impl ContainerStyle {
  /// Creates a column style with default spacing.
  pub fn new() -> Self {
    Self::default()
  }

  /// Sets the flex direction.
  pub fn direction(mut self, direction: FlexDirection) -> Self {
    self.direction = direction;
    self
  }

  /// Sets the gap between children.
  pub fn gap(mut self, gap: f32) -> Self {
    self.gap = gap;
    self
  }

  /// Sets a uniform inner padding.
  pub fn padding(mut self, padding: f32) -> Self {
    self.padding = Padding::all(padding);
    self
  }

  /// Sets horizontal and vertical padding.
  pub fn padding_xy(mut self, x: f32, y: f32) -> Self {
    self.padding = Padding::xy(x, y);
    self
  }

  /// Sets padding for each side.
  pub fn padding_each(mut self, left: f32, top: f32, right: f32, bottom: f32) -> Self {
    self.padding = Padding::new(left, top, right, bottom);
    self
  }

  /// Sets cross-axis alignment.
  pub fn align(mut self, align: AlignItems) -> Self {
    self.align_items = align;
    self
  }

  /// Sets main-axis distribution.
  pub fn justify(mut self, justify: JustifyContent) -> Self {
    self.justify_content = justify;
    self
  }

  /// Enables or disables wrapping for rows.
  pub fn wrap(mut self, wrap: bool) -> Self {
    self.wrap = wrap;
    self
  }

  /// Sets the background color.
  pub fn background(mut self, color: Color) -> Self {
    self.background = Some(color);
    self
  }

  /// Sets border color and width.
  pub fn border(mut self, width: f32, color: Color) -> Self {
    self.border_width = width;
    self.border_color = Some(color);
    self
  }

  /// Sets the corner radius.
  pub fn radius(mut self, radius: f32) -> Self {
    self.radius = radius;
    self
  }

  /// Sets an explicit width.
  pub fn width(mut self, width: f32) -> Self {
    self.width = Some(width);
    self
  }

  /// Sets an explicit height.
  pub fn height(mut self, height: f32) -> Self {
    self.height = Some(height);
    self
  }

  /// Sets a linear gradient background.
  pub fn gradient(mut self, start: Color, end: Color, vertical: bool) -> Self {
    self.gradient = Some((start, end, vertical));
    self
  }

  /// Sets the stacking order among siblings (higher paints on top).
  pub fn z_index(mut self, z_index: i32) -> Self {
    self.z_index = z_index;
    self
  }

  /// Sets the height as a percentage of the parent's inner height (when the
  /// parent has a definite height, e.g. a row, grid cell or sized container).
  pub fn height_percent(mut self, percent: f32) -> Self {
    self.height_percent = Some(percent.clamp(0.0, 100.0));
    self
  }

  /// Sets the flex-grow factor.
  pub fn grow(mut self, factor: f32) -> Self {
    self.grow = factor;
    self
  }

  /// Sets the width as a percentage of the parent's inner width.
  pub fn width_percent(mut self, percent: f32) -> Self {
    self.width_percent = Some(percent.clamp(0.0, 100.0));
    self
  }

  /// Sets the minimum width.
  pub fn min_width(mut self, width: f32) -> Self {
    self.min_width = Some(width);
    self
  }

  /// Sets the maximum width.
  pub fn max_width(mut self, width: f32) -> Self {
    self.max_width = Some(width);
    self
  }

  /// Sets the minimum height.
  pub fn min_height(mut self, height: f32) -> Self {
    self.min_height = Some(height);
    self
  }

  /// Sets the maximum height.
  pub fn max_height(mut self, height: f32) -> Self {
    self.max_height = Some(height);
    self
  }

  /// Positions the node absolutely inside its parent content box.
  pub fn absolute(mut self, x: f32, y: f32) -> Self {
    self.absolute = Some((x, y));
    self
  }

  /// Enables or disables the drop shadow.
  pub fn shadow(mut self, shadow: bool) -> Self {
    self.shadow = shadow;
    self
  }

  /// Sets whether children are clipped to the container bounds.
  pub fn clip(mut self, clip: bool) -> Self {
    self.clip = clip;
    self
  }

  /// Sets the opacity multiplier.
  pub fn opacity(mut self, opacity: f32) -> Self {
    self.opacity = opacity.clamp(0.0, 1.0);
    self
  }
}

/// Internal resolved style of a node.
#[derive(Clone, Debug)]
pub(crate) struct NodeStyle {
  pub background: Option<Color>,
  pub gradient: Option<(Color, Color, bool)>,
  pub z_index: i32,
  pub height_percent: Option<f32>,
  pub border_color: Option<Color>,
  pub border_width: f32,
  pub radius: f32,
  pub padding: Padding,
  pub gap: f32,
  pub direction: FlexDirection,
  pub align_items: AlignItems,
  pub justify_content: JustifyContent,
  pub wrap: bool,
  pub width: Option<f32>,
  pub width_percent: Option<f32>,
  pub height: Option<f32>,
  pub min_width: Option<f32>,
  pub max_width: Option<f32>,
  pub min_height: Option<f32>,
  pub max_height: Option<f32>,
  pub absolute: Option<(f32, f32)>,
  pub grow: f32,
  pub shadow: bool,
  pub clip: bool,
  pub opacity: f32,
  /// Optional alignment override as a child of a flex container.
  pub align_self: Option<AlignItems>,
}

impl Default for NodeStyle {
  fn default() -> Self {
    Self {
      background: None,
      gradient: None,
      z_index: 0,
      height_percent: None,
      border_color: None,
      border_width: 0.0,
      radius: 0.0,
      padding: Padding::default(),
      gap: 0.0,
      direction: FlexDirection::Column,
      align_items: AlignItems::Stretch,
      justify_content: JustifyContent::Start,
      wrap: false,
      width: None,
      width_percent: None,
      height: None,
      min_width: None,
      max_width: None,
      min_height: None,
      max_height: None,
      absolute: None,
      grow: 0.0,
      shadow: false,
      clip: false,
      opacity: 1.0,
      align_self: None,
    }
  }
}

impl NodeStyle {
  pub(crate) fn from_container(style: &ContainerStyle) -> Self {
    Self {
      background: style.background,
      gradient: style.gradient,
      z_index: style.z_index,
      height_percent: style.height_percent,
      border_color: style.border_color,
      border_width: style.border_width,
      radius: style.radius,
      padding: style.padding,
      gap: style.gap,
      direction: style.direction,
      align_items: style.align_items,
      justify_content: style.justify_content,
      wrap: style.wrap,
      width: style.width,
      width_percent: style.width_percent,
      height: style.height,
      min_width: style.min_width,
      max_width: style.max_width,
      min_height: style.min_height,
      max_height: style.max_height,
      absolute: style.absolute,
      grow: style.grow,
      shadow: style.shadow,
      clip: style.clip,
      opacity: style.opacity,
      align_self: None,
    }
  }
}

/// Describes the widget rendered by a node.
pub(crate) enum WidgetKind {
  Column,
  Grid {
    columns: usize,
    /// Optional relative column width weights (e.g. [1.0, 2.0]).
    weights: Option<Vec<f32>>,
  },
  Panel,
  Scroll {
    max_height: Option<f32>,
  },
  Spacer {
    width: f32,
    height: f32,
  },
  Separator,
  Label {
    text: String,
    size: f32,
    weight: FontWeight,
    color: Option<Color>,
    align: TextAlign,
    wrap: bool,
  },
  Button {
    label: String,
    kind: ButtonKind,
    enabled: bool,
    on_click: Option<Action>,
  },
  TextInput {
    bound: String,
    placeholder: String,
    on_change: Option<StringAction>,
    on_submit: Option<Action>,
    masked: bool,
  },
  TextArea {
    bound: String,
    placeholder: String,
    rows: usize,
    on_change: Option<StringAction>,
  },
  Checkbox {
    label: String,
    bound: bool,
    on_change: Option<BoolAction>,
  },
  Radio {
    group: String,
    label: String,
    bound_selected: bool,
    on_change: Option<BoolAction>,
  },
  Dropdown {
    options: Vec<String>,
    bound_selected: usize,
    on_change: Option<IndexAction>,
  },
  Image {
    source: ImageSource,
    width: f32,
    height: f32,
    fit: ImageFit,
  },
  Icon {
    icon: Icon,
    size: f32,
    color: Option<Color>,
  },
  Switch {
    label: String,
    bound: bool,
    on_change: Option<BoolAction>,
  },
  Slider {
    bound: f32,
    min: f32,
    max: f32,
    step: f32,
    on_change: Option<FloatAction>,
  },
  Progress {
    value: f32,
  },
  Tabs {
    tabs: Vec<String>,
    bound_selected: usize,
    on_change: Option<IndexAction>,
  },
  Collapsible {
    title: String,
    bound_open: bool,
    on_toggle: Option<BoolAction>,
  },
  Spinner {
    size: f32,
  },
}

impl std::fmt::Debug for WidgetKind {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match self {
      Self::Column => write!(f, "Column"),
      Self::Grid { columns, weights } => f
        .debug_struct("Grid")
        .field("columns", columns)
        .field("weights", weights)
        .finish(),
      Self::Panel => write!(f, "Panel"),
      Self::Scroll { max_height } => f
        .debug_struct("Scroll")
        .field("max_height", max_height)
        .finish(),
      Self::Spacer { width, height } => f
        .debug_struct("Spacer")
        .field("width", width)
        .field("height", height)
        .finish(),
      Self::Separator => write!(f, "Separator"),
      Self::Label {
        text, size, weight, ..
      } => f
        .debug_struct("Label")
        .field("text", text)
        .field("size", size)
        .field("weight", weight)
        .finish(),
      Self::Button {
        label,
        kind,
        enabled,
        ..
      } => f
        .debug_struct("Button")
        .field("label", label)
        .field("kind", kind)
        .field("enabled", enabled)
        .finish(),
      Self::TextInput {
        bound,
        placeholder,
        masked,
        ..
      } => f
        .debug_struct("TextInput")
        .field("bound", bound)
        .field("placeholder", placeholder)
        .field("masked", masked)
        .finish(),
      Self::TextArea {
        bound,
        placeholder,
        rows,
        ..
      } => f
        .debug_struct("TextArea")
        .field("bound", bound)
        .field("placeholder", placeholder)
        .field("rows", rows)
        .finish(),
      Self::Checkbox { label, bound, .. } => f
        .debug_struct("Checkbox")
        .field("label", label)
        .field("bound", bound)
        .finish(),
      Self::Radio {
        group,
        label,
        bound_selected,
        ..
      } => f
        .debug_struct("Radio")
        .field("group", group)
        .field("label", label)
        .field("bound_selected", bound_selected)
        .finish(),
      Self::Dropdown {
        options,
        bound_selected,
        ..
      } => f
        .debug_struct("Dropdown")
        .field("options", options)
        .field("bound_selected", bound_selected)
        .finish(),
      Self::Image {
        source,
        width,
        height,
        fit,
      } => f
        .debug_struct("Image")
        .field("source", source)
        .field("width", width)
        .field("height", height)
        .field("fit", fit)
        .finish(),
      Self::Icon { icon, size, .. } => f
        .debug_struct("Icon")
        .field("icon", icon)
        .field("size", size)
        .finish(),
      Self::Switch { label, bound, .. } => f
        .debug_struct("Switch")
        .field("label", label)
        .field("bound", bound)
        .finish(),
      Self::Slider {
        bound,
        min,
        max,
        step,
        ..
      } => f
        .debug_struct("Slider")
        .field("bound", bound)
        .field("min", min)
        .field("max", max)
        .field("step", step)
        .finish(),
      Self::Progress { value } => f.debug_struct("Progress").field("value", value).finish(),
      Self::Tabs {
        tabs,
        bound_selected,
        ..
      } => f
        .debug_struct("Tabs")
        .field("tabs", tabs)
        .field("bound_selected", bound_selected)
        .finish(),
      Self::Collapsible {
        title, bound_open, ..
      } => f
        .debug_struct("Collapsible")
        .field("title", title)
        .field("bound_open", bound_open)
        .finish(),
      Self::Spinner { size } => f.debug_struct("Spinner").field("size", size).finish(),
    }
  }
}

/// Computed layout information of a node.
#[derive(Clone, Debug, Default)]
pub(crate) struct NodeLayout {
  /// Absolute rectangle in logical pixels.
  pub rect: Rect,
  /// Wrapped text lines for labels and buttons (logical content).
  pub lines: Vec<String>,
  /// Content size of scroll containers (logical).
  pub content_width: f32,
  pub content_height: f32,
  /// Width available for text inside this node.
  pub text_width: f32,
}

/// A node of the retained UI tree.
pub(crate) struct Node {
  pub id: WidgetId,
  pub kind: WidgetKind,
  pub style: NodeStyle,
  pub layout: NodeLayout,
  pub children: Vec<Node>,
  pub tooltip: Option<String>,
  pub context_menu: Option<Vec<ContextMenuItem>>,
  pub animation: Option<AnimationSpec>,
  /// Key for debugging and stable ids.
  pub key: Option<String>,
  /// Font family used for text rendered by this node (None = default font).
  pub font: Option<String>,
  /// Whether this node accepts pointer interaction.
  pub interactive: bool,
}

impl std::fmt::Debug for Node {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("Node")
      .field("id", &self.id)
      .field("kind", &self.kind)
      .field("rect", &self.layout.rect)
      .field("children", &self.children.len())
      .finish()
  }
}

impl Node {
  pub(crate) fn new(id: WidgetId, kind: WidgetKind, style: NodeStyle) -> Self {
    let interactive = matches!(
      kind,
      WidgetKind::Button { .. }
        | WidgetKind::TextInput { .. }
        | WidgetKind::TextArea { .. }
        | WidgetKind::Checkbox { .. }
        | WidgetKind::Radio { .. }
        | WidgetKind::Dropdown { .. }
        | WidgetKind::Scroll { .. }
        | WidgetKind::Switch { .. }
        | WidgetKind::Slider { .. }
        | WidgetKind::Tabs { .. }
        | WidgetKind::Collapsible { .. }
    );
    Self {
      id,
      kind,
      style,
      layout: NodeLayout::default(),
      children: Vec::new(),
      tooltip: None,
      context_menu: None,
      animation: None,
      key: None,
      font: None,
      interactive,
    }
  }
}

impl WidgetKind {
  pub(crate) fn is_focusable(&self) -> bool {
    matches!(
      self,
      Self::TextInput { .. }
        | Self::TextArea { .. }
        | Self::Button { .. }
        | Self::Checkbox { .. }
        | Self::Radio { .. }
        | Self::Dropdown { .. }
        | Self::Switch { .. }
        | Self::Slider { .. }
        | Self::Tabs { .. }
        | Self::Collapsible { .. }
    )
  }
}
