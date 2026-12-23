#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod canvas;
mod platform;
mod text;
mod theme;

use app::ViduApp;
use std::env;
use std::rc::Rc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

struct Runner {
    app: Option<ViduApp>,
    initial_files: Vec<String>,
    force_mock: bool,
}

impl ApplicationHandler for Runner {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.app.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Vidu — پخش‌کننده سبک همه‌فرمت")
            .with_inner_size(LogicalSize::new(1120.0, 680.0))
            .with_min_inner_size(LogicalSize::new(620.0, 400.0));
        let window = Rc::new(
            event_loop
                .create_window(attrs)
                .expect("failed to create main Vidu window"),
        );
        self.app = Some(ViduApp::new(window, self.initial_files.clone(), self.force_mock));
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
        app.tick();
        app.window.request_redraw();
        // Low idle CPU/RAM wake interval when paused/idle; smooth 30Hz HUD updates when playing.
        let interval = if app.player.snapshot.status == vidu_core::PlaybackStatus::Playing {
            Duration::from_millis(33)
        } else {
            Duration::from_millis(120)
        };
        event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + interval));
    }
}

fn main() {
    let mut force_mock = false;
    let mut files = Vec::new();
    for arg in env::args().skip(1) {
        if arg == "--mock" {
            force_mock = true;
        } else if arg == "--help" || arg == "-h" {
            println!("Usage: vidu-desktop [--mock] [media-files-or-urls...]");
            return;
        } else {
            files.push(arg);
        }
    }

    let event_loop = EventLoop::new().expect("failed to create event loop");
    let mut runner = Runner {
        app: None,
        initial_files: files,
        force_mock,
    };
    event_loop.run_app(&mut runner).expect("event loop failed");
}
