//! KDE Plasma 6 (KWin Wayland) fullscreen, maximized, and session-lock pause monitor.
//!
//! Registers a tiny ephemeral KWin script via `org.kde.KWin /Scripting` that pushes
//! per-output fullscreen/maximized window state back to this process over `zbus` whenever
//! windows change. On non-KWin compositors or headless sessions, [`KwinPauseMonitor::start`]
//! returns `None` cleanly so `DesktopHost` keeps all monitors `Active`.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use zbus::blocking::connection::Builder as ConnectionBuilder;
use zbus::blocking::{Connection, Proxy};
use zbus::interface;

use crate::{FullscreenPauseScope, MonitorInfo, PausePolicy, PauseReason};

const SERVICE_PATH: &str = "/io/github/frame_rust/KwinPause";
const SERVICE_IFACE: &str = "io.github.frame_rust.KwinPause1";

static NEXT_SCRIPT_SEQ: AtomicU64 = AtomicU64::new(0);

/// Latest window-coverage snapshot reported by KWin and the session lock daemon.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct KwinPauseSnapshot {
    pub fullscreen_outputs: HashSet<String>,
    pub maximized_outputs: HashSet<String>,
    pub session_locked: bool,
}

struct KwinPauseService {
    state: Arc<Mutex<KwinPauseSnapshot>>,
}

#[interface(name = "io.github.frame_rust.KwinPause1")]
impl KwinPauseService {
    fn report_state(&self, fullscreen_outputs: Vec<String>, maximized_outputs: Vec<String>) {
        let mut guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        guard.fullscreen_outputs = fullscreen_outputs.into_iter().collect();
        guard.maximized_outputs = maximized_outputs.into_iter().collect();
    }
}

/// Active KWin D-Bus pause monitor; unloads its ephemeral KWin script on drop.
pub(crate) struct KwinPauseMonitor {
    conn: Connection,
    state: Arc<Mutex<KwinPauseSnapshot>>,
    plugin_name: String,
    script_path: PathBuf,
}

impl KwinPauseMonitor {
    /// Connects to KWin's `/Scripting` D-Bus interface for pause detection and Plasma 6
    /// wallpaper integration. Returns `None` only if KWin is not running.
    pub(crate) fn start(policy: &PausePolicy) -> Option<Self> {

        let state = Arc::new(Mutex::new(KwinPauseSnapshot::default()));
        let service = KwinPauseService {
            state: Arc::clone(&state),
        };
        let conn = ConnectionBuilder::session()
            .ok()?
            .serve_at(SERVICE_PATH, service)
            .ok()?
            .build()
            .ok()?;

        let unique_name = conn.unique_name()?.to_string();
        let scripting = Proxy::new(
            &conn,
            "org.kde.KWin",
            "/Scripting",
            "org.kde.kwin.Scripting",
        )
        .ok()?;

        let seq = NEXT_SCRIPT_SEQ.fetch_add(1, Ordering::Relaxed);
        let plugin_name = format!("frame_rust_pause_{}_{seq}", std::process::id());
        let script_path = std::env::temp_dir().join(format!("{plugin_name}.js"));
        let script_src = build_kwin_script(&unique_name, policy.fullscreen_tolerance_px.max(0));
        if std::fs::write(&script_path, script_src).is_err() {
            return None;
        }

        let script_path_str = script_path.to_string_lossy().into_owned();
        let script_id: i32 = match scripting.call("loadScript", &(script_path_str, &plugin_name)) {
            Ok(id) if id >= 0 => id,
            Ok(_) | Err(_) => {
                let _ = std::fs::remove_file(&script_path);
                return None;
            }
        };

        let script_obj = format!("/Scripting/Script{script_id}");
        let started = Proxy::new(&conn, "org.kde.KWin", script_obj, "org.kde.kwin.Script")
            .and_then(|p| p.call::<_, _, ()>("run", &()))
            .is_ok();
        if !started {
            let _: Result<bool, _> = scripting.call("unloadScript", &(&plugin_name,));
            let _ = std::fs::remove_file(&script_path);
            return None;
        }

        tracing::info!(
            plugin = %plugin_name,
            "KDE Plasma 6 KWin fullscreen/maximized pause monitor active"
        );
        Some(Self {
            conn,
            state,
            plugin_name,
            script_path,
        })
    }

