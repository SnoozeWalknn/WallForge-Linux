//! `frame-daemon`: Ultra-lightweight (~5 MB RSS) pure-Rust background service for Linux.
//!
//! Owns the KDE StatusNotifierItem tray icon (`ksni`), `frame-tools` wallpaper worker lifecycle,
//! `$XDG_RUNTIME_DIR/frame-rust.sock` IPC control server, playlist rotation timer, KWin 6
//! virtual-desktop switching, display sleep suspension, and Full-Kill Gaming Mode.
//! Spawns `frame-ui` / `wallforge` lazily on demand when the user opens the GUI.

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("frame-daemon is only supported on Linux.");
}

#[cfg(target_os = "linux")]
fn main() {
    linux_daemon::run();
}

#[cfg(target_os = "linux")]
mod linux_daemon {
    use std::collections::BTreeMap;
    use std::fs::{File, OpenOptions};
    use std::os::unix::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant, UNIX_EPOCH};

    use frame_daemon::desktops::start_virtual_desktop_watcher;
    use frame_daemon::gaming::{
        find_matching_gaming_process, is_gamemode_client_active, list_running_procs,
    };
    use frame_daemon::ipc::{DaemonCommand, daemon_socket_path, start_ipc_server};
    use frame_desktop_host::{SystemTrayIcon, TrayCommand};
    use frame_scene::AppSettings;
    use nix::fcntl::{Flock, FlockArg};
    use zbus::blocking::{Connection, Proxy};

    struct WorkerSlot {
        child: Option<Child>,
        path: PathBuf,
        recent_crashes: Vec<Instant>,
    }

    struct DaemonState {
        config_path: PathBuf,
        settings: AppSettings,
        workers: BTreeMap<String, WorkerSlot>,
        active_path: Option<PathBuf>,
        paused: bool,
        suspended_for_sleep: bool,
        sleep_resume_at: Option<Instant>,
        suspended_for_gaming: bool,
        gaming_resume_at: Option<Instant>,
        last_playlist_cycle: Instant,
        tray: Option<SystemTrayIcon>,
        ui_child: Option<Child>,
    }

    pub fn run() {
        tracing_subscriber::fmt()
            .with_target(false)
            .with_max_level(tracing::Level::INFO)
            .init();

        let _lock = match acquire_daemon_lock() {
            Ok(guard) => guard,
            Err(msg) => {
                tracing::info!("{msg}; exiting duplicate frame-daemon instance");
                return;
            }
        };

        let stop = Arc::new(AtomicBool::new(false));
        let stop_sig = Arc::clone(&stop);
        let _ = ctrlc::set_handler(move || {
            stop_sig.store(true, Ordering::Release);
        });

        let sock_path = daemon_socket_path();
        let ipc_rx = match start_ipc_server(&sock_path) {
            Ok(rx) => Some(rx),
            Err(err) => {
                tracing::warn!(error = %err, "failed to bind daemon IPC socket");
                None
            }
        };
        let vdesktop_rx = start_virtual_desktop_watcher();

        let config_path = AppSettings::default_path();
        let settings = AppSettings::load_or_default(&config_path).unwrap_or_default();
        let tray = SystemTrayIcon::new_with_ui("WallForge").ok();

        let mut state = DaemonState {
            config_path,
            settings,
            workers: BTreeMap::new(),
            active_path: None,
            paused: false,
            suspended_for_sleep: false,
            sleep_resume_at: None,
            suspended_for_gaming: false,
            gaming_resume_at: None,
            last_playlist_cycle: Instant::now(),
            tray,
            ui_child: None,
        };

        state.resume_saved_wallpaper();
        state.sync_tray_and_state_file();

        let mut last_system_poll = Instant::now();
        while !stop.load(Ordering::Acquire) {
            let tray_cmds: Vec<TrayCommand> = state
                .tray
                .as_mut()
                .map(SystemTrayIcon::poll_commands)
                .unwrap_or_default();
            for cmd in tray_cmds {
                match cmd {
                    TrayCommand::OpenUi => state.spawn_ui(),
                    TrayCommand::TogglePause => state.toggle_pause(),
                    TrayCommand::ToggleMute => state.toggle_mute(),
                    TrayCommand::Reload => state.reload_settings_and_workers(),
                    TrayCommand::NextWallpaper => state.advance_playlist(),
                    TrayCommand::Exit => {
                        stop.store(true, Ordering::Release);
                        break;
                    }
                }
            }

            if let Some(ref rx) = ipc_rx {
                while let Ok(cmd) = rx.try_recv() {
                    match cmd {
                        DaemonCommand::Apply { path, monitor } => {
                            state.settings = AppSettings::load_or_default(&state.config_path)
                                .unwrap_or_default();
                            state.apply_wallpaper(PathBuf::from(path), monitor.as_deref());
                        }
                        DaemonCommand::Stop => state.stop_all_workers(true),
                        DaemonCommand::TogglePause => state.toggle_pause(),
                        DaemonCommand::ToggleMute => state.toggle_mute(),
                        DaemonCommand::NextWallpaper => state.advance_playlist(),
                        DaemonCommand::ReloadSettings => state.reload_settings_and_workers(),
                        DaemonCommand::OpenUi => state.spawn_ui(),
                        DaemonCommand::Quit => {
                            stop.store(true, Ordering::Release);
                            break;
                        }
                    }
                }
            }

            if let Some(ref rx) = vdesktop_rx {
                let mut latest_uuid = None;
                while let Ok(uuid) = rx.try_recv() {
                    latest_uuid = Some(uuid);
                }
                if let Some(uuid) = latest_uuid
                    && state.settings.linux.per_desktop_enabled
                    && let Some(assigned) = state.settings.linux.per_desktop_wallpapers.get(&uuid)
                {
                    let target = PathBuf::from(assigned);
                    if target.exists() && state.active_path.as_deref() != Some(target.as_path()) {
                        tracing::info!(
                            desktop = %uuid,
                            path = %target.display(),
                            "switching per-virtual-desktop wallpaper"
                        );
                        state.apply_wallpaper(target, None);
                    }
                }
            }

            if last_system_poll.elapsed() >= Duration::from_secs(1) {
                last_system_poll = Instant::now();
                state.reap_children();
                state.poll_display_sleep();
                state.poll_gaming_mode();
                state.poll_playlist_timer();
            }

            std::thread::sleep(Duration::from_millis(50));
        }

        // Clean shutdown of UI & daemon socket; leave the active wallpaper running in its
        // independent systemd scope (users stop wallpapers explicitly with the Stop button).
        if let Some(mut ui) = state.ui_child.take() {
            let _ = ui.kill();
            let _ = ui.wait();
        }
        let _ = std::fs::remove_file(&sock_path);
        let _ = std::fs::remove_file(daemon_state_file());
    }

    impl DaemonState {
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
                // If a detached `frame-tools` worker is already alive from before a daemon
                // restart, adopt it instead of spawning a duplicate wallpaper process.
                if has_live_detached_worker() {
                    self.workers.insert(
                        "all".to_string(),
                        WorkerSlot {
                            child: None,
                            path: path.clone(),
                            recent_crashes: Vec::new(),
                        },
                    );
                    self.active_path = Some(path);
                    self.paused = false;
                    return;
                }
                let mon = (default_mon != "default").then_some(default_mon.as_str());
                self.apply_wallpaper(path, mon);
            }
        }

        fn apply_wallpaper(&mut self, path: PathBuf, monitor: Option<&str>) {
            let slot = monitor
                .filter(|m| !m.is_empty() && *m != "All Monitors" && *m != "default")
                .unwrap_or("all")
                .to_string();

            // Zero-respawn hot-swap fast path: when switching Scene -> Scene on the same slot,
            // reuse the live Wayland wlr-layer-shell surface + Vulkan VkDevice + swapchain!
            if slot == "all"
                && !self.paused
                && !self.suspended_for_gaming
                && !self.suspended_for_sleep
                && is_scene_wallpaper(&path)
                && let Some(existing) = self.workers.get_mut("all")
                && is_scene_wallpaper(&existing.path)
                && (existing
                    .child
                    .as_mut()
                    .is_some_and(|c| matches!(c.try_wait(), Ok(None)))
                    || has_live_detached_worker())
                && try_send_hot_swap(&path)
            {
                existing.path = path.clone();
                self.active_path = Some(path);
                self.last_playlist_cycle = Instant::now();
                self.sync_tray_and_state_file();
                return;
            }

            if slot == "all" {
                self.stop_all_workers(false);
            } else if let Some(mut prev) = self.workers.remove(&slot) {
                kill_child(prev.child.take());
            }

            let mon_arg = (slot != "all").then_some(slot.as_str());
            match spawn_frame_tools(&path, mon_arg, &self.settings) {
                Ok(child) => {
                    record_worker_pid(child.id());
                    set_plasma_plugin(true);
                    self.workers.insert(
                        slot,
                        WorkerSlot {
                            child: Some(child),
                            path: path.clone(),
                            recent_crashes: Vec::new(),
                        },
                    );
                    self.active_path = Some(path);
                    self.paused = false;
                    self.suspended_for_sleep = false;
                    self.sleep_resume_at = None;
                    self.suspended_for_gaming = false;
                    self.gaming_resume_at = None;
                    self.last_playlist_cycle = Instant::now();
                    self.sync_tray_and_state_file();
                }
                Err(err) => {
                    tracing::error!(error = %err, "frame-daemon failed to spawn frame-tools");
                }
            }
        }

        fn stop_all_workers(&mut self, clear_active: bool) {
            for w in self.workers.values_mut() {
                kill_child(w.child.take());
            }
            stop_detached_workers();
            let _ = std::fs::remove_file(hot_swap_socket_path());
            if clear_active {
                self.workers.clear();
                self.active_path = None;
                self.paused = false;
                set_plasma_plugin(false);
                self.sync_tray_and_state_file();
            }
        }

        fn toggle_pause(&mut self) {
            if self.workers.is_empty() {
                return;
            }
            if self.paused {
                self.paused = false;
                if !self.suspended_for_gaming && !self.suspended_for_sleep {
                    self.respawn_all();
                }
            } else {
                self.paused = true;
                self.stop_all_workers(false);
            }
            self.sync_tray_and_state_file();
        }

        fn toggle_mute(&mut self) {
            self.settings.muted = !self.settings.muted;
            let _ = self.settings.save(&self.config_path);
            if !self.paused && !self.suspended_for_gaming && !self.suspended_for_sleep {
                self.respawn_all();
            }
            self.sync_tray_and_state_file();
        }

        fn reload_settings_and_workers(&mut self) {
            self.settings = AppSettings::load_or_default(&self.config_path).unwrap_or_default();
            if !self.paused && !self.suspended_for_gaming && !self.suspended_for_sleep {
                self.respawn_all();
            }
            self.sync_tray_and_state_file();
        }

        fn respawn_all(&mut self) {
            self.stop_all_workers(false);
            for (slot, w) in &mut self.workers {
                let mon = (slot != "all").then_some(slot.as_str());
                if let Ok(child) = spawn_frame_tools(&w.path, mon, &self.settings) {
                    record_worker_pid(child.id());
                    w.child = Some(child);
                }
            }
            if !self.workers.is_empty() {
                set_plasma_plugin(true);
            }
        }

        fn poll_display_sleep(&mut self) {
            if self.settings.linux.on_display_asleep != "stop" || self.workers.is_empty() {
                return;
            }
            let asleep = is_screensaver_active();
            if asleep && !self.suspended_for_sleep {
                self.suspended_for_sleep = true;
                self.sleep_resume_at = None;
                self.stop_all_workers(false);
            } else if !asleep && self.suspended_for_sleep {
                if self.settings.linux.safe_start_after_hibernation {
                    if self.sleep_resume_at.is_none() {
                        self.sleep_resume_at = Some(Instant::now() + Duration::from_secs(2));
                    }
                } else {
                    self.suspended_for_sleep = false;
                    if !self.paused && !self.suspended_for_gaming {
                        self.respawn_all();
                    }
                }
            }
            if let Some(at) = self.sleep_resume_at
                && Instant::now() >= at
            {
                self.sleep_resume_at = None;
                self.suspended_for_sleep = false;
                if !self.paused && !self.suspended_for_gaming {
                    self.respawn_all();
                }
            }
        }

        fn poll_gaming_mode(&mut self) {
            if !self.settings.linux.gaming_mode_enabled
                || self.settings.linux.gaming_mode_processes.is_empty()
                || self.workers.is_empty()
            {
                return;
            }
            let procs = list_running_procs();
            let wants_gamemode = self
                .settings
                .linux
                .gaming_mode_processes
                .iter()
                .any(|p| p.trim().eq_ignore_ascii_case("gamemoded"));
            let active_reason: Option<String> = find_matching_gaming_process(
                &self.settings.linux.gaming_mode_processes,
                &procs,
            )
            .map(ToString::to_string)
            .or_else(|| {
                (wants_gamemode && is_gamemode_client_active())
                    .then(|| "gamemode(ClientCount>0)".to_string())
            });

            if let Some(reason) = active_reason {
                self.gaming_resume_at = None;
                if !self.suspended_for_gaming {
                    tracing::info!(
                        trigger = %reason,
                        "Gaming Mode active: stopping wallpaper worker to free 100% GPU/iGPU"
                    );
                    self.stop_all_workers(false);
                    self.suspended_for_gaming = true;
                }
            } else if self.suspended_for_gaming {
                match self.gaming_resume_at {
                    None => {
                        self.gaming_resume_at = Some(Instant::now() + Duration::from_secs(2));
                    }
                    Some(at) if Instant::now() >= at => {
                        self.gaming_resume_at = None;
                        self.suspended_for_gaming = false;
                        if !self.paused && !self.suspended_for_sleep {
                            tracing::info!("Gaming Mode ended: resuming wallpaper worker");
                            self.respawn_all();
                        }
                    }
                    _ => {}
                }
            }
        }

        fn poll_playlist_timer(&mut self) {
            if self.paused || self.suspended_for_gaming || self.suspended_for_sleep {
                return;
            }
            let pl_path = playlist_json_path();
            let Ok(text) = std::fs::read_to_string(&pl_path) else {
                return;
            };
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
                return;
            };
            let mins = v.get("intervalMins").and_then(|x| x.as_u64()).unwrap_or(0);
            if mins == 0 {
                return;
            }
            if self.last_playlist_cycle.elapsed() >= Duration::from_secs(mins * 60) {
                self.advance_playlist();
            }
        }

        fn advance_playlist(&mut self) {
            let pl_path = playlist_json_path();
            let Ok(text) = std::fs::read_to_string(&pl_path) else {
                return;
            };
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
                return;
            };
            let items: Vec<String> = v
                .get("items")
                .and_then(|a| a.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(ToString::to_string))
                        .filter(|p| Path::new(p).exists())
                        .collect()
                })
                .unwrap_or_default();
            if items.is_empty() {
                return;
            }
            let order = v
                .get("order")
                .and_then(|x| x.as_str())
                .unwrap_or("sequential");
            let cur = self
                .active_path
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned());
            let next = if order.eq_ignore_ascii_case("random") && items.len() > 1 {
                let seed = std::time::SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_nanos() as usize)
                    .unwrap_or(1);
                let mut idx = seed % items.len();
                if cur.as_deref() == Some(items[idx].as_str()) {
                    idx = (idx + 1) % items.len();
                }
                PathBuf::from(&items[idx])
            } else {
                let next_idx = cur
                    .as_deref()
                    .and_then(|c| items.iter().position(|p| p == c))
                    .map(|i| (i + 1) % items.len())
                    .unwrap_or(0);
                PathBuf::from(&items[next_idx])
            };
            self.apply_wallpaper(next, None);
        }

        fn spawn_ui(&mut self) {
            if let Some(ref mut child) = self.ui_child
                && matches!(child.try_wait(), Ok(None))
            {
                return;
            }
            let ui_bin = find_sibling_bin("wallforge")
                .or_else(|| find_sibling_bin("frame-rust"))
                .unwrap_or_else(|| PathBuf::from("wallforge"));
            match Command::new(ui_bin)
                .arg("--daemon-client")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                Ok(c) => self.ui_child = Some(c),
                Err(err) => tracing::warn!(error = %err, "failed to launch UI on demand"),
            }
        }

        fn reap_children(&mut self) {
            if let Some(ref mut ui) = self.ui_child
                && matches!(ui.try_wait(), Ok(Some(_)))
            {
                self.ui_child = None;
            }
            let can_restart = !self.paused
                && !self.suspended_for_gaming
                && !self.suspended_for_sleep
                && self.settings.linux.restart_after_crash;
            let now = Instant::now();
            for (slot, w) in &mut self.workers {
                let crashed = if let Some(ref mut c) = w.child {
                    match c.try_wait() {
                        Ok(Some(status)) => {
                            w.child = None;
                            !status.success()
                        }
                        _ => false,
                    }
                } else {
                    false
                };
                if crashed && can_restart {
                    w.recent_crashes
                        .retain(|t| now.duration_since(*t) <= Duration::from_secs(15));
                    w.recent_crashes.push(now);
                    if self.settings.linux.crash_protection && w.recent_crashes.len() >= 3 {
                        tracing::warn!(
                            wallpaper = %w.path.display(),
                            "crash-loop guard tripped (3 crashes in 15s); halting auto-restart"
                        );
                        continue;
                    }
                    let mon = (slot != "all").then_some(slot.as_str());
                    if let Ok(child) = spawn_frame_tools(&w.path, mon, &self.settings) {
                        record_worker_pid(child.id());
                        w.child = Some(child);
                    }
                }
            }
        }

        fn sync_tray_and_state_file(&mut self) {
            let active_name = self
                .active_path
                .as_deref()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or("Idle");
            let tip = format!("WallForge — {active_name}");
            if let Some(ref mut tray) = self.tray {
                tray.update_status(self.paused, self.settings.muted, &tip);
            }
            let by_mon: BTreeMap<String, String> = self
                .workers
                .iter()
                .map(|(k, w)| (k.clone(), w.path.to_string_lossy().into_owned()))
                .collect();
            let payload = serde_json::json!({
                "activePath": self.active_path.as_ref().map(|p| p.to_string_lossy().into_owned()),
                "activeByMonitor": by_mon,
                "paused": self.paused,
            });
            let path = daemon_state_file();
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let tmp = path.with_extension("tmp");
            if std::fs::write(&tmp, payload.to_string()).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        }
    }

    fn acquire_daemon_lock() -> Result<Flock<File>, String> {
        let base = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let lock_path = base.join("frame-daemon.lock");
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&lock_path)
            .map_err(|e| format!("failed to open {}: {e}", lock_path.display()))?;
        Flock::lock(file, FlockArg::LockExclusiveNonblock)
            .map_err(|_| format!("another frame-daemon holds {}", lock_path.display()))
    }

    fn find_sibling_bin(name: &str) -> Option<PathBuf> {
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            let p = dir.join(name);
            if p.is_file() {
                return Some(p);
            }
        }
        std::env::var_os("HOME")
            .map(|h| PathBuf::from(h).join(".local/bin").join(name))
            .filter(|p| p.is_file())
    }

    fn config_dir() -> PathBuf {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(std::env::temp_dir);
        base.join("frame-rust")
    }

    fn daemon_state_file() -> PathBuf {
        let base = std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
            .unwrap_or_else(std::env::temp_dir);
        base.join("frame-rust").join("daemon_state.json")
    }

    fn worker_pids_file() -> PathBuf {
        let base = std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
            .unwrap_or_else(std::env::temp_dir);
        base.join("frame-rust").join("worker.pids")
    }

    fn is_frame_tools_pid(pid: u32) -> bool {
        std::fs::read(format!("/proc/{pid}/cmdline"))
            .map(|b| String::from_utf8_lossy(&b).contains("frame-tools"))
            .unwrap_or(false)
    }

    fn read_live_detached_pids() -> Vec<u32> {
        std::fs::read_to_string(worker_pids_file())
            .unwrap_or_default()
            .lines()
            .filter_map(|l| l.trim().parse::<u32>().ok())
            .filter(|&pid| is_frame_tools_pid(pid))
            .collect()
    }

    fn has_live_detached_worker() -> bool {
        !read_live_detached_pids().is_empty()
    }

    fn record_worker_pid(pid: u32) {
        let path = worker_pids_file();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut pids = read_live_detached_pids();
        if !pids.contains(&pid) {
            pids.push(pid);
        }
        let content: String = pids.iter().map(|p| format!("{p}\n")).collect();
        let _ = std::fs::write(path, content);
    }

    fn stop_detached_workers() {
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

    fn hot_swap_socket_path() -> PathBuf {
        let base = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        base.join("frame-worker.sock")
    }

    fn is_scene_wallpaper(path: &Path) -> bool {
        if path.join("scene.pkg").is_file() || path.join("scene.json").is_file() {
            return true;
        }
        if let Ok(text) = std::fs::read_to_string(path.join("project.json"))
            && let Ok(v) = serde_json::from_str::<serde_json::Value>(&text)
            && let Some(t) = v.get("type").and_then(|x| x.as_str())
        {
            return t.eq_ignore_ascii_case("scene");
        }
        false
    }

    fn try_send_hot_swap(path: &Path) -> bool {
        use std::io::Write;
        use std::os::unix::net::UnixStream;
        let Ok(mut stream) = UnixStream::connect(hot_swap_socket_path()) else {
            return false;
        };
        let _ = stream.set_write_timeout(Some(Duration::from_millis(200)));
        writeln!(stream, "swap {}", path.display()).is_ok() && stream.flush().is_ok()
    }

    fn playlist_json_path() -> PathBuf {
        config_dir().join("playlists.json")
    }

    fn lookup_wallpaper_overrides(path: &Path) -> (Option<u32>, Option<u8>) {
        let props_path = config_dir().join("wallpaper_props.json");
        let Ok(text) = std::fs::read_to_string(props_path) else {
            return (None, None);
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
            return (None, None);
        };
        let key = path.to_string_lossy();
        let entry = v.get("byPath").and_then(|m| m.get(key.as_ref()));
        let fps = entry
            .and_then(|e| e.get("fpsOverride"))
            .and_then(|x| x.as_u64())
            .map(|x| x as u32);
        let vol = entry
            .and_then(|e| e.get("volume"))
            .and_then(|x| x.as_u64())
            .map(|x| x.min(100) as u8);
        (fps, vol)
    }

    struct DrmGpuNode {
        render_node: String,
        dri_prime: String,
        mesa_vk_select: String,
        is_amd: bool,
        is_igpu: bool,
        vram_bytes: u64,
    }

    fn resolve_drm_gpu_node(pref: &str) -> Option<DrmGpuNode> {
        let pref_low = pref.trim().to_ascii_lowercase();
        if pref_low.is_empty() || pref_low == "auto" {
            return None;
        }
        let rd = std::fs::read_dir("/sys/class/drm").ok()?;
        let mut nodes = Vec::new();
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
                is_amd: vendor == "1002",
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

    fn spawn_frame_tools(
        path: &Path,
        monitor: Option<&str>,
        settings: &AppSettings,
    ) -> Result<Child, String> {
        let bin = find_sibling_bin("frame-tools").unwrap_or_else(|| PathBuf::from("frame-tools"));
        let lx = &settings.linux;
        let (fps_ov, vol_ov) = lookup_wallpaper_overrides(path);
        let fps = fps_ov.unwrap_or(settings.target_fps).clamp(10, 240);
        let volume = vol_ov.unwrap_or(settings.master_volume).min(100);
        let gpu_pref = if lx.preferred_gpu.trim().is_empty() {
            "igpu"
        } else {
            lx.preferred_gpu.trim()
        };

        let nice_val: Option<&str> = match lx.process_priority.as_str() {
            "below_normal" => Some("10"),
            "above_normal" => Some("-5"),
            _ if lx.high_priority_startup => Some("-5"),
            _ => None,
        };

        let use_scope = Path::new("/usr/bin/systemd-run").is_file();
        let mut cmd = if use_scope {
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
            .arg(path)
            .arg("--fps")
            .arg(fps.to_string())
            .arg("--volume")
            .arg(volume.to_string())
            .args(["--gpu", gpu_pref]);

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

        // Propagate full GPU/VA-API/audio/media/renderer environment BEFORE exec() so libEGL,
        // libvulkan, libva, and WebKit2GTK all initialize on the chosen iGPU render node.
        cmd.env("FRAME_NO_TRAY", "1");
        if monitor.is_none() {
            cmd.env("FRAME_HOT_SWAP_SOCK", hot_swap_socket_path());
        }
        cmd.env("FRAME_GPU_PREF", gpu_pref);
        if let Some(node) = resolve_drm_gpu_node(gpu_pref) {
            cmd.env("DRI_PRIME", &node.dri_prime);
            cmd.env("MESA_VK_DEVICE_SELECT", &node.mesa_vk_select);
            cmd.env("FRAME_VAAPI_DEVICE", &node.render_node);
            if node.is_amd {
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
        cmd.env(
            "FRAME_ADAPTIVE_FPS",
            if lx.adaptive_fps_enabled { "1" } else { "0" },
        );
        cmd.env("FRAME_IDLE_FPS", lx.adaptive_idle_fps.to_string());
        cmd.env(
            "FRAME_IDLE_DELAY_SECS",
            lx.adaptive_idle_delay_secs.to_string(),
        );
        cmd.env("FRAME_TRANSITION_MODE", &lx.transition_mode);
        cmd.env(
            "FRAME_TRANSITION_MS",
            lx.transition_duration_ms.min(1000).to_string(),
        );
        cmd.env(
            "FRAME_TELEMETRY_ENABLED",
            if lx.plugin_hardware_telemetry { "1" } else { "0" },
        );
        if lx.pause_on_vram_exhausted {
            cmd.env("FRAME_PAUSE_VRAM", "1");
        }
        if !lx.plugin_kwin_pause {
            cmd.env("FRAME_DISABLE_KWIN_PAUSE", "1");
        }

        cmd.process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        cmd.spawn().map_err(|e| format!("spawn frame-tools failed: {e}"))
    }

    fn is_screensaver_active() -> bool {
        let Ok(conn) = Connection::session() else {
            return false;
        };
        Proxy::new(
            &conn,
            "org.freedesktop.ScreenSaver",
            "/ScreenSaver",
            "org.freedesktop.ScreenSaver",
        )
        .and_then(|p| p.call::<_, _, bool>("GetActive", &()))
        .unwrap_or(false)
    }

    fn kill_child(child: Option<Child>) {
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

    fn set_plasma_plugin(active: bool) {
        let plugin = if active {
            "io.github.wallforge.wallpaper"
        } else {
            "org.kde.image"
        };
        let script = format!(
            "var ds = desktops(); for (var i = 0; i < ds.length; i++) {{ ds[i].wallpaperPlugin = \"{plugin}\"; }}"
        );
        let _ = std::thread::spawn(move || {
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
}
