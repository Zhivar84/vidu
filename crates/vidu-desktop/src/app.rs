//! Interactive UI state, layout, hit-testing, and rendering for Vidu Desktop.

use crate::canvas::{Canvas, Rect};
use crate::platform::{open_media_dialog, VideoHost};
use crate::text::TextRenderer;
use crate::theme::*;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};
use vidu_core::{
    format_timestamp, MemoryProfile, PlaybackStatus, TrackKind, ViduConfig, ViduPlayer,
};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Fullscreen, Window};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActivePopup {
    None,
    AudioTracks,
    SubTracks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HitTarget {
    None,
    OpenBtn,
    ProfilePill,
    AudioOnlyPill,
    PlaylistToggle,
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
}

#[derive(Default)]
struct Layout {
    header: Rect,
    controls: Rect,
    stage: Rect,
    drawer: Rect,
    open_btn: Rect,
    profile_pill: Rect,
    audio_only_pill: Rect,
    playlist_btn: Rect,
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
    drawer_items: Vec<(Rect, usize)>,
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
    dragging_seek: bool,
    dragging_vol: bool,
    show_drawer: bool,
    popup: ActivePopup,
    fullscreen: bool,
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
        let mut player = ViduPlayer::new(config, force_mock);

        // Attach native child HWND only when the real libmpv engine is available.
        let video_host = if player.is_real_engine() {
            let host = VideoHost::create(&window);
            if let Some(ref h) = host {
                if let Some(raw) = h.raw_handle() {
                    let _ = player.set_video_window(raw);
                }
            }
            host
        } else {
            None
        };

        for file in initial_files {
            let _ = player.enqueue(file, true);
        }

        let toast_msg = if player.is_real_engine() {
            "libmpv فعال است — آماده پخش همه فرمت‌ها".to_string()
        } else {
            "حالت پیش‌نمایش فعال است (برای پخش واقعی، libmpv-2.dll را کنار فایل اجرایی قرار دهید)".to_string()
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
            dragging_seek: false,
            dragging_vol: false,
            show_drawer: true,
            popup: ActivePopup::None,
            fullscreen: false,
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

    pub fn open_file_path(&mut self, path: PathBuf) {
        let s = path.to_string_lossy().into_owned();
        match self.player.enqueue(s.clone(), true) {
            Ok(idx) => {
                if self.player.snapshot.status != PlaybackStatus::Playing {
                    let _ = self.player.play_index(idx);
                }
                self.show_toast(format!("بارگذاری: {}", vidu_core::display_title(&s)));
            }
            Err(e) => self.show_toast(format!("خطا: {e}")),
        }
    }

    pub fn handle_window_event(&mut self, event: WindowEvent) -> bool {
        match event {
            WindowEvent::CloseRequested => {
                let _ = self.player.config.save(None);
                self.wants_exit = true;
                false
            }
            WindowEvent::Resized(_) => true,
            WindowEvent::DroppedFile(path) => {
                self.open_file_path(path);
                true
            }
            WindowEvent::CursorMoved { position, .. } => {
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
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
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
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => (p.y / 24.0) as f32,
                };
                if lines.abs() > 0.01 {
                    let _ = self.player.set_volume(self.player.snapshot.volume + lines as f64 * 5.0);
                }
                true
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                self.handle_key(&event.logical_key);
                true
            }
            WindowEvent::RedrawRequested => {
                self.render();
                false
            }
            _ => false,
        }
    }

    fn handle_key(&mut self, key: &Key) {
        match key {
            Key::Named(NamedKey::Space) => {
                let _ = self.player.toggle_pause();
            }
            Key::Named(NamedKey::ArrowRight) => {
                let _ = self.player.seek_relative(5.0);
            }
            Key::Named(NamedKey::ArrowLeft) => {
                let _ = self.player.seek_relative(-5.0);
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
            Key::Character(c) => match c.to_ascii_lowercase().as_str() {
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
                    let res = self.player.cycle_subtitle_track();
                    if let Ok(id) = res {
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

    fn toggle_fullscreen(&mut self) {
        self.fullscreen = !self.fullscreen;
        if self.fullscreen {
            self.window.set_fullscreen(Some(Fullscreen::Borderless(None)));
        } else {
            self.window.set_fullscreen(None);
        }
    }

    fn handle_click(&mut self, target: HitTarget) {
        match target {
            HitTarget::PopupItem(id) => {
                match self.popup {
                    ActivePopup::AudioTracks => {
                        let _ = self.player.select_audio_track(id);
                    }
                    ActivePopup::SubTracks => {
                        let _ = self.player.select_subtitle_track(id);
                    }
                    ActivePopup::None => {}
                }
                self.popup = ActivePopup::None;
            }
            HitTarget::OpenBtn => {
                self.popup = ActivePopup::None;
                if let Some(path) = open_media_dialog() {
                    self.open_file_path(path);
                }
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
                    "حالت فقط-صوت فعال شد (کاهش حداکثری رم و GPU)"
                } else {
                    "حالت ویدیو + صوت فعال شد"
                });
            }
            HitTarget::PlaylistToggle => {
                self.show_drawer = !self.show_drawer;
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
                self.popup = ActivePopup::None;
                // Click on empty stage toggles pause if media is loaded
                if self.layout.stage.contains(self.cursor.0, self.cursor.1) {
                    if self.player.snapshot.source.is_some() {
                        let _ = self.player.toggle_pause();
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
        let drawer_w = if self.show_drawer && w >= 760.0 {
            DRAWER_WIDTH
        } else {
            0.0
        };
        let header_h = HEADER_HEIGHT;
        let ctrl_h = CONTROLS_HEIGHT;

        self.layout.header = Rect::new(0.0, 0.0, w, header_h);
        self.layout.controls = Rect::new(0.0, h - ctrl_h, w, ctrl_h);
        self.layout.drawer = Rect::new(w - drawer_w, header_h, drawer_w, (h - header_h - ctrl_h).max(0.0));
        self.layout.stage = Rect::new(0.0, header_h, (w - drawer_w).max(0.0), (h - header_h - ctrl_h).max(0.0));

        // Header right-side action pills
        let py = 10.0;
        let ph = 32.0;
        self.layout.playlist_btn = Rect::new(w - 48.0, py, 34.0, ph);
        self.layout.open_btn = Rect::new(w - 146.0, py, 90.0, ph);
        self.layout.audio_only_pill = Rect::new(w - 252.0, py, 98.0, ph);
        self.layout.profile_pill = Rect::new(w - 384.0, py, 124.0, ph);

        // Seekbar spans bottom dock with comfortable padding
        let pad = 24.0;
        self.layout.seekbar = Rect::new(pad, self.layout.controls.y + 12.0, (w - pad * 2.0).max(10.0), 18.0);

        // Main transport cluster centered
        let cy = self.layout.controls.y + 66.0;
        let cx = w * 0.5;
        self.layout.play_btn = Rect::new(cx - 24.0, cy - 24.0, 48.0, 48.0);
        self.layout.prev_btn = Rect::new(cx - 72.0, cy - 18.0, 36.0, 36.0);
        self.layout.next_btn = Rect::new(cx + 36.0, cy - 18.0, 36.0, 36.0);
        self.layout.stop_btn = Rect::new(cx - 116.0, cy - 18.0, 36.0, 36.0);
        self.layout.repeat_btn = Rect::new(cx + 80.0, cy - 18.0, 42.0, 36.0);

        // Left side: mute + volume slider
        self.layout.mute_btn = Rect::new(20.0, cy - 16.0, 32.0, 32.0);
        self.layout.volbar = Rect::new(58.0, cy - 10.0, 92.0, 20.0);

        // Right side: speed, audio track, subtitle track, fullscreen
        self.layout.fs_btn = Rect::new(w - 52.0, cy - 17.0, 34.0, 34.0);
        self.layout.sub_btn = Rect::new(w - 98.0, cy - 17.0, 40.0, 34.0);
        self.layout.audio_btn = Rect::new(w - 150.0, cy - 17.0, 46.0, 34.0);
        self.layout.speed_btn = Rect::new(w - 208.0, cy - 17.0, 52.0, 34.0);

        // Drawer rows
        self.layout.drawer_items.clear();
        if drawer_w > 0.0 {
            let mut iy = self.layout.drawer.y + 48.0;
            for idx in 0..self.player.playlist.len() {
                if iy + 48.0 > self.layout.drawer.bottom() - 8.0 {
                    break;
                }
                self.layout.drawer_items.push((
                    Rect::new(self.layout.drawer.x + 10.0, iy, drawer_w - 20.0, 44.0),
                    idx,
                ));
                iy += 48.0;
            }
        }

        // Track popup menu
        self.layout.popup_items.clear();
        self.layout.popup_rect = Rect::new(0.0, 0.0, 0.0, 0.0);
        if self.popup != ActivePopup::None {
            let (kind, anchor_right) = match self.popup {
                ActivePopup::AudioTracks => (TrackKind::Audio, self.layout.audio_btn.right()),
                ActivePopup::SubTracks => (TrackKind::Subtitle, self.layout.sub_btn.right()),
                ActivePopup::None => return,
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
            let pw = 248.0;
            let ph = 16.0 + entries.len() as f32 * 34.0;
            let px = (anchor_right - pw).clamp(12.0, (w - pw - 12.0).max(12.0));
            let py = (self.layout.controls.y - ph - 10.0).max(HEADER_HEIGHT + 8.0);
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
        if self.popup != ActivePopup::None && self.layout.popup_rect.contains(px, py) {
            for (r, id, _, _) in &self.layout.popup_items {
                if r.contains(px, py) {
                    return HitTarget::PopupItem(*id);
                }
            }
            return HitTarget::None;
        }
        if self.layout.open_btn.contains(px, py) {
            return HitTarget::OpenBtn;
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
        for (r, idx) in &self.layout.drawer_items {
            if r.contains(px, py) {
                return HitTarget::PlaylistItem(*idx);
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

        // Keep native libmpv child window cleanly positioned inside the stage viewport.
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
        draw_popup(
            &self.layout,
            self.popup,
            self.hover,
            &mut self.text,
            &mut canvas,
        );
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
        // Hero welcome stage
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
            "فایل ویدیویی یا صوتی را اینجا بکشید و رها کنید",
            stage.x + 24.0,
            cy + 46.0,
            stage.w - 48.0,
            16.0,
            TEXT_SECONDARY,
            true,
        );
        text.draw_text(
            canvas,
            "MKV • MP4 • WebM • HEVC • AV1 • FLAC • Opus • ASS/SRT • HLS/RTSP",
            stage.x + 24.0,
            cy + 78.0,
            stage.w - 48.0,
            12.5,
            TEXT_MUTED,
            true,
        );
        return;
    }

    // Active playback visualization (shown for audio-only or mock preview mode).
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
        // Smooth minimalist audio spectrum visualizer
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
        // Clean simulated video frame card when libmpv is not installed yet
        let card_w = (stage.w * 0.74).clamp(280.0, 760.0);
        let card_h = (card_w * 0.5625).min((stage.h - 48.0).max(160.0));
        let card = Rect::new(cx - card_w * 0.5, cy - card_h * 0.5, card_w, card_h);
        canvas.fill_round_rect(card, 18.0, BG_PANEL, 0.92);
        canvas.stroke_round_rect(card, 18.0, 1.2, BORDER_STRONG, 0.9);
        canvas.fill_radial_glow(cx, cy - 16.0, card_h * 0.58, ACCENT_CYAN, 0.12);

        let res_label = if snap.video_width > 0 {
            format!(
                "{}×{}  •  {}",
                snap.video_width,
                snap.video_height,
                snap.kind.label_fa()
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
            "پیش‌نمایش بدون libmpv — برای رندر واقعی، libmpv-2.dll را اضافه کنید",
            card.x + 24.0,
            card.bottom() - 38.0,
            card.w - 48.0,
            12.5,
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

    // Brand mark + engine status dot
    let logo = Rect::new(16.0, 12.0, 28.0, 28.0);
    canvas.fill_round_rect_gradient(logo, 8.0, ACCENT_CYAN, ACCENT_BLUE, 1.0);
    canvas.icon_play(logo.center_x(), logo.center_y(), 12.0, BG_VOID);

    text.draw_text(canvas, "Vidu", 52.0, 15.0, 60.0, 16.0, TEXT_PRIMARY, false);

    let engine_color = if player.is_real_engine() {
        ACCENT_GREEN
    } else {
        ACCENT_AMBER
    };
    canvas.fill_circle(110.0, 26.0, 4.0, engine_color, 1.0);
    let title_str = if player.snapshot.title.is_empty() {
        if player.is_real_engine() {
            "libmpv آماده"
        } else {
            "پیش‌نمایش"
        }
    } else {
        player.snapshot.title.as_str()
    };
    let title_max = (layout.profile_pill.x - 134.0).max(40.0);
    text.draw_text(canvas, title_str, 122.0, 17.0, title_max, 13.0, TEXT_SECONDARY, false);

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

    // Open file button
    let open_bg = if hover == HitTarget::OpenBtn {
        BG_SURFACE_HOVER
    } else {
        BG_PANEL_ALT
    };
    canvas.fill_round_rect(layout.open_btn, 16.0, open_bg, 1.0);
    canvas.stroke_round_rect(layout.open_btn, 16.0, 1.0, BORDER_STRONG, 0.9);
    canvas.icon_folder(
        layout.open_btn.x + 20.0,
        layout.open_btn.center_y(),
        13.0,
        TEXT_PRIMARY,
    );
    text.draw_text(
        canvas,
        "باز کردن",
        layout.open_btn.x + 30.0,
        layout.open_btn.y + 7.0,
        54.0,
        12.5,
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
    canvas.fill_rect(Rect::new(d.x, d.y, 1.0, d.h), BORDER_SUBTLE, 1.0);

    text.draw_text(
        canvas,
        &format!("لیست پخش ({})", player.playlist.len()),
        d.x + 16.0,
        d.y + 14.0,
        d.w - 32.0,
        14.0,
        TEXT_PRIMARY,
        false,
    );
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
    for (r, idx) in &layout.drawer_items {
        let Some(item) = player.playlist.items().get(*idx) else {
            continue;
        };
        let is_cur = Some(*idx) == current_idx;
        let is_hov = hover == HitTarget::PlaylistItem(*idx);
        let bg = if is_cur {
            BG_SURFACE_ACTIVE
        } else if is_hov {
            BG_SURFACE_HOVER
        } else {
            BG_PANEL_ALT
        };
        canvas.fill_round_rect(*r, 10.0, bg, 1.0);
        if is_cur {
            canvas.fill_round_rect(
                Rect::new(r.x + 3.0, r.y + 9.0, 3.0, r.h - 18.0),
                1.5,
                ACCENT_CYAN,
                1.0,
            );
        }
        text.draw_text(
            canvas,
            &item.title,
            r.x + 14.0,
            r.y + 6.0,
            r.w - 24.0,
            12.5,
            if is_cur { TEXT_PRIMARY } else { TEXT_SECONDARY },
            false,
        );
        text.draw_text(
            canvas,
            item.kind.label_fa(),
            r.x + 14.0,
            r.y + 24.0,
            r.w - 24.0,
            11.0,
            if is_cur { ACCENT_CYAN } else { TEXT_MUTED },
            false,
        );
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

    // Hover timestamp tooltip above seekbar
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

    // Time stamps left/right under seekbar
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

    // Center transport cluster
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
        vidu_core::RepeatMode::Off => "1x",
        vidu_core::RepeatMode::All => "∞",
        vidu_core::RepeatMode::One => "¹∞",
    };
    let rep_active = player.playlist.repeat != vidu_core::RepeatMode::Off;
    draw_pill_btn(
        text,
        canvas,
        layout.repeat_btn,
        rep_label,
        hover == HitTarget::RepeatBtn,
        rep_active,
    );

    // Volume left cluster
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

    // Right cluster: speed, audio track, subtitle track, fullscreen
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
    text: &mut TextRenderer,
    canvas: &mut Canvas<'_>,
) {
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
        text.draw_text(
            canvas,
            label,
            r.x + 10.0,
            r.y + 6.0,
            r.w - 20.0,
            12.5,
            if *selected { ACCENT_CYAN } else { TEXT_PRIMARY },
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
    let r = Rect::new(layout.stage.center_x() - w * 0.5, HEADER_HEIGHT + 14.0, w, 34.0);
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
    canvas.stroke_round_rect(r, 9.0, 1.0, if active { ACCENT_CYAN } else { BORDER_SUBTLE }, 0.9);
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
