//! Native KDE Plasma 6 / freedesktop StatusNotifierItem system tray via `ksni`.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::StandardItem;
use ksni::{MenuItem, Tray};

use crate::{DesktopHostError, Result, TrayCommand};

/// User-visible native tray menu labels (mirrors Windows `tray::TrayLabels`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayLabels {
    /// Primary menu item reopening the UI window.
    pub open_ui: String,
    /// Pause toggle label when playback is running.
    pub pause: String,
    /// Pause toggle label when playback is paused.
    pub resume: String,
    /// Mute toggle label when audio is unmuted.
    pub mute: String,
    /// Mute toggle label when audio is muted.
    pub unmute: String,
    /// Advance to the next playlist/library wallpaper.
    pub next_wallpaper: String,
    /// Reload the active wallpaper.
    pub reload: String,
    /// Exit the application.
    pub exit: String,
}

impl Default for TrayLabels {
    fn default() -> Self {
        Self {
            open_ui: "Open WallForge".into(),
            pause: "Pause Wallpaper".into(),
            resume: "Resume Wallpaper".into(),
            mute: "Mute Audio".into(),
            unmute: "Unmute Audio".into(),
            next_wallpaper: "Next Wallpaper".into(),
            reload: "Reload Wallpaper".into(),
            exit: "Quit".into(),
        }
    }
}

struct FrameTray {
    tooltip: String,
    has_ui: bool,
    paused: bool,
    muted: bool,
    labels: TrayLabels,
    queue: Arc<Mutex<VecDeque<TrayCommand>>>,
}

impl FrameTray {
    fn push(&self, cmd: TrayCommand) {
        self.queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(cmd);
    }
}

impl Tray for FrameTray {
    fn id(&self) -> String {
        "wallforge".into()
    }

    fn title(&self) -> String {
        self.tooltip.clone()
    }

    fn icon_name(&self) -> String {
        "wallforge".into()
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        if self.has_ui {
            self.push(TrayCommand::OpenUi);
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut items = Vec::new();
        if self.has_ui {
            items.push(
                StandardItem {
                    label: self.labels.open_ui.clone(),
                    activate: Box::new(|this: &mut Self| this.push(TrayCommand::OpenUi)),
                    ..Default::default()
                }
                .into(),
            );
            items.push(MenuItem::Separator);
        }
        items.push(
            StandardItem {
                label: if self.paused {
                    self.labels.resume.clone()
                } else {
                    self.labels.pause.clone()
                },
                activate: Box::new(|this: &mut Self| this.push(TrayCommand::TogglePause)),
                ..Default::default()
            }
            .into(),
        );
        items.push(
            StandardItem {
                label: if self.muted {
                    self.labels.unmute.clone()
                } else {
                    self.labels.mute.clone()
                },
                activate: Box::new(|this: &mut Self| this.push(TrayCommand::ToggleMute)),
                ..Default::default()
            }
            .into(),
        );
        items.push(
            StandardItem {
                label: self.labels.reload.clone(),
                activate: Box::new(|this: &mut Self| this.push(TrayCommand::Reload)),
                ..Default::default()
            }
            .into(),
        );
        items.push(MenuItem::Separator);
        items.push(
            StandardItem {
                label: self.labels.exit.clone(),
                activate: Box::new(|this: &mut Self| this.push(TrayCommand::Exit)),
                ..Default::default()
            }
            .into(),
        );
        items
    }
}

/// Active KDE / StatusNotifierItem system tray icon.
pub struct SystemTrayIcon {
    handle: Handle<FrameTray>,
    queue: Arc<Mutex<VecDeque<TrayCommand>>>,
}

impl SystemTrayIcon {
    /// Creates a worker-mode tray icon (without `Open frame-rust`).
    pub fn new(tooltip: &str) -> Result<Self> {
        Self::spawn_internal(tooltip, false)
    }

    /// Creates a UI-mode tray icon (with `Open frame-rust` and left-click restore).
    pub fn new_with_ui(tooltip: &str) -> Result<Self> {
        Self::spawn_internal(tooltip, true)
    }

    /// Creates a UI-mode tray icon (PNG bytes currently fall back to KDE's theme icon).
    pub fn new_with_ui_and_icon(tooltip: &str, _custom_icon_png: Option<&[u8]>) -> Result<Self> {
        Self::spawn_internal(tooltip, true)
    }

    fn spawn_internal(tooltip: &str, has_ui: bool) -> Result<Self> {
        if !has_ui && std::env::var("FRAME_NO_TRAY").is_ok_and(|v| v == "1") {
            return Err(DesktopHostError::Unsupported("worker tray disabled"));
        }
        let queue = Arc::new(Mutex::new(VecDeque::new()));
        let tray = FrameTray {
            tooltip: tooltip.to_string(),
            has_ui,
            paused: false,
            muted: false,
            labels: TrayLabels::default(),
            queue: Arc::clone(&queue),
        };
        let handle = tray
            .spawn()
            .map_err(|e| DesktopHostError::Wayland(format!("StatusNotifierItem tray failed: {e}")))?;
        Ok(Self { handle, queue })
    }

    /// Updates menu labels and tooltip to reflect current pause/mute state.
    pub fn update_status(&mut self, paused: bool, muted: bool, tooltip: &str) {
        let tip = tooltip.to_string();
        let _ = self.handle.update(move |tray| {
            tray.paused = paused;
            tray.muted = muted;
            tray.tooltip = tip;
        });
    }

    /// Replaces localized tray menu labels.
    pub fn set_labels(&mut self, labels: TrayLabels) {
        let _ = self.handle.update(move |tray| {
            tray.labels = labels;
        });
    }

    /// Drains queued tray menu commands.
    pub fn poll_commands(&mut self) -> Vec<TrayCommand> {
        self.queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain(..)
            .collect()
    }
}

impl Drop for SystemTrayIcon {
    fn drop(&mut self) {
        self.handle.shutdown();
    }
}
