//! Several shots in one project file.
//!
//! The project being edited is always one shot: the [`Project`] itself, so every command,
//! render and export works on it unchanged. The others travel along in [`Project::shots`],
//! in the order the shot list shows them: an entry with a project is a shot waiting its turn,
//! and the entry without one stands for the shot being edited. A project that was never given a
//! second shot keeps an empty list (old files are just that). Switching shots swaps the
//! edited project with a waiting one; the list moves along with whichever shot is edited, so
//! a waiting shot never holds a list of its own.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::{DocError, Project, Result};

/// Most shots in one project.
pub const MAX_SHOTS: usize = 256;
/// Longest shot name (characters).
pub const MAX_SHOT_NAME: usize = 200;

/// A shot's id, stable for the project's life (nested sequences refer to shots by it).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ShotId(pub u64);

/// One entry of the shot list.
#[derive(Clone, Debug, PartialEq)]
pub struct Shot {
    pub id: ShotId,
    /// A waiting shot (shared, so undo snapshots and nested sequences are cheap); `None` for
    /// the shot being edited (the project itself).
    pub project: Option<Arc<Project>>,
}

/// What the shot list shows of one shot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShotInfo {
    pub id: ShotId,
    pub name: String,
    /// Length in frames.
    pub length: u32,
    /// The shot being edited.
    pub current: bool,
}

fn clean_name(name: &str) -> String {
    let n: String = name.trim().chars().take(MAX_SHOT_NAME).collect();
    if n.is_empty() { "Shot".to_owned() } else { n }
}

impl Project {
    /// Every shot in list order (a project with one shot lists just itself).
    pub fn shot_list(&self) -> Vec<ShotInfo> {
        if self.shots.is_empty() {
            return vec![ShotInfo { id: self.shot_id, name: self.name.clone(), length: self.length(), current: true }];
        }
        self.shots
            .iter()
            .map(|s| match &s.project {
                Some(p) => ShotInfo { id: s.id, name: p.name.clone(), length: p.length(), current: false },
                None => ShotInfo { id: s.id, name: self.name.clone(), length: self.length(), current: true },
            })
            .collect()
    }

    /// The project's name, which does not change when another shot is edited: the name of its
    /// first shot (id 0, the one it was made with), or of the first in the list once that one
    /// is gone. Autosave recovery is keyed by it.
    pub fn project_name(&self) -> &str {
        let first = ShotId(0);
        if self.shots.is_empty() || self.shot_id == first {
            return &self.name;
        }
        if let Some(p) = self.shot(first) {
            return &p.name;
        }
        match self.shots.first() {
            Some(Shot { project: Some(p), .. }) => &p.name,
            _ => &self.name,
        }
    }

    /// How many shots the project has.
    pub fn shot_count(&self) -> usize {
        self.shots.len().max(1)
    }

    /// The shot with `id`: the edited one or a waiting one.
    pub fn shot(&self, id: ShotId) -> Option<&Project> {
        if id == self.shot_id {
            return Some(self);
        }
        self.shots.iter().find(|s| s.id == id).and_then(|s| s.project.as_deref())
    }

    /// The list with the edited shot in it, so shots can be added around it.
    fn listed(&mut self) {
        if self.shots.is_empty() {
            self.shots.push(Shot { id: self.shot_id, project: None });
        }
    }

    fn next_shot_id(&self) -> ShotId {
        let top = self.shots.iter().map(|s| s.id.0).chain(std::iter::once(self.shot_id.0)).max().unwrap_or(0);
        ShotId(top.saturating_add(1))
    }

    /// Add a new shot with one empty layer, the edited shot's canvas and frame rate and
    /// `length` frames, at list position `at` (the end when `None` or past it).
    pub fn add_shot(&mut self, name: &str, length: u32, at: Option<usize>) -> Result<ShotId> {
        if self.shot_count() >= MAX_SHOTS {
            return Err(DocError::TooManyShots);
        }
        let shot = Project::new(&clean_name(name), self.width(), self.height(), self.fps(), length)?;
        self.insert_shot(shot, at)
    }

