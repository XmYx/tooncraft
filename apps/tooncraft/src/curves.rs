//! The Curves panel: one keyed value plotted against frames, with its keys: a peg's move,
//! rotation, scale or skew, a camera's centre, zoom or rotation, the current layer's opacity, or
//! a number of one of its effects (radius, amount, angle and so on). Keys are picked and dragged in time and value (one undo step per drag, Escape cancels),
//! several keys get the same ease at once, and the ease handles of the chosen keys are dragged in
//! a small timing box. Everything works from the keyboard as well:
//!
//! - Left / Right choose the previous or next key (Shift adds it to the chosen keys);
//! - Alt+Left / Alt+Right move the chosen keys a frame (Shift: ten);
//! - Up / Down change the value (Shift: ten steps);
//! - Ctrl+A chooses every key, Delete removes the chosen keys, Enter goes to the key's frame;
//! - F fits the view to the chosen keys (or to every key), `+` / `-` zoom in and out.
//!
//! The view zooms with the scroll wheel around the pointer (Shift: frames only, Ctrl: values
//! only) and pans with the middle button or Alt and a drag; a drag on empty graph chooses the keys
//! in its box. A peg key's tangents (the ease handles of the segments either side of it) are drawn
//! on the curve and dragged there.

use std::collections::BTreeSet;

use egui::{Color32, Modifiers, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use tooncraft_doc::{CameraValue, Channel, Ease, Peg, PegId, Project};
use tooncraft_engine::Command;

use crate::app::ToonApp;

/// The graph's widget id (tests and the keyboard focus it).
pub fn graph_id() -> egui::Id {
    egui::Id::unique("tooncraft-curve-graph")
}

/// The ease box's widget id.
pub fn handles_id() -> egui::Id {
    egui::Id::unique("tooncraft-curve-handles")
}

/// Key dragging starts this close to a key (screen points).
const PICK: f32 = 10.0;

/// A pointer drag in progress; nothing in the project changes until it ends.
#[derive(Clone, Copy, Debug)]
struct Drag {
    start: Pos2,
    now: Pos2,
    view: View,
}

/// A tangent drag on the graph: the segment that starts at key `from`, which of its two handles,
/// and the handles while dragging. Applied on release as the segment's ease.
#[derive(Clone, Copy, Debug, PartialEq)]
struct TangentDrag {
    from: u32,
    handle: usize,
    value: (f32, f32, f32, f32),
}

/// One tangent handle drawn on the graph: the segment starting at key `from`, which handle, and
/// where it sits in (frame, value).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Tangent {
    from: u32,
    handle: usize,
    anchor: (f32, f32),
    at: (f32, f32),
}

/// The smallest and largest zoom: frames and values shown across the graph.
const MIN_FRAMES: f32 = 2.0;
const MAX_FRAMES_SHOWN: f32 = tooncraft_doc::MAX_FRAMES as f32 * 1.2;

/// A handle drag in the ease box, kept until release.
#[derive(Clone, Copy, Debug)]
struct HandleDrag {
    handle: usize,
    value: (f32, f32, f32, f32),
}

/// The frames and values the graph shows.
#[derive(Clone, Copy, Debug, PartialEq)]
struct View {
    f0: f32,
    f1: f32,
    v0: f32,
    v1: f32,
}

impl View {
    fn to_screen(self, r: Rect, f: f32, v: f32) -> Pos2 {
        let x = r.left() + (f - self.f0) / (self.f1 - self.f0).max(1e-3) * r.width();
        let y = r.bottom() - (v - self.v0) / (self.v1 - self.v0).max(1e-6) * r.height();
        pos2(x, y)
    }

    fn px_per_frame(self, r: Rect) -> f32 {
        r.width() / (self.f1 - self.f0).max(1e-3)
    }

    fn px_per_value(self, r: Rect) -> f32 {
        r.height() / (self.v1 - self.v0).max(1e-6)
    }

    /// The (frame, value) under a screen point.
    fn at_screen(self, r: Rect, p: Pos2) -> (f32, f32) {
        let f = self.f0 + (p.x - r.left()) / self.px_per_frame(r).max(1e-6);
        let v = self.v0 + (r.bottom() - p.y) / self.px_per_value(r).max(1e-9);
        (f, v)
    }

    /// Zoomed by `kf` in frames and `kv` in values (below 1: in) around (frame, value) `at`, kept
    /// within sane spans; a non-finite input leaves the view as it is.
    fn zoomed(self, at: (f32, f32), kf: f32, kv: f32) -> View {
        let ok = |k: f32| if k.is_finite() && k > 0.0 { k } else { 1.0 };
        let (kf, kv) = (ok(kf), ok(kv));
        let (f, v) = if at.0.is_finite() && at.1.is_finite() { at } else { ((self.f0 + self.f1) * 0.5, (self.v0 + self.v1) * 0.5) };
        let fs = ((self.f1 - self.f0) * kf).clamp(MIN_FRAMES, MAX_FRAMES_SHOWN) / (self.f1 - self.f0).max(1e-3);
        let span_v = (self.v1 - self.v0).max(1e-6);
        let vs = (span_v * kv).clamp(1e-3, 1e7) / span_v;
        let out = View { f0: f - (f - self.f0) * fs, f1: f + (self.f1 - f) * fs, v0: v - (v - self.v0) * vs, v1: v + (self.v1 - v) * vs };
        if [out.f0, out.f1, out.v0, out.v1].iter().all(|x| x.is_finite()) { out } else { self }
    }

    /// Moved by (frames, value).
    fn panned(self, df: f32, dv: f32) -> View {
        if !(df.is_finite() && dv.is_finite()) {
            return self;
        }
        let df = df.clamp(-MAX_FRAMES_SHOWN, MAX_FRAMES_SHOWN);
        let out = View { f0: self.f0 + df, f1: self.f1 + df, v0: self.v0 + dv, v1: self.v1 + dv };
        if [out.f0, out.f1, out.v0, out.v1].iter().all(|x| x.is_finite() && x.abs() < 1e9) { out } else { self }
    }
}

/// What the Curves panel plots.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Source {
    /// The peg the Pegs panel has selected.
    #[default]
    Peg,
    /// The camera the Camera panel edits.
    Camera,
    /// The current layer's opacity.
    Opacity,
    /// One of the current layer's effects.
    Effect,
}

/// The thing whose keys are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Peg(PegId),
    Camera(usize),
    Opacity(usize),
    /// (layer, effect index)
    Effect(usize, usize),
}

/// One plotted value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Plot {
    Peg(Channel),
    Camera(CameraValue),
    Opacity,
    /// The effect's real-number parameter with this index (in name order).
    Effect(usize),
}

/// Sampled curves, kept until the project, the target, the view or the width change.
#[derive(Default)]
struct Cache {
    stamp: Option<(u64, Target)>,
    view: Option<View>,
    width: usize,
    curves: Vec<(Plot, Vec<(f32, f32)>)>,
}

/// Panel state that is not part of the project.
pub struct CurveUi {
    pub source: Source,
    /// The peg value shown.
    pub channel: Channel,
    /// The camera value shown.
    pub camera_value: CameraValue,
    /// The current layer's effect shown, and which of its numbers.
    pub effect: usize,
    pub effect_param: usize,
    /// Draw the peg's other values faintly, each scaled to the graph.
    pub overlay: bool,
    /// The chosen keys' frames, on what is shown.
    pub chosen: BTreeSet<u32>,
    /// The key the keyboard is on.
    pub current: Option<u32>,
    target: Option<Target>,
    drag: Option<Drag>,
    handle_drag: Option<HandleDrag>,
    /// The view the user zoomed or panned to, for the value it was set on (`None`: fit to the
    /// keys, following the frame).
    zoom: Option<(Plot, View)>,
    /// A box being dragged on empty graph to choose keys: its two corners.
    boxing: Option<(Pos2, Pos2)>,
    /// A tangent handle being dragged on the graph.
    tangent: Option<TangentDrag>,
    /// The keys shown, for one version of the project, target and value (reading an effect's
    /// numbers goes through its serde form: not every frame).
    shown: Option<((u64, Target, Plot), Vec<(u32, f32)>)>,
    /// Handle values while their number fields are being dragged.
    typed: Option<(f32, f32, f32, f32)>,
    /// Where the graph was drawn last frame, and what it showed.
    layout: Option<(Rect, View)>,
    cache: Cache,
}

