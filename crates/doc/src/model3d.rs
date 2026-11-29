//! 3D reference models on layers: an imported mesh or the built-in posable figure, placed in the
//! layered scene (canvas position, depth, turn, size) with keys over the shot, and drawn by a
//! small CPU rasterizer with a depth buffer through any [`View3d`]: the camera that films the
//! frame, the flat rest camera for the canvas, or the Space look's free view. A figure's joints
//! are posed with pose keys. Everything here is bounded: meshes are capped at
//! [`MAX_MODEL_TRIANGLES`], pictures at [`MAX_MODEL_PIXELS`].
//!
//! The rasterizer is the ToonCraft side of a seam: craft-libs' `craft-raster3d` (RFC-0032, not
//! merged) is the shared CPU renderer this can move onto once it lands.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tooncraft_raster::RgbaImage;

use crate::camera::{MAX_DEPTH, MIN_DEPTH, NEAR, View3d};

/// Most triangles in one model (meshes are kept in the shot's `project.json`, which has a size
/// limit of its own).
pub const MAX_MODEL_TRIANGLES: usize = 100_000;
/// Most triangles of all the models in one shot together.
pub const MAX_SHOT_MODEL_TRIANGLES: usize = 250_000;
/// Most vertices in one model.
pub const MAX_MODEL_VERTICES: usize = 300_000;
/// Most pixels one model picture may have.
pub const MAX_MODEL_PIXELS: u64 = 4096 * 4096;
/// Most pixel tests one model picture may take, as a multiple of its area (triangles' boxes
/// added up): what is left of a model past it is not drawn.
pub const MODEL_FILL_BUDGET: u64 = 32;
/// Most placement or pose keys on one model layer.
pub const MAX_MODEL_KEYS: usize = 10_000;
/// Smallest and largest model size on the drawing plane (canvas pixels).
pub const MIN_MODEL_SIZE: f32 = 1.0;
pub const MAX_MODEL_SIZE: f32 = 100_000.0;

/// A triangle mesh in model space: x right, y down, z away from the viewer, centred on the
/// origin and scaled so its largest extent is 1 (see [`Mesh3d::normalised`]).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mesh3d {
    pub positions: Vec<[f32; 3]>,
    pub triangles: Vec<[u32; 3]>,
    /// Base colour of each triangle (straight sRGB); the same length as `triangles`.
    pub colours: Vec<[u8; 3]>,
}

const GREY: [u8; 3] = [200, 200, 200];

impl Mesh3d {
    /// Hostile-input repair: non-finite positions become the origin, triangles that name a
    /// missing vertex go, counts are capped, and every triangle gets a colour.
    pub fn sanitized(mut self) -> Self {
        self.positions.truncate(MAX_MODEL_VERTICES);
        for p in &mut self.positions {
            if !p.iter().all(|v| v.is_finite()) {
                *p = [0.0; 3];
            }
        }
        let n = self.positions.len() as u32;
        let mut tris = Vec::with_capacity(self.triangles.len().min(MAX_MODEL_TRIANGLES));
        let mut cols = Vec::with_capacity(tris.capacity());
        for (i, t) in self.triangles.iter().enumerate() {
            if tris.len() >= MAX_MODEL_TRIANGLES {
                break;
            }
            if t.iter().all(|v| *v < n) {
                tris.push(*t);
                cols.push(self.colours.get(i).copied().unwrap_or(GREY));
            }
        }
        self.triangles = tris;
        self.colours = cols;
        self
    }

    /// Centred on the middle of its bounds and scaled so the largest extent is 1.
    pub fn normalised(mut self) -> Self {
        let Some((lo, hi)) = bounds(&self.positions) else { return self };
        let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
        let size = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(hi[2] - lo[2]);
        let k = if size > 1e-12 && size.is_finite() { 1.0 / size } else { 1.0 };
        for p in &mut self.positions {
            *p = [(p[0] - c[0]) * k, (p[1] - c[1]) * k, (p[2] - c[2]) * k];
        }
        self
    }
}

fn bounds(points: &[[f32; 3]]) -> Option<([f32; 3], [f32; 3])> {
    let first = *points.first()?;
    let (mut lo, mut hi) = (first, first);
    for p in points {
        for i in 0..3 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    Some((lo, hi))
}

/// What a model layer shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelSource {
    /// The built-in posable figure.
    Figure,
    /// An imported mesh.
    Mesh(Arc<Mesh3d>),
}

/// How a model is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelLook {
    /// Lit in its colours, with outlines.
    #[default]
    Shaded,
    /// Paper-white with its outlines only: a guide to draw over.
    Lines,
    /// One flat colour (the model's tint): a silhouette.
    Silhouette,
}

/// Where the model is at a frame: its centre at canvas `x`, `y` on a card at `depth`, turned by
/// `pan` (about the vertical), `tilt` (about the horizontal) and `roll` (degrees), and `size`
/// canvas pixels across its largest extent (at depth 0; farther cards scale like layers do).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelKey {
    pub frame: u32,
    pub x: f32,
    pub y: f32,
    #[serde(default)]
    pub depth: f32,
    #[serde(default)]
    pub pan: f32,
    #[serde(default)]
    pub tilt: f32,
    #[serde(default)]
    pub roll: f32,
    pub size: f32,
}

