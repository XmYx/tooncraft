//! The brush editor, shown in the Brush panel under the basic settings: tip shape, a response
//! curve for every pairing of an input (pressure, tilt, speed, direction, chance) and a dab
//! property (size, opacity, flow, scatter, angle), jitter, grain textures, wet mixing, and a live
//! preview stroke.
//!
//! Everything that can be dragged also has a keyboard path: the curve editor takes the arrow
//! keys when focused (Left/Right pick a point, Up/Down move it, Alt+Left/Right slide it sideways,
//! Insert adds a point, Delete removes it) and has typed fields for the selected point.

use egui::{Color32, Id, Modifiers, Pos2, Rect, Sense, Stroke, Ui, WidgetInfo, pos2, vec2};
use tooncraft_brush::{Brush, BrushKind, Curve, GrainKind, Images, MAX_POINTS, Source, Target};

use crate::app::ToonApp;

/// What the dynamics section is editing: one source driving one target, and a point of its curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EditorState {
    pub target: Target,
    pub source: Source,
    pub point: usize,
}

impl Default for EditorState {
    fn default() -> Self {
        Self { target: Target::Size, source: Source::Pressure, point: 0 }
    }
}

fn state_id() -> Id {
    Id::unique("brush-editor-state")
}

/// The curve editor's widget id (tests and keyboard focus use it).
pub fn curve_id() -> Id {
    Id::unique("brush-editor-curve")
}

pub fn state(ctx: &egui::Context) -> EditorState {
    ctx.data(|d| d.get_temp::<EditorState>(state_id())).unwrap_or_default()
}

fn set_state(ctx: &egui::Context, s: EditorState) {
    ctx.data_mut(|d| d.insert_temp(state_id(), s));
}

pub fn target_label(t: Target) -> String {
    match t {
        Target::Size => tl!("Size"),
        Target::Opacity => tl!("Opacity"),
        Target::Flow => tl!("Flow"),
        Target::Scatter => tl!("Scatter"),
        Target::Angle => tl!("Angle"),
    }
    .to_string()
}

pub fn source_label(s: Source) -> String {
    match s {
        Source::Pressure => tl!("Pressure"),
        Source::Tilt => tl!("Tilt"),
        Source::Speed => tl!("Speed"),
        Source::Rotation => tl!("Direction"),
        Source::Random => tl!("Random"),
        Source::Barrel => tl!("Pen rotation"),
    }
    .to_string()
}

pub fn grain_label(k: GrainKind) -> String {
    match k {
        GrainKind::Paper => tl!("Paper"),
        GrainKind::Canvas => tl!("Canvas weave"),
        GrainKind::Speckle => tl!("Speckle"),
        GrainKind::Clouds => tl!("Clouds"),
        GrainKind::Image => tl!("Image"),
    }
    .to_string()
}

fn slider(ui: &mut Ui, label: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>) -> bool {
    let l = ui.label(label);
    ui.add(egui::Slider::new(v, range).max_decimals(2)).labelled_by(l.id).changed()
}

