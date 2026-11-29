//! UI test for the morph tool: Shift+B picks it, its options name the two keys and how their
//! lines pair, and Generate Inbetweens, pressed from the keyboard, makes the inbetweens as one
//! undo step. The accessibility check is on.

use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{By, Queryable};
use tooncraft_engine::Command;
use tooncraft_vector::VPoint;

use crate::app::{Tool, ToonApp};
use crate::args::Cli;

#[test]
fn the_morph_tool_previews_and_generates_inbetweens_from_the_keyboard() {
    let ctx = egui::Context::default();
    let app = ToonApp::with_context(&ctx, Cli::default()).without_autosave();
    let mut h = Harness::builder().with_size(egui::vec2(1700.0, 940.0)).with_accessibility_check(true).build_ui_state(
        |ui, app: &mut ToonApp| {
            let ctx = ui.ctx().clone();
            app.tick(&ctx);
            app.draw(ui);
        },
        app,
    );
    {
        let s = h.state_mut();
        let layer = s.layer;
        assert!(s.run(Command::SetLayerVector { layer, vector: true }));
        for (frame, y) in [(0u32, 200.0f32), (8, 400.0)] {
            assert!(s.run(Command::NewDrawing { layer, frame }));
            let points = vec![VPoint::new(200.0, y, 6.0), VPoint::new(700.0, y, 6.0)];
            assert!(s.run(Command::VectorStroke { layer, frame, color: [0, 0, 0, 255], points, tolerance: 0.0, style: Default::default() }));
        }
        s.frame = 3;
    }
    h.run();
    h.key_press_modifiers(Modifiers::SHIFT, Key::B);
    h.run();
    assert_eq!(h.state().tool, Tool::Morph);
    h.get(By::new().label("Between frames 1 and 9"));
    h.get(By::new().label_contains("1 lines pair"));
    let depth = h.state().engine.undo_len();
    let b = By::new().role(egui::Role::Button).label("Generate Inbetweens");
    h.get(b.clone()).focus();
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().engine.undo_len(), depth + 1, "one undo step");
    let layer = h.state().layer;
    let p = &h.state().engine.project;
    let made = (1..8).filter_map(|f| p.drawing_at(layer, f)).filter(|d| p.vectors.get(d).is_some_and(|v| v.generated)).count();
    assert!(made > 0, "inbetweens were made");
}
