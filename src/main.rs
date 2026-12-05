#![windows_subsystem = "windows"]
//! Автокликер для Windows — окно в «бумажном» стиле.
//! Rust + чистый Win32/GDI: без браузера, без рантаймов, один маленький exe.
//! Большое окно с боковыми вкладками: «Кликер», «Зум», «Где», «Графика», «FPS».

mod boost;
mod clicker;
mod filter;
mod game;
mod gfx;
mod indicator;
mod keys;
mod settings;
mod zoom;

use std::ptr::null_mut;
use std::sync::atomic::{AtomicPtr, Ordering::Relaxed};
use std::sync::Mutex;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Controls::{EM_LIMITTEXT, EM_SETMARGINS, WM_MOUSELEAVE};
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use clicker::{SHARED, TRIGGER_HOLD, TRIGGER_LMB, WM_APP_PICKED, WM_APP_RMB, WM_APP_STATE};
use gfx::*;

pub const MAX_INTERVAL: u32 = 600_000;
const VERSION: &str = env!("CARGO_PKG_VERSION");
const CLASS: &str = "AutoClickerPaperWindow";

// логические размеры окна (при 100% масштабе). Окно можно растягивать и разворачивать.
const W0: i32 = 980;
const H0: i32 = 640;
const MIN_W: i32 = 900;
const MIN_H: i32 = 600;
const M: i32 = 22;
const HEADER: i32 = 74;
/// ширина боковой панели с вкладками
const SB: i32 = 236;
/// левый край содержимого вкладки
const CX: i32 = SB + 26;
/// максимальная ширина содержимого (на широком экране не растягиваем бесконечно)
const CMAX: i32 = 760;
const TAB_Y: i32 = 98;
const TAB_H: i32 = 46;
const TAB_GAP: i32 = 6;
const WIN_STYLE: WINDOW_STYLE = WS_OVERLAPPEDWINDOW;

const ID_EDIT: usize = 100;
const TIMER_UI: usize = 1;
const TIMER_CAPTURE: usize = 2;
const TIMER_ZOOM: usize = 3;
const WM_APP_RESTARTED: u32 = 0x8000 + 20;

// кликабельные элементы
const TAB0: u32 = 1; // 1..=5
const CHIP0: u32 = 10; // 10..=15
const KEYBOX: u32 = 20;
const TRIG0: u32 = 30; // 30..=32
const BTN0: u32 = 40; // 40..=42
const ACT0: u32 = 50; // 50..=51
const IND: u32 = 60;
const START: u32 = 70;
const ZON: u32 = 80;
const ZMODE0: u32 = 81; // 81..=82
const ZLVL0: u32 = 90; // 90..=95
const ZSIZE0: u32 = 100; // 100..=102
const ZCROSS: u32 = 110;
const WHERE0: u32 = 120; // 120..=121
const PICK: u32 = 130;
const HIDCUR: u32 = 140;
const GAMECLK: u32 = 145;
const GCOL0: u32 = 150; // 150..=157
const RQ0: u32 = 160; // 160..=163
const RT0: u32 = 170; // 170..=173
const RM0: u32 = 180; // 180..=183
const RGRASS: u32 = 190;
const RSKY: u32 = 191;
const RLOD: u32 = 192;
const RRESET: u32 = 193;
const RREN0: u32 = 200; // 200..=203
const RDPI: u32 = 210;
const RLIGHT: u32 = 211;
const RFS: u32 = 212;
const RPOTATO: u32 = 213;
const RESTART: u32 = 220;
const BPRIO: u32 = 230;
const BBG: u32 = 231;
const BPOWER: u32 = 232;
const BMIN: u32 = 233;

const TAB_CLICKER: u8 = 0;
const TAB_ZOOM: u8 = 1;
const TAB_WHERE: u8 = 2;
const TAB_GFX: u8 = 3;
const TAB_BOOST: u8 = 4;
const TAB_NAMES: [(&str, &str); 5] = [
    ("Кликер", "интервал, кнопка, режим"),
    ("Зум", "приближение на ПКМ"),
    ("Где", "только в игре, индикатор"),
    ("Графика", "цвета экрана, Roblox"),
    ("FPS", "ускорение, рестарт Roblox"),
];

/// Результат перезапуска Roblox из фонового потока.
static RESTART_MSG: Mutex<String> = Mutex::new(String::new());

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
    /// логический размер клиентской области
    lw: i32,
    lh: i32,
    hover: u32,
    tracking: bool,
    capturing: bool,
    picking: bool,
    cap_prev: [bool; 256],
    tab: u8,
    settings: settings::Settings,
    indicator: indicator::Indicator,
    zoom: zoom::Zoom,
    game: game::Running,
    rbx_status: String,
    /// состояние настроек у запущенного Roblox (ок?, текст)
    rbx_live: Option<(bool, String)>,
    boost: boost::Boost,
    /// какие фоновые программы сейчас приторможены
    boosted: Vec<String>,
    /// перезапуск Roblox: идёт сейчас / ждёт подтверждения (до какого тика) / итог
    restarting: bool,
    restart_armed: u32,
    restart_msg: String,
    /// до какого тика показывать restart_msg
    msg_until: u32,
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

fn level_label(v: f32) -> String {
    if v.fract() == 0.0 {
        format!("{}×", v as i32)
    } else {
        format!("{v:.1}×").replace('.', ",")
    }
}

impl App {
    fn s(&self, v: i32) -> i32 {
        (v as f32 * self.scale).round() as i32
    }
    fn r(&self, l: i32, t: i32, w: i32, h: i32) -> RECT {
        rect(self.s(l), self.s(t), self.s(l + w), self.s(t + h))
    }
    /// ширина содержимого вкладки (логическая)
    fn cw(&self) -> i32 {
        (self.lw - M - CX).min(CMAX)
    }
    /// левый/правый край содержимого в пикселях
    fn cl(&self) -> i32 {
        self.s(CX)
    }
    fn cr(&self) -> i32 {
        self.s(CX + self.cw())
    }
    fn cols(&self, n: i32, i: usize, y: i32, h: i32) -> RECT {
        let gap = 6;
        let w = (self.cw() - gap * (n - 1)) / n;
        self.r(CX + i as i32 * (w + gap), y, w, h)
    }
    fn row(&self, y: i32, h: i32) -> RECT {
        self.r(CX, y, self.cw(), h)
    }

