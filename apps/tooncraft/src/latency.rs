//! End-to-end stroke latency: from a pen sample reaching the app to the GPU having finished the
//! frame that shows it.
//!
//! The canvas marks when the input of a frame's stroke samples arrived ([`Latency::input`]): the
//! tablet reader's own time for a pen reading, otherwise the moment the frame began handling its
//! input. At the start of the next frame the frame that drew them has been submitted, so a GPU
//! "work done" callback registered then fires when that frame has finished on the GPU
//! ([`Latency::frame`]). The GPU only runs such callbacks when it is polled, so a [`Poller`] thread
//! waits on the device right after the callback is registered: the measurement ends when the GPU
//! finishes, not when the next frame happens to poll. What remains to the light leaving the screen is the display's scan-out and
//! the compositor (at most one refresh plus the compositor's own delay), which only a camera can
//! measure.
//!
//! `--bench-latency SECONDS` draws a stroke by itself, one sample per frame, and prints the
//! figures.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Most measurements kept (a few seconds of drawing at 240 Hz).
pub const KEEP: usize = 2048;

/// An input older than this when its frame is handed to the GPU is dropped, not measured: the
/// app was idle in between (a pen held still stops the redraws), so the gap is not latency.
pub const STALE_MS: f64 = 250.0;

/// A callback for when the work submitted so far is done on the GPU.
pub type Done = Box<dyn FnOnce() + Send>;

#[derive(Default)]
pub struct Latency {
    /// When the input of the frame being built arrived (the earliest stroke sample).
    pending: Option<Instant>,
    /// Finished measurements in milliseconds, newest last, written by the GPU callback.
    done: Arc<Mutex<VecDeque<f64>>>,
}

/// Mean, median, 99th percentile and count of the kept measurements, in milliseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Summary {
    pub mean: f64,
    pub median: f64,
    pub p99: f64,
    pub count: usize,
}

impl Latency {
    /// A stroke sample whose input arrived at `at` was applied in this frame.
    pub fn input(&mut self, at: Instant) {
        self.pending = Some(self.pending.map_or(at, |p| p.min(at)));
    }

    /// Call at the start of every frame. The frame before it has been submitted to the GPU since
    /// the last call; `on_submitted` registers a callback for when that work is done (the GPU
    /// queue's), or is `None` without a GPU (tests), where nothing is measured. Returns whether a
    /// callback was registered.
    pub fn frame(&mut self, on_submitted: Option<&dyn Fn(Done)>) -> bool {
        let Some(at) = self.pending.take() else { return false };
        let Some(register) = on_submitted else { return false };
        if at.elapsed().as_secs_f64() * 1000.0 > STALE_MS {
            return false;
        }
        let done = self.done.clone();
        register(Box::new(move || record(&done, at.elapsed().as_secs_f64() * 1000.0)));
        true
    }

    /// The kept measurements, or `None` before the first.
    pub fn summary(&self) -> Option<Summary> {
        let mut v: Vec<f64> = match self.done.lock() {
            Ok(g) => g.iter().copied().collect(),
            Err(p) => p.into_inner().iter().copied().collect(),
        };
        summarize(&mut v)
    }

    /// The newest measurement in milliseconds.
    pub fn last(&self) -> Option<f64> {
        match self.done.lock() {
            Ok(g) => g.back().copied(),
            Err(p) => p.into_inner().back().copied(),
        }
    }

    /// Forget every measurement (the bench starts clean).
    pub fn clear(&mut self) {
        self.pending = None;
        match self.done.lock() {
            Ok(mut g) => g.clear(),
            Err(p) => p.into_inner().clear(),
        }
    }
}

/// A thread that runs `wait` (a blocking wait on the GPU device) each time it is woken, so the
/// device's callbacks run as soon as its work is done. It ends when the poller is dropped.
pub struct Poller {
    /// Holds one wake at most: a wake sent while one is waiting is covered by the same wait.
    wake: std::sync::mpsc::SyncSender<()>,
}

impl Poller {
    /// `None` when the system cannot start a thread (then nothing is waited for: the callbacks
    /// run at the device's next poll, a little later).
    pub fn start(wait: impl Fn() + Send + 'static) -> Option<Poller> {
        let (wake, rx) = std::sync::mpsc::sync_channel::<()>(1);
        std::thread::Builder::new()
            .name("tooncraft-latency".into())
            .spawn(move || {
                while rx.recv().is_ok() {
                    wait();
                }
            })
            .ok()?;
        Some(Poller { wake })
    }

    /// Never blocks: when a wake is already queued, this one is dropped (the queued one waits
    /// for every submission so far).
    pub fn wake(&self) {
        let _ = self.wake.try_send(());
    }
}

fn record(done: &Mutex<VecDeque<f64>>, ms: f64) {
    if !ms.is_finite() {
        return;
    }
    let mut g = match done.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    if g.len() >= KEEP {
        g.pop_front();
    }
    g.push_back(ms);
}

