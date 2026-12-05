#![windows_subsystem = "windows"]
//! Автокликер для Windows — окно в «бумажном» стиле.
//! Rust + чистый Win32/GDI: без браузера, без рантаймов, один маленький exe.

mod clicker;
mod gfx;
mod indicator;
mod keys;
mod settings;

use std::ptr::null_mut;
use std::sync::atomic::{AtomicPtr, Ordering::Relaxed};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Controls::{EM_LIMITTEXT, EM_SETMARGINS, WM_MOUSELEAVE};
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use clicker::{SHARED, TRIGGER_HOLD, TRIGGER_LMB, WM_APP_STATE};
use gfx::*;

pub const MAX_INTERVAL: u32 = 600_000;
const VERSION: &str = env!("CARGO_PKG_VERSION");
const CLASS: &str = "AutoClickerPaperWindow";

// логические размеры окна (при 100% масштабе)
const W: i32 = 380;
const H: i32 = 652;
const M: i32 = 22;
const HEADER: i32 = 74;

const ID_EDIT: usize = 100;
const TIMER_UI: usize = 1;
const TIMER_CAPTURE: usize = 2;

// кликабельные элементы
const CHIP0: u32 = 10;
const KEYBOX: u32 = 20;
const TRIG0: u32 = 30;
const BTN0: u32 = 40;
const ACT0: u32 = 50;
const IND: u32 = 60;
const START: u32 = 70;

const CHIPS: [u32; 6] = [1, 10, 50, 100, 500, 1000];

struct Fonts {
    title: HFONT,
    sub: HFONT,
    label: HFONT,
    body: HFONT,
    body_b: HFONT,
    small: HFONT,
    key: HFONT,
    num: HFONT,
    big: HFONT,
    stamp: HFONT,
}

impl Fonts {
    unsafe fn new(sc: f32) -> Fonts {
        let p = |v: f32| (v * sc).round() as i32;
        Fonts {
            title: font(p(27.0), FW_BOLD as i32, false, "Georgia"),
            sub: font(p(13.0), FW_NORMAL as i32, true, "Georgia"),
            label: font(p(11.0), FW_BOLD as i32, false, "Segoe UI"),
            body: font(p(14.0), FW_NORMAL as i32, false, "Segoe UI"),
            body_b: font(p(14.0), FW_SEMIBOLD as i32, false, "Segoe UI"),
            small: font(p(12.0), FW_NORMAL as i32, false, "Segoe UI"),
            key: font(p(21.0), FW_BOLD as i32, false, "Consolas"),
            num: font(p(27.0), FW_BOLD as i32, false, "Consolas"),
            big: font(p(23.0), FW_BLACK as i32, false, "Segoe UI"),
            stamp: font(p(12.0), FW_BOLD as i32, false, "Consolas"),
        }
    }
    unsafe fn delete(&self) {
        for f in [
            self.title, self.sub, self.label, self.body, self.body_b, self.small, self.key, self.num, self.big,
            self.stamp,
        ] {
            DeleteObject(f);
        }
    }
}

struct App {
    hwnd: HWND,
    edit: HWND,
    scale: f32,
    fonts: Fonts,
    edit_brush: HBRUSH,
    texture: Vec<u32>,
    tex_size: (i32, i32),
    hover: u32,
    tracking: bool,
    capturing: bool,
    cap_prev: [bool; 256],
    settings: settings::Settings,
    indicator: indicator::Indicator,
    ticks: u32,
    hand: HCURSOR,
    arrow: HCURSOR,
}

static APP: AtomicPtr<App> = AtomicPtr::new(null_mut());

fn app() -> Option<&'static mut App> {
    let p = APP.load(Relaxed);
    if p.is_null() {
        None
    } else {
        Some(unsafe { &mut *p })
    }
}

fn running() -> bool {
    SHARED.running.load(Relaxed)
}

fn clicking() -> bool {
    SHARED.clicking.load(Relaxed)
}

