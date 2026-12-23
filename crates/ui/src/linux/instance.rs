//! Linux single-instance PID lockfile guard (`~/.cache/frame-rust/frame-ui.pid`).
//!
//! Verifies `/proc/<pid>/cmdline` belongs to `wallforge`/`frame-ui`/`frame-rust` so stale PIDs
//! never block launch, and sends `show` over `$XDG_RUNTIME_DIR/frame-rust.sock` when waking an
//! already-running instance.

use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

/// Holds the active PID lockfile and removes it on drop.
pub struct SingleInstanceGuard {
    path: PathBuf,
}

impl SingleInstanceGuard {
    /// Attempts to claim the single-instance lockfile. Returns `Ok(None)` after signaling the
    /// live existing instance to show its window.
    pub fn acquire() -> Result<Option<Self>, String> {
        let base = std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .map(|h| h.join(".cache"))
            })
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join("frame-rust");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join("frame-ui.pid");

        if let Ok(raw) = std::fs::read_to_string(&path)
            && let Ok(pid) = raw.trim().parse::<u32>()
            && pid != std::process::id()
            && is_wallforge_ui_pid(pid)
        {
            signal_existing_instance_show();
            return Ok(None);
        }

        std::fs::write(&path, std::process::id().to_string()).map_err(|e| e.to_string())?;
        Ok(Some(Self { path }))
    }
}

fn is_wallforge_ui_pid(pid: u32) -> bool {
    let Ok(bytes) = std::fs::read(format!("/proc/{pid}/cmdline")) else {
        return false;
    };
    let text = String::from_utf8_lossy(&bytes);
    (text.contains("wallforge") || text.contains("frame-ui") || text.contains("frame-rust"))
        && !text.contains("--steam-bridge")
}

fn signal_existing_instance_show() {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let sock = base.join("frame-rust.sock");
    if let Ok(mut stream) = UnixStream::connect(sock) {
        let _ = writeln!(stream, "show");
        let _ = stream.flush();
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}