impl Default for CurveUi {
    fn default() -> Self {
        Self {
            source: Source::Peg,
            channel: Channel::X,
            camera_value: CameraValue::X,
            effect: 0,
            effect_param: 0,
            overlay: true,
            chosen: BTreeSet::new(),
            current: None,
            target: None,
            drag: None,
            handle_drag: None,
            zoom: None,
            boxing: None,
            tangent: None,
            shown: None,
            typed: None,
            layout: None,
            cache: Cache::default(),
        }
    }
}

#[cfg(test)]
impl CurveUi {
    /// Whether a drag is waiting for release (tests check that cancelling leaves none).
    pub fn dragging(&self) -> bool {
        self.drag.is_some() || self.handle_drag.is_some() || self.typed.is_some() || self.boxing.is_some() || self.tangent.is_some()
    }

    /// Whether the user has zoomed or panned away from the fitted view.
    pub fn zoomed(&self) -> bool {
        self.zoom.is_some()
    }

    /// The frames and values shown last frame: (first frame, last frame, low value, high value).
    pub fn shown(&self) -> Option<(f32, f32, f32, f32)> {
        self.layout.map(|(_, v)| (v.f0, v.f1, v.v0, v.v1))
    }

    /// Where a key at `frame` with `value` was drawn last frame.
    pub fn screen_pos(&self, frame: u32, value: f32) -> Option<Pos2> {
        self.layout.map(|(r, v)| v.to_screen(r, frame as f32, value))
    }

    /// Screen points per frame and per unit of value last frame.
    pub fn scale(&self) -> Option<(f32, f32)> {
        self.layout.map(|(r, v)| (v.px_per_frame(r), v.px_per_value(r)))
    }
}

pub fn channel_label(c: Channel) -> String {
    match c {
        Channel::X => tl!("Move X"),
        Channel::Y => tl!("Move Y"),
        Channel::Angle => tl!("Rotation"),
        Channel::ScaleX => tl!("Scale X"),
        Channel::ScaleY => tl!("Scale Y"),
        Channel::Skew => tl!("Skew"),
    }
    .to_string()
}

fn camera_label(v: CameraValue) -> String {
    match v {
        CameraValue::X => tl!("Centre X"),
        CameraValue::Y => tl!("Centre Y"),
        CameraValue::Zoom => tl!("Zoom"),
        CameraValue::Angle => tl!("Rotation"),
    }
    .to_string()
}

fn plot_label(p: &Project, t: Target, plot: Plot) -> String {
    match (t, plot) {
        (_, Plot::Peg(c)) => channel_label(c),
        (_, Plot::Camera(v)) => camera_label(v),
        (_, Plot::Opacity) => tl!("Opacity").to_string(),
        (Target::Effect(l, i), Plot::Effect(k)) => effect_params(p, l, i).get(k).map(|(n, _)| param_label(n)).unwrap_or_default(),
        (_, Plot::Effect(_)) => String::new(),
    }
}

/// The effect at (layer, index), if any.
fn effect(p: &Project, layer: usize, index: usize) -> Option<&tooncraft_fx::Effect> {
    p.layers.get(layer).and_then(|l| l.effects.get(index))
}

/// The real-number parameters of an effect, by name (from its settings without keys, or its
/// first key).
fn effect_params(p: &Project, layer: usize, index: usize) -> Vec<(String, f32)> {
    effect(p, layer, index).map(|fx| tooncraft_engine::effect_params::params(fx.keys.first().map(|k| &k.value).unwrap_or(&fx.kind))).unwrap_or_default()
}

/// An effect parameter's name for people.
pub fn param_label(name: &str) -> String {
    match name {
        "radius" => tl!("Radius"),
        "length" => tl!("Length"),
        "angle" => tl!("Angle"),
        "amount" => tl!("Amount"),
        "amount_x" => tl!("Amount across"),
        "amount_y" => tl!("Amount down"),
        "centre_x" | "x" => tl!("X"),
        "centre_y" | "y" => tl!("Y"),
        "intensity" => tl!("Intensity"),
        "dx" | "offset_x" => tl!("Offset X"),
        "dy" | "offset_y" => tl!("Offset Y"),
        "blur" => tl!("Blur"),
        "opacity" => tl!("Opacity"),
        "width" => tl!("Width"),
        "height" => tl!("Height"),
        "feather" => tl!("Feather"),
        "softness" => tl!("Softness"),
        "size" => tl!("Size"),
        "scale" => tl!("Scale"),
        "contrast" => tl!("Contrast"),
        "threshold" => tl!("Threshold"),
        "hue" => tl!("Hue"),
        "saturation" => tl!("Saturation"),
        "lightness" => tl!("Lightness"),
        "gamma" => tl!("Gamma"),
        "in_black" => tl!("Input black"),
        "in_white" => tl!("Input white"),
        "out_black" => tl!("Output black"),
        "out_white" => tl!("Output white"),
        "fade" => tl!("Fade"),
        "shutter" => tl!("Shutter"),
        "speed" => tl!("Speed"),
        "offset" => tl!("Offset"),
        "through_x" => tl!("Through X"),
        "through_y" => tl!("Through Y"),
        _ => return name.replace('_', " "),
    }
    .to_string()
}

/// The keyboard step of a value.
fn step(p: Plot) -> f32 {
    match p {
        Plot::Peg(c) => c.step(),
        Plot::Camera(v) => v.step(),
        Plot::Opacity => 0.01,
        Plot::Effect(_) => 0.1,
    }
}

/// The smallest value span the graph shows, so a flat curve is not blown up.
fn min_span(p: Plot) -> f32 {
    match p {
        Plot::Peg(Channel::ScaleX | Channel::ScaleY) | Plot::Camera(CameraValue::Zoom) | Plot::Opacity | Plot::Effect(_) => 0.2,
        _ => 20.0,
    }
}

/// The value shown before anything is keyed.
fn rest(p: &Project, plot: Plot) -> f32 {
    match plot {
        Plot::Peg(c) => c.get(&tooncraft_doc::PegKey::rest(0)),
        Plot::Camera(v) => v.get(&p.camera.at(0, p.width(), p.height())),
        Plot::Opacity => 1.0,
        Plot::Effect(_) => 0.0,
    }
}

/// What the panel shows now.
fn target(app: &ToonApp) -> Option<Target> {
    let p = &app.engine.project;
    match app.curve_ui.source {
        Source::Peg => app.peg_ui.selected.filter(|id| p.peg(*id).is_some()).map(Target::Peg),
        Source::Camera => Some(Target::Camera(crate::camera_path::edited_index(app))),
        Source::Opacity => (app.layer < p.layers.len()).then_some(Target::Opacity(app.layer)),
        Source::Effect => effect(p, app.layer, app.curve_ui.effect).map(|_| Target::Effect(app.layer, app.curve_ui.effect)),
    }
}

fn plot(app: &ToonApp) -> Plot {
    match app.curve_ui.source {
        Source::Peg => Plot::Peg(app.curve_ui.channel),
        Source::Camera => Plot::Camera(app.curve_ui.camera_value),
        Source::Opacity => Plot::Opacity,
        Source::Effect => Plot::Effect(app.curve_ui.effect_param),
    }
}

/// Every value of the target (the shown one and the others drawn faintly).
fn plots(p: &Project, t: Target) -> Vec<Plot> {
    match t {
        Target::Peg(_) => Channel::ALL.iter().map(|c| Plot::Peg(*c)).collect(),
        Target::Camera(_) => CameraValue::ALL.iter().map(|v| Plot::Camera(*v)).collect(),
        Target::Opacity(_) => vec![Plot::Opacity],
        Target::Effect(l, i) => (0..effect_params(p, l, i).len()).map(Plot::Effect).collect(),
    }
}