fn summarize(v: &mut [f64]) -> Option<Summary> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let pct = |p: f64| v.get(((v.len() - 1) as f64 * p).round() as usize).copied().unwrap_or(0.0);
    Some(Summary { mean: v.iter().sum::<f64>() / v.len() as f64, median: pct(0.5), p99: pct(0.99), count: v.len() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_measures_from_the_earliest_input_once_its_gpu_work_is_done() {
        let mut l = Latency::default();
        let early = Instant::now();
        std::thread::sleep(std::time::Duration::from_millis(3));
        l.input(Instant::now());
        l.input(early);
        // the callbacks the "GPU" was given, run later as the queue would
        let queued: std::cell::RefCell<Vec<Done>> = Default::default();
        let register = |f: Done| queued.borrow_mut().push(f);
        assert!(l.frame(Some(&register)));
        assert_eq!(queued.borrow().len(), 1);
        assert_eq!(l.summary(), None, "nothing until the GPU is done");
        std::thread::sleep(std::time::Duration::from_millis(2));
        for f in queued.borrow_mut().drain(..) {
            f();
        }
        let s = l.summary().unwrap_or_default();
        assert_eq!(s.count, 1);
        assert!(s.mean >= 5.0, "from the earliest input: {s:?}");
        // a frame with no stroke input measures nothing
        assert!(!l.frame(Some(&register)));
        assert!(queued.borrow().is_empty());
        // without a GPU nothing is measured, and the input is not carried over
        l.input(Instant::now());
        l.frame(None);
        l.frame(Some(&register));
        assert!(queued.borrow().is_empty());
    }

    #[test]
    fn the_poller_waits_each_time_it_is_woken_and_ends_when_dropped() {
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let tx = std::sync::Mutex::new(tx);
        let p = Poller::start(move || {
            if let Ok(t) = tx.lock() {
                let _ = t.send(());
            }
        });
        let Some(p) = p else { return }; // no threads on this system: nothing to test
        p.wake();
        assert!(rx.recv_timeout(std::time::Duration::from_secs(5)).is_ok());
        drop(p);
        // the thread ends with the poller: its sender goes, so the channel disconnects
        assert!(matches!(rx.recv_timeout(std::time::Duration::from_secs(5)), Err(std::sync::mpsc::RecvTimeoutError::Disconnected)));
    }

    #[test]
    fn an_input_left_waiting_while_the_app_was_idle_is_not_measured() {
        let mut l = Latency::default();
        let queued: std::cell::RefCell<Vec<Done>> = Default::default();
        let register = |f: Done| queued.borrow_mut().push(f);
        // the pen was held still: no redraw for longer than the stale limit
        let at = Instant::now().checked_sub(std::time::Duration::from_millis(STALE_MS as u64 + 50)).unwrap_or_else(Instant::now);
        l.input(at);
        assert!(!l.frame(Some(&register)), "nothing is registered for it");
        for f in queued.borrow_mut().drain(..) {
            f();
        }
        assert_eq!(l.summary(), None, "seconds of idle are not latency");
        assert_eq!(l.last(), None);
    }

    #[test]
    fn many_wakes_do_not_pile_up() {
        // each wait says it started, then holds at the gate until the test lets it go
        let (started, waits) = std::sync::mpsc::channel::<()>();
        let started = std::sync::Mutex::new(started);
        let gate = std::sync::Arc::new(std::sync::Barrier::new(2));
        let g = gate.clone();
        let Some(p) = Poller::start(move || {
            if let Ok(t) = started.lock() {
                let _ = t.send(());
            }
            g.wait();
        }) else {
            return; // no threads on this system: nothing to test
        };
        let secs = |n| std::time::Duration::from_secs(n);
        p.wake();
        assert!(waits.recv_timeout(secs(5)).is_ok(), "the first wait started");
        // while it waits, a thousand wakes: one is queued, the rest are dropped without blocking
        for _ in 0..1000 {
            p.wake();
        }
        gate.wait();
        assert!(waits.recv_timeout(secs(5)).is_ok(), "the queued wake gives one more wait");
        gate.wait();
        assert!(waits.recv_timeout(std::time::Duration::from_millis(300)).is_err(), "and no more");
        drop(p);
    }

    #[test]
    fn the_kept_measurements_are_capped_and_summarized() {
        let l = Latency::default();
        for i in 0..(KEEP + 100) {
            record(&l.done, i as f64);
        }
        record(&l.done, f64::NAN);
        let s = l.summary().unwrap_or_default();
        assert_eq!(s.count, KEEP);
        assert_eq!(l.last(), Some((KEEP + 99) as f64));
        assert!(s.p99 > s.median && s.median > 100.0);
        assert_eq!(summarize(&mut []), None);
    }
}
