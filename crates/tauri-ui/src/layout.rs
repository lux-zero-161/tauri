// Copyright 2019-2024 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! Flexbox-like layout engine. Layout is computed in node-local coordinates
//! and translated to absolute coordinates afterwards.

use std::collections::HashMap;

use crate::{
  font::FontStore,
  geometry::{AlignItems, FlexDirection, JustifyContent, Rect},
  ui::{NodeState, Ui},
  widget::{Node, WidgetId, WidgetKind},
};

pub(crate) struct LayoutCtx<'a> {
  pub fonts: &'a mut FontStore,
  pub scale: f32,
}

const SCROLLBAR_SPACE: f32 = 10.0;

impl Ui {
  pub(crate) fn layout_if_needed(&mut self) {
    if !self.dirty_layout {
      return;
    }
    self.dirty_layout = false;
    let scale = self.scale.max(0.1) as f32;
    let (w, h) = if self.viewport.0 == 0 || self.viewport.1 == 0 {
      (800.0, 600.0)
    } else {
      (
        self.viewport.0 as f32 / scale,
        self.viewport.1 as f32 / scale,
      )
    };
    self.do_layout(w, h.max(0.0));
  }

  fn do_layout(&mut self, viewport_w: f32, viewport_h: f32) {
    let mut nodes = std::mem::take(&mut self.root);
    let mut modal = self.modal.take();
    let states = &self.states;
    let fonts = self.fonts.clone();
    let mut fonts = fonts.lock().unwrap();
    let mut ctx = LayoutCtx {
      fonts: &mut fonts,
      scale: self.scale.max(0.1) as f32,
    };
    let mut y = 0.0f32;
    for node in &mut nodes {
      let (_, h) = layout_node(node, Some(viewport_w), None, &mut ctx, states);
      translate_node(node, 0.0, y);
      y += h;
    }
    if let Some(modal_state) = modal.as_mut() {
      let panel_w = (viewport_w - 48.0).clamp(260.0, 480.0);
      let (_, h) = layout_node(
        &mut modal_state.panel,
        Some(panel_w),
        None,
        &mut ctx,
        states,
      );
      let pw = modal_state.panel.layout.rect.width;
      let x = ((viewport_w - pw) * 0.5).max(8.0);
      let y = ((viewport_h - h) * 0.5).max(24.0);
      translate_node(&mut modal_state.panel, x, y);
      modal_state.rect = modal_state.panel.layout.rect;
    }
    drop(fonts);
    self.root = nodes;
    self.modal = modal;
  }
}

pub(crate) fn translate_node(node: &mut Node, dx: f32, dy: f32) {
  node.layout.rect.x += dx;
  node.layout.rect.y += dy;
  for child in &mut node.children {
    translate_node(child, dx, dy);
  }
}

fn text_px(size: f32, ctx: &LayoutCtx) -> f32 {
  (size * ctx.scale).max(1.0)
}

