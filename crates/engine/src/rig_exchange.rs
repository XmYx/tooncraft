//! Rig exchange with 3D animation apps: a skeleton (joints in a hierarchy with their world
//! placement on each frame, as glTF and FBX files hold them) becomes a peg rig, and a peg rig
//! becomes a skeleton to write back out.
//!
//! A skeleton is seen from one side ([`Plane`]): each joint is a peg pivoting at the joint's
//! projected position, turned by how much the joint's own axis turns in that view relative to its
//! parent, and moved by exactly what keeps the pivot on the joint, so stretchy or out-of-plane
//! motion still puts every joint where the 3D app had it. Going out, a peg's pivot and turn on each
//! frame become the joint's placement (1 unit is [`PIXELS_PER_UNIT`] canvas pixels, y up).
//!
//! The file formats themselves are read and written by `craft-mesh`; this module only knows the
//! neutral [`Skeleton`]. Everything is bounded: [`MAX_JOINTS`] joints, frames cut to the shot,
//! parent links that loop or point outside are cut.

use tooncraft_doc::peg::{self, MAX_PEG_DEPTH, PegId, PegKey};
use tooncraft_doc::{DocError, Ease, Project};

use crate::{EngineError, Result};

/// Most joints taken from one skeleton.
pub const MAX_JOINTS: usize = 256;
/// Canvas pixels per scene unit when a rig goes out (and when one comes in without fitting).
pub const PIXELS_PER_UNIT: f64 = 100.0;

/// A 4×4 matrix, column-major (as glTF and `craft-mesh` keep them).
pub type Mat4 = [f64; 16];

pub const IDENTITY: Mat4 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

#[derive(Clone, Debug, PartialEq)]
pub struct Joint {
    pub name: String,
    /// Index of the parent joint.
    pub parent: Option<usize>,
}

/// Joints and their world placement on each frame (`frames[0]` is the rest pose).
#[derive(Clone, Debug, PartialEq)]
pub struct Skeleton {
    pub joints: Vec<Joint>,
    /// `frames[f][j]`: joint `j`'s world matrix on frame `f`; every frame has one per joint.
    pub frames: Vec<Vec<Mat4>>,
}

/// Which way the skeleton is looked at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Plane {
    /// From the front (+z towards the viewer): x right, y up.
    #[default]
    Front,
    /// From the right side: −z right, y up.
    Side,
    /// From above: x right, z down the canvas.
    Top,
}

impl Plane {
    /// A scene point or direction seen in this view, in canvas directions (x right, y down).
    pub fn see(self, v: [f64; 3]) -> (f64, f64) {
        match self {
            Plane::Front => (v[0], -v[1]),
            Plane::Side => (-v[2], -v[1]),
            Plane::Top => (v[0], v[2]),
        }
    }
}

fn position(m: &Mat4) -> [f64; 3] {
    [m[12], m[13], m[14]]
}

fn x_axis(m: &Mat4) -> [f64; 3] {
    [m[0], m[1], m[2]]
}

fn y_axis(m: &Mat4) -> [f64; 3] {
    [m[4], m[5], m[6]]
}

fn finite(m: &Mat4) -> bool {
    m.iter().all(|v| v.is_finite() && v.abs() < 1.0e9)
}

impl Skeleton {
    /// Hostile-input repair: at most [`MAX_JOINTS`] joints and `max_frames` frames, frames with
    /// the wrong joint count or non-finite matrices dropped, parents that point outside or form a
    /// loop (or nest deeper than pegs can) cut. `None` when nothing usable is left.
    pub fn sanitized(mut self, max_frames: usize) -> Option<Skeleton> {
        self.joints.truncate(MAX_JOINTS);
        let n = self.joints.len();
        for j in &mut self.joints {
            j.name = j.name.chars().filter(|c| !c.is_control()).take(200).collect::<String>().trim().to_owned();
            if j.parent.is_some_and(|p| p >= n) {
                j.parent = None;
            }
        }
        for i in 0..n {
            // walk up: a loop or a chain deeper than pegs allow hangs this joint from nothing
            let mut at = self.joints.get(i).and_then(|j| j.parent);
            let mut steps = 0;
            while let Some(p) = at {
                steps += 1;
                if p == i || steps > MAX_PEG_DEPTH {
                    if let Some(j) = self.joints.get_mut(i) {
                        j.parent = None;
                    }
                    break;
                }
                at = self.joints.get(p).and_then(|j| j.parent);
            }
        }
        self.frames.retain(|f| f.len() == n && f.iter().all(finite));
        self.frames.truncate(max_frames.max(1));
        if n == 0 || self.frames.is_empty() {
            return None;
        }
        Some(self)
    }

