//! Deformers through the engine: commands as undo steps, bent rendering, saving and hostile input.

use super::*;
use tooncraft_doc::deform::DeformKind;
use tooncraft_doc::{Cell, DocError, Ease, PegKey, RenderOptions, render::render_frame};
use tooncraft_raster::{RgbaImage, Surface};

/// A shot with a horizontal bar (x 20…180, y 96…104) on layer 0 at every frame.
fn bar() -> Engine {
    let mut p = Project::new("D", 200, 200, 24, 10).unwrap();
    let mut img = RgbaImage::transparent(200, 200);
    for y in 96..104 {
        for x in 20..180 {
            img.set_pixel(x, y, [0, 0, 0, 255]);
        }
    }
    let mut s = Surface::new(200, 200).unwrap();
    s.load_image(&img).unwrap();
    let id = p.add_drawing(Some(s)).unwrap();
    p.layers[0].cells[0] = Cell::Key(id);
    for c in p.layers[0].cells.iter_mut().skip(1) {
        *c = Cell::Hold;
    }
    Engine::new(p)
}

fn ink(e: &Engine, frame: u32, x: u32, y: u32) -> bool {
    render_frame(&e.project, frame, RenderOptions { paper: false, ..Default::default() }).pixel(x, y)[3] > 128
}

fn arm(e: &mut Engine) {
    e.apply(Command::AddDeformer { layer: 0, kind: DeformKind::Bone, points: vec![(20.0, 100.0), (100.0, 100.0), (180.0, 100.0)], name: None, reach: None })
        .unwrap();
}

#[test]
fn a_posed_bone_bends_the_drawing_and_every_change_is_one_undo_step() {
    let mut e = bar();
    let depth = e.undo_len();
    arm(&mut e);
    assert_eq!((e.undo_len(), e.undo_label()), (depth + 1, Some("Add deformer")));
    assert_eq!(e.project.layers[0].deformers[0].name, "Bone 1");
    assert!(ink(&e, 0, 150, 100), "at rest nothing moves");
    // frame 5: the forearm hangs straight down from the elbow
    e.apply(Command::SetDeformerKey { layer: 0, index: 0, frame: 5, points: vec![(20.0, 100.0), (100.0, 100.0), (100.0, 180.0)], ease: Ease::Linear }).unwrap();
    assert_eq!(e.undo_label(), Some("Pose deformer"));
    assert!(ink(&e, 5, 50, 100), "the upper arm stays");
    assert!(!ink(&e, 5, 150, 100), "the forearm left its place");
    assert!(ink(&e, 5, 100, 150), "and hangs down");
    // the drawing itself is untouched
    let d = e.project.drawing_at(0, 5).unwrap();
    assert_eq!(e.project.drawing(d).unwrap().pixel(150, 100)[3], 255);
    // switched off: straight again
    e.apply(Command::SetDeformer { layer: 0, index: 0, name: Some("Arm".into()), reach: None, enabled: Some(false), rest: None }).unwrap();
    assert!(ink(&e, 5, 150, 100));
    assert_eq!(e.project.layers[0].deformers[0].name, "Arm");
    e.undo().unwrap();
    assert!(!ink(&e, 5, 150, 100), "undo brings the bend back");
    e.apply(Command::RemoveDeformerKey { layer: 0, index: 0, frame: 5 }).unwrap();
    assert!(ink(&e, 5, 150, 100));
    assert!(e.apply(Command::RemoveDeformerKey { layer: 0, index: 0, frame: 5 }).is_err(), "no key there");
    e.apply(Command::RemoveDeformer { layer: 0, index: 0 }).unwrap();
    assert!(e.project.layers[0].deformers.is_empty());
    e.undo().unwrap();
    e.undo().unwrap();
    assert!(!ink(&e, 5, 150, 100), "the posed deformer is back");
}

#[test]
fn a_pegged_layer_bends_first_and_then_moves_with_its_peg() {
    let mut e = bar();
    arm(&mut e);
    e.apply(Command::SetDeformerKey { layer: 0, index: 0, frame: 0, points: vec![(20.0, 100.0), (100.0, 100.0), (100.0, 180.0)], ease: Ease::Linear }).unwrap();
    let id = e.project.add_peg("Body", None).unwrap();
    e.project.layers[0].peg = Some(id);
    e.project.peg_mut(id).unwrap().set_key(PegKey { x: -40.0, ..PegKey::rest(0) });
    assert!(ink(&e, 0, 60, 150), "bent down at x 100, then moved 40 left");
    assert!(!ink(&e, 0, 100, 150));
}

