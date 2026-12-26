// Copyright 2019-2024 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! Font discovery, fallback chains, shaping, measurement and line wrapping.

use std::{
  collections::{HashMap, VecDeque},
  path::{Path, PathBuf},
  sync::{Arc, Mutex, OnceLock},
};

use fontdue::{Font, FontSettings};
use rustybuzz::{Direction, Face, UnicodeBuffer};

/// Shared, thread-safe font store. The UI tree uses it for layout and the
/// OpenGL renderer uses the same instance to rasterize glyphs into its atlas.
pub type SharedFonts = Arc<Mutex<FontStore>>;

pub(crate) struct FontEntry {
  pub name: String,
  pub id: u32,
  pub font: Font,
  pub data: Vec<u8>,
  /// Whether this font may contain color emoji bitmaps/outlines.
  pub color_candidate: bool,
}

/// A positioned glyph produced by the shaping pipeline.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ShapedGlyph {
  pub font_id: u32,
  pub glyph_id: u16,
  /// Absolute X offset from the start of the shaped line, in physical pixels.
  pub x: f32,
  /// Vertical offset from the baseline (positive moves down), physical pixels.
  pub y: f32,
}

/// Registry of fonts available to the UI engine.
pub struct FontStore {
  entries: Vec<FontEntry>,
  default: Option<usize>,
  /// Cached advance widths keyed by `(font id, char, quarter pixel size)`.
  advances: HashMap<(u32, char, u32), f32>,
  /// Fallback metrics when no system font is available.
  fallback_only: bool,
  /// Fonts loaded lazily when a glyph is missing from the registered fonts.
  fallback_queue: VecDeque<(String, Arc<Vec<u8>>)>,
}

impl std::fmt::Debug for FontStore {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("FontStore")
      .field("fonts", &self.names())
      .field("default", &self.default.map(|i| &self.entries[i].name))
      .finish()
  }
}

impl Default for FontStore {
  fn default() -> Self {
    Self::new()
  }
}

impl FontStore {
  /// Creates a font store and loads the platform default and fallback fonts
  /// (including a color emoji font when available).
  pub fn new() -> Self {
    let mut store = Self {
      entries: Vec::new(),
      default: None,
      advances: HashMap::new(),
      fallback_only: false,
      fallback_queue: VecDeque::new(),
    };
    if let Some((name, data)) = discover_system_font() {
      if let Err(err) = store.register(name.clone(), data) {
        log::warn!("tauri-ui: failed to load system font `{name}`: {err}");
      } else {
        store.set_default(&name);
      }
    } else {
      log::warn!(
        "tauri-ui: no system font found; labels render using a fallback layout. \
         Use `Ui::load_font` to register a font file."
      );
    }
    for (name, data) in discover_fallback_fonts() {
      if store.entries.iter().any(|e| e.name == *name) {
        continue;
      }
      store.fallback_queue.push_back((name, data));
    }
    store.fallback_only = store.default.is_none();
    store
  }

  /// Returns the registered font names.
  pub fn names(&self) -> Vec<String> {
    self.entries.iter().map(|e| e.name.clone()).collect()
  }

  /// Whether a usable font is registered.
  pub fn has_font(&self) -> bool {
    self.default.is_some()
  }

  /// Registers a font from raw TTF/OTF bytes.
  pub fn register(&mut self, name: String, data: Vec<u8>) -> Result<(), String> {
    if self.entries.iter().any(|e| e.name == name) {
      return Ok(());
    }
    let font =
      Font::from_bytes(data.clone(), FontSettings::default()).map_err(|e| e.to_string())?;
    let lower = name.to_ascii_lowercase();
    let color_candidate =
      lower.contains("emoji") || lower.contains("seguiemj") || lower.contains("notocoloremoji");
    let id = self.entries.len() as u32;
    self.entries.push(FontEntry {
      name,
      id,
      font,
      data,
      color_candidate,
    });
    Ok(())
  }

  /// Sets the default font by name.
  pub fn set_default(&mut self, name: &str) {
    if let Some(idx) = self.entries.iter().position(|e| e.name == name) {
      self.default = Some(idx);
      self.fallback_only = false;
      self.advances.clear();
    }
  }

