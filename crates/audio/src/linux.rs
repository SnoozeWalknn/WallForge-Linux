//! Linux audio reactivity (PipeWire-Pulse default-sink monitor loopback), other-app audio
//! detection (`pactl list sink-inputs`), and MPRIS2 media session monitoring (`zbus`).
//!
//! Keeps the exact public type names and method signatures of the Windows `WasapiLoopbackCapture`,
//! `OtherAudioMonitor`, and `SmtcMediaMonitor` so `frame-tools` and `frame-render` stay platform-agnostic.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use zbus::blocking::fdo::DBusProxy;
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::OwnedValue;

use crate::fft::{AudioSpectrumSnapshot, SpectrumAnalyzer};
use crate::media::{
    MediaMetadataSnapshot, MediaPlaybackState, MediaSourceFilter, MediaTransportCommand,
};

const CAPTURE_SAMPLE_RATE: u32 = 48_000;
/// 512 stereo f32 frames (~10.7 ms @ 48 kHz) = 4096 bytes per read.
const CHUNK_FLOATS: usize = 512 * 2;
const CHUNK_BYTES: usize = CHUNK_FLOATS * std::mem::size_of::<f32>();

/// PipeWire-Pulse default-sink monitor loopback feeding stereo PCM into [`SpectrumAnalyzer`].
pub struct WasapiLoopbackCapture {
    snapshot: Arc<Mutex<AudioSpectrumSnapshot>>,
    paused: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    wake: Arc<(Mutex<()>, Condvar)>,
    child_pid: Arc<Mutex<Option<u32>>>,
    sink_watch_pid: Arc<Mutex<Option<u32>>>,
    worker: Option<JoinHandle<()>>,
}

impl WasapiLoopbackCapture {
    /// Starts background loopback capture from `@DEFAULT_MONITOR@` via `parecord`.
    /// Falls back gracefully to silence if PipeWire-Pulse / `parecord` is unavailable.
    #[must_use]
    pub fn start() -> Self {
        let snapshot = Arc::new(Mutex::new(AudioSpectrumSnapshot::SILENT));
        let paused = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let wake = Arc::new((Mutex::new(()), Condvar::new()));
        let child_pid = Arc::new(Mutex::new(None));
        let sink_watch_pid = Arc::new(Mutex::new(None));

        if std::env::var("FRAME_AUDIO_DISABLED").is_ok_and(|v| v == "1") {
            return Self {
                snapshot,
                paused,
                stop,
                wake,
                child_pid,
                sink_watch_pid,
                worker: None,
            };
        }

        let snap_bg = Arc::clone(&snapshot);
        let paused_bg = Arc::clone(&paused);
        let stop_bg = Arc::clone(&stop);
        let wake_bg = Arc::clone(&wake);
        let pid_bg = Arc::clone(&child_pid);
        let sink_pid_bg = Arc::clone(&sink_watch_pid);

        let worker = thread::Builder::new()
            .name("frame-audio-loopback".into())
            .spawn(move || {
                run_loopback_worker(snap_bg, paused_bg, stop_bg, wake_bg, pid_bg, sink_pid_bg);
            })
            .ok();

        Self {
            snapshot,
            paused,
            stop,
            wake,
            child_pid,
            sink_watch_pid,
            worker,
        }
    }

    /// Pauses or resumes spectrum processing. Terminates `parecord` while paused so idle
    /// PipeWire capture uses 0% CPU, and respawns it on resume.
    pub fn set_paused(&self, paused: bool) {
        let prev = self.paused.swap(paused, Ordering::AcqRel);
        if paused {
            let mut guard = self
                .snapshot
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            *guard = AudioSpectrumSnapshot::SILENT;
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
        } else if prev {
            self.wake.1.notify_all();
        }
    }

