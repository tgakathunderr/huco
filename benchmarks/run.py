"""Times each benchmark with the interpreter and with native code (huco run --native).

Usage: python run.py [path to huco binary]   (default: ../compiler/target/release/huco)
"""
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
BINARY = sys.argv[1] if len(sys.argv) > 1 else str(HERE / "../compiler/target/release/huco")


def timed(args):
    start = time.perf_counter()
    result = subprocess.run([BINARY, "run", *args], cwd=HERE, capture_output=True, text=True)
    return time.perf_counter() - start, result.stdout.strip() or result.stderr.strip()


def main():
    print(f"{'benchmark':<12}{'interpreter':>13}{'native':>10}{'speed-up':>10}  result")
    for program in sorted(HERE.glob("*.huco")):
        interp_time, interp_out = timed([program.name])
        native_time, native_out = timed(["--native", program.name])
        same = "" if interp_out == native_out else "  (OUTPUTS DIFFER)"
        print(f"{program.stem:<12}{interp_time:>12.3f}s{native_time:>9.3f}s"
              f"{interp_time / native_time:>9.1f}x  {native_out}{same}")


if __name__ == "__main__":
    main()
