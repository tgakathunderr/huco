# Changelog

All notable changes to HUCO. Versions follow [Semantic Versioning](https://semver.org); while HUCO is in alpha, any release may change the language.

## Unreleased

### Learn it

- **[A course](https://tgakathunderr.github.io/huco/course.html)** in 25 chapters, from the first sentence to a web service. Each has a short animated video, spoken by [Melfield](https://melfield.unikai.in), and three programs to change in the browser. The site's tests run every program in it ([course/](course/)).

## 1.0.0-alpha.2 (2026-12-22)

HUCO for people who have never programmed.

### Try it without installing

- **[A playground](https://tgakathunderr.github.io/huco/)** in the browser: HUCO's checker and interpreter, built as WebAssembly (`compiler/playground/`). Programs run on your own computer and aren't sent anywhere.
- **[A first lesson](https://tgakathunderr.github.io/huco/learn.html)**, in eight steps, from one sentence to a guessing game.

### The language

- `is greater than` means `is more than`, and `is equal to` and `is not equal to` mean `is` and `is not`.
- Errors say what to write instead for many sentences newcomers try, such as `print "hi"`, `x = 5`, `else:`, `if age is over 18:` or `set first name to "Ada"`.

### Editors

- A [VS Code extension](editors/vscode/): colours, problems as you type, hover, completion, formatting and a Run button.

### Known limitations

- In the browser, files, web servers and graphics cards aren't available (GPU loops run on the CPU), and phrases can call each other less deeply than the 10,000 calls downloaded HUCO allows.
- Those of 1.0.0-alpha.1, below, still apply.

## 1.0.0-alpha.1 (2026-12-21)

The first public release. HUCO is a general-purpose programming language written in plain English, statically typed and compiled to native code.

**Alpha** means: the language and its standard library may still change between releases, and some parts are only tested on one platform (see *Known limitations*). Please try it, and report what breaks or reads badly.

### The language

- Layers 1 to 3 of the specification ([spec/](spec/)): variables, phrases (HUCO's functions), records, choices, lists, sets and maps, `nothing`, failures with `try`, files, tests, type annotations, generic phrases, `changing` inputs, and `do these at the same time` blocks.
- Layer 4 in part: the 32-bit `Single` decimal type, and `on the graphics card` loops.
- Type inference with errors explained in English, each with a code and usually a suggestion.
- Modules (`use NAME`), with `private` definitions.

### The `huco` command

- `huco run`: run with the interpreter; `huco run --native`: compile to machine code first (Cranelift).
- `huco build`: an optimized, standalone program through LLVM (needs clang).
- `huco test`, `huco check`, `huco parse`.
- `huco format` and `huco lsp` (a language server for editors).
- `huco new`, `huco add` and `huco fetch` for projects and packages (folders or git, with a lock file).

### Standard library

- `use json`: reading and writing JSON.
- `use web`: an HTTP/1.1 server and client.
- Text, numbers, lists, maps, files and folders, time and random numbers in the prelude.

### Graphics cards

- `on the graphics card, for each …:` loops run on the GPU through `wgpu` (Vulkan, DirectX 12, Metal), with totals, lists of records and inner loops, and fall back to the CPU with the same results.

### Known limitations

- Developed and tested on Windows. The Linux and macOS archives are built and tested by CI before each release, but have had little real use.
- GPU loops are tested on an Intel GPU only, not yet on NVIDIA or AMD.
- On macOS, Metal refuses some GPU loops that add up a total; those run on the CPU instead, with the same results.
- `huco build` is within about 1.2x of C on two of the five benchmarks, and up to 2.6x on the others (see the README).
- The web server is for small services: HTTP/1.1 only, no HTTPS (put it behind a proxy that adds HTTPS), one reply per connection.
- No C interop yet, and no concurrency beyond `do these at the same time`.
