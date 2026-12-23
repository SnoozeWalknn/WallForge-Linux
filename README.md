<p align="center">
  <img src="assets/wallforge.png" alt="WallForge" width="128" />
</p>

<h1 align="center">WallForge</h1>

<p align="center">
  <strong>Native Rust Live Wallpaper Engine for Linux (KDE Plasma 6 Wayland) &amp; Windows</strong><br/>
  Steam Wallpaper Engine scenes (<code>.pkg</code>), VA-API video (<code>libmpv</code>), Web (<code>WebKit2GTK</code>), Live2D &amp; Shadertoy (<code>.glsl</code>)<br/>
  <em>~5.8 MB idle daemon &bull; Zero-flicker hot-swap &bull; Dual-GPU iGPU offloading &bull; Full native Steam Workshop</em>
</p>

<p align="center">
  <a href="https://github.com/SnoozeWalknn/WallForge-Linux/releases/latest"><img src="https://img.shields.io/github/v/release/SnoozeWalknn/WallForge-Linux?color=38bdf8&label=WallForge&style=flat-square" alt="Latest Release" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--only-2b5c8f?style=flat-square" alt="License: GPL-3.0-only" /></a>
  <img src="https://img.shields.io/badge/KDE%20Plasma%206-Wayland-1d4ed8?style=flat-square" alt="KDE Plasma 6 Wayland" />
  <img src="https://img.shields.io/badge/idle%20daemon-5.8%20MB%20RSS-f97316?style=flat-square" alt="5.8 MB Idle RSS" />
  <img src="https://img.shields.io/badge/rust-edition%202024-ea580c?style=flat-square" alt="Rust Edition 2024" />
</p>

---

## Why WallForge?

