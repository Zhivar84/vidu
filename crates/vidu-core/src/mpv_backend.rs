//! Runtime-loaded `libmpv` backend using `libloading`.
//!
//! Why dynamic loading?
//! - Compiles cleanly on Windows, Linux, Android, and iOS with zero build-time
//!   C headers, `pkg-config`, or `libclang` dependency.
//! - Clean LGPL-2.1+ dynamic linking: users can update or swap `libmpv` freely.
//! - Full support for all video/audio codecs, HDR, hardware decoding, ASS/SRT
//!   subtitles, and network streams whenever `libmpv` is present at runtime.

use crate::backend::PlaybackBackend;
use crate::controls::{
    AspectRatio, AudioChannels, AudioEqPreset, ChapterInfo, HwdecMode, ScreenshotMode,
    SubtitleStyle, ToneMapping, VideoColor,
};
use crate::error::{Result, ViduError};
use crate::media::{classify_source, display_title, TrackInfo, TrackKind};
use crate::profile::MemoryProfile;
use crate::state::{EventBus, PlaybackStatus, PlayerEvent};
use libloading::Library;
use serde::Deserialize;
use std::ffi::{c_char, c_int, c_ulong, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

// Exact constants from libmpv `include/mpv/client.h`.
const MPV_FORMAT_FLAG: c_int = 3;
const MPV_FORMAT_INT64: c_int = 4;
const MPV_FORMAT_DOUBLE: c_int = 5;
const MPV_FORMAT_STRING: c_int = 1;

const MPV_EVENT_NONE: c_int = 0;
const MPV_EVENT_SHUTDOWN: c_int = 1;
const MPV_EVENT_LOG_MESSAGE: c_int = 2;
const MPV_EVENT_START_FILE: c_int = 6;
const MPV_EVENT_END_FILE: c_int = 7;
const MPV_EVENT_FILE_LOADED: c_int = 8;
const MPV_EVENT_PLAYBACK_RESTART: c_int = 21;
const MPV_EVENT_PROPERTY_CHANGE: c_int = 22;

const MPV_END_FILE_REASON_EOF: c_int = 0;
const MPV_END_FILE_REASON_ERROR: c_int = 4;

// Property observe userdata tags.
const OBS_TIME_POS: u64 = 1;
const OBS_DURATION: u64 = 2;
const OBS_PAUSE: u64 = 3;
const OBS_VOLUME: u64 = 4;
const OBS_MUTE: u64 = 5;
const OBS_SPEED: u64 = 6;
const OBS_MEDIA_TITLE: u64 = 7;
const OBS_CACHE_END: u64 = 8;
const OBS_WIDTH: u64 = 9;
const OBS_HEIGHT: u64 = 10;
const OBS_HWDEC: u64 = 11;
const OBS_TRACK_LIST: u64 = 12;
const OBS_VIDEO_CODEC: u64 = 13;
const OBS_AUDIO_CODEC: u64 = 14;
const OBS_FPS: u64 = 15;
const OBS_CHAPTER_LIST: u64 = 16;
const OBS_CHAPTER: u64 = 17;

#[repr(C)]
struct MpvHandle {
    _private: [u8; 0],
}

#[repr(C)]
struct MpvEvent {
    event_id: c_int,
    error: c_int,
    reply_userdata: u64,
    data: *mut c_void,
}

#[repr(C)]
struct MpvEventProperty {
    name: *const c_char,
    format: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct MpvEventEndFile {
    reason: c_int,
    error: c_int,
    playlist_entry_id: i64,
    playlist_insert_id: i64,
    playlist_insert_num_entries: c_int,
}

#[repr(C)]
struct MpvEventLogMessage {
    prefix: *const c_char,
    level: *const c_char,
    text: *const c_char,
    log_level: c_int,
}

struct MpvApi {
    _lib: Library,
    client_api_version: unsafe extern "C" fn() -> c_ulong,
    error_string: unsafe extern "C" fn(c_int) -> *const c_char,
    free: unsafe extern "C" fn(*mut c_void),
    create: unsafe extern "C" fn() -> *mut MpvHandle,
    initialize: unsafe extern "C" fn(*mut MpvHandle) -> c_int,
    terminate_destroy: unsafe extern "C" fn(*mut MpvHandle),
    set_option_string: unsafe extern "C" fn(*mut MpvHandle, *const c_char, *const c_char) -> c_int,
    set_property_string:
        unsafe extern "C" fn(*mut MpvHandle, *const c_char, *const c_char) -> c_int,
    get_property_string: unsafe extern "C" fn(*mut MpvHandle, *const c_char) -> *mut c_char,
    observe_property:
        unsafe extern "C" fn(*mut MpvHandle, u64, *const c_char, c_int) -> c_int,
    command: unsafe extern "C" fn(*mut MpvHandle, *const *const c_char) -> c_int,
    wait_event: unsafe extern "C" fn(*mut MpvHandle, f64) -> *mut MpvEvent,
    wakeup: unsafe extern "C" fn(*mut MpvHandle),
    request_log_messages: unsafe extern "C" fn(*mut MpvHandle, *const c_char) -> c_int,
}

// `mpv_handle` is thread-safe per libmpv's client.h contract, and our loaded
// function pointers remain valid for the lifetime of `_lib`.
unsafe impl Send for MpvApi {}
unsafe impl Sync for MpvApi {}

impl MpvApi {
    fn load(custom_path: Option<&Path>) -> Result<(Self, PathBuf)> {
        let mut attempts = Vec::new();
        let mut candidates = candidate_library_paths(custom_path);
        candidates.dedup();

        for path in candidates {
            // SAFETY: loading a standard shared library exporting libmpv C symbols.
            match unsafe { Library::new(&path) } {
                Ok(lib) => match unsafe { Self::bind(lib) } {
                    Ok(api) => return Ok((api, path)),
                    Err(err) => attempts.push(format!("{} ({err})", path.display())),
                },
                Err(err) => attempts.push(format!("{} ({err})", path.display())),
            }
        }

        Err(ViduError::MpvNotAvailable(format!(
            "searched {} candidate(s); last error: {}",
            attempts.len(),
            attempts.last().map(String::as_str).unwrap_or("none found")
        )))
    }

    unsafe fn bind(lib: Library) -> Result<Self> {
        macro_rules! load_sym {
            ($name:literal, $ty:ty) => {{
                let sym = unsafe { lib.get::<$ty>($name) }
                    .map_err(|e| ViduError::MpvNotAvailable(format!("missing symbol: {e}")))?;
                *sym
            }};
        }

        let client_api_version = load_sym!(b"mpv_client_api_version\0", unsafe extern "C" fn() -> c_ulong);
        let error_string = load_sym!(b"mpv_error_string\0", unsafe extern "C" fn(c_int) -> *const c_char);
        let free = load_sym!(b"mpv_free\0", unsafe extern "C" fn(*mut c_void));
        let create = load_sym!(b"mpv_create\0", unsafe extern "C" fn() -> *mut MpvHandle);
        let initialize = load_sym!(b"mpv_initialize\0", unsafe extern "C" fn(*mut MpvHandle) -> c_int);
        let terminate_destroy = load_sym!(b"mpv_terminate_destroy\0", unsafe extern "C" fn(*mut MpvHandle));
        let set_option_string = load_sym!(
            b"mpv_set_option_string\0",
            unsafe extern "C" fn(*mut MpvHandle, *const c_char, *const c_char) -> c_int
        );
        let set_property_string = load_sym!(
            b"mpv_set_property_string\0",
            unsafe extern "C" fn(*mut MpvHandle, *const c_char, *const c_char) -> c_int
        );
        let get_property_string = load_sym!(
            b"mpv_get_property_string\0",
            unsafe extern "C" fn(*mut MpvHandle, *const c_char) -> *mut c_char
        );
        let observe_property = load_sym!(
            b"mpv_observe_property\0",
            unsafe extern "C" fn(*mut MpvHandle, u64, *const c_char, c_int) -> c_int
        );
        let command = load_sym!(
            b"mpv_command\0",
            unsafe extern "C" fn(*mut MpvHandle, *const *const c_char) -> c_int
        );
        let wait_event = load_sym!(
            b"mpv_wait_event\0",
            unsafe extern "C" fn(*mut MpvHandle, f64) -> *mut MpvEvent
        );
        let wakeup = load_sym!(b"mpv_wakeup\0", unsafe extern "C" fn(*mut MpvHandle));
        let request_log_messages = load_sym!(
            b"mpv_request_log_messages\0",
            unsafe extern "C" fn(*mut MpvHandle, *const c_char) -> c_int
        );

        Ok(Self {
            _lib: lib,
            client_api_version,
            error_string,
            free,
            create,
            initialize,
            terminate_destroy,
            set_option_string,
            set_property_string,
            get_property_string,
            observe_property,
            command,
            wait_event,
            wakeup,
            request_log_messages,
        })
    }

    fn err(&self, code: c_int) -> ViduError {
        // SAFETY: `mpv_error_string` returns a static UTF-8 C string.
        let msg = unsafe {
            let p = (self.error_string)(code);
            if p.is_null() {
                "unknown libmpv error".to_string()
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        };
        ViduError::Mpv { code, message: msg }
    }
}

/// Returns platform-appropriate candidate locations for dynamic `libmpv`.
pub fn candidate_library_paths(custom_path: Option<&Path>) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(custom) = custom_path {
        paths.push(custom.to_path_buf());
    }
    if let Ok(env_path) = std::env::var("VIDU_LIBMPV_PATH") {
        if !env_path.trim().is_empty() {
            paths.push(PathBuf::from(env_path));
        }
    }

    let names: &[&str] = if cfg!(target_os = "windows") {
        &["libmpv-2.dll", "mpv-2.dll", "mpv-1.dll", "libmpv.dll"]
    } else if cfg!(target_os = "macos") || cfg!(target_os = "ios") {
        &["libmpv.2.dylib", "libmpv.dylib", "mpv.framework/mpv"]
    } else {
        // Linux & Android
        &["libmpv.so.2", "libmpv.so", "libmpv.so.1"]
    };

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for name in names {
                paths.push(dir.join(name));
                paths.push(dir.join("lib").join(name));
            }
        }
    }

    for name in names {
        paths.push(PathBuf::from(name));
    }

    #[cfg(target_os = "linux")]
    for dir in ["/usr/lib", "/usr/lib64", "/usr/local/lib", "/usr/lib/x86_64-linux-gnu"] {
        for name in names {
            paths.push(Path::new(dir).join(name));
        }
    }

    paths
}

