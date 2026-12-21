//! The `huco` command.
//!
//!   huco run [--native] <file> [arguments...]  run a program
//!   huco build <file> [-o <program>]          make a standalone program with LLVM
//!   huco test <file>                           run a file's `test` blocks
//!   huco check [--terse] <file or folder>...   report problems in HUCO files
//!   huco parse [--terse] <file>                show the syntax tree of a file
//!   huco format [--check] <file or folder>...  lay files out the standard way
//!   huco lsp                                   serve editors (Language Server Protocol)
//!   huco new | add | fetch                     make a project, add and fetch packages

use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// A faster allocator than the system one: HUCO programs allocate many small values.
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

use huco::ast_print::Printer;
use huco::diag::render;
use huco::interp::{render_failure, Interpreter, Outcome, RunOptions};
use huco::check::{check_program_typed, parse_and_check};
use huco::native::NativeError;
use huco::parser::{parse_source, ParseOutput};

/// The interpreter recurses for nested phrase calls, so it gets a large stack.
const INTERPRETER_STACK_BYTES: usize = 512 * 1024 * 1024;

const USAGE: &str = "\
HUCO (Human-Code) front end

Usage:
  huco run [--native] <file> [arguments...]  Run a program
  huco build <file> [-o <program>]           Make a standalone, optimized program
  huco test <file>                           Run the file's `test` blocks
  huco check [--terse] <file or folder>...   Check HUCO files for problems
  huco parse [--terse] <file>                Show how a file is understood
  huco format [--check] <file or folder>...  Lay files out the standard way
  huco lsp                                   Run the language server (for editors)
  huco new <name>                            Make a project folder with a huco.toml
  huco add <name> --path <folder>            Add a package from a folder
  huco add <name> --git <url> [--rev <rev>]  Add a package from a git repository
  huco fetch                                 Get the project's git packages
  huco --version

--native compiles the program to machine code first (much faster).
build    compiles through LLVM (needs clang) to a program file that runs
         without HUCO: the fastest way to run a finished program.
--terse prints one line per problem: file:line:col: error[CODE]: message
Set HUCO_SEED to a number to make `random number from … to …` repeatable.";

