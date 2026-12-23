//! Unix domain socket IPC protocol (`$XDG_RUNTIME_DIR/frame-rust.sock`) between
//! `frame-daemon`, `frame-ui`, and KDE global hotkey scripts.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;

use serde::{Deserialize, Serialize};

/// Structured IPC command accepted by `frame-daemon`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "camelCase")]
pub enum DaemonCommand {
    /// Apply a wallpaper path (optionally targeting a specific monitor).
    Apply {
        path: String,
        #[serde(default)]
        monitor: Option<String>,
    },
    /// Stop all active wallpapers.
    Stop,
    /// Toggle pause/resume.
    TogglePause,
    /// Toggle global audio mute.
    ToggleMute,
    /// Advance to the next playlist wallpaper.
    NextWallpaper,
    /// Reload settings/playlists/props from disk and restart active workers.
    ReloadSettings,
    /// Launch or focus `frame-ui` on demand.
    OpenUi,
    /// Cleanly exit the daemon (leaving or stopping workers per user intent).
    Quit,
}

/// Parses either a JSON [`DaemonCommand`] or a plain-text hotkey verb (`pause`, `mute`, `next`, `open-ui`, `toggle-ui`, `reload`, `stop`, `quit`).
#[must_use]
pub fn parse_ipc_line(line: &str) -> Option<DaemonCommand> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with('{') {
        return serde_json::from_str::<DaemonCommand>(trimmed).ok();
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "pause" | "toggle-pause" => Some(DaemonCommand::TogglePause),
        "mute" | "toggle-mute" => Some(DaemonCommand::ToggleMute),
        "next" | "next-wallpaper" => Some(DaemonCommand::NextWallpaper),
        "open-ui" | "toggle-ui" | "show" => Some(DaemonCommand::OpenUi),
        "reload" | "reload-settings" => Some(DaemonCommand::ReloadSettings),
        "stop" => Some(DaemonCommand::Stop),
        "quit" | "exit" => Some(DaemonCommand::Quit),
        _ => None,
    }
}

/// Returns `$XDG_RUNTIME_DIR/frame-rust.sock`.
#[must_use]
pub fn daemon_socket_path() -> PathBuf {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("frame-rust.sock")
}

/// Starts the non-blocking Unix domain socket listener thread.
pub fn start_ipc_server(path: &Path) -> std::io::Result<Receiver<DaemonCommand>> {
    let _ = std::fs::remove_file(path);
    let listener = UnixListener::bind(path)?;
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .name("frame-daemon-ipc".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(500)));
                let reader = BufReader::new(stream);
                for line in reader.lines().map_while(Result::ok) {
                    if let Some(cmd) = parse_ipc_line(&line)
                        && tx.send(cmd).is_err()
                    {
                        return;
                    }
                }
            }
        })?;
    Ok(rx)
}

/// Sends a single [`DaemonCommand`] line to a running `frame-daemon` instance.
pub fn send_daemon_command(path: &Path, cmd: &DaemonCommand) -> std::io::Result<()> {
    let mut stream = UnixStream::connect(path)?;
    let line = serde_json::to_string(cmd)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    writeln!(stream, "{line}")?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_both_json_and_plain_text_ipc_frames() {
        assert_eq!(parse_ipc_line("pause"), Some(DaemonCommand::TogglePause));
        assert_eq!(parse_ipc_line("OPEN-UI\n"), Some(DaemonCommand::OpenUi));
        assert_eq!(parse_ipc_line("next"), Some(DaemonCommand::NextWallpaper));
        assert_eq!(parse_ipc_line(""), None);
        assert_eq!(parse_ipc_line("unknown_verb"), None);

        let json_apply = r#"{"cmd":"apply","path":"/tmp/wp","monitor":"DP-1"}"#;
        assert_eq!(
            parse_ipc_line(json_apply),
            Some(DaemonCommand::Apply {
                path: "/tmp/wp".into(),
                monitor: Some("DP-1".into()),
            })
        );

        let roundtrip = serde_json::to_string(&DaemonCommand::ReloadSettings).unwrap();
        assert_eq!(
            parse_ipc_line(&roundtrip),
            Some(DaemonCommand::ReloadSettings)
        );
    }
}
