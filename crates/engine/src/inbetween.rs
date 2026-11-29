//! The inbetween helper: new, empty drawings between two drawings, placed along a spacing chart,
//! with optional guides (each a blend of the two drawings, weighted by where it falls) on a
//! layer above to draw over; or generated inbetweens, the same frames filled with lines morphed
//! from the two keys' vector lines ([`tooncraft_vector::morph`]).

use tooncraft_doc::{Cell, DocError, DrawingId, Ease, timing::spacing};
use tooncraft_raster::{RgbaImage, Surface};

use crate::undo::{Entry, Part};
use crate::{Engine, EngineError, Result};

/// Most inbetweens added at once.
pub const MAX_INBETWEENS: u32 = 32;

/// Frames for `count` drawings strictly between `a` and `b`, following `ease`.
pub fn frames(a: u32, b: u32, count: u32, ease: Ease) -> Option<Vec<u32>> {
    if b <= a || (b - a) <= count {
        return None;
    }
    let gap = (b - a) as f32;
    let mut out: Vec<u32> = Vec::new();
    for frac in spacing(count, ease) {
        let prev = out.last().copied().unwrap_or(a);
        out.push((a + (frac.clamp(0.0, 1.0) * gap).round() as u32).max(prev + 1));
    }
    let mut limit = b;
    for f in out.iter_mut().rev() {
        if *f >= limit {
            *f = limit - 1;
        }
        limit = *f;
    }
    if out.first().is_some_and(|f| *f <= a) {
        return None;
    }
    Some(out)
}

fn blend(a: &RgbaImage, b: &RgbaImage, t: f32) -> RgbaImage {
    let mut out = a.clone();
    let t = t.clamp(0.0, 1.0);
    for (o, (pa, pb)) in out.data.iter_mut().zip(a.data.iter().zip(b.data.iter())) {
        *o = (*pa as f32 * (1.0 - t) + *pb as f32 * t).round().clamp(0.0, 255.0) as u8;
    }
    out
}

pub(crate) fn add(e: &mut Engine, layer: usize, frame: u32, count: u32, ease: Ease, guides: bool) -> Result<()> {
    e.check_unlocked(layer)?;
    if count == 0 || count > MAX_INBETWEENS {
        return Err(EngineError::Limit("inbetweens (1 to 32 at a time)"));
    }
    let l = e.project.layer(layer)?;
    let a = l.exposure_start(frame).ok_or(EngineError::NoDrawing(frame))?;
    let da = l.drawing_at(a).ok_or(EngineError::NoDrawing(frame))?;
    let len = l.cells.len() as u32;
    let b = (a + 1..len).find(|f| matches!(l.cells.get(*f as usize), Some(Cell::Key(_)))).ok_or(EngineError::NoDrawing(frame + 1))?;
    let db = l.drawing_at(b).ok_or(EngineError::NoDrawing(b))?;
    let at = frames(a, b, count, ease).ok_or(DocError::from(tooncraft_doc::ExposureError::BadRange(a, b)))?;
    let name = l.name.clone();
    let mut parts = vec![Part::Layers(e.project.layers.clone())];
    // the new drawings, held until the next one
    let mut new: Vec<DrawingId> = Vec::new();
    for _ in &at {
        let id = e.project.add_drawing(None)?;
        parts.insert(0, Part::Drawing { id, surface: None });
        new.push(id);
    }
    let l = e.project.layer_mut(layer)?;
    for f in a + 1..b {
        l.cells[f as usize] = Cell::Hold;
    }
    for (f, id) in at.iter().zip(&new) {
        l.set_key(*f, *id);
    }
    if guides {
        let (w, h) = (e.project.width(), e.project.height());
        let img = |d: DrawingId| e.project.drawing(d).map(Surface::to_image).unwrap_or_else(|| RgbaImage::transparent(w, h));
        let (ia, ib) = (img(da), img(db));
        let gi = e.project.add_layer(&format!("{name} guides"), layer + 1)?;
        let mut keys = Vec::new();
        for (f, frac) in at.iter().zip(spacing(count, ease)) {
            let mut s = Surface::new(w, h)?;
            s.load_image(&blend(&ia, &ib, frac))?;
            s.prune();
            let id = e.project.add_drawing(Some(s))?;
            parts.insert(0, Part::Drawing { id, surface: None });
            keys.push((*f, id));
        }
        let g = e.project.layer_mut(gi)?;
        g.opacity = 0.4;
        g.locked = true;
        for (f, id) in keys {
            g.set_key(f, id);
        }
        if let Some(last) = at.last() {
            for f in last + 1..b {
                g.cells[f as usize] = Cell::Hold;
            }
        }
    }
    e.push(Entry { label: "Add inbetweens".into(), parts });
    Ok(())
}

