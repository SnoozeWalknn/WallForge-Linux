//! Native Linux desktop manager (`frame-ui`) built on GTK3 + WebKit2GTK + KDE `ksni` tray
//! + on-demand Steamworks `ISteamUGC` helper subprocess (`--steam-bridge`).

pub mod autostart;
pub mod instance;
pub mod palette;
pub mod playlists;
pub mod props_store;
pub mod steam_ugc;
pub mod supervisor;
pub mod system_hooks;
mod ui_html;
pub mod workshop;

use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, UNIX_EPOCH};

use frame_desktop_host::{MonitorInfo, SystemTrayIcon, TrayCommand, enumerate_monitors};
use frame_scene::{
    AppSettings, LinuxSettings, WallpaperLibraryEntry, auto_detect_wallpaper_engine_paths,
    scan_wallpaper_library,
};
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};
use webkit2gtk::{
    HardwareAccelerationPolicy, SecurityManagerExt, SettingsExt, URISchemeRequestExt,
    UserContentManager, UserContentManagerExt, WebContext, WebContextExt, WebInspectorExt, WebView,
    WebViewExt,
};

pub use supervisor::{SupervisorStatus, WallpaperSupervisor};

use crate::linux::playlists::PlaylistStore;
use crate::linux::props_store::WallpaperPropsStore;
use crate::linux::steam_ugc::{
    BridgeEvent, BridgeRequest, SteamBridgeClient, cache_thumb_async, workshop_thumb_cache_dir,
};
use crate::linux::workshop::open_in_steam;

const UI_SCHEME: &str = "frameui";
const UI_IPC_CHANNEL: &str = "frameUiIpc";

/// Startup configuration for [`UiApp`] (mirrors Windows `app::UiAppConfig`).
#[derive(Debug, Clone)]
pub struct UiAppConfig {
    /// Start hidden in the KDE system tray without showing the manager window yet.
    pub start_minimized: bool,
    /// Enable WebKit2GTK DevTools (`Inspect Element`).
    pub devtools: bool,
    /// Auto-resume the saved wallpaper from `~/.config/frame-rust/settings.json` on startup.
    pub auto_resume: bool,
    /// Optional time limit in seconds (useful for automated smoke tests).
    pub max_seconds: Option<u64>,
    /// Override path for `settings.json`.
    pub config_path: Option<PathBuf>,
}

impl Default for UiAppConfig {
    fn default() -> Self {
        Self {
            start_minimized: false,
            devtools: false,
            auto_resume: true,
            max_seconds: None,
            config_path: None,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "camelCase")]
enum UiIpcCommand {
    Ready,
    Refresh,
    Apply {
        path: String,
        monitor: Option<String>,
    },
    Stop,
    #[serde(rename_all = "camelCase")]
    SetPlayback {
        path: String,
        volume: u8,
        playback_rate: f32,
        alignment: String,
        fps_override: Option<u32>,
    },
    SetProperty {
        path: String,
        key: String,
        value: Value,
    },
    ResetProperties {
        path: String,
    },
    OpenFolder {
        path: String,
    },
    #[serde(rename_all = "camelCase")]
    UnsubscribeOrDelete {
        path: String,
        id: String,
        is_workshop: bool,
    },
    OpenLocalFile,
    #[serde(rename_all = "camelCase")]
    SaveSettings {
        language: String,
        quality_preset: String,
        target_fps: u32,
        render_scale_percent: u8,
        bloom_enabled: bool,
        shadow_quality: String,
        reflections_enabled: bool,
        ssao_enabled: bool,
        pause_on_maximized: bool,
        pause_on_fullscreen: bool,
        pause_free_memory: bool,
        mute_on_other_audio: bool,
        high_perf_gpu: bool,
        autostart: bool,
        start_minimized: bool,
        we_assets_override: String,
        muted: bool,
        linux: Box<LinuxSettings>,
    },
    OpenDevtools,
    ResetAllSettings,
    OpenConfigDir,
    OpenLogFile,
    PlaylistAdd {
        path: String,
    },
    PlaylistRemove {
        path: String,
    },
    #[serde(rename_all = "camelCase")]
    PlaylistConfigure {
        interval_mins: u32,
        order: String,
        change_on_login: bool,
    },
    PlaylistSaveNamed {
        name: String,
    },
    PlaylistLoadNamed {
        name: String,
    },
    NextWallpaper,
    #[serde(rename_all = "camelCase")]
    OkAndHide {
        selected_path: Option<String>,
        monitor: Option<String>,
    },
    HideToTray,
    // Pass 2: Native ISteamUGC bridge commands
    #[serde(rename_all = "camelCase")]
    SteamQuery {
        req_id: String,
        query_type: String,
        #[serde(default)]
        trend_days: u32,
        #[serde(default)]
        search: String,
        #[serde(default)]
        required_tags: Vec<String>,
        #[serde(default = "default_page")]
        page: u32,
    },
    #[serde(rename_all = "camelCase")]
    SteamSubscribe {
        id: String,
        #[serde(default)]
        auto_apply: bool,
        monitor: Option<String>,
    },
    SteamUnsubscribe {
        id: String,
    },
    #[serde(rename_all = "camelCase")]
    SteamVote {
        id: String,
        vote_up: bool,
    },
    SteamFavorite {
        id: String,
    },
}

fn default_page() -> u32 {
    1
}

type SysProbeResult = (String, String, bool, Vec<(String, String)>);

struct UiWindow {
    window: gtk::Window,
    webview: WebView,
}

/// Linux `frame-ui` desktop application controller.
pub struct UiApp {
    config: UiAppConfig,
    config_path: PathBuf,
    playlist_path: PathBuf,
    props_path: PathBuf,
    settings: AppSettings,
    playlist: PlaylistStore,
    props_store: WallpaperPropsStore,
    last_playlist_cycle: Instant,
    workshop_dir: Option<PathBuf>,
    steam_detected: bool,
    steam_connected: bool,
    steam_path_label: String,
    steam_bridge: Option<SteamBridgeClient>,
    auto_apply_downloads: HashSet<(String, Option<String>)>,
    control_rx: Option<std::sync::mpsc::Receiver<String>>,
    sys_probe_rx: Option<std::sync::mpsc::Receiver<SysProbeResult>>,
    last_system_poll: Instant,
    was_asleep: bool,
    wake_resume_at: Option<Instant>,
    gpu_name: String,
    compositor_name: String,
    openrgb_installed: bool,
    last_workshop_sig: u64,
    last_workshop_poll: Instant,
    library: Vec<WallpaperLibraryEntry>,
    library_sizes: Vec<u64>,
    audio_sources: Vec<(String, String)>,
    monitors: Vec<MonitorInfo>,
    supervisor: WallpaperSupervisor,
    daemon_backed: bool,
    tray: Option<SystemTrayIcon>,
    ui: Option<UiWindow>,
    preview_paths: Arc<Mutex<Vec<Option<PathBuf>>>>,
    ipc_queue: Rc<RefCell<VecDeque<UiIpcCommand>>>,
    window_hidden_event: Rc<RefCell<bool>>,
    quit_requested: Rc<RefCell<bool>>,
    _single_instance: Option<instance::SingleInstanceGuard>,
}

impl UiApp {
    /// Initializes GTK3, KDE StatusNotifierItem tray, settings, playlist, props, and library scan.
    pub fn start(config: UiAppConfig) -> Result<Self, String> {
        if !gtk::is_initialized() {
            gtk::init().map_err(|e| format!("gtk::init failed: {e}"))?;
        }

        let config_path = config
            .config_path
            .clone()
            .unwrap_or_else(AppSettings::default_path);
        let playlist_path = PlaylistStore::default_path();
        let props_path = WallpaperPropsStore::default_path();
        let settings = AppSettings::load_or_default(&config_path).unwrap_or_default();
        let playlist = PlaylistStore::load(&playlist_path);
        let props_store = WallpaperPropsStore::load(&props_path);

        let scan = scan_wallpaper_library(
            &settings.extra_library_dirs,
            settings.we_assets_override.as_deref(),
        );
        let (sys_tx, sys_rx) = std::sync::mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("wallforge-sys-probe".into())
            .spawn(move || {
                let (gpu, comp, rgb) = system_hooks::system_about_info();
                let sources = system_hooks::list_audio_sources();
                let _ = sys_tx.send((gpu, comp, rgb, sources));
            });

        let library = scan.entries;
        let library_sizes = compute_cached_library_sizes(&library);
        let audio_sources = vec![(
            "@DEFAULT_MONITOR@".to_string(),
            "Default Output Monitor (Auto)".to_string(),
        )];
        let monitors = enumerate_monitors().unwrap_or_default();

        let detected_we = auto_detect_wallpaper_engine_paths();
        let steam_detected = detected_we.is_some();
        let steam_path_label = detected_we
            .as_ref()
            .map(|p| p.library_root.to_string_lossy().into_owned())
            .unwrap_or_default();
        let workshop_dir = detected_we.map(|p| p.workshop_dir);
        let last_workshop_sig = workshop_dir
            .as_deref()
            .map(dir_entry_signature)
            .unwrap_or(0);

        let preview_paths: Arc<Mutex<Vec<Option<PathBuf>>>> = Arc::new(Mutex::new(
            library.iter().map(|e| e.preview_path.clone()).collect(),
        ));
        warm_local_thumb_cache(library.iter().filter_map(|e| e.preview_path.clone()).collect());

        let daemon_backed = std::env::args().any(|a| a == "--daemon-client")
            || system_hooks::is_daemon_running();

        let tray = if daemon_backed {
            None
        } else {
            match SystemTrayIcon::new_with_ui("WallForge") {
                Ok(t) => Some(t),
                Err(err) => {
                    tracing::warn!(error = %err, "KDE system tray unavailable; running window-only");
                    None
                }
            }
        };

        let ipc_queue: Rc<RefCell<VecDeque<UiIpcCommand>>> = Rc::new(RefCell::new(VecDeque::new()));
        let quit_requested = Rc::new(RefCell::new(false));
        let window_hidden_event = Rc::new(RefCell::new(false));
        let show_initially = daemon_backed || (!config.start_minimized && !props_store.start_minimized);

        let gpu_name = "Vulkan GPU".to_string();
        let compositor_name = std::env::var("XDG_CURRENT_DESKTOP")
            .unwrap_or_else(|_| "Wayland".to_string())
            + " ("
            + &std::env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| "wayland".to_string())
            + ")";
        let openrgb_installed = false;
        let control_rx = if daemon_backed {
            None
        } else {
            system_hooks::start_control_socket()
        };

