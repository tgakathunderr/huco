//! The native runtime: functions compiled HUCO code calls for printing, failures
//! and prelude phrases. Messages and number formatting are shared with the
//! interpreter, so a program prints the same thing either way.
//!
//! Compiled code runs on one thread; the runtime's state lives in a thread-local.

use std::cell::RefCell;
use std::io::{BufWriter, Stdout, Write};
use std::time::{SystemTime, UNIX_EPOCH};

use super::mir::FailKind;
use crate::interp::builtins::{next_random, seed};
use crate::interp::ops::{decimal_to_integer, DIVIDE_BY_ZERO, TOO_BIG};
use crate::interp::value::{format_decimal, Value};
use crate::interp::{render_failure, Failure, MAX_CALL_DEPTH};
use crate::token::Span;

pub(crate) struct Context {
    file: String,
    src: String,
    sites: Vec<(usize, usize)>,
    out: BufWriter<Stdout>,
    /// A failure message being collected after `rt_begin_fail`.
    failing: Option<String>,
    rng: u64,
    depth: usize,
}

thread_local! {
    static CTX: RefCell<Option<Context>> = const { RefCell::new(None) };
}

pub(crate) fn install(file: &str, src: &str, sites: Vec<(usize, usize)>, seed_value: Option<u64>) {
    let ctx = Context {
        file: file.to_string(),
        src: src.to_string(),
        sites,
        out: BufWriter::new(std::io::stdout()),
        failing: None,
        rng: seed(seed_value),
        depth: 0,
    };
    CTX.with(|c| *c.borrow_mut() = Some(ctx));
}

/// Flushes output after the main program returns normally.
pub(crate) fn finish() {
    with(|ctx| {
        let _ = ctx.out.flush();
    });
}

fn with<T>(f: impl FnOnce(&mut Context) -> T) -> Option<T> {
    CTX.with(|c| c.borrow_mut().as_mut().map(f))
}

/// Writes text to the program's output, or into a failure message being built.
fn put(text: &str) {
    with(|ctx| match &mut ctx.failing {
        Some(message) => message.push_str(text),
        None => {
            let _ = ctx.out.write_all(text.as_bytes());
        }
    });
}

/// Stops the program with a failure, exactly as the interpreter reports one.
fn stop(message: String, site: i64) -> ! {
    let report = with(|ctx| {
        let _ = ctx.out.flush();
        let (start, end) = usize::try_from(site).ok().and_then(|s| ctx.sites.get(s).copied()).unwrap_or((0, 0));
        render_failure(&Failure { message, span: Span::new(start, end) }, &ctx.file, &ctx.src)
    });
    eprintln!("{}", report.unwrap_or_default());
    std::process::exit(1);
}

fn or_stop<T>(result: Result<T, String>, site: i64) -> T {
    match result {
        Ok(v) => v,
        Err(message) => stop(message, site),
    }
}

fn to_int(result: Result<Value, String>, site: i64) -> i64 {
    match or_stop(result, site) {
        Value::Int(i) => i,
        _ => stop(TOO_BIG.to_string(), site),
    }
}

// ----- functions called by compiled code -----

pub(crate) extern "C" fn rt_write_text(ptr: i64, len: i64) {
    // SAFETY: compiled code passes the address and length of a `String` owned by
    // the MIR module, which stays alive until the program has finished.
    let bytes = unsafe { std::slice::from_raw_parts(ptr as usize as *const u8, len as usize) };
    put(&String::from_utf8_lossy(bytes));
}

pub(crate) extern "C" fn rt_write_int(x: i64) {
    put(&x.to_string());
}

pub(crate) extern "C" fn rt_write_dec(x: f64) {
    put(&format_decimal(x));
}

pub(crate) extern "C" fn rt_write_bool(b: u8) {
    put(if b != 0 { "true" } else { "false" });
}

pub(crate) extern "C" fn rt_newline() {
    put("\n");
}

pub(crate) extern "C" fn rt_begin_fail() {
    with(|ctx| ctx.failing = Some(String::new()));
}