    // ---------- раскладка ----------
    // боковая панель
    fn tab_rect(&self, i: usize) -> RECT {
        self.r(M, TAB_Y + i as i32 * (TAB_H + TAB_GAP), SB - M - 14, TAB_H)
    }
    fn side_game_rect(&self) -> RECT {
        self.r(M, TAB_Y + 5 * (TAB_H + TAB_GAP) + 8, SB - M - 14, 40)
    }
    fn start_rect(&self) -> RECT {
        self.r(M, self.lh - 160, SB - M - 14, 58)
    }
    // вкладка «Кликер»
    fn field_rect(&self) -> RECT {
        self.r(CX, 116, self.cw() / 2 - 3, 50)
    }
    fn chip_rect(&self, i: usize) -> RECT {
        self.cols(6, i, 176, 28)
    }
    fn trig_rect(&self, i: usize) -> RECT {
        self.cols(3, i, 238, 38)
    }
    fn key_rect(&self) -> RECT {
        self.r(CX, 286, 160, 44)
    }
    fn btn_rect(&self, i: usize) -> RECT {
        self.cols(3, i, 364, 34)
    }
    fn act_rect(&self, i: usize) -> RECT {
        self.cols(2, i, 430, 34)
    }
    fn gameclk_rect(&self) -> RECT {
        self.row(474, 24)
    }
    // вкладка «Графика»
    fn gcol_rect(&self, i: usize) -> RECT {
        self.cols(8, i, 114, 30)
    }
    fn rrow_rect(&self, row: i32, i: usize) -> RECT {
        let x0 = CX + 86;
        let w = (CX + self.cw() - x0 - 18) / 4;
        self.r(x0 + i as i32 * (w + 6), 198 + row * 31, w, 26)
    }
    fn rchk_rect(&self, i: usize) -> RECT {
        let half = self.cw() / 2;
        let (col, row) = ((i % 2) as i32, (i / 2) as i32);
        self.r(CX + col * (half + 6), 326 + row * 26, half - 6, 22)
    }
    fn rbtn_rect(&self, i: usize) -> RECT {
        match i {
            0 => self.r(CX, 410, 210, 32),
            1 => self.r(CX + 218, 410, 110, 32),
            _ => self.r(CX + self.cw() - 230, 410, 230, 32),
        }
    }
    // вкладка «FPS»
    fn restart_rect(&self) -> RECT {
        self.r(CX, 116, 250, 46)
    }
    fn bchk_rect(&self, i: usize) -> RECT {
        self.row(198 + i as i32 * 58, 22)
    }
    // вкладка «Зум»
    fn zon_rect(&self) -> RECT {
        self.row(98, 22)
    }
    fn zmode_rect(&self, i: usize) -> RECT {
        self.cols(2, i, 152, 38)
    }
    fn zlvl_rect(&self, i: usize) -> RECT {
        self.cols(6, i, 224, 30)
    }
    fn zsize_rect(&self, i: usize) -> RECT {
        self.cols(3, i, 290, 34)
    }
    fn zcross_rect(&self) -> RECT {
        self.row(336, 22)
    }
    // вкладка «Где работает»
    fn where_rect(&self, i: usize) -> RECT {
        self.cols(2, i, 116, 38)
    }
    fn prog_rect(&self) -> RECT {
        self.r(CX, 166, self.cw() - 118, 44)
    }
    fn pick_rect(&self) -> RECT {
        self.r(CX + self.cw() - 110, 166, 110, 44)
    }
    fn hidcur_rect(&self) -> RECT {
        self.row(268, 22)
    }
    fn ind_rect(&self) -> RECT {
        self.row(352, 22)
    }

