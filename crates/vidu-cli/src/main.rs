use std::env;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::thread;
use std::time::Duration;
use vidu_core::{
    all_media_extensions, format_timestamp, AspectRatio, AudioEqPreset, EngineKind, HwdecMode,
    MemoryProfile, PlaybackStatus, ScreenshotMode, ViduConfig, ViduPlayer,
};

struct CliArgs {
    engine: EngineKind,
    ffmpeg_dir: Option<PathBuf>,
    profile: Option<MemoryProfile>,
    audio_only: bool,
    force_mock: bool,
    volume: Option<f64>,
    speed: Option<f64>,
    start_secs: Option<f64>,
    aspect: Option<AspectRatio>,
    hwdec: Option<HwdecMode>,
    eq: Option<AudioEqPreset>,
    mpv_conf: Option<PathBuf>,
    sleep_mins: Option<u64>,
    subtitles: Vec<String>,
    mpv_path: Option<PathBuf>,
    show_info: bool,
    interactive: bool,
    files: Vec<String>,
}

fn parse_args() -> Result<CliArgs, String> {
    let mut args = CliArgs {
        engine: EngineKind::Default,
        ffmpeg_dir: None,
        profile: None,
        audio_only: false,
        force_mock: false,
        volume: None,
        speed: None,
        start_secs: None,
        aspect: None,
        hwdec: None,
        eq: None,
        mpv_conf: None,
        sleep_mins: None,
        subtitles: Vec::new(),
        mpv_path: None,
        show_info: false,
        interactive: false,
        files: Vec::new(),
    };

    let mut it = env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print_help();
                std::process::exit(0);
            }
            "--info" => args.show_info = true,
            "--audio-only" | "--no-video" => args.audio_only = true,
            "--mock" => {
                args.force_mock = true;
                args.engine = EngineKind::Mock;
            }
            "--engine" => {
                let val = it.next().ok_or("missing value for --engine")?;
                args.engine = match val.to_ascii_lowercase().as_str() {
                    "default" => EngineKind::Default,
                    "native" => EngineKind::Native,
                    "mpv" => EngineKind::Mpv,
                    "mock" => EngineKind::Mock,
                    _ => return Err(format!("unknown engine '{val}' (use default, native, mpv, mock)")),
                };
            }
            "--ffmpeg-dir" => {
                args.ffmpeg_dir = Some(PathBuf::from(it.next().ok_or("missing path for --ffmpeg-dir")?));
            }
            "-i" | "--interactive" => args.interactive = true,
            "--profile" => {
                let val = it.next().ok_or("missing value for --profile")?;
                args.profile = Some(MemoryProfile::parse(&val).ok_or_else(|| {
                    format!("unknown profile '{val}' (use low-ram, balanced, high-quality)")
                })?);
            }
            "--aspect" => {
                let val = it.next().ok_or("missing value for --aspect")?;
                args.aspect = Some(
                    AspectRatio::parse(&val)
                        .ok_or_else(|| format!("unknown aspect '{val}' (auto, 16:9, 4:3, 21:9, 1:1)"))?,
                );
            }
            "--hwdec" => {
                let val = it.next().ok_or("missing value for --hwdec")?;
                args.hwdec = Some(
                    HwdecMode::parse(&val)
                        .ok_or_else(|| format!("unknown hwdec '{val}' (auto-safe, auto-copy, no)"))?,
                );
            }
            "--eq" => {
                let val = it.next().ok_or("missing value for --eq")?;
                args.eq = Some(AudioEqPreset::parse(&val).ok_or_else(|| {
                    format!("unknown eq preset '{val}' (off, bass, vocal, night, cinema, treble)")
                })?);
            }
            "--sleep" => {
                let val = it.next().ok_or("missing minutes for --sleep")?;
                args.sleep_mins = Some(val.parse::<u64>().map_err(|_| format!("invalid minutes '{val}'"))?);
            }
            "--mpv-conf" => {
                args.mpv_conf = Some(PathBuf::from(it.next().ok_or("missing path for --mpv-conf")?));
            }
            "--volume" => {
                let val = it.next().ok_or("missing value for --volume")?;
                args.volume = Some(val.parse::<f64>().map_err(|_| format!("invalid volume '{val}'"))?);
            }
            "--speed" => {
                let val = it.next().ok_or("missing value for --speed")?;
                args.speed = Some(val.parse::<f64>().map_err(|_| format!("invalid speed '{val}'"))?);
            }
            "--start" => {
                let val = it.next().ok_or("missing value for --start")?;
                args.start_secs = Some(val.parse::<f64>().map_err(|_| format!("invalid start time '{val}'"))?);
            }
            "--sub" | "--sub-file" => {
                args.subtitles.push(it.next().ok_or("missing path for --sub")?);
            }
            "--mpv-lib" => {
                args.mpv_path = Some(PathBuf::from(it.next().ok_or("missing path for --mpv-lib")?));
            }
            other if other.starts_with('-') => {
                return Err(format!("unknown flag: {other} (try --help)"));
            }
            file => args.files.push(file.to_string()),
        }
    }
    Ok(args)
}

