//! Deformers: bend a layer's drawings without repainting them. A deformer has control points
//! laid on the drawing (its rest shape) and keyed positions for those points (its poses); at each
//! frame the drawing is warped so the rest shape lands on the pose. The pixels are never changed,
//! so deleting a deformer gives the drawing back as it was drawn.
//!
//! - **Bone:** a chain of joints. Each bone carries the drawing near it rigidly (turning about
//!   its joint, stretching along its length); between bones the pull is blended smoothly.
//! - **Curve:** a chain of cubic Bézier segments (point, handle, handle, point, …). The drawing
//!   near it follows the curve, keeping its distance across it.
//! - **Envelope:** a closed outline. The drawing inside follows the outline's points (mean value
//!   coordinates), fading out to nothing at `reach` outside it.
//!
//! Layers carry deformers in drawing space, before the layer's peg: a puppet's arm bends on its
//! bone and still swings on its peg. Everything is bounded: [`MAX_DEFORMERS`] per layer,
//! [`MAX_POINTS`] points, [`MAX_KEYS`] keys, and values are repaired on load.

use serde::{Deserialize, Serialize};

use crate::peg::{Ease, PegKey};

/// Most deformers on one layer.
pub const MAX_DEFORMERS: usize = 16;
/// Most control points of one deformer.
pub const MAX_POINTS: usize = 64;
/// Most keys of one deformer.
pub const MAX_KEYS: usize = 10_000;
/// Longest deformer name (characters).
pub const MAX_NAME: usize = 200;
/// Largest reach (pixels).
pub const MAX_REACH: f32 = 100_000.0;
/// Furthest a control point may sit from the canvas origin.
const MAX_COORD: f32 = 1.0e6;
/// Curve samples per Bézier segment when mapping.
const CURVE_STEPS: usize = 24;

/// What a deformer's points are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeformKind {
    Bone,
    Curve,
    Envelope,
}

impl DeformKind {
    pub const ALL: [DeformKind; 3] = [DeformKind::Bone, DeformKind::Curve, DeformKind::Envelope];

    /// Fewest points that make a deformer of this kind.
    pub fn min_points(self) -> usize {
        match self {
            DeformKind::Bone => 2,
            DeformKind::Curve => 4,
            DeformKind::Envelope => 3,
        }
    }

    /// Whether `n` points make one of these (a curve is 3k + 1 points).
    pub fn fits(self, n: usize) -> bool {
        n >= self.min_points() && n <= MAX_POINTS && (self != DeformKind::Curve || n % 3 == 1)
    }

    pub fn label(self) -> &'static str {
        match self {
            DeformKind::Bone => "Bone",
            DeformKind::Curve => "Curve",
            DeformKind::Envelope => "Envelope",
        }
    }
}

/// The points' positions at one frame; `ease` shapes the way to the next key.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeformKey {
    pub frame: u32,
    pub points: Vec<(f32, f32)>,
    #[serde(default)]
    pub ease: Ease,
}

/// One deformer on a layer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Deformer {
    /// Unique among the layer's deformers and kept for the deformer's life (poses name it by
    /// this, so removing or reordering others never points them at the wrong one). 0 until the
    /// layer gives it one ([`sanitize_stack`], `add_deformer`).
    #[serde(default)]
    pub id: u64,
    pub name: String,
    pub kind: DeformKind,
    /// The control points as laid on the drawing (drawing pixels).
    pub rest: Vec<(f32, f32)>,
    /// Posed points, sorted by frame; each has as many points as `rest`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<DeformKey>,
    /// How far from the deformer the drawing is pulled (pixels); 0: the whole drawing (an
    /// envelope: only what is inside it).
    #[serde(default)]
    pub reach: f32,
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn yes() -> bool {
    true
}

fn clean_point(p: (f32, f32)) -> (f32, f32) {
    let f = |v: f32| if v.is_finite() { v.clamp(-MAX_COORD, MAX_COORD) } else { 0.0 };
    (f(p.0), f(p.1))
}