        let mut app = Self {
            config,
            config_path,
            playlist_path,
            props_path,
            settings,
            playlist,
            props_store,
            last_playlist_cycle: Instant::now(),
            workshop_dir,
            steam_detected,
            steam_connected: false,
            steam_path_label,
            steam_bridge: None,
            auto_apply_downloads: HashSet::new(),
            control_rx,
            sys_probe_rx: Some(sys_rx),
            last_system_poll: Instant::now(),
            was_asleep: false,
            wake_resume_at: None,
            gpu_name,
            compositor_name,
            openrgb_installed,
            last_workshop_sig,
            last_workshop_poll: Instant::now(),
            library,
            library_sizes,
            audio_sources,
            monitors,
            supervisor: WallpaperSupervisor::new(),
            daemon_backed,
            tray,
            ui: None,
            preview_paths,
            ipc_queue,
            window_hidden_event,
            quit_requested,
            _single_instance: None,
        };

        if show_initially {
            app.show_window();
        }
        if !app.daemon_backed && app.config.auto_resume {
            if app.playlist.change_on_login && !app.playlist.items.is_empty() {
                app.advance_playlist();
            } else {
                app.resume_saved_wallpaper();
            }
        }
        app.sync_tray_status();

        Ok(app)
    }

    /// Attaches the single-instance lockfile guard for the lifetime of the app.
    #[must_use]
    pub fn with_single_instance(mut self, guard: instance::SingleInstanceGuard) -> Self {
        self._single_instance = Some(guard);
        self
    }

    /// Runs the main GTK3 + KDE tray + Steamworks bridge event loop.
    pub fn run(mut self) -> Result<(), String> {
        let start = Instant::now();
        while !*self.quit_requested.borrow() {
            if let Some(secs) = self.config.max_seconds
                && start.elapsed() >= Duration::from_secs(secs)
            {
                break;
            }
            while gtk::events_pending() {
                gtk::main_iteration_do(false);
            }
            if *self.window_hidden_event.borrow() {
                *self.window_hidden_event.borrow_mut() = false;
                self.destroy_window_to_tray();
            }
            if let Some(ref rx) = self.sys_probe_rx
                && let Ok((gpu, comp, rgb, sources)) = rx.try_recv()
            {
                self.gpu_name = gpu;
                self.compositor_name = comp;
                self.openrgb_installed = rgb;
                self.audio_sources = sources;
                self.sys_probe_rx = None;
                self.push_state_to_ui();
            }
            self.drain_ipc_commands();
            self.drain_steam_bridge_events();
            self.drain_tray_commands();
            self.drain_control_socket();
            self.tick_playlist_and_watcher();
            std::thread::sleep(Duration::from_millis(if self.ui.is_some() { 16 } else { 50 }));
        }

        self.stop_steam_bridge();
        // Leave the active wallpaper worker running when quitting the UI;
        // users can stop the wallpaper explicitly with the Stop button.
        self.destroy_window_to_tray();
        while gtk::events_pending() {
            gtk::main_iteration_do(false);
        }
        Ok(())
    }

