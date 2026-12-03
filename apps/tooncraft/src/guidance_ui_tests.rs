//! UI tests for the reference-guided polish: the vertical sheet, onion per step and reach, tool
//! flyouts, fill modes, brush presets, shortcut search and conflicts, the add-layer menu, in/out
//! and speed, key steps, Preferences, the Export dialog, layouts and the colour chips. Keys are
//! pressed as keys; the accessibility check is on.

use egui::{Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{By, Queryable};
use tooncraft_engine::Command;

use crate::app::{Tool, ToonApp};
use crate::args::Cli;

fn harness() -> Harness<'static, ToonApp> {
    let ctx = egui::Context::default();
    let app = ToonApp::with_context(&ctx, Cli::default()).without_autosave();
    let mut h = crate::framework::kittest().with_size(vec2(1700.0, 1050.0)).with_accessibility_check(true).with_max_steps(8).build_ui_state(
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

/// Drawing A on frames 1 to 3, B from frame 4.
fn two_drawings(h: &mut Harness<'static, ToonApp>) {
    let app = h.state_mut();
    assert!(app.run(Command::NewDrawing { layer: 0, frame: 0 }));
    assert!(app.run(Command::SetExposure { layer: 0, frame: 0, length: 3 }));
    assert!(app.run(Command::NewDrawing { layer: 0, frame: 3 }));
    h.run();
}

/// Click an item in the Timeline header's ⋯ menu (opened fresh each time), looking in its
/// Playback and Display submenus when it is not on the first level.
fn timeline_option(h: &mut Harness<'static, ToonApp>, label: &str) {
    h.get(By::new().role(egui::Role::Button).label("Timeline options")).click();
    h.run();
    for sub in ["", "Playback", "Display"] {
        if !sub.is_empty() {
            h.get_by_label(sub).click();
            h.run();
        }
        if h.query_by_label(label).is_some() {
            h.get_by_label(label).click();
            h.run();
            return;
        }
    }
    panic!("no item {label} in the Timeline options menu");
}

fn click(h: &mut Harness<'static, ToonApp>, label: &str) {
    h.get_by_label(label).click();
    h.run();
}

#[test]
fn the_vertical_sheet_runs_frames_down_and_layers_across() {
    let mut h = harness();
    two_drawings(&mut h);
    h.state_mut().run(Command::AddLayer { name: "Top".into(), index: Some(1) });
    h.state_mut().layer = 0;
    timeline_option(&mut h, "Vertical");
    assert!(h.state().tl.vertical);
    let name = h.state().engine.project.layers[0].name.clone();
    h.get(By::new().role(egui::Role::Cell).label_contains(&format!("{name}, frame 1:"))).click();
    h.run();
    assert!(h.ctx.memory(|m| m.has_focus(crate::timeline::grid_id())));
    h.key_press(Key::ArrowDown);
    h.run();
    assert_eq!(h.state().frame, 1, "down is the next frame");
    h.key_press(Key::ArrowRight);
    h.run();
    assert_eq!(h.state().layer, 1, "right is the layer above (the next column)");
    h.key_press(Key::ArrowLeft);
    h.run();
    assert_eq!(h.state().layer, 0);
    h.key_press(Key::Num5);
    h.run();
    assert_eq!(h.state().engine.project.layers[0].exposure_range(0), Some((0, 5)));
    // the cell menu works down the page too
    h.get(By::new().role(egui::Role::Cell).label_contains(&format!("{name}, frame 1:"))).click_secondary();
    h.run();
    h.get_by_label("Swap Drawing");
}

#[test]
fn onion_per_step_keys_only_and_reach() {
    let mut h = harness();
    two_drawings(&mut h);
    h.state_mut().workspace.raise(crate::dock::Pane::Onion);
    h.run();
    h.get(By::new().role(egui::Role::CheckBox).label("Opacity per step")).click();
    h.run();
    assert!(h.state().engine.project.onion.per_step);
    h.get(By::new().label("Before, step 1"));
    h.get(By::new().role(egui::Role::CheckBox).label("Key drawings only")).click();
    h.run();
    assert!(h.state().engine.project.onion.keys_only);
    // the ruler brackets set the reach: by frames, the number of frames
    {
        let app = h.state_mut();
        app.engine.project.onion.mode = tooncraft_doc::OnionMode::Frames;
        app.frame = 5;
        crate::timeline::set_onion_reach(app, true, 1);
        crate::timeline::set_onion_reach(app, false, 9);
        assert_eq!((app.engine.project.onion.before, app.engine.project.onion.after), (4, 3));
        crate::timeline::set_onion_reach(app, true, 0);
        crate::timeline::set_onion_reach(app, false, 999);
        assert_eq!(app.engine.project.onion.after as usize, tooncraft_doc::ONION_MAX_STEPS, "capped");
    }
    h.run();
    h.get(By::new().label("Onion skin reach before"));
}

#[test]
fn tool_groups_fill_modes_and_presets() {
    let mut h = harness();
    // the bucket's group holds the gradient
    h.get_by_label("Paint bucket (F)").click_secondary();
    h.run();
    h.get(By::new().label_contains("Gradient")).click();
    h.run();
    assert_eq!(h.state().tool, Tool::Gradient);
    h.get_by_label("Gradient (G)");
    // fill modes and gap presets
    h.key_press(Key::F);
    h.run();
    click(&mut h, "Empty Only");
    assert_eq!(h.state().fill.mode, tooncraft_raster::fill::FillMode::EmptyOnly);
    click(&mut h, "Large");
    assert_eq!(h.state().fill.gap, tooncraft_raster::fill::GAP_PRESETS[3]);
    // presets: a picker and Revert for the brush tools
    h.key_press(Key::N);
    h.run();
    h.state_mut().brushes[1].size = 77.0;
    h.get(By::new().role(egui::Role::ComboBox).label("Preset")).click();
    h.run();
    click(&mut h, "Revert");
    assert_eq!(h.state().brushes[1].size, tooncraft_brush::Brush::preset(tooncraft_brush::BrushKind::Ink).size);
}

#[test]
fn shortcut_search_and_the_conflict_warning() {
    let mut h = harness();
    // Help ▸ Keyboard Shortcuts
    let ctx = h.ctx.clone();
    assert!(crate::commands::run(h.state_mut(), &ctx, "help.shortcuts"));
    h.run();
    let rows = |h: &Harness<'static, ToonApp>, part: &str| {
        h.query_all(By::new().role(egui::Role::Row))
            .filter(|n| egui_kittest::kittest::NodeT::accesskit_node(n).label().is_some_and(|l| l.contains(part)))
            .count()
    };
    // search by name
    h.get_by_label("Search:").click();
    h.run();
    h.get_by_label("Search:").type_text("hand");
    h.run();
    h.run();
    assert!(rows(&h, "Hand") > 0, "the search finds the hand tool");
    assert_eq!(rows(&h, "Pencil"), 0, "the search hides the rest");
    // search by key: the chord pressed replaces the query
    h.get_by_label("Search by key").click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::ArrowLeft);
    h.run();
    h.run();
    assert!(rows(&h, "Previous drawing") > 0, "Ctrl+Left finds Previous drawing");
    assert_eq!(rows(&h, "Hand"), 0, "the key search replaced the name search");
    // a key another command has: the dialog says which before it moves it
    crate::keys::open(h.state_mut(), Some("tool.hand"));
    h.run();
    h.get_by_label("Replace H for Hand").click();
    h.run();
    h.key_press(Key::P);
    h.run();
    h.get_by_label_contains("is used by Pencil");
}

