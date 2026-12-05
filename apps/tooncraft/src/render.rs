//! Exports that take time run off the UI thread: a worker renders a copy-on-write snapshot of the
//! shot (tiles are shared, so the copy is a pointer copy, as autosave's) while a window shows the
//! frames done and offers Cancel. The window is modal: the shot is not edited while its export
//! runs, so what is written is what was on screen when Export was pressed. Single pictures and
//! the printed sheets are quick and stay on the UI thread.
//!
//! [`export`] is what [`ToonApp::export_with`] runs: it asks where to write, then either writes at
//! once or starts a job. Export Again repeats the last export to the same place.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use tooncraft_doc::Project;
use tooncraft_engine::export::{self, ExportOptions};

use crate::app::ToonApp;

/// The quality of lossy pictures when none was chosen (JPEG frames; lossy WebP uses 10 less).
pub const DEFAULT_QUALITY: u8 = 90;

/// What an export wrote, for the status line (worded on the UI thread).
#[derive(Clone, Debug, PartialEq)]
pub enum Done {
    /// A sequence: this many frames in a folder.
    Frames(usize, PathBuf),
    /// Several files (layer sequences, an exposure sheet with its drawings) in a folder.
    Files(usize, PathBuf),
    /// A scene for compositing: this many files in a folder.
    Scene(usize, PathBuf),
    /// One file.
    File(PathBuf),
}

impl Done {
    pub fn message(&self) -> String {
        match self {
            Done::Frames(n, d) => tlf!("Exported {count} frames to {folder}", count = n, folder = d.display()),
            Done::Files(n, d) => tlf!("Exported {count} files to {folder}", count = n, folder = d.display()),
            Done::Scene(n, d) => tlf!("Exported the scene, {count} files, to {folder}", count = n, folder = d.display()),
            Done::File(f) => tlf!("Exported {file}", file = f.display()),
        }
    }
}

/// An export's work: the shot to write and where to report each finished frame.
pub type Work = Box<dyn FnOnce(&Project, &mut dyn FnMut(u32)) -> Result<Done, String> + Send>;

/// Where an export writes: the folder of a sequence or the file.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub kind: &'static str,
    pub path: PathBuf,
}

/// An export under way.
pub struct Job {
    /// What is being written ("PNG Sequence").
    title: String,
    /// Frames to write.
    total: u32,
    /// Frames written so far.
    done: Arc<AtomicU32>,
    /// Set by Cancel; the engine stops before the next frame.
    cancel: Arc<AtomicBool>,
    /// Whether the format's writer checks for a cancel request.
    can_cancel: bool,
    result: mpsc::Receiver<Result<Done, String>>,
    began: Instant,
}

/// The app's export state.
#[derive(Default)]
pub struct Render {
    job: Option<Job>,
    /// The last export's target and frames, for Export Again.
    pub last: Option<(Target, ExportOptions)>,
    /// The quality chosen for lossy pictures, 1 … 100 (`None`: [`DEFAULT_QUALITY`]).
    pub quality: Option<u8>,
}

impl Render {
    /// Whether an export is running (the shot is not edited meanwhile).
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// Frames written and frames to write, while an export runs.
    #[cfg(test)]
    pub fn progress(&self) -> Option<(u32, u32)> {
        self.job.as_ref().map(|j| (j.done.load(Ordering::Relaxed).min(j.total), j.total))
    }