/// All sections of the editor for the brush of `kind`.
pub fn sections(app: &mut ToonApp, ui: &mut Ui, kind: BrushKind) {
    preview(app, ui, kind);
    // the `--dual-tip` and `--impasto` launch states start with their section in view: the two
    // long sections above it start folded, and it is scrolled to for its first few frames (while
    // the panel settles its layout)
    let focus = ui.ctx().data(|d| d.get_temp::<&'static str>(focus_id()));
    let folded = focus.is_some();
    egui::CollapsingHeader::new(tl!("Tip shape")).default_open(!folded).show(ui, |ui| shape(app, ui, kind));
    egui::CollapsingHeader::new(tl!("Dynamics")).default_open(!folded).show(ui, |ui| dynamics(app, ui, kind));
    egui::CollapsingHeader::new(tl!("Jitter")).default_open(false).show(ui, |ui| jitter(app, ui, kind));
    if kind != BrushKind::Eraser {
        egui::CollapsingHeader::new(tl!("Colour jitter")).default_open(false).show(ui, |ui| colour_jitter(app, ui, kind));
    }
    let section = egui::CollapsingHeader::new(tl!("Dual tip")).default_open(focus == Some("dual")).show(ui, |ui| dual(app, ui, kind));
    if focus == Some("dual") {
        scroll_once(ui, &section.header_response);
    }
    if !matches!(kind, BrushKind::Eraser | BrushKind::Smudge) {
        let section = egui::CollapsingHeader::new(tl!("Thick paint")).default_open(focus == Some("impasto")).show(ui, |ui| impasto(app, ui, kind));
        if focus == Some("impasto") {
            scroll_once(ui, &section.header_response);
        }
    }
    egui::CollapsingHeader::new(tl!("Grain texture")).default_open(false).show(ui, |ui| grain(app, ui, kind));
    if kind != BrushKind::Eraser {
        egui::CollapsingHeader::new(tl!("Wet mixing")).default_open(false).show(ui, |ui| wet(app, ui, kind));
    }
}

fn shape(app: &mut ToonApp, ui: &mut Ui, kind: BrushKind) {
    let b = app.brush_mut(kind);
    egui::Grid::new("brush-shape-grid").num_columns(2).spacing(vec2(8.0, 5.0)).show(ui, |ui| {
        slider(ui, tl!("Roundness"), &mut b.roundness, 0.1..=1.0);
        ui.end_row();
        let l = ui.label(tl!("Tip angle"));
        ui.add(egui::Slider::new(&mut b.angle, -180.0..=180.0).max_decimals(0).suffix("°")).labelled_by(l.id);
        ui.end_row();
        if kind != BrushKind::Eraser {
            crate::layer_ops::compose_combo(ui, &mut b.compose);
            ui.end_row();
        }
        // how an image tip is laid along the stroke, and tips made of several cells
        if b.tip.is_some() {
            use tooncraft_brush::{TipMode, TipOrder};
            let l = ui.label(tl!("Tip layout"));
            let name = |m: TipMode| match m {
                TipMode::Stamp => tl!("Stamp"),
                TipMode::Pattern => tl!("Pattern along the stroke"),
                TipMode::Ribbon => tl!("Ribbon"),
            };
            egui::ComboBox::from_id_salt("brush-tip-mode")
                .selected_text(name(b.tip_mode))
                .show_ui(ui, |ui| {
                    for m in TipMode::ALL {
                        ui.selectable_value(&mut b.tip_mode, m, name(m));
                    }
                })
                .response
                .labelled_by(l.id)
                .on_hover_text(tl!(
                    "Stamp: the tip at every dab. Pattern: copies end to end, turned along the stroke. Ribbon: the image stretched along the stroke"
                ));
            ui.end_row();
            let l = ui.label(tl!("Tip cells"));
            ui.add(egui::DragValue::new(&mut b.tip_cells).range(1..=tooncraft_brush::MAX_TIP_CELLS))
                .labelled_by(l.id)
                .on_hover_text(tl!("An animated tip: the image is this many pictures side by side"));
            ui.end_row();
            if b.tip_cells > 1 {
                let l = ui.label(tl!("Cell order"));
                let name = |o: TipOrder| match o {
                    TipOrder::Sequence => tl!("In turn along the stroke"),
                    TipOrder::Random => tl!("Random"),
                    TipOrder::Frame => tl!("By timeline frame"),
                };
                egui::ComboBox::from_id_salt("brush-tip-order")
                    .selected_text(name(b.tip_order))
                    .show_ui(ui, |ui| {
                        for o in TipOrder::ALL {
                            ui.selectable_value(&mut b.tip_order, o, name(o));
                        }
                    })
                    .response
                    .labelled_by(l.id);
                ui.end_row();
            }
        }
    });
}

/// The room a dynamics row needs beside its slider's rail: the longest source name, the slider's
/// number box, the Curve button and the gaps between them.
const DYNAMICS_ROW_REST: f32 = 232.0;

fn dynamics(app: &mut ToonApp, ui: &mut Ui, kind: BrushKind) {
    let ctx = ui.ctx().clone();
    let mut st = state(&ctx);
    ui.horizontal_wrapped(|ui| {
        for t in Target::ALL {
            let selected = st.target == t;
            let name = target_label(t);
            let r = ui.selectable_label(selected, &name);
            let label = tlf!("Dynamics for {target}", target = name);
            r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, selected, label.clone()));
            if r.clicked() {
                st.target = t;
                st.point = 0;
            }
        }
    });
    let b = app.brush_mut(kind);
    // the row is a name, a slider with its number and the Curve button: in a narrow panel the
    // slider gives way, so the button stays inside the panel
    let slider_width = (ui.available_width() - DYNAMICS_ROW_REST).clamp(36.0, ui.spacing().slider_width);
    egui::Grid::new("brush-dynamics-grid").num_columns(3).spacing(vec2(8.0, 5.0)).show(ui, |ui| {
        ui.spacing_mut().slider_width = slider_width;
        for s in Source::ALL {
            let l = ui.label(source_label(s));
            let m = b.dynamics.response.get_mut(st.target, s);
            ui.add(egui::Slider::new(&mut m.amount, -1.0..=1.0).max_decimals(2)).labelled_by(l.id);
            let selected = st.source == s;
            let r = ui.selectable_label(selected, tl!("Curve"));
            let label = tlf!("Edit the curve of {source}", source = source_label(s));
            r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, selected, label.clone()));
            if r.clicked() {
                st.source = s;
                st.point = 0;
            }
            ui.end_row();
        }
    });
    let name = tlf!("Curve: {source} to {target}", source = source_label(st.source), target = target_label(st.target));
    let curve = &mut b.dynamics.response.get_mut(st.target, st.source).curve;
    curve_editor(ui, curve, &mut st.point, &name);
    egui::Grid::new("brush-dynamics-limits").num_columns(2).spacing(vec2(8.0, 5.0)).show(ui, |ui| {
        slider(ui, tl!("Smallest size"), &mut b.dynamics.min_size, 0.01..=1.0);
        ui.end_row();
        slider(ui, tl!("Shape from tilt"), &mut b.dynamics.tilt, 0.0..=1.0);
        ui.end_row();
    });
    set_state(&ctx, st);
}

/// Quick access to the random mappings: how much chance varies each property of every dab.
fn jitter(app: &mut ToonApp, ui: &mut Ui, kind: BrushKind) {
    let b = app.brush_mut(kind);
    egui::Grid::new("brush-jitter-grid").num_columns(2).spacing(vec2(8.0, 5.0)).show(ui, |ui| {
        for (t, label) in [
            (Target::Size, tl!("Size jitter")),
            (Target::Opacity, tl!("Opacity jitter")),
            (Target::Flow, tl!("Flow jitter")),
            (Target::Scatter, tl!("Position jitter")),
            (Target::Angle, tl!("Angle jitter")),
        ] {
            let l = ui.label(label);
            let m = b.dynamics.response.get_mut(t, Source::Random);
            ui.add(egui::Slider::new(&mut m.amount, 0.0..=1.0).max_decimals(2)).labelled_by(l.id);
            ui.end_row();
        }
        let l = ui.label(tl!("Dabs per step"));
        ui.add(egui::Slider::new(&mut b.count, 1..=tooncraft_brush::MAX_COUNT))
            .labelled_by(l.id)
            .on_hover_text(tl!("More than one, with position jitter, makes a spray"));
        ui.end_row();
    });
}

