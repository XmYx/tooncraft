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
//! neutral [`Skeleton`]. glTF and GLB bring their skins and animation; FBX brings its node
//! hierarchy in the rest pose only (the shared FBX reader reads no skins or animation stacks).
//! Going out, pivots and turns are written; peg scale and skew are not. Everything is bounded: [`MAX_JOINTS`] joints, frames cut to the shot,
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

/// Largest rig file read (bytes).
pub const MAX_FILE: u64 = 256 << 20;
/// Most frames sampled from a file's animation.
pub const MAX_SAMPLED_FRAMES: usize = 10_000;

/// A channel's value at `time` (seconds): held before the first key and after the last, linear
/// (normalised for rotations) or stepped between keys; a cubic spline uses its keys' values.
fn sample(c: &craft_mesh::Channel, width: usize, time: f32) -> Option<Vec<f64>> {
    let per_key = if c.interpolation == craft_mesh::Interpolation::CubicSpline { 3 * width } else { width };
    let at = |k: usize| -> Option<Vec<f64>> {
        let start = k * per_key + if per_key == 3 * width { width } else { 0 };
        Some(c.values.get(start..start + width)?.iter().map(|v| *v as f64).collect())
    };
    let n = c.times.len();
    let first = *c.times.first()?;
    if time <= first || n == 1 {
        return at(0);
    }
    let i = c.times.partition_point(|t| *t <= time);
    if i >= n {
        return at(n - 1);
    }
    let before = i.checked_sub(1)?;
    let (a, b) = (at(before)?, at(i)?);
    if c.interpolation == craft_mesh::Interpolation::Step {
        return Some(a);
    }
    let (ta, tb) = (*c.times.get(before)?, *c.times.get(i)?);
    let t = if tb > ta { ((time - ta) / (tb - ta)) as f64 } else { 0.0 };
    let mut v: Vec<f64> = a.iter().zip(&b).map(|(x, y)| x + (y - x) * t).collect();
    if width == 4 {
        // the shorter way round, then back to unit length
        let dot: f64 = a.iter().zip(&b).map(|(x, y)| x * y).sum();
        if dot < 0.0 {
            v = a.iter().zip(&b).map(|(x, y)| x + (-y - x) * t).collect();
        }
        let len = v.iter().map(|x| x * x).sum::<f64>().sqrt();
        if len > 1e-12 {
            v.iter_mut().for_each(|x| *x /= len);
        }
    }
    Some(v)
}

/// Most node-frame steps (local placements plus their channel keys) one import may take.
pub const MAX_SAMPLE_WORK: u64 = 50_000_000;
/// Most joint placements (joints × frames) one import may keep.
pub const MAX_PLACEMENTS: usize = 1_000_000;
/// Deepest node hierarchy taken in.
pub const MAX_DEPTH: usize = 64;

/// Whether a channel can be sampled: it names a node that is there, its key times are finite and
/// never go back, and it has exactly the values its keys need, all finite.
fn usable(c: &craft_mesh::Channel, nodes: usize) -> bool {
    let width = match c.path {
        craft_mesh::ChannelPath::Rotation => 4,
        _ => 3,
    };
    let per_key = width * if c.interpolation == craft_mesh::Interpolation::CubicSpline { 3 } else { 1 };
    c.node < nodes
        && !c.times.is_empty()
        && c.times.iter().all(|t| t.is_finite())
        && c.times.windows(2).all(|w| w[0] <= w[1])
        && c.values.len() == c.times.len().saturating_mul(per_key)
        && c.values.iter().all(|v| v.is_finite())
}

