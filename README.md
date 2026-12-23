<p align="center">
  <img src="assets/wallforge.svg" alt="WallForge logo" width="104" />
</p>

<h1 align="center">WallForge</h1>

<p align="center">
  <strong>Ultra-lightweight, native Rust live wallpaper engine for Linux (KDE Plasma 6 Wayland) &amp; Windows</strong><br/>
  Wallpaper Engine scenes (<code>.pkg</code>), hardware-decoded video (<code>libmpv</code> VA-API), Web (<code>WebKit2GTK</code>), Live2D, and Shadertoy (<code>.glsl</code>) — with ~5.8 MB idle daemon RAM and iGPU offloading.
</p>

<p align="center">
  <a href="https://github.com/SnoozeWalknn/frame-rust/releases/latest"><img src="https://img.shields.io/github/v/release/SnoozeWalknn/frame-rust?color=2b5c8f&label=release" alt="Latest Release" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--only-blue.svg" alt="License: GPL-3.0-only" /></a>
  <img src="https://img.shields.io/badge/platform-Linux%20(KDE%20Plasma%206%20Wayland)%20%7C%20Windows-1b2633.svg" alt="Platform: Linux Wayland & Windows" />
  <img src="https://img.shields.io/badge/rust-edition%202024-orange.svg" alt="Rust Edition 2024" />
</p>

