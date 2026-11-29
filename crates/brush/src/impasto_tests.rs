//! Thick paint (impasto): thickness built by the dabs, lit from one side at the end of the stroke.

use tooncraft_raster::Surface;

use crate::{Brush, BrushKind, Impasto, Sample, Smoothing, paint};

fn grey(impasto: Option<Impasto>) -> Brush {
    Brush {
        size: 40.0,
        hardness: 0.5,
        opacity: 1.0,
        flow: 1.0,
        grain: 0.0,
        color: [128, 128, 128, 255],
        impasto,
        smoothing: Smoothing { average: 0.0, catch_up: false, ..Default::default() },
        ..Brush::preset(BrushKind::Ink)
    }
}

fn across(y: f32) -> Vec<Sample> {
    (0..60).map(|i| Sample::at(30.0 + i as f32 * 4.0, y, 1.0, i as f64 * 0.01)).collect()
}

fn stroke(brush: Brush) -> Surface {
    let mut s = Surface::new(300, 120).unwrap();
    paint(&mut s, brush, &across(60.0));
    s
}

/// The grey level of a pixel (its colour over its own alpha).
fn level(s: &Surface, x: i64, y: i64) -> f32 {
    let p = s.pixel(x, y);
    if p[3] == 0 { 0.0 } else { p[0] as f32 / p[3] as f32 * 255.0 }
}

#[test]
fn the_slope_facing_the_light_is_brighter_and_the_far_one_darker() {
    // light from the top: the upper flank of a horizontal stroke faces it
    let from_top = Impasto { depth: 0.8, light: -90.0, shine: 0.5 };
    let (flat, thick) = (stroke(grey(None)), stroke(grey(Some(from_top))));
    let (upper, lower) = ((150, 47), (150, 73));
    assert!(flat.pixel(upper.0, upper.1)[3] > 0 && flat.pixel(lower.0, lower.1)[3] > 0, "both flanks are painted");
    assert!(level(&thick, upper.0, upper.1) > level(&flat, upper.0, upper.1) + 8.0, "lit flank");
    assert!(level(&thick, lower.0, lower.1) + 8.0 < level(&flat, lower.0, lower.1), "shaded flank");
    // the alpha is the flat stroke's: thick paint changes the light, not the coverage
    assert_eq!(thick.pixel(150, 47)[3], flat.pixel(150, 47)[3]);
    // the light from the bottom swaps them
    let from_below = stroke(grey(Some(Impasto { light: 90.0, ..from_top })));
    assert!(level(&from_below, upper.0, upper.1) < level(&flat, upper.0, upper.1));
    assert!(level(&from_below, lower.0, lower.1) > level(&flat, lower.0, lower.1));
    // no depth, no relief
    assert!(stroke(grey(Some(Impasto { depth: 0.0, ..from_top }))) == flat);
}

#[test]
fn thick_paint_replays_exactly_and_big_strokes_match_one_thread() {
    let b = grey(Some(Impasto::default()));
    let (first, again) = (stroke(b), stroke(b));
    assert!(first == again, "a replay gives the same pixels");
    assert!(first != stroke(grey(None)), "and they are the lit ones, not the flat stroke");
    let big = Brush { size: 500.0, ..b };
    let pts: Vec<Sample> = (0..20).map(|i| Sample::at(300.0 + i as f32 * 40.0, 400.0, 0.9, i as f64 * 0.02)).collect();
    let run = |serial: bool, no_threads: bool| {
        crate::stroke::SERIAL.with(|c| c.set(serial));
        crate::stroke::NO_THREADS.with(|c| c.set(no_threads));
        let mut s = Surface::new(1400, 800).unwrap();
        paint(&mut s, big, &pts);
        crate::stroke::SERIAL.with(|c| c.set(false));
        crate::stroke::NO_THREADS.with(|c| c.set(false));
        s
    };
    let threaded = run(false, false);
    assert!(threaded == run(true, false), "threaded and one thread give the same pixels");
    assert!(threaded == run(false, true), "and so does stamping here when no thread starts");
    let mut flat = Surface::new(1400, 800).unwrap();
    paint(&mut flat, Brush { size: 500.0, ..grey(None) }, &pts);
    assert!(threaded != flat, "the relief changed the paint");
}

#[test]
fn a_stroke_past_the_thickness_budget_keeps_flat_paint() {
    // a budget of 6 tiles: a stroke across the 300 px canvas touches more
    crate::stroke::RELIEF_TILES.with(|c| c.set(6));
    let thick = stroke(grey(Some(Impasto::default())));
    crate::stroke::RELIEF_TILES.with(|c| c.set(super::stroke::MAX_EDGE_TILES));
    assert!(thick == stroke(grey(None)), "past the budget the paint stays flat, and nothing grows");
    // within the budget it is lit
    assert!(stroke(grey(Some(Impasto::default()))) != stroke(grey(None)));
}

#[test]
fn erasers_and_smudges_lay_no_paint_and_hostile_settings_are_clamped() {
    for kind in [BrushKind::Eraser, BrushKind::Smudge] {
        let b = Brush { impasto: Some(Impasto::default()), ..Brush::preset(kind) };
        let plain = Brush { impasto: None, ..b };
        let base = || {
            let mut s = Surface::new(300, 120).unwrap();
            paint(&mut s, grey(None), &across(60.0));
            s
        };
        let (mut a, mut c) = (base(), base());
        paint(&mut a, b, &across(62.0));
        paint(&mut c, plain, &across(62.0));
        assert!(a == c, "{kind:?}: thick paint does nothing");
    }
    let h = Impasto { depth: f32::NAN, light: 540.0, shine: -2.0 }.sanitized();
    assert_eq!((h.depth, h.light, h.shine), (Impasto::default().depth, -180.0, 0.0));
    assert_eq!(Impasto { light: f32::INFINITY, ..Default::default() }.sanitized().light, Impasto::default().light);
    let old: Brush = serde_json::from_str(r#"{"kind":"ink"}"#).unwrap();
    assert_eq!(old.impasto, None);
    let b = grey(Some(Impasto { depth: 0.3, light: 45.0, shine: 0.9 }));
    let back: Brush = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
    assert_eq!(back.impasto, b.impasto);
}
