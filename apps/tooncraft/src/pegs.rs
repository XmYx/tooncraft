//! The Pegs panel: pegs (keyed transforms layers hang from), their keys and eases, the current
//! layer's peg and multiplane depth; the camera shake list; and the motion path drawn on the
//! canvas. Every value is a drag value that also takes typing and arrow keys.

use egui::{Color32, Pos2, Stroke, vec2};
use tooncraft_doc::{Ease, PegId, PegKey, Shake};
use tooncraft_engine::Command;

use crate::app::ToonApp;

/// Panel state that is not part of the project.
pub struct PegUi {
    /// The peg the panel edits and whose motion path the canvas shows.
    pub selected: Option<PegId>,
    pub show_path: bool,
    /// Name being typed for the selected peg.
    pub renaming: Option<String>,
    /// The name typed for a pose (Save Pose, Rename Pose).
    pub pose_name: String,
    /// The pose picked in the list.
    pub pose: Option<usize>,
    /// The controller picked in the Controllers list.
    pub controller: Option<usize>,
    /// Where on its slider (0…1) Add Stop puts the picked pose.
    pub stop_at: f32,
    /// Motion tracking: the point to follow (canvas pixels), whether the next canvas click picks
    /// it, the last frame to track to, and whether to key the opposite move.
    pub track_point: Option<(f32, f32)>,
    pub track_pick: bool,
    pub track_to: Option<u32>,
    /// Patch size, search reach, confidence and stabilising.
    pub track_options: tooncraft_engine::track::TrackOptions,
}

impl Default for PegUi {
    fn default() -> Self {
        Self {
            selected: None,
            show_path: true,
            renaming: None,
            pose_name: String::new(),
            pose: None,
            controller: None,
            stop_at: 1.0,
            track_point: None,
            track_pick: false,
            track_to: None,
            track_options: tooncraft_engine::track::TrackOptions::default(),
        }
    }
}

pub fn ease_label(e: Ease) -> String {
    match e {
        Ease::Linear => tl!("Linear"),
        Ease::In => tl!("Ease in"),
        Ease::Out => tl!("Ease out"),
        Ease::InOut => tl!("Ease in and out"),
        Ease::Hold => tl!("Hold"),
        Ease::Curve { .. } => tl!("Custom curve"),
    }
    .to_string()
}

fn peg_name(app: &ToonApp, id: Option<PegId>) -> String {
    match id.and_then(|i| app.engine.project.peg(i)) {
        Some(p) => p.name.clone(),
        None => tl!("None").to_string(),
    }
}

fn key_command(peg: PegId, k: PegKey) -> Command {
    Command::SetPegKey { peg, frame: k.frame, x: k.x, y: k.y, angle: k.angle, scale_x: k.scale_x, scale_y: k.scale_y, skew: k.skew, ease: k.ease }
}

pub fn panel(app: &mut ToonApp, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical().id_salt("pegs-panel").auto_shrink([false, false]).show(ui, |ui| {
        pegs(app, ui);
        ui.separator();
        track_section(app, ui);
    });
}