    /// Joint indices, parents before children.
    fn order(&self) -> Vec<usize> {
        let depth = |mut i: usize| {
            let mut d = 0;
            while let Some(p) = self.joints.get(i).and_then(|j| j.parent) {
                d += 1;
                i = p;
                if d > MAX_PEG_DEPTH {
                    break;
                }
            }
            d
        };
        let mut v: Vec<usize> = (0..self.joints.len()).collect();
        v.sort_by_key(|i| (depth(*i), *i));
        v
    }
}

/// How a skeleton is placed on the canvas: `canvas = offset + scale · seen`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub scale: f64,
    pub offset: (f64, f64),
}

impl Placement {
    /// Fit the rest pose into 60 % of the canvas's shorter side, centred.
    pub fn fit(sk: &Skeleton, plane: Plane, size: (u32, u32)) -> Placement {
        let rest: Vec<(f64, f64)> = sk.frames.first().map(|f| f.iter().map(|m| plane.see(position(m))).collect()).unwrap_or_default();
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for (x, y) in &rest {
            x0 = x0.min(*x);
            y0 = y0.min(*y);
            x1 = x1.max(*x);
            y1 = y1.max(*y);
        }
        let (w, h) = (size.0 as f64, size.1 as f64);
        let span = (x1 - x0).max(y1 - y0);
        let scale = if span.is_finite() && span > 1e-9 { 0.6 * w.min(h) / span } else { PIXELS_PER_UNIT };
        let (cx, cy) = if x0 <= x1 { ((x0 + x1) / 2.0, (y0 + y1) / 2.0) } else { (0.0, 0.0) };
        Placement { scale, offset: (w / 2.0 - cx * scale, h / 2.0 - cy * scale) }
    }

    /// Scene units as they are ([`PIXELS_PER_UNIT`]), the scene origin at the canvas's top left:
    /// the inverse of [`skeleton_from_pegs`].
    pub fn exact() -> Placement {
        Placement { scale: PIXELS_PER_UNIT, offset: (0.0, 0.0) }
    }

    fn canvas(&self, plane: Plane, p: [f64; 3]) -> (f32, f32) {
        let (x, y) = plane.see(p);
        ((self.offset.0 + x * self.scale) as f32, (self.offset.1 + y * self.scale) as f32)
    }
}

/// The joint's turn in the view (degrees, clockwise on the canvas): its x axis, or its y axis
/// turned back a quarter when the x axis points straight at the viewer.
fn turn(plane: Plane, m: &Mat4) -> Option<f64> {
    let (x, y) = plane.see(x_axis(m));
    if x * x + y * y > 1e-12 {
        return Some(y.atan2(x).to_degrees());
    }
    let (x, y) = plane.see(y_axis(m));
    (x * x + y * y > 1e-12).then(|| y.atan2(x).to_degrees() - 90.0)
}

/// `a` moved by whole turns to lie within half a turn of `near` (no spins between keys).
fn unwrap(a: f64, near: f64) -> f64 {
    a - ((a - near) / 360.0).round() * 360.0
}

