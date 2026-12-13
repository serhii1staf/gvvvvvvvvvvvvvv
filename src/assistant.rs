//! Живой помощник в правом верхнем углу экрана: прозрачный клик-сквозь оверлей поверх игры
//! (как свой прицел и Crosshair X) — в игру ничего не внедряется, бана нет.
//! Персонаж рисуется покадрово: голова — твой аватар Roblox (headshot, подгружается программой),
//! тело, руки, пузырь с мыслями и подпись — процедурно. Реагирует на то, что реально происходит:
//! ИИ думает → руку к подбородку и пузырь «…»; FPS просел (сторож просадок) → беспокоится и
//! пишет «FPS 38»; сохранили запись/скриншот → радуется и машет; иначе просто дышит и моргает.

use std::ptr::null_mut;
use std::time::Instant;

use windows_sys::Win32::Foundation::{HWND, POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::gfx::{self, Img};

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

/// Помощник в правом верхнем углу. `update` — каждый квант главного цикла (сама решит, пора ли перерисовать).
pub struct Assistant {
    hwnd: HWND,
    shown: bool,
    t0: Instant,
    last: Instant,
    happy_until: Option<Instant>,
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

// ---------- пиксельные помощники (прямо в Img, «over» как в xhair::render) ----------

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

/// Залить SDF-форму цветом (с 1px сглаживанием) в пределах прямоугольника.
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

/// Контур (обводка) SDF-формы.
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

// ---------- мини-шрифт 3×5: цифры, FPS, !, . ----------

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

// ---------- персонаж ----------

const SKIN: (f32, f32, f32) = (240.0, 200.0, 170.0);
const SKIN_D: (f32, f32, f32) = (190.0, 146.0, 118.0);
const HOOD: (f32, f32, f32) = (74.0, 122.0, 229.0);
const HOOD_D: (f32, f32, f32) = (45.0, 84.0, 175.0);
const PANTS: (f32, f32, f32) = (30.0, 34.0, 48.0);
const PANTS_D: (f32, f32, f32) = (18.0, 21.0, 30.0);
const SHOE: (f32, f32, f32) = (232.0, 236.0, 244.0);
const BUBBLE: (f32, f32, f32) = (248.0, 250.0, 255.0);
const BUBBLE_D: (f32, f32, f32) = (40.0, 46.0, 60.0);
const AMBER: (f32, f32, f32) = (206.0, 146.0, 64.0);
const GREEN: (f32, f32, f32) = (66.0, 153.0, 99.0);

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
            bob: (t * 1.7).sin() * 1.6,
            l_elbow: (22.0, 68.0),
            l_hand: (19.0, 84.0),
            r_elbow: (66.0, 68.0),
            r_hand: (69.0, 84.0),
        },
        Mood::Wave => {
            let w = (t * 9.0).sin() * 8.0;
            Pose {
                bob: (t * 1.7).sin() * 1.4,
                l_elbow: (22.0, 68.0),
                l_hand: (19.0, 84.0),
                r_elbow: (74.0, 50.0),
                r_hand: (72.0 + w * 0.4, 28.0 + w * 0.25),
            }
        }
        Mood::Think => Pose {
            bob: (t * 1.3).sin() * 1.1,
            l_elbow: (22.0, 68.0),
            l_hand: (19.0, 84.0),
            r_elbow: (76.0, 70.0),
            r_hand: (56.0, 47.0), // кисть у подбородка
        },
        Mood::Worry => Pose {
            bob: (t * 8.0).sin() * 0.7,
            l_elbow: (21.0, 67.0),
            l_hand: (24.0, 82.0),
            r_elbow: (67.0, 67.0),
            r_hand: (64.0, 82.0),
        },
        Mood::Happy => {
            let b = (t * 5.5).sin().abs() * 4.0;
            Pose {
                bob: -b,
                l_elbow: (18.0, 48.0),
                l_hand: (24.0, 32.0),
                r_elbow: (70.0, 48.0),
                r_hand: (64.0, 32.0),
            }
        }
    }
}

