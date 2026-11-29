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
/// The most pixel data one clean-up may produce (every cleaned sheet is kept until the undo step
/// is made, so a bad sheet late in the layer can still change nothing): 2 GiB.
pub const MAX_SCAN_BATCH_BYTES: u64 = 2 << 30;
/// The most a sheet may be turned against the first one (radians, 5°): more means the holes were
/// matched wrongly or the sheet is not on the same pegs.
pub const MAX_SHEET_TURN: f32 = 0.0873;
/// How far the distance between the outer holes may differ from the first sheet's (3 %).
pub const MAX_SPACING_CHANGE: f32 = 0.03;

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

/// Visit the connected regions (8-neighbours) of the pixels `hit` accepts inside
/// `(x0, y0, x1, y1)`. `f` gets each region's pixels and whether it touches the rectangle's
/// border, or `None` for a region larger than `limit` pixels (its pixels are not kept).
///
/// Memory is bounded: one state byte per pixel of the rectangle (at most [`MAX_SCAN_PIXELS`]),
/// and for the region being explored at most `limit + 1` pixels and `8 × (limit + 1)` stack
/// entries; a region that grows past `limit` stops growing and its pixels are marked large, so
/// every pixel is explored once.
fn regions(rect: (u32, u32, u32, u32), hit: impl Fn(u32, u32) -> bool, limit: u32, mut f: impl FnMut(Option<(&[(u32, u32)], bool)>)) {
    const UNSEEN: u8 = 0;
    const QUEUED: u8 = 1;
    const SMALL: u8 = 2;
    const LARGE: u8 = 3;
    let (x0, y0, x1, y1) = rect;
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let rw = (x1 - x0) as usize;
    let mut state = vec![UNSEEN; rw * (y1 - y0) as usize];
    let idx = |x: u32, y: u32| (y - y0) as usize * rw + (x - x0) as usize;
    let limit = limit as usize;
    let mut stack: Vec<(u32, u32)> = Vec::new();
    let mut region: Vec<(u32, u32)> = Vec::new();
    for sy in y0..y1 {
        for sx in x0..x1 {
            if state[idx(sx, sy)] != UNSEEN || !hit(sx, sy) {
                continue;
            }
            region.clear();
            stack.clear();
            state[idx(sx, sy)] = QUEUED;
            stack.push((sx, sy));
            let (mut large, mut border) = (false, false);
            while let Some((x, y)) = stack.pop() {
                region.push((x, y));
                border |= x == x0 || y == y0 || x + 1 == x1 || y + 1 == y1;
                if region.len() > limit {
                    large = true;
                }
                for (dx, dy) in [(-1i64, -1i64), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
                    let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                    if nx < x0 as i64 || ny < y0 as i64 || nx >= x1 as i64 || ny >= y1 as i64 {
                        continue;
                    }
                    let (nx, ny) = (nx as u32, ny as u32);
                    match state[idx(nx, ny)] {
                        LARGE => large = true,
                        UNSEEN if !large && hit(nx, ny) => {
                            state[idx(nx, ny)] = QUEUED;
                            stack.push((nx, ny));
                        }
                        _ => {}
                    }
                }
            }
            let mark = if large { LARGE } else { SMALL };
            for (x, y) in &region {
                state[idx(*x, *y)] = mark;
            }
            f(if large { None } else { Some((&region, border)) });
        }
    }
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
    let mut holes: Vec<Hole> = Vec::new();
    regions(rect, dark, cap, |r| {
        // too large, or cut by the band's or the sheet's edge: not a whole hole
        let Some((r, false)) = r else { return };
        let (mut bx0, mut by0, mut bx1, mut by1) = (u32::MAX, u32::MAX, 0, 0);
        let (mut sx, mut sy) = (0f64, 0f64);
        for (x, y) in r {
            bx0 = bx0.min(*x);
            by0 = by0.min(*y);
            bx1 = bx1.max(x + 1);
            by1 = by1.max(y + 1);
            sx += *x as f64 + 0.5;
            sy += *y as f64 + 0.5;
        }
        let (bw, bh) = ((bx1 - bx0) as f32, (by1 - by0) as f32);
        let size = r.len() as u32;
        // solid and the right size: not a line, not a large dark patch
        if bw >= lo && bh >= lo && bw <= hi && bh <= hi && size as f32 >= 0.55 * bw * bh {
            holes.push(Hole { x: (sx / r.len() as f64) as f32, y: (sy / r.len() as f64) as f32, area: size, bounds: (bx0, by0, bx1, by1) });
        }
    });
    if holes.len() < 2 {
        return None;
    }
    // a peg bar has two or three holes; many dark blobs are not holes
    if holes.len() > 8 {
        return None;
    }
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
    // the specks as a bit mask (one bit per pixel: 8 MB at the canvas cap)
    let mut clear = vec![0u64; (w as usize * h as usize).div_ceil(64)];
    {
        let painted = |x: u32, y: u32| img.pixel(x, y)[3] > 0;
        regions((0, 0, w, h), painted, max, |r| {
            for (x, y) in r.map(|(r, _)| r).unwrap_or_default() {
                let i = *y as usize * w as usize + *x as usize;
                if let Some(word) = clear.get_mut(i / 64) {
                    *word |= 1 << (i % 64);
                }
            }
        });
    }
    for (k, word) in clear.iter().enumerate() {
        if *word == 0 {
            continue;
        }
        for bit in 0..64 {
            if word & (1 << bit) != 0 {
                let i = k * 64 + bit;
                img.set_pixel((i % w as usize) as u32, (i / w as usize) as u32, [0; 4]);
            }
        }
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

/// Check that `p`'s holes match the first sheet's `t`: the same number, the outer ones as far
/// apart, and turned by no more than [`MAX_SHEET_TURN`]. A mismatch would line the sheet up
/// wrongly without a sign, so it is refused with what was found.
fn check_match(p: &Pegs, t: &Pegs, frame: u32) -> Result<()> {
    let bad = |m: String| Err(EngineError::Import(format!("frame {}: {m}; the sheets cannot be lined up", frame + 1)));
    if p.holes.len() != t.holes.len() {
        return bad(format!("{} peg holes found where the first sheet has {}", p.holes.len(), t.holes.len()));
    }
    let span = |p: &Pegs| {
        let (a, b) = (p.holes[0], p.holes[p.holes.len() - 1]);
        ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt()
    };
    let (sp, st) = (span(p), span(t).max(1.0));
    if (sp - st).abs() / st > MAX_SPACING_CHANGE {
        return bad(format!("the outer peg holes are {sp:.0} px apart where the first sheet's are {st:.0} px"));
    }
    let turn = (p.angle - t.angle).abs();
    if turn > MAX_SHEET_TURN {
        return bad(format!("the sheet is turned by {:.1}° (at most 5° is lined up)", turn.to_degrees()));
    }
    Ok(())
}

/// Clean up the scanned drawings of `layer` (see the module notes); one undo step.
pub(crate) fn clean_scans(e: &mut Engine, layer: usize, options: ScanCleanup) -> Result<()> {
    clean_scans_with(e, layer, options, &mut |_, _| true)
}

/// [`clean_scans`], telling `progress` how many sheets of how many are done after each one; when
/// it returns `false` the clean-up stops and nothing changes.
pub fn clean_scans_with(e: &mut Engine, layer: usize, options: ScanCleanup, progress: &mut dyn FnMut(usize, usize) -> bool) -> Result<()> {
    e.check_unlocked(layer)?;
    if e.is_stroking() {
        return Err(EngineError::Busy);
    }
    let o = options.sanitized();
    let (w, h) = (e.project.width(), e.project.height());
    if w as u64 * h as u64 > MAX_SCAN_PIXELS {
        return Err(EngineError::Import(format!("the canvas is larger than {} megapixels for scan clean-up", MAX_SCAN_PIXELS / 1_000_000)));
    }
    let drawings = layer_drawings(e, layer)?;
    // every cleaned sheet is held until the end: refuse a batch that could pass the budget
    let worst = drawings.len() as u64 * w as u64 * h as u64 * 4;
    if worst > MAX_SCAN_BATCH_BYTES {
        return Err(EngineError::Import(format!(
            "{} sheets at {w}×{h} are too many to clean up at once; clean up part of the layer (split it) and then the rest",
            drawings.len()
        )));
    }
    let total = drawings.len();
    let pegged = o.pegs != PegEdge::None && (o.register || o.erase_holes);
    // work out every new picture first: a sheet without holes changes nothing
    let mut target: Option<Pegs> = None;
    let mut out: Vec<(tooncraft_doc::DrawingId, Surface)> = Vec::new();
    for (done, (d, frame)) in drawings.into_iter().enumerate() {
        if !progress(done, total) {
            return Err(EngineError::Import("scan clean-up stopped; nothing was changed".into()));
        }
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
                    check_match(&p, t, frame)?;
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
    let _ = progress(total, total);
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
