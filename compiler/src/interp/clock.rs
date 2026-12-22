//! The time of day, and waiting: from the operating system, or in a browser from
//! the page that runs HUCO (see `playground/`), where Rust has neither.

#[cfg(not(target_arch = "wasm32"))]
mod host {
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    pub fn now() -> f64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
    }

    pub fn nanos() -> u64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64)
    }

    pub fn wait(seconds: f64) {
        std::thread::sleep(Duration::from_secs_f64(seconds));
    }
}

#[cfg(target_arch = "wasm32")]
mod host {
    #[link(wasm_import_module = "huco")]
    extern "C" {
        /// Seconds since 1970.
        fn clock() -> f64;
        fn pause(seconds: f64);
    }

    pub fn now() -> f64 {
        // SAFETY: the page gives this function; it takes and gives plain numbers.
        unsafe { clock() }
    }

    pub fn nanos() -> u64 {
        (now() * 1e9) as u64
    }

    pub fn wait(seconds: f64) {
        // SAFETY: as `clock`.
        unsafe { pause(seconds) }
    }
}

pub(crate) use host::{nanos, now, wait};
