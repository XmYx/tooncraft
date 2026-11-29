//! Tool scripts and plugins in the app (`tooncraft_script::plugins`): the user's `scripts`
//! folder and `plugins` folder next to the preferences, read at start and on Reload.
//!
//! Every tool script is a button: in the Script panel's "Tools and plugins" list and, added from
//! there, in any tool palette (palette id `script:<key>`). A plugin does nothing until the user
//! enables it in that list; then its tools are buttons too and its effect stacks can be added to
//! the current layer. Plugins are data and sandboxed scripts only: no native code is ever
//! loaded.

use std::path::PathBuf;

use egui::Ui;
use tooncraft_script::plugins::{self, EffectPreset, Plugin, Tool};

use crate::app::ToonApp;

/// Dim text that wraps at the panel's edge.
fn note(ui: &mut Ui, text: impl Into<String>) {
    ui.add(egui::Label::new(egui::RichText::new(text.into()).weak()).wrap());
}

/// The palette id prefix of a tool script button.
pub const PALETTE_PREFIX: &str = "script:";
/// Plugins kept enabled in the preferences.
pub const MAX_ENABLED: usize = plugins::MAX_PLUGINS;
/// Command slots for tool scripts (`script.slot_1` … `script.slot_9`).
pub const SLOTS: usize = 9;

#[derive(Default)]
pub struct State {
    pub scripts: Vec<Tool>,
    pub plugins: Vec<Result<Plugin, String>>,
    /// The scripts and plugins folders (`None`: not read, as in tests and screenshots).
    pub folders: Option<(PathBuf, PathBuf)>,
    /// Show the list open at start (`--open script-tools`).
    pub open_at_start: bool,
}

impl State {
    /// With `persist`, the folders next to the user's preferences are read.
    pub fn new(persist: bool) -> Self {
        let folders = if persist { crate::keys::overrides_path().and_then(|p| p.parent().map(|d| (d.join("scripts"), d.join("plugins")))) } else { None };
        let mut s = State { folders, ..State::default() };
        s.reload();
        s
    }

    /// Read the folders again.
    pub fn reload(&mut self) {
        if let Some((scripts, plugins_dir)) = &self.folders {
            self.scripts = plugins::scan_scripts(scripts);
            self.plugins = plugins::scan_plugins(plugins_dir);
        }
    }
}

/// What the preferences keep for an enabled plugin: its folder and its content's fingerprint.
fn consent(p: &Plugin) -> String {
    format!("{}@{}", p.id, p.fingerprint)
}

/// Enabled, for exactly the content the user enabled.
fn enabled(app: &ToonApp, p: &Plugin) -> bool {
    let c = consent(p);
    app.preferences.prefs.plugins_enabled.iter().any(|e| *e == c)
}

/// Enabled once, but its files changed since: it is off until enabled again.
fn changed(app: &ToonApp, p: &Plugin) -> bool {
    let prefix = format!("{}@", p.id);
    !enabled(app, p) && app.preferences.prefs.plugins_enabled.iter().any(|e| e.starts_with(&prefix))
}

fn enabled_plugins(app: &ToonApp) -> impl Iterator<Item = &Plugin> {
    app.plugins.plugins.iter().filter_map(|p| p.as_ref().ok()).filter(|p| enabled(app, p))
}

/// The tool in command slot `n` (1-based), when it can run now.
pub fn slot_tool(app: &ToonApp, n: usize) -> Option<Tool> {
    let key = app.preferences.prefs.script_slots.get(n.checked_sub(1)?)?;
    if key.is_empty() { None } else { tool(app, key) }
}

/// `script.slot_<n>`: run the tool in slot `n`.
pub fn run_slot(app: &mut ToonApp, n: usize) {
    match slot_tool(app, n) {
        Some(t) => run_tool(app, &t.key),
        None => app.set_status(tlf!("Slot {n} is empty", n = n)),
    }
}

/// The slot (1-based) the tool `key` is in.
fn slot_of(app: &ToonApp, key: &str) -> Option<usize> {
    app.preferences.prefs.script_slots.iter().position(|k| k == key).map(|i| i + 1)
}

/// Put the tool `key` in slot `n` (1-based; `None` takes it out of its slot).
pub fn set_slot(app: &mut ToonApp, key: &str, n: Option<usize>) {
    let slots = &mut app.preferences.prefs.script_slots;
    for s in slots.iter_mut().filter(|s| *s == key) {
        s.clear();
    }
    if let Some(n) = n.filter(|n| (1..=SLOTS).contains(n)) {
        if slots.len() < n {
            slots.resize(n, String::new());
        }
        slots[n - 1] = key.to_string();
    }
    crate::preferences::save_now(app);
}

