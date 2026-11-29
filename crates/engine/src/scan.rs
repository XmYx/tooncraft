//! Scanned paper: peg-hole registration and clean-up of drawings imported from a scanner.
//!
//! Paper drawn on a peg bar has its peg holes punched along one edge. On a scan they show as
//! solid blobs darker than the paper (the scanner lid behind them). [`find_pegs`] finds them in
//! a band along that edge; [`clean_scans`] then, for every drawing of a layer:
//!
//! 1. **erases the holes** (paints them with the paper colour);
//! 2. **removes the paper**: each pixel's darkness against the paper colour becomes its opacity,
//!    and its colour is the ink that, laid on the paper, gives the scanned colour (so pencil
//!    greys and coloured lines keep their colour, and the drawing composes over anything);
//! 3. **despeckles**: specks of paint up to a set area are removed;
//! 4. **registers** it: turns and moves it so its holes sit where the first drawing's holes are
//!    (the line through the outer holes gives the angle, their centre the position), so a stack
//!    of sheets scanned a little askew plays back without wobble.
//!
//! Everything is one undo step, and a sheet whose holes cannot be found stops the whole command
//! before anything changes. Work is bounded: the canvas is at most [`MAX_SCAN_PIXELS`] and every
//! region search visits each pixel once.

use serde::{Deserialize, Serialize};
use tooncraft_raster::select::Affine;
use tooncraft_raster::{RgbaImage, Surface, premultiply, unpremultiply};

use crate::undo::{Entry, Part};
use crate::{Engine, EngineError, Result};

/// The largest canvas the scan tools work on (pixels).
pub const MAX_SCAN_PIXELS: u64 = 64_000_000;
/// The largest speck size that can be removed (pixels).
pub const MAX_SPECK: u32 = 2000;

/// The paper edge the peg holes are punched along.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PegEdge {
    /// No peg holes: no registration, no hole erasing.
    None,
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}

impl PegEdge {
    pub const ALL: [PegEdge; 5] = [PegEdge::None, PegEdge::Top, PegEdge::Bottom, PegEdge::Left, PegEdge::Right];
}

/// What [`clean_scans`] does.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScanCleanup {
    /// Where the peg holes are.
    pub pegs: PegEdge,
    /// Line every sheet up by its peg holes with the first one.
    pub register: bool,
    /// Erase the peg holes.
    pub erase_holes: bool,
    /// Make the paper transparent.
    pub remove_paper: bool,
    /// How much darker than the paper a pixel must be to keep any paint (0 … 0.5): it removes
    /// the paper's grain and scanner noise.
    pub paper_tolerance: f32,
    /// Specks of paint up to this many pixels are removed (0: off; with paper removal only).
    pub despeckle: u32,
}

impl Default for ScanCleanup {
    fn default() -> Self {
        Self { pegs: PegEdge::Top, register: true, erase_holes: true, remove_paper: true, paper_tolerance: 0.08, despeckle: 6 }
    }
}

impl ScanCleanup {
    pub fn sanitized(self) -> Self {
        Self {
            paper_tolerance: if self.paper_tolerance.is_finite() { self.paper_tolerance.clamp(0.0, 0.5) } else { 0.08 },
            despeckle: self.despeckle.min(MAX_SPECK),
            ..self
        }
    }
}

/// One peg hole found on a sheet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hole {
    /// Centre (canvas pixels).
    pub x: f32,
    pub y: f32,
    pub area: u32,
    /// Bounding box `(x0, y0, x1, y1)`, end exclusive.
    pub bounds: (u32, u32, u32, u32),
}

/// Where a sheet's peg holes are: their centre and the angle of the line through the outer two
/// (radians), and the holes themselves.
#[derive(Clone, Debug, PartialEq)]
pub struct Pegs {
    pub centre: (f32, f32),
    pub angle: f32,
    pub holes: Vec<Hole>,
}

/// A pixel's colour seen over white (unpainted parts of a scan count as paper).
fn on_white(p: [u8; 4]) -> [f32; 3] {
    let u = unpremultiply(p);
    let a = u[3] as f32 / 255.0;
    [0, 1, 2].map(|k| u[k] as f32 / 255.0 * a + (1.0 - a))
}