/// Add the skeleton to the shot's pegs, keyed from frame `start` on (one key per skeleton frame
/// that fits in the shot). Returns the new pegs, one per joint in joint order. Refused before
/// changing anything when the shot cannot take that many pegs.
pub fn pegs_from_skeleton(p: &mut Project, sk: &Skeleton, plane: Plane, place: Placement, start: u32) -> Result<Vec<PegId>> {
    if p.pegs.len() + sk.joints.len() > peg::MAX_PEGS {
        return Err(DocError::TooManyPegs.into());
    }
    let Some(rest) = sk.frames.first() else { return Err(EngineError::Import("the rig has no pose".into())) };
    let last = p.length().saturating_sub(1);
    let frames: Vec<(u32, &Vec<Mat4>)> =
        sk.frames.iter().enumerate().filter_map(|(i, f)| Some((start.checked_add(u32::try_from(i).ok()?).filter(|f| *f <= last)?, f))).collect();
    let mut ids: Vec<PegId> = Vec::with_capacity(sk.joints.len());
    for j in &sk.joints {
        let name = if j.name.is_empty() { format!("Joint {}", ids.len() + 1) } else { j.name.clone() };
        ids.push(p.add_peg(&name, None)?);
    }
    for (i, j) in sk.joints.iter().enumerate() {
        let (Some(id), Some(m)) = (ids.get(i), rest.get(i)) else { continue };
        if let Some(q) = p.peg_mut(*id) {
            q.pivot = place.canvas(plane, position(m));
        }
        if let Some(parent) = j.parent.and_then(|pi| ids.get(pi)) {
            p.set_peg_parent(*id, Some(*parent))?;
        }
    }
    // the turns: each joint's own turn since the rest pose, less its parent's
    let rest_turn: Vec<f64> = rest.iter().map(|m| turn(plane, m).unwrap_or(0.0)).collect();
    let mut previous: Vec<f64> = vec![0.0; sk.joints.len()];
    let order = sk.order();
    for (frame, mats) in &frames {
        let world: Vec<f64> = mats
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let r = rest_turn.get(i).copied().unwrap_or(0.0);
                turn(plane, m).map(|t| t - r).unwrap_or(0.0)
            })
            .collect();
        // parents first, so a child's move is measured through its parent's key on this frame
        for &i in &order {
            let (Some(id), Some(m), Some(j)) = (ids.get(i), mats.get(i), sk.joints.get(i)) else { continue };
            let parent_turn = j.parent.and_then(|q| world.get(q)).copied().unwrap_or(0.0);
            let angle = unwrap(world.get(i).copied().unwrap_or(0.0) - parent_turn, previous.get(i).copied().unwrap_or(0.0));
            if let Some(slot) = previous.get_mut(i) {
                *slot = angle;
            }
            let pivot = p.peg(*id).map(|q| q.pivot).unwrap_or((0.0, 0.0));
            let want = place.canvas(plane, position(m));
            // where the parent chain puts this peg's pivot without a move of its own
            let parent_chain = j.parent.and_then(|q| ids.get(q)).map(|q| peg::chain(&p.pegs, *q, *frame));
            let local = match parent_chain.and_then(|c| c.inverse()) {
                Some(inv) => inv.apply(want.0, want.1),
                None => want,
            };
            let key = PegKey { x: local.0 - pivot.0, y: local.1 - pivot.1, angle: angle as f32, ease: Ease::Linear, ..PegKey::rest(*frame) };
            if let Some(q) = p.peg_mut(*id) {
                q.set_key(key);
            }
        }
    }
    Ok(ids)
}

