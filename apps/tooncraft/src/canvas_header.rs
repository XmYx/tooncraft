//! The Canvas panel's header: icon toggles for what the canvas shows (onion skin, light table,
//! field guide, safe areas, mirror view, symmetry, rulers, the camera frame) and the View Options
//! popover; on the right Fit, 100 %, zoom out, the zoom (a menu with a typed value), zoom in, the
//! view rotation and Canvas Only. Right-click a toggle (or Shift+F10 / the Menu key on it) for its
//! settings: for onion skin that is the popover with an opacity slider per step. Each toggle
//! publishes its on/off state, and every button runs a registry command, so its tooltip shows the
//! command's key.

use egui::{Align, Layout, Ui};
use tooncraft_doc::symmetry::SymmetryMode;
use tooncraft_engine::Command;

use crate::app::ToonApp;
use crate::icons::{Icon, IconButton};

/// Below this width of the header's right-hand side, the zoom buttons are left to the zoom menu.
const ROOMY: f32 = 330.0;

/// The registry command `id` as an icon button named `label` (shown on when the command is a
/// switch that is on). Returns the button, or `None` for a command with no icon.
fn button(app: &mut ToonApp, ui: &mut Ui, id: &str, label: &str) -> Option<egui::Response> {
    let c = crate::commands::get(id)?;
    let icon = c.icon?;
    let mut b = IconButton::new(icon, label).shortcut(c.key_text(app));
    if let Some(on) = c.checked {
        b = b.active(on(app));
    }
    if let Err(why) = (c.enabled)(app) {
        b = b.disabled(Some(why));
    }
    let resp = ui.add(b);
    if resp.clicked() {
        let ctx = ui.ctx().clone();
        crate::commands::run(app, &ctx, c.id);
    }
    Some(resp)
}

/// The registry toggle `id` as an icon button named `label`, with its settings `menu` on
/// right-click and from the keyboard (Shift+F10 or the Menu key).
fn toggle(app: &mut ToonApp, ui: &mut Ui, id: &str, label: &str, menu: fn(&mut ToonApp, &mut Ui)) {
    let Some(resp) = button(app, ui, id, label) else { return };
    let now = resp.has_focus() && crate::timeline::menu_key(ui) || id == "view.onion" && crate::context_menus::launch_now(ui.ctx(), "onion");
    crate::timeline::keyboard_menu(ui, &resp, now, |ui| menu(app, ui));
    resp.context_menu(|ui| menu(app, ui));
}

pub fn strip(app: &mut ToonApp, ui: &mut Ui) {
    crate::checkout::bar(app, ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        toggle(app, ui, "view.onion", tl!("Onion Skin"), crate::onion_popover::ui);
        toggle(app, ui, "view.light_table", tl!("Light Table"), light_table_menu);
        toggle(app, ui, "view.field_guide", tl!("Field Guide"), guides_menu);
        toggle(app, ui, "view.safe_areas", tl!("Safe Areas"), guides_menu);
        toggle(app, ui, "view.mirror", tl!("Mirror View"), rotation_menu);
        toggle(app, ui, "view.symmetry", tl!("Symmetry"), symmetry_menu);
        crate::rulers_ui::toggle(app, ui);
        ui.separator();
        toggle(app, ui, "view.camera_frame", tl!("Camera Frame"), crate::view_options::popover);
        view_options(app, ui);
        // one control high: a right-to-left layout would otherwise take all the height there is
        let h = ui.spacing().interact_size.y;
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), h), Layout::right_to_left(Align::Center), |ui| {
            let roomy = ui.available_width() >= ROOMY;
            button(app, ui, "view.canvas_only", tl!("Canvas Only"));
            let deg = app.view.rotation_degrees();
            let rot = ui.button(format!("{deg:.0}°")).on_hover_text(tl!("View rotation; click to set it back to 0°"));
            rot.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tl!("Reset Rotation")));
            if rot.clicked() {
                app.view.rotation = 0.0;
            }
            rot.context_menu(|ui| rotation_menu(app, ui));
            if roomy {
                button(app, ui, "view.zoom_in", tl!("Zoom In"));
            }
            let zoom = ui.menu_button(format!("{:.0} %", app.view.zoom * 100.0), |ui| view_menu(app, ui)).response;
            zoom.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tl!("Canvas zoom")));
            if roomy {
                button(app, ui, "view.zoom_out", tl!("Zoom Out"));
                button(app, ui, "view.actual_size", tl!("Actual Size"));
                button(app, ui, "view.fit", tl!("Fit to Window"));
            }
        });
    });
    ui.separator();
}