fn pegs(app: &mut ToonApp, ui: &mut egui::Ui) {
    // keep the selection valid
    if app.peg_ui.selected.is_some_and(|id| app.engine.project.peg(id).is_none()) {
        app.peg_ui.selected = None;
    }
    if app.peg_ui.selected.is_none() {
        app.peg_ui.selected = app.engine.project.pegs.first().map(|p| p.id);
    }
    ui.horizontal(|ui| {
        use crate::icons::{Icon, IconButton};
        if ui.add(IconButton::new(Icon::Add, tl!("Add Peg"))).on_hover_text(tl!("With a peg selected, the new one hangs from it")).clicked() {
            let n = app.engine.project.pegs.len() + 1;
            let parent = app.peg_ui.selected;
            if app.run(Command::AddPeg { name: tlf!("Peg {n}", n = n), parent }) {
                app.peg_ui.selected = app.engine.project.pegs.last().map(|p| p.id);
            }
        }
        let none = app.peg_ui.selected.is_none().then(|| tl!("Select a peg first").to_string());
        if ui.add(IconButton::new(Icon::Delete, tl!("Delete Peg")).disabled(none)).clicked()
            && let Some(peg) = app.peg_ui.selected
        {
            app.run(Command::DeletePeg { peg });
            app.peg_ui.selected = None;
        }
        ui.checkbox(&mut app.peg_ui.show_path, tl!("Motion path"));
    });
    ui.separator();
    layer_peg(app, ui);
    ui.separator();
    let pegs: Vec<(PegId, String, usize)> = app
        .engine
        .project
        .pegs
        .iter()
        .map(|p| {
            let mut depth = 0;
            let mut up = p.parent;
            while let Some(u) = up {
                depth += 1;
                if depth > tooncraft_doc::peg::MAX_PEG_DEPTH {
                    break;
                }
                up = app.engine.project.peg(u).and_then(|q| q.parent);
            }
            (p.id, p.name.clone(), depth)
        })
        .collect();
    if pegs.is_empty() {
        ui.label(tl!("No pegs yet. Add one, then hang the current layer from it."));
        return;
    }
    egui::ScrollArea::vertical().id_salt("peg-list").max_height(110.0).show(ui, |ui| {
        for (id, name, depth) in &pegs {
            ui.horizontal(|ui| {
                ui.add_space(*depth as f32 * 12.0);
                if ui.selectable_label(app.peg_ui.selected == Some(*id), name).clicked() {
                    app.peg_ui.selected = Some(*id);
                    app.peg_ui.renaming = None;
                }
            });
        }
    });
    poses(app, ui);
    controllers(app, ui);
    crate::rig_library::swaps(app, ui);
    crate::rig_library::library(app, ui);
    let Some(id) = app.peg_ui.selected else { return };
    let Some(peg) = app.engine.project.peg(id).cloned() else { return };
    ui.separator();
    egui::Grid::new("peg-props").num_columns(2).spacing(vec2(8.0, 5.0)).show(ui, |ui| {
        let l = ui.label(tl!("Name"));
        let mut name = app.peg_ui.renaming.clone().unwrap_or_else(|| peg.name.clone());
        let resp = ui.add(egui::TextEdit::singleline(&mut name).desired_width(120.0)).labelled_by(l.id);
        if resp.changed() {
            app.peg_ui.renaming = Some(name.clone());
        }
        if resp.lost_focus() && app.peg_ui.renaming.take().is_some_and(|n| n != peg.name) {
            app.run(Command::RenamePeg { peg: id, name });
        }
        ui.end_row();
        let l = ui.label(tl!("Hangs from"));
        let mut parent = peg.parent;
        egui::ComboBox::from_id_salt("peg-parent")
            .selected_text(peg_name(app, parent))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut parent, None, tl!("None"));
                for (pid, pname, _) in &pegs {
                    if *pid != id && !tooncraft_doc::peg::would_loop(&app.engine.project.pegs, id, *pid) {
                        ui.selectable_value(&mut parent, Some(*pid), pname);
                    }
                }
            })
            .response
            .labelled_by(l.id);
        if parent != peg.parent {
            app.run(Command::SetPegParent { peg: id, parent });
        }
        ui.end_row();
        let (mut px, mut py) = peg.pivot;
        let l = ui.label(tl!("Pivot X"));
        let cx = ui.add(egui::DragValue::new(&mut px).speed(1.0).max_decimals(1)).labelled_by(l.id).changed();
        ui.end_row();
        let l = ui.label(tl!("Pivot Y"));
        let cy = ui.add(egui::DragValue::new(&mut py).speed(1.0).max_decimals(1)).labelled_by(l.id).changed();
        ui.end_row();
        if cx || cy {
            app.run(Command::SetPegPivot { peg: id, x: px, y: py });
        }
    });
    ui.separator();
    let frame = app.frame;
    let here = peg.has_key(frame);
    ui.label(if here { tlf!("Key at frame {n}", n = frame + 1) } else { tlf!("Frame {n} (between keys)", n = frame + 1) });
    let mut k = peg.at(frame);
    k.frame = frame;
    let mut changed = false;
    egui::Grid::new("peg-key").num_columns(2).spacing(vec2(8.0, 5.0)).show(ui, |ui| {
        for (label, v, speed, suffix) in [
            (tl!("Move X"), &mut k.x, 1.0, ""),
            (tl!("Move Y"), &mut k.y, 1.0, ""),
            (tl!("Rotation"), &mut k.angle, 0.5, "°"),
            (tl!("Scale X"), &mut k.scale_x, 0.01, ""),
            (tl!("Scale Y"), &mut k.scale_y, 0.01, ""),
            (tl!("Skew"), &mut k.skew, 0.5, "°"),
        ] {
            let l = ui.label(label);
            changed |= ui.add(egui::DragValue::new(v).speed(speed).suffix(suffix).max_decimals(2)).labelled_by(l.id).changed();
            ui.end_row();
        }
        let l = ui.label(tl!("Ease to next key"));
        let mut ease = k.ease;
        egui::ComboBox::from_id_salt("peg-ease")
            .selected_text(ease_label(ease))
            .show_ui(ui, |ui| {
                for e in Ease::PRESETS {
                    ui.selectable_value(&mut ease, e, ease_label(e));
                }
                let curve = match ease {
                    Ease::Curve { .. } => ease,
                    _ => Ease::Curve { x1: 0.3, y1: 0.0, x2: 0.3, y2: 1.0 },
                };
                ui.selectable_value(&mut ease, curve, ease_label(curve));
            })
            .response
            .labelled_by(l.id);
        if ease != k.ease {
            k.ease = ease;
            changed = true;
        }
        ui.end_row();
        if let Ease::Curve { mut x1, mut y1, mut x2, mut y2 } = k.ease {
            let mut c = false;
            for (label, v) in
                [(tl!("Handle 1 time"), &mut x1), (tl!("Handle 1 value"), &mut y1), (tl!("Handle 2 time"), &mut x2), (tl!("Handle 2 value"), &mut y2)]
            {
                let l = ui.label(label);
                c |= ui.add(egui::DragValue::new(v).speed(0.01).max_decimals(2)).labelled_by(l.id).changed();
                ui.end_row();
            }
            if c {
                k.ease = Ease::Curve { x1, y1, x2, y2 };
                changed = true;
            }
        }
    });
    if let Some((x1, y1, x2, y2)) = k.ease.handles() {
        ease_graph(ui, (x1, y1, x2, y2));
    }
    if changed {
        app.run(key_command(id, k));
    }
    ui.horizontal(|ui| {
        if ui.button(tl!("Set Key")).clicked() {
            app.run(key_command(id, k));
        }
        if ui.add_enabled(here, egui::Button::new(tl!("Remove Key"))).clicked() {
            app.run(Command::RemovePegKey { peg: id, frame });
        }
    });
    let keys: Vec<u32> = peg.keys.iter().map(|k| k.frame).collect();
    egui::ScrollArea::vertical().id_salt("peg-keys").max_height(160.0).show(ui, |ui| {
        for f in keys {
            if ui.selectable_label(f == frame, tlf!("Key at frame {n}", n = f + 1)).clicked() {
                app.frame = f;
            }
        }
    });
}

