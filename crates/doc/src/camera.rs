//! The camera: keys that frame part of the canvas over time (pan, zoom, rotate), eased between
//! keys. Exports render through it when it is on; the canvas shows its frame.
//!
//! Layers can sit at a depth in front of or behind the drawing plane (multiplane): when the camera
//! pans, far layers slide less and near layers more, and when it trucks in (zoom), near layers grow
//! faster than far ones. Shakes add a smooth, repeatable jitter over a range of frames.
//!
//! The camera also turns in 3D: turn keys pan it left and right, tilt it up and down and set its
//! lens (field of view). A turned camera sees each layer as a card standing at its depth, so the
//! card's map to the output is projective ([`View3d::plane`]); without turns the map stays the
//! flat multiplane camera's affine one, pixel for pixel.

use tooncraft_raster::projective::{Projective, Warp};
use tooncraft_raster::select::Affine;

use serde::{Deserialize, Serialize};

/// The camera at one frame. `x`, `y` is the centre in canvas pixels; `zoom` 1 shows the whole
/// canvas, 2 shows half of it; `angle` in degrees, clockwise.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CameraKey {
    pub frame: u32,
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
    pub angle: f32,
}

impl CameraKey {
    pub fn sanitized(self, w: u32, h: u32) -> Self {
        let f = |v: f32, lo: f32, hi: f32, d: f32| if v.is_finite() { v.clamp(lo, hi) } else { d };
        Self {
            frame: self.frame,
            x: f(self.x, -(w as f32) * 4.0, w as f32 * 5.0, w as f32 / 2.0),
            y: f(self.y, -(h as f32) * 4.0, h as f32 * 5.0, h as f32 / 2.0),
            zoom: f(self.zoom, 0.05, 50.0, 1.0),
            angle: f(self.angle, -3600.0, 3600.0, 0.0),
        }
    }
}

/// Most shakes on one camera.
pub const MAX_SHAKES: usize = 256;
/// Nearest a layer can sit to the camera (depth units: 0 is the drawing plane, 1 is as far behind
/// it again as the camera is in front of it).
pub const MIN_DEPTH: f32 = -0.9;
pub const MAX_DEPTH: f32 = 100.0;

/// A camera shake over frames `from..=to`: up to `amplitude` pixels and `rotation` degrees of
/// smooth jitter, `frequency` wobbles per frame (0.02 … 1), easing in and out over `fade` frames.
/// The same `seed` always gives the same shake.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shake {
    pub from: u32,
    pub to: u32,
    pub amplitude: f32,
    #[serde(default)]
    pub rotation: f32,
    pub frequency: f32,
    #[serde(default)]
    pub fade: u32,
    #[serde(default)]
    pub seed: u32,
}

impl Shake {
    pub fn sanitized(self) -> Self {
        let f = |v: f32, lo: f32, hi: f32, d: f32| if v.is_finite() { v.clamp(lo, hi) } else { d };
        Self {
            from: self.from.min(self.to),
            to: self.to.max(self.from),
            amplitude: f(self.amplitude, 0.0, 2000.0, 0.0),
            rotation: f(self.rotation, 0.0, 90.0, 0.0),
            frequency: f(self.frequency, 0.02, 1.0, 0.3),
            fade: self.fade.min(10_000),
            seed: self.seed,
        }
    }

    /// `(dx, dy, dangle)` at `frame` (zero outside the range).
    pub fn offset(&self, frame: u32) -> (f32, f32, f32) {
        if frame < self.from || frame > self.to {
            return (0.0, 0.0, 0.0);
        }
        let mut env = 1.0f32;
        if self.fade > 0 {
            let edge = (frame - self.from).min(self.to - frame) as f32 / self.fade as f32;
            let e = edge.clamp(0.0, 1.0);
            env = e * e * (3.0 - 2.0 * e);
        }
        let t = (frame - self.from) as f32 * self.frequency;
        let n = |channel: u32| smooth_noise(self.seed.wrapping_mul(3).wrapping_add(channel), t);
        (n(0) * self.amplitude * env, n(1) * self.amplitude * env, n(2) * self.rotation * env)
    }
}

/// Repeatable value in -1…1 for an integer lattice point.
fn lattice(seed: u32, i: i64) -> f32 {
    let mut x = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (seed as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    x ^= x >> 31;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 29;
    ((x >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
}

/// Smoothly interpolated lattice noise in -1…1.
fn smooth_noise(seed: u32, t: f32) -> f32 {
    let i = t.floor();
    let f = t - i;
    let u = f * f * (3.0 - 2.0 * f);
    let (a, b) = (lattice(seed, i as i64), lattice(seed, i as i64 + 1));
    a + (b - a) * u
}

/// The lens of the flat multiplane camera (degrees across the width): `2·atan(1/2)`, the view
/// in which the drawing plane fills the frame from one depth unit away.
pub const DEFAULT_FOV: f32 = 53.130_1;
/// Narrowest and widest lens (degrees).
pub const MIN_FOV: f32 = 5.0;
pub const MAX_FOV: f32 = 150.0;
/// Steepest tilt (degrees up or down).
pub const MAX_TILT: f32 = 89.0;
/// Most turn keys on one camera.
pub const MAX_TURN_KEYS: usize = 10_000;
/// Most focus keys on one camera.
pub const MAX_FOCUS_KEYS: usize = 10_000;
/// Most blur (pixels) a focus key may ask for.
pub const MAX_FOCUS_BLUR: f32 = 64.0;
/// Nearest distance in front of the camera that is still filmed (depth units).
pub const NEAR: f64 = 0.01;

/// How the camera is turned in 3D at a frame: `pan` turns it right (degrees, negative: left),
/// `tilt` up (negative: down), and `fov` is its lens in degrees across the width
/// ([`DEFAULT_FOV`] is the flat camera's).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TurnKey {
    pub frame: u32,
    #[serde(default)]
    pub pan: f32,
    #[serde(default)]
    pub tilt: f32,
    #[serde(default = "default_fov")]
    pub fov: f32,
}

fn default_fov() -> f32 {
    DEFAULT_FOV
}

impl TurnKey {
    /// The camera looking straight at the drawing plane through the flat camera's lens.
    pub fn straight(frame: u32) -> Self {
        Self { frame, pan: 0.0, tilt: 0.0, fov: DEFAULT_FOV }
    }

    pub fn sanitized(self) -> Self {
        let f = |v: f32, lo: f32, hi: f32, d: f32| if v.is_finite() { v.clamp(lo, hi) } else { d };
        Self {
            frame: self.frame,
            pan: f(self.pan, -3600.0, 3600.0, 0.0),
            tilt: f(self.tilt, -MAX_TILT, MAX_TILT, 0.0),
            fov: f(self.fov, MIN_FOV, MAX_FOV, DEFAULT_FOV),
        }
    }

    /// Whether this is the flat camera (no pan or tilt, the flat lens).
    pub fn is_straight(&self) -> bool {
        self.pan.abs() < 1e-4 && self.tilt.abs() < 1e-4 && (self.fov - DEFAULT_FOV).abs() < 1e-3
    }
}

/// Depth of field at a frame: layers at `depth` are sharp, and the farther a layer is from it
/// (towards or away from the camera) the softer it gets. `blur` is how soft, in output pixels of
/// blur radius, something infinitely far behind the focus would be; 0 keeps everything sharp.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct FocusKey {
    pub frame: u32,
    #[serde(default)]
    pub depth: f32,
    #[serde(default)]
    pub blur: f32,
}

impl FocusKey {
    pub fn sanitized(self) -> Self {
        let f = |v: f32, lo: f32, hi: f32| if v.is_finite() { v.clamp(lo, hi) } else { 0.0 };
        Self { frame: self.frame, depth: f(self.depth, MIN_DEPTH, MAX_DEPTH), blur: f(self.blur, 0.0, MAX_FOCUS_BLUR) }
    }
}

/// What the camera's depth of field does at one frame, ready to ask per layer: the camera's
/// place and the focus.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Defocus {
    pub view: View3d,
    pub focus: FocusKey,
}

