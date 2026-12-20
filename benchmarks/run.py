"""Times HUCO's native code two ways, against reference programs (reference/*.rs)
built two ways. `huco run --native` (Cranelift, compiled on each run) is measured
against the references without optimization ("C in debug": the Phase 3 goal is
within 2x); programs from `huco build` (LLVM) against the optimized references
(the Phase 4 goal is within about 1.2x). Rust stands in for C: the
references are plain loops and structs, as a C programmer would write them.

Usage: python run.py [path to huco binary] [--build] [--interpreter]
    --build        compile the references first (needs rustc)
    --interpreter  also check the interpreter against native code at the small sizes

Each benchmark runs at a size large enough that starting a process (10 to 20 ms
here) does not hide the work. Each time is the best of three runs and includes
starting the process (and, for `run --native`, checking and compiling the program;
a built program checks its source again as it starts, but is compiled beforehand).
"""
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ARGS = [a for a in sys.argv[1:] if not a.startswith("--")]
BINARY = ARGS[0] if ARGS else str(HERE / "../compiler/target/release/huco")
REFERENCE_DIR = HERE / "../compiler/target/reference"
BUILT_DIR = HERE / "../compiler/target/built"
RUNS = 3

# (small size for the interpreter check, size for timing)
SIZES = {
    "binarytrees": (12, 16),
    "fib": (32, 38),
    "mandelbrot": (600, 1600),
    "nbody": (10_000, 500_000),
    "primes": (300_000, 2_000_000),
}

BUILDS = {
    "debug": ["-C", "opt-level=0", "-C", "overflow-checks=off", "-C", "debug-assertions=off"],
    "release": ["-C", "opt-level=3"],
}


def timed(command):
    best, output = float("inf"), ""
    for _ in range(RUNS):
        start = time.perf_counter()
        result = subprocess.run(command, cwd=HERE, capture_output=True, text=True)
        best = min(best, time.perf_counter() - start)
        output = result.stdout.strip() or result.stderr.strip()
    return best, output.splitlines()[-1] if output else ""


def same_value(line):
    """A number compares by value: two printers may spell the same Decimal differently."""
    try:
        return float(line)
    except ValueError:
        return line


def executable(build, name):
    for candidate in (REFERENCE_DIR / build / name, REFERENCE_DIR / build / f"{name}.exe"):
        if candidate.exists():
            return candidate
    return None


def build_references():
    for build, flags in BUILDS.items():
        (REFERENCE_DIR / build).mkdir(parents=True, exist_ok=True)
        for source in sorted((HERE / "reference").glob("*.rs")):
            out = REFERENCE_DIR / build / source.stem
            subprocess.run(["rustc", "--edition", "2021", *flags, "-o", str(out), str(source)], check=True)


def build_huco(name):
    """`huco build` the benchmark once; gives the program, or None if that failed."""
    BUILT_DIR.mkdir(parents=True, exist_ok=True)
    out = BUILT_DIR / f"{name}.exe"
    result = subprocess.run([BINARY, "build", f"{name}.huco", "-o", str(out)], cwd=HERE, capture_output=True, text=True)
    if result.returncode != 0:
        print(f"  huco build {name} failed: {result.stderr.strip()}")
        return None
    return out


def check_interpreter(name, small):
    program = f"{name}.huco"
    interp = timed([BINARY, "run", program, str(small)])
    native = timed([BINARY, "run", "--native", program, str(small)])
    verdict = "same output" if same_value(interp[1]) == same_value(native[1]) else f"OUTPUTS DIFFER: {interp[1]!r} vs {native[1]!r}"
    print(f"  {name:<12} size {small:<9} interpreter {interp[0]:7.3f}s  native {native[0]:7.3f}s  {verdict}")


def main():
    if "--build" in sys.argv:
        build_references()
    print(f"{'benchmark':<13}{'size':>10}{'native':>9}{'built':>9}{'C debug':>10}{'C -O':>9}"
          f"{'native/debug':>14}{'built/-O':>10}  result")
    for name, (small, size) in SIZES.items():
        native = timed([BINARY, "run", "--native", f"{name}.huco", str(size)])
        program = build_huco(name)
        built = timed([str(program), str(size)]) if program else None
        refs = {b: executable(b, name) for b in BUILDS}
        times = {b: timed([str(path), str(size)]) if path else None for b, path in refs.items()}
        results = [native, built, *times.values()]
        same = "" if len({same_value(t[1]) for t in results if t}) == 1 else "  (OUTPUTS DIFFER)"
        cols = "".join(f"{t[0]:>9.3f}s" if t else f"{'-':>10}" for t in results)
        debug, optimized = times["debug"], times["release"]
        vs_debug = f"{native[0] / debug[0]:>13.2f}x" if debug else f"{'-':>14}"
        vs_o = f"{built[0] / optimized[0]:>9.2f}x" if built and optimized else f"{'-':>10}"
        print(f"{name:<13}{size:>10}{cols}{vs_debug}{vs_o}  {native[1]}{same}")
    if "--interpreter" in sys.argv:
        print("Interpreter check:")
        for name, (small, _) in SIZES.items():
            check_interpreter(name, small)


if __name__ == "__main__":
    main()
