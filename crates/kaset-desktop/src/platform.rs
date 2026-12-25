//! Integrasi jendela khusus Windows: ikon titlebar/taskbar dan tombol titlebar.

#[cfg(target_os = "windows")]
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};

#[cfg(target_os = "windows")]
use gpui::Window;

#[cfg(target_os = "windows")]
use crate::titlebar::{aksi_saat_lepas, tombol_jendela, Aksi};

/// WndProc gpui yang dibungkus subclass di bawah.
#[cfg(target_os = "windows")]
static ORIG_WNDPROC: AtomicIsize = AtomicIsize::new(0);
/// Kode hit-test tombol yang sedang ditekan (`0` = tidak ada).
#[cfg(target_os = "windows")]
static DITEKAN: AtomicU32 = AtomicU32::new(0);
/// Handle `HICON` kustom musiman terakhir agar bisa dibebaskan saat musim berganti.
#[cfg(target_os = "windows")]
static LAST_ICON_BIG: AtomicIsize = AtomicIsize::new(0);
#[cfg(target_os = "windows")]
static LAST_ICON_SMALL: AtomicIsize = AtomicIsize::new(0);

/// Warna `(primary, secondary)` untuk ikon jendela/taskbar musiman Windows.
#[cfg(target_os = "windows")]
fn seasonal_icon_colors(slug: &str) -> Option<(u32, u32)> {
    match slug {
        "winter" => Some((0x7DD3FC, 0xE0F2FE)),
        "spring" => Some((0x86EFAC, 0xF9A8D4)),
        "summer" => Some((0xF59E0B, 0xFDE68A)),
        "fall" => Some((0xEA580C, 0x9A3412)),
        "ramadhan" => Some((0x10B981, 0xFBBF24)),
        "lebaran" => Some((0xEAB308, 0xFEF08A)),
        _ => None,
    }
}

/// Render ikon kaset musiman berukuran `size×size` dalam format BGRA premultiplied
/// untuk dibuat menjadi `HICON` Win32.
#[cfg(target_os = "windows")]
fn render_seasonal_icon_bgra(size: usize, primary: u32, secondary: u32) -> Vec<u8> {
    let mut buf = vec![0u8; size * size * 4];
    let s = size as f32;
    let set_px = |buf: &mut [u8], x: usize, y: usize, rgb: u32, a: u8| {
        if x >= size || y >= size {
            return;
        }
        let idx = (y * size + x) * 4;
        buf[idx] = (rgb & 0xFF) as u8;
        buf[idx + 1] = ((rgb >> 8) & 0xFF) as u8;
        buf[idx + 2] = ((rgb >> 16) & 0xFF) as u8;
        buf[idx + 3] = a;
    };
    let fill_rect = |buf: &mut [u8], x0: f32, y0: f32, x1: f32, y1: f32, rgb: u32| {
        let ix0 = (x0 * s).floor().max(0.0) as usize;
        let iy0 = (y0 * s).floor().max(0.0) as usize;
        let ix1 = (x1 * s).ceil().min(s) as usize;
        let iy1 = (y1 * s).ceil().min(s) as usize;
        for y in iy0..iy1 {
            for x in ix0..ix1 {
                set_px(buf, x, y, rgb, 255);
            }
        }
    };
    let fill_circle = |buf: &mut [u8], cx: f32, cy: f32, r: f32, rgb: u32| {
        let rr = (r * s) * (r * s);
        let cxs = cx * s;
        let cys = cy * s;
        for y in 0..size {
            for x in 0..size {
                let dx = x as f32 + 0.5 - cxs;
                let dy = y as f32 + 0.5 - cys;
                if dx * dx + dy * dy <= rr {
                    set_px(buf, x, y, rgb, 255);
                }
            }
        }
    };

    // Background persegi sudut lembut `#0D0F12` dengan bingkai aksen tipis.
    let pad = s * 0.04;
    let rad = s * 0.18;
    for y in 0..size {
        for x in 0..size {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let dx = (fx - s * 0.5).abs() - (s * 0.5 - pad - rad);
            let dy = (fy - s * 0.5).abs() - (s * 0.5 - pad - rad);
            let dist = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0);
            if dist <= rad {
                let is_border = dist >= rad - (s * 0.045).max(1.2);
                set_px(
                    &mut buf,
                    x,
                    y,
                    if is_border { primary } else { 0x0D0F12 },
                    255,
                );
            }
        }
    }

    // Bodi kaset industrial
    fill_rect(&mut buf, 0.14, 0.24, 0.86, 0.76, 0x2A2B31);
    // Strip label atas (secondary)
    fill_rect(&mut buf, 0.20, 0.31, 0.80, 0.37, secondary);
    // Label utama (primary)
    fill_rect(&mut buf, 0.20, 0.40, 0.80, 0.62, primary);
    // Jendela pita gelap
    fill_rect(&mut buf, 0.28, 0.44, 0.72, 0.57, 0x101216);
    // Dua reel kiri & kanan
    fill_circle(&mut buf, 0.35, 0.505, 0.055, secondary);
    fill_circle(&mut buf, 0.35, 0.505, 0.025, 0x101216);
    fill_circle(&mut buf, 0.65, 0.505, 0.055, secondary);
    fill_circle(&mut buf, 0.65, 0.505, 0.025, 0x101216);
    // Trapesium bawah dek kaset
    fill_rect(&mut buf, 0.24, 0.67, 0.76, 0.76, 0x202228);
    fill_circle(&mut buf, 0.32, 0.72, 0.02, 0x101216);
    fill_circle(&mut buf, 0.50, 0.71, 0.018, primary);
    fill_circle(&mut buf, 0.68, 0.72, 0.02, 0x101216);

    buf
}

