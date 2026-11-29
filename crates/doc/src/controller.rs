//! Master controllers: one keyed value (a slider, 0 to 1) that drives a whole rig between poses.
//!
//! A controller holds stops: a value and a pose (pegs and deformer points, from the pose library).
//! Setting the controller's value at a frame blends the two stops either side of it and keys
//! every peg and deformer they name at that frame, as one undo step (the controller *bakes*
//! ordinary keys, so the result is editable in the Curves panel and needs nothing at render
//! time). Changing or removing a stop keys every frame the controller has a value on again, and
//! taking a value off a frame takes the keys it made there too, so no stale keys are left.
//!
//! Between two of the controller's keys each peg and deformer eases from one baked key to the next
//! with its own ease; it does not pass through the stops between them. With two stops and linear
//! eases that is the same motion as easing the value; with more stops, set the value on the
//! frames where the motion should pass through a middle stop. A peg or deformer that only one
//! stop names keeps that stop's value across the whole slider.
//!
//! Bounded: [`MAX_CONTROLLERS`] per shot, [`MAX_STOPS`] stops, names cut, values clamped.

use serde::{Deserialize, Serialize};

use crate::pose::Pose;

/// Most controllers a shot keeps.
pub const MAX_CONTROLLERS: usize = 128;
/// Most stops on one controller.
pub const MAX_STOPS: usize = 16;
/// Longest controller name (characters).
pub const MAX_NAME: usize = 200;

/// One stop: at `at` (0…1) the rig takes `pose`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stop {
    pub at: f32,
    pub pose: Pose,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Controller {
    pub name: String,
    /// Sorted by `at`, at most one per value.
    #[serde(default)]
    pub stops: Vec<Stop>,
    /// The value set at each frame, sorted by frame (what the slider shows; the pegs carry the
    /// result).
    #[serde(default)]
    pub keys: Vec<(u32, f32)>,
}

fn clamp01(v: f32) -> f32 {
    if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 }
}

impl Controller {
    pub fn new(name: &str) -> Controller {
        Controller { name: name.to_owned(), stops: Vec::new(), keys: Vec::new() }.sanitized()
    }

    /// Hostile-input repair.
    pub fn sanitized(mut self) -> Controller {
        self.name = self.name.chars().filter(|c| !c.is_control()).take(MAX_NAME).collect::<String>().trim().to_owned();
        let mut stops: Vec<Stop> =
            std::mem::take(&mut self.stops).into_iter().take(MAX_STOPS).map(|s| Stop { at: clamp01(s.at), pose: s.pose.sanitized() }).collect();
        stops.sort_by(|a, b| a.at.total_cmp(&b.at));
        stops.dedup_by(|a, b| (a.at - b.at).abs() < 1e-4);
        self.stops = stops;
        let mut keys: Vec<(u32, f32)> = std::mem::take(&mut self.keys).into_iter().take(crate::deform::MAX_KEYS).map(|(f, v)| (f, clamp01(v))).collect();
        keys.sort_by_key(|k| k.0);
        keys.dedup_by_key(|k| k.0);
        self.keys = keys;
        self
    }

    /// Put a stop at `at` (replacing one already there). Refused when full.
    pub fn set_stop(&mut self, at: f32, pose: Pose) -> bool {
        let at = clamp01(at);
        if let Some(s) = self.stops.iter_mut().find(|s| (s.at - at).abs() < 1e-4) {
            s.pose = pose.sanitized();
            return true;
        }
        if self.stops.len() >= MAX_STOPS {
            return false;
        }
        let i = self.stops.partition_point(|s| s.at < at);
        self.stops.insert(i, Stop { at, pose: pose.sanitized() });
        true
    }

    /// The value at `frame`: held before the first key and after the last, linear between.
    pub fn value_at(&self, frame: u32) -> f32 {
        let Some(&(f0, v0)) = self.keys.first() else { return 0.0 };
        if frame <= f0 {
            return v0;
        }
        let i = self.keys.partition_point(|k| k.0 <= frame);
        match (i.checked_sub(1).and_then(|j| self.keys.get(j)), self.keys.get(i)) {
            (Some(&(fa, va)), Some(&(fb, vb))) => va + (vb - va) * (frame - fa) as f32 / fb.saturating_sub(fa).max(1) as f32,
            _ => self.keys.last().map(|k| k.1).unwrap_or(0.0),
        }
    }