/// The View Options button: a click (or Space on it) opens the popover of overlay switches, the
/// dim's strength and the backdrop; it stays open while they are used.
fn view_options(app: &mut ToonApp, ui: &mut Ui) {
    let resp = ui.add(IconButton::new(Icon::Overlays, tl!("View Options")));
    let mut popup = egui::Popup::menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    // `--context-menu view` opens it for a picture
    if crate::context_menus::launch_now(ui.ctx(), "view") {
        popup = popup.open_memory(Some(egui::SetOpenCommand::Bool(true)));
    }
    popup.show(|ui| crate::view_options::popover(app, ui));
}

/// Zoom steps offered in the zoom menu.
pub const ZOOMS: [f32; 8] = [0.25, 0.5, 1.0, 1.5, 2.0, 4.0, 8.0, 16.0];

/// The zoom menu: fit and actual size, the steps, a typed value, then the rotation. Every zoom
/// keeps the middle of the canvas view where it is.
fn view_menu(app: &mut ToonApp, ui: &mut Ui) {
    crate::menus::context(ui, app, &["view.fit", "view.actual_size", "view.zoom_in", "view.zoom_out", crate::menus::SEP]);
    for z in ZOOMS {
        if ui.selectable_label((app.view.zoom - z).abs() < 1e-3, format!("{:.0} %", z * 100.0)).clicked() {
            crate::view_options::set_zoom(app, z);
            ui.close();
        }
    }
    ui.horizontal(|ui| {
        let l = ui.label(tl!("Zoom"));
        let mut percent = app.view.zoom * 100.0;
        let range = crate::view::MIN_ZOOM * 100.0..=crate::view::MAX_ZOOM * 100.0;
        if ui.add(egui::DragValue::new(&mut percent).range(range).speed(1.0).max_decimals(0).suffix(" %")).labelled_by(l.id).changed() {
            crate::view_options::set_zoom(app, percent / 100.0);
        }
    });
    ui.separator();
    rotation_menu(app, ui);
}

/// Turning the view: a step left or right, upright again, and the mirror.
fn rotation_menu(app: &mut ToonApp, ui: &mut Ui) {
    crate::menus::context(ui, app, &["view.rotate_left", "view.rotate_right", "view.reset_rotation", crate::menus::SEP, "view.mirror"]);
}

fn guides_menu(app: &mut ToonApp, ui: &mut Ui) {
    ui.checkbox(&mut app.canvas_ui.field_guide, tl!("Field Guide"));
    ui.checkbox(&mut app.canvas_ui.safe_areas, tl!("Safe Areas"));
}

fn light_table_menu(app: &mut ToonApp, ui: &mut Ui) {
    let mut o = app.engine.project.light_table.opacity;
    let l = ui.label(tl!("Opacity"));
    if ui.add(egui::Slider::new(&mut o, 0.0..=1.0)).labelled_by(l.id).changed() {
        app.run(Command::SetLightTable { enabled: None, opacity: Some(o) });
    }
    let (layer, frame) = (app.layer, app.frame);
    if ui.add(egui::Button::new(tl!("Pin This Frame")).shortcut_text(app.keys.text("view.pin"))).clicked() {
        app.run(Command::TogglePin { layer, frame });
        ui.close();
    }
}

fn symmetry_menu(app: &mut ToonApp, ui: &mut Ui) {
    let sym = app.engine.project.symmetry;
    for (mode, name) in [
        (SymmetryMode::Vertical, tl!("Left and right")),
        (SymmetryMode::Horizontal, tl!("Top and bottom")),
        (SymmetryMode::Both, tl!("Four ways")),
        (SymmetryMode::Radial, tl!("Radial")),
        (SymmetryMode::RadialMirror, tl!("Radial, mirrored")),
    ] {
        if ui.selectable_label(sym.mode == mode, name).clicked() {
            let mut s = sym;
            s.mode = mode;
            app.run(Command::SetSymmetry { symmetry: s });
            ui.close();
        }
    }
}
