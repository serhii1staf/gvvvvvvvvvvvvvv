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
mod net;
mod rbxinfo;
mod ai;
mod rbxset;
mod ask;
mod rbxtex;
mod security;
mod settings;
mod sysinfo;
mod weapons;
mod xhair;
mod zoom;

use std::cell::{Cell, RefCell};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicPtr, AtomicU32, Ordering::Relaxed};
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

use clicker::{SHARED, TRIGGER_HOLD, TRIGGER_LMB, WM_APP_PICKED, WM_APP_RMB, WM_APP_STATE, WM_APP_WEAPONS};
use gfx::*;

pub const MAX_INTERVAL: u32 = 600_000;
const VERSION: &str = env!("CARGO_PKG_VERSION");
const CLASS: &str = "AutoClickerPaperWindow";

// логические размеры окна (при 100% масштабе). Окно можно растягивать и разворачивать.
const W0: i32 = 980;
const H0: i32 = 690;
const MIN_W: i32 = 900;
const MIN_H: i32 = 680;
const M: i32 = 22;
const HEADER: i32 = 74;
/// ширина боковой панели с вкладками (развёрнутая / свёрнутая)
const SB: i32 = 244;
const SB_C: i32 = 72;
/// максимальная ширина содержимого (на широком экране не растягиваем бесконечно)
const CMAX: i32 = 760;
const TAB_Y: i32 = 84;
const TAB_H: i32 = 30;
const TAB_GAP: i32 = 2;
const WIN_STYLE: WINDOW_STYLE = WS_OVERLAPPEDWINDOW;

const ID_EDIT: usize = 100;
const ID_AI_EDIT: usize = 101;
const ID_AI_KEY: usize = 102;
const TIMER_UI: usize = 1;
const TIMER_CAPTURE: usize = 2;
const TIMER_ZOOM: usize = 3;
const WM_APP_RESTARTED: u32 = 0x8000 + 20;
const WM_APP_TEX: u32 = 0x8000 + 23;
const WM_APP_SCAN: u32 = 0x8000 + 26;

// кликабельные элементы
const TAB0: u32 = 1; // 1..=TAB_NAMES.len() (вкладки; Roblox открывается карточкой слева)
const CHIP0: u32 = 20; // 20..=25
const KEYBOX: u32 = 30;
const TRIG0: u32 = 40; // 40..=42
const BTN0: u32 = 50; // 50..=52
const ACT0: u32 = 60; // 60..=61
const INDTOP: u32 = 245; // кружок-индикатор в шапке (рядом с темой)
const SIDETAB: u32 = 246; // свернуть / развернуть боковую панель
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
const TURBO: u32 = 146;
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
const BGPU: u32 = 234;
const BDVR: u32 = 235;
const BWHITE: u32 = 236;
const BFPS: u32 = 237;
const BGM: u32 = 238;
const UNDO: u32 = 239;
const THEME: u32 = 240;
const RBXPROF: u32 = 241;
const RBXGAME: u32 = 242;
const XSTYLE0: u32 = 250; // 250..=254
const XCOLOR0: u32 = 260; // 260..=265
const XSIZE0: u32 = 270; // 270..=272
const XPICK: u32 = 275;
const XCUR: u32 = 276;
const SMART_APPLY: u32 = 280;
const SMART_LIVE: u32 = 281;
const RBXOPENP: u32 = 282;
const RBXOPENG: u32 = 283;
const AI_SEND: u32 = 284;
const AI_Q0: u32 = 285; // 285..=287
const AI_CLEAR: u32 = 288;
const AI_AUTO: u32 = 291;
const AI_SETTINGS: u32 = 292;
const AI_PROV0: u32 = 293; // 293..=297
const AI_PASTE: u32 = 298;
const AI_GETKEY: u32 = 299;
const AI_TEST: u32 = 300;
const AI_MPREV: u32 = 301;
const AI_MNEXT: u32 = 302;
const AI_MREFRESH: u32 = 303;
const AI_LONG: u32 = 304;
const AI_BACK: u32 = 305;
const RBXREPORT: u32 = 306;
const TEXMAT0: u32 = 310; // 310..=317 — что меняем (пластик, шипы, небо…)
const TEXPAT0: u32 = 320; // 320..=327 — узор (0 — родная, 7 — своя картинка)
const TEXBACK: u32 = 330;
const TEXOPEN: u32 = 331;
const TEXFIX: u32 = 332;
const SND0: u32 = 340; // 340..=357 — звук (ряд*3 + 0 родной / 1 без звука / 2 свой файл)
// вкладка «Оружие»
const WG_EN: u32 = 400;
const WG_GAME: u32 = 401;
const WG_MINUS: u32 = 402;
const WG_PLUS: u32 = 403;
const WG_SLOT0: u32 = 410; // 410..=418 — клик по ячейке переключает оружие
// вкладка «Безопасность»
const SEC_VIEW0: u32 = 420;
const SEC_VIEW1: u32 = 421;
const SEC_SCAN: u32 = 422;
const SEC_DELALL: u32 = 423;
const SEC_RESTORE: u32 = 424;
const SEC_PURGE: u32 = 425;
const SEC_DEL0: u32 = 430; // 430..=437 — «Удалить» у строки угрозы
const SEC_UP: u32 = 438;
const SEC_DOWN: u32 = 439;
const SEC_REFRESH: u32 = 440;
const SEC_UNINSTALL: u32 = 441;
const SEC_APP0: u32 = 450; // 450..=458 — строки списка программ

const TAB_CLICKER: u8 = 0;
const TAB_ZOOM: u8 = 1;
const TAB_WHERE: u8 = 2;
const TAB_GFX: u8 = 3;
const TAB_BOOST: u8 = 4;
const TAB_XHAIR: u8 = 5;
const TAB_SMART: u8 = 6;
const TAB_AI: u8 = 7;
const TAB_WEAPONS: u8 = 8;
const TAB_SEC: u8 = 9;
/// страница профиля, игры и сервера Roblox (открывается из карточки слева)
const TAB_RBX: u8 = 10;
const TAB_NAMES: [(&str, &str); 10] = [
    ("Кликер", "интервал, кнопка, режим"),
    ("Зум", "приближение на ПКМ"),
    ("Где", "только в игре"),
    ("Графика", "цвета экрана, Roblox"),
    ("FPS", "ускорение, рестарт Roblox"),
    ("Прицел", "свой прицел, картинка"),
    ("Умный подбор", "анализ ПК, авто-FPS"),
    ("ИИ-помощник", "настоящий ИИ, советы"),
    ("Оружие", "колесо мыши, клавиши 1–9"),
    ("Безопасность", "вирусы, майнеры, программы"),
];
const AI_QUESTIONS: [(&str, &str); 3] = [
    ("Проанализируй мой ПК", "Проанализируй мой компьютер и текущую нагрузку. Что мешает FPS и что включить?"),
    ("Как поднять FPS?", "Как мне поднять FPS в Roblox прямо сейчас? Включи, что нужно."),
    ("Нарисуй прицел", "Нарисуй мне красивый яркий прицел-картинку (на прозрачном или тёмном фоне) и поставь его."),
];

