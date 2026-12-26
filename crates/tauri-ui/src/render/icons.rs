// Copyright 2019-2024 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! Procedural white-alpha icon rasterization into 64x64 textures.

use std::f32::consts::PI;

use crate::widget::Icon;

pub(crate) const ICON_SIZE: u32 = 64;

type Point = (f32, f32);

struct Canvas {
  alpha: Vec<f32>,
  size: u32,
}

impl Canvas {
  fn new() -> Self {
    Self {
      alpha: vec![0.0; (ICON_SIZE * ICON_SIZE) as usize],
      size: ICON_SIZE,
    }
  }

  fn plot(&mut self, sdf: impl Fn(f32, f32) -> f32) {
    let size = self.size as i32;
    for y in 0..size {
      for x in 0..size {
        let px = x as f32 + 0.5;
        let py = y as f32 + 0.5;
        let d = sdf(px, py);
        let cov = (0.5 - d).clamp(0.0, 1.0);
        let idx = (y as u32 * self.size + x as u32) as usize;
        if cov > self.alpha[idx] {
          self.alpha[idx] = cov;
        }
      }
    }
  }

  fn disc(&mut self, cx: f32, cy: f32, r: f32) {
    self.plot(|x, y| ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - r);
  }

  fn ring(&mut self, cx: f32, cy: f32, r: f32, thickness: f32) {
    self.plot(|x, y| (((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - r).abs() - thickness * 0.5);
  }

  fn line(&mut self, a: Point, b: Point, thickness: f32) {
    let (ax, ay) = a;
    let (bx, by) = b;
    let (dx, dy) = (bx - ax, by - ay);
    let len_sq = (dx * dx + dy * dy).max(1e-6);
    self.plot(move |x, y| {
      let t = (((x - ax) * dx + (y - ay) * dy) / len_sq).clamp(0.0, 1.0);
      let px = ax + dx * t;
      let py = ay + dy * t;
      ((x - px).powi(2) + (y - py).powi(2)).sqrt() - thickness * 0.5
    });
  }

  fn polyline(&mut self, points: &[Point], thickness: f32, closed: bool) {
    for pair in points.windows(2) {
      self.line(pair[0], pair[1], thickness);
    }
    if closed && points.len() > 1 {
      self.line(points[points.len() - 1], points[0], thickness);
    }
  }

  fn triangle(&mut self, a: Point, b: Point, c: Point, thickness: f32) {
    self.polyline(&[a, b, c], thickness, true);
  }

  fn erase_disc(&mut self, cx: f32, cy: f32, r: f32) {
    let size = self.size as i32;
    for y in 0..size {
      for x in 0..size {
        let px = x as f32 + 0.5;
        let py = y as f32 + 0.5;
        let d = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt() - r;
        let cov = (0.5 - d).clamp(0.0, 1.0);
        let idx = (y as u32 * self.size + x as u32) as usize;
        self.alpha[idx] *= 1.0 - cov;
      }
    }
  }

  fn into_rgba(self) -> Vec<u8> {
    let mut out = Vec::with_capacity(self.alpha.len() * 4);
    for a in self.alpha {
      out.extend_from_slice(&[255, 255, 255, (a.clamp(0.0, 1.0) * 255.0).round() as u8]);
    }
    out
  }
}

/// Rasterizes a built-in icon into white with an alpha coverage channel.
pub(crate) fn rasterize(icon: Icon) -> Vec<u8> {
  let mut c = Canvas::new();
  match icon {
    Icon::Check => c.polyline(&[(15.0, 33.0), (27.0, 45.0), (49.0, 20.0)], 6.0, false),
    Icon::Close => {
      c.line((18.0, 18.0), (46.0, 46.0), 6.0);
      c.line((46.0, 18.0), (18.0, 46.0), 6.0);
    }
    Icon::ChevronDown => c.polyline(&[(17.0, 24.0), (32.0, 40.0), (47.0, 24.0)], 6.0, false),
    Icon::ChevronRight => c.polyline(&[(24.0, 17.0), (40.0, 32.0), (24.0, 47.0)], 6.0, false),
    Icon::Plus => {
      c.line((32.0, 15.0), (32.0, 49.0), 6.0);
      c.line((15.0, 32.0), (49.0, 32.0), 6.0);
    }
    Icon::Minus => c.line((15.0, 32.0), (49.0, 32.0), 6.0),
    Icon::Search => {
      c.ring(27.0, 27.0, 14.0, 5.5);
      c.line((38.0, 38.0), (51.0, 51.0), 6.5);
    }
    Icon::Info => {
      c.ring(32.0, 32.0, 22.0, 5.0);
      c.disc(32.0, 20.5, 3.6);
      c.line((32.0, 29.0), (32.0, 45.0), 5.5);
    }
    Icon::Warning => {
      c.triangle((32.0, 9.0), (57.0, 53.0), (7.0, 53.0), 5.0);
      c.line((32.0, 24.0), (32.0, 38.0), 5.0);
      c.disc(32.0, 45.5, 3.0);
    }
    Icon::Settings => {
      c.ring(32.0, 32.0, 9.0, 5.0);
      c.ring(32.0, 32.0, 20.0, 5.0);
      for i in 0..8 {
        let angle = i as f32 * PI / 4.0;
        let (s, co) = angle.sin_cos();
        c.line(
          (32.0 + s * 19.0, 32.0 + co * 19.0),
          (32.0 + s * 25.0, 32.0 + co * 25.0),
          6.0,
        );
      }
    }
    Icon::Menu => {
      for y in [20.0, 32.0, 44.0] {
        c.line((14.0, y), (50.0, y), 5.0);
      }
    }
    Icon::Trash => {
      c.polyline(
        &[(20.0, 21.0), (23.0, 52.0), (41.0, 52.0), (44.0, 21.0)],
        5.0,
        false,
      );
      c.line((15.0, 20.0), (49.0, 20.0), 5.5);
      c.polyline(
        &[(26.0, 20.0), (26.0, 13.0), (38.0, 13.0), (38.0, 20.0)],
        5.0,
        false,
      );
      c.line((28.0, 29.0), (29.0, 45.0), 4.0);
      c.line((36.0, 29.0), (35.0, 45.0), 4.0);
    }
    Icon::Folder => {
      c.polyline(
        &[
          (9.0, 19.0),
          (26.0, 19.0),
          (31.0, 25.0),
          (55.0, 25.0),
          (55.0, 50.0),
          (9.0, 50.0),
        ],
        5.0,
        true,
      );
    }
    Icon::File => {
      c.polyline(
        &[
          (17.0, 11.0),
          (38.0, 11.0),
          (49.0, 22.0),
          (49.0, 53.0),
          (17.0, 53.0),
        ],
        5.0,
        true,
      );
      c.polyline(&[(38.0, 11.0), (38.0, 22.0), (49.0, 22.0)], 4.5, false);
    }
    Icon::Star => {
      let mut pts = Vec::new();
      for i in 0..10 {
        let angle = -PI / 2.0 + i as f32 * PI / 5.0;
        let radius = if i % 2 == 0 { 24.0 } else { 10.5 };
        pts.push((32.0 + angle.cos() * radius, 33.0 + angle.sin() * radius));
      }
      c.polyline(&pts, 4.5, true);
    }
    Icon::Heart => {
      c.disc(23.0, 26.0, 10.5);
      c.disc(41.0, 26.0, 10.5);
      c.polyline(&[(14.0, 31.0), (32.0, 52.0), (50.0, 31.0)], 10.0, true);
    }
    Icon::ArrowRight => {
      c.line((13.0, 32.0), (48.0, 32.0), 6.0);
      c.polyline(&[(34.0, 18.0), (48.0, 32.0), (34.0, 46.0)], 6.0, false);
    }
    Icon::Sun => {
      c.ring(32.0, 32.0, 10.0, 5.0);
      for i in 0..8 {
        let angle = i as f32 * PI / 4.0;
        let (s, co) = angle.sin_cos();
        c.line(
          (32.0 + s * 17.0, 32.0 + co * 17.0),
          (32.0 + s * 24.0, 32.0 + co * 24.0),
          5.0,
        );
      }
    }
    Icon::Moon => {
      c.disc(30.0, 32.0, 21.0);
      c.erase_disc(42.0, 24.0, 18.0);
    }
  }
  c.into_rgba()
}
