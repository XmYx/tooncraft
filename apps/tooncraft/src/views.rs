//! The second view and the navigator. The Second View panel shows the same shot a second time
//! with its own pan, zoom, rotation and mirror, in one of four looks:
//! - **Shot:** every layer, onion skin and light table, like the main canvas; draw in it too.
//! - **Drawing:** the current layer's drawing alone; draw in it too.
//! - **Camera:** the frame as the camera films it (multiplane depth, pegs, effects), read only.
//! - **Side:** the layers from the side, at their depth from the drawing plane, with the camera
//!   and what it sees; drag a layer (or use the arrow keys) to change its depth.
//! - **Space:** the layered scene in 3D from a free viewpoint: each layer a card at its depth and
//!   the camera with what it films; drag (or the arrow keys) to orbit, the wheel (or + and −) to
//!   come nearer, and Film from Here puts the camera where the view stands.
//!
//! The Navigator panel shows the whole picture with the main view's visible part outlined; click
//! or drag in it, or use the arrow keys, to move the main view there.

use std::sync::mpsc;

use egui::{Color32, Key, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use tooncraft_engine::Command;

use crate::app::ToonApp;
use crate::view::View;

/// What the second view shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    #[default]
    Shot,
    Drawing,
    Camera,
    Side,
    Space,
}

impl Look {
    pub const ALL: [Look; 5] = [Look::Shot, Look::Drawing, Look::Camera, Look::Side, Look::Space];

    pub fn label(self) -> &'static str {
        match self {
            Look::Shot => tl!("Shot"),
            Look::Drawing => tl!("Drawing"),
            Look::Camera => tl!("Camera"),
            Look::Side => tl!("Side"),
            Look::Space => tl!("Space"),
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Look::Shot => tl!("Every layer, as on the canvas; draw here too"),
            Look::Drawing => tl!("The current layer's drawing alone; draw here too"),
            Look::Camera => tl!("The frame as the camera films it"),
            Look::Side => tl!("The layers from the side, at their depth; drag one to move it nearer or farther"),
            Look::Space => tl!("The layers as cards in 3D with the camera; drag to look around"),
        }
    }

    /// The launch name (`--second-view side`).
    pub fn id(self) -> &'static str {
        match self {
            Look::Shot => "shot",
            Look::Drawing => "drawing",
            Look::Camera => "camera",
            Look::Side => "side",
            Look::Space => "space",
        }
    }

    pub fn from_id(s: &str) -> Option<Look> {
        Look::ALL.into_iter().find(|l| l.id() == s)
    }
}

/// The camera picture last rendered, and the one being rendered.
#[derive(Default)]
struct Filmed {
    /// (project changes, frame) of `texture`.
    key: Option<(u64, u32)>,
    texture: Option<egui::TextureHandle>,
    job: Option<((u64, u32), mpsc::Receiver<tooncraft_raster::RgbaImage>)>,
}

/// A depth drag in the side view: the layer, its depth when the drag began and now.
#[derive(Clone, Copy, Debug)]
struct DepthDrag {
    layer: usize,
    from: f32,
    to: f32,
}

/// Where the Space look stands: turned by `pan` and `tilt` (degrees), `distance` depth units
/// back from the middle of the drawing plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orbit {
    pub pan: f32,
    pub tilt: f32,
    pub distance: f32,
}

impl Default for Orbit {
    fn default() -> Self {
        Self { pan: 30.0, tilt: -18.0, distance: 3.2 }
    }
}

impl Orbit {
    fn clamped(self) -> Self {
        use tooncraft_doc::camera::{MAX_ORBIT_DISTANCE, MAX_TILT, MIN_ORBIT_DISTANCE};
        let pan = if self.pan.is_finite() { (self.pan + 180.0).rem_euclid(360.0) - 180.0 } else { 0.0 };
        let tilt = if self.tilt.is_finite() { self.tilt.clamp(-MAX_TILT, MAX_TILT) } else { 0.0 };
        let distance = if self.distance.is_finite() { self.distance.clamp(MIN_ORBIT_DISTANCE, MAX_ORBIT_DISTANCE) } else { 3.2 };
        Self { pan, tilt, distance }
    }

    /// The view for a `canvas` shot on an `out` picture, looking at the middle of the canvas at
    /// depth `look_depth`.
    pub fn view(&self, canvas: (u32, u32), out: (u32, u32), look_depth: f32) -> tooncraft_doc::View3d {
        let look_at = (canvas.0 as f32 / 2.0, canvas.1 as f32 / 2.0, look_depth);
        tooncraft_doc::View3d::orbit(canvas, out, look_at, self.pan, self.tilt, self.distance, tooncraft_doc::camera::DEFAULT_FOV)
    }
}

/// The Space look's picture last rendered, and the one being rendered.
#[derive(Default)]
struct SpacePicture {
    /// (project changes, frame, orbit bits, picture size) of `texture`.
    key: Option<SpaceKey>,
    texture: Option<egui::TextureHandle>,
    job: Option<(SpaceKey, mpsc::Receiver<tooncraft_raster::RgbaImage>)>,
}

