//! UI tests of the quality-of-life pass's view slice: the canvas header's zoom, fit, camera frame,
//! View Options and Canvas Only controls, the View menu's Overlays part, and the keys. Keyboard
//! tests move the focus and press keys.

use egui::{Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{By, NodeT, Queryable};

use crate::app::ToonApp;
use crate::args::Cli;
use crate::view::View;

fn harness_with(cli: Cli) -> Harness<'static, ToonApp> {
    let ctx = egui::Context::default();
    let app = ToonApp::with_context(&ctx, cli).without_autosave();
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

fn harness() -> Harness<'static, ToonApp> {
    harness_with(Cli { demo: true, ..Default::default() })
}

/// Move the keyboard focus to the one control `by` finds.
fn focus(h: &mut Harness<'static, ToonApp>, by: By<'_>) {
    h.get(by).focus();
    h.run();
}

/// Focus the button named `name` and press Space on it.
fn press(h: &mut Harness<'static, ToonApp>, name: &str) {
    focus(h, By::new().role(egui::Role::Button).label(name));
    h.key_press(Key::Space);
    h.run();
}

fn toggled(h: &Harness<'static, ToonApp>, name: &str) -> Option<bool> {
    h.get(By::new().role(egui::Role::Button).label(name)).accesskit_node().toggled().map(|t| t == egui::accesskit::Toggled::True)
}

/// The canvas pixel in the middle of the canvas view.
fn centre(app: &ToonApp) -> egui::Pos2 {
    let vp = app.workspace.canvas_rect;
    let size = vec2(app.engine.project.width() as f32, app.engine.project.height() as f32);
    app.view.to_canvas(vp, size, vp.center())
}

#[test]
fn the_header_zooms_from_the_keyboard_and_keeps_the_middle_of_the_view() {
    let mut h = harness();
    // off centre, so a zoom that forgot the middle would show
    h.state_mut().view.pan = vec2(120.0, -45.0);
    h.run();
    let (zoom, mid) = (h.state().view.zoom, centre(h.state()));
    press(&mut h, "Zoom In");
    assert!((h.state().view.zoom - zoom * 1.25).abs() < 1e-3, "one step in: {}", h.state().view.zoom);
    assert!((centre(h.state()) - mid).length() < 0.5, "the middle stays: {:?} → {:?}", mid, centre(h.state()));
    press(&mut h, "Zoom Out");
    assert!((h.state().view.zoom - zoom).abs() < 1e-3, "and back");
    press(&mut h, "Actual Size");
    assert!((h.state().view.zoom - 1.0).abs() < 1e-6);
    assert!((centre(h.state()) - mid).length() < 0.5, "100 % keeps the middle too");
    press(&mut h, "Fit to Window");
    let app = h.state();
    let size = vec2(app.engine.project.width() as f32, app.engine.project.height() as f32);
    assert_eq!(app.view, View::fit(app.workspace.canvas_rect, size));
    // every header button says what it does and carries no state it does not have
    for name in ["Zoom In", "Zoom Out", "Actual Size", "Fit to Window", "View Options"] {
        assert_eq!(toggled(&h, name), None, "{name} is a plain button");
    }
}

#[test]
fn a_typed_zoom_keeps_the_middle_and_hostile_values_do_nothing() {
    let mut h = harness();
    h.state_mut().view.pan = vec2(-80.0, 30.0);
    h.run();
    let mid = centre(h.state());
    crate::view_options::set_zoom(h.state_mut(), 2.0);
    assert!((h.state().view.zoom - 2.0).abs() < 1e-6);
    assert!((centre(h.state()) - mid).length() < 0.5);
    for bad in [f32::NAN, f32::INFINITY, 0.0, -3.0] {
        crate::view_options::set_zoom(h.state_mut(), bad);
        assert!((h.state().view.zoom - 2.0).abs() < 1e-6, "{bad} is ignored");
    }
    crate::view_options::set_zoom(h.state_mut(), 1e9);
    assert_eq!(h.state().view.zoom, crate::view::MAX_ZOOM, "a huge zoom stops at the most the view takes");
}