#[derive(Debug, Deserialize)]
struct MpvChapterEntry {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    time: f64,
}

#[derive(Debug, Deserialize)]
struct MpvTrackEntry {
    id: i64,
    #[serde(rename = "type")]
    track_type: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    lang: Option<String>,
    #[serde(default)]
    codec: Option<String>,
    #[serde(default)]
    selected: bool,
    #[serde(default)]
    external: bool,
}

pub struct MpvBackend {
    api: Arc<MpvApi>,
    handle_addr: usize,
    shutdown: Arc<AtomicBool>,
    event_thread: Option<JoinHandle<()>>,
    loaded_path: PathBuf,
    api_version: u64,
}

impl MpvBackend {
    pub fn try_new(
        bus: EventBus,
        profile: MemoryProfile,
        audio_only: bool,
        custom_path: Option<&Path>,
        initial_wid: Option<usize>,
    ) -> Result<Self> {
        let (api, loaded_path) = MpvApi::load(custom_path)?;
        let api = Arc::new(api);
        // SAFETY: `mpv_client_api_version` has no preconditions.
        let api_version = unsafe { (api.client_api_version)() } as u64;

        // SAFETY: creates a new mpv client handle.
        let handle = unsafe { (api.create)() };
        if handle.is_null() {
            return Err(ViduError::MpvNotAvailable("mpv_create returned null".into()));
        }

        // Apply low-RAM / balanced / high-quality options before initialization.
        for (k, v) in profile.mpv_options(audio_only) {
            if let (Ok(ck), Ok(cv)) = (CString::new(k), CString::new(v)) {
                let rc = unsafe { (api.set_option_string)(handle, ck.as_ptr(), cv.as_ptr()) };
                if rc < 0 {
                    tracing::debug!("libmpv ignored pre-init option {k}={v}: {}", api.err(rc));
                }
            }
        }

        // Bind native window handle (`wid`) BEFORE `mpv_initialize()` so D3D11/Vulkan/X11
        // swapchains attach cleanly from the very first frame.
        if let Some(wid) = initial_wid {
            let wid_str = (wid as i64).to_string();
            if let (Ok(ck), Ok(cv)) = (CString::new("wid"), CString::new(wid_str)) {
                let _ = unsafe { (api.set_option_string)(handle, ck.as_ptr(), cv.as_ptr()) };
            }
        }

        // Force video output onto modern GPU APIs with automatic legacy fallback.
        if !audio_only {
            let mut vo_options: Vec<(&str, &str)> = vec![
                ("input-cursor", "no"),
                ("keepaspect-window", "no"),
                (
                    "force-window",
                    if cfg!(any(target_os = "linux", target_os = "android")) {
                        "no"
                    } else {
                        "yes"
                    },
                ),
            ];
            if cfg!(target_os = "android") {
                vo_options.extend(android_video_options());
            } else {
                vo_options.push((
                    "vo",
                    if cfg!(target_os = "linux") {
                        "gpu-next,gpu,x11"
                    } else {
                        "gpu-next,gpu,direct3d"
                    },
                ));
                vo_options.push(("gpu-context", "auto"));
            }
            for (k, v) in vo_options {
                if let (Ok(ck), Ok(cv)) = (CString::new(k), CString::new(v)) {
                    let _ = unsafe { (api.set_option_string)(handle, ck.as_ptr(), cv.as_ptr()) };
                }
            }
        }

        // Request warnings/errors so playback issues are never silent.
        if let Ok(lvl) = CString::new("warn") {
            let _ = unsafe { (api.request_log_messages)(handle, lvl.as_ptr()) };
        }

        let rc = unsafe { (api.initialize)(handle) };
        if rc < 0 {
            let err = api.err(rc);
            unsafe { (api.terminate_destroy)(handle) };
            return Err(err);
        }

        // Observe only lightweight properties (never pull raw frames across FFI).
        let observations: &[(u64, &str, c_int)] = &[
            (OBS_TIME_POS, "time-pos", MPV_FORMAT_DOUBLE),
            (OBS_DURATION, "duration", MPV_FORMAT_DOUBLE),
            (OBS_PAUSE, "pause", MPV_FORMAT_FLAG),
            (OBS_VOLUME, "volume", MPV_FORMAT_DOUBLE),
            (OBS_MUTE, "mute", MPV_FORMAT_FLAG),
            (OBS_SPEED, "speed", MPV_FORMAT_DOUBLE),
            (OBS_MEDIA_TITLE, "media-title", MPV_FORMAT_STRING),
            (OBS_CACHE_END, "demuxer-cache-time", MPV_FORMAT_DOUBLE),
            (OBS_WIDTH, "width", MPV_FORMAT_INT64),
            (OBS_HEIGHT, "height", MPV_FORMAT_INT64),
            (OBS_HWDEC, "hwdec-current", MPV_FORMAT_STRING),
            (OBS_TRACK_LIST, "track-list", MPV_FORMAT_STRING),
            (OBS_VIDEO_CODEC, "video-codec", MPV_FORMAT_STRING),
            (OBS_AUDIO_CODEC, "audio-codec", MPV_FORMAT_STRING),
            (OBS_FPS, "estimated-vf-fps", MPV_FORMAT_DOUBLE),
            (OBS_CHAPTER_LIST, "chapter-list", MPV_FORMAT_STRING),
            (OBS_CHAPTER, "chapter", MPV_FORMAT_INT64),
        ];

        for &(tag, name, fmt) in observations {
            if let Ok(cname) = CString::new(name) {
                let _ = unsafe { (api.observe_property)(handle, tag, cname.as_ptr(), fmt) };
            }
        }

        let shutdown = Arc::new(AtomicBool::new(false));
        let handle_addr = handle as usize;
        let thread_api = Arc::clone(&api);
        let thread_shutdown = Arc::clone(&shutdown);
        let event_thread = thread::Builder::new()
            .name("vidu-mpv-events".into())
            .spawn(move || event_loop(thread_api, handle_addr, thread_shutdown, bus))
            .map_err(|e| {
                unsafe { (api.terminate_destroy)(handle) };
                ViduError::Io(e)
            })?;

        Ok(Self {
            api,
            handle_addr,
            shutdown,
            event_thread: Some(event_thread),
            loaded_path,
            api_version,
        })
    }

