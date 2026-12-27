use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::capture::CapturedFrame;
use crate::state::{FlowQuality, Multiplier};

/// Real-time Frame Generation engine (Phase 3):
/// - Buffers previous & current captured frames
/// - Generates real intermediate frames at phase `t = k / multiplier`
///   using motion-adaptive interpolation (keeps static HUD/text crisp!)
/// - Applies live CAS-style unsharp sharpening
/// - Tracks actual measured Output FPS & added latency
pub struct FrameGenEngine {
    prev: Option<CapturedFrame>,
    curr: Option<CapturedFrame>,
    last_base_arrival: Instant,
    base_interval: Duration,
    pending_subframes: VecDeque<CapturedFrame>,
    last_output_present: Instant,
    output_times: VecDeque<Instant>,
    pub output_fps: f32,
    pub added_latency_ms: f32,
    pub last_gen_ms: f32,
}

impl Default for FrameGenEngine {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            prev: None,
            curr: None,
            last_base_arrival: now,
            base_interval: Duration::from_micros(16_666),
            pending_subframes: VecDeque::new(),
            last_output_present: now,
            output_times: VecDeque::with_capacity(180),
            output_fps: 0.0,
            added_latency_ms: 0.0,
            last_gen_ms: 0.0,
        }
    }
}

impl FrameGenEngine {
    pub fn reset(&mut self) {
        self.prev = None;
        self.curr = None;
        self.pending_subframes.clear();
        self.output_times.clear();
        self.output_fps = 0.0;
        self.added_latency_ms = 0.0;
        self.last_gen_ms = 0.0;
    }

    pub fn recommended_max_width(quality: FlowQuality) -> u32 {
        match quality {
            FlowQuality::Performance => 768,
            FlowQuality::Balanced => 1024,
            FlowQuality::Quality => 1280,
        }
    }

    /// Push a newly captured real frame and synthesize `(multiplier - 1)` intermediate frames.
    pub fn push_base_frame(
        &mut self,
        frame: CapturedFrame,
        multiplier: Multiplier,
        sharpening: f32,
    ) {
        let now = Instant::now();
        let measured = now.duration_since(self.last_base_arrival);
        self.last_base_arrival = now;

        if measured.as_millis() >= 2 && measured.as_millis() <= 200 {
            let prev_us = self.base_interval.as_micros() as f32;
            let new_us = measured.as_micros() as f32;
            let ema_us = prev_us * 0.8 + new_us * 0.2;
            self.base_interval = Duration::from_micros(ema_us as u64);
        }

        // Shift curr -> prev
        if let Some(old_curr) = self.curr.take() {
            self.prev = Some(old_curr);
        }
        self.curr = Some(frame);

        // Keep latency tight by clearing any stale unpresented subframes
        self.pending_subframes.clear();

        let factor = multiplier.factor();
        let gen_start = Instant::now();

        if let (Some(prev), Some(curr)) = (&self.prev, &self.curr) {
            if prev.width == curr.width && prev.height == curr.height && prev.rgba.len() == curr.rgba.len() {
                for step in 1..factor {
                    let t = (step as f32) / (factor as f32);
                    let mut interp = synthesize_intermediate_frame(prev, curr, t);
                    if sharpening > 0.02 {
                        apply_fast_sharpen(&mut interp.rgba, interp.width as usize, interp.height as usize, sharpening);
                    }
                    self.pending_subframes.push_back(interp);
                }
            }
        }

        // Always end the interval with the real current frame
        if let Some(curr) = &self.curr {
            let mut real_out = curr.clone();
            if sharpening > 0.02 {
                apply_fast_sharpen(&mut real_out.rgba, real_out.width as usize, real_out.height as usize, sharpening);
            }
            self.pending_subframes.push_back(real_out);
        }

        self.last_gen_ms = gen_start.elapsed().as_secs_f32() * 1000.0;
        // One base frame delay + synthesis time
        self.added_latency_ms = self.base_interval.as_secs_f32() * 1000.0 + self.last_gen_ms;
    }