impl Defocus {
    /// Blur radius (output pixels) of a layer at `depth`: `blur · |d − f| / d`, with `d` the
    /// layer card's distance from the camera and `f` the focus distance (how a lens's circle of
    /// confusion grows); 0 at the focus, never more than [`MAX_FOCUS_BLUR`].
    pub fn radius(&self, depth: f32) -> f32 {
        let (cx, cy) = (self.view.pivot.0 as f32, self.view.pivot.1 as f32);
        let dist = |d: f32| self.view.to_camera(self.view.card_point(cx, cy, d))[2];
        let (d, f) = (dist(depth), dist(self.focus.depth));
        if d.is_nan() || f.is_nan() || d < NEAR {
            return 0.0;
        }
        let r = self.focus.blur as f64 * (d - f).abs() / d;
        if r.is_finite() { (r as f32).clamp(0.0, MAX_FOCUS_BLUR) } else { 0.0 }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Camera {
    /// Render exports through the camera.
    pub enabled: bool,
    /// Keys sorted by frame, at most one per frame.
    pub keys: Vec<CameraKey>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shakes: Vec<Shake>,
    /// The camera's 3D turns (pan, tilt, lens), sorted by frame, at most one per frame; eased
    /// between keys like [`Camera::keys`].
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub turns: Vec<TurnKey>,
    /// Depth of field keys (focus depth and blur), sorted by frame, at most one per frame; eased
    /// between keys. Without them everything is sharp.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub focus: Vec<FocusKey>,
}

/// The camera as a point and a direction in the layered scene. World space: `x`, `y` in canvas
/// pixels (y down) and `z` in pixels away from the camera's rest position into the scene, with
/// the drawing plane at `z = 0` and a layer at depth `d` at `z = d·unit`. A layer card is scaled
/// by `1 + d` about the canvas centre so it fills the frame at rest (as the flat camera shows it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View3d {
    /// Camera position in world space.
    pub eye: [f64; 3],
    /// Camera axes in world space (columns of the camera-to-world rotation): right, down, forward.
    pub axes: [[f64; 3]; 3],
    /// Focal length in output pixels.
    pub focal: f64,
    /// Output centre in pixels.
    pub centre: (f64, f64),
    /// World pixels per depth unit (the canvas width).
    pub unit: f64,
    /// Canvas centre (the multiplane's scaling pivot).
    pub pivot: (f64, f64),
}

/// Farthest an orbit view stands from what it looks at (depth units).
pub const MAX_ORBIT_DISTANCE: f32 = 40.0;
pub const MIN_ORBIT_DISTANCE: f32 = 0.2;

impl View3d {
    /// A view of a `canvas`-sized shot from anywhere, for an `out`-sized picture: turned by `pan`
    /// and `tilt` (as [`TurnKey`] turns a camera), standing `distance` depth units back from the
    /// point it looks at, `look_at` (canvas pixels on the drawing plane, then a depth), through a
    /// `fov`-degree lens across the picture's width.
    pub fn orbit(canvas: (u32, u32), out: (u32, u32), look_at: (f32, f32, f32), pan: f32, tilt: f32, distance: f32, fov: f32) -> View3d {
        let unit = canvas.0.max(1) as f64;
        let k = TurnKey { frame: 0, pan, tilt, fov }.sanitized();
        let axes = turn_axes(k.pan, k.tilt, 0.0);
        let d = if distance.is_finite() { distance.clamp(MIN_ORBIT_DISTANCE, MAX_ORBIT_DISTANCE) } else { 2.0 } as f64 * unit;
        let fin = |v: f32| if v.is_finite() { v.clamp(-1.0e6, 1.0e6) as f64 } else { 0.0 };
        let target = [fin(look_at.0), fin(look_at.1), fin(look_at.2) * unit];
        let half = (k.fov as f64 / 2.0).to_radians();
        View3d {
            eye: [target[0] - axes[2][0] * d, target[1] - axes[2][1] * d, target[2] - axes[2][2] * d],
            axes,
            focal: (out.0.max(1) as f64 / 2.0) / half.tan(),
            centre: (out.0 as f64 / 2.0, out.1 as f64 / 2.0),
            unit,
            pivot: (canvas.0 as f64 / 2.0, canvas.1 as f64 / 2.0),
        }
    }

    /// The point `along` depth units out from the eye on the ray through output pixel `(x, y)`.
    pub fn ray_point(&self, x: f32, y: f32, along: f64) -> [f64; 3] {
        let (dx, dy) = ((x as f64 - self.centre.0) / self.focal, (y as f64 - self.centre.1) / self.focal);
        let a = &self.axes;
        let k = along * self.unit;
        [0, 1, 2].map(|i| self.eye[i] + (a[0][i] * dx + a[1][i] * dy + a[2][i]) * k)
    }

    /// The camera centre and zoom ([`CameraKey`]'s `x`, `y`, `zoom`) that put a camera at this
    /// view's eye; `None` when the eye is not in front of the drawing plane within the zoom
    /// range (a camera stays on its own side of the plane).
    pub fn camera_position(&self) -> Option<(f32, f32, f32)> {
        // eye z = (t − 1)·unit and zoom = 1 / (1 − t), so zoom = −unit / eye z
        let z = self.eye[2];
        if z.is_nan() || z >= 0.0 {
            return None;
        }
        let zoom = -self.unit / z;
        let ok = |v: f64| v.is_finite() && v.abs() < 1.0e6;
        ((0.05..=50.0).contains(&zoom) && ok(self.eye[0]) && ok(self.eye[1])).then_some((self.eye[0] as f32, self.eye[1] as f32, zoom as f32))
    }

    /// The world position of canvas pixel `(x, y)` of a layer at `depth`.
    pub fn card_point(&self, x: f32, y: f32, depth: f32) -> [f64; 3] {
        let s = 1.0 + depth as f64;
        [self.pivot.0 + s * (x as f64 - self.pivot.0), self.pivot.1 + s * (y as f64 - self.pivot.1), depth as f64 * self.unit]
    }

