// Copyright 2019-2024 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! Native OpenGL UI showcase for Tauri.
//!
//! Run with:
//! `cargo run --manifest-path examples/native-ui/src-tauri/Cargo.toml`
//!
//! Environment variables used for automated verification:
//! - `NATIVE_UI_AUTO_EXIT_MS`: exits the application after the given delay.
//! - `NATIVE_UI_PAGE`: initial page (`0` dashboard, `1` widgets, `2` list).
//! - `TAURI_OPENGL_SCREENSHOT`: handled by the runtime, saves the first frame as PNG.

use std::{sync::Mutex, time::Duration};

use tauri::{
  AppHandle, Manager, State,
  ui::{
    AnimationSpec, ButtonKind, Color, ContainerStyle, ContextMenuItem, Icon, ImageSource, Theme, Ui,
  },
};

const LIST_ITEMS: usize = 30;

#[derive(Clone)]
struct AppState {
  count: i64,
  name: String,
  dark: bool,
  page: u8,
  enabled: bool,
  accent: u8,
  size_index: usize,
  items_checked: Vec<bool>,
  notifications: bool,
  volume: f32,
  tab: usize,
  advanced_open: bool,
  notes: String,
  token: String,
  show_modal: bool,
}

impl Default for AppState {
  fn default() -> Self {
    Self {
      count: 0,
      name: "Tauri".into(),
      dark: true,
      page: std::env::var("NATIVE_UI_PAGE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0),
      enabled: true,
      accent: 0,
      size_index: 1,
      items_checked: vec![false; LIST_ITEMS],
      notifications: true,
      volume: 35.0,
      tab: 0,
      advanced_open: false,
      notes: String::new(),
      token: String::new(),
      show_modal: false,
    }
  }
}

#[tauri::command]
fn greet(state: State<'_, Mutex<AppState>>, name: String) -> String {
  let state = state.lock().unwrap();
  if state.enabled {
    format!("Hello, {name}! (count: {})", state.count)
  } else {
    format!("Hello, {name}! (disabled)")
  }
}

#[tauri::command]
fn increment(state: State<'_, Mutex<AppState>>, delta: i64) -> i64 {
  let mut state = state.lock().unwrap();
  state.count += delta;
  state.count
}

fn refresh(app: &AppHandle) {
  let snapshot = app.state::<Mutex<AppState>>().lock().unwrap().clone();
  if let Some(window) = app.get_webview_window("main") {
    let app_handle = app.clone();
    let _ = window.ui(move |ui| build_ui(ui, &app_handle, &snapshot));
  }
}

fn theme_for(accent: u8, dark: bool) -> Theme {
  let mut theme = Theme::from_dark(dark);
  match accent {
    1 => {
      theme.accent = Color::from_hex(0x10b981);
      theme.accent_hover = Color::from_hex(0x34d399);
      theme.accent_active = Color::from_hex(0x059669);
    }
    2 => {
      theme.accent = Color::from_hex(0xf59e0b);
      theme.accent_hover = Color::from_hex(0xfbbf24);
      theme.accent_active = Color::from_hex(0xd97706);
      theme.accent_text = Color::from_hex(0x1c1917);
    }
    _ => {}
  }
  theme
}

fn build_ui(ui: &mut Ui, app: &AppHandle, snap: &AppState) {
  ui.window_title("Tauri Native OpenGL UI");
  ui.set_theme(theme_for(snap.accent, snap.dark));
  let theme = ui.theme().clone();

  ui.row_with(
    ContainerStyle::new()
      .gap(0.0)
      .height(640.0)
      .background(theme.background),
    |ui| {
      build_sidebar(ui, app, snap, &theme);
      build_content(ui, app, snap, &theme);
    },
  );

  let close_app = app.clone();
  ui.modal(
    "confirm",
    "Native modal dialog",
    snap.show_modal,
    move || {
      close_app
        .state::<Mutex<AppState>>()
        .lock()
        .unwrap()
        .show_modal = false;
      refresh(&close_app);
    },
    |ui| {
      ui.text("Modals are rendered as an overlay above the window with a scrim and block input to the background.");
      ui.row_with(
        ContainerStyle::new()
          .gap(10.0)
          .justify(tauri::ui::JustifyContent::End),
        |ui| {
          let app_cancel = app.clone();
          ui.button_secondary("Cancel", move || {
            app_cancel
              .state::<Mutex<AppState>>()
              .lock()
              .unwrap()
              .show_modal = false;
            refresh(&app_cancel);
          });
          let app_ok = app.clone();
          ui.button("Reset counter", move || {
            {
              let app_state = app_ok.state::<Mutex<AppState>>();
              let mut state = app_state.lock().unwrap();
              state.count = 0;
              state.show_modal = false;
            }
            refresh(&app_ok);
          });
        },
      );
    },
  );
}

fn build_sidebar(ui: &mut Ui, app: &AppHandle, snap: &AppState, theme: &Theme) {
  ui.column_with(
    ContainerStyle::new()
      .width(216.0)
      .height(640.0)
      .padding(18.0)
      .gap(8.0)
      .gradient(theme.surface_hover, theme.background, true)
      .border(1.0, theme.border),
    |ui| {
      ui.heading("Tauri").animate(AnimationSpec::fade_in(300));
      ui.caption("Native OpenGL UI");
      ui.spacer(0.0, 6.0);

      for (index, label) in ["Dashboard", "Widgets", "List"].iter().enumerate() {
        let active = snap.page == index as u8;
        let app_c = app.clone();
        ui.button_with(
          *label,
          if active {
            ButtonKind::Primary
          } else {
            ButtonKind::Ghost
          },
          true,
          move || {
            app_c.state::<Mutex<AppState>>().lock().unwrap().page = index as u8;
            refresh(&app_c);
          },
        );
      }

      ui.spacer(0.0, 4.0);
      ui.separator();
      ui.spacer(0.0, 4.0);

      let app_c = app.clone();
      let label = if snap.dark {
        "Use light theme"
      } else {
        "Use dark theme"
      };
      ui.button_ghost(label, move || {
        {
          let app_state = app_c.state::<Mutex<AppState>>();
          let mut state = app_state.lock().unwrap();
          state.dark = !state.dark;
        }
        refresh(&app_c);
      })
      .tooltip("Switches the native UI theme at runtime");

      ui.spacer(0.0, 4.0);
      ui.caption("Right-click the button below for a context menu");
      let app_menu = app.clone();
      let notifications_checked = snap.notifications;
      ui.button_secondary("Context menu", move || {})
        .context_menu(vec![
          ContextMenuItem::new("Enable notifications", {
            let app = app_menu.clone();
            let target = !notifications_checked;
            move || {
              app.state::<Mutex<AppState>>().lock().unwrap().notifications = target;
              refresh(&app);
            }
          })
          .checked(notifications_checked),
          ContextMenuItem::separator(),
          ContextMenuItem::new("Reset counter", {
            let app = app_menu.clone();
            move || {
              app.state::<Mutex<AppState>>().lock().unwrap().count = 0;
              refresh(&app);
            }
          }),
          ContextMenuItem::new("Reset all fields", {
            let app = app_menu.clone();
            move || {
              let app_state = app.state::<Mutex<AppState>>();
              let mut state = app_state.lock().unwrap();
              state.name = "Tauri".into();
              state.count = 0;
              state.enabled = true;
              state.items_checked = vec![false; LIST_ITEMS];
              drop(state);
              refresh(&app);
            }
          }),
        ]);
    },
  );
}

fn build_content(ui: &mut Ui, app: &AppHandle, snap: &AppState, theme: &Theme) {
  ui.scroll_with(
    "content",
    ContainerStyle::new()
      .grow(1.0)
      .padding(24.0)
      .gap(14.0)
      .align(tauri::ui::AlignItems::Stretch),
    None,
    |ui| match snap.page {
      1 => build_widgets_page(ui, app, snap, theme),
      2 => build_list_page(ui, app, snap, theme),
      _ => build_dashboard_page(ui, app, snap, theme),
    },
  );
}

fn build_dashboard_page(ui: &mut Ui, app: &AppHandle, snap: &AppState, theme: &Theme) {
  ui.heading("Dashboard")
    .animate(AnimationSpec::slide_in_y(10.0, 240));
  ui.text("A Tauri application rendered directly with OpenGL 3.3 Core. No WebView2, WebKit, Chromium or CEF.");

  ui.panel_with(
    ContainerStyle::new()
      .gap(12.0)
      .padding(16.0)
      .radius(10.0)
      .background(theme.surface)
      .border(1.0, theme.border)
      .shadow(true),
    |ui| {
      ui.row_with(
        ContainerStyle::new()
          .gap(10.0)
          .align(tauri::ui::AlignItems::Center),
        |ui| {
          let app_dec = app.clone();
          ui.button_with("−", ButtonKind::Secondary, true, move || {
            increment(app_dec.state::<Mutex<AppState>>(), -1);
            refresh(&app_dec);
          })
          .tooltip("Decrease the counter using a Tauri command");

          ui.label_styled(
            format!("Count: {}", snap.count),
            20.0,
            tauri::ui::FontWeight::Semibold,
            None,
            tauri::ui::TextAlign::Left,
            false,
          );

          let app_inc = app.clone();
          ui.button("+", move || {
            increment(app_inc.state::<Mutex<AppState>>(), 1);
            refresh(&app_inc);
          })
          .tooltip("Increase the counter using a Tauri command");

          let count_delta = -snap.count;
          let app_reset = app.clone();
          ui.button_ghost("Reset", move || {
            increment(app_reset.state::<Mutex<AppState>>(), count_delta);
            refresh(&app_reset);
          });
        },
      );
      ui.caption(greet(app.state::<Mutex<AppState>>(), snap.name.clone()));
    },
  )
  .animate(AnimationSpec::fade_in(260))
  .context_menu(vec![ContextMenuItem::new("Reset counter from panel", {
    let app = app.clone();
    move || {
      app.state::<Mutex<AppState>>().lock().unwrap().count = 0;
      refresh(&app);
    }
  })]);

  ui.row_with(ContainerStyle::new().gap(14.0).grow(1.0), |ui| {
    ui.column_with(
      ContainerStyle::new()
        .grow(1.0)
        .gap(10.0)
        .padding(16.0)
        .radius(10.0)
        .background(theme.surface)
        .border(1.0, theme.border),
      |ui| {
        ui.label_styled(
          "Text input",
          16.0,
          tauri::ui::FontWeight::Semibold,
          None,
          tauri::ui::TextAlign::Left,
          false,
        );
        let app_input = app.clone();
        ui.text_input("name", &snap.name, "Type your name…", move |value| {
          app_input.state::<Mutex<AppState>>().lock().unwrap().name = value;
          refresh(&app_input);
        })
        .tooltip("Native single-line text input with keyboard editing");
        ui.caption(format!("Bound value: {}", snap.name));

        let app_check = app.clone();
        ui.checkbox("enabled", "Enable greeting", snap.enabled, move |checked| {
          app_check.state::<Mutex<AppState>>().lock().unwrap().enabled = checked;
          refresh(&app_check);
        });

        ui.dropdown("size", &["Small", "Medium", "Large"], snap.size_index, {
          let app_drop = app.clone();
          move |index| {
            app_drop
              .state::<Mutex<AppState>>()
              .lock()
              .unwrap()
              .size_index = index;
            refresh(&app_drop);
          }
        })
        .tooltip("Native dropdown with an animated popup");
      },
    );

    ui.column_with(
      ContainerStyle::new()
        .grow(1.0)
        .gap(10.0)
        .padding(16.0)
        .radius(10.0)
        .background(theme.surface)
        .border(1.0, theme.border),
      |ui| {
        ui.label_styled(
          "Radio group",
          16.0,
          tauri::ui::FontWeight::Semibold,
          None,
          tauri::ui::TextAlign::Left,
          false,
        );
        for (index, label) in ["Blue accent", "Green accent", "Amber accent"]
          .iter()
          .enumerate()
        {
          let app_radio = app.clone();
          ui.radio_group(
            "accent",
            &format!("accent-{index}"),
            label,
            snap.accent == index as u8,
            move |_| {
              app_radio.state::<Mutex<AppState>>().lock().unwrap().accent = index as u8;
              refresh(&app_radio);
            },
          );
        }
        ui.caption("Radio buttons share selection state per group.");

        ui.spacer(0.0, 2.0);
        ui.row(|ui| {
          ui.icon(Icon::Check, 22.0);
          ui.icon(Icon::Star, 22.0);
          ui.icon(Icon::Heart, 22.0);
          ui.icon(Icon::Settings, 22.0);
          ui.icon(Icon::Search, 22.0);
          ui.icon(Icon::Info, 22.0);
        });
      },
    );
  });
}

fn build_widgets_page(ui: &mut Ui, app: &AppHandle, snap: &AppState, theme: &Theme) {
  ui.heading("Widgets")
    .animate(AnimationSpec::slide_in_y(10.0, 240));
  ui.text(
    "Every widget below is laid out by the native flexbox engine and drawn by the OpenGL renderer.",
  );

  ui.grid(3, |ui| {
    for (index, (title, body)) in [
      (
        "Buttons",
        "Primary, secondary, ghost, danger and disabled button styles.",
      ),
      (
        "Inputs",
        "Single-line text input with caret, selection focus and keyboard editing.",
      ),
      (
        "Overlays",
        "Dropdowns, tooltips and context menus drawn as layered panels.",
      ),
      (
        "Layout",
        "Column, row, wrap, grid, grow and scroll containers.",
      ),
      (
        "Textures",
        "Images are decoded with `image` and packed into the shared atlas.",
      ),
      (
        "Animation",
        "Hover, press, scroll and entrance animations are time driven.",
      ),
    ]
    .iter()
    .enumerate()
    {
      ui.column_with(
        ContainerStyle::new()
          .gap(6.0)
          .padding(12.0)
          .radius(10.0)
          .background(theme.surface)
          .border(1.0, theme.border),
        |ui| {
          ui.label_styled(
            *title,
            15.0,
            tauri::ui::FontWeight::Semibold,
            None,
            tauri::ui::TextAlign::Left,
            false,
          );
          ui.text(*body);
        },
      )
      .animate(AnimationSpec::slide_in_y(8.0, 200 + index as u32 * 40));
    }
  });

  ui.panel_with(
    ContainerStyle::new()
      .gap(12.0)
      .padding(16.0)
      .radius(10.0)
      .background(theme.surface)
      .border(1.0, theme.border),
    |ui| {
      ui.label_styled(
        "Buttons",
        16.0,
        tauri::ui::FontWeight::Semibold,
        None,
        tauri::ui::TextAlign::Left,
        false,
      );
      ui.row_with(ContainerStyle::new().gap(10.0).wrap(true), |ui| {
        ui.button("Primary", || {});
        ui.button_secondary("Secondary", || {});
        ui.button_ghost("Ghost", || {});
        ui.button_danger("Danger", || {});
        ui.button_with("Disabled", ButtonKind::Primary, false, || {});
      });

      ui.separator();

      ui.label_styled(
        "Images & icons",
        16.0,
        tauri::ui::FontWeight::Semibold,
        None,
        tauri::ui::TextAlign::Left,
        false,
      );
      ui.row_with(
        ContainerStyle::new()
          .gap(14.0)
          .align(tauri::ui::AlignItems::Center),
        |ui| {
          // A generated 32x32 gradient texture.
          let mut pixels = Vec::with_capacity(32 * 32 * 4);
          for y in 0..32u32 {
            for x in 0..32u32 {
              pixels.extend_from_slice(&[(x * 8) as u8, (y * 8) as u8, 220, 255]);
            }
          }
          ui.image("logo", ImageSource::from_rgba(32, 32, pixels), 72.0, 72.0);
          for icon in [
            Icon::Folder,
            Icon::File,
            Icon::Trash,
            Icon::Sun,
            Icon::Moon,
            Icon::Menu,
            Icon::ArrowRight,
          ] {
            ui.icon(icon, 24.0);
          }
        },
      );

      ui.separator();

      ui.label_styled(
        "Hover & press states",
        16.0,
        tauri::ui::FontWeight::Semibold,
        None,
        tauri::ui::TextAlign::Left,
        false,
      );
      ui.row_with(ContainerStyle::new().gap(10.0), |ui| {
        ui.button_secondary("Hover me", || {})
          .tooltip("Tooltips appear after 550 ms of hover");
        let app_c = app.clone();
        ui.button("Increment from widgets page", move || {
          increment(app_c.state::<Mutex<AppState>>(), 1);
          refresh(&app_c);
        });
        ui.text(format!("Count is {}", snap.count));
      });

      ui.separator();

      ui.label_styled(
        "Modern controls",
        16.0,
        tauri::ui::FontWeight::Semibold,
        None,
        tauri::ui::TextAlign::Left,
        false,
      );

      let app_switch = app.clone();
      ui.switch(
        "notifications",
        "Enable notifications",
        snap.notifications,
        move |checked| {
          app_switch
            .state::<Mutex<AppState>>()
            .lock()
            .unwrap()
            .notifications = checked;
          refresh(&app_switch);
        },
      )
      .tooltip("Animated toggle switch");

      let app_slider = app.clone();
      ui.slider("volume", snap.volume, 0.0, 100.0, 5.0, move |value| {
        app_slider.state::<Mutex<AppState>>().lock().unwrap().volume = value;
        refresh(&app_slider);
      });
      ui.caption(format!("Volume: {:.0}%", snap.volume));
      ui.progress(snap.volume / 100.0);

      let app_tabs = app.clone();
      ui.tabs(
        "tabs",
        &["Overview", "Details", "History"],
        snap.tab,
        move |index| {
          app_tabs.state::<Mutex<AppState>>().lock().unwrap().tab = index;
          refresh(&app_tabs);
        },
      );
      let tab_text = match snap.tab {
        1 => "Second tab content: switching tabs is handled natively.",
        2 => "Third tab content: keyboard Left/Right works when focused.",
        _ => "First tab content: click a tab or use the arrow keys.",
      };
      ui.caption(tab_text);

      ui.grid_template(&[1.0, 2.0], ContainerStyle::new().gap(10.0), |ui| {
        ui.button_secondary("1/3 width", || {});
        ui.button_secondary("2/3 width", || {});
      });

      let app_collapse = app.clone();
      ui.collapsible(
        "advanced",
        "Advanced settings",
        snap.advanced_open,
        move |open| {
          app_collapse
            .state::<Mutex<AppState>>()
            .lock()
            .unwrap()
            .advanced_open = open;
          refresh(&app_collapse);
        },
        |ui| {
          let app_notes = app.clone();
          ui.text_area(
            "notes",
            &snap.notes,
            "Type multi-line notes…",
            4,
            move |value| {
              app_notes.state::<Mutex<AppState>>().lock().unwrap().notes = value;
              refresh(&app_notes);
            },
          )
          .tooltip("Multi-line text area with Enter for new lines");
          let app_pw = app.clone();
          ui.password_input("token", "", "API token (masked)", move |value| {
            app_pw.state::<Mutex<AppState>>().lock().unwrap().token = value;
            refresh(&app_pw);
          });
          ui.row_with(
            ContainerStyle::new()
              .gap(10.0)
              .align(tauri::ui::AlignItems::Center),
            |ui| {
              ui.spinner(22.0);
              ui.caption("Spinner requests continuous frames only while visible.");
            },
          );
        },
      );

      ui.row_with(
        ContainerStyle::new()
          .gap(10.0)
          .align(tauri::ui::AlignItems::Center),
        |ui| {
          let app_modal = app.clone();
          ui.button_secondary("Open modal dialog", move || {
            app_modal
              .state::<Mutex<AppState>>()
              .lock()
              .unwrap()
              .show_modal = true;
            refresh(&app_modal);
          });
          ui.caption("Text inputs support selection, clipboard and undo/redo.");
        },
      );
    },
  );
}

fn build_list_page(ui: &mut Ui, app: &AppHandle, snap: &AppState, theme: &Theme) {
  ui.heading("Scroll Container")
    .animate(AnimationSpec::slide_in_y(10.0, 240));
  ui.caption("Scroll with the mouse wheel or drag the scrollbar on the right.");

  let app_list = app.clone();
  let item_checked = snap.items_checked.clone();
  ui.scroll_with(
    "list",
    ContainerStyle::new()
      .padding(12.0)
      .gap(4.0)
      .radius(10.0)
      .background(theme.surface)
      .border(1.0, theme.border),
    Some(390.0),
    move |ui| {
      for index in 0..LIST_ITEMS {
        let app_item = app_list.clone();
        ui.checkbox(
          &format!("row{index}"),
          &format!("List item #{index} — interactive row inside a scissored scroll container"),
          item_checked[index],
          move |checked| {
            app_item
              .state::<Mutex<AppState>>()
              .lock()
              .unwrap()
              .items_checked[index] = checked;
            refresh(&app_item);
          },
        );
      }
    },
  );
}

fn main() {
  tauri::Builder::default()
    .manage(Mutex::new(AppState::default()))
    .invoke_handler(tauri::generate_handler![greet, increment])
    .setup(|app| {
      let handle = app.handle().clone();
      let snapshot = app.state::<Mutex<AppState>>().lock().unwrap().clone();
      app.window("main", move |ui| build_ui(ui, &handle, &snapshot))?;

      if std::env::var_os("NATIVE_UI_MULTI").is_some() {
        let close_handle = app.handle().clone();
        let second_handle = app.handle().clone();
        app.window("second", move |ui| {
          ui.window_title("Second Window – Tauri Native");
          ui.column_with(ContainerStyle::new().padding(24.0).gap(12.0), |ui| {
            ui.heading("Second Window");
            ui.text("Each native window owns its own OpenGL context and UI tree.");
            let close_handle = close_handle.clone();
            ui.button("Close this window", move || {
              if let Some(window) = close_handle.get_webview_window("second") {
                let _ = window.close();
              }
            });
            let parent_handle = second_handle.clone();
            ui.button_secondary("Close main window", move || {
              if let Some(window) = parent_handle.get_webview_window("main") {
                let _ = window.close();
              }
            });
          });
        })?;
      }

      if let Ok(ms) = std::env::var("NATIVE_UI_AUTO_EXIT_MS") {
        let delay = ms.parse::<u64>().unwrap_or(1200);
        let app_handle = app.handle().clone();
        std::thread::spawn(move || {
          std::thread::sleep(Duration::from_millis(delay));
          app_handle.exit(0);
        });
      }
      Ok(())
    })
    .run(tauri::generate_context!())
    .expect("error while running native Tauri application");
}
