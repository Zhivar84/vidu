//! Interactive UI state, layout, hit-testing, and rendering for Vidu Desktop.

use crate::canvas::{Canvas, Rect};
use crate::platform::{open_media_dialog, read_clipboard_text, VideoHost};
use crate::text::TextRenderer;
use crate::theme::*;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};
use vidu_core::{
    format_timestamp, MemoryProfile, PlaybackStatus, RepeatMode, ScreenshotMode, TrackKind,
    ViduConfig, ViduPlayer,
};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Fullscreen, Window, WindowLevel};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActivePopup {
    None,
    AudioTracks,
    SubTracks,
    UrlInput,
    ProControls,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProAction {
    Aspect,
    Hwdec,
    AudioEq,
    SubScaleDown,
    SubScaleUp,
    SubDelayDown,
    SubDelayUp,
    AudioDelayDown,
    AudioDelayUp,
    Rotate,
    HFlip,
    Deinterlace,
    Deband,
    ToneMapping,
    AudioChannels,
    PitchCorrection,
    SubVisibility,
    BrightnessUp,
    ContrastUp,
    SaturationUp,
    AlwaysOnTop,
    AbLoop,
    SleepTimer,
    Screenshot,
    ResetColor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HitTarget {
    None,
    OpenBtn,
    UrlBtn,
    ProBtn,
    ProfilePill,
    AudioOnlyPill,
    PlaylistToggle,
    PlaylistClear,
    PlaylistRemove(usize),
    SeekBar,
    PrevBtn,
    PlayPauseBtn,
    NextBtn,
    StopBtn,
    MuteBtn,
    VolBar,
    SpeedBtn,
    AudioTrackBtn,
    SubTrackBtn,
    FullscreenBtn,
    RepeatBtn,
    PlaylistItem(usize),
    PopupItem(Option<i64>),
    ProActionItem(ProAction),
    UrlSubmit,
    UrlCancel,
    UrlPaste,
}

#[derive(Default)]
struct Layout {
    header: Rect,
    controls: Rect,
    stage: Rect,
    drawer: Rect,
    open_btn: Rect,
    url_btn: Rect,
    pro_btn: Rect,
    profile_pill: Rect,
    audio_only_pill: Rect,
    playlist_btn: Rect,
    playlist_clear_btn: Rect,
    seekbar: Rect,
    prev_btn: Rect,
    play_btn: Rect,
    next_btn: Rect,
    stop_btn: Rect,
    mute_btn: Rect,
    volbar: Rect,
    speed_btn: Rect,
    audio_btn: Rect,
    sub_btn: Rect,
    fs_btn: Rect,
    repeat_btn: Rect,
    popup_rect: Rect,
    popup_items: Vec<(Rect, Option<i64>, String, bool)>,
    pro_items: Vec<(Rect, ProAction, String, bool)>,
    drawer_items: Vec<(Rect, Rect, usize)>,
    url_modal: Rect,
    url_submit_btn: Rect,
    url_cancel_btn: Rect,
    url_paste_btn: Rect,
    hud_visible: bool,
}

pub struct ViduApp {
    pub window: Rc<Window>,
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
    text: TextRenderer,
    pub player: ViduPlayer,
    video_host: Option<VideoHost>,
    layout: Layout,
    cursor: (f32, f32),
    hover: HitTarget,
    modifiers: ModifiersState,
    dragging_seek: bool,
    dragging_vol: bool,
    show_drawer: bool,
    show_stats: bool,
    popup: ActivePopup,
    url_buffer: String,
    fullscreen: bool,
    last_interaction: Instant,
    last_stage_click: Option<Instant>,
    started_at: Instant,
    toast: Option<(String, Instant)>,
    pub wants_exit: bool,
}

impl ViduApp {
    pub fn new(window: Rc<Window>, initial_files: Vec<String>, force_mock: bool) -> Self {
        let context = softbuffer::Context::new(Rc::clone(&window))
            .expect("failed to initialize softbuffer context");
        let surface = softbuffer::Surface::new(&context, Rc::clone(&window))
            .expect("failed to create softbuffer surface");

        let config = ViduConfig::load_or_default(None);

        // Create native child HWND FIRST and pass it to libmpv BEFORE mpv_initialize()!
        let video_host = if !force_mock {
            VideoHost::create(&window)
        } else {
            None
        };
        let initial_wid = video_host.as_ref().and_then(|h| h.raw_handle());
        let mut player = ViduPlayer::new_with_window(config, force_mock, initial_wid);

        for file in initial_files {
            let _ = player.enqueue(file, true);
        }

        let toast_msg = if player.is_real_engine() {
            "libmpv فعال است — آماده پخش همه فرمت‌ها".to_string()
        } else {
            "حالت پیش‌نمایش فعال است (برای پخش واقعی، libmpv-2.dll را کنار فایل اجرایی قرار دهید)"
                .to_string()
        };

        Self {
            window,
            surface,
            text: TextRenderer::new(),
            player,
            video_host,
            layout: Layout::default(),
            cursor: (-1.0, -1.0),
            hover: HitTarget::None,
            modifiers: ModifiersState::empty(),
            dragging_seek: false,
            dragging_vol: false,
            show_drawer: true,
            show_stats: false,
            popup: ActivePopup::None,
            url_buffer: String::new(),
            fullscreen: false,
            last_interaction: Instant::now(),
            last_stage_click: None,
            started_at: Instant::now(),
            toast: Some((toast_msg, Instant::now() + Duration::from_secs(7))),
            wants_exit: false,
        }
    }

    pub fn tick(&mut self) {
        let _ = self.player.poll_events();
        if let Some((_, expiry)) = &self.toast {
            if Instant::now() >= *expiry {
                self.toast = None;
            }
        }
    }

    pub fn show_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now() + Duration::from_secs(3)));
    }

    pub fn open_source(&mut self, source: String) {
        let trimmed = source.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        match self.player.enqueue(trimmed.clone(), true) {
            Ok(idx) => {
                if self.player.snapshot.status != PlaybackStatus::Playing {
                    let _ = self.player.play_index(idx);
                }
                if let Some(pos) = self.player.resume_position_for(&trimmed) {
                    let _ = self.player.seek_absolute(pos);
                    self.show_toast(format!(
                        "ادامه پخش از {}: {}",
                        format_timestamp(pos),
                        vidu_core::display_title(&trimmed)
                    ));
                } else {
                    self.show_toast(format!("بارگذاری: {}", vidu_core::display_title(&trimmed)));
                }
            }
            Err(e) => self.show_toast(format!("خطا: {e}")),
        }
    }

    pub fn open_file_path(&mut self, path: PathBuf) {
        self.open_source(path.to_string_lossy().into_owned());
    }

    fn hud_should_be_visible(&self) -> bool {
        if !self.fullscreen || self.popup != ActivePopup::None || self.dragging_seek {
            return true;
        }
        if self.player.snapshot.status != PlaybackStatus::Playing {
            return true;
        }
        self.last_interaction.elapsed() < Duration::from_secs(3)
    }

    pub fn handle_window_event(&mut self, event: WindowEvent) -> bool {
        match event {
            WindowEvent::CloseRequested => {
                let _ = self.player.save_state();
                self.wants_exit = true;
                false
            }
            WindowEvent::Resized(_) => true,
            WindowEvent::ModifiersChanged(mods) => {
                self.modifiers = mods.state();
                false
            }
            WindowEvent::DroppedFile(path) => {
                self.last_interaction = Instant::now();
                self.open_file_path(path);
                true
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.last_interaction = Instant::now();
                self.cursor = (position.x as f32, position.y as f32);
                if self.dragging_seek {
                    self.scrub_seek(self.cursor.0);
                } else if self.dragging_vol {
                    self.scrub_vol(self.cursor.0);
                }
                self.hover = self.hit_test(self.cursor.0, self.cursor.1);
                true
            }
            WindowEvent::CursorLeft { .. } => {
                self.hover = HitTarget::None;
                true
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                self.last_interaction = Instant::now();
                match state {
                    ElementState::Pressed => {
                        let target = self.hit_test(self.cursor.0, self.cursor.1);
                        self.handle_click(target);
                    }
                    ElementState::Released => {
                        self.dragging_seek = false;
                        self.dragging_vol = false;
                    }
                }
                true
            }
            WindowEvent::MouseWheel { delta, .. } => {
                self.last_interaction = Instant::now();
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => (p.y / 24.0) as f32,
                };
                if lines.abs() > 0.01 {
                    let _ = self
                        .player
                        .set_volume(self.player.snapshot.volume + lines as f64 * 5.0);
                }
                true
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                self.last_interaction = Instant::now();
                self.handle_key(&event.logical_key, event.text.as_deref());
                true
            }
            WindowEvent::RedrawRequested => {
                self.render();
                false
            }
            _ => false,
        }
    }

    fn handle_key(&mut self, key: &Key, text: Option<&str>) {
        // Dedicated modal keyboard handling when entering a stream URL.
        if self.popup == ActivePopup::UrlInput {
            match key {
                Key::Named(NamedKey::Escape) => {
                    self.popup = ActivePopup::None;
                }
                Key::Named(NamedKey::Enter) => {
                    let url = self.url_buffer.trim().to_string();
                    self.url_buffer.clear();
                    self.popup = ActivePopup::None;
                    if !url.is_empty() {
                        self.open_source(url);
                    }
                }
                Key::Named(NamedKey::Backspace) => {
                    self.url_buffer.pop();
                }
                Key::Character(c)
                    if self.modifiers.control_key() && c.eq_ignore_ascii_case("v") =>
                {
                    if let Some(clip) = read_clipboard_text() {
                        self.url_buffer.push_str(clip.trim());
                    }
                }
                _ => {
                    if let Some(t) = text {
                        for ch in t.chars() {
                            if !ch.is_control() && self.url_buffer.len() < 1024 {
                                self.url_buffer.push(ch);
                            }
                        }
                    }
                }
            }
            return;
        }

        let ctrl = self.modifiers.control_key();
        let shift = self.modifiers.shift_key();
        let seek_step = if shift { 30.0 } else { 5.0 };

        match key {
            Key::Named(NamedKey::Space) => {
                let _ = self.player.toggle_pause();
            }
            Key::Named(NamedKey::ArrowRight) => {
                let _ = self.player.seek_relative(seek_step);
            }
            Key::Named(NamedKey::ArrowLeft) => {
                let _ = self.player.seek_relative(-seek_step);
            }
            Key::Named(NamedKey::ArrowUp) => {
                let _ = self.player.set_volume(self.player.snapshot.volume + 5.0);
            }
            Key::Named(NamedKey::ArrowDown) => {
                let _ = self.player.set_volume(self.player.snapshot.volume - 5.0);
            }
            Key::Named(NamedKey::Escape) => {
                if self.popup != ActivePopup::None {
                    self.popup = ActivePopup::None;
                } else if self.fullscreen {
                    self.toggle_fullscreen();
                }
            }
            Key::Named(NamedKey::F11) => self.toggle_fullscreen(),
            Key::Named(NamedKey::F12) => self.capture_screenshot(),
            Key::Named(NamedKey::PageDown) => {
                if let Ok(Some(ch)) = self.player.next_chapter() {
                    self.show_toast(format!("فصل {}: {}", ch.index + 1, ch.title));
                }
            }
            Key::Named(NamedKey::PageUp) => {
                if let Ok(Some(ch)) = self.player.prev_chapter() {
                    self.show_toast(format!("فصل {}: {}", ch.index + 1, ch.title));
                }
            }
            Key::Character(c) => match c.to_ascii_lowercase().as_str() {
                "v" if ctrl => {
                    if let Some(clip) = read_clipboard_text() {
                        let trimmed = clip.trim().to_string();
                        if !trimmed.is_empty() {
                            self.open_source(trimmed);
                        }
                    }
                }
                "s" if ctrl => self.capture_screenshot(),
                "q" => {
                    let _ = self.player.save_state();
                    self.wants_exit = true;
                }
                "i" => {
                    self.show_stats = !self.show_stats;
                }
                "e" => {
                    self.popup = if self.popup == ActivePopup::ProControls {
                        ActivePopup::None
                    } else {
                        ActivePopup::ProControls
                    };
                }
                "v" => {
                    if shift {
                        if let Ok(vis) = self.player.toggle_sub_visibility() {
                            self.show_toast(if vis { "نمایش زیرنویس: روشن" } else { "نمایش زیرنویس: مخفی" });
                        }
                    } else if let Ok(a) = self.player.cycle_aspect_ratio() {
                        self.show_toast(format!("نسبت تصویر: {}", a.label_fa()));
                    }
                }
                "h" => {
                    if shift {
                        if let Ok(f) = self.player.toggle_hflip() {
                            self.show_toast(if f { "آینه افقی: روشن" } else { "آینه افقی: خاموش" });
                        }
                    } else if let Ok(h) = self.player.cycle_hwdec_mode() {
                        self.show_toast(format!("دیکدر: {}", h.label_fa()));
                    }
                }
                "c" => {
                    if let Ok(tm) = self.player.cycle_tone_mapping() {
                        self.show_toast(format!("Tone-mapping HDR: {}", tm.label_fa()));
                    }
                }
                "n" => {
                    if let Ok(on) = self.player.toggle_deband() {
                        self.show_toast(if on { "Deband: فعال" } else { "Deband: خاموش" });
                    }
                }
                "g" => {
                    if let Ok(eq) = self.player.cycle_audio_eq() {
                        self.show_toast(format!("اکولایزر: {}", eq.label_fa()));
                    }
                }
                "b" => {
                    if let Ok(msg) = self.player.cycle_ab_loop() {
                        self.show_toast(msg);
                    }
                }
                "t" => {
                    let ontop = self.player.toggle_ontop();
                    self.window.set_window_level(if ontop {
                        WindowLevel::AlwaysOnTop
                    } else {
                        WindowLevel::Normal
                    });
                    self.show_toast(if ontop {
                        "همیشه رو: فعال"
                    } else {
                        "همیشه رو: خاموش"
                    });
                }
                "d" => {
                    if let Ok(on) = self.player.toggle_deinterlace() {
                        self.show_toast(if on {
                            "Deinterlace: فعال"
                        } else {
                            "Deinterlace: خاموش"
                        });
                    }
                }
                "z" => {
                    if shift {
                        if let Ok(v) = self.player.adjust_sub_scale(-0.1) {
                            self.show_toast(format!("اندازه زیرنویس: {v:.1}x"));
                        }
                    } else if let Ok(v) = self.player.adjust_sub_delay(-0.1) {
                        self.show_toast(format!("تاخیر زیرنویس: {v:+.1}s"));
                    }
                }
                "x" => {
                    if shift {
                        if let Ok(v) = self.player.adjust_sub_scale(0.1) {
                            self.show_toast(format!("اندازه زیرنویس: {v:.1}x"));
                        }
                    } else if let Ok(v) = self.player.adjust_sub_delay(0.1) {
                        self.show_toast(format!("تاخیر زیرنویس: {v:+.1}s"));
                    }
                }
                "=" | "+" => {
                    if let Ok(z) = self.player.adjust_video_zoom(0.1) {
                        self.show_toast(format!("بزرگنمایی: {z:+.1}"));
                    }
                }
                "-" => {
                    if let Ok(z) = self.player.adjust_video_zoom(-0.1) {
                        self.show_toast(format!("بزرگنمایی: {z:+.1}"));
                    }
                }
                "." => {
                    let _ = self.player.frame_step(true);
                }
                "," => {
                    let _ = self.player.frame_step(false);
                }
                "u" => {
                    self.url_buffer.clear();
                    self.popup = ActivePopup::UrlInput;
                }
                "k" => {
                    let _ = self.player.toggle_pause();
                }
                "m" => {
                    let _ = self.player.toggle_mute();
                }
                "f" => self.toggle_fullscreen(),
                "p" => self.show_drawer = !self.show_drawer,
                "o" => {
                    if let Some(path) = open_media_dialog() {
                        self.open_file_path(path);
                    }
                }
                "s" => {
                    if let Ok(id) = self.player.cycle_subtitle_track() {
                        self.show_toast(match id {
                            Some(i) => format!("زیرنویس: ترک #{i}"),
                            None => "زیرنویس: خاموش".into(),
                        });
                    }
                }
                "a" => {
                    if let Ok(Some(i)) = self.player.cycle_audio_track() {
                        self.show_toast(format!("صدا: ترک #{i}"));
                    }
                }
                "l" => {
                    if let Ok(p) = self.player.cycle_profile() {
                        self.show_toast(format!(
                            "پروفایل رم: {} (~{} MiB)",
                            p.label_fa(),
                            p.cache_budget_mib()
                        ));
                    }
                }
                "r" => {
                    let mode = self.player.toggle_repeat();
                    self.show_toast(mode.label_fa());
                }
                "[" => {
                    let _ = self.player.set_speed(self.player.snapshot.speed - 0.25);
                }
                "]" => {
                    let _ = self.player.set_speed(self.player.snapshot.speed + 0.25);
                }
                _ => {}
            },
            _ => {}
        }
    }

    fn capture_screenshot(&mut self) {
        match self.player.take_screenshot(ScreenshotMode::Subtitles) {
            Ok(path) => self.show_toast(format!("اسکرین‌شات ذخیره شد: {}", path.display())),
            Err(e) => self.show_toast(format!("خطا در اسکرین‌شات: {e}")),
        }
    }

    fn run_pro_action(&mut self, action: ProAction) {
        match action {
            ProAction::Aspect => {
                if let Ok(a) = self.player.cycle_aspect_ratio() {
                    self.show_toast(format!("نسبت تصویر: {}", a.label_fa()));
                }
            }
            ProAction::Hwdec => {
                if let Ok(h) = self.player.cycle_hwdec_mode() {
                    self.show_toast(format!("دیکدر: {}", h.label_fa()));
                }
            }
            ProAction::AudioEq => {
                if let Ok(eq) = self.player.cycle_audio_eq() {
                    self.show_toast(format!("اکولایزر: {}", eq.label_fa()));
                }
            }
            ProAction::SubScaleDown => {
                if let Ok(v) = self.player.adjust_sub_scale(-0.1) {
                    self.show_toast(format!("اندازه زیرنویس: {v:.1}x"));
                }
            }
            ProAction::SubScaleUp => {
                if let Ok(v) = self.player.adjust_sub_scale(0.1) {
                    self.show_toast(format!("اندازه زیرنویس: {v:.1}x"));
                }
            }
            ProAction::SubDelayDown => {
                if let Ok(v) = self.player.adjust_sub_delay(-0.5) {
                    self.show_toast(format!("تاخیر زیرنویس: {v:+.1}s"));
                }
            }
            ProAction::SubDelayUp => {
                if let Ok(v) = self.player.adjust_sub_delay(0.5) {
                    self.show_toast(format!("تاخیر زیرنویس: {v:+.1}s"));
                }
            }
            ProAction::AudioDelayDown => {
                let next = self.player.snapshot.audio_delay_secs - 0.1;
                if let Ok(()) = self.player.set_audio_delay(next) {
                    self.show_toast(format!("تاخیر صدا: {next:+.1}s"));
                }
            }
            ProAction::AudioDelayUp => {
                let next = self.player.snapshot.audio_delay_secs + 0.1;
                if let Ok(()) = self.player.set_audio_delay(next) {
                    self.show_toast(format!("تاخیر صدا: {next:+.1}s"));
                }
            }
            ProAction::Rotate => {
                if let Ok(deg) = self.player.cycle_video_rotate() {
                    self.show_toast(format!("چرخش تصویر: {deg}°"));
                }
            }
            ProAction::HFlip => {
                if let Ok(f) = self.player.toggle_hflip() {
                    self.show_toast(if f { "آینه افقی: روشن" } else { "آینه افقی: خاموش" });
                }
            }
            ProAction::Deinterlace => {
                if let Ok(on) = self.player.toggle_deinterlace() {
                    self.show_toast(if on {
                        "Deinterlace: فعال"
                    } else {
                        "Deinterlace: خاموش"
                    });
                }
            }
            ProAction::Deband => {
                if let Ok(on) = self.player.toggle_deband() {
                    self.show_toast(if on { "Deband: فعال" } else { "Deband: خاموش" });
                }
            }
            ProAction::ToneMapping => {
                if let Ok(tm) = self.player.cycle_tone_mapping() {
                    self.show_toast(format!("HDR Tone-map: {}", tm.label_fa()));
                }
            }
            ProAction::AudioChannels => {
                if let Ok(ch) = self.player.cycle_audio_channels() {
                    self.show_toast(format!("کانال صدا: {}", ch.label_fa()));
                }
            }
            ProAction::PitchCorrection => {
                if let Ok(on) = self.player.toggle_pitch_correction() {
                    self.show_toast(if on { "تصحیح زیر و بمی صدا: روشن" } else { "تصحیح زیر و بمی صدا: خاموش" });
                }
            }
            ProAction::SubVisibility => {
                if let Ok(vis) = self.player.toggle_sub_visibility() {
                    self.show_toast(if vis { "نمایش زیرنویس: روشن" } else { "نمایش زیرنویس: مخفی" });
                }
            }
            ProAction::BrightnessUp => {
                if let Ok(b) = self.player.adjust_brightness(5) {
                    self.show_toast(format!("روشنایی: {b:+}"));
                }
            }
            ProAction::ContrastUp => {
                if let Ok(c) = self.player.adjust_contrast(5) {
                    self.show_toast(format!("کنتراست: {c:+}"));
                }
            }
            ProAction::SaturationUp => {
                if let Ok(s) = self.player.adjust_saturation(5) {
                    self.show_toast(format!("اشباع رنگ: {s:+}"));
                }
            }
            ProAction::AlwaysOnTop => {
                let ontop = self.player.toggle_ontop();
                self.window.set_window_level(if ontop {
                    WindowLevel::AlwaysOnTop
                } else {
                    WindowLevel::Normal
                });
                self.show_toast(if ontop {
                    "همیشه رو: فعال"
                } else {
                    "همیشه رو: خاموش"
                });
            }
            ProAction::AbLoop => {
                if let Ok(msg) = self.player.cycle_ab_loop() {
                    self.show_toast(msg);
                }
            }
            ProAction::SleepTimer => {
                let mins = self.player.cycle_sleep_timer();
                if mins == 0 {
                    self.show_toast("تایمر خواب خاموش شد");
                } else {
                    self.show_toast(format!("تایمر خواب: {mins} دقیقه"));
                }
            }
            ProAction::Screenshot => self.capture_screenshot(),
            ProAction::ResetColor => {
                let _ = self.player.reset_video_color();
                let _ = self.player.adjust_video_zoom(-self.player.snapshot.video_zoom);
                self.show_toast("تنظیمات رنگ و زوم بازنشانی شد");
            }
        }
    }

    fn toggle_fullscreen(&mut self) {
        self.fullscreen = !self.fullscreen;
        if self.fullscreen {
            self.window.set_fullscreen(Some(Fullscreen::Borderless(None)));
        } else {
            self.window.set_fullscreen(None);
        }
        self.last_interaction = Instant::now();
    }

    fn handle_click(&mut self, target: HitTarget) {
        match target {
            HitTarget::ProActionItem(act) => {
                self.run_pro_action(act);
            }
            HitTarget::ProBtn => {
                self.popup = if self.popup == ActivePopup::ProControls {
                    ActivePopup::None
                } else {
                    ActivePopup::ProControls
                };
            }
            HitTarget::UrlSubmit => {
                let url = self.url_buffer.trim().to_string();
                self.url_buffer.clear();
                self.popup = ActivePopup::None;
                if !url.is_empty() {
                    self.open_source(url);
                }
            }
            HitTarget::UrlCancel => {
                self.popup = ActivePopup::None;
            }
            HitTarget::UrlPaste => {
                if let Some(clip) = read_clipboard_text() {
                    self.url_buffer = clip.trim().to_string();
                }
            }
            HitTarget::PopupItem(id) => {
                match self.popup {
                    ActivePopup::AudioTracks => {
                        let _ = self.player.select_audio_track(id);
                    }
                    ActivePopup::SubTracks => {
                        let _ = self.player.select_subtitle_track(id);
                    }
                    _ => {}
                }
                self.popup = ActivePopup::None;
            }
            HitTarget::OpenBtn => {
                self.popup = ActivePopup::None;
                if let Some(path) = open_media_dialog() {
                    self.open_file_path(path);
                }
            }
            HitTarget::UrlBtn => {
                self.url_buffer.clear();
                self.popup = if self.popup == ActivePopup::UrlInput {
                    ActivePopup::None
                } else {
                    ActivePopup::UrlInput
                };
            }
            HitTarget::ProfilePill => {
                if let Ok(p) = self.player.cycle_profile() {
                    self.show_toast(format!(
                        "پروفایل حافظه: {} (~{} MiB)",
                        p.label_fa(),
                        p.cache_budget_mib()
                    ));
                }
            }
            HitTarget::AudioOnlyPill => {
                let next = !self.player.snapshot.audio_only;
                let _ = self.player.set_audio_only(next);
                self.show_toast(if next {
                    "حالت فقط-صوت فعال شد (آزادسازی خروجی ویدیو و GPU)"
                } else {
                    "حالت ویدیو + صوت فعال شد"
                });
            }
            HitTarget::PlaylistToggle => {
                self.show_drawer = !self.show_drawer;
            }
            HitTarget::PlaylistClear => {
                self.player.clear_playlist();
                self.show_toast("لیست پخش پاک شد");
            }
            HitTarget::PlaylistRemove(idx) => {
                self.player.remove_playlist_item(idx);
            }
            HitTarget::SeekBar => {
                self.dragging_seek = true;
                self.scrub_seek(self.cursor.0);
            }
            HitTarget::VolBar => {
                self.dragging_vol = true;
                self.scrub_vol(self.cursor.0);
            }
            HitTarget::PrevBtn => {
                let _ = self.player.prev();
            }
            HitTarget::PlayPauseBtn => {
                let _ = self.player.toggle_pause();
            }
            HitTarget::NextBtn => {
                let _ = self.player.next();
            }
            HitTarget::StopBtn => {
                let _ = self.player.stop();
            }
            HitTarget::MuteBtn => {
                let _ = self.player.toggle_mute();
            }
            HitTarget::SpeedBtn => {
                if let Ok(s) = self.player.cycle_speed() {
                    self.show_toast(format!("سرعت پخش: {s:.2}x"));
                }
            }
            HitTarget::AudioTrackBtn => {
                self.popup = if self.popup == ActivePopup::AudioTracks {
                    ActivePopup::None
                } else {
                    ActivePopup::AudioTracks
                };
            }
            HitTarget::SubTrackBtn => {
                self.popup = if self.popup == ActivePopup::SubTracks {
                    ActivePopup::None
                } else {
                    ActivePopup::SubTracks
                };
            }
            HitTarget::FullscreenBtn => self.toggle_fullscreen(),
            HitTarget::RepeatBtn => {
                let mode = self.player.toggle_repeat();
                self.show_toast(mode.label_fa());
            }
            HitTarget::PlaylistItem(idx) => {
                let _ = self.player.play_index(idx);
            }
            HitTarget::None => {
                if self.popup != ActivePopup::None {
                    self.popup = ActivePopup::None;
                    return;
                }
                if self.layout.stage.contains(self.cursor.0, self.cursor.1) {
                    let now = Instant::now();
                    if let Some(prev) = self.last_stage_click {
                        if now.duration_since(prev) <= Duration::from_millis(320) {
                            self.last_stage_click = None;
                            self.toggle_fullscreen();
                            return;
                        }
                    }
                    self.last_stage_click = Some(now);
                    if self.player.snapshot.source.is_some() {
                        let _ = self.player.toggle_pause();
                    } else if let Some(path) = open_media_dialog() {
                        self.open_file_path(path);
                    }
                }
            }
        }
    }

    fn scrub_seek(&mut self, px: f32) {
        let dur = self.player.snapshot.duration_secs;
        if dur <= 0.0 || self.layout.seekbar.w <= 1.0 {
            return;
        }
        let ratio = ((px - self.layout.seekbar.x) / self.layout.seekbar.w).clamp(0.0, 1.0);
        let _ = self.player.seek_absolute(ratio as f64 * dur);
    }

    fn scrub_vol(&mut self, px: f32) {
        if self.layout.volbar.w <= 1.0 {
            return;
        }
        let ratio = ((px - self.layout.volbar.x) / self.layout.volbar.w).clamp(0.0, 1.0);
        let _ = self.player.set_volume(ratio as f64 * 120.0);
    }

    fn compute_layout(&mut self, w: f32, h: f32) {
        let hud_visible = self.hud_should_be_visible();
        self.layout.hud_visible = hud_visible;

        let drawer_w = if hud_visible && self.show_drawer && w >= 760.0 {
            DRAWER_WIDTH
        } else {
            0.0
        };
        let header_h = if hud_visible { HEADER_HEIGHT } else { 0.0 };
        let ctrl_h = if hud_visible { CONTROLS_HEIGHT } else { 0.0 };

        // RTL (راست‌چین) layout: playlist drawer docked on the LEFT, brand anchored on the RIGHT.
        self.layout.header = Rect::new(0.0, 0.0, w, header_h);
        self.layout.controls = Rect::new(0.0, h - ctrl_h, w, ctrl_h);
        self.layout.drawer = Rect::new(
            0.0,
            header_h,
            drawer_w,
            (h - header_h - ctrl_h).max(0.0),
        );
        self.layout.stage = Rect::new(
            drawer_w,
            header_h,
            (w - drawer_w).max(0.0),
            (h - header_h - ctrl_h).max(0.0),
        );

        // Header action pills anchored on the LEFT side (flowing right-to-left opposite the brand mark on the RIGHT).
        if hud_visible {
            let py = 10.0;
            let ph = 32.0;
            self.layout.playlist_btn = Rect::new(14.0, py, 34.0, ph);
            self.layout.open_btn = Rect::new(56.0, py, 86.0, ph);
            self.layout.url_btn = Rect::new(150.0, py, 58.0, ph);
            self.layout.pro_btn = Rect::new(216.0, py, 58.0, ph);
            self.layout.audio_only_pill = Rect::new(282.0, py, 94.0, ph);
            self.layout.profile_pill = Rect::new(384.0, py, 124.0, ph);

            // Seekbar
            let pad = 24.0;
            self.layout.seekbar =
                Rect::new(pad, self.layout.controls.y + 12.0, (w - pad * 2.0).max(10.0), 18.0);

            // Transport center
            let cy = self.layout.controls.y + 66.0;
            let cx = w * 0.5;
            self.layout.play_btn = Rect::new(cx - 24.0, cy - 24.0, 48.0, 48.0);
            self.layout.prev_btn = Rect::new(cx - 72.0, cy - 18.0, 36.0, 36.0);
            self.layout.next_btn = Rect::new(cx + 36.0, cy - 18.0, 36.0, 36.0);
            self.layout.stop_btn = Rect::new(cx - 116.0, cy - 18.0, 36.0, 36.0);
            self.layout.repeat_btn = Rect::new(cx + 80.0, cy - 18.0, 42.0, 36.0);

            // Volume left
            self.layout.mute_btn = Rect::new(20.0, cy - 16.0, 32.0, 32.0);
            self.layout.volbar = Rect::new(58.0, cy - 10.0, 92.0, 20.0);

            // Right utility cluster
            self.layout.fs_btn = Rect::new(w - 52.0, cy - 17.0, 34.0, 34.0);
            self.layout.sub_btn = Rect::new(w - 98.0, cy - 17.0, 40.0, 34.0);
            self.layout.audio_btn = Rect::new(w - 150.0, cy - 17.0, 46.0, 34.0);
            self.layout.speed_btn = Rect::new(w - 208.0, cy - 17.0, 52.0, 34.0);
        } else {
            self.layout.playlist_btn = Rect::default();
            self.layout.open_btn = Rect::default();
            self.layout.url_btn = Rect::default();
            self.layout.pro_btn = Rect::default();
            self.layout.audio_only_pill = Rect::default();
            self.layout.profile_pill = Rect::default();
            self.layout.seekbar = Rect::default();
            self.layout.play_btn = Rect::default();
            self.layout.prev_btn = Rect::default();
            self.layout.next_btn = Rect::default();
            self.layout.stop_btn = Rect::default();
            self.layout.repeat_btn = Rect::default();
            self.layout.mute_btn = Rect::default();
            self.layout.volbar = Rect::default();
            self.layout.fs_btn = Rect::default();
            self.layout.sub_btn = Rect::default();
            self.layout.audio_btn = Rect::default();
            self.layout.speed_btn = Rect::default();
        }

        // Drawer rows + clear button (RTL: clear button on LEFT of drawer header, remove `×` on LEFT of row)
        self.layout.drawer_items.clear();
        self.layout.playlist_clear_btn = Rect::default();
        if drawer_w > 0.0 {
            self.layout.playlist_clear_btn =
                Rect::new(self.layout.drawer.x + 12.0, self.layout.drawer.y + 8.0, 66.0, 26.0);
            let mut iy = self.layout.drawer.y + 48.0;
            for idx in 0..self.player.playlist.len() {
                if iy + 48.0 > self.layout.drawer.bottom() - 8.0 {
                    break;
                }
                let row = Rect::new(self.layout.drawer.x + 10.0, iy, drawer_w - 20.0, 44.0);
                let rm = Rect::new(row.x + 6.0, row.center_y() - 12.0, 24.0, 24.0);
                self.layout.drawer_items.push((row, rm, idx));
                iy += 48.0;
            }
        }

        // Popups / URL input modal
        self.layout.popup_items.clear();
        self.layout.pro_items.clear();
        self.layout.popup_rect = Rect::default();
        self.layout.url_modal = Rect::default();
        self.layout.url_submit_btn = Rect::default();
        self.layout.url_cancel_btn = Rect::default();
        self.layout.url_paste_btn = Rect::default();

        if self.popup == ActivePopup::ProControls && hud_visible {
            let s = &self.player.snapshot;
            let entries: Vec<(ProAction, String, bool)> = vec![
                (ProAction::Aspect, format!("نسبت تصویر: {}", s.aspect_ratio.label_fa()), s.aspect_ratio != vidu_core::AspectRatio::Auto),
                (ProAction::Hwdec, format!("دیکدر: {}", s.hwdec_mode.label_en()), s.hwdec_mode != vidu_core::HwdecMode::Software),
                (ProAction::AudioEq, format!("اکولایزر: {}", s.audio_eq.label_fa()), !matches!(s.audio_eq, vidu_core::AudioEqPreset::Off)),
                (ProAction::AudioChannels, format!("کانال صدا: {}", s.audio_channels.label_fa()), s.audio_channels != vidu_core::AudioChannels::Auto),
                (ProAction::PitchCorrection, format!("تصحیح صدا: {}", if s.pitch_correction { "روشن" } else { "خاموش" }), s.pitch_correction),
                (ProAction::AbLoop, if s.ab_loop.is_active() { "حلقه A–B: فعال".into() } else { "حلقه A–B: ثبت/تغییر".into() }, s.ab_loop.a.is_some()),
                (ProAction::SubVisibility, format!("نمایش زیرنویس: {}", if s.sub_style.visible { "روشن" } else { "مخفی" }), s.sub_style.visible),
                (ProAction::SubScaleDown, format!("زیرنویس − ({:.1}x)", s.sub_style.scale), false),
                (ProAction::SubScaleUp, format!("زیرنویس + ({:.1}x)", s.sub_style.scale), false),
                (ProAction::SubDelayDown, format!("تاخیر زیرنویس −0.5s ({:+.1}s)", s.sub_style.delay_secs), s.sub_style.delay_secs.abs() > 0.05),
                (ProAction::SubDelayUp, format!("تاخیر زیرنویس +0.5s ({:+.1}s)", s.sub_style.delay_secs), s.sub_style.delay_secs.abs() > 0.05),
                (ProAction::AudioDelayDown, format!("تاخیر صدا −0.1s ({:+.1}s)", s.audio_delay_secs), s.audio_delay_secs.abs() > 0.05),
                (ProAction::AudioDelayUp, format!("تاخیر صدا +0.1s ({:+.1}s)", s.audio_delay_secs), s.audio_delay_secs.abs() > 0.05),
                (ProAction::Rotate, format!("چرخش: {}°", s.video_rotate), s.video_rotate != 0),
                (ProAction::HFlip, format!("آینه افقی: {}", if s.video_hflip { "روشن" } else { "خاموش" }), s.video_hflip),
                (ProAction::Deinterlace, format!("Deinterlace: {}", if s.deinterlace { "روشن" } else { "خاموش" }), s.deinterlace),
                (ProAction::Deband, format!("Deband: {}", if s.deband { "روشن" } else { "خاموش" }), s.deband),
                (ProAction::ToneMapping, format!("HDR: {}", s.tone_mapping.label_fa()), s.tone_mapping != vidu_core::ToneMapping::Auto),
                (ProAction::AlwaysOnTop, format!("همیشه رو: {}", if s.ontop { "روشن" } else { "خاموش" }), s.ontop),
                (ProAction::SleepTimer, match s.sleep_remaining_secs { Some(rem) => format!("تایمر خواب: {}m", (rem + 59) / 60), None => "تایمر خواب: خاموش".into() }, s.sleep_remaining_secs.is_some()),
                (ProAction::BrightnessUp, format!("روشنایی +5 ({:+})", s.video_color.brightness), s.video_color.brightness != 0),
                (ProAction::ContrastUp, format!("کنتراست +5 ({:+})", s.video_color.contrast), s.video_color.contrast != 0),
                (ProAction::SaturationUp, format!("اشباع +5 ({:+})", s.video_color.saturation), s.video_color.saturation != 0),
                (ProAction::Screenshot, "اسکرین‌شات PNG (F12)".into(), false),
                (ProAction::ResetColor, "بازنشانی رنگ و زوم".into(), false),
            ];
            let cols = 3usize;
            let rows = (entries.len() + cols - 1) / cols;
            let cell_w = 196.0;
            let cell_h = 33.0;
            let gap = 8.0;
            let pw = cols as f32 * cell_w + (cols as f32 + 1.0) * gap;
            let ph = rows as f32 * (cell_h + gap) + gap + 32.0;
            let px = (self.layout.pro_btn.center_x() - pw * 0.5).clamp(12.0, (w - pw - 12.0).max(12.0));
            let py = header_h + 10.0;
            self.layout.popup_rect = Rect::new(px, py, pw, ph);
            for (idx, (act, label, active)) in entries.into_iter().enumerate() {
                // Fill columns right-to-left for authentic Persian flow
                let col = (cols - 1 - (idx % cols)) as f32;
                let row = (idx / cols) as f32;
                let rx = px + gap + col * (cell_w + gap);
                let ry = py + 32.0 + gap + row * (cell_h + gap);
                self.layout.pro_items.push((Rect::new(rx, ry, cell_w, cell_h), act, label, active));
            }
        } else if self.popup == ActivePopup::UrlInput {
            let mw = (w - 64.0).clamp(320.0, 560.0);
            let mh = 166.0;
            let mx = (w - mw) * 0.5;
            let my = (h - mh) * 0.5;
            self.layout.url_modal = Rect::new(mx, my, mw, mh);
            self.layout.url_cancel_btn = Rect::new(mx + 18.0, my + mh - 48.0, 86.0, 32.0);
            self.layout.url_paste_btn = Rect::new(mx + 112.0, my + mh - 48.0, 96.0, 32.0);
            self.layout.url_submit_btn = Rect::new(mx + mw - 116.0, my + mh - 48.0, 98.0, 32.0);
        } else if matches!(self.popup, ActivePopup::AudioTracks | ActivePopup::SubTracks)
            && hud_visible
        {
            let (kind, anchor_right) = match self.popup {
                ActivePopup::AudioTracks => (TrackKind::Audio, self.layout.audio_btn.right()),
                ActivePopup::SubTracks => (TrackKind::Subtitle, self.layout.sub_btn.right()),
                _ => return,
            };
            let mut entries: Vec<(Option<i64>, String, bool)> = Vec::new();
            entries.push((
                None,
                if kind == TrackKind::Subtitle {
                    "خاموش (بدون زیرنویس)".into()
                } else {
                    "بی‌صدا (بدون ترک)".into()
                },
                if kind == TrackKind::Subtitle {
                    self.player.snapshot.selected_sub_track.is_none()
                } else {
                    self.player.snapshot.selected_audio_track.is_none()
                },
            ));
            for t in &self.player.snapshot.tracks {
                if t.kind == kind {
                    entries.push((Some(t.id), t.display_label(), t.selected));
                }
            }
            let pw = 256.0;
            let ph = 16.0 + entries.len() as f32 * 34.0;
            let px = (anchor_right - pw).clamp(12.0, (w - pw - 12.0).max(12.0));
            let py = (self.layout.controls.y - ph - 10.0).max(header_h + 8.0);
            self.layout.popup_rect = Rect::new(px, py, pw, ph);
            let mut ry = py + 8.0;
            for (id, label, selected) in entries {
                self.layout
                    .popup_items
                    .push((Rect::new(px + 8.0, ry, pw - 16.0, 30.0), id, label, selected));
                ry += 34.0;
            }
        }
    }

    fn hit_test(&self, px: f32, py: f32) -> HitTarget {
        if self.popup == ActivePopup::ProControls && self.layout.popup_rect.contains(px, py) {
            for (r, act, _, _) in &self.layout.pro_items {
                if r.contains(px, py) {
                    return HitTarget::ProActionItem(*act);
                }
            }
            return HitTarget::None;
        }
        if self.popup == ActivePopup::UrlInput {
            if self.layout.url_submit_btn.contains(px, py) {
                return HitTarget::UrlSubmit;
            }
            if self.layout.url_cancel_btn.contains(px, py) {
                return HitTarget::UrlCancel;
            }
            if self.layout.url_paste_btn.contains(px, py) {
                return HitTarget::UrlPaste;
            }
            return HitTarget::None;
        }
        if matches!(self.popup, ActivePopup::AudioTracks | ActivePopup::SubTracks)
            && self.layout.popup_rect.contains(px, py)
        {
            for (r, id, _, _) in &self.layout.popup_items {
                if r.contains(px, py) {
                    return HitTarget::PopupItem(*id);
                }
            }
            return HitTarget::None;
        }
        if self.layout.hud_visible {
            if self.layout.open_btn.contains(px, py) {
                return HitTarget::OpenBtn;
            }
            if self.layout.url_btn.contains(px, py) {
                return HitTarget::UrlBtn;
            }
            if self.layout.pro_btn.contains(px, py) {
                return HitTarget::ProBtn;
            }
            if self.layout.profile_pill.contains(px, py) {
                return HitTarget::ProfilePill;
            }
            if self.layout.audio_only_pill.contains(px, py) {
                return HitTarget::AudioOnlyPill;
            }
            if self.layout.playlist_btn.contains(px, py) {
                return HitTarget::PlaylistToggle;
            }
            if !self.player.playlist.is_empty() && self.layout.playlist_clear_btn.contains(px, py) {
                return HitTarget::PlaylistClear;
            }
            if self.layout.seekbar.contains(px, py) {
                return HitTarget::SeekBar;
            }
            if self.layout.play_btn.contains(px, py) {
                return HitTarget::PlayPauseBtn;
            }
            if self.layout.prev_btn.contains(px, py) {
                return HitTarget::PrevBtn;
            }
            if self.layout.next_btn.contains(px, py) {
                return HitTarget::NextBtn;
            }
            if self.layout.stop_btn.contains(px, py) {
                return HitTarget::StopBtn;
            }
            if self.layout.repeat_btn.contains(px, py) {
                return HitTarget::RepeatBtn;
            }
            if self.layout.mute_btn.contains(px, py) {
                return HitTarget::MuteBtn;
            }
            if self.layout.volbar.contains(px, py) {
                return HitTarget::VolBar;
            }
            if self.layout.speed_btn.contains(px, py) {
                return HitTarget::SpeedBtn;
            }
            if self.layout.audio_btn.contains(px, py) {
                return HitTarget::AudioTrackBtn;
            }
            if self.layout.sub_btn.contains(px, py) {
                return HitTarget::SubTrackBtn;
            }
            if self.layout.fs_btn.contains(px, py) {
                return HitTarget::FullscreenBtn;
            }
            for (row, rm, idx) in &self.layout.drawer_items {
                if rm.contains(px, py) {
                    return HitTarget::PlaylistRemove(*idx);
                }
                if row.contains(px, py) {
                    return HitTarget::PlaylistItem(*idx);
                }
            }
        }
        HitTarget::None
    }

    pub fn render(&mut self) {
        let size = self.window.inner_size();
        if size.width < 10 || size.height < 10 {
            return;
        }
        let w = size.width as f32;
        let h = size.height as f32;
        self.compute_layout(w, h);

        // Keep native libmpv child HWND cleanly hidden when overlays/popups are open,
        // and shrink stage during stats overlay so text stays readable over video.
        let show_native_video = self.player.is_real_engine()
            && self.player.snapshot.source.is_some()
            && !self.player.snapshot.audio_only
            && !self.player.snapshot.kind.is_audio_only()
            && self.popup == ActivePopup::None;
        if let Some(ref host) = self.video_host {
            host.set_bounds(
                self.layout.stage.x as i32,
                self.layout.stage.y as i32,
                self.layout.stage.w as i32,
                self.layout.stage.h as i32,
                show_native_video,
            );
        }

        let (Some(nw), Some(nh)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
        else {
            return;
        };
        if self.surface.resize(nw, nh).is_err() {
            return;
        }
        let Ok(mut buffer) = self.surface.buffer_mut() else {
            return;
        };

        let mut canvas = Canvas::new(&mut buffer, size.width as usize, size.height as usize);
        canvas.clear(BG_VOID);

        draw_stage(
            &self.player,
            &self.layout,
            self.started_at,
            &mut self.text,
            &mut canvas,
        );
        if self.layout.hud_visible {
            draw_header(
                &self.player,
                &self.layout,
                self.hover,
                self.show_drawer,
                &mut self.text,
                &mut canvas,
            );
            draw_drawer(
                &self.player,
                &self.layout,
                self.hover,
                &mut self.text,
                &mut canvas,
            );
            draw_controls(
                &self.player,
                &self.layout,
                self.hover,
                self.cursor,
                self.dragging_seek,
                self.popup,
                &mut self.text,
                &mut canvas,
            );
        }
        draw_popup(
            &self.layout,
            self.popup,
            self.hover,
            &self.url_buffer,
            &mut self.text,
            &mut canvas,
        );
        if self.show_stats {
            draw_stats_overlay(&self.player, &self.layout, &mut self.text, &mut canvas);
        }
        draw_toast(&self.toast, &self.layout, &mut self.text, &mut canvas);

        let _ = buffer.present();
    }
}

