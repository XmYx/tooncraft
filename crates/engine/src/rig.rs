//! Rig templates: a puppet (a peg, every peg below it, the layers hanging from them with their
//! drawings and deformers, and the poses and controllers that drive them) kept in a file of its own
//! to put into other shots. The file is an ordinary ToonCraft project file holding only the rig,
//! with the extension [`EXTENSION`]; inserting it copies everything into the shot with fresh ids,
//! as one undo step.
//!
//! Everything read is untrusted: the file goes through the project loader's checks and repairs, its
//! size is capped before reading, and every limit of the shot (pegs, layers, drawings, poses,
//! controllers) is checked before anything is added.

use std::collections::{BTreeMap, BTreeSet};

use tooncraft_doc::controller::Controller;
use tooncraft_doc::pose::{self, Pose};
use tooncraft_doc::{Cell, DocError, DrawingId, LayerId, PegId, Project, peg};

use crate::undo::{Entry, Part};
use crate::{Engine, EngineError, Result};

/// File extension of rig templates.
pub const EXTENSION: &str = "toonrig";
/// Largest rig template file read (bytes): a puppet's parts, far below a whole shot.
pub const MAX_FILE: u64 = 128 << 20;

/// What a rig template holds, for the library list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub pegs: usize,
    pub layers: usize,
    pub drawings: usize,
    pub poses: usize,
    pub controllers: usize,
}

/// A summary of a rig template project.
pub fn summary(t: &Project) -> Summary {
    Summary { pegs: t.pegs.len(), layers: t.layers.len(), drawings: t.drawing_count(), poses: t.poses.len(), controllers: t.controllers.len() }
}

/// What a rig under `roots` takes from `src`: its pegs, the layers hanging from them and the
/// drawings those show (each once, in first-use order).
struct Parts {
    pegs: Vec<PegId>,
    layers: Vec<usize>,
    drawings: Vec<DrawingId>,
}

fn parts(src: &Project, roots: &[PegId]) -> Result<Parts> {
    let mut seen: BTreeSet<PegId> = BTreeSet::new();
    let mut pegs: Vec<PegId> = Vec::new();
    for r in roots {
        for id in pose::below(&src.pegs, *r) {
            if seen.insert(id) {
                pegs.push(id);
            }
        }
    }
    if pegs.is_empty() {
        return Err(EngineError::Import("the rig has no pegs".into()));
    }
    let layers: Vec<usize> = (0..src.layers.len()).filter(|i| src.layers.get(*i).and_then(|l| l.peg).is_some_and(|p| seen.contains(&p))).collect();
    let mut used: BTreeSet<DrawingId> = BTreeSet::new();
    let mut drawings: Vec<DrawingId> = Vec::new();
    for li in &layers {
        let Some(l) = src.layers.get(*li) else { continue };
        let masked = l.mask.map(|m| m.drawing);
        let keys = l.cells.iter().filter_map(|c| if let Cell::Key(d) = c { Some(*d) } else { None });
        for d in keys.chain(masked).chain(l.colour_pairs.iter().flat_map(|(a, b)| [*a, *b])) {
            if src.drawing(d).is_some() && used.insert(d) {
                drawings.push(d);
            }
        }
    }
    Ok(Parts { pegs, layers, drawings })
}

/// Whether `dst` has room for `parts` (`spare` layers of `dst` are to go, so they do not count).
fn room(dst: &Project, parts: &Parts, spare: usize) -> Result<()> {
    if dst.pegs.len() + parts.pegs.len() > peg::MAX_PEGS {
        return Err(DocError::TooManyPegs.into());
    }
    if dst.layers.len().saturating_sub(spare) + parts.layers.len() > tooncraft_doc::MAX_LAYERS {
        return Err(DocError::TooManyLayers.into());
    }
    if dst.drawing_count() + parts.drawings.len() > tooncraft_doc::MAX_DRAWINGS {
        return Err(DocError::TooManyDrawings.into());
    }
    Ok(())
}

