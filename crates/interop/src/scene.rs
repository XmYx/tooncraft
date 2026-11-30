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
//! Beside `scene.json`, `scene.otio` holds the same layers, timing, sounds and markers as an
//! OpenTimelineIO timeline (from OTIO's published schema): one video track per layer whose clip
//! is the layer's image sequence (`ImageSequenceReference`), one audio track per sound clip, and
//! the per-frame transforms in the clips' metadata, so editing and compositing tools that read
//! OTIO can open the scene.
//!
//! What the scene leaves out, said in `scene.json`'s `limitations`: the compositing graph (each
//! layer is rendered alone), adjustment layers' effect on the layers below them, mattes and
//! clipping (each layer's own picture is exported, unmasked by others). A failed export leaves the
//! files written so far and no `scene.json`.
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
/// Most per-frame layer transforms written (layers × frames).
pub const MAX_TRANSFORMS: u64 = 4_000_000;
/// Names a layer's folder may not have: they hold the scene's own files.
const RESERVED: [&str; 3] = ["scene.json", "scene.otio", "sound"];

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
    /// What the layers and transforms do not reproduce of ToonCraft's own picture.
    limitations: Vec<String>,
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
    /// On a frame where the camera turns in 3D (pans, tilts or changes its lens), the exact map
    /// from canvas pixels to output pixels, row-major `[m0 … m8]`: output =
    /// ((m0·x + m1·y + m2) / w, (m3·x + m4·y + m5) / w) with w = m6·x + m7·y + m8; points with w
    /// below 0.01 are behind the camera. `matrix` is then the flat camera's map (no turn).
    #[serde(skip_serializing_if = "Option::is_none")]
    perspective: Option<[f64; 9]>,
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
    /// The camera's 3D turn on this frame, when it has one: pan right and tilt up (degrees) and
    /// the lens (degrees across the width; 53.13 is the flat camera's).
    #[serde(skip_serializing_if = "Option::is_none")]
    turn: Option<CameraTurn>,
}