type SpaceKey = (u64, u32, [u32; 3], (u32, u32));

pub struct SecondView {
    pub look: Look,
    pub orbit: Orbit,
    pub view: View,
    fitted: bool,
    /// The view's rect last frame.
    pub rect: Rect,
    /// The navigator's picture rect last frame.
    pub nav_rect: Rect,
    filmed: Filmed,
    space: SpacePicture,
    drag: Option<DepthDrag>,
}

impl Default for SecondView {
    fn default() -> Self {
        Self {
            look: Look::default(),
            orbit: Orbit::default(),
            space: SpacePicture::default(),
            view: View::default(),
            fitted: false,
            rect: Rect::NOTHING,
            nav_rect: Rect::NOTHING,
            filmed: Filmed::default(),
            drag: None,
        }
    }
}

impl SecondView {
    /// Has the camera look's picture been rendered for the shot as it is now?
    /// Is a side-look depth drag under way?
    #[cfg(test)]
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Has the Space look shown a picture yet?
    #[cfg(test)]
    pub fn space_shown(&self) -> bool {
        self.space.texture.is_some()
    }

    #[cfg(test)]
    pub fn filmed_now(&self, changes: u64, frame: u32) -> bool {
        self.filmed.key == Some((changes, frame)) && self.filmed.texture.is_some()
    }
}

pub fn view_id() -> egui::Id {
    egui::Id::unique("tooncraft-second-view")
}

pub fn camera_id() -> egui::Id {
    egui::Id::unique("tooncraft-camera-look")
}

pub fn side_id() -> egui::Id {
    egui::Id::unique("tooncraft-side-view")
}

pub fn space_id() -> egui::Id {
    egui::Id::unique("tooncraft-space-view")
}

pub fn navigator_id() -> egui::Id {
    egui::Id::unique("tooncraft-navigator")
}

/// Is `id` one of the views a pen draws in (the canvas or the second view)?
pub fn is_drawing_view(id: egui::Id) -> bool {
    id == crate::canvas::canvas_id() || id == view_id()
}

/// Is `id` a view that takes its own keys (+, −, arrows) while it has the focus: the camera
/// look, the side look and the navigator? Plain single-key shortcuts that share those keys
/// (frame steps and holds) stay away from it.
pub fn owns_keys(id: egui::Id) -> bool {
    id == camera_id() || id == side_id() || id == space_id() || id == navigator_id()
}

fn canvas_size(app: &ToonApp) -> egui::Vec2 {
    vec2(app.engine.project.width() as f32, app.engine.project.height() as f32)
}

/// The Second View panel.
pub fn panel(app: &mut ToonApp, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        for look in Look::ALL {
            let on = app.view2.look == look;
            let r = ui.selectable_label(on, look.label()).on_hover_text(look.hint());
            let name = tlf!("{look} look", look = look.label());
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name.clone()));
            if r.clicked() {
                app.view2.look = look;
            }
        }
        if matches!(app.view2.look, Look::Shot | Look::Drawing | Look::Camera) {
            ui.separator();
            if ui.button(tl!("Fit")).on_hover_text(tl!("The whole picture in the second view")).clicked() {
                app.view2.fitted = false;
            }
            ui.weak(format!("{:.0} %", app.view2.view.zoom * 100.0));
        }
        if app.view2.look == Look::Space {
            ui.separator();
            if ui.button(tl!("Reset View")).on_hover_text(tl!("Look at the shot from the front, a little from above")).clicked() {
                app.view2.orbit = Orbit::default();
            }
            if ui
                .button(tl!("Film from Here"))
                .on_hover_text(tl!("Put the camera where this view stands, looking the same way (a camera key and a turn key)"))
                .clicked()
            {
                film_from_here(app);
            }
        }
    });
    // a depth drag belongs to the side look: switching away drops it
    if app.view2.look != Look::Side {
        app.view2.drag = None;
    }
    let rect = ui.available_rect_before_wrap();
    if rect.width() < 8.0 || rect.height() < 8.0 {
        return;
    }
    app.view2.rect = rect;
    let size = canvas_size(app);
    if !app.view2.fitted {
        app.view2.view = View::fit(rect, size);
        app.view2.fitted = true;
    }
    match app.view2.look {
        Look::Shot | Look::Drawing => {
            // the canvas code, with this view's own pan and zoom in place of the main one's
            let only_current = app.view2.look == Look::Drawing;
            std::mem::swap(&mut app.view, &mut app.view2.view);
            crate::canvas::show_as(app, ui, view_id(), false, only_current);
            std::mem::swap(&mut app.view, &mut app.view2.view);
        }
        Look::Camera => camera(app, ui, rect),
        Look::Side => side(app, ui, rect),
        Look::Space => space(app, ui, rect),
    }
}

// ── the camera look ──

