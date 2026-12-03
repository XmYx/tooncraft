//! UI tests for the Asset Library: a sound, a palette, a drawing item and the shot itself go into
//! a shared folder and come back into a shot from the panel. The accessibility check is on.

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use tooncraft_engine::Command;

use crate::app::ToonApp;
use crate::args::Cli;
use crate::asset_library::Kind;

/// A temporary folder removed when the test ends, also when it fails.
struct TempDir(std::path::PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn harness(dir: &std::path::Path) -> Harness<'static, ToonApp> {
    let ctx = egui::Context::default();
    let mut app = ToonApp::with_context(&ctx, Cli::default()).without_autosave();
    app.assets.folder = Some(dir.to_path_buf());
    let mut h = crate::framework::kittest().with_size(vec2(1700.0, 1200.0)).with_accessibility_check(true).build_ui_state(
        |ui, app: &mut ToonApp| {
            let ctx = ui.ctx().clone();
            app.tick(&ctx);
            app.draw(ui);
        },
        app,
    );
    h.state_mut().workspace.raise(crate::dock::Pane::Assets);
    h.run();
    h
}

fn wav() -> Vec<u8> {
    let tone: Vec<f32> = (0..4000).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
    craft_audio::encode(&craft_audio::AudioBuffer { sample_rate: 8000, channels: vec![tone] }, &craft_audio::EncodeOptions::new(craft_audio::EncodeFormat::Wav))
        .unwrap()
}

#[test]
fn sounds_and_palettes_go_through_the_shared_folder() {
    let dir = TempDir(std::env::temp_dir().join(format!("tooncraft-ui-assets-{}", std::process::id())));
    std::fs::create_dir_all(&dir.0).unwrap();
    let src = dir.0.join("line.wav");
    std::fs::write(&src, wav()).unwrap();
    let mut h = harness(&dir.0);
    h.state_mut().run(Command::AddSound { path: src.to_string_lossy().into_owned(), offset: 0, track: 0 });
    h.state_mut().assets.kind = Kind::Sounds;
    h.state_mut().assets.rescan();
    h.run();
    h.get_by_label("Add Sound Clip Here").click();
    h.run();
    assert!(dir.0.join("sounds/line.wav").is_file(), "the clip's file is in the library");
    // a second shot takes it at its current frame
    h.state_mut().run(Command::RemoveSound { index: 0 });
    h.state_mut().frame = 4;
    h.run();
    h.get_by_label("line.wav").click();
    h.run();
    h.get_by_label("Add Sound at Current Frame").click();
    h.run();
    let p = &h.state().engine.project;
    assert_eq!((p.sounds.len(), p.sounds[0].offset), (1, 4));
    h.state_mut().undo();
    assert!(h.state().engine.project.sounds.is_empty(), "adding the sound is one undo step");
    // palettes: the current one is written as a GIMP palette and read back as a new palette
    h.state_mut().assets.kind = Kind::Palettes;
    h.state_mut().assets.rescan();
    h.run();
    let palettes = h.state().engine.project.palettes.len();
    h.get_by_label("Add Current Palette").click();
    h.run();
    assert_eq!(std::fs::read_dir(dir.0.join("palettes")).unwrap().count(), 1);
    h.get_by_label("Add Palette to Shot").click();
    h.run();
    assert_eq!(h.state().engine.project.palettes.len(), palettes + 1);
    // adding again never overwrites
    h.get_by_label("Add Current Palette").click();
    h.run();
    assert_eq!(std::fs::read_dir(dir.0.join("palettes")).unwrap().count(), 2);
}