    /// Returns the latest stereo 64-band FFT spectrum snapshot.
    #[must_use]
    pub fn snapshot(&self) -> AudioSpectrumSnapshot {
        *self
            .snapshot
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Stops loopback capture and terminates both `parecord` and `pactl subscribe` cleanly.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.wake.1.notify_all();
        for lock in [&self.child_pid, &self.sink_watch_pid] {
            if let Some(pid) = lock.lock().unwrap_or_else(PoisonError::into_inner).take() {
                let _ = Command::new("kill")
                    .args(["-TERM", &pid.to_string()])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
        }
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
    }
}

impl Drop for WasapiLoopbackCapture {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run_loopback_worker(
    snapshot: Arc<Mutex<AudioSpectrumSnapshot>>,
    paused: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    wake: Arc<(Mutex<()>, Condvar)>,
    child_pid: Arc<Mutex<Option<u32>>>,
    sink_watch_pid: Arc<Mutex<Option<u32>>>,
) {
    let mut analyzer = SpectrumAnalyzer::new(CAPTURE_SAMPLE_RATE);
    let mut raw = vec![0u8; CHUNK_BYTES];
    let mut samples = vec![0.0f32; CHUNK_FLOATS];

    let device = std::env::var("FRAME_AUDIO_DEVICE")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "@DEFAULT_MONITOR@".to_string());
    let gain = std::env::var("FRAME_AUDIO_GAIN")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
        .map(|v| (v / 100.0).clamp(0.0, 2.0))
        .unwrap_or(1.0);
    let threshold = std::env::var("FRAME_AUDIO_THRESHOLD")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
        .map(|v| (v / 100.0).clamp(0.0, 1.0) * 0.15)
        .unwrap_or(0.0);
    let reload_on_sink = std::env::var("FRAME_AUDIO_RELOAD_ON_SINK_CHANGE")
        .is_ok_and(|v| v == "1");

    // Optional `pactl subscribe` watcher that restarts `parecord` when the default sink changes.
    if reload_on_sink {
        let stop_sub = Arc::clone(&stop);
        let pid_sub = Arc::clone(&child_pid);
        let sink_pid_sub = Arc::clone(&sink_watch_pid);
        let _ = thread::Builder::new()
            .name("frame-audio-sink-watch".into())
            .spawn(move || {
                if let Ok(mut sub) = Command::new("pactl")
                    .arg("subscribe")
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn()
                {
                    *sink_pid_sub.lock().unwrap_or_else(PoisonError::into_inner) = Some(sub.id());
                    if let Some(out) = sub.stdout.take() {
                        for line in BufReader::new(out).lines().map_while(Result::ok) {
                            if stop_sub.load(Ordering::Acquire) {
                                break;
                            }
                            if line.contains("on server")
                                && let Some(pid) = *pid_sub.lock().unwrap_or_else(PoisonError::into_inner)
                            {
                                let _ = Command::new("kill")
                                    .args(["-TERM", &pid.to_string()])
                                    .stdin(Stdio::null())
                                    .stdout(Stdio::null())
                                    .stderr(Stdio::null())
                                    .status();
                            }
                        }
                    }
                    let _ = sub.kill();
                    let _ = sub.wait();
                    *sink_pid_sub.lock().unwrap_or_else(PoisonError::into_inner) = None;
                }
            });
    }

    let device_arg = format!("--device={device}");

