//! UI tests of the quality-of-life pass's panels slice: a new window starts with a few panels
//! whose tabs read, every other panel opens in its own place, and the timeline's zoom buttons.

use std::collections::HashSet;

use egui::{Key, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{By, NodeT, Queryable};

use crate::app::ToonApp;
use crate::args::Cli;
use crate::dock::{Pane, STARTING};

fn harness() -> Harness<'static, ToonApp> {
    let ctx = egui::Context::default();
    let app = ToonApp::with_context(&ctx, Cli { demo: true, ..Default::default() }).without_autosave();
    let mut h = crate::framework::kittest().with_size(vec2(1600.0, 1000.0)).with_accessibility_check(true).build_ui_state(
        |ui, app: &mut ToonApp| {
            let ctx = ui.ctx().clone();
            app.tick(&ctx);
            app.draw(ui);
        },
        app,
    );
    h.run();
    h.run();
    h
}

#[test]
fn a_new_window_starts_with_few_panels_and_no_two_tabs_read_alike() {
    let h = harness();
    for pane in Pane::ALL {
        assert_eq!(h.state().workspace.is_open(pane), STARTING.contains(&pane), "{pane:?} at the start");
    }
    // every tab's name is its own, and every tab is wide enough to show it (a crowded strip
    // shrinks its tabs to three letters, which is how "Brush" and "Brushes" came to read alike)
    let tabs: Vec<String> = h.query_all(By::new().role(egui::Role::Tab)).filter_map(|n| n.accesskit_node().label()).collect();
    assert!(tabs.len() >= 6 && tabs.len() <= STARTING.len(), "the starting tabs: {tabs:?}");
    let mut names = HashSet::new();
    for name in &tabs {
        assert!(names.insert(name.clone()), "two tabs are named {name}: {tabs:?}");
    }
    for tab in h.query_all(By::new().role(egui::Role::Tab)) {
        let Some(name) = tab.accesskit_node().label() else { continue };
        let room = tab.rect().width();
        assert!(room >= 5.0 * name.chars().count() as f32, "the {name} tab has {room} points for its name");
    }
    for name in ["Colour", "Brush", "Brush Library", "Layers", "Onion Skin", "Camera"] {
        assert!(tabs.iter().any(|t| t == name), "{name} has a tab: {tabs:?}");
    }
    // the full layout still has a place for every panel
    let home = crate::dock::home_layout();
    for pane in Pane::ALL {
        assert!(home.contains(&pane), "{pane:?} has a home");
    }
}

#[test]
fn every_panel_closed_at_the_start_opens_and_draws() {
    let mut h = harness();
    for pane in Pane::ALL.into_iter().filter(|p| !STARTING.contains(p)) {
        assert!(!h.state().workspace.is_open(pane));
        h.state_mut().workspace.raise(pane);
        h.run();
        h.run();
        assert!(h.state().workspace.is_open(pane), "{pane:?} opens");
        let title = crate::panel_views::view(pane).title();
        assert!(h.query_all(By::new().role(egui::Role::Tab).label(&title)).count() == 1, "{pane:?} has its tab, {title}");
    }
}

#[test]
fn the_timeline_header_zooms_the_frames_from_the_keyboard() {
    let mut h = harness();
    let zoom = h.state().tl.zoom;
    h.get(By::new().role(egui::Role::Button).label("Zoom the timeline in")).focus();
    h.run();
    h.key_press(Key::Space);
    h.run();
    assert!(h.state().tl.zoom > zoom, "wider frames");
    h.get(By::new().role(egui::Role::Button).label("Zoom the timeline out")).focus();
    h.run();
    h.key_press(Key::Space);
    h.run();
    h.key_press(Key::Space);
    h.run();
    assert!(h.state().tl.zoom < zoom, "narrower frames");
}
