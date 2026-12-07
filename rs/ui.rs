use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, BorderType, Borders, Clear, List, ListItem, Paragraph, Widget, Wrap,
};
use ratatui_image::{Resize, StatefulImage};

use crate::app::{App, InputMode, SettingsField};
use crate::i18n::tr;
use crate::models::{
    Axis3D, DetailTab, DownloadFormat, LayoutMode, MainTab, MiniCover, PlaybackMode,
    QualityMode, RepeatMode, VizStyle, format_time,
};
use crate::player::wayland_overlay::{OverlayWindowConfig, WindowPresentation};
use crate::render::render3d::render_3d_cover;
use crate::render::theme::sponsor_color;
use crate::render::video_tui::{RenderedVideoFrame, blit_video_frame};

pub fn render(f: &mut Frame<'_>, app: &mut App) {
    let area = f.area();
    if area.width < 24 || area.height < 12 {
        hide_overlay(app);
        return;
    }

    app.hitboxes = Default::default();

    if app.fullscreen_video
        && matches!(
            app.playback_mode,
            PlaybackMode::WaylandOverlay | PlaybackMode::TerminalVideo
        )
    {
        render_fullscreen_video(f, app, area);
        match app.input_mode {
            InputMode::Help => {
                hide_overlay(app);
                render_help_modal(f, app, area);
            }
            InputMode::Settings => {
                hide_overlay(app);
                render_settings_modal(f, app, area);
            }
            InputMode::DownloadModal => {
                hide_overlay(app);
                render_download_modal(f, app, area);
            }
            _ => {}
        }
        return;
    }

    let outer = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(10),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(area);

    match app.layout_mode {
        LayoutMode::Reference => render_reference_layout(f, app, outer[0]),
        LayoutMode::Classic => render_classic_layout(f, app, outer[0]),
    }

    render_horizontal_divider(f, app, outer[1]);
    render_footer(f, app, outer[2]);

    // Live search suggestions dropdown
    if app.input_mode == InputMode::SearchQuery && !app.suggestions.is_empty() {
        render_suggestions_popup(f, app, outer[0]);
    }

    match app.input_mode {
        InputMode::DownloadModal => {
            hide_overlay(app);
            render_download_modal(f, app, area);
        }
        InputMode::Settings => {
            hide_overlay(app);
            render_settings_modal(f, app, area);
        }
        InputMode::Help => {
            hide_overlay(app);
            render_help_modal(f, app, area);
        }
        _ => {}
    }
}

fn hide_overlay(app: &App) {
    if let Some(eng) = &app.player_engine {
        eng.set_window_config(OverlayWindowConfig::default());
    }
}

fn render_fullscreen_video(f: &mut Frame<'_>, app: &mut App, area: Rect) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(6),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(area);

    render_media_viewport(f, app, rows[0], false);

    // Live subtitle overlay near bottom of fullscreen video
    if let Some(sub) = current_subtitle_text(app) {
        let max_w = rows[0].width.saturating_sub(8) as usize;
        let line = Line::from(Span::styled(
            format!(" {} ", truncate_str(&sub, max_w)),
            Style::default()
                .fg(app.palette.text_bright)
                .bg(Color::Rgb(16, 16, 18))
                .add_modifier(Modifier::BOLD),
        ));
        let sub_rect = Rect::new(
            rows[0].x,
            rows[0].y + rows[0].height.saturating_sub(2),
            rows[0].width,
            1,
        );
        f.render_widget(Paragraph::new(line).alignment(Alignment::Center), sub_rect);
    }

    render_progress_bar(f, app, rows[1]);

    let s = tr(app.language);
    let title = app
        .current_item
        .as_ref()
        .map(|i| format!("{} — {}", i.channel, i.title))
        .unwrap_or_default();
    let badge = app.player.format_badge(app.playback_mode, app.language);
    let bar = Line::from(vec![
        Span::styled(" 60fps ", Style::default().fg(app.palette.accent).add_modifier(Modifier::BOLD)),
        Span::styled(truncate_str(&title, (rows[2].width as usize).saturating_sub(48)), Style::default().fg(app.palette.text_bright)),
        Span::raw("  "),
        Span::styled(badge, Style::default().fg(app.palette.accent_soft)),
        Span::raw("  ·  "),
        Span::styled(s.fullscreen_hint, Style::default().fg(app.palette.text_dim)),
    ]);
    f.render_widget(
        Paragraph::new(bar).style(Style::default().bg(Color::Reset)),
        rows[2],
    );
}

fn render_reference_layout(f: &mut Frame<'_>, app: &mut App, area: Rect) {
    let left_pct = if area.width >= 115 { 42 } else { 45 };
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(left_pct),
            Constraint::Length(1),
            Constraint::Min(30),
        ])
        .split(area);

    render_left_player_deck(f, app, cols[0], true);
    render_vertical_divider(f, app, cols[1]);
    render_right_pane(f, app, cols[2]);
}

fn render_classic_layout(f: &mut Frame<'_>, app: &mut App, area: Rect) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),
            Constraint::Min(8),
            Constraint::Length(1),
            Constraint::Length(3),
        ])
        .split(area);

    render_top_tabs_row(f, app, Rect::new(rows[0].x, rows[0].y, rows[0].width, 1));
    if rows[0].height >= 2 {
        render_horizontal_divider(f, app, Rect::new(rows[0].x, rows[0].y + 1, rows[0].width, 1));
    }

    let split = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(62),
            Constraint::Length(1),
            Constraint::Percentage(38),
        ])
        .split(rows[1]);

    render_right_pane(f, app, split[0]);
    render_vertical_divider(f, app, split[1]);
    render_right_cover_info(f, app, split[2]);

    render_horizontal_divider(f, app, rows[2]);
    render_bottom_player_bar(f, app, rows[3]);
}

