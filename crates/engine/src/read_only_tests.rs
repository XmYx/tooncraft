//! A read-only engine (a shot someone else has checked out) refuses every change.

use crate::{Command, Engine, EngineError};
use tooncraft_doc::Project;

#[test]
fn a_read_only_shot_refuses_commands_strokes_undo_and_redo() {
    let mut e = Engine::new(Project::new("Locked", 32, 32, 12, 4).unwrap());
    e.apply(Command::NewDrawing { layer: 0, frame: 0 }).unwrap();
    let before = e.project.clone();
    e.set_read_only(Some("checked out by Ann".into()));
    assert!(matches!(e.apply(Command::NewDrawing { layer: 0, frame: 1 }), Err(EngineError::ReadOnly(_))));
    assert!(matches!(e.begin_stroke(0, 0, Default::default()), Err(EngineError::ReadOnly(_))));
    assert!(matches!(e.undo(), Err(EngineError::ReadOnly(_))));
    assert!(matches!(e.redo(), Err(EngineError::ReadOnly(_))));
    assert!(e.project == before, "nothing changed");
    e.set_read_only(None);
    e.apply(Command::NewDrawing { layer: 0, frame: 1 }).unwrap();
}
