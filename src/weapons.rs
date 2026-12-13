//! Оружие колёсиком мыши: в играх, где оружие переключается клавишами 1..N (Roblox и др.).
//! Колесо переключает «слот», игра получает нужную клавишу (1..9); слева внизу экрана —
//! круговой HUD с иконками выбранного оружия. Оверлей — прозрачное окно поверх всех,
//! клики проходят насквозь, в игру ничего не внедряется.

use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU8, Ordering::Relaxed};

use windows_sys::Win32::Foundation::{HWND, POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_KEYBOARD, KEYEVENTF_KEYUP};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::gfx::{self, Img};

pub const SLOT_MIN: u8 = 2;
pub const SLOT_MAX: u8 = 9;
pub const WEAPON_COUNT: usize = 8;
/// Виды оружия по индексу (порядок == ICONS).
pub const WEAPONS: [&str; WEAPON_COUNT] = [
    "Пистолет",
    "ПП «Узи»",
    "Автомат",
    "Дробовик",
    "Снайперка",
    "РПГ",
    "Нож",
    "Лук",
];

/// Настройки, видимые хуку напрямую (атомики = источник правды).
pub static ENABLED: AtomicBool = AtomicBool::new(false);
/// Только когда на переднем плане игра (Roblox и др.).
pub static ONLY_GAME: AtomicBool = AtomicBool::new(true);
/// Сейчас на переднем плане — игра (обновляет главный поток из detect_game).
pub static GAME_ACTIVE: AtomicBool = AtomicBool::new(false);
/// На время записи/скриншота HUD прячем (выставляет главный поток).
pub static CAPTURE_HIDE: AtomicBool = AtomicBool::new(false);
/// Ячеек в круге (2..=9).
pub static SLOTS: AtomicU8 = AtomicU8::new(4);
/// Выбранная ячейка (0..SLOTS-1).
pub static SELECTED: AtomicU8 = AtomicU8::new(0);
/// Какое оружие (индекс WEAPONS) в каждой из 9 ячеек.
pub static ICONS: [AtomicU8; 9] = [
    AtomicU8::new(0),
    AtomicU8::new(1),
    AtomicU8::new(2),
    AtomicU8::new(3),
    AtomicU8::new(4),
    AtomicU8::new(6),
    AtomicU8::new(6),
    AtomicU8::new(0),
    AtomicU8::new(0),
];

const CLASS: &str = "AutoClickerWeaponHud";

// ---------------- то, что нужно хуку мыши ----------------

/// Показывать круг с оружием слева внизу экрана.
pub static SHOW_HUD: AtomicBool = AtomicBool::new(true);
/// Колесо не прокручивает игру (камера Roblox не приближается), а только меняет оружие.
pub static SWALLOW: AtomicBool = AtomicBool::new(true);
/// pid запущенной игры (0 — игры нет). Обновляет главный поток.
pub static GAME_PID: AtomicU32 = AtomicU32::new(0);
/// накопленный поворот колеса (у «плавных» колёс щелчок приходит по частям)
static ACC: AtomicI32 = AtomicI32::new(0);

/// Перехватывать ли колесо прямо сейчас (звать из хука).
pub fn wheel_active() -> bool {
    if !ENABLED.load(Relaxed) {
        return false;
    }
    let h = unsafe { GetForegroundWindow() };
    if h.is_null() {
        return false;
    }
    // в окне самого автокликера колесо не трогаем (прокрутка списков)
    let ours = crate::clicker::SHARED.hwnd.load(Relaxed);
    if h as isize == ours {
        return false;
    }
    if ONLY_GAME.load(Relaxed) {
        let game = GAME_PID.load(Relaxed);
        if game == 0 {
            return false;
        }
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(h, &mut pid) };
        return pid == game;
    }
    true
}

/// Колесо мыши: переключить ячейку. Зовётся из глобального хука (другой поток!).
/// true — колесо «съедено» (в игру не уходит).
pub fn on_wheel(delta: i32) -> bool {
    if !wheel_active() {
        ACC.store(0, Relaxed);
        return false;
    }
    let mut acc = ACC.load(Relaxed);
    if (acc > 0) != (delta > 0) {
        acc = 0;
    }
    acc += delta;
    if acc.abs() >= 120 || delta.abs() >= 120 {
        ACC.store(0, Relaxed);
        let slots = SLOTS.load(Relaxed).clamp(SLOT_MIN, SLOT_MAX) as i32;
        let cur = SELECTED.load(Relaxed) as i32;
        let next = (cur + if delta > 0 { -1 } else { 1 }).rem_euclid(slots);
        SELECTED.store(next as u8, Relaxed);
        press_key(next as u8 + 1);
        crate::clicker::post_weapons();
    } else {
        ACC.store(acc, Relaxed);
    }
    SWALLOW.load(Relaxed)
}

