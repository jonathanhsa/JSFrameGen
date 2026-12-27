use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Rect};
use eframe::egui_glow;
use eframe::glow::{self, HasContext};

use crate::capture::CapturedFrame;
use crate::state::{FlowQuality, Multiplier};

const VERT_SRC: &str = r#"#version 330 core
out vec2 v_uv;
void main() {
    // Fullscreen triangle covering [-1, 1] with no vertex buffer required
    vec2 pos = vec2((gl_VertexID == 1) ? 3.0 : -1.0, (gl_VertexID == 2) ? 3.0 : -1.0);
    // Flip Y because top-down DIB textures start at top-left
    v_uv = vec2(pos.x * 0.5 + 0.5, 0.5 - pos.y * 0.5);
    gl_Position = vec4(pos, 0.0, 1.0);
}
"#;

const FRAG_SRC: &str = r#"#version 330 core
in vec2 v_uv;
out vec4 frag_color;

uniform sampler2D u_prev;
uniform sampler2D u_curr;
uniform float u_phase;      // 0..1 interpolation phase (1.0 = exact real frame)
uniform vec2 u_texel;       // 1.0 / resolution
uniform float u_sharpness;  // 0..1 CAS sharpening strength
uniform int u_quality;      // 0 = Performa, 1 = Seimbang, 2 = Kualitas

float luma(vec3 c) {
    return dot(c, vec3(0.299, 0.587, 0.114));
}

float sad(vec2 uv_a, vec2 uv_b) {
    vec3 ca = texture(u_prev, uv_a).rgb;
    vec3 cb = texture(u_curr, uv_b).rgb;
    return abs(ca.r - cb.r) + abs(ca.g - cb.g) + abs(ca.b - cb.b);
}

vec3 sample_interp(vec2 uv) {
    vec3 p0 = texture(u_prev, uv).rgb;
    vec3 c0 = texture(u_curr, uv).rgb;

    // Fast path for real base frames
    if (u_phase >= 0.995) {
        return c0;
    }

    // Static HUD / UI / text lock: avoid ghosting & preserve razor-sharp edges
    float base_diff = abs(p0.r - c0.r) + abs(p0.g - c0.g) + abs(p0.b - c0.b);
    if (base_diff < 0.035) {
        return c0;
    }

    // GPU neighborhood motion vector search (lightweight optical flow)
    float radius = (u_quality == 0) ? 3.0 : ((u_quality == 1) ? 5.0 : 8.0);
    vec2 best_mv = vec2(0.0);
    float best_err = base_diff;

    if (u_quality >= 0) {
        // Cardinal + diagonal coarse probes
        const vec2 dirs[8] = vec2[8](
            vec2( 1.0,  0.0), vec2(-1.0,  0.0), vec2( 0.0,  1.0), vec2( 0.0, -1.0),
            vec2( 0.7,  0.7), vec2(-0.7,  0.7), vec2( 0.7, -0.7), vec2(-0.7, -0.7)
        );
        int count = (u_quality == 0) ? 4 : 8;
        for (int i = 0; i < count; i++) {
            vec2 mv = dirs[i] * radius * u_texel;
            float err = sad(uv - mv, uv + mv);
            if (err < best_err) {
                best_err = err;
                best_mv = mv;
            }
        }
        // Fine refinement for Kualitas mode
        if (u_quality == 2) {
            float half_r = radius * 0.45;
            for (int i = 0; i < 8; i++) {
                vec2 mv = best_mv + dirs[i] * half_r * u_texel;
                float err = sad(uv - mv, uv + mv);
                if (err < best_err) {
                    best_err = err;
                    best_mv = mv;
                }
            }
        }
    }

    // Bidirectional motion-compensated sampling at phase `u_phase`
    vec2 uv_prev = clamp(uv - best_mv * u_phase, vec2(0.0), vec2(1.0));
    vec2 uv_curr = clamp(uv + best_mv * (1.0 - u_phase), vec2(0.0), vec2(1.0));
    vec3 wp = texture(u_prev, uv_prev).rgb;
    vec3 wc = texture(u_curr, uv_curr).rgb;

    // If sudden scene cut / occlusion occurs, bias smoothly to curr to kill double-image
    float occlusion = clamp((best_err - 0.35) * 2.5, 0.0, 1.0);
    float w_curr = mix(u_phase, 1.0, occlusion);
    return mix(wp, wc, w_curr);
}

