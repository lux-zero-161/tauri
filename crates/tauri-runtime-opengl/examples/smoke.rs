// Copyright 2019-2024 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! Smoke test for the native OpenGL runtime: opens a window, renders a native
//! UI for a moment and exits. Run with `cargo run -p tauri-runtime-opengl --example smoke`.

use std::time::Duration;

use tauri_runtime::{
  window::{PendingWindow, WindowBuilder},
  RunEvent, Runtime, RuntimeHandle, WindowDispatch,
};
use tauri_runtime_opengl::{OpenGl, WindowBuilderWrapper};
use tauri_ui::ContainerStyle;

#[derive(Clone, Debug)]
struct SmokeEvent;

fn main() {
  let runtime: OpenGl<SmokeEvent> = OpenGl::new(Default::default()).expect("failed to create runtime");
  let handle = runtime.handle();
  let exit_handle = handle.clone();

  runtime.run(move |event| match event {
    RunEvent::Ready => {
      println!("[smoke] ready");
      let builder = WindowBuilderWrapper::default()
        .title("Tauri Native OpenGL")
        .inner_size(720.0, 480.0);
      let pending = PendingWindow::new(builder, "main").expect("pending window");
      let window = handle
        .create_window(pending, None::<fn(tauri_runtime::window::RawWindow<'_>)>)
        .expect("failed to create window");
      window
        .dispatcher
        .with_ui(|ui| {
          ui.column_with(
            ContainerStyle::new().padding(24.0).gap(12.0),
            |ui| {
              ui.heading("Native OpenGL UI");
              ui.text("This interface is rendered directly by OpenGL 3.3, without a webview.");
              ui.row(|ui| {
                ui.button("Primary", || println!("[smoke] primary clicked"));
                ui.button_secondary("Secondary", || println!("[smoke] secondary clicked"));
              });
              ui.checkbox("check", "Checkbox", true, |value| {
                println!("[smoke] checkbox -> {value}");
              });
              ui.text_input("name", "Tauri", "Your name", |value| {
                println!("[smoke] text input -> {value}");
              });
              ui.dropdown("choice", &["One", "Two", "Three"], 0, |index| {
                println!("[smoke] dropdown -> {index}");
              });
            },
          );
        })
        .expect("with_ui failed");
      println!("[smoke] window created, rendering");
      let exit_handle = exit_handle.clone();
      std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1800));
        println!("[smoke] requesting exit");
        let _ = exit_handle.request_exit(0);
      });
    }
    RunEvent::Exit => println!("[smoke] exit event"),
    _ => {}
  });
  println!("[smoke] event loop finished");
}
