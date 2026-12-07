use serde::{Deserialize, Serialize};

use crate::i18n::{Language, tr};

/// A YouTube video or YouTube Music track.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MediaItem {
    pub id: String,
    pub title: String,
    pub channel: String,
    #[serde(default)]
    pub channel_id: Option<String>,
    pub url: String,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub thumbnail_url: Option<String>,
    #[serde(default)]
    pub view_count: Option<String>,
    #[serde(default)]
    pub published: Option<String>,
    #[serde(default)]
    pub is_music: bool,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub is_playlist: bool,
    #[serde(default)]
    pub is_channel: bool,
}

impl MediaItem {
    pub fn duration_str(&self) -> String {
        match self.duration {
            Some(secs) if secs > 0.0 => format_time(secs),
            _ if self.is_playlist => "playlist".to_string(),
            _ if self.is_channel => "channel".to_string(),
            _ => "--:--".to_string(),
        }
    }
}

/// A YouTube playlist.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Playlist {
    pub id: String,
    pub title: String,
    pub author: String,
    pub url: String,
    #[serde(default)]
    pub track_count: Option<usize>,
    #[serde(default)]
    pub thumbnail_url: Option<String>,
}

/// A locally bookmarked YouTube channel (works even without browser cookies).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChannelBookmark {
    pub channel_id: String,
    pub name: String,
    pub url: String,
    pub thumbnail_url: Option<String>,
}

/// Chapter / timestamp inside a video.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Chapter {
    pub title: String,
    pub start_secs: f64,
}

/// Timed subtitle or synced lyric line.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SubtitleLine {
    pub start_secs: f64,
    pub end_secs: f64,
    pub text: String,
}

/// Video comment entry.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Comment {
    pub author: String,
    pub text: String,
    pub likes: String,
    pub published: String,
}

/// Rich details fetched asynchronously for the currently playing item.
#[derive(Debug, Clone, Default)]
pub struct VideoDetails {
    pub description: String,
    pub chapters: Vec<Chapter>,
    pub comments: Vec<Comment>,
    pub up_next: Vec<MediaItem>,
    pub lyrics: Vec<SubtitleLine>,
    pub lyrics_plain: Option<String>,
}

/// SponsorBlock segment categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SponsorCategory {
    Sponsor,
    Intro,
    Outro,
    #[serde(rename = "selfpromo", alias = "self_promo")]
    SelfPromo,
    Interaction,
    MusicOfftopic,
    Preview,
    Filler,
}

impl SponsorCategory {
    pub fn from_api(s: &str) -> Option<Self> {
        match s.trim() {
            "sponsor" => Some(Self::Sponsor),
            "intro" => Some(Self::Intro),
            "outro" => Some(Self::Outro),
            "selfpromo" | "self_promo" => Some(Self::SelfPromo),
            "interaction" => Some(Self::Interaction),
            "music_offtopic" => Some(Self::MusicOfftopic),
            "preview" => Some(Self::Preview),
            "filler" => Some(Self::Filler),
            _ => None,
        }
    }

    pub fn api_name(self) -> &'static str {
        match self {
            Self::Sponsor => "sponsor",
            Self::Intro => "intro",
            Self::Outro => "outro",
            Self::SelfPromo => "selfpromo",
            Self::Interaction => "interaction",
            Self::MusicOfftopic => "music_offtopic",
            Self::Preview => "preview",
            Self::Filler => "filler",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Sponsor => "sponsor",
            Self::Intro => "intro",
            Self::Outro => "outro",
            Self::SelfPromo => "promo",
            Self::Interaction => "sub",
            Self::MusicOfftopic => "non-music",
            Self::Preview => "preview",
            Self::Filler => "filler",
        }
    }
}

/// Time range returned by SponsorBlock.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SponsorSegment {
    pub uuid: String,
    pub start_secs: f64,
    pub end_secs: f64,
    pub category: SponsorCategory,
}

