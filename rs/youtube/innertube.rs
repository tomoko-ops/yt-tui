use std::collections::HashSet;
use std::time::Duration;

use anyhow::Result;
use reqwest::Client;
use serde_json::{Value, json};

use crate::i18n::Language;
use crate::models::{
    AppMode, Chapter, Comment, MediaItem, SearchFilter, SubtitleLine, VideoDetails,
};

const WEB_USER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// Fast direct HTTP client for YouTube / YouTube Music InnerTube endpoints,
/// search suggestions, subtitles, chapters, comments, lyrics, Radio mixes, and RSS feeds.
#[derive(Clone)]
pub struct InnerTubeClient {
    http: Client,
}

impl InnerTubeClient {
    pub fn new() -> Result<Self> {
        let http = Client::builder()
            .timeout(Duration::from_secs(12))
            .user_agent(WEB_USER_AGENT)
            .build()?;
        Ok(Self { http })
    }

    pub fn http(&self) -> &Client {
        &self.http
    }

    /// Fetch live search autocomplete suggestions (~50-120ms).
    pub async fn suggest(&self, query: &str, lang: Language) -> Result<Vec<String>> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let resp = self
            .http
            .get("https://suggestqueries.google.com/complete/search")
            .query(&[
                ("client", "firefox"),
                ("ds", "yt"),
                ("hl", lang.hl_param()),
                ("q", q),
            ])
            .send()
            .await?;

