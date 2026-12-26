# tauri-ui

Native UI engine and OpenGL 3.3 Core renderer for this Tauri fork.

`tauri-ui` replaces HTML/CSS/JavaScript rendering with a Rust widget API:

* retained widget tree + builder (`Ui`, `Ui::apply`), persistent interaction state;
* flexbox-like layout (column/row/wrap/grid/scroll, grow, alignment, padding, gap);
* widgets: labels/headings, buttons, text inputs (selection, clipboard, undo/redo), masked
  password inputs, multi-line text areas, checkboxes, animated switches, sliders, progress
  bars, radio groups, dropdowns, tabs, collapsible sections, modal dialogs, spinners, images
  (Stretch/Contain/Cover), icons, tooltips, context menus, panels, scroll containers;
* pointer + keyboard input handling (shortcuts, drag/double-click selection, focus traversal),
  hover/press transitions, toggle animations, entrance animations and time-based redraw
  deadlines;
* layout: column/row/wrap/grid/weighted grid templates/scroll, grow, alignment, padding,
  gap, `width_percent`, `height_percent`, min/max width/height, absolute positioning,
  `z_index` and linear gradients;
* text input selection/clipboard/undo, IME preedit + commit, context menus with separators
  and checkable items;
* per-widget font families (`Ui::load_font`, `Ui::with_font`, `Response::font`) and themes;
* OpenGL renderer (`Renderer`): one shader pair for rounded rectangles/borders/shadows,
  shared RGBA atlas for glyphs (`fontdue`), icons and images (`image`) with automatic cache
  reset when full, scissor clipping, vertex/index batching, offscreen `Framebuffer`,
  VSync-friendly frame pacing, `RendererStats` and screenshot readback.

It is consumed by `tauri-runtime-opengl` and re-exported from the `tauri` crate as
`tauri::ui`. See [NATIVE_TAURI.md](../../NATIVE_TAURI.md) for the full architecture and API
documentation.
