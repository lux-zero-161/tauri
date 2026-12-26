# tauri-ui

Native UI engine and OpenGL 3.3 Core renderer for this Tauri fork.

`tauri-ui` replaces HTML/CSS/JavaScript rendering with a Rust widget API:

* retained widget tree + builder (`Ui`, `Ui::apply`), persistent interaction state;
* flexbox-like layout (column/row/wrap/grid/scroll, grow, alignment, padding, gap);
* widgets: labels/headings, buttons, text inputs, checkboxes, radio groups, dropdowns,
  images, icons, tooltips, context menus, panels, scroll containers;
* pointer + keyboard input handling, focus traversal, hover/press transitions, entrance
  animations and time-based redraw deadlines;
* OpenGL renderer (`Renderer`): one shader pair for rounded rectangles/borders/shadows,
  shared RGBA atlas for glyphs (`fontdue`), icons and images (`image`), scissor clipping,
  vertex/index batching, offscreen `Framebuffer`, VSync-friendly frame pacing,
  `RendererStats` and screenshot readback.

It is consumed by `tauri-runtime-opengl` and re-exported from the `tauri` crate as
`tauri::ui`. See [NATIVE_TAURI.md](../../NATIVE_TAURI.md) for the full architecture and API
documentation.
