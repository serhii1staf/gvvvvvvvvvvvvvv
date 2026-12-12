//! Модальный диалог «разрешить / отказать» с объяснением, зачем нужно действие.
//! Программа ничего не делает без явного согласия пользователя: перед кнопкой
//! «Да, …» показывает, что именно произойдёт и почему. Esc — отказаться, Enter — разрешить.

use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::gfx::{contains, font, rect, rgb, text, wide};

const ACCENT_RED: u32 = rgb(226, 45, 73);
const ACCENT_RED_HOV: u32 = rgb(244, 66, 96);
const ACCENT_VIOLET: u32 = rgb(150, 99, 255);
const ACCENT_VIOLET_HOV: u32 = rgb(172, 130, 255);

pub struct Params<'a> {
    pub title: &'a str,
    /// «Зачем это нужно» — строка под заголовком.
    pub why: &'a str,
    /// Что произойдёт, по пунктам.
    pub lines: &'a [&'a str],
    pub ok_label: &'a str,
    /// подпись второй кнопки («Отказаться», «Без прав»…)
    pub cancel_label: &'a str,
    /// true — опасное действие (красная кнопка).
    pub danger: bool,
}

static DONE: AtomicBool = AtomicBool::new(false);
static RESULT: AtomicBool = AtomicBool::new(false);