/// The camera's picture, rendered off the UI thread whenever the shot or the frame changes.
fn camera(app: &mut ToonApp, ui: &mut Ui, rect: Rect) {
    let resp = ui.interact(rect, camera_id(), Sense::click_and_drag());
    let size = canvas_size(app);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, tl!("Camera look")));
    if resp.clicked() {
        resp.request_focus();
    }
    pan_zoom(&mut app.view2.view, ui, rect, size, &resp);
    let key = (app.engine.changes(), app.frame);
    let f = &mut app.view2.filmed;
    // a finished render becomes the picture
    if let Some((k, rx)) = &f.job {
        match rx.try_recv() {
            Ok(img) => {
                let image = egui::ColorImage::from_rgba_premultiplied([img.width as usize, img.height as usize], &img.data);
                f.texture = Some(ui.ctx().load_texture("tooncraft-camera-look", image, egui::TextureOptions::LINEAR));
                f.key = Some(*k);
                f.job = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => f.job = None,
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
    // one render at a time; a stroke in progress waits until it is done
    if f.key != Some(key) && f.job.is_none() && !app.engine.is_stroking() {
        let project = app.engine.project.clone();
        let (tx, rx) = mpsc::channel();
        let frame = app.frame;
        let spawned = std::thread::Builder::new().name("tooncraft-camera-look".into()).spawn(move || {
            let img = tooncraft_doc::render::render_camera(&project, frame, tooncraft_doc::render::RenderOptions { guides: true, ..Default::default() });
            let _ = tx.send(img);
        });
        match spawned {
            Ok(_) => f.job = Some((key, rx)),
            Err(e) => log::warn!("camera look: {e}"),
        }
    }
    // look again shortly for the render; no busy repaint while it runs
    if app.view2.filmed.job.is_some() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(15));
    }
    let pal = crate::theme::palette(app.light_theme);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, pal.workspace);
    let v = app.view2.view;
    let corners = [pos2(0.0, 0.0), pos2(size.x, 0.0), pos2(size.x, size.y), pos2(0.0, size.y)].map(|p| v.to_screen(rect, size, p));
    match &app.view2.filmed.texture {
        Some(t) => {
            let mut mesh = egui::Mesh::with_texture(t.id());
            let uvs = [pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(1.0, 1.0), pos2(0.0, 1.0)];
            for (p, uv) in corners.iter().zip(uvs) {
                mesh.vertices.push(egui::epaint::Vertex { pos: *p, uv, color: Color32::WHITE });
            }
            mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
            painter.add(egui::Shape::mesh(mesh));
        }
        None => {
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, tl!("Filming…"), egui::FontId::proportional(13.0), pal.weak);
        }
    }
    painter.add(egui::Shape::closed_line(corners.to_vec(), Stroke::new(2.0, pal.accent)));
    if resp.has_focus() {
        painter.rect_stroke(rect.shrink(1.0), 0.0, Stroke::new(2.0, pal.playhead), egui::StrokeKind::Inside);
    }
}

/// Wheel zoom about the pointer, middle or Space drag to pan, and the keys +, − and arrows
/// while the view has the focus.
fn pan_zoom(v: &mut View, ui: &Ui, rect: Rect, size: egui::Vec2, resp: &egui::Response) {
    let (hover, scroll, space) = ui.input(|i| (i.pointer.hover_pos(), i.smooth_scroll_delta, i.key_down(Key::Space)));
    if let Some(h) = hover.filter(|h| rect.contains(*h))
        && scroll.y != 0.0
    {
        v.zoom_at(rect, size, h, (scroll.y * 0.0018).exp());
    }
    if resp.dragged_by(egui::PointerButton::Middle) || (space && resp.dragged_by(egui::PointerButton::Primary)) {
        v.pan += resp.drag_delta();
    }
    if resp.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { tab: false, horizontal_arrows: true, vertical_arrows: true, escape: false }));
        let (zin, zout, d) = ui.input(|i| {
            let mut d = egui::Vec2::ZERO;
            for (k, s) in
                [(Key::ArrowLeft, vec2(40.0, 0.0)), (Key::ArrowRight, vec2(-40.0, 0.0)), (Key::ArrowUp, vec2(0.0, 40.0)), (Key::ArrowDown, vec2(0.0, -40.0))]
            {
                if i.key_pressed(k) {
                    d += s;
                }
            }
            (i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals), i.key_pressed(Key::Minus), d)
        });
        v.pan += d;
        if zin {
            v.zoom_at(rect, size, rect.center(), 1.25);
        }
        if zout {
            v.zoom_at(rect, size, rect.center(), 0.8);
        }
    }
}

// ── the side look ──

/// Where the camera sits, in depth units (−1 at rest; it moves towards the plane as it zooms in).
fn camera_depth(app: &ToonApp) -> f32 {
    let p = &app.engine.project;
    let k = p.camera.shot(app.frame, p.width(), p.height());
    let t = 1.0 - 1.0 / k.zoom.max(1e-3);
    t - 1.0
}

/// The depth range the side view spans: the camera, every layer, and the drawing plane.
fn depth_range(app: &ToonApp) -> (f32, f32) {
    let mut lo = camera_depth(app).min(0.0);
    let mut hi = 1.0f32;
    for l in &app.engine.project.layers {
        lo = lo.min(l.depth);
        hi = hi.max(l.depth);
    }
    let pad = ((hi - lo) * 0.08).max(0.1);
    (lo - pad, hi + pad)
}

