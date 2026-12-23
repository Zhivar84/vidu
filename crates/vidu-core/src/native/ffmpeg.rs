//! Dynamic `libloading` bindings to FFmpeg 8.1 LGPL shared libraries
//! (`avutil-60`, `avcodec-62`, `avformat-62`, `swresample-6`, `swscale-9`).
//!
//! All struct field offsets and constants were probed directly with MSVC against
//! `ffmpeg-n8.1.4-43-gfc652537fd-win64-lgpl-shared-8.1` headers and are guarded
//! by runtime major ABI version checks before dereferencing any struct field.

use crate::error::{Result, ViduError};
use libloading::Library;
use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

// Verified major ABI versions for FFmpeg 8.1.x.
pub const EXPECTED_AVUTIL_MAJOR: u32 = 60;
pub const EXPECTED_AVCODEC_MAJOR: u32 = 62;
pub const EXPECTED_AVFORMAT_MAJOR: u32 = 62;
pub const EXPECTED_SWRESAMPLE_MAJOR: u32 = 6;
pub const EXPECTED_SWSCALE_MAJOR: u32 = 9;

// Verified byte offsets probed via MSVC `offsetof` against FFmpeg 8.1.4 headers.
const OFF_AVFORMATCONTEXT_PB: usize = 32;
const OFF_AVFORMATCONTEXT_NB_STREAMS: usize = 44;
const OFF_AVFORMATCONTEXT_STREAMS: usize = 48;
const OFF_AVFORMATCONTEXT_NB_CHAPTERS: usize = 72;
const OFF_AVFORMATCONTEXT_CHAPTERS: usize = 80;
const OFF_AVFORMATCONTEXT_DURATION: usize = 104;
const OFF_AVFORMATCONTEXT_INTERRUPT_CB: usize = 216;

const OFF_AVSTREAM_INDEX: usize = 8;
const OFF_AVSTREAM_CODECPAR: usize = 16;
const OFF_AVSTREAM_TIME_BASE: usize = 32;
const OFF_AVSTREAM_DURATION: usize = 48;
const OFF_AVSTREAM_METADATA: usize = 80;
const OFF_AVSTREAM_AVG_FRAME_RATE: usize = 88;
const OFF_AVSTREAM_R_FRAME_RATE: usize = 204;

const OFF_AVCHAPTER_TIME_BASE: usize = 8;
const OFF_AVCHAPTER_START: usize = 16;
const OFF_AVCHAPTER_METADATA: usize = 32;

const OFF_AVCODECPARAMETERS_CODEC_TYPE: usize = 0;
const OFF_AVCODECPARAMETERS_CODEC_ID: usize = 4;
const OFF_AVCODECPARAMETERS_WIDTH: usize = 72;
const OFF_AVCODECPARAMETERS_HEIGHT: usize = 76;

const OFF_AVCODECCONTEXT_OPAQUE: usize = 48;
const OFF_AVCODECCONTEXT_PKT_TIMEBASE: usize = 92;
const OFF_AVCODECCONTEXT_WIDTH: usize = 112;
const OFF_AVCODECCONTEXT_HEIGHT: usize = 116;
const OFF_AVCODECCONTEXT_PIX_FMT: usize = 136;
const OFF_AVCODECCONTEXT_GET_FORMAT: usize = 192;
const OFF_AVCODECCONTEXT_SAMPLE_RATE: usize = 344;
const OFF_AVCODECCONTEXT_SAMPLE_FMT: usize = 348;
const OFF_AVCODECCONTEXT_CH_LAYOUT: usize = 352;
const OFF_AVCODECCONTEXT_HW_DEVICE_CTX: usize = 560;
const OFF_AVCODECCONTEXT_THREAD_COUNT: usize = 656;

const OFF_AVSUBTITLE_START_DISPLAY: usize = 4;
const OFF_AVSUBTITLE_END_DISPLAY: usize = 8;
const OFF_AVSUBTITLE_NUM_RECTS: usize = 12;
const OFF_AVSUBTITLE_RECTS: usize = 16;
const OFF_AVSUBTITLE_PTS: usize = 24;
const OFF_AVSUBTITLERECT_TYPE: usize = 76;
const OFF_AVSUBTITLERECT_TEXT: usize = 80;
const OFF_AVSUBTITLERECT_ASS: usize = 88;
const SUBTITLE_TEXT: c_int = 2;
const SUBTITLE_ASS: c_int = 3;
const AV_HWDEVICE_TYPE_D3D11VA: c_int = 7;
const AV_PIX_FMT_D3D11: c_int = 171;
const AV_PIX_FMT_NONE: c_int = -1;

const OFF_AVPACKET_PTS: usize = 8;
const OFF_AVPACKET_DTS: usize = 16;
const OFF_AVPACKET_SIZE: usize = 32;
const OFF_AVPACKET_STREAM_INDEX: usize = 36;
const OFF_AVPACKET_DURATION: usize = 64;

const OFF_AVFRAME_DATA: usize = 0;
const OFF_AVFRAME_LINESIZE: usize = 64;
const OFF_AVFRAME_WIDTH: usize = 104;
const OFF_AVFRAME_HEIGHT: usize = 108;
const OFF_AVFRAME_NB_SAMPLES: usize = 112;
const OFF_AVFRAME_FORMAT: usize = 116;
const OFF_AVFRAME_PTS: usize = 136;
const OFF_AVFRAME_SAMPLE_RATE: usize = 180;
const OFF_AVFRAME_BEST_EFFORT_TS: usize = 304;
const OFF_AVFRAME_CH_LAYOUT: usize = 384;

const OFF_AVDICTIONARYENTRY_VALUE: usize = 8;

pub const AV_PIX_FMT_BGRA: i32 = 28;
pub const AV_SAMPLE_FMT_FLT: i32 = 3;
pub const AVMEDIA_TYPE_VIDEO: i32 = 0;
pub const AVMEDIA_TYPE_AUDIO: i32 = 1;
pub const AVMEDIA_TYPE_SUBTITLE: i32 = 3;
pub const AVSEEK_FLAG_BACKWARD: i32 = 1;
pub const AV_TIME_BASE: i64 = 1_000_000;
pub const AV_NOPTS_VALUE: i64 = i64::MIN;
pub const SWS_BILINEAR: i32 = 2;
pub const SWS_BICUBIC: i32 = 4;
pub const AVERROR_EOF: i32 = -541_478_725;
pub const AVERROR_EAGAIN: i32 = -11;
const AV_CHANNEL_ORDER_NATIVE: i32 = 1;
const AV_CH_LAYOUT_STEREO: u64 = 3;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct AvRational {
    pub num: c_int,
    pub den: c_int,
}

impl AvRational {
    pub fn to_f64(self) -> f64 {
        if self.den == 0 {
            0.0
        } else {
            self.num as f64 / self.den as f64
        }
    }
}

