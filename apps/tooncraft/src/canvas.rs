//! The canvas: GPU-composited tiles under a pan / zoom / rotate / mirror view, pen input, onion
//! skin and light table.
//!
//! Every tile is drawn as a textured quad (see `textures.rs`), so rotation and zoom cost the GPU,
//! not the CPU. Pen samples are read from the frame's raw events, not from the pointer position,
//! so a fast stroke keeps every sample the window system delivered. Pressure comes from touch
//! force where the platform reports it (pens on Windows Ink, iPadOS, Android); a mouse uses the
//! "mouse pressure" setting.

use std::time::Instant;

use egui::{Color32, Event, Key, Mesh, PointerButton, Pos2, Rect, Sense, Shape, Stroke, TouchPhase, epaint::Vertex, pos2, vec2};
use tooncraft_brush::Sample;
use tooncraft_doc::DrawingId;
use tooncraft_engine::Command;
use tooncraft_raster::{Surface, TILE};

use crate::app::{KeyboardPen, Tool, ToonApp};
use crate::view::View;

pub fn canvas_id() -> egui::Id {
    egui::Id::unique("tooncraft-canvas")
}

struct Ctx<'a> {
    painter: &'a egui::Painter,
    view: View,
    rect: Rect,
    size: egui::Vec2,
}

impl Ctx<'_> {
    fn screen(&self, x: f32, y: f32) -> Pos2 {
        self.view.to_screen(self.rect, self.size, pos2(x, y))
    }
}

/// Draw a drawing's tiles; `t` maps its pixels to canvas pixels (its peg chain). An affine map
/// keeps every tile a parallelogram, so the textured quads stay exact.
fn draw_surface(
    app_tex: &mut crate::textures::TileTextures,
    ctx: &egui::Context,
    c: &Ctx,
    id: DrawingId,
    s: &Surface,
    opacity: f32,
    tint: Option<[u8; 3]>,
    t: &tooncraft_doc::Affine,
    outline: bool,
) {
    let o = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
    if o == 0 {
        return;
    }
    let color = Color32::from_rgba_premultiplied(o, o, o, o);
    let (w, h) = (s.width(), s.height());
    for (index, tile) in s.tiles() {
        let (tx, ty) = s.tile_coords(index);
        let (x0, y0) = (tx * TILE, ty * TILE);
        let (x1, y1) = ((x0 + TILE).min(w), (y0 + TILE).min(h));
        let at = |x: u32, y: u32| {
            let (x, y) = t.apply(x as f32, y as f32);
            c.screen(x, y)
        };
        let corners = [at(x0, y0), at(x1, y0), at(x1, y1), at(x0, y1)];
        let bb = Rect::from_points(&corners);
        if !bb.intersects(c.rect) {
            continue;
        }
        let tex = app_tex.get(ctx, id, index, tile, tint, outline);
        let (u, v) = ((x1 - x0) as f32 / TILE as f32, (y1 - y0) as f32 / TILE as f32);
        let uvs = [pos2(0.0, 0.0), pos2(u, 0.0), pos2(u, v), pos2(0.0, v)];
        let mut mesh = Mesh::with_texture(tex);
        for (p, uv) in corners.iter().zip(uvs) {
            mesh.vertices.push(Vertex { pos: *p, uv, color });
        }
        mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
        c.painter.add(Shape::mesh(mesh));
    }
}

/// Pixel of the current layer's drawing under a screen point (through the inverse of its peg
/// chain, so drawing on a pegged layer lands where the pen is).
fn to_canvas(app: &ToonApp, rect: Rect, p: Pos2) -> Pos2 {
    let c = to_picture(app, rect, p);
    match app.engine.project.layer_transform(app.layer, app.frame).inverse() {
        Some(inv) => {
            let (x, y) = inv.apply(c.x, c.y);
            pos2(x, y)
        }
        None => c,
    }
}

/// Canvas pixel (of the composited picture) under a screen point.
fn to_picture(app: &ToonApp, rect: Rect, p: Pos2) -> Pos2 {
    let size = vec2(app.engine.project.width() as f32, app.engine.project.height() as f32);
    app.view.to_canvas(rect, size, p)
}

/// `force` is the touch force the window system reported with the event, if any.
fn sample(app: &ToonApp, rect: Rect, p: Pos2, force: Option<f32>) -> Sample {
    let c = to_canvas(app, rect, p);
    let t = app.stroke_start.map(|s| s.elapsed().as_secs_f64()).unwrap_or(0.0);
    // A tablet reading (X11 / macOS) beats touch force, which beats the mouse setting. Real pen
    // and touch pressure goes through the global pressure curve; the mouse setting is used as is.
    let curve = &app.preferences.prefs.pressure_curve;
    let (pressure, tilt_x, tilt_y, barrel) = match (app.tablet.pen(), force) {
        (Some(pen), _) => (crate::preferences::pen_pressure(curve, pen.pressure), pen.tilt_x, pen.tilt_y, pen.rotation),
        (None, Some(f)) => (crate::preferences::pen_pressure(curve, f), 0.0, 0.0, 0.0),
        (None, None) => (app.mouse_pressure, 0.0, 0.0, 0.0),
    };
    let (tilt_x, tilt_y, rotation) = to_canvas_pen(app.view.rotation, app.view.flip, tilt_x, tilt_y, barrel);
    Sample { x: c.x, y: c.y, pressure, tilt_x, tilt_y, time: t, rotation }
}

/// Pen tilt and barrel rotation are in screen space; the brush works in canvas space, and the
/// view may be rotated (`view_rotation`, radians) or mirrored.
pub(crate) fn to_canvas_pen(view_rotation: f32, flip: bool, tilt_x: f32, tilt_y: f32, barrel: f32) -> (f32, f32, f32) {
    let (s, co) = (-view_rotation).sin_cos();
    let (mut tx, ty) = (tilt_x * co - tilt_y * s, tilt_x * s + tilt_y * co);
    let mut turns = barrel - view_rotation / std::f32::consts::TAU;
    if flip {
        tx = -tx;
        turns = -turns;
    }
    (tx, ty, turns.rem_euclid(1.0))
}

fn begin(app: &mut ToonApp, s: Sample) {
    // the Pegs panel is waiting for the point to track: the press picks it, it paints nothing
    if app.peg_ui.track_pick {
        return;
    }
    let mut brush = app.brush();
    // Flipping the pen to its eraser end erases with the eraser's settings.
    if app.tablet.eraser_end() {
        brush = tooncraft_brush::Brush { color: brush.color, ..app.brushes[4] };
    }
    match app.engine.begin_stroke(app.layer, app.frame, brush) {
        Ok(()) => {
            crate::history_panel::note_colour(&mut app.recent, brush.color);
            app.stroke_start = Some(Instant::now());
            let _ = app.engine.stroke_to(Sample { time: 0.0, ..s });
        }
        Err(e) => app.set_status(e.to_string()),
    }
}

fn end(app: &mut ToonApp) {
    if let Some(s) = app.engine.live_last_sample() {
        app.last_stroke_end = Some((s.x, s.y));
    }
    if let Err(e) = app.engine.end_stroke() {
        app.set_status(e.to_string());
    }
    app.note_lines_to_pixels();
    app.stroke_start = None;
    app.ink_touch = None;
}