/// Side view geometry: plane x and depth to screen, and back.
struct Side {
    rect: Rect,
    lo: f32,
    hi: f32,
    w: f32,
}

impl Side {
    fn new(app: &ToonApp, rect: Rect) -> Self {
        let (lo, hi) = depth_range(app);
        Side { rect: rect.shrink2(vec2(24.0, 18.0)), lo, hi, w: app.engine.project.width() as f32 }
    }

    /// The widest a layer at the farthest depth reaches, in plane pixels (a far layer is drawn
    /// larger so it keeps its size on screen).
    fn span(&self) -> f32 {
        (self.w * (1.0 + self.hi.max(0.0))).max(1.0)
    }

    fn x(&self, plane_x: f32) -> f32 {
        self.rect.center().x + (plane_x - self.w / 2.0) / self.span() * self.rect.width()
    }

    /// Depth to screen y: the camera at the bottom, far away at the top.
    fn y(&self, depth: f32) -> f32 {
        let t = (depth - self.lo) / (self.hi - self.lo).max(1e-3);
        self.rect.bottom() - t * self.rect.height()
    }

    fn depth(&self, y: f32) -> f32 {
        self.lo + (self.rect.bottom() - y) / self.rect.height().max(1.0) * (self.hi - self.lo)
    }

    /// The screen line of a layer at `depth`.
    fn line(&self, depth: f32) -> (Pos2, Pos2) {
        let half = self.w * (1.0 + depth) / 2.0;
        let y = self.y(depth);
        (pos2(self.x(self.w / 2.0 - half), y), pos2(self.x(self.w / 2.0 + half), y))
    }
}

/// The layer under the pointer in the side view (the nearest line within a few points).
fn layer_at(app: &ToonApp, s: &Side, p: Pos2) -> Option<usize> {
    app.engine
        .project
        .layers
        .iter()
        .enumerate()
        .filter_map(|(li, l)| {
            let (a, b) = s.line(l.depth);
            (p.x >= a.x - 6.0 && p.x <= b.x + 6.0).then(|| (li, (p.y - a.y).abs()))
        })
        .filter(|(_, d)| *d <= 6.0)
        // layers at the same depth share a line: the current one wins the tie
        .min_by(|a, b| a.1.total_cmp(&b.1).then((a.0 != app.layer).cmp(&(b.0 != app.layer))))
        .map(|(li, _)| li)
}