fn clean_ease(e: Ease) -> Ease {
    PegKey { ease: e, ..PegKey::rest(0) }.sanitized().ease
}

impl Deformer {
    /// A new deformer resting (and posed) at `points`; `None` when they do not make one.
    pub fn new(name: &str, kind: DeformKind, points: Vec<(f32, f32)>) -> Option<Deformer> {
        if !kind.fits(points.len()) {
            return None;
        }
        Some(Deformer { id: 0, name: name.to_owned(), kind, rest: points, keys: Vec::new(), reach: 0.0, enabled: true }.sanitized())
    }

    /// Hostile-input repair: points finite and bounded, keys sorted and unique with the rest's
    /// point count (others dropped), a bounded name and reach. A deformer whose rest does not fit
    /// its kind comes back switched off with its points cut or padded to fit.
    pub fn sanitized(mut self) -> Deformer {
        self.name = self.name.chars().filter(|c| !c.is_control()).take(MAX_NAME).collect::<String>().trim().to_owned();
        self.rest.truncate(MAX_POINTS);
        self.rest = self.rest.into_iter().map(clean_point).collect();
        if !self.kind.fits(self.rest.len()) {
            self.enabled = false;
            while self.rest.len() < self.kind.min_points() {
                let last = self.rest.last().copied().unwrap_or((0.0, 0.0));
                self.rest.push((last.0 + 10.0, last.1));
            }
            if self.kind == DeformKind::Curve {
                let n = (self.rest.len() - 1) / 3 * 3 + 1;
                self.rest.truncate(n);
            }
        }
        let n = self.rest.len();
        let mut keys: Vec<DeformKey> = std::mem::take(&mut self.keys)
            .into_iter()
            .take(MAX_KEYS)
            .filter(|k| k.points.len() == n)
            .map(|k| DeformKey { frame: k.frame, points: k.points.into_iter().map(clean_point).collect(), ease: clean_ease(k.ease) })
            .collect();
        keys.sort_by_key(|k| k.frame);
        keys.dedup_by_key(|k| k.frame);
        self.keys = keys;
        self.reach = if self.reach.is_finite() { self.reach.clamp(0.0, MAX_REACH) } else { 0.0 };
        self
    }

    /// Set (or replace) the key at `frame`. Refused when the point count is wrong or the
    /// deformer is full.
    pub fn set_key(&mut self, frame: u32, points: Vec<(f32, f32)>, ease: Ease) -> bool {
        if points.len() != self.rest.len() {
            return false;
        }
        let k = DeformKey { frame, points: points.into_iter().map(clean_point).collect(), ease: clean_ease(ease) };
        match self.keys.binary_search_by_key(&frame, |k| k.frame) {
            Ok(i) => {
                if let Some(slot) = self.keys.get_mut(i) {
                    *slot = k;
                }
            }
            Err(i) => {
                if self.keys.len() >= MAX_KEYS {
                    return false;
                }
                self.keys.insert(i, k);
            }
        }
        true
    }

    /// Remove the key at `frame`; whether there was one.
    pub fn remove_key(&mut self, frame: u32) -> bool {
        let before = self.keys.len();
        self.keys.retain(|k| k.frame != frame);
        before != self.keys.len()
    }

    /// The posed points at `frame`: the rest without keys, held before the first and after the
    /// last key, eased between keys.
    pub fn points_at(&self, frame: u32) -> Vec<(f32, f32)> {
        let Some(first) = self.keys.first() else { return self.rest.clone() };
        if frame <= first.frame {
            return first.points.clone();
        }
        let i = self.keys.partition_point(|k| k.frame <= frame);
        let (Some(a), Some(b)) = (i.checked_sub(1).and_then(|j| self.keys.get(j)), self.keys.get(i)) else {
            return self.keys.last().map(|k| k.points.clone()).unwrap_or_default();
        };
        let t = a.ease.apply((frame - a.frame) as f32 / b.frame.saturating_sub(a.frame).max(1) as f32);
        a.points.iter().zip(&b.points).map(|(p, q)| (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t)).collect()
    }

