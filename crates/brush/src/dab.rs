//! One brush imprint and its coverage function.

use crate::{BrushKind, Grain};

/// One imprint of the brush.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dab {
    pub x: f32,
    pub y: f32,
    /// Radius in pixels.
    pub radius: f32,
    /// Peak coverage, 0 … 1 (flow × pressure opacity).
    pub alpha: f32,
    /// Rotation in radians (tilt direction).
    pub angle: f32,
    /// Minor / major axis, 0.1 … 1.
    pub roundness: f32,
    /// Pressure at this dab (drives grain reveal).
    pub pressure: f32,
    /// This dab's colour (straight RGB) when colour jitter changed it.
    pub color: Option<[u8; 3]>,
    /// Which cell of a tip made of several cells it shows.
    pub cell: u16,
    /// Distance from the start of the stroke, in brush diameters (ribbon tips).
    pub along: f32,
    /// Where the copies of a dual tip's second tip land.
    pub dual: DualPlace,
}

/// The copies of a dual tip's second tip in one dab: each its offset from the dab's centre (in
/// canvas pixels) and its turn (cosine and sine).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct DualPlace {
    pub count: u8,
    pub at: [[f32; 4]; crate::MAX_DUAL_COUNT as usize],
}

/// A dual tip's second shape, resolved for a stroke.
#[derive(Clone, Debug)]
pub(crate) struct DualShape {
    pub tip: Option<std::sync::Arc<crate::Tip>>,
    pub size: f32,
    pub hardness: f32,
    pub mode: crate::DualMode,
}

/// Shape parameters precomputed for a stroke.
#[derive(Clone, Debug)]
pub(crate) struct Shape {
    pub kind: BrushKind,
    pub hardness: f32,
    pub grain: f32,
    pub texture: Grain,
    pub tip: Option<std::sync::Arc<crate::Tip>>,
    pub tip_mode: crate::TipMode,
    pub cells: u16,
    pub dual: Option<DualShape>,
}

impl Dab {
    /// Inclusive pixel bounds `(x0, y0, x1, y1)`, possibly negative.
    pub fn bounds(&self) -> (i64, i64, i64, i64) {
        let r = self.radius + 1.5;
        ((self.x - r).floor() as i64, (self.y - r).floor() as i64, (self.x + r).ceil() as i64, (self.y + r).ceil() as i64)
    }

    /// Coverage of the pixel whose centre is `(px + 0.5, py + 0.5)`.
    pub(crate) fn coverage(&self, px: i64, py: i64, shape: &Shape, cos: f32, sin: f32) -> f32 {
        let (cx, cy) = (px as f32 + 0.5 - self.x, py as f32 + 0.5 - self.y);
        // rotate into the dab frame and stretch the minor axis
        let u = cx * cos + cy * sin;
        let v = (-cx * sin + cy * cos) / self.roundness.max(0.1);
        let d = (u * u + v * v).sqrt();
        let r = self.radius.max(0.25);
        let mut a = if let Some(tip) = &shape.tip {
            if shape.tip_mode == crate::TipMode::Ribbon {
                // the image runs along the stroke: its x is the distance along, one image per
                // diameter, so overlapping dabs agree and the band is seamless
                let x = (self.along + u / (2.0 * r)).rem_euclid(1.0);
                tip.sample_cell(x * 2.0 - 1.0, v / r, self.cell, shape.cells)
            } else {
                tip.sample_cell(u / r, v / r, self.cell, shape.cells)
            }
        } else {
            round(d, r, if shape.kind == BrushKind::Airbrush { 0.0 } else { shape.hardness })
        };
        if a <= 0.0 {
            return 0.0;
        }
        if let Some(dual) = &shape.dual
            && self.dual.count > 0
        {
            let r2 = (r * dual.size).max(0.25);
            let mut m = 0.0f32;
            for p in self.dual.at.iter().take(self.dual.count as usize) {
                let (qx, qy) = (cx - p[0], cy - p[1]);
                let (u2, v2) = (qx * p[2] + qy * p[3], -qx * p[3] + qy * p[2]);
                if u2.abs() > r2 + 1.0 || v2.abs() > r2 + 1.0 {
                    continue;
                }
                let c = match &dual.tip {
                    Some(tip) => tip.sample(u2 / r2, v2 / r2),
                    None => round((u2 * u2 + v2 * v2).sqrt(), r2, dual.hardness),
                };
                m = m.max(c);
                if m >= 1.0 {
                    break;
                }
            }
            a = dual.mode.combine(a, m);
            if a <= 0.0 {
                return 0.0;
            }
        }
        if shape.grain > 0.0 {
            let g = shape.texture.height(px as f32, py as f32);
            // Light pressure only touches the peaks of the paper; heavy pressure fills the tooth.
            let reveal = (g + (self.pressure - 0.5) * 0.7 + 0.15).clamp(0.0, 1.0);
            let t = if shape.kind == BrushKind::Chalk { smooth_step(0.35, 0.75, reveal) } else { reveal };
            a *= 1.0 - shape.grain * (1.0 - t);
        }
        (a * self.alpha).clamp(0.0, 1.0)
    }
}

/// A round tip's coverage at distance `d` from its centre: a gaussian-like falloff for hardness
/// 0, otherwise a flat core up to the hardness radius and a smooth shoulder (at least a 1 px
/// antialiased edge so small brushes stay smooth).
fn round(d: f32, r: f32, hardness: f32) -> f32 {
    if hardness <= 0.0 {
        let t = (d / r).min(1.0);
        let g = (1.0 - t * t).max(0.0);
        return g * g;
    }
    let edge = (r * (1.0 - hardness)).max(0.7);
    let inner = r - edge;
    if d <= inner {
        1.0
    } else {
        let t = ((d - inner) / (r + 0.5 - inner)).clamp(0.0, 1.0);
        1.0 - t * t * (3.0 - 2.0 * t)
    }
}

fn smooth_step(lo: f32, hi: f32, x: f32) -> f32 {
    let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