/// Compact 2x2 halfblock truecolor swatch extracted from thumbnail/cover art.
#[derive(Debug, Clone, Copy)]
pub struct MiniCover {
    pub quadrants: [(u8, u8, u8); 4],
}

impl MiniCover {
    pub fn from_image(img: &image::DynamicImage) -> Self {
        let small = img
            .resize_exact(2, 2, image::imageops::FilterType::Triangle)
            .to_rgb8();
        let tl = small.get_pixel(0, 0).0;
        let tr = small.get_pixel(1, 0).0;
        let bl = small.get_pixel(0, 1).0;
        let br = small.get_pixel(1, 1).0;
        Self {
            quadrants: [
                (tl[0], tl[1], tl[2]),
                (tr[0], tr[1], tr[2]),
                (bl[0], bl[1], bl[2]),
                (br[0], br[1], br[2]),
            ],
        }
    }
}

/// High-level content ecosystem switcher (`m` key).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppMode {
    YouTube,
    YouTubeMusic,
}

impl AppMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::YouTube => Self::YouTubeMusic,
            Self::YouTubeMusic => Self::YouTube,
        }
    }

    pub fn label(self, lang: Language) -> &'static str {
        let s = tr(lang);
        match self {
            Self::YouTube => s.mode_yt,
            Self::YouTubeMusic => s.mode_ytm,
        }
    }
}

/// Video / audio playback mode (`V` to cycle, `W` to toggle native FullHD GPU window).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PlaybackMode {
    /// 60 FPS homogeneous video rendered directly inside Alacritty via libmpv + 2x3 Sextant blitter.
    #[default]
    TerminalVideo,
    /// Dedicated native Wayland `xdg_toplevel` FullHD/4K GPU window via EGL + libmpv OpenGL (`W` key).
    WaylandOverlay,
    /// Audio-only playback with 60 FPS 3D rotating cover (1:1 / 16:9) + PipeWire visualizer.
    Audio3D,
    /// Hardware-accelerated standalone GPU mpv Wayland window (with optional Niri PiP / tiling).
    ExternalMpv,
}

impl PlaybackMode {
    pub fn next(self) -> Self {
        match self {
            Self::TerminalVideo => Self::WaylandOverlay,
            Self::WaylandOverlay => Self::Audio3D,
            Self::Audio3D => Self::ExternalMpv,
            Self::ExternalMpv => Self::TerminalVideo,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::TerminalVideo => Self::ExternalMpv,
            Self::WaylandOverlay => Self::TerminalVideo,
            Self::Audio3D => Self::WaylandOverlay,
            Self::ExternalMpv => Self::Audio3D,
        }
    }

    pub fn label(self, lang: Language) -> &'static str {
        let s = tr(lang);
        match self {
            Self::WaylandOverlay => s.playback_overlay,
            Self::Audio3D => s.playback_audio_3d,
            Self::TerminalVideo => s.playback_tui_video,
            Self::ExternalMpv => s.playback_ext_mpv,
        }
    }
}

/// Horizontal window alignment hint for half-tiled Niri splits (`A` key).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OverlayAlign {
    Auto,
    Left,
    Right,
}

impl OverlayAlign {
    pub fn next(self) -> Self {
        match self {
            Self::Auto => Self::Left,
            Self::Left => Self::Right,
            Self::Right => Self::Auto,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Left => "left",
            Self::Right => "right",
        }
    }
}

/// Window placement strategy for ExternalMpv on Wayland/Niri.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExternalWindowMode {
    NiriPip,
    NiriTile,
    Default,
}

/// Main top-level navigation tabs (`1`..`6` / `Tab`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MainTab {
    Feed,
    Likes,
    WatchLater,
    Playlists,
    Search,
    History,
}

impl MainTab {
    pub fn next(self) -> Self {
        match self {
            Self::Feed => Self::Likes,
            Self::Likes => Self::WatchLater,
            Self::WatchLater => Self::Playlists,
            Self::Playlists => Self::Search,
            Self::Search => Self::History,
            Self::History => Self::Feed,
        }
    }

