use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;
use rayon::prelude::*;

use crate::models::QualityMode;
use crate::render::render3d::{
    QUAD_CHARS, rgb_to_color, sextant_char, solve_optimal_2color_4, solve_optimal_2color_6,
};

#[derive(Debug, Clone, Copy)]
pub struct VideoCell {
    pub ch: char,
    pub fg: Color,
    pub bg: Color,
}

#[derive(Debug, Clone)]
pub struct RenderedVideoFrame {
    pub cols: u16,
    pub rows: u16,
    pub cells: Vec<VideoCell>,
    #[allow(dead_code)]
    pub frame_seq: u64,
}

/// Parallelized 60 FPS `rgb0` -> Sextant/Quadrant/Halfblock cell quantizer.
/// Runs on the libmpv render thread so the TUI thread blits in <0.1ms.
pub fn quantize_rgb0_frame(
    rgb0: &[u8],
    stride: usize,
    sub_w: usize,
    sub_h: usize,
    cols: u16,
    rows: u16,
    quality: QualityMode,
    frame_seq: u64,
) -> RenderedVideoFrame {
    let w = cols as usize;
    let h = rows as usize;
    let mut cells = vec![
        VideoCell {
            ch: ' ',
            fg: Color::Reset,
            bg: Color::Reset,
        };
        w * h
    ];

    if w == 0 || h == 0 || rgb0.is_empty() {
        return RenderedVideoFrame {
            cols,
            rows,
            cells,
            frame_seq,
        };
    }

    let sample_px = |px: usize, py: usize| -> [f32; 3] {
        let sx = px.min(sub_w.saturating_sub(1));
        let sy = py.min(sub_h.saturating_sub(1));
        let off = sy * stride + sx * 4;
        if off + 2 >= rgb0.len() {
            return [0.0, 0.0, 0.0];
        }
        let c = [rgb0[off] as f32, rgb0[off + 1] as f32, rgb0[off + 2] as f32];
        // Subtle 4-neighbor micro-sharpen so edges pop in Alacritty subpixels
        if sx > 0 && sx + 1 < sub_w && sy > 0 && sy + 1 < sub_h {
            let l = off - 4;
            let r = off + 4;
            let u = off - stride;
            let d = off + stride;
            let avg0 = (rgb0[l] as f32 + rgb0[r] as f32 + rgb0[u] as f32 + rgb0[d] as f32) * 0.25;
            let avg1 = (rgb0[l + 1] as f32
                + rgb0[r + 1] as f32
                + rgb0[u + 1] as f32
                + rgb0[d + 1] as f32)
                * 0.25;
            let avg2 = (rgb0[l + 2] as f32
                + rgb0[r + 2] as f32
                + rgb0[u + 2] as f32
                + rgb0[d + 2] as f32)
                * 0.25;
            const SHARP: f32 = 0.22;
            [
                (c[0] + (c[0] - avg0) * SHARP).clamp(0.0, 255.0),
                (c[1] + (c[1] - avg1) * SHARP).clamp(0.0, 255.0),
                (c[2] + (c[2] - avg2) * SHARP).clamp(0.0, 255.0),
            ]
        } else {
            c
        }
    };

    cells
        .par_chunks_mut(w)
        .enumerate()
        .for_each(|(row, row_cells)| match quality {
            QualityMode::UltraSextant3D => {
                let py0 = row * 3;
                let py1 = py0 + 1;
                let py2 = py0 + 2;
                for (col, cell) in row_cells.iter_mut().enumerate() {
                    let px0 = col * 2;
                    let px1 = px0 + 1;
                    let p = [
                        sample_px(px0, py0),
                        sample_px(px1, py0),
                        sample_px(px0, py1),
                        sample_px(px1, py1),
                        sample_px(px0, py2),
                        sample_px(px1, py2),
                    ];
                    if is_near_black(&p) {
                        *cell = VideoCell {
                            ch: ' ',
                            fg: Color::Reset,
                            bg: Color::Reset,
                        };
                        continue;
                    }
                    let total = [
                        p[0][0] + p[1][0] + p[2][0] + p[3][0] + p[4][0] + p[5][0],
                        p[0][1] + p[1][1] + p[2][1] + p[3][1] + p[4][1] + p[5][1],
                        p[0][2] + p[1][2] + p[2][2] + p[3][2] + p[4][2] + p[5][2],
                    ];
                    let (mask, fg, bg) = solve_optimal_2color_6(&p, total);
                    *cell = VideoCell {
                        ch: sextant_char(mask),
                        fg,
                        bg,
                    };
                }
            }
            QualityMode::Quadrant3D => {
                let py0 = row * 2;
                let py1 = py0 + 1;
                for (col, cell) in row_cells.iter_mut().enumerate() {
                    let px0 = col * 2;
                    let px1 = px0 + 1;
                    let p = [
                        sample_px(px0, py0),
                        sample_px(px1, py0),
                        sample_px(px0, py1),
                        sample_px(px1, py1),
                    ];
                    if is_near_black(&p) {
                        *cell = VideoCell {
                            ch: ' ',
                            fg: Color::Reset,
                            bg: Color::Reset,
                        };
                        continue;
                    }
                    let total = [
                        p[0][0] + p[1][0] + p[2][0] + p[3][0],
                        p[0][1] + p[1][1] + p[2][1] + p[3][1],
                        p[0][2] + p[1][2] + p[2][2] + p[3][2],
                    ];
                    let (mask, fg, bg) = solve_optimal_2color_4(&p, total);
                    *cell = VideoCell {
                        ch: QUAD_CHARS[mask],
                        fg,
                        bg,
                    };
                }
            }
            QualityMode::Halfblock3D | QualityMode::RatatuiImage => {
                let py0 = row * 2;
                let py1 = py0 + 1;
                for (col, cell) in row_cells.iter_mut().enumerate() {
                    let top = sample_px(col, py0);
                    let bot = sample_px(col, py1);
                    if top[0] + top[1] + top[2] < 10.0 && bot[0] + bot[1] + bot[2] < 10.0 {
                        *cell = VideoCell {
                            ch: ' ',
                            fg: Color::Reset,
                            bg: Color::Reset,
                        };
                    } else {
                        *cell = VideoCell {
                            ch: '▀',
                            fg: rgb_to_color(top),
                            bg: rgb_to_color(bot),
                        };
                    }
                }
            }
        });

    RenderedVideoFrame {
        cols,
        rows,
        cells,
        frame_seq,
    }
}

