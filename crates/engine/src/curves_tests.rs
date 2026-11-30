//! Curve editor commands: moving, easing and removing several peg keys as one undo step.

use super::*;
use tooncraft_doc::{Channel, Ease, PegId};

fn engine_with_keys() -> (Engine, PegId) {
    let mut e = Engine::new(Project::new("C", 64, 64, 24, 40).unwrap());
    e.apply(Command::AddPeg { name: "Arm".into(), parent: None }).unwrap();
    let peg = PegId(1);
    for (frame, x) in [(0, 0.0), (10, 50.0), (20, 20.0)] {
        e.apply(Command::SetPegKey { peg, frame, x, y: 0.0, angle: 0.0, scale_x: 1.0, scale_y: 1.0, skew: 0.0, ease: Ease::Linear }).unwrap();
    }
    (e, peg)
}

fn frames(e: &Engine, peg: PegId) -> Vec<(u32, f32)> {
    e.project.peg(peg).map(|p| p.keys.iter().map(|k| (k.frame, k.x)).collect()).unwrap_or_default()
}

#[test]
fn moving_keys_is_one_undo_step_and_refusals_change_nothing() {
    let (mut e, peg) = engine_with_keys();
    let depth = e.undo_len();
    e.apply(Command::MovePegKeys { peg, frames: vec![10, 20], by_frames: 3, channel: Some(Channel::X), by_value: -5.0 }).unwrap();
    assert_eq!(frames(&e, peg), [(0, 0.0), (13, 45.0), (23, 15.0)]);
    assert_eq!(e.undo_len(), depth + 1);
    assert_eq!(e.undo_label(), Some("Move keys"));
    e.apply(Command::MovePegKeys { peg, frames: vec![13], by_frames: 0, channel: Some(Channel::X), by_value: 1.0 }).unwrap();
    assert_eq!(e.undo_label(), Some("Change key values"));
    e.undo().unwrap();
    e.undo().unwrap();
    assert_eq!(frames(&e, peg), [(0, 0.0), (10, 50.0), (20, 20.0)]);
    let before = e.project.clone();
    let depth = e.undo_len();
    for bad in [
        Command::MovePegKeys { peg, frames: vec![10], by_frames: -10, channel: None, by_value: 0.0 },
        Command::MovePegKeys { peg, frames: vec![20], by_frames: 20, channel: None, by_value: 0.0 },
        Command::MovePegKeys { peg, frames: vec![5], by_frames: 1, channel: None, by_value: 0.0 },
        Command::MovePegKeys { peg: PegId(9), frames: vec![0], by_frames: 1, channel: None, by_value: 0.0 },
    ] {
        assert!(e.apply(bad).is_err());
    }
    assert_eq!(e.project, before, "refused moves leave the project as it was");
    assert_eq!(e.undo_len(), depth, "and add no undo step");
}

#[test]
fn eases_are_set_on_every_chosen_key_at_once() {
    let (mut e, peg) = engine_with_keys();
    let depth = e.undo_len();
    e.apply(Command::SetPegEases { peg, frames: vec![0, 10], ease: Ease::Curve { x1: 7.0, y1: f32::NAN, x2: 0.4, y2: -9.0 } }).unwrap();
    assert_eq!(e.undo_len(), depth + 1);
    let eases: Vec<Ease> = e.project.peg(peg).map(|p| p.keys.iter().map(|k| k.ease).collect()).unwrap_or_default();
    let clamped = Ease::Curve { x1: 1.0, y1: 0.5, x2: 0.4, y2: -2.0 };
    assert_eq!(eases, [clamped, clamped, Ease::Linear]);
    e.apply(Command::RemovePegKeys { peg, frames: vec![0, 20, 33] }).unwrap();
    assert_eq!(frames(&e, peg), [(10, 50.0)]);
    assert_eq!(e.undo_len(), depth + 2);
    e.undo().unwrap();
    assert_eq!(frames(&e, peg).len(), 3);
}