/// The pose library: save the selected peg and the pegs below it as they are on this frame, and
/// put a saved pose back on the current frame (each one undo step).
fn poses(app: &mut ToonApp, ui: &mut egui::Ui) {
    ui.separator();
    ui.label(egui::RichText::new(tl!("Poses")).strong());
    let count = app.engine.project.poses.len();
    if app.peg_ui.pose.is_some_and(|i| i >= count) {
        app.peg_ui.pose = count.checked_sub(1);
    }
    ui.horizontal(|ui| {
        let l = ui.label(tl!("Pose name"));
        ui.add(egui::TextEdit::singleline(&mut app.peg_ui.pose_name).desired_width(140.0)).labelled_by(l.id);
    });
    let selected = app.peg_ui.selected;
    ui.horizontal(|ui| {
        let save = ui
            .add_enabled(selected.is_some(), egui::Button::new(tl!("Save Pose")))
            .on_hover_text(tl!("Keep the selected peg and every peg below it as they are on this frame"));
        if save.clicked()
            && let Some(peg) = selected
        {
            let typed = app.peg_ui.pose_name.trim().to_owned();
            let name = if typed.is_empty() { tlf!("Pose {n}", n = count + 1) } else { typed };
            if app.run(Command::SavePose { peg, frame: app.frame, name: name.clone() }) {
                app.peg_ui.pose = Some(app.engine.project.poses.len().saturating_sub(1));
                app.peg_ui.pose_name.clear();
                app.set_status(tlf!("Pose “{name}” saved", name = name));
            }
        }
    });
    if count == 0 {
        ui.weak(tl!("No poses yet: pose the pegs, then Save Pose"));
        return;
    }
    let rows: Vec<(usize, String, usize)> = app.engine.project.poses.iter().enumerate().map(|(i, p)| (i, p.name.clone(), p.keys.len())).collect();
    let mut apply = None;
    egui::ScrollArea::vertical().id_salt("poses").max_height(100.0).show(ui, |ui| {
        for (i, name, n) in rows {
            let r = ui.selectable_label(app.peg_ui.pose == Some(i), tlf!("{name} · {n} pegs", name = name, n = n));
            if r.clicked() {
                app.peg_ui.pose = Some(i);
            }
            if r.double_clicked() {
                apply = Some(i);
            }
        }
    });
    let picked = app.peg_ui.pose;
    ui.horizontal(|ui| {
        if ui.add_enabled(picked.is_some(), egui::Button::new(tl!("Apply Pose"))).on_hover_text(tl!("Key the pose's pegs on the current frame")).clicked() {
            apply = picked;
        }
        let typed = app.peg_ui.pose_name.trim().to_owned();
        if ui
            .add_enabled(picked.is_some() && !typed.is_empty(), egui::Button::new(tl!("Rename Pose")))
            .on_hover_text(tl!("Give the picked pose the name typed above"))
            .clicked()
            && let Some(index) = picked
            && app.run(Command::RenamePose { index, name: typed })
        {
            app.peg_ui.pose_name.clear();
        }
        if ui.add_enabled(picked.is_some(), egui::Button::new(tl!("Delete Pose"))).clicked()
            && let Some(index) = picked
        {
            app.run(Command::RemovePose { index });
        }
    });
    if let Some(index) = apply {
        let frame = app.frame;
        if app.run(Command::ApplyPose { index, frame }) {
            let name = app.engine.project.poses.get(index).map(|p| p.name.clone()).unwrap_or_default();
            app.set_status(tlf!("Pose “{name}” on frame {frame}", name = name, frame = frame + 1));
        }
    }
}

