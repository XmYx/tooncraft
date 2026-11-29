//! ToonCraft's brush engine (layer 1, UI-free).
//!
//! Input [`Sample`]s (position, pressure, tilt, time) go through the [`Stabilizer`], are turned
//! into evenly spaced [`Dab`]s by [`StrokeEngine`], and the dabs are rasterised by [`Stroke`]
//! into a per-stroke coverage buffer. The surface pixels are always recomputed from the tile
//! as it was before the stroke plus that coverage, so:
//!
//! - overlapping dabs never darken a stroke beyond its opacity (pencil, ink, chalk, eraser use
//!   the maximum coverage; the airbrush builds up with flow),
//! - a stroke is one undo step (the surface's tile capture holds the "before" tiles),
//! - replaying the same samples gives the same pixels (the grain is a hash, not a random state).
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

#[cfg(test)]
mod blur_tests;
#[cfg(test)]
mod compose_tests;
mod curve;
mod dab;
#[cfg(test)]
mod dual_tests;
mod grain;
#[cfg(test)]
mod impasto_tests;
mod response;
mod stabilizer;
mod stroke;
mod tip;

pub use curve::{Curve, MAX_POINTS, MIN_GAP};
pub use dab::{Dab, DualPlace};
#[cfg(test)]
mod paint_tests;
#[cfg(test)]
mod tip_tests;
#[cfg(test)]
mod wet_tests;
pub use grain::{Grain, GrainKind, builtin_grain, paper_grain};
pub use response::{Dynamics, Inputs, Mapping, Response, Source, Target, hash01};
pub use stabilizer::Stabilizer;
pub use stroke::{Images, Stroke, StrokeEngine, paint, paint_with};
pub use tip::{MAX_TIP_SIDE, Tip};

use serde::{Deserialize, Serialize};

/// Largest brush diameter in pixels.
pub const MAX_SIZE: f32 = 1000.0;

/// The built-in brush families.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BrushKind {
    /// Hard graphite with paper grain; pressure reveals more grain.
    #[default]
    Pencil,
    /// Smooth antialiased ink; pressure sets the width.
    Ink,
    /// Soft round with low flow that builds up.
    Airbrush,
    /// Textured chalk: strong grain and a rough edge.
    Chalk,
    /// Removes pixels; soft or hard by hardness.
    Eraser,
    /// Wet paint: soft, translucent, and it mixes with the colour already on the layer.
    Watercolour,
    /// Drags the colour already on the layer along the stroke; paints nothing of its own.
    Smudge,
}

impl BrushKind {
    pub const ALL: [BrushKind; 7] =
        [BrushKind::Pencil, BrushKind::Ink, BrushKind::Airbrush, BrushKind::Chalk, BrushKind::Eraser, BrushKind::Watercolour, BrushKind::Smudge];

    /// Coverage accumulates (true) or takes the maximum (false).
    pub fn builds_up(self) -> bool {
        matches!(self, BrushKind::Airbrush)
    }

    /// Stable id used in file names and command files.
    pub fn id(self) -> &'static str {
        match self {
            BrushKind::Pencil => "pencil",
            BrushKind::Ink => "ink",
            BrushKind::Airbrush => "airbrush",
            BrushKind::Chalk => "chalk",
            BrushKind::Eraser => "eraser",
            BrushKind::Watercolour => "watercolour",
            BrushKind::Smudge => "smudge",
        }
    }

    pub fn from_id(id: &str) -> Option<BrushKind> {
        BrushKind::ALL.into_iter().find(|k| k.id() == id)
    }
}

/// How an image tip is laid along the stroke.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TipMode {
    /// Stamped at every dab, at the tip's own angle.
    #[default]
    Stamp,
    /// Repeated end to end along the stroke, each copy turned to the stroke's direction.
    Pattern,
    /// Stretched along the stroke as one continuous band (the image repeats every brush width).
    Ribbon,
}

