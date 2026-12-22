# Contributing to HUCO

Thank you for helping. Bug reports, confusing error messages, programs that read badly, and code are all welcome.

## Reporting a problem

Open an issue with:

- the HUCO program (as small as you can make it) and the `huco` command you ran;
- what happened, and what you expected;
- `huco --version` and your operating system (and GPU, for `on the graphics card` loops).

A confusing error message is a bug: please report those too. For security problems, see [SECURITY.md](SECURITY.md) instead.

## Building and testing

You need a [Rust toolchain](https://rustup.rs). `huco build` and its tests also need [LLVM](https://llvm.org)'s clang; those tests are skipped without it.

```powershell
cd compiler
cargo build --release
cargo test --release
cargo clippy --workspace --all-targets --release -- -D warnings
```

All three must pass before a change is merged. CI runs them on Windows, Linux and macOS.

The playground and lesson (`site/`) need [Node](https://nodejs.org) to test, and run HUCO built for the browser:

```powershell
rustup target add wasm32-unknown-unknown
cd compiler
cargo build -p huco-playground --release --target wasm32-unknown-unknown
copy target\wasm32-unknown-unknown\release\huco_playground.wasm ..\site\huco.wasm
cd ..\site
npm test
```

To see it, serve the `site` folder with any web server, for example `python -m http.server`.

## Making a change

- **The spec comes first.** A change to the language starts as a change to [spec/](spec/), which wins wherever the code and the research disagree.
- **Tests with every change.** A new feature or fix comes with tests: unit tests next to the code, programs in `compiler/tests/native/` (which must give the same output in the interpreter and in native code), or expected outputs in `compiler/tests/expected/`.
- **Error messages are part of the design.** They are written in plain English, say what is wrong and, where possible, what to write instead. New errors get a code in [spec/06-errors.md](spec/06-errors.md).
- **Style.** The Rust code uses lines of up to about 150 columns and is not run through `cargo fmt`; match the code around your change. No `unwrap` outside tests, and every `unsafe` block has a `// SAFETY:` comment. Keep files under about 800 lines and functions under about 50.
- **HUCO files** are laid out with `huco format`.
- **Commits** follow [Conventional Commits](https://www.conventionalcommits.org): `feat: …`, `fix: …`, `docs: …`, `perf: …`, `test: …`, `refactor: …`, `chore: …`.

## License of contributions

HUCO is licensed under either of the [MIT license](LICENSE-MIT) or the [Apache License, Version 2.0](LICENSE-APACHE), at your option. Unless you explicitly state otherwise, any contribution you intentionally submit for inclusion in HUCO, as defined in the Apache-2.0 license, is dual licensed as above, without any additional terms or conditions.