fn colour_jitter(app: &mut ToonApp, ui: &mut Ui, kind: BrushKind) {
    let b = app.brush_mut(kind);
    egui::Grid::new("brush-colour-jitter-grid").num_columns(2).spacing(vec2(8.0, 5.0)).show(ui, |ui| {
        let l = ui.label(tl!("Hue jitter"));
        ui.add(egui::Slider::new(&mut b.jitter.hue, 0.0..=0.5).max_decimals(2)).labelled_by(l.id);
        ui.end_row();
        let l = ui.label(tl!("Saturation jitter"));
        ui.add(egui::Slider::new(&mut b.jitter.saturation, 0.0..=1.0).max_decimals(2)).labelled_by(l.id);
        ui.end_row();
        let l = ui.label(tl!("Brightness jitter"));
        ui.add(egui::Slider::new(&mut b.jitter.value, 0.0..=1.0).max_decimals(2)).labelled_by(l.id);
        ui.end_row();
    });
    ui.checkbox(&mut b.jitter.per_stroke, tl!("Once per stroke")).on_hover_text(tl!("One colour change for the whole stroke instead of one per dab"));
}

/// The section a launch state shows (`"dual"` or `"impasto"`).
fn focus_id() -> Id {
    Id::unique("brush-editor-focus")
}

/// Scroll a launch state's section into view, for its first few frames only.
fn scroll_once(ui: &Ui, header: &egui::Response) {
    let left = ui.ctx().data(|d| d.get_temp::<u8>(focus_id().with("scroll"))).unwrap_or(0);
    if left > 0 {
        header.scroll_to_me_animation(Some(egui::Align::Min), egui::style::ScrollAnimation::none());
        ui.ctx().data_mut(|d| d.insert_temp(focus_id().with("scroll"), left - 1));
    }
}

/// Start the brush editor on one section (launch states for screenshots).
fn focus(ctx: &egui::Context, section: &'static str) {
    ctx.data_mut(|d| {
        d.insert_temp(focus_id(), section);
        d.insert_temp(focus_id().with("scroll"), 4u8);
    });
}

/// Thick paint (impasto): the paint stands up from the paper and is lit from one side.
fn impasto(app: &mut ToonApp, ui: &mut Ui, kind: BrushKind) {
    use tooncraft_brush::Impasto;
    let b = app.brush_mut(kind);
    let mut on = b.impasto.is_some();
    if ui
        .checkbox(&mut on, tl!("Use thick paint"))
        .on_hover_text(tl!("The paint stands up from the paper, thicker where it is laid over and over, and is lit from one side when the stroke ends"))
        .changed()
    {
        b.impasto = on.then(Impasto::default);
    }
    let Some(t) = b.impasto.as_mut() else { return };
    egui::Grid::new("brush-impasto-grid").num_columns(2).spacing(vec2(8.0, 5.0)).show(ui, |ui| {
        slider(ui, tl!("Paint depth"), &mut t.depth, 0.0..=1.0);
        ui.end_row();
        let l = ui.label(tl!("Light from"));
        ui.add(egui::Slider::new(&mut t.light, -180.0..=180.0).max_decimals(0).suffix("°"))
            .labelled_by(l.id)
            .on_hover_text(tl!("The direction the light comes from: 0° from the right, -90° from the top"));
        ui.end_row();
        slider(ui, tl!("Shine"), &mut t.shine, 0.0..=1.0);
        ui.end_row();
    });
}

/// Launch state (`--impasto`): the ink with thick paint, its section open, and a few strokes
/// drawn on the current drawing to show the light.
pub fn launch_impasto(app: &mut ToonApp, ctx: &egui::Context) {
    let b = app.brush_mut(BrushKind::Ink);
    b.impasto = Some(tooncraft_brush::Impasto { depth: 0.8, ..Default::default() });
    b.size = 36.0;
    b.color = [200, 90, 40, 255];
    let brush = *b;
    app.tool = crate::app::Tool::Ink;
    app.workspace.raise(crate::dock::Pane::Brush);
    let (w, h) = (app.engine.project.width() as f32, app.engine.project.height() as f32);
    for k in 0..3 {
        let y = h * (0.3 + 0.15 * k as f32);
        let samples = (0..80)
            .map(|i| {
                let t = i as f32 / 79.0;
                tooncraft_brush::Sample::at(w * (0.25 + 0.5 * t), y + (t * 6.0).sin() * 30.0, 0.6 + 0.4 * (t * 3.0).sin().abs(), i as f64 * 0.01)
            })
            .collect();
        let (layer, frame) = (app.layer, app.frame);
        app.run(tooncraft_engine::Command::Stroke {
            layer,
            frame,
            brush: tooncraft_brush::Brush { color: [200 - 60 * k as u8, 90 + 40 * k as u8, 40 + 60 * k as u8, 255], ..brush },
            samples,
        });
    }
    focus(ctx, "impasto");
}

/// Launch state (`--dual-tip`): the chalk with a dual tip, its editor section open.
pub fn launch_dual(app: &mut ToonApp, ctx: &egui::Context) {
    let b = app.brush_mut(BrushKind::Chalk);
    b.dual = Some(tooncraft_brush::Dual { size: 0.3, scatter: 0.45, count: 4, ..Default::default() });
    b.size = 40.0;
    app.tool = crate::app::Tool::Chalk;
    app.workspace.raise(crate::dock::Pane::Brush);
    focus(ctx, "dual");
}

pub fn dual_mode_label(m: tooncraft_brush::DualMode) -> &'static str {
    use tooncraft_brush::DualMode;
    match m {
        DualMode::Multiply => tl!("Both tips"),
        DualMode::Darken => tl!("The fainter tip"),
        DualMode::Subtract => tl!("Cut out by the second tip"),
    }
}