    /// Camera-space coordinates of a world point (`z` in depth units in front of the camera).
    pub fn to_camera(&self, p: [f64; 3]) -> [f64; 3] {
        let d = [p[0] - self.eye[0], p[1] - self.eye[1], p[2] - self.eye[2]];
        let dot = |a: [f64; 3]| a[0] * d[0] + a[1] * d[1] + a[2] * d[2];
        [dot(self.axes[0]), dot(self.axes[1]), dot(self.axes[2]) / self.unit]
    }

    /// Where a world point lands on the output, and its distance in front (depth units);
    /// `None` when it is nearer than [`NEAR`] or behind the camera.
    pub fn project(&self, p: [f64; 3]) -> Option<(f32, f32, f64)> {
        let q = self.to_camera(p);
        if q[2].is_nan() || q[2] < NEAR {
            return None;
        }
        let k = self.focal / (q[2] * self.unit);
        let (x, y) = (self.centre.0 + q[0] * k, self.centre.1 + q[1] * k);
        (x.is_finite() && y.is_finite() && x.abs() < 1e7 && y.abs() < 1e7).then_some((x as f32, y as f32, q[2]))
    }

    /// The map from canvas pixels of a layer card at `depth` to output pixels: projective, with
    /// `w` the distance in front of the camera in depth units and [`NEAR`] as its near plane.
    pub fn plane(&self, depth: f32) -> Projective {
        let d = if depth.is_finite() { depth.clamp(MIN_DEPTH, MAX_DEPTH) } else { 0.0 } as f64;
        let s = 1.0 + d;
        // (x, y, 1) → world − eye
        let a = [[s, 0.0, self.pivot.0 * (1.0 - s) - self.eye[0]], [0.0, s, self.pivot.1 * (1.0 - s) - self.eye[1]], [0.0, 0.0, d * self.unit - self.eye[2]]];
        // camera space: rows are the camera axes; then the lens, dividing by the unit so w is in
        // depth units
        let mut q = [[0.0; 3]; 3];
        for r in 0..3 {
            for c in 0..3 {
                q[r][c] = (0..3).map(|k| self.axes[r][k] * a[k][c]).sum::<f64>();
            }
        }
        let u = self.unit;
        let (f, (cx, cy)) = (self.focal, self.centre);
        let mut m = [0.0; 9];
        for c in 0..3 {
            m[c] = (f * q[0][c] + cx * q[2][c]) / u;
            m[3 + c] = (f * q[1][c] + cy * q[2][c]) / u;
            m[6 + c] = q[2][c] / u;
        }
        Projective { m, near: NEAR }
    }
}

/// Camera axes for a pan, tilt and roll (degrees): pan turns about the world's vertical, then tilt
/// about the camera's right, then roll about its forward axis (clockwise on screen).
pub fn turn_axes(pan: f32, tilt: f32, roll: f32) -> [[f64; 3]; 3] {
    let (sp, cp) = (pan as f64).to_radians().sin_cos();
    let (st, ct) = (tilt as f64).to_radians().sin_cos();
    let (sr, cr) = (roll as f64).to_radians().sin_cos();
    // R = Ry(pan)·Rx(tilt)·Rz(roll) with x right, y down, z forward; tilt up looks towards −y
    let ry = [[cp, 0.0, sp], [0.0, 1.0, 0.0], [-sp, 0.0, cp]];
    let rx = [[1.0, 0.0, 0.0], [0.0, ct, -st], [0.0, st, ct]];
    let rz = [[cr, -sr, 0.0], [sr, cr, 0.0], [0.0, 0.0, 1.0]];
    let mul = |a: [[f64; 3]; 3], b: [[f64; 3]; 3]| {
        let mut o = [[0.0; 3]; 3];
        for r in 0..3 {
            for c in 0..3 {
                o[r][c] = (0..3).map(|k| a[r][k] * b[k][c]).sum();
            }
        }
        o
    };
    let r = mul(mul(ry, rx), rz);
    // the axes are R's columns
    [[r[0][0], r[1][0], r[2][0]], [r[0][1], r[1][1], r[2][1]], [r[0][2], r[1][2], r[2][2]]]
}

fn ease(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

impl Camera {
    /// The camera at `frame` for a `w`×`h` canvas: the neutral camera without keys, the key's value
    /// outside the keyed range, eased in and out between keys.
    pub fn at(&self, frame: u32, w: u32, h: u32) -> CameraKey {
        self.at_from(frame, w, h, 0).0
    }

    /// The camera at frames `0..count`, in one pass over the keys: what [`Camera::at`] gives for
    /// each frame, without searching the keys again per frame (the camera path draws every
    /// frame of the shot). `count` is the caller's to cap.
    pub fn sweep(&self, count: u32, w: u32, h: u32) -> Vec<CameraKey> {
        let mut out = Vec::with_capacity(count as usize);
        let mut from = 0;
        for f in 0..count {
            let (k, i) = self.at_from(f, w, h, from);
            // the keys are sorted, so a later frame never finds an earlier pair
            from = i;
            out.push(k);
        }
        out
    }

    /// [`Camera::at`], searching the key pairs from `start` on; also returns the pair it used.
    fn at_from(&self, frame: u32, w: u32, h: u32, start: usize) -> (CameraKey, usize) {
        let neutral = CameraKey { frame, x: w as f32 / 2.0, y: h as f32 / 2.0, zoom: 1.0, angle: 0.0 };
        let Some(first) = self.keys.first() else { return (neutral, 0) };
        if frame <= first.frame {
            return (CameraKey { frame, ..*first }, 0);
        }
        for (i, pair) in self.keys.windows(2).enumerate().skip(start) {
            let (a, b) = (pair[0], pair[1]);
            if frame >= a.frame && frame <= b.frame {
                let t = ease((frame - a.frame) as f32 / (b.frame - a.frame).max(1) as f32);
                let l = |x: f32, y: f32| x + (y - x) * t;
                // zoom eases in log space so a zoom-in feels even
                let z = (a.zoom.max(1e-3).ln() + (b.zoom.max(1e-3).ln() - a.zoom.max(1e-3).ln()) * t).exp();
                return (CameraKey { frame, x: l(a.x, b.x), y: l(a.y, b.y), zoom: z, angle: l(a.angle, b.angle) }, i);
            }
        }
        let last = self.keys.last().copied().unwrap_or(neutral);
        (CameraKey { frame, ..last }, self.keys.len().saturating_sub(2).max(start))
    }

    /// Add or replace the key at its frame.
    pub fn set(&mut self, key: CameraKey) {
        match self.keys.binary_search_by_key(&key.frame, |k| k.frame) {
            Ok(i) => self.keys[i] = key,
            Err(i) => {
                if self.keys.len() < 10_000 {
                    self.keys.insert(i, key);
                }
            }
        }
    }

    pub fn remove(&mut self, frame: u32) -> bool {
        match self.keys.binary_search_by_key(&frame, |k| k.frame) {
            Ok(i) => {
                self.keys.remove(i);
                true
            }
            Err(_) => false,
        }
    }

    pub fn sanitized(mut self, w: u32, h: u32) -> Self {
        self.keys = self.keys.into_iter().map(|k| k.sanitized(w, h)).collect();
        self.keys.sort_by_key(|k| k.frame);
        self.keys.dedup_by_key(|k| k.frame);
        self.keys.truncate(10_000);
        self.shakes.truncate(MAX_SHAKES);
        self.shakes = self.shakes.into_iter().map(Shake::sanitized).collect();
        self.turns = self.turns.into_iter().map(TurnKey::sanitized).collect();
        self.turns.sort_by_key(|k| k.frame);
        self.turns.dedup_by_key(|k| k.frame);
        self.turns.truncate(MAX_TURN_KEYS);
        self.focus = self.focus.into_iter().map(FocusKey::sanitized).collect();
        self.focus.sort_by_key(|k| k.frame);
        self.focus.dedup_by_key(|k| k.frame);
        self.focus.truncate(MAX_FOCUS_KEYS);
        self
    }

    /// Whether exports and the camera view frame the canvas through this camera.
    pub fn active(&self) -> bool {
        self.enabled && (!self.keys.is_empty() || !self.shakes.is_empty() || !self.turns.is_empty() || !self.focus.is_empty())
    }

    /// The camera at `frame` with its shakes added (what is filmed).
    pub fn shot(&self, frame: u32, w: u32, h: u32) -> CameraKey {
        let mut k = self.at(frame, w, h);
        for s in &self.shakes {
            let (dx, dy, da) = s.offset(frame);
            k.x += dx;
            k.y += dy;
            k.angle += da;
        }
        k
    }

    /// The camera's turn at `frame`: straight without turn keys, the key's value outside the
    /// keyed range, eased between keys (the lens in log space, like zoom).
    pub fn turn_at(&self, frame: u32) -> TurnKey {
        let Some(first) = self.turns.first() else { return TurnKey::straight(frame) };
        if frame <= first.frame {
            return TurnKey { frame, ..*first };
        }
        let i = self.turns.partition_point(|k| k.frame <= frame);
        let (Some(a), Some(b)) = (self.turns.get(i.wrapping_sub(1)), self.turns.get(i)) else {
            let last = self.turns.last().copied().unwrap_or(TurnKey::straight(frame));
            return TurnKey { frame, ..last };
        };
        let t = ease((frame - a.frame) as f32 / (b.frame - a.frame).max(1) as f32);
        let l = |x: f32, y: f32| x + (y - x) * t;
        let fov = (a.fov.max(1e-3).ln() + (b.fov.max(1e-3).ln() - a.fov.max(1e-3).ln()) * t).exp();
        TurnKey { frame, pan: l(a.pan, b.pan), tilt: l(a.tilt, b.tilt), fov }
    }

    /// The depth of field at `frame`: `None` without focus keys, the key's value outside the
    /// keyed range, eased between keys.
    pub fn focus_at(&self, frame: u32) -> Option<FocusKey> {
        let first = self.focus.first()?;
        if frame <= first.frame {
            return Some(FocusKey { frame, ..*first });
        }
        let i = self.focus.partition_point(|k| k.frame <= frame);
        let (Some(a), Some(b)) = (self.focus.get(i.wrapping_sub(1)), self.focus.get(i)) else {
            return self.focus.last().map(|k| FocusKey { frame, ..*k });
        };
        let t = ease((frame - a.frame) as f32 / (b.frame - a.frame).max(1) as f32);
        let l = |x: f32, y: f32| x + (y - x) * t;
        Some(FocusKey { frame, depth: l(a.depth, b.depth), blur: l(a.blur, b.blur) })
    }

    /// What depth of field does at `frame` for a `w`×`h` shot; `None` when nothing blurs.
    pub fn defocus(&self, frame: u32, w: u32, h: u32) -> Option<Defocus> {
        let focus = self.focus_at(frame).filter(|k| k.blur > 0.0)?;
        Some(Defocus { view: self.view3d(frame, w, h), focus })
    }

    /// Add or replace the focus key at its frame; `false` (and no change) when a new key would
    /// pass [`MAX_FOCUS_KEYS`].
    pub fn set_focus(&mut self, key: FocusKey) -> bool {
        match self.focus.binary_search_by_key(&key.frame, |k| k.frame) {
            Ok(i) => self.focus[i] = key,
            Err(i) => {
                if self.focus.len() >= MAX_FOCUS_KEYS {
                    return false;
                }
                self.focus.insert(i, key);
            }
        }
        true
    }

    pub fn remove_focus(&mut self, frame: u32) -> bool {
        match self.focus.binary_search_by_key(&frame, |k| k.frame) {
            Ok(i) => {
                self.focus.remove(i);
                true
            }
            Err(_) => false,
        }
    }

    /// Add or replace the turn key at its frame; `false` (and no change) when a new key would
    /// pass [`MAX_TURN_KEYS`].
    pub fn set_turn(&mut self, key: TurnKey) -> bool {
        match self.turns.binary_search_by_key(&key.frame, |k| k.frame) {
            Ok(i) => self.turns[i] = key,
            Err(i) => {
                if self.turns.len() >= MAX_TURN_KEYS {
                    return false;
                }
                self.turns.insert(i, key);
            }
        }
        true
    }

    pub fn remove_turn(&mut self, frame: u32) -> bool {
        match self.turns.binary_search_by_key(&frame, |k| k.frame) {
            Ok(i) => {
                self.turns.remove(i);
                true
            }
            Err(_) => false,
        }
    }

    /// The camera at `frame` as a point and direction in the layered scene (shakes included).
    pub fn view3d(&self, frame: u32, w: u32, h: u32) -> View3d {
        let k = self.shot(frame, w, h);
        let turn = self.turn_at(frame);
        let unit = w.max(1) as f64;
        // the camera has trucked t of the way to the drawing plane (zoom = 1 / (1 − t))
        let t = 1.0 - 1.0 / (k.zoom.max(1e-3) as f64);
        let half = (turn.fov.clamp(MIN_FOV, MAX_FOV) as f64 / 2.0).to_radians();
        View3d {
            eye: [k.x as f64, k.y as f64, (t - 1.0) * unit],
            axes: turn_axes(turn.pan, turn.tilt, k.angle),
            focal: (w as f64 / 2.0) / half.tan(),
            centre: (w as f64 / 2.0, h as f64 / 2.0),
            unit,
            pivot: (w as f64 / 2.0, h as f64 / 2.0),
        }
    }

    /// The map from canvas pixels of a layer at `depth` to output pixels at `frame`: the flat
    /// camera's affine [`Camera::layer_map`] while the camera is not turned, otherwise the
    /// projective map of the layer's card ([`View3d::plane`]). `None`: the layer is behind the
    /// flat camera.
    pub fn layer_warp(&self, frame: u32, w: u32, h: u32, depth: f32) -> Option<Warp> {
        if self.turn_at(frame).is_straight() {
            return self.layer_map(frame, w, h, depth).map(Warp::Affine);
        }
        Some(Warp::Projective(self.view3d(frame, w, h).plane(depth)))
    }

    /// The camera's frame where it meets the drawing plane at `frame`, in canvas pixels (top
    /// left, top right, bottom right, bottom left of the output); `None` when a corner's ray
    /// misses the plane (a camera turned away from it).
    pub fn frame_outline(&self, frame: u32, w: u32, h: u32) -> Option<[(f32, f32); 4]> {
        if self.turn_at(frame).is_straight() {
            let map = self.output_to_canvas(frame, w, h);
            let (w, h) = (w as f32, h as f32);
            return Some([(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)].map(|(x, y)| map(x, y)));
        }
        let inv = self.view3d(frame, w, h).plane(0.0).inverse()?;
        let (w, h) = (w as f64, h as f64);
        let mut out = [(0.0, 0.0); 4];
        for (o, (x, y)) in out.iter_mut().zip([(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)]) {
            let s = inv[6] * x + inv[7] * y + inv[8];
            if s.is_nan() || s <= 0.0 {
                return None;
            }
            let (cx, cy) = ((inv[0] * x + inv[1] * y + inv[2]) / s, (inv[3] * x + inv[4] * y + inv[5]) / s);
            if !(cx.abs() < 1e7 && cy.abs() < 1e7) {
                return None;
            }
            *o = (cx as f32, cy as f32);
        }
        Some(out)
    }

    /// The map from canvas pixels of a layer at `depth` to output pixels at `frame` (`None`: the
    /// layer is behind the camera). At depth 0 this is the plain camera; a layer drawn at its
    /// depth keeps its drawn size while the camera rests at the centre with zoom 1.
    pub fn layer_map(&self, frame: u32, w: u32, h: u32, depth: f32) -> Option<Affine> {
        let k = self.shot(frame, w, h);
        let d = if depth.is_finite() { depth.clamp(MIN_DEPTH, MAX_DEPTH) } else { 0.0 };
        // the camera has moved t towards the drawing plane (1 = onto it): zoom = 1 / (1 - t)
        let t = 1.0 - 1.0 / k.zoom.max(1e-3);
        let dist = 1.0 + d - t;
        if dist < 0.01 {
            return None;
        }
        let scale = (1.0 + d) / dist;
        let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
        // screen = scale·(p − c) + (c − cam) / dist, then rotate by −angle about the centre
        let (ox, oy) = ((cx - k.x) / dist, (cy - k.y) / dist);
        let (s, c) = (-k.angle).to_radians().sin_cos();
        let (a, b, cc, dd) = (c * scale, -s * scale, s * scale, c * scale);
        let (rx, ry) = (c * ox - s * oy, s * ox + c * oy);
        Some(Affine { a, b, c: cc, d: dd, tx: cx + rx - (a * cx + b * cy), ty: cy + ry - (cc * cx + dd * cy) })
    }

    /// Canvas position of an output pixel (both `w`×`h`) for the camera at `frame`.
    pub fn output_to_canvas(&self, frame: u32, w: u32, h: u32) -> impl Fn(f32, f32) -> (f32, f32) + use<> {
        let k = self.shot(frame, w, h);
        let (s, c) = k.angle.to_radians().sin_cos();
        let (cw, ch) = (w as f32 / 2.0, h as f32 / 2.0);
        let z = k.zoom.max(1e-3);
        move |ox: f32, oy: f32| {
            let (dx, dy) = ((ox - cw) / z, (oy - ch) / z);
            (k.x + dx * c - dy * s, k.y + dx * s + dy * c)
        }
    }
}

/// One keyed value of a camera, as the graph editor plots it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CameraValue {
    X,
    Y,
    Zoom,
    Angle,
}

impl CameraValue {
    pub const ALL: [CameraValue; 4] = [CameraValue::X, CameraValue::Y, CameraValue::Zoom, CameraValue::Angle];

