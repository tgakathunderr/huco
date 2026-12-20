"""Times each benchmark with the interpreter, with native code (huco run --native)
and, when built, with a reference program compiled by LLVM (reference/*.rs).

Usage: python run.py [path to huco binary] [--native-only]
       (default binary: ../compiler/target/release/huco)

Build the references first:
    rustc -O -o ../compiler/target/reference/NAME reference/NAME.rs

Each time is the best of three runs, and includes starting the process (and, for
native code, compiling the program).
"""
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ARGS = [a for a in sys.argv[1:] if not a.startswith("--")]
BINARY = ARGS[0] if ARGS else str(HERE / "../compiler/target/release/huco")
NATIVE_ONLY = "--native-only" in sys.argv
REFERENCE_DIR = HERE / "../compiler/target/reference"
RUNS = 3


def timed(command):
    best, output = float("inf"), ""
    for _ in range(RUNS):
        start = time.perf_counter()
        result = subprocess.run(command, cwd=HERE, capture_output=True, text=True)
        best = min(best, time.perf_counter() - start)
        output = result.stdout.strip() or result.stderr.strip()
    return best, output.splitlines()[-1] if output else ""


def reference(name):
    for candidate in (REFERENCE_DIR / name, REFERENCE_DIR / f"{name}.exe"):
        if candidate.exists():
            return timed([str(candidate)])
    return None


def main():
    print(f"{'benchmark':<13}{'interpreter':>12}{'native':>9}{'reference':>11}{'native/ref':>12}  result")
    for program in sorted(HERE.glob("*.huco")):
        interp = (float("nan"), "") if NATIVE_ONLY else timed([BINARY, "run", program.name])
        native = timed([BINARY, "run", "--native", program.name])
        ref = reference(program.stem)
        outputs = [native[1]] + ([interp[1]] if not NATIVE_ONLY else []) + ([ref[1]] if ref else [])
        same = "" if len(set(outputs)) == 1 else "  (OUTPUTS DIFFER)"
        ref_time = f"{ref[0]:>10.3f}s" if ref else f"{'-':>11}"
        ratio = f"{native[0] / ref[0]:>11.2f}x" if ref else f"{'-':>12}"
        print(f"{program.stem:<13}{interp[0]:>11.3f}s{native[0]:>8.3f}s{ref_time}{ratio}  {native[1]}{same}")


if __name__ == "__main__":
    main()