fn natural_width(node: &Node, ctx: &mut LayoutCtx) -> f32 {
  if let Some(w) = node.style.width {
    return w;
  }
  let pad = node.style.padding;
  match &node.kind {
    WidgetKind::Label { text, size, .. } => {
      let px = text_px(*size, ctx);
      let width = text
        .split('\n')
        .map(|line| ctx.fonts.line_width(node.font.as_deref(), line, px))
        .fold(0.0f32, f32::max);
      width / ctx.scale + pad.horizontal()
    }
    WidgetKind::Button { label, .. } => {
      let px = text_px(15.0, ctx);
      let text_w = ctx.fonts.line_width(node.font.as_deref(), label, px) / ctx.scale;
      (text_w + pad.horizontal()).max(64.0)
    }
    WidgetKind::TextInput { .. } => 220.0,
    WidgetKind::TextArea { .. } => 320.0,
    WidgetKind::Checkbox { label, .. } | WidgetKind::Radio { label, .. } => {
      let px = text_px(15.0, ctx);
      let text_w = ctx.fonts.line_width(node.font.as_deref(), label, px) / ctx.scale;
      20.0 + 9.0 + text_w + pad.horizontal()
    }
    WidgetKind::Dropdown { options, .. } => {
      let px = text_px(15.0, ctx);
      let max_opt = options
        .iter()
        .map(|o| ctx.fonts.line_width(node.font.as_deref(), o, px) / ctx.scale)
        .fold(0.0f32, f32::max);
      (max_opt + pad.horizontal() + 30.0).max(160.0)
    }
    WidgetKind::Image { width, .. } => *width,
    WidgetKind::Icon { size, .. } | WidgetKind::Spinner { size } => *size,
    WidgetKind::Switch { label, .. } => {
      let px = text_px(15.0, ctx);
      let text_w = ctx.fonts.line_width(node.font.as_deref(), label, px) / ctx.scale;
      47.0 + text_w + pad.horizontal()
    }
    WidgetKind::Slider { .. } => 220.0,
    WidgetKind::Progress { .. } => 200.0,
    WidgetKind::Tabs { tabs, .. } => {
      let px = text_px(15.0, ctx);
      let total: f32 = tabs
        .iter()
        .map(|t| ctx.fonts.line_width(node.font.as_deref(), t, px) / ctx.scale + 24.0 + 4.0)
        .sum();
      total + pad.horizontal()
    }
    WidgetKind::Collapsible { title, .. } => {
      let px = text_px(15.0, ctx);
      let title_w = ctx.fonts.line_width(node.font.as_deref(), title, px) / ctx.scale;
      title_w + 44.0 + pad.horizontal()
    }
    WidgetKind::Spacer { width, .. } => *width,
    WidgetKind::Separator => 1.0,
    WidgetKind::Column | WidgetKind::Panel | WidgetKind::Scroll { .. } => {
      let inner = node
        .children
        .iter()
        .filter(|c| c.style.absolute.is_none())
        .map(|c| natural_width(c, ctx))
        .fold(0.0f32, f32::max);
      let extra = if matches!(node.kind, WidgetKind::Scroll { .. }) {
        SCROLLBAR_SPACE
      } else {
        0.0
      };
      inner + pad.horizontal() + extra
    }
    WidgetKind::Grid { columns, .. } => {
      let cols = (*columns).max(1);
      let max_child = node
        .children
        .iter()
        .filter(|c| c.style.absolute.is_none())
        .map(|c| natural_width(c, ctx))
        .fold(0.0f32, f32::max);
      max_child * cols as f32 + node.style.gap * (cols - 1) as f32 + pad.horizontal()
    }
  }
}