#[test]
fn bad_deformer_commands_are_refused_and_change_nothing() {
    let mut e = bar();
    let depth = e.undo_len();
    let bad = |kind, points: Vec<(f32, f32)>| Command::AddDeformer { layer: 0, kind, points, name: None, reach: None };
    assert!(e.apply(bad(DeformKind::Bone, vec![(0.0, 0.0)])).is_err(), "one point is no bone");
    assert!(e.apply(bad(DeformKind::Curve, vec![(0.0, 0.0); 5])).is_err(), "a curve is 3k + 1 points");
    assert!(e.apply(bad(DeformKind::Envelope, vec![(0.0, 0.0); 65])).is_err(), "too many points");
    assert!(e.apply(Command::AddDeformer { layer: 9, kind: DeformKind::Bone, points: vec![(0.0, 0.0), (1.0, 1.0)], name: None, reach: None }).is_err());
    arm(&mut e);
    assert!(e.apply(Command::SetDeformerKey { layer: 0, index: 0, frame: 2, points: vec![(0.0, 0.0)], ease: Ease::Linear }).is_err(), "wrong count");
    assert!(e.apply(Command::SetDeformerKey { layer: 0, index: 0, frame: 99, points: vec![(0.0, 0.0); 3], ease: Ease::Linear }).is_err(), "past the end");
    assert!(e.apply(Command::SetDeformerKey { layer: 0, index: 4, frame: 2, points: vec![(0.0, 0.0); 3], ease: Ease::Linear }).is_err());
    assert!(e.apply(Command::SetDeformer { layer: 0, index: 0, name: None, reach: None, enabled: None, rest: Some(vec![(1.0, 1.0)]) }).is_err());
    assert!(e.apply(Command::RemoveDeformer { layer: 0, index: 3 }).is_err());
    assert_eq!(e.undo_len(), depth + 1, "only the good add made a step");
    for _ in 1..tooncraft_doc::deform::MAX_DEFORMERS {
        arm(&mut e);
    }
    assert!(matches!(
        e.apply(Command::AddDeformer { layer: 0, kind: DeformKind::Bone, points: vec![(0.0, 0.0), (1.0, 1.0)], name: None, reach: None }),
        Err(EngineError::Doc(DocError::TooManyDeformers))
    ));
    // NaN points are repaired, and a pose that flings the drawing far away renders without a crash
    e.apply(Command::SetDeformerKey { layer: 0, index: 0, frame: 1, points: vec![(f32::NAN, 0.0), (1.0e9, -1.0e9), (f32::INFINITY, 3.0)], ease: Ease::Linear })
        .unwrap();
    let _ = render_frame(&e.project, 1, RenderOptions::default());
}

#[test]
fn deformers_are_saved_with_the_shot_and_a_new_rest_with_other_points_drops_the_keys() {
    let mut e = bar();
    arm(&mut e);
    e.apply(Command::SetDeformerKey { layer: 0, index: 0, frame: 3, points: vec![(20.0, 100.0), (100.0, 100.0), (100.0, 20.0)], ease: Ease::In }).unwrap();
    e.apply(Command::AddDeformer {
        layer: 0,
        kind: DeformKind::Envelope,
        points: vec![(10.0, 90.0), (190.0, 90.0), (190.0, 110.0), (10.0, 110.0)],
        name: Some("Body".into()),
        reach: Some(12.0),
    })
    .unwrap();
    let back = tooncraft_format::from_bytes(&tooncraft_format::to_bytes(&e.project).unwrap()).unwrap();
    assert_eq!(back.layers[0].deformers, e.project.layers[0].deformers);
    assert!(back.layers[0].deformers[0].keys[0].ease == Ease::In);
    e.apply(Command::SetDeformer { layer: 0, index: 0, name: None, reach: None, enabled: None, rest: Some(vec![(0.0, 0.0), (50.0, 0.0)]) }).unwrap();
    assert!(e.project.layers[0].deformers[0].keys.is_empty());
    e.apply(Command::SetDeformer { layer: 1 - 1, index: 1, name: None, reach: Some(f32::NAN), enabled: None, rest: None }).unwrap();
    assert_eq!(e.project.layers[0].deformers[1].reach, 0.0);
}

#[test]
fn a_bend_is_made_once_and_reused_until_the_pose_or_the_drawing_changes() {
    let mut e = bar();
    arm(&mut e);
    e.apply(Command::SetDeformerKey { layer: 0, index: 0, frame: 2, points: vec![(20.0, 100.0), (100.0, 100.0), (100.0, 180.0)], ease: Ease::Linear }).unwrap();
    let tiles = |s: &Surface| s.tiles().map(|(i, t)| (i, t.revision())).collect::<Vec<_>>();
    let ta = {
        let p = &e.project;
        let a = p.shown_drawing(0, 2).unwrap();
        let b = p.shown_drawing(0, 3).unwrap();
        assert!(matches!(a, std::borrow::Cow::Owned(_)));
        assert_eq!(tiles(&a), tiles(&b), "frame 3 holds the same pose: the same bend, not a new warp");
        // a full render reads the layer from several places; still one bend for this pose
        let _ = render_frame(p, 2, RenderOptions::default());
        assert_eq!(tiles(&p.shown_drawing(0, 2).unwrap()), tiles(&a));
        tiles(&a)
    };
    // another pose is a new bend
    e.apply(Command::SetDeformerKey { layer: 0, index: 0, frame: 6, points: vec![(20.0, 100.0), (100.0, 100.0), (100.0, 20.0)], ease: Ease::Linear }).unwrap();
    let c = e.project.shown_drawing(0, 6).unwrap().into_owned();
    assert_ne!(tiles(&c), ta);
    // a clone starts empty and gives the same pixels
    let q = e.project.clone();
    let d = q.shown_drawing(0, 6).unwrap();
    assert_eq!(d.pixel(100, 30), c.pixel(100, 30));
    assert_eq!(e.project.bend_failures(), 0);
    // a single bone stretched to the edge of the world cannot be bent: shown straight, counted
    let mut g = bar();
    g.apply(Command::AddDeformer { layer: 0, kind: DeformKind::Bone, points: vec![(20.0, 100.0), (100.0, 100.0)], name: None, reach: None }).unwrap();
    g.apply(Command::SetDeformerKey { layer: 0, index: 0, frame: 1, points: vec![(20.0, 100.0), (1.0e6, 100.0)], ease: Ease::Linear }).unwrap();
    let f = g.project.shown_drawing(0, 1).unwrap();
    assert!(matches!(f, std::borrow::Cow::Borrowed(_)));
    assert_eq!(g.project.bend_failures(), 1);
}