/// A scene's skeleton: the joints of its first skin, or every node when it has none; each
/// joint's parent is its nearest ancestor that is a joint; world placements sampled at `fps`
/// over the scene's first animation (or the rest pose alone), at most `max_frames` frames.
///
/// Hostile input is bounded before any work: channels that cannot be sampled are left out,
/// a hierarchy deeper than [`MAX_DEPTH`] or a loop is refused, and the sampling work and the
/// placements kept are checked against [`MAX_SAMPLE_WORK`] and [`MAX_PLACEMENTS`] first. Each
/// frame computes every node's local placement once and composes them parents first.
pub fn skeleton_from_scene(scene: &craft_mesh::Scene, fps: f64, max_frames: usize) -> std::result::Result<Skeleton, String> {
    let n = scene.nodes.len();
    let mut parent: Vec<Option<usize>> = vec![None; n];
    for (i, node) in scene.nodes.iter().enumerate() {
        for c in &node.children {
            if let Some(p) = parent.get_mut(*c)
                && p.is_none()
                && *c != i
            {
                *p = Some(i);
            }
        }
    }
    // depth of every node, refusing loops and hierarchies deeper than pegs can follow
    let mut depth: Vec<usize> = vec![0; n];
    for (i, d) in depth.iter_mut().enumerate() {
        let mut at = parent.get(i).copied().flatten();
        let mut steps = 0;
        while let Some(p) = at {
            steps += 1;
            if steps > MAX_DEPTH || p == i {
                return Err(format!("the node hierarchy is deeper than {MAX_DEPTH} or loops"));
            }
            at = parent.get(p).copied().flatten();
        }
        *d = steps;
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|i| depth.get(*i).copied().unwrap_or(0));
    let joints: Vec<usize> = match scene.skins.first() {
        Some(s) if !s.joints.is_empty() => s.joints.iter().copied().filter(|j| *j < n).take(MAX_JOINTS).collect(),
        _ => (0..n.min(MAX_JOINTS)).collect(),
    };
    if joints.is_empty() {
        return Err("it holds no joints".into());
    }
    // the first animation's usable channels, by node
    let mut by_node: Vec<Vec<&craft_mesh::Channel>> = vec![Vec::new(); n];
    let mut keys = 0u64;
    if let Some(a) = scene.animations.first() {
        for c in a.channels.iter().filter(|c| usable(c, n)) {
            keys = keys.saturating_add(c.times.len() as u64);
            if let Some(v) = by_node.get_mut(c.node) {
                v.push(c);
            }
        }
    }
    let length = by_node.iter().flatten().filter_map(|c| c.times.last().copied()).fold(0.0f32, f32::max);
    let fps = if fps.is_finite() && fps > 0.0 { fps } else { 24.0 };
    let count = ((length as f64 * fps).floor().min(MAX_SAMPLED_FRAMES as f64) as usize + 1).clamp(1, max_frames.clamp(1, MAX_SAMPLED_FRAMES));
    // budgets, before anything is sampled or kept
    let work = (count as u64).saturating_mul((n as u64).saturating_add(keys.min(u64::MAX / 2)));
    if work > MAX_SAMPLE_WORK {
        return Err(format!("its animation is too much to sample ({count} frames of {n} nodes)"));
    }
    if count.saturating_mul(joints.len()) > MAX_PLACEMENTS {
        return Err(format!("{count} frames of {} joints is more than can be kept", joints.len()));
    }
    let local = |node: usize, time: f32| -> Mat4 {
        let Some(nd) = scene.nodes.get(node) else { return IDENTITY };
        let Some(mut trs) = nd.trs else { return nd.transform };
        for c in by_node.get(node).into_iter().flatten() {
            match c.path {
                craft_mesh::ChannelPath::Translation => {
                    if let Some(v) = sample(c, 3, time) {
                        trs.translation = [v[0], v[1], v[2]];
                    }
                }
                craft_mesh::ChannelPath::Rotation => {
                    if let Some(v) = sample(c, 4, time) {
                        trs.rotation = [v[0], v[1], v[2], v[3]];
                    }
                }
                craft_mesh::ChannelPath::Scale => {
                    if let Some(v) = sample(c, 3, time) {
                        trs.scale = [v[0], v[1], v[2]];
                    }
                }
            }
        }
        trs.matrix()
    };
    let joint_parent = |node: usize| -> Option<usize> {
        let mut at = parent.get(node).copied().flatten();
        while let Some(p) = at {
            if let Some(k) = joints.iter().position(|j| *j == p) {
                return Some(k);
            }
            at = parent.get(p).copied().flatten();
        }
        None
    };
    let list: Vec<Joint> =
        joints.iter().map(|j| Joint { name: scene.nodes.get(*j).map(|nd| nd.name.clone()).unwrap_or_default(), parent: joint_parent(*j) }).collect();
    let mut frames: Vec<Vec<Mat4>> = Vec::with_capacity(count);
    let mut world: Vec<Mat4> = vec![IDENTITY; n];
    for f in 0..count {
        let time = (f as f64 / fps) as f32;
        for &i in &order {
            let l = local(i, time);
            let w = match parent.get(i).copied().flatten().and_then(|p| world.get(p)) {
                Some(pw) => craft_mesh::mat_mul(pw, &l),
                None => l,
            };
            if let Some(slot) = world.get_mut(i) {
                *slot = w;
            }
        }
        let placed: Vec<Mat4> = joints.iter().map(|j| world.get(*j).copied().unwrap_or(IDENTITY)).collect();
        // a frame that cannot be placed would shift every frame after it: refuse instead
        if !placed.iter().all(finite) {
            return Err(format!("frame {} of its animation does not give finite placements", f + 1));
        }
        frames.push(placed);
    }
    Skeleton { joints: list, frames }.sanitized(max_frames).ok_or_else(|| "it holds no joints".into())
}

