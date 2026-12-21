//! Running a kernel on the GPU through `wgpu`.
//!
//! The GPU is opened once, on the first GPU loop: the adapter with the most of
//! the 64-bit features HUCO's numbers need, preferring a real GPU (a software
//! renderer is slower than running the loop on the CPU). Each kernel's pipeline
//! is compiled once. A run copies the loop's inputs to the GPU, runs one thread
//! per iteration, and copies back the failure flag and the lists the loop
//! changes; only when nothing failed does it change the caller's lists.
//! Lists stay on the GPU after a run: when the next run of the same loop finds a
//! list unchanged (the same bytes, which a loop's own changes also are) it uses
//! the buffer already there instead of copying the list again.
//!
//! `HUCO_GPU=off` never uses the GPU; `HUCO_GPU=report` says on stderr where
//! each GPU loop ran, and why not on the GPU.

use std::collections::HashMap;
use std::sync::{mpsc, Mutex, OnceLock};

use wgpu::util::DeviceExt;

use super::{buffers, Kernel, Shape};
use crate::interp::value::Value;

/// Threads per workgroup, as the kernels declare.
const GROUP: u64 = 64;
/// The most workgroups in one dimension of a dispatch.
const MAX_GROUPS: u64 = 65_535;

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    name: String,
    int64: bool,
    float64: bool,
    /// Compiled kernels by source; `None` for one the device refused.
    pipelines: Mutex<HashMap<String, Option<wgpu::ComputePipeline>>>,
    /// Lists left on the GPU, by kernel and binding, with what they hold.
    kept: Mutex<HashMap<(u64, usize), Kept>>,
}

struct Kept {
    bytes: Vec<u8>,
    buffer: wgpu::Buffer,
}

static GPU: OnceLock<Option<Gpu>> = OnceLock::new();

fn setting() -> String {
    std::env::var("HUCO_GPU").unwrap_or_default()
}

fn report(message: &str) {
    if setting() == "report" {
        eprintln!("huco: {message}");
    }
}

/// Error scopes for every kind of error. A driver that refuses a kernel reports
/// an internal error (Metal does, for one), not a validation error.
struct Scopes([wgpu::ErrorScopeGuard; 3]);

impl Scopes {
    fn push(device: &wgpu::Device) -> Self {
        use wgpu::ErrorFilter::{Internal, OutOfMemory, Validation};
        Scopes([Validation, Internal, OutOfMemory].map(|f| device.push_error_scope(f)))
    }

    /// Pops the scopes, innermost first; gives the first error any of them caught.
    fn pop(self) -> Option<wgpu::Error> {
        let mut first = None;
        for guard in self.0.into_iter().rev() {
            let caught = pollster::block_on(guard.pop());
            first = first.or(caught);
        }
        first
    }
}

fn gpu() -> Option<&'static Gpu> {
    GPU.get_or_init(open).as_ref()
}

fn open() -> Option<Gpu> {
    if setting() == "off" {
        return None;
    }
    let instance = wgpu::Instance::default();
    let adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()));
    let score = |a: &wgpu::Adapter| {
        let f = a.features();
        let wide = u8::from(f.contains(wgpu::Features::SHADER_INT64)) + u8::from(f.contains(wgpu::Features::SHADER_F64));
        (wide, a.get_info().device_type == wgpu::DeviceType::DiscreteGpu)
    };
    let adapter = adapters.into_iter().filter(|a| a.get_info().device_type != wgpu::DeviceType::Cpu).max_by_key(score)?;
    let wanted = (wgpu::Features::SHADER_INT64 | wgpu::Features::SHADER_F64) & adapter.features();
    let descriptor = wgpu::DeviceDescriptor {
        label: Some("huco"),
        required_features: wanted,
        required_limits: adapter.limits(),
        ..Default::default()
    };
    let (device, queue) = pollster::block_on(adapter.request_device(&descriptor)).ok()?;
    // wgpu's own handler panics. Every call is inside `Scopes`, so this is a
    // backstop: an error that gets past them is reported, not fatal.
    device.on_uncaptured_error(std::sync::Arc::new(|error: wgpu::Error| report(&format!("the GPU reported: {error}"))));
    let info = adapter.get_info();
    Some(Gpu {
        device,
        queue,
        name: format!("{} ({:?})", info.name, info.backend),
        int64: wanted.contains(wgpu::Features::SHADER_INT64),
        float64: wanted.contains(wgpu::Features::SHADER_F64),
        pipelines: Mutex::new(HashMap::new()),
        kept: Mutex::new(HashMap::new()),
    })
}