/// Feed the frame's touch events to the gesture recogniser: a quick two-finger tap undoes, a
/// three-finger tap redoes, a second finger turns a one-finger stroke into a gesture (the stroke
/// is dropped), and touches while the pen is near are palms. Returns the indices of the events
/// to ignore.
fn touch_gestures(app: &mut ToonApp, ui: &egui::Ui, events: &[Event], rect: Rect) -> Vec<usize> {
    use tooncraft_engine::touch::{Gesture, Phase};
    let now = ui.input(|i| i.time);
    // the pen is near: from a tablet reading, or on Windows from the pointer hooks
    if app.tablet.pen_near() {
        app.touch.pen_seen(now);
    }
    // with Windows Ink (no tablet reading) the pen itself arrives as touches: the one with pen
    // pressure is the pen, every other touch a palm
    let ink = app.tablet.pen().is_none();
    let mut rejected = Vec::new();
    let mut began = false;
    for (i, ev) in events.iter().enumerate() {
        let Event::Touch { id, phase, pos, force, .. } = ev else { continue };
        let phase = match phase {
            TouchPhase::Start => Phase::Start,
            TouchPhase::Move => Phase::Move,
            TouchPhase::End => Phase::End,
            TouchPhase::Cancel => Phase::Cancel,
        };
        // a finger that began outside the canvas is none of its business (unknown fingers are ignored)
        if phase == Phase::Start && !rect.contains(*pos) {
            continue;
        }
        let v = app.touch.event_from(now, id.0, phase, (pos.x, pos.y), ink && force.is_some_and(|f| f > 0.0));
        if v.rejected {
            rejected.push(i);
        }
        if v.gesture_begun {
            began = true;
            if app.engine.is_stroking() {
                app.engine.cancel_stroke();
                app.stroke_start = None;
                app.ink_touch = None;
            }
        }
        match v.gesture {
            Some(Gesture::Undo) => app.undo(),
            Some(Gesture::Redo) => app.redo(),
            None => {}
        }
    }
    if began {
        // fingers that arrived together are a gesture, not a stroke: nothing else this frame
        // (including the pointer events made from the first finger) may start drawing
        rejected =
            (0..events.len()).filter(|&i| matches!(events.get(i), Some(Event::Touch { .. } | Event::PointerButton { .. } | Event::PointerMoved(_)))).collect();
    }
    rejected
}

/// Pen side buttons (Preferences ▸ Pen): while the pen is near, a press of a mapped button over
/// the canvas runs its command. Returns, per button, whether it is mapped right now (so the
/// middle button does not also pan and the right one does not open the menu).
fn side_buttons(app: &mut ToonApp, ui: &egui::Ui, events: &[Event], hovered: bool) -> [bool; 2] {
    use crate::tablet::{SideButton, side_button_command};
    let near = app.tablet.pen_near();
    let buttons = app.preferences.prefs.pen_buttons.clone();
    let mapped = SideButton::ALL.map(|b| near && side_button_command(&buttons, b).is_some());
    let mut pressed: Vec<SideButton> = app.tablet.take_press().into_iter().collect();
    for e in events {
        if let Event::PointerButton { button, pressed: true, .. } = e {
            match button {
                PointerButton::Middle => pressed.push(SideButton::Lower),
                PointerButton::Secondary => pressed.push(SideButton::Upper),
                _ => {}
            }
        }
    }
    if !hovered || !near || app.engine.is_stroking() {
        return mapped;
    }
    for b in pressed {
        if let Some(id) = side_button_command(&buttons, b) {
            crate::commands::run(app, ui.ctx(), id);
        }
    }
    mapped
}