  /// Returns the default font name, if any.
  pub fn default_font(&self) -> Option<&str> {
    self.default.map(|i| self.entries[i].name.as_str())
  }

  pub(crate) fn entry(&self, name: Option<&str>) -> Option<&FontEntry> {
    if let Some(name) = name {
      if let Some(e) = self.entries.iter().find(|e| e.name == name) {
        return Some(e);
      }
    }
    self.default.map(|i| &self.entries[i])
  }

  pub(crate) fn entry_by_id(&self, font_id: u32) -> Option<&FontEntry> {
    self.entries.get(font_id as usize)
  }

  /// Resolves a character to a (font id, glyph id) pair using the fallback chain.
  pub(crate) fn glyph_for_char(&mut self, name: Option<&str>, ch: char) -> Option<(u32, u16)> {
    let idx = self.font_for_char(name, ch)?;
    let entry = &self.entries[idx];
    Some((entry.id, entry.font.lookup_glyph_index(ch)))
  }

  /// Resolves the font entry that should render `ch`, implementing the font
  /// fallback chain (requested family → default → other registered fonts).
  pub(crate) fn font_for_char(&mut self, name: Option<&str>, ch: char) -> Option<usize> {
    let base = if let Some(name) = name {
      self
        .entries
        .iter()
        .position(|e| e.name == name)
        .or(self.default)
    } else {
      self.default
    }?;
    let cp = ch as u32;
    let prefer_emoji = matches!(
      cp,
      0x2600..=0x27BF | 0x1F000..=0x1FAFF
    );
    loop {
      if self.entries[base].font.lookup_glyph_index(ch) != 0 {
        return Some(base);
      }
      if let Some(default) = self.default {
        if default != base && self.entries[default].font.lookup_glyph_index(ch) != 0 {
          return Some(default);
        }
      }
      if prefer_emoji {
        if let Some(idx) = self
          .entries
          .iter()
          .position(|e| e.color_candidate && e.font.lookup_glyph_index(ch) != 0)
        {
          return Some(idx);
        }
      }
      for (idx, entry) in self.entries.iter().enumerate() {
        if idx != base && entry.font.lookup_glyph_index(ch) != 0 {
          return Some(idx);
        }
      }
      // Lazily load the next fallback font (emoji, symbols, CJK, …).
      let Some((name, data)) = self.fallback_queue.pop_front() else {
        return Some(base);
      };
      let _ = self.register(name, (*data).clone());
    }
  }

  pub(crate) fn quantize_px(px: f32) -> f32 {
    ((px * 4.0).round() / 4.0).max(1.0)
  }

  pub(crate) fn advance(&mut self, name: Option<&str>, ch: char, px: f32) -> f32 {
    let px = Self::quantize_px(px);
    let font_idx = match self.font_for_char(name, ch) {
      Some(idx) => idx,
      None => {
        return if ch.is_whitespace() {
          0.3 * px
        } else {
          0.55 * px
        };
      }
    };
    let font_id = self.entries[font_idx].id;
    let key = (font_id, ch, (px * 4.0) as u32);
    if let Some(v) = self.advances.get(&key) {
      return *v;
    }
    let entry = &self.entries[font_idx];
    let advance = entry.font.metrics(ch, px).advance_width;
    self.advances.insert(key, advance);
    advance
  }

  /// Whether text contains scripts that require complex shaping (Arabic,
  /// Hebrew, Indic, Thai, combining marks, bidi controls or emoji).
  pub(crate) fn needs_shaping(text: &str) -> bool {
    text.chars().any(|ch| {
      let cp = ch as u32;
      matches!(
        cp,
        0x0300..=0x036F
          | 0x0590..=0x08FF
          | 0x0900..=0x0DFF
          | 0x0E00..=0x0FFF
          | 0x1000..=0x109F
          | 0x1780..=0x17FF
          | 0x1800..=0x18AF
          | 0x1AB0..=0x1AFF
          | 0x1DC0..=0x1DFF
          | 0x200C..=0x200F
          | 0x202A..=0x202E
          | 0x2066..=0x2069
          | 0x20D0..=0x20FF
          | 0xFB1D..=0xFDFF
          | 0xFE70..=0xFEFF
          | 0x1E900..=0x1E95F
          | 0x1F000..=0x1FFFF
      )
    })
  }

