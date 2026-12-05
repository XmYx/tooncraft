//! UI tests of the quality-of-life pass's camera slice: the Camera panel's sections, its output
//! summary with the way to Scene Settings, the steps between camera keys and the list of every
//! key, and the top bar's Save and Export buttons. Keyboard tests move the focus and press keys.

use egui::{Key, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{By, NodeT, Queryable};
use tooncraft_engine::Command;

use crate::app::ToonApp;
use crate::args::Cli;
use crate::dock::Pane;

/// A tall window with the Camera panel in front, so the whole panel shows.
fn harness() -> Harness<'static, ToonApp> {
    let ctx = egui::Context::default();
    let app = ToonApp::with_context(&ctx, Cli { demo: true, ..Default::default() }).without_autosave();
    let mut h = crate::framework::kittest().with_size(vec2(1600.0, 2400.0)).with_accessibility_check(true).build_ui_state(
        |ui, app: &mut ToonApp| {
            let ctx = ui.ctx().clone();
            app.tick(&ctx);
            app.draw(ui);
        },
        app,
    );
    h.state_mut().workspace.raise(Pane::Camera);
    h.run();
    h.run();
    h
}

/// Bring the button named `name` into view, focus it and press Space on it.
fn press(h: &mut Harness<'static, ToonApp>, name: &str) {
    h.get(By::new().role(egui::Role::Button).label(name)).scroll_to_me();
    h.run();
    h.get(By::new().role(egui::Role::Button).label(name)).focus();
    h.run();
    h.key_press(Key::Space);
    h.run();
}

fn disabled(h: &Harness<'static, ToonApp>, name: &str) -> bool {
    h.get(By::new().role(egui::Role::Button).label(name)).accesskit_node().is_disabled()
}

#[test]
fn the_camera_panel_is_in_sections_that_fold_from_the_keyboard() {
    let mut h = harness();
    for name in ["Output", "Cameras and cuts", "Position and zoom", "Shake", "3D turn", "Depth of field", "Keys"] {
        assert_eq!(h.query_all(By::new().label(name)).count(), 1, "one section named {name}");
    }
    // the controls the sections hold are all there at first
    for name in ["Add Camera", "Set Key", "Add Shake Here", "Set Turn Key", "Focus on Current Layer"] {
        h.get(By::new().role(egui::Role::Button).label(name));
    }
    // folding Shake hides its button and nothing else
    h.get_by_label("Shake").focus();
    h.run();
    h.key_press(Key::Space);
    h.run();
    h.run();
    assert!(h.query(By::new().role(egui::Role::Button).label("Add Shake Here")).is_none(), "Shake is folded");
    h.get(By::new().role(egui::Role::Button).label("Set Turn Key"));
}

#[test]
fn the_output_section_states_the_shot_and_opens_scene_settings() {
    let mut h = harness();
    let p = &h.state().engine.project;
    let (w, hgt, fps, frames) = (p.width(), p.height(), p.fps(), p.length());
    let line = format!("{w} × {hgt} pixels, {fps} frames a second, {frames} frames");
    assert!(h.query_by_label(&line).is_some(), "the panel says: {line}");
    assert!(h.query_by_label("Exports are filmed through the camera").is_some());
    h.state_mut().run(Command::SetCamera { enabled: false, camera: 0 });
    h.run();
    assert!(h.query_by_label("Exports show the whole canvas: the camera is off").is_some());
    assert!(h.state().scene_form.is_none());
    press(&mut h, "Change in Scene Settings…");
    assert!(h.state().scene_form.is_some(), "Scene Settings is open");
}

#[test]
fn camera_keys_are_listed_by_kind_and_stepped_through_from_the_keyboard() {
    let mut h = harness();
    let last = h.state().engine.project.length() - 1;
    // the demo camera has a key on the first and the last frame; a turn key goes in between
    assert_eq!(crate::panels::camera_key_frames(h.state()), [(0, true, false, false), (last, true, false, false)]);
    assert!(h.state_mut().run(Command::SetCameraTurn { frame: 10, pan: 6.0, tilt: 0.0, fov: 53.1, camera: 0 }));
    h.state_mut().frame = 5;
    h.run();
    assert_eq!(crate::panels::camera_key_frames(h.state()).iter().map(|k| k.0).collect::<Vec<_>>(), [0, 10, last]);
    h.get_by_label("Frame 1: position");
    h.get_by_label("Frame 11: turn");
    press(&mut h, "Next Camera Key");
    assert_eq!(h.state().frame, 10);
    press(&mut h, "Next Camera Key");
    assert_eq!(h.state().frame, last);
    assert!(disabled(&h, "Next Camera Key"), "no key after the last");
    press(&mut h, "Previous Camera Key");
    press(&mut h, "Previous Camera Key");
    assert_eq!(h.state().frame, 0);
    assert!(disabled(&h, "Previous Camera Key"), "no key before the first");
    // a key list row goes to its frame
    h.get_by_label("Frame 11: turn").scroll_to_me();
    h.run();
    h.get_by_label("Frame 11: turn").click();
    h.run();
    assert_eq!(h.state().frame, 10);
    // a position key on the turn's frame is listed with it
    press(&mut h, "Set Key");
    h.get_by_label("Frame 11: position, turn");
}

#[test]
fn the_top_bar_has_save_and_export_buttons() {
    let mut h = harness();
    // Save says its key; it is not pressed here (a new shot would ask where to save)
    h.get(By::new().role(egui::Role::Button).label("Save the Shot"));
    assert!(h.state().export_dialog.is_none());
    press(&mut h, "Export the Shot");
    assert!(h.state().export_dialog.is_some(), "the Export dialog is open");
    // both commands carry their glyph into the File menu and Find Command
    for id in ["file.save", "file.export"] {
        assert!(crate::commands::get(id).is_some_and(|c| c.icon.is_some()), "{id} has an icon");
    }
}
