use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::i18n::Language;
use crate::models::{
    AppMode, Axis3D, ExternalWindowMode, LayoutMode, OverlayAlign, PlaybackMode, QualityMode,
    SponsorCategory, ThemePreset, VizStyle,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// UI language: "uk", "ru", or "en"
    pub language: Language,
    /// Optional browser for yt-dlp `--cookies-from-browser` (e.g. "firefox", "chromium", "brave")
    #[serde(alias = "browser", alias = "cookies_from_browser")]
    pub cookies_browser: Option<String>,
    /// Default mode: YouTube or YouTubeMusic
    pub app_mode: AppMode,
    /// Default playback mode: WaylandOverlay (1080p GPU), Audio3D, TerminalVideo (Sextant), or ExternalMpv
    pub playback_mode: PlaybackMode,
    /// Alignment hint for WaylandOverlay when Alacritty is half-tiled in Niri ("Auto", "Left", "Right")
    pub overlay_align: OverlayAlign,
    /// Fine pixel nudge for WaylandOverlay if compositor gaps differ from defaults
    pub overlay_offset_x: i32,
    pub overlay_offset_y: i32,
    /// Window positioning mode when ExternalMpv is active on Wayland/Niri
    pub external_window_mode: ExternalWindowMode,
    /// UI color theme (all preserve transparent Alacritty Color::Reset background)
    pub theme: ThemePreset,
    /// Default startup volume (0..100)
    pub default_volume: f64,
    /// Max height (in pixels) for streamed video (e.g. 1080, 1440, 2160, 720)
    pub video_max_height: u32,
    /// Max local audio cache size (`~/.cache/yt-tui/audio/`) in MiB (0 = unlimited)
    pub audio_cache_max_mb: u64,
    /// Directory where explicit downloads (`d`) are saved
    pub download_dir: PathBuf,
    /// Fetch and display SponsorBlock segments on the progress bar
    pub sponsorblock_enabled: bool,
    /// Automatically seek past matched SponsorBlock segments
    pub sponsorblock_auto_skip: bool,
    /// Enabled SponsorBlock categories
    pub sponsorblock_categories: Vec<SponsorCategory>,
    /// Automatically enqueue related / Radio Up Next tracks when queue finishes
    pub autoplay_radio: bool,
    /// Minimum track/video duration (seconds) to save & restore resume position in SQLite
    pub resume_threshold_secs: f64,
    /// Optional extra YouTube / YTM playlist URLs
    pub extra_playlists: Vec<String>,
    /// 3D cover rotation speed multiplier
    pub rotation_speed: f32,
    /// Default 3D rotation axis mode
    pub axis_3d: Axis3D,
    /// Default subpixel rendering quality
    pub quality: QualityMode,
    /// Default audio visualizer style
    pub visualizer: VizStyle,
    /// Default layout orientation
    pub layout: LayoutMode,
    /// Path to Unix IPC socket used when ExternalMpv window is spawned
    pub mpv_socket: String,
}

impl Default for Config {
    fn default() -> Self {
        let dl_dir = dirs::download_dir()
            .or_else(dirs::audio_dir)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("yt-tui");
        Self {
            language: Language::detect_from_env(),
            cookies_browser: None,
            app_mode: AppMode::YouTube,
            playback_mode: PlaybackMode::TerminalVideo,
            overlay_align: OverlayAlign::Auto,
            overlay_offset_x: 0,
            overlay_offset_y: 0,
            external_window_mode: ExternalWindowMode::NiriPip,
            theme: ThemePreset::AlacrittyPastel,
            default_volume: 75.0,
            video_max_height: 1080,
            audio_cache_max_mb: 512,
            download_dir: dl_dir,
            sponsorblock_enabled: true,
            sponsorblock_auto_skip: true,
            sponsorblock_categories: vec![
                SponsorCategory::Sponsor,
                SponsorCategory::Intro,
                SponsorCategory::Outro,
                SponsorCategory::SelfPromo,
                SponsorCategory::Interaction,
                SponsorCategory::MusicOfftopic,
            ],
            autoplay_radio: true,
            resume_threshold_secs: 300.0,
            extra_playlists: Vec::new(),
            rotation_speed: 1.0,
            axis_3d: Axis3D::Orbit3D,
            quality: QualityMode::UltraSextant3D,
            visualizer: VizStyle::Bars,
            layout: LayoutMode::Reference,
            mpv_socket: "/tmp/yt-tui-mpv.sock".to_string(),
        }
    }
}

