//! The GPU against the CPU brush engine: the same dabs, the same pixels (within one level, the
//! rounding of a float computed on different hardware). Skipped on a machine with no adapter.

use std::collections::HashMap;

use craft_gpu::{DeviceCaps, GpuContext, GpuFault, GpuProvider, HandleId, ReadOutcome, ReadRequest, WorkerKind};
use tooncraft_brush::{Brush, BrushKind, Sample, Smoothing, Stroke, StrokeEngine};
use tooncraft_raster::{Surface, premultiply};

use crate::{GpuDabs, Region, RoundDab, pack_coverage, unpack_coverage};

/// The dab path on a device from any adapter, or `None` when the machine has no adapter or the
/// adapter gives no device (the test then has nothing to compare and says so). A device that
/// refuses the shader or pipeline is a failure, not a skip.
fn device() -> Option<Result<GpuDabs, GpuFault>> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()?;
    Some(GpuDabs::new(device, queue))
}

const W: u32 = 260;
const H: u32 = 160;

fn pixels(s: &Surface) -> Vec<u8> {
    (0..H as i64).flat_map(|y| (0..W as i64).flat_map(move |x| s.pixel(x, y))).collect()
}

fn samples() -> Vec<Sample> {
    (0..40).map(|i| Sample::at(30.0 + i as f32 * 5.0, 80.0 + (i as f32 * 0.3).sin() * 30.0, 0.4 + 0.015 * i as f32, i as f64 * 0.01)).collect()
}

/// The dab the GPU stamps for one of the CPU engine's dabs.
fn round(brush: &Brush, d: &tooncraft_brush::Dab) -> RoundDab {
    let (sin, cos) = d.angle.sin_cos();
    RoundDab {
        x: d.x,
        y: d.y,
        radius: d.radius,
        alpha: d.alpha,
        cos,
        sin,
        roundness: d.roundness,
        hardness: if brush.kind == BrushKind::Airbrush { 0.0 } else { brush.hardness },
        opacity: (brush.opacity * 255.0).round().clamp(0.0, 255.0) as u32,
        colour: premultiply(brush.color),
        eraser: brush.kind == BrushKind::Eraser,
        build: brush.kind.builds_up(),
    }
}

/// Paint `brush` along the samples on the CPU, and the same dabs on the GPU, from `base`.
fn both(gpu: &GpuDabs, brush: Brush, base: &Surface) -> (Vec<u8>, Vec<u8>) {
    let brush = brush.sanitized();
    let mut engine = StrokeEngine::new(brush);
    let mut dabs: Vec<tooncraft_brush::Dab> = samples().iter().flat_map(|s| engine.feed(*s)).collect();
    dabs.extend(engine.finish());
    let mut cpu = base.clone();
    let mut stroke = Stroke::begin(&mut cpu, brush);
    stroke.add(&mut cpu, &dabs);
    let _ = stroke.end(&mut cpu);
    let region = Region { x0: 0, y0: 0, width: W, height: H };
    let original = pixels(base);
    let mut current = original.clone();
    let mut cov = vec![0u16; (W * H) as usize];
    for d in &dabs {
        assert!(gpu.stamp(&round(&brush, d), region, &original, &mut current, &mut cov).is_ok());
    }
    (pixels(&cpu), current)
}

fn compare(name: &str, cpu: &[u8], gpu: &[u8]) {
    assert_eq!(cpu.len(), gpu.len());
    let worst = cpu.iter().zip(gpu).map(|(a, b)| (*a as i32 - *b as i32).abs()).max().unwrap_or(0);
    let off = cpu.iter().zip(gpu).filter(|(a, b)| a != b).count();
    assert!(worst <= 1, "{name}: a channel is {worst} levels off");
    assert!(off * 200 < cpu.len(), "{name}: {off} of {} channels differ", cpu.len());
    assert!(cpu.iter().any(|v| *v > 0), "{name}: the stroke painted");
}

fn plain(kind: BrushKind) -> Brush {
    Brush { grain: 0.0, size: 40.0, smoothing: Smoothing { average: 0.0, catch_up: false, ..Default::default() }, ..Brush::preset(kind) }
}