fn handle_input(app: &mut ToonApp, ui: &egui::Ui, rect: Rect, resp: &egui::Response) {
    let size = vec2(app.engine.project.width() as f32, app.engine.project.height() as f32);
    let (events, mods, hover, space, scroll, zoom, multi) =
        ui.input(|i| (i.events.clone(), i.modifiers, i.pointer.hover_pos(), i.key_down(Key::Space), i.smooth_scroll_delta, i.zoom_delta(), i.multi_touch()));
    let hovered = hover.is_some_and(|h| rect.contains(h));
    let rejected = touch_gestures(app, ui, &events, rect);
    // view: wheel zooms about the pointer, Alt+wheel rotates, pinch zooms and twists
    if hovered && !app.engine.is_stroking() {
        if let Some(h) = hover {
            if mods.alt && scroll.y != 0.0 {
                app.view.rotate((scroll.y.signum() * 5.0).to_radians());
            } else if scroll.y != 0.0 && zoom == 1.0 {
                app.view.zoom_at(rect, size, h, (scroll.y * 0.0018).exp());
            }
            if zoom != 1.0 {
                app.view.zoom_at(rect, size, h, zoom);
            }
        }
        if let Some(m) = multi
            && m.rotation_delta != 0.0
        {
            app.view.rotate(m.rotation_delta);
        }
    }
    // a pen side button mapped to a command runs it instead of panning or opening the menu
    let mapped = side_buttons(app, ui, &events, hovered);
    let panning = space || app.tool == Tool::Hand;
    if (resp.dragged_by(PointerButton::Middle) && !mapped[0]) || (panning && resp.dragged_by(PointerButton::Primary)) {
        app.view.pan += resp.drag_delta();
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        return;
    }
    if panning && hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }
    if app.engine.is_stroking() && ui.input(|i| i.key_pressed(Key::Escape)) {
        app.engine.cancel_stroke();
        app.stroke_start = None;
        app.ink_touch = None;
        app.set_status(tl!("Stroke cancelled"));
        return;
    }
    // a press on a ruler handle moves it, with any tool
    if crate::rulers_ui::drag(app, ui, rect) {
        return;
    }
    // the Pegs panel asked for the point to track: this click sets it, whatever the tool;
    // Escape gives up
    if app.peg_ui.track_pick && ui.input(|i| i.key_pressed(Key::Escape)) {
        app.peg_ui.track_pick = false;
        app.set_status(tl!("Point picking cancelled"));
    }
    if app.peg_ui.track_pick
        && resp.clicked()
        && let Some(p) = resp.interact_pointer_pos()
    {
        let c = to_canvas(app, rect, p);
        app.peg_ui.track_point = Some((c.x, c.y));
        app.peg_ui.track_pick = false;
        app.set_status(tlf!("Point to track: {x}, {y}", x = c.x.round(), y = c.y.round()));
        return;
    }
    // the review pen draws notes over the frame, whatever the tool
    if app.review.pen {
        let at = resp.interact_pointer_pos().map(|p| to_canvas(app, rect, p)).map(|c| (c.x, c.y));
        crate::review_ui::input(app, at, resp);
        return;
    }
    let (layer, frame) = (app.layer, app.frame);
    match app.tool {
        Tool::Fill if app.aids.lasso_fill => {
            let at = resp.interact_pointer_pos().map(|p| to_canvas(app, rect, p)).map(|c| (c.x, c.y));
            crate::draw_aids::lasso_input(app, at, resp);
        }
        Tool::Fill => {
            if resp.clicked()
                && let Some(p) = resp.interact_pointer_pos()
            {
                let c = to_canvas(app, rect, p);
                if c.x >= 0.0 && c.y >= 0.0 {
                    let (color, options, reference) = (app.color, app.fill, app.fill_reference);
                    if let Some((palette, swatch)) = crate::colour_tools::linked_swatch(app) {
                        let (x, y, all_frames) = (c.x as u32, c.y as u32, app.fill_every_frame);
                        app.run(Command::SwatchFill { palette, swatch, layer, frame, x, y, options, reference, all_frames });
                    } else if app.fill_every_frame {
                        app.run(Command::FillAllFrames { layer, x: c.x as u32, y: c.y as u32, color, options, reference });
                    } else {
                        app.run(Command::Fill { layer, frame, x: c.x as u32, y: c.y as u32, color, options, reference });
                    }
                }
            }
        }
        Tool::Picker => {
            if resp.clicked()
                && let Some(p) = resp.interact_pointer_pos()
            {
                pick(app, rect, p);
            }
        }
        Tool::Select => select_input(app, rect, resp),
        Tool::Shape => {
            let at = resp.interact_pointer_pos().or(resp.hover_pos()).map(|p| to_canvas(app, rect, p)).map(|c| (c.x, c.y));
            crate::draw_aids::shape_input(app, at, resp, mods.shift);
        }
        Tool::Gradient => {
            let at = resp.interact_pointer_pos().map(|p| to_canvas(app, rect, p)).map(|c| (c.x, c.y));
            crate::draw_aids::gradient_input(app, at, resp);
        }
        Tool::Contour => {
            let at = resp.interact_pointer_pos().map(|p| to_canvas(app, rect, p)).map(|c| (c.x, c.y));
            let hover = resp.hover_pos().map(|p| to_canvas(app, rect, p)).map(|c| (c.x, c.y));
            let reach = 10.0 / app.view.zoom.max(0.01);
            crate::contour_tool::input(app, at, hover, resp, mods.shift, reach);
        }
        Tool::Morph => {
            let at = resp.interact_pointer_pos().map(|p| to_canvas(app, rect, p)).map(|c| (c.x, c.y));
            crate::morph_tool::input(app, at, resp);
        }
        Tool::Rig => {
            let at = resp.interact_pointer_pos().map(|p| to_canvas(app, rect, p)).map(|c| (c.x, c.y));
            let reach = 10.0 / app.view.zoom.max(0.01);
            let press = ui.input(|i| i.pointer.press_origin()).map(|p| to_canvas(app, rect, p)).map(|c| (c.x, c.y));
            crate::rig_tool::keys(app, ui.ctx());
            crate::rig_tool::input(app, at, press, resp, mods.shift, reach);
        }
        Tool::Liquify => {
            let at = resp.interact_pointer_pos().map(|p| to_canvas(app, rect, p)).map(|c| (c.x, c.y));
            let hover = resp.hover_pos().map(|p| to_canvas(app, rect, p)).map(|c| (c.x, c.y));
            crate::liquify_tool::input(app, at, hover, resp);
        }
        Tool::Clone => {
            let at = resp.interact_pointer_pos().map(|p| to_canvas(app, rect, p)).map(|c| (c.x, c.y));
            let hover = resp.hover_pos().map(|p| to_canvas(app, rect, p)).map(|c| (c.x, c.y));
            crate::clone_tool::input(app, at, hover, resp, mods.alt);
        }
        Tool::Text => {
            let at = resp.interact_pointer_pos().map(|p| to_canvas(app, rect, p)).map(|c| (c.x, c.y));
            crate::text_tool::input(app, at, resp);
        }
        Tool::Hand => {}
        Tool::Zoom => view_zoom_input(app, ui, rect, resp, size, mods.alt),
        Tool::RotateView => view_rotate_input(app, ui, rect, resp),
        Tool::Transform => {
            let view = app.view;
            let size = vec2(app.engine.project.width() as f32, app.engine.project.height() as f32);
            let to_c = |p: Pos2| {
                let c = view.to_canvas(rect, size, p);
                (c.x, c.y)
            };
            let to_s = |x: f32, y: f32| view.to_screen(rect, size, pos2(x, y));
            // an armed motion recording takes the pointer first; then a camera key's handle
            // wins over the peg
            if !crate::motion_record::input(app, ui, resp, &to_c) && !crate::camera_path::input(app, ui, resp, &to_c, &to_s) {
                crate::peg_transform::input(app, ui, resp, &to_c, &to_s);
            }
        }
        // quick mask: brushes paint the selection, not the drawing
        _ if crate::quick_mask::is_on(app) && app.tool.brush().is_some() => {
            let at = resp.interact_pointer_pos().map(|p| to_canvas(app, rect, p)).map(|c| (c.x, c.y));
            crate::quick_mask::input(app, at, resp);
        }
        _ if mods.alt => {
            if resp.clicked()
                && let Some(p) = resp.interact_pointer_pos()
            {
                pick(app, rect, p);
            }
        }
        _ => {
            if panning {
                return;
            }
            let t0 = Instant::now();
            let mut fed = false;
            // a pen-touch stroke that ended some other way (cancelled, a gesture) lets go
            if !app.engine.is_stroking() {
                app.ink_touch = None;
            }
            let mut force: Option<f32> = None;
            // a press that lands on a menu, a popup or a floating window above the canvas is
            // that widget's click, not a stroke
            let covered = |pos: &Pos2| ui.ctx().layer_id_at(*pos).is_some_and(|l| l != ui.layer_id());
            for (ei, ev) in events.into_iter().enumerate() {
                // a palm is not a pen: its touches, and the pointer events the window system makes
                // from them, draw nothing
                if rejected.contains(&ei) {
                    continue;
                }
                if let Event::PointerButton { pos, .. } | Event::PointerMoved(pos) = &ev
                    && app.touch.palm_at((pos.x, pos.y), 3.0)
                {
                    continue;
                }
                if let Event::PointerButton { pos, pressed: true, .. } | Event::Touch { pos, phase: TouchPhase::Start, .. } = &ev
                    && covered(pos)
                {
                    continue;
                }
                match ev {
                    Event::Touch { id, pos, force: f, phase, .. } => {
                        force = f.filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 1.0));
                        if phase == TouchPhase::Start && !app.engine.is_stroking() && rect.contains(pos) {
                            let s = sample(app, rect, pos, force);
                            begin(app, s);
                            if app.engine.is_stroking() && app.touch.is_pen(id.0) {
                                app.ink_touch = Some(id.0);
                            }
                            fed = true;
                        } else if app.ink_touch == Some(id.0) && app.engine.is_stroking() {
                            // the pen arriving as a touch: its own moves draw
                            let s = sample(app, rect, pos, force);
                            let _ = app.engine.stroke_to(s);
                            if matches!(phase, TouchPhase::End | TouchPhase::Cancel) {
                                end(app);
                            }
                            fed = true;
                        }
                    }
                    // a stroke drawn by a pen touch ignores the pointer, which follows the first
                    // touch down (often the palm) and would repeat the pen's own samples
                    Event::PointerButton { .. } | Event::PointerMoved(_) if app.ink_touch.is_some() => {}
                    Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers, .. }
                        if !app.engine.is_stroking() && rect.contains(pos) && modifiers.shift && app.last_stroke_end.is_some() =>
                    {
                        // Shift+click: a straight line from where the last stroke ended.
                        let to = sample(app, rect, pos, force);
                        let (x0, y0) = app.last_stroke_end.unwrap_or((to.x, to.y));
                        let n = (((to.x - x0).hypot(to.y - y0)) / 2.0).ceil().clamp(1.0, 4000.0) as usize;
                        begin(app, Sample { x: x0, y: y0, ..to });
                        for k in 1..=n {
                            let t = k as f32 / n as f32;
                            let _ = app.engine.stroke_to(Sample { x: x0 + (to.x - x0) * t, y: y0 + (to.y - y0) * t, time: t as f64 * 0.2, ..to });
                        }
                        end(app);
                        fed = true;
                    }
                    Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, .. } if !app.engine.is_stroking() && rect.contains(pos) => {
                        let s = sample(app, rect, pos, force);
                        begin(app, s);
                        fed = true;
                    }
                    Event::PointerMoved(pos) if app.engine.is_stroking() && app.keyboard_pen.is_none_or(|k| !k.down) => {
                        let s = sample(app, rect, pos, force);
                        let _ = app.engine.stroke_to(s);
                        fed = true;
                    }
                    Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, .. }
                        if app.engine.is_stroking() && app.keyboard_pen.is_none_or(|k| !k.down) =>
                    {
                        let s = sample(app, rect, pos, force);
                        let _ = app.engine.stroke_to(s);
                        end(app);
                    }
                    Event::PointerGone if app.engine.is_stroking() && app.keyboard_pen.is_none_or(|k| !k.down) => end(app),
                    _ => {}
                }
            }
            if fed {
                app.stats.stroke_ms = t0.elapsed().as_secs_f64() * 1000.0;
                // when the input arrived: the tablet reader's time for a pen reading this frame,
                // otherwise the moment this frame began handling its input
                let arrived = app.tablet.pen().and(app.tablet.arrived()).filter(|a| *a <= t0 && t0.duration_since(*a).as_secs_f64() < 0.5);
                app.latency.input(arrived.unwrap_or(t0));
                // one more frame right away, so the frame that shows these samples is measured
                // even if no further input comes (a pen held still stops the redraws)
                ui.ctx().request_repaint();
            }
        }
    }
    keyboard_pen(app, ui, resp);
}

