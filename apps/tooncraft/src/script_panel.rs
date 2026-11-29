//! The Script panel: a script editor, its arguments, a Run button and the log, over
//! `tooncraft_script` (the same sandboxed Rhai engine and limits as `tooncraft-cli run-script`).
//! A run starts on the current frame and layer, is one undo step named after the script, and
//! changes nothing when it fails; the log says where it failed and Go to Line puts the cursor
//! there. The Scripting workspace shows this panel beside the canvas.

use std::path::{Path, PathBuf};
use std::time::Duration;

use egui::{Color32, RichText, Ui};

use crate::app::ToonApp;

/// Lines kept in the log; older ones are dropped first.
pub const MAX_LOG: usize = 2_000;
/// Longest script file opened (the engine refuses longer ones anyway).
pub const MAX_FILE: u64 = 1 << 20;
/// Wall-clock limit of a run from the app: it runs on the window's thread, so it is kept short.
pub const APP_TIME_LIMIT: Duration = Duration::from_secs(5);

const STARTER: &str = "// A script changes the shot through commands and objects; the whole run is one undo step.\n\
// Ctrl+Enter runs it. Functions and objects lists what a script can call.\n\
let s = shot();\n\
print(`${s.name}: ${s.length} frames, ${s.layers.len()} layers, on frame ${s.frame + 1}`);\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Output,
    Info,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogLine {
    pub kind: Kind,
    pub text: String,
    /// The script line an error points at (1-based).
    pub line: Option<usize>,
}

pub struct State {
    pub source: String,
    /// The file the script came from or was saved to.
    pub path: Option<PathBuf>,
    /// Changed since it was opened or saved.
    pub dirty: bool,
    /// `NAME=VALUE`, one per line, the script's `ARGS`.
    pub args: String,
    pub log: Vec<LogLine>,
    /// Put the editor's cursor at the start of this line (1-based) next frame.
    goto: Option<usize>,
}

impl Default for State {
    fn default() -> Self {
        Self { source: STARTER.to_string(), path: None, dirty: false, args: String::new(), log: Vec::new(), goto: None }
    }
}

impl State {
    pub fn say(&mut self, kind: Kind, text: impl Into<String>, line: Option<usize>) {
        self.log.push(LogLine { kind, text: text.into(), line });
        if self.log.len() > MAX_LOG {
            let extra = self.log.len() - MAX_LOG;
            self.log.drain(..extra);
        }
    }

    /// The script's name for the undo step and the log.
    pub fn label(&self) -> String {
        self.path.as_deref().and_then(Path::file_stem).and_then(|s| s.to_str()).map_or_else(|| tl!("Script").to_string(), str::to_string)
    }
}

/// `NAME=VALUE` pairs, split at `;` or new lines, as arguments; pieces without `=` are skipped.
pub fn parse_args(text: &str) -> Vec<(String, String)> {
    text.split(['\n', ';'])
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .filter(|(k, _)| !k.is_empty())
        .take(tooncraft_script::Limits::default().max_map_len)
        .collect()
}

/// Run `source` on the shot from the current frame and layer, as one undo step labelled `label`,
/// and log what it printed and how it ended. The user follows a finished run that moved them.
pub fn run_source(app: &mut ToonApp, source: &str, label: &str, args: &[(String, String)]) -> tooncraft_script::Report {
    let limits = tooncraft_script::Limits { max_time: APP_TIME_LIMIT, ..tooncraft_script::Limits::default() };
    let here = tooncraft_script::Context { frame: app.frame, layer: app.layer };
    let report = tooncraft_script::run_at(&mut app.engine, source, label, args, &limits, here);
    app.clamp_selection();
    if let Some(to) = report.moved_to {
        app.frame = to.frame.min(app.engine.project.length().saturating_sub(1));
        app.layer = to.layer.min(app.engine.project.layers.len().saturating_sub(1));
    }
    let log = &mut app.script;
    log.say(Kind::Info, tlf!("Ran {name}", name = label), None);
    for line in &report.output {
        log.say(Kind::Output, line.clone(), None);
    }
    let ms = report.elapsed.as_millis();
    match &report.error {
        None => {
            log.say(Kind::Info, tlf!("Done: {n} commands in {ms} ms, one undo step", n = report.commands, ms = ms), None);
            app.set_status(tlf!("{name} ran: {n} commands", name = label, n = report.commands));
        }
        Some(e) => {
            log.say(Kind::Error, e.to_string(), e.line);
            log.say(Kind::Info, tl!("Nothing was changed"), None);
            app.set_status(tlf!("{name} failed: {error}", name = label, error = e));
        }
    }
    report
}