/// Every tool that can run now: the user's scripts and the enabled plugins' tools.
pub fn tools(app: &ToonApp) -> Vec<Tool> {
    app.plugins.scripts.iter().cloned().chain(enabled_plugins(app).flat_map(|p| p.tools.iter().cloned())).collect()
}

/// The tool with `key`, when it can run now.
pub fn tool(app: &ToonApp, key: &str) -> Option<Tool> {
    tools(app).into_iter().find(|t| t.key == key)
}

fn effect(app: &ToonApp, key: &str) -> Option<EffectPreset> {
    enabled_plugins(app).flat_map(|p| p.effects.iter()).find(|e| e.key == key).cloned()
}

/// Run the tool `key` on the shot (one undo step; its output goes to the Script panel's log).
pub fn run_tool(app: &mut ToonApp, key: &str) {
    let Some(t) = tool(app, key) else {
        app.set_status(tlf!("No tool {key}: its script or plugin is gone or turned off", key = key));
        return;
    };
    match plugins::tool_source(&t) {
        Ok(source) => {
            crate::script_panel::run_source(app, &source, &t.label, &t.args);
        }
        Err(e) => app.set_status(tlf!("Could not run {name}: {error}", name = t.label, error = e)),
    }
}

/// Add the effect stack `key` to the current layer (one undo step).
pub fn apply_effect(app: &mut ToonApp, key: &str) {
    let Some(e) = effect(app, key) else {
        app.set_status(tlf!("No effect {key}: its plugin is gone or turned off", key = key));
        return;
    };
    match e.command(app.layer) {
        Ok(cmd) => {
            if app.run(cmd) {
                app.set_status(tlf!("Added {name} to the layer", name = e.label));
            }
        }
        Err(err) => app.set_status(tlf!("Could not add {name}: {error}", name = e.label, error = err)),
    }
}

/// The label of a palette entry `script:<key>`, when it names a tool that can run.
pub fn palette_label(app: &ToonApp, id: &str) -> Option<String> {
    id.strip_prefix(PALETTE_PREFIX).and_then(|k| tool(app, k)).map(|t| t.label)
}

/// Whether `id` is shaped like a tool button's palette id (it may name a tool not present now).
pub fn is_palette_id(id: &str) -> bool {
    id.strip_prefix(PALETTE_PREFIX).is_some_and(|k| !k.is_empty() && k.len() <= 300 && !k.chars().any(char::is_control))
}

fn set_enabled(app: &mut ToonApp, id: &str, on: bool) {
    let Some(c) = app.plugins.plugins.iter().filter_map(|p| p.as_ref().ok()).find(|p| p.id == id).map(consent) else { return };
    let list = &mut app.preferences.prefs.plugins_enabled;
    let prefix = format!("{id}@");
    list.retain(|e| !e.starts_with(&prefix));
    if on && list.len() < MAX_ENABLED {
        list.push(c);
    }
    crate::preferences::save_now(app);
}

fn add_to_palette(app: &mut ToonApp, key: &str) {
    let id = format!("{PALETTE_PREFIX}{key}");
    if crate::tool_palettes::add_to_shown(app, &id) {
        app.set_status(tl!("Added to the tool palette"));
    } else {
        app.set_status(tl!("The tool palette is full or has it already"));
    }
}

fn tool_row(app: &mut ToonApp, ui: &mut Ui, t: &Tool, act: &mut Option<Act>) {
    ui.push_id(&t.key, |ui| {
        ui.horizontal(|ui| {
            if ui.add(crate::icons::IconButton::new(crate::icons::Icon::Script, tlf!("Run {tool}", tool = t.label))).clicked() {
                *act = Some(Act::Run(t.key.clone()));
            }
            ui.label(&t.label);
            if ui.small_button(tl!("Add to Palette")).on_hover_text(tl!("A button for it in the tool palette shown")).clicked() {
                *act = Some(Act::Palette(t.key.clone()));
            }
            // a slot makes it a command: a key, a pen button, Find Command, the radial menu
            let now = slot_of(app, &t.key);
            let shown = now.map_or_else(|| tl!("No slot").to_string(), |n| tlf!("Slot {n}", n = n).to_string());
            egui::ComboBox::from_id_salt("slot")
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    if ui.selectable_label(now.is_none(), tl!("No slot")).clicked() {
                        *act = Some(Act::Slot(t.key.clone(), None));
                    }
                    for n in 1..=SLOTS {
                        let key = crate::commands::get(&format!("script.slot_{n}")).map(|c| c.key_text(app)).unwrap_or_default();
                        if ui.selectable_label(now == Some(n), tlf!("Slot {n} ({key})", n = n, key = key)).clicked() {
                            *act = Some(Act::Slot(t.key.clone(), Some(n)));
                        }
                    }
                })
                .response
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tlf!("Command slot for {tool}", tool = t.label)));
        });
    });
}

