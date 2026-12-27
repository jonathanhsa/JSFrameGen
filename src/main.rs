#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod state;
mod ui;
mod win32;

use std::sync::mpsc::Receiver;
use std::time::Duration;

use eframe::egui::{self, ViewportBuilder, ViewportCommand};

use state::JsFrameGenState;
use win32::HotkeyEvent;

struct JsFrameGenApp {
    state: JsFrameGenState,
    hotkey_rx: Receiver<HotkeyEvent>,
}

impl JsFrameGenApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        ui::apply_theme(&cc.egui_ctx);
        let hotkey_rx = win32::spawn_win_j_hotkey(cc.egui_ctx.clone());

        Self {
            state: JsFrameGenState::default(),
            hotkey_rx,
        }
    }

    fn process_hotkeys(&mut self) {
        while let Ok(event) = self.hotkey_rx.try_recv() {
            match event {
                HotkeyEvent::ToggleOverlay => {
                    self.state.overlay_open = !self.state.overlay_open;
                }
                HotkeyEvent::Status { active, message } => {
                    self.state.hotkey_active = active;
                    self.state.hotkey_status = message;
                }
            }
        }
    }

    fn sync_win32(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let Some(hwnd) = win32::hwnd_from_frame(frame) else {
            return;
        };

        if !self.state.win32_initialized {
            win32::apply_toolwindow_style(hwnd);
            self.state.capture_excluded = win32::apply_exclude_from_capture(hwnd);
            self.state.win32_initialized = true;
        }

        let want_passthrough = !self.state.overlay_open;
        if self.state.last_applied_passthrough != Some(want_passthrough) {
            win32::set_click_through(hwnd, want_passthrough);
            ctx.send_viewport_cmd(ViewportCommand::MousePassthrough(want_passthrough));
            self.state.last_applied_passthrough = Some(want_passthrough);
        }
    }
}

impl eframe::App for JsFrameGenApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.process_hotkeys();
        self.state.tick_telemetry();
        self.sync_win32(&ctx, frame);

        if self.state.should_exit {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }

        // Allow quick Escape close when overlay is open (doesn't steal Esc when click-through)
        if self.state.overlay_open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.state.overlay_open = false;
        }

        ui::render_overlay(ui, &mut self.state);

        // Keep HUD FPS/graph ticking smoothly without pegging the CPU
        let interval_ms = if self.state.overlay_open {
            16
        } else if self.state.show_hud {
            100
        } else {
            250
        };
        ctx.request_repaint_after(Duration::from_millis(interval_ms));
    }
}

fn main() -> eframe::Result<()> {
    let (w, h) = win32::primary_monitor_size();

    let viewport = ViewportBuilder::default()
        .with_title("JSFrameGen Overlay")
        .with_inner_size([w, h])
        .with_position([0.0, 0.0])
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top()
        .with_taskbar(false)
        .with_resizable(false);

    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "JSFrameGen",
        native_options,
        Box::new(|cc| Ok(Box::new(JsFrameGenApp::new(cc)))),
    )
}