        if !resp.status().is_success() {
            return Ok(Vec::new());
        }
        let val: Value = resp.json().await?;
        let mut out = Vec::new();
        if let Some(arr) = val.get(1).and_then(Value::as_array) {
            for item in arr.iter().take(8) {
                if let Some(s) = item.as_str() {
                    let t = s.trim();
                    if !t.is_empty() {
                        out.push(t.to_string());
                    }
                }
            }
        }
        Ok(out)
    }

    /// Search YouTube or YouTube Music directly via InnerTube `youtubei/v1/search`.
    pub async fn search(
        &self,
        query: &str,
        app_mode: AppMode,
        filter: SearchFilter,
        lang: Language,
    ) -> Result<Vec<MediaItem>> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }

        match app_mode {
            AppMode::YouTube => self.search_youtube(q, filter, lang).await,
            AppMode::YouTubeMusic => self.search_yt_music(q, filter, lang).await,
        }
    }

    async fn search_youtube(
        &self,
        query: &str,
        filter: SearchFilter,
        lang: Language,
    ) -> Result<Vec<MediaItem>> {
        let mut body = json!({
            "context": {
                "client": {
                    "clientName": "WEB",
                    "clientVersion": "2.20250201.01.00",
                    "hl": lang.hl_param(),
                    "gl": "US"
                }
            },
            "query": query
        });

        let params = match filter {
            SearchFilter::Videos => Some("EgIQAQ%3D%3D"),
            SearchFilter::Channels => Some("EgIQAg%3D%3D"),
            SearchFilter::Playlists => Some("EgIQAw%3D%3D"),
            _ => None,
        };
        if let Some(p) = params {
            body["params"] = json!(p);
        }

        let val: Value = self
            .http
            .post("https://www.youtube.com/youtubei/v1/search?prettyPrint=false")
            .header("Origin", "https://www.youtube.com")
            .json(&body)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;

        Ok(parse_yt_search_json(&val))
    }

    async fn search_yt_music(
        &self,
        query: &str,
        filter: SearchFilter,
        lang: Language,
    ) -> Result<Vec<MediaItem>> {
        let mut body = json!({
            "context": {
                "client": {
                    "clientName": "WEB_REMIX",
                    "clientVersion": "1.20250201.01.00",
                    "hl": lang.hl_param(),
                    "gl": "US"
                }
            },
            "query": query
        });

        let params = match filter {
            SearchFilter::Songs => Some("EgWKAQIIAWoMEAMQBBAJEAoQBRAV"),
            SearchFilter::Videos => Some("EgWKAQIQAWoMEAMQBBAJEAoQBRAV"),
            SearchFilter::Playlists => Some("EgeKAQQoAEABagwQAxAEEAkQChAFEBU%3D"),
            SearchFilter::Channels => Some("EgWKAQIgAWoMEAMQBBAJEAoQBRAV"),
            SearchFilter::All => Some("EgWKAQIIAWoMEAMQBBAJEAoQBRAV"),
        };
        if let Some(p) = params {
            body["params"] = json!(p);
        }

        let val: Value = self
            .http
            .post("https://music.youtube.com/youtubei/v1/search?prettyPrint=false")
            .header("Origin", "https://music.youtube.com")
            .header("Referer", "https://music.youtube.com/")
            .json(&body)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;

        Ok(parse_ytm_search_json(&val))
    }

    /// Fetch watch details: chapters, description, Up Next / Radio mix, comments, and YTM lyrics.
    pub async fn fetch_watch_details(
        &self,
        video_id: &str,
        app_mode: AppMode,
        lang: Language,
    ) -> Result<VideoDetails> {
        let mut details = VideoDetails::default();

        // 1) Call InnerTube `next` (for YouTube Music use RDAMVM<id> radio playlist!)
        let (endpoint, client_name, client_ver, origin, extra_pl) = match app_mode {
            AppMode::YouTubeMusic => (
                "https://music.youtube.com/youtubei/v1/next?prettyPrint=false",
                "WEB_REMIX",
                "1.20250201.01.00",
                "https://music.youtube.com",
                Some(format!("RDAMVM{video_id}")),
            ),
            AppMode::YouTube => (
                "https://www.youtube.com/youtubei/v1/next?prettyPrint=false",
                "WEB",
                "2.20250201.01.00",
                "https://www.youtube.com",
                None,
            ),
        };

        let mut next_body = json!({
            "context": {
                "client": {
                    "clientName": client_name,
                    "clientVersion": client_ver,
                    "hl": lang.hl_param(),
                    "gl": "US"
                }
            },
            "videoId": video_id
        });
        if let Some(pl) = extra_pl {
            next_body["playlistId"] = json!(pl);
            next_body["isAudioOnly"] = json!(true);
        }

        if let Ok(resp) = self
            .http
            .post(endpoint)
            .header("Origin", origin)
            .json(&next_body)
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(val) = resp.json::<Value>().await {
                    parse_next_response(&val, &mut details, app_mode);

                    // Fetch YTM lyrics if a lyrics browseId (`MPLYt...`) was returned
                    if app_mode == AppMode::YouTubeMusic {
                        if let Some(lyrics_id) = find_ytm_lyrics_browse_id(&val) {
                            if let Ok(txt) = self.fetch_ytm_lyrics(&lyrics_id, lang).await {
                                details.lyrics_plain = txt;
                            }
                        }
                    }

                    // Fetch comments if a continuation token exists on standard YouTube
                    if app_mode == AppMode::YouTube {
                        if let Some(tok) = find_comments_continuation(&val) {
                            if let Ok(comments) = self.fetch_comments(&tok, lang).await {
                                details.comments = comments;
                            }
                        }
                    }
                }
            }
        }

        // 2) Fallback: fetch player microformat description + subtitles
        if details.description.is_empty() || details.lyrics.is_empty() {
            if let Ok((desc, subs)) = self.fetch_player_meta_and_subtitles(video_id, lang).await {
                if details.description.is_empty() && !desc.is_empty() {
                    details.description = desc;
                }
                if details.chapters.is_empty() && !details.description.is_empty() {
                    details.chapters = parse_chapters_from_description(&details.description);
                }
                if details.lyrics.is_empty() && !subs.is_empty() {
                    details.lyrics = subs;
                }
            }
        }

        if details.chapters.is_empty() && !details.description.is_empty() {
            details.chapters = parse_chapters_from_description(&details.description);
        }

        Ok(details)
    }

    /// Fetch Radio / Up Next track queue for infinite autoplay.
    pub async fn fetch_radio_next(
        &self,
        video_id: &str,
        app_mode: AppMode,
        lang: Language,
    ) -> Result<Vec<MediaItem>> {
        let details = self.fetch_watch_details(video_id, app_mode, lang).await?;
        Ok(details.up_next)
    }

    async fn fetch_ytm_lyrics(&self, browse_id: &str, lang: Language) -> Result<Option<String>> {
        let body = json!({
            "context": {
                "client": {
                    "clientName": "WEB_REMIX",
                    "clientVersion": "1.20250201.01.00",
                    "hl": lang.hl_param(),
                    "gl": "US"
                }
            },
            "browseId": browse_id
        });
        let val: Value = self
            .http
            .post("https://music.youtube.com/youtubei/v1/browse?prettyPrint=false")
            .header("Origin", "https://music.youtube.com")
            .json(&body)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;

        let mut texts = Vec::new();
        collect_strings_under_key(&val, "musicDescriptionShelfRenderer", &mut texts);
        let joined = texts
            .into_iter()
            .find(|s| s.lines().count() >= 2)
            .map(|s| s.trim().to_string());
        Ok(joined)
    }

    async fn fetch_comments(&self, continuation: &str, lang: Language) -> Result<Vec<Comment>> {
        let body = json!({
            "context": {
                "client": {
                    "clientName": "WEB",
                    "clientVersion": "2.20250201.01.00",
                    "hl": lang.hl_param(),
                    "gl": "US"
                }
            },
            "continuation": continuation
        });
        let val: Value = self
            .http
            .post("https://www.youtube.com/youtubei/v1/next?prettyPrint=false")
            .header("Origin", "https://www.youtube.com")
            .json(&body)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;

        Ok(parse_comments_from_json(&val))
    }

    async fn fetch_player_meta_and_subtitles(
        &self,
        video_id: &str,
        lang: Language,
    ) -> Result<(String, Vec<SubtitleLine>)> {
        let body = json!({
            "context": {
                "client": {
                    "clientName": "ANDROID",
                    "clientVersion": "19.09.37",
                    "androidSdkVersion": 30,
                    "hl": lang.hl_param(),
                    "gl": "US"
                }
            },
            "videoId": video_id
        });

        let val: Value = self
            .http
            .post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
            .json(&body)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;

        let desc = val
            .pointer("/videoDetails/shortDescription")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        let mut subs = Vec::new();
        if let Some(tracks) = val
            .pointer("/captions/playerCaptionsTracklistRenderer/captionTracks")
            .and_then(Value::as_array)
        {
            if let Some(best_url) = pick_best_caption_url(tracks, lang) {
                let json3_url = if best_url.contains("fmt=") {
                    best_url
                } else {
                    format!("{best_url}&fmt=json3")
                };
                if let Ok(resp) = self.http.get(&json3_url).send().await {
                    if let Ok(text) = resp.text().await {
                        if let Ok(j) = serde_json::from_str::<Value>(&text) {
                            subs = parse_json3_subtitles(&j);
                        } else {
                            subs = parse_vtt_subtitles(&text);
                        }
                    }
                }
            }
        }

        Ok((desc, subs))
    }

    /// Fetch latest uploads for a bookmarked channel via public YouTube RSS XML (no cookies needed!).
    pub async fn fetch_channel_rss(&self, channel_id: &str) -> Result<Vec<MediaItem>> {
        let url = format!("https://www.youtube.com/feeds/videos.xml?channel_id={channel_id}");
        let xml = self
            .http
            .get(&url)
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?;
        Ok(parse_channel_rss_xml(&xml, channel_id))
    }
}

