//! Camera capture: a picture taken by the app (stop motion, pencil tests) placed on a layer as a
//! new drawing at a frame, held for `hold` frames, the shot lengthened when it runs past the end.
//! The picture comes as a file, so every capture also stays on disk as the original.

use tooncraft_doc::{Cell, DocError};
use tooncraft_raster::Surface;

use crate::import::Placement;
use crate::undo::{Entry, Part};
use crate::{Engine, EngineError, Result};

/// Place the picture in `path` on `layer` (or on a new layer named `new_layer`, added on top) at
/// `frame`, scaled to fit the canvas, held for `hold` frames (1 … 64). One undo step; the
/// picture is read before anything changes, and a later failure puts everything back.
pub(crate) fn place_capture(e: &mut Engine, layer: usize, frame: u32, path: &str, hold: u32, new_layer: Option<&str>) -> Result<()> {
    if new_layer.is_none() {
        e.check_unlocked(layer)?;
        e.project.layer(layer)?;
    }
    let hold = hold.clamp(1, 64);
    let end = frame.checked_add(hold).ok_or(DocError::NoFrame(frame))?;
    if end > tooncraft_doc::MAX_FRAMES {
        return Err(DocError::NoFrame(frame).into());
    }
    let (w, h) = (e.project.width(), e.project.height());
    let img = crate::import::decode(path, w.max(h), false, &e.project.colour.working, e.project.is_deep())
        .map_err(|reason| EngineError::Import(format!("{path}: {reason}")))?;
    let mut s = Surface::new(w, h)?;
    s.load_image(&crate::import::place(&img, w, h, Placement::Fit))?;
    let (length, layers) = (e.project.length(), e.project.layers.clone());
    let mut added = None;
    let r = (|| -> Result<tooncraft_doc::DrawingId> {
        let layer = match new_layer {
            Some(name) => e.project.add_layer(name, e.project.layers.len())?,
            None => layer,
        };
        let id = e.project.add_drawing(Some(s))?;
        added = Some(id);
        if end > e.project.length() {
            e.project.set_length(end)?;
        }
        let l = e.project.layer_mut(layer)?;
        for (k, f) in (frame..end).enumerate() {
            if let Some(c) = l.cells.get_mut(f as usize) {
                *c = if k == 0 { Cell::Key(id) } else { Cell::Hold };
            }
        }
        Ok(id)
    })();
    match r {
        Ok(id) => {
            e.push(Entry { label: "Capture frame".into(), parts: vec![Part::Drawing { id, surface: None }, Part::Length { length, layers }] });
            Ok(())
        }
        Err(err) => {
            // put the shot back as it was
            if let Some(id) = added {
                e.project.swap_drawing(id, None);
            }
            if e.project.length() != length {
                let _ = e.project.set_length(length);
            }
            e.project.layers = layers;
            Err(err)
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Command, Engine};
    use tooncraft_doc::{Cell, Project};

    #[test]
    fn captures_go_on_the_layer_held_and_grow_the_shot_one_undo_step_each() {
        let (dir, _gone) = crate::tests::scratch_dir("capture");
        let file = dir.join("shot.png");
        let img = tooncraft_raster::RgbaImage::filled(64, 48, [200, 100, 50, 255]);
        std::fs::write(&file, tooncraft_format::encode_png(&img).unwrap()).unwrap();
        let path = file.display().to_string();
        let mut e = Engine::new(Project::new("Stop", 64, 48, 12, 2).unwrap());
        e.apply(Command::PlaceCapture { layer: 0, frame: 0, path: path.clone(), hold: 2, new_layer: None }).unwrap();
        e.apply(Command::PlaceCapture { layer: 0, frame: 2, path: path.clone(), hold: 2, new_layer: None }).unwrap();
        assert_eq!(e.project.length(), 4, "the shot grew");
        let cells = &e.project.layers[0].cells;
        assert!(matches!(cells[0], Cell::Key(_)) && cells[1] == Cell::Hold && matches!(cells[2], Cell::Key(_)) && cells[3] == Cell::Hold);
        let d = e.project.drawing_at(0, 2).unwrap();
        assert_eq!(tooncraft_raster::unpremultiply(e.project.drawing(d).unwrap().pixel(10, 10)), [200, 100, 50, 255]);
        assert_eq!(e.undo_label(), Some("Capture frame"));
        e.undo().unwrap();
        assert_eq!(e.project.length(), 2);
        assert!(e.project.drawing_at(0, 2).is_none());
        // a missing file, a locked layer or a frame past the limit change nothing
        assert!(e.apply(Command::PlaceCapture { layer: 0, frame: 0, path: dir.join("none.png").display().to_string(), hold: 1, new_layer: None }).is_err());
        assert!(e.apply(Command::PlaceCapture { layer: 7, frame: 0, path: path.clone(), hold: 1, new_layer: None }).is_err());
        assert!(e.apply(Command::PlaceCapture { layer: 0, frame: u32::MAX, path: path.clone(), hold: 1, new_layer: None }).is_err());
        assert_eq!(e.project.length(), 2);
        // a locked layer: a new "Capture" layer and the picture in one undo step
        e.apply(Command::SetLayer { layer: 0, visible: None, locked: Some(true), opacity: None }).unwrap();
        assert!(e.apply(Command::PlaceCapture { layer: 0, frame: 0, path: path.clone(), hold: 1, new_layer: None }).is_err());
        let layers = e.project.layers.len();
        let undo = e.undo_len();
        e.apply(Command::PlaceCapture { layer: 0, frame: 1, path: path.clone(), hold: 1, new_layer: Some("Capture".into()) }).unwrap();
        assert_eq!(e.project.layers.len(), layers + 1);
        assert!(e.project.drawing_at(layers, 1).is_some());
        assert_eq!(e.undo_len(), undo + 1, "one undo step");
        e.undo().unwrap();
        assert_eq!(e.project.layers.len(), layers);
        // a picture that cannot be read leaves no layer behind
        let bad = dir.join("bad.png");
        std::fs::write(&bad, b"not a picture").unwrap();
        let bad = bad.display().to_string();
        assert!(e.apply(Command::PlaceCapture { layer: 0, frame: 1, path: bad, hold: 1, new_layer: Some("Capture".into()) }).is_err());
        assert_eq!(e.project.layers.len(), layers);
        assert_eq!(e.undo_len(), undo);
    }
}
