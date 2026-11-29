//! Effects on another device (the GPU): the seam.
//!
//! Two heavy passes can run on an [`Accelerator`]: the blur of a whole picture (soft blur, glow,
//! light wrap, smooth lines) and lookup tables (levels, tone curve). Blurs of a single alpha
//! plane (drop shadow, outline and the other shape effects) stay on the CPU. With none
//! installed, or when one declines a picture, the CPU code runs as before. The CPU code is the
//! oracle: [`install_checked`] runs an accelerator over a fixed set of pictures and installs it
//! only when every result is within [`BLUR_TOLERANCE`] / [`LUT_TOLERANCE`] of the CPU's.
//!
//! **The blur is ToonCraft's own:** three box passes per axis with the radii [`box_radii`] gives
//! (an almost-Gaussian), not a true Gaussian kernel. A true Gaussian differs from it
//! (tens of levels on fine detail and at small or very large radii; the check refuses one), so an
//! accelerator that blurs that way is refused: exports must not depend on which machine made them.
//!
//! The GPU accelerator itself comes from craft-libs (`craft-gpu-filters`,
//! storytold/craft-libs#3384, not merged yet). Its `Lut` filter is this trait's `lut`; its blur
//! is a true Gaussian, so it needs a three-box mode (or ToonCraft a true Gaussian on the CPU too)
//! before it can be installed. When the pin moves, the bump adds one `impl Accelerator` in the
//! app and calls [`install_checked`] when the window's GPU device is ready; nothing in the
//! effects changes.

use std::sync::{Arc, RwLock};

use tooncraft_raster::RgbaImage;

/// Largest difference (0…255) of any channel a blur may have from the CPU's: rounding only (the
/// same three box passes, see [`box_radii`]).
pub const BLUR_TOLERANCE: u8 = 1;
/// Largest difference a lookup table may have (both round the same way, give or take one).
pub const LUT_TOLERANCE: u8 = 1;

/// Effect passes another device can run. Each works in place on a premultiplied RGBA picture
/// and returns false when it did nothing (too big, no device, a lost device): the CPU then runs.
pub trait Accelerator: Send + Sync {
    /// Its name, for the status bar and logs.
    fn name(&self) -> &str;
    /// The almost-Gaussian blur of standard deviation `sigma` pixels (always 0.3…[`crate::MAX_RADIUS`],
    /// and the picture's data always `width × height × 4` bytes: the effects check first):
    /// three box passes along the rows, then three along the columns, with the radii
    /// [`box_radii`] gives, each box the rounded mean of its window; pixels outside the picture
    /// are transparent.
    fn blur(&self, img: &mut RgbaImage, sigma: f32) -> bool;
    /// `table` on the straight red, green and blue of every pixel, alpha kept, premultiplied again.
    fn lut(&self, img: &mut RgbaImage, table: &[u8; 256]) -> bool;
}

/// The box radii of the three passes of the blur of standard deviation `sigma`.
pub fn box_radii(sigma: f32) -> [usize; 3] {
    crate::blur::box_radii(sigma)
}

static CURRENT: RwLock<Option<Arc<dyn Accelerator>>> = RwLock::new(None);

/// The installed accelerator, if any. (A lock poisoned by a panic elsewhere is still read: it
/// only ever holds a whole `Option`.)
pub fn current() -> Option<Arc<dyn Accelerator>> {
    CURRENT.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

fn set(a: Option<Arc<dyn Accelerator>>) {
    *CURRENT.write().unwrap_or_else(std::sync::PoisonError::into_inner) = a;
}

/// The installed accelerator's name.
pub fn installed() -> Option<String> {
    current().map(|a| a.name().to_string())
}

/// Stop using any accelerator (the CPU runs everything).
pub fn uninstall() {
    set(None);
}

/// Why an accelerator was not installed. `name` is the accelerator's, `pass` the check that
/// failed ("blur 2", "table 1").
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum Mismatch {
    /// A channel of check picture `picture` came out `diff` levels away from the CPU's.
    #[error("{name}: {pass} differs from the CPU by {diff} on picture {picture}")]
    Differs { name: String, pass: String, picture: usize, diff: u8 },
    /// The result has another width, height or byte count than the picture it was given.
    #[error("{name}: {pass} changed the picture's size")]
    Size { name: String, pass: String },
}

/// The pictures the check runs: a hard-edged square, a gradient fading out, half-covered
/// stripes; small enough to check in a moment.
fn corpus() -> Vec<RgbaImage> {
    let (w, h) = (48u32, 40u32);
    let mut a = RgbaImage::transparent(w, h);
    let mut b = RgbaImage::transparent(w, h);
    let mut c = RgbaImage::transparent(w, h);
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            if (12..30).contains(&x) && (10..26).contains(&y) {
                a.data[i..i + 4].copy_from_slice(&[200, 40, 20, 255]);
            }
            let alpha = (255 - x * 255 / w) as u8;
            b.data[i..i + 4].copy_from_slice(&tooncraft_raster::premultiply([(x * 5) as u8, (y * 6) as u8, 128, alpha]));
            if (x / 3) % 2 == 0 && y < h - 8 {
                c.data[i..i + 4].copy_from_slice(&tooncraft_raster::premultiply([30, 200, 90, 128]));
            }
        }
    }
    vec![a, b, c]
}

