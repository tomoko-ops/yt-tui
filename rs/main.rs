use std::ffi::c_int;
use std::fs::OpenOptions;
use std::io::{self, IsTerminal, Write};
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::Duration;

use anyhow::Result;
use crossterm::event::{
    DisableMouseCapture, EnableMouseCapture, Event, EventStream, KeyEventKind,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use futures::StreamExt;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui_image::picker::{Picker, ProtocolType};

use crate::app::App;
use crate::config::Config;
use crate::i18n::Language;
use crate::models::{AppMode, PlaybackMode};
use crate::player::libmpv_ffi::ensure_lc_numeric_c;

#[tokio::main]
async fn main() -> Result<()> {
    // Must be called before libmpv initialization on non-C locales (e.g. uk_UA.UTF-8 / ru_RU.UTF-8)
    ensure_lc_numeric_c();

    let mut force_refresh = false;
    let mut cli_ytm = false;
    let mut cli_playback: Option<PlaybackMode> = None;
    let mut cli_lang: Option<Language> = None;
    let mut cli_target: Option<String> = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print_help();
                return Ok(());
            }
            "-v" | "--version" => {
                println!("yt-tui {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "-r" | "--refresh" => force_refresh = true,
            "--ytm" | "--music" => cli_ytm = true,
            "--audio" => cli_playback = Some(PlaybackMode::Audio3D),
            "--video" | "--sextant" => cli_playback = Some(PlaybackMode::TerminalVideo),
            "--overlay" | "--fullhd" => cli_playback = Some(PlaybackMode::WaylandOverlay),
            "--ext" => cli_playback = Some(PlaybackMode::ExternalMpv),
            "--lang" => {
                if let Some(code) = args.next() {
                    cli_lang = Language::from_code(&code);
                }
            }
            "-u" | "--url" => {
                cli_target = args.next();
            }
            other if !other.starts_with('-') && cli_target.is_none() => {
                cli_target = Some(other.to_string());
            }
            _ => {}
        }
    }

    let mut cfg = Config::load_or_create()?;
    if cli_ytm {
        cfg.app_mode = AppMode::YouTubeMusic;
    }
    if let Some(pm) = cli_playback {
        cfg.playback_mode = pm;
    }
    if let Some(lang) = cli_lang {
        cfg.language = lang;
    }

    // Query terminal font dimensions before raw mode, then force Halfblocks for Alacritty 0.17
    let mut picker = if io::stdout().is_terminal() {
        Picker::from_query_stdio().unwrap_or_else(|_| Picker::halfblocks())
    } else {
        Picker::halfblocks()
    };
    picker.set_protocol_type(ProtocolType::Halfblocks);

    let orig_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_stderr();
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), DisableMouseCapture, LeaveAlternateScreen);
        let _ = io::stdout().write_all(b"\x1b[?2026l");
        orig_hook(info);
    }));

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let _stderr_guard = StderrSilencer::activate();
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;

    let mut app = App::new(cfg, picker, force_refresh, cli_target).await?;
    let run_res = run_event_loop(&mut terminal, &mut app).await;

    app.shutdown();
    drop(_stderr_guard);
    let _ = disable_raw_mode();
    let _ = execute!(
        terminal.backend_mut(),
        DisableMouseCapture,
        LeaveAlternateScreen
    );
    let _ = terminal.show_cursor();

    run_res
}

async fn run_event_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
) -> Result<()> {
    let mut events = EventStream::new();
    // 60 FPS tick (16ms) for tear-free Sextant video, 3D cover rotation & PipeWire visualizer
    let mut tick_interval = tokio::time::interval(Duration::from_millis(16));
    tick_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    while !app.should_quit {
        app.drain_events();

        // Wrap frame output in DEC Mode 2026 Synchronized Output for zero flicker in Alacritty 0.17
        let _ = terminal.backend_mut().write_all(b"\x1b[?2026h");
        terminal.draw(|frame| ui::render(frame, app))?;
        let _ = terminal.backend_mut().write_all(b"\x1b[?2026l");
        let _ = terminal.backend_mut().flush();

        tokio::select! {
            _ = tick_interval.tick() => {
                app.on_tick();
            }
            maybe_ev = events.next() => {
                if let Some(Ok(ev)) = maybe_ev {
                    match ev {
                        Event::Key(key) if key.kind == KeyEventKind::Press => {
                            app.handle_key(key);
                        }
                        Event::Mouse(mouse) => {
                            app.handle_mouse(mouse);
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    Ok(())
}

mod app;
mod cache;
mod config;
mod i18n;
mod models;
mod player;
mod render;
mod ui;
mod youtube;

static SAVED_STDERR_FD: AtomicI32 = AtomicI32::new(-1);

unsafe extern "C" {
    fn dup(fd: c_int) -> c_int;
    fn dup2(oldfd: c_int, newfd: c_int) -> c_int;
    fn close(fd: c_int) -> c_int;
}

fn restore_stderr() {
    let saved = SAVED_STDERR_FD.swap(-1, Ordering::AcqRel);
    if saved >= 0 {
        unsafe {
            dup2(saved, 2);
            close(saved);
        }
    }
}

struct StderrSilencer;

impl StderrSilencer {
    fn activate() -> Self {
        if SAVED_STDERR_FD.load(Ordering::Acquire) < 0 {
            if let Ok(null_file) = OpenOptions::new().write(true).open("/dev/null") {
                let saved = unsafe { dup(2) };
                if saved >= 0 {
                    SAVED_STDERR_FD.store(saved, Ordering::Release);
                    unsafe {
                        dup2(null_file.as_raw_fd(), 2);
                    }
                }
            }
        }
        Self
    }
}

impl Drop for StderrSilencer {
    fn drop(&mut self) {
        restore_stderr();
    }
}

fn print_help() {
    println!(
        "yt-tui {} — 60 FPS terminal YouTube & YouTube Music player for Alacritty\n\
         \n\
         Usage:\n\
         \tyt-tui [OPTIONS] [URL_OR_QUERY]\n\
         \n\
         Options:\n\
         \t--ytm, --music       Start in YouTube Music mode\n\
         \t--video, --sextant   Start in 60 FPS homogeneous TUI video mode (default)\n\
         \t--overlay, --fullhd  Start in dedicated native Wayland FullHD GPU window\n\
         \t--audio              Start in Audio + 3D cover mode\n\
         \t--ext                Start in external hardware-accelerated mpv window mode\n\
         \t--lang <uk|ru|en>    Override UI language\n\
         \t-u, --url <TARGET>   Play YouTube URL or search immediately\n\
         \t-r, --refresh        Force refresh cached feeds & playlists\n\
         \t-v, --version        Show version\n\
         \t-h, --help           Show this help\n\
         \n\
         Config: ~/.config/yt-tui/config.toml\n\
         Cache:  ~/.cache/yt-tui/",
        env!("CARGO_PKG_VERSION")
    );
}