    /// Whether the deformer moves anything at `frame`.
    pub fn is_active(&self, frame: u32) -> bool {
        self.enabled && self.kind.fits(self.rest.len()) && {
            let posed = self.points_at(frame);
            posed.iter().zip(&self.rest).any(|(p, r)| (p.0 - r.0).abs() > 1e-3 || (p.1 - r.1).abs() > 1e-3)
        }
    }

    /// The point map at `frame` (drawing pixels → drawing pixels).
    pub fn map_at(&self, frame: u32) -> PointMap {
        let posed = self.points_at(frame);
        let reach = self.reach;
        match self.kind {
            DeformKind::Bone => PointMap::Bone(Bones::new(&self.rest, &posed), reach),
            DeformKind::Curve => PointMap::Curve(Polyline::bezier(&self.rest), Polyline::bezier(&posed), reach),
            DeformKind::Envelope => PointMap::Envelope(self.rest.clone(), posed, reach),
        }
    }
}

/// A deformer's map at one frame, ready to apply to many points.
#[derive(Clone, Debug)]
pub enum PointMap {
    Bone(Bones, f32),
    Curve(Polyline, Polyline, f32),
    Envelope(Vec<(f32, f32)>, Vec<(f32, f32)>, f32),
}

/// How strongly a point `d` pixels from a deformer is pulled: fully up to half the reach, then
/// smoothly down to nothing at the reach (everything, with no reach).
fn falloff(d: f32, reach: f32) -> f32 {
    if reach <= 0.0 {
        return 1.0;
    }
    let t = ((d / reach - 0.5) * 2.0).clamp(0.0, 1.0);
    1.0 - t * t * (3.0 - 2.0 * t)
}

impl PointMap {
    pub fn apply(&self, x: f32, y: f32) -> (f32, f32) {
        let to = match self {
            PointMap::Bone(b, reach) => {
                let (to, d) = b.apply((x, y));
                (to, falloff(d, *reach))
            }
            PointMap::Curve(rest, posed, reach) => {
                let Some((s, v, d)) = rest.project((x, y)) else { return (x, y) };
                (posed.place(s, v), falloff(d, *reach))
            }
            PointMap::Envelope(rest, posed, reach) => {
                let Some(l) = mean_value(rest, (x, y)) else { return (x, y) };
                let mut to = (0.0, 0.0);
                for (w, p) in l.iter().zip(posed) {
                    to.0 += w * p.0;
                    to.1 += w * p.1;
                }
                // an envelope pulls what it holds, and what is outside only within its reach
                let w = if inside(rest, (x, y)) {
                    1.0
                } else if *reach <= 0.0 {
                    0.0
                } else {
                    // falloff is full to half its span and gone at its end: span 2R starting R in
                    falloff(outline_distance(rest, (x, y)) + reach, reach * 2.0)
                };
                (to, w)
            }
        };
        let ((tx, ty), w) = to;
        (x + (tx - x) * w, y + (ty - y) * w)
    }
}

/// A bone chain's rigid maps (one per bone), for blending.
#[derive(Clone, Debug)]
pub struct Bones {
    /// (rest start, rest end, posed start, posed end) per bone.
    bones: Vec<[(f32, f32); 4]>,
}

impl Bones {
    fn new(rest: &[(f32, f32)], posed: &[(f32, f32)]) -> Bones {
        Bones { bones: rest.windows(2).zip(posed.windows(2)).map(|(r, p)| [r[0], r[1], p[0], p[1]]).collect() }
    }

