# PRD: Desain UI Overlay — JSFrameGen

**Versi:** 1.0 (Draft untuk UI Design Agent)  
**Tanggal:** 27 Desember 2026  
**Repository:** `https://github.com/jonathanhsa/JSFrameGen`  
**Lokasi Proyek:** `F:\Code\JSFrameGen`  
**Platform:** Windows 10 / 11 (x64)

---

## 1. Ringkasan Produk

**JSFrameGen** adalah aplikasi *frame generation* ringan berbasis **Rust** dengan antarmuka overlay transparan ala **NVIDIA Overlay**. Target utamanya adalah gamer PC Windows (termasuk pengguna GPU yang tidak mendapatkan DLSS Frame Generation resmi, seperti NVIDIA GTX 1060 6GB) yang menginginkan performa mulus, konsumsi RAM/CPU minimal, dan kontrol cepat langsung di atas game tanpa harus Alt+Tab.

### Tujuan PRD Ini
Dokumen ini menjadi panduan lengkap bagi **agent desainer UI** untuk merancang ulang/memoles tampilan **JSFrameGen Overlay** — mencakup:
- Identitas visual & *design tokens* (warna, tipografi, radius, spacing, ikonografi).
- Layout & hierarki informasi untuk seluruh mode dan tab saat ini (Tahap 1).
- Slot UI yang siap dikembangkan untuk Tahap 2 (*Screen Capture*) dan Tahap 3 (*Frame Generation Engine*).
- Batasan teknis agar desain **realistis dan langsung bisa diimplementasikan di `egui` (`eframe` + `wgpu`)**.

---

## 2. Pengguna & Konteks Penggunaan

- **Target pengguna:** Gamer Windows yang bermain dalam mode *Borderless Windowed* atau *Windowed*.
- **Situasi utama:** Pengguna sedang berada di dalam game, lalu menekan **`Win + J`** untuk membuka overlay sebentar (ubah multiplier `2×/3×/4×`, atur sharpening, cek FPS/frametime, atau pilih jendela target), lalu menekan **`Win + J`** lagi untuk menutup overlay dan kembali bermain.
- **Prinsip UX inti:**
  1. **Cepat dibaca dalam < 1 detik** — angka FPS, status FG, dan multiplier harus langsung menonjol.
  2. **Ringan & tidak mengganggu layar game** — saat overlay tertutup, hanya HUD mungil yang tampil dan seluruh klik mouse tembus (*click-through*) ke game.
  3. **Satu tangan / minim klik** — kontrol penting berada di posisi atas/kiri yang mudah dijangkau.
  4. **Bahasa:** Bahasa Indonesia sebagai bahasa utama, dengan istilah teknis gaming standar tetap dalam bahasa Inggris (*Frame Generation*, *Optical Flow*, *CAS Sharpening*, *FPS*, *HUD*, *Low-Latency Pacing*, *Click-Through*).

---

## 3. Batasan Teknis (Wajib Dipatuhi Desainer)

UI JSFrameGen **bukan aplikasi web**, melainkan overlay native Rust yang dirender langsung di GPU menggunakan:
- **Framework UI:** `egui` (`eframe 0.38.1`) dengan backend **`wgpu`** (DX12 / Vulkan).
- **Window:** Fullscreen borderless, *always-on-top*, transparan penuh (`alpha = 0`), *tool window* (tidak memenuhi Alt+Tab), dengan flag **`WDA_EXCLUDEFROMCAPTURE`**.
- **Hotkey global:** **`Win + J`** (bukan `Alt + Z` agar tidak bentrok dengan NVIDIA Overlay). Tombol **`Esc`** juga menutup overlay saat sedang terbuka.
- **Resolusi & DPI:**
  - Resolusi utama desain: **`1920 × 1080`** (100% DPI).
  - Harus tetap rapi dan tidak terpotong di **`1280 × 720`**, **`2560 × 1440`**, **`3840 × 2160`**, dan DPI Windows `125%–150%`.
