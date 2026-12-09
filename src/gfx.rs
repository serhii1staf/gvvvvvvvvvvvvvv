//! Рисование: фон-картина (фото пляжа), бумажные карточки, текст. Только GDI.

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
    INK = rgb(38, 34, 28), rgb(238, 228, 210);
    INK2 = rgb(112, 102, 86), rgb(178, 166, 146);
    INK3 = rgb(150, 139, 120), rgb(122, 112, 98);
    CARD = rgb(250, 247, 239), rgb(46, 42, 38);
    CARD_HOVER = rgb(236, 228, 211), rgb(62, 56, 49);
    /// неактивная карточка
    CARD_OFF = rgb(238, 232, 219), rgb(38, 35, 32);
    SHADOW = rgb(208, 197, 176), rgb(16, 14, 12);
    LINE = rgb(196, 184, 162), rgb(84, 76, 66);
    /// выбранный вариант: тёмный чернильный / золотистый
    SEL = rgb(52, 47, 40), rgb(234, 190, 112);
    SEL_HOVER = rgb(28, 25, 21), rgb(246, 206, 136);
    SEL_TEXT = rgb(248, 243, 232), rgb(30, 25, 18);
    SEL_SUB = rgb(196, 184, 160), rgb(92, 70, 36);
    /// чернила на картонной шапке
    KRAFT_INK = rgb(74, 52, 26), rgb(244, 216, 170);
    KRAFT_SUB = rgb(96, 70, 38), rgb(206, 176, 128);
    /// цвет свечения выбранного / активного
    GLOW = rgb(190, 52, 36), rgb(240, 186, 96);
}

/// Картон шапки окна (верхняя полоса).
pub fn kraft() -> (u8, u8, u8) {
    if dark() { (74, 56, 36) } else { (198, 165, 118) }
}

pub const RED: u32 = rgb(190, 52, 36);
pub const RED_HOVER: u32 = rgb(170, 42, 28);
pub const GREEN: u32 = rgb(46, 140, 72);
pub const GREEN_HOVER: u32 = rgb(36, 120, 60);
/// «включено, но здесь не работает» (не та программа / виден курсор)
pub const AMBER: u32 = rgb(236, 172, 32);
/// радиус скругления карточек (зарезервировано)
#[allow(dead_code)]
pub const RADIUS: i32 = 13;

// ---------------- картинки поверх GDI (прямо в пикселях буфера) ----------------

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

// ---------------- карточки и текст ----------------

/// Бумажная карточка: смещённая «бумажная» тень, заливка, тонкая рамка.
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

// ---------------- фон окна: бумага, картонная шапка и фото под ними ----------------

/// Декодированная картинка фона (один раз): пиксели 0x00RRGGBB.
static WP: std::sync::OnceLock<(usize, usize, Vec<u32>)> = std::sync::OnceLock::new();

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

fn wp_art() -> Option<&'static (usize, usize, Vec<u32>)> {
    let art = WP.get_or_init(|| {
        let data: &[u8] = include_bytes!("../assets/wallpaper.jpg");
        let (w, h) = jpeg_dimensions(data).unwrap_or((0, 0));
        let mut out: Vec<u32> = Vec::new();
        if w > 0 && h > 0 {
            let mut dec = jpeg_decoder::Decoder::new(data);
            if let Ok(px) = dec.decode() {
                if px.len() == w * h * 3 {
                    for c in px.chunks_exact(3) {
                        // слегка тёплый оттенок, чтобы фото дружило с бумагой
                        let r = (c[0] as i32 + 10).min(255) as u8;
                        let b = (c[2] as i32 - 12).max(0) as u8;
                        out.push(rgb(r, c[1], b));
                    }
                } else if px.len() == w * h * 4 {
                    for c in px.chunks_exact(4) {
                        let r = (c[0] as i32 + 10).min(255) as u8;
                        let b = (c[2] as i32 - 12).max(0) as u8;
                        out.push(rgb(r, c[1], b));
                    }
                } else if px.len() == w * h {
                    for &v in &px {
                        out.push(rgb(v, v, v));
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

// ---- фактура (бумага, картон, рваный край) ----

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

pub fn paper() -> (u8, u8, u8) {
    if dark() { (33, 30, 27) } else { (243, 237, 224) }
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

/// Бумажная фактура с картонной шапкой (без фото).
fn paper_base(w: i32, h: i32, header: i32, scale: f32) -> Vec<u32> {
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

/// Фон целиком: бумага с рваной картонной шапкой + пляжное фото под бумагой.
pub fn background_texture(w: i32, h: i32, header: i32, scale: f32) -> Vec<u32> {
    let (w, h) = (w.max(1), h.max(1));
    let header = header.min(h);
    let mut out = paper_base(w, h, header, scale);
    let edge: Vec<i32> = (0..w).map(|x| torn_edge(x, header, scale, 7)).collect();

    if let Some((bw, bh, art)) = wp_art() {
        let (bw, bh) = (*bw as i32, *bh as i32);
        // cover: масштабируем так, чтобы заполнить кадр, центрируем
        let k = (w as f32 / bw as f32).max(h as f32 / bh as f32);
        let sw = w as f32 / k;
        let sh = h as f32 / k;
        let ox = (bw as f32 - sw) * 0.5;
        let oy = (bh as f32 - sh) * 0.5;
        // в тёмной теме фото прячем глубже под бумагу, в светлой — чуть сильнее видно
        let dark = dark();
        let alpha = if dark { 0.34 } else { 0.54 };
        let dim = if dark { 0.55 } else { 0.92 };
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
                // шапка остаётся картонной до рваного края
                if y < edge[x as usize] {
                    continue;
                }
                let fx = ox + (x as f32 + 0.5) / k;
                let (r, g, b) = sample(fx, fy);
                let i = (y * w + x) as usize;
                out[i] = blend(out[i], r * dim, g * dim, b * dim, alpha);
            }
        }
    }

    // мягкое затемнение нижней полосы (подвал: статус и версия)
    let y_from = h - (h as f32 * 0.12) as i32;
    for y in y_from..h {
        let t = (y - y_from) as f32 / (h - y_from).max(1) as f32;
        let k = 1.0 - 0.32 * t;
        for x in 0..w {
            let i = (y * w + x) as usize;
            out[i] = scale_px(out[i], k);
        }
    }

    // мягкая виньетка по углам
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let max_d = (cx * cx + cy * cy).sqrt();
    for y in 0..h {
        for x in 0..w {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let d = (dx * dx + dy * dy).sqrt() / max_d;
            if d > 0.72 {
                let k = 1.0 - (d - 0.72) * 0.45;
                let i = (y * w + x) as usize;
                out[i] = scale_px(out[i], k);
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
