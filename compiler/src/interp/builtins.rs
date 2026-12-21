//! The core prelude's phrases, built into the interpreter (spec/05-vocabulary.md §5.4).
//!
//! Each phrase is found by its call pattern (`length of _`). Arguments arrive already
//! matched to an overload; `changing` arguments are changed in `args` and copied back
//! by the caller.

use std::cmp::Ordering;
use std::io::{BufRead, ErrorKind, Write};
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::ops::{decimal_to_integer, DIVIDE_BY_ZERO, TOO_BIG};
use super::value::{compare, quote, text_form, Value};
use super::{failure, Interpreter, Interrupt, R};
use crate::token::Span;

type Out = Result<Value, String>;

pub(crate) fn seed(seed: Option<u64>) -> u64 {
    let s = seed.unwrap_or_else(|| SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64));
    s | 1 // xorshift needs a non-zero state
}

/// xorshift64*: small and fast; fine for games and examples, not for cryptography.
pub(crate) fn next_random(state: &mut u64) -> u64 {
    *state ^= *state >> 12;
    *state ^= *state << 25;
    *state ^= *state >> 27;
    state.wrapping_mul(0x2545_F491_4F6C_DD1D)
}

/// What a built-in phrase needs from whoever runs the program: the interpreter, or
/// the native runtime.
pub(crate) trait Host {
    fn rng(&mut self) -> &mut u64;
    fn args(&self) -> Vec<String>;
    fn out(&mut self) -> &mut dyn Write;
    fn input(&mut self) -> &mut dyn BufRead;
}

/// Why a built-in phrase did not give back a value.
#[derive(Debug)]
pub(crate) enum BuiltinError {
    Fail(String),
    Exit(i32),
    Missing,
}

/// Runs a built-in phrase. `changing` arguments are changed in `args`.
pub(crate) fn run_builtin(host: &mut dyn Host, name: &str, args: &mut [Value]) -> Result<Value, BuiltinError> {
    if name == "next request to _" {
        // Waiting for a request can take any time: show what the program said first.
        let _ = host.out().flush();
    }
    let found = numbers(host, name, args)
        .or_else(|| collections(name, args))
        .or_else(|| text(name, args))
        .or_else(|| super::json::phrases(name, args))
        .or_else(|| super::web::phrases(name, args));
    let result = match found {
        Some(result) => result,
        None => system(host, name, args)?.ok_or(BuiltinError::Missing)?,
    };
    result.map_err(BuiltinError::Fail)
}

pub(crate) fn call_builtin(interp: &mut Interpreter, name: &str, args: &mut [Value], span: Span) -> R<Value> {
    run_builtin(interp, name, args).map_err(|e| match e {
        BuiltinError::Fail(m) => failure(m, span),
        BuiltinError::Exit(code) => Interrupt::Exit(code),
        BuiltinError::Missing => failure(format!("The built-in phrase `{name}` is not available yet."), span),
    })
}

impl Host for Interpreter<'_> {
    fn rng(&mut self) -> &mut u64 {
        &mut self.rng
    }

    fn args(&self) -> Vec<String> {
        self.args.clone()
    }

    fn out(&mut self) -> &mut dyn Write {
        &mut *self.out
    }

    fn input(&mut self) -> &mut dyn BufRead {
        &mut *self.input
    }
}

// ----- argument helpers -----

fn int(v: &Value) -> Result<i64, String> {
    match v {
        Value::Int(i) => Ok(*i),
        other => Err(format!("I expected a whole number, but got {}.", other.describe())),
    }
}

fn dec(v: &Value) -> Result<f64, String> {
    v.as_f64().ok_or_else(|| format!("I expected a number, but got {}.", v.describe()))
}

fn txt(v: &Value) -> Result<&str, String> {
    match v {
        Value::Text(t) => Ok(t),
        other => Err(format!("I expected text, but got {}.", other.describe())),
    }
}

fn items(v: &Value) -> Result<&[Value], String> {
    match v {
        Value::List(xs) | Value::Set(xs) => Ok(xs),
        other => Err(format!("I expected a list, but got {}.", other.describe())),
    }
}

fn texts(xs: impl IntoIterator<Item = impl Into<Rc<str>>>) -> Value {
    Value::list(xs.into_iter().map(|s| Value::Text(s.into())).collect())
}

