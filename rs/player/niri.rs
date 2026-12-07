use std::process::Stdio;
use std::time::Duration;

use serde_json::Value;
use tokio::process::Command;
use tokio::time::sleep;

use crate::models::ExternalWindowMode;

pub const EXTERNAL_MPV_APP_ID: &str = "yt-tui-mpv";
pub const VIDEO_WINDOW_APP_ID: &str = "yt-tui-video";

pub fn is_niri_session() -> bool {
    std::env::var_os("NIRI_SOCKET").is_some()
        || std::env::var("XDG_CURRENT_DESKTOP")
            .is_ok_and(|d| d.eq_ignore_ascii_case("niri"))
}

/// Capture the currently focused Wayland window ID (typically Alacritty) before spawning mpv.
pub async fn capture_focused_window_id() -> Option<u64> {
    if !is_niri_session() {
        return None;
    }
    let out = Command::new("niri")
        .args(["msg", "-j", "focused-window"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .await
        .ok()?;
    let val: Value = serde_json::from_slice(&out.stdout).ok()?;
    val.get("id").and_then(Value::as_u64)
}

/// Wait for the external `yt-tui-mpv` window to appear in Niri, apply PiP or Tiled placement,
/// and return keyboard focus back to Alacritty so TUI controls stay active.
pub async fn position_mpv_window(
    mode: ExternalWindowMode,
    return_focus_id: Option<u64>,
) {
    if !is_niri_session() || mode == ExternalWindowMode::Default {
        return;
    }

    let mut mpv_win_id: Option<u64> = None;
    for _ in 0..30 {
        if let Some(id) = find_window_id(EXTERNAL_MPV_APP_ID).await {
            mpv_win_id = Some(id);
            break;
        }
        sleep(Duration::from_millis(100)).await;
    }

    let Some(win_id) = mpv_win_id else {
        return;
    };

    let id_str = win_id.to_string();
    match mode {
        ExternalWindowMode::NiriPip => {
            let _ = run_niri_action(&["move-window-to-floating", "--id", &id_str]).await;
            let _ = run_niri_action(&["set-window-width", "--id", &id_str, "640"]).await;
            let _ = run_niri_action(&["set-window-height", "--id", &id_str, "360"]).await;
        }
        ExternalWindowMode::NiriTile => {
            let _ = run_niri_action(&["move-window-to-tiling", "--id", &id_str]).await;
        }
        ExternalWindowMode::Default => {}
    }

    if let Some(term_id) = return_focus_id {
        let term_str = term_id.to_string();
        let _ = run_niri_action(&["focus-window", "--id", &term_str]).await;
    }
}

/// Float and size the native `yt-tui-video` FullHD GPU window into PiP mode in Niri,
/// optionally keeping keyboard focus on Alacritty.
pub async fn float_video_window(width: u32, height: u32, return_focus_id: Option<u64>) {
    if !is_niri_session() {
        return;
    }

    let mut vid_win_id: Option<u64> = None;
    for _ in 0..25 {
        if let Some(id) = find_window_id(VIDEO_WINDOW_APP_ID).await {
            vid_win_id = Some(id);
            break;
        }
        sleep(Duration::from_millis(40)).await;
    }

    let Some(win_id) = vid_win_id else {
        return;
    };

    let id_str = win_id.to_string();
    let w_str = width.clamp(320, 1280).to_string();
    let h_str = height.clamp(180, 960).to_string();
    let _ = run_niri_action(&["move-window-to-floating", "--id", &id_str]).await;
    let _ = run_niri_action(&["set-window-width", "--id", &id_str, &w_str]).await;
    let _ = run_niri_action(&["set-window-height", "--id", &id_str, &h_str]).await;

    if let Some(tid) = return_focus_id.filter(|&id| id != win_id) {
        let term_str = tid.to_string();
        let _ = run_niri_action(&["focus-window", "--id", &term_str]).await;
    }
}

async fn find_window_id(app_id: &str) -> Option<u64> {
    let out = Command::new("niri")
        .args(["msg", "-j", "windows"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .await
        .ok()?;
    let wins: Vec<Value> = serde_json::from_slice(&out.stdout).ok()?;
    wins.into_iter().find_map(|w| {
        let aid = w.get("app_id").and_then(Value::as_str).unwrap_or("");
        if aid == app_id {
            w.get("id").and_then(Value::as_u64)
        } else {
            None
        }
    })
}

async fn run_niri_action(args: &[&str]) -> bool {
    let mut cmd_args = Vec::with_capacity(args.len() + 2);
    cmd_args.push("msg");
    cmd_args.push("action");
    cmd_args.extend_from_slice(args);
    Command::new("niri")
        .args(&cmd_args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .is_ok_and(|s| s.success())
}
