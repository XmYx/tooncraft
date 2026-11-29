//! The control channel end to end: a real loopback connection, answered by the app between frames.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use craft_control::auth::{App, Listen};
use serde_json::{Value, json};

use crate::app::ToonApp;
use crate::args::Cli;
use crate::control::Channel;

fn dir_named(test: &str) -> Option<PathBuf> {
    Some(std::env::temp_dir().join(format!("tooncraft-control-{test}-{}", std::process::id())))
}

// one folder per test (the App takes a plain fn): tests run in parallel and each removes its own
fn dir_drive() -> Option<PathBuf> {
    dir_named("drive")
}
fn dir_refuse() -> Option<PathBuf> {
    dir_named("refuse")
}
fn dir_watch() -> Option<PathBuf> {
    dir_named("watch")
}

/// The token files go to the test's own folder, never the user's config.
fn test_app(data_dir: fn() -> Option<PathBuf>) -> App {
    App { name: "ToonCraft", data_dir, env: |_| None, utc: |_| String::new(), default_port: tooncraft_interop::control::DEFAULT_PORT }
}

struct Gone(PathBuf);
impl Drop for Gone {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Send `lines` on one connection from a thread while the "window" answers between frames;
/// the replies, in order.
fn exchange(app: &mut ToonApp, ctx: &egui::Context, lines: Vec<Value>) -> Vec<Value> {
    let port = app.control.as_ref().map(|c| c.port).unwrap();
    let client = std::thread::spawn(move || {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        let mut r = BufReader::new(s.try_clone().unwrap());
        let mut out = Vec::new();
        for l in lines {
            writeln!(s, "{l}").unwrap();
            let mut reply = String::new();
            if r.read_line(&mut reply).unwrap() == 0 {
                break;
            }
            out.push(serde_json::from_str::<Value>(&reply).unwrap());
        }
        out
    });
    let start = Instant::now();
    while !client.is_finished() {
        assert!(start.elapsed() < Duration::from_secs(30), "the client never finished");
        crate::control::serve(app, ctx);
        std::thread::sleep(Duration::from_millis(2));
    }
    client.join().unwrap()
}

#[test]
fn other_programs_drive_the_shot_through_commands_scripts_and_undo() {
    let _gone = Gone(dir_drive().unwrap());
    let ctx = egui::Context::default();
    let mut app = ToonApp::with_context(&ctx, Cli::default()).without_autosave();
    let ch = Channel::start_for(test_app(dir_drive), Listen::Exact(0), || {}).unwrap();
    let token = ch.token().to_string();
    let token_file = ch.token_path().map(PathBuf::from).unwrap();
    assert_eq!(std::fs::read_to_string(&token_file).unwrap().trim(), token, "the token is in the file only the user reads");
    app.control = Some(ch);
    let layers = app.engine.project.layers.len();
    let replies = exchange(
        &mut app,
        &ctx,
        vec![
            json!({"token": token, "id": 1, "method": "shot.info"}),
            json!({"id": 2, "method": "engine.apply", "params": {"cmd": "add_layer", "name": "From outside"}}),
            json!({"id": 3, "method": "engine.batch", "params": {"label": "Two notes", "commands": [{"cmd": "set_marker", "frame": 0, "text": "a"}, {"cmd": "set_marker", "frame": 1, "text": "b"}]}}),
            json!({"id": 4, "method": "script.run", "params": {"source": "print(ARGS.who); go_to(1);", "args": {"who": "agent"}}}),
            json!({"id": 5, "method": "script.run", "params": {"source": "shot().layer(99);"}}),
            json!({"id": 6, "method": "edit.undo"}),
            json!({"id": 7, "method": "view.go_to", "params": {"frame": 99999}}),
            json!({"id": 8, "method": "no.such"}),
            json!({"id": 9, "method": "control.capabilities"}),
            json!({"id": 10, "method": "engine.apply", "params": {"cmd": "new_drawing", "layer": 999, "frame": 0}}),
        ],
    );
    assert_eq!(replies.len(), 10, "{replies:?}");
    let ok = |i: usize| replies[i]["ok"] == json!(true);
    assert!(ok(0) && replies[0]["result"]["layers"].as_array().is_some_and(|l| l.len() == layers), "{}", replies[0]);
    assert!(ok(1) && ok(2) && ok(3), "{replies:?}");
    assert_eq!(replies[3]["result"]["output"], json!(["agent"]));
    assert!(ok(4) && replies[4]["result"]["error"]["line"] == json!(1), "a failed script is reported, not a failed request: {}", replies[4]);
    assert!(ok(5), "{}", replies[5]);
    assert!(!ok(6) && !ok(7) && !ok(9), "{replies:?}");
    assert!(ok(8) && replies[8]["result"]["methods"].as_array().is_some_and(|m| m.len() == crate::control::METHODS.len()));
    // the script changed nothing but the frame (no undo step), so the undo took back the batch,
    // all of it as one step
    assert_eq!(app.engine.project.layers.len(), layers + 1);
    assert!(app.engine.project.markers.is_empty(), "undo took back the batch as one step");
    assert_eq!(app.frame, 1, "the script moved the user");
    // dropping the channel closes the port and removes the token file
    app.control = None;
    assert!(!token_file.exists());
}

#[test]
fn a_connection_without_the_token_is_refused_and_nothing_runs() {
    let _gone = Gone(dir_refuse().unwrap());
    let ctx = egui::Context::default();
    let mut app = ToonApp::with_context(&ctx, Cli::default()).without_autosave();
    app.control = Some(Channel::start_for(test_app(dir_refuse), Listen::Exact(0), || {}).unwrap());
    let before = app.engine.project.clone();
    let replies = exchange(&mut app, &ctx, vec![json!({"token": "0".repeat(64), "method": "engine.apply", "params": {"cmd": "add_layer", "name": "x"}})]);
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0]["ok"], json!(false));
    assert_eq!(app.engine.project, before);
}

