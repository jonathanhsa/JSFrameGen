#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod capture;
mod framegen;
mod state;
mod ui;
mod win32;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions, ViewportBuilder, ViewportCommand};

use capture::CaptureManager;
use framegen::FrameGenEngine;
use state::JsFrameGenState;
use win32::HotkeyEvent;

struct JsFrameGenApp {
    state: JsFrameGenState,
    hotkey_rx: Receiver<HotkeyEvent>,
    capture: CaptureManager,
    fg_engine: FrameGenEngine,
    want_preview: Arc<AtomicBool>,
    want_fg: Arc<AtomicBool>,
    preview_texture: Option<TextureHandle>,
    output_texture: Option<TextureHandle>,
    last_preview_seq: u64,
    last_fg_input_seq: u64,
    last_overlay_open: Option<bool>,
    last_protect_sweep: Instant,
}

impl JsFrameGenApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        ui::apply_theme(&cc.egui_ctx);
        let hotkey_rx = win32::spawn_win_j_hotkey(cc.egui_ctx.clone());

        Self {
            state: JsFrameGenState::default(),
            hotkey_rx,
            capture: CaptureManager::default(),
            fg_engine: FrameGenEngine::default(),
            want_preview: Arc::new(AtomicBool::new(true)),
            want_fg: Arc::new(AtomicBool::new(false)),
            preview_texture: None,
            output_texture: None,
            last_preview_seq: 0,
            last_fg_input_seq: 0,
            last_overlay_open: None,
            last_protect_sweep: Instant::now() - Duration::from_secs(5),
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
        if let Some(hwnd) = win32::hwnd_from_frame(frame) {
            if !self.state.win32_initialized {
                win32::apply_toolwindow_style(hwnd);
                self.state.capture_excluded = win32::apply_exclude_from_capture(hwnd);
                self.state.win32_initialized = true;
            }
        }

        let overlay_changed = self.last_overlay_open != Some(self.state.overlay_open);
        if overlay_changed {
            self.last_overlay_open = Some(self.state.overlay_open);
            ctx.send_viewport_cmd(ViewportCommand::Visible(self.state.overlay_open));
            if self.state.overlay_open {
                ctx.send_viewport_cmd(ViewportCommand::Focus);
            }
        }

        // Sweep ALL JSFrameGen viewports (Sidebar, Top Pill, HUD, Output) so none leak into capture
        if overlay_changed || self.last_protect_sweep.elapsed() > Duration::from_millis(800) {
            win32::protect_all_jsframegen_windows();
            self.last_protect_sweep = Instant::now();
        }
    }

    fn sync_capture_and_framegen(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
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
                self.fg_engine.reset();
                self.output_texture = None;
                self.state.capturing = false;
                self.state.capture_fps = 0.0;
                self.state.capture_ms = 0.0;
                self.state.output_fps = 0.0;
                self.state.added_latency_ms = 0.0;
            } else if let Some(target) = self
                .state
                .capture_targets
                .get(self.state.selected_target_idx)
            {
                self.fg_engine.reset();
                self.last_fg_input_seq = 0;
                self.want_preview.store(
                    self.state.overlay_open && self.state.show_capture_preview,
                    Ordering::Relaxed,
                );
                self.want_fg.store(self.state.fg_enabled, Ordering::Relaxed);
                self.capture.start(
                    target.source.clone(),
                    self.want_preview.clone(),
                    self.want_fg.clone(),
                );
                self.state.capturing = true;
            }
        }

        let fg_max_w = FrameGenEngine::recommended_max_width(self.state.flow_quality);
        self.capture.fg_max_width.store(fg_max_w, Ordering::Relaxed);

        self.want_preview.store(
            self.state.overlay_open && self.state.show_capture_preview && self.capture.is_running(),
            Ordering::Relaxed,
        );
        self.want_fg
            .store(self.state.fg_enabled && self.capture.is_running(), Ordering::Relaxed);

        if !self.state.fg_enabled && self.fg_engine.output_fps > 0.0 {
            self.fg_engine.reset();
            self.output_texture = None;
        }

        // Pull latest telemetry, preview thumbnail, and FrameGen input frame
        let mut new_fg_frame = None;
        if let Ok(mut guard) = self.capture.shared.lock() {
            self.state.capture_fps = guard.capture_fps;
            self.state.capture_ms = guard.capture_ms;
            self.state.capture_width = guard.source_width;
            self.state.capture_height = guard.source_height;
            self.state.capture_error = guard.last_error.clone();

            if let Some(captured) = guard.latest_preview.take() {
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

            if self.state.fg_enabled {
                if let Some(fg_in) = guard.latest_fg_frame.take() {
                    if fg_in.seq != self.last_fg_input_seq {
                        self.last_fg_input_seq = fg_in.seq;
                        new_fg_frame = Some(fg_in);
                    }
                }
            }
        }

        // Push new real frame into FrameGen engine & synthesize (multiplier - 1) intermediate frames
        if let Some(frame_in) = new_fg_frame {
            self.fg_engine
                .push_base_frame(frame_in, self.state.multiplier, self.state.sharpening);
        }

        // Present next paced output frame (either interpolated or real)
        if self.state.fg_running() {
            if let Some(out_frame) = self.fg_engine.poll_next_output(self.state.multiplier) {
                let img = ColorImage::from_rgba_unmultiplied(
                    [out_frame.width as usize, out_frame.height as usize],
                    &out_frame.rgba,
                );
                if let Some(tex) = self.output_texture.as_mut() {
                    tex.set(img, TextureOptions::LINEAR);
                } else {
                    self.output_texture = Some(ctx.load_texture(
                        "jsframegen_output_tex",
                        img,
                        TextureOptions::LINEAR,
                    ));
                }
            }
            self.state.output_fps = self.fg_engine.output_fps;
            self.state.added_latency_ms = self.fg_engine.added_latency_ms;
            self.state.fg_gen_ms = self.fg_engine.last_gen_ms;
        } else {
            self.state.output_fps = 0.0;
            self.state.added_latency_ms = 0.0;
            self.state.fg_gen_ms = 0.0;
        }
    }
}

