//! UI tests for the Compositing panel and workspace: build the graph from the layers, add and
//! link nodes, key a transform, view a node, all from the panel; the keyboard reaches it. The
//! accessibility check is on.

use egui::{Key, Role, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{By, NodeT, Queryable};
use tooncraft_doc::comp::NodeKind;
use tooncraft_engine::{Command, CompEdit};

use crate::app::ToonApp;
use crate::args::Cli;

fn harness_with(cli: Cli) -> Harness<'static, ToonApp> {
    let ctx = egui::Context::default();
    let app = ToonApp::with_context(&ctx, cli).without_autosave();
    let mut h = crate::framework::kittest().with_size(vec2(1700.0, 1050.0)).with_accessibility_check(true).with_max_steps(8).build_ui_state(
        |ui, app: &mut ToonApp| {
            let ctx = ui.ctx().clone();
            app.tick(&ctx);
            app.draw(ui);
        },
        app,
    );
    h.run();
    h
}

fn harness() -> Harness<'static, ToonApp> {
    let mut h = harness_with(Cli::default());
    h.state_mut().workspace.raise(crate::dock::Pane::Compositing);
    h.run();
    h.run();
    h
}

fn click(h: &mut Harness<'static, ToonApp>, label: &str) {
    h.get_by_label(label).scroll_to_me();
    h.run();
    h.get_by_label(label).click();
    h.run();
}

/// Open the combo box `label` and choose `option`.
fn choose(h: &mut Harness<'static, ToonApp>, label: &str, option: &str) {
    h.get(By::new().role(Role::ComboBox).label(label)).scroll_to_me();
    h.run();
    h.get(By::new().role(Role::ComboBox).label(label)).click();
    h.run();
    // an option is a button; a node's header with the same name is a label
    h.get(By::new().role(Role::Button).label(option)).click();
    h.run();
}

fn output(app: &ToonApp) -> u64 {
    app.engine.project.comp.nodes.iter().find(|n| n.kind == NodeKind::Output).map(|n| n.id).unwrap_or(0)
}

#[test]
fn build_add_link_and_view_from_the_panel() {
    let mut h = harness();
    assert!(h.state_mut().run(Command::AddLayer { name: "Top".into(), index: None }));
    h.run();
    h.get_by_label("No nodes yet. Build the graph from the layers, or add nodes.");
    click(&mut h, "Build From Layers");
    assert!(h.state().engine.project.comp.active());
    assert_eq!(h.state().engine.undo_label(), Some("Compositing graph from layers"));
    let before = h.state().engine.project.comp.nodes.len();
    // a blur from the catalogue, then fed by the blend and feeding the output
    choose(&mut h, "Add node", "Soft blur");
    assert_eq!(h.state().engine.project.comp.nodes.len(), before + 1);
    let blur = h.state().engine.project.comp.nodes.iter().map(|n| n.id).max().unwrap();
    let out = output(h.state());
    let blend = h.state().engine.project.comp.source(out, 0).unwrap();
    choose(&mut h, &format!("Picture of {blur} Soft blur"), &format!("{blend} Blend"));
    assert_eq!(h.state().engine.project.comp.source(blur, 0), Some(blend));
    choose(&mut h, &format!("Picture of {out} Output"), &format!("{blur} Soft blur"));
    assert_eq!(h.state().engine.project.comp.source(out, 0), Some(blur));
    assert_eq!(h.state().engine.undo_label(), Some("Link nodes"));
    // a loop is not offered: the blend cannot take the blur that it feeds
    h.get(By::new().role(Role::ComboBox).label(&format!("Back of {blend} Blend"))).click();
    h.run();
    let looped = h.query_all(By::new().role(Role::Button).label(&format!("{blur} Soft blur"))).any(|n| n.accesskit_node().is_disabled());
    assert!(looped, "the looping choice is greyed out");
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().engine.project.comp.source(blur, 0), Some(blend), "nothing changed");
    // the blur's own settings are the effect's
    h.get_by_label("Radius");
    // view the blur: the viewer shows its picture
    click(&mut h, &format!("View {blur} Soft blur"));
    h.get(By::new().role(Role::Image).label(&format!("Node {blur} Soft blur at frame 1")));
    // unlinking the output falls back to the layer stack, and says so
    choose(&mut h, &format!("Picture of {out} Output"), "Nothing");
    assert!(!h.state().engine.project.comp.active());
    h.get_by_label("Nothing is linked to the output, so the layer stack is shown.");
    click(&mut h, &format!("Remove {blur} Soft blur"));
    assert!(h.state().engine.project.comp.node(blur).is_none());
    assert_eq!(h.state().comp_ui.view, None, "the viewer lets go of a removed node");
}

