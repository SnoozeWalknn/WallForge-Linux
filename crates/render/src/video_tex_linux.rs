//! Linux embedded MP4 `.tex` video texture decoder (`TEXB0004` with `is_video_mp4 == true`).
//!
//! Uses system `ffprobe` + `ffmpeg` on a background decode thread to stream scaled `RGBA8`
//! frames into a [`GpuTexture`] without blocking the Vulkan render thread or adding native C
//! codec build dependencies.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};

use crate::GpuContext;
use crate::texture::{GpuTexture, reduced_size};

static NEXT_VIDEO_TEX_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
struct SharedVideoState {
    /// Latest requested scene timestamp in seconds.
    requested_time: f32,
    /// `true` once `request_time` has been called at least once.
    started: bool,
    /// Pending decoded RGBA8 frame ready for `queue.write_texture`.
    ready_frame: Option<Vec<u8>>,
    /// Shutdown signal.
    stop: bool,
}

/// Background `ffmpeg`-backed decoder for embedded MP4 textures inside Wallpaper Engine scenes.
pub struct VideoTexturePlayer {
    width: u32,
    height: u32,
    shared: Arc<(Mutex<SharedVideoState>, Condvar)>,
    child_pid: Arc<Mutex<Option<u32>>>,
    temp_path: PathBuf,
    worker: Option<JoinHandle<()>>,
}

impl VideoTexturePlayer {
    /// Probes `mp4_bytes`, allocates a target [`GpuTexture`], and starts a background `ffmpeg`
    /// decode thread streaming looping `RGBA8` frames.
    pub fn from_mp4_bytes(
        gpu: &GpuContext,
        mp4_bytes: &[u8],
        flags_raw: u32,
        label: &str,
        max_dim: Option<u32>,
    ) -> Result<(Self, GpuTexture), String> {
        if mp4_bytes.is_empty() {
            return Err("embedded MP4 video texture is empty".into());
        }

        let seq = NEXT_VIDEO_TEX_ID.fetch_add(1, Ordering::Relaxed);
        let temp_path = std::env::temp_dir().join(format!(
            "frame-rust-vidtex-{}-{seq}.mp4",
            std::process::id()
        ));
        std::fs::write(&temp_path, mp4_bytes)
            .map_err(|e| format!("failed to write temp MP4 texture: {e}"))?;

        let (nat_w, nat_h, fps) = match probe_mp4_video(&temp_path) {
            Ok(info) => info,
            Err(err) => {
                let _ = std::fs::remove_file(&temp_path);
                return Err(err);
            }
        };

        let target = GpuTexture::video_target(gpu, nat_w, nat_h, flags_raw, label, max_dim);
        let (w, h) = reduced_size(nat_w.max(1), nat_h.max(1), max_dim);

        let shared = Arc::new((Mutex::new(SharedVideoState::default()), Condvar::new()));
        let child_pid = Arc::new(Mutex::new(None));

        let shared_bg = Arc::clone(&shared);
        let pid_bg = Arc::clone(&child_pid);
        let path_bg = temp_path.clone();

        let worker = thread::Builder::new()
            .name("frame-vidtex-ffmpeg".into())
            .spawn(move || {
                run_ffmpeg_worker(path_bg, w, h, fps, shared_bg, pid_bg);
            })
            .map_err(|e| {
                let _ = std::fs::remove_file(&temp_path);
                format!("failed to spawn video texture decode thread: {e}")
            })?;

        Ok((
            Self {
                width: w,
                height: h,
                shared,
                child_pid,
                temp_path,
                worker: Some(worker),
            },
            target,
        ))
    }

    /// Returns `true` after [`Self::request_time`] has been called at least once.
    #[must_use]
    pub fn has_started(&self) -> bool {
        self.shared
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .started
    }

    /// Signals the background decoder with the current scene timestamp.
    pub fn request_time(&self, time_sec: f32) {
        let mut guard = self
            .shared
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        guard.requested_time = time_sec;
        guard.started = true;
        self.shared.1.notify_one();
    }

    /// Uploads the latest decoded `RGBA8` frame (if any) into `target`.
    pub fn upload_ready(
        &self,
        gpu: &GpuContext,
        _encoder: &mut wgpu::CommandEncoder,
        target: &GpuTexture,
    ) {
        let frame = self
            .shared
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .ready_frame
            .take();
        let Some(rgba) = frame else {
            return;
        };
        let expected = (self.width as usize) * (self.height as usize) * 4;
        if rgba.len() != expected {
            return;
        }
        gpu.queue().write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &target.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(self.width * 4),
                rows_per_image: Some(self.height),
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
    }
}

impl Drop for VideoTexturePlayer {
    fn drop(&mut self) {
        {
            let mut guard = self
                .shared
                .0
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            guard.stop = true;
            self.shared.1.notify_all();
        }
        if let Some(pid) = self
            .child_pid
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            let _ = Command::new("kill")
                .args(["-TERM", &pid.to_string()])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
        let _ = std::fs::remove_file(&self.temp_path);
    }
}

