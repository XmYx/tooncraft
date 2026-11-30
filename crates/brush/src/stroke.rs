//! Samples → dabs ([`StrokeEngine`]) and dabs → pixels ([`Stroke`]).

use std::collections::HashMap;
use std::f32::consts::TAU;
use std::sync::Arc;

use tooncraft_raster::{Surface, TILE, TILE_PIXELS, Tile, TileSnapshot, over, premultiply, scale_alpha};

use crate::dab::Shape;
use crate::{Brush, BrushKind, Compose, Dab, Grain, Inputs, Sample, Source, Stabilizer, Target, hash01};

/// Turns input samples into evenly spaced dabs with the brush's dynamics applied.
///
/// Everything random (the Random source, scatter directions) comes from a hash of the stroke's
/// first position and the dab's number, so replaying the same samples gives the same dabs.
#[derive(Clone, Debug)]
pub struct StrokeEngine {
    brush: Brush,
    stabilizer: Stabilizer,
    last: Option<Sample>,
    /// Distance travelled since the last dab.
    carry: f32,
    /// Filtered pointer speed in pixels per second.
    speed: f32,
    /// Direction of the last movement in turns (0 rightwards, 0.25 downwards).
    heading: f32,
    /// Number of dabs made so far, and the stroke's random seed.
    index: u64,
    seed: u64,
    /// Distance travelled along the stroke, in pixels.
    dist: f32,
    /// The timeline frame being drawn on (tips whose cell follows the frame).
    frame: u32,
}

impl StrokeEngine {
    pub fn new(brush: Brush) -> Self {
        let brush = brush.sanitized();
        Self { stabilizer: Stabilizer::new(brush.smoothing), brush, last: None, carry: 0.0, speed: 0.0, heading: 0.0, index: 0, seed: 0, dist: 0.0, frame: 0 }
    }

    /// The timeline frame (0-based) the stroke is drawn on, for tips whose cell follows the frame.
    pub fn at_frame(mut self, frame: u32) -> Self {
        self.frame = frame;
        self
    }

    /// The spacing between dabs as a fraction of the diameter: a pattern lays copies end to
    /// end, a ribbon needs dense dabs to stay smooth.
    fn spacing(&self) -> f32 {
        match self.brush.tip_mode {
            crate::TipMode::Stamp => self.brush.spacing,
            crate::TipMode::Pattern => 1.0,
            crate::TipMode::Ribbon => self.brush.spacing.min(0.08),
        }
    }

    pub fn brush(&self) -> &Brush {
        &self.brush
    }

    /// Feed one raw input sample; returns the dabs it produces.
    pub fn feed(&mut self, raw: Sample) -> Vec<Dab> {
        let mut out = Vec::new();
        if let Some(s) = raw.sanitized().and_then(|s| self.stabilizer.feed(s)) {
            self.walk(s, &mut out);
        }
        out
    }

    /// End the stroke: the stabilizer's lag is drawn out (with catch-up).
    pub fn finish(&mut self) -> Vec<Dab> {
        let mut out = Vec::new();
        for s in self.stabilizer.finish() {
            self.walk(s, &mut out);
        }
        out
    }

    fn walk(&mut self, s: Sample, out: &mut Vec<Dab>) {
        let Some(prev) = self.last else {
            self.seed = ((s.x.to_bits() as u64) << 32) | s.y.to_bits() as u64;
            out.push(self.dab(&s));
            self.last = Some(s);
            self.carry = 0.0;
            return;
        };
        let (dx, dy) = (s.x - prev.x, s.y - prev.y);
        let len = (dx * dx + dy * dy).sqrt();
        let dt = (s.time - prev.time).max(1e-4) as f32;
        let inst = len / dt;
        self.speed = if self.speed == 0.0 { inst } else { self.speed * 0.7 + inst * 0.3 };
        if len <= f32::EPSILON {
            self.last = Some(s);
            return;
        }
        self.heading = (dy.atan2(dx) / TAU).rem_euclid(1.0);
        // Cap the number of dabs one segment may emit: hostile input cannot stall the app.
        let mut budget = 20_000usize;
        let mut travelled = 0.0f32;
        loop {
            let t = (travelled / len).clamp(0.0, 1.0);
            let here = lerp_sample(&prev, &s, t);
            let step = (self.spacing() * self.diameter(&here, 1.0)).max(0.5);
            let need = step - self.carry;
            if travelled + need > len || budget == 0 {
                self.carry += len - travelled;
                break;
            }
            travelled += need;
            self.carry = 0.0;
            let at = lerp_sample(&prev, &s, (travelled / len).clamp(0.0, 1.0));
            let walked = self.dist + travelled;
            let saved = std::mem::replace(&mut self.dist, walked);
            // a spray lays several dabs per step (each with its own scatter and chances)
            for _ in 0..self.brush.count.max(1) {
                out.push(self.dab(&at));
            }
            budget = budget.saturating_sub(self.brush.count.max(1) as usize);
            self.dist = saved;
        }
        self.dist += len;
        self.last = Some(s);
    }

    /// The inputs of a dab: pressure, tilt, speed, heading and (filled in per target) chance.
    fn inputs(&self, s: &Sample, random: f32) -> Inputs {
        let tilt = (s.tilt_x * s.tilt_x + s.tilt_y * s.tilt_y).sqrt().min(1.0);
        let mut i = [0.0; 6];
        i[Source::Pressure.index()] = s.pressure;
        i[Source::Tilt.index()] = tilt;
        i[Source::Speed.index()] = (self.speed / 2500.0).clamp(0.0, 1.0);
        i[Source::Rotation.index()] = self.heading;
        i[Source::Random.index()] = random;
        i[Source::Barrel.index()] = s.rotation;
        i
    }

    /// The chance input for one target of the current dab.
    fn random(&self, t: Target) -> f32 {
        hash01(self.seed ^ self.index.wrapping_mul(0xA24B_AED4_963E_E407), t.index() as u64 + 1)
    }

    /// Dab diameter for the inputs at `s`; `random` is the chance input (1 for spacing, which
    /// follows the nominal size).
    fn diameter(&self, s: &Sample, random: f32) -> f32 {
        let d = &self.brush.dynamics;
        let f = d.response.factor(Target::Size, &self.inputs(s, random)).max(d.min_size);
        (self.brush.size * f).clamp(0.5, crate::MAX_SIZE)
    }

    /// The dab's colour under colour jitter (`None` without jitter).
    fn jittered(&self) -> Option<[u8; 3]> {
        let j = self.brush.jitter;
        if j.is_off() {
            return None;
        }
        let key = if j.per_stroke { self.seed } else { self.seed ^ self.index.wrapping_mul(0x9E37_79B9_7F4A_7C15) };
        let r = [hash01(key, 101), hash01(key, 102), hash01(key, 103)];
        let c = self.brush.color;
        Some(j.apply([c[0], c[1], c[2]], r))
    }

    /// Where this dab's copies of the dual tip's second tip land (none without a dual tip).
    fn dual_place(&self, diameter: f32, angle: f32) -> crate::dab::DualPlace {
        let mut p = crate::dab::DualPlace::default();
        let Some(dual) = self.brush.dual else { return p };
        p.count = dual.count.clamp(1, crate::MAX_DUAL_COUNT);
        let key = self.seed ^ self.index.wrapping_mul(0x8CB9_2BA7_2F3D_8DD7);
        for (k, at) in p.at.iter_mut().take(p.count as usize).enumerate() {
            let k = k as u64 * 3;
            let dir = hash01(key, 201 + k) * TAU;
            // the square root spreads the copies evenly over the disc
            let dist = hash01(key, 202 + k).sqrt() * dual.scatter * diameter;
            let turn = if dual.rotate { hash01(key, 203 + k) * TAU } else { angle };
            let (sin, cos) = turn.sin_cos();
            *at = [dir.cos() * dist, dir.sin() * dist, cos, sin];
        }
        p
    }

    fn dab(&mut self, s: &Sample) -> Dab {
        let d = self.brush.dynamics;
        let r = d.response;
        let with = |t: Target| self.inputs(s, self.random(t));
        let diameter = self.diameter(s, self.random(Target::Size));
        let alpha = (self.brush.flow * r.factor(Target::Flow, &with(Target::Flow)) * r.factor(Target::Opacity, &with(Target::Opacity))).clamp(0.0, 1.0);
        let m = (s.tilt_x * s.tilt_x + s.tilt_y * s.tilt_y).sqrt().min(1.0);
        let tilt_angle = if m > 0.0 { s.tilt_y.atan2(s.tilt_x) } else { 0.0 };
        let turn = r.offset(Target::Angle, &with(Target::Angle));
        let scatter = r.offset(Target::Scatter, &with(Target::Scatter)).max(0.0) * diameter;
        let (mut x, mut y) = (s.x, s.y);
        if scatter > 0.0 {
            let a = hash01(self.seed ^ self.index.wrapping_mul(0xD6E8_FEB8_6659_FD93), 77) * TAU;
            x += a.cos() * scatter;
            y += a.sin() * scatter;
        }
        // patterns and ribbons turn with the stroke; stamps turn with the pen
        let base = match self.brush.tip_mode {
            crate::TipMode::Stamp => tilt_angle,
            crate::TipMode::Pattern | crate::TipMode::Ribbon => self.heading * TAU,
        };
        let cells = self.brush.tip_cells.max(1) as u64;
        let cell = match self.brush.tip_order {
            crate::TipOrder::Sequence => self.index % cells,
            crate::TipOrder::Random => (hash01(self.seed ^ self.index.wrapping_mul(0x2545_F491_4F6C_DD1D), 55) * cells as f32) as u64 % cells,
            crate::TipOrder::Frame => self.frame as u64 % cells,
        } as u16;
        let dab = Dab {
            x,
            y,
            radius: diameter * 0.5,
            alpha,
            cell,
            along: self.dist / self.brush.size.max(0.5),
            angle: self.brush.angle.to_radians() + base + turn * TAU,
            roundness: (self.brush.roundness * (1.0 - d.tilt * m * 0.75)).clamp(0.1, 1.0),
            pressure: s.pressure,
            color: self.jittered(),
            dual: self.dual_place(diameter, self.brush.angle.to_radians() + base + turn * TAU),
        };
        self.index = self.index.wrapping_add(1);
        dab
    }
}

fn lerp_sample(a: &Sample, b: &Sample, t: f32) -> Sample {
    let l = |x: f32, y: f32| x + (y - x) * t;
    Sample {
        x: l(a.x, b.x),
        y: l(a.y, b.y),
        pressure: l(a.pressure, b.pressure),
        tilt_x: l(a.tilt_x, b.tilt_x),
        tilt_y: l(a.tilt_y, b.tilt_y),
        time: a.time + (b.time - a.time) * t as f64,
        // the barrel turns the short way round: 0.95 to 0.05 passes through 0
        rotation: {
            let d = (b.rotation - a.rotation + 0.5).rem_euclid(1.0) - 0.5;
            (a.rotation + d * t).rem_euclid(1.0)
        },
    }
}

