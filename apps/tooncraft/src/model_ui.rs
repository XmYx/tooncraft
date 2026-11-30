//! 3D reference layers in the app: the Layer menu's Add Posable Figure and Add 3D Model…, and
//! the Layers panel's 3D Reference section for the current model layer (look, placement at the
//! current frame, and the figure's joints). Every change is an engine command, one undo step.

use egui::vec2;
use tooncraft_doc::model3d::{Joint, ModelLook, ModelSource};
use tooncraft_engine::Command;

use crate::app::ToonApp;

/// Menu command: add the posable figure (`layer.add_figure`) or a model file (`layer.add_model`)
/// above the current layer.
pub fn run(app: &mut ToonApp, _: &egui::Context, id: &'static str) {
    let at = (app.layer + 1).min(app.engine.project.layers.len());
    match id {
        "layer.add_figure" => {
            if app.run(Command::AddModelLayer { name: tl!("Figure").to_owned(), path: None, index: Some(at) }) {
                app.layer = at;
                app.workspace.raise(crate::dock::Pane::Layers);
            }
        }
        _ => {
            let exts = tooncraft_interop::model::MODEL_EXTENSIONS;
            if let Some(f) = rfd::FileDialog::new().add_filter(tl!("3D models"), &exts).pick_file() {
                add_file(app, &f);
            }
        }
    }
}

/// Add the model file at `path` above the current layer, named after the file.
pub fn add_file(app: &mut ToonApp, path: &std::path::Path) {
    let at = (app.layer + 1).min(app.engine.project.layers.len());
    let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Model").chars().take(100).collect();
    if app.run(Command::AddModelLayer { name, path: Some(path.display().to_string()), index: Some(at) }) {
        app.layer = at;
        app.workspace.raise(crate::dock::Pane::Layers);
    }
}

fn look_name(l: ModelLook) -> &'static str {
    match l {
        ModelLook::Shaded => tl!("Shaded"),
        ModelLook::Lines => tl!("Lines"),
        ModelLook::Silhouette => tl!("Silhouette"),
    }
}

/// A joint's name, as the panel shows it.
pub fn joint_name(j: Joint) -> &'static str {
    use Joint::*;
    match j {
        Hips => tl!("Hips"),
        Waist => tl!("Waist"),
        Chest => tl!("Chest"),
        Neck => tl!("Neck"),
        Head => tl!("Head"),
        LeftShoulder => tl!("Left shoulder"),
        LeftElbow => tl!("Left elbow"),
        LeftWrist => tl!("Left wrist"),
        RightShoulder => tl!("Right shoulder"),
        RightElbow => tl!("Right elbow"),
        RightWrist => tl!("Right wrist"),
        LeftHip => tl!("Left hip"),
        LeftKnee => tl!("Left knee"),
        LeftAnkle => tl!("Left ankle"),
        RightHip => tl!("Right hip"),
        RightKnee => tl!("Right knee"),
        RightAnkle => tl!("Right ankle"),
    }
}

