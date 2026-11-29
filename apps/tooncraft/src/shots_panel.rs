//! The Shots panel: every shot of the project in order, the edited one marked. Click a shot to
//! edit it; the buttons add, copy, move and remove shots and the name field renames the edited
//! one. Every change is an engine command (one undo step); see `tooncraft_doc::shots`.

use egui::Ui;
use tooncraft_doc::shots::ShotId;
use tooncraft_engine::Command;

use crate::app::ToonApp;

/// The name field's id (tests type into it).
fn name_id() -> egui::Id {
    egui::Id::unique("tooncraft-shot-name")
}

/// Edit shot `id`: the frame and layer start at the top of it.
pub fn switch(app: &mut ToonApp, id: ShotId) -> bool {
    if id == app.engine.project.shot_id {
        return true;
    }
    if !app.run(Command::SwitchShot { shot: id }) {
        return false;
    }
    app.frame = 0;
    app.layer = app.layer.min(app.engine.project.layers.len().saturating_sub(1));
    app.set_status(tlf!("Editing shot “{name}”", name = app.engine.project.name.clone()));
    true
}

pub fn panel(app: &mut ToonApp, ui: &mut Ui) {
    let list = app.engine.project.shot_list();
    let current = app.engine.project.shot_id;
    let at = list.iter().position(|s| s.current).unwrap_or(0);
    ui.label(if list.len() == 1 { tl!("One shot in this project").to_string() } else { tlf!("{n} shots in this project", n = list.len()) });
    let mut go = None;
    let mut nest = None;
    egui::ScrollArea::vertical().id_salt("shots-list").max_height(ui.available_height() * 0.6).show(ui, |ui| {
        for (i, s) in list.iter().enumerate() {
            ui.horizontal(|ui| {
                let text = tlf!("{n}. {name} ({frames} frames)", n = i + 1, name = s.name.clone(), frames = s.length);
                let r = ui.selectable_label(s.current, text).on_hover_text(tl!("Edit this shot"));
                if r.clicked() && !s.current {
                    go = Some(s.id);
                }
                if !s.current
                    && ui
                        .small_button(tlf!("Nest {name} Here", name = s.name.clone()))
                        .on_hover_text(tl!("Show this shot as a layer of the edited shot, from the current frame"))
                        .clicked()
                {
                    nest = Some(s.id);
                }
            });
        }
    });
    if let Some(id) = go {
        switch(app, id);
        return;
    }
    if let Some(shot) = nest {
        let start = app.frame;
        if app.run(Command::NestShot { shot, start, looped: false }) {
            app.layer = app.engine.project.layers.len().saturating_sub(1);
        }
    }
    nested_layers(app, ui);
    ui.separator();
    // the edited shot's name, applied when the field is left or Enter is pressed
    let typed = ui.data_mut(|d| d.get_temp::<(ShotId, String)>(name_id()));
    let mut name = typed.filter(|(id, _)| *id == current).map(|(_, n)| n).unwrap_or_else(|| app.engine.project.name.clone());
    let edited = ui
        .horizontal(|ui| {
            let l = ui.label(tl!("Shot name"));
            ui.add(egui::TextEdit::singleline(&mut name).id(name_id()).desired_width(160.0)).labelled_by(l.id)
        })
        .inner;
    if edited.lost_focus() {
        if name.trim() != app.engine.project.name && !name.trim().is_empty() {
            app.run(Command::RenameShot { shot: current, name: name.clone() });
        }
        ui.data_mut(|d| d.remove::<(ShotId, String)>(name_id()));
    } else if edited.has_focus() {
        ui.data_mut(|d| d.insert_temp(name_id(), (current, name)));
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button(tl!("New Shot")).on_hover_text(tl!("A new shot after this one, with the same canvas and frame rate")).clicked() {
            let n = list.len() + 1;
            let length = app.engine.project.length();
            if app.run(Command::AddShot { name: tlf!("Shot {n}", n = n), length, at: Some(at + 1) })
                && let Some(id) = app.engine.project.shot_list().get(at + 1).map(|s| s.id)
            {
                switch(app, id);
            }
        }
        if ui.button(tl!("Duplicate Shot")).on_hover_text(tl!("A copy of this shot right after it")).clicked() {
            let name = tlf!("{name} copy", name = app.engine.project.name.clone());
            app.run(Command::DuplicateShot { shot: current, name });
        }
        if ui.add_enabled(at > 0, egui::Button::new(tl!("Move Shot Up"))).clicked() {
            app.run(Command::MoveShot { shot: current, to: at - 1 });
        }
        if ui.add_enabled(at + 1 < list.len(), egui::Button::new(tl!("Move Shot Down"))).clicked() {
            app.run(Command::MoveShot { shot: current, to: at + 1 });
        }
        let other = list.get(at + 1).or_else(|| at.checked_sub(1).and_then(|i| list.get(i))).map(|s| s.id);
        if ui
            .add_enabled(other.is_some(), egui::Button::new(tl!("Remove Shot")))
            .on_hover_text(tl!("Remove this shot and edit the next one (Undo brings it back)"))
            .on_disabled_hover_text(tl!("A project keeps at least one shot"))
            .clicked()
            && let Some(next) = other
            && switch(app, next)
        {
            app.run(Command::RemoveShot { shot: current });
        }
    });
}

/// The edited shot's nested-sequence layers: where each starts and whether it loops.
fn nested_layers(app: &mut ToonApp, ui: &mut Ui) {
    let nested: Vec<(usize, String, tooncraft_doc::shots::Sequence)> =
        app.engine.project.layers.iter().enumerate().filter_map(|(i, l)| l.sequence.map(|s| (i, l.name.clone(), s))).collect();
    if nested.is_empty() {
        return;
    }
    ui.separator();
    ui.label(tl!("Shots nested in this shot"));
    let last = app.engine.project.length().max(1);
    for (layer, name, s) in nested {
        ui.horizontal(|ui| {
            ui.label(name.clone());
            let mut start = s.start + 1;
            let l = ui.label(tl!("Starts at frame"));
            let r = ui.add(egui::DragValue::new(&mut start).range(1..=last)).labelled_by(l.id);
            let mut looped = s.looped;
            let c = ui.checkbox(&mut looped, tlf!("Loop {name}", name = name.clone()));
            let changed = (r.changed() && !r.dragged()) || r.drag_stopped() || c.changed();
            if changed && (start - 1 != s.start || looped != s.looped) {
                app.run(Command::SetLayerSequence { layer, sequence: Some(tooncraft_doc::shots::Sequence { start: start - 1, looped, ..s }) });
            }
        });
    }
}