> Forked from [`aliumutidiz/frame-rust`](https://github.com/aliumutidiz/frame-rust) and engineered into **WallForge** with full native Linux Wayland & KDE Plasma 6 parity while preserving existing Windows support.

---

## Highlights (Linux / KDE Plasma 6 Wayland)

- **Native Plasma 6 Wallpaper Integration:** Composites live GPU DMA-BUF textures directly behind your desktop icons via `io.github.wallforge.wallpaper` (`PipeWireSourceItem`) — desktop clicks, icons, widgets, and right-click menus always work natively.
- **~5.8 MB Split Daemon (`frame-daemon`):** Pure-Rust background service with **zero GTK3/GLib/WebKit dependencies**. Owns the KDE `ksni` tray icon, playlist timer, Unix IPC socket (`$XDG_RUNTIME_DIR/frame-rust.sock`), KWin 6 virtual desktop watcher, and Gaming Mode. Opens the GUI on demand and exits it back to 0 MB when closed.
- **Dual-GPU iGPU Offloading (`--gpu igpu`):** Explicitly selects your integrated GPU (`/dev/dri/renderD*`, `DRI_PRIME`, `MESA_VK_DEVICE_SELECT`, `LIBVA_DRIVER_NAME=radeonsi`, `FRAME_VAAPI_DEVICE`) across Scene, Live2D, Video (`libmpv` VA-API), Embedded MP4 (`ffmpeg`), and WebKit2GTK WebGL — keeping your discrete GPU 100% free for gaming.
- **Full Steam Workshop Browser (`ISteamUGC`):** Auto-discovers local Steam Workshop (`431960`), `defaultprojects`, and `myprojects`, plus live **Discover** carousels, **Workshop** search/filters/pagination, and 1-click **Subscribe** with real-time download progress via a short-lived `--steam-bridge` subprocess (never leaves Steam stuck on "Playing Wallpaper Engine").
- **Zero-Respawn Hot-Swap & Caching:** Reuses the live Wayland `wlr-layer-shell` surface + Vulkan `VkDevice` + swapchain on Scene → Scene switches (`FRAME_HOT_SWAP_SOCK`), backed by zero-copy `mmap` `.pkg` archives (`~0.08 ms` open), on-disk WGSL cache, Vulkan `VkPipelineCache`, and pre-decoded raw RGBA8 texture cache.
- **Adaptive FPS & Full-Kill Gaming Mode:** Drops render rate to Idle FPS when inactive (0 FPS when paused/covered/asleep), and completely stops `frame-tools` during active games (`gamescope`, `steam_app_*`, `wine64-preloader`, Feral GameMode `ClientCount > 0`) — automatically resuming 2s after exit.
- **Extra Power Features:** Per-virtual-desktop wallpapers (KWin 6 D-Bus), PipeWire audio reactivity + event-driven `pactl subscribe` auto-mute, MPRIS2 media integration, Shadertoy `.glsl` compilation via `naga`, `yt-dlp` stream URLs, 1 Hz CPU/GPU sysfs hardware telemetry (`uTelemetry` / `window.frameTelemetry`), and dynamic KDE Plasma / opt-in Konsole palette sync.

---

## Linux Benchmarks

Measured on **CachyOS (Arch Linux, KDE Plasma 6 Wayland)** — `AMD Ryzen 7 9700X` iGPU (`/dev/dri/renderD129`, `RADV RAPHAEL_MENDOCINO`), discrete `RX 9060 XT` completely idle (`0%`), release build (`lto = "fat"`, `-C target-cpu=native`), median of 3 runs:

| Wallpaper (Steam Workshop) | Type | Hot-Swap Load | Per-Frame CPU (p50 / mean) | Rendered FPS |
| :--- | :--- | ---: | ---: | ---: |
| **Dark Souls Bonfire** (`2325500626`) | Scene | **20.4 ms** (`42 ms` total) | **104 µs** / 135 µs | 30.0 FPS |
| **Acrimony** (`3725071796`) | Scene | **64.8 ms** (`67 ms` total) | **368 µs** / 453 µs | 30.0 FPS |
| **Cozy, LoFi Shop** (`3174556087`) | Audio Scene | **195.8 ms** (`202 ms` total) | **649 µs** / 751 µs | 29.8 FPS |
| **Adventure Time 4K** (`3360328570`, 55 layers / 155 shaders) | 4K Multi-Pass | **416.5 ms** (`429 ms` total) | **1.20 ms** / 1.42 ms | 29.7 FPS |
| **Burnout** (`3859055179`, 2560×3200) | Video (`vaapi`) | 321 ms cold init | — | 60.0 FPS (`0` drops) |
| **Highway In The Clouds** (`2798072874`, 4K) | Video (`vaapi`) | 347 ms cold init | — | 24.0 FPS (`0` drops) |
| **`frame-daemon` idle in KDE tray** | Pure Rust daemon | — | — | **5.79 MB RSS** (`0` WebKit procs) |

---

## Install on Arch / CachyOS (KDE Plasma 6 Wayland)

### Option 1: Prebuilt Release Archive
Download **`wallforge-v2.6.0-linux-x86_64.tar.gz`** from **[GitHub Releases](https://github.com/SnoozeWalknn/frame-rust/releases/latest)**, extract, and run `./install.sh`.

### Option 2: Build from Source
```bash
# Arch / CachyOS runtime & build dependencies
sudo pacman -S --needed rust gtk3 gtk-layer-shell webkit2gtk-4.1 mpv ffmpeg libpulse pipewire-pulse

git clone https://github.com/SnoozeWalknn/frame-rust.git
cd frame-rust
RUSTFLAGS="-C target-cpu=native" cargo build --release -p frame-daemon -p frame-ui -p frame-tools
chmod +x linux/install.sh && ./linux/install.sh
```

### Quick Usage
```bash
# Start the ~5.8 MB background daemon (autostarts on login if enabled)
~/.local/bin/frame-daemon &

# Open the WallForge UI on demand (or click the KDE system tray icon)
~/.local/bin/wallforge

# Run a specific Workshop wallpaper directly from CLI on your iGPU
~/.local/bin/frame-tools run-wallpaper <workshop-id-or-path> --gpu igpu --fps 30
```

---

## License & Credits

- Licensed under **[GPL-3.0-only](LICENSE)**.
- Built on top of [`aliumutidiz/frame-rust`](https://github.com/aliumutidiz/frame-rust) — full credit to upstream for the clean-room Wallpaper Engine `.pkg`/`.tex`/`.mdl`/GLSL-to-WGSL engine and Windows implementation.
