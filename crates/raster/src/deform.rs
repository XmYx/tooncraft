//! Warping a whole surface through a smooth point map (the deformers of rigged drawings): a grid
//! laid over the painted part is moved point by point, and each grid triangle's pixels follow
//! its corners. Only the painted tiles are covered, so empty space costs nothing.

use crate::{RasterError, Surface, TILE};

/// Most grid cells along each side of the painted area.
pub const MAX_GRID_CELLS: u32 = 96;
/// Smallest grid cell side (pixels).
pub const MIN_CELL: u32 = 6;
/// Most destination pixels one warp may visit (the bounding boxes of its triangles).
pub const MAX_WARP_WORK: u64 = 1 << 27;
/// Furthest a mapped point may land from the canvas (pixels); further means a broken map.
const MAX_REACH: f32 = 1.0e6;

/// The painted part of a surface, whole tiles: (x0, y0, x1, y1), or `None` when it is empty.
pub fn painted_bounds(s: &Surface) -> Option<(u32, u32, u32, u32)> {
    let mut out: Option<(u32, u32, u32, u32)> = None;
    for (index, tile) in s.tiles() {
        if tile.is_transparent() {
            continue;
        }
        let (tx, ty) = s.tile_coords(index);
        let r = (tx * TILE, ty * TILE, ((tx + 1) * TILE).min(s.width()), ((ty + 1) * TILE).min(s.height()));
        out = Some(match out {
            None => r,
            Some(o) => (o.0.min(r.0), o.1.min(r.1), o.2.max(r.2), o.3.max(r.3)),
        });
    }
    out
}

/// The exact painted extent of a surface (pixels with any alpha): (x0, y0, x1, y1), exclusive
/// ends, or `None` when it is empty. Visits only the painted tiles.
pub fn paint_extent(s: &Surface) -> Option<(u32, u32, u32, u32)> {
    let mut out: Option<(u32, u32, u32, u32)> = None;
    for (index, tile) in s.tiles() {
        let (tx, ty) = s.tile_coords(index);
        for (k, px) in tile.bytes().as_chunks::<4>().0.iter().enumerate() {
            if px[3] == 0 {
                continue;
            }
            let (x, y) = (tx * TILE + k as u32 % TILE, ty * TILE + k as u32 / TILE);
            out = Some(match out {
                None => (x, y, x + 1, y + 1),
                Some(o) => (o.0.min(x), o.1.min(y), o.2.max(x + 1), o.3.max(y + 1)),
            });
        }
    }
    out
}