    /// Ask the running export to stop (as the window's Cancel does).
    #[cfg(test)]
    pub fn cancel(&self) {
        if let Some(j) = &self.job {
            j.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// The quality lossy pictures are written with.
    pub fn quality(&self) -> u8 {
        self.quality.unwrap_or(DEFAULT_QUALITY).clamp(1, 100)
    }
}

/// The formats whose writers stop on a cancel request (the engine's own frame loops).
pub fn can_cancel(kind: &str) -> bool {
    crate::export_dialog::caps(kind).scale
}

/// Start `work` on a worker thread with a snapshot of the shot. `o` gives the frames it reports.
pub fn start(app: &mut ToonApp, title: String, o: ExportOptions, can_cancel: bool, work: Work) {
    if app.render.busy() {
        app.set_status(tl!("An export is already running"));
        return;
    }
    // Copy-on-write snapshot: tiles are shared, so this is a pointer copy.
    let snapshot = app.engine.project.clone();
    let (tx, rx) = mpsc::channel();
    let done = Arc::new(AtomicU32::new(0));
    let cancel = Arc::new(AtomicBool::new(false));
    let (count, flag, first) = (done.clone(), cancel.clone(), o.start);
    let spawned = std::thread::Builder::new().name("export".into()).spawn(move || {
        let mut progress = |f: u32| count.store(f.saturating_sub(first).saturating_add(1), Ordering::Relaxed);
        let out = export::cancel::scope(flag, || work(&snapshot, &mut progress));
        // the window may be gone (the app is closing): nothing to tell then
        let _ = tx.send(out);
    });
    match spawned {
        Ok(_) => app.render.job = Some(Job { title, total: o.end.saturating_sub(o.start).max(1), done, cancel, can_cancel, result: rx, began: Instant::now() }),
        Err(e) => app.set_status(tlf!("Export failed: {error}", error = e)),
    }
}

/// Each frame: take a finished export's result, or show the progress window of a running one.
pub fn window(app: &mut ToonApp, ctx: &egui::Context) {
    let Some(job) = app.render.job.take() else { return };
    match job.result.try_recv() {
        Ok(Ok(done)) => {
            app.set_status(done.message());
            return;
        }
        Ok(Err(_)) if job.cancel.load(Ordering::Relaxed) => {
            app.set_status(tl!("Export cancelled"));
            return;
        }
        Ok(Err(e)) => {
            app.set_status(tlf!("Export failed: {error}", error = e));
            return;
        }
        Err(mpsc::TryRecvError::Disconnected) => {
            app.set_status(tlf!("Export failed: {error}", error = tl!("the export stopped before it finished")));
            return;
        }
        Err(mpsc::TryRecvError::Empty) => {}
    }
    let done = job.done.load(Ordering::Relaxed).min(job.total);
    let asked = job.cancel.load(Ordering::Relaxed);
    egui::Modal::new(egui::Id::unique("tooncraft-export-progress")).show(ctx, |ui| {
        ui.set_width(340.0);
        ui.strong(tlf!("Exporting {what}", what = job.title));
        let text = if job.can_cancel || done > 0 {
            tlf!("Frame {done} of {total}", done = done, total = job.total)
        } else {
            tlf!("{seconds} s", seconds = job.began.elapsed().as_secs())
        };
        let bar = ui.add(egui::ProgressBar::new(done as f32 / job.total as f32).text(text.clone()));
        let name = tlf!("Export progress: {text}", text = text);
        bar.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ProgressIndicator, true, name.clone()));
        ui.weak(tl!("The shot can be edited again when the export ends."));
        ui.add_space(4.0);
        if asked {
            ui.label(tl!("Stopping after this frame…"));
        } else {
            let why = tl!("This format is written in one piece and cannot be stopped part way");
            let cancel = ui.add_enabled(job.can_cancel, egui::Button::new(tl!("Cancel Export"))).on_disabled_hover_text(why);
            if cancel.clicked() {
                job.cancel.store(true, Ordering::Relaxed);
            }
        }
    });
    // the bar moves while nothing else does
    ctx.request_repaint_after(Duration::from_millis(100));
    app.render.job = Some(job);
}

/// Ask where `kind` is to be written (a folder for sequences, a file otherwise); `None` when the
/// dialog is closed without a choice.
pub fn ask_target(app: &ToonApp, kind: &'static str) -> Option<Target> {
    let name = app.engine.project.name.clone();
    let frame = app.frame + 1;
    let folder = |title: &str| rfd::FileDialog::new().set_title(title).pick_folder();
    let file = |filter: &str, ext: &str, file_name: String| rfd::FileDialog::new().add_filter(filter, &[ext]).set_file_name(file_name).save_file();
    let path = match kind {
        "png" => folder(tl!("Folder for the PNG frames")),
        "tga" => folder(tl!("Folder for the TGA frames")),
        "jpeg" => folder(tl!("Folder for the JPEG frames")),
        "exr" => folder(tl!("Folder for the OpenEXR frames")),
        "exr-layers" => folder(tl!("Folder for the layered OpenEXR frames")),
        "tiff" => folder(tl!("Folder for the TIFF frames")),
        "layers" => folder(tl!("Folder for the layer sequences")),
        "scene" => folder(tl!("Folder for the scene")),
        "levels" => folder(tl!("Folder for the exposure sheet and drawings")),
        "mp4" | "mp4-hevc" | "mp4-av1" => file("MP4", "mp4", format!("{name}.mp4")),
        "mov" | "prores4444" | "prores422" => file("MOV", "mov", format!("{name}.mov")),
        "apng" => file("PNG", "png", format!("{name}.png")),
        "webp" | "webp-lossy" => file("WebP", "webp", format!("{name}.webp")),
        "webp-frame" => file("WebP", "webp", format!("{name}-{frame}.webp")),
        "gif" => file("GIF", "gif", format!("{name}.gif")),
        "otio" => file("OpenTimelineIO", "otio", format!("{name}.otio")),
        "sheet-pdf" => file("PDF", "pdf", format!("{name} sheet.pdf")),
        "frames-pdf" => file("PDF", "pdf", format!("{name} frames.pdf")),
        "psd-frames" => file("PSD", "psd", format!("{name}.psd")),
        "psb-frames" => file("PSD", "psb", format!("{name}.psb")),
        "psd" => file("PSD", "psd", format!("{name}-{frame}.psd")),
        _ => file("OpenRaster", "ora", format!("{name}-{frame}.ora")),
    }?;
    Some(Target { kind, path })
}

