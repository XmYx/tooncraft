//! The rigging tool (B): lay deformers on the current layer's drawings and pose them.
//!
//! - **Build:** click to drop the points of a new bone chain, curve or envelope (or Shift+Enter
//!   at the keyboard pen), then Enter or Finish Deformer makes it (Escape drops them); Fit to Drawing lays one over the drawing at
//!   once. Dragging a point of the chosen deformer moves its rest position.
//! - **Pose:** dragging a point keys the deformer at this frame. On a bone chain a joint turns
//!   the bones below it about the joint above (lengths kept); Shift+drag moves it freely.
//!
//! The chosen point's position can be typed in the options, so everything works from the
//! keyboard. Every change is one command, one undo step.

use egui::{Color32, Pos2, Stroke};
use tooncraft_doc::deform::{DeformKind, Deformer, MAX_POINTS};
use tooncraft_engine::Command;
use tooncraft_raster::select::Affine;

use crate::app::ToonApp;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Lay out deformers: their rest points.
    Build,
    /// Key the chosen deformer's points at this frame.
    #[default]
    Pose,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RigTool {
    pub mode: Mode,
    /// The kind of the next deformer.
    pub kind: DeformKind,
    /// The chosen deformer of the current layer.
    pub chosen: Option<usize>,
    /// The chosen point of it.
    pub point: Option<usize>,
    /// Points of a deformer being built (drawing pixels).
    pub pending: Vec<(f32, f32)>,
    /// A point being dragged: (point, where the points are now).
    pub drag: Option<(usize, Vec<(f32, f32)>)>,
    /// The layer the choice belongs to.
    pub layer: Option<usize>,
}

impl Default for RigTool {
    fn default() -> Self {
        Self { mode: Mode::Pose, kind: DeformKind::Bone, chosen: None, point: None, pending: Vec::new(), drag: None, layer: None }
    }
}

pub fn kind_name(k: DeformKind) -> String {
    match k {
        DeformKind::Bone => tl!("Bone chain"),
        DeformKind::Curve => tl!("Curve"),
        DeformKind::Envelope => tl!("Envelope"),
    }
    .to_string()
}

/// Drawing pixels → canvas pixels for the current layer and frame.
fn to_canvas(app: &ToonApp) -> Affine {
    app.engine.project.layer_transform(app.layer, app.frame)
}

fn deformers(app: &ToonApp) -> &[Deformer] {
    app.engine.project.layers.get(app.layer).map(|l| l.deformers.as_slice()).unwrap_or(&[])
}

fn chosen(app: &ToonApp) -> Option<(usize, &Deformer)> {
    let i = app.aids.rig.chosen?;
    deformers(app).get(i).map(|d| (i, d))
}

/// The chosen deformer's points as the mode shows them (rest in Build, posed in Pose).
fn shown_points(app: &ToonApp) -> Option<Vec<(f32, f32)>> {
    let (_, d) = chosen(app)?;
    Some(match app.aids.rig.mode {
        Mode::Build => d.rest.clone(),
        Mode::Pose => d.points_at(app.frame),
    })
}

/// Drop the choice, the drag and the pending points when the layer changes; keep the choice in
/// range.
pub fn sync(app: &mut ToonApp) {
    let n = deformers(app).len();
    let layer = app.layer;
    let r = &mut app.aids.rig;
    if r.layer != Some(layer) {
        *r = RigTool { mode: r.mode, kind: r.kind, layer: Some(layer), chosen: (n > 0).then_some(0), ..Default::default() };
    }
    if r.chosen.is_some_and(|c| c >= n) {
        r.chosen = n.checked_sub(1);
        r.point = None;
        r.drag = None;
    }
    if r.chosen.is_none() && n > 0 {
        r.chosen = Some(0);
    }
}

/// Write `points` for the chosen deformer: its rest (Build) or a key at this frame (Pose).
fn commit(app: &mut ToonApp, points: Vec<(f32, f32)>) -> bool {
    let Some((index, _)) = chosen(app) else { return false };
    let (layer, frame) = (app.layer, app.frame);
    match app.aids.rig.mode {
        Mode::Build => app.run(Command::SetDeformer { layer, index, name: None, reach: None, enabled: None, rest: Some(points) }),
        Mode::Pose => app.run(Command::SetDeformerKey { layer, index, frame, points, ease: Default::default() }),
    }
}

