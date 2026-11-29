//! The object API: the shot, its layers and pegs as Rhai objects with properties and methods.
//!
//! An object is a handle, not a copy. `let ink = shot().layer(1);` keeps the layer's stable id,
//! so `ink.name` reads the layer as it is now, after any command, and still finds it after
//! layers were moved. Setting a property applies the matching engine command
//! (`ink.name = "Line"` is `rename_layer`), so it is undone with the rest of the run and refused
//! exactly as the command would be. A handle whose layer or peg was deleted is an error when it
//! is used, never a crash.

use rhai::{Array, Dynamic, Engine as Rhai, Map};
use tooncraft_doc::{Layer, LayerId, Peg, PegId, Project};
use tooncraft_engine::Command;

use crate::{Context, Fail, Shared, apply};

/// The objects and their members, for the editor's help and the docs.
pub const OBJECTS: &[(&str, &str)] = &[
    ("shot()", "The shot as an object; shot().layers is every layer, bottom first"),
    ("Shot.name, .width, .height", "Read only"),
    ("Shot.fps, .length", "Read and set (set_fps, set_length)"),
    ("Shot.frame, .layer", "Where the user is: the current frame (from 0) and layer; setting them moves the user when the run finishes"),
    ("Shot.layers, .pegs, .folders", "Arrays of Layer and Peg objects, and folder names"),
    ("Shot.layer(i), .layer_named(name)", "One layer, by index from the bottom or by name (() when no layer has that name)"),
    ("Shot.peg_named(name)", "One peg, or ()"),
    ("Shot.add_layer(name)", "A new layer on top; returns it"),
    ("Shot.add_peg(name)", "A new peg; returns it"),
    ("Shot.note(frame), .set_note(frame, text)", "A frame's note (() for none); an empty text removes it"),
    ("Layer.index, .id, .folder, .peg, .vector", "Read only (folder and peg are () when the layer has none)"),
    ("Layer.name, .visible, .locked, .opacity, .blend, .depth", "Read and set; blend is a name such as \"multiply\""),
    ("Layer.drawing_at(frame)", "The drawing id exposed on a frame, or ()"),
    ("Layer.exposures()", "Every exposure as #{frame, length, drawing}"),
    ("Layer.new_drawing(frame), .clear(frame)", "A new blank drawing on a frame; blank a cell"),
    ("Layer.expose(frame, length)", "Hold the drawing on a frame exactly that long"),
    ("Layer.hang_from(peg)", "Hang the layer from a Peg, or from nothing with ()"),
    ("Layer.move_to(index), .delete()", "Reorder or delete the layer"),
    ("Peg.id, .name, .parent, .keys", "name can be set; parent is a Peg or (); keys is the number of keys"),
    ("Peg.at(frame)", "The peg's own value on a frame: #{x, y, angle, scale_x, scale_y, skew}"),
    ("Peg.set_key(frame, values)", "Key the peg on a frame from a map with any of x, y, angle, scale_x, scale_y, skew"),
    ("go_to(frame), select_layer(i)", "Move the user when the run finishes, as setting Shot.frame and Shot.layer does"),
    ("current_frame(), current_layer()", "Where the user is, as numbers"),
];

/// A layer, by its stable id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LayerRef(LayerId);

/// A peg, by its id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PegRef(PegId);

/// The shot (there is one per run).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ShotRef;

fn to_i64(n: impl TryInto<i64>) -> i64 {
    n.try_into().unwrap_or(i64::MAX)
}

fn frame_of(f: i64) -> Result<u32, Fail> {
    u32::try_from(f).map_err(|_| format!("no frame {f}").into())
}

fn index_of(i: i64) -> Result<usize, Fail> {
    usize::try_from(i).map_err(|_| format!("no layer {i}").into())
}

/// A finite `f32` from a script number (ints too); NaN and infinities are refused.
fn number(v: &Dynamic, what: &str) -> Result<f32, Fail> {
    let n = if let Ok(f) = v.as_float() {
        f
    } else if let Ok(i) = v.as_int() {
        i as f64
    } else {
        return Err(format!("{what} must be a number").into());
    };
    if n.is_finite() && n.abs() <= f64::from(f32::MAX) { Ok(n as f32) } else { Err(format!("{what} must be a finite number").into()) }
}