fn draw_stage(
    player: &ViduPlayer,
    layout: &Layout,
    started_at: Instant,
    text: &mut TextRenderer,
    canvas: &mut Canvas<'_>,
) {
    let stage = layout.stage;
    canvas.fill_vertical_gradient(stage, BG_STAGE, BG_VOID, 1.0);

    let cx = stage.center_x();
    let cy = stage.center_y();
    let snap = &player.snapshot;

    if snap.source.is_none() {
        canvas.fill_radial_glow(cx, cy - 28.0, 210.0, ACCENT_BLUE, 0.16);
        canvas.fill_radial_glow(cx + 42.0, cy - 42.0, 140.0, ACCENT_CYAN, 0.12);

        let badge = Rect::new(cx - 42.0, cy - 92.0, 84.0, 84.0);
        canvas.fill_round_rect_gradient(badge, 24.0, ACCENT_CYAN, ACCENT_BLUE, 1.0);
        canvas.icon_play(badge.center_x(), badge.center_y(), 34.0, BG_VOID);

        text.draw_text(
            canvas,
            "VIDU PLAYER",
            stage.x + 20.0,
            cy + 10.0,
            stage.w - 40.0,
            26.0,
            TEXT_PRIMARY,
            true,
        );
        text.draw_text(
            canvas,
            "فایل ویدیویی یا صوتی را اینجا بکشید و رها کنید — یا کلید U برای لینک استریم",
            stage.x + 24.0,
            cy + 46.0,
            stage.w - 48.0,
            15.0,
            TEXT_SECONDARY,
            true,
        );
        text.draw_text(
            canvas,
            "MKV • MP4 • WebM • HEVC • AV1 • FLAC • Opus • ASS/SRT • M3U8 • HLS/RTSP",
            stage.x + 24.0,
            cy + 78.0,
            stage.w - 48.0,
            12.5,
            TEXT_MUTED,
            true,
        );
        return;
    }

    let is_audio = snap.audio_only || snap.kind.is_audio_only();
    let t = started_at.elapsed().as_secs_f32();
    let playing = snap.status == PlaybackStatus::Playing;

    canvas.fill_radial_glow(
        cx,
        cy,
        240.0,
        if is_audio { ACCENT_CYAN } else { ACCENT_BLUE },
        if playing { 0.18 } else { 0.08 },
    );

    if is_audio {
        let bars = 26usize;
        let bw = 7.0;
        let gap = 5.0;
        let total_w = bars as f32 * (bw + gap) - gap;
        let start_x = cx - total_w * 0.5;
        for i in 0..bars {
            let phase = t * 3.8 + i as f32 * 0.42;
            let wave = if playing {
                0.22 + 0.78 * ((phase.sin() * 0.5 + 0.5) * ((phase * 0.61).cos() * 0.5 + 0.5))
            } else {
                0.16
            };
            let bh = 14.0 + wave * 92.0;
            let r = Rect::new(start_x + i as f32 * (bw + gap), cy - bh * 0.5 - 12.0, bw, bh);
            let col = crate::canvas::lerp_rgb(ACCENT_CYAN, ACCENT_BLUE, i as f32 / bars as f32);
            canvas.fill_round_rect(r, 3.5, col, 0.92);
        }
        text.draw_text(
            canvas,
            &snap.title,
            stage.x + 28.0,
            cy + 62.0,
            stage.w - 56.0,
            18.0,
            TEXT_PRIMARY,
            true,
        );
        text.draw_text(
            canvas,
            "حالت فقط-صوت — خروجی ویدیو و GPU آزاد است",
            stage.x + 28.0,
            cy + 92.0,
            stage.w - 56.0,
            13.0,
            ACCENT_GREEN,
            true,
        );
    } else if !player.is_real_engine() {
        let card_w = (stage.w * 0.74).clamp(280.0, 760.0);
        let card_h = (card_w * 0.5625).min((stage.h - 48.0).max(160.0));
        let card = Rect::new(cx - card_w * 0.5, cy - card_h * 0.5, card_w, card_h);
        canvas.fill_round_rect(card, 18.0, BG_PANEL, 0.92);
        canvas.stroke_round_rect(card, 18.0, 1.2, BORDER_STRONG, 0.9);
        canvas.fill_radial_glow(cx, cy - 16.0, card_h * 0.58, ACCENT_CYAN, 0.12);

        let res_label = if snap.video_width > 0 {
            format!(
                "{}×{}  •  {}  •  {}",
                snap.video_width,
                snap.video_height,
                snap.kind.label_fa(),
                snap.hwdec_active.as_deref().unwrap_or("software")
            )
        } else {
            snap.kind.label_fa().into()
        };
        text.draw_text(
            canvas,
            &snap.title,
            card.x + 24.0,
            card.center_y() - 30.0,
            card.w - 48.0,
            20.0,
            TEXT_PRIMARY,
            true,
        );
        text.draw_text(
            canvas,
            &res_label,
            card.x + 24.0,
            card.center_y() + 4.0,
            card.w - 48.0,
            13.5,
            ACCENT_CYAN,
            true,
        );
        text.draw_text(
            canvas,
            "پیش‌نمایش بدون libmpv — اسکریپت scripts/fetch-libmpv-windows.ps1 را اجرا کنید",
            card.x + 24.0,
            card.bottom() - 38.0,
            card.w - 48.0,
            12.0,
            ACCENT_AMBER,
            true,
        );
    }
}

