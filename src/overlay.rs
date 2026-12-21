//! Значки поверх игры во время записи:
//! - красная рамка по краям окна игры: при старте записи полоска выходит снизу из центра, бежит по краям
//!   вверх и сходится у плашки «● ЗАПИСЬ 0:12»; при остановке — всё в обратном порядке; мягко «дышит»;
//! - скриншот: фото на миг появляется крупно, садится в правый нижний угол и плавно уезжает вниз.
//! Это отдельные прозрачные окна (как прицел) — клики проходят насквозь, а в саму запись они
//! не попадают: Windows пишет только окно игры.

use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HINSTANCE, HWND, POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Dwm::DwmFlush;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::gfx::{self, Img};

const RED: u32 = 0x0028_2BE6; // COLORREF: B<<16 | G<<8 | R  (R=230, G=43, B=40)
/// скриншот: появление, показ, уход (мс)
const T_IN: f32 = 260.0;
const T_HOLD: f32 = 2100.0;
const T_OUT: f32 = 420.0;

/// номер последней всплывашки: новая гасит старую
static TOAST_GEN: AtomicU32 = AtomicU32::new(0);

struct State {
    hinst: HINSTANCE,
}

thread_local! {
    static ST: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// Что сейчас с записью — главный поток пишет, поток рамки читает.
struct Ctrl {
    /// окно игры, которое пишем (0 — запись не идёт)
    game: isize,
    /// номер записи: новая запись — заново анимация появления
    gen: u32,
    enabled: bool,
    secs: u64,
    /// подсказка поверх игры (замер FPS): окно игры, текст, до какого момента
    note_game: isize,
    note: String,
    note_until: Option<Instant>,
}

static CTRL: Mutex<Ctrl> =
    Mutex::new(Ctrl { game: 0, gen: 0, enabled: true, secs: 0, note_game: 0, note: String::new(), note_until: None });

/// Тёмная плашка с текстом сверху окна игры на `secs` секунд (видно, только когда ты в игре).
/// Пустой текст — убрать.
pub fn note(game: isize, text: &str, secs: f32) {
    if let Ok(mut c) = CTRL.lock() {
        c.note_game = game;
        c.note = text.to_string();
        c.note_until = (!text.is_empty()).then(|| Instant::now() + Duration::from_secs_f32(secs));
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    match m {
        WM_NCHITTEST => return HTTRANSPARENT as isize,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(h, &mut r);
            gfx::fill(dc, &r, RED);
            EndPaint(h, &ps);
            return 0;
        }
        WM_ERASEBKGND => {
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(h, &mut r);
            gfx::fill(w as HDC, &r, RED);
            return 1;
        }
        _ => {}
    }
    DefWindowProcW(h, m, w, l)
}

unsafe fn make(hinst: HINSTANCE, cls: &[u16], ex: u32) -> HWND {
    CreateWindowExW(
        WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | ex,
        cls.as_ptr(),
        cls.as_ptr(),
        WS_POPUP,
        0,
        0,
        1,
        1,
        null_mut(),
        null_mut(),
        hinst,
        null_mut(),
    )
}

/// Один раз, в потоке главного окна: класс окон и поток рамки записи.
pub unsafe fn init(hinst: HINSTANCE) {
    let cls = gfx::wide("AutoClickerRecOverlay");
    let mut wc: WNDCLASSEXW = std::mem::zeroed();
    wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
    wc.lpfnWndProc = Some(proc);
    wc.hInstance = hinst;
    wc.lpszClassName = cls.as_ptr();
    RegisterClassExW(&wc);
    ST.with(|s| *s.borrow_mut() = Some(State { hinst }));
    let hi = hinst as isize;
    let _ = std::thread::Builder::new().name("rec-frame".into()).spawn(move || frame_thread(hi));
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    ST.with(|s| s.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

/// Запись пошла: рамка вокруг окна игры (с анимацией появления).
pub fn rec_start(game: isize) {
    if let Ok(mut c) = CTRL.lock() {
        if c.game != game {
            c.gen = c.gen.wrapping_add(1);
        }
        c.game = game;
    }
}

/// Запись остановлена: рамка уходит обратно (анимация), потом прячется.
pub fn rec_stop() {
    if let Ok(mut c) = CTRL.lock() {
        c.game = 0;
    }
}

fn dpi_k(h: HWND) -> f32 {
    (unsafe { GetDpiForWindow(h) }.max(96) as f32 / 96.0).clamp(1.0, 3.0)
}

/// Раз в ~100 мс из главного окна: включена ли рамка и сколько идёт запись.
pub fn tick(enabled: bool, secs: u64, _ticks: u32) {
    if let Ok(mut c) = CTRL.lock() {
        c.enabled = enabled;
        c.secs = secs;
    }
}

/// появление (мс): полоска выходит снизу из центра, бежит по краям вверх и сходится у плашки с временем
const T_FRAME_IN: f32 = 950.0;
/// уход (мс): всё в обратном порядке
const T_FRAME_OUT: f32 = 700.0;

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Hidden,
    /// p растёт 0 → 1
    In,
    Shown,
    /// p падает 1 → 0
    Out,
}

/// Окна рамки: низ (растёт из центра), левый и правый край (снизу вверх), верх слева и справа
/// (от углов к плашке) и сама плашка «● ЗАПИСЬ 0:12».
struct Frame {
    bottom: HWND,
    left: HWND,
    right: HWND,
    top_l: HWND,
    top_r: HWND,
    pill: HWND,
    font: HFONT,
    font_k: f32,
}

impl Frame {
    unsafe fn edges(&self) -> [HWND; 5] {
        [self.bottom, self.left, self.right, self.top_l, self.top_r]
    }

    unsafe fn hide(&self) {
        for e in self.edges() {
            ShowWindow(e, SW_HIDE);
        }
        ShowWindow(self.pill, SW_HIDE);
    }

    unsafe fn place(e: HWND, x: i32, y: i32, w: i32, h: i32) {
        if w <= 0 || h <= 0 {
            ShowWindow(e, SW_HIDE);
        } else {
            SetWindowPos(e, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }

    /// Нарисовать рамку на стадии p (0 — ничего, 1 — вся) вокруг r.
    unsafe fn draw(&mut self, r: &RECT, k: f32, p: f32, secs: u64, alpha: u8) {
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let t = (3.0 * k).round().max(2.0) as i32;
        let (pw, ph) = ((148.0 * k) as i32, (26.0 * k) as i32 + t);
        let cx = (r.left + r.right) / 2;
        // путь одной половины полоски: пол-низа → край снизу вверх → верх от угла до плашки
        let (l1, l2, l3) = (w as f32 / 2.0, h as f32, (w - pw) as f32 / 2.0);
        let d = p.clamp(0.0, 1.0) * (l1 + l2 + l3);
        let half = d.min(l1).round() as i32;
        let side = (d - l1).clamp(0.0, l2).round() as i32;
        let top = (d - l1 - l2).clamp(0.0, l3).round() as i32;
        Self::place(self.bottom, cx - half, r.bottom - t, half * 2, t);
        Self::place(self.left, r.left, r.bottom - side, t, side);
        Self::place(self.right, r.right - t, r.bottom - side, t, side);
        Self::place(self.top_l, r.left, r.top, top, t);
        Self::place(self.top_r, r.right - top, r.top, top, t);
        for e in self.edges() {
            SetLayeredWindowAttributes(e, 0, alpha, LWA_ALPHA);
        }
        // плашка раскрывается из центра, когда полоски подходят к её краям
        let pp = ((p - 0.8) / 0.2).clamp(0.0, 1.0);
        if pp <= 0.0 {
            ShowWindow(self.pill, SW_HIDE);
            return;
        }
        let e = ease_out(pp);
        let cw = ((t * 2) as f32 + (pw - t * 2) as f32 * e).round() as i32;
        if self.font.is_null() || (self.font_k - k).abs() > 0.01 {
            if !self.font.is_null() {
                DeleteObject(self.font);
            }
            self.font = gfx::font((13.0 * k) as i32, 700, false, "Segoe UI");
            self.font_k = k;
        }
        if let Some(px) = pill_px(pw, ph, cw, t, self.font, secs) {
            push(self.pill, &px, pw, ph, cx - pw / 2, r.top, (e * 255.0) as u8);
        }
    }
}

/// Плашка-«язычок», свисающий с верхней полоски: красная, скруглённая снизу, текст белый.
/// `cw` — видимая ширина (при раскрытии меньше полной), всё остальное прозрачно.
unsafe fn pill_px(w: i32, h: i32, cw: i32, t: i32, font: HFONT, secs: u64) -> Option<Vec<u32>> {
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
    let bmp = CreateDIBSection(mem, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if bmp.is_null() || bits.is_null() {
        DeleteDC(mem);
        ReleaseDC(null_mut(), screen);
        return None;
    }
    let old = SelectObject(mem, bmp);
    let all = RECT { left: 0, top: 0, right: w, bottom: h };
    gfx::fill(mem, &all, RED);
    let tr = RECT { left: 0, top: t / 2, right: w, bottom: h };
    // точка мигает раз в секунду — видно, что запись идёт
    let dot = if secs % 2 == 0 { "●" } else { "○" };
    let txt = format!("{dot}  ЗАПИСЬ  {}:{:02}", secs / 60, secs % 60);
    gfx::text(mem, &txt, &tr, font, 0x00FF_FFFF, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    GdiFlush();
    let buf = std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize);
    let rad = ((h - t) as f32 * 0.5).max(1.0);
    let (x0, x1) = ((w - cw) as f32 / 2.0, (w + cw) as f32 / 2.0);
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            // сверху углы прямые (язычок прирастает к полоске), снизу — скруглённые
            let cxx = fx.clamp(x0 + rad, (x1 - rad).max(x0 + rad));
            let cyy = fy.clamp(0.0, h as f32 - rad);
            let dd = ((fx - cxx).powi(2) + (fy - cyy).powi(2)).sqrt();
            let mut a = (rad - dd + 0.5).clamp(0.0, 1.0);
            a *= (fx - x0 + 0.5).clamp(0.0, 1.0) * (x1 - fx + 0.5).clamp(0.0, 1.0);
            let i = (y * w + x) as usize;
            let pix = buf[i];
            let (r, g, b) = ((pix >> 16) & 0xFF, (pix >> 8) & 0xFF, pix & 0xFF);
            let ai = (a * 255.0) as u32;
            buf[i] = ai << 24 | (r * ai / 255) << 16 | (g * ai / 255) << 8 | (b * ai / 255);
        }
    }
    let out = buf.to_vec();
    SelectObject(mem, old);
    DeleteObject(bmp);
    DeleteDC(mem);
    ReleaseDC(null_mut(), screen);
    Some(out)
}

/// Плашка подсказки: тёмная, полностью скруглённая, белый текст. Возвращает картинку и размер.
unsafe fn note_px(text: &str, k: f32) -> Option<(Vec<u32>, i32, i32)> {
    let screen = GetDC(null_mut());
    let mem = CreateCompatibleDC(screen);
    let font = gfx::font((14.0 * k) as i32, 600, false, "Segoe UI");
    let tw = gfx::text_width(mem, text, font);
    let (w, h) = (tw + (36.0 * k) as i32, (34.0 * k) as i32);
    let mut bi: BITMAPINFO = std::mem::zeroed();
    bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = w;
    bi.bmiHeader.biHeight = -h;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB;
    let mut bits: *mut core::ffi::c_void = null_mut();
    let bmp = CreateDIBSection(mem, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if bmp.is_null() || bits.is_null() {
        DeleteObject(font);
        DeleteDC(mem);
        ReleaseDC(null_mut(), screen);
        return None;
    }
    let old = SelectObject(mem, bmp);
    gfx::fill(mem, &RECT { left: 0, top: 0, right: w, bottom: h }, 0x0020_1C1A);
    // красная метка слева — как у плашки записи
    let m = (14.0 * k) as i32;
    let dot = (6.0 * k) as i32;
    gfx::fill(mem, &RECT { left: m - dot / 2, top: h / 2 - dot / 2, right: m + dot / 2, bottom: h / 2 + dot / 2 }, RED);
    let tr = RECT { left: (24.0 * k) as i32, top: 0, right: w - (8.0 * k) as i32, bottom: h };
    gfx::text(mem, text, &tr, font, 0x00F4_F4F4, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
    GdiFlush();
    let buf = std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize);
    let rad = h as f32 / 2.0;
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let cx = fx.clamp(rad, w as f32 - rad);
            let d = ((fx - cx).powi(2) + (fy - rad).powi(2)).sqrt();
            let a = (rad - d + 0.5).clamp(0.0, 1.0) * 0.94;
            let i = (y * w + x) as usize;
            let pix = buf[i];
            let (r, g, b) = ((pix >> 16) & 0xFF, (pix >> 8) & 0xFF, pix & 0xFF);
            let ai = (a * 255.0) as u32;
            buf[i] = ai << 24 | (r * ai / 255) << 16 | (g * ai / 255) << 8 | (b * ai / 255);
        }
    }
    let out = buf.to_vec();
    SelectObject(mem, old);
    DeleteObject(bmp);
    DeleteObject(font);
    DeleteDC(mem);
    ReleaseDC(null_mut(), screen);
    Some((out, w, h))
}

/// Где сейчас картинка игры на экране (клиентская часть окна), если её видно.
unsafe fn game_rect(g: HWND) -> Option<RECT> {
    if g.is_null() || IsWindow(g) == 0 || IsIconic(g) != 0 {
        return None;
    }
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(g, &mut cr);
    let mut p = POINT { x: 0, y: 0 };
    ClientToScreen(g, &mut p);
    let r = RECT { left: p.x, top: p.y, right: p.x + cr.right, bottom: p.y + cr.bottom };
    (r.right - r.left >= 50 && r.bottom - r.top >= 50).then_some(r)
}

/// Поток рамки записи: свои окна, анимация в такт экрану (DwmFlush), между анимациями — редкие проверки.
unsafe fn frame_thread(hinst: isize) {
    let cls = gfx::wide("AutoClickerRecOverlay");
    let hi = hinst as HINSTANCE;
    let mk = || {
        let e = make(hi, &cls, WS_EX_LAYERED);
        SetLayeredWindowAttributes(e, 0, 220, LWA_ALPHA);
        e
    };
    let mut fr = Frame {
        bottom: mk(),
        left: mk(),
        right: mk(),
        top_l: mk(),
        top_r: mk(),
        pill: make(hi, &cls, WS_EX_LAYERED),
        font: null_mut(),
        font_k: 0.0,
    };
    let mut phase = Phase::Hidden;
    let mut p = 0f32; // стадия рамки 0..1
    let mut last = Instant::now();
    let mut shown_gen = u32::MAX; // для какой записи уже было появление
    let mut rect_last = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    let mut k = 1.0f32;
    let mut drawn = (-1f32, u64::MAX, 0u8, RECT { left: 0, top: 0, right: 0, bottom: 0 });
    let t0 = Instant::now();
    let mut top_tick = 0u32;
    let note_w = make(hi, &cls, WS_EX_LAYERED);
    let mut note_a = 0f32; // прозрачность подсказки 0..1
    let mut note_img: Option<(String, f32, Vec<u32>, i32, i32)> = None;
    let mut note_pos = (i32::MIN, i32::MIN, 0u8);
    let mut note_rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    loop {
        let mut msg: MSG = std::mem::zeroed();
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let (game, gen, enabled, secs) = CTRL.lock().map(|c| (c.game, c.gen, c.enabled, c.secs)).unwrap_or((0, 0, false, 0));
        let g = game as HWND;
        // рамку видно, только когда ты в игре (в других окнах она бы мешала)
        let vis = if enabled && game != 0 && GetForegroundWindow() == g { game_rect(g) } else { None };
        let dt = last.elapsed().as_secs_f32() * 1000.0;
        last = Instant::now();
        if let Some(r) = vis {
            rect_last = r;
            k = dpi_k(g);
        }
        phase = match (phase, vis.is_some(), game != 0) {
            // запись идёт и игру видно
            (Phase::Hidden, true, true) if shown_gen != gen => {
                shown_gen = gen;
                p = 0.0;
                Phase::In
            }
            (Phase::Hidden, true, true) => {
                p = 1.0; // вернулся в игру — рамка сразу на месте
                Phase::Shown
            }
            (Phase::Out, true, true) => Phase::In,
            // запись остановлена — уходим, если было видно
            (Phase::In | Phase::Shown, _, false) => Phase::Out,
            // ушёл из игры (или свернул) — прячем сразу
            (Phase::In | Phase::Shown, false, true) => {
                fr.hide();
                Phase::Hidden
            }
            (ph, _, _) => ph,
        };
        match phase {
            Phase::In => {
                p += dt / T_FRAME_IN;
                if p >= 1.0 {
                    p = 1.0;
                    phase = Phase::Shown;
                }
            }
            Phase::Out => {
                p -= dt / T_FRAME_OUT;
                if p <= 0.0 {
                    p = 0.0;
                    fr.hide();
                    phase = Phase::Hidden;
                }
            }
            _ => {}
        }
        let mut animating = matches!(phase, Phase::In | Phase::Out);
        // ---- подсказка поверх игры (замер FPS) ----
        let (ng, ntext, nuntil) = CTRL.lock().map(|c| (c.note_game, c.note.clone(), c.note_until)).unwrap_or((0, String::new(), None));
        let nrect = if ng != 0 && nuntil.is_some_and(|u| Instant::now() < u) && GetForegroundWindow() == ng as HWND {
            game_rect(ng as HWND)
        } else {
            None
        };
        if let Some(r) = nrect {
            note_rect = r;
        }
        let target = if nrect.is_some() { 1.0 } else { 0.0 };
        if note_a != target {
            note_a = if target > note_a { (note_a + dt / 180.0).min(1.0) } else { (note_a - dt / 220.0).max(0.0) };
            animating = true;
        }
        if note_a <= 0.0 {
            if note_pos.2 != 0 {
                ShowWindow(note_w, SW_HIDE);
                note_pos = (i32::MIN, i32::MIN, 0);
            }
        } else {
            let r = note_rect;
            let kk = dpi_k(ng as HWND);
            if note_img.as_ref().is_none_or(|n| n.0 != ntext || n.1 != kk) && !ntext.is_empty() {
                note_img = note_px(&ntext, kk).map(|(px, w, h)| (ntext.clone(), kk, px, w, h));
                note_pos = (i32::MIN, i32::MIN, 0);
            }
            if let Some((_, _, px, w, h)) = &note_img {
                // под плашкой записи, если она видна; появляется, чуть съезжая сверху
                let below = if phase != Phase::Hidden { (40.0 * kk) as i32 } else { (14.0 * kk) as i32 };
                let e = ease_out(note_a);
                let x = (r.left + r.right) / 2 - w / 2;
                let y = r.top + below - ((1.0 - e) * 10.0 * kk) as i32;
                let a = (e * 255.0) as u8;
                if (x, y, a) != note_pos {
                    if note_pos.0 == i32::MIN {
                        push(note_w, px, *w, *h, x, y, a);
                    } else {
                        let dst = POINT { x, y };
                        let blend = BLENDFUNCTION {
                            BlendOp: AC_SRC_OVER as u8,
                            BlendFlags: 0,
                            SourceConstantAlpha: a,
                            AlphaFormat: AC_SRC_ALPHA as u8,
                        };
                        UpdateLayeredWindow(note_w, null_mut(), &dst, null(), null_mut(), null(), 0, &blend, ULW_ALPHA);
                    }
                    note_pos = (x, y, a);
                }
            }
        }
        if phase != Phase::Hidden {
            // «дыхание»: прозрачность рамки плавно ходит туда-сюда (период ~1,6 с)
            let ph_ = t0.elapsed().as_secs_f32() / 1.6 * std::f32::consts::TAU;
            let a = if phase == Phase::Shown { (175.0 + 60.0 * ph_.cos()) as u8 } else { 225 };
            let e = ease_in_out(p);
            let r = rect_last;
            let same_rect = r.left == drawn.3.left && r.top == drawn.3.top && r.right == drawn.3.right && r.bottom == drawn.3.bottom;
            if animating || !same_rect || drawn.1 != secs || drawn.0 != e {
                fr.draw(&r, k, e, secs, a);
                drawn = (e, secs, a, r);
            } else if drawn.2.abs_diff(a) >= 3 {
                for ed in fr.edges() {
                    SetLayeredWindowAttributes(ed, 0, a, LWA_ALPHA);
                }
                drawn.2 = a;
            }
            top_tick += 1;
            if !animating && top_tick % 20 == 0 {
                // игры иногда встают поверх «поверх всех»
                for ed in fr.edges() {
                    if IsWindowVisible(ed) != 0 {
                        SetWindowPos(ed, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                    }
                }
                SetWindowPos(fr.pill, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
        if animating {
            // ждём следующий кадр экрана — движение ровное
            if DwmFlush() < 0 {
                std::thread::sleep(Duration::from_millis(8));
            }
        } else {
            std::thread::sleep(Duration::from_millis(if phase == Phase::Hidden { 60 } else { 50 }));
        }
    }
}

/// Показать всплывашку скриншота. `near` — окно игры (на каком мониторе показывать).
/// Всплывашка скриншота. Живёт в своём потоке и рисуется в такт экрану (DwmFlush),
/// поэтому не дёргается, даже когда главное окно или игра заняты.
pub fn toast(img: &Img, near: isize) {
    if img.w <= 0 || img.h <= 0 {
        return;
    }
    let Some(hinst) = with(|st| st.hinst as isize) else { return };
    unsafe {
        let anchor = if near != 0 { near as HWND } else { GetForegroundWindow() };
        let mon = MonitorFromWindow(anchor, MONITOR_DEFAULTTOPRIMARY);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(mon, &mut mi);
        // в полноэкранной игре панели задач не видно — садимся к краю монитора
        let work = if GetForegroundWindow() == anchor && covers(anchor, &mi.rcMonitor) { mi.rcMonitor } else { mi.rcWork };
        let k = if anchor.is_null() { 1.0 } else { dpi_k(anchor) };
        let Some((card, w, h)) = build_card(img, k) else { return };
        let gen = TOAST_GEN.fetch_add(1, Relaxed) + 1;
        std::thread::spawn(move || run_toast(hinst, card, w, h, work, k, gen));
    }
}

unsafe fn covers(h: HWND, mon: &RECT) -> bool {
    let mut r: RECT = std::mem::zeroed();
    GetWindowRect(h, &mut r);
    r.left <= mon.left && r.top <= mon.top && r.right >= mon.right && r.bottom >= mon.bottom
}

/// Карточка: фото в белой рамке со скруглёнными углами и подписью снизу (premultiplied BGRA).
unsafe fn build_card(img: &Img, k: f32) -> Option<(Vec<u32>, i32, i32)> {
    let tw = (300.0 * k) as i32;
    let small = img.fit(tw, (190.0 * k) as i32);
    let b = (5.0 * k).round() as i32;
    let cap = (24.0 * k).round() as i32;
    let (w, h) = (small.w + 2 * b, small.h + 2 * b + cap);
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
    let bmp = CreateDIBSection(mem, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if bmp.is_null() || bits.is_null() {
        DeleteDC(mem);
        ReleaseDC(null_mut(), screen);
        return None;
    }
    let old = SelectObject(mem, bmp);
    gfx::fill(mem, &RECT { left: 0, top: 0, right: w, bottom: h }, 0x00FF_FFFF);
    let f = gfx::font((12.5 * k) as i32, 600, false, "Segoe UI");
    let tr = RECT { left: b + (4.0 * k) as i32, top: h - cap - b / 2, right: w - b, bottom: h - b / 3 };
    gfx::text(mem, "✓  Скриншот сохранён", &tr, f, 0x0020_2020, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
    DeleteObject(f);
    GdiFlush();
    let buf = std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize);
    // фото (Img: A<<24|B<<16|G<<8|R → DIB: B G R A, т.е. 0xAARRGGBB)
    for y in 0..small.h {
        for x in 0..small.w {
            let s = small.px[(y * small.w + x) as usize];
            let (r, g, bl) = (s & 0xFF, (s >> 8) & 0xFF, (s >> 16) & 0xFF);
            buf[((y + b) * w + x + b) as usize] = r << 16 | g << 8 | bl;
        }
    }
    // непрозрачно + скруглённые углы (сглаженные), premultiplied
    let rad = 10.0 * k;
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let cx = if fx < rad { rad } else if fx > w as f32 - rad { w as f32 - rad } else { fx };
            let cy = if fy < rad { rad } else if fy > h as f32 - rad { h as f32 - rad } else { fy };
            let d = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
            let a = (rad - d + 0.5).clamp(0.0, 1.0);
            let i = (y * w + x) as usize;
            let p = buf[i];
            let (r, g, bl) = ((p >> 16) & 0xFF, (p >> 8) & 0xFF, p & 0xFF);
            let ai = (a * 255.0) as u32;
            buf[i] = ai << 24 | (r * ai / 255) << 16 | (g * ai / 255) << 8 | (bl * ai / 255);
        }
    }
    let out = buf.to_vec();
    SelectObject(mem, old);
    DeleteObject(bmp);
    DeleteDC(mem);
    ReleaseDC(null_mut(), screen);
    Some((out, w, h))
}

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}
/// плавно разгоняется и плавно доезжает — без рывка в конце
fn ease_in_out(t: f32) -> f32 {
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// Сглаженное (билинейное) уменьшение/увеличение premultiplied-картинки.
fn resample(src: &[u32], w: i32, h: i32, dw: i32, dh: i32) -> Vec<u32> {
    let mut v = vec![0u32; (dw * dh) as usize];
    let (kx, ky) = (w as f32 / dw as f32, h as f32 / dh as f32);
    for y in 0..dh {
        let fy = ((y as f32 + 0.5) * ky - 0.5).clamp(0.0, (h - 1) as f32);
        let (y0, ty) = (fy as i32, fy.fract());
        let y1 = (y0 + 1).min(h - 1);
        for x in 0..dw {
            let fx = ((x as f32 + 0.5) * kx - 0.5).clamp(0.0, (w - 1) as f32);
            let (x0, tx) = (fx as i32, fx.fract());
            let x1 = (x0 + 1).min(w - 1);
            let p = |xx: i32, yy: i32| src[(yy * w + xx) as usize];
            let (a, b, c, d) = (p(x0, y0), p(x1, y0), p(x0, y1), p(x1, y1));
            let mut out = 0u32;
            for sh in [0u32, 8, 16, 24] {
                let ch = |q: u32| ((q >> sh) & 0xFF) as f32;
                let top = ch(a) + (ch(b) - ch(a)) * tx;
                let bot = ch(c) + (ch(d) - ch(c)) * tx;
                out |= ((top + (bot - top) * ty).round() as u32).min(255) << sh;
            }
            v[(y * dw + x) as usize] = out;
        }
    }
    v
}

/// Поток всплывашки: своё окно, кадры в такт экрану, потом окно закрывается.
unsafe fn run_toast(hinst: isize, card: Vec<u32>, w: i32, h: i32, work: RECT, k: f32, gen: u32) {
    SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
    let cls = gfx::wide("AutoClickerRecOverlay");
    let hwnd = make(hinst as HINSTANCE, &cls, WS_EX_LAYERED);
    if hwnd.is_null() {
        return;
    }
    let m = (18.0 * k) as i32;
    let (x0, y0) = (work.right - m - w, work.bottom - m - h);
    let t0 = Instant::now();
    let mut placed = false;
    loop {
        let mut msg: MSG = std::mem::zeroed();
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let ms = t0.elapsed().as_secs_f32() * 1000.0;
        if ms > T_IN + T_HOLD + T_OUT || TOAST_GEN.load(Relaxed) != gen {
            break;
        }
        if ms < T_IN {
            // появление: крупнее и прозрачнее → садится в угол
            let e = ease_out(ms / T_IN);
            let sc = 1.45 - 0.45 * e;
            let (dw, dh) = (((w as f32) * sc) as i32, ((h as f32) * sc) as i32);
            let px = resample(&card, w, h, dw, dh);
            push(hwnd, &px, dw, dh, work.right - m - dw, work.bottom - m - dh, (e * 255.0) as u8);
        } else if !placed {
            push(hwnd, &card, w, h, x0, y0, 255);
            placed = true;
        } else if ms < T_IN + T_HOLD {
            std::thread::sleep(Duration::from_millis(25));
            continue;
        } else {
            // уход: картинка та же, окно только едет вниз и тает — ничего не перерисовываем
            let t = ((ms - T_IN - T_HOLD) / T_OUT).clamp(0.0, 1.0);
            let e = ease_in_out(t);
            let dy = (e * (h + m + 12) as f32).round() as i32;
            let alpha = (1.0 - ((t - 0.45) / 0.55).clamp(0.0, 1.0)).powf(1.4);
            let dst = POINT { x: x0, y: y0 + dy };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: (alpha * 255.0) as u8,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(hwnd, null_mut(), &dst, null(), null_mut(), null(), 0, &blend, ULW_ALPHA);
        }
        // ждём следующий кадр экрана (60/144 Гц) — движение ровное
        if DwmFlush() < 0 {
            std::thread::sleep(Duration::from_millis(8));
        }
    }
    DestroyWindow(hwnd);
}

unsafe fn push(hwnd: HWND, px: &[u32], w: i32, h: i32, x: i32, y: i32, alpha: u8) {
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
    let bmp = CreateDIBSection(mem, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if !bmp.is_null() && !bits.is_null() {
        std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut u32, px.len().min((w * h) as usize));
        let old = SelectObject(mem, bmp);
        let dst = POINT { x, y };
        let sz = SIZE { cx: w, cy: h };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: alpha,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        UpdateLayeredWindow(hwnd, screen, &dst, &sz, mem, &src, 0, &blend, ULW_ALPHA);
        SelectObject(mem, old);
        DeleteObject(bmp);
    }
    DeleteDC(mem);
    ReleaseDC(null_mut(), screen);
    if IsWindowVisible(hwnd) == 0 {
        SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
}

#[allow(dead_code)]
pub fn hinst() -> HINSTANCE {
    with(|st| st.hinst).unwrap_or(null_mut())
}