    pub fn label(self, lang: Language) -> &'static str {
        let s = tr(lang);
        match self {
            Self::Feed => s.tab_feed,
            Self::Likes => s.tab_likes,
            Self::WatchLater => s.tab_watch_later,
            Self::Playlists => s.tab_playlists,
            Self::Search => s.tab_search,
            Self::History => s.tab_history,
        }
    }
}

/// Right-pane detail view (`F1`..`F4`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailTab {
    List,
    Chapters,
    Lyrics,
    InfoComments,
}

impl DetailTab {
    pub fn label(self, lang: Language) -> &'static str {
        let s = tr(lang);
        match self {
            Self::List => s.detail_list,
            Self::Chapters => s.detail_chapters,
            Self::Lyrics => s.detail_lyrics,
            Self::InfoComments => s.detail_info,
        }
    }
}

/// Search target filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SearchFilter {
    All,
    Videos,
    Songs,
    Channels,
    Playlists,
}

impl SearchFilter {
    pub fn next(self, mode: AppMode) -> Self {
        match mode {
            AppMode::YouTube => match self {
                Self::All => Self::Videos,
                Self::Videos => Self::Channels,
                Self::Channels => Self::Playlists,
                _ => Self::All,
            },
            AppMode::YouTubeMusic => match self {
                Self::Songs => Self::Playlists,
                Self::Playlists => Self::Videos,
                Self::Videos => Self::All,
                _ => Self::Songs,
            },
        }
    }

    pub fn label(self, lang: Language) -> &'static str {
        let s = tr(lang);
        match self {
            Self::All => s.filter_all,
            Self::Videos => s.filter_videos,
            Self::Songs => s.filter_songs,
            Self::Channels => s.filter_channels,
            Self::Playlists => s.filter_playlists,
        }
    }
}

/// Color theme preset (`t` key).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemePreset {
    AlacrittyPastel,
    YouTubeCoral,
    SoundCloudAmber,
    DynamicCover,
}

impl ThemePreset {
    pub fn next(self) -> Self {
        match self {
            Self::AlacrittyPastel => Self::YouTubeCoral,
            Self::YouTubeCoral => Self::SoundCloudAmber,
            Self::SoundCloudAmber => Self::DynamicCover,
            Self::DynamicCover => Self::AlacrittyPastel,
        }
    }

    pub fn label(self, lang: Language) -> &'static str {
        let s = tr(lang);
        match self {
            Self::AlacrittyPastel => s.theme_pastel,
            Self::YouTubeCoral => s.theme_coral,
            Self::SoundCloudAmber => s.theme_amber,
            Self::DynamicCover => s.theme_dynamic,
        }
    }
}

/// List sorting mode (`o` key).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortOrder {
    Default,
    ChannelAsc,
    TitleAsc,
    DurationDesc,
}

impl SortOrder {
    pub fn next(self) -> Self {
        match self {
            Self::Default => Self::ChannelAsc,
            Self::ChannelAsc => Self::TitleAsc,
            Self::TitleAsc => Self::DurationDesc,
            Self::DurationDesc => Self::Default,
        }
    }

    pub fn label(self, lang: Language) -> &'static str {
        let s = tr(lang);
        match self {
            Self::Default => s.sort_default,
            Self::ChannelAsc => s.sort_channel,
            Self::TitleAsc => s.sort_title,
            Self::DurationDesc => s.sort_duration,
        }
    }
}

/// Repeat playback modes (`l` key).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepeatMode {
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }

    pub fn label(self, lang: Language) -> &'static str {
        let s = tr(lang);
        match self {
            Self::Off => s.repeat_off,
            Self::All => s.repeat_all,
            Self::One => s.repeat_one,
        }
    }
}

/// 3D cover rotation axis (`v` key).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Axis3D {
    Orbit3D,
    SpinY,
    TiltXY,
    Static,
}

