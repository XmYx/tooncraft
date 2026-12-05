//! What the canvas shows around and over the picture, kept per user: the backdrop behind the
//! paper, a transparency checker in place of the paper, and the overlays that follow the camera
//! frame (a dim outside it, thirds, a centre mark) or the zoom (the pixel grid). One switch hides
//! every overlay at once. Canvas Only and Full Screen last for the session.
//!
//! Every switch is a registry command (`view.*` in `commands.rs`), so it is in the View menu, in
//! Find Command and in the View Options popover of the canvas header.

use egui::{Color32, Pos2, Rect, Shape, Stroke, Ui, Vec2, vec2};
use serde::{Deserialize, Serialize};

use crate::app::ToonApp;

/// The backdrop behind the paper.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Backdrop {
    Dark,
    Grey,
    Light,
    /// The theme's workspace colour (also what a name this version does not know reads as, so
    /// it is the last variant).
    #[default]
    #[serde(other)]
    Theme,
}

impl Backdrop {
    pub const ALL: [Backdrop; 4] = [Backdrop::Theme, Backdrop::Dark, Backdrop::Grey, Backdrop::Light];

    pub fn label(self) -> String {
        match self {
            Backdrop::Theme => tl!("As the theme"),
            Backdrop::Dark => tl!("Dark"),
            Backdrop::Grey => tl!("Mid grey"),
            Backdrop::Light => tl!("Light"),
        }
        .to_string()
    }

    /// The colour behind the paper; `theme` is the theme's own.
    pub fn colour(self, theme: Color32) -> Color32 {
        match self {
            Backdrop::Theme => theme,
            Backdrop::Dark => Color32::from_gray(24),
            Backdrop::Grey => Color32::from_gray(118),
            Backdrop::Light => Color32::from_gray(214),
        }
    }
}

/// How strongly the outside of the camera frame is dimmed, at least and at most.
pub const MASK_RANGE: (f32, f32) = (0.1, 1.0);
/// The zoom from which the pixel grid shows (screen points per canvas pixel).
pub const PIXEL_GRID_ZOOM: f32 = 8.0;
/// The most lines the pixel grid draws in one direction; past it the grid is left out (it would
/// be a grey wash).
const MAX_GRID_LINES: usize = 400;
/// The checker's squares along the longer side of the paper.
const CHECKER_CELLS: u32 = 32;

/// The saved view options.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewOptions {
    /// Show the overlays (off: the picture alone, whatever the switches below say).
    pub overlays: bool,
    /// Dim what is outside the camera frame.
    pub camera_mask: bool,
    /// How dark the dim is, 0.1 … 1.
    pub mask_strength: f32,
    /// Lines at the thirds of the camera frame.
    pub thirds: bool,
    /// A cross at the centre of the camera frame.
    pub centre: bool,
    /// A transparency checker in place of the paper.
    pub checker: bool,
    /// Lines between pixels from 800 % zoom.
    pub pixel_grid: bool,
    pub backdrop: Backdrop,
}

impl Default for ViewOptions {
    fn default() -> Self {
        Self {
            overlays: true,
            camera_mask: false,
            mask_strength: 0.6,
            thirds: false,
            centre: false,
            checker: false,
            pixel_grid: true,
            backdrop: Backdrop::Theme,
        }
    }
}

impl ViewOptions {
    /// Every value inside its range (a hand-edited preferences file stays usable).
    pub fn sanitized(mut self) -> Self {
        self.mask_strength = if self.mask_strength.is_finite() { self.mask_strength.clamp(MASK_RANGE.0, MASK_RANGE.1) } else { Self::default().mask_strength };
        self
    }
}

/// The view options now.
pub fn options(app: &ToonApp) -> ViewOptions {
    app.preferences.prefs.view
}

/// Change the view options and keep them.
pub fn set(app: &mut ToonApp, change: impl FnOnce(&mut ViewOptions)) {
    let mut v = app.preferences.prefs.view;
    change(&mut v);
    let v = v.sanitized();
    if v != app.preferences.prefs.view {
        app.preferences.prefs.view = v;
        crate::preferences::save_now(app);
    }
}

