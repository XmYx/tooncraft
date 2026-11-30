//! Master controllers through the engine: poses with deformers, stops, and a value that keys the
//! whole rig as one undo step.

use super::*;
use tooncraft_doc::deform::DeformKind;
use tooncraft_doc::{DocError, Ease, PegId};

/// A body peg with an arm peg below it, the layer on the arm with a bone chain.
fn rig() -> (Engine, PegId, PegId) {
    let mut e = Engine::new(Project::new("C", 200, 200, 24, 20).unwrap());
    e.apply(Command::AddPeg { name: "Body".into(), parent: None }).unwrap();
    let body = e.project.pegs[0].id;
    e.apply(Command::AddPeg { name: "Arm".into(), parent: Some(body) }).unwrap();
    let arm = e.project.pegs[1].id;
    e.apply(Command::SetLayerPeg { layer: 0, peg: Some(arm) }).unwrap();
    e.apply(Command::AddDeformer { layer: 0, kind: DeformKind::Bone, points: vec![(0.0, 0.0), (50.0, 0.0), (100.0, 0.0)], name: None, reach: None }).unwrap();
    (e, body, arm)
}

fn key(e: &mut Engine, peg: PegId, x: f32, angle: f32) {
    e.apply(Command::SetPegKey { peg, frame: 0, x, y: 0.0, angle, scale_x: 1.0, scale_y: 1.0, skew: 0.0, ease: Ease::Linear }).unwrap();
}

#[test]
fn a_pose_now_holds_the_deformers_of_the_layers_on_its_pegs() {
    let (mut e, body, _) = rig();
    e.apply(Command::SetDeformerKey { layer: 0, index: 0, frame: 0, points: vec![(0.0, 0.0), (50.0, 0.0), (50.0, 50.0)], ease: Ease::Linear }).unwrap();
    e.apply(Command::SavePose { peg: body, frame: 0, name: "Bent".into() }).unwrap();
    let p = &e.project.poses[0];
    assert_eq!((p.keys.len(), p.deformers.len()), (2, 1));
    assert_eq!(p.deformers[0].points[2], (50.0, 50.0));
    // straighten it on frame 5, then put the pose back there: one step keys pegs and bones
    e.apply(Command::SetDeformerKey { layer: 0, index: 0, frame: 5, points: vec![(0.0, 0.0), (50.0, 0.0), (100.0, 0.0)], ease: Ease::Linear }).unwrap();
    let depth = e.undo_len();
    e.apply(Command::ApplyPose { index: 0, frame: 5 }).unwrap();
    assert_eq!(e.undo_len(), depth + 1);
    assert_eq!(e.project.layers[0].deformers[0].points_at(5)[2], (50.0, 50.0));
    e.undo().unwrap();
    assert_eq!(e.project.layers[0].deformers[0].points_at(5)[2], (100.0, 0.0));
}

