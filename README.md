# HUCO (Human-Code)

HUCO is a general-purpose programming language written in plain English. It is statically typed and compiles to native code, so it is meant to be both easy to read and fast.

```huco
-- FizzBuzz
to decide if n (Integer) is divisible by d (Integer):
    return remainder of n and d is 0

for each n from 1 to 100:
    if n is divisible by 15:
        say "FizzBuzz"
    otherwise if n is divisible by 3:
        say "Fizz"
    otherwise if n is divisible by 5:
        say "Buzz"
    otherwise:
        say n
```

```huco
-- Records
a Person has:
    a name (Text)
    an age (Integer), default 0

set ada to a new Person with name "Ada" and age 36
add 1 to the age of ada
say "{the name of ada} is {the age of ada}."      -- Ada is 37.
```

It serves beginners and professionals with one language, taught in four layers:

| Layer | For | Features |
|---|---|---|
| 1. Core | Everyone | `set`, `let`, `say`, `if`, loops, lists, text, phrases |
| 2. Structure | Growing programmers | Records, choices, maps, `nothing`, failures, files, tests |
| 3. Professional | Experienced developers | Type annotations, generic phrases, data-carrying choices, `changing` inputs, parallel blocks |
| 4. Performance | Speed-critical code | Outlined in the spec |

Every layer compiles to the same native code, and a program may mix layers freely.

## A few rules

- `the`, `a` and `an` are filler, so `the name of the person` and `name of person` are the same program.
- Every sentence has exactly one meaning; where English could be read two ways, the grammar picks one and the compiler explains it.
- Nothing converts silently: text never becomes a number, and an Integer never becomes a Decimal by itself.
- Whole numbers are checked for overflow, `divided by` gives a Decimal, and lists count from 1.
- Values are copied, not shared: changing a copy never changes the original.
- Printed values read back as HUCO: `say` on a list prints `list of 1, 2 and 3`.

## Getting started

HUCO's compiler is written in Rust. With a Rust toolchain installed:

```powershell
cd compiler
cargo build --release
```

Then run a program:

```powershell
.\target\release\huco run ..\spec\examples\15-fizzbuzz.huco
```

| Command | What it does |
|---|---|
| `huco run <file> [arguments...]` | Run a program with the interpreter |
| `huco run --native <file> [arguments...]` | Compile the program to machine code, then run it |
| `huco build <file> [-o <program>]` | Build a standalone, optimized program through LLVM (needs clang) |
| `huco test <file>` | Run the file's `test` blocks |
| `huco check [--terse] <file or folder>...` | Check files for problems without running them |
| `huco parse [--terse] <file>` | Show how a file is understood |

Set `HUCO_SEED` to a number to make `random number from … to …` repeatable.

## Status