/// A second tip stamped with every dab that masks the first.
fn dual(app: &mut ToonApp, ui: &mut Ui, kind: BrushKind) {
    use tooncraft_brush::{Dual, DualMode, MAX_DUAL_COUNT};
    let tips: Vec<(u64, String)> = app.engine.project.tips.iter().map(|(id, t)| (*id, t.name.clone())).collect();
    let b = app.brush_mut(kind);
    let mut on = b.dual.is_some();
    if ui
        .checkbox(&mut on, tl!("Second tip"))
        .on_hover_text(tl!("Stamp a second tip with every dab, scattered and turned on its own, that masks the first: dry-brush and sponge textures"))
        .changed()
    {
        b.dual = on.then(Dual::default);
    }
    let Some(d) = b.dual.as_mut() else { return };
    egui::Grid::new("brush-dual-grid").num_columns(2).spacing(vec2(8.0, 5.0)).show(ui, |ui| {
        let l = ui.label(tl!("Second tip image"));
        let name = |id: Option<u64>| id.and_then(|i| tips.iter().find(|t| t.0 == i)).map(|t| t.1.clone()).unwrap_or_else(|| tl!("Round").to_string());
        egui::ComboBox::from_id_salt("brush-dual-tip")
            .selected_text(name(d.tip))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut d.tip, None, tl!("Round"));
                for (id, n) in &tips {
                    ui.selectable_value(&mut d.tip, Some(*id), n);
                }
            })
            .response
            .labelled_by(l.id);
        ui.end_row();
        let l = ui.label(tl!("Masking"));
        egui::ComboBox::from_id_salt("brush-dual-mode")
            .selected_text(dual_mode_label(d.mode))
            .show_ui(ui, |ui| {
                for m in DualMode::ALL {
                    ui.selectable_value(&mut d.mode, m, dual_mode_label(m));
                }
            })
            .response
            .labelled_by(l.id)
            .on_hover_text(tl!("Both tips: paint only where both cover. The fainter tip: the lesser of the two. Cut out: the second tip makes holes"));
        ui.end_row();
        slider(ui, tl!("Second tip size"), &mut d.size, 0.05..=2.0);
        ui.end_row();
        if d.tip.is_none() {
            slider(ui, tl!("Second tip hardness"), &mut d.hardness, 0.0..=1.0);
            ui.end_row();
        }
        slider(ui, tl!("Second tip scatter"), &mut d.scatter, 0.0..=1.0);
        ui.end_row();
        let l = ui.label(tl!("Second tip copies"));
        ui.add(egui::DragValue::new(&mut d.count).range(1..=MAX_DUAL_COUNT)).labelled_by(l.id);
        ui.end_row();
        ui.label("");
        ui.checkbox(&mut d.rotate, tl!("Turn each copy at random"));
        ui.end_row();
    });
}

fn grain(app: &mut ToonApp, ui: &mut Ui, kind: BrushKind) {
    let has_images = !app.engine.project.tips.is_empty();
    let b = app.brush_mut(kind);
    let l = ui.label(tl!("Texture"));
    let mut choice = b.grain_kind;
    egui::ComboBox::from_id_salt("brush-grain-kind")
        .selected_text(grain_label(choice))
        .show_ui(ui, |ui| {
            for k in GrainKind::ALL {
                if k == GrainKind::Image && !has_images {
                    continue;
                }
                ui.selectable_value(&mut choice, k, grain_label(k));
            }
        })
        .response
        .labelled_by(l.id);
    b.grain_kind = choice;
    slider(ui, tl!("Grain strength"), &mut b.grain, 0.0..=1.0);
    slider(ui, tl!("Grain size"), &mut b.grain_scale, 0.5..=16.0);
    slider(ui, tl!("Grain rotation"), &mut b.grain_angle, -180.0..=180.0);
    slider(ui, tl!("Grain contrast"), &mut b.grain_contrast, 0.1..=tooncraft_brush::MAX_GRAIN_CONTRAST);
    if b.grain_kind == GrainKind::Image {
        let current = b.grain_image;
        let tips: Vec<(u64, String)> = app.engine.project.tips.iter().map(|(id, t)| (*id, t.name.clone())).collect();
        let name = |id: Option<u64>| id.and_then(|i| tips.iter().find(|t| t.0 == i)).map(|t| t.1.clone()).unwrap_or_else(|| tl!("None").to_string());
        let l = ui.label(tl!("Grain image"));
        let mut pick = current;
        egui::ComboBox::from_id_salt("brush-grain-image")
            .selected_text(name(current))
            .show_ui(ui, |ui| {
                for (id, n) in &tips {
                    ui.selectable_value(&mut pick, Some(*id), n);
                }
            })
            .response
            .labelled_by(l.id);
        app.brush_mut(kind).grain_image = pick;
    }
    if ui.button(tl!("Grain from Image…")).clicked()
        && let Some(f) = rfd::FileDialog::new().add_filter(tl!("Images"), &["png", "jpg", "jpeg", "webp", "tif", "tiff", "bmp"]).pick_file()
    {
        let id = crate::panels::next_tip_id(app);
        if app.run(tooncraft_engine::Command::AddGrainFromImage { id, path: f.to_string_lossy().into_owned() }) {
            let b = app.brush_mut(kind);
            b.grain_kind = GrainKind::Image;
            b.grain_image = Some(id);
            if b.grain < 0.2 {
                b.grain = 0.6;
            }
        }
    }
}