/// Make the pending points a deformer; refused (with the reason in the status bar) when they do
/// not make one.
pub fn finish(app: &mut ToonApp) -> bool {
    let points = std::mem::take(&mut app.aids.rig.pending);
    if points.is_empty() {
        return false;
    }
    let kind = app.aids.rig.kind;
    let ok = app.run(Command::AddDeformer { layer: app.layer, kind, points, name: None, reach: None });
    if ok {
        let n = deformers(app).len();
        app.aids.rig.chosen = n.checked_sub(1);
        app.aids.rig.point = None;
    }
    ok
}

/// A deformer of the chosen kind laid over the painted part of the current drawing: a bone
/// chain of three joints along its longer side, a curve along it, or an envelope round it.
pub fn fit_points(app: &ToonApp, kind: DeformKind) -> Option<Vec<(f32, f32)>> {
    let p = &app.engine.project;
    let s = p.drawing(p.drawing_at(app.layer, app.frame)?)?;
    let (x0, y0, x1, y1) = tooncraft_raster::deform::paint_extent(s)?;
    let (x0, y0, x1, y1) = (x0 as f32, y0 as f32, x1 as f32, y1 as f32);
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let along = |t: f32| if x1 - x0 >= y1 - y0 { (x0 + (x1 - x0) * t, cy) } else { (cx, y0 + (y1 - y0) * t) };
    Some(match kind {
        DeformKind::Bone => vec![along(0.0), along(0.5), along(1.0)],
        DeformKind::Curve => vec![along(0.0), along(1.0 / 3.0), along(2.0 / 3.0), along(1.0)],
        DeformKind::Envelope => vec![(x0, y0), (cx, y0), (x1, y0), (x1, cy), (x1, y1), (cx, y1), (x0, y1), (x0, cy)],
    })
}

/// Turn joints `from..` of a bone chain about joint `from - 1` so joint `from` points at `to`
/// (lengths kept); the root moves the whole chain.
fn swing(points: &mut [(f32, f32)], from: usize, to: (f32, f32)) {
    let Some(&at) = points.get(from) else { return };
    let Some(pivot) = from.checked_sub(1).and_then(|i| points.get(i).copied()) else {
        let (dx, dy) = (to.0 - at.0, to.1 - at.1);
        for p in points.iter_mut() {
            *p = (p.0 + dx, p.1 + dy);
        }
        return;
    };
    let a0 = (at.1 - pivot.1).atan2(at.0 - pivot.0);
    let a1 = (to.1 - pivot.1).atan2(to.0 - pivot.0);
    let (s, c) = (a1 - a0).sin_cos();
    for p in points.iter_mut().skip(from) {
        let (dx, dy) = (p.0 - pivot.0, p.1 - pivot.1);
        *p = (pivot.0 + dx * c - dy * s, pivot.1 + dx * s + dy * c);
    }
}

/// Move point `i` of the chosen deformer to `to` (drawing pixels), the way the mode moves it.
fn moved(app: &ToonApp, mut points: Vec<(f32, f32)>, i: usize, to: (f32, f32), free: bool) -> Vec<(f32, f32)> {
    let bone = chosen(app).is_some_and(|(_, d)| d.kind == DeformKind::Bone);
    if app.aids.rig.mode == Mode::Pose && bone && !free {
        swing(&mut points, i, to);
    } else if let Some(p) = points.get_mut(i) {
        *p = to;
    }
    points
}