// -----------------------------------------------------------------------------
// JSON & XML Parsers (also covered by unit tests)
// -----------------------------------------------------------------------------

pub fn parse_yt_search_json(root: &Value) -> Vec<MediaItem> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    collect_yt_renderers(root, &mut out, &mut seen);
    out
}

fn collect_yt_renderers(val: &Value, out: &mut Vec<MediaItem>, seen: &mut HashSet<String>) {
    match val {
        Value::Object(map) => {
            if let Some(vr) = map.get("videoRenderer") {
                if let Some(item) = parse_video_renderer(vr) {
                    if seen.insert(item.id.clone()) {
                        out.push(item);
                    }
                }
            }
            if let Some(pr) = map.get("playlistRenderer") {
                if let Some(item) = parse_playlist_renderer(pr) {
                    if seen.insert(format!("pl:{}", item.id)) {
                        out.push(item);
                    }
                }
            }
            if let Some(cr) = map.get("channelRenderer") {
                if let Some(item) = parse_channel_renderer(cr) {
                    if seen.insert(format!("ch:{}", item.id)) {
                        out.push(item);
                    }
                }
            }
            for child in map.values() {
                collect_yt_renderers(child, out, seen);
            }
        }
        Value::Array(arr) => {
            for child in arr {
                collect_yt_renderers(child, out, seen);
            }
        }
        _ => {}
    }
}

