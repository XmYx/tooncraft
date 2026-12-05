//! Voice recording from a microphone (cpal input). A take starts at the current frame; when it
//! stops, it is written as a WAV file next to the shot (`<shot> takes/voice-<time>.wav`, or the
//! user's `recordings` folder for an unsaved shot) and added as a new sound clip starting at that
//! frame, as one undo step ([`Command::AddSound`]). The shot can play while the take runs so the
//! voice can be timed against the picture. Escape (or Cancel Take) drops a take without saving.
//!
//! Takes stay in the takes folder when their clip is undone or removed, like any recording; a take
//! whose clip could not be added is deleted again.
//!
//! The audio callback never allocates: it mixes to mono into chunks the UI thread prepares ahead
//! ([`refill`]), and drops samples (and says so) if the UI falls behind. A take is capped at
//! [`MAX_TAKE_SECONDS`] at the device's rate and stops by itself there; a device that fails
//! mid-take stops it with a message.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tooncraft_engine::Command;

use crate::app::ToonApp;

/// Longest take, seconds.
pub const MAX_TAKE_SECONDS: usize = 600;
/// Samples per chunk of a take.
const CHUNK: usize = 16_384;
/// Empty chunks kept ready for the audio callback (about 1.4 s at 48 kHz).
const SPARE: usize = 4;
/// Seconds of nothing but silence before the take warns that the microphone may be blocked.
const SILENT_WARNING: f64 = 2.0;

/// The samples of the take being recorded, filled by the audio callback.
#[derive(Default)]
struct Captured {
    rate: u32,
    /// Filled chunks, the last one being filled.
    chunks: Vec<Vec<f32>>,
    /// Empty chunks with room for [`CHUNK`] samples, prepared by the UI thread.
    spare: Vec<Vec<f32>>,
    len: usize,
    /// Most samples of the take ([`MAX_TAKE_SECONDS`] at `rate`).
    cap: usize,
    /// Loudest sample since the meter last read it.
    peak: f32,
    /// A sample that was not silence arrived.
    heard: bool,
    /// The take reached its cap.
    full: bool,
    /// Samples were dropped because no chunk was ready.
    overrun: bool,
    /// The device failed.
    failed: Option<String>,
}

impl Captured {
    fn new(rate: u32) -> Self {
        let rate = rate.max(1);
        let cap = MAX_TAKE_SECONDS * rate as usize;
        let mut c = Captured { rate, cap, ..Default::default() };
        // room for every chunk pointer of the longest take, so pushing a chunk never reallocates
        c.chunks.reserve(cap / CHUNK + 2);
        c.spare = (0..SPARE).map(|_| Vec::with_capacity(CHUNK)).collect();
        c
    }

    /// Append interleaved frames of `channels` channels, mixed to mono. Non-finite samples (a
    /// broken driver) are silence. Never allocates.
    fn push(&mut self, data: &[f32], channels: usize) {
        let channels = channels.max(1);
        for frame in data.chunks(channels) {
            if self.len >= self.cap {
                self.full = true;
                return;
            }
            if self.chunks.last().is_none_or(|c| c.len() >= CHUNK) {
                match self.spare.pop() {
                    Some(c) if self.chunks.len() < self.chunks.capacity() => self.chunks.push(c),
                    Some(c) => {
                        self.spare.push(c);
                        self.overrun = true;
                        return;
                    }
                    None => {
                        self.overrun = true;
                        return;
                    }
                }
            }
            let s = frame.iter().map(|s| if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 }).sum::<f32>() / frame.len().max(1) as f32;
            self.peak = self.peak.max(s.abs());
            self.heard |= s != 0.0;
            if let Some(c) = self.chunks.last_mut() {
                c.push(s);
                self.len += 1;
            }
        }
    }

    /// How many empty chunks to add so the callback has [`SPARE`] ready.
    fn wanted(&self) -> usize {
        SPARE.saturating_sub(self.spare.len())
    }

    /// The whole take, in order.
    fn take_samples(&mut self) -> Vec<f32> {
        let mut out = Vec::with_capacity(self.len);
        for c in self.chunks.drain(..) {
            out.extend_from_slice(&c);
        }
        self.len = 0;
        out
    }
}

