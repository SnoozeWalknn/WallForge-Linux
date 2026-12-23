//! Linux Wayland Web wallpaper host backed by GTK3 + `gtk-layer-shell` + WebKit2GTK (`4.1`).
//!
//! Creates a borderless GTK top-level window placed on `zwlr_layer_shell_v1`'s `Background`
//! layer (anchored to all four edges, `exclusive_zone(-1)`, no keyboard interactivity, empty
//! input region) and renders Wallpaper Engine HTML/CSS/JS wallpapers through a custom
//! `frame://localhost/...` URI scheme with `shim.rs` injected at document start.

mod layer_shell;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use gtk::cairo;
use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use raw_window_handle::HasWindowHandle;
use serde_json::Value;
use webkit2gtk::{
    HardwareAccelerationPolicy, SecurityManagerExt, SettingsExt, URISchemeRequestExt,
    UserContentInjectedFrames, UserContentManager, UserContentManagerExt, UserScript,
    UserScriptInjectionTime, WebContext, WebContextExt, WebView, WebViewExt,
};

use crate::common::{WebIpcMessage, WebWallpaperConfig, parse_ipc_message};
use crate::error::{Result, WebError};
use crate::protocol::{
    LocalAssetError, WALLPAPER_PROTOCOL_SCHEME, build_entry_url, load_local_asset,
};
use crate::shim::{
    MediaPlaybackState, MediaPropertiesEvent, MediaThumbnailEvent, MediaTimelineEvent,
    build_apply_general_properties_js, build_apply_user_properties_js, build_audio_dispatch_js,
    build_directory_files_js, build_media_properties_js, build_media_thumbnail_js,
    build_preload_shim_js_with_options, build_resolve_random_file_js, build_set_paused_js,
    project_properties_to_js_map,
};

const WEBKIT_IPC_CHANNEL: &str = "frameIpc";

/// Hosted GTK3 + `gtk-layer-shell` + WebKit2GTK view rendering a Wallpaper Engine HTML/JS
/// wallpaper behind the Wayland desktop.
pub struct WebWallpaperView {
    window: gtk::Window,
    webview: WebView,
    dpi_scale: f32,
    paused: bool,
    muted: bool,
    wants_audio: bool,
    wants_media: bool,
    needs_media_resync: bool,
    dom_ready: Arc<AtomicBool>,
    ipc_inbox: Arc<Mutex<Vec<WebIpcMessage>>>,
    directory_bindings: BTreeMap<String, PathBuf>,
    random_counter: usize,
}

