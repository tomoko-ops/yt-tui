use std::process::Stdio;

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::Value;
use tokio::process::Command;

use crate::models::{MediaItem, Playlist};

#[derive(Debug, Deserialize)]
struct YtThumbnail {
    url: Option<String>,
    width: Option<u64>,
    height: Option<u64>,
    preference: Option<i64>,
}

/// Wrapper around the system `yt-dlp` binary for authenticated feeds (Likes, Watch Later,
/// Subscriptions, Playlists) and search/metadata fallback.
pub struct YtDlpClient;

impl YtDlpClient {
    pub async fn fetch_likes(cookies_browser: Option<&str>) -> Result<Vec<MediaItem>> {
        Self::fetch_playlist_items(
            "https://www.youtube.com/playlist?list=LL",
            cookies_browser,
            false,
            None,
        )
        .await
    }

    pub async fn fetch_watch_later(cookies_browser: Option<&str>) -> Result<Vec<MediaItem>> {
        Self::fetch_playlist_items(
            "https://www.youtube.com/playlist?list=WL",
            cookies_browser,
            false,
            None,
        )
        .await
    }

    pub async fn fetch_subscriptions_feed(
        cookies_browser: Option<&str>,
    ) -> Result<Vec<MediaItem>> {
        Self::fetch_playlist_items(
            "https://www.youtube.com/feed/subscriptions",
            cookies_browser,
            false,
            Some(60),
        )
        .await
    }

    pub async fn fetch_playlists(cookies_browser: Option<&str>) -> Result<Vec<Playlist>> {
        let root = Self::run_yt_dlp_json(
            "https://www.youtube.com/feed/playlists",
            cookies_browser,
            true,
            Some(50),
        )
        .await?;
        Ok(parse_playlists_from_json(&root))
    }

    pub async fn fetch_playlist_items(
        playlist_url: &str,
        cookies_browser: Option<&str>,
        is_music: bool,
        limit: Option<usize>,
    ) -> Result<Vec<MediaItem>> {
        let root = Self::run_yt_dlp_json(playlist_url, cookies_browser, true, limit).await?;
        Ok(parse_items_from_json(&root, is_music))
    }

    pub async fn fetch_channel_videos(
        channel_url: &str,
        cookies_browser: Option<&str>,
    ) -> Result<Vec<MediaItem>> {
        let target = if channel_url.ends_with("/videos") || channel_url.ends_with("/streams") {
            channel_url.to_string()
        } else {
            format!("{}/videos", channel_url.trim_end_matches('/'))
        };
        Self::fetch_playlist_items(&target, cookies_browser, false, Some(40)).await
    }

    pub async fn search_fallback(
        query: &str,
        limit: usize,
        cookies_browser: Option<&str>,
        is_music: bool,
    ) -> Result<Vec<MediaItem>> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let expr = format!("ytsearch{limit}:{q}");
        Self::fetch_playlist_items(&expr, cookies_browser, is_music, None).await
    }

    async fn run_yt_dlp_json(
        target: &str,
        cookies_browser: Option<&str>,
        flat_playlist: bool,
        playlist_end: Option<usize>,
    ) -> Result<Value> {
        let mut args: Vec<String> = vec![
            "--ignore-errors".into(),
            "--no-check-certificates".into(),
            "-J".into(),
        ];
        if flat_playlist {
            args.push("--flat-playlist".into());
        }
        if let Some(n) = playlist_end {
            args.push("--playlist-end".into());
            args.push(n.to_string());
        }
        if let Some(browser) = cookies_browser
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "none")
        {
            args.push("--cookies-from-browser".into());
            args.push(browser.to_string());
        }
        args.push(target.to_string());

        let mut cmd = Command::new("yt-dlp");
        cmd.args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let output = cmd.output().await.map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                anyhow::anyhow!("yt-dlp not found. Install it: sudo pacman -S yt-dlp")
            } else {
                anyhow::anyhow!("Failed to launch yt-dlp: {e}")
            }
        })?;

        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let trimmed_out = stdout.trim();
        let exit_code = output.status.code().unwrap_or(-1);

        let format_stderr = |raw: &str| -> String {
            let errors: Vec<&str> = raw
                .lines()
                .map(str::trim)
                .filter(|l| l.starts_with("ERROR:"))
                .collect();
            if !errors.is_empty() {
                return errors.join("\n");
            }
            let non_empty: Vec<&str> = raw
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect();
            if !non_empty.is_empty() {
                let start = non_empty.len().saturating_sub(4);
                return non_empty[start..].join("\n");
            }
            "yt-dlp returned empty output".to_string()
        };

        if trimmed_out.is_empty() || trimmed_out == "null" {
            let err_msg = format_stderr(&stderr);
            bail!("yt-dlp (exit {exit_code}): {err_msg}");
        }

        let parsed = if let Ok(val) = serde_json::from_str::<Value>(trimmed_out) {
            Some(val)
        } else {
            let mut entries = Vec::new();
            for line in trimmed_out.lines() {
                let l = line.trim();
                if l.is_empty() || l == "null" {
                    continue;
                }
                if let Ok(v) = serde_json::from_str::<Value>(l) {
                    if !v.is_null() {
                        entries.push(v);
                    }
                }
            }
            if !entries.is_empty() {
                Some(serde_json::json!({ "entries": entries }))
            } else {
                None
            }
        };

        match parsed {
            Some(val) if !val.is_null() => {
                let has_entries = val
                    .get("entries")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().any(|v| !v.is_null()))
                    .unwrap_or(true);
                if !output.status.success() && !has_entries {
                    bail!("yt-dlp (exit {exit_code}): {}", format_stderr(&stderr));
                }
                Ok(val)
            }
            _ => Err(anyhow::anyhow!(
                "yt-dlp JSON parse error (exit {exit_code}): {}",
                format_stderr(&stderr)
            ))
            .with_context(|| stderr.to_string()),
        }
    }
}