fn render_left_player_deck(f: &mut Frame<'_>, app: &mut App, area: Rect, show_tabs: bool) {
    let viz_height = if app.viz_style == VizStyle::Off || area.height < 24 {
        0
    } else if area.height >= 32 {
        4
    } else {
        3
    };

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(if show_tabs { 1 } else { 0 }), // 0: tabs
            Constraint::Length(1),                             // 1: mode + visual hints
            Constraint::Min(7),                                // 2: 60fps video or 3D cover
            Constraint::Length(viz_height),                    // 3: visualizer
            Constraint::Length(1),                             // 4: preview/subtitle line
            Constraint::Length(2),                             // 5: title + codec
            Constraint::Length(2),                             // 6: transport
            Constraint::Length(1),                             // 7: shuffle/repeat/SB/volume
            Constraint::Length(2),                             // 8: SponsorBlock progress bar
        ])
        .split(area);

    if show_tabs {
        render_top_tabs_row(f, app, rows[0]);
    }
    render_art_controls_hint(f, app, rows[1]);
    render_media_viewport(f, app, rows[2], true);

    if viz_height > 0 {
        render_visualizer(f, app, rows[3]);
    }

    let s = tr(app.language);
    if let Some(prev) = app.previewing_item() {
        let max_c = rows[4].width.saturating_sub(12) as usize;
        let line = Line::from(vec![
            Span::styled(format!("{} ", s.preview_prefix), Style::default().fg(app.palette.text_dim)),
            Span::styled(truncate_str(&prev.title, max_c), Style::default().fg(app.palette.accent_soft)),
        ]);
        f.render_widget(
            Paragraph::new(line).alignment(Alignment::Center).style(Style::default().bg(Color::Reset)),
            rows[4],
        );
    } else if let Some(sub) = current_subtitle_text(app) {
        let max_c = rows[4].width.saturating_sub(4) as usize;
        let line = Line::from(Span::styled(
            truncate_str(&sub, max_c),
            Style::default().fg(app.palette.accent_soft),
        ));
        f.render_widget(
            Paragraph::new(line).alignment(Alignment::Center).style(Style::default().bg(Color::Reset)),
            rows[4],
        );
    }

    render_track_meta(f, app, rows[5]);
    render_transport_controls(f, app, rows[6]);
    render_modes_and_volume(f, app, rows[7]);
    render_progress_bar(f, app, rows[8]);
}

fn render_right_cover_info(f: &mut Frame<'_>, app: &mut App, area: Rect) {
    let viz_height = if app.viz_style == VizStyle::Off || area.height < 20 {
        0
    } else {
        4
    };
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(7),
            Constraint::Length(viz_height),
            Constraint::Length(1),
            Constraint::Length(3),
        ])
        .split(area);

    render_art_controls_hint(f, app, rows[0]);
    render_media_viewport(f, app, rows[1], true);
    if viz_height > 0 {
        render_visualizer(f, app, rows[2]);
    }
    render_track_meta(f, app, rows[4]);
}

fn render_bottom_player_bar(f: &mut Frame<'_>, app: &mut App, area: Rect) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(2)])
        .split(area);

    let top_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
        .split(rows[0]);

    render_transport_controls(f, app, top_cols[0]);
    render_modes_and_volume(f, app, top_cols[1]);
    render_progress_bar(f, app, rows[1]);
}

fn render_top_tabs_row(f: &mut Frame<'_>, app: &mut App, area: Rect) {
    if area.height == 0 {
        return;
    }
    let tabs = [
        (MainTab::Feed, "1 "),
        (MainTab::Likes, "2 "),
        (MainTab::WatchLater, "3 "),
        (MainTab::Playlists, "4 "),
        (MainTab::Search, "5 "),
        (MainTab::History, "6 "),
    ];

    let mut spans = vec![Span::raw(" ")];
    let mut cursor_x = area.x + 1;
    let compact = area.width < 58;

    for (idx, (tab, num)) in tabs.into_iter().enumerate() {
        let label = tab.label(app.language);
        let short_label = if compact {
            truncate_str(label, 5)
        } else {
            label.to_string()
        };
        let active = app.active_tab == tab;
        let width = (num.chars().count() + short_label.chars().count()) as u16;
        app.hitboxes.tabs[idx] = Rect::new(cursor_x, area.y, width, 1);

        if active {
            spans.push(Span::styled(
                num,
                Style::default()
                    .fg(app.palette.accent)
                    .add_modifier(Modifier::BOLD),
            ));
            spans.push(Span::styled(
                short_label,
                Style::default()
                    .fg(app.palette.text_bright)
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
            ));
        } else {
            spans.push(Span::styled(num, Style::default().fg(app.palette.text_dim)));
            spans.push(Span::styled(short_label, Style::default().fg(app.palette.text_dim)));
        }
        spans.push(Span::raw(" "));
        cursor_x = cursor_x.saturating_add(width + 1);
    }

    f.render_widget(
        Paragraph::new(Line::from(spans)).style(Style::default().bg(Color::Reset)),
        area,
    );
}