/// Master controllers: each a slider that drives the rig between poses. Moving a slider keys the
/// blend of its stops on this frame (one undo step); a stop is a pose from the list above put at a
/// place on the slider.
fn controllers(app: &mut ToonApp, ui: &mut egui::Ui) {
    ui.separator();
    ui.label(egui::RichText::new(tl!("Controllers")).strong());
    let count = app.engine.project.controllers.len();
    if app.peg_ui.controller.is_some_and(|i| i >= count) {
        app.peg_ui.controller = count.checked_sub(1);
    }
    if ui.button(tl!("Add Controller")).on_hover_text(tl!("A slider that drives the rig between poses")).clicked() {
        let name = tlf!("Controller {n}", n = count + 1);
        if app.run(Command::AddController { name }) {
            app.peg_ui.controller = Some(count);
        }
    }
    if count == 0 {
        ui.weak(tl!("No controllers yet: save poses, add a controller, then give it stops"));
        return;
    }
    let frame = app.frame;
    let rows: Vec<(usize, String, f32, usize)> =
        app.engine.project.controllers.iter().enumerate().map(|(i, c)| (i, c.name.clone(), c.value_at(frame), c.stops.len())).collect();
    for (i, name, value, stops) in rows {
        ui.horizontal(|ui| {
            let pick = ui.selectable_label(app.peg_ui.controller == Some(i), &name);
            if pick.clicked() {
                app.peg_ui.controller = Some(i);
            }
            let mut v = value;
            let r = ui.add_enabled(stops > 0, egui::Slider::new(&mut v, 0.0..=1.0).fixed_decimals(2)).labelled_by(pick.id);
            // a drag keys once, when it ends; keys and typed values key each change
            let done = r.drag_stopped() || (r.changed() && !r.dragged());
            if done && (v - value).abs() > 1e-4 {
                app.peg_ui.controller = Some(i);
                app.run(Command::SetControllerValue { index: i, frame, value: v });
            }
        });
    }
    let Some(index) = app.peg_ui.controller else { return };
    let Some(c) = app.engine.project.controllers.get(index).cloned() else { return };
    let names: Vec<String> = c.stops.iter().map(|s| tlf!("{at} · {name}", at = format!("{:.2}", s.at), name = s.pose.name)).collect();
    if names.is_empty() {
        ui.weak(tl!("No stops: pick a pose above, choose where on the slider, then Add Stop"));
    }
    for (k, label) in names.into_iter().enumerate() {
        ui.horizontal(|ui| {
            ui.label(label);
            if ui.small_button(tlf!("Remove Stop {n}", n = k + 1)).clicked() {
                app.run(Command::RemoveControllerStop { index, stop: k });
            }
        });
    }
    ui.horizontal(|ui| {
        let l = ui.label(tl!("Stop at"));
        ui.add(egui::DragValue::new(&mut app.peg_ui.stop_at).range(0.0..=1.0).speed(0.01).fixed_decimals(2)).labelled_by(l.id);
        let picked = app.peg_ui.pose;
        if ui
            .add_enabled(picked.is_some(), egui::Button::new(tl!("Add Stop")))
            .on_hover_text(tl!("Put the picked pose on the controller's slider at this value"))
            .clicked()
            && let Some(pose) = picked
        {
            let at = app.peg_ui.stop_at;
            app.run(Command::SetControllerStop { index, at, pose });
        }
    });
    ui.horizontal(|ui| {
        let l = ui.label(tl!("Controller name"));
        let mut name = c.name.clone();
        let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(140.0)).labelled_by(l.id);
        if r.lost_focus() && name.trim() != c.name && !name.trim().is_empty() {
            app.run(Command::RenameController { index, name });
        }
        if ui.button(tl!("Delete Controller")).clicked() {
            app.run(Command::RemoveController { index });
        }
    });
    let frame = app.frame;
    ui.horizontal(|ui| {
        let keyed = c.keys.iter().any(|k| k.0 == frame);
        if ui
            .add_enabled(keyed, egui::Button::new(tl!("Remove Value Here")))
            .on_hover_text(tl!("Take the controller's value off this frame, with the keys it made"))
            .clicked()
        {
            app.run(Command::RemoveControllerKey { index, frame });
        }
    });
}