/// The layer's index now, or an error when it is gone.
fn index(s: &Shared, l: LayerRef) -> Result<usize, Fail> {
    s.borrow().engine.project.layer_index(l.0).ok_or_else(|| "that layer was deleted".into())
}

fn with_layer<T>(s: &Shared, l: LayerRef, f: impl FnOnce(&Project, &Layer) -> T) -> Result<T, Fail> {
    let st = s.borrow();
    let p = &st.engine.project;
    let layer = p.layer_index(l.0).and_then(|i| p.layers.get(i)).ok_or("that layer was deleted")?;
    Ok(f(p, layer))
}

fn layer_at(s: &Shared, i: usize) -> Result<LayerRef, Fail> {
    s.borrow().engine.project.layers.get(i).map(|l| LayerRef(l.id)).ok_or_else(|| format!("no layer {i}").into())
}

fn with_peg<T>(s: &Shared, g: PegRef, f: impl FnOnce(&Peg) -> T) -> Result<T, Fail> {
    let st = s.borrow();
    st.engine.project.peg(g.0).map(f).ok_or_else(|| "that peg was deleted".into())
}

fn or_unit<T: Clone + Send + Sync + 'static>(v: Option<T>) -> Dynamic {
    v.map_or(Dynamic::UNIT, Dynamic::from)
}

pub(crate) fn register(e: &mut Rhai, state: &Shared) {
    e.register_type_with_name::<ShotRef>("Shot");
    e.register_type_with_name::<LayerRef>("Layer");
    e.register_type_with_name::<PegRef>("Peg");
    shot(e, state);
    layer(e, state);
    peg(e, state);
}