fn lo(v: usize) -> u32 {
    (v & 0xFFFF) as u32
}
fn hi(v: usize) -> u32 {
    ((v >> 16) & 0xFFFF) as u32
}
fn x_of(l: isize) -> i32 {
    (l & 0xFFFF) as i16 as i32
}
fn y_of(l: isize) -> i32 {
    ((l >> 16) & 0xFFFF) as i16 as i32
}

fn group(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('\u{a0}');
        }
        out.push(c);
    }
    out
}

fn plural(n: u64, one: &str, few: &str, many: &str) -> String {
    let (m10, m100) = (n % 10, n % 100);
    let w = if m10 == 1 && m100 != 11 {
        one
    } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
        few
    } else {
        many
    };
    w.to_string()
}

impl App {
    fn s(&self, v: i32) -> i32 {
        (v as f32 * self.scale).round() as i32
    }
    fn r(&self, l: i32, t: i32, w: i32, h: i32) -> RECT {
        rect(self.s(l), self.s(t), self.s(l + w), self.s(t + h))
    }

    // ---------- раскладка ----------
    fn field_rect(&self) -> RECT {
        self.r(M, 112, W - 2 * M, 50)
    }
    fn chip_rect(&self, i: usize) -> RECT {
        let w = (W - 2 * M - 5 * 6) / 6;
        self.r(M + i as i32 * (w + 6), 172, w, 28)
    }
    fn trig_rect(&self, i: usize) -> RECT {
        let w = (W - 2 * M - 12) / 3;
        self.r(M + i as i32 * (w + 6), 238, w, 38)
    }
    fn key_rect(&self) -> RECT {
        self.r(M, 286, 150, 44)
    }
    fn btn_rect(&self, i: usize) -> RECT {
        let w = (W - 2 * M - 12) / 3;
        self.r(M + i as i32 * (w + 6), 370, w, 34)
    }
    fn act_rect(&self, i: usize) -> RECT {
        let w = (W - 2 * M - 6) / 2;
        self.r(M + i as i32 * (w + 6), 438, w, 34)
    }
    fn ind_rect(&self) -> RECT {
        self.r(M, 486, W - 2 * M, 22)
    }
    fn start_rect(&self) -> RECT {
        self.r(M, 522, W - 2 * M, 58)
    }

    fn items(&self) -> Vec<(u32, RECT)> {
        let mut v = Vec::with_capacity(20);
        for i in 0..CHIPS.len() {
            v.push((CHIP0 + i as u32, self.chip_rect(i)));
        }
        for i in 0..3 {
            v.push((TRIG0 + i as u32, self.trig_rect(i)));
        }
        v.push((KEYBOX, self.key_rect()));
        for i in 0..3 {
            v.push((BTN0 + i as u32, self.btn_rect(i)));
        }
        if SHARED.trigger.load(Relaxed) != TRIGGER_LMB {
            for i in 0..2 {
                v.push((ACT0 + i as u32, self.act_rect(i)));
            }
        }
        v.push((IND, self.ind_rect()));
        v.push((START, self.start_rect()));
        v
    }

    fn hit(&self, x: i32, y: i32) -> u32 {
        self.items().into_iter().find(|(_, r)| contains(r, x, y)).map(|(id, _)| id).unwrap_or(0)
    }

    fn invalidate(&self) {
        unsafe {
            InvalidateRect(self.hwnd, null_mut(), 0);
        }
    }

