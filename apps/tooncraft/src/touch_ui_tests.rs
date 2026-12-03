//! Touch gestures and palm rejection through the app: events go in as a touch screen would send
//! them, the history and the drawing come out.

use egui::{Event, TouchDeviceId, TouchId, TouchPhase};
use egui_kittest::Harness;
use egui_kittest::kittest::{By, Queryable};
use tooncraft_engine::Command;

use crate::app::{Tool, ToonApp};
use crate::args::Cli;
use crate::tablet::Pen;

fn harness() -> Harness<'static, ToonApp> {
    let ctx = egui::Context::default();
    let app = ToonApp::with_context(&ctx, Cli::default()).without_autosave();
    let mut h = crate::framework::kittest().with_size(egui::vec2(1500.0, 940.0)).with_step_dt(0.02).with_accessibility_check(true).build_ui_state(
        |ui, app: &mut ToonApp| {
            let ctx = ui.ctx().clone();
            app.tick(&ctx);
            app.draw(ui);
        },
        app,
    );
    h.state_mut().tool = Tool::Ink;
    h.run();
    h.run();
    h
}

fn canvas_centre(h: &Harness<'static, ToonApp>) -> egui::Pos2 {
    h.get(By::new().role(egui::Role::Canvas).label_contains("Canvas")).rect().center()
}

fn touch(h: &Harness<'static, ToonApp>, id: u64, phase: TouchPhase, pos: egui::Pos2) {
    h.event(Event::Touch { device_id: TouchDeviceId(0), id: TouchId(id), phase, pos, force: None });
}

/// Draw two strokes so there is something to undo.
fn two_strokes(h: &mut Harness<'static, ToonApp>) {
    let brush = h.state().brush();
    for y in [40.0, 80.0] {
        let samples: Vec<_> = (0..12).map(|i| tooncraft_brush::Sample::at(30.0 + i as f32 * 6.0, y, 1.0, i as f64 * 0.01)).collect();
        assert!(h.state_mut().run(Command::Stroke { layer: 0, frame: 0, brush, samples }));
    }
    h.run();
}

#[test]
fn a_two_finger_tap_undoes_and_a_three_finger_tap_redoes() {
    let mut h = harness();
    two_strokes(&mut h);
    assert_eq!(h.state().engine.undo_len(), 2);
    let c = canvas_centre(&h);
    // two fingers down and up together: undo
    touch(&h, 1, TouchPhase::Start, c);
    touch(&h, 2, TouchPhase::Start, c + egui::vec2(40.0, 0.0));
    touch(&h, 1, TouchPhase::End, c);
    touch(&h, 2, TouchPhase::End, c + egui::vec2(40.0, 0.0));
    h.run();
    assert_eq!(h.state().engine.undo_len(), 1, "undone");
    assert!(!h.state().engine.is_stroking());
    assert_eq!(h.state().engine.redo_len(), 1);
    // three fingers: redo
    for (id, dx) in [(1, 0.0), (2, 40.0), (3, 80.0)] {
        touch(&h, id, TouchPhase::Start, c + egui::vec2(dx, 20.0));
    }
    for (id, dx) in [(1, 0.0), (2, 40.0), (3, 80.0)] {
        touch(&h, id, TouchPhase::End, c + egui::vec2(dx, 20.0));
    }
    h.run();
    assert_eq!(h.state().engine.undo_len(), 2, "redone");
}

#[test]
fn a_second_finger_cancels_the_stroke_the_first_one_began() {
    let mut h = harness();
    let c = canvas_centre(&h);
    touch(&h, 1, TouchPhase::Start, c);
    h.run();
    assert!(h.state().engine.is_stroking(), "one finger draws");
    touch(&h, 2, TouchPhase::Start, c + egui::vec2(50.0, 0.0));
    h.run();
    assert!(!h.state().engine.is_stroking(), "the second finger makes it a gesture");
    assert_eq!(h.state().engine.undo_len(), 0, "and the dot it began is gone");
    // lifting both after a pinch (the fingers moved far) does not undo anything
    touch(&h, 2, TouchPhase::Move, c + egui::vec2(200.0, 0.0));
    touch(&h, 1, TouchPhase::End, c);
    touch(&h, 2, TouchPhase::End, c + egui::vec2(200.0, 0.0));
    h.run();
    assert_eq!(h.state().engine.undo_len(), 0);
}

