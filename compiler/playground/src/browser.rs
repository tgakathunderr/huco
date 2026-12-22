//! The functions the page calls, and those it gives.

use std::io::{BufReader, Read, Write};

use crate::program::{check, format, run, End};

#[link(wasm_import_module = "huco")]
extern "C" {
    /// Takes `len` bytes of output, UTF-8 but perhaps cut inside a character.
    fn write(ptr: *const u8, len: usize);
    /// Puts up to `len` bytes of typed input at `ptr`, and gives how many. It
    /// doesn't come back when there is no input yet: the page starts again with it.
    fn read(ptr: *mut u8, len: usize) -> usize;
    /// Takes the result of a call: `kind` 0 is fine, 1 a problem.
    fn result(kind: u32, ptr: *const u8, len: usize);
}

struct Page;

impl Write for Page {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        // SAFETY: the page only reads these bytes, and only during the call.
        unsafe { write(bytes.as_ptr(), bytes.len()) };
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Read for Page {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        // SAFETY: the page writes at most `into.len()` bytes into it, during the call.
        Ok(unsafe { read(into.as_mut_ptr(), into.len()) }.min(into.len()))
    }
}

fn give(kind: u32, text: &str) {
    // SAFETY: as `Page::write`.
    unsafe { result(kind, text.as_ptr(), text.len()) }
}

/// Room for `len` bytes of program text, which the next call takes back.
#[no_mangle]
pub extern "C" fn huco_alloc(len: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; len].into_boxed_slice()).cast()
}

/// Takes back the text the page put at `ptr`.
fn take(ptr: *mut u8, len: usize) -> String {
    // SAFETY: the page passes a pointer from `huco_alloc` with the same length, once.
    let bytes = unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)) };
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Runs the program. `seed` fixes its random numbers.
#[no_mangle]
pub extern "C" fn huco_run(ptr: *mut u8, len: usize, seed: f64) {
    match run(&take(ptr, len), seed as u64, &mut Page, &mut BufReader::new(Page)) {
        End::Finished => give(0, ""),
        End::Problem(why) => give(1, &why),
    }
}

/// Gives the program's problems as JSON (see `program::check`).
#[no_mangle]
pub extern "C" fn huco_check(ptr: *mut u8, len: usize) {
    give(0, &check(&take(ptr, len)).to_string());
}

/// Gives the program laid out the standard way, or why it can't be.
#[no_mangle]
pub extern "C" fn huco_format(ptr: *mut u8, len: usize) {
    match format(&take(ptr, len)) {
        Ok(text) => give(0, &text),
        Err(why) => give(1, &why),
    }
}
