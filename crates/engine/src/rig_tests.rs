//! Rig templates: a puppet saved to a file and put into another shot with fresh ids, its poses,
//! controllers and deformers still driving it; bad files and full shots are refused cleanly.

use super::*;
use tooncraft_doc::deform::DeformKind;
use tooncraft_doc::{Cell, Ease, PegId};
use tooncraft_raster::{RgbaImage, Surface};

/// Removes a test's folder when the test ends, also when it fails.
struct Gone(std::path::PathBuf);
impl Drop for Gone {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn folder(name: &str) -> Gone {
    let d = std::env::temp_dir().join(format!("tooncraft-rig-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    Gone(d)
}

fn dot(w: u32, h: u32, x: u32, y: u32) -> Surface {
    let mut img = RgbaImage::transparent(w, h);
    for yy in y..y + 4 {
        for xx in x..x + 4 {
            img.set_pixel(xx, yy, [0, 0, 0, 255]);
        }
    }
    let mut s = Surface::new(w, h).unwrap();
    s.load_image(&img).unwrap();
    s
}

/// A shot with a puppet: Body peg ← Arm peg, a layer on the arm with two drawings and a bone, a
/// pose and a controller; plus an unrelated layer and peg that must stay behind.
fn puppet() -> Engine {
    let mut p = Project::new("Puppet", 120, 80, 24, 10).unwrap();
    let a = p.add_drawing(Some(dot(120, 80, 10, 10))).unwrap();
    let b = p.add_drawing(Some(dot(120, 80, 50, 10))).unwrap();
    let c = p.add_drawing(Some(dot(120, 80, 90, 60))).unwrap();
    p.layers[0].cells[0] = Cell::Key(c);
    let mut e = Engine::new(p);
    e.apply(Command::AddLayer { name: "Arm".into(), index: None }).unwrap();
    e.project.layers[1].cells[0] = Cell::Key(a);
    e.project.layers[1].cells[5] = Cell::Key(b);
    e.project.set_drawing_name(b, "fist").unwrap();
    e.apply(Command::AddPeg { name: "Other".into(), parent: None }).unwrap();
    e.apply(Command::AddPeg { name: "Body".into(), parent: None }).unwrap();
    let body = e.project.pegs[1].id;
    e.apply(Command::AddPeg { name: "Arm".into(), parent: Some(body) }).unwrap();
    let arm = e.project.pegs[2].id;
    e.apply(Command::SetLayerPeg { layer: 1, peg: Some(arm) }).unwrap();
    e.apply(Command::SetPegKey { peg: arm, frame: 0, x: 5.0, y: 0.0, angle: 10.0, scale_x: 1.0, scale_y: 1.0, skew: 0.0, ease: Ease::Linear }).unwrap();
    e.apply(Command::AddDeformer { layer: 1, kind: DeformKind::Bone, points: vec![(0.0, 0.0), (60.0, 0.0)], name: Some("Bone".into()), reach: None }).unwrap();
    e.apply(Command::SavePose { peg: body, frame: 0, name: "Rest".into() }).unwrap();
    e.apply(Command::AddController { name: "Wave".into() }).unwrap();
    e.apply(Command::SetControllerStop { index: 0, at: 0.0, pose: 0 }).unwrap();
    e
}

#[test]
fn a_rig_goes_to_another_shot_with_fresh_ids_and_keeps_working() {
    let dir = folder("round");
    let file = dir.0.join("arm.toonrig").to_string_lossy().into_owned();
    let a = puppet();
    let body = a.project.pegs[1].id;
    let mut a = a;
    let n = a.undo_len();
    a.apply(Command::SaveRigTemplate { peg: body, path: file.clone() }).unwrap();
    assert_eq!(a.undo_len(), n, "saving a template is not an undo step");
    let t = crate::rig::read_template(&file).unwrap();
    assert_eq!(
        crate::rig::summary(&t),
        crate::rig::Summary { pegs: 2, layers: 1, drawings: 2, poses: 1, controllers: 1 },
        "the other layer and peg stay behind"
    );

    // a bigger shot that already has pegs and layers of its own
    let mut b = Engine::new(Project::new("Scene", 200, 120, 24, 6).unwrap());
    b.apply(Command::AddPeg { name: "Camera rig".into(), parent: None }).unwrap();
    let before = b.project.clone();
    b.apply(Command::InsertRigTemplate { path: file.clone() }).unwrap();
    assert_eq!(b.undo_label(), Some("Insert rig"));
    assert_eq!(b.project.pegs.len(), 3);
    let (nbody, narm) = (b.project.pegs[1].id, b.project.pegs[2].id);
    assert!(nbody != PegId(1) || narm != PegId(2), "fresh ids");
    assert_eq!(b.project.peg(narm).unwrap().parent, Some(nbody));
    let l = b.project.layers.last().unwrap();
    assert_eq!((l.name.as_str(), l.peg, l.cells.len()), ("Arm", Some(narm), 6), "cells cut to the shorter shot");
    assert_eq!(l.deformers.len(), 1);
    // drawings centred on the bigger canvas, with their name
    let Cell::Key(first) = l.cells[0] else { panic!("a drawing on frame 1") };
    assert_eq!(b.project.drawing(first).unwrap().pixel(10 + 40, 10 + 20)[3], 255);
    let Cell::Key(fist) = l.cells[5] else { panic!("a drawing on frame 6") };
    assert_eq!(b.project.drawing_names.get(&fist).map(String::as_str), Some("fist"));
    assert_eq!(l.deformers[0].rest[1], (60.0 + 40.0, 20.0), "deformer points move with the drawings");
    // the pose and the controller drive the new pegs
    assert_eq!(b.project.poses[0].keys[0].0, nbody);
    assert_eq!(b.project.poses[0].deformers[0].layer, l.id);
    assert_eq!(b.project.controllers[0].stops[0].pose.keys[1].0, narm);
    b.apply(Command::ApplyPose { index: 0, frame: 3 }).unwrap();
    assert_eq!(b.project.peg(narm).unwrap().at(3).angle, 10.0);
    // one step undoes it all
    b.undo().unwrap();
    b.undo().unwrap();
    assert_eq!(b.project, before);
}

#[test]
fn bad_files_and_full_shots_are_refused_and_change_nothing() {
    let dir = folder("bad");
    let junk = dir.0.join("junk.toonrig");
    std::fs::write(&junk, b"PK\x03\x04 not really").unwrap();
    let mut b = Engine::new(Project::new("Scene", 100, 100, 24, 6).unwrap());
    let before = b.project.clone();
    for path in [junk.to_string_lossy().into_owned(), dir.0.join("missing.toonrig").to_string_lossy().into_owned()] {
        assert!(b.apply(Command::InsertRigTemplate { path }).is_err());
    }
    // a project file with no pegs is no rig
    let plain = dir.0.join("plain.toonrig");
    std::fs::write(&plain, tooncraft_format::to_bytes(&Project::new("x", 10, 10, 24, 2).unwrap()).unwrap()).unwrap();
    assert!(matches!(b.apply(Command::InsertRigTemplate { path: plain.to_string_lossy().into_owned() }), Err(EngineError::Import(_))));
    assert!(b.apply(Command::SaveRigTemplate { peg: PegId(42), path: dir.0.join("no.toonrig").to_string_lossy().into_owned() }).is_err());
    assert_eq!(b.project, before);
    // a shot with no room for the rig's pegs: refused whole, nothing added
    let mut a = puppet();
    let body = a.project.pegs[1].id;
    let file = dir.0.join("arm.toonrig").to_string_lossy().into_owned();
    a.apply(Command::SaveRigTemplate { peg: body, path: file.clone() }).unwrap();
    for i in 0..tooncraft_doc::peg::MAX_PEGS - 1 {
        b.project.add_peg(&format!("P{i}"), None).unwrap();
    }
    let full = b.project.clone();
    let depth = b.undo_len();
    assert!(b.apply(Command::InsertRigTemplate { path: file }).is_err());
    assert_eq!((b.project == full, b.undo_len()), (true, depth));
}

#[test]
fn a_cut_out_swap_shows_the_drawing_from_here_until_the_next_one() {
    let mut e = puppet();
    let Cell::Key(fist) = e.project.layers[1].cells[5] else { panic!("fist on frame 6") };
    let Cell::Key(open) = e.project.layers[1].cells[0] else { panic!("open hand on frame 1") };
    // frames 2…5 are blank in the puppet: hold the open hand over them first
    for f in 1..5 {
        e.project.layers[1].cells[f] = Cell::Hold;
    }
    e.apply(Command::SwapFromHere { layer: 1, frame: 2, drawing: fist }).unwrap();
    assert_eq!(e.undo_label(), Some("Swap drawing"));
    let shown: Vec<_> = (0..6).map(|f| e.project.drawing_at(1, f)).collect();
    assert_eq!(shown, vec![Some(open), Some(open), Some(fist), Some(fist), Some(fist), Some(fist)], "the hold it cut now shows the fist");
    assert!(e.apply(Command::SwapFromHere { layer: 1, frame: 99, drawing: fist }).is_err());
    assert!(e.apply(Command::SwapFromHere { layer: 1, frame: 1, drawing: tooncraft_doc::DrawingId(999) }).is_err());
    e.undo().unwrap();
    assert_eq!(e.project.drawing_at(1, 3), Some(open));
}

#[test]
fn a_vector_puppet_keeps_its_lines_on_its_pixels_when_centred_and_edited() {
    let dir = folder("vector");
    let file = dir.0.join("v.toonrig").to_string_lossy().into_owned();
    let mut a = Engine::new(Project::new("V", 120, 80, 24, 4).unwrap());
    a.apply(Command::AddPeg { name: "Body".into(), parent: None }).unwrap();
    let body = a.project.pegs[0].id;
    a.apply(Command::SetLayerPeg { layer: 0, peg: Some(body) }).unwrap();
    a.apply(Command::SetLayerVector { layer: 0, vector: true }).unwrap();
    let pts =
        vec![tooncraft_vector::VPoint::new(10.0, 40.0, 4.0), tooncraft_vector::VPoint::new(60.0, 40.0, 4.0), tooncraft_vector::VPoint::new(110.0, 40.0, 4.0)];
    a.apply(Command::VectorStroke { layer: 0, frame: 0, color: [0, 0, 0, 255], points: pts, tolerance: 0.0, style: Default::default() }).unwrap();
    a.apply(Command::SaveRigTemplate { peg: body, path: file.clone() }).unwrap();
    // a canvas 80 px wider and 40 px taller: everything moves (40, 20)
    let mut b = Engine::new(Project::new("B", 200, 120, 24, 4).unwrap());
    b.apply(Command::InsertRigTemplate { path: file }).unwrap();
    let li = b.project.layers.len() - 1;
    let d = b.project.drawing_at(li, 0).unwrap();
    let line = b.project.vectors.get(&d).unwrap().strokes[0].points.clone();
    let (first, last) = (line[0], line[line.len() - 1]);
    assert!((first.x - 50.0).abs() < 0.5 && (first.y - 60.0).abs() < 0.5, "the line moved with the pixels: {first:?}");
    assert!((last.x - 150.0).abs() < 0.5 && (last.y - 60.0).abs() < 0.5, "{last:?}");
    assert_eq!(b.project.drawing(d).unwrap().pixel(100, 60)[3], 255);
    // an edit repaints from the lines: the drawing stays where it is
    b.apply(Command::EditVector { layer: li, frame: 0, edit: crate::vector::VectorEdit::MovePoint { stroke: 0, point: 0, x: line[0].x, y: line[0].y } })
        .unwrap();
    assert_eq!(b.project.drawing(d).unwrap().pixel(100, 60)[3], 255, "no jump on the next edit");
    assert_eq!(b.project.drawing(d).unwrap().pixel(60, 40)[3], 0, "nothing left at the old place");
}

#[test]
fn poses_and_controllers_left_out_are_counted_and_a_no_op_swap_makes_no_step() {
    let dir = folder("dropped");
    let file = dir.0.join("arm.toonrig").to_string_lossy().into_owned();
    let mut a = puppet();
    let body = a.project.pegs[1].id;
    a.apply(Command::SaveRigTemplate { peg: body, path: file.clone() }).unwrap();
    let mut b = Engine::new(Project::new("Scene", 120, 80, 24, 10).unwrap());
    for i in 0..tooncraft_doc::pose::MAX_POSES {
        b.project.poses.push(tooncraft_doc::pose::Pose { name: format!("P{i}"), keys: Vec::new(), deformers: Vec::new() });
    }
    b.apply(Command::InsertRigTemplate { path: file }).unwrap();
    assert_eq!(b.rig_dropped(), 1, "the full pose library left the rig's pose out, and says so");
    // keying the drawing that is already keyed there changes nothing and adds no step
    let li = b.project.layers.len() - 1;
    let Cell::Key(d) = b.project.layers[li].cells[0] else { panic!("a drawing on frame 1") };
    let depth = b.undo_len();
    b.apply(Command::SwapFromHere { layer: li, frame: 0, drawing: d }).unwrap();
    assert_eq!(b.undo_len(), depth);
}
