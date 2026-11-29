//! Tests of scan clean-up: peg holes found and lined up, holes erased, paper made transparent
//! with the ink's colour kept, specks removed, one undo step, and a sheet without holes refused.

use tooncraft_raster::select::Affine;
use tooncraft_raster::{RgbaImage, Surface};

use crate::scan::{PegEdge, ScanCleanup, find_pegs};
use crate::{Command, Engine};
use tooncraft_doc::{Cell, Project};

const W: u32 = 400;
const H: u32 = 300;
const PAPER: [u8; 4] = [245, 240, 228, 255];

/// A scanned sheet: paper, a round hole between two slots at the top, a box outline in pencil
/// grey and a red tick, and three specks of dust; turned by `turn` radians and moved by `shift`.
fn sheet(turn: f32, shift: (f32, f32), holes: bool) -> RgbaImage {
    let mut img = RgbaImage::filled(W, H, PAPER);
    let mut put = |x: u32, y: u32, c: [u8; 4]| img.set_pixel(x, y, c);
    if holes {
        for y in 10..26u32 {
            for x in 192..208u32 {
                if (x as f32 - 199.5).powi(2) + (y as f32 - 17.5).powi(2) <= 64.0 {
                    put(x, y, [20, 20, 22, 255]);
                }
            }
            if (13..22).contains(&y) {
                for x in (120..140u32).chain(260..280) {
                    put(x, y, [20, 20, 22, 255]);
                }
            }
        }
    }
    for x in 100..300u32 {
        for t in 0..3 {
            put(x, 120 + t, [90, 90, 95, 255]);
            put(x, 240 + t, [90, 90, 95, 255]);
        }
    }
    for y in 120..243u32 {
        for t in 0..3 {
            put(100 + t, y, [90, 90, 95, 255]);
            put(297 + t, y, [90, 90, 95, 255]);
        }
    }
    for i in 0..20u32 {
        put(180 + i, 180 + i / 2, [200, 30, 30, 255]);
        put(180 + i, 181 + i / 2, [200, 30, 30, 255]);
    }
    for (x, y) in [(50, 200), (340, 60), (60, 280)] {
        put(x, y, [60, 60, 60, 255]);
    }
    if turn == 0.0 && shift == (0.0, 0.0) {
        return img;
    }
    let mut s = Surface::new(W, H).unwrap();
    s.load_image(&img).unwrap();
    let mut out = RgbaImage::filled(W, H, PAPER);
    s.composite_affine(&mut out, (0, 0), &Affine::about((200.0, 150.0), shift.0, shift.1, 1.0, 1.0, turn), 1.0, None);
    out
}

fn engine(sheets: &[RgbaImage]) -> Engine {
    let mut p = Project::new("Scans", W, H, 12, sheets.len() as u32).unwrap();
    for (f, img) in sheets.iter().enumerate() {
        let mut s = Surface::new(W, H).unwrap();
        s.load_image(img).unwrap();
        let d = p.add_drawing(Some(s)).unwrap();
        p.layers[0].cells[f] = Cell::Key(d);
    }
    Engine::new(p)
}

fn pixel(e: &Engine, frame: u32, x: u32, y: u32) -> [u8; 4] {
    let d = e.project.drawing_at(0, frame).unwrap();
    tooncraft_raster::unpremultiply(e.project.drawing(d).unwrap().pixel(x as i64, y as i64))
}

/// The centre of the box's paint (alpha-weighted), below the peg band.
fn centre(e: &Engine, frame: u32) -> (f32, f32) {
    let (mut sx, mut sy, mut n) = (0.0, 0.0, 0.0);
    for y in 60..H {
        for x in 0..W {
            let a = pixel(e, frame, x, y)[3] as f32;
            sx += x as f32 * a;
            sy += y as f32 * a;
            n += a;
        }
    }
    (sx / n, sy / n)
}

#[test]
fn peg_holes_are_found_and_their_line_gives_the_turn() {
    let p = find_pegs(&sheet(0.0, (0.0, 0.0), true), PegEdge::Top).unwrap();
    assert_eq!(p.holes.len(), 3);
    assert!((p.centre.0 - 200.0).abs() < 1.0 && (p.centre.1 - 17.5).abs() < 1.0, "{:?}", p.centre);
    assert!(p.angle.abs() < 0.01);
    let turned = find_pegs(&sheet(0.03, (4.0, -2.0), true), PegEdge::Top).unwrap();
    assert!((turned.angle - 0.03).abs() < 0.01, "{}", turned.angle);
    // the box, the tick and the specks are not holes; no holes at the bottom
    assert!(find_pegs(&sheet(0.0, (0.0, 0.0), false), PegEdge::Top).is_none());
    assert!(find_pegs(&sheet(0.0, (0.0, 0.0), true), PegEdge::Bottom).is_none());
}

#[test]
fn cleaning_lines_the_sheets_up_and_leaves_only_the_ink_in_one_undo_step() {
    let mut e = engine(&[sheet(0.0, (0.0, 0.0), true), sheet(0.035, (6.0, -3.0), true)]);
    let before = centre(&e, 1);
    e.apply(Command::CleanScans { layer: 0, options: ScanCleanup::default() }).unwrap();
    // paper, holes and specks are gone
    assert_eq!(pixel(&e, 0, 20, 150)[3], 0, "paper");
    assert_eq!(pixel(&e, 0, 200, 18)[3], 0, "the round hole");
    assert_eq!(pixel(&e, 0, 130, 17)[3], 0, "a slot");
    assert_eq!(pixel(&e, 0, 50, 200)[3], 0, "a speck");
    // the pencil keeps its grey and the tick its red, opaque where it was dense
    let line = pixel(&e, 0, 200, 121);
    assert!(line[3] > 100 && line[0].abs_diff(line[2]) < 20 && line[0] < 120, "{line:?}");
    let tick = pixel(&e, 0, 190, 185);
    assert!(tick[3] > 100 && tick[0] > 150 && tick[1] < 80, "{tick:?}");
    // the second sheet now sits on the first
    let (a, b) = (centre(&e, 0), centre(&e, 1));
    assert!((a.0 - b.0).abs() < 0.8 && (a.1 - b.1).abs() < 0.8, "{a:?} vs {b:?} (before {before:?})");
    assert_eq!(e.undo_label(), Some("Clean up scans"));
    e.undo().unwrap();
    assert_eq!(pixel(&e, 0, 20, 150), PAPER);
}

#[test]
fn a_sheet_without_holes_stops_the_clean_up_and_changes_nothing() {
    let mut e = engine(&[sheet(0.0, (0.0, 0.0), true), sheet(0.0, (0.0, 0.0), false)]);
    let err = e.apply(Command::CleanScans { layer: 0, options: ScanCleanup::default() }).unwrap_err();
    assert!(err.to_string().contains("frame 2"), "{err}");
    assert_eq!(pixel(&e, 0, 20, 150), PAPER);
    // without pegs, paper removal still works
    let o = ScanCleanup { pegs: PegEdge::None, ..Default::default() };
    e.apply(Command::CleanScans { layer: 0, options: o }).unwrap();
    assert_eq!(pixel(&e, 1, 20, 150)[3], 0);
    // hostile numbers are clamped
    let json = r#"{"cmd":"clean_scans","layer":0,"options":{"pegs":"none","paper_tolerance":1e30,"despeckle":4000000000}}"#;
    let cmd: Command = serde_json::from_str(json).unwrap();
    e.apply(cmd).unwrap();
}