pub(crate) fn layout_node(
  node: &mut Node,
  assigned_w: Option<f32>,
  assigned_h: Option<f32>,
  ctx: &mut LayoutCtx,
  states: &HashMap<WidgetId, NodeState>,
) -> (f32, f32) {
  let style = node.style.clone();
  let pad = style.padding;
  let assigned_h = match (style.height_percent, assigned_h) {
    (Some(percent), Some(base)) => Some(base * (percent.clamp(0.0, 100.0) / 100.0)),
    _ => assigned_h,
  };
  let mut w = if let Some(percent) = style.width_percent {
    let base = assigned_w.unwrap_or_else(|| natural_width(node, ctx));
    base * (percent.clamp(0.0, 100.0) / 100.0)
  } else {
    style
      .width
      .or(assigned_w)
      .unwrap_or_else(|| natural_width(node, ctx))
  };
  if let Some(min) = style.min_width {
    w = w.max(min);
  }
  if let Some(max) = style.max_width {
    w = w.min(max);
  }
  let w = w.max(0.0);
  let inner_w = (w - pad.horizontal()).max(0.0);

  if matches!(node.kind, WidgetKind::Collapsible { .. }) {
    return layout_collapsible(node, w, assigned_h, ctx, states);
  }

  let (h, lines) = match &node.kind {
    WidgetKind::Column
    | WidgetKind::Panel
    | WidgetKind::Grid { .. }
    | WidgetKind::Scroll { .. } => {
      let (h, lines) = layout_container(node, w, assigned_h, ctx, states);
      (h, lines)
    }
    WidgetKind::Collapsible { .. } => (0.0, Vec::new()),
    WidgetKind::Label {
      text, size, wrap, ..
    } => {
      let px = text_px(*size, ctx);
      let (_, line_h) = ctx.fonts.line_metrics(node.font.as_deref(), px);
      let line_h = line_h / ctx.scale;
      let lines = if *wrap
        && (assigned_w.is_some()
          || style.width.is_some()
          || style.height.is_none() && assigned_w.is_some())
      {
        if inner_w > 0.5 {
          ctx
            .fonts
            .wrap_lines(node.font.as_deref(), text, px, inner_w * ctx.scale)
        } else {
          vec![text.clone()]
        }
      } else {
        text.split('\n').map(|s| s.to_string()).collect::<Vec<_>>()
      };
      let natural_h = lines.len() as f32 * line_h + pad.vertical();
      let h = style.height.or(assigned_h).unwrap_or(natural_h);
      node.layout.text_width = inner_w;
      (h, lines)
    }
    WidgetKind::Button { label, .. } => {
      let px = text_px(15.0, ctx);
      let (_, line_h) = ctx.fonts.line_metrics(node.font.as_deref(), px);
      let natural_h = (line_h / ctx.scale + pad.vertical()).max(34.0);
      let h = style.height.or(assigned_h).unwrap_or(natural_h);
      node.layout.text_width = inner_w;
      (h, vec![label.clone()])
    }
    WidgetKind::TextInput { .. } => {
      let h = style.height.or(assigned_h).unwrap_or(36.0);
      node.layout.text_width = inner_w;
      (h, Vec::new())
    }
    WidgetKind::TextArea { rows, .. } => {
      let px = text_px(15.0, ctx);
      let (_, line_h) = ctx.fonts.line_metrics(node.font.as_deref(), px);
      let natural_h = line_h / ctx.scale * (*rows).max(1) as f32 + pad.vertical();
      let h = style.height.or(assigned_h).unwrap_or(natural_h);
      node.layout.text_width = inner_w;
      (h, Vec::new())
    }
    WidgetKind::Checkbox { label, .. } | WidgetKind::Radio { label, .. } => {
      let h = style.height.or(assigned_h).unwrap_or(24.0);
      let px = text_px(15.0, ctx);
      let (_, line_h) = ctx.fonts.line_metrics(node.font.as_deref(), px);
      let _ = line_h;
      node.layout.text_width = (inner_w - 29.0).max(0.0);
      (h, vec![label.clone()])
    }
    WidgetKind::Dropdown { .. } => {
      let h = style.height.or(assigned_h).unwrap_or(36.0);
      node.layout.text_width = inner_w;
      (h, Vec::new())
    }
    WidgetKind::Image { height, .. } => {
      let h = style.height.or(assigned_h).unwrap_or(*height);
      (h, Vec::new())
    }
    WidgetKind::Icon { size, .. } => {
      let h = style.height.or(assigned_h).unwrap_or(*size);
      (h, Vec::new())
    }
    WidgetKind::Switch { .. } => {
      let h = style.height.or(assigned_h).unwrap_or(24.0);
      node.layout.text_width = (inner_w - 47.0).max(0.0);
      (h, Vec::new())
    }
    WidgetKind::Slider { .. } => {
      let h = style.height.or(assigned_h).unwrap_or(28.0);
      node.layout.text_width = inner_w;
      (h, Vec::new())
    }
    WidgetKind::Progress { .. } => {
      let h = style.height.or(assigned_h).unwrap_or(10.0);
      (h, Vec::new())
    }
    WidgetKind::Tabs { .. } => {
      let h = style.height.or(assigned_h).unwrap_or(36.0);
      node.layout.text_width = inner_w;
      (h, Vec::new())
    }
    WidgetKind::Spinner { size } => {
      let h = style.height.or(assigned_h).unwrap_or(*size);
      (h, Vec::new())
    }
    WidgetKind::Spacer { height, .. } => {
      let h = style.height.or(assigned_h).unwrap_or(*height);
      (h, Vec::new())
    }
    WidgetKind::Separator => {
      let h = style.height.or(assigned_h).unwrap_or(1.0);
      (h, Vec::new())
    }
  };

  let mut h = h;
  if let Some(min) = style.min_height {
    h = h.max(min);
  }
  if let Some(max) = style.max_height {
    h = h.min(max);
  }
  node.layout.rect = Rect::new(0.0, 0.0, w, h);
  node.layout.lines = lines;
  (w, h)
}

