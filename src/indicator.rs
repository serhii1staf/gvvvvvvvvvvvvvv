//! Кружок в правом нижнем углу экрана: красный — работает, зелёный — выключено.
//! Layered-окно поверх всех, прозрачное для мыши, не забирает фокус.

use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{HWND, POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::gfx;

pub struct Indicator {
    pub hwnd: HWND,
    size: i32,
    on: bool,
    visible: bool,
    pos: (i32, i32),
}

const CLASS: &str = "AutoClickerIndicator";

unsafe extern "system" fn proc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    if m == WM_NCHITTEST {
        return HTTRANSPARENT as isize;
    }
    DefWindowProcW(h, m, w, l)
}

impl Indicator {
    pub unsafe fn new(hinst: windows_sys::Win32::Foundation::HINSTANCE) -> Indicator {
        let cls = gfx::wide(CLASS);
        let mut wc: WNDCLASSEXW = std::mem::zeroed();
        wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
        wc.lpfnWndProc = Some(proc);
        wc.hInstance = hinst;
        wc.lpszClassName = cls.as_ptr();
        RegisterClassExW(&wc);
        let title = gfx::wide("Индикатор автокликера");
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            cls.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            hinst,
            null_mut(),
        );
        Indicator { hwnd, size: 0, on: false, visible: false, pos: (0, 0) }
    }

    fn place(&self, size: i32, margin: i32) -> (i32, i32) {
        unsafe {
            let mut wa: RECT = std::mem::zeroed();
            SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut wa as *mut RECT as _, 0);
            (wa.right - size - margin, wa.bottom - size - margin)
        }
    }

    /// Перерисовать (цвет / размер / позиция). Дёшево, можно звать часто.
    pub unsafe fn update(&mut self, on: bool, visible: bool, scale: f32) {
        if self.hwnd.is_null() {
            return;
        }
        if !visible {
            if self.visible {
                ShowWindow(self.hwnd, SW_HIDE);
                self.visible = false;
            }
            return;
        }
        let size = (30.0 * scale).round() as i32;
        let margin = (10.0 * scale).round() as i32;
        let pos = self.place(size, margin);
        if self.visible && self.on == on && self.size == size && self.pos == pos {
            SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            return;
        }
        self.on = on;
        self.size = size;
        self.pos = pos;

        let color = if on { gfx::RED } else { gfx::GREEN };
        let pixels = gfx::dot_pixels(size, color);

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
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u32, pixels.len());
            let old = SelectObject(mem, bmp);
            let dst = POINT { x: pos.0, y: pos.1 };
            let sz = SIZE { cx: size, cy: size };
            let src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(self.hwnd, screen, &dst, &sz, mem, &src, 0, &blend, ULW_ALPHA);
            SelectObject(mem, old);
            DeleteObject(bmp);
        }
        DeleteDC(mem);
        ReleaseDC(null_mut(), screen);

        if !self.visible {
            ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            self.visible = true;
        }
        SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}
