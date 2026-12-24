//! Panic-safe C ABI bindings for `vidu-core`.
//!
//! Designed for thin native mobile shells (Android Kotlin/JNI, iOS SwiftUI)
//! and optional desktop or Flutter integrations with zero extra VM overhead.

use std::ffi::{c_char, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;
use vidu_core::{MemoryProfile, PlaybackStatus, ScreenshotMode, ViduConfig, ViduPlayer};

pub const VIDU_OK: i32 = 0;
pub const VIDU_ERR_NULL: i32 = -1;
pub const VIDU_ERR_UTF8: i32 = -2;
pub const VIDU_ERR_ENGINE: i32 = -3;
pub const VIDU_ERR_PANIC: i32 = -4;

pub struct ViduHandle {
    player: ViduPlayer,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct ViduSnapshot {
    pub status: i32,
    pub mpv_available: i32,
    pub profile: i32,
    pub audio_only: i32,
    pub muted: i32,
    pub video_width: i32,
    pub video_height: i32,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub buffered_secs: f64,
    pub volume: f64,
    pub speed: f64,
    pub selected_audio_track: i64,
    pub selected_sub_track: i64,
}

fn decode_profile(code: i32) -> MemoryProfile {
    match code {
        0 => MemoryProfile::LowRam,
        2 => MemoryProfile::HighQuality,
        _ => MemoryProfile::Balanced,
    }
}

fn encode_profile(profile: MemoryProfile) -> i32 {
    match profile {
        MemoryProfile::LowRam => 0,
        MemoryProfile::Balanced => 1,
        MemoryProfile::HighQuality => 2,
    }
}

fn encode_status(status: PlaybackStatus) -> i32 {
    match status {
        PlaybackStatus::Idle => 0,
        PlaybackStatus::Loading => 1,
        PlaybackStatus::Playing => 2,
        PlaybackStatus::Paused => 3,
        PlaybackStatus::Stopped => 4,
        PlaybackStatus::Ended => 5,
        PlaybackStatus::Error => 6,
    }
}

fn with_handle<F>(handle: *mut ViduHandle, f: F) -> i32
where
    F: FnOnce(&mut ViduPlayer) -> i32,
{
    if handle.is_null() {
        return VIDU_ERR_NULL;
    }
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller owns `handle` and ensures single-threaded access per call.
        let inner = unsafe { &mut *handle };
        f(&mut inner.player)
    }))
    .unwrap_or(VIDU_ERR_PANIC)
}