impl TipMode {
    pub const ALL: [TipMode; 3] = [TipMode::Stamp, TipMode::Pattern, TipMode::Ribbon];
}

/// Which cell of a tip made of several cells (side by side in one image) each dab shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TipOrder {
    /// One after another along the stroke.
    #[default]
    Sequence,
    /// A random cell for every dab (replays exactly).
    Random,
    /// The cell of the timeline frame being drawn on (frame 1 shows the first).
    Frame,
}

impl TipOrder {
    pub const ALL: [TipOrder; 3] = [TipOrder::Sequence, TipOrder::Random, TipOrder::Frame];
}

/// Most cells a tip image can be split into.
pub const MAX_TIP_CELLS: u8 = 64;

fn is_stamp(m: &TipMode) -> bool {
    *m == TipMode::Stamp
}

fn is_sequence(o: &TipOrder) -> bool {
    *o == TipOrder::Sequence
}

/// Where a brush puts its paint relative to what is already on the layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Compose {
    /// On top of the existing paint.
    #[default]
    Normal,
    /// Under the existing paint: only fills the gaps.
    Behind,
    /// Only recolours paint that is already there: the layer's transparency is locked.
    KeepAlpha,
    /// Darkens like layered ink or marker: the paint's colour times the colour under it.
    Multiply,
    /// Lightens: the inverse of multiply.
    Screen,
    /// Multiply in the darks, screen in the lights.
    Overlay,
    /// Keeps the darker of the paint and the colour under it.
    Darken,
    /// Keeps the lighter of the two.
    Lighten,
    /// Adds the colours (glows).
    Add,
}

impl Compose {
    pub const ALL: [Compose; 9] = [
        Compose::Normal,
        Compose::Behind,
        Compose::KeepAlpha,
        Compose::Multiply,
        Compose::Screen,
        Compose::Overlay,
        Compose::Darken,
        Compose::Lighten,
        Compose::Add,
    ];

    /// The blend of the paint colour `s` over the colour under it `b` (straight, 0 … 1), for the
    /// blend modes; `None` for the paint positions (normal, behind, only on paint).
    pub fn blend(self, b: f32, s: f32) -> Option<f32> {
        Some(match self {
            Compose::Multiply => b * s,
            Compose::Screen => b + s - b * s,
            Compose::Overlay => {
                if b <= 0.5 {
                    2.0 * b * s
                } else {
                    1.0 - 2.0 * (1.0 - b) * (1.0 - s)
                }
            }
            Compose::Darken => b.min(s),
            Compose::Lighten => b.max(s),
            Compose::Add => (b + s).min(1.0),
            Compose::Normal | Compose::Behind | Compose::KeepAlpha => return None,
        })
    }
}

/// Random colour changes, per dab or once per stroke: hue in turns (0 … 0.5), saturation and
/// brightness (0 … 1) are the most each may move either way.
#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorJitter {
    pub hue: f32,
    pub saturation: f32,
    pub value: f32,
    /// One change for the whole stroke instead of one per dab.
    pub per_stroke: bool,
}

impl ColorJitter {
    pub fn is_off(&self) -> bool {
        self.hue == 0.0 && self.saturation == 0.0 && self.value == 0.0
    }

    pub fn sanitized(self) -> Self {
        let f = |v: f32, hi: f32| if v.is_finite() { v.clamp(0.0, hi) } else { 0.0 };
        Self { hue: f(self.hue, 0.5), saturation: f(self.saturation, 1.0), value: f(self.value, 1.0), per_stroke: self.per_stroke }
    }

    /// `rgb` (straight) moved by the three chances `r` (each 0 … 1, 0.5 is no change).
    pub fn apply(&self, rgb: [u8; 3], r: [f32; 3]) -> [u8; 3] {
        let (h, s, v) = rgb_to_hsv(rgb);
        let h = (h + (r[0] * 2.0 - 1.0) * self.hue).rem_euclid(1.0);
        let s = (s + (r[1] * 2.0 - 1.0) * self.saturation).clamp(0.0, 1.0);
        let v = (v + (r[2] * 2.0 - 1.0) * self.value).clamp(0.0, 1.0);
        hsv_to_rgb(h, s, v)
    }
}