fn layout_container(
  node: &mut Node,
  w: f32,
  assigned_h: Option<f32>,
  ctx: &mut LayoutCtx,
  states: &HashMap<WidgetId, NodeState>,
) -> (f32, Vec<String>) {
  let style = node.style.clone();
  let pad = style.padding;
  let gap = style.gap;
  let is_scroll = matches!(node.kind, WidgetKind::Scroll { .. });
  let max_height = match &node.kind {
    WidgetKind::Scroll { max_height } => *max_height,
    _ => None,
  };
  let scroll_offset = if is_scroll {
    states.get(&node.id).map(|s| s.scroll).unwrap_or(0.0)
  } else {
    0.0
  };
  let avail_w = (w - pad.horizontal() - if is_scroll { SCROLLBAR_SPACE } else { 0.0 }).max(0.0);
  let inner_w = (w - pad.horizontal()).max(0.0);

  let is_grid = matches!(node.kind, WidgetKind::Grid { .. });
  let direction = if is_grid {
    FlexDirection::Column
  } else {
    style.direction
  };

  let (content_h, target_h) = match direction {
    FlexDirection::Row => layout_row(node, &style, avail_w, assigned_h, gap, ctx, states),
    FlexDirection::Column => {
      if is_grid {
        let (columns, weights) = match &node.kind {
          WidgetKind::Grid { columns, weights } => ((*columns).max(1), weights.clone()),
          _ => (1, None),
        };
        layout_grid(
          node,
          &style,
          avail_w,
          columns,
          weights.as_deref(),
          gap,
          assigned_h,
          ctx,
          states,
        )
      } else {
        layout_column(
          node,
          &style,
          avail_w,
          assigned_h,
          gap,
          is_scroll,
          max_height,
          scroll_offset,
          ctx,
          states,
        )
      }
    }
  };

  let target_h = if is_scroll {
    if let Some(explicit) = style.height {
      explicit
    } else if let Some(assigned) = assigned_h {
      assigned
        .min(max_height.unwrap_or(assigned).max(content_h.min(assigned)))
        .max(0.0)
    } else {
      content_h.min(max_height.unwrap_or(content_h))
    }
  } else {
    style.height.or(assigned_h).unwrap_or(target_h)
  };

  let mut target_h = target_h;
  if let Some(min) = style.min_height {
    target_h = target_h.max(min);
  }
  if let Some(max) = style.max_height {
    target_h = target_h.min(max);
  }
  node.layout.rect = Rect::new(0.0, 0.0, w, target_h);
  node.layout.content_width = inner_w;
  node.layout.content_height = content_h;
  node.layout.text_width = inner_w;
  (target_h, Vec::new())
}

