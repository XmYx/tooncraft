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
                // the shot menu acts on the edited shot: right-click edits the shot first
                if (r.clicked() || r.secondary_clicked()) && !s.current {
                    go = Some(s.id);
                }
                // every row has the menu; a right-click on another shot edits it first (above), so
                // the menu's commands act on the shot it was opened on
                crate::context_menus::attach(ui, &r, if s.current { "shot" } else { "" }, |ui| {
                    crate::menus::context(ui, app, MENU);
                });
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
        // the list's actions as glyphs, on the shot being edited
        use crate::icons::{Icon, IconButton};
        if ui.add(IconButton::new(Icon::Add, tl!("New Shot"))).on_hover_text(tl!("After this one, with the same canvas and frame rate")).clicked() {
            new_shot(app);
        }
        if ui.add(IconButton::new(Icon::Duplicate, tl!("Duplicate Shot"))).on_hover_text(tl!("A copy of this shot right after it")).clicked() {
            duplicate_shot(app);
        }
        let first = (at == 0).then(|| tl!("It is the first shot").to_string());
        if ui.add(IconButton::new(Icon::MoveUp, tl!("Move Shot Up")).disabled(first)).clicked() {
            app.run(Command::MoveShot { shot: current, to: at - 1 });
        }
        let last = (at + 1 >= list.len()).then(|| tl!("It is the last shot").to_string());
        if ui.add(IconButton::new(Icon::MoveDown, tl!("Move Shot Down")).disabled(last)).clicked() {
            app.run(Command::MoveShot { shot: current, to: at + 1 });
        }
        let other = list.get(at + 1).or_else(|| at.checked_sub(1).and_then(|i| list.get(i))).map(|s| s.id);
        let only = other.is_none().then(|| tl!("A project keeps at least one shot").to_string());
        if ui.add(IconButton::new(Icon::Delete, tl!("Remove Shot")).disabled(only)).on_hover_text(tl!("Edits the next one; Undo brings it back")).clicked()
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
/// Where the edited shot sits in the list, and the list's length.
fn place(app: &ToonApp) -> (usize, usize) {
    let list = app.engine.project.shot_list();
    (list.iter().position(|s| s.current).unwrap_or(0), list.len())
}

/// `shot.new`: a new shot after the edited one, then edit it.
pub fn new_shot(app: &mut ToonApp) {
    let (at, n) = place(app);
    let length = app.engine.project.length();
    if app.run(Command::AddShot { name: tlf!("Shot {n}", n = n + 1), length, at: Some(at + 1) })
        && let Some(id) = app.engine.project.shot_list().get(at + 1).map(|s| s.id)
    {
        switch(app, id);
    }
}

/// `shot.duplicate`: a copy of the edited shot right after it.
pub fn duplicate_shot(app: &mut ToonApp) {
    let (shot, name) = (app.engine.project.shot_id, tlf!("{name} copy", name = app.engine.project.name.clone()));
    app.run(Command::DuplicateShot { shot, name });
}

/// `shot.next` / `shot.previous`: edit the neighbouring shot.
pub fn step(app: &mut ToonApp, by: i64) {
    let (at, _) = place(app);
    let list = app.engine.project.shot_list();
    if let Some(s) = usize::try_from(at as i64 + by).ok().and_then(|i| list.get(i)) {
        switch(app, s.id);
    }
}

/// `shot.move_up` / `shot.move_down`.
pub fn move_shot(app: &mut ToonApp, by: i64) {
    let (at, n) = place(app);
    let to = at as i64 + by;
    if to >= 0 && (to as usize) < n {
        let shot = app.engine.project.shot_id;
        app.run(Command::MoveShot { shot, to: to as usize });
    }
}

/// `shot.remove`: edit the next shot (or the one before) and remove this one.
pub fn remove_shot(app: &mut ToonApp) {
    let (at, _) = place(app);
    let list = app.engine.project.shot_list();
    let current = app.engine.project.shot_id;
    let other = list.get(at + 1).or_else(|| at.checked_sub(1).and_then(|i| list.get(i))).map(|s| s.id);
    if let Some(next) = other
        && switch(app, next)
    {
        app.run(Command::RemoveShot { shot: current });
    }
}

pub fn has_next(app: &ToonApp) -> Result<(), String> {
    let (at, n) = place(app);
    if at + 1 < n { Ok(()) } else { Err(tl!("This is the last shot").to_string()) }
}
pub fn has_previous(app: &ToonApp) -> Result<(), String> {
    if place(app).0 > 0 { Ok(()) } else { Err(tl!("This is the first shot").to_string()) }
}
pub fn has_others(app: &ToonApp) -> Result<(), String> {
    if place(app).1 > 1 { Ok(()) } else { Err(tl!("A project keeps at least one shot").to_string()) }
}

/// The right-click menu on a shot of the list (and the Scene menu's shot part).
pub const MENU: &[&str] = &[
    "shot.new",
    "shot.duplicate",
    crate::menus::SEP,
    "shot.previous",
    "shot.next",
    crate::menus::SEP,
    "shot.nest_next",
    "shot.sequence_start_here",
    "shot.sequence_loop",
    crate::menus::SEP,
    "shot.move_up",
    "shot.move_down",
    crate::menus::SEP,
    "shot.remove",
];

/// `shot.nest_next`: the shot after the edited one (or the one before) as a new layer here, from
/// the current frame.
pub fn nest_next(app: &mut ToonApp) {
    let (at, _) = place(app);
    let list = app.engine.project.shot_list();
    let Some(shot) = list.get(at + 1).or_else(|| at.checked_sub(1).and_then(|i| list.get(i))).map(|s| s.id) else { return };
    let start = app.frame;
    if app.run(Command::NestShot { shot, start, looped: false }) {
        app.layer = app.engine.project.layers.len().saturating_sub(1);
    }
}

/// The current layer's nested sequence, if it shows another shot.
fn current_sequence(app: &ToonApp) -> Option<tooncraft_doc::shots::Sequence> {
    app.engine.project.layers.get(app.layer).and_then(|l| l.sequence)
}

/// `shot.sequence_start_here`: the current nested-shot layer starts at the current frame.
pub fn sequence_start_here(app: &mut ToonApp) {
    if let Some(s) = current_sequence(app) {
        let (layer, start) = (app.layer, app.frame);
        app.run(Command::SetLayerSequence { layer, sequence: Some(tooncraft_doc::shots::Sequence { start, ..s }) });
    }
}

/// `shot.sequence_loop`: loop the current nested-shot layer, or not.
pub fn sequence_loop(app: &mut ToonApp) {
    if let Some(s) = current_sequence(app) {
        let layer = app.layer;
        app.run(Command::SetLayerSequence { layer, sequence: Some(tooncraft_doc::shots::Sequence { looped: !s.looped, ..s }) });
    }
}

pub fn is_nested_layer(app: &ToonApp) -> Result<(), String> {
    if current_sequence(app).is_some() { Ok(()) } else { Err(tl!("The current layer does not show another shot").to_string()) }
}
pub fn is_looped(app: &ToonApp) -> bool {
    current_sequence(app).is_some_and(|s| s.looped)
}
