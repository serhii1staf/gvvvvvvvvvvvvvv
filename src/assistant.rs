//! Живой помощник в углу экрана игры: прозрачный клик-сквозь оверлей (как свой прицел и Crosshair X) —
//! в игру ничего не внедряется, бана нет. Персонаж рисуется покадрово: блочные голова и тело,
//! «живое» лицо (моргает, подмигивает, смотрит по сторонам), встроенные эмоции по ситуации:
//! ИИ думает → руку к подбородку и пузырь «…»; просадка FPS → хмурится, капля пота, подпись «FPS N»;
//! запись/скриншот/повтор сохранены → радость, конфетти и машет; иначе просто живёт.
//! Помощника можно выключить, поменять размер, угол и пряталку на время записи — «Прицел» → «Помощник».

use std::ptr::null_mut;
use std::time::Instant;

use windows_sys::Win32::Foundation::{HWND, POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::gfx;

const W: i32 = 100;
const H: i32 = 134;

#[derive(Clone, Copy, PartialEq)]
enum Mood {
    Idle,
    Wave,
    Think,
    Worry,
    Happy,
}

/// Помощник в углу экрана. `want` — показывать ли; размер 0–2 (С/М/Б); угол 0–3 (↗ ↖ ↘ ↙).
pub struct Assistant {
    hwnd: HWND,
    shown: bool,
    t0: Instant,
    last: Instant,
    happy_until: Option<Instant>,
    prev_mood: Option<Mood>,
    burst_at: Option<Instant>,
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

// ---------- пиксельные помощники ----------

#[inline]
fn put(px: &mut [u32], w: i32, x: i32, y: i32, la: f32, r: f32, g: f32, b: f32) {
    if x < 0 || y < 0 {
        return;
    }
    let i = (y as usize) * (w as usize) + x as usize;
    if i >= px.len() || la <= 0.0 {
        return;
    }
    let s = px[i];
    let a = (s >> 24) as f32 / 255.0;
    let sr = (s & 0xFF) as f32;
    let sg = ((s >> 8) & 0xFF) as f32;
    let sb = ((s >> 16) & 0xFF) as f32;
    let na = la + a * (1.0 - la);
    if na <= 0.0 {
        return;
    }
    let nr = (r * la + sr * a * (1.0 - la)) / na;
    let ng = (g * la + sg * a * (1.0 - la)) / na;
    let nb = (b * la + sb * a * (1.0 - la)) / na;
    px[i] = ((na * 255.0).round().clamp(0.0, 255.0) as u32) << 24
        | (nb.round().clamp(0.0, 255.0) as u32) << 16
        | (ng.round().clamp(0.0, 255.0) as u32) << 8
        | nr.round().clamp(0.0, 255.0) as u32;
}

#[inline]
fn sd_roundrect(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, rad: f32) -> f32 {
    let qx = (px - cx).abs() - (hx - rad);
    let qy = (py - cy).abs() - (hy - rad);
    let ax = qx.max(0.0);
    let ay = qy.max(0.0);
    (ax * ax + ay * ay).sqrt() + qx.max(qy).min(0.0) - rad
}

#[inline]
fn sd_circle(px: f32, py: f32, cx: f32, cy: f32, r: f32) -> f32 {
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt() - r
}

#[inline]
fn sd_capsule(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32, r: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let h = ((pax * bax + pay * bay) / (bax * bax + bay * bay).max(1e-6)).clamp(0.0, 1.0);
    ((pax - bax * h).powi(2) + (pay - bay * h).powi(2)).sqrt() - r
}

#[inline]
fn aa(d: f32) -> f32 {
    (0.5 - d).clamp(0.0, 1.0)
}

fn fill_shape(
    px: &mut [u32],
    w: i32,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    sd: impl Fn(f32, f32) -> f32,
    col: (f32, f32, f32),
    alpha: f32,
) {
    let (r, g, b) = col;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let d = sd(x as f32 + 0.5, y as f32 + 0.5);
            if d < 1.0 {
                put(px, w, x, y, aa(d) * alpha, r, g, b);
            }
        }
    }
}

fn stroke_shape(
    px: &mut [u32],
    w: i32,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    sd: impl Fn(f32, f32) -> f32,
    col: (f32, f32, f32),
    width: f32,
    alpha: f32,
) {
    let (r, g, b) = col;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let d = sd(x as f32 + 0.5, y as f32 + 0.5).abs() - width * 0.5;
            if d < 1.0 {
                put(px, w, x, y, aa(d) * alpha, r, g, b);
            }
        }
    }
}

