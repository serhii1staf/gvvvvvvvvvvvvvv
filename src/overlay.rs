//! Значки поверх игры во время записи:
//! - красная рамка по краям окна игры (мягко «дышит») и плашка «● ЗАПИСЬ 0:12»;
//! - скриншот: фото на миг появляется крупно, садится в правый нижний угол и плавно уезжает вниз.
//! Это отдельные прозрачные окна (как прицел) — клики проходят насквозь, а в саму запись они
//! не попадают: Windows пишет только окно игры.

use std::cell::RefCell;
use std::ptr::null_mut;
use std::time::Instant;

use windows_sys::Win32::Foundation::{HINSTANCE, HWND, POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::gfx::{self, Img};

const RED: u32 = 0x0028_2BE6; // COLORREF: B<<16 | G<<8 | R  (R=230, G=43, B=40)
const TIMER_ANIM: usize = 1;
/// скриншот: появление, показ, уход (мс)
const T_IN: f32 = 260.0;
const T_HOLD: f32 = 2100.0;
const T_OUT: f32 = 380.0;

struct State {
    hinst: HINSTANCE,
    edges: [HWND; 4],
    pill: HWND,
    toast: HWND,
    /// окно игры, которое пишем (0 — запись не идёт)
    game: isize,
    pill_text: String,
    pill_font: HFONT,
    shown: bool,
    last_rect: RECT,
    /// карточка скриншота (premultiplied BGRA) и когда начали показ
    card: Vec<u32>,
    card_w: i32,
    card_h: i32,
    toast_t0: Option<Instant>,
    /// рабочая область монитора (без панели задач), куда садится карточка
    work: RECT,
}

thread_local! {
    static ST: RefCell<Option<State>> = const { RefCell::new(None) };
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    match m {
        WM_NCHITTEST => return HTTRANSPARENT as isize,
        WM_TIMER if w == TIMER_ANIM => {
            animate();
            return 0;
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(h, &mut r);
            gfx::fill(dc, &r, RED);
            let info = ST.with(|s| {
                s.try_borrow().ok().and_then(|g| g.as_ref().filter(|st| st.pill == h).map(|st| (st.pill_text.clone(), st.pill_font)))
            });
            if let Some((t, f)) = info {
                if !t.is_empty() {
                    gfx::text(dc, &t, &r, f, 0x00FF_FFFF, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                }
            }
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

/// Создать окна (один раз, в потоке главного окна).
pub unsafe fn init(hinst: HINSTANCE) {
    let cls = gfx::wide("AutoClickerRecOverlay");
    let mut wc: WNDCLASSEXW = std::mem::zeroed();
    wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
    wc.lpfnWndProc = Some(proc);
    wc.hInstance = hinst;
    wc.lpszClassName = cls.as_ptr();
    RegisterClassExW(&wc);
    let mut edges = [null_mut(); 4];
    for e in edges.iter_mut() {
        *e = make(hinst, &cls, WS_EX_LAYERED);
        SetLayeredWindowAttributes(*e, 0, 220, LWA_ALPHA);
    }
    let pill = make(hinst, &cls, WS_EX_LAYERED);
    SetLayeredWindowAttributes(pill, 0, 235, LWA_ALPHA);
    let toast = make(hinst, &cls, WS_EX_LAYERED);
    ST.with(|s| {
        *s.borrow_mut() = Some(State {
            hinst,
            edges,
            pill,
            toast,
            game: 0,
            pill_text: String::new(),
            pill_font: null_mut(),
            shown: false,
            last_rect: RECT { left: 0, top: 0, right: 0, bottom: 0 },
            card: Vec::new(),
            card_w: 0,
            card_h: 0,
            toast_t0: None,
            work: RECT { left: 0, top: 0, right: 0, bottom: 0 },
        })
    });
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    ST.with(|s| s.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

/// Запись пошла: рамка вокруг окна игры.
pub fn rec_start(game: isize) {
    with(|st| {
        st.game = game;
        st.last_rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    });
}

/// Запись остановлена.
pub fn rec_stop() {
    with(|st| {
        st.game = 0;
        unsafe { hide_frame(st) };
    });
}

unsafe fn hide_frame(st: &mut State) {
    if st.shown {
        for e in st.edges {
            ShowWindow(e, SW_HIDE);
        }
        ShowWindow(st.pill, SW_HIDE);
        st.shown = false;
    }
}

fn dpi_k(h: HWND) -> f32 {
    (unsafe { GetDpiForWindow(h) }.max(96) as f32 / 96.0).clamp(1.0, 3.0)
}

/// Раз в ~100 мс: рамка следует за окном игры, «дышит», время на плашке.
/// `enabled` — галочка «Показывать рамку»; `secs` — сколько идёт запись.
pub fn tick(enabled: bool, secs: u64, ticks: u32) {
    with(|st| unsafe {
        let g = st.game as HWND;
        let fg = GetForegroundWindow();
        // рамку видно, только когда ты в игре (в других окнах она бы мешала)
        let want = enabled && st.game != 0 && IsWindow(g) != 0 && IsIconic(g) == 0 && fg == g;
        if !want {
            hide_frame(st);
            return;
        }
        let mut cr: RECT = std::mem::zeroed();
        GetClientRect(g, &mut cr);
        let mut p = POINT { x: 0, y: 0 };
        ClientToScreen(g, &mut p);
        let r = RECT { left: p.x, top: p.y, right: p.x + cr.right, bottom: p.y + cr.bottom };
        if r.right - r.left < 50 || r.bottom - r.top < 50 {
            hide_frame(st);
            return;
        }
        let k = dpi_k(g);
        let t = (3.0 * k).round() as i32;
        let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
        let moved = r.left != st.last_rect.left
            || r.top != st.last_rect.top
            || r.right != st.last_rect.right
            || r.bottom != st.last_rect.bottom;
        if moved || !st.shown {
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            let pos = [(r.left, r.top, w, t), (r.left, r.bottom - t, w, t), (r.left, r.top, t, h), (r.right - t, r.top, t, h)];
            for (e, (x, y, ww, hh)) in st.edges.iter().zip(pos) {
                SetWindowPos(*e, HWND_TOPMOST, x, y, ww, hh, flags);
            }
            st.last_rect = r;
        }
        // плашка с временем — сверху по центру, чуть ниже рамки
        let txt = format!("●  ЗАПИСЬ  {}:{:02}", secs / 60, secs % 60);
        let (pw, ph) = ((150.0 * k) as i32, (26.0 * k) as i32);
        if st.pill_font.is_null() || moved || !st.shown {
            if !st.pill_font.is_null() {
                DeleteObject(st.pill_font);
            }
            st.pill_font = gfx::font((13.0 * k) as i32, 700, false, "Segoe UI");
            let px = (r.left + r.right) / 2 - pw / 2;
            SetWindowPos(st.pill, HWND_TOPMOST, px, r.top + t + (6.0 * k) as i32, pw, ph, flags);
            let rgn = CreateRoundRectRgn(0, 0, pw + 1, ph + 1, ph, ph);
            SetWindowRgn(st.pill, rgn, 1);
        }
        if txt != st.pill_text {
            st.pill_text = txt;
            InvalidateRect(st.pill, null_mut(), 1);
        }
        // «дыхание»: прозрачность рамки плавно ходит туда-сюда (период ~1,6 с)
        let ph_ = (ticks % 16) as f32 / 16.0 * std::f32::consts::TAU;
        let a = (175.0 + 60.0 * ph_.cos()) as u8;
        for e in st.edges {
            SetLayeredWindowAttributes(e, 0, a, LWA_ALPHA);
        }
        if !st.shown {
            st.shown = true;
        } else if ticks % 10 == 0 {
            // игры иногда встают поверх «поверх всех»
            for e in st.edges {
                SetWindowPos(e, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            SetWindowPos(st.pill, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    });
}

/// Показать всплывашку скриншота. `near` — окно игры (на каком мониторе показывать).
pub fn toast(img: &Img, near: isize) {
    if img.w <= 0 || img.h <= 0 {
        return;
    }
    with(|st| unsafe {
        let anchor = if near != 0 { near as HWND } else { GetForegroundWindow() };
        let mon = MonitorFromWindow(anchor, MONITOR_DEFAULTTOPRIMARY);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(mon, &mut mi);
        // в полноэкранной игре панели задач не видно — садимся к краю монитора
        st.work = if GetForegroundWindow() == anchor && covers(anchor, &mi.rcMonitor) { mi.rcMonitor } else { mi.rcWork };
        let k = if anchor.is_null() { 1.0 } else { dpi_k(anchor) };
        build_card(st, img, k);
        st.toast_t0 = Some(Instant::now());
        SetTimer(st.toast, TIMER_ANIM, 15, None);
    });
    animate();
}

unsafe fn covers(h: HWND, mon: &RECT) -> bool {
    let mut r: RECT = std::mem::zeroed();
    GetWindowRect(h, &mut r);
    r.left <= mon.left && r.top <= mon.top && r.right >= mon.right && r.bottom >= mon.bottom
}

/// Карточка: фото в белой рамке со скруглёнными углами и подписью снизу.
unsafe fn build_card(st: &mut State, img: &Img, k: f32) {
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
        return;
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
    let rad = (10.0 * k) as f32;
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
    st.card = buf.to_vec();
    st.card_w = w;
    st.card_h = h;
    SelectObject(mem, old);
    DeleteObject(bmp);
    DeleteDC(mem);
    ReleaseDC(null_mut(), screen);
}

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}
fn ease_in(t: f32) -> f32 {
    t * t * t
}

/// Кадр анимации всплывашки (таймер 15 мс).
fn animate() {
    with(|st| unsafe {
        let Some(t0) = st.toast_t0 else { return };
        let ms = t0.elapsed().as_secs_f32() * 1000.0;
        let (w, h) = (st.card_w, st.card_h);
        if w <= 0 || ms > T_IN + T_HOLD + T_OUT {
            KillTimer(st.toast, TIMER_ANIM);
            ShowWindow(st.toast, SW_HIDE);
            st.toast_t0 = None;
            return;
        }
        let m = (18.0 * dpi_k(st.toast)) as i32;
        // появление: крупнее и прозрачнее → на место; уход: вниз за край экрана
        let (scale, alpha, dy) = if ms < T_IN {
            let e = ease_out(ms / T_IN);
            (1.45 - 0.45 * e, e, 0.0)
        } else if ms < T_IN + T_HOLD {
            (1.0, 1.0, 0.0)
        } else {
            let e = ease_in((ms - T_IN - T_HOLD) / T_OUT);
            (1.0, 1.0 - e, e * (h + m + 10) as f32)
        };
        let (dw, dh) = (((w as f32) * scale) as i32, ((h as f32) * scale) as i32);
        let px: Vec<u32> = if dw == w && dh == h {
            st.card.clone()
        } else {
            let mut v = vec![0u32; (dw * dh) as usize];
            for y in 0..dh {
                let sy = (y * h / dh.max(1)).min(h - 1);
                for x in 0..dw {
                    let sx = (x * w / dw.max(1)).min(w - 1);
                    v[(y * dw + x) as usize] = st.card[(sy * w + sx) as usize];
                }
            }
            v
        };
        let x = st.work.right - m - dw;
        let y = st.work.bottom - m - dh + dy as i32;
        push(st.toast, &px, dw, dh, x, y, (alpha * 255.0) as u8);
    });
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
    SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
}

#[allow(dead_code)]
pub fn hinst() -> HINSTANCE {
    with(|st| st.hinst).unwrap_or(null_mut())
}
