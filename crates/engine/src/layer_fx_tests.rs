//! Painted layer masks and adjustment layers through engine commands.

use tooncraft_doc::{Project, RenderOptions, render_frame};
use tooncraft_fx::{Effect, EffectKind};

use crate::{Command, Engine, EngineError};

fn stroke(e: &mut Engine, layer: usize, x0: f32, x1: f32, y: f32) {
    let brush = tooncraft_brush::Brush { size: 6.0, color: [0, 0, 0, 255], ..Default::default() };
    let samples = (0..=20)
        .map(|i| tooncraft_brush::Sample {
            x: x0 + (x1 - x0) * i as f32 / 20.0,
            y,
            pressure: 1.0,
            tilt_x: 0.0,
            tilt_y: 0.0,
            time: i as f64 * 0.01,
            rotation: 0.0,
        })
        .collect();
    e.apply(Command::Stroke { layer, frame: 0, brush, samples }).unwrap();
}

fn plain() -> RenderOptions {
    RenderOptions { paper: false, ..Default::default() }
}

#[test]
fn a_painted_mask_hides_the_layer_and_undoes() {
    let mut e = Engine::new(Project::new("m", 64, 48, 24, 4).unwrap());
    stroke(&mut e, 0, 5.0, 60.0, 20.0);
    let start = e.project.clone();
    assert!(render_frame(&e.project, 0, plain()).pixel(30, 20)[3] > 200);
    assert_eq!(e.apply(Command::SetLayerMask { layer: 0, enabled: Some(false), invert: None, editing: None }), Err(EngineError::NoMask));
    e.apply(Command::AddLayerMask { layer: 0, invert: false }).unwrap();
    assert_eq!(e.apply(Command::AddLayerMask { layer: 0, invert: false }), Err(EngineError::HasMask));
    let drawing = e.project.layers[0].drawing_at(0);
    // painting now goes into the mask: a stroke across x 25…35 hides the line there
    stroke(&mut e, 0, 28.0, 32.0, 20.0);
    assert_eq!(e.project.layers[0].drawing_at(0), drawing, "the drawing itself is untouched");
    let m = e.project.layers[0].mask.unwrap();
    assert!(e.project.drawing(m.drawing).is_some_and(|s| !s.is_empty()), "the paint went into the mask");
    let masked = render_frame(&e.project, 0, plain());
    assert!(masked.pixel(30, 20)[3] < 40, "hidden under the mask paint: {:?}", masked.pixel(30, 20));
    assert!(masked.pixel(10, 20)[3] > 200, "shown elsewhere");
    // inverted: only the mask paint shows; off: the mask does nothing
    e.apply(Command::SetLayerMask { layer: 0, enabled: None, invert: Some(true), editing: Some(false) }).unwrap();
    let inv = render_frame(&e.project, 0, plain());
    assert!(inv.pixel(30, 20)[3] > 150 && inv.pixel(10, 20)[3] == 0, "{:?} {:?}", inv.pixel(30, 20), inv.pixel(10, 20));
    e.apply(Command::SetLayerMask { layer: 0, enabled: Some(false), invert: None, editing: None }).unwrap();
    assert!(render_frame(&e.project, 0, plain()).pixel(10, 20)[3] > 200);
    // the mask drawing is in use, so purging keeps it; a duplicate gets its own copy
    assert!(!e.project.unused_drawings().contains(&m.drawing));
    e.apply(Command::DuplicateLayer { layer: 0 }).unwrap();
    let copy = e.project.layers[1].mask.unwrap();
    assert_ne!(copy.drawing, m.drawing, "a private mask");
    assert!(e.project.drawing(copy.drawing).is_some());
    e.apply(Command::RemoveLayerMask { layer: 0 }).unwrap();
    assert!(e.project.layers[0].mask.is_none());
    while e.can_undo() && e.project != start {
        e.undo().unwrap();
    }
    assert_eq!(e.project, start, "every mask step undoes");
}

#[test]
fn an_adjustment_layer_changes_everything_below() {
    let mut e = Engine::new(Project::new("a", 64, 48, 24, 4).unwrap());
    stroke(&mut e, 0, 5.0, 60.0, 20.0);
    e.apply(Command::AddLayer { name: "Adjust".into(), index: None }).unwrap();
    let li = e.project.layers.len() - 1;
    // black lines tinted fully red
    e.apply(Command::AddEffect { layer: li, effect: Effect::new(EffectKind::Tint { colour: [255, 0, 0], amount: 1.0 }), index: None }).unwrap();
    let before = render_frame(&e.project, 0, plain());
    assert_eq!(before.pixel(30, 20)[0], 0, "an ordinary layer's effects act on its own (empty) drawing");
    e.apply(Command::SetLayerAdjustment { layer: li, adjustment: true }).unwrap();
    let after = render_frame(&e.project, 0, plain());
    assert!(after.pixel(30, 20)[0] > 200, "the line below is tinted: {:?}", after.pixel(30, 20));
    // with a drawing, it only acts where the drawing has paint
    stroke(&mut e, li, 5.0, 20.0, 20.0);
    let part = render_frame(&e.project, 0, plain());
    assert!(part.pixel(10, 20)[0] > 200 && part.pixel(40, 20)[0] == 0, "{:?} {:?}", part.pixel(10, 20), part.pixel(40, 20));
    // half opacity: half way
    e.apply(Command::SetLayer { layer: li, visible: None, locked: None, opacity: Some(0.5) }).unwrap();
    let half = render_frame(&e.project, 0, plain()).pixel(10, 20)[0];
    assert!(half > 90 && half < 160, "{half}");
    e.undo().unwrap();
    e.undo().unwrap();
    e.undo().unwrap();
    assert!(!e.project.layers[li].adjustment);
}