/// Обновить «игра сейчас на переднем плане» (зовёт главный поток по таймеру).
pub fn tick() {
    let game = GAME_PID.load(Relaxed);
    let active = game != 0 && unsafe {
        let h = GetForegroundWindow();
        let mut pid = 0u32;
        if !h.is_null() {
            GetWindowThreadProcessId(h, &mut pid);
        }
        pid == game
    };
    GAME_ACTIVE.store(active, Relaxed);
}

/// Выбрать ячейку напрямую (клик по ней в окне — без нажатия клавиши).
pub fn select(i: u8) {
    let slots = SLOTS.load(Relaxed).clamp(SLOT_MIN, SLOT_MAX);
    SELECTED.store(i.min(slots - 1), Relaxed);
}

/// Нажать клавишу 1..=9 — игра сама переключит оружие.
fn press_key(n: u8) {
    if !(1..=9).contains(&n) {
        return;
    }
    unsafe {
        let mut down: INPUT = std::mem::zeroed();
        down.r#type = INPUT_KEYBOARD;
        down.Anonymous.ki.wVk = 0x30 + n as u16; // '1'..'9'
        down.Anonymous.ki.dwExtraInfo = crate::clicker::MAGIC;
        let mut up = down;
        up.Anonymous.ki.dwFlags = KEYEVENTF_KEYUP;
        SendInput(2, [down, up].as_ptr(), std::mem::size_of::<INPUT>() as i32);
    }
}

// ---------------- векторная графика ----------------

type Pt = (f32, f32);