    pub fn loaded_library_path(&self) -> &Path {
        &self.loaded_path
    }

    pub fn api_version(&self) -> u64 {
        self.api_version
    }

    fn handle(&self) -> *mut MpvHandle {
        self.handle_addr as *mut MpvHandle
    }

    fn set_prop(&self, name: &str, value: &str) -> Result<()> {
        let cname = CString::new(name).map_err(|e| ViduError::InvalidSource(e.to_string()))?;
        let cval = CString::new(value).map_err(|e| ViduError::InvalidSource(e.to_string()))?;
        let rc = unsafe { (self.api.set_property_string)(self.handle(), cname.as_ptr(), cval.as_ptr()) };
        if rc < 0 {
            Err(self.api.err(rc))
        } else {
            Ok(())
        }
    }

    fn run_command(&self, args: &[&str]) -> Result<()> {
        let mut cargs = Vec::with_capacity(args.len() + 1);
        for &arg in args {
            cargs.push(CString::new(arg).map_err(|e| ViduError::InvalidSource(e.to_string()))?);
        }
        let mut ptrs: Vec<*const c_char> = cargs.iter().map(|s| s.as_ptr()).collect();
        ptrs.push(ptr::null());
        let rc = unsafe { (self.api.command)(self.handle(), ptrs.as_ptr()) };
        if rc < 0 {
            Err(self.api.err(rc))
        } else {
            Ok(())
        }
    }
}

