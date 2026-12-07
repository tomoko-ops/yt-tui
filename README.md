<div align="center">

# 🎬 yt-tui

**60 FPS terminal YouTube & YouTube Music client in Rust, built for Alacritty 0.17.0 — featuring `libmpv` Sextant video, 3D rotating covers, SponsorBlock, live PipeWire spectrum visualizer, and Niri Wayland integration.**

**English** | **[Русская версия](README.ru.md)**

[![Rust](https://img.shields.io/badge/Rust-1.86%2B-orange?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/Linux-Arch%20%2F%20Wayland-1793D1?logo=archlinux&logoColor=white)](https://archlinux.org/)
[![Terminal](https://img.shields.io/badge/Alacritty-0.17.0%2060FPS-F46D01)](https://alacritty.org/)
[![License: MIT](https://img.shields.io/badge/License-MIT-c47c74.svg)](LICENSE)
[![CI](https://github.com/tomoko-ops/yt-tui/actions/workflows/ci.yml/badge.svg)](https://github.com/tomoko-ops/yt-tui/actions/workflows/ci.yml)

</div>

---

## ✨ Features

- **⚡ Native 60 FPS Engine for Alacritty 0.17.0** (no Sixel or Kitty Graphics needed):
  - 16 ms render loop wrapped in **DEC Mode 2026 Synchronized Output** (`\x1b[?2026h` ... `\x1b[?2026l`) for tear-free updates.
  - **Two distinct video paths + Audio (`W` & `V`)**:
    1. **60 FPS In-Terminal TUI Video (`TerminalVideo`, default)**: embedded `libmpv` SW render quantized in parallel with `rayon` into **2×3 Unicode Sextants (`U+1FB00..U+1FB3B`)** inside Alacritty — stays 100% homogeneous with your terminal palette & transparency, never overlaps other windows (`f` for TUI fullscreen).
    2. **Native FullHD 1080p/4K GPU Window (`WaylandOverlay`, `W` key)**: opens/closes instantaneously with zero reload/audio gap via a real Wayland `xdg_toplevel` + EGL/GLESv2 + `libmpv` OpenGL (`hwdec=auto-safe`) window that tiles natively inside Niri, supports `f` fullscreen and `Space` / `←` / `→` / `↑` / `↓` / `n` / `p` / `Esc` without overlapping other apps.
    3. **Audio + 3D Rotating Cover (`Audio3D`)**: parallel ray-traced 3D cover with 2×2 RGSS MSAA supporting both **1:1 vinyl artwork** (YouTube Music) and **16:9 widescreen cards** (YouTube thumbnails without side-cropping).
    4. **Standalone GPU Window (`ExternalMpv`)**: seamless `time_pos` handoff to standalone Wayland `mpv` (`--vo=gpu-next --hwdec=auto-safe`) with optional **Niri IPC** auto-placement (PiP floating or side-by-side tiling).
- **🎵 YouTube ↔ YouTube Music Switcher (`m`)**:
  - Dedicated search endpoints (`WEB` vs `WEB_REMIX`), search filters (`F`: Videos / Songs / Channels / Playlists), live search autocomplete suggestions, and infinite **Radio / Up Next** autoplay.
- **🛡️ SponsorBlock on the Progress Bar (`b`)**:
  - Fetches `sponsor.ajay.app` segments, renders color-coded markers right onto the timeline (`sponsor`, `intro`, `outro`, `selfpromo`, `interaction`, `music_offtopic`), and auto-skips them cleanly.
- **📑 Chapters, Live Lyrics/Subtitles & Comments (`F1`–`F4`)**:
  - Interactive chapter timestamps (press `Enter` to seek), real-time synced subtitles / YouTube Music lyrics, and video description + top comments.
- **🔊 60 FPS PipeWire Spectrum Visualizer & MPRIS2**:
  - Real-time `parec` + pure-Rust radix-2 FFT visualizer (`Bars`, `Mirror`, `Wave`, `Off`) and active output sink detection (`pactl`/`wpctl`).
  - **MPRIS2 (`zbus`)** D-Bus integration (`org.mpris.MediaPlayer2.yt_tui`) for media keys, headphones, and Waybar / SwayNC widgets.
- **🎨 Transparent UI & Adaptive Themes (`t`)**:
  - Uses `Color::Reset` everywhere to preserve Alacritty's window transparency.
  - Themes: `AlacrittyPastel`, `YouTubeCoral`, `SoundCloudAmber`, and **`DynamicCover`** (extracts and smoothly lerps accent colors from the active cover art).
- **💾 SQLite Persistence, Offline Audio Cache & Downloads (`d`)**:
  - SQLite (`~/.cache/yt-tui/yt-tui.db`) stores playback history, automatic resume positions for long videos (>5 min), bookmarked channels (with public RSS feed support even without cookies), and cached lists.
  - LRU local audio cache (`~/.cache/yt-tui/audio/`) and `d` download menu (`Opus`, `M4A`, `1080p60 MKV`, `720p MKV`) with embedded cover art and metadata.
- **🌐 Multilingual UI**: Ukrainian (`uk`), Russian (`ru`), and English (`en`) — switchable in Settings (`c`) or via `--lang`.

---

## 📦 Dependencies

### Required
- **`mpv` / `libmpv`** (`mpv` + headers when building from source) — embedded 60 FPS playback & external GPU video mode
- **`yt-dlp`** — authenticated feeds (`--cookies-from-browser`), playlists, stream extraction, and downloads
- **`ffmpeg`** — media muxing and embedding cover art / metadata tags

### Optional
- **`alacritty` (>= 0.17.0)** — GPU-accelerated `builtin_box_drawing` for 2×3 Sextants and DEC 2026 synchronized output
- **`pipewire-pulse` (`parec`, `pactl`)** — 60 FPS live spectrum visualizer and audio device name
- **`niri`** — automatic Wayland PiP / tiling window placement in `ExternalMpv` mode

### Distro Packages

**Arch Linux / EndeavourOS:**
```bash
sudo pacman -S --needed mpv yt-dlp ffmpeg wayland libglvnd rust pipewire-pulse alacritty
```

**Ubuntu / Debian:**
```bash
sudo apt install mpv libmpv-dev yt-dlp ffmpeg pkg-config libwayland-dev libegl-dev libgles2-mesa-dev pulseaudio-utils
```

**Fedora:**
```bash
sudo dnf install mpv mpv-devel yt-dlp ffmpeg pkgconf-pkg-config wayland-devel mesa-libEGL-devel mesa-libGLES-devel pulseaudio-utils
```

---

## 🚀 Installation

### Arch Linux / EndeavourOS (`makepkg`)
```bash
git clone https://github.com/tomoko-ops/yt-tui.git
cd yt-tui
makepkg -si
```
Or rebuild/update anytime with:
```bash
make install
```

### Cargo (any Linux)
```bash
git clone https://github.com/tomoko-ops/yt-tui.git
cd yt-tui
cargo install --path .
```

---

## ⚙️ Configuration

On first launch, `yt-tui` creates `~/.config/yt-tui/config.toml` (also editable in-app via **`c`**):

```toml
language = "en"                  # "uk" | "ru" | "en"
# cookies_browser = "firefox"    # firefox, chromium, brave, vivaldi, edge, opera
app_mode = "YouTube"             # "YouTube" | "YouTubeMusic"
playback_mode = "TerminalVideo" # "TerminalVideo" | "WaylandOverlay" | "Audio3D" | "ExternalMpv"
overlay_align = "Auto"           # "Auto" | "Left" | "Right"
external_window_mode = "NiriPip" # "NiriPip" | "NiriTile" | "Default"
theme = "AlacrittyPastel"        # "AlacrittyPastel" | "YouTubeCoral" | "SoundCloudAmber" | "DynamicCover"
default_volume = 75
video_max_height = 1080
audio_cache_max_mb = 512
sponsorblock_enabled = true
sponsorblock_auto_skip = true
autoplay_radio = true
resume_threshold_secs = 300
```

---

## ⌨️ Keybindings

| Key | Action |
|---|---|
| `1`–`6` / `Tab` | Switch tabs: **Feed** / **Likes** / **Watch Later** / **Playlists** / **Search** / **History** |
| `F1`–`F4` | Right pane: **List** / **Chapters** / **Lyrics & Subtitles** / **Description & Comments** |
| `W` / `P` | Toggle Fullscreen (`W`) or Floating PiP (`P`) `1080p`/`4K` GPU Wayland window (`i` inside window switches between them) |
| `V` / `Q` | Cycle playback (**Sextant** / **FullHD win** / **Audio 3D** / **mpv win**) / Stream resolution (`1080p`–`4K`) |
| `f` | Toggle fullscreen (native fullscreen on FullHD window or TUI Sextant fullscreen) |
| `m` / `F` | Toggle **YouTube ↔ YouTube Music** / Cycle search filter |
| `↑`/`↓` or `j`/`k` | Navigate list (with 3D cover preview) or scroll details |
| `Enter` | Play item / open playlist or channel / jump to chapter |
| `Space` | Play / Pause |
| `n` / `p` | Next / Previous item |
| `←` / `→` | Seek ±5s (also click anywhere on the progress bar) |
| `+` / `-` | Volume ±5% |
| `s` / `l` / `b` | Toggle **Shuffle** / **Repeat** / **SponsorBlock auto-skip** |
| `v` / `g` / `e` / `t` / `w` | Cycle **3D Axis** / **Quality** / **Visualizer** / **Theme** / **Layout** |
| `/` | Search YouTube/YTM (on Search tab, with live suggestions) or filter list |
| `a` | Bookmark / unbookmark channel to local SQLite Feed |
| `d` | Open download menu (`Opus`, `M4A`, `1080p60`, `720p`) |
| `c` / `?` / `r` | Settings / Help / Refresh active tab |
| `q` / `Ctrl+C` | Clean exit (saves resume timestamp & shuts down `libmpv`/`mpv`) |

---

## 🛠️ Architecture

```text
yt-tui/
├── Cargo.toml
├── PKGBUILD / Makefile / yt-tui.desktop
└── rs/
    ├── main.rs               # CLI flags, LC_NUMERIC=C, 60 FPS loop + DEC 2026 sync
    ├── app.rs                # State machine, queue, Radio autoplay, mouse/keyboard
    ├── ui.rs                 # Transparent Ratatui UI, SponsorBlock bar, modals
    ├── i18n.rs               # Ukrainian, Russian, and English localizations
    ├── config.rs             # ~/.config/yt-tui/config.toml
    ├── cache.rs              # SQLite DB, cover art upgrader, LRU audio cache, downloads
    ├── models.rs             # MediaItem, VideoDetails, SponsorSegment, PlayerState
    ├── youtube/
    │   ├── innertube.rs      # InnerTube search, suggest, next, chapters, lyrics, comments, RSS
    │   ├── ytdlp.rs          # Authenticated yt-dlp playlists/likes/subscriptions
    │   └── sponsorblock.rs   # SponsorBlock REST client & skip logic
    ├── player/
    │   ├── libmpv_ffi.rs     # Safe libmpv 2.5 FFI (OpenGL + SW render contexts)
    │   ├── wayland_overlay.rs# Native xdg_toplevel + EGL/GLESv2 FullHD window
    │   ├── engine.rs         # Unified 60 FPS Wayland GL / Sextant / external mpv engine
    │   ├── niri.rs           # Real-time Niri event-stream tracker & PiP/tiling IPC
    │   ├── audio_viz.rs      # 60 FPS PipeWire parec + pure-Rust radix-2 FFT
    │   └── mpris.rs          # D-Bus MPRIS2 server (zbus)
    └── render/
        ├── render3d.rs       # Parallel 3D ray-caster (1:1 vinyl & 16:9 card) + Sextants
        ├── video_tui.rs      # Parallel rgb0 -> 2x3 Sextant video quantizer
        └── theme.rs          # Presets + dynamic accent extraction from cover art
```

---

## 📄 License

[MIT](LICENSE)
