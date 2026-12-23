//! Pure-Rust dynamic wallpaper palette extractor & KDE Plasma 6 / optional Konsole color sync.
//!
//! Uses fast k-means color quantization on the cached 256×256 wallpaper thumbnail to derive a
//! cohesive dark desktop palette (`background`, `surface`, `accent`, `accent_secondary`,
//! `foreground`, `muted`) with automatic backup and restore of the user's original KDE scheme.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Cohesive 6-color dark palette derived from a wallpaper image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DynamicPalette {
    pub background: [u8; 3],
    pub surface: [u8; 3],
    pub accent: [u8; 3],
    pub accent_secondary: [u8; 3],
    pub foreground: [u8; 3],
    pub muted: [u8; 3],
}

impl DynamicPalette {
    /// Extracts a cohesive dark palette from raw RGB pixels (`len == pixels * 3`).
    #[must_use]
    pub fn from_rgb_pixels(rgb: &[u8]) -> Self {
        if rgb.len() < 3 {
            return Self::fallback();
        }
        // Sample up to ~2048 pixels evenly for sub-millisecond quantization.
        let total_px = rgb.len() / 3;
        let stride = (total_px / 2048).max(1);
        let mut samples: Vec<[f32; 3]> = Vec::with_capacity(total_px / stride + 1);
        for i in (0..total_px).step_by(stride) {
            let b = i * 3;
            samples.push([f32::from(rgb[b]), f32::from(rgb[b + 1]), f32::from(rgb[b + 2])]);
        }
        if samples.is_empty() {
            return Self::fallback();
        }

        // 5-cluster k-means (8 iterations).
        const K: usize = 5;
        let mut centers = [[30.0f32; 3]; K];
        for (ci, c) in centers.iter_mut().enumerate() {
            let idx = (ci * samples.len()) / K;
            *c = samples[idx.min(samples.len() - 1)];
        }

        for _ in 0..8 {
            let mut sums = [[0.0f32; 3]; K];
            let mut counts = [0u32; K];
            for s in &samples {
                let mut best_k = 0;
                let mut best_d = f32::MAX;
                for (k, c) in centers.iter().enumerate() {
                    let dr = s[0] - c[0];
                    let dg = s[1] - c[1];
                    let db = s[2] - c[2];
                    let d = dr * dr + dg * dg + db * db;
                    if d < best_d {
                        best_d = d;
                        best_k = k;
                    }
                }
                sums[best_k][0] += s[0];
                sums[best_k][1] += s[1];
                sums[best_k][2] += s[2];
                counts[best_k] += 1;
            }
            for k in 0..K {
                if counts[k] > 0 {
                    let n = counts[k] as f32;
                    centers[k] = [sums[k][0] / n, sums[k][1] / n, sums[k][2] / n];
                }
            }
        }

        // Pick most vibrant cluster as primary accent, second most vibrant as secondary accent.
        let mut ranked: Vec<(f32, [u8; 3])> = centers
            .iter()
            .map(|c| {
                let r = c[0].clamp(0.0, 255.0);
                let g = c[1].clamp(0.0, 255.0);
                let b = c[2].clamp(0.0, 255.0);
                let max = r.max(g).max(b);
                let min = r.min(g).min(b);
                let sat = if max > 1.0 { (max - min) / max } else { 0.0 };
                let lum = (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;
                // Prefer vivid mid-bright tones for accents.
                let score = sat * (1.0 - (lum - 0.55).abs());
                (score, [r as u8, g as u8, b as u8])
            })
            .collect();
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0));

        let accent = ensure_visible_accent(ranked[0].1);
        let accent_secondary = ensure_visible_accent(ranked.get(1).map(|x| x.1).unwrap_or(accent));
        // Dark tinted background & surface derived from the accent hue.
        let background = [
            (18 + u16::from(accent[0]) / 14).min(40) as u8,
            (22 + u16::from(accent[1]) / 14).min(44) as u8,
            (28 + u16::from(accent[2]) / 14).min(52) as u8,
        ];
        let surface = [
            background[0].saturating_add(12),
            background[1].saturating_add(14),
            background[2].saturating_add(16),
        ];

        Self {
            background,
            surface,
            accent,
            accent_secondary,
            foreground: [232, 238, 246],
            muted: [148, 163, 184],
        }
    }

    /// Extracts a palette from an image file on disk (`jpg`/`png`/`webp`/`gif`).
    #[must_use]
    pub fn from_image_path(path: &Path) -> Option<Self> {
        let img = image::open(path).ok()?.thumbnail(128, 128).to_rgb8();
        Some(Self::from_rgb_pixels(img.as_raw()))
    }

    const fn fallback() -> Self {
        Self {
            background: [19, 26, 34],
            surface: [27, 38, 51],
            accent: [59, 130, 196],
            accent_secondary: [43, 92, 143],
            foreground: [232, 238, 246],
            muted: [148, 163, 184],
        }
    }
}

fn ensure_visible_accent(c: [u8; 3]) -> [u8; 3] {
    let lum = 0.299 * f32::from(c[0]) + 0.587 * f32::from(c[1]) + 0.114 * f32::from(c[2]);
    if lum < 70.0 {
        [
            c[0].saturating_add(70),
            c[1].saturating_add(70),
            c[2].saturating_add(70),
        ]
    } else {
        c
    }
}

