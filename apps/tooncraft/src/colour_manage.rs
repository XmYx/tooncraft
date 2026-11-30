//! Colour management in the app: the Colour Management window (Scene menu), the display
//! profile (a preference), and soft proofing on the canvas (View ▸ Soft Proof).
//!
//! The canvas shows each tile through one conversion, made again only when the working space,
//! the display profile or the proof setup changes: working space → display, or with soft
//! proofing working space → proof profile → display, with the gamut warning when it is on. The
//! tile textures are rebuilt when that conversion changes. The conversions themselves are
//! `tooncraft_doc::colour` (craft-cms).
//!
//! Keyboard path: every control in the window is a labelled combo box, check box or button, and
//! the Soft Proof toggle is a command (Find Command, the View menu).

use std::sync::Arc;

use tooncraft_doc::colour::{Builtin, ColourSettings, Converter, DISPLAY_PROFILES, PROOF_PROFILES, ProfileChoice, RenderIntent, WORKING_SPACES};
use tooncraft_engine::Command;

use crate::app::ToonApp;

/// What the canvas conversion was made from.
type LookKey = (ColourSettings, ProfileChoice, bool);

#[derive(Default)]
pub struct ColourView {
    /// Soft proofing on the canvas.
    pub soft_proof: bool,
    /// The Colour Management window is open.
    pub open: bool,
    /// The display's profile (from the preferences).
    pub display: ProfileChoice,
    key: Option<LookKey>,
    /// The canvas conversion (`None`: the colours are shown as they are).
    pub look: Option<Arc<Converter>>,
    /// The last conversion error, shown in the window.
    pub error: Option<String>,
}

/// A translated name for a built-in profile.
pub fn builtin_name(b: Builtin) -> String {
    match b {
        Builtin::Srgb => tl!("sRGB"),
        Builtin::DisplayP3 => tl!("Display P3"),
        Builtin::AdobeRgbCompat => tl!("Wide RGB (1998 primaries)"),
        Builtin::ProPhotoCompat => tl!("ROMM RGB"),
        Builtin::LinearSrgb => tl!("Linear sRGB"),
        Builtin::AcesCg => tl!("ACEScg"),
        Builtin::Rec2020 => tl!("Rec. 2020"),
        Builtin::GrayGamma22 => tl!("Grey, gamma 2.2"),
        Builtin::SGray => tl!("Grey, sRGB curve"),
        Builtin::DotGain20Compat => tl!("Grey, 20 % dot gain"),
        Builtin::LabD50 => tl!("Lab D50"),
        Builtin::CoatedCmyk => tl!("Coated press (CMYK)"),
        Builtin::CoatedFogra39 => tl!("Coated press FOGRA39 (CMYK)"),
    }
    .to_string()
}

/// The name shown for a profile choice.
pub fn profile_name(p: &ProfileChoice) -> String {
    match p.as_builtin() {
        Some(b) => builtin_name(b),
        None => p.label(),
    }
}

fn intent_name(i: RenderIntent) -> String {
    match i {
        RenderIntent::Perceptual => tl!("Perceptual"),
        RenderIntent::Relative => tl!("Relative colorimetric"),
        RenderIntent::Saturation => tl!("Saturation"),
        RenderIntent::Absolute => tl!("Absolute colorimetric"),
    }
    .to_string()
}

/// The display profile the preferences name: a built-in id, or an ICC file. A file that cannot
/// be read gives sRGB and a status message.
pub fn display_from_prefs(app: &mut ToonApp) {
    let prefs = &app.preferences.prefs;
    let file = prefs.display_profile_file.trim().to_string();
    let builtin = DISPLAY_PROFILES.into_iter().find(|b| b.id() == prefs.display_profile).map(ProfileChoice::builtin).unwrap_or_default();
    app.colour_view.display = if file.is_empty() {
        builtin
    } else {
        match ProfileChoice::from_file(std::path::Path::new(&file)) {
            Ok(p) if p.check_working().is_ok() => p,
            Ok(_) => {
                app.set_status(tl!("The display profile is not an RGB profile; showing sRGB"));
                ProfileChoice::default()
            }
            Err(e) => {
                app.set_status(tlf!("The display profile could not be read ({error}); showing sRGB", error = e));
                ProfileChoice::default()
            }
        }
    };
}

