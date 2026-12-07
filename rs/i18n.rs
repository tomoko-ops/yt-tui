use serde::{Deserialize, Serialize};

/// Supported UI languages (Ukrainian, Russian, English).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[serde(alias = "ua", alias = "ukrainian")]
    Uk,
    #[serde(alias = "russian")]
    Ru,
    #[serde(alias = "english")]
    En,
}

impl Default for Language {
    fn default() -> Self {
        Self::detect_from_env()
    }
}

impl Language {
    /// Detect default language from `LC_ALL` / `LC_MESSAGES` / `LANG`.
    pub fn detect_from_env() -> Self {
        let raw = std::env::var("LC_ALL")
            .or_else(|_| std::env::var("LC_MESSAGES"))
            .or_else(|_| std::env::var("LANG"))
            .unwrap_or_default()
            .to_lowercase();
        if raw.starts_with("uk") {
            Self::Uk
        } else if raw.starts_with("ru") {
            Self::Ru
        } else {
            Self::En
        }
    }

    pub fn from_code(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "uk" | "ua" | "ukrainian" => Some(Self::Uk),
            "ru" | "russian" => Some(Self::Ru),
            "en" | "english" => Some(Self::En),
            _ => None,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Uk => Self::Ru,
            Self::Ru => Self::En,
            Self::En => Self::Uk,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Uk => "uk",
            Self::Ru => "ru",
            Self::En => "en",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Uk => "Українська (uk)",
            Self::Ru => "Русский (ru)",
            Self::En => "English (en)",
        }
    }

    pub fn hl_param(self) -> &'static str {
        self.code()
    }
}

/// Complete localized string table for `uk`, `ru`, and `en`.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub struct Strings {
    pub tab_feed: &'static str,
    pub tab_likes: &'static str,
    pub tab_watch_later: &'static str,
    pub tab_playlists: &'static str,
    pub tab_search: &'static str,
    pub tab_history: &'static str,

    pub detail_list: &'static str,
    pub detail_chapters: &'static str,
    pub detail_lyrics: &'static str,
    pub detail_info: &'static str,

    pub mode_yt: &'static str,
    pub mode_ytm: &'static str,

    pub playback_overlay: &'static str,
    pub playback_tui_video: &'static str,
    pub playback_audio_3d: &'static str,
    pub playback_ext_mpv: &'static str,

    pub status_ready: &'static str,
    pub status_buffering: &'static str,
    pub status_playing: &'static str,
    pub status_paused: &'static str,
    pub status_stopped: &'static str,
    pub status_cache: &'static str,
    pub status_radio: &'static str,
    pub status_sb_skipped: &'static str,

    pub search_prompt_yt: &'static str,
    pub search_prompt_ytm: &'static str,
    pub filter_prompt: &'static str,
    pub press_enter_hint: &'static str,
    pub esc_reset_hint: &'static str,
    pub sort_prefix: &'static str,
    pub preview_prefix: &'static str,
    pub select_item_hint: &'static str,
    pub no_active_item: &'static str,

    pub filter_all: &'static str,
    pub filter_videos: &'static str,
    pub filter_songs: &'static str,
    pub filter_channels: &'static str,
    pub filter_playlists: &'static str,

    pub sort_default: &'static str,
    pub sort_channel: &'static str,
    pub sort_title: &'static str,
    pub sort_duration: &'static str,

    pub repeat_off: &'static str,
    pub repeat_all: &'static str,
    pub repeat_one: &'static str,

    pub axis_orbit: &'static str,
    pub axis_spin: &'static str,
    pub axis_tilt: &'static str,
    pub axis_static: &'static str,

    pub viz_bars: &'static str,
    pub viz_mirror: &'static str,
    pub viz_wave: &'static str,
    pub viz_off: &'static str,

    pub layout_ref: &'static str,
    pub layout_classic: &'static str,

    pub theme_pastel: &'static str,
    pub theme_coral: &'static str,
    pub theme_amber: &'static str,
    pub theme_dynamic: &'static str,

    pub no_chapters: &'static str,
    pub no_lyrics: &'static str,
    pub no_comments: &'static str,
    pub description_header: &'static str,
    pub comments_header: &'static str,
    pub chapters_header: &'static str,

    pub sb_label: &'static str,
    pub sb_on: &'static str,
    pub sb_off: &'static str,

    pub download_title: &'static str,
    pub download_hint: &'static str,
    pub dl_opus: &'static str,
    pub dl_m4a: &'static str,
    pub dl_1080p: &'static str,
    pub dl_720p: &'static str,

    pub settings_title: &'static str,
    pub settings_browser: &'static str,
    pub settings_lang: &'static str,
    pub settings_theme: &'static str,
    pub settings_playback: &'static str,
    pub settings_sb: &'static str,
    pub settings_radio: &'static str,
    pub settings_hint: &'static str,

    pub help_title: &'static str,
    pub footer_hint: &'static str,
    pub fullscreen_hint: &'static str,
    pub cookies_needed_hint: &'static str,
}

