//! Ultra-lightweight software 2D rasterizer with anti-aliased SDF rounded rects,
//! gradients, soft shadows, and crisp vector media icons.

use crate::theme::Rgb;

#[derive(Debug, Clone, Copy, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }

    pub fn center_x(&self) -> f32 {
        self.x + self.w * 0.5
    }

    pub fn center_y(&self) -> f32 {
        self.y + self.h * 0.5
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
}

pub struct Canvas<'a> {
    pub pixels: &'a mut [u32],
    pub width: usize,
    pub height: usize,
    pub argb_mode: bool,
}

impl<'a> Canvas<'a> {
    pub fn new(pixels: &'a mut [u32], width: usize, height: usize) -> Self {
        Self {
            pixels,
            width,
            height,
            argb_mode: false,
        }
    }

    pub fn new_argb(pixels: &'a mut [u32], width: usize, height: usize) -> Self {
        Self {
            pixels,
            width,
            height,
            argb_mode: true,
        }
    }

    pub fn clear_transparent(&mut self) {
        self.pixels.fill(0);
    }

    pub fn clear(&mut self, color: Rgb) {
        self.pixels.fill(color.to_u32());
    }

    #[inline]
    pub fn blend_px_alpha(&mut self, x: i32, y: i32, color: Rgb, alpha: f32) {
        if x < 0 || y < 0 || alpha <= 0.002 {
            return;
        }
        let ux = x as usize;
        let uy = y as usize;
        if ux >= self.width || uy >= self.height {
            return;
        }
        let a = alpha.clamp(0.0, 1.0);
        let idx = uy * self.width + ux;
        if self.argb_mode {
            // Porter-Duff SrcOver into premultiplied ARGB pixel (0xAARRGGBB).
            let dst = self.pixels[idx];
            let da = ((dst >> 24) & 0xFF) as f32 / 255.0;
            let dr = ((dst >> 16) & 0xFF) as f32;
            let dg = ((dst >> 8) & 0xFF) as f32;
            let db = (dst & 0xFF) as f32;
            let out_a = (a + da * (1.0 - a)).clamp(0.0, 1.0);
            let out_r = (color.r as f32 * a + dr * (1.0 - a)).clamp(0.0, 255.0) as u32;
            let out_g = (color.g as f32 * a + dg * (1.0 - a)).clamp(0.0, 255.0) as u32;
            let out_b = (color.b as f32 * a + db * (1.0 - a)).clamp(0.0, 255.0) as u32;
            let oa = (out_a * 255.0).round().clamp(0.0, 255.0) as u32;
            self.pixels[idx] = (oa << 24) | (out_r << 16) | (out_g << 8) | out_b;
            return;
        }
        if a >= 0.998 {
            self.pixels[idx] = color.to_u32();
            return;
        }
        let dst = self.pixels[idx];
        let dr = ((dst >> 16) & 0xFF) as f32;
        let dg = ((dst >> 8) & 0xFF) as f32;
        let db = (dst & 0xFF) as f32;
        let inv = 1.0 - a;
        let nr = (color.r as f32 * a + dr * inv) as u32;
        let ng = (color.g as f32 * a + dg * inv) as u32;
        let nb = (color.b as f32 * a + db * inv) as u32;
        self.pixels[idx] = (nr << 16) | (ng << 8) | nb;
    }

    #[inline]
    pub fn blend_px(&mut self, x: i32, y: i32, color: Rgb, alpha: f32) {
        self.blend_px_alpha(x, y, color, alpha);
    }

    pub fn fill_rect(&mut self, r: Rect, color: Rgb, alpha: f32) {
        let x0 = r.x.floor().max(0.0) as i32;
        let y0 = r.y.floor().max(0.0) as i32;
        let x1 = r.right().ceil().min(self.width as f32) as i32;
        let y1 = r.bottom().ceil().min(self.height as f32) as i32;
        for y in y0..y1 {
            for x in x0..x1 {
                self.blend_px(x, y, color, alpha);
            }
        }
    }

