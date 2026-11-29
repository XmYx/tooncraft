//! The morph tool (Shift+B), on vector layers: shows the lines morphed between the key at or
//! before the current frame and the next key, at a point between them you choose (drag across
//! the canvas, or the Preview slider), with how the two keys' lines pair up; its options set how
//! many inbetweens to make and their spacing, and Generate Inbetweens makes them
//! (`generate_inbetweens`, one undo step). The count and spacing are the Timing panel's.

use egui::{Color32, Pos2, Stroke};
use tooncraft_doc::{DrawingId, Ease};
use tooncraft_vector::VDrawing;
use tooncraft_vector::morph::Morph;

use crate::app::ToonApp;

/// What a cached morph was made from: the layer, the two keys and a fingerprint of their lines.
type Made = (usize, DrawingId, DrawingId, u64, u64);

#[derive(Clone, Debug)]
pub struct MorphTool {
    /// Where between the two keys the preview is (0: the first key, 1: the next).
    pub t: f32,
    /// The morph between the keys around the current frame, kept until they change.
    cache: Option<(Made, Morph)>,
    /// A drag across the canvas scrubbing the preview: where it started and `t` then.
    drag: Option<(f32, f32)>,
}

impl Default for MorphTool {
    fn default() -> Self {
        Self { t: 0.5, cache: None, drag: None }
    }
}

fn fingerprint(v: &VDrawing) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for s in &v.strokes {
        s.points.len().hash(&mut h);
        for p in &s.points {
            (p.x.to_bits(), p.y.to_bits(), p.width.to_bits()).hash(&mut h);
        }
    }
    h.finish()
}

/// The two keys around the current frame, as frames: `None` off a vector layer or without two
/// keys.
pub fn keys(app: &ToonApp) -> Option<(u32, u32)> {
    let p = &app.engine.project;
    if !p.layers.get(app.layer).is_some_and(|l| l.vector) {
        return None;
    }
    tooncraft_engine::inbetween::key_pair(p, app.layer, app.frame).map(|((a, _), (b, _))| (a, b))
}

/// The morph between the keys around the current frame (made once, then reused).
pub fn morph(app: &mut ToonApp) -> Option<&Morph> {
    let p = &app.engine.project;
    if !p.layers.get(app.layer).is_some_and(|l| l.vector) {
        return None;
    }
    let ((_, da), (_, db)) = tooncraft_engine::inbetween::key_pair(p, app.layer, app.frame)?;
    let (va, vb) = (p.vectors.get(&da)?, p.vectors.get(&db)?);
    let made: Made = (app.layer, da, db, fingerprint(va), fingerprint(vb));
    if app.aids.morph.cache.as_ref().is_none_or(|(m, _)| *m != made) {
        let m = Morph::new(va, vb);
        app.aids.morph.cache = Some((made, m));
    }
    app.aids.morph.cache.as_ref().map(|(_, m)| m)
}

/// Canvas input: a drag across the canvas moves the preview between the keys (the whole canvas
/// width is the way from one key to the other).
pub fn input(app: &mut ToonApp, at: Option<(f32, f32)>, resp: &egui::Response) {
    let width = app.engine.project.width().max(1) as f32;
    let Some((x, _)) = at else { return };
    if resp.drag_started() {
        app.aids.morph.drag = Some((x, app.aids.morph.t));
    }
    if let Some((x0, t0)) = app.aids.morph.drag {
        app.aids.morph.t = (t0 + (x - x0) / width).clamp(0.0, 1.0);
    }
    if resp.drag_stopped() {
        app.aids.morph.drag = None;
    }
    if (resp.clicked() || resp.drag_started()) && keys(app).is_none() {
        app.set_status(tl!("The morph tool works between two vector keys on a vector layer (Layers: Vector lines)"));
    }
}

/// The morphed lines at the preview point, over the canvas through the layer's transform.
pub fn overlay(painter: &egui::Painter, app: &mut ToonApp, to_screen: &dyn Fn(f32, f32) -> Pos2, accent: Color32) {
    let t = app.aids.morph.t;
    let transform = app.engine.project.layer_transform(app.layer, app.frame);
    let Some(m) = morph(app) else { return };
    let v = m.at(t);
    let line = Stroke::new(1.5, accent);
    for s in &v.strokes {
        let pts: Vec<Pos2> = s
            .samples(2.0)
            .iter()
            .map(|q| {
                let (x, y) = transform.apply(q.x, q.y);
                to_screen(x, y)
            })
            .collect();
        painter.add(egui::Shape::line(pts, line));
    }
}