#[test]
fn a_controller_value_keys_the_blend_of_its_stops_as_one_step() {
    let (mut e, body, arm) = rig();
    key(&mut e, body, 0.0, 0.0);
    key(&mut e, arm, 0.0, 0.0);
    e.apply(Command::SavePose { peg: body, frame: 0, name: "Rest".into() }).unwrap();
    key(&mut e, body, 40.0, 0.0);
    key(&mut e, arm, 0.0, 90.0);
    e.apply(Command::SetDeformerKey { layer: 0, index: 0, frame: 0, points: vec![(0.0, 0.0), (50.0, 0.0), (50.0, 50.0)], ease: Ease::Linear }).unwrap();
    e.apply(Command::SavePose { peg: body, frame: 0, name: "Reach".into() }).unwrap();
    e.apply(Command::AddController { name: String::new() }).unwrap();
    assert_eq!(e.project.controllers[0].name, "Controller 1");
    assert!(matches!(e.apply(Command::SetControllerValue { index: 0, frame: 3, value: 0.5 }), Err(EngineError::Doc(DocError::NoStops))));
    e.apply(Command::SetControllerStop { index: 0, at: 0.0, pose: 0 }).unwrap();
    e.apply(Command::SetControllerStop { index: 0, at: 1.0, pose: 1 }).unwrap();
    assert!(e.apply(Command::SetControllerStop { index: 0, at: 0.5, pose: 9 }).is_err(), "no such pose");
    let depth = e.undo_len();
    e.apply(Command::SetControllerValue { index: 0, frame: 10, value: 0.5 }).unwrap();
    assert_eq!((e.undo_len(), e.undo_label()), (depth + 1, Some("Set controller")));
    let at = |e: &Engine, id: PegId| e.project.peg(id).unwrap().at(10);
    assert!((at(&e, body).x - 20.0).abs() < 1e-3 && (at(&e, arm).angle - 45.0).abs() < 1e-3);
    assert!((e.project.layers[0].deformers[0].points_at(10)[2].0 - 75.0).abs() < 1e-3);
    assert_eq!(e.project.controllers[0].value_at(10), 0.5);
    e.undo().unwrap();
    assert!(e.project.controllers[0].keys.is_empty(), "the value goes with the keys");
    assert!((at(&e, body).x - 40.0).abs() < 1e-3);
    // past the end of the shot, or a missing controller: refused, nothing changes
    assert!(e.apply(Command::SetControllerValue { index: 0, frame: 99, value: 0.5 }).is_err());
    assert!(e.apply(Command::SetControllerValue { index: 4, frame: 1, value: 0.5 }).is_err());
    assert_eq!(e.undo_len(), depth);
    // saved with the shot
    let back = tooncraft_format::from_bytes(&tooncraft_format::to_bytes(&e.project).unwrap()).unwrap();
    assert_eq!(back.controllers, e.project.controllers);
    assert_eq!(back.poses, e.project.poses);
    e.apply(Command::RenameController { index: 0, name: "Reach".into() }).unwrap();
    e.apply(Command::RemoveControllerStop { index: 0, stop: 1 }).unwrap();
    assert!(e.apply(Command::RemoveControllerStop { index: 0, stop: 5 }).is_err());
    e.apply(Command::RemoveController { index: 0 }).unwrap();
    assert!(e.project.controllers.is_empty());
}

#[test]
fn a_controller_whose_rig_is_gone_is_refused_cleanly() {
    let (mut e, body, _) = rig();
    e.apply(Command::SavePose { peg: body, frame: 0, name: "P".into() }).unwrap();
    e.apply(Command::AddController { name: "C".into() }).unwrap();
    e.apply(Command::SetControllerStop { index: 0, at: 0.0, pose: 0 }).unwrap();
    // delete every peg and the deformer: the stop fits nothing any more
    let ids: Vec<PegId> = e.project.pegs.iter().map(|p| p.id).collect();
    for id in ids {
        e.apply(Command::DeletePeg { peg: id }).unwrap();
    }
    e.apply(Command::RemoveDeformer { layer: 0, index: 0 }).unwrap();
    let depth = e.undo_len();
    assert!(e.apply(Command::SetControllerValue { index: 0, frame: 1, value: 0.3 }).is_err());
    assert_eq!(e.undo_len(), depth);
    assert!(e.project.controllers[0].keys.is_empty(), "the refused value is not kept");
}

/// The rig with a controller from "Rest" (body x 0) at 0 to "Reach" (body x 40) at 1.
fn driven() -> (Engine, PegId) {
    let (mut e, body, arm) = rig();
    key(&mut e, body, 0.0, 0.0);
    key(&mut e, arm, 0.0, 0.0);
    e.apply(Command::SavePose { peg: body, frame: 0, name: "Rest".into() }).unwrap();
    key(&mut e, body, 40.0, 0.0);
    e.apply(Command::SavePose { peg: body, frame: 0, name: "Reach".into() }).unwrap();
    e.apply(Command::AddController { name: "C".into() }).unwrap();
    e.apply(Command::SetControllerStop { index: 0, at: 0.0, pose: 0 }).unwrap();
    e.apply(Command::SetControllerStop { index: 0, at: 1.0, pose: 1 }).unwrap();
    (e, body)
}

