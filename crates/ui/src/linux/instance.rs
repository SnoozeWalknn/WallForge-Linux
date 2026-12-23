//! Simple Linux single-instance PID lockfile guard (`~/.cache/frame-rust/frame-ui.pid`).

use std::path::PathBuf;

/// Holds the active PID lockfile and removes it on drop.
pub struct SingleInstanceGuard {
    path: PathBuf,
}

impl SingleInstanceGuard {
    /// Attempts to claim the single-instance lockfile. Returns `Ok(None)` if another live
    /// `frame-ui` process already owns it.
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
            && PathBuf::from(format!("/proc/{pid}")).is_dir()
        {
            return Ok(None);
        }

        std::fs::write(&path, std::process::id().to_string()).map_err(|e| e.to_string())?;
        Ok(Some(Self { path }))
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}
