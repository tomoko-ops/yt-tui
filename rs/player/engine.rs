use std::ffi::c_void;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::process::{Child, Command};
use tokio::sync::mpsc;
use tokio::time::sleep;

use crate::models::{ExternalWindowMode, PlaybackMode, PlayerState, QualityMode};
use crate::player::libmpv_ffi::{
    AlignedRgb0Buffer, MPV_END_FILE_REASON_EOF, MPV_END_FILE_REASON_ERROR, MPV_FORMAT_DOUBLE,
    MPV_FORMAT_FLAG, MPV_FORMAT_INT64, MPV_FORMAT_STRING, MPV_RENDER_UPDATE_FRAME,
    MpvGlRenderContext, MpvHandle, MpvPropValue, MpvRawEvent, MpvSwRenderContext,
};
use crate::player::niri;
use crate::player::wayland_overlay::{
    OverlayWindowConfig, WaylandOverlay, WindowAction, egl_get_proc_address,
};
use crate::render::video_tui::{RenderedVideoFrame, quantize_rgb0_frame};

#[derive(Debug, Clone)]
pub enum PlayerEvent {
    StateUpdated(PlayerState),
    WindowAction(WindowAction),
    TrackEndedEof,
    Error(String),
}

#[derive(Debug, Clone, Copy)]
pub struct VideoViewport {
    pub cols: u16,
    pub rows: u16,
    pub quality: QualityMode,
    pub font_size: (u16, u16),
}

impl Default for VideoViewport {
    fn default() -> Self {
        Self {
            cols: 44,
            rows: 16,
            quality: QualityMode::UltraSextant3D,
            font_size: (9, 18),
        }
    }
}

enum EngineCmd {
    LoadUrl {
        url: String,
        start_secs: f64,
        with_video: bool,
        max_height: u32,
    },
    SetPlaybackMode(PlaybackMode),
    SetMaxHeight(u32),
    TogglePause,
    SetPause(bool),
    SeekRelative(f64),
    SeekAbsolute(f64),
    SetVolume(f64),
    Stop,
    Shutdown,
}

/// Unified 60 FPS Player Engine:
/// - `TerminalVideo`: homogeneous 60 FPS Sextant video inside Alacritty
/// - `WaylandOverlay`: native Wayland `xdg_toplevel` FullHD 1080p/4K GPU window via EGL + `libmpv` OpenGL
/// - `Audio3D`: embedded `libmpv` audio-only (`vid=no`) with 3D cover & PipeWire visualizer
/// - `ExternalMpv`: standalone hardware-accelerated Wayland `mpv` window with Niri IPC
pub struct PlayerEngine {
    cmd_tx: mpsc::UnboundedSender<EngineCmd>,
    pub latest_frame: Arc<Mutex<Option<RenderedVideoFrame>>>,
    viewport: Arc<Mutex<VideoViewport>>,
    desired_window: Arc<Mutex<OverlayWindowConfig>>,
    overlay_dirty: Arc<AtomicBool>,
    window_fs_toggle: Arc<AtomicBool>,
    frame_dirty: Arc<AtomicBool>,
    worker_thread: Option<thread::JoinHandle<()>>,
}

impl PlayerEngine {
    pub fn spawn(
        socket_path: String,
        initial_volume: f64,
        cookies_browser: Option<String>,
        initial_mode: PlaybackMode,
        external_window_mode: ExternalWindowMode,
        max_height: u32,
        event_tx: mpsc::UnboundedSender<PlayerEvent>,
    ) -> Result<Self> {
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let latest_frame = Arc::new(Mutex::new(None));
        let viewport = Arc::new(Mutex::new(VideoViewport::default()));
        let desired_window = Arc::new(Mutex::new(OverlayWindowConfig::default()));
        let overlay_dirty = Arc::new(AtomicBool::new(false));
        let window_fs_toggle = Arc::new(AtomicBool::new(false));
        let frame_dirty = Arc::new(AtomicBool::new(false));

        let lf_clone = Arc::clone(&latest_frame);
        let vp_clone = Arc::clone(&viewport);
        let win_clone = Arc::clone(&desired_window);
        let od_clone = Arc::clone(&overlay_dirty);
        let fs_clone = Arc::clone(&window_fs_toggle);
        let fd_clone = Arc::clone(&frame_dirty);

        let (init_tx, init_rx) = std::sync::mpsc::channel::<Result<()>>();
        let handle = thread::Builder::new()
            .name("yt-tui-mpv".into())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();
                match rt {
                    Ok(rt) => rt.block_on(run_engine(
                        socket_path,
                        initial_volume,
                        cookies_browser,
                        initial_mode,
                        external_window_mode,
                        max_height,
                        cmd_rx,
                        event_tx,
                        lf_clone,
                        vp_clone,
                        win_clone,
                        od_clone,
                        fs_clone,
                        fd_clone,
                        init_tx,
                    )),
                    Err(e) => {
                        let _ = init_tx.send(Err(e.into()));
                    }
                }
            })
            .context("Failed to spawn mpv engine thread")?;

        init_rx
            .recv()
            .context("mpv engine thread exited during startup")??;

        Ok(Self {
            cmd_tx,
            latest_frame,
            viewport,
            desired_window,
            overlay_dirty,
            window_fs_toggle,
            frame_dirty,
            worker_thread: Some(handle),
        })
    }

    pub fn set_video_viewport(
        &self,
        cols: u16,
        rows: u16,
        quality: QualityMode,
        font_size: (u16, u16),
    ) {
        if let Ok(mut vp) = self.viewport.lock() {
            if vp.cols != cols
                || vp.rows != rows
                || vp.quality != quality
                || vp.font_size != font_size
            {
                *vp = VideoViewport {
                    cols,
                    rows,
                    quality,
                    font_size,
                };
                self.frame_dirty.store(true, Ordering::Release);
            }
        }
    }

    pub fn set_window_config(&self, cfg: OverlayWindowConfig) {
        if let Ok(mut win) = self.desired_window.lock() {
            if *win != cfg {
                *win = cfg;
                self.overlay_dirty.store(true, Ordering::Release);
            }
        }
    }

    pub fn toggle_window_fullscreen(&self) {
        self.window_fs_toggle.store(true, Ordering::Release);
    }

    pub fn take_latest_frame(&self) -> Option<RenderedVideoFrame> {
        self.latest_frame.lock().ok().and_then(|g| g.clone())
    }

    pub fn clear_frame(&self) {
        if let Ok(mut g) = self.latest_frame.lock() {
            *g = None;
        }
    }

    pub fn load_url(&self, url: String, start_secs: f64, with_video: bool, max_height: u32) {
        let _ = self.cmd_tx.send(EngineCmd::LoadUrl {
            url,
            start_secs,
            with_video,
            max_height,
        });
    }

    pub fn set_playback_mode(&self, mode: PlaybackMode) {
        let _ = self.cmd_tx.send(EngineCmd::SetPlaybackMode(mode));
    }

    pub fn set_max_height(&self, height: u32) {
        let _ = self.cmd_tx.send(EngineCmd::SetMaxHeight(height));
    }

    pub fn toggle_pause(&self) {
        let _ = self.cmd_tx.send(EngineCmd::TogglePause);
    }

    pub fn set_pause(&self, paused: bool) {
        let _ = self.cmd_tx.send(EngineCmd::SetPause(paused));
    }

    pub fn seek_relative(&self, secs: f64) {
        let _ = self.cmd_tx.send(EngineCmd::SeekRelative(secs));
    }

    pub fn seek_absolute(&self, secs: f64) {
        let _ = self.cmd_tx.send(EngineCmd::SeekAbsolute(secs));
    }

    pub fn set_volume(&self, volume: f64) {
        let _ = self
            .cmd_tx
            .send(EngineCmd::SetVolume(volume.clamp(0.0, 100.0)));
    }

    pub fn stop(&self) {
        let _ = self.cmd_tx.send(EngineCmd::Stop);
    }

    pub fn shutdown(&mut self) {
        let _ = self.cmd_tx.send(EngineCmd::Shutdown);
        if let Some(h) = self.worker_thread.take() {
            let _ = h.join();
        }
    }
}

