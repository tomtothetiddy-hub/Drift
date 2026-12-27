//! Everything the shell asks of Windows, one module per feature.
//!
//! Slow or blocking calls run on worker threads and report back through a `Post` closure.
//! Nothing here knows about the interface.
pub mod agents;
pub mod apps;
pub mod audio;
pub mod clipboard;
pub mod files;
pub mod image;
pub mod keys;
pub mod media;
pub mod net;
pub mod notify;
pub mod power;
pub mod privacy;
pub mod sqlite;
pub mod stats;
pub mod taskbar;
pub mod tray;
pub mod util;
pub mod wallpaper;
#[cfg(feature = "online-feeds")]
pub mod web;
#[cfg(not(feature = "online-feeds"))]
pub mod web {
    pub const AVAILABLE: bool = false;

    // Fail closed even if a new caller forgets to check availability.
    pub fn get(_: &str) -> windows::core::Result<String> {
        Err(windows::Win32::Foundation::E_ACCESSDENIED.into())
    }

    #[test]
    fn offline_build_denies_even_explicit_requests() {
        assert_eq!(get("https://example.invalid").unwrap_err().code(), windows::Win32::Foundation::E_ACCESSDENIED);
    }
}
pub mod wins;

use std::sync::Arc;

/// How a worker thread reports back.
pub type Post<T> = Arc<dyn Fn(T) + Send + Sync>;

pub use windows::core::{Error, Result};
