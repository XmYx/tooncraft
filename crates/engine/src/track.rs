//! Motion tracking of a point in footage: follow a small patch of a layer's pictures from frame
//! to frame and put the path on a peg, so drawings hung from it move with the footage (or, keyed
//! the other way round, so the footage holds still).
//!
//! The match is zero-mean normalised cross-correlation (a public, textbook measure that ignores
//! changes of brightness and contrast) of a square patch around the point, searched in a window
//! around where the point is expected (where it was, plus the step it just made), refined to a
//! fraction of a pixel with a parabola through the best score and its neighbours. Each frame's
//! patch comes from the frame before, so slow changes of look are followed. Tracking stops where
//! the best score falls under the confidence the user set: the point is lost (hidden, blurred,
//! left the picture). Work is capped before it starts.

use serde::{Deserialize, Serialize};
use tooncraft_doc::{DocError, PegId, PegKey, RenderOptions};
use tooncraft_raster::RgbaImage;

use crate::undo::{Entry, Part};
use crate::{Engine, EngineError, Result};

/// Largest patch half-width and search half-width (pixels).
pub const MAX_PATCH: u32 = 64;
pub const MAX_SEARCH: u32 = 256;
/// Most pixel comparisons one track may do.
pub const MAX_TRACK_WORK: u64 = 20_000_000_000;

/// How a point is tracked.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrackOptions {
    /// Half the patch side: the patch is `2·patch + 1` pixels square.
    pub patch: u32,
    /// How far from where it is expected the point is looked for, in pixels.
    pub search: u32,
    /// The lowest match score (0…1) that still counts as found.
    pub confidence: f32,
    /// Key the peg with the opposite move, so what is tracked holds still (stabilising).
    pub stabilise: bool,
}

impl Default for TrackOptions {
    fn default() -> Self {
        Self { patch: 10, search: 24, confidence: 0.6, stabilise: false }
    }
}

impl TrackOptions {
    pub fn sanitized(self) -> Self {
        let c = if self.confidence.is_finite() { self.confidence.clamp(0.0, 1.0) } else { 0.6 };
        Self { patch: self.patch.clamp(2, MAX_PATCH), search: self.search.clamp(1, MAX_SEARCH), confidence: c, stabilise: self.stabilise }
    }
}

/// What a track found: the point on each tracked frame, and where it was lost, if it was.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackResult {
    pub points: Vec<(u32, f32, f32)>,
    pub lost_at: Option<u32>,
}

/// A picture as brightness, 0…255 (over white, so empty canvas is light).
struct Gray {
    w: i64,
    h: i64,
    v: Vec<f32>,
}

impl Gray {
    fn of(img: &RgbaImage) -> Gray {
        let v = img
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| {
                // premultiplied colour over white
                let a = 255.0 - p[3] as f32;
                0.299 * (p[0] as f32 + a) + 0.587 * (p[1] as f32 + a) + 0.114 * (p[2] as f32 + a)
            })
            .collect();
        Gray { w: (img.width as i64).max(1), h: (img.height as i64).max(1), v }
    }

    fn at(&self, x: i64, y: i64) -> f32 {
        let (x, y) = (x.clamp(0, self.w - 1), y.clamp(0, self.h - 1));
        self.v.get((y * self.w + x) as usize).copied().unwrap_or(255.0)
    }

    /// The patch around (cx, cy), mean removed, and its spread; `None` for a flat patch.
    fn patch(&self, cx: i64, cy: i64, r: i64) -> Option<(Vec<f32>, f32)> {
        let mut p = Vec::with_capacity(((2 * r + 1) * (2 * r + 1)) as usize);
        for y in cy - r..=cy + r {
            for x in cx - r..=cx + r {
                p.push(self.at(x, y));
            }
        }
        let mean = p.iter().sum::<f32>() / p.len().max(1) as f32;
        let mut ss = 0.0;
        for v in &mut p {
            *v -= mean;
            ss += *v * *v;
        }
        (ss > 1e-3).then_some((p, ss.sqrt()))
    }

    /// The score (−1…1) of template `t` against this picture's patch around (cx, cy).
    fn score(&self, t: &(Vec<f32>, f32), cx: i64, cy: i64, r: i64) -> f32 {
        let n = ((2 * r + 1) * (2 * r + 1)) as f32;
        let (mut sum, mut sum2, mut dot) = (0.0f32, 0.0f32, 0.0f32);
        let mut k = 0usize;
        for y in cy - r..=cy + r {
            for x in cx - r..=cx + r {
                let v = self.at(x, y);
                sum += v;
                sum2 += v * v;
                dot += t.0.get(k).copied().unwrap_or(0.0) * v;
                k += 1;
            }
        }
        // the template has zero mean, so `dot` is already against this patch minus its mean
        let var = (sum2 - sum * sum / n).max(0.0);
        if var <= 1e-3 || t.1 <= 1e-6 { 0.0 } else { dot / (var.sqrt() * t.1) }
    }
}

