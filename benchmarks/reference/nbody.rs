//! Reference for nbody.huco: the Sun and four planets for a number of steps (default 10,000).
use std::f64::consts::PI;

#[derive(Clone, Copy)]
struct Body {
    x: f64,
    y: f64,
    z: f64,
    vx: f64,
    vy: f64,
    vz: f64,
    mass: f64,
}

const SOLAR_MASS: f64 = 4.0 * PI * PI;
const YEAR: f64 = 365.24;

fn body(p: [f64; 7]) -> Body {
    Body { x: p[0], y: p[1], z: p[2], vx: p[3] * YEAR, vy: p[4] * YEAR, vz: p[5] * YEAR, mass: p[6] * SOLAR_MASS }
}

fn energy(b: &[Body]) -> f64 {
    let mut e = 0.0;
    for i in 0..b.len() {
        e += 0.5 * b[i].mass * (b[i].vx * b[i].vx + b[i].vy * b[i].vy + b[i].vz * b[i].vz);
        for j in i + 1..b.len() {
            let (dx, dy, dz) = (b[i].x - b[j].x, b[i].y - b[j].y, b[i].z - b[j].z);
            e -= (b[i].mass * b[j].mass) / (dx * dx + dy * dy + dz * dz).sqrt();
        }
    }
    e
}

fn advance(b: &mut [Body], dt: f64) {
    for i in 0..b.len() {
        for j in i + 1..b.len() {
            let (dx, dy, dz) = (b[i].x - b[j].x, b[i].y - b[j].y, b[i].z - b[j].z);
            let d2 = dx * dx + dy * dy + dz * dz;
            let mag = dt / (d2 * d2.sqrt());
            let (mi, mj) = (b[i].mass, b[j].mass);
            b[i].vx -= dx * mj * mag;
            b[i].vy -= dy * mj * mag;
            b[i].vz -= dz * mj * mag;
            b[j].vx += dx * mi * mag;
            b[j].vy += dy * mi * mag;
            b[j].vz += dz * mi * mag;
        }
    }
    for p in b.iter_mut() {
        p.x += dt * p.vx;
        p.y += dt * p.vy;
        p.z += dt * p.vz;
    }
}

fn main() {
    let mut b = vec![
        body([0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0]),
        body([4.84143144246472090, -1.16032004402742839, -0.103622044471123109, 0.00166007664274403694, 0.00769901118419740425, -0.0000690460016972063023, 0.000954791938424326609]),
        body([8.34336671824457987, 4.12479856412430479, -0.403523417114321381, -0.00276742510726862411, 0.00499852801234917238, 0.0000230417297573763929, 0.000285885980666130812]),
        body([12.8943695621391310, -15.1111514016986312, -0.223307578892655734, 0.00296460137564761618, 0.00237847173959480950, -0.0000296589568540237556, 0.0000436624404335156298]),
        body([15.3796971148509165, -25.9193146099879641, 0.179258772950371181, 0.00268067772490389322, 0.00162824170038242295, -0.0000951592254519715870, 0.0000515138902046611451]),
    ];
    let (px, py, pz) = b.iter().fold((0.0, 0.0, 0.0), |(x, y, z), p| (x + p.vx * p.mass, y + p.vy * p.mass, z + p.vz * p.mass));
    b[0].vx = -px / SOLAR_MASS;
    b[0].vy = -py / SOLAR_MASS;
    b[0].vz = -pz / SOLAR_MASS;
    println!("{:.17}", energy(&b));
    for _ in 0..size(10_000) {
        advance(&mut b, 0.01);
    }
    println!("{:.17}", energy(&b));
}

/// The size given after the program name, or `default`.
fn size(default: i64) -> i64 {
    std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(default)
}
