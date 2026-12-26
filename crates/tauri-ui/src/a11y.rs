// Copyright 2019-2024 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! Semantic accessibility tree generation and optional AccessKit adapter.

use crate::{
  geometry::Rect,
  ui::Ui,
  widget::{Node, WidgetId, WidgetKind},
};

/// Semantic role of an accessibility node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccessibilityRole {
  /// Generic container.
  Generic,
  /// Group / column / panel.
  Group,
  /// Grid container.
  Grid,
  /// Scrollable area.
  ScrollArea,
  /// Push button.
  Button,
  /// Checkbox.
  Checkbox,
  /// Radio button.
  Radio,
  /// Toggle switch.
  Switch,
  /// Slider.
  Slider,
  /// Progress indicator / spinner.
  ProgressBar,
  /// Single-line text input.
  TextInput,
  /// Multi-line text input.
  TextArea,
  /// Text label.
  Label,
  /// Heading label.
  Heading,
  /// Image / icon.
  Image,
  /// Combo box / dropdown.
  ComboBox,
  /// Tab list.
  TabList,
  /// Tab bar / collapsible section header.
  Tab,
  /// Disclosure / collapsible section.
  Disclosure,
  /// Modal dialog.
  Dialog,
  /// In-window menu bar.
  MenuBar,
  /// Menu item.
  MenuItem,
  /// Table.
  Table,
  /// Tree view.
  Tree,
  /// Virtualized list.
  List,
  /// Rich text paragraph.
  RichText,
  /// Custom widget.
  Custom,
  /// Horizontal separator.
  Separator,
  /// Tooltip.
  Tooltip,
  /// Toast notification.
  Toast,
}

/// A node of the semantic accessibility tree.
#[derive(Clone, Debug, PartialEq)]
pub struct AccessibilityNode {
  /// Source widget id (or a synthetic id for the root/dialog).
  pub id: WidgetId,
  /// Semantic role.
  pub role: AccessibilityRole,
  /// Human readable label / name.
  pub label: String,
  /// Current value (text, selected option, numeric value, ...).
  pub value: Option<String>,
  /// Additional description (e.g. tooltip text).
  pub description: Option<String>,
  /// Bounds in logical pixels.
  pub bounds: Rect,
  /// Whether the widget currently has keyboard focus.
  pub focused: bool,
  /// Whether the widget is disabled.
  pub disabled: bool,
  /// Checked state for checkboxes/switches/checkable menu items.
  pub checked: Option<bool>,
  /// Selected state.
  pub selected: bool,
  /// Expanded state for comboboxes/trees/disclosures.
  pub expanded: Option<bool>,
  /// Numeric value for sliders/progress bars.
  pub numeric_value: Option<f64>,
  /// Child nodes.
  pub children: Vec<AccessibilityNode>,
}

fn state_bool(ui: &Ui, id: WidgetId) -> Option<bool> {
  ui.state(id).map(|s| s.checked)
}

