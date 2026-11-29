//! Scene export for compositing apps: every visible layer as its own PNG sequence (see
//! [`crate::layer_sequences`]), the sound clips as files, and `scene.json`, which says how they go
//! together: the frame rate and size, the layer order with each layer's blend mode and depth, the
//! timing (which drawing each layer shows from which frame, and for how long), the camera on every
//! frame and the 2D transform that films each layer through it, the sound clips' start frames and
//! the frame markers.
//!
//! ```text
//! <dir>/scene.json
//! <dir>/<Layer>/<Layer>_0001.png
//! <dir>/sound/<n>-<clip name>
//! ```
//!
//! The layer pictures are in canvas space: pegs, effects and the layer's opacity are baked in, the
//! camera is not. A compositing app places each layer through its per-frame `transforms` (the
//! matrix maps canvas pixels to output pixels; `x`, `y`, `scale` and `rotation` are the same map as
//! the output position of the canvas centre, a uniform scale and a rotation in degrees,
//! clockwise on screen) and gets the picture ToonCraft's camera films. Frame numbers in the file
//! are 1-based, as the exposure sheet shows them. The format is described in
//! `docs/scene-export.md`.

use std::path::{Path, PathBuf};

use serde::Serialize;
use tooncraft_doc::Project;

use crate::common::{check_range, create_dir, track_names, write_file};
use crate::{Result, safe_file_name};

pub const FORMAT: &str = "tooncraft-scene";
pub const VERSION: u32 = 1;

#[derive(Serialize)]
struct Scene {
    format: &'static str,
    version: u32,
    name: String,
    width: u32,
    height: u32,
    fps: u32,
    /// The first exported frame (1-based).
    start: u32,
    frames: u32,
    /// Bottom first.
    layers: Vec<SceneLayer>,
    /// The camera on every exported frame; empty when no camera moves.
    camera: Vec<CameraFrame>,
    sounds: Vec<SoundClip>,
    markers: Vec<Marker>,
}

#[derive(Serialize)]
struct SceneLayer {
    name: String,
    /// The folder of its pictures, relative to `scene.json`.
    folder: String,
    /// The picture of frame N: `#` digits stand for the zero-padded frame number.
    pattern: String,
    blend: tooncraft_doc::BlendMode,
    /// Its distance behind the drawing plane (multiplane camera).
    depth: f32,
    /// The layer's opacity is baked into its pictures.
    opacity_baked: bool,
    exposures: Vec<ExposureOut>,
    /// Canvas pixels to output pixels on every exported frame (missing when the camera rests).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    transforms: Vec<Transform>,
}

#[derive(Serialize)]
struct ExposureOut {
    frame: u32,
    length: u32,
    /// The drawing's name, or `D<id>` when it has none.
    drawing: String,
}

#[derive(Serialize)]
struct Transform {
    frame: u32,
    /// `[a, b, c, d, tx, ty]`: output = (a·x + b·y + tx, c·x + d·y + ty).
    matrix: [f32; 6],
    x: f32,
    y: f32,
    scale: f32,
    rotation: f32,
    /// The layer is behind the camera on this frame (not filmed).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    hidden: bool,
}

#[derive(Serialize)]
struct CameraFrame {
    frame: u32,
    /// The camera filming this frame (the main camera or one of the shot's others).
    camera: String,
    /// The canvas point at the centre of the picture.
    x: f32,
    y: f32,
    zoom: f32,
    /// Degrees.
    angle: f32,
}

#[derive(Serialize)]
struct SoundClip {
    file: String,
    /// The shot frame (1-based) the clip starts on; it may be before the first frame.
    start_frame: i64,
    track: u32,
    trim_start: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    length: Option<f64>,
    volume: f32,
    muted: bool,
}

#[derive(Serialize)]
struct Marker {
    frame: u32,
    text: String,
}

/// A similarity map split into the output position of the canvas centre, a scale and a
/// rotation (degrees).
fn split(m: &tooncraft_doc::Affine, w: u32, h: u32) -> (f32, f32, f32, f32) {
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let x = m.a * cx + m.b * cy + m.tx;
    let y = m.c * cx + m.d * cy + m.ty;
    let scale = m.a.hypot(m.c);
    let rotation = m.c.atan2(m.a).to_degrees();
    (x, y, scale, rotation)
}

