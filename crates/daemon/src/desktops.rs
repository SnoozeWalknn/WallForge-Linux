//! KDE Plasma 6 KWin `org.kde.KWin.VirtualDesktopManager` D-Bus monitor.
//!
//! Tracks the active virtual desktop UUID (`current` property) and enumerates all configured
//! virtual desktops (`(position, uuid, name)`) for per-virtual-desktop wallpaper assignments.

use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use zbus::blocking::{Connection, Proxy};

/// Metadata for one KDE Plasma 6 virtual desktop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VirtualDesktopInfo {
    pub position: u32,
    pub uuid: String,
    pub name: String,
}

/// Queries the currently active virtual desktop UUID from KWin 6 D-Bus.
#[must_use]
pub fn query_current_desktop_uuid(conn: &Connection) -> Option<String> {
    let proxy = Proxy::new(
        conn,
        "org.kde.KWin",
        "/VirtualDesktopManager",
        "org.kde.KWin.VirtualDesktopManager",
    )
    .ok()?;
    let uuid: String = proxy.get_property("current").ok()?;
    (!uuid.trim().is_empty()).then_some(uuid)
}

/// Lists all KDE Plasma 6 virtual desktops (`(position, uuid, name)`).
#[must_use]
pub fn list_virtual_desktops() -> Vec<VirtualDesktopInfo> {
    let Ok(conn) = Connection::session() else {
        return Vec::new();
    };
    let Ok(proxy) = Proxy::new(
        &conn,
        "org.kde.KWin",
        "/VirtualDesktopManager",
        "org.kde.KWin.VirtualDesktopManager",
    ) else {
        return Vec::new();
    };
    let Ok(raw) = proxy.get_property::<Vec<(u32, String, String)>>("desktops") else {
        return Vec::new();
    };
    raw.into_iter()
        .map(|(position, uuid, name)| VirtualDesktopInfo {
            position,
            uuid,
            name,
        })
        .collect()
}

/// Starts a lightweight background watcher that emits the new virtual desktop UUID whenever
/// the user switches virtual desktops in KWin 6.
pub fn start_virtual_desktop_watcher() -> Option<Receiver<String>> {
    let conn = Connection::session().ok()?;
    let initial = query_current_desktop_uuid(&conn);
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .name("frame-kwin-vdesktop".into())
        .spawn(move || {
            let mut last = initial;
            loop {
                thread::sleep(Duration::from_millis(250));
                let cur = query_current_desktop_uuid(&conn);
                if cur != last {
                    last = cur.clone();
                    if let Some(uuid) = cur
                        && tx.send(uuid).is_err()
                    {
                        return;
                    }
                }
            }
        })
        .ok()?;
    Some(rx)
}
