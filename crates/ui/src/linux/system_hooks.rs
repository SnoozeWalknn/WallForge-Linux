//! Real Linux / CachyOS / KDE Plasma 6 backend helpers for Pass 3 settings:
//! - AMD GPU VRAM exhaustion check (`/sys/class/drm/card*/device/mem_info_vram_*`)
//! - Linux application rule wildcard matching (`gamescope`, `steam_app_*`, `firefox`, `obs`)
//! - PipeWire audio source enumeration (`pactl list short sources`)
//! - KDE Plasma 6 accent color, desktop wallpaper, and lockscreen overrides
//! - Unix domain control socket (`$XDG_RUNTIME_DIR/frame-rust.sock`) for global hotkeys
//! - System sleep / hibernation watcher (`org.freedesktop.login1.Manager` / `ScreenSaver`)

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;

use frame_scene::LinuxAppRule;

/// Returns `(used_bytes, total_bytes)` from the highest-VRAM readable AMD DRM card (preferring
/// the discrete GPU on dual-GPU systems) without aborting on unreadable sysfs entries.
#[must_use]
pub fn read_amd_vram_usage() -> Option<(u64, u64)> {
    let entries = std::fs::read_dir("/sys/class/drm").ok()?;
    let mut best: Option<(u64, u64)> = None;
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
            && best.is_none_or(|(_, best_total)| total > best_total)
        {
            best = Some((used, total));
        }
    }
    best
}

/// Returns `true` when GPU VRAM usage is at or above `threshold_percent` (e.g. `90`).
#[must_use]
pub fn is_vram_exhausted(used: u64, total: u64, threshold_percent: u64) -> bool {
    if total == 0 {
        return false;
    }
    used.saturating_mul(100) >= total.saturating_mul(threshold_percent)
}

/// Case-insensitive wildcard glob matcher supporting `*` (e.g., `steam_app_*`, `gamescope`, `*obs*`).
#[must_use]
pub fn matches_app_pattern(pattern: &str, candidate: &str) -> bool {
    let p = pattern.trim().to_ascii_lowercase();
    let c = candidate.trim().to_ascii_lowercase();
    if p.is_empty() || c.is_empty() {
        return false;
    }
    glob_match(p.as_bytes(), c.as_bytes())
}

