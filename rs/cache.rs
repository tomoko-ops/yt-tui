use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use image::DynamicImage;
use reqwest::Client;
use rusqlite::{Connection, params};
use tokio::process::Command;

use crate::models::{ChannelBookmark, DownloadFormat, MediaItem, Playlist, sanitize_key};

const AUDIO_EXTS: &[&str] = &["opus", "m4a", "webm", "ogg", "mp3", "aac", "flac", "wav"];

/// Manages SQLite persistence (history, resume timestamps, channel bookmarks, cached lists),
/// local thumbnail cache, LRU audio cache, and explicit yt-dlp + ffmpeg downloads.
#[derive(Clone)]
pub struct CacheManager {
    root: PathBuf,
    covers_dir: PathBuf,
    audio_dir: PathBuf,
    db: Arc<Mutex<Connection>>,
    http: Client,
}

impl CacheManager {
    pub fn new() -> Result<Self> {
        let root = dirs::cache_dir()
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join("yt-tui");
        Self::new_at_root(root)
    }

    pub fn new_at_root(root: PathBuf) -> Result<Self> {
        let covers_dir = root.join("covers");
        let audio_dir = root.join("audio");
        fs::create_dir_all(&covers_dir)
            .with_context(|| format!("Failed to create covers dir {}", covers_dir.display()))?;
        fs::create_dir_all(&audio_dir)
            .with_context(|| format!("Failed to create audio cache dir {}", audio_dir.display()))?;

        // Clean up interrupted partial files
        if let Ok(entries) = fs::read_dir(&audio_dir) {
            for entry in entries.flatten() {
                if let Some(name) = entry.file_name().to_str() {
                    if name.starts_with(".tmp_") || name.ends_with(".part") {
                        let _ = fs::remove_file(entry.path());
                    }
                }
            }
        }

        let db_path = root.join("yt-tui.db");
        let conn = Connection::open(&db_path)
            .with_context(|| format!("Failed to open SQLite DB at {}", db_path.display()))?;
        init_schema(&conn)?;

        let http = Client::builder()
            .timeout(Duration::from_secs(12))
            .user_agent("yt-tui/0.1 (YouTube TUI Player)")
            .build()
            .context("Failed to initialize HTTP client")?;

        Ok(Self {
            root,
            covers_dir,
            audio_dir,
            db: Arc::new(Mutex::new(conn)),
            http,
        })
    }

    #[allow(dead_code)]
    pub fn root_dir(&self) -> &Path {
        &self.root
    }

    pub fn cover_path(&self, item_id: &str) -> PathBuf {
        self.covers_dir
            .join(format!("{}.img", sanitize_key(item_id)))
    }

    // -------------------------------------------------------------------------
    // SQLite History, Resume Position, Bookmarked Channels & Cached Lists
    // -------------------------------------------------------------------------