/// The target's keys as (frame, value of `plot`).
fn keys(p: &Project, t: Target, plot: Plot) -> Vec<(u32, f32)> {
    match (t, plot) {
        (Target::Peg(id), Plot::Peg(c)) => p.peg(id).map(|g| g.keys.iter().map(|k| (k.frame, c.get(k))).collect()).unwrap_or_default(),
        (Target::Camera(i), Plot::Camera(v)) => p.camera_by_index(i).map(|cam| cam.keys.iter().map(|k| (k.frame, v.get(k))).collect()).unwrap_or_default(),
        (Target::Opacity(l), Plot::Opacity) => p.layers.get(l).map(|l| l.opacity_keys.iter().map(|k| (k.frame, k.opacity)).collect()).unwrap_or_default(),
        (Target::Effect(l, i), Plot::Effect(k)) => effect(p, l, i)
            .map(|fx| fx.keys.iter().filter_map(|key| tooncraft_engine::effect_params::params(&key.value).get(k).map(|(_, v)| (key.frame, *v))).collect())
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// The target's keys, from the cache while the project is unchanged.
fn shown_keys(app: &mut ToonApp, t: Target, plot: Plot) -> Vec<(u32, f32)> {
    let stamp = (app.engine.changes(), t, plot);
    if let Some((s, k)) = &app.curve_ui.shown
        && *s == stamp
    {
        return k.clone();
    }
    let k = keys(&app.engine.project, t, plot);
    app.curve_ui.shown = Some((stamp, k.clone()));
    k
}

/// The Fit View command: fit the Curves panel to the chosen keys (or every key).
pub fn command_fit(app: &mut ToonApp) {
    if let Some(t) = target(app) {
        let p = plot(app);
        let shown = shown_keys(app, t, p);
        fit_chosen(app, t, p, &shown);
    }
}

/// The Zoom In / Zoom Out commands: `k` below 1 zooms in, around the current frame.
pub fn command_zoom(app: &mut ToonApp, k: f32) {
    if let (Some(_), Some((_, view))) = (target(app), app.curve_ui.layout) {
        let p = plot(app);
        let at = (app.frame as f32, (view.v0 + view.v1) * 0.5);
        app.curve_ui.zoom = Some((p, view.zoomed(at, k, k)));
    }
}

/// The Curves commands work while the panel is open and shows keys of something.
pub fn has_curves(app: &ToonApp) -> Result<(), String> {
    if !app.workspace.is_open(crate::dock::Pane::Curves) {
        return Err(tl!("Open the Curves panel first").to_string());
    }
    if target(app).is_none() {
        return Err(tl!("The Curves panel has nothing to show").to_string());
    }
    Ok(())
}

/// `count` evenly spaced (time, value) points of `plot` from frame `from` to `to` (at most
/// `MAX_SAMPLES`). Cameras and opacity are keyed on whole frames: one point per frame in view.
fn sample(p: &Project, t: Target, plot: Plot, from: f32, to: f32, count: usize) -> Vec<(f32, f32)> {
    let count = count.clamp(2, tooncraft_doc::peg::MAX_SAMPLES);
    if let (Target::Peg(id), Plot::Peg(c)) = (t, plot) {
        return p.peg(id).map(|g| g.sample(c, from, to, count)).unwrap_or_default();
    }
    let (w, h) = (p.width(), p.height());
    let cam = match t {
        Target::Camera(i) => p.camera_by_index(i),
        _ => None,
    };
    let layer = match t {
        Target::Opacity(l) => p.layers.get(l),
        _ => None,
    };
    let fx = match t {
        Target::Effect(l, i) => effect(p, l, i),
        _ => None,
    };
    // one point per whole frame in view (fewer when zoomed far out), joined by straight lines
    let (a, b) = (if from.is_finite() { from.max(0.0).floor() } else { 0.0 }, if to.is_finite() { to.max(0.0).ceil() } else { 0.0 });
    let frames = (b - a).max(1.0);
    let every = (frames / count as f32).ceil().max(1.0) as u32;
    let (a, b) = (a as u32, b as u32);
    (a..=b)
        .step_by(every as usize)
        .take(count)
        .filter_map(|frame| {
            let v = match plot {
                Plot::Camera(v) => v.get(&cam?.at(frame, w, h)),
                Plot::Opacity => layer?.opacity_at(frame),
                Plot::Effect(k) => tooncraft_engine::effect_params::params(&fx?.at(frame)).get(k)?.1,
                Plot::Peg(_) => return None,
            };
            Some((frame as f32, v))
        })
        .collect()
}

fn fit(keys: &[(u32, f32)], curve: &[(f32, f32)], plot: Plot, rest_value: f32, frame: u32, last: u32) -> View {
    let (first_key, last_key) = match (keys.first(), keys.last()) {
        (Some(a), Some(b)) => (a.0, b.0),
        _ => (frame, frame),
    };
    let lo = first_key.min(frame) as f32;
    let hi = last_key.max(frame) as f32;
    let pad = ((hi - lo) * 0.08).max(2.0);
    let (f0, f1) = ((lo - pad).max(0.0), (hi + pad).min(last.max(1) as f32).max(lo + 1.0));
    let mut v0 = f32::INFINITY;
    let mut v1 = f32::NEG_INFINITY;
    for v in curve.iter().map(|c| c.1).chain(keys.iter().map(|k| k.1)) {
        v0 = v0.min(v);
        v1 = v1.max(v);
    }
    if !v0.is_finite() || !v1.is_finite() {
        (v0, v1) = (rest_value, rest_value);
    }
    let span = (v1 - v0).max(min_span(plot));
    let mid = (v0 + v1) * 0.5;
    View { f0, f1, v0: mid - span * 0.6, v1: mid + span * 0.6 }
}

/// The view for `keys` of `plot`: the keyed range around the current frame, the values with a
/// margin.
fn fit_view(p: &Project, t: Target, plot: Plot, keys: &[(u32, f32)], frame: u32) -> View {
    let last = p.length().saturating_sub(1);
    let rough = fit(keys, &[], plot, rest(p, plot), frame, last);
    let curve = sample(p, t, plot, rough.f0, rough.f1, 256);
    fit(keys, &curve, plot, rest(p, plot), frame, last)
}

fn nearest(keys: &[(u32, f32)], view: &View, r: Rect, p: Pos2) -> Option<u32> {
    keys.iter().map(|(f, v)| (*f, view.to_screen(r, *f as f32, *v).distance(p))).filter(|(_, d)| *d <= PICK).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(f, _)| f)
}

/// The handles an ease is drawn and dragged with on the graph: an even ease has its handles a
/// third of the way along (the same straight timing) rather than on its keys, so they can be
/// picked up.
fn graph_handles(e: Ease) -> Option<(f32, f32, f32, f32)> {
    match e {
        Ease::Linear => Some((1.0 / 3.0, 1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0)),
        e => e.handles(),
    }
}

/// The tangent handles of the key at `current` on a peg: the second handle of the segment
/// coming in from the key before, and the first of the segment going out to the key after. A
/// held segment has none.
fn tangents(keys: &[(u32, f32)], eases: &[Ease], current: u32, drag: Option<TangentDrag>) -> Vec<Tangent> {
    let Some(i) = keys.iter().position(|k| k.0 == current) else { return Vec::new() };
    let mut out = Vec::new();
    let mut segment = |a: usize, handle: usize| {
        let (Some(&(fa, va)), Some(&(fb, vb)), Some(ease)) = (keys.get(a), keys.get(a + 1), eases.get(a)) else { return };
        let h = match drag {
            Some(d) if d.from == fa => Some(d.value),
            _ => graph_handles(*ease),
        };
        let Some(h) = h else { return };
        let (fa, fb) = (fa as f32, fb as f32);
        let (x, y) = if handle == 0 { (h.0, h.1) } else { (h.2, h.3) };
        let anchor = if handle == 0 { (fa, va) } else { (fb, vb) };
        out.push(Tangent { from: fa as u32, handle, anchor, at: (fa + x * (fb - fa), va + y * (vb - va)) });
    };
    if i > 0 {
        segment(i - 1, 1);
    }
    segment(i, 0);
    out
}

/// The segment's handles after its `handle` is dragged to (frame, value) `to`: time stays in the
/// segment; on a flat segment (both keys the same value) the value part cannot be read from the
/// graph and is kept.
fn drag_tangent(keys: &[(u32, f32)], from: u32, handle: usize, start: (f32, f32, f32, f32), to: (f32, f32)) -> (f32, f32, f32, f32) {
    let Some(i) = keys.iter().position(|k| k.0 == from) else { return start };
    let (Some(&(fa, va)), Some(&(fb, vb))) = (keys.get(i), keys.get(i + 1)) else { return start };
    let (fa, fb) = (fa as f32, fb as f32);
    let x = (to.0 - fa) / (fb - fa).max(1e-3);
    let old_y = if handle == 0 { start.1 } else { start.3 };
    let y = if (vb - va).abs() > 1e-6 { (to.1 - va) / (vb - va) } else { old_y };
    let mut h = start;
    if handle == 0 {
        (h.0, h.1) = (x, y);
    } else {
        (h.2, h.3) = (x, y);
    }
    // clamped the way the key will be
    (Ease::Curve { x1: h.0, y1: h.1, x2: h.2, y2: h.3 }).handles().unwrap_or(start)
}

/// Round a value change to a tenth of the value's keyboard step.
fn round_value(plot: Plot, v: f32) -> f32 {
    let q = step(plot) * 0.1;
    (v / q).round() * q
}

/// The frame and value change a pointer drag stands for.
fn drag_delta(d: &Drag, r: Rect, plot: Plot) -> (i64, f32) {
    let df = ((d.now.x - d.start.x) / d.view.px_per_frame(r).max(1e-3)).round();
    let dv = -(d.now.y - d.start.y) / d.view.px_per_value(r).max(1e-6);
    let df = if df.is_finite() { df.clamp(-(tooncraft_doc::MAX_FRAMES as f32), tooncraft_doc::MAX_FRAMES as f32) as i64 } else { 0 };
    (df, if dv.is_finite() { round_value(plot, dv) } else { 0.0 })
}

/// The command that moves the keys at `frames` of the target.
fn move_command(p: &Project, t: Target, plot: Plot, frames: Vec<u32>, by_frames: i64, by_value: f32) -> Command {
    let changes = by_value != 0.0;
    match (t, plot) {
        (Target::Effect(layer, index), plot) => {
            let param = match plot {
                Plot::Effect(k) if changes => effect_params(p, layer, index).get(k).map(|(n, _)| n.clone()),
                _ => None,
            };
            Command::MoveEffectKeys { layer, index, frames, by_frames, by_value: if param.is_some() { by_value } else { 0.0 }, param }
        }
        (Target::Peg(peg), Plot::Peg(c)) => Command::MovePegKeys { peg, frames, by_frames, channel: changes.then_some(c), by_value },
        (Target::Camera(camera), Plot::Camera(v)) => Command::MoveCameraKeys { camera, frames, by_frames, value: changes.then_some(v), by_value },
        (Target::Opacity(layer), _) => Command::MoveOpacityKeys { layer, frames, by_frames, by_value },
        (Target::Peg(peg), _) => Command::MovePegKeys { peg, frames, by_frames, channel: None, by_value: 0.0 },
        (Target::Camera(camera), _) => Command::MoveCameraKeys { camera, frames, by_frames, value: None, by_value: 0.0 },
    }
}

fn remove_command(t: Target, frames: Vec<u32>) -> Command {
    match t {
        Target::Peg(peg) => Command::RemovePegKeys { peg, frames },
        Target::Camera(camera) => Command::RemoveCameraKeys { camera, frames },
        Target::Opacity(layer) => Command::RemoveOpacityKeys { layer, frames },
        Target::Effect(layer, index) => Command::RemoveEffectKeys { layer, index, frames },
    }
}

/// Move the chosen keys; on success the chosen set follows them.
fn move_chosen(app: &mut ToonApp, t: Target, by_frames: i64, by_value: f32) {
    let c = &app.curve_ui;
    if c.chosen.is_empty() || (by_frames == 0 && by_value == 0.0) {
        return;
    }
    let frames: Vec<u32> = c.chosen.iter().copied().collect();
    let cmd = move_command(&app.engine.project, t, plot(app), frames, by_frames, by_value);
    if app.run(cmd) {
        let shift = |f: u32| u32::try_from(f as i64 + by_frames).unwrap_or(f);
        app.curve_ui.chosen = app.curve_ui.chosen.iter().map(|f| shift(*f)).collect();
        app.curve_ui.current = app.curve_ui.current.map(shift);
    }
}

pub fn panel(app: &mut ToonApp, ui: &mut Ui) {
    // the peg is the one the Pegs panel edits
    if app.peg_ui.selected.is_some_and(|id| app.engine.project.peg(id).is_none()) {
        app.peg_ui.selected = None;
    }
    if app.peg_ui.selected.is_none() {
        app.peg_ui.selected = app.engine.project.pegs.first().map(|p| p.id);
    }
    let t = target(app);
    if app.curve_ui.target != t {
        app.curve_ui.target = t;
        app.curve_ui.chosen.clear();
        app.curve_ui.current = None;
        app.curve_ui.drag = None;
        app.curve_ui.handle_drag = None;
        app.curve_ui.typed = None;
        app.curve_ui.zoom = None;
        app.curve_ui.boxing = None;
        app.curve_ui.tangent = None;
    }
    toolbar(app, ui);
    let Some(t) = t else {
        ui.label(tl!("No pegs yet. Add one in the Pegs panel to see its keys here."));
        return;
    };
    let p = plot(app);
    let shown = shown_keys(app, t, p);
    // forget chosen keys that are gone (undo, another panel)
    let has = |f: &u32| shown.iter().any(|k| k.0 == *f);
    app.curve_ui.chosen.retain(has);
    if app.curve_ui.current.is_some_and(|f| !has(&f)) {
        app.curve_ui.current = None;
    }
    ui.horizontal(|ui| {
        if ui.button(tl!("Fit View")).on_hover_text(tl!("Fit the view to the chosen keys, or to every key (F)")).clicked() {
            let p = plot(app);
            fit_chosen(app, t, p, &shown);
        }
        ui.weak(if app.curve_ui.zoom.is_some() {
            tl!("The wheel zooms (Shift: frames, Ctrl: values), the middle button or Alt pans")
        } else {
            tl!("Following every key; the wheel zooms, a drag on empty graph chooses keys")
        });
    });
    ui.horizontal_top(|ui| {
        let side = 170.0;
        let w = (ui.available_width() - side - 12.0).max(160.0);
        let h = ui.available_height().clamp(120.0, 600.0);
        ui.allocate_ui(vec2(w, h), |ui| graph(app, ui, t, vec2(w, h)));
        ui.vertical(|ui| {
            egui::ScrollArea::vertical().id_salt("curve-ease").show(ui, |ui| match t {
                Target::Peg(id) => {
                    if let Some(peg) = app.engine.project.peg(id).cloned() {
                        ease_box(app, ui, id, &peg);
                    }
                }
                Target::Camera(_) => {
                    ui.weak(tl!("Camera keys ease in and out of each other"));
                }
                Target::Opacity(_) => {
                    ui.weak(tl!("Opacity changes evenly between keys"));
                }
                Target::Effect(..) => {
                    ui.weak(tl!("Effect settings change evenly between keys"));
                }
            })
        });
    });
}

fn toolbar(app: &mut ToonApp, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        for (s, label) in
            [(Source::Peg, tl!("Peg Keys")), (Source::Camera, tl!("Camera Keys")), (Source::Opacity, tl!("Opacity Keys")), (Source::Effect, tl!("Effect Keys"))]
        {
            if ui.selectable_label(app.curve_ui.source == s, label).on_hover_text(tl!("Show these keys")).clicked() {
                app.curve_ui.source = s;
            }
        }
        ui.separator();
        match app.curve_ui.source {
            Source::Peg => peg_toolbar(app, ui),
            Source::Camera => {
                ui.label(app.engine.project.camera_name(crate::camera_path::edited_index(app), tl!("Main camera")).to_owned());
                for v in CameraValue::ALL {
                    if ui.selectable_label(app.curve_ui.camera_value == v, camera_label(v)).on_hover_text(tl!("Show and edit this value")).clicked() {
                        app.curve_ui.camera_value = v;
                    }
                }
                ui.separator();
                ui.checkbox(&mut app.curve_ui.overlay, tl!("Other values"))
                    .on_hover_text(tl!("Draw the other values faintly, each scaled to fit, to compare their timing"));
                if ui.button(tl!("Key Here")).on_hover_text(tl!("Set a camera key at the current frame with its values there")).clicked() {
                    let (w, h, frame) = (app.engine.project.width(), app.engine.project.height(), app.frame);
                    let camera = crate::camera_path::edited_index(app);
                    let k = crate::camera_path::edited(app).at(frame, w, h);
                    if app.run(Command::SetCameraKey { frame, x: k.x, y: k.y, zoom: k.zoom, angle: k.angle, camera }) {
                        app.curve_ui.chosen = BTreeSet::from([frame]);
                        app.curve_ui.current = Some(frame);
                    }
                }
            }
            Source::Opacity => {
                let name = app.engine.project.layers.get(app.layer).map(|l| l.name.clone()).unwrap_or_default();
                ui.label(name);
                if ui.button(tl!("Key Here")).on_hover_text(tl!("Set an opacity key at the current frame with the layer's opacity there")).clicked()
                    && let Some(o) = app.engine.project.layers.get(app.layer).map(|l| l.opacity_at(app.frame))
                {
                    let (layer, frame) = (app.layer, app.frame);
                    if app.run(Command::SetOpacityKey { layer, frame, opacity: o }) {
                        app.curve_ui.chosen = BTreeSet::from([frame]);
                        app.curve_ui.current = Some(frame);
                    }
                }
            }
            Source::Effect => effect_toolbar(app, ui),
        }
    });
}

