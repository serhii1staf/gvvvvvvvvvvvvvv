//! Рисование: холодная фон-картина, ледяные карточки, текст. Только GDI.

use std::cell::RefCell;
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

// ---- палитра «холодное окно»: светлый «Лёд» и тёмный «Графит» ----
// Единый холодный сине-серый дизайн во всём приложении, акцент — синий (как в разделе «ИИ»).
// Светлая: серо-синие панели на ледяной бумаге, сине-кобальтовый акцент.
// Тёмная:  сине-графит, холодное свечение сверху, синий акцент.
themed! {
    INK = rgb(35, 41, 53), rgb(226, 232, 245);
    INK2 = rgb(86, 95, 115), rgb(165, 175, 197);
    INK3 = rgb(125, 134, 153), rgb(109, 119, 140);
    CARD = rgb(250, 251, 254), rgb(34, 40, 53);
    CARD_HOVER = rgb(234, 239, 247), rgb(43, 51, 67);
    /// неактивная карточка
    CARD_OFF = rgb(226, 232, 241), rgb(27, 32, 43);
    SHADOW = rgb(184, 191, 204), rgb(8, 10, 15);
    LINE = rgb(213, 221, 233), rgb(58, 67, 86);
    /// выбранный вариант: кобальт / синий «ИИ»
    SEL = rgb(74, 122, 229), rgb(93, 141, 240);
    SEL_HOVER = rgb(60, 106, 216), rgb(112, 157, 248);
    SEL_TEXT = rgb(250, 252, 255), rgb(248, 250, 255);
    SEL_SUB = rgb(207, 222, 250), rgb(203, 216, 246);
    /// чернила над шапкой (шапка теперь прозрачная, надпись кладём гало)
    KRAFT_INK = rgb(56, 64, 83), rgb(226, 232, 245);
    KRAFT_SUB = rgb(110, 119, 140), rgb(150, 161, 186);
    /// цвет свечения выбранного / активного
    GLOW = rgb(88, 134, 238), rgb(110, 156, 246);
}

/// Тон шапки (совпадает с верхом фона — шапка прозрачная одна с фоном).
pub fn kraft() -> (u8, u8, u8) {
    if dark() { (31, 37, 50) } else { (249, 250, 253) }
}

/// Синий акцент вместо прежнего красного (ВКЛ, «● Запись», кнопки-действия, внимание).
pub const RED: u32 = rgb(78, 123, 232);
pub const RED_HOVER: u32 = rgb(61, 104, 216);
pub const GREEN: u32 = rgb(66, 153, 99);
pub const GREEN_HOVER: u32 = rgb(52, 133, 84);
/// «включено, но здесь не работает» (не та программа / виден курсор)
pub const AMBER: u32 = rgb(206, 146, 64);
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

thread_local! {
    static GLASS: RefCell<Option<GlassSink>> = const { RefCell::new(None) };
}
struct GlassSink {
    bits: *mut u32,
    w: i32,
    h: i32,
    alpha: f32,
}

/// «Жидкое стекло»: карточки в разделе «ИИ» рисуются полупрозрачными прямо в задний буфер —
/// под ними сквозит космос (глубокий чёрный фон + летящие звёзды). Однопоточно (UI-поток).
pub fn glass_on(bits: *mut u32, w: i32, h: i32) {
    GLASS.with(|g| *g.borrow_mut() = Some(GlassSink { bits, w, h, alpha: 0.72 }));
}
pub fn glass_off() {
    GLASS.with(|g| *g.borrow_mut() = None);
}
fn glass_bits() -> Option<(*mut u32, i32, i32, f32)> {
    GLASS.with(|g| g.borrow().as_ref().map(|s| (s.bits, s.w, s.h, s.alpha)))
}

