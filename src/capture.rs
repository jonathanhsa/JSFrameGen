use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SRCCOPY, SelectObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, GetWindowRect, IsWindow, SM_CXSCREEN, SM_CYSCREEN,
};

use crate::win32::CaptureSource;

/// Lightweight RGBA frame delivered from the capture worker.
#[derive(Clone)]
pub struct CapturedFrame {
    pub seq: u64,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Default)]
pub struct CaptureShared {
    pub latest_preview: Option<CapturedFrame>,
    pub latest_fg_frame: Option<CapturedFrame>,
    pub capture_fps: f32,
    pub capture_ms: f32,
    pub source_width: u32,
    pub source_height: u32,
    pub last_error: Option<String>,
}

pub struct CaptureManager {
    stop_flag: Option<Arc<AtomicBool>>,
    worker: Option<JoinHandle<()>>,
    pub shared: Arc<Mutex<CaptureShared>>,
    pub active_source: Option<CaptureSource>,
    pub fg_max_width: Arc<AtomicU32>,
}

impl Default for CaptureManager {
    fn default() -> Self {
        Self {
            stop_flag: None,
            worker: None,
            shared: Arc::new(Mutex::new(CaptureShared::default())),
            active_source: None,
            fg_max_width: Arc::new(AtomicU32::new(960)),
        }
    }
}

impl CaptureManager {
    pub fn is_running(&self) -> bool {
        self.stop_flag.is_some()
    }

    pub fn start(
        &mut self,
        source: CaptureSource,
        want_preview_rgba: Arc<AtomicBool>,
        want_fg_rgba: Arc<AtomicBool>,
    ) {
        self.stop();

        let stop = Arc::new(AtomicBool::new(false));
        let stop_clone = stop.clone();
        let shared = self.shared.clone();
        let source_clone = source.clone();
        let fg_max_w = self.fg_max_width.clone();

        if let Ok(mut guard) = shared.lock() {
            guard.last_error = None;
            guard.capture_fps = 0.0;
            guard.capture_ms = 0.0;
            guard.latest_fg_frame = None;
        }

        let handle = thread::Builder::new()
            .name("jsframegen-capture".to_owned())
            .spawn(move || {
                capture_loop(source_clone, stop_clone, want_preview_rgba, want_fg_rgba, fg_max_w, shared);
            })
            .expect("Failed to spawn capture worker thread");

        self.stop_flag = Some(stop);
        self.worker = Some(handle);
        self.active_source = Some(source);
    }