    pub fn fill_vertical_gradient(&mut self, r: Rect, top: Rgb, bottom: Rgb, alpha: f32) {
        let x0 = r.x.floor().max(0.0) as i32;
        let y0 = r.y.floor().max(0.0) as i32;
        let x1 = r.right().ceil().min(self.width as f32) as i32;
        let y1 = r.bottom().ceil().min(self.height as f32) as i32;
        let h = r.h.max(1.0);
        for y in y0..y1 {
            let t = ((y as f32 - r.y) / h).clamp(0.0, 1.0);
            let c = lerp_rgb(top, bottom, t);
            for x in x0..x1 {
                self.blend_px(x, y, c, alpha);
            }
        }
    }

    pub fn fill_radial_glow(&mut self, cx: f32, cy: f32, radius: f32, color: Rgb, max_alpha: f32) {
        if radius <= 1.0 {
            return;
        }
        let x0 = (cx - radius).floor().max(0.0) as i32;
        let y0 = (cy - radius).floor().max(0.0) as i32;
        let x1 = (cx + radius).ceil().min(self.width as f32) as i32;
        let y1 = (cy + radius).ceil().min(self.height as f32) as i32;
        let r2 = radius * radius;
        for y in y0..y1 {
            let dy = y as f32 + 0.5 - cy;
            for x in x0..x1 {
                let dx = x as f32 + 0.5 - cx;
                let d2 = dx * dx + dy * dy;
                if d2 < r2 {
                    let t = 1.0 - (d2.sqrt() / radius);
                    self.blend_px(x, y, color, max_alpha * t * t);
                }
            }
        }
    }

    pub fn fill_round_rect(&mut self, r: Rect, radius: f32, color: Rgb, alpha: f32) {
        let rad = radius.min(r.w * 0.5).min(r.h * 0.5).max(0.0);
        let x0 = (r.x - 1.0).floor().max(0.0) as i32;
        let y0 = (r.y - 1.0).floor().max(0.0) as i32;
        let x1 = (r.right() + 1.0).ceil().min(self.width as f32) as i32;
        let y1 = (r.bottom() + 1.0).ceil().min(self.height as f32) as i32;
        let cx = r.center_x();
        let cy = r.center_y();
        let hx = r.w * 0.5 - rad;
        let hy = r.h * 0.5 - rad;

        for y in y0..y1 {
            let py = (y as f32 + 0.5 - cy).abs() - hy;
            let qy = py.max(0.0);
            for x in x0..x1 {
                let px = (x as f32 + 0.5 - cx).abs() - hx;
                let qx = px.max(0.0);
                let dist = (qx * qx + qy * qy).sqrt() + px.max(py).min(0.0) - rad;
                if dist < 0.7 {
                    let cov = (0.7 - dist).clamp(0.0, 1.0);
                    self.blend_px(x, y, color, alpha * cov);
                }
            }
        }
    }

    pub fn fill_round_rect_gradient(
        &mut self,
        r: Rect,
        radius: f32,
        left: Rgb,
        right: Rgb,
        alpha: f32,
    ) {
        let rad = radius.min(r.w * 0.5).min(r.h * 0.5).max(0.0);
        let x0 = (r.x - 1.0).floor().max(0.0) as i32;
        let y0 = (r.y - 1.0).floor().max(0.0) as i32;
        let x1 = (r.right() + 1.0).ceil().min(self.width as f32) as i32;
        let y1 = (r.bottom() + 1.0).ceil().min(self.height as f32) as i32;
        let cx = r.center_x();
        let cy = r.center_y();
        let hx = r.w * 0.5 - rad;
        let hy = r.h * 0.5 - rad;
        let w = r.w.max(1.0);

        for y in y0..y1 {
            let py = (y as f32 + 0.5 - cy).abs() - hy;
            let qy = py.max(0.0);
            for x in x0..x1 {
                let px = (x as f32 + 0.5 - cx).abs() - hx;
                let qx = px.max(0.0);
                let dist = (qx * qx + qy * qy).sqrt() + px.max(py).min(0.0) - rad;
                if dist < 0.7 {
                    let cov = (0.7 - dist).clamp(0.0, 1.0);
                    let t = ((x as f32 - r.x) / w).clamp(0.0, 1.0);
                    self.blend_px(x, y, lerp_rgb(left, right, t), alpha * cov);
                }
            }
        }
    }

