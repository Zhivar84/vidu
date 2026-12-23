use std::env;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::thread;
use std::time::Duration;
use vidu_core::{
    format_timestamp, all_media_extensions, MemoryProfile, PlaybackStatus, ViduConfig, ViduPlayer,
};

struct CliArgs {
    profile: Option<MemoryProfile>,
    audio_only: bool,
    force_mock: bool,
    volume: Option<f64>,
    speed: Option<f64>,
    start_secs: Option<f64>,
    subtitles: Vec<String>,
    mpv_path: Option<PathBuf>,
    show_info: bool,
    interactive: bool,
    files: Vec<String>,
}

fn parse_args() -> Result<CliArgs, String> {
    let mut args = CliArgs {
        profile: None,
        audio_only: false,
        force_mock: false,
        volume: None,
        speed: None,
        start_secs: None,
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
            "--mock" => args.force_mock = true,
            "-i" | "--interactive" => args.interactive = true,
            "--profile" => {
                let val = it.next().ok_or("missing value for --profile")?;
                args.profile = Some(
                    MemoryProfile::parse(&val)
                        .ok_or_else(|| format!("unknown profile '{val}' (use low-ram, balanced, high-quality)"))?,
                );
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
  --profile <low-ram|balanced|high-quality>   پروفایل حافظه و کیفیت (پیش‌فرض: balanced)
  --audio-only, --no-video                    غیرفعال‌کردن کامل خروجی ویدیو (حداقل رم)
  --volume <0..150>                           میزان صدا
  --speed <0.25..4.0>                         سرعت پخش
  --start <seconds>                           شروع از ثانیه مشخص
  --sub <file>                                افزودن زیرنویس خارجی (SRT/ASS/VTT/...)
  --mpv-lib <path>                            مسیر دلخواه فایل libmpv-2.dll / libmpv.so.2
  --mock                                      اجرا با بک‌اند شبیه‌سازی‌شده (برای تست)
  -i, --interactive                           کنترل تعاملی با دستورات خط فرمان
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

    let mut player = ViduPlayer::new(config, args.force_mock);
    println!("Vidu CLI — {}", player.diagnostic());
    println!(
        "Profile: {} (cache budget ~{} MiB, audio-only={})",
        player.snapshot.profile.label_en(),
        player.snapshot.profile.cache_budget_mib(),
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

    // Simple status loop until playback ends or stops.
    loop {
        let _ = player.poll_events();
        let s = &player.snapshot;
        print!(
            "\r[{}] {} | {} / {} | Vol {:.0}% | {:.2}x   ",
            s.status.label_fa(),
            s.title,
            format_timestamp(s.position_secs),
            format_timestamp(s.duration_secs),
            s.volume,
            s.speed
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
    println!("Commands: p (play/pause), + / - (seek 10s), m (mute), n (next), b (prev), r (profile), s (status), q (quit)");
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
            "p" | "pause" | "play" => {
                let _ = player.toggle_pause();
            }
            "+" | "fwd" => {
                let _ = player.seek_relative(10.0);
            }
            "-" | "back" => {
                let _ = player.seek_relative(-10.0);
            }
            "m" | "mute" => {
                let _ = player.toggle_mute();
            }
            "n" | "next" => {
                let _ = player.next();
            }
            "b" | "prev" => {
                let _ = player.prev();
            }
            "r" | "profile" => {
                if let Ok(p) = player.cycle_profile() {
                    println!("Profile -> {} ({})", p.label_fa(), p.label_en());
                }
            }
            "s" | "status" => {
                let _ = player.poll_events();
                let st = &player.snapshot;
                println!(
                    "{} | {} | {} / {} | vol={:.0}% muted={} speed={:.2}x profile={}",
                    st.status.label_fa(),
                    st.title,
                    format_timestamp(st.position_secs),
                    format_timestamp(st.duration_secs),
                    st.volume,
                    st.muted,
                    st.speed,
                    st.profile.as_str()
                );
            }
            "q" | "quit" | "exit" => {
                let _ = player.stop();
                break;
            }
            "" => {}
            other => {
                if let Some(secs) = other.strip_prefix("seek ").and_then(|v| v.parse::<f64>().ok()) {
                    let _ = player.seek_absolute(secs);
                } else {
                    println!("Unknown command: {other}");
                }
            }
        }
    }
}
