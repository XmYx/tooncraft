//! UI tests for the Curves panel: dragging keys, the keyboard, eases on many keys.

use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{By, Queryable};
use tooncraft_doc::{Channel, Ease, PegId};
use tooncraft_engine::Command;

use crate::app::ToonApp;
use crate::args::Cli;
use crate::dock::Pane;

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
    s.run(Command::AddPeg { name: "Arm".into(), parent: None });
    for (frame, x) in [(0, 0.0), (10, 50.0), (20, 20.0)] {
        s.run(Command::SetPegKey { peg: PegId(1), frame, x, y: 0.0, angle: 0.0, scale_x: 1.0, scale_y: 1.0, skew: 0.0, ease: Ease::Linear });
    }
    s.workspace.raise(Pane::Curves);
    h.run();
    h.run();
    h
}

fn keys(h: &Harness<'static, ToonApp>) -> Vec<(u32, f32)> {
    h.state().engine.project.peg(PegId(1)).map(|p| p.keys.iter().map(|k| (k.frame, k.x)).collect()).unwrap_or_default()
}

fn press(h: &mut Harness<'static, ToonApp>, m: Modifiers, k: Key) {
    h.key_press_modifiers(m, k);
    h.run();
}

#[test]
fn dragging_a_key_is_one_undo_step_and_escape_cancels_it() {
    let mut h = harness();
    h.get(By::new().role(egui::Role::Slider).label_contains("Move X curve"));
    let (ppf, ppv) = h.state().curve_ui.scale().unwrap();
    let at = h.state().curve_ui.screen_pos(10, 50.0).unwrap();
    let to = at + egui::vec2(3.0 * ppf, -5.0 * ppv);
    let depth = h.state().engine.undo_len();
    h.drag_at(at);
    h.run();
    h.hover_at(at + egui::vec2(ppf, 0.0));
    h.run();
    h.hover_at(to);
    h.run();
    assert_eq!(keys(&h)[1], (10, 50.0), "nothing changes while dragging");
    h.drop_at(to);
    h.run();
    h.run();
    let k = keys(&h);
    assert_eq!(k[1].0, 13, "{k:?}");
    assert!((k[1].1 - 55.0).abs() < 0.2, "{k:?}");
    assert_eq!(h.state().engine.undo_len(), depth + 1, "one undo step for the drag");
    assert_eq!(h.state().engine.undo_label(), Some("Move keys"));
    // a drag cancelled with Escape changes nothing and leaves no drag behind
    let at = h.state().curve_ui.screen_pos(k[1].0, k[1].1).unwrap();
    h.drag_at(at);
    h.run();
    h.hover_at(at + egui::vec2(2.0 * ppf, 30.0));
    h.run();
    h.hover_at(at + egui::vec2(4.0 * ppf, 40.0));
    h.run();
    press(&mut h, Modifiers::NONE, Key::Escape);
    h.drop_at(at + egui::vec2(4.0 * ppf, 40.0));
    h.run();
    h.run();
    assert_eq!(keys(&h), k);
    assert_eq!(h.state().engine.undo_len(), depth + 1);
    assert!(!h.state().curve_ui.dragging());
}