impl Drop for PlayerEngine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct RenderSharedCtx {
    dirty: Arc<AtomicBool>,
}

struct SendCbPtr(*mut RenderSharedCtx);
unsafe impl Send for SendCbPtr {}

unsafe extern "C" fn on_mpv_render_update(cb_ctx: *mut c_void) {
    if cb_ctx.is_null() {
        return;
    }
    let ctx = unsafe { &*(cb_ctx as *const RenderSharedCtx) };
    ctx.dirty.store(true, Ordering::Release);
}

enum ActiveBackend {
    GlOverlay {
        overlay: WaylandOverlay,
        ctx: MpvGlRenderContext,
    },
    SwSextant(MpvSwRenderContext),
}

impl ActiveBackend {
    fn is_gl(&self) -> bool {
        matches!(self, Self::GlOverlay { .. })
    }
}

fn init_backend(
    mpv: &MpvHandle,
    prefer_gl: bool,
    cb_ptr: *mut RenderSharedCtx,
    event_tx: &mpsc::UnboundedSender<PlayerEvent>,
) -> Result<ActiveBackend> {
    if prefer_gl {
        match WaylandOverlay::connect() {
            Ok(overlay) => {
                overlay.make_current();
                match MpvGlRenderContext::create(mpv, overlay.wl_display_ptr(), egl_get_proc_address)
                {
                    Ok(ctx) => {
                        unsafe {
                            ctx.set_update_callback(Some(on_mpv_render_update), cb_ptr.cast());
                        }
                        return Ok(ActiveBackend::GlOverlay { overlay, ctx });
                    }
                    Err(e) => {
                        let _ = event_tx.send(PlayerEvent::Error(format!(
                            "Wayland GL fallback -> Sextant: {e}"
                        )));
                    }
                }
            }
            Err(e) => {
                let _ = event_tx.send(PlayerEvent::Error(format!(
                    "Wayland overlay unavailable -> Sextant: {e}"
                )));
            }
        }
    }

    let ctx = MpvSwRenderContext::create(mpv)?;
    unsafe {
        ctx.set_update_callback(Some(on_mpv_render_update), cb_ptr.cast());
    }
    Ok(ActiveBackend::SwSextant(ctx))
}

