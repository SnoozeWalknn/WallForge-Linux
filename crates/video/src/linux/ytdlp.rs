//! Direct HTTP/HTTPS video & `yt-dlp` stream resolver for Linux `libmpv` wallpapers.
//!
//! Strictly validates URLs (no shell interpolation, `http://`/`https://` only, passed after `--`).

use std::process::{Command, Stdio};

/// Returns `true` only for safe `http://` or `https://` URLs without control chars or leading flags.
#[must_use]
pub fn is_safe_media_url(url: &str) -> bool {
    let u = url.trim();
    (u.starts_with("https://") || u.starts_with("http://"))
        && u.len() <= 2048
        && !u.bytes().any(|b| b.is_ascii_control() || b == b' ')
}

/// Resolves a media URL using `yt-dlp` if installed on `PATH`, returning the direct video stream
/// URL (capped to 1440p for smooth iGPU VA-API playback). Returns the original URL if `yt-dlp`
/// is not installed or if the URL already points directly to a video file.
pub fn resolve_media_url(url: &str) -> Result<String, String> {
    let trimmed = url.trim();
    if !is_safe_media_url(trimmed) {
        return Err("invalid media URL: only http:// and https:// URLs are allowed".into());
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.ends_with(".mp4") || lower.ends_with(".webm") || lower.ends_with(".mkv") {
        return Ok(trimmed.to_string());
    }

    let out = match Command::new("yt-dlp")
        .args([
            "-f",
            "bestvideo[height<=1440]+bestaudio/best[height<=1440]",
            "-g",
            "--no-playlist",
            "--",
            trimmed,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .output()
    {
        Ok(o) => o,
        Err(_) => return Ok(trimmed.to_string()),
    };

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!("yt-dlp resolution failed: {}", stderr.trim()));
    }
    let first_url = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .find(|l| is_safe_media_url(l))
        .map(ToString::to_string)
        .ok_or_else(|| "yt-dlp returned no valid stream URL".to_string())?;
    Ok(first_url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_ytdlp_urls_strictly() {
        assert!(is_safe_media_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ"));
        assert!(is_safe_media_url("http://example.com/loop.mp4"));
        assert!(!is_safe_media_url("file:///etc/passwd"));
        assert!(!is_safe_media_url("--exec=rm -rf /"));
        assert!(!is_safe_media_url("https://example.com/a b.mp4"));
        assert!(!is_safe_media_url("javascript:alert(1)"));
    }
}