fn shot(e: &mut Rhai, state: &Shared) {
    e.register_fn("shot", || ShotRef);
    // 0.2.0's `shot()` was a map: `shot()["layers"]` and the other keys still read as they did
    // there (`layers` is the count); `shot().layers` is the array of layer objects
    let s = state.clone();
    e.register_indexer_get(move |_: &mut ShotRef, key: &str| -> Result<Dynamic, Fail> {
        let st = s.borrow();
        let p = &st.engine.project;
        Ok(match key {
            "name" => p.name.clone().into(),
            "width" => to_i64(p.width()).into(),
            "height" => to_i64(p.height()).into(),
            "fps" => to_i64(p.fps()).into(),
            "length" => to_i64(p.length()).into(),
            "layers" => to_i64(p.layers.len()).into(),
            other => return Err(format!("the shot has no \"{other}\"").into()),
        })
    });
    e.register_fn("to_string", |_: &mut ShotRef| "Shot".to_string());
    let s = state.clone();
    e.register_get("name", move |_: &mut ShotRef| s.borrow().engine.project.name.clone());
    let s = state.clone();
    e.register_get("width", move |_: &mut ShotRef| to_i64(s.borrow().engine.project.width()));
    let s = state.clone();
    e.register_get("height", move |_: &mut ShotRef| to_i64(s.borrow().engine.project.height()));
    let (s, t) = (state.clone(), state.clone());
    e.register_get("fps", move |_: &mut ShotRef| to_i64(s.borrow().engine.project.fps()));
    e.register_set("fps", move |_: &mut ShotRef, fps: i64| -> Result<(), Fail> {
        let fps = u32::try_from(fps).map_err(|_| format!("{fps} is not a frame rate"))?;
        apply(&t, Command::SetFps { fps })
    });
    let (s, t) = (state.clone(), state.clone());
    e.register_get("length", move |_: &mut ShotRef| to_i64(s.borrow().engine.project.length()));
    e.register_set("length", move |_: &mut ShotRef, frames: i64| -> Result<(), Fail> { apply(&t, Command::SetLength { frames: frame_of(frames)? }) });
    let (s, t) = (state.clone(), state.clone());
    e.register_get("frame", move |_: &mut ShotRef| to_i64(s.borrow().here.frame));
    e.register_set("frame", move |_: &mut ShotRef, f: i64| -> Result<(), Fail> { go_to(&t, f) });
    let (s, t) = (state.clone(), state.clone());
    e.register_get("layer", move |_: &mut ShotRef| -> Result<LayerRef, Fail> {
        let i = s.borrow().here.layer;
        layer_at(&s, i)
    });
    e.register_set("layer", move |_: &mut ShotRef, l: LayerRef| -> Result<(), Fail> {
        let i = index(&t, l)?;
        select(&t, i);
        Ok(())
    });
    let s = state.clone();
    e.register_get("layers", move |_: &mut ShotRef| -> Array { s.borrow().engine.project.layers.iter().map(|l| Dynamic::from(LayerRef(l.id))).collect() });
    let s = state.clone();
    e.register_get("pegs", move |_: &mut ShotRef| -> Array { s.borrow().engine.project.pegs.iter().map(|p| Dynamic::from(PegRef(p.id))).collect() });
    let s = state.clone();
    e.register_get("folders", move |_: &mut ShotRef| -> Array { s.borrow().engine.project.folders.iter().map(|f| Dynamic::from(f.name.clone())).collect() });
    let s = state.clone();
    e.register_fn("layer", move |_: &mut ShotRef, i: i64| layer_at(&s, index_of(i)?));
    let s = state.clone();
    e.register_fn("layer_named", move |_: &mut ShotRef, name: &str| -> Dynamic {
        or_unit(s.borrow().engine.project.layers.iter().find(|l| l.name == name).map(|l| LayerRef(l.id)))
    });
    let s = state.clone();
    e.register_fn("peg_named", move |_: &mut ShotRef, name: &str| -> Dynamic {
        or_unit(s.borrow().engine.project.pegs.iter().find(|p| p.name == name).map(|p| PegRef(p.id)))
    });
    let s = state.clone();
    e.register_fn("add_layer", move |_: &mut ShotRef, name: &str| -> Result<LayerRef, Fail> {
        apply(&s, Command::AddLayer { name: name.to_string(), index: None })?;
        // without an index the layer goes on top
        s.borrow().engine.project.layers.last().map(|l| LayerRef(l.id)).ok_or_else(|| "the layer was not added".into())
    });
    let s = state.clone();
    e.register_fn("add_peg", move |_: &mut ShotRef, name: &str| -> Result<PegRef, Fail> {
        apply(&s, Command::AddPeg { name: name.to_string(), parent: None })?;
        // a new peg is added last
        s.borrow().engine.project.pegs.last().map(|p| PegRef(p.id)).ok_or_else(|| "the peg was not added".into())
    });
    let s = state.clone();
    e.register_fn("note", move |_: &mut ShotRef, f: i64| -> Dynamic {
        let st = s.borrow();
        or_unit(u32::try_from(f).ok().and_then(|f| st.engine.project.markers.get(&f)).cloned())
    });
    let s = state.clone();
    e.register_fn("set_note", move |_: &mut ShotRef, f: i64, text: &str| -> Result<(), Fail> {
        let frame = frame_of(f)?;
        if text.is_empty() { apply(&s, Command::RemoveMarker { frame }) } else { apply(&s, Command::SetMarker { frame, text: text.to_string() }) }
    });
    // the same moves as plain functions, for scripts written without objects
    let s = state.clone();
    e.register_fn("go_to", move |f: i64| go_to(&s, f));
    let s = state.clone();
    e.register_fn("select_layer", move |i: i64| -> Result<(), Fail> {
        let i = index_of(i)?;
        layer_at(&s, i)?;
        select(&s, i);
        Ok(())
    });
    let s = state.clone();
    e.register_fn("current_frame", move || to_i64(s.borrow().here.frame));
    let s = state.clone();
    e.register_fn("current_layer", move || to_i64(s.borrow().here.layer));
}

fn go_to(s: &Shared, f: i64) -> Result<(), Fail> {
    let frame = frame_of(f)?;
    let mut st = s.borrow_mut();
    if frame >= st.engine.project.length() {
        return Err(format!("frame {f} is past the end of the shot").into());
    }
    st.here.frame = frame;
    st.moved = true;
    Ok(())
}

fn select(s: &Shared, layer: usize) {
    let mut st = s.borrow_mut();
    st.here = Context { layer, ..st.here };
    st.moved = true;
}