/// The tables the check runs: a levels-like stretch, an inversion and a steep curve.
fn tables() -> Vec<[u8; 256]> {
    let (mut stretch, mut invert, mut steep) = ([0u8; 256], [0u8; 256], [0u8; 256]);
    for i in 0..256usize {
        stretch[i] = (i.saturating_sub(30) * 255 / 190).min(255) as u8;
        invert[i] = (255 - i) as u8;
        steep[i] = if i < 128 { (i / 4) as u8 } else { (32 + (i - 128) * 223 / 127).min(255) as u8 };
    }
    vec![stretch, invert, steep]
}

/// The largest channel difference of two pictures of the same size.
fn diff(a: &RgbaImage, b: &RgbaImage) -> u8 {
    a.data.iter().zip(&b.data).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0)
}

fn compare(name: &str, pass: String, picture: usize, dev: &RgbaImage, cpu: &RgbaImage, tolerance: u8) -> Result<(), Mismatch> {
    if (dev.width, dev.height, dev.data.len()) != (cpu.width, cpu.height, cpu.data.len()) {
        return Err(Mismatch::Size { name: name.to_string(), pass });
    }
    let d = diff(dev, cpu);
    if d > tolerance {
        return Err(Mismatch::Differs { name: name.to_string(), pass, picture, diff: d });
    }
    Ok(())
}

/// Run `a` over the check pictures and compare with the CPU. A pass it declines is not a
/// mismatch (the CPU runs it then).
pub fn check(a: &dyn Accelerator) -> Result<(), Mismatch> {
    let name = a.name().to_string();
    for (pi, pic) in corpus().iter().enumerate() {
        // the smallest blur, small, middling, wider than the pictures, the largest
        for sigma in [0.3f32, 0.6, 2.0, 7.5, 60.0, crate::MAX_RADIUS] {
            let mut cpu = pic.clone();
            crate::blur::gaussian_cpu(&mut cpu, sigma);
            let mut dev = pic.clone();
            if a.blur(&mut dev, sigma) {
                compare(&name, format!("blur {sigma}"), pi, &dev, &cpu, BLUR_TOLERANCE)?;
            }
        }
        for (ti, table) in tables().iter().enumerate() {
            let mut cpu = pic.clone();
            crate::colour::lut_cpu(&mut cpu, table);
            let mut dev = pic.clone();
            if a.lut(&mut dev, table) {
                compare(&name, format!("table {ti}"), pi, &dev, &cpu, LUT_TOLERANCE)?;
            }
        }
    }
    Ok(())
}

/// [`check`] `a`, and install it when it agrees with the CPU (replacing any installed one).
pub fn install_checked(a: Arc<dyn Accelerator>) -> Result<(), Mismatch> {
    check(a.as_ref())?;
    set(Some(a));
    Ok(())
}

/// Blur on the installed accelerator; false when there is none or it declined.
pub(crate) fn try_blur(img: &mut RgbaImage, sigma: f32) -> bool {
    current().is_some_and(|a| a.blur(img, sigma))
}

