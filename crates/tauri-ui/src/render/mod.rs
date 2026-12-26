// Copyright 2019-2024 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! OpenGL 3.3 Core renderer for the native UI engine.
//!
//! All solid shapes, glyphs, icons and images are batched into a single
//! dynamic vertex/index buffer and one texture atlas. Rounded rectangles and
//! borders are evaluated in the fragment shader with a signed distance field,
//! so drawing a frame usually takes a single draw call (plus one per active
//! scissor region such as a scroll container).

mod atlas;
mod icons;

use std::{collections::HashMap, time::Instant};

use glow::HasContext;

use crate::{
  color::{Color, lerp},
  font::FontStore,
  geometry::{FontWeight, Rect, TextAlign},
  theme::Theme,
  ui::{NodeState, Ui},
  widget::{AnimationKind, ButtonKind, Icon, ImageFit, ImageSource, Node, WidgetId, WidgetKind},
};
use atlas::{Atlas, AtlasRegion};

const VERTEX_SHADER: &str = r#"#version 330 core
layout(location = 0) in vec2 a_pos;
layout(location = 1) in vec2 a_uv;
layout(location = 2) in vec4 a_color;
layout(location = 3) in vec4 a_rect;
layout(location = 4) in vec4 a_params;
layout(location = 5) in vec4 a_border;

uniform vec2 u_viewport;

out vec2 v_pos;
out vec2 v_uv;
out vec4 v_color;
out vec4 v_rect;
out vec4 v_params;
out vec4 v_border;

void main() {
  v_pos = a_pos;
  v_uv = a_uv;
  v_color = a_color;
  v_rect = a_rect;
  v_params = a_params;
  v_border = a_border;
  vec2 ndc = a_pos / u_viewport * 2.0 - 1.0;
  gl_Position = vec4(ndc.x, -ndc.y, 0.0, 1.0);
}
"#;

const FRAGMENT_SHADER: &str = r#"#version 330 core
in vec2 v_pos;
in vec2 v_uv;
in vec4 v_color;
in vec4 v_rect;
in vec4 v_params;
in vec4 v_border;

uniform sampler2D u_tex;

out vec4 frag;

float sd_round_box(vec2 p, vec2 half_size, float r) {
  r = min(r, min(half_size.x, half_size.y));
  vec2 q = abs(p) - half_size + vec2(r);
  return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

void main() {
  float mode = v_params.z;
  vec4 tex = texture(u_tex, v_uv);

  if (mode > 2.5) {
    vec2 centerG = v_rect.xy + v_rect.zw * 0.5;
    vec2 halfG = v_rect.zw * 0.5;
    float dG = sd_round_box(v_pos - centerG, halfG, v_params.x);
    float aaG = max(fwidth(dG), 0.75);
    float tG = v_params.y > 0.5
      ? clamp((v_pos.y - v_rect.y) / max(v_rect.w, 1.0), 0.0, 1.0)
      : clamp((v_pos.x - v_rect.x) / max(v_rect.z, 1.0), 0.0, 1.0);
    vec3 rgbG = mix(v_color.rgb, v_border.rgb, tG);
    float alphaG = mix(v_color.a, v_border.a, tG);
    float outerG = 1.0 - smoothstep(-aaG, aaG, dG);
    frag = vec4(rgbG, alphaG * outerG * tex.a);
    return;
  }

  if (mode > 1.5) {
    // Glyph coverage: atlas holds white RGB and coverage in alpha.
    frag = vec4(v_color.rgb, v_color.a * tex.a);
    return;
  }

  vec2 center = v_rect.xy + v_rect.zw * 0.5;
  vec2 half_size = v_rect.zw * 0.5;
  float d = sd_round_box(v_pos - center, half_size, v_params.x);
  float aa = max(fwidth(d), 0.75);

  if (mode > 0.5) {
    // Textured quad (image or icon) with optional rounded clipping.
    float mask = 1.0 - smoothstep(-aa, aa, d);
    vec4 c = tex * v_color;
    frag = vec4(c.rgb, c.a * mask);
    return;
  }

  float blur = v_params.w;
  if (blur > 0.5) {
    // Soft drop shadow: expanded rect with a blurred SDF edge.
    float s = 1.0 - smoothstep(-blur, blur, d);
    frag = vec4(v_color.rgb, v_color.a * s);
    return;
  }

  float outer = 1.0 - smoothstep(-aa, aa, d);
  float bw = v_params.y;
  vec3 rgb = v_color.rgb;
  float alpha = v_color.a;
  if (bw > 0.0) {
    float inner = smoothstep(-aa, aa, d + bw);
    rgb = mix(v_color.rgb, v_border.rgb, inner);
    alpha = mix(v_color.a, v_border.a, inner);
  }
  frag = vec4(rgb, alpha * outer * tex.a);
}
"#;

/// Renderer configuration.
#[derive(Clone, Copy, Debug)]
pub struct RendererOptions {
  /// Size in pixels of the square texture atlas (default 2048).
  pub atlas_size: u32,
}

impl Default for RendererOptions {
  fn default() -> Self {
    Self { atlas_size: 2048 }
  }
}

/// Per-frame rendering statistics.
#[derive(Clone, Copy, Debug, Default)]
pub struct RendererStats {
  /// Draw calls issued during the last frame.
  pub draw_calls: u32,
  /// Vertices submitted during the last frame.
  pub vertices: u32,
  /// Indices submitted during the last frame.
  pub indices: u32,
  /// Glyphs rasterized into the atlas during the last frame.
  pub glyphs_rasterized: u32,
  /// Glyph atlas cache hits during the last frame.
  pub glyph_cache_hits: u32,
  /// Images decoded and uploaded during the last frame.
  pub images_loaded: u32,
  /// Total number of frames rendered since creation.
  pub frames: u64,
  /// CPU time spent building and submitting the last frame, in milliseconds.
  pub last_frame_ms: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Vertex {
  pos: [f32; 2],
  uv: [f32; 2],
  color: [f32; 4],
  rect: [f32; 4],
  params: [f32; 4],
  border: [f32; 4],
}

#[derive(Clone, Copy, Debug)]
struct Visual {
  alpha: f32,
  dx: f32,
  dy: f32,
  scale: f32,
}

impl Default for Visual {
  fn default() -> Self {
    Self {
      alpha: 1.0,
      dx: 0.0,
      dy: 0.0,
      scale: 1.0,
    }
  }
}

#[derive(Clone, Copy)]
struct CachedGlyph {
  region: Option<AtlasRegion>,
  advance: f32,
  xmin: f32,
  ymin: f32,
  width: f32,
  height: f32,
}

struct CachedImage {
  key: u64,
  region: Option<AtlasRegion>,
}

/// GPU renderer for [`Ui`] trees.
pub struct Renderer {
  program: glow::Program,
  vao: glow::VertexArray,
  vbo: glow::Buffer,
  ibo: glow::Buffer,
  atlas: Atlas,
  atlas_size: u32,
  uniform_viewport: Option<glow::UniformLocation>,
  uniform_tex: Option<glow::UniformLocation>,
  vertices: Vec<Vertex>,
  indices: Vec<u32>,
  glyph_cache: HashMap<(u32, char, u32), CachedGlyph>,
  icon_cache: HashMap<Icon, AtlasRegion>,
  image_cache: HashMap<WidgetId, CachedImage>,
  scissor_stack: Vec<Rect>,
  viewport: (f32, f32),
  scale: f32,
  now: Instant,
  started: Instant,
  active_font: Option<String>,
  stats: RendererStats,
}

/// Offscreen color render target backed by a texture and framebuffer.
pub struct Framebuffer {
  /// OpenGL framebuffer object.
  pub framebuffer: glow::Framebuffer,
  /// Color attachment texture.
  pub texture: glow::Texture,
  /// Width in pixels.
  pub width: u32,
  /// Height in pixels.
  pub height: u32,
}

impl Framebuffer {
  /// Creates a complete RGBA8 framebuffer of the given size.
  pub fn new(gl: &glow::Context, width: u32, height: u32) -> Result<Self, String> {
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
      gl.tex_image_2d(
        glow::TEXTURE_2D,
        0,
        glow::RGBA8 as i32,
        width as i32,
        height as i32,
        0,
        glow::RGBA,
        glow::UNSIGNED_BYTE,
        glow::PixelUnpackData::Slice(None),
      );
      gl.bind_texture(glow::TEXTURE_2D, None);

      let framebuffer = gl.create_framebuffer()?;
      gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
      gl.framebuffer_texture_2d(
        glow::FRAMEBUFFER,
        glow::COLOR_ATTACHMENT0,
        glow::TEXTURE_2D,
        Some(texture),
        0,
      );
      let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
      gl.bind_framebuffer(glow::FRAMEBUFFER, None);
      if status != glow::FRAMEBUFFER_COMPLETE {
        return Err(format!("framebuffer is incomplete (status 0x{status:x})"));
      }
      Ok(Self {
        framebuffer,
        texture,
        width,
        height,
      })
    }
  }

  /// Binds the framebuffer and sets the viewport to its size.
  pub fn bind(&self, gl: &glow::Context) {
    unsafe {
      gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
      gl.viewport(0, 0, self.width as i32, self.height as i32);
    }
  }

  /// Binds the default framebuffer.
  pub fn unbind(gl: &glow::Context) {
    unsafe {
      gl.bind_framebuffer(glow::FRAMEBUFFER, None);
    }
  }

  /// Resizes the color attachment.
  pub fn resize(&mut self, gl: &glow::Context, width: u32, height: u32) {
    unsafe {
      gl.bind_texture(glow::TEXTURE_2D, Some(self.texture));
      gl.tex_image_2d(
        glow::TEXTURE_2D,
        0,
        glow::RGBA8 as i32,
        width as i32,
        height as i32,
        0,
        glow::RGBA,
        glow::UNSIGNED_BYTE,
        glow::PixelUnpackData::Slice(None),
      );
      gl.bind_texture(glow::TEXTURE_2D, None);
    }
    self.width = width;
    self.height = height;
  }

  /// Deletes the underlying GPU resources.
  pub fn destroy(self, gl: &glow::Context) {
    unsafe {
      gl.delete_framebuffer(self.framebuffer);
      gl.delete_texture(self.texture);
    }
  }
}

impl std::fmt::Debug for Renderer {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("Renderer")
      .field("stats", &self.stats)
      .field("cached_glyphs", &self.glyph_cache.len())
      .field("cached_images", &self.image_cache.len())
      .finish()
  }
}