fn blink_factor(t: f32) -> f32 {
    let dt = t % 4.3;
    if dt < 0.13 {
        let u = (dt - 0.065) / 0.065;
        1.0 - 0.30 * (1.0 - u.abs()).max(0.0)
    } else {
        1.0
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
        Assistant { hwnd, shown: false, t0, last: t0, happy_until: None }
    }

    pub fn poke_happy(&mut self) {
        self.happy_until = Some(Instant::now() + std::time::Duration::from_secs_f32(4.5));
    }

    /// `want` — показывать ли (игра Roblox на экране и не идёт запись). `head` — headshot-аватар (если уже скачался).
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn update(
        &mut self,
        want: bool,
        head: Option<&Img>,
        busy: bool,
        fps_hot: bool,
        fps: Option<u32>,
        scale: f32,
    ) {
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
        if now.duration_since(self.last).as_millis() < 66 {
            return; // ~15 кадров в секунду достаточно, чтобы «жить»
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
            let cyc = t % 47.0;
            if cyc > 41.0 && cyc < 44.0 {
                Mood::Wave
            } else {
                Mood::Idle
            }
        };
        let img = self.render(t, mood, head, fps);
        let mr = monitor_rect();
        let m = (14.0 * scale).round() as i32;
        let x = mr.right - img.w - m;
        let y = mr.top + m;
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

    fn push(&self, img: &Img, x: i32, y: i32) {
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

    fn render(&self, t: f32, mood: Mood, head: Option<&Img>, fps: Option<u32>) -> Img {
        let w = (W as f32 * 1.6) as i32;
        let h = (H as f32 * 1.6) as i32;
        let k = w as f32 / W as f32;
        let mut px = vec![0u32; (w * h) as usize];
        let p = pose(mood, t);
        let bob = p.bob * k;
        // тень под ногами
        fill_shape(
            &mut px, w,
            (14.0 * k) as i32, (112.0 * k) as i32, (74.0 * k) as i32, (124.0 * k) as i32,
            |x, y| (x - 44.0 * k).powi(2) / (26.0 * k).powi(2) + (y - 118.0 * k).powi(2) / (4.5 * k).powi(2) - 1.0,
            (0.0, 0.0, 0.0),
            0.32,
        );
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
            // обувь
            fill_shape(
                &mut px, w,
                (cx - 7.0 * k) as i32, (bot - 4.0 * k) as i32, (cx + 7.0 * k) as i32, (bot + 3.5 * k) as i32,
                |x, y| sd_roundrect(x, y, cx, bot, 6.5 * k, 3.6 * k, 3.0 * k),
                SHOE,
                1.0,
            );
        }
        // руки (капсулы): плечи (26,58) и (62,58)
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
            // рукав темнее снизу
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
        // карман (кенгуру)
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
        let hy = 31.0 * k + bob; // центр головы
        let head_sd = |x: f32, y: f32| sd_roundrect(x, y, 44.0 * k, hy, 18.5 * k, 16.5 * k, 8.5 * k);
        fill_shape(&mut px, w, 0, 0, w - 1, h - 1, head_sd, SKIN, 1.0);
        stroke_shape(&mut px, w, 0, 0, w - 1, h - 1, head_sd, SKIN_D, 1.6 * k, 0.85);
        // лицо: headshot-аватар, вписанный в голову (с морганием — сжатие по вертикали)
        let inner_w = 30.0 * k;
        let inner_h = 26.0 * k;
        let ix = 44.0 * k - inner_w / 2.0;
        let iy = hy - 1.2 * k - inner_h / 2.0;
        match head {
            Some(img_src) => {
                let fit = img_src.fit(inner_w as i32, inner_h as i32);
                if fit.w > 0 && fit.h > 0 {
                    let sy = blink_factor(t);
                    for dy in 0..inner_h as i32 {
                        let ny = (dy as f32 + 0.5) / inner_h;
                        let sy_src = (0.5 + (ny - 0.5) * sy) * fit.h as f32;
                        let syy = (sy_src as i32).clamp(0, fit.h - 1);
                        for dx in 0..inner_w as i32 {
                            let sx = (dx as f32 + 0.5) / inner_w * fit.w as f32;
                            let sxx = (sx as i32).min(fit.w - 1);
                            // скруглить углы лица
                            let dxf = (dx as f32 + 0.5 - inner_w / 2.0) / (inner_w / 2.0);
                            let dyf = (dy as f32 + 0.5 - inner_h / 2.0) / (inner_h / 2.0);
                            if dxf.powi(2) + dyf.powi(2) > 1.18 {
                                continue;
                            }
                            let s = fit.px[(syy * fit.w + sxx) as usize];
                            let a = ((s >> 24) & 0xFF) as f32 / 255.0;
                            if a > 0.02 {
                                put(
                                    &mut px, w,
                                    (ix + dx as f32) as i32, (iy + dy as f32) as i32,
                                    a,
                                    (s & 0xFF) as f32,
                                    ((s >> 8) & 0xFF) as f32,
                                    ((s >> 16) & 0xFF) as f32,
                                );
                            }
                        }
                    }
                }
            }
            None => {
                // запасной рисованный: глаза + улыбка
                let blink = blink_factor(t);
                let eye_h = 4.6 * k * blink;
                for ex in [37.5 * k, 50.5 * k] {
                    fill_shape(
                        &mut px, w,
                        (ex - 2.2 * k) as i32, (hy - 4.0 * k) as i32, (ex + 2.2 * k) as i32, (hy + 2.0 * k) as i32,
                        |x, y| sd_roundrect(x, y, ex, hy - 1.0 * k, 2.0 * k, (eye_h / 2.0).max(0.4 * k), 1.0 * k),
                        (40.0, 34.0, 30.0),
                        1.0,
                    );
                }
                stroke_shape(
                    &mut px, w,
                    (36.0 * k) as i32, (hy + 3.0 * k) as i32, (52.0 * k) as i32, (hy + 10.0 * k) as i32,
                    |x, y| ((x - 44.0 * k).powi(2) + (y - hy - 1.5 * k).powi(2)).sqrt() - 6.5 * k,
                    (40.0, 34.0, 30.0),
                    1.4 * k,
                    0.9,
                );
            }
        }
        // выражение (поверх лица)
        match mood {
            Mood::Worry => {
                // сжатые брови (домиком вниз к центру)
                fill_shape(
                    &mut px, w,
                    (31.0 * k) as i32, (hy - 8.0 * k) as i32, (43.0 * k) as i32, (hy - 2.0 * k) as i32,
                    |x, y| sd_capsule(x, y, 32.5 * k, hy - 7.0 * k, 41.5 * k, hy - 4.2 * k, 1.15 * k),
                    (40.0, 34.0, 30.0),
                    0.85,
                );
                fill_shape(
                    &mut px, w,
                    (45.0 * k) as i32, (hy - 8.0 * k) as i32, (57.0 * k) as i32, (hy - 2.0 * k) as i32,
                    |x, y| sd_capsule(x, y, 55.5 * k, hy - 7.0 * k, 46.5 * k, hy - 4.2 * k, 1.15 * k),
                    (40.0, 34.0, 30.0),
                    0.85,
                );
                // капля пота
                let dx0 = 61.5 * k;
                let dy0 = hy - 6.0 * k;
                fill_shape(
                    &mut px, w,
                    (dx0 - 3.0 * k) as i32, (dy0 - 6.0 * k) as i32, (dx0 + 3.0 * k) as i32, (dy0 + 3.5 * k) as i32,
                    |x, y| sd_circle(x, y, dx0, dy0, 2.6 * k).min(sd_capsule(x, y, dx0, dy0 - 6.0 * k, dx0, dy0 - 1.0 * k, 1.05 * k)),
                    (150.0, 216.0, 255.0),
                    0.95,
                );
                put(&mut px, w, (dx0 - 0.9 * k) as i32, (dy0 - 1.4 * k) as i32, 0.8, 255.0, 255.0, 255.0);
            }
            Mood::Happy => {
                // открытая улыбка
                stroke_shape(
                    &mut px, w,
                    (34.0 * k) as i32, (hy + 2.0 * k) as i32, (54.0 * k) as i32, (hy + 11.5 * k) as i32,
                    |x, y| {
                        let d = ((x - 44.0 * k).powi(2) + (y - hy - 2.5 * k).powi(2)).sqrt() - 6.8 * k;
                        if y > hy + 3.0 * k {
                            d
                        } else {
                            99.0
                        }
                    },
                    (70.0, 44.0, 40.0),
                    2.1 * k,
                    0.95,
                );
                // искры вокруг
                let sp = t * 2.4;
                for (i, (sx, sy)) in [(24.0f32, 12.0f32), (64.0, 8.0), (52.0, 1.5)].iter().enumerate() {
                    let ph = (sp + i as f32 * 2.1) % 6.28;
                    let a = 0.45 + 0.45 * ph.sin();
                    if a <= 0.1 {
                        continue;
                    }
                    let (cx, cy) = (sx * k, sy * k);
                    fill_shape(
                        &mut px, w,
                        (cx - 4.0 * k) as i32, (cy - 4.0 * k) as i32, (cx + 4.0 * k) as i32, (cy + 4.0 * k) as i32,
                        |x, y| sd_capsule(x, y, cx, cy - 3.4 * k, cx, cy + 3.4 * k, 0.8 * k)
                            .min(sd_capsule(x, y, cx - 3.4 * k, cy, cx + 3.4 * k, cy, 0.8 * k)),
                        (255.0, 236.0, 150.0),
                        a,
                    );
                }
            }
            Mood::Think => {
                // пузырь «…»: точки появляются по одной
                let dots = ((t * 1.6) as i32 % 4).max(1);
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
                for i in 0..dots {
                    let dxc = (66.5 + i as f32 * 9.0) * k;
                    fill_shape(
                        &mut px, w,
                        (dxc - 2.2 * k) as i32, (5.0 * k) as i32, (dxc + 2.2 * k) as i32, (10.0 * k) as i32,
                        |x, y| sd_circle(x, y, dxc, 7.5 * k, 1.7 * k),
                        BUBBLE_D,
                        1.0,
                    );
                }
                // хвостик пузыря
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
            Mood::Worry => {
                // пузырь «FPS 38»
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
                    (51.0 * k) as i32, (12.0 * k) as i32, (58.0 * k) as i32, (19.0 * k) as i32,
                    |x, y| sd_circle(x, y, 54.5 * k, 15.5 * k, 2.3 * k),
                    (30.0, 34.0, 48.0),
                    0.9,
                );
            }
            _ => {}
        }
        // кисти — поверх всего тела и головы (рукой у подбородок, радость, мах)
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
        // подпись-плашка с текущим FPS (если сторож активен)
        if let Some(f) = fps {
            let s = format!("FPS {f}");
            let sc = (1.5 * k) as i32;
            let tw = text3x5_w(&s, sc);
            let px_w = tw + (10.0 * k) as i32;
            let x0 = (44.0 * k - px_w as f32 / 2.0) as i32;
            let y0 = (124.0 * k) as i32;
            let x1 = x0 + px_w;
            let y1 = y0 + (9.5 * k) as i32;
            let col = if fps_hot(f) { AMBER } else { GREEN };
            fill_shape(
                &mut px, w,
                x0, y0, x1, y1,
                |x, y| sd_roundrect(x, y, (x0 + x1) as f32 / 2.0, (y0 + y1) as f32 / 2.0, px_w as f32 / 2.0, (y1 - y0) as f32 / 2.0, (y1 - y0) as f32 / 2.0),
                (20.0, 24.0, 34.0),
                0.88,
            );
            text3x5(&mut px, w, &s, (44.0 * k) as i32 - tw / 2, y0 + (2.2 * k) as i32, sc, ((col.0) as u8, (col.1) as u8, (col.2) as u8), 1.0);
        }
        Img { w, h, px }
    }
}

fn fps_hot(f: u32) -> bool {
    f < 45
}