// ---------- мини-шрифт 3×5 ----------

fn glyph(c: char) -> [u8; 5] {
    match c {
        '0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        '2' => [0b111, 0b001, 0b111, 0b100, 0b111],
        '3' => [0b111, 0b001, 0b111, 0b001, 0b111],
        '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        '5' => [0b111, 0b100, 0b111, 0b001, 0b111],
        '6' => [0b111, 0b100, 0b111, 0b101, 0b111],
        '7' => [0b111, 0b001, 0b010, 0b010, 0b010],
        '8' => [0b111, 0b101, 0b111, 0b101, 0b111],
        '9' => [0b111, 0b101, 0b111, 0b001, 0b111],
        'F' => [0b111, 0b100, 0b111, 0b100, 0b100],
        'P' => [0b111, 0b101, 0b111, 0b100, 0b100],
        'S' => [0b111, 0b100, 0b111, 0b001, 0b111],
        '!' => [0b010, 0b010, 0b010, 0b000, 0b010],
        '.' => [0b000, 0b000, 0b000, 0b000, 0b010],
        _ => [0, 0, 0, 0, 0],
    }
}

fn text3x5(px: &mut [u32], w: i32, s: &str, x: i32, y: i32, scale: i32, col: (u8, u8, u8), alpha: f32) {
    let (r, g, b) = (col.0 as f32, col.1 as f32, col.2 as f32);
    let mut cx = x;
    for ch in s.chars() {
        let gl = glyph(ch);
        for (row, bits) in gl.iter().enumerate() {
            for col_i in 0..3 {
                if bits >> (2 - col_i) & 1 == 1 {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            put(px, w, cx + col_i * scale + dx, y + row as i32 * scale + dy, alpha, r, g, b);
                        }
                    }
                }
            }
        }
        cx += 4 * scale;
    }
}

fn text3x5_w(s: &str, scale: i32) -> i32 {
    s.chars().count() as i32 * 4 * scale - scale
}

/// Четырехлучевая «звёздочка»: ядро + скрещённые лучи. Силуэт используем для искр и награды.
fn star_shape(px: f32, py: f32, cx: f32, cy: f32, r: f32) -> f32 {
    let diag = sd_capsule(px, py, cx - r, cy - r, cx + r, cy + r, r * 0.24)
        .min(sd_capsule(px, py, cx - r, cy + r, cx + r, cy - r, r * 0.24));
    let cross = sd_capsule(px, py, cx, cy - r * 1.5, cx, cy + r * 1.5, r * 0.28)
        .min(sd_capsule(px, py, cx - r * 1.5, cy, cx + r * 1.5, cy, r * 0.28));
    sd_circle(px, py, cx, cy, r * 0.46).min(diag).min(cross)
}