void main() {
    vec3 col = sample_interp(v_uv);

    // Lightweight GPU CAS-style sharpening
    if (u_sharpness > 0.02) {
        vec3 n = texture(u_curr, clamp(v_uv + vec2(0.0, -u_texel.y), vec2(0.0), vec2(1.0))).rgb;
        vec3 s = texture(u_curr, clamp(v_uv + vec2(0.0,  u_texel.y), vec2(0.0), vec2(1.0))).rgb;
        vec3 l = texture(u_curr, clamp(v_uv + vec2(-u_texel.x, 0.0), vec2(0.0), vec2(1.0))).rgb;
        vec3 r = texture(u_curr, clamp(v_uv + vec2( u_texel.x, 0.0), vec2(0.0), vec2(1.0))).rgb;

        vec3 mn = min(col, min(min(n, s), min(l, r)));
        vec3 mx = max(col, max(max(n, s), max(l, r)));
        vec3 avg = (n + s + l + r) * 0.25;

        // Contrast-adaptive weight prevents ringing on sharp text edges
        float contrast = clamp(1.0 - (luma(mx) - luma(mn)), 0.0, 1.0);
        float k = u_sharpness * 0.65 * contrast;
        col = clamp(col + (col - avg) * k, vec3(0.0), vec3(1.0));
    }

    frag_color = vec4(col, 1.0);
}
"#;

struct GlPipeline {
    program: glow::Program,
    vao: glow::VertexArray,
    tex_prev: glow::Texture,
    tex_curr: glow::Texture,
    width: u32,
    height: u32,
    initialized_textures: bool,
    u_prev: Option<glow::UniformLocation>,
    u_curr: Option<glow::UniformLocation>,
    u_phase: Option<glow::UniformLocation>,
    u_texel: Option<glow::UniformLocation>,
    u_sharpness: Option<glow::UniformLocation>,
    u_quality: Option<glow::UniformLocation>,
}