#[test]
fn add_layer_menu_and_a_reference_image() {
    let mut h = harness();
    h.state_mut().workspace.raise(crate::dock::Pane::Layers);
    h.run();
    click(&mut h, "Add Other");
    click(&mut h, "Drawing Layer");
    assert_eq!(h.state().engine.project.layers.len(), 2);
    let dir = std::env::temp_dir().join(format!("tooncraft-ref-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("ref.png");
    let img = tooncraft_raster::RgbaImage::filled(16, 16, [200, 100, 50, 255]);
    std::fs::write(&path, tooncraft_format::encode_png(&img).unwrap()).unwrap();
    assert!(h.state_mut().add_reference(&path.to_string_lossy()));
    let l = &h.state().engine.project.layers[0];
    assert_eq!(l.name, "Reference");
    assert!(l.locked && l.opacity < 1.0, "under the drawing, locked and faded");
    let len = h.state().engine.project.length();
    assert_eq!(l.exposure_range(0), Some((0, len)), "for the whole shot");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn in_out_speed_play_around_and_key_steps() {
    let mut h = harness();
    two_drawings(&mut h);
    h.state_mut().frame = 1;
    timeline_option(&mut h, "Set In");
    h.state_mut().frame = 4;
    timeline_option(&mut h, "Set Out");
    assert_eq!(h.state().tl.range, Some((1, 4)));
    assert_eq!(crate::timeline_extras::play_span(h.state()), (1, 5));
    h.get(By::new().role(egui::Role::ComboBox).label("Speed"));
    h.state_mut().frame = 6;
    click(&mut h, "Play Around");
    assert!(h.state().playback.playing);
    assert_eq!((h.state().playback.start, h.state().playback.end), (3, 10));
    h.state_mut().playback.stop();
    // key drawings: mark A and B, then step between them
    let (a, b) = {
        let p = &h.state().engine.project;
        (p.drawing_at(0, 0).unwrap(), p.drawing_at(0, 3).unwrap())
    };
    for d in [a, b] {
        h.state_mut().engine.project.marks.insert(d, tooncraft_doc::Mark::Key);
    }
    h.state_mut().frame = 0;
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::ArrowRight);
    h.run();
    assert_eq!(h.state().frame, 3);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::ArrowLeft);
    h.run();
    assert_eq!(h.state().frame, 0);
    // layers step with Ctrl+Up / Ctrl+Down
    h.state_mut().run(Command::AddLayer { name: "Top".into(), index: Some(1) });
    h.state_mut().layer = 0;
    h.key_press_modifiers(Modifiers::COMMAND, Key::ArrowUp);
    h.run();
    assert_eq!(h.state().layer, 1);
}

#[test]
fn preferences_tabs_restore_and_apply() {
    let mut h = harness();
    click(&mut h, "Edit");
    click(&mut h, "Preferences…");
    assert!(h.state().preferences.open);
    click(&mut h, "Sheet and timeline");
    h.get(By::new().role(egui::Role::CheckBox).label("Sheet down the page (layers as columns)")).click();
    h.run();
    assert!(h.state().tl.vertical, "applies at once");
    h.get(By::new().role(egui::Role::Button).label("General")).click();
    h.run();
    h.state_mut().preferences.prefs.undo_megabytes = 100;
    crate::preferences::apply_live(h.state_mut());
    assert_eq!(h.state().engine.undo_budget, 100 << 20);
    // Restore Defaults in the window puts the tab back, and that applies at once
    click(&mut h, "Restore Defaults");
    let d = crate::preferences::Prefs::default().undo_megabytes;
    assert_eq!(h.state().preferences.prefs.undo_megabytes, d);
    assert_eq!(h.state().engine.undo_budget, (d as u64) << 20);
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().preferences.open);
}