pub fn parse_items_from_json(root: &Value, default_music: bool) -> Vec<MediaItem> {
    let album_name = root
        .get("title")
        .and_then(Value::as_str)
        .map(ToString::to_string);

    let items: Vec<&Value> = if let Some(arr) = root.get("entries").and_then(Value::as_array) {
        arr.iter().filter(|v| !v.is_null()).collect()
    } else if root.is_object() {
        vec![root]
    } else {
        Vec::new()
    };

    let mut out = Vec::with_capacity(items.len());
    for (idx, item) in items.into_iter().enumerate() {
        let id = item
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("yt_{idx}"));

        let raw_url = item
            .get("webpage_url")
            .or_else(|| item.get("url"))
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");

        let url = if raw_url.starts_with("http://") || raw_url.starts_with("https://") {
            raw_url.to_string()
        } else {
            format!("https://www.youtube.com/watch?v={id}")
        };

        let title = item
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Untitled")
            .to_string();

        if matches!(title.as_str(), "[Private video]" | "[Deleted video]") {
            continue;
        }

        let channel = item
            .get("channel")
            .or_else(|| item.get("uploader"))
            .or_else(|| item.get("artist"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("YouTube")
            .to_string();

        let channel_id = item
            .get("channel_id")
            .or_else(|| item.get("uploader_id"))
            .and_then(Value::as_str)
            .map(ToString::to_string);

        let duration = item.get("duration").and_then(Value::as_f64);
        let thumbnail_url = extract_best_thumbnail(item, &id);
        let is_music = default_music || url.contains("music.youtube.com");

        out.push(MediaItem {
            id,
            title,
            channel,
            channel_id,
            url,
            duration,
            thumbnail_url,
            view_count: None,
            published: None,
            is_music,
            album: album_name.clone(),
            is_playlist: false,
            is_channel: false,
        });
    }
    out
}

pub fn parse_playlists_from_json(root: &Value) -> Vec<Playlist> {
    let Some(entries) = root.get("entries").and_then(Value::as_array) else {
        return Vec::new();
    };

    let mut out = Vec::with_capacity(entries.len());
    for (idx, item) in entries.iter().filter(|v| !v.is_null()).enumerate() {
        let id = item
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("pl_{idx}"));
        let raw_url = item
            .get("webpage_url")
            .or_else(|| item.get("url"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let url = if raw_url.starts_with("http") {
            raw_url.to_string()
        } else {
            format!("https://www.youtube.com/playlist?list={id}")
        };
        let title = item
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Playlist")
            .to_string();
        let author = item
            .get("uploader")
            .or_else(|| item.get("channel"))
            .and_then(Value::as_str)
            .unwrap_or("YouTube")
            .to_string();
        let track_count = item
            .get("playlist_count")
            .or_else(|| item.get("n_entries"))
            .and_then(Value::as_u64)
            .map(|n| n as usize);
        let thumbnail_url = extract_best_thumbnail(item, &id);

        out.push(Playlist {
            id,
            title,
            author,
            url,
            track_count,
            thumbnail_url,
        });
    }
    out
}

fn extract_best_thumbnail(item: &Value, id: &str) -> Option<String> {
    if let Some(thumbs_val) = item.get("thumbnails") {
        if let Ok(thumbs) = serde_json::from_value::<Vec<YtThumbnail>>(thumbs_val.clone()) {
            let best = thumbs
                .into_iter()
                .filter_map(|t| {
                    let url = t.url?.trim().to_string();
                    if url.is_empty() {
                        return None;
                    }
                    let area = t.width.unwrap_or(0).saturating_mul(t.height.unwrap_or(0));
                    let pref = t.preference.unwrap_or(0);
                    Some((area, pref, url))
                })
                .max_by_key(|(area, pref, _)| (*area, *pref));
            if let Some((_, _, url)) = best {
                return Some(url);
            }
        }
    }
    item.get("thumbnail")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .or_else(|| {
            if id.len() == 11 {
                Some(format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"))
            } else {
                None
            }
        })
}