    /// Evaluates current per-monitor pause states against `policy`.
    pub(crate) fn evaluate(
        &self,
        monitors: &[MonitorInfo],
        policy: &PausePolicy,
    ) -> HashMap<String, PauseReason> {
        if std::env::var("FRAME_DISABLE_KWIN_PAUSE").is_ok_and(|v| v == "1") {
            return monitors
                .iter()
                .map(|m| (m.device_name.clone(), PauseReason::Active))
                .collect();
        }
        let mut snap = self
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if policy.pause_on_session_lock {
            snap.session_locked = query_session_locked(&self.conn);
        }
        if std::env::var("FRAME_PAUSE_VRAM").is_ok_and(|v| v == "1") && is_amd_vram_exhausted(90) {
            return monitors
                .iter()
                .map(|m| (m.device_name.clone(), PauseReason::BatterySaver))
                .collect();
        }
        evaluate_kwin_pause_states(monitors, &snap, policy)
    }
}

impl Drop for KwinPauseMonitor {
    fn drop(&mut self) {
        if let Ok(scripting) = Proxy::new(
            &self.conn,
            "org.kde.KWin",
            "/Scripting",
            "org.kde.kwin.Scripting",
        ) {
            let _: Result<bool, _> = scripting.call("unloadScript", &(&self.plugin_name,));
        }
        let _ = std::fs::remove_file(&self.script_path);
    }
}

fn query_session_locked(conn: &Connection) -> bool {
    Proxy::new(
        conn,
        "org.freedesktop.ScreenSaver",
        "/ScreenSaver",
        "org.freedesktop.ScreenSaver",
    )
    .and_then(|p| p.call::<_, _, bool>("GetActive", &()))
    .unwrap_or(false)
}

fn is_amd_vram_exhausted(threshold_percent: u64) -> bool {
    let Ok(entries) = std::fs::read_dir("/sys/class/drm") else {
        return false;
    };
    let mut cards: Vec<(u64, u64)> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if !name_str.starts_with("card") || name_str.contains('-') {
            continue;
        }
        let dev = entry.path().join("device");
        let used_p = dev.join("mem_info_vram_used");
        let total_p = dev.join("mem_info_vram_total");
        if used_p.is_file()
            && total_p.is_file()
            && let (Ok(u_str), Ok(t_str)) =
                (std::fs::read_to_string(used_p), std::fs::read_to_string(total_p))
            && let (Ok(used), Ok(total)) =
                (u_str.trim().parse::<u64>(), t_str.trim().parse::<u64>())
            && total > 0
        {
            cards.push((used, total));
        }
    }
    evaluate_multi_card_vram_exhausted(&cards, threshold_percent)
}

/// Evaluates VRAM exhaustion across all detected GPUs. On dual-GPU systems (e.g. Ryzen iGPU +
/// discrete RX 9060 XT), prefers discrete cards (`>= 4 GiB` total VRAM) so a tiny iGPU UMA pool
/// neither hides discrete VRAM exhaustion nor triggers false positives.
pub(crate) fn evaluate_multi_card_vram_exhausted(
    cards: &[(u64, u64)],
    threshold_percent: u64,
) -> bool {
    const DISCRETE_MIN_BYTES: u64 = 4 * 1024 * 1024 * 1024;
    let has_discrete = cards.iter().any(|&(_, total)| total >= DISCRETE_MIN_BYTES);
    cards.iter().any(|&(used, total)| {
        if has_discrete && total < DISCRETE_MIN_BYTES {
            return false;
        }
        total > 0 && used.saturating_mul(100) >= total.saturating_mul(threshold_percent)
    })
}

/// Pure evaluator mapping KWin's per-output fullscreen/maximized sets to per-monitor pause reasons.
pub(crate) fn evaluate_kwin_pause_states(
    monitors: &[MonitorInfo],
    snap: &KwinPauseSnapshot,
    policy: &PausePolicy,
) -> HashMap<String, PauseReason> {
    if policy.pause_on_session_lock && snap.session_locked {
        return monitors
            .iter()
            .map(|m| (m.device_name.clone(), PauseReason::SessionLocked))
            .collect();
    }

    let any_fs = policy.pause_on_fullscreen && !snap.fullscreen_outputs.is_empty();
    let any_max = policy.pause_on_maximized && !snap.maximized_outputs.is_empty();

    monitors
        .iter()
        .map(|m| {
            let reason = match policy.fullscreen_scope {
                FullscreenPauseScope::AllMonitors => {
                    if any_fs {
                        PauseReason::BorderlessFullscreen
                    } else if any_max {
                        PauseReason::MaximizedWindow
                    } else {
                        PauseReason::Active
                    }
                }
                FullscreenPauseScope::PerMonitor => {
                    if policy.pause_on_fullscreen && snap.fullscreen_outputs.contains(&m.device_name)
                    {
                        PauseReason::BorderlessFullscreen
                    } else if policy.pause_on_maximized
                        && snap.maximized_outputs.contains(&m.device_name)
                    {
                        PauseReason::MaximizedWindow
                    } else {
                        PauseReason::Active
                    }
                }
            };
            (m.device_name.clone(), reason)
        })
        .collect()
}

