//! UI tests of the quality-of-life pass's menu slice: the right-click menus on an effect row, a
//! sound clip, any shot row and the workspace buttons. Each is opened from the keyboard (Shift+F10
//! on the focused control) and its items are registry commands.

use egui::{Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{By, NodeT, Queryable};
use tooncraft_engine::Command;

use crate::app::ToonApp;
use crate::args::Cli;
use crate::dock::Pane;
use crate::menu_commands::Target;

fn harness_with(cli: Cli, pane: Pane) -> Harness<'static, ToonApp> {
    let ctx = egui::Context::default();
    let app = ToonApp::with_context(&ctx, cli).without_autosave();
    let mut h = crate::framework::kittest().with_size(vec2(1700.0, 1100.0)).with_accessibility_check(true).build_ui_state(
        |ui, app: &mut ToonApp| {
            let ctx = ui.ctx().clone();
            app.tick(&ctx);
            app.draw(ui);
        },
        app,
    );
    h.state_mut().workspace.raise(pane);
    h.run();
    h.run();
    h
}

/// Focus the one control `by` finds and open its menu with Shift+F10.
fn open_menu(h: &mut Harness<'static, ToonApp>, by: By<'_>) {
    h.get(by).focus();
    h.run();
    h.key_press_modifiers(Modifiers::SHIFT, Key::F10);
    h.run();
}

/// Focus the menu item named `name` and press Enter on it.
fn choose(h: &mut Harness<'static, ToonApp>, name: &str) {
    h.get_by_label(name).focus();
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
}

fn disabled(h: &Harness<'static, ToonApp>, name: &str) -> bool {
    h.get_by_label(name).accesskit_node().is_disabled()
}

fn effect_names(app: &ToonApp) -> Vec<String> {
    app.engine.project.layers[app.layer].effects.iter().map(|fx| crate::effects_panel::effect_name(&fx.kind)).collect()
}

#[test]
fn an_effect_row_has_a_menu_that_moves_keys_and_removes_it_from_the_keyboard() {
    let cli = Cli { demo: true, fx: vec!["lens_flare".into(), "displace".into()], ..Default::default() };
    let mut h = harness_with(cli, Pane::Effects);
    let names = effect_names(h.state());
    assert_eq!(names.len(), 2, "two effects on the current layer: {names:?}");
    // the first effect cannot go up; it goes down
    let undo = h.state().engine.undo_len();
    open_menu(&mut h, By::new().role(egui::Role::CheckBox).label(&names[0]));
    assert!(disabled(&h, "Move Effect Up"), "the first effect is already at the top");
    assert!(!disabled(&h, "Move Effect Down"));
    choose(&mut h, "Move Effect Down");
    assert_eq!(effect_names(h.state()), [names[1].clone(), names[0].clone()], "moved down");
    assert_eq!(h.state().engine.undo_len(), undo + 1, "one undo step");
    // a key on this frame, then its removal is offered
    let frame = h.state().frame;
    open_menu(&mut h, By::new().role(egui::Role::CheckBox).label(&names[0]));
    assert!(disabled(&h, "Remove Effect Key"), "no key on this frame yet");
    choose(&mut h, "Key Effect Here");
    let keyed = |app: &ToonApp| app.engine.project.layers[app.layer].effects[1].keys.iter().any(|k| k.frame == frame);
    assert!(keyed(h.state()), "the effect that moved to second place is keyed");
    // switched off and removed
    open_menu(&mut h, By::new().role(egui::Role::CheckBox).label(&names[0]));
    choose(&mut h, "Effect On");
    assert!(!h.state().engine.project.layers[h.state().layer].effects[1].enabled);
    open_menu(&mut h, By::new().role(egui::Role::CheckBox).label(&names[0]));
    choose(&mut h, "Remove Effect");
    assert_eq!(effect_names(h.state()), [names[1].clone()]);
    assert_eq!(h.state().menus.target, Target::None, "the menu's effect is gone");
}

