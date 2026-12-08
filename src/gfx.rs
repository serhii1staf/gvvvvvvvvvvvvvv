//! Рисование: фон-картина с «матовым стеклом», стеклянные карточки, текст. Только GDI.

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
    INK2 = rgb(96, 80, 130), rgb(204, 192, 236);
    INK3 = rgb(140, 124, 172), rgb(160, 146, 200);
    CARD = rgb(255, 255, 255), rgb(62, 49, 90);
    CARD_HOVER = rgb(255, 232, 246), rgb(84, 66, 120);
    /// неактивная карточка
    CARD_OFF = rgb(236, 228, 246), rgb(46, 37, 68);
    SHADOW = rgb(150, 128, 186), rgb(13, 8, 26);
    LINE = rgb(198, 182, 226), rgb(116, 96, 162);
    /// выбранный вариант: малиновая (светлая тема) / фиолетовая (тёмная) «конфетка»
    SEL = rgb(222, 52, 120), rgb(146, 96, 255);
    SEL_HOVER = rgb(200, 36, 102), rgb(128, 76, 240);
    SEL_TEXT = rgb(255, 255, 255), rgb(255, 255, 255);
    SEL_SUB = rgb(255, 214, 232), rgb(228, 215, 255);
    /// текст прямо на фото (шапка окна)
    KRAFT_INK = rgb(255, 255, 255), rgb(246, 241, 255);
    KRAFT_SUB = rgb(255, 222, 240), rgb(214, 198, 255);
    /// цвет свечения выбранного / активного
    GLOW = rgb(244, 114, 182), rgb(192, 132, 252);
}