/// The images a brush refers to, resolved by the caller from the shot's tip table.
#[derive(Clone, Debug, Default)]
pub struct Images {
    /// The image tip stamped instead of the round dab.
    pub tip: Option<Arc<crate::Tip>>,
    /// The grain image (used when the brush's grain kind is `Image`).
    pub grain: Option<Arc<crate::Tip>>,
    /// The dual tip's second image (used when the brush's dual tip names one).
    pub dual: Option<Arc<crate::Tip>>,
}

/// One full coat of thick paint in the stroke's thickness buffer.
const COAT: f32 = 4096.0;

/// Largest stroke (in tiles, 64 px squares) whose watercolour edges are worked out at its end:
/// 4096 tiles is a 4096 × 4096 px footprint. Bigger strokes keep plain edges, so a hostile or
/// huge stroke cannot stall the app.
pub const MAX_EDGE_TILES: usize = 4096;

/// Paint carried by a wet brush: premultiplied RGBA, each 0 … 1.
type Load = [f32; 4];

/// A stroke being painted onto one surface.
///
/// Holds 16-bit coverage per touched tile. Each touched pixel is recomputed from the tile as it
/// was before the stroke (the surface's capture) plus the coverage, so the result never depends
/// on how the dabs overlapped. Wet brushes (see [`Stroke::is_wet`]) instead stamp onto the tile
/// as it is now, because they read the colour under them.
pub struct Stroke {
    brush: Brush,
    shape: Shape,
    color: [u8; 4],
    coverage: HashMap<u32, Vec<u16>>,
    dabs: u64,
    wet: bool,
    load: Option<Load>,
    /// The wet glaze and the blur's, built once for the stroke (both depend only on the spacing).
    glazes: Option<Arc<(Glaze, Glaze)>>,
    /// Thick paint: the paint's thickness per touched pixel (4096 is one full coat).
    thick: HashMap<u32, Vec<u16>>,
    /// The stroke outgrew the thickness budget: its buffers are freed and it keeps flat paint.
    flat: bool,
}

impl Stroke {
    /// Start a stroke; the surface starts capturing tiles for undo.
    pub fn begin(surface: &mut Surface, brush: Brush) -> Self {
        Self::begin_with(surface, brush, Images::default())
    }

    /// Start a stroke stamping an image tip (the brush's `tip` resolved by the caller).
    pub fn begin_with_tip(surface: &mut Surface, brush: Brush, tip: Option<Arc<crate::Tip>>) -> Self {
        Self::begin_with(surface, brush, Images { tip, ..Images::default() })
    }

    /// Start a stroke with its tip and grain images.
    pub fn begin_with(surface: &mut Surface, brush: Brush, images: Images) -> Self {
        let brush = brush.sanitized();
        surface.begin_capture();

        let wet = brush.kind != BrushKind::Eraser && (brush.kind == BrushKind::Smudge || brush.wet.carries_paint());
        Self {
            shape: Shape {
                kind: brush.kind,
                hardness: brush.hardness,
                grain: brush.grain,
                // a grain image that is missing falls back to paper
                texture: Grain::new(brush.grain_kind, brush.grain_scale, brush.grain_angle, brush.grain_contrast, images.grain),
                tip: images.tip,
                tip_mode: brush.tip_mode,
                cells: brush.tip_cells.max(1) as u16,
                // a second image that is missing falls back to a round tip
                dual: brush.dual.map(|d| crate::dab::DualShape { tip: d.tip.and(images.dual.clone()), size: d.size, hardness: d.hardness, mode: d.mode }),
            },
            color: premultiply(brush.color),
            brush,
            coverage: HashMap::new(),
            dabs: 0,
            wet,
            load: None,
            thick: HashMap::new(),
            flat: false,
            glazes: wet.then(|| {
                let step = brush.spacing.clamp(0.02, 1.0);
                Arc::new((Glaze::new(step), Glaze::new((step * 3.0).min(1.0))))
            }),
        }
    }

    pub fn dab_count(&self) -> u64 {
        self.dabs
    }

    /// Whether this stroke mixes with the colours under it (the smudge brush, or any brush with
    /// colour pickup).
    pub fn is_wet(&self) -> bool {
        self.wet
    }

    /// The stroke's glaze tables (made here if the stroke began without them).
    fn glazes(&mut self) -> Arc<(Glaze, Glaze)> {
        let step = self.brush.spacing.clamp(0.02, 1.0);
        self.glazes.get_or_insert_with(|| Arc::new((Glaze::new(step), Glaze::new((step * 3.0).min(1.0))))).clone()
    }

    /// Rasterise dabs into the surface.
    pub fn add(&mut self, surface: &mut Surface, dabs: &[Dab]) {
        for dab in dabs {
            self.add_one(surface, dab);
        }
    }

    fn add_one(&mut self, surface: &mut Surface, dab: &Dab) {
        if !(dab.x.is_finite() && dab.y.is_finite() && dab.radius.is_finite()) {
            return;
        }
        let (x0, y0, x1, y1) = dab.bounds();
        let (w, h) = (surface.width() as i64, surface.height() as i64);
        let (x0, y0, x1, y1) = (x0.max(0), y0.max(0), x1.min(w - 1), y1.min(h - 1));
        if x0 > x1 || y0 > y1 {
            return;
        }
        self.dabs += 1;
        self.thicken(surface, dab, (x0, y0, x1, y1));
        if self.wet {
            self.add_wet(surface, dab, (x0, y0, x1, y1));
            return;
        }
        let (sin, cos) = dab.angle.sin_cos();
        let ctx = Dry {
            shape: &self.shape,
            color: self.color,
            alpha: self.brush.color[3],
            opacity: (self.brush.opacity * 255.0).round().clamp(0.0, 255.0) as u32,
            opacity_f: self.brush.opacity.clamp(0.0, 1.0),
            straight: self.brush.color,
            deep: surface.is_deep(),
            eraser: self.brush.kind == BrushKind::Eraser,
            compose: self.brush.compose,
            build: self.brush.kind.builds_up(),
            cos,
            sin,
        };
        let bounds = (x0, y0, x1, y1);
        let skip_missing = ctx.eraser; // nothing to erase in a missing tile
        stamp_tiles(surface, &mut self.coverage, bounds, Track::Always, skip_missing, ctx.deep, &|at, px, fine, cov, original| {
            ctx.stamp(dab, bounds, at, px, fine, cov, original)
        });
    }

    /// Thick paint: the dab adds its coverage to the paint's thickness (every brush width of
    /// travel lays about two coats where the tip is full). Erasers and the smudge lay no paint.
    fn thicken(&mut self, surface: &mut Surface, dab: &Dab, bounds: (i64, i64, i64, i64)) {
        if self.flat || self.brush.impasto.is_none() || matches!(self.brush.kind, BrushKind::Eraser | BrushKind::Smudge) {
            return;
        }
        // the budget: past it the stroke keeps flat paint, and its buffers (8 KB a tile) go now,
        // before they can grow with the stroke
        let t = TILE as i64;
        let (x0, y0, x1, y1) = bounds;
        let touches = ((x1 / t - x0 / t + 1) * (y1 / t - y0 / t + 1)).max(0) as usize;
        if self.thick.len() + touches > relief_tiles() {
            self.flat = true;
            self.thick = HashMap::new();
            return;
        }
        let per_dab = self.brush.spacing.clamp(0.02, 1.0) * 2.0 * COAT;
        let (sin, cos) = dab.angle.sin_cos();
        let shape = &self.shape;
        stamp_tiles(surface, &mut self.thick, bounds, Track::WhereHit, false, false, &|(tx, ty), _px, _, cov, _| {
            let t = TILE as i64;
            let (bx, by) = (tx * t, ty * t);
            let (x0, y0, x1, y1) = bounds;
            for y in y0.max(by)..=y1.min(by + t - 1) {
                for x in x0.max(bx)..=x1.min(bx + t - 1) {
                    let a = dab.coverage(x, y, shape, cos, sin);
                    if a <= 0.0 {
                        continue;
                    }
                    if cov.is_empty() {
                        cov.resize(TILE_PIXELS, 0);
                    }
                    if let Some(c) = cov.get_mut(((y - by) * t + (x - bx)) as usize) {
                        *c = c.saturating_add((a * per_dab).round() as u16);
                    }
                }
            }
        });
    }

    /// Thick paint, when the stroke ends: the thickness becomes a height (`1 − e^(−coats)`, so
    /// thick paint flattens out instead of growing without end) and the slope of that height along
    /// the light's direction brightens the slopes that face it and darkens the others. Strokes over
    /// [`MAX_EDGE_TILES`] tiles keep their flat paint.
    fn finish_impasto(&self, surface: &mut Surface) {
        let Some(imp) = self.brush.impasto else { return };
        if self.flat || self.thick.is_empty() || imp.depth <= 0.0 {
            return;
        }
        let cols = surface.width().div_ceil(TILE) as i64;
        let rows = surface.height().div_ceil(TILE) as i64;
        let t = TILE as i64;
        let height = |x: i64, y: i64| -> f32 {
            if x < 0 || y < 0 || x >= cols * t || y >= rows * t {
                return 0.0;
            }
            let i = ((y / t) * cols + x / t) as u32;
            let coats = self.thick.get(&i).and_then(|c| c.get(((y % t) * t + x % t) as usize)).map(|v| *v as f32 / COAT).unwrap_or(0.0);
            1.0 - (-coats).exp()
        };
        let (ly, lx) = imp.light.to_radians().sin_cos();
        // the slope of a pixel is a difference over two pixels: scaled so that paint of full depth
        // rising over about 4 px turns a slope fully to or away from the light
        let gain = imp.depth * 4.0;
        let (lift, dim) = (0.25 + 0.5 * imp.shine, 0.45);
        let todo: Vec<u32> = self.thick.keys().copied().collect();
        let view: &Surface = surface;
        let work = |index: u32| -> Option<(u32, Vec<u8>)> {
            let tile = view.tile(index)?;
            let (bx, by) = ((index as i64 % cols) * t, (index as i64 / cols) * t);
            let mut px = tile.bytes().to_vec();
            let mut changed = false;
            for ly_ in 0..t {
                for lx_ in 0..t {
                    let (x, y) = (bx + lx_, by + ly_);
                    let i = ((ly_ * t + lx_) * 4) as usize;
                    let Some(p) = px.get_mut(i..i + 4) else { continue };
                    if p[3] == 0 || height(x, y) <= 0.0 {
                        continue;
                    }
                    let gx = height(x + 1, y) - height(x - 1, y);
                    let gy = height(x, y + 1) - height(x, y - 1);
                    // the surface's normal leans against the slope, (−∇h, 1): a slope that falls
                    // away towards the light faces it
                    let shade = (-(gx * lx + gy * ly) * gain).clamp(-1.0, 1.0);
                    if shade.abs() < 1e-3 {
                        continue;
                    }
                    let a = p[3] as f32;
                    for c in p.iter_mut().take(3) {
                        let v = *c as f32;
                        let out = if shade > 0.0 { v + (a - v) * shade * lift } else { v * (1.0 + shade * dim) };
                        *c = out.round().clamp(0.0, a) as u8;
                    }
                    changed = true;
                }
            }
            changed.then_some((index, px))
        };
        let done = rework_tiles(&todo, &work);
        for (index, px) in done {
            if let Some(tile) = surface.tile_mut(index) {
                tile.bytes_mut().copy_from_slice(&px);
            }
        }
    }

