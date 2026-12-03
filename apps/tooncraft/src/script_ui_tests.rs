//! UI tests for the Script panel and the Script workspace.

use egui::Key;
use egui_kittest::Harness;
use egui_kittest::kittest::{By, Queryable};

use crate::app::ToonApp;
use crate::args::Cli;
use crate::dock::Pane;
use crate::script_panel::{Discard, Kind};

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
    h.state_mut().workspace.raise(Pane::Script);
    h.run();
    h.run();
    h
}

struct Gone(std::path::PathBuf);
impl Drop for Gone {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn editor<'a>(h: &'a Harness<'static, ToonApp>) -> egui_kittest::Node<'a> {
    h.get(By::new().role(egui::Role::MultilineTextInput))
}

#[test]
fn run_applies_the_script_as_one_undo_step_and_logs_it() {
    let mut h = harness();
    let layers = h.state().engine.project.layers.len();
    let steps = h.state().engine.undo_len();
    h.state_mut().script.source = "let l = shot().add_layer(\"Scripted\"); l.opacity = 0.5; print(`added ${l.name}`); go_to(2);".into();
    h.get_by_label("Run").click();
    h.run();
    let app = h.state();
    assert_eq!(app.engine.project.layers.len(), layers + 1);
    assert_eq!(app.engine.undo_len(), steps + 1, "two commands, one undo step");
    assert_eq!(app.engine.undo_label(), Some("Script"), "named after the script");
    assert_eq!(app.frame, 2, "the user follows the script");
    assert!(app.script.log.iter().any(|l| l.kind == Kind::Output && l.text == "added Scripted"), "{:?}", app.script.log);
    h.get_by_label("added Scripted");
    // Undo from the app takes the whole run back
    let ctx = h.ctx.clone();
    assert!(crate::commands::run(h.state_mut(), &ctx, "edit.undo"));
    h.run();
    assert_eq!(h.state().engine.project.layers.len(), layers);
    assert!(h.state().engine.project.layers.iter().all(|l| l.name != "Scripted"));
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
fn ctrl_enter_in_the_editor_runs_the_script_and_types_nothing() {
    let mut h = harness();
    let source = "shot().set_note(0, \"from the keyboard\");".to_string();
    h.state_mut().script.source = source.clone();
    editor(&h).focus();
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Enter);
    h.run();
    assert_eq!(h.state().engine.project.markers.get(&0).map(String::as_str), Some("from the keyboard"));
    assert_eq!(h.state().script.source, source, "no new line went into the script");
    assert!(!h.state().script.dirty);
    // the remappable key (F5 by default) works in the editor too
    h.state_mut().script.source = "shot().set_note(1, \"F5\");".into();
    editor(&h).focus();
    h.run();
    h.key_press(Key::F5);
    h.run();
    assert_eq!(h.state().engine.project.markers.get(&1).map(String::as_str), Some("F5"));
}

#[test]
fn the_script_commands_are_in_the_registry() {
    for id in ["script.run", "script.new", "script.open", "script.save", "script.save_as"] {
        assert!(crate::commands::get(id).is_some(), "{id}");
    }
    assert!(matches!(crate::commands::get("script.run").map(|c| c.key), Some(crate::commands::Key::Remap("F5"))));
}

#[test]
fn save_and_open_round_trip_and_new_asks_before_discarding() {
    let dir = std::env::temp_dir().join(format!("tooncraft-script-ui-{}", std::process::id()));
    let _gone = Gone(dir.clone());
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = harness();
    let file = dir.join("walk_notes.rhai");
    h.state_mut().script.source = "print(\"saved\");".into();
    h.state_mut().script.dirty = true;
    assert!(crate::script_panel::save_file(h.state_mut(), &file));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "print(\"saved\");");
    assert!(!h.state().script.dirty);
    h.run();
    h.get_by_label("walk_notes");
    // a script over the limit is not written
    h.state_mut().script.source = "x".repeat(crate::script_panel::max_bytes() + 1);
    assert!(!crate::script_panel::save_file(h.state_mut(), &dir.join("big.rhai")));
    assert!(!dir.join("big.rhai").exists());
    // open puts the file in the editor under its name
    crate::script_panel::open_file(h.state_mut(), &file);
    assert_eq!(h.state().script.source, "print(\"saved\");");
    // New with unsaved changes asks first; keeping them changes nothing
    h.state_mut().script.dirty = true;
    let ctx = h.ctx.clone();
    crate::commands::run(h.state_mut(), &ctx, "script.new");
    h.run();
    assert_eq!(h.state().script.pending, Some(Discard::New));
    h.get_by_label("Keep Editing").click();
    h.run();
    assert_eq!(h.state().script.source, "print(\"saved\");");
    crate::commands::run(h.state_mut(), &ctx, "script.new");
    h.run();
    h.get_by_label("Discard Changes").click();
    h.run();
    assert!(h.state().script.source.is_empty() && h.state().script.path.is_none() && !h.state().script.dirty);
}

#[test]
fn the_functions_list_shows_the_api_and_the_objects() {
    let mut h = harness();
    h.get_by_label("Functions and objects").click();
    h.run();
    h.get_by_label("run(command)");
    h.get_by_label("Layer.exposures()");
    h.get_by_label("Peg.at(frame)");
}

#[test]
fn the_script_workspace_shows_the_panel_when_picked() {
    let mut h = harness();
    h.state_mut().workspace.close(Pane::Script);
    h.run();
    assert!(h.query_by_label("Functions and objects").is_none());
    h.get(By::new().role(egui::Role::RadioButton).label("Script workspace")).focus();
    h.run();
    h.key_press(Key::Space);
    h.run();
    h.run();
    assert_eq!(h.state().workspaces.active, Some(crate::workspaces::Kind::Script));
    h.get_by_label("Functions and objects");
    h.get(By::new().role(egui::Role::MultilineTextInput));
    assert!(h.state().workspace.is_open(Pane::Canvas) && h.state().workspace.is_open(Pane::History));
}