/// Run the script in the editor.
pub fn run_editor(app: &mut ToonApp) {
    let source = app.script.source.clone();
    let label = app.script.label();
    let args = parse_args(&app.script.args);
    run_source(app, &source, &label, &args);
}

/// Read a script file, refusing very large or unreadable ones.
pub fn read_script(path: &Path) -> Result<String, String> {
    let len = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if len > MAX_FILE {
        return Err(tl!("the file is too large").to_string());
    }
    std::fs::read_to_string(path).map_err(|e| e.to_string())
}

pub fn open_file(app: &mut ToonApp, path: &Path) {
    match read_script(path) {
        Ok(text) => {
            app.script.source = text;
            app.script.path = Some(path.to_path_buf());
            app.script.dirty = false;
            app.set_status(tlf!("Opened {file}", file = path.display()));
        }
        Err(e) => app.set_status(tlf!("Could not open {file}: {error}", file = path.display(), error = e)),
    }
}

pub fn save_file(app: &mut ToonApp, path: &Path) {
    match craft_atomic::atomic_write(path, app.script.source.as_bytes()) {
        Ok(()) => {
            app.script.path = Some(path.to_path_buf());
            app.script.dirty = false;
            app.set_status(tlf!("Saved {file}", file = path.display()));
        }
        Err(e) => app.set_status(tlf!("Could not save the script: {error}", error = e)),
    }
}

fn pick_open(app: &mut ToonApp) {
    if let Some(p) = rfd::FileDialog::new().add_filter(tl!("ToonCraft script"), &["rhai"]).pick_file() {
        open_file(app, &p);
    }
}

fn pick_save(app: &mut ToonApp) {
    let name = format!("{}.rhai", app.script.label());
    if let Some(p) = rfd::FileDialog::new().add_filter(tl!("ToonCraft script"), &["rhai"]).set_file_name(name).save_file() {
        save_file(app, &p);
    }
}

/// The char index where 1-based `line` starts in `text` (the end when it has fewer lines).
pub fn line_start(text: &str, line: usize) -> usize {
    let mut chars = 0;
    for (i, l) in text.split_inclusive('\n').enumerate() {
        if i + 1 >= line {
            return chars;
        }
        chars += l.chars().count();
    }
    chars
}

/// The panel's `⋯` menu.
pub fn menu(app: &mut ToonApp, ui: &mut Ui) {
    if ui.button(tl!("New Script")).clicked() {
        app.script.source.clear();
        app.script.path = None;
        app.script.dirty = false;
    }
    if ui.button(tl!("Open Script…")).clicked() {
        pick_open(app);
    }
    if ui.button(tl!("Save Script As…")).clicked() {
        pick_save(app);
    }
    if ui.button(tl!("Clear Log")).clicked() {
        app.script.log.clear();
    }
}

