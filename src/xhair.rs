//! Свой прицел поверх игры: точка / крест / круг со свечением или своя картинка (PNG/JPG, хоть фото).
//! Это отдельное прозрачное окно поверх экрана (как Crosshair X) — в игру ничего не внедряется,
//! клики проходят насквозь. Работает в оконном / «оконном без рамки» режиме игры.

use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{HWND, POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::gfx::{self, Img};

pub const STYLE_NAMES: [&str; 5] = ["Выкл", "Точка", "Крест", "Круг", "Картинка…"];
pub const STYLE_IMAGE: u8 = 4;
pub const COLOR_NAMES: [&str; 6] = ["Красный", "Зелёный", "Белый", "Голубой", "Жёлтый", "Розовый"];
const COLORS: [(f32, f32, f32); 6] = [
    (255.0, 58.0, 58.0),
    (60.0, 255.0, 120.0),
    (255.0, 255.0, 255.0),
    (70.0, 220.0, 255.0),
    (255.0, 228.0, 60.0),
    (255.0, 90.0, 220.0),
];
pub const SIZE_NAMES: [&str; 3] = ["S", "M", "L"];

#[derive(Clone, PartialEq)]
pub struct Look {
    pub style: u8,
    pub color: u8,
    pub size: u8,
    /// версия своей картинки (меняется при выборе нового файла)
    pub img_ver: u32,
}

/// Сторона квадрата прицела в пикселях.
pub fn side(look: &Look, scale: f32) -> i32 {
    let base = if look.style == STYLE_IMAGE { [72.0, 140.0, 240.0] } else { [30.0, 46.0, 70.0] };
    (base[look.size.min(2) as usize] * scale).round() as i32
}

/// Картинка прицела (обычный RGBA, не premultiplied).
pub fn render(look: &Look, scale: f32, custom: Option<&Img>) -> Img {
    let n = side(look, scale).max(4);
    if look.style == STYLE_IMAGE {
        return match custom {
            Some(img) => img.fit(n, n),
            None => Img::default(),
        };
    }
    let (cr, cg, cb) = COLORS[look.color.min(5) as usize];
    let c = n as f32 / 2.0;
    let k = n as f32 / 46.0; // масштаб относительно размера M
    let t = (2.2 * k).max(1.6); // толщина линий
    let glow_r = 5.0 * k + 2.0;
    let mut px = vec![0u32; (n * n) as usize];
    for y in 0..n {
        for x in 0..n {
            let fx = x as f32 + 0.5 - c;
            let fy = y as f32 + 0.5 - c;
            let dist = (fx * fx + fy * fy).sqrt();
            // расстояние до фигуры (<0 — внутри)
            let d = match look.style {
                1 => dist - 3.2 * k,
                2 => {
                    let (ax, ay) = (fx.abs(), fy.abs());
                    let (gap, len) = (4.0 * k, 13.0 * k);
                    let hx = ax.clamp(gap, len);
                    let dh = ((ax - hx).powi(2) + ay * ay).sqrt() - t / 2.0;
                    let vy = ay.clamp(gap, len);
                    let dv = ((ay - vy).powi(2) + ax * ax).sqrt() - t / 2.0;
                    dh.min(dv).min(dist - 1.3 * k)
                }
                _ => ((dist - 12.0 * k).abs() - t / 2.0).min(dist - 1.8 * k),
            };
            // слои снизу вверх: цветное свечение, тёмная обводка, сама фигура
            let mut a = 0.0f32;
            let (mut r, mut g, mut b) = (0.0f32, 0.0f32, 0.0f32);
            let mut over = |la: f32, lr: f32, lg: f32, lb: f32| {
                if la <= 0.0 {
                    return;
                }
                let na = la + a * (1.0 - la);
                r = (lr * la + r * a * (1.0 - la)) / na;
                g = (lg * la + g * a * (1.0 - la)) / na;
                b = (lb * la + b * a * (1.0 - la)) / na;
                a = na;
            };
            if d > 0.0 && d < glow_r {
                let q = 1.0 - d / glow_r;
                over(q * q * 0.55, cr, cg, cb);
            }
            over((1.6 - d).clamp(0.0, 1.0) * 0.7, 0.0, 0.0, 0.0);
            over((0.5 - d).clamp(0.0, 1.0), cr, cg, cb);
            let a8 = (a * 255.0).round().clamp(0.0, 255.0) as u32;
            px[(y * n + x) as usize] = a8 << 24 | (b as u32).min(255) << 16 | (g as u32).min(255) << 8 | (r as u32).min(255);
        }
    }
    Img { w: n, h: n, px }
}

pub struct Crosshair {
    hwnd: HWND,
    shown: bool,
    key: Option<(Look, i32, (i32, i32, i32, i32))>,
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    if m == WM_NCHITTEST {
        return HTTRANSPARENT as isize;
    }
    DefWindowProcW(h, m, w, l)
}

fn monitor_rect() -> RECT {
    unsafe {
        let fg = GetForegroundWindow();
        let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTOPRIMARY);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(mon, &mut mi);
        mi.rcMonitor
    }
}