fn effect_toolbar(app: &mut ToonApp, ui: &mut Ui) {
    let li = app.layer;
    let names: Vec<String> =
        app.engine.project.layers.get(li).map(|l| l.effects.iter().map(|fx| crate::effects_panel::effect_name(&fx.kind)).collect()).unwrap_or_default();
    if names.is_empty() {
        ui.weak(tl!("The current layer has no effects"));
        return;
    }
    let mut sel = app.curve_ui.effect.min(names.len() - 1);
    let l = ui.label(tl!("Effect"));
    egui::ComboBox::from_id_salt("curve-effect")
        .selected_text(names.get(sel).cloned().unwrap_or_default())
        .show_ui(ui, |ui| {
            for (i, n) in names.iter().enumerate() {
                ui.selectable_value(&mut sel, i, n);
            }
        })
        .response
        .labelled_by(l.id);
    if sel != app.curve_ui.effect {
        app.curve_ui.effect = sel;
        app.curve_ui.effect_param = 0;
    }
    ui.separator();
    let params = effect_params(&app.engine.project, li, sel);
    if params.is_empty() {
        ui.weak(tl!("This effect has no numbers to key"));
    }
    if app.curve_ui.effect_param >= params.len() {
        app.curve_ui.effect_param = 0;
    }
    for (k, (name, _)) in params.iter().enumerate() {
        if ui.selectable_label(app.curve_ui.effect_param == k, param_label(name)).on_hover_text(tl!("Show and edit this value")).clicked() {
            app.curve_ui.effect_param = k;
        }
    }
    ui.separator();
    ui.checkbox(&mut app.curve_ui.overlay, tl!("Other values"))
        .on_hover_text(tl!("Draw the other values faintly, each scaled to fit, to compare their timing"));
    if ui.button(tl!("Key Here")).on_hover_text(tl!("Set an effect key at the current frame with the effect's settings there")).clicked() {
        let frame = app.frame;
        if app.run(Command::SetEffectKey { layer: li, index: sel, frame, value: None }) {
            app.curve_ui.chosen = BTreeSet::from([frame]);
            app.curve_ui.current = Some(frame);
        }
    }
}