#[test]
fn a_palm_while_the_pen_is_near_draws_nothing() {
    let mut h = harness();
    let c = canvas_centre(&h);
    h.state().tablet.set(Some(Pen { pressure: 0.0, tilt_x: 0.0, tilt_y: 0.0, rotation: 0.0, eraser: false }));
    h.run();
    touch(&h, 1, TouchPhase::Start, c);
    h.run();
    assert!(!h.state().engine.is_stroking(), "a touch next to the pen is a palm");
    touch(&h, 1, TouchPhase::End, c);
    h.run();
    assert_eq!(h.state().engine.undo_len(), 0);
    // the pen goes away; a moment later touch works again
    h.state().tablet.set(None);
    h.state_mut().touch = Default::default();
    h.run();
    touch(&h, 2, TouchPhase::Start, c);
    h.run();
    assert!(h.state().engine.is_stroking());
}

fn pen_touch(h: &Harness<'static, ToonApp>, id: u64, phase: TouchPhase, pos: egui::Pos2, force: f32) {
    h.event(Event::Touch { device_id: TouchDeviceId(0), id: TouchId(id), phase, pos, force: Some(force) });
}

#[test]
fn with_windows_ink_the_pen_touch_draws_and_the_palm_beside_it_does_not() {
    let mut h = harness();
    let c = canvas_centre(&h);
    // Windows Ink: no tablet reading, the pointer hooks say the pen is in range, and the pen
    // itself arrives as touches with force
    h.state().tablet.simulate_windows(true, false, false);
    h.run();
    // the palm lands first (so the window system's pointer follows the palm) ...
    let palm = c + egui::vec2(160.0, 120.0);
    touch(&h, 1, TouchPhase::Start, palm);
    h.run();
    assert!(!h.state().engine.is_stroking(), "the palm draws nothing");
    // ... then the pen touches down and draws along, while the palm shifts
    pen_touch(&h, 2, TouchPhase::Start, c, 0.6);
    h.run();
    assert!(h.state().engine.is_stroking(), "the touch with pen pressure is the pen");
    let first = h.state().engine.live_last_sample().map(|s| (s.x, s.y)).unwrap_or_default();
    for i in 1..=10 {
        pen_touch(&h, 2, TouchPhase::Move, c + egui::vec2(i as f32 * 8.0, 0.0), 0.6);
        touch(&h, 1, TouchPhase::Move, palm + egui::vec2(0.0, i as f32));
        // the pointer events the window system makes from the palm (the first touch down)
        h.event(Event::PointerMoved(palm + egui::vec2(0.0, i as f32)));
        h.run();
    }
    let last = h.state().engine.live_last_sample().map(|s| (s.x, s.y)).unwrap_or_default();
    // 80 screen points to the right, level: the pen's path, not the palm's (down and away)
    let z = h.state().view.zoom.max(0.01);
    assert!(last.0 - first.0 > 60.0 / z, "the stroke followed the pen: {first:?} to {last:?}");
    assert!((last.1 - first.1).abs() < 2.0 / z, "and not the palm: {first:?} to {last:?}");
    pen_touch(&h, 2, TouchPhase::End, c + egui::vec2(80.0, 0.0), 0.6);
    touch(&h, 1, TouchPhase::End, palm);
    h.run();
    assert!(!h.state().engine.is_stroking());
    assert_eq!(h.state().engine.undo_len(), 1, "one stroke, from the pen");
    assert_eq!(h.state().ink_touch, None);
    // with the pen gone, a finger draws again
    h.state().tablet.simulate_windows(false, false, false);
    h.state_mut().touch = Default::default();
    h.run();
    touch(&h, 3, TouchPhase::Start, c);
    h.run();
    assert!(h.state().engine.is_stroking());
}

#[test]
fn a_pen_touch_stroke_ends_when_the_pointer_is_gone_and_a_cancelled_one_lets_go() {
    let mut h = harness();
    let c = canvas_centre(&h);
    h.state().tablet.simulate_windows(true, false, false);
    h.run();
    pen_touch(&h, 5, TouchPhase::Start, c, 0.7);
    pen_touch(&h, 5, TouchPhase::Move, c + egui::vec2(20.0, 0.0), 0.7);
    h.run();
    assert!(h.state().engine.is_stroking() && h.state().ink_touch == Some(5));
    // the window loses the pointer (the pen left without a lift): the stroke ends
    h.event(Event::PointerGone);
    h.run();
    assert!(!h.state().engine.is_stroking());
    assert_eq!(h.state().ink_touch, None);
    assert_eq!(h.state().engine.undo_len(), 1);
    // a stroke cancelled from outside the canvas (Escape) also lets go of its touch
    pen_touch(&h, 6, TouchPhase::Start, c, 0.7);
    h.run();
    assert_eq!(h.state().ink_touch, Some(6));
    h.state_mut().engine.cancel_stroke();
    h.run();
    assert_eq!(h.state().ink_touch, None, "no stroke, no pen touch");
    // so the mouse draws again
    h.state().tablet.simulate_windows(false, false, false);
    h.state_mut().touch = Default::default();
    h.event(Event::PointerButton { pos: c, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
    h.run();
    assert!(h.state().engine.is_stroking());
}