/// Полигоны оружия в единичной коробке [-1..1]² (y вниз, «вправо»).
fn weapon_shapes(kind: u8) -> Vec<Vec<Pt>> {
    let mut polys: Vec<Vec<Pt>> = Vec::new();
    let mut poly = |v: &[Pt]| polys.push(v.to_vec());
    match kind {
        0 => {
            // Пистолет: затвор, рамка, рукоятка
            poly(&[(-0.62, -0.26), (0.30, -0.26), (0.40, -0.18), (0.36, -0.05), (-0.05, -0.01), (-0.10, 0.14), (-0.24, 0.46), (-0.52, 0.46), (-0.46, 0.08), (-0.62, 0.02)]);
            poly(&[(0.36, -0.18), (0.53, -0.16), (0.53, -0.05), (0.37, -0.05)]);
        }
        1 => {
            // ПП «Узи»: затвор, планка сверху, магазин опущен
            poly(&[(-0.60, -0.21), (0.34, -0.21), (0.45, -0.13), (0.41, 0.01), (-0.02, 0.05), (-0.06, 0.15), (-0.15, 0.48), (-0.37, 0.48), (-0.33, 0.13), (-0.52, 0.11), (-0.60, 0.03)]);
            poly(&[(-0.48, -0.31), (0.16, -0.31), (0.22, -0.21), (-0.44, -0.21)]);
            poly(&[(0.07, 0.05), (0.23, 0.05), (0.19, 0.41), (0.03, 0.41)]);
        }
        2 => {
            // Автомат: длинный ствол, приклад, магазин
            poly(&[(-0.94, -0.08), (-0.66, -0.14), (0.32, -0.12), (0.74, -0.08), (0.74, 0.05), (0.30, 0.09), (-0.30, 0.09), (-0.64, 0.13), (-0.94, 0.07)]);
            poly(&[(-0.07, 0.09), (0.12, 0.09), (0.02, 0.36), (-0.17, 0.36)]);
            poly(&[(0.36, -0.09), (0.92, -0.07), (0.92, 0.02), (0.36, 0.01)]);
            poly(&[(0.45, 0.05), (0.57, 0.05), (0.51, 0.21), (0.39, 0.21)]);
        }
        3 => {
            // Дробовик: две трубы + приклад + помпа
            poly(&[(-0.90, -0.13), (0.30, -0.13), (0.82, -0.09), (0.82, 0.13), (0.27, 0.15), (-0.30, 0.15), (-0.60, 0.12), (-0.90, 0.08)]);
            poly(&[(0.02, 0.15), (0.19, 0.15), (0.25, 0.26), (-0.05, 0.26)]);
        }
        4 => {
            // Снайперка: длинный ствол, оптика, приклад
            poly(&[(-0.97, -0.03), (-0.68, -0.08), (0.48, -0.06), (0.94, -0.04), (0.94, 0.03), (0.42, 0.05), (-0.28, 0.05), (-0.68, 0.10), (-0.97, 0.08)]);
            poly(&[(-0.28, -0.20), (0.18, -0.20), (0.24, -0.09), (-0.34, -0.09)]);
            poly(&[(-0.14, -0.09), (-0.03, -0.09), (-0.05, 0.01), (-0.16, 0.01)]);
            poly(&[(-0.02, 0.05), (0.11, 0.05), (0.03, 0.19), (-0.10, 0.19)]);
        }
        5 => {
            // РПГ: труба, раструб сзади, рукоятка
            poly(&[(-0.72, -0.14), (0.52, -0.14), (0.62, -0.08), (0.62, 0.09), (0.52, 0.14), (-0.72, 0.14), (-0.95, 0.22), (-0.95, -0.23)]);
            poly(&[(0.62, -0.08), (0.82, -0.13), (0.82, 0.13), (0.62, 0.09)]);
            poly(&[(-0.31, 0.14), (-0.13, 0.14), (-0.21, 0.38), (-0.39, 0.38)]);
        }
        6 => {
            // Нож: клинок + рукоятка
            poly(&[(-0.72, 0.10), (0.28, -0.30), (0.68, -0.06), (-0.18, 0.22), (-0.52, 0.30)]);
            poly(&[(-0.99, 0.15), (-0.66, 0.21), (-0.52, 0.35), (-0.82, 0.37)]);
        }
        _ => {
            // Лук: дуга (генерируем), тетива, стрела
            let mut limb = Vec::new();
            let (cx, r_out, r_in) = (-0.35f32, 0.80f32, 0.53f32);
            let (a0, a1) = (-1.12f32, 1.12f32);
            let n = 26;
            for i in 0..=n {
                let a = a0 + (a1 - a0) * i as f32 / n as f32;
                limb.push((cx + r_out * a.cos(), r_out * a.sin()));
            }
            for i in (0..=n).rev() {
                let a = a0 + (a1 - a0) * i as f32 / n as f32;
                limb.push((cx + r_in * a.cos(), r_in * a.sin()));
            }
            poly(&limb);
            poly(&[(0.43, -0.70), (0.475, -0.66), (0.475, 0.66), (0.43, 0.70)]);
            poly(&[(-0.15, -0.05), (0.50, -0.05), (0.50, 0.05), (-0.15, 0.05)]);
            poly(&[(0.50, -0.13), (0.78, 0.0), (0.50, 0.13)]);
        }
    }
    polys
}

fn seg_dist(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let (abx, aby) = (bx - ax, by - ay);
    let (apx, apy) = (px - ax, py - ay);
    let len2 = abx * abx + aby * aby;
    let t = if len2 <= 0.0 { 0.0 } else { ((apx * abx + apy * aby) / len2).clamp(0.0, 1.0) };
    let (dx, dy) = (apx - abx * t, apy - aby * t);
    (dx * dx + dy * dy).sqrt()
}

/// Знаковое расстояние до полигона в тех же единицах, что и координаты (< 0 — внутри).
fn poly_sdf(px: f32, py: f32, poly: &[Pt]) -> f32 {
    let mut d = f32::INFINITY;
    let n = poly.len();
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        d = d.min(seg_dist(px, py, xj, yj, xi, yi));
        if (yi > py) != (yj > py) {
            let xint = xj + (py - yj) * (xi - xj) / (yi - yj);
            if px < xint {
                inside = !inside;
            }
        }
        j = i;
    }
    if inside {
        -d
    } else {
        d
    }
}