    pub fn record_play(&self, item: &MediaItem, position_secs: f64) -> Result<()> {
        let now = unix_ts();
        let conn = self.db.lock().map_err(|_| anyhow::anyhow!("db lock"))?;
        conn.execute(
            r#"
            INSERT INTO history (
                video_id, title, channel, channel_id, url, duration,
                thumbnail_url, is_music, position_secs, last_played_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
            ON CONFLICT(video_id) DO UPDATE SET
                title = excluded.title,
                channel = excluded.channel,
                channel_id = COALESCE(excluded.channel_id, history.channel_id),
                url = excluded.url,
                duration = COALESCE(excluded.duration, history.duration),
                thumbnail_url = COALESCE(excluded.thumbnail_url, history.thumbnail_url),
                is_music = excluded.is_music,
                last_played_at = excluded.last_played_at
            "#,
            params![
                item.id,
                item.title,
                item.channel,
                item.channel_id,
                item.url,
                item.duration,
                item.thumbnail_url,
                if item.is_music { 1i64 } else { 0i64 },
                position_secs.max(0.0),
                now,
            ],
        )?;
        Ok(())
    }

    pub fn update_resume_position(&self, video_id: &str, position_secs: f64) -> Result<()> {
        let conn = self.db.lock().map_err(|_| anyhow::anyhow!("db lock"))?;
        conn.execute(
            "UPDATE history SET position_secs = ?1 WHERE video_id = ?2",
            params![position_secs.max(0.0), video_id],
        )?;
        Ok(())
    }

    pub fn get_resume_position(&self, video_id: &str) -> Option<f64> {
        let conn = self.db.lock().ok()?;
        let pos: f64 = conn
            .query_row(
                "SELECT position_secs FROM history WHERE video_id = ?1",
                params![video_id],
                |row| row.get(0),
            )
            .ok()?;
        if pos > 10.0 { Some(pos) } else { None }
    }

    pub fn load_history(&self, limit: usize) -> Vec<(MediaItem, f64)> {
        let Ok(conn) = self.db.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(
            r#"
            SELECT video_id, title, channel, channel_id, url, duration,
                   thumbnail_url, is_music, position_secs
            FROM history
            ORDER BY last_played_at DESC
            LIMIT ?1
            "#,
        ) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map(params![limit as i64], |row| {
            let is_music: i64 = row.get(7)?;
            let pos: f64 = row.get(8)?;
            Ok((
                MediaItem {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    channel: row.get(2)?,
                    channel_id: row.get(3)?,
                    url: row.get(4)?,
                    duration: row.get(5)?,
                    thumbnail_url: row.get(6)?,
                    view_count: None,
                    published: None,
                    is_music: is_music != 0,
                    album: None,
                    is_playlist: false,
                    is_channel: false,
                },
                pos,
            ))
        }) else {
            return Vec::new();
        };
        rows.flatten().collect()
    }

    pub fn add_channel_bookmark(&self, ch: &ChannelBookmark) -> Result<()> {
        let now = unix_ts();
        let conn = self.db.lock().map_err(|_| anyhow::anyhow!("db lock"))?;
        conn.execute(
            r#"
            INSERT INTO channels (channel_id, name, url, thumbnail_url, added_at)
            VALUES (?1, ?2, ?3, ?4, ?5)
            ON CONFLICT(channel_id) DO UPDATE SET
                name = excluded.name,
                url = excluded.url,
                thumbnail_url = COALESCE(excluded.thumbnail_url, channels.thumbnail_url)
            "#,
            params![ch.channel_id, ch.name, ch.url, ch.thumbnail_url, now],
        )?;
        Ok(())
    }

    pub fn remove_channel_bookmark(&self, channel_id: &str) -> Result<()> {
        let conn = self.db.lock().map_err(|_| anyhow::anyhow!("db lock"))?;
        conn.execute(
            "DELETE FROM channels WHERE channel_id = ?1",
            params![channel_id],
        )?;
        Ok(())
    }

    pub fn is_channel_bookmarked(&self, channel_id: &str) -> bool {
        let Ok(conn) = self.db.lock() else {
            return false;
        };
        conn.query_row(
            "SELECT 1 FROM channels WHERE channel_id = ?1",
            params![channel_id],
            |_| Ok(1i64),
        )
        .is_ok()
    }

    pub fn list_channel_bookmarks(&self) -> Vec<ChannelBookmark> {
        let Ok(conn) = self.db.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT channel_id, name, url, thumbnail_url FROM channels ORDER BY added_at DESC",
        ) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map([], |row| {
            Ok(ChannelBookmark {
                channel_id: row.get(0)?,
                name: row.get(1)?,
                url: row.get(2)?,
                thumbnail_url: row.get(3)?,
            })
        }) else {
            return Vec::new();
        };
        rows.flatten().collect()
    }

    pub fn save_cached_items(&self, key: &str, items: &[MediaItem]) -> Result<()> {
        let json = serde_json::to_string(items)?;
        let now = unix_ts();
        let conn = self.db.lock().map_err(|_| anyhow::anyhow!("db lock"))?;
        conn.execute(
            r#"
            INSERT INTO cached_lists (cache_key, payload_json, updated_at)
            VALUES (?1, ?2, ?3)
            ON CONFLICT(cache_key) DO UPDATE SET
                payload_json = excluded.payload_json,
                updated_at = excluded.updated_at
            "#,
            params![key, json, now],
        )?;
        Ok(())
    }

    pub fn load_cached_items(&self, key: &str) -> Option<Vec<MediaItem>> {
        let conn = self.db.lock().ok()?;
        let json: String = conn
            .query_row(
                "SELECT payload_json FROM cached_lists WHERE cache_key = ?1",
                params![key],
                |row| row.get(0),
            )
            .ok()?;
        serde_json::from_str(&json).ok()
    }

