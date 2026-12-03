//! UI tests for cut-out puppets in the Pegs panel: a part's drawing swaps key a drawing from the
//! current frame on, and the rig library saves the selected peg's rig to its folder and puts it
//! back into the shot, all from the keyboard. The accessibility check is on.

use egui::Key;
use egui_kittest::Harness;
use egui_kittest::kittest::{By, Queryable};
use tooncraft_doc::{Cell, PegId};
use tooncraft_engine::Command;

use crate::app::ToonApp;
use crate::args::Cli;

/// Removes a test's folder when the test ends, also when it fails.
struct Gone(std::path::PathBuf);
impl Drop for Gone {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A Body peg with the layer hanging from it, two drawings on frames 1 and 5 held between.
fn harness(dir: &std::path::Path) -> Harness<'static, ToonApp> {
    let ctx = egui::Context::default();
    let mut app = ToonApp::with_context(&ctx, Cli::default()).without_autosave();
    app.rigs.dir = Some(dir.to_path_buf());
    app.thumbnails = false;
    let mut h = crate::framework::kittest().with_size(egui::vec2(1500.0, 1400.0)).with_accessibility_check(true).build_ui_state(
        |ui, app: &mut ToonApp| {
            let ctx = ui.ctx().clone();
            app.tick(&ctx);
            app.draw(ui);
        },
        app,
    );
    let s = h.state_mut();
    let layer = s.layer;
    s.run(Command::AddPeg { name: "Body".into(), parent: None });
    s.run(Command::SetLayerPeg { layer, peg: Some(PegId(1)) });
    s.run(Command::NewDrawing { layer, frame: 0 });
    s.run(Command::NewDrawing { layer, frame: 4 });
    for f in [1, 2, 3, 5, 6] {
        s.engine.project.layers[layer].cells[f] = Cell::Hold;
    }
    s.peg_ui.selected = Some(PegId(1));
    s.workspace.raise(crate::dock::Pane::Pegs);
    h.run();
    h.run();
    h
}

fn press(h: &mut Harness<'static, ToonApp>, by: By<'_>) {
    h.get(by.clone()).scroll_to_me();
    h.run();
    h.get(by).focus();
    h.run();
    h.key_press(Key::Enter);
    h.run();
}

#[test]
fn a_part_swaps_its_drawing_from_this_frame_on() {
    let dir = std::env::temp_dir().join(format!("tooncraft-rigui-swap-{}", std::process::id()));
    let _gone = Gone(dir.clone());
    let mut h = harness(&dir);
    let layer = h.state().layer;
    let p = &h.state().engine.project;
    let (first, second) = (p.drawing_at(layer, 0).unwrap(), p.drawing_at(layer, 4).unwrap());
    h.state_mut().frame = 2;
    h.run();
    let name = h.state().engine.project.layers[layer].name.clone();
    let label = format!("{name}: {}", crate::context_menus::drawing_label(h.state(), second));
    let depth = h.state().engine.undo_len();
    press(&mut h, By::new().role(egui::Role::Button).label(&label));
    assert_eq!(h.state().engine.undo_len(), depth + 1);
    let shown: Vec<_> = (0..7).map(|f| h.state().engine.project.drawing_at(layer, f)).collect();
    assert_eq!(shown, vec![Some(first), Some(first), Some(second), Some(second), Some(second), Some(second), Some(second)]);
}

#[test]
fn a_rig_is_saved_to_the_library_and_inserted_again() {
    let dir = std::env::temp_dir().join(format!("tooncraft-rigui-lib-{}", std::process::id()));
    let _gone = Gone(dir.clone());
    let _ = std::fs::remove_dir_all(&dir);
    let mut h = harness(&dir);
    h.get_by_label_contains("No rig templates yet");
    press(&mut h, By::new().role(egui::Role::Button).label("Save Rig Template"));
    assert!(dir.join("Body.toonrig").is_file(), "saved into the rig folder");
    // the list shows it; pick it and insert
    h.get(By::new().label("Rig template Body")).click();
    h.run();
    let (pegs, layers) = (h.state().engine.project.pegs.len(), h.state().engine.project.layers.len());
    press(&mut h, By::new().role(egui::Role::Button).label("Insert Rig"));
    assert_eq!(h.state().engine.project.pegs.len(), pegs + 1);
    assert_eq!(h.state().engine.project.layers.len(), layers + 1);
    assert_eq!(h.state().engine.undo_label(), Some("Insert rig"));
    let new_peg = h.state().engine.project.pegs.last().map(|p| p.id);
    assert_eq!(h.state().peg_ui.selected, new_peg, "the new rig's top peg is selected");
}