#[test]
fn keys_are_chosen_moved_and_removed_from_the_keyboard() {
    let mut h = harness();
    h.ctx.memory_mut(|m| m.request_focus(crate::curves::graph_id()));
    h.run();
    press(&mut h, Modifiers::NONE, Key::ArrowRight);
    h.get(By::new().role(egui::Role::Slider).label("Move X curve: key 1 of 3 at frame 1, value 0.00; 1 chosen"));
    press(&mut h, Modifiers::NONE, Key::ArrowRight);
    press(&mut h, Modifiers::SHIFT, Key::ArrowRight);
    h.get(By::new().role(egui::Role::Slider).label("Move X curve: key 3 of 3 at frame 21, value 20.00; 2 chosen"));
    let depth = h.state().engine.undo_len();
    press(&mut h, Modifiers::ALT, Key::ArrowRight);
    assert_eq!(keys(&h), [(0, 0.0), (11, 50.0), (21, 20.0)]);
    press(&mut h, Modifiers::SHIFT, Key::ArrowUp);
    assert_eq!(keys(&h), [(0, 0.0), (11, 60.0), (21, 30.0)]);
    assert_eq!(h.state().engine.undo_len(), depth + 2, "one step per key press");
    // another value
    h.state_mut().curve_ui.channel = Channel::ScaleX;
    h.run();
    press(&mut h, Modifiers::NONE, Key::ArrowUp);
    let sx: Vec<f32> = h.state().engine.project.peg(PegId(1)).map(|p| p.keys.iter().map(|k| k.scale_x).collect()).unwrap_or_default();
    assert!((sx[1] - 1.01).abs() < 1e-4 && (sx[2] - 1.01).abs() < 1e-4 && sx[0] == 1.0, "{sx:?}");
    // a refused move (onto frame 0's key) changes nothing
    press(&mut h, Modifiers::NONE, Key::ArrowLeft);
    press(&mut h, Modifiers::NONE, Key::ArrowLeft);
    let before = keys(&h);
    press(&mut h, Modifiers::ALT | Modifiers::SHIFT, Key::ArrowRight);
    assert_eq!(keys(&h)[0].0, 10, "frame 0's key moves ten frames");
    press(&mut h, Modifiers::ALT, Key::ArrowRight);
    assert_eq!(keys(&h)[0].0, 10, "frame 11 is taken, so the move is refused");
    assert_ne!(keys(&h), before);
    press(&mut h, Modifiers::COMMAND, Key::A);
    press(&mut h, Modifiers::NONE, Key::Delete);
    assert!(keys(&h).is_empty());
    h.state_mut().engine.undo().unwrap();
    h.run();
    assert_eq!(keys(&h).len(), 3);
    press(&mut h, Modifiers::NONE, Key::Enter);
}

#[test]
fn one_ease_goes_on_every_chosen_key_and_typed_handles_are_clamped() {
    let mut h = harness();
    h.ctx.memory_mut(|m| m.request_focus(crate::curves::graph_id()));
    h.run();
    press(&mut h, Modifiers::COMMAND, Key::A);
    h.get_by_label("Ease for 3 chosen keys");
    let depth = h.state().engine.undo_len();
    h.get(By::new().role(egui::Role::Button).label("Hold")).click();
    h.run();
    h.run();
    let eases = |h: &Harness<'static, ToonApp>| -> Vec<Ease> {
        h.state().engine.project.peg(PegId(1)).map(|p| p.keys.iter().map(|k| k.ease).collect()).unwrap_or_default()
    };
    assert_eq!(eases(&h), [Ease::Hold; 3]);
    assert_eq!(h.state().engine.undo_len(), depth + 1, "one undo step for all of them");
    h.get(By::new().role(egui::Role::Button).label("Ease in")).click();
    h.run();
    h.run();
    h.get(By::new().role(egui::Role::SpinButton).label("Handle 1 time")).scroll_to_me();
    h.run();
    h.get(By::new().role(egui::Role::SpinButton).label("Handle 1 time")).click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get(By::new().role(egui::Role::SpinButton).label("Handle 1 time")).type_text("9");
    h.key_press(Key::Enter);
    h.run();
    h.run();
    let e = eases(&h);
    assert!(e.iter().all(|e| matches!(e, Ease::Curve { x1, .. } if *x1 == 1.0)), "{e:?}");
    h.get(By::new().role(egui::Role::Image).label_contains("Ease handles: 1.00, 0.00"));
}

#[test]
fn the_panel_without_pegs_says_what_to_do() {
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
    h.state_mut().workspace.raise(Pane::Curves);
    h.run();
    h.run();
    h.get_by_label("No pegs yet. Add one in the Pegs panel to see its keys here.");
}

/// Pick a source button from the keyboard.
fn pick(h: &mut Harness<'static, ToonApp>, label: &str) {
    h.get(By::new().label(label)).focus();
    h.run();
    h.key_press(Key::Enter);
    h.run();
}

