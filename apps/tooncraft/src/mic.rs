//! Voice recording from a microphone (cpal input). A take starts at the current frame; when it
//! stops, it is written as a WAV file next to the shot (`<shot> takes/voice-<time>.wav`, or the
//! user's `recordings` folder for an unsaved shot) and added as a new sound clip starting at that
//! frame, as one undo step ([`Command::AddSound`]). The shot can play while the take runs so the
//! voice can be timed against the picture.
//!
//! The take is mixed to mono in the audio callback and capped at [`MAX_TAKE_SAMPLES`] samples (ten
//! minutes at 48 kHz) so a forgotten recording cannot fill the memory; the take stops by itself at
//! the cap and says so.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tooncraft_engine::Command;

use crate::app::ToonApp;

/// Most samples one take keeps (ten minutes of 48 kHz mono, 110 MB).
pub const MAX_TAKE_SAMPLES: usize = 48_000 * 600;

/// The samples of the take being recorded, filled by the audio callback.
#[derive(Default)]
struct Captured {
    rate: u32,
    samples: Vec<f32>,
    /// Loudest sample since the meter last read it.
    peak: f32,
    /// The take reached [`MAX_TAKE_SAMPLES`].
    full: bool,
}

impl Captured {
    /// Append interleaved frames of `channels` channels, mixed to mono. Non-finite samples
    /// (a broken driver) are silence.
    fn push(&mut self, data: &[f32], channels: usize) {
        let channels = channels.max(1);
        for frame in data.chunks(channels) {
            if self.samples.len() >= MAX_TAKE_SAMPLES {
                self.full = true;
                return;
            }
            let s = frame.iter().map(|s| if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 }).sum::<f32>() / frame.len().max(1) as f32;
            self.peak = self.peak.max(s.abs());
            self.samples.push(s);
        }
    }
}

fn lock(m: &Mutex<Captured>) -> std::sync::MutexGuard<'_, Captured> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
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
}

#[derive(Default)]
pub struct Mic {
    take: Option<Take>,
    /// The input device by name; `None` is the system's default.
    pub device: Option<String>,
    /// Play the shot while recording.
    pub play_along: bool,
    /// The input devices found when the list was last refreshed.
    pub devices: Vec<String>,
    /// The meter's level (0..1), falling slowly.
    pub level: f32,
    /// Where takes are written instead of beside the shot (tests).
    #[cfg(test)]
    pub folder: Option<PathBuf>,
}

impl Mic {
    pub fn recording(&self) -> bool {
        self.take.is_some()
    }

    /// Seconds recorded so far.
    pub fn seconds(&self) -> f64 {
        self.take.as_ref().map_or(0.0, |t| {
            let c = lock(&t.buf);
            c.samples.len() as f64 / c.rate.max(1) as f64
        })
    }

    /// Look for the input devices again.
    pub fn refresh_devices(&mut self) {
        #[cfg(not(test))]
        {
            use cpal::traits::{DeviceTrait, HostTrait};
            self.devices = cpal::default_host()
                .input_devices()
                .map(|ds| ds.filter_map(|d| d.name().ok()).take(64).collect())
                .unwrap_or_default();
        }
    }