fn draw_header(
    player: &ViduPlayer,
    layout: &Layout,
    hover: HitTarget,
    show_drawer: bool,
    text: &mut TextRenderer,
    canvas: &mut Canvas<'_>,
) {
    let h = layout.header;
    canvas.fill_rect(h, BG_PANEL, 0.98);
    canvas.fill_rect(Rect::new(0.0, h.bottom() - 1.0, h.w, 1.0), BORDER_SUBTLE, 1.0);

    // Brand mark + engine status dot anchored on the RIGHT (RTL Persian header)
    let logo = Rect::new(h.w - 44.0, 12.0, 28.0, 28.0);
    canvas.fill_round_rect_gradient(logo, 8.0, ACCENT_CYAN, ACCENT_BLUE, 1.0);
    canvas.icon_play(logo.center_x(), logo.center_y(), 12.0, BG_VOID);

    text.draw_text_rtl(canvas, "Vidu", h.w - 112.0, 15.0, 60.0, 16.0, TEXT_PRIMARY);

    let engine_color = if player.is_real_engine() {
        ACCENT_GREEN
    } else {
        ACCENT_AMBER
    };
    canvas.fill_circle(h.w - 110.0, 26.0, 4.0, engine_color, 1.0);
    let title_str = if player.snapshot.title.is_empty() {
        if player.is_real_engine() {
            "libmpv آماده"
        } else {
            "پیش‌نمایش"
        }
    } else {
        player.snapshot.title.as_str()
    };
    let title_left = layout.profile_pill.right() + 14.0;
    let title_max = (h.w - 126.0 - title_left).max(40.0);
    text.draw_text_rtl(
        canvas,
        title_str,
        title_left,
        17.0,
        title_max,
        13.0,
        TEXT_SECONDARY,
    );

    // Memory profile pill
    let profile = player.snapshot.profile;
    let prof_accent = match profile {
        MemoryProfile::LowRam => ACCENT_GREEN,
        MemoryProfile::Balanced => ACCENT_CYAN,
        MemoryProfile::HighQuality => ACCENT_VIOLET,
    };
    let prof_bg = if hover == HitTarget::ProfilePill {
        BG_SURFACE_HOVER
    } else {
        BG_PANEL_ALT
    };
    canvas.fill_round_rect(layout.profile_pill, 16.0, prof_bg, 1.0);
    canvas.stroke_round_rect(layout.profile_pill, 16.0, 1.0, prof_accent, 0.55);
    text.draw_text(
        canvas,
        &format!("{} ~{}MB", profile.label_fa(), profile.cache_budget_mib()),
        layout.profile_pill.x + 8.0,
        layout.profile_pill.y + 7.0,
        layout.profile_pill.w - 16.0,
        12.0,
        prof_accent,
        true,
    );

    // Audio-only toggle pill
    let ao = player.snapshot.audio_only;
    let ao_bg = if ao {
        BG_SURFACE_ACTIVE
    } else if hover == HitTarget::AudioOnlyPill {
        BG_SURFACE_HOVER
    } else {
        BG_PANEL_ALT
    };
    canvas.fill_round_rect(layout.audio_only_pill, 16.0, ao_bg, 1.0);
    canvas.stroke_round_rect(
        layout.audio_only_pill,
        16.0,
        1.0,
        if ao { ACCENT_CYAN } else { BORDER_SUBTLE },
        0.9,
    );
    text.draw_text(
        canvas,
        if ao { "فقط صوت ●" } else { "ویدیو / صوت" },
        layout.audio_only_pill.x + 6.0,
        layout.audio_only_pill.y + 7.0,
        layout.audio_only_pill.w - 12.0,
        12.0,
        if ao { ACCENT_CYAN } else { TEXT_SECONDARY },
        true,
    );

    let pro_bg = if hover == HitTarget::ProBtn {
        BG_SURFACE_HOVER
    } else {
        BG_PANEL_ALT
    };
    canvas.fill_round_rect(layout.pro_btn, 16.0, pro_bg, 1.0);
    canvas.stroke_round_rect(layout.pro_btn, 16.0, 1.0, BORDER_SUBTLE, 0.9);
    text.draw_text(
        canvas,
        "تنظیم",
        layout.pro_btn.x + 4.0,
        layout.pro_btn.y + 7.0,
        layout.pro_btn.w - 8.0,
        12.0,
        ACCENT_CYAN,
        true,
    );

    // URL stream button
    let url_bg = if hover == HitTarget::UrlBtn {
        BG_SURFACE_HOVER
    } else {
        BG_PANEL_ALT
    };
    canvas.fill_round_rect(layout.url_btn, 16.0, url_bg, 1.0);
    canvas.stroke_round_rect(layout.url_btn, 16.0, 1.0, BORDER_SUBTLE, 0.9);
    text.draw_text(
        canvas,
        "لینک",
        layout.url_btn.x + 4.0,
        layout.url_btn.y + 7.0,
        layout.url_btn.w - 8.0,
        12.0,
        TEXT_PRIMARY,
        true,
    );

    // Open file button
    let open_bg = if hover == HitTarget::OpenBtn {
        BG_SURFACE_HOVER
    } else {
        BG_PANEL_ALT
    };
    canvas.fill_round_rect(layout.open_btn, 16.0, open_bg, 1.0);
    canvas.stroke_round_rect(layout.open_btn, 16.0, 1.0, BORDER_STRONG, 0.9);
    canvas.icon_folder(
        layout.open_btn.x + 18.0,
        layout.open_btn.center_y(),
        12.5,
        TEXT_PRIMARY,
    );
    text.draw_text(
        canvas,
        "باز کردن",
        layout.open_btn.x + 28.0,
        layout.open_btn.y + 7.0,
        52.0,
        12.0,
        TEXT_PRIMARY,
        true,
    );

    // Playlist drawer toggle button
    let pl_bg = if show_drawer || hover == HitTarget::PlaylistToggle {
        BG_SURFACE_ACTIVE
    } else {
        BG_PANEL_ALT
    };
    canvas.fill_round_rect(layout.playlist_btn, 10.0, pl_bg, 1.0);
    canvas.icon_playlist(
        layout.playlist_btn.center_x(),
        layout.playlist_btn.center_y(),
        14.0,
        if show_drawer { ACCENT_CYAN } else { TEXT_PRIMARY },
    );
}