| Phase | What | State |
|---|---|---|
| 0. Spec | Grammar, vocabulary, type rules, 30 example programs | Done |
| 1. Interpreter | Lexer, parser and tree-walking interpreter | Done |
| 2. Types | Type inference, records, lists and maps, errors explained in English | Done |
| 3. Native code | MIR, Cranelift JIT, reference-counted runtime | Done |
| 4. LLVM release backend | Optimizations, within about 1.2x of C | Backend done; at the goal on 2 of 5 benchmarks (see [Speed](#speed)) |
| 5. GPU support | `on the graphics card` loops through `wgpu`, checked, with a CPU fallback | Loops done (see [On the graphics card](#on-the-graphics-card)); GPU list phrases and keeping data on the GPU remain |
| 6. Tooling | Language server, formatter, packages, standard library | Planned |

All 30 example programs run natively with exactly the interpreter's output, and failures report the same line and message. Programs made by `huco build` behave exactly like `huco run --native`.

`huco build` writes the program as LLVM IR, has clang optimize it, and links it with HUCO's runtime library (`huco_rt.lib`, built alongside `huco` by `cargo build --release`). It needs [LLVM](https://llvm.org) installed; on Windows `winget install LLVM.LLVM`. clang is found on the `PATH`, in LLVM's install folder, or through `HUCO_CLANG`.

## Speed

`benchmarks/run.py` times HUCO against reference programs written in Rust, which stands in for C. `huco run --native` is measured against the unoptimized references (Phase 3's goal is within 2x), and programs made by `huco build` against the optimized ones (Phase 4's goal is within about 1.2x). Each benchmark runs large enough that starting the process doesn't hide the work.

| Benchmark | `run --native` vs unoptimized | `huco build` vs optimized |
|---|---|---|
| n-body | 0.7x | 1.8x to 2.6x |
| fib | 1.5x | 1.5x |
| binary-trees | 1.4x | 1.6x |
| mandelbrot | 0.8x | 1.0x |
| primes | 0.9x | 1.0x |

Lower is better; below 1x is faster than the reference. Times vary from run to run on a busy machine; n-body varies most.

What `huco build` does beyond clang's own optimizations:

- Call depth and failure sites are passed as hidden arguments, not kept in globals.
- Only phrases that a `try` can reach report failures back to their callers; in the rest a failure stops the program where it happens.
- A loop over a list of records reads each record's fields in place, through pointers made once before the loop.
- A phrase that takes a value apart with `depending on`, and never changes it, reads the parts in place instead of copying them.

Where it is still short of 1.2x, and why:

- **fib**: HUCO checks every Integer operation for overflow, as the language requires, which unchecked Rust doesn't do. Rust with overflow checks turned on is about as fast as HUCO here.
- **binary-trees**: records now keep up to three fields inside the record itself, so a new tree node takes two allocations (the value and the record) where Rust takes one. That made binary-trees about 15% faster than the table above, measured back to back; the rest of the gap is the remaining allocation and reference counting.
- **n-body**: the pointers into the list of bodies are rebuilt on every call of `advance`, and that call costs about as much as the arithmetic.

To reproduce (needs `rustc` for the references):

```powershell
cd benchmarks
python run.py ..\compiler\target\release\huco.exe --build --interpreter
```

### On the graphics card

A `for each` loop whose iterations don't depend on each other can run on the GPU by putting `on the graphics card,` in front of it:

```
on the graphics card, for each i from 1 to limit:
    set count to 0
    set x to i
    while x is not 1:
        if remainder of x and 2 is 0:
            set x to quotient of x and 2
        otherwise:
            set x to 3 * x + 1
        add 1 to count
    set item i of steps to count
```

HUCO checks the loop before the program runs: it may change only its own variables and its own item of a list, and use numbers, Booleans and lists of them; anything else is explained as error E0218. The loop is translated to a WGSL compute kernel and run through [`wgpu`](https://wgpu.rs) (Vulkan, DirectX 12 or Metal). Overflow and division by zero still fail exactly as on the CPU.

When there is no GPU, or the GPU lacks the 64-bit numbers the loop uses, or an iteration fails, the loop runs on the CPU instead, with the same results and the same failure messages. Set `HUCO_GPU=report` to see where each loop ran, and `HUCO_GPU=off` to always use the CPU.

`benchmarks/gpu-collatz.huco` (the loop above, then a total on the CPU), built with `huco build`, on an Intel Iris Xe laptop GPU:

| Numbers | GPU | CPU (`HUCO_GPU=off`) |
|---|---|---|
| 1 million | 0.72 s | 0.50 s |
| 5 million | 1.0 s | 1.7 s |
| 20 million | 3.1 s | 6.9 s |

Opening the GPU costs about 0.2 s per run, so only large loops gain. This GPU has no 64-bit Decimals, so loops on Decimals run on the CPU here; they run on the GPU where the device has them (most desktop NVIDIA and AMD GPUs).

For decimals on any GPU, use `Single`, a 32-bit decimal (about 7 digits). A program gets one only by asking (`set zx (Single) to 0`, `x as Single`), and it can't be mixed with Integers or Decimals by accident. Every Single operation is rounded to 32 bits, so the interpreter, native code and the GPU give the same results. `benchmarks/gpu-mandelbrot.huco` (one GPU thread per point, up to 200 steps), on the same GPU, best of 3:

| Points | GPU | CPU | The steps alone: GPU | CPU |
|---|---|---|---|---|
| 1000 × 1000 | 0.45 s | 0.30 s | 0.03 s | 0.11 s |
| 2000 × 2000 | 0.78 s | 0.91 s | 0.04 s | 0.41 s |
| 4000 × 4000 | 2.1 s | 3.1 s | 0.22 s | 1.5 s |

"The steps alone" subtracts a run of the same program without the steps. Most of the rest is filling and summing the 16-million-item list on the CPU, and copying it to and from the GPU.

## Repository

| Folder | Contents |
|---|---|
| [`spec/`](spec/) | The language specification and the 30 example programs. Where the spec and the research differ, the spec wins. |
| [`research/`](research/HUCO_Research.md) | Design rationale, related languages, the roadmap and its risks |
| [`compiler/`](compiler/) | The `huco` tool: lexer, parser, type checker, interpreter and native backend |
| [`benchmarks/`](benchmarks/) | Benchmark programs in HUCO, their Rust references, and the runner |

The compiler's tests run with `cargo test` in `compiler/`. They cover parsing, type errors, the interpreter, native code matching the interpreter on edge cases, and built programs matching native runs (skipped where clang is missing).