impl WebWallpaperView {
    /// Creates a `gtk-layer-shell` background window and loads the wallpaper inside WebKit2GTK.
    pub fn build_for_window<W: HasWindowHandle>(
        _parent_window: &W,
        config: WebWallpaperConfig,
    ) -> Result<Self> {
        let entry_disk = config.root_dir.join(&config.entry_file);
        if !entry_disk.is_file() {
            return Err(WebError::EntryNotFound(entry_disk));
        }

        if !gtk::is_initialized() {
            gtk::init().map_err(|e| WebError::WebView(format!("gtk::init failed: {e}")))?;
        }

        let initial_user_props = config
            .project
            .as_ref()
            .map(project_properties_to_js_map)
            .unwrap_or_default();
        let initial_user_json = serde_json::to_string(&Value::Object(initial_user_props))
            .map_err(|e| WebError::Serialization(e.to_string()))?;
        let initial_general_json = serde_json::to_string(&serde_json::json!({
            "fps": config.target_fps,
            "language": config.language,
            "__frameMuted": config.muted,
        }))
        .map_err(|e| WebError::Serialization(e.to_string()))?;

        let render_scale = f32::from(config.render_scale_percent.clamp(50, 100)) / 100.0;
        let shim_js = build_preload_shim_js_with_options(
            &initial_user_json,
            &initial_general_json,
            render_scale,
            !config.high_perf_gpu,
        );
        let ipc_bridge_js = format!(
            "window.ipc = {{ postMessage: function(m) {{ try {{ window.webkit.messageHandlers.{WEBKIT_IPC_CHANNEL}.postMessage(String(m)); }} catch (_) {{}} }} }};\n"
        );
        let style_js = build_css_override_js(
            config.css_filter.as_deref(),
            config.css_transform.as_deref(),
        );
        let preload_js = format!("{ipc_bridge_js}{shim_js}{style_js}");

        let window = gtk::Window::new(gtk::WindowType::Toplevel);
        window.set_decorated(false);
        window.set_app_paintable(true);

        let target_mon = config
            .monitor_name
            .as_deref()
            .and_then(find_gdk_monitor);
        layer_shell::configure_background_window(
            &window,
            "frame-rust-web",
            target_mon.as_ref(),
        )?;

        // Empty input region so pointer events pass through to the desktop / icons.
        window.connect_realize(|win| {
            let empty = cairo::Region::create();
            win.input_shape_combine_region(Some(&empty));
        });

        let web_context = WebContext::new();
        if let Some(sec) = web_context.security_manager() {
            sec.register_uri_scheme_as_secure(WALLPAPER_PROTOCOL_SCHEME);
            sec.register_uri_scheme_as_cors_enabled(WALLPAPER_PROTOCOL_SCHEME);
            sec.register_uri_scheme_as_local(WALLPAPER_PROTOCOL_SCHEME);
        }

        let root_for_scheme = config.root_dir.clone();
        web_context.register_uri_scheme(WALLPAPER_PROTOCOL_SCHEME, move |req| {
            let uri = req.uri().map(|u| u.to_string()).unwrap_or_default();
            let raw_path = extract_uri_path(&uri);
            match load_local_asset(&root_for_scheme, raw_path) {
                Ok((bytes, mime)) => {
                    let len = bytes.len() as i64;
                    let gbytes = glib::Bytes::from_owned(bytes);
                    let stream = gio::MemoryInputStream::from_bytes(&gbytes);
                    req.finish(&stream, len, Some(mime));
                }
                Err(LocalAssetError::Forbidden) => {
                    let err = glib::Error::new(gio::IOErrorEnum::PermissionDenied, "Forbidden path");
                    req.finish_error(&mut err.clone());
                }
                Err(LocalAssetError::NotFound) => {
                    let err = glib::Error::new(gio::IOErrorEnum::NotFound, "Not found");
                    req.finish_error(&mut err.clone());
                }
            }
        });

        let ucm = UserContentManager::new();
        let dom_ready = Arc::new(AtomicBool::new(false));
        let ipc_inbox = Arc::new(Mutex::new(Vec::new()));

        let dom_ready_cb = Arc::clone(&dom_ready);
        let inbox_cb = Arc::clone(&ipc_inbox);
        ucm.connect_script_message_received(Some(WEBKIT_IPC_CHANNEL), move |_ucm, js_result| {
            if let Some(js_val) = js_result.js_value() {
                let raw = js_val.to_string();
                if let Some(msg) = parse_ipc_message(&raw) {
                    if matches!(msg, WebIpcMessage::DomReady) {
                        dom_ready_cb.store(true, Ordering::Release);
                    }
                    if let Ok(mut guard) = inbox_cb.lock() {
                        guard.push(msg);
                    }
                }
            }
        });
        let registered = ucm.register_script_message_handler(WEBKIT_IPC_CHANNEL);
        if !registered {
            return Err(WebError::WebView(
                "failed to register WebKit2GTK script message handler".into(),
            ));
        }

        let user_script = UserScript::new(
            &preload_js,
            UserContentInjectedFrames::AllFrames,
            UserScriptInjectionTime::Start,
            &[],
            &[],
        );
        ucm.add_script(&user_script);

        let settings = webkit2gtk::Settings::new();
        settings.set_enable_javascript(true);
        settings.set_enable_webgl(true);
        settings.set_enable_webaudio(true);
        settings.set_enable_media_stream(false);
        settings.set_enable_developer_extras(config.devtools);
        settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Always);
        settings.set_media_playback_requires_user_gesture(false);