impl PlaybackBackend for MpvBackend {
    fn name(&self) -> &'static str {
        "libmpv"
    }

    fn is_real_engine(&self) -> bool {
        true
    }

    fn load(&mut self, source: &str) -> Result<()> {
        self.run_command(&["loadfile", source, "replace"])?;
        self.set_prop("pause", "no")
    }

    fn set_paused(&mut self, paused: bool) -> Result<()> {
        self.set_prop("pause", if paused { "yes" } else { "no" })
    }

    fn stop(&mut self) -> Result<()> {
        self.run_command(&["stop"])
    }

    fn seek_absolute(&mut self, seconds: f64) -> Result<()> {
        let s = format!("{:.3}", seconds.max(0.0));
        self.run_command(&["seek", &s, "absolute"])
    }

    fn seek_relative(&mut self, delta_seconds: f64) -> Result<()> {
        let s = format!("{delta_seconds:.3}");
        self.run_command(&["seek", &s, "relative"])
    }

    fn set_volume(&mut self, volume: f64) -> Result<()> {
        let v = format!("{:.1}", volume.clamp(0.0, 150.0));
        self.set_prop("volume", &v)
    }

    fn set_muted(&mut self, muted: bool) -> Result<()> {
        self.set_prop("mute", if muted { "yes" } else { "no" })
    }

    fn set_speed(&mut self, speed: f64) -> Result<()> {
        let s = format!("{:.2}", speed.clamp(0.25, 4.0));
        self.set_prop("speed", &s)
    }

    fn select_audio_track(&mut self, id: Option<i64>) -> Result<()> {
        match id {
            Some(i) => self.set_prop("aid", &i.to_string()),
            None => self.set_prop("aid", "no"),
        }
    }

    fn select_subtitle_track(&mut self, id: Option<i64>) -> Result<()> {
        match id {
            Some(i) => self.set_prop("sid", &i.to_string()),
            None => self.set_prop("sid", "no"),
        }
    }

    fn add_subtitle_file(&mut self, path: &str) -> Result<()> {
        self.run_command(&["sub-add", path, "select"])
    }

    fn apply_profile(&mut self, profile: MemoryProfile, audio_only: bool) -> Result<()> {
        for (k, v) in profile.mpv_options(audio_only) {
            // Skip pre-init-only or output-driver options that can fail to swap at runtime.
            if matches!(
                k,
                "idle" | "input-default-bindings" | "input-vo-keyboard" | "osc" | "vo"
            ) {
                continue;
            }
            if let Err(err) = self.set_prop(k, v) {
                tracing::debug!("skipping runtime libmpv property {k}={v}: {err}");
            }
        }
        Ok(())
    }

    fn set_video_window(&mut self, handle: usize) -> Result<()> {
        self.set_prop("wid", &(handle as i64).to_string())
    }

    fn set_aspect_ratio(&mut self, ratio: AspectRatio) -> Result<()> {
        self.set_prop("video-aspect-override", ratio.mpv_value())
    }

    fn set_hwdec_mode(&mut self, mode: HwdecMode) -> Result<()> {
        self.set_prop("hwdec", mode.mpv_value())
    }

    fn set_audio_eq(&mut self, preset: &AudioEqPreset) -> Result<()> {
        let af = preset.mpv_af_string();
        self.set_prop("af", &af)
    }

    fn set_audio_delay(&mut self, secs: f64) -> Result<()> {
        self.set_prop("audio-delay", &format!("{:.3}", secs.clamp(-30.0, 30.0)))
    }

    fn set_subtitle_style(&mut self, style: &SubtitleStyle) -> Result<()> {
        let _ = self.set_prop("sub-visibility", if style.visible { "yes" } else { "no" });
        let _ = self.set_prop("sub-scale", &format!("{:.2}", style.scale.clamp(0.4, 3.0)));
        let _ = self.set_prop(
            "sub-delay",
            &format!("{:.3}", style.delay_secs.clamp(-30.0, 30.0)),
        );
        let _ = self.set_prop("sub-pos", &style.pos.clamp(0, 100).to_string());
        let _ = self.set_prop("sub-color", &style.color);
        let _ = self.set_prop(
            "sub-border-size",
            &format!("{:.2}", style.border_size.clamp(0.0, 5.0)),
        );
        if let Some(font) = &style.font {
            if !font.trim().is_empty() {
                let _ = self.set_prop("sub-font", font.trim());
            }
        }
        Ok(())
    }

    fn set_video_color(&mut self, color: VideoColor) -> Result<()> {
        let _ = self.set_prop("brightness", &color.brightness.clamp(-100, 100).to_string());
        let _ = self.set_prop("contrast", &color.contrast.clamp(-100, 100).to_string());
        let _ = self.set_prop("saturation", &color.saturation.clamp(-100, 100).to_string());
        let _ = self.set_prop("gamma", &color.gamma.clamp(-100, 100).to_string());
        let _ = self.set_prop("hue", &color.hue.clamp(-100, 100).to_string());
        Ok(())
    }

    fn set_video_zoom(&mut self, zoom: f64) -> Result<()> {
        self.set_prop("video-zoom", &format!("{:.3}", zoom.clamp(-1.0, 3.0)))
    }

    fn set_video_rotate(&mut self, degrees: i32) -> Result<()> {
        let deg = degrees.rem_euclid(360);
        self.set_prop("video-rotate", &deg.to_string())
    }

    fn set_deinterlace(&mut self, enabled: bool) -> Result<()> {
        self.set_prop("deinterlace", if enabled { "yes" } else { "no" })
    }

    fn set_deband(&mut self, enabled: bool) -> Result<()> {
        self.set_prop("deband", if enabled { "yes" } else { "no" })
    }

    fn set_tone_mapping(&mut self, tm: ToneMapping) -> Result<()> {
        self.set_prop("tone-mapping", tm.mpv_value())
    }

    fn set_video_flip(&mut self, hflip: bool, vflip: bool) -> Result<()> {
        let mut filters = Vec::new();
        if hflip {
            filters.push("hflip");
        }
        if vflip {
            filters.push("vflip");
        }
        self.set_prop("vf", &filters.join(","))
    }

    fn set_audio_channels(&mut self, ch: AudioChannels) -> Result<()> {
        self.set_prop("audio-channels", ch.mpv_value())
    }

    fn set_pitch_correction(&mut self, enabled: bool) -> Result<()> {
        self.set_prop("audio-pitch-correction", if enabled { "yes" } else { "no" })
    }

    fn add_audio_file(&mut self, path: &str) -> Result<()> {
        self.run_command(&["audio-add", path, "auto"])
    }

    fn send_raw_command(&mut self, args: &[&str]) -> Result<()> {
        self.run_command(args)
    }

    fn set_ab_loop(&mut self, a: Option<f64>, b: Option<f64>) -> Result<()> {
        match a {
            Some(v) => self.set_prop("ab-loop-a", &format!("{:.3}", v.max(0.0)))?,
            None => self.set_prop("ab-loop-a", "no")?,
        }
        match b {
            Some(v) => self.set_prop("ab-loop-b", &format!("{:.3}", v.max(0.0)))?,
            None => self.set_prop("ab-loop-b", "no")?,
        }
        Ok(())
    }

    fn frame_step(&mut self, forward: bool) -> Result<()> {
        self.run_command(&[if forward { "frame-step" } else { "frame-back-step" }])
    }

    fn screenshot(&mut self, path: &str, mode: ScreenshotMode) -> Result<()> {
        self.run_command(&["screenshot-to-file", path, mode.mpv_value()])
    }

    fn set_chapter(&mut self, index: i64) -> Result<()> {
        self.set_prop("chapter", &index.max(0).to_string())
    }

    fn set_raw_option(&mut self, key: &str, value: &str) -> Result<()> {
        self.set_prop(key, value)
    }
}