#[test]
fn curve_commands_read_from_json_lines() {
    let line = r#"{"cmd":"move_peg_keys","peg":1,"frames":[10],"by_frames":2,"channel":"scale_x","by_value":0.5}"#;
    let cmd: Command = serde_json::from_str(line).unwrap();
    assert_eq!(cmd, Command::MovePegKeys { peg: PegId(1), frames: vec![10], by_frames: 2, channel: Some(Channel::ScaleX), by_value: 0.5 });
    let line = r#"{"cmd":"set_peg_eases","peg":1,"frames":[0,10],"ease":{"kind":"hold"}}"#;
    let cmd: Command = serde_json::from_str(line).unwrap();
    assert_eq!(cmd, Command::SetPegEases { peg: PegId(1), frames: vec![0, 10], ease: Ease::Hold });
}

#[test]
fn poses_are_saved_applied_renamed_and_removed_as_undo_steps() {
    let (mut e, arm) = engine_with_keys();
    e.apply(Command::AddPeg { name: "Hand".into(), parent: Some(arm) }).unwrap();
    let hand = PegId(2);
    e.apply(Command::SetPegKey { peg: hand, frame: 10, x: 0.0, y: 0.0, angle: 45.0, scale_x: 1.0, scale_y: 1.0, skew: 0.0, ease: Ease::Linear }).unwrap();
    e.apply(Command::SavePose { peg: arm, frame: 10, name: "Reach".into() }).unwrap();
    assert_eq!(e.undo_label(), Some("Save pose"));
    assert_eq!(e.project.poses[0].keys.iter().map(|(id, _)| *id).collect::<Vec<_>>(), [arm, hand], "the arm and the hand below it");
    let depth = e.undo_len();
    e.apply(Command::ApplyPose { index: 0, frame: 30 }).unwrap();
    assert_eq!(e.undo_len(), depth + 1, "applying is one undo step");
    assert_eq!(e.undo_label(), Some("Apply pose"));
    let at30 = |e: &Engine, id| e.project.peg(id).map(|p| p.at(30));
    assert_eq!(at30(&e, arm).map(|k| (k.frame, k.x)), Some((30, 50.0)));
    assert_eq!(at30(&e, hand).map(|k| k.angle), Some(45.0));
    e.apply(Command::RenamePose { index: 0, name: "  Reach up ".into() }).unwrap();
    assert_eq!(e.project.poses[0].name, "Reach up");
    e.undo().unwrap();
    e.undo().unwrap();
    assert_eq!(at30(&e, hand).map(|k| k.angle), Some(45.0), "a hold: the hand keeps its last key");
    assert!(!e.project.peg(arm).is_some_and(|p| p.has_key(30)), "undo takes the pose's keys back");
    let before = e.project.clone();
    let depth = e.undo_len();
    for bad in [
        Command::SavePose { peg: PegId(9), frame: 0, name: "x".into() },
        Command::SavePose { peg: arm, frame: 40, name: "x".into() },
        Command::ApplyPose { index: 3, frame: 0 },
        Command::ApplyPose { index: 0, frame: 40 },
        Command::RenamePose { index: 3, name: "x".into() },
        Command::RemovePose { index: 3 },
    ] {
        assert!(e.apply(bad).is_err());
    }
    assert_eq!(e.project, before, "refusals change nothing");
    assert_eq!(e.undo_len(), depth);
    // a pose whose pegs are all gone is refused
    e.apply(Command::RemovePose { index: 0 }).unwrap();
    assert!(e.project.poses.is_empty());
    e.project.poses.push(tooncraft_doc::pose::Pose { name: "Lost".into(), keys: vec![(PegId(77), tooncraft_doc::PegKey::rest(0))], deformers: Vec::new() });
    let before = e.project.clone();
    assert!(e.apply(Command::ApplyPose { index: 0, frame: 1 }).is_err());
    assert_eq!(e.project, before);
}

