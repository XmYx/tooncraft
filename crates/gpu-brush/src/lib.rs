//! ToonCraft's brush dabs on the GPU.
//!
//! The dry stamp of a round dab (hardness, roundness and angle; painting over the tile as it was
//! before the stroke, or erasing; the coverage taking its maximum or building up like the
//! airbrush) as a wgpu compute pass, through craft-gpu's job envelope ([`RoundDab::job`],
//! [`GpuDabs`] as a craft-gpu `GpuProvider`). The CPU brush engine (`tooncraft-brush`) stays the
//! reference: the tests stamp the same dabs both ways and compare, and skip the GPU side on a
//! machine with no adapter.
//!
//! Only dabs whose look is this simple go to the GPU ([`RoundDab`] has no grain, image tip, dual
//! tip, blend mode or wet paint); everything else stays on the CPU.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

#[cfg(not(target_arch = "wasm32"))]
mod gpu;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod oracle_tests;

use craft_gpu::{GpuFault, GpuJob, GpuJobParams, HandleId};
#[cfg(not(target_arch = "wasm32"))]
pub use gpu::GpuDabs;

/// The craft-gpu provider id of the dab job.
pub const PROVIDER_ID: &str = "tooncraft.brush.dabs";

/// Largest region one job stamps, in pixels: a 1000 px dab with its antialiased edge is about
/// 1003 × 1003. Bigger regions are refused before anything is allocated.
pub const MAX_REGION_PIXELS: u64 = 1100 * 1100;

/// One round dry dab, as the CPU brush stamps it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoundDab {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    /// Peak coverage, 0 … 1.
    pub alpha: f32,
    /// The dab's angle, as its cosine and sine.
    pub cos: f32,
    pub sin: f32,
    /// Minor over major axis, 0.1 … 1.
    pub roundness: f32,
    /// 0 is the soft (gaussian-like) falloff, as for the airbrush.
    pub hardness: f32,
    /// The stroke's opacity ceiling, 0 … 255.
    pub opacity: u32,
    /// The paint colour, premultiplied RGBA.
    pub colour: [u8; 4],
    pub eraser: bool,
    /// Coverage builds up (the airbrush) instead of taking the maximum.
    pub build: bool,
}

/// The pixels a dab covers: the top left corner (canvas pixels) and the size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub x0: i32,
    pub y0: i32,
    pub width: u32,
    pub height: u32,
}

impl Region {
    pub fn pixels(&self) -> u64 {
        self.width as u64 * self.height as u64
    }

    /// Refuse an empty or over-large region before anything is allocated for it.
    pub fn check(&self) -> Result<(), GpuFault> {
        if self.width == 0 || self.height == 0 || self.pixels() > MAX_REGION_PIXELS {
            return Err(GpuFault::InvalidJob(format!("a {}×{} dab region", self.width, self.height)));
        }
        Ok(())
    }
}

/// Size of a dab job's parameter block (and of the shader's uniform).
pub const PARAMS_LEN: usize = 64;

impl RoundDab {
    /// The 64-byte parameter block the shader reads (little-endian, its `Params` struct).
    pub fn params(&self, region: Region) -> [u8; PARAMS_LEN] {
        let mut out = [0u8; PARAMS_LEN];
        let flags = u32::from(self.eraser) | (u32::from(self.build) << 1);
        let words: [[u8; 4]; 16] = [
            self.x.to_le_bytes(),
            self.y.to_le_bytes(),
            self.radius.to_le_bytes(),
            self.alpha.to_le_bytes(),
            self.cos.to_le_bytes(),
            self.sin.to_le_bytes(),
            self.roundness.to_le_bytes(),
            self.hardness.to_le_bytes(),
            region.x0.to_le_bytes(),
            region.y0.to_le_bytes(),
            region.width.to_le_bytes(),
            region.height.to_le_bytes(),
            self.opacity.min(255).to_le_bytes(),
            self.colour,
            flags.to_le_bytes(),
            [0; 4],
        ];
        for (chunk, w) in out.as_chunks_mut::<4>().0.iter_mut().zip(words) {
            *chunk = w;
        }
        out
    }