/// The tool's options: the keys it morphs between, how their lines pair, the preview point, the
/// count and spacing of the inbetweens, and Generate Inbetweens.
pub fn options(app: &mut ToonApp, ui: &mut egui::Ui) {
    let Some((a, b)) = keys(app) else {
        ui.label(tl!("On a vector layer, go between two keys to morph between them"));
        return;
    };
    ui.label(tlf!("Between frames {a} and {b}", a = a + 1, b = b + 1));
    if let Some((both, leaving, arriving)) = morph(app).map(Morph::counts) {
        ui.label(tlf!("{both} lines pair, {leaving} leave, {arriving} arrive", both = both, leaving = leaving, arriving = arriving))
            .on_hover_text(tl!("A line with no partner in the other key shrinks away or grows in"));
    }
    ui.separator();
    let l = ui.label(tl!("Preview"));
    let mut t = app.aids.morph.t;
    ui.add(egui::Slider::new(&mut t, 0.0..=1.0).fixed_decimals(2)).labelled_by(l.id);
    app.aids.morph.t = t;
    ui.separator();
    let l = ui.label(tl!("Inbetweens"));
    let mut count = app.timing_ui.count;
    ui.add(egui::DragValue::new(&mut count).range(1..=tooncraft_engine::inbetween::MAX_INBETWEENS)).labelled_by(l.id);
    app.timing_ui.count = count;
    let l = ui.label(tl!("Spacing"));
    let mut ease = app.timing_ui.ease;
    egui::ComboBox::from_id_salt("morph-ease")
        .selected_text(crate::pegs::ease_label(ease))
        .show_ui(ui, |ui| {
            for e in Ease::PRESETS {
                ui.selectable_value(&mut ease, e, crate::pegs::ease_label(e));
            }
        })
        .response
        .labelled_by(l.id);
    app.timing_ui.ease = ease;
    if ui.button(tl!("Generate Inbetweens")).on_hover_text(tl!("New drawings between the two keys, morphed from their lines")).clicked() {
        // from the first key, so it works from a blank frame between the keys too
        let (layer, count, ease) = (app.layer, app.timing_ui.count, app.timing_ui.ease);
        if app.run(tooncraft_engine::Command::GenerateInbetweens { layer, frame: a, count, ease }) {
            app.set_status(tlf!("Generated {n} inbetweens", n = count));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tooncraft_engine::Command;
    use tooncraft_vector::VPoint;

    fn app_with_keys() -> ToonApp {
        let ctx = egui::Context::default();
        let mut app = ToonApp::with_context(&ctx, crate::args::Cli::default()).without_autosave();
        let layer = app.layer;
        assert!(app.run(Command::SetLayerVector { layer, vector: true }));
        for (frame, y) in [(0u32, 100.0f32), (8, 300.0)] {
            assert!(app.run(Command::NewDrawing { layer, frame }));
            let points = vec![VPoint::new(100.0, y, 4.0), VPoint::new(500.0, y, 4.0)];
            assert!(app.run(Command::VectorStroke { layer, frame, color: [0, 0, 0, 255], points, tolerance: 0.0, style: Default::default() }));
        }
        app.frame = 4;
        app
    }

    #[test]
    fn the_morph_is_made_once_and_remade_when_a_key_changes() {
        let mut app = app_with_keys();
        assert_eq!(keys(&app), Some((0, 8)));
        let mid = morph(&mut app).map(|m| m.at(0.5)).unwrap();
        assert!((mid.strokes[0].points[0].y - 200.0).abs() < 1.0, "half way: {:?}", mid.strokes[0].points[0]);
        let first = app.aids.morph.cache.as_ref().map(|(k, _)| *k).unwrap();
        let _ = morph(&mut app);
        assert_eq!(app.aids.morph.cache.as_ref().map(|(k, _)| *k), Some(first), "reused");
        let layer = app.layer;
        let edit = tooncraft_engine::vector::VectorEdit::MovePoint { stroke: 0, point: 0, x: 100.0, y: 340.0 };
        assert!(app.run(Command::EditVector { layer, frame: 8, edit }));
        let _ = morph(&mut app);
        assert_ne!(app.aids.morph.cache.as_ref().map(|(k, _)| *k), Some(first), "a changed key makes a new morph");
    }

    #[test]
    fn off_a_vector_layer_or_past_the_last_key_there_is_nothing_to_morph() {
        let mut app = app_with_keys();
        app.frame = 9;
        assert!(keys(&app).is_none());
        assert!(morph(&mut app).is_none());
        let layer = app.layer;
        app.frame = 4;
        assert!(app.run(Command::SetLayerVector { layer, vector: false }));
        assert!(keys(&app).is_none());
    }
}