/// Export `kind` with `o`: ask where to write, then write.
pub fn export(app: &mut ToonApp, kind: &'static str, o: ExportOptions) {
    if app.render.busy() {
        app.set_status(tl!("An export is already running"));
        return;
    }
    let Some(target) = ask_target(app, kind) else { return };
    export_to(app, target, o);
}

/// Whether Export Again has something to repeat, or why not.
pub fn can_repeat(app: &ToonApp) -> Result<(), String> {
    if app.render.busy() {
        return Err(tl!("An export is already running").to_string());
    }
    match &app.render.last {
        Some(_) => Ok(()),
        None => Err(tl!("Nothing has been exported in this session yet").to_string()),
    }
}

/// Export Again's menu label: what it would write ("Export Again: PNG Sequence").
pub fn repeat_label(app: &ToonApp) -> Option<String> {
    let (target, _) = app.render.last.as_ref()?;
    let name = crate::export_dialog::formats().into_iter().find(|(k, _)| *k == target.kind).map(|(_, n)| n)?;
    Some(tlf!("Export Again: {format}", format = name))
}

/// Export Again: the last export's format, frames and place, with the shot as it is now.
pub fn repeat(app: &mut ToonApp) {
    let Some((target, o)) = app.render.last.clone() else { return };
    // the shot may be shorter now: keep the frames inside it
    let len = app.engine.project.length().max(1);
    let start = o.start.min(len - 1);
    let o = ExportOptions { start, end: o.end.clamp(start + 1, len), ..o };
    export_to(app, target, o);
}