#[allow(clippy::too_many_arguments)]
fn layout_column(
  node: &mut Node,
  style: &crate::widget::NodeStyle,
  avail_w: f32,
  assigned_h: Option<f32>,
  gap: f32,
  is_scroll: bool,
  max_height: Option<f32>,
  scroll_offset: f32,
  ctx: &mut LayoutCtx,
  states: &HashMap<WidgetId, NodeState>,
) -> (f32, f32) {
  let pad = style.padding;
  let total_children = node.children.len();
  let flow: Vec<usize> = (0..total_children)
    .filter(|i| node.children[*i].style.absolute.is_none())
    .collect();
  let n = flow.len();
  let definite_inner_h = style
    .height
    .or(assigned_h)
    .map(|h| (h - pad.vertical()).max(0.0));

  // First pass: natural sizes of in-flow children.
  let mut heights = Vec::with_capacity(n);
  for &i in &flow {
    let align = node.children[i]
      .style
      .align_self
      .unwrap_or(style.align_items);
    let cw = if node.children[i].style.width_percent.is_some() {
      Some(avail_w)
    } else {
      match align {
        AlignItems::Stretch => Some(avail_w),
        _ => None,
      }
    };
    let ch_basis = if node.children[i].style.height_percent.is_some() {
      definite_inner_h
    } else {
      None
    };
    let (_, h) = layout_node(&mut node.children[i], cw, ch_basis, ctx, states);
    heights.push(h);
  }

  let gaps = gap * (n.saturating_sub(1)) as f32;
  let natural_content_h = heights.iter().sum::<f32>() + gaps;
  let natural_h = natural_content_h + pad.vertical();

  let explicit_total = style.height.or(assigned_h);
  let target_h = if is_scroll {
    explicit_total
      .or(max_height.map(|m| natural_h.min(m + pad.vertical())))
      .unwrap_or(natural_h)
  } else {
    explicit_total.unwrap_or(natural_h)
  };
  let inner_h = (target_h - pad.vertical()).max(0.0);

  // Grow distribution along the column axis when there is extra space.
  let mut final_heights = heights.clone();
  let has_grow = flow.iter().any(|i| node.children[*i].style.grow > 0.0);
  let extra = inner_h - natural_content_h;
  let mut consumed_grow = false;
  if explicit_total.is_some() && extra > 0.5 && has_grow {
    let total_grow: f32 = flow.iter().map(|i| node.children[*i].style.grow).sum();
    if total_grow > 0.0 {
      for (pos, &i) in flow.iter().enumerate() {
        let grow = node.children[i].style.grow;
        if grow > 0.0 {
          let allocated = final_heights[pos] + extra * grow / total_grow;
          let align = node.children[i]
            .style
            .align_self
            .unwrap_or(style.align_items);
          let cw = if node.children[i].style.width_percent.is_some() {
            Some(avail_w)
          } else {
            match align {
              AlignItems::Stretch => Some(avail_w),
              _ => None,
            }
          };
          let (_, h) = layout_node(&mut node.children[i], cw, Some(allocated), ctx, states);
          final_heights[pos] = h;
        }
      }
      consumed_grow = true;
    }
  }
  let used_h: f32 = final_heights.iter().sum::<f32>() + gaps;
  let free = (inner_h - used_h).max(0.0);

  let (mut y, extra_gap) = if consumed_grow {
    (pad.top, 0.0)
  } else {
    match style.justify_content {
      JustifyContent::Start => (pad.top, 0.0),
      JustifyContent::Center => (pad.top + free / 2.0, 0.0),
      JustifyContent::End => (pad.top + free, 0.0),
      JustifyContent::SpaceBetween => {
        if n > 1 {
          (pad.top, free / (n - 1) as f32)
        } else {
          (pad.top + free / 2.0, 0.0)
        }
      }
    }
  };

  for (pos, &i) in flow.iter().enumerate() {
    let align = node.children[i]
      .style
      .align_self
      .unwrap_or(style.align_items);
    let child_w = node.children[i].layout.rect.width;
    let x = pad.left
      + match align {
        AlignItems::Start | AlignItems::Stretch => 0.0,
        AlignItems::Center => (avail_w - child_w) / 2.0,
        AlignItems::End => avail_w - child_w,
      };
    translate_node(&mut node.children[i], x, y - scroll_offset);
    y += final_heights[pos] + gap + extra_gap;
  }

  // Absolutely positioned children do not affect the flow.
  for i in 0..total_children {
    if let Some((ax, ay)) = node.children[i].style.absolute {
      let cw = if node.children[i].style.width_percent.is_some() {
        Some(avail_w)
      } else {
        None
      };
      layout_node(&mut node.children[i], cw, None, ctx, states);
      translate_node(
        &mut node.children[i],
        pad.left + ax,
        pad.top + ay - scroll_offset,
      );
    }
  }

  let content_h = natural_content_h + pad.vertical();
  (content_h, target_h)
}