/// Copy the rig under `roots` (each root and every peg below it) from `src` into `dst`: the pegs
/// (roots hang from nothing), the layers that hang from them (put on top of `dst`'s stack, cells
/// cut or padded to `dst`'s length), the drawings and vector lines they show, and the poses and
/// controllers that name only these pegs. Ids are fresh in `dst`. Room is checked first (`spare`
/// layers of `dst` are to go); on a later error `dst` may be half changed, so callers run this
/// on a copy. Returns how many of `src`'s poses and controllers were left out.
fn merge(dst: &mut Project, src: &Project, roots: &[PegId], spare: usize) -> Result<usize> {
    let found = parts(src, roots)?;
    room(dst, &found, spare)?;
    let Parts { pegs, layers, drawings } = found;
    // pegs: create all, then hang them as they hung
    let mut peg_map: BTreeMap<PegId, PegId> = BTreeMap::new();
    for id in &pegs {
        let Some(p) = src.peg(*id) else { continue };
        let new = dst.add_peg(&p.name, None)?;
        if let Some(q) = dst.peg_mut(new) {
            q.pivot = p.pivot;
            q.keys = p.keys.clone();
        }
        peg_map.insert(*id, new);
    }
    for id in &pegs {
        let (Some(p), Some(new)) = (src.peg(*id), peg_map.get(id)) else { continue };
        if let Some(parent) = p.parent.and_then(|q| peg_map.get(&q)) {
            dst.set_peg_parent(*new, Some(*parent))?;
        }
    }
    // drawings, with their vector lines, marks and names
    let mut drawing_map: BTreeMap<DrawingId, DrawingId> = BTreeMap::new();
    for d in &drawings {
        let s = src.drawing_owned(*d)?;
        let new = dst.add_drawing(s)?;
        if let Some(v) = src.vectors.get(d) {
            dst.vectors.insert(new, v.clone());
        }
        if let Some(m) = src.marks.get(d) {
            dst.marks.insert(new, *m);
        }
        drawing_map.insert(*d, new);
    }
    for (d, new) in &drawing_map {
        if let Some(name) = src.drawing_names.get(d) {
            // a name the shot already uses is left off rather than refusing the rig
            let _ = dst.set_drawing_name(*new, name);
        }
    }
    let map_d = |d: DrawingId| drawing_map.get(&d).copied();
    // layers, on top, in their order
    let mut layer_map: BTreeMap<LayerId, LayerId> = BTreeMap::new();
    let length = dst.length() as usize;
    for li in &layers {
        let Some(l) = src.layers.get(*li) else { continue };
        let at = dst.layers.len();
        let index = dst.add_layer(&l.name, at)?;
        let id = dst.layers.get(index).map(|x| x.id).ok_or(DocError::NoLayer(index))?;
        let mut copy = l.clone();
        copy.id = id;
        copy.folder = None;
        copy.peg = l.peg.and_then(|p| peg_map.get(&p).copied());
        copy.cells = l.cells.iter().map(|c| if let Cell::Key(d) = c { map_d(*d).map(Cell::Key).unwrap_or(Cell::Blank) } else { *c }).collect();
        copy.cells.resize(length, Cell::Blank);
        if let Some(Cell::Hold) = copy.cells.first() {
            copy.cells[0] = Cell::Blank;
        }
        copy.mask = l.mask.and_then(|m| map_d(m.drawing).map(|drawing| tooncraft_doc::LayerMask { drawing, ..m }));
        copy.mouth_chart = l.mouth_chart.iter().filter_map(|(k, d)| map_d(*d).map(|d| (*k, d))).collect();
        copy.colour_pairs = l.colour_pairs.iter().filter_map(|(a, b)| Some((map_d(*a)?, map_d(*b)?))).collect();
        layer_map.insert(l.id, id);
        if let Some(slot) = dst.layers.get_mut(index) {
            *slot = copy;
        }
    }
    for li in (dst.layers.len() - layer_map.len())..dst.layers.len() {
        if let Some(l) = dst.layers.get_mut(li) {
            l.colour_of = l.colour_of.and_then(|c| layer_map.get(&c).copied());
        }
    }
    // poses and controllers that only name this rig; the rest are counted, not lost silently
    let mut dropped = 0;
    let map_pose = |p: &Pose| -> Option<Pose> {
        let keys: Option<Vec<_>> = p.keys.iter().map(|(id, k)| peg_map.get(id).map(|n| (*n, *k))).collect();
        let deformers = p.deformers.iter().filter_map(|d| layer_map.get(&d.layer).map(|l| pose::DeformPose { layer: *l, ..d.clone() })).collect();
        Some(Pose { name: p.name.clone(), keys: keys?, deformers })
    };
    for p in &src.poses {
        match map_pose(p) {
            Some(q) if dst.poses.len() < pose::MAX_POSES => dst.poses.push(q),
            _ => dropped += 1,
        }
    }
    for c in &src.controllers {
        let stops: Option<Vec<_>> = c.stops.iter().map(|s| map_pose(&s.pose).map(|pose| tooncraft_doc::controller::Stop { at: s.at, pose })).collect();
        match stops {
            Some(stops) if dst.controllers.len() < tooncraft_doc::controller::MAX_CONTROLLERS => {
                dst.controllers.push(Controller { name: c.name.clone(), stops, keys: c.keys.clone() }.sanitized())
            }
            _ => dropped += 1,
        }
    }
    Ok(dropped)
}