/// Результат перезапуска Roblox из фонового потока.
static RESTART_MSG: Mutex<String> = Mutex::new(String::new());
/// Результат фонового сканирования безопасности (забирает окно по WM_APP_SCAN).
static SCAN_RES: Mutex<Vec<security::Threat>> = Mutex::new(Vec::new());
/// результат замены текстуры из фонового потока: (материал, источник, итог)
static TEX_DONE: Mutex<Option<(String, String, Result<usize, String>)>> = Mutex::new(None);
/// что нашлось в установленном Roblox: (картинки, звуки, как выглядят родные текстуры)
type TexScan = (Vec<&'static str>, Vec<&'static str>, Vec<(&'static str, Img)>);
static TEX_SCAN: Mutex<Option<TexScan>> = Mutex::new(None);
/// графика в настройках самого Roblox (0 — авто/не знаю)
static TEX_Q: AtomicU32 = AtomicU32::new(0);

const CHIPS: [u32; 6] = [1, 10, 50, 100, 500, 1000];
const BMEM: u32 = 243; // «Держать память чистой» — с предварительным согласием
const BOOST_IDS: [u32; 10] = [BPRIO, BBG, BPOWER, BGPU, BDVR, BFPS, BGM, BWHITE, BMIN, BMEM];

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
    /// профиль Roblox и текущая игра (из логов + roblox.com)
    rbx: rbxinfo::Info,
    /// аватарка и иконка игры, уже под размер экрана
    avatar_px: Option<Img>,
    icon_px: Option<Img>,
    /// свечения, собранные во время рисования: (прямоугольник, радиус, цвет, сила)
    glows: RefCell<Vec<(RECT, i32, u32, f32)>>,
    /// свой прицел поверх игры
    xhair: xhair::Crosshair,
    xh_img: Option<Img>,
    /// Roblox на мощной видеокарте: для скольких exe настроено
    gpu_n: usize,
    /// окно Roblox (для починки белого экрана) и было ли оно свёрнуто
    game_hwnd: HWND,
    game_iconic: bool,
    kick_at: u32,
    /// «Умный подбор»: характеристики ПК, нагрузка, что сделано
    spec: sysinfo::Spec,
    meter: sysinfo::Meter,
    smart_boost: bool,
    smart_msg: String,
    /// большая аватарка и картинка игры для страницы Roblox
    avatar_full_px: Option<Img>,
    thumb_px: Option<Img>,
    faces_px: Vec<Img>,
    /// ИИ: поле ввода, прокрутка чата (от низа) и её предел
    ai_edit: HWND,
    ai_scroll: i32,
    ai_max: Cell<i32>,
    /// 0 — чат, 1 — «Ключ и модель»
    ai_view: u8,
    ai_key_edit: HWND,
    /// сообщения вкладок «FPS» и «Прицел»
    boost_msg: String,
    xh_msg: String,
    /// текстуры материалов: выбранный материал, сообщение, идёт ли запись
    tex_target: &'static str,
    tex_msg: String,
    snd_msg: String,
    tex_busy: bool,
    /// вкладка «Графика»: 0 — главная, 1 — страница «Текстуры и звуки»
    gfx_view: u8,
    /// что есть в установленном Roblox (None — ещё ищу)
    tex_scan: Option<TexScan>,
    /// готовые картинки-плитки для предпросмотра: (ключ, размер в px, картинка)
    tiles: RefCell<Vec<(String, i32, Img)>>,
    /// боковая панель свёрнута в иконки
    side_compact: bool,
    /// круговой HUD оружия (оверлей слева внизу)
    hud: weapons::Hud,
    /// вкладка «Безопасность»: 0 — проверка, 1 — программы
    sec_view: u8,
    sec_threats: Vec<security::Threat>,
    sec_scanning: bool,
    sec_msg: String,
    sec_apps: Vec<security::InstalledApp>,
    sec_apps_loaded: bool,
    sec_apps_scroll: usize,
    sec_apps_sel: usize,
    sec_quarantine_n: usize,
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

/// 40 123 456 → «40,1 млн», 321 421 → «321 тыс.»
fn compact(n: u64) -> String {
    let f = |v: f64, u: &str| {
        let t = if v >= 100.0 { format!("{:.0}", v) } else { format!("{:.1}", v).replace('.', ",") };
        format!("{} {u}", t.trim_end_matches(",0"))
    };
    if n >= 1_000_000_000 {
        f(n as f64 / 1e9, "млрд")
    } else if n >= 1_000_000 {
        f(n as f64 / 1e6, "млн")
    } else if n >= 10_000 {
        f(n as f64 / 1e3, "тыс.")
    } else {
        group(n)
    }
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
    /// ширина боковой панели
    fn sb(&self) -> i32 {
        if self.side_compact { SB_C } else { SB }
    }
    /// левый край содержимого вкладки
    fn cx(&self) -> i32 {
        self.sb() + 22
    }
    /// ширина содержимого вкладки (логическая)
    fn cw(&self) -> i32 {
        (self.lw - M - self.cx()).min(CMAX)
    }
    /// левый/правый край содержимого в пикселях
    fn cl(&self) -> i32 {
        self.s(self.cx())
    }
    fn cr(&self) -> i32 {
        self.s(self.cx() + self.cw())
    }
    fn cols(&self, n: i32, i: usize, y: i32, h: i32) -> RECT {
        let gap = 6;
        let w = (self.cw() - gap * (n - 1)) / n;
        self.r(self.cx() + i as i32 * (w + gap), y, w, h)
    }
    fn row(&self, y: i32, h: i32) -> RECT {
        self.r(self.cx(), y, self.cw(), h)
    }

    // ---------- раскладка ----------
    // боковая панель
    fn tab_rect(&self, i: usize) -> RECT {
        let y = TAB_Y + i as i32 * (TAB_H + TAB_GAP);
        if self.side_compact {
            let side = 26;
            let cx = self.sb() / 2;
            let cy = y + TAB_H / 2;
            self.r(cx - side / 2, cy - side / 2, side, side)
        } else {
            let w = self.sb() - M - 14;
            self.r(M, y, w, TAB_H)
        }
    }
    /// Карточка Roblox с аватаркой показывается, когда Roblox запущен и мы знаем профиль / игру.
    fn rbx_card(&self) -> bool {
        self.game.is_roblox() && (self.rbx.user_id != 0 || (self.rbx.in_game && !self.rbx.game_name.is_empty()))
    }
    fn side_game_rect(&self) -> RECT {
        if self.side_compact {
            let side = 42;
            let x = (self.sb() - side) / 2;
            self.r(x, TAB_Y + TAB_NAMES.len() as i32 * (TAB_H + TAB_GAP) + 8, side, side)
        } else {
            let h = if self.rbx_card() { 80 } else { 40 };
            self.r(M, TAB_Y + TAB_NAMES.len() as i32 * (TAB_H + TAB_GAP) + 4, self.sb() - M - 14, h)
        }
    }
    fn rbx_prof_rect(&self) -> RECT {
        let g = self.side_game_rect();
        rect(g.left, g.top, g.right, g.top + self.s(50))
    }
    fn rbx_game_rect(&self) -> RECT {
        let g = self.side_game_rect();
        rect(g.left, g.top + self.s(51), g.right, g.bottom)
    }
    fn theme_rect(&self) -> RECT {
        self.r(self.lw - M - 30 - 8 - 112, 20, 112, 30)
    }
    fn start_rect(&self) -> RECT {
        if self.side_compact {
            let x = (self.sb() - 46) / 2;
            self.r(x, self.lh - 122, 46, 46)
        } else {
            self.r(M, self.lh - 122, self.sb() - M - 14, 46)
        }
    }
    // вкладка «Кликер»
    fn field_rect(&self) -> RECT {
        self.r(self.cx(), 116, self.cw() / 2 - 3, 50)
    }
    fn chip_rect(&self, i: usize) -> RECT {
        self.cols(6, i, 176, 28)
    }
    fn trig_rect(&self, i: usize) -> RECT {
        self.cols(3, i, 238, 38)
    }
    fn key_rect(&self) -> RECT {
        self.r(self.cx(), 286, 160, 44)
    }
    fn btn_rect(&self, i: usize) -> RECT {
        self.cols(3, i, 364, 34)
    }
    fn act_rect(&self, i: usize) -> RECT {
        self.cols(2, i, 430, 34)
    }
    fn gameclk_rect(&self) -> RECT {
        self.r(self.cx(), 474, self.cw() / 2 - 3, 24)
    }
    fn turbo_rect(&self) -> RECT {
        self.r(self.cx() + self.cw() / 2 + 3, 474, self.cw() / 2 - 3, 24)
    }
    // вкладка «Графика»
    fn gcol_rect(&self, i: usize) -> RECT {
        self.cols(8, i, 114, 30)
    }
    fn rrow_rect(&self, row: i32, i: usize) -> RECT {
        let x0 = self.cx() + 86;
        let w = (self.cx() + self.cw() - x0 - 18) / 4;
        self.r(x0 + i as i32 * (w + 6), 198 + row * 31, w, 26)
    }
    fn rchk_rect(&self, i: usize) -> RECT {
        let half = self.cw() / 2;
        let (col, row) = ((i % 2) as i32, (i / 2) as i32);
        self.r(self.cx() + col * (half + 6), 326 + row * 26, half - 6, 22)
    }
    fn rbtn_rect(&self, i: usize) -> RECT {
        match i {
            0 => self.r(self.cx(), 410, 210, 32),
            1 => self.r(self.cx() + 218, 410, 110, 32),
            _ => self.r(self.cx() + self.cw() - 230, 410, 230, 32),
        }
    }
    fn texopen_rect(&self) -> RECT {
        self.r(self.cx(), 516, 270, 46)
    }
    // страница «Текстуры и звуки»
    fn texback_rect(&self) -> RECT {
        self.r(self.cx() + self.cw() - 170, 90, 170, 28)
    }
    fn texrep_rect(&self) -> RECT {
        self.r(self.cx() + self.cw() - 170 - 196, 90, 186, 28)
    }
    fn texfix_rect(&self) -> RECT {
        self.r(self.cx() + self.cw() - 250, 158, 250, 24)
    }
    fn texmat_rect(&self, i: usize) -> RECT {
        self.cols(8, i, 126, 30)
    }
    fn texpat_rect(&self, i: usize) -> RECT {
        self.cols(8, i, 184, 104)
    }
    /// квадрат картинки внутри плитки
    fn tile_img_rect(&self, i: usize) -> RECT {
        let r = self.texpat_rect(i);
        let side = (r.right - r.left - self.s(12)).min(self.s(72));
        let x = (r.left + r.right - side) / 2;
        rect(x, r.top + self.s(6), x + side, r.top + self.s(6) + side)
    }
    fn snd_name_rect(&self, row: usize) -> RECT {
        let half = (self.cw() - 14) / 2;
        let col = (row / 3) as i32;
        self.r(self.cx() + col * (half + 14), 364 + (row % 3) as i32 * 34, 104, 28)
    }
    fn snd_rect(&self, row: usize, opt: usize) -> RECT {
        let half = (self.cw() - 14) / 2;
        let col = (row / 3) as i32;
        let x0 = self.cx() + col * (half + 14) + 106;
        let w = (half - 106 - 12) / 3;
        self.r(x0 + opt as i32 * (w + 6), 364 + (row % 3) as i32 * 34, w, 28)
    }
    // вкладка «FPS»
    fn restart_rect(&self) -> RECT {
        self.r(self.cx(), 116, 250, 46)
    }
    fn bchk_rect(&self, i: usize) -> RECT {
        self.row(194 + i as i32 * 35, 18)
    }
    fn undo_rect(&self) -> RECT {
        self.r(self.cx() + self.cw() - 220, 116, 220, 46)
    }
    // вкладка «ИИ-помощник»
    fn ai_chat_rect(&self) -> RECT {
        self.row(114, 360)
    }
    fn ai_q_rect(&self, i: usize) -> RECT {
        self.cols(4, i, 482, 30)
    }
    fn ai_input_rect(&self) -> RECT {
        self.r(self.cx(), 522, self.cw() - 150, 40)
    }
    fn ai_send_rect(&self) -> RECT {
        self.r(self.cx() + self.cw() - 142, 522, 142, 40)
    }
    fn ai_settings_rect(&self) -> RECT {
        self.r(self.cx() + self.cw() - 250, 572, 250, 36)
    }
    fn ai_auto_rect(&self) -> RECT {
        if self.ai_view == 1 {
            self.row(476, 22)
        } else {
            self.row(614, 22)
        }
    }
    // «Ключ и модель»
    fn ai_prov_rect(&self, i: usize) -> RECT {
        self.cols(5, i, 114, 48)
    }
    fn ai_keybox_rect(&self) -> RECT {
        self.r(self.cx(), 232, self.cw() - 400, 40)
    }
    fn ai_paste_rect(&self) -> RECT {
        self.r(self.cx() + self.cw() - 392, 232, 120, 40)
    }
    fn ai_getkey_rect(&self) -> RECT {
        self.r(self.cx() + self.cw() - 264, 232, 264, 40)
    }
    fn ai_test_rect(&self) -> RECT {
        self.r(self.cx(), 282, 200, 38)
    }
    fn ai_mprev_rect(&self) -> RECT {
        self.r(self.cx(), 352, 44, 40)
    }
    fn ai_mbox_rect(&self) -> RECT {
        self.r(self.cx() + 50, 352, self.cw() - 50 - 230, 40)
    }
    fn ai_mnext_rect(&self) -> RECT {
        self.r(self.cx() + self.cw() - 224, 352, 44, 40)
    }
    fn ai_mrefresh_rect(&self) -> RECT {
        self.r(self.cx() + self.cw() - 174, 352, 174, 40)
    }
    fn ai_long_rect(&self) -> RECT {
        self.row(448, 22)
    }
    fn ai_back_rect(&self) -> RECT {
        self.r(self.cx(), 524, 250, 46)
    }
    // вкладка «Прицел»
    fn xstyle_rect(&self, i: usize) -> RECT {
        self.cols(5, i, 116, 38)
    }
    fn xcolor_rect(&self, i: usize) -> RECT {
        self.cols(6, i, 192, 30)
    }
    fn xsize_rect(&self, i: usize) -> RECT {
        self.cols(3, i, 260, 32)
    }
    fn ximg_rect(&self) -> RECT {
        self.r(self.cx(), 314, self.cw() - 198, 44)
    }
    fn xpick_rect(&self) -> RECT {
        self.r(self.cx() + self.cw() - 190, 314, 190, 44)
    }
    fn xprev_rect(&self) -> RECT {
        self.r(self.cx(), 384, 210, 130)
    }
    fn xcur_rect(&self) -> RECT {
        self.r(self.cx() + 226, 384, self.cw() - 226, 38)
    }
    // вкладка «Умный подбор»
    fn smart_live_rect(&self) -> RECT {
        self.row(354, 22)
    }
    fn smart_apply_rect(&self) -> RECT {
        self.r(self.cx(), 410, 300, 46)
    }
    // страница Roblox
    fn rbx_prof_card(&self) -> RECT {
        self.row(114, 146)
    }
    fn rbx_game_card(&self) -> RECT {
        self.row(290, 190)
    }
    fn rbx_server_card(&self) -> RECT {
        self.row(508, 122)
    }
    fn rbx_openp_rect(&self) -> RECT {
        let c = self.rbx_prof_card();
        rect(c.right - self.s(250), c.bottom - self.s(40), c.right - self.s(10), c.bottom - self.s(8))
    }
    fn rbx_report_rect(&self) -> RECT {
        let c = self.rbx_game_card();
        if self.rbx.in_game {
            // в игре — маленькая кнопка в строке заголовка над карточкой, справа
            return rect(c.right - self.s(190), c.top - self.s(25), c.right, c.top - self.s(3));
        }
        let m = (c.left + c.right) / 2;
        rect(m - self.s(190), c.bottom - self.s(58), m + self.s(190), c.bottom - self.s(16))
    }
    fn rbx_openg_rect(&self) -> RECT {
        let c = self.rbx_game_card();
        rect(c.right - self.s(250), c.bottom - self.s(40), c.right - self.s(10), c.bottom - self.s(8))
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
        self.r(self.cx(), 166, self.cw() - 118, 44)
    }
    fn pick_rect(&self) -> RECT {
        self.r(self.cx() + self.cw() - 110, 166, 110, 44)
    }
    fn hidcur_rect(&self) -> RECT {
        self.row(268, 22)
    }
    fn ind_top_rect(&self) -> RECT {
        self.r(self.lw - M - 30, 17, 30, 30)
    }
    fn side_collapse_rect(&self) -> RECT {
        let side = 34;
        self.r(self.sb() - side / 2, self.lh - 160, side, side) // круг на границе панели, как в референсе
    }
    // вкладка «Оружие»
    fn wg_en_rect(&self) -> RECT {
        self.row(112, 24)
    }
    fn wg_game_rect(&self) -> RECT {
        self.row(140, 24)
    }
    fn wg_minus_rect(&self) -> RECT {
        self.r(self.cx(), 208, 44, 44)
    }
    fn wg_count_rect(&self) -> RECT {
        self.r(self.cx() + 56, 210, 44, 40)
    }
    fn wg_plus_rect(&self) -> RECT {
        self.r(self.cx() + 112, 208, 44, 44)
    }
    fn wg_cell_rect(&self, i: usize) -> RECT {
        let (row, col) = (i / 5, i % 5);
        let gap = 10;
        let w = (self.cw() - gap * 4) / 5;
        self.r(self.cx() + col as i32 * (w + gap), 296 + row as i32 * (92 + 10), w, 92)
    }
    // вкладка «Безопасность»
    fn sec_view_rect(&self, i: usize) -> RECT {
        self.cols(2, i, 104, 30)
    }
    fn sec_scan_rect(&self) -> RECT {
        self.r(self.cx(), 152, 214, 44)
    }
    fn sec_delall_rect(&self) -> RECT {
        self.r(self.cx() + 224, 152, 236, 44)
    }
    fn sec_restore_rect(&self) -> RECT {
        self.r(self.cx(), 226, 190, 30)
    }
    fn sec_purge_rect(&self) -> RECT {
        self.r(self.cx() + 202, 226, 190, 30)
    }
    fn sec_threat_rect(&self, i: usize) -> RECT {
        self.row(296 + i as i32 * 47, 43)
    }
    fn sec_row_del_rect(&self, i: usize) -> RECT {
        self.r(self.cr() - 100, 296 + i as i32 * 47 + 8, 92, 27)
    }
    fn sec_up_rect(&self) -> RECT {
        self.r(self.cr() - 66, 152, 28, 26)
    }
    fn sec_down_rect(&self) -> RECT {
        self.r(self.cr() - 32, 152, 28, 26)
    }
    fn sec_app_rect(&self, i: usize) -> RECT {
        self.row(182 + i as i32 * 42, 38)
    }
    fn sec_uninstall_rect(&self) -> RECT {
        self.r(self.cx(), 600, 250, 40)
    }
    fn sec_refresh_rect(&self) -> RECT {
        self.r(self.cx() + 262, 600, 160, 40)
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
                if SHARED.game_clicks.load(Relaxed) {
                    v.push((TURBO, self.turbo_rect()));
                }
            }
            TAB_SMART => {
                v.push((SMART_LIVE, self.smart_live_rect()));
                v.push((SMART_APPLY, self.smart_apply_rect()));
            }
            TAB_RBX => {
                if self.rbx.user_id != 0 {
                    v.push((RBXOPENP, self.rbx_openp_rect()));
                }
                if self.rbx.in_game && self.rbx.place_id != 0 {
                    v.push((RBXOPENG, self.rbx_openg_rect()));
                }
                v.push((RBXREPORT, self.rbx_report_rect()));
            }
            TAB_XHAIR => {
                for i in 0..xhair::STYLE_NAMES.len() {
                    v.push((XSTYLE0 + i as u32, self.xstyle_rect(i)));
                }
                if self.settings.xh.style != xhair::STYLE_IMAGE {
                    for i in 0..xhair::COLOR_NAMES.len() {
                        v.push((XCOLOR0 + i as u32, self.xcolor_rect(i)));
                    }
                }
                for i in 0..3 {
                    v.push((XSIZE0 + i as u32, self.xsize_rect(i)));
                }
                v.push((XPICK, self.xpick_rect()));
                v.push((XCUR, self.xcur_rect()));
            }
            TAB_GFX if self.gfx_view == 1 => {
                v.push((TEXBACK, self.texback_rect()));
                v.push((RBXREPORT, self.texrep_rect()));
                if self.tex_warn().is_some() {
                    v.push((TEXFIX, self.texfix_rect()));
                }
                if let Some((imgs, snds, _)) = &self.tex_scan {
                    for i in 0..imgs.len().min(8) {
                        v.push((TEXMAT0 + i as u32, self.texmat_rect(i)));
                    }
                    if !imgs.is_empty() {
                        for i in 0..8 {
                            v.push((TEXPAT0 + i as u32, self.texpat_rect(i)));
                        }
                    }
                    for row in 0..snds.len().min(6) {
                        for opt in 0..3 {
                            v.push((SND0 + (row * 3 + opt) as u32, self.snd_rect(row, opt)));
                        }
                    }
                }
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
                v.push((TEXOPEN, self.texopen_rect()));
            }
            TAB_AI if self.ai_view == 1 => {
                for i in 0..ai::PROVIDERS.len() {
                    v.push((AI_PROV0 + i as u32, self.ai_prov_rect(i)));
                }
                if self.settings.ai_provider != 0 {
                    v.push((AI_PASTE, self.ai_paste_rect()));
                    v.push((AI_GETKEY, self.ai_getkey_rect()));
                    v.push((AI_MPREV, self.ai_mprev_rect()));
                    v.push((AI_MNEXT, self.ai_mnext_rect()));
                    v.push((AI_MREFRESH, self.ai_mrefresh_rect()));
                }
                v.push((AI_TEST, self.ai_test_rect()));
                v.push((AI_LONG, self.ai_long_rect()));
                v.push((AI_AUTO, self.ai_auto_rect()));
                v.push((AI_BACK, self.ai_back_rect()));
            }
            TAB_AI => {
                for i in 0..AI_QUESTIONS.len() {
                    v.push((AI_Q0 + i as u32, self.ai_q_rect(i)));
                }
                v.push((AI_CLEAR, self.ai_q_rect(3)));
                v.push((AI_SEND, self.ai_send_rect()));
                v.push((AI_SETTINGS, self.ai_settings_rect()));
                v.push((AI_AUTO, self.ai_auto_rect()));
            }
            TAB_BOOST => {
                v.push((UNDO, self.undo_rect()));
                v.push((RESTART, self.restart_rect()));
                for (i, id) in BOOST_IDS.iter().enumerate() {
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
            TAB_WEAPONS => {
                v.push((WG_EN, self.wg_en_rect()));
                v.push((WG_GAME, self.wg_game_rect()));
                v.push((WG_MINUS, self.wg_minus_rect()));
                v.push((WG_PLUS, self.wg_plus_rect()));
                let slots = self.settings.wheel_slots.clamp(weapons::SLOT_MIN, weapons::SLOT_MAX) as usize;
                for i in 0..slots {
                    v.push((WG_SLOT0 + i as u32, self.wg_cell_rect(i)));
                }
            }
            TAB_SEC => {
                for i in 0..2 {
                    v.push((SEC_VIEW0 + i as u32, self.sec_view_rect(i)));
                }
                if self.sec_view == 0 {
                    v.push((SEC_SCAN, self.sec_scan_rect()));
                    if !self.sec_threats.is_empty() {
                        v.push((SEC_DELALL, self.sec_delall_rect()));
                    }
                    v.push((SEC_RESTORE, self.sec_restore_rect()));
                    v.push((SEC_PURGE, self.sec_purge_rect()));
                    let show = self.sec_threats.len().min(6);
                    for i in 0..show {
                        v.push((SEC_DEL0 + i as u32, self.sec_row_del_rect(i)));
                    }
                } else {
                    v.push((SEC_UP, self.sec_up_rect()));
                    v.push((SEC_DOWN, self.sec_down_rect()));
                    let start = self.sec_apps_scroll;
                    let show = self.sec_apps.len().saturating_sub(start).min(9);
                    for i in 0..show {
                        v.push((SEC_APP0 + i as u32, self.sec_app_rect(i)));
                    }
                    if self.sec_apps_sel != usize::MAX && self.sec_apps_sel < self.sec_apps.len() {
                        v.push((SEC_UNINSTALL, self.sec_uninstall_rect()));
                    }
                    v.push((SEC_REFRESH, self.sec_refresh_rect()));
                }
            }
            _ => {
                for i in 0..2 {
                    v.push((WHERE0 + i as u32, self.where_rect(i)));
                }
                v.push((PICK, self.pick_rect()));
                v.push((HIDCUR, self.hidcur_rect()));
            }
        }
        v.push((START, self.start_rect()));
        v.push((THEME, self.theme_rect()));
        v.push((INDTOP, self.ind_top_rect()));
        v.push((SIDETAB, self.side_collapse_rect()));
        if self.rbx_card() {
            if self.side_compact {
                v.push((RBXPROF, self.side_game_rect()));
            } else {
                v.push((RBXPROF, self.rbx_prof_rect()));
                if self.rbx.in_game && self.rbx.place_id != 0 {
                    v.push((RBXGAME, self.rbx_game_rect()));
                }
            }
        }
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
        if !self.ai_edit.is_null() {
            let ir = self.ai_input_rect();
            let eh = self.s(24);
            SetWindowPos(
                self.ai_edit,
                null_mut(),
                ir.left + self.s(12),
                ir.top + (ir.bottom - ir.top - eh) / 2,
                ir.right - ir.left - self.s(24),
                eh,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            SendMessageW(self.ai_edit, WM_SETFONT, self.fonts.body as usize, 1);
            ShowWindow(self.ai_edit, if self.tab == TAB_AI && self.ai_view == 0 { SW_SHOW } else { SW_HIDE });
        }
        if !self.ai_key_edit.is_null() {
            let kb = self.ai_keybox_rect();
            let eh = self.s(24);
            SetWindowPos(
                self.ai_key_edit,
                null_mut(),
                kb.left + self.s(12),
                kb.top + (kb.bottom - kb.top - eh) / 2,
                kb.right - kb.left - self.s(24),
                eh,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            SendMessageW(self.ai_key_edit, WM_SETFONT, self.fonts.body as usize, 1);
            let show = self.tab == TAB_AI && self.ai_view == 1 && self.settings.ai_provider != 0;
            ShowWindow(self.ai_key_edit, if show { SW_SHOW } else { SW_HIDE });
        }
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
        trace(&format!("click {id}"));
        match id {
            TAB0..=10 => {
                self.tab = (id - TAB0) as u8;
                if self.capturing {
                    self.stop_capture();
                }
                self.place_edit();
                self.invalidate();
                return;
            }
            CHIP0..=25 => {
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
            TRIG0..=42 => SHARED.trigger.store((id - TRIG0) as u8, Relaxed),
            BTN0..=52 => SHARED.button.store((id - BTN0) as u8, Relaxed),
            ACT0..=61 => SHARED.action.store((id - ACT0) as u8, Relaxed),
            BMEM => {
                if self.settings.boost_mem {
                    self.settings.boost_mem = false;
                    self.save();
                    self.boost_msg = "«Держать память чистой» выключено.".into();
                    self.invalidate();
                    return;
                }
                let title = "Выгружать фоновые программы из памяти?";
                let why = "Когда игре не хватает памяти, она начинает спотыкаться";
                let lines = vec![
                    "Окно игры остаётся на переднем плане, а фоновые программы (браузер, лаунчеры, облако) Windows выгружает из оперативной памяти на диск.".to_string(),
                    "Ничего не закрывается и не удаляется: когда ты вернёшься к программе, Windows подгрузит её обратно — просто на секунду дольше откроется.".to_string(),
                    "Игра, Roblox, Discord/голос, античит и системные службы не трогаются.".to_string(),
                    "Выгрузка делается при первом появлении игры — и больше не повторяется, пока ты не включишь галочку заново.".to_string(),
                    "Сначала объяснение — потом «Да» или «Нет». Без «Да» программа ничего не делает.".to_string(),
                ];
                let lines_ref: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
                let ok = ask::confirm(self.hwnd, self.scale, &ask::Params { title, why, lines: &lines_ref, ok_label: "Включить", danger: false });
                if ok {
                    self.settings.boost_mem = true;
                    self.save();
                    let n = boost::trim_background(None);
                    self.boost_msg = format!("✓ Выгрузил из памяти {n} фоновых программ. Игре стало просторнее.");
                } else {
                    self.boost_msg = "«Держать память чистой» осталось выключенным — ничего не тронуто.".into();
                }
                self.invalidate();
            }
            INDTOP => {
                self.settings.indicator = !self.settings.indicator;
                self.refresh_indicator();
            }
            // ---------- вкладка «Оружие» ----------
            WG_EN => {
                self.settings.wheel = !self.settings.wheel;
                weapons::ENABLED.store(self.settings.wheel, Relaxed);
                self.save();
                if self.settings.wheel {
                    weapons::SELECTED.store(0, Relaxed);
                    weapons::GAME_ACTIVE.store(self.game_pid_foreground(), Relaxed);
                }
                self.hud.update(self.scale);
                self.invalidate();
            }
            WG_GAME => {
                self.settings.wheel_game_only = !self.settings.wheel_game_only;
                weapons::ONLY_GAME.store(self.settings.wheel_game_only, Relaxed);
                self.save();
                self.hud.update(self.scale);
                self.invalidate();
            }
            WG_MINUS => {
                let cur = self.settings.wheel_slots.clamp(weapons::SLOT_MIN, weapons::SLOT_MAX);
                self.settings.wheel_slots = cur.saturating_sub(1).max(weapons::SLOT_MIN);
                weapons::SLOTS.store(self.settings.wheel_slots, Relaxed);
                let sel = weapons::SELECTED.load(Relaxed);
                if sel >= self.settings.wheel_slots {
                    weapons::SELECTED.store(0, Relaxed);
                }
                self.save();
                self.hud.update(self.scale);
                self.invalidate();
            }
            WG_PLUS => {
                let cur = self.settings.wheel_slots.clamp(weapons::SLOT_MIN, weapons::SLOT_MAX);
                self.settings.wheel_slots = (cur + 1).min(weapons::SLOT_MAX);
                weapons::SLOTS.store(self.settings.wheel_slots, Relaxed);
                self.save();
                self.hud.update(self.scale);
                self.invalidate();
            }
            WG_SLOT0..=418 => {
                let i = (id - WG_SLOT0) as usize;
                if i < 9 {
                    let cur = self.settings.wheel_icons[i] as usize;
                    let next = (cur + 1) % weapons::WEAPON_COUNT;
                    self.settings.wheel_icons[i] = next as u8;
                    weapons::ICONS[i].store(next as u8, Relaxed);
                    self.save();
                    self.hud.update(self.scale);
                    self.invalidate();
                }
            }
            // ---------- вкладка «Безопасность» ----------
            SEC_VIEW0 | SEC_VIEW1 => {
                self.sec_view = (id - SEC_VIEW0) as u8;
                self.sec_msg.clear();
                if self.sec_view == 1 && !self.sec_apps_loaded {
                    self.reload_apps();
                }
                self.invalidate();
            }
            SEC_SCAN => {
                if self.sec_scanning {
                    return;
                }
                self.sec_scanning = true;
                self.sec_threats.clear();
                self.sec_msg.clear();
                let hwnd_ = self.hwnd as isize;
                std::thread::spawn(move || {
                    let found = security::scan_all();
                    let high = found.iter().filter(|t| t.high).count();
                    if let Ok(mut g) = SCAN_RES.lock() {
                        *g = found;
                    }
                    unsafe {
                        PostMessageW(hwnd_ as HWND, WM_APP_SCAN, high, 0);
                    }
                });
                self.invalidate();
            }
            SEC_DEL0..=437 => {
                let i = (id - SEC_DEL0) as usize;
                let show = self.sec_threats.len().min(6);
                if i < show {
                    let t = self.sec_threats[i].clone();
                    if let security::Act::Info(advice) = &t.act {
                        self.sec_msg = advice.clone();
                        self.invalidate();
                        return;
                    }
                    if self.ask_quarantine(&t) {
                        match security::quarantine(&t) {
                            Ok(msg) => {
                                self.sec_msg = msg;
                                self.sec_threats.remove(i);
                            }
                            Err(e) => self.sec_msg = format!("Не убралось: {e}"),
                        }
                        self.sec_quarantine_n = security::quarantine_count();
                        self.invalidate();
                    }
                }
            }
            SEC_DELALL => {
                let all = self.sec_threats.clone();
                if all.is_empty() {
                    return;
                }
                if self.ask_quarantine_all(&all) {
                    let mut ok_n = 0;
                    let mut fail: Vec<String> = Vec::new();
                    for t in &all {
                        match security::quarantine(t) {
                            Ok(_) => ok_n += 1,
                            Err(e) => fail.push(e),
                        }
                    }
                    self.sec_threats.clear();
                    self.sec_quarantine_n = security::quarantine_count();
                    self.sec_msg = if fail.is_empty() {
                        format!("✓ Убрал в карантин: {ok_n}")
                    } else {
                        format!("✓ Убрал: {ok_n} · не вышло: {}", fail.len())
                    };
                    self.invalidate();
                }
            }
            SEC_RESTORE => {
                if self.sec_quarantine_n == 0 {
                    self.sec_msg = "Карантин пуст — возвращать нечего.".into();
                    self.invalidate();
                    return;
                }
                let n = self.sec_quarantine_n;
                let title = format!("Вернуть из карантина {n} {}?", plural(n as u64, "файл", "файла", "файлов"));
                let why = "Обратимость — страховка от ошибки программы";
                let lines = vec![
                    "Файлы вернутся туда, откуда были перемещены.".to_string(),
                    "Если там действительно был майнер или вирус — он снова сможет запускаться.".to_string(),
                    "Делай это, только если уверен, что находка — ложная тревога.".to_string(),
                ];
                let lines_ref: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
                let ok = ask::confirm(self.hwnd, self.scale, &ask::Params { title: &title, why, lines: &lines_ref, ok_label: "Вернуть", danger: true });
                if ok {
                    let (good, bad) = security::restore_all();
                    self.sec_quarantine_n = security::quarantine_count();
                    self.sec_msg = if bad == 0 {
                        format!("✓ Вернул: {good}")
                    } else {
                        format!("Вернул: {good} · не вышло: {bad}")
                    };
                    self.invalidate();
                }
            }
            SEC_PURGE => {
                if self.sec_quarantine_n == 0 {
                    self.sec_msg = "Карантин пуст.".into();
                    self.invalidate();
                    return;
                }
                let n = self.sec_quarantine_n;
                let title = format!("Удалить {n} {} из карантина навсегда?", plural(n as u64, "файл", "файла", "файлов"));
                let why = "Очистка освобождает место, но обратной дороги нет";
                let lines = vec![
                    "Файлы будут удалены безвозвратно (в корзину не попадут).".to_string(),
                    "Если среди них окажется что-то важное — восстановить будет неоткуда.".to_string(),
                ];
                let lines_ref: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
                let ok = ask::confirm(self.hwnd, self.scale, &ask::Params { title: &title, why, lines: &lines_ref, ok_label: "Удалить навсегда", danger: true });
                if ok {
                    let n2 = security::purge();
                    self.sec_quarantine_n = 0;
                    self.sec_msg = format!("Карантин очищен: удалено {n2}");
                    self.invalidate();
                }
            }
            SEC_UP => {
                self.sec_apps_scroll = self.sec_apps_scroll.saturating_sub(9);
                self.invalidate();
            }
            SEC_DOWN => {
                let max_start = self.sec_apps.len().saturating_sub(1);
                self.sec_apps_scroll = (self.sec_apps_scroll + 9).min(max_start);
                self.invalidate();
            }
            SEC_APP0..=458 => {
                let vi = (id - SEC_APP0) as usize;
                self.sec_apps_sel = self.sec_apps_scroll + vi;
                self.invalidate();
            }
            SEC_REFRESH => {
                self.reload_apps();
                self.sec_msg = "✓ Список обновлён".into();
                self.invalidate();
            }
            SEC_UNINSTALL => {
                let i = self.sec_apps_sel;
                if i >= self.sec_apps.len() {
                    return;
                }
                let app_ = self.sec_apps[i].clone();
                let title = format!("Удалить «{}»?", app_.name);
                let why = "Программа не удаляет ничего молча";
                let mut lines = vec![
                    format!("Запустится официальный деинсталлятор «{}».", app_.name),
                    if app_.quiet {
                        "У неё есть тихий ключ — удаление пройдёт без окон.".to_string()
                    } else {
                        "Покажется окно мастера удаления — в нём можно нажать «Отмена».".to_string()
                    },
                ];
                if !app_.publisher.is_empty() {
                    lines.push(format!("Издатель: {}", app_.publisher));
                }
                lines.push("Откажешься — программа останется как есть.".to_string());
                let lines_ref: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
                let ok = ask::confirm(self.hwnd, self.scale, &ask::Params { title: &title, why, lines: &lines_ref, ok_label: "Удалить", danger: true });
                if ok {
                    self.sec_msg = match security::uninstall_app(&app_) {
                        Ok(()) => format!("✓ Удаление «{}» запущено", app_.name),
                        Err(e) => format!("Не удалось: {e}"),
                    };
                    self.invalidate();
                }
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
            TURBO => {
                SHARED.turbo.fetch_xor(true, Relaxed);
            }
            THEME => {
                self.settings.dark = !self.settings.dark;
                self.apply_theme();
            }
            SIDETAB => {
                self.side_compact = !self.side_compact;
                self.settings.side_compact = self.side_compact;
                self.save();
                self.invalidate_texture();
                self.update_size();
                return;
            }
            RBXPROF | RBXGAME => {
                // профиль и игра открываются прямо в окне (кнопка «в браузере» — там же)
                self.tab = TAB_RBX;
                if self.capturing {
                    self.stop_capture();
                }
                self.place_edit();
                self.invalidate();
                return;
            }
            RBXOPENP => {
                if self.rbx.user_id != 0 {
                    open_url(&rbxinfo::profile_url(self.rbx.user_id));
                }
                return;
            }
            RBXREPORT => {
                // отчёт — в текстовый файл и открыть (можно скопировать и прислать)
                if let Some(d) = std::env::var_os("APPDATA").map(std::path::PathBuf::from) {
                    let dir = d.join("AutoClicker");
                    let _ = std::fs::create_dir_all(&dir);
                    let f = dir.join("roblox-report.txt");
                    let mut t = vec![0xEFu8, 0xBB, 0xBF];
                    t.extend_from_slice(rbxinfo::report().as_bytes());
                    if std::fs::write(&f, t).is_ok() {
                        open_url(&f.to_string_lossy());
                    }
                }
                return;
            }
            RBXOPENG => {
                if self.rbx.place_id != 0 {
                    open_url(&rbxinfo::game_url(self.rbx.place_id));
                }
                return;
            }
            SMART_LIVE => self.settings.smart_live = !self.settings.smart_live,
            AI_SEND => {
                self.ai_send(None);
                return;
            }
            AI_Q0..=287 => {
                let q = AI_QUESTIONS[(id - AI_Q0) as usize].1;
                self.ai_send(Some(q));
                return;
            }
            AI_CLEAR => {
                ai::clear();
                self.ai_scroll = 0;
                self.invalidate();
                return;
            }
            AI_SETTINGS | AI_BACK => {
                self.ai_view = if id == AI_SETTINGS { 1 } else { 0 };
                if self.ai_view == 1 {
                    self.show_provider();
                }
                self.place_edit();
                self.invalidate();
                return;
            }
            AI_PROV0..=297 => {
                self.settings.ai_provider = (id - AI_PROV0) as usize;
                self.settings.ai_model.clear();
                self.show_provider();
                self.place_edit();
            }
            AI_PASTE => {
                SetFocus(self.ai_key_edit);
                SetWindowTextW(self.ai_key_edit, wide("").as_ptr());
                SendMessageW(self.ai_key_edit, 0x0302 /* WM_PASTE */, 0, 0);
                return;
            }
            AI_GETKEY => {
                let u = ai::PROVIDERS[self.settings.ai_provider].key_url;
                if !u.is_empty() {
                    open_url(u);
                }
                return;
            }
            AI_TEST => {
                ai::test(self.ai_cfg());
                self.invalidate();
                return;
            }
            AI_MPREV | AI_MNEXT => {
                let list = self.ai_models();
                if list.is_empty() {
                    ai::fetch_models(self.ai_cfg());
                    return;
                }
                // 0 — «Авто», дальше модели
                let n = list.len() as i32 + 1;
                let cur = list.iter().position(|m| *m == self.settings.ai_model).map_or(0, |i| i as i32 + 1);
                let next = (cur + if id == AI_MNEXT { 1 } else { -1 }).rem_euclid(n);
                self.settings.ai_model = if next == 0 { String::new() } else { list[next as usize - 1].clone() };
                if let Ok(mut t) = ai::TEST.lock() {
                    t.clear();
                }
            }
            AI_MREFRESH => {
                ai::fetch_models(self.ai_cfg());
                return;
            }
            AI_LONG => self.settings.ai_long = !self.settings.ai_long,
            AI_AUTO => self.settings.ai_auto = !self.settings.ai_auto,
            UNDO => self.undo_all(),
            BFPS => {
                self.settings.fps_cap = !self.settings.fps_cap;
                self.apply_fps_cap(true);
            }
            BGM => {
                let on = !self.settings.game_mode;
                self.set_game_mode(on);
            }
            XCUR => self.toggle_cursor(),
            SMART_APPLY => self.smart_apply(),
            XSTYLE0..=254 => {
                let st = (id - XSTYLE0) as u8;
                if st == xhair::STYLE_IMAGE && self.xh_img.is_none() {
                    // картинки ещё нет — сразу открыть выбор файла
                    if !self.pick_xhair_image() {
                        return;
                    }
                }
                self.settings.xh.style = st;
            }
            XCOLOR0..=265 => self.settings.xh.color = (id - XCOLOR0) as u8,
            XSIZE0..=272 => self.settings.xh.size = (id - XSIZE0) as u8,
            TEXOPEN => {
                self.gfx_view = 1;
                self.tex_msg.clear();
                self.tex_rescan();
            }
            TEXBACK => self.gfx_view = 0,
            TEXFIX => {
                let q = TEX_Q.load(Relaxed);
                if self.settings.rbx.quality == 1 || (self.settings.rbx.quality == 0 && (1..=3).contains(&q)) {
                    self.settings.rbx.quality = 2;
                }
                if self.settings.rbx.textures == 1 {
                    self.settings.rbx.textures = 0;
                }
                self.write_rbx(true);
                self.tex_msg = "✓ Графика Roblox: «Сред» — на ней текстуры материалов рисуются. Перезапусти Roblox (красная кнопка на «Графике»).".into();
            }
            TEXMAT0..=317 => {
                if let Some(t) = self.tex_scan.as_ref().and_then(|(imgs, _, _)| imgs.get((id - TEXMAT0) as usize).copied()) {
                    self.tex_target = t;
                }
                self.tex_msg.clear();
            }
            SND0..=357 => {
                let k = (id - SND0) as usize;
                self.snd_click(k / 3, k % 3);
                self.invalidate();
                return;
            }
            TEXPAT0..=327 => {
                self.tex_click((id - TEXPAT0) as usize);
                self.invalidate();
                return;
            }
            XPICK => {
                if self.pick_xhair_image() {
                    self.settings.xh.style = xhair::STYLE_IMAGE;
                } else {
                    self.invalidate();
                    return;
                }
            }
            BGPU => {
                self.settings.gpu_high = !self.settings.gpu_high;
                self.apply_gpu();
            }
            BDVR => {
                self.settings.dvr_off = !self.settings.dvr_off;
                if self.settings.dvr_off {
                    self.settings.dvr_prev = boost::dvr_off();
                } else {
                    boost::dvr_restore(&self.settings.dvr_prev);
                    self.settings.dvr_prev.clear();
                }
            }
            BWHITE => self.settings.fix_white = !self.settings.fix_white,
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
        self.update_xhair();
        self.invalidate();
    }

    // ---------- тема ----------
    fn invalidate_texture(&mut self) {
        self.texture.clear();
        self.tex_size = (0, 0);
    }

    unsafe fn apply_theme(&mut self) {
        DARK.store(self.settings.dark, Relaxed);
        self.texture.clear();
        DeleteObject(self.edit_brush);
        self.edit_brush = CreateSolidBrush(CARD());
        set_caption_colors(self.hwnd);
        InvalidateRect(self.edit, null_mut(), 1);
        self.invalidate();
    }

    // ---------- Roblox: профиль и игра ----------
    unsafe fn on_rbxinfo(&mut self) {
        if let Some(i) = rbxinfo::snapshot() {
            self.rbx = i;
        }
        self.scale_rbx_images();
        self.invalidate();
    }

    fn scale_rbx_images(&mut self) {
        let a = self.s(38);
        let g = self.s(30);
        self.avatar_px = self.rbx.avatar.as_ref().map(|i| i.fit(a, a));
        self.icon_px = self.rbx.icon.as_ref().map(|i| i.fit(g, g));
        let f = self.s(126);
        self.avatar_full_px = self.rbx.avatar_full.as_ref().or(self.rbx.avatar.as_ref()).map(|i| i.fit(f, f));
        let (tw, th) = (self.s(272), self.s(153));
        self.thumb_px = self.rbx.thumb.as_ref().map(|i| i.fit(tw, th));
        let fs = self.s(40);
        self.faces_px = self.rbx.faces.iter().map(|i| i.fit(fs, fs)).collect();
    }

    // ---------- ИИ-помощник ----------
    unsafe fn ai_send(&mut self, preset: Option<&str>) {
        let q = match preset {
            Some(p) => p.to_string(),
            None => {
                let mut buf = vec![0u16; 2100];
                let n = GetWindowTextW(self.ai_edit, buf.as_mut_ptr(), buf.len() as i32);
                String::from_utf16_lossy(&buf[..n.max(0) as usize])
            }
        };
        let q = q.trim().to_string();
        if q.is_empty() {
            return;
        }
        if let Some(pi) = ai::key_provider(&q) {
            // ключ вставили прямо в чат — тоже понимаем
            self.settings.ai_keys[pi] = q.clone();
            self.settings.ai_provider = pi;
            self.settings.ai_model.clear();
            self.save();
            SetWindowTextW(self.ai_edit, wide("").as_ptr());
            ai::push(
                ai::Role::Note,
                format!("✓ Ключ {} сохранён (только на этом ПК). Теперь спрашивай!", ai::PROVIDERS[pi].name),
            );
            self.invalidate();
            return;
        }
        if ai::BUSY.load(Relaxed) {
            return;
        }
        if preset.is_none() {
            SetWindowTextW(self.ai_edit, wide("").as_ptr());
        }
        self.ai_scroll = 0;
        // свежие данные для ИИ
        self.meter.sample(self.game.pid, self.spec.threads);
        ai::ask(self.ai_cfg(), self.ai_context(), q);
        self.invalidate();
    }

    fn ai_cfg(&self) -> ai::Cfg {
        let pi = self.settings.ai_provider.min(ai::PROVIDERS.len() - 1);
        ai::Cfg {
            provider: pi,
            key: self.settings.ai_keys[pi].trim().to_string(),
            model: self.settings.ai_model.clone(),
            long: self.settings.ai_long,
        }
    }

    fn ai_models(&self) -> Vec<String> {
        match ai::MODELS.lock() {
            Ok(m) if m.0 == self.settings.ai_provider => m.1.clone(),
            _ => Vec::new(),
        }
    }

    /// Переключили провайдера: показать его ключ, сбросить проверку, загрузить модели.
    unsafe fn show_provider(&mut self) {
        let pi = self.settings.ai_provider;
        let k = wide(self.settings.ai_keys[pi].trim());
        SetWindowTextW(self.ai_key_edit, k.as_ptr());
        if let Ok(mut t) = ai::TEST.lock() {
            t.clear();
        }
        if pi != 0 && !self.settings.ai_keys[pi].trim().is_empty() && self.ai_models().is_empty() {
            ai::fetch_models(self.ai_cfg());
        }
    }

    /// Изменился текст в поле ключа.
    unsafe fn on_key_edit(&mut self) {
        let mut buf = vec![0u16; 400];
        let n = GetWindowTextW(self.ai_key_edit, buf.as_mut_ptr(), buf.len() as i32);
        let k = String::from_utf16_lossy(&buf[..n.max(0) as usize]).trim().to_string();
        let mut pi = self.settings.ai_provider;
        // вставили ключ другого провайдера — сами переключимся на него
        if let Some(kp) = ai::key_provider(&k) {
            if kp != pi {
                pi = kp;
                self.settings.ai_provider = kp;
                self.settings.ai_model.clear();
            }
        }
        if pi == 0 || self.settings.ai_keys[pi] == k {
            return;
        }
        self.settings.ai_keys[pi] = k.clone();
        self.save();
        if let Ok(mut t) = ai::TEST.lock() {
            *t = if k.is_empty() { String::new() } else { "Ключ сохранён — нажми «Проверить».".into() };
        }
        if let Ok(mut m) = ai::MODELS.lock() {
            *m = (usize::MAX, Vec::new());
        }
        if ai::key_provider(&k).is_some() {
            ai::fetch_models(self.ai_cfg());
        }
        self.invalidate();
    }

    /// Что ИИ знает о ПК и программе (ничего личного: ни файлов, ни паролей, ни ника).
    fn ai_context(&self) -> String {
        let sp = &self.spec;
        let l = self.meter.smooth;
        let gpu = sp.gpus.iter().map(|(n, v)| format!("{n} ({v:.0} ГБ)")).collect::<Vec<_>>().join(" + ");
        let st = &self.settings;
        let mut c = format!(
            "ПК: процессор {} ({} потоков), память {:.0} ГБ, видеокарта {}, экран {} Гц, {}{}. Оценка программы: {} ({} из 8).\n",
            sp.cpu,
            sp.threads,
            sp.ram_gb.round(),
            if gpu.is_empty() { "?".into() } else { gpu },
            sp.hz,
            if sp.laptop { "ноутбук" } else { "компьютер" },
            if sp.laptop && sp.on_battery { ", сейчас от батареи" } else { "" },
            sysinfo::TIER_NAMES[sp.tier as usize],
            sp.score
        );
        if l.valid {
            c += &format!(
                "Нагрузка сейчас: процессор {:.0}%, память {:.0}% (свободно {:.1} ГБ).",
                l.cpu, l.ram, l.ram_free_gb
            );
            if self.game.pid != 0 {
                c += &format!(" Игра «{}»: процессор {:.0}%, {:.0} МБ.", self.game.name, l.game_cpu, l.game_mb);
            }
            c += "\n";
        }
        if self.game.pid == 0 {
            c += "Игра сейчас не запущена.\n";
        } else if self.game.is_roblox() {
            c += "Запущен Roblox";
            if self.rbx.in_game && !self.rbx.game_name.is_empty() {
                c += &format!(", игра «{}»", self.rbx.game_name);
            }
            if self.rbx.server_state == 2 {
                c += &format!(
                    ", сервер: пинг {} мс, сервер {:.0} FPS, игроков {}/{}",
                    if self.rbx.my_ping > 0 { self.rbx.my_ping } else { self.rbx.server_ping }, self.rbx.server_fps, self.rbx.server_players, self.rbx.server_max
                );
            }
            if !self.rbx.server_loc.is_empty() {
                c += &format!(", сервер находится: {}", self.rbx.server_loc);
            }
            c += ".\n";
        }
        let on = |b: bool| if b { "вкл" } else { "выкл" };
        c += &format!(
            "Настройки программы: приоритет игре {}, фон притормаживать {}, питание «Высокая производительность» {}, \
             мощная видеокарта {}, запись Game Bar выключена {}, лимит FPS снят {}, игровой режим {}, авто-ускорение при \
             перегрузе {}, графика Roblox: {}, прицел {}.",
            on(st.boost_prio),
            on(st.boost_bg),
            on(st.boost_power),
            on(st.gpu_high),
            on(st.dvr_off),
            on(st.fps_cap),
            on(st.game_mode),
            on(st.smart_live),
            if st.rbx == game::Rbx::potato() {
                "«Максимум FPS»"
            } else if st.rbx == game::Rbx::default() {
                "как в самом Roblox"
            } else {
                "своя"
            },
            on(st.xh.style != 0)
        );
        let tips = sysinfo::tips(sp, &l, self.game.is_roblox());
        if !tips.is_empty() {
            c += &format!("\nПодсказки программы: {}", tips.join(" | "));
        }
        c
    }

    /// Пришёл ответ ИИ: выполнить его команды (если разрешено).
    unsafe fn on_ai(&mut self) {
        // ИИ нарисовал картинку — ставим её прицелом
        let drawn = ai::DRAWN.lock().ok().and_then(|mut d| d.take());
        trace(&format!("on_ai drawn={:?} test={:?}", drawn, ai::TEST.lock().map(|t| t.clone()).unwrap_or_default()));
        if let Some(r) = drawn {
            match r {
                Ok(path) => match xhair::load_image(&path) {
                    Some(img) => {
                        self.settings.xh_img = path;
                        self.xh_img = Some(img);
                        self.settings.xh.img_ver = self.settings.xh.img_ver.wrapping_add(1);
                        self.settings.xh.style = xhair::STYLE_IMAGE;
                        if self.settings.rbx_cursor && !boost::roblox_running() {
                            if let Some(img) = self.cursor_image() {
                                rbxset::set_cursor(&img, &game::roblox_exes(None));
                            }
                        }
                        trace("drawn: save");
                        self.save();
                        trace("drawn: update_xhair");
                        self.update_xhair();
                        trace("drawn: done");
                        ai::push(
                            ai::Role::Note,
                            "✓ Нарисовал и поставил прицелом — смотри вкладку «Прицел» (там же можно сделать курсором в Roblox).",
                        );
                    }
                    None => ai::push(ai::Role::Note, "⚠ Картинка пришла битая — попробуй ещё раз."),
                },
                Err(e) => ai::push(ai::Role::Note, format!("⚠ Не нарисовалось: {e}")),
            }
        }
        let mut acts: Vec<String> = ai::ACTIONS.lock().map(|mut a| std::mem::take(&mut *a)).unwrap_or_default();
        if let Some(i) = acts.iter().position(|a| a.starts_with("draw:")) {
            let d = acts.remove(i);
            // рисование безопасно (только картинка для прицела) — делаем сразу
            ai::draw(d[5..].to_string());
        }
        if !acts.is_empty() {
            let names: Vec<String> = acts
                .iter()
                .filter_map(|id| ai::ACTION_LIST.iter().find(|(a, _)| a == id).map(|(_, d)| d.to_string()))
                .collect();
            if self.settings.ai_auto {
                for id in &acts {
                    trace(&format!("action {id}"));
                    self.run_ai_action(id);
                }
                self.save();
                ai::push(ai::Role::Note, format!("✓ ИИ включил: {}", names.join("; ")));
            } else {
                ai::push(
                    ai::Role::Note,
                    format!("ИИ предлагает: {}. Включи галочку ниже — и он сделает это сам.", names.join("; ")),
                );
            }
        }
        self.invalidate();
    }

    unsafe fn run_ai_action(&mut self, id: &str) {
        match id {
            "smart" => self.smart_apply(),
            "maxfps" => self.set_rbx(|r| *r = game::Rbx::potato()),
            "fpscap" => {
                self.settings.fps_cap = true;
                self.apply_fps_cap(true);
            }
            "boost" => {
                let st = &mut self.settings;
                st.boost_prio = true;
                st.boost_bg = true;
                st.gpu_high = true;
                if !st.dvr_off {
                    st.dvr_off = true;
                    st.dvr_prev = boost::dvr_off();
                }
                self.apply_gpu();
                self.run_boost();
            }
            "quiet" => {
                self.settings.boost_power = false;
                self.run_boost();
            }
            "gamemode" => self.set_game_mode(true),
            "xhair" => {
                if self.settings.xh.style == 0 {
                    self.settings.xh.style = 1;
                }
                self.update_xhair();
            }
            "undo" => self.undo_all(),
            _ => {}
        }
    }

    /// Диалог: почему убираем в карантин именно этот файл. true — пользователь согласился.
    unsafe fn ask_quarantine(&mut self, t: &security::Threat) -> bool {
        let title = format!("«{}» — в карантин?", t.title);
        let why = "Почему программа просит разрешение";
        let mut lines: Vec<String> = vec![format!("Что нашёл: {}", t.where_)];
        if !t.why.is_empty() {
            lines.push(format!("Почему подозрительно: {}", t.why));
        }
        if t.pid != 0 {
            lines.push(format!("Процесс с pid {} будет остановлен.", t.pid));
        }
        lines.push("Файл переместится в карантин — запуститься он не сможет.".to_string());
        lines.push("Всё обратимо: кнопка «Вернуть всё из карантина» всегда здесь.".to_string());
        let lines_ref: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
        ask::confirm(
            self.hwnd,
            self.scale,
            &ask::Params { title: &title, why, lines: &lines_ref, ok_label: "Убрать в карантин", danger: t.high },
        )
    }

    /// Диалог: убрать всё найденное в карантин.
    unsafe fn ask_quarantine_all(&mut self, all: &[security::Threat]) -> bool {
        let high = all.iter().filter(|t| t.high).count();
        let title = format!("В карантин — всё найденное ({} шт.)?", all.len());
        let why = "Почему программа просит разрешение";
        let lines: Vec<String> = vec![
            format!("Среди находок высокой уверенности: {}.", high),
            "Каждый файл будет перемещён в карантин: запуститься он не сможет.".to_string(),
            "Правила автозагрузки и задания будут отключены/удалены.".to_string(),
            "Всё обратимо: кнопка «Вернуть всё из карантина» всегда здесь.".to_string(),
        ];
        let lines_ref: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
        ask::confirm(
            self.hwnd,
            self.scale,
            &ask::Params { title: &title, why, lines: &lines_ref, ok_label: "Убрать всё", danger: high > 0 },
        )
    }

    /// Перечитать список установленных программ (реестр), отсортировать по размеру.
    fn reload_apps(&mut self) {
        let mut apps = security::installed_apps();
        apps.sort_by(|a, b| b.size_kb.cmp(&a.size_kb));
        self.sec_apps = apps;
        self.sec_apps_loaded = true;
        self.sec_apps_scroll = 0;
        self.sec_apps_sel = usize::MAX;
    }

    // ---------- безопасность: вернуть всё ----------
    /// Выключить всё, что программа меняет в системе, и вернуть прежние значения.
    unsafe fn undo_all(&mut self) {
        self.smart_boost = false;
        {
            let st = &mut self.settings;
            st.boost_prio = false;
            st.boost_bg = false;
            st.boost_power = false;
            st.smart_live = false;
            st.color = 0;
        }
        self.boost.restore_all();
        if self.settings.gpu_high {
            self.settings.gpu_high = false;
            self.apply_gpu();
        }
        if self.settings.dvr_off {
            self.settings.dvr_off = false;
            boost::dvr_restore(&self.settings.dvr_prev);
            self.settings.dvr_prev.clear();
        }
        self.set_game_mode(false);
        self.settings.fps_cap = false;
        let cap_ok = rbxset::restore_fps_cap();
        if self.settings.rbx_cursor {
            self.settings.rbx_cursor = false;
            rbxset::restore_cursor(&game::roblox_exes(self.game.roblox_exe.as_deref()));
        }
        if !self.settings.tex.is_empty() {
            rbxtex::restore_all();
            self.settings.tex.clear();
            self.tex_msg.clear();
        }
        self.settings.rbx = game::Rbx::default();
        self.write_rbx(false);
        self.refresh_rbx_live();
        self.apply_color();
        self.boost_msg = if cap_ok {
            "✓ Всё вернул как было — Windows и Roblox как до программы.".into()
        } else {
            "✓ Всё вернул; лимит FPS верну, когда закроешь Roblox.".into()
        };
        self.save();
    }

    fn fps_cap_value(&self) -> i32 {
        (self.spec.hz as i32).clamp(144, 360)
    }

    /// Лимит FPS в настройках Roblox (пока Roblox закрыт). `user` — показать результат.
    fn apply_fps_cap(&mut self, user: bool) {
        let msg = if self.settings.fps_cap {
            match rbxset::set_fps_cap(self.fps_cap_value()) {
                Ok(_) => format!("✓ Лимит FPS в Roblox: до {} кадров/с.", self.fps_cap_value()),
                Err(e) => e,
            }
        } else if rbxset::restore_fps_cap() {
            "Лимит FPS в Roblox — как был.".into()
        } else {
            "Верну прежний лимит FPS, когда закроешь Roblox.".into()
        };
        if user {
            self.boost_msg = msg;
        }
    }

    fn set_game_mode(&mut self, on: bool) {
        self.settings.game_mode = on;
        if on {
            if self.settings.gm_prev.is_empty() {
                self.settings.gm_prev = boost::game_mode_on();
            }
        } else if !self.settings.gm_prev.is_empty() {
            boost::game_mode_restore(&self.settings.gm_prev);
            self.settings.gm_prev.clear();
        }
    }

    /// Прицел/картинка — курсором в Roblox (или вернуть родной курсор).
    fn toggle_cursor(&mut self) {
        let exes = game::roblox_exes(self.game.roblox_exe.as_deref());
        if self.settings.rbx_cursor {
            rbxset::restore_cursor(&exes);
            self.settings.rbx_cursor = false;
            self.xh_msg = "Курсор Roblox — снова родной (перезапусти Roblox).".into();
            return;
        }
        let Some(img) = self.cursor_image() else {
            self.xh_msg = "Сначала выбери прицел или картинку выше.".into();
            return;
        };
        let n = rbxset::set_cursor(&img, &exes);
        if n > 0 {
            self.settings.rbx_cursor = true;
            self.xh_msg = "✓ Готово! Перезапусти Roblox — курсор в игре станет твоим (и когда мышь зажата в центре).".into();
        } else if exes.is_empty() {
            self.xh_msg = "Roblox не найден на этом ПК.".into();
        } else {
            self.xh_msg = "Не получилось — закрой Roblox и нажми ещё раз.".into();
        }
    }

    fn cursor_image(&self) -> Option<Img> {
        if self.settings.xh.style == xhair::STYLE_IMAGE {
            return self.xh_img.clone();
        }
        if self.settings.xh.style == 0 {
            return None;
        }
        let img = xhair::render(&self.settings.xh, 1.0, None);
        (img.w > 0).then_some(img)
    }

    /// Roblox закрылся / программа запустилась: вернуть наши настройки Roblox, если он их сбросил.
    fn reapply_roblox_files(&mut self) {
        if boost::roblox_running() {
            return;
        }
        if self.settings.fps_cap {
            let _ = rbxset::set_fps_cap(self.fps_cap_value());
        }
        if self.settings.rbx_cursor {
            let exes = game::roblox_exes(None);
            if rbxset::cursor_missing(&exes) {
                if let Some(img) = self.cursor_image() {
                    rbxset::set_cursor(&img, &exes);
                }
            }
        }
        // свои текстуры: Roblox обновился — поставить снова (в фоне, чтобы окно не подвисало)
        if !self.settings.tex.is_empty() {
            let tex = self.settings.tex.clone();
            std::thread::spawn(move || reapply_tex(&tex));
        }
    }

    // ---------- свои текстуры и звуки ----------
    /// Поискать в установленном Roblox, что можно поменять, и как выглядят родные текстуры (в фоне).
    fn tex_rescan(&mut self) {
        let hwnd = self.hwnd as isize;
        std::thread::spawn(move || {
            let roots = rbxtex::roots();
            let mut imgs = Vec::new();
            let mut snds = Vec::new();
            let mut prev = Vec::new();
            for t in rbxtex::TARGETS {
                if !rbxtex::available(t, &roots) {
                    continue;
                }
                if t.kind == rbxtex::Kind::Sound {
                    snds.push(t.id);
                } else {
                    imgs.push(t.id);
                    if let Some(img) = rbxtex::original_preview(t.id, &roots) {
                        prev.push((t.id, img));
                    }
                }
            }
            TEX_Q.store(rbxset::saved_quality().unwrap_or(0), Relaxed);
            if let Ok(mut g) = TEX_SCAN.lock() {
                *g = Some((imgs, snds, prev));
            }
            unsafe {
                PostMessageW(hwnd as HWND, WM_APP_TEX, 1, 0);
            }
        });
    }

    fn on_tex_scan(&mut self) {
        let Some(sc) = TEX_SCAN.lock().ok().and_then(|mut g| g.take()) else { return };
        if !sc.0.contains(&self.tex_target) {
            if let Some(f) = sc.0.first() {
                self.tex_target = *f;
            }
        }
        self.tiles.borrow_mut().retain(|(k, _, _)| !k.starts_with("o:"));
        self.tex_scan = Some(sc);
    }

    fn tex_src(&self, id: &str) -> Option<&str> {
        self.settings.tex.iter().find(|(m, _)| m == id).map(|(_, s)| s.as_str())
    }

    /// Какой узор сейчас у цели: 0 — родной, 1..=6 — готовый, 7 — своя картинка.
    fn tex_pat_of(&self, id: &str) -> usize {
        match self.tex_src(id) {
            None => 0,
            Some(src) => rbxtex::PRESETS.iter().position(|(p, _)| *p == src).map(|i| i + 1).unwrap_or(7),
        }
    }

    fn tex_name(id: &str) -> &'static str {
        rbxtex::target(id).map(|t| t.name).unwrap_or("?")
    }

    unsafe fn tex_click(&mut self, i: usize) {
        if self.tex_busy {
            return;
        }
        let id = self.tex_target;
        let name = Self::tex_name(id);
        if i == 0 {
            rbxtex::restore(id);
            self.settings.tex.retain(|(m, _)| m != id);
            self.save();
            self.tex_msg = format!("✓ {name} — снова родная (перезапусти Roblox).");
            return;
        }
        let src = if i <= rbxtex::PRESETS.len() {
            rbxtex::PRESETS[i - 1].0.to_string()
        } else {
            match xhair::pick_file(self.hwnd, "Картинки (PNG, JPG)\0*.png;*.jpg;*.jpeg\0Все файлы\0*.*\0\0", "Картинка для текстуры Roblox") {
                Some(path) => path,
                None => return,
            }
        };
        self.tex_msg = format!("Рисую «{}» для: {name}…", rbxtex::source_name(&src));
        self.start_tex_job(id, src);
    }

    unsafe fn snd_click(&mut self, row: usize, opt: usize) {
        if self.tex_busy {
            return;
        }
        let Some(id) = self.tex_scan.as_ref().and_then(|(_, s, _)| s.get(row).copied()) else { return };
        let name = Self::tex_name(id);
        match opt {
            0 => {
                rbxtex::restore(id);
                self.settings.tex.retain(|(m, _)| m != id);
                self.save();
                self.snd_msg = format!("✓ {name} — снова родной звук (перезапусти Roblox).");
            }
            1 => {
                self.snd_msg = format!("Ставлю: {name} — без звука…");
                self.start_tex_job(id, rbxtex::MUTE.to_string());
            }
            _ => {
                if let Some(path) = xhair::pick_file(self.hwnd, "Звуки (MP3, OGG, WAV)\0*.mp3;*.ogg;*.wav\0Все файлы\0*.*\0\0", "Свой звук для Roblox") {
                    self.snd_msg = format!("Ставлю свой звук: {name}…");
                    self.start_tex_job(id, path);
                }
            }
        }
    }

    fn start_tex_job(&mut self, id: &'static str, src: String) {
        self.tex_busy = true;
        let hwnd = self.hwnd as isize;
        std::thread::spawn(move || {
            let res = rbxtex::apply_src(id, &src);
            if let Ok(mut d) = TEX_DONE.lock() {
                *d = Some((id.to_string(), src, res));
            }
            unsafe {
                PostMessageW(hwnd as HWND, WM_APP_TEX, 0, 0);
            }
        });
    }

    fn on_tex_done(&mut self) {
        self.tex_busy = false;
        let Some((id, src, res)) = TEX_DONE.lock().ok().and_then(|mut d| d.take()) else { return };
        let name = Self::tex_name(&id);
        let sound = rbxtex::target(&id).map(|t| t.kind == rbxtex::Kind::Sound).unwrap_or(false);
        let msg = match res {
            Ok(_) => {
                self.settings.tex.retain(|(m, _)| *m != id);
                self.settings.tex.push((id, src.clone()));
                self.save();
                self.tiles.borrow_mut().retain(|(k, _, _)| !k.starts_with("f:"));
                let tail = if boost::roblox_running() {
                    "Перезапусти Roblox (красная кнопка на «Графике») — и будет в игре."
                } else {
                    "Заходи в игру — уже стоит."
                };
                let what = if src == rbxtex::MUTE { "без звука".to_string() } else { format!("«{}»", rbxtex::source_name(&src)) };
                format!("✓ {name} → {what}. {tail}")
            }
            Err(e) => format!("Не получилось: {e}"),
        };
        if sound {
            self.snd_msg = msg;
        } else {
            self.tex_msg = msg;
        }
    }

    /// Плитка предпросмотра нужного размера (из кэша или собрать).
    fn tile(&self, key: &str, side: i32) -> Option<Img> {
        if let Some((_, _, img)) = self.tiles.borrow().iter().find(|(k, s, _)| k == key && *s == side) {
            return Some(img.clone());
        }
        let src: Option<Img> = if let Some(p) = key.strip_prefix("p:") {
            Some(rbxtex::preset(p))
        } else if let Some(id) = key.strip_prefix("o:") {
            self.tex_scan.as_ref().and_then(|(_, _, pv)| pv.iter().find(|(i, _)| *i == id).map(|(_, img)| img.clone()))
        } else if let Some(path) = key.strip_prefix("f:") {
            rbxtex::source_image(path)
        } else {
            None
        };
        let img = rbxtex::cover_pub(&src?, side, side);
        let mut t = self.tiles.borrow_mut();
        if t.len() > 40 {
            t.clear();
        }
        t.push((key.to_string(), side, img.clone()));
        Some(img)
    }

    /// Ключ плитки i для текущей цели.
    fn tile_key(&self, i: usize) -> Option<String> {
        match i {
            0 => Some(format!("o:{}", self.tex_target)),
            7 => match self.tex_src(self.tex_target) {
                Some(src) if !rbxtex::PRESETS.iter().any(|(p, _)| *p == src) => Some(format!("f:{src}")),
                _ => None,
            },
            _ => Some(format!("p:{}", rbxtex::PRESETS[i - 1].0)),
        }
    }

    // ---------- умный подбор ----------
    /// Подобрать всё под этот ПК и сразу применить.
    unsafe fn smart_apply(&mut self) {
        self.spec = sysinfo::detect();
        let rbx = sysinfo::pick_rbx(&self.spec);
        let st = &mut self.settings;
        st.boost_prio = true;
        st.boost_bg = true;
        st.boost_power = true;
        st.gpu_high = true;
        st.fix_white = true;
        st.smart_live = true;
        if !st.dvr_off {
            st.dvr_off = true;
            st.dvr_prev = boost::dvr_off();
        }
        st.rbx = rbx;
        st.fps_cap = true;
        self.set_game_mode(true);
        self.apply_fps_cap(false);
        self.apply_gpu();
        self.write_rbx(false);
        self.refresh_rbx_live();
        self.run_boost();
        let what = match self.spec.tier {
            0 => "графика Roblox — «Максимум FPS»",
            1 => "графика Roblox — минимум, без травы и сглаживания",
            _ => "графика Roblox — как в игре, без сглаживания",
        };
        self.smart_msg = format!(
            "✓ Подобрано для «{}»: {}; лимит FPS снят, игровой режим, приоритет, фон, питание, видеокарта, без записи Game Bar. {}",
            sysinfo::TIER_NAMES[self.spec.tier as usize],
            what,
            if self.game.is_roblox() { "Перезапусти Roblox (кнопка на вкладке «FPS»)." } else { "Применится при запуске Roblox." }
        );
    }

    /// Раз в 2 с: нагрузка на ПК; в игре при перегрузе — сами включаем ускорение.
    fn smart_tick(&mut self) {
        let watch = self.tab == TAB_SMART || (self.settings.smart_live && self.game.pid != 0);
        if !watch {
            return;
        }
        let threads = self.spec.threads;
        self.meter.sample(self.game.pid, threads);
        let l = self.meter.smooth;
        let hot = self.settings.smart_live && self.game.pid != 0 && l.valid && (l.cpu >= 80.0 || l.ram >= 88.0);
        if hot != self.smart_boost {
            self.smart_boost = hot;
            self.smart_msg = if hot {
                format!(
                    "⚡ Перегруз (процессор {:.0}%, память {:.0}%) — включил ускорение: игре приоритет, фон притормозил.",
                    l.cpu, l.ram
                )
            } else {
                "Нагрузка в норме — ускорение снова как в настройках.".into()
            };
            self.run_boost();
            ai::push(ai::Role::Note, self.smart_msg.clone());
        }
        if self.tab == TAB_SMART {
            self.invalidate();
        }
    }

    // ---------- свой прицел ----------
    unsafe fn pick_xhair_image(&mut self) -> bool {
        match xhair::pick_image(self.hwnd) {
            Some((path, img)) => {
                self.settings.xh_img = path;
                self.xh_img = Some(img);
                self.settings.xh.img_ver = self.settings.xh.img_ver.wrapping_add(1);
                true
            }
            None => false,
        }
    }

    /// Прицел виден, когда на экране игра (или выбранная программа), а для примера —
    /// ещё и пока открыта вкладка «Прицел».
    unsafe fn update_xhair(&mut self) {
        let fg = GetForegroundWindow();
        let ours = fg == self.hwnd;
        let target = filter::ONLY_TARGET.load(Relaxed)
            && !filter::target().is_empty()
            && matches!(filter::check(), filter::Why::Ok | filter::Why::Cursor);
        let want = if ours { self.tab == TAB_XHAIR } else { self.game_foreground() || target };
        let look = self.settings.xh.clone();
        let sc = self.scale;
        self.xhair.update(&look, sc, self.xh_img.as_ref(), want);
    }

    // ---------- FPS: видеокарта ----------
    fn apply_gpu(&mut self) {
        let exes = game::roblox_exes(self.game.roblox_exe.as_deref());
        self.gpu_n = boost::set_gpu_high(self.settings.gpu_high, &exes);
    }

    /// Белый экран после сворачивания: когда окно Roblox развернули — заставить его перерисоваться.
    unsafe fn white_fix_tick(&mut self) {
        if !self.settings.fix_white || !self.game.is_roblox() || self.game_hwnd.is_null() {
            self.game_iconic = false;
            return;
        }
        let ic = boost::is_iconic(self.game_hwnd);
        if self.game_iconic && !ic {
            self.kick_at = self.ticks.wrapping_add(4); // через ~0,4 с, когда окно уже развернулось
            self.zoom.reapply_color();
        }
        self.game_iconic = ic;
        if self.kick_at != 0 && self.ticks == self.kick_at {
            self.kick_at = 0;
            boost::kick_redraw(self.game_hwnd);
        }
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
        let sb = self.smart_boost;
        // при перегрузе — приоритет и фон, а питание только если включено (тихий режим не ломаем)
        let want = boost::Want { prio: s.boost_prio || sb, background: s.boost_bg || sb, power: s.boost_power };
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
        let cap = if self.settings.fps_cap { Some(self.fps_cap_value()) } else { None };
        let cursor = if self.settings.rbx_cursor { self.cursor_image() } else { None };
        let tex = self.settings.tex.clone();
        std::thread::spawn(move || {
            let msg = boost::restart_roblox(game::installed_exe(), |exe| {
                game::apply(&rbx, exe);
                if let Some(c) = cap {
                    let _ = rbxset::set_fps_cap(c);
                }
                if let Some(img) = &cursor {
                    rbxset::set_cursor(img, &game::roblox_exes(exe));
                }
                reapply_tex(&tex);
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
            let roblox_closed = !g.is_roblox() && self.game.is_roblox();
            let became_game = g.pid != 0 && self.game.pid == 0;
            self.game = g;
            // свернуть себя, когда запускается игра (свёрнутое окно не рисуется вообще)
            if became_game && self.settings.boost_min && self.ticks > 30 {
                ShowWindow(self.hwnd, SW_MINIMIZE);
            }
            if became_roblox && self.settings.rbx != game::Rbx::default() {
                self.write_rbx(false);
            }
            if became_roblox && self.settings.gpu_high {
                self.apply_gpu();
            }
            if became_game && self.settings.boost_mem {
                let pid = self.game.pid;
                let n = boost::trim_background(Some(pid));
                self.boost_msg = format!("✓ Выгрузил из памяти {n} фоновых программ — игре просторнее.");
            }
            if roblox_closed {
                self.reapply_roblox_files();
            }
            self.refresh_rbx_live();
            self.invalidate();
        }
        // оружие по колесу: «игра в фокусе» — значит можно переключать оружие
        let active = self.game.pid != 0 && filter::allowed() && self.game_pid_foreground();
        weapons::GAME_ACTIVE.store(active, Relaxed);
        self.game_hwnd = if self.game.pid != 0 { boost::main_window(self.game.pid) } else { null_mut() };
        self.run_boost();
    }

    /// Окно игры сейчас активно (а не наш автокликер и не рабочий стол).
    fn game_pid_foreground(&self) -> bool {
        let fg = unsafe { GetForegroundWindow() };
        if fg.is_null() {
            return false;
        }
        if fg == self.hwnd {
            return false;
        }
        if self.game_hwnd != null_mut() {
            return fg == self.game_hwnd;
        }
        if self.game.pid == 0 {
            return false;
        }
        let mut pid: u32 = 0;
        unsafe { GetWindowThreadProcessId(fg, &mut pid) };
        pid == self.game.pid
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
        self.scale_rbx_images();
        self.place_edit();
        self.refresh_indicator();
        self.invalidate();
    }

    /// Текст поверх фото-фона: тёмная тень 1px + светлые буквы — читается на любом участке картинки.
    unsafe fn text_photo(&self, hdc: HDC, s: &str, r: &RECT, font: HFONT, color: u32, flags: u32) {
        let o = self.s(1).max(1);
        let sh = rect(r.left + o, r.top + o, r.right + o, r.bottom + o);
        text(hdc, s, &sh, font, rgb(24, 16, 36), flags);
        text(hdc, s, r, font, color, flags);
    }

    // ---------- рисование ----------
    unsafe fn paint(&mut self, hdc: HDC) {
        trace(&format!("paint tab={} view={}", self.tab, self.ai_view));
        let mut cr: RECT = std::mem::zeroed();
        GetClientRect(self.hwnd, &mut cr);
        let (cw, ch) = (cr.right.max(1), cr.bottom.max(1));

        if self.texture.is_empty() || self.tex_size != (cw, ch) {
            let panel = (self.s(8), self.s(10), self.s(self.sb() + 8), ch - self.s(10));
            self.texture = background_texture(cw, ch, panel);
            self.tex_size = (cw, ch);
        }

        // буфер — DIB, чтобы поверх GDI рисовать свечения и картинки прямо в пикселях
        let mem = CreateCompatibleDC(hdc);
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = cw;
        bi.bmiHeader.biHeight = -ch;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut core::ffi::c_void = null_mut();
        let bmp = CreateDIBSection(hdc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bmp.is_null() || bits.is_null() {
            DeleteDC(mem);
            return;
        }
        let old = SelectObject(mem, bmp);
        let n = (cw * ch) as usize;
        let buf = std::slice::from_raw_parts_mut(bits as *mut u32, n);
        buf.copy_from_slice(&self.texture[..n]);

        self.glows.borrow_mut().clear();
        self.draw(mem, cw);
        GdiFlush();
        {
            let mut px = Px { p: buf, w: cw, h: ch };
            for (r, rad, c, k) in self.glows.borrow().iter() {
                px.glow(r, *rad, *c, *k, Some(&self.texture));
            }
            self.draw_images(&mut px);
        }

        BitBlt(hdc, 0, 0, cw, ch, mem, 0, 0, SRCCOPY);
        SelectObject(mem, old);
        DeleteObject(bmp);
        DeleteDC(mem);
    }

    unsafe fn label(&self, hdc: HDC, txt: &str, y: i32) {
        let r = self.row(y, 16);
        let o = self.s(1).max(1);
        let sh = rect(r.left + o, r.top + o, r.right + o, r.bottom + o);
        text_ex(hdc, txt, &sh, self.fonts.label, rgb(24, 16, 36), DT_LEFT | DT_SINGLELINE | DT_VCENTER, self.s(2).max(1));
        text_ex(hdc, txt, &r, self.fonts.label, KRAFT_INK(), DT_LEFT | DT_SINGLELINE | DT_VCENTER, self.s(2).max(1));
        // точечная линия до правого края
        let tw = text_width(hdc, txt, self.fonts.label) + txt.chars().count() as i32 * self.s(2).max(1);
        hline_dotted(hdc, r.left + tw + self.s(8), r.right, (r.top + r.bottom) / 2 + self.s(1), LINE(), self.s(3));
    }

    unsafe fn option(&self, hdc: HDC, id: u32, r: &RECT, txt: &str, selected: bool, f: HFONT) {
        let hov = self.hover == id;
        let (bg, fg, sh) = if selected {
            (SEL(), SEL_TEXT(), self.s(2))
        } else if hov {
            (CARD_HOVER(), INK(), self.s(2))
        } else {
            (CARD(), INK(), self.s(2))
        };
        card(hdc, r, bg, if selected { SEL() } else { INK3() }, sh);
        text(hdc, txt, r, f, fg, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        if selected {
            self.glow(r, 8, GLOW(), if dark() { 0.22 } else { 0.12 });
        }
    }

    /// Запомнить свечение вокруг прямоугольника (рисуется после всего, только на фоне-бумаге).
    fn glow(&self, r: &RECT, rad: i32, c: u32, k: f32) {
        self.glows.borrow_mut().push((*r, self.s(rad), c, k));
    }

    /// Картинки поверх GDI: аватарка, иконка игры, пример прицела.
    unsafe fn draw_images(&self, px: &mut Px) {
        if self.rbx_card() {
            let g = self.side_game_rect();
            if let Some(a) = &self.avatar_px {
                px.image(a, g.left + self.s(9), g.top + self.s(6), true);
            }
            if self.rbx.in_game {
                if let Some(i) = &self.icon_px {
                    px.image(i, g.left + self.s(10), g.top + self.s(56), false);
                }
            }
        }
        if self.tab == TAB_RBX {
            let c = self.rbx_prof_card();
            if let Some(a) = &self.avatar_full_px {
                px.image(a, c.left + self.s(10), c.top + self.s(10), false);
            }
            if self.rbx.in_game {
                let g = self.rbx_game_card();
                if let Some(t) = &self.thumb_px {
                    px.image(t, g.left + self.s(10), g.top + self.s(10), false);
                } else if let Some(i) = &self.rbx.icon {
                    let big = i.fit(self.s(120), self.s(120));
                    px.image(&big, g.left + self.s(10) + (self.s(272) - big.w) / 2, g.top + self.s(10) + (self.s(153) - big.h) / 2, false);
                }
                let sc = self.rbx_server_card();
                let lx = sc.left + self.s(14);
                let rx = sc.right - self.s(12);
                let pitch = self.s(46);
                let fit = ((rx - lx) / pitch).max(1) as usize;
                let show = if self.faces_px.len() > fit { fit - 1 } else { self.faces_px.len() };
                for (k, face) in self.faces_px.iter().take(show).enumerate() {
                    px.image(face, lx + k as i32 * pitch, sc.top + self.s(56), true);
                }
            }
        }
        if self.tab == TAB_GFX {
            self.draw_tex_images(px);
        }
        if self.tab == TAB_WEAPONS {
            // большой живой предпросмотр круга (такой же, как в игре слева внизу)
            let slots = weapons::SLOTS.load(Relaxed).clamp(weapons::SLOT_MIN, weapons::SLOT_MAX);
            let sel = weapons::SELECTED.load(Relaxed).min(slots - 1);
            let mut icons = [0u8; 9];
            for i in 0..9 {
                icons[i] = weapons::ICONS[i].load(Relaxed).min((weapons::WEAPON_COUNT - 1) as u8);
            }
            let img = weapons::render(1.0, slots, sel, &icons);
            px.image(&img, self.cr() - img.w, self.s(94), false);
            // иконки в ячейках
            for i in 0..slots as usize {
                let r = self.wg_cell_rect(i);
                let side = (r.bottom - r.top) - self.s(26);
                let icon = weapons::render_icon(side, icons[i], i as u8 != sel);
                let x = (r.left + r.right - icon.w) / 2;
                px.image(&icon, x, r.top + self.s(6), false);
            }
        }
        if self.tab == TAB_XHAIR && self.settings.xh.style != 0 {
            let pr = self.xprev_rect();
            let img = xhair::render(&self.settings.xh, self.scale, self.xh_img.as_ref());
            if img.w > 0 {
                let img = if img.w > pr.right - pr.left - self.s(10) || img.h > pr.bottom - pr.top - self.s(10) {
                    img.fit(pr.right - pr.left - self.s(10), pr.bottom - pr.top - self.s(10))
                } else {
                    img
                };
                let x = (pr.left + pr.right) / 2 - img.w / 2;
                let y = (pr.top + pr.bottom) / 2 - img.h / 2;
                px.image(&img, x, y, false);
            }
        }
    }

    unsafe fn checkbox(&self, hdc: HDC, id: u32, r: &RECT, txt: &str, on: bool) {
        let bs = self.s(18);
        let by = r.top + (r.bottom - r.top - bs) / 2;
        let bx = rect(r.left, by, r.left + bs, by + bs);
        card(hdc, &bx, if self.hover == id { CARD_HOVER() } else { CARD() }, INK(), 0);
        if on {
            check_mark(hdc, &bx, INK(), self.s(2).max(2));
        }
        let tr = rect(r.left + bs + self.s(10), r.top, r.right, r.bottom);
        self.text_photo(hdc, txt, &tr, self.fonts.body, KRAFT_INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
    }

    unsafe fn note(&self, hdc: HDC, txt: &str, y: i32, h: i32) {
        let r = self.row(y, h);
        self.text_photo(hdc, txt, &r, self.fonts.small, KRAFT_SUB(), DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
    }

    /// Боковая панель: стеклянные кнопки-иконки (названия — плашкой при наведении),
    /// карточка игры и круглая кнопка сворачивания на границе панели.
    unsafe fn draw_tabs(&self, hdc: HDC) {
        let f = &self.fonts;
        let compact = self.side_compact;
        let sb_px = self.s(self.sb());
        for (i, (name, _cap)) in TAB_NAMES.iter().enumerate() {
            let r = self.tab_rect(i);
            let id = TAB0 + i as u32;
            let sel = self.tab as usize == i;
            let hov = self.hover == id;
            let fg = if sel { SEL_TEXT() } else { INK() };
            if compact {
                if sel {
                    card(hdc, &r, SEL(), SEL(), 0);
                    self.glow(&r, 9, GLOW(), 0.5);
                } else if hov {
                    card(hdc, &r, CARD_HOVER(), INK3(), 0);
                } else {
                    card(hdc, &r, CARD(), LINE(), 0);
                }
                let cx = (r.left + r.right) / 2;
                let cy = (r.top + r.bottom) / 2;
                self.tab_icon(hdc, i, cx, cy, self.s(15), fg);
            } else {
                if sel {
                    card(hdc, &r, SEL(), SEL(), 0);
                    self.glow(&r, 12, GLOW(), 0.42);
                } else if hov {
                    card(hdc, &r, CARD_HOVER(), INK3(), 0);
                } else {
                    card(hdc, &r, CARD(), LINE(), 0);
                }
                let icx = r.left + self.s(17);
                let icy = (r.top + r.bottom) / 2;
                self.tab_icon(hdc, i, icx, icy, self.s(16), fg);
                let t = rect(r.left + self.s(33), r.top, r.right - self.s(8), r.bottom);
                text(hdc, name, &t, f.body_b, fg, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            }
        }

        // карточка «какая игра запущена»
        let gr = self.side_game_rect();
        if self.rbx_card() {
            if compact {
                self.draw_rbx_avatar(hdc, &gr);
            } else {
                self.draw_rbx_card(hdc, &gr);
            }
        } else if compact {
            let found = !self.game.name.is_empty();
            let cy = (gr.top + gr.bottom) / 2;
            disc(hdc, sb_px / 2, cy, self.s(6), if found { GREEN } else { LINE() }, if found { rgb(25, 80, 40) } else { INK3() });
        } else {
            self.draw_game_line(hdc, &gr);
        }

        // круглая кнопка сворачивания на правой границе панели, внизу (как в референсе)
        let cr = self.side_collapse_rect();
        let hov = self.hover == SIDETAB;
        if hov {
            card(hdc, &cr, SEL(), SEL(), 0);
            self.glow(&cr, 10, GLOW(), 0.45);
        } else {
            card(hdc, &cr, CARD(), LINE(), 0);
        }
        let ccx = (cr.left + cr.right) / 2;
        let ccy = (cr.top + cr.bottom) / 2;
        let d = self.s(4);
        let dir: i32 = if self.side_compact { -1 } else { 1 };
        let pen = CreatePen(PS_SOLID, self.s(2).max(2), if hov { SEL_TEXT() } else { INK() });
        let op = SelectObject(hdc, pen);
        SetBkMode(hdc, TRANSPARENT as _);
        let pts = [
            POINT { x: ccx + dir * d, y: ccy - d },
            POINT { x: ccx - dir * d, y: ccy },
            POINT { x: ccx + dir * d, y: ccy + d },
        ];
        Polyline(hdc, pts.as_ptr(), 3);
        SelectObject(hdc, op);
        DeleteObject(pen);
    }

    /// Иконка вкладки (GDI), рисуется в квадрате size×size с центром (cx, cy).
    unsafe fn tab_icon(&self, hdc: HDC, idx: usize, cx: i32, cy: i32, size: i32, color: u32) {
        let u = |v: i32| (v as f32 * size as f32 / 20.0).round() as i32; // 20 — условная единица
        let pen = CreatePen(PS_SOLID, self.s(2).max(2), color);
        let op = SelectObject(hdc, pen);
        let brush_null = GetStockObject(NULL_BRUSH);
        let ob = SelectObject(hdc, brush_null);
        SetBkMode(hdc, TRANSPARENT as _);
        let seg = |x1: i32, y1: i32, x2: i32, y2: i32| {
            MoveToEx(hdc, cx + x1, cy + y1, null_mut());
            LineTo(hdc, cx + x2, cy + y2);
        };
        let ring = |r: i32| {
            Ellipse(hdc, cx - r, cy - r, cx + r + 1, cy + r + 1);
        };
        match idx {
            0 => {
                // мышь: скруглённый корпус + разделитель колёс
                RoundRect(hdc, cx - u(6), cy - u(9), cx + u(6) + 1, cy + u(9) + 1, u(9), u(9));
                seg(0, -u(9), 0, -u(2));
                seg(-u(6), -u(2), u(6), -u(2));
            }
            1 => {
                // лупа
                Ellipse(hdc, cx - u(8), cy - u(8), cx + u(2), cy + u(2));
                seg(u(1), u(1), u(9), u(9));
            }
            2 => {
                // мишень / «где»
                ring(u(8));
                ring(u(4));
                let b = CreateSolidBrush(color);
                let ob2 = SelectObject(hdc, b);
                Ellipse(hdc, cx - u(1), cy - u(1), cx + u(2), cy + u(2));
                SelectObject(hdc, ob2);
                DeleteObject(b);
            }
            3 => {
                // картинка: рамка, гора, солнце
                Rectangle(hdc, cx - u(9), cy - u(7), cx + u(9) + 1, cy + u(7) + 1);
                let pts = [
                    POINT { x: cx - u(9), y: cy + u(3) },
                    POINT { x: cx - u(2), y: cy - u(3) },
                    POINT { x: cx + u(2), y: cy + u(1) },
                    POINT { x: cx + u(5), y: cy - u(2) },
                    POINT { x: cx + u(9), y: cy + u(3) },
                ];
                Polyline(hdc, pts.as_ptr(), 5);
                let b = CreateSolidBrush(color);
                let ob2 = SelectObject(hdc, b);
                Ellipse(hdc, cx + u(3), cy - u(5), cx + u(6), cy - u(2));
                SelectObject(hdc, ob2);
                DeleteObject(b);
            }
            4 => {
                // спидометр «FPS»
                let r = u(8);
                Arc(hdc, cx - r, cy - r, cx + r + 1, cy + r + 1, cx + r, cy, cx - r, cy);
                seg(0, 0, u(4), -u(5));
                let b = CreateSolidBrush(color);
                let ob2 = SelectObject(hdc, b);
                Ellipse(hdc, cx - u(1), cy - u(1), cx + u(2), cy + u(2));
                SelectObject(hdc, ob2);
                DeleteObject(b);
            }
            5 => {
                // прицел: круг и риски
                ring(u(7));
                seg(0, -u(10), 0, -u(4));
                seg(0, u(4), 0, u(10));
                seg(-u(10), 0, -u(4), 0);
                seg(u(4), 0, u(10), 0);
            }
            6 => {
                // «умная» искра (4-конечная звезда)
                let pts = [
                    POINT { x: cx, y: cy - u(10) },
                    POINT { x: cx + u(2), y: cy - u(2) },
                    POINT { x: cx + u(10), y: cy },
                    POINT { x: cx + u(2), y: cy + u(2) },
                    POINT { x: cx, y: cy + u(10) },
                    POINT { x: cx - u(2), y: cy + u(2) },
                    POINT { x: cx - u(10), y: cy },
                    POINT { x: cx - u(2), y: cy - u(2) },
                ];
                let b = CreateSolidBrush(color);
                let ob2 = SelectObject(hdc, b);
                Polygon(hdc, pts.as_ptr(), 8);
                SelectObject(hdc, ob2);
                DeleteObject(b);
            }
            7 => {
                // робот «ИИ»
                RoundRect(hdc, cx - u(7), cy - u(6), cx + u(7) + 1, cy + u(7) + 1, u(4), u(4));
                seg(0, -u(10), 0, -u(6));
                let b = CreateSolidBrush(color);
                let ob2 = SelectObject(hdc, b);
                Ellipse(hdc, cx - u(1), cy - u(12), cx + u(2), cy - u(9));
                Ellipse(hdc, cx - u(4), cy - u(1) , cx - u(1), cy + u(2));
                Ellipse(hdc, cx + u(2), cy - u(1), cx + u(5), cy + u(2));
                SelectObject(hdc, ob2);
                DeleteObject(b);
            }
            8 => {
                // пистолет (силуэт)
                let pts = [
                    POINT { x: cx - u(9), y: cy - u(4) },
                    POINT { x: cx + u(9), y: cy - u(4) },
                    POINT { x: cx + u(9), y: cy - u(1) },
                    POINT { x: cx + u(1), y: cy - u(1) },
                    POINT { x: cx,        y: cy + u(9) },
                    POINT { x: cx - u(4), y: cy + u(9) },
                    POINT { x: cx - u(3), y: cy - u(1) },
                    POINT { x: cx - u(9), y: cy - u(1) },
                ];
                let b = CreateSolidBrush(color);
                let ob2 = SelectObject(hdc, b);
                Polygon(hdc, pts.as_ptr(), 8);
                SelectObject(hdc, ob2);
                DeleteObject(b);
            }
            9 => {
                // щит «безопасность»
                let pts = [
                    POINT { x: cx, y: cy - u(9) },
                    POINT { x: cx + u(8), y: cy - u(6) },
                    POINT { x: cx + u(8), y: cy + u(1) },
                    POINT { x: cx, y: cy + u(10) },
                    POINT { x: cx - u(8), y: cy + u(1) },
                    POINT { x: cx - u(8), y: cy - u(6) },
                ];
                Polygon(hdc, pts.as_ptr(), 6);
                let pts2 = [
                    POINT { x: cx - u(4), y: cy },
                    POINT { x: cx - u(1), y: cy + u(4) },
                    POINT { x: cx + u(5), y: cy - u(4) },
                ];
                Polyline(hdc, pts2.as_ptr(), 3);
            }
            _ => {}
        }
        SelectObject(hdc, op);
        SelectObject(hdc, ob);
        DeleteObject(pen);
    }

    /// Аватарка Roblox кружком (компактный режим боковой панели).
    unsafe fn draw_rbx_avatar(&self, hdc: HDC, gr: &RECT) {
        let i = &self.rbx;
        let cx = (gr.left + gr.right) / 2;
        let cy = (gr.top + gr.bottom) / 2;
        let rad = (gr.right - gr.left) / 2 - self.s(1);
        disc(hdc, cx, cy, rad + self.s(1), CARD_HOVER(), if i.in_game { GREEN } else { LINE() });
        if self.avatar_px.is_none() {
            let ch: String = i.display.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "R".into());
            let r = rect(cx - rad, cy - rad, cx + rad, cy + rad);
            text(hdc, &ch, &r, self.fonts.body_b, INK2(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
    }

    /// Карточка Roblox: аватарка + ник (→ профиль), иконка игры + название и онлайн (→ страница игры).
    unsafe fn draw_rbx_card(&self, hdc: HDC, gr: &RECT) {
        let f = &self.fonts;
        let i = &self.rbx;
        let hp = self.hover == RBXPROF;
        let hg = self.hover == RBXGAME;
        card(hdc, gr, CARD(), if hp || hg { INK3() } else { LINE() }, self.s(2));
        if hp {
            fill(hdc, &rect(gr.left + 1, gr.top + 1, gr.right - 1, gr.top + self.s(50)), CARD_HOVER());
        }
        if hg {
            fill(hdc, &rect(gr.left + 1, gr.top + self.s(51), gr.right - 1, gr.bottom - 1), CARD_HOVER());
        }
        let open = self.tab == TAB_RBX;
        self.glow(gr, if open { 16 } else { 12 }, if i.in_game { GREEN } else { GLOW() }, if open { 0.45 } else if dark() { 0.30 } else { 0.16 });
        // аватарка: кружок-подложка (картинка рисуется потом поверх)
        let ax = gr.left + self.s(9);
        let ay = gr.top + self.s(6);
        let ad = self.s(38);
        disc(hdc, ax + ad / 2, ay + ad / 2, ad / 2 + self.s(1), CARD_HOVER(), if i.in_game { GREEN } else { LINE() });
        if self.avatar_px.is_none() {
            let r = rect(ax, ay, ax + ad, ay + ad);
            let ch: String = i.display.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "R".into());
            text(hdc, &ch, &r, f.body_b, INK2(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
        let tx = ax + ad + self.s(9);
        let name = if !i.display.is_empty() {
            i.display.clone()
        } else if i.user_id != 0 {
            "Профиль Roblox".to_string()
        } else {
            "Roblox".to_string()
        };
        text(hdc, &name, &rect(tx, gr.top + self.s(5), gr.right - self.s(6), gr.top + self.s(25)), f.body_b, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        let sub = if i.user_id == 0 {
            "профиль не найден".to_string()
        } else if i.user_name.is_empty() {
            "открыть профиль ›".to_string()
        } else {
            format!("@{} · профиль ›", i.user_name)
        };
        text(hdc, &sub, &rect(tx, gr.top + self.s(25), gr.right - self.s(6), gr.top + self.s(43)), f.small, if hp { INK() } else { INK2() }, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        hline_dotted(hdc, gr.left + self.s(8), gr.right - self.s(8), gr.top + self.s(50), LINE(), self.s(3));
        // игра
        let gx = gr.left + self.s(10);
        let gy = gr.top + self.s(56);
        let gd = self.s(30);
        if i.in_game {
            if self.icon_px.is_none() {
                card(hdc, &rect(gx, gy, gx + gd, gy + gd), CARD_HOVER(), LINE(), 0);
                text(hdc, "▶", &rect(gx, gy, gx + gd, gy + gd), f.small, INK2(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            }
            let tx = gx + gd + self.s(8);
            let gname = if i.game_name.is_empty() { "Загружаю игру…".to_string() } else { i.game_name.clone() };
            text(hdc, &gname, &rect(tx, gy - self.s(3), gr.right - self.s(6), gy + self.s(15)), f.body_b, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            let online = if i.playing > 0 {
                format!("{} {} · открыть ›", group(i.playing), plural(i.playing, "играет", "играют", "играют"))
            } else {
                "открыть игру ›".to_string()
            };
            text(hdc, &online, &rect(tx, gy + self.s(15), gr.right - self.s(6), gy + self.s(32)), f.small, if hg { INK() } else { INK2() }, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        } else {
            disc(hdc, gx + self.s(6), gy + gd / 2, self.s(5), GREEN, rgb(25, 80, 40));
            text(hdc, "Roblox открыт · в меню", &rect(gx + self.s(18), gy, gr.right - self.s(6), gy + gd), f.small, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        }
    }

    /// Обычная строка «Игра: …» (пунктирная рамка).
    unsafe fn draw_game_line(&self, hdc: HDC, gr: &RECT) {
        let f = &self.fonts;
        let gr = *gr;
        dashed(hdc, &gr, LINE());
        let found = !self.game.name.is_empty();
        let cy = (gr.top + gr.bottom) / 2;
        let (dc, db) = if found { (GREEN, rgb(25, 80, 40)) } else { (LINE(), INK3()) };
        disc(hdc, gr.left + self.s(16), cy, self.s(6), dc, db);
        let tr = rect(gr.left + self.s(30), gr.top, gr.right - self.s(6), gr.bottom);
        let (t, col) = if found { (format!("Игра: {}", self.game.name), INK()) } else { ("Игра не запущена".to_string(), INK2()) };
        text(hdc, &t, &tr, f.body_b, col, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
    }

    unsafe fn draw_clicker(&self, hdc: HDC, hk: &str) {
        let f = &self.fonts;
        self.label(hdc, "ИНТЕРВАЛ МЕЖДУ КЛИКАМИ", 96);
        let fr = self.field_rect();
        card(hdc, &fr, CARD(), INK(), self.s(3));
        let unit = rect(fr.right - self.s(64), fr.top, fr.right - self.s(14), fr.bottom);
        text(hdc, "мс", &unit, f.body_b, INK2(), DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
        let cur = SHARED.interval_ms.load(Relaxed);
        // справа от поля — сколько это кликов в секунду
        let per = 1000.0 / cur.max(1) as f64;
        let rate = if per >= 10.0 { format!("{}", per.round() as u64) } else { format!("{:.1}", per).replace('.', ",") };
        let gc = SHARED.game_clicks.load(Relaxed);
        let turbo = SHARED.turbo.load(Relaxed);
        let cap = if turbo { 60.0 } else { 25.0 };
        let info = if gc && per > cap {
            format!(
                "≈ {rate} кликов в секунду по таймеру. С игровыми кликами — до ~{} в секунду{}.",
                cap as u32,
                if turbo { " (турбо)" } else { ": включи «Турбо» — будет до ~60" }
            )
        } else {
            format!("≈ {rate} кликов в секунду. Меньше число — быстрее.")
        };
        let ir = rect(fr.right + self.s(14), fr.top, self.cr(), fr.bottom);
        text(hdc, &info, &ir, f.small, INK2(), DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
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
            card(hdc, &kr, CARD_HOVER(), RED, self.s(2));
            let inner = rect(kr.left + self.s(4), kr.top + self.s(4), kr.right - self.s(4), kr.bottom - self.s(4));
            dashed(hdc, &inner, RED);
            text(hdc, "Нажмите клавишу…", &kr, f.body_b, RED, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        } else {
            let bg = if self.hover == KEYBOX { CARD_HOVER() } else { CARD() };
            card(hdc, &kr, bg, INK(), self.s(3));
            let kf = if hk.chars().count() > 7 { f.body_b } else { f.key };
            let tr = rect(kr.left, kr.top, kr.right, kr.bottom - self.s(8));
            text(hdc, hk, &tr, kf, INK(), DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            let cap = rect(kr.left, kr.bottom - self.s(15), kr.right, kr.bottom - self.s(2));
            text(hdc, "нажми, чтобы сменить", &cap, f.small, INK3(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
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
        text(hdc, &hint, &hr, f.small, INK2(), DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);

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
            dashed(hdc, &r, LINE());
            text(hdc, "Кликать, пока зажата ЛКМ", &r, f.body, INK2(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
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
            gc,
        );
        if gc {
            self.checkbox(hdc, TURBO, &self.turbo_rect(), "Турбо: до ~60 кликов в секунду", SHARED.turbo.load(Relaxed));
        }
        let note = if gc {
            "Игровые клики — нажатие и отпускание с паузой, как живой палец: Roblox их точно видит (обычно до ~25/с). \
             «Турбо» — до ~60/с, но игре нужно 120+ FPS, иначе часть кликов склеится. Без игровых кликов 1 мс — до ~1000/с, \
             для игр это бесполезно. Процессор кликер не грузит."
        } else {
            "Без игровых кликов: 1 мс — до ~1000 кликов в секунду (для кликер-сайтов и программ). \
             Игры столько не принимают — для Roblox включи «Игровые клики». Процессор кликер не грузит."
        };
        self.note(hdc, note, 504, 64);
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
            dashed(hdc, &r, LINE());
            text(hdc, "Приближается весь экран целиком", &r, f.body, INK2(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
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
        card(hdc, &pr, if only { CARD() } else { CARD_OFF() }, if only { INK() } else { INK3() }, self.s(2));
        let cap = rect(pr.left + self.s(10), pr.top + self.s(3), pr.right - self.s(6), pr.top + self.s(18));
        text(hdc, "программа:", &cap, f.small, INK3(), DT_LEFT | DT_SINGLELINE | DT_VCENTER);
        let nr = rect(pr.left + self.s(10), pr.top + self.s(17), pr.right - self.s(6), pr.bottom - self.s(3));
        let (name, col) = if t.is_empty() {
            ("не выбрана".to_string(), if only { RED } else { INK3() })
        } else {
            (filter::target_label(), if only { INK() } else { INK2() })
        };
        text(hdc, &name, &nr, f.body_b, col, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);

        let kr = self.pick_rect();
        if self.picking {
            card(hdc, &kr, CARD_HOVER(), RED, self.s(2));
            let inner = rect(kr.left + self.s(3), kr.top + self.s(3), kr.right - self.s(3), kr.bottom - self.s(3));
            dashed(hdc, &inner, RED);
            text(hdc, "Отмена", &kr, f.body_b, RED, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        } else {
            let hov = self.hover == PICK;
            card(hdc, &kr, if hov { SEL_HOVER() } else { SEL() }, SEL(), self.s(2));
            text(hdc, "Выбрать…", &kr, f.body_b, SEL_TEXT(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
        let hint = if self.picking {
            "Теперь кликни по окну игры — программа запомнится. Этот клик в игру не попадёт."
        } else if only {
            "Клики и зум — только когда активно окно этой программы. В остальных окнах мышь как обычно."
        } else {
            "«Только в игре» — нажми «Выбрать…» и кликни по окну игры. В других окнах ЛКМ и ПКМ будут как обычно."
        };
        let hr = self.row(216, 44);
        text(hdc, hint, &hr, f.small, if self.picking { RED } else { INK2() }, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);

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

        self.note(
            hdc,
            "Кружок индикатора — в правом нижнем углу экрана. Включается и выключается кнопкой в шапке окна (рядом с темой). ",
            352,
            24,
        );
        self.note(
            hdc,
            "Кружок жёлтый — включено, но сейчас пауза (не та программа или виден курсор). В окне автокликера клики и зум не работают никогда.",
            380,
            50,
        );
    }

    /// Кнопка-действие (тёмная, как «Выбрать…»).
    unsafe fn action_btn(&self, hdc: HDC, id: u32, r: &RECT, txt: &str, accent: bool) {
        let hov = self.hover == id;
        let bg = match (accent, hov) {
            (true, false) => RED,
            (true, true) => RED_HOVER,
            (false, false) => SEL(),
            (false, true) => SEL_HOVER(),
        };
        card(hdc, r, bg, bg, self.s(2));
        if accent {
            self.glow(r, 10, RED, if dark() { 0.3 } else { 0.16 });
        }
        let fg = if accent { rgb(250, 244, 232) } else { SEL_TEXT() };
        text(hdc, txt, r, self.fonts.body_b, fg, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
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
            ("Фильтр Windows поверх всего экрана: видеокарта почти не замечает, FPS не падает.", INK2())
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
            text(hdc, name, &lr, f.body, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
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
            (self.restart_msg.clone(), if self.restart_msg.starts_with('✓') { GREEN } else { INK2() })
        } else if let Some((ok, t)) = &self.rbx_live {
            (t.clone(), if *ok { GREEN } else { RED })
        } else if self.rbx_status.is_empty() {
            (
                "Применяются после перезапуска Roblox — красная кнопка сделает это сама. FPS выше 60 — в настройках самого Roblox."
                    .to_string(),
                INK2(),
            )
        } else {
            (self.rbx_status.clone(), INK2())
        };
        text(hdc, &st, &self.row(450, 36), f.small, col, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);

        // ----- свои текстуры и звуки (отдельная страница) -----
        self.label(hdc, "ТЕКСТУРЫ И ЗВУКИ ROBLOX · ФАЙЛЫ НА ТВОЁМ ПК, НЕ ОВЕРЛЕЙ", 494);
        self.action_btn(hdc, TEXOPEN, &self.texopen_rect(), "Текстуры и звуки  →", false);
        let n = self.settings.tex.len();
        let sum = if n == 0 {
            "Пластик, металл, дерево, бетон, кирпич, небо и звуки — с предпросмотром.".to_string()
        } else {
            let list: Vec<String> = self
                .settings
                .tex
                .iter()
                .map(|(id, src)| {
                    let what = if src == rbxtex::MUTE { "без звука".to_string() } else { rbxtex::source_name(src) };
                    format!("{} → {what}", Self::tex_name(id))
                })
                .collect();
            format!("Сейчас: {}", list.join(" · "))
        };
        let o = self.texopen_rect();
        let sr = rect(o.right + self.s(14) + self.s(5 * 46), o.top - self.s(2), self.cr(), o.bottom + self.s(2));
        text(hdc, &sum, &sr, f.small, INK2(), DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
        self.note(
            hdc,
            "Видишь только ты: программа меняет файлы в папке Roblox на твоём ПК, как моды Bloxstrap. «Вернуть всё как было» вернёт родное.",
            572,
            36,
        );
    }

    /// Страница «Текстуры и звуки» (на вкладке «Графика»).
    unsafe fn draw_tex_page(&self, hdc: HDC) {
        let f = &self.fonts;
        self.label(hdc, "ТЕКСТУРЫ ROBLOX · ЧТО МЕНЯЕМ", 96);
        self.action_btn(hdc, TEXBACK, &self.texback_rect(), "← Назад к графике", false);
        let Some((imgs, snds, _)) = &self.tex_scan else {
            text(hdc, "Ищу Roblox на этом ПК…", &self.row(130, 24), f.body, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            return;
        };
        if imgs.is_empty() && snds.is_empty() {
            self.note(
                hdc,
                "Roblox не найден на этом ПК. Установи его с roblox.com (или через Bloxstrap — он не обязателен) и запусти хоть раз, потом открой эту страницу снова.",
                130,
                50,
            );
            return;
        }
        for (i, id) in imgs.iter().take(8).enumerate() {
            let n = Self::tex_name(id);
            let t = if self.tex_src(id).is_some() { format!("{n} ✓") } else { n.to_string() };
            self.option(hdc, TEXMAT0 + i as u32, &self.texmat_rect(i), &t, self.tex_target == *id, f.small);
        }
        self.option(hdc, RBXREPORT, &self.texrep_rect(), "Отчёт: что в файлах", false, f.small);
        if let Some(w) = self.tex_warn() {
            let fr = self.texfix_rect();
            text(hdc, &w, &rect(self.cl(), fr.top, fr.left - self.s(8), fr.bottom), f.small, RED, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            self.action_btn(hdc, TEXFIX, &fr, "Включить текстуры (Сред)", true);
        } else {
            let hint = rbxtex::target(self.tex_target).map(|t| t.hint).unwrap_or("");
            if !hint.is_empty() {
                text(hdc, hint, &self.row(160, 20), f.small, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            }
        }
        if !imgs.is_empty() {
            let cur = self.tex_pat_of(self.tex_target);
            for i in 0..8 {
                let r = self.texpat_rect(i);
                let sel = cur == i;
                let hov = self.hover == TEXPAT0 + i as u32;
                let (bg, border) = if sel { (SEL(), SEL()) } else if hov { (CARD_HOVER(), INK3()) } else { (CARD(), LINE()) };
                card(hdc, &r, bg, border, self.s(2));
                if sel {
                    self.glow(&r, 8, GLOW(), if dark() { 0.22 } else { 0.12 });
                }
                let ir = self.tile_img_rect(i);
                let has = self.tile_key(i).map(|k| k.starts_with("p:") || (k.starts_with("o:") && self.has_orig()) || k.starts_with("f:")).unwrap_or(false);
                if !has {
                    fill(hdc, &ir, if dark() { rgb(40, 40, 44) } else { rgb(225, 220, 208) });
                    let t = if i == 7 { "+" } else { "?" };
                    text(hdc, t, &ir, f.title, INK2(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                }
                let name = match i {
                    0 => "Родная",
                    7 => "Своя…",
                    _ => rbxtex::PRESETS[i - 1].1,
                };
                let cr = rect(r.left + self.s(2), r.bottom - self.s(24), r.right - self.s(2), r.bottom - self.s(4));
                text(hdc, name, &cr, f.small, if sel { SEL_TEXT() } else { INK() }, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            }
        }
        let (tm, tc) = self.msg_color(&self.tex_msg, "Нажми на узор — сразу поставится. Видишь только ты. Графика в Roblox — от 3 и выше, иначе текстуры не видны.");
        text(hdc, &tm, &self.row(294, 34), f.small, tc, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);

        self.label(hdc, "ЗВУКИ ПЕРСОНАЖА · В ИГРАХ СО СТАНДАРТНЫМИ ЗВУКАМИ", 340);
        if snds.is_empty() {
            text(hdc, "В этой версии Roblox звуков персонажа на ПК нет.", &self.row(364, 24), f.small, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        }
        for (row, id) in snds.iter().take(6).enumerate() {
            text(hdc, Self::tex_name(id), &self.snd_name_rect(row), f.body, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            let cur = match self.tex_src(id) {
                None => 0,
                Some(s) if s == rbxtex::MUTE => 1,
                Some(_) => 2,
            };
            for (opt, t) in ["Родной", "Без звука", "Свой файл…"].iter().enumerate() {
                self.option(hdc, SND0 + (row * 3 + opt) as u32, &self.snd_rect(row, opt), t, cur == opt, f.small);
            }
        }
        let (sm, sc) = self.msg_color(&self.snd_msg, "Свой звук — файл MP3, OGG или WAV (до 8 МБ). Слышишь только ты.");
        text(hdc, &sm, &self.row(470, 34), f.small, sc, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
        self.note(
            hdc,
            "Это не оверлей и не мод клиента: меняются файлы в папке Roblox на твоём ПК (как паки текстур и моды Bloxstrap), бана нет. \
             Меняется только стандартный материал. Свои текстуры автора игры (MaterialVariant, SurfaceAppearance, Decal) и своё небо игры \
             не меняются — в таких играх (много шутеров) разницу видно меньше. После замены Roblox нужно закрыть полностью и открыть снова.",
            512,
            72,
        );
    }

    /// Почему текстуры могут быть не видны в игре (графика на минимуме).
    fn tex_warn(&self) -> Option<String> {
        let q = TEX_Q.load(Relaxed);
        if self.settings.rbx.quality == 1 {
            Some("Графика «Мин» (или «Максимум FPS») — на минимуме Roblox вообще не рисует текстуры!".into())
        } else if self.settings.rbx.quality == 0 && (1..=3).contains(&q) {
            Some(format!("В Roblox графика {q} из 10 — на такой Roblox не рисует текстуры материалов!"))
        } else {
            None
        }
    }

    fn has_orig(&self) -> bool {
        self.tex_scan.as_ref().map(|(_, _, pv)| pv.iter().any(|(i, _)| *i == self.tex_target)).unwrap_or(false)
    }

    fn msg_color(&self, msg: &str, default: &str) -> (String, u32) {
        if msg.is_empty() {
            return (default.to_string(), INK2());
        }
        let c = if msg.starts_with('✓') {
            GREEN
        } else if msg.starts_with("Не ") {
            RED
        } else {
            INK2()
        };
        (msg.to_string(), c)
    }

    /// Картинки страницы текстур и полоски-примера на «Графике».
    unsafe fn draw_tex_images(&self, px: &mut Px) {
        if self.gfx_view == 1 {
            if self.tex_scan.as_ref().map(|(i, _, _)| i.is_empty()).unwrap_or(true) {
                return;
            }
            for i in 0..8 {
                let ir = self.tile_img_rect(i);
                let side = ir.right - ir.left;
                if let Some(k) = self.tile_key(i) {
                    if let Some(img) = self.tile(&k, side) {
                        px.image(&img, ir.left, ir.top, false);
                    }
                }
            }
        } else {
            // полоска узоров рядом с кнопкой — сразу видно, что это
            let o = self.texopen_rect();
            let side = self.s(40);
            for (k, (p, _)) in rbxtex::PRESETS.iter().take(5).enumerate() {
                if let Some(img) = self.tile(&format!("p:{p}"), side) {
                    px.image(&img, o.right + self.s(14) + k as i32 * self.s(46), o.top + self.s(3), false);
                }
            }
        }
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
        let mc = if self.restart_msg.starts_with('✓') { rgb(140, 245, 175) } else { KRAFT_INK() };
        let ur = self.undo_rect();
        let mr = rect(rr.right + self.s(14), rr.top - self.s(2), ur.left - self.s(14), rr.bottom + self.s(4));
        self.text_photo(hdc, &msg, &mr, f.small, mc, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
        self.action_btn(hdc, UNDO, &ur, "↺ Вернуть всё как было", false);

        self.label(hdc, "УСКОРЕНИЕ, ПОКА ИГРАЕШЬ · ВСЁ ВОЗВРАЩАЕТСЯ САМО", 176);
        let s = &self.settings;
        let cap_note = format!(
            "Как «Esc → Настройки → Частота кадров» в самом Roblox: до {} FPS вместо 60. Ставится, пока Roblox закрыт.",
            self.fps_cap_value()
        );
        let rows: [(u32, &str, bool, &str); 10] = [
            (BPRIO, "Высокий приоритет игре", s.boost_prio, "Процессор — игре в первую очередь, пока её окно активно."),
            (
                BBG,
                "Притормозить фоновые программы",
                s.boost_bg,
                "Браузеры, лаунчеры, облака — низкий приоритет, пока ты в игре. Discord не трогаем.",
            ),
            (
                BPOWER,
                "Питание «Высокая производительность»",
                s.boost_power,
                "Больше FPS, но кулеры громче. Сними галочку — будет тише. После игры схема вернётся сама.",
            ),
            (
                BGPU,
                "Roblox — на мощной видеокарте",
                s.gpu_high,
                "Для ноутбуков с двумя видеокартами: как «Параметры → Дисплей → Графика → Высокая».",
            ),
            (
                BDVR,
                "Выключить фоновую запись Xbox Game Bar",
                s.dvr_off,
                "Запись «последних 30 секунд» ест FPS. Снимешь галочку — вернём как было.",
            ),
            (BFPS, "Снять лимит 60 FPS в Roblox", s.fps_cap, cap_note.as_str()),
            (
                BGM,
                "Игровой режим Windows",
                s.game_mode,
                "Windows отдаёт игре больше ресурсов и не ставит обновления во время игры.",
            ),
            (
                BWHITE,
                "Чинить белый экран после сворачивания",
                s.fix_white,
                "Развернул Roblox из панели задач — окно игры само перерисуется, без белого экрана.",
            ),
            (
                BMIN,
                "Сворачивать автокликер, когда запускается игра",
                s.boost_min,
                "Свёрнутое окно не рисуется — ноль нагрузки. Клавиша, клики и зум работают.",
            ),
            (
                BMEM,
                "Держать память чистой (выгружать фоновые программы)",
                s.boost_mem,
                "Перед включением спросит разрешение с объяснением. Ничего не закрывает — Windows подгружает обратно сама.",
            ),
        ];
        for (i, (id, t, on, n)) in rows.iter().enumerate() {
            let r = self.bchk_rect(i);
            self.checkbox(hdc, *id, &r, t, *on);
            let nr = rect(r.left + self.s(28), r.bottom - self.s(2), r.right, r.bottom + self.s(11));
            self.text_photo(hdc, n, &nr, f.small, KRAFT_SUB(), DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
        }

        // что включено прямо сейчас
        let sr = self.row(544, 42);
        card(hdc, &sr, CARD(), INK3(), self.s(2));
        let (st, col) = if !self.boost_msg.is_empty() {
            let c = if self.boost_msg.starts_with('✓') { GREEN } else { INK2() };
            (self.boost_msg.clone(), c)
        } else if self.game.pid == 0 {
            ("Игра не запущена — ускорение включится само, когда ты в неё зайдёшь.".to_string(), INK2())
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
            if self.game.is_roblox() && s.gpu_high && self.gpu_n > 0 {
                parts.push("мощная видеокарта".into());
            }
            if self.boost.power_on() {
                parts.push("питание на максимум".into());
            } else if s.boost_power && self.boost.power_failed {
                parts.push("схему питания Windows сменить не дала".into());
            }
            if parts.is_empty() {
                ("Ускорение выключено.".to_string(), INK2())
            } else {
                (format!("✓ {}", parts.join(" · ")), GREEN)
            }
        };
        let tr = rect(sr.left + self.s(12), sr.top + self.s(5), sr.right - self.s(10), sr.bottom - self.s(3));
        text(hdc, &st, &tr, f.body_b, col, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
        let srn = self.row(600, 24);
        self.text_photo(
            hdc,
            "Безопасно: память игры не читаем, разгона и драйверов нет — всё вернётся само.",
            &srn,
            f.small,
            KRAFT_SUB(),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
    }

    /// Полоска нагрузки: подпись слева, полоса, значение справа.
    unsafe fn bar(&self, hdc: HDC, y: i32, name: &str, pct: f32, value: &str) {
        let f = &self.fonts;
        let r = self.row(y, 22);
        let lw = self.s(110);
        text(hdc, name, &rect(r.left, r.top, r.left + lw, r.bottom), f.body, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        let vw = self.s(230);
        let tr = rect(r.left + lw, r.top + self.s(5), r.right - vw - self.s(10), r.bottom - self.s(5));
        card(hdc, &tr, CARD_OFF(), LINE(), 0);
        let p = (pct / 100.0).clamp(0.0, 1.0);
        let col = if pct >= 85.0 { RED } else if pct >= 60.0 { AMBER } else { GREEN };
        let fw = ((tr.right - tr.left - 2) as f32 * p) as i32;
        if fw > 0 {
            let fr = rect(tr.left + 1, tr.top + 1, tr.left + 1 + fw, tr.bottom - 1);
            fill(hdc, &fr, col);
            if dark() {
                self.glow(&fr, 6, col, 0.25);
            }
        }
        text(hdc, value, &rect(r.right - vw, r.top, r.right, r.bottom), f.body_b, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
    }

    unsafe fn draw_smart(&self, hdc: HDC) {
        let f = &self.fonts;
        let sp = &self.spec;
        self.label(hdc, "ТВОЙ КОМПЬЮТЕР", 96);
        let cr = self.row(116, 112);
        card(hdc, &cr, CARD(), INK3(), self.s(2));
        let badge_w = self.s(190);
        let lx = cr.left + self.s(14);
        let rx = cr.right - badge_w - self.s(10);
        let gpu = if sp.gpus.is_empty() {
            "не определилась".to_string()
        } else {
            sp.gpus
                .iter()
                .map(|(n, v)| if *v >= 0.5 { format!("{n} ({v:.0} ГБ)") } else { n.clone() })
                .collect::<Vec<_>>()
                .join(" + ")
        };
        let kind = if sp.laptop {
            if sp.on_battery { "ноутбук · от батареи" } else { "ноутбук · от сети" }
        } else {
            "компьютер"
        };
        let rows: [(&str, String); 4] = [
            ("Процессор", format!("{} · {} потоков", sp.cpu, sp.threads)),
            ("Память", format!("{:.0} ГБ", sp.ram_gb.round())),
            ("Видеокарта", gpu),
            ("Экран", format!("{} Гц · {}", sp.hz, kind)),
        ];
        for (i, (k, v)) in rows.iter().enumerate() {
            let y = cr.top + self.s(10 + i as i32 * 24);
            text(hdc, k, &rect(lx, y, lx + self.s(96), y + self.s(22)), f.small, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            text(hdc, v, &rect(lx + self.s(96), y, rx, y + self.s(22)), f.body_b, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        }
        // оценка
        let br = rect(cr.right - badge_w, cr.top + self.s(12), cr.right - self.s(12), cr.bottom - self.s(12));
        let bc = [RED, AMBER, GREEN][sp.tier as usize];
        card(hdc, &br, SEL(), SEL(), self.s(2));
        self.glow(&br, 12, bc, if dark() { 0.35 } else { 0.2 });
        let t1 = rect(br.left, br.top + self.s(10), br.right, br.top + self.s(42));
        text(hdc, sysinfo::TIER_NAMES[sp.tier as usize], &t1, f.big, SEL_TEXT(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        // шкала баллов 0..8
        let n = 8;
        let seg_w = (br.right - br.left - self.s(36)) / n;
        for i in 0..n {
            let x = br.left + self.s(18) + i * seg_w;
            let sr = rect(x + 1, br.bottom - self.s(30), x + seg_w - 2, br.bottom - self.s(22));
            fill(hdc, &sr, if (i as u32) < sp.score { bc } else { SEL_SUB() });
        }
        let t2 = rect(br.left, br.bottom - self.s(20), br.right, br.bottom - self.s(4));
        text(hdc, &format!("{} из 8 баллов", sp.score), &t2, f.small, SEL_SUB(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);

        self.label(hdc, "ПРЯМО СЕЙЧАС · ОБНОВЛЯЕТСЯ КАЖДЫЕ 2 СЕКУНДЫ", 244);
        let l = self.meter.smooth;
        if l.valid {
            self.bar(hdc, 264, "Процессор", l.cpu, &format!("{:.0}%", l.cpu));
            self.bar(hdc, 292, "Память", l.ram, &format!("{:.0}% · свободно {:.1} ГБ", l.ram, l.ram_free_gb));
            if self.game.pid != 0 {
                let name = if self.game.name.is_empty() { "Игра" } else { self.game.name.as_str() };
                self.bar(hdc, 320, name, l.game_cpu, &format!("процессор {:.0}% · {:.0} МБ", l.game_cpu, l.game_mb));
            } else {
                text(hdc, "Игра не запущена — зайди в игру, и здесь будет видно, сколько она берёт.", &self.row(320, 22), f.small, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            }
        } else {
            text(hdc, "Измеряю…", &self.row(264, 22), f.body, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        }
        self.checkbox(hdc, SMART_LIVE, &self.smart_live_rect(), "Следить в реальном времени и подстраивать ускорение", self.settings.smart_live);
        let nr = self.row(378, 18);
        text(hdc, "Если в игре процессор или память забиты — сам даст игре приоритет и притормозит фон, а потом вернёт.", &rect(nr.left + self.s(28), nr.top, nr.right, nr.bottom), f.small, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);

        let ar = self.smart_apply_rect();
        self.action_btn(hdc, SMART_APPLY, &ar, "✦ Подобрать и применить всё", true);
        let at = rect(ar.right + self.s(14), ar.top - self.s(2), self.cr(), ar.bottom + self.s(4));
        let plan = match sp.tier {
            0 => "Для слабого ПК: «Максимум FPS» в Roblox + всё ускорение Windows.",
            1 => "Для среднего ПК: графика Roblox на минимум без травы и сглаживания + ускорение Windows.",
            _ => "Для мощного ПК: картинка как в Roblox без сглаживания + ускорение Windows.",
        };
        text(hdc, plan, &at, f.small, INK2(), DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);

        // итог и советы
        let mut lines: Vec<(String, u32)> = Vec::new();
        if !self.smart_msg.is_empty() {
            let c = if self.smart_msg.starts_with('✓') { GREEN } else if self.smart_msg.starts_with('⚡') { AMBER } else { INK2() };
            lines.push((self.smart_msg.clone(), c));
        }
        for t in sysinfo::tips(sp, &l, self.game.is_roblox()) {
            lines.push((format!("• {t}"), INK()));
        }
        if lines.is_empty() {
            lines.push(("• Всё в порядке: нажми кнопку — программа сама выставит лучшие настройки под этот ПК.".into(), INK()));
        }
        let mut y = 468;
        for (t, c) in lines.iter().take(4) {
            let r = self.row(y, 36);
            text(hdc, t, &r, f.small, *c, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
            y += 38;
        }
    }

    /// Страница Roblox внутри окна: профиль, игра и сервер.
    unsafe fn draw_rbx_page(&self, hdc: HDC) {
        let f = &self.fonts;
        let i = &self.rbx;
        self.label(hdc, "ПРОФИЛЬ ROBLOX", 96);
        let pc = self.rbx_prof_card();
        card(hdc, &pc, CARD(), INK3(), self.s(2));
        self.glow(&pc, 12, GLOW(), if dark() { 0.22 } else { 0.1 });
        let av = rect(pc.left + self.s(10), pc.top + self.s(10), pc.left + self.s(136), pc.top + self.s(136));
        fill(hdc, &av, CARD_HOVER());
        let tx = av.right + self.s(18);
        let tr = pc.right - self.s(12);
        if i.user_id == 0 {
            text(hdc, "Профиль ещё не найден — зайди в любую игру Roblox.", &rect(tx, pc.top, tr, pc.bottom), f.body, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        } else {
            let name = if i.display.is_empty() { "Профиль Roblox".to_string() } else { i.display.clone() };
            text(hdc, &name, &rect(tx, pc.top + self.s(6), tr, pc.top + self.s(38)), f.title, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            let mut sub = if i.user_name.is_empty() { String::new() } else { format!("@{}", i.user_name) };
            if !i.joined.is_empty() {
                sub = format!("{sub} · на Roblox с {}", i.joined);
            }
            text(hdc, &sub, &rect(tx, pc.top + self.s(38), tr, pc.top + self.s(56)), f.body, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            let stats = [("друзей", i.friends), ("подписчиков", i.followers), ("подписок", i.following)];
            let mut x = tx;
            for (k, v) in stats {
                let num = compact(v);
                let w = text_width(hdc, &num, f.key).max(self.s(20));
                text(hdc, &num, &rect(x, pc.top + self.s(58), x + w + self.s(4), pc.top + self.s(84)), f.key, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                text(hdc, k, &rect(x, pc.top + self.s(83), x + self.s(130), pc.top + self.s(99)), f.small, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                x += (w + self.s(20)).max(self.s(110));
            }
            let about = if i.about.is_empty() { "Описания профиля нет.".to_string() } else { i.about.replace('\r', "").replace('\n', " ") };
            text(hdc, &about, &rect(tx, pc.top + self.s(104), tr - self.s(260), pc.bottom - self.s(6)), f.small, INK2(), DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
            self.action_btn(hdc, RBXOPENP, &self.rbx_openp_rect(), "Открыть профиль в браузере ↗", false);
        }

        self.label(hdc, "ИГРА, В КОТОРУЮ ТЫ ИГРАЕШЬ", 272);
        let gc = self.rbx_game_card();
        let sc = self.rbx_server_card();
        self.label(hdc, "СЕРВЕР, НА КОТОРОМ ТЫ СЕЙЧАС", 490);
        if !i.in_game {
            dashed(hdc, &gc, LINE());
            let why = if self.game.is_roblox() {
                if i.log_file.is_empty() {
                    "Roblox открыт, но его логи не найдены — зайди в игру, через пару секунд она появится здесь.".to_string()
                } else {
                    "Roblox открыт — жду вход в игру (читаю лог Roblox). Если ты уже в игре, она появится через пару секунд.".to_string()
                }
            } else {
                "Сейчас ты не в игре — зайди в любую игру Roblox, и здесь появится её страница.".to_string()
            };
            let wr = rect(gc.left + self.s(12), gc.top + self.s(16), gc.right - self.s(12), gc.bottom - self.s(70));
            text(hdc, &why, &wr, f.body, INK2(), DT_CENTER | DT_VCENTER | DT_WORDBREAK | DT_END_ELLIPSIS);
            self.action_btn(hdc, RBXREPORT, &self.rbx_report_rect(), "Я в игре, а её нет? — отчёт для проверки", false);
            dashed(hdc, &sc, LINE());
            text(hdc, "Здесь будет сервер: город, пинг, игроки.", &sc, f.body, INK2(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            return;
        }
        card(hdc, &gc, CARD(), INK3(), self.s(2));
        let th = rect(gc.left + self.s(10), gc.top + self.s(10), gc.left + self.s(282), gc.top + self.s(163));
        if self.thumb_px.is_none() {
            fill(hdc, &th, CARD_HOVER());
        }
        let tx = th.right + self.s(18);
        let tr = gc.right - self.s(12);
        let gname = if i.game_name.is_empty() { "Загружаю…".to_string() } else { i.game_name.clone() };
        text(hdc, &gname, &rect(tx, gc.top + self.s(6), tr, gc.top + self.s(38)), f.title, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        let mut by = if i.creator.is_empty() { String::new() } else { format!("от {}", i.creator) };
        if !i.genre.is_empty() && i.genre != "All" {
            by = format!("{by} · {}", i.genre);
        }
        text(hdc, &by, &rect(tx, gc.top + self.s(38), tr, gc.top + self.s(56)), f.body, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        let likes = if i.up_votes + i.down_votes > 0 {
            format!("{}%", (i.up_votes * 100 / (i.up_votes + i.down_votes)))
        } else {
            "—".into()
        };
        let cells: [(&str, String); 6] = [
            ("играют сейчас", compact(i.playing)),
            ("посещений", compact(i.visits)),
            ("лайков", likes),
            ("в избранном", compact(i.favorites)),
            ("игроков на сервере", if i.max_players > 0 { format!("до {}", i.max_players) } else { "—".into() }),
            ("обновлена", if i.updated.is_empty() { "—".into() } else { i.updated.clone() }),
        ];
        let cw = (tr - tx) / 3;
        for (k, (name, val)) in cells.iter().enumerate() {
            let cx = tx + (k as i32 % 3) * cw;
            let cy = gc.top + self.s(60) + (k as i32 / 3) * self.s(44);
            let vf = if val.chars().count() > 8 { f.body_b } else { f.key };
            text(hdc, val, &rect(cx, cy, cx + cw - self.s(6), cy + self.s(26)), vf, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            text(hdc, name, &rect(cx, cy + self.s(25), cx + cw - self.s(6), cy + self.s(40)), f.small, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        }
        let ob = self.rbx_openg_rect();
        self.action_btn(hdc, RBXOPENG, &ob, "Открыть игру в браузере ↗", false);
        self.option(hdc, RBXREPORT, &self.rbx_report_rect(), "Уже вышел? — отчёт", false, f.small);

        // ---- сервер ----
        card(hdc, &sc, CARD(), INK3(), self.s(2));
        let lx = sc.left + self.s(14);
        let rx = sc.right - self.s(12);
        let place = if i.server_loc.is_empty() { "город сервера определяю…".to_string() } else { i.server_loc.clone() };
        let mins = rbxinfo::since(&i.joined_at).map(|s| s / 60);
        let head = match mins {
            Some(m) if m < 600 => format!("Сервер: {place} · ты здесь {m} мин"),
            _ => format!("Сервер: {place}"),
        };
        text(hdc, &head, &rect(lx, sc.top + self.s(8), rx, sc.top + self.s(30)), f.body_b, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        let (line, lc) = match i.server_state {
            1 => ("Ищу твой сервер в списке серверов игры…".to_string(), INK2()),
            2 => {
                let ping = if i.my_ping > 0 { i.my_ping } else { i.server_ping };
                let pc = if ping == 0 { INK() } else if ping <= 90 { GREEN } else if ping <= 180 { AMBER } else { RED };
                let age = i.server_at.map(|t| t.elapsed().as_secs()).unwrap_or(0);
                let ping_t = if i.my_ping > 0 {
                    format!("твой пинг {} мс (живой)", i.my_ping)
                } else {
                    format!("пинг по данным Roblox ~{} мс", i.server_ping)
                };
                (
                    format!(
                        "Игроков {} из {} · {ping_t} · сервер {:.0} FPS · обновлено {age} с назад",
                        i.server_players, i.server_max, i.server_fps
                    ),
                    pc,
                )
            }
            3 => ("Этого сервера нет в открытом списке (приватный сервер или очень большая игра).".to_string(), INK2()),
            _ => (String::new(), INK2()),
        };
        text(hdc, &line, &rect(lx, sc.top + self.s(30), rx, sc.top + self.s(50)), f.body, lc, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        if self.faces_px.is_empty() {
            let r = rect(lx, sc.top + self.s(56), rx, sc.top + self.s(96));
            let t = if i.server_state == 2 {
                "Кто именно на сервере, Roblox больше не показывает никому — только сколько игроков."
            } else {
                "Аватарки игроков появятся, когда сервер найдётся."
            };
            text(hdc, t, &r, f.small, INK3(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        } else {
            let pitch = self.s(46);
            let fit = ((rx - lx) / pitch).max(1) as usize;
            if self.faces_px.len() > fit {
                let more = self.faces_px.len() - (fit - 1);
                let x = lx + (fit as i32 - 1) * pitch;
                let r = rect(x, sc.top + self.s(56), x + self.s(40), sc.top + self.s(96));
                card(hdc, &r, CARD_HOVER(), LINE(), 0);
                text(hdc, &format!("+{more}"), &r, f.body_b, INK(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            }
        }
        let nr = rect(lx, sc.bottom - self.s(22), rx, sc.bottom - self.s(4));
        text(
            hdc,
            "Ники и статистику чужих игроков без читов не узнать — поэтому «подозрительных» программа не ищет.",
            &nr,
            f.small,
            INK3(),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
    }

    /// Высота текста с переносами в ширину w.
    unsafe fn text_h(&self, hdc: HDC, s: &str, font: HFONT, w: i32) -> i32 {
        let old = SelectObject(hdc, font);
        let ws: Vec<u16> = s.encode_utf16().collect();
        let mut r = rect(0, 0, w.max(10), 0);
        DrawTextW(hdc, ws.as_ptr(), ws.len() as i32, &mut r, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX | DT_LEFT);
        SelectObject(hdc, old);
        r.bottom - r.top
    }

    /// Вкладка «ИИ-помощник»: чат с настоящей языковой моделью.
    unsafe fn draw_ai(&self, hdc: HDC) {
        if self.ai_view == 1 {
            return self.draw_ai_settings(hdc);
        }
        let f = &self.fonts;
        let busy = ai::BUSY.load(Relaxed);
        let model = ai::MODEL.lock().map(|m| m.clone()).unwrap_or_default();
        let head = if model.is_empty() { "ИИ-ПОМОЩНИК · НАСТОЯЩАЯ НЕЙРОСЕТЬ".to_string() } else { format!("ИИ-ПОМОЩНИК · {}", model.to_uppercase()) };
        self.label(hdc, &head, 96);
        let cr = self.ai_chat_rect();
        card(hdc, &cr, CARD(), INK3(), self.s(2));

        let mut msgs: Vec<ai::Msg> = ai::CHAT.lock().map(|c| c.clone()).unwrap_or_default();
        if busy {
            msgs.push(ai::Msg { role: ai::Role::Note, text: "ИИ думает…".into() });
        }
        let pad = self.s(12);
        let inner = cr.right - cr.left - pad * 2;
        let bw = inner * 4 / 5;
        let ip = self.s(10); // поля внутри «пузыря»
        let gap = self.s(8);
        let mut blocks: Vec<(i32, i32)> = Vec::with_capacity(msgs.len()); // (ширина, высота)
        let mut total = 0;
        for m in &msgs {
            let font = if m.role == ai::Role::Note { f.small } else { f.body };
            let maxw = if m.role == ai::Role::Note { inner } else { bw - ip * 2 };
            let one = text_width(hdc, &m.text, font);
            let w = if m.text.contains('\n') { maxw } else { one.min(maxw) + self.s(2) };
            let h = self.text_h(hdc, &m.text, font, w);
            let (bwid, bh) = if m.role == ai::Role::Note { (w, h + self.s(4)) } else { (w + ip * 2, h + ip * 2 - self.s(2)) };
            blocks.push((bwid, bh));
            total += bh + gap;
        }
        let area = cr.bottom - cr.top - pad * 2;
        let maxs = (total - area).max(0);
        self.ai_max.set(maxs);
        let scroll = self.ai_scroll.min(maxs);
        SaveDC(hdc);
        IntersectClipRect(hdc, cr.left + 2, cr.top + 2, cr.right - 2, cr.bottom - 2);
        let mut y = cr.bottom - pad + scroll;
        for (m, (w, h)) in msgs.iter().zip(blocks.iter()).rev() {
            y -= h;
            if y + h < cr.top {
                break;
            }
            if y < cr.bottom {
                match m.role {
                    ai::Role::User => {
                        let r = rect(cr.right - pad - w, y, cr.right - pad, y + h);
                        card(hdc, &r, SEL(), SEL(), 0);
                        let tr = rect(r.left + ip, r.top + ip - self.s(1), r.right - ip + self.s(2), r.bottom);
                        text(hdc, &m.text, &tr, f.body, SEL_TEXT(), DT_LEFT | DT_WORDBREAK | DT_NOPREFIX);
                    }
                    ai::Role::Ai => {
                        let r = rect(cr.left + pad, y, cr.left + pad + w, y + h);
                        card(hdc, &r, CARD_HOVER(), LINE(), 0);
                        let tr = rect(r.left + ip, r.top + ip - self.s(1), r.right - ip + self.s(2), r.bottom);
                        text(hdc, &m.text, &tr, f.body, INK(), DT_LEFT | DT_WORDBREAK | DT_NOPREFIX);
                    }
                    ai::Role::Note => {
                        let c = if m.text.starts_with('✓') {
                            GREEN
                        } else if m.text.starts_with('⚠') || m.text.starts_with('⚡') {
                            if dark() { AMBER } else { RED }
                        } else {
                            INK2()
                        };
                        let r = rect(cr.left + pad, y + self.s(2), cr.left + pad + w + self.s(2), y + h);
                        text(hdc, &m.text, &r, f.small, c, DT_LEFT | DT_WORDBREAK | DT_NOPREFIX);
                    }
                }
            }
            y -= gap;
        }
        RestoreDC(hdc, -1);
        if scroll < maxs {
            let r = rect(cr.right - self.s(170), cr.top + self.s(4), cr.right - self.s(8), cr.top + self.s(20));
            text(hdc, "▲ колесо мыши — выше", &r, f.small, INK3(), DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
        }

        for (k, (t, _)) in AI_QUESTIONS.iter().enumerate() {
            self.option(hdc, AI_Q0 + k as u32, &self.ai_q_rect(k), t, false, f.small);
        }
        self.option(hdc, AI_CLEAR, &self.ai_q_rect(3), "Очистить чат", false, f.small);

        let ir = self.ai_input_rect();
        card(hdc, &ir, CARD(), if GetFocus() == self.ai_edit { SEL() } else { INK() }, self.s(2));
        self.action_btn(hdc, AI_SEND, &self.ai_send_rect(), if busy { "Жду ответ…" } else { "Отправить ➜" }, true);

        let pi = self.settings.ai_provider.min(ai::PROVIDERS.len() - 1);
        let has_key = pi == 0 || !self.settings.ai_keys[pi].trim().is_empty();
        let sr = self.ai_settings_rect();
        let kr = rect(self.cl(), self.s(570), sr.left - self.s(12), self.s(610));
        let model = if self.settings.ai_model.is_empty() { "модель: авто" } else { self.settings.ai_model.as_str() };
        let kt = if pi == 0 {
            "Сейчас: без ключа (бесплатный сервер). Чтобы ИИ был умнее и быстрее — нажми «⚙ Ключ и модель» справа и вставь бесплатный ключ.".to_string()
        } else if has_key {
            format!("✓ Сейчас: {} · {} · ключ хранится только на этом ПК", ai::PROVIDERS[pi].name, model)
        } else {
            format!("⚠ Выбран {}, но ключ не вставлен — нажми «⚙ Ключ и модель».", ai::PROVIDERS[pi].name)
        };
        text(hdc, &kt, &kr, f.small, if pi != 0 && has_key { GREEN } else { INK2() }, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
        self.action_btn(hdc, AI_SETTINGS, &sr, "⚙ Ключ и модель", pi == 0 || !has_key);
        self.checkbox(
            hdc,
            AI_AUTO,
            &self.ai_auto_rect(),
            "ИИ сам включает функции программы (только безопасные, всё можно вернуть на вкладке «FPS»)",
            self.settings.ai_auto,
        );
    }

    /// Страница «Ключ и модель»: куда вставить ключ, проверка, выбор модели.
    unsafe fn draw_ai_settings(&self, hdc: HDC) {
        let f = &self.fonts;
        let pi = self.settings.ai_provider.min(ai::PROVIDERS.len() - 1);
        let p = &ai::PROVIDERS[pi];
        self.label(hdc, "ИИ · ШАГ 1 — ГДЕ БРАТЬ ОТВЕТЫ (ВСЁ БЕСПЛАТНО)", 96);
        for (i, pr) in ai::PROVIDERS.iter().enumerate() {
            let r = self.ai_prov_rect(i);
            let on = i == pi;
            let has = i == 0 || !self.settings.ai_keys[i].trim().is_empty();
            let t = format!("{}{}", if has && i != 0 { "✓ " } else { "" }, pr.name);
            self.option(hdc, AI_PROV0 + i as u32, &r, " ", on, f.body);
            let half = (r.bottom - r.top) / 2;
            let r1 = rect(r.left + self.s(6), r.top + self.s(3), r.right - self.s(6), r.top + half + self.s(3));
            let r2 = rect(r.left + self.s(6), r.top + half - self.s(1), r.right - self.s(6), r.bottom - self.s(3));
            let ink = if on { SEL_TEXT() } else { INK() };
            text(hdc, &t, &r1, f.body, ink, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            text(hdc, pr.sub, &r2, f.small, if on { SEL_TEXT() } else { INK2() }, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        }
        let ir = rect(self.cl(), self.s(168), self.cr(), self.s(204));
        text(hdc, p.info, &ir, f.small, INK2(), DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);

        if pi == 0 {
            self.label(hdc, "ШАГ 2 — НИЧЕГО НЕ НУЖНО, ПРОСТО НАЖМИ «ПРОВЕРИТЬ»", 210);
        } else {
            self.label(hdc, &format!("ШАГ 2 — ВСТАВЬ КЛЮЧ {} СЮДА (CTRL+V)", p.name.to_uppercase()), 210);
            let kb = self.ai_keybox_rect();
            let focus = GetFocus() == self.ai_key_edit;
            card(hdc, &kb, CARD(), if focus { SEL() } else { INK() }, self.s(2));
            self.option(hdc, AI_PASTE, &self.ai_paste_rect(), "Вставить", false, f.body);
            self.action_btn(hdc, AI_GETKEY, &self.ai_getkey_rect(), &format!("Получить ключ {} ↗", p.name), self.settings.ai_keys[pi].trim().is_empty());
        }
        let testing = ai::TESTING.load(Relaxed);
        self.action_btn(hdc, AI_TEST, &self.ai_test_rect(), if testing { "Проверяю…" } else { "✔ Проверить" }, pi != 0 && !self.settings.ai_keys[pi].trim().is_empty());
        let t = ai::TEST.lock().map(|t| t.clone()).unwrap_or_default();
        let tr = self.ai_test_rect();
        let tr = rect(tr.right + self.s(12), tr.top, self.cr(), tr.bottom);
        let (tt, tc) = if t.is_empty() {
            ("Проверка задаст ИИ короткий вопрос и покажет, работает ли ключ и как быстро отвечает.".to_string(), INK3())
        } else if t.starts_with('✓') {
            (t, GREEN)
        } else if t.starts_with('✗') {
            (t, RED)
        } else {
            (t, INK2())
        };
        text(hdc, &tt, &tr, f.small, tc, DT_LEFT | DT_VCENTER | DT_WORDBREAK | DT_END_ELLIPSIS);

        if pi == 0 {
            self.label(hdc, "ШАГ 3 — МОДЕЛЬ: ВЫБИРАЕТСЯ САМА", 330);
            let r = rect(self.cl(), self.s(352), self.cr(), self.s(392));
            text(hdc, "Без ключа модель выбирать нельзя — сервер даёт ту, что свободна.", &r, f.small, INK3(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        } else {
            let list = self.ai_models();
            self.label(
                hdc,
                &if list.is_empty() {
                    "ШАГ 3 — МОДЕЛЬ (СПИСОК ПОЯВИТСЯ ПОСЛЕ КЛЮЧА)".to_string()
                } else {
                    format!("ШАГ 3 — МОДЕЛЬ · ДОСТУПНО БЕСПЛАТНО: {}", list.len())
                },
                330,
            );
            self.option(hdc, AI_MPREV, &self.ai_mprev_rect(), "◀", false, f.body);
            self.option(hdc, AI_MNEXT, &self.ai_mnext_rect(), "▶", false, f.body);
            let mb = self.ai_mbox_rect();
            card(hdc, &mb, CARD(), INK(), self.s(2));
            let name = if self.settings.ai_model.is_empty() {
                "Авто — самая сильная из доступных (советую)".to_string()
            } else {
                let n = list.iter().position(|m| *m == self.settings.ai_model).map_or(String::new(), |i| format!("  ({}/{})", i + 1, list.len()));
                format!("{}{}", self.settings.ai_model, n)
            };
            let mr = rect(mb.left + self.s(12), mb.top, mb.right - self.s(12), mb.bottom);
            text(hdc, &name, &mr, f.body, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            self.option(hdc, AI_MREFRESH, &self.ai_mrefresh_rect(), "Обновить список", false, f.small);
        }
        let hr = rect(self.cl(), self.s(398), self.cr(), self.s(424));
        text(
            hdc,
            "Лимит есть даже у бесплатных (обычно сотни запросов в день). Кончился — выбери другого провайдера.",
            &hr,
            f.small,
            INK3(),
            DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS,
        );
        self.label(hdc, "ШАГ 4 — КАК ОТВЕЧАТЬ", 428);
        self.checkbox(hdc, AI_LONG, &self.ai_long_rect(), "Подробные ответы (длиннее и глубже, но медленнее и тратят лимит быстрее)", self.settings.ai_long);
        self.checkbox(
            hdc,
            AI_AUTO,
            &self.ai_auto_rect(),
            "ИИ сам включает функции программы (только безопасные, всё можно вернуть на вкладке «FPS»)",
            self.settings.ai_auto,
        );
        self.action_btn(hdc, AI_BACK, &self.ai_back_rect(), "← Готово, к чату", true);
        let nr = rect(self.ai_back_rect().right + self.s(14), self.s(524), self.cr(), self.s(570));
        text(
            hdc,
            "Ключ хранится только на этом ПК (в настройках программы) и уходит только выбранному сервису. Можно вставить ключ и прямо в чат — я сам пойму, чей он.",
            &nr,
            f.small,
            INK3(),
            DT_LEFT | DT_VCENTER | DT_WORDBREAK,
        );
    }

    /// Вкладка «Оружие»: колесо мыши переключает оружие (в игре нажимается цифра 1..N).
    unsafe fn draw_weapons(&self, hdc: HDC) {
        let f = &self.fonts;
        self.label(hdc, "ОРУЖИЕ НА КОЛЁСИКЕ МЫШИ", 96);
        self.checkbox(hdc, WG_EN, &self.wg_en_rect(), "Переключать оружие колесиком (в игру уходит «1»…«9»)", self.settings.wheel);
        self.checkbox(hdc, WG_GAME, &self.wg_game_rect(), "Только когда играешь — вне игры колесо работает как обычно", self.settings.wheel_game_only);

        self.label(hdc, "СКОЛЬКО ЯЧЕЕК В КРУГЕ (2–9)", 190);
        self.option(hdc, WG_MINUS, &self.wg_minus_rect(), "−", false, f.title);
        let slots = self.settings.wheel_slots.clamp(weapons::SLOT_MIN, weapons::SLOT_MAX);
        let cr_ = self.wg_count_rect();
        text(hdc, &slots.to_string(), &cr_, f.key, INK(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        self.option(hdc, WG_PLUS, &self.wg_plus_rect(), "+", false, f.title);
        let hint = rect(self.cl() + self.s(180), self.s(216), self.cr() - self.s(215), self.s(262));
        self.text_photo(
            hdc,
            "Колесо вверх — выбор левее по кругу, вниз — правее. Круг висит слева внизу экрана и не мешает: сквозь него видно игру и можно кликать насквозь.",
            &hint,
            f.small,
            KRAFT_SUB(),
            DT_LEFT | DT_WORDBREAK | DT_VCENTER,
        );

        self.label(hdc, "ЧТО В ЯЧЕЙКАХ · НАЖМИ НА ЯЧЕЙКУ, ЧТОБЫ СМЕНИТЬ ОРУЖИЕ", 272);
        let slot_n = slots as usize;
        let sel = weapons::SELECTED.load(Relaxed).min(slots - 1) as usize;
        for i in 0..slot_n {
            let r = self.wg_cell_rect(i);
            let hov = self.hover == WG_SLOT0 + i as u32;
            let cur = self.settings.wheel_icons[i].min((weapons::WEAPON_COUNT - 1) as u8) as usize;
            let (bg, border, sh) = if i == sel {
                (SEL(), SEL(), self.s(2))
            } else if hov {
                (CARD_HOVER(), INK3(), self.s(2))
            } else {
                (CARD(), LINE(), self.s(2))
            };
            card(hdc, &r, bg, border, sh);
            let fg = if i == sel { SEL_TEXT() } else { INK() };
            if i == sel {
                self.glow(&r, 10, GLOW(), 0.35);
            }
            // клавиша-цифра в углу
            let kb = self.s(20);
            let kr = rect(r.left + self.s(7), r.top + self.s(7), r.left + self.s(7) + kb, r.top + self.s(7) + kb);
            card(hdc, &kr, if i == sel { rgb(0xB0, 0x2E, 0x66) } else { CARD_HOVER() }, border, 0);
            text(hdc, &(i + 1).to_string(), &kr, f.small, fg, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            // название оружия снизу
            let nr = rect(r.left + self.s(4), r.bottom - self.s(19), r.right - self.s(4), r.bottom - self.s(3));
            text(hdc, weapons::WEAPONS[cur], &nr, f.small, fg, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        }
        // пустые ячейки — пунктиром (только в тех рядах, где есть живые)
        for i in slot_n..9 {
            let row = i / 5;
            if slot_n <= row * 5 {
                continue;
            }
            let r = self.wg_cell_rect(i);
            dashed(hdc, &r, LINE());
            text(hdc, "—", &r, f.title, INK3(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
        let note = self.row(512, 40);
        dashed(hdc, &note, LINE());
        self.text_photo(
            hdc,
            "Колесико просто нажимает цифру 1–9 — как палец. В игру ничего не внедряется, античит это не злит.",
            &rect(note.left + self.s(12), note.top, note.right - self.s(12), note.bottom),
            f.small,
            KRAFT_SUB(),
            DT_LEFT | DT_WORDBREAK | DT_VCENTER,
        );
    }

    /// Вкладка «Безопасность»: проверка на вирусы и майнеры, карантин, удаление программ.
    unsafe fn draw_security(&self, hdc: HDC) {
        let f = &self.fonts;
        self.label(hdc, "ЗАЩИТА ОТ ВИРУСОВ И МАЙНЕРОВ", 78);
        for (i, t) in ["Проверка", "Какие программы"].iter().enumerate() {
            self.option(hdc, SEC_VIEW0 + i as u32, &self.sec_view_rect(i), t, self.sec_view as usize == i, f.body_b);
        }
        if self.sec_view == 0 {
            let scanning = self.sec_scanning;
            let sr = self.sec_scan_rect();
            self.action_btn(hdc, SEC_SCAN, &sr, if scanning { "Проверяю…" } else { "▶ Начать проверку" }, !scanning);
            if !self.sec_threats.is_empty() {
                let dal = self.sec_delall_rect();
                self.action_btn(hdc, SEC_DELALL, &dal, &format!("В карантин всё ({})", self.sec_threats.len()), true);
            }
            let qn = self.sec_quarantine_n as u64;
            let qt = rect(self.cl(), self.s(206), self.cr(), self.s(226));
            let qtxt = if qn == 0 {
                "Карантин пуст.".to_string()
            } else {
                format!("В карантине: {qn} {}", plural(qn, "файл", "файла", "файлов"))
            };
            text(hdc, &qtxt, &qt, f.small, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            self.option(hdc, SEC_RESTORE, &self.sec_restore_rect(), "Вернуть всё из карантина", false, f.small);
            self.option(hdc, SEC_PURGE, &self.sec_purge_rect(), "Очистить карантин навсегда", false, f.small);

            if self.sec_threats.is_empty() {
                if self.sec_msg.is_empty() {
                    let r = rect(self.cl(), self.s(292), self.cr(), self.s(420));
                    self.text_photo(
                        hdc,
                        "Программа смотрит на: процессы и их нагрузку на CPU (майнеры грузят его почти полностью), автозагрузку (реестр и папка «Автозагрузка»), задания планировщика, службы Windows, сетевые соединения майнеров (stratum-протоколы, типичные порты).\n\nНичего подозрительного — ничего не трогает и никуда не лезет. Перед любым удалением спросит разрешение — сначала объяснит, зачем и что произойдёт.",
                        &r,
                        f.body,
                        KRAFT_SUB(),
                        DT_LEFT | DT_WORDBREAK | DT_TOP,
                    );
                } else {
                    let r = rect(self.cl(), self.s(300), self.cr(), self.s(340));
                    let c = if self.sec_msg.starts_with('✓') { rgb(140, 245, 175) } else { KRAFT_INK() };
                    self.text_photo(hdc, &self.sec_msg, &r, f.body, c, DT_LEFT | DT_WORDBREAK | DT_TOP);
                }
            } else {
                self.label(hdc, "НАШЛОСЬ · «КАРАНТИН» УБИРАЕТ В КАРАНТИН", 272);
                let show = self.sec_threats.len().min(6);
                for i in 0..show {
                    let t = &self.sec_threats[i];
                    let r = self.sec_threat_rect(i);
                    card(hdc, &r, if t.high { rgb(64, 30, 44) } else { CARD() }, if t.high { RED } else { LINE() }, self.s(2));
                    let bar = rect(r.left, r.top + self.s(4), r.left + self.s(4), r.bottom - self.s(4));
                    fill(hdc, &bar, if t.high { RED } else { AMBER });
                    let tx = r.left + self.s(12);
                    let txr = self.sec_row_del_rect(i);
                    let title_r = rect(tx, r.top + self.s(2), txr.left - self.s(8), r.top + self.s(18));
                    let path_r = rect(tx, r.top + self.s(18), txr.left - self.s(8), r.top + self.s(31));
                    let why_r = rect(tx, r.top + self.s(30), txr.left - self.s(8), r.bottom - self.s(2));
                    let title_col = if t.high { rgb(255, 170, 180) } else { INK() };
                    text(hdc, &t.title, &title_r, f.body_b, title_col, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
                    text(hdc, &t.where_, &path_r, f.small, INK2(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_PATH_ELLIPSIS);
                    text(hdc, &t.why, &why_r, f.small, INK3(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
                    let btn = match &t.act {
                        security::Act::Info(_) => "Совет",
                        _ => "Карантин",
                    };
                    self.option(hdc, SEC_DEL0 + i as u32, &txr, btn, false, f.small);
                }
                if self.sec_threats.len() > show {
                    let r = rect(self.cl(), self.s(296 + 6 * 47), self.cr(), self.s(296 + 6 * 47 + 18));
                    text(hdc, &format!("… и ещё {} — после «В карантин всё» всё исчезнет из списка.", self.sec_threats.len() - show), &r, f.small, INK3(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                }
                if !self.sec_msg.is_empty() {
                    let r = rect(self.cl(), self.s(600), self.cr(), self.s(626));
                    let c = if self.sec_msg.starts_with('✓') { rgb(140, 245, 175) } else { KRAFT_INK() };
                    self.text_photo(hdc, &self.sec_msg, &r, f.small, c, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
                }
            }
        } else {
            // ---- список установленных программ ----
            let n = self.sec_apps.len() as u64;
            let head = rect(self.cl(), self.s(148), self.cr() - self.s(70), self.s(176));
            let htxt = if n == 0 {
                "Список пуст или ещё загружается…".to_string()
            } else {
                format!("Установлено: {n} {} · сверху самые большие", plural(n, "программа", "программы", "программ"))
            };
            self.text_photo(hdc, &htxt, &head, f.small, KRAFT_SUB(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            self.option(hdc, SEC_UP, &self.sec_up_rect(), "▲", false, f.small);
            self.option(hdc, SEC_DOWN, &self.sec_down_rect(), "▼", false, f.small);
            if self.sec_apps.is_empty() && !self.sec_apps_loaded {
                let r = rect(self.cl(), self.s(250), self.cr(), self.s(300));
                self.text_photo(hdc, "Читаю реестр…", &r, f.body, KRAFT_INK(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            }
            let start = self.sec_apps_scroll;
            let show = self.sec_apps.len().saturating_sub(start).min(9);
            for vi in 0..show {
                let ai = start + vi;
                let app_ = &self.sec_apps[ai];
                let r = self.sec_app_rect(vi);
                let selected = self.sec_apps_sel == ai;
                let hov = self.hover == SEC_APP0 + vi as u32;
                let (bg, border) = if selected { (SEL(), SEL()) } else if hov { (CARD_HOVER(), INK3()) } else { (CARD(), LINE()) };
                card(hdc, &r, bg, border, self.s(2));
                let fg = if selected { SEL_TEXT() } else { INK() };
                let fg2 = if selected { SEL_SUB() } else { INK2() };
                let tr = rect(r.left + self.s(12), r.top + self.s(3), r.right - self.s(90), r.top + self.s(20));
                let sr = rect(r.left + self.s(12), r.top + self.s(20), r.right - self.s(90), r.bottom - self.s(2));
                let zr = rect(r.right - self.s(86), r.top, r.right - self.s(12), r.bottom);
                text(hdc, &app_.name, &tr, f.body_b, fg, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
                let pub_ = if app_.publisher.is_empty() { app_.version.clone() } else { app_.publisher.clone() };
                text(hdc, &pub_, &sr, f.small, fg2, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
                let sz = if app_.size_kb > 0 { security::human_size(app_.size_kb) } else { "—".to_string() };
                text(hdc, &sz, &zr, f.body_b, fg, DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
            }
            let note = rect(self.cl(), self.s(556), self.cr(), self.s(594));
            text(
                hdc,
                "Удаляется штатным деинсталлятором — как через «Параметры → Приложения».",
                &note,
                f.small,
                INK2(),
                DT_LEFT | DT_WORDBREAK | DT_VCENTER,
            );
            let has_sel = self.sec_apps_sel != usize::MAX && self.sec_apps_sel < self.sec_apps.len();
            let un = &if has_sel { format!("Удалить «{}»", self.sec_apps[self.sec_apps_sel].name) } else { "Выбери программу выше".to_string() };
            let ur = self.sec_uninstall_rect();
            self.action_btn(hdc, SEC_UNINSTALL, &ur, un, has_sel);
            self.option(hdc, SEC_REFRESH, &self.sec_refresh_rect(), "Обновить список", false, f.small);
            if !self.sec_msg.is_empty() {
                let r = rect(self.cl(), self.s(546), self.cr(), self.s(566));
                let c = if self.sec_msg.starts_with('✓') {
                    rgb(140, 245, 175)
                } else if self.sec_msg.starts_with("Не ") {
                    rgb(255, 140, 150)
                } else {
                    KRAFT_INK()
                };
                self.text_photo(hdc, &self.sec_msg, &r, f.small, c, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            }
        }
    }

    unsafe fn draw_xhair(&self, hdc: HDC) {
        let f = &self.fonts;
        let x = &self.settings.xh;
        self.label(hdc, "СВОЙ ПРИЦЕЛ ПОВЕРХ ИГРЫ · БЕЗ МОДОВ И БЕЗ БАНА", 96);
        for (i, n) in xhair::STYLE_NAMES.iter().enumerate() {
            self.option(hdc, XSTYLE0 + i as u32, &self.xstyle_rect(i), n, x.style as usize == i, f.body);
        }
        self.label(hdc, "ЦВЕТ", 172);
        if x.style == xhair::STYLE_IMAGE {
            let r0 = self.xcolor_rect(0);
            let r = rect(self.cl(), r0.top, self.cr(), r0.bottom);
            dashed(hdc, &r, LINE());
            text(hdc, "У картинки свои цвета", &r, f.body, INK2(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        } else {
            for (i, n) in xhair::COLOR_NAMES.iter().enumerate() {
                let r = self.xcolor_rect(i);
                self.option(hdc, XCOLOR0 + i as u32, &r, n, x.color as usize == i, f.small);
            }
        }
        self.label(hdc, "РАЗМЕР", 240);
        for (i, n) in ["Маленький", "Средний", "Большой"].iter().enumerate() {
            self.option(hdc, XSIZE0 + i as u32, &self.xsize_rect(i), n, x.size as usize == i, f.body);
        }

        // своя картинка
        let ir = self.ximg_rect();
        let has = self.xh_img.is_some();
        card(hdc, &ir, if has { CARD() } else { CARD_OFF() }, if has { INK() } else { INK3() }, self.s(2));
        let cap = rect(ir.left + self.s(10), ir.top + self.s(3), ir.right - self.s(6), ir.top + self.s(18));
        text(hdc, "своя картинка (PNG / JPG, можно фото):", &cap, f.small, INK3(), DT_LEFT | DT_SINGLELINE | DT_VCENTER);
        let nr = rect(ir.left + self.s(10), ir.top + self.s(17), ir.right - self.s(6), ir.bottom - self.s(3));
        let name = if has {
            std::path::Path::new(&self.settings.xh_img)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| self.settings.xh_img.clone())
        } else {
            "не выбрана".to_string()
        };
        text(hdc, &name, &nr, f.body_b, if has { INK() } else { INK3() }, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_PATH_ELLIPSIS);
        let pr = self.xpick_rect();
        let hov = self.hover == XPICK;
        card(hdc, &pr, if hov { SEL_HOVER() } else { SEL() }, SEL(), self.s(2));
        text(hdc, "Выбрать картинку…", &pr, f.body_b, SEL_TEXT(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);

        // пример: «экран игры» с прицелом
        let vr = self.xprev_rect();
        let top = if dark() { rgb(52, 74, 96) } else { rgb(120, 168, 206) };
        let bottom = if dark() { rgb(40, 58, 36) } else { rgb(104, 150, 86) };
        let mid = (vr.top + vr.bottom) / 2 + self.s(14);
        fill(hdc, &rect(vr.left, vr.top, vr.right, mid), top);
        fill(hdc, &rect(vr.left, mid, vr.right, vr.bottom), bottom);
        frame(hdc, &vr, INK(), self.s(2).max(2));
        if x.style == 0 {
            text(hdc, "прицел выключен", &vr, f.small, rgb(240, 240, 240), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
        let cb = self.xcur_rect();
        let label = if self.settings.rbx_cursor { "✓ Курсор в Roblox — твой (вернуть родной)" } else { "➜ Сделать это курсором в Roblox" };
        self.action_btn(hdc, XCUR, &cb, label, !self.settings.rbx_cursor);
        let tr = rect(cb.left, cb.bottom + self.s(6), self.cr(), vr.bottom + self.s(8));
        let msg = if !self.xh_msg.is_empty() {
            self.xh_msg.clone()
        } else {
            "Прицел — прозрачное окно поверх экрана: в игру ничего не встраивается, бана нет. Виден, когда на экране \
             игра, и сейчас (посмотри в центр экрана). Кнопка выше ставит твой прицел или фото курсором прямо в \
             Roblox — так же делает Bloxstrap: меняется только картинка у тебя на экране, оригинал хранится рядом."
                .to_string()
        };
        let mc = if self.xh_msg.starts_with('✓') { rgb(140, 245, 175) } else { KRAFT_INK() };
        self.text_photo(hdc, &msg, &tr, f.small, mc, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
        self.note(
            hdc,
            "Скины и фото на оружие в чужой игре так не сделать: оружие — часть игры на сервере, его можно поменять \
             только читом или модом — за это бан. Твоя картинка — в прицеле и курсоре, это безопасно.",
            530,
            36,
        );
    }

    unsafe fn draw(&self, hdc: HDC, cw: i32) {
        let f = &self.fonts;
        let on = running();
        let hk = keys::name(SHARED.hotkey.load(Relaxed));
        let trig = SHARED.trigger.load(Relaxed);
        let lmb = trig == TRIGGER_LMB;

        // ----- шапка -----
        text(hdc, "Автокликер", &self.r(M, 10, 320, 36), f.title, INK(), DT_LEFT | DT_SINGLELINE | DT_VCENTER);
        if self.game.name.is_empty() {
            text(
                hdc,
                "кликает за тебя · для Roblox и других игр",
                &self.r(M + 1, 44, 420, 16),
                f.sub,
                INK2(),
                DT_LEFT | DT_SINGLELINE | DT_VCENTER,
            );
        } else {
            // индикатор запущенной игры
            disc(hdc, self.s(M + 6), self.s(54), self.s(5), GREEN, rgb(25, 80, 40));
            let gname = if self.game.is_roblox() && self.rbx.in_game && !self.rbx.game_name.is_empty() {
                format!("запущена игра: Roblox · {}", self.rbx.game_name)
            } else {
                format!("запущена игра: {}", self.game.name)
            };
            text(
                hdc,
                &gname,
                &self.r(M + 16, 44, 460, 16),
                f.sub,
                INK(),
                DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
            );
        }
        let st = self.r(self.lw - M - 30 - 8 - 112 - 10 - 78, 20, 78, 30);
        let sc = if on { RED } else { GREEN };
        frame(hdc, &st, sc, self.s(2).max(2));
        let inner = rect(st.left + self.s(4), st.top + self.s(4), st.right - self.s(4), st.bottom - self.s(4));
        frame(hdc, &inner, sc, 1);
        text_caps(hdc, if on { "ВКЛ" } else { "ВЫКЛ" }, &st, f.stamp, sc, self.s(2));
        if on {
            self.glow(&st, 10, RED, 0.3);
        }

        // переключатель темы: луна / солнце
        let tr = self.theme_rect();
        let th = self.hover == THEME;
        let dk = dark();
        card(hdc, &tr, if th { CARD_HOVER() } else { CARD() }, if th { INK2() } else { LINE() }, self.s(2));
        if dk {
            self.glow(&tr, 10, GLOW(), 0.25);
        }
        let icx = tr.left + self.s(17);
        let icy = (tr.top + tr.bottom) / 2;
        if dk {
            // солнце: кружок и лучи
            disc(hdc, icx, icy, self.s(5), AMBER, AMBER);
            for k in 0..8 {
                let ang = k as f32 * std::f32::consts::PI / 4.0;
                let (dx, dy) = (ang.cos(), ang.sin());
                let x1 = icx + (dx * self.s(8) as f32) as i32;
                let y1 = icy + (dy * self.s(8) as f32) as i32;
                fill(hdc, &rect(x1 - 1, y1 - 1, x1 + 1, y1 + 1), AMBER);
            }
        } else {
            // луна: круг, «надкушенный» кругом цвета карточки
            disc(hdc, icx, icy, self.s(7), INK(), INK());
            let bg = if th { CARD_HOVER() } else { CARD() };
            disc(hdc, icx + self.s(4), icy - self.s(3), self.s(6), bg, bg);
        }
        let tt = rect(tr.left + self.s(32), tr.top, tr.right - self.s(6), tr.bottom);
        text(hdc, if dk { "Светлая" } else { "Тёмная" }, &tt, f.body_b, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);

        // кружок-индикатор: вкл/выкл «лампочку» в правом нижнем углу экрана
        let ir = self.ind_top_rect();
        let ih = self.hover == INDTOP;
        card(hdc, &ir, if ih { CARD_HOVER() } else { CARD() }, if ih { INK2() } else { LINE() }, self.s(2));
        if self.settings.indicator {
            self.glow(&ir, 9, GLOW(), 0.3);
        }
        let icx = (ir.left + ir.right) / 2;
        let icy = (ir.top + ir.bottom) / 2;
        let ind_on = self.settings.indicator;
        disc(hdc, icx, icy, self.s(7), if ind_on { RED } else { INK3() }, if ind_on { rgb(120, 30, 20) } else { LINE() });
        if ind_on {
            disc(hdc, icx - self.s(2), icy - self.s(2), self.s(2), rgb(255, 150, 140), rgb(255, 150, 140));
        }

        self.draw_tabs(hdc);
        match self.tab {
            TAB_CLICKER => self.draw_clicker(hdc, &hk),
            TAB_ZOOM => self.draw_zoom(hdc),
            TAB_GFX if self.gfx_view == 1 => self.draw_tex_page(hdc),
            TAB_GFX => self.draw_gfx(hdc),
            TAB_BOOST => self.draw_boost(hdc),
            TAB_XHAIR => self.draw_xhair(hdc),
            TAB_SMART => self.draw_smart(hdc),
            TAB_AI => self.draw_ai(hdc),
            TAB_RBX => self.draw_rbx_page(hdc),
            TAB_WEAPONS => self.draw_weapons(hdc),
            TAB_SEC => self.draw_security(hdc),
            _ => self.draw_where(hdc),
        }

        // ----- большая кнопка (внизу боковой панели) -----
        let sr = self.start_rect();
        let hov = self.hover == START;
        let col = match (on, hov) {
            (true, false) => RED,
            (true, true) => RED_HOVER,
            (false, false) => SEL(),
            (false, true) => SEL_HOVER(),
        };
        if self.side_compact {
            // круглая кнопка питания
            let ccx = (sr.left + sr.right) / 2;
            let ccy = (sr.top + sr.bottom) / 2;
            let rad = (sr.right - sr.left) / 2;
            self.glow(&sr, 16, if on { RED } else { GLOW() }, if on { 0.45 } else { 0.3 });
            disc(hdc, ccx, ccy, rad, col, col);
            let ir2 = rad * 2 / 5;
            let pen = CreatePen(PS_SOLID, self.s(3).max(2), rgb(255, 255, 255));
            let op = SelectObject(hdc, pen);
            let brush_null = GetStockObject(NULL_BRUSH);
            let ob = SelectObject(hdc, brush_null);
            SetBkMode(hdc, TRANSPARENT as _);
            // дуга питания: почти полный круг с разрывом сверху
            Arc(hdc, ccx - ir2, ccy - ir2, ccx + ir2 + 1, ccy + ir2 + 1, ccx + ir2, ccy, ccx - ir2, ccy);
            MoveToEx(hdc, ccx, ccy - rad / 3, null_mut());
            LineTo(hdc, ccx, ccy + ir2 / 2);
            SelectObject(hdc, op);
            SelectObject(hdc, ob);
            DeleteObject(pen);
        } else {
            self.glow(&sr, 18, if on { RED } else { GLOW() }, if on { 0.42 } else if dark() { 0.3 } else { 0.14 });
            fill(hdc, &rect(sr.left + self.s(3), sr.top + self.s(3), sr.right + self.s(3), sr.bottom + self.s(3)), SHADOW());
            fill(hdc, &sr, col);
            let inner = rect(sr.left + self.s(5), sr.top + self.s(5), sr.right - self.s(5), sr.bottom - self.s(5));
            dashed(hdc, &inner, if on { rgb(236, 160, 148) } else if dark() { rgb(220, 200, 255) } else { rgb(240, 224, 255) });
            let big = match (lmb, on) {
                (true, false) => "ВКЛЮЧИТЬ",
                (true, true) => "ВЫКЛЮЧИТЬ",
                (false, false) => "СТАРТ",
                (false, true) => "СТОП",
            };
            let bfg = rgb(255, 255, 255);
            text_caps(hdc, big, &sr, f.big, bfg, self.s(3));
        }
        let hint2 = if lmb {
            if self.settings.zoom_on {
                format!("{hk} — вкл · ЛКМ клики · ПКМ зум")
            } else {
                format!("{hk} — везде, даже когда свёрнуто")
            }
        } else if trig == TRIGGER_HOLD {
            format!("Держи {hk} — клики везде")
        } else {
            format!("{hk} — везде, даже когда свёрнуто")
        };
        if !self.side_compact {
            let hr = rect(sr.left, sr.bottom + self.s(5), sr.right, sr.bottom + self.s(23));
            text(hdc, &hint2, &hr, f.small, INK2(), DT_CENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        }

        // ----- подвал -----
        let ly = self.s(self.lh - 40);
        hline_dotted(hdc, self.s(M), cw - self.s(M), ly, LINE(), self.s(4).max(3));
        let fy = self.s(self.lh - 33);
        let fh = self.s(24);
        if self.side_compact {
            disc(hdc, self.s(self.sb()) / 2, fy + fh / 2, self.s(6), if on { RED } else { GREEN }, INK2());
            return;
        }
        disc(hdc, self.s(M) + self.s(6), fy + fh / 2, self.s(6), if on { RED } else { GREEN }, INK2());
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
        text(hdc, &status, &sr2, f.body_b, INK(), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        let vr = rect(cw - self.s(M) - self.s(80), fy, cw - self.s(M), fy + fh);
        self.text_photo(hdc, &format!("v{VERSION}"), &vr, f.small, KRAFT_SUB(), DT_RIGHT | DT_VCENTER | DT_SINGLELINE);

        // всплывающая подсказка вкладки — поверх всего (см. draw_tabs)
        if (TAB0..TAB0 + TAB_NAMES.len() as u32).contains(&self.hover) {
            let i = (self.hover - TAB0) as usize;
            let (name, cap) = &TAB_NAMES[i];
            let label = if self.side_compact { format!("{name} — {cap}") } else { cap.to_string() };
            let tw = text_width(hdc, &label, f.small) + self.s(16);
            let hh = self.s(24);
            let tr = self.tab_rect(i);
            let x = self.s(self.sb()) + self.s(8);
            let y = ((tr.top + tr.bottom) / 2 - hh / 2).max(self.s(6));
            let r2 = rect(x, y, x + tw, y + hh);
            fill(hdc, &rect(r2.left + 2, r2.top + 2, r2.right + 2, r2.bottom + 2), SHADOW());
            card(hdc, &r2, SEL(), SEL(), 0);
            text(hdc, &label, &rect(r2.left + self.s(8), r2.top, r2.right - self.s(8), r2.bottom), f.small, SEL_TEXT(), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        }
    }
}

/// Поставить заново свои текстуры, которые Roblox сбросил обновлением.
fn reapply_tex(tex: &[(String, String)]) {
    for (m, src) in tex {
        if rbxtex::missing(m) {
            let _ = rbxtex::apply_src(m, src);
        }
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
        WM_APP_TEX => {
            if wp == 1 {
                a.on_tex_scan();
            } else {
                a.on_tex_done();
            }
            a.invalidate();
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
        WM_APP_SCAN => {
            let _ = wp; // сколько «высоких» — не критично, список возьмём из SCAN_RES
            if let Ok(mut g) = SCAN_RES.lock() {
                a.sec_threats = std::mem::take(&mut *g);
            }
            a.sec_scanning = false;
            let high = a.sec_threats.iter().filter(|t| t.high).count();
            a.sec_msg = if a.sec_threats.is_empty() {
                "✓ Ничего подозрительного не нашёл. Так и должно быть — но проверяй раз в пару месяцев.".to_string()
            } else {
                format!("Нашёл: {} · высокой уверенности: {}. Убирай в карантин — всё обратимо.", a.sec_threats.len(), high)
            };
            a.sec_quarantine_n = security::quarantine_count();
            a.invalidate();
            0
        }
        WM_APP_WEAPONS => {
            a.hud.update(a.scale);
            0
        }
        WM_MOUSEWHEEL => {
            // колесо до нас доходит всегда (хук его не «съедает»); вне игры колесо работает как обычно
            if a.tab == TAB_AI {
                let d = (hi(wp) as u16 as i16) as i32;
                a.ai_scroll = (a.ai_scroll + d * a.s(48) / 120).clamp(0, a.ai_max.get());
                a.invalidate();
            }
            0
        }
        rbxinfo::WM_APP_RBXINFO => {
            a.on_rbxinfo();
            0
        }
        ai::WM_APP_AI => {
            a.on_ai();
            0
        }
        WM_ENDSESSION => {
            // Windows выключается — вернуть питание и приоритеты сразу
            if wp != 0 {
                a.boost.restore_all();
            }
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
            if lo(wp) as usize == ID_AI_KEY && hi(wp) == EN_CHANGE {
                a.on_key_edit();
                return 0;
            }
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
            SetBkColor(hdc, CARD());
            SetTextColor(hdc, INK());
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
                    a.white_fix_tick();
                    if a.ticks % 20 == 7 {
                        a.smart_tick();
                    }
                    a.update_xhair();
                    a.hud.update(a.scale);
                    if a.ticks % 10 == 5 {
                        a.xhair.keep_on_top();
                        a.hud.keep_on_top();
                    }
                    // ПКМ зажата, а зум ещё не показан (например, окно игры активировалось этим же нажатием)
                    if SHARED.phys_rmb.load(Relaxed) && !a.zoom.active {
                        a.apply_zoom(false);
                    }
                    if a.ticks % 20 == 1 {
                        a.detect_game();
                    }
                    // страница Roblox: «обновлено N с назад» — раз в 5 с, только когда окно видно
                    if a.tab == TAB_RBX && a.ticks % 50 == 25 && GetForegroundWindow() == hwnd {
                        a.invalidate();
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

/// Открыть ссылку в браузере по умолчанию.
fn open_url(url: &str) {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    let op = wide("open");
    let u = wide(url);
    unsafe {
        ShellExecuteW(null_mut(), op.as_ptr(), u.as_ptr(), null_mut(), null_mut(), SW_SHOWNORMAL);
    }
}

/// Windows 11: заголовок окна в сиренево-фиолетовых тонах (под общий стиль).
unsafe fn set_caption_colors(hwnd: HWND) {
    let cap = if dark() { rgb(38, 26, 58) } else { rgb(84, 55, 128) };
    let txt = rgb(255, 255, 255);
    let dark_mode: i32 = 1;
    let border = if dark() { rgb(120, 84, 190) } else { rgb(226, 56, 122) };
    DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, &dark_mode as *const i32 as _, 4);
    DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR as u32, &cap as *const u32 as _, 4);
    DwmSetWindowAttribute(hwnd, DWMWA_TEXT_COLOR as u32, &txt as *const u32 as _, 4);
    DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR as u32, &border as *const u32 as _, 4);
}

fn fail(msg: &str) -> ! {
    let t = wide(msg);
    let c = wide("Автокликер — ошибка");
    unsafe {
        MessageBoxW(null_mut(), t.as_ptr(), c.as_ptr(), MB_OK | MB_ICONERROR);
    }
    std::process::exit(1);
}

/// Трассировка для CI (включается переменной AC_TRACE=1; у пользователей не пишет ничего).
fn trace(s: &str) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ON.get_or_init(|| std::env::var_os("AC_TRACE").is_some()) {
        return;
    }
    use std::io::Write;
    let p = std::env::temp_dir().join("autoclicker-trace.txt");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "{s}");
    }
}

fn main() {
    std::panic::set_hook(Box::new(|info| {
        let t = wide(&format!("Непредвиденная ошибка:\n{info}"));
        let c = wide("Автокликер");
        unsafe {
            MessageBoxW(null_mut(), t.as_ptr(), c.as_ptr(), MB_OK | MB_ICONERROR);
        }
    }));

    // проверка ИИ в CI: AutoClicker.exe --ai-test out.txt
    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 3 && args[1] == "--rbx-report" {
        let _ = std::fs::write(&args[2], rbxinfo::report());
        return;
    }
    if args.len() >= 4 && args[1] == "--dds-png" {
        // проверка в CI: как выглядит файл текстуры, который увидит Roblox
        if let Some(png) = rbxtex::dds_png(&args[2]) {
            let _ = std::fs::write(&args[3], png);
        }
        return;
    }
    if args.len() >= 3 && args[1] == "--ai-test" {
        ai::self_test(&args[2]);
        return;
    }
    // если в прошлый раз программа закрылась аварийно — вернуть схему питания
    boost::recover_power();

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
        DARK.store(settings.dark, Relaxed);
        weapons::ENABLED.store(settings.wheel, Relaxed);
        weapons::ONLY_GAME.store(settings.wheel_game_only, Relaxed);
        weapons::SLOTS.store(settings.wheel_slots, Relaxed);
        weapons::GAME_ACTIVE.store(false, Relaxed);
        for (i, ic) in settings.wheel_icons.iter().enumerate() {
            weapons::ICONS[i].store((*ic).min((weapons::WEAPON_COUNT - 1) as u8), Relaxed);
        }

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

        set_caption_colors(hwnd);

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
        let ai_edit = CreateWindowExW(
            0,
            edit_cls.as_ptr(),
            null_mut(),
            WS_CHILD | ES_AUTOHSCROLL as u32,
            0,
            0,
            10,
            10,
            hwnd,
            ID_AI_EDIT as _,
            hinst,
            null_mut(),
        );
        SendMessageW(ai_edit, EM_LIMITTEXT, 2000, 0);
        let cue = wide("Спроси ИИ о чём угодно… или попроси нарисовать картинку");
        SendMessageW(ai_edit, 0x1501 /* EM_SETCUEBANNER */, 1, cue.as_ptr() as isize);
        let ai_key_edit = CreateWindowExW(
            0,
            edit_cls.as_ptr(),
            null_mut(),
            WS_CHILD | ES_AUTOHSCROLL as u32,
            0,
            0,
            10,
            10,
            hwnd,
            ID_AI_KEY as _,
            hinst,
            null_mut(),
        );
        SendMessageW(ai_key_edit, EM_LIMITTEXT, 300, 0);
        let kcue = wide("нажми сюда и Ctrl+V — вставь ключ");
        SendMessageW(ai_key_edit, 0x1501 /* EM_SETCUEBANNER */, 1, kcue.as_ptr() as isize);

        let side_compact0 = settings.side_compact;
        let boxed = Box::new(App {
            hwnd,
            edit,
            scale,
            fonts: Fonts::new(scale),
            edit_brush: CreateSolidBrush(CARD()),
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
            rbx: rbxinfo::Info::default(),
            avatar_px: None,
            icon_px: None,
            glows: RefCell::new(Vec::new()),
            xhair: xhair::Crosshair::new(hinst),
            xh_img: None,
            gpu_n: 0,
            game_hwnd: null_mut(),
            game_iconic: false,
            kick_at: 0,
            spec: sysinfo::detect(),
            meter: sysinfo::Meter::default(),
            smart_boost: false,
            smart_msg: String::new(),
            avatar_full_px: None,
            thumb_px: None,
            faces_px: Vec::new(),
            ai_edit,
            ai_scroll: 0,
            ai_max: Cell::new(0),
            ai_view: 0,
            ai_key_edit,
            boost_msg: String::new(),
            xh_msg: String::new(),
            tex_target: "plastic",
            tex_msg: String::new(),
            snd_msg: String::new(),
            tex_busy: false,
            gfx_view: 0,
            tex_scan: None,
            tiles: RefCell::new(Vec::new()),
            side_compact: side_compact0,
            hud: weapons::Hud::new(hinst),
            sec_view: 0,
            sec_threats: Vec::new(),
            sec_scanning: false,
            sec_msg: String::new(),
            sec_apps: Vec::new(),
            sec_apps_loaded: false,
            sec_apps_scroll: 0,
            sec_apps_sel: usize::MAX,
            sec_quarantine_n: security::quarantine_count(),
        });
        APP.store(Box::into_raw(boxed), Relaxed);
        let a = app().unwrap();
        a.update_size();
        a.place_edit();
        a.set_edit_value(SHARED.interval_ms.load(Relaxed));
        a.refresh_indicator();
        // своя картинка прицела (если файл пропал — прицел просто не покажется)
        if !a.settings.xh_img.is_empty() {
            a.xh_img = xhair::load_image(&a.settings.xh_img);
        }
        if a.settings.gpu_high {
            a.apply_gpu();
        }
        if a.settings.dvr_off && a.settings.dvr_prev.is_empty() {
            a.settings.dvr_prev = boost::dvr_off();
            a.save();
        }
        rbxinfo::spawn(hwnd as isize);
        ai::init(hwnd as isize);
        a.reapply_roblox_files();

        SHARED.hwnd.store(hwnd as isize, Relaxed);
        clicker::spawn_hook();
        let worker = clicker::spawn();

        SetTimer(hwnd, TIMER_UI, 100, None);
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            // Enter / Esc в поле интервала — просто снять фокус (без системного «дзынь»)
            // Enter в поле ИИ — отправить вопрос
            if msg.message == WM_KEYDOWN && msg.hwnd == ai_key_edit && msg.wParam == VK_RETURN as usize {
                if let Some(a) = app() {
                    ai::test(a.ai_cfg());
                }
                continue;
            }
            if msg.message == WM_KEYDOWN && msg.hwnd == ai_edit && msg.wParam == VK_RETURN as usize {
                if let Some(a) = app() {
                    a.ai_send(None);
                }
                continue;
            }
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