unsafe fn cstr_arg<'a>(ptr: *const c_char) -> Result<&'a str, i32> {
    if ptr.is_null() {
        return Err(VIDU_ERR_NULL);
    }
    unsafe { CStr::from_ptr(ptr) }
        .to_str()
        .map_err(|_| VIDU_ERR_UTF8)
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_create(profile: i32, audio_only: i32, force_mock: i32) -> *mut ViduHandle {
    catch_unwind(|| {
        let mut cfg = ViduConfig::load_or_default(None);
        cfg.profile = decode_profile(profile);
        cfg.audio_only_mode = audio_only != 0;
        let player = ViduPlayer::new(cfg, force_mock != 0);
        Box::into_raw(Box::new(ViduHandle { player }))
    })
    .unwrap_or(ptr::null_mut())
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "C" fn vidu_create_android(profile: i32, audio_only: i32, surface: usize) -> *mut ViduHandle {
    catch_unwind(|| {
        let mut cfg = ViduConfig::default();
        cfg.profile = decode_profile(profile);
        cfg.audio_only_mode = audio_only != 0;
        match ViduPlayer::try_new(cfg, vidu_core::EngineKind::Mpv, Some(surface)) {
            Ok(player) => Box::into_raw(Box::new(ViduHandle { player })),
            Err(_) => ptr::null_mut(),
        }
    }).unwrap_or(ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_destroy(handle: *mut ViduHandle) {
    if handle.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        drop(Box::from_raw(handle));
    }));
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_open(handle: *mut ViduHandle, uri_utf8: *const c_char) -> i32 {
    with_handle(handle, |player| {
        let Ok(uri) = (unsafe { cstr_arg(uri_utf8) }) else {
            return VIDU_ERR_UTF8;
        };
        if player.open(uri).is_ok() {
            VIDU_OK
        } else {
            VIDU_ERR_ENGINE
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_enqueue(
    handle: *mut ViduHandle,
    uri_utf8: *const c_char,
    autoplay_if_idle: i32,
) -> i32 {
    with_handle(handle, |player| {
        let Ok(uri) = (unsafe { cstr_arg(uri_utf8) }) else {
            return VIDU_ERR_UTF8;
        };
        if player.enqueue(uri, autoplay_if_idle != 0).is_ok() {
            VIDU_OK
        } else {
            VIDU_ERR_ENGINE
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_play(handle: *mut ViduHandle) -> i32 {
    with_handle(handle, |p| if p.play().is_ok() { VIDU_OK } else { VIDU_ERR_ENGINE })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_pause(handle: *mut ViduHandle) -> i32 {
    with_handle(handle, |p| if p.pause().is_ok() { VIDU_OK } else { VIDU_ERR_ENGINE })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_toggle_pause(handle: *mut ViduHandle) -> i32 {
    with_handle(handle, |p| {
        if p.toggle_pause().is_ok() {
            VIDU_OK
        } else {
            VIDU_ERR_ENGINE
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_stop(handle: *mut ViduHandle) -> i32 {
    with_handle(handle, |p| if p.stop().is_ok() { VIDU_OK } else { VIDU_ERR_ENGINE })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_next(handle: *mut ViduHandle) -> i32 {
    with_handle(handle, |p| if p.next().is_ok() { VIDU_OK } else { VIDU_ERR_ENGINE })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_prev(handle: *mut ViduHandle) -> i32 {
    with_handle(handle, |p| if p.prev().is_ok() { VIDU_OK } else { VIDU_ERR_ENGINE })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_seek_absolute(handle: *mut ViduHandle, seconds: f64) -> i32 {
    with_handle(handle, |p| {
        if p.seek_absolute(seconds).is_ok() {
            VIDU_OK
        } else {
            VIDU_ERR_ENGINE
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_seek_relative(handle: *mut ViduHandle, delta_seconds: f64) -> i32 {
    with_handle(handle, |p| {
        if p.seek_relative(delta_seconds).is_ok() {
            VIDU_OK
        } else {
            VIDU_ERR_ENGINE
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_set_volume(handle: *mut ViduHandle, volume: f64) -> i32 {
    with_handle(handle, |p| {
        if p.set_volume(volume).is_ok() {
            VIDU_OK
        } else {
            VIDU_ERR_ENGINE
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_toggle_mute(handle: *mut ViduHandle) -> i32 {
    with_handle(handle, |p| {
        if p.toggle_mute().is_ok() {
            VIDU_OK
        } else {
            VIDU_ERR_ENGINE
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_set_speed(handle: *mut ViduHandle, speed: f64) -> i32 {
    with_handle(handle, |p| {
        if p.set_speed(speed).is_ok() {
            VIDU_OK
        } else {
            VIDU_ERR_ENGINE
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_set_profile(handle: *mut ViduHandle, profile: i32) -> i32 {
    with_handle(handle, |p| {
        if p.set_profile(decode_profile(profile)).is_ok() {
            VIDU_OK
        } else {
            VIDU_ERR_ENGINE
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_set_audio_only(handle: *mut ViduHandle, audio_only: i32) -> i32 {
    with_handle(handle, |p| {
        if p.set_audio_only(audio_only != 0).is_ok() {
            VIDU_OK
        } else {
            VIDU_ERR_ENGINE
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_select_audio_track(handle: *mut ViduHandle, track_id: i64) -> i32 {
    let id = (track_id >= 0).then_some(track_id);
    with_handle(handle, |p| {
        if p.select_audio_track(id).is_ok() {
            VIDU_OK
        } else {
            VIDU_ERR_ENGINE
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_select_subtitle_track(handle: *mut ViduHandle, track_id: i64) -> i32 {
    let id = (track_id >= 0).then_some(track_id);
    with_handle(handle, |p| {
        if p.select_subtitle_track(id).is_ok() {
            VIDU_OK
        } else {
            VIDU_ERR_ENGINE
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_add_subtitle(handle: *mut ViduHandle, path_utf8: *const c_char) -> i32 {
    with_handle(handle, |p| {
        let Ok(path) = (unsafe { cstr_arg(path_utf8) }) else {
            return VIDU_ERR_UTF8;
        };
        if p.add_subtitle(path).is_ok() {
            VIDU_OK
        } else {
            VIDU_ERR_ENGINE
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_set_video_window(handle: *mut ViduHandle, native_handle: usize) -> i32 {
    with_handle(handle, |p| {
        if p.set_video_window(native_handle).is_ok() {
            VIDU_OK
        } else {
            VIDU_ERR_ENGINE
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_cycle_aspect_ratio(handle: *mut ViduHandle) -> i32 {
    with_handle(handle, |p| if p.cycle_aspect_ratio().is_ok() { VIDU_OK } else { VIDU_ERR_ENGINE })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_cycle_hwdec(handle: *mut ViduHandle) -> i32 {
    with_handle(handle, |p| if p.cycle_hwdec_mode().is_ok() { VIDU_OK } else { VIDU_ERR_ENGINE })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_cycle_audio_eq(handle: *mut ViduHandle) -> i32 {
    with_handle(handle, |p| if p.cycle_audio_eq().is_ok() { VIDU_OK } else { VIDU_ERR_ENGINE })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_set_audio_delay(handle: *mut ViduHandle, secs: f64) -> i32 {
    with_handle(handle, |p| if p.set_audio_delay(secs).is_ok() { VIDU_OK } else { VIDU_ERR_ENGINE })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_adjust_sub_scale(handle: *mut ViduHandle, delta: f64) -> i32 {
    with_handle(handle, |p| if p.adjust_sub_scale(delta).is_ok() { VIDU_OK } else { VIDU_ERR_ENGINE })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_adjust_sub_delay(handle: *mut ViduHandle, delta_secs: f64) -> i32 {
    with_handle(handle, |p| if p.adjust_sub_delay(delta_secs).is_ok() { VIDU_OK } else { VIDU_ERR_ENGINE })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_set_video_zoom(handle: *mut ViduHandle, delta_zoom: f64) -> i32 {
    with_handle(handle, |p| if p.adjust_video_zoom(delta_zoom).is_ok() { VIDU_OK } else { VIDU_ERR_ENGINE })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_cycle_video_rotate(handle: *mut ViduHandle) -> i32 {
    with_handle(handle, |p| if p.cycle_video_rotate().is_ok() { VIDU_OK } else { VIDU_ERR_ENGINE })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_toggle_deinterlace(handle: *mut ViduHandle) -> i32 {
    with_handle(handle, |p| if p.toggle_deinterlace().is_ok() { VIDU_OK } else { VIDU_ERR_ENGINE })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_cycle_ab_loop(handle: *mut ViduHandle) -> i32 {
    with_handle(handle, |p| if p.cycle_ab_loop().is_ok() { VIDU_OK } else { VIDU_ERR_ENGINE })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_frame_step(handle: *mut ViduHandle, forward: i32) -> i32 {
    with_handle(handle, |p| if p.frame_step(forward != 0).is_ok() { VIDU_OK } else { VIDU_ERR_ENGINE })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_next_chapter(handle: *mut ViduHandle) -> i32 {
    with_handle(handle, |p| if p.next_chapter().is_ok() { VIDU_OK } else { VIDU_ERR_ENGINE })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_prev_chapter(handle: *mut ViduHandle) -> i32 {
    with_handle(handle, |p| if p.prev_chapter().is_ok() { VIDU_OK } else { VIDU_ERR_ENGINE })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_set_sleep_timer_minutes(handle: *mut ViduHandle, minutes: u64) -> i32 {
    with_handle(handle, |p| {
        p.set_sleep_timer_minutes(minutes);
        VIDU_OK
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_screenshot(handle: *mut ViduHandle, include_subtitles: i32) -> i32 {
    let mode = if include_subtitles != 0 {
        ScreenshotMode::Subtitles
    } else {
        ScreenshotMode::Video
    };
    with_handle(handle, |p| if p.take_screenshot(mode).is_ok() { VIDU_OK } else { VIDU_ERR_ENGINE })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_toggle_deband(handle: *mut ViduHandle) -> i32 {
    with_handle(handle, |p| if p.toggle_deband().is_ok() { VIDU_OK } else { VIDU_ERR_ENGINE })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_toggle_hflip(handle: *mut ViduHandle) -> i32 {
    with_handle(handle, |p| if p.toggle_hflip().is_ok() { VIDU_OK } else { VIDU_ERR_ENGINE })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_cycle_tone_mapping(handle: *mut ViduHandle) -> i32 {
    with_handle(handle, |p| if p.cycle_tone_mapping().is_ok() { VIDU_OK } else { VIDU_ERR_ENGINE })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_toggle_sub_visibility(handle: *mut ViduHandle) -> i32 {
    with_handle(handle, |p| if p.toggle_sub_visibility().is_ok() { VIDU_OK } else { VIDU_ERR_ENGINE })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_cycle_audio_channels(handle: *mut ViduHandle) -> i32 {
    with_handle(handle, |p| if p.cycle_audio_channels().is_ok() { VIDU_OK } else { VIDU_ERR_ENGINE })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_toggle_pitch_correction(handle: *mut ViduHandle) -> i32 {
    with_handle(handle, |p| if p.toggle_pitch_correction().is_ok() { VIDU_OK } else { VIDU_ERR_ENGINE })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_poll_snapshot(
    handle: *mut ViduHandle,
    out_snapshot: *mut ViduSnapshot,
) -> i32 {
    if out_snapshot.is_null() {
        return VIDU_ERR_NULL;
    }
    with_handle(handle, |p| {
        let _ = p.poll_events();
        let s = &p.snapshot;
        let out = ViduSnapshot {
            status: encode_status(s.status),
            mpv_available: i32::from(s.mpv_available),
            profile: encode_profile(s.profile),
            audio_only: i32::from(s.audio_only),
            muted: i32::from(s.muted),
            video_width: s.video_width as i32,
            video_height: s.video_height as i32,
            position_secs: s.position_secs,
            duration_secs: s.duration_secs,
            buffered_secs: s.buffered_secs,
            volume: s.volume,
            speed: s.speed,
            selected_audio_track: s.selected_audio_track.unwrap_or(-1),
            selected_sub_track: s.selected_sub_track.unwrap_or(-1),
        };
        unsafe { *out_snapshot = out };
        VIDU_OK
    })
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct ViduTelemetryV2 {
    pub queued_packet_bytes: u64,
    pub live_video_frames: u64,
    pub presented_frames: u64,
    pub dropped_frames: u64,
    pub consumed_audio_samples: u64,
    pub generation: u64,
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_poll_telemetry_v2(
    handle: *mut ViduHandle,
    out_telemetry: *mut ViduTelemetryV2,
) -> i32 {
    if out_telemetry.is_null() {
        return VIDU_ERR_NULL;
    }
    with_handle(handle, |p| {
        let _ = p.poll_events();
        let s = &p.snapshot;
        let out = ViduTelemetryV2 {
            queued_packet_bytes: s.queued_packet_bytes as u64,
            live_video_frames: s.live_video_frames as u64,
            presented_frames: s.presented_frames,
            dropped_frames: s.dropped_frames,
            consumed_audio_samples: s.consumed_audio_samples,
            generation: s.generation,
        };
        unsafe { *out_telemetry = out };
        VIDU_OK
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_active_subtitle_string(handle: *mut ViduHandle) -> *mut c_char {
    if handle.is_null() {
        return ptr::null_mut();
    }
    catch_unwind(AssertUnwindSafe(|| {
        let inner = unsafe { &*handle };
        let Some(ref cue) = inner.player.snapshot.active_subtitle else {
            return ptr::null_mut();
        };
        CString::new(cue.replace('\0', ""))
            .map(CString::into_raw)
            .unwrap_or(ptr::null_mut())
    }))
    .unwrap_or(ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_tracks_json(handle: *mut ViduHandle) -> *mut c_char {
    if handle.is_null() {
        return ptr::null_mut();
    }
    catch_unwind(AssertUnwindSafe(|| {
        let inner = unsafe { &mut *handle };
        let json = serde_json::to_string(&inner.player.snapshot.tracks).unwrap_or_else(|_| "[]".into());
        CString::new(json).map(CString::into_raw).unwrap_or(ptr::null_mut())
    }))
    .unwrap_or(ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_diagnostic_string(handle: *mut ViduHandle) -> *mut c_char {
    if handle.is_null() {
        return ptr::null_mut();
    }
    catch_unwind(AssertUnwindSafe(|| {
        let inner = unsafe { &*handle };
        CString::new(inner.player.diagnostic().replace('\0', ""))
            .map(CString::into_raw)
            .unwrap_or(ptr::null_mut())
    }))
    .unwrap_or(ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "C" fn vidu_string_free(ptr: *mut c_char) {
    if ptr.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        drop(CString::from_raw(ptr));
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_roundtrip_with_mock() {
        let handle = vidu_create(0, 0, 1);
        assert!(!handle.is_null());

        let uri = CString::new("sample.mkv").unwrap();
        assert_eq!(vidu_open(handle, uri.as_ptr()), VIDU_OK);

        let mut snap = ViduSnapshot::default();
        assert_eq!(vidu_poll_snapshot(handle, &mut snap), VIDU_OK);
        assert_eq!(snap.status, encode_status(PlaybackStatus::Playing));
        assert_eq!(snap.profile, 0);

        let json_ptr = vidu_tracks_json(handle);
        assert!(!json_ptr.is_null());
        let json = unsafe { CStr::from_ptr(json_ptr) }.to_str().unwrap();
        assert!(json.contains("hevc"));
        vidu_string_free(json_ptr);

        assert_eq!(vidu_seek_absolute(handle, 30.0), VIDU_OK);
        assert_eq!(vidu_poll_snapshot(handle, &mut snap), VIDU_OK);
        assert!((snap.position_secs - 30.0).abs() < 0.5);

        vidu_destroy(handle);
    }
}
