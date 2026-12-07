use anyhow::Result;
use reqwest::Client;
use serde_json::Value;

use crate::models::{SponsorCategory, SponsorSegment};

/// Fetch SponsorBlock skip segments for a YouTube `video_id`.
/// Returns an empty vector gracefully when no segments exist (HTTP 404).
pub async fn fetch_segments(
    http: &Client,
    video_id: &str,
    categories: &[SponsorCategory],
) -> Result<Vec<SponsorSegment>> {
    if video_id.len() != 11 || categories.is_empty() {
        return Ok(Vec::new());
    }

    let cats_json = serde_json::to_string(
        &categories
            .iter()
            .map(|c| c.api_name())
            .collect::<Vec<_>>(),
    )?;

    let resp = http
        .get("https://sponsor.ajay.app/api/skipSegments")
        .query(&[("videoID", video_id), ("categories", &cats_json)])
        .send()
        .await?;

    if resp.status().as_u16() == 404 {
        return Ok(Vec::new());
    }
    if !resp.status().is_success() {
        return Ok(Vec::new());
    }

    let val: Value = resp.json().await?;
    Ok(parse_sponsorblock_json(&val))
}

pub fn parse_sponsorblock_json(val: &Value) -> Vec<SponsorSegment> {
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    let mut segments = Vec::new();
    for item in arr {
        let Some(seg) = item.get("segment").and_then(Value::as_array) else {
            continue;
        };
        if seg.len() < 2 {
            continue;
        }
        let Some(start) = seg[0].as_f64() else {
            continue;
        };
        let Some(end) = seg[1].as_f64() else {
            continue;
        };
        if end <= start {
            continue;
        }
        let Some(cat) = item
            .get("category")
            .and_then(Value::as_str)
            .and_then(SponsorCategory::from_api)
        else {
            continue;
        };
        let uuid = item
            .get("UUID")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        segments.push(SponsorSegment {
            uuid,
            start_secs: start,
            end_secs: end,
            category: cat,
        });
    }
    segments.sort_by(|a, b| a.start_secs.total_cmp(&b.start_secs));
    segments
}

/// Find a segment that should be auto-skipped at `time_pos`, avoiding double-skipping the same UUID.
pub fn find_skip_target<'a>(
    segments: &'a [SponsorSegment],
    time_pos: f64,
    last_skipped_uuid: Option<&str>,
) -> Option<&'a SponsorSegment> {
    segments.iter().find(|s| {
        time_pos >= s.start_secs
            && time_pos < (s.end_secs - 0.6)
            && last_skipped_uuid != Some(s.uuid.as_str())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sponsorblock_segments_and_finds_skip_target() {
        let payload = serde_json::json!([
            { "segment": [15.2, 45.8], "category": "sponsor", "UUID": "u1" },
            { "segment": [120.0, 140.0], "category": "music_offtopic", "UUID": "u2" }
        ]);
        let segs = parse_sponsorblock_json(&payload);
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[0].category, SponsorCategory::Sponsor);
        assert_eq!(segs[1].category, SponsorCategory::MusicOfftopic);

        let hit = find_skip_target(&segs, 20.0, None).unwrap();
        assert_eq!(hit.uuid, "u1");
        assert!(find_skip_target(&segs, 20.0, Some("u1")).is_none());
        assert!(find_skip_target(&segs, 60.0, None).is_none());
    }
}
