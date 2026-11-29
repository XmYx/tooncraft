//! Cut-out puppets in the Pegs panel: the drawing swaps of the selected peg's puppet (each part's
//! drawings, a click keys one from this frame on) and the rig library (rig templates kept in a
//! folder beside the user's settings, shared by every shot: save the selected peg's rig, put a
//! saved rig into this shot). Every change is one engine command.

use std::path::{Path, PathBuf};

use tooncraft_doc::{DrawingId, PegId, pose};
use tooncraft_engine::Command;

use crate::app::ToonApp;

/// Most entries of the rig folder looked at, and most templates listed.
const MAX_SCAN: usize = 5000;
const MAX_FILES: usize = 500;
/// Most drawings shown per part.
const MAX_PART_DRAWINGS: usize = 24;

/// The rig library's state that is not part of the shot.
#[derive(Clone, Debug, Default)]
pub struct RigLibrary {
    /// The folder (`None`: the default beside the settings; tests point it elsewhere).
    pub dir: Option<PathBuf>,
    pub files: Vec<PathBuf>,
    pub chosen: Option<usize>,
    pub scanned: bool,
}

/// The folder of the user's rig templates, beside their other settings.
fn default_dir() -> Option<PathBuf> {
    crate::keys::overrides_path().and_then(|p| p.parent().map(|d| d.join("rigs")))
}

fn folder(app: &ToonApp) -> Option<PathBuf> {
    app.rigs.dir.clone().or_else(default_dir)
}

/// The rig templates in `dir`, sorted by name, bounded.
fn scan(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<PathBuf> = rd
        .take(MAX_SCAN)
        .filter_map(|e| e.ok())
        // a link could point anywhere: only plain files in the folder are listed
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == tooncraft_engine::rig::EXTENSION))
        .collect();
    files.sort();
    files.truncate(MAX_FILES);
    files
}

/// A free file name for `name` in `dir`: `<name>.toonrig`, else `<name> 2…`.
fn free_path(dir: &Path, name: &str) -> PathBuf {
    let stem = tooncraft_engine::library::clean_category(name);
    let ext = tooncraft_engine::rig::EXTENSION;
    (1..1000)
        .map(|n| if n == 1 { dir.join(format!("{stem}.{ext}")) } else { dir.join(format!("{stem} {n}.{ext}")) })
        .find(|p| std::fs::symlink_metadata(p).is_err())
        .unwrap_or_else(|| dir.join(format!("{stem} {}.{ext}", std::process::id())))
}

/// The puppet's parts: the layers hanging from `root` or a peg below it, with their drawings.
fn parts(app: &ToonApp, root: PegId) -> Vec<(usize, String, Vec<DrawingId>)> {
    let p = &app.engine.project;
    let pegs = pose::below(&p.pegs, root);
    (0..p.layers.len())
        .filter_map(|li| {
            let l = p.layers.get(li)?;
            l.peg.filter(|g| pegs.contains(g))?;
            let mut ds = crate::context_menus::exposed_drawings(app, li);
            ds.truncate(MAX_PART_DRAWINGS);
            Some((li, l.name.clone(), ds))
        })
        .collect()
}

/// Drawing swaps: each part of the selected peg's puppet with its drawings; a click keys that
/// drawing on this frame, held until the part's next drawing.
pub fn swaps(app: &mut ToonApp, ui: &mut egui::Ui) {
    let Some(root) = app.peg_ui.selected else { return };
    let parts = parts(app, root);
    ui.separator();
    ui.label(egui::RichText::new(tl!("Drawing Swaps")).strong());
    if parts.is_empty() {
        ui.weak(tl!("No layers hang from this peg or the pegs below it"));
        return;
    }
    let frame = app.frame;
    let mut chosen: Option<(usize, DrawingId)> = None;
    for (li, name, drawings) in parts {
        let current = app.engine.project.drawing_at(li, frame);
        ui.label(&name);
        ui.horizontal_wrapped(|ui| {
            for d in drawings {
                let label = tlf!("{part}: {drawing}", part = name, drawing = crate::context_menus::drawing_label(app, d));
                let on = current == Some(d);
                let resp = match app.thumbs.get(&d).filter(|_| app.thumbnails) {
                    Some((_, t)) => ui.add(egui::Button::image(egui::Image::new(t).fit_to_exact_size(egui::vec2(44.0, 32.0))).selected(on)),
                    None => ui.add(egui::Button::new(format!("{}", d.0)).min_size(egui::vec2(32.0, 24.0)).selected(on)),
                };
                let resp = resp.on_hover_text(&label);
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, label.clone()));
                if resp.clicked() {
                    chosen = Some((li, d));
                }
            }
        });
    }
    if let Some((layer, drawing)) = chosen
        && app.run(Command::SwapFromHere { layer, frame, drawing })
    {
        app.set_status(tlf!("Drawing {id} from frame {frame}", id = drawing.0, frame = frame + 1));
    }
}

