<div align="center">

# 🎬 yt-tui

**Терминальный YouTube и YouTube Music клиент на Rust с честными 60 FPS для Alacritty 0.17.0 — встроенное видео через `libmpv` (секстанты 2×3), 3D-обложки, SponsorBlock, живой визуализатор PipeWire и интеграция с Niri.**

**[English](README.md)** | **Русская версия**

[![Rust](https://img.shields.io/badge/Rust-1.86%2B-orange?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/Linux-Arch%20%2F%20Wayland-1793D1?logo=archlinux&logoColor=white)](https://archlinux.org/)
[![Terminal](https://img.shields.io/badge/Alacritty-0.17.0%2060FPS-F46D01)](https://alacritty.org/)
[![License: MIT](https://img.shields.io/badge/License-MIT-c47c74.svg)](LICENSE)
[![CI](https://github.com/tomoko-ops/yt-tui/actions/workflows/ci.yml/badge.svg)](https://github.com/tomoko-ops/yt-tui/actions/workflows/ci.yml)

</div>

---

## ✨ Возможности

- **⚡ Настоящий движок 60 FPS для Alacritty 0.17.0** (без Kitty Graphics и Sixel):
  - Цикл рендеринга 16 мс (60 FPS) с **DEC Mode 2026 Synchronized Output** (`\x1b[?2026h` ... `\x1b[?2026l`) — полное отсутствие мерцания и разрывов кадра.
  - **Две раздельные функции для видео + Аудио (`W` и `V`)**:
    1. **Однородное TUI-видео 60 FPS (`TerminalVideo`, по умолчанию)**: встроенный SW-рендер `libmpv` квантуется в реальном времени на `rayon` в **Unicode-секстанты `2×3`** прямо внутри Alacritty — не перекрывает другие окна и органично сидит в полупрозрачном терминале (`f` — TUI-фулскрин).
    2. **Отдельное нативное FullHD 1080p/4K GPU-окно (`WaylandOverlay`, клавиша `W`)**: мгновенно открывается/закрывается без перезапуска потока и разрыва звука как настоящее Wayland-окно (`xdg_toplevel` + EGL/GLESv2 + `libmpv` OpenGL, `hwdec=auto-safe`). Оно тайлится/скроллится нативно в Niri, никогда не наслаивается на другие окна, поддерживает фулскрин (`f`) и хоткеи (`Space`, `←`/`→`, `↑`/`↓`, `n`/`p`, `Esc`).
    3. **Аудио + 3D-обложка (`Audio3D`)**: многопоточный 3D ray-caster с `2×2` RGSS MSAA и автоматической геометрией — **квадратный винил `1:1`** для YouTube Music и **широкая карточка `16:9`** для превью YouTube без обрезки краёв.
    4. **Внешнее окно `mpv` (`ExternalMpv`)**: мгновенный переход с той же секунды (`time_pos`) в отдельный процесс `mpv` (`--vo=gpu-next --hwdec=auto-safe`) с авто-позиционированием через **Niri IPC** (PiP или тайлинг рядом).
- **🎵 Переключатель `YouTube ↔ YouTube Music` (`m`)**:
  - Отдельные InnerTube-эндпоинты (`WEB` и `WEB_REMIX`), фильтры поиска (`F`: Видео / Треки / Каналы / Плейлисты), живые подсказки при наборе и бесконечное **Радио / Up Next**.
- **🛡️ SponsorBlock на шкале прогресса (`b`)**:
  - Загружает сегменты с `sponsor.ajay.app`, подсвечивает их разными цветами прямо на прогресс-баре (`sponsor`, `intro`, `outro`, `selfpromo`, `interaction`, `music_offtopic`) и автоматически перематывает.
- **📑 Главы, живые субтитры / Lyrics и комментарии (`F1`–`F4`)**:
  - Интерактивный список глав (прыжок по `Enter`), синхронизированный текст песен и субтитры с подсветкой текущей строки, описание и топ комментариев.
- **🔊 60 FPS PipeWire-визуализатор и MPRIS2**:
  - Анализ спектра в реальном времени (`parec` + чистый Rust FFT, стили: `Столбики` / `Зеркало` / `Волна` / `Выкл`) и отображение активного аудиовыхода (`pactl`/`wpctl`).
  - **MPRIS2 (`zbus`)** по D-Bus (`org.mpris.MediaPlayer2.yt_tui`) — управление с медиаклавиш, наушников и отображение в Waybar / SwayNC.
- **🎨 Прозрачный интерфейс и адаптивные темы (`t`)**:
  - Везде `Color::Reset` (полностью сохраняется прозрачность окна Alacritty).
  - Темы: `AlacrittyPastel`, `YouTubeCoral`, `SoundCloudAmber` и **`DynamicCover`** (автоматически вытягивает акцент из обложки текущего трека и плавно переливает цвета).
- **💾 SQLite-кеш, офлайн-аудио и загрузка (`d`)**:
  - SQLite (`~/.cache/yt-tui/yt-tui.db`) хранит историю, позиции возобновления для длинных видео (>5 мин), закладки на каналы (`a`, с подгрузкой по публичному RSS даже без cookies) и кеш списков.
  - LRU-кеш прослушанного аудио (`~/.cache/yt-tui/audio/`) и меню скачивания по `d` (`Opus`, `M4A`, `1080p60 MKV`, `720p MKV`) с вшиванием обложки и метаданных.
- **🌐 Три языка интерфейса**: Украинский (`uk`), Русский (`ru`) и Английский (`en`) — выбор в настройках (`c`) или флагом `--lang`.

---

## 📦 Необходимые зависимости

### Обязательные
- **`mpv` / `libmpv`** (на дистрибутивах Debian/Ubuntu при сборке из исходников нужен пакет `libmpv-dev`)
- **`yt-dlp`** — загрузка личных лент (`--cookies-from-browser`), плейлистов, потоков и скачивание
- **`ffmpeg`** — сборка видео и вшивание обложек/тегов при скачивании

### Опциональные
- **`alacritty` (>= 0.17.0)** — GPU-рендеринг секстантов `2×3` и DEC 2026 synchronized output
- **`pipewire-pulse` (`parec`, `pactl`)** — живой 60 FPS аудиовизуализатор и имя устройства вывода
- **`niri`** — авто-размещение внешнего окна `mpv` в режиме PiP / тайлинга

### Установка зависимостей по дистрибутивам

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

## 🚀 Установка и сборка

### Arch Linux / EndeavourOS (нативный пакет `pacman`)
```bash
git clone https://github.com/tomoko-ops/yt-tui.git
cd yt-tui
makepkg -si
```
Для быстрой пересборки и обновления одной командой:
```bash
make install
```

### Через Cargo (любой Linux)
```bash
git clone https://github.com/tomoko-ops/yt-tui.git
cd yt-tui
cargo install --path .
```

---

## ⚙️ Конфигурация

Файл `~/.config/yt-tui/config.toml` создаётся автоматически при первом запуске (и редактируется прямо внутри программы клавишей **`c`**):

```toml
language = "ru"                  # "uk" | "ru" | "en"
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

## ⌨️ Горячие клавиши

| Клавиша | Действие |
|---|---|
| `1`–`6` / `Tab` | Вкладки: **Подписки** / **Лайки** / **Позже** / **Плейлисты** / **Поиск** / **История** |
| `F1`–`F4` | Правая панель: **Список** / **Главы** / **Текст и Субтитры** / **Описание и Комментарии** |
| `W` / `P` | Открыть/закрыть FullHD (`1080p`/`4K`) GPU-окно в **фулскрине (`W`)** или **плавающем PiP (`P`)** (`i` внутри окна переключает их) |
| `V` / `Q` | Режим (**Sextant** / **FullHD окно** / **Аудио 3D** / **окно mpv**) / Разрешение (`1080p`–`4K`) |
| `f` | Полноэкранный режим (нативный в FullHD-окне или TUI Sextant в терминале) |
| `m` / `F` | Переключить **YouTube ↔ YouTube Music** / Фильтр поиска |
| `↑`/`↓` или `j`/`k` | Навигация по списку (с 3D-превью) или прокрутка |
| `Enter` | Запустить видео/трек, открыть плейлист/канал или перейти к главе |
| `Space` | Пауза / Воспроизведение |
| `n` / `p` | Следующий / Предыдущий |
| `←` / `→` | Перемотка ±5 сек (или клик по шкале прогресса) |
| `+` / `-` | Громкость ±5% |
| `s` / `l` / `b` | **Shuffle** / **Повтор** / **SponsorBlock авто-пропуск** |
| `v` / `g` / `e` / `t` / `w` | **3D-ось** / **Качество субпикселей** / **Визуализатор** / **Тема** / **Компоновка** |
| `/` | Поиск в YouTube/YTM (на вкладке Поиск, с подсказками) или фильтр списка |
| `a` | Добавить/удалить канал в локальные закладки (SQLite лента) |
| `d` | Меню скачивания (`Opus`, `M4A`, `1080p60`, `720p`) |
| `c` / `?` / `r` | Настройки / Справка / Обновить вкладку |
| `q` / `Ctrl+C` | Выход с сохранением позиции и завершением `libmpv`/`mpv` |

---

## 📄 Лицензия

[MIT](LICENSE)