impl ModelKey {
    pub fn sanitized(self, w: u32, h: u32) -> Self {
        let f = |v: f32, lo: f32, hi: f32, d: f32| if v.is_finite() { v.clamp(lo, hi) } else { d };
        Self {
            frame: self.frame,
            x: f(self.x, -(w as f32) * 4.0, w as f32 * 5.0, w as f32 / 2.0),
            y: f(self.y, -(h as f32) * 4.0, h as f32 * 5.0, h as f32 / 2.0),
            depth: f(self.depth, MIN_DEPTH, MAX_DEPTH, 0.0),
            pan: f(self.pan, -3600.0, 3600.0, 0.0),
            tilt: f(self.tilt, -3600.0, 3600.0, 0.0),
            roll: f(self.roll, -3600.0, 3600.0, 0.0),
            size: f(self.size, MIN_MODEL_SIZE, MAX_MODEL_SIZE, h as f32 / 2.0),
        }
    }
}

/// A figure joint. Each joint turns the part of the body below it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Joint {
    Hips,
    Waist,
    Chest,
    Neck,
    Head,
    LeftShoulder,
    LeftElbow,
    LeftWrist,
    RightShoulder,
    RightElbow,
    RightWrist,
    LeftHip,
    LeftKnee,
    LeftAnkle,
    RightHip,
    RightKnee,
    RightAnkle,
}

/// Rest-pose layout of a figure joint: its parent (an index into [`BONES`], always earlier), its
/// place relative to the parent (figure units, about 1 tall, y down), and the limb that hangs
/// from it (offset to the limb's far end, and its radius). The figure faces the viewer (its feet
/// point towards −z), so its right side is on the left of the picture (−x).
struct Bone {
    joint: Joint,
    parent: Option<usize>,
    at: [f32; 3],
    end: [f32; 3],
    radius: f32,
}

const BONES: [Bone; 17] = {
    use Joint::*;
    [
        Bone { joint: Hips, parent: None, at: [0.0, 0.02, 0.0], end: [0.0, -0.08, 0.0], radius: 0.075 },
        Bone { joint: Waist, parent: Some(0), at: [0.0, -0.08, 0.0], end: [0.0, -0.1, 0.0], radius: 0.07 },
        Bone { joint: Chest, parent: Some(1), at: [0.0, -0.1, 0.0], end: [0.0, -0.12, 0.0], radius: 0.09 },
        Bone { joint: Neck, parent: Some(2), at: [0.0, -0.13, 0.0], end: [0.0, -0.05, 0.0], radius: 0.03 },
        Bone { joint: Head, parent: Some(3), at: [0.0, -0.05, 0.0], end: [0.0, -0.1, 0.0], radius: 0.065 },
        Bone { joint: LeftShoulder, parent: Some(2), at: [0.11, -0.11, 0.0], end: [0.0, 0.15, 0.0], radius: 0.03 },
        Bone { joint: LeftElbow, parent: Some(5), at: [0.0, 0.15, 0.0], end: [0.0, 0.14, 0.0], radius: 0.026 },
        Bone { joint: LeftWrist, parent: Some(6), at: [0.0, 0.14, 0.0], end: [0.0, 0.07, 0.0], radius: 0.025 },
        Bone { joint: RightShoulder, parent: Some(2), at: [-0.11, -0.11, 0.0], end: [0.0, 0.15, 0.0], radius: 0.03 },
        Bone { joint: RightElbow, parent: Some(8), at: [0.0, 0.15, 0.0], end: [0.0, 0.14, 0.0], radius: 0.026 },
        Bone { joint: RightWrist, parent: Some(9), at: [0.0, 0.14, 0.0], end: [0.0, 0.07, 0.0], radius: 0.025 },
        Bone { joint: LeftHip, parent: Some(0), at: [0.06, 0.03, 0.0], end: [0.0, 0.22, 0.0], radius: 0.045 },
        Bone { joint: LeftKnee, parent: Some(11), at: [0.0, 0.22, 0.0], end: [0.0, 0.21, 0.0], radius: 0.035 },
        Bone { joint: LeftAnkle, parent: Some(12), at: [0.0, 0.21, 0.0], end: [0.0, 0.02, -0.07], radius: 0.025 },
        Bone { joint: RightHip, parent: Some(0), at: [-0.06, 0.03, 0.0], end: [0.0, 0.22, 0.0], radius: 0.045 },
        Bone { joint: RightKnee, parent: Some(14), at: [0.0, 0.22, 0.0], end: [0.0, 0.21, 0.0], radius: 0.035 },
        Bone { joint: RightAnkle, parent: Some(15), at: [0.0, 0.21, 0.0], end: [0.0, 0.02, -0.07], radius: 0.025 },
    ]
};

impl Joint {
    /// Every joint, parents before children.
    pub const ALL: [Joint; 17] = {
        let mut out = [Joint::Hips; 17];
        let mut i = 0;
        while i < 17 {
            out[i] = BONES[i].joint;
            i += 1;
        }
        out
    };

    /// The command-file name (`left_elbow`).
    pub fn id(self) -> &'static str {
        use Joint::*;
        match self {
            Hips => "hips",
            Waist => "waist",
            Chest => "chest",
            Neck => "neck",
            Head => "head",
            LeftShoulder => "left_shoulder",
            LeftElbow => "left_elbow",
            LeftWrist => "left_wrist",
            RightShoulder => "right_shoulder",
            RightElbow => "right_elbow",
            RightWrist => "right_wrist",
            LeftHip => "left_hip",
            LeftKnee => "left_knee",
            LeftAnkle => "left_ankle",
            RightHip => "right_hip",
            RightKnee => "right_knee",
            RightAnkle => "right_ankle",
        }
    }
}