/// The rig under `root` as a skeleton over frames `from..=to` (cut to the shot), one joint per
/// peg (the root and every peg below it), placed as the pegs place their pivots, turned as their
/// chains turn, in scene units ([`PIXELS_PER_UNIT`], y up, on the z = 0 plane).
pub fn skeleton_from_pegs(p: &Project, root: PegId, from: u32, to: u32) -> Option<Skeleton> {
    p.peg(root)?;
    let ids = tooncraft_doc::pose::below(&p.pegs, root);
    let joints: Vec<Joint> = ids
        .iter()
        .map(|id| {
            let q = p.peg(*id);
            Joint {
                name: q.map(|q| q.name.clone()).unwrap_or_default(),
                parent: q.and_then(|q| q.parent).filter(|_| *id != root).and_then(|parent| ids.iter().position(|x| *x == parent)),
            }
        })
        .collect();
    let to = to.min(p.length().saturating_sub(1)).min(from.saturating_add(100_000));
    let frames = (from..=to)
        .map(|f| {
            ids.iter()
                .map(|id| {
                    let pivot = p.peg(*id).map(|q| q.pivot).unwrap_or((0.0, 0.0));
                    let t = peg::chain(&p.pegs, *id, f);
                    let (x, y) = t.apply(pivot.0, pivot.1);
                    // the chain's turn, as a turn about z with y up (canvas clockwise is z negative)
                    let a = -(t.c as f64).atan2(t.a as f64);
                    let (s, c) = a.sin_cos();
                    let mut m = IDENTITY;
                    m[0] = c;
                    m[1] = s;
                    m[4] = -s;
                    m[5] = c;
                    m[12] = x as f64 / PIXELS_PER_UNIT;
                    m[13] = -(y as f64) / PIXELS_PER_UNIT;
                    m
                })
                .collect()
        })
        .collect();
    Some(Skeleton { joints, frames })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A world matrix at `p`, turned `deg` about z (y up).
    fn at(p: [f64; 3], deg: f64) -> Mat4 {
        let (s, c) = deg.to_radians().sin_cos();
        let mut m = IDENTITY;
        m[0] = c;
        m[1] = s;
        m[4] = -s;
        m[5] = c;
        m[12] = p[0];
        m[13] = p[1];
        m[14] = p[2];
        m
    }

    /// An arm: shoulder at the origin, elbow one unit right, hand two units right; on frame 1 the
    /// forearm bends down 90° (y up: the hand goes to (1, -1)).
    fn arm() -> Skeleton {
        let joints = vec![
            Joint { name: "Shoulder".into(), parent: None },
            Joint { name: "Elbow".into(), parent: Some(0) },
            Joint { name: "Hand".into(), parent: Some(1) },
        ];
        let rest = vec![at([0.0, 0.0, 0.0], 0.0), at([1.0, 0.0, 0.0], 0.0), at([2.0, 0.0, 0.0], 0.0)];
        let bent = vec![at([0.0, 0.0, 0.0], 0.0), at([1.0, 0.0, 0.0], -90.0), at([1.0, -1.0, 0.0], -90.0)];
        Skeleton { joints, frames: vec![rest, bent] }
    }

    fn close(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).abs() < 0.05 && (a.1 - b.1).abs() < 0.05
    }

    #[test]
    fn a_skeleton_becomes_pegs_that_put_every_joint_where_the_3d_app_had_it() {
        let mut p = Project::new("R", 400, 300, 24, 10).unwrap();
        let sk = arm().sanitized(10).unwrap();
        let ids = pegs_from_skeleton(&mut p, &sk, Plane::Front, Placement::exact(), 0).unwrap();
        assert_eq!(ids.len(), 3);
        assert_eq!(p.peg(ids[2]).unwrap().parent, Some(ids[1]));
        assert_eq!(p.peg(ids[1]).unwrap().name, "Elbow");
        let pin = |p: &Project, i: usize, f| peg::pivot_on_canvas(&p.pegs, ids[i], f).unwrap();
        assert!(close(pin(&p, 2, 0), (200.0, 0.0)), "rest: hand two units right");
        // frame 1: the hand hangs one unit below the elbow; the canvas is y down
        assert!(close(pin(&p, 2, 1), (100.0, 100.0)), "{:?}", pin(&p, 2, 1));
        assert!((p.peg(ids[1]).unwrap().at(1).angle - 90.0).abs() < 0.01, "a clockwise quarter turn on the canvas");
        assert!(p.peg(ids[2]).unwrap().at(1).angle.abs() < 0.01, "the hand turns with the elbow, not on its own");
        // a drawing hanging from the elbow turns with it
        let t = peg::chain(&p.pegs, ids[1], 1);
        assert!(close(t.apply(150.0, 0.0), (100.0, 50.0)));
    }

    #[test]
    fn pegs_go_out_as_a_skeleton_and_come_back_the_same() {
        let mut p = Project::new("R", 400, 300, 24, 10).unwrap();
        let sk = arm().sanitized(10).unwrap();
        let ids = pegs_from_skeleton(&mut p, &sk, Plane::Front, Placement::exact(), 0).unwrap();
        let out = skeleton_from_pegs(&p, ids[0], 0, 1).unwrap();
        assert_eq!(out.joints, sk.joints);
        for (a, b) in out.frames.iter().flatten().zip(sk.frames.iter().flatten()) {
            for k in [0, 1, 4, 5, 12, 13] {
                assert!((a[k] - b[k]).abs() < 1e-3, "{k}: {} vs {}", a[k], b[k]);
            }
        }
        let mut q = Project::new("Q", 400, 300, 24, 10).unwrap();
        let again = pegs_from_skeleton(&mut q, &out, Plane::Front, Placement::exact(), 0).unwrap();
        for f in 0..2 {
            for i in 0..3 {
                let (a, b) = (peg::pivot_on_canvas(&p.pegs, ids[i], f).unwrap(), peg::pivot_on_canvas(&q.pegs, again[i], f).unwrap());
                assert!(close(a, b), "frame {f} joint {i}: {a:?} vs {b:?}");
            }
        }
    }

    #[test]
    fn a_fitted_rig_sits_in_the_middle_and_other_views_work() {
        let mut p = Project::new("R", 400, 300, 24, 10).unwrap();
        let sk = arm().sanitized(10).unwrap();
        let place = Placement::fit(&sk, Plane::Front, (400, 300));
        assert!((place.scale - 90.0).abs() < 1e-6, "two units across 60 % of 300 px");
        let ids = pegs_from_skeleton(&mut p, &sk, Plane::Front, place, 3).unwrap();
        assert!(close(peg::pivot_on_canvas(&p.pegs, ids[1], 3).unwrap(), (200.0, 150.0)), "the elbow is in the middle");
        assert!(p.peg(ids[0]).unwrap().keys.iter().all(|k| k.frame >= 3), "keyed from the start frame on");
        // from the side the arm along x is a dot; from above it reads along x again
        let side = Placement::fit(&sk, Plane::Side, (400, 300));
        assert_eq!(side.scale, PIXELS_PER_UNIT, "nothing to fit");
        assert_eq!(Plane::Top.see([1.0, 5.0, 2.0]), (1.0, 2.0));
    }

    #[test]
    fn hostile_skeletons_are_bounded_and_repaired() {
        let mut sk = arm();
        sk.joints[0].parent = Some(2); // 0 → 2 → 1 → 0: a loop
        sk.joints[2].name = "\u{7}x".repeat(500);
        sk.frames.push(vec![IDENTITY; 2]); // wrong joint count
        let mut nan = sk.frames[0].clone();
        nan[1][12] = f64::NAN;
        sk.frames.push(nan);
        let s = sk.sanitized(10).unwrap();
        assert_eq!(s.frames.len(), 2, "bad frames dropped");
        assert!(s.joints.iter().any(|j| j.parent.is_none()), "the loop is cut");
        assert_eq!(s.joints[2].name.chars().count(), 200);
        let mut out = arm();
        out.joints[1].parent = Some(99);
        assert_eq!(out.sanitized(10).unwrap().joints[1].parent, None, "a parent outside is cut");
        // a long animation is cut to the shot
        let mut long = arm();
        long.frames = vec![long.frames[0].clone(); 5000];
        assert_eq!(long.sanitized(24).unwrap().frames.len(), 24);
        assert!(Skeleton { joints: Vec::new(), frames: Vec::new() }.sanitized(10).is_none());
        // too many joints for the shot: refused before anything is added
        let mut p = Project::new("R", 100, 100, 24, 10).unwrap();
        for i in 0..peg::MAX_PEGS - 1 {
            p.add_peg(&format!("P{i}"), None).unwrap();
        }
        let before = p.pegs.clone();
        assert!(pegs_from_skeleton(&mut p, &arm().sanitized(10).unwrap(), Plane::Front, Placement::exact(), 0).is_err());
        assert_eq!(p.pegs, before);
        assert!((unwrap(350.0, -5.0) - -10.0).abs() < 1e-9);
    }
}