/// Handles of a selection in canvas pixels: the four corners and the rotate knob above the top edge.
fn handles(poly: &[(f32, f32)], zoom: f32) -> ([(f32, f32); 4], (f32, f32)) {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in poly {
        x0 = x0.min(p.0);
        y0 = y0.min(p.1);
        x1 = x1.max(p.0);
        y1 = y1.max(p.1);
    }
    ([(x0, y0), (x1, y0), (x1, y1), (x0, y1)], ((x0 + x1) * 0.5, y0 - 28.0 / zoom.max(0.01)))
}

fn inside(poly: &[(f32, f32)], x: f32, y: f32) -> bool {
    let mut c = false;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        if (a.1 > y) != (b.1 > y) && x < a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0) {
            c = !c;
        }
    }
    c
}

/// The zoom tool: a click zooms in about the pointer (Alt+click zooms out); a drag to the right
/// zooms in smoothly about where it started, to the left out.
fn view_zoom_input(app: &mut ToonApp, ui: &egui::Ui, rect: Rect, resp: &egui::Response, size: egui::Vec2, out: bool) {
    if resp.hovered() {
        ui.ctx().set_cursor_icon(if out { egui::CursorIcon::ZoomOut } else { egui::CursorIcon::ZoomIn });
    }
    if resp.clicked()
        && let Some(p) = resp.interact_pointer_pos()
    {
        app.view.zoom_at(rect, size, p, if out { 0.8 } else { 1.25 });
    }
    if resp.dragged_by(PointerButton::Primary)
        && let Some(start) = ui.input(|i| i.pointer.press_origin())
    {
        let dx = resp.drag_delta().x.clamp(-200.0, 200.0);
        app.view.zoom_at(rect, size, start, (dx * 0.01).exp());
    }
}

/// The rotate-view tool: drag around the view's centre to turn the view.
fn view_rotate_input(app: &mut ToonApp, ui: &egui::Ui, rect: Rect, resp: &egui::Response) {
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Alias);
    }
    if resp.dragged_by(PointerButton::Primary)
        && let Some(now) = resp.interact_pointer_pos()
    {
        let c = rect.center();
        let (a, b) = (now - resp.drag_delta() - c, now - c);
        // too near the centre the angle jumps: ignore those moves
        if a.length() > 8.0 && b.length() > 8.0 {
            app.view.rotate(b.angle() - a.angle());
        }
    }
    if resp.double_clicked() {
        let r = app.view.rotation;
        app.view.rotate(-r);
    }
}