#[test]
fn a_transform_node_is_keyed_from_the_panel() {
    let mut h = harness();
    h.state_mut().run(Command::EditComp { edit: CompEdit::FromLayers });
    h.run();
    choose(&mut h, "Add node", "Transform");
    let t = h.state().engine.project.comp.nodes.iter().map(|n| n.id).max().unwrap();
    h.get_by_label("Move across");
    h.get_by_label("Turn");
    click(&mut h, "Key Transform Here");
    h.state_mut().frame = 3;
    h.run();
    click(&mut h, "Key Transform Here");
    let NodeKind::Transform { keys, .. } = &h.state().engine.project.comp.node(t).unwrap().kind else { panic!("a transform") };
    assert_eq!(keys.iter().map(|k| k.frame).collect::<Vec<_>>(), [0, 3]);
    h.get_by_label("2 keys");
    click(&mut h, "Remove Transform Key");
    let NodeKind::Transform { keys, .. } = &h.state().engine.project.comp.node(t).unwrap().kind else { panic!("a transform") };
    assert_eq!(keys.len(), 1);
}

#[test]
fn the_keyboard_switches_the_graph() {
    let mut h = harness();
    h.state_mut().run(Command::EditComp { edit: CompEdit::FromLayers });
    h.run();
    assert!(h.state().engine.project.comp.enabled);
    h.get(By::new().role(Role::CheckBox).label("Use the Compositing Graph")).focus();
    h.run();
    h.key_press(Key::Space);
    h.run();
    assert!(!h.state().engine.project.comp.enabled, "Space on the focused checkbox switches it off");
}

#[test]
fn the_composite_workspace_puts_the_panel_in_front() {
    let h = harness_with(Cli { layout: Some("compositing".into()), ..Default::default() });
    assert_eq!(h.state().workspaces.active, Some(crate::workspaces::Kind::Composite));
    h.get_by_label("Use the Compositing Graph");
    h.get_by_label("Add node");
}

#[test]
fn a_node_s_right_click_menu_views_disconnects_and_deletes_it() {
    let mut h = harness();
    assert!(crate::commands::run(h.state_mut(), &egui::Context::default(), "comp.from_layers"));
    h.run();
    let out = output(h.state());
    let src = h.state().engine.project.comp.source(out, 0).unwrap();
    let name = crate::comp_view::node_title(&h.state().engine.project.comp.node(src).unwrap().kind, &h.state().engine.project);
    let head = format!("{src} {name}");
    // without a target the node commands say why
    assert!(crate::commands::get("comp.delete_node").is_some_and(|c| (c.enabled)(h.state()).is_err()));
    h.get(By::new().role(Role::Label).label(&head)).scroll_to_me();
    h.run();
    h.get(By::new().role(Role::Label).label(&head)).click_secondary();
    h.run();
    click(&mut h, "View Node");
    assert_eq!(h.state().comp_ui.view, Some(src));
    h.get(By::new().role(Role::Label).label(&head)).click_secondary();
    h.run();
    click(&mut h, "Disconnect Node");
    assert_eq!(h.state().engine.project.comp.source(out, 0), None);
    assert!(h.state().engine.project.comp.links.iter().all(|l| l.from != src && l.to != src), "every link of it");
    assert_eq!(h.state().engine.undo_label(), Some("Disconnect node"));
    h.state_mut().engine.undo().unwrap();
    h.run();
    assert_eq!(h.state().engine.project.comp.source(out, 0), Some(src), "one undo step brings them all back");
    h.get(By::new().role(Role::Label).label(&head)).click_secondary();
    h.run();
    click(&mut h, "Delete Node");
    assert!(h.state().engine.project.comp.node(src).is_none());
}

#[test]
fn the_graph_commands_run_from_the_registry_and_a_setting_edit_undoes() {
    let mut h = harness();
    let ctx = egui::Context::default();
    assert!(!crate::commands::run(h.state_mut(), &ctx, "comp.enabled"), "no graph yet: says why");
    assert!(crate::commands::run(h.state_mut(), &ctx, "comp.from_layers"));
    let on = crate::commands::get("comp.enabled").and_then(|c| c.checked).unwrap();
    assert!(on(h.state()));
    assert!(crate::commands::run(h.state_mut(), &ctx, "comp.enabled"));
    assert!(!on(h.state()));
    assert!(crate::commands::run(h.state_mut(), &ctx, "comp.add_node"));
    h.run();
    h.run();
    assert!(h.get(By::new().role(Role::ComboBox).label("Add node")).accesskit_node().is_focused(), "the catalogue has the focus");
    // a setting edited in the panel is one undo step
    choose(&mut h, "Add node", "Mask by brightness");
    let m = h.state().engine.project.comp.nodes.iter().map(|n| n.id).max().unwrap();
    let before = h.state().engine.project.comp.clone();
    // the new node is last in the list: bring its setting into the panel before clicking it
    h.get(By::new().role(Role::CheckBox).label("Keep the outside")).scroll_to_me();
    h.run();
    h.get(By::new().role(Role::CheckBox).label("Keep the outside")).click();
    h.run();
    assert_eq!(h.state().engine.project.comp.node(m).map(|n| n.kind.clone()), Some(NodeKind::Mask { invert: true, luma: true }));
    assert_eq!(h.state().engine.undo_label(), Some("Node settings"));
    h.state_mut().engine.undo().unwrap();
    assert_eq!(h.state().engine.project.comp, before);
}
