//! Native Steamworks `ISteamUGC` bridge (`AppID 431960`) running inside a dedicated short-lived
//! helper subprocess (`frame-ui --steam-bridge`) speaking newline-delimited JSON over stdio.
//!
//! Spawning Steamworks only while the GUI window is open — and terminating the helper as soon
//! as the window hides to the KDE tray — ensures Steam never stays stuck showing
//! "Playing Wallpaper Engine" while the wallpaper runs in the background.

use std::collections::HashSet;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use steamworks::{AppIDs, AppId, Client, ItemState, PublishedFileId, UGCQueryType, UGCStatisticType, UGCType};

/// Steam AppID for Wallpaper Engine.
pub const WE_APP_ID: u32 = 431960;

unsafe extern "C" {
    fn SteamAPI_SteamUGC_v021() -> *mut std::ffi::c_void;
    fn SteamAPI_ISteamUGC_SetUserItemVote(
        self_ptr: *mut std::ffi::c_void,
        published_file_id: u64,
        vote_up: bool,
    ) -> u64;
    fn SteamAPI_ISteamUGC_AddItemToFavorites(
        self_ptr: *mut std::ffi::c_void,
        app_id: u32,
        published_file_id: u64,
    ) -> u64;
}

/// Request sent from the GUI process to `frame-ui --steam-bridge` over stdin.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "camelCase")]
pub enum BridgeRequest {
    /// Query Steam Workshop via `ISteamUGC::query_all`.
    #[serde(rename_all = "camelCase")]
    QueryAll {
        req_id: String,
        query_type: String,
        #[serde(default)]
        trend_days: u32,
        #[serde(default)]
        search: String,
        #[serde(default)]
        required_tags: Vec<String>,
        #[serde(default = "default_page")]
        page: u32,
    },
    /// Subscribe and immediately start downloading a Workshop item.
    Subscribe { id: u64 },
    /// Unsubscribe from a Workshop item.
    Unsubscribe { id: u64 },
    /// Cast an upvote (`true`) or downvote (`false`) on a Workshop item.
    #[serde(rename_all = "camelCase")]
    Vote { id: u64, vote_up: bool },
    /// Add a Workshop item to the user's Steam favorites.
    Favorite { id: u64 },
    /// Cleanly exit the Steamworks helper process.
    Shutdown,
}

fn default_page() -> u32 {
    1
}

/// One Workshop item returned by `ISteamUGC::query_all`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UgcItemDto {
    pub id: String,
    pub title: String,
    pub description: String,
    pub author: String,
    pub preview_url: String,
    pub file_size_bytes: u64,
    pub subscriptions: u64,
    pub upvotes: u32,
    pub downvotes: u32,
    pub score: f32,
    pub wallpaper_type: String,
    pub resolution: Option<String>,
    pub tags: Vec<String>,
    pub subscribed: bool,
    pub installed: bool,
    pub downloading: bool,
}

/// Event sent from `frame-ui --steam-bridge` back to the GUI process over stdout.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "camelCase")]
pub enum BridgeEvent {
    /// Steamworks initialized for AppID 431960.
    Connected,
    /// Steam is not running or initialization failed; UI should fall back to local-only mode.
    Offline { reason: String },
    /// Paginated `query_all` result.
    #[serde(rename_all = "camelCase")]
    QueryResult {
        req_id: String,
        page: u32,
        total_results: u32,
        items: Vec<UgcItemDto>,
        error: Option<String>,
    },
    /// Live download progress or completion for a subscribed Workshop item.
    #[serde(rename_all = "camelCase")]
    DownloadProgress {
        id: String,
        downloaded: u64,
        total: u64,
        installed: bool,
        install_dir: Option<String>,
    },
    /// Unsubscribe completed.
    Unsubscribed { id: String },
    /// Vote submitted.
    #[serde(rename_all = "camelCase")]
    Voted { id: String, vote_up: bool },
    /// Favorite submitted.
    Favorited { id: String },
}

/// Parent-side handle owning the `frame-ui --steam-bridge` subprocess.
pub struct SteamBridgeClient {
    child: Child,
    stdin: Option<ChildStdin>,
    rx: Receiver<BridgeEvent>,
}

impl SteamBridgeClient {
    /// Spawns `frame-ui --steam-bridge` as a child process.
    pub fn spawn() -> Result<Self, String> {
        let exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
        let mut child = Command::new(exe)
            .arg("--steam-bridge")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("failed to spawn steam bridge: {e}"))?;

