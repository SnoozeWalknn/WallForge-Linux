//! Zero-subprocess 1 Hz Linux hardware telemetry provider (CPU load/temp + discrete GPU load/temp/VRAM).
//!
//! Reads directly from `/proc/stat`, `/sys/class/hwmon/` (`k10temp`), and `/sys/class/drm/card*/device/`.
//! Exposed to Shadertoy/Scene shaders (`uTelemetry`) and Web wallpapers (`window.frameTelemetry`).

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Latest 1 Hz hardware telemetry sample.
#[derive(Debug, Clone, Copy, Default)]
pub struct HardwareTelemetrySnapshot {
    /// CPU package utilization in `0.0..=1.0`.
    pub cpu_load: f32,
    /// CPU package temperature in Celsius (`k10temp` / `coretemp`).
    pub cpu_temp_c: f32,
    /// Discrete GPU utilization in `0.0..=1.0`.
    pub gpu_load: f32,
    /// Discrete GPU temperature in Celsius.
    pub gpu_temp_c: f32,
    /// Discrete GPU VRAM usage ratio in `0.0..=1.0`.
    pub gpu_vram_ratio: f32,
}

impl HardwareTelemetrySnapshot {
    /// Formats a safe read-only JS snippet updating `window.frameTelemetry` for Web wallpapers.
    #[must_use]
    pub fn to_web_js(&self) -> String {
        format!(
            "window.frameTelemetry = Object.freeze({{cpuLoad:{:.3},cpuTempC:{:.1},gpuLoad:{:.3},gpuTempC:{:.1},gpuVramRatio:{:.3}}});",
            self.cpu_load, self.cpu_temp_c, self.gpu_load, self.gpu_temp_c, self.gpu_vram_ratio
        )
    }
}

/// Background 1 Hz sysfs telemetry poller.
pub struct HardwareTelemetryMonitor {
    snapshot: Arc<Mutex<HardwareTelemetrySnapshot>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl HardwareTelemetryMonitor {
    /// Starts the 1 Hz sysfs telemetry monitor if `FRAME_TELEMETRY_ENABLED != "0"`.
    #[must_use]
    pub fn start() -> Self {
        let snapshot = Arc::new(Mutex::new(HardwareTelemetrySnapshot::default()));
        let stop = Arc::new(AtomicBool::new(false));
        if std::env::var("FRAME_TELEMETRY_ENABLED").is_ok_and(|v| v == "0") {
            return Self {
                snapshot,
                stop,
                worker: None,
            };
        }
        let snap_bg = Arc::clone(&snapshot);
        let stop_bg = Arc::clone(&stop);
        let worker = thread::Builder::new()
            .name("frame-hw-telemetry".into())
            .spawn(move || {
                let mut prev_cpu = read_proc_stat_totals();
                while !stop_bg.load(Ordering::Acquire) {
                    let cur_cpu = read_proc_stat_totals();
                    let cpu_load = compute_cpu_load(prev_cpu, cur_cpu);
                    prev_cpu = cur_cpu;

                    let cpu_temp_c = read_cpu_temp_c().unwrap_or(0.0);
                    let (gpu_load, gpu_temp_c, gpu_vram_ratio) = read_discrete_gpu_telemetry();

                    *snap_bg.lock().unwrap_or_else(PoisonError::into_inner) =
                        HardwareTelemetrySnapshot {
                            cpu_load,
                            cpu_temp_c,
                            gpu_load,
                            gpu_temp_c,
                            gpu_vram_ratio,
                        };

                    for _ in 0..10 {
                        if stop_bg.load(Ordering::Acquire) {
                            break;
                        }
                        thread::sleep(Duration::from_millis(100));
                    }
                }
            })
            .ok();
        Self {
            snapshot,
            stop,
            worker,
        }
    }

    /// Returns the latest telemetry sample.
    #[must_use]
    pub fn snapshot(&self) -> HardwareTelemetrySnapshot {
        *self.snapshot.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for HardwareTelemetryMonitor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
    }
}

fn read_proc_stat_totals() -> Option<(u64, u64)> {
    let text = fs::read_to_string("/proc/stat").ok()?;
    let line = text.lines().next()?;
    let nums: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .filter_map(|s| s.parse::<u64>().ok())
        .collect();
    if nums.len() < 4 {
        return None;
    }
    let idle = nums[3] + nums.get(4).copied().unwrap_or(0);
    let total: u64 = nums.iter().sum();
    Some((idle, total))
}

fn compute_cpu_load(prev: Option<(u64, u64)>, cur: Option<(u64, u64)>) -> f32 {
    let (Some((pi, pt)), Some((ci, ct))) = (prev, cur) else {
        return 0.0;
    };
    let dt = ct.saturating_sub(pt);
    let di = ci.saturating_sub(pi);
    if dt == 0 {
        return 0.0;
    }
    ((dt.saturating_sub(di)) as f32 / dt as f32).clamp(0.0, 1.0)
}

fn read_cpu_temp_c() -> Option<f32> {
    let rd = fs::read_dir("/sys/class/hwmon").ok()?;
    for entry in rd.flatten() {
        let p = entry.path();
        let name = fs::read_to_string(p.join("name")).unwrap_or_default();
        let n = name.trim();
        if n == "k10temp" || n == "coretemp" || n == "zenpower" {
            if let Ok(raw) = fs::read_to_string(p.join("temp1_input"))
                && let Ok(mc) = raw.trim().parse::<f32>()
            {
                return Some(mc / 1000.0);
            }
        }
    }
    None
}

fn read_discrete_gpu_telemetry() -> (f32, f32, f32) {
    let Ok(rd) = fs::read_dir("/sys/class/drm") else {
        return (0.0, 0.0, 0.0);
    };
    let mut best: Option<(u64, f32, f32, f32)> = None;
    for entry in rd.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if !name_str.starts_with("card") || name_str.contains('-') {
            continue;
        }
        let dev = entry.path().join("device");
        let total = fs::read_to_string(dev.join("mem_info_vram_total"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        let used = fs::read_to_string(dev.join("mem_info_vram_used"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        let busy = fs::read_to_string(dev.join("gpu_busy_percent"))
            .ok()
            .and_then(|s| s.trim().parse::<f32>().ok())
            .map(|p| (p / 100.0).clamp(0.0, 1.0))
            .unwrap_or(0.0);
        let temp = read_device_hwmon_temp(&dev).unwrap_or(0.0);
        let vram_ratio = if total > 0 {
            (used as f32 / total as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        if best.is_none_or(|(bt, _, _, _)| total > bt) {
            best = Some((total, busy, temp, vram_ratio));
        }
    }
    best.map(|(_, b, t, v)| (b, t, v)).unwrap_or((0.0, 0.0, 0.0))
}

fn read_device_hwmon_temp(dev: &Path) -> Option<f32> {
    let rd = fs::read_dir(dev.join("hwmon")).ok()?;
    for entry in rd.flatten() {
        if let Ok(raw) = fs::read_to_string(entry.path().join("temp1_input"))
            && let Ok(mc) = raw.trim().parse::<f32>()
        {
            return Some(mc / 1000.0);
        }
    }
    None
}