pub fn tr(lang: Language) -> Strings {
    match lang {
        Language::Uk => UK_STRINGS,
        Language::Ru => RU_STRINGS,
        Language::En => EN_STRINGS,
    }
}

const UK_STRINGS: Strings = Strings {
    tab_feed: "Підписки",
    tab_likes: "Вподобані",
    tab_watch_later: "Пізніше",
    tab_playlists: "Плейлисти",
    tab_search: "Пошук",
    tab_history: "Історія",

    detail_list: "Список",
    detail_chapters: "Глави",
    detail_lyrics: "Текст/Субт.",
    detail_info: "Опис/Комент.",

    mode_yt: "YouTube",
    mode_ytm: "YT Music",

    playback_overlay: "FullHD вікно",
    playback_tui_video: "Sextant",
    playback_audio_3d: "Аудіо 3D",
    playback_ext_mpv: "mpv вікно",

    status_ready: "Готово",
    status_buffering: "Буферизація...",
    status_playing: "Відтворення",
    status_paused: "Пауза",
    status_stopped: "Зупинено",
    status_cache: "кеш",
    status_radio: "Радіо",
    status_sb_skipped: "SponsorBlock: пропущено",

    search_prompt_yt: "/ пошук у YouTube...",
    search_prompt_ytm: "/ пошук у YT Music...",
    filter_prompt: "/ фільтр у списку...",
    press_enter_hint: "(Enter)",
    esc_reset_hint: "(Esc скид.)",
    sort_prefix: "сорт:",
    preview_prefix: "прев'ю:",
    select_item_hint: "Оберіть відео або трек",
    no_active_item: "Немає активного треку",

    filter_all: "Усе",
    filter_videos: "Відео",
    filter_songs: "Треки",
    filter_channels: "Канали",
    filter_playlists: "Плейлисти",

    sort_default: "порядок ↑",
    sort_channel: "канал ↑",
    sort_title: "назва ↑",
    sort_duration: "трив. ↓",

    repeat_off: "вимк",
    repeat_all: "усі",
    repeat_one: "один",

    axis_orbit: "3d вісь",
    axis_spin: "Y-коло",
    axis_tilt: "нахил",
    axis_static: "статика",

    viz_bars: "Стовпчики",
    viz_mirror: "Дзеркало",
    viz_wave: "Хвиля",
    viz_off: "Вимк",

    layout_ref: "реф",
    layout_classic: "клас",

    theme_pastel: "Пастель",
    theme_coral: "YouTube",
    theme_amber: "Бурштин",
    theme_dynamic: "Авто-колір",

    no_chapters: "Глави відсутні для цього відео",
    no_lyrics: "Текст пісні / субтитри не знайдені",
    no_comments: "Коментарі поки не завантажені",
    description_header: "Опис",
    comments_header: "Топ коментарів",
    chapters_header: "Таймкоди / Глави",

    sb_label: "SB",
    sb_on: "авто",
    sb_off: "вимк",

    download_title: " Завантаження (yt-dlp + ffmpeg) ",
    download_hint: "↑/↓ вибір · Enter скачати · Esc скасувати",
    dl_opus: "Аудіо Opus (найкраще + обкладинка + теги)",
    dl_m4a: "Аудіо M4A / AAC (+ обкладинка + теги)",
    dl_1080p: "Відео 1080p 60fps (MKV)",
    dl_720p: "Відео 720p (MKV)",

    settings_title: " Налаштування yt-tui ",
    settings_browser: "Браузер cookies (firefox, chromium, brave)",
    settings_lang: "Мова інтерфейсу (←/→ або Space)",
    settings_theme: "Тема кольорів (←/→ або Space)",
    settings_playback: "Режим за замовчуванням (←/→ або Space)",
    settings_sb: "SponsorBlock авто-пропуск (Space)",
    settings_radio: "Авто-радіо Up Next (Space)",
    settings_hint: "Tab/↑/↓ поле · ←/→/Space змінити · Enter зберегти · Esc вихід",

    help_title: " Довідка yt-tui ",
    footer_hint: "space пауза · ←/→ ±5с · n/p трек · W фул / P PiP · V режим · ? довідка",
    fullscreen_hint: "f вихід · V mpv-вікно · space пауза · ←/→ ±5с · q вихід",
    cookies_needed_hint: "Натисніть `c` і вкажіть браузер cookies для приватних списків, або `3`/`5` для пошуку",
};

