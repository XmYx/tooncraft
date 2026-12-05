//! UI tests of the quality-of-life pass's render slice: an export runs off the UI thread behind a
//! progress window, Cancel stops it from the keyboard, Export Again repeats it, and the Export
//! dialog's loop range, camera switch, quality and grouped formats.

use std::time::{Duration, Instant};

use egui::{Key, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{By, NodeT, Queryable};
use tooncraft_doc::Project;
use tooncraft_engine::export::ExportOptions;

use crate::app::ToonApp;
use crate::args::Cli;
use crate::render::{Done, Target};

fn harness() -> Harness<'static, ToonApp> {
    let ctx = egui::Context::default();
    let app = ToonApp::with_context(&ctx, Cli { demo: true, ..Default::default() }).without_autosave();
    let mut h = crate::framework::kittest().with_size(vec2(1600.0, 1000.0)).with_accessibility_check(true).build_ui_state(
        |ui, app: &mut ToonApp| {
            let ctx = ui.ctx().clone();
            app.tick(&ctx);
            app.draw(ui);
        },
        app,
    );
    h.run();
    h.run();
    h
}

/// A folder of this test's own, emptied first.
fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("tooncraft-tcqol-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Draw frames (one at a time: the progress window asks for more) until the export ends.
fn until_done(h: &mut Harness<'static, ToonApp>) {
    let began = Instant::now();
    while h.state().render.busy() {
        assert!(began.elapsed() < Duration::from_secs(120), "the export did not end");
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
    h.step();
}

#[test]
fn an_export_runs_behind_a_progress_window_and_export_again_repeats_it() {
    let mut h = harness();
    let dir = scratch("export");
    let ctx = egui::Context::default();
    let again = crate::commands::get("file.export_again").expect("registered");
    assert!((again.enabled)(h.state()).is_err(), "nothing to repeat yet");
    assert!(!crate::commands::run(h.state_mut(), &ctx, "file.export_again"));
    let o = ExportOptions { start: 0, end: 3, scale: 4, ..ExportOptions::whole(&h.state().engine.project) };
    crate::render::export_to(h.state_mut(), Target { kind: "png", path: dir.clone() }, o);
    assert!(h.state().render.busy(), "the frames are written by a worker");
    assert_eq!(h.state().render.progress().map(|p| p.1), Some(3));
    // a window's first frame only measures it: the second shows it
    h.step();
    h.step();
    // while it runs (it may have ended already) the window names what is written
    if h.state().render.busy() {
        h.get(By::new().role(egui::Role::Button).label("Cancel Export"));
        assert!(h.query_by_label_contains("Exporting PNG Sequence").is_some());
    }
    until_done(&mut h);
    assert!(h.state().status.contains("Exported 3 frames"), "{}", h.state().status);
    let name = h.state().engine.project.name.clone();
    for n in 1..=3 {
        assert!(dir.join(format!("{name}_{n:04}.png")).exists(), "frame {n} is written");
    }
    assert!(h.query(By::new().role(egui::Role::Button).label("Cancel Export")).is_none(), "the window is gone");
    // Export Again: the same format, frames and folder, with no dialog
    assert_eq!((again.enabled)(h.state()), Ok(()));
    assert_eq!(again.menu_label(h.state()), "Export Again: PNG Sequence");
    std::fs::remove_file(dir.join(format!("{name}_0002.png"))).unwrap();
    assert!(crate::commands::run(h.state_mut(), &ctx, "file.export_again"));
    assert!(h.state().render.busy());
    assert!((again.enabled)(h.state()).is_err(), "one export at a time");
    until_done(&mut h);
    assert!(dir.join(format!("{name}_0002.png")).exists(), "written again");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cancel_stops_an_export_from_the_keyboard_and_keys_do_not_edit_the_shot_meanwhile() {
    let mut h = harness();
    let o = ExportOptions { start: 0, end: 10, ..ExportOptions::whole(&h.state().engine.project) };
    // a slow export: a frame every few milliseconds until it is asked to stop
    let work: crate::render::Work = Box::new(|_: &Project, progress: &mut dyn FnMut(u32)| {
        for f in 0..2_000u32 {
            if tooncraft_engine::export::cancel::requested() {
                return Err("stopped".to_string());
            }
            progress(f.min(8));
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(Done::File("never".into()))
    });
    crate::render::start(h.state_mut(), "Slow Test".to_string(), o, true, work);
    h.step();
    h.step();
    assert!(h.state().render.busy());
    // a tool key does nothing while the export has the window
    let onion = h.state().engine.project.onion.enabled;
    h.key_press(Key::O);
    h.step();
    assert_eq!(h.state().engine.project.onion.enabled, onion, "O does not switch onion skin during an export");
    // Cancel, by keyboard
    h.get(By::new().role(egui::Role::Button).label("Cancel Export")).focus();
    h.step();
    h.key_press(Key::Space);
    h.step();
    h.step();
    until_done(&mut h);
    assert_eq!(h.state().status, "Export cancelled");
    assert!(!h.state().render.busy());
    // a second export can start, and a Cancel request on nothing is harmless
    h.state().render.cancel();
    let quick: crate::render::Work = Box::new(|_: &Project, _: &mut dyn FnMut(u32)| Ok(Done::File("made.png".into())));
    crate::render::start(h.state_mut(), "Quick Test".to_string(), o, false, quick);
    until_done(&mut h);
    assert!(h.state().status.contains("made.png"), "{}", h.state().status);
}

#[test]
fn a_failed_export_says_why_in_the_status() {
    let mut h = harness();
    let o = ExportOptions::whole(&h.state().engine.project);
    let failing: crate::render::Work = Box::new(|_: &Project, _: &mut dyn FnMut(u32)| Err("the disk is full".to_string()));
    crate::render::start(h.state_mut(), "Failing Test".to_string(), o, true, failing);
    until_done(&mut h);
    assert_eq!(h.state().status, "Export failed: the disk is full");
}

#[test]
fn the_export_dialog_has_the_loop_range_the_camera_switch_and_quality() {
    let mut h = harness();
    crate::export_dialog::open(h.state_mut(), "jpeg");
    h.run();
    h.get(By::new().role(egui::Role::SpinButton).label("Quality"));
    assert_eq!(h.state().export_dialog.as_ref().unwrap().quality, crate::render::DEFAULT_QUALITY);
    // no loop range yet: the choice waits
    assert!(h.get(By::new().role(egui::Role::RadioButton).label("Loop range")).accesskit_node().is_disabled());
    h.state_mut().tl.range = Some((2, 5));
    h.run();
    let radio = h.get(By::new().role(egui::Role::RadioButton).label("Loop range (3 to 6)"));
    radio.focus();
    h.run();
    h.key_press(Key::Space);
    h.run();
    let o = h.state().export_dialog.as_ref().unwrap().options(h.state());
    assert_eq!((o.start, o.end), (2, 6), "frames 3 to 6");
    // the camera switch is the camera's own "export through the camera"
    assert!(h.state().engine.project.camera.enabled);
    let undo = h.state().engine.undo_len();
    let through = h.get(By::new().role(egui::Role::CheckBox).label("Film through the camera"));
    through.focus();
    h.run();
    h.key_press(Key::Space);
    h.run();
    assert!(!h.state().engine.project.camera.enabled);
    assert_eq!(h.state().engine.undo_len(), undo + 1, "one undo step");
    // more sizes than half and a quarter
    for s in crate::export_dialog::SCALES {
        assert!(!crate::export_dialog::scale_name(s).is_empty());
        h.state_mut().export_dialog.as_mut().unwrap().scale = s;
        assert_eq!(h.state().export_dialog.as_ref().unwrap().options(h.state()).scale, s);
    }
    // a format without lossy pictures has no quality
    h.state_mut().export_dialog.as_mut().unwrap().kind = "png";
    h.run();
    assert!(h.query(By::new().role(egui::Role::SpinButton).label("Quality")).is_none());
    // a format the camera does not film has no camera switch
    h.state_mut().export_dialog.as_mut().unwrap().kind = "psd";
    h.run();
    assert!(h.query(By::new().role(egui::Role::CheckBox).label("Film through the camera")).is_none());
}

#[test]
fn every_format_is_in_a_group_and_says_whether_it_can_be_cancelled() {
    use crate::export_dialog::{Group, formats, group};
    let list = formats();
    for g in Group::ALL {
        assert!(!g.label().is_empty());
        assert!(list.iter().any(|(k, _)| group(k) == g), "{g:?} has formats");
    }
    assert_eq!(group("mp4"), Group::Video);
    assert_eq!(group("png"), Group::Sequence);
    assert_eq!(group("ora"), Group::Frame);
    assert!(crate::render::can_cancel("png") && crate::render::can_cancel("mp4"));
    assert!(!crate::render::can_cancel("prores4444"), "written in one piece");
}
