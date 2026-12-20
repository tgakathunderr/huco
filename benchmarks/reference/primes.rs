//! Reference for primes.huco: trial division below 300,000.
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
    let limit = std::hint::black_box(300_000);
    println!("{}", (1..=limit).filter(|&n| is_prime(n)).count());
}