#[test]
fn view_options_switches_work_from_the_keyboard_and_the_popover_stays_open() {
    let mut h = harness();
    assert_eq!(crate::view_options::options(h.state()), crate::view_options::ViewOptions::default());
    press(&mut h, "View Options");
    for (name, on) in [("Thirds", true), ("Centre Mark", true), ("Dim Outside the Camera", true), ("Pixel Grid", false), ("Transparency Checker", true)] {
        focus(&mut h, By::new().role(egui::Role::CheckBox).label(name));
        h.key_press(Key::Space);
        h.run();
        let o = crate::view_options::options(h.state());
        let now = match name {
            "Thirds" => o.thirds,
            "Centre Mark" => o.centre,
            "Dim Outside the Camera" => o.camera_mask,
            "Pixel Grid" => o.pixel_grid,
            _ => o.checker,
        };
        assert_eq!(now, on, "{name}");
        assert!(h.query(By::new().role(egui::Role::CheckBox).label("Show Overlays")).is_some(), "the popover is still open after {name}");
    }
    // the dim's strength is typed once the dim is on
    assert!(!h.get(By::new().role(egui::Role::SpinButton).label("Dim outside the camera")).accesskit_node().is_disabled());
    h.get(By::new().role(egui::Role::ComboBox).label("Backdrop"));
    // the canvas draws every overlay at once, close in (the pixel grid's zoom), without trouble
    h.state_mut().view.zoom = 16.0;
    crate::view_options::set(h.state_mut(), |v| v.pixel_grid = true);
    h.state_mut().canvas_ui.safe_areas = true;
    h.state_mut().canvas_ui.field_guide = true;
    h.run();
    h.run();
}

#[test]
fn show_overlays_has_a_key_and_switches_the_others_off_together() {
    let mut h = harness();
    assert!(crate::view_options::options(h.state()).overlays);
    h.key_press_modifiers(Modifiers::SHIFT, Key::O);
    h.run();
    assert!(!crate::view_options::options(h.state()).overlays, "Shift+O hides the overlays");
    press(&mut h, "View Options");
    assert!(h.get(By::new().role(egui::Role::CheckBox).label("Thirds")).accesskit_node().is_disabled(), "the single switches wait for Show Overlays");
    focus(&mut h, By::new().role(egui::Role::CheckBox).label("Show Overlays"));
    h.key_press(Key::Space);
    h.run();
    assert!(crate::view_options::options(h.state()).overlays);
    assert!(!h.get(By::new().role(egui::Role::CheckBox).label("Thirds")).accesskit_node().is_disabled());
}

#[test]
fn the_camera_frame_button_is_the_camera_panel_s_switch() {
    let mut h = harness();
    assert!(h.state().show_camera);
    assert_eq!(toggled(&h, "Camera Frame"), Some(true));
    press(&mut h, "Camera Frame");
    assert!(!h.state().show_camera);
    assert_eq!(toggled(&h, "Camera Frame"), Some(false));
}

#[test]
fn canvas_only_hides_the_bars_and_its_key_brings_them_back() {
    let mut h = harness();
    assert!(h.query_by_label("View").is_some(), "the menu bar is there");
    h.key_press_modifiers(Modifiers::SHIFT, Key::F11);
    h.run();
    h.run();
    assert!(h.state().canvas_ui.canvas_only);
    assert!(h.query_by_label("View").is_none(), "the menu bar is hidden");
    assert!(h.state().status.contains("Shift+F11"), "the status says how to come back: {}", h.state().status);
    // the canvas header stays, with the switch shown on
    assert_eq!(toggled(&h, "Canvas Only"), Some(true));
    h.get(By::new().role(egui::Role::Button).label("Onion Skin"));
    h.key_press_modifiers(Modifiers::SHIFT, Key::F11);
    h.run();
    h.run();
    assert!(!h.state().canvas_ui.canvas_only);
    assert!(h.query_by_label("View").is_some());
    // and from the header's button
    press(&mut h, "Canvas Only");
    assert!(h.state().canvas_ui.canvas_only);
    press(&mut h, "Canvas Only");
    assert!(!h.state().canvas_ui.canvas_only);
}

