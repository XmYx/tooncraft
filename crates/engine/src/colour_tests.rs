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