fn parse_video_renderer(vr: &Value) -> Option<MediaItem> {
    let id = vr.get("videoId").and_then(Value::as_str)?.trim().to_string();
    if id.is_empty() {
        return None;
    }
    let title = extract_runs_text(vr.get("title")?)?;
    let channel = vr
        .get("ownerText")
        .or_else(|| vr.get("longBylineText"))
        .or_else(|| vr.get("shortBylineText"))
        .and_then(extract_runs_text)
        .unwrap_or_else(|| "YouTube".to_string());
    let channel_id = vr
        .pointer("/ownerText/runs/0/navigationEndpoint/browseEndpoint/browseId")
        .or_else(|| vr.pointer("/longBylineText/runs/0/navigationEndpoint/browseEndpoint/browseId"))
        .and_then(Value::as_str)
        .map(ToString::to_string);
    let dur_text = vr.get("lengthText").and_then(extract_runs_text);
    let duration = dur_text.as_deref().and_then(parse_duration_str);
    let thumb = vr
        .pointer("/thumbnail/thumbnails")
        .and_then(Value::as_array)
        .and_then(|arr| arr.last())
        .and_then(|t| t.get("url"))
        .and_then(Value::as_str)
        .map(ToString::to_string)
        .or_else(|| Some(format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg")));
    let view_count = vr
        .get("shortViewCountText")
        .or_else(|| vr.get("viewCountText"))
        .and_then(extract_runs_text);
    let published = vr.get("publishedTimeText").and_then(extract_runs_text);

    Some(MediaItem {
        id: id.clone(),
        title,
        channel,
        channel_id,
        url: format!("https://www.youtube.com/watch?v={id}"),
        duration,
        thumbnail_url: thumb,
        view_count,
        published,
        is_music: false,
        album: None,
        is_playlist: false,
        is_channel: false,
    })
}

fn parse_playlist_renderer(pr: &Value) -> Option<MediaItem> {
    let id = pr.get("playlistId").and_then(Value::as_str)?.trim().to_string();
    if id.is_empty() {
        return None;
    }
    let title = extract_runs_text(pr.get("title")?)?;
    let channel = pr
        .get("shortBylineText")
        .or_else(|| pr.get("longBylineText"))
        .and_then(extract_runs_text)
        .unwrap_or_else(|| "Playlist".to_string());
    let thumb = pr
        .pointer("/thumbnails/0/thumbnails")
        .and_then(Value::as_array)
        .and_then(|a| a.last())
        .and_then(|t| t.get("url"))
        .and_then(Value::as_str)
        .map(ToString::to_string);
    let count = pr.get("videoCount").and_then(Value::as_str).map(ToString::to_string);

    Some(MediaItem {
        id: id.clone(),
        title,
        channel,
        channel_id: None,
        url: format!("https://www.youtube.com/playlist?list={id}"),
        duration: None,
        thumbnail_url: thumb,
        view_count: count,
        published: None,
        is_music: false,
        album: None,
        is_playlist: true,
        is_channel: false,
    })
}

fn parse_channel_renderer(cr: &Value) -> Option<MediaItem> {
    let id = cr.get("channelId").and_then(Value::as_str)?.trim().to_string();
    if id.is_empty() {
        return None;
    }
    let title = extract_runs_text(cr.get("title")?)?;
    let sub_count = cr.get("subscriberCountText").and_then(extract_runs_text);
    let thumb = cr
        .pointer("/thumbnail/thumbnails")
        .and_then(Value::as_array)
        .and_then(|a| a.last())
        .and_then(|t| t.get("url"))
        .and_then(Value::as_str)
        .map(|s| {
            if s.starts_with("//") {
                format!("https:{s}")
            } else {
                s.to_string()
            }
        });

    Some(MediaItem {
        id: id.clone(),
        title: title.clone(),
        channel: title,
        channel_id: Some(id.clone()),
        url: format!("https://www.youtube.com/channel/{id}"),
        duration: None,
        thumbnail_url: thumb,
        view_count: sub_count,
        published: None,
        is_music: false,
        album: None,
        is_playlist: false,
        is_channel: true,
    })
}

pub fn parse_ytm_search_json(root: &Value) -> Vec<MediaItem> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    collect_ytm_renderers(root, &mut out, &mut seen);
    out
}

fn collect_ytm_renderers(val: &Value, out: &mut Vec<MediaItem>, seen: &mut HashSet<String>) {
    match val {
        Value::Object(map) => {
            if let Some(mr) = map.get("musicResponsiveListItemRenderer") {
                if let Some(item) = parse_ytm_item_renderer(mr) {
                    let key = if item.is_playlist {
                        format!("pl:{}", item.id)
                    } else {
                        item.id.clone()
                    };
                    if seen.insert(key) {
                        out.push(item);
                    }
                }
            }
            for child in map.values() {
                collect_ytm_renderers(child, out, seen);
            }
        }
        Value::Array(arr) => {
            for child in arr {
                collect_ytm_renderers(child, out, seen);
            }
        }
        _ => {}
    }
}

fn parse_ytm_item_renderer(mr: &Value) -> Option<MediaItem> {
    let flex = mr.get("flexColumns").and_then(Value::as_array)?;
    let title = flex
        .first()
        .and_then(|c| c.pointer("/musicResponsiveListItemFlexColumnRenderer/text"))
        .and_then(extract_runs_text)?;

    let subtitle_runs = flex
        .get(1)
        .and_then(|c| c.pointer("/musicResponsiveListItemFlexColumnRenderer/text/runs"))
        .and_then(Value::as_array);

    let mut artist = String::new();
    let mut duration: Option<f64> = None;
    let mut album: Option<String> = None;
    if let Some(runs) = subtitle_runs {
        for r in runs {
            let txt = r.get("text").and_then(Value::as_str).unwrap_or("").trim();
            if txt.is_empty() || txt == "•" || txt == "·" {
                continue;
            }
            if let Some(d) = parse_duration_str(txt) {
                duration = Some(d);
            } else if artist.is_empty() && !matches!(txt, "Song" | "Video" | "Album" | "Playlist" | "Трек" | "Видео" | "Відео") {
                artist = txt.to_string();
            } else if album.is_none() && artist != txt && !txt.contains("plays") && !txt.contains("views") {
                album = Some(txt.to_string());
            }
        }
    }
    if artist.is_empty() {
        artist = "YT Music".to_string();
    }

    let video_id = mr
        .pointer("/playlistItemData/videoId")
        .or_else(|| mr.pointer("/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/videoId"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let thumb = mr
        .pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails")
        .and_then(Value::as_array)
        .and_then(|a| a.last())
        .and_then(|t| t.get("url"))
        .and_then(Value::as_str)
        .map(ToString::to_string);

    if let Some(vid) = video_id {
        return Some(MediaItem {
            id: vid.to_string(),
            title,
            channel: artist,
            channel_id: None,
            url: format!("https://music.youtube.com/watch?v={vid}"),
            duration,
            thumbnail_url: thumb,
            view_count: None,
            published: None,
            is_music: true,
            album,
            is_playlist: false,
            is_channel: false,
        });
    }

    let browse_id = mr
        .pointer("/navigationEndpoint/browseEndpoint/browseId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| s.starts_with("VL") || s.starts_with("MPRE"))?;

    let list_id = browse_id.strip_prefix("VL").unwrap_or(browse_id);
    Some(MediaItem {
        id: list_id.to_string(),
        title,
        channel: artist,
        channel_id: None,
        url: format!("https://music.youtube.com/playlist?list={list_id}"),
        duration: None,
        thumbnail_url: thumb,
        view_count: None,
        published: None,
        is_music: true,
        album,
        is_playlist: true,
        is_channel: false,
    })
}

fn parse_next_response(root: &Value, details: &mut VideoDetails, app_mode: AppMode) {
    let mut seen_up_next = HashSet::new();
    let mut seen_chap = HashSet::new();
    collect_next_nodes(
        root,
        details,
        app_mode,
        &mut seen_up_next,
        &mut seen_chap,
    );
}

fn collect_next_nodes(
    val: &Value,
    details: &mut VideoDetails,
    app_mode: AppMode,
    seen_up: &mut HashSet<String>,
    seen_chap: &mut HashSet<String>,
) {
    match val {
        Value::Object(map) => {
            if let Some(desc_obj) = map.get("attributedDescription") {
                if details.description.is_empty() {
                    if let Some(c) = desc_obj.get("content").and_then(Value::as_str) {
                        details.description = c.to_string();
                    }
                }
            }
            if let Some(sec_desc) = map.get("videoSecondaryInfoRenderer") {
                if details.description.is_empty() {
                    if let Some(d) = sec_desc
                        .get("attributedDescription")
                        .and_then(|v| v.get("content"))
                        .and_then(Value::as_str)
                    {
                        details.description = d.to_string();
                    } else if let Some(d) = sec_desc.get("description").and_then(extract_runs_text)
                    {
                        details.description = d;
                    }
                }
            }
            if let Some(ch) = map
                .get("chapterRenderer")
                .or_else(|| map.get("macroMarkersListItemRenderer"))
            {
                let title = ch
                    .get("title")
                    .and_then(extract_runs_text)
                    .unwrap_or_default();
                let start_ms = ch
                    .get("timeRangeStartMillis")
                    .and_then(Value::as_f64)
                    .map(|ms| ms / 1000.0)
                    .or_else(|| {
                        ch.get("timeDescription")
                            .and_then(extract_runs_text)
                            .as_deref()
                            .and_then(parse_duration_str)
                    });
                if let Some(start_secs) = start_ms {
                    let key = format!("{start_secs:.1}:{title}");
                    if !title.is_empty() && seen_chap.insert(key) {
                        details.chapters.push(Chapter { title, start_secs });
                    }
                }
            }
            if let Some(cv) = map.get("compactVideoRenderer") {
                if let Some(item) = parse_compact_video(cv) {
                    if seen_up.insert(item.id.clone()) {
                        details.up_next.push(item);
                    }
                }
            }
            if let Some(pv) = map.get("playlistPanelVideoRenderer") {
                if let Some(item) = parse_playlist_panel_video(pv, app_mode) {
                    if seen_up.insert(item.id.clone()) {
                        details.up_next.push(item);
                    }
                }
            }
            for child in map.values() {
                collect_next_nodes(child, details, app_mode, seen_up, seen_chap);
            }
        }
        Value::Array(arr) => {
            for child in arr {
                collect_next_nodes(child, details, app_mode, seen_up, seen_chap);
            }
        }
        _ => {}
    }
}

fn parse_compact_video(cv: &Value) -> Option<MediaItem> {
    let id = cv.get("videoId").and_then(Value::as_str)?.trim().to_string();
    let title = extract_runs_text(cv.get("title")?)?;
    let channel = cv
        .get("longBylineText")
        .or_else(|| cv.get("shortBylineText"))
        .and_then(extract_runs_text)
        .unwrap_or_else(|| "YouTube".to_string());
    let duration = cv
        .get("lengthText")
        .and_then(extract_runs_text)
        .as_deref()
        .and_then(parse_duration_str);
    let thumb = cv
        .pointer("/thumbnail/thumbnails")
        .and_then(Value::as_array)
        .and_then(|a| a.last())
        .and_then(|t| t.get("url"))
        .and_then(Value::as_str)
        .map(ToString::to_string)
        .or_else(|| Some(format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg")));

    Some(MediaItem {
        id: id.clone(),
        title,
        channel,
        channel_id: None,
        url: format!("https://www.youtube.com/watch?v={id}"),
        duration,
        thumbnail_url: thumb,
        view_count: cv.get("shortViewCountText").and_then(extract_runs_text),
        published: None,
        is_music: false,
        album: None,
        is_playlist: false,
        is_channel: false,
    })
}

fn parse_playlist_panel_video(pv: &Value, app_mode: AppMode) -> Option<MediaItem> {
    let id = pv.get("videoId").and_then(Value::as_str)?.trim().to_string();
    let title = extract_runs_text(pv.get("title")?)?;
    let channel = pv
        .get("longBylineText")
        .or_else(|| pv.get("shortBylineText"))
        .and_then(extract_runs_text)
        .unwrap_or_else(|| "YT Music".to_string());
    let duration = pv
        .get("lengthText")
        .and_then(extract_runs_text)
        .as_deref()
        .and_then(parse_duration_str);
    let thumb = pv
        .pointer("/thumbnail/thumbnails")
        .and_then(Value::as_array)
        .and_then(|a| a.last())
        .and_then(|t| t.get("url"))
        .and_then(Value::as_str)
        .map(ToString::to_string);
    let is_music = app_mode == AppMode::YouTubeMusic;

    Some(MediaItem {
        id: id.clone(),
        title,
        channel,
        channel_id: None,
        url: if is_music {
            format!("https://music.youtube.com/watch?v={id}")
        } else {
            format!("https://www.youtube.com/watch?v={id}")
        },
        duration,
        thumbnail_url: thumb,
        view_count: None,
        published: None,
        is_music,
        album: None,
        is_playlist: false,
        is_channel: false,
    })
}

fn find_ytm_lyrics_browse_id(root: &Value) -> Option<String> {
    match root {
        Value::Object(map) => {
            if let Some(bid) = map.get("browseId").and_then(Value::as_str) {
                if bid.starts_with("MPLYt") {
                    return Some(bid.to_string());
                }
            }
            for child in map.values() {
                if let Some(found) = find_ytm_lyrics_browse_id(child) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(arr) => arr.iter().find_map(find_ytm_lyrics_browse_id),
        _ => None,
    }
}

fn find_comments_continuation(root: &Value) -> Option<String> {
    match root {
        Value::Object(map) => {
            if let Some(tok) = root
                .pointer("/commentsEntryPointHeaderRenderer/continuationEndpoint/continuationCommand/token")
                .or_else(|| root.pointer("/itemSectionRenderer/contents/0/continuationItemRenderer/continuationEndpoint/continuationCommand/token"))
                .and_then(Value::as_str)
            {
                if !tok.is_empty() {
                    return Some(tok.to_string());
                }
            }
            if let Some(id) = map.get("sectionIdentifier").and_then(Value::as_str) {
                if id == "comment-item-section" {
                    if let Some(tok) = root
                        .pointer("/contents/0/continuationItemRenderer/continuationEndpoint/continuationCommand/token")
                        .and_then(Value::as_str)
                    {
                        return Some(tok.to_string());
                    }
                }
            }
            for child in map.values() {
                if let Some(found) = find_comments_continuation(child) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(arr) => arr.iter().find_map(find_comments_continuation),
        _ => None,
    }
}

fn collect_strings_under_key(val: &Value, key: &str, out: &mut Vec<String>) {
    match val {
        Value::Object(map) => {
            if let Some(target) = map.get(key) {
                if let Some(desc) = target.get("description").and_then(extract_runs_text) {
                    out.push(desc);
                }
            }
            for child in map.values() {
                collect_strings_under_key(child, key, out);
            }
        }
        Value::Array(arr) => {
            for child in arr {
                collect_strings_under_key(child, key, out);
            }
        }
        _ => {}
    }
}

pub fn parse_comments_from_json(root: &Value) -> Vec<Comment> {
    let mut out = Vec::new();
    collect_comments(root, &mut out);
    out
}

fn collect_comments(val: &Value, out: &mut Vec<Comment>) {
    if out.len() >= 30 {
        return;
    }
    match val {
        Value::Object(map) => {
            if let Some(cp) = map.get("commentEntityPayload") {
                let author = cp
                    .pointer("/author/displayName")
                    .and_then(Value::as_str)
                    .unwrap_or("User")
                    .to_string();
                let text = cp
                    .pointer("/properties/content/content")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let likes = cp
                    .pointer("/toolbar/likeCountLiked")
                    .or_else(|| cp.pointer("/toolbar/likeCountNotliked"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let published = cp
                    .pointer("/properties/publishedTime")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if !text.is_empty() {
                    out.push(Comment {
                        author,
                        text,
                        likes,
                        published,
                    });
                }
            } else if let Some(cr) = map.get("commentRenderer") {
                let author = cr
                    .get("authorText")
                    .and_then(extract_runs_text)
                    .unwrap_or_else(|| "User".to_string());
                let text = cr
                    .get("contentText")
                    .and_then(extract_runs_text)
                    .unwrap_or_default();
                let likes = cr
                    .get("voteCount")
                    .and_then(extract_runs_text)
                    .unwrap_or_default();
                let published = cr
                    .get("publishedTimeText")
                    .and_then(extract_runs_text)
                    .unwrap_or_default();
                if !text.is_empty() {
                    out.push(Comment {
                        author,
                        text,
                        likes,
                        published,
                    });
                }
            }
            for child in map.values() {
                collect_comments(child, out);
            }
        }
        Value::Array(arr) => {
            for child in arr {
                collect_comments(child, out);
            }
        }
        _ => {}
    }
}

/// Extract timestamps/chapters from description lines like `00:00 Intro` or `1:05:12 - Boss`.
pub fn parse_chapters_from_description(desc: &str) -> Vec<Chapter> {
    let mut chapters = Vec::new();
    let mut seen = HashSet::new();

    for raw_line in desc.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        // Scan tokens for timestamp pattern
        for token in line.split_whitespace() {
            let clean_tok = token.trim_matches(|c: char| !c.is_ascii_digit() && c != ':');
            if !clean_tok.contains(':') {
                continue;
            }
            if let Some(secs) = parse_duration_str(clean_tok) {
                let title = line
                    .replace(token, "")
                    .trim_matches(|c: char| c.is_whitespace() || c == '-' || c == '–' || c == '|' || c == '•')
                    .trim()
                    .to_string();
                if !title.is_empty() && seen.insert(secs as u64) {
                    chapters.push(Chapter {
                        title,
                        start_secs: secs,
                    });
                }
                break;
            }
        }
    }

    chapters.sort_by(|a, b| a.start_secs.total_cmp(&b.start_secs));
    chapters
}

fn pick_best_caption_url(tracks: &[Value], lang: Language) -> Option<String> {
    let preferred = [lang.code(), "en"];
    for code in preferred {
        for t in tracks {
            let lc = t
                .get("languageCode")
                .and_then(Value::as_str)
                .unwrap_or("");
            if lc.eq_ignore_ascii_case(code) {
                if let Some(u) = t.get("baseUrl").and_then(Value::as_str) {
                    return Some(u.to_string());
                }
            }
        }
    }
    tracks
        .first()
        .and_then(|t| t.get("baseUrl"))
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

pub fn parse_json3_subtitles(root: &Value) -> Vec<SubtitleLine> {
    let mut lines = Vec::new();
    let Some(events) = root.get("events").and_then(Value::as_array) else {
        return lines;
    };
    for ev in events {
        let Some(t_ms) = ev.get("tStartMs").and_then(Value::as_f64) else {
            continue;
        };
        let d_ms = ev.get("dDurationMs").and_then(Value::as_f64).unwrap_or(2500.0);
        let Some(segs) = ev.get("segs").and_then(Value::as_array) else {
            continue;
        };
        let mut text = String::new();
        for s in segs {
            if let Some(u) = s.get("utf8").and_then(Value::as_str) {
                text.push_str(u);
            }
        }
        let clean = text.replace('\n', " ").trim().to_string();
        if !clean.is_empty() {
            lines.push(SubtitleLine {
                start_secs: t_ms / 1000.0,
                end_secs: (t_ms + d_ms) / 1000.0,
                text: clean,
            });
        }
    }
    lines
}

pub fn parse_vtt_subtitles(vtt: &str) -> Vec<SubtitleLine> {
    let mut out = Vec::new();
    let mut cur_start: Option<f64> = None;
    let mut cur_end: f64 = 0.0;
    let mut buf = Vec::new();

    for raw in vtt.lines() {
        let line = raw.trim();
        if line.contains("-->") {
            if let Some(s) = cur_start.take() {
                let txt = buf.join(" ").trim().to_string();
                if !txt.is_empty() {
                    out.push(SubtitleLine {
                        start_secs: s,
                        end_secs: cur_end,
                        text: txt,
                    });
                }
                buf.clear();
            }
            let parts: Vec<&str> = line.split("-->").collect();
            if parts.len() >= 2 {
                cur_start = parse_vtt_ts(parts[0].trim());
                cur_end = parse_vtt_ts(
                    parts[1]
                        .split_whitespace()
                        .next()
                        .unwrap_or("")
                        .trim(),
                )
                .unwrap_or(cur_start.unwrap_or(0.0) + 2.0);
            }
        } else if line.is_empty() {
            if let Some(s) = cur_start.take() {
                let txt = buf.join(" ").trim().to_string();
                if !txt.is_empty() {
                    out.push(SubtitleLine {
                        start_secs: s,
                        end_secs: cur_end,
                        text: txt,
                    });
                }
                buf.clear();
            }
        } else if cur_start.is_some() && !line.starts_with("WEBVTT") {
            let stripped = strip_html_tags(line);
            if !stripped.is_empty() {
                buf.push(stripped);
            }
        }
    }
    if let Some(s) = cur_start {
        let txt = buf.join(" ").trim().to_string();
        if !txt.is_empty() {
            out.push(SubtitleLine {
                start_secs: s,
                end_secs: cur_end,
                text: txt,
            });
        }
    }
    out
}

fn parse_vtt_ts(s: &str) -> Option<f64> {
    let clean = s.replace(',', ".");
    let parts: Vec<&str> = clean.split(':').collect();
    match parts.as_slice() {
        [m, sec] => {
            let mm: f64 = m.parse().ok()?;
            let ss: f64 = sec.parse().ok()?;
            Some(mm * 60.0 + ss)
        }
        [h, m, sec] => {
            let hh: f64 = h.parse().ok()?;
            let mm: f64 = m.parse().ok()?;
            let ss: f64 = sec.parse().ok()?;
            Some(hh * 3600.0 + mm * 60.0 + ss)
        }
        _ => None,
    }
}

pub fn parse_channel_rss_xml(xml: &str, channel_id: &str) -> Vec<MediaItem> {
    let mut items = Vec::new();
    let feed_author = extract_xml_tag(xml, "name").unwrap_or_else(|| "Channel".to_string());

    for chunk in xml.split("<entry>").skip(1) {
        let Some(entry) = chunk.split("</entry>").next() else {
            continue;
        };
        let Some(vid) = extract_xml_tag(entry, "yt:videoId") else {
            continue;
        };
        let title = extract_xml_tag(entry, "title")
            .map(|s| decode_xml_entities(&s))
            .unwrap_or_else(|| vid.clone());
        let author = extract_xml_tag(entry, "name")
            .map(|s| decode_xml_entities(&s))
            .unwrap_or_else(|| feed_author.clone());
        let published = extract_xml_tag(entry, "published")
            .map(|p| p.chars().take(10).collect::<String>());

        items.push(MediaItem {
            id: vid.clone(),
            title,
            channel: author,
            channel_id: Some(channel_id.to_string()),
            url: format!("https://www.youtube.com/watch?v={vid}"),
            duration: None,
            thumbnail_url: Some(format!("https://i.ytimg.com/vi/{vid}/hqdefault.jpg")),
            view_count: None,
            published,
            is_music: false,
            album: None,
            is_playlist: false,
            is_channel: false,
        });
    }
    items
}

fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(xml[start..end].trim().to_string())
}

fn decode_xml_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}

fn strip_html_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut inside = false;
    for ch in s.chars() {
        match ch {
            '<' => inside = true,
            '>' => inside = false,
            _ if !inside => out.push(ch),
            _ => {}
        }
    }
    decode_xml_entities(out.trim())
}

fn extract_runs_text(val: &Value) -> Option<String> {
    if let Some(simple) = val.get("simpleText").and_then(Value::as_str) {
        let t = simple.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    if let Some(runs) = val.get("runs").and_then(Value::as_array) {
        let mut s = String::new();
        for r in runs {
            if let Some(t) = r.get("text").and_then(Value::as_str) {
                s.push_str(t);
            }
        }
        let trimmed = s.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    None
}

pub fn parse_duration_str(raw: &str) -> Option<f64> {
    let parts: Vec<&str> = raw.trim().split(':').collect();
    match parts.as_slice() {
        [m, s] => {
            let mm: f64 = m.parse().ok()?;
            let ss: f64 = s.parse().ok()?;
            Some(mm * 60.0 + ss)
        }
        [h, m, s] => {
            let hh: f64 = h.parse().ok()?;
            let mm: f64 = m.parse().ok()?;
            let ss: f64 = s.parse().ok()?;
            Some(hh * 3600.0 + mm * 60.0 + ss)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_chapters_from_description_lines() {
        let desc = "Tracklist:\n00:00 Intro\n01:45 - Neon Drift\n1:02:10 Outro | Mix";
        let chapters = parse_chapters_from_description(desc);
        assert_eq!(chapters.len(), 3);
        assert_eq!(chapters[0].title, "Intro");
        assert_eq!(chapters[0].start_secs, 0.0);
        assert_eq!(chapters[1].title, "Neon Drift");
        assert_eq!(chapters[1].start_secs, 105.0);
        assert_eq!(chapters[2].start_secs, 3730.0);
    }

    #[test]
    fn parses_json3_and_vtt_subtitles() {
        let j3 = json!({
            "events": [
                { "tStartMs": 1500, "dDurationMs": 2000, "segs": [{ "utf8": "Hello " }, { "utf8": "world" }] }
            ]
        });
        let lines = parse_json3_subtitles(&j3);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "Hello world");
        assert!((lines[0].start_secs - 1.5).abs() < 0.01);

        let vtt = "WEBVTT\n\n00:01.000 --> 00:03.500\n<c>Line one</c>\n";
        let vtt_lines = parse_vtt_subtitles(vtt);
        assert_eq!(vtt_lines.len(), 1);
        assert_eq!(vtt_lines[0].text, "Line one");
    }

    #[test]
    fn parses_yt_search_and_channel_rss() {
        let yt = json!({
            "contents": [{
                "videoRenderer": {
                    "videoId": "dQw4w9WgXcQ",
                    "title": { "runs": [{ "text": "Never Gonna Give You Up" }] },
                    "ownerText": { "runs": [{ "text": "Rick Astley" }] },
                    "lengthText": { "simpleText": "3:33" }
                }
            }]
        });
        let items = parse_yt_search_json(&yt);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "dQw4w9WgXcQ");
        assert_eq!(items[0].duration, Some(213.0));

        let rss = r#"<feed><name>Demo</name><entry><yt:videoId>abc12345678</yt:videoId><title>Rust &amp; Alacritty</title><author><name>Demo</name></author><published>2026-12-01T10:00:00+00:00</published></entry></feed>"#;
        let rss_items = parse_channel_rss_xml(rss, "UC_DEMO");
        assert_eq!(rss_items.len(), 1);
        assert_eq!(rss_items[0].title, "Rust & Alacritty");
    }
}
