use image::{DynamicImage, imageops::FilterType};
use ratatui::style::Color;

use crate::models::{SponsorCategory, ThemePreset};

#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub accent: Color,
    pub accent_soft: Color,
    pub accent_deep: Color,
    pub text_bright: Color,
    pub text_main: Color,
    pub text_dim: Color,
    pub divider: Color,
    pub cached: Color,
    pub error: Color,
    pub viz_low: (f32, f32, f32),
    pub viz_mid: (f32, f32, f32),
    pub viz_high: (f32, f32, f32),
}

impl ThemePalette {
    pub fn from_preset(preset: ThemePreset) -> Self {
        match preset {
            ThemePreset::AlacrittyPastel | ThemePreset::DynamicCover => Self {
                // Matched to user's alacritty.toml (#181919, #c47c74, #c9b38c, #89a3a1)
                accent: Color::Rgb(196, 124, 116),
                accent_soft: Color::Rgb(201, 179, 140),
                accent_deep: Color::Rgb(118, 78, 76),
                text_bright: Color::Rgb(225, 227, 226),
                text_main: Color::Rgb(212, 214, 213),
                text_dim: Color::Rgb(126, 134, 134),
                divider: Color::Rgb(58, 61, 61),
                cached: Color::Rgb(143, 163, 153),
                error: Color::Rgb(209, 139, 131),
                viz_low: (118.0, 78.0, 76.0),
                viz_mid: (196.0, 124.0, 116.0),
                viz_high: (214.0, 193.0, 156.0),
            },
            ThemePreset::YouTubeCoral => Self {
                accent: Color::Rgb(255, 78, 69),
                accent_soft: Color::Rgb(255, 155, 144),
                accent_deep: Color::Rgb(138, 52, 52),
                text_bright: Color::Rgb(240, 240, 240),
                text_main: Color::Rgb(212, 214, 214),
                text_dim: Color::Rgb(130, 134, 138),
                divider: Color::Rgb(64, 64, 68),
                cached: Color::Rgb(148, 192, 162),
                error: Color::Rgb(255, 102, 96),
                viz_low: (128.0, 48.0, 52.0),
                viz_mid: (235.0, 78.0, 72.0),
                viz_high: (255.0, 165.0, 142.0),
            },
            ThemePreset::SoundCloudAmber => Self {
                accent: Color::Rgb(230, 145, 56),
                accent_soft: Color::Rgb(244, 186, 122),
                accent_deep: Color::Rgb(126, 78, 66),
                text_bright: Color::Rgb(236, 238, 236),
                text_main: Color::Rgb(208, 212, 210),
                text_dim: Color::Rgb(126, 130, 132),
                divider: Color::Rgb(62, 65, 68),
                cached: Color::Rgb(152, 184, 158),
                error: Color::Rgb(224, 108, 100),
                viz_low: (110.0, 74.0, 72.0),
                viz_mid: (202.0, 126.0, 84.0),
                viz_high: (242.0, 178.0, 108.0),
            },
        }
    }

    pub fn lerp(&self, target: &Self, t: f32) -> Self {
        let k = t.clamp(0.0, 1.0);
        Self {
            accent: lerp_color(self.accent, target.accent, k),
            accent_soft: lerp_color(self.accent_soft, target.accent_soft, k),
            accent_deep: lerp_color(self.accent_deep, target.accent_deep, k),
            text_bright: target.text_bright,
            text_main: target.text_main,
            text_dim: target.text_dim,
            divider: target.divider,
            cached: target.cached,
            error: target.error,
            viz_low: lerp_f3(self.viz_low, target.viz_low, k),
            viz_mid: lerp_f3(self.viz_mid, target.viz_mid, k),
            viz_high: lerp_f3(self.viz_high, target.viz_high, k),
        }
    }

    pub fn lerp_viz_color(&self, height_t: f32, horiz_t: f32) -> Color {
        let t = (height_t * 0.85 + (1.0 - horiz_t) * 0.15).clamp(0.0, 1.0);
        let (r, g, b) = if t < 0.5 {
            lerp_f3(self.viz_low, self.viz_mid, t * 2.0)
        } else {
            lerp_f3(self.viz_mid, self.viz_high, (t - 0.5) * 2.0)
        };
        Color::Rgb(r as u8, g as u8, b as u8)
    }
}