        let webview = WebView::builder()
            .web_context(&web_context)
            .user_content_manager(&ucm)
            .settings(&settings)
            .build();
        webview.set_is_muted(config.muted);

        let entry_url = build_entry_url(&config.entry_file);
        webview.load_uri(&entry_url);

        window.add(&webview);
        window.show_all();
        pump_gtk_events();

        Ok(Self {
            window,
            webview,
            dpi_scale: config.dpi_scale.max(0.5),
            paused: false,
            muted: config.muted,
            wants_audio: false,
            wants_media: false,
            needs_media_resync: false,
            dom_ready,
            ipc_inbox,
            directory_bindings: BTreeMap::new(),
            random_counter: 0,
        })
    }

    /// Resizes the layer-shell view (GTK layer-shell anchored to all 4 edges tracks output size).
    pub fn resize(&self, _width: u32, _height: u32) -> Result<()> {
        pump_gtk_events();
        Ok(())
    }

    /// Updates the stored monitor DPI scale factor.
    pub fn set_dpi_scale(&mut self, dpi_scale: f32) {
        self.dpi_scale = dpi_scale.max(0.5);
    }

    /// Returns whether the wallpaper is currently paused.
    #[must_use]
    pub const fn is_paused(&self) -> bool {
        self.paused
    }

    /// Pauses or resumes the wallpaper via `shim.rs`'s `setPaused` hook and mutes WebKit audio
    /// while paused.
    pub fn set_paused(&mut self, paused: bool) -> Result<()> {
        if self.paused == paused {
            return Ok(());
        }
        self.paused = paused;
        self.webview.set_is_muted(self.muted || paused);
        self.eval_js(&build_set_paused_js(paused))
    }

    /// Returns `true` once the page's preload shim has signaled `domReady`.
    #[must_use]
    pub fn is_dom_ready(&self) -> bool {
        pump_gtk_events();
        self.dom_ready.load(Ordering::Acquire)
    }

    /// Returns `true` if the wallpaper registered an audio spectrum listener.
    #[must_use]
    pub const fn wants_audio(&self) -> bool {
        self.wants_audio
    }

    /// Returns `true` if the wallpaper registered a media metadata listener.
    #[must_use]
    pub const fn wants_media(&self) -> bool {
        self.wants_media
    }

    /// Takes and clears the pending media-resync flag.
    pub fn take_media_resync_needed(&mut self) -> bool {
        std::mem::take(&mut self.needs_media_resync)
    }

    /// Updates WebKit2GTK audio mute state.
    pub fn set_muted(&mut self, muted: bool) {
        if self.muted == muted {
            return;
        }
        self.muted = muted;
        self.webview.set_is_muted(self.muted || self.paused);
    }

    /// Associates a Wallpaper Engine `directory` property name with a local folder on disk.
    pub fn bind_directory_property(&mut self, property_name: impl Into<String>, dir: PathBuf) {
        self.directory_bindings.insert(property_name.into(), dir);
    }

    /// Pumps GTK/WebKit events, drains queued IPC messages, and responds to random-file requests.
    pub fn pump_ipc(&mut self) -> Vec<WebIpcMessage> {
        pump_gtk_events();
        let drained = match self.ipc_inbox.lock() {
            Ok(mut guard) => std::mem::take(&mut *guard),
            Err(_) => Vec::new(),
        };
        for msg in &drained {
            match msg {
                WebIpcMessage::ListenerRegistered { kind } => {
                    if kind == "audio" {
                        self.wants_audio = true;
                    } else if kind == "media" {
                        self.wants_media = true;
                        self.needs_media_resync = true;
                    }
                }
                WebIpcMessage::RequestRandomFile { id, property_name } => {
                    let chosen = self.pick_random_file(property_name).unwrap_or_default();
                    if let Ok(js) = build_resolve_random_file_js(*id, property_name, &chosen) {
                        let _ = self.eval_js(&js);
                    }
                }
                WebIpcMessage::DomReady | WebIpcMessage::CrossOriginIframe => {}
            }
        }
        drained
    }

    /// Pushes updated user properties into `window.wallpaperPropertyListener.applyUserProperties`.
    pub fn apply_user_properties(&self, props: &BTreeMap<String, Value>) -> Result<()> {
        let js = build_apply_user_properties_js(props)?;
        self.eval_js(&js)
    }

    /// Pushes general properties (`fps`, `language`) into `applyGeneralProperties`.
    pub fn apply_general_properties(&self, fps: u32, language: &str) -> Result<()> {
        let js = build_apply_general_properties_js(fps, language)?;
        self.eval_js(&js)
    }

    /// Pushes a 128-band audio spectrum frame into registered audio listeners.
    pub fn push_audio_spectrum(&self, samples: &[f32; 128]) -> Result<()> {
        self.eval_js(&build_audio_dispatch_js(samples))
    }

    /// Pushes media integration enabled/disabled status.
    pub fn push_media_status(&self, enabled: bool) -> Result<()> {
        self.eval_js(&format!(
            "window.__frameBridge && window.__frameBridge.dispatchMediaStatus({});",
            if enabled { "true" } else { "false" }
        ))
    }

    /// Pushes current track metadata.
    pub fn push_media_properties(&self, ev: &MediaPropertiesEvent) -> Result<()> {
        let js = build_media_properties_js(ev)?;
        self.eval_js(&js)
    }

    /// Pushes media playback state (`Stopped` / `Playing` / `Paused`).
    pub fn push_media_playback(&self, state: MediaPlaybackState) -> Result<()> {
        self.eval_js(&format!(
            "window.__frameBridge && window.__frameBridge.dispatchMediaPlayback({});",
            state as u8
        ))
    }

    /// Pushes media timeline position and duration.
    pub fn push_media_timeline(&self, ev: MediaTimelineEvent) -> Result<()> {
        self.eval_js(&format!(
            "window.__frameBridge && window.__frameBridge.dispatchMediaTimeline({:.3}, {:.3});",
            ev.position, ev.duration
        ))
    }

    /// Pushes media thumbnail and accent colors.
    pub fn push_media_thumbnail(&self, ev: &MediaThumbnailEvent) -> Result<()> {
        let js = build_media_thumbnail_js(ev)?;
        self.eval_js(&js)
    }

    /// Notifies a directory property listener about added/removed files.
    pub fn notify_directory_files(
        &self,
        property_name: &str,
        files: &[String],
        added: bool,
    ) -> Result<()> {
        let js = build_directory_files_js(property_name, files, added)?;
        self.eval_js(&js)
    }

    /// Forwards a synthetic pointer move into the page's JS shim.
    pub fn forward_mouse_move(&self, local_x: i32, local_y: i32) -> Result<()> {
        self.forward_mouse_move_with_buttons(local_x, local_y, 0)
    }

    /// Forwards a synthetic pointer move with button mask into the page's JS shim.
    pub fn forward_mouse_move_with_buttons(
        &self,
        local_x: i32,
        local_y: i32,
        buttons: u8,
    ) -> Result<()> {
        let css_x = (local_x as f32 / self.dpi_scale).round() as i32;
        let css_y = (local_y as f32 / self.dpi_scale).round() as i32;
        self.eval_js(&format!(
            "window.__frameBridge && window.__frameBridge.dispatchMouseMove && window.__frameBridge.dispatchMouseMove({css_x}, {css_y}, {buttons});"
        ))
    }

    /// Forwards a synthetic left mouse button press/release into the page's JS shim.
    pub fn forward_mouse_button(&self, local_x: i32, local_y: i32, is_down: bool) -> Result<()> {
        let css_x = (local_x as f32 / self.dpi_scale).round() as i32;
        let css_y = (local_y as f32 / self.dpi_scale).round() as i32;
        self.eval_js(&format!(
            "window.__frameBridge && window.__frameBridge.dispatchMouseButton && window.__frameBridge.dispatchMouseButton({css_x}, {css_y}, {});",
            if is_down { "true" } else { "false" }
        ))
    }

    /// Pushes a read-only `window.frameTelemetry` object into the Web wallpaper.
    pub fn push_telemetry_js(&self, js: &str) -> Result<()> {
        self.eval_js(js)
    }

    fn eval_js(&self, script: &str) -> Result<()> {
        self.webview
            .evaluate_javascript(script, None, None, gio::Cancellable::NONE, |_| {});
        Ok(())
    }

    fn pick_random_file(&mut self, property_name: &str) -> Option<String> {
        let dir = self.directory_bindings.get(property_name)?;
        let mut files: Vec<String> = std::fs::read_dir(dir)
            .ok()?
            .flatten()
            .filter(|e| e.path().is_file())
            .map(|e| e.path().to_string_lossy().into_owned())
            .collect();
        if files.is_empty() {
            return None;
        }
        files.sort();
        let idx = self.random_counter % files.len();
        self.random_counter = self.random_counter.wrapping_add(1);
        Some(files.swap_remove(idx))
    }
}

