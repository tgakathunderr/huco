//! Reference for fib.huco, written as a C programmer would (plain i64 arithmetic).
//! The argument is n (default 32).
fn fib(n: i64) -> i64 {
    if n < 2 { n } else { fib(n - 1) + fib(n - 2) }
}

fn main() {
    println!("{}", fib(size(32)));
}

/// The size given after the program name, or `default`.
fn size(default: i64) -> i64 {
    std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(default)
}