#[test]
fn camera_keys_are_chosen_moved_retimed_and_removed_in_the_graph_from_the_keyboard() {
    let mut h = harness();
    for (frame, x) in [(0, 100.0), (12, 300.0)] {
        h.state_mut().run(Command::SetCameraKey { frame, x, y: 200.0, zoom: 1.0, angle: 0.0, camera: 0 });
    }
    pick(&mut h, "Camera Keys");
    assert_eq!(h.state().curve_ui.source, crate::curves::Source::Camera);
    h.get(By::new().role(egui::Role::Slider).label_contains("Centre X curve"));
    h.ctx.memory_mut(|m| m.request_focus(crate::curves::graph_id()));
    h.run();
    press(&mut h, Modifiers::NONE, Key::ArrowRight);
    press(&mut h, Modifiers::NONE, Key::ArrowRight);
    h.get(By::new().role(egui::Role::Slider).label("Centre X curve: key 2 of 2 at frame 13, value 300.00; 1 chosen"));
    let depth = h.state().engine.undo_len();
    press(&mut h, Modifiers::ALT, Key::ArrowRight);
    press(&mut h, Modifiers::SHIFT, Key::ArrowUp);
    let cam = |h: &Harness<'static, ToonApp>| h.state().engine.project.camera.keys.iter().map(|k| (k.frame, k.x)).collect::<Vec<_>>();
    assert_eq!(cam(&h), [(0, 100.0), (13, 310.0)]);
    assert_eq!(h.state().engine.undo_len(), depth + 2, "one step per key press");
    assert_eq!(keys(&h).len(), 3, "the peg's keys stay as they were");
    press(&mut h, Modifiers::NONE, Key::Delete);
    assert_eq!(cam(&h), [(0, 100.0)]);
}

#[test]
fn opacity_keys_of_the_current_layer_edit_in_the_graph() {
    let mut h = harness();
    let layer = h.state().layer;
    for (frame, opacity) in [(0, 1.0), (8, 0.25)] {
        h.state_mut().run(Command::SetOpacityKey { layer, frame, opacity });
    }
    pick(&mut h, "Opacity Keys");
    h.ctx.memory_mut(|m| m.request_focus(crate::curves::graph_id()));
    h.run();
    press(&mut h, Modifiers::NONE, Key::ArrowLeft);
    h.get(By::new().role(egui::Role::Slider).label("Opacity curve: key 2 of 2 at frame 9, value 0.25; 1 chosen"));
    press(&mut h, Modifiers::ALT | Modifiers::SHIFT, Key::ArrowLeft);
    for _ in 0..5 {
        press(&mut h, Modifiers::NONE, Key::ArrowDown);
    }
    let ok = |h: &Harness<'static, ToonApp>| {
        h.state().engine.project.layers[layer].opacity_keys.iter().map(|k| (k.frame, (k.opacity * 100.0).round())).collect::<Vec<_>>()
    };
    // ten frames back would land before frame 0: refused; five steps down take 0.05 off
    assert_eq!(ok(&h), [(0, 100.0), (8, 20.0)]);
    press(&mut h, Modifiers::ALT, Key::ArrowRight);
    assert_eq!(ok(&h), [(0, 100.0), (9, 20.0)]);
    press(&mut h, Modifiers::NONE, Key::Delete);
    assert_eq!(ok(&h), [(0, 100.0)]);
}

fn wheel(h: &mut Harness<'static, ToonApp>, at: egui::Pos2, dy: f32) {
    h.hover_at(at);
    h.run();
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, dy),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: Modifiers::NONE,
    });
    for _ in 0..12 {
        h.run();
    }
}

#[test]
fn the_wheel_zooms_around_the_pointer_and_fit_view_goes_back() {
    let mut h = harness();
    let (f0, f1, ..) = h.state().curve_ui.shown().unwrap();
    let at = h.state().curve_ui.screen_pos(10, 50.0).unwrap();
    wheel(&mut h, at, 240.0);
    assert!(h.state().curve_ui.zoomed());
    let (g0, g1, ..) = h.state().curve_ui.shown().unwrap();
    assert!(g1 - g0 < (f1 - f0) * 0.6, "zoomed in: {g0}..{g1} from {f0}..{f1}");
    assert!(g0 < 10.0 && g1 > 10.0, "around the pointer's frame: {g0}..{g1}");
    let near = h.state().curve_ui.screen_pos(10, 50.0).unwrap();
    assert!(near.distance(at) < 2.0, "the key under the pointer stays there: {near:?} {at:?}");
    // the zoom changes nothing in the shot
    assert_eq!(keys(&h), [(0, 0.0), (10, 50.0), (20, 20.0)]);
    h.get(By::new().role(egui::Role::Button).label("Fit View")).click();
    h.run();
    h.run();
    assert!(!h.state().curve_ui.zoomed());
    assert_eq!(h.state().curve_ui.shown().map(|s| (s.0, s.1)), Some((f0, f1)));
}