    fn items(&self) -> Vec<(u32, RECT)> {
        let mut v = Vec::with_capacity(32);
        for i in 0..TAB_NAMES.len() {
            v.push((TAB0 + i as u32, self.tab_rect(i)));
        }
        match self.tab {
            TAB_CLICKER => {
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
                v.push((GAMECLK, self.gameclk_rect()));
            }
            TAB_GFX => {
                for i in 0..game::COLOR_NAMES.len() {
                    v.push((GCOL0 + i as u32, self.gcol_rect(i)));
                }
                for i in 0..4 {
                    v.push((RQ0 + i as u32, self.rrow_rect(0, i)));
                    v.push((RT0 + i as u32, self.rrow_rect(1, i)));
                    v.push((RM0 + i as u32, self.rrow_rect(2, i)));
                    v.push((RREN0 + i as u32, self.rrow_rect(3, i)));
                }
                for (i, id) in [RGRASS, RSKY, RLOD, RDPI, RLIGHT, RFS].iter().enumerate() {
                    v.push((*id, self.rchk_rect(i)));
                }
                v.push((RPOTATO, self.rbtn_rect(0)));
                v.push((RRESET, self.rbtn_rect(1)));
                v.push((RESTART, self.rbtn_rect(2)));
            }
            TAB_BOOST => {
                v.push((RESTART, self.restart_rect()));
                for (i, id) in [BPRIO, BBG, BPOWER, BMIN].iter().enumerate() {
                    v.push((*id, self.bchk_rect(i)));
                }
            }
            TAB_ZOOM => {
                v.push((ZON, self.zon_rect()));
                for i in 0..2 {
                    v.push((ZMODE0 + i as u32, self.zmode_rect(i)));
                }
                for i in 0..zoom::LEVELS.len() {
                    v.push((ZLVL0 + i as u32, self.zlvl_rect(i)));
                }
                if self.settings.zoom_mode == zoom::MODE_CIRCLE {
                    for i in 0..zoom::SIZES.len() {
                        v.push((ZSIZE0 + i as u32, self.zsize_rect(i)));
                    }
                    v.push((ZCROSS, self.zcross_rect()));
                }
            }
            _ => {
                for i in 0..2 {
                    v.push((WHERE0 + i as u32, self.where_rect(i)));
                }
                v.push((PICK, self.pick_rect()));
                v.push((HIDCUR, self.hidcur_rect()));
                v.push((IND, self.ind_rect()));
            }
        }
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

    /// Пересчитать логический размер после изменения окна.
    unsafe fn update_size(&mut self) {
        let mut cr: RECT = std::mem::zeroed();
        GetClientRect(self.hwnd, &mut cr);
        if cr.right <= 0 || cr.bottom <= 0 {
            return; // свёрнуто
        }
        self.lw = (cr.right as f32 / self.scale).round() as i32;
        self.lh = (cr.bottom as f32 / self.scale).round() as i32;
        self.place_edit();
        self.invalidate();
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
            (f.right - f.left - self.s(80)).min(self.s(300)),
            h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        SendMessageW(self.edit, WM_SETFONT, self.fonts.num as usize, 1);
        SendMessageW(self.edit, EM_SETMARGINS, EC_LEFTMARGIN as usize, 0);
        ShowWindow(self.edit, if self.tab == TAB_CLICKER { SW_SHOW } else { SW_HIDE });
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
        // 🟢 выключено · 🔴 включено и работает · 🟡 включено, но здесь пауза (не та программа / курсор)
        let color = if !running() {
            GREEN
        } else {
            match filter::check() {
                filter::Why::Other(_) | filter::Why::Cursor => AMBER,
                _ => RED,
            }
        };
        self.indicator.update(color, vis, sc);
    }

    // ---------- зум ----------
    fn zoom_wanted(&self) -> bool {
        self.settings.zoom_on
            && SHARED.phys_rmb.load(Relaxed)
            && (SHARED.trigger.load(Relaxed) != TRIGGER_LMB || running())
            && filter::allowed()
    }

    fn zoom_level(&self) -> f32 {
        zoom::LEVELS[self.settings.zoom_level.min(zoom::LEVELS.len() - 1)]
    }

    unsafe fn apply_zoom(&mut self, force: bool) {
        let want = self.zoom_wanted();
        if want && (!self.zoom.active || force) {
            let s = &self.settings;
            let size = zoom::SIZES[s.zoom_size.min(zoom::SIZES.len() - 1)];
            let level = self.zoom_level();
            self.zoom.show(s.zoom_mode, level, size, s.crosshair);
            SetTimer(self.hwnd, TIMER_ZOOM, 15, None);
        } else if !want && self.zoom.active {
            self.zoom.hide();
            KillTimer(self.hwnd, TIMER_ZOOM);
        }
    }

    // ---------- действия ----------
    unsafe fn on_click(&mut self, id: u32) {
        match id {
            TAB0..=5 => {
                self.tab = (id - TAB0) as u8;
                if self.capturing {
                    self.stop_capture();
                }
                self.place_edit();
                self.invalidate();
                return;
            }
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
            ZON => self.settings.zoom_on = !self.settings.zoom_on,
            ZMODE0..=82 => self.settings.zoom_mode = (id - ZMODE0) as u8,
            ZLVL0..=95 => self.settings.zoom_level = (id - ZLVL0) as usize,
            ZSIZE0..=102 => self.settings.zoom_size = (id - ZSIZE0) as usize,
            ZCROSS => self.settings.crosshair = !self.settings.crosshair,
            WHERE0..=121 => filter::ONLY_TARGET.store(id == WHERE0 + 1, Relaxed),
            PICK => {
                self.picking = !self.picking;
                SHARED.picking.store(self.picking, Relaxed);
                self.invalidate();
                return;
            }
            GAMECLK => {
                SHARED.game_clicks.fetch_xor(true, Relaxed);
            }
            GCOL0..=157 => {
                self.settings.color = (id - GCOL0) as u8;
                self.apply_color();
            }
            RQ0..=163 => self.set_rbx(|r| r.quality = (id - RQ0) as u8),
            RT0..=173 => self.set_rbx(|r| r.textures = (id - RT0) as u8),
            RM0..=183 => self.set_rbx(|r| r.msaa = (id - RM0) as u8),
            RGRASS => self.set_rbx(|r| r.no_grass = !r.no_grass),
            RSKY => self.set_rbx(|r| r.gray_sky = !r.gray_sky),
            RLOD => self.set_rbx(|r| r.low_detail = !r.low_detail),
            RRESET => self.set_rbx(|r| *r = game::Rbx::default()),
            RREN0..=203 => self.set_rbx(|r| r.renderer = (id - RREN0) as u8),
            RDPI => self.set_rbx(|r| r.no_dpi = !r.no_dpi),
            RLIGHT => self.set_rbx(|r| r.pause_light = !r.pause_light),
            RFS => self.set_rbx(|r| r.exclusive_fs = !r.exclusive_fs),
            RPOTATO => self.set_rbx(|r| *r = game::Rbx::potato()),
            RESTART => {
                self.on_restart();
                self.invalidate();
                return;
            }
            BPRIO => self.settings.boost_prio = !self.settings.boost_prio,
            BBG => self.settings.boost_bg = !self.settings.boost_bg,
            BPOWER => self.settings.boost_power = !self.settings.boost_power,
            BMIN => self.settings.boost_min = !self.settings.boost_min,
            HIDCUR => {
                let v = !filter::HIDDEN_CURSOR_ONLY.load(Relaxed);
                filter::HIDDEN_CURSOR_ONLY.store(v, Relaxed);
            }
            START => {
                SHARED.running.fetch_xor(true, Relaxed);
            }
            _ => return,
        }
        self.save();
        if matches!(id, BPRIO | BBG | BPOWER) {
            self.run_boost();
        }
        self.apply_zoom(true);
        self.invalidate();
    }

    // ---------- FPS ----------
    /// Игра сейчас на переднем плане?
    fn game_foreground(&self) -> bool {
        if self.game.pid == 0 {
            return false;
        }
        unsafe {
            let fg = GetForegroundWindow();
            if fg.is_null() {
                return false;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(fg, &mut pid);
            pid == self.game.pid
        }
    }

    fn run_boost(&mut self) {
        let s = &self.settings;
        let want = boost::Want { prio: s.boost_prio, background: s.boost_bg, power: s.boost_power };
        let pid = if self.game.pid != 0 { Some(self.game.pid) } else { None };
        let fg = self.game_foreground();
        let names = self.boost.tick(&want, pid, fg);
        if names != self.boosted {
            self.boosted = names;
            self.invalidate();
        }
    }

    /// Кнопка «Перезапустить Roblox»: первый клик — «точно?», второй — перезапуск (в фоне, окно не замирает).
    unsafe fn on_restart(&mut self) {
        if self.restarting {
            return;
        }
        let running = self.game.is_roblox() || boost::roblox_running();
        if running && self.restart_armed <= self.ticks {
            self.restart_armed = self.ticks + 40; // 4 секунды на подтверждение
            return;
        }
        self.restart_armed = 0;
        self.restarting = true;
        self.restart_msg = if running { "Закрываю Roblox…".into() } else { "Запускаю Roblox…".into() };
        let rbx = self.settings.rbx;
        let hwnd = self.hwnd as isize;
        std::thread::spawn(move || {
            let msg = boost::restart_roblox(game::installed_exe(), |exe| {
                game::apply(&rbx, exe);
            });
            if let Ok(mut m) = RESTART_MSG.lock() {
                *m = msg;
            }
            unsafe {
                PostMessageW(hwnd as HWND, WM_APP_RESTARTED, 0, 0);
            }
        });
    }

    fn restart_label(&self) -> &'static str {
        if self.restarting {
            "Перезапускаю…"
        } else if self.restart_armed > self.ticks {
            "Точно? Нажми ещё раз"
        } else if self.game.is_roblox() {
            "↻ Перезапустить Roblox"
        } else {
            "▶ Запустить Roblox"
        }
    }

    // ---------- графика ----------
    /// Цветовой фильтр: включён, если выбран и сейчас активна «своя» программа
    /// (или окно автокликера — чтобы сразу видеть результат).
    unsafe fn apply_color(&mut self) {
        let m = match filter::check() {
            filter::Why::Other(_) => None,
            _ => game::color_matrix(self.settings.color),
        };
        self.zoom.set_color(m);
    }

    unsafe fn set_rbx(&mut self, f: impl FnOnce(&mut game::Rbx)) {
        f(&mut self.settings.rbx);
        self.restart_msg.clear();
        self.write_rbx(true);
        self.refresh_rbx_live();
    }

    /// Записать флаги Roblox. `user` — пользователь только что что-то поменял (показать результат).
    unsafe fn write_rbx(&mut self, user: bool) {
        let exe = self.game.roblox_exe.clone();
        if !game::roblox_installed(exe.as_deref()) {
            self.rbx_status = "Roblox не найден на этом ПК — настройки применятся, когда он появится.".into();
            return;
        }
        let (ok, err) = game::apply(&self.settings.rbx, exe.as_deref());
        if err > 0 {
            self.rbx_status = format!("Не удалось записать {err} файл(а) — запусти автокликер от администратора.");
        } else if user {
            let def = self.settings.rbx == game::Rbx::default();
            self.rbx_status = if def {
                format!("Всё как в самом Roblox ({ok} папк.). Перезапусти Roblox.")
            } else if self.game.is_roblox() {
                "Сохранено. Перезапусти Roblox, чтобы применилось.".into()
            } else {
                "Сохранено — применится при следующем запуске Roblox.".into()
            };
        }
    }

    fn refresh_rbx_live(&mut self) {
        let live = game::rbx_state(&self.settings.rbx, &self.game);
        if live != self.rbx_live {
            self.rbx_live = live;
            self.invalidate();
        }
    }

    unsafe fn detect_game(&mut self) {
        let fg = filter::foreground_ident();
        let g = game::detect(&fg);
        self.refresh_rbx_live();
        if g != self.game {
            let became_roblox = g.is_roblox() && !self.game.is_roblox();
            let became_game = g.pid != 0 && self.game.pid == 0;
            self.game = g;
            // свернуть себя, когда запускается игра (свёрнутое окно не рисуется вообще)
            if became_game && self.settings.boost_min && self.ticks > 30 {
                ShowWindow(self.hwnd, SW_MINIMIZE);
            }
            if became_roblox && self.settings.rbx != game::Rbx::default() {
                self.write_rbx(false);
            }
            self.refresh_rbx_live();
            self.invalidate();
        }
        self.run_boost();
    }

    unsafe fn on_picked(&mut self) {
        self.picking = false;
        SHARED.picking.store(false, Relaxed);
        let (x, y) = (SHARED.pick_x.load(Relaxed), SHARED.pick_y.load(Relaxed));
        if let Some(name) = filter::ident_at(x, y) {
            filter::set_target(&name);
            filter::ONLY_TARGET.store(true, Relaxed);
            self.save();
        }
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
        let r = self.row(y, 16);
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

    unsafe fn checkbox(&self, hdc: HDC, id: u32, r: &RECT, txt: &str, on: bool) {
        let bs = self.s(18);
        let by = r.top + (r.bottom - r.top - bs) / 2;
        let bx = rect(r.left, by, r.left + bs, by + bs);
        card(hdc, &bx, if self.hover == id { CARD_HOVER } else { CARD }, INK, 0);
        if on {
            check_mark(hdc, &bx, INK, self.s(2).max(2));
        }
        let tr = rect(r.left + bs + self.s(10), r.top, r.right, r.bottom);
        text(hdc, txt, &tr, self.fonts.body, INK, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
    }

    unsafe fn note(&self, hdc: HDC, txt: &str, y: i32, h: i32) {
        let r = self.row(y, h);
        text(hdc, txt, &r, self.fonts.small, INK2, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
    }

    /// Боковая панель: вкладки-карточки, карточка игры, пунктир-разделитель.
    unsafe fn draw_tabs(&self, hdc: HDC) {
        let f = &self.fonts;
        for (i, (name, cap)) in TAB_NAMES.iter().enumerate() {
            let r = self.tab_rect(i);
            let id = TAB0 + i as u32;
            let sel = self.tab as usize == i;
            let (bg, border, fg, fg2) = if sel {
                (SEL, SEL, SEL_TEXT, rgb(196, 184, 160))
            } else if self.hover == id {
                (CARD_HOVER, INK3, INK, INK2)
            } else {
                (CARD, LINE, INK, INK2)
            };
            card(hdc, &r, bg, border, if sel { self.s(3) } else { self.s(2) });
            if sel {
                // красная «закладка» слева
                fill(hdc, &rect(r.left, r.top, r.left + self.s(5), r.bottom), RED);
                let ar = rect(r.right - self.s(26), r.top, r.right - self.s(6), r.bottom);
                text(hdc, "›", &ar, f.title, fg, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            }
            let pad = self.s(17);
            let t1 = rect(r.left + pad, r.top + self.s(6), r.right - self.s(26), r.top + self.s(27));
            text(hdc, name, &t1, f.body_b, fg, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            let t2 = rect(r.left + pad, r.top + self.s(26), r.right - self.s(26), r.bottom - self.s(5));
            text(hdc, cap, &t2, f.small, fg2, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        }

        // карточка «какая игра запущена»
        let gr = self.side_game_rect();
        dashed(hdc, &gr, LINE);
        let found = !self.game.name.is_empty();
        let cy = (gr.top + gr.bottom) / 2;
        let (dc, db) = if found { (GREEN, rgb(25, 80, 40)) } else { (LINE, INK3) };
        disc(hdc, gr.left + self.s(16), cy, self.s(6), dc, db);
        let tr = rect(gr.left + self.s(30), gr.top, gr.right - self.s(6), gr.bottom);
        let (t, col) = if found { (format!("Игра: {}", self.game.name), INK) } else { ("Игра не запущена".to_string(), INK2) };
        text(hdc, &t, &tr, f.body_b, col, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);

        // пунктир между панелью и содержимым
        let x = self.s(SB);
        let step = self.s(4).max(3);
        let mut y = self.s(HEADER + 22);
        let y2 = self.s(self.lh - 48);
        while y < y2 {
            fill(hdc, &rect(x, y, x + 1, y + 1), INK3);
            y += step;
        }
    }

    unsafe fn draw_clicker(&self, hdc: HDC, hk: &str) {
        let f = &self.fonts;
        self.label(hdc, "ИНТЕРВАЛ МЕЖДУ КЛИКАМИ", 96);
        let fr = self.field_rect();
        card(hdc, &fr, CARD, INK, self.s(3));
        let unit = rect(fr.right - self.s(64), fr.top, fr.right - self.s(14), fr.bottom);
        text(hdc, "мс", &unit, f.body_b, INK2, DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
        let cur = SHARED.interval_ms.load(Relaxed);
        // справа от поля — сколько это кликов в секунду
        let per = 1000.0 / cur.max(1) as f64;
        let rate = if per >= 10.0 { format!("{}", per.round() as u64) } else { format!("{:.1}", per).replace('.', ",") };
        let gc = SHARED.game_clicks.load(Relaxed);
        let info = if gc && per > 25.0 {
            format!("≈ {rate} кликов в секунду по таймеру. С игровыми кликами — до ~25 в секунду: каждый клик честно нажимается и отпускается.")
        } else {
            format!("≈ {rate} кликов в секунду. Меньше число — быстрее.")
        };
        let ir = rect(fr.right + self.s(14), fr.top, self.cr(), fr.bottom);
        text(hdc, &info, &ir, f.small, INK2, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
        for (i, v) in CHIPS.iter().enumerate() {
            self.option(hdc, CHIP0 + i as u32, &self.chip_rect(i), &v.to_string(), cur == *v, f.body);
        }

        let trig = SHARED.trigger.load(Relaxed);
        let lmb = trig == TRIGGER_LMB;
        self.label(hdc, "КОГДА КЛИКАТЬ", 218);
        for (i, t) in ["Держу ЛКМ", "Вкл / выкл", "Держу клавишу"].iter().enumerate() {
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
            text(hdc, hk, &tr, kf, INK, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            let cap = rect(kr.left, kr.bottom - self.s(15), kr.right, kr.bottom - self.s(2));
            text(hdc, "нажми, чтобы сменить", &cap, f.small, INK3, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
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
        let hr = rect(kr.right + self.s(14), kr.top - self.s(1), self.cr(), kr.bottom + self.s(2));
        text(hdc, &hint, &hr, f.small, INK2, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);

        self.label(hdc, "КНОПКА МЫШИ", 344);
        let b = SHARED.button.load(Relaxed);
        for (i, t) in ["Левая", "Правая", "Средняя"].iter().enumerate() {
            self.option(hdc, BTN0 + i as u32, &self.btn_rect(i), t, b == i as u8, f.body);
        }

        self.label(hdc, "ЧТО ДЕЛАТЬ", 410);
        if lmb {
            // в режиме «Держу ЛКМ» кнопку и так держит пользователь — только клики
            let a0 = self.act_rect(0);
            let r = rect(self.cl(), a0.top, self.cr(), a0.bottom);
            dashed(hdc, &r, LINE);
            text(hdc, "Кликать, пока зажата ЛКМ", &r, f.body, INK2, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        } else {
            let a = SHARED.action.load(Relaxed);
            self.option(hdc, ACT0, &self.act_rect(0), "Кликать", a == 0, f.body);
            self.option(hdc, ACT0 + 1, &self.act_rect(1), "Зажать и держать", a == 1, f.body);
        }
        self.checkbox(
            hdc,
            GAMECLK,
            &self.gameclk_rect(),
            "Игровые клики (для Roblox и др. игр)",
            SHARED.game_clicks.load(Relaxed),
        );
        self.note(
            hdc,
            "Игровые клики — нажатие и отпускание с паузой, как живой палец: игры (Roblox, оружие) их точно видят. \
             Для оружия ставь 30–50 мс: чаще, чем стреляет оружие, игра всё равно не засчитает.",
            504,
            52,
        );
    }

    unsafe fn draw_zoom(&self, hdc: HDC) {
        let f = &self.fonts;
        let s = &self.settings;
        self.checkbox(hdc, ZON, &self.zon_rect(), "Приближать, пока держу правую кнопку", s.zoom_on);

        self.label(hdc, "ВИД", 132);
        self.option(hdc, ZMODE0, &self.zmode_rect(0), "Круг-прицел", s.zoom_mode == 0, f.body);
        self.option(hdc, ZMODE0 + 1, &self.zmode_rect(1), "Весь экран", s.zoom_mode == 1, f.body);

        self.label(hdc, "УВЕЛИЧЕНИЕ", 204);
        for (i, v) in zoom::LEVELS.iter().enumerate() {
            self.option(hdc, ZLVL0 + i as u32, &self.zlvl_rect(i), &level_label(*v), s.zoom_level == i, f.body);
        }

        let circle = s.zoom_mode == zoom::MODE_CIRCLE;
        self.label(hdc, "РАЗМЕР КРУГА", 270);
        if circle {
            for (i, t) in ["Маленький", "Средний", "Большой"].iter().enumerate() {
                self.option(hdc, ZSIZE0 + i as u32, &self.zsize_rect(i), t, s.zoom_size == i, f.body);
            }
            self.checkbox(hdc, ZCROSS, &self.zcross_rect(), "Перекрестие и точка в центре круга", s.crosshair);
        } else {
            let r0 = self.zsize_rect(0);
            let r = rect(self.cl(), r0.top, self.cr(), r0.bottom);
            dashed(hdc, &r, LINE);
            text(hdc, "Приближается весь экран целиком", &r, f.body, INK2, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }

        let lmb = SHARED.trigger.load(Relaxed) == TRIGGER_LMB;
        let when = if lmb { "когда автокликер включён (кнопка ниже)" } else { "когда включён зум" };
        let txt = format!(
            "Работает, {when}: держишь ПКМ — приближается центр экрана, прицел остаётся на месте. \
             «Весь экран» почти не нагружает ПК, круг — тяжелее. Игру ставь в режим «Оконный без рамки»."
        );
        self.note(hdc, &txt, 368, 100);
    }

    unsafe fn draw_where(&self, hdc: HDC) {
        let f = &self.fonts;
        let only = filter::ONLY_TARGET.load(Relaxed);
        self.label(hdc, "ГДЕ РАБОТАЮТ КЛИКИ И ЗУМ", 96);
        self.option(hdc, WHERE0, &self.where_rect(0), "Везде", !only, f.body);
        self.option(hdc, WHERE0 + 1, &self.where_rect(1), "Только в игре", only, f.body);

        let pr = self.prog_rect();
        let t = filter::target();
        card(hdc, &pr, if only { CARD } else { rgb(238, 232, 219) }, if only { INK } else { INK3 }, self.s(2));
        let cap = rect(pr.left + self.s(10), pr.top + self.s(3), pr.right - self.s(6), pr.top + self.s(18));
        text(hdc, "программа:", &cap, f.small, INK3, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
        let nr = rect(pr.left + self.s(10), pr.top + self.s(17), pr.right - self.s(6), pr.bottom - self.s(3));
        let (name, col) = if t.is_empty() {
            ("не выбрана".to_string(), if only { RED } else { INK3 })
        } else {
            (filter::target_label(), if only { INK } else { INK2 })
        };
        text(hdc, &name, &nr, f.body_b, col, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);

        let kr = self.pick_rect();
        if self.picking {
            card(hdc, &kr, CARD_HOVER, RED, self.s(2));
            let inner = rect(kr.left + self.s(3), kr.top + self.s(3), kr.right - self.s(3), kr.bottom - self.s(3));
            dashed(hdc, &inner, RED);
            text(hdc, "Отмена", &kr, f.body_b, RED, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        } else {
            let hov = self.hover == PICK;
            card(hdc, &kr, if hov { rgb(28, 25, 21) } else { SEL }, SEL, self.s(2));
            text(hdc, "Выбрать…", &kr, f.body_b, SEL_TEXT, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
        let hint = if self.picking {
            "Теперь кликни по окну игры — программа запомнится. Этот клик в игру не попадёт."
        } else if only {
            "Клики и зум — только когда активно окно этой программы. В остальных окнах мышь как обычно."
        } else {
            "«Только в игре» — нажми «Выбрать…» и кликни по окну игры. В других окнах ЛКМ и ПКМ будут как обычно."
        };
        let hr = self.row(216, 44);
        text(hdc, hint, &hr, f.small, if self.picking { RED } else { INK2 }, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);

        self.checkbox(
            hdc,
            HIDCUR,
            &self.hidcur_rect(),
            "Не кликать, когда виден курсор мыши",
            filter::HIDDEN_CURSOR_ONLY.load(Relaxed),
        );
        self.note(
            hdc,
            "В шутерах курсор скрыт, пока целишься, и виден в меню и инвентаре — так клики будут только при стрельбе. Работает не во всех играх.",
            292,
            48,
        );

        // кружок-индикатор
        let ir = self.ind_rect();
        self.checkbox(hdc, IND, &ir, "Кружок в правом нижнем углу экрана", self.settings.indicator);
        let tw = text_width(hdc, "Кружок в правом нижнем углу экрана", f.body);
        let cy = (ir.top + ir.bottom) / 2;
        let x0 = ir.left + self.s(28) + tw + self.s(12);
        if x0 + self.s(30) < ir.right {
            disc(hdc, x0 + self.s(5), cy, self.s(5), RED, rgb(120, 30, 20));
            disc(hdc, x0 + self.s(20), cy, self.s(5), GREEN, rgb(25, 80, 40));
        }
        self.note(
            hdc,
            "Кружок жёлтый — включено, но сейчас пауза (не та программа или виден курсор). В окне автокликера клики и зум не работают никогда.",
            386,
            50,
        );
    }

    /// Кнопка-действие (тёмная, как «Выбрать…»).
    unsafe fn action_btn(&self, hdc: HDC, id: u32, r: &RECT, txt: &str, accent: bool) {
        let hov = self.hover == id;
        let bg = match (accent, hov) {
            (true, false) => RED,
            (true, true) => RED_HOVER,
            (false, false) => SEL,
            (false, true) => rgb(28, 25, 21),
        };
        card(hdc, r, bg, bg, self.s(2));
        text(hdc, txt, r, self.fonts.body_b, SEL_TEXT, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
    }

    unsafe fn draw_gfx(&self, hdc: HDC) {
        let f = &self.fonts;
        self.label(hdc, "ЦВЕТА ЭКРАНА · ЛЮБАЯ ИГРА", 96);
        for (i, n) in game::COLOR_NAMES.iter().enumerate() {
            self.option(hdc, GCOL0 + i as u32, &self.gcol_rect(i), n, self.settings.color as usize == i, f.small);
        }
        let (note, nc) = if self.zoom.color_failed {
            ("Windows не дала включить фильтр на этом ПК.", RED)
        } else {
            ("Фильтр Windows поверх всего экрана: видеокарта почти не замечает, FPS не падает.", INK2)
        };
        text(hdc, note, &self.row(148, 18), f.small, nc, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);

        self.label(hdc, "ROBLOX · ТОЛЬКО РАЗРЕШЁННЫЕ НАСТРОЙКИ, БЕЗ БАНА", 176);
        let r = &self.settings.rbx;
        let rows: [(&str, u32, u8, [&str; 4]); 4] = [
            ("Графика", RQ0, r.quality, ["Авто", "Мин", "Сред", "Макс"]),
            ("Текстуры", RT0, r.textures, ["Авто", "Низк", "Сред", "Выс"]),
            ("Сглаж.", RM0, r.msaa, ["Авто", "Выкл", "2×", "4×"]),
            ("Рендер", RREN0, r.renderer, ["Авто", "DirectX 11", "Vulkan", "OpenGL"]),
        ];
        for (row, (name, id0, cur, opts)) in rows.iter().enumerate() {
            let c0 = self.rrow_rect(row as i32, 0);
            let lr = rect(self.cl(), c0.top, c0.left - self.s(4), c0.bottom);
            text(hdc, name, &lr, f.body, INK, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            for (i, o) in opts.iter().enumerate() {
                self.option(hdc, id0 + i as u32, &self.rrow_rect(row as i32, i), o, *cur as usize == i, f.small);
            }
        }
        let checks: [(u32, &str, bool); 6] = [
            (RGRASS, "Без травы", r.no_grass),
            (RSKY, "Серое небо", r.gray_sky),
            (RLOD, "Простые модели (FPS)", r.low_detail),
            (RDPI, "Без масштаба Windows (FPS)", r.no_dpi),
            (RLIGHT, "Заморозить освещение (FPS)", r.pause_light),
            (RFS, "Настоящий полный экран (Alt+Enter)", r.exclusive_fs),
        ];
        for (i, (id, t, on)) in checks.iter().enumerate() {
            self.checkbox(hdc, *id, &self.rchk_rect(i), t, *on);
        }
        self.action_btn(hdc, RPOTATO, &self.rbtn_rect(0), "⚡ Максимум FPS", false);
        self.option(hdc, RRESET, &self.rbtn_rect(1), "Сбросить", false, f.body);
        self.action_btn(hdc, RESTART, &self.rbtn_rect(2), self.restart_label(), true);

        let (st, col) = if !self.restart_msg.is_empty() {
            (self.restart_msg.clone(), if self.restart_msg.starts_with('✓') { GREEN } else { INK2 })
        } else if let Some((ok, t)) = &self.rbx_live {
            (t.clone(), if *ok { GREEN } else { RED })
        } else if self.rbx_status.is_empty() {
            (
                "Применяются после перезапуска Roblox — красная кнопка сделает это сама. FPS выше 60 — в настройках самого Roblox."
                    .to_string(),
                INK2,
            )
        } else {
            (self.rbx_status.clone(), INK2)
        };
        text(hdc, &st, &self.row(450, 36), f.small, col, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
        self.note(
            hdc,
            "Небо Roblox разрешает сделать только серым, а свои текстуры или фото на оружие — уже мод игры \
             (за это бывает бан), поэтому их нет. «Полный экран»: зум и цвета поверх игры могут не показываться.",
            490,
            50,
        );
    }

    unsafe fn draw_boost(&self, hdc: HDC) {
        let f = &self.fonts;
        self.label(hdc, "ROBLOX", 96);
        let rr = self.restart_rect();
        self.action_btn(hdc, RESTART, &rr, self.restart_label(), true);
        let msg = if !self.restart_msg.is_empty() {
            self.restart_msg.clone()
        } else if self.game.is_roblox() {
            "Закроет Roblox и сразу откроет снова — новые настройки графики применятся. \
             Если зашёл в игру с сайта — вернёт в ту же игру."
                .to_string()
        } else {
            "Откроет Roblox с новыми настройками графики.".to_string()
        };
        let mc = if self.restart_msg.starts_with('✓') { GREEN } else { INK2 };
        let mr = rect(rr.right + self.s(14), rr.top - self.s(2), self.cr(), rr.bottom + self.s(4));
        text(hdc, &msg, &mr, f.small, mc, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);

        self.label(hdc, "УСКОРЕНИЕ, ПОКА ИГРАЕШЬ · ЛЮБАЯ ИГРА", 178);
        let s = &self.settings;
        let rows: [(u32, &str, bool, &str); 4] = [
            (
                BPRIO,
                "Высокий приоритет игре",
                s.boost_prio,
                "Windows отдаёт процессор игре в первую очередь — пока окно игры активно. Как в Диспетчере задач.",
            ),
            (
                BBG,
                "Притормозить фоновые программы",
                s.boost_bg,
                "Браузеры, лаунчеры, облака, мессенджеры — низкий приоритет, пока ты в игре. Ничего не закрывается; Discord не трогаем.",
            ),
            (
                BPOWER,
                "Питание «Высокая производительность»",
                s.boost_power,
                "Процессор не сбрасывает частоту, пока запущена игра. Потом схема питания вернётся как была.",
            ),
            (
                BMIN,
                "Сворачивать автокликер, когда запускается игра",
                s.boost_min,
                "Свёрнутое окно вообще не рисуется — ноль нагрузки. Горячая клавиша, клики и зум работают.",
            ),
        ];
        for (i, (id, t, on, n)) in rows.iter().enumerate() {
            let r = self.bchk_rect(i);
            self.checkbox(hdc, *id, &r, t, *on);
            let nr = rect(r.left + self.s(28), r.bottom + self.s(1), r.right, r.bottom + self.s(32));
            text(hdc, n, &nr, f.small, INK2, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
        }

        // что включено прямо сейчас
        let sr = self.row(440, 46);
        card(hdc, &sr, CARD, INK3, self.s(2));
        let (st, col) = if self.game.pid == 0 {
            ("Игра не запущена — ускорение включится само, когда ты в неё зайдёшь.".to_string(), INK2)
        } else {
            let mut parts: Vec<String> = Vec::new();
            if self.boost.game_boosted() {
                parts.push(format!("{} — высокий приоритет", self.game.name));
            } else if s.boost_prio {
                parts.push(format!("{} в фоне — приоритет обычный", self.game.name));
            }
            if !self.boosted.is_empty() {
                let n = self.boosted.len() as u64;
                parts.push(format!("приторможено {} {}", n, plural(n, "программа", "программы", "программ")));
            }
            if self.boost.power_on() {
                parts.push("питание на максимум".into());
            } else if s.boost_power && self.boost.power_failed {
                parts.push("схему питания Windows сменить не дала".into());
            }
            if parts.is_empty() {
                ("Ускорение выключено.".to_string(), INK2)
            } else {
                (format!("✓ {}", parts.join(" · ")), GREEN)
            }
        };
        let tr = rect(sr.left + self.s(12), sr.top + self.s(5), sr.right - self.s(10), sr.bottom - self.s(3));
        text(hdc, &st, &tr, f.body_b, col, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
        self.note(
            hdc,
            "В память игр ничего не пишем — античит это не волнует. Закрыл игру или автокликер — всё вернётся как было.",
            494,
            40,
        );
    }

    unsafe fn draw(&self, hdc: HDC, cw: i32) {
        let f = &self.fonts;
        let on = running();
        let hk = keys::name(SHARED.hotkey.load(Relaxed));
        let trig = SHARED.trigger.load(Relaxed);
        let lmb = trig == TRIGGER_LMB;

        // ----- шапка (картон) -----
        text(hdc, "Автокликер", &self.r(M, 12, 300, 36), f.title, KRAFT_INK, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
        if self.game.name.is_empty() {
            text(
                hdc,
                "кликает за тебя · бумажная версия",
                &self.r(M + 1, 45, 400, 18),
                f.sub,
                rgb(96, 70, 38),
                DT_LEFT | DT_SINGLELINE | DT_VCENTER,
            );
        } else {
            // индикатор запущенной игры
            disc(hdc, self.s(M + 6), self.s(54), self.s(5), GREEN, rgb(25, 80, 40));
            text(
                hdc,
                &format!("запущена игра: {}", self.game.name),
                &self.r(M + 16, 45, 400, 18),
                f.sub,
                KRAFT_INK,
                DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
            );
        }
        let st = self.r(self.lw - M - 78, 20, 78, 30);
        let sc = if on { RED } else { GREEN };
        frame(hdc, &st, sc, self.s(2).max(2));
        let inner = rect(st.left + self.s(4), st.top + self.s(4), st.right - self.s(4), st.bottom - self.s(4));
        frame(hdc, &inner, sc, 1);
        text_ex(hdc, if on { "ВКЛ" } else { "ВЫКЛ" }, &st, f.stamp, sc, DT_CENTER | DT_VCENTER | DT_SINGLELINE, self.s(2));

        self.draw_tabs(hdc);
        match self.tab {
            TAB_CLICKER => self.draw_clicker(hdc, &hk),
            TAB_ZOOM => self.draw_zoom(hdc),
            TAB_GFX => self.draw_gfx(hdc),
            TAB_BOOST => self.draw_boost(hdc),
            _ => self.draw_where(hdc),
        }

        // ----- большая кнопка (внизу боковой панели) -----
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
        text_ex(hdc, big, &sr, f.big, SEL_TEXT, DT_CENTER | DT_VCENTER | DT_SINGLELINE, self.s(3));
        let hint2 = if lmb {
            if self.settings.zoom_on {
                format!("{hk} — вкл/выкл · держи ЛКМ — клики, ПКМ — зум")
            } else {
                format!("или {hk} — в любой программе, даже когда окно свёрнуто")
            }
        } else if trig == TRIGGER_HOLD {
            format!("или держи {hk} — в любой программе")
        } else {
            format!("или {hk} — в любой программе, даже свёрнутой")
        };
        let hr = rect(sr.left, sr.bottom + self.s(8), sr.right, sr.bottom + self.s(50));
        text(hdc, &hint2, &hr, f.small, INK2, DT_CENTER | DT_WORDBREAK | DT_END_ELLIPSIS);

        // ----- подвал -----
        let ly = self.s(self.lh - 42);
        hline_dotted(hdc, self.s(M), cw - self.s(M), ly, INK3, self.s(4).max(3));
        let fy = self.s(self.lh - 36);
        let fh = self.s(26);
        disc(hdc, self.s(M) + self.s(6), fy + fh / 2, self.s(6), if on { RED } else { GREEN }, INK2);
        let only = filter::ONLY_TARGET.load(Relaxed) && !filter::target().is_empty();
        let status = if on && !clicking() {
            match filter::check() {
                filter::Why::Other(n) if !n.is_empty() => format!("Пауза · сейчас {n}, а не игра"),
                filter::Why::Other(_) => "Пауза · игра не выбрана".to_string(),
                filter::Why::Cursor => "Пауза · виден курсор (меню)".to_string(),
                _ if only => format!("Включено · работает в {}", filter::target_label()),
                _ if lmb => "Включено · зажми ЛКМ".to_string(),
                _ => "Включено · пауза".to_string(),
            }
        } else if on {
            if !lmb && SHARED.action.load(Relaxed) == 1 {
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
        let sr2 = rect(self.s(M) + self.s(20), fy, cw - self.s(M) - self.s(80), fy + fh);
        text(hdc, &status, &sr2, f.body_b, INK, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        let vr = rect(cw - self.s(M) - self.s(80), fy, cw - self.s(M), fy + fh);
        text(hdc, &format!("v{VERSION}"), &vr, f.small, INK3, DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
    }
}

// ---------------- оконная процедура ----------------

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_GETMINMAXINFO {
        // окно можно растягивать, но не меньше, чем влезает всё содержимое
        let dpi = GetDpiForWindow(hwnd).max(96);
        let sc = dpi as f32 / 96.0;
        let mut r = rect(0, 0, (MIN_W as f32 * sc).round() as i32, (MIN_H as f32 * sc).round() as i32);
        AdjustWindowRectExForDpi(&mut r, WIN_STYLE, 0, 0, dpi);
        let mmi = &mut *(lp as *mut MINMAXINFO);
        mmi.ptMinTrackSize = POINT { x: r.right - r.left, y: r.bottom - r.top };
        return 0;
    }
    let Some(a) = app() else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    match msg {
        WM_ERASEBKGND => 1,
        WM_SIZE => {
            if wp as u32 != SIZE_MINIMIZED {
                a.update_size();
            }
            0
        }
        WM_APP_RESTARTED => {
            a.restarting = false;
            a.restart_msg = RESTART_MSG.lock().map(|m| m.clone()).unwrap_or_default();
            a.msg_until = a.ticks + 200;
            a.detect_game();
            a.invalidate();
            0
        }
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
            if a.picking && id != PICK {
                a.picking = false;
                SHARED.picking.store(false, Relaxed);
                a.invalidate();
            }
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
                TIMER_ZOOM => {
                    a.apply_zoom(false);
                    let lvl = a.zoom_level();
                    a.zoom.tick(lvl);
                }
                TIMER_UI => {
                    a.ticks = a.ticks.wrapping_add(1);
                    // «Точно? Нажми ещё раз» истекло / сообщение о перезапуске устарело
                    if a.restart_armed != 0 && a.ticks == a.restart_armed {
                        a.restart_armed = 0;
                        a.invalidate();
                    }
                    if !a.restart_msg.is_empty() && !a.restarting && a.ticks == a.msg_until {
                        a.restart_msg.clear();
                        a.invalidate();
                    }
                    // окно за игрой перерисовываем редко — чтобы не отнимать у игры ни капли
                    if running() && (GetForegroundWindow() == hwnd || a.ticks % 10 == 0) {
                        a.invalidate();
                    }
                    if running() || a.ticks % 10 == 0 {
                        a.refresh_indicator();
                    }
                    a.apply_color();
                    // ПКМ зажата, а зум ещё не показан (например, окно игры активировалось этим же нажатием)
                    if SHARED.phys_rmb.load(Relaxed) && !a.zoom.active {
                        a.apply_zoom(false);
                    }
                    if a.ticks % 20 == 1 {
                        a.detect_game();
                    }
                    // Roblox при обновлении ставится в новую папку — дописываем флаги и туда
                    if a.ticks % 100 == 50 && a.settings.rbx != game::Rbx::default() {
                        a.write_rbx(false);
                    }
                }
                _ => {}
            }
            0
        }
        WM_APP_STATE => {
            a.refresh_indicator();
            a.apply_zoom(false);
            a.invalidate();
            0
        }
        WM_APP_RMB => {
            a.apply_zoom(false);
            0
        }
        WM_APP_PICKED => {
            a.on_picked();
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
            a.boost.restore_all();
            a.zoom.hide();
            a.zoom.set_color(None);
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

        let style = WIN_STYLE;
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
        let mut wr = rect(0, 0, (W0 as f32 * scale).round() as i32, (H0 as f32 * scale).round() as i32);
        AdjustWindowRectExForDpi(&mut wr, style, 0, 0, dpi);
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(mon, &mut mi);
        let wa = mi.rcWork;
        // на маленьком экране — не больше рабочей области
        let ww = (wr.right - wr.left).min(wa.right - wa.left);
        let wh = (wr.bottom - wr.top).min(wa.bottom - wa.top);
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
            lw: W0,
            lh: H0,
            hover: 0,
            tracking: false,
            capturing: false,
            picking: false,
            cap_prev: [false; 256],
            tab: TAB_CLICKER,
            settings,
            indicator: indicator::Indicator::new(hinst),
            zoom: zoom::Zoom::new(hinst),
            game: game::Running::default(),
            rbx_status: String::new(),
            rbx_live: None,
            boost: boost::Boost::default(),
            boosted: Vec::new(),
            restarting: false,
            restart_armed: 0,
            restart_msg: String::new(),
            msg_until: 0,
            ticks: 0,
            hand,
            arrow,
        });
        APP.store(Box::into_raw(boxed), Relaxed);
        let a = app().unwrap();
        a.update_size();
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
