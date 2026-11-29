//! Review: comments on frames and notes drawn over frames. Both are kept with the shot for the
//! people who review it and the artist who answers; neither is ever part of the picture, so no
//! render, export or thumbnail shows them (the renderer does not read this module).
//!
//! Every count and length here is capped ([`MAX_COMMENTS`], [`MAX_REPLIES`], [`MAX_TEXT`],
//! [`MAX_NOTES`], [`MAX_NOTE_POINTS`]) and [`Review::sanitized`] applies the caps to whatever a file
//! holds.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Most comments in a shot.
pub const MAX_COMMENTS: usize = 4096;
/// Most replies to one comment.
pub const MAX_REPLIES: usize = 256;
/// Longest comment or reply, in characters.
pub const MAX_TEXT: usize = 4000;
/// Longest author name, in characters.
pub const MAX_AUTHOR: usize = 80;
/// Most bytes of comment and reply text in a shot, all together (authors included).
pub const MAX_TEXT_TOTAL: usize = 4 << 20;
/// Most drawn note strokes in a shot.
pub const MAX_NOTES: usize = 8192;
/// Most points in one note stroke.
pub const MAX_NOTE_POINTS: usize = 8192;
/// Most note points in a shot, all strokes together (8 MB).
pub const MAX_NOTE_POINTS_TOTAL: usize = 1_000_000;
/// Widest note stroke, in canvas pixels.
pub const MAX_NOTE_WIDTH: f32 = 200.0;

/// A time read leniently: a missing or malformed time is the start of 1970 rather than an error,
/// so one bad comment cannot stop the shot from opening.
mod lenient_time {
    use chrono::{DateTime, Utc};
    use serde::{Deserialize, Deserializer};

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Raw {
        Text(String),
        Other(serde::de::IgnoredAny),
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<DateTime<Utc>, D::Error> {
        Ok(match Raw::deserialize(d)? {
            Raw::Text(t) => DateTime::parse_from_rfc3339(t.trim()).map(|t| t.with_timezone(&Utc)).unwrap_or_default(),
            Raw::Other(_) => DateTime::<Utc>::default(),
        })
    }
}

/// An answer to a comment.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reply {
    pub author: String,
    #[serde(default, deserialize_with = "lenient_time::deserialize")]
    pub at: DateTime<Utc>,
    pub text: String,
}

/// A comment on one frame of the shot, with its replies.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Comment {
    /// Stable within the shot (never reused).
    pub id: u64,
    /// 0-based shot frame.
    pub frame: u32,
    pub author: String,
    #[serde(default, deserialize_with = "lenient_time::deserialize")]
    pub at: DateTime<Utc>,
    pub text: String,
    /// Dealt with; kept so the history stays.
    #[serde(default)]
    pub resolved: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replies: Vec<Reply>,
}

/// A stroke drawn over a frame as a review note, in canvas pixels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub frame: u32,
    pub colour: [u8; 4],
    pub width: f32,
    pub points: Vec<(f32, f32)>,
}

/// The review of a shot.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Review {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub comments: Vec<Comment>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<Note>,
    /// The next comment id.
    #[serde(default)]
    pub next_id: u64,
}

/// `text` trimmed, without control characters except new lines, cut to `max` characters.
pub fn clean_text(text: &str, max: usize) -> String {
    text.trim().chars().filter(|c| *c == '\n' || !c.is_control()).take(max).collect()
}

/// An author name: one line, cut to [`MAX_AUTHOR`] characters; "Someone" when empty.
pub fn clean_author(author: &str) -> String {
    let a: String = author.trim().chars().filter(|c| !c.is_control()).take(MAX_AUTHOR).collect();
    if a.is_empty() { "Someone".into() } else { a }
}

impl Note {
    /// Finite points only, at most [`MAX_NOTE_POINTS`], width within 0.5..[`MAX_NOTE_WIDTH`].
    pub fn sanitized(mut self) -> Self {
        self.points.retain(|(x, y)| x.is_finite() && y.is_finite() && x.abs() < 1e7 && y.abs() < 1e7);
        self.points.truncate(MAX_NOTE_POINTS);
        self.width = if self.width.is_finite() { self.width.clamp(0.5, MAX_NOTE_WIDTH) } else { 4.0 };
        self
    }
}