#[allow(unused_assignments)]
fn build_node(node: &Node, ui: &Ui) -> AccessibilityNode {
  let state = ui.state(node.id);
  let mut role = AccessibilityRole::Generic;
  let mut label = String::new();
  let mut value = None;
  let mut disabled = false;
  let mut checked = None;
  let mut selected = state.map(|s| s.selected).unwrap_or(false);
  let mut expanded = None;
  let mut numeric_value = None;
  match &node.kind {
    WidgetKind::Column | WidgetKind::Panel => role = AccessibilityRole::Group,
    WidgetKind::Grid { .. } => role = AccessibilityRole::Grid,
    WidgetKind::Scroll { .. } => role = AccessibilityRole::ScrollArea,
    WidgetKind::Spacer { .. } => role = AccessibilityRole::Generic,
    WidgetKind::Separator => role = AccessibilityRole::Separator,
    WidgetKind::Label { text, size, .. } => {
      role = if *size >= 20.0 {
        AccessibilityRole::Heading
      } else {
        AccessibilityRole::Label
      };
      label = text.clone();
    }
    WidgetKind::Button {
      label: text,
      enabled,
      ..
    } => {
      role = AccessibilityRole::Button;
      label = text.clone();
      disabled = !*enabled;
    }
    WidgetKind::TextInput {
      placeholder,
      masked,
      ..
    } => {
      role = AccessibilityRole::TextInput;
      label = placeholder.clone();
      if let Some(st) = state {
        value = Some(if *masked {
          "•".repeat(st.text.chars().count())
        } else {
          st.text.clone()
        });
      }
    }
    WidgetKind::TextArea { placeholder, .. } => {
      role = AccessibilityRole::TextArea;
      label = placeholder.clone();
      if let Some(st) = state {
        value = Some(st.text.clone());
      }
    }
    WidgetKind::Checkbox { label: text, .. } => {
      role = AccessibilityRole::Checkbox;
      label = text.clone();
      checked = Some(state_bool(ui, node.id).unwrap_or(false));
    }
    WidgetKind::Radio { label: text, .. } => {
      role = AccessibilityRole::Radio;
      label = text.clone();
      checked = Some(state.map(|s| s.selected).unwrap_or(false));
      selected = state.map(|s| s.selected).unwrap_or(false);
    }
    WidgetKind::Dropdown { options, .. } => {
      role = AccessibilityRole::ComboBox;
      label = "Dropdown".to_string();
      let index = state.map(|s| s.index).unwrap_or(0);
      value = options.get(index).cloned();
      expanded = Some(state.map(|s| s.dropdown_open).unwrap_or(false));
    }
    WidgetKind::Image { .. } => {
      role = AccessibilityRole::Image;
      label = "Image".to_string();
    }
    WidgetKind::Icon { .. } => {
      role = AccessibilityRole::Image;
      label = "Icon".to_string();
    }
    WidgetKind::Switch { label: text, .. } => {
      role = AccessibilityRole::Switch;
      label = text.clone();
      checked = Some(state_bool(ui, node.id).unwrap_or(false));
    }
    WidgetKind::Slider { min, max, step, .. } => {
      role = AccessibilityRole::Slider;
      label = "Slider".to_string();
      let val = state.map(|s| s.slider_value).unwrap_or_else(|| *min);
      numeric_value = Some(val as f64);
      value = Some(format!("{val:.2} ({min:.2}..{max:.2}, step {step:.2})"));
    }
    WidgetKind::Progress { value: v } => {
      role = AccessibilityRole::ProgressBar;
      label = "Progress".to_string();
      numeric_value = Some(*v as f64);
      value = Some(format!("{:.0}%", v * 100.0));
    }
    WidgetKind::Tabs { tabs, .. } => {
      role = AccessibilityRole::TabList;
      label = "Tabs".to_string();
      let idx = state.map(|s| s.index).unwrap_or(0);
      value = tabs.get(idx).cloned();
      expanded = None;
    }
    WidgetKind::Collapsible { title, .. } => {
      role = AccessibilityRole::Disclosure;
      label = title.clone();
      expanded = Some(state.map(|s| s.open).unwrap_or(false));
    }
    WidgetKind::Spinner { .. } => {
      role = AccessibilityRole::ProgressBar;
      label = "Loading".to_string();
    }
    WidgetKind::Table { columns, rows, .. } => {
      role = AccessibilityRole::Table;
      label = "Table".to_string();
      value = Some(format!("{} columns, {} rows", columns.len(), rows.len()));
      let idx = state.map(|s| s.index).unwrap_or(usize::MAX);
      selected = idx < rows.len();
    }
    WidgetKind::TreeView { nodes, .. } => {
      role = AccessibilityRole::Tree;
      label = "Tree".to_string();
      value = Some(format!("{} top-level nodes", nodes.len()));
    }
    WidgetKind::VirtualList { count, .. } => {
      role = AccessibilityRole::List;
      label = "List".to_string();
      value = Some(format!("{count} items"));
    }
    WidgetKind::MenuBar { menus } => {
      role = AccessibilityRole::MenuBar;
      label = "Menu bar".to_string();
      value = Some(format!("{} menus", menus.len()));
    }
    WidgetKind::RichText { spans, .. } => {
      role = AccessibilityRole::RichText;
      label = spans.iter().map(|s| s.text.as_str()).collect();
    }
    WidgetKind::Custom { .. } => {
      role = AccessibilityRole::Custom;
      label = "Custom widget".to_string();
    }
  }
  if label.is_empty() {
    label = format!("{role:?}");
  }
  let focused = ui.focused == Some(node.id);
  let description = node.tooltip.clone().or_else(|| {
    node
      .context_menu
      .as_ref()
      .map(|items| format!("Context menu with {} entries", items.len()))
  });
  let children = node.children.iter().map(|c| build_node(c, ui)).collect();
  AccessibilityNode {
    id: node.id,
    role,
    label,
    value,
    description,
    bounds: node.layout.rect,
    focused,
    disabled,
    checked,
    selected,
    expanded,
    numeric_value,
    children,
  }
}