/// The surface warped by `map` (a source position → where it lands, both in surface pixels).
/// The map is sampled on a grid over the painted part; a grid point that maps to a non-finite or
/// far-away position refuses the warp, and so does a map that would visit more than
/// [`MAX_WARP_WORK`] pixels.
pub fn warp(src: &Surface, map: &dyn Fn(f32, f32) -> (f32, f32)) -> Result<Surface, RasterError> {
    let mut out = Surface::new(src.width(), src.height())?;
    let Some((x0, y0, x1, y1)) = painted_bounds(src) else { return Ok(out) };
    let (bw, bh) = (x1 - x0, y1 - y0);
    let cell = MIN_CELL.max(bw.max(bh).div_ceil(MAX_GRID_CELLS));
    let (cols, rows) = (bw.div_ceil(cell), bh.div_ceil(cell));
    let rest = |i: u32, j: u32| ((x0 + (i * cell).min(bw)) as f32, (y0 + (j * cell).min(bh)) as f32);
    let mut posed = Vec::with_capacity(((cols + 1) * (rows + 1)) as usize);
    for j in 0..=rows {
        for i in 0..=cols {
            let (x, y) = rest(i, j);
            let (px, py) = map(x, y);
            if !px.is_finite() || !py.is_finite() || px.abs() > MAX_REACH || py.abs() > MAX_REACH {
                return Err(RasterError::BadImage { got: 0, want: 1 });
            }
            posed.push((px, py));
        }
    }
    let at = |i: u32, j: u32| posed.get((j * (cols + 1) + i) as usize).copied().unwrap_or((0.0, 0.0));
    let mut work = 0u64;
    for j in 0..rows {
        for i in 0..cols {
            let (r00, r10, r11, r01) = (rest(i, j), rest(i + 1, j), rest(i + 1, j + 1), rest(i, j + 1));
            let (p00, p10, p11, p01) = (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
            for (r, p) in [([r00, r10, r11], [p00, p10, p11]), ([r00, r11, r01], [p00, p11, p01])] {
                work = work.saturating_add(triangle(&mut out, src, r, p, MAX_WARP_WORK.saturating_sub(work))?);
            }
        }
    }
    out.prune();
    Ok(out)
}

/// Twice the signed area of `a b c`.
fn area2(a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> f32 {
    (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
}

/// Draw the source triangle `rest` where `posed` lies, sampling the source through the affine map
/// between them. Returns the pixels visited; refuses when that would pass `budget`.
fn triangle(out: &mut Surface, src: &Surface, rest: [(f32, f32); 3], posed: [(f32, f32); 3], budget: u64) -> Result<u64, RasterError> {
    let [a, b, c] = posed;
    let d = area2(a, b, c);
    if d.abs() < 1e-6 {
        return Ok(0);
    }
    let (w, h) = (out.width(), out.height());
    let bx0 = a.0.min(b.0).min(c.0).floor().max(0.0) as u32;
    let by0 = a.1.min(b.1).min(c.1).floor().max(0.0) as u32;
    let bx1 = (a.0.max(b.0).max(c.0).ceil().max(0.0) as u32).min(w);
    let by1 = (a.1.max(b.1).max(c.1).ceil().max(0.0) as u32).min(h);
    if bx0 >= bx1 || by0 >= by1 {
        return Ok(0);
    }
    let visited = (bx1 - bx0) as u64 * (by1 - by0) as u64;
    if visited > budget {
        return Err(RasterError::FillTooLarge(MAX_WARP_WORK));
    }
    // A pixel centre on an edge shared by two triangles belongs to one of them only: the edge
    // counts as inside on its "top-left" side (the usual rasterizer rule), once the triangle is
    // turned to positive orientation. Without it shared edges are drawn twice and show as seams.
    let sign = d.signum();
    let owns = |p: (f32, f32), q: (f32, f32)| {
        let (ex, ey) = ((q.0 - p.0) * sign, (q.1 - p.1) * sign);
        ey < 0.0 || (ey == 0.0 && ex > 0.0)
    };
    let edges = [(b, c, owns(b, c)), (c, a, owns(c, a)), (a, b, owns(a, b))];
    let mut px: Vec<(usize, [u8; 4])> = Vec::new();
    for ty in by0 / TILE..=(by1 - 1) / TILE {
        for tx in bx0 / TILE..=(bx1 - 1) / TILE {
            let Some(index) = out.tile_index(tx, ty) else { continue };
            // sample first, then write, so a tile nothing lands on is not created
            px.clear();
            for y in (ty * TILE).max(by0)..((ty + 1) * TILE).min(by1) {
                for x in (tx * TILE).max(bx0)..((tx + 1) * TILE).min(bx1) {
                    let q = (x as f32 + 0.5, y as f32 + 0.5);
                    let mut l = [0.0f32; 3];
                    let mut inside = true;
                    for (k, (p0, p1, top_left)) in edges.iter().enumerate() {
                        let e = area2(*p0, *p1, q) * sign;
                        if e < 0.0 || (e == 0.0 && !top_left) {
                            inside = false;
                            break;
                        }
                        l[k] = e / d.abs();
                    }
                    if !inside {
                        continue;
                    }
                    let sx = l[0] * rest[0].0 + l[1] * rest[1].0 + l[2] * rest[2].0;
                    let sy = l[0] * rest[0].1 + l[1] * rest[1].1 + l[2] * rest[2].1;
                    let s = src.sample(sx, sy);
                    if s[3] > 0 {
                        px.push(((((y % TILE) * TILE + x % TILE) * 4) as usize, s));
                    }
                }
            }
            if px.is_empty() {
                continue;
            }
            if let Some(t) = out.tile_mut(index) {
                let bytes = t.bytes_mut();
                for (i, s) in px.iter() {
                    if let Some(d) = bytes.get_mut(*i..*i + 4) {
                        let o = crate::over([d[0], d[1], d[2], d[3]], *s);
                        d.copy_from_slice(&o);
                    }
                }
            }
        }
    }
    Ok(visited)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(x0: u32, y0: u32, x1: u32, y1: u32) -> Surface {
        let mut s = Surface::new(256, 192).unwrap();
        for y in y0..y1 {
            for x in x0..x1 {
                let i = s.tile_index(x / TILE, y / TILE).unwrap();
                let t = s.tile_mut(i).unwrap();
                let o = (((y % TILE) * TILE + x % TILE) * 4) as usize;
                t.bytes_mut()[o..o + 4].copy_from_slice(&[200, 0, 0, 255]);
            }
        }
        s
    }

    fn painted(s: &Surface) -> u32 {
        let mut n = 0;
        for y in 0..s.height() {
            for x in 0..s.width() {
                if s.pixel(x as i64, y as i64)[3] > 0 {
                    n += 1;
                }
            }
        }
        n
    }

    #[test]
    fn the_identity_map_gives_the_same_pixels_and_a_shift_moves_them() {
        let s = block(20, 30, 60, 50);
        let same = warp(&s, &|x, y| (x, y)).unwrap();
        for y in 0..192 {
            for x in 0..256 {
                assert_eq!(same.pixel(x, y), s.pixel(x, y), "at {x},{y}: no seams, no doubled edges");
            }
        }
        let moved = warp(&s, &|x, y| (x + 70.0, y + 10.0)).unwrap();
        assert_eq!(moved.pixel(100, 50), [200, 0, 0, 255]);
        assert_eq!(moved.pixel(30, 40)[3], 0);
        assert_eq!(painted(&moved), painted(&s));
        assert!(warp(&Surface::new(10, 10).unwrap(), &|_, _| (f32::NAN, 0.0)).unwrap().is_empty(), "nothing painted, nothing mapped");
        assert_eq!(paint_extent(&s), Some((20, 30, 60, 50)));
        assert_eq!(painted_bounds(&s), Some((0, 0, 64, 64)));
        assert_eq!(paint_extent(&Surface::new(10, 10).unwrap()), None);
    }

    #[test]
    fn a_bend_turns_part_of_the_drawing_and_broken_maps_are_refused() {
        // a horizontal bar; everything right of x = 100 turns 90° about (100, 40)
        let s = block(20, 36, 180, 44);
        let bend = |x: f32, y: f32| if x <= 100.0 { (x, y) } else { (100.0 - (y - 40.0), 40.0 + (x - 100.0)) };
        let b = warp(&s, &bend).unwrap();
        assert_eq!(b.pixel(50, 40)[3], 255, "the left half stays");
        assert_eq!(b.pixel(150, 40)[3], 0, "the right half has left its place");
        assert_eq!(b.pixel(100, 110)[3], 255, "and hangs down from the joint");
        assert!(warp(&s, &|x, y| (x * f32::INFINITY, y)).is_err());
        assert!(warp(&s, &|x, y| (x + 1.0e7, y)).is_err());
    }

    #[test]
    fn a_huge_stretch_hits_the_work_cap_instead_of_running_for_ever() {
        let mut s = Surface::new(4096, 4096).unwrap();
        for (x, y) in [(0u32, 0u32), (4095, 4095)] {
            let i = s.tile_index(x / TILE, y / TILE).unwrap();
            s.tile_mut(i).unwrap().bytes_mut()[0..4].copy_from_slice(&[1, 1, 1, 255]);
        }
        // every grid point is scattered across the canvas, so each triangle covers most of it
        let r = warp(&s, &|x, y| ((x * 7919.0) % 4096.0, (y * 104_729.0 + x * 31.0) % 4096.0));
        assert!(r.is_err(), "the cap stops it");
    }
}