/// The select tool: drag outside the selection draws a new one (lasso or rectangle); drag inside
/// moves it, a corner scales it, the knob rotates it — shown live (the transform is re-applied
/// each frame as a single undo step) and committed on release.
fn select_input(app: &mut ToonApp, rect: Rect, resp: &egui::Response) {
    use crate::app::{SelectMode, Xform, XformKind};
    let Some(p) = resp.interact_pointer_pos() else { return };
    let c = to_canvas(app, rect, p);
    let tol = 10.0 / app.view.zoom.max(0.01);
    let mods = ui_mods(resp);
    let op = crate::selection_tools::combine_for(app, mods);
    // mesh warp: the grid's points are the only handles
    if let Some((cols, rows, mut pts)) = app.sel.mesh.clone() {
        if resp.drag_started() {
            app.sel.dragging = pts.iter().position(|k| (k.0 - c.x).hypot(k.1 - c.y) <= tol);
        }
        if resp.dragged()
            && let Some(i) = app.sel.dragging
            && let Some(p) = pts.get_mut(i)
        {
            *p = (c.x, c.y);
            app.sel.mesh = Some((cols, rows, pts));
        }
        if resp.drag_stopped() {
            app.sel.dragging = None;
        }
        return;
    }
    // free distort: the four corners are the only handles
    if let Some(mut q) = app.sel.distort {
        if resp.drag_started() {
            app.sel.dragging = q.iter().position(|k| (k.0 - c.x).hypot(k.1 - c.y) <= tol);
        }
        if resp.dragged()
            && let Some(i) = app.sel.dragging
        {
            q[i] = (c.x, c.y);
            app.sel.distort = Some(q);
        }
        if resp.drag_stopped() {
            app.sel.dragging = None;
        }
        return;
    }
    // Transform Selection (the rail's transform group): only the handles work; no new outline
    let transform_only = app.rail.transform_only;
    if app.select_mode == SelectMode::Wand && !transform_only {
        if resp.clicked() {
            crate::selection_tools::wand(app, c.x, c.y, op);
        }
        return;
    }
    if resp.drag_started() {
        app.selecting.clear();
        app.xform = None;
        // while adding, subtracting or intersecting, a drag always draws a new outline
        if let Some(poly) = app.selection.clone().filter(|_| transform_only || op == tooncraft_raster::select::Combine::Replace) {
            let (corners, knob) = handles(&poly, app.view.zoom);
            let near = |q: (f32, f32)| (q.0 - c.x).hypot(q.1 - c.y) <= tol;
            let kind = if near(knob) {
                Some(XformKind::Rotate)
            } else if corners.iter().any(|q| near(*q)) {
                Some(XformKind::Scale)
            } else if inside(&poly, c.x, c.y) {
                Some(XformKind::Move)
            } else {
                None
            };
            if let Some(kind) = kind {
                let base_rings = crate::selection_tools::extra_rings(app);
                app.xform = Some(Xform { base: poly, base_rings, kind, start: (c.x, c.y), applied: false, now: (0.0, 0.0, 1.0, 0.0) });
                return;
            }
        }
        if transform_only {
            return;
        }
        if op == tooncraft_raster::select::Combine::Replace {
            crate::selection_tools::set_rings(app, Vec::new());
        }
        app.selecting.push((c.x, c.y));
        return;
    }
    if let Some(mut x) = app.xform.clone() {
        let pivot = tooncraft_engine::select::pivot(&x.base);
        let (dx, dy, sc, ang) = match x.kind {
            XformKind::Move => (c.x - x.start.0, c.y - x.start.1, 1.0, 0.0),
            XformKind::Scale => {
                let d0 = (x.start.0 - pivot.0).hypot(x.start.1 - pivot.1).max(1.0);
                let d1 = (c.x - pivot.0).hypot(c.y - pivot.1);
                (0.0, 0.0, (d1 / d0).clamp(0.02, 50.0), 0.0)
            }
            XformKind::Rotate => {
                let a0 = (x.start.1 - pivot.1).atan2(x.start.0 - pivot.0);
                let a1 = (c.y - pivot.1).atan2(c.x - pivot.0);
                (0.0, 0.0, 1.0, a1 - a0)
            }
        };
        if resp.dragged() && (dx, dy, sc, ang) != x.now {
            if x.applied {
                let _ = app.engine.undo();
            }
            let (layer, frame, resample) = (app.layer, app.frame, app.sel.resample);
            let cmd = Command::TransformSelection {
                layer,
                frame,
                polygon: x.base.clone(),
                rings: x.base_rings.clone(),
                dx,
                dy,
                scale_x: sc,
                scale_y: sc,
                angle: ang,
                skew_x: 0.0,
                skew_y: 0.0,
                resample,
                feather: app.sel.feather,
            };
            // while dragging, only the current drawing follows (a preview); with All selected
            // cells the whole block is transformed once, on release
            x.applied = app.run(cmd);
            x.now = (dx, dy, sc, ang);
            let t = tooncraft_engine::select::affine(&x.base, dx, dy, sc, sc, ang);
            let mut rings = vec![x.base.iter().map(|p| t.apply(p.0, p.1)).collect::<Vec<_>>()];
            rings.extend(x.base_rings.iter().map(|r| r.iter().map(|p| t.apply(p.0, p.1)).collect::<Vec<_>>()));
            crate::selection_tools::keep_rings(app, rings);
            app.xform = Some(x);
        }
        if resp.drag_stopped() {
            if let Some(x) = app.xform.take()
                && x.applied
                && app.sel.all_cells
                && app.has_range()
                && app.engine.undo().is_ok()
            {
                let (dx, dy, sc, ang) = x.now;
                let (layer, frame, resample, feather) = (app.layer, app.frame, app.sel.resample, app.sel.feather);
                let cmd = Command::TransformSelection {
                    layer,
                    frame,
                    polygon: x.base.clone(),
                    rings: x.base_rings.clone(),
                    dx,
                    dy,
                    scale_x: sc,
                    scale_y: sc,
                    angle: ang,
                    skew_x: 0.0,
                    skew_y: 0.0,
                    resample,
                    feather,
                };
                if !crate::selection_tools::run_transform(app, cmd, None) {
                    // put the outline back where the drawings are
                    crate::selection_tools::keep_rings(app, std::iter::once(x.base.clone()).chain(x.base_rings.iter().cloned()).collect());
                }
            }
            app.xform = None;
        }
        return;
    }
    if transform_only {
        return;
    }
    if resp.dragged() {
        match app.select_mode {
            SelectMode::Lasso => {
                if app.selecting.last().is_none_or(|l| (l.0 - c.x).hypot(l.1 - c.y) > 1.5 / app.view.zoom.max(0.01)) {
                    app.selecting.push((c.x, c.y));
                }
            }
            SelectMode::Rectangle => {
                if let Some(&first) = app.selecting.first() {
                    app.selecting = vec![first, (c.x, first.1), (c.x, c.y), (first.0, c.y)];
                }
            }
            SelectMode::Ellipse => {
                if let Some(&first) = app.selecting.first() {
                    let mut e = crate::selection_tools::ellipse(first, (c.x, c.y));
                    e.insert(0, first);
                    // keep the anchor first; the outline follows (dropped on release)
                    app.selecting = e;
                }
            }
            SelectMode::Wand => {}
        }
    }
    if resp.drag_stopped() {
        let mut ring = std::mem::take(&mut app.selecting);
        if app.select_mode == SelectMode::Ellipse && !ring.is_empty() {
            ring.remove(0);
        }
        if ring.len() >= 3 {
            crate::selection_tools::add_ring(app, ring, op);
        }
        app.selecting.clear();
    }
    if resp.clicked() && op == tooncraft_raster::select::Combine::Replace && app.selection.as_ref().is_some_and(|poly| !inside(poly, c.x, c.y)) {
        crate::selection_tools::set_rings(app, Vec::new());
    }
}

/// The modifier keys during a pointer interaction.
fn ui_mods(resp: &egui::Response) -> egui::Modifiers {
    resp.ctx.input(|i| i.modifiers)
}

fn draw_selection(painter: &egui::Painter, app: &ToonApp, c: &Ctx, pal: &crate::theme::Palette) {
    let t = c.view;
    let to = |p: &(f32, f32)| t.to_screen(c.rect, c.size, pos2(p.0, p.1));
    let ants = |pts: &[(f32, f32)]| {
        if pts.len() < 2 {
            return;
        }
        let mut line: Vec<Pos2> = pts.iter().map(to).collect();
        if let Some(f) = line.first().copied() {
            line.push(f);
        }
        painter.add(Shape::line(line.clone(), Stroke::new(2.5, Color32::from_black_alpha(200))));
        painter.add(Shape::dashed_line(&line, Stroke::new(1.2, Color32::WHITE), 5.0, 4.0));
    };
    ants(&app.selecting);
    for r in crate::selection_tools::extra_rings(app) {
        ants(&r);
    }
    if let Some((cols, rows, pts)) = &app.sel.mesh {
        let at = |i: u32, j: u32| pts.get((j * (cols + 1) + i) as usize).copied().unwrap_or((0.0, 0.0));
        let st = Stroke::new(1.0, pal.info);
        for j in 0..=*rows {
            let line: Vec<Pos2> = (0..=*cols).map(|i| to(&at(i, j))).collect();
            painter.add(Shape::line(line, st));
        }
        for i in 0..=*cols {
            let line: Vec<Pos2> = (0..=*rows).map(|j| to(&at(i, j))).collect();
            painter.add(Shape::line(line, st));
        }
        for k in pts {
            painter.circle(to(k), 4.5, pal.panel, Stroke::new(1.5, pal.info));
        }
        return;
    }
    if let Some(q) = app.sel.distort {
        ants(&q);
        for k in &q {
            painter.circle(to(k), 5.0, pal.panel, Stroke::new(1.5, pal.info));
        }
        return;
    }
    if let Some(poly) = &app.selection {
        ants(poly);
        if app.tool == Tool::Select {
            let (corners, knob) = handles(poly, app.view.zoom);
            let top = to(&((corners[0].0 + corners[1].0) * 0.5, corners[0].1));
            let k = to(&knob);
            painter.line_segment([top, k], Stroke::new(1.0, pal.info));
            painter.circle(k, 5.0, pal.panel, Stroke::new(1.5, pal.info));
            for q in &corners {
                painter.rect(Rect::from_center_size(to(q), vec2(8.0, 8.0)), 1.0, pal.panel, Stroke::new(1.5, pal.info), egui::StrokeKind::Middle);
            }
        }
    }
}

fn pick(app: &mut ToonApp, rect: Rect, p: Pos2) {
    let c = to_picture(app, rect, p);
    if c.x < 0.0 || c.y < 0.0 {
        return;
    }
    let col = app.engine.pick_color(app.frame, c.x as u32, c.y as u32);
    app.color = [col[0], col[1], col[2], 255];
    app.set_status(tlf!("Picked #{hex}", hex = format!("{:02X}{:02X}{:02X}", col[0], col[1], col[2])));
}