/// Write the scene of frames `start..end`. `progress` is called after each frame's pictures with
/// the frame number. Returns every file written, `scene.json` last.
pub fn export(p: &Project, dir: &Path, start: u32, end: u32, progress: impl FnMut(u32)) -> Result<Vec<PathBuf>> {
    check_range(p, start, end)?;
    let mut files = crate::layer_sequences::export(p, dir, start, end, progress)?;
    let (w, h) = (p.width(), p.height());
    let digits = (end.ilog10() + 1).max(4) as usize;
    let names = track_names(&p.layers);
    let moving = (start..end).any(|f| p.camera_at(f).active());
    let mut layers = Vec::new();
    for (i, layer) in p.layers.iter().enumerate() {
        if !layer.visible {
            continue;
        }
        let folder = safe_file_name(names.get(i).map_or(layer.name.as_str(), String::as_str));
        let exposures = layer
            .exposures(start, end - 1)
            .into_iter()
            .map(|e| ExposureOut {
                frame: e.start + 1,
                length: e.len,
                drawing: p.drawing_names.get(&e.drawing).cloned().unwrap_or_else(|| format!("D{}", e.drawing.0)),
            })
            .collect();
        let mut transforms = Vec::new();
        if moving {
            for f in start..end {
                let m = p.camera_at(f).layer_map(f, w, h, layer.depth);
                let shown = m.unwrap_or(tooncraft_doc::Affine { a: 1.0, b: 0.0, c: 0.0, d: 1.0, tx: 0.0, ty: 0.0 });
                let (x, y, scale, rotation) = split(&shown, w, h);
                transforms.push(Transform {
                    frame: f + 1,
                    matrix: [shown.a, shown.b, shown.c, shown.d, shown.tx, shown.ty],
                    x,
                    y,
                    scale,
                    rotation,
                    hidden: m.is_none(),
                });
            }
        }
        layers.push(SceneLayer {
            pattern: format!("{folder}/{folder}_{}.png", "#".repeat(digits)),
            name: layer.name.clone(),
            folder,
            blend: layer.blend,
            depth: layer.depth,
            opacity_baked: true,
            exposures,
            transforms,
        });
    }
    let camera = if moving {
        (start..end)
            .map(|f| {
                let index = p.camera_index_at(f);
                let k = p.camera_at(f).shot(f, w, h);
                CameraFrame { frame: f + 1, camera: p.camera_name(index, "Camera").to_string(), x: k.x, y: k.y, zoom: k.zoom, angle: k.angle }
            })
            .collect()
    } else {
        Vec::new()
    };
    let mut sounds = Vec::new();
    if !p.sounds.is_empty() {
        let sound_dir = dir.join("sound");
        create_dir(&sound_dir)?;
        let mut written: Vec<(usize, String)> = Vec::new();
        for (n, s) in p.sounds.iter().enumerate() {
            let key = std::sync::Arc::as_ptr(&s.bytes) as usize;
            // clips cut from one file share it
            let file = match written.iter().find(|(k, _)| *k == key) {
                Some((_, f)) => f.clone(),
                None => {
                    let f = format!("sound/{}-{}", n + 1, safe_file_name(&s.name));
                    let path = dir.join(&f);
                    write_file(&path, &s.bytes)?;
                    files.push(path);
                    written.push((key, f.clone()));
                    f
                }
            };
            sounds.push(SoundClip {
                file,
                start_frame: s.offset as i64 + 1,
                track: s.track,
                trim_start: s.trim_start,
                length: s.length,
                volume: s.volume,
                muted: s.muted,
            });
        }
    }
    let markers = p.markers.range(start..end).map(|(f, t)| Marker { frame: f + 1, text: t.clone() }).collect();
    let scene = Scene {
        format: FORMAT,
        version: VERSION,
        name: p.name.clone(),
        width: w,
        height: h,
        fps: p.fps(),
        start: start + 1,
        frames: end - start,
        layers,
        camera,
        sounds,
        markers,
    };
    let json = serde_json::to_vec_pretty(&scene).map_err(|e| crate::InteropError::Encode(e.to_string()))?;
    let path = dir.join("scene.json");
    write_file(&path, &json)?;
    files.push(path);
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{shot, temp_dir};

    fn read(dir: &Path) -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(dir.join("scene.json")).unwrap()).unwrap()
    }

    #[test]
    fn writes_layers_timing_and_no_camera_when_it_rests() {
        let mut p = shot();
        p.set_marker(2, "contact").unwrap();
        let dir = temp_dir("scene-still");
        let files = export(&p, &dir, 0, 6, |_| {}).unwrap();
        assert!(files.last().is_some_and(|f| f.ends_with("scene.json")));
        let s = read(&dir);
        assert_eq!(s["format"], FORMAT);
        assert_eq!((s["fps"].as_u64(), s["start"].as_u64(), s["frames"].as_u64()), (Some(12), Some(1), Some(6)));
        let layers = s["layers"].as_array().unwrap();
        assert_eq!(layers.len(), 1, "the hidden layer is left out");
        assert_eq!(layers[0]["name"], "Ink");
        assert_eq!(layers[0]["pattern"], "Ink/Ink_####.png");
        assert!(dir.join("Ink/Ink_0001.png").exists());
        let ex: Vec<(u64, u64)> =
            layers[0]["exposures"].as_array().unwrap().iter().map(|e| (e["frame"].as_u64().unwrap(), e["length"].as_u64().unwrap())).collect();
        assert_eq!(ex, [(1, 2), (3, 2), (5, 1)], "A A B B A -");
        assert!(layers[0].get("transforms").is_none());
        assert!(s["camera"].as_array().unwrap().is_empty());
        assert_eq!(s["markers"][0]["frame"], 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_moving_camera_gives_every_layer_its_transform() {
        let mut p = shot();
        p.layers[0].depth = 1.0;
        p.camera.enabled = true;
        p.camera.set(tooncraft_doc::CameraKey { frame: 0, x: 20.0, y: 15.0, zoom: 1.0, angle: 0.0 });
        p.camera.set(tooncraft_doc::CameraKey { frame: 5, x: 30.0, y: 15.0, zoom: 2.0, angle: 90.0 });
        let file = std::sync::Arc::new(vec![1u8, 2, 3]);
        p.sounds.push(tooncraft_doc::Soundtrack::new("line.wav", -2, file.clone()));
        p.sounds.push(tooncraft_doc::Soundtrack::new("line.wav", 3, file));
        let dir = temp_dir("scene-camera");
        export(&p, &dir, 1, 6, |_| {}).unwrap();
        let s = read(&dir);
        let cam = s["camera"].as_array().unwrap();
        assert_eq!(cam.len(), 5);
        assert_eq!(cam[0]["frame"], 2);
        assert_eq!(cam[4]["zoom"].as_f64(), Some(2.0));
        let t = s["layers"][0]["transforms"].as_array().unwrap();
        assert_eq!(t.len(), 5);
        // the last frame's matrix is the camera's own map for the layer's depth
        let m = p.camera.layer_map(5, 40, 30, 1.0).unwrap();
        let got: Vec<f64> = t[4]["matrix"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        let want = [m.a, m.b, m.c, m.d, m.tx, m.ty];
        assert!(got.iter().zip(want).all(|(g, w)| (g - w as f64).abs() < 1e-4), "{got:?} vs {want:?}");
        assert!((t[4]["rotation"].as_f64().unwrap() + 90.0).abs() < 1e-3, "the picture turns against the camera");
        // the two clips of one file share one sound file
        let sounds = s["sounds"].as_array().unwrap();
        assert_eq!(sounds.len(), 2);
        assert_eq!(sounds[0]["file"], sounds[1]["file"]);
        assert_eq!(sounds[0]["start_frame"], -1);
        assert_eq!(std::fs::read(dir.join(sounds[0]["file"].as_str().unwrap())).unwrap(), [1, 2, 3]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn split_reads_scale_and_rotation() {
        let (s, c) = 30f32.to_radians().sin_cos();
        let m = tooncraft_doc::Affine { a: 2.0 * c, b: -2.0 * s, c: 2.0 * s, d: 2.0 * c, tx: 5.0, ty: 7.0 };
        let (x, y, scale, rot) = split(&m, 0, 0);
        assert_eq!((x, y), (5.0, 7.0));
        assert!((scale - 2.0).abs() < 1e-5 && (rot - 30.0).abs() < 1e-4);
    }
}