/// Most vector points all the generated inbetweens of one command hold together.
pub const MAX_GENERATED_POINTS: usize = 4_000_000;

/// Is the drawing a generated inbetween (never taken for a key)?
fn generated(e: &Engine, d: DrawingId) -> bool {
    e.project.vectors.get(&d).is_some_and(|v| v.generated)
}

/// The two keys [`generate`] morphs between for `frame` on `layer`: the key at or before the
/// frame (past generated drawings) and the next key after it, as (frame, drawing) pairs. `None`
/// when there are not two such keys.
pub fn key_pair(p: &tooncraft_doc::Project, layer: usize, frame: u32) -> Option<((u32, DrawingId), (u32, DrawingId))> {
    let l = p.layers.get(layer)?;
    let key_at = |f: u32| match l.cells.get(f as usize) {
        Some(Cell::Key(d)) if !p.vectors.get(d).is_some_and(|v| v.generated) => Some(*d),
        _ => None,
    };
    // a blank frame between keys looks back from itself
    let start = l.exposure_start(frame).unwrap_or(frame.min((l.cells.len() as u32).saturating_sub(1)));
    let a = (0..=start).rev().find(|f| key_at(*f).is_some())?;
    let b = (a + 1..l.cells.len() as u32).find(|f| key_at(*f).is_some())?;
    Some(((a, key_at(a)?), (b, key_at(b)?)))
}