/// Matches FFmpeg's `AVChannelLayout` (verified size = 24 bytes).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct AvChannelLayout {
    pub order: c_int,
    pub nb_channels: c_int,
    pub mask: u64,
    pub opaque: *mut c_void,
}

impl AvChannelLayout {
    pub const fn stereo() -> Self {
        Self {
            order: AV_CHANNEL_ORDER_NATIVE,
            nb_channels: 2,
            mask: AV_CH_LAYOUT_STEREO,
            opaque: ptr::null_mut(),
        }
    }
}

#[repr(C)]
struct AvIOInterruptCB {
    callback: Option<unsafe extern "C" fn(*mut c_void) -> c_int>,
    opaque: *mut c_void,
}

unsafe extern "C" fn interrupt_trampoline(opaque: *mut c_void) -> c_int {
    if opaque.is_null() {
        return 0;
    }
    // SAFETY: `opaque` points to an `Arc<AtomicBool>` kept alive by `AvFormatCtx`.
    let flag = unsafe { &*(opaque as *const AtomicBool) };
    i32::from(flag.load(Ordering::Relaxed))
}

#[derive(Debug, Clone)]
pub struct StreamMeta {
    pub index: i32,
    pub media_type: i32,
    pub codec_id: i32,
    pub codec_name: String,
    pub time_base: AvRational,
    pub duration_secs: f64,
    pub width: i32,
    pub height: i32,
    pub fps: f64,
    pub title: String,
    pub lang: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ChapterMeta {
    pub title: String,
    pub time_secs: f64,
}

pub struct FfmpegLibs {
    _avutil: Library,
    _swresample: Library,
    _swscale: Library,
    _avcodec: Library,
    _avformat: Library,
    pub loaded_dir: PathBuf,

    // avutil
    av_frame_alloc: unsafe extern "C" fn() -> *mut c_void,
    av_frame_free: unsafe extern "C" fn(*mut *mut c_void),
    av_frame_unref: unsafe extern "C" fn(*mut c_void),
    av_strerror: unsafe extern "C" fn(c_int, *mut c_char, usize) -> c_int,
    av_dict_get:
        unsafe extern "C" fn(*const c_void, *const c_char, *const c_void, c_int) -> *mut c_void,
    av_free: unsafe extern "C" fn(*mut c_void),
    av_rescale_q: unsafe extern "C" fn(i64, AvRational, AvRational) -> i64,
    av_buffer_ref: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    av_buffer_unref: unsafe extern "C" fn(*mut *mut c_void),
    av_hwdevice_ctx_create: unsafe extern "C" fn(
        *mut *mut c_void,
        c_int,
        *const c_char,
        *mut c_void,
        c_int,
    ) -> c_int,
    av_hwframe_transfer_data: unsafe extern "C" fn(*mut c_void, *const c_void, c_int) -> c_int,

    // avcodec
    av_packet_alloc: unsafe extern "C" fn() -> *mut c_void,
    av_packet_free: unsafe extern "C" fn(*mut *mut c_void),
    av_packet_unref: unsafe extern "C" fn(*mut c_void),
    avcodec_find_decoder: unsafe extern "C" fn(c_int) -> *const c_void,
    avcodec_alloc_context3: unsafe extern "C" fn(*const c_void) -> *mut c_void,
    avcodec_free_context: unsafe extern "C" fn(*mut *mut c_void),
    avcodec_parameters_to_context: unsafe extern "C" fn(*mut c_void, *const c_void) -> c_int,
    avcodec_open2: unsafe extern "C" fn(*mut c_void, *const c_void, *mut *mut c_void) -> c_int,
    avcodec_send_packet: unsafe extern "C" fn(*mut c_void, *const c_void) -> c_int,
    avcodec_receive_frame: unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int,
    avcodec_decode_subtitle2:
        unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_int, *const c_void) -> c_int,
    avsubtitle_free: unsafe extern "C" fn(*mut c_void),
    avcodec_flush_buffers: unsafe extern "C" fn(*mut c_void),
    avcodec_get_name: unsafe extern "C" fn(c_int) -> *const c_char,

    // avformat
    avformat_alloc_context: unsafe extern "C" fn() -> *mut c_void,
    avformat_open_input:
        unsafe extern "C" fn(*mut *mut c_void, *const c_char, *const c_void, *mut *mut c_void) -> c_int,
    avformat_find_stream_info: unsafe extern "C" fn(*mut c_void, *mut *mut c_void) -> c_int,
    avformat_close_input: unsafe extern "C" fn(*mut *mut c_void),
    av_read_frame: unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int,
    av_seek_frame: unsafe extern "C" fn(*mut c_void, c_int, i64, c_int) -> c_int,

    // swresample
    swr_alloc_set_opts2: unsafe extern "C" fn(
        *mut *mut c_void,
        *const AvChannelLayout,
        c_int,
        c_int,
        *const AvChannelLayout,
        c_int,
        c_int,
        c_int,
        *mut c_void,
    ) -> c_int,
    swr_init: unsafe extern "C" fn(*mut c_void) -> c_int,
    swr_free: unsafe extern "C" fn(*mut *mut c_void),
    swr_convert: unsafe extern "C" fn(
        *mut c_void,
        *mut *mut u8,
        c_int,
        *const *const u8,
        c_int,
    ) -> c_int,
    swr_get_delay: unsafe extern "C" fn(*mut c_void, i64) -> i64,

    // swscale
    sws_get_context: unsafe extern "C" fn(
        c_int,
        c_int,
        c_int,
        c_int,
        c_int,
        c_int,
        c_int,
        *mut c_void,
        *mut c_void,
        *const f64,
    ) -> *mut c_void,
    sws_free_context: unsafe extern "C" fn(*mut c_void),
    sws_scale: unsafe extern "C" fn(
        *mut c_void,
        *const *const u8,
        *const c_int,
        c_int,
        c_int,
        *const *mut u8,
        *const c_int,
    ) -> c_int,
}

// SAFETY: FFmpeg library handles and function pointers remain valid while `FfmpegLibs` is alive.
unsafe impl Send for FfmpegLibs {}
unsafe impl Sync for FfmpegLibs {}

impl FfmpegLibs {
    pub fn load(custom_dir: Option<&Path>) -> Result<Arc<Self>> {
        let mut last_err = String::new();
        for dir in candidate_ffmpeg_dirs(custom_dir) {
            match unsafe { Self::try_load_from(&dir) } {
                Ok(libs) => return Ok(Arc::new(libs)),
                Err(e) => last_err = format!("{} ({e})", dir.display()),
            }
        }
        Err(ViduError::EngineUnavailable {
            engine: "native",
            reason: format!("FFmpeg 8.1 LGPL shared DLLs not found; last attempt: {last_err}"),
        })
    }