enum Act {
    Run(String),
    Effect(String),
    Palette(String),
    Enable(String, bool),
    Slot(String, Option<usize>),
    Reload,
}

/// The Script panel's "Tools and plugins" section.
pub fn section(app: &mut ToonApp, ui: &mut Ui) {
    let mut act = None;
    egui::CollapsingHeader::new(tl!("Tools and plugins")).id_salt("script-tools").default_open(app.plugins.open_at_start).show(ui, |ui| {
        if ui.button(tl!("Reload")).on_hover_text(tl!("Read the scripts and plugins folders again")).clicked() {
            act = Some(Act::Reload);
        }
        match &app.plugins.folders {
            Some((s, p)) => note(ui, tlf!("Scripts: {scripts}; plugins: {plugins}", scripts = s.display(), plugins = p.display())),
            None => note(ui, tl!("No settings folder: tools and plugins are not read")),
        }
        ui.label(tl!("Your scripts"));
        let scripts = app.plugins.scripts.clone();
        if scripts.is_empty() {
            note(ui, tl!("Each .rhai file in the scripts folder becomes a button here"));
        }
        for t in &scripts {
            tool_row(app, ui, t, &mut act);
        }
        ui.separator();
        ui.label(tl!("Plugins"));
        note(ui, tl!("A plugin adds tools (sandboxed scripts) and effect stacks; it cannot read files, use the network or run programs. It does nothing until you enable it."));
        let all = app.plugins.plugins.clone();
        if all.is_empty() {
            note(ui, tl!("Each folder with a plugin.json in the plugins folder shows up here"));
        }
        for p in &all {
            match p {
                Err(e) => {
                    let warn = ui.visuals().warn_fg_color;
                    ui.add(egui::Label::new(egui::RichText::new(tlf!("Not loaded: {error}", error = e)).color(warn)).wrap());
                }
                Ok(p) => {
                    ui.push_id(&p.id, |ui| {
                        let mut on = enabled(app, p);
                        let title = if p.version.is_empty() { p.name.clone() } else { format!("{} {}", p.name, p.version) };
                        if ui.checkbox(&mut on, tlf!("Enable {plugin}", plugin = title)).changed() {
                            act = Some(Act::Enable(p.id.clone(), on));
                        }
                        if changed(app, p) {
                            let warn = ui.visuals().warn_fg_color;
                            ui.add(egui::Label::new(egui::RichText::new(tl!("Its files changed since you enabled it: check them, then enable it again")).color(warn)).wrap());
                        }
                        if !p.description.is_empty() {
                            note(ui, p.description.clone());
                        }
                        if on {
                            for t in &p.tools {
                                tool_row(app, ui, t, &mut act);
                            }
                            for e in &p.effects {
                                ui.push_id(&e.key, |ui| {
                                    ui.horizontal(|ui| {
                                        if ui.button(tlf!("Add {effect} to the Layer", effect = e.label)).clicked() {
                                            act = Some(Act::Effect(e.key.clone()));
                                        }
                                        ui.weak(tlf!("{n} effects", n = e.len()));
                                    });
                                });
                            }
                        }
                    });
                }
            }
        }
    });
    match act {
        Some(Act::Run(k)) => run_tool(app, &k),
        Some(Act::Effect(k)) => apply_effect(app, &k),
        Some(Act::Palette(k)) => add_to_palette(app, &k),
        Some(Act::Enable(id, on)) => set_enabled(app, &id, on),
        Some(Act::Slot(key, n)) => set_slot(app, &key, n),
        Some(Act::Reload) => {
            app.plugins.reload();
            app.set_status(tlf!("Found {s} scripts and {p} plugins", s = app.plugins.scripts.len(), p = app.plugins.plugins.len()));
        }
        None => {}
    }
}