    while !stop.load(Ordering::Acquire) {
        // Block at 0% CPU while paused instead of keeping `parecord` open.
        if paused.load(Ordering::Acquire) {
            let mut g = wake.0.lock().unwrap_or_else(PoisonError::into_inner);
            while paused.load(Ordering::Acquire) && !stop.load(Ordering::Acquire) {
                g = wake.1.wait(g).unwrap_or_else(PoisonError::into_inner);
            }
            continue;
        }

        let mut child = match Command::new("parecord")
            .args([
                device_arg.as_str(),
                "--rate=48000",
                "--channels=2",
                "--format=float32le",
                "--raw",
                "--latency-msec=20",
                "--client-name=frame-rust",
                "--stream-name=audio-spectrum",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(c) => c,
            Err(err) => {
                tracing::debug!(error = %err, "parecord unavailable; loopback reporting silence");
                return;
            }
        };

        *child_pid.lock().unwrap_or_else(PoisonError::into_inner) = Some(child.id());

        if let Some(mut stdout) = child.stdout.take() {
            while !stop.load(Ordering::Acquire) {
                match stdout.read_exact(&mut raw) {
                    Ok(()) => {
                        if paused.load(Ordering::Acquire) {
                            let decayed = analyzer.decay_silence();
                            *snapshot.lock().unwrap_or_else(PoisonError::into_inner) = decayed;
                            continue;
                        }
                        let mut chunk_peak = 0.0f32;
                        for (dst, chunk) in samples.iter_mut().zip(raw.chunks_exact(4)) {
                            let s = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]])
                                * gain;
                            chunk_peak = chunk_peak.max(s.abs());
                            *dst = s;
                        }
                        let next = if chunk_peak < threshold {
                            analyzer.decay_silence()
                        } else {
                            analyzer.push_stereo(&samples);
                            analyzer.compute_snapshot()
                        };
                        *snapshot.lock().unwrap_or_else(PoisonError::into_inner) = next;
                    }
                    Err(_) => break,
                }
            }
        }

        let _ = child.kill();
        let _ = child.wait();
        *child_pid.lock().unwrap_or_else(PoisonError::into_inner) = None;

        if !stop.load(Ordering::Acquire) && !paused.load(Ordering::Acquire) {
            *snapshot.lock().unwrap_or_else(PoisonError::into_inner) =
                AudioSpectrumSnapshot::SILENT;
            thread::sleep(Duration::from_millis(500));
        }
    }
}

/// Detects whether any other application is actively playing audio via event-driven
/// `pactl subscribe` (0 idle wakeups).
pub struct OtherAudioMonitor {
    playing: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    sub_pid: Arc<Mutex<Option<u32>>>,
    worker: Option<JoinHandle<()>>,
}

impl OtherAudioMonitor {
    /// Starts monitoring for active audio playback from other applications.
    #[must_use]
    pub fn start() -> Self {
        Self::start_ignoring(Vec::new())
    }

    /// Starts monitoring while ignoring process names listed in `ignored`.
    #[must_use]
    pub fn start_ignoring(ignored: Vec<String>) -> Self {
        let playing = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let sub_pid = Arc::new(Mutex::new(None));
        let playing_bg = Arc::clone(&playing);
        let stop_bg = Arc::clone(&stop);
        let sub_pid_bg = Arc::clone(&sub_pid);
        let self_pid = std::process::id();

        let worker = thread::Builder::new()
            .name("frame-other-audio".into())
            .spawn(move || {
                playing_bg.store(query_other_audio_playing(self_pid, &ignored), Ordering::Release);
                while !stop_bg.load(Ordering::Acquire) {
                    if let Ok(mut child) = Command::new("pactl")
                        .arg("subscribe")
                        .stdin(Stdio::null())
                        .stdout(Stdio::piped())
                        .stderr(Stdio::null())
                        .spawn()
                    {
                        *sub_pid_bg.lock().unwrap_or_else(PoisonError::into_inner) =
                            Some(child.id());
                        if let Some(stdout) = child.stdout.take() {
                            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                                if stop_bg.load(Ordering::Acquire) {
                                    break;
                                }
                                if line.contains("sink-input") {
                                    let active = query_other_audio_playing(self_pid, &ignored);
                                    playing_bg.store(active, Ordering::Release);
                                }
                            }
                        }
                        let _ = child.kill();
                        let _ = child.wait();
                        *sub_pid_bg.lock().unwrap_or_else(PoisonError::into_inner) = None;
                    } else {
                        // Fallback if `pactl subscribe` is unavailable.
                        let active = query_other_audio_playing(self_pid, &ignored);
                        playing_bg.store(active, Ordering::Release);
                        thread::sleep(Duration::from_secs(1));
                    }
                }
            })
            .ok();