fn lock(m: &Mutex<Captured>) -> std::sync::MutexGuard<'_, Captured> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Give the callback its empty chunks, allocated outside the lock.
fn refill(buf: &Mutex<Captured>) {
    let n = lock(buf).wanted();
    if n == 0 {
        return;
    }
    let fresh: Vec<Vec<f32>> = (0..n).map(|_| Vec::with_capacity(CHUNK)).collect();
    lock(buf).spare.extend(fresh);
}

struct Take {
    // Held only to keep the input running; dropping it stops the capture.
    #[cfg(not(test))]
    _stream: cpal::Stream,
    buf: Arc<Mutex<Captured>>,
    /// The shot frame the take starts at.
    start_frame: u32,
    /// The take started the shot playing (and stops it again).
    playing: bool,
    /// Warnings already given (silence, dropped samples).
    warned_silent: bool,
    warned_overrun: bool,
}

/// An input device in the picker: its stable id (what is matched when a take opens) and the
/// name shown for it.
#[derive(Clone, Debug, PartialEq)]
pub struct MicDevice {
    pub id: String,
    pub label: String,
}

/// Picker entries from `(id, name)` pairs: a name that more than one device shares gets the
/// device's id after it, so the entries stay distinguishable.
fn mic_devices(found: Vec<(String, String)>) -> Vec<MicDevice> {
    let shared = |name: &str| found.iter().filter(|(_, n)| n == name).count() > 1;
    found.iter().map(|(id, name)| MicDevice { id: id.clone(), label: if shared(name) { format!("{name} ({id})") } else { name.clone() } }).collect()
}

#[derive(Default)]
pub struct Mic {
    take: Option<Take>,
    /// The input device by its cpal id (`DeviceId`'s text form); `None` is the system's default.
    pub device: Option<String>,
    /// Play the shot while recording.
    pub play_along: bool,
    /// The input devices found when the list was last refreshed.
    pub devices: Vec<MicDevice>,
    /// The device list was read since the panel was first shown.
    listed: bool,
    /// The meter's level (0..1), falling slowly.
    pub level: f32,
    /// Where takes are written instead of beside the shot (tests).
    #[cfg(test)]
    pub folder: Option<PathBuf>,
}

/// What [`Mic::tick`] found.
enum Tick {
    Going,
    /// Stop the take and keep it, saying why.
    Stop(String),
    /// Tell the user something; the take goes on.
    Warn(String),
}

/// An input stream of samples of type `T`, converted to `f32` in parts of `part` samples.
#[cfg(not(test))]
fn input_converted<T, E>(
    dev: &cpal::Device,
    config: cpal::StreamConfig,
    cb: Arc<Mutex<Captured>>,
    channels: usize,
    part: usize,
    err: E,
) -> Result<cpal::Stream, cpal::Error>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
    E: FnMut(cpal::Error) + Send + 'static,
{
    use cpal::traits::DeviceTrait;
    let mut tmp: Vec<f32> = Vec::with_capacity(part);
    dev.build_input_stream(
        config,
        move |d: &[T], _: &_| {
            for p in d.chunks(part) {
                tmp.clear();
                tmp.extend(p.iter().map(|s| s.to_sample::<f32>()));
                lock(&cb).push(&tmp, channels);
            }
        },
        err,
        None,
    )
}

impl Mic {
    pub fn recording(&self) -> bool {
        self.take.is_some()
    }

    /// Seconds recorded so far.
    pub fn seconds(&self) -> f64 {
        self.take.as_ref().map_or(0.0, |t| {
            let c = lock(&t.buf);
            c.len as f64 / c.rate.max(1) as f64
        })
    }