fn render_art_controls_hint(f: &mut Frame<'_>, app: &App, area: Rect) {
    let line = Line::from(vec![
        Span::styled("m:", Style::default().fg(app.palette.text_dim)),
        Span::styled(
            app.app_mode.label(app.language),
            Style::default().fg(app.palette.accent).add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled("V:", Style::default().fg(app.palette.text_dim)),
        Span::styled(
            app.playback_mode.label(app.language),
            Style::default().fg(app.palette.accent_soft),
        ),
        Span::raw(" "),
        Span::styled("g:", Style::default().fg(app.palette.text_dim)),
        Span::styled(app.quality_mode.label(), Style::default().fg(app.palette.accent_soft)),
        Span::raw(" "),
        Span::styled("t:", Style::default().fg(app.palette.text_dim)),
        Span::styled(app.theme_preset.label(app.language), Style::default().fg(app.palette.accent_soft)),
        Span::raw(" "),
        Span::styled("v:", Style::default().fg(app.palette.text_dim)),
        Span::styled(app.axis_3d.label(app.language), Style::default().fg(app.palette.text_dim)),
    ]);

    f.render_widget(
        Paragraph::new(line)
            .alignment(Alignment::Center)
            .style(Style::default().bg(Color::Reset)),
        area,
    );
}

fn render_media_viewport(f: &mut Frame<'_>, app: &mut App, area: Rect, pad: bool) {
    if area.width < 6 || area.height < 4 {
        return;
    }
    let pad_x = if pad && area.width > 14 { 1 } else { 0 };
    let inner = Rect::new(
        area.x + pad_x,
        area.y,
        area.width.saturating_sub(pad_x * 2),
        area.height,
    );

    let fs = app.picker.font_size();
    let font_size = (fs.width, fs.height);

    // Function 2: Dedicated native Wayland FullHD 1080p/4K GPU window (`W` Fullscreen / `P` Floating PiP)
    if app.playback_mode == PlaybackMode::WaylandOverlay {
        let should_show = app.player.is_playing && !app.current_item.as_ref().is_some_and(|i| i.is_music);
        if should_show {
            let title = app
                .current_item
                .as_ref()
                .map(|i| format!("yt-tui — {} — {}", i.channel, i.title))
                .unwrap_or_else(|| "yt-tui".to_string());
            let aspect = app.player.effective_video_aspect().unwrap_or(16.0 / 9.0);
            let (initial_width, initial_height) = match app.window_presentation {
                WindowPresentation::Floating => {
                    let w = 720u32;
                    let h = ((w as f32) / aspect).round().clamp(240.0, 720.0) as u32;
                    (w, h)
                }
                WindowPresentation::Fullscreen => {
                    let w = 1280u32;
                    let h = ((w as f32) / aspect).round().clamp(360.0, 1440.0) as u32;
                    (w, h)
                }
            };
            if let Some(eng) = &app.player_engine {
                eng.set_window_config(OverlayWindowConfig {
                    visible: true,
                    title,
                    initial_width,
                    initial_height,
                    presentation: app.window_presentation,
                });
            }
        } else {
            hide_overlay(app);
        }
        // Keep Alacritty homogeneous: render cover art inside the TUI while FullHD window plays!
    } else {
        hide_overlay(app);
    }

    // In TerminalVideo mode: update libmpv target dimensions & blit 60 FPS Sextant video frame
    if app.playback_mode == PlaybackMode::TerminalVideo && !app.preview_selected_cover {
        if let Some(eng) = &app.player_engine {
            eng.set_video_viewport(inner.width, inner.height, app.quality_mode, font_size);
            if app.player.is_playing && !app.current_item.as_ref().is_some_and(|i| i.is_music) {
                if let Some(vframe) = eng.take_latest_frame() {
                    struct VideoWidget {
                        frame: RenderedVideoFrame,
                    }
                    impl Widget for VideoWidget {
                        fn render(self, area: Rect, buf: &mut Buffer) {
                            blit_video_frame(&self.frame, area, buf);
                        }
                    }
                    f.render_widget(VideoWidget { frame: vframe }, inner);
                    return;
                }
            }
        }
    }

    // Flat 2D ratatui-image Halfblocks fallback
    if matches!(app.quality_mode, QualityMode::RatatuiImage) && app.active_ratatui_cover.is_some() {
        let side_h = inner.height;
        let side_w = (side_h * 2).min(inner.width);
        let final_h = (side_w / 2).max(1).min(inner.height);
        let final_w = (final_h * 2).min(inner.width);
        let sq = Rect::new(
            inner.x + (inner.width.saturating_sub(final_w)) / 2,
            inner.y + (inner.height.saturating_sub(final_h)) / 2,
            final_w,
            final_h,
        );
        if let Some(proto) = &mut app.active_ratatui_cover {
            let widget = StatefulImage::new().resize(Resize::Fit(None));
            f.render_stateful_widget(widget, sq, proto);
        }
        return;
    }

    // 60 FPS 3D cover (1:1 vinyl or 16:9 YouTube card)
    let angles = app.cover_anim.angles(app.axis_3d);
    let quality = if app.axis_3d == Axis3D::Static && app.quality_mode == QualityMode::RatatuiImage
    {
        QualityMode::UltraSextant3D
    } else {
        app.quality_mode
    };
    let tex = app.displayed_cover_texture().clone();

    struct Cover3DWidget {
        tex: crate::render::render3d::CoverTexture,
        angles: (f32, f32, f32),
        quality: QualityMode,
        font_size: (u16, u16),
    }

    impl Widget for Cover3DWidget {
        fn render(self, area: Rect, buf: &mut Buffer) {
            render_3d_cover(&self.tex, area, buf, self.angles, self.quality, self.font_size);
        }
    }

    f.render_widget(
        Cover3DWidget {
            tex,
            angles,
            quality,
            font_size,
        },
        inner,
    );
}

fn render_visualizer(f: &mut Frame<'_>, app: &App, area: Rect) {
    if area.width < 10 || area.height < 2 || app.viz_style == VizStyle::Off {
        return;
    }

    let viz_w = ((area.width as f32 * 0.80) as u16).clamp(12, area.width.saturating_sub(4));
    let start_x = area.x + (area.width.saturating_sub(viz_w)) / 2;
    let viz_area = Rect::new(start_x, area.y, viz_w, area.height);

    struct VizWidget {
        bars: [f32; crate::player::audio_viz::NUM_BARS],
        style: VizStyle,
        palette: crate::render::theme::ThemePalette,
    }

    impl Widget for VizWidget {
        fn render(self, area: Rect, buf: &mut Buffer) {
            const BLOCKS: [&str; 9] = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];
            let w = area.width as usize;
            let h = area.height as usize;
            let n = self.bars.len();

            for col in 0..w {
                let pos = (col as f32 / (w.max(1) as f32)) * ((n - 1) as f32);
                let i0 = pos.floor() as usize;
                let i1 = (i0 + 1).min(n - 1);
                let frac = pos - i0 as f32;
                let val = (self.bars[i0] * (1.0 - frac) + self.bars[i1] * frac).clamp(0.0, 1.0);
                let x = area.x + col as u16;
                let horiz = col as f32 / w.max(1) as f32;

                match self.style {
                    VizStyle::Bars => {
                        let total_eights = (val * (h as f32 * 8.0)).round() as usize;
                        for row_from_bottom in 0..h {
                            let y = area.y + (h - 1 - row_from_bottom) as u16;
                            let cell_fill = total_eights.saturating_sub(row_from_bottom * 8).min(8);
                            let sym = BLOCKS[cell_fill];
                            let grad_t = (row_from_bottom as f32 + 0.5) / h.max(1) as f32;
                            let color = self.palette.lerp_viz_color(grad_t, horiz);
                            buf[(x, y)].set_symbol(sym).set_fg(color).set_bg(Color::Reset);
                        }
                    }
                    VizStyle::Mirror => {
                        let mid = h as f32 * 0.5;
                        let half_len = val * mid;
                        for r in 0..h {
                            let y = area.y + r as u16;
                            let dist = ((r as f32 + 0.5) - mid).abs();
                            let color = self
                                .palette
                                .lerp_viz_color(1.0 - (dist / mid.max(0.5)).clamp(0.0, 1.0), horiz);
                            if dist <= half_len {
                                let sym = if (half_len - dist) < 0.45 { "▄" } else { "█" };
                                buf[(x, y)].set_symbol(sym).set_fg(color).set_bg(Color::Reset);
                            } else {
                                buf[(x, y)].set_symbol(" ").set_fg(Color::Reset).set_bg(Color::Reset);
                            }
                        }
                    }
                    VizStyle::Wave => {
                        let target_sub =
                            ((1.0 - val) * ((h * 2).saturating_sub(1)) as f32).round() as usize;
                        let target_row = (target_sub / 2).min(h - 1);
                        let is_upper = target_sub % 2 == 0;
                        let color = self.palette.lerp_viz_color(val, horiz);
                        for r in 0..h {
                            let y = area.y + r as u16;
                            if r == target_row {
                                buf[(x, y)]
                                    .set_symbol(if is_upper { "▀" } else { "▄" })
                                    .set_fg(color)
                                    .set_bg(Color::Reset);
                            } else if r > target_row {
                                let fade_t = (h - r) as f32 / h.max(1) as f32;
                                buf[(x, y)]
                                    .set_symbol("░")
                                    .set_fg(self.palette.lerp_viz_color(fade_t * 0.45, 0.2))
                                    .set_bg(Color::Reset);
                            } else {
                                buf[(x, y)].set_symbol(" ").set_fg(Color::Reset).set_bg(Color::Reset);
                            }
                        }
                    }
                    VizStyle::Off => {}
                }
            }
        }
    }

    f.render_widget(
        VizWidget {
            bars: app.viz_bars,
            style: app.viz_style,
            palette: app.palette,
        },
        viz_area,
    );
}

