//! UI tests for camera capture with a watched folder (no camera needed): File ▸ Camera Capture
//! opens the window, a new picture in the folder becomes the next frame, and Capture Frame saves
//! the live picture among the shot's captures and places it. Temporary folders are removed even
//! when a test fails; the accessibility check is on.

use std::path::PathBuf;

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{By, Queryable};
use tooncraft_raster::RgbaImage;

use crate::app::ToonApp;
use crate::args::Cli;
use crate::camera_capture::Live;

struct Gone(PathBuf);
impl Drop for Gone {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn scratch(name: &str) -> (PathBuf, Gone) {
    let d = std::env::temp_dir().join(format!("tooncraft-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    (d.clone(), Gone(d))
}

fn harness(dir: &std::path::Path) -> Harness<'static, ToonApp> {
    let ctx = egui::Context::default();
    let mut app = ToonApp::with_context(&ctx, Cli::default()).without_autosave();
    // captures go beside this (never written) shot file, inside the test's folder
    app.path = Some(dir.join("stop.toon"));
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

fn png(c: [u8; 4]) -> Vec<u8> {
    tooncraft_format::encode_png(&RgbaImage::filled(32, 24, c)).unwrap()
}

/// Run frames until `done` (the watcher polls twice a second).
fn wait(h: &mut Harness<'static, ToonApp>, done: impl Fn(&ToonApp) -> bool) {
    for _ in 0..60 {
        h.run();
        if done(h.state()) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

#[test]
fn a_new_picture_in_the_watched_folder_becomes_the_next_frame() {
    let (dir, _gone) = scratch("camera-watch");
    let watch = dir.join("tether");
    std::fs::create_dir_all(&watch).unwrap();
    let mut h = harness(&dir);
    h.get_by_label("File").click();
    h.run();
    h.get(By::new().label("Camera Capture…")).click();
    h.run();
    assert!(h.state().camera.open);
    h.state_mut().camera.live = Some(Live::folder(&watch).unwrap());
    let (layer, frame) = (h.state().layer, h.state().frame);
    std::fs::write(watch.join("IMG_0001.png"), png([10, 200, 30, 255])).unwrap();
    wait(&mut h, |a| a.engine.project.drawing_at(layer, frame).is_some());
    let app = h.state();
    let d = app.engine.project.drawing_at(layer, frame).expect("placed");
    // a small picture is centred on the canvas (fitted, never scaled up)
    let (cx, cy) = (app.engine.project.width() as i64 / 2, app.engine.project.height() as i64 / 2);
    assert_eq!(tooncraft_raster::unpremultiply(app.engine.project.drawing(d).unwrap().pixel(cx, cy))[1], 200);
    assert_eq!(app.frame, frame + 1, "the playhead moved on");
    assert_eq!(app.engine.undo_label(), Some("Capture frame"));
    // the picture was copied among the shot's captures; the folder keeps its own
    let copy = crate::camera_capture::captures_dir(app).join("capture_0001.png");
    assert!(copy.starts_with(&dir) && copy.exists(), "{}", copy.display());
    assert!(watch.join("IMG_0001.png").exists());
}

#[test]
fn capture_frame_saves_the_live_picture_and_places_it_on_twos() {
    let (dir, _gone) = scratch("camera-capture");
    let watch = dir.join("tether");
    std::fs::create_dir_all(&watch).unwrap();
    let mut h = harness(&dir);
    h.state_mut().camera.open = true;
    h.state_mut().camera.auto_place = false;
    h.state_mut().camera.hold = 2;
    h.state_mut().camera.live = Some(Live::folder(&watch).unwrap());
    std::fs::write(watch.join("a.png"), png([200, 20, 20, 255])).unwrap();
    wait(&mut h, |a| a.camera.live.as_ref().is_some_and(|l| l.latest().is_some()));
    let (layer, frame) = (h.state().layer, h.state().frame);
    assert!(h.state().engine.project.drawing_at(layer, frame).is_none(), "not placed by itself");
    h.get(By::new().label("Capture Frame")).click();
    h.run();
    let app = h.state();
    assert!(app.engine.project.drawing_at(layer, frame).is_some());
    assert_eq!(app.engine.project.layers[layer].cells[frame as usize + 1], tooncraft_doc::Cell::Hold);
    assert_eq!(app.frame, frame + 2);
    let saved = crate::camera_capture::captures_dir(app).join("capture_0001.png");
    assert!(saved.starts_with(&dir) && saved.exists(), "{}", saved.display());
}

#[test]
fn an_unplugged_camera_stops_capture_instead_of_placing_its_last_frame() {
    let (dir, _gone) = scratch("camera-unplug");
    let mut h = harness(&dir);
    let (live, mut feed) = crate::camera_capture::FakeFeed::new("Test camera");
    feed.frame(RgbaImage::filled(32, 24, [200, 20, 20, 255]));
    h.state_mut().camera.open = true;
    h.state_mut().camera.live = Some(live);
    h.run();
    let (layer, frame) = (h.state().layer, h.state().frame);
    feed.unplug("No such device");
    h.run();
    // the button is off and the command refuses: no stale frame lands in the shot
    crate::camera_capture::capture(h.state_mut());
    h.run();
    assert!(h.state().engine.project.drawing_at(layer, frame).is_none());
    assert!(h.state().status.contains("stopped"), "{}", h.state().status);
    // the window says why (get fails the test when no such label is shown)
    let _ = h.get(By::new().label_contains("stopped; capture is off"));
}

#[test]
fn a_locked_layer_gets_a_capture_layer_in_the_same_undo_step() {
    let (dir, _gone) = scratch("camera-locked");
    let mut h = harness(&dir);
    let (live, mut feed) = crate::camera_capture::FakeFeed::new("Test camera");
    feed.frame(RgbaImage::filled(32, 24, [20, 20, 200, 255]));
    h.state_mut().camera.live = Some(live);
    let layer = h.state().layer;
    h.state_mut().engine.apply(tooncraft_engine::Command::SetLayer { layer, visible: None, locked: Some(true), opacity: None }).unwrap();
    let (layers, undo) = (h.state().engine.project.layers.len(), h.state().engine.undo_len());
    crate::camera_capture::capture(h.state_mut());
    h.run();
    let app = h.state();
    assert_eq!(app.engine.project.layers.len(), layers + 1);
    assert_eq!(app.engine.undo_len(), undo + 1);
    assert_eq!(app.layer, layers, "the new layer is current");
}
