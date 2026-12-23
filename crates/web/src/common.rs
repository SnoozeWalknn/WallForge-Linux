//! Shared platform-independent web wallpaper types and input resolution.

use std::path::{Path, PathBuf};

use frame_scene::WallpaperProject;
use serde_json::Value;

use crate::error::{Result, WebError};

/// IPC message emitted by the Wallpaper Engine JS shim back to the Rust host.
#[derive(Debug, Clone)]
pub enum WebIpcMessage {
    /// Page finished parsing and `window.__frameBridge` is ready.
    DomReady,
    /// Wallpaper contains a cross-origin `<iframe>` (OOPIF) that requires native mouse routing.
    CrossOriginIframe,
    /// Wallpaper registered a Wallpaper Engine audio (`"audio"`) or media (`"media"`) listener.
    ListenerRegistered {
        /// Listener family (`"audio"` or `"media"`).
        kind: String,
    },
    /// Wallpaper called `window.wallpaperRequestRandomFileForProperty(propertyName, cb)`.
    RequestRandomFile {
        /// Internal request ID to match the JS callback.
        id: u64,
        /// Directory property key from `project.json`.
        property_name: String,
    },
}

/// Configuration for creating a `WebWallpaperView`.
#[derive(Debug, Clone)]
pub struct WebWallpaperConfig {
    /// Root folder of the web wallpaper on disk.
    pub root_dir: PathBuf,
    /// Relative entry HTML path (e.g. `"index.html"`).
    pub entry_file: String,
    /// Initial physical viewport width.
    pub width: u32,
    /// Initial physical viewport height.
    pub height: u32,
    /// Target FPS reported via `applyGeneralProperties({ fps })`.
    pub target_fps: u32,
    /// UI language reported via `applyGeneralProperties({ language })`.
    pub language: String,
    /// Optional parsed `project.json` for initial `applyUserProperties`.
    pub project: Option<WallpaperProject>,
    /// Enable WebView DevTools (default `false` for lower memory/overhead).
    pub devtools: bool,
    /// Mute web wallpaper audio playback.
    pub muted: bool,
    /// Quality render resolution scale percentage (`50..=100`, default `100`).
    pub render_scale_percent: u8,
    /// Prefer high-performance discrete GPU for WebGL instead of integrated `low-power` GPU.
    pub high_perf_gpu: bool,
    /// Monitor DPI scale factor (`dpi_x / 96.0`, e.g. `1.0`, `1.25`, `1.5`, `2.0`).
    pub dpi_scale: f32,
    /// Optional CSS `filter` string for per-wallpaper color/tone adjustments.
    pub css_filter: Option<String>,
    /// Optional CSS `transform` string for per-wallpaper horizontal/vertical flip.
    pub css_transform: Option<String>,
    /// Optional monitor connector name (used by the Linux `gtk-layer-shell` backend).
    pub monitor_name: Option<String>,
}

/// Parses a JSON IPC payload emitted by `shim.rs`'s `window.ipc.postMessage(...)`.
#[must_use]
pub(crate) fn parse_ipc_message(raw: &str) -> Option<WebIpcMessage> {
    let val: Value = serde_json::from_str(raw).ok()?;
    let msg_type = val.get("type")?.as_str()?;
    match msg_type {
        "domReady" => Some(WebIpcMessage::DomReady),
        "crossOriginIframe" => Some(WebIpcMessage::CrossOriginIframe),
        "listenerRegistered" => {
            let kind = val.get("kind")?.as_str()?.to_string();
            Some(WebIpcMessage::ListenerRegistered { kind })
        }
        "requestRandomFile" => {
            let id = val.get("id")?.as_u64()?;
            let property_name = val.get("propertyName")?.as_str()?.to_string();
            Some(WebIpcMessage::RequestRandomFile { id, property_name })
        }
        _ => None,
    }
}

/// Resolves either a WE web wallpaper folder (with `project.json`) or a direct `.html` file
/// into `(root_dir, relative_entry, optional_project)`.
pub fn resolve_web_wallpaper_input(
    input: &Path,
) -> Result<(PathBuf, String, Option<WallpaperProject>)> {
    if input.is_dir() {
        let proj_path = input.join("project.json");
        if proj_path.is_file() {
            let project = WallpaperProject::load_from_dir(input)
                .map_err(|e| WebError::WebView(e.to_string()))?;
            let entry_abs = project
                .resolve_entry_path(input)
                .map_err(|e| WebError::WebView(e.to_string()))?;
            if !entry_abs.is_file() {
                return Err(WebError::EntryNotFound(entry_abs));
            }
            return Ok((input.to_path_buf(), project.file.clone(), Some(project)));
        }
        let default_index = input.join("index.html");
        if default_index.is_file() {
            return Ok((input.to_path_buf(), "index.html".to_string(), None));
        }
        return Err(WebError::EntryNotFound(default_index));
    }

    if input.is_file() {
        let root = input
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        let file_name = input
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("index.html")
            .to_string();
        return Ok((root, file_name, None));
    }

    Err(WebError::EntryNotFound(input.to_path_buf()))
}