/// Make the canvas conversion current (once per frame, before the canvas is drawn).
pub fn update_look(app: &mut ToonApp) {
    let v = &mut app.colour_view;
    let key: LookKey = (app.engine.project.colour.clone(), v.display.clone(), v.soft_proof);
    if v.key.as_ref() == Some(&key) {
        return;
    }
    let (settings, display, proof) = &key;
    let made = if *proof {
        Converter::proof(settings, display).map(Some)
    } else if settings.working.same_as(display) {
        Ok(None)
    } else {
        Converter::new(&settings.working, display, RenderIntent::Relative, true).map(Some)
    };
    v.look = match made {
        Ok(c) => {
            v.error = None;
            c.map(Arc::new)
        }
        Err(e) => {
            v.error = Some(e.to_string());
            None
        }
    };
    v.key = Some(key);
    app.textures.set_look(app.colour_view.look.clone());
}

/// A colour as the canvas shows it.
pub fn shown_rgb(app: &ToonApp, c: [u8; 3]) -> [u8; 3] {
    match &app.colour_view.look {
        Some(l) => l.rgb(c),
        None => c,
    }
}

/// `--soft-proof`: soft proofing on with the gamut warning (for screenshots).
pub fn demo(app: &mut ToonApp) {
    let c = app.engine.project.colour.clone();
    app.run(Command::SetProofSetup { proof: c.proof, intent: c.intent, black_point: c.black_point, paper_white: c.paper_white, gamut_warning: true });
    app.colour_view.soft_proof = true;
}

fn pick_icc() -> Option<std::path::PathBuf> {
    rfd::FileDialog::new().add_filter(tl!("ICC profile"), &["icc", "icm"]).pick_file()
}

fn from_file(f: std::path::PathBuf) -> ProfileChoice {
    ProfileChoice { id: String::new(), file: Some(f.display().to_string()), ..Default::default() }
}

/// A combo box of built-in profiles plus the current loaded one; returns the new choice.
fn profile_combo(ui: &mut egui::Ui, salt: &str, label: egui::Id, current: &ProfileChoice, list: &[Builtin]) -> Option<ProfileChoice> {
    let mut out = None;
    egui::ComboBox::from_id_salt(salt)
        .selected_text(profile_name(current))
        .width(240.0)
        .show_ui(ui, |ui| {
            for b in list {
                if ui.selectable_label(current.as_builtin() == Some(*b), builtin_name(*b)).clicked() && current.as_builtin() != Some(*b) {
                    out = Some(ProfileChoice::builtin(*b));
                }
            }
            if current.as_builtin().is_none() {
                let _ = ui.selectable_label(true, profile_name(current));
            }
        })
        .response
        .labelled_by(label);
    out
}