#[test]
fn the_fill_and_the_wand_look_at_reference_layers() {
    use crate::FillReference;
    // a closed box of line on layer 0 (the reference), and an empty colour layer 1
    let mut e = Engine::new(Project::new("r", 64, 48, 24, 4).unwrap());
    for (a, b) in [((10.0, 10.0), (50.0, 10.0)), ((50.0, 10.0), (50.0, 40.0)), ((50.0, 40.0), (10.0, 40.0)), ((10.0, 40.0), (10.0, 10.0))] {
        let brush = tooncraft_brush::Brush { size: 3.0, color: [0, 0, 0, 255], ..Default::default() };
        let samples = (0..=20)
            .map(|i| {
                let t = i as f32 / 20.0;
                tooncraft_brush::Sample {
                    x: a.0 + (b.0 - a.0) * t,
                    y: a.1 + (b.1 - a.1) * t,
                    pressure: 1.0,
                    tilt_x: 0.0,
                    tilt_y: 0.0,
                    time: i as f64 * 0.01,
                    rotation: 0.0,
                }
            })
            .collect();
        e.apply(Command::Stroke { layer: 0, frame: 0, brush, samples }).unwrap();
    }
    e.apply(Command::AddLayer { name: "Colour".into(), index: None }).unwrap();
    // another layer between them with a line through the box: "all layers" sees it, references do not
    e.apply(Command::AddLayer { name: "Rough".into(), index: Some(1) }).unwrap();
    let rough = tooncraft_brush::Brush { size: 3.0, color: [200, 0, 0, 255], ..Default::default() };
    let line = (0..=20)
        .map(|i| tooncraft_brush::Sample {
            x: 30.0,
            y: 5.0 + 40.0 * i as f32 / 20.0,
            pressure: 1.0,
            tilt_x: 0.0,
            tilt_y: 0.0,
            time: i as f64 * 0.01,
            rotation: 0.0,
        })
        .collect();
    e.apply(Command::Stroke { layer: 1, frame: 0, brush: rough, samples: line }).unwrap();
    let opts = tooncraft_raster::fill::FillOptions::default();
    let area =
        |e: &Engine, r: FillReference| crate::select::wand_looking_at(e, 2, 0, (20, 25), 10, r, true).map_or(0, |m| m.data.iter().filter(|v| **v != 0).count());
    let all = area(&e, FillReference::AllLayers);
    let none = area(&e, FillReference::ReferenceLayers);
    assert!(none > all * 4, "nothing is marked yet: the whole empty canvas ({none} vs {all})");
    e.apply(Command::SetLayerReference { layer: 0, reference: true }).unwrap();
    let refs = area(&e, FillReference::ReferenceLayers);
    assert!(refs > all && refs < none, "the box without the rough line through it: {refs} (all {all}, none {none})");
    // the fill on the colour layer reaches across the rough line too
    e.apply(Command::Fill { layer: 2, frame: 0, x: 20, y: 25, color: [0, 0, 255, 255], options: opts, reference: FillReference::ReferenceLayers }).unwrap();
    let img = render_frame(&e.project, 0, plain());
    assert_eq!(img.pixel(40, 25)[2], 255, "filled on the far side of the rough line: {:?}", img.pixel(40, 25));
    assert_eq!(img.pixel(58, 45)[3], 0, "not outside the box");
}

#[test]
fn guide_layer_is_one_undo_step_and_reads_from_json() {
    let mut e = Engine::new(tooncraft_doc::Project::new("t", 16, 16, 24, 2).unwrap());
    let cmd: Command = serde_json::from_str(r#"{"cmd":"set_layer_guide","layer":0,"guide":true}"#).unwrap();
    e.apply(cmd).unwrap();
    assert!(e.project.layers[0].guide);
    // an old file without the field loads as a normal layer
    let mut json = serde_json::to_value(&e.project.layers[0]).unwrap();
    json.as_object_mut().unwrap().remove("guide");
    let old: tooncraft_doc::Layer = serde_json::from_value(json).unwrap();
    assert!(!old.guide);
    e.undo().unwrap();
    assert!(!e.project.layers[0].guide);
    assert!(e.apply(Command::SetLayerGuide { layer: 9, guide: true }).is_err());
}

#[test]
fn merges_leave_guide_layers_as_they_are() {
    let mut e = Engine::new(tooncraft_doc::Project::new("t", 16, 16, 24, 2).unwrap());
    e.apply(Command::AddLayer { name: "Ink".into(), index: Some(1) }).unwrap();
    e.apply(Command::AddLayer { name: "Paint".into(), index: Some(2) }).unwrap();
    e.apply(Command::SetLayerGuide { layer: 0, guide: true }).unwrap();
    assert!(e.apply(Command::MergeDown { layer: 1 }).is_err(), "not into a guide");
    e.apply(Command::Flatten).unwrap();
    let names: Vec<(&str, bool)> = e.project.layers.iter().map(|l| (l.name.as_str(), l.guide)).collect();
    assert_eq!(names, [("Layer 1", true), ("Merged", false)], "the guide stays, apart");
}