/// Fill `count` new drawings between the key drawing at or before `frame` and the next key with
/// lines morphed from the two, placed (and posed) along the spacing chart for `ease`. Generated
/// inbetweens are not keys: they are skipped when looking for the keys, and a new run replaces
/// the ones an earlier run left between the same keys. Both keys must be vector drawings. Blank
/// frames between the keys come to hold the drawings before them. One undo step.
pub(crate) fn generate(e: &mut Engine, layer: usize, frame: u32, count: u32, ease: Ease) -> Result<()> {
    e.check_unlocked(layer)?;
    if count == 0 || count > MAX_INBETWEENS {
        return Err(EngineError::Limit("inbetweens (1 to 32 at a time)"));
    }
    let l = e.project.layer(layer)?;
    let len = l.cells.len() as u32;
    let key_at = |f: u32| match l.cells.get(f as usize) {
        Some(Cell::Key(d)) => !generated(e, *d),
        _ => false,
    };
    // the key at or before the frame (past generated drawings), and the next key after it
    let start = l.exposure_start(frame).ok_or(EngineError::NoDrawing(frame))?;
    let a = (0..=start).rev().find(|f| key_at(*f)).ok_or(EngineError::NoDrawing(frame))?;
    let b = (a + 1..len).find(|f| key_at(*f)).ok_or(EngineError::NoDrawing(frame + 1))?;
    let (da, db) = (l.drawing_at(a).ok_or(EngineError::NoDrawing(a))?, l.drawing_at(b).ok_or(EngineError::NoDrawing(b))?);
    let at = frames(a, b, count, ease).ok_or(DocError::from(tooncraft_doc::ExposureError::BadRange(a, b)))?;
    let (Some(va), Some(vb)) = (e.project.vectors.get(&da), e.project.vectors.get(&db)) else { return Err(EngineError::NotVector) };
    if e.project.drawing_count().saturating_add(at.len()) > tooncraft_doc::MAX_DRAWINGS {
        return Err(DocError::TooManyDrawings.into());
    }
    // pairing samples every line within a fixed budget per line; the inbetweens' size is then
    // known exactly and capped before any is made
    let morph = tooncraft_vector::morph::Morph::new(va, vb);
    if morph.points().saturating_mul(at.len()) > MAX_GENERATED_POINTS {
        return Err(EngineError::Limit("vector points for inbetweens at once (fewer inbetweens or simpler keys)"));
    }
    let (w, h) = (e.project.width(), e.project.height());
    let mut parts = vec![Part::Layers(e.project.layers.clone())];
    let mut made: Vec<(u32, DrawingId)> = Vec::with_capacity(at.len());
    let result = (|| -> Result<()> {
        for (f, t) in at.iter().zip(spacing(count, ease)) {
            let mut v = morph.at(t);
            v.generated = true;
            let surface = crate::vector::render(&v, w, h)?;
            let id = e.project.add_drawing(Some(surface))?;
            parts.insert(0, Part::Drawing { id, surface: None });
            parts.insert(0, Part::Vector { id, strokes: e.project.vectors.insert(id, v) });
            made.push((*f, id));
        }
        Ok(())
    })();
    if let Err(x) = result {
        // put back what was made: no change without an undo step (`swap` cannot fail; what it
        // returns is the redo entry, not needed here)
        let _redo = Entry { label: String::new(), parts }.swap(&mut e.project);
        return Err(x);
    }
    // the earlier run's drawings between the keys give way (undo brings them back)
    let l = e.project.layer_mut(layer)?;
    for f in a + 1..b {
        if let Some(c) = l.cells.get_mut(f as usize) {
            *c = Cell::Hold;
        }
    }
    for (f, id) in made {
        l.set_key(f, id);
    }
    e.push(Entry { label: "Generate inbetweens".into(), parts });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_follow_the_chart_and_stay_between() {
        assert_eq!(frames(0, 8, 3, Ease::Linear), Some(vec![2, 4, 6]));
        assert_eq!(frames(0, 4, 3, Ease::In), Some(vec![1, 2, 3]));
        assert_eq!(frames(0, 3, 3, Ease::Linear), None);
        let slow = frames(0, 12, 3, Ease::Out).unwrap();
        assert!(slow[2] >= 10 && slow.windows(2).all(|w| w[1] > w[0]), "{slow:?}");
    }
}

#[cfg(test)]
mod key_pair_tests {
    use super::*;
    use crate::Command;
    use tooncraft_vector::VPoint;

    #[test]
    fn the_key_pair_skips_generated_drawings_and_needs_two_keys() {
        let mut e = Engine::new(tooncraft_doc::Project::new("K", 100, 100, 24, 12).unwrap());
        e.apply(Command::SetLayerVector { layer: 0, vector: true }).unwrap();
        for (frame, y) in [(0u32, 20.0f32), (8, 80.0)] {
            let points = vec![VPoint::new(10.0, y, 3.0), VPoint::new(90.0, y, 3.0)];
            e.apply(Command::NewDrawing { layer: 0, frame }).unwrap();
            e.apply(Command::VectorStroke { layer: 0, frame, color: [0, 0, 0, 255], points, tolerance: 0.0, style: Default::default() }).unwrap();
        }
        let p = &e.project;
        let (a, b) = (p.drawing_at(0, 0).unwrap(), p.drawing_at(0, 8).unwrap());
        assert_eq!(key_pair(p, 0, 3), Some(((0, a), (8, b))));
        assert_eq!(key_pair(p, 0, 8), None, "nothing after the last key");
        e.apply(Command::GenerateInbetweens { layer: 0, frame: 0, count: 3, ease: Ease::Linear }).unwrap();
        assert_eq!(key_pair(&e.project, 0, 5), Some(((0, a), (8, b))), "generated drawings are not keys");
        assert_eq!(key_pair(&e.project, 9, 0), None);
    }
}
