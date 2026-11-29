//! Tests of the colour management commands: assigning and converting the working space, the
//! proof setup, and profiles read from files.

use crate::{Command, Engine};
use tooncraft_doc::Project;
use tooncraft_doc::colour::{Builtin, ProfileChoice, RenderIntent};

const RED: [u8; 4] = [230, 20, 10, 255];

fn engine() -> Engine {
    let mut e = Engine::new(Project::new("Colour", 32, 32, 12, 2).unwrap());
    e.apply(Command::NewDrawing { layer: 0, frame: 0 }).unwrap();
    e.apply(Command::Fill { layer: 0, frame: 0, x: 4, y: 4, color: RED, options: Default::default(), reference: Default::default() }).unwrap();
    let mut p = tooncraft_doc::palette::Palette::new("Main");
    p.push("red", [RED[0], RED[1], RED[2]]);
    e.apply(Command::SetPalettes { palettes: vec![p] }).unwrap();
    e
}

fn pixel(e: &Engine) -> [u8; 4] {
    let d = e.project.drawing_at(0, 0).unwrap();
    tooncraft_raster::unpremultiply(e.project.drawing(d).unwrap().pixel(4, 4))
}

fn p3() -> ProfileChoice {
    ProfileChoice::builtin(Builtin::DisplayP3)
}

#[test]
fn assigning_keeps_the_numbers_and_converting_keeps_the_look_one_undo_step_each() {
    let mut e = engine();
    e.apply(Command::SetWorkingSpace { profile: p3(), convert: false }).unwrap();
    assert_eq!(e.project.colour.working, p3());
    assert_eq!(pixel(&e), RED, "assign keeps the numbers");
    e.undo().unwrap();
    assert!(e.project.colour.working.is_srgb());

    let paper = e.project.paper.color;
    e.apply(Command::SetWorkingSpace { profile: p3(), convert: true }).unwrap();
    let converted = pixel(&e);
    assert_ne!(converted, RED);
    // sRGB red is inside P3: less red, a little green, same opacity
    assert!(converted[0] < RED[0] && converted[1] > RED[1] && converted[3] == 255, "{converted:?}");
    let swatch = e.project.palettes[0].swatches[0].rgb;
    assert_eq!(swatch, [converted[0], converted[1], converted[2]], "the swatch follows the paint");
    assert_eq!(e.undo_label(), Some("Convert to profile"));
    // white paper stays white
    assert!(e.project.paper.color.iter().zip(paper).all(|(a, b)| a.abs_diff(b) <= 2));
    e.undo().unwrap();
    assert_eq!(pixel(&e), RED);
    assert_eq!(e.project.palettes[0].swatches[0].rgb, [RED[0], RED[1], RED[2]]);
}

#[test]
fn a_press_profile_is_refused_as_working_space_and_a_bad_file_gives_an_error() {
    let mut e = engine();
    assert!(e.apply(Command::SetWorkingSpace { profile: ProfileChoice::builtin(Builtin::CoatedFogra39), convert: true }).is_err());
    assert!(e.apply(Command::SetWorkingSpace { profile: ProfileChoice { id: "nope".into(), ..Default::default() }, convert: false }).is_err());
    let (dir, _gone) = crate::tests::scratch_dir("colour-bad-icc");
    let bad = dir.join("bad.icc");
    std::fs::write(&bad, b"not a profile").unwrap();
    let from_file = ProfileChoice { id: String::new(), file: Some(bad.display().to_string()), ..Default::default() };
    assert!(e.apply(Command::SetWorkingSpace { profile: from_file, convert: false }).is_err());
    assert!(e.project.colour.working.is_srgb());
    assert_eq!(pixel(&e), RED);
}

#[test]
fn a_profile_read_from_a_file_becomes_the_working_space_and_the_proof_setup_is_kept() {
    let mut e = engine();
    let (dir, _gone) = crate::tests::scratch_dir("colour-icc");
    let file = dir.join("wide.icc");
    std::fs::write(&file, Builtin::AdobeRgbCompat.profile().to_bytes().as_slice()).unwrap();
    let from_file = ProfileChoice { id: String::new(), file: Some(file.display().to_string()), ..Default::default() };
    e.apply(Command::SetWorkingSpace { profile: from_file, convert: true }).unwrap();
    let w = &e.project.colour.working;
    assert!(w.icc.is_some() && w.file.is_none() && w.same_as(&ProfileChoice::builtin(Builtin::AdobeRgbCompat)));

    let json = r#"{"cmd":"set_proof_setup","proof":{"id":"sgray"},"intent":"perceptual","gamut_warning":true}"#;
    let cmd: Command = serde_json::from_str(json).unwrap();
    let undo = e.undo_len();
    e.apply(cmd).unwrap();
    let c = &e.project.colour;
    assert_eq!(c.proof.as_builtin(), Some(Builtin::SGray));
    assert_eq!(c.intent, RenderIntent::Perceptual);
    assert!(c.gamut_warning && c.black_point && !c.paper_white);
    assert_eq!(e.undo_len(), undo, "the proof setup is a view setting");
}