/// Straight RGB to hue (turns), saturation and value.
pub fn rgb_to_hsv(c: [u8; 3]) -> (f32, f32, f32) {
    let (r, g, b) = (c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d <= 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0) / 6.0
    } else if max == g {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    (h, if max <= 0.0 { 0.0 } else { d / max }, max)
}

pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [u8; 3] {
    let h6 = h.rem_euclid(1.0) * 6.0;
    let c = v * s;
    let x = c * (1.0 - (h6 % 2.0 - 1.0).abs());
    let (r, g, b) = match h6 as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    let q = |f: f32| ((f + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    [q(r), q(g), q(b)]
}

fn is_off_jitter(j: &ColorJitter) -> bool {
    j.is_off()
}

fn is_zero(v: &f32) -> bool {
    *v == 0.0
}

fn is_unit(v: &f32) -> bool {
    *v == 1.0
}

/// Most a grain's contrast can be raised.
pub const MAX_GRAIN_CONTRAST: f32 = 4.0;

fn is_one(n: &u8) -> bool {
    *n == 1
}

/// Most dabs a brush lays per spacing step (spray brushes).
pub const MAX_COUNT: u8 = 32;

fn is_normal_compose(c: &Compose) -> bool {
    *c == Compose::Normal
}

/// How samples are smoothed before they become dabs.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Smoothing {
    /// Moving-average strength, 0 (off) … 1 (strong).
    pub average: f32,
    /// Pulled-string length in canvas pixels; 0 is off. The brush follows the pointer only when
    /// the pointer is further away than this, which gives very steady lines.
    pub string: f32,
    /// At the end of the stroke, draw on to where the pointer was lifted.
    pub catch_up: bool,
}

impl Default for Smoothing {
    fn default() -> Self {
        Self { average: 0.3, string: 0.0, catch_up: true }
    }
}

/// Wet mixing: the brush takes up colour from the layer under it as it goes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wet {
    /// 0 … 1. On a painting brush: how fast the brush colour mixes with the layer's colour (0 is
    /// off, the brush paints its own colour). On the smudge brush: how fast it lets go of the
    /// colour it carries and reloads from the layer (low values drag long smears).
    pub pickup: f32,
    /// 0 … 1: water in the paint. Diluted paint goes on thinner and more transparent.
    #[serde(skip_serializing_if = "is_zero")]
    pub dilution: f32,
    /// 0 … 1: how quickly the brush runs dry along the stroke (0 never does).
    #[serde(skip_serializing_if = "is_zero")]
    pub dry: f32,
    /// 0 … 1: pigment pooling at the edge of the stroke as it dries (watercolour edges).
    #[serde(skip_serializing_if = "is_zero")]
    pub edge: f32,
    /// 0 … 1: paint creeping a little way past the edge of the stroke into the paper.
    #[serde(skip_serializing_if = "is_zero")]
    pub bleed: f32,
}

impl Default for Wet {
    fn default() -> Self {
        Self { pickup: 0.0, dilution: 0.0, dry: 0.0, edge: 0.0, bleed: 0.0 }
    }
}

impl Wet {
    /// Whether the brush carries a load of paint (pickup, water or drying).
    pub fn carries_paint(&self) -> bool {
        self.pickup > 0.0 || self.dilution > 0.0 || self.dry > 0.0
    }

    fn sanitized(self, preset: Wet) -> Wet {
        let f = |v: f32, d: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { d };
        Wet {
            pickup: f(self.pickup, preset.pickup),
            dilution: f(self.dilution, 0.0),
            dry: f(self.dry, 0.0),
            edge: f(self.edge, 0.0),
            bleed: f(self.bleed, 0.0),
        }
    }
}

