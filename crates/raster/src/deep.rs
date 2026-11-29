//! 16 bits per channel, stored as the 8-bit pixels plus a residual plane.
//!
//! A 16-bit value `v` is kept as `hi = round(v / 257)` in the ordinary 8-bit pixel and
//! `r = v − hi·257` (−128 … 127) in an optional plane of signed bytes beside it, so
//! `v = hi·257 + r`. Because `|r|` never exceeds half of one 8-bit step, `hi` is exactly the 8-bit
//! value of `v`: everything that reads 8 bits (the canvas, the fill, effects, thumbnails) sees the
//! right colour without knowing the plane exists, and an 8-bit writer that leaves a stale residual
//! behind moves the 16-bit value by less than half an 8-bit step. A missing plane means every
//! residual is 0 (the 8-bit value widened). Values are premultiplied like the 8-bit ones; reads
//! clamp colour to alpha, so hostile residuals cannot break the invariant.

/// Bytes of one tile's residual plane (one per channel).
pub const FINE_BYTES: usize = crate::TILE_BYTES;

/// Split a 16-bit value into its 8-bit value and residual.
#[inline]
pub fn split(v: u16) -> (u8, i8) {
    let hi = ((v as u32 + 128) / 257).min(255);
    let r = (v as i32 - hi as i32 * 257).clamp(-128, 127);
    (hi as u8, r as i8)
}

/// Join an 8-bit value and its residual.
#[inline]
pub fn join(hi: u8, r: i8) -> u16 {
    (hi as i32 * 257 + r as i32).clamp(0, 65535) as u16
}

/// Pixel `i` (premultiplied RGBA16) of 8-bit pixels `px` with residuals `fine`.
#[inline]
pub fn get(px: &[u8], fine: Option<&[i8]>, i: usize) -> [u16; 4] {
    let o = i * 4;
    let Some(p) = px.get(o..o + 4) else { return [0; 4] };
    if p[3] == 0 {
        return [0; 4];
    }
    let f = fine.and_then(|f| f.get(o..o + 4));
    let c = |k: usize| join(p[k], f.map_or(0, |f| f[k]));
    let a = c(3);
    [c(0).min(a), c(1).min(a), c(2).min(a), a]
}

/// Write pixel `i` (premultiplied RGBA16; colour is clamped to alpha). Without a residual plane
/// only the 8-bit value is kept.
#[inline]
pub fn put(px: &mut [u8], fine: Option<&mut [i8]>, i: usize, v: [u16; 4]) {
    let o = i * 4;
    let a = v[3];
    let v = [v[0].min(a), v[1].min(a), v[2].min(a), a];
    let parts = v.map(split);
    if let Some(p) = px.get_mut(o..o + 4) {
        for k in 0..4 {
            p[k] = parts[k].0;
        }
    }
    if let Some(f) = fine.and_then(|f| f.get_mut(o..o + 4)) {
        for k in 0..4 {
            f[k] = parts[k].1;
        }
    }
}

/// `a·b/65535`, rounded.
#[inline]
pub fn mul16(a: u16, b: u16) -> u16 {
    ((a as u32 * b as u32 + 32767) / 65535) as u16
}

/// Source-over for premultiplied RGBA16.
#[inline]
pub fn over16(dst: [u16; 4], src: [u16; 4]) -> [u16; 4] {
    let inv = 65535 - src[3];
    [0, 1, 2, 3].map(|k| src[k].saturating_add(mul16(dst[k], inv)))
}

/// A premultiplied RGBA16 pixel times an opacity (0 … 65535).
#[inline]
pub fn scale16(p: [u16; 4], o: u16) -> [u16; 4] {
    p.map(|c| mul16(c, o))
}

/// Straight → premultiplied, 16 bits.
#[inline]
pub fn premultiply16(p: [u16; 4]) -> [u16; 4] {
    [mul16(p[0], p[3]), mul16(p[1], p[3]), mul16(p[2], p[3]), p[3]]
}

/// Premultiplied → straight, 16 bits.
#[inline]
pub fn unpremultiply16(p: [u16; 4]) -> [u16; 4] {
    let a = p[3] as u32;
    if a == 0 {
        return [0; 4];
    }
    let un = |c: u16| ((c as u32 * 65535 + a / 2) / a).min(65535) as u16;
    [un(p[0]), un(p[1]), un(p[2]), p[3]]
}

/// Header of a residual blob ([`fine_blob`]).
pub const FINE_MAGIC: &[u8; 4] = b"TCF1";

/// The residual planes of `s`'s tiles that have one: `TCF1`, a little-endian `u32` count, then
/// per tile a `u32` tile index and [`FINE_BYTES`] signed bytes. `None` when no tile has any.
pub fn fine_blob(s: &crate::Surface) -> Option<Vec<u8>> {
    let tiles: Vec<(u32, &[i8])> = s.tiles().filter_map(|(i, t)| t.fine().map(|f| (i, f))).collect();
    if tiles.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(8 + tiles.len() * (4 + FINE_BYTES));
    out.extend_from_slice(FINE_MAGIC);
    out.extend_from_slice(&(tiles.len() as u32).to_le_bytes());
    for (i, f) in tiles {
        out.extend_from_slice(&i.to_le_bytes());
        out.extend(f.iter().map(|r| *r as u8));
    }
    Some(out)
}