/// A joint's turn (degrees): `bend` about the side-to-side axis, `twist` about the limb, `swing`
/// about the front-to-back axis.
pub type JointTurn = [f32; 3];

/// A figure's pose at a frame: the joints it turns (the others rest).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PoseKey {
    pub frame: u32,
    pub joints: BTreeMap<Joint, JointTurn>,
}

impl PoseKey {
    pub fn sanitized(mut self) -> Self {
        for t in self.joints.values_mut() {
            for v in t.iter_mut() {
                *v = if v.is_finite() { v.clamp(-720.0, 720.0) } else { 0.0 };
            }
        }
        self
    }
}

/// A model on a layer: what it shows, how, and its keys.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelLayer {
    pub source: ModelSource,
    #[serde(default)]
    pub look: ModelLook,
    /// Placement keys, sorted by frame, eased between keys; at least one.
    pub keys: Vec<ModelKey>,
    /// A figure's pose keys, sorted by frame, eased between keys.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub poses: Vec<PoseKey>,
    /// Colour of the figure, and of a silhouette (straight sRGB).
    #[serde(default = "default_tint")]
    pub tint: [u8; 3],
}

fn default_tint() -> [u8; 3] {
    [214, 196, 170]
}

fn ease(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// The keys around `frame` in `keys` (sorted by `frame_of`) and how far between them, eased:
/// one key twice and 0 outside the keyed range.
fn around<K>(keys: &[K], frame: u32, frame_of: impl Fn(&K) -> u32) -> Option<(&K, &K, f32)> {
    let first = keys.first()?;
    if frame <= frame_of(first) {
        return Some((first, first, 0.0));
    }
    let i = keys.partition_point(|k| frame_of(k) <= frame);
    match (keys.get(i.wrapping_sub(1)), keys.get(i)) {
        (Some(a), Some(b)) => {
            let (fa, fb) = (frame_of(a), frame_of(b));
            Some((a, b, ease((frame - fa) as f32 / (fb - fa).max(1) as f32)))
        }
        _ => keys.last().map(|k| (k, k, 0.0)),
    }
}

impl ModelLayer {
    /// A model with one placement key at frame 0: centred on a `w`×`h` canvas, 0.6 of its height.
    pub fn new(source: ModelSource, w: u32, h: u32) -> Self {
        let key = ModelKey { frame: 0, x: w as f32 / 2.0, y: h as f32 / 2.0, depth: 0.0, pan: 0.0, tilt: 0.0, roll: 0.0, size: h as f32 * 0.6 };
        Self { source, look: ModelLook::default(), keys: vec![key.sanitized(w, h)], poses: Vec::new(), tint: default_tint() }
    }

    pub fn sanitized(mut self, w: u32, h: u32) -> Self {
        if let ModelSource::Mesh(m) = &self.source {
            let clean = Mesh3d::clone(m).sanitized();
            if clean != **m {
                self.source = ModelSource::Mesh(Arc::new(clean));
            }
        }
        self.keys = self.keys.into_iter().map(|k| k.sanitized(w, h)).collect();
        self.keys.sort_by_key(|k| k.frame);
        self.keys.dedup_by_key(|k| k.frame);
        self.keys.truncate(MAX_MODEL_KEYS);
        if self.keys.is_empty() {
            self.keys = ModelLayer::new(ModelSource::Figure, w, h).keys;
        }
        self.poses = self.poses.into_iter().map(PoseKey::sanitized).collect();
        self.poses.sort_by_key(|k| k.frame);
        self.poses.dedup_by_key(|k| k.frame);
        self.poses.truncate(MAX_MODEL_KEYS);
        self
    }

    /// The placement at `frame`, eased between keys (the size in log space).
    pub fn key_at(&self, frame: u32) -> ModelKey {
        let Some((a, b, t)) = around(&self.keys, frame, |k| k.frame) else {
            return ModelKey { frame, x: 0.0, y: 0.0, depth: 0.0, pan: 0.0, tilt: 0.0, roll: 0.0, size: 100.0 };
        };
        let l = |x: f32, y: f32| x + (y - x) * t;
        let size = (a.size.max(1e-3).ln() + (b.size.max(1e-3).ln() - a.size.max(1e-3).ln()) * t).exp();
        ModelKey {
            frame,
            x: l(a.x, b.x),
            y: l(a.y, b.y),
            depth: l(a.depth, b.depth),
            pan: l(a.pan, b.pan),
            tilt: l(a.tilt, b.tilt),
            roll: l(a.roll, b.roll),
            size,
        }
    }

    /// The pose at `frame`: each turned joint, eased between pose keys (a joint missing from a
    /// key rests there).
    pub fn pose_at(&self, frame: u32) -> BTreeMap<Joint, JointTurn> {
        let Some((a, b, t)) = around(&self.poses, frame, |k| k.frame) else { return BTreeMap::new() };
        let mut out = BTreeMap::new();
        for j in Joint::ALL {
            let (x, y) = (a.joints.get(&j).copied().unwrap_or_default(), b.joints.get(&j).copied().unwrap_or_default());
            let v = [x[0] + (y[0] - x[0]) * t, x[1] + (y[1] - x[1]) * t, x[2] + (y[2] - x[2]) * t];
            if v != [0.0; 3] {
                out.insert(j, v);
            }
        }
        out
    }

    /// Add or replace the placement key at its frame.
    pub fn set_key(&mut self, key: ModelKey) {
        match self.keys.binary_search_by_key(&key.frame, |k| k.frame) {
            Ok(i) => self.keys[i] = key,
            Err(i) if self.keys.len() < MAX_MODEL_KEYS => self.keys.insert(i, key),
            Err(_) => {}
        }
    }

    /// Remove the placement key at `frame`; the last key stays.
    pub fn remove_key(&mut self, frame: u32) -> bool {
        match self.keys.binary_search_by_key(&frame, |k| k.frame) {
            Ok(i) if self.keys.len() > 1 => {
                self.keys.remove(i);
                true
            }
            _ => false,
        }
    }

    /// Set one joint's turn in the pose key at `frame` (made from the pose there if missing).
    pub fn set_joint(&mut self, frame: u32, joint: Joint, turn: JointTurn) {
        let i = match self.poses.binary_search_by_key(&frame, |k| k.frame) {
            Ok(i) => i,
            Err(i) => {
                if self.poses.len() >= MAX_MODEL_KEYS {
                    return;
                }
                let joints = self.pose_at(frame);
                self.poses.insert(i, PoseKey { frame, joints });
                i
            }
        };
        if let Some(k) = self.poses.get_mut(i) {
            k.joints.insert(joint, turn);
            *k = std::mem::take(k).sanitized();
        }
    }

    /// Remove the pose key at `frame`.
    pub fn remove_pose(&mut self, frame: u32) -> bool {
        match self.poses.binary_search_by_key(&frame, |k| k.frame) {
            Ok(i) => {
                self.poses.remove(i);
                true
            }
            Err(_) => false,
        }
    }

    /// The model's triangles at `frame` in model space; a figure is built in its pose.
    pub fn mesh_at(&self, frame: u32) -> Cow<'_, Mesh3d> {
        match &self.source {
            ModelSource::Mesh(m) => Cow::Borrowed(m.as_ref()),
            ModelSource::Figure => Cow::Owned(figure(&self.pose_at(frame), self.tint)),
        }
    }

    /// The map from model space to world space at `frame` (see [`View3d`]: canvas pixels, z in
    /// pixels away from the drawing plane).
    pub fn placement(&self, frame: u32, view: &View3d) -> impl Fn([f32; 3]) -> [f64; 3] + use<> {
        let k = self.key_at(frame);
        let centre = view.card_point(k.x, k.y, k.depth);
        let scale = k.size as f64 * (1.0 + k.depth.clamp(MIN_DEPTH, MAX_DEPTH) as f64);
        let axes = crate::camera::turn_axes(k.pan, k.tilt, k.roll);
        move |p: [f32; 3]| {
            let (x, y, z) = (p[0] as f64 * scale, p[1] as f64 * scale, p[2] as f64 * scale);
            [0, 1, 2].map(|i| centre[i] + axes[0][i] * x + axes[1][i] * y + axes[2][i] * z)
        }
    }

    /// Where the figure's joints are at `frame` in world space (for handles); none for a mesh.
    pub fn joint_points(&self, frame: u32, view: &View3d) -> Vec<(Joint, [f64; 3])> {
        if !matches!(self.source, ModelSource::Figure) {
            return Vec::new();
        }
        let place = self.placement(frame, view);
        let frames = skeleton(&self.pose_at(frame));
        Joint::ALL.iter().zip(frames.iter()).map(|(j, f)| (*j, place(f.origin))).collect()
    }
}

