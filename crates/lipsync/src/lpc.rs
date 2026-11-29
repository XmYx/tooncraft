//! Formants and pitch of one analysis window by linear prediction, the textbook way: the window is
//! low-passed and decimated to about 11 kHz, lightly pre-emphasised (0.5, so that hiss does not
//! pull the fit up) and Hamming-windowed; Levinson–Durbin
//! gives an all-pole model of the vocal tract, and the formants are the peaks of its envelope. The
//! pitch is the strongest autocorrelation peak between 70 and 400 Hz.
//!
//! Every loop runs over the fixed window or a fixed frequency grid, so the work per frame is
//! bounded whatever the input; silence and broken samples give `None`.

/// Rate the window is decimated to (about).
const TARGET_RATE: f32 = 11_025.0;
/// Prediction order at the decimated rate: five resonances below 5.5 kHz.
const ORDER: usize = 10;
/// Envelope grid step, Hz.
const STEP: f32 = 10.0;

/// The window low-passed (a box average over the decimation factor) and decimated; its new rate.
fn decimate(win: &[f32], rate: f32) -> (Vec<f32>, f32) {
    let d = ((rate / TARGET_RATE).floor() as usize).max(1);
    let out = win.chunks(d).map(|c| c.iter().sum::<f32>() / c.len() as f32).collect();
    (out, rate / d as f32)
}

/// Autocorrelation of `x` at lags `0..=n`.
fn autocorr(x: &[f32], n: usize) -> Vec<f32> {
    (0..=n).map(|k| x.iter().zip(x.iter().skip(k)).map(|(a, b)| a * b).sum()).collect()
}

/// Levinson–Durbin: the prediction coefficients `a[1..=p]` (x[n] ≈ Σ a[k]·x[n−k]), or `None` for
/// a signal without energy or an unstable fit.
fn levinson(r: &[f32]) -> Option<Vec<f32>> {
    let p = r.len().checked_sub(1)?;
    if !r[0].is_finite() || r[0] <= 1e-9 {
        return None;
    }
    let mut a = vec![0f32; p + 1];
    let mut err = r[0];
    for i in 1..=p {
        let acc = r[i] - (1..i).map(|j| a[j] * r[i - j]).sum::<f32>();
        let k = acc / err;
        if !k.is_finite() || k.abs() >= 1.0 {
            return None;
        }
        let prev = a.clone();
        a[i] = k;
        for j in 1..i {
            a[j] = prev[j] - k * prev[i - j];
        }
        err *= 1.0 - k * k;
        if err <= 0.0 {
            return None;
        }
    }
    Some(a)
}

/// F1 and F2 of `win` (mono samples at `rate`), or `None` when the window is silent or no
/// resonance is found.
pub(crate) fn formants(win: &[f32], rate: f32) -> Option<(f32, f32)> {
    let (x, rate) = decimate(win, rate);
    if x.len() < ORDER * 4 {
        return None;
    }
    let n = x.len();
    let y: Vec<f32> = (0..n)
        .map(|i| {
            let pre = x[i] - 0.5 * if i > 0 { x[i - 1] } else { 0.0 };
            pre * (0.54 - 0.46 * (std::f32::consts::TAU * i as f32 / (n - 1) as f32).cos())
        })
        .collect();
    let a = levinson(&autocorr(&y, ORDER))?;
    let top = (rate / 2.0).min(3600.0);
    let steps = (top / STEP) as usize;
    let env: Vec<(f32, f32)> = (5..steps)
        .map(|s| {
            let f = s as f32 * STEP;
            let w = std::f32::consts::TAU * f / rate;
            let (mut re, mut im) = (1.0f32, 0.0f32);
            for (k, ak) in a.iter().enumerate().skip(1) {
                re -= ak * (w * k as f32).cos();
                im += ak * (w * k as f32).sin();
            }
            (f, 1.0 / (re * re + im * im).max(1e-12))
        })
        .collect();
    let peaks: Vec<f32> = env.windows(3).filter(|w| w[1].1 > w[0].1 && w[1].1 >= w[2].1).map(|w| w[1].0).collect();
    let f1 = peaks.iter().copied().find(|f| (250.0..1000.0).contains(f))?;
    let f2 = peaks.iter().copied().find(|f| *f > f1 + 250.0 && (700.0..2900.0).contains(f))?;
    Some((f1, f2))
}

/// The pitch of `win` in Hz, or 0 when it is not clearly voiced.
pub(crate) fn pitch(win: &[f32], rate: f32) -> f32 {
    let (x, rate) = decimate(win, rate);
    let (lo, hi) = ((rate / 400.0) as usize, (rate / 70.0) as usize);
    if lo < 1 || hi + 1 >= x.len() {
        return 0.0;
    }
    let r0: f32 = x.iter().map(|v| v * v).sum();
    if !r0.is_finite() || r0 <= 1e-9 {
        return 0.0;
    }
    let r: Vec<f32> =
        (lo..=hi).map(|lag| x.iter().zip(x.iter().skip(lag)).map(|(a, b)| a * b).sum::<f32>() / r0 * x.len() as f32 / (x.len() - lag) as f32).collect();
    let max = r.iter().copied().fold(0.0f32, f32::max);
    if max.is_nan() || max <= 0.35 {
        return 0.0;
    }
    // the shortest period that is nearly as strong as the best (a multiple of the period is as
    // strong as the period itself)
    let at = (1..r.len().saturating_sub(1)).find(|&i| r[i] >= 0.85 * max && r[i] >= r[i - 1] && r[i] >= r[i + 1]);
    at.map_or(0.0, |i| rate / (lo + i) as f32)
}