    pub fn stop(&mut self) {
        if let Some(flag) = self.stop_flag.take() {
            flag.store(true, Ordering::Relaxed);
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
        self.active_source = None;
        if let Ok(mut guard) = self.shared.lock() {
            guard.capture_fps = 0.0;
            guard.capture_ms = 0.0;
            guard.latest_fg_frame = None;
        }
    }
}

impl Drop for CaptureManager {
    fn drop(&mut self) {
        self.stop();
    }
}

fn capture_loop(
    source: CaptureSource,
    stop: Arc<AtomicBool>,
    want_preview: Arc<AtomicBool>,
    want_fg: Arc<AtomicBool>,
    fg_max_width: Arc<AtomicU32>,
    shared: Arc<Mutex<CaptureShared>>,
) {
    let mut seq: u64 = 0;
    let mut last_tick = Instant::now();
    let mut fps_ema = 0.0_f32;
    let mut ms_ema = 0.0_f32;
    let mut bgra_buf: Vec<u8> = Vec::new();

    // Target ~60 Hz base capture loop
    let frame_budget = Duration::from_micros(16_666);

    while !stop.load(Ordering::Relaxed) {
        let iter_start = Instant::now();

        match capture_once(&source, &mut bgra_buf) {
            Ok((w, h)) => {
                let capture_ms = iter_start.elapsed().as_secs_f32() * 1000.0;
                let now = Instant::now();
                let dt = (now - last_tick).as_secs_f32().max(0.0001);
                last_tick = now;

                let inst_fps = (1.0 / dt).min(999.0);
                fps_ema = if fps_ema == 0.0 {
                    inst_fps
                } else {
                    fps_ema * 0.85 + inst_fps * 0.15
                };
                ms_ema = if ms_ema == 0.0 {
                    capture_ms
                } else {
                    ms_ema * 0.85 + capture_ms * 0.15
                };

                seq += 1;

                let preview_opt = if want_preview.load(Ordering::Relaxed) {
                    Some(build_scaled_rgba(seq, w, h, &bgra_buf, 320))
                } else {
                    None
                };

                let fg_opt = if want_fg.load(Ordering::Relaxed) {
                    let max_w = fg_max_width.load(Ordering::Relaxed).clamp(480, 1920);
                    Some(build_scaled_rgba(seq, w, h, &bgra_buf, max_w))
                } else {
                    None
                };

                if let Ok(mut guard) = shared.lock() {
                    guard.capture_fps = fps_ema;
                    guard.capture_ms = ms_ema;
                    guard.source_width = w;
                    guard.source_height = h;
                    guard.last_error = None;
                    if let Some(p) = preview_opt {
                        guard.latest_preview = Some(p);
                    }
                    if let Some(f) = fg_opt {
                        guard.latest_fg_frame = Some(f);
                    }
                }
            }
            Err(err) => {
                if let Ok(mut guard) = shared.lock() {
                    guard.last_error = Some(err);
                    guard.capture_fps = 0.0;
                }
                thread::sleep(Duration::from_millis(250));
            }
        }

        let elapsed = iter_start.elapsed();
        if elapsed < frame_budget {
            thread::sleep(frame_budget - elapsed);
        }
    }
}

fn capture_once(source: &CaptureSource, bgra_buf: &mut Vec<u8>) -> Result<(u32, u32), String> {
    // SAFETY: All GDI handles created here are released before returning.
    unsafe {
        let (x, y, w, h) = match source {
            CaptureSource::PrimaryMonitor => {
                let w = GetSystemMetrics(SM_CXSCREEN);
                let h = GetSystemMetrics(SM_CYSCREEN);
                if w <= 0 || h <= 0 {
                    return Err("Gagal membaca resolusi monitor utama.".to_owned());
                }
                (0, 0, w, h)
            }
            CaptureSource::Window(raw_hwnd) => {
                let hwnd = *raw_hwnd as HWND;
                if IsWindow(hwnd) == 0 {
                    return Err("Jendela target sudah ditutup.".to_owned());
                }
                let mut rect = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                if GetWindowRect(hwnd, &mut rect) == 0 {
                    return Err("Gagal membaca ukuran jendela target.".to_owned());
                }
                let w = rect.right - rect.left;
                let h = rect.bottom - rect.top;
                if w <= 0 || h <= 0 {
                    return Err("Ukuran jendela target tidak valid.".to_owned());
                }
                (rect.left, rect.top, w, h)
            }
        };

        let screen_dc = GetDC(std::ptr::null_mut());
        if screen_dc.is_null() {
            return Err("GetDC gagal.".to_owned());
        }

        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_null() {
            ReleaseDC(std::ptr::null_mut(), screen_dc);
            return Err("CreateCompatibleDC gagal.".to_owned());
        }

        let bmp = CreateCompatibleBitmap(screen_dc, w, h);
        if bmp.is_null() {
            DeleteDC(mem_dc);
            ReleaseDC(std::ptr::null_mut(), screen_dc);
            return Err("CreateCompatibleBitmap gagal.".to_owned());
        }

        let old_obj = SelectObject(mem_dc, bmp);
        let blt_ok = BitBlt(mem_dc, 0, 0, w, h, screen_dc, x, y, SRCCOPY) != 0;

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [std::mem::zeroed(); 1],
        };

        let needed = (w as usize) * (h as usize) * 4;
        if bgra_buf.len() != needed {
            bgra_buf.resize(needed, 0);
        }

        let lines = if blt_ok {
            GetDIBits(
                mem_dc,
                bmp,
                0,
                h as u32,
                bgra_buf.as_mut_ptr() as *mut _,
                &mut bmi,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };

        SelectObject(mem_dc, old_obj);
        DeleteObject(bmp);
        DeleteDC(mem_dc);
        ReleaseDC(std::ptr::null_mut(), screen_dc);

        if !blt_ok || lines == 0 {
            return Err("BitBlt / GetDIBits gagal mengambil frame.".to_owned());
        }

        Ok((w as u32, h as u32))
    }
}

fn build_scaled_rgba(seq: u64, src_w: u32, src_h: u32, bgra: &[u8], max_w: u32) -> CapturedFrame {
    let dst_w = src_w.min(max_w).max(1);
    let dst_h = ((src_h as u64 * dst_w as u64) / src_w.max(1) as u64).max(1) as u32;
    let mut rgba = vec![0u8; (dst_w as usize) * (dst_h as usize) * 4];

    for dy in 0..dst_h {
        let sy = ((dy as u64 * src_h as u64) / dst_h as u64) as usize;
        let src_row = sy * (src_w as usize) * 4;
        let dst_row = (dy as usize) * (dst_w as usize) * 4;
        for dx in 0..dst_w {
            let sx = ((dx as u64 * src_w as u64) / dst_w as u64) as usize;
            let si = src_row + sx * 4;
            let di = dst_row + (dx as usize) * 4;
            rgba[di] = bgra[si + 2];
            rgba[di + 1] = bgra[si + 1];
            rgba[di + 2] = bgra[si];
            rgba[di + 3] = 255;
        }
    }

    CapturedFrame {
        seq,
        width: dst_w,
        height: dst_h,
        rgba,
    }
}