/// Where the peak of a parabola through scores (a, b, c) at −1, 0, 1 sits, within ±0.5.
fn sub_pixel(a: f32, b: f32, c: f32) -> f32 {
    let d = a - 2.0 * b + c;
    if d.abs() < 1e-6 || !d.is_finite() { 0.0 } else { (0.5 * (a - c) / d).clamp(-0.5, 0.5) }
}

/// Follow the point (x, y) of `frames[0]`'s picture through the following frames' pictures
/// (`pictures` gives the picture of a frame). The work is checked against [`MAX_TRACK_WORK`]
/// before anything is looked at.
pub fn track(frames: &[u32], x: f32, y: f32, o: TrackOptions, mut pictures: impl FnMut(u32) -> RgbaImage) -> std::result::Result<TrackResult, String> {
    let o = o.sanitized();
    let (r, s) = (o.patch as i64, o.search as i64);
    let per = ((2 * s + 3) * (2 * s + 3) * (2 * r + 1) * (2 * r + 1)) as u64;
    if per.saturating_mul(frames.len() as u64) > MAX_TRACK_WORK {
        return Err(format!("{} frames with that patch and search would take too long; track fewer frames or search a smaller area", frames.len()));
    }
    if !(x.is_finite() && y.is_finite()) {
        return Err("the point is not on the picture".into());
    }
    let Some(&first) = frames.first() else { return Ok(TrackResult { points: Vec::new(), lost_at: None }) };
    let mut prev = Gray::of(&pictures(first));
    if x < 0.0 || y < 0.0 || x >= prev.w as f32 || y >= prev.h as f32 {
        return Err("the point is not on the picture".into());
    }
    let mut points = vec![(first, x, y)];
    let (mut px, mut py) = (x, y);
    let (mut vx, mut vy) = (0.0f32, 0.0f32);
    for &f in frames.iter().skip(1) {
        let cur = Gray::of(&pictures(f));
        let Some(t) = prev.patch(px.round() as i64, py.round() as i64, r) else {
            return Ok(TrackResult { points, lost_at: Some(f) });
        };
        let (ex, ey) = ((px + vx).round() as i64, (py + vy).round() as i64);
        let mut best = (f32::NEG_INFINITY, ex, ey);
        for cy in ey - s..=ey + s {
            for cx in ex - s..=ex + s {
                let sc = cur.score(&t, cx, cy, r);
                if sc > best.0 {
                    best = (sc, cx, cy);
                }
            }
        }
        let (score, bx, by) = best;
        if score < o.confidence || bx < 0 || by < 0 || bx >= cur.w || by >= cur.h {
            return Ok(TrackResult { points, lost_at: Some(f) });
        }
        let dx = sub_pixel(cur.score(&t, bx - 1, by, r), score, cur.score(&t, bx + 1, by, r));
        let dy = sub_pixel(cur.score(&t, bx, by - 1, r), score, cur.score(&t, bx, by + 1, r));
        let (nx, ny) = (bx as f32 + dx, by as f32 + dy);
        (vx, vy) = (nx - px, ny - py);
        (px, py) = (nx, ny);
        points.push((f, nx, ny));
        prev = cur;
    }
    Ok(TrackResult { points, lost_at: None })
}