#[test]
fn f_fits_the_chosen_keys_and_plus_and_minus_zoom() {
    let mut h = harness();
    h.ctx.memory_mut(|m| m.request_focus(crate::curves::graph_id()));
    h.run();
    // choose the last key from the keyboard and fit to it
    press(&mut h, Modifiers::NONE, Key::ArrowLeft);
    assert_eq!(h.state().curve_ui.current, Some(20));
    press(&mut h, Modifiers::NONE, Key::F);
    h.run();
    let (f0, f1, ..) = h.state().curve_ui.shown().unwrap();
    assert!(f0 > 10.0 && f1 >= 20.0, "only the chosen key's frames: {f0}..{f1}");
    press(&mut h, Modifiers::NONE, Key::Minus);
    let (g0, g1, ..) = h.state().curve_ui.shown().unwrap();
    assert!(g1 - g0 > f1 - f0, "zoomed out: {g0}..{g1}");
    press(&mut h, Modifiers::NONE, Key::Plus);
    press(&mut h, Modifiers::NONE, Key::Plus);
    let (k0, k1, ..) = h.state().curve_ui.shown().unwrap();
    assert!(k1 - k0 < g1 - g0, "zoomed in: {k0}..{k1}");
    // with every key chosen, F follows every key again
    press(&mut h, Modifiers::COMMAND, Key::A);
    press(&mut h, Modifiers::NONE, Key::F);
    assert!(!h.state().curve_ui.zoomed());
}

#[test]
fn a_box_on_empty_graph_chooses_the_keys_inside() {
    let mut h = harness();
    let a = h.state().curve_ui.screen_pos(10, 50.0).unwrap();
    let b = h.state().curve_ui.screen_pos(20, 20.0).unwrap();
    // just off the top key (more than the pick distance), inside the graph
    let from = egui::pos2(a.x - 12.0, a.y - 8.0);
    let to = egui::pos2(b.x + 12.0, b.y + 12.0);
    h.drag_at(from);
    h.run();
    h.hover_at(from + egui::vec2(10.0, 10.0));
    h.run();
    h.hover_at(to);
    h.run();
    assert!(h.state().curve_ui.dragging(), "a box is being drawn");
    h.drop_at(to);
    h.run();
    h.run();
    assert_eq!(h.state().curve_ui.chosen.iter().copied().collect::<Vec<_>>(), [10, 20]);
    assert!(!h.state().curve_ui.dragging());
    assert_eq!(keys(&h), [(0, 0.0), (10, 50.0), (20, 20.0)], "a box moves nothing");
}