fn luma(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// The paper's colour: the average of the 80th–95th percentile of luminance, sampled on a grid
/// of about 40 000 points so a large scan costs little.
fn paper_colour(img: &RgbaImage) -> [f32; 3] {
    let step = ((img.width as u64 * img.height as u64 / 40_000).max(1) as f64).sqrt().ceil().max(1.0) as usize;
    let mut samples: Vec<(f32, [f32; 3])> = Vec::new();
    for y in (0..img.height).step_by(step) {
        for x in (0..img.width).step_by(step) {
            let c = on_white(img.pixel(x, y));
            samples.push((luma(c), c));
        }
    }
    if samples.is_empty() {
        return [1.0; 3];
    }
    samples.sort_by(|a, b| a.0.total_cmp(&b.0));
    let from = samples.len() * 80 / 100;
    let to = (samples.len() * 95 / 100).max(from + 1).min(samples.len());
    let n = (to - from) as f32;
    let mut c = [0.0f32; 3];
    for (_, s) in &samples[from..to] {
        for k in 0..3 {
            c[k] += s[k] / n;
        }
    }
    c
}

/// Connected regions (8-neighbours) of the pixels `hit` accepts inside `(x0, y0, x1, y1)`; each
/// pixel is visited once. A region keeps at most `max_area` of its pixels (its size still counts
/// them all).
fn regions(rect: (u32, u32, u32, u32), hit: impl Fn(u32, u32) -> bool, max_area: u32) -> Vec<(u32, Vec<(u32, u32)>)> {
    let (x0, y0, x1, y1) = rect;
    let rw = (x1 - x0) as usize;
    let mut seen = vec![false; rw * (y1 - y0) as usize];
    let mut out = Vec::new();
    let mut stack = Vec::new();
    for sy in y0..y1 {
        for sx in x0..x1 {
            let i = (sy - y0) as usize * rw + (sx - x0) as usize;
            if seen[i] || !hit(sx, sy) {
                continue;
            }
            seen[i] = true;
            let mut region = Vec::new();
            let mut size = 0u32;
            stack.push((sx, sy));
            while let Some((x, y)) = stack.pop() {
                size = size.saturating_add(1);
                if region.len() < max_area as usize {
                    region.push((x, y));
                }
                for (dx, dy) in [(-1i64, -1i64), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
                    let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                    if nx < x0 as i64 || ny < y0 as i64 || nx >= x1 as i64 || ny >= y1 as i64 {
                        continue;
                    }
                    let j = (ny as u32 - y0) as usize * rw + (nx as u32 - x0) as usize;
                    if !seen[j] && hit(nx as u32, ny as u32) {
                        seen[j] = true;
                        stack.push((nx as u32, ny as u32));
                    }
                }
            }
            out.push((size, region));
        }
    }
    out
}

/// The peg holes of a scanned sheet along `edge`: solid blobs much darker than the paper in the
/// outer eighth of the sheet, each between 0.6 % and 10 % of the edge's length across. `None`
/// when fewer than two are found.
pub fn find_pegs(img: &RgbaImage, edge: PegEdge) -> Option<Pegs> {
    let (w, h) = (img.width, img.height);
    if w < 16 || h < 16 {
        return None;
    }
    let band = |n: u32| (n / 8).max(4);
    let rect = match edge {
        PegEdge::Top => (0, 0, w, band(h)),
        PegEdge::Bottom => (0, h - band(h), w, h),
        PegEdge::Left => (0, 0, band(w), h),
        PegEdge::Right => (w - band(w), 0, w, h),
        PegEdge::None => return None,
    };
    let pl = luma(paper_colour(img));
    let dark = |x: u32, y: u32| luma(on_white(img.pixel(x, y))) < pl * 0.55;
    let horizontal = matches!(edge, PegEdge::Top | PegEdge::Bottom);
    let along = if horizontal { w } else { h } as f32;
    let (lo, hi) = ((along * 0.006).max(3.0), along * 0.10);
    let cap = (hi * hi) as u32 + 1;
    let mut holes: Vec<Hole> = regions(rect, dark, cap)
        .into_iter()
        .filter_map(|(size, r)| {
            if r.is_empty() || size > cap {
                return None;
            }
            let (mut bx0, mut by0, mut bx1, mut by1) = (u32::MAX, u32::MAX, 0, 0);
            let (mut sx, mut sy) = (0f64, 0f64);
            for (x, y) in &r {
                bx0 = bx0.min(*x);
                by0 = by0.min(*y);
                bx1 = bx1.max(x + 1);
                by1 = by1.max(y + 1);
                sx += *x as f64 + 0.5;
                sy += *y as f64 + 0.5;
            }
            let (bw, bh) = ((bx1 - bx0) as f32, (by1 - by0) as f32);
            // solid and the right size: not a line, not a large dark patch
            let solid = size as f32 >= 0.55 * bw * bh;
            (bw >= lo && bh >= lo && bw <= hi && bh <= hi && solid).then(|| Hole {
                x: (sx / r.len() as f64) as f32,
                y: (sy / r.len() as f64) as f32,
                area: size,
                bounds: (bx0, by0, bx1, by1),
            })
        })
        .collect();
    if holes.len() < 2 {
        return None;
    }
    // the three biggest are the peg bar's (a round hole and two slots)
    holes.sort_by_key(|a| std::cmp::Reverse(a.area));
    holes.truncate(3);
    holes.sort_by(|a, b| if horizontal { a.x.total_cmp(&b.x) } else { a.y.total_cmp(&b.y) });
    let (first, last) = (holes[0], holes[holes.len() - 1]);
    let angle = (last.y - first.y).atan2(last.x - first.x);
    let n = holes.len() as f32;
    let centre = (holes.iter().map(|h| h.x).sum::<f32>() / n, holes.iter().map(|h| h.y).sum::<f32>() / n);
    Some(Pegs { centre, angle, holes })
}

/// The map that puts `from`'s holes onto `to`'s (a turn about `from`'s centre and a move).
pub fn registration(from: &Pegs, to: &Pegs) -> Affine {
    let mut turn = to.angle - from.angle;
    // the line's direction is the same either way round
    while turn > std::f32::consts::FRAC_PI_2 {
        turn -= std::f32::consts::PI;
    }
    while turn < -std::f32::consts::FRAC_PI_2 {
        turn += std::f32::consts::PI;
    }
    Affine::about(from.centre, to.centre.0 - from.centre.0, to.centre.1 - from.centre.1, 1.0, 1.0, turn)
}

/// Paper to transparency: opacity from darkness against the paper, colour un-mixed from it.
fn remove_paper(img: &mut RgbaImage, paper: [f32; 3], tolerance: f32) {
    let pl = luma(paper).max(1e-3);
    for p in img.data.as_chunks_mut::<4>().0 {
        if p[3] == 0 {
            continue;
        }
        let u = unpremultiply(*p);
        let a0 = u[3] as f32 / 255.0;
        // the scanned colour, over the paper where the drawing is not opaque
        let c: [f32; 3] = [0, 1, 2].map(|k| u[k] as f32 / 255.0 * a0 + paper[k] * (1.0 - a0));
        let dark = ((pl - luma(c)) / pl - tolerance) / (1.0 - tolerance).max(1e-3);
        let a = dark.clamp(0.0, 1.0);
        if a <= 0.0 {
            *p = [0; 4];
            continue;
        }
        // the ink that over the paper at opacity a gives c: c = ink·a + paper·(1 − a)
        let ink = [0, 1, 2].map(|k| ((c[k] - paper[k] * (1.0 - a)) / a).clamp(0.0, 1.0));
        let q = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
        *p = premultiply([q(ink[0]), q(ink[1]), q(ink[2]), q(a)]);
    }
}

/// Remove connected specks of paint of at most `max` pixels.
fn despeckle(img: &mut RgbaImage, max: u32) {
    if max == 0 {
        return;
    }
    let (w, h) = (img.width, img.height);
    let small: Vec<(u32, u32)> = {
        let painted = |x: u32, y: u32| img.pixel(x, y)[3] > 0;
        regions((0, 0, w, h), painted, max + 1).into_iter().filter(|(size, _)| *size <= max).flat_map(|(_, r)| r).collect()
    };
    for (x, y) in small {
        img.set_pixel(x, y, [0; 4]);
    }
}

/// Paint the holes' boxes, grown a little for the antialiased rim, with `fill`.
fn erase(img: &mut RgbaImage, holes: &[Hole], fill: [u8; 4]) {
    for hole in holes {
        let (x0, y0, x1, y1) = hole.bounds;
        let g = ((x1 - x0).max(y1 - y0) / 6).max(2);
        for y in y0.saturating_sub(g)..(y1 + g).min(img.height) {
            for x in x0.saturating_sub(g)..(x1 + g).min(img.width) {
                img.set_pixel(x, y, fill);
            }
        }
    }
}

/// The drawings of `layer`, each once, in frame order, with their first frame.
fn layer_drawings(e: &Engine, layer: usize) -> Result<Vec<(tooncraft_doc::DrawingId, u32)>> {
    let l = e.project.layer(layer)?;
    let mut seen = std::collections::BTreeSet::new();
    Ok((0..e.project.length()).filter_map(|f| l.drawing_at(f).map(|d| (d, f))).filter(|(d, _)| seen.insert(*d)).collect())
}

/// Clean up the scanned drawings of `layer` (see the module notes); one undo step.
pub(crate) fn clean_scans(e: &mut Engine, layer: usize, options: ScanCleanup) -> Result<()> {
    e.check_unlocked(layer)?;
    if e.is_stroking() {
        return Err(EngineError::Busy);
    }
    let o = options.sanitized();
    let (w, h) = (e.project.width(), e.project.height());
    if w as u64 * h as u64 > MAX_SCAN_PIXELS {
        return Err(EngineError::Import(format!("the canvas is larger than {} megapixels for scan clean-up", MAX_SCAN_PIXELS / 1_000_000)));
    }
    let pegged = o.pegs != PegEdge::None && (o.register || o.erase_holes);
    // work out every new picture first: a sheet without holes changes nothing
    let mut target: Option<Pegs> = None;
    let mut out: Vec<(tooncraft_doc::DrawingId, Surface)> = Vec::new();
    for (d, frame) in layer_drawings(e, layer)? {
        let Some(s) = e.project.drawing(d) else { continue };
        let mut img = s.to_image();
        let pegs = if pegged {
            Some(find_pegs(&img, o.pegs).ok_or_else(|| EngineError::Import(format!("no peg holes found on frame {} (check the peg edge)", frame + 1)))?)
        } else {
            None
        };
        let paper = paper_colour(&img);
        if o.erase_holes
            && let Some(p) = &pegs
        {
            let q = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
            erase(&mut img, &p.holes, [q(paper[0]), q(paper[1]), q(paper[2]), 255]);
        }
        if o.remove_paper {
            remove_paper(&mut img, paper, o.paper_tolerance);
            despeckle(&mut img, o.despeckle);
        }
        if o.register
            && let Some(p) = pegs
        {
            match &target {
                None => target = Some(p),
                Some(t) => {
                    let mut flat = Surface::new(w, h)?;
                    flat.load_image(&img)?;
                    let mut moved = RgbaImage::transparent(w, h);
                    flat.composite_affine(&mut moved, (0, 0), &registration(&p, t), 1.0, None);
                    img = moved;
                }
            }
        }
        let mut cleaned = Surface::new(w, h)?;
        cleaned.load_image(&img)?;
        out.push((d, cleaned));
    }
    let mut parts = Vec::with_capacity(out.len());
    for (d, s) in out {
        let old = e.project.swap_drawing(d, Some(s));
        parts.push(Part::Drawing { id: d, surface: old });
    }
    if !parts.is_empty() {
        e.push(Entry { label: "Clean up scans".into(), parts });
    }
    Ok(())
}