#[allow(clippy::too_many_arguments)]
fn layout_row(
  node: &mut Node,
  style: &crate::widget::NodeStyle,
  avail_w: f32,
  assigned_h: Option<f32>,
  gap: f32,
  ctx: &mut LayoutCtx,
  states: &HashMap<WidgetId, NodeState>,
) -> (f32, f32) {
  let pad = style.padding;
  let total_children = node.children.len();
  let flow: Vec<usize> = (0..total_children)
    .filter(|i| node.children[*i].style.absolute.is_none())
    .collect();
  let n = flow.len();
  let definite_inner_h = style
    .height
    .or(assigned_h)
    .map(|h| (h - pad.vertical()).max(0.0));

  // Natural widths and heights of in-flow children.
  let mut nat_w = Vec::with_capacity(n);
  let mut nat_h = Vec::with_capacity(n);
  for &i in &flow {
    let cw = if node.children[i].style.width_percent.is_some() {
      Some(avail_w)
    } else {
      None
    };
    let ch_basis = if node.children[i].style.height_percent.is_some() {
      definite_inner_h
    } else {
      None
    };
    let (w, h) = layout_node(&mut node.children[i], cw, ch_basis, ctx, states);
    nat_w.push(w);
    nat_h.push(h);
  }

  let layout_absolute =
    |node: &mut Node, ctx: &mut LayoutCtx, states: &HashMap<WidgetId, NodeState>| {
      for i in 0..node.children.len() {
        if let Some((ax, ay)) = node.children[i].style.absolute {
          let cw = if node.children[i].style.width_percent.is_some() {
            Some(avail_w)
          } else {
            None
          };
          layout_node(&mut node.children[i], cw, None, ctx, states);
          translate_node(&mut node.children[i], pad.left + ax, pad.top + ay);
        }
      }
    };

  if style.wrap {
    let mut lines: Vec<Vec<usize>> = Vec::new();
    let mut current: Vec<usize> = Vec::new();
    let mut current_w = 0.0f32;
    for (pos, _) in flow.iter().enumerate() {
      let needed = if current.is_empty() {
        nat_w[pos]
      } else {
        current_w + gap + nat_w[pos]
      };
      if !current.is_empty() && needed > avail_w {
        lines.push(std::mem::take(&mut current));
        current_w = 0.0;
      }
      current_w = if current.is_empty() {
        nat_w[pos]
      } else {
        current_w + gap + nat_w[pos]
      };
      current.push(pos);
    }
    if !current.is_empty() {
      lines.push(current);
    }

    let mut line_heights = Vec::with_capacity(lines.len());
    for line in &lines {
      line_heights.push(line.iter().map(|p| nat_h[*p]).fold(0.0f32, f32::max));
    }
    let gaps = gap * (lines.len().saturating_sub(1)) as f32;
    let natural_content_h = line_heights.iter().sum::<f32>() + gaps;
    let natural_h = natural_content_h + pad.vertical();
    let target_h = style.height.or(assigned_h).unwrap_or(natural_h);

    let mut y = pad.top;
    for (line_idx, line) in lines.iter().enumerate() {
      let line_h = line_heights[line_idx];
      let used_w: f32 =
        line.iter().map(|p| nat_w[*p]).sum::<f32>() + gap * (line.len().saturating_sub(1)) as f32;
      let free = (avail_w - used_w).max(0.0);
      let (mut x, extra_gap) = match style.justify_content {
        JustifyContent::Start => (pad.left, 0.0),
        JustifyContent::Center => (pad.left + free / 2.0, 0.0),
        JustifyContent::End => (pad.left + free, 0.0),
        JustifyContent::SpaceBetween => {
          if line.len() > 1 {
            (pad.left, free / (line.len() - 1) as f32)
          } else {
            (pad.left + free / 2.0, 0.0)
          }
        }
      };
      for &pos in line {
        let i = flow[pos];
        let align = node.children[i]
          .style
          .align_self
          .unwrap_or(style.align_items);
        let y_off = match align {
          AlignItems::Start | AlignItems::Stretch => 0.0,
          AlignItems::Center => (line_h - nat_h[pos]) / 2.0,
          AlignItems::End => line_h - nat_h[pos],
        };
        translate_node(&mut node.children[i], x, y + y_off);
        x += nat_w[pos] + gap + extra_gap;
      }
      y += line_h + gap;
    }
    layout_absolute(node, ctx, states);
    return (natural_content_h + pad.vertical(), target_h);
  }

  let mut final_w = nat_w.clone();
  let mut final_h = nat_h.clone();
  let has_grow = flow.iter().any(|i| node.children[*i].style.grow > 0.0);
  let has_explicit_h = style.height.is_some() || assigned_h.is_some();
  let max_nat_h = nat_h.iter().copied().fold(0.0f32, f32::max);
  let natural_h = max_nat_h + pad.vertical();
  let target_h = style.height.or(assigned_h).unwrap_or(natural_h);
  let inner_h = (target_h - pad.vertical()).max(0.0);
  let mut consumed_grow = false;
  if has_grow {
    let total_grow: f32 = flow.iter().map(|i| node.children[*i].style.grow).sum();
    if total_grow > 0.0 {
      let gaps = gap * (n.saturating_sub(1)) as f32;
      let fixed: f32 = flow
        .iter()
        .enumerate()
        .filter(|(_, i)| node.children[**i].style.grow <= 0.0)
        .map(|(pos, _)| nat_w[pos])
        .sum();
      let grow_natural: f32 = flow
        .iter()
        .enumerate()
        .filter(|(_, i)| node.children[**i].style.grow > 0.0)
        .map(|(pos, _)| nat_w[pos])
        .sum();
      let remaining = (avail_w - fixed - gaps).max(0.0);
      for (pos, &i) in flow.iter().enumerate() {
        let grow = node.children[i].style.grow;
        if grow > 0.0 {
          let allocated = if remaining >= grow_natural {
            nat_w[pos] + (remaining - grow_natural) * grow / total_grow
          } else {
            remaining * grow / total_grow
          };
          let align = node.children[i]
            .style
            .align_self
            .unwrap_or(style.align_items);
          let ah = if has_explicit_h && align == AlignItems::Stretch {
            Some(inner_h)
          } else {
            None
          };
          let (w, h) = layout_node(&mut node.children[i], Some(allocated), ah, ctx, states);
          final_w[pos] = w;
          final_h[pos] = h;
        }
      }
      consumed_grow = true;
    }
  }

  if has_explicit_h {
    for (pos, &i) in flow.iter().enumerate() {
      let align = node.children[i]
        .style
        .align_self
        .unwrap_or(style.align_items);
      let is_percent = node.children[i].style.height_percent.is_some();
      if (align == AlignItems::Stretch && node.children[i].style.height.is_none()) || is_percent {
        let assigned_w = if consumed_grow
          && node.children[i].style.grow > 0.0
          && node.children[i].style.width_percent.is_none()
        {
          Some(final_w[pos])
        } else if node.children[i].style.width_percent.is_some() {
          Some(avail_w)
        } else {
          None
        };
        let (w, h) = layout_node(
          &mut node.children[i],
          assigned_w,
          Some(inner_h),
          ctx,
          states,
        );
        final_w[pos] = w;
        final_h[pos] = h;
      }
    }
  }

  let used_w: f32 = final_w.iter().sum::<f32>() + gap * (n.saturating_sub(1)) as f32;
  let free = (avail_w - used_w).max(0.0);
  let (mut x, extra_gap) = if consumed_grow {
    (pad.left, 0.0)
  } else {
    match style.justify_content {
      JustifyContent::Start => (pad.left, 0.0),
      JustifyContent::Center => (pad.left + free / 2.0, 0.0),
      JustifyContent::End => (pad.left + free, 0.0),
      JustifyContent::SpaceBetween => {
        if n > 1 {
          (pad.left, free / (n - 1) as f32)
        } else {
          (pad.left + free / 2.0, 0.0)
        }
      }
    }
  };

  let row_inner_h = inner_h.max(final_h.iter().copied().fold(0.0f32, f32::max));
  for (pos, &i) in flow.iter().enumerate() {
    let align = node.children[i]
      .style
      .align_self
      .unwrap_or(style.align_items);
    let y = pad.top
      + match align {
        AlignItems::Start | AlignItems::Stretch => 0.0,
        AlignItems::Center => (row_inner_h - final_h[pos]) / 2.0,
        AlignItems::End => row_inner_h - final_h[pos],
      };
    translate_node(&mut node.children[i], x, y);
    x += final_w[pos] + gap + extra_gap;
  }
  layout_absolute(node, ctx, states);

  (natural_h, target_h)
}

