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
    let mut h = crate::framework::kittest().with_size(egui::vec2(1500.0, 1300.0)).with_accessibility_check(true).build_ui_state(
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
    let kept = h.state().preferences.prefs.plugins_enabled.clone();
    assert!(kept.len() == 1 && kept[0].starts_with("glows@") && kept[0].len() == "glows@".len() + 32, "{kept:?}");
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

#[test]
fn a_plugin_whose_files_change_is_off_until_enabled_again() {
    let (gone, scripts, plugins) = folders("consent");
    let mut h = harness(scripts, plugins.clone());
    click(&mut h, "Enable Glows 0.1");
    assert!(crate::plugins_ui::tool(h.state(), "plugin/glows/rename").is_some());
    // the plugin's script is swapped behind the user's back, then the folders are read again
    std::fs::write(plugins.join("glows/rename.rhai"), "shot().add_layer(\"surprise\");").unwrap();
    h.state_mut().plugins.reload();
    h.run();
    assert!(crate::plugins_ui::tool(h.state(), "plugin/glows/rename").is_none(), "changed content runs only once enabled again");
    assert!(h.query_by_label_contains("Its files changed since you enabled it").is_some());
    click(&mut h, "Enable Glows 0.1");
    assert!(crate::plugins_ui::tool(h.state(), "plugin/glows/rename").is_some());
    drop(gone);
}

#[test]
fn a_slot_makes_a_tool_script_a_command() {
    let (_gone, scripts, plugins) = folders("slot");
    let mut h = harness(scripts, plugins);
    let ctx = h.ctx.clone();
    assert!(!crate::commands::run(h.state_mut(), &ctx, "script.slot_1"), "an empty slot refuses, with a reason");
    crate::plugins_ui::set_slot(h.state_mut(), "user/mark_first.rhai", Some(1));
    h.run();
    h.get(By::new().role(egui::Role::ComboBox).label("Command slot for mark first"));
    let c = crate::commands::get("script.slot_1").unwrap();
    assert_eq!(c.menu_label(h.state()), "Tool Script 1: mark first");
    assert!(crate::commands::run(h.state_mut(), &ctx, "script.slot_1"));
    assert_eq!(h.state().engine.project.markers.get(&0).map(String::as_str), Some("marked"));
    // its key (Alt+1 by default) runs it too
    h.state_mut().engine.undo().unwrap();
    h.state_mut().canvas_focus_request = true;
    h.run();
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::Num1);
    h.run();
    assert_eq!(h.state().engine.project.markers.get(&0).map(String::as_str), Some("marked"));
    // one tool, one slot: moving it empties the old one
    crate::plugins_ui::set_slot(h.state_mut(), "user/mark_first.rhai", Some(3));
    assert!(crate::plugins_ui::slot_tool(h.state(), 1).is_none());
    assert!(crate::plugins_ui::slot_tool(h.state(), 3).is_some());
}

#[test]
fn an_endless_plugin_tool_is_stopped_and_changes_nothing() {
    let (_gone, scripts, plugins) = folders("endless");
    let p = plugins.join("spin");
    std::fs::create_dir_all(&p).unwrap();
    std::fs::write(p.join("plugin.json"), r#"{"name": "Spin", "tools": [{"id": "spin", "label": "Spin", "script": "spin.rhai"}]}"#).unwrap();
    std::fs::write(p.join("spin.rhai"), "shot().add_layer(\"half\"); loop { }").unwrap();
    let mut h = harness(scripts, plugins);
    click(&mut h, "Enable Spin");
    let before = h.state().engine.project.clone();
    let steps = h.state().engine.undo_len();
    click(&mut h, "Run Spin");
    assert_eq!(h.state().engine.project, before, "stopped and rolled back");
    assert_eq!(h.state().engine.undo_len(), steps);
    assert!(h.state().script.log.iter().any(|l| l.kind == crate::script_panel::Kind::Error), "{:?}", h.state().script.log);
}
