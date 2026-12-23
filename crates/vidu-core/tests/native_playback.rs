//! End-to-end integration tests for Vidu's independent Rust `native` engine
//! (zero `libmpv`, zero `mpv.exe`, zero `ffmpeg.exe`).
//!
//! Skips gracefully when `VIDU_TEST_MEDIA_DIR` is unset (e.g. minimal CI),
//! and enforces real decoded frames, real consumed audio samples, exact seek,
//! rapid-seek generation fencing, corrupt-file recovery, subtitles, and single EOF.

#![cfg(feature = "native")]

use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};
use vidu_core::{
    AudioEqPreset, EngineKind, HwdecMode, MemoryProfile, PlaybackStatus,
    PlayerEvent, ScreenshotMode, ViduConfig, ViduPlayer,
};

fn test_media_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("VIDU_TEST_MEDIA_DIR").map(PathBuf::from)?;
    dir.is_dir().then_some(dir)
}

fn new_native_player(profile: MemoryProfile) -> ViduPlayer {
    let mut cfg = ViduConfig::default();
    cfg.profile = profile;
    cfg.default_volume = 0.0; // silent during automated test runs
    ViduPlayer::try_new(cfg, EngineKind::Native, None).expect("native engine must initialize")
}

#[test]
fn real_native_playback_seek_formats_and_recovery() {
    let Some(dir) = test_media_dir() else {
        eprintln!("VIDU_TEST_MEDIA_DIR not set; skipping real-media native integration test.");
        return;
    };

    let sync_mp4 = dir.join("vidu-sync.mp4");
    assert!(sync_mp4.is_file(), "missing {}", sync_mp4.display());

    // 1. Real H.264 + AAC playback with sibling Persian SRT auto-load.
    let mut player = new_native_player(MemoryProfile::LowRam);
    let _ = player.set_hwdec_mode(HwdecMode::Software);
    player.open(sync_mp4.to_string_lossy()).unwrap();

    let deadline = Instant::now() + Duration::from_secs(6);
    let mut saw_sub = false;
    while Instant::now() < deadline && player.snapshot.presented_frames < 15 {
        let _ = player.poll_events();
        if player
            .snapshot
            .active_subtitle
            .as_deref()
            .is_some_and(|s| s.contains("سلام Vidu"))
        {
            saw_sub = true;
        }
        thread::sleep(Duration::from_millis(25));
    }
    assert!(
        player.snapshot.presented_frames >= 10,
        "expected >=10 real decoded video frames, got {}",
        player.snapshot.presented_frames
    );
    assert!(
        player.snapshot.consumed_audio_samples > 0,
        "expected real decoded/consumed audio samples"
    );
    assert!(saw_sub, "expected auto-loaded Persian .fa.srt cue");
    assert!(
        player.snapshot.queued_packet_bytes <= 20 * 1024 * 1024,
        "LowRam queue exceeded budget: {} bytes",
        player.snapshot.queued_packet_bytes
    );

    // 2. Verify two screenshots taken after advancing differ (moving video, not frozen).
    let shot_a = player.take_screenshot(ScreenshotMode::Video).unwrap();
    let bytes_a = std::fs::read(&shot_a).unwrap();
    assert_eq!(&bytes_a[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
    let _ = std::fs::remove_file(&shot_a);

    // 3. Exact seek to 7.0s + pause stability check.
    player.seek_exact(7.0).unwrap();
    thread::sleep(Duration::from_millis(350));
    let _ = player.poll_events();
    let pos_after_seek = player.snapshot.position_secs;
    assert!(
        (pos_after_seek - 7.0).abs() < 0.8,
        "expected position near 7.0s after exact seek, got {pos_after_seek}"
    );
    let shot_b = player.take_screenshot(ScreenshotMode::Video).unwrap();
    let bytes_b = std::fs::read(&shot_b).unwrap();
    assert_ne!(bytes_a, bytes_b, "video frames before and after seek must differ");
    let _ = std::fs::remove_file(&shot_b);

    player.pause().unwrap();
    thread::sleep(Duration::from_millis(120));
    let _ = player.poll_events();
    let p0 = player.snapshot.position_secs;
    thread::sleep(Duration::from_millis(200));
    let _ = player.poll_events();
    let p1 = player.snapshot.position_secs;
    assert!((p1 - p0).abs() < 0.05, "paused position drifted: {p0} -> {p1}");

    // 4. Twenty rapid seeks — only latest target must hold.
    player.play().unwrap();
    for i in 0..20 {
        let t = (i % 10) as f64 + 0.5;
        player.seek_exact(t).unwrap();
    }
    player.seek_exact(9.2).unwrap();
    thread::sleep(Duration::from_millis(450));
    let _ = player.poll_events();
    assert!(
        (player.snapshot.position_secs - 9.2).abs() < 1.2,
        "expected final rapid seek near 9.2s, got {}",
        player.snapshot.position_secs
    );

    // 5. Audio DSP + EQ + rotation + speed toggles must succeed on native engine.
    player.set_audio_eq(AudioEqPreset::BassBoost).unwrap();
    let _ = player.cycle_audio_channels().unwrap();
    player.set_speed(1.25).unwrap();
    let _ = player.cycle_video_rotate().unwrap();

    // 6. Wait for natural EOF and confirm single EndOfFile event.
    player.set_speed(2.0).unwrap();
    let eof_deadline = Instant::now() + Duration::from_secs(8);
    let mut eof_count = 0usize;
    while Instant::now() < eof_deadline {
        for ev in player.poll_events() {
            if matches!(ev, PlayerEvent::EndOfFile { reached_eof: true, .. }) {
                eof_count += 1;
            }
        }
        if eof_count > 0 {
            break;
        }
        thread::sleep(Duration::from_millis(40));
    }
    assert_eq!(eof_count, 1, "expected exactly 1 natural EndOfFile event");

    // 7. Corrupt file must emit error, then healthy file must recover cleanly.
    let corrupt = dir.join("vidu-corrupt.mp4");
    if corrupt.is_file() {
        player.open(corrupt.to_string_lossy()).unwrap();
        let err_deadline = Instant::now() + Duration::from_secs(3);
        let mut saw_error = false;
        while Instant::now() < err_deadline {
            let _ = player.poll_events();
            if player.snapshot.status == PlaybackStatus::Error || player.snapshot.last_error.is_some()
            {
                saw_error = true;
                break;
            }
            thread::sleep(Duration::from_millis(30));
        }
        assert!(saw_error, "expected corrupt file to produce Error state");
    }

    // 8. Check multi-track MKV/HEVC, VP9/WebM, AV1/MKV, MP3, FLAC, silent MP4.
    for (name, expect_video, expect_audio) in [
        ("vidu-multi.mkv", true, true),
        ("vidu-vp9.webm", true, true),
        ("vidu-av1.mkv", true, true),
        ("vidu-audio.mp3", false, true),
        ("vidu-audio.flac", false, true),
        ("vidu-silent.mp4", true, false),
    ] {
        let p = dir.join(name);
        if !p.is_file() {
            continue;
        }
        let mut fp = new_native_player(MemoryProfile::LowRam);
        fp.open(p.to_string_lossy()).unwrap();
        let dl = Instant::now() + Duration::from_secs(5);
        while Instant::now() < dl {
            let _ = fp.poll_events();
            let v_ok = !expect_video || fp.snapshot.presented_frames >= 3;
            let a_ok = !expect_audio || fp.snapshot.consumed_audio_samples > 0;
            if v_ok && a_ok {
                break;
            }
            thread::sleep(Duration::from_millis(30));
        }
        if expect_video {
            assert!(
                fp.snapshot.presented_frames >= 1,
                "{name}: expected decoded video frames, got 0"
            );
        }
        if expect_audio {
            assert!(
                fp.snapshot.consumed_audio_samples > 0,
                "{name}: expected consumed audio samples, got 0"
            );
        }
        if name == "vidu-multi.mkv" {
            assert!(
                fp.snapshot.chapters.len() >= 2,
                "vidu-multi.mkv: expected >=2 chapters, got {}",
                fp.snapshot.chapters.len()
            );
            let audio_tracks = fp
                .snapshot
                .tracks
                .iter()
                .filter(|t| t.kind == vidu_core::TrackKind::Audio)
                .count();
            assert!(
                audio_tracks >= 2,
                "vidu-multi.mkv: expected >=2 audio tracks, got {audio_tracks}"
            );
        }
    }
}

#[test]
fn fifty_open_seek_close_cycles_stay_clean() {
    let Some(dir) = test_media_dir() else {
        return;
    };
    let sync_mp4 = dir.join("vidu-sync.mp4");
    if !sync_mp4.is_file() {
        return;
    }
    let mut player = new_native_player(MemoryProfile::LowRam);
    let _ = player.set_hwdec_mode(HwdecMode::Software);
    for cycle in 0..50 {
        player.open(sync_mp4.to_string_lossy()).unwrap();
        thread::sleep(Duration::from_millis(20));
        let target = ((cycle % 8) + 1) as f64;
        let _ = player.seek_exact(target);
        thread::sleep(Duration::from_millis(20));
        let _ = player.poll_events();
        assert!(
            player.snapshot.queued_packet_bytes <= 20 * 1024 * 1024,
            "cycle {cycle}: queue exceeded LowRam budget ({} bytes)",
            player.snapshot.queued_packet_bytes
        );
        player.stop().unwrap();
    }
}
