//! What the editor needs from the system it runs on.
//!
//! On the desktop these are plain re-exports of `std`. In the browser there is
//! no file system, no usable clock in `std` and no threads, so the same names
//! are backed by files in memory, the browser clock and a worker.
#[cfg(any(test, target_arch = "wasm32"))]
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
#[doc(hidden)]
pub mod memory_fs;

#[cfg(not(target_arch = "wasm32"))]
pub mod fs {
    pub use std::fs::*;
    use std::{
        io,
        path::{Path, PathBuf},
    };

    pub fn exists(path: impl AsRef<Path>) -> bool {
        path.as_ref().exists()
    }
    pub fn is_file(path: impl AsRef<Path>) -> bool {
        path.as_ref().is_file()
    }
    pub fn is_dir(path: impl AsRef<Path>) -> bool {
        path.as_ref().is_dir()
    }
    pub fn canonicalize(path: impl AsRef<Path>) -> io::Result<PathBuf> {
        path.as_ref().canonicalize()
    }
}
#[cfg(target_arch = "wasm32")]
pub use memory_fs as fs;

pub mod time {
    #[cfg(not(target_arch = "wasm32"))]
    pub use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
    #[cfg(target_arch = "wasm32")]
    pub use web_time::{Duration, Instant, SystemTime, UNIX_EPOCH};
}

#[cfg(target_arch = "wasm32")]
pub mod web;

use std::path::{Path, PathBuf};

/// `Path::is_absolute` is always false in the browser, which has no drives.
pub fn is_absolute(path: &Path) -> bool {
    path.is_absolute() || (cfg!(target_arch = "wasm32") && path.has_root())
}

pub fn current_dir() -> PathBuf {
    if cfg!(target_arch = "wasm32") {
        PathBuf::from("/")
    } else {
        std::env::current_dir().unwrap_or_default()
    }
}

pub fn temp_dir() -> PathBuf {
    if cfg!(target_arch = "wasm32") {
        PathBuf::from("/tmp")
    } else {
        std::env::temp_dir()
    }
}
