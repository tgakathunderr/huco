//! The native runtime: functions compiled HUCO code calls for output, failures,
//! `try`, phrase calls and number phrases. Messages and formatting are shared with
//! the interpreter, so a program behaves the same either way.
//!
//! Compiled code runs on one thread; the runtime's state lives in a thread-local.
//! A failure inside a `try` sets `FAILING`, which compiled code tests after each
//! call that can fail; outside a `try` a failure ends the program at once.

use std::cell::{Cell, RefCell};
use std::io::{BufRead, BufReader, BufWriter, Stdout, Write};
use std::rc::Rc;
use std::sync::atomic::{AtomicI64, AtomicU8, Ordering};

use super::mir::FailKind;
use super::runtime_values::{new_val, val_ref};
use crate::ast::Type;
use crate::interp::builtins::{next_random, seed, Host};
use crate::interp::exec::show;
use crate::interp::ops::{decimal_to_integer, DIVIDE_BY_ZERO, TOO_BIG};
use crate::interp::value::{format_decimal, text_form, RecordShape, Value};
use crate::interp::{render_failure, Failure, MAX_CALL_DEPTH};
use crate::token::Span;

/// Set while a caught failure is on its way to its `try` handler.
#[export_name = "huco_failing"] // read by programs `huco build` makes
pub static FAILING: AtomicU8 = AtomicU8::new(0);

/// How many phrase calls are in progress. Compiled code keeps this up to date
/// itself, and records each call's site in `CALL_SITES`.
pub(crate) static CALL_DEPTH: AtomicI64 = AtomicI64::new(0);
pub(crate) static CALL_SITES: [AtomicI64; MAX_CALL_DEPTH] = [const { AtomicI64::new(0) }; MAX_CALL_DEPTH];

/// What the runtime knows about the program it runs.
pub(crate) struct Program {
    pub file: String,
    pub src: String,
    pub sites: Vec<(usize, usize)>,
    pub args: Vec<String>,
    pub seed: Option<u64>,
}

/// The program's texts, types and record shapes. They never change while it runs,
/// so they are kept for the whole run and read without copying.
pub(crate) struct Tables {
    pub texts: Vec<String>,
    pub types: Vec<Type>,
    pub shapes: Vec<Rc<RecordShape>>,
    /// The kernels of the program's GPU loops (see `crate::gpu`).
    pub kernels: Vec<crate::gpu::Kernel>,
}

pub(crate) struct Context {
    pub program: Program,
    out: BufWriter<Stdout>,
    input: Box<dyn BufRead>,
    rng: u64,
    try_depth: usize,
    caught: Option<(String, i64)>,
    caught_site: i64,
}

thread_local! {
    static CTX: RefCell<Option<Context>> = const { RefCell::new(None) };
    static TABLES: Cell<Option<&'static Tables>> = const { Cell::new(None) };
}

/// The program's tables (installed before it runs).
pub(crate) fn tables() -> Option<&'static Tables> {
    TABLES.with(Cell::get)
}

pub(crate) fn install(program: Program, tables: Tables) {
    // Kept until the process ends: compiled code reads them for the whole run.
    let tables: &'static Tables = Box::leak(Box::new(tables));
    TABLES.with(|t| t.set(Some(tables)));
    CALL_DEPTH.store(0, Ordering::Relaxed);
    let rng = seed(program.seed);
    let ctx = Context {
        program,
        out: BufWriter::new(std::io::stdout()),
        input: Box::new(BufReader::new(std::io::stdin())),
        rng,
        try_depth: 0,
        caught: None,
        caught_site: -1,
    };
    FAILING.store(0, Ordering::Relaxed);
    CTX.with(|c| *c.borrow_mut() = Some(ctx));
}

/// Flushes output (after the program, and before waiting or exiting).
pub(crate) fn finish() {
    with(|ctx| {
        let _ = ctx.out.flush();
    });
}

pub(crate) fn with<T>(f: impl FnOnce(&mut Context) -> T) -> Option<T> {
    CTX.with(|c| c.borrow_mut().as_mut().map(f))
}

/// The text with the given id (texts are registered by the compiler).
pub(crate) fn text(id: i64) -> &'static str {
    let found = tables().zip(usize::try_from(id).ok()).and_then(|(t, i)| t.texts.get(i));
    found.map_or("", String::as_str)
}

impl Host for Context {
    fn rng(&mut self) -> &mut u64 {
        &mut self.rng
    }

    fn args(&self) -> Vec<String> {
        self.program.args.clone()
    }

    fn out(&mut self) -> &mut dyn Write {
        &mut self.out
    }

    fn input(&mut self) -> &mut dyn BufRead {
        &mut *self.input
    }
}

fn put(text: &str) {
    with(|ctx| {
        let _ = ctx.out.write_all(text.as_bytes());
    });
}

/// Ends the program with an uncaught failure, exactly as the interpreter reports one.
fn stop(message: String, site: i64) -> ! {
    let report = with(|ctx| {
        let _ = ctx.out.flush();
        let p = &ctx.program;
        let (start, end) = usize::try_from(site).ok().and_then(|s| p.sites.get(s).copied()).unwrap_or((0, 0));
        render_failure(&Failure { message, span: Span::new(start, end) }, &p.file, &p.src)
    });
    eprintln!("{}", report.unwrap_or_default());
    std::process::exit(1);
}

/// Reports a failure: caught by the innermost `try`, or the end of the program.
pub(crate) fn fail(message: String, site: i64) {
    let in_try = with(|ctx| ctx.try_depth > 0).unwrap_or(false);
    if !in_try {
        stop(message, site);
    }
    with(|ctx| ctx.caught = Some((message, site)));
    FAILING.store(1, Ordering::Relaxed);
}

