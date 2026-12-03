//! UI tests for motion tracking in the Pegs panel: pick the point on the canvas, track it onto
//! a new peg from the keyboard.

use egui::Key;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use tooncraft_doc::{Cell, Project};
use tooncraft_raster::{RgbaImage, Surface};

use crate::app::ToonApp;
use crate::args::Cli;

/// A shot of 8 frames: a checkered blob moving (+4, +3) pixels a frame.
fn footage() -> Project {
    let (w, h) = (200u32, 150u32);
    let mut p = Project::new("Footage", w, h, 24, 8).unwrap();
    for f in 0..8u32 {
        let mut img = RgbaImage::transparent(w, h);
        let (ox, oy) = (40 + 4 * f, 50 + 3 * f);
        for y in 0..16u32 {
            for x in 0..16u32 {
                let v = if (x / 4 + y / 4) % 2 == 0 || (x < 3 && y < 3) { 10 } else { 220 };
                let i = (((oy + y) * w + ox + x) * 4) as usize;
                img.data[i..i + 4].copy_from_slice(&[v, v, v, 255]);
            }
        }
        let mut s = Surface::new(w, h).unwrap();
        s.load_image(&img).unwrap();
        let d = p.add_drawing(Some(s)).unwrap();
        p.layers[0].cells[f as usize] = Cell::Key(d);
    }
    p
}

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
    let s = h.state_mut();
    s.engine = tooncraft_engine::Engine::new(footage());
    s.workspace.raise(crate::dock::Pane::Pegs);
    h.run();
    h.run();
    h
}

#[test]
fn a_point_picked_on_the_canvas_is_tracked_onto_a_new_peg() {
    let mut h = harness();
    // arm the pick, then click the canvas
    h.get_by_label("Pick Point on Canvas").click();
    h.run();
    assert!(h.state().peg_ui.track_pick);
    let at = h.state().workspace.canvas_rect.center();
    h.hover_at(at);
    h.run();
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
    h.run();
    h.run();
    assert!(!h.state().peg_ui.track_pick, "the click was used up");
    assert!(h.state().peg_ui.track_point.is_some_and(|(x, y)| (x - 100.0).abs() < 60.0 && (y - 75.0).abs() < 60.0), "{:?}", h.state().peg_ui.track_point);
    assert!(h.state().engine.project.drawing_count() == 8 && h.state().engine.undo_len() == 0, "the click painted nothing");
    // track the blob's dark corner from the keyboard
    h.state_mut().peg_ui.track_point = Some((41.0, 51.0));
    h.run();
    h.get_by_label("Track Point").focus();
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
    let p = &h.state().engine.project;
    let peg = p.pegs.last().unwrap_or_else(|| panic!("no peg; status: {}", h.state().status));
    assert_eq!(peg.keys.len(), 8);
    let k = peg.keys[7];
    assert!((k.x - 28.0).abs() < 0.6 && (k.y - 21.0).abs() < 0.6, "{:?}", (k.x, k.y));
    assert_eq!(h.state().peg_ui.selected, Some(peg.id), "the new peg is selected");
}

#[test]
fn a_lost_point_says_where_and_picking_is_cancelled_with_escape() {
    let mut h = harness();
    let ctx = h.ctx.clone();
    // the command arms picking; Escape gives it up
    assert!(crate::commands::run(h.state_mut(), &ctx, "peg.pick_track_point"));
    assert!(h.state().peg_ui.track_pick);
    let at = h.state().workspace.canvas_rect.center();
    h.hover_at(at);
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().peg_ui.track_pick, "Escape cancels picking");
    // the blob leaves the picture after frame 4: tracked to there, then lost
    let s = h.state_mut();
    for f in 4..8usize {
        s.engine.project.layers[0].cells[f] = Cell::Blank;
    }
    s.peg_ui.track_point = Some((41.0, 51.0));
    assert!(crate::commands::run(s, &ctx, "peg.track_point"));
    h.run();
    let status = h.state().status.clone();
    assert!(status.contains("Tracked 4 frames") && status.contains("lost at frame 5"), "{status}");
}
