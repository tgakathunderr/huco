//! Reference for fib.huco, written as a C programmer would (plain i64 arithmetic).
fn fib(n: i64) -> i64 {
    if n < 2 { n } else { fib(n - 1) + fib(n - 2) }
}

fn main() {
    println!("{}", fib(std::hint::black_box(32)));
}
