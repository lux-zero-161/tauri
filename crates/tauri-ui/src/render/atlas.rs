// Copyright 2019-2024 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! Shelf-packed RGBA texture atlas shared by glyphs, icons and images.

use glow::HasContext;

/// A rectangular region of the atlas texture in pixels (top-left origin).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AtlasRegion {
  pub x: u32,
  pub y: u32,
  pub w: u32,
  pub h: u32,
}

impl AtlasRegion {
  /// Returns `[u0, v0, u1, v1]` normalized texture coordinates.
  pub fn uv(self, atlas_size: u32) -> [f32; 4] {
    let s = atlas_size as f32;
    [
      self.x as f32 / s,
      self.y as f32 / s,
      (self.x + self.w) as f32 / s,
      (self.y + self.h) as f32 / s,
    ]
  }
}

pub(crate) struct Atlas {
  pub texture: glow::Texture,
  pub size: u32,
  shelf_x: u32,
  shelf_y: u32,
  shelf_h: u32,
}

impl Atlas {
  pub fn new(gl: &glow::Context, size: u32) -> Result<Self, String> {
    unsafe {
      let texture = gl.create_texture()?;
      gl.bind_texture(glow::TEXTURE_2D, Some(texture));
      gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_MIN_FILTER,
        glow::LINEAR as i32,
      );
      gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_MAG_FILTER,
        glow::LINEAR as i32,
      );
      gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_WRAP_S,
        glow::CLAMP_TO_EDGE as i32,
      );
      gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_WRAP_T,
        glow::CLAMP_TO_EDGE as i32,
      );
      gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
      gl.tex_image_2d(
        glow::TEXTURE_2D,
        0,
        glow::RGBA8 as i32,
        size as i32,
        size as i32,
        0,
        glow::RGBA,
        glow::UNSIGNED_BYTE,
        glow::PixelUnpackData::Slice(None),
      );
      let mut atlas = Self {
        texture,
        size,
        shelf_x: 0,
        shelf_y: 0,
        shelf_h: 0,
      };
      // Reserve the top-left pixel as solid white for untextured shapes.
      let white = [255u8; 4];
      let region = atlas
        .alloc(1, 1)
        .ok_or_else(|| "atlas is too small for the white pixel".to_string())?;
      atlas.upload(gl, region, &white);
      Ok(atlas)
    }
  }

  /// Allocates a region, advancing shelves top-to-bottom.
  pub fn alloc(&mut self, w: u32, h: u32) -> Option<AtlasRegion> {
    if w == 0 || h == 0 || w > self.size || h > self.size {
      return None;
    }
    if self.shelf_x + w > self.size {
      self.shelf_y += self.shelf_h;
      self.shelf_x = 0;
      self.shelf_h = 0;
    }
    if self.shelf_y + h > self.size {
      return None;
    }
    let region = AtlasRegion {
      x: self.shelf_x,
      y: self.shelf_y,
      w,
      h,
    };
    self.shelf_x += w;
    self.shelf_h = self.shelf_h.max(h);
    Some(region)
  }

  /// Uploads RGBA8 pixels into an allocated region.
  pub fn upload(&self, gl: &glow::Context, region: AtlasRegion, rgba: &[u8]) {
    debug_assert_eq!(rgba.len(), (region.w * region.h * 4) as usize);
    unsafe {
      gl.bind_texture(glow::TEXTURE_2D, Some(self.texture));
      gl.tex_sub_image_2d(
        glow::TEXTURE_2D,
        0,
        region.x as i32,
        region.y as i32,
        region.w as i32,
        region.h as i32,
        glow::RGBA,
        glow::UNSIGNED_BYTE,
        glow::PixelUnpackData::Slice(Some(rgba)),
      );
    }
  }

  /// Wraps a pixel buffer with a 1px transparent border for filtering.
  pub fn padded(w: u32, h: u32, rgba: &[u8]) -> (Vec<u8>, u32, u32) {
    let pw = w + 2;
    let ph = h + 2;
    let mut out = vec![0u8; (pw * ph * 4) as usize];
    for row in 0..h {
      let src = (row * w * 4) as usize;
      let dst = ((row + 1) * pw * 4 + 4) as usize;
      out[dst..dst + (w * 4) as usize].copy_from_slice(&rgba[src..src + (w * 4) as usize]);
    }
    (out, pw, ph)
  }
}