fn print_help() {
    println!(
        "vidu-cli {} — پخش‌کننده سبک خط‌فرمان (مبتنی بر vidu-core + libmpv)

استفاده:
  vidu-cli [OPTIONS] <file-or-url>...

گزینه‌ها:
  --profile <low-ram|balanced|high-quality>   پروفایل حافظه و کیفیت
  --audio-only, --no-video                    حالت فقط-صوت (آزادسازی خروجی ویدیو و GPU)
  --hwdec <auto-safe|auto-copy|no>            حالت دیکد سخت‌افزاری
  --aspect <auto|16:9|4:3|21:9|16:10|1:1>     نسبت تصویر
  --eq <off|bass|vocal|night|cinema|treble>   اکولایزر صوتی
  --sleep <minutes>                           تایمر خواب (توقف خودکار)
  --mpv-conf <file>                           واردکردن تنظیمات فایل mpv.conf
  --volume <0..150>                           میزان صدا
  --speed <0.25..4.0>                         سرعت پخش
  --start <seconds>                           شروع از ثانیه مشخص
  --sub <file>                                افزودن زیرنویس خارجی (SRT/ASS/VTT/...)
  --engine <default|native|mpv|mock>          انتخاب صریح موتور پخش
  --ffmpeg-dir <path>                         مسیر کتابخانه‌های FFmpeg 8.1 LGPL
  --mpv-lib <path>                            مسیر دلخواه libmpv-2.dll / libmpv.so.2
  --mock                                      اجرا با بک‌اند پیش‌نمایش
  -i, --interactive                           کنترل تعاملی
  --info                                      نمایش وضعیت موتور و فرمت‌های پشتیبانی‌شده
  -h, --help                                  نمایش راهنما",
        env!("CARGO_PKG_VERSION")
    );
}

fn main() {
    let args = match parse_args() {
        Ok(a) => a,
        Err(msg) => {
            eprintln!("error: {msg}");
            std::process::exit(2);
        }
    };

    let mut config = ViduConfig::load_or_default(None);
    if let Some(p) = args.profile {
        config.profile = p;
    }
    if args.audio_only {
        config.audio_only_mode = true;
    }
    if let Some(v) = args.volume {
        config.default_volume = v;
    }
    if let Some(s) = args.speed {
        config.default_speed = s;
    }
    if let Some(path) = args.mpv_path {
        config.mpv_library_path = Some(path);
    }
    if let Some(dir) = args.ffmpeg_dir {
        config.ffmpeg_library_dir = Some(dir);
    }

    let engine = if args.force_mock { EngineKind::Mock } else { args.engine };
    let mut player = match ViduPlayer::try_new(config, engine, None) {
        Ok(p) => p,
        Err(err) => {
            eprintln!("error: failed to initialize playback engine: {err}");
            std::process::exit(1);
        }
    };
    if let Some(conf) = args.mpv_conf {
        match player.import_mpv_conf(&conf) {
            Ok(n) => println!("Imported {n} option(s) from {}", conf.display()),
            Err(e) => eprintln!("Warning: mpv.conf import failed: {e}"),
        }
    }
    if let Some(aspect) = args.aspect {
        let _ = player.set_aspect_ratio(aspect);
    }
    if let Some(hwdec) = args.hwdec {
        let _ = player.set_hwdec_mode(hwdec);
    }
    if let Some(eq) = args.eq {
        let _ = player.set_audio_eq(eq);
    }
    if let Some(mins) = args.sleep_mins {
        player.set_sleep_timer_minutes(mins);
    }

    println!("Vidu CLI — {} [engine={}]", player.diagnostic(), player.snapshot.backend_name);
    println!(
        "Profile: {} (cache budget ~{} MiB, hwdec={}, eq={}, audio-only={})",
        player.snapshot.profile.label_en(),
        player.snapshot.profile.cache_budget_mib(),
        player.snapshot.hwdec_mode.label_en(),
        player.snapshot.audio_eq.label_en(),
        player.snapshot.audio_only
    );

    if args.show_info || args.files.is_empty() {
        let exts = all_media_extensions();
        println!("Supported media extensions ({}): {}", exts.len(), exts.join(", "));
        if args.files.is_empty() {
            println!("\nRun with --help for flags or pass a video/audio file or URL.");
            return;
        }
    }

    for file in &args.files {
        if let Err(err) = player.enqueue(file.clone(), true) {
            eprintln!("Failed to open {file}: {err}");
            std::process::exit(1);
        }
    }
    for sub in &args.subtitles {
        if let Err(err) = player.add_subtitle(sub) {
            eprintln!("Warning: subtitle '{sub}' failed: {err}");
        }
    }
    if let Some(start) = args.start_secs {
        let _ = player.seek_absolute(start);
    }

    if args.interactive {
        run_interactive(&mut player);
        return;
    }

    loop {
        let _ = player.poll_events();
        let s = &player.snapshot;
        print!(
            "\r[{}] {} | {} / {} | Vol {:.0}% | {:.2}x | F:{} D:{} A:{}   ",
            s.status.label_fa(),
            s.title,
            format_timestamp(s.position_secs),
            format_timestamp(s.duration_secs),
            s.volume,
            s.speed,
            s.presented_frames,
            s.dropped_frames,
            s.consumed_audio_samples
        );
        let _ = io::stdout().flush();

        if matches!(
            s.status,
            PlaybackStatus::Ended | PlaybackStatus::Stopped | PlaybackStatus::Error
        ) {
            println!();
            if let Some(err) = &s.last_error {
                eprintln!("Playback error: {err}");
                std::process::exit(1);
            }
            break;
        }
        thread::sleep(Duration::from_millis(120));
    }
}