    unsafe fn try_load_from(dir: &Path) -> Result<Self> {
        let join = |name: &str| {
            if dir.as_os_str().is_empty() {
                PathBuf::from(name)
            } else {
                dir.join(name)
            }
        };

        // Load in dependency order so Windows resolves transitive DLL references cleanly.
        let avutil = unsafe { Library::new(join("avutil-60.dll")) }
            .map_err(|e| ViduError::EngineUnavailable { engine: "native", reason: e.to_string() })?;
        let swresample = unsafe { Library::new(join("swresample-6.dll")) }
            .map_err(|e| ViduError::EngineUnavailable { engine: "native", reason: e.to_string() })?;
        let swscale = unsafe { Library::new(join("swscale-9.dll")) }
            .map_err(|e| ViduError::EngineUnavailable { engine: "native", reason: e.to_string() })?;
        let avcodec = unsafe { Library::new(join("avcodec-62.dll")) }
            .map_err(|e| ViduError::EngineUnavailable { engine: "native", reason: e.to_string() })?;
        let avformat = unsafe { Library::new(join("avformat-62.dll")) }
            .map_err(|e| ViduError::EngineUnavailable { engine: "native", reason: e.to_string() })?;

        macro_rules! sym {
            ($lib:expr, $name:literal, $ty:ty) => {{
                let s = unsafe { $lib.get::<$ty>($name) }.map_err(|e| {
                    ViduError::EngineUnavailable {
                        engine: "native",
                        reason: format!("missing symbol: {e}"),
                    }
                })?;
                *s
            }};
        }

        // Verify exact major ABI versions before allowing any struct field offset access.
        let check_ver = |lib: &Library, name: &[u8], expected: u32| -> Result<()> {
            let f = unsafe { lib.get::<unsafe extern "C" fn() -> c_uint>(name) }.map_err(|e| {
                ViduError::EngineUnavailable { engine: "native", reason: e.to_string() }
            })?;
            let major = unsafe { (*f)() } >> 16;
            if major != expected {
                return Err(ViduError::EngineUnavailable {
                    engine: "native",
                    reason: format!("ABI major version mismatch for {}: expected {expected}, got {major}", String::from_utf8_lossy(name)),
                });
            }
            Ok(())
        };
        check_ver(&avutil, b"avutil_version\0", EXPECTED_AVUTIL_MAJOR)?;
        check_ver(&avcodec, b"avcodec_version\0", EXPECTED_AVCODEC_MAJOR)?;
        check_ver(&avformat, b"avformat_version\0", EXPECTED_AVFORMAT_MAJOR)?;
        check_ver(&swresample, b"swresample_version\0", EXPECTED_SWRESAMPLE_MAJOR)?;
        check_ver(&swscale, b"swscale_version\0", EXPECTED_SWSCALE_MAJOR)?;

        Ok(Self {
            av_frame_alloc: sym!(avutil, b"av_frame_alloc\0", unsafe extern "C" fn() -> *mut c_void),
            av_frame_free: sym!(avutil, b"av_frame_free\0", unsafe extern "C" fn(*mut *mut c_void)),
            av_frame_unref: sym!(avutil, b"av_frame_unref\0", unsafe extern "C" fn(*mut c_void)),
            av_strerror: sym!(avutil, b"av_strerror\0", unsafe extern "C" fn(c_int, *mut c_char, usize) -> c_int),
            av_dict_get: sym!(avutil, b"av_dict_get\0", unsafe extern "C" fn(*const c_void, *const c_char, *const c_void, c_int) -> *mut c_void),
            av_free: sym!(avutil, b"av_free\0", unsafe extern "C" fn(*mut c_void)),
            av_rescale_q: sym!(avutil, b"av_rescale_q\0", unsafe extern "C" fn(i64, AvRational, AvRational) -> i64),
            av_buffer_ref: sym!(avutil, b"av_buffer_ref\0", unsafe extern "C" fn(*mut c_void) -> *mut c_void),
            av_buffer_unref: sym!(avutil, b"av_buffer_unref\0", unsafe extern "C" fn(*mut *mut c_void)),
            av_hwdevice_ctx_create: sym!(
                avutil,
                b"av_hwdevice_ctx_create\0",
                unsafe extern "C" fn(*mut *mut c_void, c_int, *const c_char, *mut c_void, c_int) -> c_int
            ),
            av_hwframe_transfer_data: sym!(
                avutil,
                b"av_hwframe_transfer_data\0",
                unsafe extern "C" fn(*mut c_void, *const c_void, c_int) -> c_int
            ),

            av_packet_alloc: sym!(avcodec, b"av_packet_alloc\0", unsafe extern "C" fn() -> *mut c_void),
            av_packet_free: sym!(avcodec, b"av_packet_free\0", unsafe extern "C" fn(*mut *mut c_void)),
            av_packet_unref: sym!(avcodec, b"av_packet_unref\0", unsafe extern "C" fn(*mut c_void)),
            avcodec_find_decoder: sym!(avcodec, b"avcodec_find_decoder\0", unsafe extern "C" fn(c_int) -> *const c_void),
            avcodec_alloc_context3: sym!(avcodec, b"avcodec_alloc_context3\0", unsafe extern "C" fn(*const c_void) -> *mut c_void),
            avcodec_free_context: sym!(avcodec, b"avcodec_free_context\0", unsafe extern "C" fn(*mut *mut c_void)),
            avcodec_parameters_to_context: sym!(avcodec, b"avcodec_parameters_to_context\0", unsafe extern "C" fn(*mut c_void, *const c_void) -> c_int),
            avcodec_open2: sym!(avcodec, b"avcodec_open2\0", unsafe extern "C" fn(*mut c_void, *const c_void, *mut *mut c_void) -> c_int),
            avcodec_send_packet: sym!(avcodec, b"avcodec_send_packet\0", unsafe extern "C" fn(*mut c_void, *const c_void) -> c_int),
            avcodec_receive_frame: sym!(avcodec, b"avcodec_receive_frame\0", unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int),
            avcodec_decode_subtitle2: sym!(
                avcodec,
                b"avcodec_decode_subtitle2\0",
                unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_int, *const c_void) -> c_int
            ),
            avsubtitle_free: sym!(avcodec, b"avsubtitle_free\0", unsafe extern "C" fn(*mut c_void)),
            avcodec_flush_buffers: sym!(avcodec, b"avcodec_flush_buffers\0", unsafe extern "C" fn(*mut c_void)),
            avcodec_get_name: sym!(avcodec, b"avcodec_get_name\0", unsafe extern "C" fn(c_int) -> *const c_char),

            avformat_alloc_context: sym!(avformat, b"avformat_alloc_context\0", unsafe extern "C" fn() -> *mut c_void),
            avformat_open_input: sym!(avformat, b"avformat_open_input\0", unsafe extern "C" fn(*mut *mut c_void, *const c_char, *const c_void, *mut *mut c_void) -> c_int),
            avformat_find_stream_info: sym!(avformat, b"avformat_find_stream_info\0", unsafe extern "C" fn(*mut c_void, *mut *mut c_void) -> c_int),
            avformat_close_input: sym!(avformat, b"avformat_close_input\0", unsafe extern "C" fn(*mut *mut c_void)),
            av_read_frame: sym!(avformat, b"av_read_frame\0", unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int),
            av_seek_frame: sym!(avformat, b"av_seek_frame\0", unsafe extern "C" fn(*mut c_void, c_int, i64, c_int) -> c_int),

            swr_alloc_set_opts2: sym!(
                swresample,
                b"swr_alloc_set_opts2\0",
                unsafe extern "C" fn(*mut *mut c_void, *const AvChannelLayout, c_int, c_int, *const AvChannelLayout, c_int, c_int, c_int, *mut c_void) -> c_int
            ),
            swr_init: sym!(swresample, b"swr_init\0", unsafe extern "C" fn(*mut c_void) -> c_int),
            swr_free: sym!(swresample, b"swr_free\0", unsafe extern "C" fn(*mut *mut c_void)),
            swr_convert: sym!(swresample, b"swr_convert\0", unsafe extern "C" fn(*mut c_void, *mut *mut u8, c_int, *const *const u8, c_int) -> c_int),
            swr_get_delay: sym!(swresample, b"swr_get_delay\0", unsafe extern "C" fn(*mut c_void, i64) -> i64),

            sws_get_context: sym!(
                swscale,
                b"sws_getContext\0",
                unsafe extern "C" fn(c_int, c_int, c_int, c_int, c_int, c_int, c_int, *mut c_void, *mut c_void, *const f64) -> *mut c_void
            ),
            sws_free_context: sym!(swscale, b"sws_freeContext\0", unsafe extern "C" fn(*mut c_void)),
            sws_scale: sym!(
                swscale,
                b"sws_scale\0",
                unsafe extern "C" fn(*mut c_void, *const *const u8, *const c_int, c_int, c_int, *const *mut u8, *const c_int) -> c_int
            ),

            _avutil: avutil,
            _swresample: swresample,
            _swscale: swscale,
            _avcodec: avcodec,
            _avformat: avformat,
            loaded_dir: dir.to_path_buf(),
        })
    }

    pub fn err(&self, code: c_int) -> ViduError {
        let mut buf = [0u8; 256];
        // SAFETY: `buf` is valid writable memory of length `buf.len()`.
        unsafe { (self.av_strerror)(code, buf.as_mut_ptr() as *mut c_char, buf.len()) };
        let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        let msg = String::from_utf8_lossy(&buf[..end]).into_owned();
        ViduError::Ffmpeg { code, message: msg }
    }

    fn codec_name(&self, codec_id: i32) -> String {
        // SAFETY: `avcodec_get_name` returns a static C string.
        let p = unsafe { (self.avcodec_get_name)(codec_id) };
        if p.is_null() {
            "unknown".into()
        } else {
            unsafe { CStr::from_ptr(p).to_string_lossy().into_owned() }
        }
    }

    fn dict_get_str(&self, dict: *const c_void, key: &str) -> Option<String> {
        if dict.is_null() {
            return None;
        }
        let ckey = CString::new(key).ok()?;
        // SAFETY: `dict` is a valid `AVDictionary*` from FFmpeg.
        let entry = unsafe { (self.av_dict_get)(dict, ckey.as_ptr(), ptr::null(), 0) };
        if entry.is_null() {
            return None;
        }
        let val_ptr = unsafe { *(entry.cast::<u8>().add(OFF_AVDICTIONARYENTRY_VALUE) as *const *const c_char) };
        if val_ptr.is_null() {
            None
        } else {
            Some(unsafe { CStr::from_ptr(val_ptr).to_string_lossy().into_owned() })
        }
    }

    pub fn free_raw(&self, ptr: *mut c_void) {
        if !ptr.is_null() {
            unsafe { (self.av_free)(ptr) };
        }
    }
}