struct Ui {
    font_title: HFONT,
    font_why: HFONT,
    font_body: HFONT,
    font_small: HFONT,
    font_btn: HFONT,
    hover: u8, // 0 — нет, 1 — отказаться, 2 — ок
    w: i32,
    h: i32,
    scale: f32,
    title: String,
    why: String,
    lines: Vec<String>,
    ok_label: String,
    cancel_label: String,
    danger: bool,
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_MOUSEMOVE => {
            let ui = &mut *(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Ui);
            let x = (lp & 0xFFFF) as i16 as i32;
            let y = ((lp >> 16) & 0xFFFF) as i16 as i32;
            let id = if contains(&cancel_rect(ui), x, y) { 1 } else if contains(&ok_rect(ui), x, y) { 2 } else { 0 };
            if id != ui.hover {
                ui.hover = id;
                InvalidateRect(hwnd, null_mut(), 0);
            }
            0
        }
        WM_SETCURSOR => {
            let ui = &*(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Ui);
            if ui.hover != 0 {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
            } else {
                SetCursor(LoadCursorW(null_mut(), IDC_ARROW));
            }
            1
        }
        WM_LBUTTONDOWN => {
            let ui = &*(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Ui);
            let x = (lp & 0xFFFF) as i16 as i32;
            let y = ((lp >> 16) & 0xFFFF) as i16 as i32;
            if contains(&cancel_rect(ui), x, y) {
                RESULT.store(false, Relaxed);
                DONE.store(true, Relaxed);
                DestroyWindow(hwnd);
            } else if contains(&ok_rect(ui), x, y) {
                RESULT.store(true, Relaxed);
                DONE.store(true, Relaxed);
                DestroyWindow(hwnd);
            }
            0
        }
        WM_KEYDOWN => {
            if wp as u32 == 0x1B || wp as u32 == 0x0D {
                RESULT.store(wp as u32 == 0x0D, Relaxed);
                DONE.store(true, Relaxed);
                DestroyWindow(hwnd);
            }
            0
        }
        WM_CLOSE => {
            RESULT.store(false, Relaxed);
            DONE.store(true, Relaxed);
            DestroyWindow(hwnd);
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let ui = &*(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Ui);
            paint(hwnd, hdc, ui);
            EndPaint(hwnd, &ps);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn s(ui: &Ui, v: i32) -> i32 {
    (v as f32 * ui.scale).round() as i32
}

fn ok_rect(ui: &Ui) -> RECT {
    let w = s(ui, 158);
    let h = s(ui, 40);
    rect(ui.w - s(ui, 18) - w, ui.h - s(ui, 18) - h, ui.w - s(ui, 18), ui.h - s(ui, 18))
}

fn cancel_rect(ui: &Ui) -> RECT {
    let w = s(ui, 128);
    let h = s(ui, 40);
    let ok = ok_rect(ui);
    rect(ok.left - s(ui, 10) - w, ok.top, ok.left - s(ui, 10), ok.top + h)
}

unsafe fn text_height(hdc: HDC, s_: &str, font_: HFONT, w: i32) -> i32 {
    let wide_s: Vec<u16> = s_.encode_utf16().collect();
    if wide_s.is_empty() {
        return 0;
    }
    let of = SelectObject(hdc, font_);
    let mut r = rect(0, 0, w.max(1), 10000);
    DrawTextW(hdc, wide_s.as_ptr(), wide_s.len() as i32, &mut r, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX);
    SelectObject(hdc, of);
    r.bottom - r.top
}

unsafe fn paint(hwnd: HWND, hdc: HDC, ui: &Ui) {
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut rc);
    let (w, h) = (rc.right, rc.bottom);
    // фон: тёмный сливовый градиент в два прохода
    crate::gfx::fill(hdc, &rect(0, 0, w, h / 2), rgb(38, 26, 58));
    crate::gfx::fill(hdc, &rect(0, h / 2, w, h), rgb(22, 15, 36));
    let accent = if ui.danger { ACCENT_RED } else { ACCENT_VIOLET };
    // акцентная вертикаль слева
    crate::gfx::fill(hdc, &rect(0, 0, s(ui, 5), h), accent);

    // щит с галочкой
    let pad = s(ui, 20);
    let icon_d = s(ui, 46);
    let t = s(ui, 16);
    let icon = rect(pad, t, pad + icon_d, t + icon_d);
    let cx = (icon.left + icon.right) / 2;
    let hw = (icon.right - icon.left) / 2;
    let pts = [
        POINT { x: cx, y: icon.top },
        POINT { x: cx + hw, y: icon.top + icon_d * 18 / 100 },
        POINT { x: cx + hw, y: icon.top + icon_d * 62 / 100 },
        POINT { x: cx, y: icon.bottom },
        POINT { x: cx - hw, y: icon.top + icon_d * 62 / 100 },
        POINT { x: cx - hw, y: icon.top + icon_d * 18 / 100 },
    ];
    let brush = CreateSolidBrush(accent);
    let pen = CreatePen(PS_SOLID, 1, accent);
    let ob = SelectObject(hdc, brush);
    let op = SelectObject(hdc, pen);
    Polygon(hdc, pts.as_ptr(), 6);
    SelectObject(hdc, ob);
    SelectObject(hdc, op);
    DeleteObject(brush);
    DeleteObject(pen);
    let inset = icon_d / 5;
    let ir = rect(icon.left + inset, icon.top + inset, icon.right - inset, icon.bottom - inset);
    let pen = CreatePen(PS_SOLID, s(ui, 3).max(2), rgb(255, 255, 255));
    let op = SelectObject(hdc, pen);
    let pts = [
        POINT { x: ir.left, y: (ir.top + ir.bottom) / 2 },
        POINT { x: ir.left + (ir.right - ir.left) * 40 / 100, y: ir.bottom - 1 },
        POINT { x: ir.right, y: ir.top + 1 },
    ];
    SetBkMode(hdc, TRANSPARENT as _);
    Polyline(hdc, pts.as_ptr(), 3);
    SelectObject(hdc, op);
    DeleteObject(pen);

    // заголовок и «зачем»
    let tx = icon.right + s(ui, 14);
    text(hdc, &ui.title, &rect(tx, s(ui, 14), w - pad, s(ui, 42)), ui.font_title, rgb(250, 247, 255), DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
    text(hdc, &ui.why, &rect(tx, s(ui, 40), w - pad, s(ui, 64)), ui.font_why, rgb(255, 178, 208), DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);

    // пункты
    let mut y = s(ui, 78);
    for line in ui.lines.iter() {
        let dot = rect(pad, y + s(ui, 5), pad + s(ui, 6), y + s(ui, 11));
        crate::gfx::fill(hdc, &dot, rgb(255, 120, 170));
        let hh = text_height(hdc, line, ui.font_body, w - pad - s(ui, 18));
        text(hdc, line, &rect(pad + s(ui, 18), y, w - pad, y + hh), ui.font_body, rgb(233, 227, 246), DT_LEFT | DT_WORDBREAK);
        y += hh + s(ui, 6);
    }

    // разделитель и подсказка
    let ly = h - s(ui, 80);
    crate::gfx::fill(hdc, &rect(pad, ly, w - pad, ly + 1), rgb(66, 50, 96));
    text(hdc, "Ничего не произойдёт без твоего согласия · Esc — отказаться", &rect(pad, ly + s(ui, 6), w - pad, ly + s(ui, 22)), ui.font_small, rgb(150, 138, 178), DT_LEFT | DT_SINGLELINE | DT_VCENTER);

    // кнопки
    let ok = ok_rect(ui);
    let cancel = cancel_rect(ui);
    let hov_ok = ui.hover == 2;
    let hov_cancel = ui.hover == 1;
    let ok_bg = if ui.danger {
        if hov_ok { ACCENT_RED_HOV } else { ACCENT_RED }
    } else if hov_ok {
        ACCENT_VIOLET_HOV
    } else {
        ACCENT_VIOLET
    };
    let ghost = if hov_cancel { rgb(58, 44, 84) } else { rgb(44, 33, 66) };
    round_btn(hdc, &cancel, ghost, rgb(96, 76, 132));
    round_btn(hdc, &ok, ok_bg, ok_bg);
    text(hdc, &ui.cancel_label, &cancel, ui.font_btn, rgb(228, 222, 244), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    text(hdc, &ui.ok_label, &ok, ui.font_btn, rgb(255, 255, 255), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
}

unsafe fn round_btn(hdc: HDC, r: &RECT, fill_c: u32, border: u32) {
    let rad = (r.bottom - r.top) / 2;
    let brush = CreateSolidBrush(fill_c);
    let pen = CreatePen(PS_SOLID, 1, border);
    let ob = SelectObject(hdc, brush);
    let op = SelectObject(hdc, pen);
    RoundRect(hdc, r.left, r.top, r.right, r.bottom, rad * 2, rad * 2);
    SelectObject(hdc, ob);
    SelectObject(hdc, op);
    DeleteObject(brush);
    DeleteObject(pen);
}

/// Показать диалог; true — пользователь нажал разрешающую кнопку.
pub unsafe fn confirm(owner: HWND, scale: f32, p: &Params) -> bool {
    let cls = wide("AutoClickerAsk");
    let mut wc: WNDCLASSEXW = std::mem::zeroed();
    wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
    wc.lpfnWndProc = Some(proc);
    wc.hInstance = GetModuleHandleW(null_mut());
    wc.lpszClassName = cls.as_ptr();
    RegisterClassExW(&wc); // повторная регистрация — не страшно

    let mut ui = Ui {
        font_title: font((17.0 * scale).round() as i32, 700, false, "Segoe UI"),
        font_why: font((12.0 * scale).round() as i32, 600, false, "Segoe UI"),
        font_body: font((12.5 * scale).round() as i32, 400, false, "Segoe UI"),
        font_small: font((10.5 * scale).round() as i32, 400, false, "Segoe UI"),
        font_btn: font((12.5 * scale).round() as i32, 700, false, "Segoe UI"),
        hover: 0,
        w: (470.0 * scale).round() as i32,
        h: 0,
        scale,
        title: p.title.to_string(),
        why: p.why.to_string(),
        lines: p.lines.iter().map(|l| l.to_string()).collect(),
        ok_label: p.ok_label.to_string(),
        cancel_label: if p.cancel_label.is_empty() { "Отказаться".to_string() } else { p.cancel_label.to_string() },
        danger: p.danger,
    };
    // высота по содержимому: прикидываем шрифтами первого «ненасыщенного» HDC
    let screen = GetDC(null_mut());
    let mut text_h = 0i32;
    {
        let tm_font = ui.font_body;
        for line in &ui.lines {
            text_h += text_height(screen, line, tm_font, ui.w - (38.0 * scale) as i32) + (8.0 * scale) as i32;
        }
    }
    ReleaseDC(null_mut(), screen);
    ui.h = (92.0 * scale) as i32 + text_h + (88.0 * scale) as i32;
    // крупный текст мог не замеряться — минимум осмысленный размер
    ui.h = ui.h.max((230.0 * scale) as i32);

    DONE.store(false, Relaxed);
    RESULT.store(false, Relaxed);

    // центр поверх владельца
    let mut orc: RECT = std::mem::zeroed();
    GetWindowRect(owner, &mut orc);
    let x = orc.left + ((orc.right - orc.left) - ui.w) / 2;
    let y = orc.top + ((orc.bottom - orc.top) - ui.h) / 2;

    let title = wide("Автокликер — нужно твоё разрешение");
    let hwnd = CreateWindowExW(
        WS_EX_DLGMODALFRAME | WS_EX_TOPMOST,
        cls.as_ptr(),
        title.as_ptr(),
        WS_POPUP | WS_BORDER,
        x,
        y,
        ui.w,
        ui.h,
        owner,
        null_mut(),
        GetModuleHandleW(null_mut()),
        null_mut(),
    );
    if hwnd.is_null() {
        return false;
    }
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, &mut ui as *mut Ui as isize);
    // скруглённые углы на Win11 (на Win10 — обычное окно)
    let pref: i32 = 2; // DWMWCP_ROUND
    DwmSetWindowAttribute(hwnd, 33 /* DWMWA_WINDOW_CORNER_PREFERENCE */, &pref as *const i32 as _, 4);
    let dark_mode: i32 = 1;
    DwmSetWindowAttribute(hwnd, 20 /* DWMWA_USE_IMMERSIVE_DARK_MODE */, &dark_mode as *const i32 as _, 4);

    EnableWindow(owner, 0);
    ShowWindow(hwnd, SW_SHOW);
    SetForegroundWindow(hwnd);
    SetFocus(hwnd);

    let mut msg: MSG = std::mem::zeroed();
    while !DONE.load(Relaxed) && GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }

    EnableWindow(owner, 1);
    SetForegroundWindow(owner);
    DeleteObject(ui.font_title);
    DeleteObject(ui.font_why);
    DeleteObject(ui.font_body);
    DeleteObject(ui.font_small);
    DeleteObject(ui.font_btn);
    RESULT.load(Relaxed)
}