    /// One dab of a wet brush. The brush carries a load of paint. A painting brush starts with
    /// its colour and mixes the colour of the layer under it into the load; the smudge brush
    /// starts with the layer's colour and lets go of it gradually, so the colour is dragged along.
    /// Each dab then lays the load onto the pixels under it. Flow, opacity and pickup are per
    /// brush width of travel, not per dab, so the look does not change with the spacing.
    fn add_wet(&mut self, surface: &mut Surface, dab: &Dab, (x0, y0, x1, y1): (i64, i64, i64, i64)) {
        let smudge = self.brush.kind == BrushKind::Smudge;
        if smudge && self.brush.wet.pickup >= 1.0 {
            self.add_blur(surface, dab, (x0, y0, x1, y1));
            return;
        }
        let step = self.brush.spacing.clamp(0.02, 1.0);
        let rate = |p: f32| 1.0 - (1.0 - p.clamp(0.0, 0.999)).powf(step);
        let avg = average_under(surface, dab);
        let first = self.load.is_none();
        let paint = {
            let c = self.color;
            // water thins the paint: the same colour, less of it
            let thin = 1.0 - 0.85 * self.brush.wet.dilution;
            [c[0] as f32 / 255.0 * thin, c[1] as f32 / 255.0 * thin, c[2] as f32 / 255.0 * thin, c[3] as f32 / 255.0 * thin]
        };
        let load = self.load.get_or_insert(if smudge { avg } else { paint });
        let k = rate(self.brush.wet.pickup);
        if smudge {
            if !first {
                for c in 0..4 {
                    load[c] += (avg[c] - load[c]) * k;
                }
            }
        } else if avg[3] > 0.0 && load[3] > 0.0 {
            // mix the colours, not the transparency: paint does not thin out on blank canvas
            let w = (k * avg[3]).clamp(0.0, 1.0);
            for c in 0..3 {
                let (own, theirs) = (load[c] / load[3], avg[c] / avg[3]);
                load[c] = (own + (theirs - own) * w).clamp(0.0, 1.0) * load[3];
            }
        }
        let load = *load;
        // the brush runs dry: each brush width of travel leaves less paint in it
        if !smudge
            && self.brush.wet.dry > 0.0
            && let Some(l) = self.load.as_mut()
        {
            let keep = (1.0 - 0.35 * self.brush.wet.dry).powf(step);
            for c in l.iter_mut() {
                *c *= keep;
            }
        }
        let track = !smudge && (self.brush.wet.edge > 0.0 || self.brush.wet.bleed > 0.0);
        let (sin, cos) = dab.angle.sin_cos();
        let glazes = self.glazes();
        let ctx = WetDab {
            track,
            shape: &self.shape,
            load,
            smudge,
            // watery paint goes on as a thin glaze: less of it per brush width of travel
            opacity: self.brush.opacity * if smudge { 1.0 } else { 1.0 - 0.7 * self.brush.wet.dilution },
            glaze: &glazes.0,
            salt: self.dabs,
            locked: self.brush.compose == Compose::KeepAlpha,
            cos,
            sin,
        };
        let bounds = (x0, y0, x1, y1);
        let track = if track { Track::WhereHit } else { Track::Never };
        stamp_tiles(surface, &mut self.coverage, bounds, track, false, false, &|at, px, _, cov, _| ctx.stamp(dab, bounds, at, px, cov));
    }

    /// One dab of the blur: the smudge brush at full pickup. Every pixel under the dab moves
    /// towards the mean of its own neighbourhood (a box 0.6 of the dab's radius wide), so
    /// edges soften in place and nothing is carried along the stroke. The strength is per brush
    /// width of travel, like the other wet brushes.
    fn add_blur(&mut self, surface: &mut Surface, dab: &Dab, (x0, y0, x1, y1): (i64, i64, i64, i64)) {
        let r = ((dab.radius * 0.3).round() as i64).clamp(1, 8);
        let (w, h) = ((x1 - x0 + 1) as usize, (y1 - y0 + 1) as usize);
        let (pw, ph) = (w + 2 * r as usize, h + 2 * r as usize);
        // the region with a margin, premultiplied, as floats
        let mut padded = vec![[0.0f32; 4]; pw * ph];
        for py in 0..ph {
            for px in 0..pw {
                let p = surface.pixel(x0 - r + px as i64, y0 - r + py as i64);
                padded[py * pw + px] = [p[0] as f32, p[1] as f32, p[2] as f32, p[3] as f32];
            }
        }
        // box blur: along the rows, then down the columns, with running sums
        let win = (2 * r + 1) as f32;
        let mut rows = vec![[0.0f32; 4]; w * ph];
        for py in 0..ph {
            let mut sum = [0.0f32; 4];
            for px in 0..(2 * r as usize) {
                for c in 0..4 {
                    sum[c] += padded[py * pw + px][c];
                }
            }
            for x in 0..w {
                let add = padded[py * pw + x + 2 * r as usize];
                for c in 0..4 {
                    sum[c] += add[c];
                    rows[py * w + x][c] = sum[c] / win;
                    sum[c] -= padded[py * pw + x][c];
                }
            }
        }
        let mut blurred = vec![[0.0f32; 4]; w * h];
        for x in 0..w {
            let mut sum = [0.0f32; 4];
            for py in 0..(2 * r as usize) {
                for c in 0..4 {
                    sum[c] += rows[py * w + x][c];
                }
            }
            for y in 0..h {
                let add = rows[(y + 2 * r as usize) * w + x];
                for c in 0..4 {
                    sum[c] += add[c];
                    blurred[y * w + x][c] = sum[c] / win;
                    sum[c] -= rows[y * w + x][c];
                }
            }
        }
        let (sin, cos) = dab.angle.sin_cos();
        let glazes = self.glazes();
        let ctx = BlurDab {
            shape: &self.shape,
            blurred: &blurred,
            width: w,
            // softening is much slower than smearing for the same travel: three times the strength
            glaze: &glazes.1,
            opacity: self.brush.opacity,
            salt: self.dabs,
            cos,
            sin,
        };
        let bounds = (x0, y0, x1, y1);
        stamp_tiles(surface, &mut self.coverage, bounds, Track::Never, false, false, &|at, px, _, _, _| ctx.stamp(dab, bounds, at, px));
    }

    /// Watercolour edges, when the stroke ends: pigment pools along the inside of the stroke's
    /// edge (darker there), and paint bleeds a little way past it into the paper in a ragged,
    /// hashed pattern (so a replay gives the same pixels). Works from the stroke's footprint;
    /// strokes over [`MAX_EDGE_TILES`] tiles keep their edges as they are.
    fn finish_edges(&self, surface: &mut Surface) {
        let (edge, bleed) = (self.brush.wet.edge, self.brush.wet.bleed);
        if (edge <= 0.0 && bleed <= 0.0) || self.brush.kind == BrushKind::Eraser || self.brush.kind == BrushKind::Smudge || self.coverage.is_empty() {
            return;
        }
        if self.coverage.len() > MAX_EDGE_TILES {
            return;
        }
        let r = ((self.brush.size * 0.12).round() as i64).clamp(2, 12);
        let cols = surface.width().div_ceil(TILE) as i64;
        let rows = surface.height().div_ceil(TILE) as i64;
        let t = TILE as i64;
        // the touched tiles and, for bleeding, their neighbours (r is less than a tile)
        let mut todo: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
        for &i in self.coverage.keys() {
            let (tx, ty) = (i as i64 % cols, i as i64 / cols);
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let (nx, ny) = (tx + dx, ty + dy);
                    if (0..cols).contains(&nx) && (0..rows).contains(&ny) && (bleed > 0.0 || (dx, dy) == (0, 0)) {
                        todo.insert((ny * cols + nx) as u32);
                    }
                }
            }
        }
        let cov_at = |x: i64, y: i64| -> f32 {
            if x < 0 || y < 0 || x >= cols * t || y >= rows * t {
                return 0.0;
            }
            let i = ((y / t) * cols + x / t) as u32;
            self.coverage.get(&i).and_then(|c| c.get(((y % t) * t + x % t) as usize)).map(|v| *v as f32 / 65535.0).unwrap_or(0.0)
        };
        let paint = premultiply(self.brush.color);
        // with the layer's transparency locked, pooling only darkens and nothing bleeds out
        let locked = self.brush.compose == Compose::KeepAlpha;
        let n = (t + 2 * r) as usize;
        let win = (2 * r + 1) as f32;
        let todo: Vec<u32> = todo.into_iter().collect();
        // one tile's edges: its new pixels, or `None` when no stroke is near it
        let view: &Surface = surface;
        let work = |index: u32| -> Option<(u32, Vec<u8>)> {
            let (bx, by) = ((index as i64 % cols) * t, (index as i64 / cols) * t);
            // the footprint around this tile, then its local mean (a box blur, rows then columns)
            // the inside of the stroke (its footprint past a threshold), so a soft brush still
            // has a definite edge
            let mut pad = vec![0.0f32; n * n];
            for (k, v) in pad.iter_mut().enumerate() {
                let c = cov_at(bx - r + (k % n) as i64, by - r + (k / n) as i64);
                *v = ((c - 0.12) / 0.3).clamp(0.0, 1.0);
            }
            if pad.iter().all(|v| *v == 0.0) {
                return None;
            }
            let mut rowsum = vec![0.0f32; n * TILE as usize];
            for y in 0..n {
                let mut acc: f32 = pad[y * n..y * n + 2 * r as usize].iter().sum();
                for x in 0..TILE as usize {
                    acc += pad[y * n + x + 2 * r as usize];
                    rowsum[y * TILE as usize + x] = acc / win;
                    acc -= pad[y * n + x];
                }
            }
            let mut mean = vec![0.0f32; TILE_PIXELS];
            for x in 0..TILE as usize {
                let mut acc: f32 = (0..2 * r as usize).map(|y| rowsum[y * TILE as usize + x]).sum();
                for y in 0..TILE as usize {
                    acc += rowsum[(y + 2 * r as usize) * TILE as usize + x];
                    mean[y * TILE as usize + x] = acc / win;
                    acc -= rowsum[y * TILE as usize + x];
                }
            }
            let mut px = match view.tile(index) {
                Some(tile) => tile.bytes().to_vec(),
                None => vec![0u8; TILE_PIXELS * 4],
            };
            for ly in 0..t {
                for lx in 0..t {
                    let li = (ly * t + lx) as usize;
                    let c = pad[((ly + r) as usize) * n + (lx + r) as usize];
                    let m = mean[li];
                    let i = li * 4;
                    if c > 0.0 && edge > 0.0 {
                        // inside the stroke near its edge the inside-mask is above its local mean
                        let e = ((c - m) * 2.0).clamp(0.0, 1.0) * edge;
                        if e > 0.0 && px[i + 3] > 0 {
                            let a = px[i + 3] as f32;
                            let a2 = if locked { a } else { (a * (1.0 + 1.2 * e)).min(255.0) };
                            let k = a2 / a * (1.0 - 0.45 * e);
                            for ch in 0..3 {
                                px[i + ch] = (px[i + ch] as f32 * k).round().clamp(0.0, a2) as u8;
                            }
                            px[i + 3] = a2.round() as u8;
                        }
                    } else if c <= 0.0 && bleed > 0.0 && m > 0.0 && !locked {
                        // just outside: a ragged fringe, strongest where most of the stroke is near
                        let (x, y) = (bx + lx, by + ly);
                        let noise = hash01(0xB1EE_D5EE_D000_0001, ((x as u64) << 24) ^ y as u64);
                        let reach = (m * 2.5).min(1.0);
                        let amount = if noise < reach { 0.45 * bleed * reach * self.brush.opacity } else { 0.0 };
                        if amount > 0.0 {
                            let k = (amount * 255.0).round().clamp(0.0, 255.0) as u8;
                            let out = over([px[i], px[i + 1], px[i + 2], px[i + 3]], scale_alpha(paint, k));
                            px[i..i + 4].copy_from_slice(&out);
                        }
                    }
                }
            }
            Some((index, px))
        };
        let done = rework_tiles(&todo, &work);
        for (index, px) in done {
            if let Some(tile) = surface.tile_mut(index) {
                tile.bytes_mut().copy_from_slice(&px);
            }
        }
    }

    /// Finish the stroke; returns the tiles as they were before it (the undo record).
    pub fn end(self, surface: &mut Surface) -> TileSnapshot {
        self.finish_edges(surface);
        self.finish_impasto(surface);
        if self.brush.kind == BrushKind::Eraser || self.wet || self.brush.compose == Compose::KeepAlpha {
            surface.prune();
        }
        surface.take_capture()
    }
}