/// Runs a GPU loop's kernel. `values` holds the loop's inputs in the kernel's
/// order; on success the lists it changes are changed there. `range` is the
/// first value, last value and step of a range loop. Gives whether the loop ran;
/// if not, nothing was changed and the caller runs it on the CPU.
pub fn run(kernel: &Kernel, values: &mut [Value], range: Option<(i64, i64, i64)>) -> bool {
    let Some(gpu) = gpu() else {
        report("no GPU to use, so the loop ran on the CPU");
        return false;
    };
    if (kernel.int64 && !gpu.int64) || (kernel.float64 && !gpu.float64) {
        let what = if kernel.float64 && !gpu.float64 { "64-bit Decimals" } else { "64-bit Integers" };
        report(&format!("{} has no {what}, so the loop ran on the CPU", gpu.name));
        return false;
    }
    let Some(count) = count(kernel, values, range) else {
        report("the loop's size didn't fit the GPU, so it ran on the CPU");
        return false;
    };
    if count == 0 {
        return true;
    }
    let Some(pipeline) = gpu.pipeline(&kernel.wgsl) else { return false };
    match dispatch(gpu, &pipeline, kernel, values, range, count) {
        Some(true) => {
            report(&format!("the loop ran on {}", gpu.name));
            true
        }
        Some(false) => {
            report("an iteration failed on the GPU, so the loop ran again on the CPU");
            false
        }
        None => {
            report("the GPU couldn't run the loop, so it ran on the CPU");
            false
        }
    }
}

/// How many iterations the loop has.
fn count(kernel: &Kernel, values: &[Value], range: Option<(i64, i64, i64)>) -> Option<u32> {
    let n: i128 = match (&kernel.shape, range) {
        (Shape::Each { list }, _) => match values.get(*list)? {
            Value::List(xs) => xs.len() as i128,
            _ => return None,
        },
        (Shape::Range, Some((first, last, step))) => {
            let (a, b, s) = (i128::from(first), i128::from(last), i128::from(step));
            match s {
                0 => return None, // the CPU reports a step of 0
                s if s > 0 && a <= b => (b - a) / s + 1,
                s if s < 0 && a >= b => (a - b) / -s + 1,
                _ => 0,
            }
        }
        (Shape::Range, None) => return None,
    };
    let limit = i128::from(MAX_GROUPS * MAX_GROUPS * GROUP).min(i128::from(u32::MAX));
    if n > limit {
        return None;
    }
    u32::try_from(n).ok()
}

impl Gpu {
    fn pipeline(&self, wgsl: &str) -> Option<wgpu::ComputePipeline> {
        let mut cache = self.pipelines.lock().ok()?;
        if let Some(found) = cache.get(wgsl) {
            return found.clone();
        }
        let scope = Scopes::push(&self.device);
        let module = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("huco loop"),
            source: wgpu::ShaderSource::Wgsl(wgsl.into()),
        });
        let pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("huco loop"),
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        let made = match scope.pop() {
            None => Some(pipeline),
            Some(error) => {
                report(&format!("{} refused the loop's kernel, so it ran on the CPU: {error}", self.name));
                None
            }
        };
        cache.insert(wgsl.to_string(), made.clone());
        made
    }
}

/// How many workgroups a run of `count` iterations takes, in each dimension.
fn groups(count: u32) -> (u64, u64) {
    let groups = u64::from(count).div_ceil(GROUP);
    if groups <= MAX_GROUPS {
        (groups, 1)
    } else {
        (MAX_GROUPS, groups.div_ceil(MAX_GROUPS))
    }
}

/// Runs the kernel. Gives `Some(true)` when it ran without a failure (and the
/// variables are changed), `Some(false)` when an iteration failed, `None` when
/// the GPU couldn't run it.
fn dispatch(gpu: &Gpu, pipeline: &wgpu::ComputePipeline, kernel: &Kernel, values: &mut [Value], range: Option<(i64, i64, i64)>, count: u32) -> Option<bool> {
    let device = &gpu.device;
    let (x, y) = groups(count);
    let initial = buffers::initial(kernel, values, usize::try_from(count).ok()?, usize::try_from(x * y).ok()?)?;
    let limit = device.limits().max_storage_buffer_binding_size;
    if initial.iter().any(|b| b.bytes.len() as u64 > limit) {
        report(&format!("the loop's data is too big for {} in one piece", gpu.name));
        return None;
    }
    let params = storage(device, &buffers::params(kernel, values, range, count)?, false);
    let failed = storage(device, &[0u8; 4], true);
    let id = kernel_id(kernel);
    let mut kept = gpu.kept.lock().ok()?;
    let made = upload(device, &kept, id, &initial);
    let scope = Scopes::push(device);
    let (encoder, outs) = encode(device, pipeline, (&params, &failed), &initial, &made, (x, y))?;
    gpu.queue.submit([encoder.finish()]);
    if let Some(error) = scope.pop() {
        report(&format!("{} couldn't run the loop: {error}", gpu.name));
        kept.clear();
        return None;
    }
    let Some(all) = read_all(device, outs.iter()) else {
        kept.clear();
        return None;
    };
    let mut all = all.into_iter();
    let ran = u32::from_le_bytes(all.next()?.get(..4)?.try_into().ok()?) == 0;
    let results = settle(&mut kept, id, initial, &made, all, ran)?;
    drop(kept);
    if !ran {
        return Some(false);
    }
    buffers::apply(kernel, values, results)
}

