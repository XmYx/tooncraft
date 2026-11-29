//! UI tests for the Script panel and the Scripting workspace.

use egui::Key;
use egui_kittest::Harness;
use egui_kittest::kittest::{By, Queryable};

use crate::app::ToonApp;
use crate::args::Cli;
use crate::dock::Pane;
use crate::script_panel::Kind;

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
    h.state_mut().workspace.raise(Pane::Script);
    h.run();
    h.run();
    h
}

#[test]
fn run_applies_the_script_as_one_undo_step_and_logs_it() {
    let mut h = harness();
    let layers = h.state().engine.project.layers.len();
    h.state_mut().script.source = "let l = shot().add_layer(\"Scripted\"); l.opacity = 0.5; print(`added ${l.name}`); go_to(2);".into();
    h.state_mut().script.args = "unused=1".into();
    h.get_by_label("Run").click();
    h.run();
    let app = h.state();
    assert_eq!(app.engine.project.layers.len(), layers + 1);
    assert_eq!(app.engine.undo_label(), Some("Script"), "one step named after the script");
    assert_eq!(app.frame, 2, "the user follows the script");
    assert!(app.script.log.iter().any(|l| l.kind == Kind::Output && l.text == "added Scripted"), "{:?}", app.script.log);
    h.get_by_label("added Scripted");
}

#[test]
fn a_failing_script_changes_nothing_and_go_to_line_finds_the_error() {
    let mut h = harness();
    let before = h.state().engine.project.clone();
    h.state_mut().script.source = "shot().add_layer(\"A\");\nlet x = 1;\nshot().layer(99);".into();
    h.get_by_label("Run").click();
    h.run();
    assert_eq!(h.state().engine.project, before, "rolled back");
    let err = h.state().script.log.iter().find(|l| l.kind == Kind::Error).cloned();
    assert_eq!(err.and_then(|e| e.line), Some(3));
    h.get_by_label("Nothing was changed");
    h.get_by_label("Go to Line").click();
    h.run();
    h.run();
    // the cursor is at the start of line 3 and the editor has the keys: typing lands there
    h.event(egui::Event::Text("X".into()));
    h.run();
    assert!(h.state().script.source.contains("\nXshot().layer(99)"), "{}", h.state().script.source);
    assert!(h.state().script.dirty);
}

#[test]
fn ctrl_enter_in_the_editor_runs_the_script_from_the_keyboard() {
    let mut h = harness();
    h.state_mut().script.source = "shot().set_note(0, \"from the keyboard\");".into();
    h.get(By::new().role(egui::Role::MultilineTextInput)).focus();
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Enter);
    h.run();
    assert_eq!(h.state().engine.project.markers.get(&0).map(String::as_str), Some("from the keyboard"));
}

#[test]
fn the_scripting_workspace_shows_the_script_panel() {
    let layout = crate::workspaces::Kind::Script.preset();
    assert!(layout.contains(&Pane::Script) && layout.contains(&Pane::Canvas));
    assert_eq!(crate::workspaces::Kind::from_name("scripting"), Some(crate::workspaces::Kind::Script));
}
