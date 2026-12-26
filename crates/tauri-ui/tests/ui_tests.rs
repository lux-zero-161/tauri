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
  AnimationSpec, ContainerStyle, ContextMenuItem, Icon, ImageSource, Key, Modifiers, PointerButton,
  Ui, UiInput,
};

fn left_click(ui: &mut Ui, x: f32, y: f32, now: Instant) {
  ui.handle_input(UiInput::PointerMoved { x, y }, now);
  ui.handle_input(
    UiInput::PointerButton {
      x,
      y,
      button: PointerButton::Left,
      pressed: true,
    },
    now,
  );
  ui.handle_input(
    UiInput::PointerButton {
      x,
      y,
      button: PointerButton::Left,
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
      pressed: true,
    },
    now,
  );
  ui.handle_input(
    UiInput::PointerButton {
      x: 390.0,
      y: 290.0,
      button: PointerButton::Left,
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