    /// Where `q` goes and its distance from the nearest rest bone.
    fn apply(&self, q: (f32, f32)) -> ((f32, f32), f32) {
        let (mut sum, mut wsum, mut nearest) = ((0.0f32, 0.0f32), 0.0f32, f32::MAX);
        for &[a, b, pa, pb] in &self.bones {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len = (dx * dx + dy * dy).sqrt();
            if len < 1e-3 {
                continue;
            }
            let (ux, uy) = (dx / len, dy / len);
            let (rx, ry) = (q.0 - a.0, q.1 - a.1);
            let (u, v) = (rx * ux + ry * uy, -rx * uy + ry * ux);
            let (pdx, pdy) = (pb.0 - pa.0, pb.1 - pa.1);
            let plen = (pdx * pdx + pdy * pdy).sqrt();
            let (pux, puy) = if plen < 1e-3 { (ux, uy) } else { (pdx / plen, pdy / plen) };
            // stretch only along the bone itself; beyond its ends the drawing is carried along
            let s = plen / len;
            let u2 = if u < 0.0 {
                u
            } else if u > len {
                u + (s - 1.0) * len
            } else {
                u * s
            };
            let to = (pa.0 + u2 * pux - v * puy, pa.1 + u2 * puy + v * pux);
            let d = ((u - u.clamp(0.0, len)).powi(2) + v * v).sqrt();
            nearest = nearest.min(d);
            // smooth, steep weights: each bone owns what is near it, joints blend
            let w = 1.0 / (1.0 + d * d / 64.0).powi(2);
            sum = (sum.0 + to.0 * w, sum.1 + to.1 * w);
            wsum += w;
        }
        if wsum <= 0.0 || !sum.0.is_finite() || !sum.1.is_finite() {
            return (q, f32::MAX);
        }
        ((sum.0 / wsum, sum.1 / wsum), nearest)
    }
}

/// A sampled curve with its arc length at each sample.
#[derive(Clone, Debug)]
pub struct Polyline {
    pts: Vec<(f32, f32)>,
    /// Arc length at each point, from 0.
    at: Vec<f32>,
}

impl Polyline {
    fn bezier(ctrl: &[(f32, f32)]) -> Polyline {
        let mut pts = Vec::new();
        for seg in ctrl.windows(4).step_by(3) {
            let [p0, p1, p2, p3] = [seg[0], seg[1], seg[2], seg[3]];
            let start = if pts.is_empty() { 0 } else { 1 };
            for k in start..=CURVE_STEPS {
                let t = k as f32 / CURVE_STEPS as f32;
                let u = 1.0 - t;
                let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                pts.push((a * p0.0 + b * p1.0 + c * p2.0 + d * p3.0, a * p0.1 + b * p1.1 + c * p2.1 + d * p3.1));
            }
        }
        let mut at = Vec::with_capacity(pts.len());
        let mut total = 0.0;
        let mut prev: Option<(f32, f32)> = None;
        for p in &pts {
            if let Some(q) = prev {
                total += ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt();
            }
            at.push(total);
            prev = Some(*p);
        }
        Polyline { pts, at }
    }

    fn length(&self) -> f32 {
        self.at.last().copied().unwrap_or(0.0)
    }