fn run_ffmpeg_worker(
    path: PathBuf,
    width: u32,
    height: u32,
    fps: f32,
    shared: Arc<(Mutex<SharedVideoState>, Condvar)>,
    child_pid: Arc<Mutex<Option<u32>>>,
) {
    let frame_bytes = (width as usize) * (height as usize) * 4;
    let frame_dt = 1.0 / fps.clamp(5.0, 60.0);
    let scale_arg = format!("scale={width}:{height}:flags=bilinear");
    let stopped = AtomicBool::new(false);
    let vaapi_dev = std::env::var("FRAME_VAAPI_DEVICE")
        .ok()
        .filter(|s| !s.trim().is_empty() && Path::new(s.trim()).exists());

    // Try VA-API hardware decode first when a render node is configured, falling back cleanly
    // to software decode if the driver/codec rejects VA-API.
    let attempts: Vec<Option<String>> = match vaapi_dev {
        Some(dev) => vec![Some(dev), None],
        None => vec![None],
    };

    for attempt_vaapi in attempts {
        let mut cmd = Command::new("ffmpeg");
        cmd.args(["-v", "error"]);
        if let Some(ref dev) = attempt_vaapi {
            cmd.args(["-hwaccel", "vaapi", "-vaapi_device", dev]);
        }
        cmd.args(["-stream_loop", "-1", "-i"])
            .arg(&path)
            .args([
                "-an",
                "-sn",
                "-dn",
                "-vf",
                &scale_arg,
                "-pix_fmt",
                "rgba",
                "-f",
                "rawvideo",
                "-",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(err) => {
                tracing::warn!(error = %err, "failed to launch ffmpeg for embedded MP4 texture");
                return;
            }
        };

        *child_pid.lock().unwrap_or_else(PoisonError::into_inner) = Some(child.id());

        let mut decoded_any = false;
        if let Some(mut stdout) = child.stdout.take() {
            let mut decoded_time = -frame_dt;
            loop {
                let mut buf = vec![0u8; frame_bytes];
                if stdout.read_exact(&mut buf).is_err() {
                    break;
                }
                decoded_any = true;
                decoded_time += frame_dt;

                let mut guard = shared.0.lock().unwrap_or_else(PoisonError::into_inner);
                if guard.stop {
                    stopped.store(true, Ordering::Release);
                    break;
                }
                guard.ready_frame = Some(buf);

                // Pace decoding to the scene clock; block cleanly on the condvar while paused
                // (zero idle wakeups) and wake immediately on `request_time` or `Drop`.
                while !guard.stop && guard.started && decoded_time > guard.requested_time + frame_dt {
                    guard = shared
                        .1
                        .wait(guard)
                        .unwrap_or_else(PoisonError::into_inner);
                }
                if guard.stop {
                    stopped.store(true, Ordering::Release);
                    break;
                }
            }
        }

        let _ = child.kill();
        let _ = child.wait();
        *child_pid.lock().unwrap_or_else(PoisonError::into_inner) = None;

        if decoded_any || stopped.load(Ordering::Acquire) {
            break;
        }
        if attempt_vaapi.is_some() {
            tracing::info!("ffmpeg VA-API decode unavailable for embedded MP4; falling back to software");
        }
    }
}

/// Probes `(width, height, fps)` from an MP4 file using `ffprobe`.
pub(crate) fn probe_mp4_video(path: &Path) -> Result<(u32, u32, f32), String> {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,avg_frame_rate",
            "-of",
            "csv=p=0:s=,",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("failed to run ffprobe (install `ffmpeg`): {e}"))?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!("ffprobe failed on embedded MP4: {}", stderr.trim()));
    }
    parse_ffprobe_csv(&String::from_utf8_lossy(&out.stdout))
}

pub(crate) fn parse_ffprobe_csv(raw: &str) -> Result<(u32, u32, f32), String> {
    let line = raw
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .ok_or_else(|| "ffprobe returned no video stream metadata".to_string())?;
    let parts: Vec<&str> = line.split(',').collect();
    if parts.len() < 2 {
        return Err(format!("unexpected ffprobe output: `{line}`"));
    }
    let width = parts[0]
        .trim()
        .parse::<u32>()
        .map_err(|_| format!("invalid ffprobe width `{}`", parts[0]))?;
    let height = parts[1]
        .trim()
        .parse::<u32>()
        .map_err(|_| format!("invalid ffprobe height `{}`", parts[1]))?;
    let fps = parts
        .get(2)
        .and_then(|s| parse_fps_ratio(s.trim()))
        .unwrap_or(30.0);
    if width == 0 || height == 0 {
        return Err(format!("invalid MP4 dimensions {width}x{height}"));
    }
    Ok((width, height, fps))
}

fn parse_fps_ratio(s: &str) -> Option<f32> {
    if let Some((num, den)) = s.split_once('/') {
        let n = num.parse::<f32>().ok()?;
        let d = den.parse::<f32>().ok()?;
        if n > 0.0 && d > 0.0 {
            return Some(n / d);
        }
        return None;
    }
    s.parse::<f32>().ok().filter(|&v| v > 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ffprobe_csv_dimensions_and_fps() {
        assert_eq!(parse_ffprobe_csv("1920,1080,30000/1001\n").unwrap().0, 1920);
        assert_eq!(parse_ffprobe_csv("1920,1080,30000/1001\n").unwrap().1, 1080);
        let fps = parse_ffprobe_csv("1920,1080,30000/1001\n").unwrap().2;
        assert!((fps - 29.97).abs() < 0.05);
        assert_eq!(parse_ffprobe_csv("640,360,0/0").unwrap(), (640, 360, 30.0));
    }
}