// ── the figure ──

type Mat3 = [[f32; 3]; 3];
const ID3: Mat3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

#[derive(Clone, Copy)]
struct Frame3 {
    origin: [f32; 3],
    rot: Mat3,
}

fn mul3(a: &Mat3, b: &Mat3) -> Mat3 {
    let mut o = [[0.0; 3]; 3];
    for r in 0..3 {
        for c in 0..3 {
            o[r][c] = (0..3).map(|k| a[r][k] * b[k][c]).sum();
        }
    }
    o
}

fn apply3(m: &Mat3, v: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|r| m[r][0] * v[0] + m[r][1] * v[1] + m[r][2] * v[2])
}

fn add3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// Rotation for a joint turn: bend (about x), then twist (about y), then swing (about z).
fn turn_matrix(t: JointTurn) -> Mat3 {
    let (sx, cx) = t[0].to_radians().sin_cos();
    let (sy, cy) = t[1].to_radians().sin_cos();
    let (sz, cz) = t[2].to_radians().sin_cos();
    let rx = [[1.0, 0.0, 0.0], [0.0, cx, -sx], [0.0, sx, cx]];
    let ry = [[cy, 0.0, sy], [0.0, 1.0, 0.0], [-sy, 0.0, cy]];
    let rz = [[cz, -sz, 0.0], [sz, cz, 0.0], [0.0, 0.0, 1.0]];
    mul3(&mul3(&rz, &ry), &rx)
}