impl Drop for MpvBackend {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        unsafe { (self.api.wakeup)(self.handle()) };
        if let Some(join) = self.event_thread.take() {
            let _ = join.join();
        }
        unsafe { (self.api.terminate_destroy)(self.handle()) };
    }
}

/// Pre-init libmpv options for Android video playback.
///
/// Deliberately does NOT set `gpu-sw=yes`: that forces a software OpenGL
/// rasterizer. The x86_64 CI emulator provides one, so tests passed, but most
/// real phones do not, so the GPU context failed to initialize and playback
/// produced audio with a black picture (or nothing at all). Use the device
/// EGL/OpenGL ES context instead, with `mediacodec-copy` hardware decoding —
/// the combination mpv's own Android app ships. `ao` prefers AudioTrack and
/// falls back to OpenSL ES, matching what the bundled libmpv was built with.
pub(crate) fn android_video_options() -> Vec<(&'static str, &'static str)> {
    vec![
        ("vo", "gpu"),
        ("gpu-context", "android"),
        ("opengl-es", "yes"),
        ("hwdec", "mediacodec-copy"),
        ("ao", "audiotrack,opensles"),
    ]
}

fn event_loop(api: Arc<MpvApi>, handle_addr: usize, shutdown: Arc<AtomicBool>, bus: EventBus) {
    let handle = handle_addr as *mut MpvHandle;
    let mut last_width: u32 = 0;
    let mut last_height: u32 = 0;
    let mut last_pos: f64 = 0.0;
    let mut last_dur: f64 = 0.0;

    while !shutdown.load(Ordering::Relaxed) {
        let ev_ptr = unsafe { (api.wait_event)(handle, 0.25) };
        if ev_ptr.is_null() {
            continue;
        }
        let ev = unsafe { &*ev_ptr };
        match ev.event_id {
            MPV_EVENT_NONE => continue,
            MPV_EVENT_SHUTDOWN => {
                bus.push(PlayerEvent::StateChanged(PlaybackStatus::Stopped));
                break;
            }
            MPV_EVENT_START_FILE => {
                bus.push(PlayerEvent::StateChanged(PlaybackStatus::Loading));
            }
            MPV_EVENT_FILE_LOADED => {
                let title = get_string_prop(&api, handle, "media-title")
                    .or_else(|| get_string_prop(&api, handle, "path").map(|p| display_title(&p)))
                    .unwrap_or_else(|| "رسانه".into());
                let path = get_string_prop(&api, handle, "path").unwrap_or_default();
                let kind = classify_source(&path);
                bus.push(PlayerEvent::MediaLoaded {
                    title,
                    kind,
                    duration_secs: last_dur,
                });
                bus.push(PlayerEvent::StateChanged(PlaybackStatus::Playing));
            }
            MPV_EVENT_PLAYBACK_RESTART => {
                let paused = get_string_prop(&api, handle, "pause")
                    .map(|v| v == "yes")
                    .unwrap_or(false);
                bus.push(PlayerEvent::StateChanged(if paused {
                    PlaybackStatus::Paused
                } else {
                    PlaybackStatus::Playing
                }));
            }
            MPV_EVENT_END_FILE => {
                if !ev.data.is_null() {
                    let end = unsafe { &*(ev.data as *const MpvEventEndFile) };
                    let reached_eof = end.reason == MPV_END_FILE_REASON_EOF;
                    let error = if end.reason == MPV_END_FILE_REASON_ERROR {
                        Some(api.err(end.error).to_string())
                    } else {
                        None
                    };
                    bus.push(PlayerEvent::StateChanged(if error.is_some() {
                        PlaybackStatus::Error
                    } else {
                        PlaybackStatus::Ended
                    }));
                    bus.push(PlayerEvent::EndOfFile {
                        generation: 0,
                        reached_eof,
                        error,
                    });
                }
            }
            MPV_EVENT_LOG_MESSAGE => {
                if !ev.data.is_null() {
                    let msg = unsafe { &*(ev.data as *const MpvEventLogMessage) };
                    let level = unsafe { cstr_to_string(msg.level) };
                    let prefix = unsafe { cstr_to_string(msg.prefix) };
                    let text = unsafe { cstr_to_string(msg.text) };
                    let full = format!("[{level}][{prefix}] {}", text.trim_end());
                    bus.push(PlayerEvent::LogMessage { level, text: full });
                }
            }
            MPV_EVENT_PROPERTY_CHANGE => {
                if ev.data.is_null() {
                    continue;
                }
                let prop = unsafe { &*(ev.data as *const MpvEventProperty) };
                if prop.data.is_null() {
                    continue;
                }
                match ev.reply_userdata {
                    OBS_TIME_POS if prop.format == MPV_FORMAT_DOUBLE => {
                        last_pos = unsafe { *(prop.data as *const f64) };
                        bus.push(PlayerEvent::PositionChanged {
                            position_secs: last_pos,
                            duration_secs: last_dur,
                        });
                    }
                    OBS_DURATION if prop.format == MPV_FORMAT_DOUBLE => {
                        last_dur = unsafe { *(prop.data as *const f64) };
                        bus.push(PlayerEvent::PositionChanged {
                            position_secs: last_pos,
                            duration_secs: last_dur,
                        });
                    }
                    OBS_PAUSE if prop.format == MPV_FORMAT_FLAG => {
                        let paused = unsafe { *(prop.data as *const c_int) != 0 };
                        bus.push(PlayerEvent::StateChanged(if paused {
                            PlaybackStatus::Paused
                        } else {
                            PlaybackStatus::Playing
                        }));
                    }
                    OBS_VOLUME if prop.format == MPV_FORMAT_DOUBLE => {
                        let volume = unsafe { *(prop.data as *const f64) };
                        let muted = get_string_prop(&api, handle, "mute")
                            .map(|v| v == "yes")
                            .unwrap_or(false);
                        bus.push(PlayerEvent::VolumeChanged { volume, muted });
                    }
                    OBS_MUTE if prop.format == MPV_FORMAT_FLAG => {
                        let muted = unsafe { *(prop.data as *const c_int) != 0 };
                        let volume = get_string_prop(&api, handle, "volume")
                            .and_then(|v| v.parse::<f64>().ok())
                            .unwrap_or(85.0);
                        bus.push(PlayerEvent::VolumeChanged { volume, muted });
                    }
                    OBS_SPEED if prop.format == MPV_FORMAT_DOUBLE => {
                        let speed = unsafe { *(prop.data as *const f64) };
                        bus.push(PlayerEvent::SpeedChanged(speed));
                    }
                    OBS_CACHE_END if prop.format == MPV_FORMAT_DOUBLE => {
                        let buffered = unsafe { *(prop.data as *const f64) };
                        bus.push(PlayerEvent::BufferedChanged(buffered));
                    }
                    OBS_WIDTH if prop.format == MPV_FORMAT_INT64 => {
                        let w = unsafe { *(prop.data as *const i64) }.max(0) as u32;
                        last_width = w;
                        bus.push(PlayerEvent::VideoDimensions {
                            width: last_width,
                            height: last_height,
                        });
                    }
                    OBS_HEIGHT if prop.format == MPV_FORMAT_INT64 => {
                        let h = unsafe { *(prop.data as *const i64) }.max(0) as u32;
                        last_height = h;
                        bus.push(PlayerEvent::VideoDimensions {
                            width: last_width,
                            height: last_height,
                        });
                    }
                    OBS_HWDEC if prop.format == MPV_FORMAT_STRING => {
                        let ptr = unsafe { *(prop.data as *const *const c_char) };
                        let val = unsafe { cstr_to_string(ptr) };
                        let active = if val.is_empty() || val == "no" {
                            None
                        } else {
                            Some(val)
                        };
                        bus.push(PlayerEvent::HwdecChanged(active));
                    }
                    OBS_TRACK_LIST if prop.format == MPV_FORMAT_STRING => {
                        let ptr = unsafe { *(prop.data as *const *const c_char) };
                        let json = unsafe { cstr_to_string(ptr) };
                        let tracks = parse_track_list_json(&json);
                        bus.push(PlayerEvent::TracksUpdated(tracks));
                    }
                    OBS_VIDEO_CODEC if prop.format == MPV_FORMAT_STRING => {
                        let ptr = unsafe { *(prop.data as *const *const c_char) };
                        let val = unsafe { cstr_to_string(ptr) };
                        bus.push(PlayerEvent::VideoCodecChanged(
                            (!val.is_empty()).then_some(val),
                        ));
                    }
                    OBS_AUDIO_CODEC if prop.format == MPV_FORMAT_STRING => {
                        let ptr = unsafe { *(prop.data as *const *const c_char) };
                        let val = unsafe { cstr_to_string(ptr) };
                        bus.push(PlayerEvent::AudioCodecChanged(
                            (!val.is_empty()).then_some(val),
                        ));
                    }
                    OBS_FPS if prop.format == MPV_FORMAT_DOUBLE => {
                        let fps = unsafe { *(prop.data as *const f64) };
                        bus.push(PlayerEvent::FpsChanged(fps));
                    }
                    OBS_CHAPTER_LIST if prop.format == MPV_FORMAT_STRING => {
                        let ptr = unsafe { *(prop.data as *const *const c_char) };
                        let json = unsafe { cstr_to_string(ptr) };
                        let chapters = parse_chapter_list_json(&json);
                        bus.push(PlayerEvent::ChaptersUpdated(chapters));
                    }
                    OBS_CHAPTER if prop.format == MPV_FORMAT_INT64 => {
                        let idx = unsafe { *(prop.data as *const i64) };
                        bus.push(PlayerEvent::ChapterChanged(idx));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

fn get_string_prop(api: &MpvApi, handle: *mut MpvHandle, name: &str) -> Option<String> {
    let cname = CString::new(name).ok()?;
    let ptr = unsafe { (api.get_property_string)(handle, cname.as_ptr()) };
    if ptr.is_null() {
        return None;
    }
    let val = unsafe { CStr::from_ptr(ptr).to_string_lossy().into_owned() };
    unsafe { (api.free)(ptr as *mut c_void) };
    Some(val)
}

unsafe fn cstr_to_string(ptr: *const c_char) -> String {
    if ptr.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(ptr).to_string_lossy().into_owned() }
    }
}

pub(crate) fn parse_track_list_json(json: &str) -> Vec<TrackInfo> {
    let Ok(raw) = serde_json::from_str::<Vec<MpvTrackEntry>>(json) else {
        return Vec::new();
    };
    raw.into_iter()
        .filter_map(|e| {
            let kind = match e.track_type.as_str() {
                "video" => TrackKind::Video,
                "audio" => TrackKind::Audio,
                "sub" => TrackKind::Subtitle,
                _ => return None,
            };
            Some(TrackInfo {
                id: e.id,
                kind,
                title: e.title.unwrap_or_default(),
                lang: e.lang,
                codec: e.codec,
                selected: e.selected,
                external: e.external,
            })
        })
        .collect()
}

pub(crate) fn parse_chapter_list_json(json: &str) -> Vec<ChapterInfo> {
    let Ok(raw) = serde_json::from_str::<Vec<MpvChapterEntry>>(json) else {
        return Vec::new();
    };
    raw.into_iter()
        .enumerate()
        .map(|(i, c)| ChapterInfo {
            index: i as i64,
            title: c
                .title
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_else(|| format!("فصل {}", i + 1)),
            time_secs: c.time.max(0.0),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_video_options_use_hardware_gl_not_software_rasterizer() {
        let opts = android_video_options();
        assert!(opts.contains(&("vo", "gpu")));
        assert!(opts.contains(&("gpu-context", "android")));
        assert!(opts.contains(&("hwdec", "mediacodec-copy")));
        // gpu-sw forces a software GL rasterizer that real phones lack.
        assert!(!opts.iter().any(|(k, _)| *k == "gpu-sw"));
    }
}