fn render_track_meta(f: &mut Frame<'_>, app: &App, area: Rect) {
    let s = tr(app.language);
    let max_chars = area.width.saturating_sub(4) as usize;
    let (channel, title, badge) = if let Some(t) = app.displayed_item() {
        let badge = if app.current_item.as_ref().is_some_and(|c| c.id == t.id) {
            let base = app.player.format_badge(app.playback_mode, app.language);
            if app.playing_from_cache {
                format!("{base} · {}", s.status_cache)
            } else {
                base
            }
        } else if app.is_item_audio_cached(&t.id) {
            s.status_cache.to_string()
        } else if t.is_music {
            "YT Music".to_string()
        } else {
            "YouTube".to_string()
        };
        (
            truncate_str(&t.channel, max_chars),
            truncate_str(&t.title, max_chars.saturating_sub(badge.len() + 2).max(10)),
            badge,
        )
    } else {
        (
            "yt-tui 60fps".to_string(),
            s.select_item_hint.to_string(),
            "Alacritty".to_string(),
        )
    };

    let lines = vec![
        Line::from(Span::styled(channel, Style::default().fg(app.palette.text_dim))),
        Line::from(vec![
            Span::styled(
                title,
                Style::default()
                    .fg(app.palette.text_bright)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("  "),
            Span::styled(badge, Style::default().fg(app.palette.text_dim)),
        ]),
    ];

    f.render_widget(
        Paragraph::new(lines)
            .alignment(Alignment::Center)
            .style(Style::default().bg(Color::Reset)),
        area,
    );
}

fn render_transport_controls(f: &mut Frame<'_>, app: &mut App, area: Rect) {
    if area.height == 0 || area.width < 18 {
        return;
    }
    let play_glyph = if app.player.is_buffering {
        "◌"
    } else if app.player.is_playing && !app.player.is_paused {
        "⏸"
    } else {
        "▶"
    };

    let y = area.y + area.height.saturating_sub(1);
    let total_w: u16 = 25;
    let start_x = area.x + area.width.saturating_sub(total_w) / 2;

    app.hitboxes.btn_seek_back = Rect::new(start_x, y, 4, 1);
    app.hitboxes.btn_prev = Rect::new(start_x + 5, y, 4, 1);
    app.hitboxes.btn_play = Rect::new(start_x + 10, y, 5, 1);
    app.hitboxes.btn_next = Rect::new(start_x + 16, y, 4, 1);
    app.hitboxes.btn_seek_fwd = Rect::new(start_x + 21, y, 4, 1);

    let line = Line::from(vec![
        Span::styled("-5", Style::default().fg(app.palette.text_dim)),
        Span::raw("    "),
        Span::styled("⏮", Style::default().fg(app.palette.text_main)),
        Span::raw("    "),
        Span::styled(
            play_glyph,
            Style::default()
                .fg(app.palette.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("    "),
        Span::styled("⏭", Style::default().fg(app.palette.text_main)),
        Span::raw("    "),
        Span::styled("+5", Style::default().fg(app.palette.text_dim)),
    ]);

    f.render_widget(
        Paragraph::new(line)
            .alignment(Alignment::Center)
            .style(Style::default().bg(Color::Reset)),
        Rect::new(area.x, y, area.width, 1),
    );
}

fn render_modes_and_volume(f: &mut Frame<'_>, app: &App, area: Rect) {
    if area.height == 0 {
        return;
    }
    let s = tr(app.language);
    let shuffle_style = if app.shuffle {
        Style::default().fg(app.palette.accent).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(app.palette.text_dim)
    };
    let (repeat_sym, repeat_style) = match app.repeat {
        RepeatMode::Off => ("↻", Style::default().fg(app.palette.text_dim)),
        RepeatMode::All => (
            "↻",
            Style::default().fg(app.palette.accent).add_modifier(Modifier::BOLD),
        ),
        RepeatMode::One => (
            "↻1",
            Style::default().fg(app.palette.accent).add_modifier(Modifier::BOLD),
        ),
    };
    let sb_style = if app.config.sponsorblock_auto_skip {
        Style::default().fg(app.palette.cached).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(app.palette.text_dim)
    };
    let vol = app.player.volume.round() as u32;
    let vol_icon = if vol == 0 {
        "🔇"
    } else if vol < 40 {
        "🔉"
    } else {
        "🔊"
    };

    let line = Line::from(vec![
        Span::styled("⇄", shuffle_style),
        Span::raw("  "),
        Span::styled(repeat_sym, repeat_style),
        Span::raw("  "),
        Span::styled(
            format!(
                "{}:{}",
                s.sb_label,
                if app.config.sponsorblock_auto_skip { s.sb_on } else { s.sb_off }
            ),
            sb_style,
        ),
        Span::raw("  "),
        Span::styled(format!("{vol_icon} {vol}%"), Style::default().fg(app.palette.text_main)),
    ]);

    f.render_widget(
        Paragraph::new(line)
            .alignment(Alignment::Center)
            .style(Style::default().bg(Color::Reset)),
        area,
    );
}

/// Progress bar with live SponsorBlock color-coded segment markers!
fn render_progress_bar(f: &mut Frame<'_>, app: &mut App, area: Rect) {
    if area.height == 0 || area.width < 16 {
        return;
    }

    let y = area.y + area.height.saturating_sub(1);
    let dur = if app.player.duration > 0.0 {
        app.player.duration
    } else {
        app.displayed_item().and_then(|t| t.duration).unwrap_or(0.0)
    };
    let pos = app.player.time_pos.clamp(0.0, dur.max(0.0));
    let ratio = if dur > 0.0 {
        (pos / dur).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let left_txt = format_time(pos);
    let right_txt = format_time(dur);
    let side_pad = 1usize;
    let bar_w = (area.width as usize)
        .saturating_sub(left_txt.len() + right_txt.len() + side_pad * 2 + 4)
        .max(6);

    let bar_x = area.x + (side_pad + left_txt.len() + 2) as u16;
    app.hitboxes.progress_bar = Rect::new(bar_x, y, bar_w as u16, 1);

    let thumb_idx = ((ratio * (bar_w.saturating_sub(1)) as f64).round() as usize).min(bar_w - 1);

    let mut spans = vec![
        Span::raw(" "),
        Span::styled(left_txt, Style::default().fg(app.palette.text_dim)),
        Span::raw("  "),
    ];

    for i in 0..bar_w {
        let cell_t = (i as f64 + 0.5) / bar_w as f64 * dur;
        let sb_seg = if dur > 0.0 && app.config.sponsorblock_enabled {
            app.sponsor_segments
                .iter()
                .find(|s| cell_t >= s.start_secs && cell_t <= s.end_secs)
        } else {
            None
        };

        if i == thumb_idx {
            spans.push(Span::styled(
                "●",
                Style::default()
                    .fg(app.palette.accent_soft)
                    .add_modifier(Modifier::BOLD),
            ));
        } else if let Some(seg) = sb_seg {
            spans.push(Span::styled(
                "━",
                Style::default().fg(sponsor_color(seg.category)),
            ));
        } else if i < thumb_idx {
            spans.push(Span::styled("━", Style::default().fg(app.palette.accent)));
        } else {
            spans.push(Span::styled("─", Style::default().fg(app.palette.divider)));
        }
    }

    spans.push(Span::raw("  "));
    spans.push(Span::styled(right_txt, Style::default().fg(app.palette.text_dim)));

    f.render_widget(
        Paragraph::new(Line::from(spans)).style(Style::default().bg(Color::Reset)),
        Rect::new(area.x, y, area.width, 1),
    );
}

fn render_right_pane(f: &mut Frame<'_>, app: &mut App, area: Rect) {
    let show_err_banner = app.last_error.is_some() && app.current_list_len() > 0;
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(if show_err_banner { 1 } else { 0 }),
            Constraint::Min(4),
        ])
        .split(area);

    render_search_and_sort_bar(f, app, rows[0]);
    render_horizontal_divider(f, app, rows[1]);
    render_detail_tabs_row(f, app, rows[2]);
    if show_err_banner {
        if let Some(err) = &app.last_error {
            let summary = err.lines().next().unwrap_or(err.as_str());
            let banner = Line::from(vec![
                Span::styled(
                    " ✖ ",
                    Style::default()
                        .fg(app.palette.error)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    truncate_str(summary, rows[3].width.saturating_sub(4) as usize),
                    Style::default().fg(app.palette.error),
                ),
            ]);
            f.render_widget(
                Paragraph::new(banner).style(Style::default().bg(Color::Reset)),
                rows[3],
            );
        }
    }

    match app.detail_tab {
        DetailTab::List => render_main_list(f, app, rows[4]),
        DetailTab::Chapters => render_chapters_list(f, app, rows[4]),
        DetailTab::Lyrics => render_lyrics_view(f, app, rows[4]),
        DetailTab::InfoComments => render_info_comments_view(f, app, rows[4]),
    }
}

fn render_search_and_sort_bar(f: &mut Frame<'_>, app: &App, area: Rect) {
    let s = tr(app.language);
    let filter_tag = if app.active_tab == MainTab::Search {
        format!("F:{} ", app.search_filter.label(app.language))
    } else {
        String::new()
    };
    let sort_text = format!("{} {} ", s.sort_prefix, app.sort_order.label(app.language));
    let count_text = format!("{} ", app.current_list_len());
    let right_w = (filter_tag.chars().count()
        + sort_text.chars().count()
        + count_text.chars().count()
        + 4) as u16;

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(10), Constraint::Length(right_w.min(area.width / 2 + 8))])
        .split(area);

    let left_line = match app.input_mode {
        InputMode::Filter => Line::from(vec![
            Span::styled(
                " / ",
                Style::default()
                    .fg(app.palette.accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(&app.filter_query, Style::default().fg(app.palette.text_bright)),
            Span::styled("▌", Style::default().fg(app.palette.accent)),
        ]),
        InputMode::SearchQuery => Line::from(vec![
            Span::styled(
                " ⌕ ",
                Style::default()
                    .fg(app.palette.accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(&app.search_query, Style::default().fg(app.palette.text_bright)),
            Span::styled("▌", Style::default().fg(app.palette.accent)),
            Span::styled(format!("  {}", s.press_enter_hint), Style::default().fg(app.palette.text_dim)),
        ]),
        _ => {
            if app.active_tab == MainTab::Search {
                if app.search_query.is_empty() {
                    let prompt = if app.app_mode == crate::models::AppMode::YouTubeMusic {
                        s.search_prompt_ytm
                    } else {
                        s.search_prompt_yt
                    };
                    Line::from(Span::styled(
                        format!(" {prompt}"),
                        Style::default().fg(app.palette.text_dim),
                    ))
                } else {
                    Line::from(vec![
                        Span::styled(" ⌕ ", Style::default().fg(app.palette.accent)),
                        Span::styled(&app.search_query, Style::default().fg(app.palette.text_main)),
                    ])
                }
            } else if !app.filter_query.is_empty() {
                Line::from(vec![
                    Span::styled(" / ", Style::default().fg(app.palette.accent)),
                    Span::styled(&app.filter_query, Style::default().fg(app.palette.text_bright)),
                    Span::styled(
                        format!("  {}", s.esc_reset_hint),
                        Style::default().fg(app.palette.text_dim),
                    ),
                ])
            } else {
                Line::from(Span::styled(
                    format!(" {}", s.filter_prompt),
                    Style::default().fg(app.palette.text_dim),
                ))
            }
        }
    };

    let mut right_spans = Vec::new();
    if !filter_tag.is_empty() {
        right_spans.push(Span::styled(filter_tag, Style::default().fg(app.palette.accent_soft)));
    }
    right_spans.push(Span::styled(sort_text, Style::default().fg(app.palette.text_dim)));
    right_spans.push(Span::styled("· ", Style::default().fg(app.palette.divider)));
    right_spans.push(Span::styled(count_text, Style::default().fg(app.palette.accent_soft)));

    f.render_widget(
        Paragraph::new(left_line).style(Style::default().bg(Color::Reset)),
        cols[0],
    );
    f.render_widget(
        Paragraph::new(Line::from(right_spans))
            .alignment(Alignment::Right)
            .style(Style::default().bg(Color::Reset)),
        cols[1],
    );
}

fn render_detail_tabs_row(f: &mut Frame<'_>, app: &mut App, area: Rect) {
    let dtabs = [
        (DetailTab::List, "F1 "),
        (DetailTab::Chapters, "F2 "),
        (DetailTab::Lyrics, "F3 "),
        (DetailTab::InfoComments, "F4 "),
    ];
    let mut spans = vec![Span::raw(" ")];
    let mut cursor_x = area.x + 1;

    for (idx, (dt, fkey)) in dtabs.into_iter().enumerate() {
        let label = dt.label(app.language);
        let active = app.detail_tab == dt;
        let width = (fkey.chars().count() + label.chars().count()) as u16;
        app.hitboxes.detail_tabs[idx] = Rect::new(cursor_x, area.y, width, 1);

        let style = if active {
            Style::default()
                .fg(app.palette.accent)
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        } else {
            Style::default().fg(app.palette.text_dim)
        };
        spans.push(Span::styled(format!("{fkey}{label}"), style));
        spans.push(Span::raw("  "));
        cursor_x = cursor_x.saturating_add(width + 2);
    }

    if let Some((_, ch_name)) = &app.active_channel {
        spans.push(Span::styled(
            format!("← {} (Esc)", truncate_str(ch_name, 18)),
            Style::default().fg(app.palette.accent_soft),
        ));
    } else if let Some((_, pl_title)) = &app.active_playlist {
        spans.push(Span::styled(
            format!("← {} (Esc)", truncate_str(pl_title, 18)),
            Style::default().fg(app.palette.accent_soft),
        ));
    } else if app.loading_tracks {
        spans.push(Span::styled(
            format!("◌ {}", app.loading_label),
            Style::default().fg(app.palette.accent),
        ));
    }

    f.render_widget(
        Paragraph::new(Line::from(spans)).style(Style::default().bg(Color::Reset)),
        area,
    );
}

fn render_main_list(f: &mut Frame<'_>, app: &mut App, area: Rect) {
    app.hitboxes.list_area = area;
    if area.height < 2 || area.width < 12 {
        return;
    }

    if app.is_showing_playlist_list() {
        let pls = app.visible_playlists();
        let rows: Vec<ListItem> = pls
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let selected = app.list_state.selected() == Some(i);
                let count = p
                    .track_count
                    .map(|c| format!(" ({c})"))
                    .unwrap_or_default();
                let line = Line::from(vec![
                    Span::styled(
                        if selected { " ▶ " } else { "   " },
                        Style::default().fg(app.palette.accent),
                    ),
                    Span::styled(
                        truncate_str(&p.title, area.width.saturating_sub(24) as usize),
                        Style::default().fg(if selected {
                            app.palette.text_bright
                        } else {
                            app.palette.text_main
                        }),
                    ),
                    Span::styled(count, Style::default().fg(app.palette.text_dim)),
                    Span::styled(
                        format!("  — {}", p.author),
                        Style::default().fg(app.palette.text_dim),
                    ),
                ]);
                ListItem::new(line)
            })
            .collect();
        let list = List::new(rows)
            .style(Style::default().bg(Color::Reset))
            .highlight_style(
                Style::default()
                    .bg(Color::Rgb(36, 34, 34))
                    .add_modifier(Modifier::BOLD),
            );
        f.render_stateful_widget(list, area, &mut app.list_state);
        return;
    }

    let items = app.visible_items();
    if items.is_empty() {
        let msg = if app.loading_tracks {
            format!(" ◌ {}", app.loading_label)
        } else {
            format!(" {}", tr(app.language).cookies_needed_hint)
        };
        f.render_widget(
            Paragraph::new(msg)
                .style(Style::default().fg(app.palette.text_dim).bg(Color::Reset))
                .wrap(Wrap { trim: true }),
            area,
        );
        return;
    }

    let dur_col_w = 8usize;
    let prefix_w = 6usize;
    let body_w = (area.width as usize).saturating_sub(prefix_w + dur_col_w + 3);
    let sel_idx = app.list_state.selected();

    let rows: Vec<ListItem> = items
        .iter()
        .enumerate()
        .map(|(idx, item)| {
            let is_playing = app.current_item.as_ref().is_some_and(|c| c.id == item.id);
            let is_selected = sel_idx == Some(idx);

            let mut spans = Vec::with_capacity(8);
            if is_playing {
                spans.push(Span::styled(
                    " ♫ ",
                    Style::default()
                        .fg(app.palette.accent)
                        .add_modifier(Modifier::BOLD),
                ));
            } else if is_selected {
                spans.push(Span::styled(
                    " ▸ ",
                    Style::default().fg(app.palette.accent_soft),
                ));
            } else {
                spans.push(Span::raw("   "));
            }

            if let Some(mini) = app.mini_covers.get(&item.id) {
                push_mini_cover_spans(&mut spans, mini);
            } else if item.is_channel {
                spans.push(Span::styled("📺 ", Style::default().fg(app.palette.accent_soft)));
            } else if item.is_playlist {
                spans.push(Span::styled("▤  ", Style::default().fg(app.palette.accent_soft)));
            } else {
                spans.push(Span::styled("▪  ", Style::default().fg(app.palette.divider)));
            }
            spans.push(Span::raw(" "));

            let title_style = if is_playing {
                Style::default()
                    .fg(app.palette.accent)
                    .add_modifier(Modifier::BOLD)
            } else if is_selected {
                Style::default()
                    .fg(app.palette.text_bright)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(app.palette.text_main)
            };

            let title_budget = (body_w * 56 / 100).max(12);
            let channel_budget = body_w.saturating_sub(title_budget + 3).max(8);

            spans.push(Span::styled(
                truncate_str(&item.title, title_budget),
                title_style,
            ));
            spans.push(Span::styled(" — ", Style::default().fg(app.palette.divider)));
            let ch_tag = if item
                .channel_id
                .as_ref()
                .is_some_and(|cid| app.bookmarked_channels.iter().any(|b| &b.channel_id == cid))
            {
                format!("★{}", truncate_str(&item.channel, channel_budget.saturating_sub(1)))
            } else {
                truncate_str(&item.channel, channel_budget)
            };
            spans.push(Span::styled(ch_tag, Style::default().fg(app.palette.text_dim)));

            let used = prefix_w + title_budget.min(item.title.chars().count()) + 3 + channel_budget.min(item.channel.chars().count());
            let pad = (area.width as usize).saturating_sub(used + dur_col_w + 2);
            if pad > 0 {
                spans.push(Span::raw(" ".repeat(pad)));
            }

            if app.is_item_audio_cached(&item.id) {
                spans.push(Span::styled("● ", Style::default().fg(app.palette.cached)));
            } else {
                spans.push(Span::raw("  "));
            }

            spans.push(Span::styled(
                format!("{:>6} ", item.duration_str()),
                Style::default().fg(app.palette.text_dim),
            ));

            ListItem::new(Line::from(spans))
        })
        .collect();

    let list = List::new(rows)
        .style(Style::default().bg(Color::Reset))
        .highlight_style(Style::default().bg(Color::Rgb(34, 34, 36)));
    f.render_stateful_widget(list, area, &mut app.list_state);
}

fn render_chapters_list(f: &mut Frame<'_>, app: &mut App, area: Rect) {
    app.hitboxes.list_area = area;
    let s = tr(app.language);
    if app.current_details.chapters.is_empty() {
        f.render_widget(
            Paragraph::new(format!(" {}", s.no_chapters))
                .style(Style::default().fg(app.palette.text_dim).bg(Color::Reset)),
            area,
        );
        return;
    }

    let pos = app.player.time_pos;
    let chapters = &app.current_details.chapters;
    let rows: Vec<ListItem> = chapters
        .iter()
        .enumerate()
        .map(|(i, ch)| {
            let next_start = chapters.get(i + 1).map(|c| c.start_secs).unwrap_or(f64::MAX);
            let active = pos >= ch.start_secs && pos < next_start;
            let line = Line::from(vec![
                Span::styled(
                    if active { " ▶ " } else { "   " },
                    Style::default().fg(app.palette.accent),
                ),
                Span::styled(
                    format!("{:>7}  ", format_time(ch.start_secs)),
                    Style::default().fg(app.palette.accent_soft),
                ),
                Span::styled(
                    truncate_str(&ch.title, area.width.saturating_sub(14) as usize),
                    Style::default().fg(if active {
                        app.palette.text_bright
                    } else {
                        app.palette.text_main
                    }),
                ),
            ]);
            ListItem::new(line)
        })
        .collect();

    let list = List::new(rows)
        .style(Style::default().bg(Color::Reset))
        .highlight_style(Style::default().bg(Color::Rgb(34, 34, 36)));
    f.render_stateful_widget(list, area, &mut app.list_state);
}

fn render_lyrics_view(f: &mut Frame<'_>, app: &App, area: Rect) {
    let s = tr(app.language);
    if !app.current_details.lyrics.is_empty() {
        let pos = app.player.time_pos;
        let active_idx = app
            .current_details
            .lyrics
            .iter()
            .position(|l| pos >= l.start_secs && pos <= l.end_secs)
            .or_else(|| {
                app.current_details
                    .lyrics
                    .iter()
                    .rposition(|l| l.start_secs <= pos)
            })
            .unwrap_or(0);

        let h = area.height as usize;
        let start = active_idx.saturating_sub(h / 3);
        let lines: Vec<Line> = app
            .current_details
            .lyrics
            .iter()
            .enumerate()
            .skip(start)
            .take(h)
            .map(|(idx, sub)| {
                let is_cur = idx == active_idx;
                Line::from(vec![
                    Span::styled(
                        format!(" {:>6}  ", format_time(sub.start_secs)),
                        Style::default().fg(app.palette.text_dim),
                    ),
                    Span::styled(
                        truncate_str(&sub.text, area.width.saturating_sub(11) as usize),
                        if is_cur {
                            Style::default()
                                .fg(app.palette.accent_soft)
                                .add_modifier(Modifier::BOLD)
                        } else {
                            Style::default().fg(app.palette.text_main)
                        },
                    ),
                ])
            })
            .collect();

        f.render_widget(
            Paragraph::new(lines).style(Style::default().bg(Color::Reset)),
            area,
        );
        return;
    }

    if let Some(plain) = &app.current_details.lyrics_plain {
        let lines: Vec<Line> = plain
            .lines()
            .skip(app.detail_scroll)
            .map(|l| Line::from(Span::styled(format!(" {l}"), Style::default().fg(app.palette.text_main))))
            .collect();
        f.render_widget(
            Paragraph::new(lines)
                .style(Style::default().bg(Color::Reset))
                .wrap(Wrap { trim: false }),
            area,
        );
        return;
    }

    f.render_widget(
        Paragraph::new(format!(" {}", s.no_lyrics))
            .style(Style::default().fg(app.palette.text_dim).bg(Color::Reset)),
        area,
    );
}

fn render_info_comments_view(f: &mut Frame<'_>, app: &App, area: Rect) {
    let s = tr(app.language);
    let mut lines: Vec<Line> = Vec::new();

    if !app.current_details.description.is_empty() {
        lines.push(Line::from(Span::styled(
            format!(" ── {} ──", s.description_header),
            Style::default().fg(app.palette.accent).add_modifier(Modifier::BOLD),
        )));
        for raw in app.current_details.description.lines().take(24) {
            lines.push(Line::from(Span::styled(
                format!(" {raw}"),
                Style::default().fg(app.palette.text_main),
            )));
        }
        lines.push(Line::raw(""));
    }

    lines.push(Line::from(Span::styled(
        format!(" ── {} ──", s.comments_header),
        Style::default().fg(app.palette.accent).add_modifier(Modifier::BOLD),
    )));
    if app.current_details.comments.is_empty() {
        lines.push(Line::from(Span::styled(
            format!(" {}", s.no_comments),
            Style::default().fg(app.palette.text_dim),
        )));
    } else {
        for c in &app.current_details.comments {
            lines.push(Line::from(vec![
                Span::styled(
                    format!(" {} ", c.author),
                    Style::default().fg(app.palette.accent_soft).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("{}  ♥ {}", c.published, c.likes),
                    Style::default().fg(app.palette.text_dim),
                ),
            ]));
            for txt_line in c.text.lines().take(4) {
                lines.push(Line::from(Span::styled(
                    format!("   {txt_line}"),
                    Style::default().fg(app.palette.text_main),
                )));
            }
            lines.push(Line::raw(""));
        }
    }

    let visible: Vec<Line> = lines.into_iter().skip(app.detail_scroll).collect();
    f.render_widget(
        Paragraph::new(visible)
            .style(Style::default().bg(Color::Reset))
            .wrap(Wrap { trim: false }),
        area,
    );
}

fn render_suggestions_popup(f: &mut Frame<'_>, app: &App, area: Rect) {
    let w = (area.width * 50 / 100).clamp(28, 60);
    let h = (app.suggestions.len() as u16 + 2).min(10);
    let rect = Rect::new(area.x + area.width.saturating_sub(w + 2), area.y + 2, w, h);
    f.render_widget(Clear, rect);

    let items: Vec<ListItem> = app
        .suggestions
        .iter()
        .enumerate()
        .map(|(i, sug)| {
            let sel = app.suggestion_sel == Some(i);
            ListItem::new(Line::from(Span::styled(
                format!(" {} ", sug),
                if sel {
                    Style::default()
                        .fg(app.palette.accent)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(app.palette.text_main)
                },
            )))
        })
        .collect();

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(app.palette.accent))
        .style(Style::default().bg(Color::Reset));
    f.render_widget(List::new(items).block(block), rect);
}

fn render_download_modal(f: &mut Frame<'_>, app: &App, area: Rect) {
    let s = tr(app.language);
    let w = 56u16.min(area.width.saturating_sub(4));
    let h = 10u16.min(area.height.saturating_sub(4));
    let modal = centered_rect(w, h, area);
    f.render_widget(Clear, modal);

    let mut lines = vec![Line::raw("")];
    for (idx, fmt) in DownloadFormat::ALL.iter().enumerate() {
        let active = idx == app.download_sel;
        lines.push(Line::from(vec![
            Span::styled(
                if active { " ▶ " } else { "   " },
                Style::default().fg(app.palette.accent),
            ),
            Span::styled(
                fmt.label(app.language),
                if active {
                    Style::default()
                        .fg(app.palette.text_bright)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(app.palette.text_main)
                },
            ),
        ]));
    }
    lines.push(Line::raw(""));
    lines.push(Line::from(Span::styled(
        format!(" {}", s.download_hint),
        Style::default().fg(app.palette.text_dim),
    )));

    let block = Block::default()
        .title(s.download_title)
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(app.palette.accent))
        .style(Style::default().bg(Color::Reset));
    f.render_widget(Paragraph::new(lines).block(block), modal);
}