  /// Shapes a single line using rustybuzz and unicode-bidi, splitting runs by
  /// font fallback and returning glyphs in visual order.
  pub(crate) fn shape_line(
    &mut self,
    name: Option<&str>,
    text: &str,
    px: f32,
  ) -> (Vec<ShapedGlyph>, f32) {
    let px = Self::quantize_px(px);
    if text.is_empty() || self.entries.is_empty() {
      return (Vec::new(), 0.0);
    }
    let bidi = unicode_bidi::BidiInfo::new(text, None);
    let mut out = Vec::new();
    let mut cursor_x = 0.0f32;
    for para in &bidi.paragraphs {
      if para.range.is_empty() {
        continue;
      }
      let (levels, runs) = bidi.visual_runs(para, para.range.clone());
      for run in runs {
        let level = levels
          .get(run.start)
          .copied()
          .unwrap_or(unicode_bidi::Level::ltr());
        let rtl = level.is_rtl();
        // Split the run into chunks rendered by the same fallback font.
        let mut chunks: Vec<(usize, usize, usize)> = Vec::new();
        let mut chunk_start = run.start;
        let mut current_font: Option<usize> = None;
        for (offset, ch) in text[run.clone()].char_indices() {
          let idx = offset + run.start;
          let font_idx = self.font_for_char(name, ch).unwrap_or(0);
          match current_font {
            Some(f) if f == font_idx => {}
            Some(f) => {
              if idx > chunk_start {
                chunks.push((chunk_start, idx, f));
              }
              chunk_start = idx;
              current_font = Some(font_idx);
            }
            None => {
              current_font = Some(font_idx);
              chunk_start = idx;
            }
          }
        }
        if let Some(f) = current_font {
          if run.end > chunk_start {
            chunks.push((chunk_start, run.end, f));
          }
        }
        for (start, end, font_idx) in chunks {
          let entry = &self.entries[font_idx];
          let Some(face) = Face::from_slice(&entry.data, 0) else {
            continue;
          };
          let units = face.units_per_em().max(1) as f32;
          let scale = px / units;
          let mut buffer = UnicodeBuffer::new();
          buffer.push_str(&text[start..end]);
          buffer.set_direction(if rtl {
            Direction::RightToLeft
          } else {
            Direction::LeftToRight
          });
          let glyphs = rustybuzz::shape(&face, &[], buffer);
          let infos = glyphs.glyph_infos();
          let positions = glyphs.glyph_positions();
          let mut pen = 0.0f32;
          let mut min_x = f32::MAX;
          let mut chunk_glyphs: Vec<ShapedGlyph> = Vec::with_capacity(infos.len());
          for (info, pos) in infos.iter().zip(positions.iter()) {
            let x_adv = pos.x_advance as f32 * scale;
            let x_off = pos.x_offset as f32 * scale;
            let y_off = pos.y_offset as f32 * scale;
            let gx = pen + x_off;
            min_x = min_x.min(gx);
            pen += x_adv;
            chunk_glyphs.push(ShapedGlyph {
              font_id: entry.id,
              glyph_id: info.glyph_id as u16,
              x: gx,
              y: -y_off,
            });
          }
          let shift = if rtl && min_x.is_finite() {
            -min_x
          } else {
            0.0
          };
          if rtl {
            chunk_glyphs.reverse();
          }
          let chunk_width = pen.abs();
          for mut glyph in chunk_glyphs {
            glyph.x = cursor_x + glyph.x + shift;
            out.push(glyph);
          }
          cursor_x += chunk_width;
        }
      }
    }
    (out, cursor_x)
  }

  pub(crate) fn shaped_width(&mut self, name: Option<&str>, text: &str, px: f32) -> f32 {
    let (glyphs, width) = self.shape_line(name, text, px);
    if glyphs.is_empty() { width } else { width }
  }

