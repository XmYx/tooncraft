//! Camera capture for stop motion and pencil tests (File ▸ Camera Capture).
//!
//! Two sources feed one live view:
//! - **a camera** (Linux, through V4L2 with the pure-Rust `linuxvideo` crate): MJPEG or YUYV
//!   frames are read on a thread of their own, decoded and kept as the latest picture;
//! - **a watched folder** (every platform): each new picture a tethered camera or other program
//!   saves there is shown, and is placed as the next frame when "Place each new picture" is on.
//!
//! The live view shows the previous frame over it (onion skin) at a set opacity. Capture Frame
//! saves the picture as a PNG among the shot's captures (`<shot name> captures/` beside the shot,
//! or the autosave folder for a shot not saved yet); a picture from a watched folder is copied
//! there. Then `place_capture` makes it a new drawing at the current frame on the capture layer
//! (a new "Capture" layer when the current one is locked, in the same undo step), held one or
//! two frames, and the playhead moves on. Every capture is one undo step and its original stays
//! on disk. A camera that stops (unplugged) is marked stopped: its last picture is dropped and
//! Capture Frame is off until another source starts.
//!
//! Keyboard path: the window's controls are labelled; Capture Frame is a button and the
//! `camera.capture` command (Find Command).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tooncraft_engine::Command;
use tooncraft_raster::RgbaImage;

use crate::app::ToonApp;

/// The largest picture side a source delivers (bigger frames are refused, not decoded).
pub const MAX_SOURCE_SIDE: u32 = 8192;
/// The largest picture area a source delivers (40 megapixels, 160 MB decoded).
pub const MAX_SOURCE_PIXELS: u64 = 40_000_000;
/// Pictures from a watched folder waiting to be placed; more wait in the folder.
pub const MAX_QUEUED: usize = 64;

/// A camera the system offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Camera {
    pub name: String,
    pub path: PathBuf,
}

/// The cameras this system has (Linux: V4L2 capture devices; elsewhere none in this version).
pub fn cameras() -> Vec<Camera> {
    #[cfg(target_os = "linux")]
    {
        v4l2::cameras()
    }
    #[cfg(not(target_os = "linux"))]
    {
        Vec::new()
    }
}

/// What a source thread shares with the UI.
#[derive(Default)]
struct Shared {
    /// The newest picture, and a count that changes with every new one.
    latest: Option<(u64, Arc<RgbaImage>)>,
    /// New files in a watched folder, oldest first, waiting to be placed.
    new_files: std::collections::VecDeque<PathBuf>,
    error: Option<String>,
    /// The source stopped for good (a camera unplugged).
    dead: bool,
}

/// A running source; dropping it stops its thread.
pub struct Live {
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    pub label: String,
}

impl Drop for Live {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Live {
    fn new(label: String) -> (Self, Arc<Mutex<Shared>>, Arc<AtomicBool>) {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let stop = Arc::new(AtomicBool::new(false));
        (Self { shared: shared.clone(), stop: stop.clone(), label }, shared, stop)
    }

    /// The newest picture; none once the source has stopped.
    pub fn latest(&self) -> Option<(u64, Arc<RgbaImage>)> {
        self.shared.lock().ok().and_then(|s| if s.dead { None } else { s.latest.clone() })
    }

    /// Whether the source stopped for good (a camera unplugged).
    pub fn is_dead(&self) -> bool {
        self.shared.lock().map(|s| s.dead).unwrap_or(true)
    }

    pub fn error(&self) -> Option<String> {
        self.shared.lock().ok().and_then(|s| s.error.clone())
    }

    /// The oldest new file from a watched folder (taken: each is returned once).
    pub fn take_new_file(&self) -> Option<PathBuf> {
        self.shared.lock().ok().and_then(|mut s| s.new_files.pop_front())
    }

    /// Start a camera.
    pub fn camera(cam: &Camera) -> std::result::Result<Live, String> {
        #[cfg(target_os = "linux")]
        {
            v4l2::start(cam)
        }
        #[cfg(not(target_os = "linux"))]
        {
            Err(format!("{}: cameras are read on Linux only in this version; use a watched folder", cam.name))
        }
    }

