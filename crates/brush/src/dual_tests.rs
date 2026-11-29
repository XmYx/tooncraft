//! Dual tips: a second tip, scattered and turned per dab, masking the first.

use std::sync::Arc;

use tooncraft_raster::Surface;

use crate::{Brush, BrushKind, Dual, DualMode, Images, MAX_DUAL_COUNT, Sample, Smoothing, Tip, paint_with};

fn ink(dual: Option<Dual>) -> Brush {
    Brush {
        size: 40.0,
        hardness: 1.0,
        opacity: 1.0,
        flow: 1.0,
        spacing: 0.25,
        dual,
        smoothing: Smoothing { average: 0.0, catch_up: false, ..Default::default() },
        ..Brush::preset(BrushKind::Ink)
    }
}

fn across() -> Vec<Sample> {
    (0..40).map(|i| Sample::at(30.0 + i as f32 * 5.0, 60.0, 1.0, i as f64 * 0.01)).collect()
}

fn painted(brush: Brush, images: Images) -> Surface {
    let mut s = Surface::new(280, 120).unwrap();
    paint_with(&mut s, brush, &across(), images);
    s
}

/// Pixels with any paint, and the summed alpha, inside the stroke's band.
fn ink_in_band(s: &Surface) -> (usize, u64) {
    let mut n = 0;
    let mut sum = 0u64;
    for y in 40..80 {
        for x in 40..220 {
            let a = s.pixel(x, y)[3];
            if a > 0 {
                n += 1;
            }
            sum += a as u64;
        }
    }
    (n, sum)
}

#[test]
fn a_second_tip_breaks_the_stroke_up_and_replays_exactly() {
    let full = ink_in_band(&painted(ink(None), Images::default()));
    let dual = Dual { size: 0.2, scatter: 0.4, count: 2, ..Dual::default() };
    let a = painted(ink(Some(dual)), Images::default());
    let masked = ink_in_band(&a);
    assert!(masked.1 > 0, "a dual tip still paints");
    assert!(masked.1 * 10 < full.1 * 9, "the mask takes paint away: {masked:?} vs {full:?}");
    let b = painted(ink(Some(dual)), Images::default());
    assert!(a.tiles().zip(b.tiles()).all(|((_, x), (_, y))| x.bytes() == y.bytes()), "the scatter is hashed, not random");
}

#[test]
fn the_modes_combine_the_tips_as_named() {
    assert_eq!(DualMode::Multiply.combine(0.5, 0.5), 0.25);
    assert_eq!(DualMode::Darken.combine(0.5, 0.2), 0.2);
    assert_eq!(DualMode::Subtract.combine(1.0, 0.25), 0.75);
    // a second tip twice as big with no scatter covers the main one: multiply leaves it whole,
    // subtract erases it
    let cover = Dual { size: 2.0, scatter: 0.0, count: 1, hardness: 1.0, ..Dual::default() };
    let full = ink_in_band(&painted(ink(None), Images::default()));
    let mult = ink_in_band(&painted(ink(Some(cover)), Images::default()));
    let sub = ink_in_band(&painted(ink(Some(Dual { mode: DualMode::Subtract, ..cover })), Images::default()));
    assert_eq!(mult, full);
    assert_eq!(sub, (0, 0));
}

#[test]
fn an_image_second_tip_masks_with_its_shape() {
    // the image's left half is inked, its right half empty, and the copies do not turn: each
    // dab keeps only the left half
    let mut alpha = vec![0u8; 16 * 16];
    for y in 0..16 {
        for x in 0..8 {
            alpha[y * 16 + x] = 255;
        }
    }
    let half = Arc::new(Tip::new("half", 16, 16, alpha).unwrap());
    let d = Dual { tip: Some(7), size: 1.0, scatter: 0.0, count: 1, rotate: false, ..Dual::default() };
    let one = vec![Sample::at(100.0, 60.0, 1.0, 0.0)];
    let mut s = Surface::new(200, 120).unwrap();
    paint_with(&mut s, ink(Some(d)), &one, Images { dual: Some(half), ..Images::default() });
    assert!(s.pixel(90, 60)[3] > 200, "the inked half paints");
    assert_eq!(s.pixel(110, 60)[3], 0, "the empty half masks");
    // the same brush without the image falls back to a round second tip
    let mut r = Surface::new(200, 120).unwrap();
    paint_with(&mut r, ink(Some(d)), &one, Images::default());
    assert!(r.pixel(110, 60)[3] > 200);
}

#[test]
fn hostile_dual_settings_are_clamped_and_old_brushes_have_none() {
    let d = Dual { size: f32::NAN, hardness: 9.0, scatter: -3.0, count: 200, ..Dual::default() }.sanitized();
    assert_eq!((d.size, d.hardness, d.scatter, d.count), (Dual::default().size, 1.0, 0.0, MAX_DUAL_COUNT));
    assert_eq!(Dual { count: 0, ..Dual::default() }.sanitized().count, 1);
    let old: Brush = serde_json::from_str(r#"{"kind":"ink","size":12}"#).unwrap();
    assert_eq!(old.dual, None);
    let b = ink(Some(Dual { mode: DualMode::Subtract, tip: Some(3), ..Dual::default() }));
    let back: Brush = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
    assert_eq!(back.dual, b.dual);
    // a huge brush with the most copies, in every mode, paints without stalling or panicking,
    // and each mode covers what it should: some of the dab, never more than the plain dab
    let huge = |dual: Option<Dual>| {
        let mut s = Surface::new(700, 700).unwrap();
        let b = Brush { size: 600.0, ..ink(dual) };
        paint_with(&mut s, b, &[Sample::at(350.0, 350.0, 1.0, 0.0), Sample::at(360.0, 350.0, 1.0, 0.01)], Images::default());
        (0..700).flat_map(|y| (0..700).map(move |x| (x, y))).filter(|(x, y)| s.pixel(*x, *y)[3] > 0).count()
    };
    let plain = huge(None);
    for mode in DualMode::ALL {
        let painted = huge(Some(Dual { count: MAX_DUAL_COUNT, mode, scatter: 1.0, ..Dual::default() }));
        assert!(painted > 5_000 && painted < plain, "{mode:?}: {painted} of {plain} pixels");
    }
}
