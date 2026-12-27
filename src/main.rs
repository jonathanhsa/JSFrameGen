#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod capture;
mod state;
mod ui;
mod win32;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::time::Duration;

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions, ViewportBuilder, ViewportCommand};

use capture::CaptureManager;
use state::JsFrameGenState;
use win32::HotkeyEvent;

struct JsFrameGenApp {
    state: JsFrameGenState,
    hotkey_rx: Receiver<HotkeyEvent>,
    capture: CaptureManager,
    want_preview: Arc<AtomicBool>,
    preview_texture: Option<TextureHandle>,
    last_preview_seq: u64,
}

impl JsFrameGenApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        ui::apply_theme(&cc.egui_ctx);
        let hotkey_rx = win32::spawn_win_j_hotkey(cc.egui_ctx.clone());

        Self {
            state: JsFrameGenState::default(),
            hotkey_rx,
            capture: CaptureManager::default(),
            want_preview: Arc::new(AtomicBool::new(true)),
            preview_texture: None,
            last_preview_seq: 0,
        }
    }

    fn sync_capture(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let self_hwnd = win32::hwnd_from_frame(frame);

        if self.state.refresh_targets_requested {
            self.state.refresh_targets_requested = false;
            let prev_source = self
                .state
                .capture_targets
                .get(self.state.selected_target_idx)
                .map(|t| t.source.clone());

            self.state.capture_targets = win32::list_capturable_windows(self_hwnd);

            if let Some(prev) = prev_source {
                if let Some(idx) = self
                    .state
                    .capture_targets
                    .iter()
                    .position(|t| t.source == prev)
                {
                    self.state.selected_target_idx = idx;
                } else {
                    self.state.selected_target_idx = 0;
                }
            } else {
                self.state.selected_target_idx = 0;
            }
        }

        if self.state.toggle_capture_requested {
            self.state.toggle_capture_requested = false;
            if self.capture.is_running() {
                self.capture.stop();
                self.state.capturing = false;
                self.state.capture_fps = 0.0;
                self.state.capture_ms = 0.0;
            } else if let Some(target) = self.state.capture_targets.get(self.state.selected_target_idx)
            {
                self.want_preview
                    .store(self.state.overlay_open && self.state.show_capture_preview, Ordering::Relaxed);
                self.capture
                    .start(target.source.clone(), self.want_preview.clone());
                self.state.capturing = true;
            }
        }

        // Only ask capture worker to build RGBA preview when overlay & preview are visible
        self.want_preview.store(
            self.state.overlay_open && self.state.show_capture_preview && self.capture.is_running(),
            Ordering::Relaxed,
        );

        // Pull latest telemetry & thumbnail from worker
        if let Ok(mut guard) = self.capture.shared.lock() {
            self.state.capture_fps = guard.capture_fps;
            self.state.capture_ms = guard.capture_ms;
            self.state.capture_width = guard.source_width;
            self.state.capture_height = guard.source_height;
            self.state.capture_error = guard.last_error.clone();

            if let Some(captured) = guard.latest_frame.take() {
                if captured.seq != self.last_preview_seq {
                    self.last_preview_seq = captured.seq;
                    let img = ColorImage::from_rgba_unmultiplied(
                        [captured.width as usize, captured.height as usize],
                        &captured.rgba,
                    );
                    if let Some(tex) = self.preview_texture.as_mut() {
                        tex.set(img, TextureOptions::LINEAR);
                    } else {
                        self.preview_texture = Some(ctx.load_texture(
                            "jsframegen_capture_preview",
                            img,
                            TextureOptions::LINEAR,
                        ));
                    }
                }
            }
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
        self.sync_capture(&ctx, frame);

        if self.state.should_exit {
            self.capture.stop();
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }

        // Allow quick Escape close when overlay is open (doesn't steal Esc when click-through)
        if self.state.overlay_open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.state.overlay_open = false;
        }

        ui::render_overlay(ui, &mut self.state, self.preview_texture.as_ref());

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

    let mut wgpu_options = eframe::egui_wgpu::WgpuConfiguration::default();
    wgpu_options.present_above_child_windows = true;
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(ref mut create_new) = wgpu_options.wgpu_setup {
        create_new.instance_descriptor.backends = eframe::egui_wgpu::wgpu::Backends::DX12;
    }

    let native_options = eframe::NativeOptions {
        viewport,
        wgpu_options,
        ..Default::default()
    };

    eframe::run_native(
        "JSFrameGen",
        native_options,
        Box::new(|cc| Ok(Box::new(JsFrameGenApp::new(cc)))),
    )
}
