//! UI tests for tool scripts and plugins: discovered from folders, off until enabled, run from a
//! button in the Script panel and from the tool palette, effect stacks added as one undo step.

use egui_kittest::Harness;
use egui_kittest::kittest::{By, Queryable};

use crate::app::ToonApp;
use crate::args::Cli;
use crate::dock::Pane;

struct Gone(std::path::PathBuf);
impl Drop for Gone {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A scripts folder with one tool, and a plugins folder with one good and one broken plugin.
fn folders(name: &str) -> (Gone, std::path::PathBuf, std::path::PathBuf) {
    let root = std::env::temp_dir().join(format!("tooncraft-plugins-ui-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (scripts, plugins) = (root.join("scripts"), root.join("plugins"));
    std::fs::create_dir_all(&scripts).unwrap();
    std::fs::write(scripts.join("mark_first.rhai"), "shot().set_note(0, \"marked\"); print(\"marked\");").unwrap();
    let good = plugins.join("glows");
    std::fs::create_dir_all(&good).unwrap();
    std::fs::write(
        good.join("plugin.json"),
        r#"{"name": "Glows", "version": "0.1", "description": "Glow effects and a helper",
            "tools": [{"id": "rename", "label": "Name the layer Glow", "script": "rename.rhai", "args": {"to": "Glow"}}],
            "effects": [{"id": "soft", "label": "Soft glow", "effects": [{"kind": {"type": "glow", "radius": 6, "intensity": 1.5, "colour": [255, 240, 200]}}, {"kind": {"type": "blur", "radius": 1}}]}]}"#,
    )
    .unwrap();
    std::fs::write(good.join("rename.rhai"), "let l = shot().layer; l.name = ARGS.to;").unwrap();
    let bad = plugins.join("broken");
    std::fs::create_dir_all(&bad).unwrap();
    std::fs::write(bad.join("plugin.json"), "{ not json").unwrap();
    (Gone(root), scripts, plugins)
}

/// Click the control labelled `label`, scrolled into view first.
fn click(h: &mut Harness<'static, ToonApp>, label: &str) {
    h.get_by_label(label).scroll_to_me();
    h.run();
    h.get_by_label(label).click();
    h.run();
}

fn harness(scripts: std::path::PathBuf, plugins: std::path::PathBuf) -> Harness<'static, ToonApp> {
    let ctx = egui::Context::default();
    let mut app = ToonApp::with_context(&ctx, Cli::default()).without_autosave();
    app.plugins.folders = Some((scripts, plugins));
    app.plugins.reload();
    let mut h = Harness::builder().with_size(egui::vec2(1500.0, 1300.0)).with_accessibility_check(true).build_ui_state(
        |ui, app: &mut ToonApp| {
            let ctx = ui.ctx().clone();
            app.tick(&ctx);
            app.draw(ui);
        },
        app,
    );
    h.state_mut().workspace.raise(Pane::Script);
    h.run();
    h.get_by_label("Tools and plugins").click();
    h.run();
    h
}

#[test]
fn scripts_run_from_their_button_and_plugins_wait_until_enabled() {
    let (_gone, scripts, plugins) = folders("enable");
    let mut h = harness(scripts, plugins);
    // the user's script is a button at once
    click(&mut h, "Run mark first");
    assert_eq!(h.state().engine.project.markers.get(&0).map(String::as_str), Some("marked"));
    assert_eq!(h.state().engine.undo_label(), Some("mark first"));
    // the broken plugin says why; the good one is listed but off
    assert!(h.query_by_label_contains("Not loaded").is_some());
    assert!(h.query_by_label("Run Name the layer Glow").is_none(), "off until enabled");
    assert!(crate::plugins_ui::tool(h.state(), "plugin/glows/rename").is_none());
    click(&mut h, "Enable Glows 0.1");
    assert_eq!(h.state().preferences.prefs.plugins_enabled, ["glows"]);
    // its tool runs with its arguments, its effect stack is one undo step
    click(&mut h, "Run Name the layer Glow");
    let layer = h.state().layer;
    assert_eq!(h.state().engine.project.layers[layer].name, "Glow", "{:?} {}", h.state().script.log, h.state().status);
    let before = h.state().engine.project.layers[layer].effects.len();
    let steps = h.state().engine.undo_len();
    click(&mut h, "Add Soft glow to the Layer");
    assert_eq!(h.state().engine.project.layers[layer].effects.len(), before + 2);
    assert_eq!(h.state().engine.undo_len(), steps + 1);
    // turned off again, its tool is gone
    click(&mut h, "Enable Glows 0.1");
    assert!(crate::plugins_ui::tool(h.state(), "plugin/glows/rename").is_none());
}

#[test]
fn a_tool_script_becomes_a_tool_palette_button() {
    let (_gone, scripts, plugins) = folders("palette");
    let mut h = harness(scripts, plugins);
    click(&mut h, "Add to Palette");
    let shown = h.state().preferences.prefs.palettes.shown;
    assert!(h.state().preferences.prefs.palettes.sets[shown].commands.iter().any(|c| c == "script:user/mark_first.rhai"));
    // the palette keeps it through sanitizing (a saved preferences file)
    let kept = h.state().preferences.prefs.palettes.clone().sanitized();
    assert!(kept.sets[shown].commands.iter().any(|c| c == "script:user/mark_first.rhai"));
    // the palette panel shows it as a button that runs the script
    h.state_mut().workspace.raise(Pane::Palette);
    h.run();
    h.run();
    h.get(By::new().role(egui::Role::Button).label("mark first")).click();
    h.run();
    assert_eq!(h.state().engine.project.markers.get(&0).map(String::as_str), Some("marked"));
    // a script that is gone leaves a disabled button, not a crash
    h.state_mut().plugins.scripts.clear();
    h.run();
    h.get(By::new().role(egui::Role::Button).label("user/mark_first.rhai"));
}