/// `paint` laid over `base` with the alpha of `base` unchanged (premultiplied in and out).
/// Paint `paint` over `base` (both premultiplied) in a blend mode: where there is paint under it,
/// the paint's colour becomes the blend of the two (weighted by the paint under's opacity), then
/// goes over as usual.
fn blend_over(base: [u8; 4], paint: [u8; 4], mode: Compose) -> [u8; 4] {
    if paint[3] == 0 {
        return base;
    }
    let (ab, as_) = (base[3] as f32 / 255.0, paint[3] as f32 / 255.0);
    let straight = |p: [u8; 4], a: f32, k: usize| if a > 0.0 { (p[k] as f32 / 255.0 / a).min(1.0) } else { 0.0 };
    let mut c = [0u8; 4];
    for k in 0..3 {
        let (cb, cs) = (straight(base, ab, k), straight(paint, as_, k));
        let mixed = mode.blend(cb, cs).unwrap_or(cs);
        let v = (1.0 - ab) * cs + ab * mixed;
        c[k] = (v * as_ * 255.0).round().clamp(0.0, 255.0) as u8;
    }
    c[3] = paint[3];
    over(base, c)
}

fn keep_alpha(base: [u8; 4], paint: [u8; 4]) -> [u8; 4] {
    if base[3] == 0 || paint[3] == 0 {
        return base;
    }
    let mixed = over(base, paint);
    // the colour the pixel would have, at the pixel's own alpha
    let scale = base[3] as f32 / mixed[3].max(1) as f32;
    let c = |v: u8| ((v as f32 * scale).round().min(base[3] as f32)) as u8;
    [c(mixed[0]), c(mixed[1]), c(mixed[2]), base[3]]
}

/// A dab that touches this many tiles or more is stamped on several threads.
const PARALLEL_TILES: usize = 24;
/// Most threads one dab uses.
const MAX_THREADS: usize = 8;

#[cfg(test)]
thread_local! {
    /// Tests: stamp every dab on one thread, to compare with the threaded path.
    pub(crate) static SERIAL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
thread_local! {
    /// Tests: act as if the system could start no threads.
    pub(crate) static NO_THREADS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
thread_local! {
    /// Tests: a smaller thickness budget than [`MAX_EDGE_TILES`].
    pub(crate) static RELIEF_TILES: std::cell::Cell<usize> = const { std::cell::Cell::new(MAX_EDGE_TILES) };
}

/// Most tiles a stroke's thick paint may cover ([`MAX_EDGE_TILES`]: 32 MB of thickness buffers).
fn relief_tiles() -> usize {
    #[cfg(test)]
    {
        RELIEF_TILES.with(|s| s.get())
    }
    #[cfg(not(test))]
    {
        MAX_EDGE_TILES
    }
}

fn no_threads() -> bool {
    #[cfg(test)]
    {
        NO_THREADS.with(|s| s.get())
    }
    #[cfg(not(test))]
    {
        false
    }
}

fn serial() -> bool {
    #[cfg(test)]
    {
        SERIAL.with(|s| s.get())
    }
    #[cfg(not(test))]
    {
        false
    }
}

/// Everything a dry dab needs per tile, shared read-only between threads.
struct Dry<'a> {
    shape: &'a Shape,
    color: [u8; 4],
    alpha: u8,
    opacity: u32,
    /// `opacity` as a fraction, for 16-bit dabs.
    opacity_f: f32,
    /// The brush colour, straight.
    straight: [u8; 4],
    /// The surface keeps 16 bits per channel.
    deep: bool,
    eraser: bool,
    compose: Compose,
    build: bool,
    cos: f32,
    sin: f32,
}

impl Dry<'_> {
    /// Stamp `dab` into tile `(tx, ty)`: `px` its pixels, `cov` the stroke's coverage there,
    /// `original` the tile as it was before the stroke.
    #[allow(clippy::too_many_arguments)]
    fn stamp(
        &self,
        dab: &Dab,
        (x0, y0, x1, y1): (i64, i64, i64, i64),
        (tx, ty): (i64, i64),
        px: &mut [u8],
        mut fine: Option<&mut [i8]>,
        cov: &mut [u16],
        original: Option<&Tile>,
    ) {
        let t = TILE as i64;
        let (bx, by) = (tx * t, ty * t);
        let colour = match dab.color {
            Some(c) => premultiply([c[0], c[1], c[2], self.alpha]),
            None => self.color,
        };
        for y in y0.max(by)..=y1.min(by + t - 1) {
            for x in x0.max(bx)..=x1.min(bx + t - 1) {
                let a = dab.coverage(x, y, self.shape, self.cos, self.sin);
                if a <= 0.0 {
                    continue;
                }
                let li = ((y - by) * t + (x - bx)) as usize;
                let Some(c) = cov.get_mut(li) else { continue };
                let old = *c as f32 / 65535.0;
                let new = if self.build { old + a * (1.0 - old) } else { old.max(a) };
                if new <= old {
                    continue;
                }
                *c = (new * 65535.0).round() as u16;
                if let Some(f) = fine.as_deref_mut()
                    && matches!(self.compose, Compose::Normal | Compose::Behind)
                {
                    // 16 bits: the coverage and opacity unrounded, the base with its residuals
                    let base = original.map_or([0; 4], |o| tooncraft_raster::deep::get(o.bytes(), o.fine(), li));
                    let k = (new * self.opacity_f * 65535.0).round().clamp(0.0, 65535.0) as u16;
                    let s = match dab.color {
                        Some(c) => [c[0], c[1], c[2], self.alpha],
                        None => self.straight,
                    };
                    let paint = tooncraft_raster::deep::premultiply16(tooncraft_raster::deep::widen(s));
                    use tooncraft_raster::deep::{over16, scale16};
                    let out = match (self.eraser, self.compose) {
                        (true, Compose::Normal) => scale16(base, 65535 - k),
                        (true, _) => base,
                        (false, Compose::Behind) => over16(scale16(paint, k), base),
                        (false, _) => over16(base, scale16(paint, k)),
                    };
                    tooncraft_raster::deep::put(px, Some(f), li, out);
                    continue;
                }
                let k = ((new * self.opacity as f32).round() as u32).min(255) as u8;
                let i = li * 4;
                let base = match original {
                    Some(o) => {
                        let b = o.bytes();
                        [b[i], b[i + 1], b[i + 2], b[i + 3]]
                    }
                    None => [0; 4],
                };
                let paint = scale_alpha(colour, k);
                let out = match (self.eraser, self.compose) {
                    (true, Compose::Normal) => scale_alpha(base, 255 - k),
                    // erasing "behind", inside a locked layer or in a blend mode changes
                    // nothing sensible
                    (true, _) => base,
                    (false, Compose::Normal) => over(base, paint),
                    (false, Compose::Behind) => over(paint, base),
                    (false, Compose::KeepAlpha) => keep_alpha(base, paint),
                    (false, mode) => blend_over(base, paint, mode),
                };
                if let Some(dst) = px.get_mut(i..i + 4) {
                    dst.copy_from_slice(&out);
                }
            }
        }
    }
}

/// Work out new pixels for the tiles `todo` with `work` (`None`: leave that tile). The tiles are
/// independent: on several threads when there are many (the same pixels as one thread, tested),
/// here when there are few or no thread can be started.
fn rework_tiles<W>(todo: &[u32], work: &W) -> Vec<(u32, Vec<u8>)>
where
    W: Fn(u32) -> Option<(u32, Vec<u8>)> + Sync,
{
    let threads =
        if todo.len() < PARALLEL_TILES || serial() { 1 } else { std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, MAX_THREADS) };
    let per = todo.len().div_ceil(threads).max(1);
    let chunks: Vec<&[u32]> = todo.chunks(per).collect();
    let mut done: Vec<Option<Vec<(u32, Vec<u8>)>>> = vec![None; chunks.len()];
    if threads > 1 {
        std::thread::scope(|scope| {
            let handles: Vec<_> = chunks
                .iter()
                .map(|chunk| {
                    if no_threads() {
                        return None;
                    }
                    std::thread::Builder::new()
                        .name("tooncraft-tiles".into())
                        .spawn_scoped(scope, move || chunk.iter().filter_map(|i| work(*i)).collect::<Vec<_>>())
                        .ok()
                })
                .collect();
            for (slot, h) in done.iter_mut().zip(handles) {
                *slot = h.and_then(|h| h.join().ok());
            }
        });
    }
    for (slot, chunk) in done.iter_mut().zip(&chunks) {
        if slot.is_none() {
            *slot = Some(chunk.iter().filter_map(|i| work(*i)).collect());
        }
    }
    done.into_iter().flatten().flatten().collect()
}

/// Whether a dab keeps the stroke's coverage of the tiles it touches.
#[derive(Clone, Copy, PartialEq)]
enum Track {
    /// Every touched tile gets a coverage buffer (dry brushes recompute from it).
    Always,
    /// Only tiles where the dab left some coverage (wet brushes with edges: the footprint).
    WhereHit,
    /// No coverage (the stamp gets an empty slice).
    Never,
}

/// One tile's work for a dab: `(tx, ty)`, its pixels, the stroke's coverage there and the tile as
/// it was before the stroke.
type TileJob = (u32, i64, i64, Option<Arc<Tile>>, Vec<u16>, Vec<u8>, Option<Vec<i8>>);