    /// Look for the input devices again.
    pub fn refresh_devices(&mut self) {
        self.listed = true;
        #[cfg(not(test))]
        {
            use cpal::traits::{DeviceTrait, HostTrait};
            let found = cpal::default_host()
                .input_devices()
                .map(|ds| {
                    ds.filter_map(|d| {
                        let id = d.id().ok()?.to_string();
                        let name = d.description().map(|x| x.name().to_string()).unwrap_or_else(|_| id.clone());
                        Some((id, name))
                    })
                    .take(64)
                    .collect()
                })
                .unwrap_or_default();
            self.devices = mic_devices(found);
        }
    }

    #[cfg(not(test))]
    fn open(&self) -> Result<(cpal::Stream, Arc<Mutex<Captured>>), String> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        let host = cpal::default_host();
        let dev = match &self.device {
            Some(id) => host.input_devices().map_err(|e| e.to_string())?.find(|d| d.id().is_ok_and(|i| i.to_string() == *id)).ok_or_else(|| {
                let name = self.devices.iter().find(|d| d.id == *id).map_or(id.as_str(), |d| d.label.as_str());
                tlf!("The microphone {name} is not connected", name = name).to_string()
            })?,
            None => host.default_input_device().ok_or_else(|| tl!("No microphone found").to_string())?,
        };
        let cfg = dev.default_input_config().map_err(|e| e.to_string())?;
        let channels = cfg.channels().max(1) as usize;
        let buf = Arc::new(Mutex::new(Captured::new(cfg.sample_rate())));
        let config: cpal::StreamConfig = cfg.into();
        let failed = buf.clone();
        // the device went away or failed: the UI ends the take with this message
        let err = move |e: cpal::Error| {
            log::warn!("microphone: {e}");
            lock(&failed).failed = Some(e.to_string());
        };
        // conversion buffers made once here, so the callback only reuses them; longer callbacks
        // are converted in parts of this size
        let part = (1usize << 15) / channels * channels;
        let cb = buf.clone();
        let stream = match cfg.sample_format() {
            cpal::SampleFormat::F32 => dev.build_input_stream(config, move |d: &[f32], _: &_| lock(&cb).push(d, channels), err, None),
            cpal::SampleFormat::I16 => {
                let mut tmp = Vec::with_capacity(part);
                dev.build_input_stream(
                    config,
                    move |d: &[i16], _: &_| {
                        for p in d.chunks(part) {
                            tmp.clear();
                            tmp.extend(p.iter().map(|s| *s as f32 / 32768.0));
                            lock(&cb).push(&tmp, channels);
                        }
                    },
                    err,
                    None,
                )
            }
            cpal::SampleFormat::U16 => {
                let mut tmp = Vec::with_capacity(part);
                dev.build_input_stream(
                    config,
                    move |d: &[u16], _: &_| {
                        for p in d.chunks(part) {
                            tmp.clear();
                            tmp.extend(p.iter().map(|s| (*s as f32 - 32768.0) / 32768.0));
                            lock(&cb).push(&tmp, channels);
                        }
                    },
                    err,
                    None,
                )
            }
            // cpal 0.18 prefers the widest format a device offers, so these can now be the default
            cpal::SampleFormat::I24 => input_converted::<cpal::I24, _>(&dev, config, cb, channels, part, err),
            cpal::SampleFormat::I32 => input_converted::<i32, _>(&dev, config, cb, channels, part, err),
            cpal::SampleFormat::F64 => input_converted::<f64, _>(&dev, config, cb, channels, part, err),
            f => return Err(tlf!("The microphone gives an unsupported sample format ({format})", format = format!("{f:?}")).to_string()),
        }
        .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok((stream, buf))
    }

    /// Start a take at shot frame `frame`.
    fn start(&mut self, frame: u32) -> Result<(), String> {
        if self.take.is_some() {
            return Ok(());
        }
        #[cfg(not(test))]
        let (stream, buf) = self.open()?;
        #[cfg(test)]
        let buf = Arc::new(Mutex::new(Captured::new(48_000)));
        self.level = 0.0;
        self.take = Some(Take {
            #[cfg(not(test))]
            _stream: stream,
            buf,
            start_frame: frame,
            playing: false,
            warned_silent: false,
            warned_overrun: false,
        });
        Ok(())
    }

    /// Feed the take as a microphone's callback would (tests have no sound device).
    #[cfg(test)]
    pub fn feed(&mut self, samples: &[f32]) {
        if let Some(t) = &self.take {
            for part in samples.chunks(1024) {
                refill(&t.buf);
                lock(&t.buf).push(part, 1);
            }
        }
    }

    /// Make the device fail as an unplugged microphone would (tests).
    #[cfg(test)]
    pub fn fail(&mut self, why: &str) {
        if let Some(t) = &self.take {
            lock(&t.buf).failed = Some(why.into());
        }
    }

    /// Update the meter, top the chunks up and look for the end of the take.
    fn tick(&mut self) -> Tick {
        let Some(t) = &mut self.take else { return Tick::Going };
        refill(&t.buf);
        let mut c = lock(&t.buf);
        self.level = (self.level * 0.85).max(c.peak.min(1.0));
        c.peak = 0.0;
        if let Some(e) = c.failed.take() {
            return Tick::Stop(tlf!("The microphone stopped: {error}", error = e).to_string());
        }
        if c.full {
            return Tick::Stop(tlf!("The recording reached {minutes} minutes and was stopped", minutes = MAX_TAKE_SECONDS / 60).to_string());
        }
        if c.overrun && !t.warned_overrun {
            t.warned_overrun = true;
            return Tick::Warn(tl!("Some of the recording was lost: the computer was too busy").to_string());
        }
        let secs = c.len as f64 / c.rate.max(1) as f64;
        if !c.heard && secs >= SILENT_WARNING && !t.warned_silent {
            t.warned_silent = true;
            return Tick::Warn(
                tl!("The microphone gives only silence: check it is on, and that ToonCraft may use it (on macOS: System Settings, Privacy & Security, Microphone)")
                    .to_string(),
            );
        }
        Tick::Going
    }

    /// Stop the take: its rate and mono samples, the start frame and whether it played the shot.
    fn stop(&mut self) -> Option<(u32, Vec<f32>, u32, bool)> {
        let t = self.take.take()?;
        let mut c = lock(&t.buf);
        let samples = c.take_samples();
        self.level = 0.0;
        Some((c.rate.max(1), samples, t.start_frame, t.playing))
    }
}