fn storage(device: &wgpu::Device, contents: &[u8], read_back: bool) -> wgpu::Buffer {
    let usage = wgpu::BufferUsages::STORAGE | if read_back { wgpu::BufferUsages::COPY_SRC } else { wgpu::BufferUsages::empty() };
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents, usage })
}

/// The GPU buffers for a run: those kept from the last run where the bytes are
/// the same, new ones for the rest.
fn upload(device: &wgpu::Device, kept: &HashMap<(u64, usize), Kept>, id: u64, initial: &[buffers::Initial]) -> Vec<wgpu::Buffer> {
    let reuse = |i: usize, b: &buffers::Initial| kept.get(&(id, i)).filter(|k| keeps(b.part) && k.bytes == b.bytes).map(|k| k.buffer.clone());
    initial.iter().enumerate().map(|(i, b)| reuse(i, b).unwrap_or_else(|| storage(device, &b.bytes, b.read_back || keeps(b.part)))).collect()
}

/// Records the run and the copies back: the failure flag first, then each
/// buffer that is read back.
fn encode(
    device: &wgpu::Device,
    pipeline: &wgpu::ComputePipeline,
    (params, failed): (&wgpu::Buffer, &wgpu::Buffer),
    initial: &[buffers::Initial],
    made: &[wgpu::Buffer],
    (x, y): (u64, u64),
) -> Option<(wgpu::CommandEncoder, Vec<wgpu::Buffer>)> {
    let mut entries = vec![wgpu::BindGroupEntry { binding: 0, resource: params.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: failed.as_entire_binding() }];
    for (i, buffer) in made.iter().enumerate() {
        entries.push(wgpu::BindGroupEntry { binding: u32::try_from(i + 2).ok()?, resource: buffer.as_entire_binding() });
    }
    let bind = device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &pipeline.get_bind_group_layout(0), entries: &entries });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bind, &[]);
        pass.dispatch_workgroups(u32::try_from(x).ok()?, u32::try_from(y).ok()?, 1);
    }
    let readback = |size: u64| device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    let mut outs = vec![readback(4)];
    encoder.copy_buffer_to_buffer(failed, 0, &outs[0], 0, 4);
    for (b, buffer) in initial.iter().zip(made) {
        if b.read_back {
            let out = readback(buffer.size());
            encoder.copy_buffer_to_buffer(buffer, 0, &out, 0, buffer.size());
            outs.push(out);
        }
    }
    Some((encoder, outs))
}

/// The results to apply, and which buffers to keep: a buffer the loop changed now
/// holds the bytes read back, unless the loop failed partway and is to run again
/// on the CPU.
fn settle(
    kept: &mut HashMap<(u64, usize), Kept>,
    id: u64,
    initial: Vec<buffers::Initial>,
    made: &[wgpu::Buffer],
    mut all: impl Iterator<Item = Vec<u8>>,
    ran: bool,
) -> Option<Vec<(usize, super::Part, Vec<u8>)>> {
    let mut results = Vec::new();
    for (i, (b, buffer)) in initial.into_iter().zip(made).enumerate() {
        let now = if b.read_back {
            let bytes = all.next()?;
            if ran && keeps(b.part) {
                results.push((b.input, b.part, bytes.clone()));
            } else if ran {
                results.push((b.input, b.part, bytes));
                continue;
            }
            ran.then_some(bytes)
        } else {
            Some(b.bytes)
        };
        match now {
            Some(bytes) if keeps(b.part) => kept.insert((id, i), Kept { bytes, buffer: buffer.clone() }),
            _ => kept.remove(&(id, i)),
        };
    }
    Some(results)
}

/// Whether a buffer may stay on the GPU between runs: lists and fields, not
/// reduction results, which start from zero each time.
fn keeps(part: super::Part) -> bool {
    matches!(part, super::Part::List | super::Part::Field(_))
}

/// A number for a kernel, from its source.
fn kernel_id(kernel: &Kernel) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    kernel.wgsl.hash(&mut h);
    h.finish()
}

/// Maps the read-back buffers and copies out their bytes, in order.
fn read_all<'b>(device: &wgpu::Device, buffers: impl Iterator<Item = &'b wgpu::Buffer> + Clone) -> Option<Vec<Vec<u8>>> {
    let (done, results) = mpsc::channel();
    let mut n = 0;
    for buffer in buffers.clone() {
        let done = done.clone();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = done.send(r.is_ok());
        });
        n += 1;
    }
    device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
    if !results.try_iter().take(n).all(|ok| ok) {
        return None;
    }
    buffers.map(|b| b.slice(..).get_mapped_range().ok().map(|m| m.to_vec())).collect()
}
