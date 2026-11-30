//! Control from other programs: craft-control's loopback channel (docs/control-protocol.md,
//! "Control channel"). It is off until the user turns on Preferences ▸ General ▸ Let other
//! programs control ToonCraft, or the launch passes `--control <PORT|auto>`. Then ToonCraft listens on
//! 127.0.0.1 only, writes a random per-launch token to a file only the user can read, and refuses
//! every connection whose first request does not carry it. Requests are answered on the window's
//! thread between frames, so they see and change exactly what the animator sees, through the same
//! commands and the same undo.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use craft_control::auth::{App, Listen};
use craft_control::server::{Hub, Protocol, Stop, Summary};
use craft_control::{ControlRequest, Effect};
use serde_json::{Value, json};

use crate::app::ToonApp;

pub use tooncraft_interop::control::app;

/// Longest request line: command lists and scripts travel inline.
pub const MAX_LINE: usize = 16 << 20;
/// Requests answered in one frame, so a flood cannot freeze the window.
pub const PER_FRAME: usize = 32;

/// The methods, what they take and what they do (`control.capabilities`).
pub const METHODS: &[(&str, &str, Effect)] = &[
    ("shot.info", "the shot: name, file, size, rate, length, layers, current frame and layer", Effect::ReadsOnly),
    ("shot.revision", "the shot's name (document_id) and a number that moves on every change, undo and redo (revision)", Effect::ReadsOnly),
    ("control.subscribe", "a shot.changed line on this connection each time the revision moves", Effect::ReadsOnly),
    ("engine.apply", "params: one command, as one line of a command file", Effect::Changes),
    ("engine.batch", "params {commands: [...], label?}: several commands as one undo step", Effect::Changes),
    ("script.run", "params {source, args?: {name: value}, label?}: run a script as one undo step", Effect::Changes),
    ("edit.undo", "undo one step", Effect::Changes),
    ("edit.redo", "redo one step", Effect::Changes),
    ("view.go_to", "params {frame?, layer?}: the current frame and layer (from 0)", Effect::ReadsOnly),
    ("file.save", "save the shot to its file (refused when it has none yet)", Effect::WritesFile),
];

struct Toon;

impl Protocol for Toon {
    fn summary(&self, method: &str, params: &Value) -> Summary {
        let known = METHODS.iter().find(|m| m.0 == method);
        Summary {
            what: format!("`{method}`"),
            effect: known.map_or(Effect::Changes, |m| m.2),
            command: known.map(|m| m.0),
            steps: params.get("commands").and_then(Value::as_array).map(Vec::len),
            long: matches!(method, "engine.batch" | "script.run"),
        }
    }
    fn document(&self) -> &'static str {
        "shot"
    }
    fn change_event(&self) -> &'static str {
        "shot.changed"
    }
    fn revision_method(&self) -> &'static str {
        "shot.revision"
    }
    fn docs(&self) -> &'static str {
        "docs/control-protocol.md"
    }
    fn capabilities(&self) -> Value {
        json!({"app": "tooncraft", "methods": METHODS.iter().map(|(m, what, _)| json!({"method": m, "does": what})).collect::<Vec<_>>()})
    }
}

/// A listening control channel. Dropping it stops listening and removes the token files.
pub struct Channel {
    requests: Receiver<ControlRequest>,
    stop: Option<Stop>,
    pub port: u16,
    token: String,
    token_path: Option<PathBuf>,
    /// Where its token files are.
    app: App,
}

impl Channel {
    /// Listen as `listen` says; `wake` repaints the window so a request is answered at once.
    pub fn start(listen: Listen, wake: impl Fn() + Send + Sync + 'static) -> Result<Channel, String> {
        Self::start_for(app(), listen, wake)
    }

