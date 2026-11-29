//! Tests of the review commands: comments with replies, editing, resolving and removing; drawn
//! review notes; one undo step each; the caps; notes never reach the picture; the command-file
//! form.

use crate::{Command, Engine, EngineError};
use tooncraft_doc::{Project, RenderOptions, render_frame};

fn engine() -> Engine {
    let mut e = Engine::new(Project::new("Review", 32, 32, 12, 8).unwrap());
    e.apply(Command::NewDrawing { layer: 0, frame: 0 }).unwrap();
    e
}

#[test]
fn comments_take_replies_edits_and_resolving_each_as_one_step() {
    let mut e = engine();
    e.apply(Command::AddComment { frame: 3, author: " Director ".into(), text: "  Hold the blink\n longer ".into() }).unwrap();
    let id = e.project.review.comments[0].id;
    assert_eq!(e.project.review.comments[0].author, "Director");
    assert_eq!(e.project.review.comments[0].text, "Hold the blink\n longer");
    e.apply(Command::ReplyToComment { id, author: "Ann".into(), text: "Done".into() }).unwrap();
    e.apply(Command::ResolveComment { id, resolved: true }).unwrap();
    assert_eq!(e.undo_label(), Some("Resolve comment"));
    assert!(e.project.review.open_frames().is_empty());
    e.apply(Command::EditComment { id, text: "Hold the blink".into() }).unwrap();
    e.undo().unwrap();
    assert_eq!(e.project.review.comments[0].text, "Hold the blink\n longer");
    e.undo().unwrap();
    assert!(!e.project.review.comments[0].resolved);
    e.undo().unwrap();
    assert!(e.project.review.comments[0].replies.is_empty());
    // a second comment gets a new id, also after the first is removed
    e.apply(Command::RemoveComment { id }).unwrap();
    e.apply(Command::AddComment { frame: 0, author: String::new(), text: "Nice".into() }).unwrap();
    assert_ne!(e.project.review.comments[0].id, id);
    assert_eq!(e.project.review.comments[0].author, "Someone");
}

#[test]
fn bad_comments_are_refused_without_a_step() {
    let mut e = engine();
    let steps = e.undo_len();
    assert!(matches!(e.apply(Command::AddComment { frame: 3, author: "A".into(), text: " \n ".into() }), Err(EngineError::EmptyComment)));
    assert!(e.apply(Command::AddComment { frame: 99, author: "A".into(), text: "x".into() }).is_err(), "a frame past the end");
    assert!(matches!(e.apply(Command::ReplyToComment { id: 7, author: "A".into(), text: "x".into() }), Err(EngineError::NoComment(7))));
    assert!(matches!(e.apply(Command::ResolveComment { id: 7, resolved: true }), Err(EngineError::NoComment(7))));
    assert_eq!(e.undo_len(), steps);
    for _ in 0..tooncraft_doc::review::MAX_COMMENTS {
        e.project.review.comments.push(tooncraft_doc::review::Comment {
            id: 0,
            frame: 0,
            author: "A".into(),
            at: chrono::Utc::now(),
            text: "x".into(),
            resolved: false,
            replies: Vec::new(),
        });
    }
    assert!(matches!(e.apply(Command::AddComment { frame: 0, author: "A".into(), text: "one more".into() }), Err(EngineError::Limit(_))));
}

#[test]
fn review_notes_are_drawn_over_frames_but_never_rendered() {
    let mut e = engine();
    let before = render_frame(&e.project, 0, RenderOptions::default());
    let line = vec![(2.0, 2.0), (20.0, 20.0), (f32::NAN, 1.0)];
    e.apply(Command::AddReviewNote { frame: 0, points: line, colour: [230, 30, 30, 255], width: 4.0 }).unwrap();
    e.apply(Command::AddReviewNote { frame: 2, points: vec![(5.0, 5.0)], colour: [230, 30, 30, 255], width: 4.0 }).unwrap();
    assert_eq!(e.project.review.notes_on(0).count(), 1);
    assert_eq!(e.project.review.notes[0].points.len(), 2, "a broken point is dropped");
    assert_eq!(e.undo_label(), Some("Review note"));
    let after = render_frame(&e.project, 0, RenderOptions::default());
    assert!(before == after, "the note is not part of the picture");
    e.apply(Command::ClearReviewNotes { frame: Some(0) }).unwrap();
    assert_eq!(e.project.review.notes.len(), 1);
    e.apply(Command::ClearReviewNotes { frame: None }).unwrap();
    assert!(e.project.review.notes.is_empty());
    e.undo().unwrap();
    assert_eq!(e.project.review.notes.len(), 1);
    // an empty stroke changes nothing
    let steps = e.undo_len();
    e.apply(Command::AddReviewNote { frame: 1, points: vec![(f32::NAN, 0.0)], colour: [0; 4], width: 1.0 }).unwrap();
    assert_eq!(e.undo_len(), steps);
    // the total point cap
    e.project.review.notes.push(tooncraft_doc::review::Note {
        frame: 1,
        colour: [0; 4],
        width: 1.0,
        points: vec![(0.0, 0.0); tooncraft_doc::review::MAX_NOTE_POINTS_TOTAL],
    });
    assert!(matches!(e.apply(Command::AddReviewNote { frame: 1, points: vec![(1.0, 1.0)], colour: [0; 4], width: 1.0 }), Err(EngineError::Limit(_))));
}

