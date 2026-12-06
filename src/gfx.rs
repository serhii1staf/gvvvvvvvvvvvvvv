//! Рисование: бумажная фактура, «бумажные» карточки, текст. Только GDI.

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
    INK = rgb(38, 34, 28), rgb(238, 228, 210);
    INK2 = rgb(112, 102, 86), rgb(178, 166, 146);
    INK3 = rgb(150, 139, 120), rgb(122, 112, 98);
    CARD = rgb(250, 247, 239), rgb(46, 42, 38);
    CARD_HOVER = rgb(236, 228, 211), rgb(62, 56, 49);
    /// неактивная карточка
    CARD_OFF = rgb(238, 232, 219), rgb(38, 35, 32);
    SHADOW = rgb(208, 197, 176), rgb(16, 14, 12);
    LINE = rgb(196, 184, 162), rgb(84, 76, 66);
    /// выбранный вариант: тёмные чернила / в тёмной теме — янтарь
    SEL = rgb(52, 47, 40), rgb(234, 190, 112);
    SEL_HOVER = rgb(28, 25, 21), rgb(246, 206, 136);
    SEL_TEXT = rgb(248, 243, 232), rgb(30, 25, 18);
    SEL_SUB = rgb(196, 184, 160), rgb(92, 70, 36);
    KRAFT_INK = rgb(74, 52, 26), rgb(244, 216, 170);
    KRAFT_SUB = rgb(96, 70, 38), rgb(206, 176, 128);
    /// цвет свечения выбранного / активного
    GLOW = rgb(190, 52, 36), rgb(240, 186, 96);
}

pub fn paper() -> (u8, u8, u8) {
    if dark() { (33, 30, 27) } else { (243, 237, 224) }
}
pub fn kraft() -> (u8, u8, u8) {
    if dark() { (74, 56, 36) } else { (198, 165, 118) }
}
/// Обратная совместимость: картон для заголовка окна.
pub const KRAFT: (u8, u8, u8) = (198, 165, 118);
pub const RED: u32 = rgb(190, 52, 36);
pub const RED_HOVER: u32 = rgb(170, 42, 28);
pub const GREEN: u32 = rgb(46, 140, 72);
pub const GREEN_HOVER: u32 = rgb(36, 120, 60);
/// «включено, но здесь не работает» (не та программа / виден курсор)
pub const AMBER: u32 = rgb(236, 172, 32);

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
        // непрозрачная картинка без скругления (кадр видео) — просто копируем, без смешивания
        if !round && img.px.iter().step_by(97).all(|p| p >> 24 == 0xFF) {
            let (x0, x1) = (x.max(0), (x + img.w).min(self.w));
            if x1 <= x0 {
                return;
            }
            for iy in 0..img.h {
                let ty = y + iy;
                if ty < 0 || ty >= self.h {
                    continue;
                }
                let src = &img.px[(iy * img.w + (x0 - x)) as usize..(iy * img.w + (x1 - x)) as usize];
                let dst = &mut self.p[(ty * self.w + x0) as usize..(ty * self.w + x1) as usize];
                for (d, s) in dst.iter_mut().zip(src) {
                    *d = (s & 0xFF) << 16 | (s & 0xFF00) | ((s >> 16) & 0xFF);
                }
            }
            return;
        }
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