impl Renderer {
  /// Compiles shaders and allocates GPU buffers for a current OpenGL 3.3
  /// Core context.
  pub fn new(gl: &glow::Context, options: RendererOptions) -> Result<Self, String> {
    unsafe {
      let program = gl.create_program()?;
      let vs = gl.create_shader(glow::VERTEX_SHADER)?;
      gl.shader_source(vs, VERTEX_SHADER);
      gl.compile_shader(vs);
      if !gl.get_shader_compile_status(vs) {
        return Err(format!(
          "vertex shader compilation failed: {}",
          gl.get_shader_info_log(vs)
        ));
      }
      let fs = gl.create_shader(glow::FRAGMENT_SHADER)?;
      gl.shader_source(fs, FRAGMENT_SHADER);
      gl.compile_shader(fs);
      if !gl.get_shader_compile_status(fs) {
        return Err(format!(
          "fragment shader compilation failed: {}",
          gl.get_shader_info_log(fs)
        ));
      }
      gl.attach_shader(program, vs);
      gl.attach_shader(program, fs);
      gl.link_program(program);
      if !gl.get_program_link_status(program) {
        return Err(format!(
          "shader link failed: {}",
          gl.get_program_info_log(program)
        ));
      }
      gl.detach_shader(program, vs);
      gl.detach_shader(program, fs);
      gl.delete_shader(vs);
      gl.delete_shader(fs);

      let vao = gl.create_vertex_array()?;
      let vbo = gl.create_buffer()?;
      let ibo = gl.create_buffer()?;
      gl.bind_vertex_array(Some(vao));
      gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
      gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(ibo));

      let stride = std::mem::size_of::<Vertex>() as i32;
      let float_size = std::mem::size_of::<f32>() as i32;
      // pos (2), uv (2), color (4), rect (4), params (4), border (4)
      let layout: [(u32, i32, i32); 6] = [
        (0, 2, 0),
        (1, 2, 2),
        (2, 4, 4),
        (3, 4, 8),
        (4, 4, 12),
        (5, 4, 16),
      ];
      for (location, size, offset_floats) in layout {
        gl.enable_vertex_attrib_array(location);
        gl.vertex_attrib_pointer_f32(
          location,
          size,
          glow::FLOAT,
          false,
          stride,
          offset_floats * float_size,
        );
      }
      gl.bind_vertex_array(None);

      let atlas = Atlas::new(gl, options.atlas_size.max(64))?;
      let uniform_viewport = gl.get_uniform_location(program, "u_viewport");
      let uniform_tex = gl.get_uniform_location(program, "u_tex");

      Ok(Self {
        program,
        vao,
        vbo,
        ibo,
        atlas,
        atlas_size: options.atlas_size.max(64),
        uniform_viewport,
        uniform_tex,
        vertices: Vec::with_capacity(4096),
        indices: Vec::with_capacity(8192),
        glyph_cache: HashMap::new(),
        icon_cache: HashMap::new(),
        image_cache: HashMap::new(),
        scissor_stack: Vec::new(),
        viewport: (1.0, 1.0),
        scale: 1.0,
        now: Instant::now(),
        started: Instant::now(),
        active_font: None,
        stats: RendererStats::default(),
      })
    }
  }

  /// Returns statistics of the last rendered frame.
  pub fn stats(&self) -> RendererStats {
    self.stats
  }

  /// Reads back the current framebuffer as top-down RGBA8 pixels.
  pub fn read_pixels(gl: &glow::Context, width: u32, height: u32) -> Result<Vec<u8>, String> {
    let mut pixels = vec![0u8; (width as usize) * (height as usize) * 4];
    unsafe {
      gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
      gl.read_pixels(
        0,
        0,
        width as i32,
        height as i32,
        glow::RGBA,
        glow::UNSIGNED_BYTE,
        glow::PixelPackData::Slice(Some(&mut pixels)),
      );
    }
    let row = (width as usize) * 4;
    let mut flipped = vec![0u8; pixels.len()];
    for y in 0..height as usize {
      let src = y * row;
      let dst = (height as usize - 1 - y) * row;
      flipped[dst..dst + row].copy_from_slice(&pixels[src..src + row]);
    }
    Ok(flipped)
  }

  /// Reads the current framebuffer (before swapping) and writes it as a PNG
  /// file. Useful for diagnostics and automated rendering tests.
  pub fn save_screenshot(
    gl: &glow::Context,
    path: impl AsRef<std::path::Path>,
    width: u32,
    height: u32,
  ) -> Result<(), String> {
    let pixels = Self::read_pixels(gl, width, height)?;
    let image = image::RgbaImage::from_raw(width, height, pixels)
      .ok_or_else(|| "invalid screenshot buffer".to_string())?;
    image.save(path).map_err(|err| err.to_string())
  }

  /// Destroys GPU resources. Call while the GL context is still current.
  pub fn destroy(&mut self, gl: &glow::Context) {
    unsafe {
      gl.delete_program(self.program);
      gl.delete_vertex_array(self.vao);
      gl.delete_buffer(self.vbo);
      gl.delete_buffer(self.ibo);
      gl.delete_texture(self.atlas.texture);
    }
  }

  /// Renders the UI tree into the currently bound framebuffer using the
  /// viewport recorded in `ui` (physical pixels).
  pub fn render(&mut self, gl: &glow::Context, ui: &Ui, now: Instant) {
    let (w, h) = ui.viewport();
    self.render_with_viewport(gl, ui, now, w.max(1), h.max(1));
  }

  /// Renders the UI tree into an offscreen framebuffer.
  ///
  /// The layout is still based on `ui.viewport()`; set the UI viewport to the
  /// framebuffer size for pixel-exact offscreen output.
  pub fn render_to_framebuffer(
    &mut self,
    gl: &glow::Context,
    fb: &Framebuffer,
    ui: &Ui,
    now: Instant,
  ) {
    fb.bind(gl);
    self.render_with_viewport(gl, ui, now, fb.width.max(1), fb.height.max(1));
    Framebuffer::unbind(gl);
  }

  /// Renders using an explicit target size in physical pixels.
  pub fn render_with_viewport(
    &mut self,
    gl: &glow::Context,
    ui: &Ui,
    now: Instant,
    width: u32,
    height: u32,
  ) {
    let start = Instant::now();
    self.stats.draw_calls = 0;
    self.stats.vertices = 0;
    self.stats.indices = 0;
    self.stats.glyphs_rasterized = 0;
    self.stats.glyph_cache_hits = 0;
    self.stats.images_loaded = 0;
    self.stats.frames += 1;
    self.vertices.clear();
    self.indices.clear();
    self.scissor_stack.clear();
    self.viewport = (width as f32, height as f32);
    self.scale = ui.scale.max(0.1) as f32;
    self.now = now;

    unsafe {
      gl.viewport(0, 0, width as i32, height as i32);
      gl.disable(glow::DEPTH_TEST);
      gl.disable(glow::CULL_FACE);
      gl.disable(glow::SCISSOR_TEST);
      gl.enable(glow::BLEND);
      gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
      let bg = ui.theme.background;
      gl.clear_color(bg.r, bg.g, bg.b, bg.a);
      gl.clear(glow::COLOR_BUFFER_BIT);
      gl.use_program(Some(self.program));
      gl.uniform_2_f32(
        self.uniform_viewport.as_ref(),
        self.viewport.0,
        self.viewport.1,
      );
      gl.uniform_1_i32(self.uniform_tex.as_ref(), 0);
      gl.active_texture(glow::TEXTURE0);
      gl.bind_texture(glow::TEXTURE_2D, Some(self.atlas.texture));
      gl.bind_vertex_array(Some(self.vao));
    }

    let fonts = ui.fonts().clone();
    let mut fonts = fonts.lock().unwrap();
    let base = Visual {
      alpha: 1.0,
      dx: 0.0,
      dy: 0.0,
      scale: 1.0,
    };
    for node in &ui.root {
      self.render_node(gl, node, ui, &mut fonts, base);
    }
    self.flush(gl);
    if let Some(modal) = &ui.modal {
      let scrim = Rect::new(0.0, 0.0, self.viewport.0, self.viewport.1);
      self.rounded_rect(
        scrim,
        Color::rgba(0.0, 0.0, 0.0, 0.55),
        0.0,
        0.0,
        Color::TRANSPARENT,
      );
      self.render_node(gl, &modal.panel, ui, &mut fonts, Visual::default());
      self.flush(gl);
    }
    self.draw_overlays(gl, ui, &mut fonts);
    self.flush(gl);

    unsafe {
      gl.bind_vertex_array(None);
      gl.disable(glow::SCISSOR_TEST);
    }
    self.stats.last_frame_ms = start.elapsed().as_secs_f32() * 1000.0;
  }

  // -------------------------------------------------------------------
  // Batching
  // -------------------------------------------------------------------

  #[inline]
  fn white_uv(&self) -> [f32; 4] {
    let s = self.atlas.size as f32;
    [0.0, 0.0, 1.0 / s, 1.0 / s]
  }

  fn push_quad(
    &mut self,
    rect: Rect,
    uv: [f32; 4],
    color: Color,
    radius: f32,
    border_width: f32,
    border_color: Color,
    mode: f32,
    blur: f32,
  ) {
    if rect.width <= 0.0 || rect.height <= 0.0 {
      return;
    }
    let x0 = rect.x;
    let y0 = rect.y;
    let x1 = rect.x + rect.width;
    let y1 = rect.y + rect.height;
    let base = self.vertices.len() as u32;
    let [u0, v0, u1, v1] = uv;
    let rect_arr = [rect.x, rect.y, rect.width, rect.height];
    let params = [radius, border_width, mode, blur];
    let color_arr = color.to_array();
    let border_arr = border_color.to_array();
    let positions = [
      (x0, y0, u0, v0),
      (x1, y0, u1, v0),
      (x1, y1, u1, v1),
      (x0, y1, u0, v1),
    ];
    for (px, py, u, v) in positions {
      self.vertices.push(Vertex {
        pos: [px, py],
        uv: [u, v],
        color: color_arr,
        rect: rect_arr,
        params,
        border: border_arr,
      });
    }
    self
      .indices
      .extend_from_slice(&[base, base + 1, base + 2, base + 2, base + 3, base]);
  }

  fn flush(&mut self, gl: &glow::Context) {
    if self.indices.is_empty() {
      return;
    }
    unsafe {
      gl.bind_vertex_array(Some(self.vao));
      gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vbo));
      let vertex_bytes = std::slice::from_raw_parts(
        self.vertices.as_ptr() as *const u8,
        self.vertices.len() * std::mem::size_of::<Vertex>(),
      );
      gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, vertex_bytes, glow::STREAM_DRAW);
      gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(self.ibo));
      let index_bytes = std::slice::from_raw_parts(
        self.indices.as_ptr() as *const u8,
        self.indices.len() * std::mem::size_of::<u32>(),
      );
      gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, index_bytes, glow::STREAM_DRAW);
      gl.draw_elements(
        glow::TRIANGLES,
        self.indices.len() as i32,
        glow::UNSIGNED_INT,
        0,
      );
    }
    self.stats.draw_calls += 1;
    self.stats.vertices += self.vertices.len() as u32;
    self.stats.indices += self.indices.len() as u32;
    self.vertices.clear();
    self.indices.clear();
  }

  fn set_scissor(&self, gl: &glow::Context, clip: Option<Rect>) {
    unsafe {
      match clip {
        Some(clip) => {
          gl.enable(glow::SCISSOR_TEST);
          let x = clip.x.round().max(0.0) as i32;
          let y_top = clip.y.round().max(0.0) as i32;
          let w = clip.width.round().max(0.0) as i32;
          let h = clip.height.round().max(0.0) as i32;
          let gl_y = (self.viewport.1 as i32) - (y_top + h);
          gl.scissor(x, gl_y, w, h);
        }
        None => {
          gl.disable(glow::SCISSOR_TEST);
        }
      }
    }
  }

  fn push_clip(&mut self, gl: &glow::Context, clip: Rect) {
    self.flush(gl);
    let next = match self.scissor_stack.last().copied() {
      Some(current) => current.intersection(clip),
      None => clip,
    };
    self.scissor_stack.push(next);
    self.set_scissor(gl, Some(next));
  }

  fn pop_clip(&mut self, gl: &glow::Context) {
    self.flush(gl);
    self.scissor_stack.pop();
    let prev = self.scissor_stack.last().copied();
    self.set_scissor(gl, prev);
  }

  // -------------------------------------------------------------------
  // Drawing primitives
  // -------------------------------------------------------------------

  /// Draws a rounded rectangle, optionally with a border, in physical pixels.
  fn rounded_rect(
    &mut self,
    rect: Rect,
    fill: Color,
    radius_px: f32,
    border_width_px: f32,
    border: Color,
  ) {
    if fill.a <= 0.001 && border_width_px <= 0.0 {
      return;
    }
    let uv = self.white_uv();
    self.push_quad(rect, uv, fill, radius_px, border_width_px, border, 0.0, 0.0);
  }

  /// Draws a rounded rectangle filled with a linear gradient from `start` to `end`.
  fn gradient_rect(
    &mut self,
    rect: Rect,
    start: Color,
    end: Color,
    radius_px: f32,
    vertical: bool,
  ) {
    let uv = self.white_uv();
    let flag = if vertical { 1.0 } else { 0.0 };
    self.push_quad(rect, uv, start, radius_px, flag, end, 3.0, 0.0);
  }

  fn drop_shadow(&mut self, rect: Rect, radius_px: f32, color: Color, alpha: f32) {
    let blur = 14.0 * self.scale;
    let spread = 1.5 * self.scale;
    let offset_y = 4.0 * self.scale;
    let shadow_rect = Rect::new(
      rect.x - spread,
      rect.y - spread + offset_y,
      rect.width + spread * 2.0,
      rect.height + spread * 2.0,
    );
    let uv = self.white_uv();
    self.push_quad(
      shadow_rect,
      uv,
      color.with_alpha(color.a * alpha),
      radius_px + spread + blur * 0.5,
      0.0,
      Color::TRANSPARENT,
      0.0,
      blur,
    );
  }

  fn textured_rect(&mut self, rect: Rect, region: AtlasRegion, color: Color, radius_px: f32) {
    let uv = region.uv(self.atlas.size);
    self.push_quad(
      rect,
      uv,
      color,
      radius_px,
      0.0,
      Color::TRANSPARENT,
      1.0,
      0.0,
    );
  }

  // -------------------------------------------------------------------
  // Glyphs and text
  // -------------------------------------------------------------------

  fn glyph_key(font_id: u32, ch: char, px: f32) -> (u32, char, u32) {
    (font_id, ch, (FontStore::quantize_px(px) * 4.0) as u32)
  }

  fn ensure_glyph(
    &mut self,
    gl: &glow::Context,
    fonts: &mut FontStore,
    font: Option<&str>,
    ch: char,
    px: f32,
  ) -> Option<CachedGlyph> {
    let px = FontStore::quantize_px(px);
    let entry = fonts.entry(font)?;
    let font_id = entry.id;
    let key = Self::glyph_key(font_id, ch, px);
    if let Some(glyph) = self.glyph_cache.get(&key) {
      self.stats.glyph_cache_hits += 1;
      return Some(*glyph);
    }
    let (metrics, bitmap) = fonts.entry(font)?.font.rasterize(ch, px);
    let mut region = None;
    if metrics.width > 0 && metrics.height > 0 && metrics.width <= 1000 && metrics.height <= 1000 {
      let mut rgba = Vec::with_capacity(bitmap.len() * 4);
      for coverage in &bitmap {
        rgba.extend_from_slice(&[255, 255, 255, *coverage]);
      }
      let (padded, pw, ph) = Atlas::padded(metrics.width as u32, metrics.height as u32, &rgba);
      if let Some(outer) = self.alloc_atlas(gl, pw, ph) {
        self.atlas.upload(gl, outer, &padded);
        region = Some(AtlasRegion {
          x: outer.x + 1,
          y: outer.y + 1,
          w: metrics.width as u32,
          h: metrics.height as u32,
        });
      }
    }
    let glyph = CachedGlyph {
      region,
      advance: metrics.advance_width,
      xmin: metrics.xmin as f32,
      ymin: metrics.ymin as f32,
      width: metrics.width as f32,
      height: metrics.height as f32,
    };
    self.glyph_cache.insert(key, glyph);
    self.stats.glyphs_rasterized += 1;
    Some(glyph)
  }

  #[allow(clippy::too_many_arguments)]
  fn draw_text(
    &mut self,
    gl: &glow::Context,
    fonts: &mut FontStore,
    text: &str,
    x: f32,
    baseline: f32,
    px: f32,
    color: Color,
    weight: FontWeight,
    alpha: f32,
    extra_offset: f32,
  ) -> f32 {
    let px = FontStore::quantize_px(px);
    let color = color.with_alpha(color.a * alpha);
    let overdraw = weight.overdraw();
    let mut pen_x = x + extra_offset;
    let start_x = pen_x;
    let font = self.active_font.clone();
    for ch in text.chars() {
      let Some(glyph) = self.ensure_glyph(gl, fonts, font.as_deref(), ch, px) else {
        break;
      };
      if let Some(region) = glyph.region {
        let gx = pen_x + glyph.xmin;
        let gy = baseline - glyph.ymin - glyph.height;
        let rect = Rect::new(gx, gy, glyph.width, glyph.height);
        self.textured_rect(rect, region, color, 0.0);
        if overdraw > 0.0 {
          let rect2 = Rect::new(gx + overdraw, gy, glyph.width, glyph.height);
          self.textured_rect(rect2, region, color.with_alpha(color.a * 0.85), 0.0);
        }
      }
      pen_x += glyph.advance;
    }
    pen_x - start_x
  }

  fn text_width(&self, fonts: &mut FontStore, text: &str, px: f32) -> f32 {
    fonts.line_width(self.active_font.as_deref(), text, px)
  }

  // -------------------------------------------------------------------
  // Node rendering
  // -------------------------------------------------------------------

  fn node_visual(node: &Node, state: Option<&NodeState>, now: Instant) -> Visual {
    let mut alpha = node.style.opacity.clamp(0.0, 1.0);
    let mut dx = 0.0f32;
    let mut dy = 0.0f32;
    let mut scale = 1.0f32;
    if let (Some(spec), Some(state)) = (node.animation, state) {
      if let Some(start) = state.anim_started {
        let elapsed =
          now.saturating_duration_since(start).as_secs_f32() * 1000.0 - spec.delay_ms as f32;
        let t = (elapsed / spec.duration_ms.max(1) as f32).clamp(0.0, 1.0);
        let e = spec.easing.apply(t);
        match spec.kind {
          AnimationKind::FadeIn => alpha *= e,
          AnimationKind::SlideInX(offset) => {
            alpha *= e;
            dx += offset * (1.0 - e);
          }
          AnimationKind::SlideInY(offset) => {
            alpha *= e;
            dy += offset * (1.0 - e);
          }
          AnimationKind::ScaleIn(from) => {
            alpha *= e;
            scale = lerp(from, 1.0, e);
          }
        }
      }
    }
    Visual {
      alpha: alpha.clamp(0.0, 1.0),
      dx,
      dy,
      scale,
    }
  }

  fn rect_phys(&self, rect: Rect, vis: &Visual) -> Rect {
    let s = self.scale;
    let mut out = Rect::new(
      rect.x * s + vis.dx * s,
      rect.y * s + vis.dy * s,
      rect.width * s,
      rect.height * s,
    );
    if (vis.scale - 1.0).abs() > 0.0001 {
      let (cx, cy) = out.center();
      let w = out.width * vis.scale;
      let h = out.height * vis.scale;
      out = Rect::new(cx - w * 0.5, cy - h * 0.5, w, h);
    }
    out
  }

  fn render_node(
    &mut self,
    gl: &glow::Context,
    node: &Node,
    ui: &Ui,
    fonts: &mut FontStore,
    inherited: Visual,
  ) {
    let theme = &ui.theme;
    let state = ui.state(node.id);
    let own = Self::node_visual(node, state, self.now);
    self.active_font = node.font.clone();
    let alpha = inherited.alpha * own.alpha;
    if alpha <= 0.002 {
      return;
    }
    let style = &node.style;
    let hover = state.map(|s| s.hover_t).unwrap_or(0.0);
    let press = state.map(|s| s.press_t).unwrap_or(0.0);
    let focused = ui.focused == Some(node.id);
    let s = self.scale;

    let own_vis = Visual {
      alpha: 1.0,
      dx: inherited.dx + own.dx,
      dy: inherited.dy + own.dy,
      scale: own.scale,
    };
    let child_vis = Visual {
      alpha,
      dx: inherited.dx + own.dx,
      dy: inherited.dy + own.dy,
      scale: 1.0,
    };
    let rect = self.rect_phys(node.layout.rect, &own_vis);
    let radius = style.radius * s;
    let pad_left = style.padding.left * s;
    let pad_top = style.padding.top * s;

    match &node.kind {
      WidgetKind::Column | WidgetKind::Grid { .. } => {
        if style.shadow {
          self.drop_shadow(rect, radius, theme.shadow, alpha);
        }
        if let Some((start, end, vertical)) = style.gradient {
          self.gradient_rect(rect, start.fade(alpha), end.fade(alpha), radius, vertical);
          if style.border_width > 0.0 {
            self.rounded_rect(
              rect,
              Color::TRANSPARENT.fade(alpha),
              radius,
              style.border_width * s,
              style.border_color.unwrap_or(theme.border).fade(alpha),
            );
          }
        } else if let Some(bg) = style.background {
          self.rounded_rect(
            rect,
            bg.fade(alpha),
            radius,
            style.border_width * s,
            style.border_color.unwrap_or(theme.border).fade(alpha),
          );
        } else if style.border_width > 0.0 {
          self.rounded_rect(
            rect,
            Color::TRANSPARENT.fade(alpha),
            radius,
            style.border_width * s,
            style.border_color.unwrap_or(theme.border).fade(alpha),
          );
        }
        let clipped = style.clip;
        if clipped {
          self.push_clip(gl, rect);
        }
        let mut children: Vec<&Node> = node.children.iter().collect();
        children.sort_by_key(|child| child.style.z_index);
        for child in children {
          self.render_node(gl, child, ui, fonts, child_vis);
        }
        if clipped {
          self.pop_clip(gl);
        }
      }
      WidgetKind::Panel => {
        if style.shadow {
          self.drop_shadow(rect, radius, theme.shadow, alpha);
        }
        if let Some((start, end, vertical)) = style.gradient {
          self.gradient_rect(rect, start.fade(alpha), end.fade(alpha), radius, vertical);
          self.rounded_rect(
            rect,
            Color::TRANSPARENT,
            radius,
            style.border_width.max(1.0) * s,
            style.border_color.unwrap_or(theme.border).fade(alpha),
          );
        } else {
          let bg = style.background.unwrap_or(theme.surface);
          self.rounded_rect(
            rect,
            bg.fade(alpha),
            radius,
            style.border_width.max(1.0) * s,
            style.border_color.unwrap_or(theme.border).fade(alpha),
          );
        }
        let clipped = style.clip;
        if clipped {
          self.push_clip(gl, rect);
        }
        let mut children: Vec<&Node> = node.children.iter().collect();
        children.sort_by_key(|child| child.style.z_index);
        for child in children {
          self.render_node(gl, child, ui, fonts, child_vis);
        }
        if clipped {
          self.pop_clip(gl);
        }
      }
      WidgetKind::Scroll { .. } => {
        if let Some((start, end, vertical)) = style.gradient {
          self.gradient_rect(rect, start.fade(alpha), end.fade(alpha), radius, vertical);
        } else if let Some(bg) = style.background {
          self.rounded_rect(
            rect,
            bg.fade(alpha),
            radius,
            style.border_width * s,
            style.border_color.unwrap_or(theme.border).fade(alpha),
          );
        }
        self.push_clip(gl, rect);
        let mut children: Vec<&Node> = node.children.iter().collect();
        children.sort_by_key(|child| child.style.z_index);
        for child in children {
          self.render_node(gl, child, ui, fonts, child_vis);
        }
        self.pop_clip(gl);
        if let Some(state) = state {
          let content_h = node.layout.content_height;
          let view_h = node.layout.rect.height;
          if content_h > view_h + 0.5 {
            let max_scroll = content_h - view_h;
            let track_top = rect.y + 4.0 * s;
            let track_h = (rect.height - 8.0 * s).max(1.0);
            let thumb_h = (track_h * (view_h / content_h)).clamp(24.0 * s, track_h);
            let frac = if max_scroll > 0.0 {
              (state.scroll / max_scroll).clamp(0.0, 1.0)
            } else {
              0.0
            };
            let thumb_top = track_top + (track_h - thumb_h) * frac;
            let thumb_x = rect.right() - 9.0 * s;
            let thumb_rect = Rect::new(thumb_x, thumb_top, 5.0 * s, thumb_h);
            let color = if hover > 0.1 {
              theme.scrollbar_hover
            } else {
              theme.scrollbar
            };
            self.rounded_rect(
              thumb_rect,
              color.fade(alpha),
              3.0 * s,
              0.0,
              Color::TRANSPARENT,
            );
          }
        }
      }
      WidgetKind::Spacer { .. } => {}
      WidgetKind::Separator => {
        let color = style.background.unwrap_or(theme.border);
        self.rounded_rect(rect, color.fade(alpha), 0.0, 0.0, Color::TRANSPARENT);
      }
      WidgetKind::Label {
        size,
        weight,
        color,
        align,
        ..
      } => {
        let color = color.unwrap_or(theme.text);
        let px = FontStore::quantize_px(size * s);
        let (ascent, line_h) = fonts.line_metrics(self.active_font.as_deref(), px);
        let text_x = rect.x + pad_left;
        let avail = (rect.width - style.padding.horizontal() * s).max(0.0);
        for (i, line) in node.layout.lines.iter().enumerate() {
          let baseline = rect.y + pad_top + ascent + i as f32 * line_h;
          let w = self.text_width(fonts, line, px);
          let line_x = match align {
            TextAlign::Left => text_x,
            TextAlign::Center => text_x + (avail - w) * 0.5,
            TextAlign::Right => text_x + avail - w,
          };
          self.draw_text(
            gl, fonts, line, line_x, baseline, px, color, *weight, alpha, 0.0,
          );
        }
      }
      WidgetKind::Button {
        label,
        kind,
        enabled,
        ..
      } => {
        let (base, hover_c, active_c, text_color, border_c) = if !*enabled {
          (
            theme.disabled_bg,
            theme.disabled_bg,
            theme.disabled_bg,
            theme.disabled_fg,
            theme.border,
          )
        } else {
          match kind {
            ButtonKind::Primary => (
              theme.accent,
              theme.accent_hover,
              theme.accent_active,
              theme.accent_text,
              Color::TRANSPARENT,
            ),
            ButtonKind::Secondary => (
              theme.surface_alt,
              theme.surface_hover,
              theme.surface_active,
              theme.text,
              theme.border,
            ),
            ButtonKind::Ghost => (
              Color::TRANSPARENT,
              theme.surface_hover,
              theme.surface_active,
              theme.text,
              Color::TRANSPARENT,
            ),
            ButtonKind::Danger => (
              theme.danger,
              theme.danger_hover,
              theme.danger,
              theme.danger_text,
              Color::TRANSPARENT,
            ),
          }
        };
        let (h, p) = if *enabled {
          (hover.clamp(0.0, 1.0), press.clamp(0.0, 1.0))
        } else {
          (0.0, 0.0)
        };
        let fill = base.mix(hover_c, h).mix(active_c, p * 0.85);
        let border = if matches!(kind, ButtonKind::Secondary) && *enabled {
          theme.border.mix(theme.border_strong, h)
        } else {
          border_c
        };
        let border_w = if (*enabled && matches!(kind, ButtonKind::Secondary)) || focused {
          1.0 * s
        } else if focused {
          2.0 * s
        } else {
          0.0
        };
        let border_color = if focused { theme.focus_ring } else { border };
        if fill.a > 0.001 || border_w > 0.0 {
          self.rounded_rect(
            rect,
            fill.fade(alpha),
            radius,
            border_w,
            border_color.fade(alpha),
          );
        }
        if focused && !matches!(kind, ButtonKind::Secondary) {
          // Extra outer focus ring for filled buttons.
          let ring = rect;
          self.rounded_rect(
            ring,
            Color::TRANSPARENT,
            radius,
            2.0 * s,
            theme.focus_ring.fade(alpha * 0.9),
          );
        }
        let px = FontStore::quantize_px(15.0 * s);
        let (ascent, line_h) = fonts.line_metrics(self.active_font.as_deref(), px);
        let text_w = self.text_width(fonts, label, px);
        let tx = rect.x + (rect.width - text_w) * 0.5;
        let ty = rect.y + (rect.height - line_h) * 0.5 + ascent;
        self.draw_text(
          gl,
          fonts,
          label,
          tx,
          ty,
          px,
          text_color,
          FontWeight::Semibold,
          alpha,
          0.0,
        );
      }
      WidgetKind::TextInput {
        placeholder,
        masked,
        ..
      } => {
        let state = state.cloned().unwrap_or_default();
        let show_caret = focused && ui.caret_visible(self.now);
        let preedit = if focused {
          ui.ime_preedit.as_deref()
        } else {
          None
        };
        self.render_text_field(
          gl,
          theme,
          fonts,
          node,
          &state,
          rect,
          placeholder,
          *masked,
          false,
          focused,
          hover,
          alpha,
          show_caret,
          preedit,
        );
      }
      WidgetKind::TextArea { placeholder, .. } => {
        let state = state.cloned().unwrap_or_default();
        let show_caret = focused && ui.caret_visible(self.now);
        let preedit = if focused {
          ui.ime_preedit.as_deref()
        } else {
          None
        };
        self.render_text_field(
          gl,
          theme,
          fonts,
          node,
          &state,
          rect,
          placeholder,
          false,
          true,
          focused,
          hover,
          alpha,
          show_caret,
          preedit,
        );
      }
      WidgetKind::Checkbox { label, .. } => {
        let checked = state.map(|s| s.checked).unwrap_or(false);
        let box_size = 18.0 * s;
        let box_rect = Rect::new(
          rect.x,
          rect.y + (rect.height - box_size) * 0.5,
          box_size,
          box_size,
        );
        let box_radius = 5.0 * s;
        let (bg, border) = if checked {
          (theme.accent.mix(theme.accent_hover, hover), theme.accent)
        } else {
          (
            theme.input_bg.mix(theme.surface_hover, hover),
            theme.border_strong,
          )
        };
        self.rounded_rect(
          box_rect,
          bg.fade(alpha),
          box_radius,
          1.5 * s,
          border.fade(alpha),
        );
        if focused {
          self.rounded_rect(
            box_rect,
            Color::TRANSPARENT,
            box_radius + 2.0 * s,
            2.0 * s,
            theme.focus_ring.fade(alpha * 0.8),
          );
        }
        if checked {
          if let Some(region) = self.ensure_icon(gl, Icon::Check) {
            let icon_rect = box_rect.inset(crate::geometry::Padding::all(2.0 * s));
            self.textured_rect(icon_rect, region, theme.accent_text.fade(alpha), 0.0);
          }
        }
        let px = FontStore::quantize_px(15.0 * s);
        let (ascent, line_h) = fonts.line_metrics(self.active_font.as_deref(), px);
        let tx = rect.x + 27.0 * s;
        let ty = rect.y + (rect.height - line_h) * 0.5 + ascent;
        self.draw_text(
          gl,
          fonts,
          label,
          tx,
          ty,
          px,
          theme.text,
          FontWeight::Regular,
          alpha,
          0.0,
        );
      }
      WidgetKind::Radio { label, .. } => {
        let selected = state.map(|s| s.selected).unwrap_or(false);
        let size = 18.0 * s;
        let circle_rect = Rect::new(rect.x, rect.y + (rect.height - size) * 0.5, size, size);
        let border = if selected {
          theme.accent.mix(theme.accent_hover, hover)
        } else {
          theme.border_strong
        };
        self.rounded_rect(
          circle_rect,
          theme.input_bg.fade(alpha),
          size * 0.5,
          1.5 * s,
          border.fade(alpha),
        );
        if selected {
          let dot = 8.0 * s;
          let dot_rect = Rect::new(
            circle_rect.x + (size - dot) * 0.5,
            circle_rect.y + (size - dot) * 0.5,
            dot,
            dot,
          );
          self.rounded_rect(
            dot_rect,
            theme.accent.fade(alpha),
            dot * 0.5,
            0.0,
            Color::TRANSPARENT,
          );
        }
        if focused {
          self.rounded_rect(
            circle_rect,
            Color::TRANSPARENT,
            size * 0.5 + 2.0 * s,
            2.0 * s,
            theme.focus_ring.fade(alpha * 0.8),
          );
        }
        let px = FontStore::quantize_px(15.0 * s);
        let (ascent, line_h) = fonts.line_metrics(self.active_font.as_deref(), px);
        let tx = rect.x + 27.0 * s;
        let ty = rect.y + (rect.height - line_h) * 0.5 + ascent;
        self.draw_text(
          gl,
          fonts,
          label,
          tx,
          ty,
          px,
          theme.text,
          FontWeight::Regular,
          alpha,
          0.0,
        );
      }
      WidgetKind::Dropdown { options, .. } => {
        let state = state.cloned().unwrap_or_default();
        let open = state.dropdown_open;
        let border = if open || focused {
          theme.accent
        } else {
          theme.border.mix(theme.border_strong, hover)
        };
        self.rounded_rect(
          rect,
          theme.surface_alt.fade(alpha),
          radius,
          (if open || focused { 2.0 } else { 1.0 }) * s,
          border.fade(alpha),
        );
        let selected = options.get(state.index).map(String::as_str).unwrap_or("");
        let px = FontStore::quantize_px(15.0 * s);
        let (ascent, line_h) = fonts.line_metrics(self.active_font.as_deref(), px);
        let baseline = rect.y + (rect.height - line_h) * 0.5 + ascent;
        let text_left = rect.x + 12.0 * s;
        let inner = Rect::new(
          rect.x + 2.0 * s,
          rect.y + 2.0 * s,
          (rect.width - 4.0 * s).max(0.0),
          (rect.height - 4.0 * s).max(0.0),
        );
        self.push_clip(gl, inner);
        self.draw_text(
          gl,
          fonts,
          selected,
          text_left,
          baseline,
          px,
          theme.text,
          FontWeight::Regular,
          alpha,
          0.0,
        );
        self.pop_clip(gl);
        if let Some(region) = self.ensure_icon(gl, Icon::ChevronDown) {
          let icon_size = 14.0 * s;
          let icon_rect = Rect::new(
            rect.right() - icon_size - 12.0 * s,
            rect.y + (rect.height - icon_size) * 0.5,
            icon_size,
            icon_size,
          );
          self.textured_rect(icon_rect, region, theme.text_muted.fade(alpha), 0.0);
        }
      }
      WidgetKind::Image { source, fit, .. } => {
        if let Some(region) = self.ensure_image(gl, node.id, source) {
          let rw = region.w.max(1) as f32;
          let rh = region.h.max(1) as f32;
          let draw_rect = match fit {
            ImageFit::Stretch => rect,
            ImageFit::Contain => {
              let scale = (rect.width / rw).min(rect.height / rh);
              let w = rw * scale;
              let h = rh * scale;
              Rect::new(
                rect.x + (rect.width - w) * 0.5,
                rect.y + (rect.height - h) * 0.5,
                w,
                h,
              )
            }
            ImageFit::Cover => {
              let scale = (rect.width / rw).max(rect.height / rh);
              let w = rw * scale;
              let h = rh * scale;
              Rect::new(
                rect.x + (rect.width - w) * 0.5,
                rect.y + (rect.height - h) * 0.5,
                w,
                h,
              )
            }
          };
          let cover = *fit == ImageFit::Cover;
          if cover {
            self.push_clip(gl, rect);
          }
          self.textured_rect(
            draw_rect,
            region,
            Color::WHITE.with_alpha(alpha),
            if cover { 0.0 } else { radius },
          );
          if cover {
            self.pop_clip(gl);
          }
        }
      }
      WidgetKind::Icon { icon, color, .. } => {
        if let Some(region) = self.ensure_icon(gl, *icon) {
          let tint = color.unwrap_or(theme.text);
          self.textured_rect(rect, region, tint.with_alpha(tint.a * alpha), 0.0);
        }
      }
      WidgetKind::Switch { label, .. } => {
        let checked = state.map(|s| s.checked).unwrap_or(false);
        let t = state
          .map(|s| s.toggle_t)
          .unwrap_or(if checked { 1.0 } else { 0.0 })
          .clamp(0.0, 1.0);
        let track_w = 38.0 * s;
        let track_h = 22.0 * s;
        let track = Rect::new(
          rect.x,
          rect.y + (rect.height - track_h) * 0.5,
          track_w,
          track_h,
        );
        let off_bg = theme.surface_active;
        let on_bg = theme.accent.mix(theme.accent_hover, hover.clamp(0.0, 1.0));
        let bg = off_bg.mix(on_bg, t);
        let border = if checked {
          theme.accent
        } else {
          theme.border_strong
        };
        self.rounded_rect(
          track,
          bg.fade(alpha),
          track_h * 0.5,
          1.5 * s,
          border.fade(alpha),
        );
        if focused {
          self.rounded_rect(
            track,
            Color::TRANSPARENT,
            track_h * 0.5 + 2.0 * s,
            2.0 * s,
            theme.focus_ring.fade(alpha * 0.8),
          );
        }
        let knob_d = 16.0 * s;
        let knob_x = track.x + 3.0 * s + (track_w - knob_d - 6.0 * s) * t;
        let knob = Rect::new(knob_x, track.y + (track_h - knob_d) * 0.5, knob_d, knob_d);
        self.rounded_rect(
          knob,
          theme.accent_text.fade(alpha),
          knob_d * 0.5,
          0.0,
          Color::TRANSPARENT,
        );
        let px = FontStore::quantize_px(15.0 * s);
        let (ascent, line_h) = fonts.line_metrics(self.active_font.as_deref(), px);
        let baseline = rect.y + (rect.height - line_h) * 0.5 + ascent;
        self.draw_text(
          gl,
          fonts,
          label,
          rect.x + 47.0 * s,
          baseline,
          px,
          theme.text,
          FontWeight::Regular,
          alpha,
          0.0,
        );
      }
      WidgetKind::Slider { min, max, .. } => {
        let state = state.cloned().unwrap_or_default();
        let value = state.slider_value.clamp(*min, *max);
        let frac = if *max > *min {
          (value - *min) / (*max - *min)
        } else {
          0.0
        };
        let track_left = rect.x + 8.0 * s;
        let track_w = (rect.width - 16.0 * s).max(1.0);
        let cy = rect.y + rect.height * 0.5;
        let track_h = 5.0 * s;
        let track = Rect::new(track_left, cy - track_h * 0.5, track_w, track_h);
        self.rounded_rect(
          track,
          theme.surface_active.fade(alpha),
          track_h * 0.5,
          0.0,
          Color::TRANSPARENT,
        );
        let fill_w = track_w * frac;
        if fill_w > 0.5 {
          let fill = Rect::new(track_left, cy - track_h * 0.5, fill_w, track_h);
          self.rounded_rect(
            fill,
            theme
              .accent
              .mix(theme.accent_hover, hover.clamp(0.0, 1.0))
              .fade(alpha),
            track_h * 0.5,
            0.0,
            Color::TRANSPARENT,
          );
        }
        let knob_d = 16.0 * s;
        let knob_x = track_left + track_w * frac - knob_d * 0.5;
        let knob = Rect::new(knob_x, cy - knob_d * 0.5, knob_d, knob_d);
        if focused {
          self.rounded_rect(
            knob,
            Color::TRANSPARENT,
            knob_d * 0.5 + 2.0 * s,
            2.0 * s,
            theme.focus_ring.fade(alpha * 0.8),
          );
        }
        self.rounded_rect(
          knob,
          theme.accent_text.mix(theme.accent, 0.15).fade(alpha),
          knob_d * 0.5,
          2.0 * s,
          theme.accent.fade(alpha),
        );
      }
      WidgetKind::Progress { value } => {
        let v = value.clamp(0.0, 1.0);
        self.rounded_rect(
          rect,
          theme.surface_active.fade(alpha),
          rect.height * 0.5,
          0.0,
          Color::TRANSPARENT,
        );
        if v > 0.0 {
          let fill_w = rect.width * v;
          let fill = Rect::new(
            rect.x,
            rect.y,
            fill_w.max(rect.height.min(fill_w)),
            rect.height,
          );
          self.rounded_rect(
            fill,
            theme.accent.fade(alpha),
            rect.height * 0.5,
            0.0,
            Color::TRANSPARENT,
          );
        }
      }
      WidgetKind::Tabs { tabs, .. } => {
        let state = state.cloned().unwrap_or_default();
        let px = FontStore::quantize_px(15.0 * s);
        let (ascent, line_h) = fonts.line_metrics(self.active_font.as_deref(), px);
        let baseline = rect.y + (rect.height - line_h) * 0.5 + ascent;
        let mut x = rect.x;
        for (i, tab) in tabs.iter().enumerate() {
          let text_w = fonts.line_width(self.active_font.as_deref(), tab, px);
          let tab_w = text_w + 24.0 * s;
          let tab_rect = Rect::new(x, rect.y, tab_w, rect.height);
          let selected = state.index == i;
          if selected {
            self.rounded_rect(
              tab_rect,
              theme.surface_hover.fade(alpha),
              8.0 * s,
              1.0 * s,
              theme.border.fade(alpha),
            );
          } else if hover > 0.05 && focused {
            self.rounded_rect(
              tab_rect,
              theme.surface_hover.fade(alpha * hover * 0.5),
              8.0 * s,
              0.0,
              Color::TRANSPARENT,
            );
          }
          self.draw_text(
            gl,
            fonts,
            tab,
            x + 12.0 * s,
            baseline,
            px,
            if selected {
              theme.text
            } else {
              theme.text_muted
            },
            if selected {
              FontWeight::Semibold
            } else {
              FontWeight::Regular
            },
            alpha,
            0.0,
          );
          x += tab_w + 4.0 * s;
        }
      }
      WidgetKind::Collapsible { title, .. } => {
        let open = state.map(|s| s.open).unwrap_or(false);
        let header_h = 36.0 * s;
        if hover > 0.01 {
          let hb = Rect::new(
            rect.x + 2.0 * s,
            rect.y + 2.0 * s,
            (rect.width - 4.0 * s).max(0.0),
            header_h - 4.0 * s,
          );
          self.rounded_rect(
            hb,
            theme.surface_hover.fade(alpha * hover.clamp(0.0, 1.0)),
            6.0 * s,
            0.0,
            Color::TRANSPARENT,
          );
        }
        if let Some(region) = self.ensure_icon(
          gl,
          if open {
            Icon::ChevronDown
          } else {
            Icon::ChevronRight
          },
        ) {
          let icon_size = 14.0 * s;
          let icon_rect = Rect::new(
            rect.x + node.style.padding.left * s,
            rect.y + (header_h - icon_size) * 0.5,
            icon_size,
            icon_size,
          );
          self.textured_rect(icon_rect, region, theme.text_muted.fade(alpha), 0.0);
        }
        let px = FontStore::quantize_px(15.0 * s);
        let (ascent, line_h) = fonts.line_metrics(self.active_font.as_deref(), px);
        let baseline = rect.y + (header_h - line_h) * 0.5 + ascent;
        self.draw_text(
          gl,
          fonts,
          title,
          rect.x + (node.style.padding.left + 22.0) * s,
          baseline,
          px,
          theme.text,
          FontWeight::Semibold,
          alpha,
          0.0,
        );
        if open {
          let mut children: Vec<&Node> = node.children.iter().collect();
          children.sort_by_key(|child| child.style.z_index);
          for child in children {
            self.render_node(gl, child, ui, fonts, child_vis);
          }
        }
      }
      WidgetKind::Spinner { .. } => {
        let elapsed = self
          .now
          .saturating_duration_since(self.started)
          .as_secs_f32();
        let (cx, cy) = rect.center();
        let radius = (rect.width * 0.5 - 3.0 * s).max(1.0);
        let dots = 10usize;
        let rotation = elapsed * 2.6;
        for i in 0..dots {
          let angle = rotation + i as f32 / dots as f32 * std::f32::consts::TAU;
          let (sin, cos) = angle.sin_cos();
          let dot_size = 4.0 * s;
          let dot = Rect::new(
            cx + cos * radius - dot_size * 0.5,
            cy + sin * radius - dot_size * 0.5,
            dot_size,
            dot_size,
          );
          let alpha_i = 0.15 + 0.85 * (((i as f32) / dots as f32 + elapsed * 1.5) % 1.0);
          self.rounded_rect(
            dot,
            theme.accent.with_alpha(alpha_i * alpha),
            dot_size * 0.5,
            0.0,
            Color::TRANSPARENT,
          );
        }
      }
    }
  }

  #[allow(clippy::too_many_arguments)]
  fn render_text_field(
    &mut self,
    gl: &glow::Context,
    theme: &Theme,
    fonts: &mut FontStore,
    node: &Node,
    state: &NodeState,
    rect: Rect,
    placeholder: &str,
    masked: bool,
    multiline: bool,
    focused: bool,
    hover: f32,
    alpha: f32,
    show_caret: bool,
    preedit: Option<&str>,
  ) {
    let s = self.scale;
    let radius = node.style.radius * s;
    let pad = node.style.padding;
    let bg = theme.input_bg;
    let border_color = if focused {
      theme.accent
    } else {
      theme.border.mix(theme.border_strong, hover)
    };
    let border_w = if focused { 2.0 * s } else { 1.0 * s };
    self.rounded_rect(
      rect,
      bg.fade(alpha),
      radius,
      border_w,
      border_color.fade(alpha),
    );
    if focused {
      self.rounded_rect(
        rect,
        Color::TRANSPARENT,
        radius + 2.0 * s,
        2.0 * s,
        theme.focus_ring.fade(alpha * 0.7),
      );
    }
    let px = FontStore::quantize_px(15.0 * s);
    let (ascent, line_h) = fonts.line_metrics(self.active_font.as_deref(), px);
    let inner_rect = Rect::new(
      rect.x + 2.0 * s,
      rect.y + 2.0 * s,
      (rect.width - 4.0 * s).max(0.0),
      (rect.height - 4.0 * s).max(0.0),
    );
    let selection = Ui::selection_range(state);

    if !multiline {
      let text_left = rect.x + pad.left * s;
      let display: String = if masked {
        state.text.chars().map(|_| '•').collect()
      } else {
        state.text.clone()
      };
      let cursor_chars = state.text[..state.cursor.min(state.text.len())]
        .chars()
        .count();
      let cursor_x_phys = {
        let prefix: String = display.chars().take(cursor_chars).collect();
        fonts.line_width(self.active_font.as_deref(), &prefix, px)
      };
      let active_font = self.active_font.clone();
      let preedit_w = preedit
        .map(|p| fonts.line_width(active_font.as_deref(), p, px))
        .unwrap_or(0.0);
      let visible_w = (inner_rect.width - pad.horizontal() * s).max(1.0);
      let scroll_x = (cursor_x_phys + preedit_w - visible_w + 4.0 * s).max(0.0);
      let baseline = rect.y + (rect.height - line_h) * 0.5 + ascent;
      self.push_clip(gl, inner_rect);
      if let Some((sel_s, sel_e)) = selection {
        let count_up_to =
          |byte_idx: usize| state.text[..byte_idx.min(state.text.len())].chars().count();
        let width_to = |fonts: &mut FontStore, chars: usize| {
          let prefix: String = display.chars().take(chars).collect();
          fonts.line_width(self.active_font.as_deref(), &prefix, px)
        };
        let x1 = text_left - scroll_x + width_to(fonts, count_up_to(sel_s));
        let x2 = text_left - scroll_x + width_to(fonts, count_up_to(sel_e));
        if x2 > x1 {
          let sel_rect = Rect::new(x1, rect.y + (rect.height - line_h) * 0.5, x2 - x1, line_h);
          self.rounded_rect(
            sel_rect,
            theme.accent.with_alpha(0.35 * alpha),
            2.0 * s,
            0.0,
            Color::TRANSPARENT,
          );
        }
      }
      if state.text.is_empty() {
        self.draw_text(
          gl,
          fonts,
          placeholder,
          text_left,
          baseline,
          px,
          theme.text_muted,
          FontWeight::Regular,
          alpha,
          0.0,
        );
      } else {
        self.draw_text(
          gl,
          fonts,
          &display,
          text_left - scroll_x,
          baseline,
          px,
          theme.text,
          FontWeight::Regular,
          alpha,
          0.0,
        );
      }
      if let Some(p) = preedit {
        let px_x = text_left - scroll_x + cursor_x_phys + 1.0 * s;
        self.draw_text(
          gl,
          fonts,
          p,
          px_x,
          baseline,
          px,
          theme.accent,
          FontWeight::Regular,
          alpha,
          0.0,
        );
        let underline = Rect::new(px_x, baseline + 2.0 * s, preedit_w.max(1.0), 1.5 * s);
        self.rounded_rect(
          underline,
          theme.accent.fade(alpha),
          0.5 * s,
          0.0,
          Color::TRANSPARENT,
        );
      }
      if show_caret {
        let caret_x = text_left - scroll_x
          + cursor_x_phys
          + if preedit.is_some() {
            preedit_w + 2.0 * s
          } else {
            0.0
          };
        let caret = Rect::new(
          caret_x,
          rect.y + (rect.height - line_h) * 0.5,
          1.6 * s,
          line_h,
        );
        self.rounded_rect(
          caret,
          theme.text.fade(alpha),
          1.0 * s,
          0.0,
          Color::TRANSPARENT,
        );
      }
      self.pop_clip(gl);
    } else {
      let lines = crate::ui::visual_lines(&state.text);
      let visible_lines = ((inner_rect.height - pad.vertical() * s) / line_h)
        .floor()
        .max(1.0) as usize;
      let cursor = state.cursor.min(state.text.len());
      let cursor_line = lines
        .iter()
        .rposition(|(start, _)| *start <= cursor)
        .unwrap_or(0);
      let first_line = if cursor_line >= visible_lines {
        cursor_line + 1 - visible_lines
      } else {
        0
      };
      let content_x = rect.x + pad.left * s;
      let content_top = rect.y + pad.top * s - first_line as f32 * line_h;
      self.push_clip(gl, inner_rect);
      if state.text.is_empty() {
        self.draw_text(
          gl,
          fonts,
          placeholder,
          content_x,
          content_top + ascent,
          px,
          theme.text_muted,
          FontWeight::Regular,
          alpha,
          0.0,
        );
      } else {
        for (i, (line_start, line)) in lines.iter().enumerate() {
          let baseline = content_top + i as f32 * line_h + ascent;
          if baseline < rect.y - line_h || baseline > rect.bottom() + line_h {
            continue;
          }
          if let Some((sel_s, sel_e)) = selection {
            let line_end = *line_start + line.len();
            let s0 = sel_s.max(*line_start);
            let e0 = sel_e.min(line_end);
            if e0 > s0 {
              let x1 = content_x
                + fonts.line_width(
                  self.active_font.as_deref(),
                  &state.text[*line_start..s0],
                  px,
                );
              let x2 = content_x
                + fonts.line_width(
                  self.active_font.as_deref(),
                  &state.text[*line_start..e0],
                  px,
                );
              self.rounded_rect(
                Rect::new(x1, baseline - ascent, (x2 - x1).max(1.0), line_h),
                theme.accent.with_alpha(0.35 * alpha),
                2.0 * s,
                0.0,
                Color::TRANSPARENT,
              );
            }
          }
          self.draw_text(
            gl,
            fonts,
            line,
            content_x,
            baseline,
            px,
            theme.text,
            FontWeight::Regular,
            alpha,
            0.0,
          );
        }
      }
      let active_font = self.active_font.clone();
      let preedit_w = preedit
        .map(|p| fonts.line_width(active_font.as_deref(), p, px))
        .unwrap_or(0.0);
      if let Some(p) = preedit {
        if let Some((line_start, line)) = lines.get(cursor_line) {
          let mut col = state.cursor.saturating_sub(*line_start).min(line.len());
          while col > 0 && !line.is_char_boundary(col) {
            col -= 1;
          }
          let cx = content_x + fonts.line_width(active_font.as_deref(), &line[..col], px);
          let cy = content_top + cursor_line as f32 * line_h;
          self.draw_text(
            gl,
            fonts,
            p,
            cx + 1.0 * s,
            cy + ascent,
            px,
            theme.accent,
            FontWeight::Regular,
            alpha,
            0.0,
          );
          let underline = Rect::new(
            cx + 1.0 * s,
            cy + ascent + 2.0 * s,
            preedit_w.max(1.0),
            1.5 * s,
          );
          self.rounded_rect(
            underline,
            theme.accent.fade(alpha),
            0.5 * s,
            0.0,
            Color::TRANSPARENT,
          );
        }
      }
      if show_caret {
        if let Some((line_start, line)) = lines.get(cursor_line) {
          let mut col = state.cursor.saturating_sub(*line_start).min(line.len());
          while col > 0 && !line.is_char_boundary(col) {
            col -= 1;
          }
          let cx = content_x
            + fonts.line_width(active_font.as_deref(), &line[..col], px)
            + if preedit.is_some() {
              preedit_w + 2.0 * s
            } else {
              0.0
            };
          let cy = content_top + cursor_line as f32 * line_h;
          self.rounded_rect(
            Rect::new(cx, cy + 1.0 * s, 1.6 * s, line_h),
            theme.text.fade(alpha),
            1.0 * s,
            0.0,
            Color::TRANSPARENT,
          );
        }
      }
      self.pop_clip(gl);
    }
  }

  fn reset_atlas(&mut self, gl: &glow::Context) {
    log::warn!("tauri-ui: texture atlas is full; resetting atlas caches");
    unsafe {
      gl.delete_texture(self.atlas.texture);
    }
    match Atlas::new(gl, self.atlas_size) {
      Ok(atlas) => self.atlas = atlas,
      Err(err) => log::error!("tauri-ui: failed to recreate atlas: {err}"),
    }
    self.glyph_cache.clear();
    self.icon_cache.clear();
    self.image_cache.clear();
  }

  fn alloc_atlas(&mut self, gl: &glow::Context, width: u32, height: u32) -> Option<AtlasRegion> {
    if let Some(region) = self.atlas.alloc(width, height) {
      return Some(region);
    }
    self.reset_atlas(gl);
    self.atlas.alloc(width, height)
  }

  fn ensure_icon(&mut self, gl: &glow::Context, icon: Icon) -> Option<AtlasRegion> {
    if let Some(region) = self.icon_cache.get(&icon) {
      return Some(*region);
    }
    let size = icons::ICON_SIZE;
    let rgba = icons::rasterize(icon);
    let region = self.alloc_atlas(gl, size, size)?;
    self.atlas.upload(gl, region, &rgba);
    self.icon_cache.insert(icon, region);
    Some(region)
  }

  fn ensure_image(
    &mut self,
    gl: &glow::Context,
    id: WidgetId,
    source: &ImageSource,
  ) -> Option<AtlasRegion> {
    let key = source.cache_key();
    if let Some(cached) = self.image_cache.get(&id) {
      if cached.key == key {
        return cached.region;
      }
    }
    let decoded: Result<(Vec<u8>, u32, u32), String> = (|| match source {
      ImageSource::File(path) => {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let img = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
        let rgba = img.to_rgba8();
        let (w, h) = (rgba.width(), rgba.height());
        Ok((rgba.into_raw(), w, h))
      }
      ImageSource::Bytes { data, .. } => {
        let img = image::load_from_memory(data).map_err(|e| e.to_string())?;
        let rgba = img.to_rgba8();
        let (w, h) = (rgba.width(), rgba.height());
        Ok((rgba.into_raw(), w, h))
      }
      ImageSource::Rgba {
        width,
        height,
        pixels,
      } => {
        if pixels.len() != (*width as usize) * (*height as usize) * 4 {
          return Err("RGBA pixel buffer has an unexpected length".to_string());
        }
        Ok((pixels.as_ref().clone(), *width, *height))
      }
    })();
    let region = match decoded {
      Ok((rgba, width, height)) => {
        if width > self.atlas.size - 4 || height > self.atlas.size - 4 {
          log::warn!(
            "tauri-ui: image {width}x{height} exceeds the atlas size ({}); skipping",
            self.atlas.size
          );
          self
            .image_cache
            .insert(id, CachedImage { key, region: None });
          return None;
        }
        match self.alloc_atlas(gl, width, height) {
          Some(region) => {
            self.atlas.upload(gl, region, &rgba);
            self.stats.images_loaded += 1;
            self.image_cache.insert(
              id,
              CachedImage {
                key,
                region: Some(region),
              },
            );
            Some(region)
          }
          None => {
            log::warn!("tauri-ui: texture atlas is full; cannot upload image");
            self
              .image_cache
              .insert(id, CachedImage { key, region: None });
            None
          }
        }
      }
      Err(err) => {
        log::warn!("tauri-ui: failed to decode image: {err}");
        self
          .image_cache
          .insert(id, CachedImage { key, region: None });
        None
      }
    };
    region
  }

  // -------------------------------------------------------------------
  // Overlays
  // -------------------------------------------------------------------

  fn draw_overlays(&mut self, gl: &glow::Context, ui: &Ui, fonts: &mut FontStore) {
    self.active_font = None;
    let theme = &ui.theme;
    let s = self.scale;

    if let Some(overlay) = &ui.dropdown_overlay {
      let state = ui.state(overlay.node_id);
      let open_t = state.map(|st| st.open_t).unwrap_or(1.0).clamp(0.0, 1.0);
      let alpha = open_t.max(0.05);
      let offset_y = (1.0 - open_t) * -6.0 * s;
      let overlay_vis = Visual {
        dy: offset_y / s,
        ..Default::default()
      };
      let rect = self.rect_phys(overlay.rect, &overlay_vis);
      self.drop_shadow(rect, 10.0 * s, theme.shadow, alpha);
      self.rounded_rect(
        rect,
        theme.surface.fade(alpha),
        10.0 * s,
        1.0 * s,
        theme.border.fade(alpha),
      );
      let px = FontStore::quantize_px(15.0 * s);
      let (ascent, line_h) = fonts.line_metrics(self.active_font.as_deref(), px);
      let index = state.map(|st| st.index).unwrap_or(0);
      let hovered = state.and_then(|st| st.hovered_option);
      let options = match ui.node(overlay.node_id).map(|n| &n.kind) {
        Some(WidgetKind::Dropdown { options, .. }) => options,
        _ => return,
      };
      for (i, option) in options.iter().enumerate() {
        let Some(opt_rect) = overlay.option_rects.get(i) else {
          continue;
        };
        let opt_phys = self.rect_phys(*opt_rect, &overlay_vis);
        if hovered == Some(i) {
          self.rounded_rect(
            opt_phys,
            theme.surface_hover.fade(alpha),
            6.0 * s,
            0.0,
            Color::TRANSPARENT,
          );
        }
        let color = if i == index {
          theme.accent_hover
        } else {
          theme.text
        };
        let baseline = opt_phys.y + (opt_phys.height - line_h) * 0.5 + ascent;
        let weight = if i == index {
          FontWeight::Semibold
        } else {
          FontWeight::Regular
        };
        self.draw_text(
          gl,
          fonts,
          option,
          opt_phys.x + 10.0 * s,
          baseline,
          px,
          color,
          weight,
          alpha,
          0.0,
        );
      }
      let _ = overlay.node_id;
      return;
    }

    if let Some(menu) = &ui.menu_overlay {
      let rect = self.rect_phys(menu.rect, &Visual::default());
      self.drop_shadow(rect, 10.0 * s, theme.shadow, 1.0);
      self.rounded_rect(
        rect,
        theme.surface.fade(1.0),
        8.0 * s,
        1.0 * s,
        theme.border,
      );
      let px = FontStore::quantize_px(14.0 * s);
      let (ascent, line_h) = fonts.line_metrics(self.active_font.as_deref(), px);
      for (i, item) in menu.items.iter().enumerate() {
        let Some(item_rect) = menu.item_rects.get(i) else {
          continue;
        };
        let item_phys = self.rect_phys(*item_rect, &Visual::default());
        if item.separator {
          let line = Rect::new(
            item_phys.x + 4.0 * s,
            item_phys.y + item_phys.height * 0.5,
            (item_phys.width - 8.0 * s).max(0.0),
            1.0 * s,
          );
          self.rounded_rect(line, theme.border, 0.0, 0.0, Color::TRANSPARENT);
          continue;
        }
        let hovered = menu.hovered == Some(i) && item.enabled;
        if hovered {
          self.rounded_rect(
            item_phys,
            theme.surface_hover,
            5.0 * s,
            0.0,
            Color::TRANSPARENT,
          );
        }
        let color = if item.enabled {
          theme.text
        } else {
          theme.text_disabled
        };
        let baseline = item_phys.y + (item_phys.height - line_h) * 0.5 + ascent;
        let mut label_x = item_phys.x + 10.0 * s;
        if let Some(checked) = item.checked {
          if checked {
            if let Some(region) = self.ensure_icon(gl, Icon::Check) {
              let icon_size = 14.0 * s;
              let icon_rect = Rect::new(
                item_phys.x + 8.0 * s,
                item_phys.y + (item_phys.height - icon_size) * 0.5,
                icon_size,
                icon_size,
              );
              self.textured_rect(icon_rect, region, theme.accent, 0.0);
            }
          }
          label_x += 22.0 * s;
        }
        self.draw_text(
          gl,
          fonts,
          &item.label,
          label_x,
          baseline,
          px,
          color,
          FontWeight::Regular,
          1.0,
          0.0,
        );
      }
      return;
    }

    if let Some(tip) = &ui.tooltip_overlay {
      let rect = self.rect_phys(tip.rect, &Visual::default());
      self.drop_shadow(rect, 6.0 * s, theme.shadow, 1.0);
      self.rounded_rect(
        rect,
        theme.tooltip_bg.fade(0.97),
        6.0 * s,
        1.0 * s,
        theme.border,
      );
      let px = FontStore::quantize_px(13.0 * s);
      let (ascent, line_h) = fonts.line_metrics(self.active_font.as_deref(), px);
      let baseline = rect.y + (rect.height - line_h) * 0.5 + ascent;
      self.draw_text(
        gl,
        fonts,
        &tip.text,
        rect.x + 9.0 * s,
        baseline,
        px,
        theme.tooltip_text,
        FontWeight::Regular,
        1.0,
        0.0,
      );
    }
  }
}
