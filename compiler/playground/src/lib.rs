//! HUCO in the browser. The page (`site/`) loads this as WebAssembly, puts the
//! program's text in its memory with [`huco_alloc`], and calls [`huco_run`],
//! [`huco_check`] or [`huco_format`].
//!
//! Output goes out through the page's `write` function as it is made. Input comes
//! in through `read_line`; the page answers with what the person typed. (See
//! `site/worker.js` for how it waits for them.)

mod program;

#[cfg(target_arch = "wasm32")]
mod browser;

pub use program::{check, format, run, End};