/// With the canvas focused: arrow keys move a pen cursor (Shift: 10× faster), Enter puts the pen
/// down or lifts it (drawing a stroke with the current brush), the fill tool fills at the cursor
/// with Enter, Escape leaves the keyboard pen.
fn keyboard_pen(app: &mut ToonApp, ui: &egui::Ui, resp: &egui::Response) {
    if !resp.has_focus() {
        if let Some(k) = app.keyboard_pen.take()
            && k.down
        {
            end(app);
        }
        return;
    }
    if app.tool == Tool::Transform {
        if !crate::motion_record::keyboard(app, ui) {
            crate::peg_transform::keyboard(app, ui);
        }
        return;
    }
    if app.tool == Tool::Select && app.selection.is_some() {
        let (d, enter_or_esc) = ui.input(|i| {
            let step = if i.modifiers.shift { 10.0 } else { 1.0 };
            let mut d = (0.0f32, 0.0f32);
            for (k, v) in [(Key::ArrowLeft, (-step, 0.0)), (Key::ArrowRight, (step, 0.0)), (Key::ArrowUp, (0.0, -step)), (Key::ArrowDown, (0.0, step))] {
                if i.key_pressed(k) && !i.modifiers.alt {
                    d.0 += v.0;
                    d.1 += v.1;
                }
            }
            (d, i.key_pressed(Key::Escape))
        });
        if d != (0.0, 0.0) {
            app.transform_selection(d.0, d.1, (1.0, 1.0), 0.0);
        }
        if enter_or_esc {
            app.selection = None;
        }
        return;
    }
    let (w, h) = (app.engine.project.width() as f32, app.engine.project.height() as f32);
    let mut pen = app.keyboard_pen.unwrap_or(KeyboardPen { x: w / 2.0, y: h / 2.0, down: false });
    let (dx, dy, enter, esc, step) = ui.input(|i| {
        let step = if i.modifiers.shift { 40.0 } else { 4.0 };
        let mut d = (0.0f32, 0.0f32);
        if i.key_pressed(Key::ArrowLeft) {
            d.0 -= 1.0;
        }
        if i.key_pressed(Key::ArrowRight) {
            d.0 += 1.0;
        }
        if i.key_pressed(Key::ArrowUp) {
            d.1 -= 1.0;
        }
        if i.key_pressed(Key::ArrowDown) {
            d.1 += 1.0;
        }
        (d.0, d.1, i.key_pressed(Key::Enter), i.key_pressed(Key::Escape), step)
    });
    if esc {
        if pen.down {
            end(app);
        }
        app.keyboard_pen = None;
        return;
    }
    pen.x = (pen.x + dx * step).clamp(0.0, w - 1.0);
    pen.y = (pen.y + dy * step).clamp(0.0, h - 1.0);
    let t = app.stroke_start.map(|s| s.elapsed().as_secs_f64()).unwrap_or(0.0);
    let s = Sample { x: pen.x, y: pen.y, pressure: app.mouse_pressure, tilt_x: 0.0, tilt_y: 0.0, time: t, rotation: 0.0 };
    if (dx != 0.0 || dy != 0.0) && pen.down {
        let _ = app.engine.stroke_to(s);
    }
    if enter {
        match app.tool {
            Tool::Fill => {
                let (layer, frame, color, options, reference) = (app.layer, app.frame, app.color, app.fill, app.fill_reference);
                app.run(Command::Fill { layer, frame, x: pen.x as u32, y: pen.y as u32, color, options, reference });
            }
            Tool::Picker => {
                let col = app.engine.pick_color(app.frame, pen.x as u32, pen.y as u32);
                app.color = [col[0], col[1], col[2], 255];
            }
            Tool::Hand | Tool::Zoom | Tool::RotateView => {}
            Tool::Text => crate::text_tool::start(app, (pen.x, pen.y)),
            Tool::Rig => {
                let shift = ui.input(|i| i.modifiers.shift);
                crate::rig_tool::enter(app, (pen.x, pen.y), shift);
            }
            _ if pen.down => {
                end(app);
                pen.down = false;
                app.set_status(tl!("Pen lifted"));
            }
            _ => {
                begin(app, s);
                pen.down = app.engine.is_stroking();
                if pen.down {
                    app.set_status(tl!("Pen down: arrow keys draw, Enter lifts"));
                }
            }
        }
    }
    app.keyboard_pen = Some(pen);
}

pub fn show(app: &mut ToonApp, ui: &mut egui::Ui) {
    show_as(app, ui, canvas_id(), true, false);
    crate::framework::host_canvas(ui.ctx(), canvas_id());
}