fn layer(e: &mut Rhai, state: &Shared) {
    let s = state.clone();
    e.register_fn("to_string", move |l: &mut LayerRef| with_layer(&s, *l, |_, l| format!("Layer \"{}\"", l.name)).unwrap_or_else(|_| "Layer (deleted)".into()));
    e.register_fn("==", |a: LayerRef, b: LayerRef| a == b);
    e.register_fn("!=", |a: LayerRef, b: LayerRef| a != b);
    let s = state.clone();
    e.register_get("index", move |l: &mut LayerRef| index(&s, *l).map(to_i64));
    e.register_get("id", |l: &mut LayerRef| to_i64(l.0.0));
    let s = state.clone();
    e.register_get("folder", move |l: &mut LayerRef| with_layer(&s, *l, |_, l| or_unit(l.folder.clone())));
    let s = state.clone();
    e.register_get("peg", move |l: &mut LayerRef| with_layer(&s, *l, |_, l| or_unit(l.peg.map(PegRef))));
    let s = state.clone();
    e.register_get("vector", move |l: &mut LayerRef| with_layer(&s, *l, |_, l| l.vector));

    let (s, t) = (state.clone(), state.clone());
    e.register_get("name", move |l: &mut LayerRef| with_layer(&s, *l, |_, l| l.name.clone()));
    e.register_set("name", move |l: &mut LayerRef, name: String| -> Result<(), Fail> {
        apply(&t, Command::RenameLayer { layer: index(&t, *l)?, name: name.to_string() })
    });
    let (s, t) = (state.clone(), state.clone());
    e.register_get("visible", move |l: &mut LayerRef| with_layer(&s, *l, |_, l| l.visible));
    e.register_set("visible", move |l: &mut LayerRef, v: bool| -> Result<(), Fail> {
        apply(&t, Command::SetLayer { layer: index(&t, *l)?, visible: Some(v), locked: None, opacity: None })
    });
    let (s, t) = (state.clone(), state.clone());
    e.register_get("locked", move |l: &mut LayerRef| with_layer(&s, *l, |_, l| l.locked));
    e.register_set("locked", move |l: &mut LayerRef, v: bool| -> Result<(), Fail> {
        apply(&t, Command::SetLayer { layer: index(&t, *l)?, visible: None, locked: Some(v), opacity: None })
    });
    let (s, t) = (state.clone(), state.clone());
    e.register_get("opacity", move |l: &mut LayerRef| with_layer(&s, *l, |_, l| f64::from(l.opacity)));
    e.register_set("opacity", move |l: &mut LayerRef, v: Dynamic| -> Result<(), Fail> {
        let o = number(&v, "opacity")?;
        if !(0.0..=1.0).contains(&o) {
            return Err("opacity goes from 0 to 1".into());
        }
        apply(&t, Command::SetLayer { layer: index(&t, *l)?, visible: None, locked: None, opacity: Some(o) })
    });
    let (s, t) = (state.clone(), state.clone());
    e.register_get("blend", move |l: &mut LayerRef| {
        with_layer(&s, *l, |_, l| serde_json::to_value(l.blend).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default())
    });
    e.register_set("blend", move |l: &mut LayerRef, name: String| -> Result<(), Fail> {
        let blend = serde_json::from_value(serde_json::Value::String(name.clone())).map_err(|_| format!("no blend mode \"{name}\""))?;
        apply(&t, Command::SetLayerBlend { layer: index(&t, *l)?, blend })
    });
    let (s, t) = (state.clone(), state.clone());
    e.register_get("depth", move |l: &mut LayerRef| with_layer(&s, *l, |_, l| f64::from(l.depth)));
    e.register_set("depth", move |l: &mut LayerRef, v: Dynamic| -> Result<(), Fail> {
        apply(&t, Command::SetLayerDepth { layer: index(&t, *l)?, depth: number(&v, "depth")? })
    });

    let s = state.clone();
    e.register_fn("drawing_at", move |l: &mut LayerRef, f: i64| -> Result<Dynamic, Fail> {
        let frame = frame_of(f)?;
        with_layer(&s, *l, |_, l| or_unit(l.drawing_at(frame).map(|d| to_i64(d.0))))
    });
    let s = state.clone();
    e.register_fn("exposures", move |l: &mut LayerRef| -> Result<Array, Fail> {
        with_layer(&s, *l, |p, l| {
            let mut out = Array::new();
            let mut f = 0;
            while f < p.length() {
                match l.exposure_range(f) {
                    Some((start, end)) if start == f && l.drawing_at(f).is_some() => {
                        let mut m = Map::new();
                        m.insert("frame".into(), to_i64(start).into());
                        m.insert("length".into(), to_i64(end - start).into());
                        m.insert("drawing".into(), or_unit(l.drawing_at(start).map(|d| to_i64(d.0))));
                        out.push(Dynamic::from_map(m));
                        f = end.max(f + 1);
                    }
                    _ => f += 1,
                }
            }
            out
        })
    });
    let s = state.clone();
    e.register_fn("new_drawing", move |l: &mut LayerRef, f: i64| -> Result<(), Fail> {
        apply(&s, Command::NewDrawing { layer: index(&s, *l)?, frame: frame_of(f)? })
    });
    let s = state.clone();
    e.register_fn("clear", move |l: &mut LayerRef, f: i64| -> Result<(), Fail> {
        apply(&s, Command::ClearCell { layer: index(&s, *l)?, frame: frame_of(f)? })
    });
    let s = state.clone();
    e.register_fn("expose", move |l: &mut LayerRef, f: i64, n: i64| -> Result<(), Fail> {
        apply(&s, Command::SetExposure { layer: index(&s, *l)?, frame: frame_of(f)?, length: frame_of(n)? })
    });
    let s = state.clone();
    e.register_fn("hang_from", move |l: &mut LayerRef, g: PegRef| -> Result<(), Fail> {
        apply(&s, Command::SetLayerPeg { layer: index(&s, *l)?, peg: Some(g.0) })
    });
    let s = state.clone();
    e.register_fn("hang_from", move |l: &mut LayerRef, _: ()| -> Result<(), Fail> { apply(&s, Command::SetLayerPeg { layer: index(&s, *l)?, peg: None }) });
    let s = state.clone();
    e.register_fn("move_to", move |l: &mut LayerRef, to: i64| -> Result<(), Fail> {
        apply(&s, Command::MoveLayer { from: index(&s, *l)?, to: index_of(to)? })
    });
    let s = state.clone();
    e.register_fn("delete", move |l: &mut LayerRef| -> Result<(), Fail> { apply(&s, Command::DeleteLayer { layer: index(&s, *l)? }) });
}