#[test]
fn a_recorded_take_sets_its_keys_as_one_undo_step_and_refusals_change_nothing() {
    let (mut e, peg) = engine_with_keys();
    let depth = e.undo_len();
    let key = |frame, x| tooncraft_doc::PegKey { x, ..tooncraft_doc::PegKey::rest(frame) };
    e.apply(Command::SetPegKeys { peg, keys: vec![key(10, 7.0), key(11, 8.0), key(12, f32::NAN)] }).unwrap();
    assert_eq!(frames(&e, peg), [(0, 0.0), (10, 7.0), (11, 8.0), (12, 0.0), (20, 20.0)], "a hostile value is sanitized");
    assert_eq!(e.undo_len(), depth + 1);
    assert_eq!(e.undo_label(), Some("Record motion"));
    e.undo().unwrap();
    assert_eq!(frames(&e, peg), [(0, 0.0), (10, 50.0), (20, 20.0)]);
    let before = e.project.clone();
    let depth = e.undo_len();
    let many = (0..=tooncraft_doc::peg::MAX_PEG_KEYS as u32).map(|f| key(f % 40, 1.0)).collect();
    for bad in [
        Command::SetPegKeys { peg, keys: vec![key(5, 1.0), key(40, 1.0)] },
        Command::SetPegKeys { peg: PegId(9), keys: vec![key(5, 1.0)] },
        Command::SetPegKeys { peg, keys: many },
    ] {
        assert!(e.apply(bad).is_err());
    }
    e.apply(Command::SetPegKeys { peg, keys: vec![] }).unwrap();
    assert_eq!(e.project, before, "refused or empty takes change nothing");
    assert_eq!(e.undo_len(), depth, "and push no undo step");
}

