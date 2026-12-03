//! UI tests for colour management: View ▸ Soft Proof turns the canvas conversion on and off,
//! and the Colour Management window (Scene menu) converts the working space and sets the proof
//! setup, each from its labelled controls. The accessibility check is on.

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{By, Queryable};
use tooncraft_doc::colour::Builtin;

use crate::app::ToonApp;
use crate::args::Cli;

fn harness() -> Harness<'static, ToonApp> {
    let ctx = egui::Context::default();
    let app = ToonApp::with_context(&ctx, Cli::default()).without_autosave();
    let mut h = crate::framework::kittest().with_size(vec2(1700.0, 940.0)).with_accessibility_check(true).build_ui_state(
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

#[test]
fn soft_proof_from_the_view_menu_shows_the_canvas_through_the_proof() {
    let mut h = harness();
    assert!(h.state().colour_view.look.is_none(), "an sRGB shot on an sRGB display is shown as it is");
    h.get_by_label("View").click();
    h.run();
    h.get(By::new().label("Soft Proof")).click();
    h.run();
    h.run();
    assert!(h.state().colour_view.soft_proof);
    assert!(h.state().colour_view.look.is_some(), "the canvas goes through the proof");
    assert!(h.state().status.contains("Soft proof on"), "{}", h.state().status);
    h.get_by_label("View").click();
    h.run();
    h.get(By::new().label("Soft Proof")).click();
    h.run();
    h.run();
    assert!(!h.state().colour_view.soft_proof && h.state().colour_view.look.is_none());
}

#[test]
fn the_colour_management_window_converts_the_working_space_and_sets_the_proof() {
    let mut h = harness();
    h.get_by_label("Scene").click();
    h.run();
    h.get(By::new().label("Colour Management…")).click();
    h.run();
    assert!(h.state().colour_view.open);
    h.get(By::new().label("Convert to")).click();
    h.run();
    h.get(By::new().label("Display P3")).click();
    h.run();
    h.run();
    let app = h.state();
    assert_eq!(app.engine.project.colour.working.as_builtin(), Some(Builtin::DisplayP3));
    assert_eq!(app.engine.undo_label(), Some("Convert to profile"));
    assert!(app.colour_view.look.is_some(), "a P3 shot is converted for the sRGB display");

    h.get(By::new().label("Gamut warning (grey where the proof cannot reach)")).click();
    h.run();
    assert!(h.state().engine.project.colour.gamut_warning);
    h.get(By::new().label("Soft proof on the canvas")).click();
    h.run();
    h.run();
    assert!(h.state().colour_view.soft_proof && h.state().colour_view.look.is_some());
    assert!(h.state().colour_view.error.is_none());
}

#[test]
fn the_colour_management_window_switches_the_drawings_to_16_bits_and_back() {
    let mut h = harness();
    h.state_mut().colour_view.open = true;
    h.run();
    assert!(!h.state().engine.project.is_deep());
    h.get(By::new().label("16 bits per channel")).click();
    h.run();
    assert!(h.state().engine.project.is_deep());
    assert_eq!(h.state().engine.undo_label(), Some("16-bit drawings"));
    h.get(By::new().label("8 bits per channel")).click();
    h.run();
    assert!(!h.state().engine.project.is_deep());
}
