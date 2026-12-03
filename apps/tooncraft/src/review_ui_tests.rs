//! UI tests for review: the review pen draws a note over the frame (never into the drawing), the
//! Review panel adds, answers, resolves and removes comments, and the next-comment command finds
//! open comments. The accessibility check is on.

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{By, Queryable};
use tooncraft_engine::Command;

use crate::app::ToonApp;
use crate::args::Cli;

fn harness() -> Harness<'static, ToonApp> {
    let ctx = egui::Context::default();
    let app = ToonApp::with_context(&ctx, Cli::default()).without_autosave();
    let mut h = crate::framework::kittest().with_size(vec2(1700.0, 1200.0)).with_accessibility_check(true).build_ui_state(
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

fn drag(h: &mut Harness<'static, ToonApp>, from: egui::Pos2, to: egui::Pos2) {
    h.drag_at(from);
    h.run();
    for i in 1..=8 {
        h.hover_at(from + (to - from) * (i as f32 / 8.0));
        h.run();
    }
    h.drop_at(to);
    h.run();
}

#[test]
fn the_review_pen_draws_notes_over_the_frame_not_into_it() {
    let mut h = harness();
    h.state_mut().run(Command::NewDrawing { layer: 0, frame: 0 });
    h.state_mut().workspace.raise(crate::dock::Pane::Review);
    h.run();
    let tiles_before = h.state().engine.project.drawings().map(|(_, s)| s.tile_count()).sum::<usize>();
    h.get(By::new().label("Review Pen")).click();
    h.run();
    assert!(h.state().review.pen);
    let rect = h.get(By::new().role(egui::Role::Canvas).label_contains("Canvas")).rect();
    drag(&mut h, rect.center() - vec2(80.0, 0.0), rect.center() + vec2(80.0, 40.0));
    let p = &h.state().engine.project;
    assert_eq!(p.review.notes_on(0).count(), 1, "one note over frame 1");
    assert!(p.review.notes[0].points.len() >= 3);
    let tiles_after = p.drawings().map(|(_, s)| s.tile_count()).sum::<usize>();
    assert_eq!(tiles_before, tiles_after, "nothing was drawn into the drawing");
    assert_eq!(h.state().engine.undo_label(), Some("Review note"));
    h.get_by_label("Clear Notes on This Frame").click();
    h.run();
    assert!(h.state().engine.project.review.notes.is_empty());
}

#[test]
fn the_review_panel_adds_answers_resolves_and_removes_comments() {
    let mut h = harness();
    h.state_mut().preferences.prefs.name = "Director".into();
    h.state_mut().frame = 2;
    h.state_mut().workspace.raise(crate::dock::Pane::Review);
    h.run();
    h.get_by_label("Comment on frame 3").focus();
    h.run();
    h.get_by_label("Comment on frame 3").type_text("Hold the blink longer");
    h.run();
    h.get_by_label("Add Comment").click();
    h.run();
    let p = &h.state().engine.project;
    assert_eq!(p.review.comments.len(), 1);
    assert_eq!((p.review.comments[0].frame, p.review.comments[0].author.as_str()), (2, "Director"));
    assert!(h.state().review.draft.is_empty(), "the box is cleared");
    h.get_by_label("Reply to comment 1").focus();
    h.run();
    h.get_by_label("Reply to comment 1").type_text("Done");
    h.run();
    h.get_by_label("Send reply to comment 1").click();
    h.run();
    assert_eq!(h.state().engine.project.review.comments[0].replies[0].text, "Done");
    // the next-comment command finds it from the start of the shot
    h.state_mut().frame = 0;
    crate::review_ui::jump(h.state_mut(), true);
    assert_eq!(h.state().frame, 2);
    h.run();
    h.get_by_label("Resolved comment 1").click();
    h.run();
    assert!(h.state().engine.project.review.comments[0].resolved);
    assert!(h.state().engine.project.review.open_frames().is_empty());
    assert!(h.query_by_label("Resolved comment 1").is_none(), "resolved comments are hidden");
    h.get_by_label("Show resolved").click();
    h.run();
    h.get_by_label("Remove comment 1").click();
    h.run();
    assert!(h.state().engine.project.review.comments.is_empty());
}

#[test]
fn exports_leave_review_notes_out() {
    let mut h = harness();
    h.state_mut().run(Command::AddReviewNote { frame: 0, points: vec![(10.0, 10.0), (200.0, 200.0)], colour: [255, 0, 0, 255], width: 20.0 });
    let p = &h.state().engine.project;
    let img = tooncraft_doc::render_frame(p, 0, tooncraft_doc::RenderOptions::default());
    let mut clean = p.clone();
    clean.review = Default::default();
    assert!(img == tooncraft_doc::render_frame(&clean, 0, tooncraft_doc::RenderOptions::default()));
    h.run();
}
