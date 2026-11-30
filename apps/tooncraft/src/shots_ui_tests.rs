//! UI tests for the Shots panel: adding, switching, renaming, moving and removing shots.

use egui::Key;
use egui_kittest::Harness;
use egui_kittest::kittest::{By, Queryable};

use crate::app::ToonApp;
use crate::args::Cli;
use crate::dock::Pane;

fn harness() -> Harness<'static, ToonApp> {
    let ctx = egui::Context::default();
    let app = ToonApp::with_context(&ctx, Cli::default()).without_autosave();
    let mut h = Harness::builder().with_size(egui::vec2(1500.0, 1100.0)).with_accessibility_check(true).build_ui_state(
        |ui, app: &mut ToonApp| {
            let ctx = ui.ctx().clone();
            app.tick(&ctx);
            app.draw(ui);
        },
        app,
    );
    h.state_mut().workspace.raise(Pane::Shots);
    h.run();
    h.run();
    h
}

fn click(h: &mut Harness<'static, ToonApp>, label: &str) {
    h.get(By::new().role(egui::Role::Button).label(label)).click();
    h.run();
    h.run();
}

fn names(h: &Harness<'static, ToonApp>) -> Vec<(String, bool)> {
    h.state().engine.project.shot_list().into_iter().map(|s| (s.name, s.current)).collect()
}

#[test]
fn new_shots_are_edited_and_the_list_switches_between_them() {
    let mut h = harness();
    let first = h.state().engine.project.name.clone();
    h.get_by_label("One shot in this project");
    click(&mut h, "New Shot");
    assert_eq!(names(&h), [(first.clone(), false), ("Shot 2".to_owned(), true)], "the new shot is edited");
    assert_eq!(h.state().frame, 0);
    // drawing in shot 2 stays in shot 2
    h.state_mut().run(tooncraft_engine::Command::NewDrawing { layer: 0, frame: 0 });
    h.get(By::new().label_contains(&format!("1. {first}"))).click();
    h.run();
    h.run();
    assert!(names(&h)[0].1, "back on the first shot");
    assert_eq!(h.state().engine.project.drawing_count(), 0);
    // undo goes back to shot 2, with its drawing
    h.state_mut().engine.undo().unwrap();
    assert_eq!(h.state().engine.project.name, "Shot 2");
    assert_eq!(h.state().engine.project.drawing_count(), 1);
}

#[test]
fn the_edited_shot_is_renamed_moved_copied_and_removed() {
    let mut h = harness();
    click(&mut h, "New Shot");
    // rename shot 2 from the keyboard
    h.get(By::new().role(egui::Role::TextInput).label("Shot name")).click();
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.get(By::new().role(egui::Role::TextInput).label("Shot name")).type_text("Chase");
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert_eq!(h.state().engine.project.name, "Chase");
    click(&mut h, "Move Shot Up");
    assert_eq!(names(&h)[0], ("Chase".to_owned(), true));
    click(&mut h, "Duplicate Shot");
    assert_eq!(names(&h)[1].0, "Chase copy");
    let depth = h.state().engine.undo_len();
    click(&mut h, "Remove Shot");
    assert_eq!(names(&h).len(), 2);
    assert!(!names(&h).iter().any(|(n, _)| n == "Chase"));
    assert_eq!(names(&h)[0], ("Chase copy".to_owned(), true), "the next shot is edited");
    assert_eq!(h.state().engine.undo_len(), depth + 2, "a switch and a removal, each undoable");
}
