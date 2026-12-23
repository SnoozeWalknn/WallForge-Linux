//! Ultra-lightweight pure-Rust background daemon for WallForge / `frame-rust` on Linux.
//! Zero GTK3 / GLib / WebKit2GTK dependencies (~5 MB idle RSS).

#[cfg(target_os = "linux")]
pub mod desktops;
#[cfg(target_os = "linux")]
pub mod gaming;
#[cfg(target_os = "linux")]
pub mod ipc;
