use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use image::DynamicImage;
use rand::Rng;
use ratatui::layout::Rect;
use ratatui::widgets::ListState;
use ratatui_image::picker::Picker;
use ratatui_image::protocol::StatefulProtocol;
use tokio::sync::{Semaphore, mpsc};

use crate::cache::CacheManager;
use crate::config::Config;
use crate::i18n::{Language, tr};
use crate::models::{
    AppMode, Axis3D, ChannelBookmark, DetailTab, DownloadFormat, LayoutMode, MainTab, MediaItem,
    MiniCover, OverlayAlign, PlaybackMode, PlayerState, Playlist, QualityMode, RepeatMode,
    SearchFilter, SortOrder, SponsorSegment, ThemePreset, VideoDetails, VizStyle,
    extract_video_id, sanitize_key,
};
use crate::player::audio_viz::{AudioVisualizer, NUM_BARS, detect_audio_device};
use crate::player::engine::{PlayerEngine, PlayerEvent};
use crate::player::mpris::{MprisCommand, MprisHandle, MprisSnapshot};
use crate::player::wayland_overlay::{WindowAction, WindowPresentation};
use crate::render::render3d::{Cover3DAnim, CoverTexture};
use crate::render::theme::{ThemePalette, extract_dynamic_palette};
use crate::youtube::innertube::InnerTubeClient;
use crate::youtube::sponsorblock;
use crate::youtube::ytdlp::YtDlpClient;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputMode {
    Normal,
    Filter,
    SearchQuery,
    DownloadModal,
    Settings,
    Help,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsField {
    CookiesBrowser,
    Language,
    Theme,
    PlaybackMode,
    SponsorBlockAuto,
    AutoplayRadio,
}

impl SettingsField {
    pub fn next(self) -> Self {
        match self {
            Self::CookiesBrowser => Self::Language,
            Self::Language => Self::Theme,
            Self::Theme => Self::PlaybackMode,
            Self::PlaybackMode => Self::SponsorBlockAuto,
            Self::SponsorBlockAuto => Self::AutoplayRadio,
            Self::AutoplayRadio => Self::CookiesBrowser,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::CookiesBrowser => Self::AutoplayRadio,
            Self::Language => Self::CookiesBrowser,
            Self::Theme => Self::Language,
            Self::PlaybackMode => Self::Theme,
            Self::SponsorBlockAuto => Self::PlaybackMode,
            Self::AutoplayRadio => Self::SponsorBlockAuto,
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct UiHitboxes {
    pub tabs: [Rect; 6],
    pub detail_tabs: [Rect; 4],
    pub list_area: Rect,
    pub progress_bar: Rect,
    pub btn_seek_back: Rect,
    pub btn_prev: Rect,
    pub btn_play: Rect,
    pub btn_next: Rect,
    pub btn_seek_fwd: Rect,
}

pub enum AppEvent {
    FeedLoaded {
        items: Vec<MediaItem>,
        from_cache: bool,
    },
    LikesLoaded {
        items: Vec<MediaItem>,
        from_cache: bool,
    },
    WatchLaterLoaded {
        items: Vec<MediaItem>,
        from_cache: bool,
    },
    PlaylistsLoaded {
        playlists: Vec<Playlist>,
        from_cache: bool,
    },
    PlaylistItemsLoaded {
        playlist_id: String,
        playlist_title: String,
        items: Vec<MediaItem>,
        from_cache: bool,
    },
    SearchResults {
        query: String,
        items: Vec<MediaItem>,
    },
    SearchSuggestions {
        query: String,
        suggestions: Vec<String>,
    },
    ChannelItemsLoaded {
        channel_name: String,
        items: Vec<MediaItem>,
    },
    WatchDetailsLoaded {
        video_id: String,
        details: VideoDetails,
    },
    SponsorSegmentsLoaded {
        video_id: String,
        segments: Vec<SponsorSegment>,
    },
    RadioAppended {
        items: Vec<MediaItem>,
    },
    CoverLoaded {
        item_id: String,
        image: DynamicImage,
        mini: MiniCover,
        texture: CoverTexture,
        dynamic_palette: ThemePalette,
    },
    AudioCached {
        item_id: String,
        title: String,
    },
    AudioCacheFailed {
        item_id: String,
    },
    DownloadFinished {
        title: String,
        result: Result<String, String>,
    },
    AudioDeviceDetected(String),
    #[allow(dead_code)]
    StatusMessage(String),
    ErrorMessage(String),
    Player(PlayerEvent),
    Mpris(MprisCommand),
}

pub struct App {
    pub config: Config,
    pub cache: CacheManager,
    pub innertube: InnerTubeClient,
    pub player_engine: Option<PlayerEngine>,
    pub mpris: Option<MprisHandle>,
    pub event_tx: mpsc::UnboundedSender<AppEvent>,
    pub event_rx: mpsc::UnboundedReceiver<AppEvent>,
    cover_sem: Arc<Semaphore>,
    audio_dl_sem: Arc<Semaphore>,

    // Mode & Preferences
    pub language: Language,
    pub app_mode: AppMode,
    pub playback_mode: PlaybackMode,
    pub window_presentation: WindowPresentation,
    pub overlay_align: OverlayAlign,
    pub theme_preset: ThemePreset,
    pub palette: ThemePalette,
    pub target_palette: ThemePalette,
    pub fullscreen_video: bool,

    // Cache status
    pub cached_audio_keys: HashSet<String>,
    pub caching_audio_keys: HashSet<String>,
    pub playing_from_cache: bool,
    pub bookmarked_channels: Vec<ChannelBookmark>,

    // Navigation & Data
    pub active_tab: MainTab,
    pub detail_tab: DetailTab,
    pub search_filter: SearchFilter,
    pub sort_order: SortOrder,
    pub input_mode: InputMode,
    pub feed_items: Vec<MediaItem>,
    pub likes_items: Vec<MediaItem>,
    pub watch_later_items: Vec<MediaItem>,
    pub playlists: Vec<Playlist>,
    pub active_playlist: Option<(String, String)>,
    pub playlist_items: Vec<MediaItem>,
    pub active_channel: Option<(String, String)>,
    pub channel_items: Vec<MediaItem>,
    pub search_query: String,
    pub search_results: Vec<MediaItem>,
    pub suggestions: Vec<String>,
    pub suggestion_sel: Option<usize>,
    last_suggest_query: String,
    last_suggest_edit: Option<Instant>,
    pub filter_query: String,
    pub history_items: Vec<(MediaItem, f64)>,

    pub list_state: ListState,
    pub detail_scroll: usize,
    pub loading_tracks: bool,
    pub loading_label: String,

    // Playback queue & state
    pub player: PlayerState,
    pub current_item: Option<MediaItem>,
    pub current_details: VideoDetails,
    pub sponsor_segments: Vec<SponsorSegment>,
    last_skipped_sb_uuid: Option<String>,
    pub play_queue: Vec<MediaItem>,
    pub play_index: Option<usize>,
    pub play_history: Vec<usize>,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    last_resume_saved: Instant,
    last_mpris_sync: Instant,

    // Visuals & 3D Cover
    pub picker: Picker,
    pub cover_textures: HashMap<String, CoverTexture>,
    pub cover_images: HashMap<String, DynamicImage>,
    pub dynamic_palettes: HashMap<String, ThemePalette>,
    pub mini_covers: HashMap<String, MiniCover>,
    cover_inflight: HashSet<String>,
    pub placeholder_cover: CoverTexture,
    pub active_ratatui_cover: Option<StatefulProtocol>,
    pub cover_anim: Cover3DAnim,
    pub preview_selected_cover: bool,
    pub axis_3d: Axis3D,
    pub quality_mode: QualityMode,
    pub viz_style: VizStyle,
    pub layout_mode: LayoutMode,

    // PipeWire Visualizer
    pub visualizer: AudioVisualizer,
    pub viz_bars: [f32; NUM_BARS],
    pub audio_device: String,

    // Modals
    pub download_sel: usize,
    pub settings_browser: String,
    pub settings_field: SettingsField,

    // Status & Lifecycle
    pub status_message: String,
    pub last_error: Option<String>,
    pub is_error_status: bool,
    pub last_tick: Instant,
    pub should_quit: bool,
    pub hitboxes: UiHitboxes,
    last_click: Option<(Instant, usize)>,
}

impl App {
    pub async fn new(
        config: Config,
        picker: Picker,
        force_refresh: bool,
        initial_url_or_query: Option<String>,
    ) -> anyhow::Result<Self> {
        let cache = CacheManager::new()?;
        let innertube = InnerTubeClient::new()?;
        let (event_tx, event_rx) = mpsc::unbounded_channel();

        // Player engine bridge
        let (pl_tx, mut pl_rx) = mpsc::unbounded_channel();
        let ev_tx_pl = event_tx.clone();
        tokio::spawn(async move {
            while let Some(ev) = pl_rx.recv().await {
                if ev_tx_pl.send(AppEvent::Player(ev)).is_err() {
                    break;
                }
            }
        });

        let player_engine = match PlayerEngine::spawn(
            config.mpv_socket.clone(),
            config.default_volume,
            config.cookies_arg(),
            config.playback_mode,
            config.external_window_mode,
            config.video_max_height,
            pl_tx,
        ) {
            Ok(eng) => Some(eng),
            Err(e) => {
                let _ = event_tx.send(AppEvent::ErrorMessage(e.to_string()));
                None
            }
        };

        // MPRIS2 D-Bus bridge
        let (mpris_tx, mut mpris_rx) = mpsc::unbounded_channel();
        let ev_tx_mpris = event_tx.clone();
        tokio::spawn(async move {
            while let Some(cmd) = mpris_rx.recv().await {
                if ev_tx_mpris.send(AppEvent::Mpris(cmd)).is_err() {
                    break;
                }
            }
        });
        let mpris = MprisHandle::start(mpris_tx).await;

        let ev_tx_dev = event_tx.clone();
        tokio::spawn(async move {
            let dev = detect_audio_device().await;
            let _ = ev_tx_dev.send(AppEvent::AudioDeviceDetected(dev));
        });

        let cached_audio_keys = cache.list_cached_audio_keys();
        let bookmarked_channels = cache.list_channel_bookmarks();
        let history_items = cache.load_history(80);
        let placeholder_img = CoverTexture::placeholder_image();
        let placeholder_cover = CoverTexture::from_dynamic(&placeholder_img);
        let active_ratatui_cover = Some(picker.new_resize_protocol(placeholder_img));

        let language = config.language;
        let app_mode = config.app_mode;
        let playback_mode = config.playback_mode;
        let overlay_align = config.overlay_align;
        let theme_preset = config.theme;
        let palette = ThemePalette::from_preset(theme_preset);
        let axis_3d = config.axis_3d;
        let quality_mode = config.quality;
        let viz_style = config.visualizer;
        let layout_mode = config.layout;
        let cover_anim = Cover3DAnim::new(config.rotation_speed);
        let settings_browser = config.cookies_arg().unwrap_or_default();

        let mut app = Self {
            config,
            cache,
            innertube,
            player_engine,
            mpris,
            event_tx,
            event_rx,
            cover_sem: Arc::new(Semaphore::new(4)),
            audio_dl_sem: Arc::new(Semaphore::new(1)),
            language,
            app_mode,
            playback_mode,
            window_presentation: WindowPresentation::Fullscreen,
            overlay_align,
            theme_preset,
            palette,
            target_palette: palette,
            fullscreen_video: false,
            cached_audio_keys,
            caching_audio_keys: HashSet::new(),
            playing_from_cache: false,
            bookmarked_channels,
            active_tab: if app_mode == AppMode::YouTubeMusic {
                MainTab::Likes
            } else {
                MainTab::Search
            },
            detail_tab: DetailTab::List,
            search_filter: if app_mode == AppMode::YouTubeMusic {
                SearchFilter::Songs
            } else {
                SearchFilter::All
            },
            sort_order: SortOrder::Default,
            input_mode: InputMode::Normal,
            feed_items: Vec::new(),
            likes_items: Vec::new(),
            watch_later_items: Vec::new(),
            playlists: Vec::new(),
            active_playlist: None,
            playlist_items: Vec::new(),
            active_channel: None,
            channel_items: Vec::new(),
            search_query: String::new(),
            search_results: Vec::new(),
            suggestions: Vec::new(),
            suggestion_sel: None,
            last_suggest_query: String::new(),
            last_suggest_edit: None,
            filter_query: String::new(),
            history_items,
            list_state: ListState::default(),
            detail_scroll: 0,
            loading_tracks: false,
            loading_label: String::new(),
            player: PlayerState::default(),
            current_item: None,
            current_details: VideoDetails::default(),
            sponsor_segments: Vec::new(),
            last_skipped_sb_uuid: None,
            play_queue: Vec::new(),
            play_index: None,
            play_history: Vec::new(),
            shuffle: false,
            repeat: RepeatMode::All,
            last_resume_saved: Instant::now(),
            last_mpris_sync: Instant::now(),
            picker,
            cover_textures: HashMap::new(),
            cover_images: HashMap::new(),
            dynamic_palettes: HashMap::new(),
            mini_covers: HashMap::new(),
            cover_inflight: HashSet::new(),
            placeholder_cover,
            active_ratatui_cover,
            cover_anim,
            preview_selected_cover: false,
            axis_3d,
            quality_mode,
            viz_style,
            layout_mode,
            visualizer: AudioVisualizer::start(),
            viz_bars: [0.0; NUM_BARS],
            audio_device: "PipeWire".to_string(),
            download_sel: 0,
            settings_browser,
            settings_field: SettingsField::CookiesBrowser,
            status_message: tr(language).status_ready.to_string(),
            last_error: None,
            is_error_status: false,
            last_tick: Instant::now(),
            should_quit: false,
            hitboxes: UiHitboxes::default(),
            last_click: None,
        };

        app.player.volume = app.config.default_volume.clamp(0.0, 100.0);

        // Instant startup from SQLite cached lists
        if !force_refresh {
            if let Some(items) = app.cache.load_cached_items("feed") {
                app.feed_items = items;
            }
            if let Some(items) = app.cache.load_cached_items("likes") {
                app.likes_items = items;
            }
            if let Some(items) = app.cache.load_cached_items("watch_later") {
                app.watch_later_items = items;
            }
            if let Some(pls) = app.cache.load_cached_playlists("playlists") {
                app.playlists = pls;
            }
        }

        // If CLI passed a YouTube URL or initial search query, handle it immediately
        if let Some(raw) = initial_url_or_query {
            let trimmed = raw.trim().to_string();
            if let Some(vid) = extract_video_id(&trimmed) {
                let item = MediaItem {
                    id: vid.clone(),
                    title: trimmed.clone(),
                    channel: "YouTube".to_string(),
                    channel_id: None,
                    url: format!("https://www.youtube.com/watch?v={vid}"),
                    duration: None,
                    thumbnail_url: Some(format!("https://i.ytimg.com/vi/{vid}/hqdefault.jpg")),
                    view_count: None,
                    published: None,
                    is_music: app.app_mode == AppMode::YouTubeMusic,
                    album: None,
                    is_playlist: false,
                    is_channel: false,
                };
                app.play_queue = vec![item];
                app.play_at_queue_index(0);
            } else if !trimmed.is_empty() {
                app.active_tab = MainTab::Search;
                app.search_query = trimmed.clone();
                app.run_search(trimmed);
            }
        } else {
            // Refresh feed / cookies lists if empty or --refresh
            if app.config.cookies_arg().is_some() {
                if force_refresh || app.likes_items.is_empty() {
                    app.fetch_likes(force_refresh);
                }
                if force_refresh || app.feed_items.is_empty() {
                    app.fetch_feed(force_refresh);
                }
                if force_refresh || app.playlists.is_empty() {
                    app.fetch_playlists(force_refresh);
                }
            } else if !app.bookmarked_channels.is_empty() && (force_refresh || app.feed_items.is_empty()) {
                app.fetch_feed(true);
            } else if app.current_list_len() == 0 {
                app.status_message = tr(app.language).cookies_needed_hint.to_string();
            }
        }

        app.ensure_valid_selection();
        app.preload_cached_minis();
        app.prefetch_visible_covers();

        Ok(app)
    }

    pub fn shutdown(&mut self) {
        self.save_current_resume_position();
        if let Some(eng) = &mut self.player_engine {
            eng.shutdown();
        }
    }

    /// Called at ~60 FPS from main event loop.
    pub fn on_tick(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_tick).as_secs_f32().clamp(0.001, 0.15);
        self.last_tick = now;

        // 1) 60 FPS 3D cover & PipeWire spectrum
        self.cover_anim
            .advance(dt, self.player.is_playing, self.player.is_paused);
        let (bars, _) = self
            .visualizer
            .update(self.player.is_playing, self.player.is_paused, dt);
        self.viz_bars = *bars;

        // 2) Smooth 60 FPS color theme transition
        self.palette = self.palette.lerp(&self.target_palette, (dt * 7.5).min(1.0));

        // 3) Debounced live search suggestions (~180ms)
        if self.input_mode == InputMode::SearchQuery {
            if let Some(edited) = self.last_suggest_edit {
                if edited.elapsed() >= Duration::from_millis(180)
                    && self.search_query != self.last_suggest_query
                {
                    let q = self.search_query.trim().to_string();
                    self.last_suggest_query = self.search_query.clone();
                    self.last_suggest_edit = None;
                    if !q.is_empty() {
                        self.fetch_suggestions(q);
                    } else {
                        self.suggestions.clear();
                        self.suggestion_sel = None;
                    }
                }
            }
        }

        // 4) SponsorBlock auto-skip check
        if self.config.sponsorblock_enabled
            && self.config.sponsorblock_auto_skip
            && self.player.is_playing
            && !self.player.is_paused
            && !self.sponsor_segments.is_empty()
        {
            if let Some(seg) = sponsorblock::find_skip_target(
                &self.sponsor_segments,
                self.player.time_pos,
                self.last_skipped_sb_uuid.as_deref(),
            ) {
                let target = seg.end_secs;
                let cat = seg.category.short_label();
                self.last_skipped_sb_uuid = Some(seg.uuid.clone());
                if let Some(eng) = &self.player_engine {
                    eng.seek_absolute(target);
                }
                self.status_message = format!("{} ({cat})", tr(self.language).status_sb_skipped);
            }
        }

        // 5) Periodic SQLite resume timestamp save (every 8s for long videos)
        if self.player.is_playing
            && !self.player.is_paused
            && self.last_resume_saved.elapsed() >= Duration::from_secs(8)
        {
            self.last_resume_saved = now;
            self.save_current_resume_position();
        }

        // 6) Periodic MPRIS2 position/metadata sync
        if self.last_mpris_sync.elapsed() >= Duration::from_millis(700) {
            self.last_mpris_sync = now;
            self.sync_mpris();
        }
    }

    pub fn drain_events(&mut self) {
        while let Ok(ev) = self.event_rx.try_recv() {
            self.handle_app_event(ev);
        }
    }

    fn handle_app_event(&mut self, ev: AppEvent) {
        match ev {
            AppEvent::FeedLoaded { items, from_cache } => {
                self.loading_tracks = false;
                let count = items.len();
                self.feed_items = items;
                self.ensure_valid_selection();
                if self.active_tab == MainTab::Feed {
                    self.is_error_status = false;
                    self.last_error = None;
                    self.status_message = if from_cache {
                        format!("{}: {count} (cache)", tr(self.language).tab_feed)
                    } else {
                        format!("{}: {count}", tr(self.language).tab_feed)
                    };
                    self.preload_cached_minis();
                    self.prefetch_visible_covers();
                }
            }
            AppEvent::LikesLoaded { items, from_cache } => {
                self.loading_tracks = false;
                let count = items.len();
                self.likes_items = items;
                self.ensure_valid_selection();
                if self.active_tab == MainTab::Likes {
                    self.is_error_status = false;
                    self.last_error = None;
                    self.status_message = if from_cache {
                        format!("{}: {count} (cache)", tr(self.language).tab_likes)
                    } else {
                        format!("{}: {count}", tr(self.language).tab_likes)
                    };
                    self.preload_cached_minis();
                    self.prefetch_visible_covers();
                }
            }
            AppEvent::WatchLaterLoaded { items, from_cache } => {
                self.loading_tracks = false;
                let count = items.len();
                self.watch_later_items = items;
                self.ensure_valid_selection();
                if self.active_tab == MainTab::WatchLater {
                    self.is_error_status = false;
                    self.last_error = None;
                    self.status_message = if from_cache {
                        format!("{}: {count} (cache)", tr(self.language).tab_watch_later)
                    } else {
                        format!("{}: {count}", tr(self.language).tab_watch_later)
                    };
                    self.preload_cached_minis();
                    self.prefetch_visible_covers();
                }
            }
            AppEvent::PlaylistsLoaded {
                playlists,
                from_cache,
            } => {
                if self.active_tab == MainTab::Playlists && self.active_playlist.is_none() {
                    self.loading_tracks = false;
                }
                let count = playlists.len();
                self.playlists = playlists;
                self.ensure_valid_selection();
                if self.active_tab == MainTab::Playlists {
                    self.is_error_status = false;
                    self.last_error = None;
                    self.status_message = if from_cache {
                        format!("{}: {count} (cache)", tr(self.language).tab_playlists)
                    } else {
                        format!("{}: {count}", tr(self.language).tab_playlists)
                    };
                }
            }
            AppEvent::PlaylistItemsLoaded {
                playlist_id,
                playlist_title,
                items,
                from_cache,
            } => {
                self.loading_tracks = false;
                let count = items.len();
                self.active_playlist = Some((playlist_id, playlist_title.clone()));
                self.playlist_items = items;
                self.list_state.select(if count > 0 { Some(0) } else { None });
                self.preview_selected_cover = true;
                self.is_error_status = false;
                self.last_error = None;
                self.status_message = if from_cache {
                    format!("{playlist_title} (cache): {count}")
                } else {
                    format!("{playlist_title}: {count}")
                };
                self.preload_cached_minis();
                self.prefetch_visible_covers();
            }
            AppEvent::ChannelItemsLoaded {
                channel_name,
                items,
            } => {
                self.loading_tracks = false;
                let count = items.len();
                self.channel_items = items;
                self.list_state.select(if count > 0 { Some(0) } else { None });
                self.is_error_status = false;
                self.last_error = None;
                self.status_message = format!("{channel_name}: {count}");
                self.preload_cached_minis();
                self.prefetch_visible_covers();
            }
            AppEvent::SearchResults { query, items } => {
                self.loading_tracks = false;
                let count = items.len();
                self.search_results = items;
                self.detail_tab = DetailTab::List;
                self.list_state.select(if count > 0 { Some(0) } else { None });
                self.preview_selected_cover = true;
                self.is_error_status = false;
                self.last_error = None;
                self.status_message = format!("«{query}»: {count}");
                self.preload_cached_minis();
                self.prefetch_visible_covers();
            }
            AppEvent::SearchSuggestions { query, suggestions } => {
                if self.search_query.trim() == query {
                    self.suggestions = suggestions;
                    self.suggestion_sel = None;
                }
            }
            AppEvent::WatchDetailsLoaded { video_id, details } => {
                if self.current_item.as_ref().is_some_and(|i| i.id == video_id) {
                    self.current_details = details;
                }
            }
            AppEvent::SponsorSegmentsLoaded { video_id, segments } => {
                if self.current_item.as_ref().is_some_and(|i| i.id == video_id) {
                    self.sponsor_segments = segments;
                }
            }
            AppEvent::RadioAppended { items } => {
                let mut added = 0usize;
                for it in items {
                    if !self.play_queue.iter().any(|q| q.id == it.id) {
                        self.play_queue.push(it);
                        added += 1;
                    }
                }
                if added > 0 {
                    if let Some(cur) = self.play_index {
                        if cur + 1 < self.play_queue.len() {
                            self.play_at_queue_index(cur + 1);
                        }
                    }
                }
            }
            AppEvent::CoverLoaded {
                item_id,
                image,
                mini,
                texture,
                dynamic_palette,
            } => {
                self.cover_inflight.remove(&item_id);
                self.mini_covers.insert(item_id.clone(), mini);
                self.cover_textures.insert(item_id.clone(), texture);
                self.cover_images.insert(item_id.clone(), image.clone());
                self.dynamic_palettes.insert(item_id.clone(), dynamic_palette);

                let matches_preview = self.preview_selected_cover
                    && self.selected_item().is_some_and(|t| t.id == item_id);
                let matches_playing = !self.preview_selected_cover
                    && self.current_item.as_ref().is_some_and(|t| t.id == item_id);

                if matches_preview || matches_playing {
                    self.active_ratatui_cover = Some(self.picker.new_resize_protocol(image));
                }
                if matches_playing && self.theme_preset == ThemePreset::DynamicCover {
                    self.target_palette = dynamic_palette;
                }
            }
            AppEvent::AudioCached { item_id, title } => {
                let key = sanitize_key(&item_id);
                self.caching_audio_keys.remove(&key);
                self.cached_audio_keys = self.cache.list_cached_audio_keys();
                if !self.is_error_status {
                    self.status_message = format!("● {}: {title}", tr(self.language).status_cache);
                }
            }
            AppEvent::AudioCacheFailed { item_id } => {
                self.caching_audio_keys.remove(&sanitize_key(&item_id));
            }
            AppEvent::DownloadFinished { title, result } => match result {
                Ok(dir) => {
                    self.is_error_status = false;
                    self.status_message = format!("✓ {title} -> {dir}");
                }
                Err(e) => {
                    self.is_error_status = true;
                    self.status_message = format!("✖ {title}: {e}");
                }
            },
            AppEvent::AudioDeviceDetected(dev) => {
                self.audio_device = dev;
            }
            AppEvent::StatusMessage(msg) => {
                self.is_error_status = false;
                self.status_message = msg;
            }
            AppEvent::ErrorMessage(err) => {
                self.loading_tracks = false;
                self.is_error_status = true;
                self.last_error = Some(err.clone());
                self.status_message = err;
            }
            AppEvent::Player(pev) => match pev {
                PlayerEvent::StateUpdated(st) => {
                    self.player = st;
                }
                PlayerEvent::WindowAction(act) => match act {
                    WindowAction::Close => {
                        if self.playback_mode == PlaybackMode::WaylandOverlay {
                            self.set_playback_mode(PlaybackMode::TerminalVideo);
                        }
                    }
                    WindowAction::TogglePause => self.toggle_pause(),
                    WindowAction::ToggleFloating => {
                        self.window_presentation = match self.window_presentation {
                            WindowPresentation::Fullscreen => WindowPresentation::Floating,
                            WindowPresentation::Floating => WindowPresentation::Fullscreen,
                        };
                    }
                    WindowAction::Seek(d) => self.seek_relative(d),
                    WindowAction::Volume(d) => self.adjust_volume(d),
                    WindowAction::Next => self.play_next(),
                    WindowAction::Prev => self.play_prev(),
                },
                PlayerEvent::TrackEndedEof => {
                    self.advance_on_eof();
                }
                PlayerEvent::Error(e) => {
                    self.is_error_status = true;
                    self.status_message = e;
                }
            },
            AppEvent::Mpris(cmd) => self.handle_mpris_command(cmd),
        }
    }

    fn handle_mpris_command(&mut self, cmd: MprisCommand) {
        match cmd {
            MprisCommand::Play => {
                if let Some(eng) = &self.player_engine {
                    eng.set_pause(false);
                }
            }
            MprisCommand::Pause => {
                if let Some(eng) = &self.player_engine {
                    eng.set_pause(true);
                }
            }
            MprisCommand::PlayPause => self.toggle_pause(),
            MprisCommand::Next => self.play_next(),
            MprisCommand::Previous => self.play_prev(),
            MprisCommand::Stop => {
                if let Some(eng) = &self.player_engine {
                    eng.stop();
                }
            }
            MprisCommand::SeekOffset(d) => self.seek_relative(d),
            MprisCommand::SetPositionSecs(pos) => {
                if let Some(eng) = &self.player_engine {
                    eng.seek_absolute(pos);
                }
            }
            MprisCommand::SetVolume(vol) => {
                self.player.volume = vol.clamp(0.0, 100.0);
                if let Some(eng) = &self.player_engine {
                    eng.set_volume(self.player.volume);
                }
            }
            MprisCommand::Raise => {}
            MprisCommand::Quit => self.should_quit = true,
        }
    }

    fn sync_mpris(&self) {
        let Some(mpris) = &self.mpris else {
            return;
        };
        let (title, artist, album, track_id, art_url) = if let Some(cur) = &self.current_item {
            (
                cur.title.clone(),
                cur.channel.clone(),
                cur.album.clone().unwrap_or_default(),
                cur.id.clone(),
                cur.thumbnail_url.clone(),
            )
        } else {
            (
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                None,
            )
        };
        let loop_status = match self.repeat {
            RepeatMode::Off => "None",
            RepeatMode::All => "Playlist",
            RepeatMode::One => "Track",
        }
        .to_string();

        mpris.update(MprisSnapshot {
            title,
            artist,
            album,
            track_id,
            art_url,
            length_secs: self.player.duration.max(0.0),
            position_secs: self.player.time_pos.max(0.0),
            volume: self.player.volume,
            is_playing: self.player.is_playing,
            is_paused: self.player.is_paused,
            shuffle: self.shuffle,
            loop_status,
        });
    }

    pub fn displayed_cover_texture(&self) -> &CoverTexture {
        if self.preview_selected_cover {
            if let Some(sel) = self.selected_item() {
                if let Some(tex) = self.cover_textures.get(&sel.id) {
                    return tex;
                }
            }
        }
        if let Some(cur) = &self.current_item {
            if let Some(tex) = self.cover_textures.get(&cur.id) {
                return tex;
            }
        }
        if let Some(sel) = self.selected_item() {
            if let Some(tex) = self.cover_textures.get(&sel.id) {
                return tex;
            }
        }
        &self.placeholder_cover
    }

    pub fn previewing_item(&self) -> Option<&MediaItem> {
        if !self.preview_selected_cover {
            return None;
        }
        let sel = self.selected_item()?;
        if self.current_item.as_ref().is_some_and(|c| c.id == sel.id) {
            return None;
        }
        Some(sel)
    }

    pub fn displayed_item(&self) -> Option<&MediaItem> {
        self.current_item.as_ref().or_else(|| self.selected_item())
    }

    pub fn is_showing_playlist_list(&self) -> bool {
        self.active_tab == MainTab::Playlists
            && self.active_playlist.is_none()
            && self.detail_tab == DetailTab::List
    }

    pub fn is_showing_channel_drill(&self) -> bool {
        self.active_channel.is_some()
    }

    pub fn base_items(&self) -> Vec<MediaItem> {
        if self.is_showing_channel_drill() {
            return self.channel_items.clone();
        }
        match self.active_tab {
            MainTab::Feed => self.feed_items.clone(),
            MainTab::Likes => self.likes_items.clone(),
            MainTab::WatchLater => self.watch_later_items.clone(),
            MainTab::Playlists => self.playlist_items.clone(),
            MainTab::Search => self.search_results.clone(),
            MainTab::History => self.history_items.iter().map(|(i, _)| i.clone()).collect(),
        }
    }

    pub fn visible_items(&self) -> Vec<MediaItem> {
        let q = self.filter_query.trim().to_lowercase();
        let mut items: Vec<MediaItem> = self
            .base_items()
            .into_iter()
            .filter(|t| {
                if q.is_empty() {
                    true
                } else {
                    t.title.to_lowercase().contains(&q) || t.channel.to_lowercase().contains(&q)
                }
            })
            .collect();

        match self.sort_order {
            SortOrder::Default => {}
            SortOrder::ChannelAsc => items.sort_by(|a, b| {
                a.channel
                    .to_lowercase()
                    .cmp(&b.channel.to_lowercase())
                    .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
            }),
            SortOrder::TitleAsc => {
                items.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
            }
            SortOrder::DurationDesc => items.sort_by(|a, b| {
                b.duration
                    .unwrap_or(0.0)
                    .partial_cmp(&a.duration.unwrap_or(0.0))
                    .unwrap_or(std::cmp::Ordering::Equal)
            }),
        }

        items
    }

    pub fn visible_playlists(&self) -> Vec<Playlist> {
        let q = self.filter_query.trim().to_lowercase();
        let mut list: Vec<Playlist> = self
            .playlists
            .iter()
            .filter(|p| {
                if q.is_empty() {
                    true
                } else {
                    p.title.to_lowercase().contains(&q) || p.author.to_lowercase().contains(&q)
                }
            })
            .cloned()
            .collect();

        for (i, extra_url) in self.config.extra_playlists.iter().enumerate() {
            let trimmed = extra_url.trim();
            if trimmed.is_empty() || list.iter().any(|p| p.url == trimmed) {
                continue;
            }
            list.push(Playlist {
                id: format!("extra_{i}"),
                title: trimmed.to_string(),
                author: "config.toml".to_string(),
                url: trimmed.to_string(),
                track_count: None,
                thumbnail_url: None,
            });
        }
        list
    }

    pub fn current_list_len(&self) -> usize {
        if self.detail_tab == DetailTab::Chapters {
            return self.current_details.chapters.len();
        }
        if self.detail_tab != DetailTab::List {
            return 0;
        }
        if self.is_showing_playlist_list() {
            self.visible_playlists().len()
        } else {
            self.visible_items().len()
        }
    }

    pub fn selected_item(&self) -> Option<&MediaItem> {
        if self.detail_tab != DetailTab::List || self.is_showing_playlist_list() {
            return None;
        }
        let idx = self.list_state.selected()?;
        // Resolve dynamically by matching against search/feed/etc. slice if possible
        let vis = self.visible_items();
        let id = &vis.get(idx)?.id;
        let slice: &[MediaItem] = if self.is_showing_channel_drill() {
            &self.channel_items
        } else {
            match self.active_tab {
                MainTab::Feed => &self.feed_items,
                MainTab::Likes => &self.likes_items,
                MainTab::WatchLater => &self.watch_later_items,
                MainTab::Playlists => &self.playlist_items,
                MainTab::Search => &self.search_results,
                MainTab::History => return None,
            }
        };
        slice.iter().find(|t| &t.id == id)
    }

    fn selected_item_owned(&self) -> Option<MediaItem> {
        if self.detail_tab != DetailTab::List || self.is_showing_playlist_list() {
            return None;
        }
        let idx = self.list_state.selected()?;
        self.visible_items().into_iter().nth(idx)
    }

    fn ensure_valid_selection(&mut self) {
        let len = self.current_list_len();
        if len == 0 {
            self.list_state.select(None);
        } else {
            let cur = self.list_state.selected().unwrap_or(0);
            self.list_state.select(Some(cur.min(len - 1)));
        }
    }

    // -------------------------------------------------------------------------
    // Input Handling
    // -------------------------------------------------------------------------

    pub fn handle_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.should_quit = true;
            return;
        }

        match self.input_mode {
            InputMode::Help => {
                if matches!(
                    key.code,
                    KeyCode::Esc | KeyCode::Char('?') | KeyCode::Char('q') | KeyCode::Enter
                ) {
                    self.input_mode = InputMode::Normal;
                }
            }
            InputMode::Settings => self.handle_settings_key(key),
            InputMode::DownloadModal => self.handle_download_key(key),
            InputMode::Filter => self.handle_filter_key(key),
            InputMode::SearchQuery => self.handle_search_key(key),
            InputMode::Normal => self.handle_normal_key(key),
        }
    }

    fn handle_normal_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Down | KeyCode::Char('j') => self.move_selection(1),
            KeyCode::Up | KeyCode::Char('k') => self.move_selection(-1),
            KeyCode::PageDown => self.move_selection(10),
            KeyCode::PageUp => self.move_selection(-10),
            KeyCode::Home => {
                if self.current_list_len() > 0 {
                    self.list_state.select(Some(0));
                    self.on_selection_changed();
                }
            }
            KeyCode::End => {
                let len = self.current_list_len();
                if len > 0 {
                    self.list_state.select(Some(len - 1));
                    self.on_selection_changed();
                }
            }

            // Main tabs
            KeyCode::Tab => self.switch_tab(self.active_tab.next()),
            KeyCode::BackTab => {
                self.layout_mode = self.layout_mode.toggle();
                self.status_message = self.layout_mode.label(self.language).to_string();
            }
            KeyCode::Char('1') => self.switch_tab(MainTab::Feed),
            KeyCode::Char('2') => self.switch_tab(MainTab::Likes),
            KeyCode::Char('3') => self.switch_tab(MainTab::WatchLater),
            KeyCode::Char('4') => self.switch_tab(MainTab::Playlists),
            KeyCode::Char('5') => self.switch_tab(MainTab::Search),
            KeyCode::Char('6') => self.switch_tab(MainTab::History),

            // Detail tabs F1..F4
            KeyCode::F(1) => self.switch_detail_tab(DetailTab::List),
            KeyCode::F(2) => self.switch_detail_tab(DetailTab::Chapters),
            KeyCode::F(3) => self.switch_detail_tab(DetailTab::Lyrics),
            KeyCode::F(4) => self.switch_detail_tab(DetailTab::InfoComments),

            KeyCode::Enter => self.activate_selected(),
            KeyCode::Esc | KeyCode::Backspace => {
                if self.fullscreen_video {
                    self.fullscreen_video = false;
                } else if !self.filter_query.is_empty() {
                    self.filter_query.clear();
                    self.ensure_valid_selection();
                } else if self.detail_tab != DetailTab::List {
                    self.detail_tab = DetailTab::List;
                    self.ensure_valid_selection();
                } else if self.active_channel.is_some() {
                    self.active_channel = None;
                    self.channel_items.clear();
                    self.ensure_valid_selection();
                } else if self.active_tab == MainTab::Playlists && self.active_playlist.is_some() {
                    self.active_playlist = None;
                    self.playlist_items.clear();
                    self.ensure_valid_selection();
                }
            }

            // Playback controls
            KeyCode::Char(' ') => self.toggle_pause(),
            KeyCode::Char('n') => self.play_next(),
            KeyCode::Char('p') => self.play_prev(),
            KeyCode::Right => self.seek_relative(5.0),
            KeyCode::Left => self.seek_relative(-5.0),
            KeyCode::Char('+') | KeyCode::Char('=') => self.adjust_volume(5.0),
            KeyCode::Char('-') | KeyCode::Char('_') => self.adjust_volume(-5.0),
            KeyCode::Char('s') => {
                self.shuffle = !self.shuffle;
                self.status_message = format!("Shuffle: {}", if self.shuffle { "on" } else { "off" });
            }
            KeyCode::Char('l') => {
                self.repeat = self.repeat.next();
                self.status_message = format!("Repeat: {}", self.repeat.label(self.language));
            }

            // Mode switchers: W (Fullscreen GPU window), P (Floating PiP GPU window), V (cycle mode), f (fullscreen), Q (resolution)
            KeyCode::Char('W') => {
                if self.playback_mode == PlaybackMode::WaylandOverlay
                    && self.window_presentation == WindowPresentation::Fullscreen
                {
                    self.set_playback_mode(PlaybackMode::TerminalVideo);
                } else {
                    self.window_presentation = WindowPresentation::Fullscreen;
                    self.set_playback_mode(PlaybackMode::WaylandOverlay);
                }
            }
            KeyCode::Char('P') => {
                if self.playback_mode == PlaybackMode::WaylandOverlay
                    && self.window_presentation == WindowPresentation::Floating
                {
                    self.set_playback_mode(PlaybackMode::TerminalVideo);
                } else {
                    self.window_presentation = WindowPresentation::Floating;
                    self.set_playback_mode(PlaybackMode::WaylandOverlay);
                }
            }
            KeyCode::Char('V') => {
                let next = self.playback_mode.next();
                self.set_playback_mode(next);
            }
            KeyCode::Char('f') => {
                if self.playback_mode == PlaybackMode::WaylandOverlay {
                    if let Some(eng) = &self.player_engine {
                        eng.toggle_window_fullscreen();
                    }
                } else if self.playback_mode == PlaybackMode::TerminalVideo {
                    self.fullscreen_video = !self.fullscreen_video;
                } else if self.playback_mode == PlaybackMode::Audio3D {
                    self.set_playback_mode(PlaybackMode::TerminalVideo);
                    self.fullscreen_video = true;
                }
            }
            KeyCode::Char('Q') => {
                let next_h = match self.config.video_max_height {
                    1080 => 1440,
                    1440 => 2160,
                    2160 => 720,
                    720 => 480,
                    _ => 1080,
                };
                self.config.video_max_height = next_h;
                if let Some(eng) = &self.player_engine {
                    eng.set_max_height(next_h);
                }
                self.status_message = format!("Max video: {next_h}p");
            }
            KeyCode::Char('A') => {
                self.overlay_align = self.overlay_align.next();
                self.config.overlay_align = self.overlay_align;
                self.status_message = format!("Overlay align: {}", self.overlay_align.label());
            }
            KeyCode::Char('m') => {
                self.app_mode = self.app_mode.toggle();
                self.search_filter = if self.app_mode == AppMode::YouTubeMusic {
                    SearchFilter::Songs
                } else {
                    SearchFilter::All
                };
                self.status_message = self.app_mode.label(self.language).to_string();
                if self.active_tab == MainTab::Search && !self.search_query.trim().is_empty() {
                    self.run_search(self.search_query.clone());
                }
            }
            KeyCode::Char('F') => {
                self.search_filter = self.search_filter.next(self.app_mode);
                self.status_message = self.search_filter.label(self.language).to_string();
                if self.active_tab == MainTab::Search && !self.search_query.trim().is_empty() {
                    self.run_search(self.search_query.clone());
                }
            }

            // Visual controls: v (3D axis), g (subpixel quality), e (viz), w (layout), t (theme), b (SponsorBlock)
            KeyCode::Char('v') => {
                self.axis_3d = self.axis_3d.next();
                self.status_message = self.axis_3d.label(self.language).to_string();
            }
            KeyCode::Char('g') => {
                self.quality_mode = self.quality_mode.next();
                self.status_message = format!("Quality: {}", self.quality_mode.label());
            }
            KeyCode::Char('e') => {
                self.viz_style = self.viz_style.next();
                self.status_message = self.viz_style.label(self.language).to_string();
            }
            KeyCode::Char('w') => {
                self.layout_mode = self.layout_mode.toggle();
                self.status_message = self.layout_mode.label(self.language).to_string();
            }
            KeyCode::Char('t') => {
                self.theme_preset = self.theme_preset.next();
                self.apply_theme_preset();
                self.status_message = self.theme_preset.label(self.language).to_string();
            }
            KeyCode::Char('b') => {
                self.config.sponsorblock_auto_skip = !self.config.sponsorblock_auto_skip;
                let s = tr(self.language);
                self.status_message = format!(
                    "{}: {}",
                    s.sb_label,
                    if self.config.sponsorblock_auto_skip {
                        s.sb_on
                    } else {
                        s.sb_off
                    }
                );
            }
            KeyCode::Char('o') => {
                self.sort_order = self.sort_order.next();
                self.ensure_valid_selection();
                self.status_message = self.sort_order.label(self.language).to_string();
            }

            // Bookmark channel (`a`)
            KeyCode::Char('a') => self.toggle_bookmark_selected_channel(),

            // Search / filter
            KeyCode::Char('/') => {
                if self.active_tab == MainTab::Search && self.detail_tab == DetailTab::List {
                    self.input_mode = InputMode::SearchQuery;
                } else {
                    self.input_mode = InputMode::Filter;
                }
            }

            KeyCode::Char('r') => self.force_refresh_active_tab(),
            KeyCode::Char('d') => {
                if self.selected_item_owned().is_some() || self.current_item.is_some() {
                    self.download_sel = 0;
                    self.input_mode = InputMode::DownloadModal;
                }
            }
            KeyCode::Char('c') => {
                self.settings_browser = self.config.cookies_arg().unwrap_or_default();
                self.settings_field = SettingsField::CookiesBrowser;
                self.input_mode = InputMode::Settings;
            }
            KeyCode::Char('?') => self.input_mode = InputMode::Help,
            _ => {}
        }
    }

    fn handle_filter_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.filter_query.clear();
                self.input_mode = InputMode::Normal;
                self.ensure_valid_selection();
            }
            KeyCode::Enter => {
                self.input_mode = InputMode::Normal;
                self.ensure_valid_selection();
                self.prefetch_visible_covers();
            }
            KeyCode::Backspace => {
                self.filter_query.pop();
                self.ensure_valid_selection();
            }
            KeyCode::Char(c) => {
                self.filter_query.push(c);
                self.ensure_valid_selection();
            }
            _ => {}
        }
    }

    fn handle_search_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.suggestions.clear();
                self.suggestion_sel = None;
                self.input_mode = InputMode::Normal;
            }
            KeyCode::Down => {
                if !self.suggestions.is_empty() {
                    let next = match self.suggestion_sel {
                        None => 0,
                        Some(i) => (i + 1).min(self.suggestions.len() - 1),
                    };
                    self.suggestion_sel = Some(next);
                }
            }
            KeyCode::Up => {
                if !self.suggestions.is_empty() {
                    self.suggestion_sel = match self.suggestion_sel {
                        Some(0) | None => None,
                        Some(i) => Some(i - 1),
                    };
                }
            }
            KeyCode::Tab => {
                if let Some(idx) = self.suggestion_sel.or(Some(0)) {
                    if let Some(s) = self.suggestions.get(idx).cloned() {
                        self.search_query = s;
                        self.suggestion_sel = None;
                    }
                }
            }
            KeyCode::Enter => {
                if let Some(idx) = self.suggestion_sel {
                    if let Some(s) = self.suggestions.get(idx).cloned() {
                        self.search_query = s;
                    }
                }
                self.suggestions.clear();
                self.suggestion_sel = None;
                self.input_mode = InputMode::Normal;
                let query = self.search_query.trim().to_string();
                if !query.is_empty() {
                    self.run_search(query);
                }
            }
            KeyCode::Backspace => {
                self.search_query.pop();
                self.suggestion_sel = None;
                self.last_suggest_edit = Some(Instant::now());
            }
            KeyCode::Char(c) => {
                self.search_query.push(c);
                self.suggestion_sel = None;
                self.last_suggest_edit = Some(Instant::now());
            }
            _ => {}
        }
    }

    fn handle_download_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => self.input_mode = InputMode::Normal,
            KeyCode::Down | KeyCode::Char('j') => {
                self.download_sel = (self.download_sel + 1) % DownloadFormat::ALL.len();
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.download_sel = if self.download_sel == 0 {
                    DownloadFormat::ALL.len() - 1
                } else {
                    self.download_sel - 1
                };
            }
            KeyCode::Enter => {
                let fmt = DownloadFormat::ALL[self.download_sel];
                self.input_mode = InputMode::Normal;
                if let Some(item) = self.selected_item_owned().or_else(|| self.current_item.clone()) {
                    self.spawn_explicit_download(item, fmt);
                }
            }
            _ => {}
        }
    }

    fn handle_settings_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.input_mode = InputMode::Normal,
            KeyCode::Tab | KeyCode::Down => self.settings_field = self.settings_field.next(),
            KeyCode::BackTab | KeyCode::Up => self.settings_field = self.settings_field.prev(),
            KeyCode::Left => self.cycle_setting_field(false),
            KeyCode::Right => self.cycle_setting_field(true),
            KeyCode::Char(' ') => {
                if self.settings_field != SettingsField::CookiesBrowser {
                    self.cycle_setting_field(true);
                } else {
                    self.settings_browser.push(' ');
                }
            }
            KeyCode::Backspace => {
                if self.settings_field == SettingsField::CookiesBrowser {
                    self.settings_browser.pop();
                }
            }
            KeyCode::Char(c) => {
                if self.settings_field == SettingsField::CookiesBrowser {
                    self.settings_browser.push(c);
                }
            }
            KeyCode::Enter => {
                let b = self.settings_browser.trim().to_string();
                self.config.cookies_browser = if b.is_empty() { None } else { Some(b) };
                self.config.language = self.language;
                self.config.theme = self.theme_preset;
                self.config.playback_mode = self.playback_mode;
                self.config.axis_3d = self.axis_3d;
                self.config.quality = self.quality_mode;
                self.config.visualizer = self.viz_style;
                self.config.layout = self.layout_mode;

                match self.config.save() {
                    Ok(()) => {
                        self.is_error_status = false;
                        self.status_message = "Saved ~/.config/yt-tui/config.toml".to_string();
                    }
                    Err(e) => {
                        self.is_error_status = true;
                        self.status_message = format!("Config error: {e}");
                    }
                }
                self.input_mode = InputMode::Normal;
                if self.config.cookies_arg().is_some() {
                    self.fetch_feed(true);
                    self.fetch_likes(true);
                    self.fetch_playlists(true);
                }
            }
            _ => {}
        }
    }

    fn cycle_setting_field(&mut self, forward: bool) {
        match self.settings_field {
            SettingsField::CookiesBrowser => {}
            SettingsField::Language => {
                self.language = if forward {
                    self.language.next()
                } else {
                    self.language.next().next()
                };
            }
            SettingsField::Theme => {
                self.theme_preset = if forward {
                    self.theme_preset.next()
                } else {
                    self.theme_preset.next().next().next()
                };
                self.apply_theme_preset();
            }
            SettingsField::PlaybackMode => {
                let next = if forward {
                    self.playback_mode.next()
                } else {
                    self.playback_mode.prev()
                };
                self.set_playback_mode(next);
            }
            SettingsField::SponsorBlockAuto => {
                self.config.sponsorblock_auto_skip = !self.config.sponsorblock_auto_skip;
            }
            SettingsField::AutoplayRadio => {
                self.config.autoplay_radio = !self.config.autoplay_radio;
            }
        }
    }

    pub fn handle_mouse(&mut self, mouse: MouseEvent) {
        if self.input_mode != InputMode::Normal {
            return;
        }
        let col = mouse.column;
        let row = mouse.row;
        match mouse.kind {
            MouseEventKind::ScrollDown => self.move_selection(3),
            MouseEventKind::ScrollUp => self.move_selection(-3),
            MouseEventKind::Down(MouseButton::Left) => {
                let tabs = [
                    MainTab::Feed,
                    MainTab::Likes,
                    MainTab::WatchLater,
                    MainTab::Playlists,
                    MainTab::Search,
                    MainTab::History,
                ];
                for (i, tab) in tabs.into_iter().enumerate() {
                    if rect_contains(self.hitboxes.tabs[i], col, row) {
                        self.switch_tab(tab);
                        return;
                    }
                }
                let dtabs = [
                    DetailTab::List,
                    DetailTab::Chapters,
                    DetailTab::Lyrics,
                    DetailTab::InfoComments,
                ];
                for (i, dt) in dtabs.into_iter().enumerate() {
                    if rect_contains(self.hitboxes.detail_tabs[i], col, row) {
                        self.switch_detail_tab(dt);
                        return;
                    }
                }
                if rect_contains(self.hitboxes.btn_play, col, row) {
                    self.toggle_pause();
                } else if rect_contains(self.hitboxes.btn_prev, col, row) {
                    self.play_prev();
                } else if rect_contains(self.hitboxes.btn_next, col, row) {
                    self.play_next();
                } else if rect_contains(self.hitboxes.btn_seek_back, col, row) {
                    self.seek_relative(-5.0);
                } else if rect_contains(self.hitboxes.btn_seek_fwd, col, row) {
                    self.seek_relative(5.0);
                } else if rect_contains(self.hitboxes.progress_bar, col, row) {
                    if self.player.duration > 0.0 && self.hitboxes.progress_bar.width > 0 {
                        let ratio = (col.saturating_sub(self.hitboxes.progress_bar.x)) as f64
                            / self.hitboxes.progress_bar.width as f64;
                        let target = ratio.clamp(0.0, 1.0) * self.player.duration;
                        if let Some(eng) = &self.player_engine {
                            eng.seek_absolute(target);
                        }
                    }
                } else if rect_contains(self.hitboxes.list_area, col, row) {
                    let clicked_row = (row - self.hitboxes.list_area.y) as usize;
                    let target_idx = self.list_state.offset() + clicked_row;
                    let len = self.current_list_len();
                    if target_idx < len {
                        let now = Instant::now();
                        let is_double = self
                            .last_click
                            .is_some_and(|(t, idx)| idx == target_idx && t.elapsed().as_millis() < 420);
                        self.list_state.select(Some(target_idx));
                        self.last_click = Some((now, target_idx));
                        if is_double {
                            self.activate_selected();
                        } else {
                            self.on_selection_changed();
                        }
                    }
                }
            }
            _ => {}
        }
    }

    // -------------------------------------------------------------------------
    // Navigation & Playback Actions
    // -------------------------------------------------------------------------

    fn switch_tab(&mut self, tab: MainTab) {
        self.active_tab = tab;
        self.detail_tab = DetailTab::List;
        self.filter_query.clear();
        self.active_channel = None;
        if tab == MainTab::History {
            self.history_items = self.cache.load_history(100);
        } else if tab == MainTab::WatchLater
            && self.watch_later_items.is_empty()
            && self.config.cookies_arg().is_some()
        {
            self.fetch_watch_later(false);
        } else if tab == MainTab::Playlists
            && self.playlists.is_empty()
            && self.config.cookies_arg().is_some()
        {
            self.fetch_playlists(false);
        }
        self.ensure_valid_selection();
        self.prefetch_visible_covers();
        if tab == MainTab::Search && self.search_results.is_empty() {
            self.input_mode = InputMode::SearchQuery;
        }
    }

    fn switch_detail_tab(&mut self, tab: DetailTab) {
        self.detail_tab = tab;
        self.detail_scroll = 0;
        self.ensure_valid_selection();
    }

    fn move_selection(&mut self, delta: isize) {
        if matches!(self.detail_tab, DetailTab::Lyrics | DetailTab::InfoComments) {
            let next = (self.detail_scroll as isize + delta).max(0) as usize;
            self.detail_scroll = next;
            return;
        }
        let len = self.current_list_len();
        if len == 0 {
            self.list_state.select(None);
            return;
        }
        let cur = self.list_state.selected().unwrap_or(0) as isize;
        let next = (cur + delta).clamp(0, (len - 1) as isize) as usize;
        self.list_state.select(Some(next));
        self.on_selection_changed();
    }

    fn on_selection_changed(&mut self) {
        if self.detail_tab != DetailTab::List {
            return;
        }
        self.preview_selected_cover = true;
        if let Some(sel) = self.selected_item().cloned() {
            if let Some(img) = self.cover_images.get(&sel.id).cloned() {
                self.active_ratatui_cover = Some(self.picker.new_resize_protocol(img));
            }
        }
        self.prefetch_visible_covers();
    }

    fn activate_selected(&mut self) {
        if self.detail_tab == DetailTab::Chapters {
            if let Some(idx) = self.list_state.selected() {
                if let Some(ch) = self.current_details.chapters.get(idx) {
                    if let Some(eng) = &self.player_engine {
                        eng.seek_absolute(ch.start_secs);
                    }
                }
            }
            return;
        }
        if self.detail_tab != DetailTab::List {
            return;
        }
        if self.is_showing_playlist_list() {
            let pls = self.visible_playlists();
            if let Some(idx) = self.list_state.selected() {
                if let Some(pl) = pls.get(idx).cloned() {
                    self.open_playlist(pl, false);
                }
            }
            return;
        }

        let visible = self.visible_items();
        if visible.is_empty() {
            if self.active_tab == MainTab::Search {
                self.input_mode = InputMode::SearchQuery;
            }
            return;
        }
        let idx = self.list_state.selected().unwrap_or(0).min(visible.len() - 1);
        let item = visible[idx].clone();

        if item.is_playlist {
            let pl = Playlist {
                id: item.id,
                title: item.title,
                author: item.channel,
                url: item.url,
                track_count: None,
                thumbnail_url: item.thumbnail_url,
            };
            self.active_tab = MainTab::Playlists;
            self.open_playlist(pl, true);
            return;
        }

        if item.is_channel {
            self.open_channel(item.id, item.title, item.url);
            return;
        }

        // Only playable items go into queue
        let playable: Vec<MediaItem> = visible
            .into_iter()
            .filter(|i| !i.is_playlist && !i.is_channel)
            .collect();
        let target_idx = playable.iter().position(|i| i.id == item.id).unwrap_or(0);
        self.play_queue = playable;
        self.play_history.clear();
        self.play_at_queue_index(target_idx);
    }

    fn play_at_queue_index(&mut self, idx: usize) {
        self.save_current_resume_position();
        let Some(item) = self.play_queue.get(idx).cloned() else {
            return;
        };
        if let Some(prev) = self.play_index {
            if prev != idx {
                self.play_history.push(prev);
                if self.play_history.len() > 200 {
                    self.play_history.remove(0);
                }
            }
        }
        self.play_index = Some(idx);
        self.current_item = Some(item.clone());
        self.current_details = VideoDetails::default();
        self.sponsor_segments.clear();
        self.last_skipped_sb_uuid = None;
        self.preview_selected_cover = false;
        self.is_error_status = false;
        self.status_message = format!("▶ {} — {}", item.channel, item.title);

        if let Some(img) = self.cover_images.get(&item.id).cloned() {
            self.active_ratatui_cover = Some(self.picker.new_resize_protocol(img));
        } else {
            self.active_ratatui_cover = None;
        }
        if self.theme_preset == ThemePreset::DynamicCover {
            if let Some(pal) = self.dynamic_palettes.get(&item.id).copied() {
                self.target_palette = pal;
            }
        }

        if let Some(url) = &item.thumbnail_url {
            self.request_cover_download(item.id.clone(), url.clone(), item.is_music, true);
        }

        // Check SQLite resume position for long videos
        let resume_secs = if item.duration.unwrap_or(0.0) >= self.config.resume_threshold_secs {
            self.cache
                .get_resume_position(&item.id)
                .filter(|&p| item.duration.is_none_or(|d| p < d - 15.0))
                .unwrap_or(0.0)
        } else {
            0.0
        };
        let _ = self.cache.record_play(&item, resume_secs);

        // Decide stream source: local audio cache only when in Audio3D mode!
        let with_video = self.playback_mode != PlaybackMode::Audio3D;
        let playback_target = if !with_video {
            if let Some(local_path) = self.cache.find_cached_audio(&item.id) {
                self.cache.touch_cached_audio(&local_path);
                self.playing_from_cache = true;
                self.cached_audio_keys.insert(sanitize_key(&item.id));
                local_path.to_string_lossy().to_string()
            } else {
                self.playing_from_cache = false;
                self.queue_audio_cache(&item, 4);
                item.url.clone()
            }
        } else {
            self.playing_from_cache = false;
            item.url.clone()
        };

        if let Some(eng) = &self.player_engine {
            eng.clear_frame();
            eng.load_url(
                playback_target,
                resume_secs,
                with_video,
                self.config.video_max_height,
            );
        }

        self.spawn_watch_metadata_fetch(&item);
        self.precache_next_in_queue();
        self.sync_mpris();
    }

    fn set_playback_mode(&mut self, new_mode: PlaybackMode) {
        self.playback_mode = new_mode;
        if new_mode != PlaybackMode::TerminalVideo {
            self.fullscreen_video = false;
        }
        if let Some(eng) = &self.player_engine {
            eng.set_playback_mode(new_mode);
        }
        self.status_message = new_mode.label(self.language).to_string();
    }

    fn apply_theme_preset(&mut self) {
        if self.theme_preset == ThemePreset::DynamicCover {
            if let Some(cur) = &self.current_item {
                if let Some(pal) = self.dynamic_palettes.get(&cur.id).copied() {
                    self.target_palette = pal;
                    return;
                }
            }
        }
        self.target_palette = ThemePalette::from_preset(self.theme_preset);
    }

    fn save_current_resume_position(&self) {
        if let Some(cur) = &self.current_item {
            if self.player.duration >= self.config.resume_threshold_secs {
                let pos = if self.player.time_pos > self.player.duration - 15.0 {
                    0.0
                } else {
                    self.player.time_pos
                };
                let _ = self.cache.update_resume_position(&cur.id, pos);
            }
        }
    }

    pub fn is_item_audio_cached(&self, id: &str) -> bool {
        self.cached_audio_keys.contains(&sanitize_key(id))
    }

    fn precache_next_in_queue(&mut self) {
        if self.playback_mode != PlaybackMode::Audio3D || self.shuffle || self.play_queue.len() < 2 {
            return;
        }
        if let Some(cur_idx) = self.play_index {
            let next_idx = (cur_idx + 1) % self.play_queue.len();
            if let Some(next_item) = self.play_queue.get(next_idx).cloned() {
                if !self.is_item_audio_cached(&next_item.id) {
                    self.queue_audio_cache(&next_item, 3);
                }
            }
        }
    }

    fn queue_audio_cache(&mut self, item: &MediaItem, delay_secs: u64) {
        let key = sanitize_key(&item.id);
        if self.cached_audio_keys.contains(&key) || self.caching_audio_keys.contains(&key) {
            return;
        }
        self.caching_audio_keys.insert(key);
        let cache = self.cache.clone();
        let tx = self.event_tx.clone();
        let sem = Arc::clone(&self.audio_dl_sem);
        let item_id = item.id.clone();
        let title = item.title.clone();
        let url = item.url.clone();
        let browser = self.config.cookies_arg();
        let max_mb = self.config.audio_cache_max_mb;

        tokio::spawn(async move {
            if delay_secs > 0 {
                tokio::time::sleep(Duration::from_secs(delay_secs)).await;
            }
            let Ok(_permit) = sem.acquire().await else {
                return;
            };
            match cache
                .download_audio_to_cache(&item_id, &url, browser.as_deref(), max_mb)
                .await
            {
                Ok(_) => {
                    let _ = tx.send(AppEvent::AudioCached { item_id, title });
                }
                Err(_) => {
                    let _ = tx.send(AppEvent::AudioCacheFailed { item_id });
                }
            }
        });
    }

    fn toggle_pause(&mut self) {
        if self.current_item.is_none() {
            self.activate_selected();
            return;
        }
        if let Some(eng) = &self.player_engine {
            eng.toggle_pause();
        }
    }

    fn play_next(&mut self) {
        if self.play_queue.is_empty() {
            return;
        }
        let len = self.play_queue.len();
        let next_idx = if self.shuffle && len > 1 {
            let cur = self.play_index.unwrap_or(0);
            let mut rng = rand::rng();
            let mut candidate = rng.random_range(0..len);
            if candidate == cur {
                candidate = (candidate + 1) % len;
            }
            candidate
        } else {
            match self.play_index {
                Some(i) if i + 1 < len => i + 1,
                _ => {
                    if self.config.autoplay_radio {
                        self.trigger_radio_autoplay();
                        return;
                    }
                    0
                }
            }
        };
        self.play_at_queue_index(next_idx);
    }

    fn play_prev(&mut self) {
        if self.play_queue.is_empty() {
            return;
        }
        if self.player.time_pos > 3.5 {
            if let Some(eng) = &self.player_engine {
                eng.seek_absolute(0.0);
                return;
            }
        }
        if let Some(prev_idx) = self.play_history.pop() {
            if prev_idx < self.play_queue.len() {
                self.play_index = None;
                self.play_at_queue_index(prev_idx);
                return;
            }
        }
        let len = self.play_queue.len();
        let prev = match self.play_index {
            Some(0) | None => len - 1,
            Some(i) => i - 1,
        };
        self.play_at_queue_index(prev);
    }

    fn advance_on_eof(&mut self) {
        if let Some(cur) = &self.current_item {
            let _ = self.cache.update_resume_position(&cur.id, 0.0);
        }
        if self.play_queue.is_empty() {
            return;
        }
        match self.repeat {
            RepeatMode::One => {
                if let Some(idx) = self.play_index {
                    self.play_at_queue_index(idx);
                }
            }
            RepeatMode::All => {
                let at_end = self
                    .play_index
                    .is_some_and(|i| i + 1 >= self.play_queue.len());
                if at_end && self.config.autoplay_radio {
                    self.trigger_radio_autoplay();
                } else {
                    self.play_next();
                }
            }
            RepeatMode::Off => {
                if self.shuffle {
                    self.play_next();
                } else if let Some(idx) = self.play_index {
                    if idx + 1 < self.play_queue.len() {
                        self.play_at_queue_index(idx + 1);
                    } else if self.config.autoplay_radio {
                        self.trigger_radio_autoplay();
                    }
                }
            }
        }
    }

    fn trigger_radio_autoplay(&mut self) {
        if !self.current_details.up_next.is_empty() {
            let items = self.current_details.up_next.clone();
            let _ = self.event_tx.send(AppEvent::RadioAppended { items });
            return;
        }
        let Some(cur) = self.current_item.clone() else {
            return;
        };
        let yt = self.innertube.clone();
        let tx = self.event_tx.clone();
        let mode = self.app_mode;
        let lang = self.language;
        tokio::spawn(async move {
            if let Ok(items) = yt.fetch_radio_next(&cur.id, mode, lang).await {
                if !items.is_empty() {
                    let _ = tx.send(AppEvent::RadioAppended { items });
                }
            }
        });
    }

    fn seek_relative(&mut self, delta: f64) {
        if let Some(eng) = &self.player_engine {
            eng.seek_relative(delta);
        }
    }

    fn adjust_volume(&mut self, delta: f64) {
        let next = (self.player.volume + delta).clamp(0.0, 100.0);
        self.player.volume = next;
        if let Some(eng) = &self.player_engine {
            eng.set_volume(next);
        }
    }

    // -------------------------------------------------------------------------
    // Background YouTube / InnerTube / SponsorBlock / Cover Tasks
    // -------------------------------------------------------------------------

    fn force_refresh_active_tab(&mut self) {
        if let Ok(fresh_cfg) = Config::load_or_create() {
            self.config = fresh_cfg;
            self.settings_browser = self.config.cookies_arg().unwrap_or_default();
        }
        self.last_error = None;
        self.is_error_status = false;

        match self.active_tab {
            MainTab::Feed => self.fetch_feed(true),
            MainTab::Likes => self.fetch_likes(true),
            MainTab::WatchLater => self.fetch_watch_later(true),
            MainTab::Playlists => {
                if let Some((pl_id, _)) = self.active_playlist.clone() {
                    if let Some(pl) = self.playlists.iter().find(|p| p.id == pl_id).cloned() {
                        self.open_playlist(pl, true);
                    }
                } else {
                    self.fetch_playlists(true);
                }
            }
            MainTab::Search => {
                let q = self.search_query.trim().to_string();
                if !q.is_empty() {
                    self.run_search(q);
                } else {
                    self.input_mode = InputMode::SearchQuery;
                }
            }
            MainTab::History => {
                self.history_items = self.cache.load_history(100);
                self.ensure_valid_selection();
            }
        }
    }

    fn fetch_feed(&mut self, force_network: bool) {
        if !force_network {
            if let Some(cached) = self.cache.load_cached_items("feed") {
                if !cached.is_empty() {
                    let _ = self.event_tx.send(AppEvent::FeedLoaded {
                        items: cached,
                        from_cache: true,
                    });
                    return;
                }
            }
        }
        let browser = self.config.cookies_arg();
        let bookmarks = self.cache.list_channel_bookmarks();
        if browser.is_none() && bookmarks.is_empty() {
            return;
        }
        let tx = self.event_tx.clone();
        let cache = self.cache.clone();
        let yt = self.innertube.clone();
        self.loading_tracks = true;
        self.loading_label = format!("{}...", tr(self.language).tab_feed);

        tokio::spawn(async move {
            let mut items = Vec::new();
            let mut seen = HashSet::new();

            if browser.is_some() {
                if let Ok(sub_items) = YtDlpClient::fetch_subscriptions_feed(browser.as_deref()).await
                {
                    for it in sub_items {
                        if seen.insert(it.id.clone()) {
                            items.push(it);
                        }
                    }
                }
            }
            for ch in bookmarks.iter().take(12) {
                if let Ok(rss_items) = yt.fetch_channel_rss(&ch.channel_id).await {
                    for it in rss_items.into_iter().take(5) {
                        if seen.insert(it.id.clone()) {
                            items.push(it);
                        }
                    }
                }
            }

            if !items.is_empty() {
                let _ = cache.save_cached_items("feed", &items);
            }
            let _ = tx.send(AppEvent::FeedLoaded {
                items,
                from_cache: false,
            });
        });
    }

    fn fetch_likes(&mut self, force_network: bool) {
        if !force_network {
            if let Some(cached) = self.cache.load_cached_items("likes") {
                if !cached.is_empty() {
                    let _ = self.event_tx.send(AppEvent::LikesLoaded {
                        items: cached,
                        from_cache: true,
                    });
                    return;
                }
            }
        }
        let browser = self.config.cookies_arg();
        if browser.is_none() {
            self.status_message = tr(self.language).cookies_needed_hint.to_string();
            return;
        }
        let tx = self.event_tx.clone();
        let cache = self.cache.clone();
        self.loading_tracks = true;
        self.loading_label = format!("{}...", tr(self.language).tab_likes);

        tokio::spawn(async move {
            match YtDlpClient::fetch_likes(browser.as_deref()).await {
                Ok(items) => {
                    if !items.is_empty() {
                        let _ = cache.save_cached_items("likes", &items);
                    }
                    let _ = tx.send(AppEvent::LikesLoaded {
                        items,
                        from_cache: false,
                    });
                }
                Err(e) => {
                    let _ = tx.send(AppEvent::ErrorMessage(e.to_string()));
                }
            }
        });
    }

    fn fetch_watch_later(&mut self, force_network: bool) {
        if !force_network {
            if let Some(cached) = self.cache.load_cached_items("watch_later") {
                if !cached.is_empty() {
                    let _ = self.event_tx.send(AppEvent::WatchLaterLoaded {
                        items: cached,
                        from_cache: true,
                    });
                    return;
                }
            }
        }
        let browser = self.config.cookies_arg();
        if browser.is_none() {
            self.status_message = tr(self.language).cookies_needed_hint.to_string();
            return;
        }
        let tx = self.event_tx.clone();
        let cache = self.cache.clone();
        self.loading_tracks = true;
        self.loading_label = format!("{}...", tr(self.language).tab_watch_later);

        tokio::spawn(async move {
            match YtDlpClient::fetch_watch_later(browser.as_deref()).await {
                Ok(items) => {
                    if !items.is_empty() {
                        let _ = cache.save_cached_items("watch_later", &items);
                    }
                    let _ = tx.send(AppEvent::WatchLaterLoaded {
                        items,
                        from_cache: false,
                    });
                }
                Err(e) => {
                    let _ = tx.send(AppEvent::ErrorMessage(e.to_string()));
                }
            }
        });
    }

    fn fetch_playlists(&mut self, force_network: bool) {
        if !force_network {
            if let Some(cached) = self.cache.load_cached_playlists("playlists") {
                if !cached.is_empty() {
                    let _ = self.event_tx.send(AppEvent::PlaylistsLoaded {
                        playlists: cached,
                        from_cache: true,
                    });
                    return;
                }
            }
        }
        let browser = self.config.cookies_arg();
        if browser.is_none() {
            return;
        }
        let tx = self.event_tx.clone();
        let cache = self.cache.clone();
        let is_active = self.active_tab == MainTab::Playlists;
        if is_active {
            self.loading_tracks = true;
            self.loading_label = format!("{}...", tr(self.language).tab_playlists);
        }

        tokio::spawn(async move {
            match YtDlpClient::fetch_playlists(browser.as_deref()).await {
                Ok(playlists) => {
                    if !playlists.is_empty() {
                        let _ = cache.save_cached_playlists("playlists", &playlists);
                    }
                    let _ = tx.send(AppEvent::PlaylistsLoaded {
                        playlists,
                        from_cache: false,
                    });
                }
                Err(e) => {
                    if is_active {
                        let _ = tx.send(AppEvent::ErrorMessage(e.to_string()));
                    }
                }
            }
        });
    }

    fn open_playlist(&mut self, pl: Playlist, force_network: bool) {
        let cache_key = format!("playlist:{}", pl.id);
        if !force_network {
            if let Some(cached) = self.cache.load_cached_items(&cache_key) {
                let _ = self.event_tx.send(AppEvent::PlaylistItemsLoaded {
                    playlist_id: pl.id,
                    playlist_title: pl.title,
                    items: cached,
                    from_cache: true,
                });
                return;
            }
        }
        let browser = self.config.cookies_arg();
        let tx = self.event_tx.clone();
        let cache = self.cache.clone();
        let is_music = self.app_mode == AppMode::YouTubeMusic;
        self.loading_tracks = true;
        self.loading_label = format!("{}...", pl.title);

        tokio::spawn(async move {
            match YtDlpClient::fetch_playlist_items(&pl.url, browser.as_deref(), is_music, None).await
            {
                Ok(items) => {
                    let _ = cache.save_cached_items(&cache_key, &items);
                    let _ = tx.send(AppEvent::PlaylistItemsLoaded {
                        playlist_id: pl.id,
                        playlist_title: pl.title,
                        items,
                        from_cache: false,
                    });
                }
                Err(e) => {
                    let _ = tx.send(AppEvent::ErrorMessage(e.to_string()));
                }
            }
        });
    }

    fn open_channel(&mut self, channel_id: String, channel_name: String, channel_url: String) {
        self.active_channel = Some((channel_id.clone(), channel_name.clone()));
        self.loading_tracks = true;
        self.loading_label = format!("{channel_name}...");
        let yt = self.innertube.clone();
        let tx = self.event_tx.clone();
        let browser = self.config.cookies_arg();

        tokio::spawn(async move {
            match YtDlpClient::fetch_channel_videos(&channel_url, browser.as_deref()).await {
                Ok(items) if !items.is_empty() => {
                    let _ = tx.send(AppEvent::ChannelItemsLoaded {
                        channel_name,
                        items,
                    });
                }
                _ => match yt.fetch_channel_rss(&channel_id).await {
                    Ok(items) => {
                        let _ = tx.send(AppEvent::ChannelItemsLoaded {
                            channel_name,
                            items,
                        });
                    }
                    Err(e) => {
                        let _ = tx.send(AppEvent::ErrorMessage(e.to_string()));
                    }
                },
            }
        });
    }

    fn toggle_bookmark_selected_channel(&mut self) {
        let target = self.selected_item_owned().or_else(|| self.current_item.clone());
        let Some(item) = target else {
            return;
        };
        let Some(cid) = item.channel_id else {
            return;
        };
        if self.cache.is_channel_bookmarked(&cid) {
            let _ = self.cache.remove_channel_bookmark(&cid);
            self.status_message = format!("- {}", item.channel);
        } else {
            let _ = self.cache.add_channel_bookmark(&ChannelBookmark {
                channel_id: cid.clone(),
                name: item.channel.clone(),
                url: format!("https://www.youtube.com/channel/{cid}"),
                thumbnail_url: item.thumbnail_url.clone(),
            });
            self.status_message = format!("★ {}", item.channel);
        }
        self.bookmarked_channels = self.cache.list_channel_bookmarks();
    }

    fn fetch_suggestions(&self, query: String) {
        let yt = self.innertube.clone();
        let tx = self.event_tx.clone();
        let lang = self.language;
        tokio::spawn(async move {
            if let Ok(suggestions) = yt.suggest(&query, lang).await {
                let _ = tx.send(AppEvent::SearchSuggestions { query, suggestions });
            }
        });
    }

    fn run_search(&mut self, query: String) {
        self.cache.record_search_query(&query);
        let yt = self.innertube.clone();
        let tx = self.event_tx.clone();
        let mode = self.app_mode;
        let filter = self.search_filter;
        let lang = self.language;
        let browser = self.config.cookies_arg();
        self.loading_tracks = true;
        self.loading_label = format!("«{query}»...");
        self.status_message = self.loading_label.clone();

        tokio::spawn(async move {
            match yt.search(&query, mode, filter, lang).await {
                Ok(items) if !items.is_empty() => {
                    let _ = tx.send(AppEvent::SearchResults { query, items });
                }
                _ => match YtDlpClient::search_fallback(
                    &query,
                    25,
                    browser.as_deref(),
                    mode == AppMode::YouTubeMusic,
                )
                .await
                {
                    Ok(items) => {
                        let _ = tx.send(AppEvent::SearchResults { query, items });
                    }
                    Err(e) => {
                        let _ = tx.send(AppEvent::ErrorMessage(e.to_string()));
                    }
                },
            }
        });
    }

    fn spawn_watch_metadata_fetch(&self, item: &MediaItem) {
        let yt = self.innertube.clone();
        let tx = self.event_tx.clone();
        let vid = item.id.clone();
        let mode = if item.is_music {
            AppMode::YouTubeMusic
        } else {
            self.app_mode
        };
        let lang = self.language;
        let sb_enabled = self.config.sponsorblock_enabled;
        let sb_cats = self.config.sponsorblock_categories.clone();

        tokio::spawn(async move {
            if let Ok(details) = yt.fetch_watch_details(&vid, mode, lang).await {
                let _ = tx.send(AppEvent::WatchDetailsLoaded {
                    video_id: vid.clone(),
                    details,
                });
            }
            if sb_enabled {
                if let Ok(segments) = sponsorblock::fetch_segments(yt.http(), &vid, &sb_cats).await
                {
                    let _ = tx.send(AppEvent::SponsorSegmentsLoaded {
                        video_id: vid,
                        segments,
                    });
                }
            }
        });
    }

    fn spawn_explicit_download(&mut self, item: MediaItem, fmt: DownloadFormat) {
        let cache = self.cache.clone();
        let tx = self.event_tx.clone();
        let dl_dir = self.config.download_dir.clone();
        let browser = self.config.cookies_arg();
        let title = item.title.clone();
        self.status_message = format!("↓ {}...", title);

        tokio::spawn(async move {
            let res = cache
                .download_media_to_dir(&item, fmt, &dl_dir, browser.as_deref())
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::DownloadFinished { title, result: res });
        });
    }

    fn preload_cached_minis(&mut self) {
        let ids: Vec<(String, bool)> = self
            .base_items()
            .into_iter()
            .take(40)
            .map(|t| (t.id, t.is_music))
            .collect();
        for (id, _) in ids {
            if self.mini_covers.contains_key(&id) {
                continue;
            }
            if let Some(img) = self.cache.load_cached_cover(&id) {
                let mini = MiniCover::from_image(&img);
                self.mini_covers.insert(id, mini);
            }
        }
    }

    pub fn prefetch_visible_covers(&mut self) {
        if let Some(cur) = self.current_item.clone() {
            if let Some(url) = cur.thumbnail_url {
                self.request_cover_download(cur.id, url, cur.is_music, true);
            }
        }
        if self.detail_tab != DetailTab::List || self.is_showing_playlist_list() {
            return;
        }
        let visible = self.visible_items();
        if visible.is_empty() {
            return;
        }
        let sel = self.list_state.selected().unwrap_or(0).min(visible.len() - 1);
        let start = sel.saturating_sub(4);
        let end = (sel + 16).min(visible.len());

        if let Some(t) = visible.get(sel) {
            if let Some(url) = &t.thumbnail_url {
                self.request_cover_download(t.id.clone(), url.clone(), t.is_music, true);
            }
        }
        for t in &visible[start..end] {
            if let Some(url) = &t.thumbnail_url {
                self.request_cover_download(t.id.clone(), url.clone(), t.is_music, false);
            }
        }
    }

    fn request_cover_download(
        &mut self,
        item_id: String,
        url: String,
        is_music: bool,
        high_priority: bool,
    ) {
        if self.cover_textures.contains_key(&item_id) || self.cover_inflight.contains(&item_id) {
            return;
        }
        self.cover_inflight.insert(item_id.clone());

        let cache = self.cache.clone();
        let tx = self.event_tx.clone();
        let sem = Arc::clone(&self.cover_sem);

        tokio::spawn(async move {
            let _permit = if high_priority {
                None
            } else {
                let Ok(p) = sem.acquire().await else {
                    return;
                };
                Some(p)
            };
            if let Ok(img) = cache.get_or_fetch_cover(&item_id, &url, is_music).await {
                let img_for_work = img.clone();
                let prep = tokio::task::spawn_blocking(move || {
                    let mini = MiniCover::from_image(&img_for_work);
                    let texture = CoverTexture::from_dynamic(&img_for_work);
                    let dynamic_palette = extract_dynamic_palette(&img_for_work);
                    (mini, texture, dynamic_palette)
                })
                .await;

                if let Ok((mini, texture, dynamic_palette)) = prep {
                    let _ = tx.send(AppEvent::CoverLoaded {
                        item_id,
                        image: img,
                        mini,
                        texture,
                        dynamic_palette,
                    });
                }
            }
        });
    }
}

fn rect_contains(r: Rect, x: u16, y: u16) -> bool {
    r.width > 0 && r.height > 0 && x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height
}