    pub fn get(self, k: &CameraKey) -> f32 {
        match self {
            CameraValue::X => k.x,
            CameraValue::Y => k.y,
            CameraValue::Zoom => k.zoom,
            CameraValue::Angle => k.angle,
        }
    }

    pub fn set(self, k: &mut CameraKey, v: f32) {
        match self {
            CameraValue::X => k.x = v,
            CameraValue::Y => k.y = v,
            CameraValue::Zoom => k.zoom = v,
            CameraValue::Angle => k.angle = v,
        }
    }

    /// The keyboard step for this value.
    pub fn step(self) -> f32 {
        match self {
            CameraValue::Zoom => 0.01,
            CameraValue::Angle => 0.5,
            _ => 1.0,
        }
    }
}

impl Camera {
    /// Move the keys at `frames` by `by_frames` and, with a `value`, add `by_value` to it, as one
    /// change (see [`crate::keyed::move_keys`]); moved keys are sanitized for a `w`×`h` canvas.
    pub fn move_keys(
        &mut self,
        frames: &[u32],
        by_frames: i64,
        value: Option<CameraValue>,
        by_value: f32,
        last: u32,
        canvas: (u32, u32),
    ) -> Result<Vec<u32>, crate::DocError> {
        let (w, h) = canvas;
        let by_value = if by_value.is_finite() { by_value } else { 0.0 };
        crate::keyed::move_keys(
            &mut self.keys,
            |k| k.frame,
            frames,
            by_frames,
            last,
            10_000,
            |k, to| {
                let mut nk = CameraKey { frame: to, ..*k };
                if let Some(v) = value {
                    v.set(&mut nk, v.get(k) + by_value);
                }
                nk.sanitized(w, h)
            },
        )
    }