    pub fn stroke_round_rect(
        &mut self,
        r: Rect,
        radius: f32,
        thickness: f32,
        color: Rgb,
        alpha: f32,
    ) {
        let rad = radius.min(r.w * 0.5).min(r.h * 0.5).max(0.0);
        let x0 = (r.x - thickness - 1.0).floor().max(0.0) as i32;
        let y0 = (r.y - thickness - 1.0).floor().max(0.0) as i32;
        let x1 = (r.right() + thickness + 1.0).ceil().min(self.width as f32) as i32;
        let y1 = (r.bottom() + thickness + 1.0).ceil().min(self.height as f32) as i32;
        let cx = r.center_x();
        let cy = r.center_y();
        let hx = r.w * 0.5 - rad;
        let hy = r.h * 0.5 - rad;
        let half = thickness * 0.5;

        for y in y0..y1 {
            let py = (y as f32 + 0.5 - cy).abs() - hy;
            let qy = py.max(0.0);
            for x in x0..x1 {
                let px = (x as f32 + 0.5 - cx).abs() - hx;
                let qx = px.max(0.0);
                let dist = (qx * qx + qy * qy).sqrt() + px.max(py).min(0.0) - rad;
                let edge = dist.abs() - half;
                if edge < 0.7 {
                    let cov = (0.7 - edge).clamp(0.0, 1.0);
                    self.blend_px(x, y, color, alpha * cov);
                }
            }
        }
    }

    pub fn fill_circle(&mut self, cx: f32, cy: f32, radius: f32, color: Rgb, alpha: f32) {
        let x0 = (cx - radius - 1.0).floor().max(0.0) as i32;
        let y0 = (cy - radius - 1.0).floor().max(0.0) as i32;
        let x1 = (cx + radius + 1.0).ceil().min(self.width as f32) as i32;
        let y1 = (cy + radius + 1.0).ceil().min(self.height as f32) as i32;
        for y in y0..y1 {
            let dy = y as f32 + 0.5 - cy;
            for x in x0..x1 {
                let dx = x as f32 + 0.5 - cx;
                let dist = (dx * dx + dy * dy).sqrt() - radius;
                if dist < 0.7 {
                    let cov = (0.7 - dist).clamp(0.0, 1.0);
                    self.blend_px(x, y, color, alpha * cov);
                }
            }
        }
    }

    pub fn fill_circle_gradient(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        left: Rgb,
        right: Rgb,
        alpha: f32,
    ) {
        let x0 = (cx - radius - 1.0).floor().max(0.0) as i32;
        let y0 = (cy - radius - 1.0).floor().max(0.0) as i32;
        let x1 = (cx + radius + 1.0).ceil().min(self.width as f32) as i32;
        let y1 = (cy + radius + 1.0).ceil().min(self.height as f32) as i32;
        for y in y0..y1 {
            let dy = y as f32 + 0.5 - cy;
            for x in x0..x1 {
                let dx = x as f32 + 0.5 - cx;
                let dist = (dx * dx + dy * dy).sqrt() - radius;
                if dist < 0.7 {
                    let cov = (0.7 - dist).clamp(0.0, 1.0);
                    let t = ((dx + radius) / (2.0 * radius)).clamp(0.0, 1.0);
                    self.blend_px(x, y, lerp_rgb(left, right, t), alpha * cov);
                }
            }
        }
    }

    pub fn draw_line(
        &mut self,
        ax: f32,
        ay: f32,
        bx: f32,
        by: f32,
        thickness: f32,
        color: Rgb,
        alpha: f32,
    ) {
        let half = thickness * 0.5;
        let x0 = ax.min(bx).floor() as i32 - (half.ceil() as i32 + 1);
        let y0 = ay.min(by).floor() as i32 - (half.ceil() as i32 + 1);
        let x1 = ax.max(bx).ceil() as i32 + (half.ceil() as i32 + 1);
        let y1 = ay.max(by).ceil() as i32 + (half.ceil() as i32 + 1);
        let vx = bx - ax;
        let vy = by - ay;
        let len2 = (vx * vx + vy * vy).max(0.0001);

        for y in y0..=y1 {
            for x in x0..=x1 {
                let px = x as f32 + 0.5 - ax;
                let py = y as f32 + 0.5 - ay;
                let t = ((px * vx + py * vy) / len2).clamp(0.0, 1.0);
                let dx = px - vx * t;
                let dy = py - vy * t;
                let dist = (dx * dx + dy * dy).sqrt() - half;
                if dist < 0.7 {
                    let cov = (0.7 - dist).clamp(0.0, 1.0);
                    self.blend_px(x, y, color, alpha * cov);
                }
            }
        }
    }

