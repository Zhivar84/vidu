use super::*;
use ProAction::*;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Category {
    File,
    Playback,
    Sound,
    Picture,
    Color,
    Subtitle,
    Display,
    Settings,
    Help,
}
use self::Category as Group;
const SECTIONS: &[(Group, &str)] = &[
    (Group::File, "فایل و فهرست پخش"),
    (Group::Playback, "پخش"),
    (Group::Sound, "صدا"),
    (Group::Picture, "تصویر"),
    (Group::Color, "رنگ و فیلترها"),
    (Group::Subtitle, "زیرنویس"),
    (Group::Display, "نمایش"),
    (Group::Settings, "تنظیمات"),
    (Group::Help, "راهنما و نسخه"),
];
#[derive(Default)]
pub(super) struct Menu {
    pub(super) section: Option<Group>,
    pub(super) anchor: Option<(f32, f32)>,
    index: usize,
}
impl Menu {
    pub(super) fn enter(&mut self, section: Option<Group>) {
        self.index = if section.is_none() {
            SECTIONS
                .iter()
                .position(|(g, _)| Some(*g) == self.section)
                .unwrap_or(0)
        } else {
            1
        };
        self.section = section;
    }
    pub(super) fn step(&mut self, l: &Layout, next: bool) {
        let n = l.pro_items.len();
        for _ in 0..n {
            self.index = (self.index + if next { 1 } else { n - 1 }) % n;
            if l.pro_items[self.index].4 {
                break;
            }
        }
    }
    pub(super) fn arrange(&mut self, l: &mut Layout, w: f32, h: f32, y: f32) {
        let count = l.pro_items.len();
        let width = 300f32.min(w - 16.);
        let step = ((h - 74.) / count as f32).clamp(23., 38.);
        let visible = count.min(((h - 58.) / step) as usize).max(1);
        let height = visible as f32 * step + 48.;
        let (ax, ay) = self.anchor.unwrap_or((16., y - height - 8.));
        let x = ax.clamp(8., (w - width - 8.).max(8.));
        let top = ay.clamp(8., (h - height - 8.).max(8.));
        l.popup_rect = Rect::new(x, top, width, height);
        l.menu_title = self
            .section
            .and_then(|g| SECTIONS.iter().find(|(k, _)| *k == g))
            .map_or("ویدو", |(_, t)| *t)
            .into();
        self.index = self.index.min(count - 1);
        let start = (self.index + 1).saturating_sub(visible);
        l.focus = l.pro_items.get(self.index).filter(|r| r.4).map(|r| r.1);
        for (i, row) in l.pro_items.iter_mut().skip(start).take(visible).enumerate() {
            row.0 = Rect::new(x + 6., top + 40. + i as f32 * step, width - 12., step - 1.);
        }
    }
}
impl ViduApp {
    pub(super) fn menu_rows(&self) -> Vec<(Rect, ProAction, String, bool, bool)> {
        let mut rows = Vec::new();
        let mut push = |a, t, on, enabled| rows.push((Rect::default(), a, t, on, enabled));
        let Some(group) = self.menu.section else {
            for &(g, title) in SECTIONS {
                push(ProAction::Section(g), title.into(), false, true)
            }
            push(Exit, "خروج".into(), false, true);
            return rows;
        };
        push(Back, "بازگشت".into(), false, true);
        let s = &self.player.snapshot;
        let is_native = self.player.is_native_engine();
        let km = if self.player.config.keymap == KeymapMode::Mpv {
            "mpv"
        } else {
            "کلاسیک"
        };
        let mut entries: Vec<(ProAction, String, bool, bool)> = vec![
            (ProAction::OpenFile, "باز کردن فایل".into(), false, true),
            (ProAction::OpenUrl, "باز کردن لینک".into(), false, true),
            (
                ProAction::ToggleDrawer,
                "فهرست پخش".into(),
                self.show_drawer,
                true,
            ),
            (
                ProAction::UpdateSettings,
                "به‌روزرسانی".into(),
                self.updater.snapshot.available.is_some(),
                true,
            ),
            (
                ProAction::Keymap,
                format!("کلیدها: {km}"),
                self.player.config.keymap == KeymapMode::Mpv,
                true,
            ),
            (
                ProAction::Aspect,
                format!("نسبت: {}", s.aspect_ratio.label_fa()),
                s.aspect_ratio != vidu_core::AspectRatio::Auto,
                true,
            ),
            (
                ProAction::Hwdec,
                format!(
                    "دیکدر: {}",
                    s.hwdec_active.as_deref().unwrap_or(s.hwdec_mode.label_en())
                ),
                s.hwdec_mode != vidu_core::HwdecMode::Software,
                true,
            ),
            (
                ProAction::AudioEq,
                format!("اکولایزر: {}", s.audio_eq.label_fa()),
                !matches!(s.audio_eq, vidu_core::AudioEqPreset::Off),
                true,
            ),
            (
                ProAction::AudioChannels,
                format!("کانال: {}", s.audio_channels.label_fa()),
                s.audio_channels != vidu_core::AudioChannels::Auto,
                true,
            ),
            (
                ProAction::PitchCorrection,
                format!(
                    "تصحیح صدا: {}",
                    if s.pitch_correction {
                        "روشن"
                    } else {
                        "خاموش"
                    }
                ),
                s.pitch_correction,
                true,
            ),
            (
                ProAction::SubVisibility,
                format!(
                    "زیرنویس: {}",
                    if s.sub_style.visible {
                        "روشن"
                    } else {
                        "مخفی"
                    }
                ),
                s.sub_style.visible,
                true,
            ),
            (
                ProAction::SubScaleDown,
                format!("زیرنویس − ({:.1}x)", s.sub_style.scale),
                false,
                true,
            ),
            (
                ProAction::SubScaleUp,
                format!("زیرنویس + ({:.1}x)", s.sub_style.scale),
                false,
                true,
            ),
            (
                ProAction::SubDelayDown,
                format!("تأخیر زیرنویس − ({:+.1}s)", s.sub_style.delay_secs),
                false,
                true,
            ),
            (
                ProAction::SubDelayUp,
                format!("تأخیر زیرنویس + ({:+.1}s)", s.sub_style.delay_secs),
                false,
                true,
            ),
            (
                ProAction::AudioDelayDown,
                format!("تأخیر صدا − ({:+.1}s)", s.audio_delay_secs),
                false,
                true,
            ),
            (
                ProAction::AudioDelayUp,
                format!("تأخیر صدا + ({:+.1}s)", s.audio_delay_secs),
                false,
                true,
            ),
            (
                ProAction::Rotate,
                format!("چرخش: {}°", s.video_rotate),
                s.video_rotate != 0,
                true,
            ),
            (
                ProAction::HFlip,
                format!(
                    "آینه افقی: {}",
                    if s.video_hflip {
                        "روشن"
                    } else {
                        "خاموش"
                    }
                ),
                s.video_hflip,
                true,
            ),
            (
                ProAction::AbLoop,
                if s.ab_loop.is_active() {
                    "حلقه A–B: فعال".into()
                } else {
                    "حلقه A–B".into()
                },
                s.ab_loop.a.is_some(),
                true,
            ),
            (
                ProAction::AlwaysOnTop,
                format!("همیشه رو: {}", if s.ontop { "روشن" } else { "خاموش" }),
                s.ontop,
                true,
            ),
            (
                ProAction::SleepTimer,
                match s.sleep_remaining_secs {
                    Some(r) => format!("خواب: {}m", (r + 59) / 60),
                    None => "تایمر خواب".into(),
                },
                s.sleep_remaining_secs.is_some(),
                true,
            ),
            (
                ProAction::BrightnessUp,
                format!("افزایش روشنایی ({:+})", s.video_color.brightness),
                s.video_color.brightness != 0,
                true,
            ),
            (
                ProAction::ContrastUp,
                format!("افزایش کنتراست ({:+})", s.video_color.contrast),
                s.video_color.contrast != 0,
                true,
            ),
            (
                ProAction::SaturationUp,
                format!("افزایش اشباع ({:+})", s.video_color.saturation),
                s.video_color.saturation != 0,
                true,
            ),
            (
                ProAction::Screenshot,
                "گرفتن عکس از فیلم".into(),
                false,
                true,
            ),
            (
                ProAction::ResetColor,
                "بازنشانی رنگ و زوم".into(),
                false,
                true,
            ),
            (
                ProAction::Deinterlace,
                "Deinterlace (غیرفعال در بومی)".into(),
                s.deinterlace,
                !is_native,
            ),
            (
                ProAction::Deband,
                "Deband (غیرفعال در بومی)".into(),
                s.deband,
                !is_native,
            ),
            (
                ProAction::ToneMapping,
                "HDR Tone-map (غیرفعال در بومی)".into(),
                s.tone_mapping != vidu_core::ToneMapping::Auto,
                !is_native,
            ),
        ];

        let loaded = s.source.is_some();
        entries.extend([
            (
                Pause,
                "پخش یا مکث".into(),
                s.status == PlaybackStatus::Paused,
                loaded,
            ),
            (Speed, format!("سرعت پخش  {:.2}×", s.speed), false, loaded),
            (
                Repeat,
                format!(
                    "تکرار  {}",
                    match self.player.playlist.repeat {
                        vidu_core::RepeatMode::One => "همین فایل",
                        vidu_core::RepeatMode::All => "همه",
                        _ => "خاموش",
                    }
                ),
                false,
                loaded,
            ),
            (Shuffle, "پخش تصادفی".into(), s.shuffle, loaded),
            (Previous, "فایل قبلی".into(), false, loaded),
            (Next, "فایل بعدی".into(), false, loaded),
            (ChapterPrev, "فصل قبل".into(), false, !s.chapters.is_empty()),
            (ChapterNext, "فصل بعد".into(), false, !s.chapters.is_empty()),
            (Stop, "توقف".into(), false, loaded),
            (AudioTracks, "انتخاب صدای فیلم".into(), false, loaded),
            (Mute, "بی‌صدا".into(), s.muted, loaded),
            (Subs, "انتخاب زیرنویس".into(), false, loaded),
            (AddSub, "افزودن زیرنویس از فایل".into(), false, loaded),
            (Stats, "آمار پخش".into(), self.show_stats, true),
            (Fullscreen, "تمام‌صفحه".into(), self.fullscreen, true),
            (
                Memory,
                format!("حافظه  {}", s.profile.label_fa()),
                false,
                true,
            ),
            (
                AudioOnly,
                "فقط صدا".into(),
                self.player.config.audio_only_mode,
                true,
            ),
            #[cfg(windows)]
            (Defaults, "پخش‌کنندهٔ پیش‌فرض ویندوز".into(), false, true),
            (Darker, "کاهش روشنایی".into(), false, true),
            (ContrastDown, "کاهش کنتراست".into(), false, true),
            (SaturationDown, "کاهش اشباع".into(), false, true),
            (ZoomIn, "بزرگ‌نمایی".into(), false, true),
            (ZoomOut, "کوچک‌نمایی".into(), false, true),
            (
                About,
                format!("دربارهٔ ویدو  {}", env!("CARGO_PKG_VERSION")),
                false,
                true,
            ),
            (Releases, "تاریخچهٔ نسخه‌ها".into(), false, true),
        ]);
        let actions: &[ProAction] = match group {
            Group::File => &[OpenFile, OpenUrl, ToggleDrawer],
            Group::Playback => &[
                Pause,
                Speed,
                Repeat,
                Shuffle,
                Previous,
                Next,
                ChapterPrev,
                ChapterNext,
                AbLoop,
                Stop,
            ],
            Group::Picture => &[Aspect, ZoomIn, ZoomOut, Rotate, HFlip, Hwdec],
            Group::Color => &[
                BrightnessUp,
                Darker,
                ContrastUp,
                ContrastDown,
                SaturationUp,
                SaturationDown,
                ResetColor,
                Deinterlace,
                Deband,
                ToneMapping,
            ],
            Group::Subtitle => &[
                Subs,
                AddSub,
                SubVisibility,
                SubScaleUp,
                SubScaleDown,
                SubDelayDown,
                SubDelayUp,
            ],
            Group::Sound => &[
                AudioTracks,
                Mute,
                AudioEq,
                AudioChannels,
                PitchCorrection,
                AudioDelayDown,
                AudioDelayUp,
            ],
            Group::Display => &[Fullscreen, AlwaysOnTop, Screenshot, Stats],
            Group::Settings => &[
                Memory,
                AudioOnly,
                Keymap,
                SleepTimer,
                #[cfg(windows)]
                Defaults,
                UpdateSettings,
            ],
            Group::Help => &[About, Releases],
        };
        for &a in actions {
            if let Some((_, t, on, en)) = entries.iter().find(|e| e.0 == a) {
                push(a, t.clone(), *on, *en);
            }
        }
        rows
    }
}
pub(super) fn icon(c: &mut Canvas<'_>, x: f32, y: f32) {
    for (i, pixel) in include_bytes!("../../../../assets/icons/menu.rgba")
        .chunks_exact(4)
        .enumerate()
    {
        c.blend_px(
            x as i32 + (i % 24) as i32,
            y as i32 + (i / 24) as i32,
            Rgb {
                r: pixel[0],
                g: pixel[1],
                b: pixel[2],
            },
            pixel[3] as f32 / 255.,
        );
    }
}
pub(super) fn draw(l: &Layout, hover: HitTarget, text: &mut TextRenderer, c: &mut Canvas<'_>) {
    let p = l.popup_rect;
    c.fill_round_rect(p, 15., BG_PANEL, 0.98);
    c.stroke_round_rect(p, 15., 1., BORDER_STRONG, 1.);
    text.draw_text_rtl(
        c,
        &l.menu_title,
        p.x + 16.,
        p.y + 9.,
        p.w - 32.,
        15.,
        ACCENT_CYAN,
    );
    icon(c, p.x + 12., p.y + 6.);
    text.draw_text(c, "VIDU", p.x + 42., p.y + 11., 65., 12., TEXT_MUTED, false);
    c.fill_rect(
        Rect::new(p.x + 14., p.y + 35., p.w - 28., 1.),
        BORDER_STRONG,
        1.,
    );
    for (r, a, t, on, en) in &l.pro_items {
        if r.w <= 0. {
            continue;
        }
        let hot = if let HitTarget::ProActionItem(v) = hover {
            v == *a
        } else {
            l.focus == Some(*a)
        };
        let color = if !en {
            TEXT_MUTED
        } else if *a == Exit {
            ACCENT_RED
        } else if *on {
            ACCENT_CYAN
        } else {
            TEXT_PRIMARY
        };
        if hot {
            c.fill_round_rect(*r, 8., BG_SURFACE_ACTIVE, 1.)
        }
        let y = r.center_y();
        let x = r.right() - 18.;
        let mut pad = 13.;
        match a {
            ProAction::Section(g) => {
                pad = 40.;
                let ink = if hot { ACCENT_CYAN } else { TEXT_SECONDARY };
                match g {
                    Group::File => c.icon_folder(x, y, 16., ink),
                    Group::Playback => c.icon_play(x, y, 13., ink),
                    Group::Sound => c.icon_volume(x, y, 15., false, ink),
                    Group::Display => c.icon_fullscreen(x, y, 15., ink),
                    Group::Subtitle | Group::Picture => {
                        c.stroke_round_rect(Rect::new(x - 8., y - 6., 16., 12.), 3., 1.5, ink, 1.);
                        if *g == Group::Subtitle {
                            c.fill_rect(Rect::new(x - 5., y + 2., 10., 1.5), ink, 1.);
                        } else {
                            c.icon_play(x, y, 6., ink);
                        }
                    }
                    Group::Color => {
                        for (i, cl) in [ACCENT_CYAN, ACCENT_BLUE, ACCENT_VIOLET].iter().enumerate()
                        {
                            c.fill_circle(x - 5. + 5. * i as f32, y, 3.8, *cl, 1.)
                        }
                    }
                    Group::Settings => {
                        for i in [-1., 1.] {
                            c.fill_rect(Rect::new(x - 7., y + i * 4. - 1., 14., 1.5), ink, 1.);
                            c.fill_circle(x + 3. * i, y + i * 4., 2.6, ink, 1.);
                        }
                    }
                    Group::Help => {
                        c.stroke_round_rect(Rect::new(x - 8., y - 8., 16., 16.), 8., 1.5, ink, 1.);
                        text.draw_text(c, "i", x - 5., y - 8., 10., 12., ink, true);
                    }
                }
                for dy in [-4., 4.] {
                    c.draw_line(r.x + 18., y + dy, r.x + 14., y, 1.5, ink, 1.);
                }
            }
            _ => {
                let hint = match a {
                    Back => "Esc",
                    Pause => "Space",
                    Fullscreen => "F11",
                    OpenFile => "O",
                    OpenUrl => "U",
                    Screenshot => "F12",
                    ToggleDrawer => "Ctrl+P",
                    _ => "",
                };
                if *on {
                    c.fill_circle(r.x + 11., y, 3., ACCENT_CYAN, 1.);
                }
                text.draw_text(c, hint, r.x + 19., y - 7., 60., 11., TEXT_SECONDARY, false);
            }
        }
        text.draw_text_rtl(c, t, r.x + 36., y - 10., r.w - pad - 36., 14., color);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menu_stays_inside_window() {
        for (w, h) in [(560., 360.), (1920., 1080.), (3840., 2160.)] {
            let mut m = Menu {
                anchor: Some((w, h)),
                ..Default::default()
            };
            let mut l = Layout::default();
            l.pro_items = vec![(Rect::default(), Exit, String::new(), false, true); 11];
            m.arrange(&mut l, w, h, 0.);
            assert!(l.popup_rect.right() <= w && l.popup_rect.bottom() <= h);
            assert!(
                l.pro_items
                    .iter()
                    .all(|(r, ..)| r.w > 0. && r.bottom() <= h)
            );
            m.step(&l, false);
            assert_eq!(m.index, 10);
        }
    }
}