/// Мягкое заполнение скруглённого прямоугольника полупрозрачным цветом прямо в DIB.
/// `r` — полный прямоугольник (форма и скругление считаются по нему), `clip` — видимая область
/// (GDI-клип, если он задан): пиксели вне него не трогаем — иначе стеклянная заливка
/// вылезает из области, где GDI обрезал рамку и текст.
fn rounded_blend(bits: *mut u32, bw: i32, bh: i32, r: &RECT, clip: Option<RECT>, rad: f32, c: (f32, f32, f32), alpha: f32) {
    let (x0, y0) = (r.left.max(0), r.top.max(0));
    let (x1, y1) = (r.right.min(bw), r.bottom.min(bh));
    let (x0, y0, x1, y1) = match clip {
        Some(cl) => (x0.max(cl.left), y0.max(cl.top), x1.min(cl.right), y1.min(cl.bottom)),
        None => (x0, y0, x1, y1),
    };
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let (mx, my) = ((r.left + r.right) as f32 * 0.5, (r.top + r.bottom) as f32 * 0.5);
    let (hw, hh) = ((r.right - r.left) as f32 * 0.5, (r.bottom - r.top) as f32 * 0.5);
    let rad = rad.clamp(2.0, hw.min(hh));
    for y in y0..y1 {
        let py = y as f32 + 0.5 - my;
        let row = (y * bw) as usize;
        for x in x0..x1 {
            let px = x as f32 + 0.5 - mx;
            // знаковое расстояние до скруглённого прямоугольника (SDF)
            let qx = px.abs() - (hw - rad);
            let qy = py.abs() - (hh - rad);
            // внутренняя область без sqrt — большинство пикселей панели
            let cov = if qx <= 0.0 && qy <= 0.0 {
                1.0
            } else {
                let ax = qx.max(0.0);
                let ay = qy.max(0.0);
                let d = (ax * ax + ay * ay).sqrt() + qx.max(qy).min(0.0) - rad;
                if d >= 1.0 {
                    continue; // снаружи
                }
                (0.5 - d).clamp(0.0, 1.0) // мягкий край ~1px
            };
            let a = alpha * cov;
            if a <= 0.0 {
                continue;
            }
            let i = row + x as usize;
            let cur = unsafe { std::ptr::read(bits.add(i)) };
            let out = blend(cur, c.0, c.1, c.2, a);
            unsafe { std::ptr::write(bits.add(i), out) };
        }
    }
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
    /// Еле заметный «далёкий свет» чёрной дыры, пробивающийся сквозь тёмные панели в разделе «ИИ»:
    /// широкое холодное гало + тонкое тёплое кольцо аккреции. Очень тихо — панели не спорят с текстом.
    pub fn deep_leak(&mut self, cx: i32, cy: i32, r: i32) {
        if r <= 0 {
            return;
        }
        // узкая граница пересчёта: дальше свет не виден вовсе
        let span = (r as f32 * 2.6) as i32;
        let x0 = (cx - span).max(0);
        let x1 = (cx + span).min(self.w);
        let y0 = (cy - span).max(0);
        let y1 = (cy + span).min(self.h);
        let rf = r as f32;
        let cut2 = (rf * 2.6) * (rf * 2.6);
        for y in y0..y1 {
            let row = (y * self.w) as usize;
            let dy = y as f32 + 0.5 - cy as f32;
            for x in x0..x1 {
                let dx = x as f32 + 0.5 - cx as f32;
                let d2 = dx * dx + dy * dy;
                if d2 > cut2 {
                    continue;
                }
                let d = d2.sqrt();
                // широкое холодно-фиолетовое гало (рациональный профиль — дешевле exp)
                let halo = 0.055 / (1.0 + ((d - rf * 1.35) / (rf * 0.85)).powi(2));
                // тёплое кольцо аккреции: тонкий Гаусс по радиусу r (exp — только рядом с кольцом)
                let warm = if (d - rf).abs() < rf * 0.33 {
                    let dop = 1.0 + 0.5 * ((-dx).max(0.0) / rf).min(1.0); // левое крыло ярче
                    (-((d - rf) / (rf * 0.09)).powi(2)).exp() * 0.11 * dop
                } else {
                    0.0
                };
                if halo + warm < 0.004 {
                    continue;
                }
                let i = row + x as usize;
                let p = self.p[i];
                let p = blend(p, 120.0, 108.0, 190.0, halo.min(1.0));
                self.p[i] = blend(p, 255.0, 214.0, 148.0, warm.min(1.0));
            }
        }
    }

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

/// Скруглённая рамка (для «нажатого» состояния скруглённых кнопок — FrameRect давал квадрат).
pub unsafe fn frame_round(hdc: HDC, r: &RECT, c: u32, w: i32, rad: i32) {
    let p = CreatePen(PS_SOLID, w.max(1), c);
    let ob = SelectObject(hdc, GetStockObject(NULL_BRUSH));
    let op = SelectObject(hdc, p);
    RoundRect(hdc, r.left, r.top, r.right, r.bottom, rad.max(2) * 2, rad.max(2) * 2);
    SelectObject(hdc, ob);
    SelectObject(hdc, op);
    DeleteObject(p);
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

/// Скруглённая карточка плавает над тёплым фоном: заливка и волосяная рамка (без теней и «полосок»).
pub unsafe fn card(hdc: HDC, r: &RECT, fill_c: u32, border: u32, _sh: i32) {
    // «Жидкое стекло» (только раздел «ИИ»): панель полупрозрачна — космос сквозит сквозь неё
    if let Some((bits, bw, bh, alpha)) = glass_bits() {
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let rad = (w.min(h) as f32 * 0.3).clamp(8.0, 18.0);
        // заливка пишет прямо в DIB и не видит GDI-клип — ограничиваем сами по GetClipBox
        // (0 — ERROR, 1 — NULLREGION: клипа нет; 2/3 — область есть, берём её описанный прямоугольник)
        let mut cb: RECT = std::mem::zeroed();
        let reg = GetClipBox(hdc, &mut cb);
        let clip = if reg <= 1 { None } else { Some(cb) };
        // COLORREF хранит красный в младшем байте; DIB — 0x00RRGGBB; раскладываем по каналам
        let c = ((fill_c & 0xFF) as f32, ((fill_c >> 8) & 0xFF) as f32, ((fill_c >> 16) & 0xFF) as f32);
        rounded_blend(bits, bw, bh, r, clip, rad, c, alpha);
        let crad = rad as i32;
        frame_round(hdc, r, border, 1, crad);
        return;
    }
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let rad = ((w.min(h) * 3 / 10).clamp(8, 18)) * 2; // диаметр скругления для RoundRect
    let b = CreateSolidBrush(fill_c);
    let p = CreatePen(PS_SOLID, 1, border);
    let ob = SelectObject(hdc, b);
    let op = SelectObject(hdc, p);
    RoundRect(hdc, r.left, r.top, r.right, r.bottom, rad, rad);
    SelectObject(hdc, ob);
    SelectObject(hdc, op);
    DeleteObject(b);
    DeleteObject(p);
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

// ---------------- фон окна: тёплый градиент ----------------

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

/// Фон целиком: тёплый вертикальный градиент, верхнее свечение (в тёмной теме — «затмение» над горизонтом),
/// зёрна бумаги и мягкая виньетка. Без фото — одна и та же картина тянется на любой размер окна.
pub fn background_texture(w: i32, h: i32, _header: i32, _scale: f32) -> Vec<u32> {
    let (w, h) = (w.max(1), h.max(1));
    let dark = dark();
    let mut out = vec![0u32; (w * h) as usize];
    let mut rng = Rng(0x51F15EED);

    // вертикальный градиент
    let (top, bot) = if dark { ((31, 37, 50), (14, 17, 24)) } else { ((249, 250, 253), (226, 231, 240)) };
    let mix = |a: u32, b: u32, t: f32| a as f32 + (b as f32 - a as f32) * t;
    let mut row_col = Vec::with_capacity(h as usize);
    for y in 0..h {
        let t = y as f32 / (h - 1).max(1) as f32;
        let ease = t * t * (3.0 - 2.0 * t); // плавный S-переход
        row_col.push((
            mix(top.0, bot.0, ease),
            mix(top.1, bot.1, ease),
            mix(top.2, bot.2, ease),
        ));
    }

    // верхнее холодное свечение (центр по x, чуть выше верхнего края)
    let (gx, gy) = (w as f32 * 0.5, -h as f32 * 0.22);
    let g_rad = (h as f32 * 0.95).max(w as f32 * 0.55);
    let glow_col = if dark { (84, 116, 200) } else { (219, 230, 252) };
    let glow_str = if dark { 1.0 } else { 0.72 };
    // маленькое холодное пятно слева внизу — живость сцены
    let (lx, ly) = (w as f32 * 0.08, h as f32 * 1.02);
    let l_rad = w as f32 * 0.42;
    let l_col = if dark { (46, 62, 102) } else { (240, 245, 255) };
    let l_str = if dark { 0.55 } else { 0.8 };

    for y in 0..h {
        let (br, bgc, bb) = row_col[y as usize];
        for x in 0..w {
            let dxg = x as f32 - gx;
            let dyg = y as f32 - gy;
            let dg = (dxg * dxg + dyg * dyg).sqrt() / g_rad;
            let ga = if dg < 1.0 { (1.0 - dg) * (1.0 - dg) * glow_str } else { 0.0 };
            let dxl = x as f32 - lx;
            let dyl = y as f32 - ly;
            let dl = (dxl * dxl + dyl * dyl).sqrt() / l_rad;
            let la = if dl < 1.0 { (1.0 - dl) * (1.0 - dl) * l_str } else { 0.0 };
            let n = (rng.range(9) - 4) as f32;
            let r = (br + (glow_col.0 as f32 - br) * ga * 0.85 + (l_col.0 as f32 - br) * la * 0.5 + n).clamp(0.0, 255.0) as u32;
            let g = (bgc + (glow_col.1 as f32 - bgc) * ga * 0.85 + (l_col.1 as f32 - bgc) * la * 0.5 + n).clamp(0.0, 255.0) as u32;
            let b = (bb + (glow_col.2 as f32 - bb) * ga * 0.85 + (l_col.2 as f32 - bb) * la * 0.5 + n).clamp(0.0, 255.0) as u32;
            out[(y * w + x) as usize] = r << 16 | g << 8 | b;
        }
    }

    // тонкое «плетение» — редкие волокна, чтобы фон не был стерильным
    let fiber_sign: f32 = if dark { 14.0 } else { -14.0 };
    for _ in 0..((w * h) as f32 / 900.0) as i32 {
        let mut x = rng.range(w as u32) as f32;
        let mut y = rng.range(h as u32) as f32;
        let ang = rng.range(628) as f32 / 100.0;
        let len = 5.0 + rng.range(15) as f32;
        let (dx, dy) = (ang.cos(), ang.sin());
        let d = (fiber_sign * (0.5 + rng.range(10) as f32 / 10.0)) as i32;
        let mut t = 0.0;
        while t < len {
            let (ix, iy) = (x as i32, y as i32);
            if ix >= 0 && iy >= 0 && ix < w && iy < h {
                let i = (iy * w + ix) as usize;
                let c = out[i];
                let f = |s: u32| ((s & 0xFF) as i32 + d).clamp(0, 255) as u32;
                out[i] = f(c >> 16) << 16 | f(c >> 8) << 8 | f(c);
            }
            x += dx;
            y += dy;
            t += 1.0;
        }
    }

    // виньетка по углам
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let max_d = (cx * cx + cy * cy).sqrt();
    let vig_str = if dark { 0.55 } else { 0.22 };
    for y in 0..h {
        for x in 0..w {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let d = (dx * dx + dy * dy).sqrt() / max_d;
            if d > 0.70 {
                let k = 1.0 - (d - 0.70) * vig_str;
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