fn draw_drawer(
    player: &ViduPlayer,
    layout: &Layout,
    hover: HitTarget,
    text: &mut TextRenderer,
    canvas: &mut Canvas<'_>,
) {
    if layout.drawer.w <= 1.0 {
        return;
    }
    let d = layout.drawer;
    canvas.fill_rect(d, BG_PANEL, 0.96);
    // Border on the RIGHT edge of the left-docked RTL drawer
    canvas.fill_rect(Rect::new(d.right() - 1.0, d.y, 1.0, d.h), BORDER_SUBTLE, 1.0);

    text.draw_text_rtl(
        canvas,
        &format!("لیست پخش ({})", player.playlist.len()),
        d.x + 86.0,
        d.y + 12.0,
        d.w - 102.0,
        14.0,
        TEXT_PRIMARY,
    );

    if !player.playlist.is_empty() {
        let clr_bg = if hover == HitTarget::PlaylistClear {
            BG_SURFACE_HOVER
        } else {
            BG_PANEL_ALT
        };
        canvas.fill_round_rect(layout.playlist_clear_btn, 8.0, clr_bg, 1.0);
        canvas.stroke_round_rect(layout.playlist_clear_btn, 8.0, 1.0, BORDER_SUBTLE, 0.9);
        text.draw_text(
            canvas,
            "پاک کردن",
            layout.playlist_clear_btn.x + 2.0,
            layout.playlist_clear_btn.y + 5.0,
            layout.playlist_clear_btn.w - 4.0,
            10.5,
            TEXT_SECONDARY,
            true,
        );
    }

    canvas.fill_rect(
        Rect::new(d.x + 12.0, d.y + 40.0, d.w - 24.0, 1.0),
        BORDER_SUBTLE,
        0.9,
    );

    if player.playlist.is_empty() {
        text.draw_text(
            canvas,
            "هنوز فایلی اضافه نشده است",
            d.x + 16.0,
            d.y + 64.0,
            d.w - 32.0,
            12.5,
            TEXT_MUTED,
            true,
        );
        return;
    }

    let current_idx = player.playlist.current_index();
    for (r, rm, idx) in &layout.drawer_items {
        let Some(item) = player.playlist.items().get(*idx) else {
            continue;
        };
        let is_cur = Some(*idx) == current_idx;
        let is_hov = hover == HitTarget::PlaylistItem(*idx) || hover == HitTarget::PlaylistRemove(*idx);
        let bg = if is_cur {
            BG_SURFACE_ACTIVE
        } else if is_hov {
            BG_SURFACE_HOVER
        } else {
            BG_PANEL_ALT
        };
        canvas.fill_round_rect(*r, 10.0, bg, 1.0);
        if is_cur {
            // RTL: active indicator bar on the RIGHT edge
            canvas.fill_round_rect(
                Rect::new(r.right() - 6.0, r.y + 9.0, 3.0, r.h - 18.0),
                1.5,
                ACCENT_CYAN,
                1.0,
            );
        }
        text.draw_text_rtl(
            canvas,
            &item.title,
            r.x + 34.0,
            r.y + 6.0,
            r.w - 48.0,
            12.5,
            if is_cur { TEXT_PRIMARY } else { TEXT_SECONDARY },
        );
        text.draw_text_rtl(
            canvas,
            item.kind.label_fa(),
            r.x + 34.0,
            r.y + 24.0,
            r.w - 48.0,
            11.0,
            if is_cur { ACCENT_CYAN } else { TEXT_MUTED },
        );
        if is_hov {
            let rm_col = if hover == HitTarget::PlaylistRemove(*idx) {
                ACCENT_RED
            } else {
                TEXT_MUTED
            };
            let cx = rm.center_x();
            let cy = rm.center_y();
            canvas.draw_line(cx - 4.0, cy - 4.0, cx + 4.0, cy + 4.0, 1.6, rm_col, 1.0);
            canvas.draw_line(cx + 4.0, cy - 4.0, cx - 4.0, cy + 4.0, 1.6, rm_col, 1.0);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_controls(
    player: &ViduPlayer,
    layout: &Layout,
    hover: HitTarget,
    cursor: (f32, f32),
    dragging_seek: bool,
    popup: ActivePopup,
    text: &mut TextRenderer,
    canvas: &mut Canvas<'_>,
) {
    let ctrl = layout.controls;
    canvas.fill_rect(ctrl, BG_PANEL, 0.99);
    canvas.fill_rect(Rect::new(0.0, ctrl.y, ctrl.w, 1.0), BORDER_SUBTLE, 1.0);

    let snap = &player.snapshot;
    let sb = layout.seekbar;
    let track_y = sb.center_y() - 2.5;
    let track_h = if hover == HitTarget::SeekBar || dragging_seek {
        7.0
    } else {
        5.0
    };
    let track_r = Rect::new(sb.x, track_y - (track_h - 5.0) * 0.5, sb.w, track_h);
    canvas.fill_round_rect(track_r, track_h * 0.5, BORDER_STRONG, 0.9);

    let buf_w = (sb.w * snap.buffered_progress() as f32).max(0.0);
    if buf_w > 1.0 {
        canvas.fill_round_rect(
            Rect::new(track_r.x, track_r.y, buf_w, track_h),
            track_h * 0.5,
            TEXT_MUTED,
            0.45,
        );
    }

    let prog = snap.progress() as f32;
    let fill_w = (sb.w * prog).max(0.0);
    if fill_w > 1.0 {
        canvas.fill_round_rect_gradient(
            Rect::new(track_r.x, track_r.y, fill_w, track_h),
            track_h * 0.5,
            ACCENT_CYAN,
            ACCENT_BLUE,
            1.0,
        );
    }

    let knob_x = sb.x + fill_w;
    if hover == HitTarget::SeekBar || dragging_seek || prog > 0.0 {
        let kr = if hover == HitTarget::SeekBar || dragging_seek {
            7.5
        } else {
            5.5
        };
        canvas.fill_circle(knob_x, track_r.center_y(), kr, TEXT_PRIMARY, 1.0);
    }

    if hover == HitTarget::SeekBar && snap.duration_secs > 0.0 {
        let ratio = ((cursor.0 - sb.x) / sb.w).clamp(0.0, 1.0);
        let ts = format_timestamp(ratio as f64 * snap.duration_secs);
        let tw = 56.0;
        let tx = (cursor.0 - tw * 0.5).clamp(8.0, ctrl.w - tw - 8.0);
        let tr = Rect::new(tx, sb.y - 28.0, tw, 22.0);
        canvas.fill_round_rect(tr, 6.0, BG_SURFACE_ACTIVE, 0.98);
        text.draw_text(
            canvas,
            &ts,
            tr.x + 2.0,
            tr.y + 3.0,
            tr.w - 4.0,
            11.5,
            TEXT_PRIMARY,
            true,
        );
    }

    let pos_txt = format_timestamp(snap.position_secs);
    let dur_txt = format_timestamp(snap.duration_secs);
    text.draw_text(
        canvas,
        &pos_txt,
        sb.x,
        sb.bottom() + 2.0,
        80.0,
        11.5,
        TEXT_SECONDARY,
        false,
    );
    text.draw_text(
        canvas,
        &dur_txt,
        sb.right() - 62.0,
        sb.bottom() + 2.0,
        62.0,
        11.5,
        TEXT_MUTED,
        true,
    );

    draw_icon_btn(canvas, layout.stop_btn, hover == HitTarget::StopBtn);
    canvas.icon_stop(
        layout.stop_btn.center_x(),
        layout.stop_btn.center_y(),
        13.0,
        TEXT_SECONDARY,
    );

    draw_icon_btn(canvas, layout.prev_btn, hover == HitTarget::PrevBtn);
    canvas.icon_prev(
        layout.prev_btn.center_x(),
        layout.prev_btn.center_y(),
        15.0,
        TEXT_PRIMARY,
    );

    canvas.fill_circle_gradient(
        layout.play_btn.center_x(),
        layout.play_btn.center_y(),
        24.0,
        ACCENT_CYAN,
        ACCENT_BLUE,
        if hover == HitTarget::PlayPauseBtn { 1.0 } else { 0.94 },
    );
    if snap.status == PlaybackStatus::Playing {
        canvas.icon_pause(
            layout.play_btn.center_x(),
            layout.play_btn.center_y(),
            18.0,
            BG_VOID,
        );
    } else {
        canvas.icon_play(
            layout.play_btn.center_x(),
            layout.play_btn.center_y(),
            18.0,
            BG_VOID,
        );
    }

    draw_icon_btn(canvas, layout.next_btn, hover == HitTarget::NextBtn);
    canvas.icon_next(
        layout.next_btn.center_x(),
        layout.next_btn.center_y(),
        15.0,
        TEXT_PRIMARY,
    );

    let rep_label = match player.playlist.repeat {
        RepeatMode::Off => "1x",
        RepeatMode::All => "∞",
        RepeatMode::One => "¹∞",
    };
    let rep_active = player.playlist.repeat != RepeatMode::Off;
    draw_pill_btn(
        text,
        canvas,
        layout.repeat_btn,
        rep_label,
        hover == HitTarget::RepeatBtn,
        rep_active,
    );

    draw_icon_btn(canvas, layout.mute_btn, hover == HitTarget::MuteBtn);
    canvas.icon_volume(
        layout.mute_btn.center_x(),
        layout.mute_btn.center_y(),
        15.0,
        snap.muted || snap.volume <= 0.1,
        if snap.muted { ACCENT_RED } else { TEXT_PRIMARY },
    );
    let vb = layout.volbar;
    let vy = vb.center_y() - 2.0;
    canvas.fill_round_rect(Rect::new(vb.x, vy, vb.w, 4.0), 2.0, BORDER_STRONG, 1.0);
    let vr = if snap.muted {
        0.0
    } else {
        (snap.volume as f32 / 120.0).clamp(0.0, 1.0)
    };
    if vr > 0.01 {
        canvas.fill_round_rect(Rect::new(vb.x, vy, vb.w * vr, 4.0), 2.0, ACCENT_CYAN, 1.0);
    }
    canvas.fill_circle(vb.x + vb.w * vr, vb.center_y(), 5.0, TEXT_PRIMARY, 1.0);

    draw_pill_btn(
        text,
        canvas,
        layout.speed_btn,
        &format!("{:.2}x", snap.speed),
        hover == HitTarget::SpeedBtn,
        (snap.speed - 1.0).abs() > 0.01,
    );
    draw_pill_btn(
        text,
        canvas,
        layout.audio_btn,
        "صدا",
        hover == HitTarget::AudioTrackBtn,
        popup == ActivePopup::AudioTracks,
    );
    draw_pill_btn(
        text,
        canvas,
        layout.sub_btn,
        "CC",
        hover == HitTarget::SubTrackBtn,
        popup == ActivePopup::SubTracks || snap.selected_sub_track.is_some(),
    );
    draw_icon_btn(canvas, layout.fs_btn, hover == HitTarget::FullscreenBtn);
    canvas.icon_fullscreen(
        layout.fs_btn.center_x(),
        layout.fs_btn.center_y(),
        15.0,
        TEXT_PRIMARY,
    );
}

fn draw_popup(
    layout: &Layout,
    popup: ActivePopup,
    hover: HitTarget,
    url_buffer: &str,
    text: &mut TextRenderer,
    canvas: &mut Canvas<'_>,
) {
    if popup == ActivePopup::ProControls && layout.popup_rect.w > 1.0 {
        let pr = layout.popup_rect;
        canvas.fill_round_rect(pr, 14.0, BG_PANEL, 0.98);
        canvas.stroke_round_rect(pr, 14.0, 1.2, BORDER_STRONG, 1.0);
        text.draw_text_rtl(
            canvas,
            "کنترل‌های پیشرفته (همه قابلیت‌های mpv — کلید E)",
            pr.x + 14.0,
            pr.y + 8.0,
            pr.w - 28.0,
            12.5,
            TEXT_PRIMARY,
        );
        for (r, act, label, active) in &layout.pro_items {
            let hovered = hover == HitTarget::ProActionItem(*act);
            draw_pill_btn(text, canvas, *r, label, hovered, *active);
        }
        return;
    }

    if popup == ActivePopup::UrlInput {
        let mr = layout.url_modal;
        // Soft dim backdrop
        canvas.fill_rect(
            Rect::new(0.0, 0.0, canvas.width as f32, canvas.height as f32),
            BG_VOID,
            0.55,
        );
        canvas.fill_round_rect(mr, 16.0, BG_PANEL, 0.99);
        canvas.stroke_round_rect(mr, 16.0, 1.2, BORDER_STRONG, 1.0);
        text.draw_text_rtl(
            canvas,
            "باز کردن لینک استریم یا فایل شبکه (HLS / RTSP / HTTP / M3U8)",
            mr.x + 18.0,
            mr.y + 18.0,
            mr.w - 36.0,
            13.5,
            TEXT_PRIMARY,
        );
        let input = Rect::new(mr.x + 18.0, mr.y + 58.0, mr.w - 36.0, 40.0);
        canvas.fill_round_rect(input, 10.0, BG_STAGE, 1.0);
        canvas.stroke_round_rect(input, 10.0, 1.2, ACCENT_CYAN, 0.75);
        let display = if url_buffer.is_empty() {
            "https://example.com/stream.m3u8"
        } else {
            url_buffer
        };
        text.draw_text(
            canvas,
            display,
            input.x + 12.0,
            input.y + 10.0,
            input.w - 24.0,
            13.0,
            if url_buffer.is_empty() {
                TEXT_MUTED
            } else {
                TEXT_PRIMARY
            },
            false,
        );
        draw_pill_btn(
            text,
            canvas,
            layout.url_cancel_btn,
            "لغو",
            hover == HitTarget::UrlCancel,
            false,
        );
        draw_pill_btn(
            text,
            canvas,
            layout.url_paste_btn,
            "چسباندن",
            hover == HitTarget::UrlPaste,
            false,
        );
        draw_pill_btn(
            text,
            canvas,
            layout.url_submit_btn,
            "پخش لینک",
            hover == HitTarget::UrlSubmit,
            true,
        );
        return;
    }

    if popup == ActivePopup::None || layout.popup_rect.w <= 1.0 {
        return;
    }
    let pr = layout.popup_rect;
    canvas.fill_round_rect(pr, 12.0, BG_PANEL_ALT, 0.98);
    canvas.stroke_round_rect(pr, 12.0, 1.0, BORDER_STRONG, 1.0);

    for (r, id, label, selected) in &layout.popup_items {
        let hovered = hover == HitTarget::PopupItem(*id);
        let bg = if *selected {
            BG_SURFACE_ACTIVE
        } else if hovered {
            BG_SURFACE_HOVER
        } else {
            BG_PANEL_ALT
        };
        canvas.fill_round_rect(*r, 7.0, bg, 1.0);
        text.draw_text_rtl(
            canvas,
            label,
            r.x + 10.0,
            r.y + 6.0,
            r.w - 20.0,
            12.5,
            if *selected { ACCENT_CYAN } else { TEXT_PRIMARY },
        );
    }
}

fn draw_stats_overlay(
    player: &ViduPlayer,
    layout: &Layout,
    text: &mut TextRenderer,
    canvas: &mut Canvas<'_>,
) {
    let s = &player.snapshot;
    let lines = [
        format!("Engine: {} ({})", s.backend_name, if s.mpv_available { "active" } else { "mock" }),
        format!("Profile: {} (~{} MiB cache)", s.profile.label_en(), s.profile.cache_budget_mib()),
        format!(
            "Video: {}x{} | {} | {:.2} fps | {}",
            s.video_width,
            s.video_height,
            s.video_codec.as_deref().unwrap_or("-"),
            s.fps,
            s.hwdec_active.as_deref().unwrap_or(s.hwdec_mode.label_en())
        ),
        format!(
            "Aspect: {} | Rot: {}° | Flip: {} | DI: {} | Deband: {}",
            s.aspect_ratio.label_en(),
            s.video_rotate,
            if s.video_hflip { "H" } else { "-" },
            if s.deinterlace { "on" } else { "off" },
            if s.deband { "on" } else { "off" }
        ),
        format!(
            "HDR: {} | Color B/C/S: {}/{}/{} | Zoom: {:+.1}",
            s.tone_mapping.mpv_value(),
            s.video_color.brightness,
            s.video_color.contrast,
            s.video_color.saturation,
            s.video_zoom
        ),
        format!(
            "Audio: {} | Ch: {} | EQ: {} | Delay: {:+.1}s | Vol: {:.0}%",
            s.audio_codec.as_deref().unwrap_or("-"),
            s.audio_channels.mpv_value(),
            s.audio_eq.label_en(),
            s.audio_delay_secs,
            s.volume
        ),
        format!(
            "Subs: {} | {:.1}x | delay {:+.1}s | chapters: {}",
            if s.sub_style.visible { "on" } else { "hidden" },
            s.sub_style.scale,
            s.sub_style.delay_secs,
            s.chapters.len()
        ),
    ];
    let pw = 390.0_f32.min((layout.stage.w - 24.0).max(220.0));
    let ph = 26.0 + lines.len() as f32 * 20.0;
    // Anchor stats card top-RIGHT inside stage (RTL layout)
    let r = Rect::new(layout.stage.right() - pw - 14.0, layout.stage.y + 14.0, pw, ph);
    canvas.fill_round_rect(r, 12.0, BG_VOID, 0.86);
    canvas.stroke_round_rect(r, 12.0, 1.0, ACCENT_CYAN, 0.55);
    for (i, line) in lines.iter().enumerate() {
        text.draw_text(
            canvas,
            line,
            r.x + 12.0,
            r.y + 10.0 + i as f32 * 20.0,
            r.w - 24.0,
            11.5,
            if i == 0 { ACCENT_CYAN } else { TEXT_PRIMARY },
            false,
        );
    }
}

fn draw_toast(
    toast: &Option<(String, Instant)>,
    layout: &Layout,
    text: &mut TextRenderer,
    canvas: &mut Canvas<'_>,
) {
    let Some((msg, _)) = toast else {
        return;
    };
    let w = layout.stage.w.min(540.0).max(200.0);
    let y = if layout.hud_visible {
        HEADER_HEIGHT + 14.0
    } else {
        20.0
    };
    let r = Rect::new(layout.stage.center_x() - w * 0.5, y, w, 34.0);
    canvas.fill_round_rect(r, 17.0, BG_PANEL_ALT, 0.94);
    canvas.stroke_round_rect(r, 17.0, 1.0, BORDER_STRONG, 0.85);
    text.draw_text(
        canvas,
        msg,
        r.x + 14.0,
        r.y + 8.0,
        r.w - 28.0,
        12.0,
        TEXT_PRIMARY,
        true,
    );
}

fn draw_icon_btn(canvas: &mut Canvas<'_>, r: Rect, hovered: bool) {
    if hovered {
        canvas.fill_round_rect(r, 10.0, BG_SURFACE_HOVER, 1.0);
    }
}

fn draw_pill_btn(
    text: &mut TextRenderer,
    canvas: &mut Canvas<'_>,
    r: Rect,
    label: &str,
    hovered: bool,
    active: bool,
) {
    let bg = if active {
        BG_SURFACE_ACTIVE
    } else if hovered {
        BG_SURFACE_HOVER
    } else {
        BG_PANEL_ALT
    };
    canvas.fill_round_rect(r, 9.0, bg, 1.0);
    canvas.stroke_round_rect(
        r,
        9.0,
        1.0,
        if active { ACCENT_CYAN } else { BORDER_SUBTLE },
        0.9,
    );
    text.draw_text(
        canvas,
        label,
        r.x + 3.0,
        r.y + 8.0,
        r.w - 6.0,
        12.0,
        if active { ACCENT_CYAN } else { TEXT_PRIMARY },
        true,
    );
}
