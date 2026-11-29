//! Projective maps for planes seen by a turned 3D camera: a layer card that the camera pans or
//! tilts away from is no longer a parallelogram on screen, so the multiplane camera's affine map
//! becomes a 3×3 homography. [`Warp`] is either kind; the affine one keeps its exact, faster path.

use crate::select::Affine;

/// `(x', y') = (m₀x + m₁y + m₂, m₃x + m₄y + m₅) / w` with `w = m₆x + m₇y + m₈`; a point is in
/// front of the camera when `w` is at least [`Projective::near`] (the map's units of distance).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Projective {
    /// Row-major 3×3 matrix.
    pub m: [f64; 9],
    /// Nearest `w` that is still drawn (closer points are behind the near plane).
    pub near: f64,
}

/// Largest absolute coordinate a projected point may have; beyond it the point counts as off to
/// infinity (keeps the pixel loops bounded).
const FAR_COORD: f64 = 1.0e7;

impl Projective {
    pub fn from_affine(a: &Affine) -> Projective {
        let m = [a.a as f64, a.b as f64, a.tx as f64, a.c as f64, a.d as f64, a.ty as f64, 0.0, 0.0, 1.0];
        Projective { m, near: 0.0 }
    }

    /// The `w` of `(x, y)`: its distance in front of the camera, in the map's units.
    pub fn depth(&self, x: f32, y: f32) -> f64 {
        let m = &self.m;
        m[6] * x as f64 + m[7] * y as f64 + m[8]
    }

    /// Where `(x, y)` lands; `None` when it is behind the near plane or off to infinity.
    pub fn apply(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        let m = &self.m;
        let (x, y) = (x as f64, y as f64);
        let w = m[6] * x + m[7] * y + m[8];
        if w.is_nan() || w < self.near || w <= 0.0 {
            return None;
        }
        let (u, v) = ((m[0] * x + m[1] * y + m[2]) / w, (m[3] * x + m[4] * y + m[5]) / w);
        (u.abs() < FAR_COORD && v.abs() < FAR_COORD).then_some((u as f32, v as f32))
    }

    /// Apply `first`, then `self`.
    pub fn after(&self, first: &Affine) -> Projective {
        let f = Projective::from_affine(first);
        Projective { m: mul(&self.m, &f.m), near: self.near }
    }

    /// Apply `self`, then `next`.
    pub fn then(&self, next: &Affine) -> Projective {
        let n = Projective::from_affine(next);
        Projective { m: mul(&n.m, &self.m), near: self.near }
    }

    /// The exact inverse (not rescaled, so the third coordinate of `inverse · (x, y, 1)` is
    /// `1 / w` of the source point); `None` when singular or not finite.
    pub fn inverse(&self) -> Option<[f64; 9]> {
        let m = &self.m;
        let c = [
            m[4] * m[8] - m[5] * m[7],
            m[2] * m[7] - m[1] * m[8],
            m[1] * m[5] - m[2] * m[4],
            m[5] * m[6] - m[3] * m[8],
            m[0] * m[8] - m[2] * m[6],
            m[2] * m[3] - m[0] * m[5],
            m[3] * m[7] - m[4] * m[6],
            m[1] * m[6] - m[0] * m[7],
            m[0] * m[4] - m[1] * m[3],
        ];
        let det = m[0] * c[0] + m[1] * c[3] + m[2] * c[6];
        if !det.is_finite() || det.abs() < 1e-12 {
            return None;
        }
        let inv = c.map(|v| v / det);
        inv.iter().all(|v| v.is_finite()).then_some(inv)
    }

    pub fn is_finite(&self) -> bool {
        self.m.iter().all(|v| v.is_finite()) && self.near.is_finite()
    }

    /// The affine map this is, when its bottom row is `(0, 0, 1)` up to `eps` and nothing is
    /// behind the near plane.
    pub fn as_affine(&self, eps: f64) -> Option<Affine> {
        let m = &self.m;
        if m[6].abs() > eps || m[7].abs() > eps || m[8] <= 0.0 || !self.is_finite() || self.near > m[8] {
            return None;
        }
        let s = 1.0 / m[8];
        Some(Affine { a: (m[0] * s) as f32, b: (m[1] * s) as f32, tx: (m[2] * s) as f32, c: (m[3] * s) as f32, d: (m[4] * s) as f32, ty: (m[5] * s) as f32 })
    }

    /// Entry by entry, `t` of the way from `self` to `b` (both scaled to `m₈ = 1` first): a
    /// motion-blur sample between two frames' maps.
    pub fn lerp(&self, b: &Projective, t: f32) -> Projective {
        let (x, y) = (normalised(self), normalised(b));
        let t = t as f64;
        let mut m = [0.0; 9];
        for i in 0..9 {
            m[i] = x[i] + (y[i] - x[i]) * t;
        }
        // the near plane scales with the normalisation of the first map
        let near = if self.m[8].abs() > 1e-12 { self.near / self.m[8].abs() } else { self.near };
        Projective { m, near }
    }
}

fn normalised(p: &Projective) -> [f64; 9] {
    // divide by |m₈| so the sign of w (in front or behind) is kept
    if p.m[8].abs() > 1e-12 { p.m.map(|v| v / p.m[8].abs()) } else { p.m }
}

fn mul(a: &[f64; 9], b: &[f64; 9]) -> [f64; 9] {
    let mut out = [0.0; 9];
    for r in 0..3 {
        for c in 0..3 {
            out[r * 3 + c] = a[r * 3] * b[c] + a[r * 3 + 1] * b[3 + c] + a[r * 3 + 2] * b[6 + c];
        }
    }
    out
}

/// How a picture is placed on the output: an affine map, or a projective one for a turned camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Warp {
    Affine(Affine),
    Projective(Projective),
}

