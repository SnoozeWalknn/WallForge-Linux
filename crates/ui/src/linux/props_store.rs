//! Per-wallpaper user property & playback override store (`~/.config/frame-rust/wallpaper_props.json`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Per-wallpaper playback & user property overrides.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WallpaperPropsEntry {
    /// Optional volume override (`0..=100`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<u8>,
    /// Optional playback rate override (`0.25..=2.0`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playback_rate: Option<f32>,
    /// Optional alignment/fill mode (`"fill"`, `"fit"`, `"stretch"`, `"center"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alignment: Option<String>,
    /// Optional per-wallpaper FPS cap override (`None` = use global FPS).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fps_override: Option<u32>,
    /// Dynamic `project.json` `general.properties` overrides keyed by property name.
    #[serde(default)]
    pub properties: BTreeMap<String, Value>,
}

/// Persistent map of wallpaper path -> [`WallpaperPropsEntry`].
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WallpaperPropsStore {
    /// Start hidden in KDE tray when launched without `--minimized`.
    #[serde(default)]
    pub start_minimized: bool,
    /// Entries keyed by normalized wallpaper directory/file path string.
    #[serde(default)]
    pub wallpapers: BTreeMap<String, WallpaperPropsEntry>,
}

impl WallpaperPropsStore {
    /// Returns `~/.config/frame-rust/wallpaper_props.json`.
    #[must_use]
    pub fn default_path() -> PathBuf {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .map(|h| h.join(".config"))
            })
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        base.join("frame-rust").join("wallpaper_props.json")
    }

    /// Loads the store from disk, falling back to empty if missing.
    #[must_use]
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    /// Saves the store to `path`.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, json).map_err(|e| e.to_string())
    }

    /// Gets the entry for `wallpaper_path`, if any.
    #[must_use]
    pub fn get(&self, wallpaper_path: &str) -> WallpaperPropsEntry {
        self.wallpapers
            .get(wallpaper_path)
            .cloned()
            .unwrap_or_default()
    }

    /// Returns a mutable entry for `wallpaper_path`.
    pub fn entry_mut(&mut self, wallpaper_path: &str) -> &mut WallpaperPropsEntry {
        self.wallpapers
            .entry(wallpaper_path.to_string())
            .or_default()
    }

    /// Resets all user property overrides (and playback overrides) for `wallpaper_path`.
    pub fn reset(&mut self, wallpaper_path: &str) {
        self.wallpapers.remove(wallpaper_path);
    }
}