- **Hal yang harus dihindari dalam desain:**
  - Jangan mengandalkan efek *Gaussian backdrop blur* berat (`backdrop-filter: blur(...)`) sebagai elemen utama, karena `egui` tidak menyediakannya secara bawaan tanpa shader tambahan. Gunakan *translucent layered dark surfaces* + *1px hairline border* + kontras warna yang tajam.
  - Jangan memakai animasi dekoratif berlebihan yang membebani CPU/GPU saat game berjalan.
  - Hindari ketergantungan pada aset gambar berat; utamakan bentuk vektor (*primitives*), ikon sederhana/minimalis, dan tipografi bersih.

---

## 4. Mode Aplikasi & State Layar

Aplikasi memiliki **2 mode utama**:

### Mode A — Interactive Overlay (Terbuka)
Dipicu oleh **`Win + J`**. Seluruh kontrol bisa diklik.
Terdiri dari:
1. **Backdrop Scrim:** Lapisan gelap tipis di seluruh layar agar panel mudah dibaca di atas game terang.
2. **Top Floating Quick Pill** (tengah atas): Ringkasan cepat (status dot, nama `JSFrameGen`, status FG / multiplier, live FPS, tombol tutup).
3. **Left Floating Sidebar** (kiri, lebar ideal `320px–360px`): Panel utama berisi header, tab switcher (`Frame Gen`, `HUD`, `Sistem`), konten tab yang dapat di-scroll, dan footer hint keycap **`Win + J`**.
4. **Compact FPS HUD:** Tetap tampil (sebagai pratinjau langsung saat pengguna mengatur posisi/opsi HUD). Jika posisi HUD `↖ Kiri Atas`, posisinya otomatis bergeser ke kanan sidebar agar tidak bertumpuk.

### Mode B — In-Game HUD / Click-Through (Tertutup)
Dipicu oleh **`Win + J`**, **`Esc`**, atau tombol tutup.
- Backdrop, top pill, dan sidebar **hilang total**.
- Seluruh layar **100% transparan** dan **tembus klik (*click-through*)**.
- Jika opsi `Tampilkan FPS HUD` aktif, hanya **Compact FPS HUD** yang tampil di sudut pilihan pengguna (`↖`, `↗`, `↙`, `↘`).

---

## 5. Spesifikasi Fitur & Kontrol (Wajib Ada di Desain)