impl Ui {
  /// Builds a semantic accessibility tree from the current widget tree.
  ///
  /// The tree includes roles, labels, values, bounds, focus/disabled/checked
  /// states and (when a modal is open) a dialog root containing the modal
  /// panel. It can be consumed by platform accessibility adapters or mapped
  /// to AccessKit via [`Ui::accesskit_tree_update`].
  pub fn accessibility_tree(&self) -> Vec<AccessibilityNode> {
    let mut children = Vec::new();
    if let Some(modal) = &self.modal {
      let mut dialog = build_node(&modal.panel, self);
      dialog.role = AccessibilityRole::Dialog;
      dialog.label = "Dialog".to_string();
      dialog.bounds = modal.rect;
      children.push(dialog);
    } else {
      children.extend(self.root.iter().map(|n| build_node(n, self)));
    }
    vec![AccessibilityNode {
      id: u64::MAX,
      role: AccessibilityRole::Generic,
      label: self
        .title()
        .map(str::to_string)
        .unwrap_or_else(|| "Window".to_string()),
      value: None,
      description: None,
      bounds: crate::geometry::Rect::new(
        0.0,
        0.0,
        self.viewport.0 as f32 / self.scale.max(0.1) as f32,
        self.viewport.1 as f32 / self.scale.max(0.1) as f32,
      ),
      focused: false,
      disabled: false,
      checked: None,
      selected: false,
      expanded: None,
      numeric_value: None,
      children,
    }]
  }