    /// Remove the keys at `frames`; returns how many went.
    pub fn remove_keys(&mut self, frames: &[u32]) -> usize {
        let set: std::collections::BTreeSet<u32> = frames.iter().copied().take(10_000).collect();
        let before = self.keys.len();
        self.keys.retain(|k| !set.contains(&k.frame));
        before - self.keys.len()
    }
}

/// Most cameras a shot has besides its main camera.
pub const MAX_CAMERAS: usize = 32;
/// Most camera cuts in a shot.
pub const MAX_CUTS: usize = 2_000;
/// Longest camera name (characters).
pub const MAX_CAMERA_NAME: usize = 100;

/// A camera besides the shot's main one, with its own name.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShotCamera {
    pub name: String,
    pub camera: Camera,
}

/// From `frame` on, the shot is filmed through `camera` (0 is the main camera, 1 the first of
/// [`crate::Project::cameras`]), until the next cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CameraCut {
    pub frame: u32,
    pub camera: usize,
}

/// Hostile-input repair for the extra cameras and the cuts: at most [`MAX_CAMERAS`] cameras with
/// bounded names; cuts sorted, one per frame, at most [`MAX_CUTS`], each to a camera that exists.
pub fn sanitize_cameras(cameras: Vec<ShotCamera>, cuts: Vec<CameraCut>, w: u32, h: u32) -> (Vec<ShotCamera>, Vec<CameraCut>) {
    let cameras: Vec<ShotCamera> = cameras
        .into_iter()
        .take(MAX_CAMERAS)
        .map(|c| ShotCamera { name: c.name.trim().chars().take(MAX_CAMERA_NAME).collect(), camera: c.camera.sanitized(w, h) })
        .collect();
    let mut cuts: Vec<CameraCut> = cuts.into_iter().take(MAX_CUTS).filter(|c| c.camera <= cameras.len()).collect();
    cuts.sort_by_key(|c| c.frame);
    // the last cut given for a frame wins
    cuts.reverse();
    cuts.dedup_by_key(|c| c.frame);
    cuts.reverse();
    (cameras, cuts)
}