/// Put a [`fine_blob`] back into `s` (whose 8-bit tiles are already in). Hostile input gives an
/// error: a bad header or length, a tile listed twice, or residuals for a tile `s` lacks.
pub fn apply_fine_blob(s: &mut crate::Surface, blob: &[u8]) -> Result<(), String> {
    if blob.len() < 8 || &blob[..4] != FINE_MAGIC {
        return Err("bad residual header".into());
    }
    let count = u32::from_le_bytes([blob[4], blob[5], blob[6], blob[7]]) as usize;
    if (blob.len() - 8) != count.saturating_mul(4 + FINE_BYTES) || count > s.tile_count() {
        return Err("residual count does not match the data".into());
    }
    let mut seen = std::collections::BTreeSet::new();
    for chunk in blob[8..].as_chunks::<{ 4 + FINE_BYTES }>().0 {
        let index = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        if !seen.insert(index) {
            return Err(format!("residuals for tile {index} appear twice"));
        }
        if s.tile(index).is_none() {
            return Err(format!("residuals for missing tile {index}"));
        }
        let Some(t) = s.tile_mut(index) else { return Err(format!("tile {index} is outside the canvas")) };
        let (_, fine) = t.planes_mut(true);
        if let Some(f) = fine {
            for (d, b) in f.iter_mut().zip(&chunk[4..]) {
                *d = *b as i8;
            }
        }
    }
    Ok(())
}

/// An 8-bit premultiplied pixel widened to 16 bits.
#[inline]
pub fn widen(p: [u8; 4]) -> [u16; 4] {
    p.map(|c| c as u16 * 257)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_16_bit_value_survives_the_split_and_its_8_bit_part_is_the_rounded_value() {
        for v in 0..=65535u16 {
            let (hi, r) = split(v);
            // exact except the midpoints between two 8-bit values, which are 1/65535 off
            assert!(join(hi, r).abs_diff(v) <= 1, "{v}");
            assert!((hi as f32 - v as f32 / 257.0).abs() <= 0.5 + 1e-3, "{v}");
        }
    }

    #[test]
    fn a_stale_residual_never_changes_the_8_bit_colour_and_reads_stay_premultiplied() {
        let mut px = vec![0u8; 8];
        let mut fine = vec![0i8; 8];
        put(&mut px, Some(&mut fine), 0, [30000, 20000, 1000, 40000]);
        assert_eq!(get(&px, Some(&fine), 0), [30000, 20000, 1000, 40000]);
        // an 8-bit writer changes the pixel and leaves the residuals
        px[0..4].copy_from_slice(&[10, 10, 10, 10]);
        let v = get(&px, Some(&fine), 0);
        assert!(v.iter().all(|c| split(*c).0 == 10), "{v:?}");
        // hostile residuals: colour above alpha is clamped, alpha 0 is transparent
        let hostile = [127i8, 127, 127, -128];
        let v = get(&[10, 10, 10, 10], Some(&hostile), 0);
        assert!(v[0] <= v[3]);
        assert_eq!(get(&[5, 5, 5, 0], Some(&hostile), 0), [0; 4]);
        // no plane: the 8-bit value widened
        assert_eq!(get(&[255, 0, 0, 255], None, 0), [65535, 0, 0, 65535]);
    }

    #[test]
    fn residual_blobs_round_trip_and_hostile_ones_are_refused() {
        let mut s = crate::Surface::new(130, 70).unwrap();
        s.set_deep(true);
        for (i, v) in [(0u32, 1000u16), (2, 60000)] {
            let t = s.tile_mut(i).unwrap();
            let (px, fine) = t.planes_mut(true);
            put(px, fine, 5, [v, v, v, 65535]);
        }
        s.tile_mut(1).unwrap().bytes_mut()[3] = 255; // an 8-bit tile
        let blob = fine_blob(&s).unwrap();
        let mut back = s.clone();
        for i in [0, 2] {
            back.tile_mut(i).unwrap().drop_fine();
        }
        apply_fine_blob(&mut back, &blob).unwrap();
        assert_eq!(back, s);
        assert_eq!(back.pixel16(5, 0)[0], 1000);
        assert!(back.tile(1).unwrap().fine().is_none());
        let mut bad = blob.clone();
        bad[4] = 9;
        assert!(apply_fine_blob(&mut back, &bad).is_err());
        assert!(apply_fine_blob(&mut back, &blob[..20]).is_err());
        assert!(apply_fine_blob(&mut crate::Surface::new(130, 70).unwrap(), &blob).is_err(), "no 8-bit tiles under them");
        assert!(fine_blob(&crate::Surface::new(8, 8).unwrap()).is_none());
    }

    #[test]
    fn sixteen_bit_over_keeps_a_faint_glaze_that_eight_bits_lose() {
        // 1 % black glazed 60 times over white: 8 bits drift, 16 bits follow the true value
        let glaze = 0.01f32;
        let mut d16 = [65535u16; 4];
        let mut d8 = [255u8; 4];
        let s16 = [0, 0, 0, (glaze * 65535.0).round() as u16];
        let s8 = [0, 0, 0, (glaze * 255.0).round() as u8];
        for _ in 0..60 {
            d16 = over16(d16, s16);
            d8 = crate::over(d8, s8);
        }
        let want = 255.0 * (1.0 - glaze).powi(60);
        assert!((d16[0] as f32 / 257.0 - want).abs() < 1.0, "{} vs {want}", d16[0] as f32 / 257.0);
        assert!((d8[0] as f32 - want).abs() > 5.0, "8 bits drift: {}", d8[0]);
    }
}