fn sd_round_rect(px: f32, py: f32, x: f32, y: f32, w: f32, h: f32, rad: f32) -> f32 {
    let cx = x + w * 0.5;
    let cy = y + h * 0.5;
    let qx = (px - cx).abs() - (w * 0.5 - rad);
    let qy = (py - cy).abs() - (h * 0.5 - rad);
    let ax = qx.max(0.0);
    let ay = qy.max(0.0);
    (ax * ax + ay * ay).sqrt() + qx.max(qy).min(0.0) - rad
}

/// Прямоугольник канваса, в который рисуем (для локальных координат).
struct Canvas {
    w: i32,
    h: i32,
    /// premultiplied (r, g, b, a), все в 0..1
    buf: Vec<(f32, f32, f32, f32)>,
}

impl Canvas {
    fn new(w: i32, h: i32) -> Canvas {
        Canvas { w, h, buf: vec![(0.0, 0.0, 0.0, 0.0); (w * h) as usize] }
    }
    /// «over»: src поверх dst (premultiplied).
    #[inline]
    fn over_px(&mut self, x: i32, y: i32, r: f32, g: f32, b: f32, a: f32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h || a <= 0.0 {
            return;
        }
        let i = (y * self.w + x) as usize;
        let dst = self.buf[i];
        let ia = 1.0 - a;
        self.buf[i] = (r * a + dst.0 * ia, g * a + dst.1 * ia, b * a + dst.2 * ia, a + dst.3 * ia);
    }
    /// Заполнение круга (с AA по краю, цвет прямой 0..1, непрозрачность a).
    fn disc(&mut self, cx: f32, cy: f32, rad: f32, col: (f32, f32, f32), a: f32) {
        let x0 = (cx - rad - 2.0).max(0.0) as i32;
        let x1 = (cx + rad + 2.0).min(self.w as f32) as i32;
        let y0 = (cy - rad - 2.0).max(0.0) as i32;
        let y1 = (cy + rad + 2.0).min(self.h as f32) as i32;
        for y in y0..y1 {
            for x in x0..x1 {
                let d = (((x as f32 + 0.5) - cx).powi(2) + ((y as f32 + 0.5) - cy).powi(2)).sqrt() - rad;
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.over_px(x, y, col.0, col.1, col.2, a * cov);
                }
            }
        }
    }
    /// Кольцо: внешний радиус, толщина.
    fn ring(&mut self, cx: f32, cy: f32, rad: f32, thick: f32, col: (f32, f32, f32), a: f32) {
        let x0 = (cx - rad - 2.0).max(0.0) as i32;
        let x1 = (cx + rad + 2.0).min(self.w as f32) as i32;
        let y0 = (cy - rad - 2.0).max(0.0) as i32;
        let y1 = (cy + rad + 2.0).min(self.h as f32) as i32;
        for y in y0..y1 {
            for x in x0..x1 {
                let dist = (((x as f32 + 0.5) - cx).powi(2) + ((y as f32 + 0.5) - cy).powi(2)).sqrt();
                let d = (dist - rad).abs() - thick * 0.5;
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.over_px(x, y, col.0, col.1, col.2, a * cov);
                }
            }
        }
    }
    /// Вертикальный градиент круга: сверху top, снизу bottom (прямой цвет 0..1).
    fn disc_gradient(&mut self, cx: f32, cy: f32, rad: f32, top: (f32, f32, f32), bot: (f32, f32, f32), a: f32) {
        let x0 = (cx - rad - 2.0).max(0.0) as i32;
        let x1 = (cx + rad + 2.0).min(self.w as f32) as i32;
        let y0 = (cy - rad - 2.0).max(0.0) as i32;
        let y1 = (cy + rad + 2.0).min(self.h as f32) as i32;
        for y in y0..y1 {
            let t = (((y as f32 + 0.5) - (cy - rad)) / (2.0 * rad)).clamp(0.0, 1.0);
            let col = (
                top.0 + (bot.0 - top.0) * t,
                top.1 + (bot.1 - top.1) * t,
                top.2 + (bot.2 - top.2) * t,
            );
            for x in x0..x1 {
                let d = (((x as f32 + 0.5) - cx).powi(2) + ((y as f32 + 0.5) - cy).powi(2)).sqrt() - rad;
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.over_px(x, y, col.0, col.1, col.2, a * cov);
                }
            }
        }
    }
    /// Скруглённый прямоугольник.
    fn round_rect(&mut self, x: f32, y: f32, w: f32, h: f32, rad: f32, col: (f32, f32, f32), a: f32) {
        let x0 = x.max(0.0) as i32;
        let y0 = y.max(0.0) as i32;
        let x1 = (x + w).min(self.w as f32) as i32;
        let y1 = (y + h).min(self.h as f32) as i32;
        for yy in y0..y1 {
            for xx in x0..x1 {
                let d = sd_round_rect(xx as f32 + 0.5, yy as f32 + 0.5, x, y, w, h, rad);
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.over_px(xx, yy, col.0, col.1, col.2, a * cov);
                }
            }
        }
    }
    /// Оружие в прямоугольнике (цвет прямой 0..1). Единый масштаб по bbox — силуэт не сплющивается.
    fn weapon(&mut self, x: f32, y: f32, w: f32, h: f32, kind: u8, col: (f32, f32, f32), a: f32) {
        let polys = weapon_shapes(kind);
        let (mut x0, mut y0, mut x1, mut y1) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
        for p in &polys {
            for &(px, py) in p {
                x0 = x0.min(px);
                y0 = y0.min(py);
                x1 = x1.max(px);
                y1 = y1.max(py);
            }
        }
        let bw = (x1 - x0).max(0.01);
        let bh = (y1 - y0).max(0.01);
        let s = (w / bw).min(h / bh);
        let cx0 = (x0 + x1) * 0.5;
        let cy0 = (y0 + y1) * 0.5;
        let dx = x + w * 0.5;
        let dy = y + h * 0.5;
        let px0 = x.max(0.0) as i32;
        let py0 = y.max(0.0) as i32;
        let px1 = (x + w).min(self.w as f32) as i32;
        let py1 = (y + h).min(self.h as f32) as i32;
        for yy in py0..py1 {
            let uy = (yy as f32 + 0.5 - dy) / s + cy0;
            for xx in px0..px1 {
                let ux = (xx as f32 + 0.5 - dx) / s + cx0;
                let mut m: f32 = 0.0;
                for p in &polys {
                    let d = poly_sdf(ux, uy, p);
                    m = m.max((0.5 - d * s).clamp(0.0, 1.0));
                }
                if m > 0.0 {
                    self.over_px(xx, yy, col.0, col.1, col.2, a * m);
                }
            }
        }
    }
    /// Цифра 3×5 (масштаб cell px).
    fn digit(&mut self, x: i32, y: i32, cell: i32, d: u8, col: (f32, f32, f32), a: f32) {
        const G: [u16; 10] = [
            0b111_101_101_101_111,
            0b010_110_010_010_111,
            0b111_001_111_100_111,
            0b111_001_111_001_111,
            0b101_101_111_001_001,
            0b111_100_111_001_111,
            0b111_100_111_101_111,
            0b111_001_010_010_010,
            0b111_101_111_101_111,
            0b111_101_111_001_111,
        ];
        let bits = G[(d % 10) as usize];
        for row in 0..5 {
            for col_i in 0..3 {
                let bit = (bits >> (14 - (row * 3 + col_i))) & 1;
                if bit == 1 {
                    let rx = x + col_i as i32 * cell;
                    let ry = y + row as i32 * cell;
                    self.round_rect(rx as f32, ry as f32, (cell - 1).max(1) as f32, (cell - 1).max(1) as f32, cell as f32 * 0.35, col, a);
                }
            }
        }
    }
    fn into_img(self) -> Img {
        let mut px = Vec::with_capacity(self.buf.len());
        for (r, g, b, a) in self.buf {
            if a <= 0.0 {
                px.push(0);
                continue;
            }
            // premultiplied → straight
            let un = |v: f32| (v / a).clamp(0.0, 1.0);
            px.push(((a.clamp(0.0, 1.0) * 255.0) as u32) << 24 | (((un(b) * 255.0) as u32) << 16) | (((un(g) * 255.0) as u32) << 8) | (un(r) * 255.0) as u32);
        }
        Img { w: self.w, h: self.h, px }
    }
}