    pub fn fill_triangle(
        &mut self,
        p0: (f32, f32),
        p1: (f32, f32),
        p2: (f32, f32),
        color: Rgb,
        alpha: f32,
    ) {
        let x0 = p0.0.min(p1.0).min(p2.0).floor().max(0.0) as i32;
        let y0 = p0.1.min(p1.1).min(p2.1).floor().max(0.0) as i32;
        let x1 = p0.0.max(p1.0).max(p2.0).ceil().min(self.width as f32) as i32;
        let y1 = p0.1.max(p1.1).max(p2.1).ceil().min(self.height as f32) as i32;

        // 2x2 supersampling for smooth anti-aliased triangle icons.
        for y in y0..y1 {
            for x in x0..x1 {
                let mut hits = 0;
                for sy in [0.25_f32, 0.75] {
                    for sx in [0.25_f32, 0.75] {
                        let px = x as f32 + sx;
                        let py = y as f32 + sy;
                        if point_in_tri(px, py, p0, p1, p2) {
                            hits += 1;
                        }
                    }
                }
                if hits > 0 {
                    self.blend_px(x, y, color, alpha * (hits as f32 * 0.25));
                }
            }
        }
    }

    // --- Crisp vector media player icons ---

    pub fn icon_play(&mut self, cx: f32, cy: f32, size: f32, color: Rgb) {
        let h = size * 0.55;
        let w = size * 0.48;
        self.fill_triangle(
            (cx - w * 0.42, cy - h),
            (cx - w * 0.42, cy + h),
            (cx + w * 0.75, cy),
            color,
            1.0,
        );
    }

    pub fn icon_pause(&mut self, cx: f32, cy: f32, size: f32, color: Rgb) {
        let bw = size * 0.26;
        let bh = size * 0.88;
        let gap = size * 0.22;
        self.fill_round_rect(Rect::new(cx - gap * 0.5 - bw, cy - bh * 0.5, bw, bh), 2.0, color, 1.0);
        self.fill_round_rect(Rect::new(cx + gap * 0.5, cy - bh * 0.5, bw, bh), 2.0, color, 1.0);
    }

    pub fn icon_prev(&mut self, cx: f32, cy: f32, size: f32, color: Rgb) {
        let bw = (size * 0.16).max(2.0);
        let h = size * 0.76;
        self.fill_round_rect(Rect::new(cx - size * 0.45, cy - h * 0.5, bw, h), 1.5, color, 1.0);
        self.fill_triangle(
            (cx + size * 0.42, cy - h * 0.5),
            (cx + size * 0.42, cy + h * 0.5),
            (cx - size * 0.25, cy),
            color,
            1.0,
        );
    }

    pub fn icon_next(&mut self, cx: f32, cy: f32, size: f32, color: Rgb) {
        let bw = (size * 0.16).max(2.0);
        let h = size * 0.76;
        self.fill_round_rect(
            Rect::new(cx + size * 0.45 - bw, cy - h * 0.5, bw, h),
            1.5,
            color,
            1.0,
        );
        self.fill_triangle(
            (cx - size * 0.42, cy - h * 0.5),
            (cx - size * 0.42, cy + h * 0.5),
            (cx + size * 0.25, cy),
            color,
            1.0,
        );
    }

    pub fn icon_stop(&mut self, cx: f32, cy: f32, size: f32, color: Rgb) {
        let s = size * 0.68;
        self.fill_round_rect(Rect::new(cx - s * 0.5, cy - s * 0.5, s, s), 2.5, color, 1.0);
    }