fn rgb_csv(c: [u8; 3]) -> String {
    format!("{},{},{}", c[0], c[1], c[2])
}

fn data_home() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(std::env::temp_dir)
}

fn backup_scheme_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("frame-rust").join("original_kde_scheme.txt")
}

/// Applies the extracted [`DynamicPalette`] to KDE Plasma 6 (`FrameRustDynamic.colors`) and
/// optionally writes a dedicated `~/.local/share/konsole/FrameRustDynamic.colorscheme` file
/// without modifying any existing user Konsole schemes.
pub fn apply_full_kde_palette(palette: &DynamicPalette, sync_konsole: bool) {
    // Save user's original KDE color scheme once before overriding.
    let backup_path = backup_scheme_path();
    if !backup_path.is_file()
        && let Ok(out) = Command::new("kreadconfig6")
            .args(["--file", "kdeglobals", "--group", "General", "--key", "ColorScheme"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
    {
        let orig = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !orig.is_empty() && orig != "FrameRustDynamic" {
            if let Some(p) = backup_path.parent() {
                let _ = fs::create_dir_all(p);
            }
            let _ = fs::write(&backup_path, orig);
        }
    }

    let schemes_dir = data_home().join("color-schemes");
    let _ = fs::create_dir_all(&schemes_dir);
    let scheme_path = schemes_dir.join("FrameRustDynamic.colors");
    let bg = rgb_csv(palette.background);
    let surf = rgb_csv(palette.surface);
    let acc = rgb_csv(palette.accent);
    let acc2 = rgb_csv(palette.accent_secondary);
    let fg = rgb_csv(palette.foreground);
    let muted = rgb_csv(palette.muted);

    let kde_colors = format!(
        "[ColorEffects:Disabled]\nColor={muted}\n\n\
         [Colors:Button]\nBackgroundAlternate={surf}\nBackgroundNormal={surf}\nDecorationFocus={acc}\nDecorationHover={acc2}\nForegroundNormal={fg}\n\n\
         [Colors:Selection]\nBackgroundAlternate={acc2}\nBackgroundNormal={acc}\nForegroundNormal=255,255,255\n\n\
         [Colors:View]\nBackgroundAlternate={surf}\nBackgroundNormal={bg}\nDecorationFocus={acc}\nDecorationHover={acc2}\nForegroundInactive={muted}\nForegroundNormal={fg}\n\n\
         [Colors:Window]\nBackgroundAlternate={surf}\nBackgroundNormal={bg}\nDecorationFocus={acc}\nDecorationHover={acc2}\nForegroundInactive={muted}\nForegroundNormal={fg}\n\n\
         [General]\nColorScheme=FrameRustDynamic\nName=FrameRust Dynamic\nAccentColor={acc}\n\n\
         [WM]\nactiveBackground={bg}\nactiveForeground={fg}\ninactiveBackground={bg}\ninactiveForeground={muted}\n"
    );
    if fs::write(&scheme_path, kde_colors).is_ok() {
        let _ = std::thread::spawn(|| {
            let _ = Command::new("plasma-apply-colorscheme")
                .arg("FrameRustDynamic")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        });
    }

    if sync_konsole {
        let konsole_dir = data_home().join("konsole");
        let _ = fs::create_dir_all(&konsole_dir);
        let konsole_path = konsole_dir.join("FrameRustDynamic.colorscheme");
        let konsole_cfg = format!(
            "[Background]\nColor={bg}\n\n\
             [BackgroundIntense]\nColor={surf}\n\n\
             [Foreground]\nColor={fg}\n\n\
             [ForegroundIntense]\nColor=255,255,255\n\n\
             [Color4]\nColor={acc}\n\n\
             [Color4Intense]\nColor={acc2}\n\n\
             [General]\nDescription=FrameRust Dynamic\nOpacity=0.95\n"
        );
        let _ = fs::write(konsole_path, konsole_cfg);
    }
}

/// Restores the user's backed-up original KDE Plasma color scheme when dynamic palette sync is disabled.
pub fn restore_original_kde_scheme() {
    let backup_path = backup_scheme_path();
    let Ok(orig) = fs::read_to_string(&backup_path) else {
        return;
    };
    let name = orig.trim().to_string();
    if name.is_empty() || name == "FrameRustDynamic" {
        return;
    }
    let _ = fs::remove_file(&backup_path);
    let _ = std::thread::spawn(move || {
        let _ = Command::new("plasma-apply-colorscheme")
            .arg(&name)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_vivid_accent_and_dark_surface_from_rgb_pixels() {
        // Synthetic 64x64 image: mostly dark navy + bright cyan patch
        let mut rgb = Vec::with_capacity(64 * 64 * 3);
        for i in 0..(64 * 64) {
            if i % 4 == 0 {
                rgb.extend_from_slice(&[30, 190, 240]);
            } else {
                rgb.extend_from_slice(&[15, 20, 30]);
            }
        }
        let pal = DynamicPalette::from_rgb_pixels(&rgb);
        // Background stays dark, accent picks up high blue/green channel
        assert!(pal.background[0] <= 45 && pal.background[1] <= 50 && pal.background[2] <= 60);
        assert!(pal.accent[2] > pal.accent[0]);
        assert!(pal.surface[0] >= pal.background[0]);
    }
}