fn glob_match(pat: &[u8], txt: &[u8]) -> bool {
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ti = 0usize;

    while ti < txt.len() {
        if pi < pat.len() && (pat[pi] == b'?' || pat[pi] == txt[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < pat.len() && pat[pi] == b'*' {
            star_pi = Some(pi);
            pi += 1;
            star_ti = ti;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < pat.len() && pat[pi] == b'*' {
        pi += 1;
    }
    pi == pat.len()
}

/// Evaluates `rules` against currently running process names (for `"running"` condition rules).
#[must_use]
pub fn evaluate_running_app_rule(rules: &[LinuxAppRule], running_procs: &[String]) -> Option<String> {
    for rule in rules {
        if !rule.condition.eq_ignore_ascii_case("running") {
            continue;
        }
        if running_procs
            .iter()
            .any(|proc_name| matches_app_pattern(&rule.pattern, proc_name))
        {
            return Some(rule.action.clone());
        }
    }
    None
}

/// Lists short process names from `/proc/<pid>/comm` for `"running"` app-rule evaluation.
#[must_use]
pub fn list_running_process_names() -> Vec<String> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir("/proc") else {
        return out;
    };
    for entry in rd.flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        if let Ok(comm) = std::fs::read_to_string(entry.path().join("comm")) {
            let trimmed = comm.trim();
            if !trimmed.is_empty() {
                out.push(trimmed.to_string());
            }
        }
    }
    out
}

/// Lists available PipeWire / PulseAudio recording sources (`(device_id, label)`).
#[must_use]
pub fn list_audio_sources() -> Vec<(String, String)> {
    let mut out = vec![(
        "@DEFAULT_MONITOR@".to_string(),
        "Default Output Monitor (Auto)".to_string(),
    )];
    let Ok(res) = Command::new("pactl")
        .args(["list", "short", "sources"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return out;
    };
    if !res.status.success() {
        return out;
    }
    let text = String::from_utf8_lossy(&res.stdout);
    for line in text.lines() {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() >= 2 {
            let name = cols[1].trim();
            if !name.is_empty() {
                let label = if name.ends_with(".monitor") {
                    format!("Monitor: {}", name.trim_end_matches(".monitor"))
                } else {
                    format!("Input: {name}")
                };
                out.push((name.to_string(), label));
            }
        }
    }
    out
}

/// Applies the dominant average RGB color from `preview_path` to KDE Plasma 6's accent color.
pub fn apply_kde_accent_from_image(preview_path: &Path) {
    let Ok(out) = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(preview_path)
        .args([
            "-frames:v",
            "1",
            "-vf",
            "scale=1:1:flags=area",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "-",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return;
    };
    if out.stdout.len() < 3 {
        return;
    }
    let (r, g, b) = (out.stdout[0], out.stdout[1], out.stdout[2]);
    let rgb = format!("{r},{g},{b}");
    let _ = Command::new("kwriteconfig6")
        .args([
            "--file",
            "kdeglobals",
            "--group",
            "General",
            "--key",
            "AccentColor",
            &rgb,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Applies `preview_path` as KDE Plasma's static desktop backdrop (`plasma-apply-wallpaperimage`).
pub fn apply_kde_desktop_wallpaper(preview_path: &Path) {
    if !preview_path.is_file() {
        return;
    }
    let path = preview_path.to_path_buf();
    let _ = thread::Builder::new()
        .name("wallforge-plasma-bg".into())
        .spawn(move || {
            let _ = Command::new("plasma-apply-wallpaperimage")
                .arg(&path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        });
}

/// Applies `preview_path` as KDE Plasma 6's lockscreen image (`kscreenlockerrc`).
pub fn apply_kde_lockscreen_image(preview_path: &Path) {
    if !preview_path.is_file() {
        return;
    }
    let uri = format!("file://{}", preview_path.display());
    let _ = Command::new("kwriteconfig6")
        .args([
            "--file",
            "kscreenlockerrc",
            "--group",
            "Greeter",
            "--group",
            "Wallpaper",
            "--group",
            "org.kde.image",
            "--group",
            "General",
            "--key",
            "Image",
            &uri,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Returns `$XDG_RUNTIME_DIR/frame-rust.sock` (control socket for KDE global hotkeys / daemon).
#[must_use]
pub fn control_socket_path() -> PathBuf {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("frame-rust.sock")
}

/// Returns `true` if a live `frame-daemon` is accepting connections on `$XDG_RUNTIME_DIR/frame-rust.sock`.
#[must_use]
pub fn is_daemon_running() -> bool {
    UnixStream::connect(control_socket_path()).is_ok()
}

/// Sends a single newline-terminated IPC frame to `frame-daemon` over `$XDG_RUNTIME_DIR/frame-rust.sock`.
pub fn send_to_daemon(line: &str) {
    if let Ok(mut stream) = UnixStream::connect(control_socket_path()) {
        let _ = writeln!(stream, "{line}");
        let _ = stream.flush();
    }
}

/// Starts a non-blocking background Unix socket listener on `$XDG_RUNTIME_DIR/frame-rust.sock`
/// accepting `pause`, `mute`, `next`, `toggle-ui` commands for KDE Global Shortcuts.
pub fn start_control_socket() -> Option<Receiver<String>> {
    let path = control_socket_path();
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).ok()?;
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .name("frame-ipc-sock".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let reader = BufReader::new(stream);
                for line in reader.lines().map_while(Result::ok) {
                    let cmd = line.trim().to_ascii_lowercase();
                    if !cmd.is_empty() && tx.send(cmd).is_err() {
                        return;
                    }
                }
            }
        })
        .ok()?;
    Some(rx)
}

/// Queries whether the KDE screen locker / display sleep is currently active.
#[must_use]
pub fn is_display_asleep() -> bool {
    Command::new("busctl")
        .args([
            "--user",
            "call",
            "org.freedesktop.ScreenSaver",
            "/ScreenSaver",
            "org.freedesktop.ScreenSaver",
            "GetActive",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .is_some_and(|o| String::from_utf8_lossy(&o.stdout).contains("true"))
}

/// Detects the GPU name and Wayland compositor for the About tab.
#[must_use]
pub fn system_about_info() -> (String, String, bool) {
    let gpu = Command::new("lspci")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .find(|l| l.contains("VGA") || l.contains("3D controller"))
                .map(|l| {
                    l.split_once(": ")
                        .map(|(_, rhs)| rhs.trim().to_string())
                        .unwrap_or_else(|| l.to_string())
                })
        })
        .unwrap_or_else(|| "Vulkan GPU".to_string());

    let compositor = std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_else(|_| "Wayland".to_string())
        + " ("
        + &std::env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| "wayland".to_string())
        + ")";

    let openrgb_installed = Command::new("which")
        .arg("openrgb")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());

    (gpu, compositor, openrgb_installed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vram_exhaustion_threshold_works() {
        assert!(!is_vram_exhausted(8_000, 10_000, 90));
        assert!(is_vram_exhausted(9_000, 10_000, 90));
        assert!(is_vram_exhausted(9_500, 10_000, 90));
        assert!(!is_vram_exhausted(100, 0, 90));
    }

    #[test]
    fn app_rule_wildcard_matching_handles_steam_and_native_apps() {
        assert!(matches_app_pattern("steam_app_*", "steam_app_1091500"));
        assert!(matches_app_pattern("gamescope", "Gamescope"));
        assert!(matches_app_pattern("*obs*", "obs-studio"));
        assert!(!matches_app_pattern("firefox", "brave"));

        let rules = vec![LinuxAppRule {
            pattern: "steam_app_*".into(),
            condition: "running".into(),
            action: "stop".into(),
        }];
        let procs = vec!["bash".into(), "steam_app_1245620".into()];
        assert_eq!(evaluate_running_app_rule(&rules, &procs), Some("stop".into()));
    }
}
