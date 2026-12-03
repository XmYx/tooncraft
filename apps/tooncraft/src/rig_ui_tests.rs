//! UI tests for the rigging tool: B chooses it, Fit to Drawing lays a bone chain over the
//! drawing, dragging a joint in Pose mode keys it at this frame and bends the picture, clicking
//! in Build mode drops the points of a new deformer and Enter makes it, and the chosen point and
//! the deformer are reached from the keyboard. The accessibility check is on.

use egui::{Key, Pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{By, Queryable};
use tooncraft_doc::deform::DeformKind;
use tooncraft_engine::Command;
use tooncraft_vector::VPoint;

use crate::app::{Tool, ToonApp};
use crate::args::Cli;
use crate::rig_tool::Mode;

fn harness() -> Harness<'static, ToonApp> {
    let ctx = egui::Context::default();
    let app = ToonApp::with_context(&ctx, Cli::default()).without_autosave();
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

/// A harness with a thick horizontal bar from x 200 to 800 at y 300 on the current drawing.
fn with_bar() -> Harness<'static, ToonApp> {
    let mut h = harness();
    let (layer, frame) = (h.state().layer, h.state().frame);
    let points = vec![VPoint::new(200.0, 300.0, 16.0), VPoint::new(800.0, 300.0, 16.0)];
    let c: Command =
        serde_json::from_value(serde_json::json!({"cmd":"vector_stroke","layer":layer,"frame":frame,"color":[0,0,0,255],"points":points,"tolerance":0.0}))
            .unwrap();
    assert!(h.state_mut().run(Command::SetLayerVector { layer, vector: true }));
    assert!(h.state_mut().run(c));
    h.run();
    h
}

fn screen(h: &Harness<'static, ToonApp>, x: f32, y: f32) -> Pos2 {
    let rect = h.get(By::new().role(egui::Role::Canvas).label_contains("Canvas")).rect();
    let app = h.state();
    let size = vec2(app.engine.project.width() as f32, app.engine.project.height() as f32);
    app.view.to_screen(rect, size, egui::pos2(x, y))
}

fn drag(h: &mut Harness<'static, ToonApp>, from: (f32, f32), to: (f32, f32)) {
    let (a, b) = (screen(h, from.0, from.1), screen(h, to.0, to.1));
    h.hover_at(a);
    h.run();
    h.drag_at(a);
    h.run();
    for k in 1..=6 {
        h.hover_at(a + (b - a) * (k as f32 / 6.0));
        h.run();
    }
    h.drop_at(b);
    h.run();
}

fn click(h: &mut Harness<'static, ToonApp>, x: f32, y: f32) {
    let at = screen(h, x, y);
    h.hover_at(at);
    h.run();
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
    h.run();
}

/// Press a button from the keyboard: focus it, then Enter.
fn press(h: &mut Harness<'static, ToonApp>, label: &str) {
    let b = By::new().role(egui::Role::Button).label(label);
    h.get(b.clone()).scroll_to_me();
    h.run();
    h.get(b).focus();
    h.run();
    h.key_press(Key::Enter);
    h.run();
}

fn ink_at(h: &Harness<'static, ToonApp>, x: u32, y: u32) -> bool {
    let p = &h.state().engine.project;
    let img = tooncraft_doc::render::render_frame(p, h.state().frame, tooncraft_doc::RenderOptions { paper: false, ..Default::default() });
    img.pixel(x, y)[3] > 128
}

#[test]
fn fit_to_drawing_then_a_joint_drag_bends_the_drawing_as_one_step() {
    let mut h = with_bar();
    h.key_press(Key::B);
    h.run();
    assert_eq!(h.state().tool, Tool::Rig);
    h.get(By::new().role(egui::Role::Button).label("Build")).click();
    h.run();
    assert_eq!(h.state().aids.rig.mode, Mode::Build);
    let undo = h.state().engine.undo_len();
    press(&mut h, "Fit to Drawing");
    let layer = h.state().layer;
    let d = h.state().engine.project.layers[layer].deformers.first().cloned().expect("a bone chain");
    assert_eq!((d.kind, d.rest.len()), (DeformKind::Bone, 3));
    assert_eq!(h.state().engine.undo_len(), undo + 1);
    // pose: drag the end joint straight down from the middle joint
    h.get(By::new().role(egui::Role::Button).label("Pose")).click();
    h.run();
    let (mid, end) = (d.rest[1], d.rest[2]);
    assert!((end.0 - 808.0).abs() < 2.0 && (d.rest[0].0 - 192.0).abs() < 2.0, "fitted to the bar {:?}", d.rest);
    assert!(ink_at(&h, (end.0 - 20.0) as u32, end.1 as u32), "straight before");
    drag(&mut h, end, (mid.0, mid.1 + (end.0 - mid.0)));
    assert_eq!(h.state().engine.undo_len(), undo + 2, "one step for the pose");
    let d = &h.state().engine.project.layers[layer].deformers[0];
    assert_eq!(d.keys.len(), 1, "keyed at this frame");
    assert!(!ink_at(&h, (end.0 - 20.0) as u32, end.1 as u32), "the forearm left");
    assert!(ink_at(&h, mid.0 as u32, (mid.1 + 0.6 * (end.0 - mid.0)) as u32), "and hangs down");
    // the drawing's pixels are not touched; undo straightens it
    h.state_mut().engine.undo().unwrap();
    h.run();
    assert!(ink_at(&h, (end.0 - 20.0) as u32, end.1 as u32));
}

