//! `rt_gpu`: running a GPU loop's kernel from compiled code (see `crate::gpu`).

use super::runtime::tables;
use super::runtime_values::{array, new_val, v, val_mut};
use crate::gpu::Shape;
use crate::interp::value::Value;

/// Runs kernel `kernel` on the loop's inputs (then, for a range, its first
/// value, last value and step). Inputs marked in `written` are variables' own
/// boxes, changed in place when the loop ran. Gives a Boolean: whether it ran.
pub(crate) extern "C" fn rt_gpu(kernel: i64, written: i64, ptr: i64, len: i64, _site: i64) -> i64 {
    let found = usize::try_from(kernel).ok().and_then(|k| tables()?.kernels.get(k));
    let Some(kernel) = found else { return new_val(Value::Bool(false)) };
    // SAFETY: compiled code passes an array of `len` live value pointers.
    let pointers = unsafe { array(ptr, len) };
    let n = kernel.inputs.len();
    let range = match (&kernel.shape, pointers.get(n..)) {
        (Shape::Range, Some(&[a, b, s])) => match (v(a), v(b), v(s)) {
            (Value::Int(a), Value::Int(b), Value::Int(s)) => Some((*a, *b, *s)),
            _ => return new_val(Value::Bool(false)), // Decimal bounds: the CPU counts them
        },
        (Shape::Range, _) => return new_val(Value::Bool(false)),
        (Shape::Each { .. }, _) => None,
    };
    let Some(inputs) = pointers.get(..n) else { return new_val(Value::Bool(false)) };
    let mut values: Vec<Value> = inputs.iter().map(|&p| v(p).clone()).collect();
    let ran = crate::gpu::run(kernel, &mut values, range);
    if ran {
        for (i, (&p, value)) in inputs.iter().zip(values).enumerate() {
            if written & (1 << i) != 0 && p != 0 {
                // SAFETY: a written list is the live, unshared box of a variable or temporary.
                unsafe { *val_mut(p) = value };
            }
        }
    }
    new_val(Value::Bool(ran))
}