pub fn candidate_ffmpeg_dirs(custom_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(d) = custom_dir {
        dirs.push(d.to_path_buf());
    }
    if let Ok(env_dir) = std::env::var("VIDU_FFMPEG_DIR") {
        if !env_dir.trim().is_empty() {
            dirs.push(PathBuf::from(env_dir));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            dirs.push(parent.to_path_buf());
            dirs.push(parent.join("ffmpeg"));
            dirs.push(parent.join("lib"));
        }
    }
    // Development convenience path (gitignored local checkout).
    if let Ok(entries) = std::fs::read_dir("third_party/ffmpeg-win64") {
        for e in entries.flatten() {
            let bin = e.path().join("bin");
            if bin.is_dir() {
                dirs.push(bin);
            }
        }
    }
    dirs.push(PathBuf::new());
    dirs
}

/// RAII owner for `AVFormatContext*` with cancellable `AVIOInterruptCB`.
pub struct AvFormatCtx {
    libs: Arc<FfmpegLibs>,
    ptr: *mut c_void,
    cancel: Arc<AtomicBool>,
}

// SAFETY: `AvFormatCtx` owns the format context exclusively; only `cancel` is shared atomically.
unsafe impl Send for AvFormatCtx {}

impl AvFormatCtx {
    pub fn open(libs: Arc<FfmpegLibs>, source: &str, cancel: Arc<AtomicBool>) -> Result<Self> {
        let csrc = CString::new(source).map_err(|e| ViduError::InvalidSource(e.to_string()))?;
        let mut raw = unsafe { (libs.avformat_alloc_context)() };
        if raw.is_null() {
            return Err(ViduError::EngineUnavailable {
                engine: "native",
                reason: "avformat_alloc_context returned null".into(),
            });
        }

        // SAFETY: `OFF_AVFORMATCONTEXT_INTERRUPT_CB` verified against FFmpeg 8.1.4 headers.
        // `cancel` lives inside `Arc` stored on `self` for the full lifetime of `raw`.
        unsafe {
            let cb_ptr = raw.cast::<u8>().add(OFF_AVFORMATCONTEXT_INTERRUPT_CB) as *mut AvIOInterruptCB;
            *cb_ptr = AvIOInterruptCB {
                callback: Some(interrupt_trampoline),
                opaque: Arc::as_ptr(&cancel) as *mut c_void,
            };
        }

        let rc = unsafe { (libs.avformat_open_input)(&mut raw, csrc.as_ptr(), ptr::null(), ptr::null_mut()) };
        if rc < 0 {
            return Err(libs.err(rc));
        }

        let ctx = Self { libs, ptr: raw, cancel };
        let rc2 = unsafe { (ctx.libs.avformat_find_stream_info)(ctx.ptr, ptr::null_mut()) };
        if rc2 < 0 {
            return Err(ctx.libs.err(rc2));
        }
        let _ = OFF_AVFORMATCONTEXT_PB;
        Ok(ctx)
    }

    pub fn duration_secs(&self) -> f64 {
        let dur = unsafe { *(self.ptr.cast::<u8>().add(OFF_AVFORMATCONTEXT_DURATION) as *const i64) };
        if dur == AV_NOPTS_VALUE || dur < 0 {
            0.0
        } else {
            dur as f64 / AV_TIME_BASE as f64
        }
    }

