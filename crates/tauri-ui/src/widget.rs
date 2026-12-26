// Copyright 2019-2024 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

/// Flattened visible row of a tree view.
#[derive(Clone, Debug)]
pub(crate) struct TreeRow {
  pub path: String,
  pub id: String,
  pub label: String,
  pub depth: usize,
  pub has_children: bool,
  pub expanded: bool,
}

/// Flattens a tree according to the set of expanded paths.
pub(crate) fn flatten_tree(
  nodes: &[TreeNode],
  open_paths: &[String],
  prefix: &str,
  depth: usize,
  out: &mut Vec<TreeRow>,
) {
  for (index, node) in nodes.iter().enumerate() {
    let path = if prefix.is_empty() {
      format!("{index}")
    } else {
      format!("{prefix}/{index}")
    };
    let default_expanded = node.expanded;
    let expanded = if open_paths.iter().any(|p| p == &path) {
      true
    } else if open_paths.iter().any(|p| p == &format!("!{path}")) {
      false
    } else {
      default_expanded
    };
    let has_children = !node.children.is_empty();
    out.push(TreeRow {
      path: path.clone(),
      id: node.id.clone(),
      label: node.label.clone(),
      depth,
      has_children,
      expanded,
    });
    if has_children && expanded {
      flatten_tree(&node.children, open_paths, &path, depth + 1, out);
    }
  }
}

// Widget descriptions, styles and public configuration types.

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

pub(crate) const MENUBAR_H: f32 = 30.0;
pub(crate) const TABLE_HEADER_H: f32 = 32.0;
pub(crate) const TABLE_ROW_H: f32 = 30.0;
pub(crate) const TREE_ROW_H: f32 = 26.0;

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

/// A grid track size, loosely modelled after CSS grid track syntax.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TrackSize {
  /// Fixed size in logical pixels (\`px(120.0)\`).
  Px(f32),
  /// Fraction of the remaining space (\`fr(1.0)\`).
  Fr(f32),
  /// Percentage of the available inner width (\`percent(50.0)\`).
  Percent(f32),
}

impl TrackSize {
  /// Fixed track in logical pixels.
  pub fn px(value: f32) -> Self {
    Self::Px(value.max(0.0))
  }

  /// Fractional track sharing the remaining space.
  pub fn fr(value: f32) -> Self {
    Self::Fr(value.max(0.01))
  }

  /// Percentage track of the available width.
  pub fn percent(value: f32) -> Self {
    Self::Percent(value.clamp(0.0, 100.0))
  }
}

/// CSS-like shorthand for [\`TrackSize::Px\`].
pub fn px(value: f32) -> TrackSize {
  TrackSize::px(value)
}

/// CSS-like shorthand for [\`TrackSize::Fr\`].
pub fn fr(value: f32) -> TrackSize {
  TrackSize::fr(value)
}

/// CSS-like shorthand for [\`TrackSize::Percent\`].
pub fn percent(value: f32) -> TrackSize {
  TrackSize::percent(value)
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
  /// Nested submenu items shown to the right of this item when hovering it.
  pub submenu: Vec<ContextMenuItem>,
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
      submenu: Vec::new(),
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
      submenu: Vec::new(),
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

  /// Creates a submenu entry with nested items.
  pub fn submenu(label: impl Into<String>, items: Vec<ContextMenuItem>) -> Self {
    Self {
      label: label.into(),
      enabled: true,
      checked: None,
      separator: false,
      submenu: items,
      action: Arc::new(Mutex::new(Box::new(|| {}))),
    }
  }

  /// Attaches nested submenu items to this entry.
  pub fn with_submenu(mut self, items: Vec<ContextMenuItem>) -> Self {
    self.submenu = items;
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
      .field("submenu_len", &self.submenu.len())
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
  /// Backdrop blur radius in logical pixels (drawn behind the container).
  pub backdrop_blur: f32,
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
      backdrop_blur: 0.0,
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

  /// CSS-like `fr` shorthand for [`ContainerStyle::grow`].
  pub fn fr(mut self, factor: f32) -> Self {
    self.grow = factor;
    self
  }

  /// Enables a blurred backdrop behind the container (frosted glass effect).
  pub fn backdrop_blur(mut self, radius: f32) -> Self {
    self.backdrop_blur = radius.max(0.0);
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
  pub backdrop_blur: f32,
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
      backdrop_blur: 0.0,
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
      backdrop_blur: style.backdrop_blur,
      clip: style.clip,
      opacity: style.opacity,
      align_self: None,
    }
  }
}

/// Column description of a [\`Ui::table\`](crate::Ui::table).
#[derive(Clone, Debug)]
pub struct TableColumn {
  /// Header label.
  pub title: String,
  /// Optional fixed width in logical pixels; remaining width is shared.
  pub width: Option<f32>,
  /// Relative width weight when `width` is not set (default 1.0).
  pub weight: f32,
}

impl TableColumn {
  /// Creates a column with automatic width.
  pub fn new(title: impl Into<String>) -> Self {
    Self {
      title: title.into(),
      width: None,
      weight: 1.0,
    }
  }

  /// Sets a fixed column width.
  pub fn width(mut self, width: f32) -> Self {
    self.width = Some(width.max(0.0));
    self
  }

  /// Sets a relative width weight.
  pub fn weight(mut self, weight: f32) -> Self {
    self.weight = weight.max(0.01);
    self
  }
}

