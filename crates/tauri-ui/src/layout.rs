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

  fn do_layout(&mut self, viewport_w: f32, _viewport_h: f32) {
    let mut nodes = std::mem::take(&mut self.root);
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
    drop(fonts);
    self.root = nodes;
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
        .map(|line| ctx.fonts.line_width(None, line, px))
        .fold(0.0f32, f32::max);
      width / ctx.scale + pad.horizontal()
    }
    WidgetKind::Button { label, .. } => {
      let px = text_px(15.0, ctx);
      let text_w = ctx.fonts.line_width(None, label, px) / ctx.scale;
      (text_w + pad.horizontal()).max(64.0)
    }
    WidgetKind::TextInput { .. } => 220.0,
    WidgetKind::Checkbox { label, .. } | WidgetKind::Radio { label, .. } => {
      let px = text_px(15.0, ctx);
      let text_w = ctx.fonts.line_width(None, label, px) / ctx.scale;
      20.0 + 9.0 + text_w + pad.horizontal()
    }
    WidgetKind::Dropdown { options, .. } => {
      let px = text_px(15.0, ctx);
      let max_opt = options
        .iter()
        .map(|o| ctx.fonts.line_width(None, o, px) / ctx.scale)
        .fold(0.0f32, f32::max);
      (max_opt + pad.horizontal() + 30.0).max(160.0)
    }
    WidgetKind::Image { width, .. } => *width,
    WidgetKind::Icon { size, .. } => *size,
    WidgetKind::Spacer { width, .. } => *width,
    WidgetKind::Separator => 1.0,
    WidgetKind::Column | WidgetKind::Panel | WidgetKind::Scroll { .. } => {
      let inner = node
        .children
        .iter()
        .map(|c| natural_width(c, ctx))
        .fold(0.0f32, f32::max);
      let extra = if matches!(node.kind, WidgetKind::Scroll { .. }) {
        SCROLLBAR_SPACE
      } else {
        0.0
      };
      inner + pad.horizontal() + extra
    }
    WidgetKind::Grid { columns } => {
      let cols = (*columns).max(1);
      let max_child = node
        .children
        .iter()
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
  let w = style
    .width
    .or(assigned_w)
    .unwrap_or_else(|| natural_width(node, ctx))
    .max(0.0);
  let inner_w = (w - pad.horizontal()).max(0.0);

  let (h, lines) = match &node.kind {
    WidgetKind::Column
    | WidgetKind::Panel
    | WidgetKind::Grid { .. }
    | WidgetKind::Scroll { .. } => {
      let (h, lines) = layout_container(node, w, assigned_h, ctx, states);
      (h, lines)
    }
    WidgetKind::Label {
      text, size, wrap, ..
    } => {
      let px = text_px(*size, ctx);
      let (_, line_h) = ctx.fonts.line_metrics(None, px);
      let line_h = line_h / ctx.scale;
      let lines = if *wrap
        && (assigned_w.is_some()
          || style.width.is_some()
          || style.height.is_none() && assigned_w.is_some())
      {
        if inner_w > 0.5 {
          ctx.fonts.wrap_lines(None, text, px, inner_w * ctx.scale)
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
      let (_, line_h) = ctx.fonts.line_metrics(None, px);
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
    WidgetKind::Checkbox { label, .. } | WidgetKind::Radio { label, .. } => {
      let h = style.height.or(assigned_h).unwrap_or(24.0);
      let px = text_px(15.0, ctx);
      let (_, line_h) = ctx.fonts.line_metrics(None, px);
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
    WidgetKind::Spacer { height, .. } => {
      let h = style.height.or(assigned_h).unwrap_or(*height);
      (h, Vec::new())
    }
    WidgetKind::Separator => {
      let h = style.height.or(assigned_h).unwrap_or(1.0);
      (h, Vec::new())
    }
  };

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
        let columns = match &node.kind {
          WidgetKind::Grid { columns } => (*columns).max(1),
          _ => 1,
        };
        layout_grid(
          node, &style, inner_w, avail_w, columns, gap, assigned_h, ctx, states,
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
  let n = node.children.len();

  // First pass: natural sizes.
  let mut heights = Vec::with_capacity(n);
  for child in node.children.iter_mut() {
    let align = child.style.align_self.unwrap_or(style.align_items);
    let cw = match align {
      AlignItems::Stretch => Some(avail_w),
      _ => None,
    };
    let (_, h) = layout_node(child, cw, None, ctx, states);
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
    explicit_total
      .unwrap_or(natural_h)
      .max(if explicit_total.is_some() {
        0.0
      } else {
        natural_h
      })
  };
  let inner_h = (target_h - pad.vertical()).max(0.0);

  // Grow distribution along the column axis when there is extra space.
  let mut final_heights = heights.clone();
  let has_grow = node.children.iter().any(|c| c.style.grow > 0.0);
  let extra = inner_h - natural_content_h;
  let mut consumed_grow = false;
  if explicit_total.is_some() && extra > 0.5 && has_grow {
    let total_grow: f32 = node.children.iter().map(|c| c.style.grow).sum();
    if total_grow > 0.0 {
      for i in 0..n {
        let grow = node.children[i].style.grow;
        if grow > 0.0 {
          let allocated = final_heights[i] + extra * grow / total_grow;
          let align = node.children[i]
            .style
            .align_self
            .unwrap_or(style.align_items);
          let cw = match align {
            AlignItems::Stretch => Some(avail_w),
            _ => None,
          };
          let (_, h) = layout_node(&mut node.children[i], cw, Some(allocated), ctx, states);
          final_heights[i] = h;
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

  for i in 0..n {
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
    y += final_heights[i] + gap + extra_gap;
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
  let n = node.children.len();

  // Natural widths and heights.
  let mut nat_w = Vec::with_capacity(n);
  let mut nat_h = Vec::with_capacity(n);
  for child in node.children.iter_mut() {
    let (w, h) = layout_node(child, None, None, ctx, states);
    nat_w.push(w);
    nat_h.push(h);
  }

  if style.wrap {
    // Pack children into lines by natural width.
    let mut lines: Vec<Vec<usize>> = Vec::new();
    let mut current: Vec<usize> = Vec::new();
    let mut current_w = 0.0f32;
    for i in 0..n {
      let needed = if current.is_empty() {
        nat_w[i]
      } else {
        current_w + gap + nat_w[i]
      };
      if !current.is_empty() && needed > avail_w {
        lines.push(std::mem::take(&mut current));
        current_w = 0.0;
      }
      current_w = if current.is_empty() {
        nat_w[i]
      } else {
        current_w + gap + nat_w[i]
      };
      current.push(i);
    }
    if !current.is_empty() {
      lines.push(current);
    }

    let mut line_heights = Vec::with_capacity(lines.len());
    for line in &lines {
      line_heights.push(line.iter().map(|i| nat_h[*i]).fold(0.0f32, f32::max));
    }
    let gaps = gap * (lines.len().saturating_sub(1)) as f32;
    let natural_content_h = line_heights.iter().sum::<f32>() + gaps;
    let natural_h = natural_content_h + pad.vertical();
    let target_h = style.height.or(assigned_h).unwrap_or(natural_h);

    let mut y = pad.top;
    for (line_idx, line) in lines.iter().enumerate() {
      let line_h = line_heights[line_idx];
      let used_w: f32 =
        line.iter().map(|i| nat_w[*i]).sum::<f32>() + gap * (line.len().saturating_sub(1)) as f32;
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
      for &i in line {
        let align = node.children[i]
          .style
          .align_self
          .unwrap_or(style.align_items);
        let y_off = match align {
          AlignItems::Start | AlignItems::Stretch => 0.0,
          AlignItems::Center => (line_h - nat_h[i]) / 2.0,
          AlignItems::End => line_h - nat_h[i],
        };
        translate_node(&mut node.children[i], x, y + y_off);
        x += nat_w[i] + gap + extra_gap;
      }
      y += line_h + gap;
    }
    return (natural_content_h + pad.vertical(), target_h);
  }

  let max_nat_h = nat_h.iter().copied().fold(0.0f32, f32::max);
  let natural_h = max_nat_h + pad.vertical();
  let has_explicit_h = style.height.is_some() || assigned_h.is_some();
  let target_h = style.height.or(assigned_h).unwrap_or(natural_h);
  let inner_h = (target_h - pad.vertical()).max(0.0);

  let mut final_w = nat_w.clone();
  let mut final_h = nat_h.clone();
  let has_grow = node.children.iter().any(|c| c.style.grow > 0.0);
  let mut consumed_grow = false;
  if has_grow {
    let total_grow: f32 = node.children.iter().map(|c| c.style.grow).sum();
    if total_grow > 0.0 {
      let gaps = gap * (n.saturating_sub(1)) as f32;
      let fixed: f32 = (0..n)
        .filter(|i| node.children[*i].style.grow <= 0.0)
        .map(|i| nat_w[i])
        .sum();
      let grow_natural: f32 = (0..n)
        .filter(|i| node.children[*i].style.grow > 0.0)
        .map(|i| nat_w[i])
        .sum();
      let remaining = (avail_w - fixed - gaps).max(0.0);
      for i in 0..n {
        let grow = node.children[i].style.grow;
        if grow > 0.0 {
          let allocated = if remaining >= grow_natural {
            nat_w[i] + (remaining - grow_natural) * grow / total_grow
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
          final_w[i] = w;
          final_h[i] = h;
        }
      }
      consumed_grow = true;
    }
  }

  // Stretch children vertically when the row has a definite height.
  if has_explicit_h {
    for i in 0..n {
      let align = node.children[i]
        .style
        .align_self
        .unwrap_or(style.align_items);
      if align == AlignItems::Stretch && node.children[i].style.height.is_none() {
        let assigned_w = if consumed_grow && node.children[i].style.grow > 0.0 {
          Some(final_w[i])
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
        final_w[i] = w;
        final_h[i] = h;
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
  for i in 0..n {
    let align = node.children[i]
      .style
      .align_self
      .unwrap_or(style.align_items);
    let y = pad.top
      + match align {
        AlignItems::Start | AlignItems::Stretch => 0.0,
        AlignItems::Center => (row_inner_h - final_h[i]) / 2.0,
        AlignItems::End => row_inner_h - final_h[i],
      };
    translate_node(&mut node.children[i], x, y);
    x += final_w[i] + gap + extra_gap;
  }

  (natural_h, target_h)
}

#[allow(clippy::too_many_arguments)]
fn layout_grid(
  node: &mut Node,
  style: &crate::widget::NodeStyle,
  inner_w: f32,
  avail_w: f32,
  columns: usize,
  gap: f32,
  assigned_h: Option<f32>,
  ctx: &mut LayoutCtx,
  states: &HashMap<WidgetId, NodeState>,
) -> (f32, f32) {
  let pad = style.padding;
  let n = node.children.len();
  let cols = columns.max(1);
  let rows = n.div_ceil(cols);
  let col_w = ((avail_w - gap * (cols.saturating_sub(1)) as f32) / cols as f32).max(0.0);
  let _ = inner_w;

  let mut row_heights = vec![0.0f32; rows];
  for (i, child) in node.children.iter_mut().enumerate() {
    let (_, h) = layout_node(child, Some(col_w), None, ctx, states);
    let row = i / cols;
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

  for (i, child) in node.children.iter_mut().enumerate() {
    let row = i / cols;
    let col = i % cols;
    let (_, _) = layout_node(child, Some(col_w), Some(row_heights[row]), ctx, states);
    let x = pad.left + col as f32 * (col_w + gap);
    translate_node(child, x, row_y[row]);
  }

  (natural_h, target_h)
}