    pub fn streams(&self) -> Vec<StreamMeta> {
        let nb = unsafe { *(self.ptr.cast::<u8>().add(OFF_AVFORMATCONTEXT_NB_STREAMS) as *const u32) };
        let streams_ptr = unsafe { *(self.ptr.cast::<u8>().add(OFF_AVFORMATCONTEXT_STREAMS) as *const *const *mut c_void) };
        if streams_ptr.is_null() {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(nb as usize);
        for i in 0..nb as usize {
            let st = unsafe { *streams_ptr.add(i) };
            if st.is_null() {
                continue;
            }
            let index = unsafe { *(st.cast::<u8>().add(OFF_AVSTREAM_INDEX) as *const c_int) };
            let codecpar = unsafe { *(st.cast::<u8>().add(OFF_AVSTREAM_CODECPAR) as *const *const c_void) };
            if codecpar.is_null() {
                continue;
            }
            let media_type = unsafe { *(codecpar.cast::<u8>().add(OFF_AVCODECPARAMETERS_CODEC_TYPE) as *const c_int) };
            let codec_id = unsafe { *(codecpar.cast::<u8>().add(OFF_AVCODECPARAMETERS_CODEC_ID) as *const c_int) };
            let width = unsafe { *(codecpar.cast::<u8>().add(OFF_AVCODECPARAMETERS_WIDTH) as *const c_int) };
            let height = unsafe { *(codecpar.cast::<u8>().add(OFF_AVCODECPARAMETERS_HEIGHT) as *const c_int) };
            let time_base = unsafe { *(st.cast::<u8>().add(OFF_AVSTREAM_TIME_BASE) as *const AvRational) };
            let dur_raw = unsafe { *(st.cast::<u8>().add(OFF_AVSTREAM_DURATION) as *const i64) };
            let avg_fps = unsafe { *(st.cast::<u8>().add(OFF_AVSTREAM_AVG_FRAME_RATE) as *const AvRational) }.to_f64();
            let r_fps = unsafe { *(st.cast::<u8>().add(OFF_AVSTREAM_R_FRAME_RATE) as *const AvRational) }.to_f64();
            let meta = unsafe { *(st.cast::<u8>().add(OFF_AVSTREAM_METADATA) as *const *const c_void) };

            let duration_secs = if dur_raw != AV_NOPTS_VALUE && dur_raw > 0 {
                dur_raw as f64 * time_base.to_f64()
            } else {
                self.duration_secs()
            };
            let fps = if avg_fps > 1.0 && avg_fps < 240.0 {
                avg_fps
            } else if r_fps > 1.0 && r_fps < 240.0 {
                r_fps
            } else {
                0.0
            };
            out.push(StreamMeta {
                index,
                media_type,
                codec_id,
                codec_name: self.libs.codec_name(codec_id),
                time_base,
                duration_secs,
                width,
                height,
                fps,
                title: self.libs.dict_get_str(meta, "title").unwrap_or_default(),
                lang: self.libs.dict_get_str(meta, "language"),
            });
        }
        out
    }

    pub fn chapters(&self) -> Vec<ChapterMeta> {
        let nb = unsafe { *(self.ptr.cast::<u8>().add(OFF_AVFORMATCONTEXT_NB_CHAPTERS) as *const u32) };
        let chs = unsafe { *(self.ptr.cast::<u8>().add(OFF_AVFORMATCONTEXT_CHAPTERS) as *const *const *mut c_void) };
        if chs.is_null() {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(nb as usize);
        for i in 0..nb as usize {
            let ch = unsafe { *chs.add(i) };
            if ch.is_null() {
                continue;
            }
            let tb = unsafe { *(ch.cast::<u8>().add(OFF_AVCHAPTER_TIME_BASE) as *const AvRational) };
            let start = unsafe { *(ch.cast::<u8>().add(OFF_AVCHAPTER_START) as *const i64) };
            let meta = unsafe { *(ch.cast::<u8>().add(OFF_AVCHAPTER_METADATA) as *const *const c_void) };
            let title = self
                .libs
                .dict_get_str(meta, "title")
                .unwrap_or_else(|| format!("فصل {}", i + 1));
            out.push(ChapterMeta {
                title,
                time_secs: (start as f64 * tb.to_f64()).max(0.0),
            });
        }
        out
    }

    pub fn stream_codecpar(&self, index: i32) -> Option<*const c_void> {
        let nb = unsafe { *(self.ptr.cast::<u8>().add(OFF_AVFORMATCONTEXT_NB_STREAMS) as *const u32) };
        if index < 0 || index as u32 >= nb {
            return None;
        }
        let streams_ptr = unsafe { *(self.ptr.cast::<u8>().add(OFF_AVFORMATCONTEXT_STREAMS) as *const *const *mut c_void) };
        let st = unsafe { *streams_ptr.add(index as usize) };
        if st.is_null() {
            None
        } else {
            let cp = unsafe { *(st.cast::<u8>().add(OFF_AVSTREAM_CODECPAR) as *const *const c_void) };
            (!cp.is_null()).then_some(cp)
        }
    }

    pub fn read_packet(&mut self, pkt: &mut AvPacket) -> c_int {
        unsafe { (self.libs.av_read_frame)(self.ptr, pkt.ptr) }
    }

    pub fn seek_backward_secs(&mut self, seconds: f64) -> Result<()> {
        let ts = (seconds.max(0.0) * AV_TIME_BASE as f64) as i64;
        let rc = unsafe { (self.libs.av_seek_frame)(self.ptr, -1, ts, AVSEEK_FLAG_BACKWARD) };
        if rc < 0 {
            Err(self.libs.err(rc))
        } else {
            Ok(())
        }
    }

    pub fn cancel_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancel)
    }
}

impl Drop for AvFormatCtx {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        if !self.ptr.is_null() {
            unsafe { (self.libs.avformat_close_input)(&mut self.ptr) };
        }
    }
}

pub struct AvPacket {
    libs: Arc<FfmpegLibs>,
    ptr: *mut c_void,
}

unsafe impl Send for AvPacket {}

impl AvPacket {
    pub fn new(libs: Arc<FfmpegLibs>) -> Result<Self> {
        let ptr = unsafe { (libs.av_packet_alloc)() };
        if ptr.is_null() {
            return Err(ViduError::EngineUnavailable {
                engine: "native",
                reason: "av_packet_alloc returned null".into(),
            });
        }
        Ok(Self { libs, ptr })
    }

    pub fn unref(&mut self) {
        unsafe { (self.libs.av_packet_unref)(self.ptr) };
    }

    pub fn stream_index(&self) -> i32 {
        unsafe { *(self.ptr.cast::<u8>().add(OFF_AVPACKET_STREAM_INDEX) as *const c_int) }
    }