Berikut pemetaan 1:1 terhadap state yang sudah ada di [`src/state.rs`](file:///F:/Code/JSFrameGen/src/state.rs):

### 5.1 Header Sidebar
- Wordmark **`JSFrameGen`** + badge kecil **`OVERLAY`**.
- Subtitle ringkas (mis. versi/tahap).
- Status pill kanan: **`OFF`** (abu/muted) atau **`SIAP` / `AKTIF`** (hijau aksen).

### 5.2 Tab 1 — `Frame Gen`
1. **Master Toggle — Frame Generation** (`bool`)
   - Kartu utama paling menonjol dengan *smooth pill toggle switch*.
   - Keterangan status singkat (aktif / standby).
2. **Multiplier Frame** (`2×` | `3×` | `4×`)
   - 3 tombol pilihan horizontal (*segmented / pill buttons*).
   - Readout estimasi output di bawahnya: `Estimasi output: {base} FPS → {out} FPS`.
3. **Kualitas Optical Flow** (`Performa` | `Seimbang` | `Kualitas`)
   - 3 tombol pilihan + teks deskripsi singkat sesuai opsi terpilih:
     - *Performa:* Ringan, cocok untuk GPU kelas menengah
     - *Seimbang:* Keseimbangan latensi & ketajaman gerak
     - *Kualitas:* Optical flow rapat, minim artefak HUD
4. **Sharpening & Pacing**
   - Slider **CAS Sharpening** (`0% – 100%`, default `35%`).
   - Toggle **Low-Latency Pacing** (`bool`).
   - Dropdown **Batas Base FPS**: `Auto`, `30 FPS`, `45 FPS`, `60 FPS`, `72 FPS`, `90 FPS`, `120 FPS`.
5. **Target Capture Card** *(Slot untuk Tahap 2)*
   - Saat ini menampilkan badge **`TAHAP 2`** dan teks status.
   - **Tugas desainer:** Buat juga rancangan **state Tahap 2** ketika sudah aktif: dropdown pemilih jendela game + tombol *Refresh* + info resolusi window yang tertangkap (mis. `1920×1080 • Borderless`) + status *capturing*.

### 5.3 Tab 2 — `HUD`
1. **Toggle `Tampilkan FPS HUD`** (`bool`) — tetap muncul saat mode click-through.
2. **Posisi Sudut HUD** — grid 2×2 interaktif:
   - `↖ Kiri Atas` | `↗ Kanan Atas`
   - `↙ Kiri Bawah` | `↘ Kanan Bawah`
3. **Elemen HUD:**
   - Toggle **Grafik Frame Time** (`bool`).
   - Toggle **Estimasi Output FPS** (`bool`).
4. **Opsional yang bisa dirancang UI agent:** Preview mini layar 16:9 yang menunjukkan posisi HUD secara visual, atau opsi ukuran/opasitas HUD (tandai sebagai *usulan Tahap 2+*).

### 5.4 Tab 3 — `Sistem`
1. **Status Overlay Windows** (dengan indikator warna semantik hijau/kuning/merah):
   - **Hotkey Global:** `Win+J aktif` (hijau) / `Win+J dipakai aplikasi lain` (kuning/merah)
   - **Anti-Loop Capture:** `WDA_EXCLUDEFROMCAPTURE aktif` (hijau) / `Tidak aktif` (kuning)
   - **Backend GPU:** `wgpu (DX12 / Vulkan)`
   - **Mode Window:** `Borderless Topmost Transparan`
2. **Aksi Cepat:**
   - Tombol sekunder: **`Masuk Mode Click-Through (Win+J)`**
   - Tombol destruktif: **`Keluar JSFrameGen`**

### 5.5 Compact Floating FPS HUD
- Harus terbaca jelas di atas game gelap maupun terang.
- Menampilkan:
  - Label kecil **`JSFrameGen`** (aksen)
  - FPS utama (`monospace`, tebal, mis. `60 FPS`)
  - Frame time (`monospace`, mis. `16.6 ms`)
  - *(Opsional sesuai toggle)* Baris status: `FG 2× • Est. 120 FPS` atau `FG OFF • Win+J`
  - *(Opsional sesuai toggle)* Grafik sparkline frame time (`0–50 ms` scale)

### 5.6 Footer Sidebar
- Hint keycap visual: `[Win]` + `[J]` — *Tampilkan / sembunyikan overlay*.

---

## 6. Design System Saat Ini (Titik Awal)

Desainer **bebas menyempurnakan** palet ini selama tetap mempertahankan kesan **modern, gelap, tajam, dan terinspirasi NVIDIA Overlay**:

| Token | Nilai Saat Ini | Fungsi |
|---|---|---|
| `ACCENT` | `#76B900` | Aksen utama aktif (toggle ON, multiplier terpilih, sparkline, badge) |
| `ACCENT_SOFT` | `rgba(118, 185, 0, 0.15)` | Background tab/badge aktif |
| `ACCENT_BORDER` | `rgba(118, 185, 0, 0.55)` | Border elemen aktif |
| `PANEL_BG` | `rgba(11, 14, 17, 0.91)` | Permukaan sidebar & top pill |
| `CARD_BG` | `rgba(20, 25, 30, 0.82)` | Permukaan kartu di dalam sidebar |
| `CARD_BORDER` | `rgba(255, 255, 255, 0.08)` | Hairline border 1px |
| `TEXT_PRIMARY` | `#F2F5F8` | Teks utama |
| `TEXT_MUTED` | `#949EAA` | Label sekunder & deskripsi |
| `WARN_AMBER` | `#F5B041` | Status standby / peringatan / Tahap 2 |
| `DANGER_RED` | `#EB5757` | Aksi keluar / error kritis |
| `BACKDROP_SCRIM` | `rgba(0, 0, 0, 0.37)` | Peredup layar saat overlay terbuka |

### Tipografi & Bentuk
- **Angka telemetri (`FPS`, `ms`, `%`):** wajib menggunakan font **monospace / tabular numbers** agar lebar angka tidak goyang-goyang (*jitter*) saat nilai berubah tiap frame.
- **Radius saat ini:** Sidebar `16px`, Kartu `12px`, Tombol besar `10px`, Tab/tombol kecil `8px`, Top pill & toggle switch `full pill`.
- **Spacing:** Konsisten kelipatan `4px` (`8 / 12 / 16 / 18 / 24`).

---

## 7. Slot Desain Masa Depan (Phase 2 – 4)

Tolong siapkan rancangan/komponen visual tambahan (dipisahkan jelas sebagai *Future Phase*) untuk:
1. **Tahap 2 — Screen Capture Picker:** Dropdown/modal pilih window game aktif, tombol Refresh, badge resolusi & FPS capture asli, indikator *excluded/capturing*.
2. **Tahap 3 — Telemetry FrameGen Nyata:** Pemisahan jelas antara **Base FPS (Asli)** vs **Generated/Output FPS** + estimasi tambahan latensi (`+ms`).
3. **Tahap 4 — Branding & Installer:** Arah desain **logo/icon aplikasi `JSFrameGen`** (minimalis, terbaca jelas di ukuran `16×16` sampai `256×256` untuk taskbar, tray icon, dan installer `.exe`).

---

## 8. State Khusus & Edge Cases yang Harus Didukung

- **Hotkey `Win+J` bentrok** dengan aplikasi lain → tampilkan status peringatan yang jelas (kuning/merah) beserta instruksi singkat.
- **Anti-Loop Capture gagal aktif** → badge peringatan di tab *Sistem*.
- **Overlay di monitor pendek (`1280×720`)** → area konten tab harus tetap bisa di-scroll mulus tanpa memotong header & footer `Win+J`.
- **HUD posisi `↖ Kiri Atas` saat sidebar terbuka** → tidak boleh tumpang tindih dengan sidebar.
- **State hover, pressed, disabled, dan active** pada semua tombol, toggle, tab, dan slider.

---

## 9. Output yang Diharapkan dari UI Design Agent

Saat menyerahkan hasil desain, mohon sertakan:
1. **Mockup / spesifikasi visual lengkap** untuk:
   - Mode A (Overlay terbuka): Tab *Frame Gen*, Tab *HUD*, Tab *Sistem*.
   - Mode B (HUD-only *click-through* di atas contoh background game terang & gelap).
   - State Tahap 2 (*Target Capture* sudah aktif dengan dropdown window).
2. **Design tokens final** (hex + alpha RGBA agar mudah disalin ke `Color32::from_rgba_unmultiplied` / `Color32::from_rgb` di Rust/`egui`).
3. **Spesifikasi ukuran & spacing** dalam piksel (`width`, `padding`, `gap`, `font_size`, `corner_radius`).
4. **Konsep logo/icon sederhana** (berbentuk vektor) untuk `JSFrameGen`.
5. **Catatan kompatibilitas `egui`** — pastikan tidak ada efek yang mustahil/terlalu berat di `egui` standar.

---

## 10. Referensi Kode Proyek

Desainer / agent implementasi dapat merujuk langsung ke file berikut:
- [`src/state.rs`](file:///F:/Code/JSFrameGen/src/state.rs) — Struktur data state, enum opsi, dan telemetri.
- [`src/ui.rs`](file:///F:/Code/JSFrameGen/src/ui.rs) — Implementasi UI overlay saat ini (`egui`).
- [`src/win32.rs`](file:///F:/Code/JSFrameGen/src/win32.rs) — Integrasi hotkey `Win+J`, `WDA_EXCLUDEFROMCAPTURE`, dan mode click-through.
- [`src/main.rs`](file:///F:/Code/JSFrameGen/src/main.rs) — Inisialisasi window transparan fullscreen `eframe` + `wgpu`.