/// The rig under `root` as a project of its own (the template), named `name`.
pub fn extract(p: &Project, root: PegId, name: &str) -> Result<Project> {
    if p.peg(root).is_none() {
        return Err(DocError::NoPeg(root.0).into());
    }
    let mut t = Project::new(name, p.width(), p.height(), p.fps(), p.length())?;
    let blank = t.layers.len();
    // the new project's one blank layer goes afterwards: it does not count against the limit
    merge(&mut t, p, &[root], blank)?;
    if t.layers.len() > blank {
        t.delete_layer(0)?;
    }
    Ok(t)
}

/// The roots of a template: its pegs that hang from nothing.
fn roots(t: &Project) -> Vec<PegId> {
    t.pegs.iter().filter(|p| p.parent.is_none()).map(|p| p.id).collect()
}

/// Put template `t` into the shot as one undo step (the canvas centres line up when the sizes
/// differ).
pub fn insert(e: &mut Engine, mut t: Project) -> Result<()> {
    if e.is_stroking() {
        return Err(EngineError::Busy);
    }
    // room first, before any drawing is copied or reframed
    let roots = roots(&t);
    room(&e.project, &parts(&t, &roots)?, 0)?;
    let (w, h) = (e.project.width(), e.project.height());
    if (t.width(), t.height()) != (w, h) {
        let dx = (w as i64 - t.width() as i64) / 2;
        let dy = (h as i64 - t.height() as i64) / 2;
        t.reframe(w, h, dx, dy)?;
        // deformer points live in drawing pixels: move them with the drawings
        let (fx, fy) = (dx as f32, dy as f32);
        let shift = |p: &mut (f32, f32)| *p = (p.0 + fx, p.1 + fy);
        // vector lines live in canvas pixels too: they move with the drawings they paint
        for v in t.vectors.values_mut() {
            for p in v.strokes.iter_mut().flat_map(|s| s.points.iter_mut()) {
                p.x += fx;
                p.y += fy;
            }
        }
        for l in &mut t.layers {
            for d in &mut l.deformers {
                d.rest.iter_mut().for_each(shift);
                d.keys.iter_mut().flat_map(|k| k.points.iter_mut()).for_each(shift);
            }
        }
        for p in t.poses.iter_mut().chain(t.controllers.iter_mut().flat_map(|c| c.stops.iter_mut().map(|s| &mut s.pose))) {
            p.deformers.iter_mut().flat_map(|d| d.points.iter_mut()).for_each(shift);
        }
    }
    let before = Box::new(e.project.clone());
    let mut work = e.project.clone();
    e.rig_dropped = merge(&mut work, &t, &roots, 0)?;
    e.project = work;
    e.push(Entry { label: "Insert rig".into(), parts: vec![Part::Whole(before)] });
    Ok(())
}

/// Write the rig under `peg` to `path` as a template named after the peg. Not an undo step.
pub fn save_template(e: &Engine, peg: PegId, path: &str) -> Result<()> {
    let name = e.project.peg(peg).map(|p| p.name.clone()).ok_or(DocError::NoPeg(peg.0))?;
    let t = extract(&e.project, peg, &name)?;
    let bytes = tooncraft_format::to_bytes(&t).map_err(|err| EngineError::Import(err.to_string()))?;
    craft_atomic::atomic_write(std::path::Path::new(path), &bytes).map_err(|err| EngineError::Import(format!("{path}: {err}")))?;
    Ok(())
}

/// Read a rig template file (size capped first, then the project loader's checks).
pub fn read_template(path: &str) -> Result<Project> {
    let p = std::path::Path::new(path);
    let len = std::fs::metadata(p).map_err(|err| EngineError::Import(format!("{path}: {err}")))?.len();
    if len > MAX_FILE {
        return Err(EngineError::Import(format!("{path} is larger than {} MB", MAX_FILE >> 20)));
    }
    let bytes = std::fs::read(p).map_err(|err| EngineError::Import(format!("{path}: {err}")))?;
    let t = tooncraft_format::from_bytes(&bytes).map_err(|err| EngineError::Import(err.to_string()))?;
    if t.pegs.is_empty() {
        return Err(EngineError::Import(format!("{path} holds no rig (no pegs)")));
    }
    Ok(t)
}
