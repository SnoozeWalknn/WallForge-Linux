//! Saved wallpaper playlist persistence (`~/.config/frame-rust/playlists.json`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Persisted playlist state for cycling installed wallpapers on a timer.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistStore {
    /// Ordered wallpaper directory paths in the active playlist.
    #[serde(default)]
    pub items: Vec<String>,
    /// Auto-cycle interval in minutes (`0` = disabled, otherwise e.g. `5`, `15`, `30`, `60`).
    #[serde(default)]
    pub interval_mins: u32,
    /// Playback order: `"sequential"` or `"random"`.
    #[serde(default = "default_order")]
    pub order: String,
    /// Advance to the next wallpaper automatically on app startup / login.
    #[serde(default)]
    pub change_on_login: bool,
    /// Named saved playlists for Load / Save in the playlist bar.
    #[serde(default)]
    pub saved: BTreeMap<String, Vec<String>>,
}

fn default_order() -> String {
    "sequential".to_string()
}

impl Default for PlaylistStore {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            interval_mins: 0,
            order: default_order(),
            change_on_login: false,
            saved: BTreeMap::new(),
        }
    }
}

impl PlaylistStore {
    /// Returns `~/.config/frame-rust/playlists.json` (respecting `XDG_CONFIG_HOME`).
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
        base.join("frame-rust").join("playlists.json")
    }

    /// Loads the playlist from disk, falling back to an empty default if missing/invalid.
    #[must_use]
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    /// Saves the playlist to `path`.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, json).map_err(|e| e.to_string())
    }

    /// Adds `wallpaper_path` if not already present.
    pub fn add(&mut self, wallpaper_path: String) {
        if !self.items.iter().any(|p| p == &wallpaper_path) {
            self.items.push(wallpaper_path);
        }
    }

    /// Removes `wallpaper_path` from the playlist.
    pub fn remove(&mut self, wallpaper_path: &str) {
        self.items.retain(|p| p != wallpaper_path);
    }

    /// Saves the current `items` list under `name`.
    pub fn save_named(&mut self, name: &str) {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            self.saved.insert(trimmed.to_string(), self.items.clone());
        }
    }

    /// Loads a named saved playlist into `items`.
    pub fn load_named(&mut self, name: &str) -> bool {
        if let Some(list) = self.saved.get(name) {
            self.items = list.clone();
            true
        } else {
            false
        }
    }

    /// Returns the next existing wallpaper path in the playlist after `current`, skipping
    /// entries whose directory/file was deleted from disk.
    #[must_use]
    pub fn next_existing_after(&self, current: Option<&str>, rand_seed: u64) -> Option<PathBuf> {
        let existing: Vec<&String> = self
            .items
            .iter()
            .filter(|p| Path::new(p).exists())
            .collect();
        if existing.is_empty() {
            return None;
        }
        if existing.len() == 1 {
            return Some(PathBuf::from(existing[0]));
        }
        if self.order.eq_ignore_ascii_case("random") {
            let cur_idx = current.and_then(|c| existing.iter().position(|p| p.as_str() == c));
            let mut idx = (rand_seed as usize) % existing.len();
            if cur_idx == Some(idx) {
                idx = (idx + 1) % existing.len();
            }
            return Some(PathBuf::from(existing[idx]));
        }
        let next_idx = match current.and_then(|c| existing.iter().position(|p| p.as_str() == c)) {
            Some(i) => (i + 1) % existing.len(),
            None => 0,
        };
        Some(PathBuf::from(existing[next_idx]))
    }

    /// Returns the next wallpaper path in the playlist after `current`.
    #[must_use]
    pub fn next_after(&self, current: Option<&str>, rand_seed: u64) -> Option<PathBuf> {
        if self.items.is_empty() {
            return None;
        }
        if self.items.len() == 1 {
            return Some(PathBuf::from(&self.items[0]));
        }
        if self.order.eq_ignore_ascii_case("random") {
            let cur_idx = current.and_then(|c| self.items.iter().position(|p| p == c));
            let mut idx = (rand_seed as usize) % self.items.len();
            if cur_idx == Some(idx) {
                idx = (idx + 1) % self.items.len();
            }
            return Some(PathBuf::from(&self.items[idx]));
        }
        let next_idx = match current.and_then(|c| self.items.iter().position(|p| p == c)) {
            Some(i) => (i + 1) % self.items.len(),
            None => 0,
        };
        Some(PathBuf::from(&self.items[next_idx]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycles_playlist_items_and_named_presets() {
        let mut pl = PlaylistStore::default();
        pl.add("/a".into());
        pl.add("/b".into());
        pl.add("/a".into());
        assert_eq!(pl.items.len(), 2);
        assert_eq!(pl.next_after(None, 0), Some(PathBuf::from("/a")));
        assert_eq!(pl.next_after(Some("/a"), 0), Some(PathBuf::from("/b")));
        assert_eq!(pl.next_after(Some("/b"), 0), Some(PathBuf::from("/a")));
        pl.save_named("Chill");
        pl.remove("/a");
        assert_eq!(pl.items, vec!["/b"]);
        assert!(pl.load_named("Chill"));
        assert_eq!(pl.items, vec!["/a", "/b"]);
    }

    #[test]
    fn next_existing_after_skips_deleted_paths() {
        let mut pl = PlaylistStore::default();
        let existing = std::env::temp_dir().to_string_lossy().into_owned();
        pl.add("/nonexistent/wallforge_deleted_item_1".into());
        pl.add(existing.clone());
        pl.add("/nonexistent/wallforge_deleted_item_2".into());
        assert_eq!(pl.next_existing_after(None, 0), Some(PathBuf::from(existing)));
    }
}
