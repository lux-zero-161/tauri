# Native UI Example

A complete Tauri application whose interface is built with Rust widgets (`tauri::ui`) and
rendered directly through OpenGL 3.3 Core — no HTML, CSS, JavaScript, WebView2, WebKitGTK or
Chromium.

## Run

```sh
cargo run --manifest-path examples/native-ui/src-tauri/Cargo.toml
```

The example demonstrates:

* `app.window("main", ...)` and window titles;
* columns, rows, panels, grids, scroll containers, separators, spacers and image/icon widgets;
* buttons (all variants), text inputs (selection, clipboard, undo/redo), password inputs,
  multi-line text areas, checkboxes, animated switches, sliders, progress bars, radio
  groups, dropdowns, tabs, collapsible sections, modal dialogs, spinners, tooltips,
  context menus, images and icons;
* `#[tauri::command]` functions, managed state (`Mutex<AppState>`) and `generate_handler!`;
* rebuilding the UI from callbacks via `window.ui(...)`, including opening/closing a modal;
* theme switching at runtime, a gradient sidebar, weighted grid template buttons and a
  context menu with a checkable item and a separator;
* an "Advanced" page (page 3) with an in-window menu bar with nested submenu, table, tree
  view, virtualized list, rich text with shaped Arabic/Devanagari and color emoji,
  frosted-glass backdrop blur, a custom-painted widget and toasts;
* an optional second window (`NATIVE_UI_MULTI=1`).

## Verification environment variables

| Variable | Effect |
| --- | --- |
| `NATIVE_UI_AUTO_EXIT_MS=<ms>` | exits automatically (used by automated runs) |
| `NATIVE_UI_PAGE=0\|1\|2\|3` | initial page: dashboard, widgets, list, advanced |
| `NATIVE_UI_MULTI=1` | opens a second window |
| `TAURI_OPENGL_SCREENSHOT=<path.png>` | saves the first rendered frame (debug builds) |
| `TAURI_OPENGL_SCREENSHOT_DELAY_MS=<ms>` | capture delay (default 900) |
| `TAURI_OPENGL_ACCESSKIT=0` | disables the AccessKit window adapter |
