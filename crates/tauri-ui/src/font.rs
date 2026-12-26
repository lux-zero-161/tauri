// Copyright 2019-2024 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! Font discovery, measurement and line wrapping.

use std::{
  collections::HashMap,
  path::{Path, PathBuf},
  sync::{Arc, Mutex},
};

use fontdue::{Font, FontSettings};

/// Shared, thread-safe font store. The UI tree uses it for layout and the
/// OpenGL renderer uses the same instance to rasterize glyphs into its atlas.
pub type SharedFonts = Arc<Mutex<FontStore>>;

pub(crate) struct FontEntry {
  pub name: String,
  pub id: u32,
  pub font: Font,
}

/// Registry of fonts available to the UI engine.
pub struct FontStore {
  entries: Vec<FontEntry>,
  default: Option<usize>,
  /// Cached advance widths keyed by `(font id, char, quarter pixel size)`.
  advances: HashMap<(u32, char, u32), f32>,
  /// Fallback metrics when no system font is available.
  fallback_only: bool,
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
  /// Creates a font store and loads the platform default font when available.
  pub fn new() -> Self {
    let mut store = Self {
      entries: Vec::new(),
      default: None,
      advances: HashMap::new(),
      fallback_only: false,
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
    let font = Font::from_bytes(data, FontSettings::default()).map_err(|e| e.to_string())?;
    let id = self.entries.len() as u32;
    self.entries.push(FontEntry { name, id, font });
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

  pub(crate) fn quantize_px(px: f32) -> f32 {
    ((px * 4.0).round() / 4.0).max(1.0)
  }

  pub(crate) fn advance(&mut self, name: Option<&str>, ch: char, px: f32) -> f32 {
    let px = Self::quantize_px(px);
    let key = |id: u32| (id, ch, (px * 4.0) as u32);
    let font_id = match self.entry(name) {
      Some(e) => e.id,
      None => {
        return if ch.is_whitespace() {
          0.3 * px
        } else {
          0.55 * px
        };
      }
    };
    if let Some(v) = self.advances.get(&key(font_id)) {
      return *v;
    }
    let entry = &self.entries[font_id as usize];
    let advance = entry.font.metrics(ch, px).advance_width;
    self.advances.insert(key(font_id), advance);
    advance
  }

  /// Measures the advance width of a single line, without wrapping.
  pub(crate) fn line_width(&mut self, name: Option<&str>, text: &str, px: f32) -> f32 {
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
}