#[allow(clippy::too_many_arguments)]
async fn run_engine(
    socket_path: String,
    initial_volume: f64,
    cookies_browser: Option<String>,
    mut mode: PlaybackMode,
    external_window_mode: ExternalWindowMode,
    mut max_height: u32,
    mut cmd_rx: mpsc::UnboundedReceiver<EngineCmd>,
    event_tx: mpsc::UnboundedSender<PlayerEvent>,
    latest_frame: Arc<Mutex<Option<RenderedVideoFrame>>>,
    viewport: Arc<Mutex<VideoViewport>>,
    desired_window: Arc<Mutex<OverlayWindowConfig>>,
    overlay_dirty: Arc<AtomicBool>,
    window_fs_toggle: Arc<AtomicBool>,
    frame_dirty: Arc<AtomicBool>,
    init_tx: std::sync::mpsc::Sender<Result<()>>,
) {
    let mpv = match create_embedded_mpv(initial_volume, cookies_browser.as_deref(), max_height) {
        Ok(m) => Arc::new(m),
        Err(e) => {
            let _ = init_tx.send(Err(e));
            return;
        }
    };

    let cb_box = Box::new(RenderSharedCtx {
        dirty: Arc::clone(&frame_dirty),
    });
    let cb_ptr = Box::into_raw(cb_box);
    let send_cb_ptr = SendCbPtr(cb_ptr);

    let prefer_gl_init = mode == PlaybackMode::WaylandOverlay;

    let render_stop = Arc::new(AtomicBool::new(false));
    let render_active = Arc::new(AtomicBool::new(matches!(
        mode,
        PlaybackMode::WaylandOverlay | PlaybackMode::TerminalVideo
    )));
    let desired_gl = Arc::new(AtomicBool::new(prefer_gl_init));

    let rs_clone = Arc::clone(&render_stop);
    let ra_clone = Arc::clone(&render_active);
    let dg_clone = Arc::clone(&desired_gl);
    let fd_clone = Arc::clone(&frame_dirty);
    let vp_clone = Arc::clone(&viewport);
    let lf_clone = Arc::clone(&latest_frame);
    let win_clone = Arc::clone(&desired_window);
    let od_clone = Arc::clone(&overlay_dirty);
    let fs_clone = Arc::clone(&window_fs_toggle);
    let mpv_for_render = Arc::clone(&mpv);
    let ev_tx_render = event_tx.clone();
    let rt_handle = tokio::runtime::Handle::current();
    let (rinit_tx, rinit_rx) = std::sync::mpsc::channel::<Result<()>>();

    let render_thread = thread::Builder::new()
        .name("yt-tui-render".into())
        .spawn(move || {
            let cb_holder = send_cb_ptr;
            let mut backend = match init_backend(&mpv_for_render, prefer_gl_init, cb_holder.0, &ev_tx_render) {
                Ok(b) => {
                    let _ = rinit_tx.send(Ok(()));
                    Some(b)
                }
                Err(e) => {
                    let _ = rinit_tx.send(Err(e));
                    unsafe {
                        drop(Box::from_raw(cb_holder.0));
                    }
                    return;
                }
            };
            let mut rgb_buf = AlignedRgb0Buffer::new(88, 48);
            let mut seq: u64 = 0;
            let mut last_aspect_sent: f64 = 0.0;
            let mut force_redraw = false;
            let mut reported_gl_err = false;

            while !rs_clone.load(Ordering::Acquire) {
                let want_gl = dg_clone.load(Ordering::Acquire);
                let want_render = ra_clone.load(Ordering::Acquire);

                // Switch backend strictly on this render thread: detach active VO (`vid=no`)
                // before `mpv_render_context_free()` per libmpv render.h lifecycle rules.
                if backend.as_ref().is_some_and(|b| b.is_gl() != want_gl) {
                    let _ = mpv_for_render.set_property_str("vid", "no");
                    // Drop old backend (frees mpv_render_context BEFORE WaylandOverlay/EGL)
                    backend = None;
                    if (last_aspect_sent - 1.0).abs() > 0.01 && want_gl {
                        last_aspect_sent = 1.0;
                        let _ = mpv_for_render.set_property_double("monitorpixelaspect", 1.0);
                    }
                    match init_backend(&mpv_for_render, want_gl, cb_holder.0, &ev_tx_render) {
                        Ok(b) => {
                            backend = Some(b);
                            if want_render {
                                let _ = mpv_for_render.set_property_str("vid", "auto");
                            }
                            force_redraw = true;
                            reported_gl_err = false;
                            od_clone.store(true, Ordering::Release);
                            fd_clone.store(true, Ordering::Release);
                        }
                        Err(_) => {
                            dg_clone.store(false, Ordering::Release);
                            if let Ok(b) = init_backend(&mpv_for_render, false, cb_holder.0, &ev_tx_render) {
                                backend = Some(b);
                                if want_render {
                                    let _ = mpv_for_render.set_property_str("vid", "auto");
                                }
                            }
                        }
                    }
                }

                match backend.as_mut() {
                    Some(ActiveBackend::GlOverlay { overlay, ctx }) => {
                        if od_clone.swap(false, Ordering::AcqRel) || !want_render {
                            let mut cfg = win_clone.lock().map(|g| g.clone()).unwrap_or_default();
                            if !want_render {
                                cfg.visible = false;
                            }
                            match overlay.show_or_update(&cfg) {
                                Ok((mapped_or_resized, need_float)) => {
                                    if mapped_or_resized {
                                        force_redraw = true;
                                        fd_clone.store(true, Ordering::Release);
                                    }
                                    if need_float {
                                        let w = cfg.initial_width.clamp(320, 1280);
                                        let h = cfg.initial_height.clamp(180, 960);
                                        rt_handle.spawn(async move {
                                            let fid = niri::capture_focused_window_id().await;
                                            niri::float_video_window(w, h, fid).await;
                                        });
                                    }
                                }
                                Err(e) => {
                                    if !reported_gl_err {
                                        reported_gl_err = true;
                                        let _ = ev_tx_render.send(PlayerEvent::Error(format!(
                                            "Wayland window error: {e}"
                                        )));
                                    }
                                }
                            }
                        }

                        if fs_clone.swap(false, Ordering::AcqRel) {
                            overlay.toggle_fullscreen();
                        }

                        let (resized, actions) = overlay.poll_events();
                        if resized {
                            force_redraw = true;
                            fd_clone.store(true, Ordering::Release);
                        }
                        for act in actions {
                            let _ = ev_tx_render.send(PlayerEvent::WindowAction(act));
                        }

                        if want_render && overlay.is_mapped() {
                            if fd_clone.swap(false, Ordering::AcqRel) || force_redraw {
                                let flags = ctx.update();
                                if force_redraw || (flags & MPV_RENDER_UPDATE_FRAME) != 0 {
                                    force_redraw = false;
                                    overlay.make_current();
                                    let (w, h) = overlay.current_size().unwrap_or((1280, 720));
                                    match ctx.render_fbo(w, h) {
                                        Ok(()) => {
                                            reported_gl_err = false;
                                            overlay.swap_buffers();
                                        }
                                        Err(e) => {
                                            if !reported_gl_err {
                                                reported_gl_err = true;
                                                let _ = ev_tx_render.send(PlayerEvent::Error(format!(
                                                    "GL render error: {e}"
                                                )));
                                            }
                                        }
                                    }
                                }
                            } else {
                                thread::sleep(Duration::from_millis(4));
                            }
                        } else {
                            force_redraw = false;
                            thread::sleep(Duration::from_millis(8));
                        }
                    }
                    Some(ActiveBackend::SwSextant(ctx)) => {
                        let dirty = fd_clone.swap(false, Ordering::AcqRel);
                        if want_render && dirty {
                            let flags = ctx.update();
                            if (flags & MPV_RENDER_UPDATE_FRAME) != 0 {
                                let vp = vp_clone.lock().map(|g| *g).unwrap_or_default();
                                let (sub_cols, sub_rows) = match vp.quality {
                                    QualityMode::UltraSextant3D => (2usize, 3usize),
                                    QualityMode::Quadrant3D => (2usize, 2usize),
                                    QualityMode::Halfblock3D | QualityMode::RatatuiImage => {
                                        (1usize, 2usize)
                                    }
                                };
                                let sub_w = (vp.cols as usize).max(4) * sub_cols;
                                let sub_h = (vp.rows as usize).max(3) * sub_rows;
                                rgb_buf.resize_if_needed(sub_w, sub_h);

                                let fw = vp.font_size.0.max(4) as f64;
                                let fh = vp.font_size.1.max(8) as f64;
                                let sub_pixel_aspect =
                                    (fw / sub_cols as f64) / (fh / sub_rows as f64);
                                if (sub_pixel_aspect - last_aspect_sent).abs() > 0.01 {
                                    last_aspect_sent = sub_pixel_aspect;
                                    let _ = mpv_for_render
                                        .set_property_double("monitorpixelaspect", sub_pixel_aspect);
                                }

                                if ctx.render_rgb0(&mut rgb_buf).is_ok() {
                                    seq = seq.wrapping_add(1);
                                    let frame = quantize_rgb0_frame(
                                        rgb_buf.as_slice(),
                                        rgb_buf.stride,
                                        rgb_buf.width,
                                        rgb_buf.height,
                                        vp.cols,
                                        vp.rows,
                                        vp.quality,
                                        seq,
                                    );
                                    if let Ok(mut guard) = lf_clone.lock() {
                                        *guard = Some(frame);
                                    }
                                }
                            }
                        } else {
                            thread::sleep(Duration::from_millis(4));
                        }
                    }
                    None => {
                        thread::sleep(Duration::from_millis(8));
                    }
                }
            }

            // Drop render context & EGL/Wayland strictly before callback context & MpvHandle
            drop(backend);
            unsafe {
                drop(Box::from_raw(cb_holder.0));
            }
        })
        .expect("spawn render thread");

    match rinit_rx.recv() {
        Ok(Ok(())) => {
            let _ = init_tx.send(Ok(()));
        }
        Ok(Err(e)) => {
            let _ = init_tx.send(Err(e));
            let _ = render_thread.join();
            return;
        }
        Err(e) => {
            let _ = init_tx.send(Err(e.into()));
            let _ = render_thread.join();
            return;
        }
    }

    let mut state = PlayerState {
        volume: initial_volume.clamp(0.0, 100.0),
        ..Default::default()
    };
    let mut current_url: Option<String> = None;
    let mut current_start_secs = 0.0f64;
    let mut current_has_video = mode != PlaybackMode::Audio3D;
    let mut retried_with_cookies = false;
    let mut ext_proc: Option<ExternalMpv> = None;
    let mut loading_pending = false;

    let mut tick = tokio::time::interval(Duration::from_millis(16));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last_pos_poll = std::time::Instant::now();

    loop {
        tokio::select! {
            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(EngineCmd::LoadUrl { url, start_secs, with_video, max_height: mh }) => {
                        current_url = Some(url.clone());
                        current_start_secs = start_secs;
                        retried_with_cookies = false;
                        max_height = mh;
                        current_has_video = with_video;
                        loading_pending = true;
                        state.is_buffering = true;
                        state.is_playing = true;
                        state.is_paused = false;
                        state.time_pos = start_secs;
                        state.audio_codec = None;
                        state.sample_rate = None;
                        state.bitrate = None;
                        state.video_width = None;
                        state.video_height = None;
                        state.video_aspect = None;
                        state.video_fps = None;
                        let _ = event_tx.send(PlayerEvent::StateUpdated(state.clone()));

                        if mode == PlaybackMode::ExternalMpv {
                            render_active.store(false, Ordering::Release);
                            overlay_dirty.store(true, Ordering::Release);
                            let _ = mpv.command(&["stop"]);
                            if ext_proc.is_none() {
                                match ExternalMpv::spawn(
                                    &socket_path,
                                    state.volume,
                                    cookies_browser.as_deref(),
                                    max_height,
                                    external_window_mode,
                                ).await {
                                    Ok(ep) => ext_proc = Some(ep),
                                    Err(e) => {
                                        let _ = event_tx.send(PlayerEvent::Error(e.to_string()));
                                    }
                                }
                            }
                            if let Some(ep) = &ext_proc {
                                ep.load_url(&url, start_secs).await;
                            }
                        } else {
                            if let Some(mut ep) = ext_proc.take() {
                                ep.shutdown().await;
                            }
                            let want_vid = matches!(mode, PlaybackMode::WaylandOverlay | PlaybackMode::TerminalVideo) && with_video;
                            desired_gl.store(mode == PlaybackMode::WaylandOverlay, Ordering::Release);
                            render_active.store(want_vid, Ordering::Release);
                            overlay_dirty.store(true, Ordering::Release);
                            let _ = mpv.set_property_str("ytdl-raw-options", "");
                            load_embedded_url(&mpv, &url, start_secs, want_vid, max_height);
                        }
                    }

                    Some(EngineCmd::SetPlaybackMode(new_mode)) => {
                        if new_mode == mode {
                            continue;
                        }
                        let old_mode = mode;
                        mode = new_mode;
                        let resume_pos = state.time_pos;

                        let new_embedded_vid = matches!(new_mode, PlaybackMode::WaylandOverlay | PlaybackMode::TerminalVideo);
                        desired_gl.store(new_mode == PlaybackMode::WaylandOverlay, Ordering::Release);

                        match (old_mode, new_mode) {
                            (PlaybackMode::ExternalMpv, _) => {
                                if let Some(mut ep) = ext_proc.take() {
                                    ep.shutdown().await;
                                }
                                render_active.store(new_embedded_vid, Ordering::Release);
                                overlay_dirty.store(true, Ordering::Release);
                                if let Some(url) = &current_url {
                                    current_has_video = new_embedded_vid;
                                    load_embedded_url(&mpv, url, resume_pos, new_embedded_vid, max_height);
                                }
                            }
                            (_, PlaybackMode::ExternalMpv) => {
                                render_active.store(false, Ordering::Release);
                                overlay_dirty.store(true, Ordering::Release);
                                let _ = mpv.command(&["stop"]);
                                if let Ok(mut g) = latest_frame.lock() {
                                    *g = None;
                                }
                                match ExternalMpv::spawn(
                                    &socket_path,
                                    state.volume,
                                    cookies_browser.as_deref(),
                                    max_height,
                                    external_window_mode,
                                ).await {
                                    Ok(ep) => {
                                        if let Some(url) = &current_url {
                                            ep.load_url(url, resume_pos).await;
                                        }
                                        ext_proc = Some(ep);
                                    }
                                    Err(e) => {
                                        let _ = event_tx.send(PlayerEvent::Error(e.to_string()));
                                    }
                                }
                            }
                            (PlaybackMode::Audio3D, target) if target != PlaybackMode::Audio3D => {
                                render_active.store(true, Ordering::Release);
                                overlay_dirty.store(true, Ordering::Release);
                                if current_has_video {
                                    let _ = mpv.set_property_str("vid", "auto");
                                    frame_dirty.store(true, Ordering::Release);
                                } else if let Some(url) = &current_url {
                                    current_has_video = true;
                                    load_embedded_url(&mpv, url, resume_pos, true, max_height);
                                }
                            }
                            (_, PlaybackMode::Audio3D) => {
                                render_active.store(false, Ordering::Release);
                                overlay_dirty.store(true, Ordering::Release);
                                let _ = mpv.set_property_str("vid", "no");
                                if let Ok(mut g) = latest_frame.lock() {
                                    *g = None;
                                }
                            }
                            (PlaybackMode::WaylandOverlay, PlaybackMode::TerminalVideo)
                            | (PlaybackMode::TerminalVideo, PlaybackMode::WaylandOverlay) => {
                                render_active.store(true, Ordering::Release);
                                overlay_dirty.store(true, Ordering::Release);
                                frame_dirty.store(true, Ordering::Release);
                                if new_mode == PlaybackMode::WaylandOverlay {
                                    if let Ok(mut g) = latest_frame.lock() {
                                        *g = None;
                                    }
                                }
                            }
                            _ => {}
                        }
                    }

                    Some(EngineCmd::SetMaxHeight(new_h)) => {
                        max_height = new_h;
                        let resume_pos = state.time_pos;
                        if let Some(url) = &current_url {
                            if let Some(ep) = &mut ext_proc {
                                ep.set_max_height(max_height).await;
                                ep.load_url(url, resume_pos).await;
                            } else if mode != PlaybackMode::Audio3D {
                                load_embedded_url(&mpv, url, resume_pos, true, max_height);
                            }
                        }
                    }

                    Some(EngineCmd::TogglePause) => {
                        if let Some(ep) = &ext_proc {
                            ep.toggle_pause().await;
                        } else {
                            let _ = mpv.command(&["cycle", "pause"]);
                        }
                    }

                    Some(EngineCmd::SetPause(p)) => {
                        if let Some(ep) = &ext_proc {
                            ep.set_pause(p).await;
                        } else {
                            let _ = mpv.set_property_flag("pause", p);
                        }
                    }

                    Some(EngineCmd::SeekRelative(secs)) => {
                        if let Some(ep) = &ext_proc {
                            ep.seek_relative(secs).await;
                        } else {
                            let s = format!("{secs:.3}");
                            let _ = mpv.command(&["seek", &s, "relative"]);
                        }
                    }

                    Some(EngineCmd::SeekAbsolute(secs)) => {
                        let target = secs.max(0.0);
                        if let Some(ep) = &ext_proc {
                            ep.seek_absolute(target).await;
                        } else {
                            let s = format!("{target:.3}");
                            let _ = mpv.command(&["seek", &s, "absolute"]);
                        }
                    }

                    Some(EngineCmd::SetVolume(vol)) => {
                        state.volume = vol;
                        let _ = event_tx.send(PlayerEvent::StateUpdated(state.clone()));
                        if let Some(ep) = &ext_proc {
                            ep.set_volume(vol).await;
                        } else {
                            let _ = mpv.set_property_double("volume", vol);
                        }
                    }

                    Some(EngineCmd::Stop) => {
                        loading_pending = false;
                        render_active.store(false, Ordering::Release);
                        overlay_dirty.store(true, Ordering::Release);
                        if let Some(ep) = &ext_proc {
                            ep.stop().await;
                        } else {
                            let _ = mpv.command(&["stop"]);
                        }
                    }

                    Some(EngineCmd::Shutdown) | None => {
                        if let Some(mut ep) = ext_proc.take() {
                            ep.shutdown().await;
                        }
                        break;
                    }
                }
            }

            _ = tick.tick() => {
                let mut changed = false;
                while let Some(ev) = mpv.wait_event(0.0) {
                    if mode == PlaybackMode::ExternalMpv {
                        continue;
                    }
                    match ev {
                        MpvRawEvent::FileLoaded => {
                            loading_pending = false;
                            state.is_playing = true;
                            state.is_buffering = false;
                            changed = true;
                        }
                        MpvRawEvent::VideoReconfig => {
                            frame_dirty.store(true, Ordering::Release);
                        }
                        MpvRawEvent::EndFile { reason, error } => {
                            if reason == MPV_END_FILE_REASON_EOF {
                                loading_pending = false;
                                state.is_playing = false;
                                state.is_buffering = false;
                                changed = true;
                                let _ = event_tx.send(PlayerEvent::TrackEndedEof);
                            } else if reason == MPV_END_FILE_REASON_ERROR {
                                let cookie_browser = cookies_browser
                                    .as_deref()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty());
                                if !retried_with_cookies
                                    && let (Some(browser), Some(url)) = (cookie_browser, current_url.as_deref())
                                {
                                    retried_with_cookies = true;
                                    loading_pending = true;
                                    state.is_buffering = true;
                                    changed = true;
                                    let _ = mpv.set_property_str(
                                        "ytdl-raw-options",
                                        &format!("cookies-from-browser={browser}"),
                                    );
                                    let want_vid = matches!(
                                        mode,
                                        PlaybackMode::WaylandOverlay | PlaybackMode::TerminalVideo
                                    ) && current_has_video;
                                    load_embedded_url(
                                        &mpv,
                                        url,
                                        current_start_secs,
                                        want_vid,
                                        max_height,
                                    );
                                } else {
                                    loading_pending = false;
                                    state.is_buffering = false;
                                    changed = true;
                                    let _ = event_tx.send(PlayerEvent::Error(format!(
                                        "mpv playback error ({error})"
                                    )));
                                }
                            }
                        }
                        MpvRawEvent::PropertyChange { name, value, .. } => {
                            if apply_prop_change(&mut state, &mut loading_pending, &name, value) {
                                changed = true;
                            }
                        }
                        MpvRawEvent::Shutdown => break,
                    }
                }

                if let Some(ep) = &mut ext_proc {
                    while let Some(ev) = ep.try_poll_event(&mut state, &mut loading_pending) {
                        match ev {
                            ExtEvent::Changed => changed = true,
                            ExtEvent::Eof => {
                                let _ = event_tx.send(PlayerEvent::TrackEndedEof);
                            }
                            ExtEvent::Err(e) => {
                                let _ = event_tx.send(PlayerEvent::Error(e));
                            }
                        }
                    }
                }

                if state.is_playing && !state.is_paused && last_pos_poll.elapsed() >= Duration::from_millis(80) {
                    last_pos_poll = std::time::Instant::now();
                    if let Some(ep) = &ext_proc {
                        ep.request_time_pos().await;
                    } else if let Some(pos) = mpv.get_property_double("time-pos") {
                        if (state.time_pos - pos).abs() > 0.03 {
                            state.time_pos = pos;
                            changed = true;
                        }
                    }
                }

                if changed {
                    let _ = event_tx.send(PlayerEvent::StateUpdated(state.clone()));
                }
            }
        }
    }

    render_stop.store(true, Ordering::Release);
    let _ = render_thread.join();
    drop(mpv);
}