    fn build_ui_window(&self) -> UiWindow {
        let web_context = WebContext::new();
        if let Some(sec) = web_context.security_manager() {
            sec.register_uri_scheme_as_secure(UI_SCHEME);
            sec.register_uri_scheme_as_cors_enabled(UI_SCHEME);
            sec.register_uri_scheme_as_local(UI_SCHEME);
        }

        let previews_for_scheme = Arc::clone(&self.preview_paths);
        let thumb_cache_dir = workshop_thumb_cache_dir();
        let local_thumb_dir = local_thumb_cache_dir();
        web_context.register_uri_scheme(UI_SCHEME, move |req| {
            let uri = req.uri().map(|u| u.to_string()).unwrap_or_default();
            let path = uri
                .strip_prefix("frameui://localhost")
                .unwrap_or("/")
                .split('?')
                .next()
                .unwrap_or("/");
            if path == "/" || path == "/index.html" {
                let bytes = ui_html::UI_HTML.as_bytes();
                let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_static(bytes));
                req.finish(&stream, bytes.len() as i64, Some("text/html; charset=utf-8"));
                return;
            }
            if let Some(idx_str) = path.strip_prefix("/preview/")
                && let Ok(idx) = idx_str.parse::<usize>()
            {
                let maybe_path = previews_for_scheme
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .get(idx)
                    .cloned()
                    .flatten();
                if let Some(img_path) = maybe_path {
                    let cached = local_thumb_path(&local_thumb_dir, &img_path);
                    if let Ok(bytes) = std::fs::read(&cached) {
                        let len = bytes.len() as i64;
                        let stream =
                            gio::MemoryInputStream::from_bytes(&glib::Bytes::from_owned(bytes));
                        req.finish(&stream, len, Some("image/jpeg"));
                        return;
                    }
                    if let Ok(bytes) = std::fs::read(&img_path) {
                        let mime = guess_image_mime(&img_path);
                        let len = bytes.len() as i64;
                        let stream =
                            gio::MemoryInputStream::from_bytes(&glib::Bytes::from_owned(bytes));
                        req.finish(&stream, len, Some(mime));
                        return;
                    }
                }
            }
            if let Some(id_str) = path.strip_prefix("/wthumb/")
                && id_str.chars().all(|c| c.is_ascii_digit())
                && !id_str.is_empty()
            {
                let cached = thumb_cache_dir.join(format!("{id_str}.img"));
                if let Ok(bytes) = std::fs::read(&cached) {
                    let len = bytes.len() as i64;
                    let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_owned(bytes));
                    req.finish(&stream, len, Some("image/jpeg"));
                    return;
                }
            }
            let err = glib::Error::new(gio::IOErrorEnum::NotFound, "Not found");
            req.finish_error(&mut err.clone());
        });

        let ucm = UserContentManager::new();
        let queue_cb = Rc::clone(&self.ipc_queue);
        ucm.connect_script_message_received(Some(UI_IPC_CHANNEL), move |_ucm, js_result| {
            if let Some(js_val) = js_result.js_value() {
                let raw = js_val.to_string();
                match serde_json::from_str::<UiIpcCommand>(&raw) {
                    Ok(cmd) => queue_cb.borrow_mut().push_back(cmd),
                    Err(err) => tracing::warn!(error = %err, raw = %raw, "ignored malformed UI IPC"),
                }
            }
        });
        ucm.register_script_message_handler(UI_IPC_CHANNEL);

        let web_settings = webkit2gtk::Settings::new();
        web_settings.set_enable_javascript(true);
        web_settings.set_enable_developer_extras(true);
        web_settings.set_hardware_acceleration_policy(if self.settings.linux.ui_hw_accel {
            HardwareAccelerationPolicy::Always
        } else {
            HardwareAccelerationPolicy::Never
        });

        let webview = WebView::builder()
            .web_context(&web_context)
            .user_content_manager(&ucm)
            .settings(&web_settings)
            .build();
        webview.load_uri("frameui://localhost/index.html");

        let window = gtk::Window::new(gtk::WindowType::Toplevel);
        window.set_title("WallForge");
        window.set_default_size(1240, 780);
        window.set_icon_name(Some("wallforge"));
        window.add(&webview);

        let daemon_backed = self.daemon_backed;
        let has_tray = self.tray.is_some();
        let quit_on_close = Rc::clone(&self.quit_requested);
        let hidden_on_close = Rc::clone(&self.window_hidden_event);
        // Always return `Propagation::Stop` so GTK never destroys `window` behind our back;
        // `destroy_window_to_tray()` performs the single explicit `hide()` + `destroy()`.
        window.connect_delete_event(move |_win, _| {
            if has_tray && !daemon_backed {
                *hidden_on_close.borrow_mut() = true;
            } else {
                *quit_on_close.borrow_mut() = true;
            }
            glib::Propagation::Stop
        });

        UiWindow { window, webview }
    }

    fn show_window(&mut self) {
        if self.settings.linux.plugin_steam_ugc {
            self.ensure_steam_bridge();
        }
        if self.ui.is_none() {
            let ui = self.build_ui_window();
            ui.window.show_all();
            ui.window.present();
            self.ui = Some(ui);
        } else if let Some(ref ui) = self.ui {
            ui.window.show_all();
            ui.window.present();
        }
    }

    fn destroy_window_to_tray(&mut self) {
        if let Some(ui) = self.ui.take() {
            ui.webview.stop_loading();
            ui.window.hide();
            // SAFETY: `self.ui` exclusively owns this top-level GTK3 window, and
            // `connect_delete_event` always returns `Propagation::Stop` so it has not
            // already been destroyed. Calling `destroy()` bypasses `delete-event` and
            // immediately tears down the Wayland surface and WebKitWebProcess.
            unsafe {
                ui.window.destroy();
            }
            drop(ui);
            while gtk::events_pending() {
                gtk::main_iteration_do(false);
            }
        }
        self.stop_steam_bridge();
    }

    fn eval_js(&self, js: &str) {
        if let Some(ref ui) = self.ui {
            ui.webview
                .evaluate_javascript(js, None, None, gio::Cancellable::NONE, |_| {});
        }
    }

    fn ensure_steam_bridge(&mut self) {
        if self.steam_bridge.is_some() {
            return;
        }
        match SteamBridgeClient::spawn() {
            Ok(client) => {
                self.steam_bridge = Some(client);
            }
            Err(err) => {
                tracing::warn!(error = %err, "failed to spawn steam bridge");
                self.steam_connected = false;
            }
        }
    }

    fn stop_steam_bridge(&mut self) {
        if let Some(mut bridge) = self.steam_bridge.take() {
            bridge.shutdown();
        }
        self.steam_connected = false;
    }

    fn hide_window_to_tray(&mut self) {
        if self.daemon_backed || self.tray.is_none() {
            *self.quit_requested.borrow_mut() = true;
            return;
        }
        self.destroy_window_to_tray();
    }

    fn resume_saved_wallpaper(&mut self) {
        let default_mon = self.settings.resolved_default_monitor().to_string();
        let saved = self
            .settings
            .assignment_for_monitor(&default_mon)
            .or_else(|| self.settings.monitors.values().next())
            .map(|a| a.wallpaper_path.clone());
        if let Some(path) = saved
            && path.exists()
        {
            let props = self.props_store.get(&path.to_string_lossy());
            if self.supervisor.adopt_running_detached(&path, props.clone()) {
                return;
            }
            let mon = (default_mon != "default").then_some(default_mon.as_str());
            if let Err(err) = self.supervisor.launch(&path, mon, &self.settings, &props) {
                tracing::warn!(error = %err, "failed to auto-resume saved wallpaper");
            }
        }
    }

    fn reload_library(&mut self) {
        let scan = scan_wallpaper_library(
            &self.settings.extra_library_dirs,
            self.settings.we_assets_override.as_deref(),
        );
        self.library = scan.entries;
        self.library_sizes = compute_cached_library_sizes(&self.library);
        self.audio_sources = system_hooks::list_audio_sources();
        *self
            .preview_paths
            .lock()
            .unwrap_or_else(PoisonError::into_inner) =
            self.library.iter().map(|e| e.preview_path.clone()).collect();
    }

    fn apply_wallpaper(&mut self, wp_path: PathBuf, monitor: Option<&str>) {
        let mon_key = monitor
            .filter(|m| !m.is_empty() && *m != "All Monitors")
            .unwrap_or("default")
            .to_string();
        self.settings
            .set_monitor_wallpaper(mon_key, wp_path.clone());
        let props = self.props_store.get(&wp_path.to_string_lossy());
        if !props.properties.is_empty() {
            self.settings
                .set_property_overrides_for_path(&wp_path, props.properties.clone());
        }
        if props.alignment.is_some() || props.playback_rate.is_some() {
            self.settings.set_display_override_for_path(
                &wp_path,
                props.alignment.as_deref().unwrap_or("fill"),
                props.playback_rate.unwrap_or(1.0),
            );
        }
        let _ = self.settings.save(&self.config_path);
        if self.daemon_backed {
            let payload = serde_json::json!({
                "cmd": "apply",
                "path": wp_path.to_string_lossy(),
                "monitor": monitor,
            });
            system_hooks::send_to_daemon(&payload.to_string());
        } else if let Err(err) = self
            .supervisor
            .launch(&wp_path, monitor, &self.settings, &props)
        {
            tracing::error!(error = %err, "failed to apply wallpaper");
        }
        // Apply KDE Plasma 6 desktop/lockscreen/palette hooks on a detached background thread so
        // clicking Apply never stalls GTK on image decoding, k-means quantization, or D-Bus I/O.
        if let Some(preview) = self
            .library
            .iter()
            .find(|e| e.dir == wp_path)
            .and_then(|e| e.preview_path.clone())
        {
            let override_desk = self.settings.linux.override_desktop_wallpaper;
            let override_lock = self.settings.linux.override_lockscreen_image;
            let kde_mode = self.settings.linux.kde_accent_color.clone();
            let sync_konsole = self.settings.linux.sync_konsole_colors;
            if override_desk || override_lock || kde_mode != "disabled" {
                let _ = std::thread::Builder::new()
                    .name("wallforge-kde-hooks".into())
                    .spawn(move || {
                        if override_desk {
                            system_hooks::apply_kde_desktop_wallpaper(&preview);
                        }
                        if override_lock {
                            system_hooks::apply_kde_lockscreen_image(&preview);
                        }
                        match kde_mode.as_str() {
                            "full_palette" => {
                                if let Some(pal) = palette::DynamicPalette::from_image_path(&preview)
                                {
                                    palette::apply_full_kde_palette(&pal, sync_konsole);
                                }
                            }
                            "disabled" => {}
                            _ => system_hooks::apply_kde_accent_from_image(&preview),
                        }
                    });
            }
        }
        self.last_playlist_cycle = Instant::now();
        self.sync_tray_status();
        self.push_state_to_ui();
    }

    fn advance_playlist(&mut self) {
        let current = self
            .supervisor
            .active_path()
            .map(|p| p.to_string_lossy().into_owned());
        let seed = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1);
        if let Some(next_path) = self.playlist.next_existing_after(current.as_deref(), seed) {
            self.apply_wallpaper(next_path, None);
        } else if !self.library.is_empty() {
            let next_idx = current
                .as_deref()
                .and_then(|c| {
                    self.library
                        .iter()
                        .position(|e| e.dir.to_string_lossy() == c)
                })
                .map(|i| (i + 1) % self.library.len())
                .unwrap_or(0);
            let next_path = self.library[next_idx].dir.clone();
            self.apply_wallpaper(next_path, None);
        }
    }

    fn tick_playlist_and_watcher(&mut self) {
        if self.playlist.interval_mins > 0
            && !self.playlist.items.is_empty()
            && !self.supervisor.is_paused()
            && self.last_playlist_cycle.elapsed()
                >= Duration::from_secs(u64::from(self.playlist.interval_mins) * 60)
        {
            self.advance_playlist();
        }

        if self.last_system_poll.elapsed() >= Duration::from_secs(1) {
            self.last_system_poll = Instant::now();
            self.supervisor.poll_health(&self.settings);

            // Display asleep ("Stop (free memory)") + safe start after hibernation delay.
            let asleep = self.settings.linux.on_display_asleep == "stop"
                && system_hooks::is_display_asleep();
            if asleep && !self.was_asleep {
                self.was_asleep = true;
                self.wake_resume_at = None;
                self.supervisor.suspend_for_sleep();
            } else if !asleep && self.was_asleep {
                self.was_asleep = false;
                if self.settings.linux.safe_start_after_hibernation {
                    self.wake_resume_at = Some(Instant::now() + Duration::from_secs(2));
                } else {
                    self.supervisor.resume_from_sleep(&self.settings);
                }
            }
            if let Some(at) = self.wake_resume_at
                && Instant::now() >= at
            {
                self.wake_resume_at = None;
                self.supervisor.resume_from_sleep(&self.settings);
            }

            // Evaluate `"running"` Linux application rules (e.g. `gamescope`, `steam_app_*`).
            if !self.settings.linux.linux_app_rules.is_empty() && !self.was_asleep {
                let procs = system_hooks::list_running_process_names();
                match system_hooks::evaluate_running_app_rule(
                    &self.settings.linux.linux_app_rules,
                    &procs,
                )
                .as_deref()
                {
                    Some("stop") => self.supervisor.suspend_for_sleep(),
                    _ => {
                        if self.wake_resume_at.is_none() {
                            self.supervisor.resume_from_sleep(&self.settings);
                        }
                    }
                }
            }
        }

        if self.last_workshop_poll.elapsed() >= Duration::from_secs(2) {
            self.last_workshop_poll = Instant::now();
            if let Some(ref dir) = self.workshop_dir {
                let sig = dir_entry_signature(dir);
                if sig != self.last_workshop_sig {
                    self.last_workshop_sig = sig;
                    self.reload_library();
                    self.push_state_to_ui();
                }
            }
        }
    }

    fn drain_control_socket(&mut self) {
        let cmds: Vec<String> = match self.control_rx.as_ref() {
            Some(rx) => std::iter::from_fn(|| rx.try_recv().ok()).collect(),
            None => return,
        };
        for cmd in cmds {
            match cmd.as_str() {
                "pause" | "toggle-pause" => {
                    let _ = self.supervisor.toggle_pause(&self.settings);
                    self.sync_tray_status();
                    self.push_state_to_ui();
                }
                "mute" | "toggle-mute" => {
                    self.settings.muted = !self.settings.muted;
                    let _ = self.settings.save(&self.config_path);
                    self.reload_active_workers();
                    self.sync_tray_status();
                    self.push_state_to_ui();
                }
                "next" | "next-wallpaper" => self.advance_playlist(),
                "show" | "open-ui" => {
                    self.show_window();
                }
                "toggle-ui" => {
                    if self.ui.is_some() {
                        self.hide_window_to_tray();
                    } else {
                        self.show_window();
                    }
                }
                _ => {}
            }
        }
    }

    fn reload_active_workers(&mut self) {
        if self.daemon_backed {
            system_hooks::send_to_daemon(r#"{"cmd":"reloadSettings"}"#);
            return;
        }
        let store = &self.props_store;
        let _ = self
            .supervisor
            .reload(&self.settings, |p| store.get(&p.to_string_lossy()));
    }

    fn drain_steam_bridge_events(&mut self) {
        let events = match self.steam_bridge.as_ref() {
            Some(b) => b.drain_events(),
            None => return,
        };
        let cache_dir = workshop_thumb_cache_dir();

        for mut ev in events {
            match &mut ev {
                BridgeEvent::Connected => {
                    self.steam_connected = true;
                    self.push_state_to_ui();
                }
                BridgeEvent::Offline { reason } => {
                    tracing::info!(reason = %reason, "Steamworks bridge offline");
                    self.steam_connected = false;
                    self.steam_bridge = None;
                    self.push_state_to_ui();
                }
                BridgeEvent::QueryResult { items, .. } => {
                    for item in items.iter_mut() {
                        if !item.preview_url.is_empty() {
                            let cached = cache_dir.join(format!("{}.img", item.id));
                            if cached.is_file() {
                                item.preview_url = format!("frameui://localhost/wthumb/{}", item.id);
                            } else {
                                cache_thumb_async(item.id.clone(), item.preview_url.clone());
                            }
                        }
                    }
                }
                BridgeEvent::DownloadProgress {
                    id,
                    installed: true,
                    install_dir,
                    ..
                } => {
                    self.reload_library();
                    let id_clone = id.clone();
                    let auto_entry = self
                        .auto_apply_downloads
                        .iter()
                        .find(|(k, _)| k == &id_clone)
                        .cloned();
                    if let Some(entry) = auto_entry {
                        self.auto_apply_downloads.remove(&entry);
                        let target = install_dir
                            .as_deref()
                            .map(PathBuf::from)
                            .filter(|p| p.exists())
                            .or_else(|| {
                                self.library
                                    .iter()
                                    .find(|e| e.id == id_clone)
                                    .map(|e| e.dir.clone())
                            });
                        if let Some(path) = target {
                            self.apply_wallpaper(path, entry.1.as_deref());
                        }
                    } else {
                        self.push_state_to_ui();
                    }
                }
                BridgeEvent::Unsubscribed { .. } => {
                    self.reload_library();
                    self.push_state_to_ui();
                }
                _ => {}
            }

            if let Ok(payload) = serde_json::to_string(&ev) {
                let js = format!("window.__onSteamEvent && window.__onSteamEvent({payload});");
                self.eval_js(&js);
            }
        }
    }

    fn drain_ipc_commands(&mut self) {
        let cmds: Vec<UiIpcCommand> = self.ipc_queue.borrow_mut().drain(..).collect();
        for cmd in cmds {
            match cmd {
                UiIpcCommand::Ready => self.push_state_to_ui(),
                UiIpcCommand::Refresh => {
                    self.reload_library();
                    self.push_state_to_ui();
                }
                UiIpcCommand::Apply { path, monitor } => {
                    self.apply_wallpaper(PathBuf::from(path), monitor.as_deref());
                }
                UiIpcCommand::Stop => {
                    if self.daemon_backed {
                        system_hooks::send_to_daemon(r#"{"cmd":"stop"}"#);
                    } else {
                        self.supervisor.stop();
                    }
                    self.sync_tray_status();
                    self.push_state_to_ui();
                }
                UiIpcCommand::SetPlayback {
                    path,
                    volume,
                    playback_rate,
                    alignment,
                    fps_override,
                } => {
                    let wp_path = PathBuf::from(&path);
                    let entry = self.props_store.entry_mut(&path);
                    entry.volume = Some(volume.min(100));
                    entry.playback_rate = Some(playback_rate.clamp(0.25, 2.0));
                    entry.alignment = Some(alignment.clone());
                    entry.fps_override = fps_override.filter(|&v| v > 0);
                    let _ = self.props_store.save(&self.props_path);

                    self.settings.set_display_override_for_path(
                        &wp_path,
                        &alignment,
                        playback_rate.clamp(0.25, 2.0),
                    );
                    let _ = self.settings.save(&self.config_path);

                    if self.supervisor.active_path() == Some(wp_path.as_path()) {
                        self.reload_active_workers();
                    }
                    self.push_state_to_ui();
                }
                UiIpcCommand::SetProperty { path, key, value } => {
                    let wp_path = PathBuf::from(&path);
                    let entry = self.props_store.entry_mut(&path);
                    entry.properties.insert(key, value);
                    let merged = entry.properties.clone();
                    let _ = self.props_store.save(&self.props_path);

                    self.settings
                        .set_property_overrides_for_path(&wp_path, merged);
                    let _ = self.settings.save(&self.config_path);

                    if self.supervisor.active_path() == Some(wp_path.as_path()) {
                        self.reload_active_workers();
                    }
                    self.push_state_to_ui();
                }
                UiIpcCommand::ResetProperties { path } => {
                    let wp_path = PathBuf::from(&path);
                    self.props_store.reset(&path);
                    let _ = self.props_store.save(&self.props_path);
                    self.settings
                        .set_property_overrides_for_path(&wp_path, Default::default());
                    self.settings
                        .set_display_override_for_path(&wp_path, "fill", 1.0);
                    let _ = self.settings.save(&self.config_path);
                    if self.supervisor.active_path() == Some(wp_path.as_path()) {
                        self.reload_active_workers();
                    }
                    self.push_state_to_ui();
                }
                UiIpcCommand::OpenFolder { path } => {
                    spawn_reaped_xdg_open(PathBuf::from(path));
                }
                UiIpcCommand::UnsubscribeOrDelete {
                    path,
                    id,
                    is_workshop,
                } => {
                    if is_workshop {
                        if let Ok(num_id) = id.parse::<u64>()
                            && let Some(ref mut bridge) = self.steam_bridge
                            && self.steam_connected
                        {
                            bridge.send(&BridgeRequest::Unsubscribe { id: num_id });
                        } else {
                            open_in_steam(&id);
                        }
                    } else if is_deletable_library_dir(&self.library, Path::new(&path)) {
                        if self.supervisor.active_path() == Some(Path::new(&path)) {
                            self.supervisor.stop();
                        }
                        let _ = std::fs::remove_dir_all(&path);
                        self.reload_library();
                        self.push_state_to_ui();
                    } else {
                        tracing::warn!(path = %path, "blocked deletion of non-deletable or unknown path");
                    }
                }
                UiIpcCommand::OpenLocalFile => {
                    if let Some(chosen) = self
                        .ui
                        .as_ref()
                        .and_then(|ui| open_gtk_file_picker(&ui.window))
                    {
                        let target = if chosen
                            .file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.eq_ignore_ascii_case("project.json"))
                        {
                            chosen.parent().unwrap_or(&chosen).to_path_buf()
                        } else {
                            chosen
                        };
                        self.apply_wallpaper(target, None);
                    }
                }
                UiIpcCommand::SaveSettings {
                    language,
                    quality_preset,
                    target_fps,
                    render_scale_percent,
                    bloom_enabled,
                    shadow_quality,
                    reflections_enabled,
                    ssao_enabled,
                    pause_on_maximized,
                    pause_on_fullscreen,
                    pause_free_memory,
                    mute_on_other_audio,
                    high_perf_gpu,
                    autostart: enable_auto,
                    start_minimized,
                    we_assets_override,
                    muted,
                    linux,
                } => {
                    self.settings.language = language;
                    self.settings.quality_preset = quality_preset;
                    self.settings.target_fps = target_fps.clamp(10, 240);
                    self.settings.render_scale_percent = render_scale_percent.clamp(50, 100);
                    self.settings.bloom_enabled = bloom_enabled;
                    self.settings.shadow_quality = shadow_quality;
                    self.settings.reflections_enabled = reflections_enabled;
                    self.settings.ssao_enabled = ssao_enabled;
                    self.settings.pause_on_maximized = pause_on_maximized;
                    self.settings.pause_on_fullscreen = pause_on_fullscreen;
                    self.settings.pause_free_memory = pause_free_memory;
                    self.settings.mute_on_other_audio = mute_on_other_audio;
                    self.settings.high_perf_gpu = high_perf_gpu;
                    self.settings.muted = muted;
                    self.settings.we_assets_override = if we_assets_override.is_empty() {
                        None
                    } else {
                        Some(PathBuf::from(we_assets_override))
                    };
                    let prev_palette_mode = self.settings.linux.kde_accent_color.clone();
                    self.settings.linux = *linux;
                    if prev_palette_mode == "full_palette"
                        && self.settings.linux.kde_accent_color == "disabled"
                    {
                        palette::restore_original_kde_scheme();
                    }
                    self.props_store.start_minimized = start_minimized;
                    let _ = self.props_store.save(&self.props_path);
                    let _ = self.settings.save(&self.config_path);
                    let _ = autostart::set_enabled(enable_auto);
                    if self.settings.linux.plugin_steam_ugc && self.ui.is_some() {
                        self.ensure_steam_bridge();
                    } else if !self.settings.linux.plugin_steam_ugc {
                        self.stop_steam_bridge();
                    }
                    self.reload_active_workers();
                    self.sync_tray_status();
                    self.push_state_to_ui();
                }
                UiIpcCommand::OpenDevtools => {
                    if let Some(insp) = self.ui.as_ref().and_then(|ui| ui.webview.inspector()) {
                        insp.show();
                    }
                }
                UiIpcCommand::ResetAllSettings => {
                    self.settings = AppSettings::default();
                    self.playlist = PlaylistStore::default();
                    self.props_store = WallpaperPropsStore::default();
                    let _ = self.settings.save(&self.config_path);
                    let _ = self.playlist.save(&self.playlist_path);
                    let _ = self.props_store.save(&self.props_path);
                    let _ = autostart::set_enabled(false);
                    self.reload_active_workers();
                    self.sync_tray_status();
                    self.push_state_to_ui();
                }
                UiIpcCommand::OpenConfigDir => {
                    if let Some(dir) = self.config_path.parent() {
                        spawn_reaped_xdg_open(dir.to_path_buf());
                    }
                }
                UiIpcCommand::OpenLogFile => {
                    spawn_reaped_xdg_open(crate::logs_dir().join("frame-rust.log"));
                }
                UiIpcCommand::PlaylistAdd { path } => {
                    self.playlist.add(path);
                    let _ = self.playlist.save(&self.playlist_path);
                    self.push_state_to_ui();
                }
                UiIpcCommand::PlaylistRemove { path } => {
                    self.playlist.remove(&path);
                    let _ = self.playlist.save(&self.playlist_path);
                    self.push_state_to_ui();
                }
                UiIpcCommand::PlaylistConfigure {
                    interval_mins,
                    order,
                    change_on_login,
                } => {
                    self.playlist.interval_mins = interval_mins;
                    self.playlist.order = order;
                    self.playlist.change_on_login = change_on_login;
                    self.last_playlist_cycle = Instant::now();
                    let _ = self.playlist.save(&self.playlist_path);
                    self.push_state_to_ui();
                }
                UiIpcCommand::PlaylistSaveNamed { name } => {
                    self.playlist.save_named(&name);
                    let _ = self.playlist.save(&self.playlist_path);
                    self.push_state_to_ui();
                }
                UiIpcCommand::PlaylistLoadNamed { name } => {
                    if self.playlist.load_named(&name) {
                        let _ = self.playlist.save(&self.playlist_path);
                        self.push_state_to_ui();
                    }
                }
                UiIpcCommand::NextWallpaper => self.advance_playlist(),
                UiIpcCommand::OkAndHide {
                    selected_path,
                    monitor,
                } => {
                    if let Some(sel) = selected_path {
                        let p = PathBuf::from(&sel);
                        if self.supervisor.active_path() != Some(p.as_path()) {
                            self.apply_wallpaper(p, monitor.as_deref());
                        }
                    }
                    self.hide_window_to_tray();
                }
                UiIpcCommand::HideToTray => self.hide_window_to_tray(),
                UiIpcCommand::SteamQuery {
                    req_id,
                    query_type,
                    trend_days,
                    search,
                    required_tags,
                    page,
                } => {
                    if let Some(ref mut bridge) = self.steam_bridge {
                        bridge.send(&BridgeRequest::QueryAll {
                            req_id,
                            query_type,
                            trend_days,
                            search,
                            required_tags,
                            page,
                        });
                    } else {
                        let ev = BridgeEvent::QueryResult {
                            req_id,
                            page,
                            total_results: 0,
                            items: Vec::new(),
                            error: Some(
                                "Steam is not running — launch Steam to browse Discover & Workshop."
                                    .into(),
                            ),
                        };
                        if let Ok(payload) = serde_json::to_string(&ev) {
                            let js = format!(
                                "window.__onSteamEvent && window.__onSteamEvent({payload});"
                            );
                            self.eval_js(&js);
                        }
                    }
                }
                UiIpcCommand::SteamSubscribe {
                    id,
                    auto_apply,
                    monitor,
                } => {
                    if let Ok(num_id) = id.parse::<u64>()
                        && let Some(ref mut bridge) = self.steam_bridge
                    {
                        if auto_apply {
                            self.auto_apply_downloads.insert((id, monitor));
                        }
                        bridge.send(&BridgeRequest::Subscribe { id: num_id });
                    }
                }
                UiIpcCommand::SteamUnsubscribe { id } => {
                    if let Ok(num_id) = id.parse::<u64>()
                        && let Some(ref mut bridge) = self.steam_bridge
                    {
                        bridge.send(&BridgeRequest::Unsubscribe { id: num_id });
                    }
                }
                UiIpcCommand::SteamVote { id, vote_up } => {
                    if let Ok(num_id) = id.parse::<u64>()
                        && let Some(ref mut bridge) = self.steam_bridge
                    {
                        bridge.send(&BridgeRequest::Vote {
                            id: num_id,
                            vote_up,
                        });
                    }
                }
                UiIpcCommand::SteamFavorite { id } => {
                    if let Ok(num_id) = id.parse::<u64>()
                        && let Some(ref mut bridge) = self.steam_bridge
                    {
                        bridge.send(&BridgeRequest::Favorite { id: num_id });
                    }
                }
            }
        }
    }

    fn drain_tray_commands(&mut self) {
        let cmds = match self.tray.as_mut() {
            Some(t) => t.poll_commands(),
            None => return,
        };
        for cmd in cmds {
            match cmd {
                TrayCommand::OpenUi => self.show_window(),
                TrayCommand::TogglePause => {
                    let _ = self.supervisor.toggle_pause(&self.settings);
                    self.sync_tray_status();
                    self.push_state_to_ui();
                }
                TrayCommand::ToggleMute => {
                    self.settings.muted = !self.settings.muted;
                    let _ = self.settings.save(&self.config_path);
                    self.reload_active_workers();
                    self.sync_tray_status();
                    self.push_state_to_ui();
                }
                TrayCommand::Reload => {
                    self.reload_active_workers();
                    self.sync_tray_status();
                }
                TrayCommand::NextWallpaper => self.advance_playlist(),
                TrayCommand::Exit => {
                    *self.quit_requested.borrow_mut() = true;
                }
            }
        }
    }

    fn sync_tray_status(&mut self) {
        let paused = self.supervisor.is_paused();
        let active_name = self
            .supervisor
            .active_path()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("Idle");
        let tip = format!("WallForge — {active_name}");
        if let Some(ref mut tray) = self.tray {
            tray.update_status(paused, self.settings.muted, &tip);
        }
    }

    fn push_state_to_ui(&mut self) {
        let items: Vec<_> = self
            .library
            .iter()
            .enumerate()
            .map(|(idx, e)| {
                let mtime_secs = std::fs::metadata(&e.dir)
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let size_bytes = self.library_sizes.get(idx).copied().unwrap_or(0);
                let path_str = e.dir.to_string_lossy();
                let stored = self.props_store.get(&path_str);
                let mut props: Vec<_> = e
                    .project
                    .all_properties()
                    .iter()
                    .filter(|(_, p)| {
                        matches!(
                            p.property_type.to_ascii_lowercase().as_str(),
                            "slider" | "color" | "bool" | "combo" | "textinput"
                        )
                    })
                    .collect();
                props.sort_by_key(|(k, p)| (p.order, *k));
                let prop_json: Vec<_> = props
                    .into_iter()
                    .map(|(k, p)| {
                        let effective = stored
                            .properties
                            .get(k)
                            .cloned()
                            .unwrap_or_else(|| p.value.clone());
                        let opts: Vec<_> = p
                            .options
                            .iter()
                            .map(|o| json!({ "label": o.label, "value": o.value }))
                            .collect();
                        json!({
                            "key": k,
                            "label": clean_prop_label(&p.text, k),
                            "kind": p.property_type.to_ascii_lowercase(),
                            "value": effective,
                            "min": p.min,
                            "max": p.max,
                            "options": opts,
                        })
                    })
                    .collect();

                json!({
                    "idx": idx,
                    "id": e.id,
                    "title": e.title,
                    "type": e.type_label(),
                    "source": e.source.label(),
                    "path": path_str,
                    "hasPreview": e.preview_path.is_some(),
                    "tags": e.project.tags,
                    "mtimeSecs": mtime_secs,
                    "sizeBytes": size_bytes,
                    "playback": {
                        "volume": stored.volume,
                        "playbackRate": stored.playback_rate,
                        "alignment": stored.alignment,
                        "fpsOverride": stored.fps_override,
                    },
                    "properties": prop_json,
                })
            })
            .collect();

        let monitor_json: Vec<_> = self
            .monitors
            .iter()
            .map(|m| {
                json!({
                    "name": m.device_name,
                    "width": m.bounds.width(),
                    "height": m.bounds.height(),
                    "primary": m.is_primary,
                })
            })
            .collect();

        let (active_path, active_by_monitor, is_paused) = if self.daemon_backed {
            read_daemon_live_state().unwrap_or_else(|| {
                let saved = self
                    .settings
                    .assignment_for_monitor(self.settings.resolved_default_monitor())
                    .or_else(|| self.settings.monitors.values().next())
                    .map(|a| a.wallpaper_path.to_string_lossy().into_owned());
                (saved, std::collections::BTreeMap::new(), false)
            })
        } else {
            (
                self.supervisor
                    .active_path()
                    .map(|p| p.to_string_lossy().into_owned()),
                self.supervisor.active_by_monitor(),
                self.supervisor.is_paused(),
            )
        };
        let audio_sources: Vec<_> = self
            .audio_sources
            .iter()
            .map(|(id, label)| json!({ "id": id, "label": label }))
            .collect();
        let vram_info = system_hooks::read_amd_vram_usage().map(|(u, t)| json!({ "used": u, "total": t }));

        let payload = json!({
            "wallpapers": items,
            "monitors": monitor_json,
            "activeByMonitor": active_by_monitor,
            "activePath": active_path,
            "paused": is_paused,
            "steamDetected": self.steam_detected,
            "steamConnected": self.steam_connected,
            "steamPath": self.steam_path_label,
            "audioSources": audio_sources,
            "vram": vram_info,
            "about": {
                "version": env!("CARGO_PKG_VERSION"),
                "gpu": self.gpu_name,
                "compositor": self.compositor_name,
                "configDir": self.config_path.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
                "logPath": crate::logs_dir().join("frame-rust.log").to_string_lossy().into_owned(),
                "socketPath": system_hooks::control_socket_path().to_string_lossy().into_owned(),
                "openrgbInstalled": self.openrgb_installed,
            },
            "settings": {
                "language": self.settings.language,
                "qualityPreset": self.settings.quality_preset,
                "targetFps": self.settings.target_fps,
                "renderScalePercent": self.settings.render_scale_percent,
                "bloomEnabled": self.settings.bloom_enabled,
                "shadowQuality": self.settings.shadow_quality,
                "reflectionsEnabled": self.settings.reflections_enabled,
                "ssaoEnabled": self.settings.ssao_enabled,
                "masterVolume": self.settings.master_volume,
                "muted": self.settings.muted,
                "pauseOnFullscreen": self.settings.pause_on_fullscreen,
                "pauseOnMaximized": self.settings.pause_on_maximized,
                "pauseFreeMemory": self.settings.pause_free_memory,
                "muteOnOtherAudio": self.settings.mute_on_other_audio,
                "highPerfGpu": self.settings.high_perf_gpu,
                "startMinimized": self.props_store.start_minimized,
                "weAssetsOverride": self.settings.we_assets_override.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
                "autostart": autostart::is_enabled(),
                "linux": self.settings.linux,
            },
            "playlist": {
                "items": self.playlist.items,
                "intervalMins": self.playlist.interval_mins,
                "order": self.playlist.order,
                "changeOnLogin": self.playlist.change_on_login,
                "saved": self.playlist.saved,
            }
        });
        if self.ui.is_none() {
            return;
        }
        let js = format!("window.__onFrameState && window.__onFrameState({payload});");
        self.eval_js(&js);
    }
}

