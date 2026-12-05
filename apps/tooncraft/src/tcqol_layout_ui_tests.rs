//! Layout checks of the quality-of-life pass: every form panel keeps its controls inside its own
//! edges at the width the default layout gives it, and off the edges by the body margin.

use egui_kittest::Harness;
use egui_kittest::kittest::{By, NodeT, Queryable};

use crate::app::ToonApp;
use crate::args::Cli;
use crate::dock::Pane;

/// The window at its usual width and `height` tall.
fn harness(height: f32) -> Harness<'static, ToonApp> {
    let ctx = egui::Context::default();
    let app = ToonApp::with_context(&ctx, Cli { demo: true, ..Default::default() }).without_autosave();
    let mut h = crate::framework::kittest().with_size(egui::vec2(1600.0, height)).with_accessibility_check(true).build_ui_state(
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

/// The roles of the controls and texts a panel lays out (containers and windows are left out:
/// a scrolling list is as wide as what it holds).
fn laid_out(role: egui::accesskit::Role) -> bool {
    use egui::accesskit::Role;
    matches!(
        role,
        Role::Button
            | Role::CheckBox
            | Role::RadioButton
            | Role::ComboBox
            | Role::Slider
            | Role::SpinButton
            | Role::TextInput
            | Role::MultilineTextInput
            | Role::Label
            | Role::Image
    )
}

/// The controls of `pane` that start inside its body and end past its right edge, as
/// "role name (points past the edge)".
fn past_the_edge(h: &Harness<'static, ToonApp>, pane: Pane) -> Vec<String> {
    let Some(body) = crate::panel_chrome::body_rect(pane) else { return vec![format!("{pane:?} was not drawn")] };
    h.query_all(By::new())
        .filter(|n| laid_out(n.accesskit_node().role()))
        .filter_map(|n| {
            let r = n.rect();
            let inside = r.width() > 0.0 && r.left() >= body.left() - 0.5 && r.left() < body.right() && body.y_range().contains(r.center().y);
            let over = r.right() - body.right();
            (inside && over > 1.0).then(|| {
                let node = n.accesskit_node();
                let name = node.label().or_else(|| node.value()).unwrap_or_default();
                format!("{:?} {name:?} (+{over:.0})", node.role())
            })
        })
        .collect()
}

#[test]
fn no_form_panel_shows_a_control_past_its_right_edge_at_the_default_width() {
    // a tall window, so the long panels show what is below their fold at the usual height
    let mut h = harness(2400.0);
    let mut found = Vec::new();
    for pane in Pane::ALL.into_iter().filter(|p| !crate::panel_chrome::edge_to_edge(*p)) {
        h.state_mut().workspace.raise(pane);
        // a pass to raise the panel, one to lay it out, one for rows that size from the last pass
        h.run();
        h.run();
        h.run();
        for line in past_the_edge(&h, pane) {
            found.push(format!("{pane:?}: {line}"));
        }
    }
    assert!(found.is_empty(), "controls past their panel's right edge:\n{}", found.join("\n"));
}

#[test]
fn a_form_panel_keeps_its_controls_off_its_left_edge() {
    let mut h = harness(1000.0);
    h.state_mut().workspace.raise(Pane::Camera);
    h.run();
    h.run();
    let body = crate::panel_chrome::body_rect(Pane::Camera).expect("the Camera panel is drawn");
    let margin = f32::from(crate::panel_chrome::BODY_MARGIN.left);
    let editing = h.get(By::new().role(egui::Role::ComboBox).label("Editing")).rect();
    assert!(body.contains(editing.center()), "the camera picker is in the Camera panel");
    let leftmost = h
        .query_all(By::new())
        .filter(|n| laid_out(n.accesskit_node().role()))
        .map(|n| n.rect())
        .filter(|r| r.width() > 0.0 && body.contains(r.center()))
        .map(|r| r.left())
        .fold(f32::INFINITY, f32::min);
    assert!(leftmost >= body.left() + margin - 0.5, "the leftmost control starts {} points in, the margin is {margin}", leftmost - body.left());
    // the canvas and the timeline draw up to their edges
    assert!(crate::panel_chrome::edge_to_edge(Pane::Canvas) && crate::panel_chrome::edge_to_edge(Pane::Timeline));
}