fn non_empty(xs: &[Value]) -> Result<&[Value], String> {
    if xs.is_empty() { Err("The list is empty.".into()) } else { Ok(xs) }
}

/// Sorts values that can be put in order (numbers or texts); stable.
fn sorted(xs: &[Value]) -> Result<Vec<Value>, String> {
    if let Some(bad) = xs.iter().find(|x| xs.first().is_some_and(|first| compare(first, x).is_none())) {
        return Err(format!("I can't put {} in order with the other items.", bad.describe()));
    }
    let mut out = xs.to_vec();
    out.sort_by(|a, b| compare(a, b).unwrap_or(Ordering::Equal));
    Ok(out)
}

pub(crate) fn extreme(xs: &[Value], want: Ordering) -> Out {
    let sorted = sorted(non_empty(xs)?)?;
    let pick = if want == Ordering::Greater { sorted.last() } else { sorted.first() };
    Ok(pick.cloned().unwrap_or(Value::Nothing))
}

// ----- groups -----

fn numbers(host: &mut dyn Host, name: &str, a: &[Value]) -> Option<Out> {
    Some(match name {
        "quotient of _ and _" | "remainder of _ and _" => (|| {
            let (x, y) = (int(&a[0])?, int(&a[1])?);
            if y == 0 {
                return Err(DIVIDE_BY_ZERO.to_string());
            }
            let r = if name.starts_with("quotient") { x.checked_div(y) } else { x.checked_rem(y) };
            r.map(Value::Int).ok_or_else(|| TOO_BIG.to_string())
        })(),
        "absolute value of _" => match &a[0] {
            Value::Int(i) => i.checked_abs().map(Value::Int).ok_or_else(|| TOO_BIG.to_string()),
            Value::Single(s) => Ok(Value::Single(s.abs())),
            v => dec(v).map(|d| Value::Dec(d.abs())),
        },
        "square root of _" => dec(&a[0]).and_then(|d| {
            if d < 0.0 {
                Err("A negative number has no square root.".into())
            } else if matches!(a[0], Value::Single(_)) {
                Ok(Value::Single(d.sqrt() as f32)) // exact: see `ops::single_arithmetic`
            } else {
                Ok(Value::Dec(d.sqrt()))
            }
        }),
        "power of _ and _" => match (&a[0], &a[1]) {
            (Value::Int(x), Value::Int(y)) => match u32::try_from(*y) {
                Ok(y) => x.checked_pow(y).map(Value::Int).ok_or_else(|| TOO_BIG.to_string()),
                Err(_) => Err("A whole-number power must be 0 or more; use Decimals for other powers.".into()),
            },
            (Value::Single(_), _) | (_, Value::Single(_)) => dec(&a[0]).and_then(|x| Ok(Value::Single(x.powf(dec(&a[1])?) as f32))),
            (x, y) => dec(x).and_then(|x| Ok(Value::Dec(x.powf(dec(y)?)))),
        },
        "round _" => dec(&a[0]).and_then(|d| decimal_to_integer(d.round())),
        "floor of _" => dec(&a[0]).and_then(|d| decimal_to_integer(d.floor())),
        "ceiling of _" => dec(&a[0]).and_then(|d| decimal_to_integer(d.ceil())),
        "smaller of _ and _" => extreme(a, Ordering::Less),
        "larger of _ and _" => extreme(a, Ordering::Greater),
        "random number from _ to _" => (|| {
            let (lo, hi) = (int(&a[0])?, int(&a[1])?);
            if lo > hi {
                return Err(format!("The lowest number ({lo}) is more than the highest ({hi})."));
            }
            let width = (hi as i128 - lo as i128 + 1) as u128;
            let r = (next_random(host.rng()) as u128) % width;
            Ok(Value::Int((lo as i128 + r as i128) as i64))
        })(),
        "random decimal" => Ok(Value::Dec((next_random(host.rng()) >> 11) as f64 / (1u64 << 53) as f64)),
        _ => return None,
    })
}

