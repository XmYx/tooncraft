//! UI tests for master controllers in the Pegs panel, from the keyboard: add a controller, give it
//! two poses as stops, then move its slider with the arrow keys, which keys the blended pose on
//! the current frame as one undo step per change.

use egui::Key;
use egui_kittest::Harness;
use egui_kittest::kittest::{By, Queryable};
use tooncraft_doc::{Ease, PegId};
use tooncraft_engine::Command;

use crate::app::ToonApp;
use crate::args::Cli;

fn key(peg: u64, x: f32) -> Command {
    Command::SetPegKey { peg: PegId(peg), frame: 0, x, y: 0.0, angle: 0.0, scale_x: 1.0, scale_y: 1.0, skew: 0.0, ease: Ease::Linear }
}

/// A peg posed two ways and saved as "Low" (x 0) and "High" (x 100), the Pegs panel raised.
fn harness() -> Harness<'static, ToonApp> {
    let ctx = egui::Context::default();
    let app = ToonApp::with_context(&ctx, Cli::default()).without_autosave();
    let mut h = crate::framework::kittest().with_size(egui::vec2(1500.0, 1300.0)).with_accessibility_check(true).build_ui_state(
        |ui, app: &mut ToonApp| {
            let ctx = ui.ctx().clone();
            app.tick(&ctx);
            app.draw(ui);
        },
        app,
    );
    let s = h.state_mut();
    s.run(Command::AddPeg { name: "Head".into(), parent: None });
    s.run(key(1, 0.0));
    s.run(Command::SavePose { peg: PegId(1), frame: 0, name: "Low".into() });
    s.run(key(1, 100.0));
    s.run(Command::SavePose { peg: PegId(1), frame: 0, name: "High".into() });
    s.peg_ui.selected = Some(PegId(1));
    s.workspace.raise(crate::dock::Pane::Pegs);
    h.run();
    h.run();
    h
}

fn press(h: &mut Harness<'static, ToonApp>, label: &str) {
    h.get_by_label(label).focus();
    h.run();
    h.key_press(Key::Enter);
    h.run();
}

#[test]
fn a_controller_is_built_from_poses_and_its_slider_keys_the_blend() {
    let mut h = harness();
    h.get_by_label_contains("No controllers yet");
    press(&mut h, "Add Controller");
    assert_eq!(h.state().engine.project.controllers.len(), 1);
    assert_eq!(h.state().peg_ui.controller, Some(0));
    // Low at 0, High at 1: pick each pose, set where, Add Stop
    h.state_mut().peg_ui.pose = Some(0);
    h.state_mut().peg_ui.stop_at = 0.0;
    h.run();
    press(&mut h, "Add Stop");
    h.state_mut().peg_ui.pose = Some(1);
    h.state_mut().peg_ui.stop_at = 1.0;
    h.run();
    press(&mut h, "Add Stop");
    assert_eq!(h.state().engine.project.controllers[0].stops.len(), 2);
    h.get_by_label("Remove Stop 2");
    // frame 6: the slider, from the keyboard
    h.state_mut().frame = 6;
    h.run();
    let depth = h.state().engine.undo_len();
    h.get(By::new().role(egui::Role::Slider).label("Controller 1")).focus();
    h.run();
    for _ in 0..3 {
        h.key_press(Key::ArrowRight);
        h.run();
    }
    let v = h.state().engine.project.controllers[0].value_at(6);
    assert!(v > 0.0, "the arrows moved it: {v}");
    assert_eq!(h.state().engine.undo_len(), depth + 3, "one step per change");
    assert_eq!(h.state().engine.undo_label(), Some("Set controller"));
    let x = h.state().engine.project.peg(PegId(1)).map(|p| p.at(6).x).unwrap_or(f32::NAN);
    assert!((x - v * 100.0).abs() < 1e-2, "the peg follows the blend: x {x} for value {v}");
    press(&mut h, "Delete Controller");
    assert!(h.state().engine.project.controllers.is_empty());
}

#[test]
fn dragging_the_slider_keys_once_when_the_drag_ends() {
    let mut h = harness();
    {
        let s = h.state_mut();
        s.run(Command::AddController { name: "Controller 1".into() });
        s.run(Command::SetControllerStop { index: 0, at: 0.0, pose: 0 });
        s.run(Command::SetControllerStop { index: 0, at: 1.0, pose: 1 });
        s.frame = 3;
    }
    h.run();
    h.run();
    let slider = h.get(By::new().role(egui::Role::Slider).label("Controller 1")).rect();
    let depth = h.state().engine.undo_len();
    let (a, b) = (slider.left_center() + egui::vec2(4.0, 0.0), slider.center());
    h.hover_at(a);
    h.run();
    h.drag_at(a);
    h.run();
    for k in 1..=5 {
        h.hover_at(a + (b - a) * (k as f32 / 5.0));
        h.run();
        assert_eq!(h.state().engine.undo_len(), depth, "nothing is keyed while the drag goes on");
    }
    h.drop_at(b);
    h.run();
    assert_eq!(h.state().engine.undo_len(), depth + 1, "one key when the drag ends");
    let v = h.state().engine.project.controllers[0].value_at(3);
    assert!(v > 0.2 && v < 0.8, "about half way: {v}");
    let x = h.state().engine.project.peg(PegId(1)).map(|p| p.at(3).x).unwrap_or(f32::NAN);
    assert!((x - v * 100.0).abs() < 1e-2);
}