/// Stamp one dab over the tiles its `bounds` touch with `f`. A dab that touches
/// [`PARALLEL_TILES`] tiles or more is stamped on several threads: its tiles are independent, so
/// each thread works on copies of some of them, written back in order; the result is the same
/// as one thread's (tested). `skip_missing` leaves out tiles that had no pixels before the stroke.
/// With `deep`, each tile's 16-bit residual plane is made if missing and passed to `f`.
#[allow(clippy::too_many_arguments)]
fn stamp_tiles<F>(
    surface: &mut Surface,
    coverage: &mut HashMap<u32, Vec<u16>>,
    (x0, y0, x1, y1): (i64, i64, i64, i64),
    track: Track,
    skip_missing: bool,
    deep: bool,
    f: &F,
) where
    F: Fn((i64, i64), &mut [u8], Option<&mut [i8]>, &mut Vec<u16>, Option<&Tile>) + Sync,
{
    let t = TILE as i64;
    let tiles: Vec<(u32, i64, i64)> = (y0 / t..=y1 / t)
        .flat_map(|ty| (x0 / t..=x1 / t).map(move |tx| (tx, ty)))
        .filter_map(|(tx, ty)| surface.tile_index(tx as u32, ty as u32).map(|i| (i, tx, ty)))
        .collect();
    let keep = |coverage: &mut HashMap<u32, Vec<u16>>, index: u32, cov: Vec<u16>| match track {
        Track::Always => {
            coverage.insert(index, cov);
        }
        // the stamp makes the buffer on its first hit: an empty one means nothing was hit
        Track::WhereHit if !cov.is_empty() => {
            coverage.insert(index, cov);
        }
        Track::WhereHit | Track::Never => {}
    };
    let take = |coverage: &mut HashMap<u32, Vec<u16>>, index: u32| match track {
        Track::Never => Vec::new(),
        Track::WhereHit => coverage.remove(&index).unwrap_or_default(),
        Track::Always => coverage.remove(&index).unwrap_or_else(|| vec![0u16; TILE_PIXELS]),
    };
    if tiles.len() < PARALLEL_TILES || serial() {
        for (index, tx, ty) in tiles {
            let original: Option<Arc<Tile>> = surface.original(index);
            if skip_missing && original.is_none() {
                continue;
            }
            let mut cov = take(coverage, index);
            if let Some(tile) = surface.tile_mut(index) {
                let (px, fine) = tile.planes_mut(deep);
                f((tx, ty), px, fine, &mut cov, original.as_deref());
            }
            keep(coverage, index, cov);
        }
        return;
    }
    let mut jobs: Vec<TileJob> = Vec::with_capacity(tiles.len());
    for (index, tx, ty) in tiles {
        let original = surface.original(index);
        if skip_missing && original.is_none() {
            continue;
        }
        let cov = take(coverage, index);
        let Some(tile) = surface.tile_mut(index) else {
            keep(coverage, index, cov);
            continue;
        };
        let (px, fine) = tile.planes_mut(deep);
        jobs.push((index, tx, ty, original, cov, px.to_vec(), fine.map(|f| f.to_vec())));
    }
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, MAX_THREADS);
    let per = jobs.len().div_ceil(threads).max(1);
    let stamp_chunk = |chunk: &mut [TileJob]| {
        for (_, tx, ty, original, cov, px, fine) in chunk.iter_mut() {
            f((*tx, *ty), px, fine.as_deref_mut(), cov, original.as_deref());
        }
    };
    // a chunk whose thread the system cannot start is stamped here afterwards: running out of
    // threads must not end the stroke (or the app)
    let mut started = vec![false; jobs.len().div_ceil(per)];
    std::thread::scope(|scope| {
        for (chunk, ok) in jobs.chunks_mut(per).zip(started.iter_mut()) {
            let work = &stamp_chunk;
            *ok = !no_threads() && std::thread::Builder::new().name("tooncraft-dab".into()).spawn_scoped(scope, move || work(chunk)).is_ok();
        }
    });
    for (chunk, ok) in jobs.chunks_mut(per).zip(started) {
        if !ok {
            stamp_chunk(chunk);
        }
    }
    for (index, _, _, _, cov, px, fine) in jobs {
        if let Some(tile) = surface.tile_mut(index) {
            let (dst, dst_fine) = tile.planes_mut(fine.is_some());
            dst.copy_from_slice(&px);
            if let (Some(d), Some(f)) = (dst_fine, fine) {
                d.copy_from_slice(&f);
            }
        }
        keep(coverage, index, cov);
    }
}

/// How much of the way to the paint a wet pixel moves in one dab: `1 − (1 − a)^step` for the
/// dab's coverage `a` (so the strength is per brush width of travel, whatever the spacing),
/// looked up in a table rather than raised to a power for every pixel.
struct Glaze(Box<[f32; GLAZE_STEPS + 1]>);

/// Table entries over 0 … 0.999 (the coverage is capped there).
const GLAZE_STEPS: usize = 1024;

impl Glaze {
    fn new(step: f32) -> Self {
        let mut t = Box::new([0.0f32; GLAZE_STEPS + 1]);
        for (i, v) in t.iter_mut().enumerate() {
            let a = i as f32 / GLAZE_STEPS as f32 * 0.999;
            *v = 1.0 - (1.0 - a).powf(step);
        }
        Glaze(t)
    }

    /// The table read with linear interpolation; `a` is clamped to 0 … 1.
    fn at(&self, a: f32) -> f32 {
        if !a.is_finite() {
            return 0.0;
        }
        let x = a.clamp(0.0, 0.999) / 0.999 * GLAZE_STEPS as f32;
        let i = (x as usize).min(GLAZE_STEPS - 1);
        let f = x - i as f32;
        let (lo, hi) = (self.0.get(i).copied().unwrap_or(0.0), self.0.get(i + 1).copied().unwrap_or(1.0));
        lo + (hi - lo) * f
    }
}

/// Everything a wet dab needs per tile, shared read-only between threads.
struct WetDab<'a> {
    shape: &'a Shape,
    load: Load,
    smudge: bool,
    opacity: f32,
    glaze: &'a Glaze,
    /// Keep the footprint (watercolour edges): the coverage buffer is made on the first hit.
    track: bool,
    salt: u64,
    locked: bool,
    cos: f32,
    sin: f32,
}

impl WetDab<'_> {
    /// Lay the load onto tile `(tx, ty)`; `cov` (empty when not tracked) takes the footprint.
    fn stamp(&self, dab: &Dab, (x0, y0, x1, y1): (i64, i64, i64, i64), (tx, ty): (i64, i64), px: &mut [u8], cov: &mut Vec<u16>) {
        let t = TILE as i64;
        let (bx, by) = (tx * t, ty * t);
        let load = self.load;
        for y in y0.max(by)..=y1.min(by + t - 1) {
            for x in x0.max(bx)..=x1.min(bx + t - 1) {
                let a = dab.coverage(x, y, self.shape, self.cos, self.sin) * self.opacity;
                if a <= 0.0 {
                    continue;
                }
                let d = self.glaze.at(a);
                let li = ((y - by) * t + (x - bx)) as usize;
                // the stroke's footprint, for its edges at the end
                if self.track && cov.is_empty() {
                    cov.resize(TILE_PIXELS, 0);
                }
                if let Some(c) = cov.get_mut(li) {
                    *c = (*c).max((a.min(1.0) * 65535.0) as u16);
                }
                let i = li * 4;
                let Some(p) = px.get_mut(i..i + 4) else { continue };
                let locked_alpha = self.locked.then_some(p[3]);
                // an unbiased rounding keeps slow blends moving
                let dither = hash01(self.salt, (x as u64) << 20 ^ y as u64);
                for c in 0..4 {
                    let cur = p[c] as f32;
                    let v = if self.smudge { cur + (load[c] * 255.0 - cur) * d } else { cur * (1.0 - load[3] * d) + load[c] * 255.0 * d };
                    p[c] = (v + dither).floor().clamp(0.0, 255.0) as u8;
                }
                if let Some(a0) = locked_alpha {
                    // the layer's transparency is locked: keep the old alpha, rescale the colour
                    let a1 = p[3].max(1) as f32;
                    for c in 0..3 {
                        p[c] = (p[c] as f32 * a0 as f32 / a1).round().min(a0 as f32) as u8;
                    }
                    p[3] = a0;
                }
                // keep the pixel a valid premultiplied colour
                let alpha = p[3];
                for c in 0..3 {
                    p[c] = p[c].min(alpha);
                }
            }
        }
    }
}

/// Everything a blur dab needs per tile, shared read-only between threads: the dab's region
/// blurred (`width` pixels wide, from the bounds' corner).
struct BlurDab<'a> {
    shape: &'a Shape,
    blurred: &'a [[f32; 4]],
    width: usize,
    glaze: &'a Glaze,
    opacity: f32,
    salt: u64,
    cos: f32,
    sin: f32,
}

impl BlurDab<'_> {
    fn stamp(&self, dab: &Dab, (x0, y0, x1, y1): (i64, i64, i64, i64), (tx, ty): (i64, i64), px: &mut [u8]) {
        let t = TILE as i64;
        let (bx, by) = (tx * t, ty * t);
        for y in y0.max(by)..=y1.min(by + t - 1) {
            for x in x0.max(bx)..=x1.min(bx + t - 1) {
                let a = dab.coverage(x, y, self.shape, self.cos, self.sin) * self.opacity;
                if a <= 0.0 {
                    continue;
                }
                let d = self.glaze.at(a);
                let i = (((y - by) * t + (x - bx)) * 4) as usize;
                let Some(target) = self.blurred.get((y - y0) as usize * self.width + (x - x0) as usize) else { continue };
                let Some(p) = px.get_mut(i..i + 4) else { continue };
                let dither = hash01(self.salt, (x as u64) << 20 ^ y as u64);
                for c in 0..4 {
                    let cur = p[c] as f32;
                    let v = cur + (target[c] - cur) * d;
                    // a pixel that is already its neighbourhood's mean stays as it is
                    if (v - cur).abs() >= 0.02 {
                        p[c] = (v + dither).floor().clamp(0.0, 255.0) as u8;
                    }
                }
                let alpha = p[3];
                for c in 0..3 {
                    p[c] = p[c].min(alpha);
                }
            }
        }
    }
}

/// The mean of the premultiplied colours under a dab (13 sample points inside its radius).
fn average_under(surface: &Surface, dab: &Dab) -> Load {
    let r = dab.radius.max(0.5);
    let mut sum = [0.0f32; 4];
    let mut n = 0.0;
    let mut add = |dx: f32, dy: f32| {
        let p = surface.pixel((dab.x + dx).floor() as i64, (dab.y + dy).floor() as i64);
        for c in 0..4 {
            sum[c] += p[c] as f32 / 255.0;
        }
        n += 1.0;
    };
    add(0.0, 0.0);
    for ring in [0.45f32, 0.85] {
        for k in 0..6 {
            let a = k as f32 * TAU / 6.0 + ring * 2.0;
            add(a.cos() * r * ring, a.sin() * r * ring);
        }
    }
    [sum[0] / n, sum[1] / n, sum[2] / n, sum[3] / n]
}

/// Paint a whole stroke in one call (commands, tests, replay). Returns the undo record.
pub fn paint(surface: &mut Surface, brush: Brush, samples: &[Sample]) -> TileSnapshot {
    paint_with(surface, brush, samples, Images::default())
}