#[test]
fn the_export_dialog_offers_each_formats_options() {
    let mut h = harness();
    crate::export_dialog::open(h.state_mut(), "gif");
    h.run();
    h.get(By::new().role(egui::Role::CheckBox).label("Loop"));
    assert!(h.query_by_label("Digits in frame numbers").is_none(), "GIF has no frame numbers");
    h.get(By::new().role(egui::Role::ComboBox).label("Size"));
    {
        let app = h.state_mut();
        let d = app.export_dialog.as_mut().unwrap();
        d.range = crate::export_dialog::Range::Custom;
        d.from = 2;
        d.to = 4;
        d.scale = 2;
        d.loop_forever = false;
    }
    h.run();
    let o = h.state().export_dialog.as_ref().unwrap().options(h.state());
    assert_eq!((o.start, o.end, o.scale, o.loop_forever), (1, 4, 2, false));
    click(&mut h, "Cancel");
    assert!(h.state().export_dialog.is_none());
    // the choices come back for the same shot; a PNG sequence offers digits
    crate::export_dialog::open(h.state_mut(), "png");
    h.run();
    assert_eq!(h.state().export_dialog.as_ref().unwrap().scale, 2, "remembered");
    h.get_by_label("Digits in frame numbers");
    // a format that cannot be resized ignores the size
    h.state_mut().export_dialog.as_mut().unwrap().kind = "psd-frames";
    let o = h.state().export_dialog.as_ref().unwrap().options(h.state());
    assert_eq!(o.scale, 1);
    // hostile custom range: clamped into the shot
    {
        let app = h.state_mut();
        let d = app.export_dialog.as_mut().unwrap();
        d.from = 0;
        d.to = 99_999;
    }
    let o = h.state().export_dialog.as_ref().unwrap().options(h.state());
    assert!(o.start < o.end && o.end <= h.state().engine.project.length());
}