fn local_thumb_cache_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("frame-rust").join("thumbs")
}

fn local_thumb_path(cache_dir: &Path, src: &Path) -> PathBuf {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in src.to_string_lossy().as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x100000001b3);
    }
    if let Ok(m) = std::fs::metadata(src) {
        h ^= m.len();
        h = h.wrapping_mul(0x100000001b3);
    }
    cache_dir.join(format!("{h:016x}.jpg"))
}

fn warm_local_thumb_cache(paths: Vec<PathBuf>) {
    if paths.is_empty() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("wallforge-thumb-cache".into())
        .spawn(move || {
            let dir = local_thumb_cache_dir();
            let _ = std::fs::create_dir_all(&dir);
            for src in paths {
                // Keep animated GIFs as-is so card previews stay animated.
                if src
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("gif"))
                {
                    continue;
                }
                let dst = local_thumb_path(&dir, &src);
                if dst.is_file() {
                    continue;
                }
                if let Ok(img) = image::open(&src) {
                    let thumb = img.thumbnail(256, 256).to_rgb8();
                    let tmp = dst.with_extension("tmp");
                    if thumb.save_with_format(&tmp, image::ImageFormat::Jpeg).is_ok() {
                        let _ = std::fs::rename(&tmp, &dst);
                    } else {
                        let _ = std::fs::remove_file(&tmp);
                    }
                }
            }
        });
}

