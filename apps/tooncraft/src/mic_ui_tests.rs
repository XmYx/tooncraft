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
    let mut h = crate::framework::kittest().with_size(vec2(1500.0, 1400.0)).with_accessibility_check(true).build_ui_state(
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
    let voice: Vec<f32> = (0..24_000).map(|i| (i as f32 * 0.07).sin() * 0.5).collect();
    h.state_mut().mic.feed(&voice);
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
    h.state_mut().mic.feed(&voice[..1000]);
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

#[test]
fn a_take_whose_clip_is_refused_leaves_no_file() {
    let dir = TempDir(std::env::temp_dir().join(format!("tooncraft-ui-mic-refused-{}", std::process::id())));
    let mut h = harness();
    h.state_mut().mic.folder = Some(dir.0.clone());
    let clip = tooncraft_doc::Soundtrack::new("x.wav", 0, std::sync::Arc::new(Vec::new()));
    h.state_mut().engine.project.sounds = vec![clip; tooncraft_doc::sound::MAX_SOUNDS];
    crate::mic::toggle(h.state_mut());
    h.state_mut().mic.feed(&[0.3; 4800]);
    crate::mic::toggle(h.state_mut());
    h.run();
    assert_eq!(h.state().engine.project.sounds.len(), tooncraft_doc::sound::MAX_SOUNDS);
    assert_eq!(std::fs::read_dir(&dir.0).map(|d| d.count()).unwrap_or(0), 0, "the orphaned take was deleted");
}

#[test]
fn a_lost_microphone_ends_the_take_and_keeps_it() {
    let dir = TempDir(std::env::temp_dir().join(format!("tooncraft-ui-mic-lost-{}", std::process::id())));
    let mut h = harness();
    h.state_mut().mic.folder = Some(dir.0.clone());
    crate::mic::toggle(h.state_mut());
    h.state_mut().mic.feed(&[0.3; 4800]);
    h.state_mut().mic.fail("device unplugged");
    h.run();
    assert!(!h.state().mic.recording(), "the take ended");
    assert_eq!(h.state().engine.project.sounds.len(), 1, "what was recorded is kept");
    assert!(h.state().status.contains("device unplugged"), "{}", h.state().status);
}

#[test]
fn silence_warns_and_escape_cancels() {
    let dir = TempDir(std::env::temp_dir().join(format!("tooncraft-ui-mic-silent-{}", std::process::id())));
    let mut h = harness();
    h.state_mut().mic.folder = Some(dir.0.clone());
    h.state_mut().workspace.raise(crate::dock::Pane::Sound);
    h.run();
    h.get_by_label("Record Voice").click();
    h.run();
    h.state_mut().mic.feed(&vec![0.0; 48_000 * 3]);
    h.run();
    assert!(h.state().status.contains("only silence"), "{}", h.state().status);
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(!h.state().mic.recording());
    assert!(h.state().engine.project.sounds.is_empty(), "a cancelled take adds nothing");
    assert!(!dir.0.exists(), "and writes nothing");
}