/// A node in a [\`Ui::tree_view\`](crate::Ui::tree_view).
#[derive(Clone, Debug, Default)]
pub struct TreeNode {
  /// Stable identifier reported by selection callbacks.
  pub id: String,
  /// Row label.
  pub label: String,
  /// Whether the node is expanded initially.
  pub expanded: bool,
  /// Nested children.
  pub children: Vec<TreeNode>,
}

impl TreeNode {
  /// Creates a tree node with the given id and label.
  pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
    Self {
      id: id.into(),
      label: label.into(),
      expanded: false,
      children: Vec::new(),
    }
  }

  /// Marks the node as expanded initially.
  pub fn expanded(mut self, expanded: bool) -> Self {
    self.expanded = expanded;
    self
  }

  /// Appends a child node.
  pub fn child(mut self, child: TreeNode) -> Self {
    self.children.push(child);
    self
  }
}

/// A menu in an in-window menu bar.
#[derive(Clone)]
pub struct MenuBarMenu {
  /// Title shown in the bar.
  pub title: String,
  /// Entries shown when the menu is opened.
  pub items: Vec<ContextMenuItem>,
}

impl MenuBarMenu {
  /// Creates a menu bar entry.
  pub fn new(title: impl Into<String>, items: Vec<ContextMenuItem>) -> Self {
    Self {
      title: title.into(),
      items,
    }
  }
}

impl std::fmt::Debug for MenuBarMenu {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("MenuBarMenu")
      .field("title", &self.title)
      .field("items", &self.items)
      .finish()
  }
}

/// A styled run of text inside a [\`Ui::rich_text\`](crate::Ui::rich_text) widget.
#[derive(Clone, Debug)]
pub struct TextSpan {
  /// Text content.
  pub text: String,
  /// Optional color override (defaults to the theme text color).
  pub color: Option<Color>,
  /// Font weight.
  pub weight: FontWeight,
  /// Optional font family override.
  pub font: Option<String>,
}

impl TextSpan {
  /// Creates a plain text span.
  pub fn new(text: impl Into<String>) -> Self {
    Self {
      text: text.into(),
      color: None,
      weight: FontWeight::Regular,
      font: None,
    }
  }

  /// Sets the span color.
  pub fn color(mut self, color: Color) -> Self {
    self.color = Some(color);
    self
  }

  /// Sets the span font weight.
  pub fn weight(mut self, weight: FontWeight) -> Self {
    self.weight = weight;
    self
  }

  /// Sets the span font family.
  pub fn font(mut self, font: impl Into<String>) -> Self {
    self.font = Some(font.into());
    self
  }
}

/// Callback used to obtain the label of a virtualized row.
pub type VirtualLabel = Arc<dyn Fn(usize) -> String + Send + Sync>;

/// Callback receiving a painter to draw a custom widget.
pub type CustomPaint = Arc<dyn Fn(&mut crate::render::Painter) + Send + Sync>;

/// Describes the widget rendered by a node.
pub(crate) enum WidgetKind {
  Column,
  Grid {
    columns: usize,
    /// Optional column track sizes (`fr`, `px`, `percent`).
    tracks: Option<Vec<TrackSize>>,
  },
  Table {
    columns: Vec<TableColumn>,
    rows: Vec<Vec<String>>,
    selected: Option<usize>,
    on_select: Option<IndexAction>,
  },
  TreeView {
    nodes: Vec<TreeNode>,
    selected: Option<String>,
    on_select: Option<StringAction>,
  },
  VirtualList {
    count: usize,
    item_height: f32,
    label: VirtualLabel,
    on_select: Option<IndexAction>,
  },
  MenuBar {
    menus: Vec<MenuBarMenu>,
  },
  RichText {
    spans: Vec<TextSpan>,
    wrap: bool,
  },
  Custom {
    paint: CustomPaint,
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
      Self::Grid { columns, tracks } => f
        .debug_struct("Grid")
        .field("columns", columns)
        .field("tracks", tracks)
        .finish(),
      Self::Table {
        columns,
        rows,
        selected,
        ..
      } => f
        .debug_struct("Table")
        .field("columns", &columns.len())
        .field("rows", &rows.len())
        .field("selected", selected)
        .finish(),
      Self::TreeView {
        nodes, selected, ..
      } => f
        .debug_struct("TreeView")
        .field("nodes", &nodes.len())
        .field("selected", selected)
        .finish(),
      Self::VirtualList {
        count, item_height, ..
      } => f
        .debug_struct("VirtualList")
        .field("count", count)
        .field("item_height", item_height)
        .finish(),
      Self::MenuBar { menus } => f
        .debug_struct("MenuBar")
        .field("menus", &menus.len())
        .finish(),
      Self::RichText { spans, wrap } => f
        .debug_struct("RichText")
        .field("spans", &spans.len())
        .field("wrap", wrap)
        .finish(),
      Self::Custom { .. } => write!(f, "Custom"),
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
  /// Styled runs per line for rich text widgets.
  pub styled_lines: Vec<Vec<TextSpan>>,
  /// Computed sub-rects (menu bar titles, table headers).
  pub item_rects: Vec<Rect>,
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
        | WidgetKind::Table {
          on_select: Some(_),
          ..
        }
        | WidgetKind::TreeView { .. }
        | WidgetKind::VirtualList { .. }
        | WidgetKind::MenuBar { .. }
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
        | Self::TreeView { .. }
        | Self::VirtualList { .. }
    )
  }
}