/// The 3D Reference section of the Layers panel, for the current layer when it holds a model.
pub fn section(app: &mut ToonApp, ui: &mut egui::Ui) {
    let li = app.layer;
    let Some(model) = app.engine.project.layers.get(li).and_then(|l| l.model.clone()) else { return };
    let frame = app.frame;
    ui.separator();
    let figure = matches!(model.source, ModelSource::Figure);
    let kind = if figure { tl!("posable figure") } else { tl!("model") };
    ui.label(egui::RichText::new(tl!("3D Reference")).strong()).on_hover_text(tlf!("This layer shows a {kind}, drawn through the camera", kind = kind));
    // look and tint
    let mut look = model.look;
    ui.horizontal(|ui| {
        let l = ui.label(tl!("Look"));
        egui::ComboBox::from_id_salt("model-look")
            .selected_text(look_name(look))
            .show_ui(ui, |ui| {
                for v in [ModelLook::Shaded, ModelLook::Lines, ModelLook::Silhouette] {
                    ui.selectable_value(&mut look, v, look_name(v));
                }
            })
            .response
            .labelled_by(l.id);
        let mut tint = model.tint;
        let l = ui.label(tl!("Tint"));
        if ui.color_edit_button_srgb(&mut tint).labelled_by(l.id).changed() {
            app.run(Command::SetModelLook { layer: li, look: None, tint: Some(tint) });
        }
    });
    if look != model.look {
        app.run(Command::SetModelLook { layer: li, look: Some(look), tint: None });
    }
    // placement at this frame
    let here = model.keys.iter().any(|k| k.frame == frame);
    ui.label(if here { tlf!("Placed at frame {n}", n = frame + 1) } else { tlf!("Frame {n} (between keys)", n = frame + 1) });
    let mut k = model.key_at(frame);
    let mut changed = false;
    egui::Grid::new("model-place-grid").num_columns(4).spacing(vec2(8.0, 5.0)).show(ui, |ui| {
        // each field commits once, when its drag ends or it loses focus: one undo step an edit
        let mut field = |ui: &mut egui::Ui, label: &str, v: &mut f32, speed: f64, suffix: &str| {
            let l = ui.label(label);
            let id = ui.make_persistent_id(("model-place", label));
            let mut held = crate::panels::held_value(ui, id, *v);
            let r = ui.add(egui::DragValue::new(&mut held).speed(speed).suffix(suffix).max_decimals(2)).labelled_by(l.id);
            if let Some(nv) = crate::panels::held_commit(ui, id, &r, held, *v) {
                *v = nv;
                changed = true;
            }
        };
        field(ui, tl!("Model X"), &mut k.x, 1.0, "");
        field(ui, tl!("Model Y"), &mut k.y, 1.0, "");
        ui.end_row();
        field(ui, tl!("Model depth"), &mut k.depth, 0.02, "");
        field(ui, tl!("Model size"), &mut k.size, 1.0, " px");
        ui.end_row();
        field(ui, tl!("Model pan"), &mut k.pan, 0.5, "°");
        field(ui, tl!("Model tilt"), &mut k.tilt, 0.5, "°");
        ui.end_row();
        field(ui, tl!("Model roll"), &mut k.roll, 0.5, "°");
        ui.end_row();
    });
    if changed {
        app.run(Command::SetModelKey { layer: li, frame, x: k.x, y: k.y, depth: k.depth, pan: k.pan, tilt: k.tilt, roll: k.roll, size: k.size });
    }
    if ui.add_enabled(here && model.keys.len() > 1, egui::Button::new(tl!("Remove Model Key"))).clicked() {
        app.run(Command::RemoveModelKey { layer: li, frame });
    }
    if !figure {
        return;
    }
    // the figure's joints
    let id = ui.make_persistent_id("model-joint");
    let mut joint: Joint = ui.data_mut(|d| d.get_temp(id)).unwrap_or(Joint::RightShoulder);
    ui.horizontal(|ui| {
        let l = ui.label(tl!("Joint"));
        egui::ComboBox::from_id_salt("model-joint-pick")
            .selected_text(joint_name(joint))
            .height(400.0)
            .show_ui(ui, |ui| {
                for j in Joint::ALL {
                    ui.selectable_value(&mut joint, j, joint_name(j));
                }
            })
            .response
            .labelled_by(l.id);
    });
    ui.data_mut(|d| d.insert_temp(id, joint));
    let mut t = model.pose_at(frame).get(&joint).copied().unwrap_or_default();
    let mut posed = false;
    egui::Grid::new("model-joint-grid").num_columns(2).spacing(vec2(8.0, 5.0)).show(ui, |ui| {
        for (i, (label, tip)) in [
            (tl!("Bend"), tl!("Turn the joint forward and back")),
            (tl!("Twist"), tl!("Turn the limb about itself")),
            (tl!("Swing"), tl!("Turn the joint out to the side")),
        ]
        .into_iter()
        .enumerate()
        {
            let l = ui.label(label);
            if let Some(v) = t.get_mut(i) {
                let id = ui.make_persistent_id(("model-joint-turn", joint, i));
                let mut held = crate::panels::held_value(ui, id, *v);
                let r =
                    ui.add(egui::DragValue::new(&mut held).speed(0.5).range(-720.0..=720.0).suffix("°").max_decimals(1)).labelled_by(l.id).on_hover_text(tip);
                if let Some(nv) = crate::panels::held_commit(ui, id, &r, held, *v) {
                    *v = nv;
                    posed = true;
                }
            }
            ui.end_row();
        }
    });
    if posed {
        app.run(Command::SetModelJoint { layer: li, frame, joint, bend: t[0], twist: t[1], swing: t[2] });
    }
    let pose_here = model.poses.iter().any(|p| p.frame == frame);
    if ui.add_enabled(pose_here, egui::Button::new(tl!("Remove Pose Key"))).clicked() {
        app.run(Command::RemoveModelPose { layer: li, frame });
    }
}

/// Launch state `--figure`: a posed figure layer on top, waving, with the Layers panel in front.
pub fn demo(app: &mut ToonApp) {
    let at = app.engine.project.layers.len();
    if !app.run(Command::AddModelLayer { name: tl!("Figure").to_owned(), path: None, index: Some(at) }) {
        return;
    }
    let (w, h) = (app.engine.project.width() as f32, app.engine.project.height() as f32);
    app.run(Command::SetModelKey { layer: at, frame: 0, x: w * 0.62, y: h * 0.52, depth: 0.0, pan: 25.0, tilt: 0.0, roll: 0.0, size: h * 0.7 });
    for (joint, turn) in [
        (Joint::RightShoulder, [0.0, 0.0, -120.0]),
        (Joint::RightElbow, [0.0, 0.0, -40.0]),
        (Joint::LeftShoulder, [20.0, 0.0, 15.0]),
        (Joint::LeftHip, [-25.0, 0.0, 0.0]),
        (Joint::LeftKnee, [40.0, 0.0, 0.0]),
        (Joint::Head, [0.0, 15.0, 8.0]),
    ] {
        app.run(Command::SetModelJoint { layer: at, frame: 0, joint, bend: turn[0], twist: turn[1], swing: turn[2] });
    }
    app.layer = at;
    app.workspace.raise(crate::dock::Pane::Layers);
}
