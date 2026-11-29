//! Inbetween drawings morphed from two key drawings' lines.
//!
//! Each line of the first key is paired with a line of the second: the pair with the nearest
//! centres and closest lengths first (a greedy match, with a small preference for the same place
//! in the drawing order, so lines drawn in the same order pair up in that order). Both lines of a
//! pair are resampled to the same number of points by length along the curve, the second turned
//! round when its ends sit the other way, and for closed loops turned to start where the first
//! one starts. An inbetween at `t` (0 is the first key, 1 the second) blends the points, widths
//! and colours. A line with no partner shrinks into its centre (leaving) or grows out of it
//! (arriving). Every count is capped: drawings are hostile input.

use crate::{LineStyle, MAX_STROKES, VDrawing, VPoint, VStroke};

/// Most points a line of a morph is resampled to.
pub const MAX_MORPH_POINTS: usize = 512;
/// Most line pairs the matching looks at (lines of one key × lines of the other); above it the
/// lines pair in drawing order.
pub const MAX_MATCH_PAIRS: usize = 1_000_000;

/// One line of a morph.
#[derive(Clone, Debug, PartialEq)]
enum Pair {
    /// In both keys: the two resampled point lists (same length).
    Both { a: Vec<VPoint>, b: Vec<VPoint>, colors: ([u8; 4], [u8; 4]), styles: (LineStyle, LineStyle) },
    /// Only in the first key: shrinks into its centre.
    Leaving(VStroke),
    /// Only in the second key: grows out of its centre.
    Arriving(VStroke),
}

/// Two key drawings made ready to blend: [`Morph::at`] gives any inbetween.
#[derive(Clone, Debug, PartialEq)]
pub struct Morph {
    pairs: Vec<Pair>,
}

/// The line's points along the curve, about a pixel apart (capped).
fn curve(s: &VStroke) -> Vec<VPoint> {
    s.samples(1.0)
}

fn length(p: &[VPoint]) -> f32 {
    p.windows(2).map(|w| (w[1].x - w[0].x).hypot(w[1].y - w[0].y)).sum()
}

fn centre(p: &[VPoint]) -> (f32, f32) {
    let n = p.len().max(1) as f32;
    let (x, y) = p.iter().fold((0.0, 0.0), |(x, y), q| (x + q.x, y + q.y));
    (x / n, y / n)
}

/// `n` points evenly spaced by length along the polyline `p` (ends included).
fn resample(p: &[VPoint], n: usize) -> Vec<VPoint> {
    let n = n.clamp(2, MAX_MORPH_POINTS);
    let Some(&first) = p.first() else { return Vec::new() };
    if p.len() < 2 {
        return vec![first; n];
    }
    let total = length(p);
    if !total.is_finite() || total <= 1e-6 {
        return vec![first; n];
    }
    let mut out = Vec::with_capacity(n);
    let (mut seg, mut walked) = (0usize, 0.0f32);
    for k in 0..n {
        let want = total * k as f32 / (n - 1) as f32;
        while seg + 2 < p.len() {
            let l = (p[seg + 1].x - p[seg].x).hypot(p[seg + 1].y - p[seg].y);
            if walked + l >= want {
                break;
            }
            walked += l;
            seg += 1;
        }
        let (a, b) = (p[seg], p[(seg + 1).min(p.len() - 1)]);
        let l = (b.x - a.x).hypot(b.y - a.y);
        let t = if l > 1e-6 { ((want - walked) / l).clamp(0.0, 1.0) } else { 0.0 };
        out.push(VPoint::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t, a.width + (b.width - a.width) * t));
    }
    out
}

/// A loop: its ends meet (within a couple of line widths or 3 px).
fn closed(p: &[VPoint]) -> bool {
    match (p.first(), p.last()) {
        (Some(a), Some(b)) if p.len() > 3 => (a.x - b.x).hypot(a.y - b.y) <= (a.width.max(b.width) * 2.0).max(3.0),
        _ => false,
    }
}

fn sq(a: VPoint, b: VPoint) -> f32 {
    (a.x - b.x).powi(2) + (a.y - b.y).powi(2)
}