/// The chosen deformer's point nearest canvas position `c`, within `reach` canvas pixels.
fn hit(app: &ToonApp, c: (f32, f32), reach: f32) -> Option<usize> {
    let fwd = to_canvas(app);
    let pts = shown_points(app)?;
    pts.iter()
        .enumerate()
        .map(|(i, p)| {
            let q = fwd.apply(p.0, p.1);
            (i, ((q.0 - c.0).powi(2) + (q.1 - c.1).powi(2)).sqrt())
        })
        .filter(|(_, d)| *d <= reach)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// Canvas input: `at` is the pointer and `press` where the button went down, in canvas pixels;
/// `reach` is the pick distance in canvas pixels. A drag picks its point where it was pressed
/// (by the time a drag starts the pointer has already moved).
pub fn input(app: &mut ToonApp, at: Option<(f32, f32)>, press: Option<(f32, f32)>, resp: &egui::Response, shift: bool, reach: f32) {
    sync(app);
    let Some(inv) = to_canvas(app).inverse() else { return };
    let Some(c) = at else { return };
    let local = inv.apply(c.0, c.1);
    if resp.drag_started() {
        app.aids.rig.drag = hit(app, press.unwrap_or(c), reach).and_then(|i| shown_points(app).map(|p| (i, p)));
        if let Some((i, _)) = app.aids.rig.drag {
            app.aids.rig.point = Some(i);
        }
    } else if resp.dragged()
        && let Some((i, _)) = app.aids.rig.drag
        && let Some(start) = shown_points(app)
    {
        let now = moved(app, start, i, local, shift);
        app.aids.rig.drag = Some((i, now));
    }
    if resp.drag_stopped()
        && let Some((_, points)) = app.aids.rig.drag.take()
    {
        commit(app, points);
    } else if resp.clicked() {
        if let Some(i) = hit(app, c, reach) {
            app.aids.rig.point = Some(i);
        } else if app.aids.rig.mode == Mode::Build {
            if app.aids.rig.pending.len() < MAX_POINTS {
                app.aids.rig.pending.push(local);
            }
        } else if deformers(app).is_empty() {
            app.set_status(tl!("No deformers on this layer: lay one out in Build mode"));
        }
    }
}

/// Escape while the tool is active drops the drag, or else the pending points.
pub fn keys(app: &mut ToonApp, ctx: &egui::Context) {
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        let r = &mut app.aids.rig;
        if r.drag.take().is_none() {
            r.pending.clear();
        }
    }
}

/// Enter on the canvas (the keyboard pen at canvas position `at`): finish the pending deformer;
/// in Build mode with nothing pending, or with Shift, drop a point at the pen instead.
pub fn enter(app: &mut ToonApp, at: (f32, f32), shift: bool) {
    let build = app.aids.rig.mode == Mode::Build;
    if build && (shift || app.aids.rig.pending.is_empty()) {
        if let Some(inv) = to_canvas(app).inverse()
            && app.aids.rig.pending.len() < MAX_POINTS
        {
            app.aids.rig.pending.push(inv.apply(at.0, at.1));
            app.set_status(tl!("Point dropped: Shift+Enter drops another, Enter finishes"));
        }
    } else if !app.aids.rig.pending.is_empty() {
        finish(app);
    }
}

fn shape(painter: &egui::Painter, kind: DeformKind, pts: &[Pos2], st: Stroke) {
    match kind {
        DeformKind::Bone => {
            for w in pts.windows(2) {
                // a bone: a long diamond from joint to joint
                let (a, b) = (w[0], w[1]);
                let d = b - a;
                let n = egui::vec2(-d.y, d.x).normalized() * (d.length() * 0.08).clamp(2.0, 10.0);
                let m = a + d * 0.2;
                painter.add(egui::Shape::closed_line(vec![a, m + n, b, m - n], st));
            }
        }
        DeformKind::Curve => {
            for seg in pts.windows(4).step_by(3) {
                let curve = egui::epaint::CubicBezierShape::from_points_stroke([seg[0], seg[1], seg[2], seg[3]], false, Color32::TRANSPARENT, st);
                painter.add(curve);
                painter.line_segment([seg[0], seg[1]], Stroke::new(1.0, st.color.gamma_multiply(0.5)));
                painter.line_segment([seg[2], seg[3]], Stroke::new(1.0, st.color.gamma_multiply(0.5)));
            }
        }
        DeformKind::Envelope => {
            painter.add(egui::Shape::closed_line(pts.to_vec(), st));
        }
    }
}