    pub fn size(&self) -> usize {
        let s = unsafe { *(self.ptr.cast::<u8>().add(OFF_AVPACKET_SIZE) as *const c_int) };
        s.max(0) as usize
    }

    pub fn pts(&self) -> i64 {
        unsafe { *(self.ptr.cast::<u8>().add(OFF_AVPACKET_PTS) as *const i64) }
    }

    pub fn dts(&self) -> i64 {
        unsafe { *(self.ptr.cast::<u8>().add(OFF_AVPACKET_DTS) as *const i64) }
    }

    pub fn duration(&self) -> i64 {
        unsafe { *(self.ptr.cast::<u8>().add(OFF_AVPACKET_DURATION) as *const i64) }
    }
}

impl Drop for AvPacket {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { (self.libs.av_packet_free)(&mut self.ptr) };
        }
    }
}

pub struct AvFrame {
    libs: Arc<FfmpegLibs>,
    ptr: *mut c_void,
}

unsafe impl Send for AvFrame {}

impl AvFrame {
    pub fn new(libs: Arc<FfmpegLibs>) -> Result<Self> {
        let ptr = unsafe { (libs.av_frame_alloc)() };
        if ptr.is_null() {
            return Err(ViduError::EngineUnavailable {
                engine: "native",
                reason: "av_frame_alloc returned null".into(),
            });
        }
        Ok(Self { libs, ptr })
    }

    pub fn unref(&mut self) {
        unsafe { (self.libs.av_frame_unref)(self.ptr) };
    }

    pub fn width(&self) -> i32 {
        unsafe { *(self.ptr.cast::<u8>().add(OFF_AVFRAME_WIDTH) as *const c_int) }
    }

    pub fn height(&self) -> i32 {
        unsafe { *(self.ptr.cast::<u8>().add(OFF_AVFRAME_HEIGHT) as *const c_int) }
    }

    pub fn format(&self) -> i32 {
        unsafe { *(self.ptr.cast::<u8>().add(OFF_AVFRAME_FORMAT) as *const c_int) }
    }

    pub fn nb_samples(&self) -> i32 {
        unsafe { *(self.ptr.cast::<u8>().add(OFF_AVFRAME_NB_SAMPLES) as *const c_int) }
    }

    pub fn sample_rate(&self) -> i32 {
        unsafe { *(self.ptr.cast::<u8>().add(OFF_AVFRAME_SAMPLE_RATE) as *const c_int) }
    }

    pub fn ch_layout(&self) -> AvChannelLayout {
        unsafe { *(self.ptr.cast::<u8>().add(OFF_AVFRAME_CH_LAYOUT) as *const AvChannelLayout) }
    }

    pub fn best_pts(&self) -> i64 {
        let b = unsafe { *(self.ptr.cast::<u8>().add(OFF_AVFRAME_BEST_EFFORT_TS) as *const i64) };
        if b != AV_NOPTS_VALUE {
            b
        } else {
            unsafe { *(self.ptr.cast::<u8>().add(OFF_AVFRAME_PTS) as *const i64) }
        }
    }

    pub fn data_ptrs(&self) -> [*const u8; 8] {
        unsafe { *(self.ptr.cast::<u8>().add(OFF_AVFRAME_DATA) as *const [*const u8; 8]) }
    }

    pub fn linesizes(&self) -> [c_int; 8] {
        unsafe { *(self.ptr.cast::<u8>().add(OFF_AVFRAME_LINESIZE) as *const [c_int; 8]) }
    }
}

impl Drop for AvFrame {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { (self.libs.av_frame_free)(&mut self.ptr) };
        }
    }
}

pub struct HwDeviceCtx {
    libs: Arc<FfmpegLibs>,
    ptr: *mut c_void,
}

unsafe impl Send for HwDeviceCtx {}

impl HwDeviceCtx {
    pub fn try_create_d3d11va(libs: Arc<FfmpegLibs>) -> Result<Self> {
        let mut raw = ptr::null_mut();
        let rc = unsafe {
            (libs.av_hwdevice_ctx_create)(
                &mut raw,
                AV_HWDEVICE_TYPE_D3D11VA,
                ptr::null(),
                ptr::null_mut(),
                0,
            )
        };
        if rc < 0 || raw.is_null() {
            Err(libs.err(rc))
        } else {
            Ok(Self { libs, ptr: raw })
        }
    }

    pub fn clone_ref(&self) -> *mut c_void {
        unsafe { (self.libs.av_buffer_ref)(self.ptr) }
    }
}

impl Drop for HwDeviceCtx {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { (self.libs.av_buffer_unref)(&mut self.ptr) };
        }
    }
}

unsafe extern "C" fn d3d11_get_format(_ctx: *mut c_void, pix_fmts: *const c_int) -> c_int {
    if pix_fmts.is_null() {
        return AV_PIX_FMT_NONE;
    }
    let mut first = AV_PIX_FMT_NONE;
    let mut i = 0usize;
    loop {
        let fmt = unsafe { *pix_fmts.add(i) };
        if fmt == AV_PIX_FMT_NONE {
            break;
        }
        if i == 0 {
            first = fmt;
        }
        if fmt == AV_PIX_FMT_D3D11 {
            return fmt;
        }
        i += 1;
        if i > 64 {
            break;
        }
    }
    first
}

pub fn transfer_hw_frame(libs: &FfmpegLibs, dst_sw: &mut AvFrame, src_hw: &AvFrame) -> Result<()> {
    let rc = unsafe { (libs.av_hwframe_transfer_data)(dst_sw.ptr, src_hw.ptr, 0) };
    if rc < 0 {
        Err(libs.err(rc))
    } else {
        Ok(())
    }
}

pub struct DecodedSubtitle {
    pub start_secs: f64,
    pub end_secs: f64,
    pub text: String,
}

pub struct AvCodecCtx {
    libs: Arc<FfmpegLibs>,
    ptr: *mut c_void,
    _hw_ref: Option<HwDeviceCtx>,
    pub hw_active: bool,
}

unsafe impl Send for AvCodecCtx {}

impl AvCodecCtx {
    pub fn open_from_stream(
        libs: Arc<FfmpegLibs>,
        fmt: &AvFormatCtx,
        stream: &StreamMeta,
        threads: i32,
    ) -> Result<Self> {
        Self::open_from_stream_hw(libs, fmt, stream, threads, None)
    }