/// `b` turned to run the way `a` runs: reversed when its ends sit the other way round, and for
/// two loops, started at the point that lines up best with `a` (both the same length; the search
/// is at most [`MAX_MORPH_POINTS`]² point pairs per direction).
fn align(a: &[VPoint], mut b: Vec<VPoint>) -> Vec<VPoint> {
    let n = a.len().min(b.len());
    if n < 2 {
        return b;
    }
    if closed(a) && closed(b.as_slice()) {
        // drop the repeated end, try every start in both directions, put the end back
        let ring = n - 1;
        let at = |s: usize, i: usize, rev: bool| if rev { (s + ring - i % ring) % ring } else { (s + i) % ring };
        let mut best = (f32::INFINITY, 0usize, false);
        for rev in [false, true] {
            for s in 0..ring {
                let cost: f32 = (0..ring).map(|i| sq(a[i], b[at(s, i, rev)])).sum();
                if cost < best.0 {
                    best = (cost, s, rev);
                }
            }
        }
        let (_, s, rev) = best;
        let mut out: Vec<VPoint> = (0..ring).map(|i| b[at(s, i, rev)]).collect();
        if let Some(&f) = out.first() {
            out.push(f);
        }
        return out;
    }
    let (a0, a1, b0, b1) = (a[0], a[n - 1], b[0], b[n - 1]);
    if sq(a0, b1) + sq(a1, b0) < sq(a0, b0) + sq(a1, b1) {
        b.reverse();
    }
    b
}