fn side(app: &mut ToonApp, ui: &mut Ui, rect: Rect) {
    let resp = ui.interact(rect, side_id(), Sense::click_and_drag());
    let name = app.engine.project.layers.get(app.layer).map(|l| l.name.clone()).unwrap_or_default();
    let depth_now = app.engine.project.layers.get(app.layer).map(|l| l.depth).unwrap_or(0.0);
    let label = tlf!("Side look: {layer} at depth {depth}", layer = name, depth = format!("{depth_now:.2}"));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, label.clone()));
    let desc = tl!("Up and Down move the current layer farther or nearer; drag a layer to move it.");
    ui.ctx().accesskit_node_builder(resp.id, |n| n.set_description(desc.to_string()));
    if resp.clicked() || resp.drag_started() {
        resp.request_focus();
    }
    let s = Side::new(app, rect);
    // a drag moves a layer to another depth: one undo step when it ends; Escape cancels
    // the layer under the press, not under the pointer once it has moved far enough to drag
    if resp.drag_started_by(egui::PointerButton::Primary)
        && let Some(p) = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos())
        && let Some(li) = layer_at(app, &s, p)
    {
        let d = app.engine.project.layers[li].depth;
        app.view2.drag = Some(DepthDrag { layer: li, from: d, to: d });
        app.layer = li;
    }
    let escape = ui.input(|i| i.key_pressed(Key::Escape));
    if let Some(dr) = app.view2.drag.as_mut() {
        if escape {
            app.view2.drag = None;
        } else if resp.drag_stopped() {
            let DepthDrag { layer, from, to } = *dr;
            app.view2.drag = None;
            if (to - from).abs() > 1e-3 {
                app.run(Command::SetLayerDepth { layer, depth: to });
            }
        } else if resp.dragged()
            && let Some(p) = resp.interact_pointer_pos()
        {
            dr.to = s.depth(p.y).clamp(tooncraft_doc::camera::MIN_DEPTH, tooncraft_doc::camera::MAX_DEPTH);
        } else if !resp.dragged() && !ui.input(|i| i.pointer.any_down()) {
            // the release went unseen (the panel was hidden or covered): drop the preview
            app.view2.drag = None;
        }
    }
    // a layer deleted under the drag ends it
    if app.view2.drag.is_some_and(|d| d.layer >= app.engine.project.layers.len()) {
        app.view2.drag = None;
    }
    if resp.has_focus() && app.view2.drag.is_none() {
        ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { tab: false, horizontal_arrows: false, vertical_arrows: true, escape: false }));
        let (up, down, shift) = ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown), i.modifiers.shift));
        let step = if shift { 0.5 } else { 0.1 };
        let d = if up {
            step
        } else if down {
            -step
        } else {
            0.0
        };
        if d != 0.0 && app.layer < app.engine.project.layers.len() {
            let layer = app.layer;
            let depth = (depth_now + d).clamp(tooncraft_doc::camera::MIN_DEPTH, tooncraft_doc::camera::MAX_DEPTH);
            app.run(Command::SetLayerDepth { layer, depth });
        }
    }
    // ----- drawing -----
    let pal = crate::theme::palette(app.light_theme);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, pal.workspace);
    let s = Side::new(app, rect);
    // the drawing plane
    let y0 = s.y(0.0);
    painter.extend(egui::Shape::dashed_line(&[pos2(s.rect.left(), y0), pos2(s.rect.right(), y0)], Stroke::new(1.0, pal.weak), 6.0, 4.0));
    painter.text(pos2(s.rect.left(), y0 - 2.0), egui::Align2::LEFT_BOTTOM, tl!("Drawing plane"), egui::FontId::proportional(11.0), pal.weak);
    // the camera and what it sees: rays from it through the edges of its frame on the plane
    let p = &app.engine.project;
    let k = p.camera.shot(app.frame, p.width(), p.height());
    let cam = pos2(s.x(k.x), s.y(camera_depth(app)));
    let half = p.width() as f32 / 2.0 / k.zoom.max(1e-3);
    let far = s.y(s.hi);
    for edge in [k.x - half, k.x + half] {
        let dir = pos2(s.x(edge), y0) - cam;
        let t = if dir.y.abs() > 1e-3 { ((far - cam.y) / dir.y).max(1.0) } else { 1.0 };
        painter.line_segment([cam, cam + dir * t], Stroke::new(1.0, pal.accent.gamma_multiply(0.6)));
    }
    // the depth in focus, when the camera has depth of field
    if let Some(f) = p.camera_at(app.frame).focus_at(app.frame).filter(|f| f.blur > 0.0) {
        let y = s.y(f.depth);
        let line = [pos2(s.rect.left(), y), pos2(s.rect.right(), y)];
        painter.extend(egui::Shape::dashed_line(&line, Stroke::new(1.5, pal.playhead), 3.0, 3.0));
        painter.text(pos2(s.rect.left(), y + 2.0), egui::Align2::LEFT_TOP, tl!("In focus"), egui::FontId::proportional(11.0), pal.playhead);
    }
    painter.add(egui::Shape::convex_polygon(vec![cam + vec2(0.0, -7.0), cam + vec2(8.0, 7.0), cam + vec2(-8.0, 7.0)], pal.accent, Stroke::NONE));
    painter.text(cam + vec2(10.0, 0.0), egui::Align2::LEFT_CENTER, tl!("Camera"), egui::FontId::proportional(11.0), pal.accent);
    // the layers: the current one in the accent, a dragged one where it is going
    // labels of layers at the same height stack upwards instead of printing over each other
    let mut label_ys: Vec<f32> = Vec::new();
    for (li, l) in p.layers.iter().enumerate() {
        let depth = match app.view2.drag {
            Some(d) if d.layer == li => d.to,
            _ => l.depth,
        };
        let (a, b) = s.line(depth);
        let col = l.color.map(|c| Color32::from_rgb(c[0], c[1], c[2])).unwrap_or(pal.text);
        let col = if l.visible { col } else { col.gamma_multiply(0.4) };
        let (width, line) = if li == app.layer { (3.0, pal.accent) } else { (1.5, col) };
        painter.line_segment([a, b], Stroke::new(width, line));
        let shared = label_ys.iter().filter(|y| (**y - b.y).abs() < 12.0).count();
        label_ys.push(b.y);
        let at = b + vec2(-2.0, -3.0 - 13.0 * shared.min(32) as f32);
        painter.text(at, egui::Align2::RIGHT_BOTTOM, format!("{} · {depth:.2}", l.name), egui::FontId::proportional(11.0), col);
    }
    if resp.has_focus() {
        painter.rect_stroke(rect.shrink(1.0), 0.0, Stroke::new(2.0, pal.playhead), egui::StrokeKind::Inside);
    }
}

// ── the space look ──

/// The picture size for the Space look in `rect`: its pixels, at most 1280 on the long side.
fn space_size(ui: &Ui, rect: Rect) -> (u32, u32) {
    let ppp = ui.ctx().pixels_per_point();
    let (w, h) = (rect.width() * ppp, rect.height() * ppp);
    let k = (1280.0 / w.max(h).max(1.0)).min(1.0);
    (((w * k).round() as u32).max(1), ((h * k).round() as u32).max(1))
}