/// The folder takes of this shot go to.
fn takes_folder(app: &ToonApp) -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(f) = &app.mic.folder {
        return Some(f.clone());
    }
    match &app.path {
        Some(p) => {
            let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "shot".into());
            p.parent().map(|d| d.join(format!("{stem} takes")))
        }
        None => crate::keys::overrides_path().and_then(|p| p.parent().map(|d| d.join("recordings"))),
    }
}

/// A file name in `dir` not taken yet, from the local time.
fn take_path(dir: &std::path::Path) -> PathBuf {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let first = dir.join(format!("voice-{stamp}.wav"));
    if !first.exists() {
        return first;
    }
    (2..1000).map(|n| dir.join(format!("voice-{stamp}-{n}.wav"))).find(|p| !p.exists()).unwrap_or(first)
}

/// Start recording at the current frame, or stop and add the take to the shot.
pub fn toggle(app: &mut ToonApp) {
    if app.mic.recording() {
        finish(app);
        return;
    }
    let frame = app.frame;
    match app.mic.start(frame) {
        Ok(()) => {
            if app.mic.play_along && !app.playback.playing {
                let (start, end) = crate::timeline_extras::play_span(app);
                crate::timeline_extras::play_range(app, frame, start, end);
                if let Some(t) = &mut app.mic.take {
                    t.playing = true;
                }
            }
            app.set_status(tlf!("Recording from frame {frame}…", frame = frame + 1));
        }
        Err(e) => app.set_status(tlf!("Cannot record: {error}", error = e)),
    }
}

