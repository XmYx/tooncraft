//! UI tests for 3D reference layers: Add Posable Figure from the Layer commands, the model on the
//! canvas, and the Layers panel's 3D Reference section (look, placement and a joint) from the
//! keyboard. The accessibility check is on.

use egui::{Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{By, Queryable};
use tooncraft_doc::model3d::{Joint, ModelLook};

use crate::app::ToonApp;
use crate::args::Cli;

fn harness() -> Harness<'static, ToonApp> {
    let ctx = egui::Context::default();
    let app = ToonApp::with_context(&ctx, Cli::default()).without_autosave();
    let mut h = crate::framework::kittest().with_size(vec2(1500.0, 1500.0)).with_accessibility_check(true).with_max_steps(8).build_ui_state(
        |ui, app: &mut ToonApp| {
            let ctx = ui.ctx().clone();
            app.tick(&ctx);
            app.draw(ui);
        },
        app,
    );
    h.run();
    h
}

fn press(h: &mut Harness<'static, ToonApp>, key: Key) {
    h.key_press_modifiers(Modifiers::NONE, key);
    h.run();
}

fn model(h: &Harness<'static, ToonApp>) -> tooncraft_doc::model3d::ModelLayer {
    let li = h.state().layer;
    h.state().engine.project.layers[li].model.clone().expect("the current layer holds a model")
}

#[test]
fn a_posable_figure_is_added_shown_placed_and_posed_from_the_panel() {
    let mut h = harness();
    let n = h.state().engine.project.layers.len();
    let ctx = h.ctx.clone();
    crate::commands::run(h.state_mut(), &ctx, "layer.add_figure");
    h.run();
    h.run();
    assert_eq!(h.state().engine.project.layers.len(), n + 1);
    assert_eq!(h.state().layer, n, "the new figure layer is the current one");
    // the canvas shows it: the composited frame has the figure's pixels
    let frame = tooncraft_doc::render_frame(&h.state().engine.project, 0, tooncraft_doc::RenderOptions { paper: false, ..Default::default() });
    assert!(frame.data.chunks(4).filter(|p| p[3] > 0).count() > 1000);
    // the 3D Reference section: size typed from the keyboard
    let size = model(&h).keys[0].size;
    h.get_by_label("Model size").focus();
    h.run();
    for _ in 0..10 {
        press(&mut h, Key::ArrowUp);
    }
    press(&mut h, Key::Enter);
    assert!(model(&h).keys[0].size > size, "the size went up");
    // a joint: the default pick is the right shoulder; swing it from the keyboard
    h.get_by_label("Swing").focus();
    h.run();
    for _ in 0..6 {
        press(&mut h, Key::ArrowDown);
    }
    press(&mut h, Key::Enter);
    let swing = model(&h).pose_at(0).get(&Joint::RightShoulder).copied().unwrap_or_default()[2];
    assert!(swing < 0.0, "the right shoulder swung: {swing}");
    h.get(By::new().role(egui::Role::Button).label("Remove Pose Key")).focus();
    h.run();
    press(&mut h, Key::Enter);
    assert!(model(&h).poses.is_empty());
}

#[test]
fn dragging_a_model_field_is_one_undo_step() {
    let mut h = harness();
    let ctx = h.ctx.clone();
    crate::commands::run(h.state_mut(), &ctx, "layer.add_figure");
    h.run();
    h.run();
    let undo = h.state().engine.undo_len();
    let at = h.get_by_label("Model pan").rect().center();
    h.drag_at(at);
    h.run();
    for i in 1..=8 {
        h.hover_at(at + vec2(6.0 * i as f32, 0.0));
        h.run();
    }
    assert_eq!(h.state().engine.undo_len(), undo, "nothing is committed while the drag goes on");
    h.drop_at(at + vec2(48.0, 0.0));
    h.run();
    h.run();
    assert_eq!(h.state().engine.undo_len(), undo + 1, "one step for the whole drag");
    assert!(model(&h).keys[0].pan > 1.0);
}

#[test]
fn the_look_is_picked_and_drawing_layers_have_no_3d_section() {
    let mut h = harness();
    // a drawing layer shows no 3D section
    assert!(h.query_by_label("Model size").is_none());
    crate::model_ui::demo(h.state_mut());
    h.run();
    h.run();
    assert!(!model(&h).poses.is_empty(), "the launch figure is posed");
    let li = h.state().layer;
    h.state_mut().run(tooncraft_engine::Command::SetModelLook { layer: li, look: Some(ModelLook::Lines), tint: None });
    h.run();
    assert_eq!(model(&h).look, ModelLook::Lines);
    h.get_by_label("Look");
    // the joint list is there for a figure
    h.get(By::new().role(egui::Role::ComboBox).label("Joint"));
}