fn peg_toolbar(app: &mut ToonApp, ui: &mut Ui) {
    let l = ui.label(tl!("Peg"));
    let pegs: Vec<(PegId, String)> = app.engine.project.pegs.iter().map(|p| (p.id, p.name.clone())).collect();
    let mut sel = app.peg_ui.selected;
    let name = sel.and_then(|i| pegs.iter().find(|(p, _)| *p == i)).map(|(_, n)| n.clone()).unwrap_or_else(|| tl!("None").to_string());
    egui::ComboBox::from_id_salt("curve-peg")
        .selected_text(name)
        .show_ui(ui, |ui| {
            for (pid, pname) in &pegs {
                ui.selectable_value(&mut sel, Some(*pid), pname);
            }
        })
        .response
        .labelled_by(l.id);
    if sel != app.peg_ui.selected {
        app.peg_ui.selected = sel;
    }
    ui.separator();
    for c in Channel::ALL {
        if ui.selectable_label(app.curve_ui.channel == c, channel_label(c)).on_hover_text(tl!("Show and edit this value")).clicked() {
            app.curve_ui.channel = c;
        }
    }
    ui.separator();
    ui.checkbox(&mut app.curve_ui.overlay, tl!("Other values"))
        .on_hover_text(tl!("Draw the peg's other values faintly, each scaled to fit, to compare their timing"));
    if let Some(id) = app.peg_ui.selected
        && ui.button(tl!("Key Here")).on_hover_text(tl!("Set a key at the current frame with the peg's values there")).clicked()
        && let Some(p) = app.engine.project.peg(id)
    {
        let k = p.at(app.frame);
        let frame = app.frame;
        if app.run(Command::SetPegKey { peg: id, frame, x: k.x, y: k.y, angle: k.angle, scale_x: k.scale_x, scale_y: k.scale_y, skew: k.skew, ease: k.ease }) {
            app.curve_ui.chosen = BTreeSet::from([frame]);
            app.curve_ui.current = Some(frame);
        }
    }
}