fn create_embedded_mpv(
    initial_volume: f64,
    _cookies_browser: Option<&str>,
    max_height: u32,
) -> Result<MpvHandle> {
    let mpv = MpvHandle::create()?;
    mpv.set_option_str("vo", "libmpv")?;
    mpv.set_option_str("hwdec", "auto-safe")?;
    mpv.set_option_str("idle", "yes")?;
    mpv.set_option_str("terminal", "no")?;
    mpv.set_option_str("keep-open", "no")?;
    mpv.set_option_str("osd-level", "0")?;
    mpv.set_option_str("msg-level", "all=no")?;
    mpv.set_option_str("sub-visibility", "no")?;
    mpv.set_option_str("sws-fast", "yes")?;
    mpv.set_option_str("background", "color")?;
    mpv.set_option_str("background-color", "#FF0E0F10")?;
    mpv.set_option_str("video-timing-offset", "0")?;
    mpv.set_option_str("cache", "yes")?;
    mpv.set_option_str("demuxer-max-bytes", "64MiB")?;
    mpv.set_option_str("demuxer-max-back-bytes", "32MiB")?;
    mpv.set_option_str("cache-secs", "180")?;
    mpv.set_option_str("network-timeout", "20")?;
    mpv.set_option_str("ytdl", "yes")?;
    mpv.set_option_str(
        "ytdl-format",
        &format!("bestvideo[height<={max_height}]+bestaudio/best[height<={max_height}]/best"),
    )?;
    mpv.set_option_str(
        "volume",
        &format!("{:.0}", initial_volume.clamp(0.0, 100.0)),
    )?;

    mpv.initialize()?;

    let _ = mpv.observe_property(1, "time-pos", MPV_FORMAT_DOUBLE);
    let _ = mpv.observe_property(2, "duration", MPV_FORMAT_DOUBLE);
    let _ = mpv.observe_property(3, "pause", MPV_FORMAT_FLAG);
    let _ = mpv.observe_property(4, "volume", MPV_FORMAT_DOUBLE);
    let _ = mpv.observe_property(5, "idle-active", MPV_FORMAT_FLAG);
    let _ = mpv.observe_property(6, "core-idle", MPV_FORMAT_FLAG);
    let _ = mpv.observe_property(7, "audio-codec-name", MPV_FORMAT_STRING);
    let _ = mpv.observe_property(8, "audio-params/samplerate", MPV_FORMAT_INT64);
    let _ = mpv.observe_property(9, "audio-bitrate", MPV_FORMAT_INT64);
    let _ = mpv.observe_property(10, "video-params/w", MPV_FORMAT_INT64);
    let _ = mpv.observe_property(11, "video-params/h", MPV_FORMAT_INT64);
    let _ = mpv.observe_property(12, "container-fps", MPV_FORMAT_DOUBLE);
    let _ = mpv.observe_property(13, "video-params/aspect", MPV_FORMAT_DOUBLE);

    Ok(mpv)
}