#[test]
fn the_sheet_and_frames_print_to_pdf_on_the_chosen_paper() {
    let mut h = harness();
    crate::export_dialog::open(h.state_mut(), "frames-pdf");
    h.run();
    h.get(By::new().role(egui::Role::ComboBox).label("Paper"));
    h.get(By::new().role(egui::Role::ComboBox).label("Frames per page"));
    assert!(h.query_by_label("Include the paper").is_none(), "printing is always on paper");
    click(&mut h, "Cancel");
    crate::export_dialog::open(h.state_mut(), "sheet-pdf");
    h.run();
    h.get(By::new().role(egui::Role::ComboBox).label("Paper"));
    assert!(h.query_by_label("Frames per page").is_none(), "the sheet has no frames per page");
    click(&mut h, "Cancel");
    // what the Export button writes
    let app = h.state_mut();
    app.print = (tooncraft_interop::sheet_pdf::Paper::Letter, 2);
    assert!(app.sheet_pdf(tooncraft_interop::sheet_pdf::Paper::A4).unwrap().starts_with(b"%PDF-"));
    assert!(app.frames_pdf(0, 2).unwrap().starts_with(b"%PDF-"));
    assert!(app.frames_pdf(0, 99_999).is_err(), "past the end of the shot");
}

#[test]
fn the_layered_exr_export_takes_a_range_a_size_and_digits() {
    let mut h = harness();
    crate::export_dialog::open(h.state_mut(), "exr-layers");
    h.run();
    h.get(By::new().role(egui::Role::ComboBox).label("Format"));
    assert_eq!(h.state().export_dialog.as_ref().unwrap().kind, "exr-layers");
    assert!(crate::export_dialog::formats().iter().any(|(k, n)| *k == "exr-layers" && n == "Layered OpenEXR Sequence"));
    h.get(By::new().role(egui::Role::ComboBox).label("Size"));
    h.get_by_label("Digits in frame numbers");
    click(&mut h, "Cancel");
    assert!(h.state().export_dialog.is_none());
}

#[test]
fn layouts_and_colour_chips() {
    let mut h = harness();
    click(&mut h, "Window");
    click(&mut h, "Workspace");
    click(&mut h, "Sheet");
    assert!(h.state().tl.vertical);
    h.state_mut().workspace.raise(crate::dock::Pane::Colour);
    h.run();
    h.state_mut().color = [10, 20, 30, 255];
    h.run();
    h.state_mut().color = [200, 100, 0, 255];
    h.run();
    h.run();
    h.get(By::new().role(egui::Role::Button).label("Previous colour #0A141E")).click();
    h.run();
    assert_eq!(h.state().color, [10, 20, 30, 255]);
}