/// The `view.*` commands of this module.
pub fn run(app: &mut ToonApp, ctx: &egui::Context, id: &'static str) {
    match id {
        "view.overlays" => set(app, |v| v.overlays = !v.overlays),
        "view.camera_frame" => app.show_camera = !app.show_camera,
        "view.camera_mask" => set(app, |v| v.camera_mask = !v.camera_mask),
        "view.thirds" => set(app, |v| v.thirds = !v.thirds),
        "view.centre_mark" => set(app, |v| v.centre = !v.centre),
        "view.checker" => set(app, |v| v.checker = !v.checker),
        "view.pixel_grid" => set(app, |v| v.pixel_grid = !v.pixel_grid),
        "view.canvas_only" => {
            app.canvas_ui.canvas_only = !app.canvas_ui.canvas_only;
            // the canvas keeps the keyboard, so the same key brings the panels back
            app.canvas_focus_request = true;
            if app.canvas_ui.canvas_only {
                let key = crate::commands::get(id).map(|c| c.key_text(app)).unwrap_or_default();
                app.set_status(tlf!("Canvas only: {key} brings the panels back", key = key));
            }
        }
        "view.full_screen" => {
            app.canvas_ui.full_screen = !app.canvas_ui.full_screen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(app.canvas_ui.full_screen));
        }
        _ => log::warn!("view options: unknown command {id}"),
    }
}

/// Set the canvas zoom to `zoom` (screen points per canvas pixel), keeping the middle of the
/// canvas view where it is.
pub fn set_zoom(app: &mut ToonApp, zoom: f32) {
    if !zoom.is_finite() || zoom <= 0.0 || app.view.zoom <= 0.0 {
        return;
    }
    let vp = app.workspace.canvas_rect;
    let canvas = vec2(app.engine.project.width() as f32, app.engine.project.height() as f32);
    let target = zoom.clamp(crate::view::MIN_ZOOM, crate::view::MAX_ZOOM);
    app.view.zoom_at(vp, canvas, vp.center(), target / app.view.zoom);
}

/// The frame the overlays follow, in canvas pixels (top left, top right, bottom right, bottom
/// left): the frame of the camera filming this frame when exports go through it, the whole
/// canvas otherwise (and for a camera turned away from the drawing plane).
pub fn frame_quad(app: &ToonApp) -> [(f32, f32); 4] {
    let p = &app.engine.project;
    let (w, h) = (p.width(), p.height());
    let whole = [(0.0, 0.0), (w as f32, 0.0), (w as f32, h as f32), (0.0, h as f32)];
    p.camera_by_index(p.camera_index_at(app.frame)).filter(|c| c.enabled).and_then(|c| c.frame_outline(app.frame, w, h)).unwrap_or(whole)
}

/// The point at (`u`, `v`) of `quad` (0 … 1 across and down).
pub fn quad_point(quad: &[(f32, f32); 4], u: f32, v: f32) -> (f32, f32) {
    let lerp = |a: (f32, f32), b: (f32, f32), t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
    lerp(lerp(quad[0], quad[1], u), lerp(quad[3], quad[2], u), v)
}

/// The centred part of `quad` covering `share` of it in each direction (a safe area).
pub fn quad_inset(quad: &[(f32, f32); 4], share: f32) -> [(f32, f32); 4] {
    let share = if share.is_finite() { share.clamp(0.0, 1.0) } else { 1.0 };
    let (a, b) = (0.5 - share * 0.5, 0.5 + share * 0.5);
    [quad_point(quad, a, a), quad_point(quad, b, a), quad_point(quad, b, b), quad_point(quad, a, b)]
}

/// The colour behind the paper.
pub fn backdrop(app: &ToonApp, theme: Color32) -> Color32 {
    options(app).backdrop.colour(theme)
}