/// Builds the KWin 6 JavaScript observer that reports covered output names over D-Bus.
fn build_kwin_script(bus_name: &str, tolerance_px: i32) -> String {
    format!(
        r#"const BUS = {bus_name:?};
const PATH = {SERVICE_PATH:?};
const IFACE = {SERVICE_IFACE:?};
const TOL = {tolerance_px};
let lastKey = "";

function isTracked(w) {{
    if (!w || w.minimized || w.desktopWindow || w.dock || w.skipTaskbar) return false;
    if (w.normalWindow === false) return false;
    if (w.onCurrentDesktop === false) return false;
    return true;
}}

function isMaximizedWindow(w) {{
    if (w.maximizeMode !== undefined && w.maximizeMode === 3) return true;
    try {{
        const area = workspace.clientArea(KWin.MaximizeArea, w);
        const g = w.frameGeometry;
        if (area && g && area.width > 0 && area.height > 0) {{
            return g.width >= (area.width - TOL) && g.height >= (area.height - TOL);
        }}
    }} catch (e) {{}}
    return false;
}}

function report() {{
    const fs = [];
    const mx = [];
    const wins = workspace.windowList ? workspace.windowList() : [];
    for (let i = 0; i < wins.length; i++) {{
        const w = wins[i];
        if (!isTracked(w)) continue;
        const out = w.output && w.output.name ? String(w.output.name) : "";
        if (!out) continue;
        if (w.fullScreen) {{
            if (fs.indexOf(out) === -1) fs.push(out);
        }} else if (isMaximizedWindow(w)) {{
            if (mx.indexOf(out) === -1) mx.push(out);
        }}
    }}
    fs.sort();
    mx.sort();
    const key = fs.join(",") + "|" + mx.join(",");
    if (key === lastKey) return;
    lastKey = key;
    callDBus(BUS, PATH, IFACE, "ReportState", fs, mx);
}}

function hookWindow(w) {{
    if (!w) return;
    if (w.fullScreenChanged) w.fullScreenChanged.connect(report);
    if (w.maximizedChanged) w.maximizedChanged.connect(report);
    if (w.minimizedChanged) w.minimizedChanged.connect(report);
    if (w.outputChanged) w.outputChanged.connect(report);
    if (w.desktopsChanged) w.desktopsChanged.connect(report);
    if (w.frameGeometryChanged) w.frameGeometryChanged.connect(report);
}}

let lastBoundUuid = "";

function ensureDesktopAboveWallpaper() {{
    const wins = workspace.windowList ? workspace.windowList() : [];
    let wallpaperUuid = "";
    const desktops = [];
    for (let i = 0; i < wins.length; i++) {{
        const w = wins[i];
        if (!w) continue;
        if (w.desktopWindow) {{
            desktops.push(w);
        }} else if (w.layer === 0 && (String(w.resourceClass).indexOf("frame") !== -1 || String(w.resourceClass).indexOf("wallforge") !== -1)) {{
            wallpaperUuid = String(w.internalId || "");
        }}
    }}
    if (wallpaperUuid) {{
        if (workspace.raiseWindow) {{
            for (let i = 0; i < desktops.length; i++) {{
                workspace.raiseWindow(desktops[i]);
            }}
        }}
        if (wallpaperUuid !== lastBoundUuid) {{
            lastBoundUuid = wallpaperUuid;
            const plasmaJs =
                'var ds = desktops(); ' +
                'for (var i = 0; i < ds.length; i++) {{ ' +
                '  if (ds[i].wallpaperPlugin !== "io.github.wallforge.wallpaper") ' +
                '    ds[i].wallpaperPlugin = "io.github.wallforge.wallpaper"; ' +
                '  ds[i].currentConfigGroup = ["Wallpaper", "io.github.wallforge.wallpaper", "General"]; ' +
                '  ds[i].writeConfig("windowUuid", ' + JSON.stringify(wallpaperUuid) + '); ' +
                '}}';
            callDBus("org.kde.plasmashell", "/PlasmaShell", "org.kde.PlasmaShell", "evaluateScript", plasmaJs);
        }}
    }}
}}

const initial = workspace.windowList ? workspace.windowList() : [];
for (let i = 0; i < initial.length; i++) hookWindow(initial[i]);
if (workspace.windowAdded) workspace.windowAdded.connect(function(w) {{ hookWindow(w); ensureDesktopAboveWallpaper(); report(); }});
if (workspace.windowRemoved) workspace.windowRemoved.connect(report);
if (workspace.windowActivated) workspace.windowActivated.connect(report);
if (workspace.currentDesktopChanged) workspace.currentDesktopChanged.connect(report);
ensureDesktopAboveWallpaper();
report();
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PixelRect;

    fn sample_monitors() -> Vec<MonitorInfo> {
        vec![
            MonitorInfo {
                handle: 1,
                device_name: "DP-1".into(),
                bounds: PixelRect::new(0, 0, 1920, 1080),
                work_area: PixelRect::new(0, 0, 1920, 1040),
                dpi_x: 96,
                dpi_y: 96,
                is_primary: true,
            },
            MonitorInfo {
                handle: 2,
                device_name: "HDMI-A-1".into(),
                bounds: PixelRect::new(1920, 0, 3840, 1080),
                work_area: PixelRect::new(1920, 0, 3840, 1040),
                dpi_x: 96,
                dpi_y: 96,
                is_primary: false,
            },
        ]
    }

    #[test]
    fn evaluates_per_monitor_fullscreen_and_maximized() {
        let monitors = sample_monitors();
        let snap = KwinPauseSnapshot {
            fullscreen_outputs: HashSet::from(["DP-1".into()]),
            maximized_outputs: HashSet::from(["HDMI-A-1".into()]),
            session_locked: false,
        };
        let states = evaluate_kwin_pause_states(&monitors, &snap, &PausePolicy::default());
        assert_eq!(states["DP-1"], PauseReason::BorderlessFullscreen);
        assert_eq!(states["HDMI-A-1"], PauseReason::MaximizedWindow);
    }

    #[test]
    fn evaluates_all_monitors_scope_and_session_lock() {
        let monitors = sample_monitors();
        let snap = KwinPauseSnapshot {
            fullscreen_outputs: HashSet::from(["DP-1".into()]),
            maximized_outputs: HashSet::new(),
            session_locked: false,
        };
        let policy = PausePolicy {
            fullscreen_scope: FullscreenPauseScope::AllMonitors,
            ..PausePolicy::default()
        };
        let states = evaluate_kwin_pause_states(&monitors, &snap, &policy);
        assert_eq!(states["DP-1"], PauseReason::BorderlessFullscreen);
        assert_eq!(states["HDMI-A-1"], PauseReason::BorderlessFullscreen);

        let locked = KwinPauseSnapshot {
            session_locked: true,
            ..snap
        };
        let locked_states = evaluate_kwin_pause_states(&monitors, &locked, &policy);
        assert_eq!(locked_states["DP-1"], PauseReason::SessionLocked);
        assert_eq!(locked_states["HDMI-A-1"], PauseReason::SessionLocked);
    }

    #[test]
    fn disabled_policy_keeps_monitors_active() {
        let monitors = sample_monitors();
        let snap = KwinPauseSnapshot {
            fullscreen_outputs: HashSet::from(["DP-1".into()]),
            maximized_outputs: HashSet::from(["HDMI-A-1".into()]),
            session_locked: true,
        };
        let states = evaluate_kwin_pause_states(&monitors, &snap, &PausePolicy::disabled());
        assert_eq!(states["DP-1"], PauseReason::Active);
        assert_eq!(states["HDMI-A-1"], PauseReason::Active);
    }

    #[test]
    fn multi_card_vram_prefers_discrete_gpu_over_igpu() {
        let gib = 1024u64 * 1024 * 1024;
        // card0 = 512 MiB iGPU (10% used), card1 = 16 GiB RX 9060 XT (95% used) -> MUST trigger
        assert!(evaluate_multi_card_vram_exhausted(
            &[(50 * 1024 * 1024, 512 * 1024 * 1024), (15 * gib, 16 * gib)],
            90
        ));
        // card0 = 512 MiB iGPU (95% used), card1 = 16 GiB RX 9060 XT (20% used) -> MUST NOT false-positive
        assert!(!evaluate_multi_card_vram_exhausted(
            &[(490 * 1024 * 1024, 512 * 1024 * 1024), (3 * gib, 16 * gib)],
            90
        ));
        // Single iGPU-only system (95% used) -> triggers normally
        assert!(evaluate_multi_card_vram_exhausted(
            &[(490 * 1024 * 1024, 512 * 1024 * 1024)],
            90
        ));
    }
}
