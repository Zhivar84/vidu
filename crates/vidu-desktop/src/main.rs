#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod canvas;
#[cfg(any(windows, test))]
mod defaults;
mod platform;
mod text;
mod theme;

use app::ViduApp;
use std::env;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};
use vidu_core::EngineKind;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

struct Runner {
    app: Option<ViduApp>,
    initial_files: Vec<String>,
    engine: EngineKind,
    ffmpeg_dir: Option<PathBuf>,
}

impl ApplicationHandler for Runner {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.app.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Vidu")
            .with_window_icon(winit::window::Icon::from_rgba(include_bytes!("../../../assets/icons/window.rgba").to_vec(),76,76).ok())
            .with_inner_size(LogicalSize::new(1120.0, 680.0))
            .with_min_inner_size(LogicalSize::new(560.0, 360.0));
        let window = Rc::new(
            event_loop
                .create_window(attrs)
                .expect("failed to create main Vidu window"),
        );
        self.app = Some(ViduApp::new(
            window,
            self.initial_files.clone(),
            self.engine,
            self.ffmpeg_dir.clone(),
        ));
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(app) = self.app.as_mut() else {
            return;
        };
        let needs_redraw = app.handle_window_event(event);
        if app.wants_exit {
            event_loop.exit();
            return;
        }
        if needs_redraw {
            app.window.request_redraw();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(app) = self.app.as_mut() else {
            return;
        };
        let dirty = app.tick();
        if dirty {
            app.window.request_redraw();
        }
        let interval = if app.is_animating_osc() {
            Duration::from_millis(16)
        } else if app.is_playing() {
            Duration::from_millis(45)
        } else if app.has_active_toast() || app.is_updater_active() {
            Duration::from_millis(120)
        } else {
            // Event-driven low-CPU wait while paused or idle.
            Duration::from_millis(250)
        };
        event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + interval));
    }
}

fn main() {
    let raw_args: Vec<String> = env::args().skip(1).collect();
    // Pure-Rust portable update helper mode (runs silently with zero console/PowerShell popup).
    if raw_args.first().map(String::as_str) == Some("--apply-portable-update") {
        let code = vidu_updater::run_portable_helper_from_args(&raw_args);
        std::process::exit(code);
    }

    let mut engine = EngineKind::Default;
    let mut ffmpeg_dir: Option<PathBuf> = None;
    let mut files = Vec::new();
    let mut it = raw_args.into_iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--mock" => engine = EngineKind::Mock,
            "--engine" => {
                if let Some(val) = it.next() {
                    engine = match val.to_ascii_lowercase().as_str() {
                        "native" => EngineKind::Native,
                        "mpv" => EngineKind::Mpv,
                        "mock" => EngineKind::Mock,
                        _ => EngineKind::Default,
                    };
                }
            }
            "--ffmpeg-dir" => {
                if let Some(val) = it.next() {
                    ffmpeg_dir = Some(PathBuf::from(val));
                }
            }
            "--version" | "-V" => {
                let key_ok = !vidu_updater::verification::EMBEDDED_PUBLIC_KEY_B64
                    .trim()
                    .is_empty();
                println!(
                    "Vidu {} (updater-key={})",
                    env!("CARGO_PKG_VERSION"),
                    if key_ok { "configured" } else { "unconfigured" }
                );
                return;
            }
            "--help" | "-h" => {
                println!("Usage: vidu-desktop [--engine native|mpv|mock] [--ffmpeg-dir PATH] [--mock] [media...]");
                return;
            }
            other => files.push(other.to_string()),
        }
    }

    let event_loop = EventLoop::new().expect("failed to create event loop");
    let mut runner = Runner {
        app: None,
        initial_files: files,
        engine,
        ffmpeg_dir,
    };
    event_loop.run_app(&mut runner).expect("event loop failed");
}
