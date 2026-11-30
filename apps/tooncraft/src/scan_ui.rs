//! The Clean Up Scans window (Drawing menu): peg-hole registration and paper clean-up for the
//! current layer's scanned drawings. The work is `tooncraft_engine::scan`, one undo step.
//!
//! Keyboard path: every control is a labelled combo box, check box, slider or button.

use tooncraft_engine::Command;
use tooncraft_engine::scan::{PegEdge, ScanCleanup};

use crate::app::ToonApp;

#[derive(Default)]
pub struct ScanUi {
    pub open: bool,
    pub options: ScanCleanup,
}

fn edge_name(e: PegEdge) -> String {
    match e {
        PegEdge::None => tl!("No peg holes"),
        PegEdge::Top => tl!("Top"),
        PegEdge::Bottom => tl!("Bottom"),
        PegEdge::Left => tl!("Left"),
        PegEdge::Right => tl!("Right"),
    }
    .to_string()
}

/// The Clean Up Scans window.
pub fn window(app: &mut ToonApp, ctx: &egui::Context) {
    if !app.scan_ui.open {
        return;
    }
    let mut open = true;
    let mut apply = false;
    let mut o = app.scan_ui.options;
    let layer_name = app.engine.project.layers.get(app.layer).map(|l| l.name.clone()).unwrap_or_default();
    egui::Window::new(tl!("Clean Up Scans")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
        ui.label(tlf!("Every drawing of the layer “{layer}”, as one undo step.", layer = layer_name));
        egui::Grid::new("scan-cleanup").num_columns(2).spacing(egui::vec2(10.0, 6.0)).show(ui, |ui| {
            let l = ui.label(tl!("Peg holes along"));
            egui::ComboBox::from_id_salt("scan-peg-edge")
                .selected_text(edge_name(o.pegs))
                .show_ui(ui, |ui| {
                    for e in PegEdge::ALL {
                        ui.selectable_value(&mut o.pegs, e, edge_name(e));
                    }
                })
                .response
                .labelled_by(l.id);
            ui.end_row();
            let l = ui.label(tl!("Paper tolerance"));
            ui.add(egui::Slider::new(&mut o.paper_tolerance, 0.0..=0.5))
                .labelled_by(l.id)
                .on_hover_text(tl!("How much darker than the paper a mark must be to stay: higher removes more grain and smudges"));
            ui.end_row();
            let l = ui.label(tl!("Remove specks up to"));
            ui.add(egui::DragValue::new(&mut o.despeckle).range(0..=tooncraft_engine::scan::MAX_SPECK).suffix(tl!(" px"))).labelled_by(l.id);
            ui.end_row();
        });
        let pegged = o.pegs != PegEdge::None;
        ui.add_enabled(pegged, egui::Checkbox::new(&mut o.register, tl!("Line the sheets up by their peg holes")));
        ui.add_enabled(pegged, egui::Checkbox::new(&mut o.erase_holes, tl!("Erase the peg holes")));
        ui.checkbox(&mut o.remove_paper, tl!("Make the paper transparent"));
        ui.weak(tl!("Every sheet is lined up with the first one; a sheet whose holes cannot be found stops the clean-up."));
        if ui.button(tl!("Clean Up")).clicked() {
            apply = true;
        }
    });
    app.scan_ui.options = o;
    if apply && app.run(Command::CleanScans { layer: app.layer, options: o }) {
        app.set_status(tl!("Scans cleaned up (Undo brings them back)"));
        open = false;
    }
    app.scan_ui.open = open;
}
