# tauri-runtime-opengl

Native OpenGL runtime for this Tauri fork. It implements Tauri's runtime traits
(`Runtime`, `RuntimeHandle`, `WindowDispatch`, `WebviewDispatch`) on top of
[`winit`](https://crates.io/crates/winit), [`glutin`](https://crates.io/crates/glutin) and
[`glow`](https://crates.io/crates/glow), rendering the [`tauri-ui`](../tauri-ui) widget tree
directly with OpenGL 3.3 Core.

This crate replaces the upstream `tauri-runtime-wry` crate. There is no WebView, WebView2,
WebKitGTK, WKWebView or Chromium dependency.

See [NATIVE_TAURI.md](../../NATIVE_TAURI.md) for the architecture, API, compatibility matrix,
platform status and verification notes.