fn peg(e: &mut Rhai, state: &Shared) {
    let s = state.clone();
    e.register_fn("to_string", move |g: &mut PegRef| with_peg(&s, *g, |p| format!("Peg \"{}\"", p.name)).unwrap_or_else(|_| "Peg (deleted)".into()));
    e.register_fn("==", |a: PegRef, b: PegRef| a == b);
    e.register_fn("!=", |a: PegRef, b: PegRef| a != b);
    e.register_get("id", |g: &mut PegRef| to_i64(g.0.0));
    let (s, t) = (state.clone(), state.clone());
    e.register_get("name", move |g: &mut PegRef| with_peg(&s, *g, |p| p.name.clone()));
    e.register_set("name", move |g: &mut PegRef, name: String| -> Result<(), Fail> { apply(&t, Command::RenamePeg { peg: g.0, name: name.to_string() }) });
    let s = state.clone();
    e.register_get("parent", move |g: &mut PegRef| with_peg(&s, *g, |p| or_unit(p.parent.map(PegRef))));
    let s = state.clone();
    e.register_get("keys", move |g: &mut PegRef| with_peg(&s, *g, |p| to_i64(p.keys.len())));
    let s = state.clone();
    e.register_fn("at", move |g: &mut PegRef, f: i64| -> Result<Map, Fail> {
        let frame = frame_of(f)?;
        with_peg(&s, *g, |p| {
            let k = p.at(frame);
            let mut m = Map::new();
            for (name, v) in [("x", k.x), ("y", k.y), ("angle", k.angle), ("scale_x", k.scale_x), ("scale_y", k.scale_y), ("skew", k.skew)] {
                m.insert(name.into(), f64::from(v).into());
            }
            m
        })
    });
    let s = state.clone();
    e.register_fn("set_key", move |g: &mut PegRef, f: i64, values: Map| -> Result<(), Fail> {
        let frame = frame_of(f)?;
        // start from the peg's value there, so a key names only what changes
        let mut k = with_peg(&s, *g, |p| p.at(frame))?;
        for (name, v) in &values {
            let n = number(v, name)?;
            match name.as_str() {
                "x" => k.x = n,
                "y" => k.y = n,
                "angle" => k.angle = n,
                "scale_x" => k.scale_x = n,
                "scale_y" => k.scale_y = n,
                "skew" => k.skew = n,
                other => return Err(format!("a peg key has no \"{other}\"").into()),
            }
        }
        apply(&s, Command::SetPegKey { peg: g.0, frame, x: k.x, y: k.y, angle: k.angle, scale_x: k.scale_x, scale_y: k.scale_y, skew: k.skew, ease: k.ease })
    });
}