/// The transparency checker over the paper's screen `corners` (top left, top right, bottom
/// right, bottom left), for a `size` canvas: light and dark squares that turn and scale with it.
pub fn checker(painter: &egui::Painter, corners: &[Pos2; 4], size: Vec2) {
    let (light, dark) = (Color32::from_gray(238), Color32::from_gray(204));
    painter.add(Shape::convex_polygon(corners.to_vec(), light, Stroke::NONE));
    let longer = size.x.max(size.y);
    if !(longer.is_finite() && longer >= 1.0) {
        return;
    }
    let cell = (longer / CHECKER_CELLS as f32).max(1.0);
    let (nx, ny) = ((size.x / cell).ceil() as u32, (size.y / cell).ceil() as u32);
    // canvas pixel → screen, along the paper's edges (the paper is a parallelogram on screen)
    let at = |x: f32, y: f32| {
        let (u, v) = (x / size.x.max(1.0), y / size.y.max(1.0));
        let top = corners[0] + (corners[1] - corners[0]) * u;
        let bottom = corners[3] + (corners[2] - corners[3]) * u;
        top + (bottom - top) * v
    };
    let mut mesh = egui::Mesh::default();
    for j in 0..ny.min(CHECKER_CELLS) {
        for i in 0..nx.min(CHECKER_CELLS) {
            if (i + j) % 2 == 0 {
                continue;
            }
            let (x0, y0) = (i as f32 * cell, j as f32 * cell);
            let (x1, y1) = ((x0 + cell).min(size.x), (y0 + cell).min(size.y));
            let base = mesh.vertices.len() as u32;
            for p in [at(x0, y0), at(x1, y0), at(x1, y1), at(x0, y1)] {
                mesh.colored_vertex(p, dark);
            }
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base, base + 2, base + 3);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// The dim outside `quad` (screen points, in order around it): a ring from the frame out past
/// the view, so the picture inside keeps its colours.
fn mask(painter: &egui::Painter, quad: &[Pos2; 4], strength: f32) {
    let centre = (quad[0].to_vec2() + quad[1].to_vec2() + quad[2].to_vec2() + quad[3].to_vec2()) * 0.25;
    let colour = Color32::from_black_alpha((strength.clamp(0.0, 1.0) * 255.0) as u8);
    let mut mesh = egui::Mesh::default();
    for p in quad {
        mesh.colored_vertex(*p, colour);
    }
    // the same frame, far outside the window
    for p in quad {
        let out = centre + (p.to_vec2() - centre) * 200.0;
        mesh.colored_vertex(out.to_pos2(), colour);
    }
    for i in 0..4u32 {
        let j = (i + 1) % 4;
        mesh.add_triangle(i, j, j + 4);
        mesh.add_triangle(i, j + 4, i + 4);
    }
    painter.add(Shape::mesh(mesh));
}

/// The overlays of the view options, over the picture in `rect`: the dim outside the camera
/// frame, the thirds, the centre mark and the pixel grid. `screen` maps canvas pixels to the
/// screen.
pub fn overlay(app: &ToonApp, painter: &egui::Painter, rect: Rect, screen: &dyn Fn(f32, f32) -> Pos2) {
    let o = options(app);
    if !o.overlays {
        return;
    }
    let quad = frame_quad(app);
    let pts = quad.map(|(x, y)| screen(x, y));
    if !pts.iter().all(|p| p.is_finite()) {
        return;
    }
    if o.camera_mask {
        mask(painter, &pts, o.mask_strength);
    }
    let line = Color32::from_rgba_unmultiplied(70, 150, 240, 190);
    let at = |u: f32, v: f32| {
        let (x, y) = quad_point(&quad, u, v);
        screen(x, y)
    };
    if o.thirds {
        for t in [1.0 / 3.0, 2.0 / 3.0] {
            painter.line_segment([at(t, 0.0), at(t, 1.0)], Stroke::new(1.0, line));
            painter.line_segment([at(0.0, t), at(1.0, t)], Stroke::new(1.0, line));
        }
    }
    if o.centre {
        let arm = 0.03;
        painter.line_segment([at(0.5 - arm, 0.5), at(0.5 + arm, 0.5)], Stroke::new(1.5, line));
        // the same length on screen as the arm across, whatever the frame's shape
        let across = (at(0.5 + arm, 0.5) - at(0.5 - arm, 0.5)).length() * 0.5;
        let down = at(0.5, 1.0) - at(0.5, 0.0);
        if down.length() > 0.0 {
            let d = down.normalized() * across;
            painter.line_segment([at(0.5, 0.5) - d, at(0.5, 0.5) + d], Stroke::new(1.5, line));
        }
    }
    if o.pixel_grid && app.view.zoom >= PIXEL_GRID_ZOOM {
        pixel_grid(app, painter, rect, screen);
    }
}

/// Lines between the canvas pixels the view shows.
fn pixel_grid(app: &ToonApp, painter: &egui::Painter, rect: Rect, screen: &dyn Fn(f32, f32) -> Pos2) {
    let (w, h) = (app.engine.project.width() as f32, app.engine.project.height() as f32);
    let size = vec2(w, h);
    // the canvas pixels under the view's corners
    let corners = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()].map(|p| app.view.to_canvas(rect, size, p));
    let (mut x0, mut y0, mut x1, mut y1) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
    for c in corners {
        if !c.is_finite() {
            return;
        }
        (x0, y0, x1, y1) = (x0.min(c.x), y0.min(c.y), x1.max(c.x), y1.max(c.y));
    }
    let (x0, y0, x1, y1) = (x0.floor().max(0.0), y0.floor().max(0.0), x1.ceil().min(w), y1.ceil().min(h));
    if x1 <= x0 || y1 <= y0 || (x1 - x0) as usize > MAX_GRID_LINES || (y1 - y0) as usize > MAX_GRID_LINES {
        return;
    }
    let stroke = Stroke::new(1.0, Color32::from_rgba_unmultiplied(128, 128, 128, 90));
    let mut x = x0;
    while x <= x1 {
        painter.line_segment([screen(x, y0), screen(x, y1)], stroke);
        x += 1.0;
    }
    let mut y = y0;
    while y <= y1 {
        painter.line_segment([screen(x0, y), screen(x1, y)], stroke);
        y += 1.0;
    }
}

/// A registry switch as a checkbox that runs its command (its key in the tooltip). Unlike a menu
/// item it leaves the popover open, so several can be set in one visit.
fn switch(app: &mut ToonApp, ui: &mut Ui, id: &str) {
    let Some(c) = crate::commands::get(id) else {
        log::warn!("view options: unknown command {id}");
        return;
    };
    let mut on = c.checked.is_some_and(|f| f(app));
    let key = c.key_text(app);
    let mut r = ui.checkbox(&mut on, c.label());
    if !key.is_empty() {
        r = r.on_hover_text(format!("{} ({key})", c.label()));
    }
    if r.changed() {
        let ctx = ui.ctx().clone();
        crate::commands::run(app, &ctx, c.id);
    }
}

/// The View Options popover of the canvas header: every overlay switch (each runs its command),
/// then the dim's strength and the backdrop.
pub fn popover(app: &mut ToonApp, ui: &mut Ui) {
    ui.set_min_width(230.0);
    switch(app, ui, "view.overlays");
    ui.separator();
    let all = options(app).overlays;
    ui.add_enabled_ui(all, |ui| {
        for id in ["view.camera_frame", "view.camera_mask", "view.thirds", "view.centre_mark", "view.safe_areas", "view.field_guide", "view.pixel_grid"] {
            switch(app, ui, id);
        }
    });
    ui.separator();
    switch(app, ui, "view.checker");
    ui.separator();
    let o = options(app);
    ui.add_enabled_ui(o.camera_mask, |ui| {
        ui.horizontal(|ui| {
            let l = ui.label(tl!("Dim outside the camera"));
            let mut percent = o.mask_strength * 100.0;
            let r = ui
                .add(egui::DragValue::new(&mut percent).range(MASK_RANGE.0 * 100.0..=MASK_RANGE.1 * 100.0).speed(1.0).max_decimals(0).suffix(" %"))
                .labelled_by(l.id);
            if r.changed() {
                set(app, |v| v.mask_strength = percent / 100.0);
            }
        });
    });
    ui.horizontal(|ui| {
        let l = ui.label(tl!("Backdrop"));
        let mut b = o.backdrop;
        egui::ComboBox::from_id_salt("view-backdrop")
            .selected_text(b.label())
            .show_ui(ui, |ui| {
                for choice in Backdrop::ALL {
                    ui.selectable_value(&mut b, choice, choice.label());
                }
            })
            .response
            .labelled_by(l.id);
        if b != o.backdrop {
            set(app, |v| v.backdrop = b);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hostile_view_options_are_clamped_and_old_files_get_the_defaults() {
        let bad = ViewOptions { mask_strength: f32::NAN, ..Default::default() }.sanitized();
        assert_eq!(bad.mask_strength, ViewOptions::default().mask_strength);
        assert_eq!(ViewOptions { mask_strength: 9.0, ..Default::default() }.sanitized().mask_strength, MASK_RANGE.1);
        assert_eq!(ViewOptions { mask_strength: -1.0, ..Default::default() }.sanitized().mask_strength, MASK_RANGE.0);
        // a preferences file from before the options existed, and one with only some of them
        let none: ViewOptions = serde_json::from_str("{}").unwrap();
        assert_eq!(none, ViewOptions::default());
        let some: ViewOptions = serde_json::from_str(r#"{"thirds": true, "backdrop": "Grey"}"#).unwrap();
        assert!(some.thirds && some.overlays && some.backdrop == Backdrop::Grey);
        let unknown: ViewOptions = serde_json::from_str(r#"{"backdrop": "Plaid", "centre": true}"#).unwrap();
        assert!(unknown.centre && unknown.backdrop == Backdrop::Theme, "a backdrop this version does not know is the theme's, and the rest is kept");
    }

    #[test]
    fn a_safe_area_is_centred_in_a_turned_frame() {
        // a frame turned a quarter: its corners in order
        let quad = [(100.0, 0.0), (100.0, 200.0), (0.0, 200.0), (0.0, 0.0)];
        let close = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3;
        assert!(close(quad_point(&quad, 0.5, 0.5), (50.0, 100.0)));
        let inner = quad_inset(&quad, 0.8);
        assert!(close(inner[0], (90.0, 20.0)), "{:?}", inner[0]);
        assert!(close(inner[2], (10.0, 180.0)), "{:?}", inner[2]);
        assert_eq!(quad_inset(&quad, f32::NAN), quad, "a bad share is the whole frame");
    }

    #[test]
    fn the_backdrop_follows_the_theme_until_one_is_chosen() {
        let theme = Color32::from_rgb(1, 2, 3);
        assert_eq!(Backdrop::Theme.colour(theme), theme);
        for b in [Backdrop::Dark, Backdrop::Grey, Backdrop::Light] {
            assert_ne!(b.colour(theme), theme);
            assert!(!b.label().is_empty());
        }
    }
}