/// A drawing view: the main canvas (`main`), or the second view, which draws through the same
/// code with its own id and its own view swapped into `app.view` by the caller. With
/// `only_current` it shows the current layer's drawing alone.
pub fn show_as(app: &mut ToonApp, ui: &mut egui::Ui, id: egui::Id, main: bool, only_current: bool) {
    let rect = ui.available_rect_before_wrap();
    if main {
        app.workspace.canvas_rect = rect;
    }
    let size = vec2(app.engine.project.width() as f32, app.engine.project.height() as f32);
    if main && !app.view_fitted && rect.width() > 50.0 {
        app.view = View::fit(rect, size);
        app.view_fitted = true;
    }
    let resp = ui.interact(rect, id, Sense::click_and_drag());
    if resp.clicked() || resp.drag_started() {
        resp.request_focus();
    }
    if main && app.canvas_focus_request {
        resp.request_focus();
        app.canvas_focus_request = false;
    }
    if resp.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { tab: false, horizontal_arrows: true, vertical_arrows: true, escape: false }));
    }
    let layer_name = app.engine.project.layers.get(app.layer).map(|l| l.name.clone()).unwrap_or_default();
    let label = if main {
        tlf!("Canvas: {layer}, frame {frame}", layer = layer_name, frame = app.frame + 1)
    } else {
        tlf!("Second view: {layer}, frame {frame}", layer = layer_name, frame = app.frame + 1)
    };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, label.clone()));
    let has = app.engine.project.drawing_at(app.layer, app.frame).is_some();
    let desc = if has {
        tl!("Has a drawing. Arrow keys move the keyboard pen, Enter puts it down or lifts it.")
    } else {
        tl!("Blank frame: drawing here starts a new drawing.")
    };
    ui.ctx().accesskit_node_builder(resp.id, |n| n.set_description(desc.to_string()));
    handle_input(app, ui, rect, &resp);
    app.pointer = resp.hover_pos().map(|h| {
        let c = to_picture(app, rect, h);
        (c.x.floor() as i64, c.y.floor() as i64)
    });
    crate::draw_aids::track_stroke(app, ui.ctx());
    // right-click menu; "Pick Colour Here" picks where it was opened
    let menu_at = id.with("menu-at");
    if resp.secondary_clicked()
        && let Some(p) = resp.interact_pointer_pos()
    {
        ui.data_mut(|d| d.insert_temp(menu_at, p));
    }
    if !app.engine.is_stroking() {
        let at: Option<Pos2> = ui.data(|d| d.get_temp(menu_at));
        let at = at.map(|p| to_picture(app, rect, p)).map(|c| (c.x, c.y));
        // from the keyboard: Shift+F10 or the Menu key on the focused canvas. It is the selection's
        // menu when there is one; otherwise colour is picked at the keyboard pen, or the canvas centre
        let launch = main && (crate::context_menus::launch_now(ui.ctx(), "canvas") || crate::context_menus::launch_now(ui.ctx(), "selection"));
        let now = launch || resp.has_focus() && crate::timeline::menu_key(ui);
        let size = vec2(app.engine.project.width() as f32, app.engine.project.height() as f32);
        let kat = match (app.selection.is_some(), app.keyboard_pen) {
            (true, _) => None,
            (false, Some(k)) => Some((k.x, k.y)),
            (false, None) => Some((size.x / 2.0, size.y / 2.0)),
        };
        crate::timeline::keyboard_menu(ui, &resp, now, |ui| crate::context_menus::canvas(app, ui, kat));
        // a pen's upper side button mapped to a command does not also open the menu
        let upper_mapped =
            app.tablet.pen_near() && crate::tablet::side_button_command(&app.preferences.prefs.pen_buttons, crate::tablet::SideButton::Upper).is_some();
        if !upper_mapped {
            resp.context_menu(|ui| crate::context_menus::canvas(app, ui, at));
        }
    }
    // ----- drawing -----
    let pal = crate::theme::palette(app.light_theme);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, crate::view_options::backdrop(app, pal.workspace));
    let c = Ctx { painter: &painter, view: app.view, rect, size };
    // View ▸ Show Overlays: off leaves the picture alone (the tools' own handles stay)
    let overlays = crate::view_options::options(app).overlays;
    let corners = paint_layers(app, &ui.ctx().clone(), &c, only_current.then_some(app.layer), true);
    // canvas edge
    painter.add(Shape::closed_line(corners.to_vec(), Stroke::new(1.0, Color32::from_black_alpha(120))));
    crate::quick_mask::overlay(&painter, app, &|x, y| c.screen(x, y));
    draw_selection(&painter, app, &c, &pal);
    crate::draw_aids::overlay(&painter, app, &|x, y| c.screen(x, y), pal.accent);
    crate::contour_tool::lines_overlay(&painter, app, &|x, y| c.screen(x, y), pal.accent);
    if app.tool == Tool::Contour {
        crate::contour_tool::overlay(&painter, app, &|x, y| c.screen(x, y), pal.accent);
    }
    if app.tool == Tool::Morph {
        crate::morph_tool::overlay(&painter, app, &|x, y| c.screen(x, y), pal.accent);
    }
    if app.tool == Tool::Rig {
        crate::rig_tool::overlay(&painter, app, &|x, y| c.screen(x, y), pal.accent);
    }
    if app.tool == Tool::Liquify {
        crate::liquify_tool::overlay(&painter, app, &|x, y| c.screen(x, y), pal.accent);
    }
    if app.tool == Tool::Clone {
        crate::clone_tool::overlay(&painter, app, &|x, y| c.screen(x, y), pal.accent);
    }
    crate::rulers_ui::overlay(&painter, app, &|x, y| c.screen(x, y));
    crate::text_tool::overlay(&painter, app, &|x, y| c.screen(x, y), pal.accent);
    crate::review_ui::overlay(&painter, app, &|x, y| c.screen(x, y));
    // the bucket's gap-closing reach, as a ring around the pointer
    if app.tool == Tool::Fill
        && !app.aids.lasso_fill
        && app.fill.gap > 0
        && let Some(h) = resp.hover_pos()
    {
        let r = app.fill.gap as f32 * 2.0 * app.view.zoom;
        painter.circle_stroke(h, r.max(2.0), Stroke::new(1.0, pal.accent.gamma_multiply(0.8)));
    }
    if let Some((a, b)) = app.shape_drag {
        let shift = ui.input(|i| i.modifiers.shift);
        let pts = tooncraft_engine::shapes::samples(app.shape, a, b, shift, 1.0);
        let line: Vec<Pos2> = pts.iter().step_by(2).map(|s| c.screen(s.x, s.y)).collect();
        painter.add(Shape::line(line, Stroke::new(1.5, pal.accent)));
    }
    if overlays {
        crate::view_options::overlay(app, &painter, rect, &|x, y| c.screen(x, y));
        crate::canvas_tools::draw_guides(app, &painter, |x, y| c.screen(x, y));
    }
    crate::pegs::draw_path(app, &painter, |x, y| c.screen(x, y), pal.accent);
    if app.tool == Tool::Transform {
        crate::peg_transform::overlay(app, &painter, &|x, y| c.screen(x, y), pal.accent, pal.panel);
    }
    crate::motion_record::overlay(app, &painter, rect, pal.text, pal.panel);
    // camera frame
    // while a camera key is dragged, the frame follows it
    let preview = crate::camera_path::previewed(app);
    let filming = app.engine.project.camera_index_at(app.frame);
    let edited = crate::camera_path::edited_index(app);
    // the camera filming this frame; the edited one too, dimmed, when it is another
    let mut frames = vec![filming];
    if edited != filming {
        frames.push(edited);
    }
    for index in frames {
        let Some(own) = app.engine.project.camera_by_index(index) else { continue };
        let cam = match (&preview, app.camera_drag) {
            (Some(p), Some(d)) if d.camera == index => p,
            _ => own,
        };
        if !overlays || !app.show_camera || (cam.keys.is_empty() && cam.shakes.is_empty() && cam.turns.is_empty()) {
            continue;
        }
        let (w, h) = (app.engine.project.width(), app.engine.project.height());
        // a turned camera's frame on the drawing plane is a quadrilateral; one turned away from
        // the plane has none to draw
        let Some(outline) = cam.frame_outline(app.frame, w, h) else { continue };
        let pts: Vec<Pos2> = outline.iter().map(|(x, y)| c.screen(*x, *y)).collect();
        let col = if !cam.enabled || index != filming { pal.weak } else { pal.accent };
        painter.add(Shape::closed_line(pts.clone(), Stroke::new(if index == filming { 2.0 } else { 1.0 }, col)));
        if let Some(p0) = pts.first() {
            let name = if app.engine.project.camera_count() > 1 {
                app.engine.project.camera_name(index, tl!("Main camera")).to_owned()
            } else {
                tl!("Camera").to_owned()
            };
            painter.text(*p0 + vec2(4.0, 3.0), egui::Align2::LEFT_TOP, name, egui::FontId::proportional(12.0), col);
        }
    }
    crate::camera_path::draw(app, &painter, &|x, y| c.screen(x, y), pal.accent);
    // the text box being typed floats over the canvas
    let (view, size) = (c.view, c.size);
    if main {
        crate::text_tool::edit_box(app, ui.ctx(), rect, &|x, y| view.to_screen(rect, size, pos2(x, y)));
    }
    // cursors
    if let Some(k) = app.keyboard_pen {
        let at = c.screen(k.x, k.y);
        let col = if k.down { pal.accent } else { pal.info };
        painter.line_segment([at - vec2(9.0, 0.0), at + vec2(9.0, 0.0)], Stroke::new(1.5, col));
        painter.line_segment([at - vec2(0.0, 9.0), at + vec2(0.0, 9.0)], Stroke::new(1.5, col));
    }
    if let (Some(h), Some(kind)) = (ui.input(|i| i.pointer.hover_pos()), app.tool.brush())
        && rect.contains(h)
        && !ui.input(|i| i.key_down(Key::Space))
    {
        let r = (app.brushes[BRUSH_INDEX[kind as usize]].size * 0.5 * app.view.zoom).max(1.5);
        painter.circle_stroke(h, r, Stroke::new(1.0, Color32::from_black_alpha(160)));
        painter.circle_stroke(h, r + 1.0, Stroke::new(1.0, Color32::from_white_alpha(140)));
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
    }
    if resp.has_focus() {
        painter.rect_stroke(rect.shrink(1.0), 0.0, Stroke::new(2.0, pal.focus), egui::StrokeKind::Inside);
    }
    if app.engine.project.layers.get(app.layer).is_some_and(|l| app.engine.project.is_locked(l)) {
        painter.text(rect.left_top() + vec2(10.0, 8.0), egui::Align2::LEFT_TOP, tl!("Layer locked"), egui::FontId::proportional(13.0), pal.accent);
    }
}