fn spawn_reaped_xdg_open(target: PathBuf) {
    let _ = std::thread::Builder::new()
        .name("wallforge-xdg-open".into())
        .spawn(move || {
            let _ = Command::new("xdg-open")
                .arg(&target)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        });
}

/// Only permits deleting a directory that exactly matches a known non-built-in library entry
/// so untrusted IPC can never delete arbitrary user files or Steam's built-in `defaultprojects`.
pub(crate) fn is_deletable_library_dir(library: &[WallpaperLibraryEntry], target: &Path) -> bool {
    target.is_dir()
        && library
            .iter()
            .any(|e| e.dir == target && e.source.label() != "WE Preset")
}

fn open_gtk_file_picker(parent: &gtk::Window) -> Option<PathBuf> {
    let dialog = gtk::FileChooserDialog::with_buttons(
        Some("Open Wallpaper"),
        Some(parent),
        gtk::FileChooserAction::Open,
        &[
            ("_Cancel", gtk::ResponseType::Cancel),
            ("_Open", gtk::ResponseType::Accept),
        ],
    );
    let filter = gtk::FileFilter::new();
    filter.set_name(Some(
        "Wallpapers (Video, GIF, Image, HTML, project.json, Live2D)",
    ));
    for pat in [
        "*.mp4",
        "*.webm",
        "*.mkv",
        "*.mov",
        "*.gif",
        "*.png",
        "*.jpg",
        "*.jpeg",
        "*.webp",
        "*.html",
        "*.htm",
        "project.json",
        "*.model3.json",
    ] {
        filter.add_pattern(pat);
    }
    dialog.add_filter(filter);
    let resp = dialog.run();
    let result = if resp == gtk::ResponseType::Accept {
        dialog.filename()
    } else {
        None
    };
    dialog.close();
    result
}