impl crate::Project {
    /// How many cameras the shot has, the main one included.
    pub fn camera_count(&self) -> usize {
        1 + self.cameras.len()
    }

    /// The camera that films `frame`: the one the last cut at or before it chose (the main
    /// camera before the first cut).
    pub fn camera_index_at(&self, frame: u32) -> usize {
        let i = self.camera_cuts.partition_point(|c| c.frame <= frame);
        i.checked_sub(1).and_then(|i| self.camera_cuts.get(i)).map(|c| c.camera).filter(|c| *c < self.camera_count()).unwrap_or(0)
    }

    /// Camera `index` (0: the main camera).
    pub fn camera_by_index(&self, index: usize) -> Option<&Camera> {
        match index {
            0 => Some(&self.camera),
            i => self.cameras.get(i - 1).map(|c| &c.camera),
        }
    }

    pub fn camera_by_index_mut(&mut self, index: usize) -> Option<&mut Camera> {
        match index {
            0 => Some(&mut self.camera),
            i => self.cameras.get_mut(i - 1).map(|c| &mut c.camera),
        }
    }

    /// The camera that films `frame`.
    pub fn camera_at(&self, frame: u32) -> &Camera {
        self.camera_by_index(self.camera_index_at(frame)).unwrap_or(&self.camera)
    }