impl Config {
    pub fn config_dir() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("yt-tui")
    }

    pub fn config_path() -> PathBuf {
        Self::config_dir().join("config.toml")
    }

    pub fn cookies_arg(&self) -> Option<String> {
        self.cookies_browser
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "none")
            .map(ToString::to_string)
    }

    pub fn load_or_create() -> Result<Self> {
        let path = Self::config_path();
        if !path.exists() {
            let cfg = Self::default();
            cfg.save_template()?;
            return Ok(cfg);
        }
        let content = fs::read_to_string(&path)
            .with_context(|| format!("Failed to read config at {}", path.display()))?;
        let cfg: Self = toml::from_str(&content)
            .with_context(|| format!("Failed to parse config at {}", path.display()))?;
        Ok(cfg)
    }

    pub fn save_template(&self) -> Result<()> {
        let dir = Self::config_dir();
        fs::create_dir_all(&dir)?;
        let path = Self::config_path();
        let browser_line = match &self.cookies_browser {
            Some(b) if !b.trim().is_empty() => format!("cookies_browser = \"{}\"", b.trim()),
            _ => "# cookies_browser = \"firefox\"".to_string(),
        };
        let template = format!(
            r#"# Configuration for yt-tui (YouTube & YouTube Music TUI player for Alacritty)
# You can also edit settings interactively inside the app with the `c` key.

# Interface language: "uk" | "ru" | "en"
language = "{lang}"

# Browser for yt-dlp `--cookies-from-browser` (needed for private Likes/Watch Later/Subscriptions)
# Supported: firefox, chromium, brave, vivaldi, edge, opera
{browser_line}

# Default ecosystem: "YouTube" | "YouTubeMusic"
app_mode = "{app_mode:?}"

# Default playback mode: "TerminalVideo" (60fps Sextant in Alacritty), "WaylandOverlay" (FullHD GPU window, `W`), "Audio3D", "ExternalMpv"
playback_mode = "{playback:?}"
overlay_align = "Auto"
overlay_offset_x = 0
overlay_offset_y = 0

# External mpv window placement on Wayland/Niri: "NiriPip" | "NiriTile" | "Default"
external_window_mode = "{ext_mode:?}"

# Color theme: "AlacrittyPastel" | "YouTubeCoral" | "SoundCloudAmber" | "DynamicCover"
theme = "{theme:?}"

# Default startup volume (0..100)
default_volume = {volume:.0}

# Max stream video height (720 recommended for fast TUI/PiP, 1080 for fullscreen mpv)
video_max_height = {max_h}

# LRU temporary audio cache limit in ~/.cache/yt-tui/audio/ (MiB, 0 = unlimited)
audio_cache_max_mb = {audio_cache_mb}

# Download folder for `d`
download_dir = "{dl_dir}"

# SponsorBlock API integration
sponsorblock_enabled = {sb_en}
sponsorblock_auto_skip = {sb_skip}
sponsorblock_categories = ["sponsor", "intro", "outro", "selfpromo", "interaction", "music_offtopic"]

# Auto-enqueue Radio / Up Next when queue ends
autoplay_radio = {radio}

# Save & resume playback position in SQLite for items longer than N seconds
resume_threshold_secs = {resume:.0}

# Optional extra public playlist URLs
extra_playlists = []

# Visual defaults
rotation_speed = {speed:.2}
axis_3d = "{axis:?}"
quality = "{quality:?}"
visualizer = "{viz:?}"
layout = "{layout:?}"
mpv_socket = "{socket}"
"#,
            lang = self.language.code(),
            browser_line = browser_line,
            app_mode = self.app_mode,
            playback = self.playback_mode,
            ext_mode = self.external_window_mode,
            theme = self.theme,
            volume = self.default_volume.clamp(0.0, 100.0),
            max_h = self.video_max_height,
            audio_cache_mb = self.audio_cache_max_mb,
            dl_dir = self.download_dir.display(),
            sb_en = self.sponsorblock_enabled,
            sb_skip = self.sponsorblock_auto_skip,
            radio = self.autoplay_radio,
            resume = self.resume_threshold_secs,
            speed = self.rotation_speed,
            axis = self.axis_3d,
            quality = self.quality,
            viz = self.visualizer,
            layout = self.layout,
            socket = self.mpv_socket,
        );
        fs::write(&path, template)
            .with_context(|| format!("Failed to write config at {}", path.display()))?;
        Ok(())
    }

    pub fn save(&self) -> Result<()> {
        let dir = Self::config_dir();
        fs::create_dir_all(&dir)?;
        let path = Self::config_path();
        let body = toml::to_string_pretty(self).context("Failed to serialize config")?;
        fs::write(&path, body)
            .with_context(|| format!("Failed to write config at {}", path.display()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_config_with_aliases_and_defaults() {
        let cfg: Config = toml::from_str(
            r#"
            language = "uk"
            browser = "firefox"
            theme = "DynamicCover"
            playback_mode = "TerminalVideo"
            "#,
        )
        .unwrap();
        assert_eq!(cfg.language, Language::Uk);
        assert_eq!(cfg.cookies_arg().as_deref(), Some("firefox"));
        assert_eq!(cfg.theme, ThemePreset::DynamicCover);
        assert_eq!(cfg.playback_mode, PlaybackMode::TerminalVideo);
        assert!(cfg.sponsorblock_enabled);
    }
}