    /// The nearest place on the curve to `q`: (fraction of the length — below 0 or above 1 past
    /// the ends —, signed distance across, distance), or `None` for a curve of no length.
    fn project(&self, q: (f32, f32)) -> Option<(f32, f32, f32)> {
        let total = self.length();
        if total < 1e-3 {
            return None;
        }
        let mut best: Option<(f32, f32, f32)> = None;
        let last = self.pts.len().saturating_sub(2);
        for (i, w) in self.pts.windows(2).enumerate() {
            let (a, b) = (w[0], w[1]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len = (dx * dx + dy * dy).sqrt();
            if len < 1e-6 {
                continue;
            }
            let (ux, uy) = (dx / len, dy / len);
            let (rx, ry) = (q.0 - a.0, q.1 - a.1);
            let raw = rx * ux + ry * uy;
            // the first and last pieces run on past the ends of the curve
            let lo = if i == 0 { f32::MIN } else { 0.0 };
            let hi = if i == last { f32::MAX } else { len };
            let u = raw.clamp(lo, hi);
            let v = -rx * uy + ry * ux;
            let d = ((raw - u).powi(2) + v * v).sqrt() + (u - u.clamp(0.0, len)).abs();
            let s = (self.at.get(i).copied().unwrap_or(0.0) + u) / total;
            if best.is_none_or(|(_, _, bd)| d < bd) {
                best = Some((s, v, d));
            }
        }
        best
    }

    /// The point at fraction `s` of the length (running on past the ends), `v` across.
    fn place(&self, s: f32, v: f32) -> (f32, f32) {
        let total = self.length();
        let n = self.pts.len();
        let (Some(first), true) = (self.pts.first(), n >= 2 && total >= 1e-3) else {
            return self.pts.first().map(|p| (p.0, p.1 + v)).unwrap_or((0.0, v));
        };
        let want = s * total;
        let i = self.at.partition_point(|a| *a <= want).clamp(1, n - 1) - 1;
        let (a, b) = (self.pts.get(i).copied().unwrap_or(*first), self.pts.get(i + 1).copied().unwrap_or(*first));
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = (dx * dx + dy * dy).sqrt().max(1e-6);
        let (ux, uy) = (dx / len, dy / len);
        let u = want - self.at.get(i).copied().unwrap_or(0.0);
        (a.0 + u * ux - v * uy, a.1 + u * uy + v * ux)
    }
}

/// Mean value coordinates of `q` in the closed polygon `poly` (weights summing to 1); a point on
/// a corner or an edge gets those corners alone. `None` for a degenerate polygon.
pub fn mean_value(poly: &[(f32, f32)], q: (f32, f32)) -> Option<Vec<f32>> {
    let n = poly.len();
    if n < 3 {
        return None;
    }
    let s: Vec<(f32, f32)> = poly.iter().map(|p| (p.0 - q.0, p.1 - q.1)).collect();
    let r: Vec<f32> = s.iter().map(|v| (v.0 * v.0 + v.1 * v.1).sqrt()).collect();
    let mut w = vec![0.0f32; n];
    if let Some(i) = r.iter().position(|d| *d < 1e-4) {
        w[i] = 1.0;
        return Some(w);
    }
    let mut tan_half = vec![0.0f32; n];
    for i in 0..n {
        let j = (i + 1) % n;
        let cross = s[i].0 * s[j].1 - s[i].1 * s[j].0;
        let dot = s[i].0 * s[j].0 + s[i].1 * s[j].1;
        let a = cross.atan2(dot);
        if (a.abs() - std::f32::consts::PI).abs() < 1e-4 {
            // on an edge: shared between its two ends by distance
            let t = r[i] / (r[i] + r[j]);
            w[i] = 1.0 - t;
            w[j] = t;
            return Some(w);
        }
        tan_half[i] = (a / 2.0).tan();
    }
    for i in 0..n {
        w[i] = (tan_half[(i + n - 1) % n] + tan_half[i]) / r[i];
    }
    let sum: f32 = w.iter().sum();
    if !sum.is_finite() || sum.abs() < 1e-12 {
        return None;
    }
    for v in &mut w {
        *v /= sum;
    }
    w.iter().all(|v| v.is_finite()).then_some(w)
}

fn inside(poly: &[(f32, f32)], q: (f32, f32)) -> bool {
    let mut c = false;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a.1 > q.1) != (b.1 > q.1) && q.0 < (b.0 - a.0) * (q.1 - a.1) / (b.1 - a.1) + a.0 {
            c = !c;
        }
    }
    c
}

fn outline_distance(poly: &[(f32, f32)], q: (f32, f32)) -> f32 {
    let n = poly.len();
    (0..n)
        .map(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let l2 = dx * dx + dy * dy;
            let t = if l2 < 1e-9 { 0.0 } else { (((q.0 - a.0) * dx + (q.1 - a.1) * dy) / l2).clamp(0.0, 1.0) };
            ((q.0 - a.0 - t * dx).powi(2) + (q.1 - a.1 - t * dy).powi(2)).sqrt()
        })
        .fold(f32::MAX, f32::min)
}

