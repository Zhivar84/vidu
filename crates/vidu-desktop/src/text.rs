//! Text shaping & rasterization via `cosmic-text` with full Persian/RTL BiDi support.

use crate::canvas::Canvas;
use crate::theme::Rgb;
use cosmic_text::{Align, Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache, Wrap};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

pub struct TextRenderer {
    font_system: FontSystem,
    swash_cache: SwashCache,
    scratch: Buffer,
}

impl TextRenderer {
    pub fn new() -> Self {
        let mut font_system = FontSystem::new();
        let scratch = Buffer::new(&mut font_system, Metrics::new(14.0, 20.0));
        Self {
            font_system,
            swash_cache: SwashCache::new(),
            scratch,
        }
    }

    pub fn draw_text(
        &mut self,
        canvas: &mut Canvas<'_>,
        text: &str,
        x: f32,
        y: f32,
        max_width: f32,
        font_size: f32,
        color: Rgb,
        align_center: bool,
    ) {
        self.draw_text_aligned(
            canvas,
            text,
            x,
            y,
            max_width,
            font_size,
            color,
            if align_center {
                TextAlign::Center
            } else {
                TextAlign::Left
            },
        );
    }

    pub fn draw_text_rtl(
        &mut self,
        canvas: &mut Canvas<'_>,
        text: &str,
        x: f32,
        y: f32,
        max_width: f32,
        font_size: f32,
        color: Rgb,
    ) {
        self.draw_text_aligned(canvas, text, x, y, max_width, font_size, color, TextAlign::Right);
    }

    #[allow(clippy::too_many_arguments)]
    /// Draws wrapped, centered Persian/mixed-BiDi subtitle text over a translucent dark pill.
    pub fn draw_subtitle_outlined(
        &mut self,
        canvas: &mut Canvas<'_>,
        text: &str,
        stage_x: f32,
        stage_w: f32,
        bottom_y: f32,
        font_size: f32,
        opacity: f32,
    ) {
        if text.trim().is_empty() || stage_w < 80.0 || opacity <= 0.01 {
            return;
        }
        let max_w = (stage_w * 0.84).clamp(120.0, 960.0);
        let line_h = (font_size * 1.45).round();
        self.scratch
            .set_metrics(&mut self.font_system, Metrics::new(font_size, line_h));
        self.scratch
            .set_size(&mut self.font_system, Some(max_w), Some(line_h * 4.5));
        self.scratch.set_wrap(&mut self.font_system, Wrap::Word);
        self.scratch.set_text(
            &mut self.font_system,
            text,
            Attrs::new().family(Family::SansSerif),
            Shaping::Advanced,
        );
        for line in &mut self.scratch.lines {
            line.set_align(Some(Align::Center));
        }
        self.scratch.shape_until_scroll(&mut self.font_system, false);

        let mut max_line_w = 0.0_f32;
        let mut line_count = 0usize;
        for run in self.scratch.layout_runs() {
            max_line_w = max_line_w.max(run.line_w);
            line_count += 1;
        }
        if line_count == 0 {
            return;
        }
        let box_w = (max_line_w + 28.0).min(max_w + 24.0);
        let box_h = line_count as f32 * line_h + 14.0;
        let box_x = stage_x + (stage_w - box_w) * 0.5;
        let box_y = (bottom_y - box_h).max(12.0);
        let pill = crate::canvas::Rect::new(box_x, box_y, box_w, box_h);
        canvas.fill_round_rect(pill, 10.0, Rgb::hex(0x06080C), 0.72 * opacity);

        let draw_x = stage_x + (stage_w - max_w) * 0.5;
        let draw_y = box_y + 7.0;
        // Subtle 1px dark shadow for legibility over bright scenes
        let shadow = Color::rgba(0, 0, 0, (220.0 * opacity) as u8);
        let fg = Color::rgba(255, 255, 255, (255.0 * opacity) as u8);
        for (ox, oy, col) in [(1, 1, shadow), (0, 0, fg)] {
            self.scratch
                .draw(&mut self.font_system, &mut self.swash_cache, col, |gx, gy, _w, _h, c| {
                    let a = (c.a() as f32 / 255.0) * opacity;
                    if a > 0.01 {
                        canvas.blend_px(
                            draw_x.round() as i32 + gx + ox,
                            draw_y.round() as i32 + gy + oy,
                            Rgb { r: c.r(), g: c.g(), b: c.b() },
                            a,
                        );
                    }
                });
        }
    }

    pub fn draw_text_aligned(
        &mut self,
        canvas: &mut Canvas<'_>,
        text: &str,
        x: f32,
        y: f32,
        max_width: f32,
        font_size: f32,
        color: Rgb,
        align: TextAlign,
    ) {
        if text.is_empty() || max_width <= 4.0 {
            return;
        }
        let line_height = (font_size * 1.38).round();
        self.scratch
            .set_metrics(&mut self.font_system, Metrics::new(font_size, line_height));
        self.scratch
            .set_size(&mut self.font_system, Some(max_width), Some(line_height + 6.0));
        self.scratch.set_wrap(&mut self.font_system, Wrap::None);
        self.scratch.set_text(
            &mut self.font_system,
            text,
            Attrs::new().family(Family::SansSerif),
            Shaping::Advanced,
        );
        let cos_align = match align {
            TextAlign::Left => Align::Left,
            TextAlign::Center => Align::Center,
            TextAlign::Right => Align::Right,
        };
        for line in &mut self.scratch.lines {
            line.set_align(Some(cos_align));
        }
        self.scratch.shape_until_scroll(&mut self.font_system, false);

        let measured_w = self
            .scratch
            .layout_runs()
            .next()
            .map(|r| r.line_w)
            .unwrap_or(0.0);

        let draw_x = match align {
            TextAlign::Left => x,
            TextAlign::Center => x + ((max_width - measured_w) * 0.5).max(0.0),
            TextAlign::Right => x + (max_width - measured_w).max(0.0),
        };
        // Avoid double-shifting if cosmic-text already placed the run using line align.
        let run_shift = if matches!(align, TextAlign::Center | TextAlign::Right) {
            x
        } else {
            draw_x
        };

        let cos_color = Color::rgb(color.r, color.g, color.b);
        self.scratch
            .draw(&mut self.font_system, &mut self.swash_cache, cos_color, |gx, gy, _w, _h, c| {
                let alpha = c.a() as f32 / 255.0;
                if alpha > 0.01 {
                    let px = run_shift.round() as i32 + gx;
                    let py = y.round() as i32 + gy;
                    let rgb = Rgb {
                        r: c.r(),
                        g: c.g(),
                        b: c.b(),
                    };
                    canvas.blend_px(px, py, rgb, alpha);
                }
            });
    }
}