fn render_settings_modal(f: &mut Frame<'_>, app: &App, area: Rect) {
    let s = tr(app.language);
    let w = 68u16.min(area.width.saturating_sub(4));
    let h = 19u16.min(area.height.saturating_sub(4));
    let modal = centered_rect(w, h, area);
    f.render_widget(Clear, modal);

    let field_line = |label: &str, val: &str, active: bool| -> Vec<Line<'static>> {
        let border_col = if active {
            app.palette.accent
        } else {
            app.palette.text_dim
        };
        vec![
            Line::from(Span::styled(
                format!(" {label}"),
                Style::default().fg(border_col).add_modifier(if active {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
            )),
            Line::from(vec![
                Span::styled(if active { " ▶ " } else { "   " }, Style::default().fg(app.palette.accent)),
                Span::styled(
                    val.to_string(),
                    Style::default().fg(app.palette.text_bright),
                ),
            ]),
        ]
    };

    let mut lines = vec![Line::raw("")];
    lines.extend(field_line(
        s.settings_browser,
        &format!("{}▌", app.settings_browser),
        app.settings_field == SettingsField::CookiesBrowser,
    ));
    lines.extend(field_line(
        s.settings_lang,
        app.language.label(),
        app.settings_field == SettingsField::Language,
    ));
    lines.extend(field_line(
        s.settings_theme,
        app.theme_preset.label(app.language),
        app.settings_field == SettingsField::Theme,
    ));
    lines.extend(field_line(
        s.settings_playback,
        app.playback_mode.label(app.language),
        app.settings_field == SettingsField::PlaybackMode,
    ));
    lines.extend(field_line(
        s.settings_sb,
        if app.config.sponsorblock_auto_skip {
            s.sb_on
        } else {
            s.sb_off
        },
        app.settings_field == SettingsField::SponsorBlockAuto,
    ));
    lines.extend(field_line(
        s.settings_radio,
        if app.config.autoplay_radio { "on" } else { "off" },
        app.settings_field == SettingsField::AutoplayRadio,
    ));
    lines.push(Line::raw(""));
    lines.push(Line::from(Span::styled(
        format!(" {}", s.settings_hint),
        Style::default().fg(app.palette.text_dim),
    )));

    let block = Block::default()
        .title(s.settings_title)
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(app.palette.accent))
        .style(Style::default().bg(Color::Reset));
    f.render_widget(Paragraph::new(lines).block(block), modal);
}

