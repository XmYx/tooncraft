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
    let mut h = crate::framework::kittest().with_size(egui::vec2(1500.0, 1100.0)).with_accessibility_check(true).build_ui_state(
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

#[test]
fn a_shot_is_nested_here_and_its_start_and_loop_are_set() {
    let mut h = harness();
    let first = h.state().engine.project.name.clone();
    click(&mut h, "New Shot");
    // back to the first shot, then nest shot 2 in it at frame 3
    h.get(By::new().label_contains(&format!("1. {first}"))).click();
    h.run();
    h.run();
    h.state_mut().frame = 2;
    h.run();
    click(&mut h, "Nest Shot 2 Here");
    let p = &h.state().engine.project;
    let top = p.layers.last().unwrap();
    assert_eq!(top.name, "Shot 2");
    assert_eq!(top.sequence.map(|s| (s.start, s.looped)), Some((2, false)));
    assert_eq!(h.state().layer, p.layers.len() - 1, "the new layer is the current one");
    h.get_by_label("Shots nested in this shot");
    h.get(By::new().role(egui::Role::CheckBox).label("Loop Shot 2")).click();
    h.run();
    h.run();
    assert_eq!(h.state().engine.project.layers.last().and_then(|l| l.sequence).map(|s| s.looped), Some(true));
}

#[test]
fn nesting_and_its_loop_are_commands_too() {
    let mut h = harness();
    let ctx = h.ctx.clone();
    click(&mut h, "New Shot");
    let first = h.state().engine.project.shot_list()[0].id;
    crate::shots_panel::switch(h.state_mut(), first);
    h.state_mut().frame = 1;
    assert!(crate::commands::run(h.state_mut(), &ctx, "shot.nest_next"));
    let seq = |h: &Harness<'static, ToonApp>| h.state().engine.project.layers.last().and_then(|l| l.sequence);
    assert_eq!(seq(&h).map(|s| (s.start, s.looped)), Some((1, false)));
    assert!(crate::commands::run(h.state_mut(), &ctx, "shot.sequence_loop"));
    h.state_mut().frame = 3;
    assert!(crate::commands::run(h.state_mut(), &ctx, "shot.sequence_start_here"));
    assert_eq!(seq(&h).map(|s| (s.start, s.looped)), Some((3, true)));
}