/// The current layer's deformers (the chosen one bright, its points as handles), the points of
/// one being built and the drag.
pub fn overlay(painter: &egui::Painter, app: &ToonApp, to_screen: &dyn Fn(f32, f32) -> Pos2, accent: Color32) {
    let t = to_canvas(app);
    let screen = |p: &(f32, f32)| {
        let q = t.apply(p.0, p.1);
        to_screen(q.0, q.1)
    };
    let r = &app.aids.rig;
    for (i, d) in deformers(app).iter().enumerate() {
        let on = r.chosen == Some(i);
        let pts = match (&r.drag, on, r.mode) {
            (Some((_, p)), true, _) => p.clone(),
            (_, _, Mode::Build) => d.rest.clone(),
            _ => d.points_at(app.frame),
        };
        let colour = if on { accent } else { accent.gamma_multiply(0.4) };
        let sp: Vec<Pos2> = pts.iter().map(screen).collect();
        shape(painter, d.kind, &sp, Stroke::new(if on { 1.5 } else { 1.0 }, colour));
        if on {
            for (k, p) in sp.iter().enumerate() {
                let size = if r.point == Some(k) { 9.0 } else { 6.0 };
                painter.circle_filled(*p, size / 2.0, colour);
                painter.circle_stroke(*p, size / 2.0, Stroke::new(1.0, Color32::BLACK));
            }
        }
    }
    if !r.pending.is_empty() {
        let sp: Vec<Pos2> = r.pending.iter().map(screen).collect();
        shape(painter, r.kind, &sp, Stroke::new(1.0, accent));
        for p in &sp {
            painter.circle_stroke(*p, 4.0, Stroke::new(1.5, accent));
        }
    }
}

/// The tool's options: the mode, building, the chosen deformer and its point.
pub fn options(app: &mut ToonApp, ui: &mut egui::Ui) {
    sync(app);
    let mode = app.aids.rig.mode;
    for (m, label) in [(Mode::Build, tl!("Build")), (Mode::Pose, tl!("Pose"))] {
        if ui.selectable_label(mode == m, label).clicked() {
            app.aids.rig.mode = m;
            app.aids.rig.drag = None;
        }
    }
    ui.separator();
    if app.aids.rig.mode == Mode::Build {
        build_options(app, ui);
        ui.separator();
    }
    let names: Vec<String> = deformers(app).iter().map(|d| d.name.clone()).collect();
    if names.is_empty() {
        if app.aids.rig.mode == Mode::Pose {
            ui.label(tl!("No deformers on this layer: lay one out in Build mode"));
        }
        return;
    }
    let Some(index) = app.aids.rig.chosen else { return };
    let l = ui.label(tl!("Deformer"));
    let mut pick = index;
    egui::ComboBox::from_id_salt("rig-chosen")
        .selected_text(names.get(index).cloned().unwrap_or_default())
        .show_ui(ui, |ui| {
            for (i, n) in names.iter().enumerate() {
                ui.selectable_value(&mut pick, i, n);
            }
        })
        .response
        .labelled_by(l.id);
    if pick != index {
        app.aids.rig.chosen = Some(pick);
        app.aids.rig.point = None;
    }
    deformer_options(app, ui, pick);
    ui.separator();
    point_options(app, ui);
}

fn build_options(app: &mut ToonApp, ui: &mut egui::Ui) {
    let l = ui.label(tl!("New"));
    let mut kind = app.aids.rig.kind;
    egui::ComboBox::from_id_salt("rig-kind")
        .selected_text(kind_name(kind))
        .show_ui(ui, |ui| {
            for k in DeformKind::ALL {
                ui.selectable_value(&mut kind, k, kind_name(k));
            }
        })
        .response
        .labelled_by(l.id);
    app.aids.rig.kind = kind;
    if ui.button(tl!("Fit to Drawing")).on_hover_text(tl!("Lay a deformer of this kind over the drawing")).clicked() {
        match fit_points(app, kind) {
            Some(p) => {
                app.aids.rig.pending = p;
                finish(app);
            }
            None => app.set_status(tl!("There is no drawing here to rig")),
        }
    }
    let n = app.aids.rig.pending.len();
    if n > 0 {
        if ui.button(tlf!("Finish Deformer ({n} points)", n = n)).clicked() {
            finish(app);
        }
        if ui.button(tl!("Drop Points")).clicked() {
            app.aids.rig.pending.clear();
        }
    } else {
        ui.label(tl!("Click to drop points (Shift+Enter at the keyboard pen), Enter to finish"));
    }
}