struct Options {
    terse: bool,
    paths: Vec<PathBuf>,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(command) = args.first() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let options = Options {
        terse: args.iter().any(|a| a == "--terse"),
        paths: args[1..].iter().filter(|a| !a.starts_with("--")).map(PathBuf::from).collect(),
    };
    match command.as_str() {
        "run" | "test" => on_big_stack(command == "run", args[1..].to_vec()),
        "check" => check(&options),
        "build" => build(&args[1..]),
        "parse" => parse(&options),
        "format" => format(&options, args.iter().any(|a| a == "--check")),
        "lsp" => language_server(),
        "new" | "add" | "fetch" => package(command, &args[1..]),
        "--version" | "-V" => {
            println!("huco {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        "--help" | "-h" | "help" => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        other => {
            eprintln!("Unknown command `{other}`.\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

/// Runs `huco run` or `huco test` on a thread with room for deep recursion.
fn on_big_stack(is_run: bool, rest: Vec<String>) -> ExitCode {
    let worker = std::thread::Builder::new().stack_size(INTERPRETER_STACK_BYTES).spawn(move || if is_run { run(&rest) } else { test(&rest) });
    match worker.map(|w| w.join()) {
        Ok(Ok(code)) => code,
        _ => {
            eprintln!("The interpreter stopped unexpectedly.");
            ExitCode::FAILURE
        }
    }
}

/// `huco lsp`, on a thread with the interpreter's large stack: deeply nested code
/// in an editor must not overflow it.
fn language_server() -> ExitCode {
    let worker = std::thread::Builder::new()
        .stack_size(INTERPRETER_STACK_BYTES)
        .spawn(|| huco::lsp::serve(std::io::stdin().lock(), std::io::stdout().lock()));
    match worker.map(|w| w.join()) {
        Ok(Ok(Ok(()))) => ExitCode::SUCCESS,
        Ok(Ok(Err(e))) => {
            eprintln!("huco lsp: {e}");
            ExitCode::FAILURE
        }
        _ => {
            eprintln!("huco lsp stopped unexpectedly.");
            ExitCode::FAILURE
        }
    }
}

fn package(command: &str, args: &[String]) -> ExitCode {
    match huco::package::command(command, args) {
        Ok(lines) => {
            lines.iter().for_each(|l| println!("{l}"));
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

/// All `.huco` files under the given paths, in a stable order.
fn collect_files(paths: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    for path in paths {
        if path.is_dir() {
            let entries = std::fs::read_dir(path).map_err(|e| format!("Can't read folder {}: {e}", path.display()))?;
            let mut children: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
            children.sort();
            let hidden = |c: &PathBuf| c.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'));
            let nested: Vec<PathBuf> =
                children.into_iter().filter(|c| !hidden(c) && (c.is_dir() || c.extension().is_some_and(|x| x == "huco"))).collect();
            files.extend(collect_files(&nested)?);
        } else if path.exists() {
            files.push(path.clone());
        } else {
            return Err(format!("There is no file or folder called {}.", path.display()));
        }
    }
    Ok(files)
}

/// `huco format`: rewrites files in the standard layout, or with `--check`
/// only says which ones aren't (and fails if any aren't).
fn format(options: &Options, check_only: bool) -> ExitCode {
    let files = match collect_files(&options.paths) {
        Ok(files) if !files.is_empty() => files,
        Ok(_) => {
            eprintln!("Tell me which files or folders to format.\n\n{USAGE}");
            return ExitCode::from(2);
        }
        Err(msg) => {
            eprintln!("{msg}");
            return ExitCode::from(2);
        }
    };
    let mut failed = false;
    for file in files {
        match huco::format::format_file(&file) {
            Ok((original, formatted)) if original == formatted => {}
            Ok(_) if check_only => {
                println!("{} is not formatted", file.display());
                failed = true;
            }
            Ok((_, formatted)) => match std::fs::write(&file, formatted) {
                Ok(()) => println!("Formatted {}", file.display()),
                Err(e) => {
                    eprintln!("Can't write {}: {e}", file.display());
                    failed = true;
                }
            },
            Err(why) => {
                eprintln!("{} was not formatted: {why}", file.display());
                failed = true;
            }
        }
    }
    if failed { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

/// A program and the modules it uses, joined into one source (see `huco::modules`).
fn read(path: &Path) -> Result<String, String> {
    huco::modules::load(path)
}

fn check(options: &Options) -> ExitCode {
    if options.paths.is_empty() {
        eprintln!("Tell me which files or folders to check.\n\n{USAGE}");
        return ExitCode::from(2);
    }
    let files = match collect_files(&options.paths) {
        Ok(files) => files,
        Err(msg) => {
            eprintln!("{msg}");
            return ExitCode::from(2);
        }
    };
    let (mut errors, mut warnings) = (0, 0);
    for file in &files {
        let src = match read(file) {
            Ok(src) => src,
            Err(msg) => {
                eprintln!("{msg}");
                errors += 1;
                continue;
            }
        };
        let output = parse_and_check(&src);
        for d in &output.diagnostics {
            eprintln!("{}", render(d, &file.display().to_string(), &src, options.terse));
            if d.is_warning() { warnings += 1 } else { errors += 1 }
        }
    }
    let plural = |n: usize, word: &str| format!("{n} {word}{}", if n == 1 { "" } else { "s" });
    println!(
        "Checked {}: {}, {}.",
        plural(files.len(), "file"),
        plural(errors, "error"),
        plural(warnings, "warning")
    );
    if errors > 0 { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

fn parse(options: &Options) -> ExitCode {
    let [file] = options.paths.as_slice() else {
        eprintln!("`huco parse` takes exactly one file.\n\n{USAGE}");
        return ExitCode::from(2);
    };
    let src = match read(file) {
        Ok(src) => src,
        Err(msg) => {
            eprintln!("{msg}");
            return ExitCode::from(2);
        }
    };
    let output = parse_source(&src);
    print!("{}", Printer::new(&output.tables).program(&output.program));
    for d in &output.diagnostics {
        eprintln!("{}", render(d, &file.display().to_string(), &src, options.terse));
    }
    if output.diagnostics.iter().any(|d| !d.is_warning()) { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

/// Reads and parses a file for running. Prints problems and returns `None` if there are any.
fn load(file: &Path) -> Option<(String, ParseOutput)> {
    let src = match read(file) {
        Ok(src) => src,
        Err(msg) => {
            eprintln!("{msg}");
            return None;
        }
    };
    let output = parse_and_check(&src);
    let errors: Vec<_> = output.diagnostics.iter().filter(|d| !d.is_warning()).collect();
    for d in &output.diagnostics {
        eprintln!("{}", render(d, &file.display().to_string(), &src, false));
    }
    if !errors.is_empty() {
        eprintln!("The program has problems, so it was not run.");
        return None;
    }
    Some((src, output))
}

fn seed_from_env() -> Option<u64> {
    std::env::var("HUCO_SEED").ok().and_then(|s| s.trim().parse().ok())
}

fn run(args: &[String]) -> ExitCode {
    if args.first().is_some_and(|a| a == "--native") {
        return run_native(&args[1..]);
    }
    let Some(file) = args.first().map(PathBuf::from) else {
        eprintln!("Tell me which file to run.\n\n{USAGE}");
        return ExitCode::from(2);
    };
    let Some((src, output)) = load(&file) else { return ExitCode::FAILURE };
    let options = RunOptions { args: args[1..].to_vec(), seed: seed_from_env() };
    let (stdout, stdin) = (std::io::stdout(), std::io::stdin());
    let (mut out, mut input) = (stdout.lock(), stdin.lock());
    let mut interp = Interpreter::new(&output.program, &output.tables, &src, &mut out, &mut input, options);
    match interp.run(&output.program) {
        Outcome::Finished => ExitCode::SUCCESS,
        Outcome::Exit(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
        Outcome::Failed(f) => {
            eprintln!("{}", render_failure(&f, &file.display().to_string(), &src));
            ExitCode::FAILURE
        }
    }
}

/// `huco run --native`: compiles to machine code with Cranelift and runs it.
fn run_native(args: &[String]) -> ExitCode {
    let Some(file) = args.first().map(PathBuf::from) else {
        eprintln!("Tell me which file to run.\n\n{USAGE}");
        return ExitCode::from(2);
    };
    let Some((src, output)) = load(&file) else { return ExitCode::FAILURE };
    let (_, info) = check_program_typed(&output.program, &output.tables, &src);
    let name = file.display().to_string();
    let run = huco::native::RunInfo { src: &src, file: &name, args: args[1..].to_vec(), seed: seed_from_env() };
    match huco::native::run(&output, &info, run) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => native_error(&e, &src, &name),
    }
}

/// `huco build <file> [-o <program>]`: a standalone program, through LLVM.
fn build(args: &[String]) -> ExitCode {
    let (mut file, mut out) = (None, None);
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "-o" => out = rest.next().map(PathBuf::from),
            _ if file.is_none() => file = Some(PathBuf::from(arg)),
            _ => {
                eprintln!("`huco build` takes one file (and `-o <program>`).\n\n{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    let Some(file) = file else {
        eprintln!("Tell me which file to build.\n\n{USAGE}");
        return ExitCode::from(2);
    };
    let out = out.unwrap_or_else(|| file.with_extension(std::env::consts::EXE_EXTENSION));
    let Some((src, output)) = load(&file) else { return ExitCode::FAILURE };
    let (_, info) = check_program_typed(&output.program, &output.tables, &src);
    let name = file.display().to_string();
    match huco::native::build(&output, &info, &src, &name, &out) {
        Ok(()) => {
            println!("Built {}", out.display());
            ExitCode::SUCCESS
        }
        Err(e) => native_error(&e, &src, &name),
    }
}

fn native_error(e: &NativeError, src: &str, name: &str) -> ExitCode {
    match e {
        NativeError::Unsupported(u) => {
            let line = src[..u.span.start.min(src.len())].matches('\n').count() + 1;
            eprintln!("Native code can't compile this yet: {} (line {line} of {name}).", u.what);
            eprintln!("Run without --native to use the interpreter.");
            ExitCode::from(3)
        }
        NativeError::Codegen(msg) => {
            eprintln!("Native code generation failed. This is a bug in HUCO, not in your program.\n{msg}");
            ExitCode::FAILURE
        }
        NativeError::Build(msg) => {
            eprintln!("{msg}");
            ExitCode::FAILURE
        }
    }
}

fn test(args: &[String]) -> ExitCode {
    let [file] = args else {
        eprintln!("`huco test` takes exactly one file.\n\n{USAGE}");
        return ExitCode::from(2);
    };
    let file = PathBuf::from(file);
    let Some((src, output)) = load(&file) else { return ExitCode::FAILURE };
    let options = RunOptions { args: Vec::new(), seed: seed_from_env() };
    let (stdout, stdin) = (std::io::stdout(), std::io::stdin());
    let (mut out, mut input) = (stdout.lock(), stdin.lock());
    let results = {
        let mut interp = Interpreter::new(&output.program, &output.tables, &src, &mut out, &mut input, options);
        interp.run_tests(&output.program)
    };
    let failed = results.iter().filter(|(_, f)| f.is_some()).count();
    for (name, failure) in &results {
        match failure {
            None => println!("PASS  {name}"),
            Some(f) => println!("FAIL  {name}\n{}", indent(&render_failure(f, &file.display().to_string(), &src))),
        }
    }
    println!("{} passed, {failed} failed.", results.len() - failed);
    if failed > 0 { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

fn indent(text: &str) -> String {
    text.lines().map(|l| format!("      {l}")).collect::<Vec<_>>().join("\n")
}
