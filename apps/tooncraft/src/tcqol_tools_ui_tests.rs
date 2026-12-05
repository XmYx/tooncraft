//! UI tests of the quality-of-life pass's tools and icons slice: the tool options' modes and
//! actions as icon buttons that keep their names and states, the tool menu's rows, and the icon
//! rows of the Effects, History, Pegs and Shots panels. Keyboard tests move the focus and press
//! keys.

use egui::{Key, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{By, NodeT, Queryable};

use crate::app::{SelectMode, Tool, ToonApp};
use crate::args::Cli;
use crate::dock::Pane;

fn harness_with(cli: Cli) -> Harness<'static, ToonApp> {
    let ctx = egui::Context::default();
    let app = ToonApp::with_context(&ctx, cli).without_autosave();
    let mut h = crate::framework::kittest().with_size(vec2(1700.0, 1100.0)).with_accessibility_check(true).build_ui_state(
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

fn harness() -> Harness<'static, ToonApp> {
    harness_with(Cli { demo: true, ..Default::default() })
}

/// Focus the button named `name` and press Space on it.
fn press(h: &mut Harness<'static, ToonApp>, name: &str) {
    h.get(By::new().role(egui::Role::Button).label(name)).focus();
    h.run();
    h.key_press(Key::Space);
    h.run();
}

fn button<'a>(h: &'a Harness<'static, ToonApp>, name: &'a str) -> egui_kittest::Node<'a> {
    h.get(By::new().role(egui::Role::Button).label(name))
}

fn toggled(h: &Harness<'static, ToonApp>, name: &str) -> Option<bool> {
    button(h, name).accesskit_node().toggled().map(|t| t == egui::accesskit::Toggled::True)
}

fn disabled(h: &Harness<'static, ToonApp>, name: &str) -> bool {
    button(h, name).accesskit_node().is_disabled()
}

#[test]
fn the_select_tool_s_modes_and_actions_are_named_icon_buttons() {
    let mut h = harness();
    h.state_mut().tool = Tool::Select;
    h.state_mut().select_mode = SelectMode::Lasso;
    h.run();
    h.run();
    // the four ways to select: one is on
    assert_eq!(toggled(&h, "Lasso"), Some(true));
    for name in ["Rectangle", "Ellipse", "Magic Wand"] {
        assert_eq!(toggled(&h, name), Some(false), "{name}");
    }
    press(&mut h, "Ellipse");
    assert!(matches!(h.state().select_mode, SelectMode::Ellipse));
    assert_eq!(toggled(&h, "Ellipse"), Some(true));
    assert_eq!(toggled(&h, "Lasso"), Some(false));
    // with nothing selected the actions wait, and stay in the bar
    assert!(h.state().selection.is_none());
    for name in ["Flip the Selection Horizontally", "Flip the Selection Vertically", "Rotate the Selection 90°"] {
        assert!(disabled(&h, name), "{name} waits for a selection");
    }
    // with a selection they run from the keyboard
    let (w, hgt) = (h.state().engine.project.width() as f32, h.state().engine.project.height() as f32);
    crate::selection_tools::set_rings(h.state_mut(), vec![vec![(w * 0.3, hgt * 0.3), (w * 0.6, hgt * 0.3), (w * 0.6, hgt * 0.65), (w * 0.3, hgt * 0.65)]]);
    h.run();
    for name in ["Flip the Selection Horizontally", "Flip the Selection Vertically", "Rotate the Selection 90°"] {
        assert!(!disabled(&h, name), "{name} is ready with a selection");
    }
    press(&mut h, "Flip the Selection Horizontally");
    assert!(h.state().selection.is_some(), "the selection is still there after the flip");
}

#[test]
fn the_gradient_tool_s_kinds_are_icon_toggles() {
    let mut h = harness();
    h.state_mut().tool = Tool::Gradient;
    h.run();
    h.run();
    assert_eq!(toggled(&h, "Linear").map(|on| on != toggled(&h, "Radial").unwrap_or(on)), Some(true), "one of the two is on");
    press(&mut h, "Radial");
    assert_eq!(toggled(&h, "Radial"), Some(true));
    assert_eq!(toggled(&h, "Linear"), Some(false));
    press(&mut h, "Linear");
    assert_eq!(toggled(&h, "Linear"), Some(true));
}