  /// Measures the advance width of a single line, without wrapping.
  pub(crate) fn line_width(&mut self, name: Option<&str>, text: &str, px: f32) -> f32 {
    if Self::needs_shaping(text) && !self.entries.is_empty() {
      let width = self.shaped_width(name, text, px);
      if width > 0.0 {
        return width;
      }
    }
    let mut width = 0.0;
    for ch in text.chars() {
      width += self.advance(name, ch, px);
    }
    width
  }

  /// Returns line metrics `(ascent, line_height)` for the given font size.
  pub(crate) fn line_metrics(&self, name: Option<&str>, px: f32) -> (f32, f32) {
    let px = Self::quantize_px(px);
    if let Some(entry) = self.entry(name) {
      if let Some(m) = entry.font.horizontal_line_metrics(px) {
        return (m.ascent, m.new_line_size.max(1.0));
      }
    }
    (px * 0.8, px * 1.3)
  }

  /// Breaks text into lines that fit within `max_width` physical pixels.
  /// Explicit newlines are always respected.
  pub(crate) fn wrap_lines(
    &mut self,
    name: Option<&str>,
    text: &str,
    px: f32,
    max_width: f32,
  ) -> Vec<String> {
    let mut result = Vec::new();
    for paragraph in text.split('\n') {
      if paragraph.is_empty() {
        result.push(String::new());
        continue;
      }
      let mut current = String::new();
      let mut current_width = 0.0f32;
      for word in paragraph.split(' ') {
        let word_width = self.line_width(name, word, px);
        let space_width = if current.is_empty() {
          0.0
        } else {
          self.advance(name, ' ', px)
        };
        if !current.is_empty() && current_width + space_width + word_width > max_width {
          result.push(std::mem::take(&mut current));
          current_width = 0.0;
        }
        if current.is_empty() {
          if word_width > max_width && max_width > 0.0 {
            // Break long words character by character.
            let mut chunk = String::new();
            let mut chunk_width = 0.0;
            for ch in word.chars() {
              let w = self.advance(name, ch, px);
              if !chunk.is_empty() && chunk_width + w > max_width {
                result.push(std::mem::take(&mut chunk));
                chunk_width = 0.0;
              }
              chunk.push(ch);
              chunk_width += w;
            }
            current = chunk;
            current_width = chunk_width;
          } else {
            current.push_str(word);
            current_width = word_width;
          }
        } else {
          current.push(' ');
          current.push_str(word);
          current_width += space_width + word_width;
        }
      }
      if !current.is_empty() {
        result.push(current);
      }
    }
    if result.is_empty() {
      result.push(String::new());
    }
    result
  }

  /// Returns true when the store only has layout fallbacks and no real font.
  pub fn is_fallback(&self) -> bool {
    self.fallback_only && self.entries.is_empty()
  }
}

fn candidate_paths() -> Vec<PathBuf> {
  let mut paths = Vec::new();
  if let Some(p) = std::env::var_os("TAURI_UI_FONT") {
    paths.push(PathBuf::from(p));
  }
  #[cfg(windows)]
  {
    let win = std::env::var_os("WINDIR").map(PathBuf::from);
    let roots = win
      .into_iter()
      .chain([PathBuf::from(r"C:\Windows")])
      .collect::<Vec<_>>();
    for root in roots {
      for file in [
        "Fonts\\segoeui.ttf",
        "Fonts\\segoeuib.ttf",
        "Fonts\\arial.ttf",
        "Fonts\\tahoma.ttf",
      ] {
        paths.push(root.join(file));
      }
    }
  }
  #[cfg(target_os = "linux")]
  {
    for file in [
      "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
      "/usr/share/fonts/TTF/DejaVuSans.ttf",
      "/usr/share/fonts/dejavu/DejaVuSans.ttf",
      "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
      "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
      "/usr/share/fonts/noto/NotoSans-Regular.ttf",
      "/usr/share/fonts/truetype/ubuntu/Ubuntu-R.ttf",
    ] {
      paths.push(PathBuf::from(file));
    }
  }
  #[cfg(target_os = "macos")]
  {
    for file in [
      "/System/Library/Fonts/Supplemental/Arial.ttf",
      "/System/Library/Fonts/Supplemental/Verdana.ttf",
      "/System/Library/Fonts/Helvetica.ttc",
      "/Library/Fonts/Arial.ttf",
    ] {
      paths.push(PathBuf::from(file));
    }
  }
  paths
}