/// How a dual tip's second shape masks the first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DualMode {
    /// Paint only where both tips cover: the main tip times the second.
    #[default]
    Multiply,
    /// The lesser of the two tips.
    Darken,
    /// The second tip cuts holes out of the main one.
    Subtract,
}

impl DualMode {
    pub const ALL: [DualMode; 3] = [DualMode::Multiply, DualMode::Darken, DualMode::Subtract];

    /// The main tip's coverage `a` masked by the second tip's coverage `m` (both 0 … 1).
    pub fn combine(self, a: f32, m: f32) -> f32 {
        match self {
            DualMode::Multiply => a * m,
            DualMode::Darken => a.min(m),
            DualMode::Subtract => a * (1.0 - m),
        }
    }
}

/// Most copies of the second tip one dab lays.
pub const MAX_DUAL_COUNT: u8 = 8;

/// A dual tip: a second, smaller (or larger) tip stamped with each dab, scattered and turned on
/// its own, that masks the main tip. Breaks a plain dab up into a dry-brush or sponge texture.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Dual {
    /// The second tip's image (its id in the shot's tips); `None` is a round tip.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tip: Option<u64>,
    /// Its diameter as a fraction of the main tip's, 0.05 … 2.
    pub size: f32,
    /// 0 (soft) … 1 (hard), for the round second tip.
    pub hardness: f32,
    /// How far each copy is thrown from the dab's centre, as a fraction of the main diameter, 0 … 1.
    pub scatter: f32,
    /// Copies of the second tip per dab, 1 … [`MAX_DUAL_COUNT`].
    pub count: u8,
    /// Turn each copy at random (otherwise it keeps the main dab's angle).
    pub rotate: bool,
    pub mode: DualMode,
}

impl Default for Dual {
    fn default() -> Self {
        Self { tip: None, size: 0.35, hardness: 0.8, scatter: 0.35, count: 3, rotate: true, mode: DualMode::Multiply }
    }
}

impl Dual {
    pub fn sanitized(self) -> Self {
        let d = Dual::default();
        let f = |v: f32, lo: f32, hi: f32, def: f32| if v.is_finite() { v.clamp(lo, hi) } else { def };
        Dual {
            tip: self.tip,
            size: f(self.size, 0.05, 2.0, d.size),
            hardness: f(self.hardness, 0.0, 1.0, d.hardness),
            scatter: f(self.scatter, 0.0, 1.0, d.scatter),
            count: self.count.clamp(1, MAX_DUAL_COUNT),
            rotate: self.rotate,
            mode: self.mode,
        }
    }
}

/// Thick paint (impasto): the stroke's paint has a thickness, built up by every dab (more where
/// dabs overlap, where the pen lingers, and shaped by the grain and a dual tip), and is lit from one
/// side when the stroke ends: the slopes that face the light are brighter, the far ones darker.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Impasto {
    /// How high the paint stands, 0 … 1.
    pub depth: f32,
    /// Where the light comes from, in degrees: 0 from the right, -90 from the top, -180 … 180.
    pub light: f32,
    /// How glossy the lit slopes are, 0 … 1.
    pub shine: f32,
}

impl Default for Impasto {
    fn default() -> Self {
        Self { depth: 0.6, light: -135.0, shine: 0.4 }
    }
}

impl Impasto {
    pub fn sanitized(self) -> Self {
        let d = Impasto::default();
        let f = |v: f32, def: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { def };
        Impasto {
            depth: f(self.depth, d.depth),
            light: if self.light.is_finite() { (self.light + 180.0).rem_euclid(360.0) - 180.0 } else { d.light },
            shine: f(self.shine, d.shine),
        }
    }
}