/// The depth the Space look looks at: halfway between the camera filming the frame and the
/// farthest layer, so both show.
fn space_look_depth(app: &ToonApp) -> f32 {
    let p = &app.engine.project;
    let v = p.camera_at(app.frame).view3d(app.frame, p.width(), p.height());
    let camera = (v.eye[2] / v.unit) as f32;
    let far = p.layers.iter().map(|l| l.depth).fold(0.0f32, f32::max);
    let mid = (camera + far) / 2.0;
    if mid.is_finite() { mid.clamp(tooncraft_doc::camera::MIN_DEPTH - 20.0, tooncraft_doc::camera::MAX_DEPTH) } else { 0.0 }
}

/// The Space look's view for an `out` picture.
pub fn space_view(app: &ToonApp, out: (u32, u32)) -> tooncraft_doc::View3d {
    let p = &app.engine.project;
    app.view2.orbit.view((p.width(), p.height()), out, space_look_depth(app))
}

/// Commands for the free 3D camera: key the edited camera's turn as it is at this frame
/// (`camera.set_turn_key`), reset the Space look's viewpoint (`view.space_reset`), and Film from
/// Here (`view.space_film`).
pub fn run_space(app: &mut ToonApp, _: &egui::Context, id: &'static str) {
    match id {
        "camera.set_turn_key" => {
            let (frame, camera) = (app.frame, crate::camera_path::edited_index(app));
            let k = crate::camera_path::edited(app).turn_at(frame);
            app.run(Command::SetCameraTurn { frame, pan: k.pan, tilt: k.tilt, fov: k.fov, camera });
        }
        "view.space_reset" => app.view2.orbit = Orbit::default(),
        _ => film_from_here(app),
    }
}

/// Put the edited camera where the Space look stands, as one undo step at the current frame.
pub fn film_from_here(app: &mut ToonApp) {
    let p = &app.engine.project;
    let (w, h) = (p.width(), p.height());
    let o = app.view2.orbit;
    let view = space_view(app, (w, h));
    let Some((x, y, zoom)) = view.camera_position() else {
        app.set_status(tl!("The camera cannot stand here: come round to the front of the drawing plane"));
        return;
    };
    let (frame, camera) = (app.frame, crate::camera_path::edited_index(app));
    let commands = vec![
        Command::SetCameraKey { frame, x, y, zoom, angle: 0.0, camera },
        Command::SetCameraTurn { frame, pan: o.pan, tilt: o.tilt, fov: tooncraft_doc::camera::DEFAULT_FOV, camera },
    ];
    if app.run(Command::Batch { label: tl!("Film from here").to_owned(), commands }) {
        app.set_status(tlf!("Camera keyed at frame {n} from the Space view", n = frame + 1));
    }
}