    /// Add a copy of shot `id` (its drawings are shared until either is drawn on) right after it.
    pub fn duplicate_shot(&mut self, id: ShotId, name: &str) -> Result<ShotId> {
        if self.shot_count() >= MAX_SHOTS {
            return Err(DocError::TooManyShots);
        }
        let mut copy = self.shot(id).ok_or(DocError::NoShot(id.0))?.clone();
        copy.shots.clear();
        copy.name = clean_name(name);
        let at = self.shot_list().iter().position(|s| s.id == id).map(|i| i + 1);
        self.insert_shot(copy, at)
    }

    fn insert_shot(&mut self, mut shot: Project, at: Option<usize>) -> Result<ShotId> {
        self.listed();
        let id = self.next_shot_id();
        shot.shot_id = id;
        shot.shots.clear();
        let at = at.unwrap_or(self.shots.len()).min(self.shots.len());
        self.shots.insert(at, Shot { id, project: Some(Arc::new(shot)) });
        Ok(id)
    }

    /// Edit shot `id` instead: the edited shot waits in its place in the list.
    pub fn switch_shot(&mut self, id: ShotId) -> Result<()> {
        if id == self.shot_id {
            return Ok(());
        }
        let i = self.shots.iter().position(|s| s.id == id && s.project.is_some()).ok_or(DocError::NoShot(id.0))?;
        let me = self.shots.iter().position(|s| s.project.is_none()).ok_or(DocError::NoShot(self.shot_id.0))?;
        let Some(next) = self.shots.get_mut(i).and_then(|s| s.project.take()) else { return Err(DocError::NoShot(id.0)) };
        let list = std::mem::take(&mut self.shots);
        let old = std::mem::replace(self, Arc::unwrap_or_clone(next));
        self.shots = list;
        if let Some(slot) = self.shots.get_mut(me) {
            slot.project = Some(Arc::new(old));
        }
        Ok(())
    }

    /// Remove a waiting shot (the edited shot cannot be removed; switch away first).
    pub fn remove_shot(&mut self, id: ShotId) -> Result<Project> {
        if id == self.shot_id {
            return Err(DocError::CurrentShot);
        }
        let i = self.shots.iter().position(|s| s.id == id).ok_or(DocError::NoShot(id.0))?;
        let gone = self.shots.remove(i).project.ok_or(DocError::NoShot(id.0))?;
        // layers that showed the removed shot become normal layers again, in every shot
        let shows = |l: &crate::Layer| l.sequence.is_some_and(|s| s.shot == id);
        for l in self.layers.iter_mut().filter(|l| shows(l)) {
            l.sequence = None;
        }
        for s in &mut self.shots {
            if let Some(p) = s.project.as_mut()
                && p.layers.iter().any(shows)
            {
                for l in Arc::make_mut(p).layers.iter_mut().filter(|l| shows(l)) {
                    l.sequence = None;
                }
            }
        }
        if self.shots.len() == 1 {
            // one shot again: the list goes, and the file is as it was before shots
            self.shots.clear();
        }
        Ok(Arc::unwrap_or_clone(gone))
    }

    /// Rename shot `id`.
    pub fn rename_shot(&mut self, id: ShotId, name: &str) -> Result<()> {
        let name = clean_name(name);
        if id == self.shot_id {
            self.name = name;
            return Ok(());
        }
        let s = self.shots.iter_mut().find(|s| s.id == id).and_then(|s| s.project.as_mut()).ok_or(DocError::NoShot(id.0))?;
        Arc::make_mut(s).name = name;
        Ok(())
    }

    /// Move shot `id` to list position `to` (clamped).
    pub fn move_shot(&mut self, id: ShotId, to: usize) -> Result<()> {
        if self.shot(id).is_none() {
            return Err(DocError::NoShot(id.0));
        }
        self.listed();
        let i = self.shots.iter().position(|s| s.id == id).ok_or(DocError::NoShot(id.0))?;
        let s = self.shots.remove(i);
        let to = to.min(self.shots.len());
        self.shots.insert(to, s);
        Ok(())
    }