/// [`paint`] with the brush's tip and grain images.
pub fn paint_with(surface: &mut Surface, brush: Brush, samples: &[Sample], images: Images) -> TileSnapshot {
    let mut engine = StrokeEngine::new(brush);
    let mut stroke = Stroke::begin_with(surface, brush, images);
    for s in samples {
        let d = engine.feed(*s);
        stroke.add(surface, &d);
    }
    let d = engine.finish();
    stroke.add(surface, &d);
    stroke.end(surface)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(n: usize, pressure: f32) -> Vec<Sample> {
        (0..n).map(|i| Sample::at(20.0 + i as f32 * 3.0, 50.0 + (i as f32 * 0.2).sin() * 10.0, pressure, i as f64 * 0.008)).collect()
    }

    fn max_alpha(s: &Surface) -> u8 {
        s.tiles().flat_map(|(_, t)| t.bytes().as_chunks::<4>().0.iter().map(|p| p[3]).collect::<Vec<_>>()).max().unwrap_or(0)
    }

    #[test]
    fn every_brush_paints_and_is_deterministic() {
        for kind in [BrushKind::Pencil, BrushKind::Ink, BrushKind::Airbrush, BrushKind::Chalk] {
            let mut a = Surface::new(400, 200).unwrap();
            let mut b = Surface::new(400, 200).unwrap();
            let brush = Brush::preset(kind);
            paint(&mut a, brush, &line(80, 0.8));
            paint(&mut b, brush, &line(80, 0.8));
            assert!(!a.is_empty(), "{kind:?} painted nothing");
            assert_eq!(a, b, "{kind:?} is not deterministic");
        }
    }

    #[test]
    fn overlapping_dabs_do_not_exceed_opacity() {
        let mut s = Surface::new(200, 200).unwrap();
        let brush = Brush { opacity: 0.5, ..Brush::preset(BrushKind::Ink) };
        // a stroke that crosses itself many times
        let pts: Vec<Sample> =
            (0..400).map(|i| Sample::at(100.0 + (i as f32 * 0.3).cos() * 40.0, 100.0 + (i as f32 * 0.7).sin() * 40.0, 1.0, i as f64 * 0.01)).collect();
        paint(&mut s, brush, &pts);
        assert!(max_alpha(&s) <= 128, "alpha {}", max_alpha(&s));
        assert!(max_alpha(&s) >= 120);
    }

    #[test]
    fn faint_glazes_add_up_on_a_16_bit_surface_and_threads_agree() {
        // forty strokes at 1 % over the same spot: the true coverage is 1 − 0.99⁴⁰ ≈ 33 %
        let glaze = |deep: bool| {
            let mut s = Surface::new(200, 100).unwrap();
            s.set_deep(deep);
            let brush = Brush { opacity: 0.01, size: 30.0, ..Brush::preset(BrushKind::Ink) };
            for _ in 0..40 {
                paint(&mut s, brush, &[Sample::at(90.0, 50.0, 1.0, 0.0), Sample::at(110.0, 50.0, 1.0, 0.05)]);
            }
            s
        };
        let want = 1.0 - 0.99f32.powi(40);
        let deep = glaze(true).pixel16(100, 50)[3] as f32 / 65535.0;
        let flat = glaze(false).pixel(100, 50)[3] as f32 / 255.0;
        assert!((deep - want).abs() < 0.003, "16 bits: {deep} vs {want}");
        assert!((flat - want).abs() > 0.03, "8 bits drift: {flat} vs {want}");
        // the 8-bit part of a 16-bit drawing is its rounded value
        let d = glaze(true);
        assert_eq!(d.pixel(100, 50)[3] as u32, (d.pixel16(100, 50)[3] as u32 + 128) / 257);

        let big = |serial: bool| {
            super::SERIAL.with(|s| s.set(serial));
            let mut s = Surface::new(1200, 700).unwrap();
            s.set_deep(true);
            let pts: Vec<Sample> = (0..12).map(|i| Sample::at(300.0 + i as f32 * 40.0, 350.0, 0.8, i as f64 * 0.02)).collect();
            paint(&mut s, Brush { size: 600.0, opacity: 0.3, ..Brush::preset(BrushKind::Airbrush) }, &pts);
            super::SERIAL.with(|s| s.set(false));
            s
        };
        let (threaded, single) = (big(false), big(true));
        assert!(threaded.tiles().any(|(_, t)| t.fine().is_some()));
        assert_eq!(threaded, single);
    }

    #[test]
    fn airbrush_builds_up() {
        let mut once = Surface::new(200, 100).unwrap();
        let brush = Brush { opacity: 1.0, ..Brush::preset(BrushKind::Airbrush) };
        let pts: Vec<Sample> = (0..2).map(|i| Sample::at(100.0, 50.0, 1.0, i as f64)).collect();
        paint(&mut once, brush, &pts);
        let back_and_forth: Vec<Sample> = (0..60).map(|i| Sample::at(90.0 + (i % 2) as f32 * 20.0, 50.0, 1.0, i as f64 * 0.01)).collect();
        let mut many = Surface::new(200, 100).unwrap();
        paint(&mut many, brush, &back_and_forth);
        assert!(many.pixel(100, 50)[3] > once.pixel(100, 50)[3]);
    }

    #[test]
    fn big_dabs_on_several_threads_give_the_same_pixels_as_one_thread() {
        let stroke = |serial: bool, brush: Brush| {
            super::SERIAL.with(|s| s.set(serial));
            let mut s = Surface::new(1600, 900).unwrap();
            let pts: Vec<Sample> = (0..30).map(|i| Sample::at(300.0 + i as f32 * 30.0, 450.0 + (i as f32 * 0.3).sin() * 80.0, 0.8, i as f64 * 0.02)).collect();
            let undo = paint(&mut s, brush, &pts);
            super::SERIAL.with(|s| s.set(false));
            (s, undo)
        };
        for brush in [
            Brush { size: 700.0, ..Brush::preset(BrushKind::Airbrush) },
            Brush { size: 600.0, ..Brush::preset(BrushKind::Chalk) },
            Brush { size: 500.0, compose: Compose::Multiply, ..Brush::preset(BrushKind::Ink) },
        ] {
            let (threaded, undo) = stroke(false, brush);
            let (single, _) = stroke(true, brush);
            assert!(!threaded.is_empty());
            assert_eq!(threaded, single, "{:?}", brush.kind);
            // and the one undo step still restores the canvas
            let mut back = threaded.clone();
            back.swap_snapshot(undo);
            back.prune();
            assert!(back.is_empty());
        }
        // a big eraser over paint, threaded and not
        let erase = |serial: bool| {
            let mut s = Surface::new(1200, 600).unwrap();
            paint(&mut s, Brush { size: 300.0, ..Brush::preset(BrushKind::Ink) }, &line(60, 1.0));
            super::SERIAL.with(|c| c.set(serial));
            paint(&mut s, Brush { size: 800.0, ..Brush::preset(BrushKind::Eraser) }, &line(60, 1.0));
            super::SERIAL.with(|c| c.set(false));
            s
        };
        assert_eq!(erase(false), erase(true));
    }

    #[test]
    fn the_glaze_table_matches_the_power_it_stands_for() {
        for step in [0.02f32, 0.07, 0.3, 1.0] {
            let g = super::Glaze::new(step);
            for k in 0..=1000 {
                let a = k as f32 / 1000.0;
                let exact = 1.0 - (1.0 - a.min(0.999)).powf(step);
                assert!((g.at(a) - exact).abs() < 0.01, "step {step}, a {a}: {} vs {exact}", g.at(a));
            }
            assert_eq!(g.at(0.0), 0.0);
            assert!(g.at(f32::NAN).is_finite() && g.at(-1.0) == 0.0 && g.at(9.0) <= 1.0);
        }
    }

    #[test]
    fn big_wet_dabs_on_several_threads_give_the_same_pixels_as_one_thread() {
        // a painted base, so the wet brushes have colour to pick up, smear and soften
        let base = || {
            let mut s = Surface::new(1600, 900).unwrap();
            paint(&mut s, Brush { size: 200.0, color: [200, 40, 30, 255], ..Brush::preset(BrushKind::Ink) }, &line(60, 1.0));
            paint(&mut s, Brush { size: 120.0, color: [20, 60, 220, 255], ..Brush::preset(BrushKind::Ink) }, &line(40, 0.7));
            s
        };
        let stroke = |serial: bool, brush: Brush| {
            let mut s = base();
            let pts: Vec<Sample> = (0..24).map(|i| Sample::at(260.0 + i as f32 * 34.0, 420.0 + (i as f32 * 0.3).sin() * 90.0, 0.8, i as f64 * 0.02)).collect();
            super::SERIAL.with(|c| c.set(serial));
            let undo = paint(&mut s, brush, &pts);
            super::SERIAL.with(|c| c.set(false));
            (s, undo)
        };
        let wc = Brush::preset(BrushKind::Watercolour);
        for brush in [
            Brush { size: 600.0, wet: crate::Wet { edge: 0.6, bleed: 0.5, dilution: 0.3, dry: 0.4, ..wc.wet }, ..wc },
            Brush { size: 500.0, compose: Compose::KeepAlpha, ..wc },
            Brush { size: 500.0, ..Brush::preset(BrushKind::Smudge) },
            Brush { size: 450.0, wet: crate::Wet { pickup: 1.0, ..Default::default() }, ..Brush::preset(BrushKind::Smudge) },
            Brush { size: 600.0, dual: Some(crate::Dual { count: 4, ..Default::default() }), ..wc },
        ] {
            let (threaded, undo) = stroke(false, brush);
            let (single, _) = stroke(true, brush);
            assert!(threaded != base(), "{:?} changed the canvas", brush.kind);
            assert!(threaded == single, "{:?} {:?}: threaded and single differ", brush.kind, brush.wet);
            // one undo step still gives back the canvas as it was
            let mut back = threaded.clone();
            back.swap_snapshot(undo);
            back.prune();
            let mut before = base();
            before.prune();
            assert!(back == before, "{:?}: undo gives back the canvas", brush.kind);
        }
    }

    #[test]
    fn big_wet_dabs_and_edges_are_stamped_here_when_no_thread_can_be_started() {
        let pts: Vec<Sample> = (0..16).map(|i| Sample::at(300.0 + i as f32 * 50.0, 450.0, 0.8, i as f64 * 0.02)).collect();
        let wc = Brush::preset(BrushKind::Watercolour);
        for brush in [
            Brush { size: 600.0, wet: crate::Wet { edge: 0.6, bleed: 0.5, ..wc.wet }, ..wc },
            Brush { size: 500.0, ..Brush::preset(BrushKind::Smudge) },
            Brush { size: 450.0, wet: crate::Wet { pickup: 1.0, ..Default::default() }, ..Brush::preset(BrushKind::Smudge) },
        ] {
            // paint under the stroke's path, half covering it, for the smudge and the blur to work on
            let before = || {
                let mut s = Surface::new(1600, 900).unwrap();
                let base: Vec<Sample> = pts.iter().map(|p| Sample { y: p.y + 100.0, ..*p }).collect();
                paint(&mut s, Brush { size: 200.0, color: [200, 40, 30, 255], ..Brush::preset(BrushKind::Ink) }, &base);
                s
            };
            let run = |no_threads: bool| {
                let mut s = before();
                super::NO_THREADS.with(|c| c.set(no_threads));
                paint(&mut s, brush, &pts);
                super::NO_THREADS.with(|c| c.set(false));
                s
            };
            let (fallback, threaded) = (run(true), run(false));
            assert!(fallback == threaded, "{:?}: the stroke is the same when no thread starts", brush.kind);
            assert!(fallback != before(), "{:?} still painted", brush.kind);
        }
    }

    #[test]
    fn a_big_dab_is_stamped_here_when_no_thread_can_be_started() {
        let brush = Brush { size: 700.0, ..Brush::preset(BrushKind::Airbrush) };
        let pts: Vec<Sample> = (0..20).map(|i| Sample::at(300.0 + i as f32 * 40.0, 450.0, 0.8, i as f64 * 0.02)).collect();
        let run = |no_threads: bool| {
            super::NO_THREADS.with(|s| s.set(no_threads));
            let mut s = Surface::new(1600, 900).unwrap();
            paint(&mut s, brush, &pts);
            super::NO_THREADS.with(|s| s.set(false));
            s
        };
        let (fallback, threaded) = (run(true), run(false));
        assert!(!fallback.is_empty(), "the stroke still painted");
        assert_eq!(fallback, threaded);
    }

    #[test]
    fn pressure_changes_width() {
        let width = |p: f32| {
            let mut s = Surface::new(400, 120).unwrap();
            let pts: Vec<Sample> = (0..60).map(|i| Sample::at(50.0 + i as f32 * 4.0, 60.0, p, i as f64 * 0.01)).collect();
            paint(&mut s, Brush { size: 20.0, ..Brush::preset(BrushKind::Ink) }, &pts);
            (0..120).filter(|y| s.pixel(150, *y)[3] > 128).count()
        };
        assert!(width(1.0) > width(0.2) + 5, "{} vs {}", width(1.0), width(0.2));
    }

    #[test]
    fn eraser_removes_and_undo_record_restores() {
        let mut s = Surface::new(300, 100).unwrap();
        paint(&mut s, Brush { size: 20.0, ..Brush::preset(BrushKind::Ink) }, &line(60, 1.0));
        let before = s.clone();
        let undo = paint(&mut s, Brush { size: 60.0, hardness: 1.0, ..Brush::preset(BrushKind::Eraser) }, &line(60, 1.0));
        assert!(s.tiles().map(|(_, t)| t.bytes().as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count()).sum::<usize>() < 50);
        s.swap_snapshot(undo);
        assert_eq!(s, before);
    }

    #[test]
    fn image_tip_stamps_its_shape() {
        // a tip that is only its left half: a horizontal stroke of it leaves a thinner trail than
        // a vertical one would not; simpler: a single dab covers only the left half
        let mut alpha = vec![0u8; 16 * 16];
        for y in 0..16 {
            for x in 0..8 {
                alpha[y * 16 + x] = 255;
            }
        }
        let tip = Arc::new(crate::Tip::new("half", 16, 16, alpha).unwrap());
        let mut s = Surface::new(128, 128).unwrap();
        let brush = Brush { size: 40.0, smoothing: crate::Smoothing { average: 0.0, ..Default::default() }, ..Brush::preset(BrushKind::Ink) };
        let mut st = Stroke::begin_with_tip(&mut s, brush, Some(tip));
        let dab = Dab {
            x: 64.0,
            y: 64.0,
            radius: 20.0,
            alpha: 1.0,
            angle: 0.0,
            roundness: 1.0,
            pressure: 1.0,
            color: None,
            cell: 0,
            along: 0.0,
            dual: Default::default(),
        };
        st.add(&mut s, &[dab]);
        st.end(&mut s);
        assert!(s.pixel(54, 64)[3] > 200 && s.pixel(74, 64)[3] == 0);
    }

    #[test]
    fn tilt_flattens_dabs() {
        let mut e = StrokeEngine::new(Brush { dynamics: crate::Dynamics { tilt: 1.0, ..Default::default() }, ..Brush::preset(BrushKind::Chalk) });
        let d = e.feed(Sample { x: 5.0, y: 5.0, pressure: 1.0, tilt_x: 0.0, tilt_y: 1.0, time: 0.0, rotation: 0.0 });
        assert!(d[0].roundness < 0.5);
        assert!((d[0].angle - std::f32::consts::FRAC_PI_2).abs() < 1e-4);
    }

    #[test]
    fn velocity_thins_ink() {
        let r = |dt: f64| {
            let mut e = StrokeEngine::new(Brush { smoothing: crate::Smoothing { average: 0.0, ..Default::default() }, ..Brush::preset(BrushKind::Ink) });
            let mut last = 0.0;
            for i in 0..20 {
                for d in e.feed(Sample::at(i as f32 * 20.0, 0.0, 1.0, i as f64 * dt)) {
                    last = d.radius;
                }
            }
            last
        };
        assert!(r(0.001) < r(0.5));
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(48))]
        /// Any sample stream (huge, negative, NaN coordinates, odd pressure) paints without panic
        /// and the undo record restores the surface exactly.
        #[test]
        fn hostile_samples_never_panic(
            pts in proptest::collection::vec((-1e4f32..1e4, -1e4f32..1e4, -2f32..2.0, -2f32..2.0, 0f64..10.0), 0..40),
            kind in 0usize..BrushKind::ALL.len(), size in -10f32..2000.0,
        ) {
            let mut s = Surface::new(256, 256).unwrap();
            let before = s.clone();
            let brush = Brush { size, ..Brush::preset(BrushKind::ALL[kind]) };
            let samples: Vec<Sample> = pts.iter().map(|p| Sample { x: p.0, y: p.1, pressure: p.2, tilt_x: p.3, tilt_y: 0.0, time: p.4, rotation: 0.0 }).collect();
            let undo = paint(&mut s, brush, &samples);
            s.swap_snapshot(undo);
            s.prune();
            proptest::prop_assert_eq!(s, before);
        }
    }
}

