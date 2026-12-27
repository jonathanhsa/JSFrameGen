use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{GetLastError, HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SRCCOPY, SelectObject,
};
use windows_sys::Win32::Storage::Xps::PrintWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, GetWindowRect, IsWindow, SM_CXSCREEN, SM_CYSCREEN,
};

use crate::win32::CaptureSource;

const PW_RENDERFULLCONTENT: u32 = 0x0000_0002;

/// Lightweight RGBA frame delivered from the capture worker directly for GPU upload.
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
            fg_max_width: Arc::new(AtomicU32::new(1280)),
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
                capture_loop(
                    source_clone,
                    stop_clone,
                    want_preview_rgba,
                    want_fg_rgba,
                    fg_max_w,
                    shared,
                );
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
        if let Ok(mut guard) = shared_reset(&self.shared) {
            guard.capture_fps = 0.0;
            guard.capture_ms = 0.0;
            guard.latest_fg_frame = None;
        }
    }
}

fn shared_reset<'a>(
    shared: &'a Arc<Mutex<CaptureShared>>,
) -> Result<std::sync::MutexGuard<'a, CaptureShared>, ()> {
    shared.lock().map_err(|_| ())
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

    // Pace capture up to ~60 Hz so base game FPS stays crisp and CPU stays cool
    let frame_budget = Duration::from_micros(16_000);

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
                    let max_w = fg_max_width.load(Ordering::Relaxed).clamp(640, 1920);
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
        let (target_hwnd, w, h, use_print_window) = match source {
            CaptureSource::PrimaryMonitor => {
                let w = GetSystemMetrics(SM_CXSCREEN);
                let h = GetSystemMetrics(SM_CYSCREEN);
                if w <= 0 || h <= 0 {
                    return Err("Gagal membaca resolusi monitor utama.".to_owned());
                }
                (std::ptr::null_mut(), w, h, false)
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
                // PrintWindow(PW_RENDERFULLCONTENT) captures ONLY the target window's surface —
                // NEVER captures JSFrameGen's Output Viewport on top of it (ZERO mirroring!).
                (hwnd, w, h, true)
            }
        };

        let ref_dc = GetDC(std::ptr::null_mut());
        if ref_dc.is_null() {
            return Err("GetDC gagal.".to_owned());
        }

        let mem_dc = CreateCompatibleDC(ref_dc);
        if mem_dc.is_null() {
            ReleaseDC(std::ptr::null_mut(), ref_dc);
            return Err("CreateCompatibleDC gagal.".to_owned());
        }

        let bmp = CreateCompatibleBitmap(ref_dc, w, h);
        if bmp.is_null() {
            DeleteDC(mem_dc);
            ReleaseDC(std::ptr::null_mut(), ref_dc);
            return Err("CreateCompatibleBitmap gagal.".to_owned());
        }

        let old_obj = SelectObject(mem_dc, bmp);

        let mut captured_ok = false;
        let mut last_api = "";

        if use_print_window {
            // 1) Preferred: PrintWindow with PW_RENDERFULLCONTENT (zero mirroring!)
            if PrintWindow(target_hwnd, mem_dc, PW_RENDERFULLCONTENT) != 0 {
                captured_ok = true;
            } else {
                // 2) Fallback: PrintWindow without flags
                if PrintWindow(target_hwnd, mem_dc, 0) != 0 {
                    captured_ok = true;
                } else {
                    // 3) Fallback: BitBlt window region (relies on WDA_EXCLUDEFROMCAPTURE)
                    let mut rect = RECT {
                        left: 0,
                        top: 0,
                        right: 0,
                        bottom: 0,
                    };
                    if GetWindowRect(target_hwnd, &mut rect) != 0
                        && BitBlt(mem_dc, 0, 0, w, h, ref_dc, rect.left, rect.top, SRCCOPY) != 0
                    {
                        captured_ok = true;
                    } else {
                        last_api = "PrintWindow+BitBlt";
                    }
                }
            }
        } else if BitBlt(mem_dc, 0, 0, w, h, ref_dc, 0, 0, SRCCOPY) != 0 {
            captured_ok = true;
        } else {
            last_api = "BitBlt(monitor)";
        }

        let cap_err = if !captured_ok { GetLastError() } else { 0 };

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

        let lines = if captured_ok {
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

        let dib_err = if captured_ok && lines == 0 {
            GetLastError()
        } else {
            0
        };

        SelectObject(mem_dc, old_obj);
        DeleteObject(bmp);
        DeleteDC(mem_dc);
        ReleaseDC(std::ptr::null_mut(), ref_dc);

        if !captured_ok {
            let msg = format!("{last_api} gagal (Win32 err {cap_err})");
            let _ = std::fs::write("jsframegen_debug.log", format!("{msg}\n"));
            return Err(msg);
        }
        if lines == 0 {
            let msg = format!("GetDIBits gagal (Win32 err {dib_err}, {w}x{h})");
            let _ = std::fs::write("jsframegen_debug.log", format!("{msg}\n"));
            return Err(msg);
        }

        Ok((w as u32, h as u32))
    }
}

/// Fast BGRA -> RGBA conversion (zero-scale fast path when src_w <= max_w).
fn build_scaled_rgba(seq: u64, src_w: u32, src_h: u32, bgra: &[u8], max_w: u32) -> CapturedFrame {
    if src_w <= max_w {
        let mut rgba = vec![0u8; (src_w as usize) * (src_h as usize) * 4];
        let mut i = 0;
        while i + 3 < rgba.len() {
            rgba[i] = bgra[i + 2];
            rgba[i + 1] = bgra[i + 1];
            rgba[i + 2] = bgra[i];
            rgba[i + 3] = 255;
            i += 4;
        }
        return CapturedFrame {
            seq,
            width: src_w,
            height: src_h,
            rgba,
        };
    }

    let dst_w = max_w.max(1);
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