fn collections(name: &str, a: &mut [Value]) -> Option<Out> {
    Some(match name {
        "length of _" => Ok(Value::Int(match &a[0] {
            Value::Text(t) => t.chars().count(),
            Value::List(xs) | Value::Set(xs) => xs.len(),
            Value::Map(m) => m.len(),
            other => return Some(Err(format!("{} has no length.", other.describe()))),
        } as i64)),
        "first item of _" => items(&a[0]).and_then(non_empty).map(|xs| xs[0].clone()),
        "last item of _" => items(&a[0]).and_then(non_empty).map(|xs| xs[xs.len() - 1].clone()),
        "items from _ to _ of _" => (|| {
            let (i, j, xs) = (int(&a[0])?, int(&a[1])?, items(&a[2])?);
            if i < 1 || j > xs.len() as i64 || i > j + 1 {
                return Err(format!("There are no items {i} to {j}; the list has {} items.", xs.len()));
            }
            Ok(Value::list(xs[(i - 1) as usize..j as usize].to_vec()))
        })(),
        "sum of _" => items(&a[0]).and_then(|xs| {
            xs.iter().try_fold(Value::Int(0), |acc, x| super::ops::arithmetic(crate::ast::BinOp::Add, &acc, x))
        }),
        "largest in _" => items(&a[0]).and_then(|xs| extreme(xs, Ordering::Greater)),
        "smallest in _" => items(&a[0]).and_then(|xs| extreme(xs, Ordering::Less)),
        "position of _ in _" => items(&a[1]).map(|xs| match xs.iter().position(|x| *x == a[0]) {
            Some(p) => Value::Int(p as i64 + 1),
            None => Value::Nothing,
        }),
        "sorted copy of _" => items(&a[0]).and_then(sorted).map(Value::list),
        "reversed copy of _" => items(&a[0]).map(|xs| Value::list(xs.iter().rev().cloned().collect())),
        "sort _" => items(&a[0]).and_then(sorted).map(|xs| {
            a[0] = Value::list(xs);
            Value::Nothing
        }),
        "reverse _" => items(&a[0]).map(|xs| Value::list(xs.iter().rev().cloned().collect())).map(|reversed| {
            a[0] = reversed;
            Value::Nothing
        }),
        "insert _ at position _ in _" => (|| {
            let p = int(&a[1])?;
            let mut xs = items(&a[2])?.to_vec();
            if p < 1 || p as usize > xs.len() + 1 {
                return Err(format!("There is no position {p}; the list has {} items.", xs.len()));
            }
            xs.insert(p as usize - 1, a[0].clone());
            a[2] = Value::list(xs);
            Ok(Value::Nothing)
        })(),
        "keys of _" | "values of _" => match &a[0] {
            Value::Map(m) => {
                let keys = name.starts_with("keys");
                Ok(Value::list(m.iter().map(|(k, v)| if keys { k.clone() } else { v.clone() }).collect()))
            }
            other => Err(format!("I expected a map, but got {}.", other.describe())),
        },
        "_ is empty" => Ok(Value::Bool(match &a[0] {
            Value::Text(t) => t.is_empty(),
            Value::List(xs) | Value::Set(xs) => xs.is_empty(),
            Value::Map(m) => m.is_empty(),
            other => return Some(Err(format!("{} can't be empty.", other.describe()))),
        })),
        _ => return None,
    })
}

fn text(name: &str, a: &mut [Value]) -> Option<Out> {
    // A macro, not a closure, so `a` is only borrowed while each argument is read.
    macro_rules! t {
        ($i:expr) => {
            txt(&a[$i]).map(str::to_string)
        };
    }
    Some(match name {
        "uppercase of _" => t!(0).map(|s| Value::text(s.to_uppercase())),
        "lowercase of _" => t!(0).map(|s| Value::text(s.to_lowercase())),
        "trimmed _" => t!(0).map(|s| Value::text(s.trim())),
        "words of _" => t!(0).map(|s| texts(s.split_whitespace())),
        "lines of _" => t!(0).map(|s| texts(s.lines())),
        "characters of _" => t!(0).map(|s| texts(s.chars().map(String::from))),
        "parts of _ split by _" => t!(0).and_then(|s| {
            let sep = t!(1)?;
            if sep.is_empty() { Err("The separator can't be empty text.".into()) } else { Ok(texts(s.split(sep.as_str()))) }
        }),
        "join _ with _" => (|| {
            let sep = t!(1)?;
            let parts: Result<Vec<String>, String> = items(&a[0])?.iter().map(|p| txt(p).map(str::to_string)).collect();
            Ok(Value::text(parts?.join(&sep)))
        })(),
        "replace every _ with _ in _" => (|| {
            let (old, new, s) = (t!(0)?, t!(1)?, t!(2)?);
            if old.is_empty() {
                return Err("The text to replace can't be empty.".into());
            }
            a[2] = Value::text(s.replace(&old, &new));
            Ok(Value::Nothing)
        })(),
        "_ starts with _" => t!(0).and_then(|s| Ok(Value::Bool(s.starts_with(&t!(1)?)))),
        "_ ends with _" => t!(0).and_then(|s| Ok(Value::Bool(s.ends_with(&t!(1)?)))),
        _ => return None,
    })
}