pub(crate) extern "C" fn rt_end_fail(site: i64) {
    let message = with(|ctx| ctx.failing.take()).flatten().unwrap_or_default();
    stop(message, site);
}

pub(crate) extern "C" fn rt_fail(kind: i64, site: i64) {
    let message = match kind {
        k if k == FailKind::TooBig as i64 => TOO_BIG.to_string(),
        k if k == FailKind::DivideByZero as i64 => DIVIDE_BY_ZERO.to_string(),
        k if k == FailKind::ZeroStep as i64 => "The step of a counting loop can't be 0.".to_string(),
        k if k == FailKind::CallDepth as i64 => {
            format!("Phrases called each other too deeply (more than {MAX_CALL_DEPTH} calls at once).")
        }
        _ => "The phrase finished without giving back a value.".to_string(),
    };
    stop(message, site);
}

pub(crate) extern "C" fn rt_exit(code: i64) {
    finish();
    std::process::exit(i32::from(u8::try_from(code).unwrap_or(1)));
}

pub(crate) extern "C" fn rt_enter_call(site: i64) {
    let too_deep = with(|ctx| {
        if ctx.depth >= MAX_CALL_DEPTH {
            return true;
        }
        ctx.depth += 1;
        false
    });
    if too_deep == Some(true) {
        rt_fail(FailKind::CallDepth as i64, site);
    }
}

pub(crate) extern "C" fn rt_leave_call() {
    with(|ctx| ctx.depth = ctx.depth.saturating_sub(1));
}

pub(crate) extern "C" fn rt_pow_int(x: i64, y: i64, site: i64) -> i64 {
    let result = match u32::try_from(y) {
        Ok(y) => x.checked_pow(y).ok_or_else(|| TOO_BIG.to_string()),
        Err(_) => Err("A whole-number power must be 0 or more; use Decimals for other powers.".to_string()),
    };
    or_stop(result, site)
}

pub(crate) extern "C" fn rt_pow_dec(x: f64, y: f64) -> f64 {
    x.powf(y)
}

pub(crate) extern "C" fn rt_sqrt(x: f64, site: i64) -> f64 {
    if x < 0.0 {
        stop("A negative number has no square root.".to_string(), site);
    }
    x.sqrt()
}

pub(crate) extern "C" fn rt_round(x: f64, site: i64) -> i64 {
    to_int(decimal_to_integer(x.round()), site)
}

pub(crate) extern "C" fn rt_floor(x: f64, site: i64) -> i64 {
    to_int(decimal_to_integer(x.floor()), site)
}

pub(crate) extern "C" fn rt_ceiling(x: f64, site: i64) -> i64 {
    to_int(decimal_to_integer(x.ceil()), site)
}

pub(crate) extern "C" fn rt_trunc(x: f64, site: i64) -> i64 {
    to_int(decimal_to_integer(x.trunc()), site)
}

pub(crate) extern "C" fn rt_random_int(lo: i64, hi: i64, site: i64) -> i64 {
    if lo > hi {
        stop(format!("The lowest number ({lo}) is more than the highest ({hi})."), site);
    }
    let width = (hi as i128 - lo as i128 + 1) as u128;
    let r = with(|ctx| next_random(&mut ctx.rng)).unwrap_or(0) as u128 % width;
    (lo as i128 + r as i128) as i64
}

pub(crate) extern "C" fn rt_random_dec() -> f64 {
    let r = with(|ctx| next_random(&mut ctx.rng)).unwrap_or(0);
    (r >> 11) as f64 / (1u64 << 53) as f64
}

pub(crate) extern "C" fn rt_time() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

pub(crate) extern "C" fn rt_wait(seconds: f64, site: i64) {
    if !(0.0..=1e9).contains(&seconds) {
        stop("The time to wait must be a positive number of seconds.".to_string(), site);
    }
    finish();
    std::thread::sleep(std::time::Duration::from_secs_f64(seconds));
}
