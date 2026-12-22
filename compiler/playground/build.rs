//! Gives the browser build a bigger stack than WebAssembly's usual 1 MiB, so the
//! browser's own limit on nested calls is the one that is reached, and reported.

const STACK_BYTES: usize = 32 * 1024 * 1024;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ARCH").is_ok_and(|arch| arch == "wasm32") {
        println!("cargo:rustc-link-arg-cdylib=-zstack-size={STACK_BYTES}");
    }
}