/// Подложка «стекла» под кнопками-«ключами» в шапке и т. п. (старое имя — картон).
pub fn kraft() -> (u8, u8, u8) {
    if dark() { (70, 54, 104) } else { (236, 220, 248) }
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
    /// недавние панели (карточки разных размеров) — чтобы не пересчитывать их на каждой перерисовке
    static PANEL: std::cell::RefCell<Vec<Panel>> = const { std::cell::RefCell::new(Vec::new()) };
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
        let mut cache = cell.borrow_mut();
        let found = cache.iter().position(|p| p.key == key);
        if found.is_none() {
            // новая панель; старые — прочь, если их стало много
            while cache.len() >= 160 {
                let p = cache.remove(0);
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
            // tint — COLORREF (0x00BBGGRR)
            let (tr, tg, tb) = ((tint & 0xFF) as f32, ((tint >> 8) & 0xFF) as f32, ((tint >> 16) & 0xFF) as f32);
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
            cache.push(Panel { key, mem, bmp, old });
        }
        let idx = found.unwrap_or(cache.len().saturating_sub(1));
        if let Some(p) = cache.get(idx) {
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
    let (cr, cg, cb) = (fill_c & 0xFF, (fill_c >> 8) & 0xFF, (fill_c >> 16) & 0xFF);
    let mx = cr.max(cg).max(cb);
    let mn = cr.min(cg).min(cb);
    // насыщенный цвет (выбранное, красная/зелёная кнопка) — плотное стекло; белое — полупрозрачное
    let alpha = if mx - mn > 70 { 0.95 } else if mx > 200 { 0.62 } else if mx > 120 { 0.8 } else { 0.84 };
    let h = r.bottom - r.top;
    let rad = RADIUS.min(h / 2).max(4);
    glass(hdc, r, rad, fill_c, alpha, if dark() { 0.32 } else { 0.6 });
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
                        out.push((c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32);
                    }
                } else if px.len() == w * h {
                    for &v in &px {
                        out.push((v as u32) * 0x010101);
                    }
                } else if px.len() == w * h * 4 {
                    for c in px.chunks_exact(4) {
                        out.push((c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32);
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

/// Картина под окно: «cover» на w×h + чуть притушена; рядом — размытая копия для «матового стекла».
pub struct Photo {
    pub w: i32,
    pub h: i32,
    pub sharp: Vec<u32>,
    pub blur: Vec<u32>,
}

/// Стеклянная панель, вписанная в фон: (x0, y0, x1, y1) в пикселях окна, радиус, цвет (COLORREF),
/// альфа сверху и снизу, яркость светлой окантовки.
pub struct Pane {
    pub r: (i32, i32, i32, i32),
    pub rad: i32,
    pub tint: u32,
    pub a_top: f32,
    pub a_bot: f32,
    pub edge: f32,
}

/// Размытие «коробкой» по строкам (3 прохода ≈ гаусс), на месте.
fn box_blur_rows(buf: &mut [u32], w: i32, h: i32, rad: i32) {
    if rad < 1 || w < 2 {
        return;
    }
    let mut line = vec![(0u32, 0u32, 0u32); w as usize];
    let n = (2 * rad + 1) as u32;
    for y in 0..h {
        let row = &mut buf[(y * w) as usize..((y + 1) * w) as usize];
        for (i, &c) in row.iter().enumerate() {
            line[i] = ((c >> 16) & 0xFF, (c >> 8) & 0xFF, c & 0xFF);
        }
        let at = |i: i32| line[i.clamp(0, w - 1) as usize];
        let (mut sr, mut sg, mut sb) = (0u32, 0u32, 0u32);
        for i in -rad..=rad {
            let (r, g, b) = at(i);
            sr += r;
            sg += g;
            sb += b;
        }
        for x in 0..w {
            row[x as usize] = (sr / n) << 16 | (sg / n) << 8 | (sb / n);
            let (r0, g0, b0) = at(x - rad);
            let (r1, g1, b1) = at(x + rad + 1);
            sr = sr + r1 - r0;
            sg = sg + g1 - g0;
            sb = sb + b1 - b0;
        }
    }
}

fn transpose(buf: &[u32], w: i32, h: i32) -> Vec<u32> {
    let mut out = vec![0u32; buf.len()];
    for y in 0..h {
        for x in 0..w {
            out[(x * h + y) as usize] = buf[(y * w + x) as usize];
        }
    }
    out
}

/// Сделать картину под размер w×h (обычно — экран, чтобы растягивание окна не пересчитывало).
pub fn photo(w: i32, h: i32, scale: f32) -> Photo {
    let (w, h) = (w.max(1), h.max(1));
    let mut sharp = vec![0u32; (w * h) as usize];
    let dim = if dark() { 0.62 } else { 0.86 };
    if let Some((bw, bh, art)) = bg_art() {
        let (bw, bh) = (*bw as i32, *bh as i32);
        let k = (w as f32 / bw as f32).max(h as f32 / bh as f32);
        let ox = (bw as f32 - w as f32 / k) * 0.5;
        let oy = (bh as f32 - h as f32 / k) * 0.5;
        for y in 0..h {
            let fy = (oy + (y as f32 + 0.5) / k - 0.5).clamp(0.0, bh as f32 - 1.001);
            let y0 = fy as i32;
            let y1 = (y0 + 1).min(bh - 1);
            let ty = fy - y0 as f32;
            for x in 0..w {
                let fx = (ox + (x as f32 + 0.5) / k - 0.5).clamp(0.0, bw as f32 - 1.001);
                let x0 = fx as i32;
                let x1 = (x0 + 1).min(bw - 1);
                let tx = fx - x0 as f32;
                let p = |xx: i32, yy: i32| art[(yy * bw + xx) as usize];
                let (a, b, c, d) = (p(x0, y0), p(x1, y0), p(x0, y1), p(x1, y1));
                let ch = |sh: u32| {
                    let f = |v: u32| ((v >> sh) & 0xFF) as f32;
                    let top = f(a) + (f(b) - f(a)) * tx;
                    let bot = f(c) + (f(d) - f(c)) * tx;
                    ((top + (bot - top) * ty) * dim).clamp(0.0, 255.0) as u32
                };
                sharp[(y * w + x) as usize] = ch(16) << 16 | ch(8) << 8 | ch(0);
            }
        }
    } else {
        let (top, bot) = if dark() { ((52.0, 32.0, 84.0), (16.0, 10.0, 30.0)) } else { ((190.0, 140.0, 210.0), (120.0, 80.0, 160.0)) };
        for y in 0..h {
            let t = y as f32 / h as f32;
            let m = |a: f32, b: f32| (a + (b - a) * t) as u32;
            let v = m(top.0, bot.0) << 16 | m(top.1, bot.1) << 8 | m(top.2, bot.2);
            sharp[(y * w) as usize..((y + 1) * w) as usize].fill(v);
        }
    }
    // матовое стекло: сильное размытие (3 прохода коробкой по x и по y)
    let rad = ((10.0 * scale).round() as i32).max(4);
    let mut blur = sharp.clone();
    for _ in 0..3 {
        box_blur_rows(&mut blur, w, h, rad);
    }
    let mut t = transpose(&blur, w, h);
    for _ in 0..3 {
        box_blur_rows(&mut t, h, w, rad);
    }
    let blur = transpose(&t, h, w);
    Photo { w, h, sharp, blur }
}

/// Фон окна cw×ch: середина картины + стеклянные панели (размытая картина под цветной вуалью).
/// `top` — высота шапки: там картина чуть темнее, чтобы светлый текст читался.
pub fn compose(p: &Photo, cw: i32, ch: i32, panes: &[Pane], top: i32) -> Vec<u32> {
    let (cw, ch) = (cw.max(1), ch.max(1));
    let mut out = vec![0u32; (cw * ch) as usize];
    let ox = ((p.w - cw) / 2).max(0);
    let oy = ((p.h - ch) / 2).max(0);
    let n = cw.min(p.w) as usize;
    for y in 0..ch.min(p.h) {
        let s = ((y + oy) * p.w + ox) as usize;
        let d = (y * cw) as usize;
        out[d..d + n].copy_from_slice(&p.sharp[s..s + n]);
    }
    // шапка: мягкое затемнение сверху
    let fade = top.max(1) + top / 2;
    for y in 0..fade.min(ch) {
        let k = 1.0 - 0.30 * (1.0 - y as f32 / fade as f32);
        for v in &mut out[(y * cw) as usize..((y + 1) * cw) as usize] {
            *v = scale_px(*v, k);
        }
    }
    for pane in panes {
        let (x0, y0, x1, y1) = pane.r;
        let (w, h) = ((x1 - x0) as f32, (y1 - y0) as f32);
        if w < 2.0 || h < 2.0 {
            continue;
        }
        let tint = ((pane.tint & 0xFF) as f32, ((pane.tint >> 8) & 0xFF) as f32, ((pane.tint >> 16) & 0xFF) as f32);
        let rad = pane.rad.min((x1 - x0) / 2).min((y1 - y0) / 2).max(1) as f32;
        // тень под панелью (вниз-вправо, мягкая)
        let sh = (rad * 0.5).max(4.0);
        for y in (y0 + 2).max(0)..((y1 as f32 + sh) as i32).min(ch) {
            for x in (x0 + 2).max(0)..((x1 as f32 + sh) as i32).min(cw) {
                let d = sd_round(x as f32 + 0.5, y as f32 + 0.5, x0 as f32 + sh * 0.4, y0 as f32 + sh * 0.6, w, h, rad);
                if d > 0.0 && d < sh {
                    let k = 1.0 - 0.18 * (1.0 - d / sh) * (1.0 - d / sh);
                    let i = (y * cw + x) as usize;
                    out[i] = scale_px(out[i], k);
                }
            }
        }
        for y in y0.max(0)..y1.min(ch) {
            let t = (y - y0) as f32 / h;
            let a = pane.a_top + (pane.a_bot - pane.a_top) * t;
            for x in x0.max(0)..x1.min(cw) {
                let d = sd_round(x as f32 + 0.5, y as f32 + 0.5, x0 as f32, y0 as f32, w, h, rad);
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                let i = (y * cw + x) as usize;
                let (sx, sy) = (x + ox, y + oy);
                let under = if sx < p.w && sy < p.h { p.blur[(sy * p.w + sx) as usize] } else { out[i] };
                let mut c = blend(under, tint.0, tint.1, tint.2, a);
                let in_d = -d;
                if in_d < 1.5 {
                    let e = (1.0 - in_d.max(0.0) / 1.5).clamp(0.0, 1.0) * pane.edge;
                    c = blend(c, 255.0, 255.0, 255.0, e);
                }
                out[i] = if cov >= 1.0 {
                    c
                } else {
                    let (cr, cg, cb) = (((c >> 16) & 0xFF) as f32, ((c >> 8) & 0xFF) as f32, (c & 0xFF) as f32);
                    blend(out[i], cr, cg, cb, cov)
                };
            }
        }
    }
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

/// Картинку с прозрачностью (Img: 0xAABBGGRR, без premultiply) положить поверх того, что уже нарисовано.
pub unsafe fn blit_rgba(hdc: HDC, x: i32, y: i32, img: &Img) {
    if img.w <= 0 || img.h <= 0 {
        return;
    }
    let mem = CreateCompatibleDC(hdc);
    let mut bi: BITMAPINFO = std::mem::zeroed();
    bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = img.w;
    bi.bmiHeader.biHeight = -img.h;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB;
    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    let bmp = CreateDIBSection(mem, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
    if !bmp.is_null() && !bits.is_null() {
        let dst = std::slice::from_raw_parts_mut(bits as *mut u32, img.px.len());
        for (d, &p) in dst.iter_mut().zip(img.px.iter()) {
            let a = p >> 24;
            let r = (p & 0xFF) * a / 255;
            let g = ((p >> 8) & 0xFF) * a / 255;
            let b = ((p >> 16) & 0xFF) * a / 255;
            *d = a << 24 | r << 16 | g << 8 | b;
        }
        let old = SelectObject(mem, bmp);
        let bf = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        AlphaBlend(hdc, x, y, img.w, img.h, mem, 0, 0, img.w, img.h, bf);
        SelectObject(mem, old);
        DeleteObject(bmp);
    }
    DeleteDC(mem);
}
