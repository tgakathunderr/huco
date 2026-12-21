//! What a kernel's buffers hold: the parameters block, each input's buffers
//! before the run (`initial`), and what the results change after it (`apply`).
//! Kept apart from `device` so the layouts can be tested without a GPU.

use std::rc::Rc;

use super::{parts, Elem, InputKind, Kernel, Part, Shape};
use crate::interp::value::Value;

/// One buffer: its input, its part, its first contents, and whether the run
/// changes it (so it is read back).
pub struct Initial {
    pub input: usize,
    pub part: Part,
    pub bytes: Vec<u8>,
    pub read_back: bool,
}

/// The parameters block: every field 8 bytes, in the kernel's order.
pub fn params(kernel: &Kernel, values: &[Value], range: Option<(i64, i64, i64)>, count: u32) -> Option<Vec<u8>> {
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
            (InputKind::List { .. } | InputKind::Records { .. }, Value::List(xs)) => {
                bytes.extend_from_slice(&u64::from(u32::try_from(xs.len()).ok()?).to_le_bytes());
            }
            (InputKind::Reduce { .. }, _) => {}
            _ => return None,
        }
    }
    Some(bytes)
}

/// Every buffer of the kernel's inputs, in binding order. `count` is the number
/// of iterations and `groups` the number of workgroups run.
pub fn initial(kernel: &Kernel, values: &[Value], count: usize, groups: usize) -> Option<Vec<Initial>> {
    let mut out = Vec::new();
    for (k, part) in parts(&kernel.inputs) {
        let (bytes, read_back) = match (&kernel.inputs[k].kind, part, values.get(k)?) {
            (InputKind::List { elem, written }, _, Value::List(xs)) => (encode(*elem, xs)?, *written),
            (InputKind::Records { fields }, Part::Field(f), Value::List(xs)) => {
                let field = fields.get(f)?;
                let items: Option<Vec<Value>> = xs
                    .iter()
                    .map(|x| match x {
                        Value::Record(r) => r.values.get(field.position).cloned(),
                        _ => None,
                    })
                    .collect();
                (encode(field.elem, &items?)?, field.written)
            }
            (InputKind::Reduce { .. }, Part::Sums, _) => (zeros(24 * groups), true),
            (InputKind::Reduce { elem, .. }, Part::Values, _) => (zeros(width(*elem) * slots(*elem, count, groups)), true),
            (InputKind::Reduce { elem, .. }, Part::Flags, _) => (zeros(4 * slots(*elem, count, groups)), true),
            _ => return None,
        };
        out.push(Initial { input: k, part, bytes, read_back });
    }
    Some(out)
}

/// How many results a reduction of this type keeps: one per workgroup for
/// Integers, one per iteration otherwise (see `reduce`).
fn slots(elem: Elem, count: usize, groups: usize) -> usize {
    if super::reduce::per_group(elem) {
        groups
    } else {
        count
    }
}

/// Changes `values` by the buffers read back (input, part, bytes, in binding
/// order). Gives `Some(false)` when a reduction overflowed, so nothing changed
/// and the CPU must run the loop; `None` when the results make no sense.
pub fn apply(kernel: &Kernel, values: &mut [Value], outs: Vec<(usize, Part, Vec<u8>)>) -> Option<bool> {
    let mut changes = Vec::new();
    let mut reductions: Vec<(usize, Vec<Vec<u8>>)> = Vec::new();
    for (k, part, bytes) in outs {
        match &kernel.inputs.get(k)?.kind {
            InputKind::Reduce { .. } => match reductions.last_mut() {
                Some((j, bufs)) if *j == k => bufs.push(bytes),
                _ => reductions.push((k, vec![bytes])),
            },
            _ => changes.push((k, part, bytes)),
        }
    }
    let mut results = Vec::new();
    for (k, bufs) in reductions {
        let InputKind::Reduce { elem, op } = kernel.inputs.get(k)?.kind else { return None };
        match super::reduce::fold(op, elem, values.get(k)?, &bufs)? {
            Ok(v) => results.push((k, v)),
            Err(()) => return Some(false),
        }
    }
    for (k, part, bytes) in changes {
        change(kernel, values, k, part, &bytes)?;
    }
    for (k, v) in results {
        *values.get_mut(k)? = v;
    }
    Some(true)
}

/// Writes back one list, or one field of the records of a list.
fn change(kernel: &Kernel, values: &mut [Value], k: usize, part: Part, bytes: &[u8]) -> Option<()> {
    let Some(Value::List(xs)) = values.get_mut(k) else { return None };
    let items = Rc::make_mut(xs);
    match (&kernel.inputs.get(k)?.kind, part) {
        (InputKind::List { elem, .. }, _) => *items = decode(*elem, bytes, items.len()),
        (InputKind::Records { fields }, Part::Field(f)) => {
            let field = fields.get(f)?;
            for (item, v) in items.iter_mut().zip(decode(field.elem, bytes, usize::MAX)) {
                let Value::Record(r) = item else { return None };
                *Rc::make_mut(r).values.get_mut(field.position)? = v;
            }
        }
        _ => return None,
    }
    Some(())
}

fn zeros(n: usize) -> Vec<u8> {
    vec![0; n.max(8)]
}

fn width(elem: Elem) -> usize {
    if matches!(elem, Elem::Bool | Elem::Single) {
        4
    } else {
        8
    }
}

/// A list's items as the GPU keeps them (at least 8 bytes: buffers can't be empty).
pub fn encode(elem: Elem, items: &[Value]) -> Option<Vec<u8>> {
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

/// At most `len` items from a buffer.
pub fn decode(elem: Elem, bytes: &[u8], len: usize) -> Vec<Value> {
    bytes
        .chunks_exact(width(elem))
        .take(len)
        .map(|c| match elem {
            Elem::Int => Value::Int(i64::from_le_bytes(c.try_into().unwrap_or([0; 8]))),
            Elem::Dec => Value::Dec(f64::from_le_bytes(c.try_into().unwrap_or([0; 8]))),
            Elem::Bool => Value::Bool(u32::from_le_bytes(c.try_into().unwrap_or([0; 4])) != 0),
            Elem::Single => Value::Single(f32::from_le_bytes(c.try_into().unwrap_or([0; 4]))),
        })
        .collect()
}