/// A table on the installed accelerator; false when there is none or it declined.
pub(crate) fn try_lut(img: &mut RgbaImage, table: &[u8; 256]) -> bool {
    current().is_some_and(|a| a.lut(img, table))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Runs the CPU code itself and counts the calls (agrees with the CPU exactly).
    #[derive(Default)]
    struct Same {
        calls: AtomicUsize,
        decline: bool,
    }
    impl Accelerator for Same {
        fn name(&self) -> &str {
            "same"
        }
        fn blur(&self, img: &mut RgbaImage, sigma: f32) -> bool {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if !self.decline {
                crate::blur::gaussian_cpu(img, sigma);
            }
            !self.decline
        }
        fn lut(&self, img: &mut RgbaImage, table: &[u8; 256]) -> bool {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if !self.decline {
                crate::colour::lut_cpu(img, table);
            }
            !self.decline
        }
    }

    /// A broken device: blurs leave the picture as it was, tables shrink it.
    struct Broken;
    impl Accelerator for Broken {
        fn name(&self) -> &str {
            "broken"
        }
        fn blur(&self, _: &mut RgbaImage, _: f32) -> bool {
            true
        }
        fn lut(&self, img: &mut RgbaImage, _: &[u8; 256]) -> bool {
            img.data.truncate(4);
            true
        }
    }

    /// Declines blurs; its tables are off by two.
    struct OffByTwo;
    impl Accelerator for OffByTwo {
        fn name(&self) -> &str {
            "off"
        }
        fn blur(&self, _: &mut RgbaImage, _: f32) -> bool {
            false
        }
        fn lut(&self, img: &mut RgbaImage, table: &[u8; 256]) -> bool {
            crate::colour::lut_cpu(img, table);
            img.data.iter_mut().for_each(|v| *v = v.saturating_add(2));
            true
        }
    }

    /// Shrinks every table result.
    struct Shrinks;
    impl Accelerator for Shrinks {
        fn name(&self) -> &str {
            "shrinks"
        }
        fn blur(&self, _: &mut RgbaImage, _: f32) -> bool {
            false
        }
        fn lut(&self, img: &mut RgbaImage, _: &[u8; 256]) -> bool {
            img.data.truncate(4);
            true
        }
    }

    /// A true Gaussian kernel (what a GPU filter library may offer), transparent outside.
    struct TrueGaussian;
    impl Accelerator for TrueGaussian {
        fn name(&self) -> &str {
            "true gaussian"
        }
        fn blur(&self, img: &mut RgbaImage, sigma: f32) -> bool {
            let r = (3.0 * sigma).ceil() as i64;
            let mut k: Vec<f64> = (0..=r).map(|i| (-((i * i) as f64) / (2.0 * f64::from(sigma).powi(2))).exp()).collect();
            let s: f64 = k[0] + 2.0 * k[1..].iter().sum::<f64>();
            k.iter_mut().for_each(|v| *v /= s);
            let (w, h) = (i64::from(img.width), i64::from(img.height));
            let at = |d: &[f64], x: i64, y: i64, c: usize| if x < 0 || y < 0 || x >= w || y >= h { 0.0 } else { d[((y * w + x) * 4) as usize + c] };
            let src: Vec<f64> = img.data.iter().map(|v| f64::from(*v)).collect();
            let (mut tmp, mut out) = (vec![0.0; src.len()], vec![0.0; src.len()]);
            for y in 0..h {
                for x in 0..w {
                    for c in 0..4 {
                        let i = ((y * w + x) * 4) as usize + c;
                        tmp[i] = (-r..=r).map(|d| k[d.unsigned_abs() as usize] * at(&src, x + d, y, c)).sum();
                    }
                }
            }
            for y in 0..h {
                for x in 0..w {
                    for c in 0..4 {
                        let i = ((y * w + x) * 4) as usize + c;
                        out[i] = (-r..=r).map(|d| k[d.unsigned_abs() as usize] * at(&tmp, x, y + d, c)).sum();
                    }
                }
            }
            for (d, v) in img.data.iter_mut().zip(out) {
                *d = v.round().clamp(0.0, 255.0) as u8;
            }
            true
        }
        fn lut(&self, _: &mut RgbaImage, _: &[u8; 256]) -> bool {
            false
        }
    }

    /// Uninstalls when the test ends, also when it fails.
    struct Uninstall;
    impl Drop for Uninstall {
        fn drop(&mut self) {
            uninstall();
        }
    }

    /// Records every sigma and picture size it is asked for, blurs nothing (declines).
    #[derive(Default)]
    struct Recorder {
        asked: std::sync::Mutex<Vec<(f32, usize)>>,
    }
    impl Accelerator for Recorder {
        fn name(&self) -> &str {
            "recorder"
        }
        fn blur(&self, img: &mut RgbaImage, sigma: f32) -> bool {
            if let Ok(mut a) = self.asked.lock() {
                a.push((sigma, img.data.len()));
            }
            false
        }
        fn lut(&self, img: &mut RgbaImage, _: &[u8; 256]) -> bool {
            if let Ok(mut a) = self.asked.lock() {
                a.push((-1.0, img.data.len()));
            }
            false
        }
    }

    #[test]
    fn the_cpu_is_the_oracle() {
        assert_eq!(check(&Same::default()), Ok(()));
        assert!(matches!(check(&Broken), Err(Mismatch::Differs { ref pass, .. }) if pass.starts_with("blur")), "an unblurred picture is far off");
        assert!(matches!(check(&OffByTwo), Err(Mismatch::Differs { diff: 2, .. })), "declined blurs are fine, the tables are not");
        assert!(matches!(check(&Shrinks), Err(Mismatch::Size { .. })));
        // a true Gaussian is not ToonCraft's blur: exports would differ between machines
        assert!(matches!(check(&TrueGaussian), Err(Mismatch::Differs { .. })));
        // and by tens of levels at worst (the module docs say so)
        let worst = corpus()
            .iter()
            .flat_map(|p| [0.6f32, 7.5].map(|sigma| (p.clone(), sigma)))
            .map(|(p, sigma)| {
                let (mut a, mut b) = (p.clone(), p);
                TrueGaussian.blur(&mut a, sigma);
                crate::blur::gaussian_cpu(&mut b, sigma);
                diff(&a, &b)
            })
            .max()
            .unwrap_or(0);
        assert!(worst >= 20, "tens of levels apart: {worst}");
        // a refused accelerator is not installed
        assert!(install_checked(Arc::new(Broken)).is_err());
        assert_ne!(installed().as_deref(), Some("broken"));
    }

    // The one test that installs; every accelerator installed here agrees with the CPU, so other
    // tests running at the same time see the same pictures.
    #[test]
    fn effects_run_on_the_installed_accelerator_and_fall_back_when_it_declines() {
        let _guard = Uninstall;
        let pic = || corpus().swap_remove(0);
        let blur = crate::Effect::new(crate::EffectKind::Blur { radius: 3.0 });
        let levels = crate::Effect::new(crate::EffectKind::Levels { in_black: 0.1, in_white: 0.9, gamma: 1.2, out_black: 0.0, out_white: 1.0 });
        let mut cpu = pic();
        crate::apply_stack(&mut cpu, &[blur.clone(), levels.clone()], 0, None);
        let dev = Arc::new(Same::default());
        install_checked(dev.clone()).unwrap();
        assert_eq!(installed().as_deref(), Some("same"));
        dev.calls.store(0, Ordering::SeqCst);
        let mut out = pic();
        crate::apply_stack(&mut out, &[blur.clone(), levels.clone()], 0, None);
        assert!(dev.calls.load(Ordering::SeqCst) >= 2, "the blur and the table ran on it");
        assert_eq!(out, cpu);
        // a device that declines: the CPU runs, the same picture
        let shy = Arc::new(Same { decline: true, ..Default::default() });
        install_checked(shy.clone()).unwrap();
        let mut out = pic();
        crate::apply_stack(&mut out, &[blur, levels], 0, None);
        assert!(shy.calls.load(Ordering::SeqCst) >= 2, "asked first");
        assert_eq!(out, cpu, "then the CPU");
        // only what the CPU would blur reaches it: no NaN, nothing below 0.3, at most
        // MAX_RADIUS, and never a picture whose bytes do not match its size
        let rec = Arc::new(Recorder::default());
        install_checked(rec.clone()).unwrap();
        if let Ok(mut a) = rec.asked.lock() {
            a.clear();
        }
        for sigma in [f32::NAN, -3.0, 0.1, 0.29, 0.3, 1e9, f32::INFINITY] {
            crate::blur::gaussian(&mut pic(), sigma);
        }
        let mut short = pic();
        short.data.truncate(10);
        crate::blur::gaussian(&mut short, 2.0);
        crate::colour::lut(&mut short, &[0; 256]);
        crate::colour::lut(&mut pic(), &[0; 256]);
        // other tests run at the same time and may reach it too: keep this test's pictures
        let full = pic().data.len();
        let asked: Vec<(f32, usize)> = rec.asked.lock().map(|a| a.iter().copied().filter(|(_, n)| *n == full || *n == 10).collect()).unwrap_or_default();
        assert_eq!(asked, [(0.3, full), (crate::MAX_RADIUS, full), (crate::MAX_RADIUS, full), (-1.0, full)]);
        uninstall();
        assert_eq!(installed(), None);
    }
}