impl Comment {
    pub fn sanitized(mut self) -> Self {
        self.author = clean_author(&self.author);
        self.text = clean_text(&self.text, MAX_TEXT);
        self.replies.truncate(MAX_REPLIES);
        for r in &mut self.replies {
            r.author = clean_author(&r.author);
            r.text = clean_text(&r.text, MAX_TEXT);
        }
        self
    }
}

impl Review {
    pub fn is_empty(&self) -> bool {
        self.comments.is_empty() && self.notes.is_empty()
    }

    /// The caps applied, frames past the shot's `length` dropped, ids made unique and
    /// `next_id` past every id.
    pub fn sanitized(mut self, length: u32) -> Self {
        self.comments.retain(|c| c.frame < length);
        self.comments.truncate(MAX_COMMENTS);
        self.comments = self.comments.into_iter().map(Comment::sanitized).collect();
        // all text together within MAX_TEXT_TOTAL: later replies, then later comments, are dropped
        let mut total = 0usize;
        self.comments.retain_mut(|c| {
            total += c.text.len() + c.author.len();
            if total > MAX_TEXT_TOTAL {
                return false;
            }
            c.replies.retain(|r| {
                total += r.text.len() + r.author.len();
                total <= MAX_TEXT_TOTAL
            });
            true
        });
        let mut seen = std::collections::BTreeSet::new();
        let mut next = self.next_id;
        for c in &mut self.comments {
            if !seen.insert(c.id) {
                while seen.contains(&next) {
                    next = next.saturating_add(1);
                }
                c.id = next;
                seen.insert(next);
            }
        }
        let top = self.comments.iter().map(|c| c.id.saturating_add(1)).max().unwrap_or(0);
        self.next_id = self.next_id.max(top).max(next);
        self.notes.retain(|n| n.frame < length);
        self.notes.truncate(MAX_NOTES);
        self.notes = self.notes.into_iter().map(Note::sanitized).filter(|n| !n.points.is_empty()).collect();
        let mut total = 0usize;
        self.notes.retain(|n| {
            total += n.points.len();
            total <= MAX_NOTE_POINTS_TOTAL
        });
        self
    }

    /// Bytes of comment and reply text, authors included (capped by [`MAX_TEXT_TOTAL`]).
    pub fn text_bytes(&self) -> usize {
        self.comments.iter().map(|c| c.text.len() + c.author.len() + c.replies.iter().map(|r| r.text.len() + r.author.len()).sum::<usize>()).sum()
    }

    /// Note points in the shot, all strokes together.
    pub fn note_points(&self) -> usize {
        self.notes.iter().map(|n| n.points.len()).sum()
    }

    /// Bytes the review holds (for the undo budget).
    pub fn memory_bytes(&self) -> u64 {
        let text: usize = self
            .comments
            .iter()
            .map(|c| c.text.len() + c.author.len() + 64 + c.replies.iter().map(|r| r.text.len() + r.author.len() + 48).sum::<usize>())
            .sum();
        (text + self.note_points() * 8 + self.notes.len() * 32) as u64
    }

    pub fn comment(&self, id: u64) -> Option<&Comment> {
        self.comments.iter().find(|c| c.id == id)
    }

    pub fn comment_mut(&mut self, id: u64) -> Option<&mut Comment> {
        self.comments.iter_mut().find(|c| c.id == id)
    }

    /// The comments on `frame`, oldest first.
    pub fn on_frame(&self, frame: u32) -> impl Iterator<Item = &Comment> {
        self.comments.iter().filter(move |c| c.frame == frame)
    }

    /// Frames with at least one open (unresolved) comment.
    pub fn open_frames(&self) -> std::collections::BTreeSet<u32> {
        self.comments.iter().filter(|c| !c.resolved).map(|c| c.frame).collect()
    }