    /// Put back a shot list read from a file: ids made unique, at most [`MAX_SHOTS`], waiting
    /// shots without lists of their own, and exactly one entry for the edited shot (added at the
    /// end when the file had none). A list of only the edited shot is dropped.
    pub fn set_shots(&mut self, shots: Vec<Shot>) {
        let mut seen = std::collections::BTreeSet::new();
        let mut out: Vec<Shot> = Vec::new();
        let mut have_current = false;
        for mut s in shots.into_iter().take(MAX_SHOTS) {
            if !seen.insert(s.id) {
                continue;
            }
            match s.project.as_mut() {
                None if s.id == self.shot_id && !have_current => have_current = true,
                None => continue,
                Some(_) if s.id == self.shot_id => continue,
                Some(p) => {
                    if !p.shots.is_empty() || p.shot_id != s.id {
                        let p = Arc::make_mut(p);
                        p.shots.clear();
                        p.shot_id = s.id;
                    }
                }
            }
            out.push(s);
        }
        if !have_current && !out.is_empty() {
            if out.len() >= MAX_SHOTS {
                out.pop();
            }
            out.push(Shot { id: self.shot_id, project: None });
        }
        if out.len() <= 1 {
            out.clear();
        }
        self.shots = out;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(p: &Project) -> Vec<(String, bool)> {
        p.shot_list().into_iter().map(|s| (s.name, s.current)).collect()
    }

    #[test]
    fn shots_are_added_switched_renamed_moved_and_removed() {
        let mut p = Project::new("One", 64, 48, 24, 10).unwrap();
        assert_eq!(names(&p), [("One".to_owned(), true)]);
        assert!(p.shots.is_empty(), "a single shot keeps no list");
        let two = p.add_shot("Two", 30, None).unwrap();
        assert_eq!(names(&p), [("One".to_owned(), true), ("Two".to_owned(), false)]);
        assert_eq!(p.shot(two).map(|s| (s.width(), s.height(), s.length())), Some((64, 48, 30)), "the same canvas");
        p.layers[0].name = "Ink".into();
        p.switch_shot(two).unwrap();
        assert_eq!((p.name.as_str(), p.length(), p.layers[0].name.as_str()), ("Two", 30, "Layer 1"));
        assert_eq!(names(&p), [("One".to_owned(), false), ("Two".to_owned(), true)]);
        let one = p.shot_list()[0].id;
        assert_eq!(p.shot(one).map(|s| s.layers[0].name.as_str()), Some("Ink"), "the first shot waits as it was");
        assert!(p.shot(one).is_some_and(|s| s.shots.is_empty()), "a waiting shot holds no list");
        p.rename_shot(one, "  Opening  ").unwrap();
        p.move_shot(two, 0).unwrap();
        assert_eq!(names(&p), [("Two".to_owned(), true), ("Opening".to_owned(), false)]);
        assert_eq!(p.remove_shot(two), Err(DocError::CurrentShot));
        p.switch_shot(one).unwrap();
        let gone = p.remove_shot(two).unwrap();
        assert_eq!(gone.name, "Two");
        assert!(p.shots.is_empty(), "back to one shot, no list");
        assert_eq!(p.switch_shot(ShotId(77)), Err(DocError::NoShot(77)));
        assert_eq!(p.rename_shot(ShotId(77), "x"), Err(DocError::NoShot(77)));
        assert_eq!(p.move_shot(ShotId(77), 0), Err(DocError::NoShot(77)));
    }

    #[test]
    fn the_project_name_stays_while_shots_switch() {
        let mut p = Project::new("Film", 8, 8, 24, 2).unwrap();
        let two = p.add_shot("Two", 2, Some(0)).unwrap();
        assert_eq!(p.project_name(), "Film");
        p.switch_shot(two).unwrap();
        assert_eq!((p.name.as_str(), p.project_name()), ("Two", "Film"));
        p.switch_shot(ShotId(0)).unwrap();
        p.switch_shot(two).unwrap();
        p.remove_shot(ShotId(0)).unwrap();
        assert_eq!(p.project_name(), "Two", "the first shot left: the next one names it");
    }

    #[test]
    fn duplicates_share_drawings_and_the_list_is_capped() {
        let mut p = Project::new("A", 32, 32, 24, 4).unwrap();
        let d = p.add_drawing(None).unwrap();
        p.layers[0].set_key(0, d);
        let me = p.shot_id;
        let copy = p.duplicate_shot(me, "A copy").unwrap();
        assert_eq!(p.shot(copy).map(|s| s.drawing_count()), Some(1));
        assert_eq!(p.shot_list()[1].name, "A copy", "right after the original");
        while p.shot_count() < MAX_SHOTS {
            p.add_shot("x", 1, None).unwrap();
        }
        assert_eq!(p.add_shot("y", 1, None), Err(DocError::TooManyShots));
        assert_eq!(p.duplicate_shot(me, "z"), Err(DocError::TooManyShots));
    }

    #[test]
    fn hostile_lists_are_repaired() {
        let mut p = Project::new("A", 16, 16, 24, 2).unwrap();
        let mut nested = Project::new("B", 16, 16, 24, 2).unwrap();
        nested.shots = vec![Shot { id: ShotId(9), project: Some(Arc::new(Project::new("deep", 16, 16, 24, 1).unwrap())) }];
        let b = || Some(Arc::new(nested.clone()));
        p.set_shots(vec![
            Shot { id: ShotId(5), project: b() },
            Shot { id: ShotId(5), project: b() },
            Shot { id: ShotId(0), project: b() },
            Shot { id: ShotId(6), project: None },
        ]);
        // the duplicate, the waiting shot claiming the edited id and the stray empty entry went;
        // the edited shot was added at the end
        let ids: Vec<u64> = p.shots.iter().map(|s| s.id.0).collect();
        assert_eq!(ids, [5, 0]);
        assert!(p.shot(ShotId(5)).is_some_and(|s| s.shots.is_empty() && s.shot_id == ShotId(5)), "no lists inside lists");
        p.set_shots(vec![Shot { id: ShotId(0), project: None }]);
        assert!(p.shots.is_empty());
    }
}

// ----- nested sequences -----

/// How deep shots may nest in one another (a shot in a shot in a shot …) before the deeper ones
/// are left out; nesting a shot inside itself is refused when it is set up, and this cap stops
/// any loop a hostile file builds.
pub const MAX_NEST_DEPTH: u32 = 4;

/// A layer that shows another shot of the project (a nested sequence): its frame `f` shows
/// that shot's frame `f - start` as its camera films it, held off before `start` and after the
/// shot ends unless `looped`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sequence {
    pub shot: ShotId,
    #[serde(default)]
    pub start: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub looped: bool,
}