/// Each key's ease on a peg (the ease of the segment it starts), by key; empty for other targets.
fn eases(p: &Project, t: Target) -> Vec<Ease> {
    match t {
        Target::Peg(id) => p.peg(id).map(|g| g.keys.iter().map(|k| k.ease).collect()).unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// The view to draw: the one a key drag froze, the one the user zoomed to, or the fitted one.
fn current_view(app: &ToonApp, t: Target, plot: Plot, shown: &[(u32, f32)]) -> View {
    if let Some(d) = app.curve_ui.drag {
        return d.view;
    }
    match app.curve_ui.zoom {
        Some((p, v)) if p == plot => v,
        _ => fit_view(&app.engine.project, t, plot, shown, app.frame),
    }
}

/// Fit the view to the chosen keys, or (none chosen) go back to following every key.
fn fit_chosen(app: &mut ToonApp, t: Target, plot: Plot, shown: &[(u32, f32)]) {
    let picked: Vec<(u32, f32)> = shown.iter().copied().filter(|k| app.curve_ui.chosen.contains(&k.0)).collect();
    app.curve_ui.zoom = match picked.first() {
        Some(&(frame, _)) if picked.len() < shown.len() => {
            let p = &app.engine.project;
            let last = p.length().saturating_sub(1);
            let rough = fit(&picked, &[], plot, rest(p, plot), frame, last);
            let curve = sample(p, t, plot, rough.f0, rough.f1, 256);
            Some((plot, fit(&picked, &curve, plot, rest(p, plot), frame, last)))
        }
        _ => None,
    };
}

fn graph(app: &mut ToonApp, ui: &mut Ui, t: Target, size: egui::Vec2) {
    let channel = plot(app);
    let shown = shown_keys(app, t, channel);
    let key_eases = eases(&app.engine.project, t);
    let last = app.engine.project.length().saturating_sub(1);
    let (_, rect) = ui.allocate_space(size);
    let resp = ui.interact(rect, graph_id(), Sense::click_and_drag());
    let mut view = current_view(app, t, channel, &shown);

    // ----- zoom and pan -----
    let (alt, shift_held) = ui.input(|i| (i.modifiers.alt, i.modifiers.shift));
    if resp.hovered() && app.curve_ui.drag.is_none() {
        let (scroll, pinch, hover) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.pointer.hover_pos()));
        let at = hover.map(|h| view.at_screen(rect, h)).unwrap_or(((view.f0 + view.f1) * 0.5, (view.v0 + view.v1) * 0.5));
        // Ctrl and the wheel (or a pinch) arrive as zoom: values only
        let amount = scroll.y + scroll.x;
        let zoomed = if (pinch - 1.0).abs() > 1e-4 {
            Some(view.zoomed(at, 1.0, 1.0 / pinch))
        } else if amount.abs() > 0.0 {
            let k = (-amount / 200.0).exp();
            // with Shift the wheel arrives sideways: frames only
            Some(if shift_held { view.zoomed(at, k, 1.0) } else { view.zoomed(at, k, k) })
        } else {
            None
        };
        if let Some(z) = zoomed
            && z != view
        {
            view = z;
            app.curve_ui.zoom = Some((channel, z));
        }
    }
    let panning = resp.dragged_by(egui::PointerButton::Middle)
        || (alt
            && resp.dragged_by(egui::PointerButton::Primary)
            && app.curve_ui.drag.is_none()
            && app.curve_ui.boxing.is_none()
            && app.curve_ui.tangent.is_none());
    if panning {
        let d = resp.drag_delta();
        let moved = view.panned(-d.x / view.px_per_frame(rect).max(1e-6), d.y / view.px_per_value(rect).max(1e-9));
        if moved != view {
            view = moved;
            app.curve_ui.zoom = Some((channel, moved));
        }
    }

    // ----- pointer -----
    // a drag picks the key where the button went down, not where the pointer is now
    let primary_start = resp.drag_started_by(egui::PointerButton::Primary) && !alt;
    let origin = if primary_start { ui.input(|i| i.pointer.press_origin()) } else { None };
    if (resp.clicked() || primary_start)
        && !alt
        && let Some(p) = origin.or(resp.interact_pointer_pos())
    {
        resp.request_focus();
        let shift = ui.input(|i| i.modifiers.shift);
        // a tangent handle of the current key comes first: it sits on top of the curve
        let handle = match (t, app.curve_ui.current) {
            (Target::Peg(_), Some(cur)) if primary_start => {
                // a key under the pointer wins a tie: a handle that sits on its key stays put
                let key = shown.iter().map(|(f, v)| view.to_screen(rect, *f as f32, *v).distance(p)).fold(f32::INFINITY, f32::min);
                tangents(&shown, &key_eases, cur, None)
                    .into_iter()
                    .map(|h| (h, view.to_screen(rect, h.at.0, h.at.1).distance(p)))
                    .filter(|(_, d)| *d <= PICK && *d < key)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(h, _)| h)
            }
            _ => None,
        };
        let c = &mut app.curve_ui;
        if let Some(h) = handle {
            let i = shown.iter().position(|k| k.0 == h.from);
            if let Some(value) = i.and_then(|i| key_eases.get(i)).and_then(|e| graph_handles(*e)) {
                c.tangent = Some(TangentDrag { from: h.from, handle: h.handle, value });
            }
        } else {
            match nearest(&shown, &view, rect, p) {
                Some(f) => {
                    if shift && resp.clicked() {
                        if !c.chosen.remove(&f) {
                            c.chosen.insert(f);
                        }
                    } else if !c.chosen.contains(&f) {
                        if !shift {
                            c.chosen.clear();
                        }
                        c.chosen.insert(f);
                    }
                    c.current = Some(f);
                    if primary_start {
                        c.drag = Some(Drag { start: p, now: p, view });
                    }
                }
                None if resp.clicked() => {
                    if !shift {
                        c.chosen.clear();
                    }
                    // a click on the graph goes to that frame
                    let f = view.f0 + (p.x - rect.left()) / view.px_per_frame(rect).max(1e-3);
                    if f.is_finite() {
                        app.frame = (f.round().max(0.0) as u32).min(last);
                    }
                }
                // a drag on empty graph draws a box to choose keys with
                None => c.boxing = Some((p, p)),
            }
        }
    }
    if let Some(p) = resp.interact_pointer_pos() {
        let c = &mut app.curve_ui;
        if let Some(d) = c.drag.as_mut() {
            d.now = p;
        }
        if let Some(b) = c.boxing.as_mut() {
            b.1 = p;
        }
        if let Some(d) = c.tangent.as_mut()
            && resp.dragged()
        {
            d.value = drag_tangent(&shown, d.from, d.handle, d.value, view.at_screen(rect, p));
        }
    }
    let busy = app.curve_ui.drag.is_some() || app.curve_ui.boxing.is_some() || app.curve_ui.tangent.is_some();
    if busy && ui.input_mut(|i| i.consume_key(Modifiers::NONE, egui::Key::Escape)) {
        app.curve_ui.drag = None;
        app.curve_ui.boxing = None;
        app.curve_ui.tangent = None;
    }
    if resp.drag_stopped() {
        if let Some(d) = app.curve_ui.drag.take() {
            let (df, dv) = drag_delta(&d, rect, channel);
            move_chosen(app, t, df, dv);
        }
        if let Some((a, b)) = app.curve_ui.boxing.take() {
            let area = Rect::from_two_pos(a, b);
            let inside: Vec<u32> = shown.iter().filter(|(f, v)| area.contains(view.to_screen(rect, *f as f32, *v))).map(|k| k.0).collect();
            let c = &mut app.curve_ui;
            if !ui.input(|i| i.modifiers.shift) {
                c.chosen.clear();
            }
            c.chosen.extend(inside.iter().copied());
            if let Some(f) = inside.first() {
                c.current = Some(*f);
            }
        }
        if let Some(d) = app.curve_ui.tangent.take()
            && let Target::Peg(peg) = t
        {
            let ease = Ease::Curve { x1: d.value.0, y1: d.value.1, x2: d.value.2, y2: d.value.3 };
            app.run(Command::SetPegEases { peg, frames: vec![d.from], ease });
        }
    } else if busy && !resp.dragged() && !ui.input(|i| i.pointer.any_down()) {
        // the pointer was let go somewhere this widget did not see: drop the preview
        app.curve_ui.drag = None;
        app.curve_ui.boxing = None;
        app.curve_ui.tangent = None;
    }

    // ----- view keys -----
    if resp.has_focus() {
        let (fit_key, zoom_in, zoom_out) = ui.input_mut(|i| {
            let fit_key = i.consume_key(Modifiers::NONE, egui::Key::F);
            let zoom_in = i.consume_key(Modifiers::NONE, egui::Key::Plus) | i.consume_key(Modifiers::NONE, egui::Key::Equals);
            let zoom_out = i.consume_key(Modifiers::NONE, egui::Key::Minus);
            (fit_key, zoom_in, zoom_out)
        });
        if fit_key {
            fit_chosen(app, t, channel, &shown);
        }
        let k = if zoom_in {
            0.8
        } else if zoom_out {
            1.25
        } else {
            1.0
        };
        if k != 1.0 {
            let at = (app.frame as f32, (view.v0 + view.v1) * 0.5);
            app.curve_ui.zoom = Some((channel, view.zoomed(at, k, k)));
        }
    }

    // ----- keyboard -----
    if resp.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { tab: false, horizontal_arrows: true, vertical_arrows: true, escape: false }));
        keyboard(app, ui, t, &shown);
    }

    // ----- paint -----
    let shown = shown_keys(app, t, channel);
    let key_eases = eases(&app.engine.project, t);
    let view = current_view(app, t, channel, &shown);
    app.curve_ui.layout = Some((rect, view));
    let visuals = ui.visuals().clone();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
    let grid = Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color);
    let text = visuals.weak_text_color();
    let font = egui::FontId::proportional(10.0);
    // frame lines, at least 36 points apart
    let ppf = view.px_per_frame(rect);
    let step = [1u32, 2, 5, 10, 12, 24, 48, 100, 250, 500, 1000, 5000, 10_000].into_iter().find(|s| *s as f32 * ppf >= 36.0).unwrap_or(65_536);
    let mut f = (view.f0.max(0.0) as u32).div_ceil(step) * step;
    let mut lines = 0;
    while (f as f32) <= view.f1 && lines < 200 {
        let x = view.to_screen(rect, f as f32, 0.0).x;
        painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], grid);
        painter.text(pos2(x + 2.0, rect.bottom() - 2.0), egui::Align2::LEFT_BOTTOM, (f + 1).to_string(), font.clone(), text);
        f += step;
        lines += 1;
    }
    for k in 0..=4 {
        let v = view.v0 + (view.v1 - view.v0) * k as f32 / 4.0;
        let y = view.to_screen(rect, view.f0, v).y;
        painter.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], grid);
        painter.text(pos2(rect.left() + 2.0, y - 1.0), egui::Align2::LEFT_BOTTOM, format!("{v:.2}"), font.clone(), text);
    }
    let cur = view.to_screen(rect, app.frame as f32, 0.0).x;
    painter.line_segment([pos2(cur, rect.top()), pos2(cur, rect.bottom())], Stroke::new(1.5, visuals.selection.stroke.color.gamma_multiply(0.7)));

    // curves, sampled once per change of keys, view or width
    let width = (rect.width().max(2.0) as usize).min(tooncraft_doc::peg::MAX_SAMPLES);
    let stamp = Some((app.engine.changes(), t));
    let cache = &mut app.curve_ui.cache;
    if cache.stamp != stamp || cache.view != Some(view) || cache.width != width {
        cache.stamp = stamp;
        cache.view = Some(view);
        cache.width = width;
        let p = &app.engine.project;
        cache.curves = plots(p, t).into_iter().map(|c| (c, sample(p, t, c, view.f0, view.f1, width))).collect();
    }
    let accent = visuals.selection.bg_fill.gamma_multiply(1.6);
    for (c, pts) in &app.curve_ui.cache.curves {
        if *c == channel {
            let line: Vec<Pos2> = pts.iter().map(|(f, v)| view.to_screen(rect, *f, *v)).collect();
            painter.add(egui::Shape::line(line, Stroke::new(2.0, accent)));
        } else if app.curve_ui.overlay {
            let (lo, hi) = pts.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), (_, v)| (a.min(*v), b.max(*v)));
            if !(hi - lo).is_finite() || hi - lo < 1e-6 {
                continue;
            }
            let line: Vec<Pos2> = pts
                .iter()
                .map(|(f, v)| {
                    let x = view.to_screen(rect, *f, 0.0).x;
                    pos2(x, rect.bottom() - 6.0 - (v - lo) / (hi - lo) * (rect.height() - 12.0))
                })
                .collect();
            painter.add(egui::Shape::line(line, Stroke::new(1.0, text.gamma_multiply(0.6))));
        }
    }
    // keys, and where a drag would put them
    let (df, dv) = app.curve_ui.drag.map(|d| drag_delta(&d, rect, channel)).unwrap_or((0, 0.0));
    for &(frame, value) in &shown {
        let p = view.to_screen(rect, frame as f32, value);
        let chosen = app.curve_ui.chosen.contains(&frame);
        diamond(&painter, p, if chosen { 6.0 } else { 4.5 }, if chosen { Color32::WHITE } else { visuals.widgets.inactive.fg_stroke.color }, accent);
        if app.curve_ui.current == Some(frame) {
            painter.circle_stroke(p, 9.0, Stroke::new(1.5, visuals.selection.stroke.color));
        }
        if chosen && app.curve_ui.drag.is_some() {
            let q = view.to_screen(rect, frame as f32 + df as f32, value + dv);
            diamond(&painter, q, 5.0, accent.gamma_multiply(0.6), accent);
        }
    }
    // the current peg key's tangents
    if let (Target::Peg(_), Some(cur)) = (t, app.curve_ui.current) {
        let weak = Stroke::new(1.0, visuals.weak_text_color());
        for h in tangents(&shown, &key_eases, cur, app.curve_ui.tangent) {
            let a = view.to_screen(rect, h.anchor.0, h.anchor.1);
            let b = view.to_screen(rect, h.at.0, h.at.1);
            painter.line_segment([a, b], weak);
            let live = app.curve_ui.tangent.is_some_and(|d| d.from == h.from && d.handle == h.handle);
            painter.circle_filled(b, if live { 5.0 } else { 4.0 }, if live { accent } else { Color32::WHITE });
        }
    }
    if let Some((a, b)) = app.curve_ui.boxing {
        let area = Rect::from_two_pos(a, b);
        painter.rect_filled(area, 0.0, visuals.selection.bg_fill.gamma_multiply(0.15));
        painter.rect_stroke(area, 0.0, Stroke::new(1.0, visuals.selection.stroke.color), egui::StrokeKind::Inside);
    }
    if app.curve_ui.tangent.is_some() {
        painter.text(
            rect.right_top() + vec2(-6.0, 4.0),
            egui::Align2::RIGHT_TOP,
            tl!("Tangent: the ease of this key, for every value of the peg (Escape cancels)"),
            egui::FontId::proportional(12.0),
            visuals.text_color(),
        );
    }
    if app.curve_ui.drag.is_some() {
        painter.text(
            rect.right_top() + vec2(-6.0, 4.0),
            egui::Align2::RIGHT_TOP,
            tlf!("{f} frames, {v} (Escape cancels)", f = format!("{df:+}"), v = format!("{dv:+.2}")),
            egui::FontId::proportional(12.0),
            visuals.text_color(),
        );
    }
    painter.rect_stroke(rect, 3.0, if resp.has_focus() { visuals.selection.stroke } else { grid }, egui::StrokeKind::Inside);

    let current = app.curve_ui.current.and_then(|f| shown.iter().position(|k| k.0 == f));
    let value = current.and_then(|i| shown.get(i)).map(|k| k.1).unwrap_or(0.0);
    let label = match current.and_then(|i| shown.get(i).map(|k| (i, k.0))) {
        Some((i, f)) => tlf!(
            "{name} curve: key {n} of {count} at frame {frame}, value {value}; {chosen} chosen",
            name = plot_label(&app.engine.project, t, channel),
            n = i + 1,
            count = shown.len(),
            frame = f + 1,
            value = format!("{value:.2}"),
            chosen = app.curve_ui.chosen.len()
        ),
        None => tlf!("{name} curve: {count} keys", name = plot_label(&app.engine.project, t, channel), count = shown.len()),
    };
    resp.widget_info(|| egui::WidgetInfo::slider(true, value as f64, label.clone()));
}