Built as a high-performance Linux-first fork of [`aliumutidiz/frame-rust`](https://github.com/aliumutidiz/frame-rust) (preserving Windows support), **WallForge** replaces the official Steam Wallpaper Engine on Arch / CachyOS / KDE Plasma 6 Wayland with zero Wine, zero Proton, and zero Electron:

| Capability | What WallForge Does |
| :--- | :--- |
| **True Desktop Wallpaper on Plasma 6** | Composites live GPU DMA-BUF textures directly inside KDE's `io.github.wallforge.wallpaper` (`PipeWireSourceItem`) strictly **behind** your desktop icons, widgets, and right-click menus. |
| **~5.8 MB Pure-Rust Split Daemon** | `frame-daemon` has **zero GTK3/GLib/WebKit dependencies**. It owns the KDE tray icon, playlist timer, IPC socket, virtual-desktop watcher, and Gaming Mode, spawning `wallforge` UI only when opened (0 MB browser RAM at idle). |
| **Dual-GPU iGPU Offloading (`--gpu igpu`)** | Routes `wgpu` (Scene/Live2D/Shadertoy), `libmpv` VA-API (Video), `ffmpeg` (Embedded MP4), and WebKit2GTK WebGL directly to your integrated GPU (`/dev/dri/renderD*`), keeping your discrete GPU 100% free for gaming. |
| **Full Native Steam Workshop (`ISteamUGC`)** | Auto-discovers local `431960`, `defaultprojects`, and `myprojects`, plus live **Discover** carousels, **Workshop** search/filters/pagination, and **1-click Subscribe** with live download progress via a short-lived `--steam-bridge` helper (never sticks Steam on "Playing Wallpaper Engine"). |
| **Zero-Respawn Hot-Swap & Caching** | Reuses the live Wayland `wlr-layer-shell` surface + Vulkan `VkDevice` + swapchain on Scene switches (`FRAME_HOT_SWAP_SOCK`), paired with zero-copy `mmap` `.pkg` open (`~0.08 ms`), on-disk WGSL cache, Vulkan `VkPipelineCache`, and pre-decoded binary RGBA8 texture cache. |
| **Adaptive FPS & Full-Kill Gaming Mode** | Scales down to Idle FPS when inactive (0 FPS while paused/covered/asleep), and completely stops `frame-tools` during active games (`gamescope`, `steam_app_*`, `wine64-preloader`, active Feral GameMode `ClientCount > 0`), resuming cleanly 2s after exit. |
| **Next-Gen Desktop Extras** | Per-virtual-desktop wallpapers (KWin 6 D-Bus), PipeWire audio FFT reactivity + event-driven `pactl subscribe` auto-mute, MPRIS2 media integration, Shadertoy `.glsl` via `naga`, `yt-dlp` stream URLs, 1 Hz CPU/GPU sysfs telemetry (`uTelemetry` / `window.frameTelemetry`), and dynamic KDE Plasma / opt-in Konsole palette sync. |

---

## Measured Linux Benchmarks

**Hardware:** CachyOS (Arch Linux, KDE Plasma 6 Wayland) &bull; **iGPU:** AMD Ryzen 7 9700X (`/dev/dri/renderD129`, `RADV RAPHAEL_MENDOCINO`) &bull; **dGPU:** AMD RX 9060 XT (`0%` load) &bull; **Build:** `lto = "fat"`, `-C target-cpu=native` (median of 3 runs).

| Wallpaper (Steam Workshop) | Engine | Hot-Swap Switch | Per-Frame CPU (p50 / mean) | Live FPS |
| :--- | :--- | ---: | ---: | ---: |
| **Dark Souls Bonfire** (`2325500626`) | Scene (`wgpu`) | **42.0 ms** (`20.4 ms` load) | **104 µs** / 135 µs | 30.0 FPS |
| **Acrimony** (`3725071796`) | Scene (`wgpu`) | **66.9 ms** (`64.8 ms` load) | **368 µs** / 453 µs | 30.0 FPS |
| **Cozy, LoFi Shop** (`3174556087`) | Audio Scene (`wgpu` + PipeWire) | **202.0 ms** (`195.8 ms` load) | **649 µs** / 751 µs | 29.8 FPS |
| **Adventure Time 4K** (`3360328570`, 55 layers / 155 shaders) | 4K Multi-Pass Scene | **429.0 ms** (`416.5 ms` load) | **1.20 ms** / 1.42 ms | 29.7 FPS |
| **Burnout** (`3859055179`, 2560×3200) | Video (`libmpv` VA-API) | 321 ms cold init | — | 60.0 FPS (`0` drops) |
| **Highway In The Clouds** (`2798072874`, 4K) | Video (`libmpv` VA-API) | 347 ms cold init | — | 24.0 FPS (`0` drops) |
| **`.pkg` Archive Open** | `memmap2::Mmap` | **0.08 – 0.12 ms** | — | Zero-copy |
| **`frame-daemon` Idle in KDE Tray** | Pure Rust (`ksni` + `zbus`) | — | — | **5.79 MB RSS** |

---

## Install (Arch / CachyOS — KDE Plasma 6 Wayland)

### 1. Prebuilt Release (Fastest)
Download **`wallforge-v2.6.0-linux-x86_64.tar.gz`** from **[GitHub Releases](https://github.com/SnoozeWalknn/WallForge-Linux/releases/latest)**:

```bash
sudo pacman -S --needed gtk3 gtk-layer-shell webkit2gtk-4.1 mpv ffmpeg libpulse pipewire-pulse
tar -xzf wallforge-v2.6.0-linux-x86_64.tar.gz
cd wallforge-v2.6.0-linux-x86_64
./install.sh
```

### 2. Build From Source
```bash
sudo pacman -S --needed rust gtk3 gtk-layer-shell webkit2gtk-4.1 mpv ffmpeg libpulse pipewire-pulse
git clone https://github.com/SnoozeWalknn/WallForge-Linux.git
cd WallForge-Linux
RUSTFLAGS="-C target-cpu=native" cargo build --release -p frame-daemon -p frame-ui -p frame-tools
./linux/install.sh
```

### Usage & Global Hotkeys
```bash
# Start the ~5.8 MB background daemon (or enable "Start with Linux" in Settings)
~/.local/bin/frame-daemon &

# Open the WallForge manager UI on demand (exits to 0 MB when closed)
~/.local/bin/wallforge

# Bind KDE Global Shortcuts via Unix socket IPC:
echo pause   | socat - UNIX-CONNECT:$XDG_RUNTIME_DIR/frame-rust.sock
echo mute    | socat - UNIX-CONNECT:$XDG_RUNTIME_DIR/frame-rust.sock
echo next    | socat - UNIX-CONNECT:$XDG_RUNTIME_DIR/frame-rust.sock
echo open-ui | socat - UNIX-CONNECT:$XDG_RUNTIME_DIR/frame-rust.sock
```

---

## License & Attribution

- Licensed under **[GPL-3.0-only](LICENSE)**.
- Built on [`aliumutidiz/frame-rust`](https://github.com/aliumutidiz/frame-rust) — credit to upstream for the clean-room Wallpaper Engine `.pkg`/`.tex`/`.mdl`/GLSL→WGSL engine and Windows implementation.