        let stdin = child.stdin.take();
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "steam bridge stdout missing".to_string())?;
        let (tx, rx) = mpsc::channel();

        thread::Builder::new()
            .name("frame-steam-bridge-rx".into())
            .spawn(move || {
                let reader = BufReader::new(stdout);
                for line in reader.lines().map_while(Result::ok) {
                    if let Ok(ev) = serde_json::from_str::<BridgeEvent>(&line)
                        && tx.send(ev).is_err()
                    {
                        break;
                    }
                }
            })
            .ok();

        Ok(Self { child, stdin, rx })
    }

    /// Sends a JSON request line to the bridge subprocess.
    pub fn send(&mut self, req: &BridgeRequest) {
        if let Some(ref mut stdin) = self.stdin
            && let Ok(line) = serde_json::to_string(req)
        {
            let _ = writeln!(stdin, "{line}");
            let _ = stdin.flush();
        }
    }

    /// Drains all pending events received from the bridge subprocess.
    pub fn drain_events(&self) -> Vec<BridgeEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            out.push(ev);
        }
        out
    }

    /// Gracefully terminates the Steamworks helper subprocess so Steam clears app presence.
    pub fn shutdown(&mut self) {
        self.send(&BridgeRequest::Shutdown);
        self.stdin.take();
        for _ in 0..20 {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            thread::sleep(Duration::from_millis(25));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for SteamBridgeClient {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Entry point for `frame-ui --steam-bridge`. Never returns.
pub fn run_steam_bridge_stdio() -> ! {
    let emit = |ev: &BridgeEvent| {
        if let Ok(line) = serde_json::to_string(ev) {
            let mut out = std::io::stdout().lock();
            let _ = writeln!(out, "{line}");
            let _ = out.flush();
        }
    };

    let client = match Client::init_app(WE_APP_ID) {
        Ok(c) => c,
        Err(err) => {
            emit(&BridgeEvent::Offline {
                reason: format!("Steamworks init failed (is Steam running?): {err}"),
            });
            std::process::exit(0);
        }
    };

    emit(&BridgeEvent::Connected);

    let (req_tx, req_rx) = mpsc::channel::<BridgeRequest>();
    let (ev_tx, ev_rx) = mpsc::channel::<BridgeEvent>();

    thread::spawn(move || {
        let stdin = std::io::stdin();
        for line in stdin.lock().lines().map_while(Result::ok) {
            if let Ok(req) = serde_json::from_str::<BridgeRequest>(&line) {
                let is_shutdown = matches!(req, BridgeRequest::Shutdown);
                if req_tx.send(req).is_err() || is_shutdown {
                    break;
                }
            }
        }
        let _ = req_tx.send(BridgeRequest::Shutdown);
    });

    let mut active_downloads: HashSet<u64> = HashSet::new();
    let mut should_exit = false;

    while !should_exit {
        client.run_callbacks();

        while let Ok(req) = req_rx.try_recv() {
            match req {
                BridgeRequest::Shutdown => {
                    should_exit = true;
                    break;
                }
                BridgeRequest::QueryAll {
                    req_id,
                    query_type,
                    trend_days,
                    search,
                    required_tags,
                    page,
                } => {
                    handle_query_all(
                        &client,
                        req_id,
                        &query_type,
                        trend_days,
                        &search,
                        &required_tags,
                        page.max(1),
                        ev_tx.clone(),
                    );
                }
                BridgeRequest::Subscribe { id } => {
                    let pfid = PublishedFileId(id);
                    let ugc = client.ugc();
                    let tx = ev_tx.clone();
                    ugc.subscribe_item(pfid, move |res| {
                        if let Err(err) = res {
                            let _ = tx.send(BridgeEvent::QueryResult {
                                req_id: format!("sub:{id}"),
                                page: 1,
                                total_results: 0,
                                items: Vec::new(),
                                error: Some(format!("Subscribe failed: {err:?}")),
                            });
                        }
                    });
                    let _ = ugc.download_item(pfid, true);
                    active_downloads.insert(id);
                    emit(&BridgeEvent::DownloadProgress {
                        id: id.to_string(),
                        downloaded: 0,
                        total: 0,
                        installed: false,
                        install_dir: None,
                    });
                }
                BridgeRequest::Unsubscribe { id } => {
                    let pfid = PublishedFileId(id);
                    active_downloads.remove(&id);
                    let tx = ev_tx.clone();
                    client.ugc().unsubscribe_item(pfid, move |_| {
                        let _ = tx.send(BridgeEvent::Unsubscribed { id: id.to_string() });
                    });
                }
                BridgeRequest::Vote { id, vote_up } => {
                    // SAFETY: `Client` is initialized on this thread; `SteamAPI_SteamUGC_v021()`
                    // returns the active `ISteamUGC` singleton pointer for AppID 431960.
                    unsafe {
                        let ugc_ptr = SteamAPI_SteamUGC_v021();
                        if !ugc_ptr.is_null() {
                            let _ = SteamAPI_ISteamUGC_SetUserItemVote(ugc_ptr, id, vote_up);
                        }
                    }
                    emit(&BridgeEvent::Voted {
                        id: id.to_string(),
                        vote_up,
                    });
                }
                BridgeRequest::Favorite { id } => {
                    // SAFETY: `Client` is initialized on this thread; `SteamAPI_SteamUGC_v021()`
                    // returns the active `ISteamUGC` singleton pointer for AppID 431960.
                    unsafe {
                        let ugc_ptr = SteamAPI_SteamUGC_v021();
                        if !ugc_ptr.is_null() {
                            let _ = SteamAPI_ISteamUGC_AddItemToFavorites(ugc_ptr, WE_APP_ID, id);
                        }
                    }
                    emit(&BridgeEvent::Favorited { id: id.to_string() });
                }
            }
        }

        while let Ok(ev) = ev_rx.try_recv() {
            emit(&ev);
        }

        if !active_downloads.is_empty() {
            let ugc = client.ugc();
            let mut finished = Vec::new();
            for &id in &active_downloads {
                let pfid = PublishedFileId(id);
                let st = ugc.item_state(pfid);
                let (downloaded, total) = ugc.item_download_info(pfid).unwrap_or((0, 0));
                let is_installed =
                    st.contains(ItemState::INSTALLED) && !st.contains(ItemState::DOWNLOADING);
                let install_dir = if is_installed {
                    ugc.item_install_info(pfid).map(|info| info.folder)
                } else {
                    None
                };
                emit(&BridgeEvent::DownloadProgress {
                    id: id.to_string(),
                    downloaded,
                    total,
                    installed: is_installed,
                    install_dir,
                });
                if is_installed {
                    finished.push(id);
                }
            }
            for id in finished {
                active_downloads.remove(&id);
            }
        }

        thread::sleep(Duration::from_millis(30));
    }

    drop(client);
    std::process::exit(0);
}

#[allow(clippy::too_many_arguments)]
fn handle_query_all(
    client: &Client,
    req_id: String,
    query_type_str: &str,
    trend_days: u32,
    search: &str,
    required_tags: &[String],
    page: u32,
    tx: Sender<BridgeEvent>,
) {
    let qtype = match query_type_str {
        "accepted" => UGCQueryType::AcceptedForGameRankedByAcceptanceDate,
        "toprated" => UGCQueryType::RankedByVote,
        "recent" => UGCQueryType::RankedByPublicationDate,
        "subscribed" => UGCQueryType::RankedByTotalUniqueSubscriptions,
        "search" => UGCQueryType::RankedByTextSearch,
        _ => UGCQueryType::RankedByTrend,
    };

    let ugc = client.ugc();
    let app = AppId(WE_APP_ID);
    let mut handle = match ugc.query_all(
        qtype,
        UGCType::ItemsReadyToUse,
        AppIDs::Both {
            creator: app,
            consumer: app,
        },
        page,
    ) {
        Ok(h) => h,
        Err(err) => {
            let _ = tx.send(BridgeEvent::QueryResult {
                req_id,
                page,
                total_results: 0,
                items: Vec::new(),
                error: Some(format!("CreateQueryAllUGCRequest failed: {err:?}")),
            });
            return;
        }
    };

    handle = handle
        .add_excluded_tag("Application")
        .set_allow_cached_response(30);
    if trend_days > 0 && matches!(qtype, UGCQueryType::RankedByTrend) {
        handle = handle.set_ranked_by_trend_days(trend_days);
    }
    if !search.trim().is_empty() {
        handle = handle.set_search_text(search.trim());
    }
    for tag in required_tags {
        if !tag.trim().is_empty() {
            handle = handle.add_required_tag(tag.trim());
        }
    }

    let client_cb = client.clone();
    handle.fetch(move |res| match res {
        Ok(results) => {
            let friends = client_cb.friends();
            let ugc_check = client_cb.ugc();
            let total_results = results.total_results();
            let count = results.returned_results();
            let mut items = Vec::with_capacity(count as usize);
            for i in 0..count {
                let Some(entry) = results.get(i) else {
                    continue;
                };
                let mut wp_type = "Scene".to_string();
                let mut resolution = None;
                let mut clean_tags = Vec::new();
                let mut is_app = false;
                for raw_tag in &entry.tags {
                    let t = raw_tag.trim();
                    if t.is_empty() || t.eq_ignore_ascii_case("Wallpaper") {
                        continue;
                    }
                    match t {
                        "Application" => is_app = true,
                        "Scene" | "Video" | "Web" => wp_type = t.to_string(),
                        r if r.contains(" x ") || r.contains("4K") || r.contains("Dual") => {
                            resolution = Some(r.to_string());
                        }
                        other => clean_tags.push(other.to_string()),
                    }
                }
                if is_app {
                    continue;
                }

                let pfid = entry.published_file_id;
                let st = ugc_check.item_state(pfid);
                let author = friends.get_friend(entry.owner).name();
                let preview_url = results
                    .preview_url(i)
                    .filter(|u| is_safe_http_url(u))
                    .unwrap_or_default();
                let subscriptions = results
                    .statistic(i, UGCStatisticType::Subscriptions)
                    .unwrap_or(0);

                items.push(UgcItemDto {
                    id: pfid.0.to_string(),
                    title: entry.title,
                    description: entry.description,
                    author,
                    preview_url,
                    file_size_bytes: entry.file_size as u64,
                    subscriptions,
                    upvotes: entry.num_upvotes,
                    downvotes: entry.num_downvotes,
                    score: entry.score,
                    wallpaper_type: wp_type,
                    resolution,
                    tags: clean_tags,
                    subscribed: st.contains(ItemState::SUBSCRIBED),
                    installed: st.contains(ItemState::INSTALLED),
                    downloading: st.contains(ItemState::DOWNLOADING),
                });
            }
            let _ = tx.send(BridgeEvent::QueryResult {
                req_id,
                page,
                total_results,
                items,
                error: None,
            });
        }
        Err(err) => {
            let _ = tx.send(BridgeEvent::QueryResult {
                req_id,
                page,
                total_results: 0,
                items: Vec::new(),
                error: Some(format!("ISteamUGC query failed: {err:?}")),
            });
        }
    });
}

/// Returns the Workshop thumbnail cache directory (`~/.cache/frame-rust/workshop-thumbs`).
#[must_use]
pub fn workshop_thumb_cache_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .map(|h| h.join(".cache"))
        })
        .unwrap_or_else(std::env::temp_dir);
    base.join("frame-rust").join("workshop-thumbs")
}