impl Crosshair {
    pub unsafe fn new(hinst: windows_sys::Win32::Foundation::HINSTANCE) -> Crosshair {
        let cls = gfx::wide("AutoClickerCrosshair");
        let mut wc: WNDCLASSEXW = std::mem::zeroed();
        wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
        wc.lpfnWndProc = Some(proc);
        wc.hInstance = hinst;
        wc.lpszClassName = cls.as_ptr();
        RegisterClassExW(&wc);
        let title = gfx::wide("Прицел автокликера");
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
        Crosshair { hwnd, shown: false, key: None }
    }

    pub fn visible(&self) -> bool {
        self.shown
    }

    /// Показать / спрятать / перерисовать. Дёшево, если ничего не поменялось.
    pub unsafe fn update(&mut self, look: &Look, scale: f32, custom: Option<&Img>, want: bool) {
        if self.hwnd.is_null() {
            return;
        }
        let want = want && look.style != 0 && (look.style != STYLE_IMAGE || custom.is_some());
        if !want {
            if self.shown {
                ShowWindow(self.hwnd, SW_HIDE);
                self.shown = false;
            }
            return;
        }
        let mr = monitor_rect();
        let n = side(look, scale);
        let key = (look.clone(), n, (mr.left, mr.top, mr.right, mr.bottom));
        if self.key.as_ref() != Some(&key) {
            let img = render(look, scale, custom);
            if img.w > 0 {
                let x = (mr.left + mr.right) / 2 - img.w / 2;
                let y = (mr.top + mr.bottom) / 2 - img.h / 2;
                self.push(&img, x, y);
            }
            self.key = Some(key);
        }
        if !self.shown {
            ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            self.shown = true;
        }
    }

    /// Поднять над окном игры (игры иногда встают поверх «поверх всех»).
    pub unsafe fn keep_on_top(&self) {
        if self.shown {
            SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    pub(crate) unsafe fn push(&self, img: &Img, x: i32, y: i32) {
        // premultiplied BGRA для UpdateLayeredWindow
        let px: Vec<u32> = img
            .px
            .iter()
            .map(|&s| {
                let a = s >> 24;
                let r = (s & 0xFF) * a / 255;
                let g = ((s >> 8) & 0xFF) * a / 255;
                let b = ((s >> 16) & 0xFF) * a / 255;
                a << 24 | r << 16 | g << 8 | b
            })
            .collect();
        let screen = GetDC(null_mut());
        let mem = CreateCompatibleDC(screen);
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = img.w;
        bi.bmiHeader.biHeight = -img.h;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut core::ffi::c_void = null_mut();
        let bmp = CreateDIBSection(mem, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if !bmp.is_null() && !bits.is_null() {
            std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut u32, px.len());
            let old = SelectObject(mem, bmp);
            let dst = POINT { x, y };
            let sz = SIZE { cx: img.w, cy: img.h };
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
        SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

/// Диалог «выбрать картинку» → (путь, картинка).
pub unsafe fn pick_image(owner: HWND) -> Option<(String, Img)> {
    let path = pick_file(owner, "Картинки (PNG, JPG)\0*.png;*.jpg;*.jpeg\0Все файлы\0*.*\0\0", "Картинка для прицела")?;
    let img = load_image(&path)?;
    Some((path, img))
}

/// Диалог «выбрать файл» → путь. `filter` — как у Windows: "Имя\0*.ext\0…\0\0".
pub unsafe fn pick_file(owner: HWND, filter: &str, title: &str) -> Option<String> {
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let filter: Vec<u16> = filter.encode_utf16().collect();
    let title = gfx::wide(title);
    let mut file = [0u16; 1024];
    let mut ofn: OPENFILENAMEW = std::mem::zeroed();
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = file.as_mut_ptr();
    ofn.nMaxFile = file.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
    if GetOpenFileNameW(&mut ofn) == 0 {
        return None;
    }
    let n = file.iter().position(|&c| c == 0).unwrap_or(file.len());
    Some(String::from_utf16_lossy(&file[..n]))
}

/// Загрузить PNG/JPG и сразу уменьшить до разумного размера (большие фото — до 512 px).
pub fn load_image(path: &str) -> Option<Img> {
    let bytes = std::fs::read(path).ok()?;
    let img = crate::rbxinfo::decode_image(&bytes)?;
    Some(if img.w > 512 || img.h > 512 { img.fit(512, 512) } else { img })
}
