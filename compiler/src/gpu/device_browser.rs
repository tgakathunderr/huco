//! In a browser every GPU loop runs on the CPU, with the same results.

use super::Kernel;
use crate::interp::value::Value;

/// Never runs the loop: the caller then runs it as an ordinary loop.
pub fn run(_: &Kernel, _: &mut [Value], _: Option<(i64, i64, i64)>) -> bool {
    false
}