impl Axis3D {
    pub fn next(self) -> Self {
        match self {
            Self::Orbit3D => Self::SpinY,
            Self::SpinY => Self::TiltXY,
            Self::TiltXY => Self::Static,
            Self::Static => Self::Orbit3D,
        }
    }

    pub fn label(self, lang: Language) -> &'static str {
        let s = tr(lang);
        match self {
            Self::Orbit3D => s.axis_orbit,
            Self::SpinY => s.axis_spin,
            Self::TiltXY => s.axis_tilt,
            Self::Static => s.axis_static,
        }
    }
}

/// Subpixel rendering quality (`g` key).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QualityMode {
    UltraSextant3D,
    Quadrant3D,
    Halfblock3D,
    RatatuiImage,
}

impl QualityMode {
    pub fn next(self) -> Self {
        match self {
            Self::UltraSextant3D => Self::Quadrant3D,
            Self::Quadrant3D => Self::Halfblock3D,
            Self::Halfblock3D => Self::RatatuiImage,
            Self::RatatuiImage => Self::UltraSextant3D,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::UltraSextant3D => "uhd",
            Self::Quadrant3D => "hd",
            Self::Halfblock3D => "std",
            Self::RatatuiImage => "2d",
        }
    }
}

/// Visualizer visual style (`e` key).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VizStyle {
    Bars,
    Mirror,
    Wave,
    Off,
}

impl VizStyle {
    pub fn next(self) -> Self {
        match self {
            Self::Bars => Self::Mirror,
            Self::Mirror => Self::Wave,
            Self::Wave => Self::Off,
            Self::Off => Self::Bars,
        }
    }

    pub fn label(self, lang: Language) -> &'static str {
        let s = tr(lang);
        match self {
            Self::Bars => s.viz_bars,
            Self::Mirror => s.viz_mirror,
            Self::Wave => s.viz_wave,
            Self::Off => s.viz_off,
        }
    }
}

/// Split-view layout orientation (`w` key).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LayoutMode {
    Reference,
    Classic,
}

impl LayoutMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::Reference => Self::Classic,
            Self::Classic => Self::Reference,
        }
    }

    pub fn label(self, lang: Language) -> &'static str {
        let s = tr(lang);
        match self {
            Self::Reference => s.layout_ref,
            Self::Classic => s.layout_classic,
        }
    }
}

/// Download format choices (`d` modal).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadFormat {
    AudioOpus,
    AudioM4a,
    Video1080p,
    Video720p,
}

impl DownloadFormat {
    pub const ALL: [Self; 4] = [
        Self::AudioOpus,
        Self::AudioM4a,
        Self::Video1080p,
        Self::Video720p,
    ];

    pub fn label(self, lang: Language) -> &'static str {
        let s = tr(lang);
        match self {
            Self::AudioOpus => s.dl_opus,
            Self::AudioM4a => s.dl_m4a,
            Self::Video1080p => s.dl_1080p,
            Self::Video720p => s.dl_720p,
        }
    }
}

/// Real-time playback state synced from libmpv / mpv IPC.
#[derive(Debug, Clone)]
pub struct PlayerState {
    pub is_playing: bool,
    pub is_paused: bool,
    pub is_buffering: bool,
    pub time_pos: f64,
    pub duration: f64,
    pub volume: f64,
    pub audio_codec: Option<String>,
    pub sample_rate: Option<u32>,
    pub bitrate: Option<u64>,
    pub video_width: Option<u32>,
    pub video_height: Option<u32>,
    pub video_aspect: Option<f64>,
    pub video_fps: Option<f64>,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            is_playing: false,
            is_paused: false,
            is_buffering: false,
            time_pos: 0.0,
            duration: 0.0,
            volume: 75.0,
            audio_codec: None,
            sample_rate: None,
            bitrate: None,
            video_width: None,
            video_height: None,
            video_aspect: None,
            video_fps: None,
        }
    }
}