    pub fn open_from_stream_hw(
        libs: Arc<FfmpegLibs>,
        fmt: &AvFormatCtx,
        stream: &StreamMeta,
        threads: i32,
        hw_device: Option<HwDeviceCtx>,
    ) -> Result<Self> {
        let codecpar = fmt
            .stream_codecpar(stream.index)
            .ok_or_else(|| ViduError::InvalidState(format!("stream {} missing codecpar", stream.index)))?;
        let decoder = unsafe { (libs.avcodec_find_decoder)(stream.codec_id) };
        if decoder.is_null() {
            return Err(ViduError::EngineUnavailable {
                engine: "native",
                reason: format!("no decoder found for codec '{}'", stream.codec_name),
            });
        }
        let raw = unsafe { (libs.avcodec_alloc_context3)(decoder) };
        if raw.is_null() {
            return Err(ViduError::EngineUnavailable {
                engine: "native",
                reason: "avcodec_alloc_context3 returned null".into(),
            });
        }
        let mut hw_active = false;
        let mut ctx = Self {
            libs,
            ptr: raw,
            _hw_ref: hw_device,
            hw_active: false,
        };
        let rc = unsafe { (ctx.libs.avcodec_parameters_to_context)(ctx.ptr, codecpar) };
        if rc < 0 {
            return Err(ctx.libs.err(rc));
        }
        unsafe {
            *(ctx.ptr.cast::<u8>().add(OFF_AVCODECCONTEXT_PKT_TIMEBASE) as *mut AvRational) =
                stream.time_base;
            *(ctx.ptr.cast::<u8>().add(OFF_AVCODECCONTEXT_THREAD_COUNT) as *mut c_int) =
                threads.max(0);
            if let Some(ref hw) = ctx._hw_ref {
                let b_ref = hw.clone_ref();
                if !b_ref.is_null() {
                    *(ctx.ptr.cast::<u8>().add(OFF_AVCODECCONTEXT_HW_DEVICE_CTX) as *mut *mut c_void) =
                        b_ref;
                    let cb: unsafe extern "C" fn(*mut c_void, *const c_int) -> c_int = d3d11_get_format;
                    *(ctx.ptr.cast::<u8>().add(OFF_AVCODECCONTEXT_GET_FORMAT)
                        as *mut Option<unsafe extern "C" fn(*mut c_void, *const c_int) -> c_int>) =
                        Some(cb);
                    hw_active = true;
                }
            }
        }
        let _ = OFF_AVCODECCONTEXT_OPAQUE;
        let rc2 = unsafe { (ctx.libs.avcodec_open2)(ctx.ptr, decoder, ptr::null_mut()) };
        if rc2 < 0 {
            return Err(ctx.libs.err(rc2));
        }
        ctx.hw_active = hw_active;
        Ok(ctx)
    }

    pub fn is_d3d11_frame(frame: &AvFrame) -> bool {
        frame.format() == AV_PIX_FMT_D3D11
    }

    pub fn decode_subtitle(&mut self, pkt: &AvPacket, time_base: AvRational) -> Option<DecodedSubtitle> {
        #[repr(C, align(8))]
        struct AlignedSubtitleBuf([u8; 32]);
        let mut sub_buf = AlignedSubtitleBuf([0u8; 32]);
        let mut got: c_int = 0;
        let rc = unsafe {
            (self.libs.avcodec_decode_subtitle2)(
                self.ptr,
                sub_buf.0.as_mut_ptr() as *mut c_void,
                &mut got,
                pkt.ptr,
            )
        };
        if rc < 0 || got == 0 {
            return None;
        }
        let tb = time_base.to_f64();
        let raw_pts = unsafe { *(sub_buf.0.as_ptr().add(OFF_AVSUBTITLE_PTS) as *const i64) };
        let base_secs = if raw_pts != AV_NOPTS_VALUE && raw_pts > 0 {
            raw_pts as f64 / AV_TIME_BASE as f64
        } else if pkt.pts() != AV_NOPTS_VALUE {
            pkt.pts() as f64 * tb
        } else {
            0.0
        };
        let start_ms = unsafe { *(sub_buf.0.as_ptr().add(OFF_AVSUBTITLE_START_DISPLAY) as *const u32) };
        let end_ms = unsafe { *(sub_buf.0.as_ptr().add(OFF_AVSUBTITLE_END_DISPLAY) as *const u32) };
        let num_rects = unsafe { *(sub_buf.0.as_ptr().add(OFF_AVSUBTITLE_NUM_RECTS) as *const u32) };
        let rects_ptr = unsafe { *(sub_buf.0.as_ptr().add(OFF_AVSUBTITLE_RECTS) as *const *const *const u8) };
        let mut parts = Vec::new();
        if !rects_ptr.is_null() {
            for i in 0..num_rects.min(16) as usize {
                let rect = unsafe { *rects_ptr.add(i) };
                if rect.is_null() {
                    continue;
                }
                let rtype = unsafe { *(rect.add(OFF_AVSUBTITLERECT_TYPE) as *const c_int) };
                if rtype == SUBTITLE_TEXT {
                    let p = unsafe { *(rect.add(OFF_AVSUBTITLERECT_TEXT) as *const *const c_char) };
                    if !p.is_null() {
                        parts.push(unsafe { CStr::from_ptr(p).to_string_lossy().into_owned() });
                    }
                } else if rtype == SUBTITLE_ASS {
                    let p = unsafe { *(rect.add(OFF_AVSUBTITLERECT_ASS) as *const *const c_char) };
                    if !p.is_null() {
                        let raw_ass = unsafe { CStr::from_ptr(p).to_string_lossy().into_owned() };
                        // Embedded MKV/SSA dialogue lines may have comma-separated fields; keep text after 8th comma if present.
                        let text = raw_ass
                            .splitn(9, ',')
                            .nth(8)
                            .unwrap_or(&raw_ass);
                        parts.push(crate::native::subtitle::strip_ass_tags(text));
                    }
                }
            }
        }
        unsafe { (self.libs.avsubtitle_free)(sub_buf.0.as_mut_ptr() as *mut c_void) };
        let joined = parts.join("\n").trim().to_string();
        if joined.is_empty() {
            return None;
        }
        let dur_secs = if end_ms > start_ms {
            (end_ms - start_ms) as f64 / 1000.0
        } else if pkt.duration() > 0 {
            pkt.duration() as f64 * tb
        } else {
            3.0
        };
        let start_secs = (base_secs + start_ms as f64 / 1000.0).max(0.0);
        Some(DecodedSubtitle {
            start_secs,
            end_secs: start_secs + dur_secs.max(0.5),
            text: joined,
        })
    }

    pub fn send_packet(&mut self, pkt: Option<&AvPacket>) -> c_int {
        let p = pkt.map_or(ptr::null(), |x| x.ptr);
        unsafe { (self.libs.avcodec_send_packet)(self.ptr, p) }
    }

    pub fn receive_frame(&mut self, frame: &mut AvFrame) -> c_int {
        unsafe { (self.libs.avcodec_receive_frame)(self.ptr, frame.ptr) }
    }

    pub fn flush(&mut self) {
        unsafe { (self.libs.avcodec_flush_buffers)(self.ptr) };
    }

    pub fn width(&self) -> i32 {
        unsafe { *(self.ptr.cast::<u8>().add(OFF_AVCODECCONTEXT_WIDTH) as *const c_int) }
    }

    pub fn height(&self) -> i32 {
        unsafe { *(self.ptr.cast::<u8>().add(OFF_AVCODECCONTEXT_HEIGHT) as *const c_int) }
    }