/// Export to `target` with `o`: at once for a single picture or a printed sheet, as a job with a
/// progress window for everything that renders a range of frames.
pub fn export_to(app: &mut ToonApp, target: Target, o: ExportOptions) {
    app.render.last = Some((target.clone(), o));
    let Target { kind, path } = target;
    let name = app.engine.project.name.clone();
    let quality = app.render.quality();
    // the quick ones, written here
    let quick: Option<Result<Done, String>> = match kind {
        "webp-frame" => Some(
            export::webp_frame(&app.engine.project, app.frame, &path, export::WebpOptions::default(), o.paper)
                .map(|_| Done::File(path.clone()))
                .map_err(|e| e.to_string()),
        ),
        "otio" => Some(
            craft_atomic::atomic_write(&path, tooncraft_interop::otio::to_json(&app.engine.project).as_bytes())
                .map(|_| Done::File(path.clone()))
                .map_err(|e| e.to_string()),
        ),
        "sheet-pdf" => Some(
            app.sheet_pdf(app.print.0).and_then(|bytes| craft_atomic::atomic_write(&path, &bytes).map_err(|e| e.to_string())).map(|_| Done::File(path.clone())),
        ),
        "frames-pdf" => Some(
            app.frames_pdf(o.start, o.end)
                .and_then(|bytes| craft_atomic::atomic_write(&path, &bytes).map_err(|e| e.to_string()))
                .map(|_| Done::File(path.clone())),
        ),
        "levels" => Some(tooncraft_interop::levels::export(&app.engine.project, &path).map(|f| Done::Files(f.len(), path.clone())).map_err(|e| e.to_string())),
        "psd" => Some(
            tooncraft_interop::psd::export_frame(&app.engine.project, app.frame)
                .map_err(|e| e.to_string())
                .and_then(|b| craft_atomic::atomic_write(&path, &b).map_err(|e| e.to_string()))
                .map(|_| Done::File(path.clone())),
        ),
        "ora" => Some(export::ora_frame(&app.engine.project, app.frame, &path).map(|_| Done::File(path.clone())).map_err(|e| e.to_string())),
        _ => None,
    };
    if let Some(result) = quick {
        match result {
            Ok(done) => app.set_status(done.message()),
            Err(e) => app.set_status(tlf!("Export failed: {error}", error = e)),
        }
        return;
    }
    // the rest render a range of frames: a job
    let work: Work = match kind {
        "png" => Box::new(move |p: &Project, progress: &mut dyn FnMut(u32)| {
            export::png_sequence(p, &path, &name, o, progress).map(|f| Done::Frames(f.len(), path.clone())).map_err(|e| e.to_string())
        }),
        "tga" => Box::new(move |p: &Project, progress: &mut dyn FnMut(u32)| {
            export::tga_sequence(p, &path, &name, o, progress).map(|f| Done::Frames(f.len(), path.clone())).map_err(|e| e.to_string())
        }),
        "tiff" => Box::new(move |p: &Project, progress: &mut dyn FnMut(u32)| {
            export::tiff_sequence(p, &path, &name, o, progress).map(|f| Done::Frames(f.len(), path.clone())).map_err(|e| e.to_string())
        }),
        "jpeg" => Box::new(move |p: &Project, progress: &mut dyn FnMut(u32)| {
            export::jpeg_sequence(p, &path, &name, o, quality, progress).map(|f| Done::Frames(f.len(), path.clone())).map_err(|e| e.to_string())
        }),
        "exr" => Box::new(move |p: &Project, progress: &mut dyn FnMut(u32)| {
            export::exr_sequence(p, &path, &name, o, progress).map(|f| Done::Frames(f.len(), path.clone())).map_err(|e| e.to_string())
        }),
        "exr-layers" => Box::new(move |p: &Project, progress: &mut dyn FnMut(u32)| {
            export::exr_layered_sequence(p, &path, &name, o, progress).map(|f| Done::Frames(f.len(), path.clone())).map_err(|e| e.to_string())
        }),
        "mp4" => Box::new(move |p: &Project, progress: &mut dyn FnMut(u32)| {
            export::mp4(p, &path, o, progress).map(|_| Done::File(path.clone())).map_err(|e| e.to_string())
        }),
        "apng" => Box::new(move |p: &Project, progress: &mut dyn FnMut(u32)| {
            export::apng(p, &path, o, progress).map(|_| Done::File(path.clone())).map_err(|e| e.to_string())
        }),
        "gif" => Box::new(move |p: &Project, progress: &mut dyn FnMut(u32)| {
            export::gif(p, &path, o, progress).map(|_| Done::File(path.clone())).map_err(|e| e.to_string())
        }),
        "mp4-hevc" | "mp4-av1" | "mov" => {
            use export::{Container, VideoCodec};
            let (codec, container) = match kind {
                "mp4-hevc" => (VideoCodec::Hevc, Container::Mp4),
                "mp4-av1" => (VideoCodec::Av1, Container::Mp4),
                _ => (VideoCodec::H264, Container::Mov),
            };
            Box::new(move |p: &Project, progress: &mut dyn FnMut(u32)| {
                export::video(p, &path, o, codec, container, progress).map(|_| Done::File(path.clone())).map_err(|e| e.to_string())
            })
        }
        "webp" | "webp-lossy" => {
            let opt = export::WebpOptions { lossless: kind == "webp", quality: quality.saturating_sub(10).max(1) };
            Box::new(move |p: &Project, progress: &mut dyn FnMut(u32)| {
                export::webp_animated(p, &path, o, opt, progress).map(|_| Done::File(path.clone())).map_err(|e| e.to_string())
            })
        }
        "psd-frames" | "psb-frames" => {
            let large = kind == "psb-frames";
            Box::new(move |p: &Project, _: &mut dyn FnMut(u32)| {
                tooncraft_interop::psd::export_frames(p, o.start, o.end, large)
                    .map_err(|e| e.to_string())
                    .and_then(|b| craft_atomic::atomic_write(&path, &b).map_err(|e| e.to_string()))
                    .map(|_| Done::File(path.clone()))
            })
        }
        "prores4444" | "prores422" => {
            let alpha = kind == "prores4444";
            Box::new(move |p: &Project, _: &mut dyn FnMut(u32)| {
                tooncraft_interop::prores::export_mov(p, &path, o.start, o.end, alpha).map(|_| Done::File(path.clone())).map_err(|e| e.to_string())
            })
        }
        "layers" => Box::new(move |p: &Project, progress: &mut dyn FnMut(u32)| {
            tooncraft_interop::layer_sequences::export(p, &path, o.start, o.end, progress)
                .map(|f| Done::Files(f.len(), path.clone()))
                .map_err(|e| e.to_string())
        }),
        "scene" => Box::new(move |p: &Project, progress: &mut dyn FnMut(u32)| {
            tooncraft_interop::scene::export(p, &path, o.start, o.end, progress).map(|f| Done::Scene(f.len(), path.clone())).map_err(|e| e.to_string())
        }),
        _ => {
            app.set_status(tlf!("Export failed: {error}", error = tlf!("unknown format {kind}", kind = kind)));
            return;
        }
    };
    let title = crate::export_dialog::formats().into_iter().find(|(k, _)| *k == kind).map(|(_, n)| n).unwrap_or_default();
    start(app, title, o, can_cancel(kind), work);
}