/// A brush: everything a stroke needs besides the input.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Brush {
    pub kind: BrushKind,
    /// Diameter in canvas pixels.
    pub size: f32,
    /// Stroke opacity ceiling, 0 … 1.
    pub opacity: f32,
    /// Coverage each dab adds, 0 … 1.
    pub flow: f32,
    /// 0 (soft edge) … 1 (hard edge).
    pub hardness: f32,
    /// Tip shape: minor over major axis, 0.1 (a thin blade) … 1 (round).
    pub roundness: f32,
    /// Tip shape: rotation in degrees, -180 … 180.
    pub angle: f32,
    /// Distance between dabs as a fraction of the diameter.
    pub spacing: f32,
    /// 0 … 1: how much paper grain shapes the dabs.
    pub grain: f32,
    /// Grain feature size in pixels (for an image, canvas pixels per image pixel).
    pub grain_scale: f32,
    /// Which texture the grain uses.
    pub grain_kind: GrainKind,
    /// Grain rotation in degrees, -180 … 180 (turns the texture, not the dab).
    #[serde(skip_serializing_if = "is_zero")]
    pub grain_angle: f32,
    /// Grain contrast, 0.1 (flat) … 4 (hard peaks and valleys); 1 leaves the texture as it is.
    #[serde(skip_serializing_if = "is_unit")]
    pub grain_contrast: f32,
    /// The grain image (its id in the project's tip table) when `grain_kind` is `Image`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grain_image: Option<u64>,
    pub dynamics: Dynamics,
    pub wet: Wet,
    pub smoothing: Smoothing,
    /// Straight (not premultiplied) RGBA.
    pub color: [u8; 4],
    /// An image tip (its id in the project's tips) instead of the round dab.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tip: Option<u64>,
    /// On top of, under, or only over the existing paint, or a blend mode.
    #[serde(skip_serializing_if = "is_normal_compose")]
    pub compose: Compose,
    /// Random colour changes.
    #[serde(skip_serializing_if = "is_off_jitter")]
    pub jitter: ColorJitter,
    /// Dabs laid at each spacing step, 1 … [`MAX_COUNT`]; with scatter, a spray.
    #[serde(skip_serializing_if = "is_one")]
    pub count: u8,
    /// How the image tip is laid along the stroke.
    #[serde(skip_serializing_if = "is_stamp")]
    pub tip_mode: TipMode,
    /// The image tip is this many cells side by side (1 … [`MAX_TIP_CELLS`]): an animated tip.
    #[serde(skip_serializing_if = "is_one")]
    pub tip_cells: u8,
    /// Which cell each dab shows.
    #[serde(skip_serializing_if = "is_sequence")]
    pub tip_order: TipOrder,
    /// A second tip masking the first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dual: Option<Dual>,
    /// Thick paint lit from one side.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub impasto: Option<Impasto>,
}

impl Default for Brush {
    fn default() -> Self {
        Brush::preset(BrushKind::Pencil)
    }
}