#[test]
fn a_shot_template_opens_as_a_new_unsaved_shot() {
    let dir = TempDir(std::env::temp_dir().join(format!("tooncraft-ui-assets-shot-{}", std::process::id())));
    let mut h = harness(&dir.0);
    h.state_mut().run(Command::AddLayer { name: "Rig".into(), index: None });
    let layers = h.state().engine.project.layers.len();
    crate::asset_library::add_current(h.state_mut(), &egui::Context::default(), Kind::Shots);
    let files: Vec<_> = std::fs::read_dir(dir.0.join("shots")).unwrap().filter_map(|e| e.ok().map(|e| e.path())).collect();
    assert_eq!(files.len(), 1);
    h.state_mut().engine.mark_saved();
    h.state_mut().run(Command::AddLayer { name: "Extra".into(), index: None });
    h.state_mut().engine.mark_saved();
    crate::asset_library::use_file(h.state_mut(), Kind::Shots, &files[0]);
    h.run();
    assert_eq!(h.state().engine.project.layers.len(), layers, "the template's layers");
    assert!(h.state().path.is_none(), "not saved anywhere yet: Save asks where");
}

fn kind(h: &mut Harness<'static, ToonApp>, k: Kind) {
    h.state_mut().assets.kind = k;
    h.state_mut().assets.rescan();
    h.run();
}

#[test]
fn drawings_brushes_and_shots_go_through_the_panel_one_undo_step_each() {
    let dir = TempDir(std::env::temp_dir().join(format!("tooncraft-ui-assets-kinds-{}", std::process::id())));
    let brushes = dir.0.join("my brushes");
    let mut h = harness(&dir.0);
    // never the user's own brush folder
    h.state_mut().library = crate::brush_library::State::new(Some(brushes.clone()));
    // a drawing item: frame 1 filled, saved to the shot's drawing library
    h.state_mut().run(Command::NewDrawing { layer: 0, frame: 0 });
    h.state_mut().run(Command::Fill { layer: 0, frame: 0, x: 4, y: 4, color: [200, 30, 30, 255], options: Default::default(), reference: Default::default() });
    assert!(h.state_mut().run(Command::SaveToLibrary { layer: 0, from: 0, to: 0, name: "Blink".into() }));
    kind(&mut h, Kind::Drawings);
    h.get_by_label("Add Chosen Drawing Item").click();
    h.run();
    assert!(dir.0.join("drawings/Blink.toondrawings").is_file(), "{}", h.state().status);
    h.get_by_label("Blink.toondrawings").click();
    h.run();
    h.get_by_label("Add to Shot Library").click();
    h.run();
    assert_eq!(h.state().engine.project.library.len(), 2);
    h.state_mut().undo();
    assert_eq!(h.state().engine.project.library.len(), 1, "inserting an asset is one undo step");
    // brushes
    kind(&mut h, Kind::Brushes);
    h.get_by_label("Add Current Brush").click();
    h.run();
    let files: Vec<_> = std::fs::read_dir(dir.0.join("brushes")).unwrap().filter_map(|e| e.ok()).collect();
    assert_eq!(files.len(), 1);
    let name = files[0].file_name().to_string_lossy().into_owned();
    h.get_by_label(&name).click();
    h.run();
    h.get_by_label("Use Brush").click();
    h.run();
    assert!(std::fs::read_dir(&brushes).unwrap().count() >= 1, "the brush joined the user's brushes: {}", h.state().status);
    // shot templates, through the panel
    h.state_mut().run(Command::AddLayer { name: "Rig".into(), index: None });
    let layers = h.state().engine.project.layers.len();
    kind(&mut h, Kind::Shots);
    h.get_by_label("Add This Shot as a Template").click();
    h.run();
    h.state_mut().run(Command::AddLayer { name: "Extra".into(), index: None });
    h.state_mut().engine.mark_saved();
    let file = std::fs::read_dir(dir.0.join("shots")).unwrap().filter_map(|e| e.ok()).next().map(|e| e.file_name().to_string_lossy().into_owned()).unwrap();
    h.get_by_label(&file).click();
    h.run();
    h.get_by_label("New Shot from Template").click();
    h.run();
    assert_eq!(h.state().engine.project.layers.len(), layers);
    assert!(h.state().path.is_none());
}