        Self {
            playing,
            stop,
            sub_pid,
            worker,
        }
    }

    /// Returns `true` when another non-ignored application has an active uncorked audio stream.
    #[must_use]
    pub fn is_other_app_playing(&self) -> bool {
        self.playing.load(Ordering::Acquire)
    }

    /// Stops the background event listener thread cleanly.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(pid) = self
            .sub_pid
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
    }
}

impl Drop for OtherAudioMonitor {
    fn drop(&mut self) {
        self.stop();
    }
}

fn query_other_audio_playing(self_pid: u32, ignored: &[String]) -> bool {
    let Ok(out) = Command::new("pactl")
        .args(["list", "sink-inputs"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    parse_pactl_sink_inputs(&text, self_pid, ignored)
}

/// Parses `pactl list sink-inputs` output and returns `true` if any uncorked, unmuted stream
/// belongs to a process other than `self_pid` and not in `ignored`.
pub(crate) fn parse_pactl_sink_inputs(text: &str, self_pid: u32, ignored: &[String]) -> bool {
    let mut in_block = false;
    let mut corked = false;
    let mut muted = false;
    let mut pid: Option<u32> = None;
    let mut binary = String::new();
    let mut app_name = String::new();

    let is_other_active = |corked: bool, muted: bool, pid: Option<u32>, bin: &str, app: &str| {
        if corked || muted {
            return false;
        }
        if pid == Some(self_pid) {
            return false;
        }
        let bin_low = bin.to_ascii_lowercase();
        let app_low = app.to_ascii_lowercase();
        if bin_low.contains("frame-tools") || app_low == "frame-rust" {
            return false;
        }
        for ig in ignored {
            let ig_low = ig.trim().to_ascii_lowercase();
            if !ig_low.is_empty() && (bin_low.contains(&ig_low) || app_low.contains(&ig_low)) {
                return false;
            }
        }
        true
    };

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.starts_with("Sink Input #") {
            if in_block && is_other_active(corked, muted, pid, &binary, &app_name) {
                return true;
            }
            in_block = true;
            corked = false;
            muted = false;
            pid = None;
            binary.clear();
            app_name.clear();
            continue;
        }
        if !in_block {
            continue;
        }
        if let Some(val) = line.strip_prefix("Corked:") {
            corked = val.trim().eq_ignore_ascii_case("yes");
        } else if let Some(val) = line.strip_prefix("Mute:") {
            muted = val.trim().eq_ignore_ascii_case("yes");
        } else if let Some(val) = extract_quoted_prop(line, "application.process.id =") {
            pid = val.parse::<u32>().ok();
        } else if let Some(val) = extract_quoted_prop(line, "application.process.binary =") {
            binary = val.to_string();
        } else if let Some(val) = extract_quoted_prop(line, "application.name =") {
            app_name = val.to_string();
        }
    }

    in_block && is_other_active(corked, muted, pid, &binary, &app_name)
}

fn extract_quoted_prop<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(prefix)?.trim();
    rest.strip_prefix('"')?.strip_suffix('"')
}

struct MprisShared {
    snapshot: MediaMetadataSnapshot,
    active_bus_name: Option<String>,
    metadata_rev: u64,
    timeline_rev: u64,
    thumbnail_rev: u64,
    last_art_url: Option<String>,
}

