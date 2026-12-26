// Copyright 2019-2024 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

use std::{
  sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
  },
  time::{Duration, Instant},
};

use tauri_ui::{
  AccessibilityRole, AnimationSpec, ContainerStyle, ContextMenuItem, Icon, ImageFit, ImageSource,
  Key, MenuBarMenu, Modifiers, PointerButton, TableColumn, TextSpan, TreeNode, Ui, UiInput, fr,
  percent, px,
};

fn left_click(ui: &mut Ui, x: f32, y: f32, now: Instant) {
  ui.handle_input(UiInput::PointerMoved { x, y }, now);
  ui.handle_input(
    UiInput::PointerButton {
      x,
      y,
      button: PointerButton::Left,
      modifiers: Modifiers::default(),
      pressed: true,
    },
    now,
  );
  ui.handle_input(
    UiInput::PointerButton {
      x,
      y,
      button: PointerButton::Left,
      modifiers: Modifiers::default(),
      pressed: false,
    },
    now,
  );
}

fn run_actions(ui: &mut Ui) {
  for action in ui.take_actions() {
    action();
  }
}

#[test]
fn column_and_row_layout() {
  let mut ui = Ui::new();
  ui.set_viewport(800, 600, 1.0);
  ui.apply(|ui| {
    ui.column_with(ContainerStyle::new().padding(20.0).gap(10.0), |ui| {
      ui.text("Hello");
      ui.button("Click", || {});
      ui.row(|ui| {
        ui.button_secondary("A", || {});
        ui.button_secondary("B", || {});
      });
    });
  });
  ui.prepare(Instant::now());

  let label = ui.rect_of_label("Hello").expect("label laid out");
  assert_eq!((label.x, label.y), (20.0, 20.0));
  assert!(label.width > 0.0);
  assert!(label.height > 0.0);

  // Buttons in the row are placed next to each other on the same line.
  let a = ui.rect_of_label("A").expect("button A");
  let b = ui.rect_of_label("B").expect("button B");
  assert_eq!(a.y, b.y);
  assert!(b.x >= a.x + a.width);
  assert!(a.y > label.y + label.height);
}

#[test]
fn grid_layout_places_cells() {
  let mut ui = Ui::new();
  ui.set_viewport(600, 400, 1.0);
  ui.apply(|ui| {
    ui.grid(2, |ui| {
      ui.checkbox("c1", "One", false, |_| {});
      ui.checkbox("c2", "Two", false, |_| {});
      ui.checkbox("c3", "Three", false, |_| {});
      ui.checkbox("c4", "Four", false, |_| {});
    });
  });
  ui.prepare(Instant::now());
  let c1 = ui.widget_rect("c1").unwrap();
  let c2 = ui.widget_rect("c2").unwrap();
  let c3 = ui.widget_rect("c3").unwrap();
  let c4 = ui.widget_rect("c4").unwrap();
  assert!((c1.y - c2.y).abs() < 0.01);
  assert!(c3.y > c1.y);
  assert!((c3.y - c4.y).abs() < 0.01);
  assert!(c2.x > c1.x);
  assert!((c1.y - c3.y - c4.y + c3.y).abs() < 100.0);
  assert!((c1.x - c3.x).abs() < 0.01);
  assert!((c1.width - c2.width).abs() < 0.01);
}