#[cfg(target_os = "windows")]
unsafe fn create_hicon_from_bgra(
    size: i32,
    bgra: &[u8],
) -> windows_sys::Win32::UI::WindowsAndMessaging::HICON {
    use windows_sys::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, ICONINFO};

    let color_bmp = unsafe { CreateBitmap(size, size, 1, 32, bgra.as_ptr() as *const _) };
    if color_bmp.is_null() {
        return std::ptr::null_mut();
    }
    let mask_len = (size as usize).div_ceil(16) * 2 * (size as usize);
    let mask_bits = vec![0u8; mask_len];
    let mask_bmp = unsafe { CreateBitmap(size, size, 1, 1, mask_bits.as_ptr() as *const _) };
    if mask_bmp.is_null() {
        unsafe { DeleteObject(color_bmp as _) };
        return std::ptr::null_mut();
    }
    let info = ICONINFO {
        fIcon: 1,
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: mask_bmp,
        hbmColor: color_bmp,
    };
    let hicon = unsafe { CreateIconIndirect(&info) };
    unsafe {
        DeleteObject(color_bmp as _);
        DeleteObject(mask_bmp as _);
    }
    hicon
}

/// Pasang ikon jendela/taskbar musiman ke HWND. Jika `season_slug` bernilai `None`
/// atau tidak dikenali, gunakan ikon bawaan `.exe` (resource ID 1).
#[cfg(target_os = "windows")]
pub(crate) fn pasang_icon_musiman(window: &Window, season_slug: Option<&str>) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DestroyIcon, SendMessageW, ICON_BIG, ICON_SMALL, WM_SETICON,
    };

    let Some((primary, secondary)) = season_slug.and_then(seasonal_icon_colors) else {
        pasang_icon_jendela(window);
        let prev_big = LAST_ICON_BIG.swap(0, Ordering::SeqCst);
        let prev_small = LAST_ICON_SMALL.swap(0, Ordering::SeqCst);
        unsafe {
            if prev_big != 0 {
                DestroyIcon(prev_big as _);
            }
            if prev_small != 0 {
                DestroyIcon(prev_small as _);
            }
        }
        return;
    };

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(w) = handle.as_raw() else {
        return;
    };
    let hwnd = w.hwnd.get() as windows_sys::Win32::Foundation::HWND;

    let bgra_big = render_seasonal_icon_bgra(64, primary, secondary);
    let bgra_small = render_seasonal_icon_bgra(32, primary, secondary);
    unsafe {
        let h_big = create_hicon_from_bgra(64, &bgra_big);
        let h_small = create_hicon_from_bgra(32, &bgra_small);
        if !h_big.is_null() {
            SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, h_big as isize);
            let old = LAST_ICON_BIG.swap(h_big as isize, Ordering::SeqCst);
            if old != 0 {
                DestroyIcon(old as _);
            }
        }
        if !h_small.is_null() {
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, h_small as isize);
            let old = LAST_ICON_SMALL.swap(h_small as isize, Ordering::SeqCst);
            if old != 0 {
                DestroyIcon(old as _);
            }
        }
    }
}

