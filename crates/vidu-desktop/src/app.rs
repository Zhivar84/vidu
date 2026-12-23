//! Minimal mpv-inspired Persian/RTL UI for Vidu Desktop.
//!
//! During video playback the native video surface fills 100% of the window;
//! the floating 2-row bottombar OSC, outlined Persian subtitles, track menus,
//! pro controls, and stats render onto a per-pixel alpha `OverlayHost` so the
//! video never shrinks, blanks, or pauses while menus are open.

use crate::canvas::{Canvas, Rect};
use crate::platform::{open_media_dialog, read_clipboard_text, OverlayHost, VideoHost};
use crate::text::TextRenderer;
use crate::theme::*;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};
use vidu_core::{
    format_timestamp, EngineKind, KeymapMode, PlaybackStatus, ScreenshotMode,
    TrackKind, ViduConfig, ViduPlayer,
};
use vidu_updater::{
    format_bytes, open_official_url, UpdateManager, UpdaterEvent, OFFICIAL_RELEASES_URL,
};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Fullscreen, Window, WindowLevel};

mod menu;

const OSC_IDLE_HIDE_SECS: f32 = 0.5;
const OSC_FADE_SECS: f32 = 0.2;
const OSC_HEIGHT: f32 = 88.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActivePopup {
    None,
    AudioTracks,
    SubTracks,
    UrlInput,
    ProControls,
    UpdatePrompt,
    UpdateDownload,
    UpdateReady,
    UpdateSettings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProAction {
    #[cfg(windows)]
    Defaults,
    Section(menu::Category), Back, Exit, Idle,
    Pause, Stop, Next, Previous, Speed, Repeat, Shuffle, ChapterNext, ChapterPrev,
    AudioTracks, Subs, AddSub, Mute, Stats, Fullscreen, Memory, AudioOnly, About, Releases,
    Darker, ContrastDown, SaturationDown, ZoomIn, ZoomOut,

    Aspect,
    Hwdec,
    AudioEq,
    AudioChannels,
    PitchCorrection,
    Keymap,
    SubVisibility,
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
    AlwaysOnTop,
    AbLoop,
    SleepTimer,
    BrightnessUp,
    ContrastUp,
    SaturationUp,
    Screenshot,
    ResetColor,
    OpenUrl,
    OpenFile,
    ToggleDrawer,
    UpdateSettings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HitTarget {
    None,
    WelcomeOpen,
    WelcomeUrl,
    OscMenuBtn,
    OscPrevBtn,
    OscNextBtn,
    OscDrawerBtn,
    OscPlayBtn,
    OscChPrevBtn,
    OscChNextBtn,
    OscSeekBar,
    OscAudioBtn,
    OscSubBtn,
    OscMuteBtn,
    OscVolBar,
    OscFsBtn,
    PlaylistClear,
    PlaylistRemove(usize),
    PlaylistItem(usize),
    PopupItem(Option<i64>),
    ProActionItem(ProAction),
    UrlSubmit,
    UrlCancel,
    UrlPaste,
    UpdateCornerBadge,
    UpdateDownloadNow,
    UpdateRemindLater,
    UpdateIgnoreVersion,
    UpdateOpenNotes,
    UpdateCancelDl,
    UpdateBackgroundDl,
    UpdateInstallNow,
    UpdateInstallOnExit,
    UpdateReadyLater,
    UpdateToggleAuto,
    UpdateManualCheck,
    UpdateResetIgnored,
    UpdateClosePopup,
}

#[derive(Default)]
struct Layout {
    osc: Rect,
    welcome_open: Rect,
    welcome_url: Rect,
    osc_menu_btn: Rect,
    osc_prev_btn: Rect,
    osc_next_btn: Rect,
    osc_drawer_btn: Rect,
    osc_play_btn: Rect,
    osc_ch_prev_btn: Rect,
    osc_ch_next_btn: Rect,
    osc_seekbar: Rect,
    osc_audio_btn: Rect,
    osc_sub_btn: Rect,
    osc_mute_btn: Rect,
    osc_volbar: Rect,
    osc_fs_btn: Rect,
    drawer: Rect,
    playlist_clear_btn: Rect,
    drawer_items: Vec<(Rect, Rect, usize)>,
    popup_rect: Rect,
    popup_items: Vec<(Rect, Option<i64>, String, bool)>,
    menu_title: String,
    focus: Option<ProAction>,
    pro_items: Vec<(Rect, ProAction, String, bool, bool)>,
    url_modal: Rect,
    url_submit_btn: Rect,
    url_cancel_btn: Rect,
    url_paste_btn: Rect,
    update_badge: Rect,
    upd_modal: Rect,
    upd_btn_a: Rect,
    upd_btn_b: Rect,
    upd_btn_c: Rect,
    upd_btn_d: Rect,
    upd_close_btn: Rect,
}

pub struct ViduApp {
    pub window: Rc<Window>,
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
    text: TextRenderer,
    pub player: ViduPlayer,
    updater: UpdateManager,
    video_host: Option<VideoHost>,
    overlay_host: Option<OverlayHost>,
    overlay_buf: Vec<u32>,
    menu: menu::Menu,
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
    last_osc_alpha: f32,
    last_stage_click: Option<Instant>,
    last_pos_drawn: f64,
    last_sub_drawn: Option<String>,
    toast: Option<(String, Instant)>,
    show_update_badge: bool,
    manual_check_pending: bool,
    last_auto_eval: Instant,
    needs_repaint: bool,
    pub wants_exit: bool,
}

impl ViduApp {
    pub fn new(
        window: Rc<Window>,
        initial_files: Vec<String>,
        engine: EngineKind,
        ffmpeg_dir: Option<PathBuf>,
    ) -> Self {
        let context = softbuffer::Context::new(Rc::clone(&window))
            .expect("failed to initialize softbuffer context");
        let surface = softbuffer::Surface::new(&context, Rc::clone(&window))
            .expect("failed to create softbuffer surface");

        let mut config = ViduConfig::load_or_default(None);
        if ffmpeg_dir.is_some() {
            config.ffmpeg_library_dir = ffmpeg_dir;
        }

        let video_host = if engine != EngineKind::Mock {
            VideoHost::create(&window)
        } else {
            None
        };
        let overlay_host = OverlayHost::create(&window);
        let initial_wid = video_host.as_ref().and_then(|h| h.raw_handle());
        let mut player = ViduPlayer::new_with_engine(config, engine, initial_wid);

        let sz = window.inner_size();
        if sz.width > 16 && sz.height > 16 {
            player.resize_video_viewport(sz.width, sz.height);
        }

        for file in initial_files {
            if let Err(err) = player.enqueue(file, true) {
                eprintln!("open error: {err}");
            }
        }

        let toast = if !player.is_real_engine() && player.snapshot.status == PlaybackStatus::Error {
            player
                .snapshot
                .last_error
                .clone()
                .map(|e| (format!("خطای موتور: {e}"), Instant::now() + Duration::from_secs(10)))
        } else {
            None
        };

        let mut updater = UpdateManager::new(env!("CARGO_PKG_VERSION"));
        if player.config.auto_check_updates
            && updater.should_auto_check(true, player.config.last_update_check_unix)
        {
            updater.trigger_check(false);
        }

        Self {
            window,
            surface,
            text: TextRenderer::new(),
            player,
            updater,
            video_host,
            overlay_host,
            overlay_buf: Vec::new(),
            menu: menu::Menu::default(),
            layout: Layout::default(),
            cursor: (-1.0, -1.0),
            hover: HitTarget::None,
            modifiers: ModifiersState::empty(),
            dragging_seek: false,
            dragging_vol: false,
            show_drawer: false, // Minimal welcome / full-window playback by default
            show_stats: false,
            popup: ActivePopup::None,
            url_buffer: String::new(),
            fullscreen: false,
            last_interaction: Instant::now() - Duration::from_secs(2),
            last_osc_alpha: 0.0,
            last_stage_click: None,
            last_pos_drawn: -1.0,
            last_sub_drawn: None,
            toast,
            show_update_badge: false,
            manual_check_pending: false,
            last_auto_eval: Instant::now(),
            needs_repaint: true,
            wants_exit: false,
        }
    }

    pub fn is_playing(&self) -> bool {
        self.player.snapshot.status == PlaybackStatus::Playing
    }

    pub fn has_active_toast(&self) -> bool {
        self.toast.is_some()
    }

    pub fn is_updater_active(&self) -> bool {
        self.updater.snapshot.checking || self.updater.snapshot.downloading
    }

    fn osc_target_pinned(&self) -> bool {
        self.popup != ActivePopup::None
            || self.dragging_seek
            || self.dragging_vol
            || self.show_drawer
            || self.hover_in_osc()
    }

    fn hover_in_osc(&self) -> bool {
        self.layout.osc.w > 1.0 && self.layout.osc.contains(self.cursor.0, self.cursor.1)
    }

    fn compute_osc_alpha(&self) -> f32 {
        if self.player.snapshot.source.is_none() {
            return 0.0;
        }
        if self.osc_target_pinned() {
            return 1.0;
        }
        let elapsed = self.last_interaction.elapsed().as_secs_f32();
        if elapsed < OSC_IDLE_HIDE_SECS {
            1.0
        } else if elapsed < OSC_IDLE_HIDE_SECS + OSC_FADE_SECS {
            1.0 - (elapsed - OSC_IDLE_HIDE_SECS) / OSC_FADE_SECS
        } else {
            0.0
        }
    }

    pub fn is_animating_osc(&self) -> bool {
        if self.player.snapshot.source.is_none() || self.osc_target_pinned() {
            return false;
        }
        let elapsed = self.last_interaction.elapsed().as_secs_f32();
        elapsed <= OSC_IDLE_HIDE_SECS + OSC_FADE_SECS + 0.05
    }

    pub fn tick(&mut self) -> bool {
        let events = self.player.poll_events();
        let mut dirty = self.needs_repaint || !events.is_empty();
        self.needs_repaint = false;

        // Re-check every 24h (or quietly retry after 60s when previously offline).
        if self.last_auto_eval.elapsed() >= Duration::from_secs(30) {
            self.last_auto_eval = Instant::now();
            if self.updater.should_auto_check(
                self.player.config.auto_check_updates,
                self.player.config.last_update_check_unix,
            ) {
                self.updater.trigger_check(false);
            }
        }

        for uev in self.updater.poll_events() {
            dirty = true;
            match uev {
                UpdaterEvent::CheckStarted => {}
                UpdaterEvent::UpToDate { checked_at_unix } => {
                    self.player.config.last_update_check_unix = Some(checked_at_unix);
                    self.player.config.last_known_latest_version =
                        Some(self.updater.current_version().to_string());
                    let _ = self.player.config.save(None);
                    if self.manual_check_pending {
                        self.manual_check_pending = false;
                        self.show_toast("شما از آخرین نسخهٔ Vidu استفاده می‌کنید");
                    }
                    self.show_update_badge = false;
                }
                UpdaterEvent::Offline { .. } => {
                    if self.manual_check_pending {
                        self.manual_check_pending = false;
                        self.show_toast("اتصال اینترنت در دسترس نیست — بررسی بعداً تکرار می‌شود");
                    }
                }
                UpdaterEvent::CheckError(err) => {
                    if self.manual_check_pending {
                        self.manual_check_pending = false;
                        self.show_toast(format!("خطای بررسی به‌روزرسانی: {err}"));
                    }
                }
                UpdaterEvent::UpdateAvailable(rel) => {
                    self.player.config.last_update_check_unix = Some(UpdateManager::now_unix());
                    self.player.config.last_known_latest_version = Some(rel.version.clone());
                    let _ = self.player.config.save(None);

                    let ignored = self
                        .player
                        .config
                        .ignored_update_version
                        .as_deref()
                        .is_some_and(|v| v == rel.version);
                    let was_manual = self.manual_check_pending;
                    self.manual_check_pending = false;
                    if ignored && !was_manual {
                        continue;
                    }
                    if self.player.snapshot.source.is_some() && !was_manual {
                        // Never interrupt active video playback with a modal!
                        self.show_update_badge = true;
                    } else if self.popup == ActivePopup::None || self.popup == ActivePopup::UpdateSettings {
                        self.popup = ActivePopup::UpdatePrompt;
                        self.show_update_badge = false;
                    } else {
                        self.show_update_badge = true;
                    }
                }
                UpdaterEvent::DownloadStarted { .. } => {
                    self.popup = ActivePopup::UpdateDownload;
                }
                UpdaterEvent::DownloadProgress(_) => {}
                UpdaterEvent::DownloadReady { .. } => {
                    if self.is_playing() && self.popup != ActivePopup::UpdateDownload {
                        self.show_update_badge = true;
                        self.show_toast("به‌روزرسانی آمادهٔ نصبه — برای نصب روی اعلان کلیک کن");
                    } else {
                        self.popup = ActivePopup::UpdateReady;
                        self.show_update_badge = false;
                    }
                }
                UpdaterEvent::DownloadCancelled => {
                    if self.popup == ActivePopup::UpdateDownload {
                        self.popup = ActivePopup::None;
                    }
                    self.show_toast("دانلود به‌روزرسانی لغو شد");
                }
                UpdaterEvent::DownloadFailed(err) => {
                    if self.popup == ActivePopup::UpdateDownload {
                        self.popup = ActivePopup::UpdatePrompt;
                    }
                    self.show_toast(format!("خطای دانلود/تأیید فایل: {err}"));
                }
            }
        }

        if let Some((_, expiry)) = &self.toast {
            if Instant::now() >= *expiry {
                self.toast = None;
                dirty = true;
            }
        }

        let osc_a = self.compute_osc_alpha();
        if (osc_a - self.last_osc_alpha).abs() > 0.01 {
            dirty = true;
        }
        if (self.player.snapshot.position_secs - self.last_pos_drawn).abs() >= 0.25 && osc_a > 0.01 {
            dirty = true;
        }
        if self.player.snapshot.active_subtitle != self.last_sub_drawn {
            dirty = true;
        }
        dirty
    }

    pub fn show_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now() + Duration::from_secs(3)));
        self.needs_repaint = true;
    }

    pub fn open_source(&mut self, source: String) {
        let trimmed = source.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        match self.player.enqueue(trimmed.clone(), true) {
            Ok(idx) => {
                if self.player.snapshot.status != PlaybackStatus::Playing {
                    if let Err(err) = self.player.play_index(idx) {
                        self.show_toast(format!("خطا در پخش: {err}"));
                        return;
                    }
                }
                if let Some(pos) = self.player.resume_position_for(&trimmed) {
                    let _ = self.player.seek_absolute(pos);
                    self.show_toast(format!(
                        "ادامه از {}: {}",
                        format_timestamp(pos),
                        vidu_core::display_title(&trimmed)
                    ));
                }
            }
            Err(e) => self.show_toast(format!("خطا: {e}")),
        }
        self.last_interaction = Instant::now();
        self.needs_repaint = true;
    }

    pub fn open_file_path(&mut self, path: PathBuf) {
        self.open_source(path.to_string_lossy().into_owned());
    }

    pub fn handle_window_event(&mut self, event: WindowEvent) -> bool {
        match event {
            WindowEvent::CloseRequested => {
                self.prepare_exit(true);
                false
            }
            WindowEvent::Moved(_) => {
                if let Some(ref ov) = self.overlay_host {
                    ov.sync_position();
                }
                false
            }
            WindowEvent::Resized(sz) => {
                if sz.width > 16 && sz.height > 16 {
                    self.player.resize_video_viewport(sz.width, sz.height);
                }
                true
            }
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
                let prev = self.cursor;
                self.cursor = (position.x as f32, position.y as f32);
                if (prev.0 - self.cursor.0).abs() > 0.5 || (prev.1 - self.cursor.1).abs() > 0.5 {
                    self.last_interaction = Instant::now();
                }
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
            WindowEvent::MouseInput {button: MouseButton::Right, state: ElementState::Pressed, ..}
                if matches!(self.popup, ActivePopup::None | ActivePopup::ProControls) => {
                    self.menu = menu::Menu::default();
                    self.menu.anchor = Some(self.cursor);
                    self.popup = ActivePopup::ProControls;
                    self.last_interaction = Instant::now();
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
                if self.popup == ActivePopup::ProControls {
                    self.hover = HitTarget::None;
                    if lines != 0.0 { self.menu.step(&self.layout, lines < 0.0); }
                    return true;
                }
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
        if self.popup == ActivePopup::ProControls {
            self.hover = HitTarget::None;
            // Keyboard events may arrive in batches before the next redraw.
            let size = self.window.inner_size();
            self.compute_layout(size.width as f32, size.height as f32);
            match key {
                Key::Named(NamedKey::ArrowDown | NamedKey::ArrowUp) =>
                    self.menu.step(&self.layout, *key == Key::Named(NamedKey::ArrowDown)),
                Key::Named(NamedKey::Enter | NamedKey::ArrowLeft) => {
                    if let Some(action) = self.layout.focus { self.run_pro_action(action); }
                }
                Key::Named(NamedKey::Escape | NamedKey::ArrowRight | NamedKey::Backspace) =>
                    self.run_pro_action(ProAction::Back),
                Key::Character(k) if k.eq_ignore_ascii_case("e") => self.toggle_pro_popup(),
                _ => {}
            }
            return;
        }
        if self.popup == ActivePopup::UrlInput {
            match key {
                Key::Named(NamedKey::Escape) => self.popup = ActivePopup::None,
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
        let keymap = self.player.config.keymap;

        match key {
            Key::Named(NamedKey::Space) => {
                if let Err(e) = self.player.toggle_pause() {
                    self.show_toast(format!("خطا: {e}"));
                }
            }
            Key::Named(NamedKey::ArrowRight) => {
                if keymap == KeymapMode::Mpv && shift {
                    let _ = self.player.seek_exact(self.player.snapshot.position_secs + 1.0);
                } else {
                    let step = if keymap == KeymapMode::Legacy && shift { 30.0 } else { 5.0 };
                    let _ = self.player.seek_relative(step);
                }
            }
            Key::Named(NamedKey::ArrowLeft) => {
                if keymap == KeymapMode::Mpv && shift {
                    let _ = self.player.seek_exact(self.player.snapshot.position_secs - 1.0);
                } else {
                    let step = if keymap == KeymapMode::Legacy && shift { -30.0 } else { -5.0 };
                    let _ = self.player.seek_relative(step);
                }
            }
            Key::Named(NamedKey::ArrowUp) => {
                if keymap == KeymapMode::Mpv {
                    let _ = self.player.seek_relative(60.0);
                } else {
                    let _ = self.player.set_volume(self.player.snapshot.volume + 5.0);
                }
            }
            Key::Named(NamedKey::ArrowDown) => {
                if keymap == KeymapMode::Mpv {
                    let _ = self.player.seek_relative(-60.0);
                } else {
                    let _ = self.player.set_volume(self.player.snapshot.volume - 5.0);
                }
            }
            Key::Named(NamedKey::Escape) => {
                if self.popup != ActivePopup::None {
                    self.popup = ActivePopup::None;
                } else if self.show_drawer {
                    self.show_drawer = false;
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
            Key::Character(c) => {
                let raw = c.as_str();
                let low = raw.to_ascii_lowercase();
                if ctrl && low == "v" {
                    if let Some(clip) = read_clipboard_text() {
                        let trimmed = clip.trim().to_string();
                        if !trimmed.is_empty() {
                            self.open_source(trimmed);
                        }
                    }
                    return;
                }
                if ctrl && low == "p" {
                    self.show_drawer = !self.show_drawer;
                    return;
                }
                if ctrl && low == "s" {
                    self.capture_screenshot();
                    return;
                }

                // Exact mpv v0.42.0 default keybindings (`keymap == Mpv`)
                if keymap == KeymapMode::Mpv {
                    match raw {
                        "q" => self.prepare_exit(false),
                        "Q" => self.prepare_exit(true),
                        "p" | "k" => { let _ = self.player.toggle_pause(); }
                        "j" | "J" => {
                            if let Ok(id) = self.player.cycle_subtitle_track() {
                                self.show_toast(match id {
                                    Some(i) => format!("زیرنویس: ترک #{i}"),
                                    None => "زیرنویس: خاموش".into(),
                                });
                            }
                        }
                        "#" => {
                            if let Ok(Some(i)) = self.player.cycle_audio_track() {
                                self.show_toast(format!("صدا: ترک #{i}"));
                            }
                        }
                        "v" => {
                            if let Ok(vis) = self.player.toggle_sub_visibility() {
                                self.show_toast(if vis { "زیرنویس: روشن" } else { "زیرنویس: مخفی" });
                            }
                        }
                        "m" => { let _ = self.player.toggle_mute(); }
                        "f" => self.toggle_fullscreen(),
                        "9" | "/" => {
                            let _ = self.player.set_volume(self.player.snapshot.volume - 5.0);
                        }
                        "0" | "*" => {
                            let _ = self.player.set_volume(self.player.snapshot.volume + 5.0);
                        }
                        "[" => { let _ = self.player.set_speed(self.player.snapshot.speed - 0.25); }
                        "]" => { let _ = self.player.set_speed(self.player.snapshot.speed + 0.25); }
                        "." => { let _ = self.player.frame_step(true); }
                        "," => { let _ = self.player.frame_step(false); }
                        "s" | "S" => self.capture_screenshot(),
                        "i" | "I" => self.show_stats = !self.show_stats,
                        "e" | "E" => self.toggle_pro_popup(),
                        "o" | "O" => {
                            if let Some(p) = open_media_dialog() {
                                self.open_file_path(p);
                            }
                        }
                        "u" | "U" => {
                            self.url_buffer.clear();
                            self.popup = ActivePopup::UrlInput;
                        }
                        "l" | "L" => self.show_drawer = !self.show_drawer,
                        "z" => {
                            if let Ok(v) = self.player.adjust_sub_delay(-0.1) {
                                self.show_toast(format!("تأخیر زیرنویس: {v:+.1}s"));
                            }
                        }
                        "x" | "Z" => {
                            if let Ok(v) = self.player.adjust_sub_delay(0.1) {
                                self.show_toast(format!("تأخیر زیرنویس: {v:+.1}s"));
                            }
                        }
                        "r" => {
                            let mode = self.player.toggle_repeat();
                            self.show_toast(mode.label_fa());
                        }
                        "b" => {
                            if let Ok(msg) = self.player.cycle_ab_loop() {
                                self.show_toast(msg);
                            }
                        }
                        _ => {}
                    }
                } else {
                    // Optional legacy Vidu bindings
                    match low.as_str() {
                        "q" => self.prepare_exit(true),
                        "k" => { let _ = self.player.toggle_pause(); }
                        "m" => { let _ = self.player.toggle_mute(); }
                        "f" => self.toggle_fullscreen(),
                        "p" => self.show_drawer = !self.show_drawer,
                        "o" => {
                            if let Some(p) = open_media_dialog() {
                                self.open_file_path(p);
                            }
                        }
                        "u" => {
                            self.url_buffer.clear();
                            self.popup = ActivePopup::UrlInput;
                        }
                        "e" => self.toggle_pro_popup(),
                        "i" => self.show_stats = !self.show_stats,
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
                        "[" => { let _ = self.player.set_speed(self.player.snapshot.speed - 0.25); }
                        "]" => { let _ = self.player.set_speed(self.player.snapshot.speed + 0.25); }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    fn prepare_exit(&mut self, save_resume: bool) {
        if save_resume || self.updater.snapshot.pending_install_on_exit {
            let _ = self.player.save_state();
        }
        if self.updater.snapshot.pending_install_on_exit {
            if let Err(err) = self.updater.apply_downloaded_now(false) {
                self.updater.snapshot.pending_install_on_exit = false;
                self.show_toast(format!("خطای نصب به‌روزرسانی: {err}"));
                return;
            }
        }
        self.wants_exit = true;
    }

    fn toggle_pro_popup(&mut self) {
        self.menu = menu::Menu::default();
        self.popup = if self.popup == ActivePopup::ProControls {
            ActivePopup::None
        } else {
            ActivePopup::ProControls
        };
    }

    fn capture_screenshot(&mut self) {
        match self.player.take_screenshot(ScreenshotMode::Subtitles) {
            Ok(path) => self.show_toast(format!("اسکرین‌شات: {}", path.display())),
            Err(e) => self.show_toast(format!("خطا در اسکرین‌شات: {e}")),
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

    fn run_pro_action(&mut self, action: ProAction) {
        match action {
            #[cfg(windows)]
            ProAction::Defaults => {
                self.popup = ActivePopup::None;
                let portable = self.updater.install_kind() == vidu_updater::InstallKind::Portable;
                match crate::defaults::choose(&self.window, portable) {
                    Ok(crate::defaults::Outcome::Opened) => self.window.set_minimized(true),
                    Ok(crate::defaults::Outcome::Removed) => self.show_toast("ثبت نسخهٔ پرتابل حذف شد"),
                    Ok(crate::defaults::Outcome::Cancelled) => {}
                    Err(e) => self.show_toast(format!("خطای تنظیم پیش‌فرض ویندوز {e}")),
                }
            }
            ProAction::Idle => (),
            ProAction::Section(section) => self.menu.enter(Some(section)),
            ProAction::Back => if self.menu.section.is_some() {
                self.menu.enter(None);
            } else { self.popup = ActivePopup::None },
            ProAction::Exit => self.prepare_exit(true),
            ProAction::Pause => { let _ = self.player.toggle_pause(); }
            ProAction::Stop => { let _ = self.player.stop(); self.popup = ActivePopup::None; }
            ProAction::Next => { let _ = self.player.next(); }
            ProAction::Previous => { let _ = self.player.prev(); }
            ProAction::Speed => { let _ = self.player.cycle_speed(); }
            ProAction::Repeat => { self.player.toggle_repeat(); }
            ProAction::Shuffle => { self.player.toggle_shuffle(); }
            ProAction::ChapterNext => { let _ = self.player.next_chapter(); }
            ProAction::ChapterPrev => { let _ = self.player.prev_chapter(); }
            ProAction::AudioTracks => self.popup = ActivePopup::AudioTracks,
            ProAction::Subs => self.popup = ActivePopup::SubTracks,
            ProAction::AddSub => {
                if let Some(path) = open_media_dialog() {
                    if let Err(e) = self.player.add_subtitle(&path.to_string_lossy()) {
                        self.show_toast(e.to_string());
                    }
                }
            }
            ProAction::Mute => { let _ = self.player.toggle_mute(); }
            ProAction::Stats => {self.show_stats = !self.show_stats; self.popup = ActivePopup::None;}
            ProAction::Fullscreen => {self.toggle_fullscreen(); self.popup = ActivePopup::None;}
            ProAction::Memory => { if let Err(e) = self.player.cycle_profile(){self.show_toast(e.to_string());} }
            ProAction::AudioOnly => { if let Err(e) = self.player.set_audio_only(!self.player.config.audio_only_mode){self.show_toast(e.to_string());} }
            ProAction::About => self.show_toast(format!("Vidu {} · {}",env!("CARGO_PKG_VERSION"),self.player.snapshot.backend_name)),
            ProAction::Releases => { if let Err(e) = open_official_url(OFFICIAL_RELEASES_URL){self.show_toast(e.to_string());} }
            ProAction::Darker => {let _ = self.player.adjust_brightness(-5);}
            ProAction::ContrastDown => {let _ = self.player.adjust_contrast(-5);}
            ProAction::SaturationDown => {let _ = self.player.adjust_saturation(-5);}
            ProAction::ZoomIn => {let _ = self.player.adjust_video_zoom(0.1);}
            ProAction::ZoomOut => {let _ = self.player.adjust_video_zoom(-0.1);}
            ProAction::OpenFile => {
                self.popup = ActivePopup::None;
                if let Some(p) = open_media_dialog() {
                    self.open_file_path(p);
                }
            }
            ProAction::OpenUrl => {
                self.url_buffer.clear();
                self.popup = ActivePopup::UrlInput;
            }
            ProAction::ToggleDrawer => {
                self.popup = ActivePopup::None;
                self.show_drawer = !self.show_drawer;
            }
            ProAction::UpdateSettings => {
                self.popup = ActivePopup::UpdateSettings;
            }
            ProAction::Keymap => {
                self.player.config.keymap = match self.player.config.keymap {
                    KeymapMode::Mpv => KeymapMode::Legacy,
                    KeymapMode::Legacy => KeymapMode::Mpv,
                };
                let label = if self.player.config.keymap == KeymapMode::Mpv {
                    "کلیدها: استاندارد mpv"
                } else {
                    "کلیدها: قدیمی Vidu"
                };
                self.show_toast(label);
            }
            ProAction::Aspect => match self.player.cycle_aspect_ratio() {
                Ok(a) => self.show_toast(format!("نسبت تصویر: {}", a.label_fa())),
                Err(e) => self.show_toast(format!("{e}")),
            },
            ProAction::Hwdec => match self.player.cycle_hwdec_mode() {
                Ok(h) => self.show_toast(format!("دیکدر: {}", h.label_fa())),
                Err(e) => self.show_toast(format!("{e}")),
            },
            ProAction::AudioEq => match self.player.cycle_audio_eq() {
                Ok(eq) => self.show_toast(format!("اکولایزر: {}", eq.label_fa())),
                Err(e) => self.show_toast(format!("{e}")),
            },
            ProAction::AudioChannels => match self.player.cycle_audio_channels() {
                Ok(ch) => self.show_toast(format!("کانال صدا: {}", ch.label_fa())),
                Err(e) => self.show_toast(format!("{e}")),
            },
            ProAction::PitchCorrection => match self.player.toggle_pitch_correction() {
                Ok(on) => self.show_toast(if on { "تصحیح زیر و بمی: روشن" } else { "تصحیح زیر و بمی: خاموش" }),
                Err(e) => self.show_toast(format!("{e}")),
            },
            ProAction::SubVisibility => match self.player.toggle_sub_visibility() {
                Ok(vis) => self.show_toast(if vis { "زیرنویس: روشن" } else { "زیرنویس: مخفی" }),
                Err(e) => self.show_toast(format!("{e}")),
            },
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
                    self.show_toast(format!("تأخیر زیرنویس: {v:+.1}s"));
                }
            }
            ProAction::SubDelayUp => {
                if let Ok(v) = self.player.adjust_sub_delay(0.5) {
                    self.show_toast(format!("تأخیر زیرنویس: {v:+.1}s"));
                }
            }
            ProAction::AudioDelayDown => {
                let next = self.player.snapshot.audio_delay_secs - 0.1;
                match self.player.set_audio_delay(next) {
                    Ok(()) => self.show_toast(format!("تأخیر صدا: {next:+.1}s")),
                    Err(e) => self.show_toast(format!("{e}")),
                }
            }
            ProAction::AudioDelayUp => {
                let next = self.player.snapshot.audio_delay_secs + 0.1;
                match self.player.set_audio_delay(next) {
                    Ok(()) => self.show_toast(format!("تأخیر صدا: {next:+.1}s")),
                    Err(e) => self.show_toast(format!("{e}")),
                }
            }
            ProAction::Rotate => match self.player.cycle_video_rotate() {
                Ok(d) => self.show_toast(format!("چرخش: {d}°")),
                Err(e) => self.show_toast(format!("{e}")),
            },
            ProAction::HFlip => match self.player.toggle_hflip() {
                Ok(on) => self.show_toast(if on { "آینه افقی: روشن" } else { "آینه افقی: خاموش" }),
                Err(e) => self.show_toast(format!("{e}")),
            },
            ProAction::Deinterlace => match self.player.toggle_deinterlace() {
                Ok(on) => self.show_toast(if on { "Deinterlace: روشن" } else { "Deinterlace: خاموش" }),
                Err(_) => self.show_toast("این قابلیت در موتور بومی فعلاً غیرفعال است"),
            },
            ProAction::Deband => match self.player.toggle_deband() {
                Ok(on) => self.show_toast(if on { "Deband: روشن" } else { "Deband: خاموش" }),
                Err(_) => self.show_toast("این قابلیت در موتور بومی فعلاً غیرفعال است"),
            },
            ProAction::ToneMapping => match self.player.cycle_tone_mapping() {
                Ok(tm) => self.show_toast(format!("HDR: {}", tm.label_fa())),
                Err(_) => self.show_toast("این قابلیت در موتور بومی فعلاً غیرفعال است"),
            },
            ProAction::AlwaysOnTop => {
                let ontop = self.player.toggle_ontop();
                self.window.set_window_level(if ontop {
                    WindowLevel::AlwaysOnTop
                } else {
                    WindowLevel::Normal
                });
                self.show_toast(if ontop { "همیشه رو: روشن" } else { "همیشه رو: خاموش" });
            }
            ProAction::AbLoop => {
                if let Ok(msg) = self.player.cycle_ab_loop() {
                    self.show_toast(msg);
                }
            }
            ProAction::SleepTimer => {
                let m = self.player.cycle_sleep_timer();
                self.show_toast(if m == 0 {
                    "تایمر خواب خاموش شد".into()
                } else {
                    format!("تایمر خواب: {m} دقیقه")
                });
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
            ProAction::Screenshot => self.capture_screenshot(),
            ProAction::ResetColor => {
                let _ = self.player.reset_video_color();
                let _ = self.player.adjust_video_zoom(-self.player.snapshot.video_zoom);
                self.show_toast("رنگ و زوم بازنشانی شد");
            }
        }
    }

    fn handle_click(&mut self, target: HitTarget) {
        match target {
            HitTarget::WelcomeOpen => {
                if let Some(p) = open_media_dialog() {
                    self.open_file_path(p);
                }
            }
            HitTarget::WelcomeUrl => {
                self.url_buffer.clear();
                self.popup = ActivePopup::UrlInput;
            }
            HitTarget::OscMenuBtn => self.toggle_pro_popup(),
            HitTarget::OscPrevBtn => { let _ = self.player.prev(); }
            HitTarget::OscNextBtn => { let _ = self.player.next(); }
            HitTarget::OscDrawerBtn => self.show_drawer = !self.show_drawer,
            HitTarget::OscPlayBtn => { let _ = self.player.toggle_pause(); }
            HitTarget::OscChPrevBtn => {
                if let Ok(Some(ch)) = self.player.prev_chapter() {
                    self.show_toast(format!("فصل {}: {}", ch.index + 1, ch.title));
                }
            }
            HitTarget::OscChNextBtn => {
                if let Ok(Some(ch)) = self.player.next_chapter() {
                    self.show_toast(format!("فصل {}: {}", ch.index + 1, ch.title));
                }
            }
            HitTarget::OscSeekBar => {
                self.dragging_seek = true;
                self.scrub_seek(self.cursor.0);
            }
            HitTarget::OscAudioBtn => {
                self.popup = if self.popup == ActivePopup::AudioTracks {
                    ActivePopup::None
                } else {
                    ActivePopup::AudioTracks
                };
            }
            HitTarget::OscSubBtn => {
                self.popup = if self.popup == ActivePopup::SubTracks {
                    ActivePopup::None
                } else {
                    ActivePopup::SubTracks
                };
            }
            HitTarget::OscMuteBtn => { let _ = self.player.toggle_mute(); }
            HitTarget::OscVolBar => {
                self.dragging_vol = true;
                self.scrub_vol(self.cursor.0);
            }
            HitTarget::OscFsBtn => self.toggle_fullscreen(),
            HitTarget::PlaylistClear => self.player.clear_playlist(),
            HitTarget::PlaylistRemove(i) => self.player.remove_playlist_item(i),
            HitTarget::PlaylistItem(i) => { let _ = self.player.play_index(i); }
            HitTarget::ProActionItem(act) => self.run_pro_action(act),
            HitTarget::PopupItem(id) => {
                match self.popup {
                    ActivePopup::AudioTracks => { let _ = self.player.select_audio_track(id); }
                    ActivePopup::SubTracks => { let _ = self.player.select_subtitle_track(id); }
                    _ => {}
                }
                self.popup = ActivePopup::None;
            }
            HitTarget::UrlSubmit => {
                let url = self.url_buffer.trim().to_string();
                self.url_buffer.clear();
                self.popup = ActivePopup::None;
                if !url.is_empty() {
                    self.open_source(url);
                }
            }
            HitTarget::UrlCancel => self.popup = ActivePopup::None,
            HitTarget::UrlPaste => {
                if let Some(clip) = read_clipboard_text() {
                    self.url_buffer = clip.trim().to_string();
                }
            }
            HitTarget::UpdateCornerBadge => {
                self.show_update_badge = false;
                if self.updater.snapshot.downloaded_file.is_some() {
                    self.popup = ActivePopup::UpdateReady;
                } else if self.updater.snapshot.downloading {
                    self.popup = ActivePopup::UpdateDownload;
                } else {
                    self.popup = ActivePopup::UpdatePrompt;
                }
            }
            HitTarget::UpdateDownloadNow => {
                if let Err(e) = self.updater.start_download() {
                    self.show_toast(format!("نصب خودکار مسدود شد: {e}"));
                } else {
                    self.popup = ActivePopup::UpdateDownload;
                }
            }
            HitTarget::UpdateRemindLater => {
                self.popup = ActivePopup::None;
                self.show_update_badge = true;
            }
            HitTarget::UpdateIgnoreVersion => {
                if let Some(ref rel) = self.updater.snapshot.available {
                    self.player.config.ignored_update_version = Some(rel.version.clone());
                    let _ = self.player.config.save(None);
                    self.show_toast(format!("نسخهٔ {} نادیده گرفته شد", rel.version));
                }
                self.show_update_badge = false;
                self.popup = ActivePopup::None;
            }
            HitTarget::UpdateOpenNotes => {
                let url = self
                    .updater
                    .snapshot
                    .available
                    .as_ref()
                    .map(|r| r.release_url.as_str())
                    .filter(|u| !u.is_empty())
                    .unwrap_or(OFFICIAL_RELEASES_URL);
                if let Err(e) = open_official_url(url) {
                    self.show_toast(format!("{e}"));
                }
            }
            HitTarget::UpdateCancelDl => {
                self.updater.cancel_download();
            }
            HitTarget::UpdateBackgroundDl => {
                self.popup = ActivePopup::None;
                self.show_toast("دانلود در پس‌زمینه ادامه دارد");
            }
            HitTarget::UpdateInstallNow => {
                let _ = self.player.save_state();
                match self.updater.apply_downloaded_now(true) {
                    Ok(()) => self.wants_exit = true,
                    Err(e) => self.show_toast(format!("خطا در اجرای نصب‌کننده: {e}")),
                }
            }
            HitTarget::UpdateInstallOnExit => {
                self.updater.snapshot.pending_install_on_exit = true;
                self.popup = ActivePopup::None;
                self.show_toast("به‌روزرسانی پس از خروج از Vidu انجام می‌شود");
            }
            HitTarget::UpdateReadyLater => {
                self.popup = ActivePopup::None;
                self.show_update_badge = true;
            }
            HitTarget::UpdateToggleAuto => {
                self.player.config.auto_check_updates = !self.player.config.auto_check_updates;
                let _ = self.player.config.save(None);
            }
            HitTarget::UpdateManualCheck => {
                if self.updater.snapshot.downloaded_file.is_some() {
                    self.popup = ActivePopup::UpdateReady;
                    return;
                }
                if self.updater.snapshot.downloading {
                    self.popup = ActivePopup::UpdateDownload;
                    return;
                }
                self.manual_check_pending = true;
                self.updater.trigger_check(true);
                self.show_toast("در حال بررسی نسخهٔ جدید...");
            }
            HitTarget::UpdateResetIgnored => {
                self.player.config.ignored_update_version = None;
                let _ = self.player.config.save(None);
                self.show_toast("فهرست نسخه‌های نادیده‌گرفته‌شده پاک شد");
            }
            HitTarget::UpdateClosePopup => {
                self.popup = ActivePopup::None;
            }
            HitTarget::None => {
                if self.popup != ActivePopup::None {
                    self.popup = ActivePopup::None;
                    return;
                }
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
                }
            }
        }
    }

    fn scrub_seek(&mut self, px: f32) {
        let dur = self.player.snapshot.duration_secs;
        if dur <= 0.0 || self.layout.osc_seekbar.w <= 1.0 {
            return;
        }
        let ratio = ((px - self.layout.osc_seekbar.x) / self.layout.osc_seekbar.w).clamp(0.0, 1.0);
        let _ = self.player.seek_exact(ratio as f64 * dur);
    }

    fn scrub_vol(&mut self, px: f32) {
        if self.layout.osc_volbar.w <= 1.0 {
            return;
        }
        let ratio = ((px - self.layout.osc_volbar.x) / self.layout.osc_volbar.w).clamp(0.0, 1.0);
        let _ = self.player.set_volume(ratio as f64 * 120.0);
    }

    fn compute_layout(&mut self, w: f32, h: f32) {
        let cx = w * 0.5;
        let cy = h * 0.5;
        self.layout.welcome_open = Rect::new(cx - 116.0, cy + 72.0, 132.0, 38.0);
        self.layout.welcome_url = Rect::new(cx + 26.0, cy + 72.0, 90.0, 38.0);

        // Floating 2-row bottombar OSC (mpv osc-layout=bottombar style)
        let pad_x = 12.0;
        let osc_w = (w - pad_x * 2.0).max(280.0);
        let osc_y = (h - OSC_HEIGHT - 10.0).max(8.0);
        self.layout.osc = Rect::new(pad_x, osc_y, osc_w, OSC_HEIGHT);

        // Row 1: menu | prev | next | playlist | title ... | cache
        let r1y = osc_y + 8.0;
        self.layout.osc_menu_btn = if self.player.snapshot.source.is_none() {
            Rect::new(18., 16., 92., 32.)
        } else {
            Rect::new(pad_x + 10.0, r1y, 58.0, 28.0)
        };
        self.layout.osc_prev_btn = Rect::new(pad_x + 74.0, r1y, 30.0, 28.0);
        self.layout.osc_next_btn = Rect::new(pad_x + 108.0, r1y, 30.0, 28.0);
        self.layout.osc_drawer_btn = Rect::new(pad_x + 144.0, r1y, 32.0, 28.0);

        // Row 2: play | (ch-/ch+) | elapsed | seekbar (LTR!) | remaining | audio | sub | mute | vol | fs
        let r2y = osc_y + 46.0;
        let mut lx = pad_x + 10.0;
        self.layout.osc_play_btn = Rect::new(lx, r2y - 2.0, 34.0, 34.0);
        lx += 40.0;
        if !self.player.snapshot.chapters.is_empty() {
            self.layout.osc_ch_prev_btn = Rect::new(lx, r2y + 2.0, 24.0, 26.0);
            self.layout.osc_ch_next_btn = Rect::new(lx + 26.0, r2y + 2.0, 24.0, 26.0);
            lx += 56.0;
        } else {
            self.layout.osc_ch_prev_btn = Rect::default();
            self.layout.osc_ch_next_btn = Rect::default();
        }
        let elapsed_w = 54.0;
        let seek_x = lx + elapsed_w + 6.0;

        let mut rx = pad_x + osc_w - 10.0;
        self.layout.osc_fs_btn = Rect::new(rx - 30.0, r2y + 1.0, 30.0, 28.0);
        rx -= 36.0;
        let vol_w = if w >= 720.0 { 74.0 } else { 44.0 };
        self.layout.osc_volbar = Rect::new(rx - vol_w, r2y + 6.0, vol_w, 18.0);
        rx -= vol_w + 4.0;
        self.layout.osc_mute_btn = Rect::new(rx - 28.0, r2y + 1.0, 28.0, 28.0);
        rx -= 34.0;
        self.layout.osc_sub_btn = Rect::new(rx - 36.0, r2y + 1.0, 36.0, 28.0);
        rx -= 42.0;
        self.layout.osc_audio_btn = Rect::new(rx - 44.0, r2y + 1.0, 44.0, 28.0);
        rx -= 50.0;
        let remain_w = 60.0;
        let seek_right = rx - remain_w - 6.0;
        self.layout.osc_seekbar = Rect::new(
            seek_x,
            r2y + 6.0,
            (seek_right - seek_x).max(40.0),
            18.0,
        );

        // Overlay playlist drawer (left-docked for RTL Persian flow, never shrinks video)
        self.layout.drawer_items.clear();
        self.layout.playlist_clear_btn = Rect::default();
        if self.show_drawer {
            let dw = 280.0_f32.min(w * 0.45);
            let dh = (osc_y - 24.0).max(160.0);
            self.layout.drawer = Rect::new(12.0, 12.0, dw, dh);
            self.layout.playlist_clear_btn = Rect::new(22.0, 20.0, 66.0, 26.0);
            let mut iy = 56.0;
            for idx in 0..self.player.playlist.len() {
                if iy + 46.0 > dh {
                    break;
                }
                let row = Rect::new(20.0, iy, dw - 16.0, 42.0);
                let rm = Rect::new(row.x + 6.0, row.center_y() - 11.0, 22.0, 22.0);
                self.layout.drawer_items.push((row, rm, idx));
                iy += 46.0;
            }
        } else {
            self.layout.drawer = Rect::default();
        }

        // Popups
        self.layout.popup_items.clear();
        self.layout.pro_items.clear();
        self.layout.popup_rect = Rect::default();
        self.layout.url_modal = Rect::default();

        // Corner non-intrusive update badge (works during playback & fullscreen!)
        if self.show_update_badge && self.updater.snapshot.available.is_some() {
            let bw = 250.0_f32.min((w - 24.0).max(160.0));
            self.layout.update_badge = Rect::new(w - bw - 14.0, 14.0, bw, 34.0);
        } else {
            self.layout.update_badge = Rect::default();
        }

        // Update modals (`UpdatePrompt`, `UpdateDownload`, `UpdateReady`, `UpdateSettings`)
        self.layout.upd_modal = Rect::default();
        self.layout.upd_btn_a = Rect::default();
        self.layout.upd_btn_b = Rect::default();
        self.layout.upd_btn_c = Rect::default();
        self.layout.upd_btn_d = Rect::default();
        self.layout.upd_close_btn = Rect::default();

        if matches!(
            self.popup,
            ActivePopup::UpdatePrompt
                | ActivePopup::UpdateDownload
                | ActivePopup::UpdateReady
                | ActivePopup::UpdateSettings
        ) {
            let mw = (w - 48.0).clamp(360.0, 520.0);
            let mh = match self.popup {
                ActivePopup::UpdatePrompt => 332.0,
                ActivePopup::UpdateDownload => 206.0,
                ActivePopup::UpdateReady => 190.0,
                ActivePopup::UpdateSettings => 300.0,
                _ => 200.0,
            };
            let mx = (w - mw) * 0.5;
            let my = (h - mh) * 0.5;
            self.layout.upd_modal = Rect::new(mx, my, mw, mh);
            self.layout.upd_close_btn = Rect::new(mx + 14.0, my + 12.0, 28.0, 28.0);
            match self.popup {
                ActivePopup::UpdatePrompt => {
                    let row1 = my + mh - 86.0;
                    let row2 = my + mh - 44.0;
                    let half = (mw - 42.0) * 0.5;
                    self.layout.upd_btn_a = Rect::new(mx + mw - 16.0 - half, row1, half, 34.0); // دانلود و به‌روزرسانی
                    self.layout.upd_btn_b = Rect::new(mx + 16.0, row1, half, 34.0); // بعداً یادآوری کن
                    self.layout.upd_btn_c = Rect::new(mx + mw - 16.0 - half, row2, half, 30.0); // این نسخه را نادیده بگیر
                    self.layout.upd_btn_d = Rect::new(mx + 16.0, row2, half, 30.0); // مشاهدهٔ تغییرات کامل
                }
                ActivePopup::UpdateDownload => {
                    let row = my + mh - 50.0;
                    let half = (mw - 42.0) * 0.5;
                    self.layout.upd_btn_a = Rect::new(mx + mw - 16.0 - half, row, half, 34.0); // ادامه در پس‌زمینه
                    self.layout.upd_btn_b = Rect::new(mx + 16.0, row, half, 34.0); // لغو
                }
                ActivePopup::UpdateReady => {
                    let row = my + mh - 52.0;
                    let bw = (mw - 48.0) / 3.0;
                    self.layout.upd_btn_a = Rect::new(mx + mw - 16.0 - bw, row, bw, 34.0); // نصب و اجرای مجدد
                    self.layout.upd_btn_b = Rect::new(mx + mw - 24.0 - bw * 2.0, row, bw, 34.0); // نصب بعد از خروج
                    self.layout.upd_btn_c = Rect::new(mx + 16.0, row, bw, 34.0); // بعداً
                }
                ActivePopup::UpdateSettings => {
                    let bx = mx + 20.0;
                    let bw = mw - 40.0;
                    self.layout.upd_btn_a = Rect::new(bx, my + 148.0, bw, 32.0); // بررسی خودکار
                    self.layout.upd_btn_b = Rect::new(bx, my + 188.0, bw, 32.0); // بررسی دستی
                    let half = (bw - 10.0) * 0.5;
                    self.layout.upd_btn_c = Rect::new(bx + half + 10.0, my + 228.0, half, 32.0); // تاریخچه تغییرات
                    self.layout.upd_btn_d = Rect::new(bx, my + 228.0, half, 32.0); // بازنشانی نادیده‌گرفته‌ها
                }
                _ => {}
            }
        }

        if self.popup == ActivePopup::ProControls {
            self.layout.pro_items = self.menu_rows();
            if self.player.snapshot.source.is_none() && self.menu.anchor.is_none() {
                self.menu.anchor = Some((18., 54.));
            }
            self.menu.arrange(&mut self.layout, w, h, osc_y);
        } else if self.popup == ActivePopup::UrlInput {
            let mw = (w - 64.0).clamp(320.0, 560.0);
            let mh = 162.0;
            let mx = (w - mw) * 0.5;
            let my = (h - mh) * 0.5;
            self.layout.url_modal = Rect::new(mx, my, mw, mh);
            self.layout.url_cancel_btn = Rect::new(mx + 18.0, my + mh - 48.0, 86.0, 32.0);
            self.layout.url_paste_btn = Rect::new(mx + 112.0, my + mh - 48.0, 96.0, 32.0);
            self.layout.url_submit_btn = Rect::new(mx + mw - 116.0, my + mh - 48.0, 98.0, 32.0);
        } else if matches!(self.popup, ActivePopup::AudioTracks | ActivePopup::SubTracks) {
            let (kind, anchor_right) = match self.popup {
                ActivePopup::AudioTracks => (TrackKind::Audio, self.layout.osc_audio_btn.right()),
                ActivePopup::SubTracks => (TrackKind::Subtitle, self.layout.osc_sub_btn.right()),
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
            let ph = 14.0 + entries.len() as f32 * 34.0;
            let px = (anchor_right - pw).clamp(12.0, (w - pw - 12.0).max(12.0));
            let py = (osc_y - ph - 8.0).max(12.0);
            self.layout.popup_rect = Rect::new(px, py, pw, ph);
            let mut ry = py + 7.0;
            for (id, label, selected) in entries {
                self.layout
                    .popup_items
                    .push((Rect::new(px + 8.0, ry, pw - 16.0, 30.0), id, label, selected));
                ry += 34.0;
            }
        }
    }

    fn hit_test(&self, px: f32, py: f32) -> HitTarget {
        if matches!(
            self.popup,
            ActivePopup::UpdatePrompt
                | ActivePopup::UpdateDownload
                | ActivePopup::UpdateReady
                | ActivePopup::UpdateSettings
        ) {
            if self.layout.upd_close_btn.contains(px, py) {
                return HitTarget::UpdateClosePopup;
            }
            if self.layout.upd_modal.contains(px, py) {
                return match self.popup {
                    ActivePopup::UpdatePrompt => {
                        if self.layout.upd_btn_a.contains(px, py) { HitTarget::UpdateDownloadNow }
                        else if self.layout.upd_btn_b.contains(px, py) { HitTarget::UpdateRemindLater }
                        else if self.layout.upd_btn_c.contains(px, py) { HitTarget::UpdateIgnoreVersion }
                        else if self.layout.upd_btn_d.contains(px, py) { HitTarget::UpdateOpenNotes }
                        else { HitTarget::None }
                    }
                    ActivePopup::UpdateDownload => {
                        if self.layout.upd_btn_a.contains(px, py) { HitTarget::UpdateBackgroundDl }
                        else if self.layout.upd_btn_b.contains(px, py) { HitTarget::UpdateCancelDl }
                        else { HitTarget::None }
                    }
                    ActivePopup::UpdateReady => {
                        if self.layout.upd_btn_a.contains(px, py) { HitTarget::UpdateInstallNow }
                        else if self.layout.upd_btn_b.contains(px, py) { HitTarget::UpdateInstallOnExit }
                        else if self.layout.upd_btn_c.contains(px, py) { HitTarget::UpdateReadyLater }
                        else { HitTarget::None }
                    }
                    ActivePopup::UpdateSettings => {
                        if self.layout.upd_btn_a.contains(px, py) { HitTarget::UpdateToggleAuto }
                        else if self.layout.upd_btn_b.contains(px, py) { HitTarget::UpdateManualCheck }
                        else if self.layout.upd_btn_c.contains(px, py) { HitTarget::UpdateOpenNotes }
                        else if self.layout.upd_btn_d.contains(px, py) { HitTarget::UpdateResetIgnored }
                        else { HitTarget::None }
                    }
                    _ => HitTarget::None,
                };
            }
            return HitTarget::None;
        }
        if self.show_update_badge && self.layout.update_badge.contains(px, py) {
            return HitTarget::UpdateCornerBadge;
        }
        if self.popup == ActivePopup::ProControls {
            if !self.layout.popup_rect.contains(px,py) { return HitTarget::None; }
            for (r,act,_,_,enabled) in &self.layout.pro_items {
                if *enabled && r.contains(px,py) {return HitTarget::ProActionItem(*act);}
            }
            return HitTarget::ProActionItem(ProAction::Idle);
        }
        if self.popup == ActivePopup::UrlInput {
            if self.layout.url_submit_btn.contains(px, py) { return HitTarget::UrlSubmit; }
            if self.layout.url_cancel_btn.contains(px, py) { return HitTarget::UrlCancel; }
            if self.layout.url_paste_btn.contains(px, py) { return HitTarget::UrlPaste; }
            return HitTarget::None;
        }
        if matches!(self.popup, ActivePopup::AudioTracks | ActivePopup::SubTracks)
            && self.layout.popup_rect.contains(px, py)
        {
            for (r, id, _, _) in &self.layout.popup_items {
                if r.contains(px, py) { return HitTarget::PopupItem(*id); }
            }
            return HitTarget::None;
        }
        if self.show_drawer && self.layout.drawer.contains(px, py) {
            if !self.player.playlist.is_empty() && self.layout.playlist_clear_btn.contains(px, py) {
                return HitTarget::PlaylistClear;
            }
            for (row, rm, idx) in &self.layout.drawer_items {
                if rm.contains(px, py) { return HitTarget::PlaylistRemove(*idx); }
                if row.contains(px, py) { return HitTarget::PlaylistItem(*idx); }
            }
            return HitTarget::None;
        }
        if self.player.snapshot.source.is_none() {
            if self.layout.osc_menu_btn.contains(px, py) { return HitTarget::OscMenuBtn; }
            if self.layout.welcome_open.contains(px, py) { return HitTarget::WelcomeOpen; }
            if self.layout.welcome_url.contains(px, py) { return HitTarget::WelcomeUrl; }
            return HitTarget::None;
        }
        if self.layout.osc.contains(px, py) {
            if self.layout.osc_menu_btn.contains(px, py) { return HitTarget::OscMenuBtn; }
            if self.layout.osc_prev_btn.contains(px, py) { return HitTarget::OscPrevBtn; }
            if self.layout.osc_next_btn.contains(px, py) { return HitTarget::OscNextBtn; }
            if self.layout.osc_drawer_btn.contains(px, py) { return HitTarget::OscDrawerBtn; }
            if self.layout.osc_play_btn.contains(px, py) { return HitTarget::OscPlayBtn; }
            if self.layout.osc_ch_prev_btn.contains(px, py) { return HitTarget::OscChPrevBtn; }
            if self.layout.osc_ch_next_btn.contains(px, py) { return HitTarget::OscChNextBtn; }
            if self.layout.osc_seekbar.contains(px, py) { return HitTarget::OscSeekBar; }
            if self.layout.osc_audio_btn.contains(px, py) { return HitTarget::OscAudioBtn; }
            if self.layout.osc_sub_btn.contains(px, py) { return HitTarget::OscSubBtn; }
            if self.layout.osc_mute_btn.contains(px, py) { return HitTarget::OscMuteBtn; }
            if self.layout.osc_volbar.contains(px, py) { return HitTarget::OscVolBar; }
            if self.layout.osc_fs_btn.contains(px, py) { return HitTarget::OscFsBtn; }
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

        let snap = &self.player.snapshot;
        let is_video_active = self.player.is_real_engine()
            && snap.source.is_some()
            && !snap.audio_only
            && !snap.kind.is_audio_only();

        // Video ALWAYS occupies 100% of the window and stays visible behind menus/OSC/subtitles!
        if let Some(ref host) = self.video_host {
            host.set_bounds(0, 0, size.width as i32, size.height as i32, is_video_active);
        }

        let osc_alpha = self.compute_osc_alpha();
        self.last_osc_alpha = osc_alpha;
        self.last_pos_drawn = self.player.snapshot.position_secs;
        self.last_sub_drawn = self.player.snapshot.active_subtitle.clone();

        let sub_text = if self.player.snapshot.sub_style.visible {
            self.player.snapshot.active_subtitle.as_deref()
        } else {
            None
        };
        let needs_overlay = osc_alpha > 0.01
            || sub_text.is_some()
            || self.popup != ActivePopup::None
            || self.show_drawer
            || self.show_stats
            || self.show_update_badge
            || self.toast.is_some();

        let paint = |oc: &mut Canvas<'_>, text: &mut TextRenderer| {
            if let Some(sub) = sub_text {
                let sub_bottom = if osc_alpha > 0.05 {
                    self.layout.osc.y - 16.0
                } else {
                    h - 28.0
                };
                let font_sz = (24.0 * self.player.snapshot.sub_style.scale as f32).clamp(14.0, 56.0);
                text.draw_subtitle_outlined(oc, sub, 0.0, w, sub_bottom, font_sz, 1.0);
            }

            if osc_alpha > 0.01 && self.player.snapshot.source.is_some() {
                draw_floating_osc(
                    &self.player,
                    &self.layout,
                    self.hover,
                    self.cursor,
                    self.dragging_seek,
                    self.popup,
                    osc_alpha,
                    text,
                    oc,
                );
            }
            if self.show_drawer {
                draw_overlay_drawer(&self.player, &self.layout, self.hover, text, oc);
            }
            draw_popup(&self.layout, self.popup, self.hover, &self.url_buffer, text, oc);
            draw_updater_ui(
                &self.updater,
                &self.player.config,
                &self.layout,
                self.popup,
                self.hover,
                self.show_update_badge,
                text,
                oc,
            );
            if self.show_stats {
                draw_stats_overlay(&self.player, w, text, oc);
            }
            draw_toast(&self.toast, w, text, oc);
        };
        // A libmpv X11 child covers the base window. Submit the same
        // premultiplied BGRA controls directly to its compositor.
        #[cfg(all(target_os = "linux", target_endian = "little"))]
        if is_video_active && snap.backend_name == "libmpv" && self.video_host.is_some() {
            if needs_overlay {
                self.overlay_buf.resize(size.width as usize * size.height as usize, 0);
                let mut oc = Canvas::new_argb(&mut self.overlay_buf, size.width as usize, size.height as usize);
                oc.clear_transparent();
                paint(&mut oc, &mut self.text);
                // mpv_command copies the pixels synchronously before returning.
                let _ = self.player.send_raw_command(&[
                    "overlay-add", "0", "0", "0", &format!("&{}", self.overlay_buf.as_ptr() as usize),
                    "0", "bgra", &size.width.to_string(), &size.height.to_string(),
                    &(size.width * 4).to_string(),
                ]);
            } else if !self.overlay_buf.is_empty() {
                let _ = self.player.send_raw_command(&["overlay-remove", "0"]);
                self.overlay_buf.clear();
            }
            return;
        }
        // Paint opaque base window (minimal welcome screen, audio visualizer, or black backing for video).
        let (Some(nw), Some(nh)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return;
        };
        if self.surface.resize(nw, nh).is_ok() {
            if let Ok(mut buffer) = self.surface.buffer_mut() {
                let mut canvas = Canvas::new(&mut buffer, size.width as usize, size.height as usize);
                if is_video_active {
                    canvas.clear(Rgb::hex(0x080A0F));
                } else {
                    draw_base_stage(
                        &self.player,
                        &self.layout,
                        self.hover,
                        &mut self.text,
                        &mut canvas,
                    );
                }
                if self.overlay_host.is_none() {
                    paint(&mut canvas,&mut self.text);
                }
                let _ = buffer.present();
            }
        }

        if let Some(ref ov) = self.overlay_host {
            if !needs_overlay {
                ov.hide();
                return;
            }
            let total = size.width as usize * size.height as usize;
            if self.overlay_buf.len() != total {
                self.overlay_buf.resize(total, 0);
            }
            let mut oc = Canvas::new_argb(&mut self.overlay_buf, size.width as usize, size.height as usize);
            oc.clear_transparent();

            paint(&mut oc,&mut self.text);
            ov.present_argb(&self.overlay_buf, size.width, size.height);
        }
    }
}

fn draw_base_stage(
    player: &ViduPlayer,
    layout: &Layout,
    hover: HitTarget,
    text: &mut TextRenderer,
    canvas: &mut Canvas<'_>,
) {
    let w = canvas.width as f32;
    let h = canvas.height as f32;
    let cx = w * 0.5;
    let cy = h * 0.5;
    canvas.fill_vertical_gradient(Rect::new(0.0, 0.0, w, h), BG_STAGE, BG_VOID, 1.0);

    let snap = &player.snapshot;
    if snap.source.is_none() {
        let button = layout.osc_menu_btn;
        draw_icon_btn(canvas, button, hover == HitTarget::OscMenuBtn, 1.);
        menu::icon(canvas,button.x+5.,button.y+4.);
        text.draw_text_rtl(canvas, "منو",button.x+33.,button.y+5.,button.w-47.,14.,TEXT_PRIMARY);
        canvas.fill_radial_glow(cx, cy - 30.0, 220.0, ACCENT_BLUE, 0.14);
        for (i,pixel) in include_bytes!("../../../assets/icons/window.rgba").chunks_exact(4).enumerate() {
            canvas.blend_px(cx as i32-38+(i%76) as i32, cy as i32-104+(i/76) as i32,
                Rgb{r:pixel[0],g:pixel[1],b:pixel[2]},pixel[3] as f32/255.0);
        }
        text.draw_text(canvas, "VIDU", 24.0, cy - 12.0, w - 48.0, 28.0, TEXT_PRIMARY, true);
        if let Some(ref err) = snap.last_error {
            let err_box = Rect::new((cx - 260.0).max(16.0), cy + 28.0, (w - 32.0).min(520.0), 36.0);
            canvas.fill_round_rect(err_box, 10.0, Rgb::hex(0x3B141A), 0.92);
            canvas.stroke_round_rect(err_box, 10.0, 1.0, ACCENT_RED, 0.8);
            text.draw_text(canvas, err, err_box.x + 12.0, err_box.y + 9.0, err_box.w - 24.0, 12.0, ACCENT_RED, true);
        } else {
            text.draw_text(
                canvas,
                "فایل ویدیو یا صوت را اینجا رها کنید",
                24.0,
                cy + 28.0,
                w - 48.0,
                14.5,
                TEXT_SECONDARY,
                true,
            );
        }

        draw_pill_btn(text, canvas, layout.welcome_open, "باز کردن فایل", hover == HitTarget::WelcomeOpen, true, true, 1.0);
        draw_pill_btn(text, canvas, layout.welcome_url, "لینک", hover == HitTarget::WelcomeUrl, false, true, 1.0);
        return;
    }

    // Audio-only or explicit `--mock` stage
    canvas.fill_radial_glow(cx, cy, 200.0, ACCENT_CYAN, 0.14);
    text.draw_text(canvas, &snap.title, 24.0, cy - 16.0, w - 48.0, 20.0, TEXT_PRIMARY, true);
    let sub = if snap.audio_only || snap.kind.is_audio_only() {
        format!("{} • فقط صدا", snap.audio_codec.as_deref().unwrap_or("audio"))
    } else {
        format!("{}×{} • {}", snap.video_width, snap.video_height, snap.backend_name)
    };
    text.draw_text(canvas, &sub, 24.0, cy + 18.0, w - 48.0, 13.0, ACCENT_CYAN, true);
}

#[allow(clippy::too_many_arguments)]
fn draw_floating_osc(
    player: &ViduPlayer,
    layout: &Layout,
    hover: HitTarget,
    cursor: (f32, f32),
    dragging_seek: bool,
    popup: ActivePopup,
    alpha: f32,
    text: &mut TextRenderer,
    canvas: &mut Canvas<'_>,
) {
    let o = layout.osc;
    canvas.fill_round_rect(o, 14.0, Rgb::hex(0x0D121B), 0.78 * alpha);
    canvas.stroke_round_rect(o, 14.0, 1.0, BORDER_STRONG, 0.65 * alpha);

    let snap = &player.snapshot;
    // Row 1: Menu | Prev | Next | Playlist | Title (RTL) | Cache/Queue pill
    draw_pill_btn(text, canvas, layout.osc_menu_btn, "منو", hover == HitTarget::OscMenuBtn, popup == ActivePopup::ProControls, true, alpha);
    draw_icon_btn(canvas, layout.osc_prev_btn, hover == HitTarget::OscPrevBtn, alpha);
    canvas.icon_prev(layout.osc_prev_btn.center_x(), layout.osc_prev_btn.center_y(), 13.0, TEXT_PRIMARY);
    draw_icon_btn(canvas, layout.osc_next_btn, hover == HitTarget::OscNextBtn, alpha);
    canvas.icon_next(layout.osc_next_btn.center_x(), layout.osc_next_btn.center_y(), 13.0, TEXT_PRIMARY);
    draw_icon_btn(canvas, layout.osc_drawer_btn, hover == HitTarget::OscDrawerBtn, alpha);
    canvas.icon_playlist(layout.osc_drawer_btn.center_x(), layout.osc_drawer_btn.center_y(), 13.0, TEXT_PRIMARY);

    let cache_w = 88.0;
    let cache_txt = format!("{:.1} MiB", snap.queued_packet_bytes as f64 / (1024.0 * 1024.0));
    text.draw_text(canvas, &cache_txt, o.right() - cache_w - 8.0, o.y + 13.0, cache_w, 11.5, ACCENT_CYAN, true);

    let title_x = layout.osc_drawer_btn.right() + 10.0;
    let title_w = (o.right() - cache_w - 16.0 - title_x).max(40.0);
    text.draw_text_rtl(canvas, &snap.title, title_x, o.y + 12.0, title_w, 13.0, TEXT_PRIMARY);

    // Row 2: Play/Pause | Chapters | Elapsed (LTR) | Seekbar (LTR) | Remaining (LTR) | Audio | Sub | Mute | Vol | FS
    canvas.fill_circle_gradient(layout.osc_play_btn.center_x(), layout.osc_play_btn.center_y(), 17.0, ACCENT_CYAN, ACCENT_BLUE, 0.96 * alpha);
    if snap.status == PlaybackStatus::Playing {
        canvas.icon_pause(layout.osc_play_btn.center_x(), layout.osc_play_btn.center_y(), 13.0, BG_VOID);
    } else {
        canvas.icon_play(layout.osc_play_btn.center_x(), layout.osc_play_btn.center_y(), 13.0, BG_VOID);
    }

    if layout.osc_ch_prev_btn.w > 1.0 {
        draw_pill_btn(text, canvas, layout.osc_ch_prev_btn, "‹", hover == HitTarget::OscChPrevBtn, false, true, alpha);
        draw_pill_btn(text, canvas, layout.osc_ch_next_btn, "›", hover == HitTarget::OscChNextBtn, false, true, alpha);
    }

    let sb = layout.osc_seekbar;
    // LTR timestamps anchored tightly outside the LTR seekbar
    let elapsed_txt = format_timestamp(snap.position_secs);
    let rem_secs = (snap.duration_secs - snap.position_secs).max(0.0);
    let rem_txt = format!("-{}", format_timestamp(rem_secs));
    text.draw_text(canvas, &elapsed_txt, sb.x - 58.0, sb.y + 1.0, 52.0, 11.5, TEXT_PRIMARY, true);
    text.draw_text(canvas, &rem_txt, sb.right() + 6.0, sb.y + 1.0, 56.0, 11.5, TEXT_SECONDARY, true);

    let track_h = if hover == HitTarget::OscSeekBar || dragging_seek { 7.0 } else { 5.0 };
    let track_r = Rect::new(sb.x, sb.center_y() - track_h * 0.5, sb.w, track_h);
    canvas.fill_round_rect(track_r, track_h * 0.5, BORDER_STRONG, 0.85 * alpha);
    let fill_w = sb.w * snap.progress() as f32;
    if fill_w > 1.0 {
        canvas.fill_round_rect_gradient(Rect::new(track_r.x, track_r.y, fill_w, track_h), track_h * 0.5, ACCENT_CYAN, ACCENT_BLUE, alpha);
    }
    canvas.fill_circle(sb.x + fill_w, track_r.center_y(), if dragging_seek { 7.0 } else { 5.0 }, TEXT_PRIMARY, alpha);

    if hover == HitTarget::OscSeekBar && snap.duration_secs > 0.0 {
        let ratio = ((cursor.0 - sb.x) / sb.w).clamp(0.0, 1.0);
        let ts = format_timestamp(ratio as f64 * snap.duration_secs);
        let tw = 54.0;
        let tx = (cursor.0 - tw * 0.5).clamp(o.x + 8.0, o.right() - tw - 8.0);
        let tr = Rect::new(tx, o.y - 26.0, tw, 22.0);
        canvas.fill_round_rect(tr, 6.0, Rgb::hex(0x0D121B), 0.92 * alpha);
        text.draw_text(canvas, &ts, tr.x + 2.0, tr.y + 3.0, tr.w - 4.0, 11.5, TEXT_PRIMARY, true);
    }

    draw_pill_btn(text, canvas, layout.osc_audio_btn, "صدا", hover == HitTarget::OscAudioBtn, popup == ActivePopup::AudioTracks, true, alpha);
    draw_pill_btn(text, canvas, layout.osc_sub_btn, "CC", hover == HitTarget::OscSubBtn, popup == ActivePopup::SubTracks || snap.selected_sub_track.is_some(), true, alpha);

    draw_icon_btn(canvas, layout.osc_mute_btn, hover == HitTarget::OscMuteBtn, alpha);
    canvas.icon_volume(layout.osc_mute_btn.center_x(), layout.osc_mute_btn.center_y(), 13.0, snap.muted || snap.volume <= 0.1, if snap.muted { ACCENT_RED } else { TEXT_PRIMARY });

    let vb = layout.osc_volbar;
    let vy = vb.center_y() - 2.0;
    canvas.fill_round_rect(Rect::new(vb.x, vy, vb.w, 4.0), 2.0, BORDER_STRONG, 0.9 * alpha);
    let vr = if snap.muted { 0.0 } else { (snap.volume as f32 / 120.0).clamp(0.0, 1.0) };
    if vr > 0.01 {
        canvas.fill_round_rect(Rect::new(vb.x, vy, vb.w * vr, 4.0), 2.0, ACCENT_CYAN, alpha);
    }
    canvas.fill_circle(vb.x + vb.w * vr, vb.center_y(), 4.5, TEXT_PRIMARY, alpha);

    draw_icon_btn(canvas, layout.osc_fs_btn, hover == HitTarget::OscFsBtn, alpha);
    canvas.icon_fullscreen(layout.osc_fs_btn.center_x(), layout.osc_fs_btn.center_y(), 13.0, TEXT_PRIMARY);
}

fn draw_overlay_drawer(
    player: &ViduPlayer,
    layout: &Layout,
    hover: HitTarget,
    text: &mut TextRenderer,
    canvas: &mut Canvas<'_>,
) {
    let d = layout.drawer;
    canvas.fill_round_rect(d, 14.0, Rgb::hex(0x0D121B), 0.88);
    canvas.stroke_round_rect(d, 14.0, 1.0, BORDER_STRONG, 0.85);
    text.draw_text_rtl(canvas, &format!("لیست پخش ({})", player.playlist.len()), d.x + 84.0, d.y + 12.0, d.w - 98.0, 13.5, TEXT_PRIMARY);
    if !player.playlist.is_empty() {
        draw_pill_btn(text, canvas, layout.playlist_clear_btn, "پاک", hover == HitTarget::PlaylistClear, false, true, 1.0);
    }
    let cur = player.playlist.current_index();
    for (row, rm, idx) in &layout.drawer_items {
        let Some(item) = player.playlist.items().get(*idx) else { continue };
        let is_cur = Some(*idx) == cur;
        let bg = if is_cur { BG_SURFACE_ACTIVE } else if hover == HitTarget::PlaylistItem(*idx) { BG_SURFACE_HOVER } else { BG_PANEL_ALT };
        canvas.fill_round_rect(*row, 9.0, bg, 0.88);
        text.draw_text_rtl(canvas, &item.title, row.x + 30.0, row.y + 6.0, row.w - 40.0, 12.0, if is_cur { ACCENT_CYAN } else { TEXT_PRIMARY });
        text.draw_text_rtl(canvas, item.kind.label_fa(), row.x + 30.0, row.y + 23.0, row.w - 40.0, 10.5, TEXT_MUTED);
        canvas.draw_line(rm.center_x() - 4.0, rm.center_y() - 4.0, rm.center_x() + 4.0, rm.center_y() + 4.0, 1.4, if hover == HitTarget::PlaylistRemove(*idx) { ACCENT_RED } else { TEXT_MUTED }, 0.9);
        canvas.draw_line(rm.center_x() + 4.0, rm.center_y() - 4.0, rm.center_x() - 4.0, rm.center_y() + 4.0, 1.4, if hover == HitTarget::PlaylistRemove(*idx) { ACCENT_RED } else { TEXT_MUTED }, 0.9);
    }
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
        menu::draw(layout,hover,text,canvas);
        return;
    }

    if popup == ActivePopup::UrlInput {
        let mr = layout.url_modal;
        canvas.fill_rect(Rect::new(0.0, 0.0, canvas.width as f32, canvas.height as f32), BG_VOID, 0.55);
        canvas.fill_round_rect(mr, 16.0, BG_PANEL, 0.98);
        canvas.stroke_round_rect(mr, 16.0, 1.2, BORDER_STRONG, 1.0);
        text.draw_text_rtl(canvas, "باز کردن لینک استریم (HLS / RTSP / HTTP)", mr.x + 18.0, mr.y + 18.0, mr.w - 36.0, 13.5, TEXT_PRIMARY);
        let input = Rect::new(mr.x + 18.0, mr.y + 56.0, mr.w - 36.0, 38.0);
        canvas.fill_round_rect(input, 9.0, BG_STAGE, 1.0);
        canvas.stroke_round_rect(input, 9.0, 1.2, ACCENT_CYAN, 0.8);
        let disp = if url_buffer.is_empty() { "https://example.com/stream.m3u8" } else { url_buffer };
        text.draw_text(canvas, disp, input.x + 12.0, input.y + 9.0, input.w - 24.0, 13.0, if url_buffer.is_empty() { TEXT_MUTED } else { TEXT_PRIMARY }, false);
        draw_pill_btn(text, canvas, layout.url_cancel_btn, "لغو", hover == HitTarget::UrlCancel, false, true, 1.0);
        draw_pill_btn(text, canvas, layout.url_paste_btn, "چسباندن", hover == HitTarget::UrlPaste, false, true, 1.0);
        draw_pill_btn(text, canvas, layout.url_submit_btn, "پخش", hover == HitTarget::UrlSubmit, true, true, 1.0);
        return;
    }

    if popup == ActivePopup::None || layout.popup_rect.w <= 1.0 {
        return;
    }
    let pr = layout.popup_rect;
    canvas.fill_round_rect(pr, 12.0, Rgb::hex(0x0D121B), 0.92);
    canvas.stroke_round_rect(pr, 12.0, 1.0, BORDER_STRONG, 0.95);
    for (r, id, label, selected) in &layout.popup_items {
        let hovered = hover == HitTarget::PopupItem(*id);
        let bg = if *selected { BG_SURFACE_ACTIVE } else if hovered { BG_SURFACE_HOVER } else { BG_PANEL_ALT };
        canvas.fill_round_rect(*r, 7.0, bg, 0.9);
        text.draw_text_rtl(canvas, label, r.x + 10.0, r.y + 6.0, r.w - 20.0, 12.5, if *selected { ACCENT_CYAN } else { TEXT_PRIMARY });
    }
}

fn draw_stats_overlay(player: &ViduPlayer, w: f32, text: &mut TextRenderer, canvas: &mut Canvas<'_>) {
    let s = &player.snapshot;
    let lines = [
        format!("Engine: {} ({})", s.backend_name, if s.mpv_available { "active" } else { "inactive" }),
        format!("Profile: {} | Queue: {:.2} MiB | LiveFrames: {}", s.profile.label_en(), s.queued_packet_bytes as f64 / (1024.0 * 1024.0), s.live_video_frames),
        format!("Video: {}x{} | {} | {:.2} fps | {}", s.video_width, s.video_height, s.video_codec.as_deref().unwrap_or("-"), s.fps, s.hwdec_active.as_deref().unwrap_or("-")),
        format!("Frames: presented={} dropped={} | AudioSamples: {}", s.presented_frames, s.dropped_frames, s.consumed_audio_samples),
        format!("Audio: {} | EQ: {} | Vol: {:.0}% | Speed: {:.2}x", s.audio_codec.as_deref().unwrap_or("-"), s.audio_eq.label_en(), s.volume, s.speed),
        format!("Gen: {} | Repeat: {:?}", s.generation, player.playlist.repeat),
    ];
    let pw = 420.0_f32.min((w - 24.0).max(240.0));
    let ph = 24.0 + lines.len() as f32 * 20.0;
    let r = Rect::new(w - pw - 14.0, 14.0, pw, ph);
    canvas.fill_round_rect(r, 12.0, Rgb::hex(0x06080C), 0.84);
    canvas.stroke_round_rect(r, 12.0, 1.0, ACCENT_CYAN, 0.65);
    for (i, line) in lines.iter().enumerate() {
        text.draw_text(canvas, line, r.x + 12.0, r.y + 10.0 + i as f32 * 20.0, r.w - 24.0, 11.5, if i == 0 { ACCENT_CYAN } else { TEXT_PRIMARY }, false);
    }
}

fn draw_toast(toast: &Option<(String, Instant)>, w: f32, text: &mut TextRenderer, canvas: &mut Canvas<'_>) {
    let Some((msg, _)) = toast else { return };
    let tw = w.min(540.0).max(200.0);
    let r = Rect::new((w - tw) * 0.5, 16.0, tw, 34.0);
    canvas.fill_round_rect(r, 17.0, Rgb::hex(0x0D121B), 0.9);
    canvas.stroke_round_rect(r, 17.0, 1.0, BORDER_STRONG, 0.85);
    text.draw_text(canvas, msg, r.x + 14.0, r.y + 8.0, r.w - 28.0, 12.0, TEXT_PRIMARY, true);
}

#[allow(clippy::too_many_arguments)]
fn draw_updater_ui(
    updater: &UpdateManager,
    config: &ViduConfig,
    layout: &Layout,
    popup: ActivePopup,
    hover: HitTarget,
    show_badge: bool,
    text: &mut TextRenderer,
    canvas: &mut Canvas<'_>,
) {
    // Non-intrusive corner badge during playback / fullscreen.
    if show_badge && layout.update_badge.w > 1.0 {
        let b = layout.update_badge;
        let bg = if hover == HitTarget::UpdateCornerBadge {
            BG_SURFACE_ACTIVE
        } else {
            Rgb::hex(0x0D121B)
        };
        canvas.fill_round_rect(b, 17.0, bg, 0.9);
        canvas.stroke_round_rect(b, 17.0, 1.0, ACCENT_CYAN, 0.85);
        text.draw_text(
            canvas,
            "نسخهٔ جدید ویدو آمادهٔ دریافته.",
            b.x + 10.0,
            b.y + 8.0,
            b.w - 20.0,
            11.5,
            ACCENT_CYAN,
            true,
        );
    }

    if !matches!(
        popup,
        ActivePopup::UpdatePrompt
            | ActivePopup::UpdateDownload
            | ActivePopup::UpdateReady
            | ActivePopup::UpdateSettings
    ) || layout.upd_modal.w <= 1.0
    {
        return;
    }

    let m = layout.upd_modal;
    canvas.fill_round_rect(m, 16.0, Rgb::hex(0x0E131D), 0.97);
    canvas.stroke_round_rect(m, 16.0, 1.2, BORDER_STRONG, 1.0);

    // Close `×` button on top-left (RTL modal layout)
    let cl = layout.upd_close_btn;
    draw_icon_btn(canvas, cl, hover == HitTarget::UpdateClosePopup, 1.0);
    canvas.draw_line(cl.center_x() - 4.0, cl.center_y() - 4.0, cl.center_x() + 4.0, cl.center_y() + 4.0, 1.5, TEXT_SECONDARY, 1.0);
    canvas.draw_line(cl.center_x() + 4.0, cl.center_y() - 4.0, cl.center_x() - 4.0, cl.center_y() + 4.0, 1.5, TEXT_SECONDARY, 1.0);

    let snap = &updater.snapshot;
    match popup {
        ActivePopup::UpdatePrompt => {
            // Vidu logo badge on top-right
            let logo = Rect::new(m.right() - 48.0, m.y + 14.0, 32.0, 32.0);
            canvas.fill_round_rect_gradient(logo, 9.0, ACCENT_CYAN, ACCENT_BLUE, 1.0);
            canvas.icon_play(logo.center_x(), logo.center_y(), 13.0, BG_VOID);

            text.draw_text_rtl(canvas, "نسخهٔ جدید ویدو آماده‌ست!", m.x + 52.0, m.y + 18.0, m.w - 110.0, 15.0, TEXT_PRIMARY);

            let (new_ver, size_txt, verified, err_msg, bullets) = if let Some(ref rel) = snap.available {
                let sz = snap
                    .matching_asset
                    .as_ref()
                    .map(|a| format_bytes(a.size))
                    .unwrap_or_else(|| "نامشخص".into());
                (
                    rel.version.clone(),
                    sz,
                    rel.manifest_verified,
                    rel.verification_error.clone(),
                    rel.manifest.change_bullets(4),
                )
            } else {
                ("-".into(), "-".into(), false, None, Vec::new())
            };

            let info_box = Rect::new(m.x + 18.0, m.y + 56.0, m.w - 36.0, 68.0);
            canvas.fill_round_rect(info_box, 10.0, BG_PANEL_ALT, 0.92);
            text.draw_text_rtl(canvas, &format!("نسخهٔ فعلی:  {}", snap.current_version), info_box.x + 12.0, info_box.y + 8.0, info_box.w - 24.0, 12.0, TEXT_SECONDARY);
            text.draw_text_rtl(canvas, &format!("نسخهٔ جدید:  {new_ver}"), info_box.x + 12.0, info_box.y + 26.0, info_box.w - 24.0, 12.0, ACCENT_CYAN);
            text.draw_text_rtl(canvas, &format!("حجم دانلود:  {size_txt} ({})", updater.install_kind().label_fa()), info_box.x + 12.0, info_box.y + 44.0, info_box.w - 24.0, 11.5, TEXT_SECONDARY);

            text.draw_text_rtl(canvas, "چه چیزهایی تغییر کرده؟", m.x + 18.0, m.y + 132.0, m.w - 36.0, 12.5, TEXT_PRIMARY);
            let mut cy = m.y + 154.0;
            if bullets.is_empty() {
                text.draw_text_rtl(canvas, "• برای جزئیات کامل روی «مشاهدهٔ تغییرات کامل» بزن", m.x + 18.0, cy, m.w - 36.0, 11.5, TEXT_MUTED);
            } else {
                for b in bullets.iter().take(3) {
                    text.draw_text_rtl(canvas, &format!("• {b}"), m.x + 18.0, cy, m.w - 36.0, 11.5, TEXT_SECONDARY);
                    cy += 19.0;
                }
            }
            if !verified {
                let warn = err_msg.unwrap_or_else(|| "امضای دیجیتال تأیید نشد — نصب خودکار مسدود است".into());
                text.draw_text_rtl(canvas, &format!("⚠ {warn}"), m.x + 18.0, m.y + 216.0, m.w - 36.0, 11.0, ACCENT_RED);
            }

            draw_pill_btn(text, canvas, layout.upd_btn_a, "دانلود و به‌روزرسانی", hover == HitTarget::UpdateDownloadNow, true, verified && snap.matching_asset.is_some(), 1.0);
            draw_pill_btn(text, canvas, layout.upd_btn_b, "بعداً یادآوری کن", hover == HitTarget::UpdateRemindLater, false, true, 1.0);
            draw_pill_btn(text, canvas, layout.upd_btn_c, "این نسخه را نادیده بگیر", hover == HitTarget::UpdateIgnoreVersion, false, snap.available.is_some(), 1.0);
            draw_pill_btn(text, canvas, layout.upd_btn_d, "مشاهدهٔ تغییرات کامل", hover == HitTarget::UpdateOpenNotes, false, true, 1.0);
        }
        ActivePopup::UpdateDownload => {
            text.draw_text_rtl(canvas, "در حال دانلود به‌روزرسانی...", m.x + 52.0, m.y + 18.0, m.w - 72.0, 14.5, TEXT_PRIMARY);
            let p = &snap.progress;
            let pct = p.percent();
            let bar = Rect::new(m.x + 20.0, m.y + 68.0, m.w - 40.0, 12.0);
            canvas.fill_round_rect(bar, 6.0, BORDER_STRONG, 0.9);
            let fill_w = (bar.w * pct / 100.0).max(0.0);
            if fill_w > 1.0 {
                canvas.fill_round_rect_gradient(Rect::new(bar.x, bar.y, fill_w, bar.h), 6.0, ACCENT_CYAN, ACCENT_BLUE, 1.0);
            }
            let spd = format!("{}/s", format_bytes(p.speed_bps as u64));
            let eta = p.eta_secs.map(|s| format_timestamp(s as f64)).unwrap_or_else(|| "--:--".into());
            text.draw_text(
                canvas,
                &format!("{pct:.0}%  •  {} / {}", format_bytes(p.downloaded_bytes), format_bytes(p.total_bytes)),
                m.x + 20.0,
                m.y + 92.0,
                m.w - 40.0,
                12.0,
                TEXT_PRIMARY,
                true,
            );
            text.draw_text(
                canvas,
                &format!("سرعت: {spd}  •  زمان باقی‌مانده: {eta}"),
                m.x + 20.0,
                m.y + 116.0,
                m.w - 40.0,
                11.5,
                TEXT_SECONDARY,
                true,
            );
            draw_pill_btn(text, canvas, layout.upd_btn_a, "ادامه در پس‌زمینه", hover == HitTarget::UpdateBackgroundDl, true, true, 1.0);
            draw_pill_btn(text, canvas, layout.upd_btn_b, "لغو", hover == HitTarget::UpdateCancelDl, false, true, 1.0);
        }
        ActivePopup::UpdateReady => {
            text.draw_text_rtl(canvas, "به‌روزرسانی تأیید و آماده شد", m.x + 52.0, m.y + 18.0, m.w - 72.0, 14.5, ACCENT_CYAN);
            text.draw_text_rtl(
                canvas,
                "به‌روزرسانی آمادهٔ نصبه. می‌خوای همین الان ویدو رو به‌روزرسانی کنیم؟",
                m.x + 20.0,
                m.y + 62.0,
                m.w - 40.0,
                12.5,
                TEXT_PRIMARY,
            );
            text.draw_text_rtl(
                canvas,
                &format!("نوع بسته: {} — تنظیمات و تاریخچه حفظ می‌شوند.", updater.install_kind().label_fa()),
                m.x + 20.0,
                m.y + 92.0,
                m.w - 40.0,
                11.5,
                TEXT_SECONDARY,
            );
            draw_pill_btn(text, canvas, layout.upd_btn_a, "نصب و اجرای مجدد", hover == HitTarget::UpdateInstallNow, true, true, 1.0);
            draw_pill_btn(text, canvas, layout.upd_btn_b, "نصب بعد از خروج", hover == HitTarget::UpdateInstallOnExit, false, true, 1.0);
            draw_pill_btn(text, canvas, layout.upd_btn_c, "بعداً", hover == HitTarget::UpdateReadyLater, false, true, 1.0);
        }
        ActivePopup::UpdateSettings => {
            text.draw_text_rtl(canvas, "به‌روزرسانی برنامه", m.x + 52.0, m.y + 18.0, m.w - 72.0, 14.5, TEXT_PRIMARY);
            let latest = snap
                .latest_version
                .as_deref()
                .or(config.last_known_latest_version.as_deref())
                .unwrap_or("بررسی نشده");
            let last_chk = config
                .last_update_check_unix
                .map(|ts| {
                    let mins = (UpdateManager::now_unix().saturating_sub(ts)) / 60;
                    if mins < 1 { "همین الان".into() }
                    else if mins < 60 { format!("{mins} دقیقه پیش") }
                    else { format!("{} ساعت پیش", mins / 60) }
                })
                .unwrap_or_else(|| "هرگز".into());
            let ignored = config.ignored_update_version.as_deref().unwrap_or("ندارد");

            let box_r = Rect::new(m.x + 20.0, m.y + 52.0, m.w - 40.0, 86.0);
            canvas.fill_round_rect(box_r, 10.0, BG_PANEL_ALT, 0.92);
            text.draw_text_rtl(canvas, &format!("نسخهٔ نصب‌شده:  {} ({})", snap.current_version, updater.install_kind().label_fa()), box_r.x + 12.0, box_r.y + 8.0, box_r.w - 24.0, 12.0, TEXT_PRIMARY);
            text.draw_text_rtl(canvas, &format!("آخرین نسخهٔ موجود:  {latest}"), box_r.x + 12.0, box_r.y + 28.0, box_r.w - 24.0, 12.0, ACCENT_CYAN);
            text.draw_text_rtl(canvas, &format!("زمان آخرین بررسی:  {last_chk}"), box_r.x + 12.0, box_r.y + 48.0, box_r.w - 24.0, 11.5, TEXT_SECONDARY);
            text.draw_text_rtl(canvas, &format!("نسخهٔ نادیده‌گرفته‌شده:  {ignored}"), box_r.x + 12.0, box_r.y + 66.0, box_r.w - 24.0, 11.0, TEXT_MUTED);

            let auto_lbl = if config.auto_check_updates {
                "بررسی خودکار به‌روزرسانی: روشن"
            } else {
                "بررسی خودکار به‌روزرسانی: خاموش"
            };
            let chk_lbl = if snap.checking {
                "در حال بررسی..."
            } else {
                "بررسی دستی نسخهٔ جدید"
            };
            draw_pill_btn(text, canvas, layout.upd_btn_a, auto_lbl, hover == HitTarget::UpdateToggleAuto, config.auto_check_updates, true, 1.0);
            draw_pill_btn(text, canvas, layout.upd_btn_b, chk_lbl, hover == HitTarget::UpdateManualCheck, false, !snap.checking, 1.0);
            draw_pill_btn(text, canvas, layout.upd_btn_c, "تاریخچهٔ تغییرات", hover == HitTarget::UpdateOpenNotes, false, true, 1.0);
            draw_pill_btn(text, canvas, layout.upd_btn_d, "بازنشانی نادیده‌گرفته‌ها", hover == HitTarget::UpdateResetIgnored, false, config.ignored_update_version.is_some(), 1.0);
        }
        _ => {}
    }
}

fn draw_icon_btn(canvas: &mut Canvas<'_>, r: Rect, hovered: bool, alpha: f32) {
    if hovered {
        canvas.fill_round_rect(r, 8.0, BG_SURFACE_HOVER, 0.9 * alpha);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_pill_btn(
    text: &mut TextRenderer,
    canvas: &mut Canvas<'_>,
    r: Rect,
    label: &str,
    hovered: bool,
    active: bool,
    enabled: bool,
    alpha: f32,
) {
    let bg = if !enabled {
        Rgb::hex(0x10141C)
    } else if active {
        BG_SURFACE_ACTIVE
    } else if hovered {
        BG_SURFACE_HOVER
    } else {
        BG_PANEL_ALT
    };
    canvas.fill_round_rect(r, 8.0, bg, 0.9 * alpha);
    canvas.stroke_round_rect(r, 8.0, 1.0, if active && enabled { ACCENT_CYAN } else { BORDER_SUBTLE }, 0.85 * alpha);
    let fg = if !enabled { TEXT_MUTED } else if active { ACCENT_CYAN } else { TEXT_PRIMARY };
    text.draw_text(canvas, label, r.x + 3.0, r.y + (r.h - 15.0) * 0.5, r.w - 6.0, 11.5, fg, true);
}