const RU_STRINGS: Strings = Strings {
    tab_feed: "Подписки",
    tab_likes: "Лайки",
    tab_watch_later: "Позже",
    tab_playlists: "Плейлисты",
    tab_search: "Поиск",
    tab_history: "История",

    detail_list: "Список",
    detail_chapters: "Главы",
    detail_lyrics: "Текст/Субт.",
    detail_info: "Опис./Комм.",

    mode_yt: "YouTube",
    mode_ytm: "YT Music",

    playback_overlay: "FullHD окно",
    playback_tui_video: "Sextant",
    playback_audio_3d: "Аудио 3D",
    playback_ext_mpv: "mpv окно",

    status_ready: "Готово",
    status_buffering: "Буферизация...",
    status_playing: "Воспроизведение",
    status_paused: "На паузе",
    status_stopped: "Остановлено",
    status_cache: "кеш",
    status_radio: "Радио",
    status_sb_skipped: "SponsorBlock: пропущено",

    search_prompt_yt: "/ поиск в YouTube...",
    search_prompt_ytm: "/ поиск в YT Music...",
    filter_prompt: "/ фильтр в списке...",
    press_enter_hint: "(Enter)",
    esc_reset_hint: "(Esc сброс)",
    sort_prefix: "сорт:",
    preview_prefix: "превью:",
    select_item_hint: "Выберите видео или трек",
    no_active_item: "Нет активного трека",

    filter_all: "Все",
    filter_videos: "Видео",
    filter_songs: "Треки",
    filter_channels: "Каналы",
    filter_playlists: "Плейлисты",

    sort_default: "порядок ↑",
    sort_channel: "канал ↑",
    sort_title: "название ↑",
    sort_duration: "длит. ↓",

    repeat_off: "выкл",
    repeat_all: "все",
    repeat_one: "один",

    axis_orbit: "3d ось",
    axis_spin: "Y-круг",
    axis_tilt: "наклон",
    axis_static: "статика",

    viz_bars: "Столбики",
    viz_mirror: "Зеркало",
    viz_wave: "Волна",
    viz_off: "Выкл",

    layout_ref: "реф",
    layout_classic: "класс",

    theme_pastel: "Пастель",
    theme_coral: "YouTube",
    theme_amber: "Янтарь",
    theme_dynamic: "Авто-цвет",

    no_chapters: "Главы отсутствуют для этого видео",
    no_lyrics: "Текст песни / субтитры не найдены",
    no_comments: "Комментарии пока не загружены",
    description_header: "Описание",
    comments_header: "Топ комментариев",
    chapters_header: "Таймкоды / Главы",

    sb_label: "SB",
    sb_on: "авто",
    sb_off: "выкл",

    download_title: " Скачивание (yt-dlp + ffmpeg) ",
    download_hint: "↑/↓ выбор · Enter скачать · Esc отмена",
    dl_opus: "Аудио Opus (лучшее + обложка + теги)",
    dl_m4a: "Аудио M4A / AAC (+ обложка + теги)",
    dl_1080p: "Видео 1080p 60fps (MKV)",
    dl_720p: "Видео 720p (MKV)",

    settings_title: " Настройки yt-tui ",
    settings_browser: "Браузер cookies (firefox, chromium, brave)",
    settings_lang: "Язык интерфейса (←/→ или Space)",
    settings_theme: "Цветовая тема (←/→ или Space)",
    settings_playback: "Режим по умолчанию (←/→ или Space)",
    settings_sb: "SponsorBlock авто-скип (Space)",
    settings_radio: "Авто-радио Up Next (Space)",
    settings_hint: "Tab/↑/↓ поле · ←/→/Space изменить · Enter сохранить · Esc выход",

    help_title: " Справка yt-tui ",
    footer_hint: "space пауза · ←/→ ±5с · n/p трек · W фул / P PiP · V режим · ? справка",
    fullscreen_hint: "f выход · V mpv-окно · space пауза · ←/→ ±5с · q выход",
    cookies_needed_hint: "Нажмите `c` и укажите браузер cookies для личных списков, или `5` для поиска",
};

