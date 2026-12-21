# HUCO (Human-Code): Research Report

*Date: 2026-12-20. Status: research and first design direction, before any code.*

## 1. Summary

HUCO can be both an English language and a fast language, but only if two goals are kept apart:

- **The surface is English.** Code reads as plain sentences.
- **The meaning is exact.** Every sentence follows a fixed, formally defined grammar. It compiles to native machine code through a real compiler backend, with no AI and no guessing at compile time.

All the earlier English-like languages ran into the same problem. They promised "write it any way you like" and then rejected sentences that looked perfectly good. HUCO should promise something smaller that it can keep: **"every program reads like English, and the compiler tells you exactly how to fix one that doesn't parse."**

Speed then comes from ordinary compiler engineering: static types (inferred, so the user never writes them), value types, no garbage-collector pauses, and an optimizing backend (LLVM). English syntax costs nothing at runtime. It is thrown away once the parser has built its syntax tree.

## 2. What came before, and what it teaches

| Language | What it got right | Where it went wrong |
|---|---|---|
| **COBOL** (1959) | Business people could read it; it still runs banks | Very wordy; English made it longer, not easier |
| **AppleScript** | `tell application "Finder" to ...` reads naturally | Hard to know what is valid; implicit type conversion gives surprising results |
| **Inform 7** (open source since 2022) | The most natural-reading language in real use; compiles via its Inter IR, which can go down to C | Domain-specific (text games). Writers type what sounds right and the compiler rejects it. Its designer calls it "natural-language-esque", not a natural-language parser |
| **Plain English Programming** (Osmosian Order) | Self-hosting compiler written in its own English, emitting native x86 code. Only a tiny core vocabulary (articles, prepositions, "is"); everything else is user-defined | Windows-only, little tooling, hardly used |
| **Linguine** (arXiv, 2025) | Controlled English with formal semantics, Hindley-Milner type inference, and pronoun tracking ("it") | Research prototype; emits Python, so it isn't fast yet |

**Lessons for HUCO**