fn wet(app: &mut ToonApp, ui: &mut Ui, kind: BrushKind) {
    let b = app.brush_mut(kind);
    let (label, hint) = if kind == BrushKind::Smudge {
        (tl!("Smear fade"), tl!("How quickly the smear lets go of the colour it carries: low values drag long smears, 1 only softens (a blur)"))
    } else {
        (tl!("Colour pickup"), tl!("How much the colour already on the layer mixes into the paint; 0 keeps the paint pure"))
    };
    let l = ui.label(label);
    ui.add(egui::Slider::new(&mut b.wet.pickup, 0.0..=1.0).max_decimals(2)).labelled_by(l.id).on_hover_text(hint);
    if kind == BrushKind::Smudge || kind == BrushKind::Eraser {
        return;
    }
    for (label, hint, v) in [
        (tl!("Water"), tl!("Thins the paint: watery paint goes on as a pale glaze"), &mut b.wet.dilution),
        (tl!("Drying"), tl!("How quickly the brush runs out of paint along the stroke"), &mut b.wet.dry),
        (tl!("Edge pooling"), tl!("Pigment gathers along the inside of the stroke's edge as it dries"), &mut b.wet.edge),
        (tl!("Bleeding"), tl!("Paint creeps a little way past the edge of the stroke into the paper"), &mut b.wet.bleed),
    ] {
        let l = ui.label(label);
        ui.add(egui::Slider::new(v, 0.0..=1.0).max_decimals(2)).labelled_by(l.id).on_hover_text(hint);
    }
}

// ----- the curve editor -----

fn to_screen(r: Rect, p: [f32; 2]) -> Pos2 {
    pos2(r.left() + p[0] * r.width(), r.bottom() - p[1] * r.height())
}

fn from_screen(r: Rect, p: Pos2) -> [f32; 2] {
    [((p.x - r.left()) / r.width().max(1.0)).clamp(0.0, 1.0), ((r.bottom() - p.y) / r.height().max(1.0)).clamp(0.0, 1.0)]
}

