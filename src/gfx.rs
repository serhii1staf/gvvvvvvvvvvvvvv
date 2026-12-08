//! Рисование: бумажная фактура, «бумажные» карточки, текст. Только GDI.

use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::*;

pub const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

// ---- палитра «бумага / картон / чернила»: светлая и тёмная тема ----
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// Тёмная тема включена.
pub static DARK: AtomicBool = AtomicBool::new(false);

pub fn dark() -> bool {
    DARK.load(Relaxed)
}

macro_rules! themed {
    ($($(#[$m:meta])* $name:ident = $light:expr, $dark:expr;)*) => {
        $(
            $(#[$m])*
            #[allow(non_snake_case)]
            #[inline]
            pub fn $name() -> u32 {
                if dark() { $dark } else { $light }
            }
        )*
    };
}

themed! {
    INK = rgb(43, 31, 68), rgb(243, 237, 255);
    INK2 = rgb(99, 84, 135), rgb(201, 189, 232);
    INK3 = rgb(134, 119, 168), rgb(157, 143, 198);
    CARD = rgb(224, 209, 240), rgb(59, 47, 85);
    CARD_HOVER = rgb(236, 224, 249), rgb(72, 57, 102);
    /// неактивная карточка
    CARD_OFF = rgb(210, 198, 228), rgb(47, 37, 69);
    SHADOW = rgb(83, 57, 118), rgb(13, 8, 26);
    LINE = rgb(244, 235, 252), rgb(114, 94, 159);
    /// выбранный вариант: розовая / фиолетовая «конфетка»
    SEL = rgb(224, 56, 122), rgb(150, 99, 255);
    SEL_HOVER = rgb(204, 37, 103), rgb(134, 79, 241);
    SEL_TEXT = rgb(255, 255, 255), rgb(255, 255, 255);
    SEL_SUB = rgb(252, 207, 227), rgb(228, 215, 255);
    KRAFT_INK = rgb(255, 255, 255), rgb(246, 241, 255);
    KRAFT_SUB = rgb(255, 210, 234), rgb(211, 193, 255);
    /// цвет свечения выбранного / активного
    GLOW = rgb(244, 114, 182), rgb(192, 132, 252);
}


pub const RED: u32 = rgb(226, 45, 73);
pub const RED_HOVER: u32 = rgb(193, 29, 56);
pub const GREEN: u32 = rgb(47, 171, 100);
pub const GREEN_HOVER: u32 = rgb(36, 148, 82);
/// «включено, но здесь не работает» (не та программа / виден курсор)
pub const AMBER: u32 = rgb(245, 179, 59);
/// радиус скругления стеклянных карточек
pub const RADIUS: i32 = 13;

// ---------------- свечение и картинки (прямо в пикселях буфера) ----------------

/// Буфер кадра: пиксели 0x00RRGGBB, сверху вниз.
pub struct Px<'a> {
    pub p: &'a mut [u32],
    pub w: i32,
    pub h: i32,
}

#[inline]
fn blend(dst: u32, r: f32, g: f32, b: f32, a: f32) -> u32 {
    let dr = ((dst >> 16) & 0xFF) as f32;
    let dg = ((dst >> 8) & 0xFF) as f32;
    let db = (dst & 0xFF) as f32;
    let mix = |d: f32, s: f32| (d + (s - d) * a).clamp(0.0, 255.0) as u32;
    mix(dr, r) << 16 | mix(dg, g) << 8 | mix(db, b)
}

impl Px<'_> {
    /// Мягкое свечение вокруг прямоугольника (внутрь не рисуем — там карточка).
    /// `bg` — чистый фон: если задан, свечение ложится только на него (текст и карточки рядом не трогает).
    pub fn glow(&mut self, r: &RECT, rad: i32, color: u32, strength: f32, bg: Option<&[u32]>) {
        if rad <= 0 || strength <= 0.0 {
            return;
        }
        let (cr, cg, cb) = ((color & 0xFF) as f32, ((color >> 8) & 0xFF) as f32, ((color >> 16) & 0xFF) as f32);
        let x0 = (r.left - rad).max(0);
        let x1 = (r.right + rad).min(self.w);
        let y0 = (r.top - rad).max(0);
        let y1 = (r.bottom + rad).min(self.h);
        let radf = rad as f32;
        for y in y0..y1 {
            let dy = if y < r.top { r.top - y } else if y >= r.bottom { y - r.bottom + 1 } else { 0 };
            let row = (y * self.w) as usize;
            for x in x0..x1 {
                let dx = if x < r.left { r.left - x } else if x >= r.right { x - r.right + 1 } else { 0 };
                if dx == 0 && dy == 0 {
                    continue;
                }
                let d = ((dx * dx + dy * dy) as f32).sqrt();
                if d >= radf {
                    continue;
                }
                let t = 1.0 - d / radf;
                let a = strength * t * t;
                let i = row + x as usize;
                if let Some(bg) = bg {
                    if bg.get(i).map_or(true, |b| (b ^ self.p[i]) & 0xFF_FFFF != 0) {
                        continue;
                    }
                }
                self.p[i] = blend(self.p[i], cr, cg, cb, a);
            }
        }
    }

    /// Нарисовать картинку (RGBA, уже нужного размера) в точке; круглая — с мягким краем.
    pub fn image(&mut self, img: &Img, x: i32, y: i32, round: bool) {
        let rad = img.w.min(img.h) as f32 / 2.0;
        let (cx, cy) = (img.w as f32 / 2.0, img.h as f32 / 2.0);
        for iy in 0..img.h {
            let ty = y + iy;
            if ty < 0 || ty >= self.h {
                continue;
            }
            for ix in 0..img.w {
                let tx = x + ix;
                if tx < 0 || tx >= self.w {
                    continue;
                }
                let s = img.px[(iy * img.w + ix) as usize];
                let mut a = ((s >> 24) & 0xFF) as f32 / 255.0;
                if round {
                    let d = ((ix as f32 + 0.5 - cx).powi(2) + (iy as f32 + 0.5 - cy).powi(2)).sqrt();
                    a *= (rad - d + 0.5).clamp(0.0, 1.0);
                }
                if a <= 0.0 {
                    continue;
                }
                let i = (ty * self.w + tx) as usize;
                self.p[i] = blend(self.p[i], (s & 0xFF) as f32, ((s >> 8) & 0xFF) as f32, ((s >> 16) & 0xFF) as f32, a);
            }
        }
    }
}

/// Картинка RGBA: пиксель = A<<24 | B<<16 | G<<8 | R.
#[derive(Clone, Default)]
pub struct Img {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u32>,
}

impl Img {
    /// Из байт RGBA.
    pub fn from_rgba(w: i32, h: i32, rgba: &[u8]) -> Img {
        let px = rgba
            .chunks_exact(4)
            .map(|c| (c[3] as u32) << 24 | (c[2] as u32) << 16 | (c[1] as u32) << 8 | c[0] as u32)
            .collect();
        Img { w, h, px }
    }

    /// Уменьшить/увеличить, вписав в tw×th (с сохранением пропорций, усреднение по площади).
    pub fn fit(&self, tw: i32, th: i32) -> Img {
        if self.w <= 0 || self.h <= 0 || tw <= 0 || th <= 0 {
            return Img::default();
        }
        let k = (tw as f32 / self.w as f32).min(th as f32 / self.h as f32);
        let nw = ((self.w as f32 * k).round() as i32).max(1);
        let nh = ((self.h as f32 * k).round() as i32).max(1);
        let mut px = vec![0u32; (nw * nh) as usize];
        let sx = self.w as f32 / nw as f32;
        let sy = self.h as f32 / nh as f32;
        for y in 0..nh {
            let ya = (y as f32 * sy) as i32;
            let yb = (((y + 1) as f32 * sy).ceil() as i32).clamp(ya + 1, self.h);
            for x in 0..nw {
                let xa = (x as f32 * sx) as i32;
                let xb = (((x + 1) as f32 * sx).ceil() as i32).clamp(xa + 1, self.w);
                let (mut r, mut g, mut b, mut a, mut n) = (0u32, 0u32, 0u32, 0u32, 0u32);
                for yy in ya..yb {
                    for xx in xa..xb {
                        let s = self.px[(yy * self.w + xx) as usize];
                        let al = s >> 24;
                        // premultiplied-усреднение, чтобы прозрачные края не темнели
                        r += (s & 0xFF) * al;
                        g += ((s >> 8) & 0xFF) * al;
                        b += ((s >> 16) & 0xFF) * al;
                        a += al;
                        n += 1;
                    }
                }
                let v = if a == 0 {
                    0
                } else {
                    ((a / n) << 24) | ((b / a) << 16) | ((g / a) << 8) | (r / a)
                };
                px[(y * nw + x) as usize] = v;
            }
        }
        Img { w: nw, h: nh, px }
    }
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn rect(l: i32, t: i32, r: i32, b: i32) -> RECT {
    RECT { left: l, top: t, right: r, bottom: b }
}

pub fn contains(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

pub unsafe fn fill(hdc: HDC, r: &RECT, c: u32) {
    let b = CreateSolidBrush(c);
    FillRect(hdc, r, b);
    DeleteObject(b);
}

pub unsafe fn frame(hdc: HDC, r: &RECT, c: u32, w: i32) {
    let b = CreateSolidBrush(c);
    for i in 0..w.max(1) {
        let rr = rect(r.left + i, r.top + i, r.right - i, r.bottom - i);
        FrameRect(hdc, &rr, b);
    }
    DeleteObject(b);
}

/// Пунктирная рамка (как линия отреза на билете).
pub unsafe fn dashed(hdc: HDC, r: &RECT, c: u32) {
    let pen = CreatePen(PS_DOT, 1, c);
    let op = SelectObject(hdc, pen);
    let ob = SelectObject(hdc, GetStockObject(NULL_BRUSH));
    SetBkMode(hdc, TRANSPARENT as _);
    Rectangle(hdc, r.left, r.top, r.right, r.bottom);
    SelectObject(hdc, op);
    SelectObject(hdc, ob);
    DeleteObject(pen);
}

pub unsafe fn hline_dotted(hdc: HDC, x1: i32, x2: i32, y: i32, c: u32, step: i32) {
    let mut x = x1;
    while x < x2 {
        SetPixel(hdc, x, y, c);
        x += step.max(2);
    }
}

// ---------------- стеклянные панели (AA, с альфой) ----------------

/// Знаковое расстояние до скруглённого прямоугольника (отрицательное — внутри).
#[inline]
fn sd_round(px: f32, py: f32, x: f32, y: f32, w: f32, h: f32, rad: f32) -> f32 {
    let cx = x + w * 0.5;
    let cy = y + h * 0.5;
    let qx = (px - cx).abs() - (w * 0.5 - rad);
    let qy = (py - cy).abs() - (h * 0.5 - rad);
    let ax = qx.max(0.0);
    let ay = qy.max(0.0);
    (ax * ax + ay * ay).sqrt() + qx.max(qy).min(0.0) - rad
}

/// Артефакт кэша панелей (на поток — рисуем GDI всегда из одного потока).
struct Panel {
    key: (i32, i32, i32, u32, u32, u32), // w, h, rad, tint, alpha*100, hi*100
    mem: windows_sys::Win32::Graphics::Gdi::HDC,
    bmp: windows_sys::Win32::Graphics::Gdi::HBITMAP,
    old: windows_sys::Win32::Graphics::Gdi::HGDIOBJ,
}

thread_local! {
    static PANEL: std::cell::RefCell<Option<Panel>> = const { std::cell::RefCell::new(None) };
}

/// Стеклянная панель: вертикальный градиент (сверху светлее), тонкая светлая окантовка,
/// всё с альфа-смешиванием поверх фона. rad — радиус скругления; alpha/hi — в 0..1.
pub unsafe fn glass(hdc: HDC, r: &RECT, rad: i32, tint: u32, alpha: f32, hi: f32) {
    let w = (r.right - r.left).max(1);
    let h = (r.bottom - r.top).max(1);
    let rad = rad.max(1).min(w / 2).min(h / 2);
    let a_q = (alpha * 100.0).round() as u32;
    let h_q = (hi * 100.0).round() as u32;
    let key = (w, h, rad, tint, a_q, h_q);
    PANEL.with(|cell| {
        let mut slot = cell.borrow_mut();
        let ok_key = matches!(slot.as_ref(), Some(p) if p.key == key);
        if !ok_key {
            // пересоздать/перерисовать панель
            if let Some(p) = slot.take() {
                SelectObject(p.mem, p.old);
                DeleteObject(p.bmp);
                DeleteDC(p.mem);
            }
            let screen = GetDC(null_mut());
            let mem = CreateCompatibleDC(screen);
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut core::ffi::c_void = null_mut();
            let bmp = CreateDIBSection(screen, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            ReleaseDC(null_mut(), screen);
            if bmp.is_null() || bits.is_null() {
                if !mem.is_null() {
                    DeleteDC(mem);
                }
                return;
            }
            let n = (w * h) as usize;
            let buf = std::slice::from_raw_parts_mut(bits as *mut u32, n);
            let (tr, tg, tb) = (((tint >> 16) & 0xFF) as f32, ((tint >> 8) & 0xFF) as f32, (tint & 0xFF) as f32);
            for y in 0..h {
                let ty = y as f32 + 0.5;
                let t = ty / h as f32;
                // градиент: сверху плотнее и светлее
                let a = (alpha * (1.22 - 0.44 * t)).clamp(0.0, 0.96);
                let sheen = (1.0 - t * 2.6).clamp(0.0, 1.0) * 0.22;
                for x in 0..w {
                    let d = sd_round(x as f32 + 0.5, ty, 0.0, 0.0, w as f32, h as f32, rad as f32);
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    if cov <= 0.0 {
                        buf[(y * w + x) as usize] = 0;
                        continue;
                    }
                    // окантовка: линия ~1.3 px внутри края
                    let in_d = -d;
                    let edge = if in_d < 1.3 { (1.0 - (in_d.max(0.0)) / 1.3).clamp(0.0, 1.0) * hi } else { 0.0 };
                    let mix = |b: f32| {
                        let e = b + (255.0 - b) * (sheen * 0.6 + edge * 0.75);
                        e.clamp(0.0, 255.0)
                    };
                    let (cr, cg, cb) = (mix(tr), mix(tg), mix(tb));
                    let aa = (a + edge * hi * 0.4).min(1.0) * cov;
                    let to = |v: f32| v.round().clamp(0.0, 255.0) as u32;
                    buf[(y * w + x) as usize] = to(aa * 255.0) << 24 | to(cr * aa) << 16 | to(cg * aa) << 8 | to(cb * aa);
                }
            }
            let old = SelectObject(mem, bmp);
            *slot = Some(Panel { key, mem, bmp, old });
        }
        if let Some(p) = slot.as_ref() {
            let bf = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            AlphaBlend(hdc, r.left, r.top, w, h, p.mem, 0, 0, w, h, bf);
        }
    });
}

/// Стеклянная карточка: под матовую подсветку подложка с альфой, без жёсткой тени.
/// Темнее заливка → плотнее стекло, чтобы текст оставался читаемым.
pub unsafe fn card(hdc: HDC, r: &RECT, fill_c: u32, border: u32, sh: i32) {
    let _ = (border, sh);
    let mx = ((fill_c >> 16) & 0xFF).max((fill_c >> 8) & 0xFF).max(fill_c & 0xFF);
    let alpha = if mx > 200 { 0.66 } else if mx > 120 { 0.8 } else { 0.88 };
    glass(hdc, r, RADIUS, fill_c, alpha, 0.55);
}

pub unsafe fn disc(hdc: HDC, cx: i32, cy: i32, rad: i32, c: u32, border: u32) {
    let b = CreateSolidBrush(c);
    let pen = CreatePen(PS_SOLID, 1, border);
    let ob = SelectObject(hdc, b);
    let op = SelectObject(hdc, pen);
    Ellipse(hdc, cx - rad, cy - rad, cx + rad + 1, cy + rad + 1);
    SelectObject(hdc, ob);
    SelectObject(hdc, op);
    DeleteObject(b);
    DeleteObject(pen);
}

pub unsafe fn check_mark(hdc: HDC, r: &RECT, c: u32, w: i32) {
    let pen = CreatePen(PS_SOLID, w, c);
    let op = SelectObject(hdc, pen);
    let wd = r.right - r.left;
    let ht = r.bottom - r.top;
    let pts = [
        POINT { x: r.left + wd * 22 / 100, y: r.top + ht * 52 / 100 },
        POINT { x: r.left + wd * 42 / 100, y: r.top + ht * 72 / 100 },
        POINT { x: r.left + wd * 78 / 100, y: r.top + ht * 30 / 100 },
    ];
    Polyline(hdc, pts.as_ptr(), 3);
    SelectObject(hdc, op);
    DeleteObject(pen);
}

pub unsafe fn text(hdc: HDC, s: &str, r: &RECT, font: HFONT, color: u32, flags: u32) {
    text_ex(hdc, s, r, font, color, flags, 0)
}

pub unsafe fn text_ex(hdc: HDC, s: &str, r: &RECT, font: HFONT, color: u32, flags: u32, extra: i32) {
    let w: Vec<u16> = s.encode_utf16().collect();
    if w.is_empty() {
        // пустую строку не рисуем: DrawTextW с пустым буфером и DT_END_ELLIPSIS роняет user32
        return;
    }
    let of = SelectObject(hdc, font);
    SetTextColor(hdc, color);
    SetBkMode(hdc, TRANSPARENT as _);
    let mut rc = *r;
    let mut flags = flags;
    if extra != 0 && flags & DT_CENTER != 0 && flags & DT_SINGLELINE != 0 && !w.is_empty() {
        // DrawText центрирует без учёта межбуквенного интервала — текст уезжает вправо.
        // Считаем ширину сами (интервал между буквами, без хвоста после последней).
        let mut sz: windows_sys::Win32::Foundation::SIZE = std::mem::zeroed();
        SetTextCharacterExtra(hdc, 0);
        GetTextExtentPoint32W(hdc, w.as_ptr(), w.len() as i32, &mut sz);
        let n = s.chars().count() as i32;
        let total = sz.cx + extra * (n - 1);
        rc.left = (r.left + r.right) / 2 - total / 2;
        rc.right = rc.left + total + extra + 4;
        flags &= !DT_CENTER;
    }
    SetTextCharacterExtra(hdc, extra);
    DrawTextW(hdc, w.as_ptr(), w.len() as i32, &mut rc, flags | DT_NOPREFIX);
    SetTextCharacterExtra(hdc, 0);
    SelectObject(hdc, of);
}

/// Текст ЗАГЛАВНЫМИ ровно по центру прямоугольника — по высоте самих букв, а не строки шрифта.
pub unsafe fn text_caps(hdc: HDC, s: &str, r: &RECT, font: HFONT, color: u32, extra: i32) {
    let w: Vec<u16> = s.encode_utf16().collect();
    if w.is_empty() {
        return;
    }
    let of = SelectObject(hdc, font);
    SetTextColor(hdc, color);
    SetBkMode(hdc, TRANSPARENT as _);
    let mut tm: TEXTMETRICW = std::mem::zeroed();
    GetTextMetricsW(hdc, &mut tm);
    let mut sz: windows_sys::Win32::Foundation::SIZE = std::mem::zeroed();
    SetTextCharacterExtra(hdc, 0);
    GetTextExtentPoint32W(hdc, w.as_ptr(), w.len() as i32, &mut sz);
    let n = s.chars().count() as i32;
    let mut extra = extra;
    // не влезает с разрядкой — без разрядки
    if sz.cx + extra * (n - 1) > (r.right - r.left) - (r.bottom - r.top) / 3 {
        extra = 0;
    }
    let total = sz.cx + extra * (n - 1);
    let em = (tm.tmHeight - tm.tmInternalLeading) as f32;
    let cap = em * 0.70;
    let cy = (r.top + r.bottom) as f32 / 2.0;
    let x = (r.left + r.right) / 2 - total / 2;
    let y = (cy + cap / 2.0 - tm.tmAscent as f32).round() as i32;
    SetTextCharacterExtra(hdc, extra);
    TextOutW(hdc, x, y, w.as_ptr(), w.len() as i32);
    SetTextCharacterExtra(hdc, 0);
    SelectObject(hdc, of);
}

pub unsafe fn text_width(hdc: HDC, s: &str, font: HFONT) -> i32 {
    let w: Vec<u16> = s.encode_utf16().collect();
    if w.is_empty() {
        return 0;
    }
    let of = SelectObject(hdc, font);
    let mut rc = rect(0, 0, 10000, 1000);
    DrawTextW(hdc, w.as_ptr(), w.len() as i32, &mut rc, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
    SelectObject(hdc, of);
    rc.right - rc.left
}

pub unsafe fn font(px: i32, weight: i32, italic: bool, face: &str) -> HFONT {
    let f = wide(face);
    CreateFontW(
        -px,
        0,
        0,
        0,
        weight,
        italic as u32,
        0,
        0,
        DEFAULT_CHARSET as u32,
        OUT_DEFAULT_PRECIS as u32,
        CLIP_DEFAULT_PRECIS as u32,
        CLEARTYPE_QUALITY as u32,
        (DEFAULT_PITCH as u32) | (FF_DONTCARE as u32),
        f.as_ptr(),
    )
}

pub unsafe fn blit_pixels(hdc: HDC, x: i32, y: i32, w: i32, h: i32, px: &[u32]) {
    let mut bi: BITMAPINFO = std::mem::zeroed();
    bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = w;
    bi.bmiHeader.biHeight = -h; // сверху вниз
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB;
    StretchDIBits(hdc, x, y, w, h, 0, 0, w, h, px.as_ptr() as _, &bi, DIB_RGB_COLORS, SRCCOPY);
}

// ---------------- фон окна: арт с горами и стеклянная панель ----------------

/// Декодированная картинка фона (один раз): пиксели 0x00RRGGBB.
static BG: std::sync::OnceLock<(usize, usize, Vec<u32>)> = std::sync::OnceLock::new();

/// Размер JPEG из заголовка (SOF), чтобы не полагаться на API декодера.
fn jpeg_dimensions(data: &[u8]) -> Option<(usize, usize)> {
    let mut i = 2usize; // FFD8
    while i + 9 < data.len() {
        if data[i] != 0xFF {
            i += 1;
            continue;
        }
        let m = data[i + 1];
        if m == 0xC0 || m == 0xC1 || m == 0xC2 {
            let h = ((data[i + 5] as usize) << 8) | data[i + 6] as usize;
            let w = ((data[i + 7] as usize) << 8) | data[i + 8] as usize;
            return Some((w, h));
        }
        if m == 0xD8 || m == 0x01 || (0xD0..=0xD7).contains(&m) {
            i += 2;
            continue;
        }
        let ln = ((data[i + 2] as usize) << 8) | data[i + 3] as usize;
        if ln < 2 {
            return None;
        }
        i += 2 + ln;
    }
    None
}

fn bg_art() -> Option<&'static (usize, usize, Vec<u32>)> {
    let art = BG.get_or_init(|| {
        let data: &[u8] = include_bytes!("../assets/bg.jpg");
        let (w, h) = jpeg_dimensions(data).unwrap_or((0, 0));
        let mut out: Vec<u32> = Vec::new();
        if w > 0 && h > 0 {
            let mut dec = jpeg_decoder::Decoder::new(data);
            if let Ok(px) = dec.decode() {
                if px.len() == w * h * 3 {
                    for c in px.chunks_exact(3) {
                        out.push(rgb(c[0], c[1], c[2]));
                    }
                } else if px.len() == w * h {
                    for &v in &px {
                        out.push(rgb(v, v, v));
                    }
                } else if px.len() == w * h * 4 {
                    for c in px.chunks_exact(4) {
                        out.push(rgb(c[0], c[1], c[2]));
                    }
                }
            }
        }
        (w, h, out)
    });
    if art.0 > 0 && art.2.len() == art.0 * art.1 {
        Some(art)
    } else {
        None
    }
}

/// Залить область скруглённым прямоугольником с вертикальным градиентом альфы (в буфере фона).
#[allow(clippy::too_many_arguments)]
fn paint_round(
    out: &mut [u32],
    stride: i32,
    r: (i32, i32, i32, i32),
    rad: i32,
    col: (f32, f32, f32),
    a_top: f32,
    a_bot: f32,
    border: Option<((f32, f32, f32), f32)>,
) {
    let (x0, y0, x1, y1) = (r.0.max(0), r.1.max(0), r.2.min(stride - 1), r.3.min((out.len() / stride as usize) as i32 - 1));
    let w = (r.2 - r.0) as f32;
    let h = (r.3 - r.1) as f32;
    for y in y0..y1 {
        let t = (y - r.1) as f32 / h.max(1.0);
        let a = a_top + (a_bot - a_top) * t;
        for x in x0..x1 {
            let d = sd_round(x as f32 + 0.5, y as f32 + 0.5, r.0 as f32, r.1 as f32, w, h, rad as f32);
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            let i = (y * stride + x) as usize;
            out[i] = blend(out[i], col.0, col.1, col.2, a * cov);
            if let Some((bc, ba)) = border {
                let in_d = -d;
                if in_d < 1.4 {
                    let edge = (1.0 - in_d.max(0.0) / 1.4).clamp(0.0, 1.0) * ba;
                    out[i] = blend(out[i], bc.0, bc.1, bc.2, edge * cov);
                }
            }
        }
    }
}

/// Фон окна: сгенерированный арт (горы и озеро на закате), поверх — затемнения для читаемости,
/// боковая «стеклянная» панель навигации и подпись в углу. Кэшируется по размеру (см. paint).
pub fn background_texture(w: i32, h: i32, panel: (i32, i32, i32, i32)) -> Vec<u32> {
    let (w, h) = (w.max(1), h.max(1));
    let mut out = vec![0u32; (w * h) as usize];

    if let Some((bw, bh, art)) = bg_art() {
        let (bw, bh) = (*bw as i32, *bh as i32);
        // cover: масштабируем так, чтобы заполнить кадр, центрируем
        let k = (w as f32 / bw as f32).max(h as f32 / bh as f32);
        let sw = w as f32 / k;
        let sh = h as f32 / k;
        let ox = (bw as f32 - sw) * 0.5;
        let oy = (bh as f32 - sh) * 0.5;
        let sample = |fx: f32, fy: f32| -> (f32, f32, f32) {
            let fx = fx.clamp(0.0, bw as f32 - 1.001);
            let fy = fy.clamp(0.0, bh as f32 - 1.001);
            let (x0, y0) = (fx as i32, fy as i32);
            let (x1, y1) = ((x0 + 1).min(bw - 1), (y0 + 1).min(bh - 1));
            let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
            let px_at = |x: i32, y: i32| -> (f32, f32, f32) {
                let c = art[(y * bw + x) as usize];
                (((c >> 16) & 0xFF) as f32, ((c >> 8) & 0xFF) as f32, (c & 0xFF) as f32)
            };
            let (r00, g00, b00) = px_at(x0, y0);
            let (r10, g10, b10) = px_at(x1, y0);
            let (r01, g01, b01) = px_at(x0, y1);
            let (r11, g11, b11) = px_at(x1, y1);
            let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
            (
                lerp(lerp(r00, r10, tx), lerp(r01, r11, tx), ty),
                lerp(lerp(g00, g10, tx), lerp(g01, g11, tx), ty),
                lerp(lerp(b00, b10, tx), lerp(b01, b11, tx), ty),
            )
        };
        for y in 0..h {
            let fy = oy + (y as f32 + 0.5) / k;
            for x in 0..w {
                let fx = ox + (x as f32 + 0.5) / k;
                let (r, g, b) = sample(fx, fy);
                // мягкое затемнение всего кадра — чтоб стекло «читалось»
                let dim = 0.82;
                let i = (y * w + x) as usize;
                out[i] = rgb((r * dim) as u8, (g * dim) as u8, (b * dim) as u8);
            }
        }
    } else {
        // запасной градиент, если картинка не прочиталась
        let (top, bot) = if dark() { ((52, 32, 84), (16, 10, 30)) } else { ((152, 92, 158), (64, 34, 96)) };
        for y in 0..h {
            let t = y as f32 / h.max(1) as f32;
            let c = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t) as u8;
            let v = rgb(c(top.0, bot.0), c(top.1, bot.1), c(top.2, bot.2));
            for x in 0..w {
                out[(y * w + x) as usize] = v;
            }
        }
    }

    // затемнение верхней полосы (под заголовок) и нижней (под подвал)
    let top_fade = (h as f32 * 0.16) as i32;
    for y in 0..h {
        let a_top = (1.0 - y as f32 / top_fade.max(1) as f32).clamp(0.0, 1.0);
        if a_top > 0.0 {
            let k = 1.0 - 0.34 * a_top;
            for x in 0..w {
                let i = (y * w + x) as usize;
                out[i] = scale_px(out[i], k);
            }
        }
        // нижняя полоса
        let y_from = h - (h as f32 * 0.12) as i32;
        if y >= y_from {
            let t = (y - y_from) as f32 / ((h - y_from).max(1)) as f32;
            let k = 1.0 - 0.38 * t;
            for x in 0..w {
                let i = (y * w + x) as usize;
                out[i] = scale_px(out[i], k);
            }
        }
    }

    // виньетка по углам
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let max_d = (cx * cx + cy * cy).sqrt();
    for y in 0..h {
        for x in 0..w {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let d = (dx * dx + dy * dy).sqrt() / max_d;
            if d > 0.72 {
                let k = 1.0 - (d - 0.72) * 0.55;
                let i = (y * w + x) as usize;
                out[i] = scale_px(out[i], k);
            }
        }
    }

    // боковая «стеклянная» панель (навигация): светлее фона, мягкая окантовка и тень справа
    let dark = dark();
    let (fa, fb, ba, bw_) = if dark {
        (0.82f32, 0.60f32, 0.16f32, 9i32)
    } else {
        (0.80f32, 0.62f32, 0.55f32, 9i32)
    };
    // тень справа от панели
    for x in 0..bw_ {
        let k = (1.0 - x as f32 / bw_ as f32) * 0.16;
        for y in panel.1.max(0)..panel.3.min(h) {
            let xx = panel.2 + x;
            if xx >= 0 && xx < w {
                let i = (y * w + xx) as usize;
                out[i] = scale_px(out[i], 1.0 - k);
            }
        }
    }
    let panel_col = if dark { (32.0, 23.0, 49.0) } else { (255.0, 255.0, 255.0) };
    paint_round(
        &mut out,
        w,
        panel,
        26,
        panel_col,
        fa,
        fb,
        Some(((255.0, 255.0, 255.0), ba)),
    );

    out
}

/// Умножение цвета на коэффициент (сохраняет яркость по каналам).
#[inline]
fn scale_px(c: u32, k: f32) -> u32 {
    let f = |s: u32| (((s & 0xFF) as f32 * k).clamp(0.0, 255.0)) as u32;
    f(c >> 16) << 16 | f(c >> 8) << 8 | f(c)
}

/// Кружок-индикатор: premultiplied BGRA, с мягкой тенью и бликом.
pub fn dot_pixels(size: i32, color: u32) -> Vec<u32> {
    let (r0, g0, b0) = ((color & 0xFF) as f32, ((color >> 8) & 0xFF) as f32, ((color >> 16) & 0xFF) as f32);
    let s = size as f32;
    let cx = s / 2.0;
    let cy = s / 2.0 - s * 0.04;
    let rad = s * 0.36;
    let mut out = vec![0u32; (size * size) as usize];
    for y in 0..size {
        for x in 0..size {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            // тень
            let ds = ((fx - cx).powi(2) + (fy - cy - s * 0.06).powi(2)).sqrt();
            let sh = ((rad + s * 0.12 - ds) / (s * 0.14)).clamp(0.0, 1.0) * 0.35;
            // круг
            let d = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
            let a = (rad - d + 0.5).clamp(0.0, 1.0);
            // ободок темнее
            let rim = ((d - (rad - s * 0.07)) / (s * 0.07)).clamp(0.0, 1.0);
            let mut cr = r0 * (1.0 - rim * 0.35);
            let mut cg = g0 * (1.0 - rim * 0.35);
            let mut cb = b0 * (1.0 - rim * 0.35);
            // блик
            let hx = cx - rad * 0.35;
            let hy = cy - rad * 0.4;
            let dh = ((fx - hx).powi(2) + (fy - hy).powi(2)).sqrt();
            let hl = ((rad * 0.42 - dh) / (rad * 0.42)).clamp(0.0, 1.0) * 0.55;
            cr += (255.0 - cr) * hl;
            cg += (255.0 - cg) * hl;
            cb += (255.0 - cb) * hl;
            // смешиваем круг поверх тени (premultiplied)
            let sa = sh * (1.0 - a);
            let oa = a + sa;
            let pr = cr * a;
            let pg = cg * a;
            let pb = cb * a;
            let to = |v: f32| v.round().clamp(0.0, 255.0) as u32;
            out[(y * size + x) as usize] = to(oa * 255.0) << 24 | to(pr) << 16 | to(pg) << 8 | to(pb);
        }
    }
    out
}

/// Кольцо прицела для круга-зума: premultiplied BGRA, size×size, круг диаметром d по центру.
/// Внутри круга — прозрачно (там картинка лупы), кроме тонкого перекрестия и точки.
pub fn scope_pixels(size: i32, d: i32, crosshair: bool) -> Vec<u32> {
    let mut out = vec![0u32; (size * size) as usize];
    let c = size as f32 / 2.0;
    let r = d as f32 / 2.0;
    let ring = (d as f32 / 70.0).max(3.0); // толщина тёмного кольца
    let line = (d as f32 / 320.0).max(1.2); // толщина линий перекрестия
    let gap = r * 0.10;
    let len = r * 0.62;
    let dot = (d as f32 / 160.0).max(1.8);
    for y in 0..size {
        for x in 0..size {
            let fx = x as f32 + 0.5 - c;
            let fy = y as f32 + 0.5 - c;
            let dist = (fx * fx + fy * fy).sqrt();
            // (alpha, r, g, b) слоями снизу вверх
            let mut a = 0.0f32;
            let (mut cr, mut cg, mut cb) = (0.0f32, 0.0f32, 0.0f32);
            let mut over = |la: f32, lr: f32, lg: f32, lb: f32| {
                if la <= 0.0 {
                    return;
                }
                let na = la + a * (1.0 - la);
                if na > 0.0 {
                    cr = (lr * la + cr * a * (1.0 - la)) / na;
                    cg = (lg * la + cg * a * (1.0 - la)) / na;
                    cb = (lb * la + cb * a * (1.0 - la)) / na;
                }
                a = na;
            };
            // мягкая тень снаружи кольца
            let sh = ((r + ring + 6.0 - dist) / 6.0).clamp(0.0, 1.0) * ((dist - r).max(0.0) / 1.0).clamp(0.0, 1.0);
            over(sh * 0.35, 0.0, 0.0, 0.0);
            // тёмное кольцо (по краю круга, чуть заходит внутрь)
            let inner = r - ring * 0.6;
            let outer = r + ring * 0.4;
            let ra = ((dist - inner + 0.5).clamp(0.0, 1.0)) * ((outer - dist + 0.5).clamp(0.0, 1.0));
            over(ra * 0.95, 22.0, 20.0, 17.0);
            // тонкая светлая окантовка снаружи
            let la = (1.0 - ((dist - (outer + 0.8)).abs() / 0.9)).clamp(0.0, 1.0);
            over(la * 0.55, 243.0, 237.0, 224.0);
            if crosshair && dist < inner {
                let ax = fx.abs();
                let ay = fy.abs();
                // горизонталь
                let h = (line / 2.0 + 0.5 - ay).clamp(0.0, 1.0) * ((ax - gap).clamp(0.0, 1.0)) * ((len - ax).clamp(0.0, 1.0));
                // вертикаль
                let v = (line / 2.0 + 0.5 - ax).clamp(0.0, 1.0) * ((ay - gap).clamp(0.0, 1.0)) * ((len - ay).clamp(0.0, 1.0));
                let l = h.max(v);
                over(l * 0.85, 15.0, 15.0, 15.0);
                // красная точка
                let da = (dot + 0.5 - dist).clamp(0.0, 1.0);
                over(da, 226.0, 48.0, 36.0);
            }
            let to = |v: f32| v.round().clamp(0.0, 255.0) as u32;
            out[(y * size + x) as usize] =
                to(a * 255.0) << 24 | to(cr * a) << 16 | to(cg * a) << 8 | to(cb * a);
        }
    }
    out
}