#[test]
fn changing_a_stop_keys_the_controllers_frames_again() {
    let (mut e, body) = driven();
    e.apply(Command::SetControllerValue { index: 0, frame: 4, value: 0.5 }).unwrap();
    e.apply(Command::SetControllerValue { index: 0, frame: 8, value: 1.0 }).unwrap();
    let x = |e: &Engine, f| e.project.peg(body).unwrap().at(f).x;
    assert_eq!((x(&e, 4), x(&e, 8)), (20.0, 40.0));
    // a new far stop: Rest again at 1 (body x 0); every keyed frame follows, in one step
    let depth = e.undo_len();
    e.apply(Command::SetControllerStop { index: 0, at: 1.0, pose: 0 }).unwrap();
    assert_eq!(e.undo_len(), depth + 1);
    assert_eq!((x(&e, 4), x(&e, 8)), (0.0, 0.0), "no stale keys from the old stop");
    e.undo().unwrap();
    assert_eq!((x(&e, 4), x(&e, 8)), (20.0, 40.0));
    // removing the far stop: the near stop alone holds everywhere
    e.apply(Command::RemoveControllerStop { index: 0, stop: 1 }).unwrap();
    assert_eq!((x(&e, 4), x(&e, 8)), (0.0, 0.0));
}

#[test]
fn taking_a_value_off_a_frame_takes_its_keys_too() {
    let (mut e, body) = driven();
    e.apply(Command::SetControllerValue { index: 0, frame: 6, value: 0.75 }).unwrap();
    assert!(e.project.peg(body).unwrap().keys.iter().any(|k| k.frame == 6));
    let depth = e.undo_len();
    e.apply(Command::RemoveControllerKey { index: 0, frame: 6 }).unwrap();
    assert_eq!((e.undo_len(), e.undo_label()), (depth + 1, Some("Remove controller key")));
    assert!(e.project.controllers[0].keys.is_empty());
    assert!(!e.project.peg(body).unwrap().keys.iter().any(|k| k.frame == 6), "the baked key went with it");
    assert!(!e.project.layers[0].deformers[0].keys.iter().any(|k| k.frame == 6));
    assert!(e.apply(Command::RemoveControllerKey { index: 0, frame: 6 }).is_err(), "nothing there now");
    e.undo().unwrap();
    assert_eq!(e.project.peg(body).unwrap().at(6).x, 30.0);
}

#[test]
fn a_pose_names_its_deformers_by_id_so_removing_one_does_not_move_it_to_another() {
    let (mut e, body, _) = rig();
    // a second bone with the same point count as the first
    e.apply(Command::AddDeformer { layer: 0, kind: DeformKind::Bone, points: vec![(0.0, 90.0), (50.0, 90.0), (100.0, 90.0)], name: None, reach: None })
        .unwrap();
    let ids: Vec<u64> = e.project.layers[0].deformers.iter().map(|d| d.id).collect();
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1]);
    e.apply(Command::SetDeformerKey { layer: 0, index: 0, frame: 0, points: vec![(0.0, 0.0), (50.0, 0.0), (50.0, 50.0)], ease: Ease::Linear }).unwrap();
    e.apply(Command::SavePose { peg: body, frame: 0, name: "P".into() }).unwrap();
    // the first bone goes; the second is now first in the list
    e.apply(Command::RemoveDeformer { layer: 0, index: 0 }).unwrap();
    e.apply(Command::ApplyPose { index: 0, frame: 5 }).unwrap();
    let left = &e.project.layers[0].deformers[0];
    assert_eq!(left.id, ids[1]);
    assert_eq!(left.points_at(5)[2], (100.0, 90.0), "the removed bone's pose was not put on the other one");
    // a new deformer never reuses a live id
    e.apply(Command::AddDeformer { layer: 0, kind: DeformKind::Bone, points: vec![(0.0, 0.0), (1.0, 0.0)], name: None, reach: None }).unwrap();
    assert_ne!(e.project.layers[0].deformers[1].id, ids[1]);
}
