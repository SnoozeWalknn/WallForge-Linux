//! Linux background wallpaper worker supervisor spawning `frame-tools run-wallpaper`.
//!
//! Supports clone & per-monitor workers, process priority (`nice`), crash-loop protection
//! (3 crashes in 15s halts restart), auto-restart after crash, and live Linux env propagation.

use std::collections::{BTreeMap, VecDeque};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use frame_scene::AppSettings;

use crate::linux::props_store::WallpaperPropsEntry;

/// Current runtime status of the supervised wallpaper worker(s).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SupervisorStatus {
    /// No wallpaper worker is running.
    Stopped,
    /// Active wallpaper worker running for the given path.
    Running {
        /// Wallpaper directory or file path.
        wallpaper_path: PathBuf,
    },
    /// Wallpaper playback paused by user from the tray or UI.
    Paused {
        /// Wallpaper directory or file path that will resume when unpaused.
        wallpaper_path: PathBuf,
    },
}

struct ManagedWorker {
    child: Option<Child>,
    wallpaper_path: PathBuf,
    props: WallpaperPropsEntry,
    recent_crashes: VecDeque<Instant>,
}

/// Manages isolated `frame-tools` worker processes on Linux Wayland.
pub struct WallpaperSupervisor {
    workers: BTreeMap<String, ManagedWorker>,
    last_path: Option<PathBuf>,
    paused: bool,
    stopped_for_sleep: bool,
}

impl Default for WallpaperSupervisor {
    fn default() -> Self {
        Self::new()
    }
}