fn load_embedded_url(
    mpv: &MpvHandle,
    url: &str,
    start_secs: f64,
    with_video: bool,
    max_height: u32,
) {
    let fmt = if with_video {
        format!("bestvideo[height<={max_height}]+bestaudio/best[height<={max_height}]/best")
    } else {
        "bestaudio/best".to_string()
    };
    let _ = mpv.set_property_str("ytdl-format", &fmt);
    let _ = mpv.set_property_str("vid", if with_video { "auto" } else { "no" });
    let start_opt = if start_secs > 1.0 {
        format!("start={start_secs:.2}")
    } else {
        "start=0".to_string()
    };
    let _ = mpv.command(&["loadfile", url, "replace", "-1", &start_opt]);
    let _ = mpv.set_property_flag("pause", false);
}

fn apply_prop_change(
    state: &mut PlayerState,
    loading_pending: &mut bool,
    name: &str,
    value: MpvPropValue,
) -> bool {
    match name {
        "time-pos" => {
            if let MpvPropValue::Double(v) = value {
                state.time_pos = v;
                return true;
            }
        }
        "duration" => {
            if let MpvPropValue::Double(v) = value {
                state.duration = v;
                return true;
            }
        }
        "pause" => {
            if let MpvPropValue::Flag(p) = value {
                state.is_paused = p;
                return true;
            }
        }
        "volume" => {
            if let MpvPropValue::Double(v) = value {
                state.volume = v;
                return true;
            }
        }
        "idle-active" => {
            if let MpvPropValue::Flag(idle) = value {
                if idle && !*loading_pending {
                    state.is_playing = false;
                    state.is_buffering = false;
                } else if !idle {
                    *loading_pending = false;
                    state.is_playing = true;
                }
                return true;
            }
        }
        "core-idle" => {
            if let MpvPropValue::Flag(ci) = value {
                state.is_buffering =
                    (*loading_pending) || (ci && !state.is_paused && state.is_playing);
                return true;
            }
        }
        "audio-codec-name" => {
            if let MpvPropValue::String(s) = value {
                state.audio_codec = Some(s);
                return true;
            }
        }
        "audio-params/samplerate" => {
            if let MpvPropValue::Int64(sr) = value {
                state.sample_rate = Some(sr as u32);
                return true;
            }
        }
        "audio-bitrate" => {
            if let MpvPropValue::Int64(br) = value {
                state.bitrate = Some(br as u64);
                return true;
            }
        }
        "video-params/w" => {
            if let MpvPropValue::Int64(w) = value {
                state.video_width = Some(w as u32);
                return true;
            }
        }
        "video-params/h" => {
            if let MpvPropValue::Int64(h) = value {
                state.video_height = Some(h as u32);
                return true;
            }
        }
        "video-params/aspect" => {
            if let MpvPropValue::Double(a) = value {
                if a.is_finite() && a > 0.05 {
                    state.video_aspect = Some(a);
                    return true;
                }
            }
        }
        "container-fps" => {
            if let MpvPropValue::Double(fps) = value {
                state.video_fps = Some(fps);
                return true;
            }
        }
        _ => {}
    }
    false
}