    #[cfg(not(test))]
    fn open(&self, buf: Arc<Mutex<Captured>>) -> Result<cpal::Stream, String> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        let host = cpal::default_host();
        let dev = match &self.device {
            Some(name) => host
                .input_devices()
                .map_err(|e| e.to_string())?
                .find(|d| d.name().is_ok_and(|n| &n == name))
                .ok_or_else(|| tlf!("The microphone {name} is not connected", name = name).to_string())?,
            None => host.default_input_device().ok_or_else(|| tl!("No microphone found").to_string())?,
        };
        let cfg = dev.default_input_config().map_err(|e| e.to_string())?;
        let channels = cfg.channels().max(1) as usize;
        lock(&buf).rate = cfg.sample_rate().0.max(1);
        let config: cpal::StreamConfig = cfg.clone().into();
        let err = |e: cpal::StreamError| log::warn!("microphone: {e}");
        let stream = match cfg.sample_format() {
            cpal::SampleFormat::F32 => dev.build_input_stream(&config, move |d: &[f32], _: &_| lock(&buf).push(d, channels), err, None),
            cpal::SampleFormat::I16 => {
                let mut tmp = Vec::new();
                dev.build_input_stream(
                    &config,
                    move |d: &[i16], _: &_| {
                        tmp.clear();
                        tmp.extend(d.iter().map(|s| *s as f32 / 32768.0));
                        lock(&buf).push(&tmp, channels);
                    },
                    err,
                    None,
                )
            }
            cpal::SampleFormat::U16 => {
                let mut tmp = Vec::new();
                dev.build_input_stream(
                    &config,
                    move |d: &[u16], _: &_| {
                        tmp.clear();
                        tmp.extend(d.iter().map(|s| (*s as f32 - 32768.0) / 32768.0));
                        lock(&buf).push(&tmp, channels);
                    },
                    err,
                    None,
                )
            }
            f => return Err(tlf!("The microphone gives an unsupported sample format ({format})", format = format!("{f:?}")).to_string()),
        }
        .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(stream)
    }

    /// Start a take at shot frame `frame`.
    fn start(&mut self, frame: u32) -> Result<(), String> {
        if self.take.is_some() {
            return Ok(());
        }
        let buf = Arc::new(Mutex::new(Captured::default()));
        #[cfg(not(test))]
        let stream = self.open(buf.clone())?;
        #[cfg(test)]
        {
            lock(&buf).rate = 48_000;
        }
        self.level = 0.0;
        self.take = Some(Take {
            #[cfg(not(test))]
            _stream: stream,
            buf,
            start_frame: frame,
            playing: false,
        });
        Ok(())
    }

    /// Feed the take as a microphone would (tests have no sound device).
    #[cfg(test)]
    pub fn feed(&mut self, rate: u32, samples: &[f32]) {
        if let Some(t) = &self.take {
            let mut c = lock(&t.buf);
            c.rate = rate;
            c.push(samples, 1);
        }
    }

    /// Update the meter; true when the take reached its cap and must stop.
    fn tick(&mut self) -> bool {
        let Some(t) = &self.take else { return false };
        let mut c = lock(&t.buf);
        self.level = (self.level * 0.85).max(c.peak.min(1.0));
        c.peak = 0.0;
        c.full
    }

    /// Stop the take: its rate and mono samples, the start frame and whether it played the shot.
    fn stop(&mut self) -> Option<(u32, Vec<f32>, u32, bool)> {
        let t = self.take.take()?;
        let mut c = lock(&t.buf);
        let samples = std::mem::take(&mut c.samples);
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

/// Stop the take, write it and add it as a clip on the next free track.
pub fn finish(app: &mut ToonApp) {
    let Some((rate, samples, start, playing)) = app.mic.stop() else { return };
    if playing && app.playback.playing {
        app.playback.stop();
        app.sound.stop();
    }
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
            }
        }
        Err(e) => app.set_status(tlf!("The recording was not saved: {error}", error = e)),
    }
}

/// Keep the meter moving while recording, and stop at the cap.
pub fn tick(app: &mut ToonApp, ctx: &egui::Context) {
    if !app.mic.recording() {
        return;
    }
    if app.mic.tick() {
        finish(app);
        app.set_status(tl!("The recording reached ten minutes and was stopped"));
        return;
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(50));
}

/// The record controls of the Sound panel.
pub fn controls(app: &mut ToonApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        let label = if app.mic.recording() { tl!("Stop Recording") } else { tl!("Record Voice") };
        if ui.button(label).on_hover_text(tl!("Record from the microphone, starting at the current frame")).clicked() {
            toggle(app);
        }
        if app.mic.recording() {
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
            let current = app.mic.device.clone().unwrap_or_else(|| tl!("System default").to_string());
            let r = egui::ComboBox::from_id_salt("mic-device").selected_text(current).show_ui(ui, |ui| {
                if ui.selectable_label(app.mic.device.is_none(), tl!("System default")).clicked() {
                    app.mic.device = None;
                }
                for d in app.mic.devices.clone() {
                    if ui.selectable_label(app.mic.device.as_deref() == Some(d.as_str()), &d).clicked() {
                        app.mic.device = Some(d);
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
    fn a_take_is_mixed_to_mono_cleaned_and_capped() {
        let mut c = Captured::default();
        c.push(&[0.5, -0.5, 1.0, 1.0, f32::NAN, 0.2, 9.0, 9.0], 2);
        assert_eq!(c.samples, vec![0.0, 1.0, 0.1, 1.0]);
        assert!((c.peak - 1.0).abs() < 1e-6);
        let mut c = Captured { samples: vec![0.0; MAX_TAKE_SAMPLES - 1], ..Default::default() };
        c.push(&[0.1, 0.2, 0.3], 1);
        assert_eq!(c.samples.len(), MAX_TAKE_SAMPLES);
        assert!(c.full, "the cap stops the take");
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
