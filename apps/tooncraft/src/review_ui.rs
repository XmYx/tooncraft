//! The Review panel and the review pen: comments on frames (with replies, resolving and
//! removing) and notes drawn over frames. Notes show over the canvas only; no export, render or
//! thumbnail includes them. Frames with open comments get a mark on the timeline ruler.

use egui::{Color32, Pos2, Stroke};
use tooncraft_engine::Command;

use crate::app::ToonApp;

pub struct ReviewUi {
    /// Drag on the canvas to draw review notes instead of using the tool.
    pub pen: bool,
    /// Show the notes over the canvas.
    pub show: bool,
    pub colour: [u8; 4],
    pub width: f32,
    /// The note being drawn (canvas pixels) and the frame it is over.
    path: Vec<(f32, f32)>,
    path_frame: u32,
    /// The new comment being written.
    pub draft: String,
    /// Replies being written, by comment id.
    replies: std::collections::BTreeMap<u64, String>,
    /// List the comments of every frame, not just the current one.
    pub every_frame: bool,
    /// Show resolved comments too.
    pub resolved: bool,
}

impl Default for ReviewUi {
    fn default() -> Self {
        Self {
            pen: false,
            show: true,
            colour: [235, 40, 60, 255],
            width: 3.0,
            path: Vec::new(),
            path_frame: 0,
            draft: String::new(),
            replies: Default::default(),
            every_frame: false,
            resolved: false,
        }
    }
}

/// The reviewer's name (from the preferences, else the account's name).
pub fn author(app: &ToonApp) -> String {
    let n = app.preferences.prefs.name.trim();
    if !n.is_empty() {
        return n.to_string();
    }
    ["USER", "USERNAME"].iter().find_map(|v| std::env::var(v).ok().filter(|s| !s.trim().is_empty())).unwrap_or_default()
}

/// The review pen on the canvas: drag to draw a note, click to put a dot. `at` is the pointer
/// in canvas pixels.
pub fn input(app: &mut ToonApp, at: Option<(f32, f32)>, resp: &egui::Response) {
    // a stroke left over from a frame change or the pen switched off is dropped
    if !app.review.path.is_empty() && app.review.path_frame != app.frame {
        app.review.path.clear();
    }
    if let Some(p) = at {
        if resp.drag_started() {
            app.review.path = vec![p];
            app.review.path_frame = app.frame;
        } else if resp.dragged()
            && app.review.path.last().is_none_or(|l| (l.0 - p.0).hypot(l.1 - p.1) > 1.0 / app.view.zoom.max(0.01))
            && app.review.path.len() < tooncraft_doc::review::MAX_NOTE_POINTS
        {
            app.review.path.push(p);
        }
        if resp.clicked() {
            app.review.path = vec![p];
            app.review.path_frame = app.frame;
        }
    }
    if resp.drag_stopped() || resp.clicked() {
        let points = std::mem::take(&mut app.review.path);
        if !points.is_empty() {
            let (frame, colour, width) = (app.review.path_frame, app.review.colour, app.review.width);
            app.run(Command::AddReviewNote { frame, points, colour, width });
        }
    }
}

/// The notes over the current frame, and the one being drawn.
pub fn overlay(painter: &egui::Painter, app: &ToonApp, to_screen: &dyn Fn(f32, f32) -> Pos2) {
    if !app.review.show && !app.review.pen {
        return;
    }
    let zoom = app.view.zoom.max(0.01);
    let draw = |pts: &[(f32, f32)], c: [u8; 4], w: f32| {
        let col = Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]);
        let line: Vec<Pos2> = pts.iter().map(|p| to_screen(p.0, p.1)).collect();
        let w = (w * zoom).max(1.0);
        match line.as_slice() {
            [one] => painter.circle_filled(*one, w * 0.5 + 1.0, col),
            _ => painter.add(egui::Shape::line(line, Stroke::new(w, col))),
        };
    };
    for n in app.engine.project.review.notes_on(app.frame) {
        draw(&n.points, n.colour, n.width);
    }
    if !app.review.path.is_empty() && app.review.pen && app.review.path_frame == app.frame {
        draw(&app.review.path, app.review.colour, app.review.width);
    }
}

/// Marks on the timeline ruler for frames with open comments (`cell_w` pixels per frame from
/// `first`).
pub fn paint_marks(app: &ToonApp, painter: &egui::Painter, ruler: egui::Rect, frames_left: f32, first: u32, cols: u32, cell_w: f32) {
    let col = crate::theme::palette(app.light_theme).warn;
    for f in app.engine.project.review.open_frames().range(first..first.saturating_add(cols)) {
        let x = frames_left + (f - first) as f32 * cell_w + cell_w * 0.5;
        painter.circle_filled(egui::pos2(x, ruler.bottom() - 4.0), 3.0, col);
    }
}

fn local_time(at: &chrono::DateTime<chrono::Utc>) -> String {
    at.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string()
}