fn diamond(painter: &egui::Painter, c: Pos2, r: f32, fill: Color32, edge: Color32) {
    let pts = vec![c + vec2(0.0, -r), c + vec2(r, 0.0), c + vec2(0.0, r), c + vec2(-r, 0.0)];
    painter.add(egui::Shape::convex_polygon(pts, fill, Stroke::new(1.5, edge)));
}

fn keyboard(app: &mut ToonApp, ui: &mut Ui, t: Target, shown: &[(u32, f32)]) {
    use egui::Key::*;
    let (slide, extend, step, value, all, delete, go) = ui.input_mut(|i| {
        let mut n = |m: Modifiers, k| i.consume_key(m, k) as i32;
        // the most specific modifiers first: consume_key ignores extra Shift
        let slide_far = n(Modifiers::ALT | Modifiers::SHIFT, ArrowRight) - n(Modifiers::ALT | Modifiers::SHIFT, ArrowLeft);
        let slide = n(Modifiers::ALT, ArrowRight) - n(Modifiers::ALT, ArrowLeft);
        let extend = n(Modifiers::SHIFT, ArrowRight) - n(Modifiers::SHIFT, ArrowLeft);
        let step = n(Modifiers::NONE, ArrowRight) - n(Modifiers::NONE, ArrowLeft);
        let far = n(Modifiers::SHIFT, ArrowUp) - n(Modifiers::SHIFT, ArrowDown);
        let near = n(Modifiers::NONE, ArrowUp) - n(Modifiers::NONE, ArrowDown);
        let all = n(Modifiers::COMMAND, A) > 0;
        let delete = n(Modifiers::NONE, Delete) + n(Modifiers::NONE, Backspace) > 0;
        let go = n(Modifiers::NONE, Enter) > 0;
        (10 * slide_far + slide, extend, step, 10 * far + near, all, delete, go)
    });
    let frames: Vec<u32> = shown.iter().map(|k| k.0).collect();
    let c = &mut app.curve_ui;
    let walk = step + extend;
    if walk != 0 && !frames.is_empty() {
        let at = c.current.and_then(|f| frames.iter().position(|g| *g == f));
        let i = match at {
            Some(i) => (i as i64 + walk as i64).clamp(0, frames.len() as i64 - 1) as usize,
            None if walk > 0 => 0,
            None => frames.len() - 1,
        };
        if let Some(f) = frames.get(i).copied() {
            if extend == 0 {
                c.chosen.clear();
            }
            c.chosen.insert(f);
            c.current = Some(f);
        }
    }
    if all {
        c.chosen = frames.iter().copied().collect();
        if c.current.is_none() {
            c.current = frames.first().copied();
        }
    }
    if go && let Some(f) = c.current {
        app.frame = f;
    }
    if c.chosen.is_empty()
        && let Some(f) = c.current
    {
        c.chosen.insert(f);
    }
    if slide != 0 {
        move_chosen(app, t, slide as i64, 0.0);
    }
    if value != 0 {
        let p = plot(app);
        let by = round_value(p, value as f32 * self::step(p));
        move_chosen(app, t, 0, by);
    }
    if delete && !app.curve_ui.chosen.is_empty() {
        let frames: Vec<u32> = app.curve_ui.chosen.iter().copied().collect();
        if app.run(remove_command(t, frames)) {
            app.curve_ui.chosen.clear();
            app.curve_ui.current = None;
        }
    }
}