/// Одна иконка оружия (для ячеек в настройках): прозрачный квадратик с оружием по центру.
pub fn render_icon(size: i32, kind: u8, bright: bool) -> Img {
    let mut cv = Canvas::new(size, size);
    let col = if bright {
        (1.0, 1.0, 1.0)
    } else if crate::gfx::dark() {
        (0.88, 0.83, 1.0)
    } else {
        (0.30, 0.18, 0.48)
    };
    let m = size as f32 * 0.10;
    cv.weapon(m, size as f32 * 0.26, size as f32 - 2.0 * m, size as f32 * 0.44, kind, col, 1.0);
    cv.into_img()
}

/// Отрисовать HUD: внешний круг, ячейки по окружности, выбранная в центре.
pub fn render(scale: f32, slots: u8, sel: u8, icons: &[u8; 9]) -> Img {
    let n = ((196.0 * scale).round() as i32).max(96);
    let c = n as f32 / 2.0;
    let mut cv = Canvas::new(n, n);
    let dark = crate::gfx::dark();
    // мягкая тень под кругом
    cv.disc(c, c + n as f32 * 0.02, n as f32 * 0.435, (0.0, 0.0, 0.0), 0.38);
    // сам круг: градиент тёмного стекла
    let top = if dark { (0.13, 0.09, 0.22) } else { (0.20, 0.12, 0.30) };
    let bot = if dark { (0.06, 0.04, 0.13) } else { (0.10, 0.06, 0.19) };
    cv.disc_gradient(c, c, n as f32 * 0.415, top, bot, 0.88);
    cv.ring(c, c, n as f32 * 0.415, (2.4 * scale).max(1.6), (1.0, 1.0, 1.0), 0.22);
    cv.ring(c, c, n as f32 * 0.415 - (7.0 * scale).max(4.0), 1.0 * scale, (1.0, 0.62, 0.85), 0.18);

    let slots = slots.clamp(SLOT_MIN, SLOT_MAX);
    let sel = sel.min(slots - 1);
    let rs = n as f32 * 0.315; // радиус окружности ячеек
    let slot_r = n as f32 * 0.128;
    // выбранная ячейка: в центре крупно
    let sel_icon = icons[sel as usize];
    // сначала ячейки по кругу
    for i in 0..slots as usize {
        let ang = -std::f32::consts::FRAC_PI_2 + i as f32 * (std::f32::consts::TAU / slots as f32);
        let sx = c + rs * ang.cos();
        let sy = c + rs * ang.sin();
        let is_sel = i as u8 == sel;
        if is_sel {
            // розово-малиновое стекло + свечение
            cv.disc(sx, sy, slot_r * 1.18, (0.86, 0.13, 0.45), 0.55);
            cv.disc(sx, sy, slot_r * 1.06, (0.95, 0.23, 0.51), 0.92);
            cv.ring(sx, sy, slot_r * 1.06, (1.8 * scale).max(1.2), (1.0, 1.0, 1.0), 0.55);
        } else {
            cv.disc(sx, sy, slot_r, (1.0, 1.0, 1.0), 0.085);
            cv.ring(sx, sy, slot_r, (1.3 * scale).max(1.0), (1.0, 1.0, 1.0), 0.22);
        }
        let icon_box = slot_r * 1.15;
        let col = if is_sel { (1.0, 1.0, 1.0) } else { (0.93, 0.89, 1.0) };
        cv.weapon(sx - icon_box / 2.0, sy - icon_box / 2.0 - slot_r * 0.12, icon_box, icon_box * 0.72, icons[i], col, if is_sel { 1.0 } else { 0.88 });
        // номер клавиши под иконкой
        let cell = ((slot_r * 0.135).round() as i32).max(2);
        let dw = cell * 3 + cell; // 3 цифры-ячейки + промежутки ~ cell
        let dx = (sx) as i32 - dw / 2 + cell / 2;
        let dy = (sy + slot_r * 0.34) as i32;
        cv.digit(dx, dy, cell, (i + 1) as u8, col, if is_sel { 0.95 } else { 0.7 });
    }
    // центральная композиция: крупная иконка + клавиша
    let icon_box = n as f32 * 0.36;
    cv.weapon(c - icon_box / 2.0, c - icon_box * 0.56, icon_box, icon_box * 0.66, sel_icon, (1.0, 1.0, 1.0), 0.98);
    // пилюля с клавишей
    let pw = n as f32 * 0.21;
    let ph = n as f32 * 0.115;
    let px0 = c - pw / 2.0;
    let py0 = c + n as f32 * 0.115;
    cv.round_rect(px0, py0, pw, ph, ph / 2.0, (0.95, 0.23, 0.51), 0.95);
    let cell = (ph * 0.30).round() as i32;
    let dw = cell * 3 + cell;
    let dx = c as i32 - dw / 2 + cell / 2;
    let dy = (py0 + (ph - cell as f32 * 5.0) / 2.0) as i32;
    cv.digit(dx, dy, cell, sel + 1, (1.0, 1.0, 1.0), 0.98);
    cv.into_img()
}

