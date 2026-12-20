//! Reference for primes.huco: primes up to a limit (default 300,000) by trial division.
fn is_prime(n: i64) -> bool {
    if n < 2 {
        return false;
    }
    let mut d = 2;
    while d * d <= n {
        if n % d == 0 {
            return false;
        }
        d += 1;
    }
    true
}

fn main() {
    let limit = size(300_000);
    let mut count = 0;
    let mut n = 1;
    while n <= limit {
        if is_prime(n) {
            count += 1;
        }
        n += 1;
    }
    println!("{count}");
}

/// The size given after the program name, or `default`.
fn size(default: i64) -> i64 {
    std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(default)
}