fn comment(app: &mut ToonApp, ui: &mut egui::Ui, id: u64) {
    let Some(c) = app.engine.project.review.comment(id).cloned() else { return };
    ui.horizontal(|ui| {
        if ui.small_button(tlf!("Frame {n}", n = c.frame + 1)).on_hover_text(tl!("Go to the frame")).clicked() {
            app.playback.stop();
            app.frame = c.frame;
        }
        ui.strong(&c.author);
        ui.weak(local_time(&c.at));
    });
    if c.resolved {
        ui.weak(&c.text);
    } else {
        ui.label(&c.text);
    }
    for r in &c.replies {
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            ui.strong(&r.author);
            ui.weak(local_time(&r.at));
        });
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            ui.label(&r.text);
        });
    }
    let mut reply = app.review.replies.remove(&id).unwrap_or_default();
    let mut send = false;
    let n = id + 1;
    let named = |r: egui::Response, role: egui::Role, name: String| {
        r.widget_info(|| egui::WidgetInfo::labeled(role, true, name.clone()));
        r
    };
    ui.horizontal(|ui| {
        let r = ui.add(egui::TextEdit::singleline(&mut reply).hint_text(tl!("Reply")).desired_width(170.0));
        let name = tlf!("Reply to comment {n}", n = n).to_string();
        r.widget_info(|| {
            let mut info = egui::WidgetInfo::text_edit(true, "", &reply, "");
            info.label = Some(name.clone());
            info
        });
        send |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let b = ui.add_enabled(!reply.trim().is_empty(), egui::Button::new(tl!("Send")));
        send |= named(b, egui::Role::Button, tlf!("Send reply to comment {n}", n = n).to_string()).clicked();
    });
    ui.horizontal(|ui| {
        let mut done = c.resolved;
        let r = ui.checkbox(&mut done, tl!("Resolved"));
        if named(r, egui::Role::CheckBox, tlf!("Resolved comment {n}", n = n).to_string()).changed() {
            app.run(Command::ResolveComment { id, resolved: done });
        }
        let r = ui.small_button(tl!("Remove"));
        if named(r, egui::Role::Button, tlf!("Remove comment {n}", n = n).to_string()).clicked() {
            app.run(Command::RemoveComment { id });
        }
    });
    if send && !reply.trim().is_empty() {
        let author = author(app);
        if app.run(Command::ReplyToComment { id, author, text: std::mem::take(&mut reply) }) {
            app.set_status(tl!("Reply added"));
        }
    }
    if !reply.is_empty() {
        app.review.replies.insert(id, reply);
    }
}

/// Add the draft as a comment on the current frame.
pub fn add_draft(app: &mut ToonApp) {
    let text = std::mem::take(&mut app.review.draft);
    let (frame, author) = (app.frame, author(app));
    if !app.run(Command::AddComment { frame, author, text: text.clone() }) {
        app.review.draft = text;
    }
}

pub fn panel(app: &mut ToonApp, ui: &mut egui::Ui) {
    ui.horizontal_wrapped(|ui| {
        ui.toggle_value(&mut app.review.pen, tl!("Review Pen")).on_hover_text(tl!("Draw notes over the frame; they are never exported"));
        ui.checkbox(&mut app.review.show, tl!("Show Review Notes"));
        let mut c = app.review.colour;
        let l = ui.label(tl!("Note colour"));
        if ui.color_edit_button_srgba_unmultiplied(&mut c).labelled_by(l.id).changed() {
            app.review.colour = c;
        }
        let l = ui.label(tl!("Note width"));
        ui.add(egui::DragValue::new(&mut app.review.width).range(0.5..=tooncraft_doc::review::MAX_NOTE_WIDTH).speed(0.1).suffix(tl!(" px"))).labelled_by(l.id);
    });
    let here = app.engine.project.review.notes_on(app.frame).count();
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(here > 0, egui::Button::new(tl!("Clear Notes on This Frame"))).clicked() {
            app.run(Command::ClearReviewNotes { frame: Some(app.frame) });
        }
        let any = !app.engine.project.review.notes.is_empty();
        if ui.add_enabled(any, egui::Button::new(tl!("Clear Every Note"))).clicked() {
            app.run(Command::ClearReviewNotes { frame: None });
        }
    });
    ui.separator();
    let l = ui.label(tlf!("Comment on frame {n}", n = app.frame + 1));
    ui.add(egui::TextEdit::multiline(&mut app.review.draft).desired_rows(2).desired_width(f32::INFINITY)).labelled_by(l.id);
    if ui.add_enabled(!app.review.draft.trim().is_empty(), egui::Button::new(tl!("Add Comment"))).clicked() {
        add_draft(app);
    }
    ui.horizontal(|ui| {
        ui.checkbox(&mut app.review.every_frame, tl!("Every frame"));
        ui.checkbox(&mut app.review.resolved, tl!("Show resolved"));
    });
    ui.separator();
    let frame = app.frame;
    let (all, resolved) = (app.review.every_frame, app.review.resolved);
    let ids: Vec<u64> = app.engine.project.review.comments.iter().filter(|c| (all || c.frame == frame) && (resolved || !c.resolved)).map(|c| c.id).collect();
    if ids.is_empty() {
        ui.weak(if all { tl!("No comments in this shot.") } else { tl!("No comments on this frame.") });
        return;
    }
    egui::ScrollArea::vertical().id_salt("review-comments").show(ui, |ui| {
        for id in ids {
            ui.push_id(("comment", id), |ui| comment(app, ui, id));
            ui.separator();
        }
    });
}

/// Put the playhead on the next (or previous) frame with an open comment.
pub fn jump(app: &mut ToonApp, forward: bool) {
    let open = app.engine.project.review.open_frames();
    let target = if forward { open.range(app.frame + 1..).next().copied() } else { open.range(..app.frame).next_back().copied() };
    match target {
        Some(f) => {
            app.playback.stop();
            app.frame = f;
        }
        None => app.set_status(tl!("No more open comments")),
    }
}