    /// Camera `index`'s name; `main` names the main camera.
    pub fn camera_name<'a>(&'a self, index: usize, main: &'a str) -> &'a str {
        match index {
            0 => main,
            i => self.cameras.get(i - 1).map(|c| c.name.as_str()).unwrap_or(main),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_choose_the_camera_that_films_each_frame() {
        let mut p = crate::Project::new("Cuts", 100, 50, 24, 40).unwrap();
        assert_eq!(p.camera_index_at(30), 0, "the main camera without cuts");
        p.cameras.push(ShotCamera { name: "Close".into(), camera: Camera::default() });
        p.camera_cuts = vec![CameraCut { frame: 10, camera: 1 }, CameraCut { frame: 20, camera: 0 }, CameraCut { frame: 30, camera: 7 }];
        let at: Vec<usize> = [0, 9, 10, 19, 20, 29, 35].iter().map(|f| p.camera_index_at(*f)).collect();
        assert_eq!(at, [0, 0, 1, 1, 0, 0, 0], "a cut to a missing camera films with the main one");
        assert_eq!(p.camera_name(1, "Main"), "Close");
        assert_eq!(p.camera_name(0, "Main"), "Main");
        let (cams, cuts) = sanitize_cameras(
            vec![ShotCamera { name: format!("  {}", "n".repeat(500)), camera: Camera::default() }; MAX_CAMERAS + 5],
            vec![CameraCut { frame: 5, camera: 1 }, CameraCut { frame: 2, camera: 99 }, CameraCut { frame: 5, camera: 0 }, CameraCut { frame: 1, camera: 2 }],
            100,
            50,
        );
        assert_eq!(cams.len(), MAX_CAMERAS);
        assert_eq!(cams[0].name.chars().count(), MAX_CAMERA_NAME);
        assert_eq!(cuts, [CameraCut { frame: 1, camera: 2 }, CameraCut { frame: 5, camera: 0 }], "sorted, one per frame, to cameras that exist");
    }

    #[test]
    fn interpolation() {
        let mut c = Camera::default();
        assert_eq!(c.at(5, 100, 50), CameraKey { frame: 5, x: 50.0, y: 25.0, zoom: 1.0, angle: 0.0 });
        c.set(CameraKey { frame: 10, x: 0.0, y: 0.0, zoom: 1.0, angle: 0.0 });
        c.set(CameraKey { frame: 20, x: 100.0, y: 0.0, zoom: 4.0, angle: 90.0 });
        assert_eq!(c.at(0, 100, 50).x, 0.0);
        let mid = c.at(15, 100, 50);
        assert!((mid.x - 50.0).abs() < 1e-3 && (mid.zoom - 2.0).abs() < 1e-3 && (mid.angle - 45.0).abs() < 1e-3);
        assert!(c.at(11, 100, 50).x < 10.0, "eased");
        assert_eq!(c.at(99, 100, 50).x, 100.0);
        c.set(CameraKey { frame: 20, x: 7.0, y: 0.0, zoom: 1.0, angle: 0.0 });
        assert_eq!(c.keys.len(), 2);
        assert!(c.remove(10) && !c.remove(10));
        let map = Camera::default().output_to_canvas(0, 100, 50);
        assert_eq!(map(50.0, 25.0), (50.0, 25.0));
        let s = Camera {
            enabled: true,
            keys: vec![CameraKey { frame: 1, x: f32::NAN, y: 0.0, zoom: 0.0, angle: 0.0 }; 3],
            shakes: Vec::new(),
            turns: Vec::new(),
            focus: Vec::new(),
        }
        .sanitized(100, 50);
        assert_eq!(s.keys.len(), 1);
        assert_eq!((s.keys[0].x, s.keys[0].zoom), (50.0, 0.05));
    }

    #[test]
    fn a_sweep_gives_what_at_gives_on_every_frame() {
        let mut c = Camera::default();
        assert_eq!(c.sweep(4, 100, 50), (0..4).map(|f| c.at(f, 100, 50)).collect::<Vec<_>>(), "no keys");
        // keys on neighbouring frames, far apart, hostile values, one past the sweep
        for (frame, x) in [(3, 10.0), (4, -50.0), (5, 1.0e6), (40, f32::NAN), (41, 0.0), (90, 7.0), (500, 3.0)] {
            c.set(CameraKey { frame, x, y: x * 0.5, zoom: 1.0 + frame as f32 * 0.01, angle: frame as f32 });
        }
        let c = c.sanitized(100, 50);
        let swept = c.sweep(120, 100, 50);
        assert_eq!(swept.len(), 120);
        for (f, k) in swept.iter().enumerate() {
            assert_eq!(*k, c.at(f as u32, 100, 50), "frame {f}");
        }
    }

    #[test]
    fn depth_zero_matches_the_plain_camera() {
        let mut c = Camera::default();
        c.set(CameraKey { frame: 0, x: 30.0, y: 20.0, zoom: 2.0, angle: 30.0 });
        let m = c.layer_map(0, 100, 50, 0.0).unwrap();
        let back = c.output_to_canvas(0, 100, 50);
        for (x, y) in [(0.0, 0.0), (50.0, 25.0), (13.0, 41.0)] {
            let (ox, oy) = m.apply(x, y);
            let (bx, by) = back(ox, oy);
            assert!((bx - x).abs() < 1e-3 && (by - y).abs() < 1e-3, "{x},{y} → {ox},{oy} → {bx},{by}");
        }
    }

    #[test]
    fn far_layers_pan_less_and_near_layers_grow_more() {
        let mut c = Camera::default();
        c.set(CameraKey { frame: 0, x: 50.0, y: 25.0, zoom: 1.0, angle: 0.0 });
        c.set(CameraKey { frame: 10, x: 70.0, y: 25.0, zoom: 1.0, angle: 0.0 });
        let at = |depth: f32, f: u32| c.layer_map(f, 100, 50, depth).unwrap().apply(50.0, 25.0).0;
        assert_eq!(at(1.0, 0), 50.0, "at rest every plane shows as drawn");
        let (near, plane, far) = (at(-0.5, 10) - 50.0, at(0.0, 10) - 50.0, at(1.0, 10) - 50.0);
        assert!((plane + 20.0).abs() < 1e-3);
        assert!(far.abs() < plane.abs() && near.abs() > plane.abs(), "{near} {plane} {far}");
        let mut z = Camera::default();
        z.set(CameraKey { frame: 0, x: 50.0, y: 25.0, zoom: 2.0, angle: 0.0 });
        let size = |depth: f32| z.layer_map(0, 100, 50, depth).unwrap().a;
        assert!((size(0.0) - 2.0).abs() < 1e-4);
        assert!(size(-0.3) > 2.0 && size(2.0) < 2.0);
        assert!(z.layer_map(0, 100, 50, -0.6).is_none(), "the camera has passed a near layer");
    }

    #[test]
    fn shakes_are_bounded_repeatable_and_fade() {
        let mut c = Camera::default();
        c.shakes.push(Shake { from: 10, to: 30, amplitude: 8.0, rotation: 2.0, frequency: 0.5, fade: 4, seed: 7 }.sanitized());
        assert_eq!(c.shot(5, 100, 50), c.at(5, 100, 50));
        assert_eq!(c.shot(10, 100, 50).x, 50.0, "faded in from zero");
        let mut moved = false;
        for f in 10..=30 {
            let k = c.shot(f, 100, 50);
            assert!((k.x - 50.0).abs() <= 8.0 && (k.y - 25.0).abs() <= 8.0 && k.angle.abs() <= 2.0);
            moved |= (k.x - 50.0).abs() > 0.5;
            assert_eq!(k, c.shot(f, 100, 50));
        }
        assert!(moved);
        let s = Shake { from: 9, to: 2, amplitude: f32::NAN, rotation: 1e9, frequency: 0.0, fade: 0, seed: 0 }.sanitized();
        assert_eq!((s.from, s.to, s.amplitude, s.rotation, s.frequency), (2, 9, 0.0, 90.0, 0.02));
    }

    #[test]
    fn a_straight_view3d_matches_the_flat_camera() {
        let mut c = Camera::default();
        c.set(CameraKey { frame: 0, x: 30.0, y: 20.0, zoom: 1.7, angle: 25.0 });
        c.set_turn(TurnKey::straight(0));
        let v = c.view3d(0, 100, 50);
        for depth in [-0.4, 0.0, 0.5, 3.0] {
            let flat = c.layer_map(0, 100, 50, depth).unwrap();
            let p = v.plane(depth);
            for (x, y) in [(0.0, 0.0), (50.0, 25.0), (13.0, 41.0), (99.0, 3.0)] {
                let a = flat.apply(x, y);
                let b = p.apply(x, y).unwrap();
                assert!((a.0 - b.0).abs() < 1e-2 && (a.1 - b.1).abs() < 1e-2, "depth {depth}: {a:?} vs {b:?}");
                // the projected world point lands in the same place
                let q = v.project(v.card_point(x, y, depth)).unwrap();
                assert!((q.0 - b.0).abs() < 1e-2 && (q.1 - b.1).abs() < 1e-2);
            }
        }
        assert!(matches!(c.layer_warp(0, 100, 50, 1.0), Some(Warp::Affine(_))), "straight turns keep the exact affine path");
    }

    #[test]
    fn panning_turns_the_scene_and_far_cards_converge() {
        let mut c = Camera::default();
        c.set_turn(TurnKey { frame: 0, pan: 20.0, tilt: 0.0, fov: DEFAULT_FOV });
        let Some(Warp::Projective(p)) = c.layer_warp(0, 100, 50, 0.0) else { panic!("a turned camera maps projectively") };
        // panning right moves the canvas centre left on the output
        let (x, y) = p.apply(50.0, 25.0).unwrap();
        assert!(x < 50.0 && (y - 25.0).abs() < 1e-3, "{x},{y}");
        // the card's right edge is further away than its left: its edges shrink to the right
        let left = p.apply(0.0, 50.0).unwrap().1 - p.apply(0.0, 0.0).unwrap().1;
        let right = p.apply(100.0, 50.0).unwrap().1 - p.apply(100.0, 0.0).unwrap().1;
        assert!(right < left, "{left} {right}");
        // tilting up moves the centre down
        let mut t = Camera::default();
        t.set_turn(TurnKey { frame: 0, pan: 0.0, tilt: 15.0, fov: DEFAULT_FOV });
        let (_, y) = t.layer_warp(0, 100, 50, 0.0).unwrap().apply(50.0, 25.0).unwrap();
        assert!(y > 25.0);
        // a wider lens shows the plane smaller
        let mut wide = Camera::default();
        wide.set_turn(TurnKey { frame: 0, pan: 0.0, tilt: 0.0, fov: 90.0 });
        let (x, _) = wide.layer_warp(0, 100, 50, 0.0).unwrap().apply(100.0, 25.0).unwrap();
        assert!(x < 100.0 && x > 50.0);
    }

    #[test]
    fn the_frame_outline_is_where_the_output_corners_meet_the_plane() {
        let mut c = Camera::default();
        c.set(CameraKey { frame: 0, x: 40.0, y: 30.0, zoom: 2.0, angle: 10.0 });
        let flat = c.frame_outline(0, 100, 50).unwrap();
        c.set_turn(TurnKey { frame: 0, pan: 15.0, tilt: -10.0, fov: 60.0 });
        let turned = c.frame_outline(0, 100, 50).unwrap();
        assert_ne!(flat, turned);
        // each corner of the turned outline films onto its output corner
        let p = c.view3d(0, 100, 50).plane(0.0);
        for ((x, y), want) in turned.iter().zip([(0.0, 0.0), (100.0, 0.0), (100.0, 50.0), (0.0, 50.0)]) {
            let (ox, oy) = p.apply(*x, *y).unwrap();
            assert!((ox - want.0).abs() < 1e-2 && (oy - want.1).abs() < 1e-2);
        }
        // a camera tilted up past the plane's edge sees no outline
        c.set_turn(TurnKey { frame: 0, pan: 0.0, tilt: 70.0, fov: 90.0 });
        assert!(c.frame_outline(0, 100, 50).is_none());
    }

    #[test]
    fn an_orbit_view_films_like_a_camera_put_at_its_eye() {
        // an orbit view standing in front of the plane, turned a little
        let o = View3d::orbit((100, 50), (100, 50), (50.0, 25.0, 0.0), 10.0, -5.0, 1.5, DEFAULT_FOV);
        let (x, y, zoom) = o.camera_position().unwrap();
        let mut c = Camera::default();
        c.set(CameraKey { frame: 0, x, y, zoom, angle: 0.0 });
        c.set_turn(TurnKey { frame: 0, pan: 10.0, tilt: -5.0, fov: DEFAULT_FOV });
        let v = c.view3d(0, 100, 50);
        for (px, py) in [(0.0, 0.0), (50.0, 25.0), (90.0, 40.0)] {
            let a = o.plane(0.5).apply(px, py).unwrap();
            let b = v.plane(0.5).apply(px, py).unwrap();
            assert!((a.0 - b.0).abs() < 1e-2 && (a.1 - b.1).abs() < 1e-2, "{a:?} {b:?}");
        }
        // the ray through the centre passes the point looked at
        let p = o.ray_point(50.0, 25.0, 1.5);
        assert!((p[0] - 50.0).abs() < 1e-6 && (p[1] - 25.0).abs() < 1e-6 && p[2].abs() < 1e-6);
        // from behind the plane there is no camera position
        let behind = View3d::orbit((100, 50), (100, 50), (50.0, 25.0, 0.0), 180.0, 0.0, 2.0, DEFAULT_FOV);
        assert!(behind.camera_position().is_none());
        let hostile = View3d::orbit((100, 50), (0, 0), (f32::NAN, f32::INFINITY, 1e30), f32::NAN, 1e9, -4.0, f32::NAN);
        assert!(hostile.eye.iter().all(|v| v.is_finite()) && hostile.focal.is_finite());
    }

    #[test]
    fn a_card_beside_a_turned_camera_is_clipped_not_flipped() {
        let mut c = Camera::default();
        // turned almost sideways: much of the drawing plane is behind the camera
        c.set_turn(TurnKey { frame: 0, pan: 80.0, tilt: 0.0, fov: 40.0 });
        let p = c.view3d(0, 100, 50).plane(0.0);
        assert!(p.apply(0.0, 25.0).is_none(), "the left edge is behind the camera");
        assert!(p.apply(100.0, 25.0).is_some());
    }

    #[test]
    fn turns_ease_sanitise_and_switch_the_camera_on() {
        let mut c = Camera { enabled: true, ..Camera::default() };
        assert!(!c.active());
        c.set_turn(TurnKey { frame: 10, pan: 0.0, tilt: 0.0, fov: 40.0 });
        c.set_turn(TurnKey { frame: 20, pan: 30.0, tilt: -10.0, fov: 80.0 });
        assert!(c.active());
        assert_eq!(c.turn_at(0).fov, 40.0);
        let mid = c.turn_at(15);
        assert!((mid.pan - 15.0).abs() < 1e-3 && (mid.tilt + 5.0).abs() < 1e-3);
        assert!((mid.fov - (40.0f32 * 80.0).sqrt()).abs() < 1e-2, "the lens eases in log space");
        assert!(c.turn_at(11).pan < 3.0, "eased");
        assert_eq!(c.turn_at(99).pan, 30.0);
        assert!(c.remove_turn(10) && !c.remove_turn(10));
        let s = Camera { turns: vec![TurnKey { frame: 3, pan: f32::NAN, tilt: 1e9, fov: -5.0 }; 4], ..Camera::default() }.sanitized(100, 50);
        assert_eq!(s.turns, [TurnKey { frame: 3, pan: 0.0, tilt: MAX_TILT, fov: MIN_FOV }]);
        // turn keys are saved only when there are some, and old files read without them
        let json = serde_json::to_string(&Camera::default()).unwrap();
        assert!(!json.contains("turns"));
        let back: Camera = serde_json::from_str(r#"{"enabled":true,"turns":[{"frame":2,"pan":5}]}"#).unwrap();
        assert_eq!(back.turns, [TurnKey { frame: 2, pan: 5.0, tilt: 0.0, fov: DEFAULT_FOV }]);
    }

    #[test]
    fn layers_blur_by_their_distance_from_the_focus() {
        let mut c = Camera { enabled: true, ..Camera::default() };
        assert!(c.defocus(0, 100, 50).is_none(), "sharp without focus keys");
        c.set_focus(FocusKey { frame: 0, depth: 1.0, blur: 10.0 });
        assert!(c.active());
        let d = c.defocus(0, 100, 50).unwrap();
        assert_eq!(d.radius(1.0), 0.0, "the focus is sharp");
        // the camera is 2 units from the focus: a card 1 unit away blurs 10·|1 − 2| / 1
        assert!((d.radius(0.0) - 10.0).abs() < 1e-3, "{}", d.radius(0.0));
        assert!((d.radius(3.0) - 5.0).abs() < 1e-3, "{}", d.radius(3.0));
        assert!(d.radius(MAX_DEPTH) < 10.0 && d.radius(MAX_DEPTH) > 9.0, "far away approaches the blur");
        assert!(d.radius(-0.9) <= MAX_FOCUS_BLUR, "very near is capped");
        // eased between keys, sanitised
        c.set_focus(FocusKey { frame: 10, depth: 3.0, blur: 0.0 });
        let mid = c.focus_at(5).unwrap();
        assert!((mid.depth - 2.0).abs() < 1e-3 && (mid.blur - 5.0).abs() < 1e-3);
        assert!(c.defocus(20, 100, 50).is_none(), "blur 0 is sharp");
        assert!(c.remove_focus(10) && !c.remove_focus(10));
        let s = Camera { focus: vec![FocusKey { frame: 2, depth: f32::NAN, blur: 1e9 }; 3], ..Camera::default() }.sanitized(100, 50);
        assert_eq!(s.focus, [FocusKey { frame: 2, depth: 0.0, blur: MAX_FOCUS_BLUR }]);
        let json = serde_json::to_string(&Camera::default()).unwrap();
        assert!(!json.contains("focus"));
    }

    #[test]
    fn hostile_views_never_produce_non_finite_points() {
        let mut c = Camera::default();
        c.set(CameraKey { frame: 0, x: 1e30, y: f32::NAN, zoom: f32::INFINITY, angle: 1e20 }.sanitized(100, 50));
        c.set_turn(TurnKey { frame: 0, pan: 1e9, tilt: f32::NAN, fov: 0.0 }.sanitized());
        let v = c.view3d(0, 100, 50);
        for depth in [MIN_DEPTH, 0.0, MAX_DEPTH, f32::NAN, f32::INFINITY] {
            let p = v.plane(depth);
            assert!(p.is_finite());
            for (x, y) in [(0.0, 0.0), (1e9, -1e9), (f32::NAN, 0.0)] {
                if let Some((a, b)) = p.apply(x, y) {
                    assert!(a.is_finite() && b.is_finite());
                }
            }
        }
        assert!(v.project([f64::NAN, 0.0, 0.0]).is_none());
    }
}