/// Pasang ikon resource `.exe` (ID 1) langsung ke HWND. GPUI membuat window
/// class sendiri dan tidak selalu mewarisi ikon executable, jadi titlebar,
/// Alt+Tab, dan taskbar perlu `WM_SETICON` eksplisit.
#[cfg(target_os = "windows")]
pub(crate) fn pasang_icon_jendela(window: &Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        LoadImageW, SendMessageW, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED,
        WM_SETICON,
    };

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(w) = handle.as_raw() else {
        return;
    };
    let hwnd = w.hwnd.get() as windows_sys::Win32::Foundation::HWND;
    // MAKEINTRESOURCEW(1): resource ikon pertama di app.rc.
    let nama = std::ptr::without_provenance::<u16>(1);
    unsafe {
        for (tipe, ukuran) in [(ICON_BIG, 0), (ICON_SMALL, 0)] {
            let icon = LoadImageW(
                std::ptr::null_mut(),
                nama,
                IMAGE_ICON,
                ukuran,
                ukuran,
                LR_DEFAULTSIZE | LR_SHARED,
            );
            if !icon.is_null() {
                SendMessageW(hwnd, WM_SETICON, tipe as usize, icon as isize);
            }
        }
    }
}

/// Tombol `_` `□` `×` dikerjakan sendiri, tanpa lewat gpui 0.2.2 (yang
/// menelan `WM_NCLBUTTONDOWN` tombol titlebar) dan tanpa bergantung pada loop
/// pelacakan modal `DefWindowProcW`:
///
/// - hit-test dijawab langsung oleh Windows (benar di semua skala DPI, dan
///   Snap Layouts Windows 11 tetap muncul),
/// - aksi dikirim sebagai `WM_SYSCOMMAND` saat tombol mouse dilepas.
///
/// Geser dan klik ganda di area titlebar tidak disentuh.
#[cfg(target_os = "windows")]
unsafe extern "system" fn wndproc_titlebar(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, DefWindowProcW, IsZoomed, PostMessageW, SC_CLOSE, SC_MAXIMIZE,
        SC_MINIMIZE, SC_RESTORE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_NCHITTEST, WM_NCLBUTTONDBLCLK,
        WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_SYSCOMMAND, WNDPROC,
    };

    match msg {
        WM_NCHITTEST => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK => {
            let hit = wparam as u32;
            if tombol_jendela(hit) {
                DITEKAN.store(hit, Ordering::SeqCst);
                return 0;
            }
            DITEKAN.store(0, Ordering::SeqCst);
        }
        WM_NCLBUTTONUP => {
            let ditekan = DITEKAN.swap(0, Ordering::SeqCst);
            let maksimal = unsafe { IsZoomed(hwnd) } != 0;
            if let Some(aksi) = aksi_saat_lepas(ditekan, wparam as u32, maksimal) {
                let perintah = match aksi {
                    Aksi::Minimize => SC_MINIMIZE,
                    Aksi::Maximize => SC_MAXIMIZE,
                    Aksi::Restore => SC_RESTORE,
                    Aksi::Tutup => SC_CLOSE,
                };
                unsafe { PostMessageW(hwnd, WM_SYSCOMMAND, perintah as usize, 0) };
                return 0;
            }
        }
        // Ditekan di tombol lalu dilepas di dalam jendela: batal.
        WM_LBUTTONDOWN | WM_LBUTTONUP => DITEKAN.store(0, Ordering::SeqCst),
        _ => {}
    }

    let orig = ORIG_WNDPROC.load(Ordering::SeqCst);
    let my_proc = wndproc_titlebar as *const () as isize;
    if orig != 0 && orig != my_proc {
        let proc_fn: WNDPROC = unsafe { std::mem::transmute(orig) };
        unsafe { CallWindowProcW(proc_fn, hwnd, msg, wparam, lparam) }
    } else {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn pasang_hook_titlebar(window: &Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SetWindowLongPtrW, GWLP_WNDPROC};

    if ORIG_WNDPROC.load(Ordering::SeqCst) != 0 {
        return;
    }
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(w) = handle.as_raw() else {
        return;
    };
    let hwnd = w.hwnd.get() as windows_sys::Win32::Foundation::HWND;
    let my_proc = wndproc_titlebar as *const () as isize;
    let prev = unsafe { SetWindowLongPtrW(hwnd, GWLP_WNDPROC, my_proc) };
    if prev != 0 && prev != my_proc {
        ORIG_WNDPROC.store(prev, Ordering::SeqCst);
    }
}
