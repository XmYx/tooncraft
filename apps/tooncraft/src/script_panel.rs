//! The Script panel: a script editor, its arguments, a Run button and the log, over
//! `tooncraft_script` (the same sandboxed Rhai engine and limits as `tooncraft-cli run-script`).
//! A run starts on the current frame and layer, is one undo step named after the script, and
//! changes nothing when it fails; the log says where it failed and Go to Line puts the cursor
//! there. The Script workspace shows this panel beside the canvas.
//!
//! Run, New, Open and Save are registry commands (`script.*`, see `commands.rs`), so they are in
//! Find Command, the menus' shortcuts and the shortcut editor; inside the editor Ctrl+Enter runs
//! too. A script is at most [`max_bytes`] (the engine's own limit) in the editor, on disk and in
//! a run, and the log is capped by lines, line length and total size.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use egui::{Color32, RichText, Ui};

use crate::app::ToonApp;
use crate::dock::Pane;

/// Lines kept in the log; older ones are dropped first.
pub const MAX_LOG: usize = 2_000;
/// Bytes of text the log keeps in all; older lines are dropped first.
pub const MAX_LOG_BYTES: usize = 512 * 1024;
/// Characters of one log line shown; the rest is cut off with an ellipsis.
pub const MAX_LINE_CHARS: usize = 400;
/// Wall-clock limit of a run from the app: it runs on the window's thread, so it is kept short.
pub const APP_TIME_LIMIT: Duration = Duration::from_secs(5);

/// The longest script, in bytes: the engine's limit, so whatever the editor holds can run.
pub fn max_bytes() -> usize {
    tooncraft_script::Limits::default().max_source_bytes
}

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

/// What waits for an answer about unsaved changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Discard {
    New,
    Open,
}

pub struct State {
    pub source: String,
    /// The file the script came from or was saved to.
    pub path: Option<PathBuf>,
    /// Changed since it was opened or saved.
    pub dirty: bool,
    /// `NAME=VALUE`, separated by `;` or new lines, the script's `ARGS`.
    pub args: String,
    pub log: Vec<LogLine>,
    log_bytes: usize,
    /// New or Open asked while the script had unsaved changes.
    pub pending: Option<Discard>,
    /// Put the editor's cursor at the start of this line (1-based) next frame.
    goto: Option<usize>,
}

impl Default for State {
    fn default() -> Self {
        Self { source: STARTER.to_string(), path: None, dirty: false, args: String::new(), log: Vec::new(), log_bytes: 0, pending: None, goto: None }
    }
}

/// `text` cut to [`MAX_LINE_CHARS`] characters.
fn shorten(text: &str) -> String {
    match text.char_indices().nth(MAX_LINE_CHARS) {
        Some((i, _)) => format!("{}…", &text[..i]),
        None => text.to_string(),
    }
}

impl State {
    pub fn say(&mut self, kind: Kind, text: impl AsRef<str>, line: Option<usize>) {
        let text = shorten(text.as_ref());
        self.log_bytes += text.len();
        self.log.push(LogLine { kind, text, line });
        let mut drop = self.log.len().saturating_sub(MAX_LOG);
        let mut bytes = self.log_bytes;
        for l in &self.log[..drop] {
            bytes -= l.text.len();
        }
        while bytes > MAX_LOG_BYTES && drop + 1 < self.log.len() {
            bytes -= self.log[drop].text.len();
            drop += 1;
        }
        self.log.drain(..drop);
        self.log_bytes = bytes;
    }

    pub fn clear_log(&mut self) {
        self.log.clear();
        self.log_bytes = 0;
    }

    /// The bytes the log holds.
    #[cfg(test)]
    pub fn log_bytes(&self) -> usize {
        self.log_bytes
    }

    /// The script's name for the undo step and the log.
    pub fn label(&self) -> String {
        self.path.as_deref().and_then(Path::file_stem).and_then(|s| s.to_str()).map_or_else(|| tl!("Script").to_string(), str::to_string)
    }
}

