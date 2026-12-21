# HUCO Language Specification

*For HUCO 1.0.0-alpha.1, 2026-12-21. Implemented by the `huco` command in [../compiler/](../compiler/); while HUCO is in alpha, this may still change. Open questions are listed at the end of each chapter.*

HUCO (Human-Code) is a general-purpose, statically typed, compiled programming language whose source reads as plain English. This folder is its specification. The design rationale lives in [../research/HUCO_Research.md](../research/HUCO_Research.md); where the two differ, **this spec wins**.

## Documents

| File | Contents |
|---|---|
| [01-lexical.md](01-lexical.md) | Characters, words, numbers, text, comments, sentences, indentation |
| [02-grammar.md](02-grammar.md) | The full grammar (EBNF), precedence and the meaning of each statement |
| [03-phrases.md](03-phrases.md) | User-defined phrases (HUCO's functions) and how calls are matched |
| [04-types.md](04-types.md) | Types, inference, conversions, value semantics, memory |
| [05-vocabulary.md](05-vocabulary.md) | Reserved words and the core prelude (built-in phrases) |
| [06-errors.md](06-errors.md) | Runtime failures and compiler diagnostics |
| [07-library.md](07-library.md) | The standard library (JSON, the web) and the tools: packages, formatter, language server |
| [examples/](examples/) | 30 example programs covering every construct |

## Wording

**must** / **must not** are requirements on the compiler or the program. **should** is a recommendation. *Layer N* says which audience layer a feature belongs to (see below). Grammar rules are written in EBNF, described in [02-grammar.md](02-grammar.md).

## Layers

HUCO is one language taught in four layers. Every layer compiles to the same native code at the same speed. A program may mix layers freely.

| Layer | For | Features |
|---|---|---|
| 1. Core | Everyone | `set`, `let`, `say`, `if`, loops, lists, text, phrases |
| 2. Structure | Growing programmers | Records, choices, maps, `nothing`, failures, files, tests, modules |
| 3. Professional | Experienced developers | Type annotations, generic phrases, data-carrying choices, `changing` parameters, `do these at the same time` |
| 4. Performance | Speed-critical code | *Outline only in this draft* (see 04-types.md §10) |

Layers 1 and 2 are fully specified. Layer 3 is specified except for abilities (interfaces), which are sketched. Layer 4 is outlined.

## Five rules the whole design follows

1. **Articles are filler.** `the`, `a` and `an` are discarded by the lexer, so `the name of the person` and `name of person` are the same program.
2. **One meaning per sentence.** Every sentence has exactly one parse. Where English could be read two ways, the grammar picks one and the compiler explains it.
3. **Stop words.** When a rule reads `expression "to" ...`, the expression ends at the first top-level `to`. This single rule settles most English ambiguity (see 02-grammar.md §2).
4. **No silent conversions.** Text never becomes a number by itself; Integer never becomes Decimal by itself. The one exception is whole-number literals, which take whichever number type the code needs (04-types.md §3).
5. **Printed values read back as HUCO.** `say` on a list prints `list of 1, 2 and 3`.

## Phase 0 exit criteria

- [x] Grammar written for Layers 1–3
- [x] Core vocabulary and prelude listed
- [x] Type rules written
- [x] 30 example programs, hand-checked for a single parse
- [x] Machine check: the Phase 1 parser (`compiler/`) parses every example with no ambiguity (`huco check spec/examples`, plus `cargo test`)
- [x] Type check: the Phase 2 type checker (`compiler/src/check/`) accepts every example, and `cargo test` covers each E02xx error
- [x] Native code: Phase 3 (`compiler/src/native/`, Cranelift JIT) compiles the whole language (text, lists, sets, maps, records, choices, `nothing`, `try`, `or else`, `changing` inputs, parallel blocks, the prelude) to machine code with `huco run --native`; all 30 examples match their checked output, and failures match the interpreter's reports. Against unoptimized reference programs (`benchmarks/reference/`, Rust standing in for C in debug) native code is within the 2x goal: n-body about 1.1x, fib about 1.4x, binary-trees about 1.7x, and mandelbrot and primes faster than the reference. Against the optimized references it is about 1.2x to 3.6x, which is Phase 4's work.
- [x] LLVM release backend (Phase 4; the 1.2x goal is met on 2 of 5 benchmarks): `huco build` (`compiler/src/native/llvm*.rs`, `aot*.rs`) writes MIR as LLVM IR, has clang optimize it, and links it with the runtime library (`compiler/rtlib/`); built programs behave exactly like `huco run --native` on every example and edge case. Call depth and failure sites travel as hidden arguments; only phrases a `try` can reach report failures to their callers (`llvm_catch.rs`); loops over lists of records read fields through pointers made once per loop (`lower_view.rs`); and fields taken apart from a value a phrase never changes are read in place (`borrow.rs`). Against the optimized references: primes and mandelbrot about 1.0x, fib about 1.5x, binary-trees about 1.6x, n-body about 1.8x to 2.6x. The rest of the gap is the language and the value model: fib pays for the overflow checks the language requires, binary-trees for three allocations per record, and n-body for rebuilding its pointers into the list on every call.
- [ ] Review of open questions (each document ends with its own)