#[cfg(test)]
mod dynamics_tests {
    use super::*;
    use crate::{Curve, Dynamics, GrainKind, Response, Smoothing, Wet};

    fn plain(kind: BrushKind) -> Brush {
        Brush { smoothing: Smoothing { average: 0.0, catch_up: false, ..Default::default() }, ..Brush::preset(kind) }
    }

    fn dabs(brush: Brush, samples: &[Sample]) -> Vec<Dab> {
        let mut e = StrokeEngine::new(brush);
        let mut out: Vec<Dab> = samples.iter().flat_map(|s| e.feed(*s)).collect();
        out.extend(e.finish());
        out
    }

    fn row(n: usize, pressure: f32) -> Vec<Sample> {
        (0..n).map(|i| Sample::at(20.0 + i as f32 * 4.0, 50.0, pressure, i as f64 * 0.01)).collect()
    }

    fn with_response(f: impl FnOnce(&mut Response)) -> Brush {
        let mut dynamics = Dynamics { min_size: 0.01, ..Dynamics::linear(0.0, 0.0, 0.0, 0.01) };
        f(&mut dynamics.response);
        Brush { dynamics, size: 20.0, ..plain(BrushKind::Ink) }
    }

    #[test]
    fn the_curve_changes_how_pressure_maps_to_size() {
        let linear = with_response(|r| r.set(Target::Size, Source::Pressure, 1.0));
        let eased = with_response(|r| {
            r.set(Target::Size, Source::Pressure, 1.0);
            r.get_mut(Target::Size, Source::Pressure).curve = Curve::ease_in();
        });
        let radius = |b: Brush| dabs(b, &row(6, 0.5)).first().map(|d| d.radius).unwrap_or(0.0);
        assert!((radius(linear) - 5.0).abs() < 0.2, "{}", radius(linear));
        assert!(radius(eased) < radius(linear) * 0.8, "{} vs {}", radius(eased), radius(linear));
    }

    #[test]
    fn every_source_can_drive_every_scaled_target() {
        for target in [Target::Size, Target::Opacity, Target::Flow] {
            for source in [Source::Pressure, Source::Tilt, Source::Speed, Source::Rotation, Source::Random] {
                let brush = with_response(|r| r.set(target, source, 1.0));
                // two strokes with different inputs: pressure, tilt, speed, heading
                let a: Vec<Sample> = (0..30)
                    .map(|i| Sample { x: 10.0 + i as f32 * 2.0, y: 20.0, pressure: 1.0, tilt_x: 0.0, tilt_y: 0.0, time: i as f64 * 0.5, rotation: 0.0 })
                    .collect();
                let b: Vec<Sample> = (0..30)
                    .map(|i| Sample { x: 200.0, y: 10.0 + i as f32 * 12.0, pressure: 0.1, tilt_x: 0.9, tilt_y: 0.0, time: i as f64 * 0.0005, rotation: 0.0 })
                    .collect();
                // the mean size and strength of the dabs after the first (the speed is unknown there)
                let key = |ds: Vec<Dab>| {
                    let n = ds.len().saturating_sub(1).max(1) as f32;
                    (ds.iter().skip(1).map(|d| d.radius).sum::<f32>() / n, ds.iter().skip(1).map(|d| d.alpha).sum::<f32>() / n)
                };
                let (ka, kb) = (key(dabs(brush, &a)), key(dabs(brush, &b)));
                assert!(ka != kb || source == Source::Random, "{target:?} ignores {source:?}: {ka:?} {kb:?}");
            }
        }
    }

    #[test]
    fn random_jitter_varies_the_dabs_but_replays_exactly() {
        let brush = with_response(|r| r.set(Target::Size, Source::Random, 0.8));
        let (a, b) = (dabs(brush, &row(40, 1.0)), dabs(brush, &row(40, 1.0)));
        assert_eq!(a, b, "the same samples give the same dabs");
        let (lo, hi) = a.iter().fold((f32::MAX, 0.0f32), |m, d| (m.0.min(d.radius), m.1.max(d.radius)));
        assert!(hi > lo * 1.5, "no variation: {lo}..{hi}");
        let moved: Vec<Sample> = row(40, 1.0).into_iter().map(|s| Sample { y: s.y + 3.0, ..s }).collect();
        assert_ne!(
            a.iter().map(|d| d.radius).collect::<Vec<_>>(),
            dabs(brush, &moved).iter().map(|d| d.radius).collect::<Vec<_>>(),
            "another stroke jitters differently"
        );
    }

    #[test]
    fn scatter_moves_dabs_off_the_path_and_angle_jitter_turns_them() {
        let scatter = with_response(|r| r.set(Target::Scatter, Source::Random, 1.0));
        let off = dabs(scatter, &row(40, 1.0)).iter().filter(|d| (d.y - 50.0).abs() > 1.0).count();
        assert!(off > 10, "{off} dabs left the path");
        let turn = with_response(|r| r.set(Target::Angle, Source::Random, 0.5));
        let angles: Vec<f32> = dabs(turn, &row(40, 1.0)).iter().map(|d| d.angle).collect();
        assert!(angles.iter().any(|a| a.abs() > 0.5) && angles.iter().all(|a| a.abs() <= std::f32::consts::PI + 1e-3));
    }

