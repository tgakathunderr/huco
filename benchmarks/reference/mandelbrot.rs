//! Reference for mandelbrot.huco: points of a 600x600 grid inside the set.
fn main() {
    let size = std::hint::black_box(600_i64);
    let mut inside = 0;
    for py in 0..size {
        for px in 0..size {
            let cr = (px as f64 * 3.0) / size as f64 - 2.0;
            let ci = (py as f64 * 2.0) / size as f64 - 1.0;
            let (mut zr, mut zi, mut steps) = (0.0_f64, 0.0_f64, 0);
            while steps < 100 && zr * zr + zi * zi <= 4.0 {
                let next = zr * zr - zi * zi + cr;
                zi = 2.0 * zr * zi + ci;
                zr = next;
                steps += 1;
            }
            if steps == 100 {
                inside += 1;
            }
        }
    }
    println!("{inside}");
}