fn stop_playback(app: &mut ToonApp, playing: bool) {
    if playing && app.playback.playing {
        app.playback.stop();
        app.sound.stop();
    }
}

/// Drop the take without saving it.
pub fn cancel(app: &mut ToonApp) {
    if let Some((_, _, _, playing)) = app.mic.stop() {
        stop_playback(app, playing);
        app.set_status(tl!("Recording cancelled"));
    }
}

/// Stop the take, write it and add it as a clip on the next free track.
pub fn finish(app: &mut ToonApp) {
    let Some((rate, samples, start, playing)) = app.mic.stop() else { return };
    stop_playback(app, playing);
    if samples.is_empty() {
        app.set_status(tl!("Nothing was recorded"));
        return;
    }
    let pcm = tooncraft_engine::audio::Pcm { rate, channels: vec![samples] };
    let result = (|| -> Result<PathBuf, String> {
        let dir = takes_folder(app).ok_or_else(|| tl!("There is no folder to keep the recording in").to_string())?;
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let path = take_path(&dir);
        let bytes = tooncraft_engine::audio::wav(&pcm)?;
        craft_atomic::atomic_write(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(path)
    })();
    match result {
        Ok(path) => {
            let track = app.engine.project.sounds.iter().map(|s| s.track + 1).max().unwrap_or(0);
            let secs = pcm.seconds();
            if app.run(Command::AddSound { path: path.to_string_lossy().into_owned(), offset: start as i32, track }) {
                app.set_status(tlf!("Recorded {seconds} s into {file}", seconds = format!("{secs:.1}"), file = path.display()));
            } else {
                // the clip was refused (the status bar says why): no take without its clip
                let _ = std::fs::remove_file(&path);
            }
        }
        Err(e) => app.set_status(tlf!("The recording was not saved: {error}", error = e)),
    }
}

/// Keep the meter moving while recording, and end the take when it must end.
pub fn tick(app: &mut ToonApp, ctx: &egui::Context) {
    if !app.mic.recording() {
        return;
    }
    match app.mic.tick() {
        Tick::Going => {}
        Tick::Warn(w) => app.set_status(w),
        Tick::Stop(why) => {
            finish(app);
            app.set_status(why);
            return;
        }
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(50));
}

/// The record controls of the Sound panel.
pub fn controls(app: &mut ToonApp, ui: &mut egui::Ui) {
    if !app.mic.listed {
        app.mic.refresh_devices();
    }
    if app.mic.recording() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        cancel(app);
    }
    ui.horizontal_wrapped(|ui| {
        let label = if app.mic.recording() { tl!("Stop Recording") } else { tl!("Record Voice") };
        if ui.button(label).on_hover_text(tl!("Record from the microphone, starting at the current frame")).clicked() {
            toggle(app);
        }
        if app.mic.recording() {
            if ui.button(tl!("Cancel Take")).on_hover_text(tl!("Drop this take without saving it (Escape)")).clicked() {
                cancel(app);
            }
            ui.label(tlf!("{seconds} s", seconds = format!("{:.1}", app.mic.seconds())));
            let meter = egui::ProgressBar::new(app.mic.level).desired_width(120.0);
            ui.add(meter).on_hover_text(tl!("Input level"));
        } else {
            ui.checkbox(&mut app.mic.play_along, tl!("Play the shot while recording"));
        }
    });
    if !app.mic.recording() {
        ui.horizontal(|ui| {
            let l = ui.label(tl!("Microphone"));
            let current = match &app.mic.device {
                Some(id) => app.mic.devices.iter().find(|d| d.id == *id).map_or_else(|| id.clone(), |d| d.label.clone()),
                None => tl!("System default").to_string(),
            };
            let r = egui::ComboBox::from_id_salt("mic-device").selected_text(current).show_ui(ui, |ui| {
                if ui.selectable_label(app.mic.device.is_none(), tl!("System default")).clicked() {
                    app.mic.device = None;
                }
                for d in app.mic.devices.clone() {
                    if ui.selectable_label(app.mic.device.as_deref() == Some(d.id.as_str()), &d.label).clicked() {
                        app.mic.device = Some(d.id);
                    }
                }
            });
            if r.response.labelled_by(l.id).clicked() {
                app.mic.refresh_devices();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_labels_stay_distinct() {
        let found = vec![
            ("alsa:hw:CARD=PCH,DEV=0".to_string(), "HDA Intel PCH".to_string()),
            ("alsa:front:CARD=PCH,DEV=0".to_string(), "HDA Intel PCH".to_string()),
            ("alsa:hw:CARD=USB,DEV=0".to_string(), "USB Mic".to_string()),
        ];
        let d = mic_devices(found);
        assert_eq!(d[0].label, "HDA Intel PCH (alsa:hw:CARD=PCH,DEV=0)");
        assert_eq!(d[1].label, "HDA Intel PCH (alsa:front:CARD=PCH,DEV=0)");
        assert_eq!(d[2], MicDevice { id: "alsa:hw:CARD=USB,DEV=0".to_string(), label: "USB Mic".to_string() });
    }

    #[test]
    fn a_take_is_mixed_to_mono_cleaned_and_capped() {
        let buf = Mutex::new(Captured::new(8));
        lock(&buf).push(&[0.5, -0.5, 1.0, 1.0, f32::NAN, 0.2, 9.0, 9.0], 2);
        let mut c = lock(&buf);
        assert!((c.peak - 1.0).abs() < 1e-6);
        assert_eq!(c.take_samples(), vec![0.0, 1.0, 0.1, 1.0]);
        let mut c = Captured::new(8);
        c.cap = 4;
        c.push(&[0.1, 0.2, 0.3, 0.4, 0.5], 1);
        assert_eq!(c.len, 4);
        assert!(c.full, "the cap stops the take");
        assert_eq!(Captured::new(96_000).cap, 96_000 * MAX_TAKE_SECONDS, "the cap is ten minutes at any rate");
    }

    #[test]
    fn the_callback_never_grows_a_buffer_and_says_when_it_ran_out() {
        let mut c = Captured::new(48_000);
        let ptrs: Vec<usize> = c.spare.iter().map(|v| v.as_ptr() as usize).collect();
        let outer = c.chunks.capacity();
        c.push(&vec![0.25; CHUNK * SPARE], 1);
        assert_eq!(c.len, CHUNK * SPARE);
        assert!(!c.overrun);
        assert_eq!(c.chunks.capacity(), outer, "the chunk list was not reallocated");
        assert!(c.chunks.iter().all(|ch| ch.capacity() == CHUNK && ptrs.contains(&(ch.as_ptr() as usize))), "only the prepared chunks were used");
        // no chunk ready: samples are dropped, not allocated for
        c.push(&[0.5; 10], 1);
        assert!(c.overrun);
        assert_eq!(c.len, CHUNK * SPARE);
        assert_eq!(c.wanted(), SPARE);
        let buf = Mutex::new(c);
        refill(&buf);
        lock(&buf).push(&[0.5; 10], 1);
        assert_eq!(lock(&buf).len, CHUNK * SPARE + 10);
    }

    #[test]
    fn take_names_do_not_overwrite() {
        struct Rm(PathBuf);
        impl Drop for Rm {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let dir = std::env::temp_dir().join(format!("tooncraft-mic-names-{}", std::process::id()));
        let _rm = Rm(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let a = take_path(&dir);
        std::fs::write(&a, b"x").unwrap();
        let b = take_path(&dir);
        assert_ne!(a, b);
    }
}