impl PlayerState {
    /// Effective display aspect ratio (handling anamorphic/SAR streams via `video-params/aspect`).
    pub fn effective_video_aspect(&self) -> Option<f32> {
        if let Some(a) = self.video_aspect {
            if a.is_finite() && a > 0.05 && a < 20.0 {
                return Some(a as f32);
            }
        }
        if let (Some(w), Some(h)) = (self.video_width, self.video_height) {
            if w > 0 && h > 0 {
                return Some(w as f32 / h as f32);
            }
        }
        None
    }

    pub fn format_badge(&self, mode: PlaybackMode, lang: Language) -> String {
        let mut parts = Vec::new();
        if mode != PlaybackMode::Audio3D {
            if let (Some(w), Some(h)) = (self.video_width, self.video_height) {
                if w > 0 && h > 0 {
                    if let Some(fps) = self.video_fps.filter(|f| *f > 1.0) {
                        parts.push(format!("{h}p{:.0}", fps.round()));
                    } else {
                        parts.push(format!("{h}p"));
                    }
                }
            }
        }
        if let Some(codec) = self.audio_codec.as_deref() {
            let c = codec.to_uppercase();
            match (self.sample_rate, self.bitrate) {
                (Some(sr), Some(br)) if sr > 0 && br > 0 => {
                    let khz = sr as f64 / 1000.0;
                    let kbps = br / 1000;
                    if (khz.fract()).abs() < 0.05 {
                        parts.push(format!("{c} {kbps}k/{khz:.0}kHz"));
                    } else {
                        parts.push(format!("{c} {kbps}k/{khz:.1}kHz"));
                    }
                }
                (Some(sr), _) if sr > 0 => {
                    let khz = sr as f64 / 1000.0;
                    parts.push(format!("{c} {khz:.0}kHz"));
                }
                _ => parts.push(c),
            }
        }
        if !parts.is_empty() {
            return parts.join(" · ");
        }
        if self.is_buffering {
            tr(lang).status_buffering.to_string()
        } else {
            "YouTube".to_string()
        }
    }
}

/// Format seconds into `m:ss` or `h:mm:ss`.
pub fn format_time(secs: f64) -> String {
    if !secs.is_finite() || secs < 0.0 {
        return "0:00".to_string();
    }
    let total = secs.floor() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

pub fn sanitize_key(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if clean.is_empty() {
        "unknown".to_string()
    } else {
        clean
    }
}

/// Extract canonical 11-character YouTube video ID from URL or raw ID.
pub fn extract_video_id(input: &str) -> Option<String> {
    let s = input.trim();
    if s.len() == 11
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Some(s.to_string());
    }
    if let Some(idx) = s.find("v=") {
        let rest = &s[idx + 2..];
        let id: String = rest.chars().take_while(|&c| c != '&' && c != '#').collect();
        if id.len() == 11 {
            return Some(id);
        }
    }
    for marker in ["youtu.be/", "/shorts/", "/live/", "/embed/"] {
        if let Some(idx) = s.find(marker) {
            let rest = &s[idx + marker.len()..];
            let id: String = rest
                .chars()
                .take_while(|&c| c != '?' && c != '&' && c != '/')
                .collect();
            if id.len() == 11 {
                return Some(id);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_youtube_video_ids_from_all_url_forms() {
        assert_eq!(
            extract_video_id("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=12s").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(
            extract_video_id("https://youtu.be/dQw4w9WgXcQ?si=abc").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(
            extract_video_id("https://music.youtube.com/watch?v=dQw4w9WgXcQ").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(
            extract_video_id("https://www.youtube.com/shorts/dQw4w9WgXcQ").as_deref(),
            Some("dQw4w9WgXcQ")
        );
    }

    #[test]
    fn formats_time_cleanly() {
        assert_eq!(format_time(0.0), "0:00");
        assert_eq!(format_time(65.9), "1:05");
        assert_eq!(format_time(3661.0), "1:01:01");
    }
}