/// The value of a result, or a failure (and a stand-in value).
pub(crate) fn or_fail<T: Default>(result: Result<T, String>, site: i64) -> T {
    result.unwrap_or_else(|message| {
        fail(message, site);
        T::default()
    })
}

pub(crate) fn exit_program(code: i32) -> ! {
    finish();
    std::process::exit(code);
}

// ----- output -----

pub(crate) extern "C" fn rt_write_text(id: i64) {
    put(text(id));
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

pub(crate) extern "C" fn rt_write_val(v: i64) {
    // SAFETY: compiled code passes a live value it owns (see runtime_values).
    put(&text_form(unsafe { val_ref(v) }));
}

pub(crate) extern "C" fn rt_newline() {
    put("\n");
}

// ----- failures -----

pub(crate) extern "C" fn rt_fail(kind: i64, site: i64) {
    let message = match kind {
        k if k == FailKind::TooBig as i64 => TOO_BIG.to_string(),
        k if k == FailKind::DivideByZero as i64 => DIVIDE_BY_ZERO.to_string(),
        k if k == FailKind::ZeroStep as i64 => "The step of a counting loop can't be 0.".to_string(),
        _ => format!("Phrases called each other too deeply (more than {MAX_CALL_DEPTH} calls at once)."),
    };
    fail(message, site);
}

pub(crate) extern "C" fn rt_fail_no_value(id: i64) {
    let depth = CALL_DEPTH.load(Ordering::Relaxed);
    let site = usize::try_from(depth - 1).ok().and_then(|d| CALL_SITES.get(d)).map_or(-1, |s| s.load(Ordering::Relaxed));
    fail(text(id).to_string(), site);
}

/// A failure with one of the program's texts, at a given site.
pub(crate) extern "C" fn rt_fail_text(id: i64, site: i64) {
    fail(text(id).to_string(), site);
}

pub(crate) extern "C" fn rt_fail_value(v: i64, site: i64) {
    // SAFETY: as in `rt_write_val`.
    fail(text_form(unsafe { val_ref(v) }), site);
}

pub(crate) extern "C" fn rt_check_failed(id: i64, site: i64) {
    fail(format!("This check failed: {}", text(id)), site);
}

pub(crate) extern "C" fn rt_check_failed_sides(id: i64, left: i64, right: i64, site: i64) {
    // SAFETY: as in `rt_write_val`.
    let (l, r) = unsafe { (val_ref(left), val_ref(right)) };
    let details = format!("The left side is {} and the right side is {}.", show(l), show(r));
    fail(format!("This check failed: {}\n{details}", text(id)), site);
}

pub(crate) extern "C" fn rt_no_case_matches(v: i64, site: i64) {
    // SAFETY: as in `rt_write_val`.
    fail(format!("No case matches {}.", show(unsafe { val_ref(v) })), site);
}

// ----- phrase calls and `try` -----

/// Called by compiled code when a phrase call would go deeper than allowed.
pub(crate) extern "C" fn rt_too_deep(site: i64) {
    rt_fail(FailKind::CallDepth as i64, site);
}

pub(crate) extern "C" fn rt_try_begin() {
    with(|ctx| ctx.try_depth += 1);
}

pub(crate) extern "C" fn rt_try_end() {
    with(|ctx| ctx.try_depth = ctx.try_depth.saturating_sub(1));
}

pub(crate) extern "C" fn rt_take_failure() -> i64 {
    let (message, site) = with(|ctx| {
        ctx.try_depth = ctx.try_depth.saturating_sub(1);
        ctx.caught.take()
    })
    .flatten()
    .unwrap_or_default();
    with(|ctx| ctx.caught_site = site);
    FAILING.store(0, Ordering::Relaxed);
    new_val(Value::text(message))
}

pub(crate) extern "C" fn rt_take_failure_site() -> i64 {
    with(|ctx| ctx.caught_site).unwrap_or(-1)
}

pub(crate) extern "C" fn rt_raise(message: i64, site: i64) {
    // SAFETY: as in `rt_write_val`.
    fail(text_form(unsafe { val_ref(message) }), site);
}

// ----- numbers -----

fn to_int(result: Result<Value, String>, site: i64) -> i64 {
    match or_fail(result.map(Some), site) {
        Some(Value::Int(i)) => i,
        _ => 0,
    }
}

pub(crate) extern "C" fn rt_pow_int(x: i64, y: i64, site: i64) -> i64 {
    let result = match u32::try_from(y) {
        Ok(y) => x.checked_pow(y).ok_or_else(|| TOO_BIG.to_string()),
        Err(_) => Err("A whole-number power must be 0 or more; use Decimals for other powers.".to_string()),
    };
    or_fail(result, site)
}

pub(crate) extern "C" fn rt_pow_dec(x: f64, y: f64) -> f64 {
    x.powf(y)
}

pub(crate) extern "C" fn rt_sqrt(x: f64, site: i64) -> f64 {
    if x < 0.0 {
        fail("A negative number has no square root.".to_string(), site);
        return 0.0;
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
        fail(format!("The lowest number ({lo}) is more than the highest ({hi})."), site);
        return 0;
    }
    let width = (hi as i128 - lo as i128 + 1) as u128;
    let r = with(|ctx| next_random(&mut ctx.rng)).unwrap_or(0) as u128 % width;
    (lo as i128 + r as i128) as i64
}

pub(crate) extern "C" fn rt_random_dec() -> f64 {
    let r = with(|ctx| next_random(&mut ctx.rng)).unwrap_or(0);
    (r >> 11) as f64 / (1u64 << 53) as f64
}