/// A fingerprint of what the deformers of `stack` do at `frame` (kinds, reaches and posed and
/// rest points), or `None` when none moves anything: two frames with the same fingerprint bend
/// a drawing the same way.
pub fn signature(stack: &[Deformer], frame: u32) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let mut any = false;
    for d in stack.iter().take(MAX_DEFORMERS).filter(|d| d.is_active(frame)) {
        any = true;
        d.kind.hash(&mut h);
        d.reach.to_bits().hash(&mut h);
        for p in d.rest.iter().chain(d.points_at(frame).iter()) {
            (p.0.to_bits(), p.1.to_bits()).hash(&mut h);
        }
    }
    any.then(|| h.finish())
}

/// A drawing's revision: changes whenever any of its tiles is painted, added or removed.
pub fn revision(s: &tooncraft_raster::Surface) -> u64 {
    s.tiles().map(|(i, t)| t.revision() ^ (i as u64).rotate_left(48)).fold(s.tile_count() as u64, |a, r| a.wrapping_mul(31).wrapping_add(r))
}

/// What a cached bend was made from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BendKey {
    pub layer: u64,
    pub drawing: u64,
    pub revision: u64,
    pub pose: u64,
}

/// Most bent drawings kept, and most bytes of tiles they may hold.
const BEND_ENTRIES: usize = 24;
const BEND_BYTES: u64 = 384 << 20;

/// A small cache of bent drawings, newest last. Cloning a project gives the clone an empty cache
/// (bends are cheap to remake and a clone may change). A poisoned lock just skips the cache.
#[derive(Default)]
pub struct BendCache {
    entries: std::sync::Mutex<Vec<(BendKey, tooncraft_raster::Surface)>>,
    failures: std::sync::atomic::AtomicU64,
}

impl Clone for BendCache {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl std::fmt::Debug for BendCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BendCache")
    }
}

impl BendCache {
    pub fn get(&self, key: &BendKey) -> Option<tooncraft_raster::Surface> {
        let mut e = self.entries.lock().ok()?;
        let i = e.iter().position(|(k, _)| k == key)?;
        let hit = e.remove(i);
        let s = hit.1.clone();
        e.push(hit);
        Some(s)
    }

    pub fn put(&self, key: BendKey, s: tooncraft_raster::Surface) {
        let Ok(mut e) = self.entries.lock() else { return };
        e.retain(|(k, _)| !(k.layer == key.layer && k.drawing == key.drawing && k.pose == key.pose));
        e.push((key, s));
        while e.len() > BEND_ENTRIES || (e.len() > 1 && e.iter().map(|(_, s)| s.memory_bytes()).sum::<u64>() > BEND_BYTES) {
            e.remove(0);
        }
    }