/// The Script panel.
pub fn panel(app: &mut ToonApp, ui: &mut Ui) {
    let editor_id = ui.make_persistent_id("script-editor");
    let mut run = false;
    ui.horizontal(|ui| {
        if ui.button(tl!("Run")).on_hover_text(tl!("Run the script on the shot as one undo step (Ctrl+Enter)")).clicked() {
            run = true;
        }
        if ui.button(tl!("Open…")).clicked() {
            pick_open(app);
        }
        if ui.button(tl!("Save")).on_hover_text(tl!("Save the script (asks where the first time)")).clicked() {
            match app.script.path.clone() {
                Some(p) => save_file(app, &p),
                None => pick_save(app),
            }
        }
        let name = app.script.label();
        let shown = if app.script.dirty { tlf!("{name} (changed)", name = name) } else { name };
        ui.weak(shown);
    });
    let editor_height = (ui.available_height() * 0.55).max(80.0);
    let label = ui.label(tl!("Script"));
    let out = egui::ScrollArea::vertical().id_salt("script-editor-scroll").max_height(editor_height).show(ui, |ui| {
        egui::TextEdit::multiline(&mut app.script.source).id(editor_id).code_editor().desired_width(f32::INFINITY).desired_rows(12).lock_focus(true).show(ui)
    });
    let edit = out.inner;
    let edit_resp = edit.response.response.clone().labelled_by(label.id);
    if edit_resp.changed() {
        app.script.dirty = true;
    }
    if edit_resp.has_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)) {
        run = true;
    }
    if let Some(line) = app.script.goto.take() {
        let mut state = edit.state;
        let at = egui::text::CCursor::new(line_start(&app.script.source, line));
        state.cursor.set_char_range(Some(egui::text::CCursorRange::one(at)));
        state.store(ui.ctx(), editor_id);
        ui.memory_mut(|m| m.request_focus(editor_id));
    }
    ui.horizontal(|ui| {
        let l = ui.label(tl!("Arguments"));
        ui.add(egui::TextEdit::singleline(&mut app.script.args).hint_text(tl!("name=value; name=value")).desired_width(f32::INFINITY))
            .labelled_by(l.id)
            .on_hover_text(tl!("The script reads them from ARGS"));
    });
    egui::CollapsingHeader::new(tl!("Functions and objects")).id_salt("script-help").show(ui, |ui| {
        egui::Grid::new("script-api").num_columns(2).striped(true).show(ui, |ui| {
            for (name, what) in tooncraft_script::API.iter().chain(tooncraft_script::OBJECTS) {
                ui.monospace(*name);
                ui.label(*what);
                ui.end_row();
            }
        });
    });
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(tl!("Log"));
        if ui.small_button(tl!("Clear")).clicked() {
            app.script.log.clear();
        }
    });
    let mut goto = None;
    egui::ScrollArea::vertical().id_salt("script-log").auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
        if app.script.log.is_empty() {
            ui.weak(tl!("What a script prints, and how it ended, shows up here"));
        }
        let error = if ui.visuals().dark_mode { Color32::from_rgb(255, 130, 120) } else { Color32::from_rgb(170, 30, 20) };
        for (i, l) in app.script.log.iter().enumerate() {
            let text = match l.kind {
                Kind::Output => RichText::new(&l.text).monospace(),
                Kind::Info => RichText::new(&l.text).weak(),
                Kind::Error => RichText::new(&l.text).color(error),
            };
            ui.push_id(i, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(text);
                    if let Some(line) = l.line
                        && ui.small_button(tl!("Go to Line")).on_hover_text(tlf!("Put the cursor on line {n}", n = line)).clicked()
                    {
                        goto = Some(line);
                    }
                });
            });
        }
    });
    if goto.is_some() {
        app.script.goto = goto;
    }
    if run {
        run_editor(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_and_line_starts() {
        assert_eq!(parse_args("a=1\n\n b = two ;c=3\nnoequals\n=x"), vec![("a".into(), "1".into()), ("b".into(), "two".into()), ("c".into(), "3".into())]);
        let t = "ab\ncdé\nf";
        assert_eq!(line_start(t, 1), 0);
        assert_eq!(line_start(t, 2), 3);
        assert_eq!(line_start(t, 3), 7, "chars, not bytes");
        assert_eq!(line_start(t, 99), 8);
        assert_eq!(line_start("", 0), 0);
    }

    #[test]
    fn the_log_is_bounded() {
        let mut s = State::default();
        for i in 0..MAX_LOG + 10 {
            s.say(Kind::Output, i.to_string(), None);
        }
        assert_eq!(s.log.len(), MAX_LOG);
        assert_eq!(s.log[0].text, "10");
    }
}