    /// The pose at value `v`: the stops either side blended; `None` without stops.
    pub fn blend(&self, v: f32) -> Option<Pose> {
        let v = clamp01(v);
        let first = self.stops.first()?;
        let i = self.stops.partition_point(|s| s.at <= v);
        let (a, b) = match (i.checked_sub(1).and_then(|j| self.stops.get(j)), self.stops.get(i)) {
            (Some(a), Some(b)) => (a, b),
            (Some(a), None) => return Some(a.pose.clone()),
            _ => return Some(first.pose.clone()),
        };
        let t = ((v - a.at) / (b.at - a.at).max(1e-6)).clamp(0.0, 1.0);
        Some(a.pose.lerp(&b.pose, t))
    }

    /// Record value `v` at `frame` (replacing a key there).
    pub fn set_key(&mut self, frame: u32, v: f32) -> bool {
        let v = clamp01(v);
        match self.keys.binary_search_by_key(&frame, |k| k.0) {
            Ok(i) => {
                if let Some(k) = self.keys.get_mut(i) {
                    k.1 = v;
                }
            }
            Err(i) => {
                if self.keys.len() >= crate::deform::MAX_KEYS {
                    return false;
                }
                self.keys.insert(i, (frame, v));
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::peg::{PegId, PegKey};

    fn pose(x: f32, pts: f32) -> Pose {
        Pose {
            name: "p".into(),
            keys: vec![(PegId(1), PegKey { x, angle: x / 10.0, ..PegKey::rest(0) })],
            deformers: vec![crate::pose::DeformPose { layer: crate::LayerId(1), deformer: 1, points: vec![(pts, 0.0), (pts + 10.0, 0.0)] }],
        }
    }

    #[test]
    fn a_value_between_stops_blends_their_poses() {
        let mut c = Controller::new("  Smile ");
        assert_eq!(c.name, "Smile");
        assert!(c.blend(0.5).is_none(), "no stops");
        assert!(c.set_stop(0.0, pose(0.0, 0.0)) && c.set_stop(1.0, pose(100.0, 50.0)));
        let mid = c.blend(0.25).unwrap();
        assert!((mid.keys[0].1.x - 25.0).abs() < 1e-4 && (mid.keys[0].1.angle - 2.5).abs() < 1e-4);
        assert!((mid.deformers[0].points[1].0 - 22.5).abs() < 1e-4);
        assert_eq!(c.blend(2.0).unwrap().keys[0].1.x, 100.0, "clamped to the last stop");
        // a stop in the middle bends the path
        c.set_stop(0.5, pose(10.0, 0.0));
        assert!((c.blend(0.75).unwrap().keys[0].1.x - 55.0).abs() < 1e-4);
        assert!(c.set_stop(0.5, pose(20.0, 0.0)), "replaces the stop at the same value");
        assert_eq!(c.stops.len(), 3);
        // keys: held, linear between
        c.set_key(10, 1.0);
        c.set_key(0, 0.0);
        assert_eq!((c.value_at(0), c.value_at(5), c.value_at(40)), (0.0, 0.5, 1.0));
    }

    #[test]
    fn hostile_controllers_are_repaired_and_bounded() {
        let mut c = Controller {
            name: "\u{1b}x".repeat(400),
            stops: (0..40).map(|i| Stop { at: if i % 2 == 0 { f32::NAN } else { i as f32 }, pose: pose(f32::INFINITY, f32::NAN) }).collect(),
            keys: vec![(3, f32::NAN), (1, 7.0), (3, 0.5)],
        }
        .sanitized();
        assert_eq!(c.name.chars().count(), MAX_NAME);
        assert!(c.stops.len() <= 2, "NaN → 0, the rest clamp to 1, duplicates merged: {}", c.stops.len());
        assert!(c.stops.iter().all(|s| s.pose.keys[0].1.x.is_finite() && s.pose.deformers[0].points[0].0.is_finite()));
        assert_eq!(c.keys, vec![(1, 1.0), (3, 0.0)]);
        for i in 0..MAX_STOPS * 2 {
            c.set_stop(i as f32 / 100.0, pose(0.0, 0.0));
        }
        assert_eq!(c.stops.len(), MAX_STOPS);
        assert!(!c.set_stop(0.99, pose(0.0, 0.0)), "full");
    }
}