impl GlPipeline {
    unsafe fn new(gl: &glow::Context) -> Result<Self, String> {
        unsafe {
            let program = gl.create_program().map_err(|e| e.to_string())?;
            let vert = gl.create_shader(glow::VERTEX_SHADER).map_err(|e| e.to_string())?;
            gl.shader_source(vert, VERT_SRC);
            gl.compile_shader(vert);
            if !gl.get_shader_compile_status(vert) {
                return Err(gl.get_shader_info_log(vert));
            }

            let frag = gl.create_shader(glow::FRAGMENT_SHADER).map_err(|e| e.to_string())?;
            gl.shader_source(frag, FRAG_SRC);
            gl.compile_shader(frag);
            if !gl.get_shader_compile_status(frag) {
                return Err(gl.get_shader_info_log(frag));
            }

            gl.attach_shader(program, vert);
            gl.attach_shader(program, frag);
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                return Err(gl.get_program_info_log(program));
            }

            gl.detach_shader(program, vert);
            gl.detach_shader(program, frag);
            gl.delete_shader(vert);
            gl.delete_shader(frag);

            let vao = gl.create_vertex_array().map_err(|e| e.to_string())?;

            let make_tex = || -> Result<glow::Texture, String> {
                let tex = gl.create_texture().map_err(|e| e.to_string())?;
                gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
                Ok(tex)
            };

            let tex_prev = make_tex()?;
            let tex_curr = make_tex()?;

            let u_prev = gl.get_uniform_location(program, "u_prev");
            let u_curr = gl.get_uniform_location(program, "u_curr");
            let u_phase = gl.get_uniform_location(program, "u_phase");
            let u_texel = gl.get_uniform_location(program, "u_texel");
            let u_sharpness = gl.get_uniform_location(program, "u_sharpness");
            let u_quality = gl.get_uniform_location(program, "u_quality");

            Ok(Self {
                program,
                vao,
                tex_prev,
                tex_curr,
                width: 1,
                height: 1,
                initialized_textures: false,
                u_prev,
                u_curr,
                u_phase,
                u_texel,
                u_sharpness,
                u_quality,
            })
        }
    }

    unsafe fn upload_new_frame(&mut self, gl: &glow::Context, frame: &CapturedFrame) {
        unsafe {
            // Shift VRAM texture handle: old curr becomes new prev (ZERO COPY swap!)
            std::mem::swap(&mut self.tex_prev, &mut self.tex_curr);

            gl.bind_texture(glow::TEXTURE_2D, Some(self.tex_curr));
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);

            if !self.initialized_textures || self.width != frame.width || self.height != frame.height {
                self.width = frame.width;
                self.height = frame.height;
                gl.tex_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    glow::RGBA8 as i32,
                    frame.width as i32,
                    frame.height as i32,
                    0,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(Some(&frame.rgba)),
                );
                // Seed prev texture on first upload / resize so first interpolated frame is valid
                gl.bind_texture(glow::TEXTURE_2D, Some(self.tex_prev));
                gl.tex_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    glow::RGBA8 as i32,
                    frame.width as i32,
                    frame.height as i32,
                    0,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(Some(&frame.rgba)),
                );
                self.initialized_textures = true;
            } else {
                gl.tex_sub_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    0,
                    0,
                    frame.width as i32,
                    frame.height as i32,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(Some(&frame.rgba)),
                );
            }
        }
    }

    unsafe fn draw(
        &self,
        gl: &glow::Context,
        phase: f32,
        sharpness: f32,
        quality: i32,
    ) {
        if !self.initialized_textures {
            return;
        }
        unsafe {
            gl.use_program(Some(self.program));
            gl.bind_vertex_array(Some(self.vao));

            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.tex_prev));
            if let Some(loc) = &self.u_prev {
                gl.uniform_1_i32(Some(loc), 0);
            }

            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.tex_curr));
            if let Some(loc) = &self.u_curr {
                gl.uniform_1_i32(Some(loc), 1);
            }

            if let Some(loc) = &self.u_phase {
                gl.uniform_1_f32(Some(loc), phase);
            }
            if let Some(loc) = &self.u_texel {
                gl.uniform_2_f32(
                    Some(loc),
                    1.0 / (self.width.max(1) as f32),
                    1.0 / (self.height.max(1) as f32),
                );
            }
            if let Some(loc) = &self.u_sharpness {
                gl.uniform_1_f32(Some(loc), sharpness);
            }
            if let Some(loc) = &self.u_quality {
                gl.uniform_1_i32(Some(loc), quality);
            }

            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
            gl.use_program(None);
        }
    }
}

/// Shared GPU FrameGen state consumed directly by `egui_glow::CallbackFn`.
#[derive(Default)]
pub struct GpuShared {
    pipeline: Option<GlPipeline>,
    pending_upload: Option<CapturedFrame>,
    pub init_error: Option<String>,
    output_times: VecDeque<Instant>,
    pub output_fps: f32,
    pub last_render_ms: f32,
}

#[derive(Clone)]
pub struct GpuFrameGen {
    pub shared: Arc<Mutex<GpuShared>>,
    last_base_arrival: Instant,
    base_interval: Duration,
    pub added_latency_ms: f32,
}

impl Default for GpuFrameGen {
    fn default() -> Self {
        Self {
            shared: Arc::new(Mutex::new(GpuShared::default())),
            last_base_arrival: Instant::now(),
            base_interval: Duration::from_micros(16_666),
            added_latency_ms: 0.0,
        }
    }
}