#[test]
fn the_tool_menu_lists_its_group_and_picks_from_the_keyboard() {
    let mut h = harness();
    h.key_press(Key::P);
    h.run();
    const GROUP: [&str; 5] = ["Pencil", "Ink pen", "Airbrush", "Chalk", "Watercolour"];
    let named = |h: &Harness<'static, ToonApp>, name: &str| h.query_all(By::new().label_contains(name)).count();
    let before = GROUP.map(|name| named(&h, name));
    h.get(By::new().role(egui::Role::ComboBox).label("Tool: Pencil")).focus();
    h.run();
    h.key_press(Key::Enter);
    h.run();
    // every drawing tool of the group gets a row in the menu (one more thing named after it)
    for (name, was) in GROUP.into_iter().zip(before) {
        assert_eq!(named(&h, name), was + 1, "{name} has a row in the tool menu");
    }
    h.get_by_label_contains("Chalk").focus();
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().tool, Tool::Chalk);
}

#[test]
fn an_effect_row_s_actions_are_icon_buttons_that_say_which_effect() {
    let cli = Cli { demo: true, fx: vec!["lens_flare".into(), "displace".into()], ..Default::default() };
    let mut h = harness_with(cli);
    h.state_mut().workspace.raise(Pane::Effects);
    h.run();
    h.run();
    let names: Vec<String> = h.state().engine.project.layers[h.state().layer].effects.iter().map(|fx| crate::effects_panel::effect_name(&fx.kind)).collect();
    assert_eq!(names.len(), 2);
    let (first, second) = (&names[0], &names[1]);
    assert!(disabled(&h, &format!("Move {first} up")), "the first effect cannot go up");
    assert!(disabled(&h, &format!("Move {second} down")), "the last effect cannot go down");
    assert_eq!(toggled(&h, &format!("Remove {first}")), None, "a plain button");
    press(&mut h, &format!("Move {first} down"));
    let now: Vec<String> = h.state().engine.project.layers[h.state().layer].effects.iter().map(|fx| crate::effects_panel::effect_name(&fx.kind)).collect();
    assert_eq!(now, [second.clone(), first.clone()]);
    press(&mut h, &format!("Remove {first}"));
    assert_eq!(h.state().engine.project.layers[h.state().layer].effects.len(), 1);
}

#[test]
fn history_pegs_and_shots_keep_their_button_names_as_icons() {
    let mut h = harness();
    // History: nothing to redo yet
    h.state_mut().workspace.raise(Pane::History);
    h.run();
    h.run();
    assert!(disabled(&h, "Redo"));
    // Pegs: Delete waits for a peg; Add makes one from the keyboard
    h.state_mut().workspace.raise(Pane::Pegs);
    h.run();
    h.run();
    let pegs = h.state().engine.project.pegs.len();
    press(&mut h, "Add Peg");
    assert_eq!(h.state().engine.project.pegs.len(), pegs + 1);
    assert!(!disabled(&h, "Delete Peg"));
    // Shots: one shot cannot be moved or removed; a second one can
    h.state_mut().workspace.raise(Pane::Shots);
    h.run();
    h.run();
    for name in ["Move Shot Up", "Move Shot Down", "Remove Shot"] {
        assert!(disabled(&h, name), "{name} with one shot");
    }
    press(&mut h, "New Shot");
    assert_eq!(h.state().engine.project.shot_list().len(), 2);
    assert!(!disabled(&h, "Move Shot Up") || !disabled(&h, "Move Shot Down"), "with two shots the edited one can move");
    assert!(!disabled(&h, "Remove Shot"));
}

#[test]
fn the_list_commands_carry_their_glyphs() {
    for id in ["shot.new", "shot.duplicate", "shot.move_up", "shot.move_down", "shot.remove", "effect.move_up", "effect.move_down"] {
        assert!(crate::commands::get(id).is_some_and(|c| c.icon.is_some()), "{id} has an icon");
    }
}