#[allow(clippy::too_many_arguments)]
fn layout_grid(
  node: &mut Node,
  style: &crate::widget::NodeStyle,
  avail_w: f32,
  columns: usize,
  weights: Option<&[f32]>,
  gap: f32,
  assigned_h: Option<f32>,
  ctx: &mut LayoutCtx,
  states: &HashMap<WidgetId, NodeState>,
) -> (f32, f32) {
  let pad = style.padding;
  let total_children = node.children.len();
  let flow: Vec<usize> = (0..total_children)
    .filter(|i| node.children[*i].style.absolute.is_none())
    .collect();
  let n = flow.len();
  let cols = columns.max(1);
  let rows = n.div_ceil(cols);
  let usable = (avail_w - gap * (cols.saturating_sub(1)) as f32).max(0.0);
  let col_widths: Vec<f32> = match weights {
    Some(weights) if !weights.is_empty() => {
      let total: f32 = weights.iter().map(|w| w.max(0.01)).sum();
      (0..cols)
        .map(|i| usable * weights.get(i).copied().unwrap_or(1.0).max(0.01) / total)
        .collect()
    }
    _ => vec![usable / cols as f32; cols],
  };
  let mut col_x = Vec::with_capacity(cols);
  let mut cx = pad.left;
  for width in &col_widths {
    col_x.push(cx);
    cx += *width + gap;
  }

  let mut row_heights = vec![0.0f32; rows];
  for (pos, &i) in flow.iter().enumerate() {
    let col = pos % cols;
    let (_, h) = layout_node(
      &mut node.children[i],
      Some(col_widths[col]),
      None,
      ctx,
      states,
    );
    let row = pos / cols;
    row_heights[row] = row_heights[row].max(h);
  }
  let natural_content_h = row_heights.iter().sum::<f32>() + gap * (rows.saturating_sub(1)) as f32;
  let natural_h = natural_content_h + pad.vertical();
  let target_h = style.height.or(assigned_h).unwrap_or(natural_h);

  let mut row_y = Vec::with_capacity(rows);
  let mut y = pad.top;
  for r in 0..rows {
    row_y.push(y);
    y += row_heights[r] + gap;
  }

  for (pos, &i) in flow.iter().enumerate() {
    let row = pos / cols;
    let col = pos % cols;
    let _ = layout_node(
      &mut node.children[i],
      Some(col_widths[col]),
      Some(row_heights[row]),
      ctx,
      states,
    );
    translate_node(&mut node.children[i], col_x[col], row_y[row]);
  }

  for i in 0..total_children {
    if let Some((ax, ay)) = node.children[i].style.absolute {
      let cw = if node.children[i].style.width_percent.is_some() {
        Some(avail_w)
      } else {
        None
      };
      layout_node(&mut node.children[i], cw, None, ctx, states);
      translate_node(&mut node.children[i], pad.left + ax, pad.top + ay);
    }
  }

  (natural_h, target_h)
}