enum ExtEvent {
    Changed,
    Eof,
    Err(String),
}

struct ExternalMpv {
    socket_path: PathBuf,
    child: Child,
    write_half: tokio::net::unix::OwnedWriteHalf,
    ext_ev_rx: mpsc::UnboundedReceiver<Value>,
}

impl ExternalMpv {
    async fn spawn(
        socket_path: &str,
        volume: f64,
        _cookies_browser: Option<&str>,
        max_height: u32,
        win_mode: ExternalWindowMode,
    ) -> Result<Self> {
        let sock = PathBuf::from(socket_path);
        if sock.exists() {
            let _ = std::fs::remove_file(&sock);
        }

        let focus_id = niri::capture_focused_window_id().await;

        let mut cmd = Command::new("mpv");
        cmd.arg("--idle=yes")
            .arg("--force-window=yes")
            .arg("--no-terminal")
            .arg("--no-border")
            .arg("--keepaspect=yes")
            .arg("--vo=gpu-next")
            .arg("--hwdec=auto-safe")
            .arg(format!("--wayland-app-id={}", niri::EXTERNAL_MPV_APP_ID))
            .arg("--cache=yes")
            .arg("--demuxer-max-bytes=64MiB")
            .arg("--ytdl=yes")
            .arg(format!(
                "--ytdl-format=bestvideo[height<={max_height}]+bestaudio/best[height<={max_height}]/best"
            ))
            .arg(format!("--volume={:.0}", volume.clamp(0.0, 100.0)))
            .arg(format!("--input-ipc-server={}", sock.display()));

        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);

