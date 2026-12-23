//! Minimal dynamic loader for `libgtk-layer-shell.so.0` compatible with `gtk = "0.19"`.
//!
//! Avoids the unmaintained `gtk-layer-shell` crate (pinned to `gtk 0.18`, which conflicts with
//! `wry`'s `gtk 0.19` in the workspace) while calling the exact system C ABI.

use std::ffi::{CString, c_char, c_int, c_void};
use std::sync::OnceLock;

use gtk::gdk;
use gtk::prelude::ObjectType;
use libloading::Library;

use crate::error::{Result, WebError};

const LAYER_BACKGROUND: c_int = 0;
const EDGE_LEFT: c_int = 0;
const EDGE_RIGHT: c_int = 1;
const EDGE_TOP: c_int = 2;
const EDGE_BOTTOM: c_int = 3;
const KEYBOARD_MODE_NONE: c_int = 0;

struct Api {
    _lib: Library,
    is_supported: unsafe extern "C" fn() -> c_int,
    init_for_window: unsafe extern "C" fn(*mut c_void),
    set_layer: unsafe extern "C" fn(*mut c_void, c_int),
    set_namespace: unsafe extern "C" fn(*mut c_void, *const c_char),
    set_anchor: unsafe extern "C" fn(*mut c_void, c_int, c_int),
    set_exclusive_zone: unsafe extern "C" fn(*mut c_void, c_int),
    set_keyboard_mode: unsafe extern "C" fn(*mut c_void, c_int),
    set_monitor: unsafe extern "C" fn(*mut c_void, *mut c_void),
}

// SAFETY: `Api` only holds a process-lifetime `dlopen` handle and immutable C function pointers.
unsafe impl Send for Api {}
// SAFETY: `Api` only holds a process-lifetime `dlopen` handle and immutable C function pointers.
unsafe impl Sync for Api {}

static API: OnceLock<std::result::Result<Api, String>> = OnceLock::new();

fn api() -> Result<&'static Api> {
    let loaded = API.get_or_init(|| {
        // SAFETY: Loading the standard system shared library `libgtk-layer-shell.so.0`.
        let lib = unsafe { Library::new("libgtk-layer-shell.so.0") }
            .or_else(|_| {
                // SAFETY: Fallback to unversioned soname if symlinked in linker search path.
                unsafe { Library::new("libgtk-layer-shell.so") }
            })
            .map_err(|e| {
                format!(
                    "failed to load libgtk-layer-shell.so.0 (install `gtk-layer-shell`): {e}"
                )
            })?;

        // SAFETY: All symbols and C signatures match `/usr/include/gtk-layer-shell/gtk-layer-shell.h`.
        let (
            is_supported,
            init_for_window,
            set_layer,
            set_namespace,
            set_anchor,
            set_exclusive_zone,
            set_keyboard_mode,
            set_monitor,
        ) = unsafe {
            (
                *lib.get::<unsafe extern "C" fn() -> c_int>(b"gtk_layer_is_supported\0")
                    .map_err(|e| e.to_string())?,
                *lib.get::<unsafe extern "C" fn(*mut c_void)>(b"gtk_layer_init_for_window\0")
                    .map_err(|e| e.to_string())?,
                *lib.get::<unsafe extern "C" fn(*mut c_void, c_int)>(b"gtk_layer_set_layer\0")
                    .map_err(|e| e.to_string())?,
                *lib.get::<unsafe extern "C" fn(*mut c_void, *const c_char)>(
                    b"gtk_layer_set_namespace\0",
                )
                .map_err(|e| e.to_string())?,
                *lib.get::<unsafe extern "C" fn(*mut c_void, c_int, c_int)>(
                    b"gtk_layer_set_anchor\0",
                )
                .map_err(|e| e.to_string())?,
                *lib.get::<unsafe extern "C" fn(*mut c_void, c_int)>(
                    b"gtk_layer_set_exclusive_zone\0",
                )
                .map_err(|e| e.to_string())?,
                *lib.get::<unsafe extern "C" fn(*mut c_void, c_int)>(
                    b"gtk_layer_set_keyboard_mode\0",
                )
                .map_err(|e| e.to_string())?,
                *lib.get::<unsafe extern "C" fn(*mut c_void, *mut c_void)>(
                    b"gtk_layer_set_monitor\0",
                )
                .map_err(|e| e.to_string())?,
            )
        };

        Ok(Api {
            _lib: lib,
            is_supported,
            init_for_window,
            set_layer,
            set_namespace,
            set_anchor,
            set_exclusive_zone,
            set_keyboard_mode,
            set_monitor,
        })
    });

    loaded.as_ref().map_err(|msg| WebError::WebView(msg.clone()))
}

/// Configures `window` as a fullscreen background `zwlr_layer_shell_v1` wallpaper surface.
pub(crate) fn configure_background_window(
    window: &gtk::Window,
    namespace: &str,
    monitor: Option<&gdk::Monitor>,
) -> Result<()> {
    let api = api()?;
    // SAFETY: `gtk::init()` has succeeded; `gtk_layer_is_supported()` queries the active GDK display.
    if unsafe { (api.is_supported)() } == 0 {
        return Err(WebError::WebView(
            "gtk-layer-shell is not supported on this Wayland compositor".into(),
        ));
    }

    let ns = CString::new(namespace)
        .map_err(|e| WebError::WebView(format!("invalid layer namespace: {e}")))?;
    let win_ptr = window.as_ptr().cast::<c_void>();

    // SAFETY: `win_ptr` is a valid, unrealized `GtkWindow*` owned by `window`; `ns` is NUL-terminated.
    unsafe {
        (api.init_for_window)(win_ptr);
        (api.set_layer)(win_ptr, LAYER_BACKGROUND);
        (api.set_namespace)(win_ptr, ns.as_ptr());
        (api.set_anchor)(win_ptr, EDGE_LEFT, 1);
        (api.set_anchor)(win_ptr, EDGE_RIGHT, 1);
        (api.set_anchor)(win_ptr, EDGE_TOP, 1);
        (api.set_anchor)(win_ptr, EDGE_BOTTOM, 1);
        (api.set_exclusive_zone)(win_ptr, -1);
        (api.set_keyboard_mode)(win_ptr, KEYBOARD_MODE_NONE);
        if let Some(mon) = monitor {
            let mon_ptr = mon.as_ptr().cast::<c_void>();
            (api.set_monitor)(win_ptr, mon_ptr);
        }
    }

    Ok(())
}
