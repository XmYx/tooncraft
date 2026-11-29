//! The review commands: comments on frames (with replies, resolving and editing) and notes drawn
//! over frames. Each is one undo step. Review notes are kept out of every render and export
//! because the renderer never reads [`tooncraft_doc::review`].

use tooncraft_doc::review::{self, Comment, MAX_COMMENTS, MAX_NOTE_POINTS_TOTAL, MAX_NOTES, MAX_REPLIES, MAX_TEXT, MAX_TEXT_TOTAL, Note, Reply};

use crate::undo::{Entry, Part};
use crate::{Engine, EngineError, Result};

/// Change the review with `f` as one undo step labelled `label` (nothing is recorded when `f`
/// fails or changes nothing).
fn change(e: &mut Engine, label: &str, f: impl FnOnce(&mut review::Review) -> Result<()>) -> Result<()> {
    let before = e.project.review.clone();
    f(&mut e.project.review).inspect_err(|_| e.project.review = before.clone())?;
    if e.project.review != before {
        e.push(Entry { label: label.into(), parts: vec![Part::Review(Box::new(before))] });
    }
    Ok(())
}

fn text(t: &str) -> Result<String> {
    let t = review::clean_text(t, MAX_TEXT);
    if t.is_empty() { Err(EngineError::EmptyComment) } else { Ok(t) }
}

pub(crate) fn add_comment(e: &mut Engine, frame: u32, author: &str, t: &str) -> Result<()> {
    let t = text(t)?;
    let author = review::clean_author(author);
    change(e, "Comment", |r| {
        if r.comments.len() >= MAX_COMMENTS || r.text_bytes() + t.len() + author.len() > MAX_TEXT_TOTAL {
            return Err(EngineError::Limit("comments"));
        }
        let id = r.next_id;
        r.next_id = r.next_id.saturating_add(1);
        r.comments.push(Comment { id, frame, author, at: chrono::Utc::now(), text: t, resolved: false, replies: Vec::new() });
        Ok(())
    })
}

pub(crate) fn reply(e: &mut Engine, id: u64, author: &str, t: &str) -> Result<()> {
    let t = text(t)?;
    let author = review::clean_author(author);
    change(e, "Reply", |r| {
        if r.text_bytes() + t.len() + author.len() > MAX_TEXT_TOTAL {
            return Err(EngineError::Limit("comment text"));
        }
        let c = r.comment_mut(id).ok_or(EngineError::NoComment(id))?;
        if c.replies.len() >= MAX_REPLIES {
            return Err(EngineError::Limit("replies"));
        }
        c.replies.push(Reply { author, at: chrono::Utc::now(), text: t });
        Ok(())
    })
}

pub(crate) fn edit(e: &mut Engine, id: u64, t: &str) -> Result<()> {
    let t = text(t)?;
    change(e, "Edit comment", |r| {
        let old = r.comment(id).ok_or(EngineError::NoComment(id))?.text.len();
        if r.text_bytes() - old + t.len() > MAX_TEXT_TOTAL {
            return Err(EngineError::Limit("comment text"));
        }
        r.comment_mut(id).ok_or(EngineError::NoComment(id))?.text = t;
        Ok(())
    })
}

pub(crate) fn resolve(e: &mut Engine, id: u64, resolved: bool) -> Result<()> {
    change(e, if resolved { "Resolve comment" } else { "Reopen comment" }, |r| {
        r.comment_mut(id).ok_or(EngineError::NoComment(id))?.resolved = resolved;
        Ok(())
    })
}

pub(crate) fn remove(e: &mut Engine, id: u64) -> Result<()> {
    change(e, "Remove comment", |r| {
        let i = r.comments.iter().position(|c| c.id == id).ok_or(EngineError::NoComment(id))?;
        r.comments.remove(i);
        Ok(())
    })
}

pub(crate) fn add_note(e: &mut Engine, frame: u32, points: Vec<(f32, f32)>, colour: [u8; 4], width: f32) -> Result<()> {
    let note = Note { frame, colour, width, points }.sanitized();
    if note.points.is_empty() {
        return Ok(());
    }
    change(e, "Review note", |r| {
        if r.notes.len() >= MAX_NOTES || r.note_points() + note.points.len() > MAX_NOTE_POINTS_TOTAL {
            return Err(EngineError::Limit("review notes"));
        }
        r.notes.push(note);
        Ok(())
    })
}

pub(crate) fn clear_notes(e: &mut Engine, frame: Option<u32>) -> Result<()> {
    change(e, "Clear review notes", |r| {
        r.notes.retain(|n| frame.is_some_and(|f| n.frame != f));
        Ok(())
    })
}