#[test]
fn button_click_invokes_callback() {
  let mut ui = Ui::new();
  ui.set_viewport(400, 300, 1.0);
  let count = Arc::new(AtomicUsize::new(0));
  let c = count.clone();
  ui.apply(|ui| {
    ui.column(|ui| {
      ui.button("Run", move || {
        c.fetch_add(1, Ordering::SeqCst);
      });
    });
  });
  ui.prepare(Instant::now());
  let rect = ui.rect_of_label("Run").unwrap();
  let (cx, cy) = rect.center();
  left_click(&mut ui, cx, cy, Instant::now());
  run_actions(&mut ui);
  assert_eq!(count.load(Ordering::SeqCst), 1);
  // Releasing outside must not trigger.
  let r2 = ui.rect_of_label("Run").unwrap();
  let (cx2, cy2) = r2.center();
  let now = Instant::now();
  ui.handle_input(UiInput::PointerMoved { x: cx2, y: cy2 }, now);
  ui.handle_input(
    UiInput::PointerButton {
      x: cx2,
      y: cy2,
      button: PointerButton::Left,
      modifiers: Modifiers::default(),
      pressed: true,
    },
    now,
  );
  ui.handle_input(
    UiInput::PointerButton {
      x: 390.0,
      y: 290.0,
      button: PointerButton::Left,
      modifiers: Modifiers::default(),
      pressed: false,
    },
    now,
  );
  run_actions(&mut ui);
  assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[test]
fn disabled_button_does_not_fire() {
  let mut ui = Ui::new();
  ui.set_viewport(400, 300, 1.0);
  let count = Arc::new(AtomicUsize::new(0));
  let c = count.clone();
  ui.apply(|ui| {
    ui.button_with("Nope", tauri_ui::ButtonKind::Secondary, false, move || {
      c.fetch_add(1, Ordering::SeqCst);
    });
  });
  ui.prepare(Instant::now());
  let rect = ui.rect_of_label("Nope").unwrap();
  let (cx, cy) = rect.center();
  left_click(&mut ui, cx, cy, Instant::now());
  run_actions(&mut ui);
  assert_eq!(count.load(Ordering::SeqCst), 0);
}

#[test]
fn checkbox_toggles_and_persists_state() {
  let mut ui = Ui::new();
  ui.set_viewport(400, 300, 1.0);
  let values = Arc::new(Mutex::new(Vec::new()));
  let v = values.clone();
  ui.apply(|ui| {
    ui.checkbox("agree", "Agree", false, move |checked| {
      v.lock().unwrap().push(checked);
    });
  });
  ui.prepare(Instant::now());
  let rect = ui.widget_rect("agree").unwrap();
  let (cx, cy) = rect.center();
  left_click(&mut ui, cx, cy, Instant::now());
  run_actions(&mut ui);
  assert_eq!(*values.lock().unwrap(), vec![true]);
  // Rebuilding with the same bound value keeps the toggled state.
  ui.apply(|ui| {
    ui.checkbox("agree", "Agree", false, |_| {});
  });
  let rect = ui.widget_rect("agree").unwrap();
  let (cx, cy) = rect.center();
  left_click(&mut ui, cx, cy, Instant::now());
  run_actions(&mut ui);
  assert_eq!(*values.lock().unwrap(), vec![true]);
  // Rebind to true then click toggles back to false.
  ui.apply(|ui| {
    let v = values.clone();
    ui.checkbox("agree", "Agree", true, move |checked| {
      v.lock().unwrap().push(checked);
    });
  });
  let rect = ui.widget_rect("agree").unwrap();
  let (cx, cy) = rect.center();
  left_click(&mut ui, cx, cy, Instant::now());
  run_actions(&mut ui);
  assert_eq!(*values.lock().unwrap(), vec![true, false]);
}

#[test]
fn text_input_typing_and_editing() {
  let mut ui = Ui::new();
  ui.set_viewport(500, 300, 1.0);
  let latest = Arc::new(Mutex::new(String::new()));
  let l = latest.clone();
  ui.apply(|ui| {
    ui.text_input("name", "", "Your name", move |value| {
      *l.lock().unwrap() = value;
    });
  });
  ui.prepare(Instant::now());
  let rect = ui.widget_rect("name").unwrap();
  let (cx, cy) = rect.center();
  left_click(&mut ui, cx, cy, Instant::now());
  let now = Instant::now();
  ui.handle_input(
    UiInput::Text {
      text: "hello".into(),
    },
    now,
  );
  run_actions(&mut ui);
  assert_eq!(*latest.lock().unwrap(), "hello");

  let now = now + Duration::from_millis(10);
  ui.handle_input(
    UiInput::Key {
      key: Key::Backspace,
      pressed: true,
      modifiers: Modifiers::default(),
    },
    now,
  );
  ui.handle_input(
    UiInput::Key {
      key: Key::Left,
      pressed: true,
      modifiers: Modifiers::default(),
    },
    now,
  );
  ui.handle_input(UiInput::Text { text: "X".into() }, now);
  run_actions(&mut ui);
  assert_eq!(*latest.lock().unwrap(), "helXl");
}

#[test]
fn radio_group_selection() {
  let mut ui = Ui::new();
  ui.set_viewport(400, 300, 1.0);
  let selected = Arc::new(Mutex::new(String::new()));
  let s = selected.clone();
  ui.apply(|ui| {
    ui.column(|ui| {
      let s1 = s.clone();
      ui.radio_group("color", "red", "Red", true, move |_| {
        *s1.lock().unwrap() = "red".into();
      });
      let s2 = s.clone();
      ui.radio_group("color", "blue", "Blue", false, move |_| {
        *s2.lock().unwrap() = "blue".into();
      });
    });
  });
  ui.prepare(Instant::now());
  let rect = ui.widget_rect("blue").unwrap();
  let (cx, cy) = rect.center();
  left_click(&mut ui, cx, cy, Instant::now());
  run_actions(&mut ui);
  assert_eq!(*selected.lock().unwrap(), "blue");
}

#[test]
fn dropdown_opens_and_selects_option() {
  let mut ui = Ui::new();
  ui.set_viewport(400, 300, 1.0);
  let selected = Arc::new(Mutex::new(usize::MAX));
  let s = selected.clone();
  ui.apply(|ui| {
    ui.dropdown("size", &["Small", "Medium", "Large"], 0, move |idx| {
      *s.lock().unwrap() = idx;
    });
  });
  let now = Instant::now();
  ui.prepare(now);
  let rect = ui.widget_rect("size").unwrap();
  let (cx, cy) = rect.center();
  left_click(&mut ui, cx, cy, now);
  ui.prepare(now);
  let option_rects = ui.dropdown_option_rects("size");
  assert_eq!(option_rects.len(), 3);
  let target = option_rects[2];
  let (ox, oy) = target.center();
  left_click(&mut ui, ox, oy, now + Duration::from_millis(16));
  run_actions(&mut ui);
  assert_eq!(*selected.lock().unwrap(), 2);
  assert!(ui.dropdown_option_rects("size").is_empty());
}

#[test]
fn context_menu_click_runs_action() {
  let mut ui = Ui::new();
  ui.set_viewport(400, 300, 1.0);
  let fired = Arc::new(AtomicUsize::new(0));
  let f = fired.clone();
  ui.apply(|ui| {
    ui.button("Menu", || {})
      .context_menu(vec![ContextMenuItem::new("Copy", move || {
        f.fetch_add(1, Ordering::SeqCst);
      })]);
  });
  ui.prepare(Instant::now());
  let rect = ui.rect_of_label("Menu").unwrap();
  let (cx, cy) = rect.center();
  let now = Instant::now();
  ui.handle_input(UiInput::PointerMoved { x: cx, y: cy }, now);
  ui.handle_input(
    UiInput::PointerButton {
      x: cx,
      y: cy,
      button: PointerButton::Right,
      modifiers: Modifiers::default(),
      pressed: true,
    },
    now,
  );
  ui.prepare(now);
  let items = ui.context_menu_item_rects();
  assert_eq!(items.len(), 1);
  let (ix, iy) = items[0].center();
  left_click(&mut ui, ix, iy, now + Duration::from_millis(16));
  run_actions(&mut ui);
  assert_eq!(fired.load(Ordering::SeqCst), 1);
  assert!(ui.context_menu_item_rects().is_empty());
}

#[test]
fn tooltip_appears_after_hover_delay() {
  let mut ui = Ui::new();
  ui.set_viewport(400, 300, 1.0);
  ui.apply(|ui| {
    ui.button("Hover", || {}).tooltip("Helpful text");
  });
  let t0 = Instant::now();
  ui.prepare(t0);
  let rect = ui.rect_of_label("Hover").unwrap();
  let (cx, cy) = rect.center();
  ui.handle_input(UiInput::PointerMoved { x: cx, y: cy }, t0);
  ui.prepare(t0);
  assert_eq!(ui.tooltip_text(), None);
  let t1 = t0 + Duration::from_millis(600);
  ui.prepare(t1);
  ui.prepare(t1);
  assert_eq!(ui.tooltip_text(), Some("Helpful text"));
  ui.handle_input(UiInput::PointerLeft, t1);
  ui.prepare(t1);
  assert_eq!(ui.tooltip_text(), None);
}

#[test]
fn scroll_container_clips_and_scrolls() {
  let mut ui = Ui::new();
  ui.set_viewport(400, 300, 1.0);
  ui.apply(|ui| {
    ui.scroll("list", Some(100.0), |ui| {
      for i in 0..10 {
        ui.checkbox(&format!("item{i}"), &format!("Item {i}"), false, |_| {});
      }
    });
  });
  ui.prepare(Instant::now());
  let before = ui.widget_rect("item0").unwrap();
  let scroll_rect = ui.widget_rect("list").unwrap();
  assert!(scroll_rect.height <= 100.0 + 0.01);
  let (cx, cy) = scroll_rect.center();
  let now = Instant::now();
  ui.handle_input(UiInput::PointerMoved { x: cx, y: cy }, now);
  ui.handle_input(UiInput::MouseWheel { y: -60.0 }, now);
  for step in 1..=30 {
    ui.prepare(now + Duration::from_millis(step * 16));
  }
  let after = ui.widget_rect("item0").unwrap();
  assert!(after.y < before.y - 10.0);
}

#[test]
fn animations_request_frames_until_done() {
  let mut ui = Ui::new();
  ui.set_viewport(400, 300, 1.0);
  ui.apply(|ui| {
    ui.button("Animated", || {})
      .animate(AnimationSpec::fade_in(200));
  });
  let t0 = Instant::now();
  let r0 = ui.prepare(t0);
  assert!(r0.animating);
  let r1 = ui.prepare(t0 + Duration::from_millis(100));
  assert!(r1.animating);
  let r2 = ui.prepare(t0 + Duration::from_millis(400));
  assert!(!r2.animating || r2.next_deadline.is_some());
}

#[test]
fn dpi_scale_converts_input_coordinates() {
  let mut ui = Ui::new();
  ui.set_viewport(800, 600, 2.0);
  let count = Arc::new(AtomicUsize::new(0));
  let c = count.clone();
  ui.apply(|ui| {
    ui.column_with(ContainerStyle::new().padding(20.0), |ui| {
      ui.button("Scaled", move || {
        c.fetch_add(1, Ordering::SeqCst);
      });
    });
  });
  ui.prepare(Instant::now());
  let rect = ui.rect_of_label("Scaled").unwrap();
  // Logical coordinates -> physical pixels for the input event.
  let (cx, cy) = rect.center();
  left_click(&mut ui, cx * 2.0, cy * 2.0, Instant::now());
  run_actions(&mut ui);
  assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[test]
fn ui_is_send() {
  fn assert_send<T: Send>() {}
  assert_send::<Ui>();
}

#[test]
fn image_and_icon_widgets_layout() {
  let mut ui = Ui::new();
  ui.set_viewport(400, 300, 1.0);
  ui.apply(|ui| {
    ui.row(|ui| {
      ui.image(
        "logo",
        ImageSource::from_rgba(2, 2, vec![255; 16]),
        64.0,
        48.0,
      );
      ui.icon(Icon::Settings, 24.0);
    });
  });
  ui.prepare(Instant::now());
  let image = ui.widget_rect("logo").unwrap();
  assert_eq!((image.width, image.height), (64.0, 48.0));
}

fn key_press(ui: &mut Ui, key: Key, modifiers: Modifiers, now: Instant) {
  ui.handle_input(
    UiInput::Key {
      key,
      pressed: true,
      modifiers,
    },
    now,
  );
}

fn shift() -> Modifiers {
  Modifiers {
    shift: true,
    ..Default::default()
  }
}

fn ctrl() -> Modifiers {
  Modifiers {
    ctrl: true,
    ..Default::default()
  }
}

#[test]
fn text_input_select_all_then_type_replaces_selection() {
  let mut ui = Ui::new();
  ui.set_viewport(500, 300, 1.0);
  let latest = Arc::new(Mutex::new(String::new()));
  let l = latest.clone();
  ui.apply(|ui| {
    ui.text_input("name", "", "Name", move |value| {
      *l.lock().unwrap() = value;
    });
  });
  ui.prepare(Instant::now());
  let rect = ui.widget_rect("name").unwrap();
  let (cx, cy) = rect.center();
  let now = Instant::now();
  left_click(&mut ui, cx, cy, now);
  ui.handle_input(
    UiInput::Text {
      text: "hello".into(),
    },
    now,
  );
  run_actions(&mut ui);
  assert_eq!(*latest.lock().unwrap(), "hello");

  key_press(&mut ui, Key::SelectAll, ctrl(), now);
  ui.handle_input(UiInput::Text { text: "bye".into() }, now);
  run_actions(&mut ui);
  assert_eq!(*latest.lock().unwrap(), "bye");
}

#[test]
fn text_input_shift_selection_and_backspace() {
  let mut ui = Ui::new();
  ui.set_viewport(500, 300, 1.0);
  let latest = Arc::new(Mutex::new(String::new()));
  let l = latest.clone();
  ui.apply(|ui| {
    ui.text_input("name", "hello", "Name", move |value| {
      *l.lock().unwrap() = value;
    });
  });
  ui.prepare(Instant::now());
  let rect = ui.widget_rect("name").unwrap();
  let (cx, cy) = rect.center();
  let now = Instant::now();
  left_click(&mut ui, cx, cy, now);
  key_press(&mut ui, Key::Left, shift(), now);
  key_press(&mut ui, Key::Left, shift(), now);
  key_press(&mut ui, Key::Backspace, Modifiers::default(), now);
  run_actions(&mut ui);
  assert_eq!(*latest.lock().unwrap(), "hel");
}

#[test]
fn text_input_undo_and_redo() {
  let mut ui = Ui::new();
  ui.set_viewport(500, 300, 1.0);
  let latest = Arc::new(Mutex::new(String::new()));
  let l = latest.clone();
  ui.apply(|ui| {
    ui.text_input("name", "", "Name", move |value| {
      *l.lock().unwrap() = value;
    });
  });
  ui.prepare(Instant::now());
  let rect = ui.widget_rect("name").unwrap();
  let (cx, cy) = rect.center();
  let now = Instant::now();
  left_click(&mut ui, cx, cy, now);
  ui.handle_input(UiInput::Text { text: "abc".into() }, now);
  run_actions(&mut ui);
  assert_eq!(*latest.lock().unwrap(), "abc");
  key_press(&mut ui, Key::Undo, ctrl(), now);
  run_actions(&mut ui);
  assert_eq!(*latest.lock().unwrap(), "");
  key_press(&mut ui, Key::Redo, ctrl(), now);
  run_actions(&mut ui);
  assert_eq!(*latest.lock().unwrap(), "abc");
}

#[test]
fn text_area_supports_multiline_editing() {
  let mut ui = Ui::new();
  ui.set_viewport(500, 300, 1.0);
  let latest = Arc::new(Mutex::new(String::new()));
  let l = latest.clone();
  ui.apply(|ui| {
    ui.text_area("bio", "line1", "Bio", 4, move |value| {
      *l.lock().unwrap() = value;
    });
  });
  ui.prepare(Instant::now());
  let rect = ui.widget_rect("bio").unwrap();
  assert!(rect.height > 60.0, "text area should span multiple rows");
  let (cx, cy) = rect.center();
  let now = Instant::now();
  left_click(&mut ui, cx, cy, now);
  key_press(&mut ui, Key::End, Modifiers::default(), now);
  key_press(&mut ui, Key::Enter, Modifiers::default(), now);
  ui.handle_input(UiInput::Text { text: "two".into() }, now);
  run_actions(&mut ui);
  assert_eq!(*latest.lock().unwrap(), "line1\ntwo");
  key_press(&mut ui, Key::Backspace, Modifiers::default(), now);
  run_actions(&mut ui);
  assert_eq!(*latest.lock().unwrap(), "line1\ntw");
}

#[test]
fn password_input_tracks_plain_text() {
  let mut ui = Ui::new();
  ui.set_viewport(500, 300, 1.0);
  let latest = Arc::new(Mutex::new(String::new()));
  let l = latest.clone();
  ui.apply(|ui| {
    ui.password_input("pw", "", "Password", move |value| {
      *l.lock().unwrap() = value;
    });
  });
  ui.prepare(Instant::now());
  let rect = ui.widget_rect("pw").unwrap();
  let (cx, cy) = rect.center();
  let now = Instant::now();
  left_click(&mut ui, cx, cy, now);
  ui.handle_input(
    UiInput::Text {
      text: "secret".into(),
    },
    now,
  );
  run_actions(&mut ui);
  assert_eq!(*latest.lock().unwrap(), "secret");
}

#[test]
fn switch_toggles_callback_and_state() {
  let mut ui = Ui::new();
  ui.set_viewport(400, 300, 1.0);
  let values = Arc::new(Mutex::new(Vec::new()));
  let v = values.clone();
  ui.apply(|ui| {
    ui.switch("notify", "Notifications", false, move |checked| {
      v.lock().unwrap().push(checked);
    });
  });
  ui.prepare(Instant::now());
  let rect = ui.widget_rect("notify").unwrap();
  let (cx, cy) = rect.center();
  left_click(&mut ui, cx, cy, Instant::now());
  run_actions(&mut ui);
  assert_eq!(*values.lock().unwrap(), vec![true]);
  let (cx, cy) = ui.widget_rect("notify").unwrap().center();
  left_click(&mut ui, cx, cy, Instant::now());
  run_actions(&mut ui);
  assert_eq!(*values.lock().unwrap(), vec![true, false]);
}

#[test]
fn slider_click_and_drag_update_value() {
  let mut ui = Ui::new();
  ui.set_viewport(500, 300, 1.0);
  let values = Arc::new(Mutex::new(Vec::new()));
  let v = values.clone();
  ui.apply(|ui| {
    ui.slider("vol", 0.0, 0.0, 100.0, 10.0, move |value| {
      v.lock().unwrap().push(value);
    });
  });
  ui.prepare(Instant::now());
  let rect = ui.widget_rect("vol").unwrap();
  let (cx, cy) = rect.center();
  let now = Instant::now();
  ui.handle_input(UiInput::PointerMoved { x: cx, y: cy }, now);
  ui.handle_input(
    UiInput::PointerButton {
      x: cx,
      y: cy,
      button: PointerButton::Left,
      pressed: true,
      modifiers: Modifiers::default(),
    },
    now,
  );
  run_actions(&mut ui);
  assert_eq!(*values.lock().unwrap(), vec![50.0]);

  // Drag to the far right edge of the track.
  let right = rect.x + rect.width - 8.0;
  ui.handle_input(UiInput::PointerMoved { x: right, y: cy }, now);
  ui.handle_input(
    UiInput::PointerButton {
      x: right,
      y: cy,
      button: PointerButton::Left,
      pressed: false,
      modifiers: Modifiers::default(),
    },
    now,
  );
  run_actions(&mut ui);
  assert_eq!(values.lock().unwrap().last().copied(), Some(100.0));
}

#[test]
fn tabs_click_selects_index() {
  let mut ui = Ui::new();
  ui.set_viewport(500, 300, 1.0);
  let selected = Arc::new(Mutex::new(usize::MAX));
  let s = selected.clone();
  ui.apply(|ui| {
    ui.tabs("tabs", &["One", "Two", "Three"], 0, move |index| {
      *s.lock().unwrap() = index;
    });
  });
  ui.prepare(Instant::now());
  let rects = ui.tab_rects("tabs");
  assert_eq!(rects.len(), 3);
  let (x, y) = rects[1].center();
  left_click(&mut ui, x, y, Instant::now());
  run_actions(&mut ui);
  assert_eq!(*selected.lock().unwrap(), 1);
}

#[test]
fn collapsible_toggles_content_layout() {
  let mut ui = Ui::new();
  ui.set_viewport(500, 400, 1.0);
  let states = Arc::new(Mutex::new(Vec::new()));
  let s = states.clone();
  ui.apply(|ui| {
    ui.collapsible(
      "section",
      "Advanced",
      false,
      move |open| s.lock().unwrap().push(open),
      |ui| {
        ui.text_input("inner", "", "Inner", |_| {});
      },
    );
  });
  ui.prepare(Instant::now());
  let closed_inner = ui.widget_rect("inner").unwrap();
  assert_eq!(closed_inner.height, 0.0);

  let header = ui.widget_rect("section").unwrap();
  let now = Instant::now();
  left_click(&mut ui, header.x + 20.0, header.y + 18.0, now);
  run_actions(&mut ui);
  assert_eq!(*states.lock().unwrap(), vec![true]);
  ui.prepare(now + Duration::from_millis(16));
  let open_inner = ui.widget_rect("inner").unwrap();
  assert!(open_inner.height > 0.0);
  assert!(open_inner.y >= header.y + 36.0);

  let header = ui.widget_rect("section").unwrap();
  left_click(
    &mut ui,
    header.x + 20.0,
    header.y + 18.0,
    now + Duration::from_millis(32),
  );
  run_actions(&mut ui);
  assert_eq!(*states.lock().unwrap(), vec![true, false]);
  ui.prepare(now + Duration::from_millis(48));
  assert_eq!(ui.widget_rect("inner").unwrap().height, 0.0);
}

#[test]
fn modal_blocks_background_and_calls_on_close() {
  let mut ui = Ui::new();
  ui.set_viewport(600, 400, 1.0);
  let bg_count = Arc::new(AtomicUsize::new(0));
  let close_count = Arc::new(AtomicUsize::new(0));
  let bg = bg_count.clone();
  let close = close_count.clone();
  ui.apply(|ui| {
    ui.button("Background", move || {
      bg.fetch_add(1, Ordering::SeqCst);
    });
    ui.modal(
      "dialog",
      "Confirm",
      true,
      move || {
        close.fetch_add(1, Ordering::SeqCst);
      },
      |ui| {
        ui.text("Modal body");
        ui.button("Ok", || {});
      },
    );
  });
  ui.prepare(Instant::now());
  let (bx, by) = ui.rect_of_label("Background").unwrap().center();
  left_click(&mut ui, bx, by, Instant::now());
  run_actions(&mut ui);
  assert_eq!(bg_count.load(Ordering::SeqCst), 0);
  assert_eq!(close_count.load(Ordering::SeqCst), 1);

  // Once the modal is closed by the caller the background is interactive again.
  let bg = bg_count.clone();
  ui.apply(|ui| {
    ui.button("Background", move || {
      bg.fetch_add(1, Ordering::SeqCst);
    });
  });
  ui.prepare(Instant::now());
  let (bx, by) = ui.rect_of_label("Background").unwrap().center();
  left_click(&mut ui, bx, by, Instant::now());
  run_actions(&mut ui);
  assert_eq!(bg_count.load(Ordering::SeqCst), 1);
}

#[test]
fn spinner_requests_continuous_frames() {
  let mut ui = Ui::new();
  ui.set_viewport(300, 200, 1.0);
  ui.apply(|ui| {
    ui.spinner(24.0);
  });
  let result = ui.prepare(Instant::now());
  assert!(result.animating);
  assert!(result.next_deadline.is_some());
}

#[test]
fn layout_percent_min_max_and_absolute() {
  let mut ui = Ui::new();
  ui.set_viewport(400, 300, 1.0);
  ui.apply(|ui| {
    ui.column_with(ContainerStyle::new().padding(0.0).gap(0.0), |ui| {
      ui.button("Half", || {}).width_percent(50.0);
      ui.button("Capped", || {}).width(300.0).max_width(120.0);
      ui.button("Abs", || {}).absolute(30.0, 40.0);
      ui.button("Flow", || {});
    });
  });
  ui.prepare(Instant::now());
  let half = ui.rect_of_label("Half").unwrap();
  assert_eq!(half.width, 200.0);
  let capped = ui.rect_of_label("Capped").unwrap();
  assert_eq!(capped.width, 120.0);
  let abs = ui.rect_of_label("Abs").unwrap();
  assert_eq!((abs.x, abs.y), (30.0, 40.0));
  let flow = ui.rect_of_label("Flow").unwrap();
  assert_eq!(flow.y, capped.y + capped.height);
  assert_eq!(flow.x, 0.0);
}

#[test]
fn image_fit_option_is_configurable() {
  let mut ui = Ui::new();
  ui.set_viewport(400, 300, 1.0);
  ui.apply(|ui| {
    ui.image(
      "pic",
      ImageSource::from_rgba(2, 2, vec![255; 16]),
      80.0,
      40.0,
    )
    .image_fit(ImageFit::Contain);
  });
  ui.prepare(Instant::now());
  let rect = ui.widget_rect("pic").unwrap();
  assert_eq!((rect.width, rect.height), (80.0, 40.0));
}

#[test]
fn custom_font_can_be_used_via_with_font() {
  let candidates = [
    "C:/Windows/Fonts/segoeui.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/System/Library/Fonts/Supplemental/Arial.ttf",
  ];
  let Some(bytes) = candidates.iter().find_map(|p| std::fs::read(p).ok()) else {
    return;
  };
  let mut ui = Ui::new();
  if !ui.load_font("custom", bytes) {
    return;
  }
  ui.set_viewport(400, 300, 1.0);
  ui.apply(|ui| {
    ui.with_font("custom", |ui| {
      ui.text("Custom font label");
      ui.button("Custom button", || {});
    });
  });
  ui.prepare(Instant::now());
  let rect = ui.rect_of_label("Custom font label").unwrap();
  assert!(rect.width > 0.0 && rect.height > 0.0);
  assert!(ui.font_names().iter().any(|n| n == "custom"));
}

#[test]
fn ime_preedit_then_commit_inserts_text() {
  let mut ui = Ui::new();
  ui.set_viewport(500, 300, 1.0);
  let latest = Arc::new(Mutex::new(String::new()));
  let l = latest.clone();
  ui.apply(|ui| {
    ui.text_input("ime", "", "IME", move |value| {
      *l.lock().unwrap() = value;
    });
  });
  ui.prepare(Instant::now());
  let rect = ui.widget_rect("ime").unwrap();
  let (cx, cy) = rect.center();
  let now = Instant::now();
  left_click(&mut ui, cx, cy, now);
  ui.handle_input(
    UiInput::Preedit {
      text: "にほ".into(),
    },
    now,
  );
  ui.handle_input(
    UiInput::Text {
      text: "日本".into(),
    },
    now,
  );
  run_actions(&mut ui);
  assert_eq!(*latest.lock().unwrap(), "日本");
}

#[test]
fn context_menu_supports_separator_and_checked_items() {
  let mut ui = Ui::new();
  ui.set_viewport(500, 300, 1.0);
  let checked_hits = Arc::new(AtomicUsize::new(0));
  let normal_hits = Arc::new(AtomicUsize::new(0));
  let c1 = checked_hits.clone();
  let c2 = normal_hits.clone();
  ui.apply(|ui| {
    ui.button("Menu", || {}).context_menu(vec![
      ContextMenuItem::new("Checked item", move || {
        c1.fetch_add(1, Ordering::SeqCst);
      })
      .checked(true),
      ContextMenuItem::separator(),
      ContextMenuItem::new("Normal item", move || {
        c2.fetch_add(1, Ordering::SeqCst);
      }),
    ]);
  });
  ui.prepare(Instant::now());
  let (cx, cy) = ui.rect_of_label("Menu").unwrap().center();
  let now = Instant::now();
  ui.handle_input(UiInput::PointerMoved { x: cx, y: cy }, now);
  ui.handle_input(
    UiInput::PointerButton {
      x: cx,
      y: cy,
      button: PointerButton::Right,
      pressed: true,
      modifiers: Modifiers::default(),
    },
    now,
  );
  ui.prepare(now);
  let rects = ui.context_menu_item_rects();
  assert_eq!(rects.len(), 3);
  assert!(rects[1].height < rects[0].height);

  // Clicking the separator closes the menu without invoking anything.
  let (sx, sy) = rects[1].center();
  left_click(&mut ui, sx, sy, now + Duration::from_millis(16));
  run_actions(&mut ui);
  assert_eq!(checked_hits.load(Ordering::SeqCst), 0);
  assert_eq!(normal_hits.load(Ordering::SeqCst), 0);
  assert!(ui.context_menu_item_rects().is_empty());

  // Reopen and click the checked item.
  let now2 = now + Duration::from_millis(600);
  ui.handle_input(UiInput::PointerMoved { x: cx, y: cy }, now2);
  ui.handle_input(
    UiInput::PointerButton {
      x: cx,
      y: cy,
      button: PointerButton::Right,
      pressed: true,
      modifiers: Modifiers::default(),
    },
    now2,
  );
  ui.prepare(now2);
  let rects = ui.context_menu_item_rects();
  let (ix, iy) = rects[0].center();
  left_click(&mut ui, ix, iy, now2 + Duration::from_millis(16));
  run_actions(&mut ui);
  assert_eq!(checked_hits.load(Ordering::SeqCst), 1);
  assert_eq!(normal_hits.load(Ordering::SeqCst), 0);
}

#[test]
fn grid_template_height_percent_and_z_index() {
  let mut ui = Ui::new();
  ui.set_viewport(400, 400, 1.0);
  let low = Arc::new(AtomicUsize::new(0));
  let high = Arc::new(AtomicUsize::new(0));
  let l = low.clone();
  let h = high.clone();
  ui.apply(|ui| {
    ui.column_with(ContainerStyle::new().padding(0.0).gap(10.0), |ui| {
      ui.grid_template(&[1.0, 3.0], ContainerStyle::new().gap(0.0), |ui| {
        ui.text_input("g1", "", "", |_| {});
        ui.text_input("g2", "", "", |_| {});
      });
      ui.row_with(ContainerStyle::new().height(200.0).gap(0.0), |ui| {
        ui.button("Tall", || {}).height_percent(50.0);
      });
      ui.button("Low", move || {
        l.fetch_add(1, Ordering::SeqCst);
      })
      .absolute(10.0, 20.0)
      .z_index(0);
      ui.button("High", move || {
        h.fetch_add(1, Ordering::SeqCst);
      })
      .absolute(10.0, 20.0)
      .z_index(5);
    });
  });
  ui.prepare(Instant::now());
  let g1 = ui.widget_rect("g1").unwrap();
  let g2 = ui.widget_rect("g2").unwrap();
  assert_eq!(g1.width, 100.0);
  assert_eq!(g2.width, 300.0);
  assert_eq!(g2.x, 100.0);

  let tall = ui.rect_of_label("Tall").unwrap();
  assert_eq!(tall.height, 100.0);

  // The higher z-index widget wins hit-testing where they overlap.
  left_click(&mut ui, 30.0, 30.0, Instant::now());
  run_actions(&mut ui);
  assert_eq!(high.load(Ordering::SeqCst), 1);
  assert_eq!(low.load(Ordering::SeqCst), 0);

  // Gradients are accepted on containers.
  let mut ui2 = Ui::new();
  ui2.set_viewport(200, 100, 1.0);
  ui2.apply(|ui| {
    ui.panel_with(
      ContainerStyle::new().width(100.0).height(40.0).gradient(
        tauri_ui::Color::from_hex(0x112233),
        tauri_ui::Color::from_hex(0xaabbcc),
        true,
      ),
      |ui| {
        ui.text("Gradient");
      },
    );
  });
  ui2.prepare(Instant::now());
}

#[test]
fn grid_tracks_support_px_fr_and_percent() {
  let mut ui = Ui::new();
  ui.set_viewport(400, 300, 1.0);
  ui.apply(|ui| {
    ui.column_with(ContainerStyle::new().padding(0.0).gap(0.0), |ui| {
      ui.grid_tracks(
        &[px(100.0), fr(1.0), percent(25.0)],
        ContainerStyle::new().gap(0.0),
        |ui| {
          ui.checkbox("t1", "One", false, |_| {});
          ui.checkbox("t2", "Two", false, |_| {});
          ui.checkbox("t3", "Three", false, |_| {});
        },
      );
    });
  });
  ui.prepare(Instant::now());
  let t1 = ui.widget_rect("t1").unwrap();
  let t2 = ui.widget_rect("t2").unwrap();
  let t3 = ui.widget_rect("t3").unwrap();
  assert!((t1.width - 100.0).abs() < 0.01);
  assert!((t3.width - 100.0).abs() < 0.01);
  assert!((t2.width - 200.0).abs() < 0.01);
  assert!((t2.x - 100.0).abs() < 0.01);
  assert!((t3.x - 300.0).abs() < 0.01);
}

#[test]
fn height_percent_resolves_in_auto_height_parent() {
  let mut ui = Ui::new();
  ui.set_viewport(400, 300, 1.0);
  ui.apply(|ui| {
    ui.column_with(ContainerStyle::new().padding(0.0).gap(0.0), |ui| {
      ui.checkbox("base", "Base", false, |_| {}).height(100.0);
      ui.checkbox("half", "Half", false, |_| {})
        .height_percent(30.0);
    });
  });
  ui.prepare(Instant::now());
  let base = ui.widget_rect("base").unwrap();
  let half = ui.widget_rect("half").unwrap();
  assert_eq!(base.height, 100.0);
  // Natural content height of first pass is 100 + 24 = 124; 30% resolves to 37.2.
  assert!(
    (half.height - 37.2).abs() < 0.1,
    "half height {}",
    half.height
  );
}

#[test]
fn context_submenu_opens_and_runs_nested_action() {
  let mut ui = Ui::new();
  ui.set_viewport(500, 320, 1.0);
  let hits = Arc::new(AtomicUsize::new(0));
  let h = hits.clone();
  ui.apply(|ui| {
    ui.button("Menu", || {})
      .context_menu(vec![ContextMenuItem::submenu(
        "More",
        vec![ContextMenuItem::new("Nested", move || {
          h.fetch_add(1, Ordering::SeqCst);
        })],
      )]);
  });
  ui.prepare(Instant::now());
  let (mx, my) = ui.rect_of_label("Menu").unwrap().center();
  let now = Instant::now();
  ui.handle_input(UiInput::PointerMoved { x: mx, y: my }, now);
  ui.handle_input(
    UiInput::PointerButton {
      x: mx,
      y: my,
      button: PointerButton::Right,
      pressed: true,
      modifiers: Modifiers::default(),
    },
    now,
  );
  ui.prepare(now);
  let items = ui.context_menu_item_rects();
  assert_eq!(items.len(), 1);
  let (ix, iy) = items[0].center();
  ui.handle_input(UiInput::PointerMoved { x: ix, y: iy }, now);
  ui.prepare(now);
  let sub = ui.context_submenu_item_rects();
  assert_eq!(sub.len(), 1);
  let (sx, sy) = sub[0].center();
  left_click(&mut ui, sx, sy, now + Duration::from_millis(16));
  run_actions(&mut ui);
  assert_eq!(hits.load(Ordering::SeqCst), 1);
  assert!(ui.context_menu_item_rects().is_empty());
}

#[test]
fn menu_bar_table_tree_virtual_list_and_toast() {
  let mut ui = Ui::new();
  ui.set_viewport(600, 420, 1.0);
  let menu_hits = Arc::new(AtomicUsize::new(0));
  let table_rows = Arc::new(Mutex::new(Vec::new()));
  let tree_sel = Arc::new(Mutex::new(String::new()));
  let vlist = Arc::new(Mutex::new(Vec::new()));
  let mh = menu_hits.clone();
  let tr = table_rows.clone();
  let ts = tree_sel.clone();
  let vl = vlist.clone();
  ui.apply(|ui| {
    ui.column_with(ContainerStyle::new().padding(8.0).gap(6.0), |ui| {
      ui.menu_bar(
        "bar",
        vec![MenuBarMenu::new(
          "File",
          vec![ContextMenuItem::new("Open", move || {
            mh.fetch_add(1, Ordering::SeqCst);
          })],
        )],
      );
      ui.table(
        "tbl",
        &[
          TableColumn::new("Name").weight(2.0),
          TableColumn::new("Size").width(80.0),
        ],
        vec![
          vec!["a.txt".into(), "1 KB".into()],
          vec!["b.txt".into(), "2 KB".into()],
        ],
        None,
        move |row| tr.lock().unwrap().push(row),
      );
      ui.tree_view(
        "tree",
        vec![
          TreeNode::new("root", "Root")
            .expanded(true)
            .child(TreeNode::new("child", "Child")),
        ],
        None,
        move |id| *ts.lock().unwrap() = id,
      );
      ui.virtual_list(
        "vlist",
        100,
        24.0,
        96.0,
        move |idx| vl.lock().unwrap().push(idx),
        |idx| format!("Row {idx}"),
      );
    });
  });
  ui.prepare(Instant::now());

  // Menu bar: click title, then click item.
  let titles = ui.menu_bar_title_rects("bar");
  assert_eq!(titles.len(), 1);
  let (tx, ty) = titles[0].center();
  let now = Instant::now();
  left_click(&mut ui, tx, ty, now);
  ui.prepare(now);
  let items = ui.context_menu_item_rects();
  assert_eq!(items.len(), 1);
  let (ix, iy) = items[0].center();
  left_click(&mut ui, ix, iy, now + Duration::from_millis(20));
  run_actions(&mut ui);
  assert_eq!(menu_hits.load(Ordering::SeqCst), 1);

  // Table row click.
  let tbl = ui.widget_rect("tbl").unwrap();
  let row_y = tbl.y + tbl.height.min(32.0) + 32.0 + 30.0 + 15.0;
  let _ = row_y;
  let table_top = tbl.y + 32.0; // padding top default 0 on table
  left_click(
    &mut ui,
    tbl.x + 40.0,
    table_top + 30.0 * 1.0 + 15.0,
    now + Duration::from_millis(40),
  );
  run_actions(&mut ui);
  assert_eq!(*table_rows.lock().unwrap(), vec![1]);

  // Tree: collapse root via arrow, then expand again.
  let tree = ui.widget_rect("tree").unwrap();
  let h0 = tree.height;
  left_click(
    &mut ui,
    tree.x + 10.0,
    tree.y + 4.0 + 13.0,
    now + Duration::from_millis(60),
  );
  ui.prepare(now + Duration::from_millis(70));
  let tree_collapsed = ui.widget_rect("tree").unwrap();
  assert!(
    tree_collapsed.height < h0,
    "{} !< {}",
    tree_collapsed.height,
    h0
  );
  left_click(
    &mut ui,
    tree.x + 10.0,
    tree.y + 4.0 + 13.0,
    now + Duration::from_millis(80),
  );
  ui.prepare(now + Duration::from_millis(90));
  let tree2 = ui.widget_rect("tree").unwrap();
  assert!((tree2.height - h0).abs() < 0.01);
  // Click the child row label.
  left_click(
    &mut ui,
    tree2.x + 60.0,
    tree2.y + 4.0 + 26.0 + 13.0,
    now + Duration::from_millis(100),
  );
  run_actions(&mut ui);
  assert_eq!(*tree_sel.lock().unwrap(), "child");

  // Virtual list: scroll and click.
  let vl_rect = ui.widget_rect("vlist").unwrap();
  ui.handle_input(
    UiInput::PointerMoved {
      x: vl_rect.x + 20.0,
      y: vl_rect.y + 20.0,
    },
    now + Duration::from_millis(120),
  );
  ui.handle_input(
    UiInput::MouseWheel { y: -72.0 },
    now + Duration::from_millis(121),
  );
  for step in 0..60 {
    ui.prepare(now + Duration::from_millis(130 + step * 16));
  }
  let vl_rect = ui.widget_rect("vlist").unwrap();
  left_click(
    &mut ui,
    vl_rect.x + 30.0,
    vl_rect.y + 5.0,
    now + Duration::from_millis(1300),
  );
  run_actions(&mut ui);
  let picked = vlist.lock().unwrap().clone();
  assert_eq!(picked.len(), 1);
  assert!(
    picked[0] >= 2,
    "expected scrolled selection, got {picked:?}"
  );

  // Toast lifecycle.
  let t0 = Instant::now();
  ui.toast("Saved", 500);
  ui.prepare(t0);
  assert_eq!(ui.toast_rects().len(), 1);
  ui.prepare(t0 + Duration::from_millis(600));
  assert!(ui.toast_rects().is_empty());
}

#[test]
fn rich_text_and_custom_widget_layout() {
  let mut ui = Ui::new();
  ui.set_viewport(300, 200, 1.0);
  ui.apply(|ui| {
    ui.column_with(ContainerStyle::new().padding(0.0).gap(4.0), |ui| {
      ui.rich_text_with(
        vec![
          TextSpan::new("Hello ").color(tauri_ui::Color::from_hex(0xff0000)),
          TextSpan::new("world").weight(tauri_ui::FontWeight::Bold),
        ],
        false,
      );
      ui.custom("custom", 80.0, 40.0, |_| {});
    });
  });
  ui.prepare(Instant::now());
  let custom = ui.widget_rect("custom").unwrap();
  assert_eq!((custom.width, custom.height), (80.0, 40.0));
}

#[test]
fn accessibility_tree_and_accesskit_update() {
  let mut ui = Ui::new();
  ui.set_viewport(400, 300, 1.0);
  let toggled = Arc::new(AtomicUsize::new(0));
  let t = toggled.clone();
  ui.apply(|ui| {
    ui.column(|ui| {
      ui.heading("Settings");
      ui.button("Save", || {});
      ui.checkbox("opt", "Enable option", true, move |_| {
        t.fetch_add(1, Ordering::SeqCst);
      });
      ui.text_input("name", "Ada", "Name", |_| {});
    });
  });
  ui.prepare(Instant::now());
  let tree = ui.accessibility_tree();
  let root = &tree[0];
  assert_eq!(root.role, AccessibilityRole::Generic);
  let flat = root.flatten();
  let roles: Vec<AccessibilityRole> = flat.iter().map(|n| n.role).collect();
  assert!(roles.contains(&AccessibilityRole::Heading));
  assert!(roles.contains(&AccessibilityRole::Button));
  assert!(roles.contains(&AccessibilityRole::Checkbox));
  assert!(roles.contains(&AccessibilityRole::TextInput));
  let checkbox = flat
    .iter()
    .find(|n| n.role == AccessibilityRole::Checkbox)
    .unwrap();
  assert_eq!(checkbox.label, "Enable option");
  assert_eq!(checkbox.checked, Some(true));
  let input = flat
    .iter()
    .find(|n| n.role == AccessibilityRole::TextInput)
    .unwrap();
  assert_eq!(input.value.as_deref(), Some("Ada"));

  #[cfg(feature = "accesskit")]
  {
    let update = ui.accesskit_tree_update();
    assert!(update.tree.is_some());
    assert!(update.nodes.len() >= 5);
  }
}

#[test]
fn dirty_region_tracking() {
  let mut ui = Ui::new();
  ui.set_viewport(200, 200, 1.0);
  ui.apply(|ui| {
    ui.button("B", || {});
  });
  // Initial state requires a full redraw.
  assert!(ui.take_dirty_state().is_none());
  ui.invalidate_rect(tauri_ui::Rect::new(5.0, 6.0, 20.0, 10.0));
  ui.invalidate_rect(tauri_ui::Rect::new(30.0, 0.0, 5.0, 5.0));
  assert!(ui.has_dirty_regions());
  let regions = ui.take_dirty_state().expect("partial dirty regions");
  assert_eq!(regions.len(), 2);
  assert!(!ui.has_dirty_regions());
  ui.invalidate_all();
  assert!(ui.take_dirty_state().is_none());
}