#[test]
fn the_view_menu_has_the_overlays_and_the_screen_modes() {
    let mut h = harness();
    h.get_by_label("View").click();
    h.run();
    for name in ["Canvas Only", "Full Screen"] {
        assert!(h.query_all(By::new().role(egui::Role::CheckBox).label(name)).count() == 1, "{name} is in the View menu");
    }
    h.get_by_label("Overlays").click();
    h.run();
    h.get(By::new().role(egui::Role::CheckBox).label("Centre Mark")).click();
    h.run();
    assert!(crate::view_options::options(h.state()).centre);
    // every switch of the view options is a command Find Command can run
    let ctx = egui::Context::default();
    for id in ["view.overlays", "view.camera_frame", "view.camera_mask", "view.thirds", "view.centre_mark", "view.checker", "view.pixel_grid"] {
        let c = crate::commands::get(id).unwrap_or_else(|| panic!("{id} is registered"));
        let checked = c.checked.unwrap_or_else(|| panic!("{id} is a switch"));
        let before = checked(h.state());
        assert!(crate::commands::run(h.state_mut(), &ctx, id));
        assert_ne!(checked(h.state()), before, "{id} flips");
    }
}

#[test]
fn safe_areas_follow_the_camera_frame() {
    let mut h = harness();
    let app = h.state_mut();
    let (w, hgt) = (app.engine.project.width(), app.engine.project.height());
    // no camera in the way: the whole canvas
    app.run(tooncraft_engine::Command::SetCamera { enabled: false, camera: 0 });
    assert_eq!(crate::view_options::frame_quad(app), [(0.0, 0.0), (w as f32, 0.0), (w as f32, hgt as f32), (0.0, hgt as f32)]);
    // a camera zoomed in two times films the middle half
    app.frame = 0;
    app.run(tooncraft_engine::Command::SetCameraKey { frame: 0, x: w as f32 / 2.0, y: hgt as f32 / 2.0, zoom: 2.0, angle: 0.0, camera: 0 });
    app.run(tooncraft_engine::Command::SetCamera { enabled: true, camera: 0 });
    let quad = crate::view_options::frame_quad(app);
    assert!((quad[0].0 - w as f32 / 4.0).abs() < 1.0 && (quad[2].0 - w as f32 * 0.75).abs() < 1.0, "the frame is the middle half: {quad:?}");
    let title = crate::view_options::quad_inset(&quad, tooncraft_doc::guides::TITLE_SAFE);
    assert!(title[0].0 > quad[0].0 && title[2].0 < quad[2].0, "title safe is inside the camera frame");
}

#[test]
fn the_launch_option_opens_view_options_in_both_themes() {
    for light in [false, true] {
        let ctx = egui::Context::default();
        let cli = Cli { demo: true, light, context_menu: Some("view".into()), ..Default::default() };
        let app = ToonApp::with_context(&ctx, cli).without_autosave();
        let mut h = crate::framework::kittest().with_size(vec2(1600.0, 1000.0)).with_max_steps(8).build_ui_state(
            |ui, app: &mut ToonApp| {
                let ctx = ui.ctx().clone();
                app.tick(&ctx);
                app.draw(ui);
            },
            app,
        );
        for _ in 0..4 {
            crate::framework::frame(&mut h);
        }
        assert!(
            h.query(By::new().role(egui::Role::CheckBox).label("Dim Outside the Camera")).is_some(),
            "--context-menu view shows the popover (light: {light})"
        );
    }
}