#[test]
fn review_commands_read_from_command_files() {
    let lines = [
        r#"{"cmd":"add_comment","frame":1,"author":"Bo","text":"Too fast"}"#,
        r#"{"cmd":"reply_to_comment","id":0,"author":"Ann","text":"Slowed"}"#,
        r#"{"cmd":"resolve_comment","id":0,"resolved":true}"#,
        r#"{"cmd":"add_review_note","frame":1,"points":[[1,1],[4,4]],"colour":[255,0,0,255],"width":3}"#,
        r#"{"cmd":"clear_review_notes","frame":null}"#,
    ];
    let mut e = engine();
    for l in lines {
        let c: Command = serde_json::from_str(l).unwrap();
        e.apply(c).unwrap();
    }
    assert!(e.project.review.comments[0].resolved);
    assert_eq!(e.project.review.comments[0].replies[0].text, "Slowed");
}

#[test]
fn exports_leave_review_notes_out() {
    struct Rm(std::path::PathBuf);
    impl Drop for Rm {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let dir = Rm(std::env::temp_dir().join(format!("tooncraft-review-export-{}", std::process::id())));
    let mut e = engine();
    e.apply(Command::Fill { layer: 0, frame: 0, x: 4, y: 4, color: [20, 120, 200, 255], options: Default::default(), reference: Default::default() }).unwrap();
    let clean = e.project.clone();
    e.apply(Command::AddReviewNote { frame: 0, points: vec![(0.0, 0.0), (31.0, 31.0), (0.0, 31.0)], colour: [255, 0, 0, 255], width: 12.0 }).unwrap();
    e.apply(Command::AddComment { frame: 0, author: "Lead".into(), text: "Redo".into() }).unwrap();
    let o = crate::export::ExportOptions { start: 0, end: 2, ..Default::default() };
    let with = crate::export::png_sequence(&e.project, &dir.0.join("with"), "f", o, |_| {}).unwrap();
    let without = crate::export::png_sequence(&clean, &dir.0.join("without"), "f", o, |_| {}).unwrap();
    assert_eq!(with.len(), without.len());
    for (a, b) in with.iter().zip(&without) {
        assert_eq!(std::fs::read(a).unwrap(), std::fs::read(b).unwrap(), "{} has no review notes", a.display());
    }
    crate::export::ora_frame(&e.project, 0, &dir.0.join("with.ora")).unwrap();
    crate::export::ora_frame(&clean, 0, &dir.0.join("without.ora")).unwrap();
    let layers = |p: &str| tooncraft_interop::ora::import(&std::fs::read(dir.0.join(p)).unwrap()).unwrap();
    let (a, b) = (layers("with.ora"), layers("without.ora"));
    assert_eq!(a.len(), b.len(), "no extra layer for the notes");
    assert!(a.iter().zip(&b).all(|(x, y)| x.image == y.image), "the same pictures");
}

#[test]
fn comment_text_is_capped_in_total() {
    let mut e = engine();
    let big = "z".repeat(tooncraft_doc::review::MAX_TEXT);
    let mut added = 0;
    while e.apply(Command::AddComment { frame: 0, author: "A".into(), text: big.clone() }).is_ok() {
        added += 1;
        assert!(added < 5000, "the total cap stops it");
    }
    assert!(e.project.review.text_bytes() <= tooncraft_doc::review::MAX_TEXT_TOTAL);
    assert!(matches!(e.apply(Command::ReplyToComment { id: 0, author: "B".into(), text: big.clone() }), Err(EngineError::Limit(_))));
}
