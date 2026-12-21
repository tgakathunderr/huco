//! `huco build`: turns LLVM IR into a program file with clang, linked with HUCO's
//! runtime library (`huco_rt.lib`, built next to the `huco` command).

use std::path::{Path, PathBuf};
use std::process::Command;

/// The optimization level programs are built with.
const OPT_LEVEL: &str = "-O2";

/// Libraries the runtime (Rust's standard library) needs on Windows, as
/// `cargo rustc -p huco-rt -- --print native-static-libs` lists them.
const WINDOWS_LIBS: &[&str] =
    &["psapi.lib", "shell32.lib", "user32.lib", "advapi32.lib", "bcrypt.lib", "kernel32.lib", "ntdll.lib", "userenv.lib", "ws2_32.lib", "dbghelp.lib"];

/// Libraries only GPU loops use (through `wgpu`), loaded the first time a GPU
/// loop runs instead of when the program starts, which they would slow down.
const WINDOWS_DELAYED: &[&str] = &["setupapi.dll", "oleaut32.dll", "gdi32.dll", "opengl32.dll", "d3d12.dll", "dxgi.dll"];

/// What the runtime library needs on macOS: Metal for GPU loops, and the
/// system's security and network settings for the web client.
const MACOS_FRAMEWORKS: &[&str] = &["Metal", "QuartzCore", "CoreGraphics", "Foundation", "CoreFoundation", "Security", "SystemConfiguration"];

/// clang: `HUCO_CLANG`, else on the PATH, else where the LLVM installer puts it.
fn clang() -> PathBuf {
    if let Some(path) = std::env::var_os("HUCO_CLANG") {
        return PathBuf::from(path);
    }
    let installed = Path::new(r"C:\Program Files\LLVM\bin\clang.exe");
    if cfg!(windows) && installed.exists() && Command::new("clang").arg("--version").output().is_err() {
        return installed.to_path_buf();
    }
    PathBuf::from("clang")
}

/// The runtime library: `HUCO_RUNTIME_LIB`, else next to the running `huco`.
fn runtime_lib() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("HUCO_RUNTIME_LIB") {
        return Ok(PathBuf::from(path));
    }
    let name = if cfg!(windows) { "huco_rt.lib" } else { "libhuco_rt.a" };
    let exe = std::env::current_exe().map_err(|e| format!("Can't find where `huco` is: {e}"))?;
    let lib = exe.with_file_name(name);
    if lib.exists() {
        Ok(lib)
    } else {
        Err(format!("HUCO's runtime library `{}` is missing. Build it with `cargo build --release` in `compiler/`.", lib.display()))
    }
}

/// Compiles and links `ir` into the program file `out`.
pub(super) fn link(ir: &str, out: &Path) -> Result<(), String> {
    let lib = runtime_lib()?;
    let ll = std::env::temp_dir().join(format!("huco-build-{}.ll", std::process::id()));
    std::fs::write(&ll, ir).map_err(|e| format!("Can't write `{}`: {e}", ll.display()))?;
    let mut cmd = Command::new(clang());
    cmd.arg(OPT_LEVEL).arg("-w").arg(&ll).arg(&lib).arg("-o").arg(out);
    if cfg!(windows) {
        cmd.arg("-fms-runtime-lib=dll").args(WINDOWS_LIBS.iter().map(|l| format!("-l{}", l.trim_end_matches(".lib"))));
        cmd.arg("-ldelayimp").args(WINDOWS_DELAYED.iter().map(|d| format!("-Wl,/DELAYLOAD:{d}")));
    } else if cfg!(target_os = "macos") {
        cmd.args(["-lpthread", "-lm", "-liconv"]).args(MACOS_FRAMEWORKS.iter().flat_map(|f| ["-framework", f]));
    } else {
        cmd.args(["-lpthread", "-ldl", "-lm"]);
    }
    let result = cmd.output();
    let keep = std::env::var_os("HUCO_KEEP_IR").is_some();
    if !keep {
        let _ = std::fs::remove_file(&ll);
    }
    let output = result.map_err(|e| format!("Can't run clang ({e}). Install LLVM, or set HUCO_CLANG to clang's path."))?;
    if output.status.success() {
        return Ok(());
    }
    let mut message = String::from_utf8_lossy(&output.stderr).into_owned();
    if keep {
        message.push_str(&format!("\n(The LLVM IR is in `{}`.)", ll.display()));
    }
    Err(format!("clang could not build the program:\n{message}"))
}