#[test]
fn cameras_and_cuts_are_undo_steps_and_removing_a_camera_renumbers_its_cuts() {
    let mut e = Engine::new(Project::new("Cams", 100, 50, 24, 40).unwrap());
    let key = |frame, x, camera| Command::SetCameraKey { frame, x, y: 25.0, zoom: 1.0, angle: 0.0, camera };
    e.apply(Command::AddCamera { name: " Close ".into(), from: None }).unwrap();
    e.apply(Command::AddCamera { name: "Wide".into(), from: Some(1) }).unwrap();
    assert_eq!(e.undo_label(), Some("Add camera"));
    assert_eq!(e.project.cameras.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Close", "Wide"]);
    e.apply(key(0, 30.0, 1)).unwrap();
    e.apply(key(0, 70.0, 2)).unwrap();
    assert!(e.project.camera.keys.is_empty(), "the main camera is untouched");
    e.apply(Command::SetCameraCut { frame: 10, camera: 1 }).unwrap();
    e.apply(Command::SetCameraCut { frame: 20, camera: 2 }).unwrap();
    e.apply(Command::SetCameraCut { frame: 30, camera: 0 }).unwrap();
    assert_eq!([5, 10, 25, 35].map(|f| e.project.camera_index_at(f)), [0, 1, 2, 0]);
    let depth = e.undo_len();
    e.apply(Command::RemoveCamera { camera: 1 }).unwrap();
    assert_eq!(e.undo_len(), depth + 1);
    assert_eq!(e.project.cameras.len(), 1);
    assert_eq!(e.project.camera_cuts.iter().map(|c| (c.frame, c.camera)).collect::<Vec<_>>(), [(20, 1), (30, 0)], "its cut went, Wide moved down");
    assert_eq!(e.project.camera_at(25).keys[0].x, 70.0);
    e.undo().unwrap();
    assert_eq!(e.project.camera_index_at(12), 1, "undo brings the camera and its cut back");
    let before = e.project.clone();
    let depth = e.undo_len();
    for bad in [
        key(0, 1.0, 9),
        key(40, 1.0, 1),
        Command::RemoveCamera { camera: 0 },
        Command::RemoveCamera { camera: 5 },
        Command::RenameCamera { camera: 0, name: "x".into() },
        Command::SetCameraCut { frame: 3, camera: 3 },
        Command::SetCameraCut { frame: 99, camera: 0 },
        Command::AddCamera { name: "x".into(), from: Some(8) },
        Command::RemoveCameraShake { index: 0, camera: 1 },
        Command::SetCamera { enabled: false, camera: 4 },
    ] {
        assert!(e.apply(bad).is_err());
    }
    e.apply(Command::RemoveCameraCut { frame: 4 }).unwrap();
    e.apply(Command::RemoveCameraKey { frame: 7, camera: 2 }).unwrap();
    assert_eq!(e.project, before, "refusals and no-ops change nothing");
    assert_eq!(e.undo_len(), depth, "and push no undo step");
    for _ in 0..tooncraft_doc::camera::MAX_CAMERAS - 2 {
        e.apply(Command::AddCamera { name: "More".into(), from: None }).unwrap();
    }
    assert!(e.apply(Command::AddCamera { name: "One too many".into(), from: None }).is_err());
}

#[test]
fn camera_and_opacity_keys_move_and_go_as_one_undo_step_each() {
    let mut e = Engine::new(Project::new("Graph", 100, 50, 24, 40).unwrap());
    for (frame, x) in [(0, 10.0), (10, 40.0), (20, 60.0)] {
        e.apply(Command::SetCameraKey { frame, x, y: 25.0, zoom: 1.0, angle: 0.0, camera: 0 }).unwrap();
    }
    let depth = e.undo_len();
    e.apply(Command::MoveCameraKeys { camera: 0, frames: vec![10, 20], by_frames: 2, value: Some(tooncraft_doc::CameraValue::X), by_value: -5.0 }).unwrap();
    assert_eq!(e.undo_len(), depth + 1);
    assert_eq!(e.undo_label(), Some("Move keys"));
    assert_eq!(e.project.camera.keys.iter().map(|k| (k.frame, k.x)).collect::<Vec<_>>(), [(0, 10.0), (12, 35.0), (22, 55.0)]);
    e.apply(Command::MoveCameraKeys { camera: 0, frames: vec![0], by_frames: 0, value: Some(tooncraft_doc::CameraValue::Zoom), by_value: -50.0 }).unwrap();
    assert_eq!(e.undo_label(), Some("Change key values"));
    assert!(e.project.camera.keys[0].zoom > 0.0, "the zoom is clamped: {}", e.project.camera.keys[0].zoom);
    e.apply(Command::RemoveCameraKeys { camera: 0, frames: vec![0, 12] }).unwrap();
    assert_eq!(e.project.camera.keys.len(), 1);
    e.undo().unwrap();
    assert_eq!(e.project.camera.keys.len(), 3);

    e.apply(Command::SetOpacityKey { layer: 0, frame: 0, opacity: 0.2 }).unwrap();
    e.apply(Command::SetOpacityKey { layer: 0, frame: 8, opacity: 0.9 }).unwrap();
    e.apply(Command::MoveOpacityKeys { layer: 0, frames: vec![8], by_frames: 4, by_value: 0.5 }).unwrap();
    let ok = |e: &Engine| e.project.layers[0].opacity_keys.iter().map(|k| (k.frame, k.opacity)).collect::<Vec<_>>();
    assert_eq!(ok(&e), [(0, 0.2), (12, 1.0)], "moved and clamped");
    e.apply(Command::RemoveOpacityKeys { layer: 0, frames: vec![0] }).unwrap();
    assert_eq!(ok(&e), [(12, 1.0)]);

    let before = e.project.clone();
    let depth = e.undo_len();
    for bad in [
        Command::MoveCameraKeys { camera: 0, frames: vec![12], by_frames: -12, value: None, by_value: 0.0 },
        Command::MoveCameraKeys { camera: 0, frames: vec![22], by_frames: 20, value: None, by_value: 0.0 },
        Command::MoveCameraKeys { camera: 0, frames: vec![5], by_frames: 1, value: None, by_value: 0.0 },
        Command::MoveCameraKeys { camera: 3, frames: vec![0], by_frames: 1, value: None, by_value: 0.0 },
        Command::MoveOpacityKeys { layer: 0, frames: vec![12], by_frames: -13, by_value: 0.0 },
        Command::MoveOpacityKeys { layer: 9, frames: vec![12], by_frames: 1, by_value: 0.0 },
        Command::RemoveOpacityKeys { layer: 0, frames: vec![3] },
    ] {
        assert!(e.apply(bad).is_err());
    }
    e.apply(Command::RemoveCameraKeys { camera: 0, frames: vec![7] }).unwrap();
    assert_eq!(e.project, before, "refusals change nothing");
    assert_eq!(e.undo_len(), depth, "and push no undo step");
}

fn blur(radius: f32) -> tooncraft_fx::EffectKind {
    tooncraft_fx::EffectKind::Blur { radius }
}

fn effect_keys(e: &Engine) -> Vec<(u32, f32)> {
    e.project.layers[0].effects[0].keys.iter().map(|k| (k.frame, crate::effect_params::param(&k.value, "radius").unwrap_or(-1.0))).collect()
}

#[test]
fn effect_keys_move_in_time_and_value_as_one_undo_step() {
    let mut e = Engine::new(Project::new("C", 64, 64, 24, 40).unwrap());
    e.apply(Command::AddEffect { layer: 0, effect: tooncraft_fx::Effect::new(blur(2.0)), index: None }).unwrap();
    e.apply(Command::SetEffectKey { layer: 0, index: 0, frame: 0, value: Some(blur(2.0)) }).unwrap();
    e.apply(Command::SetEffectKey { layer: 0, index: 0, frame: 10, value: Some(blur(8.0)) }).unwrap();
    let depth = e.undo_len();
    let cmd: Command =
        serde_json::from_str(r#"{"cmd":"move_effect_keys","layer":0,"index":0,"frames":[10],"by_frames":-2,"param":"radius","by_value":1.0}"#).unwrap();
    e.apply(cmd).unwrap();
    assert_eq!(effect_keys(&e), [(0, 2.0), (8, 9.0)]);
    assert_eq!(e.undo_len(), depth + 1);
    let before = e.project.clone();
    // refused whole: onto a key that stays, before the start, an unknown or non-number parameter
    for bad in [
        Command::MoveEffectKeys { layer: 0, index: 0, frames: vec![8], by_frames: -8, param: None, by_value: 0.0 },
        Command::MoveEffectKeys { layer: 0, index: 0, frames: vec![0], by_frames: -1, param: None, by_value: 0.0 },
        Command::MoveEffectKeys { layer: 0, index: 0, frames: vec![8], by_frames: 0, param: Some("nope".into()), by_value: 1.0 },
        Command::MoveEffectKeys { layer: 0, index: 0, frames: vec![3], by_frames: 1, param: None, by_value: 0.0 },
        Command::MoveEffectKeys { layer: 0, index: 4, frames: vec![8], by_frames: 1, param: None, by_value: 0.0 },
    ] {
        assert!(e.apply(bad.clone()).is_err(), "{bad:?}");
    }
    assert_eq!(e.project, before, "refusals change nothing");
    e.apply(Command::RemoveEffectKeys { layer: 0, index: 0, frames: vec![0, 8] }).unwrap();
    assert!(effect_keys(&e).is_empty());
    assert!(e.apply(Command::RemoveEffectKeys { layer: 0, index: 0, frames: vec![0] }).is_err(), "nothing to remove");
    e.undo().unwrap();
    e.undo().unwrap();
    assert_eq!(effect_keys(&e), [(0, 2.0), (10, 8.0)]);
}