    /// Watch `dir` for new pictures (polled twice a second; files there before the watch began
    /// are not new).
    pub fn folder(dir: &Path) -> std::result::Result<Live, String> {
        if !dir.is_dir() {
            return Err(format!("{} is not a folder", dir.display()));
        }
        let (live, shared, stop) = Live::new(dir.display().to_string());
        let dir = dir.to_path_buf();
        let mut seen: std::collections::BTreeSet<PathBuf> = pictures(&dir).into_iter().collect();
        let spawned = std::thread::Builder::new().name("tooncraft-capture-folder".into()).spawn(move || {
            let mut count = 0u64;
            // the size each new file had at the last look: a file is read once its size holds
            // still between two looks (a program still writing it is waited for)
            let mut sizes: std::collections::HashMap<PathBuf, u64> = std::collections::HashMap::new();
            // files that did not decode, by size: tried again only when they change
            let mut failed: std::collections::HashMap<PathBuf, u64> = std::collections::HashMap::new();
            while !stop.load(Ordering::Relaxed) {
                for f in pictures(&dir) {
                    if seen.contains(&f) || seen.len() > 1_000_000 {
                        continue;
                    }
                    let Ok(len) = std::fs::metadata(&f).map(|m| m.len()) else { continue };
                    if len == 0 || failed.get(&f) == Some(&len) || sizes.insert(f.clone(), len) != Some(len) {
                        continue;
                    }
                    if shared.lock().map(|s| s.new_files.len() >= MAX_QUEUED).unwrap_or(true) {
                        break; // the rest waits in the folder until the queue drains
                    }
                    match decode_file(&f) {
                        Ok(img) => {
                            seen.insert(f.clone());
                            sizes.remove(&f);
                            count += 1;
                            if let Ok(mut s) = shared.lock() {
                                s.latest = Some((count, Arc::new(img)));
                                s.new_files.push_back(f);
                                s.error = None;
                            }
                        }
                        Err(e) => {
                            failed.insert(f.clone(), len);
                            if failed.len() > 10_000 {
                                failed.clear();
                            }
                            if let Ok(mut s) = shared.lock() {
                                s.error = Some(e);
                            }
                        }
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
        });
        spawned.map_err(|e| e.to_string())?;
        Ok(live)
    }
}

/// The picture files in `dir` (PNG, JPEG, TIFF, WebP, BMP), at most 100 000.
fn pictures(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    rd.flatten()
        .take(100_000)
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| ["png", "jpg", "jpeg", "tif", "tiff", "webp", "bmp"].contains(&e.to_ascii_lowercase().as_str()))
        })
        .collect()
}

/// A picture file as a premultiplied image (sizes checked before decoding).
fn decode_file(path: &Path) -> std::result::Result<RgbaImage, String> {
    let len = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if len > 256 << 20 {
        return Err(format!("{}: larger than 256 MB", path.display()));
    }
    decode_bytes(&std::fs::read(path).map_err(|e| e.to_string())?)
}

/// Encoded picture bytes (JPEG and the others craft-image-codecs reads) as an image.
pub fn decode_bytes(bytes: &[u8]) -> std::result::Result<RgbaImage, String> {
    let (w, h) = craft_image_codecs::probe_size(bytes).map_err(|e| e.to_string())?;
    if w == 0 || h == 0 || w > MAX_SOURCE_SIDE || h > MAX_SOURCE_SIDE || w as u64 * h as u64 > MAX_SOURCE_PIXELS {
        return Err(format!("a {w}×{h} picture is too large"));
    }
    let img = craft_image_codecs::decode(bytes).map_err(|e| e.to_string())?;
    let (w, h) = (img.width(), img.height());
    let rgba = img.to_rgba8();
    let mut out = RgbaImage::transparent(w, h);
    for (i, p) in rgba.as_chunks::<4>().0.iter().enumerate() {
        out.set_pixel(i as u32 % w.max(1), i as u32 / w.max(1), tooncraft_raster::premultiply(*p));
    }
    Ok(out)
}

/// YUYV (4:2:2, BT.601 limited range) to an opaque image. Short data leaves the rest black.
pub fn yuyv_to_image(data: &[u8], width: u32, height: u32, stride: usize) -> RgbaImage {
    let mut out = RgbaImage::filled(width, height, [0, 0, 0, 255]);
    let clamp = |v: f32| v.round().clamp(0.0, 255.0) as u8;
    for y in 0..height as usize {
        // a short buffer gives the pixels it has; the rest stays black
        let start = y * stride;
        let Some(row) = data.get(start..(start + width as usize * 2).min(data.len())) else { break };
        if row.len() < 4 {
            break;
        }
        for (i, q) in row.as_chunks::<4>().0.iter().enumerate() {
            let (y0, u, y1, v) = (q[0] as f32, q[1] as f32 - 128.0, q[2] as f32, q[3] as f32 - 128.0);
            for (k, yy) in [y0, y1].into_iter().enumerate() {
                let c = 1.164 * (yy - 16.0);
                let px = [clamp(c + 1.596 * v), clamp(c - 0.392 * u - 0.813 * v), clamp(c + 2.017 * u), 255];
                out.set_pixel((i * 2 + k) as u32, y as u32, px);
            }
        }
    }
    out
}

#[cfg(target_os = "linux")]
mod v4l2 {
    use super::{Camera, Live};
    use linuxvideo::format::{PixFormat, PixelFormat};
    use linuxvideo::{BufType, CapabilityFlags, Device};
    use std::sync::Arc;
    use std::sync::atomic::Ordering;

