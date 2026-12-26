# tauri-ui

Native UI engine and OpenGL 3.3 Core renderer for this Tauri fork.

`tauri-ui` replaces HTML/CSS/JavaScript rendering with a Rust widget API:

* retained widget tree + builder (`Ui`, `Ui::apply`), persistent interaction state;
* flexbox-like layout (column/row/wrap/grid/scroll, grow/fr, alignment, padding, gap,
  px/fr/percent grid tracks, height_percent in definite and auto parents, z-index);
* widgets: labels/headings, rich text spans, buttons, text inputs (selection, clipboard,
  undo/redo), masked password inputs, multi-line text areas, checkboxes, animated switches,
  sliders, progress bars, radio groups, dropdowns, tabs, collapsible sections, modal
  dialogs, spinners, images (Stretch/Contain/Cover), icons, tooltips, context menus with
  separators/checkable items/submenus, in-window menu bars, tables, tree views,
  virtualized lists, toasts, frosted-glass backdrop blur panels, custom-painted widgets,
  panels, scroll containers;
* pointer + keyboard input handling (shortcuts, drag/double-click selection, focus traversal),
  hover/press transitions, toggle animations, entrance animations and time-based redraw
  deadlines;
* layout: column/row/wrap/grid/grid tracks/scroll, grow/fr, alignment, padding, gap,
  `width_percent`, `height_percent`, min/max width/height, absolute positioning,
  `z_index` and linear gradients;
* text input selection/clipboard/undo, IME preedit + commit, complex text shaping
  (`rustybuzz` + `unicode-bidi`), lazy font fallback chains, color emoji (`swash`), context
  menus with separators/checkable items/submenus;
* accessibility: semantic tree (`Ui::accessibility_tree`) and AccessKit `TreeUpdate`
  (`Ui::accesskit_tree_update`, default feature `accesskit`);
* dirty-region API (`Ui::invalidate_rect`, `Renderer::render_region`/`render_dirty`);
* per-widget font families (`Ui::load_font`, `Ui::with_font`, `Response::font`) and themes;
* OpenGL renderer (`Renderer`): shader for rounded rectangles/borders/shadows/gradients and
  Gaussian backdrop blur, shared RGBA atlas for glyphs/icons/images with automatic cache
  reset when full, scissor clipping, vertex/index batching, offscreen `Framebuffer`, partial
  region rendering, VSync-friendly frame pacing, `RendererStats` (CPU/GPU frame time, glyph
  and atlas stats), custom `Painter` with raw `glow` access and screenshot readback.

It is consumed by `tauri-runtime-opengl` and re-exported from the `tauri` crate as
`tauri::ui`. See [NATIVE_TAURI.md](../../NATIVE_TAURI.md) for the full architecture and API
documentation.