fn fallback_paths() -> Vec<PathBuf> {
  let mut paths = Vec::new();
  #[cfg(windows)]
  {
    let win = std::env::var_os("WINDIR").map(PathBuf::from);
    let roots = win
      .into_iter()
      .chain([PathBuf::from(r"C:\Windows")])
      .collect::<Vec<_>>();
    for root in roots {
      for file in [
        "Fonts\\seguisym.ttf",
        "Fonts\\seguiemj.ttf",
        "Fonts\\Nirmala.ttc",
        "Fonts\\Nirmala.ttf",
        "Fonts\\NirmalaB.ttf",
        "Fonts\\mangal.ttf",
        "Fonts\\arialuni.ttf",
        "Fonts\\malgun.ttf",
      ] {
        paths.push(root.join(file));
      }
    }
  }
  #[cfg(target_os = "linux")]
  {
    for file in [
      "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
      "/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf",
      "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf",
      "/usr/share/fonts/noto/NotoColorEmoji.ttf",
      "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
    ] {
      paths.push(PathBuf::from(file));
    }
  }
  #[cfg(target_os = "macos")]
  {
    for file in [
      "/System/Library/Fonts/Apple Symbols.ttf",
      "/System/Library/Fonts/Apple Color Emoji.ttc",
      "/Library/Fonts/Arial Unicode.ttf",
    ] {
      paths.push(PathBuf::from(file));
    }
  }
  paths
}

fn discover_system_font() -> Option<(String, Vec<u8>)> {
  for path in candidate_paths() {
    if path.is_file() {
      if let Ok(data) = std::fs::read(&path) {
        let name = path
          .file_stem()
          .and_then(|s| s.to_str())
          .unwrap_or("system")
          .to_string();
        let _ = Path::new(&path);
        return Some((name, data));
      }
    }
  }
  None
}

fn discover_fallback_fonts() -> Vec<(String, Arc<Vec<u8>>)> {
  static CACHE: OnceLock<Vec<(String, Arc<Vec<u8>>)>> = OnceLock::new();
  CACHE
    .get_or_init(|| {
      let mut out = Vec::new();
      for path in fallback_paths() {
        if path.is_file() {
          if let Ok(data) = std::fs::read(&path) {
            let name = path
              .file_stem()
              .and_then(|s| s.to_str())
              .unwrap_or("fallback")
              .to_string();
            out.push((name, Arc::new(data)));
          }
        }
      }
      out
    })
    .clone()
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn font_store_registers_and_measures() {
    let mut store = FontStore::new();
    if !store.has_font() {
      // Fallback layout still produces deterministic metrics.
      let (_, line_height) = store.line_metrics(None, 16.0);
      assert!(line_height > 0.0);
      assert!(store.line_width(None, "hello", 16.0) > 0.0);
      return;
    }
    let (ascent, line_height) = store.line_metrics(None, 16.0);
    assert!(line_height > 0.0);
    assert!(ascent > 0.0);
    assert!(store.line_width(None, "hello", 16.0) > 0.0);
  }

  #[test]
  fn wraps_long_text() {
    let mut store = FontStore::new();
    let lines = store.wrap_lines(
      None,
      "the quick brown fox jumps over the lazy dog",
      16.0,
      120.0,
    );
    assert!(lines.len() > 1);
    assert_eq!(
      store.wrap_lines(None, "a\nb", 16.0, 1000.0),
      vec!["a".to_string(), "b".to_string()]
    );
  }

  #[test]
  fn shapes_rtl_and_indic_text() {
    let mut store = FontStore::new();
    if !store.has_font() {
      return;
    }
    let (arabic, width) = store.shape_line(None, "مرحبا", 18.0);
    assert!(width > 0.0);
    assert!(!arabic.is_empty());
    let (devanagari, width) = store.shape_line(None, "नमस्ते", 18.0);
    assert!(width > 0.0);
    assert!(!devanagari.is_empty());
    assert!(FontStore::needs_shaping("مرحبا"));
    assert!(!FontStore::needs_shaping("hello"));
  }
}