/// MPRIS2 media session monitor over the Linux session D-Bus (`org.mpris.MediaPlayer2.Player`).
pub struct SmtcMediaMonitor {
    shared: Arc<Mutex<MprisShared>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl SmtcMediaMonitor {
    /// Starts monitoring all active MPRIS2 media players without artwork loading.
    #[must_use]
    pub fn start() -> Self {
        Self::start_with_options(MediaSourceFilter::All, false, false)
    }

    /// Starts monitoring MPRIS2 media players with source filtering and optional artwork loading.
    #[must_use]
    pub fn start_with_options(
        source_filter: MediaSourceFilter,
        fetch_artwork: bool,
        exclude_browsers: bool,
    ) -> Self {
        let shared = Arc::new(Mutex::new(MprisShared {
            snapshot: MediaMetadataSnapshot::default(),
            active_bus_name: None,
            metadata_rev: 0,
            timeline_rev: 0,
            thumbnail_rev: 0,
            last_art_url: None,
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let shared_bg = Arc::clone(&shared);
        let stop_bg = Arc::clone(&stop);

        let worker = thread::Builder::new()
            .name("frame-mpris-monitor".into())
            .spawn(move || {
                run_mpris_worker(
                    shared_bg,
                    stop_bg,
                    source_filter,
                    fetch_artwork,
                    exclude_browsers,
                );
            })
            .ok();

        Self {
            shared,
            stop,
            worker,
        }
    }

    /// Dispatches a media transport command (`Previous`, `PlayPause`, `Next`) to the active player.
    pub fn send_transport(&self, cmd: MediaTransportCommand) {
        let bus_name = self
            .shared
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .active_bus_name
            .clone();
        let Some(bus_name) = bus_name else {
            return;
        };
        let method = match cmd {
            MediaTransportCommand::Previous => "Previous",
            MediaTransportCommand::PlayPause => "PlayPause",
            MediaTransportCommand::Next => "Next",
        };
        if let Ok(conn) = Connection::session()
            && let Ok(proxy) = Proxy::new(
                &conn,
                bus_name.as_str(),
                "/org/mpris/MediaPlayer2",
                "org.mpris.MediaPlayer2.Player",
            )
        {
            let _: Result<(), _> = proxy.call(method, &());
        }
    }

    /// Returns a cloned snapshot if metadata or playback state changed since `last_rev`.
    #[must_use]
    pub fn snapshot_if_changed(&self, last_rev: &mut u64) -> Option<MediaMetadataSnapshot> {
        let guard = self.shared.lock().unwrap_or_else(PoisonError::into_inner);
        if guard.metadata_rev != *last_rev {
            *last_rev = guard.metadata_rev;
            Some(guard.snapshot.clone())
        } else {
            None
        }
    }

    /// Returns `(position_sec, duration_sec)` if timeline values changed since `last_rev`.
    #[must_use]
    pub fn timeline_if_changed(&self, last_rev: &mut u64) -> Option<(f64, f64)> {
        let guard = self.shared.lock().unwrap_or_else(PoisonError::into_inner);
        if guard.timeline_rev != *last_rev {
            *last_rev = guard.timeline_rev;
            Some((guard.snapshot.position_sec, guard.snapshot.duration_sec))
        } else {
            None
        }
    }

    /// Returns the latest media snapshot.
    #[must_use]
    pub fn latest(&self) -> MediaMetadataSnapshot {
        self.shared
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .snapshot
            .clone()
    }

    /// Stops the background MPRIS2 polling thread.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
    }
}

impl Drop for SmtcMediaMonitor {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run_mpris_worker(
    shared: Arc<Mutex<MprisShared>>,
    stop: Arc<AtomicBool>,
    source_filter: MediaSourceFilter,
    fetch_artwork: bool,
    exclude_browsers: bool,
) {
    let Ok(conn) = Connection::session() else {
        tracing::debug!("session D-Bus unavailable; MPRIS2 monitor inactive");
        return;
    };
    if std::env::var("FRAME_MEDIA_DISABLED").is_ok_and(|v| v == "1") {
        return;
    }
    let blocklist: Vec<String> = std::env::var("FRAME_MEDIA_BLOCKLIST")
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    while !stop.load(Ordering::Acquire) {
        let polled = poll_mpris_players(&conn, source_filter, exclude_browsers, &blocklist);
        {
            let mut guard = shared.lock().unwrap_or_else(PoisonError::into_inner);
            match polled {
                Some((bus_name, mut next, art_url)) => {
                    if fetch_artwork && art_url != guard.last_art_url {
                        guard.last_art_url.clone_from(&art_url);
                        if let Some(bytes) = art_url.as_deref().and_then(load_local_art_url) {
                            guard.thumbnail_rev = guard.thumbnail_rev.wrapping_add(1);
                            next.thumbnail_bytes = Some(Arc::from(bytes));
                            next.thumbnail_rev = guard.thumbnail_rev;
                        } else if guard.snapshot.thumbnail_bytes.is_some() {
                            guard.thumbnail_rev = guard.thumbnail_rev.wrapping_add(1);
                            next.thumbnail_bytes = None;
                            next.thumbnail_rev = guard.thumbnail_rev;
                        }
                    } else if fetch_artwork {
                        next.thumbnail_bytes = guard.snapshot.thumbnail_bytes.clone();
                        next.thumbnail_rev = guard.thumbnail_rev;
                    }

                    let meta_changed = next.metadata_or_state_differs(&guard.snapshot);
                    let timeline_changed = (next.position_sec - guard.snapshot.position_sec).abs()
                        >= 0.25
                        || (next.duration_sec - guard.snapshot.duration_sec).abs() >= 0.25;
                    guard.active_bus_name = Some(bus_name);
                    guard.snapshot = next;
                    if meta_changed {
                        guard.metadata_rev = guard.metadata_rev.wrapping_add(1);
                    }
                    if meta_changed || timeline_changed {
                        guard.timeline_rev = guard.timeline_rev.wrapping_add(1);
                    }
                }
                None => {
                    let empty = MediaMetadataSnapshot::default();
                    if empty.metadata_or_state_differs(&guard.snapshot) {
                        guard.active_bus_name = None;
                        guard.last_art_url = None;
                        guard.snapshot = empty;
                        guard.metadata_rev = guard.metadata_rev.wrapping_add(1);
                        guard.timeline_rev = guard.timeline_rev.wrapping_add(1);
                    }
                }
            }
        }

        for _ in 0..10 {
            if stop.load(Ordering::Acquire) {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
    }
}

fn poll_mpris_players(
    conn: &Connection,
    source_filter: MediaSourceFilter,
    exclude_browsers: bool,
    blocklist: &[String],
) -> Option<(String, MediaMetadataSnapshot, Option<String>)> {
    let dbus = DBusProxy::new(conn).ok()?;
    let names = dbus.list_names().ok()?;

    let mut best: Option<(u8, String, MediaMetadataSnapshot, Option<String>)> = None;

    for name in names {
        let bus = name.as_str();
        let Some(suffix) = bus.strip_prefix("org.mpris.MediaPlayer2.") else {
            continue;
        };
        let suffix_low = suffix.to_ascii_lowercase();
        if blocklist.iter().any(|b| suffix_low.contains(b)) {
            continue;
        }
        if !source_filter.matches_with_options(suffix, exclude_browsers) {
            continue;
        }
        let Ok(proxy) = Proxy::new(
            conn,
            bus,
            "/org/mpris/MediaPlayer2",
            "org.mpris.MediaPlayer2.Player",
        ) else {
            continue;
        };

        let status_str: String = proxy.get_property("PlaybackStatus").unwrap_or_default();
        let state = parse_mpris_playback_status(&status_str);
        let priority = match state {
            MediaPlaybackState::Playing => 3,
            MediaPlaybackState::Paused => 2,
            MediaPlaybackState::Stopped => 1,
        };

        let meta: HashMap<String, OwnedValue> = proxy.get_property("Metadata").unwrap_or_default();
        let pos_us: i64 = proxy.get_property("Position").unwrap_or(0);
        let (mut snap, art_url) = parse_mpris_metadata(&meta);
        snap.source_app_id = suffix.to_string();
        snap.state = state;
        snap.position_sec = (pos_us.max(0) as f64) / 1_000_000.0;

        let replace = match &best {
            None => true,
            Some((best_prio, _, best_snap, _)) => {
                priority > *best_prio
                    || (priority == *best_prio && snap.has_track_info() && !best_snap.has_track_info())
            }
        };
        if replace {
            best = Some((priority, bus.to_string(), snap, art_url));
        }
    }

    best.map(|(_, bus, snap, art)| (bus, snap, art))
}

pub(crate) fn parse_mpris_playback_status(raw: &str) -> MediaPlaybackState {
    match raw.trim() {
        "Playing" => MediaPlaybackState::Playing,
        "Paused" => MediaPlaybackState::Paused,
        _ => MediaPlaybackState::Stopped,
    }
}

fn parse_mpris_metadata(
    meta: &HashMap<String, OwnedValue>,
) -> (MediaMetadataSnapshot, Option<String>) {
    let mut snap = MediaMetadataSnapshot::default();
    if let Some(v) = meta.get("xesam:title")
        && let Ok(s) = <&str>::try_from(v)
    {
        snap.title = s.to_string();
    }
    if let Some(v) = meta.get("xesam:album")
        && let Ok(s) = <&str>::try_from(v)
    {
        snap.album_title = s.to_string();
    }
    if let Some(v) = meta.get("xesam:artist")
        && let Ok(list) = Vec::<String>::try_from(v.clone())
    {
        snap.artist = list.join(", ");
    }
    if let Some(v) = meta.get("xesam:albumArtist")
        && let Ok(list) = Vec::<String>::try_from(v.clone())
    {
        snap.album_artist = list.join(", ");
    }
    if let Some(v) = meta.get("mpris:length") {
        let len_us = i64::try_from(v)
            .ok()
            .or_else(|| u64::try_from(v).ok().map(|u| u as i64))
            .unwrap_or(0);
        if len_us > 0 {
            snap.duration_sec = (len_us as f64) / 1_000_000.0;
        }
    }
    let art_url = meta
        .get("mpris:artUrl")
        .and_then(|v| <&str>::try_from(v).ok())
        .map(ToString::to_string);
    (snap, art_url)
}

fn load_local_art_url(url: &str) -> Option<Vec<u8>> {
    // Only read local `file://` artwork (never fetch remote HTTP URLs from the audio monitor).
    let raw_path = url.strip_prefix("file://")?;
    let decoded = percent_decode_path(raw_path);
    let path = PathBuf::from(decoded);
    let meta = std::fs::metadata(&path).ok()?;
    if meta.len() == 0 || meta.len() > 8 * 1024 * 1024 {
        return None;
    }
    std::fs::read(&path).ok()
}

fn percent_decode_path(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pactl_sink_inputs_for_other_apps() {
        let sample = r#"
Sink Input #2131
	Corked: no
	Mute: no
	Properties:
		application.name = "Brave"
		application.process.id = "4821"
		application.process.binary = "brave"
"#;
        assert!(parse_pactl_sink_inputs(sample, 9999, &[]));
        assert!(!parse_pactl_sink_inputs(sample, 4821, &[]));
        assert!(!parse_pactl_sink_inputs(sample, 9999, &["brave".into()]));

        let corked = sample.replace("Corked: no", "Corked: yes");
        assert!(!parse_pactl_sink_inputs(&corked, 9999, &[]));
    }

    #[test]
    fn parses_mpris_playback_status_variants() {
        assert_eq!(
            parse_mpris_playback_status("Playing"),
            MediaPlaybackState::Playing
        );
        assert_eq!(
            parse_mpris_playback_status("Paused"),
            MediaPlaybackState::Paused
        );
        assert_eq!(
            parse_mpris_playback_status("Stopped"),
            MediaPlaybackState::Stopped
        );
    }

    #[test]
    fn percent_decodes_local_art_paths() {
        assert_eq!(
            percent_decode_path("/tmp/cover%20art.jpg"),
            "/tmp/cover art.jpg"
        );
    }
}