/// Мягкий блик: закрашенный кружок низкой альфы (для свечения под искрой).
fn glow_circle(px: &mut [u32], w: i32, h: i32, cx: f32, cy: f32, r: f32, col: (f32, f32, f32), alpha: f32) {
    let r_i = (r + 1.0).ceil() as i32;
    let x0 = (cx as i32 - r_i).max(0);
    let y0 = (cy as i32 - r_i).max(0);
    let x1 = (cx as i32 + r_i).min(w - 1);
    let y1 = (cy as i32 + r_i).min(h - 1);
    for y in y0..=y1 {
        for x in x0..=x1 {
            let d = (((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt()) / r;
            if d <= 1.0 {
                put(px, w, x, y, (1.0 - d) * alpha * 0.5, col.0, col.1, col.2);
            }
        }
    }
}

// ---------- персонаж ----------

const SKIN: (f32, f32, f32) = (240.0, 200.0, 170.0);
const SKIN_D: (f32, f32, f32) = (190.0, 146.0, 118.0);
const HOOD: (f32, f32, f32) = (74.0, 122.0, 229.0);
const HOOD_D: (f32, f32, f32) = (45.0, 84.0, 175.0);
const PANTS: (f32, f32, f32) = (30.0, 34.0, 48.0);
const SHOE: (f32, f32, f32) = (232.0, 236.0, 244.0);
const BUBBLE: (f32, f32, f32) = (248.0, 250.0, 255.0);
const BUBBLE_D: (f32, f32, f32) = (40.0, 46.0, 60.0);
const AMBER: (f32, f32, f32) = (206.0, 146.0, 64.0);
const GREEN: (f32, f32, f32) = (66.0, 153.0, 99.0);
const FACE: (f32, f32, f32) = (40.0, 34.0, 30.0);
const CONFETTI: [(f32, f32, f32); 4] = [(110.0, 156.0, 246.0), (248.0, 250.0, 255.0), (66.0, 153.0, 99.0), (246.0, 214.0, 130.0)];

struct Pose {
    bob: f32,
    l_elbow: (f32, f32),
    l_hand: (f32, f32),
    r_elbow: (f32, f32),
    r_hand: (f32, f32),
}

fn pose(mood: Mood, t: f32) -> Pose {
    match mood {
        Mood::Idle => Pose {
            bob: (t * 1.7).sin() * 2.1,
            l_elbow: (22.0, 68.0),
            l_hand: (19.0, 84.0),
            r_elbow: (66.0, 68.0),
            r_hand: (69.0, 84.0),
        },
        Mood::Wave => {
            let w = (t * 5.0).sin() * 10.0;
            Pose {
                bob: (t * 1.7).sin() * 1.8,
                l_elbow: (22.0, 68.0),
                l_hand: (19.0, 84.0),
                r_elbow: (74.0, 50.0),
                r_hand: (73.0 + w * 0.35, 27.0 + w.abs() * 0.18),
            }
        }
        Mood::Think => Pose {
            bob: (t * 1.3).sin() * 1.4,
            l_elbow: (22.0, 68.0),
            l_hand: (19.0, 84.0),
            r_elbow: (76.0, 70.0),
            r_hand: (56.0, 47.0),
        },
        Mood::Worry => Pose {
            bob: (t * 5.5).sin() * 0.8,
            l_elbow: (21.0, 67.0),
            l_hand: (24.0, 82.0),
            r_elbow: (67.0, 67.0),
            r_hand: (64.0, 82.0),
        },
        Mood::Happy => {
            let b = (t * 4.2).sin().abs() * 5.0;
            let swing = (t * 4.2).sin() * 6.0;
            Pose {
                bob: -b,
                l_elbow: (18.0 + swing * 0.3, 47.0),
                l_hand: (24.0 + swing, 31.0),
                r_elbow: (70.0 - swing * 0.3, 47.0),
                r_hand: (64.0 - swing, 31.0),
            }
        }
    }
}

fn blink_factor(t: f32) -> f32 {
    let dt = t % 4.3;
    if dt < 0.13 {
        let u = (dt - 0.065) / 0.065;
        1.0 - 0.85 * (1.0 - u.abs()).max(0.0)
    } else {
        1.0
    }
}

/// Подмигнуть (один глаз) — раз в ~13 с. Возвращает (левый, правый) множитель открытости глаза.
fn wink(t: f32) -> (f32, f32) {
    let dt = t % 13.0;
    if dt < 0.42 {
        (0.12, 1.0)
    } else {
        (1.0, 1.0)
    }
}

impl Assistant {
    pub unsafe fn new(hinst: windows_sys::Win32::Foundation::HINSTANCE) -> Assistant {
        let cls = gfx::wide("AutoClickerAssistant");
        let mut wc: WNDCLASSEXW = std::mem::zeroed();
        wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
        wc.lpfnWndProc = Some(proc);
        wc.hInstance = hinst;
        wc.lpszClassName = cls.as_ptr();
        RegisterClassExW(&wc);
        let title = gfx::wide("Помощник автокликера");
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
        let t0 = Instant::now();
        Assistant { hwnd, shown: false, t0, last: t0, happy_until: None, prev_mood: None, burst_at: None }
    }

    pub fn poke_happy(&mut self) {
        self.happy_until = Some(Instant::now() + std::time::Duration::from_secs_f32(4.5));
    }

    /// `want` — показывать ли; `size` 0–2; `corner` 0–3 (↗ ↖ ↘ ↙).
    pub unsafe fn update(&mut self, want: bool, fps: Option<u32>, fps_hot: bool, busy: bool, size: u8, corner: u8, scale: f32) {
        if self.hwnd.is_null() {
            return;
        }
        if !want {
            if self.shown {
                ShowWindow(self.hwnd, SW_HIDE);
                self.shown = false;
            }
            return;
        }
        let now = Instant::now();
        if now.duration_since(self.last).as_millis() < 50 {
            return; // ~20 кадров в секунду: плавно, и на игру почти не грузит
        }
        self.last = now;
        let t = now.duration_since(self.t0).as_secs_f32();
        let mood = if self.happy_until.is_some_and(|u| now < u) {
            Mood::Happy
        } else if busy {
            Mood::Think
        } else if fps_hot {
            Mood::Worry
        } else {
            let cyc = t % 41.0;
            if cyc > 35.0 && cyc < 38.4 {
                Mood::Wave
            } else {
                Mood::Idle
            }
        };
        if self.prev_mood != Some(mood) {
            self.prev_mood = Some(mood);
            self.burst_at = Some(now);
        }
        let burst = self.burst_at.map(|b| (now - b).as_secs_f32()).filter(|&s| s < 1.15);
        let k_mul = [1.15f32, 1.6, 2.15][size.min(2) as usize];
        let img = self.render(t, mood, fps, k_mul, burst);
        let mr = monitor_rect();
        let m = (14.0 * scale).round() as i32;
        let (x, y) = match corner.min(3) {
            0 => (mr.right - img.w - m, mr.top + m),
            1 => (mr.left + m, mr.top + m),
            2 => (mr.right - img.w - m, mr.bottom - img.h - m),
            _ => (mr.left + m, mr.bottom - img.h - m),
        };
        self.push(&img, x, y);
        if !self.shown {
            ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            self.shown = true;
        }
    }

    pub unsafe fn keep_on_top(&self) {
        if self.shown {
            SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    fn push(&self, img: &gfx::Img, x: i32, y: i32) {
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
        unsafe {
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

    fn render(&self, t: f32, mood: Mood, fps: Option<u32>, k_mul: f32, burst: Option<f32>) -> gfx::Img {
        let k = k_mul;
        let w = (W as f32 * k) as i32;
        let h = (H as f32 * k) as i32;
        let mut px = vec![0u32; (w * h) as usize];
        let p = pose(mood, t);
        let bob = p.bob.round() * k / 1.6; // целые пиксели — без «дрожания» краёв
        // тень под ногами
        fill_shape(
            &mut px, w,
            (14.0 * k) as i32, (112.0 * k) as i32, (74.0 * k) as i32, (124.0 * k) as i32,
            |x, y| (x - 44.0 * k).powi(2) / (26.0 * k).powi(2) + (y - 118.0 * k).powi(2) / (4.5 * k).powi(2) - 1.0,
            (0.0, 0.0, 0.0),
            0.32,
        );
        // конфетти в радости — падает сверху, покачиваясь
        if mood == Mood::Happy {
            for i in 0..14u32 {
                let seed = (i as u32).wrapping_mul(2654435761) >> 8;
                let base_x = 12.0 + (seed % 76) as f32;
                let fall = (t * 0.85 + (seed % 97) as f32 / 41.0) % 2.4;
                let sway = (t * 2.2 + i as f32 * 1.7).sin() * 4.0;
                let cy = fall * 46.0;
                let alpha = (2.2 - fall).clamp(0.0, 1.0) * (fall / 0.25).clamp(0.0, 1.0);
                if alpha <= 0.02 {
                    continue;
                }
                let col = CONFETTI[(seed % 4) as usize];
                fill_shape(
                    &mut px, w,
                    ((base_x + sway - 1.6) * k) as i32, (cy * k) as i32, ((base_x + sway + 1.6) * k) as i32, ((cy + 2.6) * k) as i32,
                    |x, y| {
                        sd_roundrect(
                            x, y,
                            (base_x + sway) * k, (cy + 1.3) * k,
                            1.6 * k, 1.3 * k,
                            0.5 * k,
                        )
                    },
                    col,
                    alpha * 0.95,
                );
            }
        }
        // ноги
        for side in [-1.0f32, 1.0] {
            let cx = 44.0 * k + side * 8.0 * k;
            let top = 80.0 * k + bob;
            let bot = 106.0 * k + bob;
            fill_shape(
                &mut px, w,
                (cx - 6.5 * k) as i32, top as i32, (cx + 6.5 * k) as i32, bot as i32,
                |x, y| sd_roundrect(x, y, cx, (top + bot) / 2.0, 5.5 * k, (bot - top) / 2.0, 4.0 * k),
                PANTS,
                1.0,
            );
            fill_shape(
                &mut px, w,
                (cx - 7.0 * k) as i32, (bot - 4.0 * k) as i32, (cx + 7.0 * k) as i32, (bot + 3.5 * k) as i32,
                |x, y| sd_roundrect(x, y, cx, bot, 6.5 * k, 3.6 * k, 3.0 * k),
                SHOE,
                1.0,
            );
        }
        // руки (капсулы), кисти — поверх всего в конце
        let (sl, sr) = ((26.0 * k, 58.0 * k + bob), (62.0 * k, 58.0 * k + bob));
        let le = (p.l_elbow.0 * k, p.l_elbow.1 * k + bob);
        let lh = (p.l_hand.0 * k, p.l_hand.1 * k + bob);
        let re = (p.r_elbow.0 * k, p.r_elbow.1 * k + bob);
        let rh = (p.r_hand.0 * k, p.r_hand.1 * k + bob);
        for (sh, el, ha) in [(sl, le, lh), (sr, re, rh)] {
            fill_shape(
                &mut px, w,
                0, 0, w - 1, h - 1,
                |x, y| sd_capsule(x, y, sh.0, sh.1, el.0, el.1, 5.2 * k).min(sd_capsule(x, y, el.0, el.1, ha.0, ha.1, 4.6 * k)),
                HOOD,
                1.0,
            );
            fill_shape(
                &mut px, w,
                0, 0, w - 1, h - 1,
                |x, y| sd_capsule(x, y, el.0, el.1, ha.0, ha.1, 4.6 * k) + 2.4 * k,
                HOOD_D,
                0.35,
            );
        }
        // торс
        let torso = |x: f32, y: f32| sd_roundrect(x, y, 44.0 * k, 67.5 * k + bob, 17.5 * k, 16.0 * k, 9.0 * k);
        fill_shape(&mut px, w, 0, 0, w - 1, h - 1, torso, HOOD, 1.0);
        stroke_shape(&mut px, w, 0, 0, w - 1, h - 1, torso, HOOD_D, 1.6 * k, 0.9);
        // карман «кенгуру»
        fill_shape(
            &mut px, w,
            (32.0 * k) as i32, (70.0 * k + bob) as i32, (56.0 * k) as i32, (82.0 * k + bob) as i32,
            |x, y| sd_roundrect(x, y, 44.0 * k, 76.0 * k + bob, 12.0 * k, 5.5 * k, 3.0 * k),
            HOOD_D,
            0.35,
        );
        // шея
        fill_shape(
            &mut px, w,
            (39.0 * k) as i32, (44.0 * k + bob) as i32, (49.0 * k) as i32, (54.0 * k + bob) as i32,
            |x, y| sd_roundrect(x, y, 44.0 * k, 49.0 * k + bob, 5.0 * k, 5.0 * k, 2.0 * k),
            SKIN_D,
            1.0,
        );
        // голова
        let hy = 31.0 * k + bob;
        let head_sd = |x: f32, y: f32| sd_roundrect(x, y, 44.0 * k, hy, 18.5 * k, 16.5 * k, 8.5 * k);
        fill_shape(&mut px, w, 0, 0, w - 1, h - 1, head_sd, SKIN, 1.0);
        stroke_shape(&mut px, w, 0, 0, w - 1, h - 1, head_sd, SKIN_D, 1.6 * k, 0.85);
        // лицо: блуждающий взгляд + моргание + подмигивание
        let blink = blink_factor(t);
        let (lw, rw) = wink(t);
        let look = (t * 0.47).sin() * 1.1 * k; // глаза плавно смотрят по сторонам
        for (ex, side) in [(37.5 * k, lw), (50.5 * k, rw)] {
            let ex = ex + look;
            let eh = 4.6 * k * blink * side;
            fill_shape(
                &mut px, w,
                (ex - 2.3 * k) as i32, (hy - 6.0 * k) as i32, (ex + 2.3 * k) as i32, (hy + 4.0 * k) as i32,
                |x, y| sd_roundrect(x, y, ex, hy - 1.2 * k, 2.0 * k, (eh / 2.0).max(0.35 * k), 1.0 * k),
                FACE,
                1.0,
            );
        }
        // выражение рта и бровей по настроению
        match mood {
            Mood::Worry => {
                // брови домиком
                fill_shape(
                    &mut px, w,
                    (31.0 * k) as i32, (hy - 10.0 * k) as i32, (43.0 * k) as i32, (hy - 3.0 * k) as i32,
                    |x, y| sd_capsule(x, y, 32.5 * k, hy - 9.0 * k, 41.5 * k, hy - 6.2 * k, 1.15 * k),
                    FACE,
                    0.9,
                );
                fill_shape(
                    &mut px, w,
                    (45.0 * k) as i32, (hy - 10.0 * k) as i32, (57.0 * k) as i32, (hy - 3.0 * k) as i32,
                    |x, y| sd_capsule(x, y, 55.5 * k, hy - 9.0 * k, 46.5 * k, hy - 6.2 * k, 1.15 * k),
                    FACE,
                    0.9,
                );
                // волнистый рот
                stroke_shape(
                    &mut px, w,
                    (36.0 * k) as i32, (hy + 5.0 * k) as i32, (52.0 * k) as i32, (hy + 9.5 * k) as i32,
                    |x, y| {
                        let yy = hy + 7.2 * k + (x - 44.0 * k) * 0.55 + ((x - 44.0 * k) / 3.1 * k * 0.5).sin() * 1.6 * k;
                        (y - yy).abs() - 0.9 * k
                    },
                    FACE,
                    1.6 * k,
                    0.9,
                );
                // капля пота (пульсирует)
                let pulse = 0.75 + 0.25 * (t * 3.0).sin();
                let dx0 = 61.5 * k;
                let dy0 = hy - 5.0 * k;
                fill_shape(
                    &mut px, w,
                    (dx0 - 3.0 * k) as i32, (dy0 - 6.5 * k) as i32, (dx0 + 3.0 * k) as i32, (dy0 + 3.5 * k) as i32,
                    |x, y| sd_circle(x, y, dx0, dy0, 2.7 * k).min(sd_capsule(x, y, dx0, dy0 - 6.2 * k, dx0, dy0 - 1.0 * k, 1.05 * k)),
                    (150.0, 216.0, 255.0),
                    0.92 * pulse,
                );
            }
            Mood::Happy => {
                stroke_shape(
                    &mut px, w,
                    (33.0 * k) as i32, (hy + 2.0 * k) as i32, (55.0 * k) as i32, (hy + 12.5 * k) as i32,
                    |x, y| {
                        let d = ((x - 44.0 * k).powi(2) + (y - hy - 2.5 * k).powi(2)).sqrt() - 7.6 * k;
                        if y > hy + 3.0 * k { d } else { 99.0 }
                    },
                    FACE,
                    2.3 * k,
                    0.95,
                );
                // звёздочки по орбите вокруг головы (7 штук, крутятся) + мягкое свечение
                for i in 0..7u32 {
                    let a0 = t * 2.3 + i as f32 * std::f32::consts::TAU / 7.0;
                    let sx = 44.0 * k + a0.cos() * 26.5 * k;
                    let sy = hy + a0.sin() * 22.5 * k;
                    let pulse = 0.55 + 0.45 * (t * 3.1 + i as f32 * 1.9).sin();
                    if pulse <= 0.12 {
                        continue;
                    }
                    glow_circle(&mut px, w, h, sx, sy, 5.0 * k, (255.0, 224.0, 130.0), pulse * 0.8);
                    fill_shape(
                        &mut px, w,
                        (sx - 5.0 * k) as i32, (sy - 6.5 * k) as i32, (sx + 5.0 * k) as i32, (sy + 6.5 * k) as i32,
                        |x, y| star_shape(x, y, sx, sy, 3.4 * k),
                        (255.0, 240.0, 170.0),
                        pulse,
                    );
                }
            }
            Mood::Think => {
                // бровь-домик с одной стороны (прищур) + пузырь «…»
                stroke_shape(
                    &mut px, w,
                    (49.0 * k) as i32, (hy - 9.0 * k) as i32, (57.0 * k) as i32, (hy - 5.5 * k) as i32,
                    |x, y| sd_capsule(x, y, 50.0 * k, hy - 8.4 * k, 56.0 * k, hy - 6.4 * k, 0.8 * k),
                    FACE,
                    1.5 * k,
                    0.85,
                );
                // спокойный рот — короткая черта
                fill_shape(
                    &mut px, w,
                    (39.0 * k) as i32, (hy + 6.0 * k) as i32, (49.0 * k) as i32, (hy + 8.0 * k) as i32,
                    |x, y| sd_capsule(x, y, 40.0 * k, hy + 7.0 * k, 48.0 * k, hy + 7.0 * k, 0.85 * k),
                    FACE,
                    0.85,
                );
                let bx0 = 56.0 * k;
                let bx1 = 97.0 * k;
                let by0 = 0.0;
                let by1 = 15.0 * k;
                fill_shape(
                    &mut px, w,
                    bx0 as i32, by0 as i32, bx1 as i32, by1 as i32,
                    |x, y| sd_roundrect(x, y, (bx0 + bx1) / 2.0, (by0 + by1) / 2.0, (bx1 - bx0) / 2.0, (by1 - by0) / 2.0, 6.0 * k),
                    BUBBLE,
                    0.94,
                );
                stroke_shape(
                    &mut px, w,
                    bx0 as i32, by0 as i32, bx1 as i32, by1 as i32,
                    |x, y| sd_roundrect(x, y, (bx0 + bx1) / 2.0, (by0 + by1) / 2.0, (bx1 - bx0) / 2.0, (by1 - by0) / 2.0, 6.0 * k),
                    BUBBLE_D,
                    1.3 * k,
                    0.9,
                );
                let dots = ((t * 1.6) as i32 % 4).max(1);
                for i in 0..dots {
                    let dxc = (66.5 + i as f32 * 9.0) * k;
                    let dy = 7.5 * k + ((t * 2.6 + i as f32 * 0.9).sin() * 1.1 * k);
                    fill_shape(
                        &mut px, w,
                        (dxc - 2.2 * k) as i32, (dy - 2.2 * k) as i32, (dxc + 2.2 * k) as i32, (dy + 2.2 * k) as i32,
                        |x, y| sd_circle(x, y, dxc, dy, 1.7 * k),
                        BUBBLE_D,
                        1.0,
                    );
                }
                fill_shape(
                    &mut px, w,
                    (51.0 * k) as i32, (14.0 * k) as i32, (58.0 * k) as i32, (21.0 * k) as i32,
                    |x, y| sd_circle(x, y, 54.5 * k, 17.5 * k, 2.6 * k),
                    BUBBLE,
                    0.94,
                );
                fill_shape(
                    &mut px, w,
                    (44.0 * k) as i32, (20.0 * k) as i32, (50.0 * k) as i32, (26.0 * k) as i32,
                    |x, y| sd_circle(x, y, 47.0 * k, 23.0 * k, 1.5 * k),
                    BUBBLE,
                    0.94,
                );
            }
            _ => {
                // спокойная дружелюбная улыбка
                stroke_shape(
                    &mut px, w,
                    (37.0 * k) as i32, (hy + 3.0 * k) as i32, (51.0 * k) as i32, (hy + 10.0 * k) as i32,
                    |x, y| {
                        let d = ((x - 44.0 * k).powi(2) + (y - hy - 2.0 * k).powi(2)).sqrt() - 5.2 * k;
                        if y > hy + 3.5 * k { d } else { 99.0 }
                    },
                    FACE,
                    1.5 * k,
                    0.8,
                );
            }
        }
        // кисти — поверх всего тела и головы (рукой у подбородка, радость, мах)
        for ha in [lh, rh] {
            fill_shape(
                &mut px, w,
                0, 0, w - 1, h - 1,
                |x, y| sd_circle(x, y, ha.0, ha.1, 4.6 * k),
                SKIN,
                1.0,
            );
            stroke_shape(
                &mut px, w,
                0, 0, w - 1, h - 1,
                |x, y| sd_circle(x, y, ha.0, ha.1, 4.6 * k),
                SKIN_D,
                1.2 * k,
                0.8,
            );
        }
        // пузырь «FPS N» при просадке
        if mood == Mood::Worry {
            let s = fps.map(|f| format!("FPS {f}")).unwrap_or_else(|| "FPS !".into());
            let sc = (1.5 * k) as i32;
            let tw = text3x5_w(&s, sc);
            let bx1 = 98.0 * k;
            let bx0 = (bx1 - tw as f32 - 9.0 * k).max(56.0 * k);
            let by0 = 0.0;
            let by1 = 13.5 * k;
            fill_shape(
                &mut px, w,
                bx0 as i32, by0 as i32, bx1 as i32, by1 as i32,
                |x, y| sd_roundrect(x, y, (bx0 + bx1) / 2.0, (by0 + by1) / 2.0, (bx1 - bx0) / 2.0, (by1 - by0) / 2.0, 5.5 * k),
                (30.0, 34.0, 48.0),
                0.9,
            );
            stroke_shape(
                &mut px, w,
                bx0 as i32, by0 as i32, bx1 as i32, by1 as i32,
                |x, y| sd_roundrect(x, y, (bx0 + bx1) / 2.0, (by0 + by1) / 2.0, (bx1 - bx0) / 2.0, (by1 - by0) / 2.0, 5.5 * k),
                AMBER,
                1.3 * k,
                0.95,
            );
            text3x5(&mut px, w, &s, ((bx0 + bx1) / 2.0 - tw as f32 / 2.0) as i32, (2.6 * k) as i32, sc, (255, 214, 130), 1.0);
            fill_shape(
                &mut px, w,
                (51.0 * k) as i32, (11.0 * k) as i32, (58.0 * k) as i32, (18.0 * k) as i32,
                |x, y| sd_circle(x, y, 54.5 * k, 14.5 * k, 2.3 * k),
                (30.0, 34.0, 48.0),
                0.9,
            );
        }
        // ---------- искры и мерцание ----------
        // мерцание: редкие звёздочки вокруг персонажа в спокойном режиме
        if mood == Mood::Idle || mood == Mood::Wave {
            for slot in 0..2u32 {
                let cycle = 5.3 + slot as f32 * 3.1;
                let local = (t + slot as f32 * 2.65) % cycle;
                if local < 1.25 {
                    let seed = ((t / cycle) as u32).wrapping_mul(2654435761).wrapping_add(slot.wrapping_add(7));
                    let ang = (seed % 628) as f32 / 100.0;
                    let rad = (16.0 + (seed % 40) as f32) * k;
                    let sx = 44.0 * k + ang.cos() * rad;
                    let sy = (46.0 * k + bob) + ang.sin() * rad * 1.35;
                    let u = local / 1.25;
                    let alpha = (u * std::f32::consts::PI).sin();
                    glow_circle(&mut px, w, h, sx, sy, 3.2 * k, (200.0, 220.0, 255.0), alpha * 0.65);
                    fill_shape(
                        &mut px, w,
                        (sx - 3.4 * k) as i32, (sy - 4.6 * k) as i32, (sx + 3.4 * k) as i32, (sy + 4.6 * k) as i32,
                        |x, y| star_shape(x, y, sx, sy, 2.3 * k),
                        (215.0, 232.0, 255.0),
                        alpha,
                    );
                }
            }
        }
        // «салют» при смене эмоции — разлетающиеся звёздочки
        if let Some(bs) = burst {
            if bs < 1.1 {
                let u = (bs / 1.1).clamp(0.0, 1.0);
                let ease = 1.0 - (1.0 - u).powi(3);
                let alpha = (1.0 - u).powf(1.35);
                let cy = 34.0 * k + bob;
                for i in 0..9u32 {
                    let ang = i as f32 * std::f32::consts::TAU / 9.0 + 0.42;
                    let dist = (7.0 + ease * 30.0) * k;
                    let sx = 44.0 * k + ang.cos() * dist;
                    let sy = cy + ang.sin() * dist * 0.85;
                    glow_circle(&mut px, w, h, sx, sy, 3.0 * k, (255.0, 226.0, 140.0), alpha * 0.7);
                    fill_shape(
                        &mut px, w,
                        (sx - 3.0 * k) as i32, (sy - 4.0 * k) as i32, (sx + 3.0 * k) as i32, (sy + 4.0 * k) as i32,
                        |x, y| star_shape(x, y, sx, sy, 2.15 * k * (1.0 - u * 0.35)),
                        (255.0, 238.0, 176.0),
                        alpha,
                    );
                }
            }
        }
        // плашка с текущим FPS внизу
        if let Some(f) = fps {
            let s = format!("FPS {f}");
            let sc = (1.5 * k) as i32;
            let tw = text3x5_w(&s, sc);
            let px_w = tw + (10.0 * k) as i32;
            let x0 = (44.0 * k - px_w as f32 / 2.0) as i32;
            let y0 = (124.0 * k) as i32;
            let x1 = x0 + px_w;
            let y1 = y0 + (9.5 * k) as i32;
            let col = if f < 45 { AMBER } else { GREEN };
            fill_shape(
                &mut px, w,
                x0, y0, x1, y1,
                |x, y| sd_roundrect(x, y, (x0 + x1) as f32 / 2.0, (y0 + y1) as f32 / 2.0, px_w as f32 / 2.0, (y1 - y0) as f32 / 2.0, (y1 - y0) as f32 / 2.0),
                (20.0, 24.0, 34.0),
                0.88,
            );
            text3x5(&mut px, w, &s, (44.0 * k) as i32 - tw / 2, y0 + (2.2 * k) as i32, sc, (col.0 as u8, col.1 as u8, col.2 as u8), 1.0);
        }
        gfx::Img { w, h, px }
    }
}
