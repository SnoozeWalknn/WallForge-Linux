//! Linux Steam Workshop (`431960`) browser fetcher using `curl` + Steam's embedded SSR JSON.
//!
//! Runs on a background thread so WebKit2GTK never blocks and never hits browser CORS limits.

use std::collections::BTreeSet;
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};
use serde_json::Value;

const WE_APP_ID: &str = "431960";

/// Query parameters for browsing public Steam Workshop wallpapers.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinuxWorkshopQuery {
    /// Tab identifier (`"discover"` or `"workshop"`).
    #[serde(default)]
    pub tab: String,
    /// Sort mode (`"trend"`, `"totaluniquesubscribers"`, `"toprated"`, `"mostrecent"`).
    #[serde(default)]
    pub sort: String,
    /// Optional search query.
    #[serde(default)]
    pub search: String,
    /// Optional wallpaper type filter (`""`, `"Scene"`, `"Video"`, `"Web"`).
    #[serde(default)]
    pub wallpaper_type: String,
    /// 1-based page number.
    #[serde(default = "default_page")]
    pub page: u32,
}

fn default_page() -> u32 {
    1
}

/// One Steam Workshop item returned to the UI.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinuxWorkshopItem {
    pub id: String,
    pub title: String,
    pub description: String,
    pub preview_url: String,
    pub subscriptions: u64,
    pub wallpaper_type: String,
    pub resolution: Option<String>,
    pub tags: Vec<String>,
    pub installed: bool,
}

/// Paginated Workshop fetch response sent back to the UI.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinuxWorkshopResponse {
    pub tab: String,
    pub page: u32,
    pub total_pages: u32,
    pub total_count: u64,
    pub items: Vec<LinuxWorkshopItem>,
    pub error: Option<String>,
}