/// The texture id of a layer's picture: the drawing's own id, or for a bent drawing an id of its
/// own per layer and drawing (so the bent tiles never replace the plain drawing's textures,
/// which another layer or a thumbnail may be showing).
fn picture_id(p: &tooncraft_doc::Project, layer: usize, d: DrawingId, bent: bool) -> DrawingId {
    if !bent {
        return d;
    }
    let l = p.layers.get(layer).map(|l| l.id.0).unwrap_or(0);
    DrawingId((u64::MAX / 2).wrapping_sub(l.wrapping_shl(32) ^ d.0))
}

/// The paper and the layers seen through `c`; with `only`, that layer's drawing (and its onion
/// skin) alone; `aids` adds the light table and the onion skin (off for a thumbnail). Returns the
/// paper's screen corners.
fn paint_layers(app: &mut ToonApp, ctx: &egui::Context, c: &Ctx, only: Option<usize>, aids: bool) -> [Pos2; 4] {
    let size = c.size;
    let corners = [c.screen(0.0, 0.0), c.screen(size.x, 0.0), c.screen(size.x, size.y), c.screen(0.0, size.y)];
    let shadow: Vec<Pos2> = corners.iter().map(|p| *p + vec2(3.0, 4.0)).collect();
    c.painter.add(Shape::convex_polygon(shadow, Color32::from_black_alpha(90), Stroke::NONE));
    // View ▸ Transparency Checker: squares in place of the paper, so what is not painted shows
    let checker = crate::view_options::options(app).checker;
    if checker {
        crate::view_options::checker(c.painter, &corners, size);
    } else {
        let pc = crate::colour_manage::shown_rgb(app, app.engine.project.paper.color);
        c.painter.add(Shape::convex_polygon(corners.to_vec(), Color32::from_rgb(pc[0], pc[1], pc[2]), Stroke::NONE));
    }
    // the paper's texture, one repeating tile stretched over the paper with wrapping UVs
    if !checker && let Some(tex) = app.textures.paper(ctx, &app.engine.project) {
        let n = tooncraft_doc::PAPER_TILE as f32;
        let uv = [pos2(0.0, 0.0), pos2(size.x / n, 0.0), pos2(size.x / n, size.y / n), pos2(0.0, size.y / n)];
        let mut mesh = egui::Mesh::with_texture(tex);
        for (p, uv) in corners.iter().zip(uv) {
            mesh.vertices.push(egui::epaint::Vertex { pos: *p, uv, color: Color32::WHITE });
        }
        mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
        c.painter.add(Shape::mesh(mesh));
    }
    let p = &app.engine.project;
    // the layers' transforms, with a Transform drag's key in place while one is in progress
    let transforms = crate::peg_transform::layer_transforms(app);
    let tex = &mut app.textures;
    if aids && p.light_table.enabled && only.is_none() {
        for pin in &p.light_table.pins {
            let Some(li) = p.layer_index(pin.layer) else { continue };
            if let Some(d) = p.drawing_at(li, pin.frame)
                && let Some(s) = p.bent_drawing(li, d, pin.frame)
            {
                let d = picture_id(p, li, d, matches!(s, std::borrow::Cow::Owned(_)));
                draw_surface(tex, ctx, c, d, &s, p.light_table.opacity, Some(p.light_table.tint), &p.pin_transform(li, pin), false);
            }
        }
    }
    if aids && p.onion.enabled && !app.playback.playing {
        let layers: Vec<usize> = if let Some(l) = only {
            vec![l]
        } else if p.onion.all_layers {
            (0..p.layers.len()).collect()
        } else {
            vec![app.layer]
        };
        for li in layers {
            if !p.layers.get(li).is_some_and(|l| l.visible) {
                continue;
            }
            // the layer's own onion settings, when it has them
            let lo = p.onion_for(li);
            if !lo.enabled {
                continue;
            }
            let t = p.layer_transform(li, app.frame);
            let mut n = p.onion_drawings(li, app.frame);
            n.sort_by_key(|(_, off)| std::cmp::Reverse(off.unsigned_abs()));
            for (d, off) in n {
                // bent as the layer is bent now, as `t` places it as it is now
                let Some(s) = p.bent_drawing(li, d, app.frame) else { continue };
                let d = picture_id(p, li, d, matches!(s, std::borrow::Cow::Owned(_)));
                let tint = if !lo.tinted {
                    None
                } else if off < 0 {
                    Some(lo.before_tint)
                } else {
                    Some(lo.after_tint)
                };
                draw_surface(tex, ctx, c, d, &s, lo.offset_opacity(off), tint, &t, lo.outline);
            }
        }
    }
    // the compositing graph builds the frame on the CPU too
    let blended = p.comp.active()
        || p.layers.iter().any(|l| {
            (l.blend != tooncraft_doc::BlendMode::Normal
                || l.clip
                || tooncraft_fx::is_active(&l.effects)
                || l.matte.is_some()
                || l.mask.is_some_and(|m| m.enabled)
                || l.adjustment
                // a 3D reference layer or a nested shot is drawn on the CPU (neither has tiles)
                || l.model.is_some()
                || l.sequence.is_some())
                && p.effective(l).0
        });
    if blended && only.is_none() {
        // A blend mode needs what is below it, and effects reach past their tiles: composite the
        // layers on the CPU and show that as tiles. Frames are cached per project version, and
        // during playback a worker renders the frames ahead (see `frame_cache.rs`).
        let generation = app.engine.changes();
        // keep the frames after the playhead coming, so pressing play finds them ready
        app.blend_cache.prefetch(p, generation, app.frame);
        if let Some(s) = app.blend_cache.get(p, generation, app.frame) {
            // one texture set per cached frame, so a looping shot re-uploads nothing
            draw_surface(tex, ctx, c, tooncraft_doc::DrawingId(u64::MAX - app.frame as u64), s, 1.0, None, &tooncraft_doc::Affine::IDENTITY, false);
        }
    } else {
        for (li, layer) in p.layers.iter().enumerate() {
            if only.is_some_and(|o| o != li) {
                continue;
            }
            let (visible, opacity) = p.effective_at(layer, app.frame);
            if !visible {
                continue;
            }
            if let Some(d) = layer.drawing_at(app.frame)
                && let Some(s) = p.bent_drawing(li, d, app.frame)
            {
                let t = transforms.get(li).copied().unwrap_or_else(|| p.layer_transform(li, app.frame));
                let d = picture_id(p, li, d, matches!(s, std::borrow::Cow::Owned(_)));
                draw_surface(tex, ctx, c, d, &s, opacity, None, &t, false);
            }
        }
    }
    corners
}

/// The whole picture (paper and layers, no onion skin or overlays) through `view` in `rect`: the
/// navigator's thumbnail.
pub(crate) fn paint_picture(app: &mut ToonApp, ctx: &egui::Context, painter: &egui::Painter, view: View, rect: Rect) {
    let size = vec2(app.engine.project.width() as f32, app.engine.project.height() as f32);
    let c = Ctx { painter, view, rect, size };
    paint_layers(app, ctx, &c, None, false);
    let corners = [pos2(0.0, 0.0), pos2(size.x, 0.0), pos2(size.x, size.y), pos2(0.0, size.y)].map(|p| view.to_screen(rect, size, p));
    painter.add(Shape::closed_line(corners.to_vec(), Stroke::new(1.0, Color32::from_black_alpha(120))));
}

/// Index into `ToonApp::brushes` for each `BrushKind` discriminant (same order as `BrushKind::ALL`).
const BRUSH_INDEX: [usize; 7] = [0, 1, 2, 3, 4, 5, 6];