    /// Returns the next frame due for presentation based on smooth target pacing.
    pub fn poll_next_output(&mut self, multiplier: Multiplier) -> Option<CapturedFrame> {
        if self.pending_subframes.is_empty() {
            return None;
        }

        let factor = multiplier.factor().max(1) as u64;
        let sub_interval = Duration::from_micros(
            (self.base_interval.as_micros() as u64 / factor).clamp(2_000, 33_333),
        );

        let now = Instant::now();
        if now.duration_since(self.last_output_present) < sub_interval && self.pending_subframes.len() > 1 {
            return None;
        }

        let frame = self.pending_subframes.pop_front()?;
        self.last_output_present = now;

        // Track actual presented output FPS over a 1-second rolling window
        self.output_times.push_back(now);
        while let Some(front) = self.output_times.front() {
            if now.duration_since(*front) > Duration::from_secs(1) {
                self.output_times.pop_front();
            } else {
                break;
            }
        }
        self.output_fps = self.output_times.len() as f32;

        Some(frame)
    }

    pub fn next_repaint_delay(&self, multiplier: Multiplier) -> Duration {
        let factor = multiplier.factor().max(1) as u64;
        let target_us = (self.base_interval.as_micros() as u64 / factor).clamp(2_000, 16_000);
        Duration::from_micros(target_us)
    }
}

/// Motion-adaptive temporal interpolation between `prev` and `curr`:
/// - Smoothly blends moving regions at exact phase `t`
/// - Preserves static HUD/UI/text pixels cleanly (reduces ghosting)
fn synthesize_intermediate_frame(
    prev: &CapturedFrame,
    curr: &CapturedFrame,
    t: f32,
) -> CapturedFrame {
    let w = curr.width;
    let h = curr.height;
    let len = curr.rgba.len();
    let mut out = vec![255u8; len];

    // Integer fixed-point blend weights for fast per-pixel loop
    let w_curr_base = (t.clamp(0.0, 1.0) * 256.0) as u32;
    let w_prev_base = 256 - w_curr_base;

    let p = &prev.rgba;
    let c = &curr.rgba;

    let mut i = 0;
    while i + 3 < len {
        let pr = p[i] as u32;
        let pg = p[i + 1] as u32;
        let pb = p[i + 2] as u32;

        let cr = c[i] as u32;
        let cg = c[i + 1] as u32;
        let cb = c[i + 2] as u32;

        // Per-pixel motion magnitude (0..765)
        let diff = pr.abs_diff(cr) + pg.abs_diff(cg) + pb.abs_diff(cb);

        if diff < 12 {
            // Static pixel (HUD, text, still background): keep razor sharp
            out[i] = c[i];
            out[i + 1] = c[i + 1];
            out[i + 2] = c[i + 2];
        } else if diff > 210 {
            // Very fast scene cut / sudden occlusion: bias strongly toward curr to avoid ghosting
            out[i] = ((pr * 48 + cr * 208) >> 8) as u8;
            out[i + 1] = ((pg * 48 + cg * 208) >> 8) as u8;
            out[i + 2] = ((pb * 48 + cb * 208) >> 8) as u8;
        } else {
            // Normal smooth motion: true phase-t interpolation
            out[i] = ((pr * w_prev_base + cr * w_curr_base) >> 8) as u8;
            out[i + 1] = ((pg * w_prev_base + cg * w_curr_base) >> 8) as u8;
            out[i + 2] = ((pb * w_prev_base + cb * w_curr_base) >> 8) as u8;
        }
        out[i + 3] = 255;
        i += 4;
    }

    CapturedFrame {
        seq: curr.seq,
        width: w,
        height: h,
        rgba: out,
    }
}

/// Lightweight fast CAS-style sharpening pass (horizontal + vertical neighbor contrast).
fn apply_fast_sharpen(rgba: &mut [u8], w: usize, h: usize, strength: f32) {
    if w < 3 || h < 3 {
        return;
    }
    let k = (strength.clamp(0.0, 1.0) * 0.45 * 256.0) as i32;
    if k <= 4 {
        return;
    }

    // Read-only snapshot of rows using minimal memory
    let stride = w * 4;
    let src = rgba.to_vec();

    for y in 1..(h - 1) {
        let row = y * stride;
        for x in 1..(w - 1) {
            let idx = row + x * 4;
            for ch in 0..3 {
                let center = src[idx + ch] as i32;
                let n = src[idx - stride + ch] as i32;
                let s = src[idx + stride + ch] as i32;
                let l = src[idx - 4 + ch] as i32;
                let r = src[idx + 4 + ch] as i32;
                let avg = (n + s + l + r) >> 2;
                let sharp = center + (((center - avg) * k) >> 8);
                rgba[idx + ch] = sharp.clamp(0, 255) as u8;
            }
        }
    }
}