/// Fetches a page of public Wallpaper Engine (`431960`) items from `steamcommunity.com`.
pub fn fetch_workshop_page(
    query: &LinuxWorkshopQuery,
    installed_ids: &BTreeSet<String>,
) -> LinuxWorkshopResponse {
    let url = build_workshop_url(query);
    let output = match Command::new("curl")
        .args([
            "-fsSL",
            "--max-time",
            "15",
            "-A",
            "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Chrome/131.0.0.0 Safari/537.36",
            &url,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .output()
    {
        Ok(o) => o,
        Err(err) => {
            return error_response(query, format!("failed to run curl: {err}"));
        }
    };

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return error_response(
            query,
            format!("Steam Workshop request failed: {}", stderr.trim()),
        );
    }

    let html = String::from_utf8_lossy(&output.stdout);
    match parse_workshop_html(&html, query, installed_ids) {
        Ok(resp) => resp,
        Err(err) => error_response(query, err),
    }
}

/// Opens a Steam Workshop item in the local Steam client (`steam://url/CommunityFilePage/<id>`).
pub fn open_in_steam(workshop_id: &str) {
    if !workshop_id.chars().all(|c| c.is_ascii_digit()) || workshop_id.is_empty() {
        return;
    }
    let uri = format!("steam://url/CommunityFilePage/{workshop_id}");
    let _ = std::thread::spawn(move || {
        let _ = Command::new("xdg-open")
            .arg(&uri)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    });
}

/// Opens a Steam Workshop item in the user's web browser.
pub fn open_in_browser(workshop_id: &str) {
    if !workshop_id.chars().all(|c| c.is_ascii_digit()) || workshop_id.is_empty() {
        return;
    }
    let uri = format!("https://steamcommunity.com/sharedfiles/filedetails/?id={workshop_id}");
    let _ = std::thread::spawn(move || {
        let _ = Command::new("xdg-open")
            .arg(&uri)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    });
}

fn error_response(query: &LinuxWorkshopQuery, msg: String) -> LinuxWorkshopResponse {
    LinuxWorkshopResponse {
        tab: query.tab.clone(),
        page: query.page.max(1),
        total_pages: 1,
        total_count: 0,
        items: Vec::new(),
        error: Some(msg),
    }
}

fn build_workshop_url(query: &LinuxWorkshopQuery) -> String {
    let sort = match query.sort.as_str() {
        "toprated" | "mostrecent" | "totaluniquesubscribers" | "trend" => query.sort.as_str(),
        _ => "trend",
    };
    let page = query.page.clamp(1, 1000);
    let mut url = format!(
        "https://steamcommunity.com/workshop/browse/?appid={WE_APP_ID}&browsesort={sort}&section=readytouseitems&actualsort={sort}&p={page}&numperpage=30"
    );
    if sort == "trend" {
        url.push_str("&days=7");
    }
    let search = query.search.trim();
    if !search.is_empty() {
        url.push_str("&searchtext=");
        url.push_str(&percent_encode(search));
    }
    let wp_type = query.wallpaper_type.trim();
    if !wp_type.is_empty() && !wp_type.eq_ignore_ascii_case("all") {
        url.push_str("&requiredtags%5B%5D=");
        url.push_str(&percent_encode(wp_type));
    }
    url
}

fn parse_workshop_html(
    html: &str,
    query: &LinuxWorkshopQuery,
    installed_ids: &BTreeSet<String>,
) -> Result<LinuxWorkshopResponse, String> {
    let json_val = extract_ssr_results_json(html)
        .ok_or_else(|| "Steam Workshop listing payload not found in HTML response".to_string())?;

    let page = json_val
        .get("current_page")
        .and_then(Value::as_u64)
        .unwrap_or(u64::from(query.page.max(1))) as u32;
    let total_pages = json_val
        .get("total_pages")
        .and_then(Value::as_u64)
        .unwrap_or(1) as u32;
    let total_count = json_val
        .get("total_count")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let results = json_val
        .get("results")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let mut items = Vec::with_capacity(results.len());
    for entry in results {
        let Some(id) = entry.get("publishedfileid").and_then(Value::as_str) else {
            continue;
        };
        let title = entry
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("Untitled")
            .trim()
            .to_string();
        let description = entry
            .get("short_description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let raw_preview = entry
            .get("preview_url")
            .and_then(Value::as_str)
            .unwrap_or("");
        let preview_url = if raw_preview.is_empty() || raw_preview.contains('?') {
            raw_preview.to_string()
        } else {
            format!(
                "{raw_preview}?imw=400&imh=400&ima=fit&impolicy=Letterbox&imcolor=%23000000&letterbox=false"
            )
        };
        let subscriptions = entry
            .get("subscriptions")
            .and_then(Value::as_u64)
            .unwrap_or(0);

        let mut tags = Vec::new();
        let mut wallpaper_type = "Scene".to_string();
        let mut resolution = None;
        let mut is_application = false;

        if let Some(arr) = entry.get("tags").and_then(Value::as_array) {
            for t in arr {
                let name = t
                    .get("display_name")
                    .or_else(|| t.get("tag"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if name.is_empty() {
                    continue;
                }
                match name {
                    "Application" => is_application = true,
                    "Scene" | "Video" | "Web" => wallpaper_type = name.to_string(),
                    r if r.contains(" x ") || r.contains("4K") || r.contains("Dual") => {
                        resolution = Some(r.to_string());
                    }
                    "Wallpaper" => {}
                    other => tags.push(other.to_string()),
                }
            }
        }
        if is_application {
            continue;
        }

        items.push(LinuxWorkshopItem {
            id: id.to_string(),
            title,
            description,
            preview_url,
            subscriptions,
            wallpaper_type,
            resolution,
            tags,
            installed: installed_ids.contains(id),
        });
    }

    Ok(LinuxWorkshopResponse {
        tab: query.tab.clone(),
        page,
        total_pages,
        total_count,
        items,
        error: None,
    })
}

fn extract_ssr_results_json(html: &str) -> Option<Value> {
    if let Some(marker) = html.find(r#"{\"eresult\":1,"#) {
        let slice = &html[marker..];
        let mut raw = String::with_capacity(64 * 1024);
        let mut chars = slice.chars().peekable();
        let mut depth: i32 = 0;
        let mut in_str = false;

        while let Some(c) = chars.next() {
            let ch = if c == '\\' {
                match chars.peek().copied() {
                    Some('"') => {
                        chars.next();
                        '"'
                    }
                    Some('\\') => {
                        chars.next();
                        '\\'
                    }
                    Some('/') => {
                        chars.next();
                        '/'
                    }
                    _ => c,
                }
            } else {
                c
            };

            raw.push(ch);
            if ch == '"' {
                let bs = raw[..raw.len() - 1]
                    .chars()
                    .rev()
                    .take_while(|&x| x == '\\')
                    .count();
                if bs % 2 == 0 {
                    in_str = !in_str;
                }
            } else if !in_str {
                if ch == '{' {
                    depth += 1;
                } else if ch == '}' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
            }
            if raw.len() > 1_500_000 {
                break;
            }
        }
        if let Ok(v) = serde_json::from_str::<Value>(&raw)
            && v.get("results").is_some()
        {
            return Some(v);
        }
    }

    if let Some(marker) = html.find(r#"{"eresult":1,"#) {
        let slice = &html[marker..];
        let mut depth: i32 = 0;
        let mut in_str = false;
        let mut escaped = false;
        for (idx, ch) in slice.char_indices() {
            if in_str {
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == '"' {
                    in_str = false;
                }
            } else if ch == '"' {
                in_str = true;
            } else if ch == '{' {
                depth += 1;
            } else if ch == '}' {
                depth -= 1;
                if depth == 0 {
                    if let Ok(v) = serde_json::from_str::<Value>(&slice[..=idx])
                        && v.get("results").is_some()
                    {
                        return Some(v);
                    }
                    break;
                }
            }
        }
    }
    None
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push('+'),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}