/// The Colour Management window.
pub fn window(app: &mut ToonApp, ctx: &egui::Context) {
    if !app.colour_view.open {
        return;
    }
    let mut open = true;
    let mut cmds: Vec<Command> = Vec::new();
    let mut display: Option<ProfileChoice> = None;
    let c = app.engine.project.colour.clone();
    let mut proof = c.clone();
    let mut soft = app.colour_view.soft_proof;
    egui::Window::new(tl!("Colour Management")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
        ui.label(egui::RichText::new(tl!("Working space")).strong());
        ui.label(tl!("The colours of this shot's drawings are in this space."));
        egui::Grid::new("colour-working").num_columns(2).spacing(egui::vec2(10.0, 6.0)).show(ui, |ui| {
            let l = ui.label(tl!("Assign"));
            if let Some(p) = profile_combo(ui, "colour-assign", l.id, &c.working, &WORKING_SPACES) {
                cmds.push(Command::SetWorkingSpace { profile: p, convert: false });
            }
            ui.end_row();
            let l = ui.label(tl!("Convert to"));
            if let Some(p) = profile_combo(ui, "colour-convert", l.id, &c.working, &WORKING_SPACES) {
                cmds.push(Command::SetWorkingSpace { profile: p, convert: true });
            }
            ui.end_row();
        });
        ui.horizontal(|ui| {
            if ui.button(tl!("Assign Profile File…")).on_hover_text(tl!("Read the colours as they are in an ICC profile from a file")).clicked()
                && let Some(f) = pick_icc()
            {
                cmds.push(Command::SetWorkingSpace { profile: from_file(f), convert: false });
            }
            if ui.button(tl!("Convert to Profile File…")).on_hover_text(tl!("Convert every colour of the shot into an ICC profile from a file")).clicked()
                && let Some(f) = pick_icc()
            {
                cmds.push(Command::SetWorkingSpace { profile: from_file(f), convert: true });
            }
        });
        ui.weak(tl!("Assign keeps the colour numbers; Convert keeps the look. Exports carry the working space's profile."));
        ui.separator();
        ui.label(egui::RichText::new(tl!("Bit depth")).strong());
        ui.horizontal(|ui| {
            let deep = app.engine.project.is_deep();
            if ui.radio(!deep, tl!("8 bits per channel")).clicked() && deep {
                cmds.push(Command::SetBitDepth { deep: false });
            }
            if ui.radio(deep, tl!("16 bits per channel")).on_hover_text(tl!("Smooth glazes and gradients; PNG and TIFF exports keep 16 bits")).clicked()
                && !deep
            {
                cmds.push(Command::SetBitDepth { deep: true });
            }
        });
        ui.separator();
        ui.label(egui::RichText::new(tl!("Display")).strong());
        egui::Grid::new("colour-display").num_columns(2).spacing(egui::vec2(10.0, 6.0)).show(ui, |ui| {
            let l = ui.label(tl!("Display profile"));
            if let Some(p) = profile_combo(ui, "colour-display", l.id, &app.colour_view.display, &DISPLAY_PROFILES) {
                display = Some(p);
            }
            ui.end_row();
        });
        if ui.button(tl!("Display Profile File…")).on_hover_text(tl!("Your monitor's ICC profile, kept in the preferences")).clicked()
            && let Some(f) = pick_icc()
        {
            display = Some(from_file(f));
        }
        ui.separator();
        ui.label(egui::RichText::new(tl!("Soft proof")).strong());
        ui.checkbox(&mut soft, tl!("Soft proof on the canvas"));
        egui::Grid::new("colour-proof").num_columns(2).spacing(egui::vec2(10.0, 6.0)).show(ui, |ui| {
            let l = ui.label(tl!("Proof profile"));
            if let Some(p) = profile_combo(ui, "colour-proof", l.id, &c.proof, &PROOF_PROFILES) {
                proof.proof = p;
            }
            ui.end_row();
            let l = ui.label(tl!("Rendering intent"));
            egui::ComboBox::from_id_salt("colour-intent")
                .selected_text(intent_name(proof.intent))
                .show_ui(ui, |ui| {
                    for i in RenderIntent::ALL {
                        ui.selectable_value(&mut proof.intent, i, intent_name(i));
                    }
                })
                .response
                .labelled_by(l.id);
            ui.end_row();
        });
        if ui.button(tl!("Proof Profile File…")).clicked()
            && let Some(f) = pick_icc()
        {
            proof.proof = from_file(f);
        }
        ui.checkbox(&mut proof.black_point, tl!("Black point compensation"));
        ui.checkbox(&mut proof.paper_white, tl!("Simulate paper white"));
        ui.checkbox(&mut proof.gamut_warning, tl!("Gamut warning (grey where the proof cannot reach)"));
        if let Some(e) = &app.colour_view.error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
    });
    if proof != c {
        cmds.push(Command::SetProofSetup {
            proof: proof.proof,
            intent: proof.intent,
            black_point: proof.black_point,
            paper_white: proof.paper_white,
            gamut_warning: proof.gamut_warning,
        });
    }
    app.colour_view.soft_proof = soft;
    app.colour_view.open = open;
    for cmd in cmds {
        app.run(cmd);
    }
    if let Some(d) = display {
        set_display(app, d);
    }
}

/// Use `d` as the display profile and remember it in the preferences.
pub fn set_display(app: &mut ToonApp, d: ProfileChoice) {
    let p = &mut app.preferences.prefs;
    match d.file.clone() {
        Some(f) => {
            p.display_profile_file = f;
            p.display_profile.clear();
        }
        None => {
            p.display_profile_file.clear();
            p.display_profile = d.id.clone();
        }
    }
    crate::preferences::save_now(app);
    display_from_prefs(app);
}
