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
