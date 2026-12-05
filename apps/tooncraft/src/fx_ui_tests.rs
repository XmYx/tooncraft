//! UI tests for the effects added in pass 3: a soft mask drawn as a shape (taken from a
//! selection), a lens flare and displacement by another layer. The accessibility check is on.

use egui::{Role, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{By, NodeT, Queryable};
use tooncraft_engine::Command;
use tooncraft_fx::{Effect, EffectKind, MaskShape};

use crate::app::ToonApp;
use crate::args::Cli;

fn harness() -> Harness<'static, ToonApp> {
    let ctx = egui::Context::default();
    let app = ToonApp::with_context(&ctx, Cli::default()).without_autosave();
    let mut h = crate::framework::kittest().with_size(vec2(1700.0, 1050.0)).with_accessibility_check(true).with_max_steps(8).build_ui_state(
        |ui, app: &mut ToonApp| {
            let ctx = ui.ctx().clone();
            app.tick(&ctx);
            app.draw(ui);
        },
        app,
    );
    h.state_mut().workspace.raise(crate::dock::Pane::Effects);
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

#[test]
fn a_soft_mask_takes_its_drawn_shape_from_the_selection() {
    let mut h = harness();
    let mask = EffectKind::Mask { shape: MaskShape::Drawn, x: 0.0, y: 0.0, width: 0.0, height: 0.0, feather: 8.0, invert: false, points: Vec::new() };
    assert!(h.state_mut().run(Command::AddEffect { layer: 0, effect: Effect::new(mask), index: None }));
    h.run();
    h.get(By::new().role(Role::ComboBox).label("Mask shape"));
    h.get_by_label("No shape yet: nothing is kept");
    // without a selection the button says why it is off
    assert!(h.get_by_label("Use the Selection as the Shape").accesskit_node().is_disabled());
    h.state_mut().selection = Some(vec![(100.0, 100.0), (400.0, 120.0), (250.0, 380.0)]);
    h.run();
    click(&mut h, "Use the Selection as the Shape");
    let EffectKind::Mask { points, .. } = &h.state().engine.project.layers[0].effects[0].kind else { panic!("still a mask") };
    assert_eq!(points.len(), tooncraft_fx::MASK_SHAPE_POINTS, "resampled to the fixed count");
    assert_eq!(h.state().engine.undo_label(), Some("Effect settings"));
    h.get_by_label(&format!("{} points", tooncraft_fx::MASK_SHAPE_POINTS));
}

#[test]
fn flare_and_displacement_settings() {
    let mut h = harness();
    assert!(h.state_mut().run(Command::AddLayer { name: "Map".into(), index: None }));
    h.state_mut().layer = 0;
    h.run();
    // the add menu offers both; a displacement starts on the other layer
    h.get(By::new().role(Role::ComboBox).label("Add effect")).click();
    h.run();
    click(&mut h, "Displace by layer");
    let map_id = h.state().engine.project.layers[1].id.0;
    assert!(matches!(h.state().engine.project.layers[0].effects[0].kind, EffectKind::Displace { layer, .. } if layer == map_id));
    h.get(By::new().role(Role::ComboBox).label("Map layer"));
    h.get(By::new().role(Role::CheckBox).label("By brightness")).scroll_to_me();
    h.run();
    h.get(By::new().role(Role::CheckBox).label("By brightness")).click();
    h.run();
    assert!(matches!(h.state().engine.project.layers[0].effects[0].kind, EffectKind::Displace { brightness: true, .. }));
    h.get(By::new().role(Role::ComboBox).label("Add effect")).click();
    h.run();
    click(&mut h, "Lens flare");
    assert_eq!(h.state().engine.project.layers[0].effects[1].kind.id(), "lens_flare");
    h.get_by_label("Rays");
    h.get_by_label("Ghosts towards X");
}

#[test]
fn layer_masks_and_adjustment_layers_from_the_effects_panel() {
    let mut h = harness();
    click(&mut h, "Add Layer Mask");
    let m = h.state().engine.project.layers[0].mask.expect("a mask");
    assert!(m.editing && m.enabled, "a new mask is painted into straight away");
    assert_eq!(h.state().engine.undo_label(), Some("Add layer mask"));
    h.get_by_label("Painting the layer mask: paint hides, the eraser brings the layer back");
    // the toggles map onto the mask, one step each
    h.get(By::new().role(Role::CheckBox).label("Invert Layer Mask")).click();
    h.run();
    assert!(h.state().engine.project.layers[0].mask.is_some_and(|m| m.invert));
    click(&mut h, "Paint on Layer Mask");
    assert!(h.state().engine.project.layers[0].mask.is_some_and(|m| !m.editing));
    click(&mut h, "Remove Layer Mask");
    assert!(h.state().engine.project.layers[0].mask.is_none());
    h.get(By::new().role(Role::CheckBox).label("Adjustment layer")).click();
    h.run();
    assert!(h.state().engine.project.layers[0].adjustment);
    // the same commands are in the registry, so the layer menu and Find Command reach them
    for id in ["layer.adjustment", "layer.mask_add", "layer.mask_edit", "layer.mask_enabled", "layer.mask_invert", "layer.mask_remove"] {
        assert!(crate::commands::get(id).is_some(), "{id}");
    }
}

#[test]
fn each_tool_chooses_its_own_reference_layers() {
    let mut h = harness();
    h.get(By::new().role(Role::CheckBox).label("Reference layer")).click();
    h.run();
    assert!(h.state().engine.project.layers[0].reference);
    assert_eq!(h.state().engine.undo_label(), Some("Reference layer"));
    // the fill bucket's own choice
    h.state_mut().tool = crate::app::Tool::Fill;
    h.run();
    h.get(By::new().role(Role::ComboBox).label("Look at")).click();
    h.run();
    click(&mut h, "Reference layers");
    assert_eq!(h.state().fill_reference, tooncraft_engine::FillReference::ReferenceLayers);
    // the wand keeps its own, untouched by the fill's
    h.state_mut().tool = crate::app::Tool::Select;
    h.state_mut().select_mode = crate::app::SelectMode::Wand;
    h.run();
    assert_eq!(h.state().sel.wand_reference, tooncraft_engine::FillReference::Layer);
    h.get(By::new().role(Role::ComboBox).label("Look at")).click();
    h.run();
    click(&mut h, "Reference layers");
    assert_eq!(h.state().sel.wand_reference, tooncraft_engine::FillReference::ReferenceLayers);
    assert!(crate::commands::get("layer.reference").is_some());
}

#[test]
fn time_effects_and_transitions_in_the_panel() {
    let mut h = harness();
    h.state_mut().frame = 4;
    h.run();
    h.get(By::new().role(Role::ComboBox).label("Add effect")).click();
    h.run();
    click(&mut h, "Transition");
    let EffectKind::Transition { start, .. } = h.state().engine.project.layers[0].effects[0].kind else { panic!("a transition") };
    assert_eq!(start, 4, "starts at the current frame");
    h.get(By::new().role(Role::ComboBox).label("Style"));
    h.get(By::new().role(Role::CheckBox).label("Out (the layer leaves)")).scroll_to_me();
    h.run();
    h.get(By::new().role(Role::CheckBox).label("Out (the layer leaves)")).click();
    h.run();
    assert!(matches!(h.state().engine.project.layers[0].effects[0].kind, EffectKind::Transition { out: true, .. }));
    for (name, field) in [
        ("Motion blur from movement", "Shutter (frames)"),
        ("Trails", "Frames apart"),
        ("Frame blending", "Mix of the next frame"),
        ("Time remap", "Start at frame"),
    ] {
        h.get(By::new().role(Role::ComboBox).label("Add effect")).click();
        h.run();
        click(&mut h, name);
        h.get_by_label(field);
    }
    assert_eq!(h.state().engine.project.layers[0].effects.len(), 5);
}

#[test]
fn particles_and_lighting_in_the_panel() {
    let mut h = harness();
    assert!(h.state_mut().run(Command::AddLayer { name: "Shadow".into(), index: None }));
    h.state_mut().layer = 0;
    h.run();
    for (name, field) in [("Particles", "New per frame"), ("Tone from a matte", "Highlight (lighten)"), ("Light from normals", "Roundness")] {
        h.get(By::new().role(Role::ComboBox).label("Add effect")).click();
        h.run();
        click(&mut h, name);
        h.get_by_label(field);
    }
    let shadow = h.state().engine.project.layers[1].id.0;
    assert!(
        matches!(h.state().engine.project.layers[0].effects[1].kind, EffectKind::MatteTone { layer, .. } if layer == shadow),
        "the tone reads the other layer"
    );
    h.get(By::new().role(Role::ComboBox).label("Normals"));
    // particles on a layer with no drawing still render
    let p = &h.state().engine.project;
    let f = p.length().saturating_sub(1);
    assert!(p.layers[0].drawing_at(f).is_none());
    let img = tooncraft_doc::render_frame(p, f, tooncraft_doc::RenderOptions { paper: false, ..Default::default() });
    assert!(img.data.as_chunks::<4>().0.iter().any(|px| px[3] > 0), "snow has fallen by the last frame");
}