/// Which line of `b` each line of `a` pairs with (by index), greedily by the cost of a pair.
fn pair_up(a: &[Vec<VPoint>], b: &[Vec<VPoint>]) -> Vec<Option<usize>> {
    let (n, m) = (a.len(), b.len());
    if n.saturating_mul(m) > MAX_MATCH_PAIRS {
        return (0..n).map(|i| (i < m).then_some(i)).collect();
    }
    let info = |p: &Vec<VPoint>| (centre(p), length(p));
    let ia: Vec<_> = a.iter().map(info).collect();
    let ib: Vec<_> = b.iter().map(info).collect();
    let scale = ia.iter().chain(&ib).map(|(_, l)| *l).filter(|l| l.is_finite()).fold(1.0f32, f32::max);
    let mut costs: Vec<(f32, usize, usize)> = Vec::with_capacity(n * m);
    for (i, (ca, la)) in ia.iter().enumerate() {
        for (j, (cb, lb)) in ib.iter().enumerate() {
            let d = (ca.0 - cb.0).hypot(ca.1 - cb.1);
            // the same place in the drawing order breaks near ties
            let order = (i as f32 - j as f32).abs() * 0.02 * scale / (n.max(m) as f32);
            let c = d + (la - lb).abs() * 0.5 + order;
            costs.push((if c.is_finite() { c } else { f32::MAX }, i, j));
        }
    }
    costs.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut of_a = vec![None; n];
    let mut taken = vec![false; m];
    for (_, i, j) in costs {
        if of_a[i].is_none() && !taken[j] {
            of_a[i] = Some(j);
            taken[j] = true;
        }
    }
    of_a
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn mix(a: [u8; 4], b: [u8; 4], t: f32) -> [u8; 4] {
    let c = |i: usize| lerp(a[i] as f32, b[i] as f32, t).round().clamp(0.0, 255.0) as u8;
    [c(0), c(1), c(2), c(3)]
}

/// A line pulled `t` of the way into its centre, thinning as it goes.
fn shrink(s: &VStroke, t: f32) -> Option<VStroke> {
    if t >= 1.0 {
        return None;
    }
    let (cx, cy) = centre(&s.points);
    let points = s.points.iter().map(|p| VPoint::new(lerp(p.x, cx, t), lerp(p.y, cy, t), p.width * (1.0 - t))).collect();
    Some(VStroke { points, color: s.color, style: s.style })
}

impl Morph {
    /// Pair the lines of key `a` with those of key `b`.
    pub fn new(a: &VDrawing, b: &VDrawing) -> Morph {
        let sa: Vec<VStroke> = a.strokes.iter().take(MAX_STROKES).cloned().filter_map(VStroke::sanitized).collect();
        let sb: Vec<VStroke> = b.strokes.iter().take(MAX_STROKES).cloned().filter_map(VStroke::sanitized).collect();
        let ca: Vec<Vec<VPoint>> = sa.iter().map(curve).collect();
        let cb: Vec<Vec<VPoint>> = sb.iter().map(curve).collect();
        let of_a = pair_up(&ca, &cb);
        let mut used = vec![false; sb.len()];
        let mut pairs = Vec::with_capacity(sa.len().max(sb.len()));
        for (i, s) in sa.iter().enumerate() {
            let partner = of_a.get(i).copied().flatten().and_then(|j| Some((j, sb.get(j)?, ca.get(i)?, cb.get(j)?)));
            match partner {
                Some((j, other, pa, pb)) => {
                    if let Some(u) = used.get_mut(j) {
                        *u = true;
                    }
                    let longest = length(pa).max(length(pb));
                    let n = if longest.is_finite() { ((longest / 3.0).ceil() as usize).clamp(2, MAX_MORPH_POINTS) } else { 2 };
                    let ra = resample(pa, n);
                    let rb = align(&ra, resample(pb, n));
                    pairs.push(Pair::Both { a: ra, b: rb, colors: (s.color, other.color), styles: (s.style, other.style) });
                }
                None => pairs.push(Pair::Leaving(s.clone())),
            }
        }
        for (s, u) in sb.iter().zip(&used) {
            if !u {
                pairs.push(Pair::Arriving(s.clone()));
            }
        }
        Morph { pairs }
    }

    /// The inbetween `t` of the way from the first key to the second (clamped to 0…1).
    pub fn at(&self, t: f32) -> VDrawing {
        let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 };
        let mut strokes = Vec::with_capacity(self.pairs.len());
        for p in &self.pairs {
            let s = match p {
                Pair::Both { a, b, colors, styles } => {
                    let points = a.iter().zip(b).map(|(p, q)| VPoint::new(lerp(p.x, q.x, t), lerp(p.y, q.y, t), lerp(p.width, q.width, t))).collect();
                    Some(VStroke { points, color: mix(colors.0, colors.1, t), style: if t < 0.5 { styles.0 } else { styles.1 } })
                }
                Pair::Leaving(s) => shrink(s, t),
                Pair::Arriving(s) => shrink(s, 1.0 - t),
            };
            if let Some(s) = s.and_then(VStroke::sanitized) {
                strokes.push(s);
            }
        }
        VDrawing { strokes }
    }

    /// How many lines pair with a line of the other key, how many leave and how many arrive.
    pub fn counts(&self) -> (usize, usize, usize) {
        self.pairs.iter().fold((0, 0, 0), |(b, l, r), p| match p {
            Pair::Both { .. } => (b + 1, l, r),
            Pair::Leaving(_) => (b, l + 1, r),
            Pair::Arriving(_) => (b, l, r + 1),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(pts: &[(f32, f32)], color: [u8; 4]) -> VStroke {
        VStroke { points: pts.iter().map(|&(x, y)| VPoint::new(x, y, 4.0)).collect(), color, style: LineStyle::default() }
    }

    fn ring(cx: f32, cy: f32, r: f32, start: f32) -> VStroke {
        let pts: Vec<(f32, f32)> = (0..=24).map(|k| start + k as f32 / 24.0 * std::f32::consts::TAU).map(|a| (cx + r * a.cos(), cy + r * a.sin())).collect();
        line(&pts, [0, 0, 0, 255])
    }

    #[test]
    fn the_middle_inbetween_sits_halfway_and_the_ends_are_the_keys() {
        let a = VDrawing { strokes: vec![line(&[(0.0, 0.0), (100.0, 0.0)], [255, 0, 0, 255])] };
        let b = VDrawing { strokes: vec![line(&[(0.0, 50.0), (100.0, 50.0)], [0, 0, 255, 255])] };
        let m = Morph::new(&a, &b);
        assert_eq!(m.counts(), (1, 0, 0));
        let mid = m.at(0.5);
        let s = &mid.strokes[0];
        assert!(s.points.iter().all(|p| (p.y - 25.0).abs() < 1e-3), "halfway down");
        assert_eq!(s.color, [128, 0, 128, 255]);
        let start = m.at(0.0);
        let (f, l) = (start.strokes[0].points[0], *start.strokes[0].points.last().unwrap());
        assert!(f.x.abs() < 1e-3 && (l.x - 100.0).abs() < 1e-3 && f.y.abs() < 1e-3);
    }

    #[test]
    fn a_line_drawn_the_other_way_does_not_flip_over() {
        let a = VDrawing { strokes: vec![line(&[(0.0, 0.0), (100.0, 0.0)], [0, 0, 0, 255])] };
        let b = VDrawing { strokes: vec![line(&[(100.0, 10.0), (0.0, 10.0)], [0, 0, 0, 255])] };
        let mid = Morph::new(&a, &b).at(0.5);
        let p = &mid.strokes[0].points;
        // without turning it round the middle line would collapse to its centre
        assert!(p[0].x < 1.0 && p.last().unwrap().x > 99.0, "{:?} {:?}", p[0], p.last());
    }

    #[test]
    fn lines_pair_with_the_nearest_line_not_the_drawing_order() {
        let left = line(&[(0.0, 0.0), (0.0, 40.0)], [255, 0, 0, 255]);
        let right = line(&[(200.0, 0.0), (200.0, 40.0)], [0, 0, 255, 255]);
        let a = VDrawing { strokes: vec![left.clone(), right.clone()] };
        // the same lines nudged, drawn in the other order
        let (mut l2, mut r2) = (left, right);
        for p in l2.points.iter_mut().chain(r2.points.iter_mut()) {
            p.x += 10.0;
        }
        let b = VDrawing { strokes: vec![r2, l2] };
        let mid = Morph::new(&a, &b).at(0.5);
        let xs: Vec<f32> = mid.strokes.iter().map(|s| s.points[0].x).collect();
        assert!(xs.iter().any(|x| (x - 5.0).abs() < 1e-3) && xs.iter().any(|x| (x - 205.0).abs() < 1e-3), "{xs:?}");
    }

    #[test]
    fn loops_line_up_where_they_start() {
        // the same circle, moved, drawn from a quarter turn further round
        let a = VDrawing { strokes: vec![ring(100.0, 100.0, 40.0, 0.0)] };
        let b = VDrawing { strokes: vec![ring(140.0, 100.0, 40.0, std::f32::consts::FRAC_PI_2)] };
        let mid = Morph::new(&a, &b).at(0.5);
        // every point of the middle loop is about 40 px from the middle centre: no twist
        for p in &mid.strokes[0].points {
            let r = (p.x - 120.0).hypot(p.y - 100.0);
            assert!((r - 40.0).abs() < 3.0, "radius {r}");
        }
    }

    #[test]
    fn unpaired_lines_shrink_away_and_grow_in() {
        let a = VDrawing { strokes: vec![line(&[(0.0, 0.0), (100.0, 0.0)], [0, 0, 0, 255]), line(&[(0.0, 80.0), (60.0, 80.0)], [0, 0, 0, 255])] };
        let b = VDrawing { strokes: vec![line(&[(0.0, 5.0), (100.0, 5.0)], [0, 0, 0, 255])] };
        let m = Morph::new(&a, &b);
        assert_eq!(m.counts(), (1, 1, 0));
        assert_eq!(m.at(0.0).strokes.len(), 2);
        let half = m.at(0.5);
        let leaving = &half.strokes[1];
        let span = leaving.points.last().unwrap().x - leaving.points[0].x;
        assert!((span - 30.0).abs() < 1e-3 && (leaving.points[0].width - 2.0).abs() < 1e-3, "half its length and width");
        assert_eq!(m.at(1.0).strokes.len(), 1, "gone at the second key");
        let back = Morph::new(&b, &a);
        assert_eq!(back.counts(), (1, 0, 1));
        assert_eq!(back.at(0.0).strokes.len(), 1);
    }

    #[test]
    fn hostile_drawings_stay_capped_and_finite() {
        let wild = VStroke {
            points: vec![VPoint { x: f32::NAN, y: f32::INFINITY, width: -5.0 }, VPoint { x: 1e30, y: -1e30, width: 1e9 }],
            color: [9; 4],
            style: LineStyle::default(),
        };
        let a = VDrawing { strokes: vec![wild.clone(); 3] };
        let b = VDrawing { strokes: vec![VStroke { points: vec![VPoint::new(0.0, 0.0, 1.0)], color: [0; 4], style: LineStyle::default() }] };
        for t in [f32::NAN, -1.0, 0.3, 2.0] {
            for d in [Morph::new(&a, &b).at(t), Morph::new(&b, &a).at(t), Morph::new(&a, &a).at(t)] {
                for s in &d.strokes {
                    assert!(s.points.len() <= MAX_MORPH_POINTS);
                    assert!(s.points.iter().all(|p| p.x.is_finite() && p.y.is_finite() && p.width.is_finite()));
                }
            }
        }
        // empty keys make empty inbetweens
        assert!(Morph::new(&VDrawing::default(), &VDrawing::default()).at(0.5).strokes.is_empty());
    }
}
