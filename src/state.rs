use std::collections::VecDeque;
use std::time::Instant;

use crate::win32::CaptureTarget;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Multiplier {
    X2,
    X3,
    X4,
}

impl Multiplier {
    pub const ALL: [Multiplier; 3] = [Multiplier::X2, Multiplier::X3, Multiplier::X4];

    pub fn label(self) -> &'static str {
        match self {
            Multiplier::X2 => "2×",
            Multiplier::X3 => "3×",
            Multiplier::X4 => "4×",
        }
    }

    pub fn factor(self) -> u32 {
        match self {
            Multiplier::X2 => 2,
            Multiplier::X3 => 3,
            Multiplier::X4 => 4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowQuality {
    Performance,
    Balanced,
    Quality,
}

impl FlowQuality {
    pub const ALL: [FlowQuality; 3] = [
        FlowQuality::Performance,
        FlowQuality::Balanced,
        FlowQuality::Quality,
    ];

    pub fn label(self) -> &'static str {
        match self {
            FlowQuality::Performance => "Performa",
            FlowQuality::Balanced => "Seimbang",
            FlowQuality::Quality => "Kualitas",
        }
    }

    pub fn desc(self) -> &'static str {
        match self {
            FlowQuality::Performance => "Ringan, cocok untuk GPU kelas menengah",
            FlowQuality::Balanced => "Keseimbangan latensi & ketajaman gerak",
            FlowQuality::Quality => "Optical flow rapat, minim artefak HUD",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HudPosition {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl HudPosition {
    pub const ALL: [HudPosition; 4] = [
        HudPosition::TopLeft,
        HudPosition::TopRight,
        HudPosition::BottomLeft,
        HudPosition::BottomRight,
    ];

    pub fn label(self) -> &'static str {
        match self {
            HudPosition::TopLeft => "↖ Kiri Atas",
            HudPosition::TopRight => "↗ Kanan Atas",
            HudPosition::BottomLeft => "↙ Kiri Bawah",
            HudPosition::BottomRight => "↘ Kanan Bawah",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarTab {
    FrameGen,
    Hud,
    System,
}

pub struct JsFrameGenState {
    pub overlay_open: bool,
    pub fg_enabled: bool,
    pub multiplier: Multiplier,
    pub flow_quality: FlowQuality,
    pub sharpening: f32,
    pub low_latency_pacing: bool,
    pub target_fps_cap: u32,

    pub show_hud: bool,
    pub hud_show_graph: bool,
    pub hud_show_estimated_fps: bool,
    pub hud_position: HudPosition,

    pub active_tab: SidebarTab,

    // Phase 2: Screen Capture state
    pub capture_targets: Vec<CaptureTarget>,
    pub selected_target_idx: usize,
    pub capturing: bool,
    pub show_capture_preview: bool,
    pub capture_fps: f32,
    pub capture_ms: f32,
    pub capture_width: u32,
    pub capture_height: u32,
    pub capture_error: Option<String>,
    pub refresh_targets_requested: bool,
    pub toggle_capture_requested: bool,

    // Phase 3: Real FrameGen telemetry
    pub show_output_overlay: bool,
    pub output_fps: f32,
    pub added_latency_ms: f32,
    pub fg_gen_ms: f32,

    // System / Win32 status
    pub win32_initialized: bool,
    pub capture_excluded: bool,
    pub hotkey_active: bool,
    pub hotkey_status: String,
    pub should_exit: bool,

    // Real-time frame telemetry (overlay UI loop)
    last_frame: Instant,
    pub frame_times_ms: VecDeque<f32>,
    pub current_fps: f32,
    pub current_frame_ms: f32,
}

impl Default for JsFrameGenState {
    fn default() -> Self {
        let mut frame_times_ms = VecDeque::with_capacity(64);
        for _ in 0..60 {
            frame_times_ms.push_back(16.6);
        }

        Self {
            overlay_open: true,
            fg_enabled: false,
            multiplier: Multiplier::X2,
            flow_quality: FlowQuality::Balanced,
            sharpening: 0.35,
            low_latency_pacing: true,
            target_fps_cap: 0,

            show_hud: true,
            hud_show_graph: true,
            hud_show_estimated_fps: true,
            hud_position: HudPosition::TopRight,

            active_tab: SidebarTab::FrameGen,

            capture_targets: Vec::new(),
            selected_target_idx: 0,
            capturing: false,
            show_capture_preview: true,
            capture_fps: 0.0,
            capture_ms: 0.0,
            capture_width: 0,
            capture_height: 0,
            capture_error: None,
            refresh_targets_requested: true,
            toggle_capture_requested: false,

            show_output_overlay: false,
            output_fps: 0.0,
            added_latency_ms: 0.0,
            fg_gen_ms: 0.0,

            win32_initialized: false,
            capture_excluded: false,
            hotkey_active: false,
            hotkey_status: "Menginisialisasi Win+J...".to_owned(),
            should_exit: false,

            last_frame: Instant::now(),
            frame_times_ms,
            current_fps: 60.0,
            current_frame_ms: 16.6,
        }
    }
}

impl JsFrameGenState {
    pub fn tick_telemetry(&mut self) {
        let now = Instant::now();
        let dt_ms = (now - self.last_frame).as_secs_f32() * 1000.0;
        self.last_frame = now;

        let clamped = dt_ms.clamp(0.1, 250.0);
        if self.frame_times_ms.len() >= 60 {
            self.frame_times_ms.pop_front();
        }
        self.frame_times_ms.push_back(clamped);

        let sum: f32 = self.frame_times_ms.iter().sum();
        let avg_ms = sum / (self.frame_times_ms.len().max(1) as f32);
        // Light EMA smoothing for readable counter
        self.current_frame_ms = self.current_frame_ms * 0.85 + clamped * 0.15;
        let target_fps = (1000.0 / avg_ms).min(999.0);
        self.current_fps = self.current_fps * 0.8 + target_fps * 0.2;
    }

    pub fn fg_running(&self) -> bool {
        self.capturing && self.fg_enabled
    }

    pub fn display_fps(&self) -> f32 {
        if self.fg_running() && self.output_fps > 1.0 {
            self.output_fps
        } else if self.capturing && self.capture_fps > 0.5 {
            self.capture_fps
        } else {
            self.current_fps
        }
    }

    pub fn base_fps(&self) -> f32 {
        if self.capturing && self.capture_fps > 0.5 {
            self.capture_fps
        } else {
            self.current_fps
        }
    }

    pub fn estimated_output_fps(&self) -> f32 {
        let base = if self.target_fps_cap > 0 {
            self.target_fps_cap as f32
        } else {
            self.display_fps()
        };
        if self.fg_enabled {
            base * (self.multiplier.factor() as f32)
        } else {
            base
        }
    }
}