/// Бумажная карточка: тень со сдвигом + заливка + тонкая рамка.
pub unsafe fn card(hdc: HDC, r: &RECT, fill_c: u32, border: u32, sh: i32) {
    if sh > 0 {
        fill(hdc, &rect(r.left + sh, r.top + sh, r.right + sh, r.bottom + sh), SHADOW());
    }
    fill(hdc, r, fill_c);
    frame(hdc, r, border, 1);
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

// ---------------- фактура ----------------

struct Rng(u32);
impl Rng {
    fn next(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }
    fn range(&mut self, n: u32) -> i32 {
        (self.next() % n.max(1)) as i32
    }
}

fn px(c: (u8, u8, u8), d: i32) -> u32 {
    let f = |v: u8| (v as i32 + d).clamp(0, 255) as u32;
    f(c.0) << 16 | f(c.1) << 8 | f(c.2)
}

/// Верхняя граница «оторванного» края картонной шапки для столбца x.
fn torn_edge(x: i32, base: i32, scale: f32, rng_seed: u32) -> i32 {
    let p = (11.0 * scale).max(4.0);
    let t = (x as f32 % p) / p;
    let tooth = if t < 0.5 { t * 2.0 } else { (1.0 - t) * 2.0 };
    let jitter = ((x as u32).wrapping_mul(2654435761).wrapping_add(rng_seed) >> 29) as f32 * 0.35 * scale;
    base + (tooth * 4.0 * scale + jitter) as i32
}

/// Бумага с запасом по размеру (для растягивания окна): без виньетки справа и снизу — её добавляет
/// `paper_crop` под нужный размер. Пятна раскладываются по x и y (без синусов на каждый пиксель) — быстро.
pub fn paper_base(w: i32, h: i32, header: i32, scale: f32) -> Vec<u32> {
    let (w, h) = (w.max(1), h.max(1));
    let mut out = vec![0u32; (w * h) as usize];
    let mut rng = Rng(0x9E37_79B9);
    let edge: Vec<i32> = (0..w).map(|x| torn_edge(x, header, scale, 7)).collect();
    let (paper, kraft) = (paper(), kraft());
    let fiber_sign = if dark() { -1 } else { 1 };
    // пятна: sin(fx)·1,3 + sin(1,7fy + 0,6fx) + cos(0,5fy)·0,8;  sin(A+B) = sinA·cosB + cosA·sinB
    let fxs: Vec<(f32, f32, f32)> = (0..w)
        .map(|x| {
            let fx = x as f32 / (90.0 * scale);
            (fx.sin() * 1.3, (fx * 0.6).sin(), (fx * 0.6).cos())
        })
        .collect();
    let fys: Vec<(f32, f32, f32)> = (0..h)
        .map(|y| {
            let fy = y as f32 / (70.0 * scale);
            ((fy * 1.7).sin(), (fy * 1.7).cos(), (fy * 0.5).cos() * 0.8)
        })
        .collect();
    let shade_h = (4.0 * scale) as i32;
    let shade_d = (4.0 * scale).max(1.0) as i32;
    let vig_w = 24.0 * scale;
    for y in 0..h {
        let (sy, cy, c5) = fys[y as usize];
        let row = (y * w) as usize;
        for x in 0..w {
            let (a, sx, cx) = fxs[x as usize];
            let blotch = ((a + sy * cx + cy * sx + c5) * 1.4) as i32;
            let e = edge[x as usize];
            let n = rng.range(9) - 4;
            let v = if y < e {
                let grain = if rng.range(7) == 0 { -6 } else { 0 };
                px(kraft, n + grain + blotch * 2 - (y * 6 / e.max(1)))
            } else {
                let d = y - e;
                let shade = if d < shade_h { -14 + d * 14 / shade_d } else { 0 };
                // виньетка у левого края (правый и нижний край — при обрезке под окно)
                let ed = x as f32 / vig_w;
                let vig = if ed < 1.0 { (-(1.0 - ed) * 7.0) as i32 } else { 0 };
                px(paper, n / 2 + shade + blotch + vig)
            };
            out[row + x as usize] = v;
        }
    }
    let fibers = (w * h) / (650.0 * scale * scale).max(1.0) as i32;
    for _ in 0..fibers {
        let mut x = rng.range(w as u32) as f32;
        let mut y = rng.range(h as u32) as f32;
        let ang = rng.range(628) as f32 / 100.0;
        let len = (6 + rng.range(18)) as f32 * scale;
        let (dx, dy) = (ang.cos(), ang.sin());
        let dark = (5 + rng.range(6)) * fiber_sign;
        let mut t = 0.0;
        while t < len {
            let (ix, iy) = (x as i32, y as i32);
            if ix >= 0 && iy >= 0 && ix < w && iy < h {
                let i = (iy * w + ix) as usize;
                let c = out[i];
                let f = |s: u32| ((s & 0xFF) as i32 - dark).clamp(0, 255) as u32;
                out[i] = f(c >> 16) << 16 | f(c >> 8) << 8 | f(c);
            }
            x += dx;
            y += dy;
            t += 1.0;
        }
    }
    out
}

/// Кусок бумаги `w`×`h` из базы шириной `bw` + лёгкая виньетка у правого и нижнего края (только на бумаге,
/// не на картонной шапке).
pub fn paper_crop(base: &[u32], bw: i32, w: i32, h: i32, header: i32, scale: f32) -> Vec<u32> {
    let (w, h) = (w.max(1), h.max(1));
    let mut out = vec![0u32; (w * h) as usize];
    let bh = base.len() as i32 / bw.max(1);
    for y in 0..h.min(bh) {
        let s = (y * bw) as usize;
        let d = (y * w) as usize;
        let n = w.min(bw) as usize;
        out[d..d + n].copy_from_slice(&base[s..s + n]);
    }
    let band = (24.0 * scale).max(1.0);
    let bi = band.ceil() as i32;
    let darken = |c: u32, k: i32| -> u32 {
        let f = |v: u32| ((v & 0xFF) as i32 - k).clamp(0, 255) as u32;
        f(c >> 16) << 16 | f(c >> 8) << 8 | f(c)
    };
    let vig = |d: i32| -> i32 {
        let e = d as f32 / band;
        if e < 1.0 { ((1.0 - e) * 7.0) as i32 } else { 0 }
    };
    // правый край
    for x in (w - bi).max(0)..w {
        let e = torn_edge(x, header, scale, 7);
        for y in e.max(0)..h {
            let d = (w - 1 - x).min(h - 1 - y);
            let k = vig(d);
            if k > 0 {
                let i = (y * w + x) as usize;
                out[i] = darken(out[i], k);
            }
        }
    }
    // низ (без правой полосы — она уже)
    for y in (h - bi).max(0)..h {
        for x in bi.min(w)..(w - bi).max(0) {
            let k = vig(h - 1 - y);
            if k > 0 {
                let i = (y * w + x) as usize;
                out[i] = darken(out[i], k);
            }
        }
    }
    out
}

/// Фон окна: бумага + картонная шапка высотой header с зубчатым краем и тенью.
#[allow(dead_code)]
pub fn paper_texture(w: i32, h: i32, header: i32, scale: f32) -> Vec<u32> {
    let (w, h) = (w.max(1), h.max(1));
    let mut out = vec![0u32; (w * h) as usize];
    let mut rng = Rng(0x9E37_79B9);
    let edge: Vec<i32> = (0..w).map(|x| torn_edge(x, header, scale, 7)).collect();
    let (paper, kraft) = (paper(), kraft());
    // волокна на светлой бумаге темнее фона, на тёмной — светлее
    let fiber_sign = if dark() { -1 } else { 1 };

    // мягкие пятна (неравномерность бумаги)
    let blotch = |x: i32, y: i32| -> i32 {
        let fx = x as f32 / (90.0 * scale);
        let fy = y as f32 / (70.0 * scale);
        ((fx.sin() * 1.3 + (fy * 1.7 + fx * 0.6).sin() + (fy * 0.5).cos() * 0.8) * 1.4) as i32
    };

    for y in 0..h {
        for x in 0..w {
            let e = edge[x as usize];
            let n = rng.range(9) - 4;
            let v = if y < e {
                let grain = if rng.range(7) == 0 { -6 } else { 0 };
                px(kraft, n + grain + blotch(x, y) * 2 - (y * 6 / e.max(1)))
            } else {
                let d = y - e;
                let shade = if d < (4.0 * scale) as i32 { -14 + d * 14 / (4.0 * scale).max(1.0) as i32 } else { 0 };
                // лёгкая виньетка у краёв
                let edge_dist = x.min(w - 1 - x).min(h - 1 - y) as f32 / (24.0 * scale);
                let vig = if edge_dist < 1.0 { (-(1.0 - edge_dist) * 7.0) as i32 } else { 0 };
                px(paper, n / 2 + shade + blotch(x, y) + vig)
            };
            out[(y * w + x) as usize] = v;
        }
    }

    // волокна
    let fibers = (w * h) / (650.0 * scale * scale).max(1.0) as i32;
    for _ in 0..fibers {
        let mut x = rng.range(w as u32) as f32;
        let mut y = rng.range(h as u32) as f32;
        let ang = rng.range(628) as f32 / 100.0;
        let len = (6 + rng.range(18)) as f32 * scale;
        let (dx, dy) = (ang.cos(), ang.sin());
        let dark = (5 + rng.range(6)) * fiber_sign;
        let mut t = 0.0;
        while t < len {
            let (ix, iy) = (x as i32, y as i32);
            if ix >= 0 && iy >= 0 && ix < w && iy < h {
                let i = (iy * w + ix) as usize;
                let c = out[i];
                let f = |s: u32| ((s & 0xFF) as i32 - dark).clamp(0, 255) as u32;
                out[i] = f(c >> 16) << 16 | f(c >> 8) << 8 | f(c);
            }
            x += dx;
            y += dy;
            t += 1.0;
        }
    }
    out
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