#[test]
fn exports_carry_the_working_space_and_imports_convert_into_it() {
    use crate::export::{ExportOptions, png_sequence, tiff_sequence};
    let mut e = engine();
    let (dir, _gone) = crate::tests::scratch_dir("colour-export");
    let o = ExportOptions { start: 0, end: 1, paper: false, ..Default::default() };
    // an sRGB shot writes untagged files
    let plain = png_sequence(&e.project, &dir, "plain", o, |_| {}).unwrap();
    assert_eq!(craft_image_codecs::embedded_icc(&std::fs::read(&plain[0]).unwrap()).unwrap(), None);

    e.apply(Command::SetWorkingSpace { profile: p3(), convert: true }).unwrap();
    let p3_red = pixel(&e);
    let png = png_sequence(&e.project, &dir, "wide", o, |_| {}).unwrap();
    let tif = tiff_sequence(&e.project, &dir, "wide", o, |_| {}).unwrap();
    for f in [&png[0], &tif[0]] {
        let icc = craft_image_codecs::embedded_icc(&std::fs::read(f).unwrap()).unwrap().expect("a profile");
        assert!(ProfileChoice::loaded(icc).unwrap().same_as(&p3()), "{}", f.display());
    }

    // the P3 file read into an sRGB shot comes back as the sRGB red it started as
    let mut back = Engine::new(Project::new("Back", 32, 32, 12, 2).unwrap());
    back.apply(Command::ImportImages { paths: vec![png[0].display().to_string()], frame: 0, hold: 1, name: "In".into(), options: Default::default() }).unwrap();
    let layer = back.project.layers.len() - 1;
    let d = back.project.drawing_at(layer, 0).unwrap();
    let got = tooncraft_raster::unpremultiply(back.project.drawing(d).unwrap().pixel(4, 4));
    assert!(got.iter().zip(RED).all(|(a, b)| a.abs_diff(b) <= 3), "{got:?}");
    // and into a P3 shot unchanged
    back.apply(Command::SetWorkingSpace { profile: p3(), convert: false }).unwrap();
    back.apply(Command::ImportImages { paths: vec![png[0].display().to_string()], frame: 0, hold: 1, name: "Again".into(), options: Default::default() })
        .unwrap();
    let layer = back.project.layers.len() - 1;
    let d = back.project.drawing_at(layer, 0).unwrap();
    let same = tooncraft_raster::unpremultiply(back.project.drawing(d).unwrap().pixel(4, 4));
    assert!(same.iter().zip(p3_red).all(|(a, b)| a.abs_diff(b) <= 1), "{same:?} vs {p3_red:?}");
}

fn glazed(deep: bool) -> Engine {
    let mut e = Engine::new(Project::new("Deep", 64, 64, 12, 2).unwrap());
    e.apply(Command::SetBitDepth { deep }).unwrap();
    e.apply(Command::NewDrawing { layer: 0, frame: 0 }).unwrap();
    let brush =
        tooncraft_brush::Brush { opacity: 0.01, size: 30.0, color: [20, 40, 160, 255], ..tooncraft_brush::Brush::preset(tooncraft_brush::BrushKind::Ink) };
    for _ in 0..40 {
        let samples = vec![tooncraft_brush::Sample::at(20.0, 32.0, 1.0, 0.0), tooncraft_brush::Sample::at(44.0, 32.0, 1.0, 0.05)];
        e.apply(Command::Stroke { layer: 0, frame: 0, brush, samples }).unwrap();
    }
    e
}

#[test]
fn a_16_bit_shot_paints_finer_steps_and_going_back_to_8_bits_is_one_undo_step() {
    let mut e = glazed(true);
    let d = e.project.drawing_at(0, 0).unwrap();
    let a16 = e.project.drawing(d).unwrap().pixel16(32, 32)[3] as f32 / 65535.0;
    let want = 1.0 - 0.99f32.powi(40);
    assert!((a16 - want).abs() < 0.003, "{a16} vs {want}");
    e.apply(Command::SetBitDepth { deep: false }).unwrap();
    assert!(!e.project.is_deep());
    assert!(e.project.drawing(d).unwrap().tiles().all(|(_, t)| t.fine().is_none()));
    assert_eq!(e.undo_label(), Some("8-bit drawings"));
    e.undo().unwrap();
    assert!(e.project.is_deep());
    assert_eq!(e.project.drawing(d).unwrap().pixel16(32, 32)[3] as f32 / 65535.0, a16);
}