fn render_help_modal(f: &mut Frame<'_>, app: &App, area: Rect) {
    let s = tr(app.language);
    let w = 68u16.min(area.width.saturating_sub(4));
    let h = 23u16.min(area.height.saturating_sub(4));
    let modal = centered_rect(w, h, area);
    f.render_widget(Clear, modal);

    let keys = [
        ("1..6 / Tab", "Feed / Likes / Watch Later / Playlists / Search / History"),
        ("F1..F4", "List / Chapters / Lyrics & Subtitles / Info & Comments"),
        ("W / P / V / Q", "Fullscreen / Floating PiP GPU window / Cycle mode / Max res"),
        ("f", "Toggle fullscreen (FullHD window or TUI Sextant video)"),
        ("m / F", "Toggle YouTube <-> YT Music / Search filter"),
        ("Space / n / p", "Play-Pause / Next / Previous"),
        ("← / → / + / -", "Seek ±5s / Volume ±5%"),
        ("s / l / b", "Shuffle / Repeat / SponsorBlock auto-skip"),
        ("v / g / e / t / w", "3D axis / Quality / Viz / Theme / Layout"),
        ("/ / o / a", "Search or Filter / Sort / Bookmark channel"),
        ("d / c / r / q", "Download / Settings (uk,ru,en,cookies) / Refresh / Quit"),
    ];

    let mut lines = vec![Line::raw("")];
    for (k, desc) in keys {
        lines.push(Line::from(vec![
            Span::styled(
                format!("  {k:<18}"),
                Style::default().fg(app.palette.accent_soft).add_modifier(Modifier::BOLD),
            ),
            Span::styled(desc, Style::default().fg(app.palette.text_main)),
        ]));
    }

    let block = Block::default()
        .title(s.help_title)
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(app.palette.accent))
        .style(Style::default().bg(Color::Reset));
    f.render_widget(Paragraph::new(lines).block(block), modal);
}