fn nearest(curve: &Curve, r: Rect, p: Pos2, within: f32) -> Option<usize> {
    curve
        .points()
        .iter()
        .enumerate()
        .map(|(i, q)| (i, to_screen(r, *q).distance(p)))
        .filter(|(_, d)| *d <= within)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// A response-curve editor: returns whether the curve changed. `point` is the selected control
/// point.
pub fn curve_editor(ui: &mut Ui, curve: &mut Curve, point: &mut usize, name: &str) -> bool {
    curve_editor_with_id(ui, curve_id(), curve, point, name)
}

/// [`curve_editor`] with its own widget id (another editor may be on screen at the same time).
pub fn curve_editor_with_id(ui: &mut Ui, id: Id, curve: &mut Curve, point: &mut usize, name: &str) -> bool {
    let before = *curve;
    *point = (*point).min(curve.len().saturating_sub(1));
    let side = ui.available_width().clamp(120.0, 220.0);
    let (_, rect) = ui.allocate_space(vec2(side, side));
    let resp = ui.interact(rect, id, Sense::click_and_drag());
    if resp.clicked() || resp.drag_started() || resp.double_clicked() {
        resp.request_focus();
    }
    // pointer
    if let Some(p) = resp.interact_pointer_pos() {
        if (resp.drag_started() || resp.clicked())
            && let Some(i) = nearest(curve, rect, p, 14.0)
        {
            *point = i;
        }
        if resp.dragged() {
            let q = from_screen(rect, p);
            curve.set_point(*point, q[0], q[1]);
        }
        if resp.double_clicked()
            && let Some(i) = curve.insert(from_screen(rect, p)[0])
        {
            *point = i;
        }
        if resp.secondary_clicked()
            && let Some(i) = nearest(curve, rect, p, 14.0)
            && curve.remove(i)
        {
            *point = i.saturating_sub(1);
        }
    }
    // keyboard
    if resp.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { tab: false, horizontal_arrows: true, vertical_arrows: true, escape: false }));
        let keys = ui.input_mut(|i| {
            use egui::Key::*;
            let mut step = |small: Modifiers, big: Modifiers, k| -> f32 {
                if i.consume_key(big, k) {
                    10.0
                } else if i.consume_key(small, k) {
                    1.0
                } else {
                    0.0
                }
            };
            let up = step(Modifiers::NONE, Modifiers::SHIFT, ArrowUp);
            let down = step(Modifiers::NONE, Modifiers::SHIFT, ArrowDown);
            let slide_l = i.consume_key(Modifiers::ALT, ArrowLeft);
            let slide_r = i.consume_key(Modifiers::ALT, ArrowRight);
            let prev = i.consume_key(Modifiers::NONE, ArrowLeft);
            let next = i.consume_key(Modifiers::NONE, ArrowRight);
            let add = i.consume_key(Modifiers::NONE, Insert);
            let del = i.consume_key(Modifiers::NONE, Delete) | i.consume_key(Modifiers::NONE, Backspace);
            (up - down, slide_r as i32 - slide_l as i32, next as i32 - prev as i32, add, del)
        });
        let n = curve.len();
        if keys.2 != 0 && n > 0 {
            *point = (*point as i32 + keys.2).clamp(0, n as i32 - 1) as usize;
        }
        if let Some(p) = curve.points().get(*point).copied() {
            if keys.0 != 0.0 {
                curve.set_point(*point, p[0], p[1] + keys.0 * 0.02);
            }
            if keys.1 != 0 {
                curve.set_point(*point, p[0] + keys.1 as f32 * 0.02, p[1]);
            }
        }
        if keys.3 {
            // a new point in the middle of the widest gap
            let pts = curve.points().to_vec();
            if let Some((i, w)) = pts.windows(2).enumerate().max_by(|a, b| (a.1[1][0] - a.1[0][0]).total_cmp(&(b.1[1][0] - b.1[0][0])))
                && let Some(at) = curve.insert((w[0][0] + w[1][0]) * 0.5)
            {
                *point = at;
                let _ = i;
            }
        }
        if keys.4 && curve.remove(*point) {
            *point = point.saturating_sub(1);
        }
    }
    *point = (*point).min(curve.len().saturating_sub(1));

    // paint
    let sel = curve.points().get(*point).copied().unwrap_or([0.0, 0.0]);
    let label = tlf!(
        "{name}, point {n} of {count}: input {x}, output {y}",
        name = name,
        n = *point + 1,
        count = curve.len(),
        x = format!("{:.2}", sel[0]),
        y = format!("{:.2}", sel[1])
    );
    resp.widget_info(|| WidgetInfo::slider(true, sel[1] as f64, label.clone()));
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals();
    painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
    let grid = Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color);
    for k in 1..4 {
        let t = k as f32 / 4.0;
        painter.line_segment([pos2(rect.left() + t * rect.width(), rect.top()), pos2(rect.left() + t * rect.width(), rect.bottom())], grid);
        painter.line_segment([pos2(rect.left(), rect.top() + t * rect.height()), pos2(rect.right(), rect.top() + t * rect.height())], grid);
    }
    let line = Stroke::new(2.0, visuals.selection.bg_fill.gamma_multiply(1.6));
    let pts: Vec<Pos2> = (0..=64).map(|i| to_screen(rect, [i as f32 / 64.0, curve.eval(i as f32 / 64.0)])).collect();
    painter.add(egui::Shape::line(pts, line));
    for (i, p) in curve.points().iter().enumerate() {
        let c = to_screen(rect, *p);
        let selected = i == *point;
        painter.circle(
            c,
            if selected { 6.0 } else { 4.5 },
            if selected { Color32::WHITE } else { visuals.widgets.inactive.fg_stroke.color },
            Stroke::new(1.5, visuals.selection.bg_fill),
        );
    }
    painter.rect_stroke(
        rect,
        3.0,
        if resp.has_focus() { visuals.selection.stroke } else { visuals.widgets.noninteractive.bg_stroke },
        egui::StrokeKind::Inside,
    );

    // typed fields and presets
    ui.horizontal_wrapped(|ui| {
        let mut p = curve.points().get(*point).copied().unwrap_or([0.0, 0.0]);
        let (n, last) = (*point, curve.len().saturating_sub(1));
        let lx = ui.label(tl!("Input"));
        let rx = ui.add_enabled(n != 0 && n != last, egui::DragValue::new(&mut p[0]).range(0.0..=1.0).speed(0.005).max_decimals(2));
        let rx = rx.labelled_by(lx.id);
        let ly = ui.label(tl!("Output"));
        let ry = ui.add(egui::DragValue::new(&mut p[1]).range(0.0..=1.0).speed(0.005).max_decimals(2));
        let ry = ry.labelled_by(ly.id);
        if rx.changed() || ry.changed() {
            curve.set_point(*point, p[0], p[1]);
        }
    });
    ui.horizontal_wrapped(|ui| {
        for (label, c) in [
            (tl!("Linear"), Curve::linear()),
            (tl!("Reverse"), Curve::falling()),
            (tl!("Ease in"), Curve::ease_in()),
            (tl!("Ease out"), Curve::ease_out()),
            (tl!("S-curve"), Curve::s_curve()),
        ] {
            if ui.button(label).clicked() {
                *curve = c;
                *point = 0;
            }
        }
        if ui.add_enabled(curve.len() < MAX_POINTS, egui::Button::new(tl!("Add point"))).clicked() {
            let pts = curve.points().to_vec();
            if let Some(w) = pts.windows(2).max_by(|a, b| (a[1][0] - a[0][0]).total_cmp(&(b[1][0] - b[0][0])))
                && let Some(at) = curve.insert((w[0][0] + w[1][0]) * 0.5)
            {
                *point = at;
            }
        }
        if ui.add_enabled(*point != 0 && *point + 1 < curve.len(), egui::Button::new(tl!("Remove point"))).clicked() && curve.remove(*point) {
            *point = point.saturating_sub(1);
        }
    });
    *curve != before
}

// ----- the live preview -----