fn deformer_options(app: &mut ToonApp, ui: &mut egui::Ui, index: usize) {
    let (layer, frame) = (app.layer, app.frame);
    let Some((_, d)) = chosen(app) else { return };
    let (enabled, reach, keyed) = (d.enabled, d.reach, d.keys.iter().any(|k| k.frame == frame));
    let mut on = enabled;
    if ui.checkbox(&mut on, tl!("On")).changed() {
        app.run(Command::SetDeformer { layer, index, name: None, reach: None, enabled: Some(on), rest: None });
    }
    let l = ui.label(tl!("Reach"));
    let mut r = reach;
    let resp = ui.add(egui::DragValue::new(&mut r).range(0.0..=5000.0).suffix(" px")).labelled_by(l.id).on_hover_text(tl!("0: the whole drawing"));
    if (resp.lost_focus() || resp.drag_stopped()) && (r - reach).abs() > 1e-3 {
        app.run(Command::SetDeformer { layer, index, name: None, reach: Some(r), enabled: None, rest: None });
    }
    if keyed && app.aids.rig.mode == Mode::Pose && ui.button(tl!("Remove Pose Key")).clicked() {
        app.run(Command::RemoveDeformerKey { layer, index, frame });
    }
    if ui.button(tl!("Delete Deformer")).clicked() && app.run(Command::RemoveDeformer { layer, index }) {
        app.aids.rig.point = None;
    }
}

/// The chosen point, from the keyboard: choose it, type where it goes.
fn point_options(app: &mut ToonApp, ui: &mut egui::Ui) {
    let Some(points) = shown_points(app) else { return };
    let count = points.len();
    if count == 0 {
        return;
    }
    if ui.button(tl!("Previous Point")).clicked() {
        app.aids.rig.point = Some(app.aids.rig.point.map(|p| (p + count - 1) % count).unwrap_or(count - 1));
    }
    if ui.button(tl!("Next Point")).clicked() {
        app.aids.rig.point = Some(app.aids.rig.point.map(|p| (p + 1) % count).unwrap_or(0));
    }
    let Some(i) = app.aids.rig.point.filter(|p| *p < count) else {
        ui.label(tl!("Drag a point; Shift+drag moves a joint freely"));
        return;
    };
    let Some(&(px, py)) = points.get(i) else { return };
    ui.label(tlf!("Point {n}", n = i + 1));
    let (mut x, mut y) = (px, py);
    let lx = ui.label(tl!("Point X"));
    let rx = ui.add(egui::DragValue::new(&mut x).speed(1.0)).labelled_by(lx.id);
    let ly = ui.label(tl!("Point Y"));
    let ry = ui.add(egui::DragValue::new(&mut y).speed(1.0)).labelled_by(ly.id);
    let done = rx.lost_focus() || rx.drag_stopped() || ry.lost_focus() || ry.drag_stopped();
    if done && ((x - px).abs() > 1e-3 || (y - py).abs() > 1e-3) {
        let free = ui.input(|i| i.modifiers.shift);
        let next = moved(app, points, i, (x, y), free);
        commit(app, next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swinging_a_joint_keeps_the_bone_lengths_and_the_root_moves_all() {
        let mut p = vec![(0.0, 0.0), (10.0, 0.0), (20.0, 0.0)];
        swing(&mut p, 1, (0.0, 10.0));
        let close = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3;
        assert!(close(p[1], (0.0, 10.0)) && close(p[2], (0.0, 20.0)), "{p:?}");
        swing(&mut p, 0, (5.0, 5.0));
        assert!(close(p[0], (5.0, 5.0)) && close(p[2], (5.0, 25.0)));
        swing(&mut p, 7, (1.0, 1.0));
        assert!(close(p[0], (5.0, 5.0)), "a point past the end changes nothing");
    }
}