fn render_footer(f: &mut Frame<'_>, app: &App, area: Rect) {
    let s = tr(app.language);
    let status_or_hint = if app.is_error_status || app.loading_tracks {
        app.status_message.clone()
    } else {
        s.footer_hint.to_string()
    };
    let dev = &app.audio_device;
    let right_w = (dev.chars().count() + 3).min(area.width as usize / 3) as u16;
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(10), Constraint::Length(right_w)])
        .split(area);

    let left_style = if app.is_error_status {
        Style::default().fg(app.palette.error)
    } else {
        Style::default().fg(app.palette.text_dim)
    };
    f.render_widget(
        Paragraph::new(Line::from(Span::styled(
            format!(" {status_or_hint}"),
            left_style,
        )))
        .style(Style::default().bg(Color::Reset)),
        cols[0],
    );
    f.render_widget(
        Paragraph::new(Line::from(Span::styled(
            format!("{} ", truncate_str(dev, right_w.saturating_sub(2) as usize)),
            Style::default().fg(app.palette.text_dim),
        )))
        .alignment(Alignment::Right)
        .style(Style::default().bg(Color::Reset)),
        cols[1],
    );
}

fn render_horizontal_divider(f: &mut Frame<'_>, app: &App, area: Rect) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let line = "─".repeat(area.width as usize);
    f.render_widget(
        Paragraph::new(line).style(Style::default().fg(app.palette.divider).bg(Color::Reset)),
        area,
    );
}