fn preview(app: &mut ToonApp, ui: &mut Ui, kind: BrushKind) {
    let brush = Brush { color: app.color, ..*app.brush_mut(kind) };
    let tips = &app.engine.project.tips;
    let images = Images {
        tip: brush.tip.and_then(|i| tips.get(&i).cloned()),
        grain: brush.grain_image.and_then(|i| tips.get(&i).cloned()),
        dual: brush.dual.and_then(|d| d.tip).and_then(|i| tips.get(&i).cloned()),
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width().clamp(120.0, 300.0), 84.0), Sense::hover());
    resp.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, tl!("Brush preview: a stroke drawn with the current settings")));
    let id = Id::unique("brush-preview").with(kind.id());
    let cached: Option<(Brush, u64, egui::TextureHandle)> = ui.ctx().data(|d| d.get_temp(id));
    let revision = tips.len() as u64 ^ ((rect.width() as u64) << 32);
    let tex = match cached {
        Some((b, r, t)) if b == brush && r == revision => t,
        _ => {
            let (w, h) = (rect.width().max(8.0) as u32, rect.height().max(8.0) as u32);
            let Some(img) = tooncraft_engine::preview::render(brush, images, w, h) else { return };
            let t = ui.ctx().load_texture(
                format!("brush-preview-{}", kind.id()),
                egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], &img.data),
                egui::TextureOptions::LINEAR,
            );
            ui.ctx().data_mut(|d| d.insert_temp(id, (brush, revision, t.clone())));
            t
        }
    };
    ui.painter().rect_filled(rect, 3.0, Color32::from_rgb(246, 243, 236));
    ui.painter().image(tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use egui::{Key, Modifiers};
    use egui_kittest::Harness;
    use egui_kittest::kittest::{By, Queryable};
    use tooncraft_brush::{BrushKind, Source, Target};

    use super::*;
    use crate::app::Tool;
    use crate::args::Cli;
    use crate::dock::Pane;

    const INK: usize = 1;

    fn harness() -> Harness<'static, ToonApp> {
        let ctx = egui::Context::default();
        let app = ToonApp::with_context(&ctx, Cli::default()).without_autosave();
        let mut h = crate::framework::kittest().with_size(egui::vec2(1500.0, 2600.0)).with_accessibility_check(true).build_ui_state(
            |ui, app: &mut ToonApp| {
                let ctx = ui.ctx().clone();
                app.tick(&ctx);
                app.draw(ui);
            },
            app,
        );
        h.state_mut().tool = Tool::Ink;
        h.state_mut().workspace.raise(Pane::Brush);
        h.run();
        h.run();
        h
    }

    /// Click a control by its label, scrolling it into view of the panel first.
    fn click(h: &mut Harness<'static, ToonApp>, label: &str) {
        h.get_by_label(label).scroll_to_me();
        h.run();
        h.get_by_label(label).click();
        h.run();
    }

    fn focus_curve(h: &mut Harness<'static, ToonApp>) {
        h.ctx.memory_mut(|m| m.request_focus(curve_id()));
        h.run();
    }

    fn pressure_size(h: &Harness<'static, ToonApp>) -> Curve {
        h.state().brushes[INK].dynamics.response.get(Target::Size, Source::Pressure).curve
    }

    #[test]
    fn the_curve_editor_is_named_and_reachable() {
        let h = harness();
        h.get(By::new().role(egui::Role::Slider).label_contains("Curve: Pressure to Size, point 1 of 2"));
        h.get_by_label("Dynamics for Opacity");
        h.get_by_label("Edit the curve of Speed");
        h.get_by_label("Linear");
        h.get_by_label("Add point");
        h.get(By::new().role(egui::Role::Image).label_contains("Brush preview"));
    }

    #[test]
    fn edit_a_curve_with_the_keyboard_only() {
        let mut h = harness();
        assert_eq!(pressure_size(&h), Curve::linear());
        focus_curve(&mut h);
        // the first point (0, 0) goes up; the end points only move vertically
        h.key_press(Key::ArrowUp);
        h.run();
        h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowUp);
        h.run();
        assert!((pressure_size(&h).points()[0][1] - 0.22).abs() < 1e-4);
        assert_eq!(pressure_size(&h).points()[0][0], 0.0);
        h.key_press_modifiers(Modifiers::ALT, Key::ArrowRight);
        h.run();
        assert_eq!(pressure_size(&h).points()[0][0], 0.0);
        // next point, down a little
        h.key_press(Key::ArrowRight);
        h.run();
        h.key_press(Key::ArrowDown);
        h.run();
        assert!((pressure_size(&h).points()[1][1] - 0.98).abs() < 1e-4);
        // Insert adds a point in the widest gap and selects it; Alt+arrows slide it
        h.key_press(Key::Insert);
        h.run();
        assert_eq!(pressure_size(&h).len(), 3);
        let x = pressure_size(&h).points()[1][0];
        assert!((x - 0.5).abs() < 1e-4);
        h.key_press_modifiers(Modifiers::ALT, Key::ArrowRight);
        h.run();
        assert!((pressure_size(&h).points()[1][0] - 0.52).abs() < 1e-4);
        // Delete removes it again
        h.key_press(Key::Delete);
        h.run();
        assert_eq!(pressure_size(&h).len(), 2);
        assert!(h.ctx.memory(|m| m.has_focus(curve_id())), "focus stays on the curve");
        // the label follows the selected point
        h.get(By::new().role(egui::Role::Slider).label_contains("Curve: Pressure to Size, point 1 of 2"));
    }

    #[test]
    fn the_curve_shapes_a_real_stroke() {
        let mut h = harness();
        let width = |h: &mut Harness<'static, ToonApp>| {
            let brush = tooncraft_brush::Brush { size: 30.0, ..h.state().brushes[INK] };
            let mut s = tooncraft_raster::Surface::new(200, 60).unwrap();
            let pts: Vec<_> = (0..40).map(|i| tooncraft_brush::Sample::at(20.0 + i as f32 * 4.0, 30.0, 0.5, i as f64 * 0.01)).collect();
            tooncraft_brush::paint(&mut s, brush, &pts);
            (0..60).filter(|y| s.pixel(100, *y)[3] > 128).count()
        };
        let before = width(&mut h);
        click(&mut h, "Ease in");
        assert_eq!(pressure_size(&h), Curve::ease_in());
        assert!(width(&mut h) < before, "an ease-in curve gives a thinner line at half pressure");
        click(&mut h, "Reverse");
        assert_eq!(pressure_size(&h), Curve::falling());
        click(&mut h, "Linear");
        assert_eq!(pressure_size(&h), Curve::linear());
    }

    #[test]
    fn choose_which_dynamic_to_edit() {
        let mut h = harness();
        click(&mut h, "Dynamics for Opacity");
        click(&mut h, "Edit the curve of Speed");
        let st = state(&h.ctx);
        assert_eq!((st.target, st.source), (Target::Opacity, Source::Speed));
        h.get(By::new().role(egui::Role::Slider).label_contains("Curve: Speed to Opacity"));
        // the amount slider of that pairing, by keyboard
        let amount = h.get(By::new().role(egui::Role::Slider).label("Speed"));
        amount.focus();
        h.run();
        h.key_press(Key::ArrowRight);
        h.run();
        assert!(h.state().brushes[INK].dynamics.response.get(Target::Opacity, Source::Speed).amount > 0.0);
    }

    #[test]
    fn choose_the_dynamic_and_reach_the_curve_with_the_keyboard_only() {
        let mut h = harness();
        for (focus, press) in [("Dynamics for Opacity", Key::Space), ("Edit the curve of Speed", Key::Enter)] {
            h.get_by_label(focus).scroll_to_me();
            h.run();
            h.get_by_label(focus).focus();
            h.run();
            h.key_press(press);
            h.run();
        }
        let st = state(&h.ctx);
        assert_eq!((st.target, st.source), (Target::Opacity, Source::Speed));
        h.get(By::new().role(egui::Role::Slider).label_contains("Curve: Speed to Opacity, point 1 of 2"));
        // Tab from the last source button lands on the curve editor, and its keys then work
        h.get_by_label("Edit the curve of Pen rotation").focus();
        h.run();
        h.key_press(Key::Tab);
        h.run();
        assert!(h.ctx.memory(|m| m.has_focus(curve_id())), "the curve editor follows the source buttons in tab order");
        let before = h.state().brushes[INK].dynamics.response.get(Target::Opacity, Source::Speed).curve;
        h.key_press(Key::ArrowDown);
        h.run();
        assert_ne!(h.state().brushes[INK].dynamics.response.get(Target::Opacity, Source::Speed).curve, before);
    }

    #[test]
    fn jitter_and_wet_mixing_sections_open_and_edit() {
        let mut h = harness();
        click(&mut h, "Jitter");
        let slider = h.get(By::new().role(egui::Role::Slider).label("Position jitter"));
        slider.focus();
        h.run();
        h.key_press(Key::ArrowRight);
        h.run();
        assert!(h.state().brushes[INK].dynamics.response.get(Target::Scatter, Source::Random).amount > 0.0);
        click(&mut h, "Wet mixing");
        let slider = h.get(By::new().role(egui::Role::Slider).label("Colour pickup"));
        slider.focus();
        h.run();
        h.key_press(Key::ArrowRight);
        h.run();
        assert!(h.state().brushes[INK].wet.pickup > 0.0);
    }

    #[test]
    fn the_dual_tip_section_turns_a_second_tip_on_and_edits_it() {
        let mut h = harness();
        click(&mut h, "Dual tip");
        assert_eq!(h.state().brushes[INK].dual, None);
        click(&mut h, "Second tip");
        assert_eq!(h.state().brushes[INK].dual, Some(tooncraft_brush::Dual::default()));
        let slider = h.get(By::new().role(egui::Role::Slider).label("Second tip scatter"));
        slider.focus();
        h.run();
        h.key_press(Key::ArrowRight);
        h.run();
        let d = h.state().brushes[INK].dual.unwrap_or_default();
        assert!(d.scatter > tooncraft_brush::Dual::default().scatter, "{d:?}");
        click(&mut h, "Second tip");
        assert_eq!(h.state().brushes[INK].dual, None);
    }

    #[test]
    fn the_thick_paint_section_turns_it_on_and_edits_the_light() {
        let mut h = harness();
        click(&mut h, "Thick paint");
        assert_eq!(h.state().brushes[INK].impasto, None);
        click(&mut h, "Use thick paint");
        assert_eq!(h.state().brushes[INK].impasto, Some(tooncraft_brush::Impasto::default()));
        let slider = h.get(By::new().role(egui::Role::Slider).label("Light from"));
        slider.focus();
        h.run();
        h.key_press(Key::ArrowRight);
        h.run();
        let t = h.state().brushes[INK].impasto.unwrap_or_default();
        assert!(t.light > tooncraft_brush::Impasto::default().light, "{t:?}");
    }

    #[test]
    fn the_preview_follows_the_brush() {
        let mut h = harness();
        let cached = |h: &Harness<'static, ToonApp>| -> Option<Brush> {
            h.ctx.data(|d| d.get_temp::<(Brush, u64, egui::TextureHandle)>(Id::unique("brush-preview").with("ink"))).map(|c| c.0)
        };
        let first = cached(&h).expect("a preview was drawn");
        h.state_mut().brushes[INK].size = 33.0;
        h.run();
        let second = cached(&h).expect("redrawn");
        assert_ne!(first.size, second.size);
        assert_eq!(second.size, 33.0);
    }

    #[test]
    fn the_new_tools_have_shortcuts_and_open_their_settings() {
        let mut h = harness();
        h.key_press(Key::W);
        h.run();
        assert_eq!(h.state().tool, Tool::Watercolour);
        h.key_press(Key::K);
        h.run();
        assert_eq!(h.state().tool, Tool::Smudge);
        assert_eq!(h.state().brush().kind, BrushKind::Smudge);
        // the smudge brush calls its pickup slider "Smear fade"
        click(&mut h, "Wet mixing");
        h.get(By::new().role(egui::Role::Slider).label("Smear fade"));
    }

    #[test]
    fn a_wet_stroke_through_the_app_leaves_one_undo_step() {
        let mut h = harness();
        h.state_mut().tool = Tool::Watercolour;
        let kind = BrushKind::Watercolour;
        let brush = h.state().brush();
        assert_eq!(brush.kind, kind);
        assert!(brush.wet.pickup > 0.0);
        let samples: Vec<_> = (0..20).map(|i| tooncraft_brush::Sample::at(100.0 + i as f32 * 5.0, 100.0, 0.7, i as f64 * 0.01)).collect();
        assert!(h.state_mut().run(tooncraft_engine::Command::Stroke { layer: 0, frame: 0, brush, samples }));
        assert_eq!(h.state().engine.undo_len(), 1);
    }
}