    /// [`Channel::start`] with another token folder and environment (tests).
    pub(crate) fn start_for(a: App, listen: Listen, wake: impl Fn() + Send + Sync + 'static) -> Result<Channel, String> {
        let listener = match listen {
            Listen::Exact(p) => std::net::TcpListener::bind(("127.0.0.1", p)),
            Listen::Default => craft_control::auth::bind_with_fallback(a.default_port, craft_control::auth::PORT_TRIES),
        }
        .map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let token = a.env_token().or_else(craft_control::server::new_token).ok_or("no random token could be made")?;
        let token_path = a.token_path(port);
        if let Some(p) = &token_path {
            a.write_token_file(p, &token).map_err(|e| e.to_string())?;
        }
        // only a hint for clients that look for the port; listening works without it
        let _ = a.write_current_port(port);
        let (tx, rx) = channel();
        let hub = Arc::new(Hub::new(Toon, wake, MAX_LINE));
        let stop = hub.listen_stoppable(listener, token.clone(), tx, false).map_err(|e| e.to_string())?;
        Ok(Channel { requests: rx, stop: Some(stop), port, token, token_path, app: a })
    }

    fn close(&mut self) {
        if let Some(s) = self.stop.take() {
            s.stop();
        }
        if let Some(p) = &self.token_path {
            craft_control::auth::remove_token_file(p, &self.token);
        }
        self.app.remove_current_port(self.port, &self.token);
    }

    #[cfg(test)]
    pub(crate) fn token(&self) -> &str {
        &self.token
    }

    #[cfg(test)]
    pub(crate) fn token_path(&self) -> Option<&std::path::Path> {
        self.token_path.as_deref()
    }
}

impl Drop for Channel {
    fn drop(&mut self) {
        self.close();
    }
}

/// What the user and the launch ask for: `--control` wins over the preference.
pub fn wanted(app: &ToonApp) -> Option<Listen> {
    craft_control::auth::plan(app.control_port.and_then(|p| (p != 0).then_some(p)), app.control_port == Some(0) || app.preferences.prefs.allow_control)
}

/// Start or stop the channel when what is wanted changed. Called once a frame; a failure to
/// start is said once in the status bar and not retried until the setting changes.
pub fn sync(app: &mut ToonApp, ctx: &egui::Context) {
    let want = wanted(app);
    if want == app.control_wanted {
        return;
    }
    app.control_wanted = want;
    app.control = None;
    let Some(listen) = want else {
        app.set_status(tl!("Other programs can no longer control ToonCraft"));
        return;
    };
    let wake = ctx.clone();
    match Channel::start(listen, move || wake.request_repaint()) {
        Ok(ch) => {
            app.set_status(tlf!("Other programs can control ToonCraft on port {port}", port = ch.port));
            app.control = Some(ch);
        }
        Err(e) => app.set_status(tlf!("Could not listen for other programs: {error}", error = e)),
    }
}

/// Answer the requests waiting, at most [`PER_FRAME`] of them. Called once a frame.
pub fn serve(app: &mut ToonApp, ctx: &egui::Context) {
    let Some(ch) = app.control.as_ref() else { return };
    // subscribed connections are sent shot.changed when the revision moves
    if craft_control::DOCUMENT_WATCH.subscribed() {
        craft_control::DOCUMENT_WATCH.publish(&app.engine.project.name, app.engine.changes());
    }
    // nothing runs in the middle of a stroke: requests wait their turn until it ends
    if app.engine.is_stroking() {
        return;
    }
    let batch: Vec<ControlRequest> = ch.requests.try_iter().take(PER_FRAME).collect();
    let more = !batch.is_empty();
    for req in batch {
        // cancelled while it waited its turn
        if !req.ticket.take() {
            continue;
        }
        req.started.store(true, std::sync::atomic::Ordering::Relaxed);
        let reply = match answer(app, &req.method, &req.params) {
            Ok(v) => json!({"ok": true, "result": v}),
            Err(e) => json!({"ok": false, "error": e}),
        };
        let _ = req.reply.send(reply);
    }
    if more {
        // more may be waiting behind the ones answered
        ctx.request_repaint();
    }
}

