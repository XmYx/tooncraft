//! UI tests for voice recording: the Sound panel's Record Voice button starts a take at the
//! current frame, Stop Recording writes it as a WAV file and adds it as a clip there, as one undo
//! step. Tests have no sound device, so the take is fed as a microphone would.

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use crate::app::ToonApp;
use crate::args::Cli;

/// A temporary folder removed when the test ends, also when it fails.
struct TempDir(std::path::PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn harness() -> Harness<'static, ToonApp> {
    let ctx = egui::Context::default();
    let app = ToonApp::with_context(&ctx, Cli::default()).without_autosave();
    let mut h = Harness::builder().with_size(vec2(1500.0, 1400.0)).with_accessibility_check(true).build_ui_state(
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
fn record_voice_adds_the_take_as_a_clip_at_the_current_frame() {
    let dir = TempDir(std::env::temp_dir().join(format!("tooncraft-ui-mic-{}", std::process::id())));
    let mut h = harness();
    h.state_mut().mic.folder = Some(dir.0.clone());
    h.state_mut().frame = 3;
    h.state_mut().workspace.raise(crate::dock::Pane::Sound);
    h.run();
    h.get_by_label("Record Voice").click();
    h.run();
    assert!(h.state().mic.recording());
    let rate = 24_000u32;
    let voice: Vec<f32> = (0..rate / 2).map(|i| (i as f32 * 0.07).sin() * 0.5).collect();
    h.state_mut().mic.feed(rate, &voice);
    h.run();
    assert!(h.state().mic.level > 0.3, "the meter shows the input");
    h.get_by_label("Stop Recording").click();
    h.run();
    assert!(!h.state().mic.recording());
    let p = &h.state().engine.project;
    assert_eq!(p.sounds.len(), 1);
    assert_eq!(p.sounds[0].offset, 3, "the take starts where recording started");
    assert!(p.sounds[0].name.starts_with("voice-") && p.sounds[0].name.ends_with(".wav"));
    let pcm = tooncraft_engine::audio::decode(&p.sounds[0].bytes, &p.sounds[0].name).unwrap();
    assert!((pcm.seconds() - 0.5).abs() < 0.01, "half a second recorded, got {}", pcm.seconds());
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 1, "the take is kept on disk");
    assert_eq!(h.state().engine.undo_label(), Some("Add sound"));
    // a second take goes to the next track
    h.get_by_label("Record Voice").click();
    h.run();
    h.state_mut().mic.feed(rate, &voice[..1000]);
    h.get_by_label("Stop Recording").click();
    h.run();
    assert_eq!(h.state().engine.project.sounds[1].track, 1);
}

#[test]
fn an_empty_take_adds_nothing() {
    let dir = TempDir(std::env::temp_dir().join(format!("tooncraft-ui-mic-empty-{}", std::process::id())));
    let mut h = harness();
    h.state_mut().mic.folder = Some(dir.0.clone());
    crate::mic::toggle(h.state_mut());
    crate::mic::toggle(h.state_mut());
    h.run();
    assert!(h.state().engine.project.sounds.is_empty());
    assert!(!dir.0.exists(), "nothing written");
}