fn layout_collapsible(
  node: &mut Node,
  w: f32,
  assigned_h: Option<f32>,
  ctx: &mut LayoutCtx,
  states: &HashMap<WidgetId, NodeState>,
) -> (f32, f32) {
  let style = node.style.clone();
  let pad = style.padding;
  let gap = style.gap;
  let open = states.get(&node.id).map(|s| s.open).unwrap_or(false);
  let header_h = 36.0;
  node.layout.rect = Rect::new(0.0, 0.0, w, header_h);
  node.layout.text_width = (w - pad.horizontal()).max(0.0);
  node.layout.content_width = (w - pad.horizontal()).max(0.0);
  if !open {
    fn zero_children(node: &mut Node) {
      for child in &mut node.children {
        child.layout.rect = Rect::default();
        zero_children(child);
      }
    }
    zero_children(node);
    node.layout.content_height = header_h;
    return (w, header_h);
  }
  let inner_w = (w - pad.horizontal()).max(0.0);
  let has_children = !node.children.is_empty();
  let mut y = header_h + if has_children { gap } else { 0.0 };
  for child in node.children.iter_mut() {
    let align = child
      .style
      .align_self
      .unwrap_or(if style.align_items == AlignItems::Stretch {
        AlignItems::Stretch
      } else {
        style.align_items
      });
    let cw = match align {
      AlignItems::Stretch => Some(inner_w),
      _ => None,
    };
    let (_, ch) = layout_node(child, cw, None, ctx, states);
    translate_node(child, pad.left, y);
    y += ch + gap;
  }
  let natural_h = if has_children {
    y - gap + pad.bottom
  } else {
    header_h + pad.bottom
  };
  let h = style.height.or(assigned_h).unwrap_or(natural_h);
  node.layout.rect = Rect::new(0.0, 0.0, w, h);
  node.layout.content_height = natural_h;
  (w, h)
}