#[test]
fn the_effect_and_clip_commands_say_why_they_wait_outside_their_menus() {
    let mut h = harness_with(Cli { demo: true, ..Default::default() }, Pane::Effects);
    let ctx = egui::Context::default();
    for id in ["effect.enabled", "effect.move_up", "effect.move_down", "effect.key_here", "effect.remove_key", "effect.remove"] {
        let c = crate::commands::get(id).unwrap_or_else(|| panic!("{id} is registered"));
        let why = (c.enabled)(h.state()).expect_err("no effect is the menu's");
        assert!(why.contains("Effects panel"), "{id}: {why}");
        assert!(!crate::commands::run(h.state_mut(), &ctx, id));
    }
    for id in ["sound.mute", "sound.split_here", "sound.duplicate_here", "sound.remove"] {
        let c = crate::commands::get(id).unwrap_or_else(|| panic!("{id} is registered"));
        let why = (c.enabled)(h.state()).expect_err("no clip is the menu's");
        assert!(why.contains("Sound panel"), "{id}: {why}");
    }
    // a stale target (an effect or clip that is no longer there) is refused, not acted on
    h.state_mut().menus.target = Target::Effect(7);
    assert!(!crate::commands::run(h.state_mut(), &ctx, "effect.remove"));
    h.state_mut().menus.target = Target::Sound(7);
    assert!(!crate::commands::run(h.state_mut(), &ctx, "sound.remove"));
}

#[test]
fn a_sound_clip_has_a_menu_that_mutes_splits_and_removes_it_from_the_keyboard() {
    let dir = std::env::temp_dir().join(format!("tooncraft-tcqol-menus-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("line.wav");
    let tone: Vec<f32> = (0..8000).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
    let bytes = craft_audio::encode(
        &craft_audio::AudioBuffer { sample_rate: 8000, channels: vec![tone] },
        &craft_audio::EncodeOptions::new(craft_audio::EncodeFormat::Wav),
    )
    .unwrap();
    std::fs::write(&wav, bytes).unwrap();
    let mut h = harness_with(Cli { demo: true, ..Default::default() }, Pane::Sound);
    assert!(h.state_mut().run(Command::AddSound { path: wav.to_string_lossy().into_owned(), offset: 0, track: 0 }));
    h.state_mut().frame = 3;
    h.run();
    h.run();
    assert_eq!(h.state().engine.project.sounds.len(), 1);
    open_menu(&mut h, By::new().role(egui::Role::CheckBox).label("Mute clip 1"));
    choose(&mut h, "Mute Clip");
    assert!(h.state().engine.project.sounds[0].muted);
    open_menu(&mut h, By::new().role(egui::Role::CheckBox).label("Mute clip 1"));
    choose(&mut h, "Split Clip Here");
    assert_eq!(h.state().engine.project.sounds.len(), 2, "cut in two at the current frame");
    open_menu(&mut h, By::new().role(egui::Role::CheckBox).label("Mute clip 2"));
    choose(&mut h, "Remove Clip");
    assert_eq!(h.state().engine.project.sounds.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_shot_row_has_the_shot_menu() {
    let mut h = harness_with(Cli { demo: true, ..Default::default() }, Pane::Shots);
    crate::shots_panel::new_shot(h.state_mut());
    h.run();
    h.run();
    assert_eq!(h.state().engine.project.shot_list().len(), 2);
    // the panel has its own Duplicate Shot button; the menu adds a second one while it is open
    let shown = |h: &Harness<'static, ToonApp>| h.query_all(By::new().label("Duplicate Shot")).count();
    assert_eq!(shown(&h), 1);
    // the menu opens from the keyboard on the shot being edited and on the other one
    for n in ["1. ", "2. "] {
        open_menu(&mut h, By::new().role(egui::Role::Button).label_contains(n));
        assert_eq!(shown(&h), 2, "the menu is open on shot {n}");
        h.key_press(Key::Escape);
        h.run();
        assert_eq!(shown(&h), 1, "Escape closes it");
    }
}

#[test]
fn the_workspace_menu_opens_from_the_keyboard() {
    let mut h = harness_with(Cli { demo: true, ..Default::default() }, Pane::Layers);
    assert!(h.query_by_label("Reset Workspace").is_none());
    open_menu(&mut h, By::new().role(egui::Role::RadioButton).label("Time workspace"));
    h.get(By::new().role(egui::Role::Button).label("Reset Workspace"));
    h.get_by_label("Save Workspace As…");
}