impl eframe::App for JsFrameGenApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [11.0 / 255.0, 14.0 / 255.0, 17.0 / 255.0, 1.0]
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.process_hotkeys();
        self.state.tick_telemetry();
        self.sync_win32(&ctx, frame);
        self.sync_capture_and_framegen(&ctx, frame);

        if self.state.should_exit {
            self.capture.stop();
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }

        if self.state.overlay_open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.state.overlay_open = false;
        }

        let (mon_w, mon_h) = win32::primary_monitor_size();
        let output_rect = self
            .capture
            .active_source
            .as_ref()
            .and_then(win32::get_capture_rect);

        ui::render_multi_window_overlay(
            ui,
            &mut self.state,
            self.preview_texture.as_ref(),
            self.output_texture.as_ref(),
            output_rect,
            (mon_w, mon_h),
        );

        let delay = if self.state.fg_running() {
            self.fg_engine.next_repaint_delay(self.state.multiplier)
        } else if self.state.overlay_open {
            Duration::from_millis(16)
        } else if self.state.show_hud {
            Duration::from_millis(100)
        } else {
            Duration::from_millis(250)
        };
        ctx.request_repaint_after(delay);
    }
}

fn main() -> eframe::Result<()> {
    let (_mon_w, mon_h) = win32::primary_monitor_size();
    let inset = if mon_h <= 760.0 { 16.0 } else { 24.0 };
    let sidebar_h = (mon_h - inset * 2.0).clamp(520.0, 740.0);

    let viewport = ViewportBuilder::default()
        .with_title("JSFrameGen Overlay")
        .with_inner_size([ui::SIDEBAR_WIDTH, sidebar_h])
        .with_position([inset, inset])
        .with_decorations(false)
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
