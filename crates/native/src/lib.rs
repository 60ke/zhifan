#[cfg(any(test, target_os = "macos", target_os = "windows"))]
mod binding;
#[cfg(any(test, target_os = "macos", target_os = "windows"))]
mod focus;
#[cfg(target_os = "macos")]
#[path = "mac.rs"]
mod platform;
#[cfg(target_os = "windows")]
#[path = "windows.rs"]
mod platform;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod shortcut;
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub use {
    binding::Binding,
    platform::{Target, allows_history, is_foreground, reposition, revision},
    shortcut::{Registration, install},
};