1. **Controlled language, not free language.** Use a fixed set of sentence patterns with formal meaning. This is what Linguine, Inform 7 and the CNL research all conclude.
2. **The real problem is code that looks right and fails.** Code that reads well but won't parse is worse than symbols, because the error is hidden. So **error messages and the editor are the product**: "I didn't understand `add the price to total`. Did you mean `add price to total`?"
3. **No implicit type conversion** (AppleScript's trap). Text never silently turns into a number.
4. **A small core vocabulary plus user-defined phrases** (the Plain English idea). The compiler knows about 60 keywords. Libraries define new phrases such as `to send an email to someone with subject ...`.
5. **General purpose from day one**, unlike Inform 7. Files, networking, data structures, concurrency.
6. **A formal grammar and a self-host target.** Plain English proves a compiler can be written in its own English language.

## 3. Design principles

1. **One way to say each thing.** Synonyms make the language harder to learn, not easier. The formatter rewrites accepted variants to the canonical form.
2. **Reads aloud correctly.** If you read a line aloud, a non-programmer should know what it does.
3. **Exact.** Every sentence has exactly one meaning, and the grammar is LL/PEG-parseable with no ambiguity.
4. **Types are inferred and always static.** The user writes `set count to 0`; the compiler knows it is an `Integer`.
5. **Fast by default.** Native code, value semantics, no garbage-collector pauses.
6. **Errors teach.** Every error says what it expected and suggests a fix.
7. **Indentation sets blocks** (like Python), and a sentence ends at the end of the line or at a full stop.

## 4. A first look at the syntax (draft)

*Superseded by the Phase 0 spec in [../spec/](../spec/README.md), which is authoritative. The sample below has been updated to match it.*

```huco
-- Variables
set name to "Ada".
set age to 36.
set prices to a list of 4.99, 12.50 and 3.00.

-- Conditions
if age is at least 18:
    say "Welcome, " followed by name.
otherwise:
    say "Sorry, too young.".

-- Loops
for each price in prices:
    add price to total.

repeat 10 times:
    say "hello".

while the count is less than 100:
    add 1 to count.

-- Functions: a "phrase" whose parameters are written inside the sentence
to greet someone (a Text):
    say "Hello, " followed by someone.

to find the average of numbers (a list of Decimal), giving a Decimal:
    return the sum of numbers divided by the length of numbers.

greet "world".
set avg to the average of prices.

-- Records (types)
a Person has:
    a name (Text)
    an age (Integer)

set bob to a new Person with name "Bob" and age 41.
say the name of bob.

-- Errors
try:
    set data to the contents of file "notes.txt".
if it fails with problem:
    say "Could not read: " followed by problem.
```

Notes on the grammar:

- **Fillers** (`the`, `a`, `an`) are optional and ignored, so `the count` and `count` are the same name.
- **Phrase functions** (from Plain English and Inform 7): `to find the average of numbers ...` defines the call pattern `the average of X`. The parser matches calls against the phrase signatures in scope. This is the main thing that keeps HUCO from feeling like COBOL.
- **Operators as words:** `plus`, `minus`, `times`, `divided by`, `is`, `is not`, `is at least`, `is more than`. The symbols `+ - * /` are also accepted in arithmetic so maths stays readable. The formatter keeps whichever form the file already uses.
- **`it`**: reserved. Using it for "the result of the last statement" (as in Linguine) is deferred; in the Phase 0 spec it appears only in `if it fails`.

## 5. How HUCO gets fast

English costs nothing once parsing is done. What makes a language slow is **dynamic typing, boxing every value, garbage-collector pauses, and interpretation**. HUCO avoids all four:

| Decision | Why it matters |
|---|---|
| Static types with full inference (Hindley-Milner plus records) | No runtime type checks. Integers live in registers |
| Compile to native code | Speed close to C and Rust |
| **Two backends**: Cranelift for debug builds, LLVM for release builds | Cranelift compiles roughly 10x faster than LLVM (good for a fast edit-run loop); LLVM produces the fastest code |
| Memory: reference counting with compile-time elision (as in Swift, Koka/Perceus, Lobster), plus value types | Memory is freed predictably with no GC pauses, and the user never thinks about ownership. A Rust-style borrow checker would ruin the "plain English" promise |
| Fast built-in collections (`list`, `map`, `set`, `text`) written in the runtime | Common operations stay quick |
| Concurrency: `do these at the same time:` blocks on a work-stealing thread pool | Uses multiple cores without exposing threads |
| **GPU support**: `on the graphics card, for each …:` loops compile to GPU kernels (§5.1) | Data-parallel work (images, simulations, machine learning) runs on thousands of GPU cores without writing a shader language |
| C interop (`use the C function ...`) | Instant access to existing libraries |

Measured backend trade-offs for reference: Zig's self-hosted x86 backend compiles 5 to 20 times faster than LLVM but produces code 1.5 to 3 times slower. Wasmtime's Cranelift output was within about 10% of LLVM on CoreMark while compiling about 10 times faster. In a 2024 query-compilation study (CGO), Cranelift matched unoptimized LLVM on runtime. This is why Cranelift is the right choice for debug builds and LLVM for release builds.

**Compile speed** (a language people actually use must compile quickly): a hand-written lexer and parser, a parallel per-file front end, incremental compilation keyed on a hash of each file, and Cranelift in debug builds. Target: under 1 second to rebuild a 10,000-line project after a one-line change.

### 5.1 GPU support

GPUs are where the speed is for data-parallel work: image processing, physics, statistics, machine learning. Today that means learning CUDA, a shader language or a Python library with its own rules. HUCO makes it one sentence, with the same safety as the rest of the language.

```huco
set brightened to a copy of pixels
on the graphics card, for each pixel in brightened, with position p:
    set item p of brightened to smaller of (pixel times 1.2) and 1.0

set total to sum of readings on the graphics card
```

**Design:**

| Concern | Decision |
|---|---|
| How it is written | `on the graphics card, for each … :` (a loop whose iterations run on the GPU) and `… on the graphics card` after a whole-list prelude phrase (`sum of`, `largest in`, `sorted copy of`, `map`-style phrases). Layer 3; Layer 4 adds tuning (workgroup size, fast-math, keeping data on the GPU between steps) |
| What a GPU loop may do | Read any variable; change only the item at its own position of lists declared before the loop, and its own local variables. Numbers, Booleans, records of numbers and fixed-size arrays only: no text, no growing lists, no recursion, no `say`. Each iteration must be independent, like `do these at the same time` (E0215), so results never depend on timing |
| Checking | The type checker rejects anything that can't run on a GPU, with an English reason ("Text can't be used on the graphics card"). A program that checks will run |
| Numbers | Integer and Decimal work as everywhere else. Many GPUs are far faster with 32-bit floats, so Layer 4 adds a `Single` type (32-bit decimal); it is never chosen silently |
| Failures | Overflow and division by zero still fail. The GPU records the first failure and the loop raises it when it ends, so `try` works as usual |
| Data movement | Automatic. A list is copied to the GPU when a GPU loop needs it and copied back only when the CPU next reads it, so chains of GPU steps don't pay for copies in between |
| No GPU present | The same loop runs on the CPU thread pool with the same results, so programs work everywhere and tests can run in CI |
| Compiler route | MIR → **SPIR-V** for Vulkan, which runs on NVIDIA, AMD, Intel and mobile GPUs, and on macOS through MoltenVK. WGSL is generated from the same output for the browser playground (WebGPU). An optional **NVIDIA PTX** route through LLVM's NVPTX target comes later for CUDA-only hardware. Runtime: the `wgpu` crate (one API over Vulkan, Metal, DirectX 12 and WebGPU) |

**Prior art and what it teaches:** Futhark (a functional language compiled to fast GPU code: restricting what a GPU loop may do is what makes it safe and fast); Julia's CUDA.jl and KernelAbstractions (one loop body can target CPU and several GPU vendors); Taichi (the "decorate a loop, it runs on the GPU" model that non-experts use successfully); Mojo (GPU kernels in a general-purpose language); rust-gpu (SPIR-V from a Rust-like compiler, so the route is proven).

## 6. Compiler architecture

```
 .huco source
     │
 [Lexer]  words, numbers, quoted text, indentation → tokens
     │
 [Phrase table]  collect every "to ..." definition (pass 1, all files)
     │
 [Parser]  hand-written recursive descent / Pratt
     │       matches sentences against core grammar + phrase table
     │       → AST, with "did you mean" recovery on failure
     │
 [Name resolution + type inference]  HM + records + generics
     │
 [HIR → MIR]  a simple SSA-like IR; RC insertion + elision, inlining
     │
     ├──► Cranelift  →  debug binary (fast compile)
     ├──► LLVM       →  release binary (fast code)
     └──► SPIR-V     →  GPU kernels for `on the graphics card` loops (§5.1)
                      (later: WASM target for the browser playground)
```

**Language to write the compiler in: Rust.** It has mature crates for every stage: `logos` (lexer), `cranelift`, `inkwell` (LLVM bindings), `salsa` (incremental computation, as used by rust-analyzer), `tower-lsp` (editor server) and `ariadne` / `miette` (good error output). Self-hosting HUCO in HUCO is a long-term goal, not version 1.

**Tooling ships with the language, not after it:**

- `huco run / build / test / fmt` in one CLI (modelled on `cargo` and `go`)
- **A language server (LSP) from the start.** Autocomplete that offers phrase signatures is what makes English syntax usable: type `the average` and the editor offers `the average of <list of Decimal>`.
- A formatter that rewrites to canonical English
- An online playground (WASM)

**AI's role:** none inside the compiler. Compilation must be deterministic and fast. An *optional* editor feature can turn a loose English sentence into valid HUCO and show it to the user for approval. This is a good adoption feature but it lives outside the language.

## 7. Roadmap

| Phase | Scope | Done when |
|---|---|---|
| **0. Spec** (2 to 3 weeks) | Grammar (EBNF/PEG), core vocabulary, type rules, 30 example programs | Every example has exactly one parse, checked on paper |
| **1. Interpreter prototype** | Lexer, parser and tree-walking interpreter in Rust | The examples run; error messages are tested on real users |
| **2. Types** | HM inference, records, lists and maps, phrase functions | Type errors are explained in English |
| **3. Native code** | MIR, then Cranelift; runtime with RC and collections | Benchmarks (fib, n-body, binary-trees) within 2x of C in debug |
| **4. LLVM release backend** | Optimizations, RC elision | Within about 1.2x of C on the benchmarks |
| **5. GPU support** | `on the graphics card` loops and GPU prelude phrases; GPU restrictions in the type checker; SPIR-V backend with the `wgpu` runtime; automatic data movement; CPU fallback | A Mandelbrot render, an n-body simulation and a matrix multiply run on NVIDIA, AMD and Intel GPUs, at least 10x faster than the CPU version on large inputs, with identical results on the CPU fallback |
| **6. Tooling** | LSP, formatter, package manager, standard library (files, HTTP, JSON) | Someone can build a small web service in HUCO |
| **7. Self-host / ecosystem** | Compiler partly in HUCO, C interop, concurrency, optional CUDA (PTX) backend | — |

Status: Phases 0 to 3 are done (spec, interpreter, type checker, native code). Phase 3 compiles the whole language: MIR, a Cranelift JIT, and a runtime of reference-counted values shared with the interpreter. All 30 examples run natively with the interpreter's exact output and failure reports. The benchmarks (`benchmarks/run.py`) run at sizes where starting the process does not hide the work, against reference programs in Rust (standing in for C) built two ways. Against the unoptimized build, Phase 3's goal, native code is about 1.1x on n-body, 1.4x on fib and 1.7x on binary-trees, and faster than the reference on mandelbrot and primes. Against the optimized build it is about 1.2x on primes, 1.5x on mandelbrot, 2.3x on binary-trees, 2.8x on fib and 3.6x on n-body; closing that gap is Phase 4. What got n-body there: records share one shape per type and keep their fields in a fixed order; paths such as `x of item i of bodies` are read or changed in one runtime call; HUCO uses the mimalloc allocator; and a `let` or `for each` name that only reads fields of a record in a list, where nothing in its scope could change what it reads or replace the record, points into the list instead of copying, so native code reads and changes those fields with plain loads and stores (`compiler/src/native/alias.rs`). Phase 4's backend is done: `huco build` writes MIR as LLVM IR, which clang optimizes and links with the runtime as a static library; the program calls the runtime through a table it fills at start-up and rebuilds its tables by lowering its embedded source again. Built programs match `huco run --native` exactly. Four changes brought it closer to C: call depth and failure sites are hidden arguments instead of globals, so LLVM can inline and transform recursion; only phrases a `try` can reach return a failure flag; loops over lists of records read fields through pointers made once per loop; and fields a phrase takes apart from a value it never changes are read in place rather than copied (a form of reference-count elision). Against the optimized references built programs run at about 1.0x on primes and mandelbrot, 1.5x on fib, 1.6x on binary-trees and 1.8x to 2.6x on n-body, so the 1.2x goal is met on two of five. The remaining gaps come from the language and the value model rather than code generation: fib pays for the overflow checks HUCO requires (Rust with overflow checks is about as fast), binary-trees for three allocations per record where C needs one, and n-body for rebuilding its pointers into the list of bodies on every call. Records now keep up to three fields inline, which took one of those allocations away and made binary-trees about 15% faster.

Phase 5 has started with its core: `on the graphics card, for each …:` loops. After type checking, each GPU loop is translated to a WGSL compute kernel (`compiler/src/gpu/`), one thread per iteration; the translator also checks the loop, so anything that can't run on a GPU is error E0218 with an English reason. `wgpu` compiles the kernel for Vulkan, DirectX 12 or Metal; the interpreter, the JIT and built programs all hand the loop to the same runner. Integer arithmetic is checked on the GPU as on the CPU; a failed iteration, a missing GPU, or a GPU without the 64-bit numbers the loop needs sends the loop to the CPU, which produces the same results and failure messages. On an Intel Iris Xe (64-bit integers but no 64-bit floats), a Collatz benchmark runs 2.3x faster on the GPU at 20 million numbers; Decimal loops fall back to the CPU on that GPU. Still to do for Phase 5: GPU list phrases (`sum of … on the graphics card`), records of numbers on the GPU, keeping lists on the GPU between loops (today they are copied each loop), and the exit benchmarks on NVIDIA and AMD hardware. Many GPUs, including this one, have no 64-bit Decimals, so the Layer 4 `Single` type (32-bit decimal, never chosen silently, never mixed with other numbers) is now in: the checker types decimal literals as Decimal unless a Single is needed, the interpreter rounds each operation to 32 bits, native code uses machine `float`s, and GPU loops in Singles become `f32` kernels. On the Iris Xe a Single Mandelbrot runs its steps about 7x faster on the GPU than on the CPU, with identical results. Getting identical results meant stopping the GPU compiler from fusing `a * b + c` into one rounding: each product's bits are or-ed with a buffer value that is always 0, which the compiler can't see through.

Phase 5 is complete on Intel hardware. GPU loops can now add to an outside number, or keep the larger or smaller of it and a value: each workgroup combines its iterations' parts in order, the host combines the groups, and an Integer total that would overflow sends the loop to the CPU, which then fails exactly as it would have. Loops can go through lists of records (one GPU buffer per number field they use, so text fields cost nothing), read other items' fields in inner loops, and change their own item's fields. A list unchanged since the GPU last saw it stays on the GPU. The three exit benchmarks, timed with `huco run --native` on an Intel Iris Xe against the same program on one CPU thread: Mandelbrot (Single) at 8000 x 8000 is 14x faster, matrix multiply (Integer) at 1024 x 1024 is 93x faster (16x at 512), and n-body (Single, 4000 bodies) is 200x faster. The n-body and matrix-multiply ratios are large partly because HUCO's own CPU code for those inner loops is slow; against tuned, multithreaded CPU code they would be much smaller. Results are identical except n-body's last digit, since Vulkan allows Single division and square root to be up to 2.5 units in the last place off. Not done: running on NVIDIA and AMD GPUs, which `wgpu` supports with the same kernels but which haven't been tested, and GPU list phrases such as `sum of … on the graphics card`, which a loop that adds to a total now covers.

Phase 6 is complete. Modules (`use NAME`) are joined into one source, each after a marker line, so the parser, checker and every backend handle them unchanged; diagnostics and failures are mapped back to the file and line they came from. Modules may only define things (E0231), `private` is enforced (E0232), and modules come from the same folder, from packages, or from the standard library. Packages: `huco new`, `huco add` (a folder, or git with a branch, tag or commit) and `huco fetch`, which clones git dependencies and pins them in `huco.lock`. The standard library adds JSON (`use json`, a `Json` choice type, and conversion of any HUCO value to JSON), an HTTP/1.1 server and client (`use web`), and folder phrases; the built-in phrases work in the interpreter, the JIT and built programs alike. `huco format` lays files out one way, and checks that the syntax tree is unchanged before writing anything. `huco lsp` is a language server: problems as you type, hover with types, completion, go to definition across modules, and formatting. The exit test, a small web service, is `examples/todo-service/`: a to-do list served as JSON, which the test suite starts and sends real HTTP requests, interpreted and natively.

Phase 1 is deliberately an interpreter. It is the cheapest way to find out whether the *syntax* works before spending effort on code generation.

## 8. Main risks

1. **Grammar ambiguity as phrases pile up.** User phrases can clash (`the sum of a and b` versus `the sum of a` followed by `and b`). Mitigation: phrases must start with a fixed word, the longest match wins, and clashes are compile-time errors caught when the phrase is defined.
2. **Wordiness.** Long programs in English get tiring to read (COBOL's problem). Mitigation: allow symbols in arithmetic, keep the canonical forms short, and test on real programs, not snippets.
3. **"Looks right, won't compile."** Mitigation: invest in error recovery, the LSP and suggestions. This decides whether HUCO succeeds.
4. **Scope.** A whole language plus its tooling is years of work. Mitigation: the phases above, each producing something usable.
5. **GPU portability.** Vendors differ in features and float behaviour. Mitigation: target the common SPIR-V/Vulkan subset through `wgpu`, keep the CPU fallback as the reference result, and test the GPU benchmarks on all three major vendors in CI.
6. **English only.** Phrase tables could later support other human languages (as Plain English's Spanish fork, "Español Llano", did), but not in version 1.

## 9. Decisions

### 9.1 Audience: both beginners and professionals (decided 2026-12-20)

One language serves both, built in **layers**. Beginners never see the upper layers; professionals can use any of them in the same file. It must never split into a "kids' HUCO" and a "pro HUCO", because then beginner code couldn't grow into real projects.

| Layer | Who it's for | What it adds |
|---|---|---|
| **1. Core** | Anyone, from the first lesson | `set`, `say`, `if`/`otherwise`, `repeat`, `for each`, lists, text, phrase functions. No types written anywhere |
| **2. Structure** | Growing programmers | Records (`a Person has:`), modules (`use geometry`), error handling (`try` / `if it fails`), tests (`check that ...`) |
| **3. Professional** | Experienced developers | Optional type annotations (`set count (an Integer) to 0`), generics (`a list of any Thing`), interfaces, `do these at the same time:` concurrency, `on the graphics card` GPU loops, C interop, packages |
| **4. Performance** | Speed-critical code | `unchecked:` blocks, `in place` updates, inline hints, a profiler, GPU tuning and the 32-bit `Single` type |

How each design choice serves both audiences:

- **Short canonical forms.** `set x to 5`, not `let the variable x be equal to 5`. Short enough that professionals aren't slowed down, plain enough for beginners.
- **Two levels of error messages.** The default is plain English with a suggested fix. `huco build --terse` gives one-line, compiler-style messages for professionals and CI.
- **Optional types.** Inferred by default, writable when a professional wants to document an API or pin a type down. Either way the compiled code is the same and equally fast.
- **Symbols allowed in arithmetic.** Beginners write `price plus tax`; professionals write `price + tax`. Both compile identically, and the formatter keeps whichever style the file uses.
- **Same speed at every layer.** A beginner's Layer 1 program compiles to the same native code as a professional's. Layer 4 is only for squeezing out the last few percent.
- **Same tooling for everyone.** One CLI, one LSP and one package manager. The beginner playground is the same compiler running in the browser.

### 9.2 The other decisions, settled to fit "both"

| Question | Decision | Why |
|---|---|---|
| Full stops? | **Optional.** A line break ends a sentence; a full stop is allowed and kept by the formatter if the file uses it | Beginners write natural sentences; professionals skip the noise |
| Symbol operators? | **Allowed in arithmetic and comparisons** (`+ - * / < >`), with word forms as equals | See 9.1 |
| Memory model? | **Reference counting with compile-time elision, plus value types** | No GC pauses (professionals) and no ownership rules (beginners) |
| GPU support? | **Yes: restricted, checked data-parallel loops compiled to SPIR-V, with a CPU fallback** | One sentence to use the GPU (beginners); near-hand-written kernel speed on every vendor (professionals) |

These can still change once Phase 1 user tests are done.

## Sources

- Linguine: A Natural-Language Programming Language — https://arxiv.org/html/2506.08396v1
- Let's Take Esoteric Programming Languages Seriously — https://arxiv.org/pdf/2505.15327
- Announcing Inform 7 (Grand Text Auto, 2006) — https://grandtextauto.soe.ucsc.edu/2006/04/30/announcing-inform-7/
- Inform compiler structure — https://ganelson.github.io/inform/structure.html
- Inform 7 v10.1.0 is now open source — https://intfiction.org/t/inform-7-v10-1-0-is-now-open-source/
- Plain English Programming (OSDev wiki) — https://wiki.osdev.org/Plain_English_Programming
- Osmosian Plain English code — https://github.com/Folds/osmosian
- English-like Python thread — https://www.python.org/pipermail/python-list/2009-January/670761.html
- Programming in plain English (Hackaday) — https://hackaday.com/2020/06/12/programming-in-plain-english
- CNL-P: controlled natural language as APIs for human-AI interaction — https://arxiv.org/html/2508.06942v1
- Embedded Controlled Languages — https://arxiv.org/pdf/1406.4057
- IJCAI 2025, CNL to knowledge representation — https://www.ijcai.org/proceedings/2025/0490.pdf
- Compile Time Analysis of Compiler Frameworks for Query Compilation (CGO 2024) — https://home.cit.tum.de/~engelke/pubs/2403-cgo.pdf
- Cranelift vs LLVM discussion (Bytecode Alliance Zulip) — https://bytecodealliance.github.io/zulip-archive/stream/217117-cranelift/topic/Comparisons.20between.20cranelift.20and.20LLVM.3F.html
- Cranelift in rustc (LWN) — https://lwn.net/Articles/964735
- Rust project goal: improve cg_clif performance (2026) — https://rust-lang.github.io/rust-project-goals/2026/improve-cg_clif-performance.html
- Benchmarking WebAssembly runtimes (Wasmer) — https://medium.com/wasmer/benchmarking-webassembly-runtimes-18497ce0d76e
- Zig devlog 2025 — https://ziglang.org/devlog/2025/
- Zig self-hosted backend notes — https://tamnd.github.io/brain/research/assembly/aot/03_zig_self_hosted/