/// Returns `true` only for `http://` or `https://` URLs with no leading flag syntax or control chars.
pub(crate) fn is_safe_http_url(url: &str) -> bool {
    let u = url.trim();
    (u.starts_with("https://") || u.starts_with("http://"))
        && !u.bytes().any(|b| b.is_ascii_control())
}

/// Caches `url` into `~/.cache/frame-rust/workshop-thumbs/<id>.img` on a background thread if missing.
pub fn cache_thumb_async(id: String, url: String) {
    if id.is_empty()
        || !id.chars().all(|c| c.is_ascii_digit())
        || !is_safe_http_url(&url)
    {
        return;
    }
    let dir = workshop_thumb_cache_dir();
    let dst = dir.join(format!("{id}.img"));
    if dst.is_file() {
        return;
    }
    thread::spawn(move || {
        let _ = std::fs::create_dir_all(&dir);
        let tmp = dir.join(format!("{id}.tmp"));
        let ok = Command::new("curl")
            .args(["-fsSL", "--max-time", "12", "-o"])
            .arg(&tmp)
            .arg("--")
            .arg(&url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            let _ = std::fs::rename(&tmp, &dst);
        } else {
            let _ = std::fs::remove_file(&tmp);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_workshop_preview_urls_strictly() {
        assert!(is_safe_http_url("https://images.steamusercontent.com/ugc/123/"));
        assert!(is_safe_http_url("http://example.com/a.jpg"));
        assert!(!is_safe_http_url("file:///etc/passwd"));
        assert!(!is_safe_http_url("--config=/tmp/evil"));
        assert!(!is_safe_http_url("javascript:alert(1)"));
        assert!(!is_safe_http_url("https://example.com/a\n--output=/tmp/x"));
    }
}