impl Drop for WebWallpaperView {
    fn drop(&mut self) {
        self.webview.stop_loading();
        self.window.close();
        pump_gtk_events();
    }
}

fn pump_gtk_events() {
    while gtk::events_pending() {
        gtk::main_iteration_do(false);
    }
}

fn extract_uri_path(uri: &str) -> &str {
    let prefix = format!("{WALLPAPER_PROTOCOL_SCHEME}://localhost");
    if let Some(rest) = uri.strip_prefix(&prefix) {
        rest
    } else if let Some(idx) = uri.find("://") {
        let after = &uri[idx + 3..];
        after.find('/').map(|p| &after[p..]).unwrap_or("/")
    } else {
        uri
    }
}

fn find_gdk_monitor(connector_name: &str) -> Option<gdk::Monitor> {
    let display = gdk::Display::default()?;
    let n = display.n_monitors();
    for i in 0..n {
        if let Some(mon) = display.monitor(i) {
            if mon
                .model()
                .is_some_and(|m| m.as_str().eq_ignore_ascii_case(connector_name))
            {
                return Some(mon);
            }
        }
    }
    // Fallback to primary monitor when GDK3 exposes EDID model instead of connector name.
    display.primary_monitor().or_else(|| display.monitor(0))
}

fn build_css_override_js(css_filter: Option<&str>, css_transform: Option<&str>) -> String {
    if css_filter.is_none() && css_transform.is_none() {
        return String::new();
    }
    let filter_json = serde_json::to_string(&css_filter.unwrap_or("")).unwrap_or_default();
    let transform_json = serde_json::to_string(&css_transform.unwrap_or("")).unwrap_or_default();
    format!(
        "\nwindow.addEventListener('DOMContentLoaded', function() {{ \
         var r = document.documentElement; if (!r) return; \
         var f = {filter_json}; if (f) r.style.filter = f; \
         var t = {transform_json}; if (t) r.style.transform = t; \
         }});\n"
    )
}

#[cfg(test)]
mod tests {
    use super::extract_uri_path;

    #[test]
    fn extracts_path_from_frame_uri() {
        assert_eq!(extract_uri_path("frame://localhost/index.html"), "/index.html");
        assert_eq!(
            extract_uri_path("frame://localhost/assets/bg%201.png?v=2"),
            "/assets/bg%201.png?v=2"
        );
    }
}