fn run_interactive(player: &mut ViduPlayer) {
    println!(
        "Commands: p (play/pause), +/- (seek 10s), m (mute), n/b (next/prev), r (profile), \
         v (aspect), g (eq), h (hwdec), l (A-B loop), shot (screenshot), ch+ / ch- (chapter), \
         sleep <min>, s (status), q (quit)"
    );
    let stdin = io::stdin();
    let mut line = String::new();
    loop {
        let _ = player.poll_events();
        print!("vidu> ");
        let _ = io::stdout().flush();
        line.clear();
        if stdin.lock().read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let cmd = line.trim();
        match cmd {
            "p" | "pause" | "play" => { let _ = player.toggle_pause(); }
            "+" | "fwd" => { let _ = player.seek_relative(10.0); }
            "-" | "back" => { let _ = player.seek_relative(-10.0); }
            "m" | "mute" => { let _ = player.toggle_mute(); }
            "n" | "next" => { let _ = player.next(); }
            "b" | "prev" => { let _ = player.prev(); }
            "r" | "profile" => {
                if let Ok(p) = player.cycle_profile() {
                    println!("Profile -> {} ({})", p.label_fa(), p.label_en());
                }
            }
            "v" | "aspect" => {
                if let Ok(a) = player.cycle_aspect_ratio() {
                    println!("Aspect -> {}", a.label_en());
                }
            }
            "g" | "eq" => {
                if let Ok(eq) = player.cycle_audio_eq() {
                    println!("EQ -> {} ({})", eq.label_fa(), eq.label_en());
                }
            }
            "h" | "hwdec" => {
                if let Ok(h) = player.cycle_hwdec_mode() {
                    println!("HWDec -> {}", h.label_en());
                }
            }
            "l" | "ab" => {
                if let Ok(msg) = player.cycle_ab_loop() {
                    println!("{msg}");
                }
            }
            "shot" | "screenshot" => match player.take_screenshot(ScreenshotMode::Subtitles) {
                Ok(path) => println!("Saved screenshot -> {}", path.display()),
                Err(e) => eprintln!("Screenshot failed: {e}"),
            },
            "ch+" => {
                if let Ok(Some(ch)) = player.next_chapter() {
                    println!("Chapter {} -> {}", ch.index + 1, ch.title);
                }
            }
            "ch-" => {
                if let Ok(Some(ch)) = player.prev_chapter() {
                    println!("Chapter {} -> {}", ch.index + 1, ch.title);
                }
            }
            "s" | "status" => {
                let _ = player.poll_events();
                let st = &player.snapshot;
                println!(
                    "{} | {} | {} / {} | vol={:.0}% muted={} speed={:.2}x profile={} aspect={} eq={} hwdec={} loop={:?}",
                    st.status.label_fa(),
                    st.title,
                    format_timestamp(st.position_secs),
                    format_timestamp(st.duration_secs),
                    st.volume,
                    st.muted,
                    st.speed,
                    st.profile.as_str(),
                    st.aspect_ratio.label_en(),
                    st.audio_eq.label_en(),
                    st.hwdec_mode.label_en(),
                    st.ab_loop
                );
            }
            "q" | "quit" | "exit" => {
                let _ = player.save_state();
                let _ = player.stop();
                break;
            }
            "" => {}
            other => {
                if let Some(secs) = other.strip_prefix("seek ").and_then(|v| v.parse::<f64>().ok()) {
                    let _ = player.seek_absolute(secs);
                } else if let Some(mins) = other.strip_prefix("sleep ").and_then(|v| v.parse::<u64>().ok()) {
                    player.set_sleep_timer_minutes(mins);
                    println!("Sleep timer set to {mins} min");
                } else {
                    println!("Unknown command: {other}");
                }
            }
        }
    }
}