/// Each joint's frame in figure space, in [`Joint::ALL`] order (parents come first).
fn skeleton(pose: &BTreeMap<Joint, JointTurn>) -> [Frame3; 17] {
    let mut frames = [Frame3 { origin: [0.0; 3], rot: ID3 }; 17];
    for (i, b) in BONES.iter().enumerate() {
        let local = pose.get(&b.joint).map(|t| turn_matrix(*t)).unwrap_or(ID3);
        let parent = b.parent.and_then(|p| frames.get(p).copied());
        let f = match parent {
            None => Frame3 { origin: b.at, rot: local },
            Some(pf) => Frame3 { origin: add3(pf.origin, apply3(&pf.rot, b.at)), rot: mul3(&pf.rot, &local) },
        };
        if let Some(slot) = frames.get_mut(i) {
            *slot = f;
        }
    }
    frames
}

/// The built-in figure in a pose: each limb a tube with round joints, about 1 tall.
pub fn figure(pose: &BTreeMap<Joint, JointTurn>, tint: [u8; 3]) -> Mesh3d {
    let frames = skeleton(pose);
    let mut m = Mesh3d::default();
    for (b, f) in BONES.iter().zip(frames.iter()) {
        let to = add3(f.origin, apply3(&f.rot, b.end));
        if b.joint == Joint::Head {
            // a head is a ball, a little forward of the neck line
            let mid = [(f.origin[0] + to[0]) / 2.0, (f.origin[1] + to[1]) / 2.0, (f.origin[2] + to[2]) / 2.0];
            ball(&mut m, mid, b.radius, tint);
        } else {
            tube(&mut m, f.origin, to, b.radius, tint);
        }
        ball(&mut m, f.origin, b.radius * 1.05, tint);
    }
    m
}

const SIDES: usize = 10;

fn tube(m: &mut Mesh3d, a: [f32; 3], b: [f32; 3], r: f32, c: [u8; 3]) {
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if len.is_nan() || len <= 1e-6 {
        return;
    }
    let n = [d[0] / len, d[1] / len, d[2] / len];
    let helper = if n[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] };
    let u = norm(cross(n, helper));
    let v = cross(n, u);
    let base = m.positions.len() as u32;
    for end in [a, b] {
        for s in 0..SIDES {
            let t = s as f32 / SIDES as f32 * std::f32::consts::TAU;
            let (st, ct) = t.sin_cos();
            m.positions.push([0, 1, 2].map(|i| end[i] + (u[i] * ct + v[i] * st) * r));
        }
    }
    let n = SIDES as u32;
    for s in 0..n {
        let s2 = (s + 1) % n;
        m.triangles.push([base + s, base + s2, base + n + s]);
        m.triangles.push([base + s2, base + n + s2, base + n + s]);
        m.colours.push(c);
        m.colours.push(c);
    }
    // round off the far end
    ball(m, b, r, c);
}