fn read_daemon_live_state()
-> Option<(Option<String>, std::collections::BTreeMap<String, String>, bool)> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir);
    let text = std::fs::read_to_string(base.join("frame-rust").join("daemon_state.json")).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    let active_path = v
        .get("activePath")
        .and_then(|x| x.as_str())
        .map(ToString::to_string);
    let mut by_mon = std::collections::BTreeMap::new();
    if let Some(obj) = v.get("activeByMonitor").and_then(|x| x.as_object()) {
        for (k, val) in obj {
            if let Some(s) = val.as_str() {
                by_mon.insert(k.clone(), s.to_string());
            }
        }
    }
    let paused = v.get("paused").and_then(|x| x.as_bool()).unwrap_or(false);
    Some((active_path, by_mon, paused))
}

/// Computes directory sizes using an on-disk `(mtime_secs, size_bytes)` cache in
/// `~/.cache/frame-rust/library-index.json` so reopening the UI avoids recursive stat walks.
fn compute_cached_library_sizes(entries: &[WallpaperLibraryEntry]) -> Vec<u64> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir);
    let cache_path = base.join("frame-rust").join("library-index.json");
    let mut cached: std::collections::BTreeMap<String, (u64, u64)> =
        std::fs::read_to_string(&cache_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();

    let mut dirty = false;
    let mut out = Vec::with_capacity(entries.len());
    for e in entries {
        let key = e.dir.to_string_lossy().into_owned();
        let mtime = std::fs::metadata(&e.dir)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        if let Some(&(c_mtime, c_size)) = cached.get(&key)
            && c_mtime == mtime
            && mtime > 0
        {
            out.push(c_size);
        } else {
            let sz = dir_size_bytes(&e.dir);
            cached.insert(key, (mtime, sz));
            dirty = true;
            out.push(sz);
        }
    }
    if dirty {
        if let Some(parent) = cache_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let tmp = cache_path.with_extension("tmp");
        if let Ok(json) = serde_json::to_string(&cached)
            && std::fs::write(&tmp, json).is_ok()
        {
            let _ = std::fs::rename(&tmp, &cache_path);
        }
    }
    out
}