impl Warp {
    pub const IDENTITY: Warp = Warp::Affine(Affine::IDENTITY);

    /// The simplest form: a projective map that is affine becomes [`Warp::Affine`].
    pub fn simplified(self) -> Warp {
        match self {
            Warp::Projective(p) => p.as_affine(1e-12).map(Warp::Affine).unwrap_or(self),
            a => a,
        }
    }

    /// Within `eps` of the identity (a pure copy).
    pub fn is_identity(&self, eps: f32) -> bool {
        matches!(self, Warp::Affine(a) if a.is_identity(eps))
    }

    /// Apply `first`, then `self`.
    pub fn after(&self, first: &Affine) -> Warp {
        match self {
            Warp::Affine(a) => Warp::Affine(first.then(a)),
            Warp::Projective(p) => Warp::Projective(p.after(first)),
        }
    }

    /// Apply `self`, then `next`.
    pub fn then(&self, next: &Affine) -> Warp {
        match self {
            Warp::Affine(a) => Warp::Affine(a.then(next)),
            Warp::Projective(p) => Warp::Projective(p.then(next)),
        }
    }

    pub fn apply(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        match self {
            Warp::Affine(a) => Some(a.apply(x, y)),
            Warp::Projective(p) => p.apply(x, y),
        }
    }

    /// `t` of the way from `self` to `b` (a motion-blur sample).
    pub fn lerp(&self, b: &Warp, t: f32) -> Warp {
        match (self, b) {
            (Warp::Affine(a), Warp::Affine(b)) => {
                let l = |x: f32, y: f32| x + (y - x) * t;
                Warp::Affine(Affine { a: l(a.a, b.a), b: l(a.b, b.b), c: l(a.c, b.c), d: l(a.d, b.d), tx: l(a.tx, b.tx), ty: l(a.ty, b.ty) })
            }
            (a, b) => Warp::Projective(a.projective().lerp(&b.projective(), t)),
        }
    }

    /// Nearly the same map (every entry within `1e-4` after normalising).
    pub fn same(&self, b: &Warp) -> bool {
        let (x, y) = (normalised(&self.projective()), normalised(&b.projective()));
        x.iter().zip(y.iter()).all(|(a, b)| (a - b).abs() < 1e-4)
    }

    pub fn projective(&self) -> Projective {
        match self {
            Warp::Affine(a) => Projective::from_affine(a),
            Warp::Projective(p) => *p,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn affine_round_trips_and_composes() {
        let a = Affine::about((10.0, 5.0), 3.0, -2.0, 2.0, 0.5, 0.3);
        let p = Projective::from_affine(&a);
        let (x, y) = a.apply(7.0, 9.0);
        let q = p.apply(7.0, 9.0).unwrap();
        assert!((q.0 - x).abs() < 1e-4 && (q.1 - y).abs() < 1e-4);
        assert!(matches!(Warp::Projective(p).simplified(), Warp::Affine(_)));
        let b = Affine::translate(4.0, 1.0);
        let after = p.after(&b).apply(1.0, 1.0).unwrap();
        let want = b.then(&a).apply(1.0, 1.0);
        assert!((after.0 - want.0).abs() < 1e-4 && (after.1 - want.1).abs() < 1e-4);
        let then = p.then(&b).apply(1.0, 1.0).unwrap();
        let want = a.then(&b).apply(1.0, 1.0);
        assert!((then.0 - want.0).abs() < 1e-4 && (then.1 - want.1).abs() < 1e-4);
    }

    #[test]
    fn inverse_carries_one_over_w() {
        let p = Projective { m: [2.0, 0.0, 1.0, 0.0, 2.0, 3.0, 0.001, 0.0, 1.0], near: 0.01 };
        let inv = p.inverse().unwrap();
        let (x, y) = (100.0f32, 40.0f32);
        let w = p.depth(x, y);
        let (u, v) = p.apply(x, y).unwrap();
        let (u, v) = (u as f64, v as f64);
        let back = [inv[0] * u + inv[1] * v + inv[2], inv[3] * u + inv[4] * v + inv[5], inv[6] * u + inv[7] * v + inv[8]];
        assert!((back[2] - 1.0 / w).abs() < 1e-6);
        assert!((back[0] / back[2] - x as f64).abs() < 1e-3);
    }

    #[test]
    fn points_behind_the_near_plane_do_not_land() {
        let p = Projective { m: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.01, 0.0, 1.0], near: 0.5 };
        assert!(p.apply(0.0, 0.0).is_some());
        assert!(p.apply(-60.0, 0.0).is_none(), "w = 0.4 is nearer than the near plane");
        assert!(p.apply(-200.0, 0.0).is_none(), "behind the camera");
        assert!(Warp::Projective(p).simplified() == Warp::Projective(p), "not affine");
        let nan = Projective { m: [f64::NAN; 9], near: 0.0 };
        assert!(nan.apply(1.0, 1.0).is_none() && nan.inverse().is_none());
        assert!(Projective { m: [0.0; 9], near: 0.0 }.inverse().is_none());
    }

    #[test]
    fn lerp_keeps_the_ends_and_same_compares_scaled_maps() {
        let a = Warp::Projective(Projective { m: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.001, 0.0, 1.0], near: 0.1 });
        let b = Warp::Projective(Projective { m: [4.0, 0.0, 8.0, 0.0, 4.0, 0.0, 0.0, 0.0, 2.0], near: 0.1 });
        assert!(a.lerp(&b, 0.0).same(&a));
        assert!(a.lerp(&b, 1.0).same(&b));
        let twice = Warp::Projective(Projective { m: [2.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.002, 0.0, 2.0], near: 0.2 });
        assert!(a.same(&twice));
        assert!(!a.same(&b));
    }
}