/// Whether Save Rig Template can run: a peg is selected.
pub fn can_save(app: &ToonApp) -> Result<(), String> {
    match app.peg_ui.selected.filter(|p| app.engine.project.peg(*p).is_some()) {
        Some(_) => Ok(()),
        None => Err(tl!("Select a peg first (Pegs panel)").to_string()),
    }
}

/// Save the selected peg's rig into the rig library folder (a free name after the peg).
pub fn save_selected(app: &mut ToonApp) {
    let Some(peg) = app.peg_ui.selected else {
        app.set_status(tl!("Select a peg first (Pegs panel)"));
        return;
    };
    let Some(dir) = folder(app) else {
        app.set_status(tl!("There is no settings folder on this system to keep rigs in"));
        return;
    };
    let name = app.engine.project.peg(peg).map(|p| p.name.clone()).unwrap_or_default();
    if let Err(err) = std::fs::create_dir_all(&dir) {
        app.set_status(tlf!("Could not make the rig folder: {err}", err = err.to_string()));
        return;
    }
    let path = free_path(&dir, &name);
    if app.run(Command::SaveRigTemplate { peg, path: path.to_string_lossy().into_owned() }) {
        app.set_status(tlf!("Rig “{name}” saved to the rig library", name = name));
        app.rigs.scanned = false;
    }
}

/// Insert a rig template file picked in a file dialog (opening in the rig library folder).
pub fn insert_from_file(app: &mut ToonApp) {
    let mut dialog = rfd::FileDialog::new().add_filter(tl!("ToonCraft rig"), &[tooncraft_engine::rig::EXTENSION]);
    if let Some(dir) = folder(app).filter(|d| d.is_dir()) {
        dialog = dialog.set_directory(dir);
    }
    if let Some(path) = dialog.pick_file() {
        insert(app, &path);
    }
}

/// Insert the rig at `path` and select its top peg; the status bar says what was left out.
fn insert(app: &mut ToonApp, path: &Path) {
    let before = (app.engine.project.pegs.len(), app.engine.project.poses.len(), app.engine.project.controllers.len());
    if app.run(Command::InsertRigTemplate { path: path.to_string_lossy().into_owned() }) {
        let p = &app.engine.project;
        app.peg_ui.selected = p.pegs.iter().skip(before.0).find(|q| q.parent.is_none()).map(|q| q.id);
        let dropped = app.engine.rig_dropped();
        if dropped > 0 {
            app.set_status(tlf!("Rig inserted; {n} poses or controllers were left out (the shot is full or they name pegs outside the rig)", n = dropped));
        } else {
            app.set_status(tl!("Rig inserted"));
        }
    }
}

/// The rig library: save the selected peg's rig as a template, put a saved one into this shot.
pub fn library(app: &mut ToonApp, ui: &mut egui::Ui) {
    ui.separator();
    ui.label(egui::RichText::new(tl!("Rig Library")).strong());
    let Some(dir) = folder(app) else {
        ui.weak(tl!("There is no settings folder on this system to keep rigs in"));
        return;
    };
    if !app.rigs.scanned {
        app.rigs.files = scan(&dir);
        app.rigs.scanned = true;
    }
    let selected = app.peg_ui.selected;
    let save = ui
        .add_enabled(selected.is_some(), egui::Button::new(tl!("Save Rig Template")))
        .on_hover_text(tl!("Keep the selected peg's rig (pegs, layers, drawings, deformers, poses, controllers) for every shot"));
    if save.clicked() {
        save_selected(app);
    }
    if app.rigs.files.is_empty() {
        ui.weak(tl!("No rig templates yet: select a peg, then Save Rig Template"));
        return;
    }
    let names: Vec<String> = app.rigs.files.iter().map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()).collect();
    egui::ScrollArea::vertical().id_salt("rig-library").max_height(90.0).show(ui, |ui| {
        for (i, n) in names.iter().enumerate() {
            let on = app.rigs.chosen == Some(i);
            let r = ui.selectable_label(on, n);
            // a template is often named like its peg: say which it is
            let spoken = tlf!("Rig template {name}", name = n);
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, spoken.clone()));
            if r.clicked() {
                app.rigs.chosen = Some(i);
            }
        }
    });
    let picked = app.rigs.chosen.and_then(|i| app.rigs.files.get(i).cloned());
    ui.horizontal(|ui| {
        if ui.add_enabled(picked.is_some(), egui::Button::new(tl!("Insert Rig"))).on_hover_text(tl!("Put the picked rig into this shot")).clicked()
            && let Some(path) = picked.clone()
        {
            insert(app, &path);
        }
        if ui.button(tl!("Refresh")).on_hover_text(tl!("Look in the rig folder again")).clicked() {
            app.rigs.scanned = false;
        }
    });
}