impl WallpaperSupervisor {
    /// Creates an idle supervisor with no running workers.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            workers: BTreeMap::new(),
            last_path: None,
            paused: false,
            stopped_for_sleep: false,
        }
    }

    /// Returns the overall supervisor status.
    #[must_use]
    pub fn status(&mut self) -> SupervisorStatus {
        self.reap_exited();
        if self.paused
            && let Some(p) = &self.last_path
        {
            return SupervisorStatus::Paused {
                wallpaper_path: p.clone(),
            };
        }
        if let Some(w) = self.workers.values().find(|w| w.child.is_some()) {
            return SupervisorStatus::Running {
                wallpaper_path: w.wallpaper_path.clone(),
            };
        }
        if let Some(p) = &self.last_path
            && has_live_detached_pid()
        {
            return SupervisorStatus::Running {
                wallpaper_path: p.clone(),
            };
        }
        SupervisorStatus::Stopped
    }

    /// Returns `true` if playback is paused.
    #[must_use]
    pub const fn is_paused(&self) -> bool {
        self.paused
    }

    /// Returns the most recently launched wallpaper path, if any.
    #[must_use]
    pub fn active_path(&self) -> Option<&Path> {
        self.last_path.as_deref()
    }

    /// Returns the active wallpaper path per monitor key (`"all"` or connector name).
    #[must_use]
    pub fn active_by_monitor(&self) -> BTreeMap<String, String> {
        self.workers
            .iter()
            .map(|(k, w)| (k.clone(), w.wallpaper_path.to_string_lossy().into_owned()))
            .collect()
    }

    /// Launches `frame-tools run-wallpaper` for `wallpaper_path` on `monitor`.
    pub fn launch(
        &mut self,
        wallpaper_path: &Path,
        monitor: Option<&str>,
        settings: &AppSettings,
        props: &WallpaperPropsEntry,
    ) -> Result<(), String> {
        let mon_key = monitor
            .filter(|m| !m.is_empty() && *m != "All Monitors" && *m != "default")
            .map(ToString::to_string);

        if let Some(ref key) = mon_key {
            if let Some(mut prev_all) = self.workers.remove("all") {
                stop_child(prev_all.child.take());
            }
            if let Some(mut prev) = self.workers.remove(key) {
                stop_child(prev.child.take());
            }
        } else {
            self.stop_all_children();
            self.workers.clear();
            stop_detached_pids();
        }

        let child = spawn_worker(wallpaper_path, mon_key.as_deref(), settings, props)?;
        record_worker_pid(child.id());
        set_plasma_wallpaper_plugin(true);
        let slot = mon_key.unwrap_or_else(|| "all".to_string());
        self.workers.insert(
            slot,
            ManagedWorker {
                child: Some(child),
                wallpaper_path: wallpaper_path.to_path_buf(),
                props: props.clone(),
                recent_crashes: VecDeque::new(),
            },
        );
        self.last_path = Some(wallpaper_path.to_path_buf());
        self.paused = false;
        self.stopped_for_sleep = false;
        Ok(())
    }

    /// Stops all active wallpaper workers cleanly (including any detached from a prior UI run).
    pub fn stop(&mut self) {
        self.stop_all_children();
        self.workers.clear();
        stop_detached_pids();
        self.last_path = None;
        self.paused = false;
        self.stopped_for_sleep = false;
        set_plasma_wallpaper_plugin(false);
    }

    /// Returns `true` if a detached `frame-tools` worker from a previous UI session is still alive,
    /// registering a managed slot so pause, reload, sleep, and stop all control it cleanly.
    pub fn adopt_running_detached(
        &mut self,
        wallpaper_path: &Path,
        props: WallpaperPropsEntry,
    ) -> bool {
        if has_live_detached_pid() {
            self.workers.insert(
                "all".to_string(),
                ManagedWorker {
                    child: None,
                    wallpaper_path: wallpaper_path.to_path_buf(),
                    props,
                    recent_crashes: VecDeque::new(),
                },
            );
            self.last_path = Some(wallpaper_path.to_path_buf());
            self.paused = false;
            return true;
        }
        false
    }

    /// Suspends workers to free memory during display sleep / app-rule `stop`, keeping configs
    /// so [`Self::resume_from_sleep`] can restore them cleanly on wake.
    pub fn suspend_for_sleep(&mut self) {
        if self.stopped_for_sleep || self.workers.is_empty() {
            return;
        }
        self.stop_all_children();
        stop_detached_pids();
        self.stopped_for_sleep = true;
    }

    /// Resumes workers suspended by [`Self::suspend_for_sleep`].
    pub fn resume_from_sleep(&mut self, settings: &AppSettings) {
        if !self.stopped_for_sleep || self.paused {
            return;
        }
        self.stopped_for_sleep = false;
        for (slot, w) in &mut self.workers {
            let mon = (slot != "all").then_some(slot.as_str());
            if let Ok(child) = spawn_worker(&w.wallpaper_path, mon, settings, &w.props) {
                record_worker_pid(child.id());
                w.child = Some(child);
            }
        }
    }

    /// Polls worker health: restarts crashed workers if `restart_after_crash` is enabled,
    /// halting safely if `crash_protection` detects 3 crashes within 15 seconds.
    pub fn poll_health(&mut self, settings: &AppSettings) {
        if self.paused || self.stopped_for_sleep {
            return;
        }
        let now = Instant::now();
        for (slot, w) in &mut self.workers {
            let crashed = if let Some(child) = w.child.as_mut() {
                match child.try_wait() {
                    Ok(Some(status)) => {
                        w.child = None;
                        !status.success()
                    }
                    _ => false,
                }
            } else {
                false
            };

            if crashed && settings.linux.restart_after_crash {
                w.recent_crashes
                    .retain(|t| now.duration_since(*t) <= Duration::from_secs(15));
                w.recent_crashes.push_back(now);
                if settings.linux.crash_protection && w.recent_crashes.len() >= 3 {
                    tracing::warn!(
                        wallpaper = %w.wallpaper_path.display(),
                        "crash-loop guard tripped (3 crashes in 15s); halting auto-restart"
                    );
                    continue;
                }
                let mon = (slot != "all").then_some(slot.as_str());
                if let Ok(child) = spawn_worker(&w.wallpaper_path, mon, settings, &w.props) {
                    record_worker_pid(child.id());
                    w.child = Some(child);
                }
            }
        }
    }

    /// Toggles pause across all managed workers.
    pub fn toggle_pause(&mut self, settings: &AppSettings) -> Result<bool, String> {
        if self.workers.is_empty() {
            return Ok(false);
        }
        if self.paused {
            for (slot, w) in &mut self.workers {
                let mon = (slot != "all").then_some(slot.as_str());
                let child = spawn_worker(&w.wallpaper_path, mon, settings, &w.props)?;
                record_worker_pid(child.id());
                w.child = Some(child);
            }
            self.paused = false;
            Ok(false)
        } else {
            self.stop_all_children();
            stop_detached_pids();
            self.paused = true;
            Ok(true)
        }
    }

    /// Reloads active workers with updated global `settings` and refreshed `props_lookup`.
    pub fn reload(
        &mut self,
        settings: &AppSettings,
        props_lookup: impl Fn(&Path) -> WallpaperPropsEntry,
    ) -> Result<(), String> {
        if self.paused || self.stopped_for_sleep || self.workers.is_empty() {
            return Ok(());
        }
        self.stop_all_children();
        stop_detached_pids();
        for (slot, w) in &mut self.workers {
            w.props = props_lookup(&w.wallpaper_path);
            let mon = (slot != "all").then_some(slot.as_str());
            let child = spawn_worker(&w.wallpaper_path, mon, settings, &w.props)?;
            record_worker_pid(child.id());
            w.child = Some(child);
        }
        Ok(())
    }

    fn reap_exited(&mut self) {
        for w in self.workers.values_mut() {
            if let Some(child) = w.child.as_mut()
                && let Ok(Some(_)) = child.try_wait()
            {
                w.child = None;
            }
        }
    }

    fn stop_all_children(&mut self) {
        for w in self.workers.values_mut() {
            stop_child(w.child.take());
        }
    }
}