/// The current layer's peg and multiplane depth.
fn layer_peg(app: &mut ToonApp, ui: &mut egui::Ui) {
    let li = app.layer;
    let Some(layer) = app.engine.project.layers.get(li).cloned() else { return };
    egui::Grid::new("layer-peg").num_columns(2).spacing(vec2(8.0, 5.0)).show(ui, |ui| {
        let l = ui.label(tlf!("“{layer}” hangs from", layer = layer.name));
        let mut peg = layer.peg;
        let pegs: Vec<(PegId, String)> = app.engine.project.pegs.iter().map(|p| (p.id, p.name.clone())).collect();
        egui::ComboBox::from_id_salt("layer-peg-combo")
            .selected_text(peg_name(app, peg))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut peg, None, tl!("None"));
                for (id, name) in &pegs {
                    ui.selectable_value(&mut peg, Some(*id), name);
                }
            })
            .response
            .labelled_by(l.id);
        if peg != layer.peg {
            app.run(Command::SetLayerPeg { layer: li, peg });
        }
        ui.end_row();
        let l = ui.label(tl!("Depth"));
        let mut depth = layer.depth;
        let resp = ui
            .add(egui::DragValue::new(&mut depth).speed(0.01).range(tooncraft_doc::camera::MIN_DEPTH..=tooncraft_doc::camera::MAX_DEPTH).max_decimals(2))
            .labelled_by(l.id)
            .on_hover_text(tl!("Distance from the drawing plane for the camera: above 0 is further away, below 0 nearer"));
        if resp.changed() {
            app.run(Command::SetLayerDepth { layer: li, depth });
        }
        ui.end_row();
    });
}

/// A small picture of the ease curve.
fn ease_graph(ui: &mut egui::Ui, h: (f32, f32, f32, f32)) {
    let (rect, resp) = ui.allocate_exact_size(vec2(120.0, 60.0), egui::Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, tl!("Ease curve")));
    let pal = ui.visuals().clone();
    ui.painter().rect_stroke(rect, 2.0, Stroke::new(1.0, pal.weak_text_color()), egui::StrokeKind::Inside);
    let e = Ease::Curve { x1: h.0, y1: h.1, x2: h.2, y2: h.3 };
    let pts: Vec<Pos2> = (0..=32)
        .map(|i| {
            let t = i as f32 / 32.0;
            let v = e.apply(t);
            egui::pos2(rect.left() + t * rect.width(), rect.bottom() - v.clamp(-0.5, 1.5) * rect.height() * 0.8 - rect.height() * 0.1)
        })
        .collect();
    ui.painter().add(egui::Shape::line(pts, Stroke::new(1.5, pal.selection.stroke.color)));
}