fn ball(m: &mut Mesh3d, at: [f32; 3], r: f32, c: [u8; 3]) {
    const RINGS: u32 = 6;
    let n = SIDES as u32;
    let base = m.positions.len() as u32;
    for i in 0..=RINGS {
        let phi = i as f32 / RINGS as f32 * std::f32::consts::PI;
        let (sp, cp) = phi.sin_cos();
        for s in 0..SIDES {
            let t = s as f32 / SIDES as f32 * std::f32::consts::TAU;
            let (st, ct) = t.sin_cos();
            m.positions.push([at[0] + r * sp * ct, at[1] + r * cp, at[2] + r * sp * st]);
        }
    }
    for i in 0..RINGS {
        for s in 0..n {
            let s2 = (s + 1) % n;
            let (p, q) = (base + i * n, base + (i + 1) * n);
            m.triangles.push([p + s, q + s, p + s2]);
            m.triangles.push([p + s2, q + s, q + s2]);
            m.colours.push(c);
            m.colours.push(c);
        }
    }
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn norm(a: [f32; 3]) -> [f32; 3] {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    if l > 1e-12 { [a[0] / l, a[1] / l, a[2] / l] } else { [0.0, 0.0, 1.0] }
}

// ── the rasterizer ──

/// Draw `model` at `frame` through `view` onto a transparent `w`×`h` picture (premultiplied,
/// opaque where the model is): triangles that reach behind the near plane are left out, a depth
/// buffer keeps the nearest surface, and the look decides the shading. Outlines go where the
/// depth jumps or the shape ends.
pub fn render_model(model: &ModelLayer, frame: u32, view: &View3d, (w, h): (u32, u32)) -> RgbaImage {
    render_model_counted(model, frame, view, (w, h)).0
}

/// [`render_model`], with the pixel tests it took (at most [`MODEL_FILL_BUDGET`] times the
/// picture's area, so a hostile mesh of huge triangles cannot stall a render).
pub fn render_model_counted(model: &ModelLayer, frame: u32, view: &View3d, (w, h): (u32, u32)) -> (RgbaImage, u64) {
    if w == 0 || h == 0 || w as u64 * h as u64 > MAX_MODEL_PIXELS {
        return (RgbaImage::transparent(w.min(1), h.min(1)), 0);
    }
    let mut budget = MODEL_FILL_BUDGET.saturating_mul(w as u64 * h as u64);
    let mut spent = 0u64;
    let mesh = model.mesh_at(frame);
    let place = model.placement(frame, view);
    let (wu, hu) = (w as usize, h as usize);
    let mut depth = vec![f32::INFINITY; wu * hu];
    let mut colour = vec![[0u8; 3]; wu * hu];
    // camera space (x, y in pixels, z in depth units), then the screen
    let cam: Vec<[f64; 3]> = mesh.positions.iter().map(|p| view.to_camera(place(*p))).collect();
    let screen: Vec<Option<(f32, f32, f32)>> = cam
        .iter()
        .map(|q| {
            if q[2].is_nan() || q[2] < NEAR {
                return None;
            }
            let s = view.focal / (q[2] * view.unit);
            let (x, y) = (view.centre.0 + q[0] * s, view.centre.1 + q[1] * s);
            (x.is_finite() && y.is_finite() && x.abs() < 1e7 && y.abs() < 1e7).then_some((x as f32, y as f32, q[2] as f32))
        })
        .collect();
    // light from the upper left, a little in front
    let light = norm([-0.45, -0.6, -0.65]);
    for (t, c) in mesh.triangles.iter().zip(mesh.colours.iter()) {
        let get = |i: u32| screen.get(i as usize).copied().flatten();
        let (Some(a), Some(b), Some(cc)) = (get(t[0]), get(t[1]), get(t[2])) else { continue };
        let px = match model.look {
            ModelLook::Lines => [250, 250, 248],
            ModelLook::Silhouette => model.tint,
            ModelLook::Shaded => {
                // the face normal in camera space, turned towards the eye (meshes wind either way)
                let p = |i: u32| cam.get(i as usize).map(|q| [q[0] as f32, q[1] as f32, (q[2] * view.unit) as f32]).unwrap_or_default();
                let (pa, pb, pc) = (p(t[0]), p(t[1]), p(t[2]));
                let mut n = norm(cross([pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]], [pc[0] - pa[0], pc[1] - pa[1], pc[2] - pa[2]]));
                if n[0] * pa[0] + n[1] * pa[1] + n[2] * pa[2] > 0.0 {
                    n = [-n[0], -n[1], -n[2]];
                }
                let lit = (n[0] * light[0] + n[1] * light[1] + n[2] * light[2]).max(0.0);
                let shade = 0.42 + 0.58 * lit;
                c.map(|v| (v as f32 * shade).round().clamp(0.0, 255.0) as u8)
            }
        };
        let cost = fill_triangle([a, b, cc], (wu, hu), &mut depth, &mut colour, px, budget);
        spent += cost;
        budget = budget.saturating_sub(cost);
        if budget == 0 {
            break;
        }
    }
    let mut out = RgbaImage::transparent(w, h);
    let ink = [40u8, 36, 34, 255];
    // an outline where a neighbour is empty or much farther away
    let edge = |i: usize, j: usize| -> bool {
        let (a, b) = (depth[i], depth[j]);
        if !b.is_finite() {
            return true;
        }
        (b - a) / a.max(1e-3) > 0.04
    };
    for y in 0..hu {
        for x in 0..wu {
            let i = y * wu + x;
            if !depth[i].is_finite() {
                continue;
            }
            let line = model.look != ModelLook::Silhouette
                && ((x + 1 < wu && edge(i, i + 1)) || (y + 1 < hu && edge(i, i + wu)) || (x > 0 && edge(i, i - 1)) || (y > 0 && edge(i, i - wu)));
            let c = colour[i];
            out.set_pixel(x as u32, y as u32, if line { ink } else { [c[0], c[1], c[2], 255] });
        }
    }
    (out, spent)
}