fn space(app: &mut ToonApp, ui: &mut Ui, rect: Rect) {
    let resp = ui.interact(rect, space_id(), Sense::click_and_drag());
    let o = app.view2.orbit;
    let label = tlf!("Space look: turned {pan}°, tilted {tilt}°", pan = format!("{:.0}", o.pan), tilt = format!("{:.0}", o.tilt));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, label.clone()));
    let desc = tl!("Arrow keys look around the scene, plus and minus come nearer or go back; Reset View in the panel goes back to the start.");
    ui.ctx().accesskit_node_builder(resp.id, |n| n.set_description(desc.to_string()));
    if resp.clicked() || resp.drag_started() {
        resp.request_focus();
    }
    // ----- input -----
    let mut o = app.view2.orbit;
    if resp.dragged_by(egui::PointerButton::Primary) || resp.dragged_by(egui::PointerButton::Middle) {
        let d = resp.drag_delta();
        o.pan -= d.x * 0.3;
        o.tilt += d.y * 0.3;
    }
    let (hover, scroll) = ui.input(|i| (i.pointer.hover_pos(), i.smooth_scroll_delta));
    if hover.is_some_and(|h| rect.contains(h)) && scroll.y != 0.0 {
        o.distance *= (-scroll.y * 0.0018).exp();
    }
    if resp.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { tab: false, horizontal_arrows: true, vertical_arrows: true, escape: false }));
        ui.input(|i| {
            let step = if i.modifiers.shift { 15.0 } else { 5.0 };
            if i.key_pressed(Key::ArrowLeft) {
                o.pan += step;
            }
            if i.key_pressed(Key::ArrowRight) {
                o.pan -= step;
            }
            if i.key_pressed(Key::ArrowUp) {
                o.tilt -= step;
            }
            if i.key_pressed(Key::ArrowDown) {
                o.tilt += step;
            }
            if i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals) {
                o.distance *= 0.8;
            }
            if i.key_pressed(Key::Minus) {
                o.distance *= 1.25;
            }
        });
    }
    app.view2.orbit = o.clamped();
    let o = app.view2.orbit;
    // ----- the picture, rendered off the UI thread -----
    let (cw, ch) = (app.engine.project.width(), app.engine.project.height());
    let out = space_size(ui, rect);
    let key: SpaceKey = (app.engine.changes(), app.frame, [o.pan.to_bits(), o.tilt.to_bits(), o.distance.to_bits()], out);
    let view = space_view(app, out);
    let sp = &mut app.view2.space;
    if let Some((k, rx)) = &sp.job {
        match rx.try_recv() {
            Ok(img) => {
                let image = egui::ColorImage::from_rgba_premultiplied([img.width as usize, img.height as usize], &img.data);
                sp.texture = Some(ui.ctx().load_texture("tooncraft-space-look", image, egui::TextureOptions::LINEAR));
                sp.key = Some(*k);
                sp.job = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => sp.job = None,
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
    if sp.key != Some(key) && sp.job.is_none() && !app.engine.is_stroking() {
        let project = app.engine.project.clone();
        let (tx, rx) = mpsc::channel();
        let frame = app.frame;
        let spawned = std::thread::Builder::new().name("tooncraft-space-look".into()).spawn(move || {
            let _ = tx.send(tooncraft_doc::render_space(&project, frame, &view, out));
        });
        match spawned {
            Ok(_) => sp.job = Some((key, rx)),
            Err(e) => log::warn!("space look: {e}"),
        }
    }
    if app.view2.space.job.is_some() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(15));
    }
    // ----- drawing -----
    let pal = crate::theme::palette(app.light_theme);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, pal.workspace);
    if let Some(t) = &app.view2.space.texture {
        painter.image(t.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    // overlays use the view of the picture being shown now, scaled to the rect
    let sx = rect.width() / out.0.max(1) as f32;
    let sy = rect.height() / out.1.max(1) as f32;
    let to_screen = |p: [f64; 3]| view.project(p).map(|(x, y, _)| pos2(rect.left() + x * sx, rect.top() + y * sy));
    let (fw, fh) = (cw as f32, ch as f32);
    let corners = [(0.0, 0.0), (fw, 0.0), (fw, fh), (0.0, fh)];
    // the drawing plane and every layer card
    let card = |depth: f32| -> Option<Vec<Pos2>> { corners.iter().map(|(x, y)| to_screen(view.card_point(*x, *y, depth))).collect() };
    if let Some(pts) = card(0.0) {
        painter.extend(egui::Shape::dashed_line(&[pts.clone(), vec![pts[0]]].concat(), Stroke::new(1.0, pal.weak), 6.0, 4.0));
    }
    for (li, l) in app.engine.project.layers.iter().enumerate() {
        if l.matte.is_some() || !l.visible {
            continue;
        }
        let Some(pts) = card(l.depth) else { continue };
        let col = l.color.map(|c| Color32::from_rgb(c[0], c[1], c[2])).unwrap_or(pal.weak);
        let (width, col) = if li == app.layer { (2.0, pal.accent) } else { (1.0, col.gamma_multiply(0.7)) };
        painter.add(egui::Shape::closed_line(pts.clone(), Stroke::new(width, col)));
        painter.text(pts[0] + vec2(3.0, 2.0), egui::Align2::LEFT_TOP, &l.name, egui::FontId::proportional(11.0), col);
    }
    // the camera that films this frame: its eye, and rays to where its frame meets the plane
    let p = &app.engine.project;
    let cam = p.camera_at(app.frame);
    // the depth in focus, as a dotted card
    if let Some(f) = cam.focus_at(app.frame).filter(|f| f.blur > 0.0)
        && let Some(pts) = card(f.depth)
    {
        painter.extend(egui::Shape::dashed_line(&[pts.clone(), vec![pts[0]]].concat(), Stroke::new(1.5, pal.playhead), 3.0, 3.0));
    }
    let cv = cam.view3d(app.frame, cw, ch);
    if let Some(eye) = to_screen(cv.eye) {
        let ends: Vec<[f64; 3]> = match cam.frame_outline(app.frame, cw, ch) {
            Some(q) => q.iter().map(|(x, y)| [*x as f64, *y as f64, 0.0]).collect(),
            None => corners.iter().map(|(x, y)| cv.ray_point(*x, *y, 1.0)).collect(),
        };
        let ends: Vec<Pos2> = ends.into_iter().filter_map(to_screen).collect();
        let ray = Stroke::new(1.0, pal.accent.gamma_multiply(0.7));
        for e in &ends {
            painter.line_segment([eye, *e], ray);
        }
        if ends.len() == 4 {
            painter.add(egui::Shape::closed_line(ends, Stroke::new(1.5, pal.accent)));
        }
        painter.circle_filled(eye, 5.0, pal.accent);
        painter.text(eye + vec2(8.0, 0.0), egui::Align2::LEFT_CENTER, tl!("Camera"), egui::FontId::proportional(11.0), pal.accent);
    }
    if app.view2.space.texture.is_none() {
        painter.text(rect.center(), egui::Align2::CENTER_CENTER, tl!("Building the scene…"), egui::FontId::proportional(13.0), pal.weak);
    }
    if resp.has_focus() {
        painter.rect_stroke(rect.shrink(1.0), 0.0, Stroke::new(2.0, pal.playhead), egui::StrokeKind::Inside);
    }
}

// ── the navigator ──

/// Move the main view so canvas point `c` is in the middle of the canvas viewport.
pub fn centre_main_view_on(app: &mut ToonApp, c: Pos2) {
    let size = canvas_size(app);
    let vp = app.workspace.canvas_rect;
    let at = app.view.to_screen(vp, size, c);
    app.view.pan += vp.center() - at;
}

/// The canvas point in the middle of the main view.
pub fn main_view_centre(app: &ToonApp) -> Pos2 {
    let vp = app.workspace.canvas_rect;
    app.view.to_canvas(vp, canvas_size(app), vp.center())
}

/// The Navigator panel.
pub fn navigator(app: &mut ToonApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        crate::menus::context(ui, app, &["view.fit", "view.actual_size"]);
    });
    let rect = ui.available_rect_before_wrap();
    if rect.width() < 8.0 || rect.height() < 8.0 {
        return;
    }
    app.view2.nav_rect = rect;
    let size = canvas_size(app);
    let nv = View::fit(rect, size);
    let resp = ui.interact(rect, navigator_id(), Sense::click_and_drag());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, tl!("Navigator")));
    let desc = tl!("Click or drag to move the view there; the arrow keys move it too.");
    ui.ctx().accesskit_node_builder(resp.id, |n| n.set_description(desc.to_string()));
    if resp.clicked() || resp.drag_started() {
        resp.request_focus();
    }
    if (resp.clicked() || resp.dragged())
        && let Some(p) = resp.interact_pointer_pos()
    {
        let c = nv.to_canvas(rect, size, p);
        centre_main_view_on(app, c);
    }
    if resp.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { tab: false, horizontal_arrows: true, vertical_arrows: true, escape: false }));
        let d = ui.input(|i| {
            let mut d = egui::Vec2::ZERO;
            for (k, s) in
                [(Key::ArrowLeft, vec2(-1.0, 0.0)), (Key::ArrowRight, vec2(1.0, 0.0)), (Key::ArrowUp, vec2(0.0, -1.0)), (Key::ArrowDown, vec2(0.0, 1.0))]
            {
                if i.key_pressed(k) {
                    d += s;
                }
            }
            d
        });
        if d != egui::Vec2::ZERO {
            // a tenth of the picture per press
            let mid = main_view_centre(app);
            centre_main_view_on(app, mid + d * size * 0.1);
        }
    }
    let pal = crate::theme::palette(app.light_theme);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, pal.workspace);
    crate::canvas::paint_picture(app, ui.ctx(), &painter, nv, rect);
    // what the main view shows
    let vp = app.workspace.canvas_rect;
    let shown: Vec<Pos2> = [vp.left_top(), vp.right_top(), vp.right_bottom(), vp.left_bottom()]
        .iter()
        .map(|p| nv.to_screen(rect, size, app.view.to_canvas(vp, size, *p)))
        .collect();
    painter.add(egui::Shape::closed_line(shown, Stroke::new(1.5, pal.accent)));
    if resp.has_focus() {
        painter.rect_stroke(rect.shrink(1.0), 0.0, Stroke::new(2.0, pal.playhead), egui::StrokeKind::Inside);
    }
}