    pub fn save_cached_playlists(&self, key: &str, playlists: &[Playlist]) -> Result<()> {
        let json = serde_json::to_string(playlists)?;
        let now = unix_ts();
        let conn = self.db.lock().map_err(|_| anyhow::anyhow!("db lock"))?;
        conn.execute(
            r#"
            INSERT INTO cached_lists (cache_key, payload_json, updated_at)
            VALUES (?1, ?2, ?3)
            ON CONFLICT(cache_key) DO UPDATE SET
                payload_json = excluded.payload_json,
                updated_at = excluded.updated_at
            "#,
            params![key, json, now],
        )?;
        Ok(())
    }

    pub fn load_cached_playlists(&self, key: &str) -> Option<Vec<Playlist>> {
        let conn = self.db.lock().ok()?;
        let json: String = conn
            .query_row(
                "SELECT payload_json FROM cached_lists WHERE cache_key = ?1",
                params![key],
                |row| row.get(0),
            )
            .ok()?;
        serde_json::from_str(&json).ok()
    }

    pub fn record_search_query(&self, query: &str) {
        let q = query.trim();
        if q.is_empty() {
            return;
        }
        let now = unix_ts();
        if let Ok(conn) = self.db.lock() {
            let _ = conn.execute(
                r#"
                INSERT INTO search_history (query, used_at) VALUES (?1, ?2)
                ON CONFLICT(query) DO UPDATE SET used_at = excluded.used_at
                "#,
                params![q, now],
            );
        }
    }

