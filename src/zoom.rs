//! Зум на ПКМ: круг-прицел в центре экрана или приближение всего экрана.
//! Используется встроенный в Windows Magnification API (тот же, что у «Экранной лупы»).
//! Приближается ЦЕНТР экрана, поэтому прицел в игре остаётся на месте.
//! Работает с оконными / «оконными без рамки» играми; эксклюзивный полноэкранный режим
//! Windows приблизить не может.

use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{HINSTANCE, HWND, POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Magnification::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::gfx;

pub const MODE_CIRCLE: u8 = 0;
pub const MODE_FULL: u8 = 1;

pub const LEVELS: [f32; 6] = [1.5, 2.0, 2.5, 3.0, 4.0, 6.0];
/// Диаметр круга — доля высоты экрана.
pub const SIZES: [f32; 3] = [0.28, 0.42, 0.60];

pub struct Zoom {
    hinst: HINSTANCE,
    inited: bool,
    ok: bool,
    host: HWND,
    mag: HWND,
    ring: HWND,
    pub active: bool,
    active_mode: u8,
    d: i32,
    center: (i32, i32),
    ring_key: (i32, bool),
    mag_inited: bool,
    mag_ok: bool,
    /// текущий цветовой фильтр (None — выключен)
    color: Option<[f32; 25]>,
    pub color_failed: bool,
}

unsafe extern "system" fn passthrough(h: HWND, m: u32, w: usize, l: isize) -> isize {
    if m == WM_NCHITTEST {
        return HTTRANSPARENT as isize;
    }
    DefWindowProcW(h, m, w, l)
}

unsafe fn register(hinst: HINSTANCE, name: &[u16]) {
    let mut wc: WNDCLASSEXW = std::mem::zeroed();
    wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
    wc.lpfnWndProc = Some(passthrough);
    wc.hInstance = hinst;
    wc.lpszClassName = name.as_ptr();
    RegisterClassExW(&wc);
}

impl Zoom {
    pub fn new(hinst: HINSTANCE) -> Zoom {
        Zoom {
            hinst,
            inited: false,
            ok: false,
            host: null_mut(),
            mag: null_mut(),
            ring: null_mut(),
            active: false,
            active_mode: MODE_CIRCLE,
            d: 0,
            center: (0, 0),
            ring_key: (0, false),
            mag_inited: false,
            mag_ok: false,
            color: None,
            color_failed: false,
        }
    }

    /// Ленивая инициализация: лупа Windows + окна круга. false — если не получилось.
    unsafe fn init(&mut self) -> bool {
        if self.inited {
            return self.ok;
        }
        self.inited = true;
        if !self.mag_init() {
            return false;
        }
        let host_cls = gfx::wide("AutoClickerLensHost");
        let ring_cls = gfx::wide("AutoClickerLensRing");
        register(self.hinst, &host_cls);
        register(self.hinst, &ring_cls);
        let empty = gfx::wide("");
        let ex = WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        self.host = CreateWindowExW(
            ex,
            host_cls.as_ptr(),
            empty.as_ptr(),
            WS_POPUP | WS_CLIPCHILDREN,
            0,
            0,
            10,
            10,
            null_mut(),
            null_mut(),
            self.hinst,
            null_mut(),
        );
        if self.host.is_null() {
            return false;
        }
        SetLayeredWindowAttributes(self.host, 0, 255, LWA_ALPHA);
        self.mag = CreateWindowExW(
            0,
            WC_MAGNIFIER,
            empty.as_ptr(),
            WS_CHILD | WS_VISIBLE,
            0,
            0,
            10,
            10,
            self.host,
            null_mut(),
            self.hinst,
            null_mut(),
        );
        if self.mag.is_null() {
            return false;
        }
        self.ring = CreateWindowExW(
            ex,
            ring_cls.as_ptr(),
            empty.as_ptr(),
            WS_POPUP,
            0,
            0,
            10,
            10,
            null_mut(),
            null_mut(),
            self.hinst,
            null_mut(),
        );
        // лупа не должна «видеть» сама себя и кольцо
        let mut excl = [self.host, self.ring];
        MagSetWindowFilterList(self.mag, MW_FILTERMODE_EXCLUDE, excl.len() as i32, excl.as_mut_ptr());
        self.ok = true;
        true
    }

    /// Лупа Windows (нужна и для зума, и для цветового фильтра).
    unsafe fn mag_init(&mut self) -> bool {
        if !self.mag_inited {
            self.mag_inited = true;
            self.mag_ok = MagInitialize() != 0;
        }
        self.mag_ok
    }

    /// Цветовой фильтр на весь экран (насыщенность, яркость…). Его делает сама Windows
    /// на уровне вывода изображения — в игру ничего не внедряется.
    pub unsafe fn set_color(&mut self, m: Option<[f32; 25]>) {
        if self.color == m {
            return;
        }
        if m.is_some() && !self.mag_init() {
            self.color_failed = true;
            return;
        }
        if !self.mag_ok {
            self.color = None;
            return;
        }
        let mut e = MAGCOLOREFFECT { transform: [0.0; 25] };
        e.transform = m.unwrap_or([
            1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 0.0, 1.0,
        ]);
        let ok = MagSetFullscreenColorEffect(&e) != 0;
        self.color_failed = m.is_some() && !ok;
        self.color = if ok { m } else { None };
    }

    /// Применить цветовой фильтр заново (после того как игру свернули и развернули).
    pub unsafe fn reapply_color(&mut self) {
        if let Some(m) = self.color.take() {
            self.set_color(Some(m));
        }
    }

    fn monitor_rect() -> RECT {
        unsafe {
            let mon = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(mon, &mut mi) == 0 {
                return gfx::rect(0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            }
            mi.rcMonitor
        }
    }

    /// Показать / обновить зум.
    pub unsafe fn show(&mut self, mode: u8, level: f32, size: f32, crosshair: bool) {
        if self.active && self.active_mode != mode {
            self.hide();
        }
        if mode == MODE_FULL {
            if !self.init() {
                return;
            }
            // полноэкранная лупа работает от основного монитора
            let sw = GetSystemMetrics(SM_CXSCREEN) as f32;
            let sh = GetSystemMetrics(SM_CYSCREEN) as f32;
            let xo = ((sw - sw / level) / 2.0).round() as i32;
            let yo = ((sh - sh / level) / 2.0).round() as i32;
            MagSetFullscreenTransform(level, xo, yo);
            self.active = true;
            self.active_mode = mode;
            return;
        }

        if !self.init() {
            return;
        }
        let mr = Self::monitor_rect();
        let cx = (mr.left + mr.right) / 2;
        let cy = (mr.top + mr.bottom) / 2;
        let d = (((mr.bottom - mr.top) as f32) * size).round() as i32 | 1;

        if d != self.d || self.center != (cx, cy) || !self.active {
            self.d = d;
            self.center = (cx, cy);
            SetWindowPos(self.host, HWND_TOPMOST, cx - d / 2, cy - d / 2, d, d, SWP_NOACTIVATE);
            SetWindowPos(self.mag, null_mut(), 0, 0, d, d, SWP_NOZORDER | SWP_NOACTIVATE);
            let rgn = CreateEllipticRgn(0, 0, d + 1, d + 1);
            SetWindowRgn(self.host, rgn, 1); // регион теперь принадлежит окну
        }
        let mut t = MAGTRANSFORM { v: [level, 0.0, 0.0, 0.0, level, 0.0, 0.0, 0.0, 1.0] };
        MagSetWindowTransform(self.mag, &mut t);
        self.update_source(level);

        if !self.active || self.active_mode != mode {
            ShowWindow(self.host, SW_SHOWNOACTIVATE);
        }
        self.draw_ring(crosshair);
        self.active = true;
        self.active_mode = mode;
    }

    unsafe fn update_source(&self, level: f32) {
        let w = (self.d as f32 / level).round() as i32;
        let (cx, cy) = self.center;
        let src = gfx::rect(cx - w / 2, cy - w / 2, cx - w / 2 + w, cy - w / 2 + w);
        MagSetWindowSource(self.mag, src);
    }

    /// Обновлять картинку в круге (~60 раз в секунду, пока зажата ПКМ).
    pub unsafe fn tick(&mut self, level: f32) {
        if self.active && self.active_mode == MODE_CIRCLE && !self.mag.is_null() {
            self.update_source(level);
            InvalidateRect(self.mag, null_mut(), 0);
        }
    }

    pub unsafe fn hide(&mut self) {
        if !self.active {
            return;
        }
        if self.active_mode == MODE_FULL {
            MagSetFullscreenTransform(1.0, 0, 0);
        } else {
            ShowWindow(self.host, SW_HIDE);
            ShowWindow(self.ring, SW_HIDE);
        }
        self.active = false;
    }

    /// Кольцо прицела (и перекрестие) — отдельное прозрачное окно поверх круга.
    unsafe fn draw_ring(&mut self, crosshair: bool) {
        if self.ring.is_null() {
            return;
        }
        let pad = (self.d / 40).max(4);
        let size = self.d + pad * 2;
        let key = (self.d, crosshair);
        let (cx, cy) = self.center;
        let pos = POINT { x: cx - size / 2, y: cy - size / 2 };
        if self.ring_key != key {
            self.ring_key = key;
            let px = gfx::scope_pixels(size, self.d, crosshair);
            let screen = GetDC(null_mut());
            let mem = CreateCompatibleDC(screen);
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = size;
            bi.bmiHeader.biHeight = -size;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut core::ffi::c_void = null_mut();
            let bmp = CreateDIBSection(mem, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if !bmp.is_null() && !bits.is_null() {
                std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut u32, px.len());
                let old = SelectObject(mem, bmp);
                let sz = SIZE { cx: size, cy: size };
                let src = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                UpdateLayeredWindow(self.ring, screen, &pos, &sz, mem, &src, 0, &blend, ULW_ALPHA);
                SelectObject(mem, old);
                DeleteObject(bmp);
            }
            DeleteDC(mem);
            ReleaseDC(null_mut(), screen);
        } else {
            SetWindowPos(self.ring, null_mut(), pos.x, pos.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        ShowWindow(self.ring, SW_SHOWNOACTIVATE);
        SetWindowPos(self.ring, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

impl Drop for Zoom {
    fn drop(&mut self) {
        unsafe {
            self.hide();
            self.set_color(None);
            if self.mag_ok {
                MagUninitialize();
            }
        }
    }
}
