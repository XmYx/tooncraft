//! UI tests for the free 3D camera: the Camera panel's 3D turn fields from the keyboard, and the
//! second view's Space look (orbit by keys and by drag, the picture rendered off the UI thread,
//! Film from Here as one undo step). The accessibility check is on.

use egui::{Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{By, Queryable};

use crate::app::ToonApp;
use crate::args::Cli;
use crate::dock::Pane;
use crate::views::{Look, Orbit};

fn harness(size: egui::Vec2) -> Harness<'static, ToonApp> {
    let ctx = egui::Context::default();
    let app = ToonApp::with_context(&ctx, Cli::default()).without_autosave();
    let mut h = crate::framework::kittest().with_size(size).with_accessibility_check(true).with_max_steps(8).build_ui_state(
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

fn press(h: &mut Harness<'static, ToonApp>, key: Key) {
    h.key_press_modifiers(Modifiers::NONE, key);
    h.run();
}

#[test]
fn the_camera_panel_keys_a_turn_from_the_keyboard() {
    let mut h = harness(vec2(1500.0, 1100.0));
    h.state_mut().workspace.raise(Pane::Camera);
    h.run();
    h.run();
    let undo = h.state().engine.undo_len();
    h.get_by_label("Pan").focus();
    h.run();
    for _ in 0..8 {
        press(&mut h, Key::ArrowUp);
    }
    press(&mut h, Key::Enter);
    let cam = &h.state().engine.project.camera;
    assert!(cam.enabled, "keying a turn switches the camera on");
    let pan = cam.turn_at(0).pan;
    assert!(pan > 0.5, "the pan went up: {pan}");
    assert!(h.state().engine.undo_len() > undo);
    // the canvas draws the turned camera's frame, and the key goes again from the panel
    h.get(By::new().role(egui::Role::Button).label("Remove Turn Key")).focus();
    h.run();
    press(&mut h, Key::Enter);
    assert!(h.state().engine.project.camera.turns.is_empty());
}

#[test]
fn the_space_look_orbits_shows_the_scene_and_films_from_here() {
    let mut h = harness(vec2(1600.0, 1000.0));
    h.state_mut().view2.look = Look::Space;
    h.state_mut().workspace.raise(Pane::SecondView);
    h.run();
    h.run();
    let start = h.state().view2.orbit;
    assert_eq!(start, Orbit::default());
    // the keys orbit while the view has the focus, without stepping frames
    let frame = h.state().frame;
    h.get(By::new().role(egui::Role::Canvas).label_contains("Space look")).focus();
    h.run();
    press(&mut h, Key::ArrowLeft);
    press(&mut h, Key::ArrowDown);
    press(&mut h, Key::Plus);
    let o = h.state().view2.orbit;
    assert!((o.pan - start.pan - 5.0).abs() < 1e-3 && (o.tilt - start.tilt - 5.0).abs() < 1e-3 && o.distance < start.distance, "{o:?}");
    assert_eq!(h.state().frame, frame, "the arrows belong to the view");
    // a drag orbits too
    let r = h.state().view2.rect;
    h.drag_at(r.center());
    h.run();
    for i in 1..=4 {
        h.hover_at(r.center() + vec2(-20.0 * i as f32, 0.0));
        h.run();
    }
    h.drop_at(r.center() + vec2(-80.0, 0.0));
    h.run();
    assert!(h.state().view2.orbit.pan > o.pan + 10.0, "{:?}", h.state().view2.orbit);
    // Reset View goes back to the starting view
    h.get(By::new().role(egui::Role::Button).label("Reset View")).focus();
    h.run();
    press(&mut h, Key::Enter);
    assert_eq!(h.state().view2.orbit, Orbit::default());
    // the picture arrives from the render thread
    let mut shown = false;
    for _ in 0..400 {
        h.run();
        if h.state().view2.space_shown() {
            shown = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(shown, "the space picture arrived");
    // Film from Here keys the camera where the view stands, as one undo step
    let undo = h.state().engine.undo_len();
    let (w, h2) = (h.state().engine.project.width(), h.state().engine.project.height());
    let want = crate::views::space_view(h.state(), (w, h2)).eye;
    h.get(By::new().role(egui::Role::Button).label("Film from Here")).focus();
    h.run();
    press(&mut h, Key::Enter);
    assert_eq!(h.state().engine.undo_len(), undo + 1);
    let p = &h.state().engine.project;
    let turn = p.camera.turn_at(0);
    assert!((turn.pan - Orbit::default().pan).abs() < 1e-3 && (turn.tilt - Orbit::default().tilt).abs() < 1e-3);
    let eye = p.camera.view3d(0, w, h2).eye;
    assert!((0..3).all(|i| (eye[i] - want[i]).abs() < 0.5), "{eye:?} {want:?}");
    // from behind the drawing plane the camera cannot stand there: nothing changes
    h.state_mut().view2.orbit = Orbit { pan: 180.0, ..Orbit::default() };
    let undo = h.state().engine.undo_len();
    crate::views::film_from_here(h.state_mut());
    assert_eq!(h.state().engine.undo_len(), undo);
}

#[test]
fn the_camera_panel_focuses_on_the_current_layer() {
    let mut h = harness(vec2(1500.0, 1400.0));
    let layer = h.state().layer;
    h.state_mut().run(tooncraft_engine::Command::SetLayerDepth { layer, depth: 1.5 });
    h.state_mut().workspace.raise(Pane::Camera);
    h.run();
    h.run();
    let undo = h.state().engine.undo_len();
    h.get(By::new().role(egui::Role::Button).label("Focus on Current Layer")).focus();
    h.run();
    press(&mut h, Key::Enter);
    assert_eq!(h.state().engine.undo_len(), undo + 1);
    let f = h.state().engine.project.camera.focus_at(0).unwrap();
    assert_eq!(f.depth, 1.5);
    assert!(f.blur > 0.0, "a starting blur so the focus shows");
    // the blur is typed from the keyboard
    h.get_by_label("Blur").focus();
    h.run();
    for _ in 0..10 {
        press(&mut h, Key::ArrowUp);
    }
    press(&mut h, Key::Enter);
    assert!(h.state().engine.project.camera.focus_at(0).unwrap().blur > f.blur);
    h.get(By::new().role(egui::Role::Button).label("Remove Focus Key")).focus();
    h.run();
    press(&mut h, Key::Enter);
    assert!(h.state().engine.project.camera.focus.is_empty());
}

#[test]
fn the_3d_camera_commands_run_from_the_command_registry() {
    let mut h = harness(vec2(1500.0, 1000.0));
    let ctx = h.ctx.clone();
    // Set Camera Turn Key keys the turn as it is (straight) at this frame
    crate::commands::run(h.state_mut(), &ctx, "camera.set_turn_key");
    assert_eq!(h.state().engine.project.camera.turns.len(), 1);
    // Film from Here and Reset Space View
    h.state_mut().view2.orbit = Orbit { pan: 10.0, tilt: -5.0, distance: 2.0 };
    let undo = h.state().engine.undo_len();
    crate::commands::run(h.state_mut(), &ctx, "view.space_film");
    assert_eq!(h.state().engine.undo_len(), undo + 1);
    assert!((h.state().engine.project.camera.turn_at(0).pan - 10.0).abs() < 1e-3);
    crate::commands::run(h.state_mut(), &ctx, "view.space_reset");
    assert_eq!(h.state().view2.orbit, Orbit::default());
}

#[test]
fn dragging_a_turn_field_is_one_undo_step() {
    let mut h = harness(vec2(1500.0, 1100.0));
    h.state_mut().workspace.raise(Pane::Camera);
    h.run();
    h.run();
    let undo = h.state().engine.undo_len();
    // the 3D turn section is below the fold of this window: bring the field into the panel
    h.get_by_label("Pan").scroll_to_me();
    h.run();
    let at = h.get_by_label("Pan").rect().center();
    h.drag_at(at);
    h.run();
    for i in 1..=8 {
        h.hover_at(at + vec2(6.0 * i as f32, 0.0));
        h.run();
    }
    assert_eq!(h.state().engine.undo_len(), undo, "nothing is committed while the drag goes on");
    h.drop_at(at + vec2(48.0, 0.0));
    h.run();
    h.run();
    assert_eq!(h.state().engine.undo_len(), undo + 1, "one step for the whole drag");
    assert!(h.state().engine.project.camera.turn_at(0).pan > 1.0);
}
