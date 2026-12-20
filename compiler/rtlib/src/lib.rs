//! HUCO's runtime as a static library. `huco build` links it into every program
//! it makes; the program starts in `huco_aot_main` (see `huco::native::aot_entry`).

/// The allocator `huco run` uses, so built programs allocate just as fast.
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

// Re-exported so the library keeps them as symbols: built programs start in
// `huco_aot_main` and read these globals by name.
pub use huco::native::aot_entry::{huco_aot_main, CALL_DEPTH, CALL_SITES, FAILING};