impl Brush {
    /// The built-in preset for a brush family.
    pub fn preset(kind: BrushKind) -> Self {
        let base = Brush {
            kind,
            size: 4.0,
            opacity: 1.0,
            flow: 1.0,
            hardness: 0.9,
            roundness: 1.0,
            angle: 0.0,
            spacing: 0.12,
            grain: 0.0,
            grain_scale: 2.0,
            grain_kind: GrainKind::Paper,
            grain_angle: 0.0,
            grain_contrast: 1.0,
            grain_image: None,
            dynamics: Dynamics::default(),
            wet: Wet::default(),
            smoothing: Smoothing::default(),
            color: [24, 22, 30, 255],
            tip: None,
            compose: Compose::Normal,
            jitter: ColorJitter::default(),
            count: 1,
            tip_mode: TipMode::Stamp,
            tip_cells: 1,
            tip_order: TipOrder::Sequence,
            dual: None,
            impasto: None,
        };
        match kind {
            BrushKind::Pencil => Brush { size: 3.5, hardness: 0.7, grain: 0.55, grain_scale: 1.6, opacity: 0.9, ..base },
            BrushKind::Ink => Brush {
                size: 5.0,
                hardness: 1.0,
                spacing: 0.08,
                dynamics: Dynamics::linear(1.0, 0.0, 0.25, 0.08),
                smoothing: Smoothing { average: 0.5, ..Smoothing::default() },
                ..base
            },
            BrushKind::Airbrush => {
                Brush { size: 60.0, hardness: 0.0, flow: 0.08, spacing: 0.08, opacity: 0.8, dynamics: Dynamics::linear(0.2, 0.8, 0.0, 0.15), ..base }
            }
            BrushKind::Chalk => Brush {
                size: 18.0,
                hardness: 0.6,
                grain: 0.85,
                grain_scale: 3.0,
                spacing: 0.1,
                dynamics: Dynamics { tilt: 0.6, ..Dynamics::linear(0.4, 0.4, 0.0, 0.15) },
                ..base
            },
            BrushKind::Eraser => Brush { size: 24.0, hardness: 0.8, dynamics: Dynamics::linear(0.5, 0.2, 0.0, 0.15), ..base },
            BrushKind::Watercolour => Brush {
                size: 34.0,
                hardness: 0.35,
                flow: 0.3,
                spacing: 0.07,
                opacity: 0.9,
                grain: 0.4,
                grain_scale: 3.0,
                grain_kind: GrainKind::Clouds,
                dynamics: Dynamics::linear(0.3, 0.6, 0.0, 0.15),
                wet: Wet { pickup: 0.45, edge: 0.35, ..Wet::default() },
                smoothing: Smoothing { average: 0.4, ..Smoothing::default() },
                ..base
            },
            BrushKind::Smudge => Brush {
                size: 30.0,
                hardness: 0.3,
                flow: 0.55,
                spacing: 0.06,
                dynamics: Dynamics::linear(0.3, 0.0, 0.0, 0.15),
                wet: Wet { pickup: 0.3, ..Wet::default() },
                ..base
            },
        }
    }

    /// Clamp every field to its range; NaN becomes the preset's value. Brushes come from files
    /// and command input, so they are hostile until sanitized.
    pub fn sanitized(self) -> Self {
        let p = Brush::preset(self.kind);
        let f = |v: f32, lo: f32, hi: f32, d: f32| if v.is_finite() { v.clamp(lo, hi) } else { d };
        Brush {
            kind: self.kind,
            size: f(self.size, 0.5, MAX_SIZE, p.size),
            opacity: f(self.opacity, 0.0, 1.0, p.opacity),
            flow: f(self.flow, 0.01, 1.0, p.flow),
            hardness: f(self.hardness, 0.0, 1.0, p.hardness),
            roundness: f(self.roundness, 0.1, 1.0, p.roundness),
            angle: if self.angle.is_finite() { (self.angle + 180.0).rem_euclid(360.0) - 180.0 } else { p.angle },
            spacing: f(self.spacing, 0.02, 2.0, p.spacing),
            grain: f(self.grain, 0.0, 1.0, p.grain),
            grain_scale: f(self.grain_scale, 0.5, 64.0, p.grain_scale),
            grain_kind: self.grain_kind,
            grain_angle: if self.grain_angle.is_finite() { (self.grain_angle + 180.0).rem_euclid(360.0) - 180.0 } else { 0.0 },
            grain_contrast: f(self.grain_contrast, 0.1, MAX_GRAIN_CONTRAST, 1.0),
            grain_image: self.grain_image,
            dynamics: Dynamics {
                tilt: f(self.dynamics.tilt, 0.0, 1.0, p.dynamics.tilt),
                min_size: f(self.dynamics.min_size, 0.01, 1.0, p.dynamics.min_size),
                response: self.dynamics.response.sanitized(),
            },
            wet: self.wet.sanitized(p.wet),
            smoothing: Smoothing {
                average: f(self.smoothing.average, 0.0, 1.0, p.smoothing.average),
                string: f(self.smoothing.string, 0.0, 500.0, p.smoothing.string),
                catch_up: self.smoothing.catch_up,
            },
            color: self.color,
            tip: self.tip,
            compose: self.compose,
            jitter: self.jitter.sanitized(),
            count: self.count.clamp(1, MAX_COUNT),
            tip_mode: self.tip_mode,
            tip_cells: self.tip_cells.clamp(1, MAX_TIP_CELLS),
            tip_order: self.tip_order,
            dual: self.dual.map(Dual::sanitized),
            impasto: self.impasto.map(Impasto::sanitized),
        }
    }
}