  /// Converts the semantic accessibility tree into an AccessKit tree update
  /// that a platform adapter (e.g. `accesskit_winit`) can submit to the OS.
  #[cfg(feature = "accesskit")]
  pub fn accesskit_tree_update(&self) -> accesskit::TreeUpdate {
    fn to_accesskit_role(role: AccessibilityRole) -> accesskit::Role {
      use accesskit::Role;
      match role {
        AccessibilityRole::Generic => Role::GenericContainer,
        AccessibilityRole::Group => Role::Group,
        AccessibilityRole::Grid => Role::Grid,
        AccessibilityRole::ScrollArea => Role::ScrollView,
        AccessibilityRole::Button => Role::Button,
        AccessibilityRole::Checkbox => Role::CheckBox,
        AccessibilityRole::Radio => Role::RadioButton,
        AccessibilityRole::Switch => Role::Switch,
        AccessibilityRole::Slider => Role::Slider,
        AccessibilityRole::ProgressBar => Role::ProgressIndicator,
        AccessibilityRole::TextInput => Role::TextInput,
        AccessibilityRole::TextArea => Role::MultilineTextInput,
        AccessibilityRole::Label => Role::Label,
        AccessibilityRole::Heading => Role::Heading,
        AccessibilityRole::Image => Role::Image,
        AccessibilityRole::ComboBox => Role::ComboBox,
        AccessibilityRole::TabList => Role::TabList,
        AccessibilityRole::Tab => Role::Tab,
        AccessibilityRole::Disclosure => Role::DisclosureTriangle,
        AccessibilityRole::Dialog => Role::Dialog,
        AccessibilityRole::MenuBar => Role::MenuBar,
        AccessibilityRole::MenuItem => Role::MenuItem,
        AccessibilityRole::Table => Role::Table,
        AccessibilityRole::Tree => Role::Tree,
        AccessibilityRole::List => Role::List,
        AccessibilityRole::RichText => Role::Paragraph,
        AccessibilityRole::Custom => Role::Canvas,
        AccessibilityRole::Separator => Role::Splitter,
        AccessibilityRole::Tooltip => Role::Tooltip,
        AccessibilityRole::Toast => Role::Alert,
      }
    }

    fn convert(node: &AccessibilityNode, out: &mut Vec<(accesskit::NodeId, accesskit::Node)>) {
      let id = accesskit::NodeId(node.id);
      let mut ak = accesskit::Node::new(to_accesskit_role(node.role));
      ak.set_label(node.label.clone());
      if let Some(value) = &node.value {
        ak.set_value(value.clone());
      }
      if let Some(desc) = &node.description {
        ak.set_description(desc.clone());
      }
      ak.set_bounds(accesskit::Rect {
        x0: node.bounds.x as f64,
        y0: node.bounds.y as f64,
        x1: node.bounds.right() as f64,
        y1: node.bounds.bottom() as f64,
      });
      if node.disabled {
        ak.set_disabled();
      }
      if let Some(checked) = node.checked {
        ak.set_toggled(if checked {
          accesskit::Toggled::True
        } else {
          accesskit::Toggled::False
        });
      }
      if node.selected {
        ak.set_selected(true);
      }
      if let Some(expanded) = node.expanded {
        ak.set_expanded(expanded);
      }
      if let Some(numeric) = node.numeric_value {
        ak.set_numeric_value(numeric);
      }
      ak.set_children(
        node
          .children
          .iter()
          .map(|c| accesskit::NodeId(c.id))
          .collect::<Vec<_>>(),
      );
      out.push((id, ak));
      for child in &node.children {
        convert(child, out);
      }
    }

    let tree = self.accessibility_tree();
    let mut nodes = Vec::new();
    for root in &tree {
      convert(root, &mut nodes);
    }
    let root_id = accesskit::NodeId(tree[0].id);
    let focus = self.focused.map(accesskit::NodeId).unwrap_or(root_id);
    let mut tree_info = accesskit::TreeInfo::new(root_id);
    tree_info.toolkit_name = Some("tauri-ui".to_string());
    tree_info.toolkit_version = Some(env!("CARGO_PKG_VERSION").to_string());
    accesskit::TreeUpdate {
      nodes,
      tree: Some(tree_info),
      tree_id: accesskit::TreeId::ROOT,
      focus,
    }
  }
}

impl AccessibilityNode {
  /// Finds a node by widget id anywhere in the tree.
  pub fn find(&self, id: WidgetId) -> Option<&AccessibilityNode> {
    if self.id == id {
      return Some(self);
    }
    for child in &self.children {
      if let Some(found) = child.find(id) {
        return Some(found);
      }
    }
    None
  }

  /// Flattens the tree into depth-first order.
  pub fn flatten(&self) -> Vec<&AccessibilityNode> {
    let mut out = Vec::new();
    fn walk<'a>(node: &'a AccessibilityNode, out: &mut Vec<&'a AccessibilityNode>) {
      out.push(node);
      for child in &node.children {
        walk(child, out);
      }
    }
    walk(self, &mut out);
    out
  }
}
