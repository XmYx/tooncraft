//! UI tests for check-out and check-in: a shot someone else has checked out opens read-only with
//! a bar over the canvas; Take Over makes it ours; Check Out, edit, Check In saves it, keeps a
//! numbered copy and removes the lock. The accessibility check is on.

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use tooncraft_engine::Command;
use tooncraft_format::lock;

use crate::app::ToonApp;
use crate::args::Cli;

/// A temporary folder removed when the test ends, also when it fails.
struct TempDir(std::path::PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn shot(tag: &str) -> (TempDir, std::path::PathBuf) {
    let dir = TempDir(std::env::temp_dir().join(format!("tooncraft-ui-checkout-{tag}-{}", std::process::id())));
    std::fs::create_dir_all(&dir.0).unwrap();
    let path = dir.0.join("sc010.toon");
    tooncraft_format::save(&path, &tooncraft_doc::Project::new("sc010", 64, 48, 12, 6).unwrap()).unwrap();
    (dir, path)
}

fn harness() -> Harness<'static, ToonApp> {
    let ctx = egui::Context::default();
    let mut app = ToonApp::with_context(&ctx, Cli::default()).without_autosave();
    app.preferences.prefs.name = "Bo".into();
    let mut h = crate::framework::kittest().with_size(vec2(1600.0, 1000.0)).with_accessibility_check(true).build_ui_state(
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
fn someone_elses_shot_opens_read_only_until_taken_over() {
    let (_dir, path) = shot("theirs");
    lock::check_out(&path, "Ann", "studio-7").unwrap();
    let mut h = harness();
    h.state_mut().open(&path);
    h.run();
    assert!(h.state().engine.read_only().is_some());
    assert!(!h.state_mut().run(Command::NewDrawing { layer: 0, frame: 0 }), "edits are refused");
    assert!(!h.state_mut().save(), "saving over it is refused");
    assert!(h.query_by_label_contains("Checked out by Ann on studio-7").is_some(), "the bar says who has it");
    h.get_by_label("Take Over…").click();
    h.run();
    assert!(lock::read(&path).unwrap().unwrap().artist == "Ann", "nothing happens before the yes");
    h.get_by_label("Yes, Take Over").click();
    h.run();
    assert!(h.state().engine.read_only().is_none());
    let l = lock::read(&path).unwrap().unwrap();
    assert_eq!(l.artist, "Bo");
    assert_eq!(l.previous.map(|p| p.artist), Some("Ann".into()));
    assert!(h.state_mut().run(Command::NewDrawing { layer: 0, frame: 0 }));
}

#[test]
fn check_out_edit_and_check_in() {
    let (dir, path) = shot("cycle");
    let mut h = harness();
    h.state_mut().open(&path);
    h.run();
    crate::checkout::check_out(h.state_mut());
    assert!(h.state().checkout.held.is_some());
    assert!(lock::lock_path(&path).is_file());
    assert!(h.state_mut().run(Command::NewDrawing { layer: 0, frame: 2 }));
    crate::checkout::check_in(h.state_mut());
    assert!(h.state().checkout.held.is_none());
    assert!(!lock::lock_path(&path).exists(), "the lock is gone");
    assert!(!h.state().engine.is_dirty());
    assert!(tooncraft_format::load(&path).unwrap().layers[0].drawing_at(2).is_some(), "the edit was saved");
    assert!(dir.0.join("sc010_v002.toon").is_file(), "a numbered copy is kept");
}

#[test]
fn a_lock_left_by_this_artist_on_this_computer_is_still_ours() {
    let (_dir, path) = shot("mine");
    lock::check_out(&path, "Bo", &lock::machine_name()).unwrap();
    let mut h = harness();
    h.state_mut().open(&path);
    h.run();
    assert!(h.state().engine.read_only().is_none());
    assert!(h.state().checkout.held.is_some(), "after a restart the lock is still ours");
}

#[test]
fn saves_while_checked_out_still_check_in() {
    let (_dir, path) = shot("save-then-in");
    let mut h = harness();
    h.state_mut().open(&path);
    crate::checkout::check_out(h.state_mut());
    assert!(h.state_mut().run(Command::NewDrawing { layer: 0, frame: 1 }));
    assert!(h.state_mut().save());
    assert!(h.state_mut().run(Command::NewDrawing { layer: 0, frame: 3 }));
    crate::checkout::check_in(h.state_mut());
    assert!(h.state().checkout.held.is_none(), "{}", h.state().status);
    assert!(tooncraft_format::load(&path).unwrap().layers[0].drawing_at(3).is_some());
}

#[test]
fn save_as_over_someone_elses_shot_is_refused_and_a_new_version_gives_the_lock_back() {
    let (dir, path) = shot("save-as");
    let other = dir.0.join("sc011.toon");
    tooncraft_format::save(&other, &tooncraft_doc::Project::new("sc011", 64, 48, 12, 6).unwrap()).unwrap();
    lock::check_out(&other, "Ann", "studio-7").unwrap();
    let mut h = harness();
    h.state_mut().open(&path);
    assert!(!h.state_mut().save_to(&other), "Ann's shot is not overwritten");
    assert_eq!(tooncraft_format::load(&other).unwrap().name, "sc011");
    crate::checkout::check_out(h.state_mut());
    h.state_mut().save_new_version();
    assert!(h.state().path.as_deref() != Some(path.as_path()));
    assert!(lock::read(&path).unwrap().is_none(), "the old shot's lock was given back");
    assert!(h.state().checkout.held.is_none());
}

#[test]
fn take_over_asks_about_unsaved_edits_first() {
    let (_dir, path) = shot("dirty");
    let mut h = harness();
    h.state_mut().open(&path);
    // edits made before someone else checked the shot out
    assert!(h.state_mut().run(Command::NewDrawing { layer: 0, frame: 1 }));
    lock::check_out(&path, "Ann", "studio-7").unwrap();
    crate::checkout::refresh(h.state_mut());
    crate::checkout::take_over(h.state_mut());
    h.run();
    assert!(h.state().pending_replace.is_some(), "the unsaved edits are asked about");
    assert_eq!(lock::read(&path).unwrap().unwrap().artist, "Ann", "nothing taken yet");
    assert!(h.state().engine.project.layers[0].drawing_at(1).is_some(), "the edits are still there");
}