/// Keep `source` within [`max_bytes`], cut at a character boundary. True when it was cut.
pub fn cap_source(source: &mut String) -> bool {
    let max = max_bytes();
    if source.len() <= max {
        return false;
    }
    let mut end = max;
    while !source.is_char_boundary(end) {
        end -= 1;
    }
    source.truncate(end);
    true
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
        log.say(Kind::Output, line, None);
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

/// Run the script in the editor (`script.run`).
pub fn run_editor(app: &mut ToonApp) {
    let source = app.script.source.clone();
    let label = app.script.label();
    let args = parse_args(&app.script.args);
    run_source(app, &source, &label, &args);
}

/// Read a script file, at most [`max_bytes`] of it: a longer one is refused, whatever size the
/// file system reports.
pub fn read_script(path: &Path) -> Result<String, String> {
    let max = max_bytes();
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take(max as u64 + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() > max {
        return Err(tlf!("a script is at most {n} bytes", n = max).to_string());
    }
    String::from_utf8(bytes).map_err(|_| tl!("the file is not text (UTF-8)").to_string())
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

/// Save the editor's script to `path`; refused when it is over [`max_bytes`]. True when saved.
pub fn save_file(app: &mut ToonApp, path: &Path) -> bool {
    if app.script.source.len() > max_bytes() {
        app.set_status(tlf!("Could not save the script: a script is at most {n} bytes", n = max_bytes()));
        return false;
    }
    match craft_atomic::atomic_write(path, app.script.source.as_bytes()) {
        Ok(()) => {
            app.script.path = Some(path.to_path_buf());
            app.script.dirty = false;
            app.set_status(tlf!("Saved {file}", file = path.display()));
            true
        }
        Err(e) => {
            app.set_status(tlf!("Could not save the script: {error}", error = e));
            false
        }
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

/// `script.save`: to the script's file, or ask where the first time.
pub fn save(app: &mut ToonApp) {
    match app.script.path.clone() {
        Some(p) => {
            save_file(app, &p);
        }
        None => pick_save(app),
    }
}

/// `script.save_as`.
pub fn save_as(app: &mut ToonApp) {
    pick_save(app);
}

fn start_new(app: &mut ToonApp) {
    app.script.source.clear();
    app.script.path = None;
    app.script.dirty = false;
}

/// `script.new` and `script.open`: ask first when the script has unsaved changes.
pub fn new_or_open(app: &mut ToonApp, what: Discard) {
    app.workspace.raise(Pane::Script);
    if app.script.dirty {
        app.script.pending = Some(what);
        return;
    }
    match what {
        Discard::New => start_new(app),
        Discard::Open => pick_open(app),
    }
}

/// The question about unsaved changes, while New or Open waits on it.
fn discard_question(app: &mut ToonApp, ui: &mut Ui) {
    let Some(what) = app.script.pending else { return };
    let mut answer = None;
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.label(tlf!("{name} has changes that are not saved. Discard them?", name = app.script.label()));
        ui.horizontal(|ui| {
            if ui.button(tl!("Discard Changes")).clicked() {
                answer = Some(true);
            }
            if ui.button(tl!("Keep Editing")).clicked() {
                answer = Some(false);
            }
        });
    });
    match answer {
        Some(true) => {
            app.script.pending = None;
            app.script.dirty = false;
            new_or_open(app, what);
        }
        Some(false) => app.script.pending = None,
        None => {}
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

/// The panel's `⋯` menu: the same commands as the File menu's script entries.
pub fn menu(app: &mut ToonApp, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    for id in ["script.new", "script.open", "script.save", "script.save_as"] {
        if let Some(c) = crate::commands::get(id)
            && ui.button(c.label()).clicked()
        {
            crate::commands::run(app, &ctx, id);
        }
    }
    if ui.button(tl!("Clear Log")).clicked() {
        app.script.clear_log();
    }
}

/// The Script panel.
pub fn panel(app: &mut ToonApp, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let editor_id = ui.make_persistent_id("script-editor");
    let mut run = false;
    ui.horizontal(|ui| {
        let key = crate::commands::get("script.run").map(|c| c.key_text(app)).unwrap_or_default();
        if ui.button(tl!("Run")).on_hover_text(tlf!("Run the script on the shot as one undo step ({key}, or Ctrl+Enter in the editor)", key = key)).clicked() {
            run = true;
        }
        if ui.button(tl!("Open…")).clicked() {
            crate::commands::run(app, &ctx, "script.open");
        }
        if ui.button(tl!("Save")).on_hover_text(tl!("Save the script (asks where the first time)")).clicked() {
            crate::commands::run(app, &ctx, "script.save");
        }
        let name = app.script.label();
        let shown = if app.script.dirty { tlf!("{name} (changed)", name = name) } else { name };
        ui.weak(shown);
    });
    discard_question(app, ui);
    let editor_height = (ui.available_height() * 0.55).max(80.0);
    let label = ui.label(tl!("Script"));
    let out = egui::ScrollArea::vertical().id_salt("script-editor-scroll").max_height(editor_height).show(ui, |ui| {
        egui::TextEdit::multiline(&mut app.script.source)
            .id(editor_id)
            .code_editor()
            .char_limit(max_bytes())
            .desired_width(f32::INFINITY)
            .desired_rows(12)
            .lock_focus(true)
            .show(ui)
    });
    let edit = out.inner;
    let edit_resp = edit.response.response.clone().labelled_by(label.id);
    if edit_resp.changed() {
        app.script.dirty = true;
        if cap_source(&mut app.script.source) {
            app.set_status(tlf!("A script is at most {n} bytes; the rest was cut off", n = max_bytes()));
        }
    }
    if edit_resp.has_focus() {
        // the editor keeps the keys; the script commands' own keys still work here
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)) {
            run = true;
        }
        for id in app.keys.dispatch_filtered(&ctx, |id| id.starts_with("script.")) {
            crate::commands::run(app, &ctx, &id);
        }
    }
    if let Some(line) = app.script.goto.take() {
        let mut state = edit.state;
        let at = egui::text::CCursor::new(line_start(&app.script.source, line));
        state.cursor.set_char_range(Some(egui::text::CCursorRange::one(at)));
        state.store(ui.ctx(), editor_id);
        crate::framework::request_focus(ui.ctx(), editor_id);
    }
    // the arguments and the two lists scroll on their own, so the log keeps its place
    let room = (ui.available_height() * 0.45).max(60.0);
    egui::ScrollArea::vertical().id_salt("script-sections").max_height(room).auto_shrink([false, true]).show(ui, |ui| {
        ui.horizontal(|ui| {
            let l = ui.label(tl!("Arguments"));
            ui.add(egui::TextEdit::singleline(&mut app.script.args).hint_text(tl!("name=value; name=value")).char_limit(4096).desired_width(f32::INFINITY))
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
        crate::plugins_ui::section(app, ui);
    });
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(tl!("Log"));
        if ui.small_button(tl!("Clear")).clicked() {
            app.script.clear_log();
        }
    });
    let mut goto = None;
    if app.script.log.is_empty() {
        ui.weak(tl!("What a script prints, and how it ended, shows up here"));
    }
    let error = if ui.visuals().dark_mode { Color32::from_rgb(255, 130, 120) } else { Color32::from_rgb(170, 30, 20) };
    let row = ui.text_style_height(&egui::TextStyle::Body).max(ui.spacing().interact_size.y);
    // only the rows in view are laid out, however long the log is
    egui::ScrollArea::both().id_salt("script-log").auto_shrink([false, false]).stick_to_bottom(true).show_rows(ui, row, app.script.log.len(), |ui, rows| {
        for i in rows {
            let Some(l) = app.script.log.get(i) else { continue };
            let text = match l.kind {
                Kind::Output => RichText::new(&l.text).monospace(),
                Kind::Info => RichText::new(&l.text).weak(),
                Kind::Error => RichText::new(&l.text).color(error),
            };
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    // the button first: a long message never pushes it out of view
                    if let Some(line) = l.line
                        && ui.small_button(tl!("Go to Line")).on_hover_text(tlf!("Put the cursor on line {n}", n = line)).clicked()
                    {
                        goto = Some(line);
                    }
                    ui.add(egui::Label::new(text).extend());
                });
            });
        }
    });
    if goto.is_some() {
        app.script.goto = goto;
    }
    if run {
        crate::commands::run(app, &ctx, "script.run");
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
    fn the_log_is_bounded_by_lines_line_length_and_bytes() {
        let mut s = State::default();
        for i in 0..MAX_LOG + 10 {
            s.say(Kind::Output, i.to_string(), None);
        }
        assert_eq!(s.log.len(), MAX_LOG);
        assert_eq!(s.log[0].text, "10");
        // a huge line is cut short
        s.say(Kind::Output, "x".repeat(256 * 1024), None);
        assert_eq!(s.log.last().map(|l| l.text.chars().count()), Some(MAX_LINE_CHARS + 1));
        // long lines drop older ones by size before the line count is reached
        s.clear_log();
        for _ in 0..MAX_LOG {
            s.say(Kind::Output, "é".repeat(MAX_LINE_CHARS), None);
        }
        assert!(s.log_bytes() <= MAX_LOG_BYTES, "{}", s.log_bytes());
        assert_eq!(s.log_bytes(), s.log.iter().map(|l| l.text.len()).sum::<usize>(), "the count is exact");
        assert!(s.log.len() < MAX_LOG);
    }

    #[test]
    fn scripts_are_capped_in_the_editor_and_on_disk() {
        let max = max_bytes();
        let mut s = "é".repeat(max / 2 + 3);
        assert!(cap_source(&mut s));
        assert!(s.len() <= max && s.chars().all(|c| c == 'é'), "cut at a character boundary");
        let mut small = "ok".to_string();
        assert!(!cap_source(&mut small));
        let dir = std::env::temp_dir().join(format!("tooncraft-script-cap-{}", std::process::id()));
        struct Gone(PathBuf);
        impl Drop for Gone {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _gone = Gone(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let big = dir.join("big.rhai");
        std::fs::write(&big, vec![b' '; max + 1]).unwrap();
        assert!(read_script(&big).is_err(), "one byte over is refused");
        let fits = dir.join("fits.rhai");
        std::fs::write(&fits, vec![b' '; max]).unwrap();
        assert_eq!(read_script(&fits).map(|s| s.len()), Ok(max));
        let binary = dir.join("bin.rhai");
        std::fs::write(&binary, [0xff, 0xfe, 0x00]).unwrap();
        assert!(read_script(&binary).is_err());
        assert!(read_script(&dir.join("missing.rhai")).is_err());
    }
}