    unsafe fn place_edit(&self) {
        let f = self.field_rect();
        let h = self.s(32);
        let y = f.top + (f.bottom - f.top - h) / 2 + self.s(1);
        SetWindowPos(
            self.edit,
            null_mut(),
            f.left + self.s(14),
            y,
            f.right - f.left - self.s(80),
            h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        SendMessageW(self.edit, WM_SETFONT, self.fonts.num as usize, 1);
        SendMessageW(self.edit, EM_SETMARGINS, EC_LEFTMARGIN as usize, 0);
    }

    unsafe fn set_edit_value(&self, v: u32) {
        let w = wide(&v.to_string());
        SetWindowTextW(self.edit, w.as_ptr());
    }

    fn save(&self) {
        settings::save(&self.settings);
    }

    unsafe fn refresh_indicator(&mut self) {
        let vis = self.settings.indicator;
        let sc = self.scale;
        self.indicator.update(running(), vis, sc);
    }

    // ---------- действия ----------
    unsafe fn on_click(&mut self, id: u32) {
        match id {
            CHIP0..=15 => {
                let v = CHIPS[(id - CHIP0) as usize];
                SHARED.interval_ms.store(v, Relaxed);
                self.set_edit_value(v);
            }
            KEYBOX => {
                if self.capturing {
                    self.stop_capture();
                } else {
                    self.start_capture();
                }
            }
            TRIG0..=32 => SHARED.trigger.store((id - TRIG0) as u8, Relaxed),
            BTN0..=42 => SHARED.button.store((id - BTN0) as u8, Relaxed),
            ACT0..=51 => SHARED.action.store((id - ACT0) as u8, Relaxed),
            IND => {
                self.settings.indicator = !self.settings.indicator;
                self.refresh_indicator();
            }
            START => {
                SHARED.running.fetch_xor(true, Relaxed);
            }
            _ => return,
        }
        self.save();
        self.invalidate();
    }

    unsafe fn start_capture(&mut self) {
        self.capturing = true;
        SHARED.capturing.store(true, Relaxed);
        for vk in 0..256u32 {
            self.cap_prev[vk as usize] = clicker::key_down(vk);
        }
        SetTimer(self.hwnd, TIMER_CAPTURE, 15, None);
        self.invalidate();
    }

    unsafe fn stop_capture(&mut self) {
        self.capturing = false;
        SHARED.capturing.store(false, Relaxed);
        KillTimer(self.hwnd, TIMER_CAPTURE);
        self.invalidate();
    }

    unsafe fn capture_tick(&mut self) {
        for vk in 1..255u32 {
            let down = clicker::key_down(vk);
            let was = self.cap_prev[vk as usize];
            self.cap_prev[vk as usize] = down;
            if down && !was {
                if vk == 0x1B {
                    self.stop_capture(); // Esc — отмена
                    return;
                }
                if keys::allowed(vk) && vk != 0x02 {
                    SHARED.hotkey.store(vk, Relaxed);
                    self.save();
                    self.stop_capture();
                    return;
                }
            }
        }
    }

    // ---------- DPI / ресурсы ----------
    unsafe fn rebuild(&mut self) {
        self.fonts.delete();
        self.fonts = Fonts::new(self.scale);
        self.texture.clear();
        self.place_edit();
        self.refresh_indicator();
        self.invalidate();
    }

    // ---------- рисование ----------
    unsafe fn paint(&mut self, hdc: HDC) {
        let mut cr: RECT = std::mem::zeroed();
        GetClientRect(self.hwnd, &mut cr);
        let (cw, ch) = (cr.right.max(1), cr.bottom.max(1));

        let mem = CreateCompatibleDC(hdc);
        let bmp = CreateCompatibleBitmap(hdc, cw, ch);
        let old = SelectObject(mem, bmp);

        if self.texture.is_empty() || self.tex_size != (cw, ch) {
            self.texture = paper_texture(cw, ch, self.s(HEADER), self.scale);
            self.tex_size = (cw, ch);
        }
        blit_pixels(mem, 0, 0, cw, ch, &self.texture);
        self.draw(mem, cw);

        BitBlt(hdc, 0, 0, cw, ch, mem, 0, 0, SRCCOPY);
        SelectObject(mem, old);
        DeleteObject(bmp);
        DeleteDC(mem);
    }

    unsafe fn label(&self, hdc: HDC, txt: &str, y: i32) {
        let r = self.r(M, y, W - 2 * M, 16);
        text_ex(hdc, txt, &r, self.fonts.label, INK2, DT_LEFT | DT_SINGLELINE | DT_VCENTER, self.s(2).max(1));
        // точечная линия до правого края
        let tw = text_width(hdc, txt, self.fonts.label) + txt.chars().count() as i32 * self.s(2).max(1);
        hline_dotted(hdc, r.left + tw + self.s(8), r.right, (r.top + r.bottom) / 2 + self.s(1), LINE, self.s(3));
    }

    unsafe fn option(&self, hdc: HDC, id: u32, r: &RECT, txt: &str, selected: bool, f: HFONT) {
        let hov = self.hover == id;
        let (bg, fg, sh) = if selected {
            (SEL, SEL_TEXT, self.s(2))
        } else if hov {
            (CARD_HOVER, INK, self.s(2))
        } else {
            (CARD, INK, self.s(2))
        };
        card(hdc, r, bg, if selected { SEL } else { INK3 }, sh);
        text(hdc, txt, r, f, fg, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
    }

    unsafe fn draw(&self, hdc: HDC, cw: i32) {
        let f = &self.fonts;
        let on = running();
        let hk = keys::name(SHARED.hotkey.load(Relaxed));

        // ----- шапка (картон) -----
        text(hdc, "Автокликер", &self.r(M, 12, 240, 36), f.title, KRAFT_INK, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
        text(
            hdc,
            "кликает за тебя · бумажная версия",
            &self.r(M + 1, 45, 260, 18),
            f.sub,
            rgb(96, 70, 38),
            DT_LEFT | DT_SINGLELINE | DT_VCENTER,
        );
        // штамп состояния
        let st = self.r(W - M - 78, 20, 78, 30);
        let sc = if on { RED } else { GREEN };
        frame(hdc, &st, sc, self.s(2).max(2));
        let inner = rect(st.left + self.s(4), st.top + self.s(4), st.right - self.s(4), st.bottom - self.s(4));
        frame(hdc, &inner, sc, 1);
        text_ex(
            hdc,
            if on { "ВКЛ" } else { "ВЫКЛ" },
            &st,
            f.stamp,
            sc,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            self.s(2),
        );

        // ----- интервал -----
        self.label(hdc, "ИНТЕРВАЛ МЕЖДУ КЛИКАМИ", 92);
        let fr = self.field_rect();
        card(hdc, &fr, CARD, INK, self.s(3));
        let unit = rect(fr.right - self.s(64), fr.top, fr.right - self.s(14), fr.bottom);
        text(hdc, "мс", &unit, f.body_b, INK2, DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
        let cur = SHARED.interval_ms.load(Relaxed);
        for (i, v) in CHIPS.iter().enumerate() {
            let r = self.chip_rect(i);
            self.option(hdc, CHIP0 + i as u32, &r, &v.to_string(), cur == *v, f.body);
        }

        // ----- когда кликать -----
        let trig = SHARED.trigger.load(Relaxed);
        let lmb = trig == TRIGGER_LMB;
        self.label(hdc, "КОГДА КЛИКАТЬ", 218);
        for (i, t) in ["Держу ЛКМ", "Клавиша вкл/выкл", "Держу клавишу"].iter().enumerate() {
            self.option(hdc, TRIG0 + i as u32, &self.trig_rect(i), t, trig == i as u8, f.body);
        }
        let kr = self.key_rect();
        if self.capturing {
            card(hdc, &kr, CARD_HOVER, RED, self.s(2));
            let inner = rect(kr.left + self.s(4), kr.top + self.s(4), kr.right - self.s(4), kr.bottom - self.s(4));
            dashed(hdc, &inner, RED);
            text(hdc, "Нажмите клавишу…", &kr, f.body_b, RED, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        } else {
            let bg = if self.hover == KEYBOX { CARD_HOVER } else { CARD };
            card(hdc, &kr, bg, INK, self.s(3));
            let kf = if hk.chars().count() > 7 { f.body_b } else { f.key };
            let tr = rect(kr.left, kr.top, kr.right, kr.bottom - self.s(8));
            text(hdc, &hk, &tr, kf, INK, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            let cap = rect(kr.left, kr.bottom - self.s(15), kr.right, kr.bottom - self.s(2));
            text(hdc, "клавиша · нажми, чтобы сменить", &cap, f.small, INK3, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
        let hint = if self.capturing {
            "Нажмите любую клавишу или боковую кнопку мыши. Esc — отмена.".to_string()
        } else if lmb {
            format!("Включи ({hk} или кнопкой ниже), потом держи ЛКМ — кликает. Отпустил — стоп.")
        } else if trig == TRIGGER_HOLD {
            format!("Кликает, пока зажата {hk}. Отпустил — стоп.")
        } else {
            format!("{hk}: нажал — кликает, нажал ещё раз — стоп.")
        };
        let hr = rect(kr.right + self.s(12), kr.top - self.s(1), self.s(W - M), kr.bottom + self.s(2));
        text(hdc, &hint, &hr, f.small, INK2, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);

        // ----- кнопка мыши -----
        self.label(hdc, "КНОПКА МЫШИ", 350);
        let b = SHARED.button.load(Relaxed);
        for (i, t) in ["Левая", "Правая", "Средняя"].iter().enumerate() {
            self.option(hdc, BTN0 + i as u32, &self.btn_rect(i), t, b == i as u8, f.body);
        }

        // ----- действие -----
        self.label(hdc, "ЧТО ДЕЛАТЬ", 418);
        let a = if lmb { 0 } else { SHARED.action.load(Relaxed) };
        if lmb {
            // в режиме «Держу ЛКМ» кнопку и так держит пользователь — только клики
            let r = rect(self.s(M), self.act_rect(0).top, self.s(W - M), self.act_rect(0).bottom);
            dashed(hdc, &r, LINE);
            text(hdc, "Кликать, пока зажата ЛКМ", &r, f.body, INK2, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        } else {
            self.option(hdc, ACT0, &self.act_rect(0), "Кликать", a == 0, f.body);
            self.option(hdc, ACT0 + 1, &self.act_rect(1), "Зажать и держать", a == 1, f.body);
        }

        // ----- чекбокс индикатора -----
        let ir = self.ind_rect();
        let bs = self.s(18);
        let by = ir.top + (ir.bottom - ir.top - bs) / 2;
        let bx = rect(ir.left, by, ir.left + bs, by + bs);
        card(hdc, &bx, if self.hover == IND { CARD_HOVER } else { CARD }, INK, 0);
        if self.settings.indicator {
            check_mark(hdc, &bx, INK, self.s(2).max(2));
        }
        let tr = rect(ir.left + bs + self.s(10), ir.top, ir.right, ir.bottom);
        text(hdc, "Кружок в правом нижнем углу экрана", &tr, f.body, INK, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        // маленький пример цветов
        let tw = text_width(hdc, "Кружок в правом нижнем углу экрана", f.body);
        let cy = (ir.top + ir.bottom) / 2;
        let x0 = tr.left + tw + self.s(12);
        if x0 + self.s(30) < ir.right {
            disc(hdc, x0 + self.s(5), cy, self.s(5), RED, rgb(120, 30, 20));
            disc(hdc, x0 + self.s(20), cy, self.s(5), GREEN, rgb(25, 80, 40));
        }

        // ----- большая кнопка -----
        let sr = self.start_rect();
        let hov = self.hover == START;
        let col = match (on, hov) {
            (true, false) => RED,
            (true, true) => RED_HOVER,
            (false, false) => SEL,
            (false, true) => rgb(28, 25, 21),
        };
        fill(hdc, &rect(sr.left + self.s(3), sr.top + self.s(3), sr.right + self.s(3), sr.bottom + self.s(3)), SHADOW);
        fill(hdc, &sr, col);
        let inner = rect(sr.left + self.s(5), sr.top + self.s(5), sr.right - self.s(5), sr.bottom - self.s(5));
        dashed(hdc, &inner, if on { rgb(236, 160, 148) } else { rgb(150, 140, 122) });
        let big = match (lmb, on) {
            (true, false) => "ВКЛЮЧИТЬ",
            (true, true) => "ВЫКЛЮЧИТЬ",
            (false, false) => "СТАРТ",
            (false, true) => "СТОП",
        };
        text_ex(
            hdc,
            big,
            &sr,
            f.big,
            SEL_TEXT,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            self.s(5),
        );
        let hint2 = if lmb {
            format!("или {hk} — в любой программе, даже когда окно свёрнуто")
        } else if trig == TRIGGER_HOLD {
            format!("или держи {hk} — в любой программе")
        } else {
            format!("или {hk} — в любой программе, даже свёрнутой")
        };
        text(hdc, &hint2, &self.r(M, 586, W - 2 * M, 18), f.small, INK2, DT_CENTER | DT_SINGLELINE | DT_END_ELLIPSIS);

        // ----- подвал -----
        let ly = self.s(614);
        hline_dotted(hdc, self.s(M), cw - self.s(M), ly, INK3, self.s(4).max(3));
        let fy = self.s(620);
        let fh = self.s(24);
        disc(hdc, self.s(M) + self.s(6), fy + fh / 2, self.s(6), if on { RED } else { GREEN }, INK2);
        let status = if on && lmb && !clicking() {
            "Включено · зажми ЛКМ — пойдут клики".to_string()
        } else if on {
            if a == 1 {
                let sec = (clicker::now_ms().saturating_sub(SHARED.started_ms.load(Relaxed))) as f64 / 1000.0;
                format!("Работает · кнопка зажата {:.1} с", sec).replace('.', ",")
            } else {
                let n = SHARED.clicks.load(Relaxed);
                let ms = clicker::now_ms().saturating_sub(SHARED.started_ms.load(Relaxed)).max(1);
                let rate = n as f64 * 1000.0 / ms as f64;
                format!(
                    "Кликает · {} {} · {}/с",
                    group(n),
                    plural(n, "клик", "клика", "кликов"),
                    format!("{:.1}", rate).replace('.', ",")
                )
            }
        } else {
            "Выключено".to_string()
        };
        let sr2 = rect(self.s(M) + self.s(20), fy, cw - self.s(M) - self.s(50), fy + fh);
        text(hdc, &status, &sr2, f.body_b, INK, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        let vr = rect(cw - self.s(M) - self.s(60), fy, cw - self.s(M), fy + fh);
        text(hdc, &format!("v{VERSION}"), &vr, f.small, INK3, DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
    }
}

// ---------------- оконная процедура ----------------

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(a) = app() else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            a.paint(hdc);
            EndPaint(hwnd, &ps);
            0
        }
        WM_MOUSEMOVE => {
            if !a.tracking {
                let mut t = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut t);
                a.tracking = true;
            }
            let h = a.hit(x_of(lp), y_of(lp));
            if h != a.hover {
                a.hover = h;
                a.invalidate();
            }
            0
        }
        WM_MOUSELEAVE => {
            a.tracking = false;
            if a.hover != 0 {
                a.hover = 0;
                a.invalidate();
            }
            0
        }
        WM_SETCURSOR => {
            if lo(lp as usize) == HTCLIENT && a.hover != 0 && (wp as HWND) == hwnd {
                SetCursor(a.hand);
                return 1;
            }
            SetCursor(a.arrow);
            if (wp as HWND) == hwnd && lo(lp as usize) == HTCLIENT {
                return 1;
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            // свои же клики (кликер попал в окно) игнорируем
            if GetMessageExtraInfo() as usize == clicker::MAGIC {
                return 0;
            }
            SetFocus(hwnd);
            let id = a.hit(x_of(lp), y_of(lp));
            if a.capturing && id != KEYBOX {
                a.stop_capture();
            }
            if id != 0 {
                a.on_click(id);
            }
            0
        }
        WM_COMMAND => {
            if lo(wp) as usize == ID_EDIT {
                let code = hi(wp);
                if code == EN_CHANGE {
                    let mut buf = [0u16; 16];
                    let n = GetWindowTextW(a.edit, buf.as_mut_ptr(), buf.len() as i32);
                    let s = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
                    if let Ok(v) = s.trim().parse::<u32>() {
                        if v >= 1 {
                            SHARED.interval_ms.store(v.min(MAX_INTERVAL), Relaxed);
                            a.save();
                            a.invalidate();
                        }
                    }
                } else if code == EN_KILLFOCUS {
                    a.set_edit_value(SHARED.interval_ms.load(Relaxed));
                }
            }
            0
        }
        WM_CTLCOLOREDIT => {
            let hdc = wp as HDC;
            SetBkColor(hdc, CARD);
            SetTextColor(hdc, INK);
            a.edit_brush as LRESULT
        }
        WM_TIMER => {
            match wp {
                TIMER_CAPTURE => a.capture_tick(),
                TIMER_UI => {
                    a.ticks = a.ticks.wrapping_add(1);
                    if running() {
                        a.invalidate();
                    }
                    if a.ticks % 10 == 0 {
                        a.refresh_indicator();
                    }
                }
                _ => {}
            }
            0
        }
        WM_APP_STATE => {
            a.refresh_indicator();
            a.invalidate();
            0
        }
        WM_DPICHANGED => {
            let dpi = hi(wp);
            a.scale = dpi as f32 / 96.0;
            let r = &*(lp as *const RECT);
            SetWindowPos(
                hwnd,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            a.rebuild();
            0
        }
        WM_DESTROY => {
            SHARED.running.store(false, Relaxed);
            SHARED.quit.store(true, Relaxed);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn fail(msg: &str) -> ! {
    let t = wide(msg);
    let c = wide("Автокликер — ошибка");
    unsafe {
        MessageBoxW(null_mut(), t.as_ptr(), c.as_ptr(), MB_OK | MB_ICONERROR);
    }
    std::process::exit(1);
}

fn main() {
    std::panic::set_hook(Box::new(|info| {
        let t = wide(&format!("Непредвиденная ошибка:\n{info}"));
        let c = wide("Автокликер");
        unsafe {
            MessageBoxW(null_mut(), t.as_ptr(), c.as_ptr(), MB_OK | MB_ICONERROR);
        }
    }));

    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let hinst: HINSTANCE = GetModuleHandleW(null_mut());
        let cls = wide(CLASS);

        // один экземпляр: второй запуск просто показывает уже открытое окно
        let mname = wide("Local\\AutoClicker.Paper.SingleInstance");
        let _mutex = CreateMutexW(null_mut(), 0, mname.as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let other = FindWindowW(cls.as_ptr(), null_mut());
            if !other.is_null() {
                ShowWindow(other, SW_RESTORE);
                SetForegroundWindow(other);
            }
            return;
        }

        clicker::now_ms();
        clicker::enable_fast_timer();
        let settings = settings::load();

        let icon_big = LoadImageW(hinst, 1 as _, IMAGE_ICON, 0, 0, LR_DEFAULTSIZE) as HICON;
        let icon_small = LoadImageW(hinst, 1 as _, IMAGE_ICON, 16, 16, 0) as HICON;
        let arrow = LoadCursorW(null_mut(), IDC_ARROW);
        let hand = LoadCursorW(null_mut(), IDC_HAND);

        let mut wc: WNDCLASSEXW = std::mem::zeroed();
        wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
        wc.style = CS_HREDRAW | CS_VREDRAW;
        wc.lpfnWndProc = Some(wndproc);
        wc.hInstance = hinst;
        wc.hIcon = if icon_big.is_null() { LoadIconW(null_mut(), IDI_APPLICATION) } else { icon_big };
        wc.hIconSm = icon_small;
        wc.hCursor = arrow;
        wc.lpszClassName = cls.as_ptr();
        if RegisterClassExW(&wc) == 0 {
            fail("Не удалось зарегистрировать окно");
        }

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let title = wide("Автокликер");
        let hwnd = CreateWindowExW(
            0,
            cls.as_ptr(),
            title.as_ptr(),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            200,
            200,
            null_mut(),
            null_mut(),
            hinst,
            null_mut(),
        );
        if hwnd.is_null() {
            fail("Не удалось создать окно");
        }

        // размер под DPI монитора, по центру рабочей области
        let dpi = GetDpiForWindow(hwnd).max(96);
        let scale = dpi as f32 / 96.0;
        let mut wr = rect(0, 0, (W as f32 * scale).round() as i32, (H as f32 * scale).round() as i32);
        AdjustWindowRectExForDpi(&mut wr, style, 0, 0, dpi);
        let (ww, wh) = (wr.right - wr.left, wr.bottom - wr.top);
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(mon, &mut mi);
        let wa = mi.rcWork;
        let x = wa.left + ((wa.right - wa.left) - ww) / 2;
        let y = wa.top + ((wa.bottom - wa.top) - wh).max(0) / 2;
        SetWindowPos(hwnd, null_mut(), x, y, ww, wh, SWP_NOZORDER | SWP_NOACTIVATE);

        // Windows 11: заголовок окна в цвет картона
        let cap = rgb(KRAFT.0, KRAFT.1, KRAFT.2);
        let txt = KRAFT_INK;
        DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR as u32, &cap as *const u32 as _, 4);
        DwmSetWindowAttribute(hwnd, DWMWA_TEXT_COLOR as u32, &txt as *const u32 as _, 4);
        DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR as u32, &cap as *const u32 as _, 4);

        let edit_cls = wide("EDIT");
        let edit = CreateWindowExW(
            0,
            edit_cls.as_ptr(),
            null_mut(),
            WS_CHILD | WS_VISIBLE | ES_NUMBER as u32 | ES_AUTOHSCROLL as u32,
            0,
            0,
            10,
            10,
            hwnd,
            ID_EDIT as _,
            hinst,
            null_mut(),
        );
        SendMessageW(edit, EM_LIMITTEXT, 6, 0);

        let boxed = Box::new(App {
            hwnd,
            edit,
            scale,
            fonts: Fonts::new(scale),
            edit_brush: CreateSolidBrush(CARD),
            texture: Vec::new(),
            tex_size: (0, 0),
            hover: 0,
            tracking: false,
            capturing: false,
            cap_prev: [false; 256],
            settings,
            indicator: indicator::Indicator::new(hinst),
            ticks: 0,
            hand,
            arrow,
        });
        APP.store(Box::into_raw(boxed), Relaxed);
        let a = app().unwrap();
        a.place_edit();
        a.set_edit_value(SHARED.interval_ms.load(Relaxed));
        a.refresh_indicator();

        SHARED.hwnd.store(hwnd as isize, Relaxed);
        clicker::spawn_hook();
        let worker = clicker::spawn();

        SetTimer(hwnd, TIMER_UI, 100, None);
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            // Enter / Esc в поле интервала — просто снять фокус (без системного «дзынь»)
            if msg.message == WM_KEYDOWN
                && msg.hwnd == edit
                && (msg.wParam == VK_RETURN as usize || msg.wParam == VK_ESCAPE as usize)
            {
                SetFocus(hwnd);
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        SHARED.quit.store(true, Relaxed);
        let _ = worker.join(); // поток сам отпустит зажатую кнопку мыши
    }
}