    /// The note strokes over `frame`.
    pub fn notes_on(&self, frame: u32) -> impl Iterator<Item = &Note> {
        self.notes.iter().filter(move |n| n.frame == frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at() -> DateTime<Utc> {
        DateTime::from_timestamp(1_700_000_000, 0).unwrap_or_default()
    }

    fn comment(id: u64, frame: u32, text: &str) -> Comment {
        Comment { id, frame, author: "Ann".into(), at: at(), text: text.into(), resolved: false, replies: Vec::new() }
    }

    #[test]
    fn sanitize_caps_hostile_files() {
        let long = "x".repeat(MAX_TEXT + 50);
        let mut c = comment(3, 1, &long);
        c.author = "\u{7}".into();
        c.replies = vec![Reply { author: "B".into(), at: at(), text: "ok\u{0}".into() }; MAX_REPLIES + 5];
        let r = Review {
            comments: vec![c, comment(3, 2, "dup"), comment(9, 500, "past the end")],
            notes: vec![
                Note { frame: 0, colour: [255, 0, 0, 255], width: f32::NAN, points: vec![(1.0, 2.0), (f32::INFINITY, 0.0), (3.0, 4.0)] },
                Note { frame: 0, colour: [0; 4], width: 1e9, points: vec![(f32::NAN, 1.0)] },
                Note { frame: 99, colour: [0; 4], width: 1.0, points: vec![(1.0, 1.0)] },
            ],
            next_id: 0,
        }
        .sanitized(10);
        assert_eq!(r.comments.len(), 2, "the comment past the end is dropped");
        assert_eq!(r.comments[0].text.chars().count(), MAX_TEXT);
        assert_eq!(r.comments[0].author, "Someone");
        assert_eq!(r.comments[0].replies.len(), MAX_REPLIES);
        assert_eq!(r.comments[0].replies[0].text, "ok");
        assert_ne!(r.comments[0].id, r.comments[1].id, "ids are made unique");
        assert!(r.next_id > r.comments.iter().map(|c| c.id).max().unwrap_or(0));
        assert_eq!(r.notes.len(), 1, "empty and out-of-shot notes are dropped");
        assert_eq!(r.notes[0].points, vec![(1.0, 2.0), (3.0, 4.0)]);
        assert_eq!(r.notes[0].width, 4.0);
    }

    #[test]
    fn all_text_together_is_capped_and_bad_times_do_not_fail_the_load() {
        let big = "y".repeat(MAX_TEXT);
        let r = Review { comments: (0..2000).map(|i| comment(i, 0, &big)).collect(), notes: Vec::new(), next_id: 2000 }.sanitized(10);
        assert!(r.text_bytes() <= MAX_TEXT_TOTAL);
        assert!(r.comments.len() < 2000 && !r.comments.is_empty());
        let json = r#"{"comments":[{"id":1,"frame":0,"author":"A","at":"not a time","text":"t"},{"id":2,"frame":0,"author":"B","at":5,"text":"u"},{"id":3,"frame":0,"author":"C","text":"v"}]}"#;
        let back: Review = serde_json::from_str(json).unwrap_or_default();
        assert_eq!(back.comments.len(), 3, "the comments load with a default time");
        assert_eq!(back.comments[0].at, DateTime::<Utc>::default());
    }

    #[test]
    fn open_frames_skip_resolved_comments() {
        let mut r = Review { comments: vec![comment(0, 2, "a"), comment(1, 5, "b")], notes: Vec::new(), next_id: 2 };
        r.comments[0].resolved = true;
        assert_eq!(r.open_frames().into_iter().collect::<Vec<_>>(), vec![5]);
        assert_eq!(r.on_frame(2).count(), 1);
    }

    #[test]
    fn round_trips_through_json() {
        let mut r = Review { comments: vec![comment(0, 1, "line two\nis here")], notes: Vec::new(), next_id: 1 };
        r.comments[0].replies.push(Reply { author: "Bo".into(), at: at(), text: "fixed".into() });
        let s = serde_json::to_string(&r).unwrap_or_default();
        let back: Review = serde_json::from_str(&s).unwrap_or_default();
        assert_eq!(back, r);
    }
}