    #[allow(dead_code)]
    pub fn recent_searches(&self, limit: usize) -> Vec<String> {
        let Ok(conn) = self.db.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) =
            conn.prepare("SELECT query FROM search_history ORDER BY used_at DESC LIMIT ?1")
        else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map(params![limit as i64], |row| row.get(0)) else {
            return Vec::new();
        };
        rows.flatten().collect()
    }

    // -------------------------------------------------------------------------
    // Cover Artwork Cache
    // -------------------------------------------------------------------------

    pub fn load_cached_cover(&self, item_id: &str) -> Option<DynamicImage> {
        let path = self.cover_path(item_id);
        let bytes = fs::read(path).ok()?;
        image::load_from_memory(&bytes).ok()
    }

    pub async fn get_or_fetch_cover(
        &self,
        item_id: &str,
        raw_url: &str,
        is_music: bool,
    ) -> Result<DynamicImage> {
        let path = self.cover_path(item_id);
        if path.exists() {
            if let Ok(bytes) = tokio::fs::read(&path).await {
                if let Ok(img) = image::load_from_memory(&bytes) {
                    return Ok(img);
                }
            }
        }

        let candidates = build_max_quality_urls(raw_url, item_id, is_music);
        let mut last_err = anyhow::anyhow!("No cover URL candidates");

        for url in candidates {
            match self.http.get(&url).send().await {
                Ok(resp) if resp.status().is_success() => match resp.bytes().await {
                    Ok(bytes) if bytes.len() > 256 => {
                        if let Ok(img) = image::load_from_memory(&bytes) {
                            let _ = tokio::fs::write(&path, &bytes).await;
                            return Ok(img);
                        }
                    }
                    Ok(_) => last_err = anyhow::anyhow!("Empty cover body from {url}"),
                    Err(e) => last_err = e.into(),
                },
                Ok(resp) => last_err = anyhow::anyhow!("HTTP {} for {}", resp.status(), url),
                Err(e) => last_err = e.into(),
            }
        }

        Err(last_err)
    }

    // -------------------------------------------------------------------------
    // Local LRU Audio Cache + Explicit Downloads
    // -------------------------------------------------------------------------

    pub fn find_cached_audio(&self, item_id: &str) -> Option<PathBuf> {
        let key = sanitize_key(item_id);
        for ext in AUDIO_EXTS {
            let candidate = self.audio_dir.join(format!("{key}.{ext}"));
            if let Ok(meta) = fs::metadata(&candidate) {
                if meta.is_file() && meta.len() > 4096 {
                    return Some(candidate);
                }
            }
        }
        None
    }

    pub fn list_cached_audio_keys(&self) -> HashSet<String> {
        let mut keys = HashSet::new();
        let Ok(entries) = fs::read_dir(&self.audio_dir) else {
            return keys;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.len() <= 4096 {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with(".tmp_") || name.ends_with(".part") {
                continue;
            }
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                keys.insert(stem.to_string());
            }
        }
        keys
    }

    pub fn touch_cached_audio(&self, path: &Path) {
        if let Ok(file) = fs::OpenOptions::new().write(true).open(path) {
            let _ = file.set_modified(SystemTime::now());
        }
    }

    pub async fn download_audio_to_cache(
        &self,
        item_id: &str,
        url: &str,
        cookies_browser: Option<&str>,
        max_mb: u64,
    ) -> Result<PathBuf> {
        if let Some(existing) = self.find_cached_audio(item_id) {
            self.touch_cached_audio(&existing);
            return Ok(existing);
        }

        let key = sanitize_key(item_id);
        let tmp_prefix = format!(".tmp_{key}.");
        let tmp_template = self.audio_dir.join(format!(".tmp_{key}.%(ext)s"));

        cleanup_prefix(&self.audio_dir, &tmp_prefix);

        let base_args: Vec<std::ffi::OsString> = vec![
            "-f".into(),
            "bestaudio/best".into(),
            "--no-playlist".into(),
            "--no-part".into(),
            "--no-warnings".into(),
            "--no-check-certificates".into(),
            "--retries".into(),
            "5".into(),
            "--fragment-retries".into(),
            "10".into(),
            "--concurrent-fragments".into(),
            "2".into(),
            "-o".into(),
            tmp_template.into_os_string(),
            url.into(),
        ];

        let mut output = run_ytdlp_capture(&base_args, None, "Failed to start yt-dlp for audio caching").await?;
        if !output.status.success() {
            cleanup_prefix(&self.audio_dir, &tmp_prefix);
            if let Some(browser) = clean_cookies_browser(cookies_browser) {
                output = run_ytdlp_capture(
                    &base_args,
                    Some(browser),
                    "Failed to start yt-dlp for audio caching",
                )
                .await?;
            }
        }

        if !output.status.success() {
            cleanup_prefix(&self.audio_dir, &tmp_prefix);
            let stderr = String::from_utf8_lossy(&output.stderr);
            let err_line = stderr
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("audio download failed");
            bail!("Audio cache: {err_line}");
        }

        let mut downloaded: Option<(PathBuf, String)> = None;
        if let Ok(entries) = fs::read_dir(&self.audio_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if let Some(ext) = fname.strip_prefix(&tmp_prefix) {
                    if !ext.is_empty() && !ext.ends_with("part") && path.is_file() {
                        if fs::metadata(&path).is_ok_and(|m| m.len() > 4096) {
                            let ext_owned = ext.to_string();
                            downloaded = Some((path, ext_owned));
                            break;
                        }
                    }
                }
            }
        }

        let Some((tmp_path, ext)) = downloaded else {
            cleanup_prefix(&self.audio_dir, &tmp_prefix);
            bail!("Audio cache: downloaded file missing");
        };

        let final_path = self.audio_dir.join(format!("{key}.{ext}"));
        fs::rename(&tmp_path, &final_path)?;
        self.touch_cached_audio(&final_path);

        if max_mb > 0 {
            prune_audio_dir(&self.audio_dir, max_mb * 1024 * 1024, Some(&final_path));
        }

        Ok(final_path)
    }

    /// Explicit user download (`d` modal) into `download_dir` with embedded thumbnail & metadata.
    pub async fn download_media_to_dir(
        &self,
        item: &MediaItem,
        format: DownloadFormat,
        download_dir: &Path,
        cookies_browser: Option<&str>,
    ) -> Result<String> {
        fs::create_dir_all(download_dir).with_context(|| {
            format!("Failed to create download dir {}", download_dir.display())
        })?;

        let safe_title: String = format!("{} - {}", item.channel, item.title)
            .chars()
            .map(|c| match c {
                '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
                _ => c,
            })
            .take(120)
            .collect();
        let out_tmpl = download_dir.join(format!("{safe_title} [%(id)s].%(ext)s"));

        let mut base_args: Vec<std::ffi::OsString> = vec![
            "--no-playlist".into(),
            "--no-warnings".into(),
            "--no-check-certificates".into(),
            "--add-metadata".into(),
            "--embed-thumbnail".into(),
            "-o".into(),
            out_tmpl.into_os_string(),
        ];

        match format {
            DownloadFormat::AudioOpus => {
                base_args.extend(["-x", "--audio-format", "opus", "--audio-quality", "0"].map(Into::into));
            }
            DownloadFormat::AudioM4a => {
                base_args.extend(["-x", "--audio-format", "m4a", "--audio-quality", "0"].map(Into::into));
            }
            DownloadFormat::Video1080p => {
                base_args.extend(
                    [
                        "-f",
                        "bestvideo[height<=1080]+bestaudio/best[height<=1080]/best",
                        "--merge-output-format",
                        "mkv",
                    ]
                    .map(Into::into),
                );
            }
            DownloadFormat::Video720p => {
                base_args.extend(
                    [
                        "-f",
                        "bestvideo[height<=720]+bestaudio/best[height<=720]/best",
                        "--merge-output-format",
                        "mkv",
                    ]
                    .map(Into::into),
                );
            }
        }
        base_args.push(item.url.as_str().into());

        let mut output = run_ytdlp_capture(&base_args, None, "Failed to launch yt-dlp").await?;
        if !output.status.success() {
            if let Some(browser) = clean_cookies_browser(cookies_browser) {
                output =
                    run_ytdlp_capture(&base_args, Some(browser), "Failed to launch yt-dlp").await?;
            }
        }
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let err_line = stderr
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("yt-dlp download error");
            bail!("{err_line}");
        }

        Ok(download_dir.display().to_string())
    }
}