#[derive(Serialize)]
struct CameraTurn {
    pan: f32,
    tilt: f32,
    fov: f32,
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

const IDENTITY: tooncraft_doc::Affine = tooncraft_doc::Affine { a: 1.0, b: 0.0, c: 0.0, d: 1.0, tx: 0.0, ty: 0.0 };

fn rtime(value: f64, rate: f64) -> serde_json::Value {
    serde_json::json!({ "OTIO_SCHEMA": "RationalTime.1", "rate": rate, "value": value })
}

fn trange(start: f64, duration: f64, rate: f64) -> serde_json::Value {
    serde_json::json!({ "OTIO_SCHEMA": "TimeRange.1", "start_time": rtime(start, rate), "duration": rtime(duration, rate) })
}

/// The scene as an OpenTimelineIO timeline (OTIO's published JSON schema), its media paths
/// relative to the scene folder.
fn otio(s: &Scene, digits: usize) -> String {
    use serde_json::json;
    let rate = s.fps.max(1) as f64;
    let frames = s.frames as f64;
    let mut tracks = Vec::new();
    for l in &s.layers {
        let transforms: Vec<serde_json::Value> = l.transforms.iter().map(|t| json!({ "frame": t.frame, "matrix": t.matrix, "hidden": t.hidden })).collect();
        let clip = json!({
            "OTIO_SCHEMA": "Clip.2",
            "name": l.name,
            "source_range": trange(s.start as f64, frames, rate),
            "media_references": {
                "DEFAULT_MEDIA": {
                    "OTIO_SCHEMA": "ImageSequenceReference.1",
                    "name": l.name,
                    "target_url_base": format!("{}/", l.folder),
                    "name_prefix": format!("{}_", l.folder),
                    "name_suffix": ".png",
                    "start_frame": s.start,
                    "frame_step": 1,
                    "rate": rate,
                    "frame_zero_padding": digits,
                    "missing_frame_policy": "error",
                    "available_range": trange(s.start as f64, frames, rate),
                    "metadata": {}
                }
            },
            "active_media_reference_key": "DEFAULT_MEDIA",
            "effects": [],
            "markers": [],
            "metadata": { "tooncraft": { "blend": l.blend, "depth": l.depth, "transforms": transforms } }
        });
        tracks.push(json!({ "OTIO_SCHEMA": "Track.1", "name": l.name, "kind": "Video", "source_range": null, "effects": [], "markers": [], "metadata": {}, "children": [clip] }));
    }
    for (n, c) in s.sounds.iter().enumerate() {
        // the clip's place in the exported range: a gap before it, its start trimmed when earlier
        let at = c.start_frame - s.start as i64;
        let skip = (-at).max(0) as f64 / rate;
        let mut children = Vec::new();
        if at > 0 {
            children.push(
                json!({ "OTIO_SCHEMA": "Gap.1", "name": "", "source_range": trange(0.0, at as f64, rate), "effects": [], "markers": [], "metadata": {} }),
            );
        }
        let length = c.length.unwrap_or(frames / rate);
        let dur = ((length - skip).max(0.0) * rate).min((frames - at.max(0) as f64).max(0.0));
        if dur > 0.0 {
            children.push(json!({
                "OTIO_SCHEMA": "Clip.2",
                "name": c.file,
                "source_range": trange((c.trim_start + skip) * rate, dur, rate),
                "media_references": { "DEFAULT_MEDIA": { "OTIO_SCHEMA": "ExternalReference.1", "name": c.file, "target_url": c.file, "available_range": null, "metadata": {} } },
                "active_media_reference_key": "DEFAULT_MEDIA",
                "effects": [],
                "markers": [],
                "metadata": { "tooncraft": { "volume": c.volume, "muted": c.muted, "track": c.track } }
            }));
        }
        tracks.push(json!({ "OTIO_SCHEMA": "Track.1", "name": format!("Sound {}", n + 1), "kind": "Audio", "source_range": null, "effects": [], "markers": [], "metadata": {}, "children": children }));
    }
    let markers: Vec<serde_json::Value> = s
        .markers
        .iter()
        .map(|m| json!({ "OTIO_SCHEMA": "Marker.2", "name": m.text, "color": "RED", "comment": "", "marked_range": trange((m.frame - s.start) as f64, 0.0, rate), "metadata": {} }))
        .collect();
    let doc = json!({
        "OTIO_SCHEMA": "Timeline.1",
        "name": s.name,
        "global_start_time": rtime(s.start as f64, rate),
        "metadata": { "tooncraft": { "width": s.width, "height": s.height, "limitations": s.limitations } },
        "tracks": { "OTIO_SCHEMA": "Stack.1", "name": "", "source_range": null, "effects": [], "markers": markers, "metadata": {}, "children": tracks }
    });
    serde_json::to_string_pretty(&doc).unwrap_or_default()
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
    let names = track_names(&p.layers);
    // checked before anything is rendered: reserved folder names and the transform count
    for (i, layer) in p.layers.iter().enumerate().filter(|(_, l)| l.visible) {
        let folder = safe_file_name(names.get(i).map_or(layer.name.as_str(), String::as_str));
        if RESERVED.iter().any(|r| r.eq_ignore_ascii_case(&folder)) {
            return Err(crate::InteropError::Encode(format!("rename the layer \"{}\": a scene keeps its own files under that name", layer.name)));
        }
    }
    let moving = (start..end).any(|f| p.camera_at(f).active());
    let visible = p.layers.iter().filter(|l| l.visible).count() as u64;
    if moving && visible * (end - start) as u64 > MAX_TRANSFORMS {
        return Err(crate::InteropError::Limit(format!("{visible} layers × {} frames of camera moves", end - start)));
    }
    let mut files = crate::layer_sequences::export(p, dir, start, end, progress)?;
    let (w, h) = (p.width(), p.height());
    let digits = (end.ilog10() + 1).max(4) as usize;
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
                // a frame filmed by a camera that is off shows the canvas as it is
                let cam = p.camera_at(f);
                let m = if cam.active() { cam.layer_map(f, w, h, layer.depth) } else { Some(IDENTITY) };
                let shown = m.unwrap_or(IDENTITY);
                // a turned camera's exact (projective) map, beside the flat one
                let perspective = match (cam.active(), cam.layer_warp(f, w, h, layer.depth)) {
                    (true, Some(tooncraft_raster::projective::Warp::Projective(q))) => Some(q.m),
                    _ => None,
                };
                let (x, y, scale, rotation) = split(&shown, w, h);
                transforms.push(Transform {
                    frame: f + 1,
                    matrix: [shown.a, shown.b, shown.c, shown.d, shown.tx, shown.ty],
                    x,
                    y,
                    scale,
                    rotation,
                    hidden: m.is_none() && perspective.is_none(),
                    perspective,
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
                let cam = p.camera_at(f);
                let k = if cam.active() {
                    cam.shot(f, w, h)
                } else {
                    tooncraft_doc::CameraKey { frame: f, x: w as f32 / 2.0, y: h as f32 / 2.0, zoom: 1.0, angle: 0.0 }
                };
                let t = cam.turn_at(f);
                let turn = (cam.active() && !t.is_straight()).then_some(CameraTurn { pan: t.pan, tilt: t.tilt, fov: t.fov });
                CameraFrame { frame: f + 1, camera: p.camera_name(index, "Camera").to_string(), x: k.x, y: k.y, zoom: k.zoom, angle: k.angle, turn }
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
    let mut limitations = Vec::new();
    if p.comp.active() {
        limitations.push("the shot builds its picture with a compositing graph; the layers are exported alone".to_string());
    }
    if (start..end).any(|f| p.camera_at(f).active() && !p.camera_at(f).turn_at(f).is_straight()) {
        limitations.push(
            "the camera turns in 3D on some frames: there each transform's `matrix` is the flat camera's, and `perspective` gives the exact 3×3 map"
                .to_string(),
        );
    }
    if (start..end).any(|f| p.camera_at(f).active() && p.camera_at(f).defocus(f, w, h).is_some()) {
        limitations.push("the camera has depth of field: the layer pictures are sharp".to_string());
    }
    for l in p.layers.iter().filter(|l| l.visible) {
        if l.model.is_some() {
            limitations
                .push(format!("\"{}\" is a 3D reference layer: its model is drawn as the flat camera sees it, not re-filmed by the camera's moves", l.name));
        }
        if l.adjustment {
            limitations.push(format!("\"{}\" is an adjustment layer: its effect on the layers below is not in the scene", l.name));
        }
        if l.matte.is_some() || l.mask.is_some() {
            limitations.push(format!("\"{}\" has a matte or mask: its picture is exported unmasked", l.name));
        }
        if l.clip {
            limitations.push(format!("\"{}\" is clipped to the layer below: its picture is exported unclipped", l.name));
        }
    }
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
        limitations,
    };
    let otio = otio(&scene, digits);
    let otio_path = dir.join("scene.otio");
    write_file(&otio_path, otio.as_bytes())?;
    files.push(otio_path);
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
        assert!(files.iter().any(|f| f.ends_with("scene.json")) && files.iter().any(|f| f.ends_with("scene.otio")));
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

    /// Removes the folder when the test ends, also when it fails.
    struct Rm(PathBuf);
    impl Drop for Rm {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_cut_to_a_camera_that_is_off_films_the_canvas_as_it_is() {
        let mut p = shot();
        p.camera.enabled = true;
        p.camera.set(tooncraft_doc::CameraKey { frame: 0, x: 25.0, y: 15.0, zoom: 1.0, angle: 0.0 });
        // a second camera with keys but switched off, cut to from frame 3
        let mut off = tooncraft_doc::Camera { enabled: false, ..Default::default() };
        off.set(tooncraft_doc::CameraKey { frame: 0, x: 5.0, y: 5.0, zoom: 3.0, angle: 45.0 });
        p.cameras.push(tooncraft_doc::ShotCamera { name: "Off".into(), camera: off });
        p.camera_cuts.push(tooncraft_doc::CameraCut { frame: 3, camera: 1 });
        let dir = Rm(temp_dir("scene-cut"));
        export(&p, &dir.0, 0, 6, |_| {}).unwrap();
        let s = read(&dir.0);
        let t = s["layers"][0]["transforms"].as_array().unwrap();
        let tx = |i: usize| t[i]["matrix"][4].as_f64().unwrap();
        assert!((tx(0) + 5.0).abs() < 1e-4, "the main camera pans by 5: {}", tx(0));
        assert_eq!(t[4]["matrix"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect::<Vec<_>>(), [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        assert_eq!(s["camera"][4]["zoom"].as_f64(), Some(1.0), "the camera that is off does not move the picture");
        assert_eq!(s["camera"][4]["camera"], "Off");
    }

    #[test]
    fn the_exported_layers_put_back_through_their_transforms_give_the_filmed_picture() {
        let mut p = shot();
        p.layers[0].opacity = 1.0;
        p.camera.enabled = true;
        // a whole-pixel pan, so placing the pictures needs no resampling
        p.camera.set(tooncraft_doc::CameraKey { frame: 0, x: 24.0, y: 17.0, zoom: 1.0, angle: 0.0 });
        let dir = Rm(temp_dir("scene-composite"));
        export(&p, &dir.0, 0, 6, |_| {}).unwrap();
        let s = read(&dir.0);
        for f in 0..5u32 {
            let want = tooncraft_doc::render_camera(&p, f, tooncraft_doc::RenderOptions { paper: false, ..Default::default() });
            let mut got = tooncraft_raster::RgbaImage::transparent(40, 30);
            for l in s["layers"].as_array().unwrap() {
                let file = dir.0.join(l["pattern"].as_str().unwrap().replace("####", &format!("{:04}", f + 1)));
                let img = crate::common::decode_png(&std::fs::read(file).unwrap(), 100).unwrap();
                let m = &l["transforms"][f as usize]["matrix"];
                let (dx, dy) = (m[4].as_f64().unwrap().round() as i64, m[5].as_f64().unwrap().round() as i64);
                crate::common::place(&mut got, &img.data, img.width, img.height, dx, dy);
            }
            assert!(got == want, "frame {}", f + 1);
        }
    }

    #[test]
    fn scene_otio_reads_back_through_an_opentimelineio_reader() {
        let mut p = shot();
        p.sounds.push(tooncraft_doc::Soundtrack::new("line.wav", 1, std::sync::Arc::new(vec![1, 2, 3])));
        p.set_marker(2, "contact").unwrap();
        let dir = Rm(temp_dir("scene-otio"));
        export(&p, &dir.0, 0, 6, |_| {}).unwrap();
        let text = std::fs::read_to_string(dir.0.join("scene.otio")).unwrap();
        let opts = craft_timeline::ImportOptions { base_dir: None, name: None, catalog: &craft_timeline::fx::Standard, namespace: "tooncraft" };
        let mut report = craft_timeline::report::Report::default();
        let imported = craft_timeline::otio::import(&text, &opts, &mut report).unwrap();
        let seq = imported.project.sequence(imported.sequences[0]).unwrap();
        assert_eq!(seq.video_tracks.len(), 1, "one track per visible layer");
        assert_eq!(seq.audio_tracks.len(), 1);
        assert_eq!(seq.markers.len(), 1);
        assert_eq!(seq.video_tracks[0].items.len(), 1);
    }

    #[test]
    fn reserved_layer_names_are_refused_before_anything_is_written() {
        let mut p = shot();
        p.layers[0].name = "sound".into();
        let dir = Rm(temp_dir("scene-reserved"));
        assert!(export(&p, &dir.0, 0, 6, |_| {}).is_err());
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 0, "nothing rendered");
    }

    #[test]
    fn what_the_scene_leaves_out_is_said() {
        let mut p = shot();
        p.layers[0].adjustment = true;
        let dir = Rm(temp_dir("scene-limits"));
        export(&p, &dir.0, 0, 6, |_| {}).unwrap();
        let s = read(&dir.0);
        assert!(s["limitations"][0].as_str().unwrap().contains("adjustment"));
    }

    #[test]
    fn a_turned_camera_adds_the_exact_map_and_says_so() {
        let mut p = shot();
        p.camera.enabled = true;
        p.camera.set(tooncraft_doc::CameraKey { frame: 0, x: 20.0, y: 15.0, zoom: 1.0, angle: 0.0 });
        p.camera.set_turn(tooncraft_doc::TurnKey { frame: 3, pan: 20.0, tilt: -5.0, fov: 60.0 });
        let dir = Rm(temp_dir("scene-turn"));
        export(&p, &dir.0, 0, 6, |_| {}).unwrap();
        let s = read(&dir.0);
        let t = &s["layers"][0]["transforms"];
        // one turn key: every frame takes it
        assert!(s["camera"][3]["turn"]["pan"].as_f64().unwrap() > 19.0);
        let m = t[3]["perspective"].as_array().expect("an exact map on a turned frame");
        assert_eq!(m.len(), 9);
        // it is the map the camera films with: the canvas centre lands where render_camera puts it
        let q = p.camera.layer_warp(3, 40, 30, 0.0).unwrap();
        let (x, y) = (20.0f64, 15.0f64);
        let v: Vec<f64> = m.iter().map(|v| v.as_f64().unwrap()).collect();
        let w = v[6] * x + v[7] * y + v[8];
        let got = ((v[0] * x + v[1] * y + v[2]) / w, (v[3] * x + v[4] * y + v[5]) / w);
        let want = q.apply(20.0, 15.0).unwrap();
        assert!((got.0 - want.0 as f64).abs() < 1e-3 && (got.1 - want.1 as f64).abs() < 1e-3, "{got:?} {want:?}");
        assert!(s["limitations"].as_array().unwrap().iter().any(|l| l.as_str().unwrap().contains("turns in 3D")));
        // a straight camera writes neither
        let mut flat = shot();
        flat.camera.enabled = true;
        flat.camera.set(tooncraft_doc::CameraKey { frame: 0, x: 20.0, y: 15.0, zoom: 1.5, angle: 0.0 });
        let dir2 = Rm(temp_dir("scene-flat"));
        export(&flat, &dir2.0, 0, 6, |_| {}).unwrap();
        let s2 = read(&dir2.0);
        assert!(s2["layers"][0]["transforms"][3].get("perspective").is_none());
        assert!(s2["camera"][3].get("turn").is_none());
        assert!(s2["limitations"].as_array().unwrap().is_empty());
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