        let child = cmd.spawn().context("Failed to spawn external mpv")?;

        let mut stream_opt = None;
        for _ in 0..80 {
            if let Ok(s) = UnixStream::connect(&sock).await {
                stream_opt = Some(s);
                break;
            }
            sleep(Duration::from_millis(50)).await;
        }
        let stream = stream_opt.context("Timed out connecting to external mpv IPC socket")?;
        let (read_half, mut write_half) = stream.into_split();

        let observed = [
            (1, "time-pos"),
            (2, "duration"),
            (3, "pause"),
            (4, "volume"),
            (5, "idle-active"),
            (6, "core-idle"),
            (7, "audio-codec-name"),
            (8, "audio-params/samplerate"),
            (9, "audio-bitrate"),
            (10, "video-params/w"),
            (11, "video-params/h"),
            (12, "container-fps"),
            (13, "video-params/aspect"),
        ];
        for (id, prop) in observed {
            let _ = send_ipc(
                &mut write_half,
                json!({ "command": ["observe_property", id, prop] }),
            )
            .await;
        }

        let (ext_ev_tx, ext_ev_rx) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            let mut reader = BufReader::new(read_half);
            let mut line = String::new();
            while let Ok(n) = reader.read_line(&mut line).await {
                if n == 0 {
                    break;
                }
                if let Ok(v) = serde_json::from_str::<Value>(line.trim()) {
                    let _ = ext_ev_tx.send(v);
                }
                line.clear();
            }
        });

        tokio::spawn(async move {
            niri::position_mpv_window(win_mode, focus_id).await;
        });

        Ok(Self {
            socket_path: sock,
            child,
            write_half,
            ext_ev_rx,
        })
    }

    async fn load_url(&self, url: &str, start_secs: f64) {
        let mut w = &self.write_half;
        let opts = if start_secs > 1.0 {
            format!("start={start_secs:.2}")
        } else {
            "start=0".to_string()
        };
        let _ = send_ipc_ref(
            &mut w,
            json!({ "command": ["loadfile", url, "replace", -1, opts] }),
        )
        .await;
        let _ = send_ipc_ref(&mut w, json!({ "command": ["set_property", "pause", false] })).await;
    }

    async fn set_max_height(&self, max_height: u32) {
        let mut w = &self.write_half;
        let fmt = format!("bestvideo[height<={max_height}]+bestaudio/best[height<={max_height}]/best");
        let _ = send_ipc_ref(&mut w, json!({ "command": ["set_property", "ytdl-format", fmt] })).await;
    }

    async fn toggle_pause(&self) {
        let mut w = &self.write_half;
        let _ = send_ipc_ref(&mut w, json!({ "command": ["cycle", "pause"] })).await;
    }

    async fn set_pause(&self, p: bool) {
        let mut w = &self.write_half;
        let _ = send_ipc_ref(&mut w, json!({ "command": ["set_property", "pause", p] })).await;
    }

    async fn seek_relative(&self, s: f64) {
        let mut w = &self.write_half;
        let _ = send_ipc_ref(&mut w, json!({ "command": ["seek", s, "relative"] })).await;
    }

    async fn seek_absolute(&self, s: f64) {
        let mut w = &self.write_half;
        let _ = send_ipc_ref(&mut w, json!({ "command": ["seek", s, "absolute"] })).await;
    }

    async fn set_volume(&self, v: f64) {
        let mut w = &self.write_half;
        let _ = send_ipc_ref(&mut w, json!({ "command": ["set_property", "volume", v] })).await;
    }

    async fn stop(&self) {
        let mut w = &self.write_half;
        let _ = send_ipc_ref(&mut w, json!({ "command": ["stop"] })).await;
    }

    async fn request_time_pos(&self) {
        let mut w = &self.write_half;
        let _ = send_ipc_ref(
            &mut w,
            json!({ "command": ["get_property", "time-pos"], "request_id": 101 }),
        )
        .await;
    }

    fn try_poll_event(
        &mut self,
        state: &mut PlayerState,
        loading_pending: &mut bool,
    ) -> Option<ExtEvent> {
        let msg = self.ext_ev_rx.try_recv().ok()?;
        if msg.get("request_id").and_then(Value::as_i64) == Some(101) {
            if let Some(pos) = msg.get("data").and_then(Value::as_f64) {
                if (state.time_pos - pos).abs() > 0.03 {
                    state.time_pos = pos;
                    return Some(ExtEvent::Changed);
                }
            }
            return None;
        }
        let event = msg.get("event").and_then(Value::as_str)?;
        match event {
            "file-loaded" => {
                *loading_pending = false;
                state.is_playing = true;
                state.is_buffering = false;
                Some(ExtEvent::Changed)
            }
            "end-file" => {
                let reason = msg.get("reason").and_then(Value::as_str).unwrap_or("");
                if reason == "eof" {
                    *loading_pending = false;
                    state.is_playing = false;
                    state.is_buffering = false;
                    Some(ExtEvent::Eof)
                } else if reason == "error" {
                    *loading_pending = false;
                    state.is_buffering = false;
                    Some(ExtEvent::Err("external mpv playback error".to_string()))
                } else {
                    None
                }
            }
            "property-change" => {
                let name = msg.get("name").and_then(Value::as_str).unwrap_or("");
                let data = msg.get("data")?;
                let val = if let Some(v) = data.as_f64() {
                    MpvPropValue::Double(v)
                } else if let Some(v) = data.as_i64() {
                    MpvPropValue::Int64(v)
                } else if let Some(v) = data.as_bool() {
                    MpvPropValue::Flag(v)
                } else if let Some(v) = data.as_str() {
                    MpvPropValue::String(v.to_string())
                } else {
                    MpvPropValue::None
                };
                if apply_prop_change(state, loading_pending, name, val) {
                    Some(ExtEvent::Changed)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    async fn shutdown(&mut self) {
        let _ = send_ipc(&mut self.write_half, json!({ "command": ["quit"] })).await;
        sleep(Duration::from_millis(60)).await;
        let _ = self.child.kill().await;
        let _ = self.child.wait().await;
        let _ = std::fs::remove_file(&self.socket_path);
    }
}

async fn send_ipc(writer: &mut tokio::net::unix::OwnedWriteHalf, payload: Value) -> Result<()> {
    let mut bytes = serde_json::to_vec(&payload)?;
    bytes.push(b'\n');
    writer.write_all(&bytes).await?;
    Ok(())
}

async fn send_ipc_ref(
    writer: &mut &tokio::net::unix::OwnedWriteHalf,
    payload: Value,
) -> Result<()> {
    let mut bytes = serde_json::to_vec(&payload)?;
    bytes.push(b'\n');
    writer.try_write(&bytes).ok();
    Ok(())
}

static _REQ_SEQ: AtomicU64 = AtomicU64::new(1);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_mpv_options_are_all_valid_for_libmpv() {
        let mpv = create_embedded_mpv(75.0, None, 1080).expect("create_embedded_mpv should succeed");
        drop(mpv);
    }
}