#[inline]
fn is_near_black(pixels: &[[f32; 3]]) -> bool {
    pixels
        .iter()
        .all(|p| p[0] < 4.5 && p[1] < 4.5 && p[2] < 4.5)
}

/// Blit a quantized `RenderedVideoFrame` straight into Ratatui's buffer.
pub fn blit_video_frame(frame: &RenderedVideoFrame, area: Rect, buf: &mut Buffer) {
    let copy_cols = frame.cols.min(area.width) as usize;
    let copy_rows = frame.rows.min(area.height) as usize;
    let fw = frame.cols as usize;
    let mut char_buf = [0u8; 4];

    for row in 0..copy_rows {
        let y = area.y + row as u16;
        let row_off = row * fw;
        for col in 0..copy_cols {
            let vc = frame.cells[row_off + col];
            let sym = vc.ch.encode_utf8(&mut char_buf);
            buf[(area.x + col as u16, y)]
                .set_symbol(sym)
                .set_fg(vc.fg)
                .set_bg(vc.bg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantizes_rgb0_into_sextant_frame() {
        let cols = 10u16;
        let rows = 5u16;
        let sub_w = cols as usize * 2;
        let sub_h = rows as usize * 3;
        let stride = ((sub_w * 4) + 63) & !63;
        let mut buf = vec![0u8; stride * sub_h];
        for y in 0..sub_h {
            for x in 0..sub_w {
                let off = y * stride + x * 4;
                buf[off] = if x < sub_w / 2 { 220 } else { 40 };
                buf[off + 1] = 100;
                buf[off + 2] = 180;
            }
        }
        let frame = quantize_rgb0_frame(
            &buf,
            stride,
            sub_w,
            sub_h,
            cols,
            rows,
            QualityMode::UltraSextant3D,
            1,
        );
        assert_eq!(frame.cells.len(), 50);
        assert_ne!(frame.cells[0].ch, ' ');
    }
}