fn dir_size_bytes(path: &Path) -> u64 {
    if path.is_file() {
        return std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    }
    let Ok(rd) = std::fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in rd.flatten() {
        let p = entry.path();
        if let Ok(m) = entry.metadata() {
            if m.is_file() {
                total = total.saturating_add(m.len());
            } else if m.is_dir() {
                total = total.saturating_add(dir_size_bytes(&p));
            }
        }
    }
    total
}

fn clean_prop_label(raw: &str, fallback_key: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with("ui_browse_properties_") {
        fallback_key.replace('_', " ")
    } else {
        trimmed.to_string()
    }
}

fn dir_entry_signature(dir: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut count = 0u64;
    let mut newest = 0u64;
    for entry in rd.flatten() {
        count += 1;
        if let Ok(m) = entry.metadata()
            && let Ok(t) = m.modified()
            && let Ok(d) = t.duration_since(UNIX_EPOCH)
        {
            newest = newest.max(d.as_secs());
        }
    }
    (count << 32) ^ newest
}

fn guess_image_mime(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("png") => "image/png",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        _ => "image/jpeg",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_arbitrary_path_deletion_outside_library() {
        let empty: Vec<WallpaperLibraryEntry> = Vec::new();
        assert!(!is_deletable_library_dir(&empty, Path::new("/")));
        assert!(!is_deletable_library_dir(&empty, &std::env::temp_dir()));
    }
}