    pub fn icon_volume(&mut self, cx: f32, cy: f32, size: f32, muted: bool, color: Rgb) {
        let s = size * 0.5;
        self.fill_round_rect(
            Rect::new(cx - s * 0.85, cy - s * 0.35, s * 0.5, s * 0.7),
            1.2,
            color,
            1.0,
        );
        self.fill_triangle(
            (cx - s * 0.45, cy - s * 0.32),
            (cx - s * 0.45, cy + s * 0.32),
            (cx + s * 0.12, cy - s * 0.85),
            color,
            1.0,
        );
        self.fill_triangle(
            (cx - s * 0.45, cy + s * 0.32),
            (cx + s * 0.12, cy - s * 0.85),
            (cx + s * 0.12, cy + s * 0.85),
            color,
            1.0,
        );
        if muted {
            self.draw_line(
                cx + s * 0.32,
                cy - s * 0.42,
                cx + s * 0.92,
                cy + s * 0.42,
                1.8,
                color,
                1.0,
            );
            self.draw_line(
                cx + s * 0.92,
                cy - s * 0.42,
                cx + s * 0.32,
                cy + s * 0.42,
                1.8,
                color,
                1.0,
            );
        } else {
            self.draw_line(
                cx + s * 0.4,
                cy - s * 0.35,
                cx + s * 0.52,
                cy,
                1.6,
                color,
                0.9,
            );
            self.draw_line(
                cx + s * 0.52,
                cy,
                cx + s * 0.4,
                cy + s * 0.35,
                1.6,
                color,
                0.9,
            );
            self.draw_line(
                cx + s * 0.75,
                cy - s * 0.62,
                cx + s * 0.92,
                cy,
                1.6,
                color,
                0.7,
            );
            self.draw_line(
                cx + s * 0.92,
                cy,
                cx + s * 0.75,
                cy + s * 0.62,
                1.6,
                color,
                0.7,
            );
        }
    }

    pub fn icon_playlist(&mut self, cx: f32, cy: f32, size: f32, color: Rgb) {
        let w = size * 0.9;
        for dy in [-size * 0.28, 0.0, size * 0.28] {
            self.fill_round_rect(
                Rect::new(cx - w * 0.5, cy + dy - 1.0, w, 2.0),
                1.0,
                color,
                1.0,
            );
        }
    }

    pub fn icon_folder(&mut self, cx: f32, cy: f32, size: f32, color: Rgb) {
        let w = size * 0.95;
        let h = size * 0.68;
        self.fill_round_rect(
            Rect::new(cx - w * 0.5, cy - h * 0.5, w * 0.42, h * 0.36),
            2.0,
            color,
            1.0,
        );
        self.stroke_round_rect(
            Rect::new(cx - w * 0.5, cy - h * 0.32, w, h * 0.85),
            2.5,
            1.8,
            color,
            1.0,
        );
    }

    pub fn icon_fullscreen(&mut self, cx: f32, cy: f32, size: f32, color: Rgb) {
        let h = size * 0.44;
        let l = size * 0.22;
        let t = 1.8;
        // Top-left
        self.draw_line(cx - h, cy - h, cx - h + l, cy - h, t, color, 1.0);
        self.draw_line(cx - h, cy - h, cx - h, cy - h + l, t, color, 1.0);
        // Top-right
        self.draw_line(cx + h, cy - h, cx + h - l, cy - h, t, color, 1.0);
        self.draw_line(cx + h, cy - h, cx + h, cy - h + l, t, color, 1.0);
        // Bottom-left
        self.draw_line(cx - h, cy + h, cx - h + l, cy + h, t, color, 1.0);
        self.draw_line(cx - h, cy + h, cx - h, cy + h - l, t, color, 1.0);
        // Bottom-right
        self.draw_line(cx + h, cy + h, cx + h - l, cy + h, t, color, 1.0);
        self.draw_line(cx + h, cy + h, cx + h, cy + h - l, t, color, 1.0);
    }
}

pub fn lerp_rgb(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    Rgb {
        r: (a.r as f32 + (b.r as f32 - a.r as f32) * t) as u8,
        g: (a.g as f32 + (b.g as f32 - a.g as f32) * t) as u8,
        b: (a.b as f32 + (b.b as f32 - a.b as f32) * t) as u8,
    }
}

fn point_in_tri(px: f32, py: f32, a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> bool {
    let d1 = sign(px, py, a, b);
    let d2 = sign(px, py, b, c);
    let d3 = sign(px, py, c, a);
    let has_neg = (d1 < 0.0) || (d2 < 0.0) || (d3 < 0.0);
    let has_pos = (d1 > 0.0) || (d2 > 0.0) || (d3 > 0.0);
    !(has_neg && has_pos)
}

#[inline]
fn sign(px: f32, py: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    (px - b.0) * (a.1 - b.1) - (a.0 - b.0) * (py - b.1)
}