/// Camera shakes, under the camera keys.
pub fn shakes(app: &mut ToonApp, ui: &mut egui::Ui) {
    let frame = app.frame;
    let camera = crate::camera_path::edited_index(app);
    let list = crate::camera_path::edited(app).shakes.clone();
    let mut remove = None;
    for (i, s) in list.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.label(tlf!("Frames {a}–{b}, {px} px", a = s.from + 1, b = s.to + 1, px = s.amplitude.round()));
            if ui.button(tl!("Remove")).on_hover_text(tl!("Remove this shake")).clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(index) = remove {
        app.run(Command::RemoveCameraShake { index, camera });
    }
    if ui.button(tl!("Add Shake Here")).on_hover_text(tl!("Shake the camera for 12 frames from the current frame")).clicked() {
        let last = app.engine.project.length().saturating_sub(1);
        let shake = Shake { from: frame, to: (frame + 11).min(last), amplitude: 12.0, rotation: 1.0, frequency: 0.4, fade: 3, seed: frame };
        app.run(Command::AddCameraShake { shake, camera });
    }
}

/// The selected peg's motion path on the canvas: a line through the pivot's positions, a dot per
/// frame, a square per key and a cross at the current frame. `screen` maps canvas pixels to the
/// screen.
pub fn draw_path(app: &ToonApp, painter: &egui::Painter, screen: impl Fn(f32, f32) -> Pos2, accent: Color32) {
    if !app.peg_ui.show_path || app.playback.playing {
        return;
    }
    let Some(id) = app.peg_ui.selected else { return };
    let p = &app.engine.project;
    let Some(peg) = p.peg(id) else { return };
    let len = p.length();
    let (from, to) = (app.frame.saturating_sub(500), (app.frame + 500).min(len.saturating_sub(1)));
    let path = p.motion_path(id, from, to);
    if path.len() < 2 {
        return;
    }
    let pts: Vec<Pos2> = path.iter().map(|(x, y)| screen(*x, *y)).collect();
    painter.add(egui::Shape::line(pts.clone(), Stroke::new(1.5, accent.gamma_multiply(0.8))));
    for (i, pt) in pts.iter().enumerate() {
        let f = from + i as u32;
        if peg.has_key(f) {
            painter.rect_filled(egui::Rect::from_center_size(*pt, vec2(7.0, 7.0)), 1.0, accent);
        } else {
            painter.circle_filled(*pt, 1.8, accent.gamma_multiply(0.7));
        }
        if f == app.frame {
            painter.line_segment([*pt - vec2(7.0, 0.0), *pt + vec2(7.0, 0.0)], Stroke::new(1.5, accent));
            painter.line_segment([*pt - vec2(0.0, 7.0), *pt + vec2(0.0, 7.0)], Stroke::new(1.5, accent));
        }
    }
}