    #[test]
    fn barrel_rotation_turns_the_dab() {
        let brush = with_response(|r| r.set(Target::Angle, Source::Barrel, 1.0));
        let turned = |rotation: f32| -> Vec<f32> {
            let pts: Vec<Sample> = row(6, 1.0).into_iter().map(|s| Sample { rotation, ..s }).collect();
            dabs(brush, &pts).iter().map(|d| d.angle).collect()
        };
        let (flat, quarter) = (turned(0.0), turned(0.25));
        assert!(!flat.is_empty() && flat.iter().all(|a| a.abs() < 1e-4), "{flat:?}");
        assert!(quarter.iter().all(|a| (a - std::f32::consts::FRAC_PI_2).abs() < 1e-3), "{quarter:?}");
        // without a mapping from the barrel, the rotation changes nothing
        let plain = with_response(|_| {});
        let still: Vec<Sample> = row(6, 1.0).into_iter().map(|s| Sample { rotation: 0.4, ..s }).collect();
        assert_eq!(dabs(plain, &still), dabs(plain, &row(6, 1.0)));
    }

    #[test]
    fn barrel_rotation_is_interpolated_the_short_way_round() {
        let a = Sample { rotation: 0.95, ..Sample::at(0.0, 0.0, 1.0, 0.0) };
        let b = Sample { rotation: 0.05, ..Sample::at(10.0, 0.0, 1.0, 0.1) };
        let mid = lerp_sample(&a, &b, 0.5).rotation;
        assert!(!(0.05..0.95).contains(&mid), "went the long way: {mid}");
    }

    #[test]
    fn tip_shape_sets_roundness_and_angle() {
        let blade = Brush { roundness: 0.2, angle: 90.0, ..with_response(|_| {}) };
        let d = dabs(blade, &row(4, 1.0));
        assert!(d.iter().all(|d| (d.roundness - 0.2).abs() < 1e-5 && (d.angle - std::f32::consts::FRAC_PI_2).abs() < 1e-4));
        // a thin blade turned upright covers a tall, narrow patch
        let mut s = Surface::new(80, 80).unwrap();
        let mut st = Stroke::begin(&mut s, Brush { size: 40.0, hardness: 1.0, ..blade });
        st.add(
            &mut s,
            &[Dab {
                x: 40.0,
                y: 40.0,
                radius: 20.0,
                alpha: 1.0,
                angle: std::f32::consts::FRAC_PI_2,
                roundness: 0.2,
                pressure: 1.0,
                color: None,
                cell: 0,
                along: 0.0,
                dual: Default::default(),
            }],
        );
        st.end(&mut s);
        let (tall, wide) = ((0..80).filter(|y| s.pixel(40, *y)[3] > 128).count(), (0..80).filter(|x| s.pixel(*x, 40)[3] > 128).count());
        assert!(tall > wide * 3, "{tall} tall, {wide} wide");
    }

    #[test]
    fn a_grain_image_decides_where_paint_lands() {
        // columns alternate between peak and valley, one image pixel per canvas pixel
        let mut alpha = vec![0u8; 8 * 8];
        for y in 0..8 {
            for x in 0..8 {
                alpha[y * 8 + x] = if x % 2 == 0 { 255 } else { 0 };
            }
        }
        let grain = Arc::new(crate::Tip::new("columns", 8, 8, alpha).unwrap());
        let brush = Brush { grain: 1.0, grain_kind: GrainKind::Image, grain_scale: 1.0, size: 30.0, hardness: 1.0, opacity: 1.0, ..plain(BrushKind::Chalk) };
        // light pressure only touches the peaks of the grain
        let pts: Vec<Sample> = (0..40).map(|i| Sample::at(30.0 + i as f32 * 2.0, 30.0, 0.3, i as f64 * 0.01)).collect();
        let mut s = Surface::new(120, 60).unwrap();
        paint_with(&mut s, brush, &pts, Images { grain: Some(grain), ..Images::default() });
        let (even, odd): (u32, u32) =
            (0..100).fold((0, 0), |(e, o), x| if x % 2 == 0 { (e + s.pixel(x, 30)[3] as u32, o) } else { (e, o + s.pixel(x, 30)[3] as u32) });
        assert!(even > odd * 3, "peaks {even} vs valleys {odd}");
        // without the image the brush falls back to paper instead of failing
        let mut t = Surface::new(120, 60).unwrap();
        paint(&mut t, brush, &pts);
        assert!(!t.is_empty());
    }

    #[test]
    fn grain_rotation_and_contrast_change_the_stroke() {
        let stroke = |angle: f32, contrast: f32| {
            let mut s = Surface::new(200, 80).unwrap();
            let brush =
                Brush { grain: 1.0, grain_kind: GrainKind::Canvas, grain_angle: angle, grain_contrast: contrast, size: 24.0, ..plain(BrushKind::Chalk) };
            let pts: Vec<Sample> = (0..60).map(|i| Sample::at(20.0 + i as f32 * 2.5, 40.0, 0.5, i as f64 * 0.01)).collect();
            paint(&mut s, brush, &pts);
            s
        };
        let base = stroke(0.0, 1.0);
        assert_ne!(stroke(30.0, 1.0), base, "rotation does nothing");
        assert_ne!(stroke(0.0, 3.0), base, "contrast does nothing");
        assert_eq!(stroke(30.0, 3.0), stroke(30.0, 3.0), "replays exactly");
    }

    #[test]
    fn built_in_grains_change_the_stroke() {
        let paint_with_kind = |kind: GrainKind| {
            let mut s = Surface::new(200, 80).unwrap();
            let brush = Brush { grain: 1.0, grain_kind: kind, size: 24.0, ..plain(BrushKind::Chalk) };
            let pts: Vec<Sample> = (0..60).map(|i| Sample::at(20.0 + i as f32 * 2.5, 40.0, 0.5, i as f64 * 0.01)).collect();
            paint(&mut s, brush, &pts);
            s
        };
        let paper = paint_with_kind(GrainKind::Paper);
        for kind in [GrainKind::Canvas, GrainKind::Speckle, GrainKind::Clouds] {
            assert_ne!(paint_with_kind(kind), paper, "{kind:?} looks like paper");
        }
    }

    fn block(s: &mut Surface, x0: u32, x1: u32, color: [u8; 4]) {
        for y in 20..60 {
            for x in x0..x1 {
                if let Some(i) = s.tile_index(x / TILE, y / TILE)
                    && let Some(t) = s.tile_mut(i)
                {
                    let (lx, ly) = (x % TILE, y % TILE);
                    let o = ((ly * TILE + lx) * 4) as usize;
                    t.bytes_mut()[o..o + 4].copy_from_slice(&premultiply(color));
                }
            }
        }
    }

    #[test]
    fn smudge_drags_colour_into_empty_space_and_is_one_undo_step() {
        let mut s = Surface::new(200, 80).unwrap();
        block(&mut s, 20, 70, [220, 30, 30, 255]);
        let before = s.clone();
        let brush = Brush { size: 24.0, flow: 0.9, wet: Wet { pickup: 0.2, ..Wet::default() }, ..plain(BrushKind::Smudge) };
        let pts: Vec<Sample> = (0..60).map(|i| Sample::at(50.0 + i as f32 * 2.0, 40.0, 1.0, i as f64 * 0.01)).collect();
        let undo = paint(&mut s, brush, &pts);
        let smear = s.pixel(90, 40);
        assert!(smear[3] > 40 && smear[0] > smear[2] + 30, "no red smear past the block: {smear:?}");
        assert!(s.pixel(160, 40)[3] < smear[3], "the smear thins out along the stroke");
        // reloading fully from the empty layer at every step leaves no smear behind
        let mut t = before.clone();
        paint(&mut t, Brush { wet: Wet { pickup: 1.0, ..Wet::default() }, ..brush }, &pts);
        assert!(t.pixel(110, 40)[3] < s.pixel(110, 40)[3] / 2, "{} vs {}", t.pixel(110, 40)[3], s.pixel(110, 40)[3]);
        s.swap_snapshot(undo);
        s.prune();
        let mut b = before;
        b.prune();
        assert_eq!(s, b);
    }

    #[test]
    fn huge_strokes_skip_their_edges_instead_of_stalling() {
        let mut s = Surface::new(16384, 16384).unwrap();
        let brush = Brush { wet: Wet { pickup: 0.3, edge: 1.0, bleed: 1.0, ..Wet::default() }, ..plain(BrushKind::Watercolour) };
        let mut st = Stroke::begin(&mut s, brush);
        // a footprint just over the cap (sparse: no pixels behind it)
        for i in 0..=crate::stroke::MAX_EDGE_TILES as u32 {
            st.coverage.insert(i, vec![u16::MAX; TILE_PIXELS]);
        }
        let t0 = std::time::Instant::now();
        st.end(&mut s);
        assert!(s.is_empty(), "no edge work was done");
        assert!(t0.elapsed().as_secs_f32() < 2.0);
    }

    #[test]
    fn smudging_empty_canvas_paints_nothing() {
        let mut s = Surface::new(100, 80).unwrap();
        paint(&mut s, plain(BrushKind::Smudge), &row(20, 1.0));
        assert!(s.is_empty());
    }

    #[test]
    fn wet_paint_picks_up_the_colour_under_it() {
        let ground = [20, 40, 230, 255];
        let stroke = |pickup: f32| {
            let mut s = Surface::new(240, 80).unwrap();
            block(&mut s, 0, 240, ground);
            let brush = Brush {
                color: [240, 220, 20, 255],
                size: 20.0,
                flow: 1.0,
                opacity: 1.0,
                hardness: 1.0,
                wet: Wet { pickup, ..Wet::default() },
                ..plain(BrushKind::Watercolour)
            };
            let pts: Vec<Sample> = (0..80).map(|i| Sample::at(20.0 + i as f32 * 2.5, 40.0, 1.0, i as f64 * 0.01)).collect();
            paint(&mut s, brush, &pts);
            unpremultiply_blue(s.pixel(190, 40))
        };
        let (dry, wet) = (stroke(0.0), stroke(0.8));
        assert!(wet > dry + 40, "blue from the ground should mix in: dry {dry}, wet {wet}");
    }

    fn unpremultiply_blue(p: [u8; 4]) -> i32 {
        tooncraft_raster::unpremultiply(p)[2] as i32
    }

    #[test]
    fn wet_strokes_replay_exactly() {
        let make = || {
            let mut s = Surface::new(160, 80).unwrap();
            block(&mut s, 10, 80, [200, 60, 60, 255]);
            let pts: Vec<Sample> = (0..50).map(|i| Sample::at(30.0 + i as f32 * 2.0, 38.0 + (i as f32 * 0.3).sin() * 6.0, 0.7, i as f64 * 0.01)).collect();
            paint(&mut s, Brush { size: 22.0, ..plain(BrushKind::Smudge) }, &pts);
            paint(&mut s, Brush { color: [30, 200, 60, 255], ..plain(BrushKind::Watercolour) }, &pts);
            s
        };
        assert_eq!(make(), make());
    }

    #[test]
    fn wet_strokes_keep_valid_premultiplied_pixels() {
        let mut s = Surface::new(120, 80).unwrap();
        block(&mut s, 10, 60, [255, 255, 255, 255]);
        let pts: Vec<Sample> = (0..40).map(|i| Sample::at(20.0 + i as f32 * 2.5, 40.0, 1.0, i as f64 * 0.01)).collect();
        paint(&mut s, Brush { size: 30.0, flow: 1.0, wet: Wet { pickup: 0.9, ..Wet::default() }, ..plain(BrushKind::Smudge) }, &pts);
        for (_, t) in s.tiles() {
            assert!(t.bytes().as_chunks::<4>().0.iter().all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]));
        }
    }
}
