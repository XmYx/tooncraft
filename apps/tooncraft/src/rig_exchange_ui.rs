//! Rig exchange with 3D apps from the File menu: Import from Other Apps ▸ Rig from a 3D App…
//! reads a glTF, GLB or FBX skeleton (and its animation) as pegs; Export ▸ Rig for 3D Apps…
//! writes the selected peg's rig as a GLB skeleton. Both are engine commands (`import_rig`,
//! `export_rig`).

use tooncraft_engine::Command;
use tooncraft_engine::rig_exchange::Plane;

use crate::app::ToonApp;

/// Pick a 3D rig file and bring it in, seen from the front, keyed from the current frame.
pub fn import(app: &mut ToonApp) {
    let Some(path) = rfd::FileDialog::new().add_filter(tl!("3D rigs"), &["glb", "gltf", "fbx"]).pick_file() else { return };
    let before = app.engine.project.pegs.len();
    let frame = app.frame;
    if app.run(Command::ImportRig { path: path.to_string_lossy().into_owned(), plane: Plane::Front, frame }) {
        let p = &app.engine.project;
        let added = p.pegs.len().saturating_sub(before);
        app.peg_ui.selected = p.pegs.iter().skip(before).find(|q| q.parent.is_none()).map(|q| q.id);
        app.set_status(tlf!("Rig imported: {n} pegs, keyed from frame {frame}", n = added, frame = frame + 1));
    }
}

/// Whether Export Rig can run: a peg is selected.
pub fn can_export(app: &ToonApp) -> Result<(), String> {
    match app.peg_ui.selected.filter(|p| app.engine.project.peg(*p).is_some()) {
        Some(_) => Ok(()),
        None => Err(tl!("Select a peg first (Pegs panel)").to_string()),
    }
}

/// Write the selected peg's rig as a GLB skeleton, as it stands on the current frame.
pub fn export(app: &mut ToonApp) {
    let Some(peg) = app.peg_ui.selected else {
        app.set_status(tl!("Select a peg first (Pegs panel)"));
        return;
    };
    let name = app.engine.project.peg(peg).map(|p| p.name.clone()).unwrap_or_default();
    let Some(path) = rfd::FileDialog::new().add_filter(tl!("glTF binary"), &["glb"]).set_file_name(format!("{name}.glb")).save_file() else { return };
    let frame = app.frame;
    if app.run(Command::ExportRig { peg, path: path.to_string_lossy().into_owned(), frame }) {
        app.set_status(tlf!("Rig “{name}” written for 3D apps", name = name));
    }
}
