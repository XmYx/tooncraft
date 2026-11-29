//! The wgpu compute path.

use craft_gpu::{GpuContext, GpuFault, GpuJob, GpuJobOutcome, GpuProvider};

use crate::{PROVIDER_ID, Region, RoundDab, pack_coverage, unpack_coverage};

fn fault(e: impl std::fmt::Display) -> GpuFault {
    GpuFault::Operation(e.to_string())
}

/// Round dry dabs stamped on a wgpu device (the app's own, so nothing new is opened).
pub struct GpuDabs {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::ComputePipeline,
}

impl GpuDabs {
    /// Build the pipeline on `device`. A device that refuses it (validation, memory) is an error
    /// here, not a crash later: the caller keeps the CPU path.
    pub fn new(device: wgpu::Device, queue: wgpu::Queue) -> Result<GpuDabs, GpuFault> {
        let oom = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("tooncraft.dab"),
            source: wgpu::ShaderSource::Wgsl(include_str!("dab.wgsl").into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("tooncraft.dab"),
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        let errors = [pollster::block_on(validation.pop()), pollster::block_on(oom.pop())];
        if let Some(e) = errors.into_iter().flatten().next() {
            return Err(GpuFault::DeviceUnavailable(e.to_string()));
        }
        Ok(GpuDabs { device, queue, pipeline })
    }

    /// Whether the device can hold a region of `pixels` in one storage buffer.
    pub fn fits(&self, pixels: u64) -> bool {
        let limits = self.device.limits();
        pixels * 4 <= limits.max_storage_buffer_binding_size && pixels * 4 <= limits.max_buffer_size
    }

    /// Stamp `dab` over `region`: `original` is the region as it was before the stroke, `current`
    /// as it is now (both premultiplied RGBA, row by row), `coverage` the stroke's coverage there.
    /// `current` and `coverage` are updated in place, as the CPU stamp updates its tile.
    pub fn stamp(&self, dab: &RoundDab, region: Region, original: &[u8], current: &mut [u8], coverage: &mut [u16]) -> Result<(), GpuFault> {
        region.check()?;
        let n = region.pixels() as usize;
        if original.len() != n * 4 || current.len() != n * 4 || coverage.len() != n {
            return Err(GpuFault::InvalidJob("the region's buffers do not match its size".into()));
        }
        if !self.fits(n as u64) {
            return Err(GpuFault::DeviceUnavailable("the region is larger than the device's buffers".into()));
        }
        let (px, cov) = self.run_pass(dab, region, original, current, &pack_coverage(coverage))?;
        current.copy_from_slice(&px);
        let cov = unpack_coverage(&cov);
        if cov.len() == coverage.len() {
            coverage.copy_from_slice(&cov);
        }
        Ok(())
    }

    fn storage(&self, label: &str, bytes: &[u8], usage: wgpu::BufferUsages) -> wgpu::Buffer {
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: bytes.len() as u64, usage, mapped_at_creation: false });
        self.queue.write_buffer(&buffer, 0, bytes);
        buffer
    }

    fn run_pass(&self, dab: &RoundDab, region: Region, original: &[u8], current: &[u8], coverage: &[u8]) -> Result<(Vec<u8>, Vec<u8>), GpuFault> {
        use wgpu::BufferUsages as U;
        let oom = self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let validation = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let params = self.storage("tooncraft.dab params", &dab.params(region), U::UNIFORM | U::COPY_DST);
        let original = self.storage("tooncraft.dab original", original, U::STORAGE | U::COPY_DST);
        let current_buf = self.storage("tooncraft.dab current", current, U::STORAGE | U::COPY_DST | U::COPY_SRC);
        let cov_buf = self.storage("tooncraft.dab coverage", coverage, U::STORAGE | U::COPY_DST | U::COPY_SRC);
        let px_back = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tooncraft.dab read px"),
            size: current.len() as u64,
            usage: U::COPY_DST | U::MAP_READ,
            mapped_at_creation: false,
        });
        let cov_back = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tooncraft.dab read cov"),
            size: coverage.len() as u64,
            usage: U::COPY_DST | U::MAP_READ,
            mapped_at_creation: false,
        });
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: params.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: original.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: current_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: cov_buf.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("tooncraft.dab") });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: None, timestamp_writes: None });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(region.width.div_ceil(8), region.height.div_ceil(8), 1);
        }
        encoder.copy_buffer_to_buffer(&current_buf, 0, &px_back, 0, current.len() as u64);
        encoder.copy_buffer_to_buffer(&cov_buf, 0, &cov_back, 0, coverage.len() as u64);
        self.queue.submit([encoder.finish()]);
        let errors = [pollster::block_on(validation.pop()), pollster::block_on(oom.pop())];
        if let Some(e) = errors.into_iter().flatten().next() {
            return Err(fault(e));
        }
        let read = |buffer: &wgpu::Buffer| -> Result<Vec<u8>, GpuFault> {
            let (tx, rx) = std::sync::mpsc::channel();
            buffer.map_async(wgpu::MapMode::Read, .., move |r| {
                let _ = tx.send(r);
            });
            self.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: Some(std::time::Duration::from_secs(5)) }).map_err(fault)?;
            rx.recv_timeout(std::time::Duration::from_secs(5)).map_err(fault)?.map_err(fault)?;
            let bytes = buffer.get_mapped_range(..).map_err(fault)?.to_vec();
            buffer.unmap();
            Ok(bytes)
        };
        Ok((read(&px_back)?, read(&cov_back)?))
    }
}

/// The dab job through craft-gpu's envelope: the inputs are read from the context, the outputs
/// uploaded to it (see [`RoundDab::job`] for the order).
impl GpuProvider for GpuDabs {
    fn id(&self) -> &'static str {
        PROVIDER_ID
    }

    fn run(&self, ctx: &mut dyn GpuContext, job: &GpuJob) -> Result<GpuJobOutcome, GpuFault> {
        if job.provider_id != PROVIDER_ID {
            return Err(GpuFault::UnknownProvider(job.provider_id.clone()));
        }
        let (dab, region) = RoundDab::from_params(&job.params.0)?;
        let [original, current, coverage] = job.inputs[..] else {
            return Err(GpuFault::InvalidJob("a dab job takes three inputs".into()));
        };
        // the sizes first: a wrong-sized input is refused before anything is read or allocated
        let pixels = region.pixels() as usize;
        for (handle, len) in [(original, pixels * 4), (current, pixels * 4), (coverage, pixels * 4)] {
            if ctx.buffer_len(handle)? != len {
                return Err(GpuFault::InvalidJob("a dab job input does not match its region".into()));
            }
        }
        let original = ctx.read_buffer(original)?;
        let mut current = ctx.read_buffer(current)?;
        let mut coverage = unpack_coverage(&ctx.read_buffer(coverage)?);
        self.stamp(&dab, region, &original, &mut current, &mut coverage)?;
        let px = ctx.upload_buffer("tooncraft.dab px", &current)?;
        let cov = ctx.upload_buffer("tooncraft.dab coverage", &pack_coverage(&coverage))?;
        Ok(GpuJobOutcome { outputs: vec![px, cov], data: None })
    }
}