#[test]
fn the_launch_flag_wins_over_the_setting_and_both_default_off() {
    let ctx = egui::Context::default();
    let mut app = ToonApp::with_context(&ctx, Cli::default()).without_autosave();
    assert_eq!(crate::control::wanted(&app), None, "off by default");
    app.preferences.prefs.allow_control = true;
    assert_eq!(crate::control::wanted(&app), Some(Listen::Default));
    app.control_port = Some(31_000);
    assert_eq!(crate::control::wanted(&app), Some(Listen::Exact(31_000)));
    app.preferences.prefs.allow_control = false;
    app.control_port = Some(0);
    assert_eq!(crate::control::wanted(&app), Some(Listen::Default), "--control auto");
    let parse = |v: &[&str]| crate::args::parse(v.iter().map(|s| s.to_string()));
    use crate::args::Launch;
    assert_eq!(parse(&["--control", "auto"]), Ok(Launch::Run(Box::new(Cli { control: Some(0), ..Default::default() }))));
    assert_eq!(parse(&["--control", "27400"]), Ok(Launch::Run(Box::new(Cli { control: Some(27_400), ..Default::default() }))));
    assert!(parse(&["--control", "nope"]).is_err());
    assert!(parse(&["--control"]).is_err());
}

#[test]
fn subscribers_hear_every_change_and_nothing_runs_mid_stroke() {
    let _gone = Gone(dir_watch().unwrap());
    let ctx = egui::Context::default();
    let mut app = ToonApp::with_context(&ctx, Cli::default()).without_autosave();
    app.control = Some(Channel::start_for(test_app(dir_watch), Listen::Exact(0), || {}).unwrap());
    let token = app.control.as_ref().map(|c| c.token().to_string()).unwrap();
    let r = exchange(&mut app, &ctx, vec![json!({"token": token, "method": "shot.revision"})]);
    let first = r[0]["result"]["revision"].as_u64().unwrap();
    assert_eq!(r[0]["result"]["document_id"], json!(app.engine.project.name));
    // the revision is the engine's change counter: an edit and its undo both move it
    app.run(tooncraft_engine::Command::AddLayer { name: "x".into(), index: None });
    app.undo();
    let r = exchange(&mut app, &ctx, vec![json!({"token": token, "method": "shot.revision"})]);
    assert_eq!(r[0]["result"]["revision"].as_u64(), Some(first + 2));
    // a request sent while a stroke is half drawn waits until the stroke ends
    let port = app.control.as_ref().map(|c| c.port).unwrap();
    let client = std::thread::spawn(move || {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        writeln!(s, "{}", json!({"token": token, "method": "engine.apply", "params": {"cmd": "add_layer", "name": "after"}})).unwrap();
        let mut reply = String::new();
        BufReader::new(s).read_line(&mut reply).unwrap();
        reply
    });
    let layers = app.engine.project.layers.len();
    let brush = tooncraft_brush::Brush::preset(tooncraft_brush::BrushKind::Pencil);
    app.engine.begin_stroke(0, 0, brush).unwrap();
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(300) {
        crate::control::serve(&mut app, &ctx);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(app.engine.project.layers.len(), layers, "nothing ran during the stroke");
    app.engine.end_stroke().unwrap();
    while !client.is_finished() {
        assert!(start.elapsed() < Duration::from_secs(30));
        crate::control::serve(&mut app, &ctx);
        std::thread::sleep(Duration::from_millis(2));
    }
    let reply: Value = serde_json::from_str(&client.join().unwrap()).unwrap();
    assert_eq!(reply["ok"], json!(true), "{reply}");
    assert_eq!(app.engine.project.layers.len(), layers + 1);
}