/// What one request does and returns.
pub fn answer(app: &mut ToonApp, method: &str, params: &Value) -> Result<Value, String> {
    match method {
        "shot.info" => Ok(info(app)),
        "shot.revision" | "control.subscribe" => Ok(json!({"document_id": app.engine.project.name, "revision": app.engine.changes()})),
        "engine.apply" => {
            let cmd: tooncraft_engine::Command = serde_json::from_value(params.clone()).map_err(|e| format!("not a command: {e}"))?;
            app.engine.apply(cmd).map_err(|e| e.to_string())?;
            app.clamp_selection();
            Ok(json!({"undo": app.engine.undo_label()}))
        }
        "engine.batch" => {
            let list = params.get("commands").and_then(Value::as_array).ok_or("params.commands must be a list of commands")?;
            if list.len() > tooncraft_engine::macros::MAX_STEPS {
                return Err(format!("at most {} commands in one batch", tooncraft_engine::macros::MAX_STEPS));
            }
            let steps = list
                .iter()
                .enumerate()
                .map(|(i, c)| serde_json::from_value(c.clone()).map_err(|e| format!("command {}: not a command: {e}", i + 1)))
                .collect::<Result<Vec<tooncraft_engine::Command>, String>>()?;
            let n = steps.len();
            let label = params.get("label").and_then(Value::as_str).unwrap_or("Commands from another program").to_string();
            app.engine.play_macro(&label, steps).map_err(|e| e.to_string())?;
            app.clamp_selection();
            Ok(json!({"commands": n}))
        }
        "script.run" => {
            let source = params.get("source").and_then(Value::as_str).ok_or("params.source must be the script's text")?.to_string();
            let label = params.get("label").and_then(Value::as_str).unwrap_or("Script from another program").to_string();
            let args: Vec<(String, String)> = params
                .get("args")
                .and_then(Value::as_object)
                .map(|m| m.iter().map(|(k, v)| (k.clone(), v.as_str().map_or_else(|| v.to_string(), str::to_string))).collect())
                .unwrap_or_default();
            let r = crate::script_panel::run_source(app, &source, &label, &args);
            Ok(json!({
                "output": r.output,
                "commands": r.commands,
                "error": r.error.as_ref().map(|e| json!({"message": e.message, "line": e.line, "column": e.column})),
                "ms": u64::try_from(r.elapsed.as_millis()).unwrap_or(u64::MAX),
            }))
        }
        "edit.undo" => {
            if !app.engine.can_undo() {
                return Err("nothing to undo".into());
            }
            app.undo();
            Ok(json!({"redo": app.engine.redo_label()}))
        }
        "edit.redo" => {
            if !app.engine.can_redo() {
                return Err("nothing to redo".into());
            }
            app.redo();
            Ok(json!({"undo": app.engine.undo_label()}))
        }
        "view.go_to" => {
            if let Some(f) = params.get("frame") {
                app.frame =
                    f.as_u64().and_then(|f| u32::try_from(f).ok()).filter(|f| *f < app.engine.project.length()).ok_or("frame: a frame of the shot, from 0")?;
            }
            if let Some(l) = params.get("layer") {
                app.layer = l
                    .as_u64()
                    .and_then(|l| usize::try_from(l).ok())
                    .filter(|l| *l < app.engine.project.layers.len())
                    .ok_or("layer: a layer of the shot, from 0")?;
            }
            Ok(json!({"frame": app.frame, "layer": app.layer}))
        }
        "file.save" => {
            let path = app.path.clone().ok_or("the shot has no file yet: save it once in ToonCraft")?;
            if app.save_to(&path) { Ok(json!({"path": path.display().to_string()})) } else { Err(app.status.clone()) }
        }
        other => Err(format!("unknown method {other}; control.capabilities lists them")),
    }
}

fn info(app: &ToonApp) -> Value {
    let p = &app.engine.project;
    json!({
        "name": p.name,
        "path": app.path.as_ref().map(|p| p.display().to_string()),
        "width": p.width(),
        "height": p.height(),
        "fps": p.fps(),
        "length": p.length(),
        "frame": app.frame,
        "layer": app.layer,
        "unsaved": app.engine.is_dirty(),
        "undo": app.engine.undo_label(),
        "layers": p.layers.iter().enumerate().map(|(i, l)| json!({"index": i, "name": l.name, "visible": l.visible, "locked": l.locked, "opacity": l.opacity})).collect::<Vec<_>>(),
    })
}