#[test]
fn a_16_bit_shot_exports_and_imports_16_bit_png_and_tiff() {
    use crate::export::{ExportOptions, png_sequence, tiff_sequence};
    let e = glazed(true);
    let (dir, _gone) = crate::tests::scratch_dir("deep-export");
    let o = ExportOptions { start: 0, end: 1, paper: false, ..Default::default() };
    let d = e.project.drawing_at(0, 0).unwrap();
    let want = e.project.drawing(d).unwrap().pixel16(32, 32);
    for f in [png_sequence(&e.project, &dir, "deep", o, |_| {}).unwrap(), tiff_sequence(&e.project, &dir, "deep", o, |_| {}).unwrap()] {
        let img = craft_image_codecs::decode(&std::fs::read(&f[0]).unwrap()).unwrap();
        assert_eq!(img.sample_type(), craft_image_codecs::SampleType::U16, "{}", f[0].display());
        let px = img.to_rgba16();
        let i = (32 * 64 + 32) * 4;
        let back = tooncraft_raster::deep::premultiply16([px[i], px[i + 1], px[i + 2], px[i + 3]]);
        assert!(back.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 2), "{back:?} vs {want:?}");
        // and in again, at 16 bits
        let mut again = Engine::new(Project::new("In", 64, 64, 12, 2).unwrap());
        again.apply(Command::SetBitDepth { deep: true }).unwrap();
        again
            .apply(Command::ImportImages { paths: vec![f[0].display().to_string()], frame: 0, hold: 1, name: "In".into(), options: Default::default() })
            .unwrap();
        let layer = again.project.layers.len() - 1;
        let id = again.project.drawing_at(layer, 0).unwrap();
        let got = again.project.drawing(id).unwrap().pixel16(32, 32);
        assert!(got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 3), "{got:?} vs {want:?}");
    }
    // an 8-bit shot still writes 8-bit files
    let flat = glazed(false);
    let f = png_sequence(&flat.project, &dir, "flat", o, |_| {}).unwrap();
    assert_eq!(craft_image_codecs::decode(&std::fs::read(&f[0]).unwrap()).unwrap().sample_type(), craft_image_codecs::SampleType::U8);
}

#[test]
fn exr_keeps_16_bits_the_undo_budget_counts_residuals_and_huge_frames_are_refused() {
    use crate::export::{ExportOptions, exr_sequence, png_sequence};
    let e = glazed(true);
    let d = e.project.drawing_at(0, 0).unwrap();
    let want = e.project.drawing(d).unwrap().pixel16(32, 32);
    // a drawing's picture keeps its residuals
    assert_eq!(e.project.drawing(d).unwrap().to_image().pixel16(32, 32), want);
    let (dir, _gone) = crate::tests::scratch_dir("deep-exr");
    let o = ExportOptions { start: 0, end: 1, paper: false, ..Default::default() };
    let f = exr_sequence(&e.project, &dir, "deep", o, |_| {}).unwrap();
    let img = craft_image_codecs::decode(&std::fs::read(&f[0]).unwrap()).unwrap();
    let px = img.to_rgba16();
    let i = (32 * 64 + 32) * 4;
    let back = tooncraft_raster::deep::premultiply16([px[i], px[i + 1], px[i + 2], px[i + 3]]);
    // more than 8 bits survive: within a few 16-bit steps, not 257
    assert!(back.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 40), "{back:?} vs {want:?}");
    // undo steps of a 16-bit stroke count the residual plane (two planes per touched tile)
    let undo = e.undo.last().map(|en| en.bytes()).unwrap_or(0);
    assert!(undo >= 2 * tooncraft_raster::TILE_BYTES as u64, "{undo}");
    // a 16-bit frame larger than the budget is refused before anything is allocated
    let mut big = Engine::new(Project::new("Big", 16384, 16384, 12, 1).unwrap());
    big.apply(Command::SetBitDepth { deep: true }).unwrap();
    let err = png_sequence(&big.project, &dir, "big", o, |_| {}).unwrap_err().to_string();
    assert!(err.contains("16 bits"), "{err}");
}

#[test]
fn an_8_bit_shot_saves_no_residuals_even_from_a_16_bit_past() {
    let mut e = glazed(true);
    e.apply(Command::SetBitDepth { deep: false }).unwrap();
    // put a residual back behind the shot's back, as a paged drawing could still have
    let d = e.project.drawing_at(0, 0).unwrap();
    let mut s = e.project.drawing(d).unwrap().clone();
    if let Some(t) = s.tile_mut(0) {
        let (px, fine) = t.planes_mut(true);
        tooncraft_raster::deep::put(px, fine, 0, [100, 100, 100, 1000]);
    }
    e.project.swap_drawing(d, Some(s));
    let back = tooncraft_format::from_bytes(&tooncraft_format::to_bytes(&e.project).unwrap()).unwrap();
    assert!(back.drawing(d).unwrap().tiles().all(|(_, t)| t.fine().is_none()));
}