const EN_STRINGS: Strings = Strings {
    tab_feed: "Feed",
    tab_likes: "Likes",
    tab_watch_later: "Later",
    tab_playlists: "Playlists",
    tab_search: "Search",
    tab_history: "History",

    detail_list: "List",
    detail_chapters: "Chapters",
    detail_lyrics: "Lyrics/Sub",
    detail_info: "Info/Comm.",

    mode_yt: "YouTube",
    mode_ytm: "YT Music",

    playback_overlay: "FullHD window",
    playback_tui_video: "Sextant",
    playback_audio_3d: "Audio 3D",
    playback_ext_mpv: "mpv win",

    status_ready: "Ready",
    status_buffering: "Buffering...",
    status_playing: "Playing",
    status_paused: "Paused",
    status_stopped: "Stopped",
    status_cache: "cache",
    status_radio: "Radio",
    status_sb_skipped: "SponsorBlock: skipped",

    search_prompt_yt: "/ search YouTube...",
    search_prompt_ytm: "/ search YT Music...",
    filter_prompt: "/ filter list...",
    press_enter_hint: "(Enter)",
    esc_reset_hint: "(Esc clear)",
    sort_prefix: "sort:",
    preview_prefix: "preview:",
    select_item_hint: "Select a video or track",
    no_active_item: "No active track",

    filter_all: "All",
    filter_videos: "Videos",
    filter_songs: "Songs",
    filter_channels: "Channels",
    filter_playlists: "Playlists",

    sort_default: "order ↑",
    sort_channel: "channel ↑",
    sort_title: "title ↑",
    sort_duration: "dur. ↓",

    repeat_off: "off",
    repeat_all: "all",
    repeat_one: "one",

    axis_orbit: "3d axis",
    axis_spin: "Y-spin",
    axis_tilt: "tilt",
    axis_static: "static",

    viz_bars: "Bars",
    viz_mirror: "Mirror",
    viz_wave: "Wave",
    viz_off: "Off",

    layout_ref: "ref",
    layout_classic: "classic",

    theme_pastel: "Pastel",
    theme_coral: "YouTube",
    theme_amber: "Amber",
    theme_dynamic: "Auto-Cover",

    no_chapters: "No chapters available for this video",
    no_lyrics: "No lyrics or subtitles found",
    no_comments: "Comments not loaded yet",
    description_header: "Description",
    comments_header: "Top Comments",
    chapters_header: "Chapters / Timestamps",

    sb_label: "SB",
    sb_on: "auto",
    sb_off: "off",

    download_title: " Download (yt-dlp + ffmpeg) ",
    download_hint: "↑/↓ choose · Enter download · Esc cancel",
    dl_opus: "Audio Opus (best + cover + tags)",
    dl_m4a: "Audio M4A / AAC (+ cover + tags)",
    dl_1080p: "Video 1080p 60fps (MKV)",
    dl_720p: "Video 720p (MKV)",

    settings_title: " yt-tui Settings ",
    settings_browser: "Cookies browser (firefox, chromium, brave)",
    settings_lang: "UI Language (←/→ or Space)",
    settings_theme: "Color Theme (←/→ or Space)",
    settings_playback: "Default Playback Mode (←/→ or Space)",
    settings_sb: "SponsorBlock Auto-Skip (Space)",
    settings_radio: "Autoplay Radio / Up Next (Space)",
    settings_hint: "Tab/↑/↓ field · ←/→/Space change · Enter save · Esc close",

    help_title: " yt-tui Help ",
    footer_hint: "space play/pause · ←/→ ±5s · n/p next/prev · W full / P PiP · V mode · ? help",
    fullscreen_hint: "f exit · V mpv window · space play/pause · ←/→ ±5s · q quit",
    cookies_needed_hint: "Press `c` to configure browser cookies for private lists, or `5` to search",
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_roundtrip_and_cycle() {
        assert_eq!(Language::from_code("uk"), Some(Language::Uk));
        assert_eq!(Language::from_code("ua"), Some(Language::Uk));
        assert_eq!(Language::from_code("ru"), Some(Language::Ru));
        assert_eq!(Language::from_code("en"), Some(Language::En));
        assert_eq!(Language::Uk.next(), Language::Ru);
        assert_eq!(Language::Ru.next(), Language::En);
        assert_eq!(Language::En.next(), Language::Uk);
    }

    #[test]
    fn all_translations_have_non_empty_core_strings() {
        for lang in [Language::Uk, Language::Ru, Language::En] {
            let s = tr(lang);
            assert!(!s.tab_search.is_empty());
            assert!(!s.playback_tui_video.is_empty());
            assert!(!s.footer_hint.is_empty());
        }
    }
}
