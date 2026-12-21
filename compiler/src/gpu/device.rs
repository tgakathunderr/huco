//! Running a kernel on the GPU through `wgpu`.
//!
//! The GPU is opened once, on the first GPU loop: the adapter with the most of
//! the 64-bit features HUCO's numbers need, preferring a real GPU (a software
//! renderer is slower than running the loop on the CPU). Each kernel's pipeline
//! is compiled once. A run copies the loop's inputs to the GPU, runs one thread
//! per iteration, and copies back the failure flag and the lists the loop
//! changes; only when nothing failed does it change the caller's lists.
//!
//! `HUCO_GPU=off` never uses the GPU; `HUCO_GPU=report` says on stderr where
//! each GPU loop ran, and why not on the GPU.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{mpsc, Mutex, OnceLock};

use wgpu::util::DeviceExt;

use super::{Elem, InputKind, Kernel, Shape};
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
    let info = adapter.get_info();
    Some(Gpu {
        device,
        queue,
        name: format!("{} ({:?})", info.name, info.backend),
        int64: wanted.contains(wgpu::Features::SHADER_INT64),
        float64: wanted.contains(wgpu::Features::SHADER_F64),
        pipelines: Mutex::new(HashMap::new()),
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
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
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
        let made = match pollster::block_on(scope.pop()) {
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

/// The parameters block: every field 8 bytes, in the kernel's order.
fn params(kernel: &Kernel, values: &[Value], range: Option<(i64, i64, i64)>, count: u32) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(16 + 8 * values.len());
    bytes.extend_from_slice(&count.to_le_bytes());
    // `params.zero`, which keeps products from being fused (see `texpr`).
    bytes.extend_from_slice(&0u32.to_le_bytes());
    if kernel.shape == Shape::Range {
        let (first, _, step) = range?;
        bytes.extend_from_slice(&first.to_le_bytes());
        bytes.extend_from_slice(&step.to_le_bytes());
    }
    for (input, value) in kernel.inputs.iter().zip(values) {
        match (&input.kind, value) {
            (InputKind::Scalar(Elem::Int), Value::Int(i)) => bytes.extend_from_slice(&i.to_le_bytes()),
            (InputKind::Scalar(Elem::Dec), v) => bytes.extend_from_slice(&v.as_f64()?.to_le_bytes()),
            (InputKind::Scalar(Elem::Bool), Value::Bool(b)) => bytes.extend_from_slice(&u64::from(*b).to_le_bytes()),
            (InputKind::Scalar(Elem::Single), v) => {
                bytes.extend_from_slice(&v.as_f32()?.to_le_bytes());
                bytes.extend_from_slice(&[0; 4]);
            }
            (InputKind::List { .. }, Value::List(xs)) => bytes.extend_from_slice(&u64::from(u32::try_from(xs.len()).ok()?).to_le_bytes()),
            _ => return None,
        }
    }
    Some(bytes)
}

/// A list's items as the GPU keeps them (at least 8 bytes: buffers can't be empty).
fn encode(elem: Elem, items: &[Value]) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(8 * items.len().max(1));
    for item in items {
        match (elem, item) {
            (Elem::Int, Value::Int(i)) => bytes.extend_from_slice(&i.to_le_bytes()),
            (Elem::Dec, v) => bytes.extend_from_slice(&v.as_f64()?.to_le_bytes()),
            (Elem::Bool, Value::Bool(b)) => bytes.extend_from_slice(&u32::from(*b).to_le_bytes()),
            (Elem::Single, v) => bytes.extend_from_slice(&v.as_f32()?.to_le_bytes()),
            _ => return None,
        }
    }
    if bytes.len() < 8 {
        bytes.resize(8, 0);
    }
    Some(bytes)
}

fn decode(elem: Elem, bytes: &[u8], len: usize) -> Vec<Value> {
    let width = if matches!(elem, Elem::Bool | Elem::Single) { 4 } else { 8 };
    bytes
        .chunks_exact(width)
        .take(len)
        .map(|c| match elem {
            Elem::Int => Value::Int(i64::from_le_bytes(c.try_into().unwrap_or([0; 8]))),
            Elem::Dec => Value::Dec(f64::from_le_bytes(c.try_into().unwrap_or([0; 8]))),
            Elem::Bool => Value::Bool(u32::from_le_bytes(c.try_into().unwrap_or([0; 4])) != 0),
            Elem::Single => Value::Single(f32::from_le_bytes(c.try_into().unwrap_or([0; 4]))),
        })
        .collect()
}

/// Runs the kernel. Gives `Some(true)` when it ran without a failure (and the
/// lists are changed), `Some(false)` when an iteration failed, `None` when the
/// GPU couldn't run it.
fn dispatch(gpu: &Gpu, pipeline: &wgpu::ComputePipeline, kernel: &Kernel, values: &mut [Value], range: Option<(i64, i64, i64)>, count: u32) -> Option<bool> {
    let device = &gpu.device;
    let storage = |contents: &[u8], extra: wgpu::BufferUsages| {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents, usage: wgpu::BufferUsages::STORAGE | extra })
    };
    let params = storage(&params(kernel, values, range, count)?, wgpu::BufferUsages::empty());
    let failed = storage(&[0u8; 4], wgpu::BufferUsages::COPY_SRC);
    let mut lists = Vec::new(); // (input index, elem, length, buffer)
    for (k, (input, value)) in kernel.inputs.iter().zip(values.iter()).enumerate() {
        if let (InputKind::List { elem, written }, Value::List(xs)) = (&input.kind, value) {
            let usage = if *written { wgpu::BufferUsages::COPY_SRC } else { wgpu::BufferUsages::empty() };
            lists.push((k, *elem, xs.len(), *written, storage(&encode(*elem, xs)?, usage)));
        }
    }
    let mut entries = vec![
        wgpu::BindGroupEntry { binding: 0, resource: params.as_entire_binding() },
        wgpu::BindGroupEntry { binding: 1, resource: failed.as_entire_binding() },
    ];
    for (i, list) in lists.iter().enumerate() {
        entries.push(wgpu::BindGroupEntry { binding: u32::try_from(i + 2).ok()?, resource: list.4.as_entire_binding() });
    }
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let bind = device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &pipeline.get_bind_group_layout(0), entries: &entries });
    let groups = u64::from(count).div_ceil(GROUP);
    let (x, y) = if groups <= MAX_GROUPS { (groups, 1) } else { (MAX_GROUPS, groups.div_ceil(MAX_GROUPS)) };
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bind, &[]);
        pass.dispatch_workgroups(u32::try_from(x).ok()?, u32::try_from(y).ok()?, 1);
    }
    let readback = |size: u64| device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    let flag = readback(4);
    encoder.copy_buffer_to_buffer(&failed, 0, &flag, 0, 4);
    let mut outs = Vec::new();
    for (k, elem, len, written, buffer) in &lists {
        if *written {
            let out = readback(buffer.size());
            encoder.copy_buffer_to_buffer(buffer, 0, &out, 0, buffer.size());
            outs.push((*k, *elem, *len, out));
        }
    }
    gpu.queue.submit([encoder.finish()]);
    if let Some(error) = pollster::block_on(scope.pop()) {
        report(&format!("{} couldn't run the loop: {error}", gpu.name));
        return None;
    }
    let (done, results) = mpsc::channel();
    for buffer in std::iter::once(&flag).chain(outs.iter().map(|o| &o.3)) {
        let done = done.clone();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = done.send(r.is_ok());
        });
    }
    device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
    if !results.try_iter().take(1 + outs.len()).all(|ok| ok) {
        return None;
    }
    let failed_flag = u32::from_le_bytes(flag.slice(..).get_mapped_range().ok()?.get(..4)?.try_into().ok()?);
    if failed_flag != 0 {
        return Some(false);
    }
    for (k, elem, len, out) in outs {
        let items = decode(elem, &out.slice(..).get_mapped_range().ok()?, len);
        match values.get_mut(k) {
            Some(Value::List(xs)) => *Rc::make_mut(xs) = items,
            _ => return None,
        }
    }
    Some(true)
}