fn clean_cookies_browser(cookies_browser: Option<&str>) -> Option<&str> {
    cookies_browser
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "none")
}

async fn run_ytdlp_capture(
    base_args: &[std::ffi::OsString],
    cookies_browser: Option<&str>,
    launch_err: &'static str,
) -> Result<std::process::Output> {
    let mut cmd = Command::new("yt-dlp");
    if let Some(browser) = cookies_browser {
        cmd.arg("--cookies-from-browser").arg(browser);
    }
    cmd.args(base_args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    cmd.output().await.context(launch_err)
}

fn init_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        r#"
        PRAGMA journal_mode = WAL;
        PRAGMA synchronous = NORMAL;

        CREATE TABLE IF NOT EXISTS history (
            video_id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            channel TEXT NOT NULL,
            channel_id TEXT,
            url TEXT NOT NULL,
            duration REAL,
            thumbnail_url TEXT,
            is_music INTEGER NOT NULL DEFAULT 0,
            position_secs REAL NOT NULL DEFAULT 0.0,
            last_played_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS channels (
            channel_id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            url TEXT NOT NULL,
            thumbnail_url TEXT,
            added_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS cached_lists (
            cache_key TEXT PRIMARY KEY,
            payload_json TEXT NOT NULL,
            updated_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS search_history (
            query TEXT PRIMARY KEY,
            used_at INTEGER NOT NULL
        );
        "#,
    )?;
    Ok(())
}

/// Upgrade YouTube and YouTube Music thumbnail URLs to highest resolution candidates.
pub fn build_max_quality_urls(raw_url: &str, item_id: &str, is_music: bool) -> Vec<String> {
    let mut urls = Vec::new();
    let trimmed = raw_url.trim();

    // 1) YouTube Music square artwork on lh3.googleusercontent.com / yt3.ggpht.com
    if trimmed.contains("googleusercontent.com") || trimmed.contains("ggpht.com") {
        if let Some((base, _)) = trimmed.split_once('=') {
            urls.push(format!("{base}=w1000-h1000-l90-rj"));
            urls.push(format!("{base}=w544-h544-l90-rj"));
        }
    }

    // 2) Standard YouTube video thumbnails (`i.ytimg.com`)
    let clean_id = if item_id.len() == 11
        && item_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        Some(item_id)
    } else {
        None
    };

    if (!is_music || !trimmed.contains("googleusercontent.com")) && clean_id.is_some() {
        let id = clean_id.unwrap();
        urls.push(format!("https://i.ytimg.com/vi/{id}/maxresdefault.jpg"));
        urls.push(format!("https://i.ytimg.com/vi/{id}/sddefault.jpg"));
        urls.push(format!("https://i.ytimg.com/vi/{id}/hq720.jpg"));
        urls.push(format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"));
    }

    if !trimmed.is_empty() {
        let raw = trimmed.to_string();
        if !urls.contains(&raw) {
            urls.push(raw);
        }
    }

    urls
}

fn cleanup_prefix(dir: &Path, prefix: &str) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                if name.starts_with(prefix) {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
    }
}

fn prune_audio_dir(dir: &Path, max_bytes: u64, keep_path: Option<&Path>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total_bytes: u64 = 0;

    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with(".tmp_") || name.ends_with(".part") {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let len = meta.len();
        let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        total_bytes = total_bytes.saturating_add(len);
        files.push((path, len, mtime));
    }

    if total_bytes <= max_bytes {
        return;
    }

    files.sort_by_key(|(_, _, mtime)| *mtime);

    for (path, len, _) in files {
        if total_bytes <= max_bytes {
            break;
        }
        if keep_path.is_some_and(|k| k == path) {
            continue;
        }
        if fs::remove_file(&path).is_ok() {
            total_bytes = total_bytes.saturating_sub(len);
        }
    }
}

fn unix_ts() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrades_yt_and_ytm_cover_urls() {
        let ytm = "https://lh3.googleusercontent.com/abc=w120-h120-l90-rj";
        let ytm_urls = build_max_quality_urls(ytm, "dQw4w9WgXcQ", true);
        assert_eq!(
            ytm_urls[0],
            "https://lh3.googleusercontent.com/abc=w1000-h1000-l90-rj"
        );
        assert_eq!(
            ytm_urls[1],
            "https://lh3.googleusercontent.com/abc=w544-h544-l90-rj"
        );

        let yt_urls = build_max_quality_urls(
            "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg",
            "dQw4w9WgXcQ",
            false,
        );
        assert_eq!(
            yt_urls[0],
            "https://i.ytimg.com/vi/dQw4w9WgXcQ/maxresdefault.jpg"
        );
    }

    #[test]
    fn sqlite_history_resume_channels_and_lists_roundtrip() {
        let dir = std::env::temp_dir().join("yt_tui_sqlite_unit");
        let _ = fs::remove_dir_all(&dir);
        let cache = CacheManager::new_at_root(dir.clone()).unwrap();

        let item = MediaItem {
            id: "dQw4w9WgXcQ".into(),
            title: "Test Track".into(),
            channel: "Test Channel".into(),
            channel_id: Some("UC123".into()),
            url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".into(),
            duration: Some(600.0),
            thumbnail_url: None,
            view_count: None,
            published: None,
            is_music: false,
            album: None,
            is_playlist: false,
            is_channel: false,
        };

        cache.record_play(&item, 0.0).unwrap();
        assert_eq!(cache.get_resume_position("dQw4w9WgXcQ"), None);
        cache.update_resume_position("dQw4w9WgXcQ", 142.5).unwrap();
        assert_eq!(cache.get_resume_position("dQw4w9WgXcQ"), Some(142.5));

        let hist = cache.load_history(10);
        assert_eq!(hist.len(), 1);
        assert_eq!(hist[0].0.id, "dQw4w9WgXcQ");

        let ch = ChannelBookmark {
            channel_id: "UC123".into(),
            name: "Test Channel".into(),
            url: "https://www.youtube.com/channel/UC123".into(),
            thumbnail_url: None,
        };
        cache.add_channel_bookmark(&ch).unwrap();
        assert!(cache.is_channel_bookmarked("UC123"));
        assert_eq!(cache.list_channel_bookmarks().len(), 1);
        cache.remove_channel_bookmark("UC123").unwrap();
        assert!(!cache.is_channel_bookmarked("UC123"));

        cache.save_cached_items("likes", &[item]).unwrap();
        let loaded = cache.load_cached_items("likes").unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].title, "Test Track");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn prunes_oldest_audio_cache_files_when_over_limit() {
        let dir = std::env::temp_dir().join("yt_tui_lru_unit");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let f_old = dir.join("old.opus");
        let f_new = dir.join("new.opus");
        fs::write(&f_old, vec![1u8; 6000]).unwrap();
        let old_time = SystemTime::now() - Duration::from_secs(3600);
        fs::OpenOptions::new()
            .write(true)
            .open(&f_old)
            .unwrap()
            .set_modified(old_time)
            .unwrap();
        fs::write(&f_new, vec![2u8; 6000]).unwrap();

        prune_audio_dir(&dir, 8000, Some(&f_new));
        assert!(!f_old.exists());
        assert!(f_new.exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