    /// Read a parameter block back (a job from elsewhere is hostile: every number is checked).
    pub fn from_params(bytes: &[u8]) -> Result<(RoundDab, Region), GpuFault> {
        if bytes.len() != PARAMS_LEN {
            return Err(GpuFault::InvalidJob(format!("dab parameters are {} bytes, not {PARAMS_LEN}", bytes.len())));
        }
        let word = |i: usize| -> [u8; 4] {
            let mut w = [0u8; 4];
            if let Some(b) = bytes.get(i * 4..i * 4 + 4) {
                w.copy_from_slice(b);
            }
            w
        };
        let f = |i: usize| f32::from_le_bytes(word(i));
        let flags = u32::from_le_bytes(word(14));
        let dab = RoundDab {
            x: f(0),
            y: f(1),
            radius: f(2),
            alpha: f(3),
            cos: f(4),
            sin: f(5),
            roundness: f(6),
            hardness: f(7),
            opacity: u32::from_le_bytes(word(12)).min(255),
            colour: word(13),
            eraser: flags & 1 != 0,
            build: flags & 2 != 0,
        };
        let region = Region {
            x0: i32::from_le_bytes(word(8)),
            y0: i32::from_le_bytes(word(9)),
            width: u32::from_le_bytes(word(10)),
            height: u32::from_le_bytes(word(11)),
        };
        let finite = [dab.x, dab.y, dab.radius, dab.alpha, dab.cos, dab.sin, dab.roundness, dab.hardness].iter().all(|v| v.is_finite());
        if !finite {
            return Err(GpuFault::InvalidJob("a dab parameter is not a number".into()));
        }
        region.check()?;
        Ok((dab, region))
    }

    /// The craft-gpu job. Inputs: the region's pixels as they were before the stroke, as they are
    /// now (both premultiplied RGBA, one `u32` a pixel) and the stroke's coverage there (one `u32`
    /// a pixel, 0 … 65535). Outputs: the new pixels and the new coverage, in that order.
    pub fn job(&self, region: Region, inputs: [HandleId; 3], outputs: [HandleId; 2]) -> GpuJob {
        GpuJob { provider_id: PROVIDER_ID.into(), params: GpuJobParams(self.params(region).to_vec()), inputs: inputs.to_vec(), outputs: outputs.to_vec() }
    }
}

/// Coverage as the shader reads it: one little-endian `u32` per pixel.
pub fn pack_coverage(cov: &[u16]) -> Vec<u8> {
    cov.iter().flat_map(|c| u32::from(*c).to_le_bytes()).collect()
}

/// Coverage back from the shader's `u32`s (values above 65535 are clamped).
pub fn unpack_coverage(bytes: &[u8]) -> Vec<u16> {
    bytes.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c).min(65535) as u16).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dab() -> RoundDab {
        RoundDab {
            x: 10.5,
            y: -3.0,
            radius: 20.0,
            alpha: 0.8,
            cos: 1.0,
            sin: 0.0,
            roundness: 0.5,
            hardness: 0.7,
            opacity: 230,
            colour: [10, 20, 30, 200],
            eraser: true,
            build: false,
        }
    }

    #[test]
    fn parameters_round_trip_and_hostile_ones_are_refused() {
        let region = Region { x0: -12, y0: 4, width: 40, height: 30 };
        let job = dab().job(region, [HandleId(1), HandleId(2), HandleId(3)], [HandleId(4), HandleId(5)]);
        assert_eq!(job.provider_id, PROVIDER_ID);
        assert_eq!(RoundDab::from_params(&job.params.0), Ok((dab(), region)));
        assert!(RoundDab::from_params(&[0u8; 12]).is_err());
        let mut nan = dab().params(region);
        nan[0..4].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(RoundDab::from_params(&nan).is_err());
        for bad in [Region { width: 0, ..region }, Region { width: 5000, height: 5000, ..region }] {
            assert!(RoundDab::from_params(&dab().params(bad)).is_err(), "{bad:?}");
        }
        let cov = [0u16, 1, 65535];
        assert_eq!(unpack_coverage(&pack_coverage(&cov)), cov);
        assert_eq!(unpack_coverage(&u32::MAX.to_le_bytes()), [65535]);
    }
}