#[test]
fn clicked_points_become_a_deformer_with_enter_and_escape_drops_them() {
    let mut h = with_bar();
    h.state_mut().tool = Tool::Rig;
    h.state_mut().aids.rig.mode = Mode::Build;
    h.run();
    for x in [250.0, 500.0, 750.0] {
        click(&mut h, x, 300.0);
    }
    assert_eq!(h.state().aids.rig.pending.len(), 3);
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().aids.rig.pending.is_empty(), "Escape drops the points");
    for x in [250.0, 500.0] {
        click(&mut h, x, 300.0);
    }
    h.key_press(Key::Enter);
    h.run();
    let layer = h.state().layer;
    let ds = &h.state().engine.project.layers[layer].deformers;
    assert_eq!(ds.len(), 1);
    assert!((ds[0].rest[0].0 - 250.0).abs() < 2.0 && (ds[0].rest[1].0 - 500.0).abs() < 2.0, "{:?}", ds[0].rest);
    // one point is no envelope: refused with the reason in the status bar, nothing added
    h.state_mut().aids.rig.kind = DeformKind::Envelope;
    click(&mut h, 600.0, 200.0);
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().engine.project.layers[layer].deformers.len(), 1);
    assert!(h.state().status.contains("Envelope"), "{}", h.state().status);
}

#[test]
fn the_chosen_point_and_the_deformer_are_reached_from_the_keyboard() {
    let mut h = with_bar();
    h.state_mut().tool = Tool::Rig;
    h.state_mut().aids.rig.mode = Mode::Build;
    h.run();
    press(&mut h, "Fit to Drawing");
    press(&mut h, "Next Point");
    assert_eq!(h.state().aids.rig.point, Some(0));
    press(&mut h, "Previous Point");
    assert_eq!(h.state().aids.rig.point, Some(2));
    h.get(By::new().role(egui::Role::SpinButton).label("Point X"));
    h.get(By::new().role(egui::Role::SpinButton).label("Reach"));
    let undo = h.state().engine.undo_len();
    press(&mut h, "Delete Deformer");
    let layer = h.state().layer;
    assert!(h.state().engine.project.layers[layer].deformers.is_empty());
    assert_eq!(h.state().engine.undo_len(), undo + 1);
    // no deformer and Pose mode: the hint says what to do
    h.get(By::new().role(egui::Role::Button).label("Pose")).click();
    h.run();
    h.get(By::new().label_contains("lay one out in Build mode"));
}

#[test]
fn the_canvas_shows_the_bend_not_the_straight_drawing() {
    let mut h = with_bar();
    h.state_mut().tool = Tool::Rig;
    h.state_mut().aids.rig.mode = Mode::Build;
    h.run();
    press(&mut h, "Fit to Drawing");
    let layer = h.state().layer;
    let d = h.state().engine.project.layers[layer].deformers[0].clone();
    let (mid, end) = (d.rest[1], d.rest[2]);
    let frame = h.state().frame;
    let posed = vec![d.rest[0], mid, (mid.0, mid.1 + (end.0 - mid.0))];
    assert!(h.state_mut().run(Command::SetDeformerKey { layer, index: 0, frame, points: posed, ease: Default::default() }));
    h.run();
    h.run();
    // what the canvas drew this frame: the layer's bent picture, tile by tile
    let app = h.state();
    let p = &app.engine.project;
    let plain = p.drawing_at(layer, frame).unwrap();
    let bent = p.shown_drawing(layer, frame).unwrap();
    let bent_tiles: std::collections::BTreeSet<u32> = bent.tiles().map(|(i, _)| i).collect();
    let drawn: std::collections::BTreeSet<u32> = app.textures.drawn.iter().filter(|(id, _)| *id != plain && id.0 > u64::MAX / 4).map(|(_, i)| *i).collect();
    assert!(!app.textures.drawn.iter().any(|(id, _)| *id == plain), "the straight drawing is not drawn");
    let low = bent.tile_index(mid.0 as u32 / tooncraft_raster::TILE, (mid.1 + 0.6 * (end.0 - mid.0)) as u32 / tooncraft_raster::TILE).unwrap();
    assert!(bent_tiles.contains(&low) && drawn.contains(&low), "the tile the forearm hangs into is drawn");
    assert!(drawn.is_subset(&bent_tiles) && !drawn.is_empty());
}