fn render_vertical_divider(f: &mut Frame<'_>, app: &App, area: Rect) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let lines: Vec<Line> = (0..area.height).map(|_| Line::raw("│")).collect();
    f.render_widget(
        Paragraph::new(lines).style(Style::default().fg(app.palette.divider).bg(Color::Reset)),
        area,
    );
}

fn push_mini_cover_spans(spans: &mut Vec<Span<'static>>, mini: &MiniCover) {
    let q = mini.quadrants;
    spans.push(Span::styled(
        "▀",
        Style::default()
            .fg(Color::Rgb(q[0].0, q[0].1, q[0].2))
            .bg(Color::Rgb(q[2].0, q[2].1, q[2].2)),
    ));
    spans.push(Span::styled(
        "▀",
        Style::default()
            .fg(Color::Rgb(q[1].0, q[1].1, q[1].2))
            .bg(Color::Rgb(q[3].0, q[3].1, q[3].2)),
    ));
}

fn current_subtitle_text(app: &App) -> Option<String> {
    if app.current_details.lyrics.is_empty() {
        return None;
    }
    let pos = app.player.time_pos;
    app.current_details
        .lyrics
        .iter()
        .find(|l| pos >= l.start_secs && pos <= l.end_secs)
        .map(|l| l.text.clone())
}

fn centered_rect(width: u16, height: u16, area: Rect) -> Rect {
    Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width.min(area.width),
        height.min(area.height),
    )
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = s.chars().count();
    if count <= max_chars {
        return s.to_string();
    }
    if max_chars <= 1 {
        return "…".to_string();
    }
    let mut out: String = s.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}