#[test]
fn brush_colour_jitter_spray_and_blend_modes_are_in_the_editor() {
    let mut h = harness();
    h.key_press(Key::N);
    h.run();
    h.state_mut().workspace.raise(crate::dock::Pane::Brush);
    h.run();
    for header in ["Jitter", "Colour jitter"] {
        h.get_by_label(header).scroll_to_me();
        h.run();
        h.get_by_label(header).click();
        h.run();
    }
    h.get(By::new().role(egui::Role::Slider).label("Hue jitter"));
    h.get(By::new().role(egui::Role::Slider).label("Dabs per step"));
    h.get(By::new().role(egui::Role::CheckBox).label("Once per stroke")).click();
    h.run();
    assert!(h.state().brushes[1].jitter.per_stroke);
    assert_eq!(crate::layer_ops::compose_name(tooncraft_brush::Compose::Multiply), "Multiply");
}

#[test]
fn effect_looks_saved_stacks_and_the_new_effects() {
    let mut h = harness();
    h.state_mut().workspace.raise(crate::dock::Pane::Effects);
    h.run();
    h.run();
    h.get(By::new().role(egui::Role::ComboBox).label("Add a look")).click();
    h.run();
    h.get_by_label("Film").click();
    h.run();
    assert_eq!(h.state().engine.project.layers[0].effects.len(), 3, "the look's three effects");
    assert_eq!(h.state().engine.undo_label(), Some("Add effects"));
    // save the stack and add it again from the file
    let dir = std::env::temp_dir().join(format!("tooncraft-fx-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("look.toonfx");
    let stack = h.state().engine.project.layers[0].effects.clone();
    crate::effects_panel::save_stack(h.state_mut(), &stack, &f);
    crate::effects_panel::open_stack(h.state_mut(), 0, &f);
    assert_eq!(h.state().engine.project.layers[0].effects.len(), 6);
    std::fs::write(dir.join("bad.toonfx"), b"{").unwrap();
    crate::effects_panel::open_stack(h.state_mut(), 0, &dir.join("bad.toonfx"));
    assert_eq!(h.state().engine.project.layers[0].effects.len(), 6, "a bad file adds nothing");
    let _ = std::fs::remove_dir_all(&dir);
    // every new kind has a name and renders without trouble
    for k in tooncraft_fx::EffectKind::catalogue(320, 200) {
        assert!(!crate::effects_panel::effect_name(&k).is_empty());
    }
    h.state_mut().engine.project.layers[0].effects.clear();
    h.state_mut().run(tooncraft_engine::Command::AddEffect {
        layer: 0,
        effect: tooncraft_fx::Effect::new(tooncraft_fx::EffectKind::Ripple { x: 10.0, y: 10.0, amplitude: 3.0, wavelength: 20.0, speed: 0.1 }),
        index: None,
    });
    h.run();
    h.get_by_label("Wavelength");
}

#[test]
fn find_command_runs_what_it_finds() {
    let mut h = harness();
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
    h.run();
    assert!(h.state().find.open);
    h.get(By::new().role(egui::Role::TextInput).label("Command")).type_text("hand");
    h.run();
    assert_eq!(crate::command_search::matches(h.state(), "hand").len(), 1);
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert!(!h.state().find.open);
    assert_eq!(h.state().tool, Tool::Hand);
    // a search by key finds the command bound to it
    assert!(crate::command_search::matches(h.state(), "ctrl+shift+i").iter().any(|(id, _, _)| *id == "select.invert"));
}

#[test]
fn flipping_between_chosen_frames_from_the_keyboard() {
    let mut h = harness();
    let ca = Modifiers::COMMAND | Modifiers::ALT;
    for f in [2, 7, 4] {
        h.state_mut().frame = f;
        h.key_press_modifiers(ca, Key::Enter);
        h.run();
    }
    assert_eq!(h.state().flip, vec![2, 4, 7], "kept in shot order");
    h.state_mut().frame = 0;
    for want in [2, 4, 7, 2] {
        h.key_press_modifiers(ca, Key::ArrowRight);
        h.run();
        assert_eq!(h.state().frame, want);
    }
    h.key_press_modifiers(ca, Key::ArrowLeft);
    h.run();
    assert_eq!(h.state().frame, 7, "round and round");
    // taking a frame out
    h.key_press_modifiers(ca, Key::Enter);
    h.run();
    assert_eq!(h.state().flip, vec![2, 4]);
}

#[test]
fn a_layer_can_have_its_own_onion_settings() {
    let mut h = harness();
    h.state_mut().workspace.raise(crate::dock::Pane::Onion);
    h.run();
    let name = h.state().engine.project.layers[0].name.clone();
    h.get(By::new().role(egui::Role::CheckBox).label(&format!("Own settings for {name}"))).click();
    h.run();
    assert!(h.state().engine.project.layers[0].onion.is_some());
    h.get(By::new().role(egui::Role::CheckBox).label("Outlines only")).click();
    h.run();
    assert!(h.state().engine.project.layers[0].onion.is_some_and(|o| o.outline), "the layer's own settings changed");
    assert!(!h.state().engine.project.onion.outline, "the shot's did not");
}

#[test]
fn launch_options_open_windows_layouts_and_tools() {
    for (cli, check) in [
        (Cli { open: Some("preferences".into()), ..Cli::default() }, &(|a: &ToonApp| a.preferences.open) as &dyn Fn(&ToonApp) -> bool),
        (Cli { open: Some("pen".into()), ..Cli::default() }, &(|a: &ToonApp| a.preferences.open && a.preferences.tab == crate::preferences::Tab::Pen)),
        (Cli { open: Some("export".into()), ..Cli::default() }, &|a: &ToonApp| a.export_dialog.is_some()),
        (Cli { open: Some("find".into()), ..Cli::default() }, &|a: &ToonApp| a.find.open),
        (Cli { open: Some("new-shot".into()), ..Cli::default() }, &|a: &ToonApp| a.new_shot.is_some()),
        (Cli { layout: Some("sheet".into()), ..Cli::default() }, &|a: &ToonApp| a.tl.vertical),
        (Cli { vertical: true, ..Cli::default() }, &|a: &ToonApp| a.tl.vertical),
        (Cli { tool: Some("gradient".into()), ..Cli::default() }, &|a: &ToonApp| a.tool == Tool::Gradient),
    ] {
        let ctx = egui::Context::default();
        let app = ToonApp::with_context(&ctx, cli.clone()).without_autosave();
        assert!(check(&app), "{cli:?}");
    }
}

fn type_number(h: &mut Harness<'static, ToonApp>, label: &str, text: &str) {
    h.get(By::new().label(label).role(egui::Role::SpinButton)).click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.run();
    h.get(By::new().label(label).role(egui::Role::SpinButton)).type_text(text);
    h.run();
    h.key_press(Key::Enter);
    h.run();
}

#[test]
fn the_timeline_header_goes_to_a_typed_frame_sets_the_play_range_and_the_top_bar_picks_a_workspace() {
    let mut h = harness();
    type_number(&mut h, "Frame", "12");
    assert_eq!(h.state().frame, 11);
    type_number(&mut h, "In", "5");
    type_number(&mut h, "Out", "9");
    assert_eq!(h.state().tl.range, Some((4, 8)));
    assert_eq!(crate::timeline_extras::play_span(h.state()), (4, 9));
    h.get(By::new().role(egui::Role::RadioButton).label("Sheet workspace")).click();
    h.run();
    assert!(h.state().tl.vertical);
    h.get(By::new().role(egui::Role::Button).label("Undo step"));
    // the status line shows the canvas pixel under the pointer
    let c = h.get(By::new().role(egui::Role::Canvas).label_contains("Canvas")).rect().center();
    h.hover_at(c);
    h.run();
    assert!(h.state().pointer.is_some());
}

#[test]
fn the_import_window_offers_layers_hold_and_placement() {
    let mut h = harness();
    let dir = std::env::temp_dir().join(format!("tooncraft-import-ui-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut paths = Vec::new();
    for name in ["walk_01.png", "walk_02.png", "run_01.png"] {
        let img = tooncraft_raster::RgbaImage::filled(8, 8, [0, 0, 0, 255]);
        let p = dir.join(name);
        std::fs::write(&p, tooncraft_format::encode_png(&img).unwrap()).unwrap();
        paths.push(p.to_string_lossy().into_owned());
    }
    h.state_mut().import_dialog = Some(crate::import_dialog::Dialog::new(paths));
    h.run();
    h.get(By::new().role(egui::Role::RadioButton).label("One layer per file name")).click();
    h.run();
    h.get(By::new().role(egui::Role::ComboBox).label("Placement"));
    h.get(By::new().role(egui::Role::Button).label("Import")).click();
    h.run();
    assert!(h.state().import_dialog.is_none());
    let names: Vec<String> = h.state().engine.project.layers.iter().map(|l| l.name.clone()).collect();
    assert!(names.contains(&"walk".to_string()) && names.contains(&"run".to_string()), "{names:?}");
    assert_eq!(h.state().engine.undo_label(), Some("Import images"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn new_shot_offers_size_and_rate_presets() {
    let mut h = harness();
    h.state_mut().new_shot = Some(h.state().new_shot_defaults());
    h.run();
    h.get(By::new().role(egui::Role::ComboBox).label("Size preset")).click();
    h.run();
    h.get(By::new().label_contains("Cinema 4K, 24 fps")).click();
    h.run();
    let n = h.state().new_shot.clone().expect("still open");
    assert_eq!((n.width, n.height, n.fps), (4096, 2160, 24));
    h.get(By::new().role(egui::Role::Button).label("Save as Preset"));
}

#[test]
fn the_video_window_imports_a_movie_to_trace_over() {
    struct Gone(std::path::PathBuf);
    impl Drop for Gone {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let dir = std::env::temp_dir().join(format!("tooncraft-video-ui-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let _gone = Gone(dir.clone());
    // a 4-frame movie of the demo shot
    let demo = tooncraft_engine::demo::demo(160, 120).unwrap();
    let movie = dir.join("ball.mp4");
    let mut o = tooncraft_engine::export::ExportOptions::whole(&demo.project);
    o.end = 4;
    tooncraft_engine::export::mp4(&demo.project, &movie, o, |_| {}).unwrap();
    let mut h = harness();
    h.state_mut().video_dialog = Some(crate::video_dialog::Dialog::new(None));
    h.run();
    // nothing chosen yet: Import is not offered
    assert!(egui_kittest::kittest::NodeT::accesskit_node(&h.get(By::new().role(egui::Role::Button).label("Import"))).is_disabled());
    h.state_mut().video_dialog = Some(crate::video_dialog::Dialog::new(Some(movie.to_string_lossy().into_owned())));
    h.run();
    h.get(By::new().label_contains("160×120"));
    h.get(By::new().role(egui::Role::CheckBox).label("Lengthen the shot to fit the video"));
    h.get(By::new().role(egui::Role::SpinButton).label("Take every"));
    h.get(By::new().role(egui::Role::Button).label("Import")).click();
    h.run();
    assert!(h.state().video_dialog.is_none());
    let p = &h.state().engine.project;
    assert_eq!(p.layers[0].name, "ball");
    assert!(p.layers[0].locked);
    assert_eq!(h.state().engine.undo_label(), Some("Import video"));
    assert_eq!(h.state().layer, 0);
}