    pub fn failed(&self) {
        self.failures.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn failures(&self) -> u64 {
        self.failures.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// How many bends are kept (tests).
    pub fn len(&self) -> usize {
        self.entries.lock().map(|e| e.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Every active deformer of `stack` at `frame`, applied in order, as one map; `None` when none
/// moves anything.
pub fn stack_map(stack: &[Deformer], frame: u32) -> Option<impl Fn(f32, f32) -> (f32, f32) + use<>> {
    let maps: Vec<PointMap> = stack.iter().take(MAX_DEFORMERS).filter(|d| d.is_active(frame)).map(|d| d.map_at(frame)).collect();
    if maps.is_empty() {
        return None;
    }
    Some(move |x: f32, y: f32| maps.iter().fold((x, y), |p, m| m.apply(p.0, p.1)))
}

/// Repair a layer's deformer stack (file loading): bounded, each repaired, and every deformer
/// with a unique id (the first holder of an id keeps it; others get new ones).
pub fn sanitize_stack(stack: Vec<Deformer>) -> Vec<Deformer> {
    let mut out: Vec<Deformer> = stack.into_iter().take(MAX_DEFORMERS).map(Deformer::sanitized).collect();
    give_ids(&mut out);
    out
}

/// Give every deformer of a stack without a unique id a new one, past the largest in use.
pub fn give_ids(stack: &mut [Deformer]) {
    let mut seen: Vec<u64> = Vec::new();
    let mut next = stack.iter().map(|d| d.id).max().unwrap_or(0);
    for d in stack.iter_mut() {
        if d.id == 0 || seen.contains(&d.id) {
            next = next.saturating_add(1);
            d.id = next;
        }
        seen.push(d.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).abs() < 0.75 && (a.1 - b.1).abs() < 0.75
    }

    #[test]
    fn a_bone_chain_turns_the_far_end_about_its_joint() {
        // two bones along x: 0 → 100 → 200; pose the second turned down 90°
        let mut d = Deformer::new("Arm", DeformKind::Bone, vec![(0.0, 0.0), (100.0, 0.0), (200.0, 0.0)]).unwrap();
        assert!(!d.is_active(0), "a deformer at rest moves nothing");
        assert!(d.set_key(5, vec![(0.0, 0.0), (100.0, 0.0), (100.0, 100.0)], Ease::Linear));
        assert!(!d.set_key(5, vec![(0.0, 0.0)], Ease::Linear), "wrong point count");
        let m = d.map_at(5);
        assert!(close(m.apply(20.0, 0.0), (20.0, 0.0)), "near the first bone: stays");
        assert!(close(m.apply(190.0, 0.0), (100.0, 90.0)), "near the end of the second: turned down {:?}", m.apply(190.0, 0.0));
        // a point 10 px above the second bone ends up 10 px to its right once turned
        assert!(close(m.apply(170.0, -10.0), (110.0, 70.0)), "{:?}", m.apply(170.0, -10.0));
        // held before the only key
        assert_eq!(d.points_at(0), d.points_at(5));
        assert!(d.is_active(9));
        // reach: far away, nothing moves
        d.reach = 30.0;
        assert!(close(d.map_at(5).apply(190.0, 300.0), (190.0, 300.0)));
    }

    #[test]
    fn keys_are_eased_between_and_a_stretched_bone_stretches() {
        let mut d = Deformer::new("B", DeformKind::Bone, vec![(0.0, 0.0), (100.0, 0.0)]).unwrap();
        d.set_key(0, vec![(0.0, 0.0), (100.0, 0.0)], Ease::Linear);
        d.set_key(10, vec![(0.0, 0.0), (200.0, 0.0)], Ease::Linear);
        assert!(close(d.points_at(5)[1], (150.0, 0.0)));
        assert!(close(d.map_at(10).apply(50.0, 0.0), (100.0, 0.0)), "the middle of the bone moves to the middle");
        assert!(close(d.map_at(10).apply(120.0, 0.0), (220.0, 0.0)), "past the end: carried, not stretched");
        assert!(d.remove_key(10) && !d.remove_key(10));
    }

    #[test]
    fn a_curve_carries_the_drawing_along_and_across_it() {
        // a straight curve along x, posed as a straight curve along y
        let rest = vec![(0.0, 0.0), (33.0, 0.0), (66.0, 0.0), (100.0, 0.0)];
        let mut d = Deformer::new("Tail", DeformKind::Curve, rest).unwrap();
        assert!(Deformer::new("x", DeformKind::Curve, vec![(0.0, 0.0); 5]).is_none(), "3k + 1 points");
        d.set_key(0, vec![(0.0, 0.0), (0.0, 33.0), (0.0, 66.0), (0.0, 100.0)], Ease::Linear);
        let m = d.map_at(0);
        assert!(close(m.apply(50.0, 0.0), (0.0, 50.0)), "{:?}", m.apply(50.0, 0.0));
        // 10 px on the −y side of the rest curve is 10 px on the +x side of the posed one
        assert!(close(m.apply(50.0, -10.0), (10.0, 50.0)), "{:?}", m.apply(50.0, -10.0));
        assert!(close(m.apply(120.0, 0.0), (0.0, 120.0)), "past the end it runs on {:?}", m.apply(120.0, 0.0));
    }

    #[test]
    fn an_envelope_moves_what_is_inside_and_leaves_the_outside() {
        let sq = vec![(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)];
        let mut d = Deformer::new("Body", DeformKind::Envelope, sq.clone()).unwrap();
        let w = mean_value(&sq, (50.0, 50.0)).unwrap();
        assert!(w.iter().all(|v| (v - 0.25).abs() < 1e-4));
        assert_eq!(mean_value(&sq, (0.0, 0.0)).unwrap()[0], 1.0, "a corner");
        let e = mean_value(&sq, (50.0, 0.0)).unwrap();
        assert!((e[0] - 0.5).abs() < 1e-3 && (e[1] - 0.5).abs() < 1e-3, "an edge {e:?}");
        // shift the whole outline right by 30
        d.set_key(0, sq.iter().map(|p| (p.0 + 30.0, p.1)).collect(), Ease::Linear);
        let m = d.map_at(0);
        assert!(close(m.apply(50.0, 50.0), (80.0, 50.0)));
        assert!(close(m.apply(300.0, 50.0), (300.0, 50.0)), "outside, no reach: stays");
        d.reach = 50.0;
        assert!(d.map_at(0).apply(110.0, 50.0).0 > 125.0, "just outside, within reach: pulled");
        assert!(close(d.map_at(0).apply(170.0, 50.0), (170.0, 50.0)), "past the reach: stays");
    }

    #[test]
    fn hostile_deformers_are_repaired() {
        let d = Deformer {
            id: 0,
            name: "\u{7}n".repeat(500),
            kind: DeformKind::Curve,
            rest: vec![(f32::NAN, f32::INFINITY); 6],
            keys: vec![
                DeformKey { frame: 3, points: vec![(1.0, 1.0); 3], ease: Ease::Linear },
                DeformKey { frame: 2, points: vec![(f32::NAN, 0.0); 4], ease: Ease::Curve { x1: f32::NAN, y1: 9.0, x2: 2.0, y2: 0.0 } },
                DeformKey { frame: 2, points: vec![(1.0, 1.0); 4], ease: Ease::Linear },
            ],
            reach: f32::NEG_INFINITY,
            enabled: true,
        }
        .sanitized();
        assert_eq!(d.name.chars().count(), MAX_NAME);
        assert!(!d.enabled, "six points are no curve: kept, switched off");
        assert_eq!(d.rest.len(), 4);
        assert!(d.rest.iter().all(|p| p.0.is_finite() && p.1.is_finite()));
        assert_eq!(d.keys.len(), 1, "wrong counts dropped, duplicates merged");
        assert!(d.keys[0].points.iter().all(|p| p.0.is_finite()));
        assert_eq!(d.reach, 0.0);
        assert!(stack_map(&[d], 0).is_none(), "a switched-off deformer moves nothing");
        let many = sanitize_stack(vec![Deformer::new("b", DeformKind::Bone, vec![(0.0, 0.0), (1.0, 0.0)]).unwrap(); MAX_DEFORMERS * 3]);
        assert_eq!(many.len(), MAX_DEFORMERS);
        let mut ids: Vec<u64> = many.iter().map(|d| d.id).collect();
        ids.dedup();
        assert_eq!(ids.len(), MAX_DEFORMERS, "every deformer gets its own id");
        assert!(ids.iter().all(|i| *i > 0));
        // a bone of no length is skipped, not divided by
        let mut z = Deformer::new("z", DeformKind::Bone, vec![(5.0, 5.0), (5.0, 5.0)]).unwrap();
        z.set_key(0, vec![(5.0, 5.0), (50.0, 5.0)], Ease::Linear);
        assert_eq!(z.map_at(0).apply(1.0, 2.0), (1.0, 2.0));
    }
}