    pub fn pix_fmt(&self) -> i32 {
        unsafe { *(self.ptr.cast::<u8>().add(OFF_AVCODECCONTEXT_PIX_FMT) as *const c_int) }
    }

    pub fn sample_rate(&self) -> i32 {
        unsafe { *(self.ptr.cast::<u8>().add(OFF_AVCODECCONTEXT_SAMPLE_RATE) as *const c_int) }
    }

    pub fn sample_fmt(&self) -> i32 {
        unsafe { *(self.ptr.cast::<u8>().add(OFF_AVCODECCONTEXT_SAMPLE_FMT) as *const c_int) }
    }

    pub fn ch_layout(&self) -> AvChannelLayout {
        unsafe { *(self.ptr.cast::<u8>().add(OFF_AVCODECCONTEXT_CH_LAYOUT) as *const AvChannelLayout) }
    }
}

impl Drop for AvCodecCtx {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { (self.libs.avcodec_free_context)(&mut self.ptr) };
        }
    }
}

pub struct SwrCtx {
    libs: Arc<FfmpegLibs>,
    ptr: *mut c_void,
    out_rate: i32,
}

unsafe impl Send for SwrCtx {}

impl SwrCtx {
    pub fn new(
        libs: Arc<FfmpegLibs>,
        in_layout: AvChannelLayout,
        in_fmt: i32,
        in_rate: i32,
        out_rate: i32,
    ) -> Result<Self> {
        let out_layout = AvChannelLayout::stereo();
        let mut raw: *mut c_void = ptr::null_mut();
        let rc = unsafe {
            (libs.swr_alloc_set_opts2)(
                &mut raw,
                &out_layout,
                AV_SAMPLE_FMT_FLT,
                out_rate,
                &in_layout,
                in_fmt,
                in_rate,
                0,
                ptr::null_mut(),
            )
        };
        if rc < 0 || raw.is_null() {
            return Err(libs.err(rc));
        }
        let ctx = Self { libs, ptr: raw, out_rate };
        let rc2 = unsafe { (ctx.libs.swr_init)(ctx.ptr) };
        if rc2 < 0 {
            return Err(ctx.libs.err(rc2));
        }
        Ok(ctx)
    }

    /// Converts an `AVFrame` into interleaved stereo `f32` PCM samples at `out_rate`.
    pub fn convert_frame(&mut self, frame: &AvFrame, out: &mut Vec<f32>) -> Result<usize> {
        let nb_in = frame.nb_samples();
        let delay = unsafe { (self.libs.swr_get_delay)(self.ptr, frame.sample_rate().max(1) as i64) };
        let est_out = ((delay + nb_in as i64) * self.out_rate as i64 / frame.sample_rate().max(1) as i64 + 64) as usize;
        out.resize(est_out * 2, 0.0);
        let in_ptrs = frame.data_ptrs();
        let mut out_ptr = out.as_mut_ptr() as *mut u8;
        let converted = unsafe {
            (self.libs.swr_convert)(
                self.ptr,
                &mut out_ptr,
                est_out as c_int,
                in_ptrs.as_ptr(),
                nb_in,
            )
        };
        if converted < 0 {
            return Err(self.libs.err(converted));
        }
        out.truncate(converted as usize * 2);
        Ok(converted as usize)
    }

    pub fn flush(&mut self, out: &mut Vec<f32>) -> Result<usize> {
        let delay = unsafe { (self.libs.swr_get_delay)(self.ptr, self.out_rate as i64) }.max(0) as usize;
        if delay == 0 {
            out.clear();
            return Ok(0);
        }
        let cap = delay + 64;
        out.resize(cap * 2, 0.0);
        let mut out_ptr = out.as_mut_ptr() as *mut u8;
        let converted = unsafe {
            (self.libs.swr_convert)(
                self.ptr,
                &mut out_ptr,
                cap as c_int,
                ptr::null(),
                0,
            )
        };
        if converted < 0 {
            out.clear();
            return Err(self.libs.err(converted));
        }
        out.truncate(converted as usize * 2);
        Ok(converted as usize)
    }
}

impl Drop for SwrCtx {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { (self.libs.swr_free)(&mut self.ptr) };
        }
    }
}

pub struct SwsCtx {
    libs: Arc<FfmpegLibs>,
    ptr: *mut c_void,
    src_w: i32,
    src_h: i32,
    src_fmt: i32,
    dst_w: i32,
    dst_h: i32,
    flags: i32,
}

unsafe impl Send for SwsCtx {}

impl SwsCtx {
    pub fn ensure(
        slot: &mut Option<Self>,
        libs: &Arc<FfmpegLibs>,
        src_w: i32,
        src_h: i32,
        src_fmt: i32,
        dst_w: i32,
        dst_h: i32,
        flags: i32,
    ) -> Result<()> {
        let valid = slot.as_ref().is_some_and(|s| {
            s.src_w == src_w
                && s.src_h == src_h
                && s.src_fmt == src_fmt
                && s.dst_w == dst_w
                && s.dst_h == dst_h
                && s.flags == flags
        });
        if valid {
            return Ok(());
        }
        let raw = unsafe {
            (libs.sws_get_context)(
                src_w,
                src_h,
                src_fmt,
                dst_w,
                dst_h,
                AV_PIX_FMT_BGRA,
                flags,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            )
        };
        if raw.is_null() {
            return Err(ViduError::EngineUnavailable {
                engine: "native",
                reason: "sws_getContext returned null".into(),
            });
        }
        *slot = Some(Self {
            libs: Arc::clone(libs),
            ptr: raw,
            src_w,
            src_h,
            src_fmt,
            dst_w,
            dst_h,
            flags,
        });
        Ok(())
    }

    pub fn scale_to_bgra(&mut self, frame: &AvFrame, dst: &mut [u8], dst_stride: i32) -> Result<()> {
        let src_data = frame.data_ptrs();
        let src_stride = frame.linesizes();
        let dst_ptrs = [dst.as_mut_ptr(), ptr::null_mut(), ptr::null_mut(), ptr::null_mut()];
        let dst_strides = [dst_stride, 0, 0, 0];
        let rows = unsafe {
            (self.libs.sws_scale)(
                self.ptr,
                src_data.as_ptr(),
                src_stride.as_ptr(),
                0,
                self.src_h,
                dst_ptrs.as_ptr(),
                dst_strides.as_ptr(),
            )
        };
        if rows <= 0 {
            Err(ViduError::Output("sws_scale produced zero rows".into()))
        } else {
            Ok(())
        }
    }
}

impl Drop for SwsCtx {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { (self.libs.sws_free_context)(self.ptr) };
        }
    }
}

pub fn rescale_q(libs: &FfmpegLibs, ts: i64, from: AvRational, to: AvRational) -> i64 {
    unsafe { (libs.av_rescale_q)(ts, from, to) }
}
