# HUCO (Human-Code)

**A real programming language that anyone can understand, learn and write.**

**[Try it in your browser](https://tgakathunderr.github.io/huco/)** · **[Take the course](https://tgakathunderr.github.io/huco/course.html)** · [Download it](#getting-started) · [Read the spec](spec/)

![Reading a HUCO program out loud, then running it](docs/demo.gif)

```huco
set guests to a list of "Ada", "Grace" and "Alan"

for each guest in guests:
    if guest is "Ada":
        say "Welcome back, {guest}."
    otherwise:
        say "Nice to meet you, {guest}."
```

That isn't a description of a program, and no AI translates it. It *is* the program: HUCO has a grammar, a type checker and a compiler to machine code, and every sentence it accepts has exactly one meaning. When you write something it doesn't know, it says what to write instead:

```
error[E0101]: I expected `:` here, but found the number 18.
 --> guests.huco:2:16
  |
2 | if age is over 18:
  |                ^^
  = HUCO says `is more than`.
```

> **Alpha.** This is HUCO 1.0.0-alpha.2. The language may still change between releases, and parts are tested on one platform only (see the [changelog](CHANGELOG.md#known-limitations)). Did you write a sentence you expected to work, and it didn't? Please [send it to us](https://github.com/tgakathunderr/huco/issues): that is the most useful thing you can do for HUCO.

HUCO is made by [UnikAI Lab](https://www.unikai.in). The idea was its founder Vihaan's; Claude, an AI, wrote most of the code.

## More of it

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

Download the archive for your system from the [latest release](https://github.com/tgakathunderr/huco/releases) and unpack it somewhere on your `PATH`:

| System | Archive |
|---|---|
| Windows (x64) | `huco-1.0.0-alpha.2-x86_64-pc-windows-msvc.zip` |
| Linux (x64) | `huco-1.0.0-alpha.2-x86_64-unknown-linux-gnu.tar.gz` |
| macOS (Apple silicon) | `huco-1.0.0-alpha.2-aarch64-apple-darwin.tar.gz` |

Each holds `huco` and HUCO's runtime library, which `huco build` needs; keep the two together.

**On Windows**, unpack the archive (right-click it, then *Extract All*), open the folder that holds `huco.exe`, right-click an empty place in it and choose *Open in Terminal*. Then this adds that folder to your `PATH`, so `huco` works in every terminal you open afterwards:

```powershell
[Environment]::SetEnvironmentVariable('Path', [Environment]::GetEnvironmentVariable('Path', 'User') + ";$PWD", 'User')
```

**On Linux and macOS**, in the folder you unpacked:

```sh
mkdir -p ~/.local/bin && cp huco libhuco_rt.a ~/.local/bin/
```

If `huco` isn't found afterwards, add `~/.local/bin` to your `PATH`.

**Your computer may warn you.** The downloads aren't signed yet, so Windows and macOS can't tell who made them:

- Windows may say *Windows protected your PC*. Choose *More info*, then *Run anyway*. If Smart App Control is on, it may block HUCO with no way to allow it; use the [playground](https://tgakathunderr.github.io/huco/) or build HUCO yourself.
- macOS may say it can't check `huco` for malicious software. In the folder you unpacked, run `xattr -d com.apple.quarantine huco`.

Only do this for files from [this repository's releases](https://github.com/tgakathunderr/huco/releases).

Now write `hello.huco`:

```huco
say "Hello, world!"
```

and run it:

```powershell
huco run hello.huco
```

Or start a project with `huco new hello`.

**In VS Code**, get `huco.vsix` from the [latest release](https://github.com/tgakathunderr/huco/releases), then choose *Extensions: Install from VSIX…* in the command palette. It shows problems as you type and adds a Run button ([more](editors/vscode/)).

To build HUCO yourself, install [Rust](https://rustup.rs), then:

```powershell
cd compiler
cargo build --release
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
| `huco format [--check] <file or folder>...` | Lay files out the standard way, or list those that aren't |
| `huco lsp` | Run the language server, for editors |
| `huco new <name>` | Make a project folder with a `huco.toml` |
| `huco add <name> --path <folder>` or `--git <url> [--rev <rev>]` | Add a package to the project |
| `huco fetch` | Get the project's git packages, at the commits in `huco.lock` |

Set `HUCO_SEED` to a number to make `random number from … to …` repeatable.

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

A loop may also add to a number made outside it (`add n to total`), or keep the larger or smaller of it and a value (`set best to larger of best and x`); the GPU combines the iterations' parts, and the result is what the loop gives on the CPU. A loop may go through a list of records (`for each body in bodies`), reading any of their number fields and changing its own item's fields, and may contain ordinary inner loops, including over the whole list. Lists the GPU has already seen, unchanged since, stay on the GPU between loops.

When there is no GPU, or the GPU lacks the 64-bit numbers the loop uses, or an iteration fails, the loop runs on the CPU instead, with the same results and the same failure messages. Set `HUCO_GPU=report` to see where each loop ran, and `HUCO_GPU=off` to always use the CPU.

For decimals on any GPU, use `Single`, a 32-bit decimal (about 7 digits). A program gets one only by asking (`set zx (Single) to 0`, `x as Single`), and it can't be mixed with Integers or Decimals by accident. Every Single operation is rounded to 32 bits, so the interpreter, native code and the GPU give the same results (but see n-body below).

Phase 5's goal is a Mandelbrot render, an n-body simulation and a matrix multiply at least 10x faster on the GPU than on the CPU on large inputs. Each benchmark times its GPU loops; the CPU column is the same program with `HUCO_GPU=off`. Both run with `huco run --native` on an Intel Iris Xe laptop GPU (Vulkan) and its CPU, one thread:

| Benchmark | Size | GPU | CPU | GPU speed-up | Results |
|---|---|---|---|---|---|
| `gpu-mandelbrot.huco` (Single, up to 200 steps a point) | 8000 × 8000 | 0.89 s | 12.7 s | 14x | identical |
| `gpu-nbody.huco` (Single, list of records, 10 steps) | 4000 bodies | 0.34 s | 68 s | 200x | the same to 9 digits (below) |
| `gpu-matmul.huco` (Integer) | 1024 × 1024 | 0.99 s | 92 s | 93x | identical |
| | 512 × 512 | 0.60 s | 9.6 s | 16x | identical |

- The GPU times include opening the GPU (about 0.2 s), so small inputs are faster on the CPU: Mandelbrot at 1000 × 1000 takes 0.25 s on the GPU and 0.13 s on the CPU.
- The CPU column is HUCO's own native code on one thread, which is slow on n-body's inner loop (about 200 ns for each pair of bodies); a tuned, multithreaded CPU version would make the n-body and matrix-multiply ratios much smaller.
- n-body's result differs in the last digit (0.0006020329 on the GPU, 0.00060203293 on the CPU), because GPUs may compute a Single division or square root up to 2.5 units in the last place off (the Vulkan rules allow it). Every other result is identical.
- **Only an Intel GPU was tested.** The goal asks for NVIDIA and AMD too. `wgpu` runs the same kernels through Vulkan, DirectX 12 or Metal on all three, but HUCO has not yet been run on NVIDIA or AMD hardware, so this part of Phase 5 is unverified.
- This GPU has no 64-bit Decimals, so loops on Decimals run on the CPU here; they run on the GPU where the device has them (most desktop NVIDIA and AMD GPUs).

## A web service in HUCO

[`examples/todo-service/`](examples/todo-service/) is a to-do list kept in memory and served as JSON over HTTP: a project (`huco.toml`) with the service in `main.huco` and the list in a module of its own (`todos.huco`). Its main loop:

```huco
use json
use web
use todos

set server to web server on port 8080
while limit is 0 or answered < limit:
    set request to next request to server
    set route to "{method of request} {path of request}"
    try:
        if route is "GET /todos":
            reply to request with json of todos
        otherwise if route is "POST /todos":
            let todo be todo from body of request with id next-id
            add todo to todos
            reply to request with json of todo
        otherwise:
            reply to request with status 404 and "Nothing is at {path of request}."
    if it fails with problem:
        reply to request with status 400 and problem
```

```powershell
cd examples\todo-service
..\..\compiler\target\release\huco run main.huco
```

```powershell
curl.exe -X POST -d '{\"title\": \"Buy milk\"}' http://127.0.0.1:8080/todos
```

It runs the same way interpreted, with `--native`, and built with `huco build`; the tests send it real requests both ways. The standard library and tools are described in [spec/07-library.md](spec/07-library.md):

- `use json`: `json from`, `json text of` any value, and the `Json` choice type to take JSON apart;
- `use web`: an HTTP/1.1 server (`web server on port`, `next request to`, `reply to … with …`) and client (`contents of url`, `response to posting … to url`);
- files and folders, in the prelude;
- `huco new`, `huco add` and `huco fetch` for projects and packages (from folders or git, with a lock file);
- `huco format` for the one standard layout;
- `huco lsp`, a language server: problems as you type, hover, completion, go to definition and formatting.

## Status

| Phase | What | State |
|---|---|---|
| 0. Spec | Grammar, vocabulary, type rules, 30 example programs | Done |
| 1. Interpreter | Lexer, parser and tree-walking interpreter | Done |
| 2. Types | Type inference, records, lists and maps, errors explained in English | Done |
| 3. Native code | MIR, Cranelift JIT, reference-counted runtime | Done |
| 4. LLVM release backend | Optimizations, within about 1.2x of C | Backend done; at the goal on 2 of 5 benchmarks (see [Speed](#speed)) |
| 5. GPU support | `on the graphics card` loops through `wgpu`, checked, with a CPU fallback | Done on Intel: 14x to 200x faster than the CPU on the three benchmarks, same results ([details](#on-the-graphics-card)); NVIDIA and AMD not yet tested |
| 6. Tooling | Language server, VS Code extension, playground, formatter, packages, standard library (files, HTTP, JSON) | Done: [a web service in HUCO](#a-web-service-in-huco) |

All 30 example programs run natively with exactly the interpreter's output, and failures report the same line and message. Programs made by `huco build` behave exactly like `huco run --native`.

`huco build` writes the program as LLVM IR, has clang optimize it, and links it with HUCO's runtime library (`huco_rt.lib`, built alongside `huco` by `cargo build --release`). It needs [LLVM](https://llvm.org) installed; on Windows `winget install LLVM.LLVM`. clang is found on the `PATH`, in LLVM's install folder, or through `HUCO_CLANG`.

## Repository

| Folder | Contents |
|---|---|
| [`spec/`](spec/) | The language specification and the 30 example programs. Where the spec and the research differ, the spec wins. |
| [`research/`](research/HUCO_Research.md) | Design rationale, related languages, the roadmap and its risks |
| [`compiler/`](compiler/) | The `huco` tool: lexer, parser, type checker, interpreter, native and GPU backends, standard library, formatter, language server and package manager |
| [`site/`](site/) | The playground, the first lesson and the course; `compiler/playground/` is HUCO built for them |
| [`course/`](course/) | How the course's videos are made |
| [`editors/vscode/`](editors/vscode/) | The VS Code extension |
| [`benchmarks/`](benchmarks/) | Benchmark programs in HUCO, their Rust references, and the runner |
| [`examples/`](examples/) | Larger programs: the to-do web service |

The compiler's tests run with `cargo test` in `compiler/`. They cover parsing, type errors, the interpreter, native code matching the interpreter on edge cases, built programs matching native runs (skipped where clang is missing), GPU kernels, the web service answering real requests, the formatter, the language server and packages.

## License

HUCO is licensed under either of the [MIT license](LICENSE-MIT) or the [Apache License, Version 2.0](LICENSE-APACHE), at your option. Contributions are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md). To report a security problem, see [SECURITY.md](SECURITY.md).
