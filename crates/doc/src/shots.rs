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