impl GpuFrameGen {
    pub fn recommended_max_width(quality: FlowQuality) -> u32 {
        match quality {
            FlowQuality::Performance => 1280,
            FlowQuality::Balanced => 1600,
            FlowQuality::Quality => 1920,
        }
    }

    pub fn reset(&mut self) {
        self.base_interval = Duration::from_micros(16_666);
        self.added_latency_ms = 0.0;
        if let Ok(mut guard) = self.shared.lock() {
            guard.pending_upload = None;
            guard.output_times.clear();
            guard.output_fps = 0.0;
            guard.last_render_ms = 0.0;
        }
    }

    pub fn push_base_frame(&mut self, frame: CapturedFrame) {
        let now = Instant::now();
        let measured = now.duration_since(self.last_base_arrival);
        self.last_base_arrival = now;

        if measured.as_millis() >= 2 && measured.as_millis() <= 200 {
            let prev_us = self.base_interval.as_micros() as f32;
            let new_us = measured.as_micros() as f32;
            self.base_interval = Duration::from_micros((prev_us * 0.8 + new_us * 0.2) as u64);
        }
        self.added_latency_ms = self.base_interval.as_secs_f32() * 1000.0;

        if let Ok(mut guard) = self.shared.lock() {
            guard.pending_upload = Some(frame);
        }
    }

    /// Computes smooth normalized interpolation phase `t` in `[0.0, 1.0]` for the GPU shader.
    pub fn current_phase(&self) -> f32 {
        let elapsed = self.last_base_arrival.elapsed().as_secs_f32();
        let base_s = self.base_interval.as_secs_f32().max(0.002);
        (elapsed / base_s).clamp(0.0, 1.0)
    }

    pub fn next_repaint_delay(&self, multiplier: Multiplier) -> Duration {
        let factor = multiplier.factor().max(1) as u64;
        let target_us = (self.base_interval.as_micros() as u64 / factor).clamp(2_000, 16_000);
        Duration::from_micros(target_us)
    }

    pub fn telemetry(&self) -> (f32, f32, Option<String>) {
        if let Ok(guard) = self.shared.lock() {
            (guard.output_fps, guard.last_render_ms, guard.init_error.clone())
        } else {
            (0.0, 0.0, None)
        }
    }

    /// Returns an `egui::PaintCallback` that executes our GLSL optical flow + CAS shader directly on the GPU.
    pub fn paint_callback(
        &self,
        rect: Rect,
        sharpness: f32,
        quality: FlowQuality,
    ) -> egui::PaintCallback {
        let shared = self.shared.clone();
        let phase = self.current_phase();
        let quality_i = match quality {
            FlowQuality::Performance => 0,
            FlowQuality::Balanced => 1,
            FlowQuality::Quality => 2,
        };

        egui::PaintCallback {
            rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |_info, painter| {
                let gl = painter.gl();
                let t0 = Instant::now();

                if let Ok(mut guard) = shared.lock() {
                    if guard.pipeline.is_none() {
                        match unsafe { GlPipeline::new(gl) } {
                            Ok(pipe) => {
                                guard.pipeline = Some(pipe);
                                guard.init_error = None;
                            }
                            Err(err) => {
                                guard.init_error = Some(err);
                                return;
                            }
                        }
                    }

                    let pending = guard.pending_upload.take();
                    if let Some(pipe) = guard.pipeline.as_mut() {
                        if let Some(frame) = pending {
                            unsafe { pipe.upload_new_frame(gl, &frame) };
                        }
                        unsafe { pipe.draw(gl, phase, sharpness, quality_i) };
                    }

                    let now = Instant::now();
                    guard.last_render_ms = t0.elapsed().as_secs_f32() * 1000.0;
                    guard.output_times.push_back(now);
                    while let Some(front) = guard.output_times.front() {
                        if now.duration_since(*front) > Duration::from_secs(1) {
                            guard.output_times.pop_front();
                        } else {
                            break;
                        }
                    }
                    guard.output_fps = guard.output_times.len() as f32;
                }
            })),
        }
    }
}