/// One input event in canvas coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sample {
    pub x: f32,
    pub y: f32,
    /// 0 … 1; mice report 0.5.
    pub pressure: f32,
    /// Pen tilt towards +x and +y, each -1 … 1 (0 upright).
    pub tilt_x: f32,
    pub tilt_y: f32,
    /// Seconds since the stroke began.
    pub time: f64,
    /// Barrel rotation of the pen in turns, 0 … 1 clockwise (0 without such a pen).
    pub rotation: f32,
}

impl Default for Sample {
    fn default() -> Self {
        Self { x: 0.0, y: 0.0, pressure: 0.5, tilt_x: 0.0, tilt_y: 0.0, time: 0.0, rotation: 0.0 }
    }
}

impl Sample {
    pub fn at(x: f32, y: f32, pressure: f32, time: f64) -> Self {
        Self { x, y, pressure, time, ..Default::default() }
    }

    /// `None` when the position is not finite; other fields are clamped.
    pub fn sanitized(self) -> Option<Self> {
        if !self.x.is_finite() || !self.y.is_finite() || self.x.abs() > 1e7 || self.y.abs() > 1e7 {
            return None;
        }
        let c = |v: f32, lo: f32, hi: f32, d: f32| if v.is_finite() { v.clamp(lo, hi) } else { d };
        Some(Sample {
            x: self.x,
            y: self.y,
            pressure: c(self.pressure, 0.0, 1.0, 0.5),
            tilt_x: c(self.tilt_x, -1.0, 1.0, 0.0),
            tilt_y: c(self.tilt_y, -1.0, 1.0, 0.0),
            time: if self.time.is_finite() { self.time.max(0.0) } else { 0.0 },
            rotation: turns(self.rotation),
        })
    }
}

/// An angle in turns wrapped into 0 … 1 (NaN and infinities become 0).
fn turns(v: f32) -> f32 {
    if !v.is_finite() {
        return 0.0;
    }
    let t = v.rem_euclid(1.0);
    // `rem_euclid` can round up to exactly 1 for tiny negative values
    if t >= 1.0 { 0.0 } else { t }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn barrel_rotation_wraps_into_one_turn() {
        let r = |v: f32| Sample { rotation: v, ..Default::default() }.sanitized().map(|s| s.rotation);
        assert_eq!(r(0.25), Some(0.25));
        assert_eq!(r(1.75), Some(0.75));
        assert_eq!(r(-0.25), Some(0.75));
        assert_eq!(r(-1e-9), Some(0.0));
        assert_eq!(r(f32::NAN), Some(0.0));
        assert_eq!(r(f32::INFINITY), Some(0.0));
        // old command files have no rotation: it reads as 0
        let s: Sample = serde_json::from_str(r#"{"x":1,"y":2}"#).unwrap_or_default();
        assert_eq!((s.x, s.rotation), (1.0, 0.0));
    }

    #[test]
    fn sanitize_brush_and_samples() {
        let b = Brush { size: f32::NAN, opacity: 7.0, spacing: -1.0, ..Brush::preset(BrushKind::Ink) }.sanitized();
        assert_eq!(b.size, Brush::preset(BrushKind::Ink).size);
        assert_eq!(b.opacity, 1.0);
        assert_eq!(b.spacing, 0.02);
        assert!(Sample { x: f32::INFINITY, ..Default::default() }.sanitized().is_none());
        assert_eq!(Sample { pressure: 9.0, ..Default::default() }.sanitized().map(|s| s.pressure), Some(1.0));
    }
}