#[test]
fn a_tangent_dragged_on_the_curve_sets_the_keys_ease_in_one_undo_step() {
    let mut h = harness();
    // choose the middle key: its tangents show
    let k = h.state().curve_ui.screen_pos(10, 50.0).unwrap();
    h.hover_at(k);
    h.run();
    h.event(egui::Event::PointerButton { pos: k, button: egui::PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.event(egui::Event::PointerButton { pos: k, button: egui::PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run();
    h.run();
    assert_eq!(h.state().curve_ui.current, Some(10));
    // the even ease's outgoing handle sits a third of the way to the next key
    let at = {
        let ui = &h.state().curve_ui;
        let (ppf, ppv) = ui.scale().unwrap();
        k + egui::vec2(10.0 / 3.0 * ppf, 30.0 / 3.0 * ppv)
    };
    let to = h.state().curve_ui.screen_pos(15, 50.0).unwrap();
    let depth = h.state().engine.undo_len();
    h.drag_at(at);
    h.run();
    h.hover_at(at + egui::vec2(3.0, 0.0));
    h.run();
    h.hover_at(to);
    h.run();
    assert_eq!(keys(&h), [(0, 0.0), (10, 50.0), (20, 20.0)], "the key does not move");
    h.drop_at(to);
    h.run();
    h.run();
    let ease = h.state().engine.project.peg(PegId(1)).map(|p| p.keys[1].ease);
    match ease {
        Some(Ease::Curve { x1, y1, x2, y2 }) => {
            assert!((x1 - 0.5).abs() < 0.03 && y1.abs() < 0.03, "{ease:?}");
            assert!((x2 - 2.0 / 3.0).abs() < 1e-3 && (y2 - 2.0 / 3.0).abs() < 1e-3, "the other handle stays: {ease:?}");
        }
        e => panic!("not a curve: {e:?}"),
    }
    assert_eq!(h.state().engine.undo_len(), depth + 1);
    // and Escape cancels a tangent drag
    let at = h.state().curve_ui.screen_pos(15, 50.0).unwrap();
    h.drag_at(at);
    h.run();
    h.hover_at(at + egui::vec2(20.0, 20.0));
    h.run();
    press(&mut h, Modifiers::NONE, Key::Escape);
    h.drop_at(at + egui::vec2(20.0, 20.0));
    h.run();
    assert_eq!(h.state().engine.project.peg(PegId(1)).map(|p| p.keys[1].ease), ease);
    assert!(!h.state().curve_ui.dragging());
}

#[test]
fn effect_keys_of_the_current_layer_edit_in_the_graph() {
    let mut h = harness();
    let blur = |radius: f32| tooncraft_fx::EffectKind::Blur { radius };
    let s = h.state_mut();
    s.run(Command::AddEffect { layer: 0, effect: tooncraft_fx::Effect::new(blur(2.0)), index: None });
    s.run(Command::SetEffectKey { layer: 0, index: 0, frame: 0, value: Some(blur(2.0)) });
    s.run(Command::SetEffectKey { layer: 0, index: 0, frame: 6, value: Some(blur(8.0)) });
    h.run();
    h.get(By::new().role(egui::Role::Button).label("Effect Keys")).click();
    h.run();
    h.run();
    h.get(By::new().role(egui::Role::Slider).label_contains("Radius curve: 2 keys"));
    h.ctx.memory_mut(|m| m.request_focus(crate::curves::graph_id()));
    h.run();
    // the last key, a step up, a frame later, then removed
    press(&mut h, Modifiers::NONE, Key::ArrowLeft);
    press(&mut h, Modifiers::NONE, Key::ArrowUp);
    press(&mut h, Modifiers::ALT, Key::ArrowRight);
    let radius = |h: &Harness<'static, ToonApp>| -> Vec<(u32, f32)> {
        h.state().engine.project.layers[0].effects[0]
            .keys
            .iter()
            .map(|k| (k.frame, tooncraft_engine::effect_params::param(&k.value, "radius").unwrap_or(-1.0)))
            .collect()
    };
    let r = radius(&h);
    assert_eq!(r[1].0, 7, "{r:?}");
    assert!((r[1].1 - 8.1).abs() < 1e-3, "{r:?}");
    press(&mut h, Modifiers::NONE, Key::Delete);
    assert_eq!(radius(&h).len(), 1);
}

#[test]
fn fit_and_zoom_are_commands_too() {
    let mut h = harness();
    let ctx = h.ctx.clone();
    let (f0, f1, ..) = h.state().curve_ui.shown().unwrap();
    assert!(crate::commands::run(h.state_mut(), &ctx, "view.curves_zoom_in"));
    h.run();
    let (g0, g1, ..) = h.state().curve_ui.shown().unwrap();
    assert!(g1 - g0 < f1 - f0 && h.state().curve_ui.zoomed());
    assert!(crate::commands::run(h.state_mut(), &ctx, "view.curves_zoom_out"));
    assert!(crate::commands::run(h.state_mut(), &ctx, "view.curves_fit"));
    h.run();
    assert!(!h.state().curve_ui.zoomed(), "fit goes back to following every key");
    // with the panel closed they say why
    h.state_mut().workspace.close(crate::dock::Pane::Curves);
    h.run();
    assert!(!crate::commands::run(h.state_mut(), &ctx, "view.curves_fit"));
}