/// Read a glTF (`.gltf` with embedded buffers, `.glb`) or FBX file's skeleton (see
/// [`skeleton_from_scene`]); the size is capped before reading and nothing outside the file is
/// opened.
pub fn read_skeleton(path: &std::path::Path, fps: f64, max_frames: usize) -> Result<Skeleton> {
    let shown = path.display().to_string();
    let len = std::fs::metadata(path).map_err(|e| EngineError::Import(format!("{shown}: {e}")))?.len();
    if len > MAX_FILE {
        return Err(EngineError::Import(format!("{shown} is larger than {} MB", MAX_FILE >> 20)));
    }
    let bytes = std::fs::read(path).map_err(|e| EngineError::Import(format!("{shown}: {e}")))?;
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let limits = craft_mesh::Limits::default();
    let scene = match ext.as_str() {
        "fbx" => craft_mesh::fbx::read(&bytes, &limits, &mut craft_mesh::no_external),
        _ => craft_mesh::gltf::read(&bytes, &limits, &mut craft_mesh::no_external),
    }
    .map_err(|e| EngineError::Import(format!("{shown}: {e}")))?;
    skeleton_from_scene(&scene, fps, max_frames).map_err(|why| EngineError::Import(format!("{shown}: {why}")))
}

/// A skeleton's rest pose (its first frame) as a GLB of nodes in a hierarchy, one per joint,
/// each placed relative to its parent. Animation is not written: the shared GLB writer does not
/// write animations yet.
pub fn skeleton_glb(sk: &Skeleton) -> Result<Vec<u8>> {
    let rest = sk.frames.first().ok_or_else(|| EngineError::Import("the rig has no pose".into()))?;
    let inverse = |m: &Mat4| -> Option<Mat4> {
        // rigid placements: the inverse is the transposed turn and the turned-back move
        let r = |c: usize, rr: usize| m[c * 4 + rr];
        let mut out = IDENTITY;
        for c in 0..3 {
            for rr in 0..3 {
                out[c * 4 + rr] = r(rr, c);
            }
        }
        let t = [m[12], m[13], m[14]];
        for rr in 0..3 {
            out[12 + rr] = -(0..3).map(|c| out[c * 4 + rr] * t[c]).sum::<f64>();
        }
        out.iter().all(|v| v.is_finite()).then_some(out)
    };
    let mut nodes: Vec<craft_mesh::Node> = Vec::with_capacity(sk.joints.len());
    for (i, j) in sk.joints.iter().enumerate() {
        let world = rest.get(i).copied().unwrap_or(IDENTITY);
        let transform = match j.parent.and_then(|p| rest.get(p)).and_then(inverse) {
            Some(inv) => craft_mesh::mat_mul(&inv, &world),
            None => world,
        };
        nodes.push(craft_mesh::Node {
            name: j.name.clone(),
            transform,
            trs: None,
            camera: None,
            light: None,
            mesh: None,
            skin: None,
            children: sk.joints.iter().enumerate().filter(|(_, c)| c.parent == Some(i)).map(|(k, _)| k).collect(),
            morph_weights: Vec::new(),
            extensions: Default::default(),
            extras: None,
        });
    }
    let roots = sk.joints.iter().enumerate().filter(|(_, j)| j.parent.is_none()).map(|(k, _)| k).collect();
    let scene = craft_mesh::Scene { nodes, roots, ..Default::default() };
    craft_mesh::gltf::write_glb(&scene, &craft_mesh::Limits::default()).map_err(|e| EngineError::Import(e.to_string()))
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

    /// A scene like a 3D app's: a hip root with a thigh and a shin below it (the shin under the
    /// thigh), the thigh swinging forward a quarter turn about z over one second.
    fn leg_scene() -> craft_mesh::Scene {
        use craft_mesh::{Animation, Channel, ChannelPath, Interpolation, Node, Trs};
        let node = |name: &str, t: [f64; 3], children: Vec<usize>| Node {
            name: name.into(),
            transform: Trs { translation: t, rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3] }.matrix(),
            trs: Some(Trs { translation: t, rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3] }),
            camera: None,
            light: None,
            mesh: None,
            skin: None,
            children,
            morph_weights: Vec::new(),
            extensions: Default::default(),
            extras: None,
        };
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let swing = Channel {
            node: 1,
            path: ChannelPath::Rotation,
            interpolation: Interpolation::Linear,
            times: vec![0.0, 1.0],
            values: vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, h, h],
        };
        craft_mesh::Scene {
            nodes: vec![node("Hip", [0.0, 2.0, 0.0], vec![1]), node("Thigh", [0.0, 0.0, 0.0], vec![2]), node("Shin", [0.0, -1.0, 0.0], vec![])],
            roots: vec![0],
            animations: vec![Animation { name: "Kick".into(), channels: vec![swing] }],
            ..Default::default()
        }
    }

    #[test]
    fn a_3d_scene_becomes_a_skeleton_sampled_at_the_frame_rate() {
        let sk = skeleton_from_scene(&leg_scene(), 4.0, 100).unwrap();
        assert_eq!(sk.joints.iter().map(|j| (j.name.as_str(), j.parent)).collect::<Vec<_>>(), [("Hip", None), ("Thigh", Some(0)), ("Shin", Some(1))]);
        assert_eq!(sk.frames.len(), 5, "one second at 4 frames a second, both ends");
        // the shin hangs one unit below the hip at rest, and swings out to the side by the end
        let shin = |f: usize| (sk.frames[f][2][12], sk.frames[f][2][13]);
        assert!((shin(0).0 - 0.0).abs() < 1e-6 && (shin(0).1 - 1.0).abs() < 1e-6, "{:?}", shin(0));
        assert!((shin(4).0 - 1.0).abs() < 1e-5 && (shin(4).1 - 2.0).abs() < 1e-5, "{:?}", shin(4));
        // half way: an eighth of a turn (normalised quaternion blend)
        let s2 = shin(2);
        assert!((s2.0 - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-3 && (s2.1 - (2.0 - std::f64::consts::FRAC_1_SQRT_2)).abs() < 1e-3, "{s2:?}");
        // capped to the shot
        assert_eq!(skeleton_from_scene(&leg_scene(), 4.0, 2).unwrap().frames.len(), 2);
        assert!(skeleton_from_scene(&craft_mesh::Scene::default(), 24.0, 10).is_err());
    }

    #[test]
    fn a_rig_goes_out_as_glb_and_comes_back_as_pegs_in_the_same_place() {
        let dir = std::env::temp_dir().join(format!("tooncraft-rigx-{}", std::process::id()));
        struct Gone(std::path::PathBuf);
        impl Drop for Gone {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _gone = Gone(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = Project::new("R", 400, 300, 24, 10).unwrap();
        let ids = pegs_from_skeleton(&mut p, &arm().sanitized(10).unwrap(), Plane::Front, Placement::exact(), 0).unwrap();
        let glb = skeleton_glb(&skeleton_from_pegs(&p, ids[0], 1, 1).unwrap()).unwrap();
        let file = dir.join("arm.glb");
        std::fs::write(&file, &glb).unwrap();
        let back = read_skeleton(&file, 24.0, 10).unwrap();
        assert_eq!(back.joints.iter().map(|j| j.name.as_str()).collect::<Vec<_>>(), ["Shoulder", "Elbow", "Hand"]);
        let mut q = Project::new("Q", 400, 300, 24, 10).unwrap();
        let again = pegs_from_skeleton(&mut q, &back, Plane::Front, Placement::exact(), 0).unwrap();
        for i in 0..3 {
            let (a, b) = (peg::pivot_on_canvas(&p.pegs, ids[i], 1).unwrap(), peg::pivot_on_canvas(&q.pegs, again[i], 0).unwrap());
            assert!(close(a, b), "joint {i}: {a:?} vs {b:?}");
        }
        // a file that is not a rig is refused
        let junk = dir.join("junk.glb");
        std::fs::write(&junk, b"glTF but not really").unwrap();
        assert!(read_skeleton(&junk, 24.0, 10).is_err());
        assert!(read_skeleton(&dir.join("missing.fbx"), 24.0, 10).is_err());
    }
}

#[cfg(test)]
mod command_tests {
    use crate::{Command, Engine};
    use tooncraft_doc::Project;

    #[test]
    fn importing_a_rig_is_one_undo_step_and_a_bad_file_changes_nothing() {
        let dir = std::env::temp_dir().join(format!("tooncraft-rigx-cmd-{}", std::process::id()));
        struct Gone(std::path::PathBuf);
        impl Drop for Gone {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _gone = Gone(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let mut a = Engine::new(Project::new("A", 400, 300, 24, 10).unwrap());
        a.apply(Command::AddPeg { name: "Root".into(), parent: None }).unwrap();
        a.apply(Command::AddPeg { name: "Arm".into(), parent: Some(a.project.pegs[0].id) }).unwrap();
        let file = dir.join("rig.glb").to_string_lossy().into_owned();
        let depth = a.undo_len();
        a.apply(Command::ExportRig { peg: a.project.pegs[0].id, path: file.clone(), frame: 0 }).unwrap();
        assert_eq!(a.undo_len(), depth, "writing a file is not an undo step");
        let mut b = Engine::new(Project::new("B", 400, 300, 24, 10).unwrap());
        b.apply(Command::ImportRig { path: file, plane: Default::default(), frame: 2 }).unwrap();
        assert_eq!((b.project.pegs.len(), b.undo_label()), (2, Some("Import rig")));
        assert_eq!(b.project.pegs[1].parent, Some(b.project.pegs[0].id));
        b.undo().unwrap();
        assert!(b.project.pegs.is_empty());
        let junk = dir.join("junk.fbx");
        std::fs::write(&junk, b"not an fbx").unwrap();
        let depth = b.undo_len();
        assert!(b.apply(Command::ImportRig { path: junk.to_string_lossy().into_owned(), plane: Default::default(), frame: 0 }).is_err());
        assert!(b.apply(Command::ImportRig { path: "x.glb".into(), plane: Default::default(), frame: 99 }).is_err(), "past the end");
        assert_eq!((b.undo_len(), b.project.pegs.len()), (depth, 0));
    }

    #[test]
    fn hostile_scenes_are_bounded_before_any_work() {
        // a NaN first key time, keys that go back and a short value list: those channels are left out
        let mut sc = super::tests_support::leg();
        let good = sc.animations[0].channels[0].clone();
        let mut nan = good.clone();
        nan.times = vec![f32::NAN, 1.0];
        let mut back = good.clone();
        back.times = vec![1.0, 0.0];
        let mut short = good.clone();
        short.values.pop();
        sc.animations[0].channels = vec![nan, back, short];
        let sk = super::skeleton_from_scene(&sc, 24.0, 100).unwrap();
        assert_eq!(sk.frames.len(), 1, "no usable channel: the rest pose alone");
        // a hierarchy deeper than pegs follow is refused
        let deep = craft_mesh::Scene {
            nodes: (0..80).map(|i| craft_mesh::Node { children: if i < 79 { vec![i + 1] } else { vec![] }, ..super::tests_support::node("n") }).collect(),
            roots: vec![0],
            ..Default::default()
        };
        assert!(super::skeleton_from_scene(&deep, 24.0, 10).unwrap_err().contains("deeper"));
        // ten thousand channels on a long clip: over the budget, refused before sampling
        let mut heavy = super::tests_support::leg();
        let mut long = good.clone();
        long.times = vec![0.0, 1000.0];
        heavy.animations[0].channels = vec![long; 10_000];
        assert!(super::skeleton_from_scene(&heavy, 24.0, super::MAX_SAMPLED_FRAMES).is_err());
        // a placement that is not finite is refused, not dropped (it would shift the timing)
        let mut bad = super::tests_support::leg();
        bad.nodes[2].trs = None;
        bad.nodes[2].transform[12] = f64::INFINITY;
        assert!(super::skeleton_from_scene(&bad, 24.0, 10).is_err());
    }
}

#[cfg(test)]
mod tests_support {
    pub fn node(name: &str) -> craft_mesh::Node {
        craft_mesh::Node {
            name: name.into(),
            transform: super::IDENTITY,
            trs: None,
            camera: None,
            light: None,
            mesh: None,
            skin: None,
            children: vec![],
            morph_weights: Vec::new(),
            extensions: Default::default(),
            extras: None,
        }
    }

    /// The leg scene of the tests: a hip, a thigh swinging a quarter turn over a second, a shin.
    pub fn leg() -> craft_mesh::Scene {
        use craft_mesh::{Animation, Channel, ChannelPath, Interpolation, Trs};
        let at = |name: &str, t: [f64; 3], children: Vec<usize>| {
            let trs = Trs { translation: t, rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3] };
            craft_mesh::Node { transform: trs.matrix(), trs: Some(trs), children, ..node(name) }
        };
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let swing = Channel {
            node: 1,
            path: ChannelPath::Rotation,
            interpolation: Interpolation::Linear,
            times: vec![0.0, 1.0],
            values: vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, h, h],
        };
        craft_mesh::Scene {
            nodes: vec![at("Hip", [0.0, 2.0, 0.0], vec![1]), at("Thigh", [0.0, 0.0, 0.0], vec![2]), at("Shin", [0.0, -1.0, 0.0], vec![])],
            roots: vec![0],
            animations: vec![Animation { name: "Kick".into(), channels: vec![swing] }],
            ..Default::default()
        }
    }
}