/// Fill one screen triangle (x, y in pixels, z the distance) into the depth and colour buffers.
/// Returns the pixels it tested; a triangle whose box is larger than `budget` is not drawn and
/// costs the whole budget.
fn fill_triangle(t: [(f32, f32, f32); 3], (w, h): (usize, usize), depth: &mut [f32], colour: &mut [[u8; 3]], px: [u8; 3], budget: u64) -> u64 {
    let [a, b, c] = t;
    let area = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    if area.is_nan() || area.abs() <= 1e-6 {
        return 0;
    }
    let x0 = a.0.min(b.0).min(c.0).floor().max(0.0) as usize;
    let y0 = a.1.min(b.1).min(c.1).floor().max(0.0) as usize;
    let x1 = (a.0.max(b.0).max(c.0).ceil().max(0.0) as usize).min(w);
    let y1 = (a.1.max(b.1).max(c.1).ceil().max(0.0) as usize).min(h);
    let cost = (x1.saturating_sub(x0) as u64) * (y1.saturating_sub(y0) as u64);
    if cost > budget {
        return budget;
    }
    // 1 / z interpolates linearly on the screen
    let (ia, ib, ic) = (1.0 / a.2, 1.0 / b.2, 1.0 / c.2);
    for y in y0..y1 {
        let py = y as f32 + 0.5;
        for x in x0..x1 {
            let px_ = x as f32 + 0.5;
            let w0 = ((b.0 - px_) * (c.1 - py) - (b.1 - py) * (c.0 - px_)) / area;
            let w1 = ((c.0 - px_) * (a.1 - py) - (c.1 - py) * (a.0 - px_)) / area;
            let w2 = 1.0 - w0 - w1;
            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                continue;
            }
            let inv = w0 * ia + w1 * ib + w2 * ic;
            if inv.is_nan() || inv <= 0.0 {
                continue;
            }
            let z = 1.0 / inv;
            let i = y * w + x;
            if let (Some(d), Some(cc)) = (depth.get_mut(i), colour.get_mut(i))
                && z < *d
            {
                *d = z;
                *cc = px;
            }
        }
    }
    cost
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Camera;

    fn rest(w: u32, h: u32) -> View3d {
        Camera::default().view3d(0, w, h)
    }

    fn ink(img: &RgbaImage) -> usize {
        img.data.chunks(4).filter(|p| p[3] > 0).count()
    }

    fn centroid(img: &RgbaImage) -> (f32, f32) {
        let (mut sx, mut sy, mut n) = (0.0f32, 0.0f32, 0.0f32);
        for y in 0..img.height {
            for x in 0..img.width {
                if img.pixel(x, y)[3] > 0 {
                    sx += x as f32;
                    sy += y as f32;
                    n += 1.0;
                }
            }
        }
        (sx / n.max(1.0), sy / n.max(1.0))
    }

    #[test]
    fn the_figure_stands_where_it_is_placed_and_fills_its_size() {
        let m = ModelLayer::new(ModelSource::Figure, 200, 200);
        let img = render_model(&m, 0, &rest(200, 200), (200, 200));
        assert!(ink(&img) > 1000, "{}", ink(&img));
        let (cx, cy) = centroid(&img);
        assert!((cx - 100.0).abs() < 6.0 && (cy - 100.0).abs() < 25.0, "{cx},{cy}");
        // about 0.6 of the height tall: the rows with paint
        let rows = (0..200).filter(|y| (0..200).any(|x| img.pixel(x, *y)[3] > 0)).count();
        assert!((90..=140).contains(&rows), "{rows} rows");
        // moved right and nearer it moves and grows
        let mut moved = m.clone();
        moved.set_key(ModelKey { frame: 0, x: 140.0, depth: -0.3, ..m.keys[0] });
        let img2 = render_model(&moved, 0, &rest(200, 200), (200, 200));
        assert!(centroid(&img2).0 > cx + 25.0);
        assert!(ink(&img2) > ink(&img));
    }

    #[test]
    fn a_pose_moves_the_arm() {
        let mut m = ModelLayer::new(ModelSource::Figure, 200, 200);
        let before = m.joint_points(0, &rest(200, 200));
        m.set_joint(0, Joint::RightShoulder, [0.0, 0.0, -90.0]);
        let after = m.joint_points(0, &rest(200, 200));
        let wrist = |pts: &[(Joint, [f64; 3])]| pts.iter().find(|(j, _)| *j == Joint::RightWrist).map(|(_, p)| *p).unwrap_or_default();
        let (a, b) = (wrist(&before), wrist(&after));
        assert!((b[1] - a[1]).abs() > 20.0 || (b[0] - a[0]).abs() > 20.0, "{a:?} {b:?}");
        // the shoulder itself stays put
        let sh = |pts: &[(Joint, [f64; 3])]| pts.iter().find(|(j, _)| *j == Joint::RightShoulder).map(|(_, p)| *p).unwrap_or_default();
        assert!((sh(&before)[0] - sh(&after)[0]).abs() < 1e-6);
        // poses ease between keys, a missing joint rests
        m.set_joint(10, Joint::RightShoulder, [0.0, 0.0, 0.0]);
        let mid = m.pose_at(5);
        assert!((mid[&Joint::RightShoulder][2] + 45.0).abs() < 1e-3);
        assert!(m.remove_pose(10) && !m.remove_pose(10));
    }

    #[test]
    fn looks_shade_outline_and_fill() {
        let mut m = ModelLayer::new(ModelSource::Figure, 120, 120);
        let colours = |img: &RgbaImage| {
            let mut c: Vec<[u8; 4]> = img.data.chunks(4).filter(|p| p[3] > 0).map(|p| [p[0], p[1], p[2], p[3]]).collect();
            c.sort();
            c.dedup();
            c.len()
        };
        let shaded = render_model(&m, 0, &rest(120, 120), (120, 120));
        assert!(colours(&shaded) > 5, "lit faces vary");
        m.look = ModelLook::Silhouette;
        let flat = render_model(&m, 0, &rest(120, 120), (120, 120));
        assert_eq!(colours(&flat), 1);
        m.look = ModelLook::Lines;
        let lines = render_model(&m, 0, &rest(120, 120), (120, 120));
        assert_eq!(colours(&lines), 2, "paper white and ink");
    }

    #[test]
    fn a_turned_camera_sees_the_model_from_the_side() {
        let mesh = Mesh3d {
            positions: vec![[-0.5, -0.5, 0.0], [0.5, -0.5, 0.0], [0.5, 0.5, 0.0], [-0.5, 0.5, 0.0]],
            triangles: vec![[0, 1, 2], [0, 2, 3]],
            colours: vec![[255, 0, 0]; 2],
        };
        let m = ModelLayer::new(ModelSource::Mesh(Arc::new(mesh)), 200, 200);
        let front = render_model(&m, 0, &rest(200, 200), (200, 200));
        let mut cam = Camera::default();
        cam.set_turn(crate::TurnKey { frame: 0, pan: 60.0, tilt: 0.0, fov: crate::camera::DEFAULT_FOV });
        let side = render_model(&m, 0, &cam.view3d(0, 200, 200), (200, 200));
        assert!(ink(&front) > 5000);
        assert!(ink(&side) < ink(&front), "a flat square seen at an angle is narrower");
    }

    #[test]
    fn hostile_meshes_and_keys_are_repaired() {
        let bad = Mesh3d {
            positions: vec![[f32::NAN, 0.0, 0.0], [1.0, f32::INFINITY, 0.0], [0.0, 1.0, 0.0]],
            triangles: vec![[0, 1, 2], [0, 1, 99], [5, 5, 5]],
            colours: vec![],
        }
        .sanitized();
        assert_eq!(bad.triangles, [[0, 1, 2]]);
        assert_eq!(bad.colours.len(), 1);
        assert!(bad.positions.iter().flatten().all(|v| v.is_finite()));
        let n = Mesh3d { positions: vec![[10.0, 10.0, 10.0], [30.0, 10.0, 10.0]], ..Mesh3d::default() }.normalised();
        assert_eq!(n.positions, [[-0.5, 0.0, 0.0], [0.5, 0.0, 0.0]]);
        let mut m = ModelLayer::new(ModelSource::Mesh(Arc::new(bad)), 100, 100);
        m.keys = vec![ModelKey { frame: 3, x: f32::NAN, y: 1e30, depth: -50.0, pan: f32::INFINITY, tilt: 0.0, roll: 0.0, size: -1.0 }; 2];
        m.poses = vec![PoseKey { frame: 1, joints: [(Joint::Head, [f32::NAN, 1e9, 0.0])].into_iter().collect() }];
        let m = m.sanitized(100, 100);
        assert_eq!(m.keys.len(), 1);
        let k = m.keys[0];
        assert_eq!((k.x, k.depth, k.pan, k.size), (50.0, MIN_DEPTH, 0.0, MIN_MODEL_SIZE));
        assert_eq!(m.poses[0].joints[&Joint::Head], [0.0, 720.0, 0.0]);
        // the picture is bounded however large it is asked to be
        assert!(render_model(&m, 0, &rest(100, 100), (100_000, 100_000)).data.len() <= 4);
        // a model behind the camera draws nothing
        let mut behind = ModelLayer::new(ModelSource::Figure, 100, 100);
        behind.set_key(ModelKey { depth: MIN_DEPTH, size: 10.0, ..behind.keys[0] });
        let mut cam = Camera::default();
        cam.set(crate::CameraKey { frame: 0, x: 50.0, y: 50.0, zoom: 50.0, angle: 0.0 });
        assert_eq!(ink(&render_model(&behind, 0, &cam.view3d(0, 100, 100), (100, 100))), 0);
    }

    #[test]
    fn huge_triangles_cannot_stall_a_render() {
        // many triangles each covering the whole picture
        let n = 5_000;
        let mut mesh = Mesh3d::default();
        for i in 0..n {
            let z = i as f32 * 1e-4;
            let b = mesh.positions.len() as u32;
            mesh.positions.extend([[-5.0, -5.0, z], [5.0, -5.0, z], [0.0, 5.0, z]]);
            mesh.triangles.push([b, b + 1, b + 2]);
            mesh.colours.push([1, 2, 3]);
        }
        let m = ModelLayer::new(ModelSource::Mesh(Arc::new(mesh)), 64, 64);
        let (img, spent) = render_model_counted(&m, 0, &rest(64, 64), (64, 64));
        assert!(spent <= MODEL_FILL_BUDGET * 64 * 64, "{spent}");
        assert!(ink(&img) > 0, "what fits the budget is drawn");
    }

    #[test]
    fn a_shot_loads_with_its_meshes_within_the_shared_budget() {
        let big = Arc::new(Mesh3d {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            triangles: vec![[0, 1, 2]; MAX_MODEL_TRIANGLES],
            colours: vec![[9, 9, 9]; MAX_MODEL_TRIANGLES],
        });
        let p = crate::Project::new("m", 64, 64, 24, 2).unwrap();
        let mut layers = Vec::new();
        for _ in 0..4 {
            let mut l = p.layers[0].clone();
            l.model = Some(ModelLayer::new(ModelSource::Mesh(big.clone()), 64, 64));
            layers.push(l);
        }
        let loaded =
            crate::Project::from_parts("m".into(), (64, 64), 24, 2, p.paper.clone(), layers, Default::default(), p.onion.clone(), p.light_table.clone())
                .unwrap();
        let meshes = loaded.layers.iter().filter(|l| matches!(l.model.as_ref().map(|m| &m.source), Some(ModelSource::Mesh(_)))).count();
        assert_eq!(meshes, MAX_SHOT_MODEL_TRIANGLES / MAX_MODEL_TRIANGLES, "the meshes past the shot's budget are dropped");
        assert_eq!(loaded.layers.len(), 4, "their layers stay");
    }

    #[test]
    fn a_model_layer_round_trips_through_json() {
        let mut m = ModelLayer::new(ModelSource::Figure, 100, 100);
        m.set_joint(4, Joint::LeftKnee, [30.0, 0.0, 0.0]);
        let back: ModelLayer = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
        assert_eq!(back, m);
        let mesh =
            ModelLayer::new(ModelSource::Mesh(Arc::new(Mesh3d { positions: vec![[0.0; 3]; 3], triangles: vec![[0, 1, 2]], colours: vec![[1, 2, 3]] })), 10, 10);
        let back: ModelLayer = serde_json::from_str(&serde_json::to_string(&mesh).unwrap()).unwrap();
        assert_eq!(back, mesh);
    }
}