/// Track the point (x, y) of `layer` from frame `from` to `to` and key `peg` (a new peg called
/// `name` when `None`) with the point's move from where it started; with `stabilise`, the
/// opposite move. One undo step. Returns what was tracked.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run(e: &mut Engine, layer: usize, from: u32, to: u32, x: f32, y: f32, o: TrackOptions, peg: Option<PegId>, name: &str) -> Result<TrackResult> {
    e.project.layer(layer)?;
    let last = e.project.length().saturating_sub(1);
    if from > last || to > last {
        return Err(DocError::NoFrame(from.max(to)).into());
    }
    if to <= from {
        return Err(EngineError::Track("the last frame must come after the first".into()));
    }
    if let Some(id) = peg
        && e.project.peg(id).is_none()
    {
        return Err(DocError::NoPeg(id.0).into());
    }
    let frames: Vec<u32> = (from..=to).collect();
    let opts = RenderOptions { paper: false, only_layer: Some(layer), effects: false, guides: true, ..Default::default() };
    let p = &e.project;
    let result = track(&frames, x, y, o, |f| tooncraft_doc::render_frame(p, f, opts)).map_err(EngineError::Track)?;
    if result.points.len() < 2 {
        return Err(EngineError::Track("the point was lost straight away; pick a point with clear detail".into()));
    }
    let before = e.project.pegs.clone();
    let made = (|| -> std::result::Result<(), DocError> {
        let id = match peg {
            Some(id) => id,
            None => e.project.add_peg(name, None)?,
        };
        let sign = if o.stabilise { -1.0 } else { 1.0 };
        let peg = e.project.peg_mut(id).ok_or(DocError::NoPeg(id.0))?;
        for &(f, px, py) in &result.points {
            if peg.keys.len() >= tooncraft_doc::peg::MAX_PEG_KEYS {
                return Err(DocError::TooManyPegKeys);
            }
            let k = PegKey { frame: f, x: sign * (px - x), y: sign * (py - y), ease: tooncraft_doc::Ease::Linear, ..peg.at(f) };
            peg.set_key(k);
        }
        Ok(())
    })();
    if let Err(x) = made {
        e.project.pegs = before;
        return Err(x.into());
    }
    e.push(Entry { label: "Track point".into(), parts: vec![Part::Pegs(before)] });
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Command;
    use tooncraft_doc::{Cell, Project};
    use tooncraft_raster::Surface;

    /// Footage of a textured blob that moves (+5, +2) pixels a frame, gone from frame `gone` on.
    fn footage(frames: u32, gone: u32) -> Engine {
        let (w, h) = (160u32, 120u32);
        let mut p = Project::new("Track", w, h, 24, frames).unwrap();
        for f in 0..frames {
            let mut img = RgbaImage::transparent(w, h);
            if f < gone {
                let (ox, oy) = (30 + 5 * f, 40 + 2 * f);
                for y in 0..14u32 {
                    for x in 0..14u32 {
                        // a checker with one dark corner: detail in both directions
                        let dark = ((x / 3 + y / 3) % 2 == 0) || (x < 4 && y < 4);
                        let v = if dark { 20 } else { 200 };
                        let i = (((oy + y) * w + ox + x) * 4) as usize;
                        img.data[i..i + 4].copy_from_slice(&[v, v, v, 255]);
                    }
                }
            }
            let mut s = Surface::new(w, h).unwrap();
            s.load_image(&img).unwrap();
            let d = p.add_drawing(Some(s)).unwrap();
            p.layers[0].cells[f as usize] = Cell::Key(d);
        }
        Engine::new(p)
    }

    #[test]
    fn a_point_is_followed_and_put_on_a_new_peg_in_one_undo_step() {
        let mut e = footage(10, 99);
        let depth = e.undo_len();
        let cmd: Command = serde_json::from_str(r#"{"cmd":"track_point","layer":0,"from":0,"to":9,"x":37.0,"y":47.0}"#).unwrap();
        e.apply(cmd).unwrap();
        assert_eq!(e.undo_len(), depth + 1);
        assert_eq!(e.undo_label(), Some("Track point"));
        let peg = e.project.pegs.last().unwrap();
        assert_eq!(peg.name, "Track");
        assert_eq!(peg.keys.len(), 10);
        for k in &peg.keys {
            let f = k.frame as f32;
            assert!((k.x - 5.0 * f).abs() < 0.6 && (k.y - 2.0 * f).abs() < 0.6, "frame {f}: {:?}", (k.x, k.y));
        }
        e.undo().unwrap();
        assert!(e.project.pegs.is_empty());
    }

    #[test]
    fn stabilising_keys_the_opposite_move_and_a_lost_point_stops_the_track() {
        let mut e = footage(10, 6);
        let options = TrackOptions { stabilise: true, ..Default::default() };
        let r = run(&mut e, 0, 0, 9, 37.0, 47.0, options, None, "Hold").unwrap();
        assert_eq!(r.lost_at, Some(6), "the blob is gone from frame 7");
        assert_eq!(r.points.len(), 6);
        let k = &e.project.pegs[0].keys[5];
        assert!((k.x + 25.0).abs() < 0.6 && (k.y + 10.0).abs() < 0.6, "{:?}", (k.x, k.y));
    }

    #[test]
    fn bad_requests_change_nothing() {
        let mut e = footage(4, 99);
        let before = e.project.clone();
        let bad =
            |x: f32, from: u32, to: u32| Command::TrackPoint { layer: 0, from, to, x, y: 47.0, options: TrackOptions::default(), peg: None, name: "T".into() };
        for c in [
            bad(f32::NAN, 0, 3),
            bad(-5.0, 0, 3),
            bad(37.0, 3, 1),
            bad(37.0, 0, 40),
            Command::TrackPoint { layer: 7, from: 0, to: 3, x: 37.0, y: 47.0, options: TrackOptions::default(), peg: None, name: "T".into() },
            Command::TrackPoint { layer: 0, from: 0, to: 3, x: 37.0, y: 47.0, options: TrackOptions::default(), peg: Some(PegId(42)), name: "T".into() },
            // a flat, empty spot has nothing to follow
            Command::TrackPoint { layer: 0, from: 0, to: 3, x: 150.0, y: 110.0, options: TrackOptions::default(), peg: None, name: "T".into() },
        ] {
            assert!(e.apply(c.clone()).is_err(), "{c:?}");
        }
        assert_eq!(e.project, before);
        // hostile options are clamped, and the work cap refuses before looking at anything
        let wild = TrackOptions { patch: u32::MAX, search: u32::MAX, confidence: f32::NAN, stabilise: false }.sanitized();
        assert_eq!((wild.patch, wild.search, wild.confidence), (MAX_PATCH, MAX_SEARCH, 0.6));
        let frames: Vec<u32> = (0..2000).collect();
        let mut looked = 0;
        assert!(
            track(&frames, 1.0, 1.0, wild, |_| {
                looked += 1;
                RgbaImage::transparent(4, 4)
            })
            .is_err()
        );
        assert_eq!(looked, 0);
    }
}
