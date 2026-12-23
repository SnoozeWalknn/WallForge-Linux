//! Linux XDG autostart helper managing `~/.config/autostart/frame-rust.desktop`.

use std::path::PathBuf;

/// Returns `~/.config/autostart/wallforge.desktop` (respecting `XDG_CONFIG_HOME`).
#[must_use]
pub fn desktop_entry_path() -> PathBuf {
    let config_base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .map(|h| h.join(".config"))
        })
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    config_base.join("autostart").join("wallforge.desktop")
}

/// Returns `true` if the XDG autostart desktop entry currently exists.
#[must_use]
pub fn is_enabled() -> bool {
    desktop_entry_path().is_file()
}

/// Enables or disables autostart on login by writing or removing `frame-rust.desktop`.
pub fn set_enabled(enabled: bool) -> Result<(), String> {
    let path = desktop_entry_path();
    if !enabled {
        if path.exists() {
            std::fs::remove_file(&path)
                .map_err(|e| format!("failed to remove {}: {e}", path.display()))?;
        }
        return Ok(());
    }

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
    }
    let exe = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("frame-daemon")))
        .filter(|p| p.is_file())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(|h| PathBuf::from(h).join(".local/bin/frame-daemon"))
                .filter(|p| p.is_file())
        })
        .unwrap_or_else(|| {
            std::env::current_exe().unwrap_or_else(|_| PathBuf::from("frame-daemon"))
        });
    let exec_line = if exe
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n == "frame-daemon")
    {
        format!("\"{}\"", exe.display())
    } else {
        format!("\"{}\" --minimized", exe.display())
    };
    let contents = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=WallForge\n\
         Comment=Live Wallpaper Engine\n\
         Exec={exec_line}\n\
         Icon=wallforge\n\
         Terminal=false\n\
         X-GNOME-Autostart-enabled=true\n"
    );
    std::fs::write(&path, contents)
        .map_err(|e| format!("failed to write {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_entry_ends_with_autostart_filename() {
        let p = desktop_entry_path();
        assert!(p.ends_with("autostart/wallforge.desktop"));
    }
}