// ---------------- окно-оверлей (как прицел) ----------------

pub struct Hud {
    pub hwnd: HWND,
    shown: bool,
    key: Option<(u8, u8, [u8; 9], u32)>,
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    if m == WM_NCHITTEST {
        return HTTRANSPARENT as isize;
    }
    DefWindowProcW(h, m, w, l)
}

fn work_area() -> RECT {
    unsafe {
        let mut wa: RECT = std::mem::zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut wa as *mut RECT as _, 0);
        wa
    }
}

impl Hud {
    pub unsafe fn new(hinst: windows_sys::Win32::Foundation::HINSTANCE) -> Hud {
        let cls = gfx::wide(CLASS);
        let mut wc: WNDCLASSEXW = std::mem::zeroed();
        wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
        wc.lpfnWndProc = Some(proc);
        wc.hInstance = hinst;
        wc.lpszClassName = cls.as_ptr();
        RegisterClassExW(&wc);
        let title = gfx::wide("Оружие — автокликер");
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
        Hud { hwnd, shown: false, key: None }
    }

    /// Показывать сейчас?
    pub fn wanted() -> bool {
        ENABLED.load(Relaxed) && SHOW_HUD.load(Relaxed) && (GAME_ACTIVE.load(Relaxed) || !ONLY_GAME.load(Relaxed)) && !CAPTURE_HIDE.load(Relaxed)
    }