/// Most nested-shot frames one picture renders (all nested layers, at every depth, together),
/// checked before each one is made: a file that fans shots out into shots stays bounded.
pub const MAX_NESTED_RENDERS: u32 = 256;

type Library = std::rc::Rc<Vec<(ShotId, Arc<Project>)>>;

thread_local! {
    /// The waiting shots of the project being rendered (nested shots hold no list of their
    /// own), how deep the nesting is, how many nested frames this picture has rendered, and the
    /// nested frames already made for it.
    static LIBRARY: std::cell::RefCell<Library> = std::cell::RefCell::new(std::rc::Rc::new(Vec::new()));
    static DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    static WORK: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// How many render calls are open on this thread (a picture's render calls itself).
    static OPEN: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    static MADE: std::cell::RefCell<std::collections::HashMap<(ShotId, u32), Option<Arc<tooncraft_raster::Surface>>>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

/// One open render call; the outermost one of a picture starts its nested-shot state afresh.
pub(crate) struct RenderScope;

impl Drop for RenderScope {
    fn drop(&mut self) {
        OPEN.with(|o| o.set(o.get().saturating_sub(1)));
    }
}

/// Start a render call of `p` (the render entry points call this). The outermost call of a
/// picture (no render call open on this thread) starts afresh: the shot list nested shots see,
/// the work count and the nested frames made.
pub(crate) fn begin_render(p: &Project) -> RenderScope {
    let outer = OPEN.with(|o| {
        let n = o.get();
        o.set(n.saturating_add(1));
        n == 0
    });
    if outer {
        fresh(p);
    }
    RenderScope
}

fn fresh(p: &Project) {
    WORK.with(|w| w.set(0));
    MADE.with(|m| {
        if let Ok(mut m) = m.try_borrow_mut() {
            m.clear();
        }
    });
    let lib: Vec<(ShotId, Arc<Project>)> = p.shots.iter().filter_map(|s| Some((s.id, s.project.clone()?))).collect();
    LIBRARY.with(|l| {
        if let Ok(mut l) = l.try_borrow_mut() {
            *l = std::rc::Rc::new(lib);
        }
    });
}

/// Puts the depth back as it was when dropped.
struct Deeper(u32);

impl Drop for Deeper {
    fn drop(&mut self) {
        DEPTH.with(|d| d.set(self.0));
    }
}

/// The waiting shots the picture being rendered can see.
fn library() -> Library {
    LIBRARY.with(|l| l.try_borrow().map(|v| v.clone()).unwrap_or_default())
}

/// The frame of the nested shot that `frame` of the layer shows, if any: nothing before the
/// layer's start, nor after the nested shot ends unless it loops (the layer is off there; it
/// does not hold a frame).
pub fn nested_frame(seq: &Sequence, length: u32, frame: u32) -> Option<u32> {
    let f = frame.checked_sub(seq.start)?;
    if length == 0 {
        return None;
    }
    if seq.looped { Some(f % length) } else { (f < length).then_some(f) }
}

/// The picture a nested-sequence layer shows at `frame` of `p`: the nested shot's frame as its
/// camera films it (no paper), on a canvas of `p`'s size (centred when the sizes differ).
/// `None` when the shot is missing or is the shot being edited, past its end, nested too deep,
/// or the picture's budget of nested frames is spent.
pub fn nested_picture(p: &Project, seq: &Sequence, frame: u32) -> Option<Arc<tooncraft_raster::Surface>> {
    let depth = DEPTH.with(|d| d.get());
    if depth >= MAX_NEST_DEPTH {
        log::warn!("shots nest deeper than {MAX_NEST_DEPTH}: the deeper ones are left out");
        return None;
    }
    let lib = library();
    let sub = lib.iter().find(|(id, _)| *id == seq.shot).map(|(_, s)| s.clone())?;
    let f = nested_frame(seq, sub.length(), frame)?;
    // the same nested frame twice in one picture is made once
    if let Some(made) = MADE.with(|m| m.try_borrow().ok().and_then(|m| m.get(&(seq.shot, f)).cloned())) {
        return made;
    }
    let spent = WORK.with(|w| {
        let n = w.get();
        w.set(n.saturating_add(1));
        n >= MAX_NESTED_RENDERS
    });
    if spent {
        log::warn!("more than {MAX_NESTED_RENDERS} nested shot frames in one picture: the rest are left out");
        return None;
    }
    let _back = Deeper(depth);
    DEPTH.with(|d| d.set(depth + 1));
    let img = crate::render::render_camera(&sub, f, crate::RenderOptions { paper: false, ..Default::default() });
    let (w, h) = (p.width(), p.height());
    let img = if (img.width, img.height) == (w, h) {
        img
    } else {
        // another canvas size: centred, cut to this canvas
        let mut out = tooncraft_raster::RgbaImage::transparent(w, h);
        let (dx, dy) = ((w as i64 - img.width as i64) / 2, (h as i64 - img.height as i64) / 2);
        for y in 0..img.height as i64 {
            let ty = y + dy;
            if ty < 0 || ty >= h as i64 {
                continue;
            }
            for x in 0..img.width as i64 {
                let tx = x + dx;
                if tx < 0 || tx >= w as i64 {
                    continue;
                }
                let (si, di) = (((y * img.width as i64 + x) * 4) as usize, ((ty * w as i64 + tx) * 4) as usize);
                if let (Some(s), Some(d)) = (img.data.get(si..si + 4), out.data.get_mut(di..di + 4)) {
                    d.copy_from_slice(s);
                }
            }
        }
        out
    };
    let made = tooncraft_raster::Surface::new(w, h).ok().and_then(|mut s| s.load_image(&img).ok().map(|_| Arc::new(s)));
    MADE.with(|m| {
        if let Ok(mut m) = m.try_borrow_mut() {
            m.insert((seq.shot, f), made.clone());
        }
    });
    made
}

/// How many nested shot frames the last picture rendered (tests and statistics).
pub fn nested_renders() -> u32 {
    WORK.with(|w| w.get())
}

impl Project {
    /// Would a layer of this shot showing `shot` nest a shot inside itself (directly or through
    /// shots nested in it)? The walk is bounded by [`MAX_NEST_DEPTH`] and the shot count.
    pub fn nesting_loops(&self, shot: ShotId) -> bool {
        let lookup = |id: ShotId| self.shots.iter().find(|s| s.id == id).and_then(|s| s.project.clone());
        let mut stack = vec![(shot, 0u32)];
        let mut seen = std::collections::BTreeSet::new();
        while let Some((id, d)) = stack.pop() {
            if id == self.shot_id {
                return true;
            }
            if d > MAX_NEST_DEPTH + 1 || !seen.insert(id) {
                continue;
            }
            if let Some(sub) = lookup(id) {
                stack.extend(sub.layers.iter().filter_map(|l| l.sequence.map(|s| (s.shot, d + 1))));
            }
        }
        false
    }
}

#[cfg(test)]
mod nested_tests {
    use super::*;
    use crate::{Cell, RenderOptions, render_frame};

    fn red_dot(p: &mut Project, frame: u32, x: usize) {
        let d = p.add_drawing(None).unwrap();
        p.drawing_mut(d).unwrap().tile_mut(0).unwrap().bytes_mut()[x * 4..x * 4 + 4].copy_from_slice(&[255, 0, 0, 255]);
        p.layers[0].set_key(frame, d);
    }

    #[test]
    fn a_nested_shot_shows_its_frames_from_where_it_starts() {
        let mut p = Project::new("Main", 16, 16, 24, 10).unwrap();
        let inner = p.add_shot("Walk", 3, None).unwrap();
        p.switch_shot(inner).unwrap();
        for f in 0..3 {
            red_dot(&mut p, f, f as usize);
        }
        let main = p.shot_list()[0].id;
        p.switch_shot(main).unwrap();
        p.layers[0].sequence = Some(Sequence { shot: inner, start: 2, looped: false });
        let o = RenderOptions { paper: false, ..Default::default() };
        assert_eq!(render_frame(&p, 1, o).pixel(0, 0)[3], 0, "before it starts");
        assert_eq!(render_frame(&p, 2, o).pixel(0, 0), [255, 0, 0, 255], "its first frame");
        assert_eq!(render_frame(&p, 4, o).pixel(2, 0), [255, 0, 0, 255], "its third frame");
        assert_eq!(render_frame(&p, 5, o).pixel(0, 0)[3] + render_frame(&p, 5, o).pixel(2, 0)[3], 0, "after it ends");
        p.layers[0].sequence = Some(Sequence { shot: inner, start: 2, looped: true });
        assert_eq!(render_frame(&p, 5, o).pixel(0, 0), [255, 0, 0, 255], "looped: round again");
        // a nested shot that nests another: the edited shot's list is seen all the way down
        let deeper = p.add_shot("Blink", 3, None).unwrap();
        p.switch_shot(deeper).unwrap();
        red_dot(&mut p, 0, 7);
        p.switch_shot(inner).unwrap();
        p.add_layer("Blink", 1).unwrap();
        p.layers[1].sequence = Some(Sequence { shot: deeper, start: 0, looped: true });
        p.switch_shot(main).unwrap();
        assert_eq!(render_frame(&p, 2, o).pixel(7, 0), [255, 0, 0, 255], "two levels down");
    }

    #[test]
    fn nesting_a_shot_in_itself_is_caught_and_hostile_loops_stop() {
        let mut p = Project::new("A", 8, 8, 24, 4).unwrap();
        let a = p.shot_id;
        let b = p.add_shot("B", 4, None).unwrap();
        assert!(p.nesting_loops(a), "itself");
        assert!(!p.nesting_loops(b));
        // B nests A: A may not nest B
        p.switch_shot(b).unwrap();
        p.layers[0].sequence = Some(Sequence { shot: a, start: 0, looped: true });
        p.switch_shot(a).unwrap();
        assert!(p.nesting_loops(b));
        // a hostile file sets the loop up anyway: rendering stops at the depth cap
        p.layers[0].sequence = Some(Sequence { shot: b, start: 0, looped: true });
        red_dot(&mut p, 0, 1);
        let img = render_frame(&p, 0, RenderOptions::default());
        assert_eq!(img.width, 8);
        assert_eq!(DEPTH.with(|d| d.get()), 0, "the depth is put back");
        assert_eq!(nested_frame(&Sequence { shot: b, start: 0, looped: true }, 0, 5), None);
    }

    #[test]
    fn old_layers_have_no_sequence() {
        let p = Project::new("A", 8, 8, 24, 2).unwrap();
        let mut v = serde_json::to_value(&p.layers[0]).unwrap();
        assert!(v.get("sequence").is_none(), "nothing is written for a normal layer");
        v.as_object_mut().unwrap().remove("guide");
        let l: crate::Layer = serde_json::from_value(v).unwrap();
        assert_eq!(l.sequence, None);
        let _ = Cell::Blank;
    }
}

#[cfg(test)]
mod nested_budget_tests {
    use super::*;
    use crate::{RenderOptions, render_frame};

    #[test]
    fn a_fan_of_nested_shots_stays_within_the_budget() {
        // a hostile file: shot A shows B on 64 layers, B shows C on 64 layers, C shows D on 64,
        // each at another start, so a picture would need 64³ nested frames without a budget
        let mut p = Project::new("A", 16, 16, 24, 64).unwrap();
        let (b, c, d) = (p.add_shot("B", 64, None).unwrap(), p.add_shot("C", 64, None).unwrap(), p.add_shot("D", 64, None).unwrap());
        let fan = |p: &mut Project, to: ShotId| {
            while p.layers.len() < 64 {
                p.add_layer("x", 0).unwrap();
            }
            for (i, l) in p.layers.iter_mut().enumerate() {
                l.sequence = Some(Sequence { shot: to, start: i as u32 % 3, looped: true });
            }
        };
        for (from, to) in [(c, d), (b, c)] {
            p.switch_shot(from).unwrap();
            fan(&mut p, to);
        }
        p.switch_shot(ShotId(0)).unwrap();
        fan(&mut p, b);
        let started = std::time::Instant::now();
        let img = render_frame(&p, 5, RenderOptions::default());
        assert_eq!(img.width, 16);
        assert!(nested_renders() <= MAX_NESTED_RENDERS + 1, "{}", nested_renders());
        assert!(started.elapsed().as_secs() < 30, "bounded work");
    }

    #[test]
    fn the_same_nested_frame_is_made_once_per_picture() {
        let mut p = Project::new("A", 16, 16, 24, 8).unwrap();
        let b = p.add_shot("B", 8, None).unwrap();
        for _ in 0..9 {
            p.add_layer("x", 0).unwrap();
        }
        for l in &mut p.layers {
            l.sequence = Some(Sequence { shot: b, start: 0, looped: false });
        }
        render_frame(&p, 3, RenderOptions::default());
        assert_eq!(nested_renders(), 1, "ten layers showing the same frame of B: made once");
    }

    #[test]
    fn removing_a_shot_clears_the_layers_that_showed_it() {
        let mut p = Project::new("A", 16, 16, 24, 8).unwrap();
        let b = p.add_shot("B", 8, None).unwrap();
        let c = p.add_shot("C", 8, None).unwrap();
        p.layers[0].sequence = Some(Sequence { shot: b, start: 0, looped: false });
        p.switch_shot(c).unwrap();
        p.layers[0].sequence = Some(Sequence { shot: b, start: 0, looped: false });
        p.remove_shot(b).unwrap();
        assert_eq!(p.layers[0].sequence, None, "in the edited shot");
        assert_eq!(p.shot(ShotId(0)).map(|s| s.layers[0].sequence), Some(None), "and in the waiting ones");
    }

    #[test]
    fn a_nested_shot_longer_than_its_parent_shows_its_first_frames() {
        assert_eq!(nested_frame(&Sequence { shot: ShotId(1), start: 2, looped: false }, 100, 9), Some(7));
        assert_eq!(nested_frame(&Sequence { shot: ShotId(1), start: 2, looped: true }, 100, 1), None, "off before its start");
    }
}