/// Motion tracking: follow a point of the current layer's pictures (footage) and key a peg
/// with its move, so drawings hung from the peg follow it (or, stabilising, hold it still).
fn track_section(app: &mut ToonApp, ui: &mut egui::Ui) {
    use tooncraft_engine::track::{MAX_PATCH, MAX_SEARCH};
    ui.label(tl!("Track a Point"));
    let (w, h) = (app.engine.project.width() as f32, app.engine.project.height() as f32);
    let last = app.engine.project.length().saturating_sub(1);
    let (mut x, mut y) = app.peg_ui.track_point.unwrap_or((w * 0.5, h * 0.5));
    let mut to = app.peg_ui.track_to.unwrap_or(last).clamp(app.frame.min(last), last) + 1;
    let o = &mut app.peg_ui.track_options;
    egui::Grid::new("track-grid").num_columns(2).spacing(egui::vec2(8.0, 4.0)).show(ui, |ui| {
        let l = ui.label(tl!("Point X"));
        ui.add(egui::DragValue::new(&mut x).range(0.0..=w - 1.0).speed(0.5)).labelled_by(l.id);
        ui.end_row();
        let l = ui.label(tl!("Point Y"));
        ui.add(egui::DragValue::new(&mut y).range(0.0..=h - 1.0).speed(0.5)).labelled_by(l.id);
        ui.end_row();
        let l = ui.label(tl!("Track to frame"));
        ui.add(egui::DragValue::new(&mut to).range(1..=last + 1)).labelled_by(l.id);
        ui.end_row();
        let l = ui.label(tl!("Patch size (px)"));
        ui.add(egui::DragValue::new(&mut o.patch).range(2..=MAX_PATCH))
            .labelled_by(l.id)
            .on_hover_text(tl!("Half the side of the square of picture that is followed"));
        ui.end_row();
        let l = ui.label(tl!("Search reach (px)"));
        ui.add(egui::DragValue::new(&mut o.search).range(1..=MAX_SEARCH))
            .labelled_by(l.id)
            .on_hover_text(tl!("How far from where it is expected the point is looked for each frame: raise it for fast moves"));
        ui.end_row();
        let l = ui.label(tl!("Confidence"));
        ui.add(egui::DragValue::new(&mut o.confidence).range(0.0..=1.0).speed(0.01))
            .labelled_by(l.id)
            .on_hover_text(tl!("How alike the patch must stay; below it the point counts as lost"));
        ui.end_row();
    });
    app.peg_ui.track_point = Some((x, y));
    app.peg_ui.track_to = Some(to.saturating_sub(1));
    ui.checkbox(&mut app.peg_ui.track_options.stabilise, tl!("Stabilise (key the opposite move)"))
        .on_hover_text(tl!("Hang the footage from the peg to hold the tracked point still"));
    ui.horizontal(|ui| {
        let label = if app.peg_ui.track_pick { tl!("Click the Point on the Canvas…") } else { tl!("Pick Point on Canvas") };
        if ui
            .selectable_label(app.peg_ui.track_pick, label)
            .on_hover_text(tl!("The next click on the canvas sets the point to track (Escape cancels)"))
            .clicked()
        {
            app.peg_ui.track_pick = !app.peg_ui.track_pick;
        }
        let can = app.frame < to.saturating_sub(1);
        if ui
            .add_enabled(can, egui::Button::new(tl!("Track Point")))
            .on_hover_text(tl!("Follow the point through the current layer from this frame and key a new peg with its move"))
            .on_disabled_hover_text(tl!("Go to the first frame to track from, before the last one"))
            .clicked()
        {
            track_point(app);
        }
    });
}

/// `peg.track_point`: track the Pegs panel's point from the current frame onto a new peg.
pub fn track_point(app: &mut ToonApp) {
    let last = app.engine.project.length().saturating_sub(1);
    let (w, h) = (app.engine.project.width() as f32, app.engine.project.height() as f32);
    let (x, y) = app.peg_ui.track_point.unwrap_or((w * 0.5, h * 0.5));
    let (from, to) = (app.frame, app.peg_ui.track_to.unwrap_or(last).min(last));
    if from >= to {
        app.set_status(tl!("Go to the first frame to track from, before the last one"));
        return;
    }
    let before = app.engine.project.pegs.len();
    let cmd = Command::TrackPoint { layer: app.layer, from, to, x, y, options: app.peg_ui.track_options, peg: None, name: tl!("Track").to_string() };
    if app.run(cmd) && app.engine.project.pegs.len() > before {
        let peg = app.engine.project.pegs.last().map(|p| (p.id, p.keys.len()));
        if let Some((id, n)) = peg {
            app.peg_ui.selected = Some(id);
            let wanted = (to - from + 1) as usize;
            app.set_status(if n < wanted {
                tlf!("Tracked {n} frames; the point was lost at frame {f}", n = n, f = from as usize + n + 1)
            } else {
                tlf!("Tracked {n} frames onto a new peg", n = n)
            });
        }
    }
}

/// `peg.pick_track_point`: the next canvas click sets the point to track.
pub fn pick_track_point(app: &mut ToonApp) {
    app.peg_ui.track_pick = true;
    app.workspace.raise(crate::dock::Pane::Pegs);
    app.set_status(tl!("Click the point to track on the canvas (Escape cancels)"));
}