#[test]
fn round_dabs_on_the_gpu_match_the_cpu_brush() {
    let Some(gpu) = device() else {
        eprintln!("no GPU adapter on this machine: the GPU dab path is not compared");
        return;
    };
    let gpu = gpu.unwrap();
    let blank = Surface::new(W, H).unwrap();
    let cases = [
        ("ink", plain(BrushKind::Ink)),
        ("soft ink at half opacity", Brush { hardness: 0.3, opacity: 0.5, color: [200, 30, 90, 180], ..plain(BrushKind::Ink) }),
        ("airbrush (builds up)", Brush { size: 60.0, ..plain(BrushKind::Airbrush) }),
        ("a turned blade", Brush { roundness: 0.25, angle: 35.0, ..plain(BrushKind::Ink) }),
    ];
    for (name, brush) in cases {
        let (cpu, g) = both(&gpu, brush, &blank);
        compare(name, &cpu, &g);
    }
    // the eraser over paint
    let mut painted = blank.clone();
    let wide = Brush { size: 90.0, ..plain(BrushKind::Ink) };
    let mut stroke = Stroke::begin(&mut painted, wide);
    let mut e = StrokeEngine::new(wide);
    let dabs: Vec<_> = samples().iter().flat_map(|s| e.feed(*s)).collect();
    stroke.add(&mut painted, &dabs);
    let _ = stroke.end(&mut painted);
    let (cpu, g) = both(&gpu, plain(BrushKind::Eraser), &painted);
    compare("eraser", &cpu, &g);
}

/// A craft-gpu context that keeps buffers in memory (the host side of the job envelope).
#[derive(Default)]
struct Memory {
    buffers: HashMap<u32, Vec<u8>>,
    next: u32,
    reads: Vec<ReadOutcome>,
}

impl GpuContext for Memory {
    fn caps(&self) -> DeviceCaps {
        DeviceCaps::default()
    }
    fn worker_kind(&self) -> WorkerKind {
        WorkerKind::Main
    }
    fn upload_buffer(&mut self, _label: &str, bytes: &[u8]) -> Result<HandleId, GpuFault> {
        self.next += 1;
        self.buffers.insert(self.next, bytes.to_vec());
        Ok(HandleId(self.next))
    }
    fn buffer_len(&self, handle: HandleId) -> Result<usize, GpuFault> {
        self.buffers.get(&handle.0).map(Vec::len).ok_or(GpuFault::InvalidJob("no such buffer".into()))
    }
    fn request_read(&mut self, handle: HandleId) -> Result<ReadRequest, GpuFault> {
        let result = self.buffers.get(&handle.0).cloned().ok_or(GpuFault::InvalidJob("no such buffer".into()));
        let request = ReadRequest(self.reads.len() as u64 + handle.0 as u64 * 1000);
        self.reads.push(ReadOutcome { request, handle, result });
        Ok(request)
    }
    fn poll_reads(&mut self) -> Vec<ReadOutcome> {
        std::mem::take(&mut self.reads)
    }
    fn free_buffer(&mut self, handle: HandleId) {
        self.buffers.remove(&handle.0);
    }
}

#[test]
fn the_dab_job_runs_through_the_craft_gpu_envelope() {
    let Some(gpu) = device() else {
        eprintln!("no GPU adapter on this machine: the GPU dab job is not run");
        return;
    };
    let gpu = gpu.unwrap();
    let region = Region { x0: 0, y0: 0, width: 64, height: 64 };
    let dab = RoundDab {
        x: 32.0,
        y: 32.0,
        radius: 20.0,
        alpha: 1.0,
        cos: 1.0,
        sin: 0.0,
        roundness: 1.0,
        hardness: 1.0,
        opacity: 255,
        colour: [0, 0, 0, 255],
        eraser: false,
        build: false,
    };
    let mut ctx = Memory::default();
    let blank = vec![0u8; 64 * 64 * 4];
    let inputs =
        [ctx.upload_buffer("o", &blank).unwrap(), ctx.upload_buffer("c", &blank).unwrap(), ctx.upload_buffer("v", &pack_coverage(&[0u16; 64 * 64])).unwrap()];
    let out = gpu.run(&mut ctx, &dab.job(region, inputs, [HandleId(0), HandleId(0)])).unwrap();
    let px = ctx.read_buffer(out.outputs[0]).unwrap();
    let cov = unpack_coverage(&ctx.read_buffer(out.outputs[1]).unwrap());
    let centre = (32 * 64 + 32) as usize;
    assert_eq!(px.get(centre * 4 + 3), Some(&255), "the centre is painted");
    assert_eq!(cov.get(centre), Some(&65535));
    assert_eq!(px.get(3), Some(&0), "the corner is not");
    // a job for someone else, or with missing inputs, is refused
    let mut other = dab.job(region, inputs, [HandleId(0), HandleId(0)]);
    other.provider_id = "someone.else".into();
    assert!(matches!(gpu.run(&mut ctx, &other), Err(GpuFault::UnknownProvider(_))));
    let mut short = dab.job(region, inputs, [HandleId(0), HandleId(0)]);
    short.inputs.truncate(2);
    assert!(gpu.run(&mut ctx, &short).is_err());
    // an input of the wrong size for the region is refused before it is read
    let small = ctx.upload_buffer("small", &[0u8; 16]).unwrap();
    let wrong = dab.job(region, [inputs[0], small, inputs[2]], [HandleId(0), HandleId(0)]);
    assert!(matches!(gpu.run(&mut ctx, &wrong), Err(GpuFault::InvalidJob(_))));
}