    /// Перерисовать при изменении состояния. Дёшево: без изменений — почти ничего не делает.
    pub unsafe fn update(&mut self, scale: f32) {
        if self.hwnd.is_null() {
            return;
        }
        if !Self::wanted() {
            if self.shown {
                ShowWindow(self.hwnd, SW_HIDE);
                self.shown = false;
                self.key = None;
            }
            return;
        }
        let slots = SLOTS.load(Relaxed).clamp(SLOT_MIN, SLOT_MAX);
        let sel = SELECTED.load(Relaxed).min(slots - 1);
        let mut icons = [0u8; 9];
        for i in 0..9 {
            icons[i] = ICONS[i].load(Relaxed).min(WEAPON_COUNT as u8 - 1);
        }
        let key = (slots, sel, icons, (scale * 100.0) as u32);
        if self.shown && self.key == Some(key) {
            SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            return;
        }
        self.key = Some(key);
        let img = render(scale, slots, sel, &icons);
        let wa = work_area();
        let margin = (18.0 * scale) as i32;
        let pos_x = wa.left + margin;
        let pos_y = wa.bottom - img.h - margin;
        // premultiplied BGRA для UpdateLayeredWindow
        let mut premul = Vec::with_capacity(img.px.len());
        for &p in &img.px {
            let a = p >> 24;
            if a == 0 {
                premul.push(0);
                continue;
            }
            let r = (p & 0xFF) * a / 255;
            let g = ((p >> 8) & 0xFF) * a / 255;
            let b = ((p >> 16) & 0xFF) * a / 255;
            // Img — 0xAABBGGRR, а DIB — 0xAARRGGBB
            premul.push(a << 24 | r << 16 | g << 8 | b);
        }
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
            std::ptr::copy_nonoverlapping(premul.as_ptr(), bits as *mut u32, premul.len());
            let old = SelectObject(mem, bmp);
            let dst = POINT { x: pos_x, y: pos_y };
            let sz = SIZE { cx: img.w, cy: img.h };
            let srcp = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(self.hwnd, screen, &dst, &sz, mem, &srcp, 0, &blend, ULW_ALPHA);
            SelectObject(mem, old);
            DeleteObject(bmp);
        }
        DeleteDC(mem);
        ReleaseDC(null_mut(), screen);
        if !self.shown {
            ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            self.shown = true;
        }
        SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }

    /// Круг сейчас на экране?
    pub fn hwnd_shown(&self) -> bool {
        self.shown
    }

    pub unsafe fn keep_on_top(&self) {
        if self.shown {
            SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}