/// Extract a vivid, readable accent palette from the active track/video cover art
/// while preserving dark-background legibility over transparent Alacritty.
pub fn extract_dynamic_palette(img: &DynamicImage) -> ThemePalette {
    let small = img.resize_exact(32, 32, FilterType::Triangle).to_rgb8();
    let mut best_score = -1.0f32;
    let mut best_rgb = [196.0f32, 124.0, 116.0];

    for px in small.pixels() {
        let [r, g, b] = [px.0[0] as f32, px.0[1] as f32, px.0[2] as f32];
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let delta = max_c - min_c;
        if max_c < 40.0 {
            continue;
        }
        let sat = delta / max_c.max(1.0);
        let luma = (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;
        let luma_weight = 1.0 - ((luma - 0.56).abs() * 1.6).min(0.9);
        let score = sat * luma_weight + delta / 512.0;
        if score > best_score {
            best_score = score;
            best_rgb = [r, g, b];
        }
    }

    // Lift very dark colors so they stay crisp over translucent dark Alacritty
    let luma = (0.299 * best_rgb[0] + 0.587 * best_rgb[1] + 0.114 * best_rgb[2]).max(1.0);
    let boost = if luma < 115.0 { 125.0 / luma } else { 1.0 };
    let acc = [
        (best_rgb[0] * boost).clamp(65.0, 245.0),
        (best_rgb[1] * boost).clamp(65.0, 245.0),
        (best_rgb[2] * boost).clamp(65.0, 245.0),
    ];
    let soft = [
        (acc[0] * 0.72 + 255.0 * 0.28).clamp(90.0, 252.0),
        (acc[1] * 0.72 + 255.0 * 0.28).clamp(90.0, 252.0),
        (acc[2] * 0.72 + 255.0 * 0.28).clamp(90.0, 252.0),
    ];
    let deep = [
        (acc[0] * 0.52).clamp(38.0, 145.0),
        (acc[1] * 0.52).clamp(38.0, 145.0),
        (acc[2] * 0.52).clamp(38.0, 145.0),
    ];

    let mut base = ThemePalette::from_preset(ThemePreset::AlacrittyPastel);
    base.accent = Color::Rgb(acc[0] as u8, acc[1] as u8, acc[2] as u8);
    base.accent_soft = Color::Rgb(soft[0] as u8, soft[1] as u8, soft[2] as u8);
    base.accent_deep = Color::Rgb(deep[0] as u8, deep[1] as u8, deep[2] as u8);
    base.viz_low = (deep[0], deep[1], deep[2]);
    base.viz_mid = (acc[0], acc[1], acc[2]);
    base.viz_high = (soft[0], soft[1], soft[2]);
    base
}

pub fn sponsor_color(cat: SponsorCategory) -> Color {
    match cat {
        SponsorCategory::Sponsor => Color::Rgb(118, 208, 132),
        SponsorCategory::SelfPromo => Color::Rgb(235, 202, 102),
        SponsorCategory::Intro => Color::Rgb(118, 198, 224),
        SponsorCategory::Outro => Color::Rgb(142, 152, 232),
        SponsorCategory::Interaction => Color::Rgb(218, 132, 204),
        SponsorCategory::MusicOfftopic => Color::Rgb(235, 142, 92),
        SponsorCategory::Preview | SponsorCategory::Filler => Color::Rgb(175, 175, 185),
    }
}

fn lerp_f3(a: (f32, f32, f32), b: (f32, f32, f32), t: f32) -> (f32, f32, f32) {
    (
        a.0 + (b.0 - a.0) * t,
        a.1 + (b.1 - a.1) * t,
        a.2 + (b.2 - a.2) * t,
    )
}

fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    match (a, b) {
        (Color::Rgb(r1, g1, b1), Color::Rgb(r2, g2, b2)) => Color::Rgb(
            (r1 as f32 + (r2 as f32 - r1 as f32) * t).round() as u8,
            (g1 as f32 + (g2 as f32 - g1 as f32) * t).round() as u8,
            (b1 as f32 + (b2 as f32 - b1 as f32) * t).round() as u8,
        ),
        _ => b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::RgbImage;

    #[test]
    fn extracts_vivid_dynamic_palette_from_cover() {
        let mut img = RgbImage::new(32, 32);
        for px in img.pixels_mut() {
            *px = image::Rgb([30, 180, 220]);
        }
        let pal = extract_dynamic_palette(&DynamicImage::ImageRgb8(img));
        match pal.accent {
            Color::Rgb(r, g, b) => {
                assert!(b > r && g > r);
            }
            _ => panic!("expected RGB accent"),
        }
    }
}