fn worker_pids_file() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("frame-rust").join("worker.pids")
}

fn record_worker_pid(pid: u32) {
    let path = worker_pids_file();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut existing = read_live_detached_pids();
    if !existing.contains(&pid) {
        existing.push(pid);
    }
    let content: String = existing.iter().map(|p| format!("{p}\n")).collect();
    let _ = std::fs::write(path, content);
}

fn read_live_detached_pids() -> Vec<u32> {
    let Ok(text) = std::fs::read_to_string(worker_pids_file()) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|l| l.trim().parse::<u32>().ok())
        .filter(|&pid| is_frame_tools_pid(pid))
        .collect()
}

/// Verifies `/proc/<pid>/cmdline` actually belongs to `frame-tools` so a recycled PID is never
/// signaled after a crash or reboot.
fn is_frame_tools_pid(pid: u32) -> bool {
    let Ok(bytes) = std::fs::read(format!("/proc/{pid}/cmdline")) else {
        return false;
    };
    let text = String::from_utf8_lossy(&bytes);
    text.contains("frame-tools")
}

fn has_live_detached_pid() -> bool {
    !read_live_detached_pids().is_empty()
}

fn stop_detached_pids() {
    for pid in read_live_detached_pids() {
        let _ = Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = std::fs::remove_file(worker_pids_file());
}

fn spawn_worker(
    wallpaper_path: &Path,
    monitor: Option<&str>,
    settings: &AppSettings,
    props: &WallpaperPropsEntry,
) -> Result<Child, String> {
    let bin = find_frame_tools_bin()?;
    let fps = props
        .fps_override
        .unwrap_or(settings.target_fps)
        .clamp(10, 240);
    let volume = props.volume.unwrap_or(settings.master_volume).min(100);
    let lx = &settings.linux;

    let nice_val: Option<&str> = match lx.process_priority.as_str() {
        "below_normal" => Some("10"),
        "above_normal" => Some("-5"),
        _ if lx.high_priority_startup => Some("-5"),
        _ => None,
    };

    // Launch inside an independent transient systemd user scope when available so
    // KDE Plasma's `app-wallforge@*.service` cgroup teardown never kills the wallpaper
    // when the user quits the WallForge UI/tray app.
    let use_systemd_scope = Path::new("/usr/bin/systemd-run").is_file();
    let mut cmd = if use_systemd_scope {
        let mut c = Command::new("systemd-run");
        c.args(["--user", "--scope", "--quiet", "--"]);
        if let Some(n) = nice_val {
            c.args(["nice", "-n", n]).arg(&bin);
        } else {
            c.arg(&bin);
        }
        c
    } else if let Some(n) = nice_val {
        let mut c = Command::new("nice");
        c.args(["-n", n]).arg(&bin);
        c
    } else {
        Command::new(&bin)
    };

    cmd.arg("run-wallpaper")
        .arg(wallpaper_path)
        .arg("--fps")
        .arg(fps.to_string())
        .arg("--volume")
        .arg(volume.to_string());
    if settings.muted || volume == 0 {
        cmd.arg("--mute");
    }
    if settings.high_perf_gpu {
        cmd.arg("--high-perf");
    }
    if !settings.pause_on_fullscreen && !settings.pause_on_maximized {
        cmd.arg("--no-pause");
    }
    if lx.video_framework == "software" || !lx.video_hw_accel {
        cmd.args(["--backend", "software"]);
    }
    if let Some(mon) = monitor {
        cmd.arg("--monitor").arg(mon);
    }
    let gpu_pref = if lx.preferred_gpu.trim().is_empty() {
        "igpu"
    } else {
        lx.preferred_gpu.trim()
    };
    cmd.args(["--gpu", gpu_pref]);

    // Wire all Linux backend settings via environment variables read by frame-audio / desktop-host / render / video.
    cmd.env("FRAME_NO_TRAY", "1");
    cmd.env("FRAME_GPU_PREF", gpu_pref);
    if let Some(node) = resolve_drm_gpu_node(gpu_pref) {
        cmd.env("DRI_PRIME", &node.dri_prime);
        cmd.env("MESA_VK_DEVICE_SELECT", &node.mesa_vk_select);
        cmd.env("FRAME_VAAPI_DEVICE", &node.render_node);
        if node.mesa_vk_select.starts_with("1002:") {
            cmd.env("LIBVA_DRIVER_NAME", "radeonsi");
        }
    }
    cmd.env("RUST_LOG", &lx.log_level);
    cmd.env("FRAME_AUDIO_DEVICE", &lx.recording_device);
    cmd.env("FRAME_AUDIO_GAIN", lx.recording_volume.to_string());
    cmd.env("FRAME_AUDIO_THRESHOLD", lx.recording_threshold.to_string());
    if lx.reload_on_output_change {
        cmd.env("FRAME_AUDIO_RELOAD_ON_SINK_CHANGE", "1");
    }
    if !lx.plugin_pipewire_audio {
        cmd.env("FRAME_AUDIO_DISABLED", "1");
    }
    if !lx.media_integration_enabled || !lx.plugin_mpris_media {
        cmd.env("FRAME_MEDIA_DISABLED", "1");
    }
    if !lx.media_blocklist.is_empty() {
        cmd.env("FRAME_MEDIA_BLOCKLIST", lx.media_blocklist.join(","));
    }
    if lx.pause_on_vram_exhausted {
        cmd.env("FRAME_PAUSE_VRAM", "1");
    }
    if !lx.plugin_kwin_pause {
        cmd.env("FRAME_DISABLE_KWIN_PAUSE", "1");
    }
    cmd.env("FRAME_MSAA_SAMPLES", lx.msaa_samples.to_string());
    if lx.high_precision_timers {
        cmd.env("FRAME_HIGH_PRECISION_TIMERS", "1");
    }
    if lx.graphics_backend == "vulkan_no_cache" {
        cmd.env("FRAME_DISABLE_SHADER_CACHE", "1");
    }
    cmd.env("FRAME_VIDEO_FRAMEWORK", &lx.video_framework);
    cmd.env("FRAME_VIDEO_LOADING", &lx.video_loading);
    if !lx.webkit_flags.trim().is_empty() {
        cmd.env("FRAME_WEBKIT_FLAGS", lx.webkit_flags.trim());
    }

    cmd.process_group(0);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    cmd.spawn()
        .or_else(|_| {
            // Fallback without `nice` if negative niceness was denied by PAM limits.
            let mut fallback = Command::new(&bin);
            fallback
                .arg("run-wallpaper")
                .arg(wallpaper_path)
                .arg("--fps")
                .arg(fps.to_string())
                .arg("--volume")
                .arg(volume.to_string())
                .env("FRAME_NO_TRAY", "1")
                .process_group(0)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            fallback.spawn()
        })
        .map_err(|e| format!("failed to spawn `{}`: {e}", bin.display()))
}

fn stop_child(child: Option<Child>) {
    let Some(mut child) = child else {
        return;
    };
    let pid = child.id();
    let _ = Command::new("kill")
        .args(["-TERM", &pid.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    for _ in 0..20 {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn set_plasma_wallpaper_plugin(active: bool) {
    let plugin = if active {
        "io.github.wallforge.wallpaper"
    } else {
        "org.kde.image"
    };
    let script = format!(
        "var ds = desktops(); for (var i = 0; i < ds.length; i++) {{ ds[i].wallpaperPlugin = \"{plugin}\"; }}"
    );
    // Run and reap on a short-lived thread so `busctl` never leaves a `<defunct>` zombie.
    let _ = std::thread::Builder::new()
        .name("wallforge-plasma-set".into())
        .spawn(move || {
            let _ = Command::new("busctl")
                .args([
                    "--user",
                    "call",
                    "org.kde.plasmashell",
                    "/PlasmaShell",
                    "org.kde.PlasmaShell",
                    "evaluateScript",
                    "s",
                    &script,
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        });
}

fn find_frame_tools_bin() -> Result<PathBuf, String> {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join("frame-tools");
        if sibling.is_file() {
            return Ok(sibling);
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let local = PathBuf::from(home).join(".local/bin/frame-tools");
        if local.is_file() {
            return Ok(local);
        }
    }
    Ok(PathBuf::from("frame-tools"))
}

struct DrmGpuNode {
    render_node: String,
    dri_prime: String,
    mesa_vk_select: String,
    is_igpu: bool,
    vram_bytes: u64,
}

fn resolve_drm_gpu_node(pref: &str) -> Option<DrmGpuNode> {
    let pref_low = pref.trim().to_ascii_lowercase();
    if pref_low.is_empty() || pref_low == "auto" {
        return None;
    }

    let rd = std::fs::read_dir("/sys/class/drm").ok()?;
    let mut nodes: Vec<DrmGpuNode> = Vec::new();
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("renderD") {
            continue;
        }
        let dev_dir = entry.path().join("device");
        let vendor = std::fs::read_to_string(dev_dir.join("vendor"))
            .ok()
            .map(|s| s.trim().trim_start_matches("0x").to_ascii_lowercase())
            .unwrap_or_default();
        let device = std::fs::read_to_string(dev_dir.join("device"))
            .ok()
            .map(|s| s.trim().trim_start_matches("0x").to_ascii_lowercase())
            .unwrap_or_default();
        if vendor.is_empty() || device.is_empty() {
            continue;
        }
        let pci_slot = std::fs::canonicalize(&dev_dir)
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_default();
        let vram_bytes = std::fs::read_to_string(dev_dir.join("mem_info_vram_total"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        // Heuristic: Intel/AMD with <= 2 GiB carved UMA VRAM (or 0 reported VRAM) is iGPU;
        // NVIDIA or AMD with >= 4 GiB dedicated VRAM is dGPU.
        let is_igpu = match vendor.as_str() {
            "10de" => false,
            "8086" => vram_bytes < 3 * 1024 * 1024 * 1024,
            "1002" => vram_bytes > 0 && vram_bytes <= 2 * 1024 * 1024 * 1024,
            _ => false,
        };
        let dri_prime = if pci_slot.is_empty() {
            format!("pci-{vendor}_{device}")
        } else {
            format!("pci-{}", pci_slot.replace([':', '.'], "_"))
        };
        nodes.push(DrmGpuNode {
            render_node: format!("/dev/dri/{name}"),
            dri_prime,
            mesa_vk_select: format!("{vendor}:{device}!"),
            is_igpu,
            vram_bytes,
        });
    }

    if nodes.is_empty() {
        return None;
    }

    match pref_low.as_str() {
        "igpu" => nodes
            .iter()
            .position(|n| n.is_igpu)
            .or_else(|| {
                (nodes.len() > 1).then(|| {
                    nodes
                        .iter()
                        .enumerate()
                        .min_by_key(|(_, n)| n.vram_bytes)
                        .map(|(i, _)| i)
                        .unwrap_or(0)
                })
            })
            .map(|i| nodes.swap_remove(i)),
        "dgpu" => nodes
            .iter()
            .position(|n| !n.is_igpu)
            .or_else(|| {
                nodes
                    .iter()
                    .enumerate()
                    .max_by_key(|(_, n)| n.vram_bytes)
                    .map(|(i, _)| i)
            })
            .map(|i| nodes.swap_remove(i)),
        _ => None,
    }
}
