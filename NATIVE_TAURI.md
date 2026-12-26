# Tauri Native – OpenGL Runtime Fork

This repository is a fork of the official [Tauri](https://github.com/tauri-apps/tauri)
repository. It replaces the WebView based runtime (`wry` + `tao`/WebView2/WebKitGTK/WKWebView)
with a native desktop runtime that renders its user interface directly through
**OpenGL 3.3 Core** using [`winit`](https://crates.io/crates/winit),
[`glutin`](https://crates.io/crates/glutin) and [`glow`](https://crates.io/crates/glow).

There is **no browser engine** in the dependency graph: no WebView2, no WebKitGTK,
no Chromium, no CEF, no WKWebView and no embedded HTML/CSS/JavaScript pipeline.

> This is a modified Tauri, not an application built next to Tauri. The changes live in
> `crates/tauri`, `crates/tauri-runtime`, the new `crates/tauri-runtime-opengl` and
> `crates/tauri-ui` crates, and the new `examples/native-ui` example.

---

## 1. What changed compared to upstream Tauri

| Area | Upstream Tauri | This fork |
| --- | --- | --- |
| Runtime crate | `tauri-runtime-wry` (wry + tao) | `tauri-runtime-opengl` (winit + glutin + glow) |
| Window creation | tao, WebView2/WebKitGTK/WKWebView | `winit` native windows and `glutin` OpenGL contexts |
| UI layer | HTML/CSS/JS in a WebView | `tauri-ui` retained widget tree, flexbox-like layout and OpenGL renderer |
| Default runtime type | `tauri::Wry` / `tauri::WryHandle` | `tauri::OpenGl` / `tauri::OpenGlHandle` |
| Default cargo feature | `wry` | `opengl` |
| Runtime dependencies | `wry`, `tao`, `webview2-com`, `webkit2gtk`, `objc2-web-kit` | `winit`, `glutin`, `glow`, `fontdue`, `image` |
| Application lifecycle | same | preserved (`Builder`, `setup`, `on_window_event`, `run`, `run_return`, plugins, state) |
| Rust commands | `#[tauri::command]` + `generate_handler!` | preserved |
| Event system | `emit`, `listen`, `emit_to`, `on_menu_event`, plugins | preserved for native windows; JS bridge scripts are unused |
| Permissions / capabilities / ACL | preserved config and runtime authority | configuration and capability files still build; JS-origin based checks are not exercised by the native UI |
| Frontend assets | embedded HTML/CSS/JS | `frontendDist` is optional; the native UI does not need an `index.html` |

### Application core (kept from Tauri)

* Application lifecycle and configuration (`tauri.conf.json`, `tauri-build`, `generate_context!`).
* Windows, monitors, DPI types, window events and the `Runtime`/`RuntimeHandle`/`WindowDispatch`
  abstractions.
* Application state (`Manager::manage`, `State<'_, T>`).
* Rust command system (`#[tauri::command]`, `generate_handler!`); commands remain callable from
  Rust and registered in the invoke handler. There is no JavaScript caller in the native runtime.
* Event system types and listeners.
* Plugin plumbing for Rust-side plugins (`Plugin`, `Builder::plugin`, setup hooks, menu events).
* ACL/configuration parsing and runtime authority construction.
* Menus / tray: `muda` and `tray-icon` still build (Windows menu bars attach through the native
  `HWND`). Linux GTK-specific menu attachment is not wired to winit windows.

### Replaced components

* `crates/tauri-runtime-wry` was renamed and rewritten into `crates/tauri-runtime-opengl`.
  The old wry/tao/window/webview implementation was deleted; no fallback path remains.
* `tauri`, `tauri-runtime`, `tauri-utils`, `tauri-build` and `tauri-cli` no longer depend on
  `wry`, `tao`, `webview2-com`, `webkit2gtk` or `objc2-web-kit`.
* Browser-only APIs (JavaScript evaluation, navigation, cookies, devtools, webview profiles,
  `with_environment`, `with_related_view`, `with_webview_configuration`, `create_tao_window`,
  `wry_plugin`, GTK window accessors) were removed or now return
  `Error::Unsupported("...")` where the trait requires an implementation.

---

## 2. New rendering architecture

### `crates/tauri-ui` – native UI engine and OpenGL renderer

* **Retained UI tree**: widgets are created with a Rust builder closure
  (`Ui::apply`, `Window::ui`, `AppHandle::window`). Interaction state (text input contents and
  caret, checkbox/radio/dropdown selection, scroll offsets, hover/press transitions, focus and
  animation start times) is stored per widget id and survives rebuilds.
* **Layout engine** (`src/layout.rs`): column/row flex layout with `gap`, `padding`,
  cross/main axis alignment, `grow` factors, wrapping rows, grids with fixed column counts,
  scroll containers, explicit sizes and text wrapping. Layout is computed in logical pixels and
  scaled by the window DPI factor.
* **Widgets**: labels/headings/captions, buttons (primary, secondary, ghost, danger, disabled),
  single-line text inputs with full editing (caret, selection, horizontal scroll, placeholder,
  clipboard copy/cut/paste, undo/redo, masked password inputs), multi-line text areas,
  checkboxes, animated toggle switches, sliders (click + drag + keyboard), progress bars,
  radio groups, dropdowns with animated popup, tab bars, collapsible sections, modal dialogs
  (scrim + centered panel + close on Escape/backdrop), animated spinners, images
  (file / encoded bytes / raw RGBA8 with Stretch / Contain / Cover fitting), 19 procedural
  icons, tooltips (550 ms hover delay), context menus with separators and checkable items
  (right click / keyboard), panels, separators, spacers, scroll containers with draggable
  scrollbars and entrance animations (fade, slide X/Y, scale), linear gradients on containers
  and panels, z-index stacking order, weighted grid templates (`grid_template`).
* **Input**: pointer move/press/release/wheel, keyboard text and named keys (Enter, Space,
  Backspace, Delete, Tab/Shift+Tab focus traversal, Escape, arrows, Home/End, word-wise
  Ctrl+arrows, Ctrl+A/C/X/V/Z/Y shortcuts), Shift selection and mouse-drag/double-click word
  selection, IME composition preview (preedit) and commit, single-touch input mapped to
  pointer events, modifiers, focus loss, scroll clipping aware hit testing, DPI-aware
  coordinate conversion, hand cursor on interactive controls.
* **OpenGL renderer** (`src/render/`):
  * OpenGL 3.3 Core shader pair (`#version 330 core`), single batched vertex/index stream.
  * Rounded rectangles, borders, linear gradients (horizontal/vertical) and soft drop
    shadows evaluated analytically with a signed distance field in the fragment shader
    (anti-aliased with `fwidth`).
  * Sibling paint order honours `z_index` (painting and hit-testing).
  * Shared 2048×2048 RGBA texture atlas (shelf allocator) for rasterized glyphs, icons and
    images; white pixel reserved for untextured shapes.
  * `fontdue` glyph rasterization with a glyph cache keyed by font id, character and
    quarter-pixel size; weight synthesis by sub-pixel overdraw.
  * `image` decoding for images.
  * Scissor-stack clipping for scroll containers and text fields; batches are flushed only
    when the scissor changes, so a typical frame is one to a few draw calls.
  * Dynamic streaming VBO/IBO uploads per frame (`STREAM_DRAW`), preallocated CPU buffers.
  * Alpha blending, VSync through `SwapInterval::Wait(1)`.
  * Offscreen `Framebuffer` helper (`Framebuffer::new`, `resize`, `bind`, `destroy`) and
    `Renderer::render_to_framebuffer`, plus `Renderer::save_screenshot` /
    `Renderer::read_pixels` diagnostics.
  * Atlas reset: when the atlas fills up, glyph/icon/image caches are cleared and the atlas
    is recreated automatically instead of dropping content permanently.
  * Per-widget font families via `Ui::with_font("Family", ...)` or `Response::font("Family")`
    (fonts registered with `Ui::load_font`); layout, wrapping and rendering all honour the
    selected font.
  * Per-frame `RendererStats`: draw calls, vertices, indices, glyph cache hits, rasterized
    glyphs, decoded images, frame counter and CPU frame time.

### `crates/tauri-runtime-opengl` – winit/glutin runtime

* `OpenGl<T>` implements `tauri_runtime::Runtime<T>`; `OpenGlHandle<T>` implements
  `RuntimeHandle<T>`; `WindowDispatcher` and `OpenGlWebviewDispatcher` implement the window
  and webview dispatch traits.
* Event loop: `winit` 0.30 `ApplicationHandler` with a `ControlFlow::WaitUntil` deadline driven
  by UI animations, caret blinking and tooltip delays. Idle windows wake only on events.
* Each window owns a `winit` window, a `glutin` OpenGL 3.3 Core context, a `glow::Context`, a
  `tauri_ui::Ui` and a `tauri_ui::Renderer`.
* Runtime operations invoked from inside event callbacks or UI callbacks execute inline
  through a scoped active-context guard; operations from other threads are forwarded to the
  event loop (blocking getters use a reply channel).
* Window event mapping: close requests (with Tauri's `CloseRequested` prevention channel),
  resize, move, focus, DPI scale changes, theme changes, cursor movement/buttons/wheel,
  keyboard input, redraws.
* Window management: title, size/position/constraints, decorations, visibility, maximize /
  minimize / fullscreen, always-on-top/bottom, cursor icon/grab/visibility, icons, drag and
  resize dragging, user attention, content protection, theme, background color.
* `with_webview` passes a `NativeWebview { window_id, label }` handle (the native UI surface is
  the window's OpenGL surface).

### Native UI API

```rust
use tauri::Manager;

tauri::Builder::default()
  .setup(|app| {
    let app_handle = app.handle().clone();
    app.window("main", move |ui| {
      ui.window_title("My Application");
      ui.column_with(
        tauri::ui::ContainerStyle::new().padding(24.0).gap(12.0),
        |ui| {
          ui.heading("Welcome");
          ui.caption("Native OpenGL UI");
          let handle = app_handle.clone();
          ui.button("Start", move || {
            println!("Started");
            let _ = handle;
          });
          ui.text_input("name", "", "Your name", |value| println!("{value}"));
          ui.checkbox("agree", "I agree", false, |checked| println!("{checked}"));
          ui.switch("notify", "Notifications", true, |on| println!("{on}"));
          ui.slider("volume", 50.0, 0.0, 100.0, 5.0, |v| println!("{v}"));
          ui.progress(0.5);
          ui.radio_group("theme", "dark", "Dark", true, |_| {});
          ui.dropdown("size", &["Small", "Medium", "Large"], 1, |index| println!("{index}"));
          ui.tabs("tabs", &["Overview", "Details"], 0, |tab| println!("{tab}"));
          ui.collapsible("more", "Advanced", false, |open| println!("{open}"), |ui| {
            ui.text_area("notes", "", "Notes", 3, |text| println!("{text}"));
          });
          ui.button_secondary("Help", || {}).tooltip("Shown after 550 ms");
          ui.button("Delete", || {}).context_menu(vec![
            tauri::ui::ContextMenuItem::new("Confirm", || {}),
          ]);
        },
      );
    })?;
    Ok(())
  })
  .run(tauri::generate_context!())
  .expect("error while running tauri application");
```

Useful entry points:

| API | Purpose |
| --- | --- |
| `App::window(label, f)` / `AppHandle::window(label, f)` | applies `f` to an existing window or creates a default 900×640 window, then renders it |
| `Window::ui(f)` / `WebviewWindow::ui(f)` / `Webview::ui(f)` | rebuilds the window's UI tree on the main thread (state is preserved by widget id) |
| `Window::set_ui(ui)` | replaces the whole UI tree |
| `Window::request_redraw()` | schedules a redraw |
| `tauri::ui::Ui` | builder methods for containers and widgets; returns a `Response` for per-widget modifiers (`.tooltip`, `.context_menu`, `.animate`, `.width`, `.height`, `.grow`, `.opacity`) |
| `tauri::ui::Theme` | built-in dark/light themes; `Ui::set_theme`, `set_dark_mode`, `load_font`, `set_default_font` |
| `tauri::ui::ImageSource` | `from_rgba`, `from_bytes`, `File(path)` |
| `Response::image_fit(ImageFit)` | image scaling: `Stretch`, `Contain`, `Cover` |
| `tauri::ui::ContextMenuItem` | context menu entries with callbacks |
| `tauri::ui::AnimationSpec` | entrance animations (`fade_in`, `slide_in_x`, `slide_in_y`, `scale_in`, `.delay()`, `.easing()`) |
| `Ui::with_font` / `Response::font` | per-widget custom font family (registered with `Ui::load_font`) |
| `ContainerStyle` / `Response` sizing | `width`, `height`, `width_percent`, `min_width`, `max_width`, `min_height`, `max_height`, `grow`, `absolute(x, y)` |
| `Ui::modal(id, title, open, on_close, f)` | modal dialog overlay that blocks background input and closes on Escape/backdrop/Close |
| `Ui::collapsible(id, title, open, on_toggle, f)` | animated collapsible section with clickable header |
| `Ui::tabs(id, tabs, selected, on_change)` | tab bar with click and keyboard selection |
| `Ui::slider(id, value, min, max, step, on_change)` | horizontal slider with drag/keyboard editing |
| `Ui::switch(id, label, checked, on_change)` | animated toggle switch |
| `Ui::progress(value)` / `Ui::spinner(size)` | progress bar / continuously animated loading spinner |
| `Ui::text_area(...)` / `Ui::password_input(...)` | multi-line text area / masked single-line input |

Widget callbacks run on the main thread after the UI tree borrow is released, so a callback
can freely call `window.ui(...)`, read `app.state::<T>()`, update state and rebuild the
interface. Callbacks must be `Send + 'static` (capture an `AppHandle`, not borrowed state).

---

## 3. Using Rust commands and state

Commands are defined exactly as in upstream Tauri:

```rust
#[tauri::command]
fn increment(state: tauri::State<'_, Mutex<AppState>>, delta: i64) -> i64 { /* ... */ }

tauri::Builder::default()
  .manage(Mutex::new(AppState::default()))
  .invoke_handler(tauri::generate_handler![increment])
```

They are registered in the invoke handler and can be called directly from UI callbacks. The
IPC route (JavaScript `invoke` / custom `ipc://` protocol) is not used by the native UI.
`examples/native-ui` demonstrates `#[tauri::command]`, managed `State`, `generate_handler!`,
`window.ui` rebuilds from callbacks, commands mutating state and the greeting being reflected
in the UI.

---

## 4. Compatibility matrix

### Preserved

* `Builder`, `setup`, `on_window_event`, `on_menu_event`, `on_tray_icon_event`, `run`,
  `run_return`, `AppHandle::exit`, `restart` plumbing, single-instance/plugin traits.
* Configuration loading (`tauri.conf.json`, capabilities, ACL) via `tauri-build` /
  `generate_context!`; `frontendDist` is optional for native-only apps.
* Managed state (`manage`, `state`), event types and event listeners, resources table.
* Window management APIs backed by winit (positions, sizes, monitors, DPI, title, visibility,
  focus, fullscreen, maximize/minimize, cursors, drag/resize, icons, theme, background color).
* Global `on_window_event` events and `RunEvent::{Ready, Resumed, WindowEvent, UserEvent,
  ExitRequested, Exit, MainEventsCleared}`.
* `with_webview` (native handle).

### Not supported / changed (honest list)

* No HTML/CSS/JavaScript rendering; `WebviewUrl`, `eval`, `navigate`, `reload`, cookies, zoom,
  devtools, initialization scripts, custom protocols for pages, `on_page_load`,
  `on_navigation`, `on_permission_request` and JS IPC are inert or return
  `Error::Unsupported("...")`.
* `window.__TAURI__` and `@tauri-apps/api` do not exist; the plugin JS bridge is unused.
* `WebviewDispatch` page operations (`eval_script`, `eval_script_with_callback`, `cookies*`,
  `navigate`, `reload`, `print`, `set_zoom`, `reparent`) return
  `tauri_runtime::Error::Unsupported`.
* Removed APIs tied to WebViews: `create_tao_window`, `send_tao_window_event`, `wry_plugin`,
  `fetch_profile_identifiers`, `remove_profile`, `with_environment`, `with_related_view`,
  `with_webview_configuration`, `gtk_window`, `default_vbox`, `transient_for*`, and the
  WebView2/WebKitGTK/WKWebView `PlatformWebview` accessors.
* No mobile support (Android/iOS runtime code removed).
* Linux/macOS: see platform status below.
* Custom UI widgets are not extensible with custom shaders yet; the renderer is fixed to the
  built-in widget set.
* Layout supports `width_percent`, `height_percent` (when the parent has a definite
  height), `min/max` constraints, `absolute(x, y)`, `z_index` and weighted grid templates,
  but no `fr`-unit syntax, no percentage heights in auto-sized parents, and no CSS-style
  flex-basis/shrink controls.
* Text input selection, clipboard (Ctrl+C/X/V via `arboard`), undo/redo, multi-line text
  areas, masked password inputs and IME commit/preedit are supported; there is no rich text,
  grapheme-cluster-aware editing, drag-and-drop text editing or per-selection styling.
* Labels are not selectable and there is no text shaping for complex scripts (fontdue has no
  BiDi/Arabic/Indic shaping) and no color emoji; custom fonts must be TTF/OTF registered via
  `Ui::load_font` and there is no per-glyph fallback chain.
* Images are packed into the 2048×2048 atlas, so a single image larger than the atlas is
  skipped; no SVG loader, no async image decoding.
* There are no table/tree-view/virtualized-list widgets yet (use a scroll container for
  moderate lists), no toast/snackbar helper, no in-window menu bar, and context menus have
  separators and checkable items but no nested submenus.
* File drag-and-drop is forwarded as Tauri `DragDropEvent`s (Enter/Drop/Leave) and single
  touch is mapped to pointer input; multi-touch gestures, pen pressure and OLE drop targets
  with custom drop effects are not implemented.
* No blur/backdrop filters, custom shader/widget extension point or dirty-region partial
  redraws; the whole tree is re-rendered each frame (only visible scissored fragments are
  shaded).
* No accessibility tree (AccessKit/screen readers) and no reduced-motion/high-contrast
  integration.
* Linux/macOS remain unverified in this environment (see platform status below).
* Taskbar badge/overlay/progress-bar, skip-taskbar, window shadow toggle, `set_enabled`,
  visible-on-all-workspaces and macOS title-bar style setters are no-ops (logged at debug).
* `cursor_position` returns the last pointer position observed inside a window, not a global
  desktop cursor position (winit 0.30 has no global cursor position API).
* `run_iteration` runs the full winit event loop and returns when the app exits; the
  deprecated step-by-step iteration contract is not supported.
* Runtime operations that block on the main thread return `Error::EventLoopClosed` when called
  on the main thread outside an event loop callback (they cannot be synchronously serviced
  before the loop runs).

---

## 5. Platform status

| Platform | Status |
| --- | --- |
| **Windows 10/11 (x64, MSVC)** | **Built, run and verified** in this environment (rustc 1.100.0): OpenGL 3.3 Core context creation, rendering, DPI scale 1.0, mouse clicks on buttons/checkboxes/text input/dropdown/tabs/collapsible headers/modal dialogs, mouse-wheel scrolling, callback-driven UI rebuilds, Rust command execution, managed state, two simultaneous windows, clean exit. Verified with the `tauri-runtime-opengl` smoke example, `tauri-ui` unit/integration tests (34 tests), `tauri` library tests (95 tests) and the `examples/native-ui` application (screenshots of all pages, real mouse clicks and wheel scrolling, plus a Release build and run). |
| **Linux (X11 / Wayland)** | Code paths are written against winit/glutin (GLX/EGL) and the platform-specific GTK menu/window code was removed, but it has **not been built or tested** here (no Linux toolchain/display in this environment). Treat as experimental until CI or a local Linux build verifies it. |
| **macOS** | Code paths use winit/glutin (CGL) and existing AppKit window helpers, but it has **not been built or tested** here. Treat as experimental until built and verified on a Mac. |

CI job `.github/workflows/native-opengl.yml` builds and tests the Windows target and runs
`cargo check`/tests on Ubuntu and macOS runners (the Linux/macOS runners provide the
verification when the workflow runs).

---

## 6. Testing

```powershell
# UI engine tests (34 tests: layout, hit-testing, text editing/selection/undo/IME,
# text area/password, switch, slider, tabs, collapsible, modal, spinner, percent/min/max/
# absolute layout, image fit, custom fonts, scrolling, animations)
cargo test -p tauri-ui

# Runtime unit tests (window builder conversion, themes, constraints)
cargo test -p tauri-runtime-opengl --lib

# Tauri core unit tests
cargo test -p tauri --lib

# Runtime smoke example: opens a window, renders a native UI for ~1.8 s and exits
cargo run -p tauri-runtime-opengl --example smoke

# Full Tauri example application
cargo run -p native-ui
```

Diagnostics environment variables (debug builds):

* `TAURI_OPENGL_SCREENSHOT=<path.png>` saves the first rendered frame as PNG.
* `TAURI_OPENGL_SCREENSHOT_DELAY_MS=<ms>` delays the capture (default 900) so entrance
  animations can finish.
* `NATIVE_UI_AUTO_EXIT_MS=<ms>` exits `examples/native-ui` automatically.
* `NATIVE_UI_PAGE=0|1|2` selects the initial example page.
* `NATIVE_UI_MULTI=1` opens a second window.
* `TAURI_OPENGL_VSYNC=0` disables VSync (default: enabled).

### Measured observations (Windows, debug build, software/rasterized or local GPU)

* The renderer batches a typical frame into 1–3 draw calls (one base batch plus one per
  active scissor clip such as the scroll content area).
* VSync is enabled by default (`SwapInterval::Wait(1)`) and can be disabled with
  `TAURI_OPENGL_VSYNC=0`.
* When the atlas overflows, caches are reset and textures re-uploaded on demand instead of
  silently failing; `RendererStats` exposes the per-frame cost.
* Idle frames are not scheduled: the event loop uses `ControlFlow::Wait` when no animation,
  text caret blink or tooltip timer is pending.
* `RendererStats` exposes draw calls, vertices/indices, glyph cache hits/misses and CPU frame
  time for profiling. No claim is made that OpenGL is inherently faster than WebView2; this
  fork removes the browser engine rather than optimizing for a specific benchmark.

---

## 7. Repository layout of the fork

```
crates/tauri                 Tauri core (Runtime trait usage, native UI API, commands, state)
crates/tauri-runtime         runtime abstraction traits (+ Ui hooks, browser types removed)
crates/tauri-runtime-opengl  new winit + glutin + glow runtime (replaces tauri-runtime-wry)
crates/tauri-ui              native widget/layout/input engine + OpenGL 3.3 renderer
examples/native-ui           full native Tauri application example
.github/workflows/native-opengl.yml  CI for the native OpenGL runtime
```