/// Ease buttons for the chosen keys and a box with the two timing handles of the first one.
fn ease_box(app: &mut ToonApp, ui: &mut Ui, id: PegId, peg: &Peg) {
    let chosen: Vec<u32> = app.curve_ui.chosen.iter().copied().collect();
    let n = chosen.len();
    ui.label(if n == 0 { tl!("Choose keys to ease them").to_string() } else { tlf!("Ease for {n} chosen keys", n = n) });
    let mut set = None;
    ui.add_enabled_ui(n > 0, |ui| {
        ui.horizontal_wrapped(|ui| {
            for e in Ease::PRESETS {
                if ui.button(crate::pegs::ease_label(e)).clicked() {
                    set = Some(e);
                }
            }
        });
    });
    // the first chosen key's curve (handles for presets come from the preset)
    let first = chosen.first().and_then(|f| peg.keys.iter().find(|k| k.frame == *f)).map(|k| k.ease);
    let stored = first.and_then(|e| e.handles()).unwrap_or((0.42, 0.0, 0.58, 1.0));
    let mut h = app.curve_ui.handle_drag.map(|d| d.value).unwrap_or(stored);
    let (_, rect) = ui.allocate_space(vec2(150.0, 110.0));
    let resp = ui.interact(rect, handles_id(), if n > 0 { Sense::click_and_drag() } else { Sense::hover() });
    let inner = rect.shrink2(vec2(8.0, 22.0));
    let to = |x: f32, y: f32| pos2(inner.left() + x * inner.width(), inner.bottom() - y * inner.height());
    let from = |p: Pos2| ((p.x - inner.left()) / inner.width().max(1.0), (inner.bottom() - p.y) / inner.height().max(1.0));
    if n > 0 {
        if resp.drag_started()
            && let Some(p) = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos())
        {
            resp.request_focus();
            let d1 = to(h.0, h.1).distance(p);
            let d2 = to(h.2, h.3).distance(p);
            app.curve_ui.handle_drag = Some(HandleDrag { handle: if d1 <= d2 { 0 } else { 1 }, value: h });
        }
        if let Some(d) = app.curve_ui.handle_drag.as_mut()
            && resp.dragged()
            && let Some(p) = resp.interact_pointer_pos()
        {
            let (x, y) = from(p);
            if d.handle == 0 {
                (d.value.0, d.value.1) = (x, y);
            } else {
                (d.value.2, d.value.3) = (x, y);
            }
            // clamp the preview the way the key will be clamped
            if let Some(c) = (Ease::Curve { x1: d.value.0, y1: d.value.1, x2: d.value.2, y2: d.value.3 }).handles() {
                d.value = c;
            }
            h = d.value;
        }
        if app.curve_ui.handle_drag.is_some() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, egui::Key::Escape)) {
            app.curve_ui.handle_drag = None;
            h = stored;
        }
        if resp.drag_stopped()
            && let Some(d) = app.curve_ui.handle_drag.take()
        {
            set = Some(Ease::Curve { x1: d.value.0, y1: d.value.1, x2: d.value.2, y2: d.value.3 });
        } else if app.curve_ui.handle_drag.is_some() && !resp.dragged() && !ui.input(|i| i.pointer.any_down()) {
            app.curve_ui.handle_drag = None;
        }
    }
    let visuals = ui.visuals().clone();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
    painter.rect_stroke(inner, 0.0, Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color), egui::StrokeKind::Inside);
    let accent = visuals.selection.bg_fill.gamma_multiply(1.6);
    let hold = first == Some(Ease::Hold) && app.curve_ui.handle_drag.is_none();
    let curve = Ease::Curve { x1: h.0, y1: h.1, x2: h.2, y2: h.3 };
    let pts: Vec<Pos2> = (0..=40)
        .map(|i| {
            let t = i as f32 / 40.0;
            let v = if hold { if t >= 1.0 { 1.0 } else { 0.0 } } else { curve.apply(t) };
            to(t, v)
        })
        .collect();
    painter.add(egui::Shape::line(pts, Stroke::new(2.0, accent)));
    if n > 0 && !hold {
        let weak = Stroke::new(1.0, visuals.weak_text_color());
        painter.line_segment([to(0.0, 0.0), to(h.0, h.1)], weak);
        painter.line_segment([to(1.0, 1.0), to(h.2, h.3)], weak);
        painter.circle_filled(to(h.0, h.1), 4.5, Color32::WHITE);
        painter.circle_filled(to(h.2, h.3), 4.5, Color32::WHITE);
    }
    painter.rect_stroke(rect, 3.0, if resp.has_focus() { visuals.selection.stroke } else { Stroke::NONE }, egui::StrokeKind::Inside);
    let label =
        tlf!("Ease handles: {a}, {b} and {c}, {d}", a = format!("{:.2}", h.0), b = format!("{:.2}", h.1), c = format!("{:.2}", h.2), d = format!("{:.2}", h.3));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, n > 0, label.clone()));
    // typed handle values, applied to every chosen key
    if n > 0 {
        let mut typed = app.curve_ui.typed.unwrap_or(h);
        let mut changed = false;
        let mut dragging = false;
        egui::Grid::new("curve-handles").num_columns(2).spacing(vec2(6.0, 3.0)).show(ui, |ui| {
            for (label, v) in [
                (tl!("Handle 1 time"), &mut typed.0),
                (tl!("Handle 1 value"), &mut typed.1),
                (tl!("Handle 2 time"), &mut typed.2),
                (tl!("Handle 2 value"), &mut typed.3),
            ] {
                let l = ui.label(label);
                let r = ui.add(egui::DragValue::new(v).speed(0.01).max_decimals(2)).labelled_by(l.id);
                // a pointer drag on the number is applied once, on release
                changed |= (r.changed() && !r.dragged()) || r.drag_stopped();
                dragging |= r.dragged() && !r.drag_stopped();
                ui.end_row();
            }
        });
        app.curve_ui.typed = (dragging && !changed).then_some(typed);
        if changed && typed != stored {
            set = Some(Ease::Curve { x1: typed.0, y1: typed.1, x2: typed.2, y2: typed.3 });
        }
    }
    if let Some(ease) = set
        && n > 0
    {
        app.run(Command::SetPegEases { peg: id, frames: chosen, ease });
    }
}
