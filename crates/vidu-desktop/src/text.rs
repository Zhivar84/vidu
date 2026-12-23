//! Text shaping & rasterization via `cosmic-text` with full Persian/RTL BiDi support.

use crate::canvas::Canvas;
use crate::theme::Rgb;
use cosmic_text::{Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache, Wrap};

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
        if text.is_empty() || max_width <= 4.0 {
            return;
        }
        let line_height = (font_size * 1.38).round();
        self.scratch
            .set_metrics(&mut self.font_system, Metrics::new(font_size, line_height));
        self.scratch
            .set_size(&mut self.font_system, Some(max_width), Some(line_height + 6.0));
        self.scratch
            .set_wrap(&mut self.font_system, Wrap::None);
        self.scratch.set_text(
            &mut self.font_system,
            text,
            Attrs::new().family(Family::SansSerif),
            Shaping::Advanced,
        );
        self.scratch.shape_until_scroll(&mut self.font_system, false);

        let measured_w = self
            .scratch
            .layout_runs()
            .next()
            .map(|r| r.line_w)
            .unwrap_or(0.0);

        let draw_x = if align_center {
            x + ((max_width - measured_w) * 0.5).max(0.0)
        } else {
            x
        };

        let cos_color = Color::rgb(color.r, color.g, color.b);
        self.scratch
            .draw(&mut self.font_system, &mut self.swash_cache, cos_color, |gx, gy, _w, _h, c| {
                let alpha = c.a() as f32 / 255.0;
                if alpha > 0.01 {
                    let px = draw_x.round() as i32 + gx;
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