    pub fn cameras() -> Vec<Camera> {
        let Ok(list) = linuxvideo::list() else { return Vec::new() };
        list.flatten()
            .take(64)
            .filter_map(|d| {
                let caps = d.capabilities().ok()?;
                if !caps.device_capabilities().contains(CapabilityFlags::VIDEO_CAPTURE) {
                    return None;
                }
                Some(Camera { name: caps.card().to_string(), path: d.path().ok()? })
            })
            .collect()
    }

    pub fn start(cam: &Camera) -> Result<Live, String> {
        let err = |e: std::io::Error| format!("{}: {e}", cam.name);
        let device = Device::open(&cam.path).map_err(err)?;
        let formats: Vec<PixelFormat> = device.formats(BufType::VIDEO_CAPTURE).flatten().map(|f| f.pixel_format()).collect();
        let format = [PixelFormat::MJPG, PixelFormat::JPEG, PixelFormat::YUYV]
            .into_iter()
            .find(|f| formats.contains(f))
            .ok_or_else(|| format!("{}: the camera offers no picture format ToonCraft reads (MJPEG or YUYV)", cam.name))?;
        let capture = device.video_capture(PixFormat::new(1920, 1080, format)).map_err(err)?;
        let f = capture.format();
        let (w, h, stride, fmt) = (f.width(), f.height(), f.bytes_per_line() as usize, f.pixel_format());
        if w == 0 || h == 0 || w > super::MAX_SOURCE_SIDE || h > super::MAX_SOURCE_SIDE {
            return Err(format!("{}: a {w}×{h} picture is too large", cam.name));
        }
        let mut stream = capture.into_stream().map_err(err)?;
        let (live, shared, stop) = Live::new(cam.name.clone());
        let spawned = std::thread::Builder::new().name("tooncraft-capture-camera".into()).spawn(move || {
            let mut count = 0u64;
            while !stop.load(Ordering::Relaxed) {
                let got = stream.dequeue(|buf| {
                    let data: &[u8] = &buf;
                    Ok(if fmt == PixelFormat::YUYV { Ok(super::yuyv_to_image(data, w, h, stride.max(w as usize * 2))) } else { super::decode_bytes(data) })
                });
                let Ok(mut s) = shared.lock() else { break };
                match got {
                    Ok(Ok(img)) => {
                        count += 1;
                        s.latest = Some((count, Arc::new(img)));
                        s.error = None;
                    }
                    // a damaged frame is skipped
                    Ok(Err(e)) => s.error = Some(e),
                    // the camera is gone (unplugged): its last picture must not be captured
                    Err(e) => {
                        s.error = Some(e.to_string());
                        s.latest = None;
                        s.dead = true;
                        break;
                    }
                }
            }
        });
        spawned.map_err(|e| e.to_string())?;
        Ok(live)
    }
}

/// The window's state.
pub struct CameraUi {
    pub open: bool,
    pub live: Option<Live>,
    /// Frames each capture is held (1: on ones, 2: on twos).
    pub hold: u32,
    /// Opacity of the previous frame over the live view (0: off).
    pub onion: f32,
    /// Place every new picture from a watched folder at once.
    pub auto_place: bool,
    /// The picture of the live view, and the count it was made from.
    texture: Option<(u64, egui::TextureHandle)>,
    /// The last error, shown in the window.
    pub error: Option<String>,
    /// The last capture's number (numbering the files).
    taken: u32,
    /// The cameras found by the last look (made on a thread, not every frame).
    cams: Vec<Camera>,
    /// A look for cameras in progress.
    scan: Option<std::sync::mpsc::Receiver<Vec<Camera>>>,
    /// Whether the cameras were looked for since the window opened.
    scanned: bool,
    /// The previous frame's texture over the live view, and what it was made from.
    onion_tex: Option<((tooncraft_doc::DrawingId, u64), egui::TextureHandle)>,
}

impl Default for CameraUi {
    fn default() -> Self {
        Self {
            open: false,
            live: None,
            hold: 1,
            onion: 0.4,
            auto_place: true,
            texture: None,
            error: None,
            taken: 0,
            cams: Vec::new(),
            scan: None,
            scanned: false,
            onion_tex: None,
        }
    }
}

/// Where this shot's captures are saved.
pub fn captures_dir(app: &ToonApp) -> PathBuf {
    let name: String = app.engine.project.name.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' { c } else { '_' }).collect();
    let folder = format!("{} captures", if name.trim().is_empty() { "ToonCraft" } else { name.trim() });
    match &app.path {
        Some(p) => p.parent().map(|d| d.join(&folder)).unwrap_or_else(|| PathBuf::from(&folder)),
        None => crate::app::autosave_dir().unwrap_or_else(std::env::temp_dir).join("captures").join(folder),
    }
}

/// Place `file` (an existing picture) at the current frame and move the playhead on. When the
/// current layer is locked, a new "Capture" layer is made in the same undo step.
pub fn place(app: &mut ToonApp, file: &Path) {
    let usable = app.engine.project.layers.get(app.layer).is_some_and(|l| !l.locked);
    let new_layer = (!usable).then(|| tl!("Capture").to_string());
    let hold = app.camera.hold.clamp(1, 2);
    let frame = app.frame;
    let layer = if usable { app.layer } else { app.engine.project.layers.len() };
    if app.run(Command::PlaceCapture { layer: app.layer, frame, path: file.display().to_string(), hold, new_layer }) {
        app.layer = layer;
        app.frame = (frame + hold).min(app.engine.project.length().saturating_sub(1));
        app.set_status(tlf!("Captured frame {frame}", frame = frame + 1));
    }
}

/// The next free file in the captures folder with extension `ext` (earlier captures are never
/// overwritten).
fn next_capture_file(app: &mut ToonApp, ext: &str) -> std::result::Result<PathBuf, String> {
    let dir = captures_dir(app);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut n = app.camera.taken + 1;
    let mut file = dir.join(format!("capture_{n:04}.{ext}"));
    while file.exists() && n < 1_000_000 {
        n += 1;
        file = dir.join(format!("capture_{n:04}.{ext}"));
    }
    app.camera.taken = n;
    Ok(file)
}

/// A picture from a watched folder: copied among the shot's captures, then placed.
fn place_from_folder(app: &mut ToonApp, src: &Path) {
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("png").to_ascii_lowercase();
    match next_capture_file(app, &ext).and_then(|dst| std::fs::copy(src, &dst).map(|_| dst).map_err(|e| e.to_string())) {
        Ok(dst) => place(app, &dst),
        Err(e) => app.set_status(tlf!("Could not save the capture: {error}", error = e)),
    }
}

/// Capture Frame: save the live picture among the captures and place it.
pub fn capture(app: &mut ToonApp) {
    let Some(live) = app.camera.live.as_ref() else {
        app.set_status(tl!("No picture from the camera yet"));
        return;
    };
    if live.is_dead() {
        app.set_status(tl!("The camera stopped; start it again to capture"));
        return;
    }
    let Some((_, img)) = live.latest() else {
        app.set_status(tl!("No picture from the camera yet"));
        return;
    };
    match next_capture_file(app, "png").and_then(|file| {
        tooncraft_format::encode_png(&img)
            .map_err(|e| e.to_string())
            .and_then(|b| craft_atomic::atomic_write(&file, &b).map_err(|e| e.to_string()))
            .map(|_| file)
    }) {
        Ok(file) => place(app, &file),
        Err(e) => app.set_status(tlf!("Could not save the capture: {error}", error = e)),
    }
}

/// The Camera Capture window, and the watched folder's new pictures.
pub fn window(app: &mut ToonApp, ctx: &egui::Context) {
    // new pictures from a watched folder are placed even while the window is closed
    if app.camera.auto_place {
        // every picture that arrived, oldest first (a few per frame at most)
        for _ in 0..8 {
            let Some(f) = app.camera.live.as_ref().and_then(|l| l.take_new_file()) else { break };
            place_from_folder(app, &f);
        }
    }
    if app.camera.live.is_some() {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
    if !app.camera.open {
        return;
    }
    let mut open = true;
    let mut start: Option<std::result::Result<Live, String>> = None;
    let mut stop = false;
    let mut take = false;
    // the cameras are looked for on a thread when the window opens or on Look Again
    if !app.camera.scanned && app.camera.scan.is_none() {
        let (tx, rx) = std::sync::mpsc::channel();
        if std::thread::Builder::new().name("tooncraft-camera-scan".into()).spawn(move || drop(tx.send(cameras()))).is_ok() {
            app.camera.scan = Some(rx);
        }
        app.camera.scanned = true;
    }
    if let Some(rx) = &app.camera.scan {
        match rx.try_recv() {
            Ok(c) => {
                app.camera.cams = c;
                app.camera.scan = None;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => app.camera.scan = None,
            Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
        }
    }
    let cams = app.camera.cams.clone();
    let mut rescan = false;
    let latest = app.camera.live.as_ref().and_then(|l| l.latest());
    if latest.is_none() {
        app.camera.texture = None;
    }
    if let Some((count, img)) = &latest
        && app.camera.texture.as_ref().is_none_or(|(c, _)| c != count)
    {
        let image = egui::ColorImage::from_rgba_premultiplied([img.width as usize, img.height as usize], &img.data);
        app.camera.texture = Some((*count, ctx.load_texture("tooncraft-camera-live", image, egui::TextureOptions::LINEAR)));
    }
    // the previous frame's texture, made again only when that drawing or the shot changes
    let prev_key = app.frame.checked_sub(1).and_then(|f| app.engine.project.drawing_at(app.layer, f)).map(|d| (d, app.engine.changes()));
    if prev_key.is_none() {
        app.camera.onion_tex = None;
    } else if app.camera.onion_tex.as_ref().map(|(k, _)| Some(*k)) != Some(prev_key)
        && let Some((d, _)) = prev_key
        && let Some(img) = app.engine.project.drawing(d).map(|s| s.to_image().downscaled(640))
        && let Some(key) = prev_key
    {
        let image = egui::ColorImage::from_rgba_premultiplied([img.width as usize, img.height as usize], &img.data);
        app.camera.onion_tex = Some((key, ctx.load_texture("tooncraft-camera-onion", image, egui::TextureOptions::LINEAR)));
    }
    let onion_tex = app.camera.onion_tex.as_ref().map(|(_, t)| t.id());
    egui::Window::new(tl!("Camera Capture")).collapsible(false).default_width(560.0).open(&mut open).show(ctx, |ui| {
        ui.horizontal_wrapped(|ui| {
            for c in &cams {
                if ui.button(tlf!("Use {camera}", camera = c.name)).clicked() {
                    start = Some(Live::camera(c));
                }
            }
            if cfg!(not(target_os = "linux")) {
                ui.weak(tl!("Cameras are read on Linux in this version; use a watched folder."));
            } else if app.camera.scan.is_some() {
                ui.weak(tl!("Looking for cameras…"));
            } else if cams.is_empty() {
                ui.weak(tl!("No camera found."));
            }
            if ui.button(tl!("Look Again")).on_hover_text(tl!("Look for cameras again (after plugging one in)")).clicked() {
                rescan = true;
            }
            if ui.button(tl!("Watch a Folder…")).on_hover_text(tl!("Each new picture a tethered camera saves there becomes a frame")).clicked()
                && let Some(d) = rfd::FileDialog::new().pick_folder()
            {
                start = Some(Live::folder(&d));
            }
            if app.camera.live.is_some() && ui.button(tl!("Stop")).clicked() {
                stop = true;
            }
        });
        if let Some(l) = &app.camera.live {
            if l.is_dead() {
                ui.colored_label(ui.visuals().error_fg_color, tlf!("{source} stopped; capture is off until a source starts again", source = l.label));
            } else {
                ui.label(tlf!("Source: {source}", source = l.label));
            }
        }
        // the live view with the previous frame over it
        let size = egui::vec2(520.0, 292.0);
        let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, tl!("Live view")));
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 2.0, egui::Color32::from_gray(20));
        if let Some((_, t)) = &app.camera.texture {
            let s = t.size_vec2();
            let k = (size.x / s.x.max(1.0)).min(size.y / s.y.max(1.0));
            let r = egui::Rect::from_center_size(rect.center(), s * k);
            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            painter.image(t.id(), r, uv, egui::Color32::WHITE);
            if let Some(tex) = onion_tex
                && app.camera.onion > 0.0
            {
                let a = (app.camera.onion.clamp(0.0, 1.0) * 255.0) as u8;
                painter.image(tex, r, uv, egui::Color32::from_white_alpha(a));
            }
        } else {
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, tl!("No picture yet"), egui::FontId::proportional(14.0), egui::Color32::GRAY);
        }
        egui::Grid::new("camera-capture").num_columns(2).spacing(egui::vec2(10.0, 6.0)).show(ui, |ui| {
            let l = ui.label(tl!("Previous frame over the live view"));
            ui.add(egui::Slider::new(&mut app.camera.onion, 0.0..=1.0)).labelled_by(l.id);
            ui.end_row();
            ui.label(tl!("Each capture holds"));
            ui.horizontal(|ui| {
                ui.radio_value(&mut app.camera.hold, 1, tl!("1 frame"));
                ui.radio_value(&mut app.camera.hold, 2, tl!("2 frames"));
            });
            ui.end_row();
        });
        ui.checkbox(&mut app.camera.auto_place, tl!("Place each new picture from a watched folder"));
        ui.weak(tlf!("Captures are saved in {folder}", folder = captures_dir(app).display()));
        if ui.add_enabled(latest.is_some(), egui::Button::new(tl!("Capture Frame"))).clicked() {
            take = true;
        }
        if let Some(e) = app.camera.error.clone().or_else(|| app.camera.live.as_ref().and_then(|l| l.error())) {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
    });
    if rescan {
        app.camera.scanned = false;
    }
    if stop {
        app.camera.live = None;
        app.camera.texture = None;
    }
    match start {
        Some(Ok(l)) => {
            app.camera.live = Some(l);
            app.camera.texture = None;
            app.camera.error = None;
        }
        Some(Err(e)) => app.camera.error = Some(e),
        None => {}
    }
    if take {
        capture(app);
    }
    if !open {
        app.camera.open = false;
        app.camera.scanned = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yuyv_grey_and_colour_decode_and_short_data_is_safe() {
        // two pixels of mid grey, then a red pair
        let data = [128u8, 128, 128, 128, 81, 90, 81, 240];
        let img = yuyv_to_image(&data, 4, 1, 8);
        let g = img.pixel(0, 0);
        assert!(g[0].abs_diff(130) <= 3 && g[0] == g[1] && g[1] == g[2], "{g:?}");
        let r = img.pixel(2, 0);
        assert!(r[0] > 200 && r[1] < 60 && r[2] < 60, "{r:?}");
        // half a row of data: the first two pixels are read, the rest stays black, no panic
        let short = yuyv_to_image(&data[..4], 4, 2, 8);
        assert_eq!(short.pixel(0, 0), g);
        assert_eq!(short.pixel(2, 0), [0, 0, 0, 255]);
        assert_eq!(short.pixel(0, 1), [0, 0, 0, 255]);
    }

    #[test]
    fn a_watched_folder_reports_new_pictures_only() {
        let dir = std::env::temp_dir().join(format!("tooncraft-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        struct Gone(PathBuf);
        impl Drop for Gone {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _gone = Gone(dir.clone());
        let png = |c: [u8; 4]| tooncraft_format::encode_png(&RgbaImage::filled(8, 6, c)).unwrap();
        std::fs::write(dir.join("old.png"), png([0, 0, 255, 255])).unwrap();
        let live = Live::folder(&dir).unwrap();
        std::fs::write(dir.join("new.png"), png([255, 0, 0, 255])).unwrap();
        let mut got = None;
        for _ in 0..40 {
            if let Some(f) = live.take_new_file() {
                got = Some(f);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert_eq!(got.as_deref(), Some(dir.join("new.png").as_path()));
        assert_eq!(live.latest().unwrap().1.pixel(1, 1), [255, 0, 0, 255]);
        // two pictures arriving together are both reported, in order
        std::fs::write(dir.join("b1.png"), png([0, 255, 0, 255])).unwrap();
        std::fs::write(dir.join("b2.png"), png([0, 0, 255, 255])).unwrap();
        let mut both = Vec::new();
        for _ in 0..60 {
            while let Some(f) = live.take_new_file() {
                both.push(f);
            }
            if both.len() == 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        both.sort();
        assert_eq!(both, vec![dir.join("b1.png"), dir.join("b2.png")]);
        // a file that does not decode is reported once and not read again until it changes
        std::fs::write(dir.join("broken.png"), b"not a picture").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1500));
        assert!(live.error().is_some());
        assert!(live.take_new_file().is_none());
        assert!(Live::folder(&dir.join("missing")).is_err());
    }
}

/// A source fed by a test: pictures in, then the "unplug".
#[cfg(test)]
pub(crate) struct FakeFeed(Arc<Mutex<Shared>>, u64);

#[cfg(test)]
impl FakeFeed {
    pub(crate) fn new(label: &str) -> (Live, FakeFeed) {
        let (live, shared, _) = Live::new(label.to_string());
        (live, FakeFeed(shared, 0))
    }
    pub(crate) fn frame(&mut self, img: RgbaImage) {
        self.1 += 1;
        if let Ok(mut s) = self.0.lock() {
            s.latest = Some((self.1, Arc::new(img)));
        }
    }
    /// What the camera thread does when the device goes away.
    pub(crate) fn unplug(&self, why: &str) {
        if let Ok(mut s) = self.0.lock() {
            s.error = Some(why.to_string());
            s.latest = None;
            s.dead = true;
        }
    }
}