/// Where the navigator in `rect` draws canvas point `c` (for tests).
#[cfg(test)]
pub fn navigator_point(rect: Rect, size: egui::Vec2, c: Pos2) -> Pos2 {
    View::fit(rect, size).to_screen(rect, size, c)
}

/// The side look's screen point for `depth` at the middle of the picture, in `rect` (for tests).
#[cfg(test)]
pub fn side_point(app: &ToonApp, rect: Rect, depth: f32) -> Pos2 {
    let s = Side::new(app, rect);
    pos2(s.x(s.w / 2.0), s.y(depth))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_side_look_maps_depth_both_ways_and_keeps_every_layer_inside() {
        let ctx = egui::Context::default();
        let mut app = ToonApp::with_context(&ctx, crate::args::Cli::default()).without_autosave();
        app.engine.project.layers[0].depth = 3.0;
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(400.0, 300.0));
        let s = Side::new(&app, rect);
        for d in [-0.9, 0.0, 0.5, 3.0] {
            let y = s.y(d);
            assert!(rect.contains(pos2(rect.center().x, y)), "{d} at {y}");
            assert!((s.depth(y) - d).abs() < 1e-3);
        }
        assert!(s.y(3.0) < s.y(0.0), "far is up");
        let (a, b) = s.line(3.0);
        assert!(a.x >= rect.left() && b.x <= rect.right(), "{a:?} {b:?}");
        assert!(camera_depth(&app) < 0.0, "the camera is in front of the plane");
        // a zero-width shot and an empty range give finite points, not NaN
        let s = Side { rect, lo: 0.0, hi: 0.0, w: 0.0 };
        assert!(s.y(0.5).is_finite() && s.x(0.0).is_finite() && s.depth(100.0).is_finite());
    }

    #[test]
    fn looks_have_their_own_launch_names() {
        for l in Look::ALL {
            assert_eq!(Look::from_id(l.id()), Some(l));
            assert!(!l.label().is_empty() && !l.hint().is_empty());
        }
        assert_eq!(Look::from_id("nope"), None);
    }
}