fn file_error(path: &str, err: &std::io::Error) -> String {
    match err.kind() {
        ErrorKind::NotFound => format!("The file {} does not exist.", quote(path)),
        _ => format!("The file {} could not be used: {err}.", quote(path)),
    }
}

fn read_file(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| file_error(path, &e))
}

/// The names of the files in a folder, sorted.
fn folder_files(path: &str) -> Out {
    let entries = std::fs::read_dir(path).map_err(|e| match e.kind() {
        ErrorKind::NotFound => format!("The folder {} does not exist.", quote(path)),
        _ => format!("The folder {} could not be read: {e}.", quote(path)),
    })?;
    let mut names: Vec<String> = entries.filter_map(Result::ok).filter(|e| e.path().is_file()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    Ok(texts(names))
}

/// Phrases that touch the outside world. `Err` here is only for `end program`.
fn system(host: &mut dyn Host, name: &str, a: &[Value]) -> Result<Option<Out>, BuiltinError> {
    let path = || txt(a.last().unwrap_or(&Value::Nothing)).map(str::to_string);
    Ok(Some(match name {
        "answer to _" => answer(host, &a[0]),
        "contents of file _" => path().and_then(|p| read_file(&p)).map(Value::text),
        "lines of file _" => path().and_then(|p| read_file(&p)).map(|s| texts(s.lines())),
        "save _ to file _" | "append _ to file _" => (|| {
            let (content, p) = (txt(&a[0])?, path()?);
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .append(name.starts_with("append"))
                .truncate(name.starts_with("save"))
                .open(&p)
                .map_err(|e| file_error(&p, &e))?;
            file.write_all(content.as_bytes()).map_err(|e| file_error(&p, &e))?;
            Ok(Value::Nothing)
        })(),
        "file _ exists" => path().map(|p| Value::Bool(std::path::Path::new(&p).is_file())),
        "files in folder _" => path().and_then(|p| folder_files(&p)),
        "folder _ exists" => path().map(|p| Value::Bool(std::path::Path::new(&p).is_dir())),
        "make folder _" => path().and_then(|p| std::fs::create_dir_all(&p).map(|_| Value::Nothing).map_err(|e| format!("The folder {} could not be made: {e}.", quote(&p)))),
        "delete file _" => path().and_then(|p| std::fs::remove_file(&p).map(|_| Value::Nothing).map_err(|e| file_error(&p, &e))),
        "current time" => Ok(Value::Dec(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64()))),
        "wait _ seconds" => dec(&a[0]).and_then(|s| {
            if !(0.0..=1e9).contains(&s) {
                return Err("The time to wait must be a positive number of seconds.".into());
            }
            std::thread::sleep(Duration::from_secs_f64(s));
            Ok(Value::Nothing)
        }),
        "command-line arguments" => Ok(texts(host.args())),
        "end program with code _" => match int(&a[0]) {
            Ok(code) => {
                let _ = host.out().flush();
                return Err(BuiltinError::Exit(i32::try_from(code).unwrap_or(1)));
            }
            Err(m) => Err(m),
        },
        _ => return Ok(None),
    }))
}

/// `answer to prompt`: shows the prompt and reads one line (spec §5.4).
fn answer(host: &mut dyn Host, prompt: &Value) -> Out {
    let out = host.out();
    write!(out, "{}", text_form(prompt)).and_then(|_| out.flush()).map_err(|e| e.to_string())?;
    let mut line = String::new();
    match host.input().read_line(&mut line) {
        Ok(0) => Err("There is no more input.".into()),
        Ok(_) => Ok(Value::text(line.trim_end_matches(['\n', '\r']))),
        Err(e) => Err(format!("The input could not be read: {e}.")),
    }
}
